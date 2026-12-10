//! The tempo map and warp map (web/src/arrange/tempomap.ts, warpmap.ts), ported one for one.
use serde::{Deserialize, Serialize};

pub const PPQ: f64 = 960.0;
pub const MIN_BPM: f64 = 20.0;
pub const MAX_BPM: f64 = 999.0;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TempoPoint { pub id: String, pub tick: f64, pub bpm: f64, #[serde(default)] pub ramp: bool }
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SigChange { pub id: String, pub bar: f64, pub n: u32, pub d: u32 }

#[derive(Debug, Clone, Copy)]
struct Seg { t0: f64, t1: f64, f0: f64, b0: f64, b1: f64 }
#[derive(Debug, Clone, Copy)]
struct SigSeg { bar: f64, tick: f64, n: u32, d: u32, tpb: f64 }

#[derive(Debug, Clone)]
pub struct TempoMap {
    pub bpm0: f64,
    pub rate: f64,
    pub sig0: (u32, u32),
    pub points: Vec<TempoPoint>,
    pub sigs: Vec<SigChange>,
    segs: Vec<Seg>,
    sig_segs: Vec<SigSeg>,
}

pub fn ticks_per_bar(n: u32, d: u32) -> f64 { PPQ * 4.0 * n as f64 / d as f64 }

impl TempoMap {
    pub fn new(bpm0: f64, points: &[TempoPoint], rate: f64, sig0: (u32, u32), sigs: &[SigChange]) -> Self {
        // One point per tick (the later by tick then id wins), in order.
        let mut sorted: Vec<&TempoPoint> = points.iter().collect();
        sorted.sort_by(|a, b| a.tick.partial_cmp(&b.tick).unwrap().then_with(|| a.id.cmp(&b.id)));
        let mut by_tick: Vec<TempoPoint> = vec![];
        for p in sorted {
            if !(p.tick > 0.0 && p.tick.is_finite() && p.bpm >= MIN_BPM && p.bpm <= MAX_BPM) { continue; }
            if let Some(last) = by_tick.last_mut() { if last.tick == p.tick { *last = p.clone(); continue; } }
            by_tick.push(p.clone());
        }
        let mut m = TempoMap { bpm0, rate, sig0, points: by_tick, sigs: vec![], segs: vec![], sig_segs: vec![] };
        let (mut t, mut f, mut b) = (0.0, 0.0, bpm0);
        let pts = m.points.clone();
        for p in &pts {
            let seg = Seg { t0: t, t1: p.tick, f0: f, b0: b, b1: if p.ramp { p.bpm } else { b } };
            m.segs.push(seg);
            f += m.span(&seg, p.tick);
            t = p.tick;
            b = p.bpm;
        }
        m.segs.push(Seg { t0: t, t1: f64::INFINITY, f0: f, b0: b, b1: b });

        let mut ss: Vec<&SigChange> = sigs.iter().collect();
        ss.sort_by(|a, b| a.bar.partial_cmp(&b.bar).unwrap().then_with(|| a.id.cmp(&b.id)));
        let mut by_bar: Vec<SigChange> = vec![];
        for s in ss {
            if !(s.bar.fract() == 0.0 && s.bar > 0.0) { continue; }
            if let Some(last) = by_bar.last_mut() { if last.bar == s.bar { *last = s.clone(); continue; } }
            by_bar.push(s.clone());
        }
        m.sigs = by_bar;
        let (mut bar, mut tick, (mut n, mut d)) = (0.0, 0.0, sig0);
        m.sig_segs.push(SigSeg { bar, tick, n, d, tpb: ticks_per_bar(n, d) });
        for s in m.sigs.clone() {
            tick += (s.bar - bar) * ticks_per_bar(n, d);
            bar = s.bar;
            n = s.n;
            d = s.d;
            m.sig_segs.push(SigSeg { bar, tick, n, d, tpb: ticks_per_bar(n, d) });
        }
        m
    }

    pub fn steady(&self) -> bool { self.points.is_empty() }
    /// The map for the engine (`nativeTempo`): per segment its first frame, its quarters (start, end or None for the
    /// last) and its tempo at each end; per signature the quarter it starts on, num and den.
    pub fn engine_map(&self) -> (Vec<(f64, f64, Option<f64>, f64, f64)>, Vec<(f64, u32, u32)>) {
        let segs = self.segs.iter().map(|s| (s.f0, s.t0 / PPQ, s.t1.is_finite().then(|| s.t1 / PPQ), s.b0, s.b1)).collect();
        let sigs = self.sig_segs.iter().map(|s| (s.tick / PPQ, s.n, s.d)).collect();
        (segs, sigs)
    }

    fn span(&self, s: &Seg, t: f64) -> f64 {
        let dt = t - s.t0;
        let k = (s.b1 - s.b0) / (s.t1 - s.t0);
        if !k.is_finite() || (k * dt).abs() < 1e-9 * s.b0 { return dt * 60.0 * self.rate / (s.b0 * PPQ); }
        (60.0 * self.rate / PPQ) * (((s.b0 + k * dt) / s.b0).ln() / k)
    }
    fn seg_at_tick(&self, t: f64) -> &Seg {
        let s = &self.segs;
        let (mut lo, mut hi) = (0usize, s.len() - 1);
        while lo < hi { let m = (lo + hi + 1) >> 1; if s[m].t0 <= t { lo = m } else { hi = m - 1 } }
        &s[lo]
    }
    fn seg_at_frame(&self, f: f64) -> &Seg {
        let s = &self.segs;
        let (mut lo, mut hi) = (0usize, s.len() - 1);
        while lo < hi { let m = (lo + hi + 1) >> 1; if s[m].f0 <= f { lo = m } else { hi = m - 1 } }
        &s[lo]
    }
    /// The frame tick `t` plays on (not rounded).
    pub fn frame_at(&self, t: f64) -> f64 {
        if t <= 0.0 { return t * 60.0 * self.rate / (self.bpm0 * PPQ); }
        let s = self.seg_at_tick(t);
        s.f0 + self.span(s, t)
    }
    /// The tick heard on frame `f` (not rounded).
    pub fn tick_at(&self, f: f64) -> f64 {
        if f <= 0.0 { return f * self.bpm0 * PPQ / (60.0 * self.rate); }
        let s = self.seg_at_frame(f);
        let df = f - s.f0;
        let k = (s.b1 - s.b0) / (s.t1 - s.t0);
        let lin = s.t0 + df * s.b0 * PPQ / (60.0 * self.rate);
        if !k.is_finite() || k.abs() < 1e-12 { return lin; }
        let t = s.t0 + s.b0 * ((df * PPQ * k / (60.0 * self.rate)).exp() - 1.0) / k;
        if t.is_finite() { t } else { lin }
    }
    /// The tempo at tick t (a ramp's value part way along it).
    pub fn bpm_at(&self, t: f64) -> f64 {
        if t <= 0.0 { return self.bpm0; }
        let s = self.seg_at_tick(t);
        if s.b0 == s.b1 { s.b0 } else { s.b0 + (s.b1 - s.b0) * (t - s.t0) / (s.t1 - s.t0) }
    }
    fn sig_seg_at_tick(&self, t: f64) -> &SigSeg {
        let s = &self.sig_segs;
        let (mut lo, mut hi) = (0usize, s.len() - 1);
        while lo < hi { let m = (lo + hi + 1) >> 1; if s[m].tick <= t { lo = m } else { hi = m - 1 } }
        &s[lo]
    }
    fn sig_seg_at_bar(&self, bar: f64) -> &SigSeg {
        let s = &self.sig_segs;
        let (mut lo, mut hi) = (0usize, s.len() - 1);
        while lo < hi { let m = (lo + hi + 1) >> 1; if s[m].bar <= bar { lo = m } else { hi = m - 1 } }
        &s[lo]
    }
    pub fn sig_at(&self, t: f64) -> (u32, u32) { let s = self.sig_seg_at_tick(t.max(0.0)); (s.n, s.d) }
    pub fn ticks_per_bar_at(&self, t: f64) -> f64 { self.sig_seg_at_tick(t.max(0.0)).tpb }
    pub fn beat_ticks_at(&self, t: f64) -> f64 { PPQ * 4.0 / self.sig_seg_at_tick(t.max(0.0)).d as f64 }
    /// Where bar `bar` (0-based, may be fractional) starts, in ticks.
    pub fn tick_of_bar(&self, bar: f64) -> f64 {
        let s = self.sig_seg_at_bar(bar.max(0.0));
        if bar < 0.0 { bar * self.sig_segs[0].tpb } else { s.tick + (bar - s.bar) * s.tpb }
    }
    /// The bar (0-based, fractional) tick t is in.
    pub fn bar_at(&self, t: f64) -> f64 {
        if t < 0.0 { return t / self.sig_segs[0].tpb; }
        let s = self.sig_seg_at_tick(t);
        s.bar + (t - s.tick) / s.tpb
    }
    /// Where each signature starts: bar, tick, signature.
    pub fn sig_starts(&self) -> Vec<(f64, f64, u32, u32)> { self.sig_segs.iter().map(|s| (s.bar, s.tick, s.n, s.d)).collect() }
    /// This map up to tick `at` and `next` after it (rec 8, Leo 2026-12-05): a tempo change while playing takes effect
    /// a moment past the playhead, so every frame already heard or being rendered keeps its tick and the engine needs
    /// no relocate (each relocate re-cued the streams: ~20 ms of silence per tempo step). Two points join them: at `at`
    /// this map's tempo there (ramping into it if this map ramps there), one tick on `next`'s tempo; then `next`'s
    /// points. Signatures are `next`'s (a signature change moves no frames).
    pub fn spliced(&self, next: &TempoMap, at: f64) -> TempoMap {
        let at = at.round().max(1.0);
        let mut pts: Vec<TempoPoint> = self.points.iter().filter(|p| p.tick < at).cloned().collect();
        let s = self.seg_at_tick(at);
        pts.push(TempoPoint { id: format!("~splice-a{at}"), tick: at, bpm: self.bpm_at(at), ramp: s.b0 != s.b1 });
        pts.push(TempoPoint { id: format!("~splice-b{at}"), tick: at + 1.0, bpm: next.bpm_at(at + 1.0), ramp: false });
        pts.extend(next.points.iter().filter(|p| p.tick > at + 1.0).cloned());
        TempoMap::new(self.bpm0, &pts, self.rate, next.sig0, &next.sigs)
    }
}

/// One warp marker: source frame `f` plays on the clip's beat `b`.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct WarpMarker { pub f: f64, pub b: f64 }
pub const MAX_MARKERS: usize = 1000;

/// A warped clip's map from source frames to its own beats (warpmap.ts).
pub struct WarpMap<'a> { pub markers: &'a [WarpMarker], pub fpb: f64 }
impl<'a> WarpMap<'a> {
    pub fn new(markers: &'a [WarpMarker], wb: f64, rate: f64) -> Self { WarpMap { markers, fpb: rate * 60.0 / wb } }
    pub fn beat(&self, f: f64) -> f64 {
        let m = self.markers;
        if m.is_empty() { return f / self.fpb; }
        if f <= m[0].f { return m[0].b + (f - m[0].f) / self.fpb; }
        let last = m[m.len() - 1];
        if f >= last.f { return last.b + (f - last.f) / self.fpb; }
        let (mut lo, mut hi) = (0, m.len() - 1);
        while hi - lo > 1 { let mid = (lo + hi) >> 1; if m[mid].f <= f { lo = mid } else { hi = mid } }
        m[lo].b + (f - m[lo].f) * (m[hi].b - m[lo].b) / (m[hi].f - m[lo].f)
    }
    pub fn frame(&self, b: f64) -> f64 {
        let m = self.markers;
        if m.is_empty() { return b * self.fpb; }
        if b <= m[0].b { return m[0].f + (b - m[0].b) * self.fpb; }
        let last = m[m.len() - 1];
        if b >= last.b { return last.f + (b - last.b) * self.fpb; }
        let (mut lo, mut hi) = (0, m.len() - 1);
        while hi - lo > 1 { let mid = (lo + hi) >> 1; if m[mid].b <= b { lo = mid } else { hi = mid } }
        m[lo].f + (b - m[lo].b) * (m[hi].f - m[lo].f) / (m[hi].b - m[lo].b)
    }
}

/// Markers from a clip's `wm:<frame>` keys (frame order; one whose beat doesn't pass the one before is dropped).
pub fn read_markers<'a>(entries: impl Iterator<Item = (&'a str, f64)>) -> Vec<WarpMarker> {
    let mut all: Vec<WarpMarker> = entries.filter_map(|(k, v)| {
        let rest = k.strip_prefix("wm:")?;
        let f: f64 = rest.parse().ok()?;
        // Number("1e3") and the like read as numbers in the page too; only whole, non-negative frames count.
        if f.fract() != 0.0 || f < 0.0 || f > 2f64.powi(31) || !v.is_finite() || v.abs() > 1e6 { return None; }
        if rest.is_empty() || rest.trim() != rest { return None; }
        Some(WarpMarker { f, b: v })
    }).collect();
    all.sort_by(|a, b| a.f.partial_cmp(&b.f).unwrap());
    let mut out: Vec<WarpMarker> = vec![];
    for m in all { if out.last().map_or(true, |l| m.b > l.b) { out.push(m); } }
    out.truncate(MAX_MARKERS);
    out
}
