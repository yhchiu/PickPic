//! Encoding images and writing them to disk.

use crate::Rect;
use anyhow::{Context as _, Result};
use image::codecs::png;
use image::metadata::Orientation;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader, Limits, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Write};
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
            Format::Webp => "WebP",
            Format::Bmp => "BMP",
        }
    }

    fn longest_side(self) -> u32 {
        match self {
            Format::Png | Format::Bmp => i32::MAX as u32,
            Format::Jpeg => 65_535,
            Format::Webp => 16_383,
        }
    }

    pub fn fits(self, width: u32, height: u32) -> bool {
        width.max(height) <= self.longest_side()
    }

    /// PNG in place of a format that cannot hold an image of this size, as long
    /// scrolling captures exceed what WebP can store.
    pub fn or_png(self, width: u32, height: u32) -> Self {
        if self.fits(width, height) {
            self
        } else {
            Format::Png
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

/// The format and the extension of a file, for others that are made from it. What cannot
/// be written, such as a GIF, becomes a PNG.
pub fn format_like(file: &Path) -> (Format, String) {
    match (Format::from_path(file), file.extension()) {
        (Some(format), Some(ext)) => (format, ext.to_string_lossy().into_owned()),
        _ => (Format::Png, Format::Png.extension().to_owned()),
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

/// How lossy formats trade quality for size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Compression {
    /// 1 to 100
    pub jpeg_quality: u8,
    pub jpeg_chroma: Chroma,
    /// Shows a coarse picture first while a page loads; usually smaller, too.
    pub jpeg_progressive: bool,
    pub webp_lossless: bool,
    /// 1 to 100, unless lossless
    pub webp_quality: u8,
}

impl Default for Compression {
    fn default() -> Self {
        Self {
            jpeg_quality: 90,
            jpeg_chroma: Chroma::Full,
            jpeg_progressive: false,
            webp_lossless: true,
            webp_quality: 80,
        }
    }
}

impl Compression {
    /// One quality for every format that has one.
    pub fn with_quality(self, quality: u8) -> Self {
        Self { jpeg_quality: quality, webp_quality: quality, webp_lossless: false, ..self }
    }

    pub fn clamped(self) -> Self {
        let limit = |quality: u8| quality.clamp(1, 100);
        Self { jpeg_quality: limit(self.jpeg_quality), webp_quality: limit(self.webp_quality), ..self }
    }
}

/// Resolution at which JPEG stores colours. Coloured text gets blurred edges
/// when it is reduced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Chroma {
    #[default]
    #[serde(rename = "4:4:4")]
    Full,
    #[serde(rename = "4:2:2")]
    Half,
    #[serde(rename = "4:2:0")]
    Quarter,
}

pub fn encode(image: &RgbaImage, format: Format, compression: &Compression) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let (w, h) = image.dimensions();
    if !format.fits(w, h) {
        anyhow::bail!("{} images can have at most {} pixels per side", format.label(), format.longest_side());
    }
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
            let mut encoder = jpeg_encoder::Encoder::new(&mut out, compression.jpeg_quality.clamp(1, 100));
            encoder.set_sampling_factor(match compression.jpeg_chroma {
                Chroma::Full => jpeg_encoder::SamplingFactor::R_4_4_4,
                Chroma::Half => jpeg_encoder::SamplingFactor::R_4_2_2,
                Chroma::Quarter => jpeg_encoder::SamplingFactor::R_4_2_0,
            });
            encoder.set_progressive(compression.jpeg_progressive);
            encoder.set_optimized_huffman_tables(true);
            encoder.encode(&to_rgb(image), w as u16, h as u16, jpeg_encoder::ColorType::Rgb)?;
        }
        Format::Webp => {
            let mut config = webp::WebPConfig::new().ok().context("cannot set up the WebP encoder")?;
            config.lossless = compression.webp_lossless as i32;
            // For lossless images this is the effort, not the quality.
            let quality = if compression.webp_lossless { 70 } else { compression.webp_quality.clamp(1, 100) };
            config.quality = quality as f32;
            let rgb = if opaque { to_rgb(image) } else { Vec::new() };
            let encoder =
                if opaque { webp::Encoder::from_rgb(&rgb, w, h) } else { webp::Encoder::from_rgba(image, w, h) };
            let bytes = encoder.encode_advanced(&config);
            out = bytes.map_err(|e| anyhow::anyhow!("cannot encode as WebP: {e:?}"))?.to_vec();
        }
        Format::Bmp => {
            image::codecs::bmp::BmpEncoder::new(&mut out).write_image(&to_rgb(image), w, h, ExtendedColorType::Rgb8)?;
        }
    }
    Ok(out)
}

/// The right way up: cameras store what the sensor sees, and how they were held.
pub fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    let read = || {
        let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
        let mut limits = Limits::default();
        limits.reserve(decoder.total_bytes())?;
        decoder.set_limits(limits)?;
        let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        image::ImageResult::Ok(image.into_rgba8())
    };
    read().context("not a supported image")
}

/// The size that [`decode`] would give a picture, without decoding it.
pub fn size_of(file: &Path) -> Result<(u32, u32)> {
    let mut decoder =
        ImageReader::open(file)?.with_guessed_format()?.into_decoder().context("not a supported image")?;
    let (w, h) = decoder.dimensions();
    let lying = matches!(
        decoder.orientation().unwrap_or(Orientation::NoTransforms),
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    );
    Ok(if lying { (h, w) } else { (w, h) })
}

/// An opaque pixel.
pub const fn rgb(r: u8, g: u8, b: u8) -> image::Rgba<u8> {
    image::Rgba([r, g, b, 255])
}

pub fn crop(image: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> RgbaImage {
    image::imageops::crop_imm(image, x, y, w, h).to_image()
}

/// What of these parts is inside a picture of this size, and the smallest area with all
/// of them.
pub fn reach((w, h): (u32, u32), parts: &[Rect]) -> Option<(Vec<Rect>, Rect)> {
    let whole = Rect::new(0, 0, w, h);
    let parts: Vec<Rect> = parts.iter().filter_map(|part| part.intersect(&whole)).collect();
    let area = parts.iter().fold(Rect::default(), |all, part| all.union(part));
    (!area.is_empty()).then_some((parts, area))
}

/// Several parts of a picture, with nothing in between: the smallest image that
/// holds all of them where they were. `None` if no part is inside the picture.
pub fn gather(image: &RgbaImage, parts: &[Rect]) -> Option<RgbaImage> {
    let (parts, area) = reach(image.dimensions(), parts)?;
    let mut out = RgbaImage::new(area.w, area.h);
    for part in parts {
        let view = image::imageops::crop_imm(image, part.x as u32, part.y as u32, part.w, part.h);
        image::imageops::replace(&mut out, &*view, (part.x - area.x) as i64, (part.y - area.y) as i64);
    }
    Some(out)
}

/// Drops alpha, compositing over white the way a page would show it.
pub(crate) fn to_rgb(image: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::with_capacity(image.as_raw().len() / 4 * 3);
    for p in image.pixels() {
        let a = p[3] as u32;
        for c in &p.0[..3] {
            out.push(((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8);
        }
    }
    out
}

/// `stem.ext`, `stem (2).ext`, `stem (3).ext` and so on.
fn candidates(dir: &Path, stem: &str, ext: &str) -> impl Iterator<Item = PathBuf> {
    let (dir, stem) = (dir.to_owned(), stem.to_owned());
    let ext = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    (1u32..).map(move |n| dir.join(if n == 1 { format!("{stem}{ext}") } else { format!("{stem} ({n}){ext}") }))
}

/// A name that no file has yet, for another program to write to.
pub fn free_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    candidates(dir, stem, ext).find(|path| !path.exists()).expect("the numbers do not run out")
}

/// Creates `dir/stem.ext`, adding ` (2)`, ` (3)`… rather than ever overwriting an
/// existing file.
pub fn create_unique(dir: &Path, stem: &str, ext: &str) -> Result<(std::fs::File, PathBuf)> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    for path in candidates(dir, stem, ext).take(10_000) {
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
    fn photos_are_the_right_way_up() {
        // Taller than wide, but stored lying down with the note "turn me clockwise".
        let stored = RgbaImage::from_fn(32, 16, |x, _| if x < 16 { rgb(250, 0, 0) } else { rgb(0, 0, 250) });
        let mut photo = encode(&stored, Format::Jpeg, &Compression::default()).unwrap();
        let mut note = b"\xFF\xE1\x00\x22Exif\0\0MM\x00\x2A\x00\x00\x00\x08\x00\x01".to_vec();
        note.extend(b"\x01\x12\x00\x03\x00\x00\x00\x01\x00\x06\x00\x00\x00\x00\x00\x00");
        photo.splice(2..2, note);
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(&file, &photo).unwrap();
        assert_eq!(size_of(file.path()).unwrap(), (16, 32));
        let photo = decode(&photo).unwrap();
        assert_eq!(photo.dimensions(), (16, 32));
        assert!(photo.get_pixel(8, 4)[0] > 200 && photo.get_pixel(8, 28)[2] > 200);
    }

    #[test]
    fn lossless_formats_round_trip() {
        let image = sample();
        for format in [Format::Png, Format::Webp, Format::Bmp] {
            let bytes = encode(&image, format, &Compression::default()).unwrap();
            assert_eq!(image::load_from_memory(&bytes).unwrap().to_rgba8(), image, "{format:?}");
        }
    }

    #[test]
    fn several_parts_keep_their_places() {
        let parts = [Rect::new(2, 1, 3, 2), Rect::new(10, 4, 50, 50), Rect::new(90, 90, 4, 4)];
        let out = gather(&sample(), &parts).unwrap();
        assert_eq!(out.dimensions(), (15, 8));
        assert_eq!(out.get_pixel(0, 0), sample().get_pixel(2, 1));
        assert_eq!(out.get_pixel(14, 7), sample().get_pixel(16, 8));
        assert_eq!((out.get_pixel(3, 0)[3], out.get_pixel(0, 7)[3]), (0, 0), "nothing in between");
        assert!(gather(&sample(), &[]).is_none() && gather(&sample(), &parts[2..]).is_none());
    }

    #[test]
    fn png_keeps_transparency_and_jpeg_flattens_on_white() {
        let image = RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 0]));
        let png =
            image::load_from_memory(&encode(&image, Format::Png, &Compression::default()).unwrap()).unwrap().to_rgba8();
        assert_eq!(png.get_pixel(3, 3)[3], 0);
        let jpeg = image::load_from_memory(&encode(&image, Format::Jpeg, &Compression::default()).unwrap())
            .unwrap()
            .to_rgba8();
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

    /// Coloured detail that suffers from compression.
    fn detailed() -> RgbaImage {
        RgbaImage::from_fn(160, 120, |x, y| {
            let on = (x / 3 + y / 5) % 2 == 0;
            image::Rgba(if on { [220, (x % 256) as u8, 30, 255] } else { [20, 60, (y * 2) as u8, 255] })
        })
    }

    /// Size in bytes and mean error per channel.
    fn cost(format: Format, compression: &Compression) -> (usize, f64) {
        let image = detailed();
        let bytes = encode(&image, format, compression).unwrap();
        let back = decode(&bytes).unwrap();
        assert_eq!(back.dimensions(), image.dimensions());
        let error: u64 = image.as_raw().iter().zip(back.as_raw()).map(|(a, b)| a.abs_diff(*b) as u64).sum();
        (bytes.len(), error as f64 / image.as_raw().len() as f64)
    }

    #[test]
    fn quality_trades_size_for_error() {
        for format in [Format::Jpeg, Format::Webp] {
            let costs = [20, 60, 95].map(|quality| cost(format, &Compression::default().with_quality(quality)));
            assert!(costs[0].0 < costs[1].0 && costs[1].0 < costs[2].0, "{format:?}: {costs:?}");
            assert!(costs[0].1 > costs[1].1 && costs[1].1 > costs[2].1, "{format:?}: {costs:?}");
        }
    }

    #[test]
    fn webp_can_be_lossless() {
        let lossless = cost(Format::Webp, &Compression { webp_quality: 1, ..Compression::default() });
        assert_eq!(lossless.1, 0.0);
    }

    #[test]
    fn jpeg_options_take_effect() {
        let options =
            |jpeg_chroma, jpeg_progressive| Compression { jpeg_chroma, jpeg_progressive, ..Compression::default() };
        let full = cost(Format::Jpeg, &options(Chroma::Full, false));
        let quarter = cost(Format::Jpeg, &options(Chroma::Quarter, false));
        assert!(quarter.0 < full.0 && quarter.1 > full.1, "{full:?} {quarter:?}");
        // The start-of-frame marker tells the two kinds apart.
        for (progressive, marker) in [(false, [0xFF, 0xC0]), (true, [0xFF, 0xC2])] {
            let bytes = encode(&detailed(), Format::Jpeg, &options(Chroma::Full, progressive)).unwrap();
            assert!(bytes.windows(2).any(|pair| pair == marker), "progressive: {progressive}");
        }
    }

    #[test]
    fn oversized_images_become_png() {
        assert_eq!(Format::Webp.or_png(1280, 16_384), Format::Png);
        assert_eq!(Format::Webp.or_png(1280, 16_383), Format::Webp);
        assert_eq!(Format::Jpeg.or_png(1280, 65_535), Format::Jpeg);
        let tall = RgbaImage::new(1, 16_384);
        assert!(encode(&tall, Format::Webp, &Compression::default()).is_err());
    }
}
