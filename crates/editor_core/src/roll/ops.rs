//! The roll's gestures as pure functions: snapping to the grid, the plans for moving, resizing and velocity drags,
//! box select, nudge, Draw mode's cells and Quantize (midiTools.ts `transform("quantize")`). They take notes and return
//! notes; `mod.rs` shows them as the draft while the mouse is down and writes them once on release.
use super::layout::{in_scale, snap_to_scale, Geom, Scale};
use project::types::Note;
use project::PPQ;
use std::collections::BTreeSet;

/// The grid step in ticks for a note value (4 is a quarter, 16 a sixteenth); a `t` suffix in the key is a triplet.
pub fn grid_ticks(key: &str) -> f64 {
    let (n, triplet) = match key.strip_suffix('t') { Some(n) => (n, true), None => (key, false) };
    let den: f64 = n.parse().ok().filter(|d: &f64| *d >= 1.0).unwrap_or(16.0);
    let s = PPQ * 4.0 / den;
    if triplet { s * 2.0 / 3.0 } else { s }
}

/// A timeline tick on the grid, counted from the bar lines (`bar` ticks long), unless `free` (Cmd held: where you let go).
pub fn snap_tick(t: f64, step: f64, bar: f64, free: bool) -> f64 {
    if free { return t.round(); }
    let b0 = (t / bar).floor() * bar;
    b0 + ((t - b0) / step).round() * step
}

/// The grid cell a tick falls in, for Draw mode: its start.
pub fn cell_start(t: f64, step: f64, bar: f64) -> f64 {
    let b0 = (t / bar).floor() * bar;
    b0 + ((t - b0) / step).floor() * step
}

fn clamp_v(v: f64) -> i64 { v.round().clamp(1.0, 127.0) as i64 }

/// A new note under the pointer (`x`, `y` in roll px): in the grid cell the pointer is in (Live's and Logic's
/// double-click, EDT-ROLL-1), not the nearest line, unless `free`; `len` ticks long (the last you gave
/// one, else a step), in the scale when Snap to Key is on and `free` is not held.
pub fn new_note(g: &Geom, x: f32, y: f32, step: f64, bar: f64, len: f64, free: bool, scale: Option<&Scale>) -> Note {
    let p = g.pitch_at(y);
    let p = if free { p } else { snap_to_scale(scale, p) };
    let t = if free { g.tick(x).round() } else { cell_start(g.tick(x), step, bar) };
    Note { id: String::new(), p, t: (t - g.shift).max(0.0), d: if len > 0.0 { len } else { step }, v: 100, lk: false, c: None, r: None, off: false, op: None }
}

/// What a move drag plans: `grab` is the note the pointer took; `raw_dt` ticks and `raw_rows` rows is how far the pointer
/// went. The grabbed note's start snaps to the grid and every moved note follows by the same ticks and pitches (none
/// before the clip's start or off the keyboard). The rows count in the rows shown, so a folded roll steps note to note.
pub fn move_notes(moving: &[Note], grab: &Note, raw_dt: f64, raw_rows: i32, g: &Geom, step: f64, bar: f64, free: bool) -> Vec<Note> {
    let start = grab.t + g.shift;
    let mut dt = snap_tick(start + raw_dt, step, bar, free) - start;
    let first = moving.iter().map(|n| n.t).fold(f64::INFINITY, f64::min);
    if first + dt < 0.0 { dt = -first; }
    let i = g.index_of(grab.p) as i32;
    let j = (i + raw_rows).clamp(0, g.list.len() as i32 - 1) as usize;
    let mut dp = g.list[j] as i64 - grab.p;
    let (lo, hi) = (moving.iter().map(|n| n.p).min().unwrap_or(0), moving.iter().map(|n| n.p).max().unwrap_or(0));
    dp = dp.clamp(-lo, 127 - hi);
    moving.iter().map(|n| Note { t: n.t + dt, p: n.p + dp, ..n.clone() }).collect()
}

/// The shortest a note gets: a grid step, or a tick with the grid off.
fn min_len(step: f64, free: bool) -> f64 { if free { 1.0 } else { step } }

/// Dragging a note's right edge: its end snaps to the grid and every selected note gets as much longer or shorter.
pub fn resize_len(moving: &[Note], grab: &Note, raw_end: f64, g: &Geom, step: f64, bar: f64, free: bool) -> Vec<Note> {
    let end = snap_tick(raw_end, step, bar, free);
    let d = (end - (grab.t + g.shift)).max(min_len(step, free)).round();
    let dd = d - grab.d;
    moving.iter().map(|n| Note { d: (n.d + dd).max(min_len(step, free)), ..n.clone() }).collect()
}

/// Dragging a note's left edge: its start snaps and moves, its end stays (the selected notes follow by the same ticks).
pub fn resize_start(moving: &[Note], grab: &Note, raw_start: f64, g: &Geom, step: f64, bar: f64, free: bool) -> Vec<Note> {
    let end = grab.t + grab.d;
    let start = snap_tick(raw_start, step, bar, free) - g.shift;
    let new = start.clamp(0.0, end - min_len(step, free));
    let dt = new - grab.t;
    moving
        .iter()
        .map(|n| {
            let t = (n.t + dt).max(0.0);
            Note { t, d: (n.t + n.d - t).max(min_len(step, free)), ..n.clone() }
        })
        .collect()
}

/// Which lane a stem drag sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane { Velocity, Chance }

/// A lane value (0..1) read off a note.
pub fn lane_of(n: &Note, lane: Lane) -> f64 {
    match lane { Lane::Velocity => (n.v as f64 - 1.0) / 126.0, Lane::Chance => n.c.unwrap_or(1.0) }
}
fn set_lane(n: &Note, lane: Lane, v: f64) -> Note {
    let mut n = n.clone();
    match lane {
        Lane::Velocity => n.v = clamp_v(1.0 + v.clamp(0.0, 1.0) * 126.0),
        // 100 % is stored as no chance at all (noteValue drops c >= 1)
        Lane::Chance => { let c = (v.clamp(0.0, 1.0) * 100.0).round() / 100.0; n.c = (c < 1.0).then_some(c); }
    }
    n
}
/// Dragging the grabbed note's stem to `v` (0..1): it takes the value, the other selected notes move by as much.
pub fn set_lane_value(moving: &[Note], grab: &Note, lane: Lane, v: f64) -> Vec<Note> {
    let delta = v - lane_of(grab, lane);
    moving.iter().map(|n| if n.id == grab.id { set_lane(n, lane, v) } else { set_lane(n, lane, lane_of(n, lane) + delta) }).collect()
}

/// What a lane under the roll shows: a note value (Velocity, Chance) or a controller lane (web RollLane: "vel",
/// "chance", "cc:<lane>").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown { Note(Lane), Cc(String) }

/// The lanes the bar has a button for; any other controller lane shows on More.
pub const BAR_LANES: [&str; 4] = ["vel", "chance", "cc:pb", "cc:1"];

impl Shown {
    pub fn parse(s: &str) -> Option<Shown> {
        match s {
            "vel" => Some(Shown::Note(Lane::Velocity)),
            "chance" => Some(Shown::Note(Lane::Chance)),
            _ => s.strip_prefix("cc:").filter(|l| project::edit::roll::is_cc_lane(l)).map(|l| Shown::Cc(l.to_string())),
        }
    }
    pub fn id(&self) -> String {
        match self { Shown::Note(Lane::Velocity) => "vel".into(), Shown::Note(Lane::Chance) => "chance".into(), Shown::Cc(l) => format!("cc:{l}") }
    }
    pub fn name(&self) -> String {
        match self { Shown::Note(Lane::Velocity) => "Velocity".into(), Shown::Note(Lane::Chance) => "Chance".into(), Shown::Cc(l) => snapshot::cc::cc_name(l) }
    }
    /// The controller lane, if it is one.
    pub fn cc(&self) -> Option<&str> { match self { Shown::Cc(l) => Some(l), _ => None } }
}

/// A lane's button: on shows it (a third replaces the second), off hides it.
pub fn toggle_lane(cur: &[Shown], l: Shown) -> Vec<Shown> {
    if cur.contains(&l) { return cur.iter().filter(|x| **x != l).cloned().collect(); }
    if cur.len() < 2 { let mut v = cur.to_vec(); v.push(l); v } else { vec![cur[0].clone(), l] }
}
/// A lane's name menu picks what lane `at` shows (one lane each: the other place gives it up).
pub fn place_lane(cur: &[Shown], l: Shown, at: usize) -> Vec<Shown> {
    let mut next = cur.to_vec();
    if let Some(o) = next.iter().position(|x| *x == l) { if o != at { next.remove(o); } }
    let at = at.min(next.len());
    if at < next.len() { next[at] = l; } else { next.push(l); }
    let mut out: Vec<Shown> = vec![];
    for x in next { if !out.contains(&x) { out.push(x); } }
    out.truncate(2);
    out
}

/// A stroke drawn over a controller lane: what was there outside the stroke's ticks, and the stroke (thinned when it
/// is written).
pub fn merge_stroke(pts: &[(f64, f64)], stroke: &[(f64, f64)], thin: bool) -> Vec<(f64, f64)> {
    if stroke.is_empty() { return pts.to_vec(); }
    let lo = stroke.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let hi = stroke.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let drawn = if thin { snapshot::cc::thin_cc(stroke, snapshot::cc::THIN_TOL) } else { let mut v = stroke.to_vec(); v.sort_by(|a, b| a.0.total_cmp(&b.0)); v };
    let mut out: Vec<(f64, f64)> = pts.iter().filter(|(t, _)| *t < lo || *t > hi).copied().chain(drawn).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The notes a box takes: any that touch it. `ticks` is the box in timeline ticks, `y0`/`y1` in roll px.
pub fn box_select(notes: &[Note], g: &Geom, ticks: (f64, f64), y0: f32, y1: f32) -> BTreeSet<String> {
    let (a, b) = (ticks.0.min(ticks.1), ticks.0.max(ticks.1));
    let (ya, yb) = (y0.min(y1), y0.max(y1));
    notes
        .iter()
        .filter(|n| {
            let Some(ny) = g.y(n.p) else { return false };
            n.t + g.shift < b && n.t + n.d + g.shift > a && ny < yb && ny + g.row > ya
        })
        .map(|n| n.id.clone())
        .collect()
}

/// The arrow keys: a step in time or `dp` semitones (an octave with Shift), in the scale's steps when Snap to Key is on.
pub fn nudge(moving: &[Note], dt: f64, dp: i64, scale: Option<&Scale>) -> Vec<Note> {
    let (lo, hi) = (moving.iter().map(|n| n.p).min().unwrap_or(0), moving.iter().map(|n| n.p).max().unwrap_or(0));
    let first = moving.iter().map(|n| n.t).fold(f64::INFINITY, f64::min);
    let dt = if first + dt < 0.0 { -first } else { dt };
    let dp = dp.clamp(-lo, 127 - hi);
    moving
        .iter()
        .map(|n| {
            let mut p = n.p + dp;
            if scale.is_some() && dp.abs() == 1 {
                // a semitone key steps to the next pitch in the scale
                let dir = dp.signum();
                p = n.p + dir;
                while (0..=127).contains(&p) && !in_scale(scale, p) { p += dir; }
                p = p.clamp(0, 127);
            }
            Note { t: n.t + dt, p, ..n.clone() }
        })
        .collect()
}

/// Quantize's settings (midiTools.ts: the grid, how far to it, swing and whether ends move too).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantize { pub grid: f64, pub strength: f64, pub swing: f64, pub ends: bool }
impl Quantize {
    pub fn to_grid(grid: f64) -> Quantize { Quantize { grid, strength: 1.0, swing: 0.0, ends: false } }
}
/// Quantize: each note's start moves `strength` of the way to the nearest grid line counted from `origin` (the clip's
/// bar line, in source ticks), odd steps late by up to a third of a step with swing; with `ends` the end moves too.
pub fn quantize(notes: &[Note], q: Quantize, origin: f64) -> Vec<Note> {
    let g = q.grid.max(1.0);
    let k = q.strength.clamp(0.0, 1.0);
    let sw = q.swing.clamp(0.0, 1.0);
    let target = |t: f64| {
        let i = ((t - origin) / g).round();
        origin + i * g + if (i as i64).rem_euclid(2) != 0 { sw * g / 3.0 } else { 0.0 }
    };
    notes
        .iter()
        .map(|n| {
            let t = (n.t + (target(n.t) - n.t) * k).round().max(0.0);
            let end = if q.ends { (n.t + n.d + (target(n.t + n.d) - (n.t + n.d)) * k).round() } else { t + n.d };
            Note { t, d: (end - t).max(1.0), ..n.clone() }
        })
        .collect()
}

/// A groove heard in a reference (`togeda music`): for each 16th of a bar where its hits land against the straight
/// grid (a fraction of a 16th, below 0 early) and how strong they are (0-1; 0 where nothing hit).
#[derive(Clone, Debug, PartialEq)]
pub struct Groove { pub name: String, pub offsets: [f64; 16], pub accents: [f64; 16] }
impl Groove {
    /// midiTools.ts readGroove: a name and 16 offsets and 16 accents, clamped; anything else is not a groove.
    pub fn read(v: &serde_json::Value) -> Option<Groove> {
        let name = v.get("name")?.as_str()?.to_string();
        let arr = |k: &str, lo: f64, hi: f64| -> Option<[f64; 16]> {
            let a = v.get(k)?.as_array()?;
            if a.len() != 16 { return None; }
            let mut out = [0.0; 16];
            for (i, x) in a.iter().enumerate() { out[i] = x.as_f64().filter(|x| x.is_finite())?.clamp(lo, hi); }
            Some(out)
        };
        Some(Groove { name, offsets: arr("offsets", -0.5, 0.5)?, accents: arr("accents", 0.0, 1.0)? })
    }
}
/// Quantize to a groove (pick 55): each note goes to its 16th as the reference played it, `strength` of the way, and
/// its velocity toward that 16th's accent by `feel`. Bars count from `origin`.
pub fn quantize_groove(notes: &[Note], g: &Groove, strength: f64, feel: f64, ends: bool, origin: f64) -> Vec<Note> {
    let g16 = PPQ / 4.0;
    let (k, feel) = (strength.clamp(0.0, 1.0), feel.clamp(0.0, 1.0));
    notes
        .iter()
        .map(|n| {
            let i = ((n.t - origin) / g16).round();
            let slot = (i as i64).rem_euclid(16) as usize;
            let target = origin + (i + g.offsets[slot]) * g16;
            let t = (n.t + (target - n.t) * k).round().max(0.0);
            // Move Ends: the end goes to its own place in the groove (the 16th it lands on), not just along with the start.
            let end = || {
                let e = n.t + n.d;
                let j = ((e - origin) / g16).round();
                let to = origin + (j + g.offsets[(j as i64).rem_euclid(16) as usize]) * g16;
                (e + (to - e) * k).round()
            };
            let a = g.accents[slot];
            let v = if a > 0.0 { (n.v as f64 + (30.0 + 97.0 * a - n.v as f64) * feel).round().clamp(1.0, 127.0) as i64 } else { n.v };
            Note { t, d: if ends { (end() - t).max(1.0) } else { n.d }, v, ..n.clone() }
        })
        .collect()
}

/// The Quantize panel's Groove menu: option values tagged so the grid ("grid") can't be mistaken for a groove named "none".
pub fn groove_option(groove: &Option<String>) -> String { groove.as_ref().map_or("grid".into(), |n| format!("g:{n}")) }
/// The groove a Groove option value picks (None for the grid).
pub fn groove_pick(v: &str) -> Option<String> { v.strip_prefix("g:").map(str::to_string) }

/// The Quantize panel's settings (midiTools.ts toolDefaults, kept per person with the roll's other settings): how far
/// to the grid, swing, whether note ends move, and a groove (by name) with how much of its accents to take.
#[derive(Clone, Debug, PartialEq)]
pub struct QSet { pub strength: f64, pub swing: f64, pub ends: bool, pub groove: Option<String>, pub feel: f64 }
impl Default for QSet { fn default() -> Self { QSet { strength: 1.0, swing: 0.0, ends: false, groove: None, feel: 0.5 } } }
impl QSet {
    /// What Apply does to `notes`: the straight grid with strength and swing, or `groove` when one is picked and found.
    pub fn apply(&self, notes: &[Note], grid: f64, grooves: &[Groove], origin: f64) -> Vec<Note> {
        match self.groove.as_ref().and_then(|n| grooves.iter().find(|g| &g.name == n)) {
            Some(g) => quantize_groove(notes, g, self.strength, self.feel, self.ends, origin),
            None => quantize(notes, Quantize { grid, strength: self.strength, swing: self.swing, ends: self.ends }, origin),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roll::layout::{Geom, RULER};

    const BAR: f64 = 3840.0;
    fn note(id: &str, p: i64, t: f64, d: f64) -> Note { Note { id: id.into(), p, t, d, v: 100, lk: false, c: None, r: None, off: false, op: None } }
    fn geom() -> Geom { Geom { w: 444.0, h: 300.0, row: 10.0, v0: 0.0, ppt: 0.1, list: (0..=127u8).rev().collect(), top: 127 - 72, lane_h: 52.0, lanes: 1, shift: 0.0 } }

    #[test]
    fn grid_values() {
        assert_eq!(grid_ticks("4"), 960.0);
        assert_eq!(grid_ticks("16"), 240.0);
        assert_eq!(grid_ticks("32"), 120.0);
        assert_eq!(grid_ticks("8t"), 480.0 * 2.0 / 3.0);
        assert_eq!(grid_ticks("nonsense"), 240.0, "a sixteenth");
    }

    #[test]
    fn snapping_counts_from_the_bar_line() {
        assert_eq!(snap_tick(1000.0, 240.0, BAR, false), 960.0);
        assert_eq!(snap_tick(1100.0, 240.0, BAR, false), 1200.0);
        assert_eq!(snap_tick(1100.4, 240.0, BAR, true), 1100.0, "Cmd: where you let go");
        assert_eq!(snap_tick(BAR + 130.0, 240.0, BAR, false), BAR + 240.0);
        assert_eq!(snap_tick(-100.0, 240.0, BAR, false), 0.0, "just before the start");
        assert_eq!(cell_start(1100.0, 240.0, BAR), 960.0);
        assert_eq!(cell_start(BAR + 10.0, 240.0, BAR), BAR);
    }

    #[test]
    fn a_new_note_lands_on_the_grid_in_the_key() {
        let g = geom();
        // x for tick 1000, y inside the row of pitch 61 (C sharp; the top row is 72).
        let x = g.x(1000.0);
        let y = RULER + 11.0 * 10.0 + 4.0;
        let n = new_note(&g, x, y, 240.0, BAR, 0.0, false, None);
        assert_eq!((n.p, n.t, n.d, n.v), (61, 960.0, 240.0, 100));
        let c_major = (0, "major".to_string());
        assert_eq!(new_note(&g, x, y, 240.0, BAR, 480.0, false, Some(&c_major)).p, 60, "Snap to Key");
        assert_eq!(new_note(&g, x, y, 240.0, BAR, 480.0, true, Some(&c_major)).p, 61, "Cmd puts it anywhere");
        assert_eq!(new_note(&g, x, y, 240.0, BAR, 480.0, true, None).t, 1000.0);
        assert_eq!(new_note(&g, x, y, 240.0, BAR, 480.0, false, None).d, 480.0, "the last length you gave one");
        let mut shifted = geom();
        shifted.shift = 960.0;
        assert_eq!(new_note(&shifted, x, y, 240.0, BAR, 0.0, false, None).t, 0.0, "in the clip's own ticks, never before 0");
    }

    #[test]
    fn moves_snap_clamp_and_keep_pitches_on_the_keyboard() {
        let g = geom();
        let a = note("a", 60, 960.0, 480.0);
        let b = note("b", 64, 1920.0, 480.0);
        let moved = move_notes(&[a.clone(), b.clone()], &a, 130.0, 0, &g, 240.0, BAR, false);
        assert_eq!((moved[0].t, moved[1].t), (1200.0, 2160.0), "the grabbed note snaps, the rest follow by as much");
        let moved = move_notes(&[a.clone(), b.clone()], &a, -5000.0, 0, &g, 240.0, BAR, false);
        assert_eq!((moved[0].t, moved[1].t), (0.0, 960.0), "nothing before the clip's start");
        let moved = move_notes(&[a.clone(), b.clone()], &a, 0.0, -2, &g, 240.0, BAR, false);
        assert_eq!((moved[0].p, moved[1].p), (62, 66), "two rows up");
        let top = note("t", 127, 0.0, 10.0);
        assert_eq!(move_notes(&[top.clone()], &top, 0.0, -5, &g, 240.0, BAR, false)[0].p, 127);
        // a folded roll steps row to row
        let mut f = geom();
        f.list = vec![72, 67, 64, 60];
        let n = note("n", 64, 0.0, 10.0);
        assert_eq!(move_notes(&[n.clone()], &n, 0.0, -1, &f, 240.0, BAR, false)[0].p, 67);
        assert_eq!(move_notes(&[n.clone()], &n, 0.0, 1, &f, 240.0, BAR, false)[0].p, 60);
    }

    #[test]
    fn resizing_changes_the_end_or_the_start() {
        let g = geom();
        let a = note("a", 60, 960.0, 480.0);
        let r = resize_len(&[a.clone()], &a, 2100.0, &g, 240.0, BAR, false);
        assert_eq!((r[0].t, r[0].d), (960.0, 1200.0), "end on 2160");
        let r = resize_len(&[a.clone()], &a, 0.0, &g, 240.0, BAR, false);
        assert_eq!(r[0].d, 240.0, "never shorter than a step");
        let r = resize_len(&[a.clone()], &a, 1000.0, &g, 240.0, BAR, true);
        assert_eq!(r[0].d, 40.0, "free");
        let r = resize_start(&[a.clone()], &a, 1200.0, &g, 240.0, BAR, false);
        assert_eq!((r[0].t, r[0].d), (1200.0, 240.0), "the end stays at 1440");
        let r = resize_start(&[a.clone()], &a, 5000.0, &g, 240.0, BAR, false);
        assert_eq!((r[0].t, r[0].d), (1200.0, 240.0), "not past the end less a step");
        let r = resize_start(&[a.clone()], &a, -500.0, &g, 240.0, BAR, false);
        assert_eq!((r[0].t, r[0].d), (0.0, 1440.0));
        // two selected notes get the same change in length
        let b = note("b", 62, 2000.0, 100.0);
        let r = resize_len(&[a.clone(), b.clone()], &a, 2160.0, &g, 240.0, BAR, false);
        assert_eq!((r[0].d, r[1].d), (1200.0, 820.0));
    }

    #[test]
    fn stems_set_velocity_and_chance() {
        let a = note("a", 60, 0.0, 10.0);
        let mut b = note("b", 60, 10.0, 10.0);
        b.v = 50;
        let r = set_lane_value(&[a.clone(), b.clone()], &a, Lane::Velocity, 1.0);
        assert_eq!((r[0].v, r[1].v), (127, 77), "the grabbed note takes the value, the other moves by as much");
        let r = set_lane_value(&[a.clone()], &a, Lane::Velocity, 0.0);
        assert_eq!(r[0].v, 1);
        let r = set_lane_value(&[a.clone()], &a, Lane::Chance, 0.25);
        assert_eq!(r[0].c, Some(0.25));
        let r = set_lane_value(&[r[0].clone()], &r[0], Lane::Chance, 1.0);
        assert_eq!(r[0].c, None, "100 % is no chance at all");
        assert!((lane_of(&a, Lane::Velocity) - 99.0 / 126.0).abs() < 1e-9);
    }

    #[test]
    fn box_takes_the_notes_it_touches() {
        let g = geom();
        let ns = vec![note("a", 72, 0.0, 960.0), note("b", 70, 2000.0, 100.0), note("c", 72, 5000.0, 100.0)];
        let ids = box_select(&ns, &g, (500.0, 2050.0), RULER + 1.0, RULER + 30.0);
        assert_eq!(ids.into_iter().collect::<Vec<_>>(), vec!["a", "b"]);
        let ids = box_select(&ns, &g, (4000.0, 6000.0), RULER, RULER + 5.0);
        assert_eq!(ids.into_iter().collect::<Vec<_>>(), vec!["c"]);
        assert!(box_select(&ns, &g, (0.0, 100.0), RULER + 50.0, RULER + 60.0).is_empty());
    }

    #[test]
    fn arrows_nudge() {
        let a = note("a", 60, 240.0, 100.0);
        let r = nudge(&[a.clone()], -480.0, 0, None);
        assert_eq!(r[0].t, 0.0, "not before the start");
        assert_eq!(nudge(&[a.clone()], 0.0, 12, None)[0].p, 72);
        assert_eq!(nudge(&[note("h", 127, 0.0, 1.0)], 0.0, 12, None)[0].p, 127);
        let c_major = (0, "major".to_string());
        assert_eq!(nudge(&[a.clone()], 0.0, 1, Some(&c_major))[0].p, 62, "a semitone steps to the next note of the key");
        assert_eq!(nudge(&[a.clone()], 0.0, -1, Some(&c_major))[0].p, 59);
    }

    #[test]
    fn quantize_moves_starts_to_the_grid() {
        let ns = vec![note("a", 60, 130.0, 100.0), note("b", 60, 500.0, 300.0), note("c", 60, 250.0, 240.0)];
        let q = quantize(&ns, Quantize::to_grid(240.0), 0.0);
        assert_eq!((q[0].t, q[1].t, q[2].t), (240.0, 480.0, 240.0));
        assert_eq!((q[0].d, q[1].d), (100.0, 300.0), "lengths stay");
        let half = quantize(&ns, Quantize { strength: 0.5, ..Quantize::to_grid(240.0) }, 0.0);
        assert_eq!(half[0].t, 185.0);
        let swung = quantize(&ns, Quantize { swing: 1.0, ..Quantize::to_grid(240.0) }, 0.0);
        assert_eq!((swung[0].t, swung[1].t), (240.0 + 80.0, 480.0), "odd steps late by a third of a step");
        let ends = quantize(&ns, Quantize { ends: true, ..Quantize::to_grid(240.0) }, 0.0);
        assert_eq!((ends[0].t, ends[0].d), (240.0, 1.0), "an end on the same line is a tick long");
        // the grid counts from the clip's bar line
        let off = quantize(&[note("o", 60, 130.0, 10.0)], Quantize::to_grid(240.0), 100.0);
        assert_eq!(off[0].t, 100.0);
        // ids, pitches and velocities are untouched
        assert_eq!((q[1].id.as_str(), q[1].p, q[1].v), ("b", 60, 100));
    }

    #[test]
    fn lanes_toggle_and_place() {
        let (v, c, pb) = (Shown::parse("vel").unwrap(), Shown::parse("chance").unwrap(), Shown::parse("cc:pb").unwrap());
        assert_eq!(Shown::parse("cc:120"), None);
        assert_eq!(pb.name(), "Pitch Bend");
        assert_eq!(toggle_lane(&[v.clone()], c.clone()), vec![v.clone(), c.clone()]);
        assert_eq!(toggle_lane(&[v.clone(), c.clone()], pb.clone()), vec![v.clone(), pb.clone()], "a third replaces the second");
        assert_eq!(toggle_lane(&[v.clone(), c.clone()], v.clone()), vec![c.clone()]);
        assert_eq!(place_lane(&[v.clone(), c.clone()], c.clone(), 0), vec![c.clone()], "one lane each");
        assert_eq!(place_lane(&[v.clone()], pb.clone(), 0), vec![pb.clone()]);
    }

    #[test]
    fn a_stroke_replaces_what_it_crosses() {
        let pts = [(0.0, 0.1), (500.0, 0.2), (2000.0, 0.3)];
        let m = merge_stroke(&pts, &[(400.0, 1.0), (600.0, 1.0)], true);
        assert_eq!(m, vec![(0.0, 0.1), (400.0, 1.0), (600.0, 1.0), (2000.0, 0.3)]);
    }

    #[test]
    fn groove_quantize_moves_to_the_reference_and_pulls_velocity() {
        let mut offsets = [0.0; 16]; offsets[1] = 0.25;
        let mut accents = [0.0; 16]; accents[1] = 1.0;
        let g = Groove { name: "Push".into(), offsets, accents };
        let ns = [note("a", 60, 250.0, 100.0)]; // near the second 16th (240)
        let q = quantize_groove(&ns, &g, 1.0, 1.0, false, 0.0);
        assert_eq!(q[0].t, 300.0, "240 + a quarter of a 16th");
        assert_eq!(q[0].v, 127, "feel 1 takes the accent's velocity");
        let half = quantize_groove(&ns, &g, 0.5, 0.0, false, 0.0);
        assert_eq!((half[0].t, half[0].v), (275.0, 100));
        let ends = quantize_groove(&ns, &g, 1.0, 0.0, true, 0.0);
        assert_eq!(ends[0].t + ends[0].d, 301.0, "the end lands on the same line as the start: one tick long");
        let long = quantize_groove(&[note("b", 60, 250.0, 500.0)], &g, 1.0, 0.0, true, 0.0);
        assert_eq!((long[0].t, long[0].t + long[0].d), (300.0, 720.0), "the end (750) goes to its own 16th (720), not stays put");
        let half_end = quantize_groove(&[note("b", 60, 250.0, 500.0)], &g, 0.5, 0.0, true, 0.0);
        assert_eq!(half_end[0].t + half_end[0].d, 735.0, "half way from 750 to 720");
    }

    #[test]
    fn a_groove_named_none_is_not_the_grid() {
        assert_eq!(groove_option(&None), "grid");
        assert_eq!(groove_option(&Some("none".into())), "g:none");
        assert_eq!(groove_pick("grid"), None);
        assert_eq!(groove_pick("g:none"), Some("none".to_string()));
        assert_eq!(groove_pick(&groove_option(&Some("Push".into()))), Some("Push".to_string()));
    }

    #[test]
    fn grooves_are_read_checked() {
        let ok = serde_json::json!({"name":"A","offsets":vec![0.9;16],"accents":vec![0.5;16]});
        assert_eq!(Groove::read(&ok).unwrap().offsets[0], 0.5, "clamped");
        assert!(Groove::read(&serde_json::json!({"name":"A","offsets":vec![0.0;15],"accents":vec![0.0;16]})).is_none());
        assert!(Groove::read(&serde_json::json!({"offsets":vec![0.0;16],"accents":vec![0.0;16]})).is_none());
    }

    #[test]
    fn qset_picks_the_grid_or_the_groove() {
        let ns = [note("a", 60, 250.0, 100.0)];
        let straight = QSet { swing: 1.0, ..QSet::default() }.apply(&ns, 240.0, &[], 0.0);
        assert_eq!(straight[0].t, 240.0 + 80.0, "odd step swung late");
        let missing = QSet { groove: Some("gone".into()), ..QSet::default() }.apply(&ns, 240.0, &[], 0.0);
        assert_eq!(missing[0].t, 240.0, "a groove that's gone falls back to the grid");
    }
}
