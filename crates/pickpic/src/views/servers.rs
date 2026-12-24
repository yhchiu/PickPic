//! The servers among the upload destinations, and the form to change one.

use super::question::about_keeping;
use super::{card, name_field, remove_button};
use crate::app::{Command, Proxy, Shared};
use crate::gui::{ACCENT, DANGER};
use crate::secrets::State;
use crate::tasks::{self, Meta};
use egui::{vec2, RichText};
use pickpic_core::config::Settings;
use pickpic_core::i18n::t;
use pickpic_core::server::{Login, Protocol, Server, Tested};

const WIDTH: f32 = 380.0;

/// What the page remembers.
#[derive(Default)]
pub struct Servers {
    form: Option<Form>,
}

struct Form {
    index: usize,
    /// What the password belonged to when the form was opened.
    before: Option<String>,
    password: String,
    /// What the password above was last entered for.
    entered: Option<String>,
    /// What the system was last asked about.
    looked: Option<String>,
    test: Option<Test>,
}

enum Test {
    Running(String),
    Ended(Result<Tested, String>),
}

impl Servers {
    /// The choices in the list of destinations.
    pub fn rows(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let mut toggled = None;
        let Settings { servers, upload, .. } = &mut shared.settings;
        for (index, server) in servers.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.radio_value(&mut upload.destination, server.name.clone(), &server.name);
                ui.weak(server.summary());
                let open = self.form.as_ref().is_some_and(|form| form.index == index);
                if ui.small_button(if open { t("Done", "完成") } else { t("Edit", "編輯") }).clicked() {
                    toggled = Some((index, open));
                }
            });
        }
        if let Some((index, open)) = toggled {
            std::mem::take(self).leave(shared);
            if !open {
                self.open(shared, index);
            }
        }
    }

    pub fn add_button(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        if ui.button(t("Add a server (SFTP, FTP, S3)…", "新增伺服器（SFTP、FTP、S3）…")).clicked() {
            std::mem::take(self).leave(shared);
            let name =
                shared.settings.free_name(t("Server", "伺服器"), |s, name| is_taken(s, &shared.uploaders, name));
            shared.settings.upload.destination.clone_from(&name);
            shared.settings.servers.push(Server { name, ..Server::default() });
            self.open(shared, shared.settings.servers.len() - 1);
        }
    }

    fn open(&mut self, shared: &Shared, index: usize) {
        let before = shared.settings.servers[index].password_id();
        self.form = Some(Form { index, before, password: String::new(), entered: None, looked: None, test: None });
    }

    /// Forgets a password that no server needs any more. Called whenever the form
    /// is closed.
    pub fn leave(self, shared: &Shared) {
        if let Some(form) = self.form {
            forget_unused(shared, form.before);
        }
    }

    pub fn tested(&mut self, name: &str, result: anyhow::Result<Tested>) {
        if let Some(form) = &mut self.form {
            if matches!(&form.test, Some(Test::Running(own)) if own == name) {
                form.test = Some(Test::Ended(result.map_err(|e| format!("{e:#}"))));
            }
        }
    }

    pub fn form(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let Some(form) = &mut self.form else { return };
        let Some(server) = shared.settings.servers.get(form.index) else { return self.form = None };
        let (title, index) = (server.name.clone(), form.index);
        let (mut name, mut done, mut removed) = (None, false, false);
        card(ui, &title, |ui| {
            egui::Grid::new("server").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
                ui.label(t("Name", "名稱"));
                ui.horizontal(|ui| {
                    let taken = |name: &str| is_taken(&shared.settings, &shared.uploaders, name);
                    name = name_field(ui, "name", &title, taken);
                });
                ui.end_row();
                form.place(ui, shared);
            });
            form.notes(ui, shared);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let running = matches!(form.test, Some(Test::Running(_)));
                let test = egui::Button::new(t("Test the connection", "測試連線"));
                if ui.add_enabled(!running, test).clicked() {
                    form.test = Some(Test::Running(title.clone()));
                    shared.send(Command::TestServer(shared.settings.servers[index].clone().into()));
                }
                done = ui.button(t("Done", "完成")).clicked();
                removed = remove_button(ui, "remove");
            });
            form.result(ui);
        });
        if let Some(name) = name {
            if let Some(Test::Running(own)) = &mut form.test {
                own.clone_from(&name);
            }
            shared.settings.rename_server(index, name);
        }
        if removed {
            let server = shared.settings.remove_server(index);
            forget_unused(shared, server.password_id());
        }
        if done || removed {
            std::mem::take(self).leave(shared);
        }
    }
}

/// Names of destinations have to be different.
fn is_taken(
    settings: &Settings,
    uploaders: &[(std::path::PathBuf, pickpic_core::upload::Uploader)],
    name: &str,
) -> bool {
    name == "Imgur" || settings.servers.iter().any(|s| s.name == name) || uploaders.iter().any(|(_, u)| u.name == name)
}

fn forget_unused(shared: &Shared, id: Option<String>) {
    let Some(id) = id else { return };
    if shared.settings.servers.iter().all(|s| s.password_id().as_ref() != Some(&id)) {
        let secrets = shared.secrets.clone();
        std::thread::spawn(move || secrets.forget(&id));
    }
}

fn text(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.label(label);
    ui.add(egui::TextEdit::singleline(value).desired_width(WIDTH).hint_text(hint));
    ui.end_row();
}

impl Form {
    /// The rows of the grid.
    fn place(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let server = &mut shared.settings.servers[self.index];
        let identity = server.identity();
        ui.label(t("Protocol", "協定"));
        egui::ComboBox::from_id_salt("protocol").width(200.0).selected_text(server.protocol.label()).show_ui(
            ui,
            |ui| {
                for protocol in Protocol::ALL {
                    ui.selectable_value(&mut server.protocol, protocol, protocol.label());
                }
            },
        );
        ui.end_row();
        let s3 = server.protocol == Protocol::S3;
        if s3 {
            text(ui, t("Service", "服務網址"), &mut server.host, t("empty for Amazon", "留空代表 Amazon"));
            text(ui, t("Region", "區域"), &mut server.region, "us-east-1");
            text(ui, t("Bucket", "儲存貯體"), &mut server.bucket, "");
            text(ui, t("Access key ID", "存取金鑰 ID"), &mut server.user, "");
        } else {
            ui.label(t("Host", "主機"));
            ui.horizontal(|ui| {
                let host = egui::TextEdit::singleline(&mut server.host).desired_width(260.0).hint_text("files.example");
                if ui.add(host).lost_focus() {
                    server.tidy();
                }
                ui.label(t("Port", "連接埠"));
                let usual = server.protocol.port();
                let port = egui::DragValue::new(&mut server.port).speed(0.1);
                ui.add(port.custom_formatter(move |port, _| match port as u16 {
                    0 => usual.to_string(),
                    port => port.to_string(),
                }));
                // Follows the protocol as long as it is the usual one.
                if server.port == usual {
                    server.port = 0;
                }
            });
            ui.end_row();
            let hint =
                if server.protocol == Protocol::Sftp { "" } else { t("empty for anonymous", "留空代表匿名") };
            text(ui, t("User", "使用者"), &mut server.user, hint);
        }
        if server.protocol == Protocol::Sftp {
            ui.label(t("Log in with", "登入方式"));
            ui.horizontal(|ui| {
                for login in Login::ALL {
                    ui.selectable_value(&mut server.login, login, login.label());
                }
            });
            ui.end_row();
            if server.login == Login::Key {
                ui.label(t("Key file", "金鑰檔"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut server.key_file).desired_width(300.0));
                    if ui.button(t("Browse…", "瀏覽…")).clicked() {
                        browse(shared.proxy.clone(), server.name.clone());
                    }
                });
                ui.end_row();
            }
        }
        if server.identity() != identity {
            // It was that of another one.
            server.fingerprint.clear();
        }
        let agent = server.protocol == Protocol::Sftp && server.login == Login::Agent;
        if !agent {
            self.password(ui, shared);
        }
        let server = &mut shared.settings.servers[self.index];
        text(ui, t("Folder", "資料夾"), &mut server.folder, if s3 { "" } else { "/var/www/shots" });
        text(ui, t("Subfolder", "子資料夾"), &mut server.subfolder, "%y-%mo");
        text(ui, t("File name", "檔名"), &mut server.file_name, t("empty to keep it", "留空代表沿用原檔名"));
        text(ui, t("Public address", "公開網址"), &mut server.address, "https://img.example/shots");
        if !server.fingerprint.is_empty() {
            ui.label(t("Fingerprint", "指紋"));
            ui.horizontal(|ui| {
                let forget = ui.button(t("Forget", "清除"));
                let shown = RichText::new(&server.fingerprint).monospace().size(12.0);
                ui.add(egui::Label::new(shown).truncate()).on_hover_text(&server.fingerprint);
                if forget.clicked() {
                    server.fingerprint.clear();
                }
            });
            ui.end_row();
        }
    }

    fn password(&mut self, ui: &mut egui::Ui, shared: &Shared) {
        let server = &shared.settings.servers[self.index];
        let id = server.password_id();
        if self.looked != id {
            self.looked.clone_from(&id);
            // Without typing a host or user there is nothing to look for.
            if let Some(id) = id.clone().filter(|_| self.before == id) {
                let (secrets, proxy) = (shared.secrets.clone(), shared.proxy.clone());
                std::thread::spawn(move || {
                    secrets.find(&id, false);
                    // Only to show it.
                    let _ = proxy.send_event(Command::Change(Box::new(|_| {})));
                });
            }
        }
        let state = id.as_ref().and_then(|id| shared.secrets.state(id));
        ui.label(match (server.protocol, server.login) {
            (Protocol::S3, _) => t("Secret access key", "私密存取金鑰"),
            (Protocol::Sftp, Login::Key) => t("Password of the key", "金鑰的密碼"),
            _ => t("Password", "密碼"),
        });
        let hint = match state {
            Some(State::Kept) => t("kept, type to replace it", "已保存，輸入即可更換"),
            Some(State::Fleeting) => t("known until PickPic quits", "已記住，直到結束程式"),
            _ if server.login == Login::Key && server.protocol == Protocol::Sftp => {
                t("empty if it has none", "沒有就留空")
            }
            _ => t("asked for when it is needed", "留空則在需要時詢問"),
        };
        let edit = egui::TextEdit::singleline(&mut self.password).password(true);
        let field = ui.add(edit.desired_width(WIDTH).hint_text(hint)).on_hover_text(about_keeping());
        ui.end_row();
        // What was typed here belongs to whatever the form describes.
        if field.changed() || self.entered != id {
            if let Some(old) = self.entered.take() {
                shared.secrets.withdraw(&old);
            }
            if let Some(id) = id.filter(|_| !self.password.is_empty()) {
                shared.secrets.enter(&id, self.password.clone());
                self.entered = Some(id);
            }
        }
    }

    fn notes(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let mut names = tasks::context(&shared.settings, &Meta::default(), 1920, 1080);
        names.counter += 1;
        let server = &mut shared.settings.servers[self.index];
        match server.protocol {
            Protocol::Ftp => {
                let text = t(
                    "Without encryption the password and the files can be read on the way. Use FTPS or SFTP if the server offers it.",
                    "未加密：密碼與檔案在傳送途中可能被看見。伺服器支援的話，請改用 FTPS 或 SFTP。",
                );
                ui.colored_label(DANGER, text);
            }
            Protocol::S3 => {
                let label = t("Put the name of the bucket into the path", "把儲存貯體名稱放在路徑裡");
                let hint = t("Otherwise it is a part of the host name.", "取消勾選則放在主機名稱裡。");
                ui.checkbox(&mut server.path_style, label).on_hover_text(hint);
                let label =
                    t("Let everybody read what is uploaded (public-read)", "上傳的檔案開放公開讀取（public-read）");
                ui.checkbox(&mut server.public, label);
            }
            _ => {}
        }
        match server.example(&names) {
            Some(link) => ui.weak(format!("{} {link}", t("Links look like", "連結範例："))),
            None if server.protocol == Protocol::S3 => ui.weak(t(
                "Without a public address, links lead to the storage itself. They only work if everybody may read it.",
                "沒有填寫公開網址時，連結會指向儲存服務本身，必須開放公開讀取才打得開。",
            )),
            None => ui.weak(t(
                "The public address is where the folder can be found on the web. Without one, links only work for those with access to the server.",
                "公開網址是這個資料夾在網站上的位置。沒有填寫時，連結只有能登入伺服器的人可以使用。",
            )),
        };
        ui.weak(t(
            "Missing folders are created. A file with the same name is replaced.",
            "缺少的資料夾會自動建立；同名的檔案會被覆蓋。",
        ));
    }

    fn result(&self, ui: &mut egui::Ui) {
        match &self.test {
            None => {}
            Some(Test::Running(_)) => {
                ui.weak(t("Testing…", "測試中…"));
            }
            Some(Test::Ended(Err(reason))) => {
                ui.colored_label(DANGER, reason);
            }
            Some(Test::Ended(Ok(tested))) => {
                if let Some(reason) = &tested.unreachable {
                    let text =
                        t("Uploading works, but the link does not lead to the file:", "可以上傳，但從連結打不開檔案：");
                    ui.colored_label(DANGER, format!("{text} {} — {reason}", tested.link));
                } else {
                    ui.colored_label(ACCENT, t("It works: a test file was uploaded.", "測試成功：已上傳測試檔案。"));
                }
                if let Some(reason) = &tested.left {
                    let text = t("The test file could not be removed:", "無法刪除測試檔案：");
                    ui.colored_label(DANGER, format!("{text} {reason}"));
                }
            }
        }
    }
}

fn browse(proxy: Proxy, name: String) {
    std::thread::spawn(move || {
        let Some(file) = rfd::FileDialog::new().pick_file() else { return };
        let change = move |s: &mut Settings| {
            if let Some(server) = s.servers.iter_mut().find(|s| s.name == name) {
                server.key_file = file.display().to_string();
            }
        };
        let _ = proxy.send_event(Command::Change(Box::new(change)));
    });
}
