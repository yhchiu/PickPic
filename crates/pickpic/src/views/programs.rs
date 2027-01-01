//! The page that defines external programs.

use super::{card, heading, name_field, remove_button};
use crate::app::{Command, Proxy, Shared};
use egui::vec2;
use pickpic_core::config::Settings;
use pickpic_core::i18n::{tr, Msg};
use pickpic_core::program::Program;

const WIDTH: f32 = 380.0;

/// Applied once the list is no longer borrowed.
type Change = Box<dyn FnOnce(&mut Settings)>;

pub fn page(ui: &mut egui::Ui, shared: &mut Shared) {
    heading(ui, tr(Msg::ProgramsTitle));
    ui.label(tr(Msg::ProgramsIntro));
    ui.add_space(6.0);
    let mut change: Option<Change> = None;
    let names: Vec<String> = shared.settings.programs.iter().map(|p| p.name.clone()).collect();
    for (index, program) in shared.settings.programs.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            card(ui, &names[index], |ui| {
                egui::Grid::new("program").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
                    ui.label(tr(Msg::CommonName));
                    ui.horizontal(|ui| {
                        let taken = |name: &str| names.iter().any(|n| n == name);
                        if let Some(name) = name_field(ui, "name", &program.name, taken) {
                            change = Some(Box::new(move |s| s.rename_program(index, name)));
                        }
                        ui.add_space(20.0);
                        let earlier = egui::Button::new(tr(Msg::ProgramsRunEarlier));
                        if ui.add_enabled(index > 0, earlier).clicked() {
                            change = Some(Box::new(move |s| s.programs.swap(index - 1, index)));
                        }
                        if remove_button(ui, "remove") {
                            change = Some(Box::new(move |s| s.remove_program(index)));
                        }
                    });
                    ui.end_row();
                    ui.label(tr(Msg::ProgramsProgram));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut program.path).desired_width(WIDTH));
                        if ui.button(tr(Msg::CommonBrowse)).clicked() {
                            browse(shared.proxy.clone(), program.name.clone());
                        }
                    });
                    ui.end_row();
                    ui.label(tr(Msg::ProgramsArguments));
                    ui.add(egui::TextEdit::singleline(&mut program.arguments).desired_width(WIDTH));
                    ui.end_row();
                    if program.arguments.contains("$output") {
                        ui.label(tr(Msg::ProgramsOutputExt));
                        let edit = egui::TextEdit::singleline(&mut program.output_extension);
                        ui.add(edit.hint_text(tr(Msg::ProgramsSame)).desired_width(60.0));
                        ui.end_row();
                    }
                });
                ui.weak(tr(Msg::ProgramsVarsHint));
                let label = tr(Msg::ProgramsWait);
                let hint = tr(Msg::ProgramsWaitHint);
                ui.checkbox(&mut program.wait, label).on_hover_text(hint);
            });
        });
        ui.add_space(6.0);
    }
    if ui.button(tr(Msg::ProgramsAdd)).clicked() {
        change = Some(Box::new(|s| {
            let name = s.free_name(tr(Msg::ProgramsProgram), |s, name| s.programs.iter().any(|p| p.name == name));
            s.programs.push(Program { name, ..Program::default() });
        }));
    }
    if let Some(change) = change {
        change(&mut shared.settings);
    }
}

fn browse(proxy: Proxy, name: String) {
    std::thread::spawn(move || {
        let Some(file) = rfd::FileDialog::new().pick_file() else { return };
        let change = move |s: &mut Settings| {
            if let Some(program) = s.programs.iter_mut().find(|p| p.name == name) {
                program.path = file.display().to_string();
            }
        };
        let _ = proxy.send_event(Command::Change(Box::new(change)));
    });
}
