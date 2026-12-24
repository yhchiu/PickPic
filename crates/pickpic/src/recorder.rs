//! Work that runs while the screen changes: recording and scrolling capture.

use crate::app::{Command, Proxy};
use anyhow::{bail, ensure, Context as _, Result};
use pickpic_core::clock::Clock;
use pickpic_core::config::{Capture, Record, RecordFormat, VideoCodec};
use pickpic_core::i18n::t;
use pickpic_core::record::GifRecorder;
use pickpic_core::sound::{level, SoundFormat, SoundTrack};
use pickpic_core::stitch::{Frame, Motion, Step, Stitcher};
use pickpic_core::{Rect, RgbaImage};
use pickpic_platform::{Cast, Screen, Sound, SoundSource};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const PREPARING: u8 = 0;
const RUNNING: u8 = 1;
const STOP: u8 = 2;
const DISCARD: u8 = 3;

/// Lets the interface follow and end a background job.
#[derive(Clone, Default)]
pub struct Control(Arc<Progress>);

#[derive(Default)]
struct Progress {
    /// Otherwise it is a scrolling capture.
    recording: bool,
    /// Until the user says so, nothing starts.
    held: AtomicBool,
    state: AtomicU8,
    /// Seconds until the recording starts.
    countdown: AtomicU32,
    /// Runs from the first picture on, except during pauses.
    clock: Mutex<Clock>,
    /// The pointer has left the region of a scrolling capture.
    away: AtomicBool,
    rows: AtomicU32,
    /// Loudness of the system and the microphone in percent, plus one; 0 if it
    /// is not recorded.
    levels: [AtomicU8; 2],
}

impl Control {
    pub fn new(recording: bool) -> Self {
        Self(Arc::new(Progress { recording, ..Progress::default() }))
    }

    pub fn records(&self) -> bool {
        self.0.recording
    }

    fn clock(&self) -> MutexGuard<'_, Clock> {
        self.0.clock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The length of the recording so far.
    pub fn elapsed(&self) -> Duration {
        self.clock().elapsed(Instant::now())
    }

    /// Only recordings can be paused, and only while they run.
    pub fn toggle_pause(&self) {
        let mut clock = self.clock();
        if !self.0.recording || self.0.state.load(Ordering::Relaxed) != RUNNING {
            return;
        }
        let now = Instant::now();
        if clock.is_running() {
            clock.hold(now);
            log::debug!("recording paused");
        } else {
            clock.run(now);
            log::debug!("recording resumed");
        }
    }

    /// Has no effect on a job that is already being discarded.
    pub fn stop(&self) {
        let stop = |now| (now < STOP).then_some(STOP);
        let mut clock = self.clock();
        let _ = self.0.state.try_update(Ordering::Relaxed, Ordering::Relaxed, stop);
        clock.hold(Instant::now());
    }

    /// The job took its first picture. One that was stopped before leaves
    /// nothing to keep.
    fn begin(&self) {
        let mut clock = self.clock();
        if self.0.state.compare_exchange(PREPARING, RUNNING, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            clock.run(Instant::now());
        } else if self.0.recording {
            self.discard();
        }
    }

    /// The user first has to make room for the picture.
    pub fn hold(&self) {
        self.0.held.store(true, Ordering::Relaxed);
    }

    /// Whether it is held.
    pub fn waiting(&self) -> bool {
        self.running() && self.0.held.load(Ordering::Relaxed)
    }

    pub fn go(&self) {
        self.0.held.store(false, Ordering::Relaxed);
    }

    /// Gives the user time to get ready, unless they stop it.
    fn count_down(&self, seconds: u32) {
        let end = Instant::now() + Duration::from_secs(seconds as u64);
        while self.running() {
            let left = end.saturating_duration_since(Instant::now());
            self.0.countdown.store(left.as_secs_f64().ceil() as u32, Ordering::Relaxed);
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(LOOK));
        }
    }

    pub fn countdown(&self) -> u32 {
        self.0.countdown.load(Ordering::Relaxed)
    }

    /// Stops a recording that has reached its length; returns whether the job is
    /// to go on.
    fn go_on(&self, options: &Record) -> bool {
        if options.limit_seconds > 0 && self.elapsed() >= Duration::from_secs(options.limit_seconds as u64) {
            self.stop();
        }
        self.running()
    }

    pub fn preparing(&self) -> bool {
        self.0.state.load(Ordering::Relaxed) == PREPARING
    }

    pub fn discard(&self) {
        self.0.state.store(DISCARD, Ordering::Relaxed);
    }

    /// Neither stopped nor discarded.
    pub fn running(&self) -> bool {
        self.0.state.load(Ordering::Relaxed) < STOP
    }

    fn discarded(&self) -> bool {
        self.0.state.load(Ordering::Relaxed) == DISCARD
    }

    /// Whether the job waits: a recording for the user, a scrolling capture for
    /// the pointer to come back.
    pub fn paused(&self) -> bool {
        if self.0.recording {
            !self.preparing() && !self.clock().is_running()
        } else {
            self.0.away.load(Ordering::Relaxed)
        }
    }

    /// How loud the sounds being recorded are, from 0 to 1.
    pub fn levels(&self) -> [Option<f32>; 2] {
        let level = |level: &AtomicU8| level.load(Ordering::Relaxed).checked_sub(1).map(|v| v as f32 / 100.0);
        self.0.levels.each_ref().map(level)
    }

    /// Height of the scrolling capture so far.
    pub fn rows(&self) -> u32 {
        self.0.rows.load(Ordering::Relaxed)
    }
}

/// A finished file.
pub struct Recording {
    pub path: PathBuf,
    pub rect: Rect,
    /// What is missing, if anything is.
    pub failure: Option<String>,
}

/// Where the pictures come from.
enum Source {
    Screen(Box<Screen>),
    /// By the user, under Wayland.
    Shared(Cast),
}

impl Source {
    fn open(cast: Option<Cast>) -> Result<Self> {
        Ok(match cast {
            Some(cast) => Self::Shared(cast),
            None => Self::Screen(Box::new(Screen::open()?)),
        })
    }

    /// Whoever shares something decides on the pointer beforehand.
    fn capture(&self, rect: Rect, pointer: bool) -> Result<RgbaImage> {
        let cast = match self {
            Self::Screen(screen) => return screen.capture(rect, pointer),
            Self::Shared(cast) => cast,
        };
        let (w, h) = cast.size();
        if !cast.is_window() || (w, h) == (rect.w, rect.h) {
            return cast.capture(rect);
        }
        // The size of a video cannot change with that of the window.
        Ok(pickpic_core::scale::fit(cast.capture(Rect::new(0, 0, w, h))?, rect.w, rect.h))
    }

    /// Waits for the user if they have to make room. A recording also ends when they
    /// stop sharing the screen or close the window.
    fn wait(&self, control: &Control) {
        let waits = control.waiting();
        while control.waiting() && self.lasts(control) {
            std::thread::sleep(LOOK);
        }
        if waits && control.running() {
            // The controls may still be on their way out.
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    /// Ends the recording once there is nothing more to see. Returns whether there is.
    fn lasts(&self, control: &Control) -> bool {
        let ended = matches!(self, Self::Shared(cast) if cast.ended());
        if ended && control.running() {
            log::info!("the recording ends, as the screen is not shared any more");
            control.stop();
        }
        !ended
    }
}

/// Records until stopped; answers with [`Command::Recorded`]. Without a cast, it is the
/// screen that is recorded.
pub fn record(rect: Rect, options: Record, file: (File, PathBuf), control: Control, proxy: Proxy, cast: Option<Cast>) {
    std::thread::spawn(move || {
        let (file, path) = file;
        let result = Source::open(cast).and_then(|source| match options.format {
            RecordFormat::Gif => record_gif(&source, rect, &options, file, &control).map(|()| None),
            RecordFormat::Mp4 => {
                drop(file);
                record_mp4(&source, rect, &options, &path, &control)
            }
        });
        if result.is_err() {
            // Ends what still listens.
            control.discard();
        }
        if control.discarded() {
            let _ = std::fs::remove_file(&path);
        }
        let outcome = result.map(|failure| (!control.discarded()).then_some(Recording { path, rect, failure }));
        let _ = proxy.send_event(Command::Recorded(outcome));
    });
}

fn record_gif(source: &Source, rect: Rect, options: &Record, file: File, control: &Control) -> Result<()> {
    let mut recorder = GifRecorder::new(BufWriter::new(file), rect.w, rect.h)?;
    let tick = Duration::from_secs(1) / options.fps.max(1);
    source.wait(control);
    control.count_down(options.countdown_seconds);
    control.begin();
    while source.lasts(control) && control.go_on(options) {
        if control.paused() {
            std::thread::sleep(LOOK);
            continue;
        }
        let (began, at) = (Instant::now(), control.elapsed());
        let frame = source.capture(rect, options.include_cursor)?;
        recorder.push(frame, at.as_millis() as u64)?;
        // When encoding cannot keep up, frames are taken less often; their
        // timestamps keep the playback speed right.
        std::thread::sleep(tick.saturating_sub(began.elapsed()));
    }
    recorder.finish(control.elapsed().as_millis() as u64)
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
    let mut command = std::process::Command::new(find_ffmpeg(&options.ffmpeg_path));
    pickpic_core::program::hide_console(&mut command);
    command
}

fn no_ffmpeg(options: &Record) -> String {
    format!("MP4 recording needs ffmpeg, but {} cannot be started", find_ffmpeg(&options.ffmpeg_path).display())
}

/// Chosen by comparing them on scrolling text in full HD: the picture is about as
/// good with all three, the files of the last two are a third smaller, and
/// encoding those takes twice the time. Faster presets of H.265 lose that gain.
fn encoder(codec: VideoCodec) -> std::str::SplitWhitespace<'static> {
    match codec {
        VideoCodec::H264 => "-c:v libx264 -preset veryfast -crf 20",
        // Apple's players only know it by this tag.
        VideoCodec::H265 => "-c:v libx265 -preset veryfast -crf 26 -tag:v hvc1 -x265-params log-level=error",
        VideoCodec::Vp9 => "-c:v libvpx-vp9 -deadline realtime -cpu-used 6 -row-mt 1 -tile-columns 2 -crf 32 -b:v 0",
    }
    .split_whitespace()
}

/// `last` tells whether `path` is the finished file.
fn start_ffmpeg(rect: Rect, options: &Record, path: &Path, last: bool) -> Result<Child> {
    let mut command = ffmpeg_command(options);
    command
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-video_size", &format!("{}x{}", rect.w, rect.h), "-framerate", &options.fps.to_string()])
        .args(["-i", "-", "-an"])
        .args(encoder(options.codec))
        // Players expect 4:2:0, which needs even dimensions.
        .args(["-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-pix_fmt", "yuv420p"])
        .args(if last { FAST_START } else { &[] })
        .args(["-f", "mp4", "-y"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    command.spawn().with_context(|| no_ffmpeg(options))
}

/// Puts the table of contents first, so that players on the web can begin before
/// they have the whole file.
const FAST_START: &[&str] = &["-movflags", "+faststart"];

/// Returns what is missing from the file, if anything is.
fn record_mp4(source: &Source, rect: Rect, options: &Record, path: &Path, control: &Control) -> Result<Option<String>> {
    ensure!(rect.w >= 2 && rect.h >= 2, "the region is too small for a video");
    // Loading ffmpeg from a slow disk can take seconds. Do that before the
    // recording starts, or its beginning would be lost.
    ffmpeg_command(options).arg("-version").stdout(Stdio::null()).status().with_context(|| no_ffmpeg(options))?;
    source.wait(control);
    let mut sounds = Vec::new();
    for (sound, wanted) in [(SoundSource::System, options.system_sound), (SoundSource::Microphone, options.microphone)]
    {
        if wanted {
            sounds.push(Listener::start(sound, path, control)?);
        }
    }
    // Sound cannot be added while ffmpeg reads the pictures from its input, so
    // that happens afterwards; it takes little time, as the video stays as it is.
    let silent = Temporary(path.with_extension("video.tmp"));
    let target = if sounds.is_empty() { path } else { &silent.0 };
    control.count_down(options.countdown_seconds);
    let mut ffmpeg = start_ffmpeg(rect, options, target, sounds.is_empty())?;
    let mut input = ffmpeg.stdin.take().context("no pipe to ffmpeg")?;
    let fed = feed_video(source, rect, options, &mut input, control);
    drop(input);
    let output = ffmpeg.wait_with_output()?;
    if !output.status.success() {
        bail!("ffmpeg failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    fed?;
    if sounds.is_empty() || control.discarded() {
        return Ok(None);
    }
    let result = sounds.into_iter().map(Listener::finish).collect::<Result<Vec<_>>>().and_then(|heard| {
        add_sound(options, &silent.0, &heard, path)?;
        Ok(heard.into_iter().find_map(|heard| heard.failure))
    });
    result.or_else(|e| {
        // Better a video without sound than none.
        std::fs::rename(&silent.0, path)?;
        Ok(Some(format!("{}: {e:#}", t("The video was saved without sound", "影片已儲存，但沒有聲音"))))
    })
}

fn add_sound(options: &Record, video: &Path, sounds: &[Heard], path: &Path) -> Result<()> {
    let mut command = ffmpeg_command(options);
    command.args(["-hide_banner", "-loglevel", "error", "-i"]).arg(video);
    for sound in sounds {
        let SoundFormat { rate, channels } = sound.format;
        command.args(["-f", "s16le", "-ar", &rate.to_string(), "-ac", &channels.to_string(), "-i"]).arg(&sound.file.0);
    }
    if sounds.len() > 1 {
        // The mixer halves both to be safe, which would make them too quiet.
        command.args(["-filter_complex", "[1:a][2:a]amix=inputs=2:duration=longest,volume=2[sound]"]);
        command.args(["-map", "0:v", "-map", "[sound]"]);
    } else {
        command.args(["-map", "0:v", "-map", "1:a"]);
    }
    command.args(["-c:v", "copy", "-c:a", "aac", "-b:a", "160k", "-ar", "48000", "-ac", "2"]);
    command.args(FAST_START).args(["-f", "mp4", "-y"]).arg(path).stdin(Stdio::null());
    let output = command.output().with_context(|| no_ffmpeg(options))?;
    ensure!(output.status.success(), "ffmpeg failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    Ok(())
}

/// A file that is only needed for a while.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Records one sound while the pictures are taken.
struct Listener(std::thread::JoinHandle<Result<Heard>>);

struct Heard {
    file: Temporary,
    format: SoundFormat,
    failure: Option<String>,
}

impl Listener {
    /// Returns once the device is ready. What it hears goes to a file beside
    /// `path`, where there has to be room for the recording anyway.
    fn start(source: SoundSource, path: &Path, control: &Control) -> Result<Self> {
        let (index, extension, what) = match source {
            SoundSource::System => {
                (0, "system.tmp", t("Cannot record what the computer plays", "無法錄製電腦播放的聲音"))
            }
            SoundSource::Microphone => (1, "microphone.tmp", t("Cannot record the microphone", "無法錄製麥克風")),
        };
        let file = Temporary(path.with_extension(extension));
        let control = control.clone();
        let (ready, opened) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let sound = match open_sound(source) {
                Ok(sound) => sound,
                Err(e) => {
                    let _ = ready.send(Err(e));
                    bail!("not opened");
                }
            };
            let _ = ready.send(Ok(()));
            listen(sound, source, file, &control.0.levels[index], &control)
        });
        opened.recv().context("the thread ended").flatten().context(what)?;
        Ok(Self(thread))
    }

    fn finish(self) -> Result<Heard> {
        self.0.join().unwrap_or_else(|_| bail!("the thread that records the sound failed"))
    }
}

/// Wireless microphones take a moment before they send anything, and what is said
/// meanwhile would be lost. Speakers may be silent for as long as they like.
fn open_sound(source: SoundSource) -> Result<Sound> {
    let mut sound = Sound::open(source)?;
    if source == SoundSource::Microphone {
        let (begun, mut samples) = (Instant::now(), Vec::new());
        while samples.is_empty() && begun.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(15));
            sound.read(&mut samples)?;
        }
        log::debug!("the microphone took {} ms", begun.elapsed().as_millis());
    }
    Ok(sound)
}

fn listen(sound: Sound, source: SoundSource, file: Temporary, shown: &AtomicU8, control: &Control) -> Result<Heard> {
    let format = sound.format();
    let mut track = SoundTrack::new(BufWriter::new(File::create(&file.0)?), format);
    let (mut sound, mut samples, mut tried) = (Some(sound), Vec::new(), Instant::now());
    while control.running() {
        samples.clear();
        if let Some(Err(e)) = sound.as_mut().map(|sound| sound.read(&mut samples)) {
            log::warn!("{source:?} sound: {e:#}");
            sound = None;
        }
        if control.preparing() || control.paused() {
            track.cut();
        } else {
            track.push(&samples, control.elapsed())?;
        }
        shown.store(1 + (level(&samples) * 100.0) as u8, Ordering::Relaxed);
        // Headphones may be plugged out, and in again.
        if sound.is_none() && tried.elapsed() > Duration::from_secs(1) {
            sound = Sound::open(source).ok().filter(|sound| sound.format() == format);
            tried = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    track.finish(control.elapsed())?;
    let lost = t("The recording is saved, but a sound device went away meanwhile", "錄影已儲存，但途中有音訊裝置中斷");
    Ok(Heard { file, format, failure: sound.is_none().then(|| lost.to_owned()) })
}

fn feed_video(source: &Source, rect: Rect, options: &Record, input: &mut impl Write, control: &Control) -> Result<()> {
    // Larger than the pipe in all but tiny regions, so this returns once ffmpeg
    // is reading.
    input.write_all(source.capture(rect, options.include_cursor)?.as_raw())?;
    let mut written = 1u32;
    control.begin();
    log::debug!("video recording started");
    while source.lasts(control) && control.go_on(options) {
        if control.paused() {
            std::thread::sleep(LOOK);
            continue;
        }
        let frame = source.capture(rect, options.include_cursor)?;
        // Repeat the frame as often as needed to stay in step with the clock.
        let due = (control.elapsed().as_secs_f64() * options.fps as f64) as u32 + 1;
        while written < due {
            input.write_all(frame.as_raw())?;
            written += 1;
        }
        let next = Duration::from_secs_f64(written as f64 / options.fps as f64);
        std::thread::sleep(next.saturating_sub(control.elapsed()));
    }
    Ok(())
}

/// Why a scrolling capture ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The end of the page was reached.
    Complete,
    Stopped,
    /// Image formats and memory set a limit.
    TooTall,
    /// The page changed so much that the pieces no longer fit together.
    Lost,
    /// Nothing in the region reacts to the mouse wheel.
    Immovable,
}

/// Scrolls and stitches until the end; answers with [`Command::Scrolled`].
/// With `pausable`, moving the pointer out of the region interrupts the job, so
/// that the controls beside it can be reached.
pub fn scroll(rect: Rect, options: Capture, pausable: bool, control: Control, proxy: Proxy) {
    std::thread::spawn(move || {
        let result = scroll_now(rect, &options, pausable, &control);
        let _ = proxy.send_event(Command::Scrolled(result.map(|done| (!control.discarded()).then_some(done))));
    });
}

/// How often to look while the view may be moving.
const LOOK: Duration = Duration::from_millis(50);
/// How long a program may take to react to the wheel.
const PATIENCE: Duration = Duration::from_millis(1200);
/// A view that never comes to rest, such as a video, is used as it is.
const RESTLESS: Duration = Duration::from_secs(4);

struct View<'a> {
    screen: &'a Screen,
    rect: Rect,
    control: &'a Control,
    delay: Duration,
}

impl View<'_> {
    fn look(&self) -> Result<Frame> {
        Ok(Frame::new(self.screen.capture(self.rect, false)?))
    }

    /// Browsers glide to where they scroll and only start after a moment. Waits
    /// until the view has left `before` and come to rest again.
    fn rest(&self, before: Option<&Frame>) -> Result<Frame> {
        let begun = Instant::now();
        // What was restless before the scroll most likely still is.
        let known = |frame: &mut Frame| before.into_iter().for_each(|b| frame.inherit(b));
        let mut last = self.look()?;
        known(&mut last);
        let mut calm = 0;
        let mut left = before.is_none();
        loop {
            std::thread::sleep(LOOK);
            let mut now = self.look()?;
            known(&mut now);
            left = left || before.is_some_and(|b| b.motion_after_scroll(&now, None) != Motion::Still);
            calm = if now.rests_after(&last) { calm + 1 } else { 0 };
            last = now;
            let waited = begun.elapsed();
            let done = if left { calm >= 2 && waited >= self.delay } else { waited >= PATIENCE.max(self.delay) };
            if done || waited >= RESTLESS.max(self.delay) || self.control.discarded() {
                return Ok(last);
            }
        }
    }

    fn go_to_top(&self, mut frame: Frame) -> Result<Frame> {
        for _ in 0..500 {
            self.screen.scroll(-10)?;
            let next = self.rest(Some(&frame))?;
            let arrived = frame.motion_after_scroll(&next, None) == Motion::Still;
            frame = next;
            if arrived || !self.control.running() {
                break;
            }
        }
        Ok(frame)
    }

    fn has_pointer(&self) -> bool {
        self.screen.cursor().is_none_or(|(x, y)| self.rect.contains(x, y))
    }
}

fn scroll_now(rect: Rect, options: &Capture, pausable: bool, control: &Control) -> Result<(RgbaImage, Ending)> {
    let screen = Screen::open()?;
    let view = View { screen: &screen, rect, control, delay: Duration::from_millis(options.scroll_delay_ms as u64) };
    let place = |quarters: i32| (rect.x + rect.w as i32 * quarters / 4, rect.y + rect.h as i32 / 2);
    // The middle may be something that does not scroll, so try others as well.
    // Browsers tend to ignore the first turn of the wheel in a new place.
    let mut places = [2, 1, 3].map(place).into_iter();
    let mut aim = places.next().expect("there are three");
    screen.aim(aim)?;
    // The selector may still be fading out.
    let mut first = view.rest(None)?;
    if options.scroll_from_top {
        first = view.go_to_top(first)?;
    }
    let mut stitcher = Stitcher::new(first);
    control.begin();

    // Start gently: one notch tells how far this program scrolls.
    let (mut notches, mut idle, mut failures, mut scrolled) = (1u32, 0, 0, false);
    // Rows per notch, and how many notches the view is past the last good frame.
    let (mut pace, mut ahead) = (None, 0);
    let ending = loop {
        control.0.rows.store(stitcher.height(), Ordering::Relaxed);
        if !control.running() {
            break Ending::Stopped;
        }
        if stitcher.is_full() {
            break Ending::TooTall;
        }
        let away = !view.has_pointer();
        control.0.away.store(away && pausable, Ordering::Relaxed);
        if away && pausable {
            std::thread::sleep(LOOK);
            continue;
        } else if away {
            screen.aim(aim)?;
        }
        screen.scroll(notches as i32)?;
        let frame = view.rest(Some(stitcher.previous()))?;
        ahead += notches as i32;
        let step = stitcher.push(frame, pace.map(|rows: u32| rows * ahead as u32));
        log::debug!("scrolled {notches} notch(es): {step:?}");
        match step {
            Step::Added(rows) => {
                let rows_per_notch = rows.div_ceil(ahead as u32);
                (idle, failures, scrolled, ahead) = (0, 0, true, 0);
                pace = Some(rows_per_notch.max(pace.unwrap_or(0)));
                // Leave enough overlap even when a bar covers part of the view.
                notches = (rect.h * 3 / 5 / rows_per_notch).clamp(1, 10);
            }
            Step::Still => {
                idle += 1;
                if idle < 2 {
                    // A small step to make sure. A program that only was slow to
                    // react must not get so far that the frames do not overlap.
                    notches = 1;
                    continue;
                } else if scrolled {
                    break Ending::Complete;
                }
                let Some(next) = places.next() else { break Ending::Immovable };
                (aim, idle, ahead) = (next, 0, 0);
                screen.aim(aim)?;
            }
            Step::Behind | Step::NoMatch => {
                failures += 1;
                if failures > 6 {
                    break Ending::Lost;
                }
                if step == Step::NoMatch {
                    // Too far, perhaps: go back and take a smaller step.
                    screen.scroll(-ahead)?;
                    view.rest(None)?;
                    ahead = 0;
                }
                notches = (notches / 2).max(1);
            }
        }
    };
    log::info!("scrolling capture ended: {ending:?}, {} rows", stitcher.height());
    Ok((stitcher.finish(), ending))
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
    fn only_a_running_recording_can_be_paused() {
        let control = Control::new(true);
        control.toggle_pause();
        assert!(control.preparing() && !control.paused());
        control.begin();
        assert!(!control.paused());
        control.toggle_pause();
        let length = control.elapsed();
        assert!(control.paused() && control.running());
        control.stop();
        control.toggle_pause();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(control.elapsed(), length, "nothing is added after the pause");

        let scrolling = Control::new(false);
        scrolling.begin();
        scrolling.toggle_pause();
        assert!(!scrolling.paused());
    }

    #[test]
    fn a_recording_ends_at_its_length() {
        let options = Record { limit_seconds: 1, ..Record::default() };
        let control = Control::new(true);
        control.begin();
        assert!(control.go_on(&options));
        std::thread::sleep(Duration::from_millis(1010));
        assert!(control.go_on(&Record::default()), "no limit");
        assert!(!control.go_on(&options) && !control.discarded());
    }

    #[test]
    fn stopping_the_countdown_cancels_the_recording() {
        let control = Control::new(true);
        let other = control.clone();
        let waiting = std::thread::spawn(move || other.count_down(30));
        while control.countdown() == 0 {
            std::thread::yield_now();
        }
        control.stop();
        waiting.join().unwrap();
        control.begin();
        assert!(control.discarded());
    }

    #[test]
    fn a_held_recording_waits_for_the_user() {
        let control = Control::new(true);
        assert!(!control.waiting());
        control.hold();
        assert!(control.waiting() && control.preparing());
        control.go();
        assert!(!control.waiting() && control.preparing());
        control.hold();
        control.stop();
        assert!(!control.waiting());
        control.begin();
        assert!(control.discarded(), "there is nothing to keep");
    }

    #[test]
    fn a_missing_ffmpeg_is_explained() {
        let options = Record { ffmpeg_path: "/nonexistent/ffmpeg".into(), ..Record::default() };
        let error = start_ffmpeg(Rect::new(0, 0, 10, 10), &options, Path::new("x.mp4"), true).unwrap_err();
        assert!(format!("{error:#}").contains("MP4 recording needs ffmpeg"));
    }
}
