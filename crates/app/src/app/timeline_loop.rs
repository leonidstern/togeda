//! Loop Playback (M5 of the native parity audit; web main.tsx `toggleLoop`, `loopSelection`, `setLoopEdge`, the play
//! strip's loop drag): this person's loop, kept per project in the editor's prefs and played by the engine
//! (`Live::set_loop`, bridge `nativeLoop`). L (Cmd+Shift+L) loops the selected time or turns the loop on and off, I
//! and O set its start and end at the insert line (the playhead while playing), and the play strip at the ruler's
//! foot drags its ends, moves it, or draws a new one; a click there plays from that place.
use super::{Timeline, RULER_H};
use crate::looping::{self, Grab, Loop};
use crate::ranges::{Insert, TimeRange};
use gpui::Context;
use project::PPQ;
use std::time::Instant;

/// A press in the play strip: what it took hold of, the loop then, when and where it began, and whether it moved.
pub struct LoopDrag { pub grab: Grab, pub loop0: Loop, pub at: Instant, pub x0: f32, pub moved: bool }

impl Timeline {
    /// A per-project prefs key (`prefs::project_key`: by the project's id, so a rename or a move keeps it).
    fn project_pref(&self, kind: &str, cx: &gpui::App) -> Option<String> {
        self.doc.as_ref().map(|d| { let e = &d.read(cx).edit; editor_core::prefs::project_key(kind, e.project_id(), &e.path) })
    }
    /// Reads one, an older build's key by the file's path too (moved to the id's key once read).
    fn project_pref_get(&self, kind: &str, cx: &gpui::App) -> Option<serde_json::Value> {
        self.doc.as_ref().and_then(|d| { let e = &d.read(cx).edit; editor_core::prefs::get_project(kind, e.project_id(), &e.path) })
    }
    fn loop_key(&self, cx: &gpui::App) -> Option<String> { self.project_pref("loop", cx) }
    /// The loop this person left in this project last time.
    pub(crate) fn load_loop(&mut self, cx: &mut Context<Self>) {
        let l = self.project_pref_get("loop", cx).and_then(|v| Loop::from_json(&v)).unwrap_or_default();
        self.set_loop(l, false, cx);
    }
    /// This person's view of this project last time (prefs `view:id:<id>`: scroll, zoom, scroll down, the playhead,
    /// Session View, the selected clips and track, the armed track; older builds and the old window's
    /// `daw.view.<project>` kept `view:<file>`, read once, editor_core::migrate).
    pub(crate) fn load_view(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.project_pref_get("view", cx) else { return };
        let f = |k: &str| v.get(k).and_then(|x| x.as_f64()).filter(|x| x.is_finite() && *x >= 0.0);
        if let Some(x) = f("x") { self.view.x_beats = x; }
        if let Some(y) = f("y") { self.view.y_px = y as f32; }
        if let Some(p) = f("ppb").filter(|p| *p > 0.0) { self.view.ppb = p; }
        if let Some(p) = f("playhead") { self.view.playhead = p; self.stopped_at = p; }
        self.open_in_session = v.get("session").and_then(|x| x.as_bool()).unwrap_or(false);
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let has_track = |id: &str| song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).any(|t| t.id == id);
        let clips: Vec<String> = v.get("clips").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).filter(|id| song.clips.iter().any(|c| c.id == *id)).map(str::to_string).collect()).unwrap_or_default();
        let track = v.get("track").and_then(|x| x.as_str()).filter(|id| has_track(id)).map(str::to_string);
        let armed = v.get("armed").and_then(|x| x.as_str()).filter(|id| song.tracks.iter().any(|t| t.id == *id)).map(str::to_string);
        if !clips.is_empty() { self.sel.replace(clips); self.share_sel(cx); }
        if track.is_some() { doc.update(cx, |d, cx| d.select_track(track, cx)); }
        if armed.is_some() { self.mix.update(cx, |m, cx| m.set_armed(armed, cx)); }
        // The selected time and the insert line, on tracks that are still there (a tab that slept comes back as it was).
        let on_track = |id: &serde_json::Value| id.as_str().filter(|id| has_track(id)).map(str::to_string);
        let range = v.get("range").and_then(|r| {
            let (s, e) = (r.get("s")?.as_f64()?, r.get("e")?.as_f64()?);
            let tracks: Vec<String> = r.get("tracks")?.as_array()?.iter().filter_map(on_track).collect();
            (s.is_finite() && e > s && !tracks.is_empty()).then_some(TimeRange { s, e, tracks })
        });
        let insert = v.get("insert").and_then(|i| Some(Insert { tick: i.get("tick")?.as_f64().filter(|t| t.is_finite() && *t >= 0.0)?, track: on_track(i.get("track")?)? }));
        // Play's start comes back only with the insert line that explains it (its track may be gone).
        self.play_from = if insert.is_some() { f("from") } else { None };
        if range.is_some() || insert.is_some() { self.set_marks(range, insert, cx); }
    }
    /// The view as it is kept (`load_view` reads it back).
    fn view_json(&self, cx: &gpui::App) -> serde_json::Value {
        let v = &self.view;
        let track = self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone());
        let armed = self.mix.read(cx).armed.clone();
        let range = self.range(cx).map(|r| serde_json::json!({ "s": r.s, "e": r.e, "tracks": r.tracks }));
        let insert = self.insert(cx).map(|i| serde_json::json!({ "tick": i.tick, "track": i.track }));
        serde_json::json!({ "x": v.x_beats, "y": v.y_px, "ppb": v.ppb, "playhead": v.playhead, "session": self.in_session,
            "clips": self.sel.ids(), "track": track, "armed": armed, "range": range, "insert": insert, "from": self.play_from })
    }
    /// Keeps the view now (the tab goes behind or closes, Togeda quits; the old page saved it on pagehide).
    pub(in crate::app) fn keep_view_now(&self, cx: &gpui::App) {
        if let Some(key) = self.project_pref("view", cx) { crate::prefs::set(&key, self.view_json(cx)); }
    }
    /// Keeps the view for the next open: at most every 1.5 s while it moves (10 s while playing, when it follows the
    /// playhead), and once more after it stops.
    pub(super) fn keep_view(&mut self, cx: &mut Context<Self>) {
        // Per file: the view last written, when, and whether a look-again is on its way.
        type Kept = std::collections::HashMap<String, ([u64; 5], Instant, bool)>;
        thread_local! { static KEPT: std::cell::RefCell<Kept> = Default::default(); }
        let Some(key) = self.project_pref("view", cx) else { return };
        let every = if self.want_playing { 10.0 } else { 1.5 };
        let v = &self.view;
        let at = v.playhead;
        let picks = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (self.in_session, self.sel.ids(), self.doc.as_ref().map(|d| d.read(cx).selected_track.clone()), self.mix.read(cx).armed.clone()).hash(&mut h);
            // The selected time and the insert line are kept too.
            let marks = (self.range(cx).map(|r| (r.s.to_bits(), r.e.to_bits(), r.tracks)), self.insert(cx).map(|i| (i.tick.to_bits(), i.track)));
            marks.hash(&mut h);
            self.play_from.map(f64::to_bits).hash(&mut h);
            h.finish()
        };
        let now = [v.x_beats.to_bits(), (v.y_px as f64).to_bits(), v.ppb.to_bits(), at.to_bits(), picks];
        // 0: nothing to do, 1: write now, 2: too soon, look again once the 1.5 s are up (so the last move is kept too).
        let due = KEPT.with(|k| {
            let mut k = k.borrow_mut();
            let e = k.entry(key.clone()).or_insert((now, Instant::now(), false));
            if e.0 == now { return 0; }
            if e.1.elapsed().as_secs_f64() >= every { *e = (now, Instant::now(), false); return 1; }
            if e.2 { return 0; }
            e.2 = true;
            2
        });
        if due == 1 {
            crate::prefs::set(&key, self.view_json(cx));
        } else if due == 2 {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_secs_f64(every + 0.1)).await;
                KEPT.with(|k| if let Some(e) = k.borrow_mut().get_mut(&key) { e.2 = false; });
                let _ = this.update(cx, |_, cx| cx.notify());
            }).detach();
        }
    }
    /// The loop the engine plays: the person's, except that it waits while a launched clip plays (clips keep their
    /// own loops; main.tsx `applyLoop`, Leo 2026-11-30).
    fn heard_loop(&self, cx: &Context<Self>) -> Loop {
        let l = self.looped;
        if l.on && self.mix.read(cx).launcher.playing() { Loop { on: false, ..l } } else { l }
    }
    /// Every frame: a launch starting or ending turns the arrangement loop off or on again in the app.
    pub(super) fn loop_wait(&mut self, cx: &mut Context<Self>) {
        if self.process.as_ref().is_some_and(|p| p.preview.is_some()) { return; } // Render with Plug-in's Preview loops its own
        let sent = self.loop_sent.unwrap_or(self.looped); // (opening sends the person's loop as it is)
        let want = self.heard_loop(cx);
        if want != sent && let Some(live) = self.live() {
            if live.set_loop(want).is_ok() { self.loop_sent = Some(want); }
        }
    }
    /// Every frame: a jump made while playing moves the launched clips with it (song frames).
    pub(super) fn launch_follow(&mut self, cx: &mut Context<Self>) {
        let Some((from, to)) = self.launch_jump.take() else { return };
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let frame = |b: f64| song.tempo.as_ref().map_or(b * 60.0 / song.bpm.max(1.0) * song.rate, |m| m.frame_at(b * PPQ));
        let (f, t) = (frame(from), frame(to));
        self.mix.update(cx, |m, cx| m.jump(f, t, cx));
    }
    /// The loop changed: drawn, heard, and (when `keep`) remembered.
    pub(in crate::app) fn set_loop(&mut self, l: Loop, keep: bool, cx: &mut Context<Self>) {
        self.looped = l;
        *self.shared.looped.lock().unwrap() = l;
        let want = self.heard_loop(cx);
        if let Some(live) = self.live() {
            match live.set_loop(want) {
                Ok(()) => self.loop_sent = Some(want),
                Err(e) => self.status(format!("Loop not sent: {e}")),
            }
        }
        if keep { if let Some(k) = self.loop_key(cx) { crate::prefs::set(&k, l.to_json()); } }
        cx.notify();
    }
    /// Listen on an agent's card: the bars it changed (ticks) loop and play from their start.
    pub(in crate::app) fn listen_bars(&mut self, s: f64, e: f64, cx: &mut Context<Self>) {
        let (s, e) = (s / PPQ, e / PPQ);
        self.set_loop(Loop { on: true, s, e }, false, cx);
        self.show(s);
        self.play_from = None;
        self.stopped_at = s;
        self.view.playhead = s;
        if self.want_playing {
            if let Some(l) = self.live() { let _ = l.play_from(s); }
        } else {
            self.toggle_play();
        }
        cx.notify();
    }
    /// A window opened from another (a clean copy Put Online made): the same playhead, view and loop, playing if it played.
    pub(in crate::app) fn apply_spot(&mut self, s: &editor_core::spot::Spot, cx: &mut Context<Self>) {
        self.view.x_beats = s.x_beats;
        self.view.y_px = s.y_px as f32;
        self.view.ppb = s.ppb;
        self.view.playhead = s.playhead;
        self.stopped_at = s.playhead;
        // The other window's place wins over this project's saved insert line and Play start.
        self.set_marks(None, None, cx);
        self.play_from = None;
        if let Some(l) = Loop::from_json(&s.looped) { self.set_loop(l, true, cx); }
        self.autoplay = s.playing;
    }
    /// L: the selected time becomes the loop (again: off), else the loop goes on or off.
    pub(super) fn loop_selection(&mut self, cx: &mut Context<Self>) {
        let l = match self.range(cx) {
            Some(r) => self.looped.selection(r.s / PPQ, r.e / PPQ),
            None => self.looped.toggle(self.position(), self.bar_beats()),
        };
        self.set_loop(l, true, cx);
    }
    /// I and O: at the insert line while stopped, the playhead while playing.
    pub(super) fn loop_edge(&mut self, start: bool, cx: &mut Context<Self>) {
        let at = if self.want_playing { self.view.playhead } else { self.insert(cx).map(|i| i.tick / PPQ).unwrap_or_else(|| self.position()) };
        let at = self.loop_snap(at, cx); // on the grid drawn, as a drag lands (Leo 2026-12-08)
        if let Some(l) = self.looped.edge(start, at, self.bar_beats()) { self.set_loop(l, true, cx); }
    }
    /// A press at `x` (canvas) in the play strip.
    /// `beat` on the grid's nearest drawn line (`grid::snap_in`: counted from each bar line, as the lanes draw it).
    pub(super) fn loop_snap(&self, beat: f64, cx: &gpui::App) -> f64 { crate::grid::snap_in(&self.song_bars(cx), beat.max(0.0), self.grid_step()).max(0.0) }
    /// The project's bars (its signature changes), or 4/4 without a song.
    pub(super) fn song_bars(&self, cx: &gpui::App) -> crate::ruler::Bars {
        match self.song_now(cx).as_ref().and_then(|s| s.tempo.as_ref()) { Some(m) => crate::ruler::Bars::of_map(m), None => crate::ruler::Bars::steady(super::BEATS_PER_BAR) }
    }
    pub(super) fn loop_down(&mut self, x: f32, cx: &gpui::App) {
        let lx = self.view.lanes_x();
        let beat = (self.view.x_beats + (x - lx) as f64 / self.view.ppb).max(0.0);
        let snapped = self.loop_snap(beat, cx);
        let (xb, ppb) = (self.view.x_beats, self.view.ppb);
        let grab = looping::grab(self.looped, x, beat, snapped, |b| lx + ((b - xb) * ppb) as f32);
        self.loop_drag = Some(LoopDrag { grab, loop0: self.looped, at: Instant::now(), x0: x, moved: false });
    }
    pub(super) fn loop_move(&mut self, x: f32, cx: &mut Context<Self>) {
        if self.loop_drag.is_none() { return; }
        let (bars, step) = (self.song_bars(cx), self.grid_step());
        let snap = move |b: f64| crate::grid::snap_in(&bars, b, step);
        let Some(d) = self.loop_drag.as_mut() else { return };
        // A new loop waits for a hold or a real move, so a quick click still plays from there.
        if matches!(d.grab, Grab::New { .. }) && !d.moved && (x - d.x0).abs() < 3.0 && d.at.elapsed().as_millis() < looping::HOLD_MS { return; }
        let beat = self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb;
        let (grab, loop0) = (d.grab, d.loop0);
        if let Some(l) = looping::drag(loop0, grab, beat, snap) {
            d.moved = true;
            self.set_loop(l, false, cx);
        }
    }
    /// The press ends: a drag keeps its loop, a click plays from there (or moves the playhead while stopped).
    pub(super) fn loop_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.loop_drag.take() else { return };
        if d.moved { let l = self.looped; self.set_loop(l, true, cx); return; }
        // With Live's keys a click on the brace picks it and selects its time, as Live's (the arrows then move it).
        if matches!(d.grab, Grab::Move { .. }) && crate::commands::KeySet::saved() == crate::commands::KeySet::Live {
            self.select_loop_contents(cx);
            self.brace_picked = true;
            self.status("Loop picked: ← → move it a grid step, ↑ ↓ by its length, Cmd+↑ ↓ double or halve it, Cmd+→ ← lengthen or shorten it");
            return;
        }
        let beat = (self.view.x_beats + (d.x0 - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0);
        let at = self.loop_snap(beat, cx);
        self.relocate(at);
        if !self.want_playing { self.toggle_play(); }
    }
    /// Select Loop Contents (Live's Cmd+Shift+L, or a click on the brace with Live's keys): the loop's time on every track.
    pub(super) fn select_loop_contents(&mut self, cx: &mut Context<Self>) {
        if !self.looped.has() { return self.status("Select Loop Contents: there's no loop yet"); }
        let r = crate::ranges::TimeRange { s: self.looped.s * PPQ, e: self.looped.e * PPQ, tracks: self.rows() };
        let Some(doc) = self.doc.clone() else { return };
        let picked = crate::ranges::clips_in(&doc.read(cx).song, &r);
        self.sel.replace(picked);
        self.share_sel(cx);
        self.play_from = Some(self.looped.s);
        self.set_marks(Some(r), None, cx);
    }
    /// A picked brace's arrows (Live): ← → a grid step, ↑ ↓ its own length (↑ later). True when the brace took the key.
    pub(super) fn brace_arrow(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) -> bool {
        if !self.brace_picked || !self.looped.has() { return false; }
        let by = dx as f64 * self.grid_or_auto() - dy as f64 * (self.looped.e - self.looped.s);
        let l = self.looped.moved(by);
        self.set_loop(l, true, cx);
        self.select_loop_contents(cx);
        true
    }
    /// Double Loop, Halve Loop, Lengthen Loop, Shorten Loop (Live's Cmd+arrows): the start stays.
    pub(super) fn resize_loop(&mut self, what: LoopSize, cx: &mut Context<Self>) {
        let step = self.grid_or_auto();
        let len = |n: f64| match what { LoopSize::Double => n * 2.0, LoopSize::Halve => n / 2.0, LoopSize::Longer => n + step, LoopSize::Shorter => n - step };
        let Some(l) = self.looped.resized(len, step.min(self.looped.e - self.looped.s)) else { return self.status("There's no loop yet: L or I and O make one") };
        self.set_loop(l, true, cx);
        if self.brace_picked { self.select_loop_contents(cx); }
    }
    /// Live's Option+→ / ←: the insert line to the next or previous clip edge or section on the selected tracks (all
    /// tracks when none is selected), starting from the insert line, else where Play starts.
    pub(super) fn insert_to_edge(&mut self, dir: i32, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let d = doc.read(cx);
        let rows = self.rows();
        let picked = d.selected_tracks();
        let tracks: Vec<String> = if picked.is_empty() { rows.clone() } else { picked };
        let from = d.insert.as_ref().map(|i| i.tick / PPQ).unwrap_or_else(|| self.position());
        let track = d.insert.as_ref().map(|i| i.track.clone()).or_else(|| tracks.first().cloned());
        let mut stops: Vec<f64> = d.song.markers.iter().map(|m| m.tick / PPQ).collect();
        stops.push(0.0);
        for t in self.data.project.tracks.iter().filter(|t| tracks.contains(&t.id)) {
            for c in &t.clips { stops.push(c.start_beats); stops.push(c.start_beats + c.len_beats); }
        }
        let (Some(at), Some(track)) = (looping::next_stop(&stops, from, dir), track) else { return self.status(if dir > 0 { "No clip edge after the insert line" } else { "No clip edge before the insert line" }) };
        self.play_from = Some(at);
        self.set_marks(None, Some(crate::ranges::Insert { tick: at * PPQ, track }), cx);
        self.show(at);
        cx.notify();
    }
    /// On the loop brace itself (its ends or body in the strip), not the strip beside it.
    pub(super) fn on_brace(&self, x: f32, y: f32) -> bool {
        if !self.looped.has() || !self.in_play_strip(x, y) { return false; }
        let (lx, xb, ppb) = (self.view.lanes_x(), self.view.x_beats, self.view.ppb);
        let beat = (xb + (x - lx) as f64 / ppb).max(0.0);
        !matches!(looping::grab(self.looped, x, beat, beat, |b| lx + ((b - xb) * ppb) as f32), Grab::New { .. })
    }
    /// The loop's part of the bar row: its foot, where the brace lies as a thin strip under the bar numbers (Leo
    /// 2026-12-03, "loop slightly below", "smaller and filled"). Its ends and body drag there, and a drag on it where
    /// there is no brace draws a new loop; the numbers above it are the playhead's.
    pub(super) fn in_play_strip(&self, x: f32, y: f32) -> bool {
        let (lx, xb, ppb) = (self.view.lanes_x(), self.view.x_beats, self.view.ppb);
        let x_of = |b: f64| lx + ((b - xb) * ppb) as f32;
        let brace = self.looped.has().then(|| (x_of(self.looped.s), x_of(self.looped.e)));
        x >= lx && looping::in_strip(RULER_H - y, x, brace)
    }
}


/// How Live's Cmd+arrows size the loop.
#[derive(Clone, Copy)]
pub(super) enum LoopSize { Double, Halve, Longer, Shorter }
