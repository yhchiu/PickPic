//! The event loop: owns all windows and turns commands into actions.

pub mod auto;
pub mod sharing;
pub mod uploads;

use crate::clipboard::{Clipboard, Found};
use crate::gui::{Gui, View};
use crate::hotkeys::Hotkeys;
use crate::inside::Inside;
use crate::reading;
use crate::recorder::{self, Control, Ending, Recording};
use crate::secrets::Secrets;
use crate::select::beside;
use crate::tasks::{self, Delivery, Job, Meta, Payload, Saved};
use crate::tray::Tray;
use crate::views::combine::CombineWindow;
use crate::views::confirm::{ConfirmWindow, Preview, Proposal};
use crate::views::editor::Editor;
use crate::views::main::{Main, Page};
use crate::views::overlay::{diagonal, hex, Choice, Overlay, Selection};
use crate::views::print::PrintWindow;
use crate::views::question::Question;
use crate::views::small::{Bar, Edge, Pin, Toast};
use crate::views::split::{Pieces, SplitWindow};
use crate::views::text::TextWindow;
use crate::views::transfers::Transfers;
use anyhow::{Context as _, Result};
use auto::Auto;
use pickpic_core::annotate::Document;
use pickpic_core::batch::{self, Batch};
use pickpic_core::config::{Action, AfterCapture, Language, Paths, RecordFormat, Settings, Trigger, Workflow};
use pickpic_core::history::{Entry, History};
use pickpic_core::i18n::{self, t};
use pickpic_core::ocr::Progress;
use pickpic_core::output::{self, Format};
use pickpic_core::server::{Server, Tested};
use pickpic_core::stamps::{self, Stamp};
use pickpic_core::upload::{self, Uploaded, Uploader};
use pickpic_core::{naming, Rect, RgbaImage};
use pickpic_platform::{Cast, Desktop, Screen, Session};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uploads::Transfer;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::monitor::MonitorHandle;
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId, WindowLevel};

pub type Proxy = EventLoopProxy<Command>;

/// Everything that can happen. Views, threads, hotkeys, the tray and other
/// instances all send these.
pub enum Command {
    /// From the main window, which gets out of the way first.
    Run(Trigger),
    /// From anywhere else.
    RunAsIs(Trigger),
    Hotkey(u32),
    Show,
    OpenFolder,
    Quit,

    Captured(Action, Result<Box<Desktop>>),
    /// For the automatic captures with this number.
    AutoCaptured(u32, Result<Box<Desktop>>),
    /// What the user lets us see, if anything.
    Shared(Result<Option<Cast>>),
    Selected(Option<Choice>),
    RedrawOverlays(WindowId),
    /// Parts of another window were found, which the selection fetches.
    PartsFound,
    Redraw(WindowId),
    /// The image effects were changed, which editors may show.
    EffectsChanged,
    /// Opens the main window at this page.
    ShowPage(Page),
    /// The image effects of this name to these files.
    ApplyToFiles(String, Vec<PathBuf>),
    Applied(Applied),
    FocusOverlay(WindowId),
    Recorded(Result<Option<Recording>>),
    /// After the external programs, with the reason if one failed.
    /// The last is what went wrong, if anything did.
    RecordingReady(PathBuf, Rect, Meta, Option<String>),
    Scrolled(Result<Option<(RgbaImage, Ending)>>),

    Finish(Arc<RgbaImage>, Meta, AfterCapture),
    /// The picture without them, and what went wrong.
    EffectsFailed(Arc<RgbaImage>, Meta, AfterCapture, String),
    Edit(Arc<RgbaImage>, Meta),
    Open(PathBuf),
    /// Into the picture in this editor.
    Insert(WindowId, PathBuf),
    /// The picture for the watermark among the effects in this editor, at that step.
    Watermark(WindowId, usize, PathBuf),
    /// Pictures to keep as stamps, for this editor.
    AddStamps(WindowId, Vec<PathBuf>),
    RemoveStamp(PathBuf),
    /// The picture in this file.
    CopyPicture(PathBuf),
    /// The file itself.
    CopyFile(PathBuf),
    ReadFile(PathBuf),
    /// Works out its checksums on the page of tools, as the file that another one
    /// is compared with if so.
    CheckFile(PathBuf, bool),
    /// The window to show it in, if any, and whether to copy it.
    TextRead(Option<WindowId>, bool, Result<String>),
    /// With the image effects of this name, if any.
    SaveAs(Arc<RgbaImage>, Meta, String),
    Upload(Payload, Option<i64>),
    /// Adds them to the window that joins pictures, or opens it.
    Combine(Vec<PathBuf>),
    /// From that window; nothing if it was cancelled.
    Combined(WindowId, Result<Option<RgbaImage>>),
    /// Shows it in the window that cuts pictures, which is opened if necessary.
    Split(PathBuf),
    /// From that window, for this file.
    SplitDone(WindowId, PathBuf, Result<Pieces, String>),
    /// Shows the page, with the image effects of this name, if any.
    Print(Arc<RgbaImage>, Meta, String),
    PrintFile(PathBuf),
    /// From the dialog of the driver, for the window that prints.
    PrinterSetUp(WindowId, Result<Option<Vec<u8>>, String>),
    /// The printer that has it now, or nothing if it was cancelled.
    Printed(WindowId, Result<Option<String>, String>),
    /// For the window that asks whether to upload it.
    Previewed(WindowId, Preview),
    /// All of them to the destination of this name.
    UploadTo(Vec<Payload>, String),
    /// For the window that shows it.
    ClipboardRead(WindowId, Found),
    Saved(Saved),
    Uploaded(Box<Delivery>, Result<Uploaded>),
    CancelUpload(u64),
    /// The start of automatic captures with this number, whether it hides the main
    /// window, and whether the server that they are uploaded to lets us in.
    AutoLoggedIn(u32, bool, Box<Server>, Result<()>),
    TestServer(Box<Server>),
    ServerTested(Box<Server>, Result<Tested>),
    Failed(String),
    Notify(String, String),

    /// Carries the previous settings.
    SettingsChanged(Box<Settings>),
    ApplyHotkeys,
    /// From a file dialog, which runs on a thread of its own.
    Change(Box<dyn FnOnce(&mut Settings) + Send>),
    ImportUploader(PathBuf),
    Thumbnail(i64, Option<RgbaImage>),
}

impl Command {
    fn from_id(id: &str) -> Option<Self> {
        match id {
            "show" => Some(Command::Show),
            "folder" => Some(Command::OpenFolder),
            "quit" => Some(Command::Quit),
            _ => Action::from_id(id).map(|action| Command::RunAsIs(Trigger::Action(action))),
        }
    }

    /// A message from the tray menu or the command line of this or another
    /// process: a name, and for some a path or another name on the second line.
    pub fn from_message(message: &str) -> Option<Self> {
        match message.split_once('\n') {
            None => Self::from_id(message),
            Some(("open", path)) => Some(Command::Open(path.into())),
            Some(("print", path)) => Some(Command::PrintFile(path.into())),
            Some(("workflow", name)) => Some(Command::RunAsIs(Trigger::Workflow(name.into()))),
            Some(("upload", path)) => Some(Command::Upload(Payload::File(path.into()), None)),
            Some(_) => None,
        }
    }
}

/// State that views may use directly.
pub struct Shared {
    pub settings: Settings,
    pub paths: Paths,
    pub history: History,
    pub uploaders: Vec<(PathBuf, Uploader)>,
    pub secrets: Arc<Secrets>,
    pub stamps: Stamps,
    pub hotkey_errors: BTreeMap<Trigger, String>,
    pub clipboard: Clipboard,
    pub proxy: Proxy,
    pub session: Session,
    /// Whether the desktop can share the screen, where programs may not simply look.
    pub sharing: bool,
    pub tray: bool,
    pub auto: Option<Auto>,
    /// Uploads in progress, in the order in which they started.
    pub transfers: Vec<Transfer>,
    pub batch: Option<Applying>,
}

/// Image effects on their way to files.
pub struct Applying {
    /// That of the effects.
    pub name: String,
    pub total: usize,
    pub progress: Arc<batch::Progress>,
}

/// What became of the files.
#[derive(Default)]
pub struct Applied {
    saved: Vec<PathBuf>,
    /// Why the others were left out.
    failed: Vec<String>,
}

/// The user's own stamps, read when they are first needed.
#[derive(Default)]
pub struct Stamps {
    loaded: Option<Vec<Stamp>>,
    /// Tells apart what was loaded at different times.
    pub version: u32,
}

impl Stamps {
    fn forget(&mut self) {
        self.loaded = None;
        self.version += 1;
    }
}

impl Shared {
    pub fn load_stamps(&mut self) -> &[Stamp] {
        let dir = self.paths.stamps_dir();
        self.stamps.loaded.get_or_insert_with(|| stamps::list(&dir))
    }

    pub fn send(&self, command: Command) {
        // Fails only while the application is shutting down.
        let _ = self.proxy.send_event(command);
    }
}

/// How a window is presented.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Normal,
    /// Borderless and on top, but movable by the user.
    Floating,
    /// Placed exactly, outside the window manager's control.
    Popup,
}

/// What the end of the program still waits for.
enum Leaving {
    /// The uploads, as only the main window was closed.
    Uploads,
    /// Until then, for cancelled uploads that remove what they have sent.
    Cancelled(Instant),
}

pub struct App {
    shared: Shared,
    windows: HashMap<WindowId, Gui>,
    main: Option<WindowId>,
    overlays: Vec<WindowId>,
    toast: Option<WindowId>,
    /// Shows the uploads, and for how many it has room.
    panel: Option<(WindowId, usize)>,
    /// Until the next upload starts.
    panel_hidden: bool,
    /// How many uploads were started.
    deliveries: u64,
    leaving: Option<Leaving>,
    /// Controls and frame of the running job.
    job_windows: Vec<WindowId>,
    job: Option<Control>,
    /// What the next "saved" notification should say instead.
    remark: Option<&'static str>,
    selection: Option<Rc<RefCell<Selection>>>,
    /// Shared by the user, who now selects a region of it.
    cast: Option<Cast>,
    pending: Option<(Instant, Action)>,
    /// That of the capture in progress, of which there is one at a time.
    workflow: Option<Arc<Workflow>>,
    capturing: bool,
    /// How many times automatic captures were started.
    auto_runs: u32,
    /// The number of the automatic captures that wait for a server.
    preparing: Option<u32>,
    main_hidden: bool,
    /// Usually a single rectangle.
    last_region: Vec<Rect>,
    previous_focus: Option<u64>,
    screen: Option<Screen>,
    hotkeys: Option<Hotkeys>,
    tray: Option<Tray>,
    /// Started without a window: keep running even when none is open.
    background: bool,
    start: Vec<Command>,
    started: bool,
}

impl App {
    pub fn new(settings: Settings, paths: Paths, proxy: Proxy, background: bool, start: Vec<Command>) -> Self {
        let session = pickpic_platform::session();
        let shared = Shared {
            history: History::load(&paths.history_file()),
            uploaders: upload::list(&paths.uploaders_dir()),
            secrets: Secrets::new(&paths.config),
            stamps: Stamps::default(),
            hotkey_errors: BTreeMap::new(),
            clipboard: Clipboard::start(),
            session,
            sharing: session == Session::Wayland && Cast::check().is_ok(),
            tray: false,
            auto: None,
            transfers: Vec::new(),
            batch: None,
            settings,
            paths,
            proxy,
        };
        Self {
            shared,
            windows: HashMap::new(),
            main: None,
            overlays: Vec::new(),
            toast: None,
            panel: None,
            panel_hidden: false,
            deliveries: 0,
            leaving: None,
            job_windows: Vec::new(),
            job: None,
            remark: None,
            selection: None,
            cast: None,
            pending: None,
            workflow: None,
            capturing: false,
            auto_runs: 0,
            preparing: None,
            main_hidden: false,
            last_region: Vec::new(),
            previous_focus: None,
            screen: None,
            hotkeys: None,
            tray: None,
            background,
            start,
            started: false,
        }
    }

    fn open(
        &mut self,
        target: &ActiveEventLoop,
        attributes: WindowAttributes,
        view: Box<dyn View>,
    ) -> Option<WindowId> {
        let attributes = attributes.with_window_icon(crate::icon::for_window());
        // On Windows the above is only the title bar; this is the task bar and Alt+Tab.
        #[cfg(windows)]
        let attributes = winit::platform::windows::WindowAttributesExtWindows::with_taskbar_icon(
            attributes,
            crate::icon::for_window(),
        )
        // Otherwise winit shows it with a default place and size first.
        .with_visible(false);
        let gui = target
            .create_window(attributes)
            .context("cannot create a window")
            .and_then(|window| Gui::new(window, view, self.shared.settings.general.theme));
        match gui {
            Ok(mut gui) => {
                let id = gui.window.id();
                #[cfg(windows)]
                gui.window.set_visible(true);
                // Paint before the first expose event so no blank frame shows.
                if let Err(e) = gui.redraw(&mut self.shared) {
                    log::debug!("early frame: {e:#}");
                }
                self.windows.insert(id, gui);
                Some(id)
            }
            Err(e) => {
                log::error!("{e:#}");
                None
            }
        }
    }

    fn attributes(&self, title: &str, style: Style) -> WindowAttributes {
        let mut a = Window::default_attributes().with_title(title);
        if style != Style::Normal {
            a = a.with_decorations(false).with_resizable(false).with_window_level(WindowLevel::AlwaysOnTop);
        }
        #[cfg(target_os = "linux")]
        {
            use winit::platform::{wayland, x11};
            if self.shared.session == Session::Wayland {
                a = wayland::WindowAttributesExtWayland::with_name(a, "pickpic", "pickpic");
            } else {
                a = x11::WindowAttributesExtX11::with_name(a, "pickpic", "pickpic");
                if style == Style::Popup {
                    a = x11::WindowAttributesExtX11::with_override_redirect(a, true);
                }
            }
        }
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            a = a.with_skip_taskbar(style != Style::Normal);
            // Dropping files needs OLE, which conflicts with other users of COM
            // on this thread for windows that do not need it.
            a = a.with_drag_and_drop(style == Style::Normal);
        }
        a
    }

    fn close(&mut self, target: &ActiveEventLoop, id: WindowId) {
        let mut gui = self.windows.remove(&id);
        let main = gui.as_mut().and_then(|gui| gui.view.as_any().downcast_mut::<Main>());
        if let Some(main) = main {
            std::mem::take(&mut main.servers).leave(&self.shared);
        }
        if let Some(window) = gui.as_mut().and_then(|gui| gui.view.as_any().downcast_ref::<ConfirmWindow>()) {
            self.decided(target, window);
        }
        // Not by an event: the program may end before that arrives.
        if let Some(question) = gui.as_mut().and_then(|gui| gui.view.as_any().downcast_mut::<Question>()) {
            self.answered(target, question.answer());
        }
        if self.main == Some(id) {
            self.main = None;
            let stay = self.background || (self.shared.tray && self.shared.settings.general.close_to_tray);
            if !stay && self.job.is_none() {
                if self.is_settled() && !self.is_asking() {
                    return target.exit();
                }
                log::info!("the program ends when everything is uploaded");
                self.leaving.get_or_insert(Leaving::Uploads);
            }
        }
        if self.toast == Some(id) {
            self.toast = None;
        }
        if let (true, Some(job)) = (self.job_windows.contains(&id), &self.job) {
            // Nothing else might be left to end it with.
            job.stop();
        }
        if self.panel.is_some_and(|(panel, _)| panel == id) {
            self.panel = None;
            self.panel_hidden = true;
            self.move_toast(target);
        }
    }

    fn show_main(&mut self, target: &ActiveEventLoop) {
        self.main_hidden = false;
        if matches!(self.leaving, Some(Leaving::Uploads)) {
            self.leaving = None;
        }
        if let Some(gui) = self.main.and_then(|id| self.windows.get(&id)) {
            gui.window.set_visible(true);
            gui.window.set_minimized(false);
            gui.window.focus_window();
            gui.window.request_redraw();
            return;
        }
        let attributes = self
            .attributes("PickPic", Style::Normal)
            .with_inner_size(LogicalSize::new(940.0, 680.0))
            .with_min_inner_size(LogicalSize::new(780.0, 540.0));
        let view = Box::new(Main::new(&self.shared.settings));
        self.main = self.open(target, attributes, view);
    }

    /// `minimize` keeps it in the task bar.
    fn hide_main(&mut self, minimize: bool) -> bool {
        let Some(gui) = self.main.and_then(|id| self.windows.get(&id)) else { return false };
        if minimize || self.shared.session == Session::Wayland {
            gui.window.set_minimized(true);
        } else {
            gui.window.set_visible(false);
        }
        self.main_hidden = true;
        true
    }

    fn restore_main(&mut self, target: &ActiveEventLoop) {
        if std::mem::take(&mut self.main_hidden) {
            self.show_main(target);
        }
    }

    fn fail(&mut self, target: &ActiveEventLoop, message: impl Into<String>) {
        let message = message.into();
        log::error!("{message}");
        self.show_toast(target, Toast::error(message));
    }

    fn show_toast(&mut self, target: &ActiveEventLoop, toast: Toast) {
        if self.shared.session == Session::Wayland {
            // Wayland windows cannot choose a corner; let the desktop show it.
            std::thread::spawn(move || {
                if let Err(e) = pickpic_platform::notify(&toast.title, &toast.detail) {
                    log::warn!("cannot show a notification: {e:#}");
                }
            });
            return;
        }
        if let Some(old) = self.toast.take() {
            self.windows.remove(&old);
        }
        self.arrange_transfers(target);
        let Some((place, size)) = self.corner(target, Toast::SIZE, true) else { return };
        let attributes = self
            .attributes("PickPic notification", Style::Popup)
            .with_active(false)
            .with_inner_size(size)
            .with_position(place);
        self.toast = self.open(target, attributes, Box::new(toast));
    }

    /// The place for a window of this size in the corner, or `above` the uploads.
    fn corner(
        &self,
        target: &ActiveEventLoop,
        size: (f64, f64),
        above: bool,
    ) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
        let monitor = target.primary_monitor().or_else(|| target.available_monitors().next())?;
        let scale = monitor.scale_factor();
        let size = LogicalSize::new(size.0, size.1).to_physical::<u32>(scale);
        // Leaves room for a panel of the desktop at the bottom.
        let mut below = 60.0;
        if let Some((_, count)) = self.panel.filter(|_| above) {
            below += Transfers::size(count).1 + 8.0;
        }
        let margin = |points: f64| (points * scale) as i32;
        let x = monitor.position().x + monitor.size().width as i32 - size.width as i32 - margin(16.0);
        let y = monitor.position().y + monitor.size().height as i32 - size.height as i32 - margin(below);
        Some((PhysicalPosition::new(x, y), size))
    }

    /// Shows the uploads in the corner, unless something is being captured there.
    fn arrange_transfers(&mut self, target: &ActiveEventLoop) {
        // Wayland windows cannot choose a corner.
        let covers = self.is_choosing() || self.job.is_some() || self.shared.auto.is_some();
        let hidden = covers || self.panel_hidden || self.shared.session == Session::Wayland;
        let count = if hidden { 0 } else { self.shared.watched() };
        if self.panel.map_or(0, |(_, count)| count) == count {
            return;
        }
        let place = self.corner(target, Transfers::size(count), false);
        let old = self.panel.take();
        match (old, place) {
            (Some((id, _)), Some((place, size))) if count > 0 => {
                if let Some(gui) = self.windows.get(&id) {
                    let _ = gui.window.request_inner_size(size);
                    gui.window.set_outer_position(place);
                    gui.window.request_redraw();
                }
                self.panel = Some((id, count));
            }
            (Some((id, _)), _) => drop(self.windows.remove(&id)),
            (None, Some((place, size))) => {
                let attributes = self
                    .attributes("PickPic uploads", Style::Popup)
                    .with_active(false)
                    .with_inner_size(size)
                    .with_position(place);
                self.panel = self.open(target, attributes, Box::new(Transfers)).map(|id| (id, count));
            }
            (None, None) => {}
        }
        self.move_toast(target);
    }

    /// To where it belongs, now that the uploads take more or less room.
    fn move_toast(&self, target: &ActiveEventLoop) {
        let place = self.corner(target, Toast::SIZE, true);
        if let (Some(gui), Some((place, _))) = (self.toast.and_then(|id| self.windows.get(&id)), place) {
            gui.window.set_outer_position(place);
        }
    }

    /// Returns whether there was anything that is about to be captured.
    fn clear_corner(&mut self) -> bool {
        let windows = self.toast.take().into_iter().chain(self.panel.take().map(|(id, _)| id));
        windows.filter_map(|id| self.windows.remove(&id)).count() > 0
    }

    fn quit(&mut self, target: &ActiveEventLoop) {
        if let Some(job) = &self.job {
            job.discard();
        }
        // Asked again, it does not wait.
        if matches!(self.leaving, Some(Leaving::Cancelled(_))) {
            return target.exit();
        }
        self.leaving = Some(Leaving::Cancelled(Instant::now() + Duration::from_secs(5)));
        // The current file is finished, so that no half is left behind.
        if let Some(batch) = &self.shared.batch {
            batch.progress.stop();
        }
        self.cancel_uploads(target);
    }

    /// Whether nothing is on its way to a server or a file.
    fn is_settled(&self) -> bool {
        self.shared.transfers.is_empty() && self.shared.batch.is_none()
    }

    /// Whether the user has to decide about an upload.
    fn is_asking(&mut self) -> bool {
        self.windows.values_mut().any(|gui| {
            let view = gui.view.as_any();
            view.is::<Question>() || view.is::<ConfirmWindow>()
        })
    }

    /// Whether nothing is left to do before the program ends, or when to look again.
    fn has_left(&mut self, now: Instant) -> Result<bool, Instant> {
        let settled = self.is_settled();
        match self.leaving {
            None => Ok(false),
            Some(Leaving::Cancelled(until)) if settled || until <= now => Ok(true),
            Some(Leaving::Cancelled(until)) => Err(until),
            // The result should be seen, and questions be answered.
            Some(Leaving::Uploads) => Ok(settled && self.toast.is_none() && !self.is_asking()),
        }
    }

    // ---- Capturing ----

    /// The settings for the capture in progress.
    fn active_settings(&self) -> Settings {
        self.shared.settings.with(self.workflow.as_deref())
    }

    fn run(&mut self, target: &ActiveEventLoop, trigger: Trigger, hide: bool) {
        if trigger == Trigger::Action(Action::AutoCapture) {
            return self.toggle_auto(target, hide);
        }
        if trigger == Trigger::Action(Action::UploadClipboard) {
            return self.show_clipboard(target);
        }
        let pause = trigger == Trigger::Action(Action::Pause);
        if let Some(job) = &self.job {
            // The same hotkey that started a recording ends it.
            if pause {
                job.toggle_pause();
            } else if job.waiting() {
                job.go();
            } else {
                job.stop();
            }
            return;
        }
        if pause {
            return;
        }
        if self.is_choosing() {
            return;
        }
        let Some(action) = self.adopt(target, trigger) else { return };
        if let Err(reason) = self.shared.supports(action) {
            return self.fail(target, reason);
        }
        // Better now than after a region was selected.
        if let Some(Err(e)) = (action == Action::ReadText).then(reading::models) {
            return self.explain_missing_models(target, &e);
        }
        let mut delay = Duration::from_secs(self.active_settings().capture.delay_seconds as u64);
        if self.clear_corner() {
            // What was below it has to be painted again.
            delay += Duration::from_millis(150);
        }
        if hide && self.hide_main(false) {
            // Give the desktop time to finish its closing animation.
            delay += Duration::from_millis(250);
        }
        if delay.is_zero() {
            self.begin(target, action);
        } else {
            self.pending = Some((Instant::now() + delay, action));
        }
    }

    fn begin(&mut self, _target: &ActiveEventLoop, action: Action) {
        if action == Action::Record && self.shared.session == Session::Wayland {
            return self.ask_to_share();
        }
        self.capturing = true;
        let cursor = self.active_settings().capture.include_cursor && action != Action::ColorPicker;
        let proxy = self.shared.proxy.clone();
        // On Wayland this may wait for the user to answer a dialog.
        std::thread::spawn(move || {
            let desktop = Screen::open().and_then(|s| s.desktop(cursor)).map(Box::new);
            let _ = proxy.send_event(Command::Captured(action, desktop));
        });
    }

    fn captured(&mut self, target: &ActiveEventLoop, action: Action, desktop: Desktop) {
        let meta = self.meta(desktop.active.as_ref());
        let direct = match action {
            Action::Fullscreen => vec![desktop.area],
            Action::Monitor => desktop.current_monitor().map(|m| m.rect).into_iter().collect(),
            Action::Window => match &desktop.active {
                Some(window) => vec![window.rect],
                None => {
                    self.restore_main(target);
                    return self.fail(target, t("There is no active window to capture", "找不到作用中的視窗"));
                }
            },
            Action::LastRegion => self.last_region.clone(),
            _ => Vec::new(),
        };
        if let Some(image) = desktop.gather(&direct) {
            self.restore_main(target);
            let tasks = self.active_settings().after_capture;
            return self.finish(target, Arc::new(image), meta, tasks);
        }
        self.open_overlays(target, action, desktop, None);
    }

    /// For the capture in progress, taken of this window.
    fn meta(&self, window: Option<&pickpic_platform::WindowInfo>) -> Meta {
        Meta {
            title: window.map(|w| w.title.clone()).unwrap_or_default(),
            process: window.map(|w| w.process.clone()).unwrap_or_default(),
            workflow: self.workflow.clone(),
            fresh: true,
            ..Meta::default()
        }
    }

    /// `output` is where the only monitor in the picture is, if that is known.
    fn open_overlays(
        &mut self,
        target: &ActiveEventLoop,
        action: Action,
        desktop: Desktop,
        output: Option<MonitorHandle>,
    ) {
        let options = self.active_settings().capture;
        // Recording and scrolling start at once, so allow adjusting first. The
        // ruler is there to be adjusted.
        let quick = options.quick_select && !matches!(action, Action::Record | Action::Scrolling | Action::Ruler);
        let monitors: Vec<Rect> = desktop.monitors.iter().map(|m| m.rect).collect();
        let mut selection = Selection::new(action, desktop, quick, options.detect_windows, options.show_magnifier);
        selection.look_for_edges(self.shared.settings.general.ruler_edges);
        // Wayland outputs are matched by their arrangement.
        let mut outputs: Vec<_> = target.available_monitors().collect();
        outputs.sort_by_key(|m| (m.position().x, m.position().y));
        let mut order: Vec<usize> = (0..monitors.len()).collect();
        order.sort_by_key(|i| (monitors[*i].x, monitors[*i].y));

        let mut scales = vec![1.0; monitors.len()];
        for (rank, index) in order.iter().enumerate() {
            scales[*index] = outputs.get(rank).map_or(1.0, |output| output.scale_factor() as f32);
        }
        selection.selector.blind = self.shared.session == Session::Wayland;
        if options.detect_windows {
            selection.look_inside(Inside::new(self.shared.proxy.clone(), scales), options.detect_parts);
        }
        let selection = Rc::new(RefCell::new(selection));
        self.selection = Some(selection.clone());

        for (rank, index) in order.into_iter().enumerate() {
            let rect = monitors[index];
            let mut attributes = self.attributes("PickPic selection", Style::Popup);
            if self.shared.session == Session::Wayland {
                let output = output.clone().or_else(|| outputs.get(rank).cloned());
                // Earlier versions of GNOME do not enlarge windows of a fixed size.
                attributes = attributes.with_resizable(true).with_fullscreen(Some(Fullscreen::Borderless(output)));
            } else {
                attributes = attributes
                    .with_position(PhysicalPosition::new(rect.x, rect.y))
                    .with_inner_size(PhysicalSize::new(rect.w, rect.h));
            }
            let view = Box::new(Overlay::new(selection.clone(), rect));
            let opened = self.open(target, attributes, view);
            self.overlays.extend(opened);
        }
        if self.overlays.is_empty() {
            self.selection = None;
            self.restore_main(target);
            return self.fail(target, t("The selection window cannot be opened", "無法開啟選取視窗"));
        }
        let first = self.overlays[0];
        selection.borrow_mut().focused = Some(first);
        self.previous_focus = self.focus_overlay(first);
    }

    /// Popups get no keyboard input on X11 unless they take it. Returns the
    /// window that had it before.
    fn focus_overlay(&self, id: WindowId) -> Option<u64> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let gui = self.windows.get(&id)?;
        gui.window.focus_window();
        let handle = match gui.window.window_handle().map(|h| h.as_raw()) {
            // 32 bits wide on 32-bit systems.
            #[allow(clippy::unnecessary_cast)]
            Ok(RawWindowHandle::Xlib(h)) => h.window as u64,
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as usize as u64,
            _ => return None,
        };
        self.screen.as_ref()?.take_focus(handle)
    }

    fn selected(&mut self, target: &ActiveEventLoop, choice: Option<Choice>) {
        for id in std::mem::take(&mut self.overlays) {
            self.windows.remove(&id);
        }
        if let (Some(screen), Some(focus)) = (&self.screen, self.previous_focus.take()) {
            screen.restore_focus(focus);
        }
        // Unless it is used now, it is not shared any longer.
        let cast = self.cast.take();
        let Some(selection) = self.selection.take() else { return };
        let mut selection = selection.borrow_mut();
        let Some(Choice { regions, tasks }) = choice else { return self.restore_main(target) };
        let Some(&rect) = regions.first() else { return self.restore_main(target) };
        let purpose = selection.purpose;
        if matches!(purpose, Action::Record | Action::Scrolling) {
            let started = self.start_job(target, purpose, rect, cast);
            if let Err(e) = started {
                self.restore_main(target);
                self.fail(target, format!("{e:#}"));
            }
            return;
        }
        if purpose == Action::AutoCapture {
            return self.start_auto(regions);
        }
        self.restore_main(target);
        if purpose == Action::ColorPicker {
            if let Some(color) = selection.color_at((rect.x, rect.y)) {
                self.shared.clipboard.set_text(hex(color));
                let swatch = RgbaImage::from_pixel(72, 72, output::rgb(color[0], color[1], color[2]));
                let detail = format!("RGB {}, {}, {}", color[0], color[1], color[2]);
                let title = format!("{} {}", hex(color), t("copied", "已複製"));
                self.show_toast(target, Toast { image: Some(Arc::new(swatch)), ..Toast::new(title, detail) });
            }
            return;
        }
        if purpose == Action::Ruler {
            let size = format!("{} × {}", rect.w, rect.h);
            self.shared.clipboard.set_text(&size);
            let title = format!("{size} {}", t("copied", "已複製"));
            return self.show_toast(target, Toast::new(title, diagonal(rect)));
        }
        let pin = purpose == Action::PinRegion && tasks.is_none();
        let usual = self.active_settings().after_capture;
        // Whatever is done with it, a capture gets its effects.
        let tasks = match tasks {
            Some(tasks) => AfterCapture { effects: usual.effects, ..tasks },
            None => usual,
        };
        let (x, y) = (rect.x + rect.w as i32 / 2, rect.y + rect.h as i32 / 2);
        let meta = self.meta(selection.desktop.windows.iter().find(|w| w.rect.contains(x, y)));
        if purpose == Action::Region {
            self.last_region = regions.clone();
        }
        if let Some(mut notes) = selection.notes.take().filter(|notes| !notes.is_empty()) {
            if tasks.open_editor && !pin {
                // They can still be changed there.
                let area = selection.desktop.area;
                let parts: Vec<Rect> = regions.iter().map(|part| part.translate(-area.x, -area.y)).collect();
                let Some(doc) = notes.into_document().gathered(&parts) else { return };
                return self.edit(target, doc, meta);
            }
            selection.desktop.image = Arc::new(notes.export());
        }
        let Some(image) = selection.desktop.gather(&regions) else { return };
        match purpose {
            Action::ScanQr => match pickpic_core::qr::decode(&image) {
                found if found.is_empty() => {
                    self.fail(target, t("No QR code was found in this region", "這個區域內找不到 QR Code"));
                }
                found => {
                    let text = found.join("\n");
                    self.shared.clipboard.set_text(&text);
                    let mut toast = Toast::new(t("QR code copied", "已複製 QR Code 內容"), &text);
                    // Only links open on click; anything else is just text.
                    toast.target = upload::is_http(&text).then(|| text.into());
                    self.show_toast(target, toast);
                }
            },
            Action::ReadText => self.read_text(target, Arc::new(image), true),
            _ if pin => self.pin(target, Arc::new(image), Some(rect)),
            _ => self.finish(target, Arc::new(image), meta, tasks),
        }
    }

    fn start_job(&mut self, target: &ActiveEventLoop, purpose: Action, rect: Rect, cast: Option<Cast>) -> Result<()> {
        let recording = purpose == Action::Record;
        let control = Control::new(recording);
        let proxy = self.shared.proxy.clone();
        if let Some(cast) = cast {
            let file = self.create_recording(rect)?;
            self.open_controls(target, &cast, rect, &control);
            recorder::record(rect, self.active_settings().record, file, control.clone(), proxy, Some(cast));
            self.job = Some(control);
            return Ok(());
        }
        // Open the windows first so they are not part of the first frame.
        let scale = target.primary_monitor().map_or(1.0, |m| m.scale_factor());
        let size: PhysicalSize<u32> = LogicalSize::new(Bar::SIZE.0, Bar::SIZE.1).to_physical(scale);
        let monitors = self.monitors();
        let mut place = beside(rect, (size.width, size.height), &monitors);
        if recording && place.is_none() {
            // Better a recording that shows the controls than one without an end.
            let bounds = monitors.iter().find(|m| m.contains(rect.x, rect.y)).copied().unwrap_or(rect);
            let y = bounds.bottom() - size.height as i32 - 10;
            place = Some(Rect::new(rect.x, y, size.width, size.height).clamp_into(&bounds));
        }
        let popup = |app: &mut Self, area: Rect, view: Box<dyn View>| {
            let attributes = app
                .attributes("PickPic recorder", Style::Popup)
                .with_active(false)
                .with_position(PhysicalPosition::new(area.x, area.y))
                .with_inner_size(PhysicalSize::new(area.w, area.h));
            let id = app.open(target, attributes, view);
            app.job_windows.extend(id);
        };
        if let Some(place) = place {
            popup(self, place, Box::new(Bar::new(control.clone(), self.active_settings().record.limit_seconds)));
        }
        let e = 3;
        let (w, h) = (rect.w + 2 * e as u32, rect.h);
        for edge in [
            Rect::new(rect.x - e, rect.y - e, w, e as u32),
            Rect::new(rect.x - e, rect.bottom(), w, e as u32),
            Rect::new(rect.x - e, rect.y, e as u32, h),
            Rect::new(rect.right(), rect.y, e as u32, h),
        ] {
            popup(self, edge, Box::new(Edge));
        }

        if recording {
            let result = self.create_recording(rect);
            let file = match result {
                Ok(file) => file,
                Err(e) => {
                    self.close_job_windows();
                    return Err(e);
                }
            };
            recorder::record(rect, self.active_settings().record, file, control.clone(), proxy, None);
        } else {
            if let Some(hotkeys) = &mut self.hotkeys {
                hotkeys.watch_escape(true);
            }
            recorder::scroll(rect, self.active_settings().capture, place.is_some(), control.clone(), proxy);
        }
        self.job = Some(control);
        Ok(())
    }

    fn create_recording(&mut self, rect: Rect) -> Result<(std::fs::File, PathBuf)> {
        self.shared.settings.output.counter += 1;
        self.save_settings();
        let settings = self.active_settings();
        let ctx = tasks::context(&settings, &Meta::default(), rect.w, rect.h);
        let extension = if settings.record.format == RecordFormat::Gif { "gif" } else { "mp4" };
        let dir = self.shared.paths.output_dir(&settings.output, &ctx);
        output::create_unique(&dir, &naming::file_stem(&settings.output.file_name, &ctx), extension)
    }

    fn monitors(&self) -> Vec<Rect> {
        self.screen.as_ref().map(|s| s.monitors().iter().map(|m| m.rect).collect()).unwrap_or_default()
    }

    fn close_job_windows(&mut self) {
        for id in std::mem::take(&mut self.job_windows) {
            self.windows.remove(&id);
        }
    }

    fn end_job(&mut self, target: &ActiveEventLoop) {
        self.job = None;
        self.close_job_windows();
        if let Some(hotkeys) = &mut self.hotkeys {
            hotkeys.watch_escape(false);
        }
        self.restore_main(target);
    }

    // ---- After a capture ----

    fn finish(&mut self, target: &ActiveEventLoop, image: Arc<RgbaImage>, meta: Meta, tasks: AfterCapture) {
        if tasks.open_editor {
            if let Some(remark) = self.remark.take() {
                self.show_toast(target, Toast::new(remark, format!("{} × {}", image.width(), image.height())));
            }
            return self.edit(target, Document::new((*image).clone()), meta);
        }
        if tasks.read_text {
            // Not in the place of something else that should be copied.
            let taken = tasks.copy_image || tasks.copy_file || tasks.copy_path || tasks.upload;
            self.read_text(target, image.clone(), !taken);
        }
        if !tasks.effects.is_empty() || meta.effects.is_some() {
            // Reading text goes without them; the rest continues when they are done.
            let settings = self.shared.settings.with(meta.workflow.as_deref());
            let tasks = AfterCapture { read_text: false, ..tasks };
            return tasks::apply_effects(image, meta, tasks, &settings, self.shared.proxy.clone());
        }
        if tasks.pin {
            self.pin(target, image.clone(), None);
        }
        if tasks.print {
            self.show_page(target, image.clone(), "PickPic".into());
        }
        if tasks.copy_image {
            self.shared.clipboard.set_image(image.clone());
        }
        self.save(Job { image, meta, tasks, failure: None });
    }

    fn save(&mut self, job: Job) {
        if job.tasks.save_file || job.tasks.upload {
            self.shared.settings.output.counter += 1;
            self.save_settings();
        }
        let settings = self.shared.settings.with(job.meta.workflow.as_deref());
        tasks::save(job, &settings, &self.shared.paths, self.shared.proxy.clone());
    }

    /// Only keeps the picture: it may not be meant to be seen without a watermark.
    fn effects_failed(
        &mut self,
        target: &ActiveEventLoop,
        image: Arc<RgbaImage>,
        meta: Meta,
        tasks: AfterCapture,
        reason: String,
    ) {
        if meta.open && !tasks.save_file {
            return self.fail(target, reason);
        }
        let failure = format!("{} — {reason}", t("Kept without its effects", "已保留沒有效果的原圖"));
        self.save(Job { image, meta, tasks: AfterCapture::save_only(), failure: Some(failure) });
    }

    fn saved(&mut self, target: &ActiveEventLoop, saved: Saved) {
        let Saved { image, meta, path, tasks, failure } = saved;
        let asks = tasks.ask_upload && meta.auto.is_none();
        let known = Entry {
            path: path.clone(),
            width: image.width(),
            height: image.height(),
            window: meta.title.clone(),
            ..Entry::default()
        };
        let keep = path.is_some() || (tasks.upload && !asks && failure.is_none());
        let entry = if keep { self.remember(known.clone()) } else { None };
        if let Some(run) = meta.auto {
            let settings = self.shared.settings.with(meta.workflow.as_deref());
            let file = path.clone().filter(|_| tasks.upload && failure.is_none());
            let failure = match file.map(|file| (file, self.shared.destination(&settings.upload))) {
                Some((file, Ok(destination))) => {
                    let names = tasks::context(&settings, &meta, image.width(), image.height());
                    let payload = Payload::File(file);
                    let delivery = Delivery::new(payload, entry, Some(run), destination, names, settings);
                    return self.deliver(target, delivery.into());
                }
                Some((_, Err(e))) => Some(format!("{e:#}")),
                None => failure,
            };
            return self.auto_done(target, run, path, failure);
        }
        if let Some(path) = &path {
            self.copy_saved(path, &tasks);
        }
        let remark = self.remark.take();
        if let Some(failure) = failure {
            // Not uploaded either: the program may have been there to hide
            // something.
            return self.fail(target, failure);
        }
        if (tasks.notify && !tasks.upload) || remark.is_some() {
            let title = match (&path, tasks.copy_image) {
                _ if remark.is_some() => remark.unwrap_or_default(),
                (Some(_), _) if tasks.copy_file && !tasks.copy_path => t("Saved, file copied", "已儲存並複製檔案"),
                (Some(_), true) => t("Saved and copied", "已儲存並複製"),
                (Some(_), false) => t("Saved", "已儲存"),
                (None, true) => t("Copied", "已複製"),
                (None, false) => return,
            };
            let name = path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            let detail = name.unwrap_or_else(|| format!("{} × {}", image.width(), image.height()));
            let toast = Toast { image: Some(image.clone()), target: path.clone(), ..Toast::new(title, detail) };
            self.show_toast(target, toast);
        }
        if tasks.upload {
            let settings = self.shared.settings.with(meta.workflow.as_deref());
            let names = tasks::context(&settings, &meta, image.width(), image.height());
            // It may be there to paste it, or still be open in the editor.
            let fleeting = path.is_none() && !tasks.copy_image && !meta.open;
            let payload = path.map_or(Payload::Image(image.clone()), Payload::File);
            if !asks {
                return self.upload(target, payload, entry, names, settings);
            }
            // External programs may have made something else of it.
            let image = tasks.programs.is_empty().then_some(image);
            let (entry, notify) = (entry.ok_or(known), tasks.notify);
            self.propose(target, Proposal { payload, entry, names, settings, notify, fleeting }, image);
        }
    }

    /// Only one of them can be on the clipboard, where the picture may be already.
    fn copy_saved(&self, path: &Path, tasks: &AfterCapture) {
        if tasks.copy_path {
            self.shared.clipboard.set_text(path.display().to_string());
        } else if tasks.copy_file {
            self.shared.clipboard.set_files(vec![path.to_owned()]);
        }
    }

    fn remember(&mut self, entry: Entry) -> Option<i64> {
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let entry = Entry { time: time.as_millis() as i64, ..entry };
        let added = self.shared.history.add(entry).map_err(|e| log::error!("cannot write the history: {e:#}")).ok();
        self.redraw_main();
        added
    }

    fn recording_ready(
        &mut self,
        target: &ActiveEventLoop,
        path: PathBuf,
        rect: Rect,
        meta: Meta,
        failure: Option<String>,
    ) {
        log::debug!("recording ready: {}", path.display());
        let known = Entry { path: Some(path.clone()), width: rect.w, height: rect.h, ..Entry::default() };
        let entry = self.remember(known.clone());
        let settings = self.shared.settings.with(meta.workflow.as_deref());
        let tasks = &settings.after_capture;
        self.copy_saved(&path, tasks);
        if let Some(failure) = failure {
            self.fail(target, failure);
        } else if tasks.upload {
            let names = tasks::context(&settings, &meta, rect.w, rect.h);
            let (payload, notify) = (Payload::File(path), tasks.notify);
            if !tasks.ask_upload {
                return self.upload(target, payload, entry, names, settings);
            }
            let entry = entry.ok_or(known);
            self.propose(target, Proposal { payload, entry, names, settings, notify, fleeting: false }, None);
        } else if tasks.notify {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let title = if tasks.copy_file && !tasks.copy_path {
                t("Recording saved, file copied", "錄影已儲存並複製檔案")
            } else {
                t("Recording saved", "錄影已儲存")
            };
            let toast = Toast { target: Some(path), ..Toast::new(title, name) };
            self.show_toast(target, toast);
        }
    }

    /// Applies the image effects of this name to files, one batch at a time.
    fn apply_to_files(&mut self, target: &ActiveEventLoop, name: &str, files: Vec<PathBuf>) {
        let settings = self.shared.settings.clone();
        let preset = match settings.preset(name) {
            Ok(Some(preset)) => preset.clone(),
            Ok(None) => return,
            Err(e) => return self.fail(target, format!("{e:#}")),
        };
        if self.shared.batch.is_some() || files.is_empty() {
            return;
        }
        let progress = Arc::new(batch::Progress::default());
        let applying = Applying { name: name.to_owned(), total: files.len(), progress: progress.clone() };
        self.shared.batch = Some(applying);
        let batch = Batch { files, preset, folder: None, settings };
        let proxy = self.shared.proxy.clone();
        std::thread::spawn(move || {
            let mut applied = Applied::default();
            batch.run(&progress, |file, result| match result {
                Ok(path) => applied.saved.push(path),
                Err(e) => {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    applied.failed.push(format!("{name}: {e:#}"));
                }
            });
            let _ = proxy.send_event(Command::Applied(applied));
        });
    }

    fn applied(&mut self, target: &ActiveEventLoop, applied: Applied) {
        let Some(batch) = self.shared.batch.take() else { return };
        let Applied { saved, failed } = applied;
        failed.iter().for_each(|reason| log::error!("{} — {reason}", batch.name));
        let count = format!("{} / {}{}", saved.len(), batch.total, t(" files", " 個檔案"));
        let (title, detail) = match &failed[..] {
            [] if batch.progress.is_stopped() => (t("Cancelled", "已取消"), format!("{count} — {}", batch.name)),
            [] => (t("Image effects applied", "已套用圖片效果"), format!("{count} — {}", batch.name)),
            [first, rest @ ..] => {
                let more = format!("{}{}{}", t(" and ", "，另有 "), rest.len(), t(" more", " 個"));
                let more = if rest.is_empty() { String::new() } else { more };
                (t("Some files did not work", "部分檔案沒有成功"), format!("{count}\n{first}{more}"))
            }
        };
        let folder = saved.first().and_then(|path| path.parent()).map(Path::to_owned);
        let mut toast = Toast { target: folder, error: !failed.is_empty(), ..Toast::new(title, detail) };
        if toast.error {
            toast.until += Duration::from_secs(4);
        }
        self.show_toast(target, toast);
        self.redraw_main();
    }

    fn edit(&mut self, target: &ActiveEventLoop, doc: Document, meta: Meta) {
        let screen = target.primary_monitor().map_or((1280.0, 800.0), |m| {
            let size = m.size().to_logical::<f64>(m.scale_factor());
            (size.width, size.height)
        });
        // All buttons fit into one row then.
        let least = (1110.0_f64.min(screen.0 * 0.9), 520.0_f64.min(screen.1 * 0.8));
        let (w, h) = doc.size();
        let (w, h) = (w as f64 + 40.0, h as f64 + 130.0);
        let title = format!("PickPic — {}", t("Editor", "編輯器"));
        let attributes = self
            .attributes(&title, Style::Normal)
            .with_inner_size(LogicalSize::new(w.min(screen.0 * 0.85).max(least.0), h.min(screen.1 * 0.8).max(least.1)));
        // Other pictures may have them already.
        let usual = || self.shared.settings.with(meta.workflow.as_deref()).after_capture.effects;
        let effects = if meta.fresh { usual() } else { String::new() };
        self.open(target, attributes, Box::new(Editor::new(doc, meta, effects)));
    }

    fn pin(&mut self, target: &ActiveEventLoop, image: Arc<RgbaImage>, at: Option<Rect>) {
        let pin = Pin::new(image);
        let mut attributes = self.attributes("PickPic pin", Style::Floating).with_inner_size(pin.size());
        if let Some(rect) = at {
            attributes = attributes.with_position(PhysicalPosition::new(rect.x, rect.y));
        }
        self.open(target, attributes, Box::new(pin));
    }

    fn read_text(&mut self, target: &ActiveEventLoop, image: Arc<RgbaImage>, copy: bool) {
        if let Err(e) = reading::models() {
            return self.explain_missing_models(target, &e);
        }
        let progress = Arc::new(Progress::default());
        let proxy = self.shared.proxy.clone();
        if !self.shared.settings.general.show_text {
            self.show_toast(target, Toast::new(t("Reading the text…", "辨識文字中…"), ""));
            // There is no other way to get it.
            return reading::start(image, progress, None, true, proxy);
        }
        let window = self.open_text(target, TextWindow::new(progress.clone()));
        reading::start(image, progress, window, copy, proxy);
    }

    fn open_text(&mut self, target: &ActiveEventLoop, view: TextWindow) -> Option<WindowId> {
        let title = format!("PickPic — {}", t("Text", "文字"));
        let size = LogicalSize::new(560.0, 380.0);
        let attributes = self.attributes(&title, Style::Normal).with_inner_size(size);
        self.open(target, attributes, Box::new(view))
    }

    /// Always in a window: a notification would be gone before one has read it.
    fn explain_missing_models(&mut self, target: &ActiveEventLoop, reason: &anyhow::Error) {
        log::warn!("{reason:#}");
        self.open_text(target, TextWindow::unavailable(format!("{reason:#}")));
    }

    fn text_read(&mut self, target: &ActiveEventLoop, window: Option<WindowId>, copy: bool, text: Result<String>) {
        let gui = window.and_then(|id| self.windows.get_mut(&id));
        if window.is_some() && gui.is_none() {
            // Closed meanwhile, which means that it is not wanted any more.
            return;
        }
        let found = text.as_ref().ok().filter(|text| copy && !text.is_empty());
        if let Some(text) = found {
            self.shared.clipboard.set_text(text);
        }
        if let Some(gui) = gui {
            if let Err(e) = &text {
                log::error!("{e:#}");
            }
            if let Some(view) = gui.view.as_any().downcast_mut::<TextWindow>() {
                view.show(text, copy);
            }
            return gui.window.request_redraw();
        }
        match text {
            Ok(text) if text.is_empty() => {
                self.fail(target, t("No text was found in this picture", "圖片內找不到文字"));
            }
            Ok(text) => self.show_toast(target, Toast::new(t("Text copied", "已複製文字"), text)),
            Err(e) => self.fail(target, format!("{e:#}")),
        }
    }

    fn open_file(&mut self, target: &ActiveEventLoop, path: &Path) {
        match read_image(path) {
            Ok(image) => self.edit(target, Document::new(image), Meta::default()),
            Err(e) => self.fail(target, format!("{e:#}")),
        }
    }

    fn combine(&mut self, target: &ActiveEventLoop, files: Vec<PathBuf>) {
        for gui in self.windows.values_mut() {
            let Some(view) = gui.view.as_any().downcast_mut::<CombineWindow>() else { continue };
            view.add(files);
            gui.window.set_minimized(false);
            gui.window.focus_window();
            return gui.window.request_redraw();
        }
        let mut view = CombineWindow::new(self.shared.settings.combine.clone());
        view.add(files);
        let title = format!("PickPic — {}", t("Combine pictures", "合併圖片"));
        let attributes = self.attributes(&title, Style::Normal).with_inner_size(LogicalSize::new(860.0, 600.0));
        self.open(target, attributes, Box::new(view));
    }

    fn print(&mut self, target: &ActiveEventLoop, image: Arc<RgbaImage>, meta: Meta, effects: String) {
        if effects.is_empty() && meta.effects.is_none() {
            return self.show_page(target, image, "PickPic".into());
        }
        let settings = self.shared.settings.with(meta.workflow.as_deref());
        let proxy = self.shared.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(match tasks::with_effects(&image, &effects, &meta, &settings) {
                Ok(image) => Command::Print(Arc::new(image), Meta::default(), String::new()),
                Err(e) => Command::Failed(format!("{e:#}")),
            });
        });
    }

    /// As it will be printed. The title is for the list of what waits for the printer.
    fn show_page(&mut self, target: &ActiveEventLoop, image: Arc<RgbaImage>, title: String) {
        let view = PrintWindow::new(image, title, self.shared.settings.print.clone());
        let title = format!("PickPic — {}", t("Print", "列印"));
        let attributes = self.attributes(&title, Style::Normal).with_inner_size(LogicalSize::new(760.0, 600.0));
        self.open(target, attributes, Box::new(view));
    }

    fn print_file(&mut self, target: &ActiveEventLoop, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match read_image(path) {
            Ok(image) => self.show_page(target, Arc::new(image), name),
            Err(e) => self.fail(target, format!("{e:#}")),
        }
    }

    fn printed(&mut self, target: &ActiveEventLoop, window: WindowId, result: Result<Option<String>, String>) {
        let failure = match result {
            Ok(Some(printer)) => {
                self.windows.remove(&window);
                return self.show_toast(target, Toast::new(t("Sent to the printer", "已送到印表機"), printer));
            }
            Ok(None) => None,
            Err(reason) => {
                log::error!("cannot print: {reason}");
                Some(reason)
            }
        };
        match self.windows.get_mut(&window) {
            Some(gui) => {
                if let Some(view) = gui.view.as_any().downcast_mut::<PrintWindow>() {
                    view.failed(failure);
                }
                gui.window.request_redraw();
            }
            // Closed in the meantime.
            None => failure.into_iter().for_each(|reason| self.fail(target, reason)),
        }
    }

    fn printer_set_up(&mut self, window: WindowId, result: Result<Option<Vec<u8>>, String>) {
        let Some(gui) = self.windows.get_mut(&window) else { return };
        if let Some(view) = gui.view.as_any().downcast_mut::<PrintWindow>() {
            view.set_up(result);
        }
        gui.window.request_redraw();
    }

    fn split(&mut self, target: &ActiveEventLoop, file: PathBuf) {
        for gui in self.windows.values_mut() {
            let Some(view) = gui.view.as_any().downcast_mut::<SplitWindow>() else { continue };
            view.show(file);
            gui.window.set_minimized(false);
            gui.window.focus_window();
            return gui.window.request_redraw();
        }
        let view = SplitWindow::new(file, self.shared.settings.split.clone());
        let title = format!("PickPic — {}", t("Split a picture", "分割圖片"));
        let attributes = self.attributes(&title, Style::Normal).with_inner_size(LogicalSize::new(760.0, 640.0));
        self.open(target, attributes, Box::new(view));
    }

    fn split_done(&mut self, window: WindowId, file: &PathBuf, result: Result<Pieces, String>) {
        if let Err(reason) = &result {
            log::error!("cannot split {}: {reason}", file.display());
        }
        let Some(gui) = self.windows.get_mut(&window) else { return };
        if let Some(view) = gui.view.as_any().downcast_mut::<SplitWindow>() {
            view.done(file, result);
            gui.window.request_redraw();
        }
    }

    fn combined(&mut self, target: &ActiveEventLoop, window: WindowId, result: Result<Option<RgbaImage>>) {
        // Closing the window is another way to say no.
        let Some(gui) = self.windows.get_mut(&window) else { return };
        let (image, failure) = match result {
            Ok(image) => (image, None),
            Err(e) => (None, Some(format!("{e:#}"))),
        };
        if let Some(reason) = &failure {
            log::error!("cannot combine the pictures: {reason}");
        }
        if let Some(view) = gui.view.as_any().downcast_mut::<CombineWindow>() {
            view.done(failure);
        }
        gui.window.request_redraw();
        if let Some(image) = image {
            self.edit(target, Document::new(image), Meta::default());
        }
    }

    fn insert(&mut self, target: &ActiveEventLoop, window: WindowId, path: &Path) {
        let picture = match read_image(path) {
            Ok(picture) => picture,
            Err(e) => return self.fail(target, format!("{e:#}")),
        };
        let Some(gui) = self.windows.get_mut(&window) else { return };
        if let Some(editor) = gui.view.as_any().downcast_mut::<Editor>() {
            editor.insert(picture);
            gui.window.request_redraw();
        }
    }

    fn add_stamps(&mut self, target: &ActiveEventLoop, window: WindowId, files: &[PathBuf]) {
        let dir = self.shared.paths.stamps_dir();
        let mut added = None;
        for file in files {
            match stamps::import(file, &dir) {
                Ok(path) => added = Some(path),
                Err(e) => self.fail(target, format!("{e:#}")),
            }
        }
        self.shared.stamps.forget();
        let stamp = self.shared.load_stamps().iter().find(|stamp| Some(&stamp.path) == added.as_ref()).cloned();
        let Some(gui) = self.windows.get_mut(&window) else { return };
        if let (Some(editor), Some(stamp)) = (gui.view.as_any().downcast_mut::<Editor>(), stamp) {
            editor.stamp_with(stamp);
            gui.window.request_redraw();
        }
    }

    fn remove_stamp(&mut self, target: &ActiveEventLoop, path: &Path) {
        if let Err(e) = std::fs::remove_file(path) {
            self.fail(target, format!("cannot remove {}: {e}", path.display()));
        }
        self.shared.stamps.forget();
        self.windows.values().for_each(|gui| gui.window.request_redraw());
    }

    fn save_as(&self, image: Arc<RgbaImage>, meta: Meta, effects: String) {
        let settings = self.shared.settings.with(meta.workflow.as_deref());
        let proxy = self.shared.proxy.clone();
        let dir = settings.output.directory.clone().unwrap_or_else(|| self.shared.paths.pictures.clone());
        std::thread::spawn(move || {
            let image = match tasks::with_effects(&image, &effects, &meta, &settings) {
                Ok(image) => image,
                Err(e) => return drop(proxy.send_event(Command::Failed(format!("{e:#}")))),
            };
            let ctx = tasks::context(&settings, &meta, image.width(), image.height());
            let format = settings.output.format.or_png(image.width(), image.height());
            let name = format!("{}.{}", naming::file_stem(&settings.output.file_name, &ctx), format.extension());
            // In one that does not exist yet, zenity would not even start.
            let dir = dir.ancestors().find(|dir| dir.is_dir()).unwrap_or(&dir);
            let mut dialog = rfd::FileDialog::new().set_directory(dir).set_file_name(name);
            for format in Format::ALL {
                dialog = dialog.add_filter(format.label(), &[format.extension()]);
            }
            let Some(path) = dialog.save_file() else { return };
            let result =
                output::encode(&image, Format::from_path(&path).unwrap_or(format), &settings.output.compression)
                    .and_then(|bytes| {
                        std::fs::write(&path, bytes).with_context(|| format!("cannot write {}", path.display()))
                    });
            let _ = proxy.send_event(match result {
                Ok(()) => Command::Notify(t("Saved", "已儲存").into(), path.display().to_string()),
                Err(e) => Command::Failed(format!("{e:#}")),
            });
        });
    }

    // ---- Settings ----

    fn save_settings(&mut self) {
        if let Err(e) = self.shared.settings.save(&self.shared.paths.settings_file()) {
            log::error!("cannot save the settings: {e:#}");
        }
    }

    fn settings_changed(&mut self, before: &Settings) {
        self.save_settings();
        let (old, new) = (&before.general, &self.shared.settings.general);
        if old.theme != new.theme {
            self.windows.values().for_each(|gui| gui.set_theme(new.theme));
        }
        let translate = old.language != new.language;
        if translate {
            apply_language(new.language);
        }
        let workflows = workflow_names(&self.shared.settings);
        if translate || workflows != workflow_names(before) {
            if let Some(tray) = &mut self.tray {
                tray.refresh(workflows);
            }
        }
        if translate {
            let active = i18n::locale();
            for gui in self.windows.values() {
                gui.set_locale(active);
                if let Some(title) = gui.view.title() {
                    gui.window.set_title(&title);
                }
            }
        }
    }

    fn apply_hotkeys(&mut self) {
        if let Some(hotkeys) = &mut self.hotkeys {
            self.shared.hotkey_errors = hotkeys.apply(self.shared.settings.triggers());
        }
        self.redraw_main();
    }

    /// Otherwise the first sign would be a key that does nothing.
    fn report_taken_hotkeys(&mut self, target: &ActiveEventLoop) {
        if self.shared.hotkey_errors.is_empty() || self.shared.session == Session::Wayland {
            return;
        }
        let mut keys = Vec::new();
        for (trigger, key) in self.shared.settings.triggers() {
            if self.shared.hotkey_errors.contains_key(&trigger) {
                keys.push(key);
            }
        }
        let hint = t("Taken by another program or the desktop:", "已被其他程式或桌面環境占用：");
        let toast =
            Toast::new(t("Some hotkeys do not work", "部分快速鍵無法使用"), format!("{hint} {}", keys.join(", ")));
        self.show_toast(target, toast);
    }

    fn redraw_main(&self) {
        if let Some(gui) = self.main.and_then(|id| self.windows.get(&id)) {
            gui.window.request_redraw();
        }
    }

    fn with_main(&mut self, change: impl FnOnce(&mut Main)) {
        let gui = self.main.and_then(|id| self.windows.get_mut(&id));
        if let Some(main) = gui.and_then(|gui| gui.view.as_any().downcast_mut::<Main>()) {
            change(main);
        }
        self.redraw_main();
    }

    fn handle(&mut self, target: &ActiveEventLoop, command: Command) {
        match command {
            Command::Run(trigger) => self.run(target, trigger, true),
            Command::RunAsIs(trigger) => self.run(target, trigger, false),
            Command::Hotkey(id) if self.hotkeys.as_ref().is_some_and(|h| h.is_escape(id)) => {
                if let Some(job) = &self.job {
                    job.stop();
                }
            }
            Command::Hotkey(id) => {
                if let Some(trigger) = self.hotkeys.as_ref().and_then(|h| h.trigger(id)) {
                    self.run(target, trigger, false);
                }
            }
            Command::Show => self.show_main(target),
            Command::OpenFolder => {
                let output = &self.shared.settings.output;
                let dir = output.directory.clone().unwrap_or_else(|| self.shared.paths.pictures.clone());
                let _ = std::fs::create_dir_all(&dir);
                tasks::open_external(dir);
            }
            Command::Quit => self.quit(target),
            Command::Captured(action, desktop) => {
                self.capturing = false;
                match desktop {
                    Ok(desktop) => self.captured(target, action, *desktop),
                    Err(e) => {
                        self.restore_main(target);
                        self.fail(target, format!("{e:#}"));
                    }
                }
            }
            Command::Shared(result) => {
                self.capturing = false;
                let result = match result {
                    Ok(Some(cast)) => self.record_shared(target, cast),
                    // The user would rather not.
                    Ok(None) => return self.restore_main(target),
                    Err(e) => Err(e),
                };
                if let Err(e) = result {
                    self.restore_main(target);
                    self.fail(target, format!("{e:#}"));
                }
            }
            Command::AutoCaptured(run, desktop) => self.auto_captured(target, run, desktop),
            Command::Selected(choice) => self.selected(target, choice),
            Command::FocusOverlay(id) => {
                self.focus_overlay(id);
            }
            Command::PartsFound => {
                self.overlays.iter().filter_map(|id| self.windows.get(id)).for_each(|gui| gui.window.request_redraw());
            }
            Command::RedrawOverlays(except) => {
                for id in self.overlays.iter().filter(|id| **id != except) {
                    if let Some(gui) = self.windows.get(id) {
                        gui.window.request_redraw();
                    }
                }
            }
            Command::Redraw(id) => {
                if let Some(gui) = self.windows.get(&id) {
                    gui.window.request_redraw();
                }
            }
            Command::Watermark(window, step, file) => {
                let Some(gui) = self.windows.get_mut(&window) else { return };
                if let Some(editor) = gui.view.as_any().downcast_mut::<Editor>() {
                    editor.set_watermark(step, &file, &self.shared.settings);
                    gui.window.request_redraw();
                }
            }
            Command::EffectsChanged => {
                for gui in self.windows.values_mut().filter_map(|gui| gui.view.as_any().is::<Editor>().then_some(gui)) {
                    gui.window.request_redraw();
                }
            }
            Command::ApplyToFiles(name, files) => self.apply_to_files(target, &name, files),
            Command::Applied(applied) => self.applied(target, applied),
            Command::ShowPage(page) => {
                self.show_main(target);
                self.with_main(|main| main.page = page);
            }
            Command::Recorded(result) => {
                self.end_job(target);
                match result {
                    Ok(Some(recording)) => {
                        let settings = self.active_settings();
                        tasks::process_recording(recording, self.meta(None), &settings, self.shared.proxy.clone());
                    }
                    Ok(None) => {}
                    Err(e) => self.fail(target, format!("{e:#}")),
                }
            }
            Command::RecordingReady(path, rect, meta, failure) => {
                self.recording_ready(target, path, rect, meta, failure);
            }
            Command::Scrolled(result) => {
                self.end_job(target);
                match result {
                    Ok(Some((image, ending))) => {
                        self.remark = match ending {
                            Ending::Complete | Ending::Stopped => None,
                            Ending::TooTall => {
                                Some(t("Stopped at the greatest possible height", "已達圖片高度上限，擷取到此為止"))
                            }
                            Ending::Lost => Some(t(
                                "Stopped early: the page changed too much to continue",
                                "頁面變化太大，無法繼續接合，已保留前面的內容",
                            )),
                            Ending::Immovable => Some(t("Nothing here reacts to scrolling", "這個區域無法捲動")),
                        };
                        let tasks = self.active_settings().after_capture;
                        self.finish(target, Arc::new(image), self.meta(None), tasks);
                    }
                    Ok(None) => {}
                    Err(e) => self.fail(target, format!("{e:#}")),
                }
            }
            Command::Finish(image, meta, tasks) => self.finish(target, image, meta, tasks),
            Command::EffectsFailed(image, meta, tasks, reason) => {
                self.effects_failed(target, image, meta, tasks, reason);
            }
            Command::Edit(image, meta) => self.edit(target, Document::new((*image).clone()), meta),
            Command::Open(path) => self.open_file(target, &path),
            Command::Insert(window, path) => self.insert(target, window, &path),
            Command::AddStamps(window, files) => self.add_stamps(target, window, &files),
            Command::RemoveStamp(path) => self.remove_stamp(target, &path),
            Command::CopyFile(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.shared.clipboard.set_files(vec![path]);
                self.show_toast(target, Toast::new(t("File copied", "已複製檔案"), name));
            }
            Command::CopyPicture(path) => match read_image(&path) {
                Ok(image) => {
                    let tasks = AfterCapture { copy_image: true, notify: true, ..AfterCapture::NOTHING };
                    self.finish(target, Arc::new(image), Meta::default(), tasks);
                }
                Err(e) => self.fail(target, format!("{e:#}")),
            },
            Command::ReadFile(path) => match read_image(&path) {
                Ok(image) => self.read_text(target, Arc::new(image), true),
                Err(e) => self.fail(target, format!("{e:#}")),
            },
            Command::TextRead(window, copy, text) => self.text_read(target, window, copy, text),
            Command::SaveAs(image, meta, effects) => self.save_as(image, meta, effects),
            Command::Upload(payload, entry) => self.upload_again(target, payload, entry),
            Command::Combine(files) => self.combine(target, files),
            Command::Combined(window, result) => self.combined(target, window, result),
            Command::Print(image, meta, effects) => self.print(target, image, meta, effects),
            Command::PrintFile(path) => self.print_file(target, &path),
            Command::PrinterSetUp(window, result) => self.printer_set_up(window, result),
            Command::Printed(window, result) => self.printed(target, window, result),
            Command::Split(file) => self.split(target, file),
            Command::SplitDone(window, file, result) => self.split_done(window, &file, result),
            Command::Previewed(window, preview) => self.previewed(window, preview),
            Command::UploadTo(payloads, destination) => self.upload_to(target, payloads, &destination),
            Command::ClipboardRead(window, found) => self.clipboard_read(window, found),
            Command::Saved(saved) => self.saved(target, saved),
            Command::Uploaded(delivery, result) => self.uploaded(target, delivery, result),
            Command::CancelUpload(id) => self.cancel_upload(target, id),
            Command::AutoLoggedIn(number, hide, server, result) => {
                self.auto_logged_in(target, number, hide, *server, result);
            }
            Command::TestServer(server) => self.test_server(*server),
            Command::ServerTested(server, result) => self.server_tested(target, *server, result),
            Command::Failed(message) => self.fail(target, message),
            Command::Notify(title, detail) => self.show_toast(target, Toast::new(title, detail)),
            Command::SettingsChanged(before) => self.settings_changed(&before),
            Command::ApplyHotkeys => self.apply_hotkeys(),
            Command::Change(change) => {
                change(&mut self.shared.settings);
                // The main window would, but may not be there.
                self.save_settings();
                self.redraw_main();
            }
            Command::ImportUploader(file) => {
                let dir = self.shared.paths.uploaders_dir();
                match upload::import(&file, &dir) {
                    Ok(uploader) => {
                        // Names of destinations have to be different.
                        let settings = &mut self.shared.settings;
                        if let Some(index) = settings.servers.iter().position(|s| s.name == uploader.name) {
                            let name =
                                settings.free_name(&uploader.name, |s, name| s.servers.iter().any(|o| o.name == name));
                            settings.rename_server(index, name);
                        }
                        self.shared.uploaders = upload::list(&dir);
                        self.shared.settings.upload.destination = uploader.name;
                        self.redraw_main();
                    }
                    Err(e) => self.fail(target, format!("{e:#}")),
                }
            }
            Command::CheckFile(file, other) => self.with_main(|main| main.tools.check(file, other)),
            Command::Thumbnail(entry, image) => self.with_main(|main| main.set_thumbnail(entry, image)),
        }
    }
}

fn workflow_names(settings: &Settings) -> Vec<String> {
    settings.workflows.iter().map(|w| w.name.clone()).collect()
}

fn read_image(path: &Path) -> Result<RgbaImage> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    output::decode(&bytes).with_context(|| path.display().to_string())
}

/// Non-English locales need both the preference and a font that can show them.
pub fn apply_language(language: Language) {
    let wanted = language.resolve(&pickpic_platform::locale());
    let active = if pickpic_core::text::can_display(wanted) { wanted } else { i18n::Locale::En };
    i18n::set_locale(active);
}

impl ApplicationHandler<Command> for App {
    fn resumed(&mut self, target: &ActiveEventLoop) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        self.screen = Screen::open().map_err(|e| log::error!("{e:#}")).ok();
        self.tray = Tray::new(self.shared.proxy.clone(), workflow_names(&self.shared.settings));
        self.shared.tray = self.tray.is_some();
        self.hotkeys = Some(Hotkeys::new(self.shared.proxy.clone()));
        self.apply_hotkeys();
        if !self.background {
            self.show_main(target);
        }
        self.report_taken_hotkeys(target);
        for command in std::mem::take(&mut self.start) {
            self.handle(target, command);
        }
    }

    fn user_event(&mut self, target: &ActiveEventLoop, command: Command) {
        self.handle(target, command);
    }

    fn window_event(&mut self, target: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(gui) = self.windows.get_mut(&id) else { return };
        match &event {
            WindowEvent::CloseRequested if self.overlays.contains(&id) => return self.selected(target, None),
            WindowEvent::CloseRequested => return self.close(target, id),
            WindowEvent::RedrawRequested => {
                match gui.redraw(&mut self.shared) {
                    Ok(false) => {}
                    Ok(true) => self.close(target, id),
                    Err(e) => log::error!("{e:#}"),
                }
                return;
            }
            WindowEvent::DroppedFile(path) => {
                let (path, view) = (path.clone(), gui.view.as_any());
                if view.is::<Editor>() {
                    return self.insert(target, id, &path);
                }
                if view.is::<CombineWindow>() {
                    return self.combine(target, vec![path]);
                }
                if view.is::<SplitWindow>() {
                    return self.split(target, path);
                }
                if view.downcast_ref::<Main>().is_some_and(|main| main.page == Page::Tools) {
                    return self.handle(target, Command::CheckFile(path, false));
                }
                return self.open_file(target, &path);
            }
            _ => {}
        }
        gui.on_event(&event);
    }

    fn exiting(&mut self, _target: &ActiveEventLoop) {
        // They draw through the connection to the desktop, which is about to close.
        self.windows.clear();
    }

    fn about_to_wait(&mut self, target: &ActiveEventLoop) {
        let now = Instant::now();
        if let Some((due, action)) = self.pending {
            if due <= now {
                self.pending = None;
                self.begin(target, action);
            }
        }
        let transfers = self.tick_transfers(target, now);
        self.arrange_transfers(target);
        let leaving = match self.has_left(now) {
            Ok(true) => return target.exit(),
            Ok(false) => None,
            Err(until) => Some(until),
        };
        let pending = self.pending.map(|(due, _)| due);
        let mut next = [self.tick_auto(now), pending, transfers, leaving].into_iter().flatten().min();
        for gui in self.windows.values_mut() {
            match gui.repaint_at {
                Some(at) if at <= now => {
                    gui.repaint_at = None;
                    gui.window.request_redraw();
                }
                Some(at) => next = Some(next.map_or(at, |n| n.min(at))),
                None => {}
            }
        }
        target.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}
