//! Where AIS messages come from. Each input is a separate module behind one
//! trait, and all of them deliver AIS-catcher's JSON as text.

pub mod replay;
pub mod sim;
pub mod udp;

use crate::app::{Event, EventSender};
use crate::clock::Clock;

pub trait MessageInput: Send {
    /// Delivers messages, at the right time by `clock`, until there are no
    /// more or the app stops.
    fn run(self: Box<Self>, clock: &Clock, sink: &MessageSink) -> Result<(), InputError>;
}

#[derive(Debug)]
pub enum InputError {
    /// The app is no longer listening.
    Stopped,
    Failed(String),
}

/// Takes messages, one JSON object at a time. They may be malformed.
pub struct MessageSink(EventSender);

impl MessageSink {
    pub fn new(events: EventSender) -> Self {
        Self(events)
    }

    pub fn send(&self, message: String) -> Result<(), InputError> {
        self.0
            .send(Event::Message(message))
            .map_err(|_| InputError::Stopped)
    }
}
