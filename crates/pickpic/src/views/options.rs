//! Groups of settings, shared by the general settings and the workflows.

use super::field;
use crate::app::{Command, Proxy};
use crate::gui::DANGER;
use egui::{vec2, RichText};
use pickpic_core::config::{AfterCapture, Capture, Output, Record, RecordFormat, Settings, VideoCodec};
use pickpic_core::i18n::{fmt, tr, Msg};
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
                ui.label(tr(Msg::CommonImageEffects));
                effects(ui, &mut a.effects, false, presets, |_| {});
            });
        }
        ui.checkbox(&mut a.save_file, tr(Msg::OptionsSaveFile));
        ui.checkbox(&mut a.copy_image, tr(Msg::OptionsCopyImage));
    }
    let hint = tr(Msg::MainCopyFileHint);
    if ui.checkbox(&mut a.copy_file, tr(Msg::OptionsCopyFile)).on_hover_text(hint).changed() && a.copy_file {
        a.save_file = true;
    }
    if a.copy_file && !a.save_file && !recording {
        ui.colored_label(DANGER, tr(Msg::OptionsCopyFileNeedsSave));
    }
    ui.checkbox(&mut a.copy_path, tr(Msg::OptionsCopyPath));
    let copies = [a.copy_image && !recording, a.copy_file, a.copy_path];
    if copies.iter().filter(|on| **on).count() > 1 && (a.save_file || recording) {
        let last = if a.copy_path { tr(Msg::OptionsClipboardPath) } else { tr(Msg::OptionsClipboardFile) };
        ui.weak(fmt::options_clipboard_keeps(last));
    }
    if !recording {
        ui.checkbox(&mut a.open_editor, tr(Msg::OptionsOpenEditor));
        ui.checkbox(&mut a.pin, tr(Msg::OptionsPinScreen));
        ui.checkbox(&mut a.print, tr(Msg::CommonPrint));
        ui.checkbox(&mut a.read_text, tr(Msg::OptionsReadTextOcr));
    }
    for program in programs {
        let mut on = a.programs.contains(&program.name);
        if ui.checkbox(&mut on, fmt::options_run_program(&program.name)).changed() {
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
        ui.colored_label(DANGER, tr(Msg::OptionsProgramsNeedSave));
    }
    ui.checkbox(&mut a.upload, tr(Msg::OptionsUploadAndCopy));
    ui.add_enabled_ui(a.upload, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            let hint = tr(Msg::OptionsAskUploadHint);
            ui.checkbox(&mut a.ask_upload, tr(Msg::OptionsAskUpload)).on_hover_text(hint);
        });
    });
    if a.upload && !a.ask_upload && destination.is_empty() {
        ui.colored_label(DANGER, tr(Msg::UploadsNoDestination));
    }
    ui.checkbox(&mut a.notify, tr(Msg::OptionsNotify));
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
    let none = tr(Msg::OptionsNone);
    let missing = !chosen.is_empty() && !presets.iter().any(|preset| preset.name == *chosen);
    let shown = match (chosen.is_empty(), adjusted) {
        (true, false) => none.to_owned(),
        (true, true) => tr(Msg::OptionsOnlyHere).to_owned(),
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
    ui.checkbox(&mut c.include_cursor, tr(Msg::OptionsIncludeCursor));
    let quick = tr(Msg::OptionsQuickSelect);
    let hint = tr(Msg::OptionsQuickSelectHint);
    ui.checkbox(&mut c.quick_select, quick).on_hover_text(hint);
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.detect_windows, tr(Msg::OptionsDetectWindows));
        let hint = tr(Msg::OptionsDetectPartsHint);
        let parts = egui::Checkbox::new(&mut c.detect_parts, tr(Msg::OptionsDetectParts));
        ui.add_enabled(c.detect_windows, parts).on_hover_text(hint);
    });
    ui.checkbox(&mut c.show_magnifier, tr(Msg::OptionsShowMagnifier));
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut c.delay_seconds).range(0..=60));
        ui.label(tr(Msg::OptionsDelaySeconds));
    });
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut c.scroll_delay_ms).range(50..=5000).speed(10));
        ui.label(tr(Msg::OptionsScrollDelayMs));
    });
    let top = tr(Msg::OptionsScrollFromTop);
    ui.checkbox(&mut c.scroll_from_top, top);
}

pub fn record(ui: &mut egui::Ui, r: &mut Record) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut r.format, RecordFormat::Gif, "GIF");
        ui.selectable_value(&mut r.format, RecordFormat::Mp4, "MP4");
        ui.add_space(12.0);
        ui.add(egui::DragValue::new(&mut r.fps).range(1..=60));
        ui.label(tr(Msg::OptionsFps));
        ui.add_space(12.0);
        ui.checkbox(&mut r.include_cursor, tr(Msg::OptionsMousePointer));
    });
    ui.horizontal(|ui| {
        ui.label(tr(Msg::OptionsCountdown));
        ui.add(egui::DragValue::new(&mut r.countdown_seconds).range(0..=60));
        ui.label(tr(Msg::OptionsSeconds));
        ui.add_space(12.0);
        ui.label(tr(Msg::OptionsStopAfter));
        ui.add(egui::DragValue::new(&mut r.limit_seconds).range(0..=86400));
        ui.label(tr(Msg::OptionsStopAfterSuffix));
    });
    ui.horizontal(|ui| {
        ui.label(tr(Msg::OptionsSound));
        if r.format == RecordFormat::Gif {
            ui.weak(tr(Msg::OptionsGifNoSound));
        } else {
            ui.checkbox(&mut r.system_sound, tr(Msg::OptionsSystemAudio));
            ui.checkbox(&mut r.microphone, tr(Msg::OptionsMicrophone));
        }
    });
    if r.format == RecordFormat::Mp4 {
        ui.horizontal(|ui| {
            ui.label(tr(Msg::OptionsVideoCodec));
            for (codec, name, hint) in [
                (VideoCodec::H264, "H.264", tr(Msg::OptionsCodecH264Hint)),
                (VideoCodec::H265, "H.265", tr(Msg::OptionsCodecH265Hint)),
                (VideoCodec::Vp9, "VP9", tr(Msg::OptionsCodecVp9Hint)),
            ] {
                ui.selectable_value(&mut r.codec, codec, name).on_hover_text(hint);
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr(Msg::OptionsFfmpeg));
            let hint = tr(Msg::OptionsFoundAutomatically);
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
        if ui.button(tr(Msg::OptionsChange)).clicked() {
            let proxy = proxy.clone();
            std::thread::spawn(move || {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    let _ = proxy.send_event(Command::Change(Box::new(move |s| choose(s, dir))));
                }
            });
        }
        if output.directory.is_some() && ui.button(tr(Msg::OptionsUseDefault)).clicked() {
            output.directory = None;
        }
    });
    field(ui, tr(Msg::OptionsSubfolder), &mut output.subfolder);
}

/// `next` is the number the next file gets.
pub fn file_name(ui: &mut egui::Ui, output: &mut Output, zone: Zone, next: u64) {
    field(ui, tr(Msg::OptionsPattern), &mut output.file_name);
    let id = ui.scope_id().with("preview");
    let ctx = naming::Context {
        window_title: tr(Msg::CommonWindowTitle).into(),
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
    ui.collapsing(tr(Msg::OptionsAvailablePlaceholders), |ui| {
        egui::Grid::new("tokens").num_columns(4).spacing(vec2(18.0, 4.0)).show(ui, |ui| {
            for pair in naming::TOKENS.chunks(2) {
                for (token, description) in pair {
                    if ui.link(RichText::new(*token).monospace()).clicked() {
                        output.file_name.push_str(token);
                    }
                    ui.label(tr(*description));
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
            let hint = tr(Msg::OptionsJpegLargeHint);
            ui.checkbox(&mut output.jpeg_if_large, tr(Msg::OptionsJpegLargerPrefix)).on_hover_text(hint);
            let size = egui::DragValue::new(&mut output.large_kb).range(1..=Output::LARGEST_KB).speed(10).suffix(" KB");
            ui.add_enabled(output.jpeg_if_large, size);
            ui.label(tr(Msg::OptionsJpegLargerSuffix));
        });
    });
}

pub fn thumbnail(ui: &mut egui::Ui, output: &mut Output) {
    ui.horizontal(|ui| {
        let hint = tr(Msg::OptionsThumbnailHint);
        ui.checkbox(&mut output.thumbnail, tr(Msg::OptionsSaveThumbnail)).on_hover_text(hint);
        ui.add_enabled_ui(output.thumbnail, |ui| {
            let limits = [
                (tr(Msg::OptionsWidthUpTo), &mut output.thumbnail_width),
                (tr(Msg::OptionsHeightUpTo), &mut output.thumbnail_height),
            ];
            for (label, limit) in limits {
                ui.label(label);
                ui.add(egui::DragValue::new(limit).range(0..=10_000).suffix(" px"));
            }
            ui.weak(tr(Msg::OptionsZeroForNoLimit));
        });
    });
}

pub fn compression(ui: &mut egui::Ui, c: &mut Compression) {
    egui::Grid::new("compression").num_columns(2).spacing(vec2(18.0, 8.0)).show(ui, |ui| {
        ui.strong("JPEG");
        ui.horizontal(|ui| {
            ui.label(tr(Msg::OptionsQuality));
            ui.add(egui::Slider::new(&mut c.jpeg_quality, 1..=100));
            let hint = tr(Msg::OptionsProgressiveHint);
            ui.checkbox(&mut c.jpeg_progressive, tr(Msg::OptionsProgressive)).on_hover_text(hint);
        });
        ui.end_row();
        ui.label("");
        ui.horizontal(|ui| {
            ui.label(tr(Msg::OptionsColorDetail));
            for (chroma, name) in [
                (Chroma::Full, tr(Msg::OptionsChromaFull)),
                (Chroma::Half, tr(Msg::OptionsChromaHalf)),
                (Chroma::Quarter, tr(Msg::OptionsChromaQuarter)),
            ] {
                ui.selectable_value(&mut c.jpeg_chroma, chroma, name);
            }
        });
        ui.end_row();
        ui.strong("WebP");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut c.webp_lossless, true, tr(Msg::OptionsLossless));
            ui.selectable_value(&mut c.webp_lossless, false, tr(Msg::OptionsLossy));
            ui.add_enabled_ui(!c.webp_lossless, |ui| {
                ui.label(tr(Msg::OptionsQuality));
                ui.add(egui::Slider::new(&mut c.webp_quality, 1..=100));
            });
        });
        ui.end_row();
    });
    ui.weak(tr(Msg::OptionsCompressionNote));
}
