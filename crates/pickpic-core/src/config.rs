//! User settings, stored as TOML. Unknown keys are ignored and missing ones take
//! their default, so files survive both upgrades and downgrades.

use crate::i18n::t;
use crate::output::{Compression, Format};
use crate::program::Program;
use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    #[default]
    Auto,
    English,
    TraditionalChinese,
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
    PinRegion,
}

impl Action {
    pub const ALL: [Action; 10] = [
        Action::Region,
        Action::Fullscreen,
        Action::Monitor,
        Action::Window,
        Action::LastRegion,
        Action::Scrolling,
        Action::Record,
        Action::ColorPicker,
        Action::ScanQr,
        Action::PinRegion,
    ];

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
            Action::PinRegion => "pin-region",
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
            Action::PinRegion => t("Pin region to screen", "將區域釘選在螢幕上"),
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
}

impl General {
    pub fn zone(&self) -> crate::timezone::Zone {
        crate::timezone::Zone::of(&self.timezone)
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
    #[serde(flatten)]
    pub compression: Compression,
    pub counter: u64,
}

impl Default for Output {
    fn default() -> Self {
        Self {
            directory: None,
            subfolder: "%y-%mo".into(),
            file_name: "%y%mo%d_%h%mi%s_%ra{6}".into(),
            format: Format::Png,
            compression: Compression::default(),
            counter: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AfterCapture {
    pub open_editor: bool,
    pub save_file: bool,
    pub copy_image: bool,
    pub copy_path: bool,
    pub upload: bool,
    pub pin: bool,
    pub notify: bool,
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
        copy_path: false,
        upload: false,
        pin: false,
        notify: false,
        programs: Vec::new(),
    };
}

impl Default for AfterCapture {
    fn default() -> Self {
        Self {
            open_editor: false,
            save_file: true,
            copy_image: true,
            copy_path: false,
            upload: false,
            pin: false,
            notify: true,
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
    pub fps: u32,
    pub include_cursor: bool,
    /// Empty means "find ffmpeg on PATH or beside the executable".
    pub ffmpeg_path: String,
}

impl Default for Record {
    fn default() -> Self {
        Self { format: RecordFormat::Gif, fps: 12, include_cursor: true, ffmpeg_path: String::new() }
    }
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
    pub hotkeys: BTreeMap<Action, String>,
    pub programs: Vec<Program>,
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
            hotkeys: hotkeys.into_iter().map(|(a, k)| (a, k.to_owned())).collect(),
            programs: Vec::new(),
        }
    }
}

impl Settings {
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

    /// The programs these tasks ask for. One that no longer exists is an error
    /// rather than skipped, as it may have been there to hide something.
    pub fn programs_for(&self, tasks: &AfterCapture) -> Result<Vec<Program>> {
        if let Some(name) = tasks.programs.iter().find(|name| !self.programs.iter().any(|p| p.name == **name)) {
            anyhow::bail!("{}: {name}", t("This external program does not exist", "找不到這個外部程式"));
        }
        Ok(self.programs.iter().filter(|p| tasks.programs.contains(&p.name)).cloned().collect())
    }

    /// Keeps the tasks that refer to the program intact.
    pub fn rename_program(&mut self, index: usize, name: String) {
        let old = std::mem::replace(&mut self.programs[index].name, name.clone());
        for used in self.after_capture.programs.iter_mut().filter(|used| **used == old) {
            used.clone_from(&name);
        }
    }

    pub fn remove_program(&mut self, index: usize) {
        let removed = self.programs.remove(index);
        self.after_capture.programs.retain(|name| *name != removed.name);
    }

    /// The first of "base 1", "base 2" and so on that is not taken.
    pub fn free_name(&self, base: &str, taken: impl Fn(&Self, &str) -> bool) -> String {
        (1..).map(|n| format!("{base} {n}")).find(|name| !taken(self, name)).expect("the numbers do not run out")
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_private(path, toml::to_string_pretty(self)?.as_bytes())
    }

    fn clamped(mut self) -> Self {
        self.output.compression = self.output.compression.clamped();
        self.record.fps = self.record.fps.clamp(1, 60);
        self.capture.delay_seconds = self.capture.delay_seconds.min(60);
        self.capture.scroll_delay_ms = self.capture.scroll_delay_ms.clamp(50, 5000);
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

    pub fn history_file(&self) -> PathBuf {
        self.data.join("history.jsonl")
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
}
