//! Reading the text in pictures, with models that may have to be added first.

use crate::app::{Command, Proxy};
use anyhow::{Context as _, Result};
use pickpic_core::i18n::t;
use pickpic_core::ocr::{self, Progress, Reader};
use pickpic_core::{output, RgbaImage};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use winit::window::WindowId;

/// They lie beside the program, or where Debian keeps such files. Without them, the
/// error explains how to get them.
pub fn models() -> Result<PathBuf> {
    let program = std::env::current_exe()?;
    let beside = program.parent().context("the program is in no folder")?;
    let folders = [
        std::env::var_os("PICKPIC_MODELS").map(PathBuf::from),
        Some(beside.join("models")),
        Some(beside.join("../share/pickpic/models")),
    ];
    let found = folders.into_iter().flatten().find(|folder| ocr::FILES.iter().all(|file| folder.join(file).is_file()));
    found.with_context(|| how_to_get_models(beside))
}

fn how_to_get_models(beside: &Path) -> String {
    let version = env!("CARGO_PKG_VERSION");
    // Only the Debian package puts the program there.
    if beside == Path::new("/usr/bin") {
        return t(
            "Reading text needs the package pickpic-ocr-models, which is not installed. Download {file} from where \
             you got PickPic, then run: sudo apt install ./{file}",
            "辨識文字需要套件 pickpic-ocr-models，目前還沒有安裝。請到下載 PickPic 的地方取得 {file}，\
             再執行：sudo apt install ./{file}",
        )
        .replace("{file}", &format!("pickpic-ocr-models_{version}_all.deb"));
    }
    t(
        "Reading text needs models that are not here yet. Download {file} from where you got PickPic, unpack it, \
         and put the folder “models” into {folder}",
        "辨識文字需要模型檔，目前還沒有。請到下載 PickPic 的地方取得 {file}，解壓縮後把 models 資料夾放進 {folder}",
    )
    .replace("{file}", &format!("pickpic-{version}-models.zip"))
    .replace("{folder}", &beside.display().to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_models_are_explained_for_each_kind_of_package() {
        let version = env!("CARGO_PKG_VERSION");
        let debian = how_to_get_models(Path::new("/usr/bin"));
        assert!(debian.contains(&format!("./pickpic-ocr-models_{version}_all.deb")), "{debian}");
        let unpacked = how_to_get_models(Path::new("/opt/pickpic"));
        assert!(unpacked.contains(&format!("pickpic-{version}-models.zip")), "{unpacked}");
        assert!(unpacked.contains("/opt/pickpic"), "{unpacked}");
    }
}
