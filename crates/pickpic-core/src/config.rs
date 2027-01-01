//! User settings, stored as TOML. Unknown keys are ignored and missing ones take
//! their default, so files survive both upgrades and downgrades.

use crate::combine::Combine;
use crate::i18n::{fmt, t, tr, Key, Locale};
use crate::lookup::Site;
use crate::naming::Context;
use crate::output::{self, Compression, Format};
use crate::preset::{Effect, Fit, Preset};
use crate::print::PrintOptions;
use crate::program::Program;
use crate::server::Server;
use crate::split::Split;
use crate::timezone::Zone;
use crate::RgbaImage;
use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    #[serde(alias = "en")]
    English,
    #[serde(alias = "zh-tw", alias = "zh-TW")]
    TraditionalChinese,
    #[serde(alias = "zh-cn", alias = "zh-CN")]
    SimplifiedChinese,
    #[serde(alias = "ja")]
    Japanese,
    #[serde(alias = "ko")]
    Korean,
    #[default]
    #[serde(other)]
    Auto,
}

impl Language {
    pub const ALL: [Language; 6] = [
        Language::Auto,
        Language::English,
        Language::TraditionalChinese,
        Language::SimplifiedChinese,
        Language::Japanese,
        Language::Korean,
    ];

    /// The concrete locale requested by this setting for `system_locale`.
    pub fn resolve(self, system_locale: &str) -> Locale {
        match self {
            Language::Auto => Locale::from_system_locale(system_locale),
            Language::English => Locale::En,
            Language::TraditionalChinese => Locale::ZhTw,
            Language::SimplifiedChinese => Locale::ZhCn,
            Language::Japanese => Locale::Ja,
            Language::Korean => Locale::Ko,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Language::Auto => tr(Key::GeneralLanguageAuto),
            Language::English => Locale::En.native_name(),
            Language::TraditionalChinese => Locale::ZhTw.native_name(),
            Language::SimplifiedChinese => Locale::ZhCn.native_name(),
            Language::Japanese => Locale::Ja.native_name(),
            Language::Korean => Locale::Ko.native_name(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RecordFormat {
    #[default]
    Gif,
    Mp4,
}

/// How the pictures of MP4 files are compressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VideoCodec {
    #[default]
    H264,
    H265,
    Vp9,
}

/// Everything a hotkey, tray entry, button or command line can trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Region,
    Fullscreen,
    Monitor,
    Window,
    LastRegion,
    Scrolling,
    Record,
    ColorPicker,
    ScanQr,
    ReadText,
    PinRegion,
    Ruler,
    /// Starts or ends captures at regular intervals.
    AutoCapture,
    /// Pauses or resumes the recording in progress.
    Pause,
    /// Shows what is on the clipboard, to upload it.
    UploadClipboard,
}

impl Action {
    pub const ALL: [Action; 15] = [
        Action::Region,
        Action::Fullscreen,
        Action::Monitor,
        Action::Window,
        Action::LastRegion,
        Action::Scrolling,
        Action::Record,
        Action::ColorPicker,
        Action::ScanQr,
        Action::ReadText,
        Action::PinRegion,
        Action::Ruler,
        Action::AutoCapture,
        Action::Pause,
        Action::UploadClipboard,
    ];

    /// Those that take a picture or do something with one place on the screen.
    /// They have a tile and can be the action of a workflow.
    pub fn starting() -> impl Iterator<Item = Action> {
        Self::ALL
            .into_iter()
            .filter(|action| !matches!(action, Action::Pause | Action::AutoCapture | Action::UploadClipboard))
    }

    /// Whether it can be done again and again without anybody around.
    pub fn repeats(self) -> bool {
        matches!(self, Action::Fullscreen | Action::Monitor | Action::Window | Action::Region | Action::LastRegion)
    }

    /// Stable identifier used on the command line and in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Action::Region => "region",
            Action::Fullscreen => "fullscreen",
            Action::Monitor => "monitor",
            Action::Window => "window",
            Action::LastRegion => "last-region",
            Action::Scrolling => "scrolling",
            Action::Record => "record",
            Action::ColorPicker => "color-picker",
            Action::ScanQr => "scan-qr",
            Action::ReadText => "read-text",
            Action::PinRegion => "pin-region",
            Action::Ruler => "ruler",
            Action::AutoCapture => "auto-capture",
            Action::Pause => "pause",
            Action::UploadClipboard => "upload-clipboard",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::Region => t("Region", "區域"),
            Action::Fullscreen => t("Full screen", "全螢幕"),
            Action::Monitor => t("Current monitor", "目前螢幕"),
            Action::Window => t("Active window", "作用中視窗"),
            Action::LastRegion => t("Last region", "上次區域"),
            Action::Scrolling => t("Scrolling capture", "捲動擷取"),
            Action::Record => t("Screen recording", "螢幕錄影"),
            Action::ColorPicker => t("Color picker", "螢幕取色"),
            Action::ScanQr => t("Scan QR code", "掃描 QR Code"),
            Action::ReadText => t("Read text (OCR)", "辨識文字"),
            Action::PinRegion => t("Pin region to screen", "將區域釘選在螢幕上"),
            Action::Ruler => t("Ruler", "螢幕尺規"),
            Action::AutoCapture => t("Start or stop auto capture", "開始或停止自動擷取"),
            Action::Pause => t("Pause or resume the recording", "暫停或繼續錄影"),
            Action::UploadClipboard => t("Upload the clipboard", "上傳剪貼簿"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Language,
    pub theme: Theme,
    /// Keep running in the tray when the main window is closed.
    pub close_to_tray: bool,
    pub start_hidden: bool,
    /// Empty follows the system, otherwise as understood by
    /// [`Zone::parse`](crate::timezone::Zone::parse).
    pub timezone: String,
    /// Shows text that was read in a window, rather than only copying it.
    pub show_text: bool,
    /// Lets the ruler find edges under the pointer rather than windows.
    pub ruler_edges: bool,
}

impl General {
    pub fn zone(&self) -> Zone {
        Zone::of(&self.timezone)
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Language::Auto,
            theme: Theme::Dark,
            close_to_tray: true,
            start_hidden: false,
            timezone: String::new(),
            show_text: true,
            ruler_edges: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Capture {
    pub include_cursor: bool,
    pub delay_seconds: u32,
    /// Finish as soon as the mouse button is released instead of waiting for a
    /// confirmation.
    pub quick_select: bool,
    pub detect_windows: bool,
    /// Also buttons, panels and the like in them.
    pub detect_parts: bool,
    pub show_magnifier: bool,
    /// Least time between two pictures of a scrolling capture, for content that
    /// loads late.
    pub scroll_delay_ms: u32,
    /// Go to the top of the page before a scrolling capture.
    pub scroll_from_top: bool,
}

impl Default for Capture {
    fn default() -> Self {
        Self {
            include_cursor: false,
            delay_seconds: 0,
            quick_select: true,
            detect_windows: true,
            detect_parts: true,
            show_magnifier: true,
            scroll_delay_ms: 350,
            scroll_from_top: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Output {
    /// `None` means `<Pictures>/PickPic`.
    pub directory: Option<PathBuf>,
    pub subfolder: String,
    pub file_name: String,
    pub format: Format,
    /// JPEG in place of files that get larger than so many KiB.
    pub jpeg_if_large: bool,
    pub large_kb: u32,
    /// Another file beside each picture, with a small one that is at most so large; 0
    /// for no limit.
    pub thumbnail: bool,
    pub thumbnail_width: u32,
    pub thumbnail_height: u32,
    #[serde(flatten)]
    pub compression: Compression,
    /// Shared by everything; that of a workflow is ignored.
    #[serde(skip_serializing_if = "is_zero")]
    pub counter: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl Default for Output {
    fn default() -> Self {
        Self {
            directory: None,
            subfolder: "%y-%mo".into(),
            file_name: "%y%mo%d_%h%mi%s_%ra{6}".into(),
            format: Format::Png,
            jpeg_if_large: false,
            large_kb: 2048,
            thumbnail: false,
            thumbnail_width: 200,
            thumbnail_height: 0,
            compression: Compression::default(),
            counter: 0,
        }
    }
}

impl Output {
    pub const LARGEST_KB: u32 = 1 << 20;

    /// The picture as a file in the chosen format, or in another if it does not fit into
    /// that one or gets too large.
    pub fn encode(&self, image: &RgbaImage) -> Result<(Format, Vec<u8>)> {
        let (w, h) = image.dimensions();
        let format = self.format.or_png(w, h);
        if format != self.format {
            log::info!("saving as PNG, since the image is too large for {}", self.format.label());
        }
        let bytes = output::encode(image, format, &self.compression)?;
        let large = bytes.len() > self.large_kb as usize * 1024;
        if self.jpeg_if_large && large && format != Format::Jpeg && Format::Jpeg.fits(w, h) {
            let smaller = output::encode(image, Format::Jpeg, &self.compression)?;
            if smaller.len() < bytes.len() {
                log::info!("saving as JPEG, since {} bytes are too many", bytes.len());
                return Ok((Format::Jpeg, smaller));
            }
        }
        Ok((format, bytes))
    }

    /// Saves a small picture beside the one that was saved to `path`, if that is wanted.
    pub fn save_thumbnail(&self, image: &RgbaImage, path: &Path) -> Result<()> {
        if !self.thumbnail {
            return Ok(());
        }
        let limit = Effect::Fit(Fit { width: self.thumbnail_width, height: self.thumbnail_height });
        let names = Context::now(image.width(), image.height(), Zone::System);
        let small = Preset { name: String::new(), steps: vec![limit] }.apply(image, &names)?;
        let format = Format::from_path(path).unwrap_or_default();
        let bytes = output::encode(&small, format, &self.compression)?;
        let stem = format!("{}-thumbnail", path.file_stem().unwrap_or_default().to_string_lossy());
        output::save_unique(path.parent().unwrap_or(Path::new("")), &stem, format.extension(), &bytes)?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AfterCapture {
    pub open_editor: bool,
    pub save_file: bool,
    pub copy_image: bool,
    /// The saved file itself, to paste it into a folder or a mail.
    pub copy_file: bool,
    pub copy_path: bool,
    pub upload: bool,
    /// Shows what and where to first.
    pub ask_upload: bool,
    pub pin: bool,
    /// Shows the page first.
    pub print: bool,
    pub read_text: bool,
    pub notify: bool,
    /// Name of the image effects to apply first; empty for none.
    pub effects: String,
    /// Names of the external programs to run on the saved file. They run in the
    /// order of [`Settings::programs`].
    pub programs: Vec<String>,
}

impl AfterCapture {
    /// No task at all, as a base for picking single ones.
    pub const NOTHING: Self = Self {
        open_editor: false,
        save_file: false,
        copy_image: false,
        copy_file: false,
        copy_path: false,
        upload: false,
        ask_upload: false,
        pin: false,
        print: false,
        read_text: false,
        notify: false,
        effects: String::new(),
        programs: Vec::new(),
    };

    pub fn copy_only() -> Self {
        Self { copy_image: true, notify: true, ..Self::NOTHING }
    }

    pub fn save_only() -> Self {
        Self { save_file: true, notify: true, ..Self::NOTHING }
    }

    /// For captures nobody asked for at this moment: they are kept in any case,
    /// but nothing gets in the way of what the user is doing.
    pub fn unattended(self) -> Self {
        let Self { upload, effects, programs, .. } = self;
        Self { save_file: true, upload, effects, programs, ..Self::NOTHING }
    }
}

impl Default for AfterCapture {
    fn default() -> Self {
        Self {
            open_editor: false,
            save_file: true,
            copy_image: true,
            copy_file: false,
            copy_path: false,
            upload: false,
            ask_upload: false,
            pin: false,
            print: false,
            read_text: false,
            notify: true,
            effects: String::new(),
            programs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Upload {
    /// Name of the destination; empty while none is chosen. Nothing leaves the
    /// machine until the user picks one.
    pub destination: String,
    pub imgur_client_id: String,
    pub open_url: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub format: RecordFormat,
    pub codec: VideoCodec,
    pub fps: u32,
    pub include_cursor: bool,
    /// What the computer plays. GIF files have no sound.
    pub system_sound: bool,
    pub microphone: bool,
    /// Time to get ready after choosing the region.
    pub countdown_seconds: u32,
    /// Length after which the recording ends by itself; 0 for no limit.
    pub limit_seconds: u32,
    /// Empty means "find ffmpeg on PATH or beside the executable".
    pub ffmpeg_path: String,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            format: RecordFormat::Gif,
            codec: VideoCodec::H264,
            fps: 12,
            include_cursor: true,
            system_sound: false,
            microphone: false,
            countdown_seconds: 0,
            limit_seconds: 0,
            ffmpeg_path: String::new(),
        }
    }
}

/// Captures at regular intervals.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoCapture {
    /// One that [repeats](Action::repeats).
    pub action: Action,
    /// Name of a workflow to run instead; empty for none.
    pub workflow: String,
    pub interval_seconds: u32,
    /// Number of captures after which it ends; 0 for no limit.
    pub limit: u32,
    /// Leaves out what looks like the last one that was kept.
    pub skip_unchanged: bool,
    /// Up to which part of the picture a change does not count.
    pub ignored_percent: f64,
}

impl AutoCapture {
    /// A day.
    pub const LONGEST: u32 = 24 * 60 * 60;
}

impl Default for AutoCapture {
    fn default() -> Self {
        Self {
            action: Action::Fullscreen,
            workflow: String::new(),
            interval_seconds: 60,
            limit: 0,
            skip_unchanged: false,
            ignored_percent: 0.1,
        }
    }
}

/// A named way to capture, with a hotkey and settings of its own. The parts
/// that are absent follow the general settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workflow {
    /// Unique, since hotkeys, the tray and the command line refer to it.
    pub name: String,
    pub action: Action,
    pub hotkey: String,
    /// Upload destination.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_capture: Option<AfterCapture>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<Capture>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<Output>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<Record>,
}

impl Default for Workflow {
    fn default() -> Self {
        Self {
            name: String::new(),
            action: Action::Region,
            hotkey: String::new(),
            destination: None,
            after_capture: None,
            capture: None,
            output: None,
            record: None,
        }
    }
}

/// What a hotkey, button or command starts.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trigger {
    /// With the general settings.
    Action(Action),
    /// By name.
    Workflow(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub general: General,
    pub capture: Capture,
    pub output: Output,
    pub after_capture: AfterCapture,
    pub upload: Upload,
    pub record: Record,
    pub auto_capture: AutoCapture,
    pub combine: Combine,
    pub split: Split,
    pub print: PrintOptions,
    pub hotkeys: BTreeMap<Action, String>,
    pub effects: Vec<Preset>,
    pub programs: Vec<Program>,
    pub servers: Vec<Server>,
    /// Where text can be sent that was read in a picture.
    pub sites: Vec<Site>,
    pub workflows: Vec<Workflow>,
}

impl Default for Settings {
    fn default() -> Self {
        let hotkeys = [
            (Action::Region, "Ctrl+PrintScreen"),
            (Action::Fullscreen, "PrintScreen"),
            (Action::Window, "Alt+PrintScreen"),
            (Action::Record, "Shift+PrintScreen"),
        ];
        Self {
            general: General::default(),
            capture: Capture::default(),
            output: Output::default(),
            after_capture: AfterCapture::default(),
            upload: Upload::default(),
            record: Record::default(),
            auto_capture: AutoCapture::default(),
            combine: Combine::default(),
            split: Split::default(),
            print: PrintOptions::default(),
            hotkeys: hotkeys.into_iter().map(|(a, k)| (a, k.to_owned())).collect(),
            effects: Vec::new(),
            programs: Vec::new(),
            servers: Vec::new(),
            sites: Site::usual(),
            workflows: Vec::new(),
        }
    }
}

impl Settings {
    /// The settings that apply to a workflow.
    pub fn with(&self, workflow: Option<&Workflow>) -> Self {
        let mut settings = self.clone();
        let Some(workflow) = workflow.cloned() else { return settings };
        if let Some(destination) = workflow.destination {
            settings.upload.destination = destination;
        }
        if let Some(after_capture) = workflow.after_capture {
            settings.after_capture = after_capture;
        }
        if let Some(capture) = workflow.capture {
            settings.capture = capture;
        }
        if let Some(output) = workflow.output {
            settings.output = Output { counter: self.output.counter, ..output };
        }
        if let Some(record) = workflow.record {
            settings.record = record;
            if settings.record.ffmpeg_path.trim().is_empty() {
                settings.record.ffmpeg_path.clone_from(&self.record.ffmpeg_path);
            }
        }
        settings
    }

    pub fn workflow(&self, name: &str) -> Option<&Workflow> {
        self.workflows.iter().find(|w| w.name == name)
    }

    /// Everything that can have a hotkey, with the one it has.
    pub fn triggers(&self) -> Vec<(Trigger, &str)> {
        let actions = self.hotkeys.iter().map(|(action, key)| (Trigger::Action(*action), key.as_str()));
        let workflows = self.workflows.iter().map(|w| (Trigger::Workflow(w.name.clone()), w.hotkey.as_str()));
        actions.chain(workflows).collect()
    }

    fn all_tasks(&mut self) -> impl Iterator<Item = &mut AfterCapture> {
        let own = self.workflows.iter_mut().filter_map(|w| w.after_capture.as_mut());
        std::iter::once(&mut self.after_capture).chain(own)
    }

    /// Reads the settings. A file that cannot be parsed is moved aside rather
    /// than overwritten, and defaults are used.
    pub fn load(path: &Path) -> Self {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    log::warn!("cannot read settings: {e}");
                }
                return Self::default();
            }
        };
        match toml::from_str::<Self>(&text) {
            Ok(settings) => settings.clamped(),
            Err(e) => {
                let backup = path.with_extension("toml.invalid");
                log::error!("settings are invalid, keeping a copy in {}: {e}", backup.display());
                let _ = std::fs::rename(path, backup);
                Self::default()
            }
        }
    }

    /// What is captured at regular intervals.
    pub fn auto_trigger(&self) -> Trigger {
        let AutoCapture { action, workflow, .. } = &self.auto_capture;
        if workflow.is_empty() {
            Trigger::Action(*action)
        } else {
            Trigger::Workflow(workflow.clone())
        }
    }

    /// The programs these tasks ask for. One that no longer exists is an error
    /// rather than skipped, as it may have been there to hide something.
    pub fn programs_for(&self, tasks: &AfterCapture) -> Result<Vec<Program>> {
        if let Some(name) = tasks.programs.iter().find(|name| !self.programs.iter().any(|p| p.name == **name)) {
            anyhow::bail!("{}", fmt::config_missing_program(name));
        }
        Ok(self.programs.iter().filter(|p| tasks.programs.contains(&p.name)).cloned().collect())
    }

    /// Keeps the tasks that refer to the program intact.
    pub fn rename_program(&mut self, index: usize, name: String) {
        let old = std::mem::replace(&mut self.programs[index].name, name.clone());
        for used in self.all_tasks().flat_map(|tasks| &mut tasks.programs).filter(|used| **used == old) {
            used.clone_from(&name);
        }
    }

    pub fn remove_program(&mut self, index: usize) {
        let removed = self.programs.remove(index);
        self.all_tasks().for_each(|tasks| tasks.programs.retain(|name| *name != removed.name));
    }

    /// The image effects of this name, if it is one. As with programs, it is an
    /// error if they no longer exist: a watermark may be a must.
    pub fn preset(&self, name: &str) -> Result<Option<&Preset>> {
        if name.is_empty() {
            return Ok(None);
        }
        let found = self.effects.iter().find(|preset| preset.name == name);
        let missing = || fmt::config_missing_effects(name);
        found.map(Some).with_context(missing)
    }

    /// Keeps the tasks that refer to the effects intact.
    pub fn rename_preset(&mut self, index: usize, name: String) {
        let old = std::mem::replace(&mut self.effects[index].name, name.clone());
        self.all_tasks().filter(|tasks| tasks.effects == old).for_each(|tasks| tasks.effects.clone_from(&name));
    }

    pub fn remove_preset(&mut self, index: usize) {
        let removed = self.effects.remove(index);
        self.all_tasks().filter(|tasks| tasks.effects == removed.name).for_each(|tasks| tasks.effects.clear());
    }

    /// Everywhere a destination can be chosen, by name.
    fn all_destinations(&mut self) -> impl Iterator<Item = &mut String> {
        let own = self.workflows.iter_mut().filter_map(|w| w.destination.as_mut());
        std::iter::once(&mut self.upload.destination).chain(own)
    }

    /// Keeps the choices of this server intact.
    pub fn rename_server(&mut self, index: usize, name: String) {
        let old = std::mem::replace(&mut self.servers[index].name, name.clone());
        self.all_destinations().filter(|chosen| **chosen == old).for_each(|chosen| chosen.clone_from(&name));
    }

    /// Its fingerprint holds for every other one at the same place.
    pub fn confirm_server(&mut self, server: &Server) {
        let identity = server.identity();
        for own in self.servers.iter_mut().filter(|own| own.identity() == identity) {
            own.fingerprint.clone_from(&server.fingerprint);
        }
    }

    pub fn remove_server(&mut self, index: usize) -> Server {
        let removed = self.servers.remove(index);
        self.all_destinations().filter(|chosen| **chosen == removed.name).for_each(String::clear);
        removed
    }

    /// The first of "base 1", "base 2" and so on that is not taken.
    pub fn free_name(&self, base: &str, taken: impl Fn(&Self, &str) -> bool) -> String {
        (1..).map(|n| format!("{base} {n}")).find(|name| !taken(self, name)).expect("the numbers do not run out")
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_private(path, toml::to_string_pretty(self)?.as_bytes())
    }

    fn clamped(mut self) -> Self {
        let own = &mut self.workflows;
        for output in std::iter::once(&mut self.output).chain(own.iter_mut().filter_map(|w| w.output.as_mut())) {
            output.compression = output.compression.clone().clamped();
            output.large_kb = output.large_kb.clamp(1, Output::LARGEST_KB);
        }
        for record in std::iter::once(&mut self.record).chain(own.iter_mut().filter_map(|w| w.record.as_mut())) {
            record.fps = record.fps.clamp(1, 60);
        }
        for capture in std::iter::once(&mut self.capture).chain(own.iter_mut().filter_map(|w| w.capture.as_mut())) {
            capture.delay_seconds = capture.delay_seconds.min(60);
            capture.scroll_delay_ms = capture.scroll_delay_ms.clamp(50, 5000);
        }
        let auto = &mut self.auto_capture;
        auto.interval_seconds = auto.interval_seconds.clamp(1, AutoCapture::LONGEST);
        self
    }
}

/// Where files live. A `portable` file beside the executable keeps everything
/// in that directory.
#[derive(Clone, Debug)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
    pub pictures: PathBuf,
}

/// Per-user base directories, as reported by the system.
#[derive(Clone, Debug, Default)]
pub struct UserDirs {
    pub config: Option<PathBuf>,
    pub data: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
}

impl Paths {
    pub fn discover(user: UserDirs) -> Self {
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned));
        if let Some(dir) = exe_dir.filter(|d| d.join("portable").exists()) {
            return Self { config: dir.join("config"), data: dir.join("data"), pictures: dir.join("Screenshots") };
        }
        let or_temp = |dir: Option<PathBuf>| dir.unwrap_or_else(std::env::temp_dir);
        Self {
            config: or_temp(user.config).join("pickpic"),
            data: or_temp(user.data).join("pickpic"),
            pictures: or_temp(user.pictures).join("PickPic"),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.toml")
    }

    pub fn uploaders_dir(&self) -> PathBuf {
        self.config.join("uploaders")
    }

    /// Pictures of the user's own to stamp with.
    pub fn stamps_dir(&self) -> PathBuf {
        self.config.join("stamps")
    }

    pub fn history_file(&self) -> PathBuf {
        self.data.join("history.jsonl")
    }

    /// What the desktop gave us to share the same screen again without asking.
    pub fn share_file(&self) -> PathBuf {
        self.data.join("shared-screen")
    }

    /// Directory for a capture taken now, following the subfolder pattern.
    pub fn output_dir(&self, output: &Output, ctx: &crate::naming::Context) -> PathBuf {
        let root = output.directory.clone().unwrap_or_else(|| self.pictures.clone());
        output
            .subfolder
            .split(['/', '\\'])
            .filter(|part| !matches!(part.trim(), "" | "." | ".."))
            .fold(root, |dir, part| dir.join(crate::naming::file_stem(part, ctx)))
    }
}

/// Writes through a temporary file so a crash never leaves a truncated file.
/// The contents may hold API tokens, hence mode 0600.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("path has no parent")?;
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp).with_context(|| format!("cannot write {}", tmp.display()))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path).with_context(|| format!("cannot replace {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unattended_captures_are_kept_and_disturb_nobody() {
        let usual = AfterCapture {
            open_editor: true,
            save_file: false,
            pin: true,
            read_text: true,
            copy_file: true,
            copy_path: true,
            upload: true,
            ask_upload: true,
            effects: "Web".into(),
            programs: vec!["Shrink".into()],
            ..AfterCapture::default()
        };
        let expected = AfterCapture {
            save_file: true,
            upload: true,
            effects: "Web".into(),
            programs: vec!["Shrink".into()],
            ..AfterCapture::NOTHING
        };
        assert_eq!(usual.unattended(), expected);
    }

    #[test]
    fn auto_capture_runs_an_action_or_a_workflow() {
        let mut settings: Settings =
            toml::from_str("[auto_capture]\ninterval_seconds = 0\naction = \"monitor\"").unwrap();
        settings = settings.clamped();
        assert_eq!(settings.auto_capture.interval_seconds, 1);
        assert_eq!(settings.auto_trigger(), Trigger::Action(Action::Monitor));
        settings.auto_capture.workflow = "Watch".into();
        assert_eq!(settings.auto_trigger(), Trigger::Workflow("Watch".into()));
        assert!(Action::ALL.into_iter().filter(|a| a.repeats()).all(|a| Action::starting().any(|b| a == b)));
    }

    #[test]
    fn round_trips_through_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/settings.toml");
        let mut settings = Settings::default();
        settings.output.counter = 7;
        settings.general.language = Language::TraditionalChinese;
        settings.hotkeys.insert(Action::LastRegion, "Ctrl+Shift+L".into());
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn thumbnails_are_put_beside_the_picture() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot (2).jpg");
        let image = RgbaImage::from_pixel(400, 300, output::rgb(200, 100, 50));
        let mut output = Output::default();
        output.save_thumbnail(&image, &path).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "only if it is wanted");
        output.thumbnail = true;
        output.save_thumbnail(&image, &path).unwrap();
        // Small pictures get one as well, but it is not made larger.
        output.save_thumbnail(&output::crop(&image, 0, 0, 80, 60), &path).unwrap();
        for (name, size) in [("shot (2)-thumbnail.jpg", (200, 150)), ("shot (2)-thumbnail (2).jpg", (80, 60))] {
            let bytes = std::fs::read(dir.path().join(name)).unwrap();
            assert_eq!(output::decode(&bytes).unwrap().dimensions(), size, "{name}");
            assert!(bytes.starts_with(&[0xFF, 0xD8]), "{name} has the format of the picture");
        }
    }

    #[test]
    fn large_files_become_jpeg_if_that_helps() {
        // Noise is hard for PNG; one color is not.
        let mut state = 1u32;
        let noise = RgbaImage::from_fn(200, 100, |_, _| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgba([(state >> 24) as u8, (state >> 16) as u8, (state >> 8) as u8, 255])
        });
        let plain = RgbaImage::from_pixel(200, 100, output::rgb(1, 2, 3));
        let mut output = Output { large_kb: 50, ..Output::default() };
        let format = |output: &Output, image| {
            let (format, bytes) = output.encode(image).unwrap();
            assert!(output::decode(&bytes).unwrap().dimensions() == (200, 100));
            format
        };
        assert_eq!(format(&output, &noise), Format::Png, "only if it is wanted");
        output.jpeg_if_large = true;
        assert_eq!([format(&output, &noise), format(&output, &plain)], [Format::Jpeg, Format::Png]);
        output.large_kb = 60;
        assert_eq!(format(&output, &noise), Format::Png, "60 kB of noise are not too large");
        // JPEG would only make it larger.
        output.large_kb = 0;
        assert_eq!(format(&output, &plain), Format::Png);
        let long = RgbaImage::from_fn(2, 70_000, |_, y| output::rgb(y as u8, (y >> 3) as u8, (y * 7) as u8));
        assert_eq!(output.encode(&long).unwrap().0, Format::Png, "too long for JPEG");
    }

    #[test]
    fn partial_and_unknown_keys_are_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "[output]\njpeg_quality = 0\nfuture = 1\n[record]\nfps = 900\n").unwrap();
        let settings = Settings::load(&path);
        assert_eq!(settings.output.compression.jpeg_quality, 1);
        assert_eq!(settings.record.fps, 60);
        assert_eq!(settings.after_capture, AfterCapture::default());
    }

    #[test]
    fn invalid_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "not toml [").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert_eq!(std::fs::read_to_string(dir.path().join("settings.toml.invalid")).unwrap(), "not toml [");
    }

    #[test]
    fn output_dir_cannot_escape_the_root() {
        let paths = Paths { config: "c".into(), data: "d".into(), pictures: "root".into() };
        let ctx = crate::naming::Context::now(1, 1, crate::timezone::Zone::System);
        let output = Output { subfolder: "../a/./b".into(), ..Output::default() };
        assert_eq!(paths.output_dir(&output, &ctx), Path::new("root").join("a").join("b"));
    }

    #[test]
    fn nothing_is_uploaded_by_default() {
        let settings = Settings::default();
        assert!(!settings.after_capture.upload);
        assert!(settings.upload.destination.is_empty());
    }

    #[test]
    fn programs_run_in_the_order_of_their_list() {
        let program = |name: &str| Program { name: name.into(), ..Program::default() };
        let mut settings = Settings { programs: vec![program("a"), program("b"), program("c")], ..Settings::default() };
        settings.after_capture.programs = vec!["c".into(), "a".into()];
        let names = |s: &Settings| {
            s.programs_for(&s.after_capture).map(|list| list.into_iter().map(|p| p.name).collect::<Vec<_>>())
        };
        assert_eq!(names(&settings).unwrap(), ["a", "c"]);
        let dir = tempfile::tempdir().unwrap();
        settings.save(&dir.path().join("s.toml")).unwrap();
        assert_eq!(Settings::load(&dir.path().join("s.toml")), settings);
        settings.rename_program(0, "z".into());
        assert_eq!(names(&settings).unwrap(), ["z", "c"]);
        settings.remove_program(2);
        assert_eq!(names(&settings).unwrap(), ["z"]);
        settings.programs.clear();
        assert!(names(&settings).is_err());
    }

    #[test]
    fn servers_can_be_renamed_and_removed() {
        let server = |name: &str| Server { name: name.into(), bucket: "b".into(), ..Server::default() };
        let mut settings = Settings { servers: vec![server("a"), server("b")], ..Settings::default() };
        settings.upload.destination = "a".into();
        let workflow = |to: &str| Workflow { destination: Some(to.into()), ..Workflow::default() };
        settings.workflows = vec![workflow("b"), workflow("a"), Workflow::default()];
        let dir = tempfile::tempdir().unwrap();
        settings.save(&dir.path().join("s.toml")).unwrap();
        assert_eq!(Settings::load(&dir.path().join("s.toml")), settings);

        settings.rename_server(0, "z".into());
        assert_eq!((settings.servers[0].name.as_str(), settings.upload.destination.as_str()), ("z", "z"));
        settings.remove_server(1);
        let chosen: Vec<_> = settings.workflows.iter().map(|w| w.destination.as_deref()).collect();
        assert_eq!(chosen, [Some(""), Some("z"), None]);
    }

    #[test]
    fn workflows_replace_only_the_parts_they_have() {
        let mut settings = Settings::default();
        settings.output.counter = 41;
        settings.record.ffmpeg_path = "/opt/ffmpeg".into();
        settings.upload.imgur_client_id = "id".into();
        let workflow = Workflow {
            name: "docs".into(),
            destination: Some("Imgur".into()),
            output: Some(Output { file_name: "doc-%i".into(), format: Format::Jpeg, counter: 3, ..Output::default() }),
            record: Some(Record { fps: 30, ..Record::default() }),
            ..Workflow::default()
        };
        let own = settings.with(Some(&workflow));
        assert_eq!((own.output.file_name.as_str(), own.output.counter), ("doc-%i", 41));
        assert_eq!((own.record.fps, own.record.ffmpeg_path.as_str()), (30, "/opt/ffmpeg"));
        assert_eq!((own.upload.destination.as_str(), own.upload.imgur_client_id.as_str()), ("Imgur", "id"));
        assert_eq!((&own.capture, &own.after_capture), (&settings.capture, &settings.after_capture));
        assert_eq!(settings.with(None), settings);
    }

    #[test]
    fn workflows_are_saved_and_checked_like_the_general_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let text = "[[workflows]]\nname = \"a\"\naction = \"last-region\"\nhotkey = \"F9\"\n\
            [workflows.record]\nfps = 900\n[workflows.after_capture]\nprograms = [\"p\"]\n[[programs]]\nname = \"p\"\n";
        std::fs::write(&path, text).unwrap();
        let mut settings = Settings::load(&path);
        let workflow = settings.workflow("a").unwrap();
        assert_eq!((workflow.action, workflow.record.as_ref().unwrap().fps), (Action::LastRegion, 60));
        assert!(workflow.output.is_none());
        assert_eq!(settings.triggers().last().unwrap(), &(Trigger::Workflow("a".into()), "F9"));
        settings.rename_program(0, "q".into());
        assert_eq!(settings.workflows[0].after_capture.as_ref().unwrap().programs, ["q"]);
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
    }

    #[test]
    fn image_effects_are_kept_and_found_by_their_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut settings = Settings::default();
        assert_eq!(settings.preset("").unwrap(), None);
        let steps = crate::preset::Effect::all().to_vec();
        let count = steps.len();
        settings.effects = vec![Preset { name: "Web".into(), steps }, Preset { name: "Print".into(), steps: vec![] }];
        settings.after_capture.effects = "Print".into();
        let own = AfterCapture { effects: "Web".into(), ..AfterCapture::default() };
        settings.workflows = vec![Workflow { after_capture: Some(own), ..Workflow::default() }];
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings, "{}", std::fs::read_to_string(&path).unwrap());

        settings.rename_preset(0, "Site".into());
        let used = |s: &Settings| s.workflows[0].after_capture.as_ref().unwrap().effects.clone();
        assert_eq!((used(&settings).as_str(), settings.after_capture.effects.as_str()), ("Site", "Print"));
        assert_eq!(settings.preset("Site").unwrap().unwrap().steps.len(), count);
        assert!(settings.preset("Web").is_err());
        settings.remove_preset(0);
        assert_eq!((used(&settings).as_str(), settings.after_capture.effects.as_str()), ("", "Print"));
    }

    #[test]
    fn sites_can_be_changed_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "[general]\nshow_text = true\n").unwrap();
        let mut settings = Settings::load(&path);
        assert_eq!(settings.sites, Site::usual());
        settings.sites.remove(0);
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).sites, Site::usual()[1..]);
        settings.sites.clear();
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).sites, []);
    }

    #[test]
    fn effects_written_by_hand_may_leave_things_out() {
        let text = "[[effects]]\nname = \"Mine\"\n[[effects.steps]]\nkind = \"text\"\ntext = \"Hi\"\nplace = \"top\"";
        let settings: Settings = toml::from_str(text).unwrap();
        let [crate::preset::Effect::Text(mark)] = &settings.effects[0].steps[..] else { panic!() };
        assert_eq!((mark.text.as_str(), mark.size, mark.layout.margin), ("Hi", 28, 16));
        assert_eq!(mark.layout.place, crate::preset::Place::Top);
    }

    #[test]
    fn action_ids_round_trip() {
        for action in Action::ALL {
            assert_eq!(Action::from_id(action.id()), Some(action));
        }
    }

    #[test]
    fn compression_is_kept_with_the_other_output_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut settings = Settings::default();
        settings.output.compression = Compression {
            jpeg_quality: 55,
            jpeg_chroma: crate::output::Chroma::Quarter,
            jpeg_progressive: true,
            webp_lossless: false,
            webp_quality: 33,
        };
        settings.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("jpeg_quality = 55") && text.contains("jpeg_chroma = \"4:2:0\""), "{text}");
        assert_eq!(Settings::load(&path), settings);
    }

    #[test]
    fn language_settings_round_trip_and_accept_aliases() {
        for lang in Language::ALL {
            let mut settings = Settings::default();
            settings.general.language = lang;
            let text = toml::to_string(&settings).unwrap();
            let parsed: Settings = toml::from_str(&text).unwrap();
            assert_eq!(parsed.general.language, lang);
        }
        for (raw, expected) in [
            ("auto", Language::Auto),
            ("english", Language::English),
            ("en", Language::English),
            ("traditional-chinese", Language::TraditionalChinese),
            ("zh-TW", Language::TraditionalChinese),
            ("zh-tw", Language::TraditionalChinese),
            ("simplified-chinese", Language::SimplifiedChinese),
            ("zh-CN", Language::SimplifiedChinese),
            ("zh-cn", Language::SimplifiedChinese),
            ("japanese", Language::Japanese),
            ("ja", Language::Japanese),
            ("korean", Language::Korean),
            ("ko", Language::Korean),
            ("future-language", Language::Auto),
        ] {
            let parsed: Settings = toml::from_str(&format!("[general]\nlanguage = \"{raw}\"\n")).unwrap();
            assert_eq!(parsed.general.language, expected, "{raw}");
        }
        assert_eq!(Language::Auto.resolve("ja_JP.UTF-8"), Locale::Ja);
        assert_eq!(Language::Korean.resolve("en_US.UTF-8"), Locale::Ko);
    }
}
