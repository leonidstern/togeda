//! Where a lane sits and what a pointer is over (web/src/arrange/autoEdit.ts pointAt, onLine, yOf). The lane of a track is
//! drawn over the track's own row; x and y here are relative to the arrangement's top-left corner (right of the headers,
//! under the ruler), as `edit::hit` takes them. Pure: no window.
use super::values::{to_frac, value_at};
use crate::edit::{grid_step, snap};
use crate::rows::{Rows, Slot};
use project::types::AutoPt;
use project::PPQ;
use std::sync::Arc;

/// Space above and below the lane's range inside a track row.
pub const BOX_PAD: f32 = 6.0;
/// A point is grabbed within this many px.
pub const GRAB: f32 = 8.0;
/// A press this close to the line is on it.
pub const ONLINE: f32 = 5.0;
/// The picker chip in a track header (from the header's left and the row's top): x, y, w, h.
pub const PICKER: (f32, f32, f32, f32) = (168.0, 34.0, 84.0, 18.0);

#[derive(Clone, Debug, PartialEq)]
pub struct Geo { pub x_beats: f64, pub y_px: f32, pub ppb: f64, pub rows: Arc<Rows> }

impl Geo {
    pub fn new(x_beats: f64, y_px: f32, ppb: f64, rows: Arc<Rows>) -> Geo { Geo { x_beats, y_px, ppb, rows } }
    pub fn x_of(&self, tick: f64) -> f32 { ((tick / PPQ - self.x_beats) * self.ppb) as f32 }
    pub fn tick_at(&self, x: f32) -> f64 { ((x as f64 / self.ppb + self.x_beats) * PPQ).max(0.0) }
    pub fn row_top(&self, ti: usize) -> f32 { self.rows.top(ti) - self.y_px }
    /// The track whose own row is under `y` (a take lane under it is not its row).
    pub fn row_at(&self, y: f32) -> Option<usize> {
        if y < 0.0 { return None; }
        match self.rows.at(y + self.y_px) { Some(Slot::Track(t)) => Some(t), Some(Slot::Lane(..)) => None, None => self.rows.track_at(y + self.y_px) }
    }
    /// The lane's range inside row `ti`: (top, bottom) in px.
    pub fn range(&self, ti: usize) -> (f32, f32) {
        let t = self.row_top(ti);
        (t + BOX_PAD, t + self.rows.track_h() - BOX_PAD)
    }
    pub fn y_of(&self, ti: usize, frac: f64) -> f32 {
        let (top, bottom) = self.range(ti);
        bottom - frac as f32 * (bottom - top)
    }
    pub fn frac_at(&self, ti: usize, y: f32) -> f64 {
        let (top, bottom) = self.range(ti);
        (((bottom - y) / (bottom - top)) as f64).clamp(0.0, 1.0)
    }
    /// A tick on the grid for this zoom (`free`: just a whole tick).
    pub fn snap_tick(&self, tick: f64, free: bool) -> f64 {
        if free { return tick.round().max(0.0); }
        (snap(tick / PPQ, grid_step(self.ppb)) * PPQ).round().max(0.0)
    }
    /// The grid step in ticks, for a drag's planner (None: free).
    pub fn step_ticks(&self, free: bool) -> Option<f64> { (!free).then(|| grid_step(self.ppb) * PPQ) }
}

/// What a press on a track's lane is over.
#[derive(Clone, Debug, PartialEq)]
pub enum LaneHit {
    Point(String),
    /// On the line, between points.
    Line { tick: f64 },
    /// Neither: free lane space at this tick and height.
    Empty { tick: f64, frac: f64 },
}

/// `static_v` is the lane's value when it has no points (the track's own fader, pan or the parameter's value).
pub fn hit(geo: &Geo, ti: usize, pts: &[AutoPt], target: &str, static_v: f64, x: f32, y: f32) -> LaneHit {
    let mut best: Option<(&AutoPt, f32)> = None;
    // Points are sorted by tick: only the ones within reach in x are measured.
    let lo = pts.partition_point(|p| geo.x_of(p.tick) < x - GRAB);
    for p in &pts[lo..] {
        let px = geo.x_of(p.tick);
        if px > x + GRAB { break; }
        let d = ((px - x).powi(2) + (geo.y_of(ti, to_frac(target, p.v)) - y).powi(2)).sqrt();
        if d <= GRAB && best.is_none_or(|(_, bd)| d <= bd) { best = Some((p, d)); }
    }
    if let Some((p, _)) = best { return LaneHit::Point(p.id.clone()); }
    let tick = geo.tick_at(x);
    let v = if pts.is_empty() { static_v } else { value_at(pts, target, tick) };
    if (geo.y_of(ti, to_frac(target, v)) - y).abs() <= ONLINE { return LaneHit::Line { tick }; }
    LaneHit::Empty { tick, frac: geo.frac_at(ti, y) }
}

/// The line as screen points from `x0` to `x1`: flat to the first point and from the last, a point of the line for each
/// point of the lane near the view (a jump gives a vertical stretch). Without points, the flat line of `static_v`.
pub fn polyline(geo: &Geo, ti: usize, pts: &[AutoPt], target: &str, static_v: f64, x0: f32, x1: f32) -> Vec<(f32, f32)> {
    if pts.is_empty() {
        let y = geo.y_of(ti, to_frac(target, static_v));
        return vec![(x0, y), (x1, y)];
    }
    let lo = pts.partition_point(|p| geo.x_of(p.tick) < x0).saturating_sub(1);
    let hi = (pts.partition_point(|p| geo.x_of(p.tick) <= x1) + 1).min(pts.len());
    let mut out = vec![];
    let at = |p: &AutoPt| (geo.x_of(p.tick), geo.y_of(ti, to_frac(target, p.v)));
    if lo == 0 { out.push((x0.min(at(&pts[0]).0), at(&pts[0]).1)); }
    out.extend(pts[lo..hi].iter().map(at));
    if hi == pts.len() { let l = at(&pts[hi - 1]); out.push((x1.max(l.0), l.1)); }
    out
}

/// The picker chip's rectangle for a header whose top-left is (x, y).
pub fn picker_rect(x: f32, y: f32) -> (f32, f32, f32, f32) { (x + PICKER.0, y + PICKER.1, PICKER.2, PICKER.3) }
pub fn in_rect(r: (f32, f32, f32, f32), x: f32, y: f32) -> bool { x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3 }

#[cfg(test)]
mod tests {
    use super::*;
    fn p(id: &str, tick: f64, v: f64) -> AutoPt { AutoPt { id: id.into(), tick, v, sub: 0 } }
    // ppb 10, no scroll, track height 64: a beat is 10 px, a tick 10/960 px; the lane's range is rows' 6..58.
    fn g() -> Geo { Geo::new(0.0, 0.0, 10.0, Arc::new(Rows::uniform(4, 64.0))) }

    #[test]
    fn mapping() {
        let g = g();
        assert_eq!(g.x_of(960.0 * 2.0), 20.0);
        assert_eq!(g.tick_at(20.0), 1920.0);
        assert_eq!(g.tick_at(-50.0), 0.0, "never before the start");
        assert_eq!(g.range(1), (70.0, 122.0));
        assert_eq!(g.y_of(0, 1.0), 6.0);
        assert_eq!(g.y_of(0, 0.0), 58.0);
        assert_eq!(g.frac_at(0, 32.0), 0.5);
        assert_eq!(g.frac_at(0, -100.0), 1.0);
        assert_eq!(g.row_at(70.0), Some(1));
        assert_eq!(g.row_at(-1.0), None);
        let s = Geo::new(2.0, 64.0, 10.0, Arc::new(Rows::uniform(4, 64.0)));
        assert_eq!(s.x_of(960.0 * 2.0), 0.0);
        assert_eq!(s.row_at(0.0), Some(1));
    }
    #[test]
    fn snaps_to_the_grid_of_the_zoom() {
        let g = g(); // 10 px a beat: the grid is 2 beats (12 px at least)
        assert_eq!(g.snap_tick(960.0 * 2.9, false), 960.0 * 2.0);
        assert_eq!(g.snap_tick(960.0 * 3.1, false), 960.0 * 4.0);
        assert_eq!(g.snap_tick(1000.4, true), 1000.0);
        assert_eq!(g.step_ticks(true), None);
        assert_eq!(g.step_ticks(false), Some(1920.0));
    }
    #[test]
    fn hits_points_then_the_line_then_free_space() {
        let g = g();
        // a ramp from the bottom at beat 0 to the top at beat 8 on pan: -1 .. 1
        let pts = vec![p("a", 0.0, -1.0), p("b", 8.0 * 960.0, 1.0), p("c", 16.0 * 960.0, 1.0)];
        assert_eq!(hit(&g, 0, &pts, "pan", 0.0, 1.0, 57.0), LaneHit::Point("a".into()));
        assert_eq!(hit(&g, 0, &pts, "pan", 0.0, 80.0, 8.0), LaneHit::Point("b".into()));
        // halfway along the ramp the line is at the lane's middle
        assert!(matches!(hit(&g, 0, &pts, "pan", 0.0, 40.0, 32.0), LaneHit::Line { tick } if (tick - 4.0 * 960.0).abs() < 1.0));
        match hit(&g, 0, &pts, "pan", 0.0, 40.0, 10.0) {
            LaneHit::Empty { tick, frac } => { assert!((tick - 3840.0).abs() < 1.0); assert!(frac > 0.9); }
            h => panic!("{h:?}"),
        }
        // no points: the static value's flat line is there to click
        assert!(matches!(hit(&g, 0, &[], "pan", 0.0, 40.0, 32.0), LaneHit::Line { .. }));
        assert!(matches!(hit(&g, 0, &[], "pan", 0.0, 40.0, 12.0), LaneHit::Empty { .. }));
        // the nearest of two close points wins
        let two = vec![p("a", 960.0, 0.0), p("b", 960.0 * 1.5, 0.0)];
        assert_eq!(hit(&g, 0, &two, "pan", 0.0, 14.0, 32.0), LaneHit::Point("b".into()));
    }
    #[test]
    fn the_line_runs_flat_past_the_ends_and_jumps_stay_vertical() {
        let g = g();
        let pts = vec![p("a", 960.0 * 2.0, 0.0), p("b", 960.0 * 4.0, 0.0), AutoPt { id: "c".into(), tick: 960.0 * 4.0, v: 1.0, sub: 1 }];
        let l = polyline(&g, 0, &pts, "pan", 0.0, 0.0, 100.0);
        assert_eq!(l.first().unwrap(), &(0.0, 32.0), "flat to the first point");
        assert_eq!(l.last().unwrap(), &(100.0, 6.0), "flat from the last");
        assert!(l.contains(&(40.0, 32.0)) && l.contains(&(40.0, 6.0)), "the jump is two points on one x: {l:?}");
        assert_eq!(polyline(&g, 0, &[], "vol", -60.0, 0.0, 50.0), vec![(0.0, 58.0), (50.0, 58.0)]);
    }
    #[test]
    fn the_picker_sits_in_the_header() {
        let r = picker_rect(0.0, 128.0);
        assert!(in_rect(r, 200.0, 170.0) && !in_rect(r, 100.0, 170.0));
    }
}
