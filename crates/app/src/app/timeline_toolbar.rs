//! The toolbar as the web's was (Leo 2026-10-28: transport, loop and displays centered; name, Snap, Nudge left; one
//! icon strip right) and what its controls drive: Snap and the grid, the Nudge amount, typed Position, Loop, tempo
//! and signature fields, and the navigation keys (zoom, fit, go to end, bars back and forward, Play Selection,
//! Follow Playback). The pure parts are in editor_core (`grid`, `nav`, `toolbar`); this is the window's side.
use super::shell::CHROME_W;
use super::{Timeline, ToolbarEvent, BEATS_PER_BAR, MIN_PPB, TOOLBAR_H};
use crate::commands;
use crate::grid::{Grid, Nudge};
use crate::kit::field::{FieldEvent, TextField};
use crate::kit::icon::{self, Icon};
use crate::kit::{self, theme};
use crate::nav::{self, Zoom};
use crate::{edit, info, timefmt};
use gpui::{prelude::*, px, AnyElement, Context, Entity, Window};
use project::PPQ;

/// A toolbar display that types: a double-click (`kit::types_on`) turns it into a text field in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field { Position, Bpm, Sig, LoopStart, LoopLen }

/// What the toolbar and the navigation keys keep.
pub struct Tb {
    pub grid: Grid,
    pub nudge: Nudge,
    /// Follow Playback: the page turns when the playhead leaves the window. Off until the person turns it on (Leo
    /// 2026-12-08, "by default not follow"; prefs `followPlayback`, a new key so an old `follow` doesn't turn it on).
    pub follow: bool,
    /// The view (scroll, zoom) as Follow Playback last left it while playing; None until the first frame after Play.
    pub follow_at: Option<(f64, f64)>,
    /// Paused as in Live: the person scrolled or zoomed while playing, so the view stays theirs until Play again.
    pub follow_paused: bool,
    pub hist: nav::History,
    /// Zoom Toggle's way back.
    pub toggled: Option<Zoom>,
    pub edit: Option<(Field, Entity<TextField>)>,
    /// The open display's words' width when it opened (its field covers at least them: 10a).
    pub edit_w: f32,
    /// Play Selection: where the selected time starts and ends (beats), while it plays once.
    pub play_sel: Option<(f64, f64)>,
    /// The mouse's moving around, Stop Returns (timeline_nav.rs).
    pub nav: super::timeline_nav::Nav,
    /// The status line as last seen, and the message showing at the bottom (web Toast.tsx) with its number.
    pub seen: String,
    pub toast: Option<(String, u64)>,
    /// Toasts made so far (each timer clears only its own) and the message waiting behind an error's OK.
    pub toast_n: u64,
    pub toast_next: std::collections::VecDeque<String>,
    /// What is left of the showing message's 6 s (ms). It counts down only while nobody could be reading it held: not
    /// while the pointer is over it or the window is behind another app (UI SDK Toast's pause).
    pub toast_left: u32,
    pub toast_over: bool,
    pub toast_away: bool,
    /// Position in minutes and seconds instead of bars (Keypad =, per person; web `st.clock`).
    pub clock_time: bool,
    /// A value held by a press (a drag moves it, a click picks it) and the value picked for the arrows, with the focus
    /// it takes them by (timeline_value_drag.rs).
    pub vdrag: Option<super::timeline_value_drag::TbDrag>,
    pub picked: Option<(Field, super::timeline_value_drag::Bit)>,
    pub pick_focus: Option<gpui::FocusHandle>,
    pub pick_sub: bool,
}

impl Default for Tb { fn default() -> Tb { Tb::load() } }

/// Follow Playback's pref (this Mac, off when never set).
pub const FOLLOW_PREF: &str = "followPlayback";

impl Tb {
    /// This person's choices from last time (Snap and grid, Nudge, Follow Playback).
    pub fn load() -> Tb {
        Tb {
            grid: crate::prefs::get("snap").map(|v| Grid::from_json(&v)).unwrap_or_default(),
            nudge: crate::prefs::get("nudge").and_then(|v| v.as_str().and_then(Nudge::from_id)).unwrap_or_default(),
            follow: crate::prefs::get_bool(FOLLOW_PREF).unwrap_or(false),
            follow_at: None,
            follow_paused: false,
            hist: Default::default(),
            toggled: None,
            edit: None,
            edit_w: 0.0,
            play_sel: None,
            nav: super::timeline_nav::Nav::load(),
            seen: String::new(),
            toast: None,
            toast_n: 0,
            toast_next: Default::default(),
            toast_left: 0,
            toast_over: false,
            toast_away: false,
            clock_time: crate::prefs::get("clock").and_then(|v| v.as_str().map(|c| c == "time")).unwrap_or(false),
            vdrag: None,
            picked: None,
            pick_focus: None,
            pick_sub: false,
        }
    }
}


impl Timeline {
    // ---------- Snap, grid and Nudge ----------

    /// A bar in beats where the playhead is, by the project's signatures (3 in 3/4): the Bar grid, Nudge and L's loop.
    pub(super) fn bar_beats(&self) -> f64 { self.data.bars.len_at(self.position()) }
    /// The grid edits snap to, in beats: the chosen one, or a tick while Snap is off.
    pub(super) fn grid_step(&self) -> f64 { self.tb.grid.snap_step(self.view.ppb, self.bar_beats()) }
    /// The chosen grid in beats, or the zoom's own while Snap is off (for what needs real lines: Separate Clip on Grid, Nudge by Grid).
    pub(super) fn grid_or_auto(&self) -> f64 { self.tb.grid.drag_step(!self.tb.grid.on, self.view.ppb, self.bar_beats()).unwrap_or_else(|| edit::grid_step(self.view.ppb)) }
    /// What a drag snaps with: `cmd` held skips the grid with Snap on and brings it back with Snap off (Live).
    pub(super) fn drag_step(&self, cmd: bool) -> Option<f64> { self.tb.grid.drag_step(cmd, self.view.ppb, self.bar_beats()) }
    /// One Nudge in beats.
    pub(super) fn nudge_beats(&self) -> f64 { self.tb.nudge.beats(self.grid_or_auto(), self.data.project.bpm) }
    pub(super) fn set_grid(&mut self, g: Grid, cx: &mut Context<Self>) {
        self.tb.grid = g;
        crate::prefs::set("snap", g.to_json());
        self.status(if g.on { format!("Snap: grid {}", g.label()) } else { "Snap off".to_string() });
        cx.notify();
    }
    pub(super) fn snap_toggle(&mut self, cx: &mut Context<Self>) { let g = self.tb.grid.toggle_snap(); self.set_grid(g, cx) }
    pub(super) fn grid_narrower(&mut self, cx: &mut Context<Self>) { let g = self.tb.grid.narrower(); self.set_grid(g, cx) }
    pub(super) fn grid_wider(&mut self, cx: &mut Context<Self>) { let g = self.tb.grid.wider(); self.set_grid(g, cx) }
    pub(super) fn grid_triplet(&mut self, cx: &mut Context<Self>) { let g = self.tb.grid.toggle_triplet(); self.set_grid(g, cx) }
    pub(super) fn grid_adaptive(&mut self, cx: &mut Context<Self>) { let g = self.tb.grid.toggle_adaptive(); self.set_grid(g, cx) }
    fn set_nudge(&mut self, n: Nudge, cx: &mut Context<Self>) {
        self.tb.nudge = n;
        crate::prefs::set("nudge", n.id().into());
        cx.notify();
    }

    // ---------- Zoom, fit and following ----------

    pub(crate) fn lanes_width(&self) -> f64 { (self.area.get().2 - self.view.lanes_x() - self.cover_r.get()).max(1.0) as f64 }
    fn zoom_now(&self) -> Zoom { Zoom { x_beats: self.view.x_beats, ppb: self.view.ppb } }
    fn max_ppb(&self) -> f64 { crate::samples::max_ppb(self.data.project.bpm) }
    fn show_zoom(&mut self, z: Zoom, cx: &mut Context<Self>) {
        self.view.x_beats = z.x_beats;
        self.view.ppb = z.ppb.clamp(MIN_PPB, self.max_ppb());
        cx.notify();
    }
    fn end_of_project(&self) -> f64 {
        self.data.project.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.start_beats + c.len_beats).fold(0.0, f64::max)
    }
    /// = and -: round the playhead while it is in view, else round the middle of the view.
    pub(super) fn zoom_key(&mut self, factor: f64, cx: &mut Context<Self>) {
        let z = self.zoom_now();
        self.tb.hist.note(z);
        let n = self.key_zoom(factor);
        self.show_zoom(n, cx);
    }
    /// Where = (factor above 1) or - would take the view, without going there (the filmstrip reads those pictures
    /// ahead while idle).
    pub(super) fn key_zoom(&self, factor: f64) -> Zoom {
        let z = self.zoom_now();
        let span = self.lanes_width() / z.ppb;
        let p = self.position();
        let anchor = if (z.x_beats..=z.x_beats + span).contains(&p) { p } else { z.x_beats + span / 2.0 };
        let n = nav::zoom_at(z, nav::anchor_on_project(anchor, self.end_of_project()), factor, MIN_PPB, self.max_ppb());
        nav::limit(n, self.end_of_project(), self.lanes_width(), MIN_PPB, self.max_ppb())
    }
    pub(super) fn fit_project_in_window(&mut self, cx: &mut Context<Self>) {
        let z = self.zoom_now();
        self.tb.hist.note(z);
        let n = nav::fit(0.0, self.end_of_project().max(4.0 * BEATS_PER_BAR), self.lanes_width(), MIN_PPB, self.max_ppb());
        self.show_zoom(n, cx);
    }
    /// The selected time, else the selected clips: (start, end) in beats.
    fn selection_beats(&self, cx: &gpui::App) -> Option<(f64, f64)> {
        if let Some(r) = self.range(cx) { return Some((r.s / PPQ, r.e / PPQ)); }
        let clips = self.data.project.tracks.iter().flat_map(|t| t.clips.iter()).filter(|c| self.sel.ids().contains(&c.id));
        clips.fold(None, |a: Option<(f64, f64)>, c| Some(a.map_or((c.start_beats, c.start_beats + c.len_beats), |(s, e)| (s.min(c.start_beats), e.max(c.start_beats + c.len_beats)))))
    }
    /// Z: the selection fills the window. False (and a word) when nothing is selected.
    pub(super) fn zoom_to_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((s, e)) = self.selection_beats(cx) else { self.status("Zoom to Selection: select time or clips first"); return false };
        let z = self.zoom_now();
        self.tb.hist.note(z);
        let n = nav::fit(s, e, self.lanes_width(), MIN_PPB, self.max_ppb());
        self.show_zoom(n, cx);
        true
    }
    pub(super) fn zoom_back(&mut self, cx: &mut Context<Self>) {
        match self.tb.hist.back() {
            Some(z) => self.show_zoom(z, cx),
            None => self.status("No earlier zoom to go back to"),
        }
    }
    /// Zoom Toggle: to the selection, and back to where it was.
    pub(super) fn zoom_toggle(&mut self, cx: &mut Context<Self>) {
        if let Some(z) = self.tb.toggled.take() { self.show_zoom(z, cx); return; }
        let was = self.zoom_now();
        if self.zoom_to_selection(cx) { self.tb.toggled = Some(was); }
    }
    pub(super) fn follow_toggle(&mut self, cx: &mut Context<Self>) {
        self.tb.follow = !self.tb.follow;
        crate::prefs::set(FOLLOW_PREF, self.tb.follow.into());
        (self.tb.follow_at, self.tb.follow_paused) = (None, false);
        self.status(if self.tb.follow { "Follow Playback on" } else { "Follow Playback off" });
        cx.notify();
    }
    /// Edit › Automation Follows Edit: moving clips takes their volume and pan automation along (per person).
    pub(super) fn follows_toggle(&mut self, cx: &mut Context<Self>) {
        let on = !editor_core::follow::on();
        editor_core::follow::set(on);
        self.status(if on { "Automation Follows Edit is on: moving clips takes their volume and pan automation along." } else { "Automation Follows Edit is off: automation stays on the timeline when clips move." });
        self.sync_menus(cx);
        cx.notify();
    }
    /// While playing, the page turns when the playhead leaves the window (unless Follow Playback is off). A scroll or
    /// zoom by the person while playing pauses it until the next Play (Live: "Follow will pause if you … scroll the view").
    pub(crate) fn follow_playhead(&mut self) {
        if !self.tb.follow || self.tb.follow_paused { return; }
        let now = (self.view.x_beats, self.view.ppb);
        if self.tb.follow_at.is_some_and(|at| nav::view_moved(at, now)) {
            self.tb.follow_paused = true;
            self.status("Follow Playback paused until you play again");
            return;
        }
        let span = self.lanes_width() / self.view.ppb;
        if let Some(x) = nav::page_follow(self.view.x_beats, span, self.view.playhead) { self.view.x_beats = x; }
        self.tb.follow_at = Some((self.view.x_beats, self.view.ppb));
    }

    // ---------- Going places ----------

    pub(super) fn go_to_end(&mut self, cx: &mut Context<Self>) { let e = self.end_of_project(); self.relocate(e); self.show(e); cx.notify(); }
    pub(super) fn bar_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let m = self.doc.as_ref().and_then(|d| d.read(cx).song.tempo.clone());
        let to = nav::bar_step(m.as_ref(), self.position(), forward, BEATS_PER_BAR);
        self.relocate(to);
        cx.notify();
    }
    /// Option+[: the selected time plays once from its start and stops at its end.
    pub(super) fn play_selection(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.range(cx) else { return self.status("Play Selection: select time first") };
        let (s, e) = (r.s / PPQ, r.e / PPQ);
        if self.want_playing { self.toggle_play(); }
        self.relocate(s);
        self.toggle_play();
        if self.want_playing { self.tb.play_sel = Some((s, e)); }
        cx.notify();
    }
    /// Each frame while playing: Play Selection stops at the end of its time and goes back to the start.
    pub(super) fn check_play_selection(&mut self) {
        let Some((s, e)) = self.tb.play_sel else { return };
        if !self.want_playing { self.tb.play_sel = None; return; }
        if self.view.playhead >= e {
            self.tb.play_sel = None;
            self.toggle_play();
            self.relocate(s);
        }
    }
    /// Bars or Time in Position (Keypad =): the toolbar's Position in bars and beats or in minutes and seconds.
    pub(super) fn toggle_clock(&mut self, cx: &mut Context<Self>) {
        self.tb.clock_time = !self.tb.clock_time;
        crate::prefs::set("clock", if self.tb.clock_time { "time" } else { "bars" }.into());
        self.status(if self.tb.clock_time { "Position in minutes and seconds" } else { "Position in bars and beats" });
        cx.notify();
    }
    /// The Stop button: stops; stopped already, goes back to the start.
    fn stop_button(&mut self, cx: &mut Context<Self>) {
        if self.want_playing || self.rec.is_some() || self.midi_rec.is_some() { self.play_stop(cx); } else { self.relocate(0.0); }
        cx.notify();
    }

    // ---------- Typed displays ----------

    fn map(&self, cx: &gpui::App) -> Option<project::tempo::TempoMap> { self.doc.as_ref()?.read(cx).song.tempo.clone() }
    /// The words each display shows.
    pub(in crate::app) fn tb_text(&self, f: Field, cx: &gpui::App) -> String {
        let Some(m) = self.map(cx) else { return String::new() };
        match f {
            Field::Position if self.tb.clock_time => {
                let rate = self.doc.as_ref().map_or(48000.0, |d| d.read(cx).song.rate);
                timefmt::time(timefmt::secs(&m, rate, self.position() * PPQ))
            }
            // A Countoff counts the bars in, as −2.1.1 … −1.4.1 (motion rec 8).
            Field::Position if self.count_left().is_some() => count_text(self.count_left().unwrap_or(0.0)),
            Field::Position => timefmt::pos(&m, self.position() * PPQ),
            // With its hundredths, as Live's (a press on them drags by 0.01).
            Field::Bpm => format!("{:.2} BPM", m.bpm_at(self.position() * PPQ)),
            Field::Sig => { let (n, d) = m.sig_at(self.position() * PPQ); format!("{n}/{d}") }
            // No loop yet: the old app's fields read 1.1.1 and four bars.
            Field::LoopStart => timefmt::pos(&m, if self.looped.has() { self.looped.s * PPQ } else { 0.0 }),
            Field::LoopLen if !self.looped.has() => timefmt::length(&m, 0.0, 4.0 * m.ticks_per_bar_at(0.0)),
            Field::LoopLen => timefmt::length(&m, self.looped.s * PPQ, (self.looped.e - self.looped.s) * PPQ),
        }
    }
    /// What the field starts with when typed in (no unit).
    fn tb_value(&self, f: Field, cx: &gpui::App) -> String { self.tb_text(f, cx).trim_end_matches(" BPM").to_string() }
    pub(in crate::app) fn tb_open(&mut self, f: Field, window: &mut Window, cx: &mut Context<Self>) {
        let (label, value) = (match f { Field::Position => "Position", Field::Bpm => "Tempo in BPM", Field::Sig => "Signature, as 7/8", Field::LoopStart => "Loop start", Field::LoopLen => "Loop length" }, self.tb_value(f, cx));
        let size = theme::T_XS; // the toolbar's numbers are 11 pt, typed or not (Leo 2026-12-04)
        // Over the whole number it opens on, at the display's own height, the words centered as they were (inputs
        // audit 10a, 11a, Leo 2026-12-05: the tempo box was 18 pt, showed "00", and the box grew to 24 pt).
        let shown = self.tb_text(f, cx);
        self.tb.edit_w = crate::kit::toggle::text_w(window, shown.trim_end_matches(" BPM"), size);
        let field = cx.new(|cx| { let mut t = TextField::new(label, cx); t.inline(size, theme::H_CTL_SM); t.center = true; t.digits = true; t.set_text(value, cx); t.select_whole(cx); t });
        self._subs.push(cx.subscribe(&field, move |this: &mut Self, field, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => match this.tb_apply(f, s, cx) {
                    Ok(()) => { this.tb.edit = None; crate::info::refused(cx, ""); }
                    // Refused: the box stays open, its words selected and its edge red, the reason in the info bar (17a).
                    Err(e) => { field.update(cx, |t, cx| { t.error = Some(e.clone().into()); t.select_whole(cx); }); crate::info::refused(cx, &e); }
                },
                FieldEvent::Cancel => { this.tb.edit = None; crate::info::refused(cx, ""); }
                FieldEvent::Changed(_) => { crate::info::refused(cx, ""); return; }
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&h, cx);
        self.tb.edit = Some((f, field));
        cx.notify();
    }
    /// Writes what was typed in `f`; Err says why it was refused (the field stays open then).
    pub(super) fn tb_apply(&mut self, f: Field, s: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if s.trim().is_empty() { return Ok(()); }
        let Some(m) = self.map(cx) else { return Ok(()) };
        match f {
            Field::Position => {
                // A bar position, else a time (minutes:seconds) or the picture's timecode, as Spot takes them.
                let song = self.doc.as_ref().map(|d| d.read(cx).song.clone());
                // Position's own time words (1:04:500, minutes:seconds:milliseconds) read as 1:04.500.
                let parts: Vec<&str> = s.trim().split(':').collect();
                let own = (parts.len() == 3 && parts[2].len() == 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())))
                    .then(|| format!("{}:{}.{}", parts[0], parts[1], parts[2]));
                let s = own.as_deref().unwrap_or(s);
                let t = timefmt::parse_pos(&m, s).or_else(|| song.as_ref().and_then(|g| editor_core::clip_edit::parse_spot_start(g, s)));
                match t { Some(t) => self.relocate(t / PPQ), None => return Err("Type a position as bars.beats.sixteenths, like 17.2.3, or a time, like 1:04.5".into()) }
            }
            Field::Bpm => { let b = crate::tempo_track::parse_bpm(s)?; self.write("Tempo", cx, |e| e.set_tempo(b, 0.0)); }
            Field::Sig => { let (n, d) = crate::tempo_track::parse_sig(s)?; self.write("Time Signature", cx, |e| e.set_sig(n, d)); }
            Field::LoopStart => match timefmt::parse_pos(&m, s) {
                Some(t) => { if let Some(l) = self.looped.edge(true, t / PPQ, self.bar_beats()) { self.set_loop(l, true, cx); } }
                None => return Err("Type the loop's start as bars.beats.sixteenths".into()),
            },
            Field::LoopLen => {
                let st = self.looped.s * PPQ;
                match timefmt::parse_bars(s, m.ticks_per_bar_at(st), m.beat_ticks_at(st), true).filter(|l| *l > 0.0) {
                    Some(len) => { let l = crate::looping::Loop { on: self.looped.on || !self.looped.has(), s: self.looped.s, e: self.looped.s + len / PPQ }; self.set_loop(l, true, cx); }
                    None => return Err("Type the loop's length as bars.beats.sixteenths, like 4.0.0".into()),
                }
            }
        }
        Ok(())
    }
    // ---------- Drawing ----------

    /// The toolbar as the old app's (web Toolbar.tsx, Leo 2026-10-28 "playhead controls in center"): the browser
    /// toggle, the name, Snap and Nudge on the left; the transport, the loop and the position · BPM · signature box
    /// in the exact middle; the people and the Comments · History · Share · Export · Import strip on the right. It
    /// spans the window (the shell puts it over the browser, the timeline and the side panel). While the window is
    /// too narrow, whole items go, as the old app folded them: the Snap and Nudge captions, then Nudge, the strip's
    /// Import and Export, the loop fields, then the people.
    pub(in crate::app) fn toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let w = f32::from(window.viewport_size().width);
        // The playhead from the transport: the Session View hides the timeline, whose render refreshes it.
        if self.want_playing { if let Some(l) = self.live() { self.view.playhead = l.beat_of_frame(l.heard_frame()); } }
        let pad_l = if !window.is_fullscreen() && (!self.in_shell || self.buttons_here) { CHROME_W / crate::app::zoom::zoom() } else { 0.0 }; // the window buttons' real room at any UI zoom
        let has_doc = self.doc.is_some();
        let picture = self.doc.as_ref().is_some_and(|d| d.read(cx).song.picture.video.is_some());
        // What goes, in order, while the bar doesn't fit (Toolbar.tsx SNAP_AT, AVATARS_AT, …): the old app measured
        // its scrollWidth, this estimates each side's need (about 7 px a character) against half the room the centre
        // leaves. 0: everything; 1: no Snap and Nudge captions; 2: one avatar, no Nudge; 3: Import and Export into
        // More; 4: no loop fields; 6: no people, a narrower position.
        let wide = w >= 1360.0;
        let name_w = (self.data.project.name.chars().count() as f32 * 7.5).clamp(72.0, 320.0);
        let need = |fold: usize| {
            // The centre loses the loop fields at 4; both views reserve the same room, so Tab never moves the position.
            let centre = 116.0 + if fold < 4 { 148.0 } else { 44.0 } + 250.0 + if picture { 130.0 } else { 0.0 } + 16.0;
            let half = (w - pad_l - 24.0 - centre) / 2.0;
            let left = 32.0 + 72.0f32.max(name_w.min(half - 130.0)) + 24.0;
            let right = if fold < 1 { 200.0 } else if fold < 2 { 140.0 } else { 70.0 } + if fold < 3 { 196.0 } else { 120.0 + 50.0 } + if picture { 90.0 } else { 0.0 } + 16.0;
            left.max(right) <= half
        };
        let fold = [0usize, 1, 2, 3, 4, 6].into_iter().find(|f| need(*f)).unwrap_or(6);
        let gap = px(if wide { 8.0 } else { 6.0 });
        let name = self.data.project.name.clone();
        let session = self.in_session;

        // ---- left
        let mut left = gpui::div().flex_1().flex_basis(gpui::relative(0.)).min_w_0().overflow_hidden().flex().items_center().gap(gap)
            // The kit's icon pill, as History's: grey while the browser shows (a panel you opened is picked grey,
            // design-system.md States 9a; improve-ui finding 2, Leo 2026-12-05 "fix it").
            .child(super::shell::title_bar_control(icon::seg_tight("pill-browser")).child(icon::seg_icon_said("sidebar-toggle", Icon::Sidebar, "Browser", self.browser_open.then_some(theme::FILL_4), theme::FG, "Show or Hide Browser")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ToolbarEvent::Browser)))))
            .child(info::tip(
                gpui::div().id("project-name").text_size(px(theme::T_XS)) /* 11, a step under the toolbar (Leo 2026-12-04, board pin 141 "smaller name", "go t2") */.flex_shrink(1.).min_w(px(72.)).max_w(px(320.)).font_weight(gpui::FontWeight::NORMAL).line_height(gpui::relative(1.2)).line_clamp(2).text_ellipsis().child(name.clone()), // ds-ok: the web name is 72-320 px wide
                format!("{name}: this project."),
            ));
        // A project whose file can't be written where it is (deeper recs 9): said here, File › Save As… keeps it.
        if let Some(why) = self.doc.as_ref().and_then(|d| d.read(cx).edit.read_only().map(str::to_string)) {
            left = left.child(info::tip(
                gpui::div().id("read-only").flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Read-only"),
                format!("Read-only: {why}. Edits aren't saved; File › Save As… keeps them."),
            ));
        }
        // ---- centre
        let mut centre = gpui::div().flex_none().flex().items_center().gap(gap);
        if has_doc {
            let rec_on = self.rec.is_some() || self.midi_rec.is_some();
            // Waiting to record (motion rec 8): the Countoff, or before the punch-in point; the button blinks as a
            // waiting clip does (the one clock, base), steady with Reduce Motion.
            let rec_on = if rec_on && self.rec_waiting() { theme::blink(cx.reduce_motion()) >= 0.5 } else { rec_on };
            // MIDI Map Mode: Play, Stop and Loop tinted, picked by a click, their mapping written on them.
            let mk = self.midimap.marks.clone();
            let marked = move |d: gpui::Stateful<gpui::Div>, key: &str| match mk.of(key) { Some((picked, text)) => super::timeline_midimap::mark_tint(d, picked, mk.lit(key), text), None => d };
            centre = centre.child(
                super::shell::title_bar_control(icon::seg_split("transport"))
                    .child(icon::split_part(marked(commands::keys_said(icon::seg_button_said("play", Icon::Play, "Play", self.want_playing.then_some(theme::FILL_4), theme::LEVEL, "Play (Space)"), "Play or Stop"), "play") // Play green (Leo 2026-12-02, C2 on the lab)
                        .on_click(cx.listener(|this, _, _, cx| { if this.midi_map_pick("play", cx) { return; } if !this.want_playing { this.play_stop(cx); } cx.notify() })), 0, 3))
                    .child(icon::split_part(marked(icon::seg_button_said("stop", Icon::Stop, "Stop", None, theme::FG, "Stop. Click again (or double-click) to go back to the start."), "stop")
                        .on_click(cx.listener(|this, _, _, cx| { if this.midi_map_pick("stop", cx) { return; } this.stop_button(cx) })), 1, 3))
                    .child(icon::split_part(commands::keys_said(icon::seg_button_said("record", Icon::Record, "Record", rec_on.then_some(theme::DANGER), if rec_on { theme::WHITE } else { theme::DANGER }, "Record a take on the armed track, or on a new track (R)"), "Record")
                        .on_click(cx.listener(|this, _, _, cx| { this.record(cx); cx.notify() })), 2, 3)),
            );
            // One display in the middle, as Logic's (Leo 2026-12-04, toolbar option 3): position · tempo · signature in a
            // single small box, 11 pt, the dots in the secondary grey.
            let dot = || gpui::div().flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("·");
            centre = centre.child(
                super::shell::title_bar_control(gpui::div().id("lcd")).flex_none().flex().items_center().gap(theme::sp(1.5)).h(px(theme::H_CTL_SM)).px(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                    .child(self.lcd_field(Field::Position, if fold < 6 { 40.0 } else { 34.0 }, theme::T_XS, "Position: drag or double-click to type a bar or a time and go there · bars.beats.sixteenths (Option+G)", cx))
                    .child(dot())
                    .child(self.lcd_field(Field::Bpm, 18.0, theme::T_XS, "Tempo in BPM: drag or double-click to type (the hundredths drag alone; Shift for fine)", cx))
                    .child(dot())
                    .child(self.lcd_field(Field::Sig, 26.0, theme::T_XS, "Time signature: drag or double-click to type, as 7/8 (beats and unit drag apart)", cx)),
            );
            // The loop is the arrangement's: the Session View hides it but keeps its room, so the position doesn't jump on Tab.
            let mut lp = super::shell::title_bar_control(icon::seg("loop")); // in both views, as Live (Leo 2026-12-04)
            if fold < 4 { lp = lp.child(self.loop_field(Field::LoopStart, cx)); }
            lp = lp.child(marked(commands::keys_said(icon::seg_button_said("loop-toggle", Icon::Loop, "Loop", self.looped.heard().then_some(theme::ACCENT), if self.looped.heard() { theme::ON_ACCENT } else { theme::FG }, "Loop On or Off (L)"), "Loop Playback"), "loop")
                .on_click(cx.listener(|this, _, _, cx| { if this.midi_map_pick("loop", cx) { return; } this.loop_selection(cx) })));
            if fold < 4 { lp = lp.child(self.loop_field(Field::LoopLen, cx)); }
            centre = centre.child(lp);
            if picture {
                if let Some(tc) = self.picture_tc(cx) {
                    centre = centre.child(info::tip(gpui::div().id("timecode").flex_none().flex().items_center().h(px(theme::H_CTL)).px(theme::sp(2.5)).rounded(px(theme::R2))
                        .bg(theme::c(theme::PAGE)).border_1().border_color(crate::kit::line::clear())
                        .text_size(px(theme::T_BASE)).font_weight(gpui::FontWeight::NORMAL).text_color(theme::c(theme::WARNING)).whitespace_nowrap().child(tc),
                        "Timecode of the picture at the playhead. Go to Timecode: Option+G"));
                }
            }
        }

        // A picked value (a single click on it) takes the arrows here: ↑/↓ step it, Shift bigger, Esc gives them back;
        // an arrow held is one Undo step (Doc::hold_keys).
        if let Some(h) = self.tb.pick_focus.clone() {
            use crate::kit::value::{PickDone, PickDown, PickDownBig, PickUp, PickUpBig};
            centre = centre.track_focus(&h)
                .when(self.tb.picked.is_some(), |d| d.key_context("ValuePick"))
                .on_action(cx.listener(|this, _: &PickUp, _, cx| this.tb_pick_step(1, false, cx)))
                .on_action(cx.listener(|this, _: &PickDown, _, cx| this.tb_pick_step(-1, false, cx)))
                .on_action(cx.listener(|this, _: &PickUpBig, _, cx| this.tb_pick_step(1, true, cx)))
                .on_action(cx.listener(|this, _: &PickDownBig, _, cx| this.tb_pick_step(-1, true, cx)))
                .on_action(cx.listener(|this, _: &PickDone, window, cx| this.tb_pick_done(window, cx)));
            centre = crate::panels::state::held_steps(centre, self.doc.as_ref().map(|d| d.downgrade()));
        }
        // A held value follows the pointer anywhere in the window and ends on a let-go anywhere.
        let follow = self.tb.vdrag.is_some().then(|| {
            let (m, u) = (cx.entity().downgrade(), cx.entity().downgrade());
            kit::value::follow(
                move |x, y, shift, _, cx| { m.update(cx, |t, cx| t.tb_drag_move(x, y, shift, cx)).ok(); },
                move |window, cx| { u.update(cx, |t, cx| t.tb_drag_up(window, cx)).ok(); },
            )
        });
        // Snap, Nudge (or Launch Quantize) start the right side (Leo 2026-12-04, toolbar option 3, Logic's order).
        let mut edit = gpui::div().flex_none().flex().items_center().gap(gap);
        if has_doc && session { // Session View always offers Launch Quantize (web toolbar)
            if let Some(doc) = self.doc.clone() {
                let lq = doc.read(cx).song.session.launch_q.clone();
                let mut sel = kit::Select::new("launch-q", lq).lcd().fit().width(64.0).prefix("Launch"); // as snap: the transport's height (Leo 2026-12-04, pin 76)
                for q in project::edit::LAUNCH_Q { sel = sel.option(q, project::edit::launch_q_label(q)); }
                edit = edit.child(sel.on_change(move |v, _, cx| {
                    let v = v.to_string();
                    doc.update(cx, |d, cx| { d.write("Launch Quantize", cx, |e| e.set_launch_q(&v)); });
                }));
            }
        }
        if has_doc && !session {
            let me = cx.entity().downgrade();
            let g = self.tb.grid;
            let mut sel = kit::Select::new("snap", if g.on { g.id() } else { "off".into() }).lcd().fit().width(64.0);
            if fold < 1 { sel = sel.prefix("Snap"); }
            let mut opts = Grid::options();
            // An adaptive grid with Triplet on ("Medium T") isn't one of the pop-up's choices: it goes in after its
            // straight level, so the button shows its name, not its id ("autot"; monkey 2026-12-04).
            if g.on && !opts.iter().any(|(id, _)| *id == g.id()) {
                let at = opts.iter().position(|(id, _)| *id == g.id().trim_end_matches('t')).map_or(opts.len(), |i| i + 1);
                opts.insert(at, (g.id(), g.label()));
            }
            for (id, label) in opts { sel = sel.option(id, label); }
            sel = sel.option("off", "Off");
            edit = edit.child(info::tip(gpui::div().id("snap-tip").flex_none().child(sel.on_change(move |id, _, cx| {
                let id = id.to_string();
                me.update(cx, |t, cx| {
                    let g = if id == "off" { Grid { on: false, ..t.tb.grid } } else { match t.tb.grid.with_id(&id) { Some(g) => Grid { on: true, ..g }, None => return } };
                    t.set_grid(g, cx);
                }).ok();
            })), "Snap value: what clips, edits and selections snap to (Option+4 turns Snap off and on)"));
            if fold < 2 {
                let me = cx.entity().downgrade();
                let mut sel = kit::Select::new("nudge", self.tb.nudge.id()).lcd().fit().width(64.0);
                if fold < 1 { sel = sel.prefix("Nudge"); }
                for n in crate::grid::NUDGES { sel = sel.option(n.id(), n.label()); }
                edit = edit.child(info::tip(gpui::div().id("nudge-tip").flex_none().child(sel.on_change(move |id, _, cx| { if let Some(n) = Nudge::from_id(id) { me.update(cx, |t, cx| t.set_nudge(n, cx)).ok(); } })),
                    "Nudge amount: what the arrow keys move clips by"));
            }
        }

        // ---- right
        let mut right = gpui::div().flex_1().flex_basis(gpui::relative(0.)).min_w_0().overflow_hidden().flex().items_center().justify_end().gap(gap);
        right = right.child(edit);
        // The frame rate is the picture header's rate line (Leo 2026-12-02), not a toolbar field.
        if has_doc {
            // The Chat's way in is the info bar's "Chat" (Leo 2026-12-02, rec 9): no Comments icon here.
            let panel = self.side_open;
            // Each icon its own pill (Leo 2026-12-04, "make it as icons each in own"), hugging it as the browser's (pin 119).
            let mut strip = super::shell::title_bar_control(gpui::div().id("project-strip")).flex_none().flex().items_center().gap(gap)
                .child(icon::seg_tight("pill-history").child(commands::keys_said(icon::seg_icon_said("history-toggle", Icon::History, "History", (panel == Some("versions")).then_some(theme::FILL_4), theme::FG, "History (Option+H): your undo steps, and every saved version."), "Show Version History")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ToolbarEvent::Side("versions"))))))
                .child(icon::seg_tight("pill-share").child(icon::seg_icon_said("share", Icon::Share, "Share", None, theme::FG, "Share: put the project online for listening, or send the mix for review.")
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(commands::Share), cx))));
            if fold < 3 {
                strip = strip
                    .child(icon::seg_tight("pill-export").child(commands::keys_said(icon::seg_icon_said("export", Icon::Export, "Export", None, theme::FG, format!("Export{}: the mix, stems, an AAF or video.", commands::key_label("Export…").map_or(String::new(), |k| format!(" ({k})")))), "Export…")
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(commands::Export), cx))))
                    .child(icon::seg_tight("pill-import").child(icon::seg_icon_said("import", Icon::Import, "Import", None, theme::FG, "Import: audio files, a whole project from another DAW as a .dawproject file or an Ableton Live Set (.als), or a video editor's sequence as an .aaf file.")
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(commands::ImportAudio), cx))));
            }
            right = right.child(strip);
            if fold >= 3 {
                // What folded goes in More (Toolbar.tsx `toolbar-more`).
                right = right.child(kit::Tool::new("toolbar-more", "More").on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                    this.ctx_menu = Some(super::timeline_menu::CtxMenu { at: ev.position(), what: super::timeline_menu::Ctx::More, drop: None });
                    cx.notify();
                })));
            }
        }

        gpui::div()
            .id("toolbar")
            .h(px(TOOLBAR_H))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .gap(gap)
            .px(px(if wide { 12.0 } else { 8.0 }))
            // The sidebar icon over the browser's first icon, the name close beside it (Leo 2026-12-04, "align it to left better").
            .pl(theme::sp(1.5))
            .when(pad_l > 0.0, |d| d.pl(px(pad_l)))
            .bg(theme::c(theme::FILL_2))
            // D4 (Leo 2026-12-02): the line under the toolbar debossed, a half-strength edge with a light hairline under it.
            .border_b_1()
            .border_color(crate::kit::line::clear())
            .relative()
            .child(crate::kit::line::edge(crate::kit::line::Side::Bottom))
            .text_size(px(theme::T_BASE))
            .text_color(theme::c(theme::FG))
            .map(|d| super::shell::title_bar(d, &self.chrome_move))
            .child(left)
            .child(centre)
            .child(right)
            .children(follow)
            .into_any_element()
    }

    /// A loop field in the loop's segment (web LoopField): 50 px, Small Medium, grey while the loop is off.
    fn loop_field(&self, f: Field, cx: &mut Context<Self>) -> AnyElement {
        let (idx, words) = if f == Field::LoopStart { (3usize, "Loop Start: where the loop begins, in bars.beats.sixteenths. Drag or double-click to type (Shift for fine). Set Loop Start I · Set Loop End O") }
            else { (4, "Loop Length: how long the loop is, in bars.beats.sixteenths. Drag or double-click to type (Shift for fine). Set Loop Start I · Set Loop End O") };
        if let Some((_, field)) = self.tb.edit.as_ref().filter(|(o, _)| *o == f) { return open_at(50.0, field.clone()); } // ds-ok: the loop field's 50 px
        let text = self.tb_text(f, cx);
        info::tip(
            gpui::div().id(("tb-field", idx)).debug_selector(move || format!("tb-field-{idx}")).flex_none().flex().items_center().justify_center().w(px(50.)).h(px(icon::SEG_IN)).rounded(px(theme::R1)) // ds-ok: the web loop field is 50 px
                .text_size(px(theme::T_XS)).whitespace_nowrap().cursor(gpui::CursorStyle::ResizeUpDown)
                .text_color(theme::c(if self.looped.on { theme::FG } else { theme::FG_2 }))
                .children(self.tb_parts(f, &text, cx))
                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| if kit::types_on_click(ev) { this.tb_open(f, window, cx) })),
            words,
        ).into_any_element()
    }

    /// A display in the LCD box: transparent on the page's black, Medium; its parts drag and a double-click types
    /// (`kit::types_on`).
    fn lcd_field(&self, f: Field, w: f32, size: f32, words: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let idx: usize = match f { Field::Position => 0, Field::Bpm => 1, _ => 2 };
        if let Some((_, field)) = self.tb.edit.as_ref().filter(|(o, _)| *o == f) { return open_at(w.max(self.tb.edit_w), field.clone()); }
        let text = self.tb_text(f, cx);
        let text = if f == Field::Bpm { text.trim_end_matches(" BPM").to_string() } else { text };
        let d = gpui::div().id(("tb-field", idx)).debug_selector(move || format!("tb-field-{idx}")).flex_none().flex().items_center().min_w(px(w)).h_full()
            .text_size(px(size)).whitespace_nowrap().cursor(gpui::CursorStyle::ResizeUpDown)
            .children(self.tb_parts(f, &text, cx))
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| if kit::types_on_click(ev) { this.tb_open(f, window, cx) }));
        let d = d.justify_center();
        info::tip(d, words).into_any_element()
    }

    /// A value's words in the parts a press drags alone (`Bit`), each a target by name ("Tempo", "Tempo hundredths",
    /// "Position bar"…): a dot goes with the part after it, the signature's slash in the secondary grey. The picked
    /// part has the accent ring.
    fn tb_parts(&self, f: Field, text: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use super::timeline_value_drag::Bit;
        use editor_core::value_drag::Part;
        let name = match f { Field::Position => "Position", Field::Bpm => "Tempo", Field::Sig => "Signature", Field::LoopStart => "Loop Start", Field::LoopLen => "Loop Length" };
        let mut parts: Vec<(String, Bit, String)> = vec![];
        match f {
            Field::Bpm => {
                let (w, d) = text.split_once('.').map_or((text.to_string(), String::new()), |(a, b)| (a.to_string(), format!(".{b}")));
                parts.push((w, Bit::Whole, name.into()));
                if !d.is_empty() { parts.push((d, Bit::Decimals, format!("{name} hundredths"))); }
            }
            Field::Sig => {
                let (n, d) = text.split_once('/').unwrap_or((text, ""));
                parts.push((n.into(), Bit::Num, format!("{name} beats")));
                parts.push(("/".into(), Bit::Den, String::new()));
                parts.push((d.into(), Bit::Den, format!("{name} unit")));
            }
            Field::Position if self.tb.clock_time => parts.push((text.into(), Bit::Part(Part::Beat), name.into())),
            _ => {
                for (i, p) in text.split('.').enumerate() {
                    let (part, what) = match i { 0 => (Part::Bar, "bar"), 1 => (Part::Beat, "beat"), _ => (Part::Sixteenth, "sixteenth") };
                    parts.push((if i == 0 { p.to_string() } else { format!(".{p}") }, Bit::Part(part), format!("{name} {what}")));
                }
            }
        }
        let fi = match f { Field::Position => 0usize, Field::Bpm => 1, Field::Sig => 2, Field::LoopStart => 3, Field::LoopLen => 4 };
        let n = parts.len();
        parts.into_iter().enumerate().map(|(i, (t, bit, label))| {
            let picked = self.tb.picked == Some((f, bit)) && !label.is_empty();
            let slash = label.is_empty();
            // The outer parts take the field's spare width, so a one-digit bar or beat count is still a press's size.
            let el = gpui::div().id(("tb-part", fi * 8 + i)).rounded(px(theme::R1))
                .map(|d| if n > 1 && i == 0 { d.flex_1().flex().justify_end() } else if n > 1 && i + 1 == n { d.flex_1().flex().justify_start() } else { d.flex_none() })
                .when(slash, |d| d.text_color(theme::c(theme::FG_2)))
                .when(picked, |d| d.shadow(kit::focus::ring()))
                .child(t)
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    // The press is the value's: the title bar under it neither moves nor zooms the window, a second
                    // click included (it types, Leo 2026-12-07).
                    window.prevent_default();
                    // A second click types (the field's own click), Option is the reset's: neither holds the value.
                    if ev.click_count >= 2 || ev.modifiers.alt { return; }
                    this.tb_press(f, bit, f32::from(ev.position.x), f32::from(ev.position.y), cx);
                }));
            if slash { el.into_any_element() } else { crate::targets::mark(el, &label, "control").into_any_element() }
        }).collect()
    }

    /// The picture's timecode at the playhead (web ToolbarTimecode).
    fn picture_tc(&self, cx: &gpui::App) -> Option<String> {
        let f = self.facts(cx)?;
        Some(editor_core::picture_edit::tc_at_beat(&f.song, f.rate, f.tc, self.position()))
    }
}

/// How long an ordinary message shows, counted only while it can be read, in steps of `TOAST_TICK`.
const TOAST_MS: u32 = 6000;
const TOAST_TICK: u32 = 250;
/// Whether the message's time runs: not while the pointer rests on it, nor while the window is behind another app.
fn toast_counts(over: bool, away: bool) -> bool { !over && !away }

/// A message that says something went wrong stays until OK (web Toast.tsx `isError`).
fn is_error(t: &str) -> bool {
    ["Couldn't", "Could not", "Can't", "Cannot", "That did not work"].iter().any(|p| t.starts_with(p))
}

impl Timeline {
    /// The status line as the old app's toast: each new message shows at the bottom middle for 6 s, an error until
    /// OK. The app's connecting lines aren't messages (the info bar says whether audio is ready).
    pub(super) fn toast_element(&mut self, status: &str, window: &gpui::Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.tb.toast_away = !window.is_window_active();
        if status != self.tb.seen {
            self.tb.seen = status.to_string();
            // The app's connection isn't a message: the info bar says whether audio is ready.
            let quiet = status.is_empty() || ["Connecting", "Connected", "No app"].iter().any(|p| status.starts_with(p));
            if !quiet {
                // An error stays until OK: a newer message waits behind it.
                if self.tb.toast.as_ref().is_some_and(|t| is_error(&t.0)) || !self.tb.toast_next.is_empty() {
                    // Errors queue up, each to its own OK; a newer ordinary message replaces only an ordinary one.
                    let q = &mut self.tb.toast_next;
                    if !is_error(status) && q.back().is_some_and(|m| !is_error(m)) { q.pop_back(); }
                    q.push_back(status.to_string());
                }
                else { self.show_toast(status.to_string(), cx); }
            }
        }
        let (text, _) = self.tb.toast.clone()?;
        let err = is_error(&text);
        Some(
            gpui::div().absolute().left_0().right_0().bottom(theme::sp(6.)).flex().justify_center()
                .child(
                    // VoiceOver reads it as it comes without moving the focus: a status, an error as an alert.
                    gpui::div().id("toast").role(if err { gpui::Role::Alert } else { gpui::Role::Status }).aria_label(text.clone())
                        .on_hover(cx.listener(|t, over: &bool, _, _| t.tb.toast_over = *over))
                        .max_w(px(560.)).flex().items_center().gap(theme::sp(3.)).px(theme::sp(3.)).py(theme::sp(2.)) // ds-ok: the web toast is at most 560 px
                        .rounded(px(theme::R2)).bg(theme::c(theme::FILL_2_SOLID)).border_1().border_color(if err { theme::c(theme::DANGER) } else { crate::kit::line::clear() })
                        .shadow(theme::shadow_pop()).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).occlude()
                        .when(err, |d| d.child(gpui::div().flex_none().size(theme::sp(2.)).rounded_full().bg(theme::c(theme::DANGER))))
                        .child(gpui::div().min_w_0().child(text))
                        .when(err, |d| d.child(kit::Push::new("toast-ok", "OK").small().on_click(cx.listener(|t, _, _, cx| {
                            t.tb.toast = None;
                            if let Some(next) = t.tb.toast_next.pop_front() { t.show_toast(next, cx); }
                            cx.notify();
                        })))),
                )
                .into_any_element(),
        )
    }
}

impl Timeline {
    fn show_toast(&mut self, text: String, cx: &mut Context<Self>) {
        self.tb.toast_n += 1;
        let n = self.tb.toast_n;
        let err = is_error(&text);
        self.tb.toast = Some((text, n));
        self.tb.toast_left = TOAST_MS;
        if !err {
            cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(std::time::Duration::from_millis(TOAST_TICK as u64)).await;
                let done = this.update(cx, |t, cx| {
                    if !t.tb.toast.as_ref().is_some_and(|x| x.1 == n) { return true; } // another message took its place
                    if !toast_counts(t.tb.toast_over, t.tb.toast_away) { return false; }
                    t.tb.toast_left = t.tb.toast_left.saturating_sub(TOAST_TICK);
                    if t.tb.toast_left > 0 { return false; }
                    t.tb.toast = None;
                    // What waited behind it (an error after OK) shows next.
                    if let Some(next) = t.tb.toast_next.pop_front() { t.show_toast(next, cx); }
                    cx.notify();
                    true
                });
                if done.unwrap_or(true) { break; }
            }).detach();
        }
    }
}

fn div_w(w: f32) -> gpui::Div { gpui::div().flex_none().w(px(w)) }
/// An open toolbar field over a display `w` wide: its edge and inset hang outside the display's own room, so the words
/// stay where they were and nothing beside it moves (10a, 11a).
fn open_at(w: f32, field: Entity<TextField>) -> AnyElement {
    let (box_w, out) = open_room(w);
    div_w(box_w).mx(px(-out)).child(field).into_any_element()
}
/// An open field's width over a display `w` wide, and how far it hangs out on each side (its 1 px edge and inset).
pub(super) fn open_room(w: f32) -> (f32, f32) { let out = theme::SPACE_INLINE + 1.0; (w + 2.0 * out, out) }

#[cfg(test)]
mod toast_tests {
    #[test]
    fn a_message_waits_while_pointed_at_or_behind() {
        assert!(super::toast_counts(false, false));
        assert!(!super::toast_counts(true, false));
        assert!(!super::toast_counts(false, true));
    }
}

/// The position display during a Countoff (motion rec 8): `left` beats before play reaches its start, as −bar.beat.1
/// counted from the start (4 beats left in 4/4 is −1.1.1, 0.5 left is −1.4.1).
pub(super) fn count_text(left: f64) -> String {
    let beats = left.ceil().max(1.0) as i64;
    let per = BEATS_PER_BAR as i64;
    let bar = (beats + per - 1) / per;
    let beat = per - ((beats - 1) % per);
    format!("\u{2212}{bar}.{beat}.1")
}

impl Timeline {
    /// Beats left of a running Countoff, at the tempo where play starts (None: no Countoff now).
    pub(super) fn count_left(&self) -> Option<f64> {
        let end = self.counting.filter(|_| self.want_playing)?;
        let now = std::time::Instant::now();
        (now < end).then(|| (end - now).as_secs_f64() * self.data.project.bpm.max(1.0) / 60.0)
    }
}

#[cfg(test)]
mod count_tests {
    #[test]
    fn a_countoff_counts_the_bars_in_from_the_start() {
        assert_eq!(super::count_text(8.0), "\u{2212}2.1.1");
        assert_eq!(super::count_text(4.0), "\u{2212}1.1.1");
        assert_eq!(super::count_text(3.5), "\u{2212}1.1.1");
        assert_eq!(super::count_text(3.0), "\u{2212}1.2.1");
        assert_eq!(super::count_text(0.5), "\u{2212}1.4.1");
    }
}

