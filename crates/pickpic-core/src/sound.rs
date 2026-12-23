//! Keeps recorded sound in step with the picture.

use std::io::{Result, Write};
use std::time::Duration;

/// Samples have 16 bits; those of all channels at one moment lie side by side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundFormat {
    /// Moments per second.
    pub rate: u32,
    pub channels: u16,
}

/// Writes samples so that each lies where the clock of the recording was when it
/// was heard. Sound does not come evenly by itself: Windows sends nothing while
/// no program plays anything, devices drift, and there are pauses.
pub struct SoundTrack<W: Write> {
    out: W,
    format: SoundFormat,
    /// Moments written so far.
    written: u64,
    /// The next samples do not continue the last ones.
    cut: bool,
}

impl<W: Write> SoundTrack<W> {
    pub fn new(out: W, format: SoundFormat) -> Self {
        Self { out, format, written: 0, cut: true }
    }

    /// Adds samples that arrived just now, at the time `at` of the recording.
    pub fn push(&mut self, samples: &[i16], at: Duration) -> Result<()> {
        let channels = self.format.channels as usize;
        let count = (samples.len() / channels) as u64;
        if count == 0 {
            return Ok(());
        }
        // Programs are not woken up at even intervals. Correcting that would be
        // heard, unlike a tenth of a second between sound and picture.
        let slack = if std::mem::take(&mut self.cut) { 0 } else { self.format.rate as u64 / 10 };
        let (end, due) = (self.written + count, self.moments(at));
        let mut skipped = 0;
        if end > due + slack {
            skipped = (end - due).min(count);
        } else if end + slack < due {
            self.silence(due - end)?;
        }
        self.write(&samples[skipped as usize * channels..])
    }

    /// To be called during a pause.
    pub fn cut(&mut self) {
        self.cut = true;
    }

    /// Fills up to the length of the recording.
    pub fn finish(mut self, length: Duration) -> Result<()> {
        self.silence(self.moments(length).saturating_sub(self.written))?;
        self.out.flush()
    }

    fn moments(&self, time: Duration) -> u64 {
        (time.as_secs_f64() * self.format.rate as f64) as u64
    }

    fn silence(&mut self, mut count: u64) -> Result<()> {
        let second = vec![0; self.format.rate as usize * self.format.channels as usize];
        while count > 0 {
            let part = count.min(self.format.rate as u64);
            self.write(&second[..part as usize * self.format.channels as usize])?;
            count -= part;
        }
        Ok(())
    }

    fn write(&mut self, samples: &[i16]) -> Result<()> {
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.out.write_all(&bytes)?;
        self.written += (samples.len() / self.format.channels as usize) as u64;
        Ok(())
    }
}

/// How loud samples are at most, from 0 to 1. Like hearing, it counts in steps of
/// loudness: 0 stands for 60 dB below the maximum.
pub fn level(samples: &[i16]) -> f32 {
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f32 / 32768.0;
    (1.0 + peak.log10() / 3.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORMAT: SoundFormat = SoundFormat { rate: 1000, channels: 2 };

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// `count` moments, the left channel with `value` and the right one with the
    /// opposite.
    fn tone(count: usize, value: i16) -> Vec<i16> {
        [value, -value].repeat(count)
    }

    /// The left channel, as runs of equal samples.
    fn runs(bytes: &[u8]) -> Vec<(i16, usize)> {
        let mut runs: Vec<(i16, usize)> = Vec::new();
        for [a, b, c, d] in bytes.as_chunks::<4>().0 {
            let (left, right) = (i16::from_le_bytes([*a, *b]), i16::from_le_bytes([*c, *d]));
            assert_eq!(right, -left, "channels are not mixed up");
            match runs.last_mut() {
                Some((value, count)) if *value == left => *count += 1,
                _ => runs.push((left, 1)),
            }
        }
        runs
    }

    #[test]
    fn uneven_arrival_changes_nothing() {
        let mut out = Vec::new();
        let mut track = SoundTrack::new(&mut out, FORMAT);
        track.push(&tone(100, 1), ms(100)).unwrap();
        track.push(&tone(100, 2), ms(260)).unwrap();
        track.push(&tone(100, 3), ms(300)).unwrap();
        track.finish(ms(300)).unwrap();
        assert_eq!(runs(&out), [(1, 100), (2, 100), (3, 100)]);
    }

    #[test]
    fn missing_sound_becomes_silence() {
        let mut out = Vec::new();
        let mut track = SoundTrack::new(&mut out, FORMAT);
        track.push(&tone(50, 1), ms(200)).unwrap();
        track.push(&[], ms(3000)).unwrap();
        track.push(&tone(20, 2), ms(3000)).unwrap();
        track.finish(ms(4500)).unwrap();
        assert_eq!(runs(&out), [(0, 150), (1, 50), (0, 2780), (2, 20), (0, 1500)]);
    }

    #[test]
    fn what_was_heard_before_the_start_or_during_a_pause_is_left_out() {
        let mut out = Vec::new();
        let mut track = SoundTrack::new(&mut out, FORMAT);
        let mut first = tone(30, 9);
        first.extend(tone(20, 1));
        track.push(&first, ms(20)).unwrap();
        track.cut();
        track.push(&tone(40, 2), ms(50)).unwrap();
        track.finish(ms(50)).unwrap();
        assert_eq!(runs(&out), [(1, 20), (2, 30)]);
    }

    #[test]
    fn a_fast_device_does_not_run_ahead() {
        let mut out = Vec::new();
        let mut track = SoundTrack::new(&mut out, FORMAT);
        for i in 1..=1000 {
            track.push(&tone(11, 1), ms(i * 10)).unwrap();
        }
        track.finish(ms(10_000)).unwrap();
        assert!((10_000..=10_100).contains(&(out.len() / 4)), "{}", out.len() / 4);
    }

    #[test]
    fn levels_follow_loudness() {
        assert_eq!(level(&[]), 0.0);
        assert_eq!(level(&[0, 10, -20]), 0.0);
        assert_eq!(level(&[i16::MIN]), 1.0);
        assert!((level(&[3277]) - 2.0 / 3.0).abs() < 0.01, "-20 dB");
    }
}
