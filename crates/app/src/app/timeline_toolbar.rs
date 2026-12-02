//! The toolbar as the web's was (Leo 2026-10-28: transport, loop and displays centered; name, Snap, Nudge left; one
//! icon strip right) and what its controls drive: Snap and the grid, the Nudge amount, typed Position, Loop, tempo
//! and signature fields, and the navigation keys (zoom, fit, go to end, bars back and forward, Play Selection,
//! Follow Playback). The pure parts are in editor_core (`grid`, `nav`, `toolbar`); this is the window's side.
use super::{Timeline, ToolbarEvent, BEATS_PER_BAR, MIN_PPB};
use crate::commands;
use crate::grid::{Grid, Nudge};
use crate::kit::field::{FieldEvent, TextField};
use crate::kit::icon::{self, Icon};
use crate::kit::{self, theme};
use crate::nav::{self, Zoom};
use crate::{edit, info, timefmt};
use gpui::{prelude::*, px, AnyElement, Context, Entity, Window};
use project::PPQ;

/// A toolbar display that types: a click turns it into a text field in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field { Position, Bpm, Sig, LoopStart, LoopLen }

/// What the toolbar and the navigation keys keep.
pub struct Tb {
    pub grid: Grid,
    pub nudge: Nudge,
    /// Follow Playback: the page turns when the playhead leaves the window.
    pub follow: bool,
    pub hist: nav::History,
    /// Zoom Toggle's way back.
    pub toggled: Option<Zoom>,
    pub edit: Option<(Field, Entity<TextField>)>,
    /// Play Selection: where the selected time starts and ends (beats), while it plays once.
    pub play_sel: Option<(f64, f64)>,
    /// The mouse's moving around, Stop Returns (timeline_nav.rs).
    pub nav: super::timeline_nav::Nav,
}

impl Default for Tb { fn default() -> Tb { Tb::load() } }

impl Tb {
    /// This person's choices from last time (Snap and grid, Nudge, Follow Playback).
    pub fn load() -> Tb {
        Tb {
            grid: crate::prefs::get("snap").map(|v| Grid::from_json(&v)).unwrap_or_default(),
            nudge: crate::prefs::get("nudge").and_then(|v| v.as_str().and_then(Nudge::from_id)).unwrap_or_default(),
            follow: crate::prefs::get_bool("follow").unwrap_or(true),
            hist: Default::default(),
            toggled: None,
            edit: None,
            play_sel: None,
            nav: super::timeline_nav::Nav::load(),
        }
    }
}

const GAP: f32 = 16.0;
const ICON_W: f32 = theme::H_CTL_SM + 6.0;
const POS_W: f32 = 84.0;
const BPM_W: f32 = 56.0;
const SIG_W: f32 = 44.0;
const LOOP_W: f32 = 72.0;
const SNAP_W: f32 = 78.0;
const NUDGE_W: f32 = 76.0;

impl Timeline {
    // ---------- Snap, grid and Nudge ----------

    /// The grid edits snap to, in beats: the chosen one, or a tick while Snap is off.
    pub(super) fn grid_step(&self) -> f64 { self.tb.grid.snap_step(self.view.ppb, BEATS_PER_BAR) }
    /// The chosen grid in beats, or the zoom's own while Snap is off (for what needs real lines: Separate Clip on Grid, Nudge by Grid).
    pub(super) fn grid_or_auto(&self) -> f64 { self.tb.grid.step(self.view.ppb, BEATS_PER_BAR).unwrap_or_else(|| edit::grid_step(self.view.ppb)) }
    /// One Nudge in beats.
    pub(super) fn nudge_beats(&self) -> f64 { self.tb.nudge.beats(self.grid_or_auto(), self.data.project.bpm) }
    fn set_grid(&mut self, g: Grid, cx: &mut Context<Self>) {
        self.tb.grid = g;
        crate::prefs::set("snap", g.to_json());
        self.status(if g.on { format!("Snap: grid {}", g.label()) } else { "Snap off".to_string() });
        cx.notify();
    }
    pub(super) fn snap_toggle(&mut self, cx: &mut Context<Self>) { let g = self.tb.grid.toggle_snap(); self.set_grid(g, cx) }
    pub(super) fn grid_narrower(&mut self, cx: &mut Context<Self>) { let g = self.tb.grid.narrower(); self.set_grid(g, cx) }
    pub(super) fn grid_wider(&mut self, cx: &mut Context<Self>) { let g = self.tb.grid.wider(); self.set_grid(g, cx) }
    pub(super) fn grid_triplet(&mut self, cx: &mut Context<Self>) { let g = self.tb.grid.toggle_triplet(); self.set_grid(g, cx) }
    fn set_nudge(&mut self, n: Nudge, cx: &mut Context<Self>) {
        self.tb.nudge = n;
        crate::prefs::set("nudge", n.id().into());
        cx.notify();
    }

    // ---------- Zoom, fit and following ----------

    fn lanes_width(&self) -> f64 { (self.area.get().2 - self.view.lanes_x()).max(1.0) as f64 }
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
        let span = self.lanes_width() / z.ppb;
        let p = self.position();
        let anchor = if (z.x_beats..=z.x_beats + span).contains(&p) { p } else { z.x_beats + span / 2.0 };
        self.tb.hist.note(z);
        let n = nav::zoom_at(z, anchor, factor, MIN_PPB, self.max_ppb());
        self.show_zoom(n, cx);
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
        crate::prefs::set("follow", self.tb.follow.into());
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
    /// While playing, the page turns when the playhead leaves the window (unless Follow Playback is off).
    pub(super) fn follow_playhead(&mut self) {
        if !self.tb.follow { return; }
        let span = self.lanes_width() / self.view.ppb;
        if let Some(x) = nav::page_follow(self.view.x_beats, span, self.view.playhead) { self.view.x_beats = x; }
    }

    // ---------- Going places ----------

    pub(super) fn go_to_end(&mut self, cx: &mut Context<Self>) { self.relocate(self.end_of_project()); cx.notify(); }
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
    /// The Stop button: stops; stopped already, goes back to the start.
    fn stop_button(&mut self, cx: &mut Context<Self>) {
        if self.want_playing || self.rec.is_some() || self.midi_rec.is_some() { self.play_stop(cx); } else { self.relocate(0.0); }
        cx.notify();
    }

    // ---------- Typed displays ----------

    fn map(&self, cx: &gpui::App) -> Option<project::tempo::TempoMap> { self.doc.as_ref()?.read(cx).song.tempo.clone() }
    /// The words each display shows.
    fn tb_text(&self, f: Field, cx: &gpui::App) -> String {
        let Some(m) = self.map(cx) else { return String::new() };
        match f {
            Field::Position => timefmt::pos(&m, self.position() * PPQ),
            Field::Bpm => format!("{} BPM", crate::tempo_track::fmt_bpm(m.bpm_at(self.position() * PPQ))),
            Field::Sig => { let (n, d) = m.sig_at(self.position() * PPQ); format!("{n}/{d}") }
            Field::LoopStart => timefmt::pos(&m, self.looped.s * PPQ),
            Field::LoopLen => timefmt::length(&m, self.looped.s * PPQ, (self.looped.e - self.looped.s) * PPQ),
        }
    }
    /// What the field starts with when typed in (no unit).
    fn tb_value(&self, f: Field, cx: &gpui::App) -> String { self.tb_text(f, cx).trim_end_matches(" BPM").to_string() }
    pub(super) fn tb_open(&mut self, f: Field, window: &mut Window, cx: &mut Context<Self>) {
        let (label, value) = (match f { Field::Position => "Position", Field::Bpm => "Tempo in BPM", Field::Sig => "Signature, as 7/8", Field::LoopStart => "Loop start", Field::LoopLen => "Loop length" }, self.tb_value(f, cx));
        let field = cx.new(|cx| { let mut t = TextField::new(label, cx); t.set_text(value, cx); t.select_whole(cx); t });
        self._subs.push(cx.subscribe(&field, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => { this.tb.edit = None; this.tb_apply(f, s, cx); }
                FieldEvent::Cancel => this.tb.edit = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&h, cx);
        self.tb.edit = Some((f, field));
        cx.notify();
    }
    fn tb_apply(&mut self, f: Field, s: &str, cx: &mut Context<Self>) {
        if s.trim().is_empty() { return; }
        let Some(m) = self.map(cx) else { return };
        match f {
            Field::Position => match timefmt::parse_pos(&m, s) { Some(t) => self.relocate(t / PPQ), None => self.status("Type a position as bars.beats.sixteenths, like 17.2.3") },
            Field::Bpm => match crate::tempo_track::parse_bpm(s) {
                Ok(b) => { self.write("Tempo", cx, |e| e.set_tempo(b, 0.0)); }
                Err(e) => self.status(e),
            },
            Field::Sig => match crate::tempo_track::parse_sig(s) {
                Ok((n, d)) => { self.write("Time Signature", cx, |e| e.set_sig(n, d)); }
                Err(e) => self.status(e),
            },
            Field::LoopStart => match timefmt::parse_pos(&m, s) {
                Some(t) => { if let Some(l) = self.looped.edge(true, t / PPQ, BEATS_PER_BAR) { self.set_loop(l, true, cx); } }
                None => self.status("Type the loop's start as bars.beats.sixteenths"),
            },
            Field::LoopLen => {
                let st = self.looped.s * PPQ;
                match timefmt::parse_bars(s, m.ticks_per_bar_at(st), m.beat_ticks_at(st), true).filter(|l| *l > 0.0) {
                    Some(len) => { let l = crate::looping::Loop { on: self.looped.on || !self.looped.has(), s: self.looped.s, e: self.looped.s + len / PPQ }; self.set_loop(l, true, cx); }
                    None => self.status("Type the loop's length as bars.beats.sixteenths, like 4.0.0"),
                }
            }
        }
    }
    fn tb_field(&self, f: Field, idx: usize, w: f32, words: &'static str, cx: &mut Context<Self>) -> AnyElement {
        if let Some((open, field)) = self.tb.edit.as_ref().filter(|(o, _)| *o == f) {
            let _ = open;
            return div_w(w).child(field.clone()).into_any_element();
        }
        let text = self.tb_text(f, cx);
        info::tip(
            gpui::div().id(("tb-field", idx)).flex().flex_none().items_center().justify_center().min_w(px(w)).h(px(theme::H_CTL_SM)).px(theme::sp(1.5))
                .rounded(px(theme::R2)).bg(theme::c(theme::FILL_3)).text_size(px(theme::T_SM)).whitespace_nowrap().cursor_text().child(text)
                .on_click(cx.listener(move |this, _, window, cx| this.tb_open(f, window, cx))),
            words,
        ).into_any_element()
    }

    // ---------- Drawing ----------

    /// The toolbar's items that fit in `room`, most important first (editor_core::toolbar).
    pub(super) fn tb_items(&self, room: f32, widths: [f32; 4], picture: bool, recording: bool) -> Vec<&'static str> {
        use crate::toolbar::Item;
        let [name_w, status_w, meter_w, info_w] = widths;
        let it = |id, w: f32| Item { id, w: w + GAP };
        let mut items = vec![it("name", name_w)];
        if self.doc.is_some() {
            items.push(it("transport", ICON_W * if recording { 3.0 } else { 2.0 } + 8.0));
            if self.toolbar_only { items.push(it("launchq", 150.0)); } // Session View: Launch Quantize before the editing items
            items.extend([
                it("position", POS_W), it("strip", ICON_W * 4.0 + 6.0), it("snap", SNAP_W + 4.0 + 80.0), it("bpm", BPM_W), it("sig", SIG_W),
                it("nudge", 46.0 + NUDGE_W), it("loop", ICON_W + 2.0 * LOOP_W + 8.0),
            ]);
            if picture { items.push(it("picture", 72.0)); }
            if self.launcher_on && !self.toolbar_only { items.push(it("launchq", 150.0)); }
        }
        items.extend([it("status", status_w), it("meter", meter_w), it("info", info_w)]);
        crate::toolbar::shown(&items, room, if self.doc.is_some() { 2 } else { 1 })
    }

    pub(super) fn tb_left(&self, on: &[&str], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut v: Vec<AnyElement> = vec![];
        if on.contains(&"snap") {
            let me = cx.entity().downgrade();
            let mut sel = kit::Select::new("tb-grid", self.tb.grid.id()).width(80.0);
            for (id, label) in Grid::options() { sel = sel.option(id, label); }
            let g = self.tb.grid;
            v.push(
                gpui::div().flex_none().flex().items_center().gap(theme::sp(1.))
                    .child(kit::Push::new("tb-snap", "Snap").small().tone(if g.on { kit::Tone::Lit } else { kit::Tone::Plain })
                        .on_click(cx.listener(|this, _, _, cx| this.snap_toggle(cx))))
                    .child(sel.on_change(move |id, _, cx| { let id = id.to_string(); me.update(cx, |t, cx| { let g = t.tb.grid.with_id(&id).map(|g| Grid { on: true, ..g }); if let Some(g) = g { t.set_grid(g, cx); } }).ok(); }))
                    .into_any_element(),
            );
        }
        if on.contains(&"nudge") {
            let me = cx.entity().downgrade();
            let mut sel = kit::Select::new("tb-nudge", self.tb.nudge.id()).width(NUDGE_W);
            for n in crate::grid::NUDGES { sel = sel.option(n.id(), n.label()); }
            v.push(
                gpui::div().flex_none().flex().items_center().gap(theme::sp(1.))
                    .child(gpui::div().flex_none().text_color(theme::c(theme::FG_2)).child("Nudge"))
                    .child(sel.on_change(move |id, _, cx| { if let Some(n) = Nudge::from_id(id) { me.update(cx, |t, cx| t.set_nudge(n, cx)).ok(); } }))
                    .into_any_element(),
            );
        }
        v
    }

    /// The centre: Play, Stop, Record, the loop and the typed displays.
    pub(super) fn tb_center(&self, on: &[&str], recording: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut v: Vec<AnyElement> = vec![];
        if on.contains(&"transport") {
            let mut row = gpui::div().flex_none().flex().items_center().gap(theme::sp(1.))
                .child(info::tip(icon::button("tb-play", Icon::Play, "Play", self.want_playing, false), "Play (Space): from the selected time, the insert line or the playhead")
                    .on_click(cx.listener(|this, _, _, cx| { if !this.want_playing { this.play_stop(cx); } cx.notify() })))
                .child(info::tip(icon::button("tb-stop", Icon::Stop, "Stop", false, false), "Stop (Space). Stopped, it goes back to the start")
                    .on_click(cx.listener(|this, _, _, cx| this.stop_button(cx))));
            if recording {
                row = row.child(info::tip(icon::button("tb-record", Icon::Record, if self.rec.is_some() { "Stop Recording" } else { "Record" }, false, self.rec.is_some()), "Record (R): a take on the track with Record Enable")
                    .on_click(cx.listener(|this, _, _, cx| { this.record(cx); cx.notify() })));
            }
            v.push(row.into_any_element());
        }
        if on.contains(&"loop") {
            v.push(
                gpui::div().flex_none().flex().items_center().gap(theme::sp(1.))
                    .child(info::tip(icon::button("tb-loop", Icon::Loop, "Loop Playback", self.looped.heard(), false), "Loop Playback (L): the selected time loops, or the loop goes on and off")
                        .on_click(cx.listener(|this, _, _, cx| this.loop_selection(cx))))
                    .child(self.tb_field(Field::LoopStart, 3, LOOP_W, "Loop Start: click to type bars.beats.sixteenths", cx))
                    .child(self.tb_field(Field::LoopLen, 4, LOOP_W, "Loop Length: click to type bars.beats.sixteenths", cx))
                    .into_any_element(),
            );
        }
        if on.contains(&"position") { v.push(self.tb_field(Field::Position, 0, POS_W, "Position: click to type bars.beats.sixteenths (Option+G)", cx)); }
        if on.contains(&"bpm") { v.push(self.tb_field(Field::Bpm, 1, BPM_W, "Tempo: click to type BPM", cx)); }
        if on.contains(&"sig") { v.push(self.tb_field(Field::Sig, 2, SIG_W, "Time signature: click to type, as 7/8", cx)); }
        v
    }

    /// The right-hand strip: Comments, History, Share, Export, Import.
    pub(super) fn tb_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        // The Comments button counts the threads with something new (its New line sits in the Chat).
        let unread = self.doc.as_ref().map_or(0, |d| d.read(cx).unread());
        gpui::div().flex_none().flex().items_center().gap(theme::sp(1.))
            .child(gpui::div().relative().flex_none()
                .child(info::tip(icon::button("tb-comments", Icon::Comment, "Comments", false, false), "Comments: the project's chat and pins")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ToolbarEvent::Side("chat")))))
                .when(unread > 0, |d| d.child(
                    gpui::div().absolute().top(theme::sp(-0.5)).right(theme::sp(-0.5)).px(theme::sp(1.)).rounded_full().bg(theme::c(theme::FILL_4))
                        .text_size(px(theme::T_XS)).text_color(theme::c(theme::WHITE)).child(unread.to_string()))))
            .child(info::tip(icon::button("tb-history", Icon::History, "History", false, false), "History: versions and undo steps")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ToolbarEvent::Side("versions")))))
            .child(info::tip(icon::button("tb-share", Icon::Share, "Share", false, false), "Share: put the project online and invite people")
                .on_click(|_, window, cx| window.dispatch_action(Box::new(commands::Share), cx)))
            .child(info::tip(icon::button("tb-export", Icon::Export, "Export", false, false), "Export: a mix or stems")
                .on_click(|_, window, cx| window.dispatch_action(Box::new(commands::Export), cx)))
            .child(info::tip(icon::button("tb-import", Icon::Import, "Import", false, false), "Import: audio files onto new tracks (Cmd+Shift+I)")
                .on_click(|_, window, cx| window.dispatch_action(Box::new(commands::ImportAudio), cx)))
            .into_any_element()
    }
}

fn div_w(w: f32) -> gpui::Div { gpui::div().flex_none().w(px(w)) }
