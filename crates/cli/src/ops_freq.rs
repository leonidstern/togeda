#![allow(clippy::type_complexity, dead_code, clippy::manual_range_contains, clippy::needless_range_loop, clippy::redundant_closure)]
//! `masking` and the second-by-second judging it uses (web/scripts/headless/togeda.ts `maskingCmd`, spectrum.ts `seconds`,
//! `vetoes`, `maskingMap`, `fixesFor`): every track heard as a stem, which parts share each band and hide which.
use crate::args::Args;
use crate::hits::{render_json, wav_samples};
use crate::json::*;
use crate::ops_core::Out;
use crate::ops_ear::load_profile;
use crate::ops_mix::guess_role;
use crate::ops_spectrum::{band_text, bump_text, club_text, hz_text, profile_third, tilt_text};
use crate::project::Open;
use crate::readbounce::{self, Req};
use crate::spectrum::*;
use crate::util::*;
use anyhow::{anyhow, bail, Result};

fn r1(x: f64) -> f64 { js_round(x * 10.0) / 10.0 }
fn r2(x: f64) -> f64 { js_round(x * 100.0) / 100.0 }
fn db(p: f64) -> f64 { 10.0 * (p + 1e-14).log10() }

/// The level's flutter at 20-90 Hz (dB): 21 ms Hann-windowed frames every 5.3 ms, each against its ±25 ms mean.
fn flutter(x: &[f32], rate: f64, from: usize, to: usize) -> f64 {
    const M: usize = 1024;
    const H: usize = 256;
    let w: Vec<f64> = (0..M).map(|i| 0.5 - 0.5 * ((2.0 * std::f64::consts::PI * i as f64) / (M - 1) as f64).cos()).collect();
    let mut lv: Vec<f64> = vec![];
    let mut at = from;
    while at + M <= to { let mut s = 0.0; for i in 0..M { let v = x[at + i] as f64 * w[i]; s += v * v; } lv.push(db(s / M as f64)); at += H; }
    let k5 = 2usize.max(js_round(0.025 * rate / H as f64) as usize);
    let (mut sq, mut n) = (0.0, 0.0);
    let mut i = k5;
    while i + k5 < lv.len() {
        let mut m = 0.0;
        for k in 0..=2 * k5 { m += lv[i + k - k5]; }
        m /= (2 * k5 + 1) as f64;
        if lv[i] > -60.0 { sq += (lv[i] - m) * (lv[i] - m); n += 1.0; }
        i += 1;
    }
    if n != 0.0 { (sq / n).sqrt() } else { 0.0 }
}

#[derive(Clone, Debug)]
pub struct Second { pub level: f64, pub mud: f64, pub harsh: f64, pub rough: f64, pub heard_mud: f64, pub heard_harsh: f64, pub mud_db: f64, pub harsh_db: f64, pub asper: Option<f64> }

/// Each second's level (dB RMS), mud and harshness (shares, and as heard), roughness; quiet seconds (40 dB under the loudest) left out.
pub fn seconds(x: &[f32], rate: f64, secs: &[Vec<f64>], rough: bool) -> Vec<Second> {
    let band = |s: &[f64], lo: f64, hi: f64| s.iter().enumerate().fold(0.0, |a, (b, p)| a + if THIRD_HZ[b] >= lo && THIRD_HZ[b] < hi { *p } else { 0.0 });
    let asper = if rough { rough_seconds(x, rate) } else { vec![] };
    let rows: Vec<Second> = secs.iter().enumerate().map(|(i, s)| {
        let a = (i as f64 * rate) as usize;
        let z = x.len().min(a + rate as usize);
        let mut e = 0.0;
        for k in a..z { e += x[k] as f64 * x[k] as f64; }
        let tot = { let t: f64 = s.iter().sum(); if t == 0.0 { 1e-14 } else { t } };
        let abs: Vec<f64> = s.iter().map(|p| db(*p)).collect();
        let h = heard_of(&abs);
        let t = tilt_of(&abs, &THIRD_HZ);
        Second { level: db(e / (1f64).max(z as f64 - a as f64)), mud: band(s, 200.0, 500.0) / tot, harsh: band(s, 2000.0, 5000.0) / tot, rough: flutter(x, rate, a, z),
            heard_mud: h.mud, heard_harsh: h.harsh, mud_db: t.as_ref().map_or(0.0, |t| t.mud_db), harsh_db: t.as_ref().map_or(0.0, |t| t.harsh_db), asper: asper.get(i).copied() }
    }).collect();
    let top = rows.iter().fold(f64::NEG_INFINITY, |m, r| m.max(r.level));
    rows.into_iter().filter(|r| r.level > top - 40.0).collect()
}

pub struct Ceil;
impl Ceil {
    pub const HEARD_MUD: f64 = 0.3;
    pub const MUD_DB: f64 = 8.0;
    pub const HEARD_HARSH: f64 = 0.4;
    pub const HARSH_DB: f64 = 6.0;
    pub const ASPER: [f64; 2] = [0.3, 0.5];
    pub const SPIKE_DB: f64 = 12.0;
    pub const CLIP: f64 = 0.999;
}

#[derive(Clone, Debug, Default)]
pub struct VetoOpts { pub pure: bool, pub peak: Option<f64>, pub mix: bool, pub held: bool, pub hit: bool, pub cen: Option<f64> }
#[derive(Clone, Debug)]
pub struct Worst { pub level: f64, pub mud: f64, pub harsh: f64, pub rough: f64, pub heard_mud: f64, pub heard_harsh: f64, pub mud_db: f64, pub harsh_db: f64, pub asper: Option<f64> }
impl Worst {
    pub fn to_j(&self) -> J {
        obj(vec![("level", n(self.level)), ("mud", n(self.mud)), ("harsh", n(self.harsh)), ("rough", n(self.rough)), ("heardMud", n(self.heard_mud)), ("heardHarsh", n(self.heard_harsh)),
            ("mudDb", n(self.mud_db)), ("harshDb", n(self.harsh_db)), ("asper", self.asper.map_or(J::Null, n))])
    }
    /// togeda.ts `heardWorst`.
    pub fn text(&self) -> String {
        format!("mud {}, harsh {}{}", bump_text(self.heard_mud, self.mud_db), bump_text(self.heard_harsh, self.harsh_db), self.asper.map_or(String::new(), |a| format!(", rough {} asper", num(a))))
    }
}

/// The worst second and why a candidate is out (none: it's in).
pub fn vetoes(secs: &[Second], o: &VetoOpts) -> (Worst, Vec<String>) {
    let mut why: Vec<String> = vec![];
    let mx = |f: fn(&Second) -> f64| if secs.is_empty() { 0.0 } else { secs.iter().fold(f64::NEG_INFINITY, |m, s| m.max(f(s))) };
    let mut levels: Vec<f64> = secs.iter().map(|s| s.level).collect();
    levels.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p75 = levels.get((levels.len() as f64 * 0.75).floor() as usize).copied().unwrap_or(-120.0);
    let k = if o.pure { 0.85 } else { 1.0 };
    let asp: Vec<f64> = secs.iter().filter_map(|s| s.asper).collect();
    let worst = Worst { level: r1(mx(|s| s.level)), mud: r2(mx(|s| s.mud)), harsh: js_round(mx(|s| s.harsh) * 1000.0) / 1000.0, rough: r2(mx(|s| s.rough)),
        heard_mud: r2(mx(|s| s.heard_mud)), heard_harsh: r2(mx(|s| s.heard_harsh)), mud_db: r1(mx(|s| s.mud_db)), harsh_db: r1(mx(|s| s.harsh_db)),
        asper: if asp.is_empty() { None } else { Some(r2(asp.iter().fold(f64::NEG_INFINITY, |m, x| m.max(*x)))) } };
    // The worst second that passes both of a pair's ceilings.
    let both = |a: fn(&Second) -> f64, b: fn(&Second) -> f64, ca: f64, cb: f64| -> Option<Second> {
        let mut v: Vec<&Second> = secs.iter().filter(|s| a(s) > ca && b(s) > cb).collect();
        v.sort_by(|x, y| a(y).partial_cmp(&a(x)).unwrap_or(std::cmp::Ordering::Equal));
        v.first().map(|s| (*s).clone())
    };
    if o.mix {
        if let Some(m) = both(|s| s.heard_mud, |s| s.mud_db, Ceil::HEARD_MUD * k, Ceil::MUD_DB * k) {
            why.push(format!("mud: 200-500 Hz holds {}% of what's heard, {} dB over the mids' line, in its worst second (ceilings {}%, {} dB)", num(js_round(m.heard_mud * 100.0)), num(r1(m.mud_db)), num(js_round(Ceil::HEARD_MUD * k * 100.0)), num(r1(Ceil::MUD_DB * k))));
        }
    }
    // (A part whose tone sits at 1.5 kHz or over has its own notes at 2-5 kHz: that's its register, not harshness.)
    if !o.hit && o.cen.unwrap_or(0.0) < 1500.0 {
        if let Some(h) = both(|s| s.heard_harsh, |s| s.harsh_db, Ceil::HEARD_HARSH * k, Ceil::HARSH_DB * k) {
            why.push(format!("harsh: 2-5 kHz holds {}% of what's heard, {} dB over the mids' line, in its worst second (ceilings {}%, {} dB)", num(js_round(h.heard_harsh * 100.0)), num(r1(h.harsh_db)), num(js_round(Ceil::HEARD_HARSH * k * 100.0)), num(r1(Ceil::HARSH_DB * k))));
        }
    }
    let ca = Ceil::ASPER[if o.pure { 0 } else { 1 }];
    if o.held { if let Some(a) = worst.asper { if a > ca { why.push(format!("rough {} asper in its worst second (ceiling {})", num(a), num(ca))); } } }
    if worst.level - p75 > Ceil::SPIKE_DB { why.push(format!("a second {} dB over its loudest quarter (a spike)", num(js_round(worst.level - p75)))); }
    if o.peak.unwrap_or(0.0) >= Ceil::CLIP { why.push("clips".into()); }
    (worst, why)
}

pub struct Clash { pub hz: f64, pub a: String, pub b: String, pub gap_db: f64, pub share_a: f64, pub share_b: f64, pub masker: String, pub buried_db: f64, pub severity: f64 }
pub struct MaskMap { pub bands: Vec<(f64, Vec<String>, String, Vec<(String, f64)>)>, pub clashes: Vec<Clash>, pub hides: Vec<(String, f64)>, pub hidden: Vec<(String, f64)> }

/// Overlap and masking between parts (each part's absolute 1/3-octave levels as heard in the mix).
pub fn masking_map(parts: &[(String, Vec<f64>)]) -> MaskMap {
    let pow = |d: f64| 10f64.powf(d / 10.0);
    let nb = THIRD_HZ.len();
    let share: Vec<Vec<f64>> = parts.iter().map(|p| { let t: f64 = p.1.iter().fold(0.0, |a, d| a + pow(*d)); let all = if t == 0.0 { 1e-14 } else { t }; p.1.iter().map(|d| pow(*d) / all).collect() }).collect();
    let bands: Vec<(f64, Vec<String>, String, Vec<(String, f64)>)> = (0..nb).map(|b| {
        let lv: Vec<f64> = parts.iter().map(|p| p.1[b]).collect();
        let top = lv.iter().fold(f64::NEG_INFINITY, |m, x| m.max(*x));
        let sharing: Vec<String> = parts.iter().enumerate().filter(|(i, _)| lv[*i] > top - 15.0 && lv[*i] > -100.0).map(|(_, p)| p.0.clone()).collect();
        let buried: Vec<(String, f64)> = parts.iter().enumerate().map(|(i, p)| {
            let others = parts.iter().enumerate().fold(0.0, |a, (j, q)| a + if j == i { 0.0 } else { pow(q.1[b]) });
            (p.0.clone(), js_round((10.0 * (others + 1e-14).log10() - lv[i]) * 10.0) / 10.0)
        }).collect();
        let loudest = lv.iter().position(|x| *x == top).map_or(String::new(), |i| parts[i].0.clone());
        (THIRD_HZ[b], sharing, loudest, buried)
    }).collect();
    let mut worst: Vec<(String, Clash)> = vec![];
    for b in 0..nb {
        for i in 0..parts.len() {
            let bur = bands[b].3[i].1;
            if bur < 3.0 || share[i][b] < 0.05 { continue; }
            // The masker: the loudest other part in this band.
            let mut j: i64 = -1;
            for k in 0..parts.len() { if k != i && (j < 0 || parts[k].1[b] > parts[j as usize].1[b]) { j = k as i64; } }
            if j < 0 || share[j as usize][b] < 0.05 { continue; }
            let j = j as usize;
            let severity = js_round(share[i][b] * 20f64.min(bur) / 20.0 * 1000.0) / 1000.0;
            let key = format!("{}|{}", parts[i].0, parts[j].0);
            let had = worst.iter().position(|w| w.0 == key);
            if had.is_some_and(|p| worst[p].1.severity >= severity) { continue; }
            let c = Clash { hz: THIRD_HZ[b], a: parts[j].0.clone(), b: parts[i].0.clone(), gap_db: js_round((parts[j].1[b] - parts[i].1[b]) * 10.0) / 10.0, share_a: js_round(share[j][b] * 100.0) / 100.0,
                share_b: js_round(share[i][b] * 100.0) / 100.0, masker: parts[j].0.clone(), buried_db: bur, severity };
            match had { Some(p) => worst[p].1 = c, None => worst.push((key, c)) }
        }
    }
    let mut clashes: Vec<Clash> = worst.into_iter().map(|w| w.1).collect();
    clashes.sort_by(|x, y| y.severity.partial_cmp(&x.severity).unwrap_or(std::cmp::Ordering::Equal));
    let hides: Vec<(String, f64)> = parts.iter().enumerate().map(|(i, p)| {
        let sum = (0..parts.len()).fold(0.0, |a, j| a + if j == i { 0.0 } else { (0..nb).fold(0.0, |s, b| s + if bands[b].2 == p.0 && parts[i].1[b] - parts[j].1[b] > 3.0 { share[j][b] } else { 0.0 }) });
        (p.0.clone(), js_round(sum / 1f64.max(parts.len() as f64 - 1.0) * 100.0) / 100.0)
    }).collect();
    let hidden: Vec<(String, f64)> = parts.iter().enumerate().map(|(i, p)| (p.0.clone(), js_round((0..nb).fold(0.0, |s, b| s + if bands[b].3[i].1 > 3.0 { share[i][b] } else { 0.0 }) * 100.0) / 100.0)).collect();
    MaskMap { bands, clashes, hides, hidden }
}

/// A clash's fixes (`a` hides `b` at `hz`), as togeda commands, the likeliest first.
pub fn fixes_for(c: &Clash, rank: &dyn Fn(&str) -> usize, project: &str, tonal: &dyn Fn(&str) -> bool) -> Vec<String> {
    let q = s(project).compact();
    let (masker, hidden) = (c.a.as_str(), c.b.as_str());
    let hz = num(c.hz);
    let cut = |who: &str, why: &str| format!("togeda match {q} --track {} --cut {hz} --db -4   ({why})", s(who).compact());
    let mut out: Vec<String> = vec![];
    if rank(hidden) <= rank(masker) { out.push(cut(masker, &format!("a cut on {masker} at {hz} Hz, to let {hidden} through"))); }
    if tonal(hidden) { out.push(format!("togeda transform {q} {} transpose --semitones {}   ({hidden} an octave {}, out of {hz} Hz)", s(hidden).compact(), if c.hz < 500.0 { 12 } else { -12 }, if c.hz < 500.0 { "up" } else { "down" })); }
    out.push(format!("togeda fx {q} {} patch 1 --like <profile> --audition 6 --avoid {hz}   (another patch for {hidden}, ranked away from {hz} Hz)", s(hidden).compact()));
    if rank(hidden) > rank(masker) { out.push(cut(masker, &format!("a cut on {masker} at {hz} Hz ({hidden} matters less: or leave it under)"))); }
    out
}

/// A track's audition gate from its role name (togeda.ts `gateOf`).
pub fn gate_of(name: &str, role: &str) -> String {
    let n = name.to_lowercase();
    let has = |w: &str| n.contains(w);
    let word = |w: &str| n.match_indices(w).any(|(i, _)| { let b = n.as_bytes(); let pre = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'); let e = i + w.len(); let post = e >= b.len() || !(b[e].is_ascii_alphanumeric() || b[e] == b'_'); pre && post });
    let ends_word = |w: &str| n.match_indices(w).any(|(i, _)| { let b = n.as_bytes(); let e = i + w.len(); e >= b.len() || !(b[e].is_ascii_alphanumeric() || b[e] == b'_') });
    if has("drone") { "drone".into() } else if has("texture") || has("noise") || has("air") { "texture".into() } else if has("impact") || has("riser") || has("hit") { "impact".into() }
    else if word("sub") { "sub".into() } else if has("kick") || has("low perc") { "kick".into() } else if word("rim") || has("snare") || has("clack") { "rim".into() }
    else if has("shaker") || word("top") || ends_word("hat") || ends_word("hats") { "top".into() } else if has("motif") { "motif".into() } else { role.to_string() }
}

/// A profile's timbre words say Pure (togeda.ts `profileWords(p)?.timbre.includes("Pure")`): the words at least half its songs have.
fn profile_pure(p: &serde_json::Value) -> bool {
    let vs: Vec<&serde_json::Value> = p["songs"].as_array().into_iter().flatten().map(|x| &x["vibe"]["words"]).filter(|w| w.is_object()).collect();
    if vs.is_empty() { return false; }
    let n = vs.iter().filter(|w| w["timbre"].as_array().is_some_and(|a| a.iter().any(|x| x == "Pure"))).count();
    n as f64 >= vs.len() as f64 / 2.0
}

/// The hits a second by band (under 150 Hz, to 4 kHz, over): the median over bars that play (togeda.ts `hitsOf`).
pub fn hits_of(file: &str) -> Result<[f64; 3]> {
    let mu = render_json(&["music", file])?;
    let bars: Vec<&serde_json::Value> = mu["ear"]["bars"].as_array().ok_or_else(|| anyhow!("Cannot read properties of undefined (reading 'filter')"))?.iter().filter(|b| b["level"].as_f64().is_some_and(|l| l > -60.0)).collect();
    let md = |k: usize| { let mut v: Vec<f64> = bars.iter().map(|b| b["on"][k].as_f64().unwrap_or(f64::NAN)).collect(); v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)); if v.is_empty() { 0.0 } else { js_round(v[v.len() / 2] * 10.0) / 10.0 } };
    Ok([md(0), md(1), md(2)])
}

struct Stem { name: String, ch: Vec<Vec<f32>>, rate: f64 }

pub fn masking_op(o: &mut Open, a: &Args) -> Result<Out> {
    if a.has("dry") { crate::render::DRY.store(true, std::sync::atomic::Ordering::Relaxed); }
    o.read_only = true;
    let tmp = std::env::temp_dir().join(format!("togeda-masking-{}", &uuid().replace('-', "")[..6]));
    std::fs::create_dir_all(&tmp)?;
    let r = masking(o, a, &tmp);
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

fn masking(o: &Open, a: &Args, tmp: &std::path::Path) -> Result<Out> {
    let sg = o.ed.song();
    let names: std::collections::HashSet<String> = sg.tracks.iter().filter(|t| !t.mute).map(|t| t.name.clone()).collect();
    let res = readbounce::bounce("masking", o, &Req { out: tmp.to_path_buf(), tail: 1.0, tail_given: true, stems: true, from: a.str("from").filter(|x| !x.is_empty()), to: a.str("to").filter(|x| !x.is_empty()), heard: true, ..Default::default() })?;
    let mut stems: Vec<Stem> = vec![];
    for x in crate::ops_measure::list(&res, &["files"]) {
        let (name, file) = (crate::ops_measure::sf(x, &["track"]), crate::ops_measure::sf(x, &["file"]));
        if name.is_empty() || file.is_empty() || !names.contains(&name) { continue; }
        let b = std::fs::read(&file).map_err(|e| anyhow!("{e}"))?;
        let (rate, ch) = wav_samples(&b).ok_or_else(|| anyhow!("{file}: not a WAV"))?;
        stems.push(Stem { name, ch, rate });
    }
    let live: Vec<&Stem> = stems.iter().filter(|x| x.ch[0].iter().any(|v| v.abs() > 1e-4)).collect();
    if live.len() < 2 { bail!("masking: two tracks or more that play in these bars"); }
    let rate = live[0].rate;
    let len = live.iter().map(|x| x.ch[0].len()).max().unwrap_or(0);
    let (mut mix_l, mut mix_r) = (vec![0f32; len], vec![0f32; len]);
    for x in &live {
        for i in 0..x.ch[0].len() {
            mix_l[i] = (mix_l[i] as f64 + x.ch[0][i] as f64) as f32;
            mix_r[i] = (mix_r[i] as f64 + x.ch.get(1).unwrap_or(&x.ch[0])[i] as f64) as f32;
        }
    }
    let like = match a.flags.get("like") { Some(Some(l)) => Some(l.clone()), _ => None };
    let profile = match &like { Some(l) => load_profile(l)?, None => None };
    let pure = profile.as_ref().is_some_and(profile_pure);
    let track_of = |n: &str| sg.tracks.iter().find(|x| x.name == n);
    let gate_for = |n: &str| track_of(n).map_or(String::new(), |t| gate_of(&t.name, t.role.as_deref().or_else(|| guess_role(&t.name)).unwrap_or("")));
    // The Node CLI calls a helper that no longer exists for a part whose track has no role of its own, which ends the
    // run there (a ReferenceError), so the Rust CLI says the same until Node's is fixed.
    if live.iter().any(|x| track_of(&x.name).is_some_and(|t| t.role.is_none())) { bail!("guessRole is not defined"); }
    struct Per { name: String, abs: Vec<f64>, rel: Vec<f64>, worst: Worst, veto: Vec<String> }
    let per: Vec<Per> = live.iter().map(|x| {
        let g = gate_for(&x.name);
        let mo = mono_of(&x.ch);
        let secs = thirds_per_second(&mo, rate);
        let abs = average(&secs);
        let held = ["pad", "drone", "texture", "chords"].contains(&g.as_str());
        let (worst, veto) = vetoes(&seconds(&mo, rate, &secs, held), &VetoOpts { pure, held, hit: ["kick", "rim", "top", "drums", "impact"].contains(&g.as_str()), cen: Some(centroid_of(&abs)), ..Default::default() });
        Per { name: x.name.clone(), rel: relative(&abs), abs, worst, veto }
    }).collect();
    let mm = masking_map(&per.iter().map(|x| (x.name.clone(), x.abs.clone())).collect::<Vec<_>>());
    let mix_mono: Vec<f32> = mix_l.iter().zip(&mix_r).map(|(l, r)| ((*l as f64 + *r as f64) / 2.0) as f32).collect();
    let mix_secs = thirds_per_second(&mix_mono, rate);
    let mix_rel = relative(&average(&mix_secs));
    let (mix_worst, mix_why) = vetoes(&seconds(&mix_mono, rate, &mix_secs, false), &VetoOpts { pure, mix: true, ..Default::default() });
    let mix_tilt = tilt_of(&average(&mix_secs), &THIRD_HZ);
    let mix_heard = heard_of(&average(&mix_secs));
    let ref_ = match &profile { Some(p) => profile_third(p)?, None => None };
    // Which part matters more in a clash: the order the roles enter (pad and bass before texture and impacts).
    let order = ["pad", "chords", "bass", "kick", "drums", "lead", "drone", "sub", "rim", "top", "texture", "impact"];
    let rank = |n: &str| { let g = track_of(n).map_or(String::new(), |t| gate_of(&t.name, t.role.as_deref().or_else(|| guess_role(&t.name)).unwrap_or(""))); order.iter().position(|x| *x == g).unwrap_or(order.len()) };
    let tonal = |n: &str| track_of(n).is_some_and(|t| t.midi && !["kick", "rim", "top", "drums", "impact"].contains(&gate_of(&t.name, t.role.as_deref().unwrap_or("")).as_str()));
    let max = if a.flags.get("max").is_some_and(|v| v.as_deref() != Some("")) { crate::ops_midi::fnum(a, "max", "max")?.unwrap_or(3.0) } else { 3.0 };
    let own = o.own.to_string_lossy().to_string();
    let take = if max < 0.0 { (mm.clashes.len() as f64 + max).max(0.0) as usize } else { max as usize };
    let clashes: Vec<(&Clash, Vec<String>)> = mm.clashes.iter().take(take).map(|c| (c, fixes_for(c, &rank, &own, &tonal))).collect();
    let mut deltas: Option<Vec<(String, f64, f64, [f64; 3], String)>> = None;
    let mut hits_all: Option<[f64; 3]> = None;
    if a.has("deltas") {
        // The mix without each track: Main's plug-ins would change that (then each is its own render).
        if sg.main.as_ref().is_some_and(|m| m.fx.iter().any(|f| !f.bypass)) { bail!("--deltas: Main has plug-ins, so the mix without a track isn't the stems' sum: bypass them for the read"); }
        let all_f = tmp.join("all.wav");
        crate::ops_measure::wav24(&all_f, &mix_l, &mix_r)?;
        let ha = hits_of(&all_f.to_string_lossy())?;
        hits_all = Some(ha);
        let rms = |x: &[f32]| { let mut e = 0.0; for v in x { e += *v as f64 * *v as f64; } 10.0 * (e / 1f64.max(x.len() as f64) + 1e-14).log10() };
        let low_of = |rel: &[f64]| THIRD_HZ.iter().enumerate().fold(0.0, |s, (b, hz)| s + if *hz < 160.0 { 10f64.powf(rel[b] / 10.0) } else { 0.0 });
        let (all_db, all_low) = (rms(&mix_mono), low_of(&mix_rel));
        let mut rows = vec![];
        for (k, x) in per.iter().enumerate() {
            let st = live.iter().find(|q| q.name == x.name).unwrap();
            let l: Vec<f32> = mix_l.iter().enumerate().map(|(i, v)| ((*v as f64) - st.ch[0].get(i).copied().unwrap_or(0.0) as f64) as f32).collect();
            let rr: Vec<f32> = mix_r.iter().enumerate().map(|(i, v)| ((*v as f64) - st.ch.get(1).unwrap_or(&st.ch[0]).get(i).copied().unwrap_or(0.0) as f64) as f32).collect();
            let f = tmp.join(format!("without-{k}.wav"));
            crate::ops_measure::wav24(&f, &l, &rr)?;
            let mo: Vec<f32> = l.iter().zip(&rr).map(|(a, b)| ((*a as f64 + *b as f64) / 2.0) as f32).collect();
            let rel = relative(&average(&thirds_per_second(&mo, rate)));
            let h = hits_of(&f.to_string_lossy())?;
            rows.push((x.name.clone(), js_round((rms(&mo) - all_db) * 10.0) / 10.0, js_round((low_of(&rel) - all_low) * 100.0) / 100.0,
                [js_round((h[0] - ha[0]) * 10.0) / 10.0, js_round((h[1] - ha[1]) * 10.0) / 10.0, js_round((h[2] - ha[2]) * 10.0) / 10.0], band_text(&rel, Some(&mix_rel), 1)));
        }
        deltas = Some(rows);
    }
    // Kick and bass in the sub: each one's very low bass, and which owns 25-63 Hz.
    struct Low { name: String, role: String, sub_db: Option<f64>, sub: f64 }
    let low_parts: Vec<Low> = per.iter().filter(|x| ["kick", "bass", "sub"].contains(&gate_for(&x.name).as_str())).map(|x| Low { name: x.name.clone(), role: gate_for(&x.name), sub_db: sub_of(&x.abs), sub: THIRD_HZ.iter().enumerate().fold(0.0, |a, (b, hz)| a + if *hz <= 63.0 { 10f64.powf(x.abs[b] / 10.0) } else { 0.0 }) }).collect();
    let kicks: Vec<&Low> = low_parts.iter().filter(|x| x.role == "kick").collect();
    let basses: Vec<&Low> = low_parts.iter().filter(|x| x.role != "kick").collect();
    let join = |v: &[&Low]| v.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", ");
    let low_owner: Option<String> = if !kicks.is_empty() && !basses.is_empty() {
        let k = kicks.iter().fold(0.0, |a, x| a + x.sub);
        let bs = basses.iter().fold(0.0, |a, x| a + x.sub);
        let d = js_round(10.0 * ((k + 1e-15) / (bs + 1e-15)).log10() * 10.0) / 10.0;
        Some(if d.abs() < 3.0 { format!("{} and {} within {} dB: they share it (duck the bass under the kick, or split it: kick's sub or the bass's)", join(&kicks), join(&basses), num(d.abs())) }
            else { format!("{} owns it, {} dB over {}", if d > 0.0 { join(&kicks) } else { join(&basses) }, num(d.abs()), if d > 0.0 { join(&basses) } else { join(&kicks) }) })
    } else { None };
    let pc = |x: f64| num(js_round(x * 100.0));
    let peak_band = |rel: &[f64]| { let m = rel.iter().fold(f64::NEG_INFINITY, |m, x| m.max(*x)); hz_text(THIRD_HZ[rel.iter().position(|x| *x == m).unwrap_or(0)]) };
    let mut out: Vec<String> = vec![format!("{} parts heard as stems{}:", per.len(), if a.str("from").is_some_and(|v| !v.is_empty()) || a.str("to").is_some_and(|v| !v.is_empty()) { format!(" (bars {}-{})", a.str("from").filter(|v| !v.is_empty()).unwrap_or("1".into()), a.str("to").filter(|v| !v.is_empty()).unwrap_or("end".into())) } else { String::new() })];
    for x in &per {
        let buried = mm.hidden.iter().find(|h| h.0 == x.name).map_or(0.0, |h| h.1);
        let hides = mm.hides.iter().find(|h| h.0 == x.name).map_or(0.0, |h| h.1);
        out.push(format!("  {}: strongest at {}; worst second {} dB, {}; buried {}% of itself, hides {}% of the others{}", x.name, peak_band(&x.rel), num(x.worst.level), x.worst.text(), pc(buried), pc(hides),
            if x.veto.is_empty() { String::new() } else { format!("; VETO: {}", x.veto.join("; ")) }));
    }
    out.push("masking (a part buried 3 dB or more in a band holding 5% of it, by the loudest other there):".into());
    if clashes.is_empty() { out.push("  none".into()); }
    for (i, (c, fixes)) in clashes.iter().enumerate() {
        out.push(format!("  {}. {}: {} hides {} ({} dB under the rest there, {}% of {}; {} dB apart)", i + 1, hz_text(c.hz), c.a, c.b, num(c.buried_db), pc(c.share_b), c.b, num(c.gap_db)));
        for f in fixes { out.push(format!("       {f}")); }
    }
    out.push(format!("mix: worst second {} dB, {}{}", num(mix_worst.level), mix_worst.text(), if mix_why.is_empty() { String::new() } else { format!("; VETO: {}", mix_why.join("; ")) }));
    if let Some(t) = &mix_tilt { out.push(format!("mix as heard: {}", tilt_text(t, &mix_heard))); out.push(format!("mix {}", club_text(&mix_heard))); }
    for x in &low_parts { out.push(format!("  {}: under 36 Hz {}", x.name, match x.sub_db { None => "nothing".to_string(), Some(d) => format!("{} dB against its 50-100 Hz", num(d)) })); }
    if let Some(w) = &low_owner { out.push(format!("  sub (25-63 Hz): {w}")); }
    if let (Some(r), Some(p)) = (&ref_, &profile) { out.push(format!("mix against {}: most off {}", p["name"].as_str().unwrap_or(""), band_text(&mix_rel, Some(&r.0), 3))); }
    if let Some(d) = &deltas {
        let ha = hits_all.unwrap();
        out.push(format!("without each (against the full mix, hits/s low/mid/top {}):", ha.iter().map(|v| num(*v)).collect::<Vec<_>>().join("/")));
        for x in d {
            out.push(format!("  − {}: {}{} dB, low share {}{}%, hits {}, most at {}", x.0, if x.1 > 0.0 { "+" } else { "" }, num(x.1), if x.2 > 0.0 { "+" } else { "" }, num(js_round(x.2 * 100.0)),
                x.3.iter().map(|v| if *v > 0.0 { format!("+{}", num(*v)) } else { num(*v) }).collect::<Vec<_>>().join("/"), x.4));
        }
    }
    Ok(Out::Text(out.join("\n")))
}
