//! Asks for what a server needs before an upload can go on.

use crate::app::uploads::{Answer, Next};
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use egui::{Key, RichText};
use pickpic_core::i18n::{fmt, tr, Msg};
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
    /// Nothing if the user does not want to go on.
    reply: Option<Reply>,
    /// Everything that waits for the answer.
    pub next: Vec<Next>,
}

/// Where passwords go, in a sentence for the user.
pub fn about_keeping() -> &'static str {
    if cfg!(windows) {
        tr(Msg::QuestionKeepWindows)
    } else {
        tr(Msg::QuestionKeepLinux)
    }
}

impl Question {
    pub const SIZE: (f64, f64) = (480.0, 236.0);

    pub fn new(server: Server, problem: Problem, next: Next) -> Self {
        Self { server, problem, password: String::new(), focused: false, reply: None, next: vec![next] }
    }

    /// Whether the answer settles this as well.
    pub fn is_about(&self, server: &Server, problem: &Problem) -> bool {
        match (&self.problem, problem) {
            (Problem::Password { .. }, Problem::Password { .. }) => self.server.password_id() == server.password_id(),
            (own, other) => own == other && self.server.identity() == server.identity(),
        }
    }

    /// To be asked when the window closes, whatever the way.
    pub fn answer(&mut self) -> Answer {
        let (reply, next) = (self.reply.take(), std::mem::take(&mut self.next));
        Answer { server: self.server.clone(), problem: self.problem.clone(), reply, next }
    }

    fn password(&mut self, ui: &mut egui::Ui, refused: bool) {
        let server = &self.server;
        let user = format!("{}@{}", server.user.trim(), server.host.trim());
        let (title, place) = match (server.protocol, server.login) {
            (Protocol::S3, _) => (tr(Msg::QuestionSecretAccessKey), server.user.trim().to_owned()),
            (Protocol::Sftp, Login::Key) => (tr(Msg::QuestionKeyPassword), server.key_file.trim().to_owned()),
            _ => (tr(Msg::QuestionPassword), user),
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
            ui.colored_label(DANGER, tr(Msg::QuestionRefused));
        }
        ui.weak(about_keeping());
    }

    fn fingerprint(&self, ui: &mut egui::Ui, fingerprint: &str) {
        ui.label(RichText::new(tr(Msg::QuestionRightServer)).size(16.0).strong());
        let host = self.server.host.trim();
        ui.label(if self.server.protocol == Protocol::Sftp {
            fmt::question_first_connection(host)
        } else {
            fmt::question_untrusted_cert(host)
        });
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(fingerprint).monospace().size(12.5)).wrap());
        ui.add_space(2.0);
        ui.weak(tr(Msg::QuestionFingerprintHint));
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
                    Problem::Password { .. } => (tr(Msg::QuestionContinue), !self.password.is_empty()),
                    Problem::Identity { .. } => (tr(Msg::QuestionTrustServer), true),
                };
                let button = egui::Button::new(RichText::new(label).color(ON_ACCENT).strong()).fill(ACCENT);
                agreed = ui.add_enabled(ready, button).clicked();
                cancelled |= ui.button(tr(Msg::CommonCancel)).clicked();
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
            self.reply = Some(if trust { Reply::Trust } else { Reply::Password(password) });
        }
        cx.close = agreed || cancelled;
    }
}
