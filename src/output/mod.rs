//! Where frames are shown. Each output is a separate module behind one trait.

#[cfg(feature = "window")]
mod emulator;
#[cfg(feature = "epaper")]
pub mod epaper;
mod limits;
pub mod png;
#[cfg(feature = "window")]
pub mod window;

use std::fmt;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use log::warn;

use crate::app::{Event, EventSender};
use crate::clock::Clock;
use crate::frame::Frame;
use limits::RefreshLimits;
pub use limits::{MAX_PARTIALS, MIN_GAP};

/// How the panel changes to the new image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum RefreshMode {
    /// Flashes the whole panel and clears ghosting.
    Full,
    /// Like `Full`, but quicker.
    Fast,
    /// Changes only what differs, without flashing. Leaves ghosting behind.
    Partial,
}

impl RefreshMode {
    /// Waveshare's figures for the 7.5" V2 panel.
    pub fn duration(self) -> Duration {
        Duration::from_millis(match self {
            Self::Full => 4000,
            Self::Fast => 1500,
            Self::Partial => 400,
        })
    }
}

impl fmt::Display for RefreshMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Full => "full",
            Self::Fast => "fast",
            Self::Partial => "partial",
        })
    }
}

pub trait DisplayOutput {
    /// Shows a frame, returning once the refresh has finished.
    fn show(&mut self, frame: &Frame, mode: RefreshMode) -> Result<(), OutputError>;

    /// Called many times a second while there is nothing new to show.
    fn idle(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    /// Whether to keep running after the last frame, so that it can be seen.
    fn stays_open(&self) -> bool {
        false
    }
}

#[derive(Debug)]
pub enum OutputError {
    /// The user closed it.
    Closed,
    Failed(String),
}

/// Shows frames as they arrive, until the sender goes away or the output is
/// closed. Runs on the main thread, which window libraries can require.
pub fn run(
    output: &mut dyn DisplayOutput,
    frames: &Receiver<(Frame, RefreshMode)>,
    events: &EventSender,
    clock: &Clock,
) -> Result<(), OutputError> {
    const IDLE_INTERVAL: Duration = Duration::from_millis(30);
    let mut limits = RefreshLimits::default();
    loop {
        match frames.recv_timeout(IDLE_INTERVAL) {
            Ok((frame, mode)) => {
                for problem in limits.check(mode, clock.now()) {
                    warn!("{problem}");
                }
                output.show(&frame, mode)?;
                let finished = clock.now();
                limits.finished(mode, finished);
                // The core may have stopped already, which is fine.
                let _ = events.send(Event::Shown(finished));
            }
            Err(RecvTimeoutError::Timeout) => output.idle()?,
            Err(RecvTimeoutError::Disconnected) if output.stays_open() => {
                output.idle()?;
                std::thread::sleep(IDLE_INTERVAL);
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}
