#![allow(clippy::needless_range_loop, clippy::manual_range_contains, clippy::neg_cmp_op_on_partial_ord, clippy::too_many_arguments)]
//! Loops from a recording (web/src/arrange/loops.ts findLoops, loopPlace.ts bestLoops and alikeIn): where each bar
//! really starts, the loops of 1-16 bars in it ranked by how clean their seam is. Pure: the audio, its beats and
//! hits in, the candidates out. Float32 stores stay float32 (as the Float32Arrays of the TypeScript are) so the
//! numbers are the same ones.
use crate::util::js_round;
use std::collections::{BTreeSet, HashMap};

pub const LOOPS_LENGTHS: [usize; 8] = [1, 2, 3, 4, 6, 8, 12, 16];
const BANDS: [f64; 10] = [30.0, 60.0, 120.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
const NB: usize = 9;
const N: usize = 2048;
const CN: usize = 8192;
pub const ALIKE: f64 = 0.8;

type Bands = [f64; NB];
type Chroma = [f64; 12];

pub struct LoopInput<'a> {
    pub ch: &'a [Vec<f32>],
    pub rate: f64,
    pub bars: Vec<f64>,
    pub beats: Option<Vec<f64>>,
    pub downbeat: Option<f64>,
    pub onsets: Vec<f64>,
    pub beats_per_bar: usize,
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub lengths: Option<Vec<usize>>,
    pub sections: Vec<f64>,
    pub xf_ms: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Seam { pub cut_tail_db: f64, pub carry_in_db: f64, pub level_db: f64, pub tone_db: f64, pub click_db: f64 }
#[derive(Clone, Debug, Default)]
pub struct Loop {
    pub bar: usize, pub bars: usize, pub s: f64, pub e: f64, pub lines: Vec<f64>, pub bpm: f64, pub score: f64, pub seam: Seam,
    pub repeats: f64, pub drift_ms: f64, pub chord_match: f64, pub seam_harmony: f64, pub match_: f64, pub shift: f64, pub on_hits: usize,
    pub notes: Vec<String>, pub also: Option<Vec<usize>>,
}

fn r1(x: f64) -> f64 { js_round(x * 10.0) / 10.0 }
fn r2(x: f64) -> f64 { js_round(x * 100.0) / 100.0 }
fn db(x: f64) -> f64 { 10.0 * (x + 1e-12).log10() }

// ---------- FFT ----------

pub struct Fft { n: usize, rev: Vec<usize>, cos: Vec<f64>, sin: Vec<f64> }
impl Fft {
    pub fn new(n: usize) -> Fft {
        let mut rev = vec![0usize; n];
        let mut j = 0usize;
        for r in rev.iter_mut() {
            *r = j;
            let mut bit = n >> 1;
            while j & bit != 0 { j ^= bit; bit >>= 1; }
            j ^= bit;
        }
        let (mut cos, mut sin) = (vec![0.0; n / 2], vec![0.0; n / 2]);
        for k in 0..n / 2 { let a = (-2.0 * std::f64::consts::PI * k as f64) / n as f64; cos[k] = a.cos(); sin[k] = a.sin(); }
        Fft { n, rev, cos, sin }
    }
    pub fn run(&self, re: &mut [f64], im: &mut [f64]) {
        let n = self.n;
        for i in 0..n { let j = self.rev[i]; if i < j { re.swap(i, j); im.swap(i, j); } }
        let mut len = 2;
        while len <= n {
            let (half, step) = (len >> 1, n / len);
            let mut i = 0;
            while i < n {
                for k in 0..half {
                    let (p, q) = (i + k, i + k + half);
                    let (cr, ci) = (self.cos[k * step], self.sin[k * step]);
                    let xr = re[q] * cr - im[q] * ci;
                    let xi = re[q] * ci + im[q] * cr;
                    re[q] = re[p] - xr; im[q] = im[p] - xi; re[p] += xr; im[p] += xi;
                }
                i += len;
            }
            len <<= 1;
        }
    }
}

/// The analysis state: tables made once.
struct Dsp { f: Fft, c: Fft, hann: Vec<f64>, chann: Vec<f64>, bins: Vec<i8>, cbins: Vec<i8>, re: Vec<f64>, im: Vec<f64>, cre: Vec<f64>, cim: Vec<f64>, mag: Vec<f64> }
impl Dsp {
    fn new(rate: f64) -> Dsp {
        let hann = (0..N).map(|i| 0.5 - 0.5 * ((2.0 * std::f64::consts::PI * i as f64) / (N as f64 - 1.0)).cos()).collect();
        let chann = (0..CN).map(|i| 0.5 - 0.5 * ((2.0 * std::f64::consts::PI * i as f64) / (CN as f64 - 1.0)).cos()).collect();
        let mut bins = vec![-1i8; N / 2];
        for k in 1..N / 2 {
            let f = (k as f64 * rate) / N as f64;
            if f < BANDS[0] || f >= BANDS[BANDS.len() - 1] { continue; }
            let mut band = 0;
            while f >= BANDS[band + 1] { band += 1; }
            bins[k] = band as i8;
        }
        let mut cbins = vec![-1i8; CN / 2];
        for k in 1..CN / 2 {
            let f = (k as f64 * rate) / CN as f64;
            if (110.0..=2000.0).contains(&f) { cbins[k] = (((js_round(12.0 * (f / 440.0).log2() + 69.0) % 12.0) + 12.0) % 12.0) as i8; }
        }
        Dsp { f: Fft::new(N), c: Fft::new(CN), hann, chann, bins, cbins, re: vec![0.0; N], im: vec![0.0; N], cre: vec![0.0; CN], cim: vec![0.0; CN], mag: vec![0.0; CN / 2] }
    }

    /// Mean power in each band over [a, b) of the mid channel: FFT frames of 2048 every `hop`, one frame when shorter.
    fn band_power(&mut self, mid: &[f32], a: f64, b: f64, hop: f64) -> Bands {
        let mut out = [0.0; NB];
        let a = a.floor().max(0.0);
        let b = b.floor().min(mid.len() as f64);
        if b - a < 64.0 { return out; }
        let (a, b) = (a as usize, b as usize);
        let hop = js_round(hop).max(1.0) as usize;
        let mut frames = 0usize;
        let mut at = a;
        loop {
            let len = N.min(b.saturating_sub(at)); // at can pass b after a hop: JS sees a negative length and stops
            if len < 64 || (frames > 0 && len < N / 2) { break; }
            self.re.iter_mut().for_each(|x| *x = 0.0);
            self.im.iter_mut().for_each(|x| *x = 0.0);
            if len == N { for i in 0..N { self.re[i] = mid[at + i] as f64 * self.hann[i]; } }
            else { for i in 0..len { self.re[i] = mid[at + i] as f64 * (0.5 - 0.5 * ((2.0 * std::f64::consts::PI * i as f64) / (len as f64 - 1.0)).cos()); } }
            self.f.run(&mut self.re, &mut self.im);
            for k in 1..N / 2 { let band = self.bins[k]; if band >= 0 { out[band as usize] += self.re[k] * self.re[k] + self.im[k] * self.im[k]; } }
            frames += 1;
            if len < N { break; }
            at += hop;
        }
        for x in out.iter_mut() { *x /= frames.max(1) as f64; }
        out
    }

    /// The 12 pitch classes' energy, 110 Hz to 2 kHz, from one 8192-point frame; the tonal part only.
    fn chroma_at(&mut self, mid: &[f32], center: f64, rate: f64) -> Chroma {
        let mut out = [0.0; 12];
        let a = js_round(center - CN as f64 / 2.0);
        for i in 0..CN {
            let f = a + i as f64;
            self.cre[i] = if f >= 0.0 && f < mid.len() as f64 { mid[f as usize] as f64 * self.chann[i] } else { 0.0 };
            self.cim[i] = 0.0;
        }
        self.c.run(&mut self.cre, &mut self.cim);
        let lo = ((110.0 * CN as f64) / rate).floor() as i64 - 8;
        let hi = ((2000.0 * CN as f64) / rate).ceil() as i64 + 8;
        let from = lo.max(1);
        let to = hi.min(CN as i64 / 2 - 1);
        for k in from..=to { let k = k as usize; self.mag[k] = (self.cre[k] * self.cre[k] + self.cim[k] * self.cim[k]).sqrt(); }
        let mut win: Vec<f64> = Vec::with_capacity(17);
        for k in 1..CN / 2 {
            let c = self.cbins[k];
            if c < 0 { continue; }
            win.clear();
            for j in k as i64 - 8..=k as i64 + 8 { win.push(if j >= 0 && (j as usize) < self.mag.len() { self.mag[j as usize] } else { 0.0 }); }
            win.sort_by(|x, y| x.total_cmp(y));
            out[c as usize] += (self.mag[k] - win[8]).max(0.0);
        }
        out
    }
}

fn cosine(x: &Chroma, y: &Chroma) -> f64 {
    let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
    for i in 0..12 { xy += x[i] * y[i]; xx += x[i] * x[i]; yy += y[i] * y[i]; }
    if xx != 0.0 && yy != 0.0 { xy / (xx * yy).sqrt() } else { 1.0 }
}
fn pitched(x: &Chroma) -> f64 {
    let m = x.iter().fold(0.0, |p, q| p + q) / 12.0;
    if m != 0.0 { x.iter().fold(f64::NEG_INFINITY, |a, b| a.max(*b)) / m } else { 0.0 }
}

fn missing_db(want: &Bands, have: &Bands) -> f64 {
    let top = want.iter().chain(have.iter()).fold(f64::NEG_INFINITY, |a, b| a.max(*b));
    if top <= 0.0 { return 0.0; }
    let (mut d, mut k) = (0.0, 0usize);
    for i in 0..NB {
        if want[i].max(have[i]) < top * 1e-5 { continue; }
        d += (db(want[i]) - db(have[i])).min(30.0).max(0.0);
        k += 1;
    }
    if k > 0 { d / k as f64 } else { 0.0 }
}
fn tone_db(x: &Bands, y: &Bands) -> f64 {
    let (mut w, mut d) = (0.0, 0.0);
    let top = x.iter().chain(y.iter()).fold(f64::NEG_INFINITY, |a, b| a.max(*b));
    for i in 0..NB {
        let wt = x[i].max(y[i]) / if top != 0.0 { top } else { 1.0 };
        if wt < 1e-4 { continue; }
        w += wt; d += wt * (db(x[i]) - db(y[i])).abs();
    }
    if w != 0.0 { d / w } else { 0.0 }
}

fn mid_of(ch: &[Vec<f32>]) -> Vec<f32> {
    if ch.len() == 1 { return ch[0].clone(); }
    if ch.len() == 2 { return ch[0].iter().zip(&ch[1]).map(|(l, r)| (0.5 * (*l as f64 + *r as f64)) as f32).collect(); }
    let mut m = vec![0f32; ch[0].len()];
    for c in ch { for i in 0..m.len() { m[i] = (m[i] as f64 + c[i] as f64 / ch.len() as f64) as f32; } }
    m
}

fn k_weighted(mid: &[f32], rate: f64) -> Vec<f32> {
    if rate != 48000.0 { return mid.to_vec(); }
    let mut out = vec![0f32; mid.len()];
    let st = [[1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585], [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621]];
    for (n, [b0, b1, b2, a1, a2]) in st.iter().enumerate() {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for i in 0..mid.len() {
            let x = if n == 0 { mid[i] as f64 } else { out[i] as f64 };
            let y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            x2 = x1; x1 = x; y2 = y1; y1 = y; out[i] = y as f32;
        }
    }
    out
}
/// A level reader: the mean square over any span in O(1).
fn levels_of(mid: &[f32]) -> impl Fn(f64, f64) -> f64 {
    let mut sum = vec![0f64; mid.len() + 1];
    for i in 0..mid.len() { sum[i + 1] = sum[i] + mid[i] as f64 * mid[i] as f64; }
    let len = mid.len() as f64;
    move |a: f64, b: f64| {
        let (a, b) = (a.floor().max(0.0), b.floor().min(len));
        if b > a { db((sum[b as usize] - sum[a as usize]) / (b - a)) } else { db(0.0) }
    }
}

struct Low { hop: usize, rise: Vec<f32>, env: Vec<f32> }
fn low_rise(mid: &[f32], rate: f64) -> Low {
    let hop = js_round(rate * 0.0025) as usize;
    let a = 1.0 - (-2.0 * std::f64::consts::PI * 150.0 / rate).exp();
    let mut env = vec![0f32; mid.len() / hop];
    let (mut l1, mut l2, mut l3, mut lp, mut e, mut k, mut n) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0usize, 0usize);
    for &m in mid {
        if n >= env.len() { break; }
        l1 += a * (m as f64 - l1); l2 += a * (l1 - l2); l3 += a * (l2 - l3); lp += a * (l3 - lp); e += lp * lp;
        k += 1;
        if k == hop { env[n] = (10.0 * (e / hop as f64 + 1e-10).log10()) as f32; n += 1; e = 0.0; k = 0; }
    }
    let mut rise = vec![0f32; env.len()];
    for i in 4..env.len() { rise[i] = (env[i] as f64 - env[i - 4] as f64).max(0.0) as f32; }
    Low { hop, rise, env }
}
fn low_hits(low: &Low, rate: f64) -> Vec<f64> {
    let (hop, rise, env) = (low.hop, &low.rise, &low.env);
    let w = js_round((0.04 * rate) / hop as f64) as i64;
    let mut peaks: Vec<usize> = vec![];
    let mut lv: Vec<f64> = env.iter().map(|x| *x as f64).filter(|x| *x > -90.0).collect();
    lv.sort_by(|x, y| x.total_cmp(y));
    let loud = lv.get((lv.len() as f64 * 0.95).floor() as usize).copied().unwrap_or(0.0) - 15.0;
    for i in 0..rise.len() {
        if rise[i] < 6.0 { continue; }
        let mut peak = env[i] as f64;
        for q in 1..=4 { peak = peak.max(env.get(i + q).map_or(f64::NEG_INFINITY, |x| *x as f64)); }
        if peak < loud { continue; }
        let mut top = true;
        let lo = (i as i64 - w).max(0) as usize;
        let hi = (i as i64 + w).min(rise.len() as i64 - 1) as usize;
        let mut j = lo;
        while j <= hi && top { if rise[j] > rise[i] || (rise[j] == rise[i] && j < i) { top = false; } j += 1; }
        if top { peaks.push(i); }
    }
    let mut sorted: Vec<f64> = peaks.iter().map(|i| rise[*i] as f64).collect();
    sorted.sort_by(|x, y| x.total_cmp(y));
    let strong = sorted.get((sorted.len() as f64 * 0.9).floor() as usize).copied().unwrap_or(0.0);
    peaks.into_iter().filter(|i| rise[*i] as f64 >= strong / 2.0).map(|i| (i * hop) as f64).collect()
}

fn phase_fix(rate: f64, bars: &[f64], bpb: usize, low: &Low) -> Vec<f64> {
    let _ = rate;
    if bars.len() < 3 { return bars.to_vec(); }
    let (hop, rise) = (low.hop as f64, &low.rise);
    let beat = (bars[bars.len() - 1] - bars[0]) / (bars.len() as f64 - 1.0) / bpb as f64;
    let strength = |d: f64| {
        let mut sum = 0.0;
        for i in 0..bars.len() - 1 {
            for q in 0..bpb {
                let h = js_round((bars[i] + q as f64 * ((bars[i + 1] - bars[i]) / bpb as f64) + d) / hop);
                let mut best = 0.0f64;
                let mut j = h - 2.0;
                while j <= h + 2.0 { best = best.max(if j >= 0.0 { rise.get(j as usize).map_or(0.0, |x| *x as f64) } else { 0.0 }); j += 1.0; }
                sum += if q == 0 { 2.0 * best } else { best };
            }
        }
        sum
    };
    let here = strength(0.0);
    let (mut best_d, mut best) = (0.0, here);
    let mut d = -beat / 2.0;
    while d <= beat / 2.0 { let v = strength(d); if v > best { best = v; best_d = d; } d += hop; }
    if best < here * 1.25 + 1.0 { return bars.to_vec(); }
    bars.iter().map(|b| js_round(b + best_d).max(0.0)).collect()
}

fn snap_bars(rate: f64, bars: &[f64], onsets: &[f64], bpb: usize, mid: &[f32], hit: &mut Vec<bool>) -> Vec<f64> {
    let mut out: Vec<f64> = vec![];
    let mut k = 0usize;
    for i in 0..bars.len() {
        let b = bars[i];
        let bar = if i + 1 < bars.len() { bars[i + 1] - b } else if i > 0 { b - bars[i - 1] } else { rate * 2.0 };
        let reach = (rate * 0.04).min(bar / bpb as f64 / 4.0);
        while k < onsets.len() && onsets[k] < b - reach { k += 1; }
        let mut best: Option<usize> = None;
        let mut j = k;
        while j < onsets.len() && onsets[j] <= b + reach {
            if best.is_none_or(|bi| (onsets[j] - b).abs() < (onsets[bi] - b).abs()) { best = Some(j); }
            j += 1;
        }
        let mut at = match best { Some(bi) => onsets[bi] - js_round(rate * 0.001), None => b };
        let r = js_round(rate * 0.0005);
        let (mut q, mut low) = (at, f64::INFINITY);
        let mut f = (at - r).max(0.0);
        let top = (at + r).min(mid.len() as f64 - 1.0);
        while f <= top { let v = (mid[f as usize] as f64).abs(); if v < low { low = v; q = f; } f += 1.0; }
        at = q.max(0.0);
        let kept = !(i > 0 && at <= out[i - 1]);
        out.push(if kept { at } else { b });
        hit.push(kept && best.is_some());
    }
    out
}

fn align_seam(mid: &[f32], rate: f64, c: &mut Loop) {
    let x = js_round(rate * 0.01) as i64;
    let r = js_round(rate * 0.002) as i64;
    let (s, e0) = (c.s as i64, c.e as i64);
    if s - x < 0 || e0 + r + x > mid.len() as i64 { return; }
    let mut ss = 0.0;
    for i in -x..x { let v = mid[(s + i) as usize] as f64; ss += v * v; }
    let corr = |e: i64| {
        let (mut xy, mut ee) = (0.0, 0.0);
        for i in -x..x { let a = mid[(s + i) as usize] as f64; let b = mid[(e + i) as usize] as f64; xy += a * b; ee += b * b; }
        if ss != 0.0 && ee != 0.0 { xy / (ss * ee).sqrt() } else { 0.0 }
    };
    let (mut best, mut best_c) = (0i64, corr(e0));
    for d in -r..=r { if d == 0 { continue; } let v = corr(e0 + d); if v > best_c + 1e-9 { best_c = v; best = d; } }
    c.e = (e0 + best) as f64;
    let n = c.lines.len();
    c.lines[n - 1] = c.e;
    c.shift = best as f64;
    c.match_ = js_round(best_c * 100.0) / 100.0;
    c.bpm = js_round(c.bpm * (e0 as f64 - c.s) / (c.e - c.s) * 100.0) / 100.0;
}

fn first_kick(kicks: &[f64], s: f64) -> usize {
    let (mut lo, mut hi) = (0usize, kicks.len());
    while lo < hi { let m = (lo + hi) >> 1; if kicks[m] < s { lo = m + 1; } else { hi = m; } }
    lo
}

fn choose_downbeat(d: &mut Dsp, mid: &[f32], rate: f64, beats: &[f64], bpb: usize, given: f64, low: &Low) -> (usize, Vec<Chroma>) {
    let n = beats.len();
    let mut chroma: Vec<Chroma> = Vec::with_capacity(n);
    for j in 0..n {
        let gap = if j + 1 < n { beats[j + 1] - beats[j] } else { let g = beats[j] - beats[j - 1]; if g != 0.0 { g } else { rate / 2.0 } };
        chroma.push(d.chroma_at(mid, beats[j] + gap / 2.0, rate));
    }
    let was = (given as i64).rem_euclid(bpb as i64) as usize;
    if n < bpb * 4 { return (was, chroma); }
    let band: Vec<Bands> = (0..n).map(|j| { let b = beats[j]; d.band_power(mid, b, if j + 1 < n { beats[j + 1] } else { b + (b - beats[j - 1]) }, (N * 2) as f64) }).collect();
    let (mut harm, mut sound, mut hit) = (vec![], vec![], vec![]);
    for j in 0..n {
        harm.push(if j > 0 { 1.0 - cosine(&chroma[j - 1], &chroma[j]) } else { 0.0 });
        sound.push(if j > 0 { tone_db(&band[j - 1], &band[j]) } else { 0.0 });
        let h = js_round(beats[j] / low.hop as f64) as i64;
        let mut r = 0.0f64;
        for q in h - 4..=h + 4 { r = r.max(if q >= 0 { low.rise.get(q as usize).map_or(0.0, |x| *x as f64) } else { 0.0 }); }
        hit.push(r);
    }
    let norm = |x: &[f64]| { let m = x.iter().fold(0.0, |p, q| p + q) / x.len() as f64; let m = if m != 0.0 && !m.is_nan() { m } else { 1.0 }; x.iter().map(|v| v / m).collect::<Vec<f64>>() };
    let (h, s, k) = (norm(&harm), norm(&sound), norm(&hit));
    let score: Vec<f64> = (0..bpb).map(|k0| { let mut t = 0.0; let mut j = k0; while j < n { t += 2.0 * h[j] + s[j] + k[j]; j += bpb; } t }).collect();
    let mut best = was;
    for k0 in 0..bpb { if score[k0] > score[best] { best = k0; } }
    (if score[best] > score[was] * 1.15 { best } else { was }, chroma)
}

pub fn find_loops(inp: &LoopInput) -> Vec<Loop> {
    let (ch, rate, bpb) = (inp.ch, inp.rate, inp.beats_per_bar);
    let lengths: Vec<usize> = inp.lengths.clone().unwrap_or_else(|| LOOPS_LENGTHS.to_vec());
    if ch.is_empty() { return vec![]; }
    let frames = ch.first().map_or(0, Vec::len) as f64;
    let mid = mid_of(ch);
    let rms_db = levels_of(&mid);
    let heard_db = levels_of(&k_weighted(&mid, rate));
    let from = inp.from.unwrap_or(0.0);
    let to = inp.to.unwrap_or(frames).min(frames);
    let low = low_rise(&mid, rate);
    let kicks = low_hits(&low, rate);
    let mut d = Dsp::new(rate);
    let mut raw: Vec<f64> = inp.bars.iter().copied().filter(|b| *b < frames).collect();
    let mut beat_chroma: Option<Vec<Chroma>> = None;
    let mut first_beat = 0usize;
    let beats: Vec<f64> = inp.beats.clone().unwrap_or_default().into_iter().filter(|b| *b < frames).collect();
    if beats.len() >= bpb * 2 {
        let (db0, chroma) = choose_downbeat(&mut d, &mid, rate, &beats, bpb, inp.downbeat.unwrap_or(0.0), &low);
        beat_chroma = Some(chroma); first_beat = db0;
        raw = vec![];
        let mut j = first_beat;
        while j < beats.len() { raw.push(beats[j]); j += bpb; }
    }
    if raw.len() < 2 { return vec![]; }
    let mut on_hit: Vec<bool> = vec![];
    let mut lines = snap_bars(rate, &phase_fix(rate, &raw, bpb, &low), &inp.onsets, bpb, &mid, &mut on_hit);
    let last = lines[lines.len() - 1] + (lines[lines.len() - 1] - lines[lines.len() - 2]);
    if last <= frames { lines.push(last); }
    let beat = (lines[lines.len() - 1] - lines[0]) / (lines.len() as f64 - 1.0) / bpb as f64;
    let w = js_round((rate * 0.1).min(beat / 2.0));
    let mut heads: HashMap<usize, Bands> = HashMap::new();
    let mut beat_tail: HashMap<usize, Bands> = HashMap::new();
    let nbars = lines.len() - 1;
    let bar_bands: Vec<[f64; NB]> = (0..nbars).map(|i| {
        let b = lines[i];
        let p = d.band_power(&mid, b, lines[i + 1], ((N / 2) as f64).max((lines[i + 1] - b - N as f64) / 15.0));
        let mut o = [0.0; NB];
        for q in 0..NB { o[q] = db(p[q]); }
        o
    }).collect();
    let bar_db: Vec<f64> = (0..nbars).map(|i| rms_db(lines[i], lines[i + 1])).collect();
    let bar_chroma: Vec<Chroma> = (0..nbars).map(|i| {
        let b = lines[i];
        let mut out = [0.0; 12];
        let len = lines[i + 1] - b;
        for q in 0..bpb {
            let c = match beat_chroma.as_ref().and_then(|bc| bc.get(first_beat + i * bpb + q)) { Some(c) => *c, None => d.chroma_at(&mid, b + (q as f64 + 0.5) * (len / bpb as f64), rate) };
            for k in 0..12 { out[k] += c[k]; }
        }
        out
    }).collect();
    let tonal = bar_chroma.iter().filter(|c| pitched(c) > 1.6).count() as f64 > bar_chroma.len() as f64 / 2.0;
    let loud = bar_db.iter().fold(f64::NEG_INFINITY, |a, b| a.max(*b));
    let sections: BTreeSet<usize> = inp.sections.iter().map(|f| { let mut b = 0usize; for k in 1..lines.len() { if (lines[k] - f).abs() < (lines[b] - f).abs() { b = k; } } b }).filter(|b| *b > 0).collect();
    let xf = inp.xf_ms > 0.0;
    let alike = |a: usize, b: usize, n: usize| -> f64 {
        let (mut dd, mut k, mut h) = (0.0, 0usize, 0.0);
        for j in 0..n {
            let (Some(x), Some(y)) = (bar_bands.get(a + j), bar_bands.get(b + j)) else { return 0.0 };
            for q in 0..NB { dd += (x[q].max(-90.0) - y[q].max(-90.0)).abs().min(24.0); k += 1; }
            h += ((cosine(&bar_chroma[a + j], &bar_chroma[b + j]) - 0.6) / 0.4).max(0.0);
        }
        let sound = if k > 0 { (1.0 - dd / k as f64 / 12.0).max(0.0) } else { 0.0 };
        if tonal { 0.5 * sound + 0.5 * (h / n as f64) } else { sound }
    };
    let ratios = [2.0 / 3.0, 3.0 / 4.0, 4.0 / 5.0, 5.0 / 4.0, 4.0 / 3.0, 3.0 / 2.0];
    let ratio_name = ["2/3", "3/4", "4/5", "5/4", "4/3", "3/2"];
    let mut out: Vec<Loop> = vec![];
    for &l in &lengths {
        let mut i = 0usize;
        while i + l < lines.len() {
            let ii = i;
            i += 1;
            let i = ii;
            let (s, e) = (lines[i], lines[i + l]);
            if s < from || e > to { continue; }
            let body_max = bar_db[i..i + l].iter().fold(f64::NEG_INFINITY, |a, b| a.max(*b));
            if body_max < (-50f64).max(loud - 30.0) { continue; }
            let hd = |dsp: &mut Dsp, m: &mut HashMap<usize, Bands>, k: usize| -> Bands { *m.entry(k).or_insert_with(|| dsp.band_power(&mid, lines[k], lines[k] + w, (N / 2) as f64)) };
            let (h_end, h_start) = (hd(&mut d, &mut heads, i + l), hd(&mut d, &mut heads, i));
            let cut_tail_db = missing_db(&h_end, &h_start);
            let carry_in_db = missing_db(&h_start, &h_end);
            let level_db = [0.2 * rate, beat, rate].iter().map(|x| heard_db(e - x, e) - heard_db((s - x).max(0.0), s)).fold(0.0, |x: f64, y: f64| if y.abs() > x.abs() { y } else { x });
            let around = ((12.0 / bpb as f64).round() as usize).max(1);
            let harmony_near = |a: usize, b: usize| { let (mut c, mut n) = (0.0, 0usize); for j in 0..around { if let (Some(x), Some(y)) = (bar_chroma.get(a + j), bar_chroma.get(b + j)) { c += cosine(x, y); n += 1; } } if n > 0 { c / n as f64 } else { 1.0 } };
            let seam_harmony = if tonal && i >= around && i + l + around <= bar_chroma.len() { harmony_near(i + l - around, i - around).min(harmony_near(i, i + l)) } else { 1.0 };
            let harmony_off = seam_harmony < 0.8;
            let lb = |dsp: &mut Dsp, m: &mut HashMap<usize, Bands>, k: usize| -> Bands { *m.entry(k).or_insert_with(|| dsp.band_power(&mid, lines[k] - beat, lines[k], (N / 2) as f64)) };
            let tone = if s >= beat { let a = lb(&mut d, &mut beat_tail, i + l); let b = lb(&mut d, &mut beat_tail, i); tone_db(&a, &b) }
                else { let a = lb(&mut d, &mut beat_tail, i + l); let b = d.band_power(&mid, s, s + beat, (N / 2) as f64); tone_db(&a, &b) };
            let (mut jump, mut step, mut steps) = (0.0f64, 1e-9f64, 0usize);
            for c in ch {
                jump = jump.max((c[s as usize] as f64 - c[e as usize - 1] as f64).abs());
                for x in [s, e] {
                    let mut f = (x - 24.0).max(1.0);
                    let hi = (c.len() as f64).min(x + 24.0);
                    while f < hi { step += (c[f as usize] as f64 - c[f as usize - 1] as f64).abs(); steps += 1; f += 1.0; }
                }
            }
            let click_db = 20.0 * (jump / (step / steps.max(1) as f64) + 1e-9).log10();
            let mean = (e - s) / l as f64;
            let drift_ms = ((0..l).map(|j| ((lines[i + j + 1] - lines[i + j]) - mean).abs()).fold(f64::NEG_INFINITY, f64::max) / rate) * 1000.0;
            let repeats = (if i + 2 * l < lines.len() { alike(i, i + l, l) } else { 0.0 }).max(if i >= l { alike(i, i - l, l) } else { 0.0 });
            let crosses = !sections.contains(&i) && sections.iter().any(|b| *b > i && *b < i + l);
            let phrase = sections.contains(&i) || sections.iter().any(|b| *b <= i && (i - b) % l == 0);
            let click = !xf && click_db > 12.0 && jump.abs() > 0.003;
            let mut hit_lines = 0usize;
            for j in 0..=l { if on_hit.get(i + j).copied().unwrap_or(false) { hit_lines += 1; } }
            let q0 = first_kick(&kicks, s);
            let six = (e - s) / (l * bpb * 4) as f64;
            let mut low_in = 0usize;
            while q0 + low_in < kicks.len() && kicks[q0 + low_in] < e { low_in += 1; }
            let gather = |period: f64| {
                let (mut cx, mut cy) = (0.0f64, 0.0f64);
                for q in q0..q0 + low_in { let ph = (2.0 * std::f64::consts::PI * (kicks[q] - s)) / period; cx += ph.cos(); cy += ph.sin(); }
                if low_in > 0 { cx.hypot(cy) / low_in as f64 } else { 1.0 }
            };
            let together = gather(six);
            let slip = if low_in >= l * bpb && together < 0.3 { ratios.iter().map(|r| gather(six / r)).fold(f64::NEG_INFINITY, f64::max) } else { 0.0 };
            let off_grid = slip > together + 0.25;
            let slip_idx = if off_grid { ratios.iter().position(|r| gather(six / r) == slip) } else { None };
            let slip_by = slip_idx.map_or(1.0, |k| ratios[k]);
            let chord_match = if tonal && bar_chroma.get(i + l).is_some() { cosine(&bar_chroma[i], &bar_chroma[i + l]) } else { 1.0 };
            let new_chord = chord_match < 0.85 && cosine(&bar_chroma[i + l - 1], &bar_chroma[i]) < 0.85;
            let penalty = (if off_grid { 8.0 } else { 0.0 }) + (if new_chord { 3.0 } else { 0.0 }) + (if harmony_off && !new_chord { 2.0 } else { 0.0 }) + 2.5 * (cut_tail_db - 0.5).max(0.0) + 2.0 * (carry_in_db - 0.5).max(0.0)
                + 1.5 * level_db.abs() + 1.2 * tone + (if click { 4.0 } else { 0.0 }) + (drift_ms - 5.0).max(0.0) / 4.0 + (if crosses { 4.0 } else { 0.0 }) + (if s - (w) < 0.0 { 1.0 } else { 0.0 });
            let score = js_round(100.0 * (-penalty / 12.0).exp() * (0.55 + 0.35 * repeats + if phrase { 0.1 } else { 0.0 }));
            let mut notes: Vec<String> = vec![];
            use crate::json::num;
            if cut_tail_db > 1.5 { notes.push(format!("cuts a tail ({} dB rings on past the end)", num(r1(cut_tail_db)))); }
            if carry_in_db > 1.5 { notes.push(format!("starts with a tail from before ({} dB)", num(r1(carry_in_db)))); }
            if level_db.abs() > 1.5 { notes.push(format!("level jumps {} {} dB at the seam", if level_db > 0.0 { "down" } else { "up" }, num(r1(level_db.abs())))); }
            if harmony_off && !new_chord { notes.push(format!("the harmony around its seam isn't the take's own ({}% alike over 12 beats)", num(js_round(100.0 * seam_harmony)))); }
            if tone > 4.0 { notes.push(format!("tone changes at the seam ({} dB a band)", num(r1(tone)))); }
            if click { notes.push("clicks without a crossfade".into()); }
            if drift_ms > 15.0 { notes.push(format!("tempo drifts {} ms a bar", num(js_round(drift_ms)))); }
            if crosses { notes.push("crosses a section change".into()); }
            if new_chord { notes.push("its seam is a chord change the take didn't make (its next chord isn't its first)".into()); }
            if off_grid {
                let name = slip_idx.map_or("undefined", |k| ratio_name[k]);
                notes.push(format!("its kicks drift across its beats ({}% together, {}% at {} of the tempo, {} BPM): the tempo found is wrong here, or it changes", num(js_round(100.0 * together)), num(js_round(100.0 * slip)), name, num(js_round(((l * bpb) as f64 * 60.0 * rate / (e - s)) * slip_by))));
            }
            out.push(Loop { bar: i, bars: l, s, e, lines: lines[i..=i + l].to_vec(), bpm: js_round(((l * bpb) as f64 * 60.0 * rate) / (e - s) * 100.0) / 100.0, score,
                seam: Seam { cut_tail_db: r1(cut_tail_db), carry_in_db: r1(carry_in_db), level_db: r1(level_db), tone_db: r1(tone), click_db: r1(click_db) },
                repeats: r2(repeats), drift_ms: r1(drift_ms), chord_match: r2(chord_match), seam_harmony: r2(seam_harmony), match_: 0.0, shift: 0.0, on_hits: hit_lines, notes, also: None });
        }
    }
    out.sort_by(|x, y| y.score.total_cmp(&x.score).then(y.bars.cmp(&x.bars)).then(x.bar.cmp(&y.bar)));
    let mut kept: Vec<Loop> = vec![];
    for c in out { if !kept.iter().any(|k| k.bars == c.bars && k.e.min(c.e) - k.s.max(c.s) > 0.5 * (c.e - c.s)) { kept.push(c); } }
    let mut groups: Vec<Loop> = vec![];
    for c in kept {
        match groups.iter_mut().find(|k| k.bars == c.bars && alike(k.bar, c.bar, c.bars) >= ALIKE) {
            Some(g) => g.also.get_or_insert_with(Vec::new).push(c.bar),
            None => groups.push(c),
        }
    }
    for g in groups.iter_mut() { if let Some(a) = g.also.as_mut() { a.sort(); } }
    for c in groups.iter_mut().take(80) { align_seam(&mid, rate, c); }
    groups
}

/// The list shown (what --pick counts in): each length's best by score, then the rest by score.
pub fn best_loops(loops: &[Loop], max: f64) -> Vec<Loop> {
    let mut seen: Vec<usize> = vec![];
    for x in loops { if !seen.contains(&x.bars) { seen.push(x.bars); } }
    let mut lead: Vec<usize> = seen.iter().map(|l| loops.iter().position(|x| x.bars == *l).unwrap()).collect();
    lead.sort_by(|x, y| loops[*y].score.total_cmp(&loops[*x].score).then(loops[*y].bars.cmp(&loops[*x].bars)));
    let mut all: Vec<usize> = lead.clone();
    all.extend((0..loops.len()).filter(|i| !lead.contains(i)));
    let n = if max.is_nan() { 0 } else if max < 0.0 { loops.len().saturating_sub((-max) as usize) } else { max as usize };
    all.into_iter().take(n).map(|i| loops[i].clone()).collect()
}

/// How alike two stretches of a take are (the sum of its channels), -1 to 1: wrap's equal gain or power.
pub fn alike_in(ch: &[Vec<f32>], s: f64, e: f64, n: f64) -> f64 {
    let mid = |i: f64| -> f64 { ch.iter().fold(0.0, |t, c| t + if i >= 0.0 { c.get(i as usize).map_or(0.0, |x| *x as f64) } else { 0.0 }) };
    let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
    let mut i = 0.0;
    while i < n { let x = mid(e + i); let y = mid(s + i); xy += x * y; xx += x * x; yy += y * y; i += 1.0; }
    xy / (xx * yy + 1e-20).sqrt()
}
