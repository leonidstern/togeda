//! Moving around with the mouse and the matching commands (web main.tsx pointerdown "zoom" and "pan", `waveZoomBy`,
//! `rangeFlag`, `toggleStopReturn`): the bar numbers zoom and scroll on a drag (Live) and fit on a double-click, the
//! hand (Space-drag, middle button, Cmd+Option-drag) grabs the view, Waveform Zoom draws the waves taller, the
//! selection's flags on the ruler move its ends, Stop Returns to Play Start (Control+N), and snap targets.
//! The numbers are in editor_core (`navgrab`); this is the window's side.
use super::{Timeline, MIN_PPB};
use crate::looping::MARKERS_H;
use crate::nav::Zoom;
use crate::navgrab::{self, Flag, Grab, RulerDrag};
use gpui::{Context, Modifiers};
use project::PPQ;

/// What the mouse navigation keeps while a press is held, and this person's Stop Returns choice.
pub struct Nav {
    /// A press on the bar numbers (it zooms and scrolls if it moves, else it is a click).
    pub ruler: Option<(RulerDrag, f64)>,
    /// The hand: the view grabbed at a point.
    pub grab: Option<Grab>,
    /// Space is held: the hand is ready (the value says a drag used it, so letting go doesn't play).
    pub space: Option<bool>,
    /// Stop Returns to Play Start (per person, off to start), and where play last started (beats).
    pub stop_returns: bool,
    pub play_start: Option<f64>,
    /// The playhead's triangle is held: the playhead follows the pointer.
    pub head: bool,
}

impl Nav {
    pub fn load() -> Nav {
        Nav { ruler: None, grab: None, space: None, stop_returns: crate::prefs::get_bool("stopReturn").unwrap_or(false), play_start: None, head: false }
    }
}

impl Timeline {
    // ---------- The bar numbers ----------

    /// A press on the bar numbers (canvas x, y): a flag of the selected time takes it, else it starts the zoom drag.
    /// A double-click fits the project.
    pub(super) fn ruler_down(&mut self, x: f32, y: f32, shift: bool, clicks: usize, cx: &mut Context<Self>) {
        if clicks >= 2 { self.tb.nav.ruler = None; self.fit_project_in_window(cx); return; }
        if self.mark_down(x, y, shift, cx) { return; }
        let beat = self.beat_at(x).max(0.0);
        self.tb.nav.ruler = Some((RulerDrag::new(x - self.view.lanes_x(), y, beat, Zoom { x_beats: self.view.x_beats, ppb: self.view.ppb }), beat));
    }
    pub(super) fn ruler_move(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let max = crate::samples::max_ppb(self.data.project.bpm);
        let Some((d, _)) = self.tb.nav.ruler.as_mut() else { return };
        let first = !d.moved;
        let from = d.from;
        let Some(z) = d.step(x - self.view.lanes_x(), y, MIN_PPB, max) else { return };
        if first { self.tb.hist.note(from); }
        self.view.ppb = z.ppb;
        self.view.x_beats = z.x_beats;
        cx.notify();
    }
    /// A press that never moved is a click: Live's scrub area (Leo 2026-12-10, issue #831, "Bar numbers act like
    /// Live's"): stopped, play starts there; playing, playback jumps there on the next Launch Quantize step.
    pub(super) fn ruler_up(&mut self, cx: &mut Context<Self>) {
        self.tb.nav.head = false;
        let Some((d, beat)) = self.tb.nav.ruler.take() else { return };
        if !d.moved { self.scrub(beat, cx); }
        cx.notify();
    }
    /// Play from `beat`, or (playing) jump there at the next Launch Quantize step, landing on that step's place.
    pub(super) fn scrub(&mut self, beat: f64, cx: &mut Context<Self>) {
        if !self.want_playing {
            self.relocate(beat);
            self.toggle_play();
            return;
        }
        let lq = self.doc.as_ref().map(|d| d.read(cx).song.session.launch_q.clone()).unwrap_or_default();
        let q = crate::looping::launch_q_beats(&lq, self.bar_beats());
        match crate::looping::scrub_jump(self.view.playhead, beat, q) {
            None => self.relocate(beat),
            Some((at, to)) => self.scrub_at = Some((at, to, self.view.playhead)),
        }
    }
    /// Every frame: a waiting scrub jump goes once the playhead reaches its step.
    pub(super) fn scrub_due(&mut self) {
        let Some((at, to, from)) = self.scrub_at else { return };
        if !self.want_playing { self.scrub_at = None; return; }
        let now = self.view.playhead;
        if now + 1e-6 >= at || now + 1e-6 < from { self.scrub_at = None; self.relocate(to); }
    }

    /// The playhead's triangle held and moved: the playhead follows the pointer, on the grid.
    pub(super) fn head_move(&mut self, x: f32, cx: &mut Context<Self>) {
        let beat = self.snap_beat(self.beat_at(x).max(0.0), false);
        if beat == self.view.playhead { return; } // the same grid place: no relocate (playing, each is a new play)
        self.relocate(beat);
        cx.notify();
    }

    // ---------- The hand ----------

    /// Space held with the timeline focused readies the hand. GPUI runs key bindings before key listeners, so this
    /// takes Space ahead of Play or Stop; letting go without a drag plays or stops (the timeline's key-up).
    pub(crate) fn space_hand(cx: &mut Context<Self>) -> gpui::Subscription {
        let me = cx.entity().downgrade();
        cx.intercept_keystrokes(move |ev, window, cx| {
            let k = &ev.keystroke;
            if k.key != "space" || k.modifiers.modified() { return; }
            let Some(t) = me.upgrade() else { return };
            let ours = t.update(cx, |this, cx| {
                let ours = window.focused(cx).as_ref() == Some(&this.focus);
                if !ours { this.tb.nav.space = None; } // the keyboard went elsewhere: its key-up won't come here
                if ours && this.tb.nav.space.is_none() {
                    this.tb.nav.space = Some(false);
                    if this.cursor != gpui::CursorStyle::OpenHand { this.cursor = gpui::CursorStyle::OpenHand; cx.notify(); } // the hand shows at once
                }
                ours
            });
            if ours { cx.stop_propagation(); }
        })
    }

    /// Space is held, or Cmd+Option: a left press grabs the view.
    pub(super) fn hand_ready(&self, m: &Modifiers) -> bool { self.tb.nav.space.is_some() || (m.alt && (m.platform || m.control)) }
    pub(super) fn grab_down(&mut self, x: f32, y: f32) {
        if let Some(used) = self.tb.nav.space.as_mut() { *used = true; }
        self.tb.nav.grab = Some(Grab::new(x, y, self.view.x_beats, self.view.y_px));
    }
    pub(super) fn grab_move(&mut self, x: f32, y: f32, ch: f32, cx: &mut Context<Self>) {
        let Some(g) = self.tb.nav.grab else { return };
        let (xb, yp) = g.step(x, y, self.view.ppb);
        self.view.x_beats = xb;
        self.view.y_px = yp;
        self.clamp(ch);
        cx.notify();
    }
    pub(super) fn grab_up(&mut self) { self.tb.nav.grab = None; }

    // ---------- Waveform Zoom ----------

    pub(super) fn wave_zoom_by(&mut self, f: f32, cx: &mut Context<Self>) {
        let z = navgrab::wave_by(navgrab::wave_zoom(), f);
        navgrab::set_wave_zoom(z);
        self.status(navgrab::wave_words(z));
        cx.notify();
    }

    // ---------- Stop Returns to Play Start ----------

    pub(super) fn stop_returns_toggle(&mut self, cx: &mut Context<Self>) {
        self.tb.nav.stop_returns = !self.tb.nav.stop_returns;
        crate::prefs::set("stopReturn", self.tb.nav.stop_returns.into());
        self.status(if self.tb.nav.stop_returns { "Stop now returns the playhead to where play started." } else { "Stop now leaves the playhead where it stopped." });
        self.sync_menus(cx);
        cx.notify();
    }
    /// Where Stop leaves the playhead (`heard` is where it stopped).
    pub(super) fn stop_spot(&self, heard: f64) -> f64 { navgrab::stop_place(self.tb.nav.stop_returns, self.tb.nav.play_start, heard) }

    // ---------- The selection's flags ----------

    fn flag_x(&self, tick: f64) -> f32 { self.view.lanes_x() + ((tick / PPQ - self.view.x_beats) * self.view.ppb) as f32 }
    /// The mark at the top of the bar numbers under (x, y): a flag of the selected time or the playhead's triangle, each
    /// taking presses over `hit::HIT` (Leo 2026-12-04, hit size), the nearest winning.
    pub(super) fn ruler_mark_at(&self, x: f32, y: f32, cx: &gpui::App) -> Option<navgrab::RulerMark> {
        let range = self.range(cx).map(|r| (self.flag_x(r.s), self.flag_x(r.e)));
        // While playing the triangle isn't taken (#851): a press there is a scrub click like anywhere on the row (the
        // triangle sits right where a click started play), and a held triangle relocated, a new play, at every move.
        let head = if self.want_playing { f32::INFINITY } else { self.flag_x(self.view.playhead * PPQ).round() };
        navgrab::ruler_mark(x, y, MARKERS_H, range, head)
    }
    /// The info bar's words for a mark at the top of the bar numbers.
    pub(super) fn ruler_mark_words(&self, x: f32, y: f32, cx: &gpui::App) -> Option<String> {
        Some(match self.ruler_mark_at(x, y, cx)? {
            navgrab::RulerMark::Flag(Flag::Start) => "Start of the selected time: drag to move it · Shift: off the grid".to_string(),
            navgrab::RulerMark::Flag(Flag::End) => "End of the selected time: drag to move it · Shift: off the grid".to_string(),
            navgrab::RulerMark::Playhead => "Playhead: drag to move it".to_string(),
        })
    }
    /// A press on the playhead's triangle (it follows the pointer) or on a flag at the top of the bar numbers (that end
    /// of the selected time follows the pointer).
    fn mark_down(&mut self, x: f32, y: f32, shift: bool, cx: &mut Context<Self>) -> bool {
        let f = match self.ruler_mark_at(x, y, cx) {
            Some(navgrab::RulerMark::Flag(f)) => f,
            Some(navgrab::RulerMark::Playhead) => { self.tb.nav.head = true; return true; }
            None => return false,
        };
        let Some(r) = self.range(cx) else { return false };
        let rows = self.rows();
        let at = |t: &String| rows.iter().position(|x| x == t);
        let a = r.tracks.iter().filter_map(at).min().unwrap_or(0);
        let b = r.tracks.iter().filter_map(at).max().unwrap_or(a);
        let far = if f == Flag::Start { r.e } else { r.s } / PPQ;
        self.range_drag = Some(super::timeline_edit::RangeDrag { beat0: far, row0: a, x0: x, y0: y, moved: true, free: shift, keep: Some((a, b)) });
        true
    }

    // ---------- Snap targets ----------

    /// What an edge snaps to besides the picture's cut marks, with Snap on: the other clips' starts and ends, the
    /// sections, the loop's ends and the playhead near the view (Ardour's snap targets; Shift turns them off).
    pub(super) fn snap_marks(&self, skip: &[String], cx: &gpui::App) -> Vec<f64> {
        let reach = crate::edit::MARK_PX as f64 / self.view.ppb;
        let span = (self.area.get().2 - self.view.lanes_x()).max(0.0) as f64 / self.view.ppb;
        let (lo, hi) = (self.view.x_beats - reach, self.view.x_beats + span + reach);
        let sections: Vec<f64> = self.doc.as_ref().map(|d| d.read(cx).song.markers.iter().map(|m| m.tick / PPQ).collect()).unwrap_or_default();
        let clips = self.data.project.tracks.iter().flat_map(|t| t.clips.iter().map(|c| (c.id.as_str(), c.start_beats, c.start_beats + c.len_beats)));
        let looped = self.looped.has().then_some((self.looped.s, self.looped.e));
        navgrab::targets(clips, skip, &sections, looped, self.view.playhead, lo, hi)
    }
}

// ---------- Keys that move around (K1, K5, K6: web main.tsx selectTrackBy, fitTracks, centerPlayhead) ----------

impl Timeline {
    /// ↑ and ↓: the track above or below the selected one is selected and shown (none selected: the first).
    pub(super) fn select_track_by(&mut self, dir: i32, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let cur = doc.read(cx).selected_track.clone();
        let Some(to) = editor_core::keynav::track_step(&self.rows(), cur.as_deref(), dir) else { return };
        doc.update(cx, |d, cx| d.select_track(Some(to.clone()), cx));
        if let Some(ti) = self.data.project.tracks.iter().position(|t| t.id == to) { self.reveal_row(ti); }
        cx.notify();
    }
    /// Scrolls a track's row into view only when it is out of view: the list doesn't jump for one already on screen.
    pub(in crate::app) fn reveal_row(&mut self, ti: usize) {
        let (_, _, _, ch) = self.area.get();
        let room = (ch - self.view.top()).max(0.0);
        let (top, h) = (self.data.rows.top(ti), self.data.rows.track_h_of(ti));
        if top < self.view.y_px { self.view.y_px = top; } else if top + h > self.view.y_px + room { self.view.y_px = (top + h - room).max(0.0); }
    }

    /// Fit Tracks in Window (H): every track's height so they all fit in the window, from the top.
    pub(super) fn fit_tracks(&mut self, cx: &mut Context<Self>) {
        let n = self.data.project.tracks.len();
        let used: f32 = (0..n).map(|i| self.data.rows.track_h_of(i)).sum();
        let (_, _, _, ch) = self.area.get();
        let Some(f) = editor_core::keynav::fit_tracks_factor(ch - self.view.top(), self.total_h(), used) else { return };
        for (i, t) in self.data.project.tracks.clone().iter().enumerate() {
            crate::track_layout::set_heights(std::slice::from_ref(&t.id), Some(self.data.rows.track_h_of(i) * f), false);
        }
        crate::track_layout::set_heights(&[], None, true);
        self.relayout(cx);
        self.view.y_px = 0.0;
        cx.notify();
    }

    /// Center Playhead (Option+C): the playhead to the middle of the view.
    pub(super) fn center_playhead(&mut self, cx: &mut Context<Self>) {
        let span = (self.area.get().2 - self.view.lanes_x()).max(1.0) as f64 / self.view.ppb;
        self.view.x_beats = crate::nav::centered(span, self.position());
        cx.notify();
    }

    /// Shift+, and Shift+.: with a picture, the selected clips a frame back or on (one step), else the playhead.
    pub(super) fn frame_step(&mut self, dir: f64, cx: &mut Context<Self>) {
        let Some(f) = self.facts(cx) else { return self.status("Move One Frame needs a picture: Import Video… adds one") };
        let song = f.song.clone();
        let step = |beat: f64| crate::picture_mount::beat_of_secs(&song, editor_core::keynav::frame_step(crate::picture_mount::secs_of_beat(&song, beat), f.at, f.rate.fps, dir));
        let ids = self.sel.ids().to_vec();
        if ids.is_empty() {
            let to = step(self.position());
            self.relocate(to);
            return cx.notify();
        }
        let (ids, locked) = editor_core::clipverbs::movable(&song, &ids);
        if locked > 0 { self.status(editor_core::clipverbs::locked_words(locked)); }
        let first = song.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| c.span.s / PPQ).fold(f64::INFINITY, f64::min);
        if ids.is_empty() || !first.is_finite() { return; }
        let d = step(first) - first;
        if d.abs() < 1e-9 { return; } // the first clip is at the project's start
        self.edit(if dir < 0.0 { "Move Left One Frame" } else { "Move Right One Frame" }, cx, |e| e.move_clips(&ids, d, 0, false));
        cx.notify();
    }
}
