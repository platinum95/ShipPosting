//! The real panel: a Waveshare 7.5" V2 on the Pi's SPI and GPIO pins.
//!
//! Every refresh starts from a reset and ends with the panel asleep, even if
//! something failed. Soon after, it is switched off too.

use std::cell::{Cell, RefCell};
use std::fmt::Debug;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use embedded_hal::delay::DelayNs;
use embedded_hal::digital::{self, ErrorKind, ErrorType, InputPin, OutputPin};
use embedded_hal::spi::{self, Operation, SpiDevice};
use epdsi::controllers::uc8179::cmd;
use epdsi::prelude::*;
use linux_embedded_hal::gpio_cdev::{Chip, LineRequestFlags};
use linux_embedded_hal::spidev::{SpiModeFlags, SpidevOptions};
use linux_embedded_hal::{CdevPin, Delay, SpidevDevice};
use log::{debug, info, warn};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

use super::{DisplayOutput, OutputError, RefreshMode};
use crate::frame::Frame;

const SPI_DEVICE: &str = "/dev/spidev0.0";
/// The speed Waveshare uses.
const SPI_HZ: u32 = 4_000_000;
const GPIO_CHIP: &str = "/dev/gpiochip0";
// BCM pin numbers.
const DC: u32 = 25;
const RST: u32 = 17;
const BUSY: u32 = 24;
const PWR: u32 = 18;

/// Linux refuses longer SPI transfers, unless told otherwise at boot.
const MAX_TRANSFER: usize = 4096;
/// A full refresh takes about 4 s, or up to 8 s by the specification.
const BUSY_LIMIT: Duration = Duration::from_secs(30);
/// Waveshare's code leaves this long between sleep and switching off.
const POWER_OFF_WAIT: Duration = Duration::from_secs(2);

pub struct EpaperOutput {
    panel: Panel<SpidevDevice, CdevPin, CdevPin, Delay>,
    /// Set by a signal to stop. Checked only between refreshes, so that one is
    /// never cut short.
    stop: Arc<AtomicBool>,
}

impl EpaperOutput {
    pub fn open() -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        for signal in [SIGINT, SIGTERM, SIGHUP] {
            signal_hook::flag::register(signal, Arc::clone(&stop))
                .map_err(|e| format!("can't handle signals: {e}"))?;
        }

        let mut spi = SpidevDevice::open(SPI_DEVICE)
            .map_err(|e| format!("can't open {SPI_DEVICE}: {e}. Is SPI enabled?"))?;
        let options = SpidevOptions::new()
            .max_speed_hz(SPI_HZ)
            .mode(SpiModeFlags::SPI_MODE_0)
            .build();
        spi.configure(&options)
            .map_err(|e| format!("can't set up {SPI_DEVICE}: {e}"))?;

        let mut chip = Chip::new(GPIO_CHIP).map_err(|e| format!("can't open {GPIO_CHIP}: {e}"))?;
        let mut pin = |number, flags| {
            chip.get_line(number)
                .and_then(|line| line.request(flags, 0, "shipposting"))
                .and_then(CdevPin::new)
                .map_err(|e| format!("can't use GPIO {number}: {e}"))
        };
        let pins = Pins {
            power: pin(PWR, LineRequestFlags::OUTPUT)?,
            reset: pin(RST, LineRequestFlags::OUTPUT)?,
            dc: pin(DC, LineRequestFlags::OUTPUT)?,
            busy: pin(BUSY, LineRequestFlags::INPUT)?,
        };
        Ok(Self {
            panel: Panel::new(spi, pins, Delay, BUSY_LIMIT),
            stop,
        })
    }
}

impl DisplayOutput for EpaperOutput {
    fn show(&mut self, frame: &Frame, mode: RefreshMode) -> Result<(), OutputError> {
        self.panel.show(frame, mode).map_err(OutputError::Failed)
    }

    fn idle(&mut self) -> Result<(), OutputError> {
        if self.stop.load(Ordering::Relaxed) {
            info!("stopping");
            return Err(OutputError::Closed);
        }
        self.panel.idle().map_err(OutputError::Failed)
    }
}

struct Pins<O, I> {
    power: O,
    reset: O,
    dc: O,
    busy: I,
}

type Bus<S, O, I> = SpiBusWrapper<SplitWrites<S>, Shared<O>, Shared<O>, BusyPin<I>>;

/// The panel and how to draw on it, separate from the Linux devices so that it
/// can be tested without them.
struct Panel<S, O, I, D>
where
    S: SpiDevice,
    O: OutputPin,
    I: InputPin,
    D: DelayNs,
{
    epd: EpdDriver<Bus<S, O, I>, Uc8179Controller, GDEY075T7>,
    power: O,
    reset: Shared<O>,
    dc: Shared<O>,
    busy: Rc<BusyWatch>,
    delay: D,
    powered: bool,
    asleep_since: Option<Instant>,
    /// The image on the panel, if we are sure of it. The panel forgets it when
    /// asleep, but needs it for a partial refresh.
    shown: Option<Vec<u8>>,
}

impl<S, O, I, D> Panel<S, O, I, D>
where
    S: SpiDevice,
    O: OutputPin,
    I: InputPin,
    D: DelayNs,
{
    fn new(spi: S, pins: Pins<O, I>, delay: D, busy_limit: Duration) -> Self {
        let reset = Shared::new(pins.reset);
        let dc = Shared::new(pins.dc);
        let busy = Rc::new(BusyWatch::new(busy_limit));
        let busy_pin = BusyPin {
            pin: pins.busy,
            watch: Rc::clone(&busy),
        };
        let bus = SpiBusWrapper::new(SplitWrites(spi), dc.clone(), reset.clone(), busy_pin);
        let controller = Uc8179Controller::new(GDEY075T7::WIDTH, GDEY075T7::HEIGHT);
        Self {
            epd: EpdDriver::new(bus, controller),
            power: pins.power,
            reset,
            dc,
            busy,
            delay,
            powered: false,
            asleep_since: None,
            shown: None,
        }
    }

    fn show(&mut self, frame: &Frame, mode: RefreshMode) -> Result<(), String> {
        let image = panel_image(frame)?;
        let old = self.shown.take();
        let (mode, old) = match (mode, old) {
            (RefreshMode::Partial, Some(old)) => (mode, old),
            (RefreshMode::Partial, None) => {
                warn!("using a full refresh, as we don't know what the panel shows");
                (RefreshMode::Full, inverted(&image))
            }
            // Makes every pixel count as changed, as Waveshare's code does.
            (RefreshMode::Full | RefreshMode::Fast, _) => (mode, inverted(&image)),
        };

        let drawn = self.draw(&image, &old, mode);
        let slept = self.sleep();
        if drawn.is_err() || slept.is_err() {
            // The first error says more than any that follow from it.
            let _ = self.power_off();
        }
        drawn.map_err(|e| format!("{mode} refresh failed: {e}"))?;
        slept.map_err(|e| format!("can't put the panel to sleep: {e}"))?;
        self.shown = Some(image);
        Ok(())
    }

    fn draw(&mut self, image: &[u8], old: &[u8], mode: RefreshMode) -> Result<(), String> {
        self.busy.start();
        self.asleep_since = None;
        if !self.powered {
            self.powered = true;
            self.power.set_high().map_err(debug_text)?;
            self.delay.delay_ms(100);
        }

        self.epd.controller_mut().set_refresh_mode(match mode {
            RefreshMode::Full => Uc8179RefreshMode::Full,
            RefreshMode::Fast => Uc8179RefreshMode::Fast,
            RefreshMode::Partial => Uc8179RefreshMode::Partial,
        });
        self.epd.init(&mut self.delay).map_err(bus_text)?;
        // `RedYellow` is the old image on this panel. It has to go first.
        self.epd
            .write_frame(ColorChannel::RedYellow, old)
            .map_err(bus_text)?;
        self.epd
            .write_frame(ColorChannel::BlackWhite, image)
            .map_err(bus_text)?;

        self.busy.start();
        let start = Instant::now();
        self.epd.refresh(&mut self.delay).map_err(bus_text)?;
        if !self.busy.was_busy.get() {
            return Err("the panel never became busy, so it can't have refreshed".into());
        }
        debug!("{mode} refresh took {} ms", start.elapsed().as_millis());
        Ok(())
    }

    fn sleep(&mut self) -> Result<(), String> {
        let result = self.epd.sleep(&mut self.delay).map_err(bus_text);
        if result.is_err() {
            // It gives up if BUSY is stuck, before the command that matters.
            let _ = self
                .epd
                .bus_mut()
                .send_command_with_data(cmd::DEEP_SLEEP, &[0xA5]);
        }
        self.asleep_since = Some(Instant::now());
        result
    }

    /// Switches off once the panel has slept for long enough. Refreshes that
    /// follow each other closely don't have to wait for this.
    fn idle(&mut self) -> Result<(), String> {
        match self.asleep_since {
            Some(since) if self.powered && since.elapsed() >= POWER_OFF_WAIT => self
                .power_off()
                .map_err(|e| format!("can't switch the panel off: {e}")),
            _ => Ok(()),
        }
    }

    /// Tries every pin, even if one fails.
    fn power_off(&mut self) -> Result<(), String> {
        let slept = self.asleep_since.map_or(Duration::ZERO, |s| s.elapsed());
        let wait = POWER_OFF_WAIT.saturating_sub(slept);
        self.delay.delay_ms(wait.as_millis() as u32);
        // The other pins go low too, so that they don't feed the panel.
        let reset = self.reset.set_low().map_err(debug_text);
        let dc = self.dc.set_low().map_err(debug_text);
        let power = self.power.set_low().map_err(debug_text);
        self.powered = false;
        reset.and(dc).and(power)
    }
}

impl<S, O, I, D> Drop for Panel<S, O, I, D>
where
    S: SpiDevice,
    O: OutputPin,
    I: InputPin,
    D: DelayNs,
{
    fn drop(&mut self) {
        if self.powered {
            // It is awake only after a panic, as `show` puts it to sleep.
            if self.asleep_since.is_none() {
                let _ = self.sleep();
            }
            let _ = self.power_off();
        }
    }
}

/// The frame as the panel is wired: landscape, and 1 for white.
fn panel_image(frame: &Frame) -> Result<Vec<u8>, String> {
    let landscape = frame.rotated_left();
    if (landscape.width(), landscape.height()) != (GDEY075T7::WIDTH, GDEY075T7::HEIGHT) {
        return Err("the frame is the wrong size for the panel".into());
    }
    Ok(inverted(landscape.bits()))
}

fn inverted(bits: &[u8]) -> Vec<u8> {
    bits.iter().map(|byte| !byte).collect()
}

fn debug_text(e: impl Debug) -> String {
    format!("{e:?}")
}

fn bus_text<S, D, R, E>(e: EpdBusError<S, D, R, BusyError<E>>) -> String
where
    S: Debug,
    D: Debug,
    R: Debug,
    E: Debug,
{
    match e {
        EpdBusError::Busy(BusyError::Stuck) | EpdBusError::Timeout => {
            "the panel stayed busy for too long. Is it connected?".into()
        }
        e => e.to_string(),
    }
}

/// Splits writes that are too long for Linux.
struct SplitWrites<S>(S);

impl<S: SpiDevice> spi::ErrorType for SplitWrites<S> {
    type Error = S::Error;
}

impl<S: SpiDevice> SpiDevice for SplitWrites<S> {
    fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), S::Error> {
        match operations {
            // The panel doesn't mind being deselected in the middle of its data.
            [Operation::Write(data)] => data
                .chunks(MAX_TRANSFER)
                .try_for_each(|chunk| self.0.write(chunk)),
            other => self.0.transaction(other),
        }
    }
}

/// An output pin that both the driver and we can set.
struct Shared<P>(Rc<RefCell<P>>);

impl<P> Shared<P> {
    fn new(pin: P) -> Self {
        Self(Rc::new(RefCell::new(pin)))
    }
}

impl<P> Clone for Shared<P> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<P: OutputPin> ErrorType for Shared<P> {
    type Error = P::Error;
}

impl<P: OutputPin> OutputPin for Shared<P> {
    fn set_low(&mut self) -> Result<(), P::Error> {
        self.0.borrow_mut().set_low()
    }

    fn set_high(&mut self) -> Result<(), P::Error> {
        self.0.borrow_mut().set_high()
    }
}

/// Notices a panel that is busy for too long, or never.
struct BusyWatch {
    limit: Duration,
    busy_since: Cell<Option<Instant>>,
    was_busy: Cell<bool>,
}

impl BusyWatch {
    fn new(limit: Duration) -> Self {
        Self {
            limit,
            busy_since: Cell::new(None),
            was_busy: Cell::new(false),
        }
    }

    fn start(&self) {
        self.busy_since.set(None);
        self.was_busy.set(false);
    }
}

/// The BUSY pin, which is low while the panel is busy.
struct BusyPin<P> {
    pin: P,
    watch: Rc<BusyWatch>,
}

#[derive(Debug)]
enum BusyError<E> {
    Pin(E),
    /// Busy for longer than the limit.
    Stuck,
}

impl<E: digital::Error> digital::Error for BusyError<E> {
    fn kind(&self) -> ErrorKind {
        match self {
            Self::Pin(e) => e.kind(),
            Self::Stuck => ErrorKind::Other,
        }
    }
}

impl<P: InputPin> ErrorType for BusyPin<P> {
    type Error = BusyError<P::Error>;
}

impl<P: InputPin> InputPin for BusyPin<P> {
    fn is_high(&mut self) -> Result<bool, Self::Error> {
        let watch = &self.watch;
        if self.pin.is_high().map_err(BusyError::Pin)? {
            watch.busy_since.set(None);
            return Ok(true);
        }
        watch.was_busy.set(true);
        let since = watch.busy_since.get().unwrap_or_else(Instant::now);
        watch.busy_since.set(Some(since));
        if since.elapsed() > watch.limit {
            return Err(BusyError::Stuck);
        }
        Ok(false)
    }

    fn is_low(&mut self) -> Result<bool, Self::Error> {
        self.is_high().map(|high| !high)
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use embedded_graphics::pixelcolor::BinaryColor;
    use embedded_graphics::prelude::*;

    use super::*;

    /// How the pretend panel behaves.
    #[derive(Clone, Copy, PartialEq)]
    enum Behaviour {
        /// Busy for a moment after each refresh.
        Works,
        /// Always busy, like an unplugged panel whose pin is pulled low.
        StuckBusy,
        /// Never busy, like an unplugged panel whose pin is pulled high.
        NeverBusy,
    }

    /// Everything sent to the panel, and the state of its pins.
    struct Fake {
        behaviour: Behaviour,
        power: bool,
        reset: bool,
        dc: bool,
        busy_reads: u32,
        longest_write: usize,
        commands: Vec<(u8, Vec<u8>)>,
    }

    type FakeRef = Rc<RefCell<Fake>>;

    struct FakeSpi(FakeRef);

    impl spi::ErrorType for FakeSpi {
        type Error = Infallible;
    }

    impl SpiDevice for FakeSpi {
        fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), Infallible> {
            let mut fake = self.0.borrow_mut();
            assert!(fake.power && fake.reset, "sent while off or in reset");
            for operation in operations {
                let Operation::Write(data) = operation else {
                    panic!("only writes are expected");
                };
                fake.longest_write = fake.longest_write.max(data.len());
                if fake.dc {
                    let (_, sent) = fake.commands.last_mut().expect("a command comes first");
                    sent.extend_from_slice(data);
                } else {
                    fake.commands.push((data[0], Vec::new()));
                    if data[0] == cmd::DISPLAY_REFRESH {
                        fake.busy_reads = 3;
                    }
                }
            }
            Ok(())
        }
    }

    struct FakeOutput(FakeRef, fn(&mut Fake) -> &mut bool);

    impl ErrorType for FakeOutput {
        type Error = Infallible;
    }

    impl OutputPin for FakeOutput {
        fn set_low(&mut self) -> Result<(), Infallible> {
            *self.1(&mut self.0.borrow_mut()) = false;
            Ok(())
        }

        fn set_high(&mut self) -> Result<(), Infallible> {
            *self.1(&mut self.0.borrow_mut()) = true;
            Ok(())
        }
    }

    struct FakeBusy(FakeRef);

    impl ErrorType for FakeBusy {
        type Error = Infallible;
    }

    impl InputPin for FakeBusy {
        fn is_high(&mut self) -> Result<bool, Infallible> {
            let mut fake = self.0.borrow_mut();
            Ok(match fake.behaviour {
                Behaviour::StuckBusy => false,
                Behaviour::NeverBusy => true,
                Behaviour::Works if fake.busy_reads > 0 => {
                    fake.busy_reads -= 1;
                    false
                }
                Behaviour::Works => true,
            })
        }

        fn is_low(&mut self) -> Result<bool, Infallible> {
            self.is_high().map(|high| !high)
        }
    }

    struct NoDelay;

    impl DelayNs for NoDelay {
        fn delay_ns(&mut self, _: u32) {}
    }

    fn panel(behaviour: Behaviour) -> (FakeRef, Panel<FakeSpi, FakeOutput, FakeBusy, NoDelay>) {
        let fake = Rc::new(RefCell::new(Fake {
            behaviour,
            power: false,
            reset: false,
            dc: false,
            busy_reads: 0,
            longest_write: 0,
            commands: Vec::new(),
        }));
        let output = |field| FakeOutput(Rc::clone(&fake), field);
        let pins = Pins {
            power: output(|fake| &mut fake.power),
            reset: output(|fake| &mut fake.reset),
            dc: output(|fake| &mut fake.dc),
            busy: FakeBusy(Rc::clone(&fake)),
        };
        let limit = Duration::from_millis(20);
        let panel = Panel::new(FakeSpi(Rc::clone(&fake)), pins, NoDelay, limit);
        (fake, panel)
    }

    fn sent(fake: &FakeRef, command: u8) -> Vec<Vec<u8>> {
        let fake = fake.borrow();
        let matching = fake.commands.iter().filter(|(c, _)| *c == command);
        matching.map(|(_, data)| data.clone()).collect()
    }

    fn assert_asleep(fake: &FakeRef) {
        let last = fake.borrow().commands.last().cloned();
        assert_eq!(last, Some((cmd::DEEP_SLEEP, vec![0xA5])));
    }

    fn assert_asleep_and_off(fake: &FakeRef) {
        assert_asleep(fake);
        let fake = fake.borrow();
        assert!(!fake.power && !fake.reset && !fake.dc);
    }

    /// Ink in the top left corner only.
    fn corner() -> Frame {
        let mut frame = Frame::new();
        frame
            .draw_iter([Pixel(Point::zero(), BinaryColor::On)])
            .unwrap();
        frame
    }

    #[test]
    fn full_refresh_uses_the_agreed_voltage_and_polarity() {
        let (fake, mut panel) = panel(Behaviour::Works);
        panel.show(&corner(), RefreshMode::Full).unwrap();
        // +15 V and -15 V. See docs/steps/07-epaper-output.md.
        assert_eq!(sent(&fake, cmd::POWER_SETTING), [[0x07, 0x07, 0x3F, 0x3F]]);
        // In this mode the panel takes 1 as black.
        let new = &sent(&fake, cmd::WRITE_NEW_DATA)[0];
        assert_eq!(new.len(), 48_000);
        // The panel's bottom left corner.
        assert_eq!(new[479 * 100], 0x80);
        assert_eq!(new.iter().map(|b| b.count_ones()).sum::<u32>(), 1);
        assert_eq!(sent(&fake, cmd::WRITE_OLD_DATA)[0], inverted(new));
        assert_asleep(&fake);
    }

    #[test]
    fn partial_refresh_restores_the_old_image() {
        let (fake, mut panel) = panel(Behaviour::Works);
        panel.show(&corner(), RefreshMode::Full).unwrap();
        fake.borrow_mut().commands.clear();
        panel.show(&Frame::new(), RefreshMode::Partial).unwrap();
        // In this mode the panel takes 1 as white.
        assert_eq!(
            sent(&fake, cmd::WRITE_OLD_DATA),
            [panel_image(&corner()).unwrap()]
        );
        assert_eq!(sent(&fake, cmd::WRITE_NEW_DATA), [vec![0xFF; 48_000]]);
        assert_eq!(sent(&fake, cmd::DISPLAY_REFRESH).len(), 1);
        assert_eq!(fake.borrow().longest_write, MAX_TRANSFER);
        assert_asleep(&fake);
    }

    #[test]
    fn first_refresh_is_never_partial() {
        let (fake, mut panel) = panel(Behaviour::Works);
        panel.show(&corner(), RefreshMode::Partial).unwrap();
        assert!(sent(&fake, cmd::PARTIAL_IN).is_empty());
    }

    #[test]
    fn failures_are_reported_and_end_asleep() {
        for (behaviour, message) in [
            (Behaviour::StuckBusy, "stayed busy"),
            (Behaviour::NeverBusy, "never became busy"),
        ] {
            let (fake, mut panel) = panel(behaviour);
            let error = panel.show(&corner(), RefreshMode::Full).unwrap_err();
            assert!(error.contains(message), "{error}");
            assert_asleep_and_off(&fake);

            // The panel may show anything now, so the next one has to be full.
            fake.borrow_mut().behaviour = Behaviour::Works;
            fake.borrow_mut().commands.clear();
            panel.show(&corner(), RefreshMode::Partial).unwrap();
            assert!(sent(&fake, cmd::PARTIAL_IN).is_empty());
        }
    }

    #[test]
    fn switches_off_when_idle_or_dropped() {
        let (fake, mut panel) = panel(Behaviour::Works);
        panel.show(&corner(), RefreshMode::Full).unwrap();
        panel.idle().unwrap();
        assert!(fake.borrow().power, "too soon");
        panel.asleep_since = Instant::now().checked_sub(POWER_OFF_WAIT);
        panel.idle().unwrap();
        assert_asleep_and_off(&fake);

        // The next one switches it on again.
        panel.show(&Frame::new(), RefreshMode::Partial).unwrap();
        assert!(fake.borrow().power);
        drop(panel);
        assert_asleep_and_off(&fake);
    }

    #[test]
    fn dropping_it_while_awake_puts_it_to_sleep() {
        let (fake, mut panel) = panel(Behaviour::Works);
        let image = panel_image(&corner()).unwrap();
        panel.draw(&image, &image, RefreshMode::Full).unwrap();
        assert!(fake.borrow().power);
        drop(panel);
        assert_asleep_and_off(&fake);
    }
}
