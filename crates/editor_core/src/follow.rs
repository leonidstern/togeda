//! Automation Follows Edit (Pro Tools; web main.tsx placeFollowing; Leo 2026-10-31, per person, off by default): moving
//! clips takes their track's volume and pan automation along. What a clip's stretch of each lane held is read before
//! anything moves (clips moved together don't pick up each other's lines), the old stretch is flattened, and the stretch
//! is written at the clip's new place. A copy leaves the old stretch where it is.
use crate::lanes::record::replace_range;
use crate::lanes::values::value_at;
use project::edit::{Editor, Move};
use project::types::Song;

/// Automation Follows Edit, a per-person switch (the editor's prefs "autoFollows").
pub const PREF: &str = "autoFollows";
pub fn on() -> bool { crate::prefs::get_bool(PREF).unwrap_or(false) }
pub fn set(on: bool) { crate::prefs::set(PREF, serde_json::Value::Bool(on)); }

const TARGETS: [&str; 2] = ["vol", "pan"];

/// One lane's stretch under one moved clip: where it was (`s`..`e` on `node`), where it goes (`to`; the stretch is fitted
/// to the clip's new place). `at` is the clip's index in the accepted moves, which is where `place_clips` lists its id.
#[derive(Clone, Debug, PartialEq)]
pub struct Part { pub id: String, pub node: String, pub target: &'static str, pub to: String, pub s: f64, pub e: f64, pub at: usize, pub pts: Vec<(f64, f64)> }

fn track_of<'a>(song: &'a Song, id: &str) -> Option<&'a project::types::Track> { song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).find(|t| t.id == id) }
/// What a lane shows with no points: the track's fader or pan.
fn base(song: &Song, node: &str, target: &str) -> f64 {
    track_of(song, node).map_or(0.0, |t| if target == "vol" { t.volume_db } else { t.pan })
}
fn points<'a>(song: &'a Song, node: &str, target: &str) -> &'a [project::types::AutoPt] {
    song.auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(&[], |l| &l.pts)
}

/// What a lane holds just inside `tick` on its left: at a jump (two points on one tick) the earlier point's value, else
/// the line there. (`value_at` takes the later one, which is right for a clip's start and wrong for its end.)
fn left_at(pts: &[project::types::AutoPt], target: &str, tick: f64) -> f64 {
    let same: Vec<_> = pts.iter().filter(|p| p.tick == tick).collect();
    if same.len() >= 2 { same[0].v } else { value_at(pts, target, tick) }
}

/// The stretches the moves carry, read from the song as it is before they happen. `moves` are the accepted ones, in the
/// order `place_clips` places them.
pub fn parts(song: &Song, moves: &[Move]) -> Vec<Part> {
    let mut out = vec![];
    for (at, m) in moves.iter().enumerate() {
        let Some(c) = song.clips.iter().find(|c| c.id == m.id) else { continue };
        if c.lane.is_some() { continue; }
        let (s, e, dt) = (c.span.s, c.end_tick, m.span.s - c.span.s);
        if dt == 0.0 && m.span.t == c.span.t { continue; }
        for target in TARGETS {
            let pts = points(song, &c.span.t, target);
            if pts.is_empty() || (target == "pan" && track_of(song, &m.span.t).is_some_and(|t| t.vca)) { continue; }
            let mut keep = vec![(s, value_at(pts, target, s))];
            keep.extend(pts.iter().filter(|p| p.tick > s && p.tick < e).map(|p| (p.tick, p.v)));
            keep.push((e, left_at(pts, target, e)));
            out.push(Part { id: m.id.clone(), node: c.span.t.clone(), target, to: m.span.t.clone(), s, e, at, pts: keep });
        }
    }
    out
}

/// Writes the parts inside an open step, after the clips moved (`placed` is what `place_clips` returned): the old stretch
/// flattened (not for a copy), the new one drawn over the clip's own new span, so a clip that is longer or shorter in
/// ticks at the new tempo takes the stretch stretched or squeezed with it and nothing outside it is touched.
pub fn apply(ed: &mut Editor, parts: &[Part], copy: bool, placed: &[String]) {
    let put = |ed: &mut Editor, node: &str, target: &str, s: f64, e: f64, pts: &[(f64, f64)]| {
        let song = ed.song();
        let edit = replace_range(points(&song, node, target), node, target, s, e, pts, base(&song, node, target));
        ed.edit_auto(&edit.node, &edit.target, &edit.remove, &edit.put);
    };
    if !copy { for p in parts { put(ed, &p.node, p.target, p.s, p.e, &[]); } }
    let song = ed.song();
    for p in parts {
        let id = if copy { placed.get(p.at) } else { Some(&p.id) };
        let Some(c) = id.and_then(|id| song.clips.iter().find(|c| &c.id == id)) else { continue };
        let (ds, de) = (c.span.s, c.end_tick);
        if de <= ds || p.e <= p.s { continue; }
        let k = (de - ds) / (p.e - p.s);
        let fitted: Vec<(f64, f64)> = p.pts.iter().map(|q| ((ds + (q.0 - p.s) * k).clamp(ds, de), q.1)).collect();
        put(ed, &p.to, p.target, ds, de, &fitted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;

    #[test]
    fn a_moved_clip_takes_its_volume_line_along() {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Follow").unwrap().togeda;
        let mut d = EditDoc::open(&path, "t").unwrap();
        let song = d.song();
        let c = song.clips.iter().find(|c| c.lane.is_none()).unwrap().clone();
        let node = c.span.t.clone();
        let mid = (c.span.s + c.end_tick) / 2.0;
        d.ed.tx("pts", |e| {
            e.edit_auto(&node, "vol", &[], &[project::edit::auto::AutoPut { id: None, tick: c.span.s, v: -6.0, sub: Some(0.0) }, project::edit::auto::AutoPut { id: None, tick: mid, v: -12.0, sub: Some(0.0) }]);
        });
        let song = d.song();
        let dt = 4.0 * project::PPQ;
        let mv = Move { id: c.id.clone(), span: project::types::Span { s: c.span.s + dt, ..c.span.clone() }, lane: None };
        let ps = parts(&song, &[mv.clone()]);
        assert_eq!(ps.len(), 1);
        assert!((ps[0].pts[0].1 - -6.0).abs() < 1e-6);
        assert!(ps[0].pts.iter().any(|p| p.0 == mid && (p.1 + 12.0).abs() < 1e-6));
        d.ed.tx("move", |e| { let r = e.place_clips(vec![mv], false); apply(e, &ps, false, &r); });
        let after = d.song();
        let lane = points(&after, &node, "vol");
        assert!(lane.iter().any(|p| p.tick == mid + dt && (p.v + 12.0).abs() < 1e-6), "the dip moved with the clip: {lane:?}");
        assert!(!lane.iter().any(|p| p.tick == mid && (p.v + 12.0).abs() < 1e-6), "and left its old place");
    }

    fn open() -> (EditDoc, project::types::Clip, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Follow").unwrap().togeda;
        std::mem::forget(dir);
        let d = EditDoc::open(&path, "t").unwrap();
        let song = d.song();
        let c = song.clips.iter().find(|c| c.lane.is_none() && !c.midi).unwrap().clone();
        let tracks = song.tracks.iter().map(|t| t.id.clone()).collect();
        (d, (*c).clone(), tracks)
    }
    fn put(d: &mut EditDoc, node: &str, pts: &[(f64, f64)]) {
        let puts: Vec<_> = pts.iter().map(|&(t, v)| project::edit::auto::AutoPut { id: None, tick: t, v, sub: Some(0.0) }).collect();
        d.ed.tx("pts", |e| { e.edit_auto(node, "vol", &[], &puts); });
    }

    #[test]
    fn a_refused_move_takes_no_automation_along() {
        let (mut d, c, tracks) = open();
        let node = c.span.t.clone();
        let mid = (c.span.s + c.end_tick) / 2.0;
        put(&mut d, &node, &[(c.span.s, -6.0), (mid, -12.0)]);
        // The audio clip onto the MIDI track: it doesn't fit there, so it stays and so does its line.
        let midi = d.song().tracks.iter().find(|t| t.midi).unwrap().id.clone();
        assert!(tracks.contains(&midi));
        let mv = Move { id: c.id.clone(), span: project::types::Span { t: midi, s: c.span.s + 4.0 * project::PPQ, ..c.span.clone() }, lane: None };
        let before = points(&d.song(), &node, "vol").to_vec();
        d.ed.tx("move", |e| {
            let ok = e.accepted_moves(vec![mv], false);
            assert!(ok.is_empty());
            let ps = parts(&e.song(), &ok);
            let r = e.place_clips(ok, false);
            apply(e, &ps, false, &r);
        });
        let after = d.song();
        assert_eq!(points(&after, &node, "vol").iter().map(|p| (p.tick, p.v)).collect::<Vec<_>>(), before.iter().map(|p| (p.tick, p.v)).collect::<Vec<_>>());
        assert_eq!(after.clips.iter().find(|x| x.id == c.id).unwrap().span.s, c.span.s);
    }

    #[test]
    fn a_jump_at_the_clip_end_keeps_the_value_inside() {
        let pt = |id: &str, tick: f64, v: f64| project::types::AutoPt { id: id.into(), tick, v, sub: 0 };
        // pan sits at 1 inside the clip (0..4) and jumps back to 0 on its end tick
        let pts = [pt("a", 0.0, 0.0), pt("b", 0.0, 1.0), pt("c", 4.0, 1.0), pt("d", 4.0, 0.0)];
        assert_eq!(left_at(&pts, "pan", 4.0), 1.0, "inside the end, not the jump after it");
        assert_eq!(value_at(&pts, "pan", 0.0), 1.0, "at the start the later point is inside");
        // a continuous line: ordinary interpolation
        let line = [pt("a", 0.0, 0.0), pt("b", 8.0, 1.0)];
        assert_eq!(left_at(&line, "pan", 4.0), 0.5);
    }

    #[test]
    fn a_clip_at_a_slower_tempo_takes_the_line_over_its_own_length_and_leaves_what_follows() {
        let (mut d, c, _) = open();
        let node = c.span.t.clone();
        let len = c.end_tick - c.span.s;
        let mid = c.span.s + len / 2.0;
        put(&mut d, &node, &[(c.span.s, -6.0), (mid, -12.0), (c.end_tick, -6.0)]);
        // From a bar past the clip the tempo halves: a clip moved there is half as long in ticks.
        let from = c.end_tick + 8.0 * project::PPQ;
        d.ed.edit_tempo(&[project::edit::TempoPut { id: None, tick: Some(from), bpm: Some(60.0), ramp: None }], &[]).unwrap();
        let song = d.song();
        let c = song.clips.iter().find(|x| x.id == c.id).unwrap().clone();
        let to = from + 4.0 * project::PPQ;
        let sentinel = to + len * 0.75; // inside the clip's old length at the new place, beyond its real end
        put(&mut d, &node, &[(sentinel, -20.0)]);
        let song = d.song();
        let mv = Move { id: c.id.clone(), span: project::types::Span { s: to, ..c.span.clone() }, lane: None };
        d.ed.tx("move", |e| {
            let ok = e.accepted_moves(vec![mv], false);
            let ps = parts(&song, &ok);
            let r = e.place_clips(ok, false);
            apply(e, &ps, false, &r);
        });
        let after = d.song();
        let moved = after.clips.iter().find(|x| x.id == c.id).unwrap();
        let (ds, de) = (moved.span.s, moved.end_tick);
        assert!(de - ds < len * 0.9, "shorter in ticks at 60 BPM: {} of {}", de - ds, len);
        let lane = points(&after, &node, "vol");
        assert!(lane.iter().any(|p| p.tick == sentinel && p.v == -20.0), "what follows the clip stays: {lane:?}");
        let dip = lane.iter().find(|p| (p.v + 12.0).abs() < 1e-6 && p.tick >= ds).expect("the dip came along");
        assert!((dip.tick - (ds + (de - ds) / 2.0)).abs() < 1.0, "in the middle of the clip's own new span: {} vs {}", dip.tick, ds + (de - ds) / 2.0);
        assert!(!lane.iter().any(|p| p.tick > de && p.tick < sentinel), "nothing written past the clip's end");
    }
}
