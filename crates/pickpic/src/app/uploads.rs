//! Uploads, and the questions that have to be answered before some of them work.

use super::{App, Command, Leaving, Shared, Style};
use crate::clipboard::Found;
use crate::tasks::{self, Delivery, Destination, Meta, Payload};
use crate::views::confirm::{self, ConfirmWindow, Preview, Proposal};
use crate::views::question::{Question, Reply};
use crate::views::send::SendWindow;
use crate::views::small::Toast;
use anyhow::{ensure, Context as _, Result};
use pickpic_core::config::{Action, Settings, Upload};
use pickpic_core::i18n::t;
use pickpic_core::server::{Problem, Protocol, Server, Tested};
use pickpic_core::transfer::{Cancelled, Pace, Progress, Stage};
use pickpic_core::upload::{Uploaded, Uploader};
use pickpic_core::{naming, RgbaImage};
use pickpic_platform::Session;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event_loop::ActiveEventLoop;
use winit::window::{WindowAttributes, WindowId, WindowLevel};

/// What to go on with after an answer.
pub enum Next {
    Upload(Box<Delivery>),
    /// The start of automatic captures with this number, and whether to hide the
    /// main window.
    Auto(u32, bool),
    /// The test of the connection in the settings.
    Test,
}

pub struct Answer {
    pub server: Server,
    pub problem: Problem,
    /// Nothing if the user does not want to go on.
    pub reply: Option<Reply>,
    pub next: Vec<Next>,
}

/// How long an upload may take to end after it was cancelled. It may be waiting for
/// something that cannot be interrupted.
const PATIENCE: Duration = Duration::from_secs(10);

/// An upload in progress.
pub struct Transfer {
    pub id: u64,
    pub name: String,
    pub destination: String,
    pub progress: Arc<Progress>,
    pub pace: Pace,
    /// Not shown, as it belongs to automatic captures.
    pub quiet: bool,
    /// Whether what was sent stays on the server if the connection just ends.
    leaves_parts: bool,
    /// Once it was cancelled, when to stop waiting for it.
    until: Option<Instant>,
}

impl Transfer {
    fn new(delivery: &Delivery) -> Self {
        let name = match &delivery.payload {
            Payload::File(path) => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            Payload::Image(_) => t("Picture", "圖片").to_owned(),
            Payload::Text(_) => t("Text", "文字").to_owned(),
        };
        let leaves_parts =
            matches!(&delivery.destination, Destination::Server(server) if server.protocol != Protocol::S3);
        Self {
            id: delivery.id,
            name,
            destination: delivery.destination.name().to_owned(),
            progress: delivery.progress.clone(),
            pace: Pace::default(),
            quiet: delivery.auto.is_some(),
            leaves_parts,
            until: None,
        }
    }

    /// What to say after it was cancelled.
    fn farewell(&self, remains: bool) -> Toast {
        let Self { name, destination, .. } = self;
        log::info!(
            "the upload of {name} to {destination} was cancelled{}",
            if remains { ", but may be there" } else { "" }
        );
        let detail = match (remains, self.progress.stage()) {
            (false, _) => name.clone(),
            (true, Stage::Waiting) => {
                format!("{name} {} {destination}", t("was sent already, and may be on", "已全部送出，可能已存到"))
            }
            (true, _) => {
                let place = t("An incomplete file may be left on", "不完整的檔案可能還留在");
                format!("{place} {destination}{}{name}", t(": ", "："))
            }
        };
        Toast::new(t("Upload cancelled", "已取消上傳"), detail)
    }
}

/// Others would open a program that the user does not expect, or none at all.
pub fn is_web(link: &str) -> bool {
    link.starts_with("https://") || link.starts_with("http://")
}

impl Shared {
    /// How many uploads there are to be seen.
    pub fn watched(&self) -> usize {
        self.transfers.iter().filter(|transfer| !transfer.quiet).count()
    }

    pub fn destination(&self, upload: &Upload) -> Result<Destination> {
        let name = upload.destination.as_str();
        ensure!(!name.is_empty(), t("No upload destination is chosen", "尚未選擇上傳目的地").to_owned());
        if name == "Imgur" {
            let id = upload.imgur_client_id.trim();
            ensure!(!id.is_empty(), t("The Imgur Client ID is missing", "尚未填寫 Imgur Client ID").to_owned());
            return Ok(Destination::Web(Uploader::imgur(id).into()));
        }
        if let Some(server) = self.settings.servers.iter().find(|s| s.name == name) {
            return Ok(Destination::Server(server.clone().into()));
        }
        let found = self.uploaders.iter().find(|(_, u)| u.name == name);
        let uploader = found.with_context(|| format!("no uploader is named {name}"))?.1.clone();
        Ok(Destination::Web(uploader.into()))
    }
}

impl App {
    /// `names` is what patterns refer to in the folder and file name on a server.
    pub(super) fn upload(
        &mut self,
        target: &ActiveEventLoop,
        payload: Payload,
        entry: Option<i64>,
        names: naming::Context,
        settings: Settings,
    ) {
        match self.shared.destination(&settings.upload) {
            Ok(destination) => {
                self.deliver(target, Delivery::new(payload, entry, None, destination, names, settings).into());
            }
            Err(e) => self.fail(target, format!("{e:#}")),
        }
    }

    /// Shows it first. `image` is what is in the file, as far as that is known.
    pub(super) fn propose(&mut self, target: &ActiveEventLoop, proposal: Proposal, image: Option<Arc<RgbaImage>>) {
        let preview = confirm::preview(&proposal.payload, image);
        let title = format!("PickPic — {}", t("Upload", "上傳"));
        let attributes = self.in_front(target, &title, ConfirmWindow::SIZE);
        let Some(window) = self.open(target, attributes, Box::new(ConfirmWindow::new(proposal))) else { return };
        let proxy = self.shared.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(Command::Previewed(window, preview()));
        });
    }

    pub(super) fn previewed(&mut self, window: WindowId, preview: Preview) {
        let Some(gui) = self.windows.get_mut(&window) else { return };
        if let Some(view) = gui.view.as_any().downcast_mut::<ConfirmWindow>() {
            view.show(preview);
            gui.window.request_redraw();
        }
    }

    /// The window has closed, whatever the way.
    pub(super) fn decided(&mut self, target: &ActiveEventLoop, window: &ConfirmWindow) {
        let (proposal, destination) = window.decision();
        let Proposal { payload, entry, names, mut settings, notify, .. } = proposal;
        if let Some(destination) = destination {
            settings.upload.destination = destination;
            let entry = entry.map_or_else(|entry| self.remember(entry), Some);
            return self.upload(target, payload, entry, names, settings);
        }
        log::info!("the user does not want to upload it");
        if !notify {
            return;
        }
        let toast = if let Payload::File(path) = payload {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            Toast { target: Some(path), ..Toast::new(t("Saved, not uploaded", "已儲存，沒有上傳"), name) }
        } else {
            Toast::new(t("Not uploaded", "沒有上傳"), "")
        };
        self.show_toast(target, Toast { image: window.picture(), ..toast });
    }

    /// For a window in the middle of the screen, that nothing should hide.
    fn in_front(&self, target: &ActiveEventLoop, title: &str, size: (f64, f64)) -> WindowAttributes {
        let size = LogicalSize::new(size.0, size.1);
        let attributes = self.attributes(title, Style::Normal).with_inner_size(size);
        let attributes = attributes.with_window_level(WindowLevel::AlwaysOnTop);
        let Some(monitor) = target.primary_monitor() else { return attributes };
        let (at, room, size) = (monitor.position(), monitor.size(), size.to_physical::<i32>(monitor.scale_factor()));
        let (x, y) = (at.x + (room.width as i32 - size.width) / 2, at.y + (room.height as i32 - size.height) / 2);
        attributes.with_position(PhysicalPosition::new(x, y))
    }

    pub(super) fn deliver(&mut self, target: &ActiveEventLoop, mut delivery: Box<Delivery>) {
        self.deliveries += 1;
        delivery.id = self.deliveries;
        delivery.progress = Arc::default();
        let transfer = Transfer::new(&delivery);
        if !transfer.quiet {
            self.panel_hidden = false;
            if self.shared.session == Session::Wayland {
                self.show_toast(target, Toast::new(t("Uploading…", "上傳中…"), &transfer.destination));
            }
        }
        self.shared.transfers.push(transfer);
        self.redraw_main();
        tasks::upload(delivery, self.shared.secrets.clone(), self.shared.proxy.clone());
    }

    /// It ends soon, but not before what was sent is removed again.
    pub(super) fn cancel_upload(&mut self, target: &ActiveEventLoop, id: u64) {
        let Some(transfer) = self.shared.transfers.iter_mut().find(|transfer| transfer.id == id) else { return };
        transfer.progress.stop();
        // Before anything was sent, there is nothing to wait for.
        let patience = if transfer.progress.stage() == Stage::Connecting { Duration::ZERO } else { PATIENCE };
        transfer.until = Some(Instant::now() + patience);
        self.tick_transfers(target, Instant::now());
        self.redraw_main();
    }

    /// Forgets cancelled uploads that do not end. Returns when to look again.
    pub(super) fn tick_transfers(&mut self, target: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        while let Some(i) = self.shared.transfers.iter().position(|t| t.until.is_some_and(|until| until <= now)) {
            let transfer = self.shared.transfers.remove(i);
            let remains = match transfer.progress.stage() {
                Stage::Connecting => false,
                Stage::Sending => transfer.leaves_parts,
                Stage::Waiting => true,
            };
            self.take_leave(target, &transfer, remains);
        }
        self.shared.transfers.iter().filter_map(|transfer| transfer.until).min()
    }

    fn take_leave(&mut self, target: &ActiveEventLoop, transfer: &Transfer, remains: bool) {
        let toast = transfer.farewell(remains);
        if !transfer.quiet && !matches!(self.leaving, Some(Leaving::Cancelled(_))) {
            self.show_toast(target, toast);
        }
        self.redraw_main();
    }

    /// Cancels all of them.
    pub(super) fn cancel_uploads(&mut self, target: &ActiveEventLoop) {
        let all: Vec<u64> = self.shared.transfers.iter().map(|transfer| transfer.id).collect();
        for id in all {
            self.cancel_upload(target, id);
        }
    }

    /// Of a file that is already known, for example from the history.
    pub(super) fn upload_again(&mut self, target: &ActiveEventLoop, payload: Payload, entry: Option<i64>) {
        let settings = self.shared.settings.clone();
        let known = entry.and_then(|time| self.shared.history.entries().iter().find(|e| e.time == time));
        let (width, height) = known.map_or((0, 0), |e| (e.width, e.height));
        let meta = Meta { title: known.map(|e| e.window.clone()).unwrap_or_default(), ..Meta::default() };
        let names = tasks::context(&settings, &meta, width, height);
        self.upload(target, payload, entry, names, settings);
    }

    /// To this place, whatever the settings say.
    pub(super) fn upload_to(&mut self, target: &ActiveEventLoop, payloads: Vec<Payload>, destination: &str) {
        let mut settings = self.shared.settings.clone();
        destination.clone_into(&mut settings.upload.destination);
        for payload in payloads {
            let (width, height) = match &payload {
                Payload::Image(image) => image.dimensions(),
                _ => (0, 0),
            };
            let names = tasks::context(&settings, &Meta::default(), width, height);
            self.upload(target, payload, None, names, settings.clone());
        }
    }

    /// Opens a window with what is on the clipboard.
    pub(super) fn show_clipboard(&mut self, target: &ActiveEventLoop) {
        let title = format!("PickPic — {}", Action::UploadClipboard.label());
        let attributes = self.attributes(&title, Style::Normal).with_inner_size(LogicalSize::new(560.0, 380.0));
        let view = SendWindow::new(self.shared.settings.upload.destination.clone());
        let Some(window) = self.open(target, attributes, Box::new(view)) else { return };
        let proxy = self.shared.proxy.clone();
        self.shared.clipboard.read(move |found| {
            let _ = proxy.send_event(Command::ClipboardRead(window, found));
        });
    }

    pub(super) fn clipboard_read(&mut self, window: WindowId, found: Found) {
        let Some(gui) = self.windows.get_mut(&window) else { return };
        if let Some(view) = gui.view.as_any().downcast_mut::<SendWindow>() {
            view.show(found);
            gui.window.request_redraw();
        }
    }

    pub(super) fn uploaded(&mut self, target: &ActiveEventLoop, delivery: Box<Delivery>, result: Result<Uploaded>) {
        let own = self.shared.transfers.iter().position(|transfer| transfer.id == delivery.id);
        let transfer = own.map(|i| self.shared.transfers.remove(i));
        self.redraw_main();
        if delivery.progress.is_stopped() {
            return match (result, transfer) {
                (Ok(uploaded), _) => self.uploaded_anyway(target, &delivery, uploaded),
                (Err(e), Some(transfer)) => {
                    let remains = e.downcast_ref::<Cancelled>().is_some_and(|reason| reason.remains);
                    self.take_leave(target, &transfer, remains);
                }
                // It was forgotten already.
                (Err(_), None) => {}
            };
        }
        let problem = result.as_ref().err().and_then(|e| e.downcast_ref::<Problem>()).cloned();
        match (problem, &delivery.destination) {
            // Nobody may be there to answer if it was captured automatically.
            (Some(problem), Destination::Server(server)) if delivery.auto.is_none() => {
                let server = (**server).clone();
                self.ask(target, server, problem, Next::Upload(delivery));
            }
            _ => self.upload_ended(target, &delivery, result),
        }
    }

    /// It was too late to cancel it. The link may be needed to remove the file.
    fn uploaded_anyway(&mut self, target: &ActiveEventLoop, delivery: &Delivery, uploaded: Uploaded) {
        log::info!("too late to cancel the upload to {}", delivery.destination.name());
        let mut toast = Toast::new(t("Too late to cancel, it is uploaded", "來不及取消，檔案已上傳"), &uploaded.url);
        toast.target = is_web(&uploaded.url).then(|| uploaded.url.clone().into());
        self.remember_link(delivery, uploaded);
        self.show_toast(target, toast);
    }

    fn remember_link(&mut self, delivery: &Delivery, uploaded: Uploaded) {
        let Some(entry) = delivery.entry else { return };
        if let Err(e) = self.shared.history.set_url(entry, uploaded.url, uploaded.deletion_url) {
            log::error!("cannot update the history: {e:#}");
        }
    }

    fn upload_ended(&mut self, target: &ActiveEventLoop, delivery: &Delivery, result: Result<Uploaded>) {
        let file = if let Payload::File(path) = &delivery.payload { Some(path.clone()) } else { None };
        let failed = |e| format!("{}: {e:#}", t("Upload failed", "上傳失敗"));
        let uploaded = match (result, delivery.auto) {
            (Ok(uploaded), _) => uploaded,
            (Err(e), None) => return self.fail(target, failed(e)),
            (Err(e), Some(run)) => return self.auto_done(target, run, file, Some(failed(e))),
        };
        self.remember_link(delivery, uploaded.clone());
        if let Some(run) = delivery.auto {
            return self.auto_done(target, run, file, None);
        }
        self.shared.clipboard.set_text(&uploaded.url);
        let mut toast = Toast::new(t("Uploaded, link copied", "上傳完成，已複製連結"), &uploaded.url);
        if is_web(&uploaded.url) {
            if delivery.settings.upload.open_url {
                tasks::open_external(&uploaded.url);
            }
            toast.target = Some(uploaded.url.into());
        }
        self.show_toast(target, toast);
    }

    /// Lets the user settle the problem, once for everything that waits for it.
    pub(super) fn ask(&mut self, target: &ActiveEventLoop, mut server: Server, problem: Problem, next: Next) {
        log::info!("{}: {problem}", server.name);
        // Something else may have asked the same meanwhile.
        match &problem {
            Problem::Identity { changed: true, .. } => return self.give_up(target, next, &server, problem),
            Problem::Identity { fingerprint, .. } => {
                let same = |s: &Server| s.identity() == server.identity() && s.fingerprint == *fingerprint;
                if self.shared.settings.servers.iter().any(same) {
                    server.fingerprint.clone_from(fingerprint);
                    return self.go_on(target, next, &server);
                }
            }
            Problem::Password { refused: false } => {
                if server.password_id().is_some_and(|id| self.shared.secrets.state(&id).is_some()) {
                    return self.go_on(target, next, &server);
                }
            }
            Problem::Password { refused: true } => {}
        }
        for gui in self.windows.values_mut() {
            if let Some(question) = gui.view.as_any().downcast_mut::<Question>() {
                if question.is_about(&server, &problem) {
                    question.next.push(next);
                    return gui.window.focus_window();
                }
            }
        }
        let title = format!("PickPic — {}", server.name);
        let attributes = self.in_front(target, &title, Question::SIZE).with_resizable(false);
        let question = Question::new(server, problem, next);
        self.open(target, attributes, Box::new(question));
    }

    pub(super) fn answered(&mut self, target: &ActiveEventLoop, answer: Answer) {
        let Answer { mut server, problem, reply, next } = answer;
        match (reply, &problem) {
            (None, _) => {
                for next in next {
                    self.give_up(target, next, &server, problem.clone());
                }
                return;
            }
            (Some(Reply::Password(password)), _) => {
                if let Some(id) = server.password_id() {
                    self.shared.secrets.enter(&id, password);
                }
            }
            (Some(Reply::Trust), Problem::Identity { fingerprint, .. }) => {
                server.fingerprint.clone_from(fingerprint);
                let before = self.shared.settings.clone();
                self.shared.settings.confirm_server(&server);
                self.settings_changed(&before);
                self.redraw_main();
            }
            (Some(Reply::Trust), _) => {}
        }
        for next in next {
            self.go_on(target, next, &server);
        }
    }

    fn go_on(&mut self, target: &ActiveEventLoop, next: Next, server: &Server) {
        match next {
            Next::Upload(mut delivery) => {
                if let Destination::Server(own) = &mut delivery.destination {
                    own.fingerprint.clone_from(&server.fingerprint);
                }
                self.deliver(target, delivery);
            }
            Next::Auto(number, hide) => self.log_in_for_auto(server.clone(), number, hide),
            Next::Test => self.test_server(server.clone()),
        }
    }

    fn give_up(&mut self, target: &ActiveEventLoop, next: Next, server: &Server, problem: Problem) {
        match next {
            Next::Upload(delivery) => self.upload_ended(target, &delivery, Err(problem.into())),
            // Its first upload tells what is wrong; the files are kept.
            Next::Auto(number, hide) => self.launch_auto(target, number, hide),
            Next::Test => self.show_test(server, Err(problem.into())),
        }
    }

    /// Answers with [`Command::ServerTested`].
    pub(super) fn test_server(&mut self, server: Server) {
        let settings = &self.shared.settings;
        let names = tasks::context(settings, &Meta::default(), 0, 0);
        let (secrets, proxy) = (self.shared.secrets.clone(), self.shared.proxy.clone());
        std::thread::spawn(move || {
            let result = secrets.using(&server, true, |password| server.test(password, &names));
            let _ = proxy.send_event(Command::ServerTested(server.into(), result));
        });
    }

    pub(super) fn server_tested(&mut self, target: &ActiveEventLoop, server: Server, result: Result<Tested>) {
        match result.as_ref().err().and_then(|e| e.downcast_ref::<Problem>()).cloned() {
            Some(problem) => self.ask(target, server, problem, Next::Test),
            None => self.show_test(&server, result),
        }
    }

    fn show_test(&mut self, server: &Server, result: Result<Tested>) {
        if let Err(e) = &result {
            log::info!("test of {}: {e:#}", server.name);
        }
        self.with_main(|main| main.servers.tested(&server.name, result));
    }
}
