//! The clipboard lives on its own thread: converting a large screenshot takes
//! long enough to stall the interface, and on X11 the owner has to stay around
//! to serve other programs.

use pickpic_core::RgbaImage;
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;

enum Job {
    Text(String),
    Image(Arc<RgbaImage>),
    Files(Vec<PathBuf>),
    Read(Box<dyn FnOnce(Found) + Send>),
}

/// What is there, in every form that is of use. Programs often offer several.
#[derive(Default)]
pub struct Found {
    pub files: Vec<PathBuf>,
    pub image: Option<RgbaImage>,
    pub text: Option<String>,
}

impl Found {
    fn read(clipboard: &mut arboard::Clipboard) -> Self {
        let image = clipboard
            .get_image()
            .ok()
            .and_then(|image| RgbaImage::from_raw(image.width as u32, image.height as u32, image.bytes.into_owned()));
        Self { files: clipboard.get().file_list().unwrap_or_default(), image, text: clipboard.get_text().ok() }
    }
}

pub struct Clipboard(Sender<Job>);

impl Clipboard {
    pub fn start() -> Self {
        let (sender, receiver) = channel::<Job>();
        let run = move || {
            let mut clipboard = None;
            for job in receiver {
                if clipboard.is_none() {
                    clipboard = arboard::Clipboard::new().map_err(|e| log::error!("no clipboard: {e}")).ok();
                }
                let job = match job {
                    Job::Read(answer) => {
                        answer(clipboard.as_mut().map(Found::read).unwrap_or_default());
                        continue;
                    }
                    job => job,
                };
                let Some(clipboard) = &mut clipboard else { continue };
                let set = |clipboard: &mut arboard::Clipboard| -> anyhow::Result<()> {
                    match &job {
                        Job::Text(text) => clipboard.set_text(text.clone())?,
                        Job::Image(image) => clipboard.set_image(arboard::ImageData {
                            width: image.width() as usize,
                            height: image.height() as usize,
                            bytes: Cow::Borrowed(image.as_raw()),
                        })?,
                        Job::Files(files) => pickpic_platform::copy_files(files)?,
                        Job::Read(_) => {}
                    }
                    Ok(())
                };
                // On Windows another program may be holding the clipboard open.
                let mut result = set(clipboard);
                for _ in 0..5 {
                    if result.is_ok() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    result = set(clipboard);
                }
                if let Err(e) = result {
                    log::error!("cannot set the clipboard: {e:#}");
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("clipboard".into()).spawn(run) {
            log::error!("cannot start the clipboard thread: {e}");
        }
        Self(sender)
    }

    pub fn set_text(&self, text: impl Into<String>) {
        let _ = self.0.send(Job::Text(for_system(text.into())));
    }

    pub fn set_image(&self, image: Arc<RgbaImage>) {
        let _ = self.0.send(Job::Image(image));
    }

    /// The files themselves, so that they can be pasted into a folder.
    pub fn set_files(&self, files: Vec<PathBuf>) {
        let _ = self.0.send(Job::Files(files));
    }

    /// Answers on another thread, as the program that owns the content may be slow.
    pub fn read(&self, answer: impl FnOnce(Found) + Send + 'static) {
        let _ = self.0.send(Job::Read(Box::new(answer)));
    }
}

/// Notepad in Windows 7 puts lines that end otherwise into a single one.
pub fn for_system(text: String) -> String {
    if cfg!(windows) {
        with_carriage_returns(&text)
    } else {
        text
    }
}

fn with_carriage_returns(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_line_ends_the_windows_way() {
        assert_eq!(super::with_carriage_returns("a\nb\r\n\nc"), "a\r\nb\r\n\r\nc");
    }
}
