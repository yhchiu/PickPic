//! Where a picture goes on paper, and a PDF file with the pages. Lengths are in
//! millimetres, from the top left corner.

use crate::i18n::{fmt, tr, Msg};
use crate::output;
use crate::Rect;
use anyhow::{ensure, Result};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::io::Write;

/// A pixel, unless the picture has to be smaller to fit: 96 are an inch.
const PIXEL: f32 = 25.4 / 96.0;
/// What the margins leave free in any case.
const LEAST_ROOM: f32 = 10.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Orientation {
    /// In which the picture gets larger.
    #[default]
    Auto,
    Portrait,
    Landscape,
}

impl Orientation {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Portrait, Self::Landscape];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr(Msg::PrintOrientationAuto),
            Self::Portrait => tr(Msg::PrintOrientationPortrait),
            Self::Landscape => tr(Msg::PrintOrientationLandscape),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintOptions {
    /// Empty for the default of the system.
    pub printer: String,
    /// As the system calls it; empty for the default of the printer.
    pub paper: String,
    pub orientation: Orientation,
    pub margin: u32,
    /// As large as the page allows, also if the picture is small.
    pub enlarge: bool,
    /// Only the width has to fit; what is too long goes on to the next page.
    pub several_pages: bool,
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            printer: String::new(),
            paper: String::new(),
            orientation: Orientation::Auto,
            margin: 10,
            enlarge: false,
            several_pages: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// The paper as it is looked at.
    pub page: (f32, f32),
    /// Whether that is a quarter turn from how the printer sees it.
    pub turned: bool,
    /// For each page the part of the picture, in pixels, and where it goes.
    pub parts: Vec<(Rect, Place)>,
}

impl PrintOptions {
    pub const WIDEST_MARGIN: u32 = 50;
    pub const MOST_PAGES: usize = 200;

    /// The size of the paper is as the printer sees it.
    pub fn layout(&self, (w, h): (u32, u32), paper: (f32, f32)) -> Result<Layout> {
        let (w, h) = (w.max(1), h.max(1));
        let margin = |side: f32| (self.margin as f32).min((side - LEAST_ROOM) / 2.0).max(0.0);
        let room = |page: (f32, f32)| {
            let margin = margin(page.0.min(page.1));
            (page.0 - 2.0 * margin, page.1 - 2.0 * margin)
        };
        // How long a pixel gets.
        let scale = |page: (f32, f32)| {
            let (room, across) = (room(page), room(page).0 / w as f32);
            let fitting = if self.several_pages { across } else { across.min(room.1 / h as f32) };
            if self.enlarge {
                fitting
            } else {
                fitting.min(PIXEL)
            }
        };
        let sideways = (paper.1, paper.0);
        let turned = match self.orientation {
            // Long pictures are easier to read upright.
            Orientation::Auto => !self.several_pages && scale(sideways) > scale(paper) * 1.01,
            Orientation::Portrait => paper.0 > paper.1,
            Orientation::Landscape => paper.0 < paper.1,
        };
        let page = if turned { sideways } else { paper };
        let (scale, room) = (scale(page), room(page));
        // Rounding must not put a last row on a page of its own.
        let rows = ((room.1 / scale + 0.01) as u32).clamp(1, h);
        let count = h.div_ceil(rows) as usize;
        ensure!(count <= Self::MOST_PAGES, "{}", fmt::print_too_many_pages(count));
        let parts = (0..h).step_by(rows as usize).map(|top| {
            let part = Rect::new(0, top as i32, w, rows.min(h - top));
            let (w, h) = (w as f32 * scale, part.h as f32 * scale);
            let y = if count > 1 { (page.1 - room.1) / 2.0 } else { (page.1 - h) / 2.0 };
            (part, Place { x: (page.0 - w) / 2.0, y, w, h })
        });
        Ok(Layout { page, turned, parts: parts.collect() })
    }
}

/// Every page has the orientation of the paper. If the layout is turned, what is on the
/// page is, so that nobody else has to do it.
pub fn pdf(image: &RgbaImage, layout: &Layout) -> Result<Vec<u8>> {
    const POINTS: f32 = 72.0 / 25.4;
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut starts = Vec::new();
    let mut object = |out: &mut Vec<u8>, head: &str, stream: Option<&[u8]>| -> Result<()> {
        starts.push(out.len());
        writeln!(out, "{} 0 obj", starts.len())?;
        match stream {
            None => writeln!(out, "<< {head} >>")?,
            Some(data) => {
                write!(out, "<< {head} /Length {} >>\nstream\n", data.len())?;
                out.extend(data);
                out.extend(b"\nendstream\n");
            }
        }
        out.extend(b"endobj\n");
        Ok(())
    };
    let (width, height) = (layout.page.0 * POINTS, layout.page.1 * POINTS);
    let (paper_width, paper_height) = if layout.turned { (height, width) } else { (width, height) };
    // The catalog and the list come first, followed by three objects for each page.
    let pages: Vec<String> = (0..layout.parts.len()).map(|index| format!("{} 0 R", 3 + 3 * index)).collect();
    object(&mut out, "/Type /Catalog /Pages 2 0 R", None)?;
    object(&mut out, &format!("/Type /Pages /Count {} /Kids [{}]", pages.len(), pages.join(" ")), None)?;
    for (index, (part, place)) in layout.parts.iter().enumerate() {
        let next = 4 + 3 * index;
        let page = format!(
            "/Type /Page /Parent 2 0 R /MediaBox [0 0 {paper_width:.2} {paper_height:.2}] /Contents {next} 0 R \
             /Resources << /XObject << /P {} 0 R >> >>",
            next + 1
        );
        object(&mut out, &page, None)?;
        // From the bottom left corner, which is where PDF begins.
        let (x, w, h) = (place.x * POINTS, place.w * POINTS, place.h * POINTS);
        let y = height - place.y * POINTS - h;
        let matrix = if layout.turned { [0.0, w, -h, 0.0, height - y, x] } else { [w, 0.0, 0.0, h, x, y] };
        let matrix = matrix.map(|value| format!("{value:.3}")).join(" ");
        object(&mut out, "", Some(format!("q {matrix} cm /P Do Q").as_bytes()))?;
        let piece = output::crop(image, part.x as u32, part.y as u32, part.w, part.h);
        let mut packed = ZlibEncoder::new(Vec::new(), Compression::fast());
        packed.write_all(&output::to_rgb(&piece))?;
        let head = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 \
             /Filter /FlateDecode",
            part.w, part.h
        );
        object(&mut out, &head, Some(&packed.finish()?))?;
    }
    let (end, count) = (out.len(), starts.len() + 1);
    write!(out, "xref\n0 {count}\n0000000000 65535 f \n")?;
    for start in starts {
        writeln!(out, "{start:010} 00000 n ")?;
    }
    write!(out, "trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{end}\n%%EOF\n")?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: (f32, f32) = (210.0, 297.0);

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.1
    }

    /// The only page.
    fn only(options: &PrintOptions, size: (u32, u32), paper: (f32, f32)) -> (Layout, Place) {
        let layout = options.layout(size, paper).unwrap();
        let [(part, place)] = &layout.parts[..] else { panic!("{} pages", layout.parts.len()) };
        assert_eq!((part.w, part.h), size);
        assert!(close(place.x + place.w / 2.0, layout.page.0 / 2.0), "in the middle");
        assert!(close(place.y + place.h / 2.0, layout.page.1 / 2.0), "in the middle");
        (layout.clone(), place.clone())
    }

    #[test]
    fn small_pictures_keep_their_size_unless_it_should_be_larger() {
        let options = PrintOptions::default();
        let (layout, place) = only(&options, (192, 96), A4);
        assert!(close(place.w, 50.8) && close(place.h, 25.4) && !layout.turned);
        let (layout, place) = only(&PrintOptions { enlarge: true, ..options }, (192, 96), A4);
        // It gets larger if the page is turned.
        assert!(layout.turned && layout.page == (297.0, 210.0));
        assert!(close(place.w, 277.0) && close(place.h, 138.5));
    }

    #[test]
    fn large_pictures_are_made_to_fit() {
        let options = PrintOptions::default();
        let (layout, place) = only(&options, (1920, 1080), A4);
        assert!(layout.turned && close(place.w, 277.0));
        let (layout, place) = only(&options, (1000, 5000), A4);
        assert!(!layout.turned && close(place.h, 277.0) && close(place.w, 55.4));
        let upright = PrintOptions { orientation: Orientation::Portrait, ..options.clone() };
        assert!(close(only(&upright, (1920, 1080), A4).1.w, 190.0));
        // A roll of labels is wider than long to begin with.
        let label = (62.0, 29.0);
        assert!(!only(&options, (1920, 1080), label).0.turned);
        assert_eq!(only(&upright, (1920, 1080), label).0.page, (29.0, 62.0));
        // Margins never take all of it.
        let wide = PrintOptions { margin: 50, ..options };
        assert!(close(only(&wide, (4000, 100), label).1.w, 43.0));
    }

    #[test]
    fn long_pictures_can_go_on_several_pages() {
        let options = PrintOptions { several_pages: true, ..PrintOptions::default() };
        let layout = options.layout((1231, 11244), A4).unwrap();
        // 190 mm for 1231 pixels are 1794 rows for 277 mm.
        assert_eq!(layout.parts.len(), 7);
        assert!(!layout.turned);
        let rows: Vec<_> = layout.parts.iter().map(|(part, _)| (part.y as u32, part.h)).collect();
        assert_eq!(rows[..2], [(0, 1794), (1794, 1794)]);
        assert_eq!(rows.iter().map(|(_, h)| h).sum::<u32>(), 11244);
        assert!(layout.parts.iter().all(|(_, place)| close(place.y, 10.0) && close(place.x, 10.0)));
        // What exactly fits stays on one page.
        let one = PrintOptions { enlarge: true, ..options.clone() };
        assert_eq!(one.layout((190, 277), A4).unwrap().parts.len(), 1);
        assert_eq!(one.layout((1900, 2770), A4).unwrap().parts.len(), 1);
        assert!(one.layout((10, 100_000), A4).is_err());
        assert_eq!(options.layout((100, 100), A4).unwrap().parts.len(), 1);
    }

    #[test]
    fn a_pdf_file_has_all_pages_and_knows_where_its_objects_are() {
        let image = RgbaImage::from_fn(60, 400, |x, y| output::rgb(x as u8, y as u8, 9));
        let options = PrintOptions { several_pages: true, enlarge: true, ..PrintOptions::default() };
        let layout = options.layout(image.dimensions(), (105.0, 148.0)).unwrap();
        let file = pdf(&image, &layout).unwrap();
        let text = String::from_utf8_lossy(&file);
        assert_eq!(text.matches("/Type /Page /Parent").count(), layout.parts.len());
        assert!(text.contains("/MediaBox [0 0 297.64 419.53]"));
        let find = |what: &[u8]| file.windows(what.len()).rposition(|part| part == what).unwrap();
        let table = String::from_utf8(file[find(b"xref\n0 ")..].to_vec()).unwrap();
        for (index, line) in table.lines().skip(3).take_while(|line| line.ends_with("n ")).enumerate() {
            let start: usize = line[..10].parse().unwrap();
            assert!(file[start..].starts_with(format!("{} 0 obj", index + 1).as_bytes()));
        }
        let end: usize = text.lines().rev().nth(1).unwrap().parse().unwrap();
        assert!(file[end..].starts_with(b"xref"));
    }
}
