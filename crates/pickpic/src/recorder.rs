//! Work that runs while the screen changes: recording and scrolling capture.

use crate::app::{Command, Proxy};
use anyhow::{bail, ensure, Context as _, Result};
use pickpic_core::config::{Capture, Record, RecordFormat};
use pickpic_core::record::GifRecorder;
use pickpic_core::stitch::{Step, Stitcher};
use pickpic_core::{Rect, RgbaImage};
use pickpic_platform::Screen;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PREPARING: u8 = 0;
const RUNNING: u8 = 1;
const STOP: u8 = 2;
const DISCARD: u8 = 3;

/// Lets the interface end a background job.
#[derive(Clone, Default)]
pub struct Control(Arc<AtomicU8>);

impl Control {
    /// Has no effect on a job that is already being discarded.
    pub fn stop(&self) {
        let _ = self.0.try_update(Ordering::Relaxed, Ordering::Relaxed, |now| (now < STOP).then_some(STOP));
    }

    /// The job took its first picture.
    fn begin(&self) {
        let _ = self.0.compare_exchange(PREPARING, RUNNING, Ordering::Relaxed, Ordering::Relaxed);
    }

    pub fn preparing(&self) -> bool {
        self.0.load(Ordering::Relaxed) == PREPARING
    }

    pub fn discard(&self) {
        self.0.store(DISCARD, Ordering::Relaxed);
    }

    /// Neither stopped nor discarded.
    pub fn running(&self) -> bool {
        self.0.load(Ordering::Relaxed) < STOP
    }

    fn discarded(&self) -> bool {
        self.0.load(Ordering::Relaxed) == DISCARD
    }
}

/// Records until stopped; answers with [`Command::Recorded`].
pub fn record(rect: Rect, options: Record, file: (File, PathBuf), control: Control, proxy: Proxy) {
    std::thread::spawn(move || {
        let (file, path) = file;
        let result = match options.format {
            RecordFormat::Gif => record_gif(rect, &options, file, &control),
            RecordFormat::Mp4 => {
                drop(file);
                record_mp4(rect, &options, &path, &control)
            }
        };
        if result.is_err() || control.discarded() {
            let _ = std::fs::remove_file(&path);
        }
        let outcome = result.map(|()| (!control.discarded()).then_some((path, rect)));
        let _ = proxy.send_event(Command::Recorded(outcome));
    });
}

fn record_gif(rect: Rect, options: &Record, file: File, control: &Control) -> Result<()> {
    let screen = Screen::open()?;
    let mut recorder = GifRecorder::new(BufWriter::new(file), rect.w, rect.h)?;
    let tick = Duration::from_secs(1) / options.fps.max(1);
    let start = Instant::now();
    control.begin();
    while control.running() {
        let began = Instant::now();
        let frame = screen.capture(rect, options.include_cursor)?;
        recorder.push(frame, (began - start).as_millis() as u64)?;
        // When encoding cannot keep up, frames are taken less often; their
        // timestamps keep the playback speed right.
        std::thread::sleep(tick.saturating_sub(began.elapsed()));
    }
    recorder.finish(start.elapsed().as_millis() as u64)
}

/// Looks beside the executable first, then on `PATH`.
pub fn find_ffmpeg(configured: &str) -> PathBuf {
    if !configured.trim().is_empty() {
        return configured.trim().into();
    }
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(name)));
    beside.filter(|p| p.is_file()).unwrap_or_else(|| name.into())
}

fn ffmpeg_command(options: &Record) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(find_ffmpeg(&options.ffmpeg_path));
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}

fn no_ffmpeg(options: &Record) -> String {
    format!("MP4 recording needs ffmpeg, but {} cannot be started", find_ffmpeg(&options.ffmpeg_path).display())
}

fn start_ffmpeg(rect: Rect, options: &Record, path: &Path) -> Result<Child> {
    let mut command = ffmpeg_command(options);
    command
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-video_size", &format!("{}x{}", rect.w, rect.h), "-framerate", &options.fps.to_string()])
        .args(["-i", "-", "-an", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20"])
        // Players expect 4:2:0, which needs even dimensions.
        .args(["-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-y"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    command.spawn().with_context(|| no_ffmpeg(options))
}

fn record_mp4(rect: Rect, options: &Record, path: &Path, control: &Control) -> Result<()> {
    ensure!(rect.w >= 2 && rect.h >= 2, "the region is too small for a video");
    let screen = Screen::open()?;
    // Loading ffmpeg from a slow disk can take seconds. Do that before the
    // recording starts, or its beginning would be lost.
    ffmpeg_command(options).arg("-version").stdout(Stdio::null()).status().with_context(|| no_ffmpeg(options))?;
    let mut ffmpeg = start_ffmpeg(rect, options, path)?;
    let mut input = ffmpeg.stdin.take().context("no pipe to ffmpeg")?;
    let fed = feed_video(&screen, rect, options, &mut input, control);
    drop(input);
    let output = ffmpeg.wait_with_output()?;
    if !output.status.success() {
        bail!("ffmpeg failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    fed
}

fn feed_video(screen: &Screen, rect: Rect, options: &Record, input: &mut impl Write, control: &Control) -> Result<()> {
    // Larger than the pipe in all but tiny regions, so this returns once ffmpeg
    // is reading.
    input.write_all(screen.capture(rect, options.include_cursor)?.as_raw())?;
    let (start, mut written) = (Instant::now(), 1u32);
    control.begin();
    log::debug!("video recording started");
    while control.running() {
        let frame = screen.capture(rect, options.include_cursor)?;
        // Repeat the frame as often as needed to stay in step with the clock.
        let due = (start.elapsed().as_secs_f64() * options.fps as f64) as u32 + 1;
        while written < due {
            input.write_all(frame.as_raw())?;
            written += 1;
        }
        let next = start + Duration::from_secs_f64(written as f64 / options.fps as f64);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    Ok(())
}

/// Scrolls and stitches until the end; answers with [`Command::Scrolled`].
pub fn scroll(rect: Rect, options: Capture, control: Control, proxy: Proxy) {
    std::thread::spawn(move || {
        let result = scroll_now(rect, &options, &control);
        let _ = proxy.send_event(Command::Scrolled(result.map(|image| (!control.discarded()).then_some(image))));
    });
}

fn scroll_now(rect: Rect, options: &Capture, control: &Control) -> Result<RgbaImage> {
    let screen = Screen::open()?;
    let at = (rect.x + rect.w as i32 / 2, rect.y + rect.h as i32 / 2);
    let delay = Duration::from_millis(options.scroll_delay_ms as u64);
    let mut stitcher = Stitcher::new(screen.capture(rect, false)?);
    control.begin();
    // Start gently: one notch tells how far this program scrolls.
    let (mut notches, mut stalled, mut unmatched) = (1, 0, 0);
    for step in 0..options.scroll_max_frames {
        // Moving the mouse is the natural way to interrupt.
        let moved = step > 0 && screen.cursor().is_some_and(|c| (c.0 - at.0).abs() + (c.1 - at.1).abs() > 5);
        if moved || !control.running() {
            break;
        }
        screen.scroll_down(at, notches)?;
        std::thread::sleep(delay);
        match stitcher.push(screen.capture(rect, false)?) {
            Step::Added(rows) => {
                (stalled, unmatched) = (0, 0);
                // Aim for steps of about half the visible height.
                let per_notch = (rows / notches).max(1);
                notches = (rect.h / 2 / per_notch).clamp(1, 10);
            }
            Step::End => {
                stalled += 1;
                if stalled == 2 {
                    break;
                }
            }
            Step::NoMatch => {
                // Perhaps a smooth scroll was still moving; look again once.
                unmatched += 1;
                std::thread::sleep(delay);
                if unmatched == 2 || stitcher.push(screen.capture(rect, false)?) == Step::NoMatch {
                    log::info!("scrolling capture stopped: the view changed completely");
                    break;
                }
            }
        }
    }
    Ok(stitcher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_does_not_rescue_a_discarded_recording() {
        let control = Control::default();
        assert!(control.running() && control.preparing());
        control.begin();
        assert!(control.running() && !control.preparing());
        control.stop();
        control.begin();
        assert!(!control.running() && !control.discarded());
        control.discard();
        control.stop();
        assert!(control.discarded());
    }

    #[test]
    fn a_missing_ffmpeg_is_explained() {
        let options = Record { ffmpeg_path: "/nonexistent/ffmpeg".into(), ..Record::default() };
        let error = start_ffmpeg(Rect::new(0, 0, 10, 10), &options, Path::new("x.mp4")).unwrap_err();
        assert!(format!("{error:#}").contains("MP4 recording needs ffmpeg"));
    }
}
