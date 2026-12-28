//! Prints every message of some scenarios, played one after the other, for
//! `scripts/soak.py`. Each line has the time in seconds, a tab, and the
//! message. The last line has only the time when it all ends.

use std::path::PathBuf;

use shipposting::input::sim::Scenario;

fn main() -> Result<(), String> {
    let mut start = 0.0;
    for path in std::env::args_os().skip(1).map(PathBuf::from) {
        let scenario = Scenario::load(&path)?;
        for (time, message) in scenario.messages() {
            println!("{:.3}\t{message}", start + time.as_secs_f64());
        }
        start += scenario.duration_min * 60.0;
    }
    println!("{start:.3}");
    Ok(())
}
