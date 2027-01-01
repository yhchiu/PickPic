//! Reads the text in a picture, with the PP-OCRv6 models of PaddleOCR.
//!
//! One network marks where there is text, a second one reads each line. Both run
//! on the processor, without anything having to be installed.

mod chinese;
mod layout;

pub use layout::{compose, on_one_line, Fragment};

use anyhow::{ensure, Context as _, Result};
use image::imageops::{self, FilterType};
use image::{Rgb, RgbImage, RgbaImage};
use rten::{Model, ModelOptions, RunOptions, ThreadPool, ValueOrView};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, Tensor};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// What has to be in the folder of the models.
pub const FILES: [&str; 3] = ["PP-OCRv6_small_det.onnx", "PP-OCRv6_small_rec.onnx", "PP-OCRv6_small_rec.yml"];

/// The largest part of a picture to look for text in at once. The memory needed
/// grows with it: about 300 MB for this, which a 32-bit program can still get.
const TILE: (u32, u32) = (1600, 1280);
/// Around each part, so that no letter is seen only in halves.
const OVERLAP: u32 = 64;
/// Text at the very edge of a picture is found less reliably.
const BORDER: u32 = 16;
/// The network halves its input this often.
const MULTIPLE: u32 = 32;

/// From the description of the model: how sure it has to be of a pixel and of a
/// whole box, and by how much the boxes are smaller than the text.
const PIXEL: f32 = 0.2;
const BOX: f32 = 0.45;
const GROW: f32 = 1.4;
/// Below this, what was read is rather an icon or a pattern. Those reach 0.7, and
/// text that is not blurred 0.84.
const SURE: f32 = 0.7;
const LINE_HEIGHT: u32 = 48;

/// Tells how far a job is, and lets it be given up.
#[derive(Debug, Default)]
pub struct Progress {
    lines: AtomicUsize,
    done: AtomicUsize,
    stopped: AtomicBool,
}

impl Progress {
    /// From 0 to 1, once it is known how much there is to read.
    pub fn share(&self) -> Option<f32> {
        let lines = self.lines.load(Ordering::Relaxed);
        (lines > 0).then(|| self.done.load(Ordering::Relaxed) as f32 / lines as f32)
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

pub struct Reader {
    finder: Model,
    reader: Model,
    letters: Vec<String>,
}

impl Reader {
    /// Takes a fraction of a second, so there is no need to keep one around.
    pub fn load(folder: &Path) -> Result<Self> {
        let load = |name: &str| {
            let path = folder.join(name);
            std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))
        };
        // Naming those needed keeps the rest out of the program.
        #[rustfmt::skip]
        let operators = rten::op_registry!(
            Add, AveragePool, BatchNormalization, Concat, Conv, ConvTranspose, Div, Erf, GlobalAveragePool,
            HardSigmoid, Identity, MatMul, MaxPool, Mul, Pow, ReduceMean, Relu, Reshape, Resize, Shape, Sigmoid,
            Slice, Softmax, Sqrt, Squeeze, Sub, Transpose, Unsqueeze
        );
        let options = ModelOptions::with_ops(operators);
        let letters = letters(&String::from_utf8(load(FILES[2])?)?);
        ensure!(!letters.is_empty(), "{} lists no letters", FILES[2]);
        Ok(Self { finder: options.load(load(FILES[0])?)?, reader: options.load(load(FILES[1])?)?, letters })
    }

    /// The pieces of text in a picture, in no particular order. What was found
    /// until then if it is stopped.
    pub fn read(&self, picture: &RgbaImage, progress: &Progress) -> Result<Vec<Fragment>> {
        let picture = on_plain_ground(picture);
        let places = self.find(&picture, progress)?;
        progress.lines.store(places.len(), Ordering::Relaxed);
        let (next, found) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        // Lines are short: reading several at once is faster than sharing the
        // work on each.
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(places.len()).min(16);
        std::thread::scope(|scope| {
            let work = || -> Result<()> {
                let pool = Arc::new(ThreadPool::with_num_threads(1));
                while let Some(place) = places.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if progress.stopped() {
                        break;
                    }
                    let text = self.read_line(&picture, *place, &pool)?;
                    progress.done.fetch_add(1, Ordering::Relaxed);
                    let border = BORDER as f32;
                    let area = [place[0] - border, place[1] - border, place[2] - border, place[3] - border];
                    if let Some(text) = text {
                        found.lock().unwrap().push(Fragment { area, text });
                    }
                }
                Ok(())
            };
            let workers: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
            workers.into_iter().try_for_each(|worker| worker.join().expect("a reader panicked"))
        })?;
        let mut found = found.into_inner().unwrap();
        chinese::keep_traditional(&mut found);
        Ok(found)
    }

    /// Boxes around pieces of text: left, top, right and bottom.
    fn find(&self, picture: &RgbImage, progress: &Progress) -> Result<Vec<[f32; 4]>> {
        let (width, height) = picture.dimensions();
        let mut map = vec![0u8; width as usize * height as usize];
        for (top, bottom) in tiles(height, TILE.1) {
            for (left, right) in tiles(width, TILE.0) {
                if progress.stopped() {
                    return Ok(Vec::new());
                }
                self.mark(picture, [left, top, right, bottom], &mut map)?;
            }
        }
        Ok(boxes(&mut map, width as usize))
    }

    /// Notes for each pixel of a tile how likely it belongs to text, from 0 to 255.
    fn mark(&self, picture: &RgbImage, [left, top, right, bottom]: [u32; 4], map: &mut [u8]) -> Result<()> {
        let (width, height) = picture.dimensions();
        let (x, y) = (left.saturating_sub(OVERLAP), top.saturating_sub(OVERLAP));
        let (w, h) = ((right + OVERLAP).min(width) - x, (bottom + OVERLAP).min(height) - y);
        let part = imageops::crop_imm(picture, x, y, w, h).to_image();
        let (wide, high) = (w.next_multiple_of(MULTIPLE).max(64), h.next_multiple_of(MULTIPLE).max(64));
        let input = planes(&part, wide, high, [0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
        let output: Tensor<f32> = self.finder.run_one(ValueOrView::from(input.view()), None)?.try_into()?;
        ensure!(output.shape() == [1, 1, high as usize, wide as usize], "unexpected answer {:?}", output.shape());
        let output = output.to_vec();
        for row in top..bottom {
            let from = ((row - y) * wide + left - x) as usize;
            let to = (row * width + left) as usize;
            let count = (right - left) as usize;
            for (to, from) in map[to..to + count].iter_mut().zip(&output[from..from + count]) {
                *to = (from * 255.0) as u8;
            }
        }
        Ok(())
    }

    /// `None` if it does not look like text after all.
    fn read_line(&self, picture: &RgbImage, place: [f32; 4], pool: &Arc<ThreadPool>) -> Result<Option<String>> {
        let [left, top, right, bottom] = place.map(|v| v.round() as u32);
        let mut line = imageops::crop_imm(picture, left, top, right - left, bottom - top).to_image();
        if line.height() > line.width() * 2 {
            // Written from top to bottom.
            line = imageops::rotate270(&line);
        }
        let room = line.width() / line.height();
        let width = (line.width() * LINE_HEIGHT).div_ceil(line.height()).max(8);
        let line = imageops::resize(&line, width, LINE_HEIGHT, FilterType::CatmullRom);
        let input = planes(&line, width.next_multiple_of(8).max(LINE_HEIGHT), LINE_HEIGHT, [0.5; 3], [0.5; 3]);
        let options = RunOptions::default().with_thread_pool(Some(pool.clone()));
        let output: Tensor<f32> = self.reader.run_one(ValueOrView::from(input.view()), Some(options))?.try_into()?;
        // Nothing comes first, and a space last.
        let choices = self.letters.len() + 2;
        ensure!(output.shape().last() == Some(&choices), "the letters do not belong to this model");
        // The edge of a window is no "1", however sure the model is.
        let fills = |text: &String| text.chars().count() * 3 >= room as usize;
        Ok(decode(&output.to_vec(), choices, &self.letters).filter(fills))
    }
}

/// For each step along a line there is a probability for every letter. A letter
/// that is seen several times in a row counts once.
fn decode(steps: &[f32], choices: usize, letters: &[String]) -> Option<String> {
    let (mut text, mut last, mut sure, mut count) = (String::new(), 0, 0.0, 0);
    for step in steps.chunks_exact(choices) {
        let (best, share) = step.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
        if best != 0 && best != last {
            text.push_str(letters.get(best - 1).map_or(" ", String::as_str));
            sure += share;
            count += 1;
        }
        last = best;
    }
    let text = text.trim();
    (!text.is_empty() && sure / count as f32 >= SURE).then(|| text.to_owned())
}

/// The list in the description of the model, in YAML.
fn letters(description: &str) -> Vec<String> {
    let lines = description.lines().skip_while(|line| line.trim() != "character_dict:").skip(1);
    let items = lines.map_while(|line| line.strip_prefix("  - "));
    let unquote = |item: &str| {
        let inner =
            |quote| item.strip_prefix(quote).and_then(|item| item.strip_suffix(quote)).filter(|s| !s.is_empty());
        match (inner('\''), inner('"')) {
            (Some(item), _) => item.replace("''", "'"),
            (_, Some(item)) => item.replace("\\\"", "\"").replace("\\\\", "\\"),
            _ => item.to_owned(),
        }
    };
    items.map(unquote).collect()
}

/// With a border in the colour that is most common along the edges.
fn on_plain_ground(picture: &RgbaImage) -> RgbImage {
    let (width, height) = picture.dimensions();
    let on_white = |p: &image::Rgba<u8>| {
        let blend = |c: u8| ((c as u32 * p[3] as u32 + 255 * (255 - p[3] as u32) + 127) / 255) as u8;
        Rgb([blend(p[0]), blend(p[1]), blend(p[2])])
    };
    let mut counts = HashMap::new();
    let edges =
        (0..width).flat_map(|x| [(x, 0), (x, height - 1)]).chain((0..height).flat_map(|y| [(0, y), (width - 1, y)]));
    for (x, y) in edges {
        *counts.entry(on_white(picture.get_pixel(x, y))).or_insert(0) += 1;
    }
    let ground = counts.into_iter().max_by_key(|(color, count)| (*count, color.0)).map_or(Rgb([255; 3]), |c| c.0);
    let mut plain = RgbImage::from_pixel(width + 2 * BORDER, height + 2 * BORDER, ground);
    for (x, y, p) in picture.enumerate_pixels() {
        plain.put_pixel(x + BORDER, y + BORDER, on_white(p));
    }
    plain
}

/// Blue, green and red one after the other, as the models expect. The rest of the
/// area is neutral.
fn planes(picture: &RgbImage, width: u32, height: u32, mean: [f32; 3], spread: [f32; 3]) -> NdTensor<f32, 4> {
    let (w, h) = (width as usize, height as usize);
    let mut data = vec![0.0; 3 * w * h];
    for (channel, plane) in data.chunks_exact_mut(w * h).enumerate() {
        let scale = |v: u8| (v as f32 / 255.0 - mean[channel]) / spread[channel];
        for (row, to) in picture.rows().zip(plane.chunks_exact_mut(w)) {
            for (pixel, to) in row.zip(to) {
                *to = scale(pixel[2 - channel]);
            }
        }
    }
    NdTensor::from_data([1, 3, h, w], data)
}

/// Splits a length into parts that are at most `limit` long with their overlap.
fn tiles(length: u32, limit: u32) -> Vec<(u32, u32)> {
    let count = if length <= limit { 1 } else { length.div_ceil(limit - 2 * OVERLAP) };
    (0..count).map(|i| (length * i / count, length * (i + 1) / count)).collect()
}

/// Boxes around the connected parts of the map, which is used up.
fn boxes(map: &mut [u8], width: usize) -> Vec<[f32; 4]> {
    let height = map.len() / width;
    let threshold = (PIXEL * 255.0) as u8;
    let (mut boxes, mut open) = (Vec::new(), Vec::new());
    for start in 0..map.len() {
        if map[start] <= threshold {
            continue;
        }
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        let (mut sum, mut count) = (0u64, 0u64);
        let mut visit = |i: usize, open: &mut Vec<usize>, map: &mut [u8]| {
            if map[i] > threshold {
                sum += map[i] as u64;
                count += 1;
                map[i] = 0;
                open.push(i);
            }
        };
        visit(start, &mut open, map);
        while let Some(i) = open.pop() {
            let (x, y) = (i % width, i / width);
            (left, right) = (left.min(x), right.max(x + 1));
            (top, bottom) = (top.min(y), bottom.max(y + 1));
            for y in y.saturating_sub(1)..(y + 2).min(height) {
                for x in x.saturating_sub(1)..(x + 2).min(width) {
                    visit(y * width + x, &mut open, map);
                }
            }
        }
        let (w, h) = ((right - left) as f32, (bottom - top) as f32);
        if w.min(h) < 3.0 || (sum as f32) < BOX * 255.0 * count as f32 {
            continue;
        }
        let more = w * h * GROW / (2.0 * (w + h));
        boxes.push([
            (left as f32 - more).max(0.0),
            (top as f32 - more).max(0.0),
            (right as f32 + more).min(width as f32),
            (bottom as f32 + more).min(height as f32),
        ]);
    }
    boxes
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn tiles_cover_everything_and_stay_within_the_limit() {
        for length in [1, 500, 1600, 1601, 3000, 3840, 65000] {
            let tiles = tiles(length, 1600);
            assert_eq!((tiles[0].0, tiles.last().unwrap().1), (0, length));
            assert!(tiles.windows(2).all(|pair| pair[0].1 == pair[1].0));
            assert!(tiles.iter().all(|(from, to)| (to + OVERLAP).min(length) - from.saturating_sub(OVERLAP) <= 1600));
        }
    }

    #[test]
    fn repeated_letters_count_once_unless_something_is_between_them() {
        let letters = ["a".to_owned(), "b".to_owned()];
        // Nothing, a, b, space.
        let steps = |best: &[usize], share: f32| -> Vec<f32> {
            best.iter().flat_map(|b| (0..4).map(move |i| if i == *b { share } else { 0.0 })).collect()
        };
        assert_eq!(decode(&steps(&[0, 1, 1, 0, 1, 3, 2, 2, 0], 0.9), 4, &letters).unwrap(), "aa b");
        assert_eq!(decode(&steps(&[1, 2], 0.3), 4, &letters), None, "not sure enough");
        assert_eq!(decode(&steps(&[0, 3, 0], 0.9), 4, &letters), None, "only a space");
    }

    #[test]
    fn letters_are_read_from_the_description() {
        let text = "PostProcess:\n  name: x\n  character_dict:\n  - '!'\n  - ''''\n  - '\"'\n  - \\\n  - \"\\\\\"\n  - a\nMore:\n  - b\n";
        assert_eq!(letters(text), ["!", "'", "\"", "\\", "\\", "a"]);
    }

    #[test]
    fn boxes_surround_each_connected_part() {
        let mut map = vec![0u8; 60 * 40];
        let mut fill = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>, value| {
            ys.for_each(|y| xs.clone().for_each(|x| map[y * 60 + x] = value));
        };
        fill(10..30, 5..15, 250);
        // Not sure enough, and too thin.
        fill(40..50, 5..15, 60);
        fill(10..50, 30..32, 250);
        let found = boxes(&mut map, 60);
        // 20 by 10: grows by 200 * 1.4 / 60.
        let more = 200.0 * GROW / 60.0;
        assert_eq!(found, [[10.0 - more, 5.0 - more, 30.0 + more, 15.0 + more]]);
    }

    #[test]
    fn transparent_pictures_become_white() {
        let mut picture = RgbaImage::from_pixel(10, 8, Rgba([0; 4]));
        picture.put_pixel(4, 3, Rgba([255, 0, 0, 255]));
        let plain = on_plain_ground(&picture);
        assert_eq!(plain.dimensions(), (10 + 2 * BORDER, 8 + 2 * BORDER));
        assert_eq!(*plain.get_pixel(0, 0), Rgb([255; 3]));
        assert_eq!(*plain.get_pixel(BORDER + 4, BORDER + 3), Rgb([255, 0, 0]));
    }

    /// The models are not part of the source code.
    fn reader() -> Option<Reader> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models");
        if !folder.join(FILES[1]).exists() {
            eprintln!("skipped: run tools/fetch-models.sh first");
            return None;
        }
        Some(Reader::load(&folder).unwrap())
    }

    fn write(picture: &mut RgbaImage, text: &str, x: f32, y: f32, size: f32, color: [u8; 3]) {
        use crate::annotate::{pt, Document, Item, Kind, Style};
        let style = Style { font_size: size, color, ..Style::default() };
        let mut doc = Document::new(std::mem::take(picture));
        let mut item = Item::new(Kind::Text, vec![pt(x, y)], style);
        item.text = text.to_owned();
        doc.add(item);
        *picture = doc.render();
    }

    #[test]
    fn reads_what_is_written_even_across_tiles() {
        let Some(reader) = reader() else { return };
        if !crate::text::can_display(crate::i18n::Locale::ZhTw) {
            return eprintln!("skipped: no fonts installed");
        }
        let mut picture = RgbaImage::from_pixel(2400, 300, Rgba([32, 36, 40, 255]));
        write(&mut picture, "Error 0x80070005: Access is denied.", 20.0, 20.0, 15.0, [230, 230, 230]);
        write(&mut picture, "請到「擷取」頁開啟，選取後直接標註。", 1000.0, 120.0, 16.0, [120, 200, 255]);
        write(&mut picture, "42", 2300.0, 250.0, 14.0, [255, 255, 255]);
        let progress = Progress::default();
        let mut found = reader.read(&picture, &progress).unwrap();
        found.sort_by(|a, b| a.area[1].total_cmp(&b.area[1]));
        let texts: Vec<_> = found.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(texts, ["Error 0x80070005: Access is denied.", "請到「擷取」頁開啟，選取後直接標註。", "42"]);
        assert!((found[0].area[0] - 20.0).abs() < 8.0 && found[2].area[0] > 2290.0, "{found:?}");
        assert_eq!(progress.share(), Some(1.0));

        progress.stop();
        assert!(reader.read(&picture, &progress).unwrap().is_empty());
        let nothing = RgbaImage::from_pixel(1, 1, Rgba([0; 4]));
        assert!(reader.read(&nothing, &Progress::default()).unwrap().is_empty());
        for upright in [true, false] {
            let color =
                |x, y| if (if upright { x } else { y }) < 300 { [32, 160, 64, 255] } else { [32, 64, 192, 255] };
            let halves = RgbaImage::from_fn(600, 600, |x, y| Rgba(color(x, y)));
            assert_eq!(reader.read(&halves, &Progress::default()).unwrap(), [], "an edge is no text");
        }
    }
}
