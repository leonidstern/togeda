#![allow(dead_code, clippy::needless_range_loop, clippy::manual_range_contains, clippy::too_many_arguments)]
//! The frequency measures of web/scripts/headless/hearing.ts and spectrum.ts: a signal's 1/3-octave spectrum, the ear's
//! balance of it (ISO 226 contours, sones), its tilt and bumps, and roughness in asper. Plain DSP, the same formulas in
//! the same order so the numbers are the same ones (JS Math.round is `js_round`; Float32Array stores stay f32).
use crate::loops::Fft;
use crate::util::js_round;

/// The ISO 1/3-octave bands, 25 Hz to 16 kHz.
pub const THIRD_HZ: [f64; 29] = [25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0];

fn r1(x: f64) -> f64 { js_round(x * 10.0) / 10.0 }
fn r2(x: f64) -> f64 { js_round(x * 100.0) / 100.0 }
fn p10(x: f64) -> f64 { 10f64.powf(x) }

// ---------- spectrum.ts ----------

/// A spectrum's centroid (Hz) from absolute 1/3-octave levels.
pub fn centroid_of(abs: &[f64]) -> f64 {
    let (mut w, mut a) = (0.0, 0.0);
    for (b, d) in abs.iter().enumerate() { let p = p10(d / 10.0); w += p * THIRD_HZ[b]; a += p; }
    if a != 0.0 { w / a } else { 0.0 }
}
/// Channels as one: a single channel as it is, else the mean of the first two (a float32 store).
pub fn mono_of(ch: &[Vec<f32>]) -> Vec<f32> {
    if ch.len() == 1 { ch[0].clone() } else { ch[0].iter().zip(&ch[1]).map(|(a, b)| ((*a as f64 + *b as f64) / 2.0) as f32).collect() }
}

/// Per 1-second window: power in each 1/3-octave band (absolute, the WAV's own scale). 8192-point frames, half overlapped.
pub fn thirds_per_second(x: &[f32], rate: f64) -> Vec<Vec<f64>> {
    const M: usize = 8192;
    const H: usize = 4096;
    let w: Vec<f64> = (0..M).map(|i| 0.5 - 0.5 * ((2.0 * std::f64::consts::PI * i as f64) / (M - 1) as f64).cos()).collect();
    let edges: Vec<(f64, f64)> = THIRD_HZ.iter().map(|hz| (hz / 2f64.powf(1.0 / 6.0), hz * 2f64.powf(1.0 / 6.0))).collect();
    let band_bin: Vec<i32> = (0..M / 2).map(|k| { let hz = (k as f64 * rate) / M as f64; edges.iter().position(|(lo, hi)| hz >= *lo && hz < *hi).map_or(-1, |p| p as i32) }).collect();
    let mut secs: Vec<Vec<f64>> = vec![];
    let mut count: Vec<f64> = vec![];
    let (mut re, mut im) = (vec![0.0f64; M], vec![0.0f64; M]);
    let fft = Fft::new(M);
    let mut at = 0usize;
    while at + M <= x.len() {
        for i in 0..M { re[i] = x[at + i] as f64 * w[i]; im[i] = 0.0; }
        fft.run(&mut re, &mut im);
        let s = ((at + M / 2) as f64 / rate).floor() as usize;
        while secs.len() <= s { secs.push(vec![0.0; THIRD_HZ.len()]); count.push(0.0); }
        for k in 1..M / 2 { let b = band_bin[k]; if b >= 0 { secs[s][b as usize] += (re[k] * re[k] + im[k] * im[k]) / (M * M) as f64; } }
        count[s] += 1.0;
        at += H;
    }
    secs.iter().enumerate().map(|(i, v)| v.iter().map(|p| if count[i] != 0.0 { p / count[i] } else { 0.0 }).collect()).collect()
}
fn db(p: f64) -> f64 { 10.0 * (p + 1e-14).log10() }
/// The average spectrum over seconds, absolute dB per band.
pub fn average(secs: &[Vec<f64>]) -> Vec<f64> {
    (0..THIRD_HZ.len()).map(|b| db(secs.iter().fold(0.0, |a, s| a + s[b]) / (secs.len().max(1) as f64))).collect()
}
/// A spectrum against its own whole (dB under the total), as togeda-render's ear `third`.
pub fn relative(abs: &[f64]) -> Vec<f64> {
    let all = abs.iter().fold(0.0, |a, d| a + p10(d / 10.0));
    abs.iter().map(|d| js_round((d - 10.0 * (all + 1e-14).log10()) * 10.0) / 10.0).collect()
}

// ---------- hearing.ts 1. Equal loudness ----------

const ISO_F: [f64; 29] = [20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0];
const ISO_AF: [f64; 29] = [0.532, 0.506, 0.48, 0.455, 0.432, 0.409, 0.387, 0.367, 0.349, 0.33, 0.315, 0.301, 0.288, 0.276, 0.267, 0.259, 0.253, 0.25, 0.246, 0.244, 0.243, 0.243, 0.243, 0.242, 0.242, 0.245, 0.254, 0.271, 0.301];
const ISO_LU: [f64; 29] = [-31.6, -27.2, -23.0, -19.1, -15.9, -13.0, -10.3, -8.1, -6.2, -4.5, -3.1, -2.0, -1.1, -0.4, 0.0, 0.3, 0.5, 0.0, -2.7, -4.1, -1.0, 1.7, 2.5, 1.2, -2.1, -7.1, -11.2, -10.7, -3.1];
const ISO_TF: [f64; 29] = [78.5, 68.7, 59.5, 51.1, 44.0, 37.5, 31.5, 26.5, 22.1, 17.9, 14.4, 11.4, 8.6, 6.2, 4.4, 3.0, 2.2, 2.4, 3.5, 1.7, -1.3, -4.2, -6.0, -5.4, -1.5, 6.0, 12.6, 13.9, 12.3];
fn iso_at(hz: f64) -> (f64, f64, f64) {
    let f = ISO_F[ISO_F.len() - 1].min(ISO_F[0].max(hz));
    let x = f.ln();
    let mut i = 0;
    while i < ISO_F.len() - 2 && ISO_F[i + 1] < f { i += 1; }
    let t = (x - ISO_F[i].ln()) / (ISO_F[i + 1].ln() - ISO_F[i].ln());
    let lerp = |a: &[f64; 29]| a[i] + (a[i + 1] - a[i]) * t;
    (lerp(&ISO_AF), lerp(&ISO_LU), lerp(&ISO_TF))
}
/// Loudness level (phon) of a tone or band at `hz` and `spl` dB SPL (ISO 226:2003 solved for the level); 0 under threshold.
pub fn phon_of(hz: f64, spl: f64) -> f64 {
    let (af, lu, tf) = iso_at(hz);
    let a = p10((af * (spl + lu - 94.0)) / 10.0);
    let b = (0.4 * p10((tf + lu) / 10.0 - 9.0)).powf(af);
    if a <= b { return 0.0; }
    0f64.max(40.0 * ((a - b) / 4.47e-3 + 1.15).log10())
}
/// Sones from phons.
pub fn sone_of(phon: f64) -> f64 { if phon <= 0.0 { 0.0 } else if phon >= 40.0 { 2f64.powf((phon - 40.0) / 10.0) } else { (phon / 40.0).powf(2.642) } }

pub const LOUD: f64 = 80.0;
pub const QUIET: f64 = 60.0;
pub const CLUB: f64 = 100.0;

fn groups() -> Vec<Vec<usize>> {
    let mut g: [Vec<usize>; 3] = [vec![], vec![], vec![]];
    let mut out: Vec<Vec<usize>> = vec![];
    for (b, hz) in THIRD_HZ.iter().enumerate() { if *hz <= 80.0 { g[0].push(b) } else if *hz <= 160.0 { g[1].push(b) } else if *hz <= 315.0 { g[2].push(b) } else { out.push(vec![b]) } }
    g.into_iter().filter(|x| !x.is_empty()).chain(out).collect()
}
/// Each 1/3-octave band's loudness in sones, the whole played at `spl` dB SPL.
pub fn heard_bands(abs: &[f64], spl: f64) -> Vec<f64> {
    let pw: Vec<f64> = abs.iter().map(|d| if d.is_finite() { p10(d / 10.0) } else { 0.0 }).collect();
    let all = pw.iter().fold(0.0, |a, p| a + p);
    let mut out = vec![0.0; abs.len()];
    if all <= 0.0 { return out; }
    for g in groups() {
        let p = g.iter().fold(0.0, |a, b| a + pw[*b]);
        if p <= 0.0 { continue; }
        let hz = (g.iter().fold(0.0, |a, b| a + THIRD_HZ[*b].ln() * pw[*b]) / p).exp();
        let n = sone_of(phon_of(hz, spl + 10.0 * (p / all).log10()));
        for b in g { out[b] = (n * pw[b]) / p; }
    }
    out
}
fn share_in(v: &[f64], lo: f64, hi: f64) -> f64 {
    let all = v.iter().fold(0.0, |a, x| a + x);
    if all > 0.0 { v.iter().enumerate().fold(0.0, |a, (b, x)| a + if THIRD_HZ[b] >= lo && THIRD_HZ[b] < hi { *x } else { 0.0 }) / all } else { 0.0 }
}

/// The ear's balance of a spectrum, played at a studio level (hearing.ts Heard).
#[derive(Clone, Debug)]
pub struct Heard { pub low: f64, pub mud: f64, pub harsh: f64, pub air: f64, pub sones: f64, pub quiet_low_db: f64, pub club_low: f64, pub sub_db: Option<f64> }
pub fn heard_of(abs: &[f64]) -> Heard {
    let (loud, quiet) = (heard_bands(abs, LOUD), heard_bands(abs, QUIET));
    let (lo, lq) = (share_in(&loud, 0.0, 160.0), share_in(&quiet, 0.0, 160.0));
    Heard { low: r2(lo), mud: r2(share_in(&loud, 200.0, 500.0)), harsh: r2(share_in(&loud, 2000.0, 5000.0)), air: r2(share_in(&loud, 8000.0, 1e9)), sones: r1(loud.iter().fold(0.0, |a, x| a + x)),
        quiet_low_db: if lo > 0.0 && lq > 0.0 { r1(10.0 * (lq / lo).log10()) } else { 0.0 }, club_low: r2(share_in(&heard_bands(abs, CLUB), 0.0, 160.0)), sub_db: sub_of(abs) }
}
/// The 25 and 31.5 Hz bands against 50-100 Hz (dB of power), None when 50-100 Hz holds nothing.
pub fn sub_of(abs: &[f64]) -> Option<f64> {
    let pw = |lo: f64, hi: f64| THIRD_HZ.iter().enumerate().fold(0.0, |a, (b, hz)| a + if *hz >= lo && *hz <= hi && abs[b].is_finite() { p10(abs[b] / 10.0) } else { 0.0 });
    let (sub, bass, all) = (pw(0.0, 31.5), pw(50.0, 100.0), pw(0.0, 1e9));
    if bass > 1e-6 * all { Some(r1(10.0 * (sub / bass + 1e-9).log10())) } else { None }
}

// ---------- 2. Tilt ----------

#[derive(Clone, Debug)]
pub struct Tilt { pub db_per_oct: f64, pub mud_db: f64, pub harsh_db: f64, pub low_db: f64, pub air_db: f64 }
fn in_harsh(hz: f64) -> bool { hz >= 2000.0 && hz < 5000.0 }
/// The slope of a spectrum (`db` per band at `hz`) and its bumps over the mids' own line; None when too little is there.
pub fn tilt_of(db: &[f64], hz: &[f64]) -> Option<Tilt> {
    struct P { x: f64, y: f64, f: f64 }
    let pts: Vec<P> = hz.iter().enumerate().map(|(b, f)| P { x: (f / 1000.0).log2(), y: db[b], f: *f }).filter(|p| p.y.is_finite() && p.y > -150.0).collect();
    struct L { k: f64, mx: f64, my: f64 }
    impl L { fn at(&self, x: f64) -> f64 { self.my + self.k * (x - self.mx) } }
    let line_of = |ps: &[&P]| -> Option<L> {
        if ps.len() < 2 { return None; }
        let n = ps.len() as f64;
        let (mx, my) = (ps.iter().fold(0.0, |a, p| a + p.x) / n, ps.iter().fold(0.0, |a, p| a + p.y) / n);
        let sxx = ps.iter().fold(0.0, |a, p| a + (p.x - mx) * (p.x - mx));
        let sxy = ps.iter().fold(0.0, |a, p| a + (p.x - mx) * (p.y - my));
        let k = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        Some(L { k, mx, my })
    };
    let whole = line_of(&pts.iter().filter(|p| p.f >= 500.0 && p.f <= 10000.0 && !in_harsh(p.f)).collect::<Vec<_>>());
    let mids = line_of(&pts.iter().filter(|p| p.f >= 500.0 && p.f < 2000.0).collect::<Vec<_>>());
    let (whole, mids) = (whole?, mids?);
    if pts.iter().filter(|p| p.f >= 500.0 && p.f <= 10000.0).count() < 4 { return None; }
    let bump = |pick: &dyn Fn(f64) -> bool| -> f64 {
        let ps: Vec<&P> = pts.iter().filter(|p| pick(p.f)).collect();
        if ps.is_empty() { 0.0 } else { r1(10.0 * (ps.iter().fold(0.0, |a, p| a + p10((p.y - mids.at(p.x)) / 10.0)) / ps.len() as f64).log10()) }
    };
    Some(Tilt { db_per_oct: r1(whole.k), mud_db: bump(&|f| f >= 200.0 && f < 500.0), harsh_db: bump(&in_harsh), low_db: bump(&|f| f >= 40.0 && f < 100.0), air_db: bump(&|f| f >= 12500.0) })
}

// ---------- 3. Roughness ----------

pub fn erb_of(hz: f64) -> f64 { 24.7 * (4.37 * (hz / 1000.0) + 1.0) }
fn erb_number(hz: f64) -> f64 { 21.4 * (4.37e-3 * hz + 1.0).log10() }
fn from_erb_number(e: f64) -> f64 { (p10(e / 21.4) - 1.0) / 4.37e-3 }
pub fn mod_peak(fc: f64) -> f64 { 70.0 * 1f64.min((fc / 1000.0).powf(0.35)) }
pub fn mod_weight(fm: f64, fc: f64) -> f64 { if fm <= 0.0 { 0.0 } else { let l = (fm / mod_peak(fc)).log2(); (-(l * l) / (2.0 * 0.85 * 0.85)).exp() } }
fn next_pow2(n: f64) -> usize { 2f64.powf(n.log2().ceil()) as usize }

/// V8's Math.hypot of two numbers (scaled by the larger, a compensated sum).
fn hypot2(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    if a.is_nan() || b.is_nan() { return if a.is_infinite() || b.is_infinite() { f64::INFINITY } else { f64::NAN }; }
    let max = a.max(b);
    if max == 0.0 { return 0.0; }
    if max.is_infinite() { return f64::INFINITY; }
    let (mut sum, mut comp) = (0.0f64, 0.0f64);
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - comp;
        let pre = sum + summand;
        comp = (pre - sum) - summand;
        sum = pre;
    }
    sum.sqrt() * max
}

/// Roughness of each whole second of a mono signal (asper), scaled by `asper` (the reference's own read).
fn rough_with(x: &[f32], rate: f64, asper: f64) -> Vec<f64> {
    let n_fft = next_pow2(rate * 1.25);
    const B: usize = 2048;
    const ENV: usize = 1024;
    let hop = n_fft / B;
    // A rate this low gives no hop, one this high a buffer of gigabytes: nothing to measure (not a crash).
    if hop == 0 || n_fft > 1 << 22 { return vec![]; }
    let mut out: Vec<f64> = vec![];
    let (lo, hi) = (erb_number(50.0), erb_number(12000f64.min(rate * 0.45)));
    let mut fcs: Vec<f64> = vec![];
    let mut e = lo;
    while e <= hi { fcs.push(from_erb_number(e)); e += 1.0; }
    let (mut re, mut im) = (vec![0.0f64; n_fft], vec![0.0f64; n_fft]);
    let (mut zr, mut zi) = (vec![0.0f64; B], vec![0.0f64; B]);
    let (mut er, mut ei) = (vec![0.0f64; ENV], vec![0.0f64; ENV]);
    let bin_hz = rate / n_fft as f64;
    let mod_hz = rate / hop as f64 / ENV as f64;
    let wts: Vec<Vec<f64>> = fcs.iter().map(|fc| (0..ENV).map(|k| mod_weight((if k <= ENV / 2 { k } else { ENV - k }) as f64 * mod_hz, *fc)).collect()).collect();
    let usable = (rate / hop as f64).floor() as i64;
    let from = 0i64.max(((usable - ENV as i64) as f64 / 2.0).floor() as i64) as usize;
    let (f_big, f_mid, f_env) = (Fft::new(n_fft), Fft::new(B), Fft::new(ENV));
    struct Chan { m: Vec<f64>, level: f64, mean: f64 }
    let mut s = 0usize;
    while (s as f64 + 0.5) * rate <= x.len() as f64 {
        let a = (s as f64 * rate) as usize;
        let n = rate.min((x.len() - a) as f64);
        if n < ENV as f64 * hop as f64 * 0.9 { break; }
        let n_i = n as usize;
        re.iter_mut().for_each(|v| *v = 0.0);
        im.iter_mut().for_each(|v| *v = 0.0);
        let taper = (n * 0.1).floor() as usize;
        for i in 0..n_i {
            let w = if i < taper { 0.5 - 0.5 * ((std::f64::consts::PI * i as f64) / taper as f64).cos() }
                else if i >= n_i - taper { 0.5 - 0.5 * ((std::f64::consts::PI * (n_i - 1 - i) as f64) / taper as f64).cos() } else { 1.0 };
            re[i] = x[a + i] as f64 * w;
        }
        f_big.run(&mut re, &mut im);
        let mut chans: Vec<Chan> = Vec::with_capacity(fcs.len());
        for ci in 0..fcs.len() {
            let (fc, wc) = (fcs[ci], &wts[ci]);
            let bw = 1.019 * erb_of(fc);
            let kc = js_round(fc / bin_hz) as i64;
            zr.iter_mut().for_each(|v| *v = 0.0);
            zi.iter_mut().for_each(|v| *v = 0.0);
            for j in -(B as i64) / 2..(B as i64) / 2 {
                let k = kc + j;
                if k <= 0 || k >= (n_fft / 2) as i64 { continue; }
                let d = (k as f64 * bin_hz - fc) / bw;
                let g = (1.0 + d * d).powf(-2.0);
                if g < 1e-4 { continue; }
                let idx = ((j + B as i64) % B as i64) as usize;
                zr[idx] = re[k as usize] * g;
                zi[idx] = -im[k as usize] * g;
            }
            f_mid.run(&mut zr, &mut zi);
            let mut mean = 0.0;
            for i in 0..ENV { let v = hypot2(zr[from + i], zi[from + i]); er[i] = v; mean += v; }
            mean /= ENV as f64;
            let (mut sx, mut sxy) = (0.0, 0.0);
            for i in 0..ENV { let t = i as f64 - (ENV / 2) as f64; sx += t * t; sxy += t * (er[i] - mean); }
            let slope = if sx != 0.0 { sxy / sx } else { 0.0 };
            for i in 0..ENV { er[i] = er[i] - mean - slope * (i as f64 - (ENV / 2) as f64); ei[i] = 0.0; }
            f_env.run(&mut er, &mut ei);
            for k in 0..ENV { er[k] *= wc[k]; ei[k] *= -wc[k]; }
            f_env.run(&mut er, &mut ei);
            let m: Vec<f64> = (0..ENV).map(|i| er[i] / ENV as f64).collect();
            chans.push(Chan { m, level: mean * mean, mean });
        }
        let top = chans.iter().fold(1e-30f64, |a, c| a.max(c.level));
        let mut r = 0.0;
        for c in 0..chans.len() {
            let ch = &chans[c];
            let ldb = 10.0 * (ch.level / top + 1e-30).log10();
            if ldb < -30.0 || ch.mean <= 0.0 { continue; }
            let mut sq = 0.0;
            for i in 0..ENV { sq += ch.m[i] * ch.m[i]; }
            let depth = 1.2f64.min((std::f64::consts::SQRT_2 * (sq / ENV as f64).sqrt()) / ch.mean);
            let corr = |o: i64| -> f64 {
                let idx = c as i64 + o;
                if idx < 0 || idx as usize >= chans.len() { return 1.0; }
                let d = &chans[idx as usize];
                let (mut p, mut q, mut pq) = (0.0, 0.0, 0.0);
                for i in 0..ENV { p += ch.m[i] * ch.m[i]; q += d.m[i] * d.m[i]; pq += ch.m[i] * d.m[i]; }
                if p > 0.0 && q > 0.0 { 0f64.max(pq / (p * q).sqrt()) } else { 0.0 }
            };
            let audible = 1f64.min((ldb + 30.0) / 20.0);
            let v = depth * corr(-1) * corr(1) * audible;
            r += v * v;
        }
        out.push(r);
        s += 1;
    }
    out.iter().map(|r| js_round((r / asper) * 100.0) / 100.0).collect()
}

/// The scale that makes the reference (1 kHz, 100% AM at 70 Hz, 2 s at 48 kHz) read 1.
fn calibrate() -> f64 {
    let rate = 48000.0;
    let x: Vec<f32> = (0..96000).map(|i| (0.25 * (1.0 + ((2.0 * std::f64::consts::PI * 70.0 * i as f64) / rate).cos()) * ((2.0 * std::f64::consts::PI * 1000.0 * i as f64) / rate).sin()) as f32).collect();
    let r = rough_with(&x, rate, 1.0);
    1e-6f64.max(r.iter().fold(0.0, |a, b| a + b) / r.len() as f64)
}
/// Roughness of each whole second of a mono signal (asper; 0 for a clean sine, 1 for the reference).
pub fn rough_seconds(x: &[f32], rate: f64) -> Vec<f64> { rough_with(x, rate, calibrate()) }
/// A whole signal's roughness: the median second and the worst second (asper).
pub fn rough_of(x: &[f32], rate: f64) -> (f64, f64) {
    let r = rough_seconds(x, rate);
    if r.is_empty() { return (0.0, 0.0); }
    let mut s = r.clone();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    (s[s.len() / 2], s[s.len() - 1])
}
