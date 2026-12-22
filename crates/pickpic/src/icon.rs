//! The application icon, drawn rather than loaded so every size is sharp.

use pickpic_core::RgbaImage;

/// Selection corners around a dot, on a rounded tile.
pub fn draw(size: u32) -> RgbaImage {
    const SAMPLES: u32 = 4;
    let color_at = |x: f32, y: f32| -> Option<[f32; 3]> {
        // Coordinates in -1..1.
        let (ax, ay) = (x.abs(), y.abs());
        let corner = ((ax - 0.56).max(0.0)).hypot((ay - 0.56).max(0.0));
        if corner > 0.42 {
            return None;
        }
        let reach = ax.max(ay);
        let bracket = (0.46..=0.64).contains(&reach) && ax.min(ay) > 0.24;
        let dot = x.hypot(y) < 0.23;
        Some(if bracket || dot { [255.0, 255.0, 255.0] } else { [20.0, 150.0, 140.0 - 20.0 * y] })
    };
    RgbaImage::from_fn(size, size, |px, py| {
        let (mut sum, mut hits) = ([0f32; 3], 0u32);
        for i in 0..SAMPLES * SAMPLES {
            let at = |p: u32, s: u32| (p as f32 + (s as f32 + 0.5) / SAMPLES as f32) / size as f32 * 2.0 - 1.0;
            if let Some(c) = color_at(at(px, i % SAMPLES), at(py, i / SAMPLES)) {
                (0..3).for_each(|k| sum[k] += c[k]);
                hits += 1;
            }
        }
        if hits == 0 {
            return image::Rgba([0; 4]);
        }
        let c = sum.map(|s| (s / hits as f32) as u8);
        image::Rgba([c[0], c[1], c[2], (hits * 255 / (SAMPLES * SAMPLES)) as u8])
    })
}

pub fn for_window() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(draw(64).into_raw(), 64, 64).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The packaged icons must match the drawing code. Run with
    /// `UPDATE_ICONS=1` to regenerate them.
    #[test]
    fn packaged_icons_are_current() {
        use image::codecs::ico::{IcoEncoder, IcoFrame};
        use image::ExtendedColorType::Rgba8;
        let frames: Vec<_> = [16, 24, 32, 48, 256]
            .iter()
            .map(|size| IcoFrame::as_png(&draw(*size), *size, *size, Rgba8).unwrap())
            .collect();
        let mut ico = Vec::new();
        IcoEncoder::new(&mut ico).encode_images(&frames).unwrap();
        let png =
            pickpic_core::output::encode(&draw(256), pickpic_core::output::Format::Png, &Default::default()).unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for (path, bytes) in [("windows/pickpic.ico", ico), ("linux/pickpic.png", png)] {
            let path = root.join(path);
            if std::env::var_os("UPDATE_ICONS").is_some() {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, &bytes).unwrap();
            }
            assert!(std::fs::read(&path).is_ok_and(|b| b == bytes), "{} is outdated", path.display());
        }
    }
}
