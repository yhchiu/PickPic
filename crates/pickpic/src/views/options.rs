//! Groups of settings, shared by the general settings and the workflows.

use super::field;
use crate::app::{Command, Proxy};
use crate::gui::DANGER;
use egui::{vec2, RichText};
use pickpic_core::config::{AfterCapture, Capture, Output, Record, RecordFormat, Settings, VideoCodec};
use pickpic_core::i18n::t;
use pickpic_core::naming;
use pickpic_core::output::{Chroma, Compression, Format};
use pickpic_core::preset::Preset;
use pickpic_core::program::Program;
use pickpic_core::timezone::Zone;
use std::path::{Path, PathBuf};

/// Recordings are always saved, and have no image to copy, edit or pin.
pub fn after_capture(
    ui: &mut egui::Ui,
    a: &mut AfterCapture,
    recording: bool,
    presets: &[Preset],
    programs: &[Program],
    destination: &str,
) {
    if !recording {
        if !presets.is_empty() || !a.effects.is_empty() {
            ui.horizontal(|ui| {
                ui.label(t("Image effects", "圖片效果"));
                effects(ui, &mut a.effects, false, presets, |_| {});
            });
        }
        ui.checkbox(&mut a.save_file, t("Save to a file", "儲存成檔案"));
        ui.checkbox(&mut a.copy_image, t("Copy the image", "複製圖片到剪貼簿"));
    }
    let hint = t("To paste it into a folder, a mail or a chat", "可貼到資料夾、郵件或聊天軟體");
    if ui.checkbox(&mut a.copy_file, t("Copy the file", "複製檔案")).on_hover_text(hint).changed() && a.copy_file {
        a.save_file = true;
    }
    if a.copy_file && !a.save_file && !recording {
        ui.colored_label(DANGER, t("Only a saved file can be copied", "需要先儲存成檔案才能複製"));
    }
    ui.checkbox(&mut a.copy_path, t("Copy the file path", "複製檔案路徑"));
    let copies = [a.copy_image && !recording, a.copy_file, a.copy_path];
    if copies.iter().filter(|on| **on).count() > 1 && (a.save_file || recording) {
        let last = if a.copy_path { t("the path", "檔案路徑") } else { t("the file", "檔案") };
        ui.weak(format!("{}{last}", t("The clipboard keeps only one: ", "剪貼簿只會留下一項：")));
    }
    if !recording {
        ui.checkbox(&mut a.open_editor, t("Open the editor first", "先開啟編輯器"));
        ui.checkbox(&mut a.pin, t("Pin to the screen", "釘選在螢幕上"));
        ui.checkbox(&mut a.print, t("Print", "列印"));
        ui.checkbox(&mut a.read_text, t("Read the text in it (OCR)", "辨識圖中的文字"));
    }
    for program in programs {
        let mut on = a.programs.contains(&program.name);
        if ui.checkbox(&mut on, format!("{} {}", t("Run", "執行"), program.name)).changed() {
            if on {
                a.programs.push(program.name.clone());
                // They work on the file.
                a.save_file = true;
            } else {
                a.programs.retain(|name| *name != program.name);
            }
        }
    }
    if !a.programs.is_empty() && !a.save_file && !recording {
        ui.colored_label(DANGER, t("External programs need the file to be saved", "外部程式需要先儲存成檔案"));
    }
    ui.checkbox(&mut a.upload, t("Upload and copy the link", "上傳並複製連結"));
    ui.add_enabled_ui(a.upload, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            let hint = t(
                "Shows the picture and where it goes to. The destination can be changed, and the upload left out.",
                "先顯示圖片與目的地，可以改選目的地，或略過上傳",
            );
            ui.checkbox(&mut a.ask_upload, t("Ask before uploading", "上傳前先詢問")).on_hover_text(hint);
        });
    });
    if a.upload && !a.ask_upload && destination.is_empty() {
        ui.colored_label(DANGER, t("No upload destination is chosen", "尚未選擇上傳目的地"));
    }
    ui.checkbox(&mut a.notify, t("Show a notification", "顯示通知"));
}

/// A choice of image effects by their name, with `more` below them. `adjusted` if they
/// are not quite those of that name.
pub fn effects(
    ui: &mut egui::Ui,
    chosen: &mut String,
    adjusted: bool,
    presets: &[Preset],
    more: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let none = t("None", "無");
    let missing = !chosen.is_empty() && !presets.iter().any(|preset| preset.name == *chosen);
    let shown = match (chosen.is_empty(), adjusted) {
        (true, false) => none.to_owned(),
        (true, true) => t("Only here", "只在這裡").to_owned(),
        (false, false) => chosen.clone(),
        (false, true) => format!("{chosen} *"),
    };
    let missing = missing && !adjusted;
    let shown = RichText::new(shown);
    let shown = if missing { shown.color(DANGER) } else { shown };
    let list = egui::ComboBox::from_id_salt("effects").width(110.0).selected_text(shown).show_ui(ui, |ui| {
        ui.selectable_value(chosen, String::new(), none);
        for preset in presets {
            ui.selectable_value(chosen, preset.name.clone(), &preset.name);
        }
        more(ui);
    });
    list.response
}

pub fn capture(ui: &mut egui::Ui, c: &mut Capture) {
    ui.checkbox(&mut c.include_cursor, t("Include the mouse pointer", "包含滑鼠游標"));
    let quick = t("Finish when the mouse is released, without drawing first", "放開滑鼠即完成選取，不先標註");
    let hint = t("The A key switches this while selecting", "選取時按 A 可臨時切換");
    ui.checkbox(&mut c.quick_select, quick).on_hover_text(hint);
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.detect_windows, t("Detect windows", "自動偵測視窗"));
        let hint = t(
            "Buttons, panels, pictures and the like. The mouse wheel goes to larger and smaller ones, and the E key switches this while selecting.",
            "例如按鈕、面板與圖片。選取時用滾輪換成較大或較小的部分，按 E 可臨時切換。",
        );
        let parts = egui::Checkbox::new(&mut c.detect_parts, t("and parts of them", "與其中的部分"));
        ui.add_enabled(c.detect_windows, parts).on_hover_text(hint);
    });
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
}

pub fn record(ui: &mut egui::Ui, r: &mut Record) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut r.format, RecordFormat::Gif, "GIF");
        ui.selectable_value(&mut r.format, RecordFormat::Mp4, "MP4");
        ui.add_space(12.0);
        ui.add(egui::DragValue::new(&mut r.fps).range(1..=60));
        ui.label(t("frames per second", "張／秒"));
        ui.add_space(12.0);
        ui.checkbox(&mut r.include_cursor, t("Mouse pointer", "滑鼠游標"));
    });
    ui.horizontal(|ui| {
        ui.label(t("Count down", "開始前倒數"));
        ui.add(egui::DragValue::new(&mut r.countdown_seconds).range(0..=60));
        ui.label(t("seconds", "秒"));
        ui.add_space(12.0);
        ui.label(t("Stop after", "錄滿"));
        ui.add(egui::DragValue::new(&mut r.limit_seconds).range(0..=86400));
        ui.label(t("seconds (0: no limit)", "秒後自動停止（0 為不限）"));
    });
    ui.horizontal(|ui| {
        ui.label(t("Sound", "聲音"));
        if r.format == RecordFormat::Gif {
            ui.weak(t("GIF files have none; choose MP4 to record it", "GIF 沒有聲音，請改用 MP4"));
        } else {
            ui.checkbox(&mut r.system_sound, t("What the computer plays", "電腦播放的聲音"));
            ui.checkbox(&mut r.microphone, t("Microphone", "麥克風"));
        }
    });
    if r.format == RecordFormat::Mp4 {
        ui.horizontal(|ui| {
            ui.label(t("Compression", "影片編碼"));
            for (codec, name, hint) in [
                (VideoCodec::H264, "H.264", t("Plays everywhere", "幾乎所有裝置都能播放")),
                (VideoCodec::H265, "H.265", t("Smaller files, needs a faster computer", "檔案較小，需要較快的電腦")),
                (
                    VideoCodec::Vp9,
                    "VP9",
                    t(
                        "Smaller files for browsers, needs a faster computer",
                        "檔案較小，適合瀏覽器播放，需要較快的電腦",
                    ),
                ),
            ] {
                ui.selectable_value(&mut r.codec, codec, name).on_hover_text(hint);
            }
        });
        ui.horizontal(|ui| {
            ui.label(t("ffmpeg program", "ffmpeg 程式"));
            let hint = t("found automatically", "自動尋找");
            ui.add(egui::TextEdit::singleline(&mut r.ffmpeg_path).hint_text(hint).desired_width(360.0));
        });
    }
}

/// `choose` stores a folder picked in the dialog, which stays open while the
/// settings may change.
pub fn location(
    ui: &mut egui::Ui,
    output: &mut Output,
    default: &Path,
    proxy: &Proxy,
    choose: impl FnOnce(&mut Settings, PathBuf) + Send + 'static,
) {
    let shown = output.directory.as_deref().unwrap_or(default).display().to_string();
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(shown).monospace()).truncate());
    });
    ui.horizontal(|ui| {
        if ui.button(t("Change…", "變更…")).clicked() {
            let proxy = proxy.clone();
            std::thread::spawn(move || {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    let _ = proxy.send_event(Command::Change(Box::new(move |s| choose(s, dir))));
                }
            });
        }
        if output.directory.is_some() && ui.button(t("Use default", "使用預設值")).clicked() {
            output.directory = None;
        }
    });
    field(ui, t("Subfolder", "子資料夾"), &mut output.subfolder);
}

/// `next` is the number the next file gets.
pub fn file_name(ui: &mut egui::Ui, output: &mut Output, zone: Zone, next: u64) {
    field(ui, t("Pattern", "樣式"), &mut output.file_name);
    let id = ui.scope_id().with("preview");
    let ctx = naming::Context {
        window_title: t("Window title", "視窗標題").into(),
        process: "app".into(),
        counter: next,
        // Fixed time of day, so the preview does not flicker.
        ..naming::Context::now(1920, 1080, zone)
    };
    let steady = output.file_name.replace("%ra", "%rx");
    let preview = if steady.contains("%r") || steady.contains("%guid") || steady.contains("%ms") {
        ui.data_mut(|d| {
            let cached = d.get_temp_mut_or_default::<(String, String)>(id);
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
}

pub fn format(ui: &mut egui::Ui, output: &mut Output) {
    ui.horizontal(|ui| {
        for format in Format::ALL {
            ui.selectable_value(&mut output.format, format, format.label());
        }
    });
    ui.add_enabled_ui(output.format != Format::Jpeg, |ui| {
        ui.horizontal(|ui| {
            let hint = t(
                "For photos and games. JPEG loses fine detail, and transparent parts become white",
                "適合照片與遊戲畫面。JPEG 會失去細節，透明的部分會變成白色",
            );
            ui.checkbox(&mut output.jpeg_if_large, t("Files larger than", "超過")).on_hover_text(hint);
            let size = egui::DragValue::new(&mut output.large_kb).range(1..=Output::LARGEST_KB).speed(10).suffix(" KB");
            ui.add_enabled(output.jpeg_if_large, size);
            ui.label(t("are saved as JPEG", "的檔案改存成 JPEG"));
        });
    });
}

pub fn thumbnail(ui: &mut egui::Ui, output: &mut Output) {
    ui.horizontal(|ui| {
        let hint = t("Beside the picture, with “-thumbnail” in its name", "放在圖片旁邊，檔名加上「-thumbnail」");
        ui.checkbox(&mut output.thumbnail, t("Also save a thumbnail", "另存縮圖")).on_hover_text(hint);
        ui.add_enabled_ui(output.thumbnail, |ui| {
            let limits = [
                (t("Width up to", "寬最多"), &mut output.thumbnail_width),
                (t("Height up to", "高最多"), &mut output.thumbnail_height),
            ];
            for (label, limit) in limits {
                ui.label(label);
                ui.add(egui::DragValue::new(limit).range(0..=10_000).suffix(" px"));
            }
            ui.weak(t("0 for no limit", "0 為不限"));
        });
    });
}

pub fn compression(ui: &mut egui::Ui, c: &mut Compression) {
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
}
