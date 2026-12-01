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

/// One lane's stretch under one moved clip: where it was (`s`..`e` on `node`), where it goes (`to`, shifted by `dt`).
#[derive(Clone, Debug, PartialEq)]
pub struct Part { pub node: String, pub target: &'static str, pub to: String, pub s: f64, pub e: f64, pub dt: f64, pub pts: Vec<(f64, f64)> }

fn track_of<'a>(song: &'a Song, id: &str) -> Option<&'a project::types::Track> { song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).find(|t| t.id == id) }
/// What a lane shows with no points: the track's fader or pan.
fn base(song: &Song, node: &str, target: &str) -> f64 {
    track_of(song, node).map_or(0.0, |t| if target == "vol" { t.volume_db } else { t.pan })
}
fn points<'a>(song: &'a Song, node: &str, target: &str) -> &'a [project::types::AutoPt] {
    song.auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(&[], |l| &l.pts)
}

/// The stretches the moves carry, read from the song as it is before they happen.
pub fn parts(song: &Song, moves: &[Move]) -> Vec<Part> {
    let mut out = vec![];
    for m in moves {
        let Some(c) = song.clips.iter().find(|c| c.id == m.id) else { continue };
        if c.lane.is_some() { continue; }
        let (s, e, dt) = (c.span.s, c.end_tick, m.span.s - c.span.s);
        if dt == 0.0 && m.span.t == c.span.t { continue; }
        for target in TARGETS {
            let pts = points(song, &c.span.t, target);
            if pts.is_empty() || (target == "pan" && track_of(song, &m.span.t).is_some_and(|t| t.vca)) { continue; }
            let mut keep = vec![(s, value_at(pts, target, s))];
            keep.extend(pts.iter().filter(|p| p.tick > s && p.tick < e).map(|p| (p.tick, p.v)));
            keep.push((e, value_at(pts, target, e)));
            out.push(Part { node: c.span.t.clone(), target, to: m.span.t.clone(), s, e, dt, pts: keep });
        }
    }
    out
}

/// Writes the parts inside an open step, after the clips moved: the old stretch flattened (not for a copy), the new one drawn.
pub fn apply(ed: &mut Editor, parts: &[Part], copy: bool) {
    let put = |ed: &mut Editor, node: &str, target: &str, s: f64, e: f64, pts: &[(f64, f64)]| {
        let song = ed.song();
        let edit = replace_range(points(&song, node, target), node, target, s, e, pts, base(&song, node, target));
        ed.edit_auto(&edit.node, &edit.target, &edit.remove, &edit.put);
    };
    if !copy { for p in parts { put(ed, &p.node, p.target, p.s, p.e, &[]); } }
    for p in parts {
        let s = (p.s + p.dt).max(0.0);
        let shifted: Vec<(f64, f64)> = p.pts.iter().map(|q| ((q.0 + p.dt).max(0.0), q.1)).collect();
        put(ed, &p.to, p.target, s, s + (p.e - p.s), &shifted);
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
        d.ed.tx("move", |e| { e.place_clips(vec![mv], false); apply(e, &ps, false); });
        let after = d.song();
        let lane = points(&after, &node, "vol");
        assert!(lane.iter().any(|p| p.tick == mid + dt && (p.v + 12.0).abs() < 1e-6), "the dip moved with the clip: {lane:?}");
        assert!(!lane.iter().any(|p| p.tick == mid && (p.v + 12.0).abs() < 1e-6), "and left its old place");
    }
}
