//! App time, which can run faster than real time for simulations and replays.
//!
//! App time is the time since startup. Everything that measures an age, a
//! timeout or a gap uses it, so all of them speed up together.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Clock {
    start: Instant,
    speed: f64,
}

impl Clock {
    /// `speed` is how many seconds of app time pass per real second. It must be
    /// positive.
    pub fn new(speed: f64) -> Self {
        assert!(speed.is_finite() && speed > 0.0, "bad clock speed {speed}");
        Self {
            start: Instant::now(),
            speed,
        }
    }

    pub fn now(&self) -> Duration {
        self.start.elapsed().mul_f64(self.speed)
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// How long to really wait for app time to reach `time`.
    pub fn real_time_until(&self, time: Duration) -> Duration {
        time.saturating_sub(self.now()).div_f64(self.speed)
    }

    pub fn sleep_until(&self, time: Duration) {
        std::thread::sleep(self.real_time_until(time));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_faster_than_real_time() {
        let clock = Clock::new(1000.0);
        let real = Instant::now();
        clock.sleep_until(Duration::from_secs(20));
        assert!(clock.now() >= Duration::from_secs(20));
        assert!(real.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn past_times_need_no_wait() {
        let clock = Clock::new(1.0);
        assert_eq!(clock.real_time_until(Duration::ZERO), Duration::ZERO);
    }
}
