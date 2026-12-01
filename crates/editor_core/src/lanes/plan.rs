//! What a lane edit writes, planned from the points as they are and where the pointer went (autoEdit.ts, automation.ts
//! toggleHold). Pure: each plan is a `LaneEdit`, a named undo step for `project::edit::Editor::edit_auto`.
use super::values::{clamp, from_frac, to_frac};
use project::edit::auto::AutoPut;
use project::types::AutoPt;

/// One lane edit: points taken out and points put in (an id moves one, none makes a new one), named for Undo.
#[derive(Clone)]
pub struct LaneEdit { pub name: &'static str, pub node: String, pub target: String, pub remove: Vec<String>, pub put: Vec<AutoPut> }

impl LaneEdit {
    fn new(name: &'static str, node: &str, target: &str) -> LaneEdit { LaneEdit { name, node: node.into(), target: target.into(), remove: vec![], put: vec![] } }
    pub fn is_empty(&self) -> bool { self.remove.is_empty() && self.put.is_empty() }
}
fn put_of(p: &AutoPt, tick: f64, v: f64) -> AutoPut { AutoPut { id: Some(p.id.clone()), tick, v, sub: Some(p.sub as f64) } }

/// The spot a dragged point group lands on: the grabbed point's new tick is snapped (`step` ticks; None: free) and
/// the others keep their distance to it; nothing goes before tick 0. Values move by `d_frac` of the lane's travel,
/// each kept inside the lane. Returns the new (tick, value) by id.
pub fn drag_points(orig: &[AutoPt], target: &str, grab_tick: f64, d_ticks: f64, d_frac: f64, step: Option<f64>) -> Vec<(String, f64, f64)> {
    let mut to = grab_tick + d_ticks;
    if let Some(s) = step { to = (to / s).round() * s; }
    let first = orig.iter().map(|p| p.tick).fold(f64::INFINITY, f64::min);
    let delta = (to - grab_tick).max(-first).round();
    orig.iter().map(|p| (p.id.clone(), (p.tick + delta).max(0.0), from_frac(target, to_frac(target, p.v) + d_frac))).collect()
}

pub fn move_points(node: &str, target: &str, orig: &[AutoPt], grab_tick: f64, d_ticks: f64, d_frac: f64, step: Option<f64>) -> LaneEdit {
    let mut e = LaneEdit::new(if orig.len() > 1 { "Move Automation Points" } else { "Move Automation Point" }, node, target);
    let now = drag_points(orig, target, grab_tick, d_ticks, d_frac, step);
    for (p, (_, tick, v)) in orig.iter().zip(now) {
        if tick != p.tick || (v - p.v).abs() > 1e-9 { e.put.push(put_of(p, tick, v)); }
    }
    e
}

/// A stretch of the line moved up or down: the two points around it (a missing one is just the other).
pub fn move_segment(node: &str, target: &str, ends: &[AutoPt], d_frac: f64) -> LaneEdit {
    let mut e = LaneEdit::new("Move Automation Line", node, target);
    for p in ends {
        let v = from_frac(target, to_frac(target, p.v) + d_frac);
        if (v - p.v).abs() > 1e-9 { e.put.push(put_of(p, p.tick, v)); }
    }
    e
}

/// A new point. When one already sits on that tick the new one goes after it (`sub`), so the line jumps there.
pub fn add_point(node: &str, target: &str, pts: &[AutoPt], tick: f64, v: f64) -> LaneEdit {
    let mut e = LaneEdit::new("Add Automation Point", node, target);
    let sub = pts.iter().filter(|p| p.tick == tick).map(|p| p.sub + 1).max().unwrap_or(0).min(3);
    e.put.push(AutoPut { id: None, tick, v: clamp(target, v), sub: Some(sub as f64) });
    e
}

pub fn remove_points(node: &str, target: &str, ids: &[String]) -> LaneEdit {
    let mut e = LaneEdit::new(if ids.len() > 1 { "Delete Automation Points" } else { "Delete Automation Point" }, node, target);
    e.remove = ids.to_vec();
    e
}

/// Typed Time and Value of one point (Bitwig's Inspector): either may be left as it is.
pub fn set_point(node: &str, target: &str, p: &AutoPt, tick: Option<f64>, v: Option<f64>) -> LaneEdit {
    let mut e = LaneEdit::new("Edit Automation Point", node, target);
    let (t, v) = (tick.map_or(p.tick, |t| t.round().max(0.0)), v.map_or(p.v, |v| clamp(target, v)));
    if t != p.tick || v != p.v { e.put.push(put_of(p, t, v)); }
    e
}

/// The picked points moved together by `dt` ticks (typed Time: the first one lands on the typed tick, the others keep
/// their spacing; nothing goes before tick 0).
pub fn shift_points(node: &str, target: &str, picked: &[AutoPt], dt: f64) -> LaneEdit {
    let first = picked.iter().map(|p| p.tick).fold(f64::INFINITY, f64::min);
    let dt = dt.round().max(-first);
    let mut e = LaneEdit::new(if picked.len() > 1 { "Move Automation Points" } else { "Move Automation Point" }, node, target);
    if dt != 0.0 { for p in picked { e.put.push(put_of(p, p.tick + dt, p.v)); } }
    e
}
/// Typed Value: every picked point takes it.
pub fn set_values(node: &str, target: &str, picked: &[AutoPt], v: f64) -> LaneEdit {
    let mut e = LaneEdit::new(if picked.len() > 1 { "Set Automation Points" } else { "Set Automation Point" }, node, target);
    let v = clamp(target, v);
    for p in picked { if (p.v - v).abs() > 1e-9 { e.put.push(put_of(p, p.tick, v)); } }
    e
}

/// The points around `tick` for a stretch drag: the last at or before it and the first after.
pub fn ends_at(pts: &[AutoPt], tick: f64) -> Vec<AutoPt> {
    let i = pts.partition_point(|p| p.tick <= tick);
    let mut v = vec![];
    if i > 0 { v.push(pts[i - 1].clone()); }
    if let Some(n) = pts.get(i) { v.push(n.clone()); }
    v
}

/// The lane as it will read once `e` is written: points taken out, moved ones in their new place and new ones (id "~")
/// where they go, in order. Painted while a drag is held.
pub fn preview(pts: &[AutoPt], e: &LaneEdit) -> Vec<AutoPt> {
    let mut out: Vec<AutoPt> = pts.iter().filter(|p| !e.remove.contains(&p.id)).cloned().collect();
    for put in &e.put {
        let sub = put.sub.unwrap_or(0.0) as i64;
        match put.id.as_deref().and_then(|id| out.iter_mut().find(|p| p.id == id)) {
            Some(p) => { p.tick = put.tick; p.v = put.v; p.sub = sub; }
            None => out.push(AutoPt { id: put.id.clone().unwrap_or_else(|| "~".into()), tick: put.tick, v: put.v, sub }),
        }
    }
    out.sort_by(|a, b| a.tick.partial_cmp(&b.tick).unwrap().then(a.sub.cmp(&b.sub)).then_with(|| a.id.cmp(&b.id)));
    out
}

// ---------- Hold (Bitwig's Toggle Hold, automation.ts toggleHold) ----------

fn next_of(pts: &[AutoPt], id: &str) -> Option<(usize, usize)> {
    let i = pts.iter().position(|x| x.id == id)?;
    (pts.get(i + 1)?.tick > pts[i].tick).then_some((i, i + 1))
}
/// Whether the point holds: the next point has its value and the line jumps right there.
pub fn is_held(pts: &[AutoPt], id: &str) -> bool {
    let Some((i, j)) = next_of(pts, id) else { return false };
    (pts[j].v - pts[i].v).abs() < 1e-6 && pts.get(j + 1).is_some_and(|x| x.tick == pts[j].tick)
}
pub fn can_hold(pts: &[AutoPt], id: &str) -> bool { next_of(pts, id).is_some() }

/// Hold on for the points that don't hold, off for those that do (all off when all hold). A hold is a second point on
/// the next point's tick with this point's value, one `sub` before the next, so nothing new reaches the engine.
pub fn toggle_hold(node: &str, target: &str, pts: &[AutoPt], ids: &[String]) -> LaneEdit {
    let mut e = LaneEdit::new("Toggle Hold", node, target);
    let off = ids.iter().all(|id| is_held(pts, id));
    for id in ids {
        let Some((i, j)) = next_of(pts, id) else { continue };
        let (p, q) = (&pts[i], &pts[j]);
        if off {
            if !is_held(pts, id) { continue; }
            e.remove.push(q.id.clone());
            for x in pts { if x.tick == q.tick && x.sub > q.sub { e.put.push(AutoPut { id: Some(x.id.clone()), tick: x.tick, v: x.v, sub: Some((x.sub - 1) as f64) }); } }
            continue;
        }
        if is_held(pts, id) || q.sub >= 3 { continue; }
        for x in pts { if x.tick == q.tick && x.sub >= q.sub { e.put.push(AutoPut { id: Some(x.id.clone()), tick: x.tick, v: x.v, sub: Some((x.sub + 1).min(3) as f64) }); } }
        e.put.push(AutoPut { id: None, tick: q.tick, v: p.v, sub: Some(q.sub as f64) });
    }
    e
}

// ---------- Time ranges and freehand lines (autoEdit.ts deleteSelected, writeToSelection, draw) ----------

/// Delete with a time selection on the lane: every point inside it (edges included) goes, the line joins its neighbors.
pub fn delete_range(node: &str, target: &str, pts: &[AutoPt], s: f64, e: f64) -> LaneEdit {
    let ids: Vec<String> = pts.iter().filter(|p| p.tick >= s && p.tick <= e).map(|p| p.id.clone()).collect();
    remove_points(node, target, &ids)
}
/// The points a time selection holds (what the drag that makes it reports).
pub fn ids_in(pts: &[AutoPt], s: f64, e: f64) -> Vec<String> { pts.iter().filter(|p| p.tick >= s && p.tick <= e).map(|p| p.id.clone()).collect() }

/// Write to Selection (Pro Tools): `v` flat across [s, e], the line outside it kept (`base`: a lane with no points).
pub fn write_range(old: &[AutoPt], node: &str, target: &str, s: f64, e: f64, v: f64, base: f64) -> LaneEdit {
    let mut x = super::record::replace_range(old, node, target, s, e, &[(s, v), (e, v)], base);
    x.name = "Write Automation to Selection";
    x
}

/// The indexes of the fewest points that keep a line within `tol` px of itself (Ramer-Douglas-Peucker); `pts` are (x, y) px.
pub fn simplify(pts: &[(f64, f64)], tol: f64) -> Vec<usize> {
    if pts.len() < 3 { return (0..pts.len()).collect(); }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let ((ax, ay), (bx, by)) = (pts[a], pts[b]);
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx.hypot(dy).max(1e-9);
        let (mut far, mut fd) = (None, tol);
        for (i, &(x, y)) in pts.iter().enumerate().take(b).skip(a + 1) {
            let d = (dy * (x - ax) - dx * (y - ay)).abs() / len;
            if d > fd { far = Some(i); fd = d; }
        }
        if let Some(i) = far { keep[i] = true; stack.push((a, i)); stack.push((i, b)); }
    }
    keep.iter().enumerate().filter(|(_, k)| **k).map(|(i, _)| i).collect()
}

/// A freehand stroke: one (tick, fraction of the lane's height) per pixel column, in order. The stroke replaces the
/// line between its first and last column with the fewest points that look the same (`box_h` px tall, `tol` px).
pub fn draw(old: &[AutoPt], node: &str, target: &str, cols: &[(f64, f64)], box_h: f64, tol: f64, base: f64) -> LaneEdit {
    let xy: Vec<(f64, f64)> = cols.iter().enumerate().map(|(i, c)| (i as f64, c.1 * box_h)).collect();
    let kept: Vec<(f64, f64)> = simplify(&xy, tol).into_iter().map(|i| (cols[i].0.round().max(0.0), from_frac(target, cols[i].1))).collect();
    let (Some(first), Some(last)) = (kept.first(), kept.last()) else { return LaneEdit::new("Draw Automation", node, target) };
    let mut x = super::record::replace_range(old, node, target, first.0, last.0, &kept, base);
    x.name = "Draw Automation";
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(id: &str, tick: f64, v: f64, sub: i64) -> AutoPt { AutoPt { id: id.into(), tick, v, sub } }
    fn at(e: &LaneEdit, id: &str) -> (f64, f64) { let x = e.put.iter().find(|x| x.id.as_deref() == Some(id)).unwrap(); (x.tick, x.v) }

    #[test]
    fn a_dragged_point_snaps_clamps_and_keeps_its_neighbors_apart() {
        let orig = vec![p("a", 960.0, -0.5, 0), p("b", 1920.0, 0.0, 0)];
        let e = move_points("t", "pan", &orig, 960.0, 1000.0, 0.25, Some(960.0));
        assert_eq!(at(&e, "a"), (1920.0, -0.0), "960 + 1000 snaps to 1920, a quarter of the travel up: -0.5 → 0");
        assert_eq!(at(&e, "b"), (2880.0, 0.5), "b keeps its distance to a");
        assert_eq!(e.name, "Move Automation Points");
        // not before the start: the group stops at tick 0
        let e = move_points("t", "pan", &orig, 960.0, -50_000.0, 0.0, None);
        assert_eq!(at(&e, "a").0, 0.0);
        assert_eq!(at(&e, "b").0, 960.0);
        // values stay in the lane, each on its own
        let e = move_points("t", "pan", &orig, 960.0, 0.0, 10.0, None);
        assert_eq!((at(&e, "a").1, at(&e, "b").1), (1.0, 1.0));
        // nothing moved: nothing written
        assert!(move_points("t", "pan", &orig, 960.0, 10.0, 0.0, Some(960.0)).is_empty());
        // ids and subs stay: a moved point is the same point
        assert_eq!(e.put[0].sub, Some(0.0));
    }
    #[test]
    fn volume_moves_on_the_fader_law() {
        let orig = vec![p("a", 0.0, 0.0, 0)];
        let e = move_points("t", "vol", &orig, 0.0, 0.0, -0.8, None);
        assert_eq!(at(&e, "a").1, -60.0);
    }
    #[test]
    fn a_stretch_moves_its_two_ends() {
        let pts = vec![p("a", 0.0, 0.0, 0), p("b", 960.0, 0.0, 0), p("c", 1920.0, 0.0, 0)];
        let ends = ends_at(&pts, 1000.0);
        assert_eq!(ends.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["b", "c"]);
        let e = move_segment("t", "pan", &ends, 0.1);
        assert!((at(&e, "b").1 - 0.2).abs() < 1e-9 && (at(&e, "c").1 - 0.2).abs() < 1e-9);
        assert_eq!(e.name, "Move Automation Line");
        // before the first point only the first moves
        assert_eq!(ends_at(&pts, -5.0).len(), 1);
        assert_eq!(ends_at(&pts, 5000.0).len(), 1);
    }
    #[test]
    fn adding_and_removing() {
        let pts = vec![p("a", 960.0, 0.0, 0)];
        let e = add_point("t", "vol", &pts, 1920.0, 40.0);
        assert_eq!((e.put[0].tick, e.put[0].v, e.put[0].sub, e.put[0].id.clone()), (1920.0, 6.0, Some(0.0), None), "clamped to +6 dB");
        let e = add_point("t", "vol", &pts, 960.0, -3.0);
        assert_eq!(e.put[0].sub, Some(1.0), "on a point's tick it goes after it: a jump");
        let e = remove_points("t", "vol", &["a".into(), "b".into()]);
        assert_eq!((e.name, e.remove.len()), ("Delete Automation Points", 2));
        assert_eq!(remove_points("t", "vol", &["a".into()]).name, "Delete Automation Point");
    }
    #[test]
    fn typed_time_and_value() {
        let a = p("a", 960.0, 0.0, 0);
        let e = set_point("t", "vol", &a, Some(1920.4), Some(-200.0));
        assert_eq!(at(&e, "a"), (1920.0, -60.0));
        assert!(set_point("t", "vol", &a, None, None).is_empty());
    }
    #[test]
    fn preview_shows_the_lane_after_the_edit() {
        let pts = vec![p("a", 0.0, 0.0, 0), p("b", 960.0, 0.0, 0), p("c", 1920.0, 0.0, 0)];
        let e = move_points("t", "pan", &pts[..1], 0.0, 2500.0, 0.25, None);
        let v = preview(&pts, &e);
        assert_eq!(v.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
        assert_eq!(v[2].v, 0.5);
        let mut e = add_point("t", "pan", &pts, 500.0, 0.25);
        e.remove.push("c".into());
        let v = preview(&pts, &e);
        assert_eq!(v.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["a", "~", "b"]);
    }
    #[test]
    fn hold_makes_a_jump_and_toggles_off() {
        let pts = vec![p("a", 0.0, -6.0, 0), p("b", 960.0, 0.0, 0)];
        assert!(can_hold(&pts, "a") && !can_hold(&pts, "b") && !is_held(&pts, "a"));
        let e = toggle_hold("t", "vol", &pts, &["a".into()]);
        // b moves one step later; a point with a's value goes in before it, on b's tick
        assert_eq!(e.put.len(), 2);
        let b = e.put.iter().find(|x| x.id.as_deref() == Some("b")).unwrap();
        assert_eq!(b.sub, Some(1.0));
        let new = e.put.iter().find(|x| x.id.is_none()).unwrap();
        assert_eq!((new.tick, new.v, new.sub), (960.0, -6.0, Some(0.0)));
        // applied, it reads as held; toggling again takes the extra point out and steps b back
        let held = vec![p("a", 0.0, -6.0, 0), p("n", 960.0, -6.0, 0), p("b", 960.0, 0.0, 1)];
        assert!(is_held(&held, "a"));
        let off = toggle_hold("t", "vol", &held, &["a".into()]);
        assert_eq!(off.remove, vec!["n".to_string()]);
        assert_eq!(off.put.len(), 1);
        assert_eq!((off.put[0].id.as_deref(), off.put[0].sub), (Some("b"), Some(0.0)));
    }

    #[test]
    fn typed_time_moves_all_and_typed_value_sets_all() {
        let pts = vec![p("a", 960.0, 0.0, 0), p("b", 1920.0, -6.0, 0)];
        let e = shift_points("t", "vol", &pts, 480.4);
        assert_eq!((at(&e, "a"), at(&e, "b")), ((1440.0, 0.0), (2400.0, -6.0)));
        assert_eq!(shift_points("t", "vol", &pts, -5000.0).put.iter().map(|x| x.tick).collect::<Vec<_>>(), vec![0.0, 960.0]);
        assert!(shift_points("t", "vol", &pts, 0.0).is_empty());
        let e = set_values("t", "vol", &pts, -3.0);
        assert_eq!((at(&e, "a").1, at(&e, "b").1), (-3.0, -3.0));
        assert_eq!(set_values("t", "vol", &pts[..1], 0.0).is_empty(), true);
    }
    #[test]
    fn a_range_delete_and_write() {
        let pts = vec![p("a", 0.0, 0.0, 0), p("b", 960.0, -6.0, 0), p("c", 1920.0, -12.0, 0), p("d", 2880.0, 0.0, 0)];
        let e = delete_range("t", "vol", &pts, 900.0, 1920.0);
        assert_eq!(e.remove, vec!["b".to_string(), "c".to_string()]);
        assert_eq!(ids_in(&pts, 0.0, 10.0), vec!["a".to_string()]);
        let w = write_range(&pts, "t", "vol", 1000.0, 2000.0, -3.0, 0.0);
        assert_eq!(w.name, "Write Automation to Selection");
        assert_eq!(w.remove, vec!["c".to_string()]);
        let vals: Vec<(f64, f64)> = w.put.iter().map(|x| (x.tick, x.v)).collect();
        assert_eq!(vals.len(), 4);
        assert_eq!((vals[1], vals[2]), ((1000.0, -3.0), (2000.0, -3.0)));
        // an empty lane holds `base` around the range
        let w = write_range(&[], "t", "pan", 100.0, 200.0, 0.5, 0.0);
        assert_eq!((w.put[0].v, w.put[3].v), (0.0, 0.0));
    }
    #[test]
    fn a_stroke_keeps_only_the_points_it_needs() {
        // a straight ramp over 100 columns is its two ends; a corner stays
        let ramp: Vec<(f64, f64)> = (0..100).map(|i| (i as f64 * 10.0, i as f64 / 100.0)).collect();
        assert_eq!(simplify(&ramp.iter().enumerate().map(|(i, c)| (i as f64, c.1 * 200.0)).collect::<Vec<_>>(), 0.75), vec![0, 99]);
        let tent: Vec<(f64, f64)> = (0..21).map(|i| (i as f64, if i <= 10 { i as f64 } else { 20.0 - i as f64 })).collect();
        assert_eq!(simplify(&tent, 0.5), vec![0, 10, 20]);
        let e = draw(&[], "t", "pan", &ramp, 200.0, 0.75, 0.0);
        assert_eq!(e.name, "Draw Automation");
        // two edge points (the old line, here the static value) around the two stroke ends
        assert_eq!(e.put.len(), 4);
        assert_eq!((e.put[1].tick, e.put[2].tick), (0.0, 990.0));
        assert!(draw(&[], "t", "pan", &[], 200.0, 0.75, 0.0).is_empty());
    }
}
