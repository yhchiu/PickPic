//! Effects for whole pictures, such as watermarks and borders. They are kept as
//! named sets, one of which can be applied to every capture.

use crate::annotate::{contrast, pt, Pt};
use crate::colors::Colors;
use crate::effects::{premultiply, unpremultiply};
use crate::i18n::t;
use crate::naming::{self, Context};
use crate::trim::{self, Rotate, Round, Torn};
use crate::{output, scale, text};
use anyhow::{ensure, Context as _, Result};
use image::imageops;
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tiny_skia::{
    FillRule, FilterQuality, LineJoin, Paint, Pattern, PixmapMut, PixmapPaint, PixmapRef, SpreadMode, Stroke, Transform,
};

/// Larger results are refused, unless the picture was that large before.
pub(crate) const MOST_PIXELS: u64 = 100_000_000;

/// Effects that belong together, applied in this order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    /// Unique, since the after-capture tasks refer to it.
    pub name: String,
    pub steps: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Effect {
    Scale(Scale),
    Fit(Fit),
    Text(TextMark),
    Picture(PictureMark),
    Border(Border),
    Shadow(Shadow),
    Round(Round),
    Torn(Torn),
    Rotate(Rotate),
    Colors(Colors),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scale {
    pub percent: u32,
}

/// Makes pictures smaller that exceed these sides; 0 for no limit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fit {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextMark {
    /// May contain the same placeholders as file names.
    pub text: String,
    pub size: u32,
    pub color: [u8; 3],
    /// A rim in black or white, to be readable on every background.
    pub rim: bool,
    #[serde(flatten)]
    pub layout: Layout,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PictureMark {
    pub path: String,
    /// Of its own size.
    pub percent: u32,
    #[serde(flatten)]
    pub layout: Layout,
}

/// How a watermark lies on the picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub place: Place,
    /// Distance from the edges, or around each one when they are everywhere.
    pub margin: u32,
    /// In percent.
    pub opacity: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    TopLeft,
    Top,
    TopRight,
    Left,
    Middle,
    Right,
    BottomLeft,
    Bottom,
    #[default]
    BottomRight,
    /// Repeated at an angle over the whole picture.
    Everywhere,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Border {
    pub width: u32,
    pub color: [u8; 3],
    /// Goes around what is not transparent, rather than around all of the picture.
    /// Those made before this was possible do not.
    #[serde(default)]
    pub follow: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shadow {
    /// How far it reaches.
    pub size: u32,
    /// How dark it is, in percent.
    pub strength: u32,
    /// How far down it falls.
    pub down: u32,
    /// What it falls on; nothing leaves it transparent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<[u8; 3]>,
}

impl Default for Scale {
    fn default() -> Self {
        Self { percent: 50 }
    }
}

impl Default for Fit {
    fn default() -> Self {
        Self { width: 1280, height: 0 }
    }
}

impl Default for TextMark {
    fn default() -> Self {
        Self { text: "© %y".into(), size: 28, color: [255; 3], rim: true, layout: Layout::default() }
    }
}

impl Default for PictureMark {
    fn default() -> Self {
        Self { path: String::new(), percent: 100, layout: Layout::default() }
    }
}

impl Default for Layout {
    fn default() -> Self {
        Self { place: Place::default(), margin: 16, opacity: 70 }
    }
}

impl Default for Border {
    fn default() -> Self {
        Self { width: 2, color: [96; 3], follow: true }
    }
}

impl Default for Shadow {
    fn default() -> Self {
        Self { size: 24, strength: 50, down: 6, background: None }
    }
}

impl Place {
    /// Row by row, as they lie on a picture.
    pub const GRID: [Place; 9] = [
        Place::TopLeft,
        Place::Top,
        Place::TopRight,
        Place::Left,
        Place::Middle,
        Place::Right,
        Place::BottomLeft,
        Place::Bottom,
        Place::BottomRight,
    ];

    /// Column and row in the grid; the middle for what is everywhere.
    fn cell(self) -> (u32, u32) {
        let index = Self::GRID.iter().position(|place| *place == self).unwrap_or(4) as u32;
        (index % 3, index / 3)
    }
}

impl Effect {
    /// One of each kind, the way they are when they are added.
    pub fn all() -> [Effect; 10] {
        [
            Effect::Text(TextMark::default()),
            Effect::Picture(PictureMark::default()),
            Effect::Border(Border::default()),
            Effect::Shadow(Shadow::default()),
            Effect::Round(Round::default()),
            Effect::Torn(Torn::default()),
            Effect::Colors(Colors::default()),
            Effect::Rotate(Rotate::default()),
            Effect::Scale(Scale::default()),
            Effect::Fit(Fit::default()),
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            Effect::Scale(_) => t("Resize", "縮放"),
            Effect::Fit(_) => t("Limit the size", "限制大小"),
            Effect::Text(_) => t("Text watermark", "文字浮水印"),
            Effect::Picture(_) => t("Picture watermark", "圖片浮水印"),
            Effect::Border(_) => t("Border", "邊框"),
            Effect::Shadow(_) => t("Shadow", "陰影"),
            Effect::Round(_) => t("Rounded corners", "圓角"),
            Effect::Torn(_) => t("Torn edges", "撕紙邊緣"),
            Effect::Rotate(_) => t("Rotate", "旋轉"),
            Effect::Colors(_) => t("Adjust the colors", "色彩調整"),
        }
    }

    /// Size of the result for a picture of this size, and where in it the picture is.
    fn placement(&self, w: u32, h: u32) -> ((u32, u32), Transform) {
        let scaled = |scale: f64| {
            let side = |v: u32| (v as f64 * scale).round().max(1.0) as u32;
            let size = (side(w), side(h));
            (size, Transform::from_scale(size.0 as f32 / w as f32, size.1 as f32 / h as f32))
        };
        match self {
            Effect::Scale(scale) => scaled(scale.percent.clamp(1, 400) as f64 / 100.0),
            Effect::Fit(fit) => {
                let limit = |most: u32, side: u32| if most == 0 { 1.0 } else { most as f64 / side as f64 };
                scaled(limit(fit.width, w).min(limit(fit.height, h)).min(1.0))
            }
            Effect::Border(border) => {
                let width = border.width();
                ((w + 2 * width, h + 2 * width), Transform::from_translate(width as f32, width as f32))
            }
            Effect::Shadow(shadow) => {
                let (side, top, bottom) = shadow.room();
                ((w + 2 * side, top + h + bottom), Transform::from_translate(side as f32, top as f32))
            }
            Effect::Rotate(rotate) => rotate.placement(w, h),
            Effect::Text(_) | Effect::Picture(_) | Effect::Round(_) | Effect::Torn(_) | Effect::Colors(_) => {
                ((w, h), Transform::identity())
            }
        }
    }

    /// Works on premultiplied colours.
    fn apply(&self, image: RgbaImage, ctx: &Context) -> Result<RgbaImage> {
        let ((w, h), _) = self.placement(image.width(), image.height());
        ensure_size(&image, w, h)?;
        match self {
            Effect::Scale(_) | Effect::Fit(_) => Ok(resize(image, w, h)),
            Effect::Text(mark) => mark.draw(image, ctx),
            Effect::Picture(mark) => mark.draw(image),
            Effect::Border(border) if border.follow => Ok(trim::outlined(&image, border.width(), border.color)),
            Effect::Border(border) => {
                let [r, g, b] = border.color;
                let mut framed = RgbaImage::from_pixel(w, h, output::rgb(r, g, b));
                imageops::replace(&mut framed, &image, border.width() as i64, border.width() as i64);
                Ok(framed)
            }
            Effect::Shadow(shadow) => Ok(shadow.cast(image, w, h)),
            Effect::Round(round) => Ok(round.apply(image)),
            Effect::Torn(torn) => Ok(torn.apply(image)),
            Effect::Rotate(rotate) => Ok(rotate.apply(image)),
            Effect::Colors(colors) => Ok(colors.apply(image)),
        }
    }
}

/// Where a picture is in what its effects make of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Of the result.
    pub size: (u32, u32),
    forth: Transform,
    back: Transform,
}

impl Placement {
    /// Without any effects.
    pub fn plain(size: (u32, u32)) -> Self {
        Self { size, forth: Transform::identity(), back: Transform::identity() }
    }

    /// From the picture to the result.
    pub fn forth(&self, p: Pt) -> Pt {
        map(self.forth, p)
    }

    /// From the result to the picture.
    pub fn back(&self, p: Pt) -> Pt {
        map(self.back, p)
    }

    /// How much larger things are in the result.
    pub fn scale(&self) -> f32 {
        let Transform { sx, ky, kx, sy, .. } = self.forth;
        (sx * sy - kx * ky).abs().sqrt()
    }
}

fn map(transform: Transform, p: Pt) -> Pt {
    let mut point = tiny_skia::Point::from_xy(p.x, p.y);
    transform.map_point(&mut point);
    pt(point.x, point.y)
}

impl Preset {
    /// The picture with all effects, or why one of them did not work.
    pub fn apply(&self, image: &RgbaImage, ctx: &Context) -> Result<RgbaImage> {
        let mut image = image.clone();
        premultiply(&mut image);
        let mut image = self.draw(image, ctx)?;
        unpremultiply(&mut image);
        Ok(image)
    }

    /// Like [`apply`](Self::apply) for the screen: takes and gives premultiplied colours.
    pub fn draw(&self, mut image: RgbaImage, ctx: &Context) -> Result<RgbaImage> {
        for step in &self.steps {
            image = step.apply(image, ctx).with_context(|| format!("{}: {}", self.name, step.label()))?;
        }
        Ok(image)
    }

    /// For a picture of this size.
    pub fn placement(&self, w: u32, h: u32) -> Placement {
        let start = ((w, h), Transform::identity());
        let (size, forth) = self.steps.iter().fold(start, |((w, h), before), step| {
            let (size, then) = step.placement(w, h);
            (size, before.post_concat(then))
        });
        // Nothing makes a picture vanish, so there always is a way back.
        Placement { size, forth, back: forth.invert().unwrap_or_default() }
    }
}

impl Border {
    fn width(&self) -> u32 {
        self.width.min(1000)
    }
}

/// Memory has to do for several copies, also on 32-bit systems.
fn ensure_size(before: &RgbaImage, w: u32, h: u32) -> Result<()> {
    let pixels = |w: u32, h: u32| w as u64 * h as u64;
    let most = MOST_PIXELS.max(pixels(before.width(), before.height()) * 11 / 10);
    ensure!(pixels(w, h) <= most, "{} ({w} × {h})", t("The result would be too large", "結果會太大"));
    Ok(())
}

/// Colours are premultiplied.
pub(crate) fn resize(image: RgbaImage, w: u32, h: u32) -> RgbaImage {
    let mut image = scale::resize(image, w, h);
    // The filter sharpens, which must not make colours brighter than their alpha.
    for p in image.pixels_mut().filter(|p| p[3] != 255) {
        (0..3).for_each(|c| p[c] = p[c].min(p[3]));
    }
    image
}

impl Layout {
    /// On small pictures the margin gives way first.
    fn margin_in(&self, w: u32, h: u32) -> u32 {
        self.margin.min(w / 4).min(h / 4)
    }

    /// The space a watermark may take.
    fn room(&self, w: u32, h: u32) -> (f32, f32) {
        let margin = self.margin_in(w, h);
        ((w - 2 * margin).max(1) as f32, (h - 2 * margin).max(1) as f32)
    }

    fn draw(&self, canvas: &mut RgbaImage, mark: &RgbaImage) -> Option<()> {
        let (w, h) = canvas.dimensions();
        let (mw, mh) = mark.dimensions();
        let opacity = self.opacity.min(100) as f32 / 100.0;
        let flat = PixmapPaint { opacity, ..PixmapPaint::default() };
        let id = Transform::identity();
        if self.place != Place::Everywhere {
            let margin = self.margin_in(w, h) as i32;
            let at = |cell: u32, side: u32, mark: u32| match cell {
                0 => margin,
                1 => (side as i32 - mark as i32) / 2,
                _ => side as i32 - margin - mark as i32,
            };
            let (column, row) = self.place.cell();
            let mark = PixmapRef::from_bytes(mark, mw, mh)?;
            let mut canvas = PixmapMut::from_bytes(canvas, w, h)?;
            canvas.draw_pixmap(at(column, w, mw), at(row, h, mh), mark, &flat, id, None);
            return Some(());
        }
        // A tile holds two rows, the second one shifted by half.
        let (dx, dy) = (mw + 2 * self.margin.min(1000), mh + 2 * self.margin.min(1000));
        let mut tile = RgbaImage::new(dx, 2 * dy);
        let (x, y) = (((dx - mw) / 2) as i64, ((dy - mh) / 2) as i64);
        let half = dx as i64 / 2;
        for (x, y) in [(x, y), (x + half, y + dy as i64), (x + half - dx as i64, y + dy as i64)] {
            imageops::overlay(&mut tile, mark, x, y);
        }
        let tile = PixmapRef::from_bytes(&tile, dx, 2 * dy)?;
        let slanted = Transform::from_rotate(-30.0);
        let shader = Pattern::new(tile, SpreadMode::Repeat, FilterQuality::Bilinear, opacity, slanted);
        let all = tiny_skia::Rect::from_xywh(0.0, 0.0, w as f32, h as f32)?;
        PixmapMut::from_bytes(canvas, w, h)?.fill_rect(all, &Paint { shader, ..Paint::default() }, id, None);
        Some(())
    }
}

impl TextMark {
    fn draw(&self, mut image: RgbaImage, ctx: &Context) -> Result<RgbaImage> {
        let words = naming::expand(&self.text, ctx);
        if words.trim().is_empty() {
            return Ok(image);
        }
        let size = self.size.clamp(4, 1000) as f32;
        let path = text::outline(words.trim(), size, 0.0, 0.0)
            .context(t("The text cannot be drawn: no font has these letters", "無法畫出文字：找不到有這些字的字型"))?;
        let rim = if self.rim { size * 0.14 } else { 0.0 };
        let ink = path.bounds();
        let (w, h) = (ink.width() + rim, ink.height() + rim);
        let room = self.layout.room(image.width(), image.height());
        let scale = (room.0 / w).min(room.1 / h).min(1.0);
        let side = |v: f32| (v * scale).ceil().max(1.0) as u32;
        let mut mark = RgbaImage::new(side(w), side(h));
        let (w, h) = mark.dimensions();
        if let Some(mut pixmap) = PixmapMut::from_bytes(&mut mark, w, h) {
            let place = Transform::from_translate(rim / 2.0 - ink.left(), rim / 2.0 - ink.top());
            let place = place.post_scale(scale, scale);
            let solid = |[r, g, b]: [u8; 3]| {
                let mut paint = Paint { anti_alias: true, ..Paint::default() };
                paint.set_color_rgba8(r, g, b, 255);
                paint
            };
            if self.rim {
                let stroke = Stroke { width: rim, line_join: LineJoin::Round, ..Stroke::default() };
                pixmap.stroke_path(&path, &solid(contrast(self.color)), &stroke, place, None);
            }
            pixmap.fill_path(&path, &solid(self.color), FillRule::Winding, place, None);
        }
        self.layout.draw(&mut image, &mark);
        Ok(image)
    }
}

impl PictureMark {
    fn draw(&self, mut image: RgbaImage) -> Result<RgbaImage> {
        let path = self.path.trim();
        ensure!(!path.is_empty(), t("No picture is chosen", "尚未選擇圖片").to_owned());
        let bytes = std::fs::read(Path::new(path)).with_context(|| format!("cannot read {path}"))?;
        let mut mark = output::decode(&bytes).with_context(|| path.to_owned())?;
        premultiply(&mut mark);
        let (w, h) = (mark.width() as f32, mark.height() as f32);
        let room = self.layout.room(image.width(), image.height());
        let scale = (room.0 / w).min(room.1 / h).min(self.percent.clamp(1, 1000) as f32 / 100.0);
        let side = |v: f32| (v * scale).round().max(1.0) as u32;
        let mark = resize(mark, side(w), side(h));
        self.layout.draw(&mut image, &mark);
        Ok(image)
    }
}

impl Shadow {
    fn radius(&self) -> u32 {
        self.size.clamp(1, 300).div_ceil(3)
    }

    fn down(&self) -> u32 {
        self.down.min(300)
    }

    /// What it needs on each side, above and below the picture.
    fn room(&self) -> (u32, u32, u32) {
        // Blurring three times carries it three times as far.
        let reach = 3 * self.radius();
        (reach, reach.saturating_sub(self.down()), self.down() + reach)
    }

    /// With the size of the result.
    fn cast(&self, image: RgbaImage, width: u32, height: u32) -> RgbaImage {
        let (radius, down) = (self.radius(), self.down());
        let (reach, top, _) = self.room();
        let (w, h) = image.dimensions();
        let (wide, tall) = (width as usize, height as usize);
        let mut shade = vec![0u8; wide * tall];
        for (y, row) in image.rows().enumerate() {
            let start = (y + (top + down) as usize) * wide + reach as usize;
            shade[start..start + w as usize].iter_mut().zip(row).for_each(|(s, p)| *s = p[3]);
        }
        blur(&mut shade, wide, radius as usize);

        let strength = self.strength.min(100);
        let mut canvas = RgbaImage::new(width, height);
        for (p, shade) in canvas.pixels_mut().zip(shade) {
            let dark = (shade as u32 * strength + 50) / 100;
            *p = match self.background {
                Some(color) => {
                    let [r, g, b] = color.map(|c| ((c as u32 * (255 - dark) + 127) / 255) as u8);
                    output::rgb(r, g, b)
                }
                None => Rgba([0, 0, 0, dark as u8]),
            };
        }
        let (Some(picture), Some(mut below)) =
            (PixmapRef::from_bytes(&image, w, h), PixmapMut::from_bytes(&mut canvas, width, height))
        else {
            return image;
        };
        let plain = PixmapPaint::default();
        below.draw_pixmap(reach as i32, top as i32, picture, &plain, Transform::identity(), None);
        canvas
    }
}

/// Three box blurs, which approximate a Gaussian. There is nothing outside.
fn blur(plane: &mut [u8], width: usize, radius: usize) {
    let window = 2 * radius + 1;
    // Dividing by multiplying, in 16 bits after the point.
    let share = (65536 + window as u32 / 2) / window as u32;
    let mean = |sum: u32| ((sum * share + 32768) >> 16).min(255) as u8;
    let height = plane.len() / width;
    let mut other = vec![0u8; plane.len()];
    for _ in 0..3 {
        for (from, to) in plane.chunks_exact(width).zip(other.chunks_exact_mut(width)) {
            let mut sum: u32 = from[..radius.min(width)].iter().map(|v| *v as u32).sum();
            for (x, v) in to.iter_mut().enumerate() {
                sum += from.get(x + radius).map_or(0, |v| *v as u32);
                *v = mean(sum);
                sum -= x.checked_sub(radius).map_or(0, |x| from[x] as u32);
            }
        }
        // Whole rows at a time, since memory is slow the other way.
        let row = |y: usize| y * width..(y + 1) * width;
        let mut sums = vec![0u32; width];
        for y in 0..radius.min(height) {
            sums.iter_mut().zip(&other[row(y)]).for_each(|(sum, v)| *sum += *v as u32);
        }
        for y in 0..height {
            if y + radius < height {
                sums.iter_mut().zip(&other[row(y + radius)]).for_each(|(sum, v)| *sum += *v as u32);
            }
            plane[row(y)].iter_mut().zip(&sums).for_each(|(v, sum)| *v = mean(*sum));
            if let Some(gone) = y.checked_sub(radius) {
                sums.iter_mut().zip(&other[row(gone)]).for_each(|(sum, v)| *sum -= *v as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timezone::Zone;

    const PAPER: Rgba<u8> = Rgba([240, 230, 220, 255]);

    fn paper(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, PAPER)
    }

    fn apply(image: &RgbaImage, steps: Vec<Effect>) -> Result<RgbaImage> {
        let ctx = Context::now(image.width(), image.height(), Zone::of(""));
        Preset { name: "Test".into(), steps }.apply(image, &ctx)
    }

    fn one(image: &RgbaImage, step: Effect) -> RgbaImage {
        apply(image, vec![step]).unwrap()
    }

    /// The smallest box around everything that is not paper.
    fn changed(image: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
        image.enumerate_pixels().filter(|(.., p)| **p != PAPER).fold(None, |all, (x, y, _)| {
            let (l, t, r, b) = all.unwrap_or((x, y, x, y));
            Some((l.min(x), t.min(y), r.max(x), b.max(y)))
        })
    }

    fn logo(dir: &tempfile::TempDir, w: u32, h: u32) -> PictureMark {
        let path = dir.path().join("logo.png");
        RgbaImage::from_pixel(w, h, output::rgb(200, 0, 0)).save(&path).unwrap();
        let layout = Layout { margin: 10, opacity: 100, ..Layout::default() };
        PictureMark { path: path.to_str().unwrap().into(), layout, ..PictureMark::default() }
    }

    #[test]
    fn pictures_are_resized() {
        let image = paper(300, 200);
        let scaled = |percent| one(&image, Effect::Scale(Scale { percent })).dimensions();
        assert_eq!((scaled(50), scaled(100), scaled(150)), ((150, 100), (300, 200), (450, 300)));
        let fit = |width, height| one(&image, Effect::Fit(Fit { width, height })).dimensions();
        assert_eq!((fit(150, 0), fit(0, 50), fit(150, 50)), ((150, 100), (75, 50), (75, 50)));
        // Never larger than before.
        assert_eq!((fit(4000, 4000), fit(0, 0)), ((300, 200), (300, 200)));
        assert_eq!(one(&paper(3, 900), Effect::Fit(Fit { width: 0, height: 9 })).dimensions(), (1, 9));
        assert!(one(&image, Effect::Scale(Scale { percent: 37 })).pixels().all(|p| *p == PAPER));
    }

    #[test]
    fn results_beyond_reason_are_refused() {
        let error = apply(&paper(2600, 2600), vec![Effect::Scale(Scale { percent: 400 })]).unwrap_err();
        assert!(format!("{error:#}").contains("10400 × 10400"), "{error:#}");
    }

    #[test]
    fn borders_lie_around_the_picture() {
        let mut image = paper(40, 30);
        image.put_pixel(0, 0, Rgba([0; 4]));
        let framed = one(&image, Effect::Border(Border { width: 3, color: [1, 2, 3], follow: false }));
        assert_eq!(framed.dimensions(), (46, 36));
        for (x, y) in [(0, 0), (2, 20), (45, 35), (20, 2), (20, 33)] {
            assert_eq!(framed.get_pixel(x, y), &Rgba([1, 2, 3, 255]), "at {x}, {y}");
        }
        assert_eq!((framed.get_pixel(3, 3)[3], framed.get_pixel(4, 3)), (0, &PAPER));
    }

    #[test]
    fn shadows_fade_out_around_the_picture() {
        let shadow = Shadow { size: 12, strength: 60, down: 4, background: None };
        let out = one(&paper(60, 50), Effect::Shadow(shadow.clone()));
        assert_eq!(out.dimensions(), (60 + 24, 8 + 50 + 4 + 12));
        assert!((8..58).all(|y| (12..72).all(|x| out.get_pixel(x, y) == &PAPER)), "the picture is as before");
        let alpha = |x: u32, y: u32| out.get_pixel(x, y)[3];
        assert!(alpha(11, 33) > 50 && alpha(11, 33) < 100, "{}", alpha(11, 33));
        assert!((0..11).all(|x| alpha(x, 33) <= alpha(x + 1, 33)), "it only gets darker towards it");
        assert_eq!((alpha(0, 0), alpha(0, 33) < 6, alpha(83, 33)), (0, true, alpha(0, 33)));
        assert!(alpha(40, 60) > alpha(40, 5), "it falls down");
        assert_eq!(out.get_pixel(11, 33).0[..3], [0; 3]);

        let on_blue = Shadow { background: Some([0, 0, 200]), ..shadow };
        let out = one(&paper(60, 50), Effect::Shadow(on_blue));
        assert!(out.pixels().all(|p| p[3] == 255));
        assert_eq!(out.get_pixel(0, 0), &Rgba([0, 0, 200, 255]));
        assert!((100..180).contains(&out.get_pixel(11, 33)[2]));
    }

    #[test]
    fn shadows_follow_what_is_not_transparent() {
        let mut image = paper(80, 40);
        (40..80).for_each(|x| (0..40).for_each(|y| image.put_pixel(x, y, Rgba([0; 4]))));
        let out = one(&image, Effect::Shadow(Shadow { size: 9, down: 0, ..Shadow::default() }));
        let alpha = |x: u32| out.get_pixel(9 + x, 9 + 20)[3];
        assert!(alpha(40) > 30 && alpha(60) == 0, "{} {}", alpha(40), alpha(60));
    }

    #[test]
    fn blurring_keeps_the_sum_and_the_middle() {
        let mut plane = vec![0u8; 101 * 81];
        for y in 30..51 {
            plane[y * 101 + 30..y * 101 + 71].fill(255);
        }
        let sum = |plane: &[u8]| plane.iter().map(|v| *v as f64).sum::<f64>();
        let before = sum(&plane);
        blur(&mut plane, 101, 3);
        assert!((sum(&plane) / before - 1.0).abs() < 0.01, "{}", sum(&plane) / before);
        assert_eq!((plane[40 * 101 + 50], plane[0]), (255, 0));
        // Wider than the picture.
        blur(&mut plane, 101, 90);
    }

    #[test]
    fn a_picture_lies_where_it_should() {
        let dir = tempfile::tempdir().unwrap();
        let image = paper(200, 100);
        let mark = logo(&dir, 40, 20);
        let at = |place| {
            let layout = Layout { place, ..mark.layout.clone() };
            changed(&one(&image, Effect::Picture(PictureMark { layout, ..mark.clone() }))).unwrap()
        };
        assert_eq!(at(Place::TopLeft), (10, 10, 49, 29));
        assert_eq!(at(Place::Middle), (80, 40, 119, 59));
        assert_eq!(at(Place::BottomRight), (150, 70, 189, 89));
        assert_eq!(at(Place::Right), (150, 40, 189, 59));
        assert_eq!(at(Place::Bottom), (80, 70, 119, 89));

        let half = PictureMark { percent: 50, ..mark.clone() };
        assert_eq!(changed(&one(&image, Effect::Picture(half))), Some((170, 80, 189, 89)));
        let faint = PictureMark { layout: Layout { opacity: 50, ..mark.layout.clone() }, ..mark.clone() };
        let faint = one(&image, Effect::Picture(faint));
        let mixed = faint.get_pixel(170, 80);
        assert!(mixed[0].abs_diff(220) < 3 && mixed[1].abs_diff(115) < 3 && mixed[3] == 255, "{mixed:?}");
    }

    #[test]
    fn watermarks_shrink_rather_than_being_cut_off() {
        let dir = tempfile::tempdir().unwrap();
        let small = paper(60, 40);
        // The margin becomes a quarter of the height, which leaves 40 × 20.
        let out = one(&small, Effect::Picture(logo(&dir, 400, 100)));
        assert_eq!(changed(&out), Some((10, 20, 49, 29)));
        assert!(changed(&one(&paper(1, 1), Effect::Picture(logo(&dir, 400, 100)))).is_some());
    }

    #[test]
    fn a_watermark_can_be_everywhere() {
        let dir = tempfile::tempdir().unwrap();
        let mut mark = logo(&dir, 30, 10);
        mark.layout = Layout { place: Place::Everywhere, margin: 8, opacity: 100 };
        let out = one(&paper(400, 300), Effect::Picture(mark));
        for (x, y) in [(0, 0), (300, 0), (0, 200), (300, 200), (150, 100)] {
            let part = output::crop(&out, x, y, 100, 100);
            let red = part.pixels().filter(|p| p[1] < 40).count();
            // The mark takes 300 of the 46 × 26 pixels it has for itself.
            assert!((1900..3100).contains(&red), "{red} at {x}, {y}");
        }
    }

    #[test]
    fn text_is_written_with_a_rim() {
        if text::measure("A", 20.0).0 == 0.0 {
            eprintln!("skipped: no fonts installed");
            return;
        }
        let image = paper(300, 100);
        let mark = TextMark {
            text: "Copy %y".into(),
            size: 24,
            color: [255; 3],
            layout: Layout { margin: 10, opacity: 100, ..Layout::default() },
            ..TextMark::default()
        };
        let out = one(&image, Effect::Text(mark.clone()));
        let (l, t, r, b) = changed(&out).unwrap();
        assert!(l > 150 && t > 50 && (287..290).contains(&r) && (87..90).contains(&b), "{l} {t} {r} {b}");
        let count = |image: &RgbaImage, color: [u8; 3]| image.pixels().filter(|p| p.0[..3] == color).count();
        assert!(count(&out, [255; 3]) > 50 && count(&out, [0; 3]) > 50, "white letters with a black rim");
        let plain = one(&image, Effect::Text(TextMark { rim: false, ..mark.clone() }));
        assert_eq!(count(&plain, [0; 3]), 0);
        // Much too long, so it gets smaller.
        let long = TextMark { text: "word ".repeat(40), ..mark.clone() };
        let (l, _, r, _) = changed(&one(&image, Effect::Text(long))).unwrap();
        assert!(l >= 10 && r < 290 && r - l > 250, "{l} {r}");
        assert_eq!(one(&image, Effect::Text(TextMark { text: " ".into(), ..mark })), image);
    }

    #[test]
    fn a_missing_picture_is_an_error() {
        let mark = PictureMark { path: "/nowhere/logo.png".into(), ..PictureMark::default() };
        let error = apply(&paper(50, 50), vec![Effect::Picture(mark)]).unwrap_err();
        let error = format!("{error:#}");
        assert!(error.starts_with("Test: ") && error.contains("/nowhere/logo.png"), "{error}");
        assert!(apply(&paper(50, 50), vec![Effect::Picture(PictureMark::default())]).is_err());
    }

    #[test]
    fn a_border_can_follow_round_corners() {
        let steps = |follow| {
            let border = Border { width: 4, color: [1, 2, 3], follow };
            vec![Effect::Round(Round { radius: 20 }), Effect::Border(border)]
        };
        let corner = |follow| apply(&paper(80, 60), steps(follow)).unwrap().get_pixel(0, 0)[3];
        assert_eq!((corner(true), corner(false)), (0, 255));
        // Sets from before that was possible look as they always did.
        let old: Effect = toml::from_str("kind = \"border\"\nwidth = 4").unwrap();
        assert!(matches!(old, Effect::Border(Border { width: 4, follow: false, .. })));
        assert!(matches!(&Effect::all()[2], Effect::Border(Border { follow: true, .. })));
    }

    #[test]
    fn what_is_shown_is_what_is_saved() {
        let ctx = Context::now(40, 30, crate::timezone::Zone::of(""));
        // Half of it can be seen through.
        let glass = RgbaImage::from_fn(40, 30, |x, _| Rgba([200, 100, 50, if x < 20 { 255 } else { 128 }]));
        for steps in [vec![], vec![Effect::Round(Default::default())], vec![Effect::Shadow(Default::default())]] {
            let preset = Preset { name: String::new(), steps };
            let mut shown = glass.clone();
            premultiply(&mut shown);
            let mut shown = preset.draw(shown, &ctx).unwrap();
            assert!(shown.pixels().all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
            unpremultiply(&mut shown);
            assert_eq!(shown, preset.apply(&glass, &ctx).unwrap());
        }
    }

    #[test]
    fn every_effect_can_be_kept() {
        let preset = Preset { name: "All".into(), steps: Effect::all().into() };
        let text = toml::to_string(&preset).unwrap();
        assert_eq!(toml::from_str::<Preset>(&text).unwrap(), preset);
    }

    /// The editor relies on this to draw on a picture with its effects.
    #[test]
    fn it_is_known_where_everything_goes() {
        let black = |p: &Rgba<u8>| p[3] == 255 && p[0] < 60;
        let mut image = paper(200, 120);
        (40..46).for_each(|x| (80..86).for_each(|y| image.put_pixel(x, y, Rgba([0, 0, 0, 255]))));
        let shadow = Shadow { size: 15, down: 40, strength: 20, background: Some([255; 3]) };
        let border = Border { width: 7, color: [200; 3], follow: true };
        let each = [
            Effect::Scale(Scale { percent: 150 }),
            Effect::Fit(Fit { width: 150, height: 0 }),
            Effect::Border(border),
            Effect::Shadow(shadow),
            Effect::Rotate(Rotate { degrees: 90 }),
            Effect::Rotate(Rotate { degrees: -20 }),
            Effect::Round(Round::default()),
            Effect::Torn(Torn::default()),
        ];
        let alone = each.iter().map(|step| vec![step.clone()]);
        for steps in alone.chain([each.to_vec()]) {
            let place = Preset { name: String::new(), steps: steps.clone() }.placement(200, 120);
            let out = apply(&image, steps.clone()).unwrap();
            assert_eq!(out.dimensions(), place.size, "{steps:?}");
            let found: Vec<_> = out.enumerate_pixels().filter(|(.., p)| black(p)).collect();
            let mean = |axis: fn(&(u32, u32, &Rgba<u8>)) -> u32| {
                found.iter().map(|p| axis(p) as f32 + 0.5).sum::<f32>() / found.len() as f32
            };
            let (seen, expected) = (pt(mean(|p| p.0), mean(|p| p.1)), place.forth(pt(43.0, 83.0)));
            let off = (seen.x - expected.x).hypot(seen.y - expected.y);
            assert!(off < 0.6, "{seen:?} rather than {expected:?} for {steps:?}");
            let back = place.back(expected);
            assert!((back.x - 43.0).hypot(back.y - 83.0) < 0.01, "{back:?}");
        }
        assert!(
            (Preset { name: String::new(), steps: each[..2].to_vec() }.placement(200, 120).scale() - 0.75).abs() < 0.01
        );
    }

    #[test]
    fn effects_follow_each_other() {
        let frame = |width, color| Effect::Border(Border { width, color, follow: false });
        let steps = vec![Effect::Scale(Scale { percent: 50 }), frame(2, [9; 3]), frame(1, [7; 3])];
        let out = apply(&paper(100, 60), steps).unwrap();
        assert_eq!(out.dimensions(), (56, 36));
        let line: Vec<u8> = (0..4).map(|x| out.get_pixel(x, 18)[0]).collect();
        assert_eq!(line, [7, 9, 9, PAPER[0]]);
    }
}
