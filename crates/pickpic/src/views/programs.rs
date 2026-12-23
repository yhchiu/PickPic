//! External programs: the page that defines them and the list to pick from.

use super::{card, heading, name_field, remove_button};
use crate::app::{Command, Proxy, Shared};
use egui::vec2;
use pickpic_core::config::{AfterCapture, Settings};
use pickpic_core::i18n::t;
use pickpic_core::program::Program;

const WIDTH: f32 = 380.0;

/// Applied once the list is no longer borrowed.
type Change = Box<dyn FnOnce(&mut Settings)>;

/// Belongs to the after-capture tasks.
pub fn choice(ui: &mut egui::Ui, tasks: &mut AfterCapture, programs: &[Program]) {
    for program in programs {
        let mut on = tasks.programs.contains(&program.name);
        let label = format!("{} {}", t("Run", "執行"), program.name);
        if ui.checkbox(&mut on, label).changed() {
            if on {
                tasks.programs.push(program.name.clone());
                // They work on the file.
                tasks.save_file = true;
            } else {
                tasks.programs.retain(|name| *name != program.name);
            }
        }
    }
}

pub fn page(ui: &mut egui::Ui, shared: &mut Shared) {
    heading(ui, t("External programs", "外部程式"));
    ui.label(t(
        "Programs to run on a saved capture, for example to compress it or to add a watermark. Switch them on under “After a capture”. They run in this order; if one fails, the rest is skipped and nothing is uploaded.",
        "對存好的圖片執行其他程式，例如壓縮或加浮水印。請在「擷取之後」勾選要執行的程式。會依下列順序執行；任何一個失敗就會停止，也不會上傳。",
    ));
    ui.add_space(6.0);
    let mut change: Option<Change> = None;
    let names: Vec<String> = shared.settings.programs.iter().map(|p| p.name.clone()).collect();
    for (index, program) in shared.settings.programs.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            card(ui, &names[index], |ui| {
                egui::Grid::new("program").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
                    ui.label(t("Name", "名稱"));
                    ui.horizontal(|ui| {
                        let taken = |name: &str| names.iter().any(|n| n == name);
                        if let Some(name) = name_field(ui, "name", &program.name, taken) {
                            change = Some(Box::new(move |s| s.rename_program(index, name)));
                        }
                        ui.add_space(20.0);
                        let earlier = egui::Button::new(t("Run earlier", "提前執行"));
                        if ui.add_enabled(index > 0, earlier).clicked() {
                            change = Some(Box::new(move |s| s.programs.swap(index - 1, index)));
                        }
                        if remove_button(ui, "remove") {
                            change = Some(Box::new(move |s| s.remove_program(index)));
                        }
                    });
                    ui.end_row();
                    ui.label(t("Program", "程式"));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut program.path).desired_width(WIDTH));
                        if ui.button(t("Browse…", "瀏覽…")).clicked() {
                            browse(shared.proxy.clone(), program.name.clone());
                        }
                    });
                    ui.end_row();
                    ui.label(t("Arguments", "參數"));
                    ui.add(egui::TextEdit::singleline(&mut program.arguments).desired_width(WIDTH));
                    ui.end_row();
                    if program.arguments.contains("$output") {
                        ui.label(t("Output extension", "輸出副檔名"));
                        let edit = egui::TextEdit::singleline(&mut program.output_extension);
                        ui.add(edit.hint_text(t("same", "相同")).desired_width(60.0));
                        ui.end_row();
                    }
                });
                ui.weak(t(
                    "$input is the capture. $output is a new file beside it, which later steps use instead.",
                    "$input 是擷取的檔案；$output 是同資料夾的新檔案，後續步驟會改用它。",
                ));
                let label = t("Wait until it finishes before the next step", "等它結束再進行下一步");
                let hint = t(
                    "Needed if the program changes the file. Switch it off for programs with a window.",
                    "程式會修改檔案時必須勾選；若只是用有視窗的程式開啟檔案，請取消勾選。",
                );
                ui.checkbox(&mut program.wait, label).on_hover_text(hint);
            });
        });
        ui.add_space(6.0);
    }
    if ui.button(t("Add a program", "新增程式")).clicked() {
        change = Some(Box::new(|s| {
            let name = s.free_name(t("Program", "程式"), |s, name| s.programs.iter().any(|p| p.name == name));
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
