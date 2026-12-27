//! Connects the input to the output.
//!
//! For now it always shows the same screen. The scheduler will change that.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use log::{info, warn};

use crate::clock::Clock;
use crate::frame::Frame;
use crate::message;
use crate::output::RefreshMode;
use crate::render::{self, MapSettings, Screen, Snapshot};
use crate::tracker::Tracker;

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

/// What to show on the display.
#[derive(Debug, Clone)]
pub struct View {
    pub screen: Screen,
    pub map: MapSettings,
}

/// Partial refreshes between full ones.
const PARTIALS: u32 = 5;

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
    view: &View,
) {
    // The latest ship to enter the geofence.
    let mut entered = None;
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
            let snapshot = Snapshot::new(&tracker, entered, clock.now());
            let frame = render::draw(view.screen, &snapshot, &view.map);
            if frames.send((frame, mode)).is_err() {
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
                changed |= receive(&mut tracker, &mut entered, &text, clock.now());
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
fn receive(tracker: &mut Tracker, entered: &mut Option<u32>, text: &str, now: Duration) -> bool {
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
        *entered = Some(entry.mmsi);
        let ship = tracker.ship(entry.mmsi, now);
        let name = ship.and_then(|ship| ship.report.name.as_deref());
        info!(
            "{} ({:09}) entered the geofence, {} min after startup",
            name.unwrap_or("unnamed ship"),
            entry.mmsi,
            now.as_secs() / 60
        );
    }
    true
}
