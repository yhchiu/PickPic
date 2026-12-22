//! Draws egui's output on the CPU.
//!
//! OpenGL cannot be relied on: Windows 7 without a vendor driver, in a virtual
//! machine or over Remote Desktop offers version 1.1 only. The interface is
//! mostly text, flat rectangles and unscaled screenshots, all of which have fast
//! paths here.

use egui::epaint::{textures::TexturesDelta, ClippedPrimitive, ImageData, Mesh, Primitive, Vertex};
use egui::{Color32, TextureId};
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::Arc;

/// Images shown by a view, drawn without copying them into egui.
#[derive(Default)]
pub struct Pictures(HashMap<u64, Texture>);

impl Pictures {
    pub fn set(&mut self, id: u64, image: Arc<RgbaImage>) -> TextureId {
        self.0.insert(id, Texture::new(image));
        TextureId::User(id)
    }

    pub fn has(&self, id: u64) -> bool {
        self.0.contains_key(&id)
    }

    pub fn remove(&mut self, id: u64) {
        self.0.remove(&id);
    }
}

struct Texture {
    image: Arc<RgbaImage>,
    opaque: bool,
}

impl Texture {
    fn new(image: Arc<RgbaImage>) -> Self {
        let opaque = image.as_raw().as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        Self { image, opaque }
    }

    fn texel(&self, x: i32, y: i32) -> [u8; 4] {
        let (w, h) = self.image.dimensions();
        let at = (y.clamp(0, h as i32 - 1) as usize * w as usize + x.clamp(0, w as i32 - 1) as usize) * 4;
        let p = &self.image.as_raw()[at..at + 4];
        [p[0], p[1], p[2], p[3]]
    }

    fn nearest(&self, u: f32, v: f32) -> [u8; 4] {
        self.texel(u.floor() as i32, v.floor() as i32)
    }

    fn bilinear(&self, u: f32, v: f32) -> [u8; 4] {
        let (u, v) = (u - 0.5, v - 0.5);
        let (x, y) = (u.floor(), v.floor());
        let (fx, fy) = (((u - x) * 256.0) as u32, ((v - y) * 256.0) as u32);
        let (x, y) = (x as i32, y as i32);
        let corners = [self.texel(x, y), self.texel(x + 1, y), self.texel(x, y + 1), self.texel(x + 1, y + 1)];
        let weights = [(256 - fx) * (256 - fy), fx * (256 - fy), (256 - fx) * fy, fx * fy];
        std::array::from_fn(|c| {
            let sum: u32 = corners.iter().zip(weights).map(|(p, w)| p[c] as u32 * w).sum();
            ((sum + 32768) >> 16) as u8
        })
    }

    /// Averages the texels a shrunken pixel covers.
    fn average(&self, u: f32, v: f32, step_u: f32, step_v: f32) -> [u8; 4] {
        let n = (step_u.max(step_v).ceil() as i32).clamp(2, 6);
        let mut sum = [0u32; 4];
        for j in 0..n {
            for i in 0..n {
                let offset = |k: i32| (k as f32 + 0.5) / n as f32 - 0.5;
                let p = self.nearest(u + offset(i) * step_u, v + offset(j) * step_v);
                (0..4).for_each(|c| sum[c] += p[c] as u32);
            }
        }
        let count = (n * n) as u32;
        sum.map(|s| ((s + count / 2) / count) as u8)
    }
}

/// Pixels as `0x00RRGGBB`, the layout softbuffer expects.
pub struct Target<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
}

/// Half-open pixel ranges a primitive may touch.
#[derive(Clone, Copy)]
struct Clip {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

#[derive(Default)]
pub struct Raster {
    managed: HashMap<TextureId, Texture>,
}

impl Raster {
    /// Applies texture updates. Freed textures are dropped by [`Self::free`]
    /// after painting, as egui requires.
    pub fn update(&mut self, delta: &TexturesDelta) {
        for (id, changes) in &delta.set {
            for change in changes {
                let ImageData::Color(source) = &change.image;
                let [w, h] = source.resolution();
                let bytes: Vec<u8> = source.pixels().iter().flat_map(|c| c.to_array()).collect();
                let Some(patch) = RgbaImage::from_raw(w as u32, h as u32, bytes) else { continue };
                match (change.pos, self.managed.get_mut(id)) {
                    (Some([x, y]), Some(texture)) => {
                        image::imageops::replace(Arc::make_mut(&mut texture.image), &patch, x as i64, y as i64);
                    }
                    _ => {
                        self.managed.insert(*id, Texture { image: Arc::new(patch), opaque: false });
                    }
                }
            }
        }
    }

    pub fn free(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.managed.remove(id);
        }
    }

    pub fn paint(&self, target: &mut Target, scale: f32, primitives: &[ClippedPrimitive], pictures: &Pictures) {
        for ClippedPrimitive { clip_rect, primitive } in primitives {
            let clip = Clip {
                x0: ((clip_rect.min.x * scale).round() as i32).clamp(0, target.width as i32),
                y0: ((clip_rect.min.y * scale).round() as i32).clamp(0, target.height as i32),
                x1: ((clip_rect.max.x * scale).round() as i32).clamp(0, target.width as i32),
                y1: ((clip_rect.max.y * scale).round() as i32).clamp(0, target.height as i32),
            };
            if clip.x0 >= clip.x1 || clip.y0 >= clip.y1 {
                continue;
            }
            let Primitive::Mesh(mesh) = primitive else { continue };
            let texture = match mesh.texture_id {
                TextureId::User(id) => pictures.0.get(&id),
                managed => self.managed.get(&managed),
            };
            if let Some(texture) = texture {
                draw_mesh(target, clip, scale, mesh, texture);
            }
        }
    }
}

fn draw_mesh(target: &mut Target, clip: Clip, scale: f32, mesh: &Mesh, texture: &Texture) {
    let scaled = |i: u32| {
        let mut v = mesh.vertices[i as usize];
        v.pos = (v.pos.to_vec2() * scale).to_pos2();
        v
    };
    let mut rest = &mesh.indices[..];
    while let [a, b, c, tail @ ..] = rest {
        if let [d, e, f, after @ ..] = tail {
            // How egui emits rectangles, and with them all glyphs and images.
            if b == e && c == d {
                let quad = [scaled(*a), scaled(*b), scaled(*c), scaled(*f)];
                if is_aligned(&quad) {
                    draw_rect(target, clip, &quad[0], &quad[3], texture);
                    rest = after;
                    continue;
                }
            }
        }
        draw_triangle(target, clip, [scaled(*a), scaled(*b), scaled(*c)], texture);
        rest = tail;
    }
}

fn is_aligned([lt, rt, lb, rb]: &[Vertex; 4]) -> bool {
    let square = |f: fn(&Vertex) -> egui::Pos2| {
        let (lt, rt, lb, rb) = (f(lt), f(rt), f(lb), f(rb));
        lt.y == rt.y && lb.y == rb.y && lt.x == lb.x && rt.x == rb.x
    };
    square(|v| v.pos) && square(|v| v.uv) && lt.color == rt.color && lt.color == lb.color && lt.color == rb.color
}

/// First pixel whose centre is at or after `edge`.
fn first_pixel(edge: f32) -> i32 {
    (edge - 0.5).ceil() as i32
}

fn mul(a: u8, b: u8) -> u8 {
    let t = a as u32 * b as u32 + 128;
    ((t + (t >> 8)) >> 8) as u8
}

fn tint(texel: [u8; 4], color: Color32) -> [u8; 4] {
    if color == Color32::WHITE {
        return texel;
    }
    let c = color.to_array();
    std::array::from_fn(|i| mul(texel[i], c[i]))
}

fn pack(p: [u8; 4]) -> u32 {
    (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32
}

/// Source-over with a premultiplied source.
#[inline]
fn blend(dst: u32, src: [u8; 4]) -> u32 {
    match src[3] {
        255 => pack(src),
        0 if src == [0; 4] => dst,
        a => {
            let keep = 255 - a as u32;
            let part = |v: u32| {
                let t = v * keep + 0x0080_0080;
                ((t + ((t >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff
            };
            let (rb, g) = (part(dst & 0x00ff_00ff), part((dst >> 8) & 0xff));
            // Additive colours (alpha 0) may exceed the range, so saturate.
            let add = |shift: u32, base: u32, s: u8| (((base >> shift) & 0xff) + s as u32).min(255) << shift;
            add(16, rb, src[0]) | add(8, g << 8, src[1]) | add(0, rb, src[2])
        }
    }
}

fn fill(row: &mut [u32], color: [u8; 4]) {
    if color[3] == 255 {
        row.fill(pack(color));
    } else if color != [0; 4] {
        row.iter_mut().for_each(|d| *d = blend(*d, color));
    }
}

fn draw_rect(target: &mut Target, clip: Clip, min: &Vertex, max: &Vertex, texture: &Texture) {
    let (x0, x1) = (first_pixel(min.pos.x).max(clip.x0), first_pixel(max.pos.x).min(clip.x1));
    let (y0, y1) = (first_pixel(min.pos.y).max(clip.y0), first_pixel(max.pos.y).min(clip.y1));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let (tw, th) = (texture.image.width() as f32, texture.image.height() as f32);
    let color = min.color;
    let width = target.width;
    let mut rows = target.pixels[y0 as usize * width..y1 as usize * width].chunks_exact_mut(width);
    let mut row = || &mut rows.next().expect("y range is clipped")[x0 as usize..x1 as usize];

    if min.uv == max.uv {
        let color = tint(texture.nearest(min.uv.x * tw, min.uv.y * th), color);
        (y0..y1).for_each(|_| fill(row(), color));
        return;
    }
    let step_u = (max.uv.x - min.uv.x) * tw / (max.pos.x - min.pos.x);
    let step_v = (max.uv.y - min.uv.y) * th / (max.pos.y - min.pos.y);
    let u_at = |x: i32| min.uv.x * tw + (x as f32 + 0.5 - min.pos.x) * step_u;
    let v_at = |y: i32| min.uv.y * th + (y as f32 + 0.5 - min.pos.y) * step_v;
    let unscaled = (step_u - 1.0).abs() < 1e-3 && (step_v - 1.0).abs() < 1e-3;
    let shrunk = step_u.abs() > 1.4 || step_v.abs() > 1.4;
    let enlarged = step_u.abs() < 0.51 && step_v.abs() < 0.51;

    // A screenshot at its natural size: convert whole rows.
    let left = u_at(x0).floor();
    let inside = left >= 0.0 && left + (x1 - x0) as f32 <= tw && v_at(y0) >= 0.0 && v_at(y1 - 1) < th;
    if unscaled && inside && texture.opaque && color == Color32::WHITE {
        let raw = texture.image.as_raw();
        for y in y0..y1 {
            let at = (v_at(y) as usize * tw as usize + left as usize) * 4;
            for (dst, src) in row().iter_mut().zip(raw[at..].as_chunks::<4>().0) {
                *dst = (src[0] as u32) << 16 | (src[1] as u32) << 8 | src[2] as u32;
            }
        }
        return;
    }
    for y in y0..y1 {
        let v = v_at(y);
        for (x, dst) in (x0..x1).zip(row()) {
            let u = u_at(x);
            let texel = if unscaled || enlarged {
                texture.nearest(u, v)
            } else if shrunk {
                texture.average(u, v, step_u.abs(), step_v.abs())
            } else {
                texture.bilinear(u, v)
            };
            *dst = blend(*dst, tint(texel, color));
        }
    }
}

fn draw_triangle(target: &mut Target, clip: Clip, v: [Vertex; 3], texture: &Texture) {
    let ys = v.map(|v| v.pos.y);
    let top = first_pixel(ys[0].min(ys[1]).min(ys[2])).max(clip.y0);
    let bottom = first_pixel(ys[0].max(ys[1]).max(ys[2])).min(clip.y1);
    let (tw, th) = (texture.image.width() as f32, texture.image.height() as f32);
    let flat_uv = v[0].uv == v[1].uv && v[0].uv == v[2].uv;
    let flat_color = v[0].color == v[1].color && v[0].color == v[2].color;
    let base = texture.nearest(v[0].uv.x * tw, v[0].uv.y * th);

    // Ordering the ends of every edge the same way makes neighbours compute the
    // identical crossing, so shared edges neither overlap nor leave gaps.
    let edges = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| {
        let (a, b) = (v[a].pos, v[b].pos);
        if (a.y, a.x) <= (b.y, b.x) {
            (a, b)
        } else {
            (b, a)
        }
    });
    let area = (v[1].pos - v[0].pos).rot90().dot(v[2].pos - v[0].pos);
    if area == 0.0 || !area.is_finite() {
        return;
    }
    for y in top..bottom {
        let center = y as f32 + 0.5;
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        for (a, b) in &edges {
            if a.y <= center && center < b.y {
                let x = a.x + (center - a.y) * (b.x - a.x) / (b.y - a.y);
                left = left.min(x);
                right = right.max(x);
            }
        }
        if left > right {
            continue;
        }
        let (x0, x1) = (first_pixel(left).max(clip.x0), first_pixel(right).min(clip.x1));
        if x0 >= x1 {
            continue;
        }
        let row = &mut target.pixels[y as usize * target.width..][x0 as usize..x1 as usize];
        if flat_uv && flat_color {
            fill(row, tint(base, v[0].color));
            continue;
        }
        for (x, dst) in (x0..x1).zip(row) {
            let p = egui::pos2(x as f32 + 0.5, center);
            let w1 = ((p - v[0].pos).rot90().dot(v[2].pos - v[0].pos) / area).clamp(0.0, 1.0);
            let w2 = ((v[1].pos - v[0].pos).rot90().dot(p - v[0].pos) / area).clamp(0.0, 1.0 - w1);
            let w = [1.0 - w1 - w2, w1, w2];
            let mix = |f: &dyn Fn(&Vertex) -> f32| f(&v[0]) * w[0] + f(&v[1]) * w[1] + f(&v[2]) * w[2];
            let color: [u8; 4] = std::array::from_fn(|c| (mix(&|v| v.color.to_array()[c] as f32) + 0.5) as u8);
            let texel = if flat_uv { base } else { texture.nearest(mix(&|v| v.uv.x) * tw, mix(&|v| v.uv.y) * th) };
            *dst = blend(*dst, std::array::from_fn(|c| mul(texel[c], color[c])));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Pos2, Rect};

    const W: usize = 40;
    const H: usize = 30;

    fn paint(mesh: Mesh, clip: Rect, pictures: &Pictures, background: u32) -> Vec<u32> {
        let mut raster = Raster::default();
        let white = Texture::new(Arc::new(RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]))));
        raster.managed.insert(TextureId::default(), white);
        let mut pixels = vec![background; W * H];
        let mut target = Target { pixels: &mut pixels, width: W, height: H };
        let primitive = ClippedPrimitive { clip_rect: clip, primitive: Primitive::Mesh(mesh) };
        raster.paint(&mut target, 1.0, &[primitive], pictures);
        pixels
    }

    fn everything() -> Rect {
        Rect::from_min_max(Pos2::ZERO, pos2(W as f32, H as f32))
    }

    fn fan(points: &[Pos2], color: Color32) -> Mesh {
        let mut mesh = Mesh::default();
        points.iter().for_each(|p| mesh.colored_vertex(*p, color));
        (2..points.len() as u32).for_each(|i| mesh.add_triangle(0, i - 1, i));
        mesh
    }

    #[test]
    fn translucent_neighbours_cover_every_pixel_exactly_once() {
        // Five triangles sharing edges at awkward angles.
        let shape = [
            pos2(3.2, 4.7),
            pos2(20.4, 1.3),
            pos2(36.9, 9.1),
            pos2(33.3, 25.6),
            pos2(15.5, 28.8),
            pos2(4.1, 19.9),
            pos2(2.0, 11.0),
        ];
        let half = Color32::from_rgba_premultiplied(100, 0, 0, 128);
        let out = paint(fan(&shape, half), everything(), &Pictures::default(), 0);
        let once = blend(0, half.to_array());
        assert!(out.iter().all(|p| *p == 0 || *p == once), "a shared edge was drawn twice");
        for row in out.chunks(W) {
            let covered: Vec<usize> = (0..W).filter(|x| row[*x] != 0).collect();
            if let (Some(first), Some(last)) = (covered.first(), covered.last()) {
                assert_eq!(covered.len(), last - first + 1, "a shared edge left a gap");
            }
        }
        assert!(out.iter().filter(|p| **p != 0).count() > 500);
    }

    #[test]
    fn rectangles_respect_the_clip() {
        let mut mesh = Mesh::default();
        mesh.add_colored_rect(Rect::from_min_max(pos2(-5.0, -5.0), pos2(100.0, 100.0)), Color32::RED);
        let clip = Rect::from_min_max(pos2(10.0, 5.0), pos2(20.0, 8.0));
        let out = paint(mesh, clip, &Pictures::default(), 0x0000ff);
        assert_eq!(out.iter().filter(|p| **p == 0xff0000).count(), 30);
        assert_eq!((out[5 * W + 10], out[5 * W + 9], out[8 * W + 10]), (0xff0000, 0x0000ff, 0x0000ff));
    }

    fn image_mesh(id: TextureId, rect: Rect) -> Mesh {
        let mut mesh = Mesh::with_texture(id);
        mesh.add_rect_with_uv(rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        mesh
    }

    #[test]
    fn unscaled_pictures_are_copied_exactly() {
        let source = RgbaImage::from_fn(W as u32, H as u32, |x, y| image::Rgba([x as u8, y as u8, 200, 255]));
        let mut pictures = Pictures::default();
        let id = pictures.set(7, Arc::new(source));
        let out = paint(image_mesh(id, everything()), everything(), &pictures, 0);
        for (i, p) in out.iter().enumerate() {
            assert_eq!(*p, ((i % W) as u32) << 16 | ((i / W) as u32) << 8 | 200);
        }
    }

    #[test]
    fn scaling_down_averages_and_scaling_up_keeps_pixels_sharp() {
        let checker =
            RgbaImage::from_fn(80, 60, |x, y| image::Rgba([if (x + y) % 2 == 0 { 255 } else { 0 }, 0, 0, 255]));
        let mut pictures = Pictures::default();
        let id = pictures.set(1, Arc::new(checker));
        let small = paint(image_mesh(id, everything()), everything(), &pictures, 0);
        assert!(small.iter().all(|p| (120..=136).contains(&(p >> 16))));

        let two = RgbaImage::from_fn(2, 1, |x, _| image::Rgba([x as u8 * 255, 0, 0, 255]));
        let id = pictures.set(2, Arc::new(two));
        let large = paint(image_mesh(id, everything()), everything(), &pictures, 0);
        assert_eq!((large[W / 2 - 1], large[W / 2]), (0, 0xff0000));
    }

    #[test]
    fn gradients_interpolate_between_vertices() {
        let mut mesh = Mesh::default();
        mesh.colored_vertex(pos2(0.0, 0.0), Color32::BLACK);
        mesh.colored_vertex(pos2(40.0, 0.0), Color32::WHITE);
        mesh.colored_vertex(pos2(0.0, 30.0), Color32::BLACK);
        mesh.add_triangle(0, 1, 2);
        let out = paint(mesh, everything(), &Pictures::default(), 0);
        let red = |x: usize| out[x] >> 16;
        assert!(red(1) < 15 && (110..145).contains(&red(20)) && red(37) > 230);
    }
}
