//! When automatic captures are due, and whether they show anything new.

use crate::RgbaImage;
use std::time::{Duration, Instant};

/// By how much a channel of a pixel has to differ. Less cannot be seen, and may come
/// from a video that stands still.
const VISIBLE: u8 = 8;

/// Whether more than this part of the picture has changed.
pub fn has_changed(before: &RgbaImage, now: &RgbaImage, percent: f64) -> bool {
    if before.dimensions() != now.dimensions() {
        return true;
    }
    let pixels = before.width() as f64 * before.height() as f64;
    let ignored = (pixels * percent.clamp(0.0, 100.0) / 100.0) as usize;
    let (before, now) = (before.as_raw().as_chunks::<4>().0, now.as_raw().as_chunks::<4>().0);
    let differs = |(a, b): &(&[u8; 4], &[u8; 4])| a != b && (0..4).any(|c| a[c].abs_diff(b[c]) > VISIBLE);
    before.iter().zip(now).filter(differs).nth(ignored).is_some()
}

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
    skipped: u32,
}

impl Schedule {
    /// The first capture is due at `start`.
    pub fn new(start: Instant, interval: Duration, limit: u32) -> Self {
        let interval = interval.max(Duration::from_secs(1));
        Self { interval, limit, due: start, busy: false, taken: 0, failed: 0, skipped: 0 }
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
        *if kept { &mut self.taken } else { &mut self.failed } += 1;
        self.go_on(now);
    }

    /// The capture that has begun shows nothing new.
    pub fn skip(&mut self, now: Instant) {
        self.skipped += 1;
        self.go_on(now);
    }

    fn go_on(&mut self, now: Instant) {
        self.busy = false;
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

    pub fn skipped(&self) -> u32 {
        self.skipped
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
    fn small_changes_can_be_ignored() {
        let before = RgbaImage::from_pixel(100, 50, image::Rgba([100, 100, 100, 255]));
        let mut now = before.clone();
        assert!(!has_changed(&before, &now, 0.0));
        // Too faint to be seen, wherever it is.
        now.pixels_mut().for_each(|p| p[1] += VISIBLE);
        assert!(!has_changed(&before, &now, 0.0));
        // Five pixels of 5000 are 0.1 %.
        for x in 0..5 {
            now.put_pixel(x * 7, 9, image::Rgba([100, 120, 100, 255]));
            assert!(has_changed(&before, &now, 0.0) && !has_changed(&before, &now, 0.1));
        }
        now.put_pixel(99, 49, image::Rgba([0, 0, 0, 255]));
        assert!(has_changed(&before, &now, 0.1) && has_changed(&now, &before, 0.1));
        assert!(!has_changed(&before, &now, 100.0));
        assert!(has_changed(&before, &RgbaImage::new(50, 100), 100.0));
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
    fn what_shows_nothing_new_does_not_count() {
        let start = Instant::now();
        let mut schedule = Schedule::new(start, ms(1000), 1);
        for second in 1..4 {
            schedule.begin();
            schedule.skip(start + ms(second * 1000 - 500));
            assert_eq!(schedule.due(), Some(start + ms(second * 1000)));
        }
        assert_eq!((schedule.taken(), schedule.failed(), schedule.skipped()), (0, 0, 3));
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
