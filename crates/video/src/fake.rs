//! A picture made of numbers: every frame shows its own index in big digits on a colored background, so a test (or a
//! person) can see which frame came. No files, no platform code. An optional delay stands in for a slow decoder.
use crate::{Error, Frame, FrameSource, Info, Result};
use std::{path::Path, sync::{Arc, Mutex}, thread::ThreadId, time::Duration};

/// What a test can look at after the source moved to the cache's thread.
#[derive(Default, Debug)]
pub struct Probe {
    /// Index of every decode, in order.
    pub decoded: Vec<i64>,
    /// The threads that decoded.
    pub threads: Vec<ThreadId>,
    /// Every `seek` asked of the source (seconds), in order: a real decoder starts over at each one.
    pub seeks: Vec<f64>,
}

pub struct FakeSource {
    info: Info,
    delay: Duration,
    probe: Arc<Mutex<Probe>>,
}

impl FakeSource {
    pub fn new(width: u32, height: u32, fps: f64, frames: i64) -> Self {
        let info = Info { width, height, duration: frames as f64 / fps, fps, drop_frame: false, start_frame: 0 };
        FakeSource { info, delay: Duration::ZERO, probe: Arc::default() }
    }
    pub fn with_start(mut self, start_frame: i64, drop_frame: bool) -> Self {
        self.info.start_frame = start_frame;
        self.info.drop_frame = drop_frame;
        self
    }
    pub fn with_delay(mut self, d: Duration) -> Self {
        self.delay = d;
        self
    }
    pub fn probe(&self) -> Arc<Mutex<Probe>> {
        self.probe.clone()
    }
}

const GLYPH_W: usize = 5;
const GLYPH_H: usize = 7;
#[rustfmt::skip]
const DIGITS: [[u8; GLYPH_H]; 10] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
];
const DIGITS_SHOWN: usize = 6; // 000000 .. 999999

/// Pixel scale of a glyph cell for a picture this wide: the six digits take about 60% of the width.
fn cell(width: u32) -> usize {
    ((width as usize * 6 / 10) / (DIGITS_SHOWN * (GLYPH_W + 1))).max(1)
}

fn background(index: i64) -> [u8; 3] {
    // Steps of the golden angle around a dark wheel: neighbors differ, nothing is as bright as the digits.
    let h = (index as f64 * 137.508).rem_euclid(360.0) / 60.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as i32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    [(r * 70.0) as u8 + 20, (g * 70.0) as u8 + 20, (b * 70.0) as u8 + 20]
}

/// A frame of the fake picture (also used by tests to compare).
pub fn render(info: &Info, index: i64) -> Frame {
    let (w, h) = (info.width as usize, info.height as usize);
    let bg = background(index);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for _ in 0..w * h {
        rgba.extend_from_slice(&[bg[0], bg[1], bg[2], 255]);
    }
    let c = cell(info.width);
    let (x0, y0) = ((w.saturating_sub(DIGITS_SHOWN * (GLYPH_W + 1) * c)) / 2, (h.saturating_sub(GLYPH_H * c)) / 2);
    let text = format!("{:0width$}", index.clamp(0, 999_999), width = DIGITS_SHOWN);
    for (d, ch) in text.bytes().enumerate() {
        let glyph = &DIGITS[(ch - b'0') as usize];
        for (gy, row) in glyph.iter().enumerate() {
            for gx in 0..GLYPH_W {
                if row >> (GLYPH_W - 1 - gx) & 1 == 0 {
                    continue;
                }
                for py in 0..c {
                    for px in 0..c {
                        let (x, y) = (x0 + (d * (GLYPH_W + 1) + gx) * c + px, y0 + gy * c + py);
                        if x < w && y < h {
                            let o = (y * w + x) * 4;
                            rgba[o..o + 3].copy_from_slice(&[245, 245, 245]);
                        }
                    }
                }
            }
        }
    }
    Frame { index, width: info.width, height: info.height, rgba }
}

/// Reads the burned-in number back from a fake frame (checks digit cells against the font), None if it isn't one.
pub fn read_number(f: &Frame) -> Option<i64> {
    let (w, h) = (f.width as usize, f.height as usize);
    let c = cell(f.width);
    let (x0, y0) = ((w.saturating_sub(DIGITS_SHOWN * (GLYPH_W + 1) * c)) / 2, (h.saturating_sub(GLYPH_H * c)) / 2);
    let lit = |x: usize, y: usize| f.rgba.get((y * w + x) * 4).is_some_and(|&r| r > 200);
    let mut n = 0i64;
    for d in 0..DIGITS_SHOWN {
        let found = (0..10).find(|&k| {
            (0..GLYPH_H).all(|gy| (0..GLYPH_W).all(|gx| lit(x0 + (d * (GLYPH_W + 1) + gx) * c + c / 2, y0 + gy * c + c / 2) == (DIGITS[k][gy] >> (GLYPH_W - 1 - gx) & 1 == 1)))
        })?;
        n = n * 10 + found as i64;
    }
    Some(n)
}

impl FrameSource for FakeSource {
    fn open(_: &Path) -> Result<Self> {
        Err(Error::Unsupported("the fake source has no files; use FakeSource::new"))
    }
    fn info(&self) -> &Info {
        &self.info
    }
    fn seek(&mut self, t: f64) -> Result<()> {
        self.probe.lock().unwrap().seeks.push(t);
        Ok(())
    }
    fn frame_at(&mut self, t: f64) -> Result<Frame> {
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        let index = self.info.index_at(t);
        {
            let mut p = self.probe.lock().unwrap();
            p.decoded.push(index);
            p.threads.push(std::thread::current().id());
        }
        Ok(render(&self.info, index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn number_reads_back() {
        let mut s = FakeSource::new(320, 180, 24.0, 2000);
        for t in [0.0, 1.0, 41.5, 83.29] {
            let f = s.frame_at(t).unwrap();
            assert_eq!(read_number(&f), Some(f.index), "t={t}");
        }
    }
}
