//! The samples under a deep zoom (the web's canvas.ts line mode): past the finest stored peak the timeline reads a
//! file's own samples for the part on screen, from the app's media store (`pcm`), in chunks kept for a while.
//! The painter asks (`want`), the window fetches what was asked after the frame, and the next frame draws them.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// Frames a chunk holds (one channel, the file's own rate).
pub const CHUNK: u64 = 1 << 16;
/// Chunks kept before the oldest go (64 × 256 KB = 16 MB).
const KEEP: usize = 64;
/// Lanczos taps either side of a point between samples (canvas.ts TAPS).
pub const TAPS: i64 = 8;

/// The web's deepest zoom (main.tsx clampZoom), in px a beat: 16 px a sample at the app's 48 kHz, or 1000 px a beat
/// (4000 px a 4/4 bar) when that is deeper.
pub fn max_ppb(bpm: f64) -> f64 {
    (16.0 * 48000.0 * 60.0 / bpm.max(1.0)).max(1000.0)
}

/// Under this many frames a column, the curve the samples make (smooth, as the web's line); at or over it, each
/// column's lowest to highest sample (a few samples a column jitter as min/max).
pub const CURVE: f64 = 4.0;
pub fn curve(frames_per_col: f64) -> bool {
    frames_per_col < CURVE
}

/// Draw the samples (not the peaks) once a pixel covers less than half the finest peak (canvas.ts `line`).
pub fn deep(frames_per_px: f64, finest_per_peak: u32) -> bool {
    frames_per_px < finest_per_peak as f64 / 2.0
}

#[derive(Default)]
pub struct Samples {
    got: HashMap<(String, u64), Arc<Vec<f32>>>,
    order: VecDeque<(String, u64)>,
    /// Asked for and not back yet (and chunks that failed `TRIES` times), so nothing is asked every frame.
    asked: HashSet<(String, u64)>,
    /// Asked by the last frames, for the window to fetch.
    pub want: Vec<(String, u64)>,
    /// Failed fetches by chunk: asked again up to `TRIES` times, then left to the peaks.
    failed: HashMap<(String, u64), u32>,
    /// The frame each chunk was last read (or arrived) in, and this frame's number (`frame`): a chunk read in this
    /// frame or the one before is never the one let go, so a screen that needs more than `KEEP` chunks holds them all
    /// instead of dropping the oldest, asking for it again and drawing those clips from the peaks every other frame.
    used: HashMap<(String, u64), u32>,
    epoch: u32,
}
const TRIES: u32 = 3;

impl Samples {
    /// A new frame of the timeline (chunks read in the last two are kept, see `used`).
    pub fn frame(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }
    fn in_use(&self, k: &(String, u64)) -> bool {
        self.used.get(k).is_some_and(|&e| self.epoch.wrapping_sub(e) <= 1)
    }
    pub fn put(&mut self, hash: &str, chunk: u64, data: Vec<f32>) {
        let k = (hash.to_string(), chunk);
        if self.got.insert(k.clone(), Arc::new(data)).is_none() {
            self.order.push_back(k.clone());
        }
        self.asked.remove(&k);
        self.failed.remove(&k); // a read that worked starts the count again
        self.used.insert(k, self.epoch); // asked for by the frame just drawn: wanted by the next
        while self.order.len() > KEEP {
            // The oldest chunk no recent frame read; none: every one is on screen, so keep them all for now.
            let Some(i) = self.order.iter().position(|o| !self.in_use(o)) else { break };
            if let Some(old) = self.order.remove(i) { self.got.remove(&old); self.used.remove(&old); }
        }
    }
    /// A fetch failed: true when the chunk may be asked again (the next frame that needs it asks).
    pub fn retry(&mut self, hash: &str, chunk: u64) -> bool {
        let k = (hash.to_string(), chunk);
        let n = self.failed.entry(k.clone()).or_insert(0);
        *n += 1;
        if *n >= TRIES { self.asked.insert(k); return false; }
        self.asked.remove(&k);
        true
    }
    /// Asks for the chunks of `[from, to)` not here yet, for frames to come (not kept as in use: let go first).
    pub fn prefetch(&mut self, hash: &str, from: i64, to: i64) {
        let (a, b) = (from.max(0) as u64, to.max(0) as u64);
        if b <= a { return; }
        for c in a / CHUNK..=(b - 1) / CHUNK {
            let k = (hash.to_string(), c);
            if !self.got.contains_key(&k) && self.asked.insert(k.clone()) { self.want.push(k); }
        }
    }
    /// The samples of `[from, to)` (clamped at 0) if every chunk is here; the missing ones are asked for.
    /// The result starts at frame `from.max(0)`; frames past the file's end are missing from it.
    pub fn range(&mut self, hash: &str, from: i64, to: i64) -> Option<(u64, Vec<f32>)> {
        let a = from.max(0) as u64;
        let b = to.max(0) as u64;
        if b <= a { return Some((a, vec![])); }
        let (c0, c1) = (a / CHUNK, (b - 1) / CHUNK);
        let mut all = true;
        for c in c0..=c1 {
            let k = (hash.to_string(), c);
            if !self.got.contains_key(&k) {
                all = false;
                if self.asked.insert(k.clone()) { self.want.push(k); }
            }
        }
        // Read by this frame (the ones here too when another is missing: the next frame wants them all).
        for c in c0..=c1 { let k = (hash.to_string(), c); if self.got.contains_key(&k) { self.used.insert(k, self.epoch); } }
        if !all { return None; }
        let mut out = Vec::with_capacity((b - a) as usize);
        for c in c0..=c1 {
            let d = &self.got[&(hash.to_string(), c)];
            let s = if c == c0 { (a - c * CHUNK) as usize } else { 0 };
            let e = if c == c1 { ((b - c * CHUNK) as usize).min(d.len()) } else { d.len() };
            if s < e { out.extend_from_slice(&d[s..e]); }
            if d.len() < CHUNK as usize { break; } // the file ends in this chunk
        }
        Some((a, out))
    }
}

/// The audio at `t` (frames from `data`'s start) as it plays back: band-limited, Lanczos-windowed sinc (canvas.ts sampleAt).
pub fn sample_at(data: &[f32], t: f64) -> f32 {
    let sinc = |x: f64| if x == 0.0 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
    let k0 = t.floor() as i64;
    let mut v = 0.0;
    for k in (k0 - TAPS + 1)..=(k0 + TAPS) {
        if k < 0 || k >= data.len() as i64 { continue; }
        let d = t - k as f64;
        v += data[k as usize] as f64 * sinc(d) * sinc(d / TAPS as f64);
    }
    v as f32
}

/// Waveform columns tied to the audio, not to the window's edge. Column `j` covers the file's frames from `j` columns'
/// worth after its frame 0 and is drawn at `x(j)`, where `origin` (the screen x of the file's frame 0) is snapped to a
/// device pixel. Scrolling then slides the same columns along, whole device pixels at a time, instead of cutting the
/// audio into new columns at every sub-pixel scroll (which made the waveforms shimmer: "wobbly").
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// The file's frame 0 on screen, on a device pixel.
    pub origin: f64,
    /// Columns a step wide from `origin`.
    pub step: f64,
    /// The first column on show (negative before the file's start) and how many cover `[from, to)`, one past the end.
    pub first: i64,
    pub n: usize,
}
impl Grid {
    pub fn new(origin: f64, from: f64, to: f64, step: f64, dpr: f64) -> Grid {
        let dpr = dpr.max(1.0);
        let origin = (origin * dpr).round() / dpr;
        let first = ((from - origin) / step).floor() as i64;
        let last = ((to - origin) / step).ceil() as i64;
        Grid { origin, step, first, n: (last - first + 1).max(1) as usize }
    }
    /// Screen x of the `k`th column on show.
    pub fn x(&self, k: usize) -> f64 {
        self.origin + (self.first + k as i64) as f64 * self.step
    }
}

/// What a deep-zoomed waveform draws, `n` pixel columns from source frame `f0` at `fpp` frames a pixel, from `data`
/// (starting at source frame `off`): a column's lowest and highest sample while it holds `CURVE` frames or more, else
/// the curve the samples make, one point a column. None where the column is outside the samples.
pub fn columns(data: &[f32], off: u64, f0: f64, fpp: f64, n: usize) -> Vec<Option<(f32, f32)>> {
    let len = data.len() as f64;
    (0..n).map(|i| {
        let a = f0 + i as f64 * fpp - off as f64;
        if !curve(fpp) {
            if a + fpp <= 0.0 || a >= len { return None; }
            let s = a.floor().max(0.0);
            let e = (a + fpp).floor().min(len).max(s + 1.0).min(len);
            let (lo, hi) = data[s as usize..e as usize].iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
            Some((lo, hi))
        } else {
            if a < -(TAPS as f64) || a > len + TAPS as f64 { return None; }
            let v = sample_at(data, a);
            Some((v, v))
        }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_columns_stay_on_the_audio_while_scrolling() {
        // Scrolled by a third of a pixel, then by 10.25 px: the same columns of audio, moved along (dpr 2).
        let a = Grid::new(100.0, 40.0, 400.0, 2.0, 2.0);
        for d in [0.33, 10.25, -7.9] {
            let b = Grid::new(100.0 + d, 40.0, 400.0, 2.0, 2.0);
            let shift = b.origin - a.origin;
            assert!((shift * 2.0 - (shift * 2.0).round()).abs() < 1e-9, "moves whole device pixels");
            // A column of audio keeps its index, so the same frames: only where it is drawn moves.
            let j = 60;
            let xa = a.x((j - a.first) as usize);
            let xb = b.x((j - b.first) as usize);
            assert!(((xb - xa) - shift).abs() < 1e-9);
        }
        // The columns cover the whole visible stretch.
        let g = Grid::new(13.37, 40.0, 400.0, 2.0, 1.0);
        assert!(g.x(0) <= 40.0 && g.x(g.n - 1) >= 400.0);
    }

    #[test]
    fn zoom_limit_is_16_px_a_sample() {
        assert_eq!(max_ppb(120.0), 384_000.0);
        assert_eq!(max_ppb(1_000_000.0), 1000.0);
    }

    #[test]
    fn range_asks_once_then_reads_across_chunks() {
        let mut s = Samples::default();
        assert!(s.range("h", CHUNK as i64 - 2, CHUNK as i64 + 2).is_none());
        assert_eq!(s.want, vec![("h".to_string(), 0), ("h".to_string(), 1)]);
        assert!(s.range("h", 0, 4).is_none());
        assert_eq!(s.want.len(), 2, "asked once");
        s.put("h", 0, (0..CHUNK).map(|i| i as f32).collect());
        s.put("h", 1, vec![-1.0, -2.0, -3.0]); // the file ends 3 frames into chunk 1
        let (a, d) = s.range("h", CHUNK as i64 - 2, CHUNK as i64 + 10).unwrap();
        assert_eq!(a, CHUNK - 2);
        assert_eq!(d, vec![(CHUNK - 2) as f32, (CHUNK - 1) as f32, -1.0, -2.0, -3.0]);
    }

    #[test]
    fn a_screen_of_more_than_keep_chunks_holds_them_all() {
        // A zoom where the clips on screen need more chunks than the store keeps: each frame reads every one, so none
        // goes and comes back (which drew those clips from the peaks every other frame: the zoom flicker).
        let mut s = Samples::default();
        let n = KEEP as u64 + 20;
        for c in 0..n { s.put("h", c, vec![0.0; CHUNK as usize]); s.frame(); for k in 0..=c { s.range("h", (k * CHUNK) as i64, (k * CHUNK + 1) as i64); } }
        for _ in 0..3 {
            s.frame();
            for c in 0..n { assert!(s.range("h", (c * CHUNK) as i64, (c * CHUNK + 1) as i64).is_some(), "chunk {c} still here"); }
        }
        assert!(s.want.is_empty(), "nothing asked again");
        // Off screen for two frames, the oldest go back down to KEEP at the next arrival.
        s.frame(); s.frame();
        s.put("h", n, vec![0.0; CHUNK as usize]);
        assert_eq!(s.order.len(), KEEP);
    }

    #[test]
    fn columns_min_max_then_curve() {
        let d: Vec<f32> = vec![0.0, 1.0, 0.0, -1.0, 0.0, 0.5, 0.0, 0.0];
        let c = columns(&d, 0, 0.0, 4.0, 2);
        assert_eq!(c[0], Some((-1.0, 1.0)));
        assert_eq!(c[1], Some((0.0, 0.5)));
        // Under `CURVE` frames a column it is the curve, not min/max.
        assert_eq!(columns(&d, 0, 1.0, 2.0, 1)[0].map(|(lo, hi)| lo == hi), Some(true));
        // On a sample the curve passes through it.
        let c = columns(&d, 0, 1.0, 0.25, 5);
        assert!((c[0].unwrap().0 - 1.0).abs() < 1e-6);
        assert!(c[1].unwrap().0 > 0.5, "between samples it stays near the peak");
        assert_eq!(columns(&d, 100, 0.0, 1.0, 2), vec![None, None]);
    }

    #[test]
    fn a_failed_chunk_is_asked_again_a_few_times() {
        let mut s = Samples::default();
        assert!(s.range("h", 0, 4).is_none());
        s.want.clear();
        assert!(s.retry("h", 0));
        assert!(s.range("h", 0, 4).is_none());
        assert_eq!(s.want.len(), 1, "asked again");
        s.want.clear();
        assert!(s.retry("h", 0));
        assert!(!s.retry("h", 0), "then left to the peaks");
        assert!(s.range("h", 0, 4).is_none());
        assert!(s.want.is_empty());
        // A read that works clears the count: failing again later gets its tries again.
        let mut s = Samples::default();
        assert!(s.retry("h", 0) && s.retry("h", 0));
        s.put("h", 0, vec![0.0; 4]);
        assert!(s.retry("h", 0), "the count started again");
    }
}
