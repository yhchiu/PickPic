//! Reading the text in pictures, with the models that come with the program.

use crate::app::{Command, Proxy};
use anyhow::{Context as _, Result};
use pickpic_core::i18n::t;
use pickpic_core::ocr::{self, Progress, Reader};
use pickpic_core::{output, RgbaImage};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use winit::window::WindowId;

/// They lie beside the program, or where Debian keeps such files.
fn models() -> Result<PathBuf> {
    let program = std::env::current_exe()?;
    let beside = program.parent().context("the program is in no folder")?;
    let folders = [
        std::env::var_os("PICKPIC_MODELS").map(PathBuf::from),
        Some(beside.join("models")),
        Some(beside.join("../share/pickpic/models")),
    ];
    let found = folders.into_iter().flatten().find(|folder| ocr::FILES.iter().all(|file| folder.join(file).is_file()));
    found.with_context(|| {
        let missing =
            t("Reading text needs the folder “models” beside the program", "辨識文字需要程式旁的 models 資料夾");
        format!("{missing}: {}", beside.join("models").display())
    })
}

/// Empty if there is none.
pub fn read(picture: &RgbaImage, progress: &Progress) -> Result<String> {
    let begun = std::time::Instant::now();
    let found = Reader::load(&models()?)?.read(picture, progress)?;
    log::debug!("read {} piece(s) of text in {} ms", found.len(), begun.elapsed().as_millis());
    Ok(ocr::compose(found))
}

/// Reads without waiting for it; answers with [`Command::TextRead`].
pub fn start(picture: Arc<RgbaImage>, progress: Arc<Progress>, window: Option<WindowId>, copy: bool, proxy: Proxy) {
    std::thread::spawn(move || {
        let text = read(&picture, &progress);
        let _ = proxy.send_event(Command::TextRead(window, copy, text));
    });
}

/// Prints the text in a file.
pub fn print(path: &Path) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let picture = output::decode(&bytes).with_context(|| path.display().to_string())?;
    println!("{}", read(&picture, &Progress::default())?);
    Ok(())
}
