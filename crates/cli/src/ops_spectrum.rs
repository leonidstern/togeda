//! `spectrum` (web/scripts/headless/togeda.ts spectrumCmd): a mix's or a file's 1/3-octave spectrum, as the ear hears it,
//! next to a taste profile's. The project's own mix needs a bounce (readbounce.rs); `--file <wav>` does not.
use crate::args::Args;
use crate::hits::{render_json, wav_samples};
use crate::json::*;
use crate::ops_core::{Op, Out};
use crate::ops_ear::{link_music_file, load_profile};
use crate::project::Open;
use crate::readbounce::{self, Req};
use crate::spectrum::*;
use crate::util::{js_round, resolve, to_fixed};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;

pub const OPS_SPECTRUM: &[Op] = &[Op {
    name: "spectrum", usage: "spectrum <project> [--like <profile>] [--from <bar>] [--to <bar>] [--file <wav>] [--dry]", write: false,
    help: "the mix's 1/3-octave spectrum (29 bands, 25 Hz-16 kHz, dB under the whole) and its share under 160 Hz; --like: against a profile's (its kept numbers), the bands most off",
    run: spectrum_op,
}];

fn r1(x: f64) -> f64 { js_round(x * 10.0) / 10.0 }
/// Hz as words: 250 Hz, 2 kHz.
pub fn hz_text(x: f64) -> String { if x >= 1000.0 { format!("{} kHz", num(x / 1000.0)) } else { format!("{} Hz", num(x)) } }
fn sign(x: f64) -> &'static str { if x >= 0.0 { "+" } else { "" } }

/// A bump in dB, or that the range holds almost nothing heard.
pub fn bump_text(share: f64, db: f64) -> String {
    if share < 0.02 { "next to nothing heard".into() } else { format!("{}% heard, {}{} dB over the mids' line", num(js_round(share * 100.0)), sign(db), num(db)) }
}
/// A spectrum's tilt and balance as heard, in a line.
pub fn tilt_text(t: &Tilt, h: &Heard) -> String {
    format!("tilt {}{} dB an octave over 500 Hz-10 kHz (pink 0, most mixes fall); of what's heard at 80 dB: low {}%, mud (200-500 Hz) {}, harsh (2-5 kHz) {}, air {}%; played quietly (60 dB) the low end is {} dB weaker",
        sign(t.db_per_oct), num(t.db_per_oct), num(js_round(h.low * 100.0)), bump_text(h.mud, t.mud_db), bump_text(h.harsh, t.harsh_db), num(js_round(h.air * 100.0)), num(h.quiet_low_db.abs()))
}
/// On a club system: what the low end weighs there, and the very low bass.
pub fn club_text(h: &Heard) -> String {
    let sub = match h.sub_db {
        None => "nothing (no bass)".to_string(),
        Some(d) => format!("{} dB against 50-100 Hz{}", num(d), if d < -18.0 { " (a club sub has little to play)" } else if d > -3.0 { " (as loud as the bass: check it's wanted, most speakers can't play it)" } else { "" }),
    };
    format!("on a club system (100 dB) the low end is {}% of what's heard ({}% at 80); under 36 Hz {}", num(js_round(h.club_low * 100.0)), num(js_round(h.low * 100.0)), sub)
}
/// The bands most off a reference, one per region (no two neighbours), 31.5 Hz-12.5 kHz.
pub fn band_text(rel: &[f64], r: Option<&[f64]>, n: usize) -> String {
    let mut all: Vec<(f64, usize, f64)> = THIRD_HZ.iter().enumerate().map(|(b, hz)| (*hz, b, if let Some(r) = r { js_round((rel[b] - r[b]) * 10.0) / 10.0 } else { 0.0 })).filter(|x| x.0 >= 31.5 && x.0 <= 12500.0).collect();
    all.sort_by(|x, y| y.2.abs().partial_cmp(&x.2.abs()).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<(f64, usize, f64)> = vec![];
    for x in all { if out.len() < n && !out.iter().any(|y| (y.1 as i64 - x.1 as i64).abs() <= 1) { out.push(x); } }
    out.iter().map(|x| format!("{} {}{} dB", hz_text(x.0), if x.2 > 0.0 { "+" } else { "" }, num(x.2))).collect::<Vec<_>>().join(", ")
}

/// A profile's 1/3-octave spectrum (dB under the whole): each song's ear `third` (kept numbers for links), averaged.
pub(crate) fn profile_third(p: &Value) -> Result<Option<(Vec<f64>, usize)>> {
    let mut rows: Vec<Vec<f64>> = vec![];
    for sg in p["songs"].as_array().into_iter().flatten() {
        let file = sg["file"].as_str().unwrap_or("");
        let lower = file.to_ascii_lowercase();
        let mu: Option<Value> = if lower.starts_with("http://") || lower.starts_with("https://") {
            let f = link_music_file(file);
            if f.exists() { serde_json::from_str(&std::fs::read_to_string(&f)?).ok() } else { None }
        } else if std::path::Path::new(file).exists() { Some(render_json(&["music", file])?) } else { None };
        if let Some(db) = mu.as_ref().and_then(|m| m["ear"]["third"]["db"].as_array()) {
            // (a row with a band missing, null for a silent one, would spoil that band's average: left out)
            if db.len() == THIRD_HZ.len() && db.iter().all(|x| x.as_f64().is_some_and(f64::is_finite)) { rows.push(db.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()); }
        }
    }
    if rows.is_empty() { return Ok(None); }
    let n = rows.len() as f64;
    let pow: Vec<f64> = (0..THIRD_HZ.len()).map(|b| rows.iter().fold(0.0, |a, r| a + 10f64.powf(r[b] / 10.0)) / n).collect();
    let abs: Vec<f64> = pow.iter().map(|x| 10.0 * (x + 1e-14).log10()).collect();
    Ok(Some((relative(&abs), rows.len())))
}

/// wav.ts readWav's complaint about a file wavSamples can't read.
fn unread(f: &std::path::Path, b: &[u8]) -> String {
    let name = f.display();
    let (mut at, mut fmt) = (12usize, None::<(usize, usize)>);
    if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE" {
        let u16 = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
        let u32 = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
        while at + 8 <= b.len() {
            let (id, size, body) = (&b[at..at + 4], u32(at + 4), at + 8);
            if id == b"fmt " {
                if size < 16 || body + size > b.len() { break; }
                let mut format = u16(body);
                if format == 0xfffe { if size < 40 { break; } format = u16(at + 32); }
                let (ch, rate, align, bits) = (u16(body + 2), u32(body + 4), u16(body + 12), u16(body + 14));
                if (format != 1 && format != 3) || ch == 0 || rate == 0 || bits == 0 || align != ch * bits.div_ceil(8) { break; }
                fmt = Some((format, bits));
            }
            if id == b"data" { if let Some((format, bits)) = fmt { return format!("{name}: {bits}-bit {} isn't read here", if format == 3 { "float" } else { "PCM" }); } break; }
            at = body + size + (size & 1);
        }
    }
    format!("{name}: not a WAV")
}

fn spectrum_op(o: &mut Open, a: &Args) -> Result<Out> {
    if a.has("dry") { crate::render::DRY.store(true, std::sync::atomic::Ordering::Relaxed); }
    o.read_only = true;
    let file = match a.flags.get("file") { Some(Some(f)) => Some(resolve(f)), _ => None };
    let (rate, ch) = match file {
        Some(f) => {
            let b = std::fs::read(&f).map_err(|_| anyhow!("ENOENT: no such file or directory, open '{}'", f.display()))?;
            match wav_samples(&b) { Some(x) => x, None => bail!("{}", unread(&f, &b)) }
        }
        None => {
            let tmp = std::env::temp_dir().join(format!("togeda-spectrum-{}", &crate::util::uuid().replace('-', "")[..6]));
            std::fs::create_dir_all(&tmp)?;
            let mix = tmp.join("mix.wav");
            let r = readbounce::bounce("spectrum", o, &Req { out: mix.clone(), tail: 1.0, tail_given: true, from: a.str("from").filter(|x| !x.is_empty()), to: a.str("to").filter(|x| !x.is_empty()), heard: true, ..Default::default() })
                .and_then(|_| { let b = std::fs::read(&mix)?; wav_samples(&b).ok_or_else(|| anyhow!("{}", unread(&mix, &b))) });
            let _ = std::fs::remove_dir_all(&tmp);
            r?
        }
    };
    let mono = mono_of(&ch);
    let rel = relative(&average(&thirds_per_second(&mono, rate)));
    let like = a.str("like").filter(|_| matches!(a.flags.get("like"), Some(Some(_))));
    let p = match &like { Some(l) => load_profile(l)?, None => None };
    if a.has("like") && p.is_none() { bail!("no taste profile \"{}\"", a.str("like").unwrap_or_default()); }
    let ref_ = match &p { Some(p) => profile_third(p)?, None => None };
    let pname = p.as_ref().and_then(|p| p["name"].as_str()).unwrap_or("").to_string();
    if p.is_some() && ref_.is_none() {
        bail!("{pname}'s kept numbers have no 1/3-octave spectrum yet: taste add {pname} <its link> --on-request --refresh (played once more, silently) or its files again");
    }
    let low = THIRD_HZ.iter().enumerate().fold(0.0, |s, (b, hz)| s + if *hz < 160.0 { 10f64.powf(rel[b] / 10.0) } else { 0.0 });
    let ref_db = ref_.as_ref().map(|r| r.0.clone());
    let rows: Vec<String> = THIRD_HZ.iter().enumerate().map(|(b, hz)| {
        let mut l = format!("  {:>7}  {:>6}", hz_text(*hz), to_fixed(rel[b], 1));
        if let Some(r) = &ref_db { let d = rel[b] - r[b]; l += &format!("  {:>6}  {}{}", to_fixed(r[b], 1), if d > 0.0 { "+" } else { "" }, to_fixed(d, 1)); }
        l
    }).collect();
    let tilt = tilt_of(&rel, &THIRD_HZ);
    let heard = heard_of(&rel);
    let (rough_median, rough_worst) = rough_of(&mono, rate);
    let ref_tilt = ref_db.as_ref().and_then(|r| tilt_of(r, &THIRD_HZ));
    // (togeda.ts looks for `a.flags.json`, which the global --json has taken already: the answer is always these lines.)
    let mut out: Vec<String> = vec![format!("1/3-octave spectrum (dB under the whole){}; under 160 Hz: {}%",
        match &ref_ { Some(r) => format!(" against {pname} ({} song{})", r.1, if r.1 == 1 { "" } else { "s" }), None => String::new() }, num(js_round(low * 100.0)))];
    if let Some(t) = &tilt { out.push(format!("as heard: {}; rough {} asper (worst second {})", tilt_text(t, &heard), num(rough_median), num(rough_worst))); }
    out.push(club_text(&heard));
    if let (Some(t), Some(rt)) = (&tilt, &ref_tilt) {
        let yours = if (t.db_per_oct - rt.db_per_oct).abs() < 0.5 { "the same slope".to_string() }
            else if t.db_per_oct > rt.db_per_oct { format!("{} dB an octave brighter", num(r1(t.db_per_oct - rt.db_per_oct))) }
            else { format!("{} dB an octave darker", num(r1(rt.db_per_oct - t.db_per_oct))) };
        out.push(format!("{pname}'s tilt {}{} dB an octave, 200-500 Hz {}{} dB, 2-5 kHz {}{} dB: yours is {yours}", sign(rt.db_per_oct), num(rt.db_per_oct), sign(rt.mud_db), num(rt.mud_db), sign(rt.harsh_db), num(rt.harsh_db)));
    }
    out.push(format!("     band    yours{}", if ref_.is_some() { "  theirs  gap" } else { "" }));
    out.extend(rows);
    if let Some(r) = &ref_db { out.push(format!("most off: {}", band_text(&rel, Some(r), 3))); }
    Ok(Out::Text(out.join("\n")))
}
