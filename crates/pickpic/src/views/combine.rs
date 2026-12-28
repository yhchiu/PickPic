//! Joins pictures into one: a list of them, how they are laid out, and what that looks like.

use super::{fit, shrink, squares, FULL, PICTURE_FILES};
use crate::app::{Command, Proxy};
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use egui::{pos2, vec2, Color32, RichText, Sense};
use pickpic_core::combine::{Align, Combine, Layout};
use pickpic_core::i18n::t;
use pickpic_core::{output, RgbaImage};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, OnceLock};
use winit::window::WindowId;

/// The squares behind the preview; the pictures are counted from the one after it.
const GROUND: u64 = 0;
/// Pictures are shown with up to so many pixels in each direction.
const PREVIEW: f32 = 900.0;
const THUMB: egui::Vec2 = vec2(52.0, 38.0);

struct Small {
    size: (u32, u32),
    image: Arc<RgbaImage>,
}

type Slot = Arc<OnceLock<Result<Small, String>>>;

struct Item {
    id: u64,
    file: PathBuf,
    small: Slot,
}

impl Item {
    fn loaded(&self) -> Option<&Small> {
        self.small.get()?.as_ref().ok()
    }
}

pub struct CombineWindow {
    items: Vec<Item>,
    count: u64,
    options: Combine,
    /// Loads one picture after the other, as they may be large.
    loader: Option<Sender<(PathBuf, Slot)>>,
    waiting: Vec<(PathBuf, Slot)>,
    /// Whether to give up joining them, while that is going on.
    stop: Option<Arc<AtomicBool>>,
    failure: Option<String>,
}

fn load(file: &PathBuf) -> Result<Small, String> {
    let image = std::fs::read(file).map_err(|e| e.to_string())?;
    let image = output::decode(&image).map_err(|e| format!("{e:#}"))?;
    Ok(Small { size: image.dimensions(), image: Arc::new(shrink(image, vec2(PREVIEW, PREVIEW))) })
}

/// Ends when the window is closed.
fn start_loader(proxy: Proxy, window: WindowId) -> Sender<(PathBuf, Slot)> {
    let (sender, files) = channel::<(PathBuf, Slot)>();
    std::thread::spawn(move || {
        for (file, slot) in files {
            // Nobody waits for those that were removed.
            if Arc::strong_count(&slot) > 1 {
                let _ = slot.set(load(&file));
                let _ = proxy.send_event(Command::Redraw(window));
            }
        }
    });
    sender
}

impl CombineWindow {
    pub fn new(options: Combine) -> Self {
        Self { items: Vec::new(), count: GROUND, options, loader: None, waiting: Vec::new(), stop: None, failure: None }
    }

    pub fn add(&mut self, files: Vec<PathBuf>) {
        for file in files {
            self.count += 1;
            let small = Slot::default();
            self.waiting.push((file.clone(), small.clone()));
            self.items.push(Item { id: self.count, file, small });
        }
    }

    /// Called once the pictures are joined, or not.
    pub fn done(&mut self, failure: Option<String>) {
        self.stop = None;
        self.failure = failure;
    }

    /// Those that can be read.
    fn layout(&self) -> Result<Layout, String> {
        let sizes: Vec<_> = self.items.iter().filter_map(Item::loaded).map(|small| small.size).collect();
        self.options.layout(&sizes).map_err(|e| format!("{e:#}"))
    }

    fn list(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        if ui.button(t("Add pictures…", "加入圖片…")).clicked() {
            choose(cx.shared.proxy.clone());
        }
        ui.weak(t("or drop them here", "或把圖片拖進這個視窗"));
        ui.add_space(6.0);
        enum Move {
            Up(usize),
            Away(usize),
        }
        let (mut moved, last) = (None, self.items.len().saturating_sub(1));
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (index, item) in self.items.iter().enumerate() {
                ui.push_id(item.id, |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(THUMB, Sense::hover());
                        ui.painter().rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
                        if let Some(small) = item.loaded() {
                            if !cx.pictures.has(item.id) {
                                cx.pictures.set(item.id, small.image.clone());
                            }
                            let size = vec2(small.image.width() as f32, small.image.height() as f32);
                            let place = fit(size, rect.shrink(1.0));
                            ui.painter().image(egui::TextureId::User(item.id), place, FULL, Color32::WHITE);
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            let name = item.file.file_name().unwrap_or_default().to_string_lossy();
                            let name = egui::Label::new(name).truncate();
                            ui.add(name).on_hover_text(item.file.display().to_string());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let mut button = |able: bool, label: &str| {
                                    ui.add_enabled(able, egui::Button::new(label).small()).clicked()
                                };
                                if button(index > 0, t("Up", "上移")) {
                                    moved = Some(Move::Up(index));
                                }
                                if button(index < last, t("Down", "下移")) {
                                    moved = Some(Move::Up(index + 1));
                                }
                                if button(true, t("Remove", "移除")) {
                                    moved = Some(Move::Away(index));
                                }
                            });
                        });
                    });
                    if let Some(Err(reason)) = item.small.get() {
                        ui.colored_label(DANGER, RichText::new(reason).small());
                    }
                });
                ui.add_space(4.0);
            }
        });
        match moved {
            Some(Move::Up(index)) => self.items.swap(index - 1, index),
            Some(Move::Away(index)) => cx.pictures.remove(self.items.remove(index).id),
            None => {}
        }
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        let options = &mut self.options;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut options.across, false, t("Below each other", "上下排列"));
            ui.selectable_value(&mut options.across, true, t("Side by side", "左右排列"));
            ui.separator();
            ui.add_enabled_ui(!options.same_size, |ui| {
                for align in Align::ALL {
                    ui.selectable_value(&mut options.align, align, align.label(options.across));
                }
            });
            ui.separator();
            let hint = t("Enlarges the smaller ones", "把較小的放大");
            let same = if options.across { t("Same height", "相同高度") } else { t("Same width", "相同寬度") };
            ui.checkbox(&mut options.same_size, same).on_hover_text(hint);
        });
        ui.horizontal(|ui| {
            ui.label(t("Gap", "間距"));
            ui.add(egui::DragValue::new(&mut options.gap).range(0..=Combine::WIDEST_GAP).suffix(" px"));
            ui.separator();
            let mut transparent = options.background.is_none();
            let hint = t("White in JPEG and BMP files", "JPEG 與 BMP 沒有透明，會變成白色");
            if ui.checkbox(&mut transparent, t("Transparent", "背景透明")).on_hover_text(hint).changed() {
                options.background = (!transparent).then_some([255; 3]);
            }
            if let Some(color) = &mut options.background {
                ui.color_edit_button_srgb(color);
            }
            ui.separator();
            let per_line = if options.across { t("Per row", "每列張數") } else { t("Per column", "每欄張數") };
            ui.label(per_line);
            let number = egui::DragValue::new(&mut options.per_line).range(0..=1000).speed(0.05);
            ui.add(number).on_hover_text(t("0 puts all of them into one", "0 表示全部排在一起"));
        });
    }

    fn buttons(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        ui.horizontal(|ui| {
            if let Some(stop) = &self.stop {
                if ui.button(t("Cancel", "取消")).clicked() {
                    stop.store(true, Ordering::Relaxed);
                }
                ui.spinner();
                return;
            }
            let (layout, loading) = (self.layout(), self.items.iter().any(|item| item.small.get().is_none()));
            let ready = !loading && layout.as_ref().is_ok_and(|layout| !layout.places.is_empty());
            let label = RichText::new(t("Combine and edit", "合併並編輯")).color(ON_ACCENT).strong();
            if ui.add_enabled(ready, egui::Button::new(label).fill(ACCENT)).clicked() {
                self.start(cx.shared.proxy.clone(), cx.window.id());
            }
            match (&layout, &self.failure) {
                (Err(reason), _) | (_, Some(reason)) => drop(ui.colored_label(DANGER, reason)),
                (Ok(Layout { size: (w, h), places }), None) if !places.is_empty() => {
                    ui.weak(format!("{w} × {h}"));
                }
                _ => {}
            }
        });
    }

    fn start(&mut self, proxy: Proxy, window: WindowId) {
        let files: Vec<PathBuf> =
            self.items.iter().filter(|item| item.loaded().is_some()).map(|item| item.file.clone()).collect();
        let (options, stop) = (self.options.clone(), Arc::new(AtomicBool::new(false)));
        (self.stop, self.failure) = (Some(stop.clone()), None);
        std::thread::spawn(move || {
            let result = options.files(&files, || !stop.load(Ordering::Relaxed));
            let result = if stop.load(Ordering::Relaxed) { Ok(None) } else { result.map(Some) };
            let _ = proxy.send_event(Command::Combined(window, result));
        });
    }

    fn preview(&self, ui: &mut egui::Ui, cx: &mut Cx) {
        let (area, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let layout = self.layout().unwrap_or_default();
        if layout.places.is_empty() {
            return;
        }
        let points = ui.ctx().pixels_per_point();
        let whole = fit(vec2(layout.size.0 as f32, layout.size.1 as f32) / points, area);
        match self.options.background {
            Some([r, g, b]) => drop(ui.painter().rect_filled(whole, 0.0, Color32::from_rgb(r, g, b))),
            None => {
                // As large as it could be, so that it is only drawn again with the window.
                let size = (area.size() * points).ceil();
                let id = ui.scope_id().with("ground");
                if ui.data(|d| d.get_temp::<egui::Vec2>(id)) != Some(size) {
                    let mut ground = RgbaImage::new((size.x as u32).max(1), (size.y as u32).max(1));
                    squares(&mut ground);
                    cx.pictures.set(GROUND, Arc::new(ground));
                    ui.data_mut(|d| d.insert_temp(id, size));
                }
                let part = egui::Rect::from_min_size(pos2(0.0, 0.0), whole.size() / area.size());
                ui.painter().image(egui::TextureId::User(GROUND), whole, part, Color32::WHITE);
            }
        }
        let scale = whole.width() / layout.size.0 as f32;
        for (item, place) in self.items.iter().filter(|item| item.loaded().is_some()).zip(&layout.places) {
            let min = whole.min + vec2(place.x as f32, place.y as f32) * scale;
            let rect = egui::Rect::from_min_size(min, vec2(place.w as f32, place.h as f32) * scale);
            ui.painter().image(egui::TextureId::User(item.id), rect, FULL, Color32::WHITE);
        }
    }
}

impl Drop for CombineWindow {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

/// Adds the chosen files to the window, and opens it for them if necessary.
pub fn choose(proxy: Proxy) {
    std::thread::spawn(move || {
        let dialog = rfd::FileDialog::new().add_filter(t("Pictures", "圖片"), &PICTURE_FILES);
        if let Some(mut files) = dialog.pick_files() {
            // Windows begins with the one that was clicked last.
            files.sort();
            let _ = proxy.send_event(Command::Combine(files));
        }
    });
}

impl View for CombineWindow {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        if !self.waiting.is_empty() {
            let loader = self.loader.get_or_insert_with(|| start_loader(cx.shared.proxy.clone(), cx.window.id()));
            for job in self.waiting.drain(..) {
                let _ = loader.send(job);
            }
        }
        let frame = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(12));
        let before = self.options.clone();
        egui::Panel::left("pictures").exact_size(264.0).resizable(false).frame(frame).show(ui, |ui| self.list(ui, cx));
        egui::Panel::bottom("options").frame(frame).show(ui, |ui| {
            self.options(ui);
            ui.add_space(4.0);
            self.buttons(ui, cx);
        });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| self.preview(ui, cx));
        if self.options != before {
            let options = self.options.clone();
            cx.shared.send(Command::Change(Box::new(move |settings| settings.combine = options)));
        }
    }
}
