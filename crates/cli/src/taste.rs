#![allow(dead_code, clippy::unnecessary_sort_by, clippy::manual_map, clippy::manual_is_multiple_of, clippy::manual_memcpy, clippy::unnecessary_unwrap)]
//! The taste ear (web/scripts/headless/taste.ts): what an agent should hear before it judges a song. togeda-render's
//! `music` and `ear` measure each bar; this turns that into listening notes, monotony, transitions, a song's measures
//! for a taste profile, the profile's ranges and the model learned from Keep and Revert. Every function follows its
//! TypeScript twin step by step, so both CLIs say the same words.
use crate::json::*;
use crate::util::js_round;
use serde_json::Value;
use std::path::PathBuf;

// ---------- small JavaScript helpers ----------

pub fn r1(x: f64) -> f64 { js_round(x * 10.0) / 10.0 }
pub fn mean(v: &[f64]) -> f64 { if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 } }
fn sorted(v: &[f64]) -> Vec<f64> { let mut s = v.to_vec(); s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)); s }
pub fn median(v: &[f64]) -> f64 { if v.is_empty() { return 0.0; } sorted(v)[v.len() / 2] }
pub fn quant(v: &[f64], q: f64) -> f64 {
    if v.is_empty() { return 0.0; }
    let s = sorted(v);
    let i = (s.len() - 1) as f64 * q;
    let (lo, hi) = (i.floor(), i.ceil());
    s[lo as usize] + (s[hi as usize] - s[lo as usize]) * (i - lo)
}
/// A number as a JavaScript template writes it (NaN and Infinity by name).
pub fn js(x: f64) -> String {
    if x.is_nan() { "NaN".into() } else if x.is_infinite() { if x > 0.0 { "Infinity".into() } else { "-Infinity".into() } } else { num(x) }
}
pub fn bars(a: f64, b: f64) -> String { if a == b { format!("bar {}", js(a)) } else { format!("bars {}-{}", js(a), js(b)) } }
fn pad_end(t: &str, n: usize) -> String { let l = t.encode_utf16().count(); if l >= n { t.to_string() } else { format!("{t}{}", " ".repeat(n - l)) } }
fn pw10(x: f64) -> f64 { 10f64.powf(x) }
fn plural(n: usize) -> &'static str { if n == 1 { "" } else { "s" } }

pub fn taste_dir() -> PathBuf {
    match std::env::var("TOGEDA_TASTE_DIR") {
        Ok(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".togeda").join("taste"),
    }
}
/// `tasteDir()`: the folder as it is shown (home as ~).
pub fn taste_dir_shown() -> String {
    let h = std::env::var("HOME").unwrap_or_default();
    let d = taste_dir().to_string_lossy().to_string();
    if h.is_empty() { d } else { d.replacen(&h, "~", 1) }
}

// ---------- reading what togeda-render says ----------

fn nums(v: Option<&Value>) -> Vec<f64> { v.and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default() }
fn fld(v: &Value, k: &str) -> f64 { v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN) }

#[derive(Clone, Debug)]
pub struct EarBar { pub db: Vec<f64>, pub bright: Vec<f64>, pub steps: Vec<String>, pub on: Vec<f64>, pub band: Vec<f64>, pub flat: f64, pub level: f64, pub width: f64 }
#[derive(Clone, Debug)]
pub struct Still { pub from: f64, pub to: f64, pub most: f64 }
#[derive(Clone, Debug)]
pub struct Copy { pub from: f64, pub to: f64, pub same_as: f64, pub lag: f64 }
#[derive(Clone, Debug)]
pub struct FeelBand { pub ms: f64, pub jitter: Option<f64>, pub hits: f64 }
#[derive(Clone, Debug, Default)]
pub struct Ear {
    pub bars: Vec<EarBar>, pub novelty: Vec<f64>, pub novelty2: Option<Vec<f64>>, pub novelty8: Option<Vec<f64>>,
    pub still: Vec<Still>, pub copies: Vec<Copy>, pub feel: Option<Vec<FeelBand>>,
    /// The tool's whole answer (the vibe read goes through it).
    pub raw: Value,
}
impl Ear {
    pub fn from_value(v: &Value) -> Ear {
        let bars = v.get("bars").and_then(Value::as_array).map(|a| a.iter().map(|b| EarBar {
            db: nums(b.get("db")), bright: nums(b.get("bright")), on: nums(b.get("on")), band: nums(b.get("band")), flat: fld(b, "flat"), level: fld(b, "level"), width: fld(b, "width"),
            steps: b.get("steps").and_then(Value::as_array).map(|s| s.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
        }).collect()).unwrap_or_default();
        let list = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        Ear {
            bars, novelty: nums(v.get("novelty")),
            novelty2: v.get("novelty2").filter(|x| x.is_array()).map(|x| nums(Some(x))), novelty8: v.get("novelty8").filter(|x| x.is_array()).map(|x| nums(Some(x))),
            still: list("still").iter().map(|s| Still { from: fld(s, "fromBar"), to: fld(s, "toBar"), most: fld(s, "most") }).collect(),
            copies: list("copies").iter().map(|s| Copy { from: fld(s, "fromBar"), to: fld(s, "toBar"), same_as: fld(s, "sameAsBar"), lag: fld(s, "lag") }).collect(),
            feel: v.get("feel").and_then(Value::as_array).map(|a| a.iter().map(|f| FeelBand { ms: fld(f, "ms"), jitter: f.get("jitter").and_then(Value::as_f64), hits: fld(f, "hits") }).collect()),
            raw: v.clone(),
        }
    }
    /// The ear has the vibe read's space part.
    pub fn has_space(&self) -> bool { self.raw.get("space").is_some_and(|s| !s.is_null()) }
}

#[derive(Clone, Debug)]
pub struct Note { pub pitch: f64, pub at: f64, pub length: f64 }
#[derive(Clone, Debug)]
pub struct DrumFeel { pub ms: f64, pub spread: f64, pub hits: f64 }
#[derive(Clone, Debug)]
pub struct MusicSection { pub label: String, pub from: f64, pub to: f64 }
#[derive(Clone, Debug)]
pub struct Music {
    pub seconds: f64, pub bpm: f64, pub first_bar_at: f64, pub chords: Vec<String>, pub sections: Vec<MusicSection>, pub key: Vec<String>,
    pub swing: Option<f64>, pub ear: Ear, pub top: Option<Vec<Note>>, pub feel: Option<Vec<DrumFeel>>,
    pub raw: Value,
}
impl Music {
    pub fn from_value(v: &Value) -> Music {
        Music {
            seconds: fld(v, "seconds"), bpm: fld(v, "bpm"), first_bar_at: fld(v, "firstBarAt"),
            chords: v.get("chords").and_then(Value::as_array).map(|a| a.iter().map(|c| c.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
            sections: v.get("sections").and_then(Value::as_array).map(|a| a.iter().map(|s| MusicSection { label: s.get("label").and_then(Value::as_str).unwrap_or("").to_string(), from: fld(s, "fromBar"), to: fld(s, "toBar") }).collect()).unwrap_or_default(),
            key: v.get("key").and_then(Value::as_array).map(|a| a.iter().map(|k| k.get("key").and_then(Value::as_str).unwrap_or("").to_string()).collect()).unwrap_or_default(),
            swing: v.get("swingPercent").and_then(Value::as_f64),
            ear: Ear::from_value(v.get("ear").unwrap_or(&Value::Null)),
            top: v.get("top").and_then(Value::as_array).map(|a| a.iter().map(|n| Note { pitch: fld(n, "pitch"), at: fld(n, "at"), length: fld(n, "length") }).collect()),
            feel: v.get("feel").and_then(Value::as_object).map(|m| m.values().map(|d| DrumFeel { ms: fld(d, "ms"), spread: fld(d, "spread"), hits: fld(d, "hits") }).collect()),
            raw: v.clone(),
        }
    }
}

// ---------- a song as heard ----------

#[derive(Clone, Debug)]
pub struct Sec { pub name: String, pub from: f64, pub to: f64 }
#[derive(Clone, Debug)]
pub struct Repeat { pub track: String, pub from: f64, pub to: f64, pub what: String }
#[derive(Clone, Debug)]
pub struct TrackFeel { pub name: String, pub ms: Option<f64>, pub vel_spread: Option<f64>, pub notes: f64 }
#[derive(Clone, Debug)]
pub struct Register { pub section: String, pub octave: f64, pub tracks: Vec<String> }
#[derive(Clone, Debug)]
pub struct Heard {
    pub name: String, pub project_kind: bool, pub bpm: f64, pub ear: Ear, pub sections: Vec<Sec>, pub chords: Vec<String>, pub swing: Option<f64>, pub pitched: bool,
    pub playing: Option<Vec<Vec<String>>>, pub repeats: Option<Vec<Repeat>>, pub project: Option<String>, pub drum_track: Option<String>,
    pub top: Option<Vec<Note>>, pub drum_feel: Option<Vec<DrumFeel>>, pub tracks: Option<Vec<TrackFeel>>, pub register: Option<Vec<Register>>,
    pub tonic: Option<f64>, pub audio_parts: bool, pub vibe: Option<crate::vibe::Vibe>,
}

pub const PCS: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
pub fn pc_index(c: &str) -> Option<usize> { let t = c.strip_suffix('m').unwrap_or(c); PCS.iter().position(|x| *x == t) }
pub fn tonic_of(key: Option<&str>) -> Option<f64> { let k = key?; if k.is_empty() { return None; } pc_index(k).map(|i| i as f64) }

/// A file's sections as heard: cuts where the ear's novelty peaks, music's own only when the ear finds fewer.
pub fn sections_of(m: &Music) -> Vec<Sec> {
    let n = m.ear.novelty.len();
    let scales: Vec<&Vec<f64>> = [m.ear.novelty2.as_ref(), Some(&m.ear.novelty), m.ear.novelty8.as_ref()].into_iter().flatten().filter(|v| v.len() == n).collect();
    let norm: Vec<Vec<f64>> = scales.iter().map(|v| {
        let pos: Vec<f64> = v.iter().copied().filter(|x| *x > 0.0).collect();
        let mu = { let m = mean(&pos); if m == 0.0 || m.is_nan() { 1.0 } else { m } };
        v.iter().map(|x| x / mu).collect()
    }).collect();
    let nov: Vec<f64> = (0..n).map(|i| mean(&norm.iter().map(|v| v[i]).collect::<Vec<_>>())).collect();
    let v: Vec<f64> = nov.iter().copied().filter(|x| *x > 0.0).collect();
    let mu = mean(&v);
    let sd = mean(&v.iter().map(|x| (x - mu).powi(2)).collect::<Vec<_>>()).sqrt();
    let mut peaks: Vec<(usize, f64)> = nov.iter().enumerate().filter(|(i, x)| **x >= mu + 0.5 * sd && nov[i.saturating_sub(2)..(i + 3).min(n)].iter().all(|y| *y <= **x))
        .map(|(i, x)| {
            let g = [i as i64 - 1, i as i64 + 1].into_iter().find(|k| *k >= 0 && (*k as usize) < n && k % 4 == 0 && nov[*k as usize] >= 0.75 * x);
            (if i % 4 == 0 || g.is_none() { i } else { g.unwrap() as usize }, *x)
        }).collect();
    peaks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut cuts: Vec<usize> = vec![];
    for p in &peaks { if p.0 >= 2 && p.0 + 2 <= n && cuts.iter().all(|c| (*c as i64 - p.0 as i64).abs() >= 4) { cuts.push(p.0); } }
    cuts.sort_unstable();
    if cuts.len() < 2 && m.sections.len() > cuts.len() + 1 {
        return m.sections.iter().enumerate().map(|(i, s)| {
            let before = m.sections[..i].iter().filter(|x| x.label == s.label).count();
            let upto = m.sections[..=i].iter().filter(|x| x.label == s.label).count();
            Sec { name: format!("{}{}", s.label, if before > 0 { upto.to_string() } else { String::new() }), from: s.from, to: s.to }
        }).collect();
    }
    let at: Vec<usize> = std::iter::once(0).chain(cuts.iter().copied()).collect();
    at.iter().enumerate().map(|(k, c)| Sec { name: format!("part {}", k + 1), from: (*c + 1) as f64, to: if k + 1 < at.len() { at[k + 1] as f64 } else { n as f64 } }).collect()
}

/// A file heard: music's bars, sections from the ear.
pub fn heard_file(name: &str, m: &Music) -> Heard {
    let loud_chords = m.chords.iter().filter(|c| *c != "N").count() as f64;
    Heard {
        vibe: if m.ear.has_space() { crate::vibe::vibe_of(m) } else { None },
        name: name.to_string(), project_kind: false, bpm: m.bpm, ear: m.ear.clone(), chords: m.chords.clone(), swing: m.swing,
        pitched: mean(&m.ear.bars.iter().map(|b| b.flat).collect::<Vec<_>>()) < 0.25 && loud_chords > m.chords.len() as f64 / 2.0,
        sections: sections_of(m), top: m.top.clone(), drum_feel: m.feel.clone(), tonic: tonic_of(m.key.first().map(String::as_str)),
        playing: None, repeats: None, project: None, drum_track: None, tracks: None, register: None, audio_parts: false,
    }
}

// ---------- transitions and ear candy ----------

#[derive(Clone, Debug)]
pub struct Change { pub bar: f64, pub name: String, pub fill: bool, pub riser: bool, pub gap: bool, pub impact: bool, pub reverse: bool }
pub const KINDS: [&str; 5] = ["fill", "riser", "gap", "impact", "reverse"];
impl Change {
    fn kind(&self, k: &str) -> bool { match k { "fill" => self.fill, "riser" => self.riser, "gap" => self.gap, "impact" => self.impact, _ => self.reverse } }
}
fn count(x: &str, a: usize, z: usize) -> f64 { x.chars().skip(a).take(z.saturating_sub(a)).filter(|c| *c != '.').count() as f64 }
fn bdb(x: f64) -> f64 { 10.0 * x.max(0.1).log10() }
fn max_of(v: impl Iterator<Item = f64>) -> f64 { v.fold(f64::NEG_INFINITY, |a, b| if b > a || b.is_nan() { b } else { a }) }

pub fn transitions(h: &Heard) -> Vec<Change> {
    let b = &h.ear.bars;
    let mut out = vec![];
    for s in 1..h.sections.len() {
        let i = h.sections[s].from as i64 - 1;
        let p = i - 1;
        if p < 1 || i as usize >= b.len() { continue; }
        let (i, p) = (i as usize, p as usize);
        let sec = &h.sections[s - 1];
        let n_usual = (sec.to - sec.from).max(0.0) as usize;
        let usual_idx: Vec<usize> = (0..n_usual).map(|k| sec.from as usize - 1 + k).filter(|k| *k < p && b[*k].level > -60.0).collect();
        let u_bars: Vec<&EarBar> = if usual_idx.len() >= 2 { usual_idx.iter().map(|k| &b[*k]).collect() } else { b.iter().filter(|x| x.level > -60.0).collect() };
        let before = &b[p];
        let after = &b[i];
        if before.level < -60.0 && after.level < -60.0 { continue; }
        let u = |get: &dyn Fn(&EarBar) -> f64| median(&u_bars.iter().map(|x| get(x)).collect::<Vec<_>>());
        let mid = |x: &EarBar| count(&x.steps[1], 8, 16);
        let all = |x: &EarBar| x.steps.iter().map(|s| count(s, 8, 16)).sum::<f64>();
        let fill = before.level > -50.0 && (mid(before) >= u(&mid) + 3.0 || all(before) >= u(&all) + 5.0);
        let two: Vec<(f64, f64)> = b[p - 1].bright.iter().enumerate().map(|(k, x)| (bdb(*x), b[p - 1].db[k])).chain(before.bright.iter().enumerate().map(|(k, x)| (bdb(*x), before.db[k]))).collect();
        let loud = max_of(two.iter().map(|x| x.1));
        let q = |k: usize| -> Vec<f64> { [0usize, 8, 16, 24].iter().map(|a| {
            let v: Vec<f64> = two.iter().skip(*a).take(8).filter(|d| d.1 > loud - 30.0).map(|x| if k == 0 { x.0 } else { x.1 }).collect();
            if v.is_empty() { f64::NAN } else { mean(&v) }
        }).collect() };
        let climbs = |v: &[f64], least: f64| v.iter().all(|x| x.is_finite()) && v[3] - v[0] >= least && v.iter().enumerate().all(|(k, x)| k == 0 || x - v[k - 1] >= 0.15 * (v[3] - v[0]));
        let (bq, dq) = (q(0), q(1));
        let dens4: Vec<f64> = [p as i64 - 3, p as i64 - 2, p as i64 - 1, p as i64].iter().map(|k| if *k >= 0 { b[*k as usize].steps.iter().map(|x| count(x, 0, 16)).sum::<f64>() } else { f64::NAN }).collect();
        let riser = climbs(&bq, 6.0) || (climbs(&dq, 4.0) && before.flat >= 1.3 * u(&|x| x.flat)) || (climbs(&dens4, 6.0) && dens4[3] >= 1.5 * dens4[0]);
        let last_beat = |x: &EarBar| max_of(x.db.iter().skip(12).take(4).copied());
        let gap = last_beat(before) <= u(&last_beat) - 10.0 || (before.level <= u(&|x| x.level) - 6.0 && after.level >= before.level + 3.0) || before.band[0] <= u(&|x| x.band[0]) - 12.0;
        let down = |x: &EarBar| x.db[0] - x.level;
        let next: Vec<&EarBar> = b.iter().skip(i + 1).take(3).filter(|x| x.level > -60.0).collect();
        let impact = down(after) >= 4.0 && down(after) >= u(&down) + 3.0 && after.db[0] >= before.db[15] + 3.0 && (next.is_empty() || after.db[0] >= median(&next.iter().map(|x| x.db[0]).collect::<Vec<_>>()) + 3.0);
        let rb: Vec<f64> = before.bright.iter().skip(12).take(4).copied().collect();
        let reverse = rb[3] >= rb[0] + 20.0 && rb[3] >= 2.0 * u(&|x| max_of(x.bright.iter().copied())) && after.bright[0] <= rb[3] / 2.0 && !riser;
        out.push(Change { bar: (i + 1) as f64, name: h.sections[s].name.clone(), fill, riser, gap, impact, reverse });
    }
    out
}
fn what(c: &Change) -> Vec<String> {
    KINDS.iter().filter(|k| c.kind(k)).map(|k| match *k { "gap" => "a gap".to_string(), "impact" => "an impact".to_string(), k => format!("a {k}") }).collect()
}
pub fn change_kinds(c: &Change) -> usize { what(c).len() }
pub fn change_text(c: &Change) -> String { let w = what(c); if w.is_empty() { "nothing".into() } else { w.join(" and ") } }

pub struct TransitionSummary { pub changes: usize, pub nothing: usize, pub share: Vec<(&'static str, f64)>, pub lines: Vec<String> }
impl TransitionSummary {
    pub fn to_j(&self) -> J {
        obj(vec![("changes", n(self.changes as f64)), ("nothing", n(self.nothing as f64)), ("share", J::Obj(self.share.iter().map(|(k, v)| (k.to_string(), n(*v))).collect())), ("lines", arr(self.lines.iter().map(|l| s(l.clone())).collect()))])
    }
    pub fn share_of(&self, k: &str) -> f64 { self.share.iter().find(|x| x.0 == k).map_or(0.0, |x| x.1) }
}
pub fn transition_summary(list: &[Change]) -> TransitionSummary {
    let nn = list.len();
    let none = list.iter().filter(|c| what(c).is_empty()).count();
    let share = KINDS.iter().map(|k| (*k, if nn > 0 { r1(list.iter().filter(|c| c.kind(k)).count() as f64 / nn as f64) } else { 0.0 })).collect();
    TransitionSummary { changes: nn, nothing: none, share, lines: list.iter().map(|c| format!("bar {} ({}): {}", js(c.bar), c.name, change_text(c))).collect() }
}

// ---------- monotony and surprise ----------

pub struct Monotony { pub still_runs: Vec<Still>, pub copies: Vec<Copy>, pub repeats: Vec<Repeat>, pub copied_share: f64, pub longest_still: f64, pub surprises: Vec<f64>, pub lines: Vec<String> }
impl Monotony {
    pub fn to_j(&self) -> J {
        obj(vec![
            ("stillRuns", arr(self.still_runs.iter().map(|x| obj(vec![("fromBar", n(x.from)), ("toBar", n(x.to)), ("most", n(x.most))])).collect())),
            ("copies", arr(self.copies.iter().map(|c| obj(vec![("fromBar", n(c.from)), ("toBar", n(c.to)), ("sameAsBar", n(c.same_as)), ("lag", n(c.lag))])).collect())),
            ("repeats", arr(self.repeats.iter().map(|r| obj(vec![("track", s(r.track.clone())), ("fromBar", n(r.from)), ("toBar", n(r.to)), ("what", s(r.what.clone()))])).collect())),
            ("copiedShare", n(self.copied_share)), ("longestStill", n(self.longest_still)), ("surprises", arr(self.surprises.iter().map(|x| n(*x)).collect())),
        ])
    }
}
pub fn monotony(h: &Heard) -> Monotony {
    let e = &h.ear;
    let nb = e.bars.len();
    let still: Vec<Still> = e.still.iter().filter(|s| s.to - s.from + 1.0 >= 16.0).cloned().collect();
    let copies: Vec<Copy> = e.copies.iter().filter(|c| c.to - c.from + 1.0 >= 4.0).cloned().collect();
    let mut copied: Vec<f64> = vec![];
    for c in &copies { let mut b = c.from; while b <= c.to { if !copied.contains(&b) { copied.push(b); } b += 1.0; } }
    let mut peaks: Vec<(f64, f64)> = vec![];
    for (i, v) in e.novelty.iter().enumerate() {
        let prev = if i > 0 { e.novelty[i - 1] } else { 0.0 };
        let next = e.novelty.get(i + 1).copied().unwrap_or(0.0);
        if *v > 0.04 && *v >= prev && *v >= next { peaks.push(((i + 1) as f64, *v)); }
    }
    let mut lines = vec![];
    for s in &still { lines.push(format!("{} ({} bars): nothing changes you'd hear", bars(s.from, s.to), js(s.to - s.from + 1.0))); }
    for c in &copies {
        lines.push(if c.lag == 1.0 { format!("{} repeat bar {} exactly", bars(c.from, c.to), js(c.same_as)) } else { format!("{} are an exact copy of {}", bars(c.from, c.to), bars(c.same_as, c.same_as + c.to - c.from)) });
    }
    let repeats = h.repeats.clone().unwrap_or_default();
    let mut by_track: Vec<(String, Vec<String>)> = vec![];
    for r in &repeats {
        let what = r.what.strip_suffix(" with no change").unwrap_or(&r.what);
        let line = format!("{} ({})", bars(r.from, r.to), what);
        match by_track.iter_mut().find(|x| x.0 == r.track) { Some(x) => x.1.push(line), None => by_track.push((r.track.clone(), vec![line])) }
    }
    for (t, list) in &by_track { lines.push(format!("{t} repeats with no change: {}", list.join(", "))); }
    peaks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut surprises: Vec<f64> = peaks.iter().take(6).map(|x| x.0).collect();
    surprises.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    Monotony {
        copied_share: if nb > 0 { r1(copied.len() as f64 / nb as f64) } else { 0.0 },
        longest_still: max_of(e.still.iter().map(|s| s.to - s.from + 1.0).chain(std::iter::once(0.0))),
        still_runs: still, copies, repeats, surprises, lines,
    }
}

// ---------- listening notes ----------

fn main_chord(chords: &[String]) -> String {
    let mut c: Vec<(String, usize)> = vec![];
    for x in chords { if x != "N" { match c.iter_mut().find(|y| y.0 == *x) { Some(y) => y.1 += 1, None => c.push((x.clone(), 1)) } } }
    c.sort_by(|a, b| b.1.cmp(&a.1)); // (stable: the first to reach the count stays first)
    match c.first() { Some((best, k)) if *k as f64 >= chords.len() as f64 / 2.0 => best.clone(), _ => String::new() }
}
const BAND: [&str; 3] = ["low end", "mids", "top"];

struct Cur { level: f64, bright: f64, width: f64, band: Vec<f64>, dens: Vec<f64>, tracks: Vec<String>, chords: String }
fn uniq(v: impl Iterator<Item = String>) -> Vec<String> { let mut o: Vec<String> = vec![]; for x in v { if !o.contains(&x) { o.push(x); } } o }

pub fn listen(h: &Heard, every: f64) -> Vec<String> {
    let b = &h.ear.bars;
    let mut out = vec![];
    let changes: Vec<Change> = transitions(h);
    let section_at: Vec<(f64, &str)> = h.sections.iter().map(|s| (s.from, s.name.as_str())).collect();
    let section_get = |bar: f64| section_at.iter().rev().find(|x| x.0 == bar).map(|x| x.1); // (a Map keeps the last)
    let mut prev: Option<Cur> = None;
    let nb = b.len();
    let every_u = if every.is_finite() && every >= 1.0 { every as usize } else { 8 };
    let mut a = 0usize;
    while a < nb {
        let z = nb.min(a + every_u);
        let w: Vec<&EarBar> = b[a..z].iter().filter(|x| x.level > -70.0).collect();
        let mut words: Vec<String> = vec![];
        for bb in (a + 1)..=z {
            if let Some(name) = section_get(bb as f64) {
                let c = changes.iter().rev().find(|c| c.bar == bb as f64);
                words.push(format!("{}{}{}", if bb == 1 { String::new() } else { format!("at {bb} ") }, name, c.map_or(String::new(), |c| format!(": {} at the change", change_text(c)))));
            }
        }
        let label = bars((a + 1) as f64, z as f64).replacen("bars ", "", 1).replacen("bar ", "", 1);
        if w.is_empty() {
            out.push(format!("{} silence{}", pad_end(&label, 8), if words.is_empty() { String::new() } else { format!(" · {}", words.join(" · ")) }));
            prev = None;
            a += every_u;
            continue;
        }
        let cur = Cur {
            level: 10.0 * mean(&w.iter().map(|x| pw10(x.level / 10.0)).collect::<Vec<_>>()).log10(),
            bright: mean(&w.iter().map(|x| mean(&x.bright)).collect::<Vec<_>>()), width: mean(&w.iter().map(|x| x.width).collect::<Vec<_>>()),
            band: (0..3).map(|k| 10.0 * (mean(&w.iter().map(|x| pw10(x.band[k] / 10.0)).collect::<Vec<_>>()) + 1e-12).log10()).collect(),
            dens: (0..3).map(|k| mean(&w.iter().map(|x| x.on[k]).collect::<Vec<_>>())).collect(),
            tracks: uniq(h.playing.as_ref().map(|p| p.iter().skip(a).take(z - a).flatten().cloned().collect::<Vec<_>>()).unwrap_or_default().into_iter()),
            chords: main_chord(&h.chords[a.min(h.chords.len())..z.min(h.chords.len())]),
        };
        let mut moved = false;
        match &prev {
            None => {
                let who = if h.playing.is_some() { let t = cur.tracks.join(", "); if t.is_empty() { "nothing playing".to_string() } else { t } } else { let t = (0..3).filter(|k| cur.band[*k] > cur.level - 18.0).map(|k| BAND[k]).collect::<Vec<_>>().join(", "); if t.is_empty() { "quiet".to_string() } else { t } };
                words.push(format!("starts: {who}, {} dB", js(r1(cur.level))));
            }
            Some(p) => {
                if h.playing.is_some() {
                    let inn: Vec<&String> = cur.tracks.iter().filter(|t| !p.tracks.contains(t)).collect();
                    let outt: Vec<&String> = p.tracks.iter().filter(|t| !cur.tracks.contains(t)).collect();
                    if !inn.is_empty() { words.push(format!("in: {}", inn.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", "))); moved = true; }
                    if !outt.is_empty() { words.push(format!("out: {}", outt.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", "))); moved = true; }
                } else {
                    for k in 0..3 {
                        let d = cur.band[k] - p.band[k];
                        if d >= 9.0 { words.push(format!("{} comes in", BAND[k])); moved = true; } else if d <= -9.0 { words.push(format!("{} drops out", BAND[k])); moved = true; }
                    }
                    let (dn, dp) = (cur.dens[1] + cur.dens[2], p.dens[1] + p.dens[2]);
                    if dn >= dp * 1.4 + 1.0 { words.push("busier".into()); moved = true; } else if dn <= dp / 1.4 - 1.0 { words.push("sparser".into()); moved = true; }
                }
                let d = cur.level - p.level;
                if d >= 3.0 { words.push(format!("lifts {} dB", js(r1(d)))); moved = true; } else if d <= -3.0 { words.push(format!("drops {} dB", js(r1(-d)))); moved = true; }
                let db = cur.bright - p.bright;
                if db >= 3.0 { words.push("brighter".into()); moved = true; } else if db <= -3.0 { words.push("darker".into()); moved = true; }
                let dw = cur.width - p.width;
                if dw >= 12.0 { words.push("wider".into()); moved = true; } else if dw <= -12.0 { words.push("narrower".into()); moved = true; }
                if !cur.chords.is_empty() && !p.chords.is_empty() && cur.chords != p.chords && h.pitched { words.push(format!("harmony moves to {}", cur.chords)); moved = true; }
            }
        }
        let nov = max_of(h.ear.novelty.iter().skip(a).take(z.saturating_sub(a)).copied().chain(std::iter::once(0.0)));
        if prev.is_some() && nov > 0.06 && !moved { words.push("something new".into()); moved = true; }
        let run = h.ear.still.iter().find(|r| r.from <= (a + 1) as f64 && r.to >= z as f64);
        if let (true, Some(run)) = (prev.is_some(), run.filter(|r| z as f64 - r.from + 1.0 >= 16.0)) {
            words.push(format!("nothing new for {} bars (since bar {})", js(z as f64 - run.from + 1.0), js(run.from)));
        } else if prev.is_some() && !moved && words.is_empty() { words.push("same as before".into()); }
        for c in &h.ear.copies {
            if c.from > a as f64 && c.from <= z as f64 && c.to - c.from >= 3.0 {
                words.push(if c.lag == 1.0 { format!("bars {}-{} repeat bar {} exactly", js(c.from), js(c.to), js(c.same_as)) } else { format!("bars {}-{} copy {}", js(c.from), js(c.to), bars(c.same_as, c.same_as + c.to - c.from)) });
            }
        }
        out.push(format!("{} {}", pad_end(&label, 8), words.join(" · ")));
        prev = Some(cur);
        a += every_u;
    }
    out
}

/// The song as a whole, in a line each.
pub fn overall(h: &Heard) -> Vec<String> {
    [contrast(h).map(|x| x.line), hook(h).map(|x| x.line), tension(h).map(|x| x.line), crowding(h).map(|x| x.line), Some(feel(h).line), phrases(h).map(|x| x.line), break_routine(h).map(|x| x.line), low_timing(h).map(|x| x.line)].into_iter().flatten().collect()
}

// ---------- repetitive electronic music ----------

fn phrase_start(b: &[EarBar]) -> usize { b.iter().position(|x| x.level > -60.0).unwrap_or(0) }
fn bar_change(h: &Heard, i: usize) -> Vec<String> {
    let b = &h.ear.bars;
    let mut out: Vec<String> = vec![];
    if i == 0 { return out; }
    let (a, bb) = (&b[i - 1], &b[i]);
    if a.level <= -60.0 && bb.level <= -60.0 { return out; }
    for (k, x) in bb.band.iter().enumerate() {
        let d = x - a.band[k];
        if d.abs() >= 6.0 && x.max(a.band[k]) > -60.0 { out.push(format!("{} {}", BAND[k], if d > 0.0 { "in" } else { "out" })); }
    }
    if (bdb(mean(&bb.bright)) - bdb(mean(&a.bright))).abs() >= 3.0 && !out.iter().any(|w| w.starts_with("top")) { out.push("filter".into()); }
    let diff: usize = bb.steps.iter().enumerate().map(|(k, row)| row.chars().enumerate().filter(|(s, c)| (*c == '.') != (a.steps[k].chars().nth(*s) == Some('.'))).count()).sum();
    if diff >= 4 && out.is_empty() { out.push("rhythm".into()); }
    if let Some(pl) = &h.playing {
        if let (Some(pa), Some(pb)) = (pl.get(i - 1), pl.get(i)) {
            for t in pb { if !pa.contains(t) { out.push(format!("{t} in")); } }
            for t in pa { if !pb.contains(t) { out.push(format!("{t} out")); } }
        }
    }
    uniq(out.into_iter())
}

pub struct Phrases { pub every: Option<f64>, pub on_phrase: Option<f64>, pub longest_no_change: f64, pub line: String }
pub fn phrases(h: &Heard) -> Option<Phrases> {
    let b = &h.ear.bars;
    let nb = b.len();
    let o = phrase_start(b);
    if (nb as i64 - o as i64) < 16 { return None; }
    let mut changes: Vec<(usize, Vec<String>, bool)> = vec![];
    let (mut lead, mut prev) = (0usize, false);
    for i in (o + 2)..nb {
        let w = bar_change(h, i);
        let pos = (i - o) % 8;
        if w.is_empty() { prev = false; continue; }
        if pos == 7 { lead += 1; prev = false; continue; }
        if prev { continue; }
        prev = true;
        changes.push((i + 1, w, pos % 4 == 0));
    }
    let on = changes.iter().filter(|c| c.2).count();
    let played = nb - o;
    let (mut longest, mut last) = (0usize, o);
    for c in changes.iter().map(|c| c.0 - 1).chain(std::iter::once(nb)) { longest = longest.max(c.saturating_sub(last)); last = c; }
    let every = if changes.is_empty() { None } else { Some(r1(played as f64 / changes.len() as f64)) };
    let on_share = if changes.is_empty() { None } else { Some(r1(on as f64 / changes.len() as f64)) };
    let off: Vec<String> = changes.iter().filter(|c| !c.2).take(6).map(|c| format!("{} ({})", c.0, c.1.join(", "))).collect();
    let line = if changes.is_empty() { format!("phrases: nothing changes in {played} bars") } else {
        format!("phrases: something changes every {} bars, {}% of the changes on a 4-bar line{}; longest run with no change {longest} bars{}", js(every.unwrap()), js(js_round(on_share.unwrap() * 100.0)),
            if lead > 0 { format!(", {lead} lead-in bar{} before an 8-bar line", plural(lead)) } else { String::new() },
            if off.is_empty() { String::new() } else { format!("; off the lines: bar {}", off.join(", ")) })
    };
    Some(Phrases { every, on_phrase: on_share, longest_no_change: longest as f64, line })
}

pub struct Drop { pub bar: f64, pub breakdown: (f64, f64), pub low_db: f64, pub level_db: f64, pub built: Vec<&'static str>, pub on_phrase: bool }
pub struct BreakRoutine { pub drops: Vec<Drop>, pub line: String, pub low_db: Option<f64>, pub built: Option<f64>, pub on_phrase: Option<f64> }
pub fn break_routine(h: &Heard) -> Option<BreakRoutine> {
    let b = &h.ear.bars;
    let nb = b.len();
    let o = phrase_start(b);
    let loud: Vec<&EarBar> = b.iter().filter(|x| x.level > -60.0).collect();
    if nb < 16 || loud.is_empty() { return None; }
    let low_med = median(&loud.iter().map(|x| x.band[0]).collect::<Vec<_>>());
    let down: Vec<bool> = b.iter().map(|x| x.level > -60.0 && x.band[0] <= low_med - 12.0).collect();
    let mut drops: Vec<Drop> = vec![];
    let mut i = 0;
    while i < nb {
        if !down[i] { i += 1; continue; }
        let mut j = i;
        while j < nb && down[j] { j += 1; }
        if let Some(d) = b.get(j) {
            if j - i >= 2 && d.band[0] >= low_med - 4.0 {
                let run = &b[i..j];
                let tail = &b[i.max(j.saturating_sub(4))..j];
                let half = 1.max(tail.len() / 2);
                let (first, last) = (&tail[..half], &tail[tail.len() - half..]);
                let mut built: Vec<&'static str> = vec![];
                if tail.len() >= 2 {
                    let br = |bs: &[EarBar]| mean(&bs.iter().map(|x| bdb(mean(&x.bright))).collect::<Vec<_>>());
                    if br(last) - br(first) >= 3.0 { built.push("brighter"); }
                    let fl = |bs: &[EarBar]| mean(&bs.iter().map(|x| x.flat).collect::<Vec<_>>());
                    if fl(last) >= 1.3 * fl(first) && fl(last) > 0.0 { built.push("noisier"); }
                    let hits = |bs: &[EarBar]| mean(&bs.iter().map(|x| x.on[0] + x.on[1] + x.on[2]).collect::<Vec<_>>());
                    if hits(last) >= 1.5 * hits(first) && hits(last) - hits(first) >= 1.0 { built.push("busier"); }
                    let lv = |bs: &[EarBar]| mean(&bs.iter().map(|x| x.level).collect::<Vec<_>>());
                    if lv(last) - lv(first) >= 3.0 { built.push("louder"); }
                }
                drops.push(Drop { bar: (j + 1) as f64, breakdown: ((i + 1) as f64, j as f64), low_db: r1(d.band[0] - median(&run.iter().map(|x| x.band[0]).collect::<Vec<_>>())), level_db: r1(d.level - median(&run.iter().map(|x| x.level).collect::<Vec<_>>())), built,
                    on_phrase: (j as i64 - o as i64) % 8 == 0 });
            }
        }
        i = j;
    }
    let line = if !drops.is_empty() {
        format!("drops: {}", drops.iter().map(|x| format!("bar {} (breakdown {}; low end back +{} dB, the whole {}{} dB; {}{})", js(x.bar), bars(x.breakdown.0, x.breakdown.1), js(x.low_db), if x.level_db >= 0.0 { "+" } else { "" }, js(x.level_db),
            if x.built.is_empty() { "no build".to_string() } else { format!("built {}", x.built.join(", ")) }, if x.on_phrase { "" } else { ", off the 8-bar line" })).collect::<Vec<_>>().join("; "))
    } else { "drops: no breakdown and drop (the low end never leaves for 2 bars and comes back)".to_string() };
    let low_db = if drops.is_empty() { None } else { Some(median(&drops.iter().map(|x| x.low_db).collect::<Vec<_>>())) };
    let built = if drops.is_empty() { None } else { Some(r1(drops.iter().filter(|x| !x.built.is_empty()).count() as f64 / drops.len() as f64)) };
    let on_phrase = if drops.is_empty() { None } else { Some(r1(drops.iter().filter(|x| x.on_phrase).count() as f64 / drops.len() as f64)) };
    Some(BreakRoutine { drops, line, low_db, built, on_phrase })
}

pub struct LowTiming { pub low_jitter: f64, pub line: String }
pub fn low_timing(h: &Heard) -> Option<LowTiming> {
    let f = h.ear.feel.as_ref()?;
    if f.len() != 3 || f[0].jitter.is_none() || f[0].hits < 16.0 { return None; }
    let low = f[0].jitter.unwrap();
    let top = if f[2].hits >= 16.0 { f[2].jitter } else { None };
    let loose = low >= 3.0 && top.is_none_or(|t| low >= t + 1.0);
    let ahead = top.map(|_| r1(f[0].ms - f[2].ms));
    Some(LowTiming { low_jitter: low, line: format!("low end timing: wanders {} ms from bar to bar{}{}{}", js(low), top.map_or(String::new(), |t| format!(" (the top {} ms)", js(t))),
        match ahead { Some(a) if a.abs() >= 4.0 => format!(", {} ms {} the top", js(a.abs()), if a > 0.0 { "behind" } else { "ahead of" }), _ => String::new() },
        if loose { ": loose, quantize the kick and bass (togeda quantize, or quantize-audio)" } else { "" }) })
}

// ---------- more of the ear ----------

fn level_of(bs: &[&EarBar]) -> f64 { if bs.is_empty() { -80.0 } else { 10.0 * (mean(&bs.iter().map(|b| pw10(b.level / 10.0)).collect::<Vec<_>>()) + 1e-12).log10() } }
fn section_bars<'a>(h: &'a Heard, s: &Sec) -> Vec<&'a EarBar> { h.ear.bars.iter().skip((s.from as usize).saturating_sub(1)).take((s.to - s.from + 1.0).max(0.0) as usize).filter(|b| b.level > -60.0).collect() }

pub struct Contrast { pub db: f64, pub busy: f64, pub width: f64, pub line: String }
pub fn contrast(h: &Heard) -> Option<Contrast> {
    let secs: Vec<(&Sec, Vec<&EarBar>)> = h.sections.iter().map(|s| (s, section_bars(h, s))).filter(|x| x.1.len() >= 2).collect();
    if secs.len() < 2 { return None; }
    let inner: &[(&Sec, Vec<&EarBar>)] = if secs.len() >= 4 { &secs[1..secs.len() - 1] } else { &secs };
    struct St { db: f64, busy: f64, bright: f64, width: f64 }
    let stat = |b: &[&EarBar]| St { db: level_of(b), busy: mean(&b.iter().map(|x| x.on[0] + x.on[1] + x.on[2]).collect::<Vec<_>>()), bright: mean(&b.iter().map(|x| mean(&x.bright)).collect::<Vec<_>>()), width: mean(&b.iter().map(|x| x.width).collect::<Vec<_>>()) };
    let mut ranked: Vec<(&Sec, St)> = inner.iter().map(|x| (x.0, stat(&x.1))).collect();
    ranked.sort_by(|a, b| b.1.db.partial_cmp(&a.1.db).unwrap_or(std::cmp::Ordering::Equal));
    let (hi, lo) = (&ranked[0], &ranked[ranked.len() - 1]);
    let (db, busy, bright, width) = (r1(hi.1.db - lo.1.db), r1(hi.1.busy - lo.1.busy), r1(hi.1.bright - lo.1.bright), r1(hi.1.width - lo.1.width));
    let mut parts: Vec<String> = vec![];
    if db >= 1.0 { parts.push(format!("{} dB louder", js(db))); }
    if busy.abs() >= 1.0 { parts.push(format!("{} hits a second {}", js(busy.abs()), if busy > 0.0 { "busier" } else { "sparser" })); }
    if bright.abs() >= 1.0 { parts.push(format!("{} points {}", js(bright.abs()), if bright > 0.0 { "brighter" } else { "darker" })); }
    if width.abs() >= 8.0 { parts.push(format!("{} points {}", js(width.abs()), if width > 0.0 { "wider" } else { "narrower" })); }
    let same = std::ptr::eq(hi, lo);
    Some(Contrast { db, busy, width, line: if !parts.is_empty() && !same { format!("contrast: {} is {} than {}", hi.0.name, parts.join(", "), lo.0.name) } else { "contrast: little between the sections (loudness, density, top and width within a step)".into() } })
}

pub struct Hook { pub range: f64, pub steps: f64, pub comes_back: f64, pub notes_per_bar: f64, pub line: String }
pub fn hook(h: &Heard) -> Option<Hook> {
    let t: Vec<&Note> = h.top.as_ref().map(|t| t.iter().filter(|n| n.pitch > 0.0).collect()).unwrap_or_default();
    if !h.pitched || t.len() < 16 { return None; }
    let ps: Vec<f64> = t.iter().map(|n| n.pitch).collect();
    let iv: Vec<f64> = ps.iter().skip(1).enumerate().map(|(i, p)| (p - ps[i]).abs()).collect();
    let n_bars = 1.0f64.max((max_of(t.iter().map(|n| n.at + n.length)) / 4.0).ceil()) as usize;
    let phrase = |b: usize| -> Vec<f64> { t.iter().filter(|n| n.at >= (b * 4) as f64 && n.at < ((b + 1) * 4) as f64).map(|n| ((n.pitch % 12.0) + 12.0) % 12.0).collect() };
    let alike = |x: &[f64], y: &[f64]| -> bool {
        if x.len() < 3 || y.len() < 3 { return false; }
        let mut ys = y.to_vec();
        let mut k = 0usize;
        for p in x { if let Some(i) = ys.iter().position(|q| q == p) { k += 1; ys.remove(i); } }
        k as f64 / x.len().max(y.len()) as f64 >= 2.0 / 3.0
    };
    let (mut back, mut counted) = (0usize, 0usize);
    let all: Vec<Vec<f64>> = (0..n_bars).map(phrase).collect();
    for b in 0..n_bars {
        if all[b].len() < 3 { continue; }
        counted += 1;
        if all[..b].iter().any(|p| alike(&all[b], p)) { back += 1; }
    }
    let range = js_round(quant(&ps, 0.9) - quant(&ps, 0.1));
    let denom = 1.0f64.max(iv.len() as f64);
    let steps = r1(iv.iter().filter(|x| **x <= 2.0).count() as f64 / denom);
    let leaps = r1(iv.iter().filter(|x| **x >= 5.0).count() as f64 / denom);
    let offbeat = r1(t.iter().filter(|n| (n.at * 2.0 - js_round(n.at * 2.0)).abs() > 0.01).count() as f64 / t.len() as f64);
    let comes_back = r1(back as f64 / 1.0f64.max(counted as f64));
    let npb = r1(t.len() as f64 / n_bars as f64);
    Some(Hook { range, steps, comes_back, notes_per_bar: npb, line: format!("hook: the top line spans {} semitones, {}% steps and {}% leaps, {} notes a bar ({}% off the 8ths); {}% of its bars repeat an earlier bar's phrase",
        js(range), js(js_round(steps * 100.0)), js(js_round(leaps * 100.0)), js(npb), js(js_round(offbeat * 100.0)), js(js_round(comes_back * 100.0))) })
}

pub struct Tension { pub peaks: usize, pub built: Option<f64>, pub released: Option<f64>, pub line: String }
pub fn tension(h: &Heard) -> Option<Tension> {
    let b = &h.ear.bars;
    let nb = b.len();
    if nb < 16 { return None; }
    let tonic = h.tonic.unwrap_or(0.0);
    let fifth = |pc: f64| { let k = ((pc - tonic) * 7.0) % 12.0; let d = ((k % 12.0) + 12.0) % 12.0; d.min(12.0 - d) / 6.0 };
    let harm: Vec<f64> = h.chords.iter().take(nb).map(|c| match pc_index(c) { Some(i) if h.tonic.is_some() => fifth(i as f64), _ => 0.0 }).collect();
    let lv: Vec<f64> = b.iter().map(|x| x.level).collect();
    let dn: Vec<f64> = b.iter().map(|x| x.on[0] + x.on[1] + x.on[2]).collect();
    let norm = |v: &[f64]| { let (lo, hi) = (quant(v, 0.05), quant(v, 0.95)); v.iter().map(|x| ((x - lo) / (hi - lo).max(1e-9)).clamp(0.0, 1.0)).collect::<Vec<f64>>() };
    let (l, d) = (norm(&lv), norm(&dn));
    let raw: Vec<f64> = (0..nb).map(|i| 0.3 * harm.get(i).copied().unwrap_or(0.0) + 0.45 * l[i] + 0.25 * d[i]).collect();
    let curve: Vec<f64> = (0..nb).map(|i| mean(&raw[i.saturating_sub(1)..(i + 2).min(nb)])).collect();
    let cut = quant(&curve, 0.8);
    let mut peaks: Vec<usize> = vec![];
    for (i, x) in curve.iter().enumerate() {
        if *x >= cut && curve[i.saturating_sub(4)..(i + 5).min(nb)].iter().all(|y| y <= x) && peaks.iter().all(|p| (*p as i64 - i as i64).abs() >= 8) { peaks.push(i); }
    }
    let at: Vec<(usize, bool, bool)> = peaks.iter().map(|i| {
        let before = curve[i.saturating_sub(4)];
        let after = curve[(i + 1).min(nb)..(i + 5).min(nb)].iter().copied().fold(f64::INFINITY, f64::min);
        (i + 1, curve[*i] - before >= 0.12, if i + 4 < nb { curve[*i] - after >= 0.12 } else { true })
    }).collect();
    let built = if at.is_empty() { None } else { Some(r1(at.iter().filter(|p| p.1).count() as f64 / at.len() as f64)) };
    let released = if at.is_empty() { None } else { Some(r1(at.iter().filter(|p| p.2).count() as f64 / at.len() as f64)) };
    let words: Vec<String> = at.iter().map(|p| format!("bar {}{}{}", p.0, if p.1 { "" } else { " (no build before it)" }, if p.2 { "" } else { " (no release after it)" })).collect();
    Some(Tension { peaks: at.len(), built, released, line: if at.is_empty() { "tension: no clear peak (flat)".into() } else { format!("tension peaks at {}", words.join(", ")) } })
}

pub struct Crowding { pub mid_share: Option<f64>, pub line: String }
pub fn crowding(h: &Heard) -> Option<Crowding> {
    if let Some(reg) = h.register.as_ref().filter(|r| !r.is_empty()) {
        let lines = uniq(reg.iter().filter(|r| r.tracks.len() >= 3).map(|r| format!("{}: {} all in C{}-B{}", r.section, r.tracks.join(", "), js(r.octave - 2.0), js(r.octave - 2.0))));
        return Some(Crowding { mid_share: None, line: if !lines.is_empty() { format!("crowded: {}", lines.join("; ")) } else { "register: no section has three parts in one octave".into() } });
    }
    let l: Vec<&EarBar> = h.ear.bars.iter().filter(|b| b.level > -60.0).collect();
    if l.is_empty() { return None; }
    let mid = mean(&l.iter().map(|b| { let p: Vec<f64> = b.band.iter().map(|x| pw10(x / 10.0)).collect(); p[1] / (p[0] + p[1] + p[2]) }).collect::<Vec<_>>());
    Some(Crowding { mid_share: Some(r1(mid)), line: format!("register: {}% of the energy in the mids (150 Hz-4 kHz)", js(js_round(mid * 100.0))) })
}

pub struct FeelOut { pub accent_spread: Option<f64>, pub line: String }
pub fn feel(h: &Heard) -> FeelOut {
    let mut parts: Vec<String> = vec![];
    for t in h.tracks.as_ref().into_iter().flatten() {
        if let Some(ms) = t.ms.filter(|_| t.notes >= 16.0) {
            if ms.abs() >= 3.0 { parts.push(format!("{} {} ms {}", t.name, js(ms.abs()), if ms > 0.0 { "behind" } else { "ahead" })); }
            if t.vel_spread.is_some_and(|v| v < 0.05) { parts.push(format!("{}: every note the same loudness", t.name)); }
        }
    }
    if let Some(f) = h.ear.feel.as_ref().filter(|f| f.len() == 3 && h.project_kind && h.audio_parts) {
        for (k, name) in ["low end", "mids", "top"].iter().enumerate() {
            if f[k].hits >= 16.0 { let ms = r1(f[k].ms + 5.0); if ms.abs() >= 4.0 { parts.push(format!("{name} {} ms {} in the mix", js(ms.abs()), if ms > 0.0 { "behind" } else { "ahead" })); } }
        }
    }
    let spread = h.drum_feel.as_ref().map(|d| mean(&d.iter().map(|x| x.spread).collect::<Vec<_>>()));
    if spread.is_some_and(|s| s < 0.1) { parts.push("drum hits all at one loudness (machine-flat)".into()); }
    FeelOut { accent_spread: spread.map(r1), line: if !parts.is_empty() { format!("feel: {}", parts.join(", ")) } else { format!("feel: on the grid{}", spread.map_or(String::new(), |s| format!(", drum loudness varies {}%", js(js_round(s * 100.0))))) } }
}

// ---------- measures ----------

/// A song's numbers in the order they were made (a missing or NaN number is null in a profile's file).
#[derive(Clone, Debug, Default)]
pub struct Measures(pub Vec<(String, Option<f64>)>);
impl Measures {
    pub fn set(&mut self, k: &str, v: Option<f64>) { match self.0.iter_mut().find(|x| x.0 == k) { Some(x) => x.1 = v, None => self.0.push((k.to_string(), v)) } }
    /// `typeof m[k] === "number"`: a number (NaN counts), not null.
    pub fn get(&self, k: &str) -> Option<f64> { self.0.iter().find(|x| x.0 == k).and_then(|x| x.1) }
    pub fn to_j(&self) -> J { J::Obj(self.0.iter().map(|(k, v)| (k.clone(), v.map_or(J::Null, n))).collect()) }
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
}
const ARC: usize = 8;
pub fn measure(h: &Heard, bars_per_chord: Option<f64>) -> Measures {
    let b = &h.ear.bars;
    let nb = b.len();
    let loud: Vec<&EarBar> = b.iter().filter(|x| x.level > -60.0).collect();
    if nb == 0 || loud.is_empty() { return Measures::default(); }
    let top = quant(&loud.iter().map(|x| x.level).collect::<Vec<_>>(), 0.9);
    let smooth: Vec<f64> = b.iter().enumerate().map(|(i, x)| if i + 1 < nb { 10.0 * ((pw10(x.level / 10.0) + pw10(b[i + 1].level / 10.0)) / 2.0).log10() } else { x.level }).collect();
    let full_at = smooth.iter().position(|x| *x >= top - 1.5);
    let arc = |get: &dyn Fn(&EarBar) -> f64| -> Vec<f64> { (0..ARC).map(|k| { let a = (k * nb) / ARC; let z = (a + 1).max(((k + 1) * nb) / ARC); mean(&b[a.min(nb)..z.min(nb)].iter().map(get).collect::<Vec<_>>()) }).collect() };
    let lev = arc(&|x| x.level);
    let lev_top = max_of(lev.iter().copied());
    let low_med = median(&loud.iter().map(|x| x.band[0]).collect::<Vec<_>>());
    let breaks = b.iter().filter(|x| x.level > -60.0 && x.level <= top - 6.0).count();
    let drops = b.iter().filter(|x| x.level > top - 6.0 && x.band[0] <= low_med - 12.0).count();
    let m = monotony(h);
    let t = transition_summary(&transitions(h));
    let secs: Vec<f64> = h.sections.iter().map(|s| s.to - s.from + 1.0).collect();
    let mut out = Measures::default();
    let o = |v: f64| Some(v);
    out.set("sections", o(h.sections.len() as f64));
    out.set("introBars", secs.first().copied());
    out.set("sectionBars", if secs.is_empty() { None } else { Some(median(&secs)) });
    out.set("bars", o(nb as f64));
    out.set("fullEnergyBar", full_at.map(|x| (x + 1) as f64));
    out.set("barsPerChord", bars_per_chord);
    out.set("busyLow", o(r1(median(&loud.iter().map(|x| x.on[0]).collect::<Vec<_>>()))));
    out.set("busyMid", o(r1(median(&loud.iter().map(|x| x.on[1]).collect::<Vec<_>>()))));
    out.set("busyHigh", o(r1(median(&loud.iter().map(|x| x.on[2]).collect::<Vec<_>>()))));
    out.set("swing", h.swing);
    out.set("breakShare", o(r1(breaks as f64 / nb as f64)));
    out.set("dropoutShare", o(r1(drops as f64 / nb as f64)));
    out.set("longestStill", o(m.longest_still));
    out.set("copiedShare", o(m.copied_share));
    out.set("changesWithNothing", if t.changes > 0 { o(r1(t.nothing as f64 / t.changes as f64)) } else { None });
    for k in KINDS { out.set(&format!("{k}Share"), if t.changes > 0 { o(t.share_of(k)) } else { None }); }
    let (c, hk, tn, cr, fl) = (contrast(h), hook(h), tension(h), crowding(h), feel(h));
    out.set("contrastDb", c.as_ref().map(|x| x.db));
    out.set("contrastBusy", c.as_ref().map(|x| x.busy));
    out.set("contrastWidth", c.as_ref().map(|x| x.width));
    out.set("hookRange", hk.as_ref().map(|x| x.range));
    out.set("hookSteps", hk.as_ref().map(|x| x.steps));
    out.set("hookRepeat", hk.as_ref().map(|x| x.comes_back));
    out.set("hookNotes", hk.as_ref().map(|x| x.notes_per_bar));
    out.set("tensionPeaks", tn.as_ref().map(|x| x.peaks as f64));
    out.set("tensionBuilt", tn.as_ref().and_then(|x| x.built));
    out.set("tensionReleased", tn.as_ref().and_then(|x| x.released));
    out.set("midShare", cr.as_ref().and_then(|x| x.mid_share));
    out.set("accentSpread", fl.accent_spread);
    let (ph, br, lt) = (phrases(h), break_routine(h), low_timing(h));
    out.set("changeEvery", ph.as_ref().and_then(|x| x.every));
    out.set("onPhrase", ph.as_ref().and_then(|x| x.on_phrase));
    out.set("longestNoChange", ph.as_ref().map(|x| x.longest_no_change));
    out.set("drops", br.as_ref().map(|x| x.drops.len() as f64));
    out.set("dropLowDb", br.as_ref().and_then(|x| x.low_db));
    out.set("dropBuilt", br.as_ref().and_then(|x| x.built));
    out.set("dropOnPhrase", br.as_ref().and_then(|x| x.on_phrase));
    out.set("lowJitterMs", lt.as_ref().map(|x| x.low_jitter));
    for (k, x) in lev.iter().enumerate() { out.set(&format!("energy{}", k + 1), o(r1(x - lev_top))); }
    for (k, x) in arc(&|x| mean(&x.bright)).iter().enumerate() { out.set(&format!("bright{}", k + 1), o(r1(*x))); }
    for (k, x) in arc(&|x| x.width).iter().enumerate() { out.set(&format!("width{}", k + 1), o(r1(*x))); }
    if let Some(v) = &h.vibe { for (k, x) in crate::vibe::vibe_measures(v) { out.set(&k, x); } }
    out
}
