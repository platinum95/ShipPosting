//! Notices when the app refreshes in a way that could harm the panel.

use std::time::Duration;

use super::RefreshMode;

/// Our minimum time between refreshes. Waveshare recommends 180 s; see
/// docs/steps/07-epaper-output.md.
pub const MIN_GAP: Duration = Duration::from_secs(5);
/// Partial refreshes allowed before a full or fast one is needed.
pub const MAX_PARTIALS: u32 = 5;

#[derive(Debug, Default)]
pub struct RefreshLimits {
    last_finished: Option<Duration>,
    partials: u32,
}

impl RefreshLimits {
    /// What would be wrong with starting a refresh now.
    pub fn check(&self, mode: RefreshMode, now: Duration) -> Vec<String> {
        let mut problems = Vec::new();
        let partial = mode == RefreshMode::Partial;
        match self.last_finished {
            None if partial => {
                problems.push("the first refresh is partial, but should be full".into());
            }
            Some(last) if now.saturating_sub(last) < MIN_GAP => problems.push(format!(
                "{mode} refresh only {:.0} s after the last one (limit {} s)",
                now.saturating_sub(last).as_secs_f64(),
                MIN_GAP.as_secs()
            )),
            _ => {}
        }
        if partial && self.partials >= MAX_PARTIALS {
            problems.push(format!(
                "{} partial refreshes in a row (limit {MAX_PARTIALS})",
                self.partials + 1
            ));
        }
        problems
    }

    pub fn finished(&mut self, mode: RefreshMode, now: Duration) {
        self.last_finished = Some(now);
        self.partials = match mode {
            RefreshMode::Partial => self.partials + 1,
            RefreshMode::Full | RefreshMode::Fast => 0,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::RefreshMode::{Full, Partial};
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn accepts_a_well_behaved_app() {
        let mut limits = RefreshLimits::default();
        for (i, mode) in [
            Full, Partial, Partial, Partial, Partial, Partial, Full, Partial,
        ]
        .into_iter()
        .enumerate()
        {
            let now = secs(i as u64 * 5);
            assert!(limits.check(mode, now).is_empty(), "refresh {i}");
            limits.finished(mode, now);
        }
    }

    #[test]
    fn notices_each_problem() {
        let mut limits = RefreshLimits::default();
        assert!(limits.check(Partial, secs(0))[0].contains("first refresh"));
        limits.finished(Full, secs(4));
        assert!(limits.check(Full, secs(7))[0].contains("only 3 s"));
        for _ in 0..5 {
            limits.finished(Partial, secs(4));
        }
        assert!(limits.check(Partial, secs(500))[0].contains("6 partial"));
        assert!(limits.check(Full, secs(500)).is_empty());
    }
}
