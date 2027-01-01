//! How far an upload is, how fast it goes, and a way to stop it.

use crate::i18n::{tr, Key};
use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The reason why an upload ended that the user has stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled {
    /// Whether something of it may still be on the server.
    pub remains: bool,
}

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(tr(Key::TransferCancelled))
    }
}

impl std::error::Error for Cancelled {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Nothing was sent yet.
    Connecting,
    Sending,
    /// Everything was sent, and the server has to say what became of it.
    Waiting,
}

type Interrupt = Box<dyn FnOnce(&Progress) + Send>;

/// Shared by an upload and those who watch it.
#[derive(Default)]
pub struct Progress {
    size: AtomicU64,
    sent: AtomicU64,
    stopped: AtomicBool,
    /// Ends what the upload may be waiting for.
    interrupt: Mutex<Option<Interrupt>>,
}

impl Progress {
    /// Of the file, or 0 as long as nothing was sent.
    pub fn size(&self) -> u64 {
        self.size.load(SeqCst)
    }

    /// What was handed to the network.
    pub fn sent(&self) -> u64 {
        self.sent.load(SeqCst)
    }

    pub fn stage(&self) -> Stage {
        match self.sent() {
            0 => Stage::Connecting,
            sent if sent < self.size() => Stage::Sending,
            _ => Stage::Waiting,
        }
    }

    /// Does not block. The upload ends soon with [`Cancelled`], or with success if
    /// it was too late.
    pub fn stop(&self) {
        self.stopped.store(true, SeqCst);
        let interrupt = self.interrupt.lock().unwrap().take();
        if let Some(interrupt) = interrupt {
            interrupt(self);
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(SeqCst)
    }

    /// To be used before each step that would leave something on the server.
    pub(crate) fn check(&self) -> Result<(), Cancelled> {
        if self.is_stopped() {
            return Err(Cancelled { remains: false });
        }
        Ok(())
    }

    /// Whatever went wrong after it was stopped is not worth telling.
    pub(crate) fn outcome<T>(&self, result: anyhow::Result<T>) -> anyhow::Result<T> {
        result.map_err(
            |e| if self.is_stopped() && !e.is::<Cancelled>() { Cancelled { remains: false }.into() } else { e },
        )
    }

    pub(crate) fn begin(&self, size: u64) {
        self.sent.store(0, SeqCst);
        self.size.store(size, SeqCst);
    }

    pub(crate) fn advance(&self, bytes: usize) {
        self.sent.fetch_add(bytes as u64, SeqCst);
    }

    /// Calls this if the upload is stopped while the result is around. There can be
    /// only one at a time.
    pub(crate) fn on_stop(&self, interrupt: impl FnOnce(&Progress) + Send + 'static) -> Watch<'_> {
        let mut own = self.interrupt.lock().unwrap();
        if self.is_stopped() {
            drop(own);
            interrupt(self);
        } else {
            *own = Some(Box::new(interrupt));
        }
        Watch(self)
    }
}

pub(crate) struct Watch<'a>(&'a Progress);

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        self.0.interrupt.lock().unwrap().take();
    }
}

/// Over which the speed is measured.
const WINDOW: Duration = Duration::from_secs(5);

/// Works out how fast an upload is from looking at it now and then.
#[derive(Default)]
pub struct Pace(VecDeque<(Instant, u64)>);

impl Pace {
    pub fn update(&mut self, now: Instant, sent: u64) {
        let samples = &mut self.0;
        if samples.back().is_some_and(|(last, _)| now.saturating_duration_since(*last) < Duration::from_millis(250)) {
            return;
        }
        samples.push_back((now, sent));
        while samples.len() > 2 && now.saturating_duration_since(samples[1].0) >= WINDOW {
            samples.pop_front();
        }
    }

    /// In bytes per second, once that can be told.
    pub fn speed(&self) -> Option<f64> {
        let ((start, before), (end, now)) = (self.0.front()?, self.0.back()?);
        let time = end.saturating_duration_since(*start);
        (time >= Duration::from_secs(1)).then(|| now.saturating_sub(*before) as f64 / time.as_secs_f64())
    }

    /// Seconds until the rest is sent as well, rounded so that they do not flicker.
    pub fn remaining(&self, rest: u64) -> Option<u32> {
        let seconds = rest as f64 / self.speed().filter(|speed| *speed > 0.0)?;
        let step = match seconds {
            s if s < 60.0 => 1.0,
            s if s < 86400.0 => 60.0,
            _ => return None,
        };
        Some(((seconds / step).ceil() * step).max(1.0) as u32)
    }
}

fn unit(bytes: u64) -> (f64, usize, &'static str) {
    match bytes {
        1_000_000_000.. => (1e9, 2, "GB"),
        1_000_000.. => (1e6, 1, "MB"),
        _ => (1e3, 0, "KB"),
    }
}

/// "1.2 MB".
pub fn amount(bytes: u64) -> String {
    let (size, digits, name) = unit(bytes);
    format!("{:.digits$} {name}", bytes as f64 / size)
}

/// "0.4 / 1.2 MB".
pub fn part_of(bytes: u64, whole: u64) -> String {
    let (size, digits, _) = unit(whole);
    format!("{:.digits$} / {}", bytes as f64 / size, amount(whole))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn stages_follow_what_was_sent() {
        let progress = Progress::default();
        assert_eq!(progress.stage(), Stage::Connecting);
        progress.begin(100);
        assert_eq!(progress.stage(), Stage::Connecting);
        progress.advance(40);
        assert_eq!((progress.stage(), progress.sent(), progress.size()), (Stage::Sending, 40, 100));
        progress.advance(60);
        assert_eq!(progress.stage(), Stage::Waiting);
    }

    #[test]
    fn stopping_interrupts_what_is_going_on() {
        let calls = Arc::new(AtomicU64::new(0));
        let count = || {
            let calls = calls.clone();
            move |_: &Progress| {
                calls.fetch_add(1, SeqCst);
            }
        };
        let progress = Progress::default();
        drop(progress.on_stop(count()));
        let watch = progress.on_stop(count());
        assert!(progress.check().is_ok() && !progress.is_stopped());
        progress.stop();
        progress.stop();
        assert_eq!(calls.load(SeqCst), 1, "only the one that is still around, and only once");
        drop(watch);
        // It may be stopped before there is anything to interrupt.
        let _watch = progress.on_stop(count());
        assert_eq!((calls.load(SeqCst), progress.check()), (2, Err(Cancelled { remains: false })));
    }

    #[test]
    fn failures_after_stopping_have_no_other_reason() {
        let progress = Progress::default();
        let fail = || Err::<(), _>(anyhow::anyhow!("broken"));
        assert_eq!(progress.outcome(fail()).unwrap_err().to_string(), "broken");
        progress.stop();
        let reason = |result: anyhow::Result<()>| *result.unwrap_err().downcast_ref::<Cancelled>().unwrap();
        assert!(!reason(progress.outcome(fail())).remains);
        assert!(reason(progress.outcome(Err(Cancelled { remains: true }.into()))).remains);
        assert!(progress.outcome(Ok(())).is_ok());
    }

    #[test]
    fn speed_is_that_of_the_last_seconds() {
        let (mut pace, start) = (Pace::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        pace.update(at(0), 0);
        pace.update(at(500), 1_000_000);
        assert_eq!((pace.speed(), pace.remaining(5)), (None, None), "too early to tell");
        // Much at first, as it only goes to the buffers of the system.
        for ms in (1000..=20_000).step_by(100) {
            pace.update(at(ms), 1_000_000 + ms * 200);
        }
        assert!((pace.speed().unwrap() - 200_000.0).abs() < 1.0, "{:?}", pace.speed());
        assert_eq!([1, 2_000_000, 20_000_000].map(|rest| pace.remaining(rest)), [Some(1), Some(10), Some(120)]);
        assert_eq!(pace.remaining(u64::MAX), None);
        for ms in (20_250..40_000).step_by(250) {
            pace.update(at(ms), 5_000_000);
        }
        assert_eq!((pace.speed(), pace.remaining(1)), (Some(0.0), None), "it is stuck");
    }

    #[test]
    fn amounts_have_a_fitting_unit() {
        assert_eq!([999, 45_600, 1_250_000, 2_345_000_000].map(amount), ["1 KB", "46 KB", "1.2 MB", "2.35 GB"]);
        assert_eq!(part_of(400_000, 12_300_000), "0.4 / 12.3 MB");
    }
}
