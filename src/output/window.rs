//! A desktop window that stands in for the panel.

use std::time::Duration;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::FONT_7X13;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::text::{Baseline, Text};
use minifb::{Key, Scale, Window, WindowOptions};

use super::emulator::Emulator;
use super::limits::MAX_PARTIALS;
use super::{DisplayOutput, OutputError, RefreshMode};
use crate::clock::Clock;
use crate::frame::Frame;

/// A strip under the panel that isn't part of it.
const STATUS_HEIGHT: u32 = 22;

pub struct WindowOutput {
    window: Window,
    emulator: Emulator,
    clock: Clock,
    instant: bool,
    last: Option<(RefreshMode, Duration)>,
    partials: u32,
}

impl WindowOutput {
    /// `instant` skips the refresh time and flashing.
    pub fn open(clock: Clock, double_size: bool, instant: bool) -> Result<Self, OutputError> {
        let options = WindowOptions {
            scale: if double_size { Scale::X2 } else { Scale::X1 },
            ..WindowOptions::default()
        };
        let height = Frame::HEIGHT + STATUS_HEIGHT;
        let window = Window::new(
            "ShipPosting",
            Frame::WIDTH as usize,
            height as usize,
            options,
        )
        .map_err(|e| OutputError::Failed(format!("can't open a window: {e}")))?;
        Ok(Self {
            window,
            emulator: Emulator::new(),
            clock,
            instant,
            last: None,
            partials: 0,
        })
    }

    fn draw(&mut self, progress: f32, status: &str) -> Result<(), OutputError> {
        if !self.window.is_open() || self.window.is_key_down(Key::Escape) {
            return Err(OutputError::Closed);
        }
        let mut strip = Frame::with_size(Frame::WIDTH, STATUS_HEIGHT);
        let style = MonoTextStyle::new(&FONT_7X13, BinaryColor::On);
        let Ok(_) =
            Text::with_baseline(status, Point::new(6, 4), style, Baseline::Top).draw(&mut strip);
        let strip = strip
            .pixels()
            .map(|text| if text { 0x00ff_ffff } else { 0x0030_4a6a });
        let buffer: Vec<u32> = self.emulator.colours(progress).chain(strip).collect();
        self.window
            .update_with_buffer(
                &buffer,
                Frame::WIDTH as usize,
                (Frame::HEIGHT + STATUS_HEIGHT) as usize,
            )
            .map_err(|e| OutputError::Failed(format!("can't update the window: {e}")))
    }
}

impl DisplayOutput for WindowOutput {
    fn show(&mut self, frame: &Frame, mode: RefreshMode) -> Result<(), OutputError> {
        self.emulator.start(frame, mode);
        let start = self.clock.now();
        while !self.instant {
            let elapsed = self.clock.now() - start;
            if elapsed >= mode.duration() {
                break;
            }
            let progress = elapsed.as_secs_f32() / mode.duration().as_secs_f32();
            self.draw(progress, &format!("{mode} refresh..."))?;
            std::thread::sleep(Duration::from_millis(10));
        }
        self.partials = match mode {
            RefreshMode::Partial => self.partials + 1,
            RefreshMode::Full | RefreshMode::Fast => 0,
        };
        self.last = Some((mode, self.clock.now()));
        self.idle()
    }

    fn idle(&mut self) -> Result<(), OutputError> {
        let status = match self.last {
            None => "waiting for the first frame".into(),
            Some((mode, finished)) => format!(
                "last: {mode}, {} s ago | partials: {} of {MAX_PARTIALS} | {}x",
                (self.clock.now() - finished).as_secs(),
                self.partials,
                self.clock.speed()
            ),
        };
        self.draw(1.0, &status)
    }

    fn stays_open(&self) -> bool {
        true
    }
}
