//! Draws the screens.
//!
//! Each screen is a pure function from a [`Snapshot`] to a [`Frame`]: no files,
//! no clock. The same snapshot always gives the same image.

mod geofence;
mod map;
mod nosignal;
mod shapes;
mod shiptype;
mod table;
mod text;

use std::fmt;
use std::time::Duration;

use embedded_graphics::prelude::*;
use jiff::Timestamp;

use crate::frame::Frame;
use crate::tracker::{Ship, Tracker};
pub use map::MapSettings;
use shapes::{fill_rect, ship_icon};
use text::{BOLD_24, REGULAR_18, Side};

/// Space at the left and right edges.
const MARGIN: i32 = 20;
const LEFT: i32 = MARGIN;
const RIGHT: i32 = Frame::WIDTH as i32 - MARGIN;
const CENTRE: i32 = Frame::WIDTH as i32 / 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The latest ship to enter the geofence.
    Geofence,
    /// The most recently heard ships.
    Table,
    /// Where ships were in the last few minutes.
    Map,
    /// No messages have arrived for a while.
    NoSignal,
}

impl fmt::Display for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Geofence => "geofence",
            Self::Table => "table",
            Self::Map => "map",
            Self::NoSignal => "no signal",
        })
    }
}

/// Everything that a screen can show, at one moment.
#[derive(Debug, Clone)]
pub struct Snapshot<'a> {
    /// App time.
    pub now: Duration,
    /// The real time, if we know it.
    pub utc: Option<Timestamp>,
    /// Latest heard first.
    pub ships: Vec<&'a Ship>,
    /// The latest ship to enter the geofence.
    pub entered: Option<&'a Ship>,
    /// App time of the last readable message, from a ship or anything else.
    pub last_message: Option<Duration>,
}

impl<'a> Snapshot<'a> {
    /// `entered` is the MMSI of the latest ship to enter the geofence.
    pub fn new(
        tracker: &'a Tracker,
        entered: Option<u32>,
        last_message: Option<Duration>,
        now: Duration,
    ) -> Self {
        Self {
            now,
            utc: tracker.utc(now),
            ships: tracker.ships(now),
            entered: entered.and_then(|mmsi| tracker.ship(mmsi, now)),
            last_message,
        }
    }
}

pub fn draw(screen: Screen, snapshot: &Snapshot, map: &MapSettings) -> Frame {
    match screen {
        Screen::Geofence => geofence::draw(snapshot),
        Screen::Table => table::draw(snapshot),
        Screen::Map => map::draw(snapshot, map),
        Screen::NoSignal => nosignal::draw(snapshot),
    }
}

/// The y of the line under the header.
const HEADER_BOTTOM: i32 = 72;

/// An icon and title, with the date and time below if we know them.
fn header(frame: &mut Frame, title: &str, utc: Option<Timestamp>) {
    ship_icon(frame, Point::new(LEFT, 14));
    let x = LEFT + 60;
    match utc {
        Some(utc) => {
            BOLD_24.draw(frame, title, Point::new(x, 36), Side::Left);
            let time = utc.strftime("%a %-d %b %Y, %H:%M UTC").to_string();
            REGULAR_18.draw(frame, &time, Point::new(x, 62), Side::Left);
        }
        None => BOLD_24.draw(frame, title, Point::new(x, 48), Side::Left),
    }
    fill_rect(frame, LEFT, HEADER_BOTTOM, RIGHT - LEFT, 2);
}

fn format_age(age: Duration) -> String {
    match age.as_secs() / 60 {
        0 => "just now".into(),
        minutes @ 1..60 => format!("{minutes} min ago"),
        minutes => format!("{} h ago", minutes / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages() {
        let age = |seconds| format_age(Duration::from_secs(seconds));
        assert_eq!(age(0), "just now");
        assert_eq!(age(59), "just now");
        assert_eq!(age(60), "1 min ago");
        assert_eq!(age(3599), "59 min ago");
        assert_eq!(age(3600), "1 h ago");
        assert_eq!(age(86_399), "23 h ago");
    }
}
