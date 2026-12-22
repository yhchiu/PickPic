//! The annotation document: shapes over an image, with undo and rendering. The
//! editor preview and the exported file both come from [`Document::render`].

use crate::{text, Rect};
use image::RgbaImage;
use std::sync::Arc;
use tiny_skia::{BlendMode, Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};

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
}

impl Kind {
    /// Shapes defined by two opposite corners.
    pub fn is_box(self) -> bool {
        matches!(self, Kind::Rect | Kind::Ellipse | Kind::Highlight | Kind::Blur | Kind::Pixelate)
    }

    fn is_segment(self) -> bool {
        matches!(self, Kind::Line | Kind::Arrow)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub color: [u8; 3],
    pub filled: bool,
    pub width: f32,
    pub font_size: f32,
    /// Blur radius or pixelation block size.
    pub strength: u32,
}

impl Default for Style {
    fn default() -> Self {
        Self { color: [230, 40, 40], filled: false, width: 4.0, font_size: 28.0, strength: 12 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub points: Vec<Pt>,
    pub style: Style,
    pub text: String,
    pub number: u32,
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

    /// Whole pixels covered, limited to an image of the given size.
    fn pixels(&self, width: u32, height: u32) -> Option<Rect> {
        let (x, y) = (self.min.x.round() as i32, self.min.y.round() as i32);
        let (r, b) = (self.max.x.round() as i32, self.max.y.round() as i32);
        Rect::new(x, y, (r - x).max(0) as u32, (b - y).max(0) as u32).intersect(&Rect::new(0, 0, width, height))
    }
}

impl Item {
    pub fn new(kind: Kind, points: Vec<Pt>, style: Style) -> Self {
        Self { kind, points, style, text: String::new(), number: 0 }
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
            Kind::Highlight | Kind::Blur | Kind::Pixelate => Bounds::of(&self.points),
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
            Kind::Rect if !self.style.filled => {
                let b = Bounds::of(&self.points);
                b.grow(reach).contains(p) && !b.grow(-reach).contains(p)
            }
            Kind::Ellipse => {
                let b = Bounds::of(&self.points);
                let inside = |b: Bounds| {
                    let (rx, ry) = ((b.max.x - b.min.x) / 2.0, (b.max.y - b.min.y) / 2.0);
                    if rx <= 0.0 || ry <= 0.0 {
                        return false;
                    }
                    let (dx, dy) = ((p.x - b.min.x - rx) / rx, (p.y - b.min.y - ry) / ry);
                    dx * dx + dy * dy <= 1.0
                };
                inside(b.grow(reach)) && (self.style.filled || !inside(b.grow(-reach)))
            }
            _ => self.bounds().grow(tolerance).contains(p),
        }
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        for p in &mut self.points {
            *p = pt(p.x + dx, p.y + dy);
        }
    }

    /// Points the user can drag to resize the item.
    pub fn handles(&self) -> Vec<Pt> {
        match (self.kind, self.points.as_slice()) {
            (k, [a, b]) if k.is_box() => vec![*a, *b, pt(a.x, b.y), pt(b.x, a.y)],
            (k, [a, b]) if k.is_segment() => vec![*a, *b],
            _ => Vec::new(),
        }
    }

    pub fn drag_handle(&mut self, handle: usize, to: Pt) {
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
            Kind::Text => self.text.trim().is_empty(),
            Kind::Step => false,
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
            Kind::Blur | Kind::Pixelate => {
                if let Some(area) = self.bounds().pixels(w, h) {
                    if self.kind == Kind::Blur {
                        blur(canvas, area, self.style.strength);
                    } else {
                        pixelate(canvas, area, self.style.strength);
                    }
                }
                return;
            }
            _ => {}
        }
        let Some(mut pixmap) = PixmapMut::from_bytes(canvas, w, h) else { return };
        let [r, g, b] = self.style.color;
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color_rgba8(r, g, b, 255);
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
            Kind::Rect | Kind::Ellipse => {
                let Some(rect) = rect else { return };
                let path = if self.kind == Kind::Rect {
                    Some(PathBuilder::from_rect(rect))
                } else {
                    PathBuilder::from_oval(rect)
                };
                let Some(path) = path else { return };
                if self.style.filled {
                    pixmap.fill_path(&path, &paint, FillRule::Winding, id, None);
                } else {
                    stroke.line_join = LineJoin::Miter;
                    pixmap.stroke_path(&path, &paint, &stroke, id, None);
                }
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
                let label = self.number.to_string();
                let size = self.style.font_size * if label.len() > 2 { 0.6 } else { 0.85 };
                if let Some(path) = text::outline(&label, size, 0.0, 0.0) {
                    let ink = path.bounds();
                    let shift = Transform::from_translate(
                        center.x - (ink.left() + ink.right()) / 2.0,
                        center.y - (ink.top() + ink.bottom()) / 2.0,
                    );
                    let luma = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000;
                    paint.set_color(if luma > 160 { Color::BLACK } else { Color::WHITE });
                    pixmap.fill_path(&path, &paint, FillRule::Winding, shift, None);
                }
            }
            Kind::Blur | Kind::Pixelate => unreachable!("handled above"),
        }
    }
}

fn distance_to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length2 = dx * dx + dy * dy;
    let t = if length2 > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / length2).clamp(0.0, 1.0) } else { 0.0 };
    (p.x - a.x - t * dx).hypot(p.y - a.y - t * dy)
}

fn pixelate(canvas: &mut RgbaImage, area: Rect, block: u32) {
    let block = block.max(2);
    for by in (0..area.h).step_by(block as usize) {
        for bx in (0..area.w).step_by(block as usize) {
            let (w, h) = (block.min(area.w - bx), block.min(area.h - by));
            let (x0, y0) = (area.x as u32 + bx, area.y as u32 + by);
            let mut sum = [0u32; 4];
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    let p = canvas.get_pixel(x, y);
                    (0..4).for_each(|c| sum[c] += p[c] as u32);
                }
            }
            let mean = image::Rgba(sum.map(|s| (s / (w * h)) as u8));
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    canvas.put_pixel(x, y, mean);
                }
            }
        }
    }
}

/// Three box blurs approximate a Gaussian. Only pixels inside the area are read,
/// so nothing bleeds in from outside.
fn blur(canvas: &mut RgbaImage, area: Rect, radius: u32) {
    let mut part = image::imageops::crop_imm(canvas, area.x as u32, area.y as u32, area.w, area.h).to_image();
    let (w, h, r) = (area.w as usize, area.h as usize, radius.max(1) as usize);
    let mut line = vec![[0u8; 4]; w.max(h)];
    let mut pass = |data: &mut [u8], start: usize, step: usize, len: usize| {
        for (i, slot) in line[..len].iter_mut().enumerate() {
            let at = start + i * step;
            slot.copy_from_slice(&data[at..at + 4]);
        }
        let mut sum = [0u32; 4];
        let mut count = 0u32;
        for p in &line[..r.min(len)] {
            (0..4).for_each(|c| sum[c] += p[c] as u32);
            count += 1;
        }
        for i in 0..len {
            if i + r < len {
                (0..4).for_each(|c| sum[c] += line[i + r][c] as u32);
                count += 1;
            }
            if i > r {
                (0..4).for_each(|c| sum[c] -= line[i - r - 1][c] as u32);
                count -= 1;
            }
            let at = start + i * step;
            (0..4).for_each(|c| data[at + c] = ((sum[c] + count / 2) / count) as u8);
        }
    };
    for _ in 0..3 {
        for y in 0..h {
            pass(&mut part, y * w * 4, 4, w);
        }
        for x in 0..w {
            pass(&mut part, x * 4, w * 4, h);
        }
    }
    image::imageops::replace(canvas, &part, area.x as i64, area.y as i64);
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
    /// `base` plus the first `n` items, so dragging the top item stays fast.
    below: Option<(usize, RgbaImage)>,
}

impl Document {
    pub fn new(mut image: RgbaImage) -> Self {
        premultiply(&mut image);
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
        self.state.items.iter().rposition(|item| item.hit(p, tolerance))
    }

    pub fn next_step(&self) -> u32 {
        self.state.items.iter().filter(|i| i.kind == Kind::Step).map(|i| i.number).max().unwrap_or(0) + 1
    }

    /// Draws everything. Alpha is premultiplied; use [`export`](Self::export)
    /// for files and the clipboard.
    pub fn render(&mut self) -> RgbaImage {
        let split = self.state.items.len().saturating_sub(1);
        if self.below.as_ref().is_none_or(|(n, _)| *n != split) {
            let mut canvas = (*self.state.base).clone();
            self.state.items[..split].iter().for_each(|item| item.draw(&mut canvas));
            self.below = Some((split, canvas));
        }
        let mut canvas = self.below.as_ref().expect("filled above").1.clone();
        self.state.items[split..].iter().for_each(|item| item.draw(&mut canvas));
        canvas
    }

    pub fn export(&mut self) -> RgbaImage {
        let mut image = self.render();
        for p in image.pixels_mut().filter(|p| p[3] != 255 && p[3] != 0) {
            let a = p[3] as u32;
            (0..3).for_each(|c| p[c] = ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8);
        }
        image
    }
}

fn premultiply(image: &mut RgbaImage) {
    for p in image.pixels_mut().filter(|p| p[3] != 255) {
        let a = p[3] as u32;
        (0..3).for_each(|c| p[c] = ((p[c] as u32 * a + 127) / 255) as u8);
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
    fn every_kind_draws_something_and_tolerates_leaving_the_canvas() {
        for kind in [Kind::Rect, Kind::Ellipse, Kind::Line, Kind::Arrow, Kind::Highlight] {
            let mut doc = doc();
            doc.add(boxed(kind, (-30.0, -30.0), (60.0, 50.0)));
            assert!(doc.render().pixels().any(|p| *p != WHITE), "{kind:?}");
        }
        let mut doc = doc();
        doc.add(Item::new(Kind::Pen, vec![pt(5.0, 5.0), pt(30.0, 9.0), pt(200.0, 300.0)], Style::default()));
        assert!(doc.render().pixels().any(|p| *p != WHITE));
        for kind in [Kind::Blur, Kind::Pixelate] {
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
        assert_eq!(doc.next_step(), 1);
        let mut item = Item::new(Kind::Step, vec![pt(50.0, 40.0)], Style::default());
        item.number = doc.next_step();
        doc.add(item);
        assert_eq!(doc.next_step(), 2);
        assert_ne!(doc.render().get_pixel(35, 40), &WHITE);
    }

    #[test]
    fn transparency_survives_a_round_trip() {
        let mut doc = Document::new(RgbaImage::from_pixel(4, 4, Rgba([200, 100, 50, 128])));
        let p = *doc.export().get_pixel(1, 1);
        assert_eq!(p[3], 128);
        assert!((p[0] as i32 - 200).abs() <= 1 && (p[2] as i32 - 50).abs() <= 1);
    }
}
