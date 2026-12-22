//! Streaming GIF encoder. Only the area that changed since the previous frame is
//! stored, which is what keeps screen recordings small and encoding fast enough
//! to run while capturing.

use crate::Rect;
use anyhow::{ensure, Result};
use image::RgbaImage;
use std::io::Write;

pub struct GifRecorder<W: Write> {
    encoder: gif::Encoder<W>,
    size: (u32, u32),
    shown: Option<RgbaImage>,
    /// Encoded frame waiting for its duration, and when it appeared (ms).
    pending: Option<(gif::Frame<'static>, u64)>,
    /// End of the last written frame in GIF time units (1/100 s).
    written_cs: u64,
}

impl<W: Write> GifRecorder<W> {
    pub fn new(out: W, width: u32, height: u32) -> Result<Self> {
        ensure!(
            (1..=u16::MAX as u32).contains(&width) && (1..=u16::MAX as u32).contains(&height),
            "region is too large for a GIF"
        );
        let mut encoder = gif::Encoder::new(out, width as u16, height as u16, &[])?;
        encoder.set_repeat(gif::Repeat::Infinite)?;
        Ok(Self { encoder, size: (width, height), shown: None, pending: None, written_cs: 0 })
    }

    /// Adds the screen contents as of `at_ms` since the start of the recording.
    pub fn push(&mut self, frame: RgbaImage, at_ms: u64) -> Result<()> {
        ensure!(frame.dimensions() == self.size, "frame size changed during the recording");
        let area = match &self.shown {
            Some(previous) => match changed_area(previous, &frame) {
                Some(area) => area,
                None => return Ok(()),
            },
            None => Rect::new(0, 0, self.size.0, self.size.1),
        };
        self.flush(at_ms)?;
        let mut part = image::imageops::crop_imm(&frame, area.x as u32, area.y as u32, area.w, area.h).to_image();
        let mut encoded = gif::Frame::from_rgba_speed(area.w as u16, area.h as u16, &mut part, 20);
        encoded.left = area.x as u16;
        encoded.top = area.y as u16;
        encoded.dispose = gif::DisposalMethod::Keep;
        self.pending = Some((encoded, at_ms));
        self.shown = Some(frame);
        Ok(())
    }

    /// Writes the pending frame, shown until `until_ms`.
    fn flush(&mut self, until_ms: u64) -> Result<()> {
        if let Some((mut frame, _)) = self.pending.take() {
            // Derive each delay from absolute time so rounding never accumulates.
            // Browsers slow down anything below 2/100 s.
            let delay = (until_ms / 10).saturating_sub(self.written_cs).clamp(2, u16::MAX as u64);
            frame.delay = delay as u16;
            self.written_cs += delay;
            self.encoder.write_frame(&frame)?;
        }
        Ok(())
    }

    pub fn finish(mut self, end_ms: u64) -> Result<()> {
        self.flush(end_ms)?;
        Ok(())
    }
}

/// Bounding box of the pixels that differ.
pub fn changed_area(a: &RgbaImage, b: &RgbaImage) -> Option<Rect> {
    let (w, h) = a.dimensions();
    if (w, h) != b.dimensions() {
        return Some(Rect::new(0, 0, b.width(), b.height()));
    }
    let stride = w as usize * 4;
    let rows = || a.as_raw().chunks_exact(stride).zip(b.as_raw().chunks_exact(stride));
    let top = rows().position(|(x, y)| x != y)?;
    let bottom = h as usize - rows().rev().position(|(x, y)| x != y)?;
    let (mut left, mut right) = (w as usize, 0);
    for (x, y) in rows().skip(top).take(bottom - top) {
        let mut pixels = x.chunks_exact(4).zip(y.chunks_exact(4));
        if let Some(first) = pixels.position(|(p, q)| p != q) {
            left = left.min(first);
            let last = x.chunks_exact(4).zip(y.chunks_exact(4)).rposition(|(p, q)| p != q).unwrap_or(first);
            right = right.max(last + 1);
        }
    }
    Some(Rect::new(left as i32, top as i32, (right - left) as u32, (bottom - top) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{AnimationDecoder, Rgba};

    fn frame_with_dot(x: u32) -> RgbaImage {
        let mut image = RgbaImage::from_pixel(60, 40, Rgba([255, 255, 255, 255]));
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            image.put_pixel(x + dx, 10 + dy, Rgba([200, 0, 0, 255]));
        }
        image
    }

    #[test]
    fn finds_the_changed_area() {
        let (a, b) = (frame_with_dot(5), frame_with_dot(20));
        assert_eq!(changed_area(&a, &a), None);
        assert_eq!(changed_area(&a, &b), Some(Rect::new(5, 10, 17, 2)));
    }

    #[test]
    fn records_changes_with_real_time_durations() {
        let mut bytes = Vec::new();
        let mut recorder = GifRecorder::new(&mut bytes, 60, 40).unwrap();
        recorder.push(frame_with_dot(5), 0).unwrap();
        recorder.push(frame_with_dot(5), 100).unwrap();
        recorder.push(frame_with_dot(20), 333).unwrap();
        recorder.push(frame_with_dot(30), 666).unwrap();
        recorder.finish(1000).unwrap();

        let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes)).unwrap();
        let frames = decoder.into_frames().collect_frames().unwrap();
        assert_eq!(frames.len(), 3, "an unchanged frame only extends the previous one");
        let delays: Vec<u32> = frames.iter().map(|f| f.delay().numer_denom_ms().0).collect();
        assert_eq!(delays.iter().sum::<u32>(), 1000);
        let last = frames[2].buffer();
        assert!(last.get_pixel(30, 10)[1] < 60, "dot at the new position");
        assert!(last.get_pixel(5, 10)[1] > 200, "dot erased at the old position");
    }
}
