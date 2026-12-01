//! Selection history (web main.tsx `keepPrev`, `restoreSelection`, `selectClipBy`; Pro Tools' Restore Last Selection,
//! Cmd+Option+Z, with Shift forward again): the clip and time selections this person had before, 32 steps back, and
//! Select Previous / Next Clip on the track.
use crate::ranges::TimeRange;
use project::Project;

/// What was selected: clips, and selected time.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pick { pub clips: Vec<String>, pub range: Option<TimeRange> }
impl Pick { pub fn is_empty(&self) -> bool { self.clips.is_empty() && self.range.is_none() } }

const MAX: usize = 32;

#[derive(Clone, Debug, Default)]
pub struct History { back: Vec<Pick>, fwd: Vec<Pick>, now: Pick }

impl History {
    /// The selection now. A change the person made keeps the one it replaced (unless that was nothing) and drops what
    /// "forward" held.
    pub fn observe(&mut self, now: Pick) {
        if now == self.now { return; }
        let was = std::mem::replace(&mut self.now, now);
        if !was.is_empty() {
            self.back.push(was);
            if self.back.len() > MAX { self.back.remove(0); }
        }
        self.fwd.clear();
    }
    /// Steps back (`earlier`) or forward: the selection to show, without clips `live` says are gone, skipping ones
    /// with nothing left. The selection it leaves goes on the other stack. None when there is nowhere to go.
    pub fn step(&mut self, earlier: bool, live: impl Fn(&str) -> bool) -> Option<Pick> {
        loop {
            let p = if earlier { self.back.pop() } else { self.fwd.pop() }?;
            let q = Pick { clips: p.clips.iter().filter(|c| live(c)).cloned().collect(), range: p.range.clone() };
            if q.is_empty() { continue; }
            let left = std::mem::replace(&mut self.now, q.clone());
            if !left.is_empty() { if earlier { self.fwd.push(left) } else { self.back.push(left) } }
            return Some(q);
        }
    }
    /// How many steps lie that way.
    pub fn left(&self, earlier: bool) -> usize { if earlier { self.back.len() } else { self.fwd.len() } }
}

/// Select Previous / Next Clip: on the first selected clip's track (else `track`) the clip before or after it; with
/// none selected the next one that ends after the playhead or the last one that starts before it. Returns
/// (track index, clip id, its start in beats).
pub fn clip_by(tl: &Project, selected: &[String], track: Option<&str>, playhead: f64, dir: i32) -> Option<(usize, String, f64)> {
    let cur = selected.first().and_then(|id| tl.tracks.iter().enumerate().find_map(|(ti, t)| t.clips.iter().position(|c| &c.id == id).map(|ci| (ti, ci))));
    let ti = cur.map(|c| c.0).or_else(|| track.and_then(|id| tl.tracks.iter().position(|t| t.id == id)))?;
    let list = &tl.tracks[ti].clips; // sorted by start
    let to = match cur {
        Some((_, i)) => list.get((i as isize + dir as isize).max(-1) as usize).filter(|_| i as isize + dir as isize >= 0),
        None if dir > 0 => list.iter().find(|c| c.start_beats + c.len_beats > playhead),
        None => list.iter().rev().find(|c| c.start_beats < playhead),
    }?;
    Some((ti, to.id.clone(), to.start_beats))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(ids: &[&str]) -> Pick { Pick { clips: ids.iter().map(|s| s.to_string()).collect(), range: None } }

    #[test]
    fn steps_back_and_forward_again() {
        let mut h = History::default();
        for p in [pick(&["a"]), pick(&["b"]), pick(&["c"])] { h.observe(p); }
        assert_eq!(h.left(true), 2);
        assert_eq!(h.step(true, |_| true), Some(pick(&["b"])));
        assert_eq!(h.step(true, |_| true), Some(pick(&["a"])));
        assert_eq!(h.step(true, |_| true), None, "nowhere further back");
        assert_eq!(h.step(false, |_| true), Some(pick(&["b"])));
        assert_eq!(h.step(false, |_| true), Some(pick(&["c"])));
        assert_eq!(h.step(false, |_| true), None);
        // The same selection twice is one step; a new one after stepping drops "forward".
        h.observe(pick(&["c"]));
        assert_eq!(h.left(true), 2);
        h.step(true, |_| true);
        h.observe(pick(&["z"]));
        assert_eq!(h.left(false), 0);
    }

    #[test]
    fn clips_that_are_gone_are_skipped() {
        let mut h = History::default();
        for p in [pick(&["a"]), pick(&["b"]), pick(&["c"])] { h.observe(p); }
        assert_eq!(h.step(true, |id| id != "b"), Some(pick(&["a"])), "b is gone: on to a");
        let mut h = History::default();
        for p in [pick(&["a"]), pick(&["b"])] { h.observe(p); }
        assert_eq!(h.step(true, |_| false), None);
    }

    #[test]
    fn history_keeps_thirty_two_steps() {
        let mut h = History::default();
        for i in 0..50 { h.observe(pick(&[&format!("c{i}")])); }
        assert_eq!(h.left(true), 32);
    }

    #[test]
    fn clip_by_walks_the_track() {
        let mut t = project::synthetic(1, 4);
        t.tracks[0].clips.sort_by(|a, b| a.start_beats.total_cmp(&b.start_beats));
        let ids: Vec<String> = t.tracks[0].clips.iter().map(|c| c.id.clone()).collect();
        assert_eq!(clip_by(&t, &[ids[1].clone()], None, 0.0, 1).unwrap().1, ids[2]);
        assert_eq!(clip_by(&t, &[ids[1].clone()], None, 0.0, -1).unwrap().1, ids[0]);
        assert!(clip_by(&t, &[ids[0].clone()], None, 0.0, -1).is_none(), "nothing before the first");
        assert!(clip_by(&t, &[ids[3].clone()], None, 0.0, 1).is_none(), "nothing after the last");
        let tid = t.tracks[0].id.clone();
        assert_eq!(clip_by(&t, &[], Some(&tid), -1.0, 1).unwrap().1, ids[0]);
        assert_eq!(clip_by(&t, &[], Some(&tid), 1e9, -1).unwrap().1, ids[3]);
        assert!(clip_by(&t, &[], None, 0.0, 1).is_none());
    }
}
