#![allow(clippy::needless_range_loop)]
//! `phase` (Leo 2026-12-03, "do recs" on the Stratawright comparison, rec 1): tracks that pick up the same source
//! (mics on a kit, a DI and its amp, a double) read against each other. Each pair: how alike they are at 0 (Pearson
//! correlation), the time offset within ±`--within` ms that lines them up best (cross-correlation over the loudest
//! stretches both play in, by FFT), whether one is upside down (polarity), how much the pair loses summed as it is
//! against lined up, and `--align`, which slides the late one's audio earlier inside its clips. Pairs under 0.3 at their best are different sources and
//! only show in the matrix.
use crate::args::Args;
use crate::hits::wav_samples;
use crate::json::*;
use crate::ops_core::{Op, Out};
use crate::project::Open;
use crate::readbounce::{self, Req};
use crate::spectrum::mono_of;
use crate::util::*;
use crate::view::find_track;
use anyhow::{anyhow, bail, Result};

pub const OPS_PHASE: &[Op] = &[
    Op { name: "phase", usage: "phase <project> [<track>…] [--from <bar>] [--to <bar>] [--within <ms>] [--align] [--dry]", write: true,
        help: "tracks that pick up the same source (kit mics, DI and amp, a double) against each other: each pair's correlation as it is, the offset within ±10 ms (--within) that lines them up and how alike they are then, polarity, the level the pair loses summed, and --align slides the late track's audio inside its clips to line it up (clips stay where they are); a matrix of every pair; the tracks given, else every unmuted audio track",
        run: phase_op },
];

/// Pairs that are this alike at their best offset pick up the same source.
pub const RELATED: f64 = 0.3;
/// A block of the cross-correlation (frames); its FFT is twice this.
const BLOCK: usize = 16384;
/// Blocks read per pair: the loudest ones both play in.
const BLOCKS: usize = 8;

/// One pair read: correlation at 0, the best lag in frames (+: the second is late) and the correlation there.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair { pub r0: f64, pub lag: i64, pub r_best: f64 }

/// Pearson correlation at 0 over the length both have (audio has no DC worth taking out: a plain normalized dot).
pub fn corr0(a: &[f32], b: &[f32]) -> f64 {
    let n = a.len().min(b.len());
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for i in 0..n { let (x, y) = (a[i] as f64, b[i] as f64); ab += x * y; aa += x * x; bb += y * y; }
    if aa <= 1e-12 || bb <= 1e-12 { 0.0 } else { ab / (aa * bb).sqrt() }
}

fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j ^= bit;
        if i < j { re.swap(i, j); im.swap(i, j); }
    }
    let mut len = 2;
    while len <= n {
        let a = if inverse { 2.0 } else { -2.0 } * std::f64::consts::PI / len as f64;
        let (wr, wi) = (a.cos(), a.sin());
        for i in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (p, q) = (i + k, i + k + len / 2);
                let (vr, vi) = (re[q] * cr - im[q] * ci, re[q] * ci + im[q] * cr);
                re[q] = re[p] - vr; im[q] = im[p] - vi; re[p] += vr; im[p] += vi;
                let t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t;
            }
        }
        len <<= 1;
    }
    if inverse { for i in 0..n { re[i] /= n as f64; im[i] /= n as f64; } }
}

fn energy(x: &[f32]) -> f64 { x.iter().map(|v| (*v as f64) * (*v as f64)).sum() }

/// The pair read: `max_lag` frames each way, over the `BLOCKS` loudest blocks both play in (by the quieter of the two).
pub fn read_pair(a: &[f32], b: &[f32], max_lag: usize) -> Pair {
    let n = a.len().min(b.len());
    let r0 = corr0(a, b);
    let block = BLOCK.min(n.next_power_of_two()).max(64);
    let mut starts: Vec<(f64, usize)> = (0..n.div_ceil(block)).map(|k| k * block).map(|s| { let e = (s + block).min(n); (energy(&a[s..e]).min(energy(&b[s..e])), s) }).filter(|x| x.0 > 1e-9).collect();
    starts.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
    starts.truncate(BLOCKS);
    let size = (2 * block).next_power_of_two();
    let lag = max_lag.min(block / 2);
    let mut sum = vec![0.0; 2 * lag + 1];
    let (mut ea, mut eb) = (0.0, 0.0);
    for (_, s) in &starts {
        let e = (s + block).min(n);
        let (mut ar, mut ai, mut br, mut bi) = (vec![0.0; size], vec![0.0; size], vec![0.0; size], vec![0.0; size]);
        for i in *s..e { ar[i - s] = a[i] as f64; br[i - s] = b[i] as f64; }
        ea += energy(&a[*s..e]); eb += energy(&b[*s..e]);
        fft(&mut ar, &mut ai, false); fft(&mut br, &mut bi, false);
        // conj(A)·B: its inverse at k is Σ a[i]·b[i+k].
        let (mut cr, mut ci) = (vec![0.0; size], vec![0.0; size]);
        for i in 0..size { cr[i] = ar[i] * br[i] + ai[i] * bi[i]; ci[i] = ar[i] * bi[i] - ai[i] * br[i]; }
        fft(&mut cr, &mut ci, true);
        for (j, k) in (-(lag as i64)..=lag as i64).enumerate() { sum[j] += cr[if k >= 0 { k as usize } else { size - (-k) as usize }]; }
    }
    if ea <= 1e-12 || eb <= 1e-12 { return Pair { r0, lag: 0, r_best: r0 }; }
    let norm = (ea * eb).sqrt();
    let (j, best) = sum.iter().enumerate().fold((lag, 0.0f64), |m, (j, v)| if v.abs() > m.1.abs() { (j, *v) } else { m });
    Pair { r0, lag: j as i64 - lag as i64, r_best: best / norm }
}

/// How much two parts of these levels lose summed at correlation `r` against `r_best` (dB, ≤ 0): the sum's energy is
/// Ea + Eb + 2·r·√(Ea·Eb).
pub fn sum_loss_db(ea: f64, eb: f64, r: f64, r_best: f64) -> f64 {
    let x = (ea * eb).sqrt();
    let (now, best) = (ea + eb + 2.0 * r * x, ea + eb + 2.0 * r_best.abs() * x);
    if now <= 1e-15 || best <= 1e-15 { return 0.0; }
    10.0 * (now / best).log10()
}

/// A clip's audio `d` frames earlier with the clip where it is: its offset into the file grows by `d` and its length
/// shrinks only as far as the file runs out. None when nothing of the file would be left.
pub fn slide_earlier(o: f64, n: f64, d: f64, total: f64) -> Option<(f64, f64)> {
    let o = o + d;
    if o >= total { return None; }
    Some((o, n.min(total - o)))
}

struct Stem { name: String, id: String, mono: Vec<f32>, rate: f64 }

fn phase_op(o: &mut Open, a: &Args) -> Result<Out> {
    if a.has("dry") { crate::render::DRY.store(true, std::sync::atomic::Ordering::Relaxed); }
    let align = a.has("align");
    o.read_only = !align;
    let within = match a.str("within") { None => 10.0, Some(v) => { let x: f64 = v.parse().map_err(|_| usage(format!("--within: a number of ms from 0.1 to 50, not \"{v}\"")))?; if !(0.1..=50.0).contains(&x) { return Err(usage(format!("--within: from 0.1 to 50 ms, not {v}"))); } x } };
    let sg = o.ed.song();
    let picked: Vec<String> = a.pos.iter().map(|r| find_track(&sg, r).map(|t| t.id.clone())).collect::<Result<_>>()?;
    for id in &picked { if sg.tracks.iter().any(|t| &t.id == id && t.midi) { bail!("phase: {} is a MIDI track; phase is read between audio tracks", sg.tracks.iter().find(|t| &t.id == id).map_or("", |t| &t.name)); } }
    let want: Vec<(String, String)> = sg.tracks.iter().filter(|t| if picked.is_empty() { !t.mute && !t.midi && !t.group && !t.vca } else { picked.contains(&t.id) }).map(|t| (t.id.clone(), t.name.clone())).collect();
    if picked.len() == 1 { return Err(usage("phase: two tracks or more (or none for every audio track)")); }
    let tmp = std::env::temp_dir().join(format!("togeda-phase-{}", &uuid().replace('-', "")[..6]));
    std::fs::create_dir_all(&tmp)?;
    let res = readbounce::bounce("phase", o, &Req { out: tmp.clone(), tail: 0.0, tail_given: true, stems: true, from: a.str("from").filter(|x| !x.is_empty()), to: a.str("to").filter(|x| !x.is_empty()), heard: true, ..Default::default() });
    let stems = res.and_then(|res| {
        let mut stems: Vec<Stem> = vec![];
        for x in crate::ops_measure::list(&res, &["files"]) {
            let (name, file) = (crate::ops_measure::sf(x, &["track"]), crate::ops_measure::sf(x, &["file"]));
            let Some((id, name)) = want.iter().find(|w| w.1 == name).cloned() else { continue };
            if file.is_empty() { continue; }
            let b = std::fs::read(&file).map_err(|e| anyhow!("{e}"))?;
            let (rate, ch) = wav_samples(&b).ok_or_else(|| anyhow!("{file}: not a WAV"))?;
            stems.push(Stem { name, id, mono: mono_of(&ch), rate });
        }
        Ok(stems)
    });
    let _ = std::fs::remove_dir_all(&tmp);
    if crate::render::dry() { return Ok(Out::Text(String::new())); }
    let stems: Vec<Stem> = stems?.into_iter().filter(|x| x.mono.iter().any(|v| v.abs() > 1e-4)).collect();
    if stems.len() < 2 { bail!("nothing to read: phase needs two tracks or more that play in these bars"); }
    let rate = stems[0].rate;
    let max_lag = (within / 1000.0 * rate).round().max(1.0) as usize;
    let ms = |frames: i64| r2(frames as f64 * 1000.0 / rate);
    // Each pair once, in track order.
    struct Row { a: usize, b: usize, p: Pair, loss_now: f64 }
    let mut rows: Vec<Row> = vec![];
    for i in 0..stems.len() {
        for j in i + 1..stems.len() {
            let p = read_pair(&stems[i].mono, &stems[j].mono, max_lag);
            let (ea, eb) = (energy(&stems[i].mono), energy(&stems[j].mono));
            rows.push(Row { a: i, b: j, loss_now: r1(sum_loss_db(ea, eb, p.r0, p.r_best)), p });
        }
    }
    // What to do for a pair that is the same source: slip the late one earlier (or the early one later when the late
    // one is the first: either way, the second track moves), flip the one upside down.
    let project = o.own.to_string_lossy().to_string();
    let clips_of = |id: &str| -> Vec<String> {
        let mut cs: Vec<&togeda_project::types::Clip> = sg.clips.iter().map(|c| &**c).filter(|c| c.span.t == id && c.lane.as_deref().unwrap_or("").is_empty() && c.blob.is_some() && c.notes.is_none()).collect();
        cs.sort_by(|x, y| x.span.s.partial_cmp(&y.span.s).unwrap_or(std::cmp::Ordering::Equal));
        cs.iter().map(|c| format!("#{}", c.id)).collect()
    };
    let related = |p: &Pair| p.r_best.abs() >= RELATED;
    let fix = |r: &Row| -> Option<String> {
        if !related(&r.p) || r.p.lag.unsigned_abs() < 2 { return None; }
        let late = if r.p.lag > 0 { r.b } else { r.a };
        if clips_of(&stems[late].id).is_empty() { return None; }
        Some(format!("togeda phase {} {} {} --align", shell_word(&project), shell_word(&stems[r.a].name), shell_word(&stems[r.b].name)))
    };
    // --align: each same-source pair's late track slides its audio earlier inside its clips (the clips keep their
    // place; each loses the offset at its end when the file has no more). A track moves once, and never after it
    // was the one another lined up to, so a kit's mics all line up to the first one.
    let mut slid: Vec<String> = vec![];
    let mut any = false;
    if align {
        let files = crate::audio_frames(o);
        let (mut moved, mut anchors): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
        for r in &rows {
            if !related(&r.p) || r.p.lag.unsigned_abs() < 2 { continue; }
            let (late, early) = if r.p.lag > 0 { (r.b, r.a) } else { (r.a, r.b) };
            if moved.contains(&late) || anchors.contains(&late) || moved.contains(&early) { continue; }
            let d = togeda_project::util::js_round(ms(r.p.lag.abs()) / 1000.0 * crate::view::RATE);
            let mut n_clips = 0;
            for id in clips_of(&stems[late].id) {
                let id = id.trim_start_matches('#').to_string();
                let Some(c) = sg.clips.iter().find(|c| c.id == id) else { continue };
                if c.lock { slid.push(format!("{}: {} is locked (Lock Clip), left as it is", stems[late].name, c.name)); continue; }
                let total = c.blob.as_ref().and_then(|h| files.get(h).copied()).unwrap_or(f64::INFINITY);
                let mut span = c.span.clone();
                let Some((so, sn)) = slide_earlier(span.o, span.n, d, total) else { slid.push(format!("{}: {} is shorter than the offset, left as it is", stems[late].name, c.name)); continue; };
                (span.o, span.n) = (so, sn);
                o.ed.set_span(&id, span, false);
                n_clips += 1;
            }
            if n_clips > 0 {
                moved.push(late); anchors.push(early); any = true;
                slid.push(format!("{}: audio {} ms earlier in {} clip{} (lined up to {})", stems[late].name, num(ms(r.p.lag.abs())), n_clips, if n_clips == 1 { "" } else { "s" }, stems[early].name));
            }
        }
        if any { o.ed.commit(); } else { o.read_only = true; }
    }
    let verdict = |r: &Row| -> String {
        let p = &r.p;
        if !related(p) { return "different sources".into(); }
        let mut w = vec![];
        if p.lag.unsigned_abs() < 2 { w.push("lined up".to_string()); } else { w.push(format!("{} is {} ms {} {}", stems[r.b].name, num(ms(p.lag.abs())), if p.lag > 0 { "behind" } else { "ahead of" }, stems[r.a].name)); }
        if p.r_best < 0.0 { w.push(format!("polarity flipped (one of them upside down: {} or {})", stems[r.a].name, stems[r.b].name)); }
        if r.loss_now <= -1.0 { w.push(format!("summed they lose {} dB against lined up", num(-r.loss_now))); }
        w.join("; ")
    };
    let names: Vec<String> = stems.iter().map(|x| x.name.clone()).collect();
    let matrix: Vec<Vec<f64>> = (0..stems.len()).map(|i| (0..stems.len()).map(|j| if i == j { 1.0 } else { let r = rows.iter().find(|r| (r.a, r.b) == (i.min(j), i.max(j))).unwrap(); r2(r.p.r0) }).collect()).collect();
    if crate::json_out() {
        return Ok(Out::Json(obj(vec![
            ("tracks", arr(names.iter().map(|x| s(x.clone())).collect())),
            ("withinMs", n(within)),
            ("matrix", arr(matrix.iter().map(|r| arr(r.iter().map(|x| n(*x)).collect())).collect())),
            ("pairs", arr(rows.iter().map(|r| obj(vec![
                ("a", s(stems[r.a].name.clone())), ("b", s(stems[r.b].name.clone())),
                ("correlation", n(r2(r.p.r0))), ("best", n(r2(r.p.r_best))), ("lagFrames", n(r.p.lag as f64)), ("lagMs", n(ms(r.p.lag))),
                ("sameSource", J::Bool(related(&r.p))), ("polarityFlipped", J::Bool(related(&r.p) && r.p.r_best < 0.0)), ("sumLossDb", n(r.loss_now)),
                ("verdict", s(verdict(r))), ("fix", fix(r).map_or(J::Null, J::Str)),
            ])).collect())),
            ("aligned", arr(slid.iter().map(|x| s(x.clone())).collect())),
        ])));
    }
    let mut out = vec![format!("{} tracks, each pair (lag: the second against the first, within ±{} ms):", stems.len(), num(within))];
    let mut same: Vec<&Row> = rows.iter().filter(|r| related(&r.p)).collect();
    same.sort_by(|x, y| x.loss_now.partial_cmp(&y.loss_now).unwrap_or(std::cmp::Ordering::Equal));
    if same.is_empty() { out.push("  no two pick up the same source (every pair under 0.3 at its best)".into()); }
    for r in &same {
        out.push(format!("  {} / {}: {} now, {} at {} ms ({} frames): {}", stems[r.a].name, stems[r.b].name, num(r2(r.p.r0)), num(r2(r.p.r_best)), num(ms(r.p.lag)), r.p.lag, verdict(r)));
        if !align { if let Some(f) = fix(r) { out.push(format!("       {f}")); } }
        if r.p.r_best < 0.0 { out.push("       (Togeda has no polarity switch on tracks yet: tell the person)".into()); }
    }
    if align { out.push(if slid.is_empty() { "nothing to line up".to_string() } else { format!("lined up:\n{}", slid.iter().map(|x| format!("  {x}")).collect::<Vec<_>>().join("\n")) }); }
    let w = names.iter().map(|x| x.chars().count()).max().unwrap_or(0).min(14);
    out.push("correlation at 0:".into());
    out.push(format!("  {:w$}  {}", "", names.iter().map(|x| format!("{:>6}", x.chars().take(6).collect::<String>())).collect::<Vec<_>>().join("")));
    for (i, row) in matrix.iter().enumerate() {
        out.push(format!("  {:w$}  {}", names[i].chars().take(w).collect::<String>(), row.iter().map(|x| format!("{:>6.2}", x)).collect::<Vec<_>>().join("")));
    }
    Ok(Out::Text(out.join("\n")))
}

/// A path as one shell word.
fn shell_word(p: &str) -> String { if p.chars().all(|c| c.is_ascii_alphanumeric() || "/._-~".contains(c)) { p.into() } else { format!("'{}'", p.replace('\'', "'\\''")) } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn align_slides_a_whole_file_clip_and_shortens_it_only_by_the_offset() {
        assert_eq!(slide_earlier(0.0, 192000.0, 72.0, 192000.0), Some((72.0, 191928.0)));
        // a clip with file to spare after its end keeps its length
        assert_eq!(slide_earlier(100.0, 1000.0, 72.0, 192000.0), Some((172.0, 1000.0)));
        assert_eq!(slide_earlier(0.0, 50.0, 72.0, 60.0), None);
    }
    fn noise(n: usize, seed: u64) -> Vec<f32> {
        let mut x = seed;
        (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; ((x % 20000) as f32 / 10000.0 - 1.0) * 0.5 }).collect()
    }
    fn delayed(a: &[f32], d: usize, g: f32) -> Vec<f32> { (0..a.len()).map(|i| if i >= d { a[i - d] * g } else { 0.0 }).collect() }

    #[test]
    fn a_late_copy_is_found_at_its_delay() {
        let a = noise(96000, 7);
        let b = delayed(&a, 96, 0.7);
        let p = read_pair(&a, &b, 480);
        assert_eq!(p.lag, 96, "{p:?}");
        assert!(p.r_best > 0.95, "{p:?}");
        assert!(p.r0.abs() < 0.1, "a 2 ms offset in noise is unalike at 0: {p:?}");
    }
    #[test]
    fn an_early_copy_has_a_negative_lag() {
        let b = noise(96000, 3);
        let a = delayed(&b, 40, 1.0);
        assert_eq!(read_pair(&a, &b, 480).lag, -40);
    }
    #[test]
    fn an_upside_down_copy_is_flipped_polarity_at_0() {
        let a = noise(48000, 11);
        let b: Vec<f32> = a.iter().map(|x| -x * 0.5).collect();
        let p = read_pair(&a, &b, 480);
        assert_eq!(p.lag, 0);
        assert!(p.r_best < -0.95 && p.r0 < -0.95, "{p:?}");
        assert!(sum_loss_db(1.0, 0.25, p.r0, p.r_best) < -9.0, "summed, an upside-down copy at half level cancels most of it");
    }
    #[test]
    fn different_sources_are_under_the_related_line() {
        let p = read_pair(&noise(96000, 1), &noise(96000, 2), 480);
        assert!(p.r_best.abs() < RELATED, "{p:?}");
    }
    #[test]
    fn a_lag_past_the_window_is_not_reported() {
        let a = noise(96000, 5);
        let b = delayed(&a, 960, 1.0);
        let p = read_pair(&a, &b, 480);
        assert!(p.r_best.abs() < RELATED, "20 ms is past ±10 ms: {p:?}");
    }
    #[test]
    fn lined_up_parts_lose_nothing() { assert_eq!(sum_loss_db(1.0, 1.0, 0.9, 0.9), 0.0); }
}
