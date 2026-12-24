//! When automatic captures are due.

use std::time::{Duration, Instant};

/// Counts captures at regular intervals. One that takes longer than the interval
/// makes the next ones be left out rather than pile up.
#[derive(Clone, Debug)]
pub struct Schedule {
    interval: Duration,
    /// Number of captures after which it is finished; 0 for no limit.
    limit: u32,
    due: Instant,
    busy: bool,
    taken: u32,
    failed: u32,
}

impl Schedule {
    /// The first capture is due at `start`.
    pub fn new(start: Instant, interval: Duration, limit: u32) -> Self {
        let interval = interval.max(Duration::from_secs(1));
        Self { interval, limit, due: start, busy: false, taken: 0, failed: 0 }
    }

    /// `None` while the last one is still being worked on, or none is left.
    pub fn due(&self) -> Option<Instant> {
        (!self.busy && !self.is_finished()).then_some(self.due)
    }

    pub fn begin(&mut self) {
        self.busy = true;
    }

    /// The capture that has begun is through with everything.
    pub fn end(&mut self, now: Instant, kept: bool) {
        self.busy = false;
        *if kept { &mut self.taken } else { &mut self.failed } += 1;
        let late = now.saturating_duration_since(self.due).as_nanos() / self.interval.as_nanos();
        self.due += self.interval * (u32::try_from(late).unwrap_or(u32::MAX - 1) + 1);
    }

    pub fn is_finished(&self) -> bool {
        self.limit > 0 && self.taken >= self.limit
    }

    pub fn taken(&self) -> u32 {
        self.taken
    }

    pub fn failed(&self) -> u32 {
        self.failed
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn captures_keep_to_the_grid_and_late_ones_are_left_out() {
        let start = Instant::now();
        let mut schedule = Schedule::new(start, ms(2000), 0);
        assert_eq!(schedule.due(), Some(start));
        // How long each takes, and when the next one is due.
        for (end, due) in [(300, 2000), (2100, 4000), (9500, 10000), (12000, 14000)] {
            schedule.begin();
            assert_eq!(schedule.due(), None);
            schedule.end(start + ms(end), true);
            assert_eq!(schedule.due(), Some(start + ms(due)), "after {end} ms");
        }
        assert_eq!((schedule.taken(), schedule.failed()), (4, 0));
    }

    #[test]
    fn only_what_was_kept_counts_for_the_limit() {
        let start = Instant::now();
        let mut schedule = Schedule::new(start, ms(1000), 2);
        for (kept, finished) in [(true, false), (false, false), (true, true)] {
            schedule.begin();
            schedule.end(start, kept);
            assert_eq!(schedule.is_finished(), finished);
        }
        assert_eq!((schedule.due(), schedule.taken(), schedule.failed()), (None, 2, 1));
    }

    #[test]
    fn neither_no_interval_nor_a_long_sleep_does_harm() {
        let start = Instant::now();
        let mut schedule = Schedule::new(start, Duration::ZERO, 0);
        schedule.begin();
        let awake = start + Duration::from_secs(90 * 24 * 3600);
        schedule.end(awake, false);
        assert_eq!(schedule.due(), Some(awake + schedule.interval()));
    }
}
