//! The annotation document: shapes over an image, with undo and rendering. The
//! editor preview and the exported file both come from [`Document::render`].

use crate::effects;
use crate::figures::{self, Shape, Stamp, Tone};
use crate::numbering::Numbering;
use crate::{output, text, Rect};
use image::RgbaImage;
use std::sync::Arc;
use tiny_skia::{
    BlendMode, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, PixmapMut, PixmapPaint, PixmapRef,
    Stroke, Transform,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

pub const fn pt(x: f32, y: f32) -> Pt {
    Pt { x, y }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rect,
    Ellipse,
    Line,
    Arrow,
    Pen,
    Highlight,
    Text,
    Step,
    Blur,
    Pixelate,
    /// Covers what is below with the colours around it.
    Erase,
    /// Enlarges what is below its middle.
    Magnify,
    /// Leaves its area clear while everything else gets darker.
    Spotlight,
    Shape(Shape),
    Stamp(Stamp),
    /// A text stamp: words in a frame.
    Label,
    /// Another picture on top of this one.
    Image,
}

impl Kind {
    /// Shapes defined by two opposite corners.
    pub fn is_box(self) -> bool {
        use Kind::{Blur, Erase, Highlight, Image, Magnify, Pixelate, Spotlight};
        self.is_figure() || matches!(self, Highlight | Blur | Pixelate | Erase | Magnify | Spotlight | Image)
    }

    /// Closed outlines, which can be filled and hold text.
    pub fn is_figure(self) -> bool {
        matches!(self, Kind::Rect | Kind::Ellipse | Kind::Shape(_))
    }

    pub fn has_text(self) -> bool {
        self.is_figure() || matches!(self, Kind::Text | Kind::Label)
    }

    /// Placed with a click rather than drawn.
    pub fn is_placed(self) -> bool {
        matches!(self, Kind::Text | Kind::Step | Kind::Label)
    }

    fn is_segment(self) -> bool {
        matches!(self, Kind::Line | Kind::Arrow)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub color: [u8; 3],
    /// Interior of closed shapes. The outline is left out when it is the same.
    pub fill: Option<[u8; 3]>,
    pub width: f32,
    pub font_size: f32,
    /// Side of a stamp.
    pub stamp_size: f32,
    /// Blur radius or pixelation block size.
    pub strength: u32,
    pub numbering: Numbering,
    /// How much a lens enlarges.
    pub times: f32,
    /// How dark it gets around spotlights, in percent.
    pub dark: u32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: [230, 40, 40],
            fill: None,
            width: 4.0,
            font_size: 28.0,
            stamp_size: 64.0,
            strength: 12,
            numbering: Numbering::Decimal,
            times: 2.0,
            dark: 55,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub points: Vec<Pt>,
    pub style: Style,
    pub text: String,
    pub number: u32,
    /// What an [`Kind::Image`] shows, premultiplied.
    pub picture: Option<Arc<RgbaImage>>,
}

/// Axis-aligned float box: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: Pt,
    pub max: Pt,
}

impl Bounds {
    fn of(points: &[Pt]) -> Self {
        let mut b = Self { min: pt(f32::MAX, f32::MAX), max: pt(f32::MIN, f32::MIN) };
        for p in points {
            b.min = pt(b.min.x.min(p.x), b.min.y.min(p.y));
            b.max = pt(b.max.x.max(p.x), b.max.y.max(p.y));
        }
        b
    }

    fn grow(self, by: f32) -> Self {
        Self { min: pt(self.min.x - by, self.min.y - by), max: pt(self.max.x + by, self.max.y + by) }
    }

    fn contains(&self, p: Pt) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    /// The part of it that is inside the rectangle, if any.
    fn common(&self, rect: &Rect) -> Option<Self> {
        let min = pt(self.min.x.max(rect.x as f32), self.min.y.max(rect.y as f32));
        let max = pt(self.max.x.min(rect.right() as f32), self.max.y.min(rect.bottom() as f32));
        (min.x < max.x && min.y < max.y).then_some(Self { min, max })
    }

    /// Whole pixels covered, limited to an image of the given size.
    fn pixels(&self, width: u32, height: u32) -> Option<Rect> {
        let (x, y) = (self.min.x.round() as i32, self.min.y.round() as i32);
        let (r, b) = (self.max.x.round() as i32, self.max.y.round() as i32);
        Rect::new(x, y, (r - x).max(0) as u32, (b - y).max(0) as u32).intersect(&Rect::new(0, 0, width, height))
    }
}

impl Item {
    pub fn new(kind: Kind, points: Vec<Pt>, style: Style) -> Self {
        Self { kind, points, style, text: String::new(), number: 0, picture: None }
    }

    /// A picture around `center`, moved and made smaller as needed to stay
    /// `within` an area.
    pub fn image(mut picture: RgbaImage, center: Pt, within: Rect) -> Self {
        effects::premultiply(&mut picture);
        let (w, h) = (picture.width().max(1) as f32, picture.height().max(1) as f32);
        let scale = (within.w as f32 / w).min(within.h as f32 / h).min(1.0);
        let (w, h) = ((w * scale).round().max(1.0), (h * scale).round().max(1.0));
        let place =
            Rect::new((center.x - w / 2.0).round() as i32, (center.y - h / 2.0).round() as i32, w as u32, h as u32);
        let place = place.clamp_into(&within);
        let points = vec![pt(place.x as f32, place.y as f32), pt(place.right() as f32, place.bottom() as f32)];
        Self { picture: Some(Arc::new(picture)), ..Self::new(Kind::Image, points, Style::default()) }
    }

    /// A picture to stamp with, premultiplied and `size` pixels at its longer side.
    pub fn stamped(picture: Arc<RgbaImage>, center: Pt, size: f32) -> Self {
        let item = Self::new(Kind::Image, vec![center, center], Style::default());
        let mut item = Self { picture: Some(picture), ..item };
        item.set_longer_side(size);
        item
    }

    pub fn longer_side(&self) -> f32 {
        let b = Bounds::of(&self.points);
        (b.max.x - b.min.x).max(b.max.y - b.min.y)
    }

    /// Changes the size of a picture, which keeps its middle and proportions.
    pub fn set_longer_side(&mut self, size: f32) {
        let (Some(picture), [a, b]) = (&self.picture, &self.points[..]) else { return };
        let (w, h) = (picture.width().max(1) as f32, picture.height().max(1) as f32);
        let center = pt((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let half = size.max(1.0) / w.max(h) / 2.0;
        self.points = vec![pt(center.x - w * half, center.y - h * half), pt(center.x + w * half, center.y + h * half)];
    }

    /// Outline of closed shapes. Drawing one from right to left or upwards
    /// mirrors it, so that arrows and balloons point where they should.
    fn outline(&self) -> Option<Path> {
        let [a, b] = self.points[..] else { return None };
        let (w, h) = ((b.x - a.x).abs(), (b.y - a.y).abs());
        let path = match self.kind {
            Kind::Shape(shape) => shape.outline(w, h),
            Kind::Ellipse => figures::oval(w, h),
            _ => tiny_skia::Rect::from_xywh(0.0, 0.0, w, h).map(PathBuilder::from_rect),
        };
        let side = |from: f32, to: f32| if to < from { -1.0 } else { 1.0 };
        path?.transform(Transform::from_row(side(a.x, b.x), 0.0, 0.0, side(a.y, b.y), a.x, a.y))
    }

    /// Where the text of a closed shape is centred.
    fn text_center(&self) -> Pt {
        let [a, b] = self.points[..] else { return Pt::default() };
        let (x, y) = if let Kind::Shape(shape) = self.kind { shape.middle() } else { (0.5, 0.5) };
        pt(a.x + (b.x - a.x) * x, a.y + (b.y - a.y) * y)
    }

    /// Half the width and height of a text stamp.
    fn label_reach(&self) -> (f32, f32) {
        let (w, _) = text::measure(&self.text, self.style.font_size);
        (w / 2.0 + self.style.font_size * 0.6, self.style.font_size * 0.85)
    }

    fn is_step(&self, numbering: Numbering) -> bool {
        self.kind == Kind::Step && self.style.numbering == numbering
    }

    fn step_radius(&self) -> f32 {
        self.style.font_size * 0.75
    }

    pub fn bounds(&self) -> Bounds {
        let first = self.points.first().copied().unwrap_or_default();
        match self.kind {
            Kind::Text => {
                let (w, h) = text::measure(&self.text, self.style.font_size);
                Bounds { min: first, max: pt(first.x + w.max(8.0), first.y + h.max(8.0)) }
            }
            Kind::Step => Bounds { min: first, max: first }.grow(self.step_radius()),
            Kind::Stamp(_) => Bounds { min: first, max: first }.grow(self.style.stamp_size / 2.0),
            Kind::Label => {
                let (x, y) = self.label_reach();
                Bounds { min: pt(first.x - x, first.y - y), max: pt(first.x + x, first.y + y) }
            }
            Kind::Highlight | Kind::Blur | Kind::Pixelate | Kind::Erase | Kind::Spotlight | Kind::Image => {
                Bounds::of(&self.points)
            }
            Kind::Arrow => Bounds::of(&self.points).grow(self.style.width * 2.5),
            _ => Bounds::of(&self.points).grow(self.style.width / 2.0),
        }
    }

    /// Whether a click at `p` should select the item. Outlined shapes are only
    /// hit on their outline, so things inside them stay reachable.
    pub fn hit(&self, p: Pt, tolerance: f32) -> bool {
        let reach = tolerance + self.style.width / 2.0;
        match self.kind {
            Kind::Line | Kind::Arrow | Kind::Pen => {
                let near = |w: &[Pt]| distance_to_segment(p, w[0], w[1]) <= reach;
                self.points.windows(2).any(near)
            }
            kind if kind.is_figure() => {
                let near = |[a, b]: &[(f32, f32); 2]| distance_to_segment(p, pt(a.0, a.1), pt(b.0, b.1)) <= reach;
                let solid = self.style.fill.is_some() || !self.text.is_empty();
                self.edges().iter().any(near) || (solid && self.encloses(p))
            }
            _ => self.bounds().grow(tolerance).contains(p),
        }
    }

    fn edges(&self) -> Vec<[(f32, f32); 2]> {
        self.outline().map(|path| figures::pieces(&path)).unwrap_or_default()
    }

    /// Whether the point is inside a closed shape, filled or not.
    pub fn encloses(&self, p: Pt) -> bool {
        // It is if a ray to the right crosses the outline an odd number of times.
        let crosses = |[a, b]: &&[(f32, f32); 2]| {
            (a.1 > p.y) != (b.1 > p.y) && p.x < (b.0 - a.0) * (p.y - a.1) / (b.1 - a.1) + a.0
        };
        self.kind.is_figure() && self.edges().iter().filter(crosses).count() % 2 == 1
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        for p in &mut self.points {
            *p = pt(p.x + dx, p.y + dy);
        }
    }

    /// What becomes of it if only these parts of the picture remain.
    fn within(self, parts: &[Rect]) -> Vec<Self> {
        let bounds = self.bounds();
        let touched = |part: &&Rect| bounds.common(part).is_some();
        let whole = |part: &Rect| bounds.common(part) == Some(bounds);
        match self.kind {
            // It changes everything else, wherever it is.
            Kind::Spotlight => vec![self],
            // They would mix what is there with the gaps, and leave it half visible.
            Kind::Blur | Kind::Pixelate | Kind::Erase if !parts.iter().any(whole) => {
                let pieces = parts.iter().filter_map(|part| bounds.common(part));
                pieces.map(|piece| Self { points: vec![piece.min, piece.max], ..self.clone() }).collect()
            }
            _ if parts.iter().any(|part| touched(&part)) => vec![self],
            _ => Vec::new(),
        }
    }

    /// Points the user can drag to resize the item.
    pub fn handles(&self) -> Vec<Pt> {
        match (self.kind, self.points.as_slice()) {
            (k, [a, b]) if k.is_box() => vec![*a, *b, pt(a.x, b.y), pt(b.x, a.y)],
            (k, [a, b]) if k.is_segment() => vec![*a, *b],
            (Kind::Stamp(_), _) => {
                let b = self.bounds();
                vec![b.min, b.max, pt(b.min.x, b.max.y), pt(b.max.x, b.min.y)]
            }
            _ => Vec::new(),
        }
    }

    pub fn drag_handle(&mut self, handle: usize, mut to: Pt) {
        if let Kind::Stamp(_) = self.kind {
            // Stamps keep their centre and proportions.
            let center = self.points[0];
            let reach = (to.x - center.x).abs().max((to.y - center.y).abs());
            self.style.stamp_size = (reach * 2.0).clamp(8.0, 4000.0);
            return;
        }
        if let (Some(picture), Some(fixed)) = (&self.picture, self.handles().get(handle ^ 1)) {
            // Pictures keep their proportions; the opposite corner stays.
            let (w, h) = (picture.width() as f32, picture.height() as f32);
            let (dx, dy) = (to.x - fixed.x, to.y - fixed.y);
            let scale = (dx.abs() / w).max(dy.abs() / h).max(8.0 / w.max(h));
            to = pt(fixed.x + (w * scale).copysign(dx), fixed.y + (h * scale).copysign(dy));
        }
        match handle {
            0 | 1 => self.points[handle] = to,
            2 => (self.points[0].x, self.points[1].y) = (to.x, to.y),
            3 => (self.points[1].x, self.points[0].y) = (to.x, to.y),
            _ => {}
        }
    }

    /// Too small to have been drawn on purpose.
    pub fn is_degenerate(&self) -> bool {
        match self.kind {
            Kind::Text | Kind::Label => self.text.trim().is_empty(),
            Kind::Step | Kind::Stamp(_) => false,
            Kind::Pen => self.points.len() < 2,
            _ => {
                let b = Bounds::of(&self.points);
                (b.max.x - b.min.x).max(b.max.y - b.min.y) < 3.0
            }
        }
    }

    fn draw(&self, canvas: &mut RgbaImage) {
        let (w, h) = canvas.dimensions();
        match self.kind {
            Kind::Blur | Kind::Pixelate | Kind::Erase => {
                if let Some(area) = self.bounds().pixels(w, h) {
                    match self.kind {
                        Kind::Blur => effects::blur(canvas, area, self.style.strength),
                        Kind::Pixelate => effects::pixelate(canvas, area, self.style.strength),
                        _ => effects::erase(canvas, area),
                    }
                }
                return;
            }
            Kind::Magnify => effects::magnify(canvas, Bounds::of(&self.points), self.style.times),
            _ => {}
        }
        let Some(mut pixmap) = PixmapMut::from_bytes(canvas, w, h) else { return };
        let [r, g, b] = self.style.color;
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color_rgba8(r, g, b, 255);
        let solid = |[r, g, b]: [u8; 3]| {
            let mut paint = Paint { anti_alias: true, ..Paint::default() };
            paint.set_color_rgba8(r, g, b, 255);
            paint
        };
        let mut stroke = Stroke {
            width: self.style.width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let id = Transform::identity();
        let bounds = Bounds::of(&self.points);
        let rect = tiny_skia::Rect::from_ltrb(bounds.min.x, bounds.min.y, bounds.max.x, bounds.max.y);

        match self.kind {
            Kind::Magnify => {
                let place = Transform::from_translate(bounds.min.x, bounds.min.y);
                if let Some(rim) = rect.and_then(|r| figures::oval(r.width(), r.height())) {
                    pixmap.stroke_path(&rim, &paint, &stroke, place, None);
                }
            }
            Kind::Rect | Kind::Ellipse | Kind::Shape(_) => {
                let Some(path) = self.outline() else { return };
                if let Some(fill) = self.style.fill {
                    pixmap.fill_path(&path, &solid(fill), FillRule::Winding, id, None);
                }
                if self.style.fill != Some(self.style.color) {
                    stroke.line_join = LineJoin::Miter;
                    pixmap.stroke_path(&path, &paint, &stroke, id, None);
                } else {
                    paint = solid(contrast(self.style.color));
                }
                self.draw_text(&mut pixmap, self.text_center(), &paint);
            }
            Kind::Stamp(stamp) => {
                let b = self.bounds();
                let place = Transform::from_translate(b.min.x, b.min.y);
                for (layer, path) in stamp.layers(self.style.stamp_size) {
                    let paint = match layer.tone {
                        Tone::Ink => solid(self.style.color),
                        Tone::Contrast => solid(contrast(self.style.color)),
                        Tone::Fixed(r, g, b) => solid([r, g, b]),
                    };
                    if layer.line > 0.0 {
                        stroke.width = layer.line * self.style.stamp_size / 100.0;
                        pixmap.stroke_path(&path, &paint, &stroke, place, None);
                    } else {
                        pixmap.fill_path(&path, &paint, FillRule::Winding, place, None);
                    }
                }
            }
            Kind::Label => {
                let [center] = self.points[..] else { return };
                stroke.width = self.style.font_size * 0.11;
                let (x, y) = self.label_reach();
                let (w, h, inset) = (2.0 * x, 2.0 * y, stroke.width / 2.0);
                let frame = Shape::default().outline(w - 2.0 * inset, h - 2.0 * inset);
                if let Some(frame) = frame {
                    let place = Transform::from_translate(center.x - x + inset, center.y - y + inset);
                    if let Some(fill) = self.style.fill {
                        pixmap.fill_path(&frame, &solid(fill), FillRule::Winding, place, None);
                        if fill == self.style.color {
                            paint = solid(contrast(fill));
                        }
                    }
                    pixmap.stroke_path(&frame, &solid(self.style.color), &stroke, place, None);
                }
                self.draw_text(&mut pixmap, center, &paint);
            }
            Kind::Highlight => {
                let Some(rect) = rect else { return };
                paint.blend_mode = BlendMode::Multiply;
                pixmap.fill_rect(rect, &paint, id, None);
            }
            Kind::Line | Kind::Arrow => {
                let [from, tip] = self.points[..] else { return };
                let length = (tip.x - from.x).hypot(tip.y - from.y);
                if length < 0.5 {
                    return;
                }
                let mut path = PathBuilder::new();
                path.move_to(from.x, from.y);
                if self.kind == Kind::Line {
                    path.line_to(tip.x, tip.y);
                } else {
                    let (ux, uy) = ((tip.x - from.x) / length, (tip.y - from.y) / length);
                    let head = (self.style.width * 4.5).max(12.0).min(length);
                    let half = head * 0.5;
                    let base = pt(tip.x - ux * head, tip.y - uy * head);
                    // Stop the shaft inside the head so its round cap stays hidden.
                    path.line_to(base.x + ux * head * 0.2, base.y + uy * head * 0.2);
                    let mut triangle = PathBuilder::new();
                    triangle.move_to(tip.x, tip.y);
                    triangle.line_to(base.x - uy * half, base.y + ux * half);
                    triangle.line_to(base.x + uy * half, base.y - ux * half);
                    triangle.close();
                    if let Some(triangle) = triangle.finish() {
                        pixmap.fill_path(&triangle, &paint, FillRule::Winding, id, None);
                    }
                }
                if let Some(path) = path.finish() {
                    pixmap.stroke_path(&path, &paint, &stroke, id, None);
                }
            }
            Kind::Pen => {
                let mut path = PathBuilder::new();
                let [first, rest @ ..] = &self.points[..] else { return };
                path.move_to(first.x, first.y);
                // Curves through segment midpoints smooth out mouse jitter.
                for pair in rest.windows(2) {
                    let mid = pt((pair[0].x + pair[1].x) / 2.0, (pair[0].y + pair[1].y) / 2.0);
                    path.quad_to(pair[0].x, pair[0].y, mid.x, mid.y);
                }
                if let Some(last) = rest.last() {
                    path.line_to(last.x, last.y);
                }
                if let Some(path) = path.finish() {
                    pixmap.stroke_path(&path, &paint, &stroke, id, None);
                }
            }
            Kind::Text => {
                let [at] = self.points[..] else { return };
                if let Some(path) = text::outline(&self.text, self.style.font_size, at.x, at.y) {
                    pixmap.fill_path(&path, &paint, FillRule::Winding, id, None);
                }
            }
            Kind::Step => {
                let [center] = self.points[..] else { return };
                let Some(circle) = PathBuilder::from_circle(center.x, center.y, self.step_radius()) else { return };
                pixmap.fill_path(&circle, &paint, FillRule::Winding, id, None);
                let label = self.style.numbering.format(self.number);
                let size = self.style.font_size * 0.85;
                // Long ones shrink to stay within the circle.
                let (width, _) = text::measure(&label, size);
                let size = size * (self.step_radius() * 1.6 / width.max(1.0)).min(1.0);
                draw_centered(&mut pixmap, &label, size, center, &solid(contrast(self.style.color)));
            }
            Kind::Blur | Kind::Pixelate | Kind::Erase => unreachable!("handled above"),
            Kind::Image => {
                let Some(picture) = &self.picture else { return };
                // Whole pixels keep it sharp.
                let (x, y) = (bounds.min.x.round(), bounds.min.y.round());
                let size = ((bounds.max.x - bounds.min.x).round(), (bounds.max.y - bounds.min.y).round());
                let scale = (size.0 / picture.width() as f32, size.1 / picture.height() as f32);
                let smaller = scale.0 < 1.0 && size.0 >= 1.0 && size.1 >= 1.0;
                let small = smaller.then(|| image::imageops::thumbnail(&**picture, size.0 as u32, size.1 as u32));
                let (shown, scale) = match &small {
                    Some(small) => (small, (1.0, 1.0)),
                    None => (&**picture, scale),
                };
                let quality = if scale == (1.0, 1.0) { FilterQuality::Nearest } else { FilterQuality::Bicubic };
                let how = PixmapPaint { quality, ..PixmapPaint::default() };
                let place = Transform::from_row(scale.0, 0.0, 0.0, scale.1, x, y);
                if let Some(shown) = PixmapRef::from_bytes(shown, shown.width(), shown.height()) {
                    pixmap.draw_pixmap(0, 0, shown, &how, place, None);
                }
            }
            // They work together, see [`Document::draw`].
            Kind::Spotlight => {}
        }
    }
}

impl Item {
    fn draw_text(&self, pixmap: &mut PixmapMut, center: Pt, paint: &Paint) {
        draw_centered(pixmap, &self.text, self.style.font_size, center, paint);
    }

    /// A small picture of the item for menus: `kind` in a square canvas.
    pub fn preview(kind: Kind, size: u32, color: [u8; 3]) -> RgbaImage {
        let (s, edge) = (size as f32, size as f32 * 0.1);
        let style = Style { color, width: (s / 18.0).max(1.0), stamp_size: s - 2.0, ..Style::default() };
        let points = match kind {
            Kind::Stamp(_) => vec![pt(s / 2.0, s / 2.0)],
            _ => vec![pt(edge, edge), pt(s - edge, s - edge)],
        };
        let mut canvas = RgbaImage::new(size, size);
        Item::new(kind, points, style).draw(&mut canvas);
        canvas
    }
}

/// Centres what is visible of the text, not the space it reserves.
fn draw_centered(pixmap: &mut PixmapMut, words: &str, size: f32, center: Pt, paint: &Paint) {
    if let Some(path) = text::outline(words, size, 0.0, 0.0) {
        let ink = path.bounds();
        let shift = Transform::from_translate(
            center.x - (ink.left() + ink.right()) / 2.0,
            center.y - (ink.top() + ink.bottom()) / 2.0,
        );
        pixmap.fill_path(&path, paint, FillRule::Winding, shift, None);
    }
}

/// Black or white, whichever is easier to read on a colour.
pub(crate) fn contrast([r, g, b]: [u8; 3]) -> [u8; 3] {
    let luma = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000;
    if luma > 160 {
        [0; 3]
    } else {
        [255; 3]
    }
}

fn distance_to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length2 = dx * dx + dy * dy;
    let t = if length2 > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / length2).clamp(0.0, 1.0) } else { 0.0 };
    (p.x - a.x - t * dx).hypot(p.y - a.y - t * dy)
}

#[derive(Clone)]
struct State {
    base: Arc<RgbaImage>,
    items: Vec<Item>,
}

pub struct Document {
    state: State,
    undo: Vec<State>,
    redo: Vec<State>,
    /// `base` plus the first `n` items, so that dragging the top one stays fast.
    below: Option<(usize, RgbaImage)>,
}

impl Document {
    pub fn new(mut image: RgbaImage) -> Self {
        effects::premultiply(&mut image);
        Self {
            state: State { base: Arc::new(image), items: Vec::new() },
            undo: Vec::new(),
            redo: Vec::new(),
            below: None,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.state.base.dimensions()
    }

    pub fn items(&self) -> &[Item] {
        &self.state.items
    }

    /// Mutable access to one item. Call [`checkpoint`](Self::checkpoint) first
    /// if the change should be undoable.
    pub fn item_mut(&mut self, index: usize) -> Option<&mut Item> {
        if self.below.as_ref().is_some_and(|(n, _)| *n > index) {
            self.below = None;
        }
        self.state.items.get_mut(index)
    }

    /// Makes the current state the one the next undo returns to.
    pub fn checkpoint(&mut self) {
        self.undo.push(self.state.clone());
        self.redo.clear();
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
    }

    /// Discards the latest checkpoint, restoring its state without a redo step.
    pub fn abandon(&mut self) {
        if let Some(state) = self.undo.pop() {
            self.state = state;
            self.below = None;
        }
    }

    pub fn add(&mut self, item: Item) -> usize {
        self.checkpoint();
        self.state.items.push(item);
        self.state.items.len() - 1
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.state.items.len() {
            self.checkpoint();
            self.state.items.remove(index);
            self.below = None;
        }
    }

    /// Cuts the image; annotations keep their place relative to the content.
    pub fn crop(&mut self, area: Rect) {
        let (w, h) = self.size();
        let Some(area) = area.intersect(&Rect::new(0, 0, w, h)) else { return };
        self.checkpoint();
        let base = image::imageops::crop_imm(&*self.state.base, area.x as u32, area.y as u32, area.w, area.h);
        self.state.base = Arc::new(base.to_image());
        for item in &mut self.state.items {
            item.translate(-area.x as f32, -area.y as f32);
        }
        self.below = None;
    }

    /// Parts of the picture as a document of its own, which cannot be undone to the
    /// whole. Between them, it is clear. `None` if no part is inside the picture.
    pub fn gathered(mut self, parts: &[Rect]) -> Option<Self> {
        let (parts, area) = output::reach(self.size(), parts)?;
        let base = output::gather(&self.state.base, &parts)?;
        let items = self.state.items.drain(..).flat_map(|item| item.within(&parts));
        let moved = items.map(|mut item| {
            item.translate(-area.x as f32, -area.y as f32);
            item
        });
        let state = State { base: Arc::new(base), items: moved.collect() };
        Some(Self { state, undo: Vec::new(), redo: Vec::new(), below: None })
    }

    /// Removes a strip that reaches across the whole height or else the whole
    /// width, and joins what is left. Annotations inside it go as well.
    pub fn cut_out(&mut self, strip: Rect) {
        let (w, h) = self.size();
        let Some(strip) = strip.intersect(&Rect::new(0, 0, w, h)) else { return };
        let columns = strip.h == h;
        let (from, to, end) = if columns { (strip.x, strip.right(), w) } else { (strip.y, strip.bottom(), h) };
        let removed = (to - from) as u32;
        if removed == end {
            return;
        }
        self.checkpoint();
        let base = &*self.state.base;
        let to = to as u32;
        let (size, before, after, place) = if columns {
            let after = image::imageops::crop_imm(base, to, 0, w - to, h);
            ((w - removed, h), image::imageops::crop_imm(base, 0, 0, from as u32, h), after, (from as i64, 0))
        } else {
            let after = image::imageops::crop_imm(base, 0, to, w, h - to);
            ((w, h - removed), image::imageops::crop_imm(base, 0, 0, w, from as u32), after, (0, from as i64))
        };
        let mut joined = RgbaImage::new(size.0, size.1);
        image::imageops::replace(&mut joined, &*before, 0, 0);
        image::imageops::replace(&mut joined, &*after, place.0, place.1);
        self.state.base = Arc::new(joined);

        let (from, to) = (from as f32, to as f32);
        let along = |p: Pt| if columns { p.x } else { p.y };
        self.state.items.retain(|item| {
            let b = item.bounds();
            along(b.min) < from || along(b.max) > to
        });
        let closed = |v: f32| if v >= to { v - (to - from) } else { v.min(from) };
        for p in self.state.items.iter_mut().flat_map(|item| &mut item.points) {
            *p = if columns { pt(closed(p.x), p.y) } else { pt(p.x, closed(p.y)) };
        }
        self.below = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(state) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.state, state));
            self.below = None;
        }
    }

    pub fn redo(&mut self) {
        if let Some(state) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.state, state));
            self.below = None;
        }
    }

    /// Topmost item at a position.
    pub fn hit(&self, p: Pt, tolerance: f32) -> Option<usize> {
        let topmost = |spotlight: bool| {
            let mut items = self.state.items.iter();
            items.rposition(|item| (item.kind == Kind::Spotlight) == spotlight && item.hit(p, tolerance))
        };
        // Spotlights are where other things are, so those come first.
        topmost(false).or_else(|| topmost(true))
    }

    fn steps(&self, numbering: Numbering) -> impl Iterator<Item = u32> + '_ {
        self.state.items.iter().filter(move |i| i.is_step(numbering)).map(|i| i.number)
    }

    /// The lowest number among the steps counted this way.
    pub fn first_step(&self, numbering: Numbering) -> Option<u32> {
        self.steps(numbering).min()
    }

    /// The number that continues the steps counted this way, or `start` for the first.
    pub fn next_step(&self, numbering: Numbering, start: u32) -> u32 {
        self.steps(numbering).max().map_or(start, |last| last + 1)
    }

    /// Lets the steps counted this way begin with `start`.
    pub fn start_steps(&mut self, numbering: Numbering, start: u32) {
        let Some(first) = self.first_step(numbering).filter(|first| *first != start) else { return };
        self.checkpoint();
        let steps = self.state.items.iter_mut().filter(|i| i.is_step(numbering));
        steps.for_each(|item| item.number = item.number - first + start);
        self.below = None;
    }

    /// Counts a step another way, and with it those that belong together. If
    /// there already are steps counted that way, only this one joins them.
    pub fn renumber(&mut self, index: usize, numbering: Numbering) {
        let Some(old) = self.state.items.get(index).map(|i| i.style.numbering) else { return };
        if old == numbering {
            return;
        }
        self.checkpoint();
        if self.first_step(numbering).is_some() {
            let next = self.next_step(numbering, 1);
            let item = &mut self.state.items[index];
            (item.number, item.style.numbering) = (next, numbering);
        } else {
            // Not everything can count from zero.
            let first = self.first_step(old).unwrap_or(1);
            let up = numbering.starts().start().saturating_sub(first);
            for item in self.state.items.iter_mut().filter(|i| i.is_step(old)) {
                item.style.numbering = numbering;
                item.number += up;
            }
        }
        self.below = None;
    }

    /// Changes how dark it gets around the spotlights, which is the same for all.
    pub fn darken(&mut self, percent: u32) {
        self.checkpoint();
        let spotlights = self.state.items.iter_mut().filter(|item| item.kind == Kind::Spotlight);
        spotlights.for_each(|item| item.style.dark = percent);
        self.below = None;
    }

    /// Draws some of the items. The first spotlight stands for all of them, and
    /// what is above it is not darkened.
    fn draw(&self, items: std::ops::Range<usize>, canvas: &mut RgbaImage) {
        let spotlights = || self.state.items.iter().filter(|item| item.kind == Kind::Spotlight);
        for index in items {
            let item = &self.state.items[index];
            if item.kind != Kind::Spotlight {
                item.draw(canvas);
            } else if spotlights().next().is_some_and(|first| std::ptr::eq(first, item)) {
                effects::darken_around(canvas, spotlights().map(Item::bounds), item.style.dark);
            }
        }
    }

    /// Draws everything. Alpha is premultiplied; use [`export`](Self::export)
    /// for files and the clipboard.
    pub fn render(&mut self) -> RgbaImage {
        let items = &self.state.items;
        let last = items.len().saturating_sub(1);
        let split = match items.last() {
            Some(item) if item.kind == Kind::Spotlight => {
                items.iter().position(|i| i.kind == item.kind).unwrap_or(last)
            }
            _ => last,
        };
        if self.below.as_ref().is_none_or(|(n, _)| *n != split) {
            let mut canvas = (*self.state.base).clone();
            self.draw(0..split, &mut canvas);
            self.below = Some((split, canvas));
        }
        let mut canvas = self.below.as_ref().expect("filled above").1.clone();
        self.draw(split..self.state.items.len(), &mut canvas);
        canvas
    }

    pub fn export(&mut self) -> RgbaImage {
        let mut image = self.render();
        effects::unpremultiply(&mut image);
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

    fn doc() -> Document {
        Document::new(RgbaImage::from_pixel(100, 80, WHITE))
    }

    fn boxed(kind: Kind, a: (f32, f32), b: (f32, f32)) -> Item {
        Item::new(kind, vec![pt(a.0, a.1), pt(b.0, b.1)], Style::default())
    }

    #[test]
    fn rectangle_outline_leaves_the_inside_untouched() {
        let mut doc = doc();
        doc.add(boxed(Kind::Rect, (70.0, 60.0), (20.0, 20.0)));
        let out = doc.render();
        assert_eq!(out.get_pixel(20, 40), &Rgba([230, 40, 40, 255]));
        assert_eq!(out.get_pixel(45, 40), &WHITE);
        assert_eq!(out.get_pixel(5, 5), &WHITE);
    }

    #[test]
    fn every_shape_and_stamp_is_drawn_and_can_be_hit() {
        for shape in Shape::all() {
            let mut item = boxed(Kind::Shape(shape), (10.0, 10.0), (90.0, 70.0));
            item.style.fill = Some([38, 122, 235]);
            let center = item.text_center();
            assert!(item.hit(center, 1.0), "{}", shape.name());
            let mut doc = doc();
            doc.add(item);
            let inside = doc.render().get_pixel(center.x as u32, center.y as u32).0;
            assert_eq!(inside, [38, 122, 235, 255], "{}", shape.name());
        }
        for stamp in Stamp::all() {
            let mut doc = doc();
            doc.add(Item::new(Kind::Stamp(stamp), vec![pt(50.0, 40.0)], Style::default()));
            assert!(doc.render().pixels().filter(|p| **p != WHITE).count() > 150, "{}", stamp.name());
            assert_eq!(doc.hit(pt(50.0, 40.0), 1.0), Some(0));
            let preview = Item::preview(Kind::Stamp(stamp), 24, [0, 0, 0]);
            assert!(preview.pixels().any(|p| p[3] > 0) && preview.pixels().any(|p| p[3] == 0));
        }
    }

    #[test]
    fn shapes_are_only_hit_where_they_are() {
        let triangle = Shape::all().nth(1).unwrap();
        let mut item = boxed(Kind::Shape(triangle), (0.0, 0.0), (80.0, 80.0));
        assert!(item.hit(pt(20.0, 40.0), 2.0), "on the slanted side");
        assert!(!item.hit(pt(40.0, 50.0), 2.0) && item.encloses(pt(40.0, 50.0)), "inside an outline");
        assert!(!item.hit(pt(5.0, 5.0), 2.0), "in the box but outside the triangle");
        item.style.fill = Some([0; 3]);
        assert!(item.hit(pt(40.0, 50.0), 2.0) && !item.hit(pt(5.0, 5.0), 2.0));
    }

    #[test]
    fn drawing_upwards_flips_the_shape() {
        let triangle = Kind::Shape(Shape::all().nth(1).unwrap());
        let solid = |a, b| {
            let mut doc = doc();
            let style = Style { fill: Some([230, 40, 40]), ..Style::default() };
            doc.add(Item { style, ..boxed(triangle, a, b) });
            let out = doc.render();
            (*out.get_pixel(25, 15) != WHITE, *out.get_pixel(25, 65) != WHITE)
        };
        assert_eq!(solid((10.0, 10.0), (90.0, 70.0)), (false, true));
        assert_eq!(solid((90.0, 70.0), (10.0, 10.0)), (true, false));
    }

    #[test]
    fn fill_and_outline_have_their_own_colours() {
        let mut doc = doc();
        let style = Style { fill: Some([255, 221, 51]), ..Style::default() };
        doc.add(Item { style, ..boxed(Kind::Rect, (20.0, 20.0), (70.0, 60.0)) });
        let out = doc.render();
        assert_eq!(out.get_pixel(20, 40), &Rgba([230, 40, 40, 255]));
        assert_eq!(out.get_pixel(45, 40), &Rgba([255, 221, 51, 255]));
    }

    #[test]
    fn own_stamps_keep_their_middle_and_proportions() {
        let picture = Arc::new(RgbaImage::from_pixel(80, 40, Rgba([0, 0, 200, 255])));
        let mut item = Item::stamped(picture.clone(), pt(50.0, 40.0), 40.0);
        assert_eq!((item.bounds().min, item.bounds().max), (pt(30.0, 30.0), pt(70.0, 50.0)));
        item.set_longer_side(60.0);
        assert_eq!((item.bounds().min, item.longer_side()), (pt(20.0, 25.0), 60.0));
        let mut doc = doc();
        doc.add(item);
        let out = doc.render();
        assert_eq!(out.pixels().filter(|p| **p != WHITE).count(), 60 * 30);
        assert_eq!(doc.items()[0].picture.as_ref().map(Arc::as_ptr), Some(Arc::as_ptr(&picture)));
    }

    #[test]
    fn stamps_are_resized_around_their_centre() {
        let mut item = Item::new(Kind::Stamp(Stamp::default()), vec![pt(50.0, 40.0)], Style::default());
        assert_eq!(item.bounds().min, pt(18.0, 8.0));
        item.drag_handle(1, pt(60.0, 45.0));
        assert_eq!((item.style.stamp_size, item.bounds().max), (20.0, pt(60.0, 50.0)));
    }

    #[test]
    fn pictures_are_placed_exactly_and_keep_their_proportions() {
        let half = Rgba([0, 0, 200, 128]);
        let picture = RgbaImage::from_fn(20, 10, |x, _| if x < 10 { Rgba([0, 90, 0, 255]) } else { half });
        let all = Rect::new(0, 0, 100, 80);
        let mut doc = doc();
        let at = doc.add(Item::image(picture, pt(50.0, 40.0), all));
        let out = doc.render();
        assert_eq!([(39, 40), (40, 35), (49, 44), (60, 40)].map(|(x, y)| out.get_pixel(x, y).0[0]), [255, 0, 0, 255]);
        let mixed = out.get_pixel(55, 40).0;
        assert!(mixed[0].abs_diff(127) < 2 && mixed[2].abs_diff(227) < 2, "{mixed:?}");

        for (handle, to, points) in [
            (1, pt(80.0, 40.0), (pt(40.0, 35.0), pt(80.0, 55.0))),
            (2, pt(20.0, 60.0), (pt(20.0, 35.0), pt(80.0, 65.0))),
        ] {
            let item = doc.item_mut(at).unwrap();
            item.drag_handle(handle, to);
            assert_eq!((item.points[0], item.points[1]), points);
        }
        assert_eq!(doc.render().get_pixel(45, 60).0, [0, 90, 0, 255]);

        // One that is too large is made to fit.
        let large = Item::image(RgbaImage::from_pixel(400, 100, half), pt(90.0, 40.0), all);
        assert_eq!((large.points[0], large.points[1]), (pt(0.0, 28.0), pt(100.0, 53.0)));
        doc.add(large);
        assert_eq!(doc.render().get_pixel(99, 52).0[3], 255);
    }

    #[test]
    fn every_kind_draws_something_and_tolerates_leaving_the_canvas() {
        for kind in [Kind::Rect, Kind::Ellipse, Kind::Line, Kind::Arrow, Kind::Highlight] {
            let mut doc = doc();
            doc.add(boxed(kind, (-30.0, -30.0), (60.0, 50.0)));
            assert!(doc.render().pixels().any(|p| *p != WHITE), "{kind:?}");
        }
        let mut doc = doc();
        doc.add(Item::new(Kind::Pen, vec![pt(5.0, 5.0), pt(30.0, 9.0), pt(200.0, 300.0)], Style::default()));
        assert!(doc.render().pixels().any(|p| *p != WHITE));
        for kind in [Kind::Blur, Kind::Pixelate, Kind::Erase, Kind::Magnify, Kind::Spotlight] {
            doc.add(boxed(kind, (-50.0, -50.0), (500.0, 500.0)));
            doc.add(boxed(kind, (300.0, 300.0), (500.0, 500.0)));
            doc.render();
        }
    }

    #[test]
    fn pixelate_and_blur_destroy_detail_only_inside_the_area() {
        for kind in [Kind::Pixelate, Kind::Blur] {
            let checker =
                RgbaImage::from_fn(100, 80, |x, y| if (x + y) % 2 == 0 { WHITE } else { Rgba([0, 0, 0, 255]) });
            let mut doc = Document::new(checker.clone());
            doc.add(boxed(kind, (20.0, 20.0), (60.0, 60.0)));
            let out = doc.render();
            assert!((100..156).contains(&out.get_pixel(40, 40)[0]), "{kind:?}: {:?}", out.get_pixel(40, 40));
            assert_eq!(out.get_pixel(19, 40), checker.get_pixel(19, 40));
            assert_eq!(out.get_pixel(60, 40), checker.get_pixel(60, 40));
        }
    }

    #[test]
    fn spotlights_work_together_below_what_comes_later() {
        let mut doc = doc();
        doc.add(boxed(Kind::Spotlight, (10.0, 10.0), (30.0, 30.0)));
        let mut arrow = boxed(Kind::Rect, (60.0, 5.0), (75.0, 20.0));
        arrow.style.fill = Some([230, 40, 40]);
        doc.add(arrow);
        doc.render();
        let second = doc.add(boxed(Kind::Spotlight, (50.0, 50.0), (60.0, 60.0)));
        let look = |doc: &mut Document| {
            let out = doc.render();
            [(20, 20), (55, 55), (75, 60), (67, 12), (40, 40)].map(|(x, y)| out.get_pixel(x, y).0[0])
        };
        let dark = look(&mut doc)[4];
        assert!((110..120).contains(&dark), "{dark}");
        assert_eq!(look(&mut doc), [255, 255, dark, 230, dark]);
        doc.item_mut(second).unwrap().translate(20.0, 5.0);
        assert_eq!(look(&mut doc), [255, dark, 255, 230, dark]);
        doc.item_mut(0).unwrap().translate(20.0, 20.0);
        assert_eq!(look(&mut doc), [dark, dark, 255, 230, 255]);
        doc.darken(0);
        assert_eq!(look(&mut doc), [255, 255, 255, 230, 255]);
        // What is inside one can still be selected.
        doc.add(boxed(Kind::Spotlight, (50.0, 0.0), (90.0, 40.0)));
        assert_eq!((doc.hit(pt(67.0, 12.0), 2.0), doc.hit(pt(55.0, 30.0), 2.0)), (Some(1), Some(3)));
    }

    #[test]
    fn undo_redo_and_abandon() {
        let mut doc = doc();
        doc.add(boxed(Kind::Rect, (10.0, 10.0), (50.0, 50.0)));
        doc.add(boxed(Kind::Line, (0.0, 0.0), (50.0, 50.0)));
        doc.undo();
        assert_eq!(doc.items().len(), 1);
        doc.redo();
        assert_eq!(doc.items().len(), 2);
        doc.checkpoint();
        doc.item_mut(0).unwrap().translate(5.0, 0.0);
        doc.abandon();
        assert_eq!(doc.items()[0].points[0], pt(10.0, 10.0));
        doc.undo();
        doc.add(boxed(Kind::Blur, (1.0, 1.0), (9.0, 9.0)));
        assert!(!doc.can_redo(), "a new edit invalidates the redo history");
    }

    #[test]
    fn editing_an_item_below_the_top_is_visible() {
        let mut doc = doc();
        doc.add(boxed(Kind::Rect, (10.0, 10.0), (30.0, 30.0)));
        doc.add(boxed(Kind::Rect, (60.0, 60.0), (70.0, 70.0)));
        doc.render();
        doc.item_mut(0).unwrap().translate(20.0, 0.0);
        let out = doc.render();
        assert_eq!(out.get_pixel(10, 20), &WHITE);
        assert_ne!(out.get_pixel(50, 20), &WHITE);
    }

    #[test]
    fn crop_moves_annotations_with_the_content() {
        let mut doc = doc();
        doc.add(boxed(Kind::Rect, (30.0, 30.0), (60.0, 60.0)));
        doc.crop(Rect::new(20, 10, 60, 500));
        assert_eq!(doc.size(), (60, 70));
        assert_eq!(doc.items()[0].points[0], pt(10.0, 20.0));
        doc.undo();
        assert_eq!(doc.size(), (100, 80));
        let part = doc.gathered(&[Rect::new(20, 10, 60, 500)]).unwrap();
        assert_eq!((part.size(), part.can_undo()), ((60, 70), false));
        assert_eq!(part.items()[0].points[0], pt(10.0, 20.0));
        assert!(part.gathered(&[Rect::new(500, 0, 10, 10)]).is_none());
    }

    #[test]
    fn annotations_stay_with_the_parts_that_are_kept() {
        let mut doc = doc();
        doc.add(boxed(Kind::Rect, (12.0, 12.0), (28.0, 28.0)));
        doc.add(boxed(Kind::Arrow, (25.0, 25.0), (75.0, 65.0)));
        doc.add(boxed(Kind::Ellipse, (60.0, 5.0), (90.0, 25.0)));
        doc.add(boxed(Kind::Spotlight, (60.0, 5.0), (90.0, 25.0)));
        // One in the upper left, one in the lower right.
        let mut doc = doc.gathered(&[Rect::new(10, 10, 30, 30), Rect::new(60, 50, 30, 30)]).unwrap();
        assert_eq!((doc.size(), doc.can_undo()), ((80, 70), false));
        let kinds: Vec<_> = doc.items().iter().map(|i| (i.kind, i.points[0])).collect();
        let kept = [(Kind::Rect, pt(2.0, 2.0)), (Kind::Arrow, pt(15.0, 15.0)), (Kind::Spotlight, pt(50.0, -5.0))];
        assert_eq!(kinds, kept);
        let out = doc.export();
        // Between them it is clear, also around a spotlight.
        assert_eq!(([out.get_pixel(5, 60)[3], out.get_pixel(70, 5)[3]]), [0, 0]);
        assert_eq!((out.get_pixel(25, 5)[3], out.get_pixel(25, 5)[0] < 255), (255, true));
        assert_eq!(out.get_pixel(40, 35)[3], 255, "the arrow goes across");
    }

    #[test]
    fn what_is_hidden_stays_hidden_in_every_part() {
        let words = |x: u32, y: u32| if (x / 2 + y / 2).is_multiple_of(2) { 0 } else { 255 };
        let page = RgbaImage::from_fn(100, 80, |x, y| Rgba([words(x, y), words(x, y), words(x, y), 255]));
        let parts = [Rect::new(0, 0, 40, 80), Rect::new(60, 0, 40, 80)];
        for kind in [Kind::Blur, Kind::Pixelate, Kind::Erase] {
            let mut doc = Document::new(page.clone());
            doc.add(boxed(kind, (20.0, 20.0), (80.0, 60.0)));
            doc.add(boxed(kind, (2.0, 2.0), (18.0, 18.0)));
            let mut doc = doc.gathered(&parts).unwrap();
            assert_eq!(doc.items().len(), 3, "one of them reaches into both parts");
            let out = doc.export();
            let grey = |x: u32| (20..60).map(|y| out.get_pixel(x, y)[0]).collect::<Vec<_>>();
            for x in [20, 30, 39, 60, 70, 79] {
                let (low, high) = (grey(x).into_iter().min().unwrap(), grey(x).into_iter().max().unwrap());
                assert!(high - low < 140, "{kind:?} {x}: {low} to {high}");
                assert!((20..60).all(|y| out.get_pixel(x, y)[3] == 255), "{kind:?} {x}");
            }
            assert!((40..60).all(|x| out.get_pixel(x, 40)[3] == 0), "{kind:?}");
        }
    }

    #[test]
    fn cutting_out_a_strip_joins_the_rest() {
        let numbered = RgbaImage::from_fn(100, 80, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let mut doc = Document::new(numbered);
        doc.add(boxed(Kind::Blur, (30.0, 5.0), (40.0, 15.0)));
        doc.add(boxed(Kind::Rect, (10.0, 20.0), (90.0, 60.0)));
        doc.add(boxed(Kind::Arrow, (90.0, 5.0), (35.0, 15.0)));
        doc.cut_out(Rect::new(25, 0, 25, 80));
        assert_eq!(doc.size(), (75, 80));
        let base = doc.state.base.clone();
        assert_eq!([0, 24, 25, 74].map(|x| base.get_pixel(x, 7).0[0]), [0, 24, 50, 99]);
        // The blurred area was inside the strip; the arrow pointed into it.
        let points: Vec<_> = doc.items().iter().map(|i| (i.points[0], i.points[1])).collect();
        assert_eq!(points, [(pt(10.0, 20.0), pt(65.0, 60.0)), (pt(65.0, 5.0), pt(25.0, 15.0))]);

        doc.cut_out(Rect::new(0, 70, 75, 10));
        assert_eq!((doc.size(), doc.state.base.get_pixel(60, 69).0[1]), ((75, 70), 69));
        doc.cut_out(Rect::new(0, 0, 75, 5));
        assert_eq!((doc.size(), doc.state.base.get_pixel(60, 0).0[1]), ((75, 65), 5));
        doc.cut_out(Rect::new(0, 0, 75, 65));
        assert_eq!(doc.size(), (75, 65), "something has to remain");
        (0..3).for_each(|_| doc.undo());
        assert_eq!((doc.size(), doc.items().len()), ((100, 80), 3));
    }

    #[test]
    fn hit_testing_prefers_the_topmost_and_respects_outlines() {
        let mut doc = doc();
        doc.add(boxed(Kind::Rect, (10.0, 10.0), (70.0, 70.0)));
        doc.add(boxed(Kind::Blur, (5.0, 5.0), (20.0, 20.0)));
        assert_eq!(doc.hit(pt(10.0, 10.0), 3.0), Some(1));
        assert_eq!(doc.hit(pt(70.0, 40.0), 3.0), Some(0));
        assert_eq!(doc.hit(pt(40.0, 40.0), 3.0), None);
        let line = boxed(Kind::Line, (0.0, 0.0), (50.0, 50.0));
        assert!(line.hit(pt(25.0, 27.0), 2.0) && !line.hit(pt(25.0, 45.0), 2.0));
    }

    #[test]
    fn dragging_each_handle_moves_that_corner() {
        for handle in 0..4 {
            let mut item = boxed(Kind::Rect, (10.0, 20.0), (30.0, 40.0));
            item.drag_handle(handle, pt(1.0, 2.0));
            assert_eq!(item.handles()[handle], pt(1.0, 2.0));
        }
    }

    #[test]
    fn step_numbers_increase() {
        let mut doc = doc();
        assert_eq!(doc.next_step(Numbering::Decimal, 1), 1);
        step(&mut doc, Numbering::Decimal);
        assert_eq!(doc.next_step(Numbering::Decimal, 1), 2);
        assert_ne!(doc.render().get_pixel(35, 40), &WHITE);
    }

    fn step(doc: &mut Document, numbering: Numbering) -> usize {
        let style = Style { numbering, ..Style::default() };
        let item = Item { number: doc.next_step(numbering, 1), ..Item::new(Kind::Step, vec![pt(50.0, 40.0)], style) };
        doc.add(item)
    }

    fn labels(doc: &Document) -> Vec<String> {
        doc.items().iter().map(|i| i.style.numbering.format(i.number)).collect()
    }

    #[test]
    fn steps_can_start_anywhere() {
        let mut doc = doc();
        assert_eq!((doc.first_step(Numbering::Decimal), doc.next_step(Numbering::Decimal, 7)), (None, 7));
        doc.start_steps(Numbering::Decimal, 3);
        assert!(!doc.can_undo());
        for numbering in [Numbering::Decimal, Numbering::Upper, Numbering::Decimal, Numbering::Decimal] {
            step(&mut doc, numbering);
        }
        // Only those that belong together move.
        doc.start_steps(Numbering::Decimal, 9);
        assert_eq!(labels(&doc), ["9", "A", "10", "11"]);
        assert_eq!((doc.first_step(Numbering::Decimal), doc.next_step(Numbering::Decimal, 1)), (Some(9), 12));
        doc.undo();
        assert_eq!(labels(&doc), ["1", "A", "2", "3"]);
        doc.start_steps(Numbering::Decimal, 0);
        assert_eq!(labels(&doc), ["0", "A", "1", "2"]);
        // Letters have no zero.
        doc.renumber(0, Numbering::LowerRoman);
        assert_eq!(labels(&doc), ["i", "A", "ii", "iii"]);
    }

    #[test]
    fn steps_that_belong_together_change_together() {
        let mut doc = doc();
        for _ in 0..3 {
            step(&mut doc, Numbering::Decimal);
        }
        doc.renumber(1, Numbering::Upper);
        assert_eq!(labels(&doc), ["A", "B", "C"]);
        doc.undo();
        assert_eq!(labels(&doc), ["1", "2", "3"]);
        // Another way of counting starts from the beginning.
        step(&mut doc, Numbering::LowerRoman);
        step(&mut doc, Numbering::LowerRoman);
        assert_eq!(labels(&doc), ["1", "2", "3", "i", "ii"]);
        doc.renumber(2, Numbering::LowerRoman);
        assert_eq!(labels(&doc), ["1", "2", "iii", "i", "ii"]);
    }

    #[test]
    fn long_step_numbers_stay_inside_the_circle() {
        let mut item = Item::new(Kind::Step, vec![pt(50.0, 40.0)], Style::default());
        item.style.numbering = Numbering::UpperRoman;
        item.number = 88;
        // Light enough for black digits, which show against the white around it.
        item.style.color = [255, 221, 51];
        let radius = item.step_radius();
        let mut doc = doc();
        doc.add(item);
        let out = doc.render();
        let dark = out.enumerate_pixels().filter(|(.., p)| p[0] < 128);
        let far = dark.map(|(x, y, _)| (x as f32 - 50.0).hypot(y as f32 - 40.0)).fold(0.0, f32::max);
        assert!(far > 5.0 && far < radius, "reaches {far} of {radius}");
    }

    #[test]
    fn transparency_survives_a_round_trip() {
        let mut doc = Document::new(RgbaImage::from_pixel(4, 4, Rgba([200, 100, 50, 128])));
        let p = *doc.export().get_pixel(1, 1);
        assert_eq!(p[3], 128);
        assert!((p[0] as i32 - 200).abs() <= 1 && (p[2] as i32 - 50).abs() <= 1);
    }
}
