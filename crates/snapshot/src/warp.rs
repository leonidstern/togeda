//! Warped clips at the project tempo (web/src/arrange/warp.ts `Warps`, ported for `fill`). A warped clip plays a
//! render of its whole source, made along its warp map (Seg. BPM and warp markers) at the song's tempo by the app's
//! engine from a recipe (`RenderSpec`); the snapshot names the render by its key and places it like a file. While
//! the render is made the engine streams the clip itself. Same keys as the page, so renders the page asked for are
//! found again.

use crate::input::ClipIn;
use crate::tempo::{js_round, PPQ};
use serde::{Deserialize, Serialize};
use togeda_project::tempo::{TempoMap, WarpMap, WarpMarker};

/// A clip's warp settings (model.ts `Warp`).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct WarpIn {
    pub on: bool,
    /// "complex", "repitch" or "beats".
    pub mode: String,
    #[serde(default)] pub transpose: f64,
    #[serde(default)] pub formants: bool,
}

/// How a warped clip's render is made, for the app's engine (warp.ts `RenderSpec`, applink `RenderSpec`).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RenderSpec {
    pub key: String,
    pub blob: String,
    /// Pairs of (render frame, source frame), flat.
    pub map: Vec<f64>,
    /// 0 Complex, 1 Re-Pitch, 2 Beats.
    pub mode: u8,
    pub transpose: f64,
    pub formants: bool,
}

/// A clip warps (model.ts `isWarped`): Warp on and a Seg. BPM.
pub fn is_warped(c: &ClipIn) -> bool { c.warp.as_ref().is_some_and(|w| w.on) && c.wb.is_some_and(|b| b != 0.0) }

fn markers(c: &ClipIn) -> Vec<WarpMarker> { c.wm.iter().map(|&(f, b)| WarpMarker { f, b }).collect() }

/// The song's tempo where a warped clip plays (model.ts `warpTempo`): one tempo, or the map between the tick its
/// source's first frame falls on and the tick its last does.
#[derive(Debug, Clone, Copy)]
pub enum Tempo { Bpm(f64), Curve { t0: f64, t1: f64 } }

pub fn between(map: &TempoMap, a: f64, b: f64) -> impl Iterator<Item = &togeda_project::tempo::TempoPoint> {
    map.points.iter().filter(move |p| p.tick > a && p.tick < b)
}
pub fn steady_over(map: &TempoMap, a: f64, b: f64) -> bool { between(map, a, b).next().is_none() && map.bpm_at(a) == map.bpm_at(b) }

pub fn warp_tempo(map: &TempoMap, c: &ClipIn, rate: f64, src_frames: f64) -> Tempo {
    if !is_warped(c) || map.steady() { return Tempo::Bpm(map.bpm0); }
    let m = markers(c);
    let w = WarpMap::new(&m, c.wb.unwrap(), rate);
    let b0 = w.beat(0.0);
    let t0 = c.span.s - (w.beat(c.span.o) - b0) * PPQ;
    let t1 = t0 + (w.beat(src_frames) - b0) * PPQ;
    if steady_over(map, t0, t1) { Tempo::Bpm(map.bpm_at(t0.max(0.0))) } else { Tempo::Curve { t0, t1 } }
}

/// A render the clip wants (warp.ts `Job`).
#[derive(Debug, Clone)]
pub struct Job {
    pub key: String,
    pub blob: String,
    pub mode: String,
    pub transpose: f64,
    pub formants: bool,
    pub bpm: f64,
    pub wm: Vec<WarpMarker>,
    pub fpb: f64,
    pub curve: Option<(f64, f64)>,
}

/// A number as JavaScript writes it (`String(n)`, JSON): whole numbers without a point, the rest shortest round trip.
pub fn js_num(x: f64) -> String {
    if x == 0.0 { return "0".into(); }
    if !x.is_finite() { return if x.is_nan() { "NaN".into() } else if x > 0.0 { "Infinity".into() } else { "-Infinity".into() } }
    let a = x.abs();
    if (1e-6..1e21).contains(&a) { return format!("{x}"); }
    // JavaScript's exponent form: 1e-7, 1.5e+21.
    let s = format!("{x:e}");
    match s.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => s,
    }
}

/// FNV-1a over UTF-16 units, as base 36 (warp.ts `hash`).
fn hash(s: &str) -> String {
    let mut h: u32 = 0x811c9dc5;
    for u in s.encode_utf16() { h = (h ^ u as u32).wrapping_mul(0x01000193); }
    let mut n = h as u64;
    if n == 0 { return "0".into(); }
    let mut out = vec![];
    while n > 0 { let d = (n % 36) as u8; out.push(if d < 10 { b'0' + d } else { b'a' + d - 10 }); n /= 36; }
    out.reverse();
    String::from_utf8(out).unwrap()
}

fn json_str(s: &str) -> String { serde_json::to_string(s).unwrap() }

impl Job {
    /// The render clip `c` wants at the song's tempo, or None when it plays its source as it is (warp.ts `job`).
    pub fn of(c: &ClipIn, map: &TempoMap, tempo: Tempo, rate: f64) -> Option<Job> {
        let (Some(blob), Some(w), Some(wb)) = (&c.blob, &c.warp, c.wb) else { return None };
        if !w.on || wb == 0.0 { return None; }
        let wm = markers(c);
        let (transpose, formants) = if w.mode == "repitch" { (0.0, false) } else { (w.transpose, w.formants) };
        let (curve, bpm) = match tempo { Tempo::Curve { t0, t1 } => (Some((t0, t1)), map.bpm_at(t0)), Tempo::Bpm(b) => (None, b) };
        if curve.is_none() && wm.is_empty() && (bpm - wb).abs() < 1e-9 && transpose == 0.0 { return None; }
        let fpb = rate * 60.0 / wb;
        // map.sig(): `${fpb}|${f}:${b},...`
        let sig = format!("{}|{}", js_num(fpb), wm.iter().map(|m| format!("{}:{}", js_num(m.f), js_num(m.b))).collect::<Vec<_>>().join(","));
        let mut parts = vec![json_str(&w.mode), js_num(transpose), formants.to_string(), js_num(bpm), json_str(&sig)];
        if let Some((t0, t1)) = curve {
            // Under a changing tempo the render depends on where the clip sits: its start tick and the points it spans.
            let pts: Vec<String> = between(map, t0, t1).map(|p| format!("[{},{},{}]", js_num(p.tick - t0), js_num(p.bpm), p.ramp)).collect();
            parts.push(format!("[{},[{}],{}]", js_num(js_round(t0 * 1000.0) / 1000.0), pts.join(","), js_num(map.bpm_at(t1))));
        }
        let key = format!("warp:{blob}:{}", hash(&format!("[{}]", parts.join(","))));
        Some(Job { key, blob: blob.clone(), mode: w.mode.clone(), transpose, formants, bpm, wm, fpb, curve })
    }

    fn wmap(&self) -> WarpMap<'_> { WarpMap { markers: &self.wm, fpb: self.fpb } }

    /// Source frame to render frame: its clip beat at the song's tempo, from source frame 0 (warp.ts `placer`).
    pub fn at(&self, map: &TempoMap, rate: f64, f: f64) -> f64 {
        let w = self.wmap();
        let b0 = w.beat(0.0);
        match self.curve {
            Some((t0, _)) => map.frame_at(t0 + (w.beat(f) - b0) * PPQ) - map.frame_at(t0),
            None => (w.beat(f) - b0) * (rate * 60.0 / self.bpm),
        }
    }

    /// The render's map over a file of `frames` (warp.ts `mapPoints`): [render frame, source frame] at its ends, every
    /// marker inside it, and under a tempo map at each tempo point and every half beat of a ramp.
    pub fn points(&self, map: &TempoMap, rate: f64, frames: f64) -> Vec<f64> {
        let mut fs: Vec<f64> = vec![0.0];
        fs.extend(self.wm.iter().map(|m| m.f).filter(|f| *f > 0.0 && *f < frames));
        fs.push(frames);
        if let Some((t0, t1)) = self.curve {
            let w = self.wmap();
            let b0 = w.beat(0.0);
            let src = |t: f64| js_round(w.frame(b0 + (t - t0) / PPQ));
            for p in between(map, t0, t1) { fs.push(src(p.tick)); }
            if between(map, t0, f64::INFINITY).any(|p| p.ramp) {
                let half = PPQ / 2.0;
                let mut t = (t0 / half).ceil() * half;
                while t < t1 { if !steady_over(map, t, t + half) { fs.push(src(t)); } t += half; }
            }
        }
        let mut seen: Vec<f64> = vec![];
        for f in fs { if f >= 0.0 && f <= frames && !seen.contains(&f) { seen.push(f); } }
        seen.sort_by(|a, b| a.total_cmp(b));
        seen.into_iter().flat_map(|f| [self.at(map, rate, f), f]).collect()
    }

    pub fn spec(&self, map: &TempoMap, rate: f64, frames: f64) -> RenderSpec {
        let mode = match self.mode.as_str() { "repitch" => 1, "beats" => 2, _ => 0 };
        RenderSpec { key: self.key.clone(), blob: self.blob.clone(), map: self.points(map, rate, frames), mode, transpose: self.transpose, formants: self.formants }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_as_javascript_writes_them() {
        assert_eq!(js_num(120.0), "120");
        assert_eq!(js_num(28800.0), "28800");
        assert_eq!(js_num(0.5), "0.5");
        assert_eq!(js_num(-3.25), "-3.25");
        assert_eq!(js_num(1e-7), "1e-7");
        assert_eq!(js_num(1.5e21), "1.5e+21");
    }
    #[test]
    fn fnv_in_base_36() {
        assert_eq!(hash(""), "ztntfp"); // 0x811c9dc5
    }
}
