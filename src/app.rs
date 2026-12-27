//! Connects the input to the output.
//!
//! For now this lists the messages received, to prove that the whole path
//! works. The ship tracker, scheduler and real screens will replace it.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_7X13, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle};
use embedded_graphics::text::{Baseline, Text};
use serde_json::Value;

use crate::clock::Clock;
use crate::frame::Frame;
use crate::output::RefreshMode;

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
const MAX_LINES: usize = 46;

/// Reacts to events until the input has ended and everything is on the
/// display, or the output goes away.
///
/// At most one frame is on its way at a time. This way frames never queue up,
/// and each one has the latest messages.
pub fn run(
    events: &Receiver<Event>,
    frames: &Sender<(Frame, RefreshMode)>,
    clock: &Clock,
    min_gap: Duration,
) {
    let mut lines = VecDeque::new();
    let mut count = 0;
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
            if frames.send((draw(&lines, count), mode)).is_err() {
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
                count += 1;
                lines.push_front(describe(&text, clock.now()));
                lines.truncate(MAX_LINES);
                changed = true;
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

fn describe(text: &str, now: Duration) -> String {
    let seconds = now.as_secs();
    let time = format!("{:4}:{:02}", seconds / 60, seconds % 60);
    let Ok(message) = serde_json::from_str::<Value>(text) else {
        return format!("{time}  not JSON: {text}");
    };
    let field = |key: &str| match &message[key] {
        Value::Null => "-".into(),
        Value::String(text) => text.clone(),
        value => value.to_string(),
    };
    let summary = if message["lat"].is_number() {
        format!("{}, {}  {} kn", field("lat"), field("lon"), field("speed"))
    } else if message["shipname"].is_string() {
        field("shipname")
    } else {
        String::new()
    };
    format!(
        "{time}  {:>2}  {:>9}  {summary}",
        field("type"),
        field("mmsi")
    )
}

fn draw(lines: &VecDeque<String>, count: u32) -> Frame {
    let mut frame = Frame::new();
    let title = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let body = MonoTextStyle::new(&FONT_7X13, BinaryColor::On);
    let mut text = |text: &str, y, style| {
        let Ok(_) =
            Text::with_baseline(text, Point::new(12, y), style, Baseline::Top).draw(&mut frame);
    };
    text(&format!("ShipPosting testbed: {count} messages"), 10, title);
    for (line, y) in lines.iter().zip((46..).step_by(16)) {
        text(line, y, body);
    }
    let Ok(()) = Line::new(Point::new(12, 36), Point::new(467, 36))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 2))
        .draw(&mut frame);
    frame
}
