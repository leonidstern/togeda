//! Convert to MIDI (Leo 2026-12-11, "do recs" 1-6 on the audio and voice to MIDI page): audio heard as notes with
//! Togeda's own code, no model. The song side (clips, ticks, the new track) is edit/tomidi.rs.
//!
//! Melody (one voice: singing, humming, whistling, a lead, a bass): the pitch frame by frame by the pYIN method
//! (Mauch and Dixon 2014; the paper, no code taken): YIN's normalized difference, its dips read at 100 thresholds
//! weighted by a Beta(2, 18) prior so each frame gives a few pitch candidates with chances, then the likeliest path
//! through pitch and silence (Viterbi over 20-cent bins, a leap costing more the further it goes). The path is cut into
//! notes where the pitch settles on another semitone or the level attacks again; slides and vibrato stay as the
//! distance from each note's pitch (its pitch bend). The singer's own tuning (a whole take a little flat) is taken off
//! first.
//!
//! Beatbox: a mouth's hits sorted into Kick (a low thump), Snare (a crack of noise in the middle) and Hat (a short
//! hiss up high; Open Hat when it lasts), by the same hit reading as the drum kits (edit::kit::hit_sound).
//!
//! Chords: a chroma of the tonal part (each bin less the median round it) a frame, the bass's own chroma, and the
//! major or minor triad each beat holds most, smoothed so a chord doesn't flicker (Viterbi over 24 chords and none).
use std::f64::consts::PI;

/// Frames of the pitch path: 10 ms apart.
pub const HOP_S: f64 = 0.01;
/// The pitch path's bins: a fifth of a semitone.
const BIN: f64 = 0.2;

// ---------- a small FFT (any power of two) ----------

pub struct Fft { n: usize, rev: Vec<usize>, cos: Vec<f64>, sin: Vec<f64> }
impl Fft {
    pub fn new(n: usize) -> Fft {
        assert!(n.is_power_of_two() && n >= 2);
        let bits = n.trailing_zeros();
        Fft {
            n,
            rev: (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect(),
            cos: (0..n / 2).map(|k| (-2.0 * PI * k as f64 / n as f64).cos()).collect(),
            sin: (0..n / 2).map(|k| (-2.0 * PI * k as f64 / n as f64).sin()).collect(),
        }
    }
    /// In place; `inverse` runs it backwards (not divided by n).
    pub fn run(&self, re: &mut [f64], im: &mut [f64], inverse: bool) {
        let n = self.n;
        for i in 0..n { let j = self.rev[i]; if i < j { re.swap(i, j); im.swap(i, j); } }
        let sg = if inverse { -1.0 } else { 1.0 };
        let mut len = 2;
        while len <= n {
            let (half, step) = (len / 2, n / len);
            for i in (0..n).step_by(len) {
                for k in 0..half {
                    let (p, q, cr, ci) = (i + k, i + k + half, self.cos[k * step], sg * self.sin[k * step]);
                    let (xr, xi) = (re[q] * cr - im[q] * ci, re[q] * ci + im[q] * cr);
                    re[q] = re[p] - xr; im[q] = im[p] - xi; re[p] += xr; im[p] += xi;
                }
            }
            len <<= 1;
        }
    }
}

pub fn hz_to_midi(f: f64) -> f64 { 69.0 + 12.0 * (f / 440.0).log2() }
pub fn midi_to_hz(m: f64) -> f64 { 440.0 * 2f64.powf((m - 69.0) / 12.0) }
fn db(x: f64) -> f64 { 10.0 * (x + 1e-20).log10() }

/// The audio at about 16 kHz (a whole step down from the file's rate, after a windowed-sinc low-pass), and its rate.
pub fn down(mono: &[f32], rate: f64) -> (Vec<f32>, f64) {
    let k = ((rate / 16000.0).floor() as usize).max(1);
    let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
    if k == 1 { return (mono.iter().map(|x| clean(*x)).collect(), rate); }
    let half = 16 * k;
    let fc = 0.45 / k as f64; // of the old rate
    let taps: Vec<f64> = (0..=2 * half).map(|i| {
        let x = i as f64 - half as f64;
        let s = if x == 0.0 { 2.0 * fc } else { (2.0 * PI * fc * x).sin() / (PI * x) };
        s * (0.42 - 0.5 * (2.0 * PI * i as f64 / (2 * half) as f64).cos() + 0.08 * (4.0 * PI * i as f64 / (2 * half) as f64).cos())
    }).collect();
    let n = mono.len() / k;
    let mut out = vec![0f32; n];
    for (o, slot) in out.iter_mut().enumerate() {
        let c = o * k;
        let mut acc = 0.0;
        let lo = c.saturating_sub(half);
        let hi = (c + half).min(mono.len() - 1);
        for j in lo..=hi { acc += clean(mono[j]) as f64 * taps[j + half - c]; }
        *slot = acc as f32;
    }
    (out, rate / k as f64)
}

// ---------- the pitch path ----------

/// One 10 ms frame: its time (the window's middle, seconds), the pitch (MIDI, fractional; NaN when unvoiced), how
/// sure the frame's pitch is (the candidates' chance, 0..1) and its level (dB).
#[derive(Clone, Copy, Debug)]
pub struct Frame { pub t: f64, pub f0: f64, pub p: f64, pub db: f64 }

/// The Beta(2, 18) prior over the 100 thresholds 0.01..1 (pYIN), summing to 1.
fn beta_prior() -> Vec<f64> {
    let pdf = |x: f64| x * (1.0 - x).powi(17);
    let v: Vec<f64> = (0..100).map(|i| pdf(0.01 * (i as f64 + 0.5))).collect();
    let s: f64 = v.iter().sum();
    v.into_iter().map(|x| x / s).collect()
}

/// The pitch, frame by frame, between `lo` and `hi` Hz.
pub fn pitch_path(mono: &[f32], rate: f64, lo: f64, hi: f64) -> Vec<Frame> {
    let (x, sr) = down(mono, rate);
    let tmax = (sr / lo).ceil() as usize;
    let tmin = ((sr / hi).floor() as usize).max(2);
    let w = tmax.max((0.025 * sr) as usize);
    let span = w + tmax + 2;
    let n = (2 * w + tmax + 2).next_power_of_two();
    let hop = (HOP_S * sr).round() as usize;
    if x.len() < span { return vec![]; }
    let frames = (x.len() - span) / hop + 1;
    let prior = beta_prior();
    // Each frame's candidates (pitch MIDI, chance) and level, on all cores.
    let fft = Fft::new(n);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    let chunk = frames.div_ceil(threads).max(1);
    let mut per: Vec<(Vec<(f64, f64)>, f64)> = vec![(vec![], -200.0); frames];
    std::thread::scope(|s| {
        for (ci, part) in per.chunks_mut(chunk).enumerate() {
            let (x, fft, prior) = (&x, &fft, &prior);
            s.spawn(move || {
                let mut re = vec![0.0; n];
                let mut im = vec![0.0; n];
                let mut d = vec![0.0; tmax + 2];
                let mut pre = vec![0.0; span + 1];
                for (k, slot) in part.iter_mut().enumerate() {
                    let at = (ci * chunk + k) * hop;
                    let seg = &x[at..at + span];
                    for i in 0..span { pre[i + 1] = pre[i] + seg[i] as f64 * seg[i] as f64; }
                    re.iter_mut().for_each(|v| *v = 0.0);
                    im.iter_mut().for_each(|v| *v = 0.0);
                    for i in 0..w { re[i] = seg[i] as f64; }
                    for i in 0..span { im[i] = seg[i] as f64; }
                    fft.run(&mut re, &mut im, false);
                    // conj(A)·B from the packed spectrum, A real from re, B real from im.
                    let mut cr = vec![0.0; n];
                    let mut ci2 = vec![0.0; n];
                    for kk in 0..n {
                        let j = (n - kk) % n;
                        let (zr, zi, yr, yi) = (re[kk], im[kk], re[j], -im[j]);
                        let (ar, ai) = ((zr + yr) / 2.0, (zi + yi) / 2.0);
                        let (br, bi) = ((zi - yi) / 2.0, -(zr - yr) / 2.0);
                        cr[kk] = ar * br + ai * bi;
                        ci2[kk] = ar * bi - ai * br;
                    }
                    fft.run(&mut cr, &mut ci2, true);
                    let e0 = pre[w];
                    let level = e0 / w as f64;
                    d[0] = 0.0;
                    for t in 1..=tmax { d[t] = (e0 + (pre[t + w] - pre[t]) - 2.0 * cr[t] / n as f64).max(0.0); }
                    // Cumulative mean normalized difference.
                    let mut run = 0.0;
                    let mut dn = vec![1.0; tmax + 1];
                    for t in 1..=tmax { run += d[t]; dn[t] = if run > 0.0 { d[t] * t as f64 / run } else { 1.0 }; }
                    // Dips, in order of lag.
                    let mut dips: Vec<(f64, f64)> = vec![]; // (lag, value)
                    for t in tmin.max(2)..tmax {
                        if dn[t] < dn[t - 1] && dn[t] <= dn[t + 1] {
                            let (a, b, c) = (dn[t - 1], dn[t], dn[t + 1]);
                            let den = a - 2.0 * b + c;
                            let off = if den.abs() > 1e-12 { (0.5 * (a - c) / den).clamp(-0.5, 0.5) } else { 0.0 };
                            dips.push((t as f64 + off, b - 0.25 * (a - c) * off));
                        }
                    }
                    let mut chance = vec![0.0; dips.len()];
                    if !dips.is_empty() {
                        let gmin = (0..dips.len()).min_by(|&i, &j| dips[i].1.total_cmp(&dips[j].1)).unwrap();
                        for (i, pr) in prior.iter().enumerate() {
                            let th = 0.01 * (i as f64 + 1.0);
                            match dips.iter().position(|dp| dp.1 < th) { Some(j) => chance[j] += pr, None => chance[gmin] += pr * 0.01 }
                        }
                    }
                    let cands = dips.iter().zip(&chance).filter(|(_, c)| **c > 1e-4).map(|(dp, c)| (hz_to_midi(sr / dp.0), *c)).collect();
                    *slot = (cands, db(level));
                }
            });
        }
    });
    // The path, in blocks of about two minutes cut at the quietest frame near each block's end (a long take's
    // back pointers would otherwise take hundreds of megabytes).
    let block = (120.0 / HOP_S) as usize;
    let mut cuts = vec![0];
    while *cuts.last().unwrap() < frames {
        let at = *cuts.last().unwrap();
        let mut end = (at + block).min(frames);
        if end < frames {
            let look = (10.0 / HOP_S) as usize;
            end = (end - look..end).min_by(|&a, &b| per[a].1.total_cmp(&per[b].1)).unwrap_or(end).max(at + 1);
        }
        cuts.push(end);
    }
    // The blocks side by side, a few at a time (each holds its own back pointers).
    let mut parts: Vec<Vec<usize>> = vec![vec![]; cuts.len() - 1];
    for group in (0..parts.len()).collect::<Vec<_>>().chunks(threads.min(4)) {
        let done: Vec<(usize, Vec<usize>)> = std::thread::scope(|s| {
            let hs: Vec<_> = group.iter().map(|&i| { let (a, b, per) = (cuts[i], cuts[i + 1], &per); s.spawn(move || (i, viterbi(&per[a..b], lo, hi))) }).collect();
            hs.into_iter().map(|h| h.join().expect("pitch path block")).collect()
        });
        for (i, p) in done { parts[i] = p; }
    }
    let path: Vec<usize> = parts.concat();
    let (m0, m1) = (hz_to_midi(lo), hz_to_midi(hi));
    let nb = (((m1 - m0) / BIN).ceil() as usize).max(1);
    let t0 = (w + tmax) as f64 / 2.0 / sr;
    (0..frames).map(|fi| {
        let (cands, lv) = &per[fi];
        let st = path[fi];
        let total: f64 = cands.iter().map(|c| c.1).sum();
        let f0 = if st < nb {
            let centre = m0 + st as f64 * BIN;
            cands.iter().filter(|c| (c.0 - centre).abs() <= 1.5 * BIN).max_by(|a, b| a.1.total_cmp(&b.1)).map_or(centre, |c| c.0)
        } else { f64::NAN };
        Frame { t: t0 + (fi * hop) as f64 / sr, f0, p: total.min(1.0), db: *lv }
    }).collect()
}

/// The pitch path's states through frames' candidates (pitch MIDI, chance): pYIN's hidden Markov model, states
/// 0..nb voiced 20-cent bins between `lo` and `hi` Hz, nb..2nb the same bins unvoiced.
fn viterbi(per: &[(Vec<(f64, f64)>, f64)], lo: f64, hi: f64) -> Vec<usize> {
    let (m0, m1) = (hz_to_midi(lo), hz_to_midi(hi));
    let nb = (((m1 - m0) / BIN).ceil() as usize).max(1);
    let bin_of = |m: f64| (((m - m0) / BIN).round().max(0.0) as usize).min(nb - 1);
    let tw: i64 = (6.0 / BIN) as i64;
    let tri: Vec<f64> = { let v: Vec<f64> = (-tw..=tw).map(|d| (tw + 1 - d.abs()) as f64).collect(); let s: f64 = v.iter().sum(); v.into_iter().map(|x| (x / s).ln()).collect() };
    let (stay, switch) = (0.99f64.ln(), 0.01f64.ln());
    let trust = 0.5;
    let ns = 2 * nb;
    let mut score = vec![0.0f64; ns];
    let mut next = vec![0.0f64; ns];
    let frames = per.len();
    let mut back: Vec<u16> = vec![0; frames * ns];
    let mut obs = vec![0.0f64; ns];
    for (fi, (cands, _)) in per.iter().enumerate() {
        let mut vb = vec![0.0; nb];
        let mut total = 0.0;
        for &(m, c) in cands { if m >= m0 - BIN && m <= m1 + BIN { vb[bin_of(m)] += c; total += c; } }
        let un = ((1.0 - trust * total) / nb as f64).max(1e-9);
        for b in 0..nb { obs[b] = (trust * vb[b]).max(1e-9).ln(); obs[nb + b] = un.ln(); }
        if fi == 0 { for s in 0..ns { score[s] = obs[s]; } continue; }
        for to in 0..ns {
            let (tv, tb) = (to < nb, (to % nb) as i64);
            let mut best = f64::NEG_INFINITY;
            let mut arg = 0usize;
            let lo_b = (tb - tw).max(0);
            let hi_b = (tb + tw).min(nb as i64 - 1);
            for fb in lo_b..=hi_b {
                let w = tri[(fb - tb + tw) as usize];
                for fv in [true, false] {
                    let from = if fv { fb as usize } else { nb + fb as usize };
                    let cost = w + if fv == tv { stay } else { switch };
                    let v = score[from] + cost;
                    if v > best { best = v; arg = from; }
                }
            }
            next[to] = best + obs[to];
            back[fi * ns + to] = arg as u16;
        }
        let top = next.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        for s in 0..ns { score[s] = next[s] - top; }
    }
    let mut path = vec![0usize; frames];
    if frames > 0 {
        let mut st = (0..ns).max_by(|&a, &b| score[a].total_cmp(&score[b])).unwrap();
        for fi in (0..frames).rev() { path[fi] = st; if fi > 0 { st = back[fi * ns + st] as usize; } }
    }
    path
}

// ---------- notes from the path ----------

/// A note heard: start and end (seconds), its pitch, the fractional pitch it was heard at (tuning taken off), its level
/// (dB), how sure (0..1), and the pitch's distance from `pitch` along it (seconds, semitones), for its pitch bend.
#[derive(Clone, Debug)]
pub struct Heard { pub a: f64, pub b: f64, pub pitch: i64, pub raw: f64, pub db: f64, pub sure: f64, pub bend: Vec<(f64, f64)> }

/// How a melody is read.
#[derive(Clone, Copy, Debug)]
pub struct MelodyOpts {
    /// 0..1: higher keeps quieter notes and splits on softer attacks.
    pub sensitivity: f64,
    /// The shortest note, seconds; a shorter piece joins its neighbor (a scoop joins the note it reaches).
    pub shortest: f64,
    pub lo_hz: f64,
    pub hi_hz: f64,
}
impl Default for MelodyOpts {
    fn default() -> Self { MelodyOpts { sensitivity: 0.5, shortest: 0.07, lo_hz: 40.0, hi_hz: 1600.0 } }
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() { return f64::NAN; }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// The take's tuning: how far its voiced frames sit from the semitones on average (semitones, -0.5..0.5).
pub fn tuning(frames: &[Frame]) -> f64 {
    let (mut sx, mut sy) = (0.0, 0.0);
    for f in frames.iter().filter(|f| f.f0.is_finite()) {
        let a = 2.0 * PI * (f.f0 - f.f0.round());
        sx += f.p.max(0.05) * a.cos();
        sy += f.p.max(0.05) * a.sin();
    }
    if sx == 0.0 && sy == 0.0 { 0.0 } else { sy.atan2(sx) / (2.0 * PI) }
}

/// The notes of one voice in `mono`, and the take's tuning.
pub fn melody(mono: &[f32], rate: f64, o: MelodyOpts) -> (Vec<Heard>, f64) {
    let fr = pitch_path(mono, rate, o.lo_hz, o.hi_hz);
    let tune = tuning(&fr);
    (notes_of(&fr, tune, o), tune)
}

/// Notes from a pitch path (melody's second half; tests feed it made-up paths).
pub fn notes_of(fr: &[Frame], tune: f64, o: MelodyOpts) -> Vec<Heard> {
    if fr.is_empty() { return vec![]; }
    let sens = o.sensitivity.clamp(0.0, 1.0);
    let loud = fr.iter().filter(|f| f.f0.is_finite()).map(|f| f.db).fold(-200.0, f64::max);
    let floor = loud - (30.0 + 30.0 * sens);
    let attack = 9.0 - 6.0 * sens;
    let n = fr.len();
    let shortest = ((o.shortest / HOP_S).round() as usize).max(2);
    // Voiced and loud enough; the pitch with the tuning off, through a 5-frame median.
    // Below -120 dB (a level no take is recorded at) is silence, however alone it is.
    let on: Vec<bool> = fr.iter().map(|f| f.f0.is_finite() && f.db > floor && f.db > -120.0).collect();
    let mut q = vec![f64::NAN; n];
    for i in 0..n {
        if !on[i] { continue; }
        let mut win: Vec<f64> = (i.saturating_sub(2)..(i + 3).min(n)).filter(|&j| on[j]).map(|j| fr[j].f0 - tune).collect();
        q[i] = median(&mut win);
    }
    // Runs of voiced frames; a gap of 30 ms or less between the same pitch is bridged.
    let mut runs: Vec<(usize, usize)> = vec![];
    let mut i = 0;
    while i < n {
        if !on[i] { i += 1; continue; }
        let s = i;
        while i < n && on[i] { i += 1; }
        match runs.last_mut() {
            Some(r) if s - r.1 <= 3 && (q[r.1 - 1] - q[s]).abs() < 0.7 => r.1 = i,
            _ => runs.push((s, i)),
        }
    }
    let mut out = vec![];
    for (rs, re) in runs {
        // Where the pitch settles on another semitone for 3 frames, a new piece starts.
        let mut cuts = vec![rs];
        let mut seg: Vec<f64> = vec![];
        let mut k = rs;
        while k < re {
            if !q[k].is_finite() { k += 1; continue; }
            let c = if seg.is_empty() { q[k].round() } else { median(&mut seg.clone()).round() };
            let off = (rs.max(k)..(k + 3).min(re)).all(|j| !q[j].is_finite() || (q[j] - c).abs() > 0.7);
            if !seg.is_empty() && off && k + 3 <= re {
                // The new note starts where the pitch began to leave the old one (a slide belongs to the note it
                // reaches): back while it was already on its way, a fifth of a semitone or more.
                let dir = (q[k] - c).signum();
                let from = *cuts.last().unwrap() + 1;
                let mut j = k;
                while j > from && q[j - 1].is_finite() && (q[j - 1] - c) * dir > 0.2 { j -= 1; }
                cuts.push(j);
                seg.clear();
            }
            seg.push(q[k]);
            k += 1;
        }
        // A new attack on the same pitch (the level jumps after a dip) starts a note too.
        let mut more = vec![];
        for k in rs + shortest..re.saturating_sub(shortest / 2) {
            // The dip must fall from a level the note held before it (not the note's own attack rising).
            let back = k.saturating_sub(8).max(rs);
            if back < rs + 3 { continue; }
            let held = (rs..back).map(|j| fr[j].db).fold(f64::NEG_INFINITY, f64::max);
            let dip = (back..k).map(|j| fr[j].db).fold(f64::INFINITY, f64::min);
            // Not the dip where the pitch moved on (a legato change already starts a note there).
            let near_cut = cuts.iter().any(|&c| c + shortest >= back && c <= k);
            if !near_cut && held - dip >= attack && fr[k].db - dip >= attack && fr[k].db >= fr[k.saturating_sub(1)].db && more.iter().all(|&c: &usize| k.abs_diff(c) >= shortest) {
                more.push(k);
            }
        }
        let attacks = more.clone();
        cuts.extend(more);
        cuts.sort_unstable();
        cuts.dedup();
        cuts.push(re);
        let mut pieces: Vec<(usize, usize)> = cuts.windows(2).map(|w| (w[0], w[1])).filter(|p| p.1 > p.0).collect();
        // Pieces shorter than the shortest note join the next (a scoop into a note), the last one the previous.
        let mut j = 0;
        while pieces.len() > 1 && j < pieces.len() {
            if pieces[j].1 - pieces[j].0 < shortest {
                if j + 1 < pieces.len() { pieces[j + 1].0 = pieces[j].0; pieces.remove(j); } else { pieces[j - 1].1 = pieces[j].1; pieces.remove(j); }
                j = 0;
                continue;
            }
            j += 1;
        }
        // Its pitch from its settled middle: the first 30 % (a scoop) left out when it's long enough.
        let settled = |a: usize, b: usize| {
            let skip = if b - a >= 3 * shortest { (b - a) * 3 / 10 } else { 0 };
            let mut ps: Vec<f64> = (a + skip..b).filter_map(|k| q[k].is_finite().then_some(q[k])).collect();
            median(&mut ps)
        };
        // Pieces the pitch split that settle on the same semitone are one note (a slide that overshot and came
        // back); a new attack still parts them.
        let mut j = 1;
        while j < pieces.len() {
            let (x, y) = (settled(pieces[j - 1].0, pieces[j - 1].1), settled(pieces[j].0, pieces[j].1));
            if x.round() == y.round() && !attacks.contains(&pieces[j].0) { pieces[j - 1].1 = pieces[j].1; pieces.remove(j); } else { j += 1; }
        }
        // A wide vibrato or trill (short pieces swinging back and forth) is one note: the note before it when that
        // sits inside the swing, else a note of its own at the swing's middle.
        let fast = (0.16 / HOP_S).round() as usize;
        let mut wide: Vec<usize> = vec![];
        let mut j = 0;
        while j < pieces.len() {
            let short = |i: usize| pieces[i].1 - pieces[i].0 < fast && (i == j || (pieces[i - 1].1 == pieces[i].0 && !attacks.contains(&pieces[i].0)));
            let mut k = j;
            while k < pieces.len() && short(k) {
                let ok = k < j + 2 || {
                    let (x, y, z) = (settled(pieces[k - 2].0, pieces[k - 2].1), settled(pieces[k - 1].0, pieces[k - 1].1), settled(pieces[k].0, pieces[k].1));
                    (x - z).abs() <= 0.75 && (y - z).abs() <= 2.5 && (y - x) * (y - z) > 0.0
                };
                if !ok { break; }
                k += 1;
            }
            if k - j >= 3 {
                let s: Vec<f64> = (j..k).map(|i| settled(pieces[i].0, pieces[i].1)).collect();
                let (lo, hi) = (s.iter().cloned().fold(f64::INFINITY, f64::min), s.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
                let joins = j > 0 && pieces[j - 1].1 == pieces[j].0 && !attacks.contains(&pieces[j].0) && {
                    let p = settled(pieces[j - 1].0, pieces[j - 1].1);
                    p >= lo - 0.3 && p <= hi + 0.3
                };
                let end = pieces[k - 1].1;
                if joins { pieces[j - 1].1 = end; pieces.drain(j..k); } else { pieces[j].1 = end; pieces.drain(j + 1..k); wide.push(pieces[j].0); j += 1; }
                continue;
            }
            j = k.max(j + 1);
        }
        for (a, b) in pieces {
            if b - a < shortest { continue; }
            let raw = if wide.contains(&a) {
                let ps: Vec<f64> = (a..b).filter_map(|k| q[k].is_finite().then_some(q[k])).collect();
                ps.iter().sum::<f64>() / ps.len().max(1) as f64
            } else { settled(a, b) };
            if !raw.is_finite() { continue; }
            let pitch = raw.round() as i64;
            let mut lv: Vec<f64> = (a..b).map(|k| fr[k].db).collect();
            lv.sort_by(|x, y| x.total_cmp(y));
            let db = lv[(lv.len() * 9 / 10).min(lv.len() - 1)];
            let sure = (a..b).map(|k| fr[k].p).sum::<f64>() / (b - a) as f64;
            let bend = (a..b).filter(|&k| fr[k].f0.is_finite()).map(|k| (fr[k].t, fr[k].f0 - tune - pitch as f64)).collect();
            out.push(Heard { a: fr[a].t - HOP_S / 2.0, b: fr[b - 1].t + HOP_S / 2.0, pitch, raw, db, sure, bend });
        }
    }
    out
}

/// A note's velocity from its level against the loudest note's: 127 at the top, about half 24 dB under it.
pub fn velocity(db: f64, top: f64) -> i64 {
    let v = 127.0 * 10f64.powf((db - top) / 40.0);
    if v.is_finite() { v.round().clamp(16.0, 127.0) as i64 } else if db.is_finite() && db >= top { 127 } else { 16 }
}

/// Bend points for a pitch bend lane of ±2 semitones (0.5 the middle): from where the note starts (a scoop starts
/// below), thinned to where it moves 4 cents or more, at most one every 20 ms, back to the middle at its end.
pub fn bend_points(h: &Heard) -> Vec<(f64, f64)> {
    let d0 = h.bend.first().map_or(0.0, |b| b.1.clamp(-2.0, 2.0));
    let mut out: Vec<(f64, f64)> = vec![(h.a, 0.5 + d0 / 4.0)];
    let mut last = (h.a, d0);
    for &(t, d) in h.bend.iter().skip(1) {
        let d = d.clamp(-2.0, 2.0);
        if t - last.0 >= 0.02 && (d - last.1).abs() >= 0.04 { out.push((t, 0.5 + d / 4.0)); last = (t, d); }
    }
    if out.len() > 1 || d0 != 0.0 { out.push((h.b, 0.5)); }
    out
}

/// The key a melody's notes say (Krumhansl-Kessler profiles over their lengths): root, "major" or "minor", and how
/// sure (the correlation, 0..1). None for fewer than 6 notes.
pub fn key_of(notes: &[(i64, f64)]) -> Option<(i64, &'static str, f64)> {
    if notes.len() < 6 { return None; }
    const MAJ: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MIN: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    let mut h = [0.0; 12];
    for &(p, d) in notes { h[p.rem_euclid(12) as usize] += d.max(0.0); }
    let corr = |x: &[f64; 12], y: &[f64; 12], r: usize| {
        let (mx, my) = (x.iter().sum::<f64>() / 12.0, y.iter().sum::<f64>() / 12.0);
        let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
        for i in 0..12 { let (u, v) = (x[(i + r) % 12] - mx, y[i] - my); a += u * v; b += u * u; c += v * v; }
        if b > 0.0 && c > 0.0 { a / (b * c).sqrt() } else { 0.0 }
    };
    let mut best = (0i64, "major", f64::NEG_INFINITY);
    for r in 0..12 {
        for (mode, prof) in [("major", &MAJ), ("minor", &MIN)] {
            let c = corr(&h, prof, r);
            if c > best.2 { best = (r as i64, mode, c); }
        }
    }
    Some((best.0, best.1, best.2.max(0.0)))
}

// ---------- beatbox ----------

/// The drum a mouth's hit stands for, from the hit's sound (edit::kit::hit_sound's reading): a low thump is a Kick,
/// a short hiss mostly over 6 kHz a Hat (Open Hat past 150 ms), the rest a Snare.
pub fn beatbox_label(low_all: f64, high: f64, centroid: f64, noise: f64, decay_ms: f64) -> crate::edit::kit::Label {
    use crate::edit::kit::Label;
    if low_all >= 0.3 || centroid < 600.0 { return Label::Kick; }
    // A hiss: most of it over 6 kHz (a "k" or "pf" crack sits lower, 1-5 kHz).
    if (high >= 0.5 || centroid >= 8000.0) && noise >= 0.04 { return if decay_ms >= 150.0 { Label::OpenHat } else { Label::Hat }; }
    Label::Snare
}

// ---------- chords ----------

/// One chroma frame: its time (seconds), the tonal part's 12 pitch classes (C first) 110 Hz to 2 kHz, the bass's
/// 40-220 Hz, and the frame's level.
#[derive(Clone, Debug)]
pub struct Chroma { pub t: f64, pub c: [f64; 12], pub bass: [f64; 12], pub e: f64 }

/// Chroma frames every 64 ms (4096 points at 16 kHz, so bass notes a semitone apart stay apart).
pub fn chroma(mono: &[f32], rate: f64) -> Vec<Chroma> {
    let (x, sr) = down(mono, rate);
    const N: usize = 4096;
    let hop = (0.064 * sr) as usize;
    if x.len() < N { return vec![]; }
    let fft = Fft::new(N);
    let hann: Vec<f64> = (0..N).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / (N - 1) as f64).cos()).collect();
    let pc_of = |k: usize| -> (i64, f64) { let f = k as f64 * sr / N as f64; (hz_to_midi(f).round() as i64, f) };
    let mut out = vec![];
    let mut at = 0;
    let mut re = vec![0.0; N];
    let mut im = vec![0.0; N];
    let mut mag = vec![0.0; N / 2];
    while at + N <= x.len() {
        let mut e = 0.0;
        for i in 0..N { let v = x[at + i] as f64; re[i] = v * hann[i]; im[i] = 0.0; e += v * v; }
        fft.run(&mut re, &mut im, false);
        for k in 0..N / 2 { mag[k] = (re[k] * re[k] + im[k] * im[k]).sqrt(); }
        let (mut c, mut b) = ([0.0; 12], [0.0; 12]);
        let mut win: Vec<f64> = Vec::with_capacity(17);
        for k in 2..N / 2 - 8 {
            let (p, f) = pc_of(k);
            if !(40.0..=2000.0).contains(&f) { continue; }
            win.clear();
            for j in k.saturating_sub(8)..=k + 8 { win.push(mag[j]); }
            win.sort_by(|a, b| a.total_cmp(b));
            let tone = (mag[k] - win[8]).max(0.0);
            // Only a bin's peak counts (a partial, not its skirt).
            if mag[k] < mag[k - 1] || mag[k] < mag[k + 1] { continue; }
            let pc = p.rem_euclid(12) as usize;
            if f >= 110.0 { c[pc] += tone; }
            if f <= 220.0 { b[pc] += tone; }
        }
        out.push(Chroma { t: (at + N / 2) as f64 / sr, c, bass: b, e: e / N as f64 });
        at += hop;
    }
    out
}

/// A chord: root pitch class and minor, or none.
pub type Chord = Option<(i64, bool)>;

/// "Am", "F", "–".
pub fn chord_name(c: Chord) -> String {
    const N: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
    match c { Some((r, m)) => format!("{}{}", N[r.rem_euclid(12) as usize], if m { "m" } else { "" }), None => "–".into() }
}

/// Each span's chord (spans of frames, e.g. a beat each), smoothed: a change costs, so a chord holds through a passing
/// note. A span with little tone is no chord.
pub fn chords(spans: &[Vec<&Chroma>]) -> Vec<Chord> {
    let states: Vec<Chord> = std::iter::once(None).chain((0..24).map(|i| Some((i as i64 % 12, i >= 12)))).collect();
    let loudest = spans.iter().flat_map(|s| s.iter().map(|c| c.e)).fold(0.0, f64::max);
    let mut emit: Vec<Vec<f64>> = vec![];
    for s in spans {
        let (mut c, mut b, mut e) = ([0.0; 12], [0.0; 12], 0.0);
        for f in s { for i in 0..12 { c[i] += f.c[i]; b[i] += f.bass[i]; } e += f.e; }
        let e = if s.is_empty() { 0.0 } else { e / s.len() as f64 };
        let tot: f64 = c.iter().sum();
        let peak = c.iter().cloned().fold(0.0, f64::max);
        let tonal = tot > 0.0 && peak / (tot / 12.0) > 1.8 && e > loudest * 1e-4;
        let norm = c.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
        let btop = (0..12).max_by(|&i, &j| b[i].total_cmp(&b[j])).unwrap();
        let lone = c.iter().filter(|x| **x >= 0.3 * peak).count() < 2;
        let bsum: f64 = b.iter().sum();
        let row: Vec<f64> = states.iter().map(|st| match st {
            None => if tonal { 0.35 } else { 0.9 },
            Some((r, m)) => {
                let r = *r as usize;
                let tones = [r, (r + if *m { 3 } else { 4 }) % 12, (r + 7) % 12];
                let mut dot = 0.0;
                for (k, &t) in tones.iter().enumerate() { dot += c[t] * if k == 0 { 1.2 } else { 1.0 }; }
                let mut s = dot / norm / (1.2f64.powi(2) + 2.0).sqrt();
                if bsum > 0.0 && btop == r { s += 0.12 * b[r] / bsum; }
                // A lone note (or its octaves) is no chord.
                if lone { s *= 0.3; }
                if !tonal { s *= 0.5; }
                s
            }
        }).collect();
        emit.push(row);
    }
    // Viterbi: staying costs nothing, a change 0.15.
    let ns = states.len();
    let mut score = vec![0.0; ns];
    let mut back = vec![vec![0usize; ns]; emit.len()];
    for (i, row) in emit.iter().enumerate() {
        if i == 0 { score = row.clone(); continue; }
        let best = (0..ns).max_by(|&a, &b| score[a].total_cmp(&score[b])).unwrap();
        let mut next = vec![0.0; ns];
        for s in 0..ns {
            let (stay, sw) = (score[s], score[best] - 0.15);
            if stay >= sw { next[s] = stay + row[s]; back[i][s] = s; } else { next[s] = sw + row[s]; back[i][s] = best; }
        }
        score = next;
    }
    let mut out = vec![None; emit.len()];
    if !emit.is_empty() {
        let mut s = (0..ns).max_by(|&a, &b| score[a].total_cmp(&score[b])).unwrap();
        for i in (0..emit.len()).rev() { out[i] = states[s]; s = back[i][s]; }
    }
    out
}

/// A chord's notes: the root in the bass (E1 to D♯2, MIDI 40-51) and a close triad from G2 up (55-66).
pub fn voicing(c: (i64, bool)) -> Vec<i64> {
    let r = c.0.rem_euclid(12);
    let bass = 40 + (r - 4).rem_euclid(12);
    let lo = 55 + (r - 7).rem_euclid(12);
    let third = lo + if c.1 { 3 } else { 4 };
    let tones = [lo, third, lo + 7];
    // Keep the triad inside 55-67: the top tones over it come down an octave and go under.
    let mut v: Vec<i64> = tones.iter().map(|&t| if t > 67 { t - 12 } else { t }).collect();
    v.sort_unstable();
    std::iter::once(bass).chain(v).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48000.0;

    /// A sung-like tone: harmonics falling off, a little vibrato, breath, an attack and release.
    pub fn voice(notes: &[(f64, f64, f64)], vib: f64, slide: f64, noise: f64) -> Vec<f32> {
        let end = notes.iter().map(|n| n.1).fold(0.0, f64::max) + 0.3;
        let mut out = vec![0f32; (end * SR) as usize];
        let mut seed = 12345u64;
        let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed as f64 / u64::MAX as f64) * 2.0 - 1.0 };
        for (ni, &(a, b, m)) in notes.iter().enumerate() {
            let prev = if ni > 0 && (notes[ni - 1].1 - a).abs() < 0.01 { Some(notes[ni - 1].2) } else { None };
            let mut ph = 0.0;
            let (s, e) = ((a * SR) as usize, (b * SR) as usize);
            for i in s..e.min(out.len()) {
                let t = (i - s) as f64 / SR;
                let mut pm = m + vib * (2.0 * PI * 5.5 * t).sin();
                if let Some(p) = prev { if t < slide { pm = p + (m - p) * (t / slide); } }
                let f = midi_to_hz(pm);
                ph += 2.0 * PI * f / SR;
                let env = (t / 0.02).min(1.0) * ((b - a - t) / 0.03).clamp(0.0, 1.0);
                let mut v = 0.0;
                for h in 1..=8 { v += (ph * h as f64).sin() * 0.6f64.powi(h - 1); }
                out[i] += (0.25 * env * v + noise * rnd()) as f32;
            }
        }
        out
    }

    fn played(h: &[Heard]) -> Vec<i64> { h.iter().map(|n| n.pitch).collect() }
    fn show(h: &[Heard]) -> String { h.iter().map(|n| format!("{}@{:.2}-{:.2}", n.pitch, n.a, n.b)).collect::<Vec<_>>().join(" ") }

    #[test]
    fn a_clean_tune_is_heard_note_for_note() {
        let tune = [(0.2, 0.6, 60.0), (0.7, 1.1, 62.0), (1.2, 1.6, 64.0), (1.7, 2.3, 67.0), (2.4, 2.8, 55.0), (2.9, 3.6, 72.0)];
        let a = voice(&tune, 0.0, 0.0, 0.0);
        let (h, t) = melody(&a, SR, MelodyOpts::default());
        assert_eq!(played(&h), vec![60, 62, 64, 67, 55, 72], "{}", show(&h));
        assert!(t.abs() < 0.05, "tuning {t}");
        for (n, w) in h.iter().zip(&tune) {
            assert!((n.a - w.0).abs() < 0.04 && (n.b - w.1).abs() < 0.06, "{n:?} vs {w:?}");
        }
    }

    #[test]
    fn vibrato_and_a_flat_singer_still_land_on_the_notes() {
        let tune: Vec<(f64, f64, f64)> = [57.0, 59.0, 60.0, 62.0, 64.0].iter().enumerate().map(|(i, &m)| (0.2 + i as f64 * 0.5, 0.6 + i as f64 * 0.5, m - 0.3)).collect();
        let a = voice(&tune, 0.35, 0.0, 0.01);
        let (h, t) = melody(&a, SR, MelodyOpts::default());
        assert_eq!(played(&h), vec![57, 59, 60, 62, 64], "{}", show(&h));
        assert!((t + 0.3).abs() < 0.08, "tuning {t}");
    }

    #[test]
    fn a_slide_joins_the_note_it_reaches() {
        // Legato: each note slides from the one before over 60 ms.
        let tune = [(0.2, 0.7, 60.0), (0.7, 1.2, 65.0), (1.2, 1.8, 62.0)];
        let a = voice(&tune, 0.0, 0.06, 0.0);
        let (h, _) = melody(&a, SR, MelodyOpts::default());
        assert_eq!(played(&h), vec![60, 65, 62], "{}", show(&h));
        // The slide is kept in the bend: the second note starts below its pitch.
        assert!(h[1].bend.first().is_some_and(|b| b.1 < -1.0), "{:?}", &h[1].bend[..4.min(h[1].bend.len())]);
    }

    #[test]
    fn the_same_note_sung_twice_is_two_notes() {
        let tune = [(0.2, 0.6, 62.0), (0.66, 1.0, 62.0), (1.06, 1.5, 62.0)];
        let a = voice(&tune, 0.0, 0.0, 0.0);
        let (h, _) = melody(&a, SR, MelodyOpts::default());
        assert_eq!(played(&h), vec![62, 62, 62], "{}", show(&h));
    }

    #[test]
    fn a_bass_line_is_heard_low() {
        let tune = [(0.2, 0.7, 33.0), (0.8, 1.3, 36.0), (1.4, 1.9, 40.0), (2.0, 2.6, 28.0)];
        let a = voice(&tune, 0.0, 0.0, 0.0);
        let (h, _) = melody(&a, SR, MelodyOpts::default());
        assert_eq!(played(&h), vec![33, 36, 40, 28], "{}", show(&h));
    }

    #[test]
    fn silence_and_noise_are_no_notes() {
        let mut seed = 7u64;
        let a: Vec<f32> = (0..(SR as usize * 2)).map(|_| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; ((seed as f64 / u64::MAX as f64) - 0.5) as f32 * 0.2 }).collect();
        let (h, _) = melody(&a, SR, MelodyOpts::default());
        assert!(h.len() <= 1, "{}", show(&h));
        let (h, _) = melody(&vec![0f32; SR as usize], SR, MelodyOpts::default());
        assert!(h.is_empty());
    }

    #[test]
    fn the_key_of_a_tune() {
        // A minor's notes, the tonic held longest.
        let n: Vec<(i64, f64)> = [(57, 2.0), (59, 0.5), (60, 1.0), (62, 0.5), (64, 1.0), (65, 0.5), (67, 0.5), (69, 1.5), (64, 1.0)].to_vec();
        let k = key_of(&n).unwrap();
        assert_eq!((k.0, k.1), (9, "minor"), "{k:?}");
    }

    #[test]
    fn chords_of_held_triads() {
        // C, Am, F, G as sine partials, a second each.
        let prog = [(48, [60, 64, 67]), (45, [57, 60, 64]), (41, [57, 60, 65]), (43, [59, 62, 67])];
        let mut a = vec![0f32; (SR * 4.0) as usize];
        for (k, (b, tri)) in prog.iter().enumerate() {
            for i in 0..SR as usize {
                let t = i as f64 / SR;
                let mut v = 0.5 * (2.0 * PI * midi_to_hz(*b as f64) * t).sin();
                for &m in tri { for h in 1..4 { v += 0.3 / h as f64 * (2.0 * PI * midi_to_hz(m as f64) * h as f64 * t).sin(); } }
                a[k * SR as usize + i] = (0.15 * v) as f32;
            }
        }
        let fr = chroma(&a, SR);
        let spans: Vec<Vec<&Chroma>> = (0..8).map(|b| fr.iter().filter(|c| c.t >= b as f64 * 0.5 && c.t < (b + 1) as f64 * 0.5).collect()).collect();
        let got: Vec<String> = chords(&spans).into_iter().map(chord_name).collect();
        assert_eq!(got, ["C", "C", "Am", "Am", "F", "F", "G", "G"]);
        assert_eq!(voicing((9, true)), vec![45, 57, 60, 64]);
        assert_eq!(voicing((0, false)), vec![48, 60, 64, 67]);
    }

    #[test]
    fn bends_are_thinned_and_centered() {
        let h = Heard { a: 0.0, b: 0.5, pitch: 60, raw: 60.0, db: 0.0, sure: 1.0, bend: (0..50).map(|i| (i as f64 * 0.01, if i < 10 { -1.0 + i as f64 * 0.1 } else { 0.0 })).collect() };
        let p = bend_points(&h);
        assert_eq!(p.first(), Some(&(0.0, 0.25)));
        assert_eq!(p.last(), Some(&(0.5, 0.5)));
        assert!(p.iter().any(|x| x.1 < 0.3));
        assert!(p.len() < 12, "{p:?}");
    }
}
