//! Prints a picture: what the page will look like, and on which printer.

use super::{fit, shrink, FULL};
use crate::app::{Command, Proxy};
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use egui::{pos2, vec2, Color32, Event, Key, Modifiers, RichText, Sense, Stroke, StrokeKind};
use pickpic_core::i18n::t;
use pickpic_core::print::{Layout, Orientation, PrintOptions};
use pickpic_core::{output, Rect, RgbaImage};
use pickpic_platform::{Paper, PrintJob};
use std::sync::{Arc, OnceLock};
use winit::window::WindowId;

const PART: u64 = 0;
/// The part of the picture on a page is shown with up to so many pixels in each direction.
const PREVIEW: f32 = 1000.0;
const WIDTH: f32 = 268.0;

/// What is asked for in a thread of its own, since printers may be slow to answer.
type Slot<T> = Arc<OnceLock<Result<T, String>>>;
type Printers = (Vec<String>, Option<String>);
type Papers = (Vec<Paper>, Option<usize>);

fn ask<T: Send + Sync + 'static>(cx: &Cx, question: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Slot<T> {
    let (slot, proxy, window) = (Slot::default(), cx.shared.proxy.clone(), cx.window.id());
    let answer: Slot<T> = Arc::clone(&slot);
    std::thread::spawn(move || {
        let result = question().map_err(|e| format!("{e:#}"));
        if let Err(reason) = &result {
            log::warn!("{reason}");
        }
        let _ = answer.set(result);
        let _ = proxy.send_event(Command::Redraw(window));
    });
    slot
}

pub struct PrintWindow {
    image: Arc<RgbaImage>,
    title: String,
    options: PrintOptions,
    copies: u32,
    printers: Option<Slot<Printers>>,
    /// Of the printer with this name.
    papers: Option<(String, Slot<Papers>)>,
    /// What was chosen in the dialog of the driver, for the same printer.
    own: Arc<Vec<u8>>,
    /// Which one is shown.
    page: usize,
    /// What of the picture is in the texture.
    shown: Option<Rect>,
    /// While it is being printed, or the dialog of the driver is open.
    busy: bool,
    failure: Option<String>,
}

impl PrintWindow {
    pub fn new(image: Arc<RgbaImage>, title: String, options: PrintOptions) -> Self {
        Self {
            image,
            title,
            options,
            copies: 1,
            printers: None,
            papers: None,
            own: Arc::default(),
            page: 0,
            shown: None,
            busy: false,
            failure: None,
        }
    }

    /// Called if it could not be printed, or was cancelled.
    pub fn failed(&mut self, failure: Option<String>) {
        (self.busy, self.failure) = (false, failure);
    }

    /// Called when the dialog of the driver is closed.
    pub fn set_up(&mut self, result: Result<Option<Vec<u8>>, String>) {
        self.busy = false;
        match result {
            Ok(Some(own)) => {
                // The paper may be another one now.
                (self.own, self.papers) = (Arc::new(own), None);
                self.options.paper.clear();
            }
            Ok(None) => {}
            Err(reason) => self.failure = Some(reason),
        }
    }

    /// The chosen printer, as long as it exists.
    fn printer(&self) -> Option<String> {
        let (names, default) = self.printers.as_ref()?.get()?.as_ref().ok()?;
        let chosen = names.iter().find(|name| **name == self.options.printer);
        chosen.or(default.as_ref()).or(names.first()).cloned()
    }

    fn papers(&self) -> Option<Result<&Papers, &String>> {
        self.papers.as_ref()?.1.get().map(Result::as_ref)
    }

    fn paper(&self) -> Option<&Paper> {
        let (papers, default) = self.papers()?.ok()?;
        let chosen = papers.iter().find(|paper| paper.id == self.options.paper);
        let common = || papers.iter().find(|paper| paper.name.starts_with("A4"));
        chosen.or(default.and_then(|index| papers.get(index))).or_else(common).or(papers.first())
    }

    fn questions(&mut self, cx: &Cx) {
        if self.printers.is_none() {
            self.printers = Some(ask(cx, pickpic_platform::printers));
        }
        let Some(printer) = self.printer() else { return };
        if self.papers.as_ref().is_some_and(|(of, _)| *of != printer) {
            // Settings are only for the driver that made them.
            (self.papers, self.own) = (None, Arc::default());
        }
        if self.papers.is_none() {
            let (name, own) = (printer.clone(), self.own.clone());
            self.papers = Some((printer, ask(cx, move || pickpic_platform::papers(&name, &own))));
        }
    }

    fn choices(&mut self, ui: &mut egui::Ui) {
        ui.label(t("Printer", "印表機"));
        match self.printers.as_ref().and_then(|slot| slot.get()) {
            None => drop(ui.spinner()),
            Some(Err(reason)) => drop(ui.colored_label(DANGER, reason)),
            Some(Ok((names, _))) if names.is_empty() => {
                ui.colored_label(DANGER, t("No printer was found", "找不到印表機"));
            }
            Some(Ok((names, _))) => {
                let chosen = self.printer().unwrap_or_default();
                let list = egui::ComboBox::from_id_salt("printer").width(WIDTH - 24.0).truncate();
                list.selected_text(&chosen).show_ui(ui, |ui| {
                    for name in names {
                        if ui.selectable_label(*name == chosen, name).clicked() {
                            self.options.printer.clone_from(name);
                        }
                    }
                });
            }
        }
        ui.add_space(6.0);
        ui.label(t("Paper", "紙張"));
        match self.papers.as_ref().and_then(|(_, slot)| slot.get()) {
            None if self.papers.is_some() => drop(ui.spinner()),
            None => drop(ui.weak("—")),
            Some(Err(reason)) => drop(ui.colored_label(DANGER, reason)),
            Some(Ok((papers, _))) => {
                let chosen = self.paper().map(|paper| (paper.id.clone(), paper.name.clone())).unwrap_or_default();
                let list = egui::ComboBox::from_id_salt("paper").width(WIDTH - 24.0).truncate();
                list.selected_text(chosen.1).show_ui(ui, |ui| {
                    for paper in papers {
                        let entry = ui.selectable_label(paper.id == chosen.0, &paper.name);
                        let (w, h) = paper.size;
                        if entry.on_hover_text(format!("{w:.0} × {h:.0} mm")).clicked() {
                            self.options.paper.clone_from(&paper.id);
                        }
                    }
                });
            }
        }
    }

    fn options(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        self.choices(ui);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for orientation in Orientation::ALL {
                ui.selectable_value(&mut self.options.orientation, orientation, orientation.label());
            }
        });
        ui.add_space(6.0);
        egui::Grid::new("numbers").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
            ui.label(t("Copies", "份數"));
            ui.add(egui::DragValue::new(&mut self.copies).range(1..=999).speed(0.05));
            ui.end_row();
            ui.label(t("Margin", "邊界"));
            let margin = egui::DragValue::new(&mut self.options.margin).range(0..=PrintOptions::WIDEST_MARGIN);
            ui.add(margin.suffix(" mm").speed(0.1));
            ui.end_row();
        });
        ui.add_space(6.0);
        ui.checkbox(&mut self.options.enlarge, t("Enlarge to the page", "放大到整頁"));
        let hint = t(
            "Only the width has to fit. For long pages, which would be too small to read otherwise",
            "只縮放到符合頁寬。適合很長的網頁，否則會小到看不清楚",
        );
        ui.checkbox(&mut self.options.several_pages, t("Continue on more pages", "分成多頁")).on_hover_text(hint);
        if cfg!(windows) {
            ui.add_space(6.0);
            let printer = self.printer();
            let button = egui::Button::new(t("Printer settings…", "印表機設定…"));
            let hint = t("Such as both sides, trays and colors", "例如雙面、紙匣與彩色");
            if ui.add_enabled(!self.busy && printer.is_some(), button).on_hover_text(hint).clicked() {
                let (own, proxy, window) = (self.own.clone(), cx.shared.proxy.clone(), cx.window.id());
                (self.busy, self.failure) = (true, None);
                std::thread::spawn(move || {
                    let result = pickpic_platform::printer_settings(&printer.unwrap_or_default(), &own);
                    let _ = proxy.send_event(Command::PrinterSetUp(window, result.map_err(|e| format!("{e:#}"))));
                });
            }
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui, layout: Option<Result<&Layout, &String>>, cx: &Cx) {
        ui.horizontal(|ui| {
            let label = RichText::new(t("Print", "列印")).color(ON_ACCENT).strong();
            let ready = matches!(layout, Some(Ok(_))) && !self.busy;
            let button = ui.add_enabled(ready, egui::Button::new(label).fill(ACCENT));
            let key = ready && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::P));
            if button.clicked() || key {
                if let Some(Ok(layout)) = layout {
                    self.start(layout.clone(), cx.shared.proxy.clone(), cx.window.id());
                }
            }
            if self.busy {
                ui.spinner();
            } else if let Some(Ok(layout)) = layout.filter(|_| self.failure.is_none()) {
                let count = layout.parts.len();
                ui.weak(format!("{count} {}", if count == 1 { t("page", "頁") } else { t("pages", "頁") }));
            }
        });
        let unsuitable = layout.and_then(Result::err);
        if let Some(reason) = self.failure.as_ref().or(unsuitable) {
            ui.colored_label(DANGER, reason);
        }
    }

    fn start(&mut self, layout: Layout, proxy: Proxy, window: WindowId) {
        let (Some(printer), Some(paper)) = (self.printer(), self.paper().cloned()) else { return };
        (self.busy, self.failure) = (true, None);
        let (image, title, copies, own) = (self.image.clone(), self.title.clone(), self.copies, self.own.clone());
        std::thread::spawn(move || {
            let result = pickpic_platform::print(&PrintJob {
                printer: &printer,
                paper: &paper,
                copies,
                title: &title,
                image: &image,
                layout: &layout,
                own: &own,
            });
            let result = result.map(|done| done.then_some(printer)).map_err(|e| format!("{e:#}"));
            let _ = proxy.send_event(Command::Printed(window, result));
        });
    }

    fn preview(&mut self, ui: &mut egui::Ui, layout: Option<&Layout>, cx: &mut Cx) {
        let Some(layout) = layout else { return };
        let count = layout.parts.len();
        self.page = self.page.min(count - 1);
        if count > 1 {
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() / 2.0 - 60.0).max(0.0));
                    if ui.add_enabled(self.page > 0, egui::Button::new("‹")).clicked() {
                        self.page -= 1;
                    }
                    ui.label(format!("{} / {count}", self.page + 1));
                    if ui.add_enabled(self.page + 1 < count, egui::Button::new("›")).clicked() {
                        self.page += 1;
                    }
                });
            });
        }
        let (area, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let (part, place) = &layout.parts[self.page];
        if self.shown != Some(*part) {
            let piece = output::crop(&self.image, part.x as u32, part.y as u32, part.w, part.h);
            cx.pictures.set(PART, Arc::new(shrink(piece, vec2(PREVIEW, PREVIEW))));
            self.shown = Some(*part);
        }
        // Large enough for any window.
        let paper = fit(vec2(layout.page.0, layout.page.1) * 100.0, area.shrink(8.0));
        let scale = paper.width() / layout.page.0;
        let painter = ui.painter();
        painter.rect_filled(paper.translate(vec2(2.0, 3.0)), 0.0, Color32::from_black_alpha(90));
        painter.rect_filled(paper, 0.0, Color32::WHITE);
        painter.rect_stroke(paper, 0.0, Stroke::new(1.0, Color32::from_gray(150)), StrokeKind::Outside);
        let min = pos2(paper.min.x + place.x * scale, paper.min.y + place.y * scale);
        let place = egui::Rect::from_min_size(min, vec2(place.w, place.h) * scale);
        painter.image(egui::TextureId::User(PART), place, FULL, Color32::WHITE);
    }
}

impl View for PrintWindow {
    fn title(&self) -> Option<String> {
        Some(format!("PickPic — {}", t("Print", "列印")))
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let away = |event: &Event| matches!(event, Event::Key { key: Key::Escape, pressed: true, .. });
        if ui.input(|i| i.events.iter().any(away)) && !egui::Popup::is_any_open(ui.ctx()) && !self.busy {
            cx.close = true;
        }
        self.questions(cx);
        let before = self.options.clone();
        let size = self.image.dimensions();
        let layout = self.paper().map(|paper| self.options.layout(size, paper.size).map_err(|e| format!("{e:#}")));
        let layout = layout.as_ref().map(Result::as_ref);
        let frame = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(12));
        egui::Panel::left("options").exact_size(WIDTH).resizable(false).frame(frame).show(ui, |ui| {
            egui::Panel::bottom("buttons").frame(egui::Frame::NONE).show_separator_line(false).show(ui, |ui| {
                self.buttons(ui, layout, cx);
            });
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.options(ui, cx));
        });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| self.preview(ui, layout.and_then(Result::ok), cx));
        if self.options != before {
            (self.failure, self.page) = (None, 0);
            let options = self.options.clone();
            cx.shared.send(Command::Change(Box::new(move |settings| settings.print = options)));
        }
    }
}
