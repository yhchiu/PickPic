//! Encoding images and writing them to disk.

use anyhow::{Context as _, Result};
use image::codecs::{jpeg::JpegEncoder, png};
use image::{ExtendedColorType, ImageEncoder, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    #[default]
    Png,
    Jpeg,
    Webp,
    Bmp,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Png, Format::Jpeg, Format::Webp, Format::Bmp];

    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Webp => "webp",
            Format::Bmp => "bmp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Jpeg => "JPEG",
            Format::Webp => "WebP (lossless)",
            Format::Bmp => "BMP",
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some(Format::Png),
            "jpg" | "jpeg" => Some(Format::Jpeg),
            "webp" => Some(Format::Webp),
            "bmp" => Some(Format::Bmp),
            _ => None,
        }
    }
}

pub fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

pub fn encode(image: &RgbaImage, format: Format, jpeg_quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let (w, h) = image.dimensions();
    let opaque = image.pixels().all(|p| p[3] == 255);
    match format {
        Format::Png => {
            let encoder =
                png::PngEncoder::new_with_quality(&mut out, png::CompressionType::Default, png::FilterType::Adaptive);
            if opaque {
                encoder.write_image(&to_rgb(image), w, h, ExtendedColorType::Rgb8)?;
            } else {
                encoder.write_image(image, w, h, ExtendedColorType::Rgba8)?;
            }
        }
        Format::Jpeg => {
            JpegEncoder::new_with_quality(&mut out, jpeg_quality.clamp(1, 100)).write_image(
                &to_rgb(image),
                w,
                h,
                ExtendedColorType::Rgb8,
            )?;
        }
        Format::Webp => {
            image::codecs::webp::WebPEncoder::new_lossless(&mut out).write_image(
                image,
                w,
                h,
                ExtendedColorType::Rgba8,
            )?;
        }
        Format::Bmp => {
            image::codecs::bmp::BmpEncoder::new(&mut out).write_image(&to_rgb(image), w, h, ExtendedColorType::Rgb8)?;
        }
    }
    Ok(out)
}

pub fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    Ok(image::load_from_memory(bytes).context("not a supported image")?.to_rgba8())
}

/// An opaque pixel.
pub const fn rgb(r: u8, g: u8, b: u8) -> image::Rgba<u8> {
    image::Rgba([r, g, b, 255])
}

pub fn crop(image: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> RgbaImage {
    image::imageops::crop_imm(image, x, y, w, h).to_image()
}

/// Drops alpha, compositing over white the way a page would show it.
fn to_rgb(image: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::with_capacity(image.as_raw().len() / 4 * 3);
    for p in image.pixels() {
        let a = p[3] as u32;
        for c in &p.0[..3] {
            out.push(((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8);
        }
    }
    out
}

/// Creates `dir/stem.ext`, adding ` (2)`, ` (3)`… rather than ever overwriting an
/// existing file.
pub fn create_unique(dir: &Path, stem: &str, ext: &str) -> Result<(std::fs::File, PathBuf)> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    for n in 1..10_000 {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") };
        let path = dir.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((file, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("cannot create {}", path.display())),
        }
    }
    anyhow::bail!("too many files named {stem}.{ext}")
}

pub fn save_unique(dir: &Path, stem: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf> {
    let (mut file, path) = create_unique(dir, stem, ext)?;
    file.write_all(bytes).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn sample() -> RgbaImage {
        RgbaImage::from_fn(17, 9, |x, y| Rgba([x as u8 * 10, y as u8 * 20, 77, 255]))
    }

    #[test]
    fn lossless_formats_round_trip() {
        let image = sample();
        for format in [Format::Png, Format::Webp, Format::Bmp] {
            let bytes = encode(&image, format, 90).unwrap();
            assert_eq!(image::load_from_memory(&bytes).unwrap().to_rgba8(), image, "{format:?}");
        }
    }

    #[test]
    fn png_keeps_transparency_and_jpeg_flattens_on_white() {
        let image = RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 0]));
        let png = image::load_from_memory(&encode(&image, Format::Png, 90).unwrap()).unwrap().to_rgba8();
        assert_eq!(png.get_pixel(3, 3)[3], 0);
        let jpeg = image::load_from_memory(&encode(&image, Format::Jpeg, 90).unwrap()).unwrap().to_rgba8();
        assert!(jpeg.get_pixel(3, 3)[0] > 250);
    }

    #[test]
    fn existing_files_are_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let first = save_unique(dir.path(), "shot", "png", b"1").unwrap();
        let second = save_unique(dir.path(), "shot", "png", b"2").unwrap();
        assert_eq!(second.file_name().unwrap(), "shot (2).png");
        assert_eq!(std::fs::read(first).unwrap(), b"1");
    }
}
