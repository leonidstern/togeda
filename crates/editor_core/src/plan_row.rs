//! The Plan row under the ruler (web plan.ts and planEdit.ts): the person's intent for the song in words, kept in the
//! project's meta `scorePlan` beside what agents write there (chords, energy, cues). Sections' vibe words, marks on
//! phrase lines, one tension line (the `energy` marks), bars locked from Claude. Reading, the edits' numbers and the
//! row's geometry here, as plain JSON in and out; no window. Simpler row B (Leo 2026-11-30): Tension only, no Line or
//! Phrase picker, no "build" label, no miss shading.
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The row's height: sections, marks, then the tension line (planEdit.ts PLAN_H).
pub const H: f32 = 100.0;
/// Where the parts start, from the row's top (canvas.ts planBox): the sections strip ends, the marks strip ends, the
/// tension line's top; its bottom is `BOTTOM` above the row's end.
pub const SECS: f32 = 25.0;
pub const MARKS: f32 = 39.0;
pub const TOP: f32 = 45.0;
pub const BOTTOM: f32 = 5.0;
/// A mark's pin: a square this many px.
pub const PIN: f32 = 7.0;
/// How near (px) a press must be to a point's square to take it.
pub const GRAB: f32 = 6.0;
pub const DEFAULT_PHRASE: i64 = 16;
const PHRASES: [i64; 4] = [4, 8, 16, 32];

/// The row shows when the person turned it on, or, until they choose, when the project has a plan.
pub fn shown(choice: Option<bool>, has_plan: bool) -> bool { choice.unwrap_or(has_plan) }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level { Num(f64), Build }
/// An energy mark: a level from a bar on (until the next), or a build over some bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Energy { pub from: i64, pub to: Option<i64>, pub level: Level }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub energy: Vec<Energy>,
    /// Sections' vibe words by marker id.
    pub vibes: BTreeMap<String, String>,
    /// What changes at a bar ("hats in"), by bar.
    pub marks: Vec<(i64, String)>,
    pub phrase: i64,
    /// Bars left to the person, 1-based inclusive, joined.
    pub locks: Vec<(i64, i64)>,
    /// What `togeda check` heard when an agent last checked (web plan.ts `heard`).
    pub heard: Option<Heard>,
}

/// What an agent's `togeda check` heard: the tension per bar (index 0 is bar 1; None where silent), whether each mark's
/// bar was heard, and when (`at`, ms).
#[derive(Clone, Debug, PartialEq)]
pub struct Heard { pub tension: Vec<Option<f64>>, pub marks: BTreeMap<i64, bool>, pub at: f64 }

fn whole(v: &Value) -> Option<i64> { v.as_f64().filter(|x| x.fract() == 0.0 && x.is_finite()).map(|x| x as i64) }
fn clip60(s: &str) -> String { s.trim().chars().take(60).collect() }

/// The plan's fields as the page reads them (anything unexpected left out).
pub fn read(v: Option<&Value>) -> Plan {
    let mut p = Plan { phrase: DEFAULT_PHRASE, ..Default::default() };
    let Some(Value::Object(m)) = v else { return p };
    if let Some(Value::Object(vb)) = m.get("vibes") {
        for (k, w) in vb { if let Some(s) = w.as_str().map(clip60).filter(|s| !s.is_empty()) { p.vibes.insert(k.clone(), s); } }
    }
    if let Some(Value::Array(ms)) = m.get("marks") {
        p.marks = ms.iter().filter_map(|x| {
            let bar = whole(x.get("bar")?)?;
            let t = clip60(x.get("text")?.as_str()?);
            (bar >= 1 && !t.is_empty()).then_some((bar, t))
        }).collect();
        p.marks.sort_by_key(|m| m.0);
    }
    if let Some(ph) = m.get("phrase").and_then(whole).filter(|x| PHRASES.contains(x)) { p.phrase = ph; }
    p.locks = project::locks::read_locks(v);
    if let Some(h) = m.get("heard").and_then(Value::as_object) {
        if let (Some(Value::Array(t)), Some(at)) = (h.get("tension"), h.get("at").and_then(Value::as_f64)) {
            let marks = match h.get("marks") { Some(Value::Object(o)) => o.iter().filter_map(|(k, v)| Some((k.parse().ok()?, v.as_bool()?))).collect(), _ => BTreeMap::new() };
            p.heard = Some(Heard { tension: t.iter().map(|x| x.as_f64().filter(|n| n.is_finite())).collect(), marks, at });
        }
    }
    if let Some(Value::Array(es)) = m.get("energy") {
        p.energy = es.iter().filter_map(|x| {
            let from = x.get("from")?.as_f64()?;
            let level = match x.get("level")? {
                Value::String(s) if s == "build" => Level::Build,
                l => Level::Num(l.as_f64().filter(|n| (0.0..=10.0).contains(n))?),
            };
            Some(Energy { from: from as i64, to: x.get("to").and_then(whole), level })
        }).collect();
        p.energy.sort_by_key(|e| e.from);
    }
    p
}

/// Whether the stored plan has nothing in it (no chords, energy, cues or any of the page's fields).
pub fn is_empty(v: &Value) -> bool {
    let Value::Object(m) = v else { return true };
    let any = |k: &str| m.get(k).and_then(Value::as_array).is_some_and(|a| !a.is_empty());
    let obj = |k: &str| m.get(k).and_then(Value::as_object).is_some_and(|o| !o.is_empty());
    let p = read(Some(v));
    !any("chords") && !any("energy") && !any("cues") && !any("examples") && p.vibes.is_empty() && p.marks.is_empty() && p.locks.is_empty()
        && !obj("lines") && p.phrase == DEFAULT_PHRASE && m.get("line").and_then(Value::as_str).is_none_or(|l| l == "tension")
}

/// The stored plan changed by `f` (everything `f` leaves is kept as it was): the new value for meta `scorePlan`, or None
/// when nothing is left in it (the key goes).
pub fn edit(stored: Option<&Value>, f: impl FnOnce(&mut Map<String, Value>)) -> Option<Value> {
    let mut m = match stored { Some(Value::Object(m)) => m.clone(), _ => Map::new() };
    f(&mut m);
    for k in ["energy", "marks", "locks"] { if m.get(k).and_then(Value::as_array).is_some_and(Vec::is_empty) { m.remove(k); } }
    if m.get("vibes").and_then(Value::as_object).is_some_and(Map::is_empty) { m.remove("vibes"); }
    let v = Value::Object(m);
    (!is_empty(&v)).then_some(v)
}

fn num(x: f64) -> Value { if x.fract() == 0.0 { json!(x as i64) } else { json!(x) } }
pub fn put_energy(m: &mut Map<String, Value>, es: &[Energy]) {
    let mut es = es.to_vec();
    es.sort_by_key(|e| e.from);
    m.insert("energy".into(), Value::Array(es.iter().map(|e| {
        let mut o = Map::new();
        o.insert("from".into(), json!(e.from));
        if let Some(t) = e.to { o.insert("to".into(), json!(t)); }
        o.insert("level".into(), match e.level { Level::Num(l) => num(l), Level::Build => json!("build") });
        Value::Object(o)
    }).collect()));
}
pub fn put_vibe(m: &mut Map<String, Value>, id: &str, words: &str) {
    let mut vb = match m.get("vibes") { Some(Value::Object(o)) => o.clone(), _ => Map::new() };
    let w = clip60(words);
    if w.is_empty() { vb.remove(id); } else { vb.insert(id.into(), json!(w)); }
    m.insert("vibes".into(), Value::Object(vb));
}
/// A mark at `bar`: replaces the one there; empty words remove it.
pub fn put_mark(m: &mut Map<String, Value>, bar: i64, text: &str) {
    let mut ms = read(Some(&Value::Object(m.clone()))).marks;
    ms.retain(|x| x.0 != bar);
    let t = clip60(text);
    if !t.is_empty() { ms.push((bar, t)); }
    ms.sort_by_key(|x| x.0);
    m.insert("marks".into(), Value::Array(ms.into_iter().map(|(b, t)| json!({ "bar": b, "text": t })).collect()));
}
pub fn put_locks(m: &mut Map<String, Value>, ls: &[(i64, i64)]) {
    m.insert("locks".into(), Value::Array(ls.iter().map(|&(f, t)| json!({ "from": f, "to": t })).collect()));
}

// ---------- Energy ----------

/// Each bar's energy (index 0 is bar 1) for `bars` bars: a level holds until the next mark; a build climbs from the
/// level before it to the level after it, its last bar just under where it lands. NaN where nothing is planned.
pub fn energy_bars(marks: &[Energy], bars: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; bars];
    let nonbuild = |e: &&Energy| matches!(e.level, Level::Num(_));
    let lv = |e: &Energy| match e.level { Level::Num(l) => l, Level::Build => 0.0 };
    let mut cur = marks.iter().find(nonbuild).map_or(5.0, lv);
    for b in 1..=bars as i64 {
        let here = marks.iter().rev().find(|m| m.from <= b && (m.to.is_none() || m.level != Level::Build || b <= m.to.unwrap()));
        match here {
            Some(h) if h.level != Level::Build => { cur = lv(h); out[b as usize - 1] = cur; }
            Some(h) => {
                let end = h.to.unwrap_or(h.from);
                let after = marks.iter().filter(nonbuild).find(|m| m.from > end).map_or(9.0, lv);
                let before = marks.iter().rev().filter(nonbuild).find(|m| m.from < h.from).map_or_else(|| cur.min(after - 3.0), lv);
                let (n, i) = ((end - h.from + 1) as f64, (b - h.from + 1) as f64);
                let l = ((before + (after - before) * i / (n + 1.0)) * 10.0).round() / 10.0;
                out[b as usize - 1] = l;
                if b == end { cur = l; }
            }
            None => out[b as usize - 1] = cur,
        }
    }
    out
}
/// The tension line's corners: a step at each change of level, as (tick, level).
pub fn line(levels: &[f64], tick_of_bar: impl Fn(i64) -> f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    for (i, &lv) in levels.iter().enumerate() {
        if !lv.is_finite() { continue; }
        let b = i as i64 + 1;
        if out.last().is_none_or(|p| p.1 != lv) { out.push((tick_of_bar(b), lv)); }
        out.push((tick_of_bar(b + 1), lv));
    }
    out
}

/// The heard line's corners (web planEdit.ts): a step per bar that has a reading, as (tick, level).
pub fn heard_line(h: &Heard, tick_of_bar: impl Fn(i64) -> f64) -> Vec<(f64, f64)> {
    h.tension.iter().enumerate().filter_map(|(i, v)| v.map(|v| (i as i64 + 1, v))).flat_map(|(b, v)| [(tick_of_bar(b), v), (tick_of_bar(b + 1), v)]).collect()
}
/// A mark the mix missed when an agent last checked.
pub fn missed(h: Option<&Heard>, bar: i64) -> bool { h.and_then(|h| h.marks.get(&bar)) == Some(&false) }
/// Whether the heard reading still shows: only until the next edit (Leo 2026-11-30, "go b"). `base` is where the
/// project stood when this reading first showed here (its `at` and a stamp of the doc), `now` the stamp now.
pub fn heard_fresh(base: &mut Option<(f64, String)>, at: f64, now: &str) -> bool {
    if base.as_ref().is_none_or(|b| b.0 != at) { *base = Some((at, now.to_string())); }
    base.as_ref().is_some_and(|b| b.1 == now)
}

// ---------- Asks ----------

/// How long an ask can stay "working" with no answer (a run that never reported back).
pub const ASK_GIVE_UP_MS: f64 = 10.0 * 60.0 * 1000.0;
/// The seconds the web's landing estimate counts down from (planEdit.ts ASK_S).
pub const ASK_S: i64 = 25;
/// An Ask Claude about bars sent from the row: its comment thread, the bars as ticks, and when (ms).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanAsk { pub thread: String, pub s: f64, pub e: f64, pub at: f64 }
/// Whether Claude is still on it: no answer in the thread and no edit made for it, and not given up on.
pub fn working(a: &PlanAsk, now_ms: f64, answered: bool, edited: bool) -> bool { !answered && !edited && now_ms - a.at < ASK_GIVE_UP_MS }
/// The glow's label: where the edit lands (the next bar line after the estimate) while playing, else the seconds so far.
pub fn work_label(secs: i64, land_bar: Option<i64>) -> String {
    match land_bar {
        Some(b) => format!("Claude working · lands at bar {b} · about {} s", (ASK_S - secs).max(1)),
        None => format!("Claude working · {secs} s"),
    }
}

// ---------- Phrases and locks ----------

/// Phrase lines counted from each section's start: a section starting at bar 5 with phrases of 8 has lines at 5, 13, ...
pub fn phrase_floor(bar: i64, starts: &[i64], phrase: i64) -> i64 {
    let s0 = starts.iter().copied().filter(|&s| s <= bar).max().unwrap_or(1).max(1);
    s0 + (bar - s0).div_euclid(phrase) * phrase
}
/// The next phrase line at or after `bar`.
pub fn phrase_ceil(bar: i64, starts: &[i64], phrase: i64) -> i64 {
    let f = phrase_floor(bar, starts, phrase);
    if f == bar { return bar; }
    starts.iter().copied().filter(|&s| s > bar).fold(f + phrase, i64::min)
}
/// Overlapping or touching locks joined.
pub fn merge_locks(ls: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut v = ls.to_vec();
    v.sort();
    let mut out: Vec<(i64, i64)> = vec![];
    for l in v {
        match out.last_mut() { Some(last) if l.0 <= last.1 + 1 => last.1 = last.1.max(l.1), _ => out.push(l) }
    }
    out
}
/// `ls` with bars `from`-`to` locked (on) or unlocked (off).
pub fn set_lock(ls: &[(i64, i64)], from: i64, to: i64, on: bool) -> Vec<(i64, i64)> {
    if on { return merge_locks(&[ls, &[(from, to)]].concat()); }
    let mut out = vec![];
    for &(f, t) in ls {
        if t < from || f > to { out.push((f, t)); continue; }
        if f < from { out.push((f, from - 1)); }
        if t > to { out.push((to + 1, t)); }
    }
    out
}
pub fn locks_in(ls: &[(i64, i64)], from: i64, to: i64) -> Vec<(i64, i64)> { ls.iter().copied().filter(|l| l.0 <= to && l.1 >= from).collect() }

// ---------- Geometry (row-local y, 0 at the row's top) ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone { Secs, Marks, Line }
pub fn zone(ly: f32) -> Zone { if ly < SECS + 1.0 { Zone::Secs } else if ly < TOP - 1.0 { Zone::Marks } else { Zone::Line } }
/// The line's y for a level 0-10.
pub fn level_y(level: f64) -> f32 {
    let (a, b) = (TOP, H - BOTTOM);
    b - (level.clamp(0.0, 10.0) as f32 / 10.0) * (b - a)
}
/// The level at y, the inverse of `level_y` (not clamped).
pub fn level_at(ly: f32) -> f64 { ((H - BOTTOM - ly) / (H - BOTTOM - TOP)) as f64 * 10.0 }
/// A level as dragged or added: halves, 0-10.
pub fn half(l: f64) -> f64 { ((l * 2.0).round() / 2.0).clamp(0.0, 10.0) }
/// The point nearest (x, y) within GRAB px, of points at (x, y) px.
pub fn nearest(points: impl IntoIterator<Item = (f32, f32)>, x: f32, y: f32) -> Option<usize> {
    let (mut best, mut bd) = (None, GRAB);
    for (i, (px, py)) in points.into_iter().enumerate() {
        let d = (px - x).hypot(py - y);
        if d <= bd { bd = d; best = Some(i); }
    }
    best
}
/// A dragged point's new bar (between its neighbours; only after 4 px sideways) and level (Shift: fine).
#[allow(clippy::too_many_arguments)]
pub fn dragged(bar0: i64, bar_under: i64, dx: f32, level0: f64, dy_up: f32, fine: bool, prev: i64, next: Option<i64>) -> (i64, f64) {
    let bar = if dx.abs() >= 4.0 { bar_under.max(1).min(next.map_or(i64::MAX, |n| n - 1)).max(prev + 1) } else { bar0 };
    let dl = dy_up as f64 / (H - BOTTOM - TOP) as f64 * 10.0 * if fine { 0.2 } else { 1.0 };
    (bar, half(level0 + dl))
}
/// A level as the info bar says it ("7", "6.5").
pub fn fmt(l: f64) -> String { let r = (l * 10.0).round() / 10.0; if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}") } }

const ROOTS: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
const MODES: [(&str, &str); 12] = [("major", "Major"), ("minor", "Minor"), ("dorian", "Dorian"), ("phrygian", "Phrygian"), ("lydian", "Lydian"), ("mixolydian", "Mixolydian"),
    ("locrian", "Locrian"), ("harmonic", "Harmonic Minor"), ("melodic", "Melodic Minor"), ("major-pent", "Major Pentatonic"), ("minor-pent", "Minor Pentatonic"), ("blues", "Blues")];
/// The project's key as the header says it ("A Minor").
pub fn scale_name(root: f64, mode: &str) -> String {
    let r = ROOTS[(root as i64).rem_euclid(12) as usize];
    format!("{r} {}", MODES.iter().find(|m| m.0 == mode).map_or(mode, |m| m.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(from: i64, level: f64) -> Energy { Energy { from, to: None, level: Level::Num(level) } }

    #[test]
    fn reads_and_writes_the_page_fields() {
        let v = json!({ "chords": [1], "energy": [{ "from": 5, "level": 8 }, { "from": 1, "level": 2 }], "vibes": { "a": " dark, dry ", "b": "" },
            "marks": [{ "bar": 9, "text": "hats in" }, { "bar": 0, "text": "no" }], "locks": [{ "from": 3, "to": 4 }, { "from": 5, "to": 6 }], "phrase": 8 });
        let p = read(Some(&v));
        assert_eq!(p.energy, vec![e(1, 2.0), e(5, 8.0)]);
        assert_eq!(p.vibes.get("a").map(String::as_str), Some("dark, dry"));
        assert_eq!(p.vibes.len(), 1);
        assert_eq!(p.marks, vec![(9, "hats in".to_string())]);
        assert_eq!(p.locks, vec![(3, 6)]);
        assert_eq!(p.phrase, 8);
        let out = edit(Some(&v), |m| put_mark(m, 9, "")).unwrap();
        assert!(read(Some(&out)).marks.is_empty());
        assert_eq!(out["chords"], json!([1]), "what agents wrote stays");
    }
    #[test]
    fn heard_reads_and_draws() {
        let v = json!({ "energy": [{ "from": 1, "level": 3 }], "heard": { "tension": [4, null, 6.5, "x"], "marks": { "9": false, "17": true, "z": true }, "at": 1000 } });
        let h = read(Some(&v)).heard.unwrap();
        assert_eq!(h.tension, vec![Some(4.0), None, Some(6.5), None]);
        assert_eq!(h.marks.len(), 2);
        assert!(missed(Some(&h), 9) && !missed(Some(&h), 17) && !missed(Some(&h), 3) && !missed(None, 9));
        assert_eq!(heard_line(&h, |b| b as f64 * 10.0), vec![(10.0, 4.0), (20.0, 4.0), (30.0, 6.5), (40.0, 6.5)]);
        assert!(read(Some(&json!({ "heard": { "tension": [1] } }))).heard.is_none(), "no time, no reading");
        let kept = edit(Some(&v), |m| put_mark(m, 2, "x")).unwrap();
        assert_eq!(kept["heard"]["at"], json!(1000), "an edit leaves the reading as the agent wrote it");
    }
    #[test]
    fn heard_shows_only_until_the_next_edit() {
        let mut base = None;
        assert!(heard_fresh(&mut base, 5.0, "a"));
        assert!(heard_fresh(&mut base, 5.0, "a"));
        assert!(!heard_fresh(&mut base, 5.0, "b"), "the project changed");
        assert!(!heard_fresh(&mut base, 5.0, "b"));
        assert!(heard_fresh(&mut base, 6.0, "b"), "a new reading is fresh again");
    }
    #[test]
    fn an_ask_works_until_answered() {
        let a = PlanAsk { thread: "t".into(), s: 0.0, e: 1.0, at: 1000.0 };
        assert!(working(&a, 2000.0, false, false));
        assert!(!working(&a, 2000.0, true, false) && !working(&a, 2000.0, false, true));
        assert!(!working(&a, 1000.0 + ASK_GIVE_UP_MS, false, false));
        assert_eq!(work_label(7, None), "Claude working · 7 s");
        assert_eq!(work_label(7, Some(13)), "Claude working · lands at bar 13 · about 18 s");
        assert_eq!(work_label(40, Some(13)), "Claude working · lands at bar 13 · about 1 s");
    }
    #[test]
    fn an_empty_plan_goes() {
        let v = edit(None, |m| put_locks(m, &[(1, 2)])).unwrap();
        assert!(edit(Some(&v), |m| put_locks(m, &[])).is_none());
        assert!(edit(None, |m| put_energy(m, &[])).is_none());
    }
    #[test]
    fn energy_levels_hold_and_builds_climb() {
        let l = energy_bars(&[e(1, 2.0), e(5, 8.0)], 8);
        assert_eq!(&l[..], &[2.0, 2.0, 2.0, 2.0, 8.0, 8.0, 8.0, 8.0]);
        let b = energy_bars(&[e(1, 2.0), Energy { from: 3, to: Some(4), level: Level::Build }, e(5, 8.0)], 5);
        assert!(b[2] > 2.0 && b[3] > b[2] && b[3] < 8.0);
        assert_eq!(energy_bars(&[], 2)[0], 5.0);
    }
    #[test]
    fn the_line_steps() {
        let l = line(&[2.0, 2.0, 8.0], |b| b as f64 * 100.0);
        assert_eq!(l, vec![(100.0, 2.0), (200.0, 2.0), (300.0, 2.0), (300.0, 8.0), (400.0, 8.0)]);
    }
    #[test]
    fn phrases_count_from_sections() {
        assert_eq!(phrase_floor(20, &[1], 16), 17);
        assert_eq!(phrase_floor(20, &[1, 5], 8), 13);
        assert_eq!(phrase_ceil(14, &[1, 5], 8), 21);
        assert_eq!(phrase_ceil(14, &[1, 17], 8), 17);
        assert_eq!(phrase_ceil(13, &[1, 5], 8), 13);
    }
    #[test]
    fn locks_join_and_split() {
        assert_eq!(set_lock(&[(1, 4)], 5, 8, true), vec![(1, 8)]);
        assert_eq!(set_lock(&[(1, 8)], 3, 4, false), vec![(1, 2), (5, 8)]);
        assert_eq!(locks_in(&[(1, 2), (5, 8)], 3, 5), vec![(5, 8)]);
    }
    #[test]
    fn a_drag_stays_between_neighbours() {
        assert_eq!(dragged(5, 12, 50.0, 4.0, 0.0, false, 1, Some(9)), (8, 4.0));
        assert_eq!(dragged(5, 12, 2.0, 4.0, 0.0, false, 1, Some(9)), (5, 4.0));
        let (_, l) = dragged(5, 5, 0.0, 4.0, (H - BOTTOM - TOP) / 10.0, false, 1, None);
        assert_eq!(l, 5.0);
        assert_eq!(dragged(5, 5, 0.0, 4.0, 1000.0, false, 1, None).1, 10.0);
    }
    #[test]
    fn geometry_round_trips() {
        for l in [0.0, 2.5, 10.0] { assert!((level_at(level_y(l)) - l).abs() < 1e-3); }
        assert_eq!(zone(10.0), Zone::Secs);
        assert_eq!(zone(30.0), Zone::Marks);
        assert_eq!(zone(60.0), Zone::Line);
        assert_eq!(scale_name(9.0, "minor"), "A Minor");
        assert_eq!(fmt(6.5), "6.5");
        assert_eq!(fmt(7.0), "7");
    }
}
