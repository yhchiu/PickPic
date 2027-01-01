//! Font discovery and glyph outlines, shared by annotations and the GUI.
//!
//! Layout is per character without complex shaping: right for Latin and CJK,
//! not for scripts such as Arabic that need contextual forms.

use crate::i18n::{self, Locale};
use std::collections::HashMap;
use std::sync::OnceLock;
use tiny_skia::{Path, PathBuilder, Transform};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

const LATIN: &[&str] =
    &["Segoe UI", "Noto Sans", "DejaVu Sans", "Liberation Sans", "Cantarell", "Ubuntu", "Tahoma", "Arial"];

const CJK_TW: &[&str] = &[
    "Microsoft JhengHei UI",
    "Microsoft JhengHei",
    "Noto Sans CJK TC",
    "Noto Sans TC",
    "Source Han Sans TC",
    "WenQuanYi Zen Hei",
    "WenQuanYi Micro Hei",
    "AR PL UMing TW",
    "MingLiU",
    "PMingLiU",
    "Droid Sans Fallback",
    "Unifont",
];

const CJK_CN: &[&str] = &[
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
    "WenQuanYi Zen Hei",
    "WenQuanYi Micro Hei",
    "SimHei",
    "SimSun",
    "AR PL UKai CN",
    "Droid Sans Fallback",
    "Unifont",
];

const CJK_JP: &[&str] = &[
    "Yu Gothic UI",
    "Meiryo UI",
    "Meiryo",
    "Yu Gothic",
    "MS UI Gothic",
    "MS PGothic",
    "Noto Sans CJK JP",
    "Noto Sans JP",
    "Source Han Sans JP",
    "IPAexGothic",
    "IPAPGothic",
    "IPAGothic",
    "VL PGothic",
    "TakaoPGothic",
    "WenQuanYi Zen Hei",
    "Droid Sans Fallback",
    "Unifont",
];

const CJK_KR: &[&str] = &[
    "Malgun Gothic",
    "Noto Sans CJK KR",
    "Noto Sans KR",
    "Source Han Sans KR",
    "NanumGothic",
    "NanumBarunGothic",
    "UnDotum",
    "Gulim",
    "Dotum",
    "WenQuanYi Zen Hei",
    "Droid Sans Fallback",
    "Unifont",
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
    /// Distinct loaded system fonts, deduplicated by `fontdb::ID`.
    loaded: Vec<Loaded>,
    latin: Option<usize>,
    /// Index into `loaded` for each locale (`En` is `latin`).
    by_locale: [Option<usize>; Locale::COUNT],
    /// Distinct CJK font indices in `loaded`, in canonical order (`ZhTw`, `ZhCn`, `Ja`, `Ko`).
    cjk_pool: Vec<usize>,
    /// Position in `cjk_pool` for each locale (`En` is `None`).
    pool_by_locale: [Option<usize>; Locale::COUNT],
}

fn script_spec(locale: Locale) -> Option<(&'static [&'static str], &'static [char])> {
    match locale {
        Locale::En => None,
        Locale::ZhTw => Some((CJK_TW, &['擷', '錄'])),
        Locale::ZhCn => Some((CJK_CN, &['简', '录'])),
        Locale::Ja => Some((CJK_JP, &['あ', 'ア', '録'])),
        Locale::Ko => Some((CJK_KR, &['한', '글', '캡'])),
    }
}

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();

        let covers_all = |id, chars: &[char]| {
            db.with_face_data(id, |data, index| {
                let Ok(face) = Face::parse(data, index) else { return false };
                chars.iter().all(|&c| face.glyph_index(c).is_some())
            })
            .unwrap_or(false)
        };
        let pick_covering = |families: &[&str], chars: &[char]| {
            families
                .iter()
                .find_map(|name| {
                    let query = fontdb::Query { families: &[fontdb::Family::Name(name)], ..fontdb::Query::default() };
                    db.query(&query).filter(|id| covers_all(*id, chars))
                })
                .or_else(|| db.faces().map(|f| f.id).find(|id| covers_all(*id, chars)))
        };

        let mut loaded = Vec::new();
        let mut id_to_idx: HashMap<fontdb::ID, usize> = HashMap::new();
        let mut ensure_loaded = |id: fontdb::ID| -> Option<usize> {
            if let Some(&idx) = id_to_idx.get(&id) {
                return Some(idx);
            }
            let font = db.with_face_data(id, |data, index| Loaded { data: data.to_vec(), index })?;
            let idx = loaded.len();
            loaded.push(font);
            id_to_idx.insert(id, idx);
            Some(idx)
        };

        let latin = pick_covering(LATIN, &['A']).and_then(&mut ensure_loaded);
        let mut by_locale = [None; Locale::COUNT];
        by_locale[Locale::En as usize] = latin;

        let mut cjk_pool = Vec::new();
        let mut pool_by_locale = [None; Locale::COUNT];
        for locale in [Locale::ZhTw, Locale::ZhCn, Locale::Ja, Locale::Ko] {
            let Some((families, sample)) = script_spec(locale) else { continue };
            let Some(loaded_idx) = pick_covering(families, sample).and_then(&mut ensure_loaded) else { continue };
            by_locale[locale as usize] = Some(loaded_idx);
            let pool_pos = match cjk_pool.iter().position(|&i| i == loaded_idx) {
                Some(pos) => pos,
                None => {
                    cjk_pool.push(loaded_idx);
                    cjk_pool.len() - 1
                }
            };
            pool_by_locale[locale as usize] = Some(pool_pos);
        }

        if loaded.is_empty() {
            log::warn!("no usable system font found; text annotations will be empty");
        }
        Fonts { loaded, latin, by_locale, cjk_pool, pool_by_locale }
    })
}

/// Whether UI text in `locale` can be displayed on this system.
pub fn can_display(locale: Locale) -> bool {
    locale == Locale::En || fonts().by_locale[locale as usize].is_some()
}

/// Distinct discovered CJK fonts as `(bytes, collection_index)`, shared by the GUI.
pub fn ui_fonts() -> Vec<(Vec<u8>, u32)> {
    let fonts = fonts();
    fonts.cjk_pool.iter().map(|&i| (fonts.loaded[i].data.clone(), fonts.loaded[i].index)).collect()
}

/// Indices into [`ui_fonts`] ordered so `locale`'s preferred font comes first while
/// keeping other script fonts available as fallbacks (e.g. for the language menu).
pub fn ui_font_order(locale: Locale) -> Vec<usize> {
    let fonts = fonts();
    let mut order = Vec::with_capacity(fonts.cjk_pool.len());
    if let Some(preferred) = fonts.pool_by_locale[locale as usize] {
        order.push(preferred);
    }
    for i in 0..fonts.cjk_pool.len() {
        if !order.contains(&i) {
            order.push(i);
        }
    }
    order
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

/// Ordered indices into `fonts().loaded` for annotation rendering in `locale`.
fn chain_for(locale: Locale) -> Vec<usize> {
    let fonts = fonts();
    let mut indices = Vec::with_capacity(1 + fonts.cjk_pool.len());
    if let Some(latin) = fonts.latin {
        indices.push(latin);
    }
    for pool_idx in ui_font_order(locale) {
        let idx = fonts.cjk_pool[pool_idx];
        if !indices.contains(&idx) {
            indices.push(idx);
        }
    }
    indices
}

/// Walks the text, reporting each glyph with its baseline position.
fn walk(text: &str, size: f32, mut visit: impl FnMut(&Face, GlyphId, f32, f32, f32)) -> (f32, f32) {
    let all = fonts();
    let faces: Vec<Face> = chain_for(i18n::locale()).into_iter().filter_map(|i| all.loaded[i].face()).collect();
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
        if fonts().loaded.is_empty() {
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

    #[test]
    fn font_order_puts_active_locale_first_and_keeps_all_fallbacks() {
        assert!(can_display(Locale::En));
        let count = ui_fonts().len();
        for loc in Locale::ALL {
            let order = ui_font_order(loc);
            assert_eq!(order.len(), count);
            let mut sorted = order.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), count, "duplicate indices in {order:?}");
            if let Some(expected_first) = fonts().pool_by_locale[loc as usize] {
                assert_eq!(order[0], expected_first, "{loc:?}");
            }
        }
    }
}
