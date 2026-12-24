//! Pictures that the user keeps as stamps. They are copied into a folder of
//! their own, so the originals may be moved or deleted.

use crate::effects::premultiply;
use crate::output::{self, Compression, Format};
use anyhow::{Context as _, Result};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Longer sides are reduced to this.
const LONGEST: u32 = 1024;

#[derive(Clone, Debug)]
pub struct Stamp {
    pub name: String,
    pub path: PathBuf,
    /// Premultiplied.
    pub picture: Arc<RgbaImage>,
}

impl Stamp {
    /// A square with the whole picture in it, for menus.
    pub fn preview(&self, size: u32) -> RgbaImage {
        let small = within(&self.picture, size);
        let mut canvas = RgbaImage::new(size, size);
        let (x, y) = ((size - small.width()) / 2, (size - small.height()) / 2);
        image::imageops::replace(&mut canvas, &small, x as i64, y as i64);
        canvas
    }
}

/// Smaller copies of what is larger than `side`.
fn within(picture: &RgbaImage, side: u32) -> RgbaImage {
    let (w, h) = picture.dimensions();
    let scale = side as f64 / w.max(h) as f64;
    if scale >= 1.0 {
        return picture.clone();
    }
    let part = |v: u32| ((v as f64 * scale).round() as u32).clamp(1, side);
    image::imageops::thumbnail(picture, part(w), part(h))
}

fn read(path: &Path) -> Result<RgbaImage> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let mut picture = output::decode(&bytes).with_context(|| path.display().to_string())?;
    // Otherwise transparent parts would lend their colour to those beside them.
    premultiply(&mut picture);
    Ok(within(&picture, LONGEST))
}

/// Copies a picture into the folder and returns where it is now.
pub fn import(source: &Path, dir: &Path) -> Result<PathBuf> {
    let mut picture = read(source)?;
    crate::effects::unpremultiply(&mut picture);
    let name = source.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = crate::naming::sanitize(&name);
    let name = if name.is_empty() { "stamp" } else { &name };
    let bytes = output::encode(&picture, Format::Png, &Compression::default())?;
    output::save_unique(dir, name, "png", &bytes)
}

/// All pictures in the folder, by name. Those that cannot be read are left out.
pub fn list(dir: &Path) -> Vec<Stamp> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    paths.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));
    let load = |path: PathBuf| match read(&path) {
        Ok(picture) => {
            let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            Some(Stamp { name, path, picture: Arc::new(picture) })
        }
        Err(e) => {
            log::warn!("not a stamp: {e:#}");
            None
        }
    };
    paths.into_iter().filter_map(load).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn stamps_are_copied_and_listed_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let (source, own) = (dir.path().join("Seal.png"), dir.path().join("stamps"));
        assert!(list(&own).is_empty());
        let mut picture = RgbaImage::from_pixel(60, 40, Rgba([200, 100, 50, 255]));
        picture.put_pixel(0, 0, Rgba([200, 100, 50, 0]));
        picture.save(&source).unwrap();
        for _ in 0..2 {
            import(&source, &own).unwrap();
        }
        std::fs::remove_file(&source).unwrap();
        std::fs::write(own.join("notes.txt"), "not a picture").unwrap();
        let stamps = list(&own);
        let names: Vec<&str> = stamps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Seal", "Seal (2)"]);
        assert_eq!(stamps[0].picture.dimensions(), (60, 40));
        assert_eq!(stamps[0].picture.get_pixel(0, 0), &Rgba([0; 4]));
        assert_eq!(stamps[0].picture.get_pixel(30, 20), &Rgba([200, 100, 50, 255]));
        assert!(import(&own.join("notes.txt"), &own).is_err());
    }

    #[test]
    fn large_pictures_are_reduced() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("photo.png");
        RgbaImage::from_pixel(2048, 512, Rgba([9, 9, 9, 255])).save(&source).unwrap();
        let path = import(&source, &dir.path().join("stamps")).unwrap();
        assert_eq!(image::open(path).unwrap().to_rgba8().dimensions(), (1024, 256));
        let stamp = Stamp { name: String::new(), path: source.clone(), picture: Arc::new(read(&source).unwrap()) };
        let preview = stamp.preview(40);
        assert_eq!((preview.dimensions(), preview.get_pixel(0, 0)[3]), ((40, 40), 0));
        assert_eq!((preview.get_pixel(0, 15)[3], preview.get_pixel(39, 24)[3]), (255, 255));
    }
}
