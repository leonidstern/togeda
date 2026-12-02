//! Conform (web arrange/conform.ts applyConform): after a new cut of the picture, every clip, automation point,
//! section and time comment moves with the picture it was on. Taken-out picture takes its audio with it, new picture
//! gets silence, moved shots take theirs along. The caller wraps it in one undo step (`tx`).
use super::*;
use crate::tempo::PPQ;

/// A stretch of the new cut, frames [n0, n0 + len), showing old frames [o0, o0 + len).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run { pub n0: i64, pub o0: i64, pub len: i64, pub moved: bool }
/// What the comparison of two cuts found (frames count from each picture's first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comparison {
    pub runs: Vec<Run>,
    /// New frames no old frame looks like: new picture, as (n0, len).
    pub added: Vec<(i64, i64)>,
    /// Old frames the new cut doesn't show, as (o0, len).
    pub removed: Vec<(i64, i64)>,
    pub old_frames: i64,
    pub new_frames: i64,
}

impl Comparison {
    /// No changes: one run showing every old frame where it was.
    pub fn unchanged(&self) -> bool {
        self.runs.len() == 1 && self.runs[0].n0 == 0 && self.runs[0].o0 == 0 && self.added.is_empty() && self.removed.is_empty()
    }
}

fn tick_of(song: &Song, secs: f64) -> f64 {
    match &song.tempo { Some(m) => m.tick_at(secs * song.rate.max(1.0)), None => secs * song.bpm.max(1.0) / 60.0 * PPQ }
}

impl Editor {
    /// Puts time comments at these ticks (the comments on a shot that moved go with it).
    pub fn place_comments(&mut self, moves: &[(String, f64)]) {
        let all: std::collections::HashMap<String, f64> = self.time_comments().into_iter().map(|(id, s, _)| (id, s)).collect();
        for (id, tick) in moves {
            if let Some(s) = all.get(id) { let now = s + self.shift_of(id); self.shift_by(id, js_round(tick.max(0.0)) - now); }
        }
    }

    /// Conform to the new cut. `fps` is the picture's rate and `at` where its first frame plays (seconds); `c` was made
    /// at that rate. Every edit is its own commit, so call it inside `tx` to make one undo step. False (with `refused`
    /// noted) when a track is protected: nothing is changed, since song-wide time edits wait until none is.
    pub fn conform(&mut self, c: &Comparison, fps: f64, at: f64) -> bool {
        if self.any_shut() { return false; }
        let song = self.song();
        let tick_at = |secs: f64| (tick_of(&song, secs) - 1e-6).ceil();
        // The first whole tick at or after a frame of the picture.
        let f = |frame: i64| tick_at(at + frame as f64 / fps);
        let mut spine: Vec<Run> = c.runs.iter().filter(|r| !r.moved).copied().collect();
        let mut moved: Vec<Run> = c.runs.iter().filter(|r| r.moved).copied().collect();
        spine.sort_by_key(|r| r.n0);
        moved.sort_by_key(|r| r.n0);
        // Comments and sections on a moved shot go where the shot goes.
        let on_moved = |list: Vec<(String, f64)>| -> Vec<(String, f64)> {
            let mut out = vec![];
            for r in &moved {
                let (s, e, to) = (f(r.o0), f(r.o0 + r.len), f(r.n0));
                for (id, t) in &list { if *t >= s && *t < e { out.push((id.clone(), to + (t - s))); } }
            }
            out
        };
        let notes = on_moved(self.time_comments().into_iter().map(|(id, s, _)| { let t = s + self.shift_of(&id); (id, t) }).collect());
        let marks = on_moved(song.markers.iter().map(|m| (m.id.clone(), m.tick)).collect());
        // Delete Time keeps one section of a stretch it takes out: the others on a moved shot are made again from these.
        let kept: Vec<(String, String, Option<f64>, Option<bool>)> = {
            let map = self.doc.get_map("markers");
            marks.iter().filter_map(|(id, _)| {
                let m = song.markers.iter().find(|m| &m.id == id)?;
                let lock = match getv(&map, id) { Some(LoroValue::Map(v)) => match v.get("lock") { Some(LoroValue::Bool(b)) => Some(*b), _ => None }, _ => None };
                Some((id.clone(), m.name.clone(), m.color, lock))
            }).collect()
        };
        let song_end = song.clips.iter().map(|c| c.span.s + length_ticks(&song, c)).fold(0.0, f64::max);
        let end = [song_end, f(c.old_frames), f(c.new_frames)].into_iter().chain(song.markers.iter().map(|m| m.tick)).fold(0.0, f64::max) + tick_of(&song, 60.0);
        // 1. Moved shots' audio waits past the end of the project.
        let mut hold = end;
        let mut holds: Vec<(Run, f64, f64)> = vec![]; // (run, where it waits, its length in ticks)
        for r in &moved {
            let (s, e) = (f(r.o0), f(r.o0 + r.len));
            self.copy_range(s, e, hold, None, true);
            holds.push((*r, hold, e - s));
            hold += e - s;
        }
        let hold_start = end;
        // 2. From the end back: the old picture's frames between the shots that kept their order go, the new picture's come in.
        // Each gap's room is worked out from the front so every kept shot starts on its own frame of the new cut (rounding
        // to whole ticks never adds up from gap to gap); the end of the picture counts as a shot that stays.
        let mut gaps: Vec<(f64, f64, f64)> = vec![]; // (where, ticks taken out, ticks put in)
        let mut moved_by = 0.0; // how far the shot before this gap has moved, in ticks
        for i in 0..=spine.len() {
            let old_a = if i == 0 { 0 } else { spine[i - 1].o0 + spine[i - 1].len };
            let (old_b, new_b) = if i == spine.len() { (c.old_frames, c.new_frames) } else { (spine[i].o0, spine[i].n0) };
            let pos = f(old_a);
            let out = if old_b > old_a { f(old_b) - pos } else { 0.0 };
            let put = (f(new_b) - f(old_b) - moved_by + out).max(0.0);
            moved_by += put - out;
            gaps.push((pos, out, put));
        }
        let mut net = 0.0;
        for (pos, out, put) in gaps.into_iter().rev() {
            if out > 0.0 { self.delete_time(pos, pos + out); net -= out; }
            if put > 0.0 { self.insert_time(pos, put); net += put; }
        }
        // 3. Moved shots into their places: in at the new picture's frames, and the room made for them in step 2 goes.
        let mut drift = net;
        for (r, wait, ticks) in &holds {
            let (to, room) = (f(r.n0), f(r.n0 + r.len) - f(r.n0));
            self.copy_range(wait + drift, wait + drift + ticks, to, None, true);
            self.delete_time(to + ticks, to + ticks + room);
            drift += ticks - room;
        }
        // 4. The waiting area goes, and the comments and sections on moved shots land with them.
        if !holds.is_empty() { self.delete_time(hold_start + drift, hold + drift); }
        if !notes.is_empty() { self.place_comments(&notes); }
        let have: std::collections::HashSet<String> = self.song().markers.iter().map(|m| m.id.clone()).collect();
        for (id, name, color, lock) in &kept {
            if have.contains(id) { continue; }
            let v = self.put_marker(id, 0.0, name);
            if let Some(c) = color { v.insert("color", lnum(*c)).unwrap(); }
            if let Some(l) = lock { v.insert("lock", *l).unwrap(); }
        }
        for (id, tick) in &marks { self.set_marker(id, Some(*tick), None, None); }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::clips::NewClip;
    use serde_json::json;

    const FPS: f64 = 24.0;
    /// 120 bpm, 48 kHz: a frame of the picture is 80 ticks, so every frame lands on a whole tick.
    fn fresh() -> Editor {
        let doc = loro::LoroDoc::new();
        doc.set_peer_id(1).unwrap();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
    }
    fn f(frame: i64) -> f64 { frame as f64 * 80.0 }
    /// One track per shot with one clip as long as the shot, a section at its start; (track id, clip start) after.
    fn shots(e: &mut Editor, shots: &[(i64, i64)]) -> Vec<String> {
        e.add_file("h", "shot", 48000.0 * 10.0, None, false);
        let mut tracks = vec![];
        for (i, (from, len)) in shots.iter().enumerate() {
            let t = e.add_track(&format!("T{i}"), None, None);
            e.add_clip(NewClip::audio(&t, f(*from), "h", *len as f64 * 2000.0, "c"), false); // 2000 samples = 1 frame at 24 fps
            e.add_marker(f(*from), &format!("S{i}"));
            tracks.push(t);
        }
        e.commit();
        tracks
    }
    fn start_of(e: &Editor, track: &str) -> Vec<f64> {
        let mut v: Vec<f64> = e.song().clips.iter().filter(|c| c.span.t == track).map(|c| c.span.s).collect();
        v.sort_by(f64::total_cmp);
        v
    }
    fn mark(e: &Editor, name: &str) -> f64 { e.song().markers.iter().find(|m| m.name == name).unwrap().tick }
    fn run(n0: i64, o0: i64, len: i64, moved: bool) -> Run { Run { n0, o0, len, moved } }

    #[test]
    fn a_shot_taken_out_takes_its_audio_and_the_rest_comes_up() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 48), (96, 48)]);
        let c = Comparison { runs: vec![run(0, 0, 48, false), run(48, 96, 48, false)], added: vec![], removed: vec![(48, 48)], old_frames: 144, new_frames: 96 };
        e.tx("Conform", |e| assert!(e.conform(&c, FPS, 0.0)));
        assert_eq!(start_of(&e, &t[0]), vec![f(0)]);
        assert!(start_of(&e, &t[1]).is_empty());
        assert_eq!(start_of(&e, &t[2]), vec![f(48)]);
        assert_eq!(mark(&e, "S2"), f(48));
        // One undo puts everything back.
        e.undo();
        assert_eq!(start_of(&e, &t[1]), vec![f(48)]);
        assert_eq!(start_of(&e, &t[2]), vec![f(96)]);
        assert_eq!(mark(&e, "S2"), f(96));
    }

    #[test]
    fn new_picture_gets_silence_and_later_shots_go_later() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 48)]);
        // 24 new frames in front of the first shot, 12 more between the two.
        let c = Comparison { runs: vec![run(24, 0, 48, false), run(84, 48, 48, false)], added: vec![(0, 24), (72, 12)], removed: vec![], old_frames: 96, new_frames: 132 };
        e.tx("Conform", |e| assert!(e.conform(&c, FPS, 0.0)));
        assert_eq!(start_of(&e, &t[0]), vec![f(24)]);
        assert_eq!(start_of(&e, &t[1]), vec![f(84)]);
        assert_eq!(mark(&e, "S1"), f(84));
    }

    #[test]
    fn a_moved_shot_takes_its_audio_comment_and_section_along() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 24), (72, 48)]);
        // A comment in the middle of the short shot.
        let id = e.add_comment(&json!({ "k": "time", "s": f(60), "e": null, "track": null }), "tighten this", &[], None).unwrap();
        // The short shot (old 48..72) now comes first: B A C.
        let c = Comparison { runs: vec![run(0, 48, 24, true), run(24, 0, 48, false), run(72, 72, 48, false)], added: vec![], removed: vec![], old_frames: 120, new_frames: 120 };
        e.tx("Conform", |e| assert!(e.conform(&c, FPS, 0.0)));
        assert_eq!(start_of(&e, &t[1]), vec![f(0)]);
        assert_eq!(start_of(&e, &t[0]), vec![f(24)]);
        assert_eq!(start_of(&e, &t[2]), vec![f(72)]);
        assert_eq!(mark(&e, "S1"), f(0));
        assert_eq!(mark(&e, "S0"), f(24));
        let now = e.time_comments().into_iter().find(|(i, _, _)| *i == id).map(|(i, s, _)| s + e.shift_of(&i)).unwrap();
        assert_eq!(now, f(12), "12 frames into the shot, which now starts at 0");
        // Nothing is left past the end: the waiting area is gone and no clip was added or lost.
        assert_eq!(e.song().clips.len(), 3);
    }

    #[test]
    fn every_section_and_take_on_a_moved_shot_goes_along() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 24), (72, 48)]);
        // Two more sections and a take on the short shot (old 48..72).
        let (x, y) = (e.add_marker(f(52), "X"), e.add_marker(f(60), "Y"));
        e.set_marker_lock(std::slice::from_ref(&y), true);
        let lane = e.add_lane(&t[1], "Take 1", "u1", "mic", false);
        e.add_clip(NewClip { lane: Some(lane.clone()), ..NewClip::audio(&t[1], f(48), "h", 24.0 * 2000.0, "take") }, false);
        e.commit();
        let c = Comparison { runs: vec![run(0, 48, 24, true), run(24, 0, 48, false), run(72, 72, 48, false)], added: vec![], removed: vec![], old_frames: 120, new_frames: 120 };
        e.tx("Conform", |e| assert!(e.conform(&c, FPS, 0.0)));
        assert_eq!((mark(&e, "S1"), mark(&e, "X"), mark(&e, "Y")), (f(0), f(4), f(12)));
        let song = e.song();
        assert!(song.markers.iter().find(|m| m.id == y).is_some_and(|m| m.time), "the lock stays");
        assert!(song.markers.iter().any(|m| m.id == x));
        let takes: Vec<f64> = song.clips.iter().filter(|c| c.lane.as_deref() == Some(lane.as_str())).map(|c| c.span.s).collect();
        assert_eq!(takes, vec![f(0)], "the take moves with its shot");
    }

    #[test]
    fn a_protected_track_holds_conform_back_whole() {
        let mut e = fresh();
        let t = shots(&mut e, &[(0, 48), (48, 48), (96, 48)]);
        let id = e.add_comment(&json!({ "k": "time", "s": f(100), "e": null, "track": null }), "here", &[], None).unwrap();
        e.set_protected(std::slice::from_ref(&t[0]), true, "Anna");
        let c = Comparison { runs: vec![run(0, 96, 48, true), run(48, 0, 48, false)], added: vec![], removed: vec![(48, 48)], old_frames: 144, new_frames: 96 };
        assert!(!e.conform(&c, FPS, 0.0));
        assert!(e.refused.take().is_some_and(|r| r.by == "Anna"));
        assert_eq!((start_of(&e, &t[1]), start_of(&e, &t[2])), (vec![f(48)], vec![f(96)]));
        assert_eq!(mark(&e, "S2"), f(96));
        let now = e.time_comments().into_iter().find(|(i, _, _)| *i == id).map(|(i, s, _)| s + e.shift_of(&i)).unwrap();
        assert_eq!(now, f(100), "comments stay too");
    }

    #[test]
    fn kept_shots_land_on_their_frames_at_29_97() {
        // 120 bpm at 29.97 fps: a frame is 64.06 ticks, so each gap's room rounds. Ten shots, a new frame before each.
        let mut e = fresh();
        let fps = 30000.0 / 1001.0;
        let fr = |n: i64| (n as f64 / fps * 1920.0 - 1e-6).ceil();
        e.add_file("h", "shot", 48000.0 * 60.0, None, false);
        let tr = e.add_track("T", None, None);
        for k in 0..10 { e.add_clip(NewClip::audio(&tr, fr(k * 30), "h", 1000.0, "c"), false); }
        e.commit();
        let runs: Vec<Run> = (0..10).map(|k| run(k * 31 + 1, k * 30, 30, false)).collect();
        let added: Vec<(i64, i64)> = (0..10).map(|k| (k * 31, 1)).collect();
        let c = Comparison { runs, added, removed: vec![], old_frames: 300, new_frames: 310 };
        e.tx("Conform", |e| assert!(e.conform(&c, fps, 0.0)));
        let want: Vec<f64> = (0..10).map(|k| fr(k * 31 + 1)).collect();
        assert_eq!(start_of(&e, &tr), want);
    }

    #[test]
    fn a_comparison_of_the_same_cut_is_unchanged() {
        let c = Comparison { runs: vec![run(0, 0, 10, false)], old_frames: 10, new_frames: 10, ..Default::default() };
        assert!(c.unchanged());
        assert!(!Comparison { added: vec![(0, 1)], ..c.clone() }.unchanged());
    }
}
