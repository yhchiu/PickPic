//! The catalogue of geometric shapes and stamps. To add one, add a line to its
//! table; menus, drawing and hit testing all work from the tables.

use crate::i18n::t;
use tiny_skia::{Path, PathBuilder, Rect, Transform};

/// A geometric shape. It fills the box it is drawn in, whatever its proportions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape(u8);

/// A small picture with fixed proportions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamp(u8);

enum Outline {
    /// Path data, stretched to fill the box.
    Plain(&'static str),
    /// Computed for a width and height, for parts that must not be stretched.
    Made(fn(f32, f32) -> Option<Path>),
}
use Outline::{Made, Plain};

struct ShapeEntry {
    names: (&'static str, &'static str),
    outline: Outline,
    /// Where text is centred, as a share of the width and height.
    middle: (f32, f32),
}

const fn shape(en: &'static str, zh: &'static str, outline: Outline) -> ShapeEntry {
    ShapeEntry { names: (en, zh), outline, middle: (0.5, 0.5) }
}

const fn shape_with_text_at(middle: (f32, f32), entry: ShapeEntry) -> ShapeEntry {
    ShapeEntry { middle, names: entry.names, outline: entry.outline }
}

static SHAPES: &[ShapeEntry] = &[
    shape("Rounded rectangle", "圓角矩形", Made(rounded)),
    shape_with_text_at((0.5, 0.66), shape("Triangle", "三角形", Plain("M50 0 L100 100 L0 100 Z"))),
    shape_with_text_at((0.35, 0.68), shape("Right triangle", "直角三角形", Plain("M0 0 L100 100 L0 100 Z"))),
    shape("Diamond", "菱形", Plain("M50 0 L100 50 L50 100 L0 50 Z")),
    shape("Parallelogram", "平行四邊形", Plain("M25 0 L100 0 L75 100 L0 100 Z")),
    shape("Trapezoid", "梯形", Plain("M22 0 L78 0 L100 100 L0 100 Z")),
    shape("Pentagon", "五邊形", Plain("M50 0 L100 38.2 L80.9 100 L19.1 100 L0 38.2 Z")),
    shape("Hexagon", "六邊形", Plain("M25 0 L75 0 L100 50 L75 100 L25 100 L0 50 Z")),
    shape("Octagon", "八邊形", Plain("M29.3 0 L70.7 0 L100 29.3 L100 70.7 L70.7 100 L29.3 100 L0 70.7 L0 29.3 Z")),
    shape("Cross", "十字形", Plain("M33 0 H67 V33 H100 V67 H67 V100 H33 V67 H0 V33 H33 Z")),
    shape("4-point star", "四角星", Made(|w, h| star(4, 0.38, w, h))),
    shape("5-point star", "五角星", Made(|w, h| star(5, 0.4, w, h))),
    shape("6-point star", "六角星", Made(|w, h| star(6, 0.58, w, h))),
    shape("Burst", "爆炸形", Made(|w, h| star(14, 0.74, w, h))),
    shape("Heart", "愛心", Plain(HEART)),
    shape("Lightning bolt", "閃電", Plain("M58 0 L10 56 L44 56 L32 100 L90 40 L55 40 L80 0 Z")),
    shape("Moon", "月亮", Plain("M70 0 C30 0 0 22 0 50 C0 78 30 100 70 100 C53 90 45 71 45 50 C45 29 53 10 70 0 Z")),
    shape("Cloud", "雲朵", Plain(CLOUD)),
    shape("Arrow right", "向右箭號", Made(|w, h| block_arrow(w, h, false))),
    shape("Arrow left", "向左箭號", Made(|w, h| turn(block_arrow(w, h, false), 2, w, h))),
    shape("Arrow up", "向上箭號", Made(|w, h| turn(block_arrow(h, w, false), 3, w, h))),
    shape("Arrow down", "向下箭號", Made(|w, h| turn(block_arrow(h, w, false), 1, w, h))),
    shape("Two-way arrow", "左右箭號", Made(|w, h| block_arrow(w, h, true))),
    shape("Two-way arrow, vertical", "上下箭號", Made(|w, h| turn(block_arrow(h, w, true), 1, w, h))),
    shape("Label arrow", "五邊形箭號", Made(|w, h| pointed(w, h, false))),
    shape("Chevron", "箭號形", Made(|w, h| pointed(w, h, true))),
    shape_with_text_at((0.5, 0.39), shape("Speech balloon", "對話框", Made(speech_box))),
    shape_with_text_at((0.5, 0.41), shape("Oval speech balloon", "橢圓對話框", Made(speech_oval))),
    shape_with_text_at((0.5, 0.4), shape("Thought balloon", "想法泡泡", Plain(THOUGHT))),
];

const HEART: &str = "M50 100 C46 95 0 66 0 30 C0 11 13 0 27 0 C38 0 46 7 50 17 C54 7 62 0 73 0 \
                     C87 0 100 11 100 30 C100 66 54 95 50 100 Z";
const CLOUD: &str = "M24 95 C8 95 0 83 0 71 C0 59 8 50 18 48 C16 28 28 15 43 15 C52 15 60 19 65 27 \
                     C78 22 91 33 88 49 C96 52 100 61 100 71 C100 85 91 95 78 95 Z";
const THOUGHT: &str = "M24 75 C8 75 0 65 0 54 C0 44 8 37 18 35 C16 14 28 2 43 2 C52 2 60 6 65 13 \
                       C78 8 91 20 88 35 C96 38 100 46 100 54 C100 66 91 75 78 75 Z O24 85 5.5 O12 96 3.5";

/// Which colour a layer of a stamp has.
#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    /// The colour chosen by the user.
    Ink,
    /// Black or white, whichever stands out from the ink.
    Contrast,
    Fixed(u8, u8, u8),
}
use Tone::{Contrast, Fixed, Ink};

pub struct Layer {
    pub tone: Tone,
    /// Line width on a scale of 100; 0 fills the path.
    pub line: f32,
    data: &'static str,
}

const fn fill(tone: Tone, data: &'static str) -> Layer {
    Layer { tone, line: 0.0, data }
}

const fn line(tone: Tone, line: f32, data: &'static str) -> Layer {
    Layer { tone, line, data }
}

struct StampEntry {
    names: (&'static str, &'static str),
    /// Quarter turns clockwise.
    turns: u8,
    upside_down: bool,
    layers: &'static [Layer],
}

const fn stamp(en: &'static str, zh: &'static str, layers: &'static [Layer]) -> StampEntry {
    StampEntry { names: (en, zh), turns: 0, upside_down: false, layers }
}

const fn turned(turns: u8, en: &'static str, zh: &'static str, layers: &'static [Layer]) -> StampEntry {
    StampEntry { names: (en, zh), turns, upside_down: false, layers }
}

const DARK: Tone = Fixed(45, 45, 50);
const WHITE: Tone = Fixed(255, 255, 255);
const YELLOW: Tone = Fixed(255, 204, 64);
const BROWN: Tone = Fixed(120, 76, 20);
const GREY: Tone = Fixed(120, 126, 134);
const DISC: Layer = fill(Ink, "O50 50 48");
const FACE: Layer = fill(YELLOW, "O50 50 48");
const EYES: Layer = fill(BROWN, "O34 40 6.5 O66 40 6.5");

static HAND: &[Layer] = &[fill(YELLOW, POINTING), line(BROWN, 4.5, POINTING)];
const POINTING: &str =
    "M36 97 C32 84 18 72 10 60 C5 51 16 44 24 51 L34 61 V13 C34 3 48 3 48 13 V44 C48 35 61 35 61 45 \
                        V49 C61 41 74 41 74 51 V55 C74 48 86 48 86 58 V74 C86 84 81 90 79 97 Z";
const THUMB: &str = "M32 48 C42 41 47 29 47 15 C47 4 62 4 62 18 C62 28 59 36 57 42 H84 C95 42 95 56 88 58 \
                     C95 61 93 72 86 73 C91 77 88 86 81 86 C84 91 79 96 73 96 H48 C41 96 36 93 32 90 Z";
static THUMBS: &[Layer] = &[fill(YELLOW, THUMB), line(BROWN, 4.5, THUMB), fill(Ink, "M8 44 H26 V95 H8 Z")];
const CURSOR: &str = "M25 8 V82 L43 67 L54 92 L68 86 L57 61 H80 Z";
const TRIANGLE: &str = "M50 10 L94 88 H6 Z";

static STAMPS: &[StampEntry] = &[
    stamp("Check mark", "打勾", &[line(Ink, 16.0, "M12 54 L38 80 L88 22")]),
    stamp("Cross mark", "打叉", &[line(Ink, 16.0, "M18 18 L82 82 M82 18 L18 82")]),
    stamp("Correct", "正確", &[DISC, line(Contrast, 10.0, "M27 52 L44 69 L74 34")]),
    stamp("Wrong", "錯誤", &[DISC, line(Contrast, 10.0, "M32 32 L68 68 M68 32 L32 68")]),
    stamp("Add", "加號", &[DISC, line(Contrast, 10.0, "M50 25 V75 M25 50 H75")]),
    stamp("Remove", "減號", &[DISC, line(Contrast, 10.0, "M25 50 H75")]),
    stamp(
        "Question",
        "問號",
        &[DISC, line(Contrast, 9.0, "M34 38 C34 17 67 17 67 38 C67 51 50 50 50 62"), fill(Contrast, "O50 78 6")],
    ),
    stamp("Exclamation", "驚嘆號", &[DISC, line(Contrast, 10.0, "M50 22 V56"), fill(Contrast, "O50 76 6.5")]),
    stamp("Information", "資訊", &[DISC, fill(Contrast, "O50 26 6.5"), line(Contrast, 10.0, "M50 45 V77")]),
    stamp(
        "Warning",
        "警告",
        &[
            line(YELLOW, 10.0, TRIANGLE),
            fill(YELLOW, TRIANGLE),
            line(DARK, 9.0, "M50 38 V60"),
            fill(DARK, "O50 76 5.5"),
        ],
    ),
    stamp("Forbidden", "禁止", &[line(Ink, 12.0, "O50 50 42 M20.5 20.5 L79.5 79.5")]),
    stamp("Target", "準星", &[line(Ink, 7.0, "O50 50 33 M50 4 V32 M50 68 V96 M4 50 H32 M68 50 H96")]),
    stamp("Star", "星星", &[fill(Ink, "M50 3 L64.5 34 L98 38 L73.3 61 L79.8 95 L50 78 L20.2 95 L26.7 61 L2 38 L35.5 34 Z")]),
    stamp(
        "Heart",
        "愛心",
        &[fill(
            Ink,
            "M50 95 C46 90 4 64 4 34 C4 17 16 7 29 7 C39 7 46 13 50 22 C54 13 61 7 71 7 C84 7 96 17 96 34 C96 64 54 90 50 95 Z",
        )],
    ),
    stamp(
        "Flag",
        "旗標",
        &[fill(Ink, "M22 11 C45 2 58 23 88 12 V55 C58 66 45 45 22 54 Z"), line(DARK, 7.0, "M20 8 V95")],
    ),
    stamp(
        "Location",
        "定位",
        &[
            fill(Ink, "M50 98 C46 90 16 62 16 36 C16 16 31 3 50 3 C69 3 84 16 84 36 C84 62 54 90 50 98 Z"),
            fill(Contrast, "O50 36 13"),
        ],
    ),
    stamp("Bookmark", "書籤", &[fill(Ink, "M22 4 H78 V96 L50 74 L22 96 Z")]),
    turned(0, "Hand pointing up", "手指向上", HAND),
    turned(1, "Hand pointing right", "手指向右", HAND),
    turned(2, "Hand pointing down", "手指向下", HAND),
    turned(3, "Hand pointing left", "手指向左", HAND),
    stamp("Thumbs up", "讚", THUMBS),
    StampEntry { names: ("Thumbs down", "倒讚"), turns: 0, upside_down: true, layers: THUMBS },
    stamp("Smile", "微笑", &[FACE, EYES, line(BROWN, 6.0, "M27 60 C36 80 64 80 73 60")]),
    stamp(
        "Laugh",
        "大笑",
        &[
            FACE,
            line(BROWN, 6.0, "M24 42 C28 32 38 32 42 42 M58 42 C62 32 72 32 76 42"),
            fill(BROWN, "M24 54 H76 C76 92 24 92 24 54 Z"),
        ],
    ),
    stamp("Sad", "難過", &[FACE, EYES, line(BROWN, 6.0, "M30 76 C38 60 62 60 70 76")]),
    stamp("Surprised", "驚訝", &[FACE, EYES, fill(BROWN, "O50 71 11")]),
    stamp("Mouse pointer", "滑鼠游標", &[line(DARK, 12.0, CURSOR), fill(WHITE, CURSOR)]),
    stamp(
        "Magnifier",
        "放大鏡",
        &[
            line(DARK, 14.0, "M68 68 L90 90"),
            fill(Fixed(216, 236, 250), "O42 42 32"),
            line(Ink, 9.0, "O42 42 33"),
        ],
    ),
    stamp("Eye", "眼睛", &[line(Ink, 7.0, "M5 50 C24 18 76 18 95 50 C76 82 24 82 5 50 Z"), fill(Ink, "O50 50 14")]),
    stamp(
        "Lock",
        "鎖頭",
        &[
            line(GREY, 9.0, "M30 46 V32 C30 5 70 5 70 32 V46"),
            fill(Ink, "M22 43 H78 Q84 43 84 49 V89 Q84 95 78 95 H22 Q16 95 16 89 V49 Q16 43 22 43 Z"),
            fill(Contrast, "O50 64 7"),
            line(Contrast, 6.0, "M50 66 V79"),
        ],
    ),
    stamp(
        "Idea",
        "燈泡",
        &[
            fill(
                YELLOW,
                "M50 3 C29 3 15 18 15 37 C15 51 24 58 30 67 C32 70 33 73 33 77 H67 C67 73 68 70 70 67 C76 58 85 51 85 37 C85 18 71 3 50 3 Z",
            ),
            line(BROWN, 4.0, "M40 76 V52 L50 60 L60 52 V76"),
            line(GREY, 7.0, "M37 85 H63 M43 95 H57"),
        ],
    ),
    stamp(
        "Bell",
        "鈴鐺",
        &[
            fill(BROWN, "O50 86 10"),
            fill(YELLOW, "M50 5 C32 5 24 20 24 40 C24 62 16 69 9 79 H91 C84 69 76 62 76 40 C76 20 68 5 50 5 Z"),
        ],
    ),
    stamp("Clock", "時鐘", &[fill(WHITE, "O50 50 44"), line(Ink, 8.0, "O50 50 44"), line(DARK, 7.0, "M50 24 V52 L68 62")]),
    stamp(
        "Bug",
        "錯蟲",
        &[
            line(Ink, 6.0, "M16 38 L34 48 M8 62 H32 M16 88 L34 74 M84 38 L66 48 M92 62 H68 M84 88 L66 74"),
            fill(Ink, "O50 20 13 M50 30 C68 30 73 46 73 61 C73 81 62 94 50 94 C38 94 27 81 27 61 C27 46 32 30 50 30 Z"),
            line(Contrast, 4.0, "M50 40 V93 M34 36 H66"),
        ],
    ),
];

/// Wording offered for text stamps; it can be changed afterwards.
pub fn labels() -> [&'static str; 10] {
    [
        t("APPROVED", "已核准"),
        t("REJECTED", "已退回"),
        t("DRAFT", "草稿"),
        t("CONFIDENTIAL", "機密"),
        t("URGENT", "急件"),
        t("VOID", "作廢"),
        t("SAMPLE", "樣本"),
        t("DONE", "已完成"),
        t("NEW", "新增"),
        t("OK", "OK"),
    ]
}

impl Shape {
    pub fn all() -> impl Iterator<Item = Shape> {
        (0..SHAPES.len() as u8).map(Shape)
    }

    fn entry(self) -> &'static ShapeEntry {
        &SHAPES[self.0 as usize]
    }

    pub fn name(self) -> &'static str {
        t(self.entry().names.0, self.entry().names.1)
    }

    pub(crate) fn middle(self) -> (f32, f32) {
        self.entry().middle
    }

    /// The outline in a box from the origin to `w`, `h`.
    pub(crate) fn outline(self, w: f32, h: f32) -> Option<Path> {
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        match self.entry().outline {
            Made(make) => make(w, h),
            Plain(data) => stretch(parse(data)?, w, h),
        }
    }
}

impl Stamp {
    pub fn all() -> impl Iterator<Item = Stamp> {
        (0..STAMPS.len() as u8).map(Stamp)
    }

    fn entry(self) -> &'static StampEntry {
        &STAMPS[self.0 as usize]
    }

    pub fn name(self) -> &'static str {
        t(self.entry().names.0, self.entry().names.1)
    }

    /// Whether the chosen colour shows anywhere.
    pub fn has_ink(self) -> bool {
        self.entry().layers.iter().any(|l| l.tone == Ink)
    }

    /// Layers from bottom to top in a square of the given size.
    pub(crate) fn layers(self, size: f32) -> impl Iterator<Item = (&'static Layer, Path)> {
        let entry = self.entry();
        entry.layers.iter().filter_map(move |layer| {
            let mut path = turn(parse(layer.data), entry.turns, 100.0, 100.0)?;
            if entry.upside_down {
                path = path.transform(Transform::from_row(1.0, 0.0, 0.0, -1.0, 0.0, 100.0))?;
            }
            Some((layer, path.transform(Transform::from_scale(size / 100.0, size / 100.0))?))
        })
    }
}

/// Reads path data: the absolute commands of SVG (`M L H V Q C Z`) and `O` for a
/// circle given by its centre and radius.
fn parse(data: &str) -> Option<Path> {
    let mut path = PathBuilder::new();
    let (mut x, mut y) = (0.0, 0.0);
    let mut rest = data;
    while let Some(command) = rest.chars().next() {
        let end = rest[1..].find(|c: char| c.is_ascii_alphabetic()).map_or(rest.len(), |i| i + 1);
        let numbers: Vec<f32> = rest[1..end].split_whitespace().map(|n| n.parse().ok()).collect::<Option<_>>()?;
        rest = &rest[end..];
        match (command, &numbers[..]) {
            ('M', [a, b]) => path.move_to(*a, *b),
            ('L', [a, b]) => path.line_to(*a, *b),
            ('H', [a]) => path.line_to(*a, y),
            ('V', [b]) => path.line_to(x, *b),
            ('Q', [c, d, a, b]) => path.quad_to(*c, *d, *a, *b),
            ('C', [c, d, e, f, a, b]) => path.cubic_to(*c, *d, *e, *f, *a, *b),
            ('Z', []) => path.close(),
            ('O', [a, b, r]) => path.push_circle(*a, *b, *r),
            _ => return None,
        }
        match (command, &numbers[..]) {
            ('H', [a]) => x = *a,
            ('V', [b]) => y = *b,
            (_, [.., a, b]) => (x, y) = (*a, *b),
            _ => {}
        }
    }
    path.finish()
}

fn stretch(path: Path, w: f32, h: f32) -> Option<Path> {
    let b = path.compute_tight_bounds()?;
    let (sx, sy) = (w / b.width(), h / b.height());
    path.transform(Transform::from_row(sx, 0.0, 0.0, sy, -b.left() * sx, -b.top() * sy))
}

/// Turns clockwise by quarters; `w` and `h` are the size afterwards.
fn turn(path: Option<Path>, quarters: u8, w: f32, h: f32) -> Option<Path> {
    path?.transform(match quarters {
        1 => Transform::from_row(0.0, 1.0, -1.0, 0.0, w, 0.0),
        2 => Transform::from_row(-1.0, 0.0, 0.0, -1.0, w, h),
        3 => Transform::from_row(0.0, -1.0, 1.0, 0.0, 0.0, h),
        _ => Transform::identity(),
    })
}

fn polygon(points: &[(f32, f32)]) -> Option<Path> {
    let mut path = PathBuilder::new();
    path.move_to(points[0].0, points[0].1);
    points[1..].iter().for_each(|p| path.line_to(p.0, p.1));
    path.close();
    path.finish()
}

fn star(points: u32, inner: f32, w: f32, h: f32) -> Option<Path> {
    let corner = |i: u32| {
        let angle = std::f32::consts::PI * i as f32 / points as f32;
        let r = if i.is_multiple_of(2) { 1.0 } else { inner };
        (r * angle.sin(), -r * angle.cos())
    };
    stretch(polygon(&(0..2 * points).map(corner).collect::<Vec<_>>())?, w, h)
}

fn block_arrow(w: f32, h: f32, both: bool) -> Option<Path> {
    let head = (h * 0.6).min(w * if both { 0.4 } else { 0.6 });
    let (top, bottom, right) = (h * 0.27, h * 0.73, w - head);
    let mut points = vec![(right, top), (right, 0.0), (w, h / 2.0), (right, h), (right, bottom)];
    if both {
        points.extend([(head, bottom), (head, h), (0.0, h / 2.0), (head, 0.0), (head, top)]);
    } else {
        points.extend([(0.0, bottom), (0.0, top)]);
    }
    polygon(&points)
}

fn pointed(w: f32, h: f32, notch: bool) -> Option<Path> {
    let head = (h * 0.5).min(w * 0.45);
    let mut points = vec![(0.0, 0.0), (w - head, 0.0), (w, h / 2.0), (w - head, h), (0.0, h)];
    if notch {
        points.push((head, h / 2.0));
    }
    polygon(&points)
}

fn rounded(w: f32, h: f32) -> Option<Path> {
    round_box(w, h, w.min(h) * 0.2, None)
}

fn speech_box(w: f32, h: f32) -> Option<Path> {
    let body = h * 0.78;
    round_box(w, body, w.min(body) * 0.2, Some([(w * 0.42, body), (w * 0.14, h), (w * 0.24, body)]))
}

/// A box with round corners; `tail` interrupts the lower edge.
fn round_box(w: f32, h: f32, r: f32, tail: Option<[(f32, f32); 3]>) -> Option<Path> {
    // Control points at this distance from the corner make a quarter circle.
    let k = r * 0.4477;
    let mut path = PathBuilder::new();
    path.move_to(r, 0.0);
    path.line_to(w - r, 0.0);
    path.cubic_to(w - k, 0.0, w, k, w, r);
    path.line_to(w, h - r);
    path.cubic_to(w, h - k, w - k, h, w - r, h);
    tail.into_iter().flatten().for_each(|p| path.line_to(p.0, p.1));
    path.line_to(r, h);
    path.cubic_to(k, h, 0.0, h - k, 0.0, h - r);
    path.line_to(0.0, r);
    path.cubic_to(0.0, k, k, 0.0, r, 0.0);
    path.close();
    path.finish()
}

fn speech_oval(w: f32, h: f32) -> Option<Path> {
    let (rx, ry) = (w / 2.0, h * 0.41);
    let mut points = vec![(w * 0.12, h)];
    // Around the oval clockwise, leaving a gap at the lower left for the tail.
    points.extend((0..=72).map(|i| {
        let angle = (2.42 + (std::f32::consts::TAU - 0.5) * i as f32 / 72.0).sin_cos();
        (rx + rx * angle.1, ry + ry * angle.0)
    }));
    stretch(polygon(&points)?, w, h)
}

/// Straight pieces that approximate a path, for hit testing.
pub(crate) fn pieces(path: &Path) -> Vec<[(f32, f32); 2]> {
    use tiny_skia::PathSegment::{Close, CubicTo, LineTo, MoveTo, QuadTo};
    let mut pieces = Vec::new();
    let (mut start, mut at) = ((0.0, 0.0), (0.0, 0.0));
    let mix = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    for segment in path.segments() {
        let from = at;
        let mut curve = |c: (f32, f32), d: (f32, f32), to: (f32, f32)| {
            for i in 1..=12 {
                let t = i as f32 / 12.0;
                let (ab, bc, cd) = (mix(from, c, t), mix(c, d, t), mix(d, to, t));
                let next = mix(mix(ab, bc, t), mix(bc, cd, t), t);
                pieces.push([at, next]);
                at = next;
            }
        };
        match segment {
            MoveTo(p) => (start, at) = ((p.x, p.y), (p.x, p.y)),
            LineTo(p) => {
                pieces.push([at, (p.x, p.y)]);
                at = (p.x, p.y);
            }
            QuadTo(c, p) => {
                let (c, p) = ((c.x, c.y), (p.x, p.y));
                curve(mix(from, c, 2.0 / 3.0), mix(p, c, 2.0 / 3.0), p);
            }
            CubicTo(c, d, p) => curve((c.x, c.y), (d.x, d.y), (p.x, p.y)),
            Close => {
                pieces.push([at, start]);
                at = start;
            }
        }
    }
    pieces
}

pub(crate) fn oval(w: f32, h: f32) -> Option<Path> {
    PathBuilder::from_oval(Rect::from_xywh(0.0, 0.0, w, h)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_fills_its_box() {
        for shape in Shape::all() {
            for (w, h) in [(200.0, 100.0), (40.0, 300.0), (10.0, 10.0)] {
                let b = shape.outline(w, h).and_then(|p| p.compute_tight_bounds()).unwrap();
                let gaps = [b.left(), b.top(), w - b.right(), h - b.bottom()];
                assert!(gaps.iter().all(|gap| gap.abs() < 0.05), "{} in {w}x{h}: {gaps:?}", shape.name());
            }
            assert!(shape.outline(0.0, 5.0).is_none());
        }
    }

    #[test]
    fn every_stamp_stays_in_its_square() {
        for stamp in Stamp::all() {
            assert_eq!(stamp.layers(50.0).count(), stamp.entry().layers.len(), "{}: bad path data", stamp.name());
            for (layer, path) in stamp.layers(100.0) {
                let b = path.compute_tight_bounds().unwrap();
                let half = layer.line / 2.0;
                let edges = [b.left() - half, b.top() - half, 100.0 - b.right() - half, 100.0 - b.bottom() - half];
                assert!(edges.iter().all(|gap| *gap > -1.0), "{}: {edges:?}", stamp.name());
            }
        }
    }

    #[test]
    fn names_are_unique() {
        let names = SHAPES.iter().map(|s| s.names).chain(STAMPS.iter().map(|s| s.names));
        let mut zh: Vec<_> = SHAPES.iter().map(|s| s.names.1).collect();
        zh.sort_unstable();
        zh.dedup();
        assert_eq!(zh.len(), SHAPES.len());
        assert!(names.into_iter().all(|(en, zh)| !en.is_empty() && !zh.is_empty()));
    }

    #[test]
    fn turning_moves_the_tip() {
        let tip_is_at = |index: u8, x: f32, y: f32| {
            let path = Shape(index).outline(100.0, 60.0).unwrap();
            path.points().iter().any(|p| (p.x - x).abs() < 0.01 && (p.y - y).abs() < 0.01)
        };
        let first = SHAPES.iter().position(|s| s.names.0 == "Arrow right").unwrap() as u8;
        assert!(tip_is_at(first, 100.0, 30.0));
        assert!(tip_is_at(first + 1, 0.0, 30.0));
        assert!(tip_is_at(first + 2, 50.0, 0.0));
        assert!(tip_is_at(first + 3, 50.0, 60.0));
    }
}
