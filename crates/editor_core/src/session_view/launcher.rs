//! Launching Session clips (web/src/arrange/launcher.ts, Leo 2026-10-27). Launches are this person's, like play and
//! stop: nothing here goes into the doc. The engine plays one list of clips on the timeline, so a launched clip
//! becomes pieces on its track, one per loop pass, from the launch frame on, and the track's arrangement clips are
//! cut out of the frames the Session overrides ("Back to Arrangement" brings them back). Pieces are made a minute
//! and a half ahead and made again as the playhead moves (`needs_more`). All positions are transport frames.
use std::collections::BTreeMap;
use std::sync::Arc;

/// The source frame heard `into` transport frames after a clip's start.
pub type SrcAt = Arc<dyn Fn(f64) -> f64 + Send + Sync>;

/// What a launch needs from a Session clip. `o` and `n` are source frames, `len` and `out` transport frames.
#[derive(Clone)]
pub struct LaunchClip {
    pub id: String, pub blob: Option<String>, pub o: f64, pub n: f64, pub ch: Option<i64>, pub gain_db: f64,
    /// Loop length in frames.
    pub len: f64,
    /// False: plays once, then the track is silent.
    pub r#loop: bool,
    /// Transport frames the clip's audio lasts.
    pub out: f64,
    pub src_at: SrcAt,
}
impl LaunchClip {
    /// An unwarped clip: source and transport run at the same rate.
    pub fn plain(id: &str, blob: Option<&str>, o: f64, n: f64, len: f64, r#loop: bool) -> LaunchClip {
        LaunchClip { id: id.into(), blob: blob.map(str::to_string), o, n, ch: None, gain_db: 0.0, len, r#loop, out: n, src_at: Arc::new(move |i| o + i) }
    }
}

#[derive(Clone)]
struct Seg { track: String, clip: LaunchClip, anchor: f64, start: f64, end: f64 }

/// A piece of audio for the engine: a clip edge at `start`, `length` transport frames from source frame `offset`.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece { pub id: String, pub track: String, pub start: f64, pub length: f64, pub blob: Option<String>, pub offset: f64, pub ch: Option<i64>, pub gain_db: f64 }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackState {
    pub playing: Option<String>, pub pending: Option<String>, pub stopping: bool, pub phase: f64,
    /// The playing clip loops (Track Status's pie, motion rec 17).
    pub looping: bool,
    /// Frames until the playing clip ends, stops or gives way to the waiting one; None while it goes on.
    pub until: Option<f64>,
    /// Where on the playing clip (0..1, as `phase`) it ends or switches, when that comes in this pass (motion rec 19).
    pub ends_at: Option<f64>,
}

/// Arrangement frames a track leaves out: from `from` to `to` (infinite: until Back to Arrangement).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Over { pub from: f64, pub to: f64 }

const AHEAD: f64 = 90.0 * 48000.0;
const REMAKE: f64 = 30.0 * 48000.0;

#[derive(Default)]
pub struct Launcher {
    segs: Vec<Seg>,
    over: BTreeMap<String, Over>,
    made_to: f64,
    /// Bumped on every change, for the view and the engine.
    pub version: u64,
}

impl Launcher {
    /// Starts `clip` on `track` at frame `at`; what the track played stops there.
    pub fn launch(&mut self, track: &str, clip: LaunchClip, at: f64) {
        self.cut(track, at);
        let end = if clip.r#loop { f64::INFINITY } else { at + clip.out.min(clip.len) };
        self.segs.push(Seg { track: track.into(), clip, anchor: at, start: at, end });
        let o = self.over.get(track).copied();
        if o.is_none_or(|o| o.to != f64::INFINITY) {
            let from = at.min(match o { Some(o) if o.to > at => o.from, _ => at });
            self.over.insert(track.into(), Over { from, to: f64::INFINITY });
        }
        self.version += 1;
    }
    /// Stops what `track` plays at `at`. The track stays off the arrangement (Live).
    pub fn stop_track(&mut self, track: &str, at: f64) { self.cut(track, at); self.version += 1; }
    pub fn stop_all(&mut self, at: f64) {
        for t in self.tracks() { self.cut(&t, at); }
        self.version += 1;
    }
    /// Every track plays its arrangement again from `at`.
    pub fn back_to_arrangement(&mut self, at: f64) {
        for t in self.tracks() { self.cut(&t, at); }
        self.over.retain(|_, o| o.from < at);
        for o in self.over.values_mut() { o.to = o.to.min(at); }
        self.version += 1;
    }
    /// One track plays its arrangement again from `at` (Live's arrangement button on a track); the others keep theirs.
    pub fn back_track(&mut self, track: &str, at: f64) {
        self.cut(track, at);
        match self.over.get_mut(track) {
            Some(o) if o.from >= at => { self.over.remove(track); }
            Some(o) => o.to = o.to.min(at),
            None => {}
        }
        self.version += 1;
    }
    /// The transport stopped: clips stop; the tracks they took over stay off the whole arrangement.
    pub fn stopped(&mut self) {
        self.segs.clear();
        self.over.retain(|_, o| o.to == f64::INFINITY);
        for o in self.over.values_mut() { *o = Over { from: 0.0, to: f64::INFINITY }; }
        self.version += 1;
    }
    /// The playhead jumped while playing: clips play on from where they were.
    pub fn jump(&mut self, from: f64, to: f64) {
        let d = to - from;
        if d == 0.0 { return; }
        for s in &mut self.segs { s.anchor += d; s.start += d; s.end += d; }
        for o in self.over.values_mut() { o.from = (o.from + d).max(0.0); o.to += d; }
        self.version += 1;
    }
    /// Forgets what ended before `pos`.
    pub fn prune(&mut self, pos: f64) {
        let (n, m) = (self.segs.len(), self.over.len());
        self.segs.retain(|s| s.end > pos);
        self.over.retain(|_, o| o.to > pos);
        let mut moved = false;
        for (t, o) in self.over.iter_mut() {
            if o.to == f64::INFINITY && o.from > 0.0 && !self.segs.iter().any(|s| &s.track == t) { o.from = 0.0; moved = true; }
        }
        if self.segs.len() != n || self.over.len() != m || moved { self.version += 1; }
    }

    pub fn active(&self) -> bool { !self.segs.is_empty() || !self.over.is_empty() }
    /// True while a launched clip plays or waits to start.
    pub fn playing(&self) -> bool { !self.segs.is_empty() }
    /// True while a track is off the arrangement ("Back to Arrangement" lights up).
    pub fn overriding(&self) -> bool { self.over.values().any(|o| o.to == f64::INFINITY) }
    pub fn overridden(&self, track: &str) -> bool { self.over.get(track).is_some_and(|o| o.to == f64::INFINITY) }
    pub fn cuts(&self) -> &BTreeMap<String, Over> { &self.over }

    /// What a track plays at `pos`, what waits to start, and the loop position (0..1).
    pub fn state(&self, track: &str, pos: f64) -> TrackState {
        let (mut playing, mut pending): (Option<&Seg>, Option<&Seg>) = (None, None);
        for s in self.segs.iter().filter(|s| s.track == track) {
            if s.start <= pos && pos < s.end { playing = Some(s); } else if s.start > pos { pending = Some(s); }
        }
        let l = playing.map_or(1.0, |p| p.clip.len.max(1.0));
        TrackState {
            playing: playing.map(|p| p.clip.id.clone()),
            pending: pending.map(|p| p.clip.id.clone()),
            stopping: playing.is_some_and(|p| p.end != f64::INFINITY && p.clip.r#loop) && pending.is_none(),
            phase: playing.map_or(0.0, |p| ((pos - p.anchor) % l + l) % l / l),
            looping: playing.is_some_and(|p| p.clip.r#loop),
            until: playing.filter(|p| p.end.is_finite()).map(|p| p.end - pos),
            ends_at: playing.filter(|p| p.end.is_finite()).and_then(|p| {
                let pass = p.anchor + ((pos - p.anchor) / l).floor() * l;
                (p.end <= pass + l).then(|| (p.end - pass) / l)
            }),
        }
    }

    /// The pieces to play from `pos` on.
    pub fn pieces(&mut self, pos: f64) -> Vec<Piece> {
        self.made_to = pos + AHEAD;
        let mut out = vec![];
        for s in &self.segs {
            let l = s.clip.len.max(1.0);
            let to = s.end.min(self.made_to);
            let mut k = (((s.start.max(pos)) - s.anchor) / l).floor().max(0.0);
            while s.anchor + k * l < to {
                let p0 = s.anchor + k * l;
                let (ps, pe) = (p0.max(s.start), (p0 + l).min(to));
                let into = ps - p0;
                let length = (pe - ps).min(s.clip.out - into);
                if length > 0.0 {
                    out.push(Piece { id: s.clip.id.clone(), track: s.track.clone(), start: ps, length, blob: s.clip.blob.clone(),
                        offset: (s.clip.src_at)(into), ch: s.clip.ch, gain_db: s.clip.gain_db });
                }
                if !s.clip.r#loop { break; }
                k += 1.0;
            }
        }
        out
    }
    /// True when the pieces made last run out soon: make them again.
    pub fn needs_more(&self, pos: f64) -> bool { self.segs.iter().any(|s| s.end > pos) && self.made_to - pos < REMAKE }

    fn tracks(&self) -> Vec<String> {
        let mut t: Vec<String> = self.segs.iter().map(|s| s.track.clone()).collect();
        t.sort();
        t.dedup();
        t
    }
    fn cut(&mut self, track: &str, at: f64) {
        self.segs.retain(|s| s.track != track || s.start < at);
        for s in self.segs.iter_mut().filter(|s| s.track == track && s.end > at) { s.end = at; }
    }
}

/// Frames of the arrangement clip [start, start + length) left after the Session's cut on its track.
pub fn uncut(start: f64, length: f64, cut: Option<Over>) -> Vec<(f64, f64)> {
    let end = start + length;
    let Some(c) = cut.filter(|c| c.to > start && c.from < end) else { return vec![(start, end)] };
    let mut out = vec![];
    if c.from > start { out.push((start, c.from)); }
    if c.to < end { out.push((c.to, end)); }
    out
}

/// The first frame at or after `pos` on a `q`-tick grid from the song's start (q 0: `pos` itself).
pub fn boundary(pos: f64, q: f64, to_ticks: impl Fn(f64) -> f64, to_frames: impl Fn(f64) -> f64) -> f64 {
    if q == 0.0 { pos } else { to_frames((to_ticks(pos) / q - 1e-9).ceil() * q) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BAR: f64 = 96000.0; // 2 s at 48 kHz

    #[test]
    fn loops_cut_and_stop() {
        let mut l = Launcher::default();
        l.launch("t1", LaunchClip::plain("c1", Some("h"), 0.0, BAR, BAR, true), 0.0);
        let p = l.pieces(0.0);
        assert_eq!(p.len(), 45); // 90 s ahead, 2 s passes
        assert_eq!((p[1].start, p[1].offset, p[1].length), (BAR, 0.0, BAR));
        assert!(l.overriding() && l.overridden("t1"));
        let st = l.state("t1", BAR * 1.5);
        assert_eq!((st.playing.as_deref(), st.phase), (Some("c1"), 0.5));
        // A new clip launched on the next bar replaces it there.
        l.launch("t1", LaunchClip::plain("c2", Some("h2"), 0.0, BAR / 2.0, BAR, true), BAR * 2.0);
        let st = l.state("t1", BAR * 1.5);
        assert_eq!((st.playing.as_deref(), st.pending.as_deref()), (Some("c1"), Some("c2")));
        let p = l.pieces(0.0);
        assert!(p.iter().filter(|p| p.id == "c1").all(|p| p.start + p.length <= BAR * 2.0));
        // c2's audio is shorter than its loop: each pass is only as long as the audio.
        assert!(p.iter().filter(|p| p.id == "c2").all(|p| p.length == BAR / 2.0));
        l.stop_track("t1", BAR * 4.0);
        assert!(l.pieces(0.0).iter().all(|p| p.start < BAR * 4.0));
        l.back_to_arrangement(BAR * 4.0);
        assert!(!l.overriding());
        assert_eq!(l.cuts().get("t1"), Some(&Over { from: 0.0, to: BAR * 4.0 }));
    }

    #[test]
    fn the_state_says_when_the_playing_clip_gives_way() {
        let mut l = Launcher::default();
        l.launch("t", LaunchClip::plain("c1", None, 0.0, 2.0 * BAR, 2.0 * BAR, true), 0.0);
        let st = l.state("t", 2.5 * BAR);
        assert!(st.looping);
        assert_eq!((st.until, st.ends_at), (None, None), "a loop goes on");
        l.launch("t", LaunchClip::plain("c2", None, 0.0, BAR, BAR, false), 3.0 * BAR);
        let st = l.state("t", 2.5 * BAR);
        assert_eq!(st.until, Some(0.5 * BAR));
        assert_eq!(st.ends_at, Some(0.5), "the switch is half way through this pass");
        assert_eq!(l.state("t", 0.5 * BAR).ends_at, None, "not in the first pass");
        let st = l.state("t", 3.25 * BAR);
        assert!(!st.looping);
        assert_eq!((st.until, st.ends_at), (Some(0.75 * BAR), Some(1.0)), "a one-shot ends at its end");
    }

    #[test]
    fn one_shot_and_uncut() {
        let mut l = Launcher::default();
        l.launch("t", LaunchClip::plain("c", None, 10.0, 100.0, 1000.0, false), 50.0);
        let p = l.pieces(0.0);
        assert_eq!(p, vec![Piece { id: "c".into(), track: "t".into(), start: 50.0, length: 100.0, blob: None, offset: 10.0, ch: None, gain_db: 0.0 }]);
        l.prune(200.0);
        assert!(!l.playing());
        assert!(l.overridden("t"));
        assert_eq!(uncut(0.0, 100.0, Some(Over { from: 40.0, to: 60.0 })), vec![(0.0, 40.0), (60.0, 100.0)]);
        assert_eq!(uncut(0.0, 100.0, None), vec![(0.0, 100.0)]);
        assert_eq!(boundary(1.0, 4.0, |f| f, |t| t), 4.0);
        l.stopped();
        assert_eq!(l.cuts().get("t"), Some(&Over { from: 0.0, to: f64::INFINITY }));
    }

    // The rest of web/scripts/launcher-test.mjs, one for one.
    fn clip(id: &str, o: f64, n: f64, len: f64) -> LaunchClip { LaunchClip::plain(id, Some(&id.repeat(64)[..64]), o, n, len, true) }
    fn ends(ps: &[Piece]) -> f64 { ps.iter().map(|p| p.start + p.length).fold(f64::MIN, f64::max) }

    #[test]
    fn a_launch_lands_on_the_bar_after_and_quantize_off_starts_right_there() {
        let (ppq, bpm, rate) = (960.0, 120.0, 48000.0);
        let tt = |f: f64| f / rate * (bpm / 60.0) * ppq;
        let tf = |t: f64| (t / ppq * (60.0 / bpm) * rate).round();
        assert_eq!(boundary(100000.0, 4.0 * ppq, tt, tf), 192000.0);
        assert_eq!(boundary(96000.0, 4.0 * ppq, tt, tf), 96000.0);
        assert_eq!(boundary(30000.0, ppq, tt, tf), 48000.0);
        assert_eq!(boundary(12345.0, 0.0, tt, tf), 12345.0);
    }

    #[test]
    fn switching_and_stopping_cut_on_the_same_frame() {
        let mut l = Launcher::default();
        l.launch("t1", clip("a", 0.0, 400.0, 400.0), 1000.0);
        let ps = l.pieces(0.0);
        assert_eq!((ps[0].start, ps[0].offset, ps[0].length), (1000.0, 0.0, 400.0));
        assert_eq!(ps[..4].iter().map(|p| p.start).collect::<Vec<_>>(), [1000.0, 1400.0, 1800.0, 2200.0]);
        assert!(l.overridden("t1") && l.cuts()["t1"].from == 1000.0);
        assert_eq!(l.state("t1", 500.0).pending.as_deref(), Some("a"));
        assert_eq!(l.state("t1", 1100.0).playing.as_deref(), Some("a"));
        assert!((l.state("t1", 1500.0).phase - 0.25).abs() < 1e-9);
        l.launch("t1", clip("b", 50.0, 1000.0, 800.0), 2100.0);
        let ps = l.pieces(1900.0);
        let (a, b): (Vec<_>, Vec<_>) = ps.into_iter().partition(|p| p.id == "a");
        assert_eq!((ends(&a), b[0].start), (2100.0, 2100.0), "the old clip stops on the frame the new one starts");
        assert_eq!((b[0].offset, b[0].length, b[1].start), (50.0, 800.0, 2900.0));
        l.stop_track("t1", 3300.0);
        assert_eq!(ends(&l.pieces(2000.0)), 3300.0);
        assert!(l.overridden("t1") && l.state("t1", 3400.0).playing.is_none());
    }

    #[test]
    fn a_jump_keeps_the_loops_place_also_when_warped() {
        let mut j = Launcher::default();
        j.launch("t2", clip("c", 0.0, 400.0, 400.0), 0.0);
        j.jump(500.0, 10000.0);
        let ps = j.pieces(10000.0);
        assert_eq!((ps[0].start, ps[0].offset, ps[1].start), (9900.0, 0.0, 10300.0));
        // 800 source frames at twice the speed fill a 400-frame loop.
        let mut w = LaunchClip::plain("w", Some("w"), 0.0, 800.0, 400.0, true);
        w.out = 400.0;
        w.src_at = Arc::new(|i| i * 2.0);
        let mut wl = Launcher::default();
        wl.launch("t7", w, 0.0);
        let ps = wl.pieces(0.0);
        assert_eq!((ps[0].length, ps[1].start, ps[0].offset), (400.0, 400.0, 0.0));
        wl.jump(100.0, 1100.0);
        let ps = wl.pieces(1100.0);
        assert_eq!((ps[0].offset, ps[0].start), (0.0, 1000.0));
    }

    #[test]
    fn short_audio_leaves_silence_a_one_shot_plays_once_and_pieces_are_made_ahead() {
        let mut g = Launcher::default();
        g.launch("t3", clip("d", 0.0, 300.0, 400.0), 0.0);
        let mut e = clip("e", 0.0, 400.0, 400.0);
        e.r#loop = false;
        g.launch("t4", e, 0.0);
        let ps = g.pieces(0.0);
        let t3: Vec<_> = ps.iter().filter(|p| p.track == "t3").collect();
        assert_eq!((t3[0].start, t3[0].length, t3[1].start, t3[1].length), (0.0, 300.0, 400.0, 300.0));
        assert_eq!(ps.iter().filter(|p| p.track == "t4").count(), 1);
        assert!(g.state("t4", 450.0).playing.is_none());
        assert!(t3.iter().all(|p| p.start < 90.0 * 48000.0) && t3.len() > 1000);
        assert!(!g.needs_more(0.0) && g.needs_more(70.0 * 48000.0));
        g.stopped();
        assert!(g.pieces(0.0).is_empty() && g.cuts()["t3"].from == 0.0 && g.overriding());
        assert!(!g.playing() && g.active(), "tracks left off the arrangement don't hold the loop");
        g.back_to_arrangement(0.0);
        assert!(!g.overriding() && !g.active());
    }

    #[test]
    fn back_to_arrangement_while_playing_and_a_stopped_clip_holds_the_loop_until_it_ends() {
        let mut h = Launcher::default();
        h.launch("t5", clip("f", 0.0, 400.0, 400.0), 1000.0);
        h.back_to_arrangement(5000.0);
        assert!(!h.overriding() && h.cuts()["t5"].to == 5000.0);
        assert_eq!(ends(&h.pieces(0.0)), 5000.0);
        h.prune(6000.0);
        assert!(!h.active(), "ended cuts are forgotten");
        let mut lp = Launcher::default();
        lp.launch("t7", clip("l", 0.0, 400.0, 400.0), 50000.0);
        assert!(lp.playing());
        lp.stop_track("t7", 60000.0);
        assert!(lp.playing());
        lp.prune(70000.0);
        assert!(!lp.playing() && lp.overridden("t7"));
        assert_eq!(lp.cuts()["t7"], Over { from: 0.0, to: f64::INFINITY });
        let cut = |from, to| Some(Over { from, to });
        assert_eq!(uncut(0.0, 100.0, cut(200.0, f64::INFINITY)), vec![(0.0, 100.0)]);
        assert_eq!(uncut(100.0, 200.0, cut(200.0, f64::INFINITY)), vec![(100.0, 200.0)]);
        assert_eq!(uncut(0.0, 1000.0, cut(200.0, 600.0)), vec![(0.0, 200.0), (600.0, 1000.0)]);
        assert!(uncut(300.0, 100.0, cut(200.0, 600.0)).is_empty());
    }

    #[test]
    fn one_track_goes_back_to_its_arrangement() {
        let mut h = Launcher::default();
        h.launch("a", clip("f", 0.0, 400.0, 400.0), 1000.0);
        h.launch("b", clip("g", 0.0, 400.0, 400.0), 1000.0);
        h.back_track("a", 5000.0);
        assert!(!h.overridden("a") && h.overridden("b") && h.overriding());
        assert_eq!(h.cuts()["a"].to, 5000.0);
        assert!(h.state("a", 6000.0).playing.is_none());
    }
}
