//! The Plan (src/arrange/plan.ts, scripts/headless/plan.ts and generative/score.ts's plan part): the person's intent
//! and the score plan in meta `scorePlan`, read and written as plain JSON, and the view `togeda plan` prints.
use crate::json::*;
use crate::midi::{scale_name, song_scale};
use crate::util::iso;
use anyhow::{bail, Result};
use serde_json::{json, Map, Value};
use togeda_project::types::Song;

// ---------- Energy (tension) ----------

#[derive(Clone, Debug, PartialEq)]
pub enum Level { N(f64), Build }
#[derive(Clone, Debug)]
pub struct EnergyMark { pub from: f64, pub to: Option<f64>, pub level: Level }
impl EnergyMark {
    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("from".into(), json!(self.from));
        if let Some(t) = self.to { m.insert("to".into(), json!(t)); }
        m.insert("level".into(), match self.level { Level::Build => json!("build"), Level::N(x) => json!(x) });
        Value::Object(m)
    }
}
const LEVEL_WORDS: &[(&str, f64)] = &[("silent", 0.0), ("low", 2.0), ("quiet", 2.0), ("break", 3.0), ("mid", 5.0), ("high", 8.0), ("drop", 9.0), ("peak", 10.0), ("full", 10.0)];

fn js_num(t: &str) -> f64 { t.parse().unwrap_or(f64::NAN) }

/// plan.ts parseEnergy: "1=2 3=4 5-8=build 9=9".
pub fn parse_energy(text: &str) -> Result<Vec<EnergyMark>> {
    let mut out = vec![];
    for t in text.split(|c: char| c.is_whitespace() || c == ',').filter(|x| !x.is_empty()) {
        let bad = || anyhow::anyhow!("--energy: \"{t}\" is <bar>=<0-10> or <bar>-<bar>=build");
        let (l, w) = t.split_once('=').ok_or_else(bad)?;
        let (a, b) = match l.split_once('-') { Some((a, b)) => (a, Some(b)), None => (l, None) };
        let digits = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
        if !digits(a) || b.is_some_and(|b| !digits(b)) { return Err(bad()); }
        let wl = w.to_lowercase();
        let word_ok = !wl.is_empty() && wl.bytes().all(|c| c.is_ascii_lowercase());
        let num_ok = { let (i, f) = match wl.split_once('.') { Some((i, f)) => (i, Some(f)), None => (wl.as_str(), None) }; digits(i) && f.is_none_or(digits) };
        if !word_ok && !num_ok { return Err(bad()); }
        let level = if wl == "build" || wl == "rise" { Some(Level::Build) } else if num_ok { Some(Level::N(js_num(&wl))) } else { LEVEL_WORDS.iter().find(|x| x.0 == wl).map(|x| Level::N(x.1)) };
        let ok = match &level { None => false, Some(Level::N(x)) => (0.0..=10.0).contains(x), _ => true };
        if !ok { bail!("--energy: \"{t}\": a level 0-10, build, or {}", LEVEL_WORDS.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")); }
        out.push(EnergyMark { from: js_num(a), to: b.map(js_num), level: level.unwrap() });
    }
    out.sort_by(|x, y| x.from.partial_cmp(&y.from).unwrap());
    Ok(out)
}
fn lvl(m: &EnergyMark) -> Option<f64> { if let Level::N(x) = m.level { Some(x) } else { None } }
fn r1(x: f64) -> f64 { crate::util::round_to(x, 1) }

/// plan.ts energyBars.
pub fn energy_bars(marks: &[EnergyMark], bars: usize) -> (Vec<f64>, Vec<bool>) {
    let (mut level, mut build) = (vec![f64::NAN; bars], vec![false; bars]);
    let mut cur = marks.iter().find_map(lvl).unwrap_or(5.0);
    for b in 1..=bars {
        let bf = b as f64;
        let here = marks.iter().rev().find(|m| m.from <= bf && (m.to.is_none() || m.level != Level::Build || bf <= m.to.unwrap()));
        match here {
            Some(h) if h.level != Level::Build => { cur = lvl(h).unwrap(); level[b - 1] = cur; }
            Some(h) => {
                let end = h.to.unwrap_or(h.from);
                let after = marks.iter().find(|m| m.from > end && m.level != Level::Build).and_then(lvl).unwrap_or(9.0);
                let before = marks.iter().rev().find(|m| m.from < h.from && m.level != Level::Build).and_then(lvl).unwrap_or_else(|| cur.min(after - 3.0));
                let (n, i) = (end - h.from + 1.0, bf - h.from + 1.0);
                level[b - 1] = r1(before + ((after - before) * i) / (n + 1.0));
                build[b - 1] = true;
                if bf == end { cur = level[b - 1]; }
            }
            None => level[b - 1] = cur,
        }
    }
    (level, build)
}

// ---------- The stored plan ----------

pub const PHRASES: [f64; 4] = [4.0, 8.0, 16.0, 32.0];
pub const DEFAULT_PHRASE: f64 = 16.0;

#[derive(Clone, Debug)] pub struct Mark { pub bar: f64, pub text: String }
#[derive(Clone, Debug)] pub struct Lock { pub from: f64, pub to: f64 }
#[derive(Clone, Debug)] pub struct Example { pub word: String, pub from: f64, pub to: f64 }
#[derive(Clone, Debug)] pub struct Heard { pub tension: Vec<Option<f64>>, pub marks: Map<String, Value>, pub at: f64 }
#[derive(Clone, Debug)]
pub struct PagePlan { pub vibes: Vec<(String, String)>, pub marks: Vec<Mark>, pub phrase: f64, pub locks: Vec<Lock>, pub heard: Option<Heard>, pub examples: Vec<Example>, pub energy: Vec<EnergyMark> }

fn int(v: &Value) -> Option<f64> { v.as_f64().filter(|x| x.fract() == 0.0) }
fn slice_u16(s: &str, n: usize) -> String { let u: Vec<u16> = s.encode_utf16().take(n).collect(); String::from_utf16_lossy(&u) }
/// plan.ts wordOf.
pub fn word_of(w: &str) -> String { slice_u16(&w.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" "), 40) }

pub fn stored_plan(s: &Song) -> Map<String, Value> { match &s.score_plan { Some(Value::Object(m)) => m.clone(), _ => Map::new() } }

/// plan.ts mergeLocks.
pub fn merge_locks(ls: &[Lock]) -> Vec<Lock> {
    let mut v = ls.to_vec();
    v.sort_by(|a, b| a.from.partial_cmp(&b.from).unwrap());
    let mut out: Vec<Lock> = vec![];
    for l in v {
        if let Some(last) = out.last_mut() { if l.from <= last.to + 1.0 { last.to = last.to.max(l.to); continue; } }
        out.push(l);
    }
    out
}
fn energy_of(v: Option<&Value>) -> Vec<EnergyMark> {
    let mut out: Vec<EnergyMark> = v.and_then(Value::as_array).map(|l| l.iter().filter_map(|x| {
        let from = x.get("from")?.as_f64()?;
        let level = match x.get("level")? { Value::String(s) if s == "build" => Level::Build, Value::Number(n) => { let n = n.as_f64()?; if !(0.0..=10.0).contains(&n) { return None; } Level::N(n) } _ => return None };
        Some(EnergyMark { from, to: x.get("to").and_then(Value::as_f64), level })
    }).collect()).unwrap_or_default();
    out.sort_by(|a, b| a.from.partial_cmp(&b.from).unwrap());
    out
}
/// plan.ts readPagePlan (readExtra + the line's energy).
pub fn read_page_plan(s: &Song) -> PagePlan { page_plan_of(&stored_plan(s)) }
pub fn page_plan_of(p: &Map<String, Value>) -> PagePlan {
    let mut vibes = vec![];
    if let Some(Value::Object(v)) = p.get("vibes") { for (k, w) in v { if let Some(w) = w.as_str() { if !w.trim().is_empty() { vibes.push((k.clone(), slice_u16(w.trim(), 60))); } } } }
    let mut marks: Vec<Mark> = p.get("marks").and_then(Value::as_array).map(|l| l.iter().filter_map(|m| {
        let bar = int(m.get("bar")?)?; let text = m.get("text")?.as_str()?;
        (bar >= 1.0 && !text.trim().is_empty()).then(|| Mark { bar, text: slice_u16(text.trim(), 60) })
    }).collect()).unwrap_or_default();
    marks.sort_by(|a, b| a.bar.partial_cmp(&b.bar).unwrap());
    let phrase = p.get("phrase").and_then(Value::as_f64).filter(|x| PHRASES.contains(x)).unwrap_or(DEFAULT_PHRASE);
    let locks: Vec<Lock> = p.get("locks").and_then(Value::as_array).map(|l| l.iter().filter_map(|x| {
        let (f, t) = (int(x.get("from")?)?, int(x.get("to")?)?);
        (f >= 1.0 && t >= f).then_some(Lock { from: f, to: t })
    }).collect()).unwrap_or_default();
    let heard = p.get("heard").and_then(|h| {
        let t = h.get("tension")?.as_array()?; let at = h.get("at")?.as_f64()?;
        Some(Heard { tension: t.iter().map(|x| x.as_f64().filter(|v| v.is_finite())).collect(), marks: h.get("marks").and_then(Value::as_object).cloned().unwrap_or_default(), at })
    });
    let examples = p.get("examples").and_then(Value::as_array).map(|l| l.iter().filter_map(|x| {
        let w = x.get("word")?.as_str()?; let (f, t) = (int(x.get("from")?)?, int(x.get("to")?)?);
        (!word_of(w).is_empty() && f >= 1.0 && t >= f).then(|| Example { word: word_of(w), from: f, to: t })
    }).collect()).unwrap_or_default();
    let energy = energy_of(p.get("energy"));
    PagePlan { vibes, marks, phrase, locks: merge_locks(&locks), heard, examples, energy }
}
/// plan.ts planEmpty.
pub fn plan_empty(p: &Map<String, Value>) -> bool {
    let any = |k: &str| p.get(k).and_then(Value::as_array).is_some_and(|a| !a.is_empty());
    let x = read_extra_counts(p);
    !any("chords") && !any("energy") && !any("cues") && !x.0 && !x.1 && !x.2 && !x.3
        && (p.get("phrase").is_none() || p.get("phrase").and_then(Value::as_f64).filter(|x| PHRASES.contains(x)).unwrap_or(DEFAULT_PHRASE) == DEFAULT_PHRASE)
}
fn read_extra_counts(p: &Map<String, Value>) -> (bool, bool, bool, bool) {
    let x = page_plan_of(p);
    (!x.vibes.is_empty(), !x.marks.is_empty(), !x.locks.is_empty(), !x.examples.is_empty())
}

// ---------- The view (togeda plan) ----------

pub struct Section { pub name: String, pub bars: String, pub note: Option<String>, pub locked: bool, pub tension: Option<f64>, pub phase: Option<&'static str> }
pub struct PlanView {
    pub key: Option<String>, pub bpm: f64, pub phrase: f64, pub sections: Vec<Section>, pub tension: String,
    pub marks: Vec<(f64, String, Option<bool>)>, pub locked: Vec<String>, pub words: Vec<(String, String)>, pub examples: Vec<(String, String)>,
    pub heard: Option<(String, Vec<String>)>,
}
fn phase_of(t: Option<f64>, before: Option<f64>, building: bool, lo: f64, hi: f64) -> Option<&'static str> {
    let t = t?;
    if building { return Some("build"); }
    if hi - lo >= 1.0 && t >= hi - 0.5 { return Some("peak"); }
    if let Some(b) = before { if t - b >= 2.0 { return Some("lift"); } if b - t >= 2.0 { return Some("fall"); } }
    if hi - lo >= 1.0 && t <= lo + 0.5 { return Some("low"); }
    Some("steady")
}
/// plan.ts notesWords.
pub fn notes_words(notes: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = notes.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let is_head = |l: &str| { let t = l.trim().trim_start_matches('#').trim_start(); let t = t.strip_suffix(':').map(str::trim_end).unwrap_or(t); t.eq_ignore_ascii_case("words") };
    let Some(at) = lines.iter().position(|l| is_head(l)) else { return vec![] };
    let mut out = vec![];
    for l in &lines[at + 1..] {
        if l.trim().is_empty() { if !out.is_empty() { break; } continue; }
        let s = l.trim_start();
        let s = s.strip_prefix(['-', '•', '*']).map(str::trim_start).unwrap_or(s);
        if let Some((w, m)) = s.split_once(':') {
            if !w.is_empty() && w.encode_utf16().count() <= 40 && !m.is_empty() && !word_of(w).is_empty() { out.push((word_of(w), m.trim().to_string())); }
        }
    }
    out
}
pub fn plan_view(s: &Song, bars: usize) -> PlanView {
    let p = read_page_plan(s);
    let map = s.tempo.as_ref().expect("tempo map");
    let bar_of = |t: f64| (map.bar_at(t) + 1e-9).floor() + 1.0;
    let n = [1.0, bars as f64].into_iter().chain(p.marks.iter().map(|x| x.bar)).chain(p.locks.iter().map(|x| x.to)).chain(p.energy.iter().map(|x| x.to.unwrap_or(x.from))).fold(f64::NEG_INFINITY, f64::max) as usize;
    let eb = (!p.energy.is_empty()).then(|| energy_bars(&p.energy, n));
    let mean = |a: f64, z: f64| -> Option<f64> {
        let (lv, _) = eb.as_ref()?;
        let xs: Vec<f64> = lv[(a as usize - 1).min(lv.len())..(z as usize).min(lv.len())].iter().copied().filter(|x| x.is_finite()).collect();
        (!xs.is_empty()).then(|| r1(xs.iter().sum::<f64>() / xs.len() as f64))
    };
    let mut ms: Vec<_> = s.markers.iter().collect();
    ms.sort_by(|a, b| a.tick.partial_cmp(&b.tick).unwrap());
    let spans: Vec<(usize, f64, f64, Option<f64>)> = ms.iter().enumerate().map(|(i, x)| {
        let a = bar_of(x.tick); let z = ms.get(i + 1).map_or(n as f64, |y| bar_of(y.tick) - 1.0); let z = a.max(z);
        (i, a, z, mean(a, z))
    }).collect();
    let ts: Vec<f64> = spans.iter().filter_map(|x| x.3).collect();
    let (lo, hi) = (ts.iter().copied().fold(f64::INFINITY, f64::min), ts.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    let sections = spans.iter().map(|&(i, a, z, t)| {
        let building = eb.as_ref().is_some_and(|(_, b)| b[(a as usize - 1).min(b.len())..(z as usize).min(b.len())].iter().any(|x| *x));
        Section { name: ms[i].name.clone(), bars: format!("{}-{}", num(a), num(z)), note: ms[i].about.clone().or_else(|| p.vibes.iter().find(|v| v.0 == ms[i].id).map(|v| v.1.clone())), locked: ms[i].no_agent, tension: t, phase: phase_of(t, if i > 0 { spans[i - 1].3 } else { None }, building, lo, hi) }
    }).collect();
    let lvl_s = |m: &EnergyMark| match m.level { Level::Build => "build".to_string(), Level::N(x) => num(x) };
    let tension = p.energy.iter().map(|e| format!("{}={}", match e.to { Some(t) if t != e.from => format!("{}-{}", num(e.from), num(t)), _ => num(e.from) }, lvl_s(e))).collect::<Vec<_>>().join(" ");
    let mut misses = vec![];
    if let (Some(h), Some((lv, _))) = (&p.heard, &eb) {
        let mut run: Option<(usize, usize, f64, f64)> = None;
        let flush = |run: &mut Option<(usize, usize, f64, f64)>, misses: &mut Vec<String>| { if let Some((a, z, pl, he)) = run.take() { misses.push(format!("bars {a}-{z}: planned {}, heard {}", num(r1(pl)), num(r1(he)))); } };
        for b in 1..=n {
            let hv = h.tension.get(b - 1).copied().flatten(); let want = lv[b - 1];
            match hv { Some(x) if want.is_finite() && (x - want).abs() >= 1.5 => {
                if let Some(r) = run.as_mut().filter(|r| r.1 == b - 1) { r.1 = b; } else { flush(&mut run, &mut misses); run = Some((b, b, want, x)); }
            } _ => flush(&mut run, &mut misses) }
        }
        flush(&mut run, &mut misses);
    }
    PlanView {
        key: song_scale(s).map(|x| scale_name(&x)), bpm: crate::util::js_round(s.bpm), phrase: p.phrase, sections, tension,
        marks: p.marks.iter().map(|x| (x.bar, x.text.clone(), p.heard.as_ref().and_then(|h| h.marks.get(&num(x.bar)).and_then(Value::as_bool)))).collect(),
        locked: togeda_project::locks::song_locks(s).iter().map(|&(f, t)| if t >= togeda_project::locks::LAST_BAR { format!("{f}-end") } else { format!("{f}-{t}") }).collect(),
        words: notes_words(&s.notes),
        examples: p.examples.iter().map(|x| (x.word.clone(), format!("{}-{}", num(x.from), num(x.to)))).collect(),
        heard: p.heard.as_ref().map(|h| (iso(h.at).chars().take(16).collect::<String>().replace('T', " "), misses)),
    }
}
pub fn plan_json(v: &PlanView) -> J {
    let on = |x: &Option<String>| x.as_ref().map_or(J::Null, |t| s(t.clone()));
    obj(vec![
        ("key", on(&v.key)), ("bpm", n(v.bpm)), ("phrase", n(v.phrase)),
        ("line", obj(vec![("kind", s("tension")), ("low", s("calm")), ("high", s("intense"))])),
        ("sections", arr(v.sections.iter().map(|x| obj(vec![("name", s(x.name.clone())), ("bars", s(x.bars.clone())), ("note", on(&x.note)), ("locked", J::Bool(x.locked)), ("tension", x.tension.map_or(J::Null, n)), ("phase", x.phase.map_or(J::Null, s))])).collect())),
        ("tension", s(v.tension.clone())),
        ("marks", arr(v.marks.iter().map(|(b, t, h)| obj(vec![("bar", n(*b)), ("text", s(t.clone())), ("heard", h.map_or(J::Null, J::Bool))])).collect())),
        ("locked", arr(v.locked.iter().map(|x| s(x.clone())).collect())),
        ("words", arr(v.words.iter().map(|(w, m)| obj(vec![("word", s(w.clone())), ("means", s(m.clone()))])).collect())),
        ("examples", arr(v.examples.iter().map(|(w, b)| obj(vec![("word", s(w.clone())), ("bars", s(b.clone()))])).collect())),
        ("heard", v.heard.as_ref().map_or(J::Null, |(at, m)| obj(vec![("at", s(at.clone())), ("misses", arr(m.iter().map(|x| s(x.clone())).collect()))]))),
    ])
}
pub fn plan_lines(v: &PlanView) -> Vec<String> {
    let empty = !v.sections.iter().any(|x| x.note.is_some()) && v.tension.is_empty() && v.marks.is_empty() && v.locked.is_empty() && v.words.is_empty() && v.examples.is_empty();
    let key = v.key.as_ref().map_or(String::new(), |k| format!("{k} · "));
    if empty { return vec![format!("no plan yet ({key}{} BPM). The person writes notes for agents on sections: a section named \"Verse @dark, sparse\" (togeda section list shows them).", num(v.bpm))]; }
    let mut out = vec![format!("plan: {key}{} BPM", num(v.bpm))];
    if !v.sections.is_empty() {
        out.push("sections (the person's notes for you after the colon: keep to them):".into());
        for x in &v.sections { out.push(format!("  {} (bars {}){}{}{}{}", x.name, x.bars, x.note.as_ref().map_or(String::new(), |w| format!(": {w}")), if x.locked { " · LOCKED from Claude" } else { "" }, x.tension.map_or(String::new(), |t| format!(" · tension {}", num(t))), x.phase.map_or(String::new(), |p| format!(" · {p}")))); }
    }
    if !v.tension.is_empty() { out.push(format!("tension by bar (0 calm, 10 intense): {}", v.tension)); }
    if !v.marks.is_empty() {
        out.push("what changes where:".into());
        for (b, t, h) in &v.marks { out.push(format!("  bar {}: {t}{}", num(*b), match h { Some(false) => " (NOT HEARD in the last check)", Some(true) => " (heard)", None => "" })); }
    }
    if !v.locked.is_empty() { out.push(format!("locked from Claude: bars {} (leave them alone: a run that changes them is refused)", v.locked.join(", "))); }
    if !v.words.is_empty() { out.push("what the person's words mean (Notes › Words):".into()); for (w, m) in &v.words { out.push(format!("  {w}: {m}")); } }
    if !v.examples.is_empty() { out.push(format!("bars that show what a word means: {} (togeda words <project> measures them)", v.examples.iter().map(|(w, b)| format!("\"{w}\" {b}")).collect::<Vec<_>>().join(", "))); }
    if let Some((at, m)) = &v.heard { out.push(format!("last check ({at} UTC): {}", if m.is_empty() { "tension as planned".to_string() } else { format!("tension missed in {}", m.join("; ")) })); }
    out
}

// ---------- The score plan (generative/score.ts) ----------

const NOTE: [(char, i64); 7] = [('C', 0), ('D', 2), ('E', 4), ('F', 5), ('G', 7), ('A', 9), ('B', 11)];
fn pc(n: i64) -> i64 { n.rem_euclid(12) }
fn note_of(t: &str) -> Option<i64> {
    let mut c = t.chars();
    let l = c.next()?.to_ascii_uppercase();
    let base = NOTE.iter().find(|x| x.0 == l)?.1;
    let acc = match c.next() { None => 0, Some('#') | Some('♯') => 1, Some('b') | Some('♭') => -1, _ => return None };
    if c.next().is_some() { return None; }
    Some(pc(base + acc))
}
const QUALITY: &[(&[&str], &[i64])] = &[
    (&["", "maj", "M", "Δ"], &[0, 4, 7]), (&["m", "min", "-"], &[0, 3, 7]),
    (&["maj7", "M7", "Δ", "Δ7"], &[0, 4, 7, 11]), (&["maj9", "M9", "Δ9"], &[0, 4, 7, 11, 14]), (&["maj13", "M13"], &[0, 4, 7, 11, 14, 21]),
    (&["7"], &[0, 4, 7, 10]), (&["9"], &[0, 4, 7, 10, 14]), (&["11"], &[0, 7, 10, 14, 17]), (&["13"], &[0, 4, 7, 10, 14, 21]),
    (&["m7", "min7", "-7"], &[0, 3, 7, 10]), (&["m9", "min9", "-9"], &[0, 3, 7, 10, 14]), (&["m11", "min11", "-11"], &[0, 3, 7, 10, 14, 17]),
    (&["m6", "min6"], &[0, 3, 7, 9]), (&["6"], &[0, 4, 7, 9]), (&["69", "6/9"], &[0, 4, 7, 9, 14]), (&["mmaj7", "mM7"], &[0, 3, 7, 11]),
    (&["sus2"], &[0, 2, 7]), (&["sus", "sus4"], &[0, 5, 7]), (&["7sus", "7sus4"], &[0, 5, 7, 10]), (&["9sus", "9sus4"], &[0, 5, 7, 10, 14]), (&["maj7sus2", "maj9sus", "maj9sus4"], &[0, 2, 7, 11]),
    (&["add9"], &[0, 4, 7, 14]), (&["madd9", "m(add9)"], &[0, 3, 7, 14]), (&["add11"], &[0, 4, 7, 17]),
    (&["dim"], &[0, 3, 6]), (&["dim7"], &[0, 3, 6, 9]), (&["m7b5", "ø", "ø7"], &[0, 3, 6, 10]), (&["aug", "+"], &[0, 4, 8]), (&["7#5", "7+5"], &[0, 4, 8, 10]), (&["7b9"], &[0, 4, 7, 10, 13]), (&["7#9"], &[0, 4, 7, 10, 15]), (&["7b13", "7#5b9"], &[0, 4, 7, 10, 20]), (&["7#11"], &[0, 4, 7, 10, 18]),
    (&["maj7#11", "M7#11"], &[0, 4, 7, 11, 18]), (&["m7b9"], &[0, 3, 7, 10, 13]), (&["13sus", "13sus4"], &[0, 5, 7, 10, 14, 21]), (&["m/maj9", "mM9"], &[0, 3, 7, 11, 14]),
];
#[derive(Clone, Debug)]
pub struct Harm { pub name: String, pub root: i64, pub tones: Vec<i64>, pub bass: i64 }
/// score.ts parseChord ("Fmaj9", "Bb", "C/E"). The regex's lazy quality takes the shortest split that parses.
pub fn parse_chord(name: &str) -> Option<Harm> {
    let t = name.trim();
    let first = t.chars().next()?;
    if !"ABCDEFGabcdefg".contains(first) { return None; }
    let mut root_len = first.len_utf8();
    if let Some(c) = t[root_len..].chars().next() { if "#b♯♭".contains(c) { root_len += c.len_utf8(); } }
    let root = note_of(&t[..root_len])?;
    let rest = &t[root_len..];
    // (.*?)(?:\/([A-G][#b]?))?$: a trailing "/X" is the bass when it's a note, else part of the quality.
    let (q, bass) = match rest.rfind('/') {
        Some(i) if { let b = &rest[i + 1..]; let mut c = b.chars(); c.next().is_some_and(|x| "ABCDEFGabcdefg".contains(x)) && (c.clone().next().is_none() || (c.next().is_some_and(|x| "#b♯♭".contains(x)) && c.next().is_none())) } => (&rest[..i], Some(&rest[i + 1..])),
        _ => (rest, None),
    };
    let tones = QUALITY.iter().find(|x| x.0.contains(&q))?.1.to_vec();
    let bass = match bass { Some(b) => note_of(b)?, None => root };
    Some(Harm { name: t.to_string(), root, tones, bass })
}
pub fn chord_classes(h: &Harm) -> Vec<i64> { let mut v = vec![h.bass]; for t in &h.tones { let x = pc(h.root + t); if !v.contains(&x) { v.push(x); } } v }
/// score.ts parseChords.
pub fn parse_chords(text: &str, first: f64) -> Result<Vec<(f64, String)>> {
    let mut out = vec![];
    let mut bar = first;
    for t in text.split(|c: char| c.is_whitespace() || c == ',' || c == '|').filter(|x| !x.is_empty()) {
        if let Some((b, c)) = t.split_once('=').filter(|(b, c)| !b.is_empty() && b.bytes().all(|x| x.is_ascii_digit()) && !c.is_empty()) {
            bar = js_num(b);
            if parse_chord(c).is_none() { bail!("--chords: \"{c}\" isn't a chord (Fmaj9, Bb, Am7, Gsus4, C/E…)"); }
            out.push((bar, c.to_string())); bar += 1.0; continue;
        }
        if t == "-" || t == "%" { bar += 1.0; continue; }
        if parse_chord(t).is_none() { bail!("--chords: \"{t}\" isn't a chord (Fmaj9, Bb, Am7, Gsus4, C/E…)"); }
        out.push((bar, t.to_string())); bar += 1.0;
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    Ok(out)
}
#[derive(Clone, Debug)] pub struct Cue { pub at: f64, pub label: Option<String> }
/// score.ts parseCues.
pub fn parse_cues(text: &str) -> Result<Vec<Cue>> {
    let mut out = vec![];
    for t in text.split(|c: char| c.is_whitespace() || c == ',').filter(|x| !x.is_empty()) {
        let mut parts = t.split('=');
        let time = parts.next().unwrap_or(""); let label = parts.next().filter(|x| !x.is_empty()).map(str::to_string);
        let bad = || anyhow::anyhow!("--cues: \"{t}\" is seconds (1.75s), m:ss.s, or with a name (1.75s=title)");
        let body = time.strip_suffix('s').unwrap_or(time);
        let (mins, secs) = match body.split_once(':') { Some((m, s)) => (Some(m), s), None => (None, body) };
        let digits = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
        if mins.is_some_and(|m| !digits(m)) { return Err(bad()); }
        let ok = match secs.split_once('.') { Some((i, f)) => digits(i) && digits(f), None => digits(secs) };
        if !ok { return Err(bad()); }
        out.push(Cue { at: crate::util::round_to(mins.map_or(0.0, |m| js_num(m) * 60.0) + js_num(secs), 3), label });
    }
    out.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap());
    Ok(out)
}
#[derive(Clone, Debug, Default)]
pub struct ScorePlan { pub chords: Vec<(f64, String)>, pub energy: Vec<EnergyMark>, pub cues: Vec<Cue>, pub keep: Map<String, Value> }
/// score.ts readPlan: None when empty.
pub fn read_plan(s: &Song) -> Option<ScorePlan> {
    let Some(Value::Object(p)) = &s.score_plan else { return None };
    let chords = p.get("chords").and_then(Value::as_array).map(|l| l.iter().filter_map(|c| Some((c.get("bar")?.as_f64()?, c.get("chord")?.as_str().filter(|x| parse_chord(x).is_some())?.to_string()))).collect()).unwrap_or_default();
    let energy: Vec<EnergyMark> = p.get("energy").and_then(Value::as_array).map(|l| l.iter().filter_map(|x| {
        let from = x.get("from")?.as_f64()?;
        let level = match x.get("level")? { Value::String(s) if s == "build" => Level::Build, Value::Number(n) => Level::N(n.as_f64()?), _ => return None };
        Some(EnergyMark { from, to: x.get("to").and_then(Value::as_f64), level })
    }).collect()).unwrap_or_default();
    let cues = p.get("cues").and_then(Value::as_array).map(|l| l.iter().filter_map(|c| Some(Cue { at: c.get("at")?.as_f64()?, label: c.get("label").and_then(Value::as_str).map(str::to_string) })).collect()).unwrap_or_default();
    let mut keep = Map::new();
    for k in ["vibes", "marks", "phrase", "locks", "heard", "examples", "line"] { if let Some(v) = p.get(k) { keep.insert(k.into(), v.clone()); } }
    let plan = ScorePlan { chords, energy, cues, keep };
    (!plan_empty(&plan_value(&plan))).then_some(plan)
}
pub fn plan_value(p: &ScorePlan) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("chords".into(), Value::Array(p.chords.iter().map(|(b, c)| json!({"bar": b, "chord": c})).collect()));
    m.insert("energy".into(), Value::Array(p.energy.iter().map(EnergyMark::to_value).collect()));
    m.insert("cues".into(), Value::Array(p.cues.iter().map(|c| { let mut x = Map::new(); x.insert("at".into(), json!(c.at)); if let Some(l) = &c.label { x.insert("label".into(), json!(l)); } Value::Object(x) }).collect()));
    for (k, v) in &p.keep { m.insert(k.clone(), v.clone()); }
    m
}
pub fn chord_at_bar(p: &ScorePlan, bar: f64) -> Option<Harm> {
    let c = p.chords.iter().rev().find(|x| x.0 <= bar).or(p.chords.first())?;
    parse_chord(&c.1)
}
/// score.ts planText.
pub fn plan_text(p: &ScorePlan, bar_of_second: &dyn Fn(f64) -> String) -> Vec<String> {
    let mut out = vec![];
    if !p.chords.is_empty() { out.push(format!("chords: {}", p.chords.iter().map(|(b, c)| format!("{}={c}", num(*b))).collect::<Vec<_>>().join(" "))); }
    if !p.energy.is_empty() { out.push(format!("energy: {}", p.energy.iter().map(|e| format!("{}{}={}", num(e.from), e.to.filter(|t| *t != 0.0).map_or(String::new(), |t| format!("-{}", num(t))), match e.level { Level::Build => "build".into(), Level::N(x) => num(x) })).collect::<Vec<_>>().join(" "))); }
    if !p.cues.is_empty() { out.push(format!("cues: {}", p.cues.iter().map(|c| format!("{}s{} ({})", num(c.at), c.label.as_ref().map_or(String::new(), |l| format!("={l}")), bar_of_second(c.at))).collect::<Vec<_>>().join(", "))); }
    if out.is_empty() { out.push("no score plan yet".into()); }
    out
}
/// The plan as `score --json` gives it: what this run parsed in JS order, the rest as the stored Loro value reads.
pub fn score_plan_json(p: &ScorePlan, raw: Option<&loro::LoroValue>, fresh: [bool; 3], cleared: bool) -> J {
    let stored = |k: &str| -> Option<J> { if cleared { return None; } match raw { Some(loro::LoroValue::Map(m)) => m.get(k).map(loro_j), _ => None } };
    let mut out: Vec<(String, J)> = vec![];
    let chords = arr(p.chords.iter().map(|(b, c)| obj(vec![("bar", n(*b)), ("chord", s(c.clone()))])).collect());
    let energy = energy_j(&p.energy);
    let cues = arr(p.cues.iter().map(|c| { let mut o = vec![("at", n(c.at))]; if let Some(l) = &c.label { o.push(("label", s(l.clone()))); } obj(o) }).collect());
    for (i, (k, built)) in [("chords", chords), ("energy", energy), ("cues", cues)].into_iter().enumerate() {
        out.push((k.into(), if fresh[i] || cleared { built } else { stored(k).unwrap_or(arr(vec![])) }));
    }
    for k in ["vibes", "marks", "phrase", "locks", "heard"] { if let Some(x) = stored(k) { out.push((k.into(), x)); } }
    J::Obj(out)
}

pub fn loro_j(v: &loro::LoroValue) -> J {
    use loro::LoroValue as L;
    match v {
        L::Null => J::Null, L::Bool(b) => J::Bool(*b), L::I64(i) => J::Num(*i as f64), L::Double(d) => J::Num(*d),
        L::String(t) => J::Str(t.to_string()), L::List(l) => J::Arr(l.iter().map(loro_j).collect()),
        L::Map(m) => {
            let int = |k: &str| (k == "0" || (!k.starts_with('0') && !k.is_empty() && k.len() < 10 && k.bytes().all(|c| c.is_ascii_digit()))).then(|| k.parse::<u64>().unwrap());
            let (mut ints, rest): (Vec<_>, Vec<_>) = m.iter().partition(|(k, _)| int(k).is_some());
            ints.sort_by_key(|(k, _)| int(k).unwrap());
            J::Obj(ints.into_iter().chain(rest).map(|(k, x)| (k.clone(), loro_j(x))).collect())
        }
        _ => J::Null,
    }
}

/// A J as Loro stores it, map keys inserted in the J's order (as the JS binding inserts an object's keys).
pub fn j_loro(v: &J) -> loro::LoroValue {
    use loro::LoroValue as L;
    match v {
        J::Null => L::Null, J::Bool(b) => L::Bool(*b), J::Num(x) => togeda_project::edit::lnum(*x), J::Str(t) => L::from(t.as_str()),
        J::Arr(a) => L::List(a.iter().map(j_loro).collect::<Vec<_>>().into()),
        J::Obj(o) => L::Map(o.iter().map(|(k, x)| (k.clone(), j_loro(x))).collect::<Vec<_>>().into()),
    }
}
pub fn j_value(v: &J) -> Value {
    match v {
        J::Null => Value::Null, J::Bool(b) => json!(b), J::Num(x) => json!(x), J::Str(t) => json!(t),
        J::Arr(a) => Value::Array(a.iter().map(j_value).collect()),
        J::Obj(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), j_value(x))).collect()),
    }
}
/// `q[k] = v` on a JS object: an existing key keeps its place, a new one goes last.
pub fn j_set(q: &mut Vec<(String, J)>, k: &str, v: J) { if let Some(x) = q.iter_mut().find(|x| x.0 == k) { x.1 = v; } else { q.push((k.to_string(), v)); } }
pub fn energy_j(e: &[EnergyMark]) -> J { arr(e.iter().map(|e| { let mut o = vec![("from", n(e.from))]; if let Some(t) = e.to { o.push(("to", n(t))); } o.push(("level", match e.level { Level::Build => s("build"), Level::N(x) => n(x) })); obj(o) }).collect()) }

#[derive(Clone, Debug, PartialEq)]
pub struct EnergySection { pub from: f64, pub to: f64, pub level: f64, pub build: bool }
/// plan.ts energySections: runs of bars at one level (or one build).
pub fn energy_sections(marks: &[EnergyMark], bars: usize) -> Vec<EnergySection> {
    let (level, build) = energy_bars(marks, bars);
    let mut out: Vec<EnergySection> = vec![];
    for b in 1..=bars {
        let bf = b as f64;
        let start = marks.iter().any(|m| m.from == bf);
        if let Some(last) = out.last_mut() {
            if !start && build[b - 1] == last.build { last.to = bf; if last.build { last.level = level[b - 1]; } continue; }
        }
        out.push(EnergySection { from: bf, to: bf, level: level[b - 1], build: build[b - 1] });
    }
    out
}
