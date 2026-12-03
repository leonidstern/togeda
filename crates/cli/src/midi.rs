//! The note tools, scales, chords and consonance as web/src/arrange/midiTools.ts, midiOps.ts and consonance.ts have
//! them: pure functions on notes (source ticks), so the commands write what the Node CLI writes.
use togeda_project::edit::notes2::NoteEdit;
use togeda_project::tempo::PPQ;
use togeda_project::types::{Clip, Note, Song};
use crate::util::js_round;
use anyhow::{bail, Result};

// ---------- ticks on the timeline ----------

pub fn fpt(s: &Song) -> f64 { 60.0 / 120.0 / PPQ * s.rate }
/// model.ts midiTickOnTimeline.
pub fn on_timeline(s: &Song, c: &Clip, t: f64) -> f64 { c.span.s + t - c.span.o / fpt(s) }
/// model.ts midiSourceTick.
pub fn source_tick(s: &Song, c: &Clip, tick: f64) -> f64 { tick - c.span.s + c.span.o / fpt(s) }
pub fn map(s: &Song) -> &togeda_project::tempo::TempoMap { s.tempo.as_ref().expect("tempo map") }
pub fn round3(v: f64) -> f64 { js_round(v * 1000.0) / 1000.0 }

/// model.ts notesIn: the notes a clip plays in source ticks [a, b), its loop repeated (each with its pass).
pub fn notes_in(c: &Clip, a: f64, b: f64) -> Vec<(Note, usize)> {
    let notes: &[Note] = c.notes.as_deref().unwrap_or(&[]);
    let Some((ls, ll)) = c.ml else { return notes.iter().filter(|n| n.t < b && n.t + n.d > a).map(|n| (n.clone(), 0)).collect() };
    let mut out = vec![];
    if ll <= 0.0 { return out; }
    let inside: Vec<&Note> = notes.iter().filter(|n| n.t >= ls && n.t < ls + ll).collect();
    let mut k = ((a - ls) / ll).floor() - 1.0;
    while ls + k * ll < b {
        for n in &inside {
            let (t, d) = (n.t + k * ll, n.d.min(ls + ll - n.t));
            if t < b && t + d > a && t >= 0.0 { out.push((Note { t, d, ..(*n).clone() }, k.max(0.0) as usize)); }
        }
        k += 1.0;
    }
    out
}
/// A clip's playing notes on the timeline: (note, start, end) inside the clip.
pub fn sounding(s: &Song, c: &Clip) -> Vec<(Note, f64, f64)> {
    let f = fpt(s);
    let (o, end) = (c.span.o / f, c.span.o / f + c.span.n / f);
    notes_in(c, o, end).into_iter().filter(|(n, _)| !n.off).map(|(n, _)| { let (a, b) = (on_timeline(s, c, n.t.max(o)), on_timeline(s, c, (n.t + n.d).min(end))); (n, a, b) }).collect()
}

// ---------- pitches ----------

pub const SHOWN: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
pub fn pitch_name(p: i64) -> String { format!("{}{}", SHOWN[p.rem_euclid(12) as usize], p.div_euclid(12) - 2) }
pub fn drum_name(p: i64) -> Option<&'static str> {
    Some(match p { 35 => "kick 2", 36 => "kick", 37 => "rim", 38 => "snare", 39 => "clap", 40 => "snare 2", 41 => "floor tom", 42 => "hat", 43 => "tom 3", 44 => "pedal hat", 45 => "low tom", 46 => "open hat", 47 => "tom 2", 48 => "tom 2b",
        49 => "crash", 50 => "tom 1", 51 => "ride", 52 => "china", 53 => "ride bell", 54 => "tambourine", 55 => "splash", 56 => "cowbell", 57 => "crash 2", 62 => "conga high", 64 => "conga low", 70 => "shaker", _ => return None })
}
/// midiOps.ts nameOn: a drum's name on a drum track, else the note.
pub fn name_on(drums: bool, p: i64) -> String { if drums { drum_name(p).map_or_else(|| pitch_name(p), str::to_string) } else { pitch_name(p) } }

// ---------- scales ----------

pub const SCALES: &[(&str, &str, &[i64])] = &[
    ("major", "Major", &[0, 2, 4, 5, 7, 9, 11]), ("minor", "Minor", &[0, 2, 3, 5, 7, 8, 10]), ("dorian", "Dorian", &[0, 2, 3, 5, 7, 9, 10]),
    ("phrygian", "Phrygian", &[0, 1, 3, 5, 7, 8, 10]), ("lydian", "Lydian", &[0, 2, 4, 6, 7, 9, 11]), ("mixolydian", "Mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
    ("locrian", "Locrian", &[0, 1, 3, 5, 6, 8, 10]), ("harmonic", "Harmonic Minor", &[0, 2, 3, 5, 7, 8, 11]), ("melodic", "Melodic Minor", &[0, 2, 3, 5, 7, 9, 11]),
    ("major-pent", "Major Pentatonic", &[0, 2, 4, 7, 9]), ("minor-pent", "Minor Pentatonic", &[0, 3, 5, 7, 10]), ("blues", "Blues", &[0, 3, 5, 6, 7, 10]),
];
pub const ROOTS: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
#[derive(Clone, Debug)]
pub struct Scale { pub root: i64, pub mode: String }

fn note_root(letter: char, acc: Option<char>) -> i64 {
    let base = match letter.to_ascii_uppercase() { 'C' => 0, 'D' => 2, 'E' => 4, 'F' => 5, 'G' => 7, 'A' => 9, _ => 11 };
    (base + match acc { Some('#' | '♯') => 1, Some('b' | '♭') => -1, _ => 0 } + 12) % 12
}
/// midiTools.ts parseScale.
pub fn parse_scale(s: &str) -> Option<Scale> {
    let t = s.trim_matches(|c: char| c.is_whitespace());
    let ch: Vec<char> = t.chars().collect();
    // "Am", "Eb"
    if !ch.is_empty() && ('A'..='G').contains(&ch[0]) {
        let mut i = 1;
        let acc = ch.get(1).copied().filter(|c| "#♯b♭".contains(*c));
        if acc.is_some() { i += 1; }
        let rest: String = ch[i..].iter().collect();
        if rest.is_empty() || rest == "m" {
            let mut name = String::new(); name.push(ch[0]); if let Some(a) = acc { name.push(a); }
            return parse_scale(&format!("{name} {}", if rest == "m" { "minor" } else { "major" }));
        }
    }
    if ch.is_empty() || !ch[0].is_ascii_alphabetic() || !('A'..='G').contains(&ch[0].to_ascii_uppercase()) { return None; }
    let mut i = 1;
    let acc = ch.get(1).copied().filter(|c| "#♯b♭".contains(*c));
    if acc.is_some() { i += 1; }
    if !ch.get(i).is_some_and(|c| c.is_whitespace()) { return None; }
    let want = ch[i..].iter().collect::<String>().trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    if want.is_empty() { return None; }
    let root = note_root(ch[0], acc);
    let mode = SCALES.iter().find(|(k, l, _)| *k == want || l.to_lowercase() == want || (want == "aeolian" && *k == "minor") || (want == "ionian" && *k == "major"))?.0;
    Some(Scale { root, mode: mode.to_string() })
}
pub fn scale_label(mode: &str) -> String { SCALES.iter().find(|x| x.0 == mode).map_or(mode.to_string(), |x| x.1.to_string()) }
pub fn scale_name(s: &Scale) -> String { format!("{} {}", ROOTS[s.root as usize], scale_label(&s.mode)) }
pub fn song_scale(s: &Song) -> Option<Scale> { s.scale.as_ref().filter(|x| x.root >= 0.0 && x.root < 12.0).map(|x| Scale { root: x.root as i64, mode: x.mode.clone() }) }
pub fn in_scale(s: Option<&Scale>, p: i64) -> bool {
    let Some(s) = s else { return true };
    let Some(st) = SCALES.iter().find(|x| x.0 == s.mode) else { return true };
    st.2.contains(&(p - s.root).rem_euclid(12))
}
pub fn snap_to_scale(s: Option<&Scale>, p: i64) -> i64 {
    if in_scale(s, p) { return p; }
    for k in 1..12 { if in_scale(s, p - k) { return p - k; } if in_scale(s, p + k) { return p + k; } }
    p
}

/// midiOps.ts gridOf: "1/16", "1/8t", "1/4" → ticks; a number is beats.
pub fn grid_of(v: &str) -> Result<f64> {
    let t = v.trim();
    if let Some(r) = t.strip_prefix("1/") {
        let (d, trip) = match r.strip_suffix('t') { Some(d) => (d, true), None => (r, false) };
        if !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()) {
            let n: f64 = d.parse().unwrap_or(f64::NAN);
            return Ok(js_round((PPQ * 4.0 / n) * if trip { 2.0 / 3.0 } else { 1.0 }));
        }
    }
    let n = crate::util::js_number(v);
    if n.is_finite() && n > 0.0 { return Ok(js_round(n * PPQ).max(1.0)); }
    Err(crate::util::usage(format!("\"{v}\" isn't a grid (1/16, 1/8t, or beats)")))
}

/// midiTools.ts roll: a seeded number 0..1 per note and play.
pub fn roll(seed: u32, id: &str, k: u32) -> f64 {
    let mut h = seed ^ 0x9e3779b9;
    for c in id.encode_utf16() { h = (h ^ c as u32).wrapping_mul(0x85ebca6b); }
    h = (h ^ (k + 1)).wrapping_mul(0xc2b2ae35);
    h ^= h >> 16;
    h as f64 / 4294967296.0
}

// ---------- transform ----------

#[derive(Default, Clone)]
pub struct Groove { pub name: String, pub offsets: Vec<f64>, pub accents: Vec<f64> }
#[derive(Default, Clone)]
pub struct Set {
    pub grid: Option<f64>, pub strength: Option<f64>, pub swing: Option<f64>, pub ends: bool, pub groove: Option<Groove>, pub feel: Option<f64>,
    pub amount: Option<f64>, pub from: Option<f64>, pub to: Option<f64>, pub factor: Option<f64>, pub length: Option<f64>,
    pub of_chance: Option<bool>, pub width: Option<f64>, pub shift: Option<f64>, pub scatter: Option<f64>,
}
pub const TOOLS: &[&str] = &["quantize", "velocity", "spread", "fit", "humanize", "reverse", "invert", "stretch", "length"];

fn clamp_v(v: f64) -> f64 { js_round(v).clamp(1.0, 127.0) }
fn minf(v: impl Iterator<Item = f64>) -> f64 { v.fold(f64::INFINITY, f64::min) }
fn maxf(v: impl Iterator<Item = f64>) -> f64 { v.fold(f64::NEG_INFINITY, f64::max) }

/// midiTools.ts transform: the notes to put (same ids) for a tool on these notes. `origin`: the source tick of the
/// clip's bar line.
pub fn transform(tool: &str, notes: &[Note], s: &Set, scale: Option<&Scale>, origin: f64) -> Vec<NoteEdit> {
    if notes.is_empty() { return vec![]; }
    let keep = |n: &Note| NoteEdit::of(n);
    match tool {
        "quantize" => {
            let k = s.strength.unwrap_or(1.0).clamp(0.0, 1.0);
            if let Some(gr) = &s.groove {
                let g16 = PPQ / 4.0;
                let feel = s.feel.unwrap_or(0.5).clamp(0.0, 1.0);
                return notes.iter().map(|n| {
                    let i = js_round((n.t - origin) / g16);
                    let slot = (i as i64).rem_euclid(16) as usize;
                    let target = origin + (i + gr.offsets[slot]) * g16;
                    let t = js_round(n.t + (target - n.t) * k).max(0.0);
                    let a = gr.accents[slot];
                    let mut e = keep(n);
                    e.t = t;
                    if s.ends { e.d = (n.t + n.d - t).max(1.0); }
                    e.v = if a > 0.0 { clamp_v(n.v as f64 + (30.0 + 97.0 * a - n.v as f64) * feel) } else { n.v as f64 };
                    e
                }).collect();
            }
            let g = s.grid.unwrap_or(PPQ / 4.0).max(1.0);
            let sw = s.swing.unwrap_or(0.0).clamp(0.0, 1.0);
            let target = |t: f64| { let i = js_round((t - origin) / g); origin + i * g + if i % 2.0 != 0.0 { sw * g / 3.0 } else { 0.0 } };
            notes.iter().map(|n| {
                let t = js_round(n.t + (target(n.t) - n.t) * k).max(0.0);
                let end = if s.ends { js_round(n.t + n.d + (target(n.t + n.d) - (n.t + n.d)) * k) } else { t + n.d };
                let mut e = keep(n); e.t = t; e.d = (end - t).max(1.0); e
            }).collect()
        }
        "fit" => notes.iter().map(|n| { let mut e = keep(n); e.p = snap_to_scale(scale, n.p) as f64; e }).collect(),
        "humanize" => {
            let a = s.amount.unwrap_or(PPQ / 32.0).max(1.0);
            notes.iter().map(|n| { let mut e = keep(n); e.t = js_round(n.t + (roll(1, &n.id, 0) * 2.0 - 1.0) * a).max(0.0); e.v = clamp_v(n.v as f64 + (roll(2, &n.id, 0) * 2.0 - 1.0) * 8.0); e }).collect()
        }
        "reverse" => {
            let (t0, t1) = (minf(notes.iter().map(|n| n.t)), maxf(notes.iter().map(|n| n.t + n.d)));
            notes.iter().map(|n| { let mut e = keep(n); e.t = t0 + t1 - (n.t + n.d); e }).collect()
        }
        "invert" => {
            let (lo, hi) = (notes.iter().map(|n| n.p).min().unwrap(), notes.iter().map(|n| n.p).max().unwrap());
            notes.iter().map(|n| { let mut e = keep(n); e.p = (lo + hi - n.p) as f64; e }).collect()
        }
        "stretch" => {
            let f = s.factor.unwrap_or(2.0).clamp(1.0 / 64.0, 64.0);
            let t0 = s.amount.unwrap_or_else(|| minf(notes.iter().map(|n| n.t)));
            notes.iter().map(|n| { let mut e = keep(n); e.t = js_round(t0 + (n.t - t0) * f).max(0.0); e.d = js_round(n.d * f).max(1.0); e }).collect()
        }
        "length" => notes.iter().map(|n| { let mut e = keep(n); e.d = js_round(s.length.unwrap_or(PPQ / 4.0)).max(1.0); e }).collect(),
        "spread" => {
            let ch = s.of_chance.unwrap_or(false);
            let get = |n: &Note| if ch { n.c.unwrap_or(1.0) * 100.0 } else { n.v as f64 };
            let mid = (minf(notes.iter().map(get)) + maxf(notes.iter().map(get))) / 2.0;
            let w = s.width.unwrap_or(100.0) / 100.0;
            let at = |n: &Note| mid + (get(n) - mid) * w + s.shift.unwrap_or(0.0) + (roll(3, &n.id, 0) * 2.0 - 1.0) * s.scatter.unwrap_or(0.0);
            notes.iter().map(|n| {
                let mut e = keep(n);
                if !ch { e.v = clamp_v(at(n)); } else { let c = js_round(at(n)).clamp(0.0, 100.0) / 100.0; e.c = Some(if c >= 1.0 { None } else { Some(c) }); }
                e
            }).collect()
        }
        "velocity" => {
            let (from, to) = (s.from.unwrap_or(40.0), s.to.unwrap_or(120.0));
            let (t0, t1) = (minf(notes.iter().map(|n| n.t)), maxf(notes.iter().map(|n| n.t)));
            notes.iter().map(|n| { let mut e = keep(n); e.v = clamp_v(from + (to - from) * if t1 > t0 { (n.t - t0) / (t1 - t0) } else { 1.0 }); e }).collect()
        }
        _ => vec![],
    }
}

// ---------- chords ----------

const CHORDS: &[(&str, &[usize])] = &[("", &[0, 4, 7]), ("m", &[0, 3, 7]), ("7", &[0, 4, 7, 10]), ("maj7", &[0, 4, 7, 11]), ("m7", &[0, 3, 7, 10]), ("dim", &[0, 3, 6]), ("aug", &[0, 4, 8]), ("sus4", &[0, 5, 7]), ("sus2", &[0, 2, 7])];
pub const CHORD_ROOTS: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
/// midiOps.ts chordOf.
pub fn chord_of(w: &[f64; 12]) -> String {
    let total: f64 = w.iter().sum();
    if total <= 0.0 { return "N".into(); }
    let (mut best, mut score) = ("N".to_string(), 0.0);
    for r in 0..12 { for (suf, tones) in CHORDS {
        let inside: f64 = tones.iter().map(|t| w[(r + t) % 12]).sum();
        let s = inside - (total - inside) - 0.05 * total * (tones.len() as f64 - 3.0) + 0.5 * w[r];
        if s > score { score = s; best = format!("{}{suf}", CHORD_ROOTS[r]); }
    } }
    best
}

// ---------- consonance ----------

fn hz(p: f64) -> f64 { 440.0 * 2f64.powf((p - 69.0) / 12.0) }
fn pair_rough(f1: f64, f2: f64, a1: f64, a2: f64) -> f64 {
    let (lo, d) = (f1.min(f2), (f2 - f1).abs());
    let s = 0.24 / (0.0207 * lo + 18.96);
    a1.min(a2) * ((-3.5 * s * d).exp() - (-5.75 * s * d).exp())
}
fn note_pair_rough(p: f64, q: f64, va: f64, vb: f64) -> f64 {
    let mut r = 0.0;
    for i in 1..=6 { for j in 1..=6 { r += pair_rough(hz(p) * i as f64, hz(q) * j as f64, va * 0.88f64.powi(i - 1), vb * 0.88f64.powi(j - 1)); } }
    r
}
fn chord_rough(ps: &[f64], vel: &[f64]) -> f64 {
    let m2 = note_pair_rough(60.0, 61.0, 1.0, 1.0);
    let mut r = 0.0;
    for i in 0..ps.len() { for j in i + 1..ps.len() { if ps[i] == ps[j] { continue; } r += note_pair_rough(ps[i], ps[j], vel[i], vel[j]); } }
    js_round(r / m2 * 100.0) / 100.0
}
fn denominator(x: f64) -> f64 {
    for q in 1..=128 { let q = q as f64; let p = js_round(x * q); if p > 0.0 && (p / q - x).abs() / x <= 0.01 { return q; } }
    128.0
}
fn gcd(a: f64, b: f64) -> f64 { if b != 0.0 { gcd(b, a % b) } else { a } }
fn periodicity(ps: &[f64]) -> f64 {
    let mut v: Vec<f64> = ps.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v.dedup();
    if v.len() < 2 { return 1.0; }
    let mut l = 1.0;
    for p in &v[1..] { let q = denominator(2f64.powf((p - v[0]) / 12.0)); l = l * q / gcd(l, q); if l > 1e6 { return 1e6; } }
    l
}
const INTERVALS: [&str; 12] = ["unison", "minor second", "second", "minor third", "major third", "fourth", "tritone", "fifth", "minor sixth", "sixth", "minor seventh", "major seventh"];
fn cons_name(p: i64) -> String { format!("{}{}", CHORD_ROOTS[p.rem_euclid(12) as usize], p.div_euclid(12) - 2) }
fn erb(f: f64) -> f64 { 24.7 * (4.37 * (f / 1000.0) + 1.0) }
fn close_low_pairs(ps: &[i64]) -> Vec<String> {
    let mut v = ps.to_vec(); v.sort(); v.dedup();
    let mut out = vec![];
    for i in 0..v.len() { for j in i + 1..v.len() {
        let (a, b) = (v[i], v[j]);
        if a >= 60 || b - a >= 12 || b == a { continue; }
        let (fa, fb) = (hz(a as f64), hz(b as f64));
        if fb - fa < 0.75 * erb((fa + fb) / 2.0) { out.push(format!("{} and {} ({})", cons_name(a), cons_name(b), INTERVALS[((b - a) % 12) as usize])); }
    } }
    out
}
pub struct Cons { pub rough: f64, pub worst: f64, pub periodicity: f64, pub low: Vec<String> }
/// consonance.ts consonanceOf: (pitch, start, end, velocity).
pub fn consonance_of(notes: &[(i64, f64, f64, i64)], from: f64, to: f64) -> Cons {
    let mut cuts: Vec<f64> = vec![from, to];
    for n in notes { for t in [n.1, n.2] { if t > from && t < to { cuts.push(t); } } }
    cuts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    cuts.dedup();
    let (mut rough, mut per, mut len, mut worst) = (0.0, 0.0, 0.0, 0.0f64);
    let mut low: Vec<String> = vec![];
    for k in 0..cuts.len().saturating_sub(1) {
        let (a, b) = (cuts[k], cuts[k + 1]);
        let on: Vec<&(i64, f64, f64, i64)> = notes.iter().filter(|n| n.1 <= a && n.2 >= b).collect();
        if on.len() < 2 { continue; }
        let ps: Vec<f64> = on.iter().map(|n| n.0 as f64).collect();
        let r = chord_rough(&ps, &on.iter().map(|n| n.3 as f64 / 127.0).collect::<Vec<_>>());
        let q = periodicity(&ps).log2();
        rough += r * (b - a); per += q * (b - a); len += b - a; worst = worst.max(r);
        for x in close_low_pairs(&on.iter().map(|n| n.0).collect::<Vec<_>>()) { if !low.contains(&x) { low.push(x); } }
    }
    Cons { rough: if len > 0.0 { js_round(rough / len * 100.0) / 100.0 } else { 0.0 }, worst, periodicity: if len > 0.0 { js_round(per / len * 10.0) / 10.0 } else { 0.0 }, low }
}

// ---------- Standard MIDI Files ----------

pub struct SmfNote { pub p: i64, pub t: f64, pub d: f64, pub v: i64, pub ch: i64 }
pub struct SmfTrack { pub name: String, pub notes: Vec<SmfNote> }

/// smf.ts readSmf.
pub fn read_smf(b: &[u8]) -> Result<Vec<SmfTrack>> {
    if b.len() < 14 || &b[0..4] != b"MThd" { bail!("not a MIDI file (no MThd)"); }
    let u16_at = |o: usize| ((b[o] as u32) << 8) | b[o + 1] as u32;
    let u32_at = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let division = u16_at(12);
    if division & 0x8000 != 0 { bail!("this MIDI file counts SMPTE time, not beats: not supported"); }
    let per = if division == 0 { 480.0 } else { division as f64 };
    let mut at = 8 + u32_at(4);
    let mut tracks = vec![];
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let len = u32_at(at + 4);
        let start = at + 8;
        let end = b.len().min(start + len);
        at = start + len;
        if id != b"MTrk" { continue; }
        let (mut o, mut tick, mut status, mut name) = (start, 0u64, 0u8, String::new());
        let mut open: std::collections::BTreeMap<usize, Vec<(u64, i64)>> = Default::default();
        let mut order: Vec<usize> = vec![];
        let mut notes: Vec<SmfNote> = vec![];
        let byte = |o: usize| b.get(o).copied().unwrap_or(0);
        macro_rules! vlq { () => {{ let mut n: u64 = 0; loop { let x = byte(o); o += 1; n = (n << 7) | (x & 0x7f) as u64; if x & 0x80 == 0 || o >= end { break; } } n }} }
        while o < end {
            tick += vlq!();
            let mut x = byte(o);
            if x & 0x80 != 0 { status = x; o += 1; } else if status == 0 { break; }
            x = status;
            let (ty, ch) = (x & 0xf0, (x & 0x0f) as usize);
            if x == 0xff {
                let meta = byte(o); o += 1;
                let n = vlq!() as usize;
                let data = &b[o.min(b.len())..(o + n).min(b.len())];
                o += n;
                if meta == 0x03 && name.is_empty() { name = String::from_utf8_lossy(data).replace('\0', "").trim().to_string(); }
                if meta == 0x2f { break; }
                status = 0;
            } else if x == 0xf0 || x == 0xf7 { o += vlq!() as usize; status = 0; }
            else if ty == 0x90 || ty == 0x80 {
                let p = byte(o) as usize; let vel = byte(o + 1) as i64; o += 2;
                let k = ch * 128 + p;
                if ty == 0x90 && vel != 0 { if !open.contains_key(&k) { order.push(k); } open.entry(k).or_default().push((tick, vel)); }
                else if let Some(q) = open.get_mut(&k) { if !q.is_empty() { let (t0, v) = q.remove(0); notes.push(SmfNote { p: p as i64, t: t0 as f64 / per, d: ((tick - t0).max(1)) as f64 / per, v, ch: ch as i64 }); } }
            }
            else if ty == 0xc0 || ty == 0xd0 { o += 1; } else { o += 2; }
        }
        for k in &order { for (t0, v) in &open[k] { notes.push(SmfNote { p: (k % 128) as i64, t: *t0 as f64 / per, d: ((tick - t0).max(1)) as f64 / per, v: *v, ch: (k / 128) as i64 }); } }
        if !notes.is_empty() || !name.is_empty() {
            notes.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap().then(x.p.cmp(&y.p)));
            tracks.push(SmfTrack { name, notes });
        }
    }
    Ok(tracks.into_iter().filter(|t| !t.notes.is_empty()).collect())
}

/// smf.ts writeSmf: format 1 at 960 ticks a beat, a tempo track then a track per part.
pub fn write_smf(parts: &[SmfTrack], bpm: f64, sig: (u32, u32)) -> Vec<u8> {
    const PER: f64 = 960.0;
    let vlq = |mut n: u64| { let mut v = vec![(n & 0x7f) as u8]; n >>= 7; while n > 0 { v.insert(0, ((n & 0x7f) | 0x80) as u8); n >>= 7; } v };
    let chunk = |ev: Vec<u8>| { let mut c = b"MTrk".to_vec(); c.extend((ev.len() as u32).to_be_bytes()); c.extend(ev); c };
    let mut out = b"MThd".to_vec();
    out.extend(6u32.to_be_bytes()); out.extend([0, 1]); out.extend(((parts.len() + 1) as u16).to_be_bytes()); out.extend((PER as u16).to_be_bytes());
    let us = js_round(60_000_000.0 / bpm) as u32;
    out.extend(chunk(vec![0, 0xff, 0x51, 3, (us >> 16) as u8, (us >> 8) as u8, us as u8, 0, 0xff, 0x58, 4, sig.0 as u8, js_round((sig.1 as f64).log2()) as u8, 24, 8, 0, 0xff, 0x2f, 0]));
    for part in parts {
        let mut ev: Vec<(u64, bool, i64, i64, i64)> = vec![];
        for n in &part.notes {
            let a = js_round(n.t * PER).max(0.0);
            let b = js_round((n.t + n.d) * PER).max(a + 1.0);
            ev.push((a as u64, true, n.p, n.v, n.ch)); ev.push((b as u64, false, n.p, 0, n.ch));
        }
        ev.sort_by(|x, y| x.0.cmp(&y.0).then((x.1 as u8).cmp(&(y.1 as u8))));
        let name = if part.name.is_empty() { "MIDI" } else { &part.name };
        let mut bytes = vec![0, 0xff, 0x03];
        bytes.extend(vlq(name.len() as u64)); bytes.extend(name.as_bytes());
        let mut last = 0;
        for e in ev {
            bytes.extend(vlq(e.0 - last));
            bytes.extend([(if e.1 { 0x90 } else { 0x80 }) | (e.4 & 15) as u8, (e.2 & 127) as u8, if e.1 { e.3.clamp(1, 127) as u8 } else { 64 }]);
            last = e.0;
        }
        bytes.extend([0, 0xff, 0x2f, 0]);
        out.extend(chunk(bytes));
    }
    out
}

#[cfg(test)]
mod tests {
    //! The note tools on odd inputs (was the third part of web/scripts/midi-torture-test.mjs).
    use super::*;
    use crate::ops_mix::pitch_of;
    use serde_json::Value;

    struct Rng(u32);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x6d2b79f5);
            let mut t = self.0;
            t = (t ^ (t >> 15)).wrapping_mul(t | 1);
            t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
            ((t ^ (t >> 14)) as f64) / 4294967296.0
        }
        fn some(&mut self, lo: f64, hi: f64) -> Option<f64> { (self.next() < 0.7).then(|| lo + self.next() * (hi - lo)) }
    }

    fn note(i: usize, p: i64, t: f64, d: f64, v: i64) -> Note {
        Note { id: format!("n{i}"), p, t, d, v, lk: false, c: None, r: None, off: false, op: None }
    }

    fn sets() -> Vec<(&'static str, Vec<Note>)> {
        let chord = [60, 64, 67, 71].iter().enumerate().map(|(i, &p)| note(i, p, 0.0, 960.0, 100)).collect();
        let stacked = (0..40).map(|i| note(i, 60, 0.0, 240.0, 1 + (i as i64 * 3) % 127)).collect();
        let edges = vec![note(0, 0, 0.0, 1.0, 1), note(1, 127, 1e7, 1.0, 127), note(2, 64, 5.0, 1e6, 64)];
        let long = (0..3000).map(|i| note(i, (i % 128) as i64, i as f64 * 37.0, 9600.0, 1 + (i % 127) as i64)).collect();
        vec![("none", vec![]), ("one", vec![note(0, 60, 0.0, 480.0, 100)]), ("chord", chord), ("stacked", stacked), ("edges", edges), ("long", long)]
    }

    fn random_set(r: &mut Rng) -> Set {
        let groove = (r.next() < 0.2).then(|| Groove {
            name: "g".into(),
            offsets: (0..16).map(|_| (r.next() - 0.5) * 0.6).collect(),
            accents: (0..16).map(|_| r.next() * 2.0).collect(),
        });
        Set {
            grid: r.some(0.0, 4.0), strength: r.some(-1.0, 2.0), swing: r.some(-1.0, 2.0), ends: r.next() < 0.5, groove,
            feel: r.some(-1.0, 2.0), amount: r.some(-200.0, 200.0), from: r.some(-50.0, 200.0), to: r.some(-50.0, 200.0),
            factor: r.some(-2.0, 8.0), length: r.some(-1.0, 8.0), of_chance: (r.next() < 0.5).then(|| r.next() < 0.5),
            width: r.some(-2.0, 2.0), shift: r.some(-2.0, 2.0), scatter: r.some(-1.0, 2.0),
        }
    }

    #[test]
    fn every_tool_on_odd_notes_and_settings_puts_notes_in_range() {
        let mut r = Rng(7);
        let scale = parse_scale("C# harmonic minor");
        assert!(scale.is_some(), "C# harmonic minor reads");
        for (name, notes) in sets() {
            for tool in TOOLS {
                let rounds = if notes.len() > 100 { 3 } else { 40 };
                for k in 0..rounds {
                    let s = if k == 0 { Set::default() } else { random_set(&mut r) };
                    let sc = if k % 2 == 0 { scale.as_ref() } else { None };
                    for e in transform(tool, &notes, &s, sc, 0.0) {
                        let why = format!("{tool} on {name} (round {k})");
                        assert!(e.p.is_finite() && e.t.is_finite() && e.d.is_finite() && e.v.is_finite(), "{why}: not finite");
                        assert!((0.0..=127.0).contains(&e.p), "{why}: pitch {}", e.p);
                        assert!((1.0..=127.0).contains(&e.v), "{why}: velocity {}", e.v);
                        assert!(e.d > 0.0, "{why}: length {}", e.d);
                        if let Some(Some(c)) = e.c { assert!(c.is_finite(), "{why}: chance {c}"); }
                    }
                }
            }
        }
    }

    #[test]
    fn scale_and_pitch_names_never_read_as_out_of_range_pitches() {
        for s in ["", " ", "H major", "🎹", "C major major", &"C".repeat(5000), "c# HARMONIC minor", "Bb dorian", "C#"] {
            if let Some(sc) = parse_scale(s) { assert!((0..12).contains(&sc.root), "{s:?} root {}", sc.root); }
        }
        let long = "x".repeat(1000);
        for s in ["C3", "c-1", "G9", "G#9", "A9", "Cb-1", "128", "-1", "60.5", "", "🎹", "C", "C99999999999999999999", &long] {
            if let Some(p) = pitch_of(&Value::from(s)) { assert!((0..=127).contains(&p), "{s:?} read as {p}"); }
        }
        assert_eq!(pitch_of(&Value::from("C3")), Some(60));
        assert_eq!(pitch_of(&Value::from("G#9")), None);
        assert_eq!(pitch_of(&Value::from(128)), None);
    }

    // ---------- the tools on known notes (midi-notes-test.mjs) ----------

    fn n(p: i64, t: f64, d: f64) -> Note { Note { id: format!("{p}@{t}"), p, t, d, v: 100, lk: false, c: None, r: None, off: false, op: None } }
    fn set() -> Set { Set::default() }

    #[test]
    fn pitch_names_and_scales() {
        assert_eq!(pitch_of(&Value::from("F#2")), Some(54));
        assert_eq!(pitch_of(&Value::from("Bb1")), Some(46));
        assert_eq!(pitch_of(&Value::from(64)), Some(64));
        assert_eq!(pitch_of(&Value::from("H2")), None);
        assert_eq!((pitch_name(60), pitch_name(54)), ("C3".to_string(), "F#2".to_string()));
        assert_eq!(name_on(true, 36), "kick");
        assert_eq!(name_on(false, 36), "C1");
        let am = parse_scale("A minor").unwrap();
        assert_eq!((am.root, am.mode.as_str()), (9, "minor"));
        assert_eq!(parse_scale("F# dorian").map(|s| s.root), Some(6));
        assert!(parse_scale("H minor").is_none());
        assert_eq!(parse_scale("Am").map(|s| s.mode), Some("minor".into()));
        let eb = parse_scale("Eb").unwrap();
        assert_eq!((eb.root, eb.mode.as_str()), (3, "major"));
        assert!(in_scale(Some(&am), 60) && !in_scale(Some(&am), 61));
        assert_eq!(grid_of("1/16").unwrap(), PPQ / 4.0);
        assert_eq!(grid_of("1/8t").unwrap(), PPQ / 3.0);
        assert_eq!(grid_of("0.5").unwrap(), PPQ / 2.0);
    }

    #[test]
    fn quantize_strength_swing_and_velocity() {
        let q = transform("quantize", &[n(60, 30.0, PPQ), n(62, PPQ + 50.0, PPQ)], &Set { grid: Some(PPQ), strength: Some(1.0), swing: Some(0.0), ..set() }, None, 0.0);
        assert_eq!((q[0].t, q[1].t, q[0].d), (0.0, PPQ, PPQ), "starts on the grid, lengths kept");
        let q = transform("quantize", &[n(60, 40.0, PPQ)], &Set { grid: Some(PPQ), strength: Some(0.5), ..set() }, None, 0.0);
        assert_eq!(q[0].t, 20.0, "50% moves half way");
        let q = transform("quantize", &[n(60, PPQ / 2.0 + 5.0, PPQ)], &Set { grid: Some(PPQ / 2.0), strength: Some(1.0), swing: Some(1.0), ..set() }, None, 0.0);
        assert!((q[0].t - (PPQ / 2.0 + PPQ / 6.0)).abs() <= 1.0, "full swing puts the off-beat 8th on the triplet: {}", q[0].t);
        let v = transform("velocity", &[n(60, 0.0, PPQ), n(60, PPQ, PPQ), n(60, 2.0 * PPQ, PPQ)], &Set { from: Some(40.0), to: Some(120.0), ..set() }, None, 0.0);
        assert_eq!(v.iter().map(|x| x.v).collect::<Vec<_>>(), [40.0, 80.0, 120.0]);
        assert_eq!(roll(7, "a", 0), roll(7, "a", 0));
        assert_ne!(roll(7, "a", 0), roll(8, "a", 0));
    }

    #[test]
    fn pitch_and_time_tools() {
        let am = parse_scale("A minor").unwrap();
        assert_eq!(transform("fit", &[n(61, 0.0, PPQ)], &set(), Some(&am), 0.0)[0].p, 60.0, "C# to C in A minor");
        let r = transform("reverse", &[n(60, 0.0, PPQ), n(64, 2.0 * PPQ, PPQ)], &set(), None, 0.0);
        assert_eq!(r.iter().map(|x| x.t).collect::<Vec<_>>(), [2.0 * PPQ, 0.0]);
        let i = transform("invert", &[n(60, 0.0, PPQ), n(67, PPQ, PPQ), n(64, 2.0 * PPQ, PPQ)], &set(), None, 0.0);
        assert_eq!(i.iter().map(|x| x.p).collect::<Vec<_>>(), [67.0, 60.0, 63.0]);
        let x2 = transform("stretch", &[n(60, PPQ, PPQ), n(62, 2.0 * PPQ, PPQ)], &Set { factor: Some(2.0), ..set() }, None, 0.0);
        assert_eq!(x2.iter().map(|x| (x.t, x.d)).collect::<Vec<_>>(), [(PPQ, 2.0 * PPQ), (3.0 * PPQ, 2.0 * PPQ)]);
        let l = transform("length", &[n(60, 0.0, 50.0), n(62, PPQ, 900.0)], &Set { length: Some(PPQ / 4.0), ..set() }, None, 0.0);
        assert!(l.iter().all(|x| x.d == PPQ / 4.0));
        let h = transform("humanize", &[n(60, PPQ, PPQ)], &set(), None, 0.0);
        assert!((h[0].t - PPQ).abs() <= PPQ / 32.0);
        let again = transform("humanize", &[n(60, PPQ, PPQ)], &set(), None, 0.0);
        assert_eq!((h[0].t, h[0].v), (again[0].t, again[0].v), "the same every time");
    }

    #[test]
    fn spread_squeezes_widens_and_scatters() {
        let mut ns = vec![n(60, 0.0, PPQ), n(62, PPQ, PPQ), n(64, 2.0 * PPQ, PPQ)];
        for (x, v) in ns.iter_mut().zip([40, 80, 120]) { x.v = v; }
        let half = transform("spread", &ns, &Set { width: Some(50.0), ..set() }, None, 0.0);
        assert_eq!(half.iter().map(|x| x.v).collect::<Vec<_>>(), [60.0, 80.0, 100.0]);
        let wide = transform("spread", &ns, &Set { width: Some(200.0), shift: Some(10.0), ..set() }, None, 0.0);
        assert_eq!(wide.iter().map(|x| x.v).collect::<Vec<_>>(), [10.0, 90.0, 127.0], "kept 1-127, then shifted");
        let sc = transform("spread", &ns, &Set { scatter: Some(5.0), ..set() }, None, 0.0);
        assert!(sc.iter().zip(&ns).all(|(a, b)| (a.v - b.v as f64).abs() <= 5.0));
        assert_eq!(sc.iter().map(|x| x.v).collect::<Vec<_>>(), transform("spread", &ns, &Set { scatter: Some(5.0), ..set() }, None, 0.0).iter().map(|x| x.v).collect::<Vec<_>>());
        for (x, c) in ns.iter_mut().zip([0.2, 0.5, 0.8]) { x.c = Some(c); }
        let ch = transform("spread", &ns, &Set { of_chance: Some(true), width: Some(0.0), shift: Some(10.0), ..set() }, None, 0.0);
        assert!(ch.iter().all(|x| x.c == Some(Some(0.6))), "0% puts every chance at the middle, then the shift");
    }

    #[test]
    fn quantize_to_a_groove() {
        let s16 = PPQ / 4.0;
        let (mut off, mut acc) = (vec![0.0; 16], vec![0.0; 16]);
        off[2] = 0.25; acc[2] = 1.0; acc[0] = 0.5;
        let g = Groove { name: "Ref".into(), offsets: off, accents: acc };
        let mut ns = vec![n(36, 2.0 * s16 + 10.0, 100.0), n(36, 5.0, 100.0), n(36, 5.0 * s16, 100.0)];
        for x in &mut ns { x.v = 64; }
        let q = transform("quantize", &ns, &Set { groove: Some(g), strength: Some(1.0), feel: Some(1.0), ..set() }, None, 0.0);
        assert_eq!((q[0].t, q[0].v), (2.0 * s16 + s16 / 4.0, 127.0), "a quarter 16th late and strong");
        assert_eq!((q[1].t, q[1].v), (0.0, (30.0 + 97.0f64 * 0.5).round()), "the downbeat on the grid, medium");
        assert_eq!((q[2].t, q[2].v), (5.0 * s16, 64.0), "where nothing hit keeps its velocity");
    }

    #[test]
    fn standard_midi_files_and_chords() {
        let bytes = write_smf(&[SmfTrack { name: "Bass".into(), notes: vec![SmfNote { p: 45, t: 0.0, d: 1.0, v: 100, ch: 0 }, SmfNote { p: 52, t: 1.5, d: 0.5, v: 80, ch: 0 }] }], 96.0, (4, 4));
        let back = read_smf(&bytes).unwrap();
        assert_eq!(back[0].name, "Bass");
        assert_eq!(back[0].notes.iter().map(|n| (n.p, n.t, n.d, n.v)).collect::<Vec<_>>(), [(45, 0.0, 1.0, 100), (52, 1.5, 0.5, 80)]);
        assert!(read_smf(&[1, 2, 3]).err().unwrap().to_string().contains("not a MIDI file"));
        let w = |ps: &[usize]| { let mut a = [0.0; 12]; for p in ps { a[p % 12] += 1.0; } a };
        assert_eq!(chord_of(&w(&[57, 60, 64])), "Am");
        assert_eq!(chord_of(&w(&[53, 57, 60])), "F");
        assert_eq!(chord_of(&w(&[55, 59, 62, 65])), "G7");
    }
}
