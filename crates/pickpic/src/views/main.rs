//! The main window: start captures, browse the history, change settings.

use super::servers::Servers;
use super::tools::Tools;
use super::{card, effects, field, fit, heading, heading_with, options, programs, shrink, transfers, workflows, FULL};
use crate::app::uploads::is_web;
use crate::app::{Command, Shared};
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use crate::tasks::{self, Payload};
use egui::{pos2, vec2, Color32, RichText, Sense, Stroke, StrokeKind};
use pickpic_core::config::{Action, General, Language, Settings, Theme, Trigger};
use pickpic_core::history::Entry;
use pickpic_core::i18n::{t, tr, Key};
use pickpic_core::lookup::Site;
use pickpic_core::output::Format;
use pickpic_core::preset::Preset;
use pickpic_core::timezone::{self, offset_label, Zone};
use pickpic_core::{upload, RgbaImage};
use pickpic_platform::Session;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Capture,
    History,
    Output,
    Effects,
    Hotkeys,
    Workflows,
    Upload,
    Programs,
    Tools,
    General,
}

impl Page {
    const ALL: [Page; 10] = [
        Page::Capture,
        Page::History,
        Page::Output,
        Page::Effects,
        Page::Hotkeys,
        Page::Workflows,
        Page::Upload,
        Page::Programs,
        Page::Tools,
        Page::General,
    ];

    fn label(self) -> &'static str {
        match self {
            Page::Capture => t("Capture", "擷取"),
            Page::History => t("History", "歷史紀錄"),
            Page::Output => t("Saving", "儲存"),
            Page::Effects => t("Image effects", "圖片效果"),
            Page::Hotkeys => t("Hotkeys", "快速鍵"),
            Page::Workflows => t("Workflows", "工作流程"),
            Page::Upload => t("Upload", "上傳"),
            Page::Programs => t("Programs", "外部程式"),
            Page::Tools => t("Tools", "小工具"),
            Page::General => t("General", "一般"),
        }
    }
}

enum Thumbnail {
    Loading,
    Ready(Arc<RgbaImage>),
    /// Deleted, or not an image.
    Missing,
}

pub struct Main {
    pub page: Page,
    saved: Settings,
    /// The image effects that the editors know of.
    effects: Vec<Preset>,
    search: String,
    zone_search: String,
    thumbnails: HashMap<i64, Thumbnail>,
    previews: effects::Previews,
    pub tools: Tools,
    pub servers: Servers,
    autostart: bool,
}

const THUMB: egui::Vec2 = vec2(188.0, 116.0);

impl Main {
    pub fn new(settings: &Settings) -> Self {
        Self {
            page: Page::Capture,
            saved: settings.clone(),
            effects: settings.effects.clone(),
            search: String::new(),
            zone_search: String::new(),
            thumbnails: HashMap::new(),
            previews: effects::Previews::default(),
            tools: Tools::default(),
            servers: Servers::default(),
            autostart: pickpic_platform::autostart(),
        }
    }

    pub fn set_thumbnail(&mut self, entry: i64, image: Option<RgbaImage>) {
        self.thumbnails.insert(entry, image.map_or(Thumbnail::Missing, |i| Thumbnail::Ready(Arc::new(i))));
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            const LOGO: u64 = u64::MAX;
            if !cx.pictures.has(LOGO) {
                cx.pictures.set(LOGO, Arc::new(crate::icon::draw(64)));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            ui.painter().image(egui::TextureId::User(LOGO), rect, FULL, Color32::WHITE);
            ui.label(RichText::new("PickPic").size(18.0).strong());
        });
        ui.add_space(12.0);
        for page in Page::ALL {
            let selected = self.page == page;
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
            if selected || response.hovered() {
                let fill = if selected { ACCENT } else { ui.visuals().widgets.inactive.weak_bg_fill };
                ui.painter().rect_filled(rect, 6.0, fill);
            }
            let color = if selected { ON_ACCENT } else { ui.visuals().text_color() };
            let font = egui::FontId::proportional(14.5);
            ui.painter().text(
                rect.left_center() + vec2(12.0, 0.0),
                egui::Align2::LEFT_CENTER,
                page.label(),
                font,
                color,
            );
            if response.clicked() {
                self.page = page;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(10.0);
            ui.weak(format!("v{} · GPL v3", env!("CARGO_PKG_VERSION")))
                .on_hover_text("Copyright (C) Yu-Hsiung Chiu\nhttps://github.com/yhchiu/PickPic");
            if ui.link(t("Screenshots folder", "截圖資料夾")).clicked() {
                cx.shared.send(Command::OpenFolder);
            }
        });
    }

    fn capture(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        heading(ui, t("Capture", "擷取"));
        let columns = 6;
        let gap = 10.0;
        let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
        egui::Grid::new("actions").spacing(vec2(gap, gap)).show(ui, |ui| {
            for (i, action) in Action::starting().enumerate() {
                let missing = cx.shared.supports(action).err();
                let supported = missing.is_none();
                let key = cx.shared.settings.hotkeys.get(&action).cloned().unwrap_or_default();
                let sense = if supported { Sense::click() } else { Sense::hover() };
                let (rect, response) = ui.allocate_exact_size(vec2(width, 92.0), sense);
                let hovered = supported && response.hovered();
                let visuals =
                    if hovered { &ui.visuals().widgets.hovered } else { &ui.visuals().widgets.noninteractive };
                let (fill, stroke) = (ui.visuals().faint_bg_color, visuals.bg_stroke);
                ui.painter().rect(rect, 8.0, fill, stroke, StrokeKind::Inside);
                let color = if supported { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
                let icon = egui::Rect::from_center_size(rect.center_top() + vec2(0.0, 28.0), vec2(26.0, 22.0));
                draw_action(ui.painter(), icon, action, if supported { ACCENT } else { color });
                let font = egui::FontId::proportional(13.5);
                let at = rect.center_top() + vec2(0.0, 57.0);
                ui.painter().text(at, egui::Align2::CENTER_CENTER, short_label(action), font, color);
                let small = egui::FontId::proportional(11.0);
                let weak = ui.visuals().weak_text_color();
                let at = rect.center_top() + vec2(0.0, 76.0);
                ui.painter().text(at, egui::Align2::CENTER_CENTER, key, small, weak);
                if let Some(reason) = missing {
                    response.on_hover_text(reason);
                } else if response.on_hover_text(action.label()).clicked() {
                    cx.shared.send(Command::Run(Trigger::Action(action)));
                }
                if i % columns == columns - 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(14.0);
        workflows::buttons(ui, cx.shared);
        let settings = &mut cx.shared.settings;
        ui.columns(2, |ui| {
            card(&mut ui[0], t("After a capture", "擷取之後"), |ui| {
                options::after_capture(
                    ui,
                    &mut settings.after_capture,
                    false,
                    &settings.effects,
                    &settings.programs,
                    &settings.upload.destination,
                );
            });
            card(&mut ui[1], t("Options", "選項"), |ui| options::capture(ui, &mut settings.capture));
        });
        ui.add_space(8.0);
        card(ui, t("Recording", "錄影"), |ui| {
            options::record(ui, &mut cx.shared.settings.record);
            if cx.shared.remembers_choice() {
                ui.horizontal(|ui| {
                    ui.label(t("The desktop remembers what you share", "桌面已記住要分享的畫面"));
                    if ui.button(t("Choose again next time", "下次重新選擇")).clicked() {
                        cx.shared.forget_choice();
                    }
                });
            }
        });
    }

    fn history(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        heading(ui, t("History", "歷史紀錄"));
        let hint = t("Search file or window names", "搜尋檔名或視窗標題");
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(hint).desired_width(280.0));
        ui.add_space(6.0);
        let needle = self.search.to_lowercase();
        let matches = |e: &&Entry| {
            let name = e.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_lowercase());
            needle.is_empty() || name.is_some_and(|n| n.contains(&needle)) || e.window.to_lowercase().contains(&needle)
        };
        let entries: Vec<Entry> = cx.shared.history.entries().iter().rev().filter(matches).cloned().collect();
        if entries.is_empty() {
            ui.add_space(60.0);
            ui.vertical_centered(|ui| ui.weak(t("Nothing here yet.", "目前沒有紀錄。")));
            return;
        }
        let gap = 12.0;
        let columns = (((ui.available_width() + gap) / (THUMB.x + gap)) as usize).max(1);
        let height = THUMB.y + 76.0;
        let rows = entries.len().div_ceil(columns);
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        let mut visible = HashSet::new();
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, height, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    for entry in entries.iter().skip(row * columns).take(columns) {
                        visible.insert(entry.time);
                        ui.allocate_ui(vec2(THUMB.x, height), |ui| self.history_card(ui, cx, entry));
                    }
                });
            }
        });
        // Only keep pictures that are on screen.
        for time in self.thumbnails.keys() {
            if !visible.contains(time) {
                cx.pictures.remove(*time as u64);
            }
        }
        self.thumbnails.retain(|time, _| visible.contains(time));
    }

    fn history_card(&mut self, ui: &mut egui::Ui, cx: &mut Cx, entry: &Entry) {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let (rect, response) = ui.allocate_exact_size(THUMB, Sense::click());
            ui.painter().rect_filled(rect, 6.0, ui.visuals().extreme_bg_color);
            let state = self.thumbnails.entry(entry.time).or_insert_with(|| {
                load_thumbnail(cx.shared, entry);
                Thumbnail::Loading
            });
            match state {
                Thumbnail::Ready(image) => {
                    let id = entry.time as u64;
                    if !cx.pictures.has(id) {
                        cx.pictures.set(id, image.clone());
                    }
                    let size = vec2(image.width() as f32, image.height() as f32) / ui.ctx().pixels_per_point();
                    let area = fit(size, rect.shrink(4.0));
                    ui.painter().image(egui::TextureId::User(id), area, FULL, Color32::WHITE);
                }
                Thumbnail::Missing => {
                    let extension = entry.path.as_ref().and_then(|p| p.extension()).map(|e| e.to_string_lossy());
                    let text = match (&entry.path, entry.path.as_ref().is_some_and(|p| p.exists())) {
                        (Some(_), true) => extension.unwrap_or_default().to_uppercase(),
                        (Some(_), false) => t("File was moved or deleted", "檔案已移動或刪除").to_owned(),
                        (None, _) => t("Not saved to a file", "未儲存成檔案").to_owned(),
                    };
                    let font = egui::FontId::proportional(13.0);
                    let color = ui.visuals().weak_text_color();
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font, color);
                }
                Thumbnail::Loading => {}
            }
            let border = if response.hovered() { Stroke::new(1.5, ACCENT) } else { ui.visuals().window_stroke };
            ui.painter().rect_stroke(rect, 6.0, border, StrokeKind::Inside);

            let name = entry.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            let name = name.or_else(|| entry.url.clone()).unwrap_or_else(|| "—".to_owned());
            ui.add(egui::Label::new(RichText::new(&name).small()).truncate()).on_hover_text(&name);
            let time = cx.shared.settings.general.zone().at_millis(entry.time);
            let time = time.map(|time| time.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
            ui.weak(RichText::new(format!("{time} · {}×{}", entry.width, entry.height)).small());
            let path = entry.path.clone().filter(|p| p.exists());
            if response.clicked() {
                if let Some(path) = &path {
                    tasks::open_external(path);
                }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().button_padding = vec2(7.0, 2.0);
                if let Some(path) = &path {
                    let editable = Format::from_path(path).is_some();
                    if editable && ui.small_button(t("Edit", "編輯")).clicked() {
                        cx.shared.send(Command::Open(path.clone()));
                    }
                    if editable && ui.small_button(t("Copy", "複製")).clicked() {
                        cx.shared.send(Command::CopyPicture(path.clone()));
                    }
                }
                ui.menu_button(RichText::new("…").small(), |ui| {
                    if let Some(url) = &entry.url {
                        if ui.button(t("Copy link", "複製連結")).clicked() {
                            cx.shared.clipboard.set_text(url);
                            ui.close();
                        }
                        if is_web(url) && ui.button(t("Open link", "開啟連結")).clicked() {
                            tasks::open_external(url);
                            ui.close();
                        }
                    }
                    if let Some(url) = &entry.deletion_url {
                        let hint = t("Opens the server's deletion page", "開啟伺服器提供的刪除頁面");
                        if ui.button(t("Delete upload…", "刪除已上傳檔案…")).on_hover_text(hint).clicked() {
                            tasks::open_external(url);
                            ui.close();
                        }
                    }
                    if let Some(path) = &path {
                        if ui.button(t("Upload", "上傳")).clicked() {
                            cx.shared.send(Command::Upload(Payload::File(path.clone()), Some(entry.time)));
                            ui.close();
                        }
                        let editable = Format::from_path(path).is_some();
                        if editable && ui.button(t("Read text", "辨識文字")).clicked() {
                            cx.shared.send(Command::ReadFile(path.clone()));
                            ui.close();
                        }
                        if editable && ui.button(t("Combine with others…", "與其他圖片合併…")).clicked() {
                            cx.shared.send(Command::Combine(vec![path.clone()]));
                            ui.close();
                        }
                        if editable && ui.button(t("Split…", "分割…")).clicked() {
                            cx.shared.send(Command::Split(path.clone()));
                            ui.close();
                        }
                        if editable && ui.button(t("Print…", "列印…")).clicked() {
                            cx.shared.send(Command::PrintFile(path.clone()));
                            ui.close();
                        }
                        let hint = t("To paste it into a folder, a mail or a chat", "可貼到資料夾、郵件或聊天軟體");
                        if ui.button(t("Copy file", "複製檔案")).on_hover_text(hint).clicked() {
                            cx.shared.send(Command::CopyFile(path.clone()));
                            ui.close();
                        }
                        if ui.button(t("Copy path", "複製路徑")).clicked() {
                            cx.shared.clipboard.set_text(path.display().to_string());
                            ui.close();
                        }
                        if ui.button(t("Show in folder", "開啟所在資料夾")).clicked() {
                            tasks::open_external(path.parent().unwrap_or(path));
                            ui.close();
                        }
                    }
                    let hint = t("The file itself is kept", "不會刪除檔案本身");
                    if ui.button(t("Remove from history", "從紀錄移除")).on_hover_text(hint).clicked() {
                        if let Err(e) = cx.shared.history.remove(entry.time) {
                            cx.shared.send(Command::Failed(format!("{e:#}")));
                        }
                        ui.close();
                    }
                });
            });
        });
    }

    fn output(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        heading(ui, t("Saving", "儲存"));
        let shared = &mut *cx.shared;
        let zone = shared.settings.general.zone();
        let output = &mut shared.settings.output;
        card(ui, t("Location", "位置"), |ui| {
            let choose = |s: &mut Settings, dir| s.output.directory = Some(dir);
            options::location(ui, output, &shared.paths.pictures, &shared.proxy, choose);
        });
        let next = output.counter + 1;
        card(ui, t("File name", "檔名"), |ui| options::file_name(ui, output, zone, next));
        card(ui, t("Format", "格式"), |ui| {
            options::format(ui, output);
            options::thumbnail(ui, output);
        });
        card(ui, t("Compression", "壓縮"), |ui| options::compression(ui, &mut output.compression));
    }

    fn hotkeys(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        heading(ui, t("Hotkeys", "快速鍵"));
        let shared = &mut *cx.shared;
        if shared.session == Session::Wayland {
            let text = t(
                "Wayland does not let programs register hotkeys. Bind the commands below in your desktop's keyboard settings instead.",
                "Wayland 不允許程式自行註冊快速鍵。請在桌面環境的鍵盤設定中，將按鍵綁定到下列指令。",
            );
            ui.label(text);
            let line = |ui: &mut egui::Ui, label: &str, command: String| {
                ui.horizontal(|ui| {
                    ui.add_sized([180.0, 20.0], egui::Label::new(label));
                    ui.monospace(command);
                });
            };
            for action in Action::ALL.into_iter().filter(|action| shared.supports(*action).is_ok()) {
                line(ui, action.label(), format!("pickpic {}", action.id()));
            }
            for workflow in &shared.settings.workflows {
                line(ui, &workflow.name, workflows::command(&workflow.name));
            }
            return;
        }
        card(ui, t("Work everywhere, also while PickPic is in the tray", "在任何程式中都有效"), |ui| {
            egui::Grid::new("hotkeys").num_columns(3).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
                for action in Action::ALL {
                    ui.label(action.label());
                    let text = shared.settings.hotkeys.entry(action).or_default();
                    let field = egui::TextEdit::singleline(text).hint_text(t("none", "無"));
                    if ui.add_sized([200.0, 26.0], field).lost_focus() {
                        shared.proxy.send_event(Command::ApplyHotkeys).ok();
                    }
                    if let Some(error) = shared.hotkey_errors.get(&Trigger::Action(action)) {
                        ui.colored_label(DANGER, error);
                    }
                    ui.end_row();
                }
            });
        });
        ui.weak(t(
            "Examples: PrintScreen, Ctrl+Shift+4, Alt+F9, Super+S",
            "範例：PrintScreen、Ctrl+Shift+4、Alt+F9、Super+S",
        ));
    }

    fn upload(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let shared = &mut *cx.shared;
        heading_with(ui, t("Upload", "上傳"), |ui| {
            let hint = t("Shows what is on the clipboard first", "會先顯示剪貼簿的內容");
            let button = ui.button(t("Upload text or the clipboard…", "上傳文字或剪貼簿…"));
            if button.on_hover_text(hint).clicked() {
                shared.send(Command::RunAsIs(Trigger::Action(Action::UploadClipboard)));
            }
        });
        card(ui, t("Destination", "目的地"), |ui| {
            let chosen = &mut shared.settings.upload.destination;
            ui.radio_value(chosen, String::new(), t("None", "不上傳"));
            ui.radio_value(chosen, "Imgur".into(), "Imgur");
            if chosen == "Imgur" {
                ui.indent("imgur", |ui| {
                    field(ui, "Client ID", &mut shared.settings.upload.imgur_client_id);
                    ui.weak(t(
                        "Create one for your own use at api.imgur.com/oauth2/addclient.",
                        "請到 api.imgur.com/oauth2/addclient 申請自己的 Client ID。",
                    ));
                });
            }
            self.servers.rows(ui, shared);
            let mut removed = None;
            for (path, uploader) in &shared.uploaders {
                ui.horizontal(|ui| {
                    let chosen = &mut shared.settings.upload.destination;
                    ui.radio_value(chosen, uploader.name.clone(), &uploader.name);
                    ui.weak(&uploader.request_url);
                    if ui.small_button(t("Remove", "移除")).clicked() {
                        removed = Some((path.clone(), uploader.name.clone()));
                    }
                });
            }
            if let Some((path, name)) = removed {
                if let Err(e) = std::fs::remove_file(&path) {
                    log::error!("cannot remove {}: {e}", path.display());
                }
                if shared.settings.upload.destination == name {
                    shared.settings.upload.destination.clear();
                }
                shared.uploaders = upload::list(&shared.paths.uploaders_dir());
            }
        });
        self.servers.form(ui, shared);
        ui.horizontal(|ui| {
            self.servers.add_button(ui, shared);
            if ui.button(t("Import ShareX uploader (.sxcu)…", "匯入 ShareX 上傳設定 (.sxcu)…")).clicked() {
                let proxy = shared.proxy.clone();
                std::thread::spawn(move || {
                    let dialog = rfd::FileDialog::new().add_filter("ShareX custom uploader", &["sxcu"]);
                    if let Some(file) = dialog.pick_file() {
                        let _ = proxy.send_event(Command::ImportUploader(file));
                    }
                });
            }
        });
        ui.checkbox(&mut shared.settings.upload.open_url, t("Open the link after uploading", "上傳後開啟連結"));
        ui.weak(t(
            "Uploaded images may be visible to anyone who has the link.",
            "上傳後，任何取得連結的人都可能看到圖片。",
        ));
    }

    /// Used in file names and the history.
    fn time_zone(&mut self, ui: &mut egui::Ui, general: &mut General) {
        let label = |zone: Zone| offset_label(&zone.now());
        let mut custom = !general.timezone.is_empty();
        ui.horizontal(|ui| {
            let system = format!("{} ({})", t("Follow the system", "跟隨系統"), label(Zone::System));
            if ui.radio_value(&mut custom, false, system).clicked() {
                general.timezone.clear();
            }
            if ui.radio_value(&mut custom, true, t("Choose:", "自訂：")).clicked() && general.timezone.is_empty() {
                general.timezone = "UTC".to_owned();
            }
            let button = ui.add_enabled(custom, egui::Button::new(format!("{} …", general.timezone)));
            let popup = egui::Popup::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            popup.show(|ui| {
                ui.set_width(300.0);
                let hint = t("City, or an offset such as UTC+8", "城市英文名稱，或 UTC+8 這類時差");
                let field =
                    ui.add(egui::TextEdit::singleline(&mut self.zone_search).margin(vec2(8.0, 5.0)).hint_text(hint));
                if !field.has_focus() {
                    field.request_focus();
                }
                let mut found = timezone::search(&self.zone_search);
                if let Some(Zone::Fixed(_)) = Zone::parse(&self.zone_search) {
                    found.insert(0, self.zone_search.trim());
                }
                let mut chosen = None;
                let height = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical().max_height(240.0).auto_shrink(false).show_rows(
                    ui,
                    height,
                    found.len(),
                    |ui, rows| {
                        for name in &found[rows] {
                            let text = format!("{name}  {}", label(Zone::of(name)));
                            if ui.selectable_label(general.timezone == *name, text).clicked() {
                                chosen = Some((*name).to_owned());
                            }
                        }
                    },
                );
                if let Some(name) = chosen {
                    general.timezone = name;
                    self.zone_search.clear();
                    ui.close();
                }
            });
        });
        if Zone::parse(&general.timezone).is_none() {
            ui.colored_label(DANGER, t("Unknown time zone; the system's is used", "無法辨識的時區，改用系統時區"));
        }
        let now = general.zone().now();
        let text = t("Used for file names, folders and the history. Now:", "用於檔名、資料夾與歷史紀錄。現在：");
        ui.weak(format!("{text} {} {}", now.format("%Y-%m-%d %H:%M"), offset_label(&now)));
    }

    fn general(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        heading(ui, t("General", "一般"));
        let shared = &mut *cx.shared;
        card(ui, t("Appearance", "外觀"), |ui| {
            let general = &mut shared.settings.general;
            ui.horizontal(|ui| {
                ui.label(tr(Key::GeneralLanguage));
                egui::ComboBox::from_id_salt("language").selected_text(general.language.label()).show_ui(ui, |ui| {
                    for language in Language::ALL {
                        ui.selectable_value(&mut general.language, language, language.label());
                    }
                });
            });
            if general.language != Language::Auto && !pickpic_core::text::can_display(general.language.resolve("")) {
                ui.weak(tr(Key::GeneralLanguageFontMissing));
            }
            ui.horizontal(|ui| {
                ui.label(t("Theme", "主題"));
                ui.selectable_value(&mut general.theme, Theme::Dark, t("Dark", "深色"));
                ui.selectable_value(&mut general.theme, Theme::Light, t("Light", "淺色"));
            });
        });
        card(ui, t("Time zone", "時區"), |ui| self.time_zone(ui, &mut shared.settings.general));
        card(ui, t("Startup", "啟動"), |ui| {
            if ui.checkbox(&mut self.autostart, t("Start with the computer", "開機時自動啟動")).changed() {
                if let Err(e) = pickpic_platform::set_autostart(self.autostart) {
                    shared.send(Command::Failed(format!("{e:#}")));
                }
                self.autostart = pickpic_platform::autostart();
            }
            let general = &mut shared.settings.general;
            ui.checkbox(&mut general.start_hidden, t("Start without this window", "啟動時不顯示主視窗"));
            let enabled = shared.tray;
            let label = t("Keep running in the tray when closed", "關閉視窗後繼續在系統匣執行");
            ui.add_enabled(enabled, egui::Checkbox::new(&mut general.close_to_tray, label));
            if !enabled {
                ui.weak(t(
                    "This desktop has no system tray, so closing the window quits.",
                    "此桌面環境沒有系統匣，關閉視窗即結束程式。",
                ));
            }
        });
        card(ui, t("Reading text", "辨識文字"), |ui| {
            let label = t("Show the text in a window, to check and change it", "顯示結果視窗，可檢查並修改");
            ui.checkbox(&mut shared.settings.general.show_text, label);
            ui.add_space(4.0);
            sites(ui, &mut shared.settings.sites);
        });
        card(ui, t("About", "關於"), |ui| {
            ui.label(format!("PickPic v{}", env!("CARGO_PKG_VERSION")));
            ui.label("Copyright (C) Yu-Hsiung Chiu");
            ui.weak(t(
                "GNU General Public License version 3 (GPL-3.0-only)",
                "GNU 通用公共授權條款第 3 版（GPL-3.0-only）",
            ));
            if ui.link("https://github.com/yhchiu/PickPic").clicked() {
                tasks::open_external("https://github.com/yhchiu/PickPic");
            }
        });
        if ui.button(t("Quit PickPic", "結束 PickPic")).clicked() {
            shared.send(Command::Quit);
        }
    }
}

/// Where the window with the text can send it.
fn sites(ui: &mut egui::Ui, sites: &mut Vec<Site>) {
    ui.label(t("Buttons that open a site with the text:", "把文字送到網站的按鈕："));
    let mut removed = None;
    for (index, site) in sites.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                let mut name = if site.name.is_empty() { String::new() } else { site.label().to_owned() };
                let field = egui::TextEdit::singleline(&mut name).desired_width(110.0);
                if ui.add(field.hint_text(site.host())).changed() {
                    site.name = name;
                }
                let color = (!site.is_usable()).then_some(DANGER);
                let address = egui::TextEdit::singleline(&mut site.url).desired_width(400.0);
                ui.add(address.text_color_opt(color).hint_text("https://www.example.com/?q={text}"));
                if ui.button(t("Remove", "移除")).clicked() {
                    removed = Some(index);
                }
            });
        });
    }
    if let Some(index) = removed {
        sites.remove(index);
    }
    ui.horizontal(|ui| {
        if ui.button(t("Add a site", "新增網站")).clicked() {
            sites.push(Site { name: t("Site", "網站").to_owned(), url: String::new() });
        }
        if *sites != Site::usual() && ui.button(t("Back to the usual ones", "還原預設")).clicked() {
            *sites = Site::usual();
        }
    });
    ui.weak(t(
        "{text} is replaced by the text and {language} by the language of this program. Nothing is sent before you click such a button.",
        "{text} 會換成文字，{language} 會換成本程式的語言。按下按鈕之前不會送出任何內容。",
    ));
}

impl View for Main {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let side = egui::Frame::NONE.fill(ui.visuals().faint_bg_color).inner_margin(egui::Margin::symmetric(12, 0));
        egui::Panel::left("pages").exact_size(168.0).resizable(false).frame(side).show(ui, |ui| self.sidebar(ui, cx));
        transfers::strip(ui, cx.shared);
        effects::strip(ui, cx.shared);
        let page = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(20));
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            // The history scrolls by itself.
            if self.page == Page::History {
                return self.history(ui, cx);
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.page {
                Page::Capture => self.capture(ui, cx),
                Page::Output => self.output(ui, cx),
                Page::Effects => effects::page(ui, cx, &mut self.previews),
                Page::Hotkeys => self.hotkeys(ui, cx),
                Page::Upload => self.upload(ui, cx),
                Page::Workflows => workflows::page(ui, cx.shared),
                Page::Programs => programs::page(ui, cx.shared),
                Page::Tools => self.tools.ui(ui, cx),
                Page::General => self.general(ui, cx),
                Page::History => {}
            });
        });
        if self.page != Page::Upload {
            std::mem::take(&mut self.servers).leave(cx.shared);
        }
        if cx.shared.settings.effects != self.effects {
            self.effects.clone_from(&cx.shared.settings.effects);
            cx.shared.send(Command::EffectsChanged);
        }
        // Wait for the end of a drag instead of writing the file at every step.
        if cx.shared.settings != self.saved && !ui.input(|i| i.pointer.any_down()) {
            cx.shared.send(Command::SettingsChanged(Box::new(self.saved.clone())));
            self.saved = cx.shared.settings.clone();
        }
    }
}

fn load_thumbnail(shared: &Shared, entry: &Entry) {
    let (proxy, time, path): (_, _, Option<PathBuf>) = (shared.proxy.clone(), entry.time, entry.path.clone());
    std::thread::spawn(move || {
        let load = || {
            let image = pickpic_core::output::decode(&std::fs::read(path?).ok()?).ok()?;
            Some(shrink(image, 2.0 * THUMB))
        };
        let _ = proxy.send_event(Command::Thumbnail(time, load()));
    });
}

/// Fits on a tile.
fn short_label(action: Action) -> &'static str {
    match action {
        Action::Monitor => t("Monitor", "目前螢幕"),
        Action::Window => t("Window", "作用中視窗"),
        Action::Scrolling => t("Scrolling", "捲動擷取"),
        Action::Record => t("Record", "螢幕錄影"),
        Action::ScanQr => t("QR code", "掃描 QR Code"),
        Action::ReadText => t("Read text", "辨識文字"),
        Action::PinRegion => t("Pin region", "釘選區域"),
        other => other.label(),
    }
}

fn draw_action(painter: &egui::Painter, r: egui::Rect, action: Action, color: Color32) {
    let line = Stroke::new(1.8, color);
    let at = |x: f32, y: f32| pos2(egui::lerp(r.left()..=r.right(), x), egui::lerp(r.top()..=r.bottom(), y));
    let path = |points: &[(f32, f32)]| {
        painter.line(points.iter().map(|p| at(p.0, p.1)).collect::<Vec<_>>(), line);
    };
    let frame = |area: egui::Rect| {
        painter.rect_stroke(area, 2.0, line, StrokeKind::Middle);
    };
    let corners = || {
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let toward = |v: f32, d: f32| if v == 0.0 { d } else { 1.0 - d };
            path(&[(toward(x, 0.28), y), (x, y), (x, toward(y, 0.32))]);
        }
    };
    let screen = egui::Rect::from_min_max(at(0.0, 0.0), at(1.0, 0.78));
    match action {
        Action::Region => corners(),
        Action::Fullscreen => {
            frame(screen);
            painter.rect_filled(screen.shrink(4.0), 1.0, color);
            path(&[(0.3, 1.0), (0.7, 1.0)]);
        }
        Action::Monitor => {
            frame(screen);
            path(&[(0.5, 0.78), (0.5, 1.0)]);
            path(&[(0.3, 1.0), (0.7, 1.0)]);
        }
        Action::Window => {
            frame(r);
            path(&[(0.0, 0.27), (1.0, 0.27)]);
        }
        Action::LastRegion => {
            corners();
            path(&[(0.5, 0.28), (0.5, 0.55), (0.68, 0.68)]);
        }
        Action::Scrolling => {
            frame(egui::Rect::from_min_max(at(0.18, 0.0), at(0.82, 1.0)));
            path(&[(0.5, 0.22), (0.5, 0.78)]);
            path(&[(0.36, 0.6), (0.5, 0.78), (0.64, 0.6)]);
        }
        Action::Record => {
            painter.circle_stroke(r.center(), r.height() * 0.5, line);
            painter.circle_filled(r.center(), r.height() * 0.26, color);
        }
        Action::ColorPicker => {
            path(&[(0.12, 1.0), (0.12, 0.82), (0.58, 0.28), (0.74, 0.46), (0.28, 1.0), (0.12, 1.0)]);
            path(&[(0.5, 0.18), (0.84, 0.56)]);
            painter.circle_filled(at(0.8, 0.18), 4.0, color);
        }
        Action::ScanQr => {
            for (x, y) in [(0.12, 0.0), (0.6, 0.0), (0.12, 0.6)] {
                frame(egui::Rect::from_min_size(at(x, y), vec2(r.height() * 0.38, r.height() * 0.38)));
            }
            painter.rect_filled(egui::Rect::from_min_size(at(0.62, 0.62), vec2(4.0, 4.0)), 0.0, color);
            painter.rect_filled(egui::Rect::from_min_size(at(0.8, 0.8), vec2(4.0, 4.0)), 0.0, color);
        }
        Action::ReadText => {
            corners();
            path(&[(0.3, 0.27), (0.7, 0.27)]);
            path(&[(0.5, 0.27), (0.5, 0.78)]);
        }
        Action::PinRegion => {
            painter.circle_stroke(at(0.5, 0.3), r.height() * 0.28, line);
            path(&[(0.5, 0.58), (0.5, 1.0)]);
        }
        Action::Ruler => {
            // Lies across the tile, with its marks on the upper edge.
            let along = |t: f32, across: f32| at(0.86 * t + 0.14 * across, 0.78 - 0.78 * t + 0.22 * across);
            let corners = [along(0.0, 0.0), along(1.0, 0.0), along(1.0, 1.0), along(0.0, 1.0)];
            painter.add(egui::Shape::closed_line(corners.to_vec(), line));
            for (i, t) in [0.2, 0.4, 0.6, 0.8].into_iter().enumerate() {
                let depth = if i % 2 == 0 { 0.4 } else { 0.6 };
                painter.line_segment([along(t, 0.0), along(t, depth)], line);
            }
        }
        // Have no tile.
        Action::Pause | Action::AutoCapture | Action::UploadClipboard => {}
    }
}
