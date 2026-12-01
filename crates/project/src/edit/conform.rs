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
fn secs_of(song: &Song, tick: f64) -> f64 {
    match &song.tempo { Some(m) => m.frame_at(tick) / song.rate.max(1.0), None => tick / PPQ * 60.0 / song.bpm.max(1.0) }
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
    /// at that rate. Every edit is its own commit, so call it inside `tx` to make one undo step.
    pub fn conform(&mut self, c: &Comparison, fps: f64, at: f64) {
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
        let song_end = song.clips.iter().map(|c| c.span.s + length_ticks(&song, c)).fold(0.0, f64::max);
        let end = [song_end, f(c.old_frames), f(c.new_frames)].into_iter().chain(song.markers.iter().map(|m| m.tick)).fold(0.0, f64::max) + tick_of(&song, 60.0);
        // 1. Moved shots' audio waits past the end of the project.
        let mut hold = end;
        let mut holds: Vec<(Run, f64, f64)> = vec![]; // (run, where it waits, its length in ticks)
        for r in &moved {
            let (s, e) = (f(r.o0), f(r.o0 + r.len));
            self.copy_song_range(s, e, hold, None);
            holds.push((*r, hold, e - s));
            hold += e - s;
        }
        let hold_start = end;
        // 2. From the end back: the old picture's frames between the shots that kept their order go, the new picture's come in.
        let mut net = 0.0;
        for i in (0..=spine.len()).rev() {
            let (old_a, old_b) = (if i == 0 { 0 } else { spine[i - 1].o0 + spine[i - 1].len }, if i == spine.len() { c.old_frames } else { spine[i].o0 });
            let (new_a, new_b) = (if i == 0 { 0 } else { spine[i - 1].n0 + spine[i - 1].len }, if i == spine.len() { c.new_frames } else { spine[i].n0 });
            let pos = f(old_a);
            if old_b > old_a { let e = f(old_b); self.delete_time(pos, e); net -= e - pos; }
            if new_b > new_a {
                let len = tick_at(secs_of(&song, pos) + (new_b - new_a) as f64 / fps) - pos;
                self.insert_time(pos, len);
                net += len;
            }
        }
        // 3. Moved shots into their places: in at the new picture's frames, and the room made for them in step 2 goes.
        let mut drift = net;
        for (r, wait, ticks) in &holds {
            let (to, room) = (f(r.n0), f(r.n0 + r.len) - f(r.n0));
            self.copy_song_range(wait + drift, wait + drift + ticks, to, None);
            self.delete_time(to + ticks, to + ticks + room);
            drift += ticks - room;
        }
        // 4. The waiting area goes, and the comments and sections on moved shots land with them.
        if !holds.is_empty() { self.delete_time(hold_start + drift, hold + drift); }
        if !notes.is_empty() { self.place_comments(&notes); }
        for (id, tick) in &marks { self.set_marker(id, Some(*tick), None, None); }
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
        e.tx("Conform", |e| e.conform(&c, FPS, 0.0));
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
        e.tx("Conform", |e| e.conform(&c, FPS, 0.0));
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
        e.tx("Conform", |e| e.conform(&c, FPS, 0.0));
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
    fn a_comparison_of_the_same_cut_is_unchanged() {
        let c = Comparison { runs: vec![run(0, 0, 10, false)], old_frames: 10, new_frames: 10, ..Default::default() };
        assert!(c.unchanged());
        assert!(!Comparison { added: vec![(0, 1)], ..c.clone() }.unchanged());
    }
}
