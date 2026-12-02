//! Bars locked from Claude: sections marked Lock from Claude (marker key `noAgent`), and bars an older project's Plan
//! row locked (meta `scorePlan`.locks, folded into sections on open). `togeda` refuses a run whose print of those bars
//! changed.
use crate::types::Song;
use serde_json::Value;

/// The plan's locked bars (1-based, inclusive), as `readExtra` reads them: whole numbers, from >= 1, to >= from, sorted
/// by start, overlapping or touching ones joined.
pub fn read_locks(score_plan: Option<&Value>) -> Vec<(i64, i64)> {
    let whole = |v: &Value| v.as_f64().filter(|x| x.fract() == 0.0 && x.is_finite()).map(|x| x as i64);
    let Some(Value::Array(list)) = score_plan.and_then(|p| p.get("locks")) else { return vec![] };
    let mut ls: Vec<(i64, i64)> = list.iter().filter_map(|l| Some((whole(l.get("from")?)?, whole(l.get("to")?)?))).filter(|&(f, t)| f >= 1 && t >= f).collect();
    ls.sort_by_key(|l| l.0);
    let mut out: Vec<(i64, i64)> = vec![];
    for l in ls {
        match out.last_mut() { Some(last) if l.0 <= last.1 + 1 => last.1 = last.1.max(l.1), _ => out.push(l) }
    }
    out
}

/// Every section locked from Claude as its bars (1-based, inclusive); the last runs to the end of the project.
pub fn section_locks(s: &Song) -> Vec<(i64, i64)> {
    let Some(map) = s.tempo.as_ref() else { return vec![] };
    let ms = &s.markers;
    ms.iter().enumerate().filter(|(_, m)| m.no_agent).map(|(i, m)| {
        let from = map.bar_at(m.tick).floor() as i64 + 1;
        let to = ms.get(i + 1).map_or(LAST_BAR, |n| (map.bar_at(n.tick).ceil() as i64).max(from));
        (from, to)
    }).collect()
}
/// The last bar a lock on the last section reaches.
pub const LAST_BAR: i64 = 100_000;

/// The project's bars locked from Claude: sections and any older plan locks, joined.
pub fn song_locks(s: &Song) -> Vec<(i64, i64)> {
    let mut all = section_locks(s);
    all.extend(read_locks(s.score_plan.as_ref()));
    all.sort_by_key(|l| l.0);
    let mut out: Vec<(i64, i64)> = vec![];
    for l in all { match out.last_mut() { Some(last) if l.0 <= last.1 + 1 => last.1 = last.1.max(l.1), _ => out.push(l) } }
    out
}

/// What sits in the locked bars as one string: the clips that reach into them (all of each clip) and the automation
/// points inside them. Two prints that differ mean something in those bars changed.
pub fn locked_print(s: &Song, locks: &[(i64, i64)]) -> String {
    if locks.is_empty() { return String::new(); }
    let Some(map) = s.tempo.as_ref() else { return String::new() };
    let ranges: Vec<(f64, f64)> = locks.iter().map(|&(f, t)| (map.tick_of_bar((f - 1) as f64), map.tick_of_bar(t as f64))).collect();
    let inside = |a: f64, b: f64| ranges.iter().any(|r| a < r.1 && b > r.0);
    let mut clips: Vec<String> = s.clips.iter().filter(|c| inside(c.span.s, c.end_tick)).map(|c| {
        // where a clip ends follows the tempo map; its own fields are what a run changed
        let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
        if let Value::Object(m) = &mut v { m.remove("endTick"); }
        v.to_string()
    }).collect();
    clips.sort();
    let mut auto: Vec<String> = s.auto_lanes.iter().map(|l| format!("{}|{}:{}", l.node, l.target, l.pts.iter().filter(|p| inside(p.tick, p.tick + 1.0)).map(|p| format!("{}={}/{}", p.tick, p.v, p.sub)).collect::<Vec<_>>().join(","))).collect();
    auto.sort();
    format!("{}\n{}", clips.join("\n"), auto.join("\n"))
}
