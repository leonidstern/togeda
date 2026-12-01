//! Editing the timeline (M3b): hit testing, drag math and the document that writes the edits.
//! No window in here. The pure functions (`hit`, `grid_step`, `snap`, `plan_move`, `plan_trim`) take the timeline view
//! (`project::Project`, what is drawn); `EditDoc` wraps `project::edit::Editor` (named undo steps, per-user undo) and saves
//! back to the `.togeda`. Behavior follows web/src/arrange: the clip's name bar moves it, its edges trim, a click selects.
use anyhow::Result;
use project::edit::{src_to_ticks, ticks_to_src, Editor, Env, Move};
use project::types::{Song, Span};
use project::{Project, PPQ};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Height of a clip's name bar and width of its edge zones, in px (draw.rs paints the same name bar).
pub const NAME_H: f32 = 16.0;
pub const EDGE_PX: f32 = 6.0;
/// Shortest clip a trim leaves, in beats.
pub const MIN_LEN: f64 = 1.0 / 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone { Name, Body, EdgeL, EdgeR }

#[derive(Debug, Clone, PartialEq)]
pub struct Hit { pub track: usize, pub clip: usize, pub id: String, pub zone: Zone }

/// What the pointer is over. `x` and `y` are relative to the arrangement's top-left corner (right of the headers, under
/// the ruler); the view is its scroll (`x_beats`, `y_px`), zoom and the track height. Later clips are on top.
pub fn hit(tl: &Project, x: f32, y: f32, x_beats: f64, y_px: f32, ppb: f64, track_h: f32) -> Option<Hit> {
    if x < 0.0 || y < 0.0 { return None; }
    let ti = ((y + y_px) / track_h).floor() as usize;
    let t = tl.tracks.get(ti)?;
    let ty = y + y_px - ti as f32 * track_h; // in the lane
    if ty < 1.0 || ty > track_h - 1.0 { return None; }
    for (ci, c) in t.clips.iter().enumerate().rev() {
        let x0 = ((c.start_beats - x_beats) * ppb) as f32 + 1.0;
        let w = (c.len_beats * ppb) as f32 - 1.0;
        if x < x0 || x > x0 + w { continue; }
        let edge = EDGE_PX.min(w / 3.0);
        let zone = if x < x0 + edge { Zone::EdgeL } else if x > x0 + w - edge { Zone::EdgeR } else if ty < 1.0 + NAME_H { Zone::Name } else { Zone::Body };
        return Some(Hit { track: ti, clip: ci, id: c.id.clone(), zone });
    }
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
/// `raw` how far the pointer moved. Snaps the grabbed clip's new start to `step` (None: free), keeps every moved clip at
/// or after 0, and gives up the track shift when a MIDI clip would land on an audio track or the other way round.
pub fn plan_move(tl: &Project, sel: &[String], grab: f64, raw_beats: f64, raw_tracks: isize, step: Option<f64>) -> (f64, isize) {
    let mut starts = vec![];
    let mut rows = vec![];
    for (ti, t) in tl.tracks.iter().enumerate() {
        for c in &t.clips {
            if sel.contains(&c.id) { starts.push(c.start_beats); rows.push((ti, t.midi)); }
        }
    }
    if starts.is_empty() { return (0.0, 0); }
    let mut d = match step { Some(s) => snap(grab + raw_beats, s) - grab, None => raw_beats };
    let first = starts.iter().cloned().fold(f64::INFINITY, f64::min);
    if first + d < 0.0 { d = -first; }
    let n = tl.tracks.len() as isize;
    let lo = rows.iter().map(|r| r.0 as isize).min().unwrap();
    let hi = rows.iter().map(|r| r.0 as isize).max().unwrap();
    let mut dt = raw_tracks.clamp(-lo, n - 1 - hi);
    let fits = |dt: isize| rows.iter().all(|&(ti, midi)| tl.tracks[(ti as isize + dt) as usize].midi == midi);
    while dt != 0 && !fits(dt) { dt -= dt.signum(); }
    (d, dt)
}

/// A trim: the new edge in beats. `Left` moves the start (the audio stays where it is), `Right` the end.
pub fn plan_trim(start: f64, len: f64, zone: Zone, raw_beats: f64, step: Option<f64>) -> f64 {
    let end = start + len;
    match zone {
        Zone::EdgeL => {
            let e = match step { Some(s) => snap(start + raw_beats, s), None => start + raw_beats };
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
}

/// How near a cut mark, in pixels, a dragged edge snaps to it.
pub const MARK_PX: f32 = 8.0;

/// The nearest mark within `tol` of `beat`.
pub fn near_mark(beat: f64, marks: &[f64], tol: f64) -> Option<f64> {
    marks.iter().copied().filter(|m| (m - beat).abs() <= tol).min_by(|a, b| (a - beat).abs().total_cmp(&(b - beat).abs()))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    Move { dbeats: f64, dtracks: isize },
    /// The new start (left) or end (right) of the grabbed clip, in beats.
    Trim { left: bool, edge: f64 },
}

pub fn plan(tl: &Project, d: &DragSpec) -> Plan {
    match d.zone {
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

/// Where the dragged clips would land: (track row, start, length) in beats.
pub fn ghosts(tl: &Project, d: &DragSpec, p: &Plan) -> Vec<(usize, f64, f64)> {
    let mut out = vec![];
    for (ti, t) in tl.tracks.iter().enumerate() {
        for c in &t.clips {
            match p {
                Plan::Move { dbeats, dtracks } if d.ids.contains(&c.id) => out.push(((ti as isize + dtracks) as usize, c.start_beats + dbeats, c.len_beats)),
                Plan::Trim { left: true, edge } if c.id == d.grab_id => out.push((ti, *edge, c.start_beats + c.len_beats - edge)),
                Plan::Trim { left: false, edge } if c.id == d.grab_id => out.push((ti, c.start_beats, edge - c.start_beats)),
                _ => {}
            }
        }
    }
    out
}

/// The project being edited: the `Editor`, the file it saves to, and the parts of the `.togeda` the editor doesn't hold.
pub struct EditDoc {
    pub ed: Editor,
    pub path: PathBuf,
    pub name: String,
    project: Option<String>,
    plugins: BTreeMap<String, Vec<u8>>,
    /// Named and auto versions kept in the .togeda (versions.json), newest last; deleted ones are kept with `deleted`.
    pub versions: Vec<project::types::LocalVersion>,
    pub dirty: bool,
}

impl EditDoc {
    pub fn open(path: &Path, user: &str) -> Result<EditDoc> { Self::open_with(path, user, Env::real()) }
    pub fn open_with(path: &Path, user: &str, env: Env) -> Result<EditDoc> {
        let parts = project::read_parts(path)?;
        let ed = Editor::open(path, user, env)?;
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        Ok(EditDoc { ed, path: path.to_path_buf(), name: parts.name.clone().unwrap_or(stem), project: parts.project, plugins: parts.plugins, versions: parts.versions, dirty: false })
    }
    pub fn song(&self) -> Rc<Song> { self.ed.song() }
    /// The timeline view, redrawn from the model.
    pub fn timeline(&self) -> Project {
        let mut tl = self.song().timeline();
        tl.name = self.name.clone();
        tl
    }
    fn tick_of(beats: f64) -> f64 { (beats * PPQ).round() }

    /// Moves (or with `copy` copies) the clips by `dbeats` and `dtracks` through the timeline's track list. Returns the ids
    /// now holding them (the copies' new ids when copying).
    pub fn move_clips(&mut self, sel: &[String], dbeats: f64, dtracks: isize, copy: bool) -> Vec<String> {
        let song = self.song();
        let tl = self.timeline();
        let dt = Self::tick_of(dbeats);
        let mut moves = vec![];
        for c in &song.clips {
            if !sel.contains(&c.id) { continue; }
            let Some(ti) = tl.tracks.iter().position(|t| t.id == c.span.t) else { continue };
            let to = ti as isize + dtracks;
            if to < 0 || to as usize >= tl.tracks.len() { continue; }
            moves.push(Move { id: c.id.clone(), span: Span { t: tl.tracks[to as usize].id.clone(), s: (c.span.s + dt).max(0.0), ..c.span.clone() }, lane: None });
        }
        if moves.is_empty() || (dt == 0.0 && dtracks == 0 && !copy) { return sel.to_vec(); }
        let r = self.ed.tx(if copy { "Copy Clips" } else { "Move Clips" }, |e| e.place_clips(moves, copy));
        self.dirty = true;
        r
    }

    /// Trims one clip's start or end to `edge_beats` (a timeline position); the audio inside stays where it is.
    pub fn trim(&mut self, id: &str, left: bool, edge_beats: f64) -> bool {
        let song = self.song();
        let Some(c) = song.clips.iter().find(|c| c.id == id) else { return false };
        let edge = Self::tick_of(edge_beats);
        let new = if left {
            let dt = edge - c.span.s;
            if dt == 0.0 { return false; }
            let sgn = dt.signum();
            let mut cut = sgn * ticks_to_src(&song, c, dt.abs(), c.span.o);
            if c.span.o + cut < 0.0 { cut = -c.span.o; } // not before the sound's start
            if cut >= c.span.n { return false; }
            let ticks = if cut == 0.0 { 0.0 } else { cut.signum() * src_to_ticks(&song, c, cut.abs(), c.span.o) };
            Span { t: c.span.t.clone(), s: c.span.s + ticks, o: c.span.o + cut, n: c.span.n - cut }
        } else {
            let len = edge - c.span.s;
            if len <= 0.0 { return false; }
            let mut n = ticks_to_src(&song, c, len, c.span.o);
            if let (Some(h), false) = (&c.blob, c.midi) { // not past the sound's end
                if let Some(f) = song.files.iter().find(|f| &f.hash == h) { n = n.min((f.frames - c.span.o).max(1.0)); }
            }
            if n == c.span.n { return false; }
            Span { n: n.round(), ..c.span.clone() }
        };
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
    /// Cmd+Z: the name of the step undone.
    pub fn undo(&mut self) -> Option<String> {
        let d = self.ed.undo()?;
        self.dirty = true;
        Some(d.name.unwrap_or_default())
    }
    pub fn redo(&mut self) -> Option<String> {
        let d = self.ed.redo()?;
        self.dirty = true;
        Some(d.name.unwrap_or_default())
    }

    /// Imports what another writer (an agent's `togeda` run) saved into the file since: merges, never replaces.
    /// True when the song or the comments gained edits.
    pub fn bring_in(&mut self) -> Result<bool> {
        let parts = project::read_parts(&self.path)?;
        let before = (self.ed.doc.oplog_vv(), self.ed.comments.as_ref().map(|c| c.oplog_vv()));
        self.ed.doc.import(&parts.song).map_err(|e| anyhow::anyhow!("song.loro: {e}"))?;
        if let (Some(c), Some(b)) = (&self.ed.comments, &parts.comments) { c.import(b).map_err(|e| anyhow::anyhow!("comments.loro: {e}"))?; }
        let after = (self.ed.doc.oplog_vv(), self.ed.comments.as_ref().map(|c| c.oplog_vv()));
        let changed = before != after;
        if changed { self.ed.remote_changed(); self.dirty = true; }
        Ok(changed)
    }

    /// Writes the `.togeda` (the file next to it is replaced only once the new one is whole).
    pub fn save(&mut self) -> Result<()> {
        // One writer at a time (agents' `togeda` takes the same lock), and what an agent saved meanwhile comes in first.
        let _lock = crate::agents::lock(&self.path)?;
        self.bring_in()?;
        let tmp = self.path.with_extension("togeda.tmp");
        let at = self.ed.now();
        self.ed.save(&tmp, self.project.as_deref(), &self.name, at, self.plugins.clone(), self.versions.clone())?;
        std::fs::rename(&tmp, &self.path)?;
        self.dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::{Clip, Track};

    fn clip(id: &str, s: f64, l: f64) -> Clip { Clip { id: id.into(), name: id.into(), start_beats: s, len_beats: l, hash: None, notes: vec![] } }
    fn tl() -> Project {
        Project { name: "t".into(), bpm: 120.0, tracks: vec![
            Track { id: "a".into(), name: "A".into(), color: 0, midi: false, clips: vec![clip("a1", 0.0, 8.0), clip("a2", 8.0, 4.0)] },
            Track { id: "b".into(), name: "B".into(), color: 0, midi: false, clips: vec![clip("b1", 2.0, 4.0)] },
            Track { id: "m".into(), name: "M".into(), color: 0, midi: true, clips: vec![clip("m1", 0.0, 4.0)] },
        ] }
    }

    #[test]
    fn hits_zones_and_tracks() {
        let t = tl();
        // ppb 10, no scroll, track height 64. a1 spans x 1..79.
        let h = hit(&t, 40.0, 5.0, 0.0, 0.0, 10.0, 64.0).unwrap();
        assert_eq!((h.id.as_str(), h.zone), ("a1", Zone::Name));
        assert_eq!(hit(&t, 40.0, 40.0, 0.0, 0.0, 10.0, 64.0).unwrap().zone, Zone::Body);
        assert_eq!(hit(&t, 3.0, 40.0, 0.0, 0.0, 10.0, 64.0).unwrap().zone, Zone::EdgeL);
        assert_eq!(hit(&t, 78.0, 40.0, 0.0, 0.0, 10.0, 64.0).unwrap().zone, Zone::EdgeR);
        assert_eq!(hit(&t, 90.0, 40.0, 0.0, 0.0, 10.0, 64.0).unwrap().id, "a2");
        assert_eq!(hit(&t, 30.0, 70.0, 0.0, 0.0, 10.0, 64.0).unwrap().id, "b1");
        assert!(hit(&t, 150.0, 40.0, 0.0, 0.0, 10.0, 64.0).is_none(), "empty lane");
        assert!(hit(&t, 30.0, 400.0, 0.0, 0.0, 10.0, 64.0).is_none(), "below the last track");
        // scrolled: 2 beats right, 64 px down: a1 starts left of the view, b1 is the first row.
        assert_eq!(hit(&t, 5.0, 40.0, 2.0, 64.0, 10.0, 64.0).unwrap().id, "b1");
        // a tiny clip keeps a body: the edges take at most a third each.
        let mut t2 = tl();
        t2.tracks[0].clips = vec![clip("s", 0.0, 0.6)];
        assert_eq!(hit(&t2, 3.0, 40.0, 0.0, 0.0, 10.0, 64.0).unwrap().zone, Zone::Body);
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
        let tl = Project { name: String::new(), bpm: 120.0, tracks: vec![] };
        let mut d = DragSpec { zone: Zone::Name, ids: vec![], grab_id: "c".into(), grab_start: 4.0, grab_len: 2.0, raw_beats: 1.3, raw_tracks: 0, step: Some(1.0), marks: vec![5.4, 20.0], mark_tol: 0.25 };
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
        let mut d = DragSpec { zone: Zone::Name, ids: vec!["a1".into(), "b1".into()], grab_id: "a1".into(), grab_start: 0.0, grab_len: 8.0, raw_beats: 2.4, raw_tracks: 0, step: Some(1.0), marks: vec![], mark_tol: 0.0 };
        let p = plan(&t, &d);
        assert_eq!(p, Plan::Move { dbeats: 2.0, dtracks: 0 });
        assert_eq!(ghosts(&t, &d, &p), vec![(0, 2.0, 8.0), (1, 4.0, 4.0)]);
        d.zone = Zone::EdgeL;
        d.raw_beats = 3.1;
        let p = plan(&t, &d);
        assert_eq!(p, Plan::Trim { left: true, edge: 3.0 });
        assert_eq!(ghosts(&t, &d, &p), vec![(0, 3.0, 5.0)]);
        d.zone = Zone::EdgeR;
        d.raw_beats = -3.0;
        let p = plan(&t, &d);
        assert_eq!(ghosts(&t, &d, &p), vec![(0, 0.0, 5.0)]);
    }

    #[test]
    fn trim_edges() {
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeL, 1.2, Some(1.0)), 5.0);
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeL, 50.0, Some(1.0)), 12.0 - MIN_LEN, "not past the end");
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeL, -50.0, Some(1.0)), 0.0);
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeR, -2.2, Some(1.0)), 10.0);
        assert_eq!(plan_trim(4.0, 8.0, Zone::EdgeR, -50.0, None), 4.0 + MIN_LEN);
    }
}
