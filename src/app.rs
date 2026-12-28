//! Connects the input to the output.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use log::{debug, info, warn};

use crate::clock::Clock;
use crate::frame::Frame;
use crate::message;
use crate::output::RefreshMode;
use crate::render::{self, MapSettings, Snapshot};
use crate::scheduler::{Action, Request, Scheduler};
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

/// What the core wants to do next.
#[derive(Debug)]
pub enum Next {
    /// Show this, then call [`Core::shown`].
    Show(Frame, RefreshMode),
    /// Nothing before this time, unless something happens.
    Wait(Duration),
}

/// Tracks ships and draws screens. It doesn't read a clock, so a test can run
/// it through a whole day at once.
pub struct Core {
    tracker: Tracker,
    scheduler: Scheduler,
    map: MapSettings,
    /// What is on the display, or on its way there.
    frame: Option<Frame>,
    /// The refresh we are waiting for.
    showing: Option<Request>,
    refreshes: u32,
}

impl Core {
    pub fn new(tracker: Tracker, scheduler: Scheduler, map: MapSettings) -> Self {
        Self {
            tracker,
            scheduler,
            map,
            frame: None,
            showing: None,
            refreshes: 0,
        }
    }

    /// Takes in one message, received now.
    pub fn receive(&mut self, text: &str, now: Duration) {
        let message = match message::parse(text) {
            Ok(message) => message,
            Err(e) => {
                // {:?} keeps control characters out of the log.
                let start: String = text.chars().take(100).collect();
                warn!("ignoring a bad message: {e}: {start:?}");
                return;
            }
        };
        // Even one that we don't use shows that the radio works.
        self.scheduler.message(now);
        let Some(message) = message else { return };

        let mmsi = match &message {
            message::Message::Ship(report) => Some(report.mmsi),
            message::Message::Time(_) => None,
        };
        let details = |tracker: &Tracker| {
            let ship = mmsi.and_then(|mmsi| tracker.ship(mmsi, now));
            ship.map_or(0, Ship::known_details)
        };
        let before = details(&self.tracker);
        let entry = self.tracker.apply(message, now);
        if let Some(mmsi) = mmsi
            && details(&self.tracker) > before
        {
            self.scheduler.details(mmsi, now);
        }
        if let Some(entry) = entry {
            self.scheduler.entered(entry.mmsi, now);
            let ship = self.tracker.ship(entry.mmsi, now);
            let name = ship.and_then(|ship| ship.report.name.as_deref());
            info!(
                "{} ({:09}) entered the geofence, {} min after startup",
                name.unwrap_or("unnamed ship"),
                entry.mmsi,
                now.as_secs() / 60
            );
        }
    }

    /// What to do now. Don't call this while a refresh is on its way.
    pub fn next(&mut self, now: Duration) -> Next {
        debug_assert!(self.showing.is_none(), "one frame at a time");
        loop {
            let request = match self.scheduler.poll(now) {
                Action::Draw(request) => request,
                Action::Wait(until) => return Next::Wait(until),
            };
            let last_message = self.scheduler.last_message();
            let snapshot = Snapshot::new(&self.tracker, request.ship, last_message, now);
            let frame = render::draw(request.screen, &snapshot, &self.map);
            self.scheduler.start(&request, now);
            if !request.even_if_unchanged && self.frame.as_ref() == Some(&frame) {
                debug!("{} is unchanged", request.screen);
                continue;
            }
            self.refreshes += 1;
            info!(
                "refresh {}: {}, {}",
                self.refreshes, request.screen, request.mode
            );
            self.frame = Some(frame.clone());
            self.showing = Some(request);
            return Next::Show(frame, request.mode);
        }
    }

    /// The frame is on the display, since this time.
    pub fn shown(&mut self, finished: Duration) {
        if let Some(request) = self.showing.take() {
            self.scheduler.finished(&request, finished);
        }
    }

    pub fn is_showing(&self) -> bool {
        self.showing.is_some()
    }
}

/// Reacts to events until the input has ended and the last frame is on the
/// display, or the output goes away.
///
/// At most one frame is on its way at a time. This way frames never queue up,
/// and each one has the latest ships.
pub fn run(
    events: &Receiver<Event>,
    frames: &Sender<(Frame, RefreshMode)>,
    clock: &Clock,
    mut core: Core,
) {
    let mut input_ended = false;
    loop {
        let mut wake_at = None;
        if !core.is_showing() {
            if input_ended {
                return;
            }
            match core.next(clock.now()) {
                Next::Show(frame, mode) => {
                    if frames.send((frame, mode)).is_err() {
                        return;
                    }
                }
                Next::Wait(until) => wake_at = Some(until),
            }
        }

        let event = match wake_at {
            Some(time) => events.recv_timeout(clock.real_time_until(time)),
            None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match event {
            Ok(Event::Message(text)) => core.receive(&text, clock.now()),
            Ok(Event::InputEnded) => input_ended = true,
            Ok(Event::Shown(finished)) => core.shown(finished),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
