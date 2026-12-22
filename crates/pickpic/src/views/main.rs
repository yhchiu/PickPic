//! The main window: start captures, browse the history, change settings.

use super::{fit, FULL};
use crate::app::{Command, Shared};
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use crate::tasks::{self, Payload};
use egui::{pos2, vec2, Color32, RichText, Sense, Stroke, StrokeKind};
use pickpic_core::config::{Action, General, Language, RecordFormat, Settings, Theme};
use pickpic_core::history::Entry;
use pickpic_core::i18n::t;
use pickpic_core::output::{Chroma, Format};
use pickpic_core::timezone::{self, offset_label, Zone};
use pickpic_core::{naming, upload, RgbaImage};
use pickpic_platform::Session;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Capture,
    History,
    Output,
    Hotkeys,
    Upload,
    General,
}

impl Page {
    const ALL: [Page; 6] = [Page::Capture, Page::History, Page::Output, Page::Hotkeys, Page::Upload, Page::General];

    fn label(self) -> &'static str {
        match self {
            Page::Capture => t("Capture", "擷取"),
            Page::History => t("History", "歷史紀錄"),
            Page::Output => t("Saving", "儲存"),
            Page::Hotkeys => t("Hotkeys", "快速鍵"),
            Page::Upload => t("Upload", "上傳"),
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
    search: String,
    zone_search: String,
    thumbnails: HashMap<i64, Thumbnail>,
    autostart: bool,
}

const THUMB: egui::Vec2 = vec2(188.0, 116.0);

impl Main {
    pub fn new(settings: &Settings) -> Self {
        Self {
            page: Page::Capture,
            saved: settings.clone(),
            search: String::new(),
            zone_search: String::new(),
            thumbnails: HashMap::new(),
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
            ui.weak(format!("v{} · GPL v3", env!("CARGO_PKG_VERSION")));
            if ui.link(t("Screenshots folder", "截圖資料夾")).clicked() {
                cx.shared.send(Command::OpenFolder);
            }
        });
    }

    fn capture(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        heading(ui, t("Capture", "擷取"));
        let wayland = cx.shared.session == Session::Wayland;
        let columns = 5;
        let gap = 10.0;
        let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
        egui::Grid::new("actions").spacing(vec2(gap, gap)).show(ui, |ui| {
            for (i, action) in Action::ALL.into_iter().enumerate() {
                let supported = !wayland || !matches!(action, Action::Scrolling | Action::Record | Action::Window);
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
                if !supported {
                    response.on_hover_text(t("Not available under Wayland", "Wayland 下無法使用"));
                } else if response.on_hover_text(action.label()).clicked() {
                    cx.shared.send(Command::Run(action));
                }
                if i % columns == columns - 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(14.0);
        let settings = &mut cx.shared.settings;
        ui.columns(2, |ui| {
            card(&mut ui[0], t("After a capture", "擷取之後"), |ui| {
                let a = &mut settings.after_capture;
                ui.checkbox(&mut a.save_file, t("Save to a file", "儲存成檔案"));
                ui.checkbox(&mut a.copy_image, t("Copy the image", "複製圖片到剪貼簿"));
                ui.checkbox(&mut a.copy_path, t("Copy the file path", "複製檔案路徑"));
                ui.checkbox(&mut a.open_editor, t("Open the editor first", "先開啟編輯器"));
                ui.checkbox(&mut a.pin, t("Pin to the screen", "釘選在螢幕上"));
                ui.checkbox(&mut a.upload, t("Upload and copy the link", "上傳並複製連結"));
                if a.upload && settings.upload.destination.is_empty() {
                    ui.colored_label(
                        DANGER,
                        t("Choose a destination on the Upload page", "請先到「上傳」頁選擇目的地"),
                    );
                }
                ui.checkbox(&mut settings.after_capture.notify, t("Show a notification", "顯示通知"));
            });
            card(&mut ui[1], t("Options", "選項"), |ui| {
                let c = &mut settings.capture;
                ui.checkbox(&mut c.include_cursor, t("Include the mouse pointer", "包含滑鼠游標"));
                ui.checkbox(&mut c.quick_select, t("Finish when the mouse is released", "放開滑鼠即完成選取"));
                ui.checkbox(&mut c.detect_windows, t("Detect windows", "自動偵測視窗"));
                ui.checkbox(&mut c.show_magnifier, t("Show the magnifier", "顯示放大鏡"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut c.delay_seconds).range(0..=60));
                    ui.label(t("seconds of delay", "秒延遲"));
                });
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut c.scroll_delay_ms).range(50..=5000).speed(10));
                    ui.label(t("ms between scroll steps", "毫秒捲動間隔"));
                });
                let top = t("Scrolling starts at the top of the page", "捲動擷取從頁面頂端開始");
                ui.checkbox(&mut c.scroll_from_top, top);
            });
        });
        ui.add_space(8.0);
        card(ui, t("Recording", "錄影"), |ui| {
            let r = &mut settings.record;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut r.format, RecordFormat::Gif, "GIF");
                ui.selectable_value(&mut r.format, RecordFormat::Mp4, "MP4");
                ui.add_space(12.0);
                ui.add(egui::DragValue::new(&mut r.fps).range(1..=60));
                ui.label(t("frames per second", "張／秒"));
                ui.add_space(12.0);
                ui.checkbox(&mut r.include_cursor, t("Mouse pointer", "滑鼠游標"));
            });
            if r.format == RecordFormat::Mp4 {
                ui.horizontal(|ui| {
                    ui.label(t("ffmpeg program", "ffmpeg 程式"));
                    let hint = t("found automatically", "自動尋找");
                    ui.add(egui::TextEdit::singleline(&mut r.ffmpeg_path).hint_text(hint).desired_width(360.0));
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
                        cx.shared.send(Command::CopyFile(path.clone()));
                    }
                }
                ui.menu_button(RichText::new("…").small(), |ui| {
                    if let Some(url) = &entry.url {
                        if ui.button(t("Copy link", "複製連結")).clicked() {
                            cx.shared.clipboard.set_text(url);
                            ui.close();
                        }
                        if ui.button(t("Open link", "開啟連結")).clicked() {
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
        card(ui, t("Location", "位置"), |ui| {
            let default = shared.paths.pictures.clone();
            let output = &mut shared.settings.output;
            let shown = output.directory.as_ref().unwrap_or(&default).display().to_string();
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(shown).monospace()).truncate());
            });
            ui.horizontal(|ui| {
                if ui.button(t("Change…", "變更…")).clicked() {
                    let proxy = shared.proxy.clone();
                    std::thread::spawn(move || {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            let _ = proxy.send_event(Command::SetDirectory(dir));
                        }
                    });
                }
                if output.directory.is_some() && ui.button(t("Use default", "使用預設值")).clicked() {
                    output.directory = None;
                }
            });
            field(ui, t("Subfolder", "子資料夾"), &mut output.subfolder);
        });
        card(ui, t("File name", "檔名"), |ui| {
            let zone = shared.settings.general.zone();
            let output = &mut shared.settings.output;
            field(ui, t("Pattern", "樣式"), &mut output.file_name);
            let ctx = naming::Context {
                window_title: t("Window title", "視窗標題").into(),
                process: "app".into(),
                counter: output.counter + 1,
                // Fixed time of day, so the preview does not flicker.
                ..naming::Context::now(1920, 1080, zone)
            };
            let steady = output.file_name.replace("%ra", "%rx");
            let preview = if steady.contains("%r") || steady.contains("%guid") || steady.contains("%ms") {
                ui.data_mut(|d| {
                    let cached = d.get_temp_mut_or_default::<(String, String)>(egui::Id::unique("preview"));
                    if cached.0 != output.file_name {
                        *cached = (output.file_name.clone(), naming::file_stem(&output.file_name, &ctx));
                    }
                    cached.1.clone()
                })
            } else {
                naming::file_stem(&output.file_name, &ctx)
            };
            ui.weak(format!("{preview}.{}", output.format.extension()));
            ui.collapsing(t("Available placeholders", "可用的變數"), |ui| {
                egui::Grid::new("tokens").num_columns(4).spacing(vec2(18.0, 4.0)).show(ui, |ui| {
                    for pair in naming::TOKENS.chunks(2) {
                        for (token, english, chinese) in pair {
                            if ui.link(RichText::new(*token).monospace()).clicked() {
                                output.file_name.push_str(token);
                            }
                            ui.label(t(english, chinese));
                        }
                        ui.end_row();
                    }
                });
            });
        });
        card(ui, t("Format", "格式"), |ui| {
            let output = &mut shared.settings.output;
            ui.horizontal(|ui| {
                for format in Format::ALL {
                    ui.selectable_value(&mut output.format, format, format.label());
                }
            });
        });
        card(ui, t("Compression", "壓縮"), |ui| {
            let c = &mut shared.settings.output.compression;
            egui::Grid::new("compression").num_columns(2).spacing(vec2(18.0, 8.0)).show(ui, |ui| {
                ui.strong("JPEG");
                ui.horizontal(|ui| {
                    ui.label(t("Quality", "品質"));
                    ui.add(egui::Slider::new(&mut c.jpeg_quality, 1..=100));
                    let hint = t("Also smaller in most cases", "多數情況下檔案也較小");
                    ui.checkbox(&mut c.jpeg_progressive, t("Progressive", "漸進式")).on_hover_text(hint);
                });
                ui.end_row();
                ui.label("");
                ui.horizontal(|ui| {
                    ui.label(t("Color detail", "色彩細節"));
                    for (chroma, name) in [
                        (Chroma::Full, t("Full 4:4:4", "完整 4:4:4")),
                        (Chroma::Half, t("Half 4:2:2", "一半 4:2:2")),
                        (Chroma::Quarter, t("Quarter 4:2:0", "四分之一 4:2:0")),
                    ] {
                        ui.selectable_value(&mut c.jpeg_chroma, chroma, name);
                    }
                });
                ui.end_row();
                ui.strong("WebP");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut c.webp_lossless, true, t("Lossless", "無損"));
                    ui.selectable_value(&mut c.webp_lossless, false, t("Lossy", "有損"));
                    ui.add_enabled_ui(!c.webp_lossless, |ui| {
                        ui.label(t("Quality", "品質"));
                        ui.add(egui::Slider::new(&mut c.webp_quality, 1..=100));
                    });
                });
                ui.end_row();
            });
            ui.weak(t(
                "Also applies to “Save as” and uploads. PNG and BMP are always lossless.",
                "「另存新檔」與上傳也會套用。PNG 與 BMP 一律無損。",
            ));
        });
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
            for action in Action::ALL {
                ui.horizontal(|ui| {
                    ui.add_sized([180.0, 20.0], egui::Label::new(action.label()));
                    ui.monospace(format!("pickpic {}", action.id()));
                });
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
                    if let Some(error) = shared.hotkey_errors.get(&action) {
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
        heading(ui, t("Upload", "上傳"));
        let shared = &mut *cx.shared;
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
        ui.horizontal(|ui| {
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
                ui.label(t("Language", "語言"));
                ui.selectable_value(&mut general.language, Language::Auto, t("Automatic", "自動"));
                ui.selectable_value(&mut general.language, Language::TraditionalChinese, "繁體中文");
                ui.selectable_value(&mut general.language, Language::English, "English");
            });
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
        if ui.button(t("Quit PickPic", "結束 PickPic")).clicked() {
            shared.send(Command::Quit);
        }
    }
}

impl View for Main {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let side = egui::Frame::NONE.fill(ui.visuals().faint_bg_color).inner_margin(egui::Margin::symmetric(12, 0));
        egui::Panel::left("pages").exact_size(168.0).resizable(false).frame(side).show(ui, |ui| self.sidebar(ui, cx));
        let page = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(20));
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            // The history scrolls by itself.
            if self.page == Page::History {
                return self.history(ui, cx);
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.page {
                Page::Capture => self.capture(ui, cx),
                Page::Output => self.output(ui, cx),
                Page::Hotkeys => self.hotkeys(ui, cx),
                Page::Upload => self.upload(ui, cx),
                Page::General => self.general(ui, cx),
                Page::History => {}
            });
        });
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
            let (w, h) = image.dimensions();
            let scale = (2.0 * THUMB.x / w as f32).min(2.0 * THUMB.y / h as f32);
            if scale >= 1.0 {
                return Some(image);
            }
            let size = |v: u32| ((v as f32 * scale) as u32).max(1);
            Some(image::imageops::thumbnail(&image, size(w), size(h)))
        };
        let _ = proxy.send_event(Command::Thumbnail(time, load()));
    });
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(21.0).strong());
    ui.add_space(6.0);
}

fn card(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui)) {
    let frame = egui::Frame::NONE
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(8)
        .inner_margin(egui::Margin::same(14));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).strong());
        ui.add_space(2.0);
        contents(ui);
    });
}

fn field(ui: &mut egui::Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::TextEdit::singleline(text).desired_width(340.0));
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
        Action::PinRegion => {
            painter.circle_stroke(at(0.5, 0.3), r.height() * 0.28, line);
            path(&[(0.5, 0.58), (0.5, 1.0)]);
        }
    }
}
