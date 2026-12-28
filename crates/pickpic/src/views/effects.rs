//! The page that defines sets of image effects, with a preview of each.

use super::{bar, card, fit, heading, name_field, remove_button, squares, FULL, PICTURE_FILES};
use crate::app::{Command, Proxy, Shared};
use crate::gui::{Cx, ACCENT, DANGER};
use egui::{vec2, Color32, RichText, Sense, Slider, Stroke, StrokeKind};
use pickpic_core::config::Settings;
use pickpic_core::i18n::t;
use pickpic_core::naming::Context;
use pickpic_core::preset::{Effect, Layout, Place, Preset};
use pickpic_core::{output, RgbaImage};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// First of the pictures. Those of the history have times as their numbers.
const PREVIEWS: u64 = u64::MAX / 2;
const PREVIEW: egui::Vec2 = vec2(300.0, 230.0);
/// Between the effects and their preview.
const GAP: f32 = 16.0;
/// One of the nine places for a watermark.
const CELL: egui::Vec2 = vec2(20.0, 15.0);

/// Applied once the list is no longer borrowed.
type Change = Box<dyn FnOnce(&mut Settings)>;

/// What the previews show, to draw them only when something has changed.
#[derive(Default)]
pub struct Previews(HashMap<usize, (Preset, u32, Result<Shown, String>)>);

struct Shown {
    /// In pixels, as shown and as it would be saved.
    size: egui::Vec2,
    result: (u32, u32),
}

pub fn page(ui: &mut egui::Ui, cx: &mut Cx, previews: &mut Previews) {
    heading(ui, t("Image effects", "圖片效果"));
    ui.label(t(
        "Sets of effects that every new capture can get, such as a watermark and a border. They are applied from top to bottom, and not to recordings. A workflow can use a set of its own.",
        "把浮水印、邊框等效果存成一組，新擷取的圖片就能自動套用。效果由上到下依序套用，不影響錄影。工作流程可以選用自己的一組。",
    ));
    ui.add_space(6.0);
    let mut change: Option<Change> = None;
    let names: Vec<String> = cx.shared.settings.effects.iter().map(|p| p.name.clone()).collect();
    for index in 0..names.len() {
        ui.push_id(index, |ui| {
            card(ui, &names[index], |ui| {
                change = general_part(ui, cx.shared, index, &names).or(change.take());
                ui.add_space(4.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - PREVIEW.x - GAP);
                        let (proxy, name) = (&cx.shared.proxy, &names[index]);
                        let answer = |step, name| move |file| set_watermark(name, step, file);
                        let browse = |step| browse(proxy.clone(), answer(step, name.clone()));
                        steps(ui, &mut cx.shared.settings.effects[index], browse);
                    });
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                    ui.vertical(|ui| previews.show(ui, cx, index));
                });
            });
        });
        ui.add_space(6.0);
    }
    if ui.button(t("Add a set", "新增一組效果")).clicked() {
        change = Some(Box::new(|s| {
            let name = s.free_name(t("Effects", "效果"), |s, name| s.effects.iter().any(|p| p.name == name));
            s.effects.push(Preset { name, steps: Vec::new() });
        }));
    }
    if let Some(change) = change {
        change(&mut cx.shared.settings);
    }
}

fn general_part(ui: &mut egui::Ui, shared: &Shared, index: usize, names: &[String]) -> Option<Change> {
    let settings = &shared.settings;
    let mut change: Option<Change> = None;
    ui.horizontal(|ui| {
        ui.label(t("Name", "名稱"));
        let taken = |name: &str| names.iter().any(|n| n == name);
        if let Some(name) = name_field(ui, "name", &names[index], taken) {
            change = Some(Box::new(move |s| s.rename_preset(index, name)));
        }
        let mut on = settings.after_capture.effects == names[index];
        if ui.checkbox(&mut on, t("Apply to every capture", "每次擷取都套用")).changed() {
            let chosen = if on { names[index].clone() } else { String::new() };
            change = Some(Box::new(move |s| s.after_capture.effects = chosen));
        }
        let button = egui::Button::new(t("Apply to files…", "套用到檔案…"));
        let ready = shared.batch.is_none() && !settings.effects[index].steps.is_empty();
        let hint = t(
            "Choose any number of pictures. The results go to a folder next to them, and the files stay as they are.",
            "可一次選取多張圖片。結果存到圖片旁邊的資料夾，原檔不變。",
        );
        if ui.add_enabled(ready, button).on_hover_text(hint).clicked() {
            choose_files(shared.proxy.clone(), names[index].clone());
        }
        if remove_button(ui, "remove") {
            change = Some(Box::new(move |s| s.remove_preset(index)));
        }
    });
    change
}

/// The effects of a set one after the other. `browse` asks for the picture of a
/// watermark, for the step with this number.
pub fn steps(ui: &mut egui::Ui, preset: &mut Preset, browse: impl Fn(usize)) {
    enum Move {
        Up(usize),
        Down(usize),
        Away(usize),
    }
    let mut moved = None;
    let count = preset.steps.len();
    for (index, step) in preset.steps.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}. {}", index + 1, step.label())).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui.small_button(t("Remove", "移除")).clicked() {
                        moved = Some(Move::Away(index));
                    }
                    let down = egui::Button::new(t("Down", "下移")).small();
                    if ui.add_enabled(index + 1 < count, down).clicked() {
                        moved = Some(Move::Down(index));
                    }
                    if ui.add_enabled(index > 0, egui::Button::new(t("Up", "上移")).small()).clicked() {
                        moved = Some(Move::Up(index));
                    }
                });
            });
            ui.indent("step", |ui| controls(ui, step, || browse(index)));
        });
        ui.add_space(4.0);
    }
    match moved {
        Some(Move::Up(index)) => preset.steps.swap(index - 1, index),
        Some(Move::Down(index)) => preset.steps.swap(index, index + 1),
        Some(Move::Away(index)) => drop(preset.steps.remove(index)),
        None => {}
    }
    ui.menu_button(t("Add an effect", "加入效果"), |ui| {
        for effect in Effect::all() {
            if ui.button(effect.label()).clicked() {
                preset.steps.push(effect);
                ui.close();
            }
        }
    });
}

fn controls(ui: &mut egui::Ui, step: &mut Effect, browse: impl FnOnce()) {
    egui::Grid::new("controls").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
        let slider = |ui: &mut egui::Ui, label: &str, value: &mut u32, range, unit: &str| {
            ui.label(label);
            ui.add(Slider::new(value, range).suffix(unit));
            ui.end_row();
        };
        match step {
            Effect::Scale(scale) => slider(ui, t("Size", "大小"), &mut scale.percent, 5..=400, " %"),
            Effect::Fit(fit) => {
                for (label, side) in [(t("Width", "寬度"), &mut fit.width), (t("Height", "高度"), &mut fit.height)]
                {
                    ui.label(label);
                    ui.horizontal(|ui| {
                        ui.label(t("at most", "最多"));
                        ui.add(egui::DragValue::new(side).range(0..=65535).suffix(" px"));
                        if *side == 0 {
                            ui.weak(t("0: no limit", "0 為不限"));
                        }
                    });
                    ui.end_row();
                }
                ui.label("");
                ui.weak(t("Smaller pictures stay as they are", "較小的圖片維持原狀"));
                ui.end_row();
            }
            Effect::Text(mark) => {
                ui.label(t("Text", "文字"));
                let hint = t("Placeholders of file names such as %y work here", "可使用檔名的變數，例如 %y");
                ui.add(egui::TextEdit::singleline(&mut mark.text).desired_width(200.0)).on_hover_text(hint);
                ui.end_row();
                slider(ui, t("Text size", "字級"), &mut mark.size, 8..=200, " px");
                ui.label(t("Color", "顏色"));
                ui.horizontal(|ui| {
                    ui.color_edit_button_srgb(&mut mark.color);
                    let hint = t("Keeps it readable on every background", "在任何背景上都看得清楚");
                    ui.checkbox(&mut mark.rim, t("Contrasting rim", "對比色描邊")).on_hover_text(hint);
                });
                ui.end_row();
                layout(ui, &mut mark.layout, slider);
            }
            Effect::Picture(mark) => {
                ui.label(t("Picture", "圖片"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut mark.path).desired_width(130.0));
                    if ui.button(t("Browse…", "瀏覽…")).clicked() {
                        browse();
                    }
                });
                ui.end_row();
                slider(ui, t("Size", "大小"), &mut mark.percent, 5..=400, " %");
                layout(ui, &mut mark.layout, slider);
            }
            Effect::Border(border) => {
                slider(ui, t("Width", "粗細"), &mut border.width, 1..=100, " px");
                ui.label(t("Color", "顏色"));
                ui.horizontal(|ui| {
                    ui.color_edit_button_srgb(&mut border.color);
                    let hint = t("Around rounded corners and torn edges, for example", "例如圍住圓角與撕紙邊緣");
                    ui.checkbox(&mut border.follow, t("Follow the outline", "沿著圖片的形狀")).on_hover_text(hint);
                });
                ui.end_row();
            }
            Effect::Round(round) => {
                slider(ui, t("Radius", "半徑"), &mut round.radius, 1..=200, " px");
                transparent_hint(ui);
            }
            Effect::Torn(torn) => {
                ui.label(t("Sides", "哪幾邊"));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut torn.top, t("Top", "上"));
                    ui.checkbox(&mut torn.bottom, t("Bottom", "下"));
                    ui.checkbox(&mut torn.left, t("Left", "左"));
                    ui.checkbox(&mut torn.right, t("Right", "右"));
                });
                ui.end_row();
                slider(ui, t("Depth", "深度"), &mut torn.depth, 3..=100, " px");
                slider(ui, t("Length", "長度"), &mut torn.length, 8..=300, " px");
                transparent_hint(ui);
            }
            Effect::Rotate(rotate) => {
                ui.label(t("Angle", "角度"));
                ui.horizontal(|ui| {
                    ui.add(Slider::new(&mut rotate.degrees, -180..=180).suffix("°"));
                    for (degrees, label) in [(-90, "-90°"), (90, "90°"), (180, "180°")] {
                        if ui.small_button(label).clicked() {
                            rotate.degrees = degrees;
                        }
                    }
                });
                ui.end_row();
                if rotate.degrees % 90 != 0 {
                    transparent_hint(ui);
                }
            }
            Effect::Colors(colors) => {
                for (label, value) in [
                    (t("Brightness", "亮度"), &mut colors.brightness),
                    (t("Contrast", "對比"), &mut colors.contrast),
                    (t("Saturation", "飽和度"), &mut colors.saturation),
                ] {
                    ui.label(label);
                    ui.add(Slider::new(value, -100..=100));
                    ui.end_row();
                }
                ui.label(t("Hue", "色相"));
                ui.add(Slider::new(&mut colors.hue, -180..=180).suffix("°"));
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut colors.invert, t("Invert", "反相"));
                ui.end_row();
            }
            Effect::Shadow(shadow) => {
                slider(ui, t("Size", "大小"), &mut shadow.size, 3..=100, " px");
                slider(ui, t("Darkness", "深淺"), &mut shadow.strength, 5..=100, " %");
                slider(ui, t("Down by", "往下偏移"), &mut shadow.down, 0..=100, " px");
                ui.label(t("Background", "背景"));
                ui.horizontal(|ui| {
                    let mut transparent = shadow.background.is_none();
                    let hint = white_hint();
                    if ui.checkbox(&mut transparent, t("Transparent", "透明")).on_hover_text(hint).changed() {
                        shadow.background = (!transparent).then_some([255; 3]);
                    }
                    if let Some(color) = &mut shadow.background {
                        ui.color_edit_button_srgb(color);
                    }
                });
                ui.end_row();
            }
        }
    });
}

fn white_hint() -> &'static str {
    t("White in JPEG and BMP files", "JPEG 與 BMP 沒有透明，會變成白色")
}

fn transparent_hint(ui: &mut egui::Ui) {
    ui.label("");
    ui.weak(t("What is cut off becomes transparent", "切掉的部分是透明的")).on_hover_text(white_hint());
    ui.end_row();
}

fn layout(
    ui: &mut egui::Ui,
    layout: &mut Layout,
    slider: impl Fn(&mut egui::Ui, &str, &mut u32, std::ops::RangeInclusive<u32>, &str),
) {
    ui.label(t("Position", "位置"));
    let row = vec2(ui.available_width(), 3.0 * CELL.y);
    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        places(ui, &mut layout.place);
        let mut everywhere = layout.place == Place::Everywhere;
        if ui.checkbox(&mut everywhere, t("Everywhere", "鋪滿整張圖")).changed() {
            layout.place = if everywhere { Place::Everywhere } else { Place::default() };
        }
    });
    ui.end_row();
    slider(ui, t("Distance", "間距"), &mut layout.margin, 0..=200, " px");
    slider(ui, t("Opacity", "不透明度"), &mut layout.opacity, 5..=100, " %");
}

/// A small picture with nine places to click.
fn places(ui: &mut egui::Ui, chosen: &mut Place) {
    let (rect, response) = ui.allocate_exact_size(CELL * 3.0, Sense::click());
    let at = |p: egui::Pos2| {
        let along = |v: f32, side: f32| ((v / side) as usize).min(2);
        along(p.x - rect.left(), CELL.x) + 3 * along(p.y - rect.top(), CELL.y)
    };
    if let Some(p) = response.interact_pointer_pos().filter(|_| response.clicked()) {
        *chosen = Place::GRID[at(p)];
    }
    ui.painter().rect(rect, 3.0, ui.visuals().extreme_bg_color, ui.visuals().window_stroke, StrokeKind::Inside);
    let hovered = response.hover_pos().map(at);
    for (i, place) in Place::GRID.into_iter().enumerate() {
        let min = rect.min + vec2((i % 3) as f32 * CELL.x, (i / 3) as f32 * CELL.y);
        let mark = egui::Rect::from_min_size(min, CELL).shrink2(vec2(4.0, 4.0));
        let color = if *chosen == place {
            ACCENT
        } else if hovered == Some(i) {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color().gamma_multiply(0.5)
        };
        ui.painter().rect_filled(mark, 1.5, color);
    }
}

fn choose_files(proxy: Proxy, name: String) {
    std::thread::spawn(move || {
        let dialog = rfd::FileDialog::new().add_filter(t("Pictures", "圖片"), &PICTURE_FILES);
        if let Some(files) = dialog.pick_files() {
            let _ = proxy.send_event(Command::ApplyToFiles(name, files));
        }
    });
}

/// Below every page of the main window, while files get their effects.
pub fn strip(ui: &mut egui::Ui, shared: &Shared) {
    let Some(batch) = &shared.batch else { return };
    let frame = egui::Frame::NONE.fill(ui.visuals().faint_bg_color).inner_margin(egui::Margin::symmetric(20, 10));
    egui::Panel::bottom("batch").resizable(false).frame(frame).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Applying image effects", "正在套用圖片效果")).strong());
            let done = batch.progress.done();
            ui.label(format!("{} — {done} / {}", batch.name, batch.total));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = egui::Button::new(t("Cancel", "取消")).small();
                if ui.add_enabled(!batch.progress.is_stopped(), button).clicked() {
                    batch.progress.stop();
                }
                bar(ui, ui.available_width(), done as f32 / batch.total.max(1) as f32, ACCENT);
            });
        });
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
}

/// Asks for a picture, without waiting for the answer.
pub fn browse(proxy: Proxy, answer: impl FnOnce(PathBuf) -> Command + Send + 'static) {
    std::thread::spawn(move || {
        let filter = t("Pictures", "圖片");
        let dialog = rfd::FileDialog::new().add_filter(filter, &PICTURE_FILES);
        if let Some(file) = dialog.pick_file() {
            let _ = proxy.send_event(answer(file));
        }
    });
}

fn set_watermark(preset: String, step: usize, file: PathBuf) -> Command {
    Command::Change(Box::new(move |s: &mut Settings| {
        let preset = s.effects.iter_mut().find(|p| p.name == preset);
        if let Some(Effect::Picture(mark)) = preset.and_then(|p| p.steps.get_mut(step)) {
            mark.path = file.display().to_string();
        }
    }))
}

impl Previews {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx, index: usize) {
        let preset = &cx.shared.settings.effects[index];
        let ppp = ui.ctx().pixels_per_point();
        let room = (PREVIEW.x * ppp).round() as u32;
        let current = |(shown, size, _): &&(Preset, u32, _)| shown == preset && *size == room;
        if self.0.get(&index).filter(current).is_none() {
            let zone = cx.shared.settings.general.zone();
            let drawn = draw(preset, PREVIEW * ppp, zone).map(|(image, result)| {
                let size = vec2(image.width() as f32, image.height() as f32);
                cx.pictures.set(PREVIEWS + index as u64, Arc::new(image));
                Shown { size, result }
            });
            self.0.insert(index, (preset.clone(), room, drawn));
        }
        let (rect, _) = ui.allocate_exact_size(PREVIEW, Sense::hover());
        ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, ui.visuals().window_stroke.color), StrokeKind::Outside);
        match &self.0[&index].2 {
            Ok(shown) => {
                let mut place = fit(shown.size / ppp, rect);
                // Whole pixels keep it sharp.
                let whole = |v: f32| (v * ppp).round() / ppp;
                place = place.translate(vec2(whole(place.left()) - place.left(), whole(place.top()) - place.top()));
                let id = egui::TextureId::User(PREVIEWS + index as u64);
                ui.painter().image(id, place, FULL, Color32::WHITE);
                let ((w, h), (from_w, from_h)) = (shown.result, SAMPLE);
                let words = t("Example", "範例");
                ui.weak(RichText::new(format!("{words}  {from_w} × {from_h} → {w} × {h}")).small());
            }
            Err(reason) => {
                let text = egui::WidgetText::from(RichText::new(reason).color(DANGER)).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Wrap),
                    rect.width() - 24.0,
                    egui::TextStyle::Body,
                );
                ui.painter().galley(rect.min + vec2(12.0, 12.0), text, DANGER);
            }
        }
    }
}

const SAMPLE: (u32, u32) = (640, 400);

/// The effects on an example, made small enough for `room`, and the size it has
/// before that.
fn draw(
    preset: &Preset,
    room: egui::Vec2,
    zone: pickpic_core::timezone::Zone,
) -> Result<(RgbaImage, (u32, u32)), String> {
    let sample = sample();
    let context = Context {
        window_title: t("Window title", "視窗標題").into(),
        process: "app".into(),
        counter: 1,
        ..Context::now(SAMPLE.0, SAMPLE.1, zone)
    };
    let image = preset.apply(&sample, &context).map_err(|e| format!("{e:#}"))?;
    let (w, h) = image.dimensions();
    let scale = (room.x / w as f32).min(room.y / h as f32).min(1.0);
    let side = |v: u32| ((v as f32 * scale).round() as u32).max(1);
    let mut small = if scale < 1.0 { image::imageops::thumbnail(&image, side(w), side(h)) } else { image };
    squares(&mut small);
    Ok((small, (w, h)))
}

/// Something like a window with text and a picture.
fn sample() -> RgbaImage {
    let (w, h) = SAMPLE;
    let mut image = RgbaImage::from_pixel(w, h, output::rgb(246, 247, 249));
    let mut fill = |x: u32, y: u32, w: u32, h: u32, color: [u8; 3]| {
        for row in y..y + h {
            for column in x..x + w {
                image.put_pixel(column, row, output::rgb(color[0], color[1], color[2]));
            }
        }
    };
    fill(0, 0, w, 40, [52, 73, 104]);
    fill(20, 16, 130, 8, [214, 222, 235]);
    fill(0, 40, 150, h - 40, [226, 230, 237]);
    for i in 0..6 {
        fill(20, 66 + i * 34, 70 + (i * 37) % 45, 8, [150, 160, 178]);
    }
    fill(180, 66, 220, 14, [70, 82, 102]);
    for i in 0..7 {
        fill(180, 104 + i * 22, 190 + (i * 53) % 40, 7, [176, 184, 198]);
    }
    fill(440, 66, 170, 180, [112, 168, 206]);
    fill(440, 186, 170, 60, [96, 142, 98]);
    fill(180, 290, 430, 80, [255, 255, 255]);
    fill(200, 310, 300, 7, [176, 184, 198]);
    fill(200, 334, 240, 7, [176, 184, 198]);
    image
}
