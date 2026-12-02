//! Finding the picture's cut marks (native/services/PictureRead.cpp scanPicture, the web's video-worker.ts): each
//! frame is reduced to 32 x 18 RGB cells; a cut is where the color histogram of one frame has little in common with
//! the one before, well above how much frames before it changed. Plain arithmetic, so it runs and tests anywhere.
use std::collections::VecDeque;

pub const CELLS_W: usize = 32;
pub const CELLS_H: usize = 18;
const BINS: usize = 16;

/// A frame (RGBA8, `w` x `h`) reduced to 32 x 18 RGB cells by averaging the pixels of each cell.
pub fn cells_of(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; CELLS_W * CELLS_H * 3];
    if w == 0 || h == 0 || rgba.len() < w * h * 4 { return out; }
    for cy in 0..CELLS_H {
        let (y0, y1) = (cy * h / CELLS_H, ((cy + 1) * h / CELLS_H).max(cy * h / CELLS_H + 1).min(h));
        for cx in 0..CELLS_W {
            let (x0, x1) = (cx * w / CELLS_W, ((cx + 1) * w / CELLS_W).max(cx * w / CELLS_W + 1).min(w));
            let mut sum = [0u32; 3];
            let mut n = 0u32;
            // Every other pixel each way is plenty for a cell's average.
            for y in (y0..y1).step_by(2) {
                for x in (x0..x1).step_by(2) {
                    let i = (y * w + x) * 4;
                    for c in 0..3 { sum[c] += rgba[i + c] as u32; }
                    n += 1;
                }
            }
            let o = (cy * CELLS_W + cx) * 3;
            for c in 0..3 { out[o + c] = (sum[c] / n.max(1)) as u8; }
        }
    }
    out
}

/// Fed every frame's cells in order, it says where the cuts are (seconds of play time, after 0).
#[derive(Default)]
pub struct CutFinder {
    prev: Option<Vec<f32>>,
    recent: VecDeque<f64>,
    last_cut: Option<f64>,
    pub cuts: Vec<f64>,
}

impl CutFinder {
    pub fn new() -> Self { Self::default() }
    pub fn push(&mut self, t: f64, cells: &[u8]) {
        const N: usize = CELLS_W * CELLS_H;
        if cells.len() < N * 3 { return; }
        let mut hist = vec![0f32; BINS * 3];
        for i in 0..N { for c in 0..3 { hist[c * BINS + (cells[i * 3 + c] >> 4) as usize] += 1.0; } }
        if let Some(prev) = &self.prev {
            let d = hist.iter().zip(prev).map(|(a, b)| (a - b).abs() as f64).sum::<f64>() / (2.0 * 3.0 * N as f64); // 0 the same colors, 1 none in common
            let usual = if self.recent.is_empty() { 0.0 } else { self.recent.iter().sum::<f64>() / self.recent.len() as f64 };
            if d > 0.3 && d > 3.0 * usual + 0.05 && self.last_cut.is_none_or(|l| t - l >= 0.5) {
                if t > 0.0 { self.cuts.push(t); }
                self.last_cut = Some(t);
            }
            self.recent.push_back(d);
            if self.recent.len() > 8 { self.recent.pop_front(); }
        }
        self.prev = Some(hist);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(r: u8, g: u8, b: u8) -> Vec<u8> { (0..CELLS_W * CELLS_H).flat_map(|_| [r, g, b]).collect() }

    #[test]
    fn a_change_of_scene_is_a_cut_and_a_slow_fade_is_not() {
        let mut f = CutFinder::new();
        for i in 0..48 {
            let t = i as f64 / 24.0;
            // Dark scene for a second, then a bright one: a cut at 1 s.
            f.push(t, &if i < 24 { flat(20, 20, 20) } else { flat(220, 200, 40) });
        }
        assert_eq!(f.cuts, vec![1.0]);
        // A slow brightening of a picture with light and dark in it moves only a few cells across a bin a frame.
        let mut g = CutFinder::new();
        for i in 0..96u32 {
            let px: Vec<u8> = (0..CELLS_W * CELLS_H).flat_map(|k| { let v = ((k % 32) as u32 * 6 + i * 2).min(255) as u8; [v, v, v] }).collect();
            g.push(i as f64 / 24.0, &px);
        }
        assert!(g.cuts.is_empty(), "{:?}", g.cuts);
    }

    #[test]
    fn cuts_are_at_least_half_a_second_apart() {
        let mut f = CutFinder::new();
        for i in 0..24 { f.push(i as f64 / 24.0, &if i % 2 == 0 { flat(0, 0, 0) } else { flat(255, 255, 255) }); }
        // Flicker: the first change is a cut, the ones within half a second after it are not.
        assert!(f.cuts.len() <= 2, "{:?}", f.cuts);
    }

    #[test]
    fn a_frame_becomes_cells_of_its_average() {
        let (w, h) = (64usize, 36usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h { for x in 0..w { let i = (y * w + x) * 4; px[i] = if x < w / 2 { 200 } else { 10 }; px[i + 3] = 255; } }
        let c = cells_of(&px, w, h);
        assert_eq!(c.len(), CELLS_W * CELLS_H * 3);
        assert_eq!(c[0], 200);
        assert_eq!(c[(CELLS_W - 1) * 3], 10);
    }
}
