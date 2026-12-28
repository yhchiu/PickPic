//! What happens to a finished capture: saving and uploading, off the main thread.

use crate::app::{Command, Proxy};
use crate::recorder::Recording;
use crate::secrets::Secrets;
use anyhow::{anyhow, Result};
use pickpic_core::config::{AfterCapture, Paths, Settings, Workflow};
use pickpic_core::i18n::t;
use pickpic_core::preset::Preset;
use pickpic_core::server::Server;
use pickpic_core::transfer::Progress;
use pickpic_core::upload::{Source, Uploaded, Uploader};
use pickpic_core::{naming, output, program, RgbaImage};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where a capture came from, for file names and the history.
#[derive(Clone, Debug, Default)]
pub struct Meta {
    pub title: String,
    pub process: String,
    /// As it was at the start; `None` for the general settings.
    pub workflow: Option<Arc<Workflow>>,
    /// Just taken from the screen, so it cannot have any image effects yet.
    pub fresh: bool,
    /// Its own image effects, in place of those that the tasks name.
    pub effects: Option<Arc<Preset>>,
    /// Still open in the editor, so nothing is lost if it is not saved.
    pub open: bool,
    /// Number of the automatic captures it belongs to.
    pub auto: Option<u32>,
}

pub struct Job {
    pub image: Arc<RgbaImage>,
    pub meta: Meta,
    pub tasks: AfterCapture,
    /// Why the image effects did not work, which makes it a failure even if the
    /// rest succeeds.
    pub failure: Option<String>,
}

pub struct Saved {
    pub image: Arc<RgbaImage>,
    pub meta: Meta,
    pub path: Option<PathBuf>,
    pub tasks: AfterCapture,
    /// Why the effects, saving or one of the external programs did not work.
    pub failure: Option<String>,
}

pub fn context(settings: &Settings, meta: &Meta, width: u32, height: u32) -> naming::Context {
    naming::Context {
        window_title: meta.title.clone(),
        process: meta.process.clone(),
        counter: settings.output.counter,
        ..naming::Context::now(width, height, settings.general.zone())
    }
}

/// Applies the image effects among the tasks; answers with [`Command::Finish`] for
/// the remaining tasks, or with [`Command::EffectsFailed`].
pub fn apply_effects(image: Arc<RgbaImage>, meta: Meta, tasks: AfterCapture, settings: &Settings, proxy: Proxy) {
    let settings = settings.clone();
    std::thread::spawn(move || {
        let result = with_effects(&image, &tasks.effects, &meta, &settings);
        let _ = proxy.send_event(match result {
            Ok(image) => {
                let tasks = AfterCapture { effects: String::new(), ..tasks };
                Command::Finish(Arc::new(image), Meta { effects: None, ..meta }, tasks)
            }
            Err(e) => Command::EffectsFailed(image, meta, tasks, format!("{e:#}")),
        });
    });
}

/// For what is written on a picture that has not been counted yet.
pub fn effects_context(settings: &Settings, meta: &Meta, width: u32, height: u32) -> naming::Context {
    let ctx = context(settings, meta, width, height);
    naming::Context { counter: ctx.counter + 1, ..ctx }
}

/// `name` is that of the effects, or empty for none, unless the picture has its own.
pub fn with_effects(image: &RgbaImage, name: &str, meta: &Meta, settings: &Settings) -> Result<RgbaImage> {
    let preset = match &meta.effects {
        Some(own) => Some(&**own),
        None => settings.preset(name)?,
    };
    match preset {
        Some(preset) => preset.apply(image, &effects_context(settings, meta, image.width(), image.height())),
        None => Ok(image.clone()),
    }
}

/// Encodes and saves; answers with [`Command::Saved`].
pub fn save(job: Job, settings: &Settings, paths: &Paths, proxy: Proxy) {
    let (settings, paths) = (settings.clone(), paths.clone());
    std::thread::spawn(move || {
        let Job { image, meta, tasks, failure } = job;
        let (path, result) = if tasks.save_file {
            match save_now(&image, &meta, &settings, &paths) {
                Ok(path) => {
                    let (path, result) = run_programs(path, &tasks, &settings);
                    (Some(path), result)
                }
                Err(e) => (None, Err(e)),
            }
        } else if tasks.programs.is_empty() {
            (None, Ok(()))
        } else {
            (
                None,
                Err(anyhow!(t("External programs need the capture to be saved", "要執行外部程式，必須先儲存成檔案"))),
            )
        };
        let failure = result.err().map(|e| format!("{e:#}")).or(failure);
        let _ = proxy.send_event(Command::Saved(Saved { image, meta, path, tasks, failure }));
    });
}

/// Hands a finished recording to the external programs; answers with
/// [`Command::RecordingReady`]. One that is not as it should be is only kept.
pub fn process_recording(recording: Recording, meta: Meta, settings: &Settings, proxy: Proxy) {
    let settings = settings.clone();
    std::thread::spawn(move || {
        let Recording { mut path, rect, mut failure } = recording;
        if failure.is_none() {
            let result;
            (path, result) = run_programs(path, &settings.after_capture, &settings);
            failure = result.err().map(|e| format!("{e:#}"));
        }
        let _ = proxy.send_event(Command::RecordingReady(path, rect, meta, failure));
    });
}

fn run_programs(path: PathBuf, tasks: &AfterCapture, settings: &Settings) -> (PathBuf, Result<()>) {
    match settings.programs_for(tasks) {
        Ok(programs) => program::run_all(&programs, path),
        Err(e) => (path, Err(e)),
    }
}

pub fn save_now(image: &RgbaImage, meta: &Meta, settings: &Settings, paths: &Paths) -> Result<PathBuf> {
    let ctx = context(settings, meta, image.width(), image.height());
    let format = settings.output.format.or_png(image.width(), image.height());
    if format != settings.output.format {
        log::info!("saving as PNG, since the image is too large for {}", settings.output.format.label());
    }
    let bytes = output::encode(image, format, &settings.output.compression)?;
    output::save_unique(
        &paths.output_dir(&settings.output, &ctx),
        &naming::file_stem(&settings.output.file_name, &ctx),
        format.extension(),
        &bytes,
    )
}

pub enum Payload {
    File(PathBuf),
    /// The names of these are derived from the settings.
    Image(Arc<RgbaImage>),
    Text(String),
}

pub enum Destination {
    /// One that takes files from anybody who fills in its form.
    Web(Box<Uploader>),
    Server(Box<Server>),
}

impl Destination {
    pub fn name(&self) -> &str {
        match self {
            Self::Web(uploader) => &uploader.name,
            Self::Server(server) => &server.name,
        }
    }
}

/// An upload with all it needs, so that it can be tried again.
pub struct Delivery {
    /// These two are new for every try.
    pub id: u64,
    pub progress: Arc<Progress>,
    pub payload: Payload,
    /// History entry the link belongs to.
    pub entry: Option<i64>,
    /// Number of the automatic captures it belongs to.
    pub auto: Option<u32>,
    pub destination: Destination,
    /// For the names of the file and its folder.
    pub names: naming::Context,
    pub settings: Settings,
}

impl Delivery {
    pub fn new(
        payload: Payload,
        entry: Option<i64>,
        auto: Option<u32>,
        destination: Destination,
        names: naming::Context,
        settings: Settings,
    ) -> Self {
        Self { id: 0, progress: Arc::default(), payload, entry, auto, destination, names, settings }
    }
}

/// Answers with [`Command::Uploaded`].
pub fn upload(delivery: Box<Delivery>, secrets: Arc<Secrets>, proxy: Proxy) {
    std::thread::spawn(move || {
        let result = deliver(&delivery, &secrets);
        let _ = proxy.send_event(Command::Uploaded(delivery, result));
    });
}

fn deliver(delivery: &Delivery, secrets: &Arc<Secrets>) -> Result<Uploaded> {
    let Delivery { payload, auto, destination, names, settings, progress, .. } = delivery;
    let source = match payload {
        Payload::File(path) => Source::open(path)?,
        Payload::Image(image) => {
            let format = settings.output.format.or_png(image.width(), image.height());
            let stem = naming::file_stem(&settings.output.file_name, names);
            let bytes = output::encode(image, format, &settings.output.compression)?;
            Source::from_bytes(format!("{stem}.{}", format.extension()), bytes)
        }
        Payload::Text(text) => {
            let stem = naming::file_stem(&settings.output.file_name, names);
            Source::from_text(format!("{stem}.txt"), text.clone())
        }
    };
    let mut source = source.watched_by(progress.clone());
    match destination {
        Destination::Web(uploader) => uploader.upload(&mut source),
        Destination::Server(server) => {
            secrets.using(server, auto.is_none(), |password| server.upload(password, &mut source, names))
        }
    }
}

/// Opens a file, folder or link with the system's default program.
pub fn open_external(target: impl AsRef<std::ffi::OsStr>) {
    let target = target.as_ref().to_owned();
    std::thread::spawn(move || {
        if let Err(e) = open::that_detached(&target) {
            log::error!("cannot open {}: {e}", Path::new(&target).display());
        }
    });
}
