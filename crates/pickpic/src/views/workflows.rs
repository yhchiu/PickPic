//! The page that defines workflows, and the buttons that start them.

use super::{card, heading, name_field, options, remove_button};
use crate::app::{Command, Shared};
use crate::gui::DANGER;
use egui::vec2;
use pickpic_core::config::{Action, Output, Settings, Trigger, Workflow};
use pickpic_core::i18n::{tr, Msg};
use pickpic_platform::Session;

/// What to enter in a terminal or the keyboard settings of the desktop.
pub fn command(name: &str) -> String {
    format!("pickpic workflow \"{name}\"")
}

pub fn buttons(ui: &mut egui::Ui, shared: &Shared) {
    if shared.settings.workflows.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.weak(tr(Msg::MainPageWorkflows));
        for workflow in &shared.settings.workflows {
            run_button(ui, shared, workflow, &workflow.name);
        }
    });
    ui.add_space(8.0);
}

fn run_button(ui: &mut egui::Ui, shared: &Shared, workflow: &Workflow, label: &str) {
    let button = egui::Button::new(label);
    let missing = shared.supports(workflow.action).err();
    let response = ui.add_enabled(missing.is_none(), button);
    let hint = format!("{}  {}", workflow.action.label(), workflow.hotkey);
    let response = response.on_hover_text(hint.trim_end());
    if response.on_disabled_hover_text(missing.unwrap_or_default()).clicked() {
        shared.send(Command::Run(Trigger::Workflow(workflow.name.clone())));
    }
}

pub fn page(ui: &mut egui::Ui, shared: &mut Shared) {
    heading(ui, tr(Msg::MainPageWorkflows));
    ui.label(tr(Msg::WorkflowsIntro));
    ui.add_space(6.0);
    // Taken out, so the general settings stay readable beside them.
    let mut workflows = std::mem::take(&mut shared.settings.workflows);
    let names: Vec<String> = workflows.iter().map(|w| w.name.clone()).collect();
    let mut removed = None;
    for (index, workflow) in workflows.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            card(ui, &names[index], |ui| {
                if general_part(ui, shared, workflow, &names) {
                    removed = Some(index);
                }
                ui.add_space(4.0);
                own_settings(ui, shared, workflow);
            });
        });
        ui.add_space(6.0);
    }
    // Auto capture may refer to one of them.
    let used = names.iter().position(|name| *name == shared.settings.auto_capture.workflow);
    if let Some(index) = used {
        let name = if removed == used { String::new() } else { workflows[index].name.clone() };
        shared.settings.auto_capture.workflow = name;
    }
    if let Some(index) = removed {
        workflows.remove(index);
        shared.send(Command::ApplyHotkeys);
    }
    shared.settings.workflows = workflows;
    if ui.button(tr(Msg::WorkflowsAdd)).clicked() {
        let taken = |s: &Settings, name: &str| s.workflow(name).is_some();
        let name = shared.settings.free_name(tr(Msg::WorkflowsDefaultName), taken);
        let after_capture = Some(shared.settings.after_capture.clone());
        shared.settings.workflows.push(Workflow { name, after_capture, ..Workflow::default() });
    }
}

/// Returns whether to remove the workflow.
fn general_part(ui: &mut egui::Ui, shared: &Shared, workflow: &mut Workflow, names: &[String]) -> bool {
    let mut remove = false;
    egui::Grid::new("workflow").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
        ui.label(tr(Msg::CommonName));
        ui.horizontal(|ui| {
            let taken = |name: &str| names.iter().any(|n| n == name);
            if let Some(name) = name_field(ui, "name", &workflow.name, taken) {
                workflow.name = name;
                shared.send(Command::ApplyHotkeys);
            }
            ui.add_space(20.0);
            run_button(ui, shared, workflow, tr(Msg::CommonStart));
            remove = remove_button(ui, "remove");
        });
        ui.end_row();
        ui.label(tr(Msg::WorkflowsAction));
        let chosen = &mut workflow.action;
        egui::ComboBox::from_id_salt("action").width(200.0).height(400.0).selected_text(chosen.label()).show_ui(
            ui,
            |ui| {
                for action in Action::starting() {
                    ui.selectable_value(chosen, action, action.label());
                }
            },
        );
        ui.end_row();
        if shared.session == Session::Wayland {
            ui.label(tr(Msg::WorkflowsCommand));
            ui.monospace(command(&workflow.name));
        } else {
            ui.label(tr(Msg::WorkflowsHotkey));
            ui.horizontal(|ui| {
                let field = egui::TextEdit::singleline(&mut workflow.hotkey).hint_text(tr(Msg::HotkeysNone));
                if ui.add(field.desired_width(200.0)).lost_focus() {
                    shared.send(Command::ApplyHotkeys);
                }
                if let Some(error) = shared.hotkey_errors.get(&Trigger::Workflow(workflow.name.clone())) {
                    ui.colored_label(DANGER, error);
                }
            });
        }
        ui.end_row();
    });
    remove
}

fn own_settings(ui: &mut egui::Ui, shared: &Shared, workflow: &mut Workflow) {
    let general = &shared.settings;
    let recording = workflow.action == Action::Record;
    // The others leave no file behind.
    let files = !matches!(
        workflow.action,
        Action::ColorPicker | Action::ScanQr | Action::ReadText | Action::PinRegion | Action::Ruler
    );
    let names = [
        tr(Msg::MainAfterCapture),
        tr(Msg::MainOptions),
        tr(Msg::MainPageSaving),
        tr(Msg::MainRecording),
        tr(Msg::WorkflowsDestination),
    ];
    let mut added = [false; 5];
    ui.horizontal_wrapped(|ui| {
        ui.label(tr(Msg::WorkflowsOwnSettings));
        added[0] = toggle(ui, files, &mut workflow.after_capture, &general.after_capture, names[0]);
        added[1] = toggle(ui, !recording, &mut workflow.capture, &general.capture, names[1]);
        let output = Output { counter: 0, ..general.output.clone() };
        added[2] = toggle(ui, files, &mut workflow.output, &output, names[2]);
        added[3] = toggle(ui, recording, &mut workflow.record, &general.record, names[3]);
        added[4] = toggle(ui, files, &mut workflow.destination, &general.upload.destination, names[4]);
    });
    // Opens by itself when it has just been added.
    let part = |index: usize| egui::CollapsingHeader::new(names[index]).open(added[index].then_some(true));
    if let Some(tasks) = &mut workflow.after_capture {
        let destination = workflow.destination.as_ref().unwrap_or(&general.upload.destination);
        part(0).show(ui, |ui| {
            options::after_capture(ui, tasks, recording, &general.effects, &general.programs, destination);
        });
    }
    if let Some(capture) = &mut workflow.capture {
        part(1).show(ui, |ui| options::capture(ui, capture));
    }
    if let Some(output) = &mut workflow.output {
        let name = workflow.name.clone();
        let choose = move |s: &mut Settings, dir| {
            let workflow = s.workflows.iter_mut().find(|w| w.name == name);
            if let Some(output) = workflow.and_then(|w| w.output.as_mut()) {
                output.directory = Some(dir);
            }
        };
        part(2).show(ui, |ui| {
            options::location(ui, output, &shared.paths.pictures, &shared.proxy, choose);
            options::file_name(ui, output, general.general.zone(), general.output.counter + 1);
            if !recording {
                options::format(ui, output);
                options::thumbnail(ui, output);
                ui.collapsing(tr(Msg::MainCompression), |ui| options::compression(ui, &mut output.compression));
            }
        });
    }
    if let Some(record) = &mut workflow.record {
        part(3).show(ui, |ui| options::record(ui, record));
    }
    if let Some(chosen) = &mut workflow.destination {
        part(4).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(chosen, String::new(), tr(Msg::MainDestinationNone));
                ui.selectable_value(chosen, "Imgur".to_owned(), "Imgur");
                for server in &shared.settings.servers {
                    ui.selectable_value(chosen, server.name.clone(), &server.name);
                }
                for (_, uploader) in &shared.uploaders {
                    ui.selectable_value(chosen, uploader.name.clone(), &uploader.name);
                }
            });
        });
    }
}

/// Switches between following the general settings and a copy of them. Returns
/// whether the copy was just made.
fn toggle<T: Clone>(ui: &mut egui::Ui, relevant: bool, own: &mut Option<T>, general: &T, label: &str) -> bool {
    let mut on = own.is_some();
    if (relevant || on) && ui.checkbox(&mut on, label).changed() {
        *own = on.then(|| general.clone());
        return on;
    }
    false
}
