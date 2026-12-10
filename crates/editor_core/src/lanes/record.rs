//! Touch and Latch recording (web/src/arrange/automation.ts (deleted with the web editor) `AutoRecorder`, `thin`, `replaceRange`; AUT-53). Pure: it
//! takes (tick, value) samples while a control is held during playback and gives back what to write.
//!
//! - Touch writes while the control is held and ends on release; Latch keeps writing the last value until Stop.
//! - Either way the line returns to the old one over `return_ticks` (100 ms) after the pass ends.
//! - Samples are thinned (`thin`): a point stays when the value moved enough and `min_ticks` (10 ms) passed.
//! - A loop wrap (the playhead goes back) ends the pass at its last tick and, for Latch or a held control, starts the next.
//! - Each finished pass is one `LaneEdit` named "Record Automation": one Undo step per pass and lane.
//!
//! A plug-in parameter lane (`fx:<slot>:<param>`) records the same way; while `held` is true for it the plug-in host
//! should let go of the parameter (the lane lets go while held).
use super::plan::LaneEdit;
use super::values::{clamp, value_at};
use project::edit::auto::AutoPut;
use project::types::AutoPt;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AutoMode { #[default] Read, Touch, Latch }
impl AutoMode {
    pub fn label(self) -> &'static str { match self { AutoMode::Read => "Read", AutoMode::Touch => "Touch", AutoMode::Latch => "Latch" } }
    pub fn records(self) -> bool { self != AutoMode::Read }
}

/// The lane a fader or pan drag key ("id" or "pan:id") records into: (node, target). Main's strip key `main_key`
/// ("master") is Main's own node `main_id` (the lanes are stored under it, as the web's `masterId()`); sends are none.
pub fn lane_of<'a>(key: &'a str, main_key: &str, main_id: Option<&'a str>) -> Option<(&'a str, &'static str)> {
    if key.starts_with("send:") { return None; }
    let (id, target) = match key.strip_prefix("pan:") { Some(id) => (id, "pan"), None => (key, "vol") };
    if id == main_key { return main_id.map(|m| (m, target)); }
    Some((id, target))
}

/// Thins recorded moves: keeps a point when the value moved enough and `min_ticks` passed, and always the last.
pub fn thin(target: &str, pts: &[(f64, f64)], min_ticks: f64) -> Vec<(f64, f64)> {
    let tol = if target == "vol" { 0.1 } else { 0.005 };
    let mut out: Vec<(f64, f64)> = vec![];
    for (i, &p) in pts.iter().enumerate() {
        let last = out.last().copied();
        if last.is_none_or(|l| (p.1 - l.1).abs() >= tol && p.0 - l.0 >= min_ticks) {
            // The last sample of a held value stays, so playback holds up to the move instead of ramping from the first one.
            if let (Some(l), Some(&prev)) = (last, i.checked_sub(1).and_then(|j| pts.get(j))) {
                if prev != l && prev.0 > l.0 && (prev.1 - l.1).abs() < tol && (p.1 - prev.1).abs() >= tol { out.push(prev); }
            }
            out.push(p);
        } else if out.len() > 1 && p.0 - out[out.len() - 2].0 < min_ticks {
            let n = out.len();
            out[n - 1] = p;
        }
    }
    if let Some(&end) = pts.last() { if out.last() != Some(&end) { out.push(end); } }
    out
}

/// The edit that replaces the lane's points in [s, e] with `pts`; two edge points hold the line outside the range where
/// it was (`base` is the value of a lane with no points yet).
pub fn replace_range(old: &[AutoPt], node: &str, target: &str, s: f64, e: f64, pts: &[(f64, f64)], base: f64) -> LaneEdit {
    let outer = |t: f64| if old.is_empty() { base } else { value_at(old, target, t) };
    let mut put: Vec<AutoPut> = vec![];
    let mut add = |tick: f64, v: f64| {
        let sub = match put.last() { Some(p) if p.tick == tick => (p.sub.unwrap_or(0.0) + 1.0).min(3.0), _ => 0.0 };
        put.push(AutoPut { id: None, tick, v: clamp(target, v), sub: Some(sub) });
    };
    add(s, outer(s - 0.001));
    for &(t, v) in pts { add(t, v); }
    add(e, outer(e + 0.001));
    let remove = old.iter().filter(|p| p.tick >= s && p.tick <= e).map(|p| p.id.clone()).collect();
    LaneEdit { name: "Record Automation", node: node.into(), target: target.into(), remove, put }
}

#[derive(Clone, Debug)]
struct Pass { mode: AutoMode, base: f64, t0: f64, pts: Vec<(f64, f64)>, held: bool }
impl Pass {
    fn last_tick(&self) -> f64 { self.pts.last().map_or(self.t0, |p| p.0) }
    /// The value goes on to `tick` (a held control that isn't moving still writes, as in Pro Tools).
    fn hold(&mut self, tick: f64) {
        if let Some(&(t, v)) = self.pts.last() { if tick > t { self.pts.push((tick, v)); } }
    }
}

/// One finished pass, ready to become a `LaneEdit` against the lane's points as they are then.
#[derive(Clone, Debug, PartialEq)]
pub struct Done { pub node: String, pub target: String, pub start: f64, pub end: f64, pub pts: Vec<(f64, f64)>, pub base: f64 }
impl Done {
    pub fn edit(&self, old: &[AutoPt]) -> LaneEdit { replace_range(old, &self.node, &self.target, self.start, self.end, &self.pts, self.base) }
}

#[derive(Default)]
pub struct Recorder {
    passes: HashMap<(String, String), Pass>,
    done: Vec<Done>,
    /// Lanes whose pass ended since the last `take_ended_fx` (a plug-in knob's hold ends with its pass).
    ended: Vec<(String, String)>,
    /// Ticks the line takes to return to the old one after a pass (100 ms) and the least between kept points (10 ms).
    pub return_ticks: f64,
    pub min_ticks: f64,
}

impl Recorder {
    pub fn new(return_ticks: f64, min_ticks: f64) -> Recorder { Recorder { return_ticks, min_ticks, ..Default::default() } }
    fn key(node: &str, target: &str) -> (String, String) { (node.to_string(), target.to_string()) }
    /// Whether a pass is open on the lane (the control is held, or Latch is still writing).
    pub fn recording(&self, node: &str, target: &str) -> bool { self.passes.contains_key(&Self::key(node, target)) }
    /// Whether the control itself is held right now (a plug-in parameter lane lets go only while held; Latch keeps it).
    pub fn held(&self, node: &str, target: &str) -> bool { self.passes.get(&Self::key(node, target)).is_some_and(|p| p.held) }
    pub fn any(&self) -> bool { !self.passes.is_empty() }
    /// Lanes with an open Latch pass: what Stop lets go of.
    pub fn latched(&self) -> Vec<(String, String)> {
        self.passes.iter().filter(|(_, p)| p.mode == AutoMode::Latch).map(|(k, _)| k.clone()).collect()
    }

    /// A value set while playing, in Touch or Latch.
    pub fn r#move(&mut self, node: &str, target: &str, mode: AutoMode, tick: f64, v: f64, base: f64) {
        let key = Self::key(node, target);
        if let Some(p) = self.passes.get(&key) {
            if tick < p.last_tick() { let end = p.last_tick(); self.finish(&key, end, false); } // loop wrap
        }
        let p = self.passes.entry(key).or_insert_with(|| Pass { mode, base, t0: tick, pts: vec![], held: true });
        p.held = true;
        p.pts.push((tick, v));
    }
    /// The control was let go: Touch writes now, Latch goes on with the last value.
    pub fn release(&mut self, node: &str, target: &str, tick: f64) {
        let key = Self::key(node, target);
        let Some(p) = self.passes.get_mut(&key) else { return };
        p.held = false;
        if p.mode == AutoMode::Touch { self.finish(&key, tick, true); } else { p.hold(tick); }
    }
    /// Each frame while playing: held controls and latched passes write on; a pass that wrapped round the loop restarts.
    pub fn tick(&mut self, tick: f64) {
        let keys: Vec<_> = self.passes.keys().cloned().collect();
        for key in keys {
            let Some(p) = self.passes.get(&key) else { continue };
            let last = p.last_tick();
            if tick < last {
                let (v, again) = (p.pts.last().map_or(p.base, |x| x.1), p.mode == AutoMode::Latch || p.held);
                let mut next = p.clone();
                self.finish(&key, last, false);
                if again { next.t0 = tick; next.pts = vec![(tick, v)]; self.passes.insert(key, next); }
            } else if p.held || p.mode == AutoMode::Latch {
                if let Some(p) = self.passes.get_mut(&key) { p.hold(tick); }
            }
        }
    }
    /// The transport stopped: every pass ends where it got to.
    pub fn stop(&mut self) {
        let keys: Vec<_> = self.passes.keys().cloned().collect();
        for key in keys { let end = self.passes[&key].last_tick(); self.finish(&key, end, true); }
    }
    /// A node's mode went to Off or Read: its open passes end where they got to. Returns its latched lanes.
    pub fn end_node(&mut self, node: &str) -> Vec<(String, String)> {
        let keys: Vec<_> = self.passes.keys().filter(|k| k.0 == node).cloned().collect();
        let mut latched = vec![];
        for key in keys {
            if self.passes[&key].mode == AutoMode::Latch { latched.push(key.clone()); }
            let end = self.passes[&key].last_tick();
            self.finish(&key, end, true);
        }
        latched
    }
    /// One lane's open pass ends (its lane went to Off or Read): written like a release now. True when it was a Latch pass.
    pub fn end_lane(&mut self, node: &str, target: &str) -> bool {
        let key = (node.to_string(), target.to_string());
        let Some(p) = self.passes.get(&key) else { return false };
        let (latch, end) = (p.mode == AutoMode::Latch, p.last_tick());
        self.finish(&key, end, true);
        latch
    }
    /// The lanes with an open pass.
    pub fn open(&self) -> Vec<(String, String)> { self.passes.keys().cloned().collect() }
    /// Esc or a lost pointer: drops what isn't written yet.
    pub fn cancel(&mut self) {
        let keys: Vec<_> = self.passes.drain().map(|(k, _)| k).collect();
        self.ended.extend(keys);
    }
    /// Plug-in parameters (track, slot key, parameter id) whose pass ended since the last call and has not started again
    /// (a loop wrap restarts it): the lane lets go of them while a pass is open, so their holds end now.
    pub fn take_ended_fx(&mut self) -> Vec<(String, String, String)> {
        let ended = std::mem::take(&mut self.ended);
        let mut out: Vec<(String, String, String)> = vec![];
        for (node, target) in ended {
            if self.passes.contains_key(&(node.clone(), target.clone())) { continue; }
            let Some((slot, param)) = super::values::parse_fx(&target) else { continue };
            let k = (node, slot, param);
            if !out.contains(&k) { out.push(k); }
        }
        out
    }
    /// The passes finished since the last call.
    pub fn take_done(&mut self) -> Vec<Done> { std::mem::take(&mut self.done) }

    fn finish(&mut self, key: &(String, String), end: f64, ret: bool) {
        let Some(p) = self.passes.remove(key) else { return };
        self.ended.push(key.clone());
        let kept: Vec<_> = p.pts.iter().copied().filter(|q| q.0 <= end).collect();
        let mut pts = thin(&key.1, &kept, self.min_ticks);
        let Some(&(lt, lv)) = pts.last() else { return };
        if lt < end { pts.push((end, lv)); }
        let e = if ret { end + self.return_ticks } else { end };
        self.done.push(Done { node: key.0.clone(), target: key.1.clone(), start: p.t0, end: e, pts, base: p.base });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pt(id: &str, tick: f64, v: f64) -> AutoPt { AutoPt { id: id.into(), tick, v, sub: 0 } }
    fn rec() -> Recorder { Recorder::new(96.0, 10.0) }

    #[test]
    fn main_records_into_its_own_node() {
        assert_eq!(lane_of("master", "master", Some("m1")), Some(("m1", "vol")));
        assert_eq!(lane_of("pan:master", "master", Some("m1")), Some(("m1", "pan")));
        assert_eq!(lane_of("master", "master", None), None);
        assert_eq!(lane_of("t1", "master", Some("m1")), Some(("t1", "vol")));
        assert_eq!(lane_of("pan:t1", "master", Some("m1")), Some(("t1", "pan")));
        assert_eq!(lane_of("send:t1:r1", "master", Some("m1")), None);
        let mut r = rec();
        let (node, target) = lane_of("master", "master", Some("m1")).unwrap();
        r.r#move(node, target, AutoMode::Touch, 100.0, -6.0, 0.0);
        r.release(node, target, 200.0);
        assert_eq!(r.take_done()[0].node, "m1");
    }

    #[test]
    fn touch_writes_on_release_and_returns() {
        let mut r = rec();
        r.r#move("t", "vol", AutoMode::Touch, 100.0, -6.0, 0.0);
        r.r#move("t", "vol", AutoMode::Touch, 200.0, -12.0, 0.0);
        assert!(r.recording("t", "vol") && r.held("t", "vol"));
        r.release("t", "vol", 300.0);
        assert!(!r.recording("t", "vol"));
        let d = r.take_done();
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].start, d[0].end), (100.0, 396.0), "returns over 100 ms after the release");
        assert_eq!(d[0].pts.last(), Some(&(300.0, -12.0)), "the last value holds to the release");
        assert!(r.take_done().is_empty());
    }
    #[test]
    fn latch_keeps_writing_until_stop() {
        let mut r = rec();
        r.r#move("t", "pan", AutoMode::Latch, 100.0, 0.5, 0.0);
        r.release("t", "pan", 150.0);
        assert!(r.recording("t", "pan") && !r.held("t", "pan"));
        assert_eq!(r.latched(), vec![("t".to_string(), "pan".to_string())]);
        r.tick(400.0);
        assert!(r.take_done().is_empty());
        r.stop();
        let d = r.take_done();
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].pts.last(), Some(&(400.0, 0.5)));
        assert_eq!(d[0].end, 496.0);
    }
    #[test]
    fn held_control_writes_each_frame_touch() {
        let mut r = rec();
        r.r#move("t", "vol", AutoMode::Touch, 100.0, -3.0, 0.0);
        r.tick(250.0);
        r.release("t", "vol", 250.0);
        assert_eq!(r.take_done()[0].pts.last(), Some(&(250.0, -3.0)));
    }
    #[test]
    fn loop_wrap_ends_the_pass_and_latch_continues() {
        let mut r = rec();
        r.r#move("t", "vol", AutoMode::Latch, 800.0, -6.0, 0.0);
        r.tick(900.0);
        r.tick(10.0); // wrapped
        let d = r.take_done();
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].start, d[0].end), (800.0, 900.0), "no return at the wrap");
        assert!(r.recording("t", "vol"));
        r.tick(60.0);
        r.stop();
        let d = r.take_done();
        assert_eq!(d[0].start, 10.0);
        assert_eq!(d[0].pts.first(), Some(&(10.0, -6.0)));
    }
    #[test]
    fn a_move_after_a_wrap_starts_a_fresh_pass() {
        let mut r = rec();
        r.r#move("t", "vol", AutoMode::Touch, 800.0, -6.0, 0.0);
        r.r#move("t", "vol", AutoMode::Touch, 20.0, -9.0, 0.0);
        assert_eq!(r.take_done().len(), 1);
        assert!(r.recording("t", "vol"));
    }
    #[test]
    fn cancel_drops_passes() {
        let mut r = rec();
        r.r#move("t", "vol", AutoMode::Touch, 1.0, 0.0, 0.0);
        r.cancel();
        r.stop();
        assert!(r.take_done().is_empty() && !r.any());
    }
    #[test]
    fn thinning() {
        let pts: Vec<_> = (0..40).map(|i| (i as f64, -(i as f64))).collect();
        let t = thin("vol", &pts, 10.0);
        assert!(t.len() < 10 && t.first() == Some(&(0.0, 0.0)) && t.last() == Some(&(39.0, -39.0)), "{t:?}");
        // a steady value then a jump keeps the last steady sample so playback holds up to the move
        let held = vec![(0.0, 0.0), (5.0, 0.0), (30.0, 0.0), (31.0, -20.0)];
        let t = thin("vol", &held, 10.0);
        assert!(t.contains(&(30.0, 0.0)) && t.contains(&(31.0, -20.0)), "{t:?}");
        // a tiny wobble is dropped except the end
        let w = vec![(0.0, 0.5), (20.0, 0.502), (40.0, 0.501)];
        assert_eq!(thin("pan", &w, 10.0), vec![(0.0, 0.5), (40.0, 0.501)]);
    }
    #[test]
    fn replace_range_holds_the_line_outside() {
        let old = vec![pt("a", 0.0, -20.0), pt("b", 500.0, -10.0), pt("c", 1000.0, 0.0)];
        let e = replace_range(&old, "t", "vol", 400.0, 600.0, &[(450.0, -3.0), (550.0, -3.0)], 0.0);
        assert_eq!(e.remove, vec!["b".to_string()]);
        assert_eq!(e.put.len(), 4);
        assert_eq!(e.put[0].tick, 400.0);
        assert!((e.put[0].v - value_at(&old, "vol", 399.999)).abs() < 1e-9);
        assert!((e.put[3].v - value_at(&old, "vol", 600.001)).abs() < 1e-9);
        assert_eq!(e.name, "Record Automation");
        // a lane with no points holds its static value
        let e = replace_range(&[], "t", "vol", 0.0, 10.0, &[(5.0, -1.0)], -7.0);
        assert_eq!((e.put[0].v, e.put[2].v), (-7.0, -7.0));
    }
    #[test]
    fn done_makes_one_edit() {
        let mut r = rec();
        r.r#move("t", "vol", AutoMode::Touch, 100.0, -6.0, 0.0);
        r.release("t", "vol", 200.0);
        let d = &r.take_done()[0];
        let e = d.edit(&[]);
        assert_eq!((e.node.as_str(), e.target.as_str()), ("t", "vol"));
        assert!(!e.is_empty());
    }

    #[test]
    fn a_latch_fx_pass_is_ended_only_by_stop_not_by_release() {
        let t = "fx:s1:cutoff";
        let mut r = rec();
        r.r#move("t1", t, AutoMode::Latch, 0.0, 0.5, 0.0);
        r.release("t1", t, 10.0);
        assert!(r.recording("t1", t) && !r.held("t1", t));
        assert!(r.take_ended_fx().is_empty()); // still writing: the hold stays
        r.tick(20.0);
        assert!(r.take_ended_fx().is_empty());
        r.stop();
        assert_eq!(r.take_ended_fx(), vec![("t1".to_string(), "s1".to_string(), "cutoff".to_string())]);
        assert!(r.take_ended_fx().is_empty());
    }

    #[test]
    fn touch_fx_pass_ends_on_release_and_a_wrap_restart_keeps_the_hold() {
        let t = "fx:s1:cutoff";
        let mut r = rec();
        r.r#move("t1", t, AutoMode::Touch, 0.0, 0.5, 0.0);
        r.release("t1", t, 10.0);
        assert_eq!(r.take_ended_fx().len(), 1);
        // Latch wraps round the loop: the pass ends and restarts, so the lane stays out.
        r.r#move("t1", t, AutoMode::Latch, 100.0, 0.5, 0.0);
        r.release("t1", t, 110.0);
        r.tick(5.0);
        assert!(r.recording("t1", t));
        assert!(r.take_ended_fx().is_empty());
        // A mode change or lane Off ends it; so does cancel.
        assert!(r.end_lane("t1", t));
        assert_eq!(r.take_ended_fx().len(), 1);
        r.r#move("t1", t, AutoMode::Latch, 0.0, 0.5, 0.0);
        r.cancel();
        assert_eq!(r.take_ended_fx().len(), 1);
        // Volume lanes are not plug-in holds.
        r.r#move("t1", "vol", AutoMode::Touch, 0.0, 0.5, 0.0);
        r.stop();
        assert!(r.take_ended_fx().is_empty());
    }
}
