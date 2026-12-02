#![allow(clippy::type_complexity, clippy::needless_range_loop, clippy::manual_range_contains, clippy::too_many_lines)]
//! The vibe read (web/scripts/headless/vibe.ts): plain DSP numbers from togeda-render's ear (space, character,
//! texture, pulse) and music (key, chords, bass), turned into a song's felt tempo, its layers, its harmony's colour,
//! the motion heard, the story over time and a line of the words Omnisphere's browser uses. Every function follows
//! its TypeScript twin step by step (JS Math.round, NaN-carrying Math.max and min) so both CLIs write the same numbers.
use crate::json::*;
use crate::spectrum::{heard_of, tilt_of, THIRD_HZ};
use crate::taste::Music;
use crate::util::js_round;
use serde_json::Value;

const SURE: f64 = 0.5;
/// Harsh as heard: 2-5 kHz's share of the loudness and its bump over the mids' line.
pub const HARSH_HEARD: f64 = 0.33;
pub const HARSH_DB: f64 = 6.0;

/// A reading and how sure it is (0-1).
pub type Sure<T> = Option<(T, f64)>;

#[derive(Clone, Debug)]
pub struct Cand { pub bpm: f64, pub score: f64, pub why: String }
#[derive(Clone, Debug)]
pub struct Tempo { pub felt: f64, pub read: f64, pub candidates: Vec<Cand>, pub sure: f64, pub drift: f64, pub unsure: bool }
#[derive(Clone, Debug)]
pub struct Space { pub decay_ms: Sure<f64>, pub predelay_ms: Sure<f64>, pub wet: Sure<f64>, pub early: Sure<f64>, pub width: Sure<Vec<f64>> }
#[derive(Clone, Debug)]
pub struct Character {
    pub attack_ms: Sure<f64>, pub sustain_ms: Sure<f64>, pub noisy: Sure<f64>, pub centroid: Sure<f64>, pub harsh: Sure<f64>, pub saturation: Sure<f64>,
    pub tilt: Sure<f64>, pub harsh_db: Sure<f64>, pub mud_db: Sure<f64>, pub heard_harsh: Sure<f64>, pub quiet_low_db: Sure<f64>, pub club_low: Sure<f64>, pub sub_db: Sure<f64>,
}
#[derive(Clone, Debug)]
pub struct Texture { pub floor_db: Sure<f64>, pub hiss: Sure<f64>, pub grit: Sure<f64>, pub field: Sure<f64> }
#[derive(Clone, Debug)]
pub struct Harmony { pub mode: Sure<String>, pub drone: Sure<String>, pub voicing: Sure<String> }
#[derive(Clone, Debug)]
pub struct Lfo { pub hz: f64, pub share: f64, pub depth_db: f64 }
#[derive(Clone, Debug)]
pub struct Motion {
    pub sweeps: Sure<f64>, pub swells: Sure<f64>, pub fades: Sure<f64>, pub width_moves: Sure<f64>, pub pan_moves: Sure<f64>, pub throws: Sure<f64>,
    pub lfo: Sure<Lfo>, pub moving: Sure<f64>, pub kind: Option<&'static str>,
}
#[derive(Clone, Debug)]
pub struct Act { pub from: f64, pub to: f64, pub level: f64 }
#[derive(Clone, Debug)]
pub struct Story {
    pub windows: usize, pub bars_per: usize, pub curves: Vec<(String, Vec<f64>)>, pub energy: Vec<f64>, pub acts: Vec<Act>, pub peak_at: f64,
    pub resolves: Sure<String>, pub returns: Sure<f64>, pub line: String, pub sure: f64,
}
#[derive(Clone, Debug, Default)]
pub struct Words { pub mood: Vec<String>, pub timbre: Vec<String>, pub genre: Vec<String> }
#[derive(Clone, Debug)]
pub struct Vibe {
    pub tempo: Tempo, pub space: Space, pub character: Character, pub layers: Vec<(String, f64)>, pub texture: Texture, pub harmony: Harmony,
    pub motion: Motion, pub story: Option<Story>, pub words: Words,
}

// ---------- JavaScript arithmetic ----------

fn r(x: f64, d: i32) -> f64 { let k = 10f64.powi(d); js_round(x * k) / k }
/// `Math.max(a, b)`: NaN wins.
fn jmax(a: f64, b: f64) -> f64 { if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b } }
fn jmin(a: f64, b: f64) -> f64 { if a.is_nan() || b.is_nan() { f64::NAN } else if a < b { a } else { b } }
fn clamp(x: f64) -> f64 { jmax(0.0, jmin(1.0, x)) }
fn ok<T>(v: T, sure: f64) -> Sure<(T)> { if sure > 0.0 { Some((v, r(clamp(sure), 2))) } else { None } }
fn sign(x: f64) -> f64 { if x.is_nan() { x } else if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 } }
fn sum(v: &[f64]) -> f64 { v.iter().fold(0.0, |a, x| a + x) }
fn mean(v: &[f64]) -> f64 { sum(v) / v.len() as f64 }
fn at(v: &[f64], i: usize) -> f64 { v.get(i).copied().unwrap_or(f64::NAN) }
/// vibe.ts `median`: the finite ones sorted, the middle one, NaN with none.
fn median(v: &[f64]) -> f64 {
    let mut s: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if s.is_empty() { f64::NAN } else { s[s.len() / 2] }
}
/// `x || 0`.
fn or0(x: f64) -> f64 { if x.is_nan() || x == 0.0 { 0.0 } else { x } }
fn vmax(v: &[f64]) -> f64 { v.iter().fold(f64::NEG_INFINITY, |a, b| jmax(a, *b)) }
fn vmin(v: &[f64]) -> f64 { v.iter().fold(f64::INFINITY, |a, b| jmin(a, *b)) }

const PCS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
fn pc_of(name: &str) -> i64 {
    // name.replace(/m$|maj7?$|7$|dim$|sus\d?$/, "") : the leftmost place where one of them runs to the end
    let b: Vec<char> = name.chars().collect();
    let mut cut = b.len();
    for p in 0..b.len() {
        let t: String = b[p..].iter().collect();
        let hit = matches!(t.as_str(), "m" | "maj" | "maj7" | "7" | "dim" | "sus") || (t.len() == 4 && t.starts_with("sus") && t.as_bytes()[3].is_ascii_digit());
        if hit { cut = p; break; }
    }
    let mut x: String = b[..cut].iter().collect();
    for (a, z) in [("Db", "C#"), ("Eb", "D#"), ("Gb", "F#"), ("Ab", "G#"), ("Bb", "A#")] { x = x.replacen(a, z, 1); }
    PCS.iter().position(|p| *p == x).map_or(-1, |i| i as i64)
}
fn note_name(hz: f64) -> String {
    let n = js_round(69.0 + 12.0 * (hz / 440.0).log2());
    format!("{}{}", PCS[(((n % 12.0) + 12.0) % 12.0) as usize], crate::taste::js((n / 12.0).floor() - 2.0))
}

// ---------- what the ear and music say ----------

struct Bar { on: Vec<f64>, band: Vec<f64>, level: f64, db: Option<Vec<f64>>, bright: Option<Vec<f64>>, width: Option<f64>, pan: Option<f64>, cen: Option<f64>, dip: Option<f64> }
struct In<'a> { m: &'a Music, bars: Vec<Bar>, ear: &'a Value, beat_conf: Option<f64>, tempos: Vec<f64>, bass: Vec<(f64, f64)> }

fn nums(v: Option<&Value>) -> Vec<f64> { v.and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default() }
fn f(v: &Value, k: &str) -> f64 { v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN) }
fn arr3(v: &Value, k: &str) -> Vec<f64> { nums(v.get(k)) }
/// A value that's a JavaScript truthy number (not 0, not missing).
fn truthy(x: Option<f64>) -> Option<f64> { x.filter(|v| *v != 0.0 && !v.is_nan()) }

impl<'a> In<'a> {
    fn new(m: &'a Music) -> In<'a> {
        let bars = m.ear.raw.get("bars").and_then(Value::as_array).map(|a| a.iter().map(|b| Bar {
            on: nums(b.get("on")), band: nums(b.get("band")), level: f(b, "level"),
            db: b.get("db").filter(|x| x.is_array()).map(|x| nums(Some(x))), bright: b.get("bright").filter(|x| x.is_array()).map(|x| nums(Some(x))),
            width: b.get("width").and_then(Value::as_f64), pan: b.get("pan").and_then(Value::as_f64), cen: b.get("cen").and_then(Value::as_f64), dip: b.get("dip").and_then(Value::as_f64),
        }).collect()).unwrap_or_default();
        let tempos = m.raw.get("tempo").and_then(Value::as_array).map(|a| a.iter().map(|t| f(t, "bpm")).collect()).unwrap_or_default();
        let bass = m.raw.get("bass").and_then(Value::as_array).map(|a| a.iter().map(|t| (f(t, "pitch"), f(t, "length"))).collect()).unwrap_or_default();
        In { m, bars, ear: &m.ear.raw, beat_conf: m.raw.get("beatConfidence").and_then(Value::as_f64), tempos, bass }
    }
    fn conf(&self) -> f64 { self.beat_conf.unwrap_or(5.0) }
    fn drift(&self) -> f64 { if self.tempos.len() > 1 { r(vmax(&self.tempos) - vmin(&self.tempos), 1) } else { 0.0 } }
}

// ---------- felt tempo ----------

fn felt_tempo(m: &In) -> Tempo {
    let read = m.m.bpm;
    let seconds = jmax(1.0, m.m.seconds);
    let hits_per_sec = or0(median(&m.bars.iter().map(|b| sum(&b.on)).collect::<Vec<_>>()));
    let low_per_sec = or0(median(&m.bars.iter().filter(|b| b.level > -60.0).map(|b| at(&b.on, 0)).collect::<Vec<_>>()));
    let chords = &m.m.chords;
    let changes = chords.iter().enumerate().filter(|(i, c)| *i > 0 && **c != chords[i - 1] && *c != "N").count() as f64;
    let chords_per_sec = changes / seconds;
    let nov = &m.m.ear.novelty;
    let mut cands: Vec<(f64, String)> = vec![];
    let set = |cands: &mut Vec<(f64, String)>, k: f64, why: &str| match cands.iter_mut().find(|c| c.0 == k) { Some(c) => c.1 = why.to_string(), None => cands.push((k, why.to_string())) };
    let curve: Vec<f64> = m.ear.get("pulseCurve").and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default();
    let curve_at = |b: f64| -> f64 { if b >= 40.0 && b <= 200.0 { curve.get(js_round(b - 40.0) as usize).copied().unwrap_or(0.0) } else { 0.0 } };
    let fam = |b: f64| jmax(0.0, curve_at(b)) + jmax(0.0, curve_at(b / 2.0)) * 0.8 + jmax(0.0, curve_at(b * 2.0)) * 0.8;
    let fam_max = (0..131).fold(1e-6, |a, i| jmax(a, fam(50.0 + i as f64)));
    let snap = |b: f64| -> f64 { for k in [0.5, 1.0, 2.0] { if (b - read * k).abs() / (read * k) < 0.03 { return r(read * k, 1); } } b };
    for i in 1..curve.len().saturating_sub(1) {
        let b = 40.0 + i as f64;
        if curve[i] > curve[i - 1] && curve[i] >= curve[i + 1] && b >= 50.0 && b <= 180.0 && fam(b) >= fam_max * 0.6 { set(&mut cands, snap(b), "the hits' own periodicity"); }
    }
    for k in [0.5, 1.0, 2.0] {
        if !cands.iter().any(|c| (c.0 - read * k).abs() < 3.0) { set(&mut cands, r(read * k, 1), if k == 1.0 { "the beat tracker's reading" } else if k < 1.0 { "half the reading" } else { "double the reading" }); }
    }
    let mut scored: Vec<Cand> = cands.into_iter().filter(|(b, _)| *b >= 40.0 && *b <= 200.0).map(|(bpm, why)| {
        let beat_sec = 60.0 / bpm;
        let bar_sec = beat_sec * 4.0;
        let hits_beat = hits_per_sec * beat_sec;
        let chords_bar = chords_per_sec * bar_sec;
        let mut score = 0.0;
        score += if hits_beat > 0.0 { jmax(0.0, 1.0 - (hits_beat / 2.0).log2().abs() / 2.0) } else { 0.0 };
        score += if chords_bar > 0.0 { 1.5 * jmax(0.0, 1.0 - 0.8 * chords_bar.log2().abs()) } else { 0.0 };
        if low_per_sec > 0.3 { score += 0.75 * (1.0 - jmin(1.0, ((low_per_sec * beat_sec) / 2.0).log2().abs() / 2.0)); }
        if nov.len() >= 16 && read > 0.0 {
            let scale = read / bpm;
            let step = jmax(1.0, js_round(4.0 / scale)) as usize;
            let denom = jmax(1.0, (nov.len() / step) as f64);
            let at_k = |k: usize| -> f64 { nov.iter().enumerate().filter(|(i, _)| i % step == k).fold(0.0, |a, (_, x)| a + x) / denom };
            let best = (0..step).fold(f64::NEG_INFINITY, |a, k| jmax(a, at_k(k)));
            let all = sum(nov) / nov.len() as f64;
            score += if all > 0.0 { jmin(1.0, jmax(0.0, best / all - 1.0)) } else { 0.0 };
        }
        score += if bpm >= 60.0 && bpm <= 110.0 { 0.5 } else if bpm < 60.0 { 0.5 * bpm / 60.0 } else { 0.5 * 110.0 / bpm };
        if !curve.is_empty() { score += 2.0 * fam(bpm) / fam_max; }
        Cand { bpm, score: r(score, 2), why }
    }).collect();
    scored.sort_by(|a, b| { let d = b.score - a.score; if d != 0.0 && !d.is_nan() { d.partial_cmp(&0.0).unwrap() } else { a.bpm.partial_cmp(&b.bpm).unwrap_or(std::cmp::Ordering::Equal) } });
    if scored.is_empty() { return Tempo { felt: 0.0, read: r(read, 1), candidates: vec![], sure: 0.0, drift: 0.0, unsure: true }; }
    let top = scored[0].clone();
    let second = scored.get(1).cloned();
    let half = if low_per_sec < 0.3 { scored.iter().find(|c| (c.bpm * 2.0 - top.bpm).abs() / top.bpm < 0.04 && c.score >= top.score * 0.85).cloned() } else { None };
    if let Some(h) = half {
        return Tempo { felt: js_round(h.bpm), read: r(read, 1), candidates: scored.iter().take(5).cloned().collect(), sure: r(jmin(1.0, m.conf() / 10.0) * 0.5, 2), drift: 0.0, unsure: true };
    }
    let tie = second.as_ref().is_some_and(|s| top.score - s.score < 0.15 && s.bpm < top.bpm);
    let felt = if tie { second.clone().unwrap() } else { top.clone() };
    let margin = second.as_ref().map_or(1.0, |s| (top.score - s.score).abs());
    let sure = jmin(1.0, m.conf() / 10.0) * jmin(1.0, margin / 0.5 + 0.2);
    if sure < 0.5 {
        let mut slow: Vec<&Cand> = scored.iter().filter(|c| c.bpm >= 50.0 && c.score >= top.score * 0.85).collect();
        slow.sort_by(|a, b| a.bpm.partial_cmp(&b.bpm).unwrap_or(std::cmp::Ordering::Equal));
        if let Some(sl) = slow.first() {
            if sl.bpm < felt.bpm {
                return Tempo { felt: js_round(sl.bpm), read: r(read, 1), candidates: scored.iter().take(5).cloned().collect(), sure: r(sure, 2), drift: m.drift(), unsure: true };
            }
        }
    }
    let drift = m.drift();
    Tempo { felt: if (felt.bpm - read).abs() < 0.5 { read } else { js_round(felt.bpm) }, read: r(read, 1), candidates: scored.iter().take(4).cloned().collect(), sure: r(sure, 2), drift, unsure: sure < 0.5 }
}

// ---------- layers ----------

fn layers_of(m: &In, t: &Tempo) -> Vec<(String, f64)> {
    let (Some(s), Some(c)) = (m.ear.get("space").filter(|x| x.is_object()), m.ear.get("character").filter(|x| x.is_object())) else { return vec![] };
    let bars: Vec<&Bar> = m.bars.iter().filter(|b| b.level > -60.0).collect();
    if bars.is_empty() { return vec![]; }
    let on: Vec<f64> = (0..3).map(|k| or0(median(&bars.iter().map(|b| at(&b.on, k)).collect::<Vec<_>>()))).collect();
    let band: Vec<f64> = (0..3).map(|k| median(&bars.iter().map(|b| at(&b.band, k)).collect::<Vec<_>>())).collect();
    let lv = median(&bars.iter().map(|b| b.level).collect::<Vec<_>>());
    let beat = t.felt / 60.0;
    let (dip, decay, flat) = (arr3(s, "dip"), arr3(s, "decay"), f(c, "flatness"));
    let kick = clamp((on[0] / beat) * 0.6) * clamp(at(&dip, 0) / 12.0) * if at(&decay, 0) > 0.0 && at(&decay, 0) < 250.0 { 1.0 } else { 0.6 };
    let perc = clamp(on[2] / (beat * 1.5)) * clamp(at(&dip, 2) / 14.0) * clamp(flat * 40.0 + 0.4);
    let bass = clamp((band[0] - band[1] + 18.0) / 12.0) * clamp(on[0] / beat + 0.3);
    let pad = clamp((12.0 - at(&dip, 1)) / 8.0) * clamp((0.05 - flat) / 0.04 + 0.3);
    let dmax = jmax(at(&decay, 1), at(&decay, 2));
    let pluck = clamp(jmax(on[1], on[2]) / beat) * clamp(jmax(at(&dip, 1), at(&dip, 2)) / 10.0) * if dmax >= 60.0 && dmax <= 500.0 { 1.0 } else { 0.4 };
    let drone = clamp((8.0 - at(&dip, 0)) / 6.0) * clamp(1.0 - on[0] / beat) * clamp(if lv > -40.0 { 1.0 } else { 0.5 });
    let mut out: Vec<(String, f64)> = [("kick", kick), ("percussion", perc), ("bass", bass), ("pad", pad), ("pluck", pluck), ("drone", drone)].into_iter()
        .map(|(k, x)| (k.to_string(), r(x, 2))).filter(|x| x.1 >= 0.5).collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    out
}

// ---------- harmony ----------

fn harmony_colour(m: &In) -> Harmony {
    let named: Vec<&String> = m.m.chords.iter().filter(|c| !c.is_empty() && *c != "N").collect();
    let mut count: Vec<(&String, usize)> = vec![];
    for c in &named { match count.iter_mut().find(|e| e.0 == *c) { Some(e) => e.1 += 1, None => count.push((c, 1)) } }
    count.sort_by(|a, b| b.1.cmp(&a.1));
    let top2: Vec<&String> = count.iter().take(2).map(|e| e.0).collect();
    let first_key = m.m.key.first().cloned().unwrap_or_default();
    let key: String = if !named.is_empty() && top2.contains(&named[0]) { named[0].clone() } else { first_key };
    let tonic = pc_of(&key);
    let minor = key.ends_with('m');
    let mut mode: Sure<String> = None;
    if tonic >= 0 && named.len() >= 8 {
        let rel = |c: &str| (((pc_of(c) - tonic) % 12) + 12) % 12;
        let is_min = |c: &str| c.ends_with('m') && !c.contains("maj");
        let has = |iv: i64, min: bool| named.iter().filter(|c| rel(c) == iv && is_min(c) == min).count() as f64 / named.len() as f64;
        let (mut name, mut ev) = (if minor { "Aeolian" } else { "Ionian" }, 0.0);
        if minor && has(5, false) > 0.05 { name = "Dorian"; ev = has(5, false); }
        else if minor && has(1, false) > 0.05 { name = "Phrygian"; ev = has(1, false); }
        else if !minor && has(10, false) > 0.05 { name = "Mixolydian"; ev = has(10, false); }
        else if !minor && has(2, false) > 0.05 { name = "Lydian"; ev = has(2, false); }
        else { ev = 0.3; }
        mode = ok(name.to_string(), jmin(1.0, named.len() as f64 / 32.0) * jmin(1.0, 0.5 + ev * 4.0) * if !m.m.key.is_empty() { 1.0 } else { 0.5 });
    }
    let mut drone: Sure<String> = None;
    if m.bass.len() >= 16 {
        let mut dur = [0.0f64; 12];
        for (p, l) in &m.bass { dur[((((p % 12.0) + 12.0) % 12.0) as usize).min(11)] += l; }
        let total = sum(&dur);
        let mx = vmax(&dur);
        let top = dur.iter().position(|x| *x == mx).unwrap_or(0);
        let share = if total != 0.0 { dur[top] / total } else { 0.0 };
        if share >= 0.45 { drone = ok(format!("{} ({}% of the bass)", PCS[top], crate::taste::js(js_round(share * 100.0))), jmin(1.0, (share - 0.35) * 3.0)); }
    }
    let voicing = m.ear.get("character").filter(|c| c.is_object()).and_then(|c| { let v = f(c, "voicing"); if v > 0.0 { ok(format!("around {}", note_name(v)), f(c, "sure") * 0.8) } else { None } });
    Harmony { mode, drone, voicing }
}

// ---------- motion ----------

fn motion_of(m: &In, bpm: f64) -> Motion {
    let bars: Vec<&Bar> = m.bars.iter().filter(|b| b.level > -60.0 && b.db.is_some() && b.bright.is_some()).collect();
    let n = bars.len();
    let per16 = |k: f64| r((k / jmax(1.0, n as f64)) * 16.0, 2);
    let sure_n = jmin(1.0, n as f64 / 32.0);
    if n < 8 { return Motion { sweeps: None, swells: None, fades: None, width_moves: None, pan_moves: None, throws: None, lfo: None, moving: None, kind: None }; }
    let l: Vec<f64> = bars.iter().map(|b| b.level).collect();
    let bb: Vec<f64> = bars.iter().map(|b| match truthy(b.cen) { Some(c) => jmax(50.0, c).log2() * 6.0, None => sum(b.bright.as_ref().unwrap()) / 16.0 }).collect();
    let w: Vec<f64> = bars.iter().map(|b| b.width.unwrap_or(0.0)).collect();
    let p: Vec<f64> = bars.iter().map(|b| b.pan.unwrap_or(0.0)).collect();
    let mut moved = vec![false; n];
    let mut runs = |v: &[f64], need: f64, okf: &dyn Fn(usize, usize) -> bool, moved: &mut Vec<bool>| -> (f64, f64) {
        let (mut up, mut down) = (0.0, 0.0);
        let mut i = 0;
        while i + 1 < n {
            let mut j = i + 1;
            let dir = sign(v[j] - v[i]);
            while j + 1 < n && j - i < 8 && sign(v[j + 1] - v[j]) == dir { j += 1; }
            if dir != 0.0 && !dir.is_nan() && (v[j] - v[i]).abs() >= need && okf(i, j) {
                if dir > 0.0 { up += 1.0 } else { down += 1.0 }
                for k in i..=j { moved[k] = true; }
                i = j;
            } else { i += 1; }
        }
        (up, down)
    };
    let lv = runs(&l, 6.0, &|_, _| true, &mut moved);
    let br = runs(&bb, 3.0, &|i, j| (l[j] - l[i]).abs() < 4.0, &mut moved);
    let (mut wm, mut pm) = (0.0, 0.0);
    for i in 2..n {
        if (w[i] - w[i - 2]).abs() >= 20.0 { wm += 1.0; moved[i] = true; }
        if (p[i] - p[i - 2]).abs() >= 15.0 { pm += 1.0; moved[i] = true; }
    }
    let modv = m.ear.get("mod").filter(|x| x.is_object());
    let beat_hz = bpm / 60.0;
    let mid_hits = or0(median(&bars.iter().map(|b| at(&b.on, 1)).collect::<Vec<_>>()));
    let on_grid = modv.is_some_and(|md| [1.0, 2.0, 4.0].iter().any(|k| (f(md, "hz") - beat_hz * k).abs() / (beat_hz * k) < 0.08));
    let lfo_ok = modv.is_some_and(|md| f(md, "strength") >= 0.7 && f(md, "depthDb") >= 6.0) && (!on_grid || mid_hits < beat_hz * 0.5);
    if lfo_ok { for x in moved.iter_mut() { *x = true; } }
    let dips: Vec<f64> = bars.iter().map(|b| match b.dip { Some(d) if d >= 0.0 => jmin(40.0, d), _ => f64::NAN }).collect();
    let md = median(&dips);
    let mut throws = 0.0;
    for (i, x) in dips.iter().enumerate() {
        let prev = if i == 0 { md } else { dips[i - 1] };
        let next = dips.get(i + 1).copied().unwrap_or(md);
        if x.is_finite() && md.is_finite() && md - x >= 6.0 && !(md - prev >= 6.0) && !(md - next >= 6.0) { throws += 1.0; moved[i] = true; }
    }
    let share = moved.iter().filter(|x| **x).count() as f64 / n as f64;
    let lfo = if lfo_ok { let md = modv.unwrap(); ok(Lfo { hz: f(md, "hz"), share: 1.0, depth_db: f(md, "depthDb") }, sure_n * jmin(1.0, f(md, "strength") / 0.6)) } else { None };
    Motion {
        sweeps: ok(per16(br.0 + br.1), sure_n), swells: ok(per16(lv.0), sure_n), fades: ok(per16(lv.1), sure_n),
        width_moves: ok(per16(wm), sure_n * 0.8), pan_moves: ok(per16(pm), sure_n * 0.8), throws: ok(per16(throws), sure_n * 0.6), lfo,
        moving: ok(r(share, 2), sure_n), kind: Some(if share < 0.1 { "static" } else if share < 0.35 { "drift" } else { "busy" }),
    }
}

// ---------- story ----------

fn story_of(m: &In) -> Option<Story> {
    let bars = &m.bars;
    if bars.len() < 24 { return None; }
    let per = if bars.len() >= 96 { 8 } else { 4 };
    let n = bars.len() / per;
    let win = |g: &dyn Fn(&Bar) -> f64| -> Vec<f64> {
        (0..n).map(|i| { let s2: Vec<&Bar> = bars[i * per..(i + 1) * per].iter().filter(|b| b.level > -70.0).collect(); if s2.is_empty() { f64::NAN } else { s2.iter().fold(0.0, |a, b| a + g(b)) / s2.len() as f64 } }).collect()
    };
    let low_share = |b: &Bar| -> f64 { let p: Vec<f64> = b.band.iter().map(|x| 10f64.powf(x / 10.0)).collect(); let d = at(&p, 0) + at(&p, 1) + at(&p, 2); at(&p, 0) / if d.is_nan() || d == 0.0 { 1.0 } else { d } };
    let dipv = |b: &Bar| match b.dip { Some(d) if d >= 0.0 => -jmin(40.0, d), _ => f64::NAN };
    let raw: Vec<(&str, Vec<f64>)> = vec![
        ("loud", win(&|b| b.level)), ("bright", win(&|b| b.bright.as_ref().map_or(0.0, |x| sum(x) / 16.0))), ("low", win(&low_share)),
        ("density", win(&|b| sum(&b.on))), ("width", win(&|b| b.width.unwrap_or(0.0))), ("wet", win(&dipv)),
        ("register", win(&|b| truthy(b.cen).map_or(f64::NAN, |c| jmax(50.0, c).log2()))),
    ];
    let norm = |v: &[f64]| -> Vec<f64> {
        let fin: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
        if fin.is_empty() { return v.iter().map(|_| 0.5).collect(); }
        let (lo, hi) = (vmin(&fin), vmax(&fin));
        v.iter().map(|x| if x.is_finite() { if hi - lo > 1e-9 { (x - lo) / (hi - lo) } else { 0.5 } } else { 0.5 }).collect()
    };
    let curves: Vec<(String, Vec<f64>)> = raw.iter().map(|(k, v)| (k.to_string(), norm(v).into_iter().map(|x| r(x, 2)).collect())).collect();
    let cv = |k: &str| &curves.iter().find(|c| c.0 == k).unwrap().1;
    let energy: Vec<f64> = (0..n).map(|i| r((cv("loud")[i] * 2.0 + cv("density")[i] + cv("low")[i]) / 4.0, 2)).collect();
    let sm: Vec<f64> = (0..n).map(|i| (energy[i.saturating_sub(1)] + energy[i] + energy[(i + 1).min(n - 1)]) / 3.0).collect();
    let mut moves: Vec<(usize, f64)> = (1..n).map(|i| (i, (sm[i] - sm[i - 1]).abs())).collect();
    moves.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut cuts: Vec<usize> = vec![];
    for (at_, d) in &moves {
        if cuts.len() >= 4.min(n / 3) { break; }
        if *d < 0.08 { break; }
        if cuts.iter().all(|c| (*c as i64 - *at_ as i64).abs() >= 2) && *at_ >= 2 && *at_ <= n - 2 { cuts.push(*at_); }
    }
    cuts.sort_unstable();
    let mut edges = vec![0usize]; edges.extend(&cuts); edges.push(n);
    let acts: Vec<Act> = (0..edges.len() - 1).map(|i| { let (a, z) = (edges[i], edges[i + 1]); Act { from: (a * per + 1) as f64, to: (z * per) as f64, level: r(sum(&energy[a..z]) / (z - a) as f64, 2) } }).collect();
    let sm5: Vec<f64> = (0..n).map(|i| { let w = &energy[i.saturating_sub(2)..(i + 3).min(n)]; sum(w) / w.len() as f64 }).collect();
    let top = vmax(&sm5);
    let near: Vec<usize> = sm5.iter().enumerate().filter(|(_, x)| **x >= top * 0.92).map(|(i, _)| i).collect();
    let peak_i = if !near.is_empty() { js_round(near.iter().fold(0.0, |a, b| a + *b as f64) / near.len() as f64) as usize } else { let mx = vmax(&energy); energy.iter().position(|x| *x == mx).unwrap_or(0) };
    let peak_at = r((peak_i as f64 + 0.5) / n as f64, 2);
    let end_i = n - 1;
    let avg3 = |k: &str, i: usize| { let w = &cv(k)[i.saturating_sub(1)..(i + 2).min(n)]; sum(w) / w.len() as f64 };
    let pk = |k: &str| avg3(k, peak_i);
    let en = |k: &str| (cv(k)[end_i] + cv(k)[end_i.saturating_sub(1)] + cv(k)[end_i.saturating_sub(2)]) / 3.0;
    let ways: Vec<&str> = [("quieter", "loud"), ("darker", "bright"), ("sparser", "density"), ("narrower", "width")].iter().filter(|(_, k)| pk(k) - en(k) >= 0.25).map(|(w, _)| *w).collect();
    let resolves = ok(if !ways.is_empty() { format!("thins: {}", ways.join(", ")) } else { "ends at full".to_string() }, jmin(1.0, n as f64 / 8.0));
    let vec_at = |i: usize| -> Vec<f64> { curves.iter().map(|c| c.1[i]).collect() };
    let dist = |a: &[f64], b: &[f64]| -> f64 { (a.iter().enumerate().fold(0.0, |x, (k, v)| x + (v - b[k]).powi(2)) / a.len() as f64).sqrt() };
    let open = vec_at(0);
    let late_best = (0..(n / 3).max(1)).fold(f64::INFINITY, |a, k| jmin(a, dist(&open, &vec_at(n - 1 - k))));
    let mid_avg: Vec<f64> = (0..n).filter(|i| (*i as f64) > n as f64 * 0.3 && (*i as f64) < n as f64 * 0.7).map(|i| dist(&open, &vec_at(i))).collect();
    let mid = if !mid_avg.is_empty() { sum(&mid_avg) / mid_avg.len() as f64 } else { 1.0 };
    let returns = ok(r(jmax(0.0, 1.0 - late_best / jmax(0.05, mid)), 2), jmin(1.0, n as f64 / 10.0));
    let e_top = vmax(&energy);
    let full_at: i64 = energy.iter().position(|x| *x >= e_top * 0.8).map_or(-1, |i| i as i64);
    let opening = if full_at <= 1 { "everything in at once".to_string() } else if (full_at as f64) / (n as f64) < 0.25 { "a quick build".to_string() } else { format!("a slow open (full by {}%)", js_round(full_at as f64 / n as f64 * 100.0)) };
    let end_text = if resolves.as_ref().is_some_and(|x| x.0 == "ends at full") { "ends at full".to_string() } else { format!("a {}thinning end ({})", if ways.len() >= 3 { "long " } else { "" }, ways.join(", ")) };
    let line = format!("{opening}, {} acts, peak at {}%, {end_text}{}", acts.len(), js_round(peak_at * 100.0), if returns.as_ref().map_or(0.0, |x| x.0) >= 0.5 { ", the opening returns" } else { "" });
    Some(Story { windows: n, bars_per: per, curves, energy, acts, peak_at, resolves, returns, line, sure: r(jmin(1.0, n as f64 / 10.0), 2) })
}

/// What `storyGaps` reads of a story (a fresh one, or a profile's kept one).
pub struct StoryView { pub energy: Vec<f64>, pub peak_at: f64, pub windows: f64, pub acts: usize, pub resolves: String, pub returns: f64 }
impl StoryView {
    pub fn of(s: &Story) -> StoryView { StoryView { energy: s.energy.clone(), peak_at: s.peak_at, windows: s.windows as f64, acts: s.acts.len(), resolves: s.resolves.as_ref().map_or(String::new(), |x| x.0.clone()), returns: s.returns.as_ref().map_or(0.0, |x| x.0) } }
    /// From a story as a profile keeps it (JSON).
    pub fn from_j(j: &J) -> Option<StoryView> {
        if !matches!(j, J::Obj(_)) { return None; }
        let nums = |x: Option<&J>| -> Vec<f64> { match x { Some(J::Arr(a)) => a.iter().map(|v| if let J::Num(n) = v { *n } else { f64::NAN }).collect(), _ => vec![] } };
        let sure_v = |k: &str| match j.get(k) { Some(o @ J::Obj(_)) => o.get("v").cloned(), _ => None };
        Some(StoryView {
            energy: nums(j.get("energy")), peak_at: if let Some(J::Num(p)) = j.get("peakAt") { *p } else { f64::NAN }, windows: if let Some(J::Num(p)) = j.get("windows") { *p } else { f64::NAN },
            acts: if let Some(J::Arr(a)) = j.get("acts") { a.len() } else { 0 },
            resolves: if let Some(J::Str(t)) = sure_v("resolves") { t } else { String::new() }, returns: if let Some(J::Num(t)) = sure_v("returns") { t } else { 0.0 },
        })
    }
}

/// Two stories' shapes compared: the gaps, in words, from the curves' shapes, not their levels.
pub fn story_gaps(mine: &StoryView, theirs: &StoryView) -> Vec<String> {
    use crate::taste::js;
    // (a story without an energy curve, as an old or hand-made profile may keep it: nothing to compare)
    if mine.energy.is_empty() || theirs.energy.is_empty() { return vec![]; }
    let res = |v: &[f64]| -> Vec<f64> { (0..16).map(|i| v[((v.len() - 1) as f64).min(((i as f64 / 16.0) * v.len() as f64).floor()) as usize]).collect() };
    let (a, b) = (res(&mine.energy), res(&theirs.energy));
    let mu = |v: &[f64]| sum(v) / v.len() as f64;
    let (ma, mb) = (mu(&a), mu(&b));
    let cov = a.iter().enumerate().fold(0.0, |x, (i, v)| x + (v - ma) * (b[i] - mb));
    let (va, vb) = (a.iter().fold(0.0, |x, v| x + (v - ma).powi(2)), b.iter().fold(0.0, |x, v| x + (v - mb).powi(2)));
    let sd = (va * vb).sqrt();
    // (two flat curves are the same shape; a flat one against one that moves is not)
    let corr = if sd > 0.0 { cov / sd } else if va == 0.0 && vb == 0.0 { 1.0 } else { 0.0 };
    let mut out = vec![];
    let dp = js_round((mine.peak_at - theirs.peak_at) * 100.0);
    if dp.abs() >= 15.0 { out.push(format!("peak {}% {} than theirs ({}% against {}%)", js(dp.abs()), if dp < 0.0 { "earlier" } else { "later" }, js(js_round(mine.peak_at * 100.0)), js(js_round(theirs.peak_at * 100.0)))); }
    let full = |s: &StoryView| { let t = vmax(&s.energy); s.energy.iter().position(|x| *x >= t * 0.8).map_or(-1.0, |i| i as f64) / s.windows };
    if full(mine) < full(theirs) - 0.2 { out.push(format!("layers all in by {}% (theirs build to {}%)", js(js_round(full(mine) * 100.0)), js(js_round(full(theirs) * 100.0)))); }
    if full(mine) > full(theirs) + 0.25 { out.push(format!("a slower build than theirs (full at {}%, theirs {}%)", js(js_round(full(mine) * 100.0)), js(js_round(full(theirs) * 100.0)))); }
    if theirs.resolves.starts_with("thins") && mine.resolves == "ends at full" { out.push(format!("no thinning end (theirs: {})", theirs.resolves)); }
    if theirs.returns >= 0.5 && mine.returns < 0.5 { out.push("the opening never returns (theirs comes back near the end)".to_string()); }
    if (mine.acts as i64 - theirs.acts as i64).abs() >= 2 { out.push(format!("{} acts against their {}", mine.acts, theirs.acts)); }
    if corr < 0.3 { out.push(format!("the energy's shape differs (correlation {})", js(js_round(corr * 100.0) / 100.0))); }
    out
}

// ---------- the whole read ----------

pub fn vibe_of(mu: &Music) -> Option<Vibe> {
    if !mu.ear.has_space() { return None; }
    let m = In::new(mu);
    let tempo = felt_tempo(&m);
    let s = m.ear.get("space").filter(|x| x.is_object());
    let c = m.ear.get("character").filter(|x| x.is_object());
    let x = m.ear.get("texture").filter(|x| x.is_object());
    let th = m.ear.get("third").filter(|t| t.is_object());
    let (tl, hd) = match th { Some(t) => { let mut db = nums(t.get("db")); db.resize(THIRD_HZ.len(), f64::NAN); (tilt_of(&db, &THIRD_HZ), Some(heard_of(&db))) } None => (None, None) };
    let c_sure = c.map_or(f64::NAN, |c| f(c, "sure"));
    let sure3 = if c.is_some() { jmax(0.6, c_sure) } else { 0.6 };
    let sd = s.and_then(|s| s.get("sure"));
    let sdn = |k: &str, i: usize| sd.map_or(f64::NAN, |d| at(&arr3(d, k), i));
    let sv = |k: &str, i: usize| s.map_or(f64::NAN, |s| at(&arr3(s, k), i));
    let wet = s.map_or(f64::NAN, |s| f(s, "wet"));
    let space = Space {
        decay_ms: if sv("decay", 1) > 0.0 { ok(sv("decay", 1), sdn("decay", 1)) } else { None },
        predelay_ms: if sv("predelay", 1) > 0.0 { ok(sv("predelay", 1), sdn("dip", 1) * 0.5) } else { None },
        wet: if s.is_some() && wet >= 0.0 { ok(wet, sdn("dip", 1)) } else { None },
        early: if s.is_some() { ok(sv("early", 1), sdn("dip", 1) * 0.7) } else { None },
        width: s.and_then(|s| ok(arr3(s, "width"), 1.0)),
    };
    let att_sure = jmax(sdn("attack", 1), sdn("attack", 2));
    let attack_ms = if s.is_some() && att_sure > 0.0 { ok(jmax(sv("attack", 1), sv("attack", 2)), att_sure) }
        else if s.is_some() && wet >= 0.8 && sv("dip", 1) >= 0.0 && sv("dip", 1) < 4.0 { ok(200.0, 0.5) } else { None };
    let cf = |k: &str| c.map_or(f64::NAN, |c| f(c, k));
    let character = Character {
        attack_ms,
        sustain_ms: if sv("sustain", 1) > 0.0 { ok(sv("sustain", 1), sdn("decay", 1) * 0.8 + 0.2) } else { None },
        noisy: c.and_then(|_| ok(cf("flatness"), c_sure)), centroid: c.and_then(|_| ok(cf("centroid"), c_sure)), harsh: c.and_then(|_| ok(cf("harsh"), c_sure)),
        saturation: c.and_then(|_| ok(cf("density"), c_sure * 0.7)),
        tilt: tl.as_ref().and_then(|t| ok(t.db_per_oct, sure3)),
        harsh_db: match (&tl, &hd) { (Some(t), Some(h)) => ok(t.harsh_db, sure3 * jmin(1.0, h.harsh / 0.1)), _ => None },
        mud_db: match (&tl, &hd) { (Some(t), Some(h)) => ok(t.mud_db, sure3 * jmin(1.0, h.mud / 0.1)), _ => None },
        heard_harsh: hd.as_ref().and_then(|h| ok(h.harsh, sure3)), quiet_low_db: hd.as_ref().and_then(|h| ok(h.quiet_low_db, sure3)), club_low: hd.as_ref().and_then(|h| ok(h.club_low, sure3)),
        sub_db: hd.as_ref().and_then(|h| h.sub_db.and_then(|d| ok(d, sure3))),
    };
    let xf = |k: &str| x.map_or(f64::NAN, |x| f(x, k));
    let texture = Texture {
        floor_db: x.and_then(|_| ok(xf("floorDb"), xf("sure"))), hiss: x.and_then(|_| ok(xf("hiss"), xf("sure"))), grit: x.and_then(|_| ok(xf("grit"), xf("sure") * 0.8)),
        field: x.and_then(|_| ok(r(jmax(0.0, jmin(1.0, (xf("hiss") + 50.0) / 20.0)) * jmax(0.0, jmin(1.0, (xf("floorDb") + 20.0) / 10.0)), 2), xf("sure") * 0.6)),
    };
    let layers = layers_of(&m, &tempo);
    let harmony = harmony_colour(&m);
    let motion = motion_of(&m, mu.bpm);
    let story = story_of(&m);
    let mut vb = Vibe { tempo, space, character, layers, texture, harmony, motion, story, words: Words::default() };
    vb.words = words_of(&vb, &m);
    Some(vb)
}

fn v<T: Clone>(x: &Sure<T>) -> Option<T> { x.as_ref().filter(|s| s.1 >= SURE).map(|s| s.0.clone()) }

/// The vibe line: the numbers as the words of Omnisphere's browser, only from sure readings.
fn words_of(vb: &Vibe, m: &In) -> Words {
    let (mut mood, mut timbre, mut genre): (Vec<String>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    fn add(l: &mut Vec<String>, w: &str) { if !l.iter().any(|x| x == w) { l.push(w.to_string()); } }
    let (cen, wet, att, mode, harsh) = (v(&vb.character.centroid), v(&vb.space.wet), v(&vb.character.attack_ms), v(&vb.harmony.mode), v(&vb.character.harsh));
    let (noisy, drone, field, sat) = (v(&vb.character.noisy), v(&vb.harmony.drone), v(&vb.texture.field), v(&vb.character.saturation));
    let modal = |md: &str| md.contains("Aeolian") || md.contains("Phrygian") || md.contains("Dorian");
    let minor = mode.as_deref().is_some_and(modal);
    let hits = or0(median(&m.bars.iter().filter(|b| b.level > -60.0).map(|b| sum(&b.on)).collect::<Vec<_>>()));
    let beats = vb.tempo.felt / 60.0;
    if cen.is_some_and(|c| c < 900.0) { add(&mut mood, "Dark"); add(&mut timbre, "Warm"); }
    if cen.is_some_and(|c| c > 2500.0) { add(&mut timbre, "Bright"); }
    if minor { add(&mut mood, if cen.is_some_and(|c| c < 1100.0) { "Dark" } else { "Somber" }); }
    if mode.as_deref() == Some("Dorian") { add(&mut mood, "Mysterious"); }
    if mode.as_deref() == Some("Phrygian") { add(&mut mood, "Tense"); }
    if mode.as_deref() == Some("Lydian") { add(&mut mood, "Dreamlike"); }
    if !minor && mode.as_deref().is_some_and(|md| md.contains("Ionian") || md.contains("Mixolydian")) { add(&mut mood, "Upbeat"); }
    if wet.is_some_and(|w| w >= 0.6) { add(&mut timbre, "Ambient"); add(&mut timbre, "Reverberant"); add(&mut genre, "Ambient"); }
    if att.is_some_and(|a| a >= 40.0) { add(&mut timbre, "Soft"); add(&mut timbre, "Mellow"); }
    if att.is_some_and(|a| a < 10.0) && hits / beats > 2.0 { add(&mut timbre, "Percussive"); add(&mut timbre, "Punchy"); }
    let (harsh_db, heard_harsh) = (v(&vb.character.harsh_db), v(&vb.character.heard_harsh));
    let aggressive = match heard_harsh { Some(h) => h >= HARSH_HEARD && harsh_db.unwrap_or(0.0) >= HARSH_DB, None => harsh.is_some_and(|h| h > 0.12) };
    if aggressive { add(&mut timbre, "Aggresive"); }
    if noisy.is_some_and(|x| x > 0.08) { add(&mut timbre, "Noisy"); }
    if noisy.is_some_and(|x| x < 0.02) && sat.is_some_and(|x| x < 0.4) { add(&mut timbre, "Pure"); }
    if sat.is_some_and(|x| x > 0.7) { add(&mut timbre, "Distorted"); }
    if drone.is_some() { add(&mut timbre, "Deep"); add(&mut mood, "Meditative"); }
    if field.is_some_and(|x| x > 0.5) { add(&mut timbre, "Natural"); add(&mut timbre, "Organic"); add(&mut genre, "Experimental"); }
    if vb.layers.iter().any(|l| l.0 == "pad") && wet.is_some_and(|w| w >= 0.5) { add(&mut genre, "Film"); }
    if hits / beats < 1.2 && vb.tempo.felt < 90.0 { add(&mut mood, "Calm"); }
    if hits / beats > 3.0 && vb.tempo.felt >= 110.0 { add(&mut mood, "Energetic"); }
    let mo = &vb.motion;
    let (mv, sw, swl) = (v(&mo.moving), v(&mo.sweeps), v(&mo.swells));
    let lf = mo.lfo.as_ref().filter(|x| x.1 >= SURE).map(|x| x.0.clone());
    if mv.is_some_and(|x| x >= 0.35) || sw.is_some_and(|x| x >= 1.0) { add(&mut timbre, "Evolving"); }
    if let Some(l) = &lf { if l.share >= 0.3 { add(&mut timbre, if l.hz >= 1.0 && l.hz <= 8.0 { "Pulsing" } else { "Wobble" }); } }
    if sw.is_some_and(|x| x >= 1.0) { add(&mut timbre, "Sweep"); }
    if swl.is_some_and(|x| x >= 1.0) { add(&mut timbre, "Swell"); }
    Words { mood, timbre, genre }
}

/// One line for a person ("Dark, Mysterious · Warm, Ambient, Soft · Ambient, Film").
pub fn vibe_line(w: &Words) -> String {
    let t = [&w.mood, &w.timbre, &w.genre].iter().map(|x| x.join(", ")).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
    if t.is_empty() { "(nothing sure enough)".to_string() } else { t }
}
/// The same from a profile's words (JSON).
pub fn words_j(w: &Words) -> J { obj(vec![("mood", arr(w.mood.iter().cloned().map(s).collect())), ("timbre", arr(w.timbre.iter().cloned().map(s).collect())), ("genre", arr(w.genre.iter().cloned().map(s).collect()))]) }
pub fn words_from_j(j: &J) -> Words {
    let l = |k: &str| match j.get(k) { Some(J::Arr(a)) => a.iter().filter_map(|x| if let J::Str(t) = x { Some(t.clone()) } else { None }).collect(), _ => vec![] };
    Words { mood: l("mood"), timbre: l("timbre"), genre: l("genre") }
}

/// The measures a taste profile keeps from the read (sure ones only; null otherwise).
pub fn vibe_measures(vb: &Vibe) -> Vec<(String, Option<f64>)> {
    let n = |x: &Sure<f64>| x.as_ref().filter(|s| s.1 >= SURE).map(|s| r(s.0, 3));
    let w = vb.space.width.as_ref().filter(|s| s.1 >= SURE).map(|s| s.0.clone());
    let wi = |i: usize| w.as_ref().map(|w| at(w, i));
    let lfo_hz = vb.motion.lfo.as_ref().filter(|x| x.1 >= SURE).map(|x| x.0.hz);
    let c = &vb.character;
    [
        ("feltBpm", if vb.tempo.sure >= 0.3 { Some(vb.tempo.felt) } else { None }),
        ("decayMs", n(&vb.space.decay_ms)), ("predelayMs", n(&vb.space.predelay_ms)), ("wet", n(&vb.space.wet)), ("earlyDb", n(&vb.space.early)),
        ("widthLow", wi(0)), ("widthMid", wi(1)), ("widthHigh", wi(2)),
        ("attackMs", n(&c.attack_ms)), ("sustainMs", n(&c.sustain_ms)), ("noisy", n(&c.noisy)), ("centroidHz", n(&c.centroid)),
        ("harsh", n(&c.harsh)), ("tilt", n(&c.tilt)), ("harshDb", n(&c.harsh_db)), ("mudDb", n(&c.mud_db)), ("heardHarsh", n(&c.heard_harsh)), ("quietLowDb", n(&c.quiet_low_db)),
        ("clubLow", n(&c.club_low)), ("subDb", n(&c.sub_db)), ("saturation", n(&c.saturation)),
        ("floorDb", n(&vb.texture.floor_db)), ("hiss", n(&vb.texture.hiss)), ("grit", n(&vb.texture.grit)),
        ("sweeps", n(&vb.motion.sweeps)), ("swells", n(&vb.motion.swells)), ("fades", n(&vb.motion.fades)), ("widthMoves", n(&vb.motion.width_moves)), ("panMoves", n(&vb.motion.pan_moves)),
        ("throws", n(&vb.motion.throws)), ("lfoHz", lfo_hz), ("moving", n(&vb.motion.moving)),
    ].into_iter().map(|(k, x)| (k.to_string(), x)).collect()
}

// ---------- what a profile keeps ----------

fn sj<T>(x: &Sure<T>, f: impl Fn(&T) -> J) -> J { match x { Some((val, sure)) => obj(vec![("v", f(val)), ("sure", n(*sure))]), None => J::Null } }
fn nl(x: Option<f64>) -> J { x.map_or(J::Null, n) }
/// `{ words, layers, tempo, harmony, motion, story }` as `taste add` stores it.
pub fn vibe_json(vb: &Vibe) -> J {
    let layers = arr(vb.layers.iter().map(|l| obj(vec![("kind", s(l.0.clone())), ("score", n(l.1))])).collect());
    let t = &vb.tempo;
    let tempo = obj(vec![("felt", n(t.felt)), ("read", n(t.read)), ("candidates", arr(t.candidates.iter().map(|c| obj(vec![("bpm", n(c.bpm)), ("score", n(c.score)), ("why", s(c.why.clone()))])).collect())),
        ("sure", n(t.sure)), ("drift", n(t.drift)), ("unsure", J::Bool(t.unsure))]);
    let h = &vb.harmony;
    let harmony = obj(vec![("mode", sj(&h.mode, |x| s(x.clone()))), ("drone", sj(&h.drone, |x| s(x.clone()))), ("voicing", sj(&h.voicing, |x| s(x.clone())))]);
    let mo = &vb.motion;
    let plain = |x: &Sure<f64>| sj(x, |a| n(*a));
    let motion = obj(vec![("sweeps", plain(&mo.sweeps)), ("swells", plain(&mo.swells)), ("fades", plain(&mo.fades)), ("widthMoves", plain(&mo.width_moves)), ("panMoves", plain(&mo.pan_moves)),
        ("throws", plain(&mo.throws)), ("lfo", sj(&mo.lfo, |l| obj(vec![("hz", n(l.hz)), ("share", n(l.share)), ("depthDb", n(l.depth_db))]))), ("moving", plain(&mo.moving)),
        ("kind", mo.kind.map_or(J::Null, s))]);
    let story = match &vb.story {
        None => J::Null,
        Some(st) => obj(vec![("windows", n(st.windows as f64)), ("barsPer", n(st.bars_per as f64)),
            ("curves", J::Obj(st.curves.iter().map(|(k, v)| (k.clone(), arr(v.iter().map(|x| n(*x)).collect()))).collect())),
            ("energy", arr(st.energy.iter().map(|x| n(*x)).collect())),
            ("acts", arr(st.acts.iter().map(|a| obj(vec![("from", n(a.from)), ("to", n(a.to)), ("level", n(a.level))])).collect())),
            ("peakAt", n(st.peak_at)), ("resolves", sj(&st.resolves, |x| s(x.clone()))), ("returns", plain(&st.returns)), ("line", s(st.line.clone())), ("sure", n(st.sure))]),
    };
    let _ = nl;
    obj(vec![("words", words_j(&vb.words)), ("layers", layers), ("tempo", tempo), ("harmony", harmony), ("motion", motion), ("story", story)])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcs() {
        assert_eq!(pc_of("Am"), 9 - 9 + pc_of("A")); // the minor suffix is dropped
        assert_eq!(pc_of("Cmaj7"), 0);
        assert_eq!(pc_of("Bb"), 10);
        assert_eq!(pc_of("Asus4"), 9);
        assert_eq!(pc_of("Am7"), -1);
    }
    #[test]
    fn line() {
        assert_eq!(vibe_line(&Words::default()), "(nothing sure enough)");
        assert_eq!(vibe_line(&Words { mood: vec!["Dark".into()], timbre: vec!["Warm".into(), "Soft".into()], genre: vec![] }), "Dark · Warm, Soft");
    }
}
