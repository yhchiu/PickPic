//! Uploads in progress: in the corner of the screen, and below the pages of the
//! main window.

use super::bar;
use crate::app::auto::spoken;
use crate::app::uploads::Transfer;
use crate::app::{Command, Shared};
use crate::gui::{Cx, View, ACCENT};
use egui::text::LayoutJob;
use egui::{Align, FontId, Label, Layout, RichText, StrokeKind, TextFormat};
use pickpic_core::i18n::{fmt, tr, Msg};
use pickpic_core::transfer::{amount, part_of, Stage};
use std::time::{Duration, Instant};

/// More are only counted.
const SHOWN: usize = 4;
const WIDTH: f64 = 340.0;
const HEADER: f64 = 38.0;
const ROW: f64 = 65.0;
const FOOTER: f64 = 22.0;

/// The one in the corner. Closing it only hides it.
pub struct Transfers;

impl Transfers {
    pub fn size(count: usize) -> (f64, f64) {
        (WIDTH, HEADER + ROW * count.min(SHOWN) as f64 + if count > SHOWN { FOOTER } else { 0.0 })
    }
}

fn title(count: usize) -> String {
    let title = tr(Msg::TransfersUploading);
    if count > 1 {
        format!("{title} ({count})")
    } else {
        title.to_owned()
    }
}

fn status(transfer: &mut Transfer) -> String {
    let progress = &transfer.progress;
    if progress.is_stopped() {
        return tr(Msg::TransfersCancelling).to_owned();
    }
    let place = &transfer.destination;
    match progress.stage() {
        Stage::Connecting => fmt::transfers_connecting(place),
        Stage::Waiting => fmt::transfers_waiting(place),
        Stage::Sending => {
            let (sent, size) = (progress.sent(), progress.size());
            transfer.pace.update(Instant::now(), sent);
            let mut text = format!("{} % · {}", sent * 100 / size, part_of(sent, size));
            if let Some(speed) = transfer.pace.speed() {
                text += &format!(" · {}/s", amount(speed as u64));
            }
            if let Some(seconds) = transfer.pace.remaining(size - sent) {
                text += &format!(" · {}", fmt::transfers_remaining(spoken(seconds)));
            }
            text
        }
    }
}

/// Returns whether it should be cancelled.
fn row(ui: &mut egui::Ui, transfer: &mut Transfer) -> bool {
    let mut cancelled = false;
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = egui::Button::new(tr(Msg::CommonCancel)).small();
            cancelled = ui.add_enabled(!transfer.progress.is_stopped(), button).clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let part = |color| TextFormat::simple(FontId::proportional(13.0), color);
                let mut name = LayoutJob::default();
                name.append(&transfer.name, 0.0, part(ui.visuals().strong_text_color()));
                name.append(&format!("  →  {}", transfer.destination), 0.0, part(ui.visuals().weak_text_color()));
                ui.add(Label::new(name).truncate().selectable(false));
            });
        });
    });
    let (sent, size) = (transfer.progress.sent(), transfer.progress.size().max(1));
    let color = if transfer.progress.is_stopped() { ui.visuals().weak_text_color() } else { ACCENT };
    bar(ui, ui.available_width(), (sent as f64 / size as f64) as f32, color);
    ui.add(Label::new(RichText::new(status(transfer)).small()).truncate().selectable(false));
    cancelled
}

fn rows(ui: &mut egui::Ui, shared: &mut Shared, limit: usize) {
    let mut cancelled = None;
    for transfer in shared.transfers.iter_mut().filter(|transfer| !transfer.quiet).take(limit) {
        let id = transfer.id;
        ui.push_id(id, |ui| {
            if row(ui, transfer) {
                cancelled = Some(id);
            }
        });
        ui.add_space(6.0);
    }
    if let Some(id) = cancelled {
        shared.send(Command::CancelUpload(id));
    }
}

/// Below every page of the main window, while there are any.
pub fn strip(ui: &mut egui::Ui, shared: &mut Shared) {
    let count = shared.watched();
    if count == 0 {
        return;
    }
    let frame = egui::Frame::NONE.fill(ui.visuals().faint_bg_color).inner_margin(egui::Margin::symmetric(20, 8));
    let height = HEADER + ROW * count.min(3) as f64;
    egui::Panel::bottom("transfers").exact_size(height as f32).resizable(false).frame(frame).show(ui, |ui| {
        ui.label(RichText::new(title(count)).strong());
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| rows(ui, shared, usize::MAX));
    });
    ui.ctx().request_repaint_after(Duration::from_millis(250));
}

impl View for Transfers {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let (area, count) = (ui.ctx().content_rect(), cx.shared.watched());
        let painter = ui.painter();
        painter.rect_filled(area, 0.0, ui.visuals().window_fill);
        painter.rect_stroke(area, 0.0, ui.visuals().window_stroke, StrokeKind::Inside);
        painter.rect_filled(area.with_max_x(area.left() + 4.0), 0.0, ACCENT);
        let inner = egui::Rect::from_min_max(area.min + egui::vec2(18.0, 8.0), area.max - egui::vec2(14.0, 0.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.horizontal(|ui| {
                ui.add(Label::new(RichText::new(title(count)).strong()).selectable(false));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let hint = tr(Msg::TransfersHideHint);
                    cx.close = ui.small_button(tr(Msg::TransfersHide)).on_hover_text(hint).clicked();
                });
            });
            rows(ui, cx.shared, SHOWN);
            if count > SHOWN {
                ui.weak(RichText::new(fmt::transfers_more_files(count - SHOWN)).small());
            }
        });
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}
