//! The clipboard lives on its own thread: converting a large screenshot takes
//! long enough to stall the interface, and on X11 the owner has to stay around
//! to serve other programs.

use pickpic_core::RgbaImage;
use std::borrow::Cow;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;

enum Content {
    Text(String),
    Image(Arc<RgbaImage>),
}

pub struct Clipboard(Sender<Content>);

impl Clipboard {
    pub fn start() -> Self {
        let (sender, receiver) = channel::<Content>();
        let run = move || {
            let mut clipboard = None;
            for content in receiver {
                if clipboard.is_none() {
                    clipboard = arboard::Clipboard::new().map_err(|e| log::error!("no clipboard: {e}")).ok();
                }
                let Some(clipboard) = &mut clipboard else { continue };
                let set = |clipboard: &mut arboard::Clipboard| match &content {
                    Content::Text(text) => clipboard.set_text(text.clone()),
                    Content::Image(image) => clipboard.set_image(arboard::ImageData {
                        width: image.width() as usize,
                        height: image.height() as usize,
                        bytes: Cow::Borrowed(image.as_raw()),
                    }),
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
                    log::error!("cannot set the clipboard: {e}");
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("clipboard".into()).spawn(run) {
            log::error!("cannot start the clipboard thread: {e}");
        }
        Self(sender)
    }

    pub fn set_text(&self, text: impl Into<String>) {
        let _ = self.0.send(Content::Text(for_system(text.into())));
    }

    pub fn set_image(&self, image: Arc<RgbaImage>) {
        let _ = self.0.send(Content::Image(image));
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
