use crate::i18n::t;
use anyhow::{anyhow, Result};
use image::{Rgba, RgbaImage};

/// Text of every QR code found in the image.
pub fn decode(image: &RgbaImage) -> Vec<String> {
    let (w, h) = image.dimensions();
    let luma = |x: usize, y: usize| {
        let p = image.get_pixel(x as u32, y as u32);
        ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8
    };
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w as usize, h as usize, luma);
    prepared.detect_grids().into_iter().filter_map(|grid| grid.decode().ok().map(|(_, text)| text)).collect()
}

/// Renders `text` as a QR code, including the mandatory quiet zone.
pub fn encode(text: &str, module_px: u32) -> Result<RgbaImage> {
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium)
        .map_err(|_| anyhow!(t("This is too long for a QR code", "文字太長，放不進 QR Code")))?;
    const QUIET: i32 = 4;
    let size = (code.size() + 2 * QUIET) as u32 * module_px;
    Ok(RgbaImage::from_fn(size, size, |x, y| {
        let dark = code.get_module((x / module_px) as i32 - QUIET, (y / module_px) as i32 - QUIET);
        if dark {
            Rgba([0, 0, 0, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_inside_a_larger_screenshot() {
        let code = encode("https://pickpic.example/測試", 5).unwrap();
        let mut screen = RgbaImage::from_pixel(800, 600, Rgba([40, 60, 90, 255]));
        image::imageops::overlay(&mut screen, &code, 300, 120);
        assert_eq!(decode(&screen), ["https://pickpic.example/測試"]);
        assert!(decode(&RgbaImage::new(64, 64)).is_empty());
        assert!(encode(&"0123abcd".repeat(400), 1).is_err());
    }
}
