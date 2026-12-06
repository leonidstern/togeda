//! The mix as this person hears it (M4): solo (personal, as in the page: `st.solo`), live fader and knob values while
//! a drag is held, peak holds, meters, and the clip launcher. Shared by the Session View strips and, later, the
//! arrangement's track headers. What is shared (volume, pan, mute, sends, Solo Safe) is written to the `Doc`; what
//! is personal stays here and goes to playback through `MixEvent`s (the root view feeds the engine).
pub mod playback;
pub use editor_core::mixer::values;

use crate::panels::state::Doc;
use crate::session_view::launcher::{LaunchClip, Launcher};
use crate::lanes::record::{AutoMode, Recorder};
use gpui::{Context, Entity, EventEmitter};
use project::Song;
use project::types::SessionClip;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use values::*;

pub const MAIN_ID: &str = "master";
const PPQ: f64 = 960.0;

#[derive(Clone, Debug, PartialEq)]
pub enum MixEvent {
    /// Solo or Cue changed (the cued set, the Cue volume, tracks surfed into Cue): playback needs the new set.
    Solo,
    /// Launches changed: playback needs the new pieces and cuts (`Mix::launcher`).
    Launch,
    /// A fader, pan or send moves under a held drag (not written yet): playback can follow it live.
    Live { id: String },
    /// A clip or scene was launched while stopped: the transport starts (Live), after the launch is sent.
    Start,
    /// Mono or Bypass changed (Main's checks, heard only by me): playback needs the new flags.
    Checks,
}

/// The transport as the root view last saw it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Transport {
    pub playing: bool,
    /// Song frames (the project's rate).
    pub pos: f64,
}

#[derive(Default)]
pub struct Mix {
    pub solo: BTreeSet<String>,
    /// Cue (Leo 2026-12-04, "do recs" G1 of the cue options; Live's Solo/Cue): with the Solo/Cue switch on Cue
    /// (`cue_mode`, prefs "soloCue") each track's S cues it instead: post-plug-ins, pre-fader into Cue Out, Main
    /// untouched. For me only, never saved, as solo.
    pub cue_mode: bool,
    pub cue: BTreeSet<String>,
    /// The Cue volume on Main's strip (prefs "cueDb", this Mac's), and the Cue meter (linear peak).
    pub cue_db: f64,
    pub cue_meter: f64,
    /// Tracks whose plug-in sound is being surfed now (G3: with Preview to Cue they play on Cue Out only).
    pub surfing: BTreeSet<String>,
    /// Values shown while a drag is held: "id" (volume), "pan:id", "send:id:ret".
    pub live: HashMap<String, f64>,
    /// The loudest level per strip since its last reset, in dB.
    pub peak_hold: HashMap<String, f64>,
    /// Each meter's peak-hold marks (left, right): the level and when it was reached (motion rec 6).
    pub marks: HashMap<String, [(f32, std::time::Instant); 2]>,
    /// Newest level per strip (left, right), linear 0..1, by track id (Main is MAIN_ID).
    pub meters: HashMap<String, (f64, f64)>,
    pub launcher: Launcher,
    pub transport: Transport,
    /// Input pairs of the app's audio interface (In 1-2 is pair 0), for the Input menu; 0 without one.
    pub interface_pairs: u32,
    /// Groups this person opened or closed (the page's `st.closedGroups`): a group without an entry shows as the
    /// project has it (`closed`, how it was made), so folding never changes it for anyone else.
    pub folds: HashMap<String, bool>,
    /// The take this person hears throughout its track instead of the comp (main.tsx `st.audition`): track, lane.
    pub audition: Option<(String, String)>,
    /// The sounds this person tries on clips (sound options): clip id and offered option id. Heard, never saved,
    /// until Keep (panels/clip.rs); `Patch` puts them in the snapshot.
    pub tries: Vec<(String, String)>,
    /// The track Record records on, for this person (main.tsx `st.armed`, Record Enable): one at a time.
    pub armed: Option<String>,
    /// Main's checks, for me only (main.tsx `st.mono`, `st.bypass`): Main heard in mono; every plug-in bypassed.
    pub mono: bool,
    pub bypass: bool,
    /// My Touch or Latch per track (Pro Tools' modes, personal as `st.autoMode`); Read when unset.
    pub auto_modes: HashMap<String, AutoMode>,
    /// Passes of volume and pan moves being recorded while playing (lanes::record).
    pub rec: Recorder,
    /// Main's node id while a pass records on it (its live key is MAIN_ID).
    main_node: Option<String>,
}

impl EventEmitter<MixEvent> for Mix {}

impl Mix {
    pub fn new() -> Mix { Mix { cue_mode: editor_core::audio::solo_cue(), cue_db: editor_core::audio::cue_db(), ..Mix::default() } }

    // ---------- cue ----------

    /// The Solo/Cue switch (kept for this person).
    pub fn set_cue_mode(&mut self, cue: bool, cx: &mut Context<Self>) {
        if self.cue_mode == cue { return; }
        self.cue_mode = cue;
        editor_core::audio::save_solo_cue(cue);
        cx.notify();
    }
    /// S in Cue mode: cue `id` or take it off; `only`: Cmd-click, `id` alone (the others' cue goes off); `all`:
    /// Option-click, every track the same way.
    pub fn toggle_cue(&mut self, id: &str, only: bool, all: Option<&[String]>, cx: &mut Context<Self>) {
        let on = !self.cue.contains(id);
        cue_toggle(&mut self.cue, id, on, only, all);
        cx.emit(MixEvent::Solo);
        cx.notify();
    }
    /// The Cue volume while its knob moves (heard at each half dB) and when it's let go (kept).
    pub fn set_cue_db(&mut self, db: f64, keep: bool, cx: &mut Context<Self>) {
        let db = db.clamp(editor_core::audio::CUE_DB_MIN, editor_core::audio::CUE_DB_MAX);
        let heard = (db * 2.0).round() != (self.cue_db * 2.0).round();
        self.cue_db = db;
        if keep { editor_core::audio::save_cue_db(db); }
        if heard || keep { cx.emit(MixEvent::Solo); }
        cx.notify();
    }
    /// The tracks being surfed (panels/surf.rs): with Preview to Cue they go to Cue Out only.
    pub fn set_surfing(&mut self, tracks: BTreeSet<String>, cx: &mut Context<Self>) {
        if tracks == self.surfing { return; }
        self.surfing = tracks;
        if editor_core::audio::preview_to_cue() { cx.emit(MixEvent::Solo); }
    }
    /// What the snapshot cues: (cued tracks, tracks on Cue Out only).
    pub fn cue_sets(&self) -> (Vec<String>, Vec<String>) {
        let only = if editor_core::audio::preview_to_cue() { self.surfing.iter().cloned().collect() } else { vec![] };
        (self.cue.iter().cloned().collect(), only)
    }

    // ---------- levels ----------

    /// The root view hands meters in here every frame or so; peaks are held for the peak boxes.
    pub fn set_meters(&mut self, m: HashMap<String, (f64, f64)>) {
        let now = std::time::Instant::now();
        for (id, (l, r)) in &m {
            let lv = [crate::kit::meter::level(*l), crate::kit::meter::level(*r)];
            let marks = self.marks.entry(id.clone()).or_insert([(0.0, now); 2]);
            for (k, v) in lv.into_iter().enumerate() {
                if v >= crate::kit::meter::mark_now(marks[k].0, now - marks[k].1) { marks[k] = (v, now); }
            }
        }
        for (id, (l, r)) in &m {
            let p = l.max(*r);
            if p > 0.00001 {
                let db = 20.0 * p.log10();
                let h = self.peak_hold.entry(id.clone()).or_insert(f64::NEG_INFINITY);
                if db > *h { *h = db; }
            }
        }
        self.meters = m;
    }
    pub fn reset_peak(&mut self, id: &str) { self.peak_hold.remove(id); }
    /// A track's meter now with its peak-hold marks (motion rec 6), on the fader scale.
    pub fn levels(&self, id: &str) -> crate::kit::meter::Levels {
        let Some((l, r)) = self.meters.get(id) else { return Default::default() };
        let now = std::time::Instant::now();
        let m = |k: usize| self.marks.get(id).map_or(0.0, |m| crate::kit::meter::mark_now(m[k].0, now - m[k].1));
        crate::kit::meter::Levels { l: crate::kit::meter::level(*l), r: crate::kit::meter::level(*r), ml: m(0), mr: m(1) }
    }
    pub fn peak_text(&self, id: &str) -> String {
        match self.peak_hold.get(id) {
            None => "−∞".into(),
            Some(v) => { let s = if *v > 0.0 { "+" } else if *v < 0.0 { "−" } else { "" }; format!("{s}{:.1}", v.abs()) }
        }
    }

    // ---------- solo ----------

    /// Solo `id` for me, or take it off. `all`: every track the same way (Option-click, Pro Tools).
    pub fn toggle_solo(&mut self, id: &str, all: Option<&[String]>, cx: &mut Context<Self>) {
        let on = !self.solo.contains(id);
        match all {
            Some(ids) => { if on { self.solo.extend(ids.iter().cloned()); } else { self.solo.clear(); } }
            None => { if on { self.solo.insert(id.to_string()); } else { self.solo.remove(id); } }
        }
        cx.emit(MixEvent::Solo);
        cx.notify();
    }

    /// Solo `id` with the tracks linked to it (a mix group or the selection: they go on or off together);
    /// `set` None: `id` alone. `all`: Option-click, the whole set on, or every solo off.
    pub fn solo_tracks(&mut self, id: &str, set: Option<&[String]>, all: bool, cx: &mut Context<Self>) {
        if all { return self.toggle_solo(id, set, cx); }
        let on = !self.solo.contains(id);
        for x in set.map_or(vec![id.to_string()], |s| s.to_vec()) { if on { self.solo.insert(x); } else { self.solo.remove(&x); } }
        cx.emit(MixEvent::Solo);
        cx.notify();
    }

    /// Hear take `lane` of `track` throughout (its lane's play button), or the comp again; playing starts if stopped.
    pub fn toggle_audition(&mut self, track: &str, lane: &str, cx: &mut Context<Self>) {
        let on = self.audition.as_ref().is_none_or(|(t, l)| t != track || l != lane);
        self.audition = on.then(|| (track.to_string(), lane.to_string()));
        cx.emit(MixEvent::Solo);
        if on && !self.transport.playing { cx.emit(MixEvent::Start); }
        cx.notify();
    }

    /// Hear option `id` on clip `clip` (None puts the clip's own sound back). Only I hear it; playing starts if stopped.
    pub fn set_try(&mut self, clip: &str, id: Option<&str>, cx: &mut Context<Self>) {
        self.tries.retain(|(c, _)| c != clip);
        if let Some(i) = id { self.tries.push((clip.to_string(), i.to_string())); }
        cx.emit(MixEvent::Solo);
        cx.notify();
    }
    pub fn trying(&self, clip: &str) -> Option<&str> { self.tries.iter().find(|(c, _)| c == clip).map(|(_, i)| i.as_str()) }

    /// Record Enable: `id` armed (the one before lets go), or none.
    pub fn set_armed(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.armed != id { self.armed = id; cx.emit(MixEvent::Checks); cx.notify(); }
    }

    /// Mono: hear Main as L+R / 2, to check the mix. Only I hear it.
    pub fn toggle_mono(&mut self, cx: &mut Context<Self>) { self.mono = !self.mono; cx.emit(MixEvent::Checks); cx.notify(); }
    /// Bypass: hear the project with every plug-in off, for a before and after. Only I hear it.
    pub fn toggle_bypass(&mut self, cx: &mut Context<Self>) { self.bypass = !self.bypass; cx.emit(MixEvent::Checks); cx.notify(); }

    // ---------- groups ----------

    /// Whether group `id` shows closed for me.
    pub fn closed(&self, song: &Song, id: &str) -> bool {
        self.folds.get(id).copied().unwrap_or_else(|| track(song, id).is_some_and(|t| t.closed))
    }
    /// Open Group / Close Group: for me only.
    pub fn toggle_fold(&mut self, song: &Song, id: &str, cx: &mut Context<Self>) {
        let c = self.closed(song, id);
        self.folds.insert(id.to_string(), !c);
        cx.notify();
    }
    /// Whether track `t` is inside a group that's closed for me (at any depth).
    pub fn hidden_in_group(&self, song: &Song, t: &project::types::Track) -> bool {
        let mut p = t.parent.clone();
        let mut n = 0;
        while let Some(id) = p {
            if self.closed(song, &id) { return true; }
            p = track(song, &id).and_then(|x| x.parent.clone());
            n += 1;
            if n > 16 { break; }
        }
        false
    }

    // ---------- live values ----------

    pub fn set_live(&mut self, key: &str, v: Option<f64>, cx: &mut Context<Self>) {
        match v { Some(v) => { self.live.insert(key.to_string(), v); } None => { self.live.remove(key); } }
        cx.emit(MixEvent::Live { id: key.to_string() });
        cx.notify();
    }
    /// What a strip shows for volume: a held drag, else the doc.
    pub fn volume(&self, song: &Song, id: &str) -> f64 {
        if let Some(v) = self.live.get(id) { return *v; }
        if id == MAIN_ID { return song.main.as_ref().map_or(0.0, |m| m.volume_db); }
        track(song, id).map_or(0.0, |t| t.volume_db)
    }
    pub fn pan(&self, song: &Song, id: &str) -> f64 {
        self.live.get(&format!("pan:{id}")).copied().unwrap_or_else(|| track(song, id).map_or(0.0, |t| t.pan))
    }
    pub fn send(&self, song: &Song, id: &str, ret: &str) -> (f64, bool) {
        let (db, pre) = track(song, id).and_then(|t| t.sends.get(ret).copied()).unwrap_or((SEND_OFF_DB, false));
        (self.live.get(&format!("send:{id}:{ret}")).copied().unwrap_or(db), pre)
    }

    // ---------- launching (this person's, never in the doc) ----------

    fn rate(song: &Song) -> f64 { if song.rate > 0.0 { song.rate } else { 48000.0 } }
    fn frames_per_tick(song: &Song) -> f64 { 60.0 / song.bpm.max(1.0) / PPQ * Self::rate(song) }
    /// A Session clip as the launcher plays it, at the song's first tempo.
    pub fn launch_clip(song: &Song, c: &SessionClip) -> LaunchClip {
        let fpt = Self::frames_per_tick(song);
        // A warped or MIDI clip's source runs at its own tempo (wb); the transport at the song's.
        let warped = c.midi || c.warp.as_ref().is_some_and(|w| w.on);
        let ratio = if warped { c.wb.unwrap_or(120.0) / song.bpm.max(1.0) } else { 1.0 };
        let o = c.o;
        LaunchClip {
            id: c.id.clone(), blob: c.blob.clone(), o, n: c.n, ch: c.ch, gain_db: c.gain_db,
            len: (c.len * fpt).max(1.0), r#loop: c.r#loop, out: c.n / ratio,
            src_at: Arc::new(move |into| o + into * ratio),
        }
    }
    /// The frame a launch with quantize `q` ticks starts at: the next grid line, or now when stopped or q is 0.
    fn start_frame(&self, song: &Song, q: f64) -> f64 {
        if !self.transport.playing || q <= 0.0 { return self.transport.pos; }
        let fpt = Self::frames_per_tick(song);
        crate::session_view::launcher::boundary(self.transport.pos, q, |f| f / fpt, |t| t * fpt)
    }
    fn quant(song: &Song, lq: &str) -> f64 {
        let v = if lq == "global" { song.session.launch_q.as_str() } else { lq };
        if v == "none" { return 0.0; }
        let bar = PPQ * 4.0 * song.sig.0 as f64 / song.sig.1.max(1) as f64;
        if let Some(d) = v.strip_prefix("1/") { return PPQ * 4.0 / d.parse::<f64>().unwrap_or(4.0); }
        v.parse::<f64>().unwrap_or(1.0) * bar
    }
    /// Launches the clip in a slot (an empty slot stops its track).
    pub fn launch(&mut self, song: &Song, track: &str, scene: &str, cx: &mut Context<Self>) {
        let clip = song.session.slots.get(&format!("{track}/{scene}")).and_then(|id| song.session.clips.iter().find(|c| &c.id == id));
        match clip {
            Some(c) => { let at = self.start_frame(song, Self::quant(song, &c.lq)); self.launcher.launch(track, Self::launch_clip(song, c), at); }
            None => { let at = self.start_frame(song, Self::quant(song, "global")); self.launcher.stop_track(track, at); }
        }
        cx.emit(MixEvent::Launch);
        if clip.is_some() && !self.transport.playing { cx.emit(MixEvent::Start); }
        cx.notify();
    }
    /// Launches a scene: every track's clip in that row; tracks with an empty slot there stop (Live).
    pub fn launch_scene(&mut self, song: &Song, scene: &str, cx: &mut Context<Self>) {
        let at = self.start_frame(song, Self::quant(song, "global"));
        let mut any = false;
        for t in song.tracks.iter().filter(|t| !t.group && !t.vca) {
            match song.session.slots.get(&format!("{}/{scene}", t.id)).and_then(|id| song.session.clips.iter().find(|c| &c.id == id)) {
                Some(c) => { self.launcher.launch(&t.id, Self::launch_clip(song, c), at); any = true; }
                None => self.launcher.stop_track(&t.id, at),
            }
        }
        cx.emit(MixEvent::Launch);
        if any && !self.transport.playing { cx.emit(MixEvent::Start); }
        cx.notify();
    }
    pub fn stop_track(&mut self, song: &Song, track: &str, cx: &mut Context<Self>) {
        let at = self.start_frame(song, Self::quant(song, "global"));
        self.launcher.stop_track(track, at);
        cx.emit(MixEvent::Launch);
        cx.notify();
    }
    pub fn stop_all(&mut self, song: &Song, cx: &mut Context<Self>) {
        let at = self.start_frame(song, Self::quant(song, "global"));
        self.launcher.stop_all(at);
        cx.emit(MixEvent::Launch);
        cx.notify();
    }
    /// The playhead jumped while playing (song frames): launched clips play on through it, at the same place in
    /// their loops (main.tsx `launcher.jump`).
    pub fn jump(&mut self, from: f64, to: f64, cx: &mut Context<Self>) {
        if !self.launcher.active() || from == to { return; }
        self.launcher.jump(from, to);
        cx.emit(MixEvent::Launch);
        cx.notify();
    }
    pub fn back_to_arrangement(&mut self, cx: &mut Context<Self>) {
        self.launcher.back_to_arrangement(self.transport.pos);
        cx.emit(MixEvent::Launch);
        cx.notify();
    }
    // ---------- Touch and Latch ----------

    pub fn auto_mode(&self, id: &str) -> AutoMode { self.auto_modes.get(id).copied().unwrap_or_default() }
    pub fn set_auto_mode(&mut self, id: &str, m: AutoMode, cx: &mut Context<Self>) {
        let was = self.auto_mode(id);
        if m == AutoMode::Read { self.auto_modes.remove(id); } else { self.auto_modes.insert(id.to_string(), m); }
        // Any change of mode ends the node's open passes (the caller flushes them) and lets go of a latched live value,
        // so a released Latch pass never goes on as Touch; picking the same mode again keeps them.
        if was != m {
            let latched = self.rec.end_node(id);
            self.clear_latched(latched, cx);
        }
        cx.notify();
    }
    /// Where Touch and Latch write: the transport's place through the song's tempo map (steps and ramps count), at
    /// the song's first tempo only for a song without one.
    fn auto_ticks(&self, song: &Song) -> f64 {
        match &song.tempo { Some(m) => m.tick_at(self.transport.pos), None => self.transport.pos / Self::frames_per_tick(song) }
    }
    /// The lane a fader or pan drag key ("id" or "pan:id") records into: (node, target); None for sends. Main's key is
    /// its own node's id in the lanes.
    fn auto_lane_of<'a>(song: &'a Song, key: &'a str) -> Option<(&'a str, &'static str)> {
        crate::lanes::record::lane_of(key, MAIN_ID, song.main.as_ref().map(|m| m.id.as_str()))
    }
    /// A held fader or knob moved to `v` (live key as in `live`): while playing in Touch or Latch with the lane
    /// reading, the move goes to the recorder. True when it did, so the static value stays as it is.
    pub fn auto_drag(&mut self, song: &Song, key: &str, v: f64) -> bool {
        let Some((id, target)) = Self::auto_lane_of(song, key) else { return false };
        self.auto_move(song, id, target, v)
    }
    /// A held plug-in knob moved to `v` (0..1): records into the parameter's lane as `auto_drag` does, but only when the
    /// parameter has a lane (the web's rule: shown or with points; here, one in the project). Playing, Touch or Latch.
    pub fn auto_fx_drag(&mut self, song: &Song, track: &str, slot: &str, param: &str, v: f64) -> bool {
        let target = crate::lanes::values::fx_target(slot, param);
        let has_lane = crate::lanes::ops::lane(song, track, &target).is_some() || self.rec.recording(track, &target);
        has_lane && self.auto_move(song, track, &target, v)
    }
    /// The plug-in knob was let go: as `auto_drop` (Touch writes now, Latch goes on until Stop).
    pub fn auto_fx_drop(&mut self, song: &Song, track: &str, slot: &str, param: &str) -> Option<AutoMode> {
        let target = crate::lanes::values::fx_target(slot, param);
        if !self.rec.recording(track, &target) { return None; }
        let tick = self.auto_ticks(song);
        self.rec.release(track, &target, tick);
        Some(self.auto_mode(track))
    }
    fn auto_move(&mut self, song: &Song, id: &str, target: &str, v: f64) -> bool {
        let mode = self.auto_mode(id);
        if !mode.records() || !self.transport.playing || !crate::lanes::ops::reads(song, id, target) { return false; }
        let ppq_ms = song.bpm.max(1.0) / 60.0 * PPQ / 1000.0;
        self.rec.return_ticks = 100.0 * ppq_ms;
        self.rec.min_ticks = 10.0 * ppq_ms;
        let base = crate::lanes::ops::static_value(song, id, target);
        let tick = self.auto_ticks(song);
        self.main_node = song.main.as_ref().map(|m| m.id.clone());
        self.rec.r#move(id, target, mode, tick, v, base);
        true
    }
    /// The control was let go. Some(mode) when a pass was open: Touch writes now (flush), Latch goes on until Stop and
    /// keeps its live value; the caller then writes no static value.
    pub fn auto_drop(&mut self, song: &Song, key: &str) -> Option<AutoMode> {
        let (id, target) = Self::auto_lane_of(song, key)?;
        if !self.rec.recording(id, target) { return None; }
        let tick = self.auto_ticks(song);
        self.rec.release(id, target, tick);
        Some(self.auto_mode(id))
    }

    /// Each frame while playing: held controls and latched passes write on, a loop wrap ends a pass.
    pub fn auto_tick(&mut self, song: &Song, cx: &mut Context<Self>) {
        // A lane switched to Off (or no longer reading) ends its pass, so a Latch pass stops writing there.
        let off: Vec<_> = self.rec.open().into_iter().filter(|(n, t)| !crate::lanes::ops::reads(song, n, t)).collect();
        let latched: Vec<_> = off.into_iter().filter(|(n, t)| self.rec.end_lane(n, t)).collect();
        if !latched.is_empty() { self.clear_latched(latched, cx); }
        if self.transport.playing && self.rec.any() { let t = self.auto_ticks(song); self.rec.tick(t); }
    }
    /// Latched lanes let go: their live values go.
    fn clear_latched(&mut self, latched: Vec<(String, String)>, cx: &mut Context<Self>) {
        for (id, target) in latched {
            if target.starts_with("fx:") { continue; } // a plug-in knob keeps its last value; no live value of ours
            let id = if self.main_node.as_deref() == Some(id.as_str()) { MAIN_ID.to_string() } else { id };
            let key = if target == "pan" { format!("pan:{id}") } else { id };
            self.set_live(&key, None, cx);
        }
    }
    /// The root view calls this as the transport moves.
    pub fn set_transport(&mut self, t: Transport, cx: &mut Context<Self>) {
        let was = self.transport;
        self.transport = t;
        if was.playing && !t.playing {
            let latched = self.rec.latched();
            self.rec.stop();
            self.clear_latched(latched, cx);
        }
        if was.playing && !t.playing {
            self.launcher.stopped();
            cx.emit(MixEvent::Launch);
        } else if t.playing {
            let before = self.launcher.version;
            self.launcher.prune(t.pos);
            if self.launcher.version != before || self.launcher.needs_more(t.pos) { cx.emit(MixEvent::Launch); }
        }
        cx.notify();
    }
}

/// Writes the passes the recorder finished: one named Undo step each ("Record Automation"), replacing the lane's points
/// in the pass's range. The root view calls it after the transport moved and a drag ended.
pub fn flush_auto(mix: &Entity<Mix>, doc: &Entity<Doc>, cx: &mut gpui::App) {
    let done = mix.update(cx, |m, _| m.rec.take_done());
    for d in done {
        let song = doc.read(cx).song.clone();
        let e = d.edit(crate::lanes::ops::points(&song, &d.node, &d.target));
        crate::lanes::ops::commit(doc, &e, cx);
    }
}

pub fn track<'a>(song: &'a Song, id: &str) -> Option<&'a project::types::Track> {
    song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id)
}

/// Where a track plays now (None: Main), as the song's routes resolve it (a group's member plays into the group).
pub fn route_to(song: &Song, id: &str) -> Option<String> {
    song.routes.iter().find(|(t, _)| t == id).and_then(|(_, r)| r.to.clone())
}
/// Whether `from` may play into `to` without a loop (model.ts canRoute): never itself, a VCA, or a track that
/// already plays into `from`.
pub fn can_route(song: &Song, from: &str, to: &str) -> bool {
    let vca = |id: &str| track(song, id).is_some_and(|t| t.vca);
    if from == to || vca(from) || vca(to) { return false; }
    let mut x = Some(to.to_string());
    let mut k = 0;
    while let Some(cur) = x {
        if cur == from { return false; }
        if k > song.tracks.len() + song.returns.len() { break; }
        x = route_to(song, &cur);
        k += 1;
    }
    true
}

/// A track's mix group's tracks while the group is on, in track order (else just the track): what moves with it
/// (Pro Tools: volume relative, mute, solo, selection; not pan or Output).
pub fn linked(song: &Song, id: &str) -> Vec<String> {
    let g = track(song, id).and_then(|t| t.mix.clone()).and_then(|m| song.mix_groups.iter().find(|g| g.id == m && g.on));
    match g { Some(g) => project::edit::Editor::mix_members(song, &g.id), None => vec![id.to_string()] }
}
/// The tracks an edit on `id` goes to (main.tsx editTargets): every selected track when `id` is one of several
/// selected, else `id`; with `link`, each one's mix group too. `id` first.
pub fn targets(song: &Song, id: &str, selected: &[String], link: bool) -> Vec<String> {
    let base: Vec<String> = if selected.len() > 1 && selected.iter().any(|x| x == id) { selected.to_vec() } else { vec![id.to_string()] };
    let mut out = vec![id.to_string()];
    for x in &base {
        let more = if link { linked(song, x) } else { vec![x.clone()] };
        for m in more { if !out.contains(&m) { out.push(m); } }
    }
    out
}

/// Writes that go to the doc (shared): each one named undo step.
pub fn write_volume(doc: &Entity<Doc>, id: &str, db: f64, cx: &mut gpui::App) {
    let db = db.clamp(VOL_MIN, VOL_MAX);
    doc.update(cx, |d, cx| d.write("Volume", cx, |e| {
        if id == MAIN_ID { e.set_master_volume(db) } else { e.set_track(id, project::edit::TrackFields { volume_db: Some(db), ..Default::default() }) }
    }));
}
/// Several volumes in one step (a mix group's or the selection's faders, moved together).
pub fn write_volumes(doc: &Entity<Doc>, v: &[(String, f64)], cx: &mut gpui::App) {
    if v.len() == 1 { return write_volume(doc, &v[0].0, v[0].1, cx); }
    doc.update(cx, |d, cx| d.write("Volume", cx, |e| for (id, db) in v {
        let db = db.clamp(VOL_MIN, VOL_MAX);
        if id == MAIN_ID { e.set_master_volume(db) } else { e.set_track(id, project::edit::TrackFields { volume_db: Some(db), ..Default::default() }) }
    }));
}
pub fn write_pan(doc: &Entity<Doc>, id: &str, pan: f64, cx: &mut gpui::App) {
    let pan = (pan.clamp(-1.0, 1.0) * 100.0).round() / 100.0;
    doc.update(cx, |d, cx| d.write("Pan", cx, |e| e.set_track(id, project::edit::TrackFields { pan: Some(pan), ..Default::default() })));
}
pub fn write_mute(doc: &Entity<Doc>, ids: &[String], mute: bool, cx: &mut gpui::App) {
    let name = if mute { "Mute" } else { "Unmute" };
    doc.update(cx, |d, cx| d.write(name, cx, |e| for id in ids { e.set_track(id, project::edit::TrackFields { mute: Some(mute), ..Default::default() }) }));
}
pub fn write_send(doc: &Entity<Doc>, id: &str, ret: &str, db: f64, pre: bool, cx: &mut gpui::App) {
    doc.update(cx, |d, cx| d.write("Send", cx, |e| e.set_send(id, ret, db, pre)));
}
/// Output: None is Main.
pub fn write_output(doc: &Entity<Doc>, id: &str, to: Option<&str>, cx: &mut gpui::App) {
    doc.update(cx, |d, cx| d.write("Output", cx, |e| e.set_audio_to(id, to)));
}
/// Input: None, "mic" or another track.
pub fn write_input(doc: &Entity<Doc>, id: &str, from: Option<&str>, cx: &mut gpui::App) {
    doc.update(cx, |d, cx| d.write("Input", cx, |e| e.set_audio_from(id, from)));
}
/// The cued set after a press of S in Cue mode: `on` adds `id` (Cmd-click: `id` alone), off takes it away; `all`
/// (Option-click) puts every track on or clears them.
pub fn cue_toggle(set: &mut BTreeSet<String>, id: &str, on: bool, only: bool, all: Option<&[String]>) {
    match all {
        Some(ids) => { if on { set.extend(ids.iter().cloned()); } else { set.clear(); } }
        None if only => { let was_alone = set.len() == 1 && set.contains(id); set.clear(); if !was_alone { set.insert(id.to_string()); } }
        None => { if on { set.insert(id.to_string()); } else { set.remove(id); } }
    }
}

pub fn write_solo_safe(doc: &Entity<Doc>, id: &str, on: bool, cx: &mut gpui::App) {
    doc.update(cx, |d, cx| d.write(if on { "Solo Safe" } else { "Solo Safe Off" }, cx, |e| e.set_solo_safe(&[id.to_string()], on)));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mix_groups_link_and_folds_are_mine() {
        let doc = loro::LoroDoc::new();
        doc.get_map("meta").insert("bpm", 120).unwrap();
        doc.commit();
        let mut e = project::edit::Editor::new(doc, None, "t", project::edit::Env::real());
        let (a, b, c) = (e.add_track("A", None, None), e.add_track("B", None, None), e.add_track("C", None, None));
        let g = e.add_mix_group(&[a.clone(), b.clone()], "Mix 1").unwrap();
        let song = e.song();
        assert_eq!(linked(&song, &a), vec![a.clone(), b.clone()]);
        assert_eq!(targets(&song, &c, &[], true), vec![c.clone()]);
        assert_eq!(targets(&song, &b, &[b.clone(), c.clone()], true), vec![b.clone(), a.clone(), c.clone()]);
        assert_eq!(targets(&song, &b, &[b.clone(), c.clone()], false), vec![b.clone(), c.clone()]);
        e.set_mix_group(&g, None, Some(false));
        assert_eq!(linked(&e.song(), &a), vec![a.clone()]); // off: each on its own
        let grp = e.group_tracks(&[c.clone()], "G", true).unwrap();
        let song = e.song();
        let mut m = Mix::new();
        let ct = song.tracks.iter().find(|t| t.id == c).unwrap().clone();
        assert!(m.closed(&song, &grp) && m.hidden_in_group(&song, &ct)); // made closed
        m.folds.insert(grp.clone(), false);
        assert!(!m.hidden_in_group(&song, &ct));
    }
    #[test]
    fn a_window_knob_with_a_lane_records_while_playing_in_touch_and_without_one_it_doesnt() {
        let mut song = project::open_song(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda")).unwrap();
        song.tracks = vec![project::types::Track { id: "t".into(), ..Default::default() }];
        let target = crate::lanes::values::fx_target("k", "gain");
        let mut m = Mix::new();
        m.auto_modes.insert("t".into(), AutoMode::Touch);
        m.transport.playing = true;
        assert!(!m.auto_fx_drag(&song, "t", "k", "gain", 0.5), "no lane: nothing records");
        song.auto_lanes.push(project::types::AutoLane { node: "t".into(), target: target.clone(), read: true, pts: vec![], keyed: false, steps: None });
        for v in [0.2, 0.4, 0.6] { assert!(m.auto_fx_drag(&song, "t", "k", "gain", v)); }
        assert_eq!(m.auto_fx_drop(&song, "t", "k", "gain"), Some(AutoMode::Touch));
        let done = m.rec.take_done();
        assert_eq!(done.len(), 1);
        assert_eq!((done[0].node.as_str(), done[0].target.as_str()), ("t", target.as_str()));
        assert!(!done[0].pts.is_empty());
    }
    /// Cue (G1 of the cue options): a click adds the track, Cmd-click cues it alone (again: none), Option-click
    /// every track or none; the snapshot gets the cued tracks, the Cue volume, and nothing of it while none is cued.
    #[test]
    fn cue_clicks_cmd_cues_alone_and_the_snapshot_gets_the_set() {
        let mut set = BTreeSet::new();
        cue_toggle(&mut set, "a", true, false, None);
        cue_toggle(&mut set, "b", true, false, None);
        assert_eq!(set.iter().map(String::as_str).collect::<Vec<_>>(), ["a", "b"]);
        cue_toggle(&mut set, "c", true, true, None);
        assert_eq!(set.iter().map(String::as_str).collect::<Vec<_>>(), ["c"], "Cmd-click: c alone");
        cue_toggle(&mut set, "c", false, true, None);
        assert!(set.is_empty(), "Cmd-click on the only cued track takes it off");
        let all = ["a".to_string(), "b".to_string()];
        cue_toggle(&mut set, "a", true, false, Some(&all));
        assert_eq!(set.len(), 2);
        cue_toggle(&mut set, "a", false, false, Some(&all));
        assert!(set.is_empty());
        let mut m = Mix { cue: ["a".to_string()].into(), cue_db: -6.0, ..Mix::default() };
        let song = project::open_song(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda")).unwrap();
        let p = playback::Patch::of(&mut m, &song);
        assert_eq!((p.cue.clone(), p.cue_db), (vec!["a".to_string()], -6.0));
        assert!(p.solo.is_empty(), "cueing never solos: Main stays as it is");
    }
    #[test]
    fn routes_no_loops() {
        let doc = loro::LoroDoc::new();
        doc.get_map("meta").insert("bpm", 120).unwrap();
        doc.commit();
        let mut e = project::edit::Editor::new(doc, None, "t", project::edit::Env::real());
        let (a, b, c) = (e.add_track("A", None, None), e.add_track("B", None, None), e.add_track("C", None, None));
        e.set_audio_to(&a, Some(&b));
        let song = e.song();
        assert_eq!(route_to(&song, &a).as_deref(), Some(b.as_str()));
        assert!(can_route(&song, &c, &a));
        assert!(!can_route(&song, &b, &a)); // a already plays into b
        assert!(!can_route(&song, &a, &a));
    }
    #[test]
    fn a_vca_is_no_input_source_but_still_listed_as_an_output_row() {
        let doc = loro::LoroDoc::new();
        doc.get_map("meta").insert("bpm", 120).unwrap();
        doc.commit();
        let mut e = project::edit::Editor::new(doc, None, "t", project::edit::Env::real());
        let (a, b) = (e.add_track("A", None, None), e.add_track("B", None, None));
        let song = e.song();
        let mut song = (*song).clone();
        song.tracks.iter_mut().find(|t| t.id == b).unwrap().vca = true;
        assert!(io_tracks(&song, &a, true).iter().all(|t| t.0 != b), "not an Input");
        assert!(io_tracks(&song, &a, false).iter().any(|t| t.0 == b), "listed (greyed by can_route) as an Output");
    }
}

/// What a track's Output or Input drop-down says: Main or the track it plays into; None, Microphone, "In 1-2" or the
/// track it records from (the words of `io_menu`'s checked row).
pub fn io_word(song: &Song, id: &str, input: bool) -> String {
    let name_of = |to: &str| song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == to).map(|t| t.name.clone());
    if !input { return route_to(song, id).and_then(|to| name_of(&to)).unwrap_or_else(|| "Main".into()); }
    match track(song, id).and_then(|t| t.input.clone()) {
        None => "None".into(),
        Some(i) if i == "mic" => "Microphone".into(),
        Some(i) => match i.strip_prefix("hw:").and_then(|n| n.parse::<u32>().ok()) {
            Some(p) => format!("In {}-{}", p * 2 + 1, p * 2 + 2),
            None => name_of(&i).unwrap_or_else(|| "None".into()),
        },
    }
}

/// The tracks a track's Input or Output menu lists: every other track, but a VCA is no audio source, so it is not an Input.
pub fn io_tracks(song: &Song, id: &str, input: bool) -> Vec<(String, String)> {
    song.tracks.iter().chain(song.returns.iter()).filter(|t| t.id != id && !(input && t.vca)).map(|t| (t.id.clone(), t.name.clone())).collect()
}

/// A track's Input or Output as menu rows (web Routing.tsx; the track header's right-click Input and Output, in Pro Tools'
/// words): Input is None, Microphone, the interface's pairs ("hw:0" is In 1-2), then every other track; Output is Main,
/// then every other track a loop doesn't forbid (greyed out). Each pick is one named Undo step.
pub fn io_menu(song: &Song, id: &str, input: bool, pairs: u32, doc: &Entity<Doc>) -> Vec<crate::kit::menu::MenuItem> {
    use crate::kit::menu::MenuItem;
    let others = io_tracks(song, id, input);
    let mut items = vec![];
    if input {
        let now = track(song, id).and_then(|t| t.input.clone());
        let pick = |to: Option<String>| { let (doc, id) = (doc.clone(), id.to_string()); move |_: &mut gpui::Window, cx: &mut gpui::App| write_input(&doc, &id, to.as_deref(), cx) };
        items.push(MenuItem::new("None", pick(None)).checked(now.is_none()));
        items.push(MenuItem::new("Microphone", pick(Some("mic".into()))).checked(now.as_deref() == Some("mic")));
        let mut list: Vec<u32> = (0..pairs).collect();
        if let Some(p) = now.as_deref().and_then(|i| i.strip_prefix("hw:")).and_then(|n| n.parse::<u32>().ok()).filter(|p| *p < 16 && !list.contains(p)) {
            list.push(p);
        }
        for p in list {
            let v = format!("hw:{p}");
            let on = now.as_deref() == Some(v.as_str());
            items.push(MenuItem::new(format!("In {}-{}", p * 2 + 1, p * 2 + 2), pick(Some(v))).checked(on));
        }
        items.push(MenuItem::Divider);
        for (t, name) in others {
            let on = now.as_deref() == Some(t.as_str());
            items.push(MenuItem::new(name, pick(Some(t))).checked(on));
        }
    } else {
        let now = route_to(song, id);
        // The row was drawn from an earlier read of the project: it asks again before it writes, so a route that became a loop is refused.
        let pick = |to: Option<String>| { let (doc, id) = (doc.clone(), id.to_string()); move |_: &mut gpui::Window, cx: &mut gpui::App| {
            if to.as_deref().is_some_and(|t| !can_route(&doc.read(cx).song, &id, t)) { return; }
            write_output(&doc, &id, to.as_deref(), cx)
        } };
        items.push(MenuItem::new("Main", pick(None)).checked(now.is_none()));
        items.push(MenuItem::Divider);
        for (t, name) in others {
            let ok = can_route(song, id, &t);
            let on = now.as_deref() == Some(t.as_str());
            items.push(MenuItem::new(name, pick(Some(t))).checked(on).disabled(!ok));
        }
    }
    items
}
