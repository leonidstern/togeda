//! The tempo map's tick/frame math: a port of the parts of web/src/arrange/tempomap.ts that the snapshot needs
//! (`frameAt`, `tickAt`, steady). Signature changes don't move frames, so they are not here.

use serde::Deserialize;

pub const PPQ: f64 = 960.0;
const MIN_BPM: f64 = 20.0;
const MAX_BPM: f64 = 999.0;

/// A tempo point: from `tick` the tempo is `bpm`; `ramp` glides to it from the point before instead of jumping.
#[derive(Debug, Clone, Deserialize)]
pub struct TempoPoint { pub id: String, pub tick: f64, pub bpm: f64, #[serde(default)] pub ramp: bool }

#[derive(Debug, Clone)]
struct Seg { t0: f64, t1: f64, f0: f64, b0: f64, b1: f64 }

#[derive(Debug, Clone)]
pub struct TempoMap { pub bpm0: f64, pub rate: f64, pub points: Vec<TempoPoint>, segs: Vec<Seg> }

impl TempoMap {
    pub fn new(bpm0: f64, points: &[TempoPoint], rate: f64) -> Self {
        let mut sorted: Vec<&TempoPoint> = points.iter().collect();
        sorted.sort_by(|a, b| a.tick.partial_cmp(&b.tick).unwrap().then_with(|| a.id.cmp(&b.id)));
        // One per tick (the later wins), in tick order (a JS Map keeps the first insertion's place).
        let mut by_tick: Vec<TempoPoint> = vec![];
        for p in sorted {
            if !(p.tick > 0.0 && p.tick.is_finite() && p.bpm >= MIN_BPM && p.bpm <= MAX_BPM) { continue; }
            if let Some(q) = by_tick.iter_mut().find(|q| q.tick == p.tick) { *q = p.clone(); } else { by_tick.push(p.clone()); }
        }
        let mut m = TempoMap { bpm0, rate, points: by_tick, segs: vec![] };
        let (mut t, mut f, mut b) = (0.0, 0.0, bpm0);
        for i in 0..m.points.len() {
            let p = m.points[i].clone();
            let seg = Seg { t0: t, t1: p.tick, f0: f, b0: b, b1: if p.ramp { p.bpm } else { b } };
            f += m.span(&seg, p.tick);
            m.segs.push(seg);
            t = p.tick;
            b = p.bpm;
        }
        m.segs.push(Seg { t0: t, t1: f64::INFINITY, f0: f, b0: b, b1: b });
        m
    }

    pub fn steady(&self) -> bool { self.points.is_empty() }

    fn span(&self, s: &Seg, t: f64) -> f64 {
        let dt = t - s.t0;
        let k = (s.b1 - s.b0) / (s.t1 - s.t0);
        if !k.is_finite() || (k * dt).abs() < 1e-9 * s.b0 { return (dt * 60.0 * self.rate) / (s.b0 * PPQ); }
        ((60.0 * self.rate) / PPQ) * (((s.b0 + k * dt) / s.b0).ln() / k)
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
        if t <= 0.0 { return (t * 60.0 * self.rate) / (self.bpm0 * PPQ); }
        let s = self.seg_at_tick(t);
        s.f0 + self.span(s, t)
    }
    /// The tick heard on frame `f` (not rounded).
    pub fn tick_at(&self, f: f64) -> f64 {
        if f <= 0.0 { return (f * self.bpm0 * PPQ) / (60.0 * self.rate); }
        let s = self.seg_at_frame(f);
        let df = f - s.f0;
        let k = (s.b1 - s.b0) / (s.t1 - s.t0);
        let lin = s.t0 + (df * s.b0 * PPQ) / (60.0 * self.rate);
        if !k.is_finite() || k.abs() < 1e-12 { return lin; }
        let t = s.t0 + (s.b0 * ((df * PPQ * k) / (60.0 * self.rate)).exp_m1_like()) / k;
        if t.is_finite() { t } else { lin }
    }
    /// The tempo at tick t (a ramp's value part way along it).
    pub fn bpm_at(&self, t: f64) -> f64 {
        if t <= 0.0 { return self.bpm0; }
        let s = self.seg_at_tick(t);
        if s.b0 == s.b1 { s.b0 } else { s.b0 + ((s.b1 - s.b0) * (t - s.t0)) / (s.t1 - s.t0) }
    }
}

/// `Math.exp(x) - 1`, written as the TypeScript does it (not `exp_m1`, which rounds differently).
trait ExpMinusOne { fn exp_m1_like(self) -> f64; }
impl ExpMinusOne for f64 { fn exp_m1_like(self) -> f64 { self.exp() - 1.0 } }

/// `Math.round`: halves go up (Rust's `round` sends them away from zero).
pub fn js_round(x: f64) -> f64 {
    if !x.is_finite() { return x; }
    let r = (x + 0.5).floor();
    if r == 0.0 && (x < 0.0 || (x == 0.0 && x.is_sign_negative())) { -0.0 } else { r }
}
