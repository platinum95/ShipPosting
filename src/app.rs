//! Connects the input to the output.
//!
//! For now this shows a plain list of the ships heard. The real screens and
//! the scheduler will replace it.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_7X13, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle};
use embedded_graphics::text::{Baseline, Text};
use log::{info, warn};

use crate::clock::Clock;
use crate::frame::Frame;
use crate::message;
use crate::output::RefreshMode;
use crate::tracker::{Ship, Tracker};

/// Something the core has to react to.
#[derive(Debug)]
pub enum Event {
    /// One AIS message, as JSON text. It may be malformed.
    Message(String),
    /// There will be no more messages.
    InputEnded,
    /// The last frame we sent is on the display, since this time.
    Shown(Duration),
}

pub type EventSender = Sender<Event>;

/// Partial refreshes between full ones.
const PARTIALS: u32 = 5;
const MAX_ROWS: usize = 45;

/// Reacts to events until the input has ended and everything is on the
/// display, or the output goes away.
///
/// At most one frame is on its way at a time. This way frames never queue up,
/// and each one has the latest ships.
pub fn run(
    events: &Receiver<Event>,
    frames: &Sender<(Frame, RefreshMode)>,
    clock: &Clock,
    min_gap: Duration,
    mut tracker: Tracker,
) {
    let mut refreshes = 0;
    // Start by showing an empty screen.
    let mut changed = true;
    let mut input_ended = false;
    let mut showing = false;
    let mut next_refresh = Duration::ZERO;

    loop {
        if changed && !showing && clock.now() >= next_refresh {
            let mode = if refreshes % (PARTIALS + 1) == 0 {
                RefreshMode::Full
            } else {
                RefreshMode::Partial
            };
            if frames.send((draw(&tracker, clock.now()), mode)).is_err() {
                return;
            }
            refreshes += 1;
            changed = false;
            showing = true;
        }
        if input_ended && !changed && !showing {
            return;
        }

        let event = if changed && !showing {
            events.recv_timeout(clock.real_time_until(next_refresh))
        } else {
            events.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match event {
            Ok(Event::Message(text)) => {
                changed |= receive(&mut tracker, &text, clock.now());
            }
            Ok(Event::InputEnded) => input_ended = true,
            Ok(Event::Shown(finished)) => {
                showing = false;
                next_refresh = finished + min_gap;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Logs geofence entries and bad messages. Returns whether the message was
/// one that we use.
fn receive(tracker: &mut Tracker, text: &str, now: Duration) -> bool {
    let message = match message::parse(text) {
        Ok(Some(message)) => message,
        Ok(None) => return false,
        Err(e) => {
            // {:?} keeps control characters out of the log.
            let start: String = text.chars().take(100).collect();
            warn!("ignoring a bad message: {e}: {start:?}");
            return false;
        }
    };
    if let Some(entry) = tracker.apply(message, now) {
        let ship = tracker.ship(entry.mmsi, now);
        let name = ship.and_then(|ship| ship.report.name.as_deref());
        info!(
            "{} ({:09}) entered the geofence, {} after startup",
            name.unwrap_or("unnamed ship"),
            entry.mmsi,
            format_age(now)
        );
    }
    true
}

fn describe(ship: &Ship, now: Duration) -> String {
    let or_dash = |value: Option<String>| value.unwrap_or_else(|| "-".into());
    let metres = |value: Option<u16>| value.map_or("?".into(), |v| v.to_string());
    let size = match (ship.length(), ship.beam()) {
        (None, None) => "-".into(),
        (length, beam) => format!("{}x{}", metres(length), metres(beam)),
    };
    row([
        ship.report.name.as_deref().unwrap_or("-"),
        &format!("{:09}", ship.mmsi()),
        &or_dash(ship.report.shiptype.map(|v| v.to_string())),
        &or_dash(ship.report.speed.map(|v| format!("{v:.1}"))),
        &size,
        &format_age(ship.age(now)),
    ])
}

fn row([name, mmsi, shiptype, knots, size, age]: [&str; 6]) -> String {
    format!("{name:<20}  {mmsi:<9}  {shiptype:>4}  {knots:>5}  {size:>8}  {age:>6}")
}

fn format_age(age: Duration) -> String {
    let seconds = age.as_secs();
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        _ => format!("{} h", seconds / 3600),
    }
}

fn draw(tracker: &Tracker, now: Duration) -> Frame {
    let mut frame = Frame::new();
    let title = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let body = MonoTextStyle::new(&FONT_7X13, BinaryColor::On);
    let mut text = |text: &str, y, style| {
        let Ok(_) =
            Text::with_baseline(text, Point::new(12, y), style, Baseline::Top).draw(&mut frame);
    };
    let ships = tracker.ships(now);
    let time = tracker
        .utc(now)
        .map(|utc| utc.strftime("  %H:%M UTC").to_string());
    let heading = format!("{} ships{}", ships.len(), time.unwrap_or_default());
    text(&heading, 10, title);
    text(
        &row(["Name", "MMSI", "Type", "Knots", "Metres", "Heard"]),
        44,
        body,
    );
    for (ship, y) in ships.iter().take(MAX_ROWS).zip((64..).step_by(16)) {
        text(&describe(ship, now), y, body);
    }
    let Ok(()) = Line::new(Point::new(12, 36), Point::new(467, 36))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 2))
        .draw(&mut frame);
    frame
}
