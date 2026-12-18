//! Editing the timeline (M3b): hit testing, drag math and the document that writes the edits.
//! No window in here. The pure functions (`hit`, `grid_step`, `snap`, `plan_move`, `plan_trim`) take the timeline view
//! (`project::Project`, what is drawn); `EditDoc` wraps `project::edit::Editor` (named undo steps, per-user undo) and saves
//! back to the `.togeda`. Behavior follows web/src/arrange: the clip's name bar moves it, its edges trim, a click selects.
use anyhow::{Context as _, Result};
use project::edit::{Editor, Env, Move};
use project::types::{Song, Span};
use project::{Project, PPQ};
use crate::rows::{Rows, Slot};
pub use crate::drag_modes::Mode;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Height of a clip's name bar and width of its edge zones, in px (draw.rs paints the same name bar).
pub const NAME_H: f32 = 16.0;
/// Each further line of a wrapped clip name adds this to its name bar.
pub const NAME_LINE: f32 = 13.0;
/// A clip's name bar for a name in `lines` lines.
pub fn name_head(lines: usize) -> f32 { NAME_H + lines.saturating_sub(1) as f32 * NAME_LINE }
/// How far a clip's edge takes a press, each side of the line: `hit::REACH` (Leo 2026-12-04, hit size), inside never more
/// than a third of the clip (`hit::reach_in`).
pub const EDGE_PX: f32 = crate::hit::REACH;
/// The loop corner's width at the right end of an audio clip's name bar, in px, and the narrowest clip that has one
/// (canvas.ts LOOP_GRAB, LOOP_MIN).
pub const LOOP_GRAB: f32 = 17.0;
pub const LOOP_MIN: f32 = 48.0;
/// How near a fade handle, in px, a press grabs it (canvas.ts FADE_GRAB; `hit::REACH` since the hit size rule).
pub const FADE_GRAB: f32 = crate::hit::REACH;
/// A fade handle's center under the clip's name bar (canvas.ts `handleY`): `head` is the name bar's height.
/// A fade handle's centre: on the body's top edge, under the name bar (Leo 2026-12-02, F5: "like corner of square on
/// edge of line"), half over the name bar and half over the waveform.
pub fn fade_handle_y(head: f32) -> f32 { head }
/// A drag held within this many px of the timeline's left or right edge scrolls it (web edgeScroll, Ardour's autoscroll).
pub const EDGE_SCROLL_PX: f32 = 24.0;
/// How many px the view scrolls each frame for a pointer at `x` in a lane area from `left` to `right` px (negative:
/// left; 0: not near an edge). Faster the further out the pointer is; the left edge stops at the start (`can_left`).
pub fn edge_scroll(x: f32, left: f32, right: f32, can_left: bool) -> f32 {
    let over = if x > right - EDGE_SCROLL_PX { x - (right - EDGE_SCROLL_PX) } else if x < left + EDGE_SCROLL_PX && can_left { x - (left + EDGE_SCROLL_PX) } else { 0.0 };
    if over == 0.0 { 0.0 } else { over.signum() * (2.0 + over.abs() * 0.75).min(48.0) }
}
/// The same as a speed in px a second, for a scroll stepped by each frame's own time (60, 120 Hz or a frame late, it
/// moves the same distance in the same time). Past the edge it grows with the distance, up to 2,880 px a second.
pub fn edge_scroll_speed(x: f32, left: f32, right: f32, can_left: bool) -> f32 { edge_scroll(x, left, right, can_left) * 60.0 }
/// How far, in px, a scroll at `speed` (px a second) goes in a frame `dt` seconds after the last: a first frame or one
/// after a stall counts as at most 1/30 s, so a hitch never throws the view.
pub fn edge_scroll_step(speed: f32, dt: Option<f64>) -> f64 { speed as f64 * dt.unwrap_or(1.0 / 120.0).clamp(0.0, 1.0 / 30.0) }
/// How near a fade's curve diamond, in px, a press grabs it.
pub const DIAMOND_GRAB: f32 = crate::hit::REACH;
/// A fade curve's diamond between `a` and `b` (px): halfway along it, kept 6 px clear of the waveform's top and bottom.
pub fn diamond_at(a: f32, b: f32, shape: &project::Shape, top: f32, bottom: f32) -> (f32, f32) {
    crate::gain_env::diamond(a, b, shape, top, bottom)
}
/// A crossfade's shared handle (#849): the beat where its fade-out and fade-in cross, and how loud both are there
/// (0..1). A crossfade whose curves don't overlap (neither clip reaches over the edit) has it at the edit, at 0.
pub fn xfade_handle(x: &project::XFade) -> (f64, f64) {
    let at = |(a, b): (f64, f64), beat: f64, rising: bool| {
        let u = if b - a < 1e-9 { if beat >= b { 1.0 } else { 0.0 } } else { ((beat - a) / (b - a)).clamp(0.0, 1.0) };
        x.shape.gain(if rising { u } else { 1.0 - u })
    };
    let d = |beat: f64| at(x.fin, beat, true) - at(x.out, beat, false);
    let (mut lo, mut hi) = (x.out.0.max(x.fin.0), x.out.1.min(x.fin.1));
    if hi - lo < 1e-9 { return ((x.out.1 + x.fin.0) / 2.0, 0.0); }
    for _ in 0..48 { let m = (lo + hi) / 2.0; if d(m) < 0.0 { lo = m } else { hi = m } }
    let b = (lo + hi) / 2.0;
    (b, at(x.fin, b, true))
}
/// The handle in px within a row: (x from the arrangement's left, y from the row's top), kept 6 px inside the
/// waveform's `top`..`bottom` like a fade's diamond.
pub fn xfade_handle_px(x: &project::XFade, x_beats: f64, ppb: f64, top: f32, bottom: f32) -> (f32, f32) {
    let (b, g) = xfade_handle(x);
    let y = bottom - g as f32 * (bottom - top);
    (((b - x_beats) * ppb) as f32, y.clamp(top + 6.0, (bottom - 6.0).max(top + 6.0)))
}

/// Shortest clip a trim leaves, in beats.
pub const MIN_LEN: f64 = 1.0 / 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone { Name, Body, EdgeL, EdgeR, FadeIn, FadeOut, CurveIn, CurveOut, /** The loop corner at a name bar's right end: drag to repeat the clip. */ Loop,
    /** A crossfade's shared handle where its two curves cross (on the clip after the edit): drag up or down to bend both (#849). */ Crossfade }

#[derive(Debug, Clone, PartialEq)]
pub struct Hit { pub track: usize, pub clip: usize, pub id: String, pub zone: Zone }

/// What the pointer is over. `x` and `y` are relative to the arrangement's top-left corner (right of the headers, under
/// the ruler); the view is its scroll (`x_beats`, `y_px`), zoom and the rows' layout. Later clips are on top.
pub fn hit(tl: &Project, x: f32, y: f32, x_beats: f64, y_px: f32, ppb: f64, rows: &Rows) -> Option<Hit> {
    hit_with(tl, x, y, x_beats, y_px, ppb, rows, &|_| NAME_H)
}

/// `hit` with each clip's name bar as last painted (`head(id)`: taller where a MIDI clip's name wraps).
#[allow(clippy::too_many_arguments)]
pub fn hit_with(tl: &Project, x: f32, y: f32, x_beats: f64, y_px: f32, ppb: f64, rows: &Rows, head: &dyn Fn(&str) -> f32) -> Option<Hit> {
    if x < 0.0 || y < 0.0 { return None; }
    let Some(Slot::Track(ti)) = rows.at(y + y_px) else { return None };
    let t = tl.tracks.get(ti)?;
    let track_h = rows.track_h_of(ti);
    let ty = y + y_px - rows.top(ti); // in the row
    if ty < 0.0 || ty >= track_h { return None; }
    // Outside every clip, the nearest clip edge within reach takes the press (hit size: an edge is a line, its zone
    // is centered on it); inside a clip, that clip's own parts.
    // A crossfade's shared handle lies over both clips: it wins over either's parts.
    let handles = t.clips.iter().enumerate().filter_map(|(ci, c)| c.xfade.as_ref().map(|xf| (ci, xfade_handle_px(xf, x_beats, ppb, head(&c.id), track_h - 2.0))));
    if let Some(ci) = crate::hit::nearest_xy(handles.map(|(ci, (hx, hy))| (ci, hx, hy)), x, ty) {
        return Some(Hit { track: ti, clip: ci, id: t.clips[ci].id.clone(), zone: Zone::Crossfade });
    }
    let mut outside: Option<(usize, Zone, f32)> = None;
    for (ci, c) in t.clips.iter().enumerate().rev() {
        // As drawn: the clip fills its stretch of the grid edge to edge (draw.rs paint_clip).
        let x0 = ((c.start_beats - x_beats) * ppb) as f32;
        let w = (c.len_beats * ppb) as f32;
        if x < x0 || x > x0 + w {
            let (d, zone) = if x < x0 { (x0 - x, Zone::EdgeL) } else { (x - x0 - w, Zone::EdgeR) };
            if d <= EDGE_PX && outside.as_ref().is_none_or(|o| d < o.2) { outside = Some((ci, zone, d)); }
            continue;
        }
        let made = |zone| Some(Hit { track: ti, clip: ci, id: c.id.clone(), zone });
        // Fade handles sit on the waveform's top corners (at the fade's length in) and win over the edges; of the two,
        // the nearer.
        if let Some(([fin, fout], shapes)) = &c.fades {
            let (hin, hout) = (x0 + (*fin * ppb) as f32, x0 + w - (*fout * ppb) as f32);
            // An end that is part of a crossfade has no handle of its own (its shared handle bends it).
            let own = |z: &Zone| if matches!(z, Zone::FadeIn | Zone::CurveIn) { c.xfade.is_none() } else { !c.xf_tail };
            if (ty - fade_handle_y(head(&c.id))).abs() <= FADE_GRAB {
                if let Some(z) = crate::hit::nearest([(Zone::FadeIn, x - hin), (Zone::FadeOut, x - hout)].into_iter().filter(|(z, _)| own(z))) { return made(z); }
            }
            // The curve's diamond, in the middle of a fade at least 16 px long.
            let (top, bottom) = (head(&c.id), track_h - 2.0);
            let diamonds = [(x0, hin, &shapes[0], Zone::CurveIn), (hout, x0 + w, &shapes[1], Zone::CurveOut)].into_iter()
                .filter(|(a, b, _, z)| b - a >= 16.0 && own(z))
                .map(|(a, b, shape, zone)| { let (dx, dy) = diamond_at(a, b, shape, top, bottom); (zone, dx, dy) });
            if let Some(z) = crate::hit::nearest_xy(diamonds, x, ty) { return made(z); }
        }
        let edge = crate::hit::reach_in(w);
        let in_name = ty < head(&c.id);
        // The loop corner: an audio clip with room for it, left of the trim edge; in the name bar the edge and the
        // corner's dot share by nearness.
        let loopable = c.hash.is_some() && !t.midi && w >= LOOP_MIN;
        let dot = x0 + w - LOOP_GRAB / 2.0;
        let edge_r = x > x0 + w - edge && !(loopable && in_name && (x - dot).abs() < x0 + w - x);
        let zone = if x < x0 + edge { Zone::EdgeL } else if edge_r { Zone::EdgeR } else if loopable && in_name && x > x0 + w - LOOP_GRAB { Zone::Loop } else if in_name { Zone::Name } else { Zone::Body };
        return made(zone);
    }
    if let Some((ci, zone, _)) = outside { return Some(Hit { track: ti, clip: ci, id: t.clips[ci].id.clone(), zone }); }
    None
}

/// The grid in beats for a zoom: the smallest of 1/16 beat .. 16 beats that is at least 12 px wide.
pub fn grid_step(ppb: f64) -> f64 {
    let mut s = 1.0 / 16.0;
    while s * ppb < 12.0 && s < 16.0 { s *= 2.0; }
    s
}

pub fn snap(beat: f64, step: f64) -> f64 { (beat / step).round() * step }

/// The track range and fit for a move: (delta in beats, delta in tracks). `grab` is the grabbed clip's start in beats,
/// `raw` how far the pointer moved. Moves by whole `step`s (None: free), so a clip on the grid lands on it and a clip off
/// the grid keeps its distance from it (Pro Tools' Relative Grid, guide "Clips", EDT-GRID-7); keeps every moved clip at
/// or after 0, and gives up the track shift when a MIDI clip would land on an audio track or the other way round.
pub fn plan_move(tl: &Project, sel: &[String], grab: f64, raw_beats: f64, raw_tracks: isize, step: Option<f64>) -> (f64, isize) {
    let mut starts = vec![];
    let mut rows = vec![];
    let sel: HashSet<&str> = sel.iter().map(String::as_str).collect(); // a lookup per clip, not a walk of the selection
    for (ti, t) in tl.tracks.iter().enumerate() {
        for c in &t.clips {
            if sel.contains(c.id.as_str()) { starts.push(c.start_beats); rows.push((ti, t.midi)); }
        }
    }
    if starts.is_empty() { return (0.0, 0); }
    let _ = grab;
    let mut d = match step { Some(s) => snap(raw_beats, s), None => raw_beats };
    let first = starts.iter().cloned().fold(f64::INFINITY, f64::min);
    if first + d < 0.0 { d = -first; }
    let n = tl.tracks.len() as isize;
    let lo = rows.iter().map(|r| r.0 as isize).min().unwrap();
    let hi = rows.iter().map(|r| r.0 as isize).max().unwrap();
    let mut dt = raw_tracks.clamp(-lo, n - 1 - hi);
    // A group's or VCA's row holds no clips: a move passes over it only.
    let fits = |dt: isize| rows.iter().all(|&(ti, midi)| { let t = &tl.tracks[(ti as isize + dt) as usize]; t.midi == midi && !t.group && !t.vca });
    while dt != 0 && !fits(dt) { dt -= dt.signum(); }
    (d, dt)
}

/// Live: a move dragged past the last track (`raw_tracks` further down than the lowest picked clip's track can go)
/// drops the clips on new tracks there.
pub fn past_last(tl: &Project, sel: &[String], raw_tracks: isize) -> bool {
    let sel: HashSet<&str> = sel.iter().map(String::as_str).collect();
    let hi = tl.tracks.iter().enumerate().filter(|(_, t)| t.clips.iter().any(|c| sel.contains(c.id.as_str()))).map(|(i, _)| i as isize).max();
    hi.is_some_and(|hi| hi + raw_tracks > tl.tracks.len() as isize - 1)
}

/// A trim: the new edge in beats. `Left` moves the start (the audio stays where it is), `Right` the end.
pub fn plan_trim(start: f64, len: f64, zone: Zone, raw_beats: f64, step: Option<f64>) -> f64 {
    let end = start + len;
    match zone {
        Zone::EdgeL => {
            let e = match step { Some(s) => snap(start + raw_beats, s), None => start + raw_beats };
            // A clip shorter than MIN_LEN that ends before MIN_LEN (a frame at the project's start) has no room to
            // trim its start into: it stays (clamp's min > max panicked; monkey 2026-12-04, roll seed 51).
            if end - MIN_LEN < 0.0 { return start; }
            e.clamp(0.0, end - MIN_LEN)
        }
        _ => {
            let e = match step { Some(s) => snap(end + raw_beats, s), None => end + raw_beats };
            e.max(start + MIN_LEN)
        }
    }
}

/// A drag in progress: what was grabbed and how far the pointer went.
#[derive(Debug, Clone)]
pub struct DragSpec {
    pub zone: Zone,
    /// The clips that move (the selection when the grabbed clip is in it).
    pub ids: Vec<String>,
    pub grab_id: String,
    pub grab_start: f64,
    pub grab_len: f64,
    pub raw_beats: f64,
    pub raw_tracks: isize,
    pub step: Option<f64>,
    /// Marks an edge snaps to when it comes within `mark_tol` beats (the picture's cut marks, with Snap on).
    pub marks: Vec<f64>,
    pub mark_tol: f64,
    /// Slip or stretch (Control+Cmd, Ctrl+Shift off a Mac) instead of a move or trim.
    pub mode: Mode,
    /// How far the pointer went down, in px (a fade diamond bends by it), and whether it is Shift (finer).
    pub raw_dy: f32,
    pub fine: bool,
}

/// How near a cut mark, in pixels, a dragged edge snaps to it.
pub const MARK_PX: f32 = 8.0;
/// How far an Option-drag moves before it copies (a plain drag: 3 px). Ardour's 12: an Option-click with a shaky
/// hand selects, it doesn't copy.
pub const COPY_PX: f32 = 12.0;

/// The nearest mark within `tol` of `beat`.
pub fn near_mark(beat: f64, marks: &[f64], tol: f64) -> Option<f64> {
    marks.iter().copied().filter(|m| (m - beat).abs() <= tol).min_by(|a, b| (a - beat).abs().total_cmp(&(b - beat).abs()))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    Move { dbeats: f64, dtracks: isize },
    /// The new start (left) or end (right) of the grabbed clip, in beats.
    Trim { left: bool, edge: f64 },
    /// The grabbed clip's fade in or out, its new length in beats (never past the other fade).
    Fade { fade_in: bool, beats: f64 },
    /// A fade's curve diamond dragged: the new shape.
    Bend { fade_in: bool, shape: project::Shape },
    /// A crossfade's shared handle dragged up or down: both curves' new shape (#849).
    XBend { shape: project::Shape },
    /// Slip: the audio slides `dbeats` under the clips (the selected ones).
    Slip { dbeats: f64 },
    /// Stretch (TCE Trim): the new start or end of the grabbed clip, its audio warped to fit.
    Stretch { left: bool, edge: f64 },
    /// Rolling edit: the edge the grabbed clip and its neighbor share, in beats.
    Roll { left: bool, edge: f64 },
    /// The loop corner: the clip repeats end to end up to this beat.
    Repeat { end: f64 },
}

pub fn plan(tl: &Project, d: &DragSpec) -> Plan {
    match (d.mode, d.zone) {
        (Mode::Slip, _) => return Plan::Slip { dbeats: d.raw_beats },
        (Mode::Roll, Zone::EdgeL | Zone::EdgeR) => {
            let left = d.zone == Zone::EdgeL;
            let mut edge = plan_trim(d.grab_start, d.grab_len, d.zone, d.raw_beats, d.step);
            // The neighbor keeps a sliver too.
            if let Some(n) = roll_neighbor(tl, &d.grab_id, d.grab_start, d.grab_len, left) {
                edge = if left { edge.max(n.start_beats + MIN_LEN) } else { edge.min(n.start_beats + n.len_beats - MIN_LEN) };
            }
            return Plan::Roll { left, edge };
        }
        (Mode::StretchL | Mode::StretchR, _) => {
            let left = d.mode == Mode::StretchL;
            let raw = if left { d.grab_start } else { d.grab_start + d.grab_len } + d.raw_beats;
            let edge = match near_mark(raw, &d.marks, d.mark_tol) {
                Some(m) => plan_trim(d.grab_start, d.grab_len, if left { Zone::EdgeL } else { Zone::EdgeR }, m - (raw - d.raw_beats), None),
                None => plan_trim(d.grab_start, d.grab_len, if left { Zone::EdgeL } else { Zone::EdgeR }, d.raw_beats, d.step),
            };
            return Plan::Stretch { left, edge };
        }
        _ => {}
    }
    match d.zone {
        Zone::Crossfade => {
            let c = tl.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == d.grab_id);
            let now = c.and_then(|c| c.xfade.as_ref().map(|x| x.shape.clone())).unwrap_or(project::Shape::Eqp);
            Plan::XBend { shape: crate::gain_env::bend_shape(&now, d.raw_dy, d.fine) }
        }
        Zone::CurveIn | Zone::CurveOut => {
            let fade_in = d.zone == Zone::CurveIn;
            let c = tl.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == d.grab_id);
            let now = c.and_then(|c| c.fades.as_ref().map(|f| f.1[if fade_in { 0 } else { 1 }].clone())).unwrap_or(project::Shape::Lin);
            Plan::Bend { fade_in, shape: crate::gain_env::bend_shape(&now, d.raw_dy, d.fine) }
        }
        Zone::FadeIn | Zone::FadeOut => {
            let fade_in = d.zone == Zone::FadeIn;
            let c = tl.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == d.grab_id);
            let [fin, fout] = c.and_then(|c| c.fades.as_ref().map(|f| f.0)).unwrap_or([0.0, 0.0]);
            let (now, other) = if fade_in { (fin, fout) } else { (fout, fin) };
            let beats = (now + if fade_in { d.raw_beats } else { -d.raw_beats }).clamp(0.0, (d.grab_len - other).max(0.0));
            Plan::Fade { fade_in, beats }
        }
        Zone::Loop => Plan::Repeat { end: crate::clip_edit::repeat_end(d.grab_start, d.grab_len, d.raw_beats, d.step) },
        Zone::EdgeL | Zone::EdgeR => {
            let left = d.zone == Zone::EdgeL;
            let raw = if left { d.grab_start } else { d.grab_start + d.grab_len } + d.raw_beats;
            let edge = match near_mark(raw, &d.marks, d.mark_tol) {
                // The trim's own limits still hold (plan_trim with the mark as the pointer).
                Some(m) => plan_trim(d.grab_start, d.grab_len, d.zone, m - (raw - d.raw_beats), None),
                None => plan_trim(d.grab_start, d.grab_len, d.zone, d.raw_beats, d.step),
            };
            Plan::Trim { left, edge }
        }
        _ => {
            // The grabbed clip's start or end on a cut mark wins over the grid.
            let (s0, e0) = (d.grab_start + d.raw_beats, d.grab_start + d.grab_len + d.raw_beats);
            let to = near_mark(s0, &d.marks, d.mark_tol).map(|m| m - d.grab_start).or_else(|| near_mark(e0, &d.marks, d.mark_tol).map(|m| m - d.grab_start - d.grab_len));
            let (dbeats, dtracks) = match to {
                Some(raw) => plan_move(tl, &d.ids, d.grab_start, raw, d.raw_tracks, None),
                None => plan_move(tl, &d.ids, d.grab_start, d.raw_beats, d.raw_tracks, d.step),
            };
            Plan::Move { dbeats, dtracks }
        }
    }
}

/// The clip whose end meets the grabbed clip's start (`left`) or whose start meets its end, on the same track.
pub fn roll_neighbor<'a>(tl: &'a Project, id: &str, start: f64, len: f64, left: bool) -> Option<&'a project::Clip> {
    let t = tl.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == id))?;
    t.clips.iter().find(|c| c.id != id && !c.lock && (if left { c.start_beats + c.len_beats - start } else { c.start_beats - (start + len) }).abs() < 1e-4)
}

/// Shift-click with Live's keys: every clip from the first picked (`anchor`) to the clicked one (`to`), across the
/// tracks between them and the time from the earliest start to the latest end of the two, in track order.
pub fn clips_between(tl: &Project, anchor: &str, to: &str) -> Vec<String> {
    let at = |id: &str| tl.tracks.iter().enumerate().find_map(|(ti, t)| t.clips.iter().find(|c| c.id == id).map(|c| (ti, c.start_beats, c.start_beats + c.len_beats)));
    let (Some(a), Some(b)) = (at(anchor), at(to)) else { return vec![to.to_string()] };
    let (r0, r1, s, e) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.2.max(b.2));
    tl.tracks[r0..=r1].iter().flat_map(|t| t.clips.iter().filter(|c| c.start_beats < e - 1e-9 && c.start_beats + c.len_beats > s + 1e-9).map(|c| c.id.clone())).collect()
}

/// Where the dragged clips would land: (track row, start, length) in beats.
pub fn ghosts(tl: &Project, d: &DragSpec, p: &Plan) -> Vec<(usize, f64, f64)> {
    let mut out = vec![];
    let ids: HashSet<&str> = if matches!(p, Plan::Move { .. }) { d.ids.iter().map(String::as_str).collect() } else { HashSet::new() };
    for (ti, t) in tl.tracks.iter().enumerate() {
        for c in &t.clips {
            match p {
                Plan::Move { dbeats, dtracks } if ids.contains(c.id.as_str()) => out.push(((ti as isize + dtracks) as usize, c.start_beats + dbeats, c.len_beats)),
                Plan::Roll { left, edge } if c.id == d.grab_id => out.push(if *left { (ti, *edge, c.start_beats + c.len_beats - edge) } else { (ti, c.start_beats, edge - c.start_beats) }),
                Plan::Roll { left, edge } if roll_neighbor(tl, &d.grab_id, d.grab_start, d.grab_len, *left).is_some_and(|n| n.id == c.id) => {
                    out.push(if *left { (ti, c.start_beats, edge - c.start_beats) } else { (ti, *edge, c.start_beats + c.len_beats - edge) })
                }
                Plan::Repeat { end } if c.id == d.grab_id => out.extend(crate::clip_edit::repeat_places(c.start_beats, c.len_beats, *end).into_iter().map(|(s, l)| (ti, s, l))),
                Plan::Trim { left: true, edge } | Plan::Stretch { left: true, edge } if c.id == d.grab_id => out.push((ti, *edge, c.start_beats + c.len_beats - edge)),
                Plan::Trim { left: false, edge } | Plan::Stretch { left: false, edge } if c.id == d.grab_id => out.push((ti, c.start_beats, edge - c.start_beats)),
                _ => {}
            }
        }
    }
    out
}

/// Where the grabbed clip itself would land, for others to see (web main.tsx `setPresence({ drag })`): its track row,
/// start and length in beats, and whether it only moves (its source stays as it is) rather than trims or stretches.
/// None for drags that don't place the clip (fades, slips, repeats).
pub fn grabbed(tl: &Project, d: &DragSpec, p: &Plan) -> Option<(usize, f64, f64, bool)> {
    let (ti, c) = tl.tracks.iter().enumerate().find_map(|(ti, t)| t.clips.iter().find(|c| c.id == d.grab_id).map(|c| (ti, c)))?;
    let (s, e) = (c.start_beats, c.start_beats + c.len_beats);
    Some(match *p {
        Plan::Move { dbeats, dtracks } => ((ti as isize + dtracks).max(0) as usize, s + dbeats, c.len_beats, true),
        Plan::Roll { left: true, edge } | Plan::Trim { left: true, edge } | Plan::Stretch { left: true, edge } => (ti, edge, e - edge, false),
        Plan::Roll { left: false, edge } | Plan::Trim { left: false, edge } | Plan::Stretch { left: false, edge } => (ti, s, edge - s, false),
        _ => return None,
    })
}

/// The selected clips: in the order they were picked (the first is the lead), with a set beside the list so asking
/// "is this clip selected" never walks it (a drag asks for every clip on every pointer move). Views share `set()`.
#[derive(Debug, Clone, Default)]
pub struct Selection { ids: Vec<String>, set: Arc<HashSet<String>> }

impl Selection {
    pub fn ids(&self) -> &[String] { &self.ids }
    /// The same clips as a set, cheap to hand to a painter (one shared allocation until the selection changes).
    pub fn set(&self) -> Arc<HashSet<String>> { self.set.clone() }
    pub fn contains(&self, id: &str) -> bool { self.set.contains(id) }
    pub fn len(&self) -> usize { self.ids.len() }
    pub fn is_empty(&self) -> bool { self.ids.is_empty() }
    fn reset(&mut self) { self.set = Arc::new(self.ids.iter().cloned().collect()); }
    pub fn replace(&mut self, ids: Vec<String>) { self.ids = ids; self.reset(); }
    pub fn clear(&mut self) { if !self.ids.is_empty() { self.replace(vec![]); } }
    /// Takes the clips out (Delete): the selection is empty after.
    pub fn take(&mut self) -> Vec<String> { let ids = std::mem::take(&mut self.ids); self.reset(); ids }
    /// Shift-click: adds the clip, or removes it when it was selected. True when it is selected after.
    pub fn toggle(&mut self, id: &str) -> bool {
        let on = !self.contains(id);
        if on { self.ids.push(id.to_string()); } else { self.ids.retain(|i| i != id); }
        self.reset();
        on
    }
    /// Drops clips that are gone. True when something was dropped.
    pub fn keep(&mut self, mut have: impl FnMut(&str) -> bool) -> bool {
        let n = self.ids.len();
        self.ids.retain(|i| have(i));
        let changed = self.ids.len() != n;
        if changed { self.reset(); }
        changed
    }
}

/// The project being edited: the `Editor`, the file it saves to, and the parts of the `.togeda` the editor doesn't hold.
pub struct EditDoc {
    pub ed: Editor,
    pub path: PathBuf,
    pub name: String,
    project: Option<String>,
    plugins: Arc<BTreeMap<String, Vec<u8>>>,
    /// Versions kept in the .togeda (versions.json), newest last; deleted ones are kept with `deleted`; an older file's
    /// auto versions are dropped when it is read (no auto versions since Leo 2026-12-03).
    pub versions: Vec<project::types::LocalVersion>,
    /// The app's data folder, when this window records its peers there (`set_peer_record`).
    peer_dir: Option<PathBuf>,
    /// (doc, peer) pairs already written to the record.
    peers_done: std::cell::RefCell<HashSet<(String, loro::PeerID)>>,
    /// `agent_edits` as last read, and the history it was read from: reading it walks every change and the person's
    /// peers file, 90 ms of each edit on o11 Spot (Leo 2026-12-05, speed pick 4: Split from the menu). The person's
    /// own edits since add no agent's run, so only another peer's changes read it again.
    agent_kept: std::cell::RefCell<Option<(loro::VersionVector, Arc<Vec<project::edit::agent_edits::AgentEdit>>)>>,
    /// Edits not yet in the hidden copy of unsaved edits (`unsaved_path`); the window writes it after every edit.
    pub dirty: bool,
    /// That write was handed to another thread (`save_job`) and the copy may not hold it yet.
    pub behind: bool,
    /// The song's and comments' versions the file held at the last Save (or when it opened): anything newer is
    /// unsaved (explicit save, Leo 2026-12-03: the file changes only on File › Save, as in Logic and Pro Tools).
    saved_vv: (loro::VersionVector, loro::VersionVector),
    /// Saves done since the project opened: the online copy goes up after each (crates/app push.rs watches it).
    pub saves_done: u64,
    /// A part of the file outside the two docs changed since the last Save (versions, plug-in settings, the id).
    pub parts_changed: bool,
    /// Held while the hidden copy is written (the window's thread or a job): one writer, newest wins (`saves`).
    copy_lock: Arc<Mutex<()>>,
    /// The file as this window last wrote or read it (time and size): anything else on disk is another writer's.
    wrote: Arc<Mutex<Stamp>>,
    /// Counts this window's saves from the doc: a job made before one of them would write an older song over it.
    saves: Arc<AtomicU64>,
    /// The project's first changes (those with nothing before them): a file that doesn't hold one is another project's.
    roots: Vec<loro::ID>,
    /// Set when the file at the path isn't this project's (or can't be read): nothing is written over it until it is.
    held: Option<String>,
    /// Ids this project had before `set_project_id` (Put Online, Open as New): the file may still carry one.
    was: Vec<String>,
    /// The plug-in settings each version names, by its mark (read once: a version never changes).
    version_plugins: std::cell::RefCell<std::collections::HashMap<String, Rc<BTreeSet<String>>>>,
    /// Where the edits were last written while the file was held (`recovery_path`).
    pub recovered: Option<PathBuf>,
    /// Why the file can't be written where it is (deeper recs 9: a locked file, a read-only disk): edits stay in the
    /// window, nothing is written there, and Save a Copy… (`save_copy`) keeps them somewhere Togeda can write.
    read_only: Option<String>,
}

/// Saving a read-only project (deeper recs 9): its file is left as it is.
#[derive(Debug)]
pub struct ReadOnly(pub String);
impl std::fmt::Display for ReadOnly {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Not saved: the project is read-only ({}). Use File › Save As… to keep your edits", self.0) }
}
impl std::error::Error for ReadOnly {}

/// The file at a project's path holds another project (or nothing readable). Togeda leaves it as it is and stops
/// saving there (web songMerge.ts `sameProject`, songFolder.ts `held`).
#[derive(Debug)]
pub struct NotThisProject(pub String);
impl std::fmt::Display for NotThisProject { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) } }
impl std::error::Error for NotThisProject {}

/// The changes of `doc` with nothing before them.
fn roots_of(doc: &loro::LoroDoc) -> Vec<loro::ID> {
    let tips: Vec<loro::ID> = doc.oplog_frontiers().iter().collect();
    let mut roots = vec![];
    let _ = doc.travel_change_ancestors(&tips, &mut |c| { if c.deps.is_empty() { roots.push(c.id); } std::ops::ControlFlow::Continue(()) });
    roots
}

/// The song file is this project: its history has the project's start. A doc with no history takes any file.
pub fn same_project(roots: &[loro::ID], song: &[u8]) -> bool {
    if roots.is_empty() { return true; }
    let Ok(meta) = loro::LoroDoc::decode_import_blob_meta(song, false) else { return false };
    roots.iter().any(|r| meta.partial_end_vv.get(&r.peer).is_some_and(|&n| n > r.counter))
}


/// The same, also keeping the settings `versions` names (read only when some setting would be dropped): the settings
/// a version's plug-ins had, so Preview, Restore Version and Bring Back Tracks find them after the project reopens.
pub fn used_plugins_keeping(doc: &loro::LoroDoc, song: &project::Song, all: &BTreeMap<String, Vec<u8>>, versions: impl FnOnce() -> BTreeSet<String>) -> BTreeMap<String, Vec<u8>> {
    let used: HashSet<&str> = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter())
        .flat_map(|t| t.fx.iter()).filter_map(|s| s.state_hash.as_deref()).collect();
    // Everything the inserts name is kept; when some setting isn't among them, the whole song is read for the
    // places the inserts don't cover (racks, Session View, project settings) before it is dropped.
    if all.keys().all(|h| used.contains(h.as_str())) { return all.clone(); }
    let mut elsewhere = BTreeSet::new();
    { use loro::ToJson; crate::share::hashes_under(&doc.get_deep_value().to_json_value(), &["sh"], &mut elsewhere); }
    let kept = |h: &str| used.contains(h) || elsewhere.contains(h);
    let versions = if all.keys().all(|h| kept(h)) { BTreeSet::new() } else { versions() };
    all.iter().filter(|(h, _)| kept(h) || versions.contains(h.as_str())).map(|(h, b)| (h.clone(), b.clone())).collect()
}

/// The hidden copy of a project's edits since its last Save, beside its file: `.<file name>.unsaved` (not a .togeda,
/// so nothing that lists projects or backups takes it). Written after every edit, removed by Save and Don't Save;
/// after a crash the next launch offers it (crash.rs), and agents read it while the window has unsaved edits.
pub fn unsaved_path(file: &Path) -> PathBuf {
    let name = file.file_name().map_or_else(|| "project.togeda".to_string(), |n| n.to_string_lossy().to_string());
    file.parent().unwrap_or(Path::new(".")).join(format!(".{name}.unsaved"))
}

/// Where a project's edits are set aside when its file is held (`EditDoc::held`) and the person goes on without
/// saving: `Backups/<name> (recovered).togeda`, kept for good.
pub fn recovery_path(file: &Path, name: &str) -> PathBuf {
    file.parent().unwrap_or(Path::new(".")).join("Backups").join(format!("{} (recovered).togeda", crate::trackcopy::folder_name(name)))
}

/// A file's modified time and size.
pub type Stamp = Option<(std::time::SystemTime, u64)>;
pub fn stamp(file: &Path) -> Stamp {
    let m = std::fs::metadata(file).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// What an Undo or Redo did: the step's name, the newer values of others it left alone and who they were by.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Undone {
    pub name: String, pub kept: usize,
    /// The selection to bring back (Ardour, Leo 2026-10-29): Undo the one from before the step, Redo the one from when
    /// it was undone; whatever the window handed `set_selection` (Null: none kept).
    pub sel: serde_json::Value,
}

/// The line for an Undo or Redo: "Undo Split", and when a newer change (an agent's) stayed, "Undo Split. Kept a newer
/// change."
pub fn undo_line(redo: bool, u: &Undone) -> String {
    let head = format!("{} {}", if redo { "Redo" } else { "Undo" }, u.name).trim_end().to_string();
    if u.kept == 0 { return head; }
    let what = if u.kept == 1 { "a newer change".to_string() } else { format!("{} newer changes", u.kept) };
    format!("{head}. Kept {what}.")
}

/// Why a save failed and what to do, in the person's words (the old window named the cause and the fix, never the raw
/// error): a full disk, a folder that can't be written or has gone, an agent holding the file. Anything else keeps the
/// error's own words.
pub fn save_problem(e: &anyhow::Error) -> String {
    use std::io::ErrorKind;
    let io = e.chain().find_map(|c| c.downcast_ref::<std::io::Error>());
    let text = format!("{e:#}");
    let full = io.is_some_and(|io| io.kind() == ErrorKind::StorageFull || io.raw_os_error() == Some(28))
        || text.contains("No space left") || text.to_lowercase().contains("quota");
    if full { return "Not saved: the disk is full. Free some disk space".into(); }
    if io.is_some_and(|io| io.kind() == ErrorKind::PermissionDenied || io.kind() == ErrorKind::ReadOnlyFilesystem || io.raw_os_error() == Some(30)) {
        return "Not saved: Togeda can't write in the project's folder. Check its permissions in the Finder".into();
    }
    if io.is_some_and(|io| io.kind() == ErrorKind::NotFound) {
        return "Not saved: the project's folder was moved or deleted. Open the project again from where it is now".into();
    }
    if text.contains("being written by an agent") { return "Not saved yet: an agent is writing this project. Togeda saves again with your next edit".into(); }
    format!("Not saved: {text}")
}

/// A write of the hidden copy of unsaved edits to finish off the window's thread: `EditDoc::save_job` takes it (the
/// small update since the last write), `run` builds the copy and writes it. A newer job holds everything an older one did.
pub struct SaveJob {
    save: project::edit::SaveBehind,
    path: PathBuf,
    project: Option<String>,
    name: String,
    at: f64,
    plugins: Arc<BTreeMap<String, Vec<u8>>>,
    versions: Vec<project::types::LocalVersion>,
    lock: Arc<Mutex<()>>,
    saves: Arc<AtomicU64>,
    /// `saves` when the job was made.
    seen: u64,
}
impl SaveJob {
    /// The song's version this save holds.
    pub fn version(&self) -> &loro::VersionVector { self.save.version() }
    /// Writes the hidden copy. False when a write from the doc (a keep, a Save, Don't Save) came after the job was
    /// made: that one holds as much or more, so nothing is written.
    pub fn run(&self) -> Result<bool> {
        let _g = self.lock.lock().unwrap();
        if self.saves.load(Ordering::SeqCst) != self.seen { return Ok(false); }
        let tmp = self.path.with_extension("unsaved-tmp");
        self.save.write(&tmp, self.project.as_deref(), &self.name, self.at, (*self.plugins).clone(), self.versions.clone())?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(true)
    }
}

impl EditDoc {
    /// Opens a project for editing; the old window's working copy of it comes in first (`migrate::on_open`).
    pub fn open(path: &Path, user: &str) -> Result<EditDoc> {
        if let Some(line) = crate::migrate::on_open(path) { eprintln!("{line}"); }
        Self::open_with(path, user, Env::real())
    }
    pub fn open_with(path: &Path, user: &str, env: Env) -> Result<EditDoc> {
        let parts = project::read_parts(path)?;
        let mut ed = Editor::open(path, user, env)?;
        let read_only = project::file::read_only(path);
        // What the file holds, before anything below changes the doc (a fold is an edit like any other: unsaved).
        let saved_vv = (ed.doc.oplog_vv(), ed.comments.as_ref().map(|c| c.oplog_vv()).unwrap_or_default());
        // An older project's Plan row becomes section notes, comments and section locks, once (Leo 2026-12-02).
        let folded = read_only.is_none() && ed.fold_plan();
        let roots = roots_of(&ed.doc);
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        // Folder and file renamed together in Finder: the new name wins (not when only "/" or ":" became "-").
        let name = match parts.name {
            Some(stored) if crate::share_copy::own_folder(path) && !stem.is_empty() && stem != crate::projects::folder_name(&stored) => stem,
            Some(stored) => stored,
            None => stem,
        };
        Ok(EditDoc { ed, path: path.to_path_buf(), name, project: parts.project, plugins: Arc::new(parts.plugins), versions: crate::versions::drop_autos(parts.versions), peer_dir: None, peers_done: Default::default(), agent_kept: Default::default(), dirty: folded, behind: false, wrote: Arc::new(Mutex::new(stamp(path))), saves: Arc::default(), roots, held: None, was: vec![], version_plugins: Default::default(), recovered: None, read_only, saved_vv, saves_done: 0, parts_changed: false, copy_lock: Arc::default() })
    }
    pub fn song(&self) -> Rc<Song> { self.ed.song() }
    /// Records this session's peers (the song's and the comments') as this computer's in `data_dir`'s doc store, now
    /// and with every save (`share::record_own_peer`): later sessions count their edits as the person's (undo).
    /// A project with no record yet (opened before this existed) takes the peers its file holds as this computer's:
    /// they were written here, before any collaborator's edits came in.
    pub fn set_peer_record(&mut self, data_dir: PathBuf) {
        if let Some(id) = &self.project && !data_dir.join("Docs").join(id).join("kv.json").exists() {
            // Agents' runs (their commits carry "<agent>: <what>") aren't this computer's.
            let agents: HashSet<u64> = project::edit::agent_edits::agent_edits(&self.ed.doc).iter().flat_map(|e| e.pieces.iter().map(|p| p.peer)).collect();
            for p in crate::share::peers_of(&self.ed.doc).into_iter().filter(|p| !agents.contains(p)) { let _ = crate::share::record_own_peer(&data_dir, id, p); }
            if let Some(c) = &self.ed.comments { for p in crate::share::peers_of(c) { let _ = crate::share::record_own_peer(&data_dir, &format!("{id}-comments"), p); } }
        }
        self.peer_dir = Some(data_dir);
        *self.agent_kept.borrow_mut() = None; // more of the person's peers to leave out
        self.record_peers();
    }
    fn record_peers(&self) {
        let (Some(dir), Some(id)) = (&self.peer_dir, &self.project) else { return };
        let mut pairs = vec![(id.clone(), self.ed.doc.peer_id())];
        if let Some(c) = &self.ed.comments { pairs.push((format!("{id}-comments"), c.peer_id())); }
        for (doc, peer) in pairs {
            if self.peers_done.borrow().contains(&(doc.clone(), peer)) { continue; }
            if crate::share::record_own_peer(dir, &doc, peer).is_ok() { self.peers_done.borrow_mut().insert((doc, peer)); }
        }
    }
    /// The agents' runs in the project (not this person's, earlier sessions on this computer included).
    pub fn agent_edits(&self) -> Vec<project::edit::agent_edits::AgentEdit> {
        let vv = self.ed.doc.oplog_vv();
        let me = self.ed.doc.peer_id();
        let only_mine = |k: &loro::VersionVector| vv.iter().all(|(p, c)| *p == me || k.get(p) == Some(c)) && k.iter().all(|(p, _)| *p == me || vv.contains_key(p));
        let kept = self.agent_kept.borrow().as_ref().filter(|(k, _)| only_mine(k)).map(|(_, v)| v.clone());
        if let Some(v) = kept {
            if let Some((k, _)) = self.agent_kept.borrow_mut().as_mut() { *k = vv; }
            return (*v).clone();
        }
        let v = project::edit::agent_edits::agent_edits_for(&self.ed.doc, &self.own_peer_set());
        *self.agent_kept.borrow_mut() = Some((vv, Arc::new(v.clone())));
        v
    }
    /// The peers that are this person's in the song: this computer's recorded ones and the current session's.
    pub fn own_peer_set(&self) -> HashSet<loro::PeerID> {
        let mut set = match (&self.peer_dir, &self.project) { (Some(d), Some(id)) => crate::share::own_peer_set(d, id), _ => HashSet::new() };
        set.insert(self.ed.doc.peer_id());
        set
    }
    /// The project's id, when the file has one.
    pub fn project_id(&self) -> Option<&str> { self.project.as_deref() }
    /// Gives the file another project id (Stop Sharing: the project is local again under a new id). Saved with the next save.
    pub fn set_project_id(&mut self, id: String) {
        *self.agent_kept.borrow_mut() = None;
        if let Some(old) = self.project.take() && old != id { self.was.push(old); }
        self.project = Some(id);
        self.dirty = true;
        self.parts_changed = true;
    }
    /// The plug-in settings the file keeps, by SHA-256.
    pub fn plugin_states(&self) -> &BTreeMap<String, Vec<u8>> { &self.plugins }
    /// Keeps more plug-in settings (Import Tracks brings the ones its plug-ins point at); those already here stay.
    pub fn add_plugin_states(&mut self, more: impl IntoIterator<Item = (String, Vec<u8>)>) {
        let m = Arc::make_mut(&mut self.plugins);
        for (h, b) in more { m.entry(h).or_insert(b); }
    }
    /// Clean Up Project (lean folders rec 12): drops the settings `hashes` (ones nothing in the history names,
    /// `project::clean::unused_settings`) and saves.
    pub fn drop_plugin_states(&mut self, hashes: &[String]) -> Result<usize> {
        let m = Arc::make_mut(&mut self.plugins);
        let before = m.len();
        m.retain(|h, _| !hashes.contains(h));
        let gone = before - m.len();
        if gone > 0 { self.dirty = true; self.parts_changed = true; self.flush()?; }
        Ok(gone)
    }
    /// The timeline view, redrawn from the model.
    pub fn timeline(&self) -> Project {
        let mut tl = self.song().timeline();
        tl.name = self.name.clone();
        tl
    }
    fn tick_of(beats: f64) -> f64 { (beats * PPQ).round() }
    /// A move left stops the whole group where its first clip meets the project's start, so it keeps its spacing.
    fn held_at_start(song: &Song, picked: &HashSet<&str>, dt: f64) -> f64 {
        let first = song.clips.iter().filter(|c| picked.contains(c.id.as_str())).fold(f64::INFINITY, |a, c| a.min(c.span.s));
        if first.is_finite() { dt.max(-first) } else { dt }
    }

    /// Moves (or with `copy` copies) the clips by `dbeats` and `dtracks` through the timeline's track list. Returns the ids
    /// now holding them (the copies' new ids when copying).
    pub fn move_clips(&mut self, sel: &[String], dbeats: f64, dtracks: isize, copy: bool) -> Vec<String> {
        let song = self.song();
        let tl = self.timeline();
        let dt = Self::tick_of(dbeats);
        let mut moves = vec![];
        // Lock Clip: a locked clip stays; an Option-copy of it still works (clipverbs::movable).
        let free = if copy { sel.to_vec() } else { crate::clipverbs::movable(&song, sel).0 };
        let picked: HashSet<&str> = free.iter().map(String::as_str).collect();
        let dt = Self::held_at_start(&song, &picked, dt);
        let rows: std::collections::HashMap<&str, usize> = tl.tracks.iter().enumerate().map(|(i, t)| (t.id.as_str(), i)).collect();
        for c in &song.clips {
            if !picked.contains(c.id.as_str()) { continue; }
            let Some(&ti) = rows.get(c.span.t.as_str()) else { continue };
            let to = ti as isize + dtracks;
            if to < 0 || to as usize >= tl.tracks.len() { continue; }
            moves.push(Move { id: c.id.clone(), span: Span { t: tl.tracks[to as usize].id.clone(), s: c.span.s + dt, ..c.span.clone() }, lane: None });
        }
        if moves.is_empty() || (dt == 0.0 && dtracks == 0 && !copy) { return sel.to_vec(); }
        // Automation Follows Edit: the volume and pan lines of the clips that are really placed move with them (a move onto
        // a track the clip doesn't fit is refused and takes nothing along).
        let follow = crate::follow::on();
        let r = self.ed.tx(if copy { "Copy Clips" } else { "Move Clips" }, |e| {
            let moves = e.accepted_moves(moves, copy);
            let before = e.song();
            let parts = if follow { crate::follow::parts(&before, &moves) } else { vec![] };
            let r = e.place_clips(moves, copy);
            crate::follow::apply(e, &parts, copy, &r);
            // An overlap becomes a crossfade, clips end to end get a micro one (#848), in the same Undo step.
            let rows = crate::clipverbs::auto_crossfades(&before, &e.song(), &r);
            if !rows.is_empty() { e.set_fades(&rows.into_iter().map(|(id, f, xf)| (id, f, xf, None)).collect::<Vec<_>>()); }
            r
        });
        self.dirty = true;
        r
    }

    /// Live: clips dropped below the last track go onto new tracks at the end, one per track they came from (in order),
    /// of the same kind (MIDI or audio) and named as New Track names them, moved (or with `copy` copied) by `dbeats`.
    /// Returns the ids now holding them. One undo step.
    pub fn move_clips_to_new_tracks(&mut self, sel: &[String], dbeats: f64, copy: bool) -> Vec<String> {
        let song = self.song();
        let tl = self.timeline();
        let dt = Self::tick_of(dbeats);
        let free = if copy { sel.to_vec() } else { crate::clipverbs::movable(&song, sel).0 };
        let picked: HashSet<&str> = free.iter().map(String::as_str).collect();
        let dt = Self::held_at_start(&song, &picked, dt);
        // The source tracks in timeline order, each with its kind.
        let from: Vec<(String, bool)> = tl.tracks.iter().filter(|t| t.clips.iter().any(|c| picked.contains(c.id.as_str())))
            .map(|t| (t.id.clone(), t.midi)).collect();
        if from.is_empty() { return sel.to_vec(); }
        let r = self.ed.tx(if copy { "Copy Clips to New Track" } else { "Move Clips to New Track" }, |e| {
            let mut made = std::collections::HashMap::new();
            let mut last = e.song().tracks.iter().filter(|t| t.kind == "audio").last().map(|t| t.id.clone());
            for (t, midi) in &from {
                let name = project::edit::new_track_name(&e.song(), *midi);
                let id = if *midi { e.add_midi_track(&name, None, last.as_deref()) } else { e.add_track(&name, None, last.as_deref()) };
                last = Some(id.clone());
                made.insert(t.clone(), id);
            }
            let moves: Vec<Move> = e.song().clips.iter().filter(|c| picked.contains(c.id.as_str())).filter_map(|c| {
                let to = made.get(&c.span.t)?;
                Some(Move { id: c.id.clone(), span: Span { t: to.clone(), s: c.span.s + dt, ..c.span.clone() }, lane: None })
            }).collect();
            let moves = e.accepted_moves(moves, copy);
            e.place_clips(moves, copy)
        });
        self.dirty = true;
        r
    }

    /// Trims one clip's start or end to `edge_beats` (a timeline position); the audio inside stays where it is.
    pub fn trim(&mut self, id: &str, left: bool, edge_beats: f64) -> bool {
        let song = self.song();
        let Some(c) = song.clips.iter().find(|c| c.id == id) else { return false };
        if c.lock { return false; } // Lock Clip: no trimming
        let Some(new) = crate::clip_edit::trimmed_span(&song, c, left, Self::tick_of(edge_beats)) else { return false };
        self.ed.tx("Trim Clip", |e| e.set_span(id, new, true));
        self.dirty = true;
        true
    }

    /// S: splits the clips at the playhead, or with none picked every clip under it. Returns the new right-hand clips.
    pub fn split(&mut self, sel: &[String], at_beats: f64) -> Vec<String> {
        let tick = Self::tick_of(at_beats);
        let song = self.song();
        let ids: Vec<String> = if sel.is_empty() {
            song.clips.iter().filter(|c| c.span.s < tick && tick < c.end_tick).map(|c| c.id.clone()).collect()
        } else { sel.to_vec() };
        let r = self.ed.tx("Split Clips", |e| e.split(&ids, tick));
        if !r.is_empty() { self.dirty = true; }
        r
    }
    pub fn delete(&mut self, sel: &[String]) -> Vec<String> {
        let r = self.ed.tx("Delete Clips", |e| e.soft_delete(sel));
        if !r.is_empty() { self.dirty = true; }
        r
    }
    /// What is selected now (any JSON: the window's clips and tracks), handed back by the Undo or Redo of the steps
    /// made from here.
    pub fn set_selection(&self, sel: serde_json::Value) { self.ed.undo.set_selection(sel) }
    /// Cmd+Z: the name of the step undone.
    pub fn undo(&mut self) -> Option<String> { self.undo_done().map(|u| u.name) }
    pub fn redo(&mut self) -> Option<String> { self.redo_done().map(|u| u.name) }
    /// Cmd+Z with what it kept: values a collaborator changed since the step stay as they are.
    pub fn undo_done(&mut self) -> Option<Undone> {
        let d = self.ed.undo()?;
        self.dirty = true;
        Some(Undone { name: d.name.unwrap_or_default(), kept: d.kept, sel: d.sel })
    }
    pub fn redo_done(&mut self) -> Option<Undone> {
        let d = self.ed.redo()?;
        self.dirty = true;
        Some(Undone { name: d.name.unwrap_or_default(), kept: d.kept, sel: d.sel })
    }

    /// Imports what another writer (an agent's `togeda` run) saved into the file since: merges, never replaces.
    /// True when the song or the comments gained edits.
    pub fn bring_in(&mut self) -> Result<bool> {
        let parts = match project::read_parts(&self.path) {
            Ok(p) => p,
            Err(e) if self.path.exists() => {
                let m = format!("{} can't be read ({e}), so Togeda left it as it is and stopped saving there", self.file_name());
                self.held = Some(m.clone());
                return Err(NotThisProject(m).into());
            }
            Err(e) => return Err(e),
        };
        self.bring_in_parts(&parts)
    }
    fn file_name(&self) -> String { self.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().to_string()) }
    /// Why nothing is written to the file: it is another project's (or unreadable). None when saving is fine.
    pub fn held(&self) -> Option<&str> { self.held.as_deref() }
    /// Why the project's file can't be written where it is (None: it can).
    pub fn read_only(&self) -> Option<&str> { self.read_only.as_deref() }
    /// Save a Copy… (deeper recs 9): the project with its whole history, versions and plug-in settings into a new
    /// folder `<root>/<name>` (" 2" and on when it exists), with every file of its Audio Files copied beside it. The
    /// copy is the same project (one project, one folder: Projects lists it there). Returns the copy's .togeda.
    pub fn save_copy(&mut self, root: &Path) -> Result<PathBuf> {
        let base = crate::trackcopy::folder_name(&self.name);
        let folder = project::util::free_dir(root, &base);
        let made = (|| -> Result<PathBuf> {
            for sub in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(folder.join(sub))?; }
            let file = folder.join(format!("{}.togeda", folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
            let tmp = file.with_extension("togeda.tmp");
            let at = self.ed.now();
            self.ed.save(&tmp, self.project.as_deref(), &self.name, at, self.kept_plugins(), self.versions.clone())?;
            std::fs::rename(&tmp, &file)?;
            for dir in crate::trackcopy::audio_dirs(&self.path) {
                let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                for e in rd.flatten() {
                    let (p, n) = (e.path(), e.file_name());
                    let to = folder.join("Audio Files").join(&n);
                    if p.is_file() && !n.to_string_lossy().starts_with('.') && !to.exists() { std::fs::copy(&p, &to)?; }
                }
            }
            project::file::sync_dir(&file);
            Ok(file)
        })();
        if made.is_err() { let _ = std::fs::remove_dir_all(&folder); }
        made
    }
    /// File › Save As… (#835): the window's project, unsaved edits included, as `<folder>/<folder's name>.togeda`,
    /// named after the folder and under the local id `id`. Only the .togeda; `save_as` brings the rest of the folder.
    /// Works on a read-only project (Save As is the way out of read-only). The window's own file is left as it was.
    pub fn write_as(&mut self, folder: &Path, id: &str) -> Result<PathBuf> {
        let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let file = folder.join(format!("{name}.togeda"));
        let tmp = file.with_extension("togeda.tmp");
        let at = self.ed.now();
        self.ed.save(&tmp, Some(id), &name, at, self.kept_plugins(), self.versions.clone())?;
        std::fs::rename(&tmp, &file)?;
        project::file::sync_dir(&file);
        Ok(file)
    }
    /// The same for a file already read (the revision a waiting agent edit was judged by).
    pub fn bring_in_parts(&mut self, parts: &project::Parts) -> Result<bool> {
        let other = match (&self.project, &parts.project) { (Some(a), Some(b)) => a != b && !self.was.contains(b), _ => false };
        if other || !same_project(&self.roots, &parts.song) {
            let name = parts.name.clone().unwrap_or_else(|| self.file_name());
            let m = format!("{} is a different project (“{name}”), so Togeda left it as it is and stopped saving there", self.file_name());
            self.held = Some(m.clone());
            return Err(NotThisProject(m).into());
        }
        self.held = None;
        let before = (self.ed.doc.oplog_vv(), self.ed.comments.as_ref().map(|c| c.oplog_vv()));
        self.ed.doc.import(&parts.song).map_err(|e| anyhow::anyhow!("song.loro: {e}"))?;
        let mut changed = self.take_comments(parts)?;
        let after = (self.ed.doc.oplog_vv(), self.ed.comments.as_ref().map(|c| c.oplog_vv()));
        changed |= before != after;
        changed |= self.take_versions(parts);
        // The plug-in settings its new slots point at come along, so the next save keeps them.
        if parts.plugins.keys().any(|h| !self.plugins.contains_key(h)) { self.add_plugin_states(parts.plugins.clone()); }
        if changed { self.ed.remote_changed(); self.dirty = true; }
        Ok(changed)
    }
    /// The file's comments into ours. A project with no comments doc yet (every new one) makes it from the file's,
    /// so an agent's first comment isn't lost. True when a comments doc was made here.
    pub(crate) fn take_comments(&mut self, parts: &project::Parts) -> Result<bool> {
        let Some(b) = &parts.comments else { return Ok(false) };
        match &self.ed.comments {
            Some(c) => { c.import(b).map_err(|e| anyhow::anyhow!("comments.loro: {e}"))?; Ok(false) }
            None => {
                let c = loro::LoroDoc::new();
                c.import(b).map_err(|e| anyhow::anyhow!("comments.loro: {e}"))?;
                self.ed.comments = Some(c);
                Ok(true)
            }
        }
    }
    /// The file's versions into ours (an agent's `togeda version`); the newer mark of a version wins. True when the list changed.
    pub(crate) fn take_versions(&mut self, parts: &project::Parts) -> bool {
        if parts.versions.is_empty() { return false; }
        let key = |l: &[project::types::LocalVersion]| serde_json::to_string(l).unwrap_or_default();
        let was = key(&self.versions);
        self.versions = crate::versions::merge(std::mem::take(&mut self.versions), parts.versions.clone());
        let changed = key(&self.versions) != was;
        self.parts_changed |= changed;
        changed
    }

    /// File › Save (Cmd+S) and the other explicit writes: the `.togeda` takes everything the window has (the file
    /// next to it is replaced only once the new one is whole), and the hidden copy of unsaved edits goes.
    pub fn save(&mut self) -> Result<()> {
        if let Some(why) = &self.read_only { return Err(ReadOnly(why.clone()).into()); }
        // One writer at a time (agents' `togeda` takes the same lock), and what an agent saved meanwhile comes in first.
        let lock = crate::lock::lock(&self.path)?;
        self.save_locked(lock)
    }
    /// The same Save for the window's thread: never waits for the lock. Ok(false) when an agent holds it (nothing
    /// was written: try again in a moment).
    pub fn try_save(&mut self) -> Result<bool> {
        if let Some(why) = &self.read_only { return Err(ReadOnly(why.clone()).into()); }
        match crate::lock::try_lock(&self.path) {
            Ok(lock) => self.save_locked(lock).map(|()| true),
            Err(e) if e.downcast_ref::<project::file::LockBusy>().is_some() => Ok(false),
            Err(e) => Err(e),
        }
    }
    fn save_locked(&mut self, _lock: project::file::FileLock) -> Result<()> {
        self.saves.fetch_add(1, Ordering::SeqCst); // a job made before this save never writes the copy after it
        let r = self.write_locked();
        if r.is_err() {
            // Not in the file: the edits stay in the hidden copy (a crash loses nothing) and the project stays unsaved.
            let _ = self.keep_now();
            if self.held.is_some() {
                // The file is another project's or unreadable: a copy the person keeps, in Backups.
                return match self.save_recovery() {
                    Ok(p) => r.with_context(|| format!("your edits are kept in Backups/{}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())),
                    Err(_) => r,
                };
            }
        }
        r
    }
    fn write_locked(&mut self) -> Result<()> {
        self.bring_in()?;
        let tmp = self.path.with_extension("togeda.tmp");
        let at = self.ed.now();
        self.ed.save(&tmp, self.project.as_deref(), &self.name, at, self.kept_plugins(), self.versions.clone())?;
        std::fs::rename(&tmp, &self.path)?;
        project::file::sync_dir(&self.path);
        *self.wrote.lock().unwrap() = stamp(&self.path);
        self.record_peers();
        self.mark_saved();
        Ok(())
    }
    /// Its edits went into another project (Save As while it closes, #890): nothing here is left unsaved, so the close
    /// goes on; its own file stays as last saved.
    pub fn kept_elsewhere(&mut self) { self.mark_saved(); }
    /// The file holds everything now: nothing is unsaved, and the hidden copy goes.
    fn mark_saved(&mut self) {
        self.saved_vv = (self.ed.doc.oplog_vv(), self.ed.comments.as_ref().map(|c| c.oplog_vv()).unwrap_or_default());
        self.saves_done += 1;
        self.parts_changed = false;
        self.dirty = false;
        self.behind = false;
        self.recovered = None;
        let _g = self.copy_lock.lock().unwrap();
        let _ = std::fs::remove_file(unsaved_path(&self.path));
    }
    /// The song as the file holds it (its version vector at the last Save, or when it opened): all the online copy
    /// takes (push.rs never sends unsaved edits).
    pub fn saved_song_vv(&self) -> loro::VersionVector { self.saved_vv.0.clone() }
    /// Edits since the last Save (or since it opened): the window's edited dot, and the save question on Quit, Close
    /// and Restart. Agents' edits brought in count too.
    pub fn unsaved(&self) -> bool {
        self.parts_changed
            || self.ed.doc.oplog_vv() != self.saved_vv.0
            || self.ed.comments.as_ref().map(|c| c.oplog_vv()).unwrap_or_default() != self.saved_vv.1
    }
    /// The project into a file the person keeps in Backups (`recovery_path`), when its own file is held.
    pub fn save_recovery(&mut self) -> Result<PathBuf> {
        let to = recovery_path(&self.path, &self.name);
        if let Some(d) = to.parent() { std::fs::create_dir_all(d)?; }
        let tmp = to.with_extension("togeda.tmp");
        let at = self.ed.now();
        self.ed.save(&tmp, self.project.as_deref(), &self.name, at, self.kept_plugins(), self.versions.clone())?;
        std::fs::rename(&tmp, &to)?;
        project::file::sync_dir(&to);
        self.recovered = Some(to.clone());
        Ok(to)
    }
    /// The edits since the last Save into the hidden copy beside the file (`unsaved_path`), when some aren't there
    /// yet; the file itself never changes here. Read-only projects write nothing.
    pub fn keep(&mut self) -> Result<()> {
        if self.read_only.is_some() || !(self.dirty || self.behind) { return Ok(()); }
        self.keep_now()
    }
    fn keep_now(&mut self) -> Result<()> {
        if self.read_only.is_some() { return Ok(()); }
        let _g = self.copy_lock.lock().unwrap();
        self.saves.fetch_add(1, Ordering::SeqCst); // under the copy's lock: a job checks it there
        let to = unsaved_path(&self.path);
        if !self.unsaved() {
            // Undone back to what the file holds: nothing to keep.
            let _ = std::fs::remove_file(&to);
        } else {
            let tmp = to.with_extension("unsaved-tmp");
            let at = self.ed.now();
            self.ed.save(&tmp, self.project.as_deref(), &self.name, at, self.kept_plugins(), self.versions.clone())?;
            std::fs::rename(&tmp, &to)?;
        }
        self.dirty = false;
        self.behind = false;
        Ok(())
    }
    /// The hidden copy holds every unsaved edit now, written here and not behind (Recover, before its crash copy goes).
    pub fn keep_unsaved(&mut self) -> Result<()> {
        if self.unsaved() { self.keep_now() } else { Ok(()) }
    }
    /// Don't Save: the edits since the last Save are dropped with the window's doc, and their hidden copy goes.
    pub fn discard(&mut self) {
        let _g = self.copy_lock.lock().unwrap();
        self.saves.fetch_add(1, Ordering::SeqCst);
        let _ = std::fs::remove_file(unsaved_path(&self.path));
        self.dirty = false;
        self.behind = false;
    }
    /// An agent's read (`togeda`'s flush ask): the hidden copy holds every edit the window has now. Some(copy) when
    /// the project has unsaved edits (the agent reads that copy), None when the file holds everything.
    pub fn copy_for_agents(&mut self) -> Result<Option<PathBuf>> {
        if !self.unsaved() || self.read_only.is_some() { return Ok(None); }
        self.keep_now()?;
        Ok(Some(unsaved_path(&self.path)))
    }
    /// The settings the file keeps: those in use and those a version names.
    fn kept_plugins(&self) -> BTreeMap<String, Vec<u8>> {
        used_plugins_keeping(&self.ed.doc, &self.song(), &self.plugins, || self.version_hashes())
    }
    /// Every plug-in setting the project's versions name (each version read once).
    fn version_hashes(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut cache = self.version_plugins.borrow_mut();
        for v in self.versions.iter().filter(|v| !v.deleted && !v.vv.is_empty()) {
            let hs = cache.entry(v.vv.clone()).or_insert_with(|| {
                let mut s = BTreeSet::new();
                if let Ok(fork) = self.ed.song_at(&v.vv) { use loro::ToJson; crate::share::hashes_under(&fork.get_deep_value().to_json_value(), &["sh"], &mut s); }
                Rc::new(s)
            });
            out.extend(hs.iter().cloned());
        }
        out
    }
    /// The same write of the hidden copy for another thread to finish (`SaveJob::run`), so an edit never waits for
    /// the disk. None when it can't be made beside the doc: `keep` here then.
    pub fn save_job(&mut self) -> Option<SaveJob> {
        if self.read_only.is_some() { return None; }
        self.record_peers();
        let save = self.ed.save_behind()?;
        self.dirty = false;
        self.behind = true;
        Some(SaveJob { save, path: unsaved_path(&self.path), project: self.project.clone(), name: self.name.clone(), at: self.ed.now(), plugins: Arc::new(self.kept_plugins()), versions: self.versions.clone(), lock: self.copy_lock.clone(), saves: self.saves.clone(), seen: self.saves.load(Ordering::SeqCst) })
    }
    /// A job ran: the copy holds the doc when nothing was written since the job was taken.
    pub fn saved_behind(&mut self, job: &SaveJob) {
        if self.ed.version() == *job.version() { self.behind = false; }
    }
    /// Before an action that reads or moves the file (Clean Up, alternatives, Save as Template, Put Online): Save,
    /// when anything is unsaved.
    pub fn flush(&mut self) -> Result<()> {
        if self.unsaved() { self.save() } else { Ok(()) }
    }
    /// The file on disk is the one this window last wrote or read (the agents' watcher skips it).
    pub fn wrote_it(&self) -> bool { stamp(&self.path) == *self.wrote.lock().unwrap() }
}

#[cfg(test)]
mod tests {
    /// The hidden copy of unsaved edits is written stored, the saved file deflated (real-use profile rec 10: the copy
    /// is written after every edit, and deflating it cost 20-25 ms of CPU each time).
    #[test]
    fn the_working_copy_is_stored_and_the_file_deflated() {
        fn methods(p: &std::path::Path) -> Vec<(String, zip::CompressionMethod)> {
            let mut z = zip::ZipArchive::new(std::fs::File::open(p).unwrap()).unwrap();
            (0..z.len()).map(|i| { let e = z.by_index(i).unwrap(); (e.name().to_string(), e.compression()) }).collect()
        }
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Pack").unwrap().togeda;
        let mut doc = super::EditDoc::open(&file, "u1").unwrap();
        let ids: Vec<String> = doc.timeline().tracks[0].clips.iter().take(1).map(|c| c.id.clone()).collect();
        doc.delete(&ids);
        let job = doc.save_job().unwrap();
        assert!(job.run().unwrap());
        let copy = methods(&super::unsaved_path(&file));
        assert!(copy.iter().all(|(_, m)| *m == zip::CompressionMethod::Stored), "the working copy is stored: {copy:?}");
        doc.saved_behind(&job);
        doc.save().unwrap();
        let saved = methods(&file);
        assert!(saved.iter().any(|(n, m)| n == "song.loro" && *m == zip::CompressionMethod::Deflated), "Save deflates: {saved:?}");
    }
    #[test]
    fn a_frame_long_clip_at_the_start_trims_without_a_panic() {
        // A clip one frame long at beat 0 ends before MIN_LEN: its start has nowhere to go.
        let len = 1.0 / 48000.0 * 2.0;
        assert_eq!(super::plan_trim(0.0, len, super::Zone::EdgeL, -0.3, None), 0.0);
        assert_eq!(super::plan_trim(0.0, len, super::Zone::EdgeL, 0.3, Some(0.25)), 0.0);
        assert!(super::plan_trim(0.0, len, super::Zone::EdgeR, 0.3, None) >= super::MIN_LEN);
    }

    use super::*;
    use project::{Clip, Track};

    fn clip(id: &str, s: f64, l: f64) -> Clip { Clip { id: id.into(), name: id.into(), start_beats: s, len_beats: l, hash: None, notes: vec![], vel: vec![], note_keys: vec![], pitch: (0, 0), repeats: vec![], color: None, mute: false, lock: false, fades: None, gain: vec![], xfade: None, xf_tail: false } }
    fn tl() -> Project {
        Project { name: "t".into(), bpm: 120.0, tracks: vec![
            Track { id: "a".into(), name: "A".into(), color: 0, midi: false, lanes: vec![], comp: vec![], clips: vec![clip("a1", 0.0, 8.0), clip("a2", 8.0, 4.0)], ..Default::default() },
            Track { id: "b".into(), name: "B".into(), color: 0, midi: false, lanes: vec![], comp: vec![], clips: vec![clip("b1", 2.0, 4.0)], ..Default::default() },
            Track { id: "m".into(), name: "M".into(), color: 0, midi: true, lanes: vec![], comp: vec![], clips: vec![clip("m1", 0.0, 4.0)], ..Default::default() },
        ], returns: vec![] }
    }

    #[test]
    fn a_failed_save_names_the_cause_and_the_fix() {
        let full = anyhow::Error::from(std::io::Error::from_raw_os_error(28)).context("writing");
        assert!(save_problem(&full).contains("disk is full"));
        let ro = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(save_problem(&ro).contains("can't write in the project's folder"));
        let gone = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert!(save_problem(&gone).contains("moved or deleted"));
        assert!(save_problem(&anyhow::anyhow!("x.lock is being written by an agent; try again")).contains("an agent is writing"));
        assert_eq!(save_problem(&anyhow::anyhow!("odd")), "Not saved: odd");
    }
    #[test]
    fn shift_click_with_live_keys_takes_everything_between() {
        let t = tl();
        assert_eq!(clips_between(&t, "a2", "b1"), vec!["a1", "a2", "b1"], "a1 overlaps 2..12 too");
        assert_eq!(clips_between(&t, "a1", "a1"), vec!["a1"]);
        assert_eq!(clips_between(&t, "gone", "b1"), vec!["b1"]);
    }
    #[test]
    fn hits_zones_and_tracks() {
        let t = tl();
        let r = crate::rows::Rows::uniform(t.tracks.len(), 64.0);
        // ppb 10, no scroll, track height 64. a1 spans x 0..80: it fills its grid cells, no gap (Leo 2026-12-03).
        let h = hit(&t, 40.0, 5.0, 0.0, 0.0, 10.0, &r).unwrap();
        assert_eq!((h.id.as_str(), h.zone), ("a1", Zone::Name));
        assert_eq!(hit(&t, 40.0, 40.0, 0.0, 0.0, 10.0, &r).unwrap().zone, Zone::Body);
        assert_eq!(hit(&t, 3.0, 40.0, 0.0, 0.0, 10.0, &r).unwrap().zone, Zone::EdgeL);
        assert_eq!(hit(&t, 0.5, 40.0, 0.0, 0.0, 10.0, &r).unwrap().zone, Zone::EdgeL, "the clip's first pixel is the clip");
        assert_eq!(hit(&t, 40.0, 0.5, 0.0, 0.0, 10.0, &r).unwrap().zone, Zone::Name, "its top pixel too");
        assert_eq!(hit(&t, 40.0, 63.5, 0.0, 0.0, 10.0, &r).unwrap().id, "a1", "and its bottom one, over the track line");
        assert_eq!(hit(&t, 78.0, 40.0, 0.0, 0.0, 10.0, &r).unwrap().zone, Zone::EdgeR);
        assert_eq!(hit(&t, 90.0, 40.0, 0.0, 0.0, 10.0, &r).unwrap().id, "a2");
        assert_eq!(hit(&t, 30.0, 70.0, 0.0, 0.0, 10.0, &r).unwrap().id, "b1");
        assert!(hit(&t, 150.0, 40.0, 0.0, 0.0, 10.0, &r).is_none(), "empty lane");
        assert!(hit(&t, 30.0, 400.0, 0.0, 0.0, 10.0, &r).is_none(), "below the last track");
        // scrolled: 2 beats right, 64 px down: a1 starts left of the view, b1 is the first row.
        assert_eq!(hit(&t, 5.0, 40.0, 2.0, 64.0, 10.0, &r).unwrap().id, "b1");
        // a tiny clip keeps a body: the edges take at most a third each.
        let mut t2 = tl();
        t2.tracks[0].clips = vec![clip("s", 0.0, 0.6)];
        assert_eq!(hit(&t2, 3.0, 40.0, 0.0, 0.0, 10.0, &r).unwrap().zone, Zone::Body);
        // a wrapped name (two lines): its name bar is taller, so a press under the first line still moves the clip.
        let head = |id: &str| if id == "a1" { name_head(2) } else { NAME_H };
        assert_eq!(hit_with(&t, 40.0, 22.0, 0.0, 0.0, 10.0, &r, &head).unwrap().zone, Zone::Name);
        assert_eq!(hit(&t, 40.0, 22.0, 0.0, 0.0, 10.0, &r).unwrap().zone, Zone::Body);
    }

    /// Hit size (Leo 2026-12-04): an edge takes presses 7 px either side of its line; outside, the nearest clip's.
    #[test]
    fn an_edge_takes_a_press_seven_px_off_either_side() {
        let t = tl();
        let r = crate::rows::Rows::uniform(t.tracks.len(), 64.0);
        let at = |x: f32, y: f32| hit(&t, x, y, 0.0, 0.0, 10.0, &r).map(|h| (h.id, h.zone));
        assert_eq!(at(7.0, 40.0), Some(("a1".into(), Zone::EdgeL)), "7 px inside the start");
        assert_eq!(at(127.0, 40.0), Some(("a2".into(), Zone::EdgeR)), "7 px past the end, over the empty lane");
        assert_eq!(at(13.0, 100.0), Some(("b1".into(), Zone::EdgeL)), "7 px before b1, over the empty lane");
        assert_eq!(at(73.0, 40.0), Some(("a1".into(), Zone::EdgeR)), "where two clips meet, the one the press is in");
        assert_eq!(at(129.0, 40.0), None, "past the reach");
        let mut t = tl();
        t.tracks[0].clips[0].fades = Some(([2.0, 2.0], [project::Shape::Lin, project::Shape::Lin]));
        let y = fade_handle_y(NAME_H);
        assert_eq!(hit(&t, 27.0, y, 0.0, 0.0, 10.0, &r).unwrap().zone, Zone::FadeIn, "7 px off the fade-in handle");
        assert_eq!(hit(&t, 53.0, y + 7.0, 0.0, 0.0, 10.0, &r).unwrap().zone, Zone::FadeOut, "7 px off the fade-out handle, below it");
    }

    #[test]
    fn fade_handles_win_over_edges_and_drag_within_the_clip() {
        let mut t = tl();
        // a1: beats 0..8 at 10 px a beat; a 1-beat fade in, no fade out.
        t.tracks[0].clips[0].fades = Some(([1.0, 0.0], [project::Shape::Lin, project::Shape::Lin]));
        let y = fade_handle_y(NAME_H);
        assert_eq!(hit(&t, 12.0, y, 0.0, 0.0, 10.0, &crate::rows::Rows::uniform(t.tracks.len(), 64.0)).unwrap().zone, Zone::FadeIn);
        assert_eq!(hit(&t, 78.0, y, 0.0, 0.0, 10.0, &crate::rows::Rows::uniform(t.tracks.len(), 64.0)).unwrap().zone, Zone::FadeOut, "a fade of 0 sits on the edge");
        assert_eq!(hit(&t, 78.0, 40.0, 0.0, 0.0, 10.0, &crate::rows::Rows::uniform(t.tracks.len(), 64.0)).unwrap().zone, Zone::EdgeR, "lower down, the edge trims");
        let c = &t.tracks[0].clips[0];
        let spec = |zone, raw| DragSpec { zone, ids: vec![], grab_id: "a1".into(), grab_start: c.start_beats, grab_len: c.len_beats, raw_beats: raw, raw_tracks: 0, step: None, marks: vec![], mark_tol: 0.0, mode: Mode::Move, raw_dy: 0.0, fine: false };
        assert_eq!(plan(&t, &spec(Zone::FadeIn, 2.0)), Plan::Fade { fade_in: true, beats: 3.0 });
        assert_eq!(plan(&t, &spec(Zone::FadeOut, -100.0)), Plan::Fade { fade_in: false, beats: c.len_beats - 1.0 }, "never past the fade in");
        assert_eq!(plan(&t, &spec(Zone::FadeIn, -5.0)), Plan::Fade { fade_in: true, beats: 0.0 });
    }

    // #849: a crossfade has one handle where its curves cross; a drag up or down bends both, and the crossfaded ends
    // have no fade handles of their own.
    #[test]
    fn a_crossfade_has_one_shared_handle() {
        let mut t = tl();
        t.tracks[0].clips[0].fades = Some(([0.0, 0.0], [project::Shape::Lin, project::Shape::Lin]));
        t.tracks[0].clips[0].xf_tail = true;
        t.tracks[0].clips[1].fades = Some(([0.0, 0.0], [project::Shape::Lin, project::Shape::Lin]));
        t.tracks[0].clips[1].xfade = Some(project::XFade { out: (6.0, 10.0), fin: (6.0, 10.0), shape: project::Shape::Eqp });
        let (b, g) = xfade_handle(t.tracks[0].clips[1].xfade.as_ref().unwrap());
        assert!((b - 8.0).abs() < 1e-6 && (g - 0.5f64.sqrt()).abs() < 1e-6, "equal power crosses at the middle, -3 dB: {b} {g}");
        let r = crate::rows::Rows::uniform(t.tracks.len(), 64.0);
        let (hx, hy) = xfade_handle_px(t.tracks[0].clips[1].xfade.as_ref().unwrap(), 0.0, 10.0, NAME_H, 62.0);
        assert_eq!(hx, 80.0);
        let h = hit(&t, hx + 3.0, hy - 2.0, 0.0, 0.0, 10.0, &r).unwrap();
        assert_eq!((h.id.as_str(), h.zone), ("a2", Zone::Crossfade));
        // The edit's top corner is no fade handle now.
        let h = hit(&t, 80.0, fade_handle_y(NAME_H), 0.0, 0.0, 10.0, &r).unwrap();
        assert!(!matches!(h.zone, Zone::FadeIn | Zone::FadeOut), "{h:?}");
        let c = &t.tracks[0].clips[1];
        let mut d = DragSpec { zone: Zone::Crossfade, ids: vec![], grab_id: "a2".into(), grab_start: c.start_beats, grab_len: c.len_beats, raw_beats: 0.0, raw_tracks: 0, step: None, marks: vec![], mark_tol: 0.0, mode: Mode::Move, raw_dy: -15.0, fine: false };
        assert_eq!(plan(&t, &d), Plan::XBend { shape: project::Shape::Bend(0.75) }, "up: louder where they cross");
        d.raw_dy = 0.0;
        assert_eq!(plan(&t, &d), Plan::XBend { shape: project::Shape::Eqp }, "no move up or down keeps equal power");
        // A crossfade over a selection where the clip after has no audio before the edit: it crosses where the clip
        // before has faded down to the clip after's rise.
        let x = project::XFade { out: (6.0, 8.0), fin: (8.0, 10.0), shape: project::Shape::Eqp };
        assert_eq!(xfade_handle(&x), (8.0, 0.0));
    }

    #[test]
    fn diamond_bends_and_slip_stretch_plans() {
        let mut t = tl();
        // a1: 8 beats at 10 px a beat, a 4-beat fade in (40 px): its diamond is 20 px in, mid-height.
        t.tracks[0].clips[0].fades = Some(([4.0, 0.0], [project::Shape::Lin, project::Shape::Lin]));
        let r = crate::rows::Rows::uniform(t.tracks.len(), 64.0);
        let (dx, dy) = diamond_at(1.0, 41.0, &project::Shape::Lin, NAME_H, 64.0 - 2.0);
        let h = hit(&t, dx, dy, 0.0, 0.0, 10.0, &r).unwrap();
        assert_eq!(h.zone, Zone::CurveIn);
        let c = &t.tracks[0].clips[0];
        let mut d = DragSpec { zone: Zone::CurveIn, ids: vec![], grab_id: "a1".into(), grab_start: c.start_beats, grab_len: c.len_beats, raw_beats: 0.0, raw_tracks: 0, step: None, marks: vec![], mark_tol: 0.0, mode: Mode::Move, raw_dy: -30.0, fine: false };
        assert_eq!(plan(&t, &d), Plan::Bend { fade_in: true, shape: project::Shape::Bend(0.5) });
        d.raw_dy = 1.0;
        assert_eq!(plan(&t, &d), Plan::Bend { fade_in: true, shape: project::Shape::Lin }, "near straight is straight");
        d.zone = Zone::Body;
        d.mode = Mode::Slip;
        d.raw_beats = 1.5;
        assert_eq!(plan(&t, &d), Plan::Slip { dbeats: 1.5 });
        d.mode = Mode::StretchR;
        d.step = Some(1.0);
        assert_eq!(plan(&t, &d), Plan::Stretch { left: false, edge: 10.0 });
        d.mode = Mode::StretchL;
        d.raw_beats = -100.0;
        assert_eq!(plan(&t, &d), Plan::Stretch { left: true, edge: 0.0 });
    }

    #[test]
    fn a_drag_at_the_edge_scrolls_faster_the_further_out() {
        assert_eq!(edge_scroll(500.0, 100.0, 1000.0, true), 0.0);
        let a = edge_scroll(990.0, 100.0, 1000.0, true);
        let b = edge_scroll(1100.0, 100.0, 1000.0, true);
        assert!(a > 0.0 && b > a && b == 48.0, "{a} {b}");
        assert!(edge_scroll(110.0, 100.0, 1000.0, true) < 0.0);
        assert_eq!(edge_scroll(110.0, 100.0, 1000.0, false), 0.0, "already at the start");
        assert_eq!(edge_scroll_speed(990.0, 100.0, 1000.0, true), a * 60.0, "a speed in px a second");
    }
    #[test]
    fn an_edge_scroll_moves_the_same_at_60_and_120_hz() {
        let v = edge_scroll_speed(1040.0, 100.0, 1000.0, true);
        let at60: f64 = (0..60).map(|_| edge_scroll_step(v, Some(1.0 / 60.0))).sum();
        let at120: f64 = (0..120).map(|_| edge_scroll_step(v, Some(1.0 / 120.0))).sum();
        assert!((at60 - at120).abs() < 1e-6 && (at60 - v as f64).abs() < 1e-3, "one second is {v} px either way");
        assert!((edge_scroll_step(v, Some(2.0)) - v as f64 / 30.0).abs() < 1e-9, "a stall moves no more than a 30 Hz frame");
        assert!((edge_scroll_step(v, None) - v as f64 / 120.0).abs() < 1e-9, "the first frame counts as one at 120 Hz");
    }

    #[test]
    fn selection_keeps_order_and_set_together() {
        let mut s = Selection::default();
        assert!(s.toggle("a") && s.toggle("b"));
        assert_eq!(s.ids(), ["a".to_string(), "b".to_string()]);
        assert!(!s.toggle("a"), "a second Shift-click takes it out");
        assert!(s.contains("b") && !s.contains("a") && s.set().len() == 1);
        s.replace(vec!["x".into(), "y".into()]);
        assert!(s.keep(|id| id == "y") && s.ids() == ["y".to_string()] && !s.contains("x"));
        assert!(!s.keep(|_| true), "nothing dropped, nothing changed");
        assert_eq!(s.take(), vec!["y".to_string()]);
        assert!(s.is_empty() && s.set().is_empty());
    }

    /// 100 tracks x 50 clips, all selected: planning a move and its ghosts stays far under a frame (it was a walk of
    /// the selection per clip: 25 million string compares per pointer move).
    #[test]
    fn a_drag_of_everything_is_cheap() {
        let t = project::synthetic(100, 50);
        let ids: Vec<String> = t.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect();
        let d = DragSpec { zone: Zone::Name, ids, grab_id: "c0-0".into(), grab_start: t.tracks[0].clips[0].start_beats, grab_len: 4.0, raw_beats: 3.2, raw_tracks: 0, step: Some(1.0), marks: vec![], mark_tol: 0.0, mode: Mode::Move, raw_dy: 0.0, fine: false };
        let t0 = std::time::Instant::now();
        let p = plan(&t, &d);
        let g = ghosts(&t, &d, &p);
        assert_eq!(g.len(), 5000);
        assert!(t0.elapsed().as_millis() < 30, "took {:?}", t0.elapsed());
    }

    /// A read-only project (deeper recs 9): found at open, its file never written, saves say so once, and Save a
    /// Copy… keeps every edit, its history and its audio in a new folder.
    #[test]
    fn a_read_only_project_keeps_its_file_and_saves_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Locked").unwrap().togeda;
        let mut p = std::fs::metadata(&file).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&file, p.clone()).unwrap();
        let mut doc = EditDoc::open(&file, "u1").unwrap();
        assert_eq!(doc.read_only(), Some("the file is locked"), "found when it opens");
        let bytes = std::fs::read(&file).unwrap();
        let ids: Vec<String> = doc.timeline().tracks[0].clips.iter().take(1).map(|c| c.id.clone()).collect();
        let before = doc.timeline().tracks[0].clips.len();
        doc.delete(&ids);
        assert!(doc.save_job().is_none(), "no save job");
        assert!(doc.keep().is_ok() && !unsaved_path(&file).exists(), "nothing is written beside it either");
        assert!(doc.try_save().unwrap_err().downcast_ref::<ReadOnly>().is_some(), "Cmd+S says why");
        let e = doc.save().unwrap_err();
        assert!(e.downcast_ref::<ReadOnly>().is_some() && format!("{e}").contains("Save As"), "{e}");
        assert_eq!(std::fs::read(&file).unwrap(), bytes, "the file is as it was");
        assert!(!dir.path().join("Locked").join("Backups").read_dir().map(|mut d| d.next().is_some()).unwrap_or(false), "and no recovery copy");

        let to = tempfile::tempdir().unwrap();
        let copy = doc.save_copy(to.path()).unwrap();
        assert_eq!(copy, to.path().join("Locked").join("Locked.togeda"));
        let again = EditDoc::open(&copy, "u1").unwrap();
        assert_eq!(again.timeline().tracks[0].clips.len(), before - 1, "the copy has the edit");
        assert!(again.read_only().is_none(), "and can be written");
        let audio = |f: &Path| std::fs::read_dir(f.parent().unwrap().join("Audio Files")).unwrap().count();
        assert_eq!(audio(&copy), audio(&file), "with every audio file");
        assert_eq!(doc.save_copy(to.path()).unwrap(), to.path().join("Locked 2").join("Locked 2.togeda"), "a second copy takes a free name");
        p.set_readonly(false);
        std::fs::set_permissions(&file, p).unwrap();
    }

    /// Explicit save (Leo 2026-12-03): edits go into the hidden copy beside the file (a job on another thread, the
    /// newest only), never into the file; Save writes the file and the copy goes; Don't Save drops the copy.
    #[test]
    fn edits_go_into_the_hidden_copy_and_only_save_writes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Save Job").unwrap().togeda;
        let bytes = std::fs::read(&file).unwrap();
        let copy = unsaved_path(&file);
        assert_eq!(copy.file_name().unwrap().to_string_lossy(), ".Save Job.togeda.unsaved", "hidden, and not a .togeda");
        let mut doc = EditDoc::open(&file, "u1").unwrap();
        assert!(!doc.unsaved(), "nothing yet");
        let ids: Vec<String> = doc.timeline().tracks[0].clips.iter().take(2).map(|c| c.id.clone()).collect();
        let before = doc.timeline().tracks[0].clips.len();

        doc.delete(&ids[..1]);
        assert!(doc.unsaved());
        let old = doc.save_job().expect("a doc opened from a file builds on it");
        doc.delete(&ids[1..]);
        let new = doc.save_job().unwrap();
        assert!(doc.behind && !doc.dirty);
        // Only the newest runs (the older one is dropped, as the window does), on another thread.
        drop(old);
        let new = std::thread::spawn(move || { assert!(new.run().unwrap()); new }).join().unwrap();
        doc.saved_behind(&new);
        assert!(!doc.behind && doc.unsaved());
        assert_eq!(std::fs::read(&file).unwrap(), bytes, "the file is as it was saved");
        assert_eq!(EditDoc::open(&copy, "u2").unwrap().timeline().tracks[0].clips.len(), before - 2, "the copy has both edits");

        // A job made before a write from the doc never writes its older project over it.
        let stale = doc.save_job().unwrap();
        doc.undo();
        doc.keep().unwrap();
        assert!(!stale.run().unwrap(), "a newer write ran after the job was made");
        assert_eq!(EditDoc::open(&copy, "u3").unwrap().timeline().tracks[0].clips.len(), before - 1);

        // Save writes the file; the copy goes. (An Undo is new history in the doc: still an edit to save.)
        doc.undo();
        assert!(doc.unsaved());
        doc.redo();
        doc.keep().unwrap();
        assert!(copy.exists());
        doc.save().unwrap();
        assert!(!doc.unsaved() && !copy.exists() && doc.wrote_it());
        assert_eq!(EditDoc::open(&file, "u4").unwrap().timeline().tracks[0].clips.len(), before - 1);

        // Don't Save: the copy goes, the file keeps the last Save.
        let saved = std::fs::read(&file).unwrap();
        doc.redo();
        doc.keep().unwrap();
        assert!(copy.exists());
        let late = doc.save_job().unwrap();
        doc.discard();
        assert!(!copy.exists() && !late.run().unwrap(), "a job still on its way doesn't bring it back");
        assert!(!copy.exists());
        assert_eq!(std::fs::read(&file).unwrap(), saved);
    }

    /// Agents read what the window has: with unsaved edits it writes the hidden copy and names it; the person's
    /// edits stay unsaved. Their edits brought in make the project unsaved like any edit.
    #[test]
    fn agents_read_the_unsaved_copy_and_their_edits_are_unsaved() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), Some("Agents")).unwrap();
        let mut doc = EditDoc::open(&file, "u").unwrap();
        assert_eq!(doc.copy_for_agents().unwrap(), None, "the file holds it all");
        doc.ed.tx("Add Track", |e| { e.add_track("Bass", None, None); });
        let copy = doc.copy_for_agents().unwrap().expect("unsaved edits");
        assert!(doc.unsaved(), "still unsaved");
        assert!(EditDoc::open(&copy, "agent").unwrap().song().tracks.iter().any(|t| t.name == "Bass"));
        assert!(!EditDoc::open(&file, "agent").unwrap().song().tracks.iter().any(|t| t.name == "Bass"));
        doc.save().unwrap();
        // An agent's edit (the CLI's file, as the inbox hands it) comes in: unsaved until Save.
        let mut agent = EditDoc::open(&file, "agent").unwrap();
        agent.ed.tx("agent: Add Track", |e| { e.add_track("Keys", None, None); });
        agent.save_copy(dir.path()).unwrap();
        let parts = project::read_parts(&dir.path().join("Agents 2").join("Agents 2.togeda")).unwrap();
        assert!(!doc.unsaved());
        assert!(doc.bring_in_parts(&parts).unwrap());
        assert!(doc.unsaved(), "an agent's edit is unsaved like any edit");
    }

    #[test]
    fn the_file_keeps_only_the_plug_in_settings_the_project_uses() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), Some("Settings")).unwrap();
        let mut doc = EditDoc::open(&file, "u").unwrap();
        let t = doc.song().tracks[0].id.clone();
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        doc.ed.tx("Add Plug-in", |e| { e.add_fx(&t, &project::edit::fx::NewFx { key: "k".into(), plugin: "p".into(), name: "P".into(), vendor: "v".into(), format: "AU".into(), inst: false }, false) });
        for h in [&a, &b] {
            doc.add_plugin_states([(h.clone(), vec![1, 2, 3])]);
            doc.ed.tx("Settings", |e| { e.set_fx_window_state(&t, "k", "p", Some(h), &serde_json::Value::Null, &Default::default()) });
        }
        doc.dirty = true;
        doc.save().unwrap();
        let kept: Vec<String> = project::read_parts(&file).unwrap().plugins.into_keys().collect();
        assert_eq!(kept, vec![b.clone()], "only the setting in use is written");
        assert_eq!(doc.plugin_states().len(), 2, "the older one stays in memory for Undo");
    }

    #[test]
    fn settings_a_version_names_stay_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), Some("Kept")).unwrap();
        let mut doc = EditDoc::open(&file, "u").unwrap();
        let t = doc.song().tracks[0].id.clone();
        let (a, b, c) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
        doc.ed.tx("Add Plug-in", |e| { e.add_fx(&t, &project::edit::fx::NewFx { key: "k".into(), plugin: "p".into(), name: "P".into(), vendor: "v".into(), format: "AU".into(), inst: false }, false) });
        let set = |doc: &mut EditDoc, h: &String| {
            doc.add_plugin_states([(h.clone(), h.as_bytes().to_vec())]);
            doc.ed.tx("Settings", |e| { e.set_fx_window_state(&t, "k", "p", Some(h), &serde_json::Value::Null, &Default::default()) });
        };
        set(&mut doc, &a);
        crate::versions::save_named(&mut doc, "With A").unwrap();
        set(&mut doc, &b); // passed through, in no version
        set(&mut doc, &c);
        doc.save().unwrap();
        let mut kept: Vec<String> = project::read_parts(&file).unwrap().plugins.into_keys().collect();
        kept.sort();
        assert_eq!(kept, vec![a.clone(), c.clone()], "the version's and the one in use");
        // Reopened, Restore Version finds the settings its plug-in had.
        let mut again = EditDoc::open(&file, "u2").unwrap();
        let id = again.versions.iter().find(|v| v.name.as_deref() == Some("With A")).unwrap().id.clone();
        crate::versions::restore(&mut again, &id, "today").unwrap();
        let slot = again.song().tracks.iter().find(|x| x.id == t).unwrap().fx[0].clone();
        assert_eq!(slot.state_hash.as_deref(), Some(a.as_str()));
        assert!(again.plugin_states().contains_key(&a));
    }

    #[test]
    fn edits_while_the_file_is_held_go_into_a_recovery_copy() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), Some("Mine")).unwrap();
        let other = crate::projects::create(dir.path(), Some("Other")).unwrap();
        let mut doc = EditDoc::open(&file, "u").unwrap();
        std::fs::copy(&other, &file).unwrap();
        doc.ed.tx("Add Track", |e| { e.add_track("Bass", None, None); });
        doc.dirty = true;
        let e = doc.try_save().unwrap_err();
        assert!(format!("{e:#}").contains("(recovered).togeda"), "{e:#}");
        assert!(doc.unsaved(), "still not in the project's file");
        assert!(unsaved_path(&file).exists(), "and in the hidden copy");
        let rec = doc.recovered.clone().unwrap();
        assert_eq!(rec, recovery_path(&file, &doc.name));
        let back = EditDoc::open(&rec, "u").unwrap();
        assert!(back.song().tracks.iter().any(|t| t.name == "Bass"), "the edit is in the copy");
        // Backups pruning never takes it.
        crate::autosave::prune_backups(rec.parent().unwrap(), 0);
        assert!(rec.exists());
    }

    #[test]
    fn a_projects_first_comment_saves_off_the_windows_thread() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), Some("Talk")).unwrap();
        let mut doc = EditDoc::open(&file, "u").unwrap();
        assert!(doc.ed.comments.is_none());
        doc.ed.add_comment(&serde_json::json!({"k": "song"}), "first", &[], None).unwrap();
        doc.dirty = true;
        assert!(doc.unsaved(), "a comment is an edit");
        let job = doc.save_job().expect("a job, though the comments doc is new");
        assert!(job.run().unwrap());
        doc.saved_behind(&job);
        assert!(!doc.behind);
        assert!(project::read_parts(&unsaved_path(&file)).unwrap().comments.is_some(), "the comment is in the copy");
        assert_eq!(EditDoc::open(&unsaved_path(&file), "u2").unwrap().ed.threads().len(), 1);
        doc.save().unwrap();
        assert_eq!(EditDoc::open(&file, "u2").unwrap().ed.threads().len(), 1, "and in the file once saved");
    }

    /// What an edit, Undo or Redo can change, compared as values: tracks, their clips' places and lengths, sections.
    fn shape(doc: &EditDoc) -> String {
        let tl = doc.timeline();
        let tracks: Vec<String> = tl.tracks.iter().map(|t| {
            let mut clips: Vec<String> = t.clips.iter().map(|c| format!("{}@{:.4}+{:.4}", c.id, c.start_beats, c.len_beats)).collect();
            clips.sort();
            format!("{}:{}[{}]", t.id, t.name, clips.join(","))
        }).collect();
        let mut marks: Vec<String> = doc.song().markers.iter().map(|m| format!("{m:?}")).collect();
        marks.sort();
        format!("{}|{}", tracks.join(";"), marks.join(";"))
    }

    /// Random edits, Undos and Redos (Ableton's notes: any such run, and a reopened project, must come back to the
    /// states it passed through): each Undo gives the state before the step, each Redo the one after, and the project
    /// reopened from its file is the state it was saved in, with nothing to undo past it.
    #[test]
    fn random_edits_undos_and_redos_come_back_to_the_states_they_passed() {
        for seed in [1u64, 7, 42, 2026] {
            let dir = tempfile::tempdir().unwrap();
            let file = crate::fixture::make_project(dir.path(), "Undo").unwrap().togeda;
            let mut doc = EditDoc::open(&file, "u").unwrap();
            let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut next = move |n: u64| { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; rng % n.max(1) };
            for round in 0..2 {
                // The states this session passed through, and where Undo/Redo stand among them.
                let mut states = vec![shape(&doc)];
                let mut at = 0usize;
                for step in 0..60 {
                    let what = next(10);
                    if what < 3 && at > 0 {
                        assert!(doc.undo().is_some(), "seed {seed} step {step}: an undo was there");
                        at -= 1;
                        assert_eq!(shape(&doc), states[at], "seed {seed} round {round} step {step}: Undo gives the state before");
                    } else if what < 5 && at + 1 < states.len() {
                        assert!(doc.redo().is_some(), "seed {seed} step {step}: a redo was there");
                        at += 1;
                        assert_eq!(shape(&doc), states[at], "seed {seed} round {round} step {step}: Redo gives the state after");
                    } else {
                        let steps = doc.ed.undo_steps().0.len();
                        let tl = doc.timeline();
                        let clips: Vec<(String, f64, f64)> = tl.tracks.iter().flat_map(|t| t.clips.iter().map(|c| (c.id.clone(), c.start_beats, c.len_beats))).collect();
                        let pick = (!clips.is_empty()).then(|| clips[next(clips.len() as u64) as usize].clone());
                        match (next(5), pick) {
                            (0, Some((id, _, _))) => { doc.move_clips(&[id], next(9) as f64 - 4.0, 0, false); }
                            (1, Some((id, s, l))) => { doc.split(&[id], s + l * (1 + next(3)) as f64 / 4.0); }
                            (2, Some((id, _, _))) => { doc.delete(&[id]); }
                            (3, _) => { doc.ed.tx("Add Section", |e| { e.add_marker((next(16) as f64) * PPQ * 4.0, "S"); }); }
                            _ => { doc.ed.tx("Add Track", |e| { e.add_track("T", None, None); }); }
                        }
                        // An edit that made an Undo step (one that changed nothing visible counts too: Undo steps over it).
                        if doc.ed.undo_steps().0.len() != steps {
                            states.truncate(at + 1);
                            states.push(shape(&doc));
                            at += 1;
                        }
                    }
                }
                // Back to the start of the session, then forward to its end again.
                while at > 0 { let n = doc.undo().unwrap(); at -= 1; assert_eq!(shape(&doc), states[at], "seed {seed} round {round}: undo {n} back to {at} of {}", states.len()); }
                assert_eq!(shape(&doc), states[0], "seed {seed} round {round}: undone to the start");
                assert!(doc.undo().is_none(), "nothing before the session's start");
                while at + 1 < states.len() { doc.redo().unwrap(); at += 1; }
                assert_eq!(shape(&doc), states[at], "seed {seed} round {round}: redone to the end");
                // Saved and reopened: the same state, nothing to undo past it.
                doc.dirty = true;
                doc.save().unwrap();
                let saved = shape(&doc);
                doc = EditDoc::open(&file, "u").unwrap();
                assert_eq!(shape(&doc), saved, "seed {seed}: the reopened project is the saved one");
                assert!(doc.undo().is_none(), "seed {seed}: a reopened project has nothing to undo");
                assert_eq!(shape(&doc), saved);
            }
        }
    }

    #[test]
    fn undo_brings_back_the_selection_from_before_and_redo_the_one_from_when_it_was_undone() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Sel").unwrap().togeda;
        let mut doc = EditDoc::open(&file, "u").unwrap();
        doc.set_selection(serde_json::json!({"clips": ["a"]}));
        doc.ed.tx("Add Track", |e| { e.add_track("T", None, None); });
        doc.set_selection(serde_json::json!({"clips": ["b"]}));
        let u = doc.undo_done().unwrap();
        assert_eq!(u.sel, serde_json::json!({"clips": ["a"]}));
        doc.set_selection(serde_json::json!({"clips": ["c"]}));
        assert_eq!(doc.redo_done().unwrap().sel, serde_json::json!({"clips": ["b"]}), "the selection when it was undone");
    }

    #[test]
    fn cmd_s_never_waits_for_an_agent_and_stays_unsaved() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), Some("Retry")).unwrap();
        let mut doc = EditDoc::open(&file, "u").unwrap();
        doc.ed.tx("Add Track", |e| { e.add_track("Bass", None, None); });
        doc.dirty = true;
        let _agents = project::file::lock(&file, |_, _| "busy".into()).unwrap();
        let t = std::time::Instant::now();
        assert!(!doc.try_save().unwrap());
        assert!(doc.unsaved() && t.elapsed() < std::time::Duration::from_secs(2));
        drop(_agents);
        assert!(doc.try_save().unwrap() && !doc.unsaved() && !doc.dirty);
        assert!(doc.flush().is_ok(), "nothing to write");
    }

    #[test]
    fn another_projects_file_is_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), Some("Mine")).unwrap();
        let other = crate::projects::create(dir.path(), Some("Other")).unwrap();
        let mut doc = EditDoc::open(&file, "u").unwrap();
        let tracks = doc.song().tracks.len();
        std::fs::copy(&other, &file).unwrap(); // a different project's file lands on the path
        let theirs = std::fs::read(&file).unwrap();
        assert!(doc.bring_in().unwrap_err().downcast_ref::<NotThisProject>().is_some());
        doc.dirty = true;
        let e = doc.save().unwrap_err();
        let e = format!("{e:#}");
        assert!(e.contains("a different project") && e.contains("stopped saving") && e.contains("(recovered).togeda"), "{e}");
        assert_eq!(std::fs::read(&file).unwrap(), theirs, "the file is left as it is");
        assert!(doc.held().is_some());
        assert_eq!(doc.song().tracks.len(), tracks, "nothing of it merged in");
        // An unreadable file is held too.
        std::fs::write(&file, b"not a zip").unwrap();
        assert!(doc.save().is_err() && doc.held().is_some());
        assert_eq!(std::fs::read(&file).unwrap(), b"not a zip");
    }

    #[test]
    fn the_windows_save_never_waits_for_the_agents_lock() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), Some("Busy")).unwrap();
        let mut doc = EditDoc::open(&file, "u").unwrap();
        doc.ed.tx("Add Track", |e| { e.add_track("Bass", None, None); });
        doc.dirty = true;
        let job = doc.save_job().unwrap();
        let agents = project::file::lock(&file, |_, _| "busy".into()).unwrap();
        let t = std::time::Instant::now();
        // The hidden copy is the window's alone: an agent's lock on the file never holds it up.
        assert!(job.run().unwrap());
        doc.saved_behind(&job);
        assert!(!doc.try_save().unwrap(), "busy, nothing written");
        assert!(doc.unsaved() && t.elapsed() < std::time::Duration::from_secs(2), "took {:?}", t.elapsed());
        drop(agents);
        assert!(doc.try_save().unwrap() && !doc.unsaved());
        assert_eq!(EditDoc::open(&file, "u2").unwrap().song().tracks.len(), doc.song().tracks.len());
    }

    #[test]
    fn grid_follows_zoom() {
        assert_eq!(grid_step(12.0), 1.0);
        assert_eq!(grid_step(200.0), 1.0 / 16.0);
        assert_eq!(grid_step(0.05), 16.0);
        assert_eq!(snap(2.4, 1.0), 2.0);
        assert_eq!(snap(2.6, 0.5), 2.5);
    }

    #[test]
    fn move_snaps_clamps_and_keeps_kinds_apart() {
        let t = tl();
        let sel = vec!["a2".to_string()];
        assert_eq!(plan_move(&t, &sel, 8.0, 1.3, 0, Some(1.0)), (1.0, 0));
        assert_eq!(plan_move(&t, &sel, 8.0, 1.3, 0, None), (1.3, 0));
        assert_eq!(plan_move(&t, &sel, 8.0, -20.0, 0, Some(1.0)), (-8.0, 0), "not before the start");
        assert_eq!(plan_move(&t, &sel, 8.0, 0.0, 1, Some(1.0)), (0.0, 1), "to the next audio track");
        assert_eq!(plan_move(&t, &sel, 8.0, 0.0, 2, Some(1.0)), (0.0, 1), "the MIDI track is refused, one step less");
        assert_eq!(plan_move(&t, &sel, 8.0, 0.0, -3, Some(1.0)), (0.0, 0), "off the top");
        // two clips on different tracks move together; the group can't go below the last track.
        let two = vec!["a1".to_string(), "b1".to_string()];
        assert_eq!(plan_move(&t, &two, 0.0, 0.0, 5, Some(1.0)).1, 0, "b1 would pass the MIDI track");
        assert_eq!(plan_move(&t, &["m1".to_string()], 0.0, 0.0, -1, None).1, 0);
    }

    #[test]
    fn edges_snap_to_cut_marks_before_the_grid() {
        let tl = Project { name: String::new(), bpm: 120.0, tracks: vec![], returns: vec![] };
        let mut d = DragSpec { zone: Zone::Name, ids: vec![], grab_id: "c".into(), grab_start: 4.0, grab_len: 2.0, raw_beats: 1.3, raw_tracks: 0, step: Some(1.0), marks: vec![5.4, 20.0], mark_tol: 0.25, mode: Mode::Move, raw_dy: 0.0, fine: false };
        // Move: the start lands at 5.3, next to the cut at 5.4, so it goes there (not to the grid's 5).
        assert_eq!(near_mark(5.3, &d.marks, d.mark_tol), Some(5.4));
        d.ids = vec![];
        // Trim the right edge from 6 to 5.5: the cut at 5.4 takes it.
        d.zone = Zone::EdgeR;
        d.raw_beats = -0.5;
        assert_eq!(plan(&tl, &d), Plan::Trim { left: false, edge: 5.4 });
        // Far from any cut, the grid as before.
        d.raw_beats = 3.2;
        assert_eq!(plan(&tl, &d), Plan::Trim { left: false, edge: 9.0 });
    }

    #[test]
    fn plans_and_ghosts() {
        let t = tl();
        let mut d = DragSpec { zone: Zone::Name, ids: vec!["a1".into(), "b1".into()], grab_id: "a1".into(), grab_start: 0.0, grab_len: 8.0, raw_beats: 2.4, raw_tracks: 0, step: Some(1.0), marks: vec![], mark_tol: 0.0, mode: Mode::Move, raw_dy: 0.0, fine: false };
        let p = plan(&t, &d);
        assert_eq!(p, Plan::Move { dbeats: 2.0, dtracks: 0 });
        assert_eq!(ghosts(&t, &d, &p), vec![(0, 2.0, 8.0), (1, 4.0, 4.0)]);
        assert_eq!(grabbed(&t, &d, &p), Some((0, 2.0, 8.0, true)), "others see the grabbed clip only");
        d.zone = Zone::EdgeL;
        d.raw_beats = 3.1;
        let p = plan(&t, &d);
        assert_eq!(p, Plan::Trim { left: true, edge: 3.0 });
        assert_eq!(ghosts(&t, &d, &p), vec![(0, 3.0, 5.0)]);
        assert_eq!(grabbed(&t, &d, &p), Some((0, 3.0, 5.0, false)));
        d.zone = Zone::EdgeR;
        d.raw_beats = -3.0;
        let p = plan(&t, &d);
        assert_eq!(ghosts(&t, &d, &p), vec![(0, 0.0, 5.0)]);
        assert_eq!(grabbed(&t, &d, &p), Some((0, 0.0, 5.0, false)));
        assert_eq!(grabbed(&t, &d, &Plan::Slip { dbeats: 1.0 }), None);
    }

    #[test]
    fn trim_edges() {
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeL, 1.2, Some(1.0)), 5.0);
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeL, 50.0, Some(1.0)), 12.0 - MIN_LEN, "not past the end");
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeL, -50.0, Some(1.0)), 0.0);
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeR, -2.2, Some(1.0)), 10.0);
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeR, -50.0, None), 4.0 + MIN_LEN);
    }

    #[test]
    fn an_agents_first_comment_and_version_come_in_and_survive_the_next_save() {
        let root = tempfile::tempdir().unwrap();
        let file = crate::projects::create(root.path(), Some("Night Drive")).unwrap();
        let mut win = EditDoc::open(&file, "me").unwrap();
        assert!(win.ed.comments.is_none(), "a new project has no comments doc");
        // The agent's run: the same file, a comment and a version, saved.
        let mut agent = EditDoc::open(&file, "agent").unwrap();
        agent.ed.add_comment(&serde_json::json!({}), "Louder bass", &[], None).unwrap();
        let v = crate::versions::new_version(&mut agent.ed, "named", Some("Agent mix".into()));
        crate::versions::put_version(&mut agent, v);
        agent.save().unwrap();
        let parts = project::read_parts(&file).unwrap();
        assert!(win.bring_in_parts(&parts).unwrap());
        assert!(win.ed.comments.is_some());
        assert!(win.versions.iter().any(|v| v.name.as_deref() == Some("Agent mix")));
        // The window's next save keeps both.
        win.dirty = true;
        win.save().unwrap();
        let saved = project::read_parts(&file).unwrap();
        assert!(saved.comments.is_some_and(|b| { let d = loro::LoroDoc::new(); d.import(&b).unwrap(); format!("{:?}", d.get_deep_value()).contains("Louder bass") }));
        assert!(saved.versions.iter().any(|v| v.name.as_deref() == Some("Agent mix")));
    }

    #[test]
    fn a_window_records_its_peers_and_counts_earlier_sessions_as_the_persons() {
        let root = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let file = crate::projects::create(root.path(), Some("Night Drive")).unwrap();
        let id = EditDoc::open(&file, "me").unwrap().project_id().unwrap().to_string();
        let mut first = EditDoc::open(&file, "me").unwrap();
        first.set_peer_record(data.path().to_path_buf());
        first.ed.tx("Add Track", |e| { e.add_track("Bass", None, None); });
        first.save().unwrap();
        let p1 = first.ed.doc.peer_id();
        // An agent's run in the file (not recorded: it never opens through the window).
        let mut agent = EditDoc::open(&file, "agent").unwrap();
        agent.ed.doc.set_next_commit_message("Claude: mix Bass --volume -6");
        let t = agent.song().tracks[0].id.clone();
        agent.ed.doc.set_next_commit_message("Claude: mix Bass --volume -6");
        agent.ed.set_track(&t, project::edit::TrackFields { volume_db: Some(-6.0), ..Default::default() });
        agent.save().unwrap();
        let ap = agent.ed.doc.peer_id();
        // The next session of the window.
        let mut second = EditDoc::open(&file, "me").unwrap();
        second.set_peer_record(data.path().to_path_buf());
        let own = second.own_peer_set();
        assert!(own.contains(&p1) && own.contains(&second.ed.doc.peer_id()) && !own.contains(&ap), "{own:?}");
        assert!(crate::share::own_peer_set(data.path(), &id).contains(&p1), "kv.json holds it");
        // A computer with no record yet (opened before it existed) takes the file's peers, but not an agent's.
        let fresh = tempfile::tempdir().unwrap();
        let mut third = EditDoc::open(&file, "me").unwrap();
        third.set_peer_record(fresh.path().to_path_buf());
        let own = third.own_peer_set();
        assert!(own.contains(&p1) && !own.contains(&ap), "{own:?}");
        assert!(third.agent_edits().iter().any(|e| e.by == "Claude"), "the agent's run still shows as an agent's");
    }

    /// Groups and VCAs are rows of the timeline (no clips), each track names the groups it sits in, a move passes
    /// over a group's row, and the engine's tracks stay the clip tracks then the groups and VCAs.
    #[test]
    fn groups_and_vcas_are_rows_with_their_members_under_them() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Groups").unwrap().togeda;
        let mut doc = EditDoc::open(&file, "u1").unwrap();
        let ids: Vec<String> = doc.timeline().tracks.iter().map(|t| t.id.clone()).collect();
        assert!(ids.len() >= 2);
        let g = doc.ed.group_tracks(&ids[..2], "Band", true).unwrap();
        let tl = doc.timeline();
        assert_eq!(tl.tracks[0].id, g, "the group's row comes first, where its first member was");
        assert!(tl.tracks[0].group && tl.tracks[0].closed && tl.tracks[0].clips.is_empty());
        assert_eq!((tl.tracks[1].parents.clone(), tl.tracks[2].parents.clone()), (vec![g.clone()], vec![g.clone()]));
        let song = doc.ed.song();
        let engine = crate::session::snapshot_track_ids(&song, &tl);
        assert_eq!(engine.iter().filter(|x| **x == g).count(), 1, "a group is one engine track");
        assert_eq!(engine.last(), Some(&g), "after the tracks with clips");
        // A clip of the second member dragged up two rows lands nowhere: the group's row takes no clips.
        let c = tl.tracks[2].clips[0].id.clone();
        assert_eq!(plan_move(&tl, &[c.clone()], 0.0, 0.0, -2, None).1, -1);
        if let Ok(keep) = std::env::var("TOGEDA_KEEP_GROUPS") { doc.save().unwrap(); std::fs::copy(&file, keep).unwrap(); }
    }

    #[test]
    fn a_project_renamed_in_finder_takes_its_new_name() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), None).unwrap();
        assert_eq!(file, dir.path().join("Untitled/Untitled.togeda"));
        let renamed_dir = dir.path().join("Night Drive");
        std::fs::rename(dir.path().join("Untitled"), &renamed_dir).unwrap();
        let renamed_file = renamed_dir.join("Night Drive.togeda");
        std::fs::rename(renamed_dir.join("Untitled.togeda"), &renamed_file).unwrap();
        let mut doc = EditDoc::open(&renamed_file, "u").unwrap();
        assert_eq!(doc.name, "Night Drive");
        // The next Save writes the new name into the file.
        doc.save().unwrap();
        assert_eq!(project::read_parts(&renamed_file).unwrap().name.as_deref(), Some("Night Drive"));
        // A stored name with "/" or ":" keeps those characters when the folder only replaced them.
        let slash = crate::projects::create(dir.path(), Some("Part 1/2: Intro")).unwrap();
        assert_eq!(EditDoc::open(&slash, "u").unwrap().name, "Part 1/2: Intro");
    }

    #[test]
    fn a_project_outside_its_own_folder_keeps_its_stored_name() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::projects::create(dir.path(), Some("Morning")).unwrap();
        let desk = dir.path().join("Desktop");
        std::fs::create_dir_all(&desk).unwrap();
        let copy = desk.join("Song.togeda");
        std::fs::copy(&file, &copy).unwrap();
        assert_eq!(EditDoc::open(&copy, "u").unwrap().name, "Morning");
    }
}
