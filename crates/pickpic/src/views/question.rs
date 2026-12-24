//! Asks for what a server needs before an upload can go on.

use crate::app::uploads::{Answer, Next};
use crate::app::{Command, Proxy};
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use egui::{Key, RichText};
use pickpic_core::i18n::t;
use pickpic_core::server::{Login, Problem, Protocol, Server};

pub enum Reply {
    Password(String),
    /// The fingerprint is the right one.
    Trust,
}

pub struct Question {
    server: Server,
    problem: Problem,
    password: String,
    focused: bool,
    /// Everything that waits for the answer. Closing the window is one as well.
    pub next: Vec<Next>,
    proxy: Proxy,
}

/// Where passwords go, in a sentence for the user.
pub fn about_keeping() -> &'static str {
    if cfg!(windows) {
        t(
            "Once it has worked, it is kept encrypted for this Windows account.",
            "登入成功後會加密保存，只有這個 Windows 帳號能讀取。",
        )
    } else {
        t(
            "Once it has worked, the keyring of the desktop keeps it. Without a keyring you are asked again after a restart.",
            "登入成功後由桌面環境的鑰匙圈保存；沒有鑰匙圈時，下次啟動會再詢問。",
        )
    }
}

impl Question {
    pub const SIZE: (f64, f64) = (480.0, 236.0);

    pub fn new(server: Server, problem: Problem, next: Next, proxy: Proxy) -> Self {
        Self { server, problem, password: String::new(), focused: false, next: vec![next], proxy }
    }

    /// Whether the answer settles this as well.
    pub fn is_about(&self, server: &Server, problem: &Problem) -> bool {
        match (&self.problem, problem) {
            (Problem::Password { .. }, Problem::Password { .. }) => self.server.password_id() == server.password_id(),
            (own, other) => own == other && self.server.identity() == server.identity(),
        }
    }

    fn answer(&mut self, reply: Option<Reply>) {
        if self.next.is_empty() {
            return;
        }
        let next = std::mem::take(&mut self.next);
        let answer = Answer { server: self.server.clone(), problem: self.problem.clone(), reply, next };
        // Fails only while the application is shutting down.
        let _ = self.proxy.send_event(Command::Answered(answer.into()));
    }

    fn password(&mut self, ui: &mut egui::Ui, refused: bool) {
        let server = &self.server;
        let user = format!("{}@{}", server.user.trim(), server.host.trim());
        let (title, place) = match (server.protocol, server.login) {
            (Protocol::S3, _) => (t("Secret access key", "私密存取金鑰"), server.user.trim().to_owned()),
            (Protocol::Sftp, Login::Key) => (t("Password of the key", "金鑰的密碼"), server.key_file.trim().to_owned()),
            _ => (t("Password", "密碼"), user),
        };
        ui.label(RichText::new(format!("{title} · {}", server.name)).size(16.0).strong());
        ui.add(egui::Label::new(place).truncate());
        ui.add_space(4.0);
        let edit = egui::TextEdit::singleline(&mut self.password).password(true).desired_width(f32::INFINITY);
        let field = ui.add(edit.margin(egui::vec2(8.0, 6.0)));
        if !std::mem::replace(&mut self.focused, true) {
            field.request_focus();
        }
        if refused {
            ui.colored_label(DANGER, t("The previous one was refused.", "上一個密碼不正確。"));
        }
        ui.weak(about_keeping());
    }

    fn fingerprint(&self, ui: &mut egui::Ui, fingerprint: &str) {
        ui.label(RichText::new(t("Is this the right server?", "這是正確的伺服器嗎？")).size(16.0).strong());
        let host = self.server.host.trim();
        ui.label(if self.server.protocol == Protocol::Sftp {
            format!("{} {host}", t("This is the first connection to", "第一次連線到"))
        } else {
            format!("{} {host}", t("No known authority vouches for the certificate of", "憑證不是由公認機構簽發："))
        });
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(fingerprint).monospace().size(12.5)).wrap());
        ui.add_space(2.0);
        ui.weak(t(
            "Compare this fingerprint with the one that the administrator of the server gives you. From now on every other one is refused.",
            "請與伺服器管理者提供的指紋核對。確認後，指紋若有不同就會拒絕連線。",
        ));
    }
}

impl Drop for Question {
    fn drop(&mut self) {
        self.answer(None);
    }
}

impl View for Question {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let frame = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(egui::Margin::symmetric(18, 14));
        let problem = self.problem.clone();
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        let (mut agreed, mut cancelled) = (false, escape);
        egui::Panel::bottom("buttons").frame(frame).show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, ready) = match problem {
                    Problem::Password { .. } => (t("Continue", "繼續"), !self.password.is_empty()),
                    Problem::Identity { .. } => (t("Trust this server", "信任這台伺服器"), true),
                };
                let button = egui::Button::new(RichText::new(label).color(ON_ACCENT).strong()).fill(ACCENT);
                agreed = ui.add_enabled(ready, button).clicked();
                cancelled |= ui.button(t("Cancel", "取消")).clicked();
            });
        });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| match &problem {
            Problem::Password { refused } => {
                self.password(ui, *refused);
                agreed |= enter && !self.password.is_empty();
            }
            Problem::Identity { fingerprint, .. } => self.fingerprint(ui, fingerprint),
        });
        if agreed {
            let password = std::mem::take(&mut self.password);
            let trust = matches!(problem, Problem::Identity { .. });
            self.answer(Some(if trust { Reply::Trust } else { Reply::Password(password) }));
        }
        cx.close = agreed || cancelled;
    }
}
