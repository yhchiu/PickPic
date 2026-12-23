//! The time axis of a recording.

use std::time::{Duration, Instant};

/// Counts the time while it runs. Everything in a recording is placed by it, so
/// that a pause leaves no gap.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    /// What had passed when it was last held.
    counted: Duration,
    since: Option<Instant>,
}

impl Clock {
    pub fn run(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    pub fn hold(&mut self, now: Instant) {
        self.counted = self.elapsed(now);
        self.since = None;
    }

    pub fn is_running(&self) -> bool {
        self.since.is_some()
    }

    pub fn elapsed(&self, now: Instant) -> Duration {
        self.counted + self.since.map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_do_not_count() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut clock = Clock::default();
        assert_eq!(clock.elapsed(at(5)), Duration::ZERO);
        clock.run(at(10));
        clock.run(at(11));
        assert_eq!(clock.elapsed(at(13)), Duration::from_secs(3));
        clock.hold(at(14));
        clock.hold(at(90));
        assert!(!clock.is_running());
        assert_eq!(clock.elapsed(at(100)), Duration::from_secs(4));
        clock.run(at(100));
        assert_eq!(clock.elapsed(at(102)), Duration::from_secs(6));
    }
}
