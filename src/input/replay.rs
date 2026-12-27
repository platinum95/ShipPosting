//! Recorded messages, one JSON object per line.
//!
//! Each line is timed by its `rxuxtime`, which AIS-catcher adds when run with
//! `-M T`. A line without one is delivered straight after the line before it.

use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use super::{InputError, MessageInput, MessageSink};
use crate::clock::Clock;

pub struct ReplayInput {
    lines: BufReader<File>,
}

#[derive(Deserialize)]
struct Received {
    /// Unix time in seconds.
    rxuxtime: f64,
}

impl ReplayInput {
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            lines: BufReader::new(File::open(path)?),
        })
    }
}

impl MessageInput for ReplayInput {
    fn run(self: Box<Self>, clock: &Clock, sink: &MessageSink) -> Result<(), InputError> {
        let start = clock.now();
        let mut first = None;
        for line in self.lines.split(b'\n') {
            let line =
                line.map_err(|e| InputError::Failed(format!("can't read recording: {e}")))?;
            let line = String::from_utf8_lossy(&line);
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Ok(Received { rxuxtime }) = serde_json::from_str(line) {
                let offset = rxuxtime - *first.get_or_insert(rxuxtime);
                // Fails if the recording's clock went backwards: don't wait.
                if let Ok(offset) = Duration::try_from_secs_f64(offset) {
                    clock.sleep_until(start + offset);
                }
            }
            sink.send(line.to_owned())?;
        }
        Ok(())
    }
}
