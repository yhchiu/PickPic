//! Font discovery and glyph outlines, shared by annotations and the GUI.
//!
//! Layout is per character without complex shaping: right for Latin and CJK,
//! not for scripts such as Arabic that need contextual forms.

use std::sync::OnceLock;
use tiny_skia::{Path, PathBuilder, Transform};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

const LATIN: &[&str] =
    &["Segoe UI", "Noto Sans", "DejaVu Sans", "Liberation Sans", "Cantarell", "Ubuntu", "Tahoma", "Arial"];
const CJK: &[&str] = &[
    "Microsoft JhengHei UI",
    "Microsoft JhengHei",
    "Noto Sans CJK TC",
    "Noto Sans TC",
    "Source Han Sans TC",
    "Noto Sans CJK SC",
    "Noto Sans CJK JP",
    "WenQuanYi Zen Hei",
    "WenQuanYi Micro Hei",
    "Droid Sans Fallback",
    "AR PL UMing TW",
    "MingLiU",
    "PMingLiU",
    "Microsoft YaHei",
    "SimSun",
];
const LINE_HEIGHT: f32 = 1.3;

struct Loaded {
    data: Vec<u8>,
    index: u32,
}

impl Loaded {
    fn face(&self) -> Option<Face<'_>> {
        Face::parse(&self.data, self.index).ok()
    }
}

struct Fonts {
    /// In order of preference; at most one Latin and one CJK font.
    chain: Vec<Loaded>,
    cjk: Option<usize>,
}

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let pick = |families: &[&str]| {
            families.iter().find_map(|name| {
                let query = fontdb::Query { families: &[fontdb::Family::Name(name)], ..fontdb::Query::default() };
                db.query(&query)
            })
        };
        let load = |id| db.with_face_data(id, |data, index| Loaded { data: data.to_vec(), index });
        let covers = |id, c: char| {
            db.with_face_data(id, |data, index| Face::parse(data, index).ok().and_then(|f| f.glyph_index(c)).is_some())
                .unwrap_or(false)
        };
        let any_with = |c: char| db.faces().map(|f| f.id).find(|id| covers(*id, c));

        let mut chain = Vec::new();
        chain.extend(pick(LATIN).or_else(|| any_with('A')).and_then(load));
        let cjk = pick(CJK).filter(|id| covers(*id, '擷')).or_else(|| any_with('擷')).and_then(load);
        let cjk = cjk.map(|font| {
            chain.push(font);
            chain.len() - 1
        });
        if chain.is_empty() {
            log::warn!("no usable system font found; text annotations will be empty");
        }
        Fonts { chain, cjk }
    })
}

/// Bytes and collection index of a font covering Traditional Chinese.
pub fn cjk_font() -> Option<(Vec<u8>, u32)> {
    let fonts = fonts();
    fonts.cjk.map(|i| (fonts.chain[i].data.clone(), fonts.chain[i].index))
}

/// Whether Chinese UI text can be displayed on this system.
pub fn has_cjk() -> bool {
    fonts().cjk.is_some()
}

struct Outline<'a> {
    path: &'a mut PathBuilder,
    scale: f32,
    x: f32,
    y: f32,
}

impl Outline<'_> {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.y - y * self.scale)
    }
}

impl OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.move_to(p.0, p.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.line_to(p.0, p.1);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (c, p) = (self.at(x1, y1), self.at(x, y));
        self.path.quad_to(c.0, c.1, p.0, p.1);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c, d, p) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.path.cubic_to(c.0, c.1, d.0, d.1, p.0, p.1);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

/// Walks the text, reporting each glyph with its baseline position.
fn walk(text: &str, size: f32, mut visit: impl FnMut(&Face, GlyphId, f32, f32, f32)) -> (f32, f32) {
    let faces: Vec<Face> = fonts().chain.iter().filter_map(Loaded::face).collect();
    let Some(primary) = faces.first() else { return (0.0, 0.0) };
    let ascent = primary.ascender() as f32 / primary.units_per_em() as f32 * size;
    let (mut width, mut lines) = (0f32, 0);
    for line in text.split('\n') {
        let baseline = lines as f32 * size * LINE_HEIGHT + ascent;
        let mut x = 0.0;
        for c in line.chars() {
            let c = if c == '\t' { ' ' } else { c };
            let found = faces.iter().find_map(|f| f.glyph_index(c).map(|g| (f, g)));
            let (face, glyph) = found.unwrap_or((primary, GlyphId(0)));
            let scale = size / face.units_per_em() as f32;
            visit(face, glyph, scale, x, baseline);
            x += face.glyph_hor_advance(glyph).unwrap_or(0) as f32 * scale;
        }
        width = width.max(x);
        lines += 1;
    }
    (width, lines as f32 * size * LINE_HEIGHT)
}

/// Width and height of the text block in pixels.
pub fn measure(text: &str, size: f32) -> (f32, f32) {
    walk(text, size, |_, _, _, _, _| {})
}

/// Outline of the text with its top left corner at `(x, y)`.
pub fn outline(text: &str, size: f32, x: f32, y: f32) -> Option<Path> {
    let mut path = PathBuilder::new();
    walk(text, size, |face, glyph, scale, gx, gy| {
        face.outline_glyph(glyph, &mut Outline { path: &mut path, scale, x: gx, y: gy });
    });
    path.finish()?.transform(Transform::from_translate(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_lines_and_outlines_glyphs() {
        if fonts().chain.is_empty() {
            eprintln!("skipped: no fonts installed");
            return;
        }
        let (w1, h1) = measure("Wide text", 20.0);
        let (w2, h2) = measure("Wide text\ni", 20.0);
        assert!(w1 > 40.0 && w1 == w2 && h2 == 2.0 * h1);
        let bounds = outline("H", 20.0, 100.0, 50.0).unwrap().bounds();
        assert!(bounds.left() >= 100.0 && bounds.top() >= 50.0 && bounds.bottom() < 50.0 + h1);
        assert!(outline("  ", 20.0, 0.0, 0.0).is_none());
    }
}
