//! Uploads, and the questions that have to be answered before some of them work.

use super::{App, Command, Shared, Style};
use crate::tasks::{self, Delivery, Destination, Meta, Payload};
use crate::views::question::{Question, Reply};
use crate::views::small::Toast;
use anyhow::{ensure, Context as _, Result};
use pickpic_core::config::{Settings, Upload};
use pickpic_core::i18n::t;
use pickpic_core::naming;
use pickpic_core::server::{Problem, Server, Tested};
use pickpic_core::upload::{Uploaded, Uploader};
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowLevel;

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

/// Others would open a program that the user does not expect, or none at all.
pub fn is_web(link: &str) -> bool {
    link.starts_with("https://") || link.starts_with("http://")
}

impl Shared {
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
                let delivery = Delivery { payload, entry, auto: None, destination, names, settings };
                self.deliver(target, delivery.into());
            }
            Err(e) => self.fail(target, format!("{e:#}")),
        }
    }

    fn deliver(&mut self, target: &ActiveEventLoop, delivery: Box<Delivery>) {
        let name = delivery.destination.name().to_owned();
        self.show_toast(target, Toast::new(t("Uploading…", "上傳中…"), name));
        tasks::upload(delivery, self.shared.secrets.clone(), self.shared.proxy.clone());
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

    pub(super) fn uploaded(&mut self, target: &ActiveEventLoop, delivery: Box<Delivery>, result: Result<Uploaded>) {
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

    fn upload_ended(&mut self, target: &ActiveEventLoop, delivery: &Delivery, result: Result<Uploaded>) {
        let file = if let Payload::File(path) = &delivery.payload { Some(path.clone()) } else { None };
        let failed = |e| format!("{}: {e:#}", t("Upload failed", "上傳失敗"));
        let uploaded = match (result, delivery.auto) {
            (Ok(uploaded), _) => uploaded,
            (Err(e), None) => return self.fail(target, failed(e)),
            (Err(e), Some(run)) => return self.auto_done(target, run, file, Some(failed(e))),
        };
        if let Some(entry) = delivery.entry {
            if let Err(e) = self.shared.history.set_url(entry, uploaded.url.clone(), uploaded.deletion_url) {
                log::error!("cannot update the history: {e:#}");
            }
        }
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
        let size = LogicalSize::new(Question::SIZE.0, Question::SIZE.1);
        let mut attributes = self
            .attributes(&title, Style::Normal)
            .with_inner_size(size)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop);
        if let Some(monitor) = target.primary_monitor() {
            let (at, room, size) =
                (monitor.position(), monitor.size(), size.to_physical::<i32>(monitor.scale_factor()));
            let (x, y) = (at.x + (room.width as i32 - size.width) / 2, at.y + (room.height as i32 - size.height) / 2);
            attributes = attributes.with_position(PhysicalPosition::new(x, y));
        }
        let question = Question::new(server, problem, next, self.shared.proxy.clone());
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
