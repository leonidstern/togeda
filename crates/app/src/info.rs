//! The info bar along the window's bottom edge (Live's Info View; web ui/InfoBar.tsx, info.ts). On the left, in full
//! words, the drag in progress, else what the pointer is over: on the timeline (`Over`, `words`) or a control that
//! carries words (`tip`). On the right: where the pointer is on the timeline, the selection's Start, End and Length,
//! the engine, whether the project is saved, and the Arrangement | Session switch. "?" hides the left side's words.
//! Leo calls it the "text bar"; design rule 7 (no hover-only information) relies on it.
use crate::kit::glyph::Fit as _;
use crate::kit::theme;
use crate::panels::state::Doc;
use crate::timefmt;
use gpui::{App, Context, Entity, Global, Window, div, prelude::*, px};
use project::tempo::PPQ;
use project::Song;

/// What the bar shows, written by whoever knows it (the timeline on each pointer move, controls on hover) and read
/// by the bar, which observes it. Setting the same words again doesn't redraw anything.
#[derive(Default, Clone)]
pub struct Info {
    canvas: String,
    dom: String,
    drag: String,
    /// "Pointer 5.2.1" while the pointer is over the timeline.
    pub pointer: String,
    /// The engine's state ("Audio ready", "No audio: …").
    pub audio: String,
    /// The Session View shows instead of the arrangement.
    pub session: bool,
    /// MIDI Map mode is on (its button in the bar is lit).
    pub midi_map: bool,
    /// "Loading audio: 3 of 12 files" while the app reads the project's sounds, and "Uploading 2 files, 40%" while
    /// the app sends the project's audio up ("" when there is none).
    pub loading: String,
    pub uploading: String,
    /// "?" turned the left side's words off (kept per person).
    hidden: bool,
    /// Why a field refused what was typed (a tempo of "abc"), while that field stays open: it beats every other
    /// word, by the field that has the keyboard (inputs audit 17a, Leo 2026-12-05: it was a toast far below).
    refused: String,
}
impl Global for Info {}

impl Info {
    pub fn init(cx: &mut App) {
        cx.set_global(Info { hidden: crate::prefs::get_bool("infoHelp") == Some(false), ..Default::default() });
    }
    /// The left side's words: a drag, else a control, else the timeline.
    pub fn text(&self) -> &str {
        if !self.refused.is_empty() { &self.refused } else if !self.drag.is_empty() { &self.drag } else if !self.dom.is_empty() { &self.dom } else { &self.canvas }
    }
    pub fn help(&self) -> bool { !self.hidden }
}

fn put(cx: &mut App, f: impl FnOnce(&mut Info) -> bool) {
    if !cx.has_global::<Info>() { return; }
    // Only a real change goes through `update_global`, which wakes the bar.
    let mut probe = cx.global::<Info>().clone();
    if f(&mut probe) { cx.update_global::<Info, _>(|i, _| *i = probe); }
}
fn swap(slot: &mut String, t: &str) -> bool { if slot == t { false } else { *slot = t.to_string(); true } }

/// The timeline's words for what the pointer is over ("" when it left).
pub fn canvas(cx: &mut App, t: &str) { put(cx, |i| swap(&mut i.canvas, t)) }
/// A control's words while the pointer is over it.
pub fn dom(cx: &mut App, t: &str) { put(cx, |i| swap(&mut i.dom, t)) }
/// Why the open field refused what was typed ("" once it is fixed or closed).
pub fn refused(cx: &mut App, t: &str) { put(cx, |i| swap(&mut i.refused, t)) }
/// The drag in progress ("" when it ends).
pub fn drag(cx: &mut App, t: &str) { put(cx, |i| swap(&mut i.drag, t)) }
pub fn pointer(cx: &mut App, t: &str) { put(cx, |i| swap(&mut i.pointer, t)) }
pub fn audio(cx: &mut App, t: &str) { put(cx, |i| swap(&mut i.audio, t)) }
/// The loading and upload lines (web InfoBar.tsx `AudioLoadInfo`).
pub fn loads(cx: &mut App, loading: &str, uploading: &str) { put(cx, |i| swap(&mut i.loading, loading) | swap(&mut i.uploading, uploading)) }
pub fn midi_map(cx: &mut App, on: bool) { put(cx, |i| { let c = i.midi_map != on; i.midi_map = on; c }) }
pub fn session(cx: &mut App, on: bool) { put(cx, |i| { let c = i.session != on; i.session = on; c }) }
/// "?": the left side's words on or off.
pub fn toggle_help(cx: &mut App) {
    put(cx, |i| { i.hidden = !i.hidden; true });
    let on = cx.global::<Info>().help();
    crate::prefs::set("infoHelp", on.into());
}

/// Gives an element words for the bar while the pointer is over it (the web's `data-info`).
pub fn tip(d: gpui::Stateful<gpui::Div>, words: impl Into<String>) -> gpui::Stateful<gpui::Div> {
    let words: String = words.into();
    // While `shots` records, also by its info-bar words (crate::targets): controls with no other name.
    crate::targets::mark(d, &words, "words").on_hover(hover(words))
}

/// The hover listener behind `tip`, for an element that sets its own `on_hover` chain.
pub fn hover(words: impl Into<String>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let words: String = words.into();
    move |over, _, cx| if *over { dom(cx, &words) } else if cx.try_global::<Info>().is_some_and(|i| i.dom == words) { dom(cx, "") }
}

// ---------- the timeline's words ----------

/// What the pointer is over on the timeline, as the words need it (positions in ticks).
#[derive(Clone, Debug, PartialEq)]
pub enum Over {
    /// The ruler's bar numbers at a tick.
    Ruler { tick: f64 },
    /// The section strip: section `i` (its name, tick, locked to its time), or `i` usize::MAX for an empty spot at `tick`.
    Section { i: usize, name: String, tick: f64, lock: bool },
    /// The play strip under the bar numbers: on a loop end (`Some(true)`), inside the loop (`Some(false)`), or not.
    PlayStrip { tick: f64, on_loop: Option<bool> },
    /// A track header: its name, and the knob under the pointer (Some(true) pan, Some(false) volume).
    Header { name: String, knob: Option<bool> },
    /// A clip: name, start and end in ticks, which part of it.
    Clip { name: String, s: f64, e: f64, zone: crate::edit::Zone, midi: bool },
    /// A track's lane with no clip under the pointer.
    Lane,
    /// Words someone else already wrote (the automation lanes, the clip launcher).
    Said(String),
    Nothing,
}

/// The words for `o` (main.tsx hoverText), positions through the song's tempo map.
pub fn words(o: &Over, song: &Song, can_edit: bool) -> String {
    let Some(map) = song.tempo.as_ref() else { return String::new() };
    let at = |t: f64| timefmt::pos(map, t);
    use crate::edit::Zone;
    match o {
        Over::Ruler { tick } => format!("Bar numbers at {}: click plays from there (playing: jumps there at the next Launch Quantize step) · drag down to zoom in, up to zoom out, sideways to scroll · double-click fits the project", at(*tick)),
        Over::Section { i: usize::MAX, .. } => if can_edit { "Section strip: double-click to add a section here".into() } else { "Sections".into() },
        Over::Section { i, name, tick, lock } => format!("Section {} “{name}” at {}: click to go there{}{}", i + 1, at(*tick),
            if can_edit { " · drag to move it · double-click to rename · Option-click to delete · right-click: color and Lock to Time" } else { "" },
            if *lock { " · locked to its time: a tempo change doesn't move it" } else { "" }),
        Over::PlayStrip { tick, on_loop } => format!("Play strip at {}: {}", at(*tick), match on_loop {
            Some(true) => "drag to move this end of the loop · click to play from here",
            Some(false) => "drag to move the loop · click to play from here · L turns it on or off",
            None => "click to play from here · hold and drag to draw a loop · I and O set its ends",
        }),
        Over::Header { name, knob: Some(true) } => format!("{name}'s pan: drag up or down · Shift: fine · double-click: center"),
        Over::Header { name, knob: Some(false) } => format!("{name}'s volume: drag up or down · Shift: fine · double-click: 0 dB"),
        Over::Header { name, knob: None } => format!("Track {name}: click to select it · right-click for the track's menu"),
        Over::Clip { name, s, e, zone, midi } => {
            let where_ = format!("“{name}” {} to {}", at(*s), at(*e));
            if !can_edit { return where_; }
            match zone {
                Zone::CurveIn | Zone::CurveOut => format!("{where_} · fade curve: drag up or down to bend it · double-click: straight"),
                Zone::Crossfade => format!("{where_} · crossfade: drag up or down to bend both curves"),
                Zone::FadeIn | Zone::FadeOut => format!("{where_} · drag to set its fade {}", if *zone == Zone::FadeIn { "in" } else { "out" }),
                Zone::EdgeL | Zone::EdgeR => format!("{where_} · drag to trim the {} · Option-drag where two clips meet: roll the edit · Cmd: off the grid", if *zone == Zone::EdgeL { "start" } else { "end" }),
                Zone::Loop => format!("{where_} · loop corner: drag right to repeat the clip end to end, the last repeat cut short · Cmd: off the grid"),
                Zone::Name => format!("{where_} · name bar: drag to move · Option-drag to copy · Cmd: off the grid · right-click for more"),
                Zone::Body if *midi => format!("{where_} · click to select it and edit its notes below · right-click for more"),
                Zone::Body => format!("{where_} · click to select it · the name bar moves it · right-click for more"),
            }
        }
        Over::Lane => if can_edit { "Track lane: drop audio files here · right-click for more".into() } else { String::new() },
        Over::Said(s) => s.clone(),
        Over::Nothing => String::new(),
    }
}

/// The drag's words: a move by how much, or a trim to where.
pub fn drag_words(song: &Song, plan: &crate::edit::Plan, n: usize, copy: bool) -> String {
    let Some(map) = song.tempo.as_ref() else { return String::new() };
    match plan {
        crate::edit::Plan::Move { dbeats, dtracks } => {
            let t = dbeats * PPQ;
            let by = format!("{}{}", if t < 0.0 { "−" } else { "+" }, timefmt::length(map, 0.0, t.abs()));
            let rows = match *dtracks { 0 => String::new(), d => format!(", {} track{} {}", d.abs(), if d.abs() == 1 { "" } else { "s" }, if d > 0 { "down" } else { "up" }) };
            let what = if n == 1 { "1 clip".to_string() } else { format!("{n} clips") };
            format!("{} {what} by {by}{rows} · Option: copy · Cmd: off the grid", if copy { "Copying" } else { "Moving" })
        }
        crate::edit::Plan::Trim { left, edge } => format!("Trimming the {} to {} · Cmd: off the grid", if *left { "start" } else { "end" }, timefmt::pos(map, edge * PPQ)),
        crate::edit::Plan::Bend { fade_in, shape } => {
            let b = crate::gain_env::bend_value(shape);
            format!("Fade {} curve: {} · Shift: finer · double-click: straight", if *fade_in { "in" } else { "out" }, if b == 0.0 { "straight".to_string() } else { format!("{} start ({})", if b > 0.0 { "fast" } else { "slow" }, editor_core::typo::signed(b, 2)) })
        }
        crate::edit::Plan::XBend { shape } => format!("Crossfade curves: {} · Shift: finer", match shape {
            project::Shape::Eqp => "equal power".to_string(),
            project::Shape::Lin => "equal gain".to_string(),
            project::Shape::Bend(b) => format!("{} where they cross ({})", if *b > 0.0 { "louder" } else { "quieter" }, editor_core::typo::signed(*b, 2)),
        }),
        crate::edit::Plan::Slip { dbeats } => format!("Audio {} by {} inside the clip: its edges and fades stay", if *dbeats >= 0.0 { "later" } else { "earlier" }, timefmt::length(map, 0.0, (dbeats.abs() * PPQ).round())),
        crate::edit::Plan::Roll { left, edge } => format!("Rolling the edit to {}: the clip {} follows · Cmd: off the grid", timefmt::pos(map, edge * PPQ), if *left { "before it" } else { "after it" }),
        crate::edit::Plan::Repeat { end } => format!("Repeating the clip up to {} · Cmd: off the grid", timefmt::pos(map, end * PPQ)),
        crate::edit::Plan::Stretch { left, edge } => format!("Stretching the {} to {} · Cmd: off the grid", if *left { "start" } else { "end" }, timefmt::pos(map, edge * PPQ)),
        crate::edit::Plan::Fade { fade_in, beats } => format!("Fade {} {} ms", if *fade_in { "In" } else { "Out" }, (beats * 60_000.0 / map.bpm_at(0.0)).round()),
    }
}

/// The selection's part of the bar: (what, start, end, length, duration) for the selected clips, None without one.
pub fn selection(song: &Song, ids: &[String]) -> Option<(String, String, String, String, String)> {
    let map = song.tempo.as_ref()?;
    let (mut n, mut name, mut s, mut e) = (0usize, String::new(), f64::INFINITY, f64::NEG_INFINITY);
    for c in project::clips_of(song, ids) {
        if n == 0 { name = c.name.clone(); }
        n += 1;
        s = s.min(c.span.s);
        e = e.max(c.end_tick);
    }
    if n == 0 || e <= s { return None; }
    let what = if n == 1 { format!("Clip {name}").trim().to_string() } else { format!("{n} Clips") };
    let dur = timefmt::secs(map, song.rate, e) - timefmt::secs(map, song.rate, s);
    Some((what, timefmt::pos(map, s), timefmt::pos(map, e), timefmt::length(map, s, e - s), timefmt::time(dur)))
}

/// Selected time's part of the bar, as `selection`'s.
pub fn time_selection(song: &Song, s: f64, e: f64) -> Option<(String, String, String, String, String)> {
    let map = song.tempo.as_ref()?;
    if e <= s { return None; }
    let dur = timefmt::secs(map, song.rate, e) - timefmt::secs(map, song.rate, s);
    Some(("Time Selection".into(), timefmt::pos(map, s), timefmt::pos(map, e), timefmt::length(map, s, e - s), timefmt::time(dur)))
}

// ---------- the bar ----------

pub struct InfoBar {
    doc: Option<Entity<Doc>>,
    /// The selected time's Start, End or Length being typed (Pro Tools): the field, and why the last try failed.
    edit: Option<(crate::navgrab::RangeEdit, Entity<crate::kit::field::TextField>)>,
    err: Option<String>,
}

impl InfoBar {
    pub fn new(doc: Option<Entity<Doc>>, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Info>(|_, cx| cx.notify()).detach();
        if let Some(d) = &doc { cx.observe(d, |_, _, cx| cx.notify()).detach(); }
        InfoBar { doc, edit: None, err: None }
    }

    /// Which of Start, End or Length is being typed, if one is (the scripts' `typing`).
    pub fn typing(&self) -> Option<&'static str> {
        self.edit.as_ref().map(|(w, _)| match w { crate::navgrab::RangeEdit::Start => "start", crate::navgrab::RangeEdit::End => "end", crate::navgrab::RangeEdit::Length => "length" })
    }
    /// A double-click on Start, End or Length of selected time: it turns into a field with the number in it.
    fn open_edit(&mut self, which: crate::navgrab::RangeEdit, window: &mut Window, cx: &mut Context<Self>) {
        use crate::kit::field::{FieldEvent, TextField};
        let Some(doc) = self.doc.clone() else { return };
        let (label, text) = {
            let d = doc.read(cx);
            let (Some(r), Some(map)) = (&d.range, &d.song.tempo) else { return };
            match which {
                crate::navgrab::RangeEdit::Start => ("Start", timefmt::pos(map, r.s)),
                crate::navgrab::RangeEdit::End => ("End", timefmt::pos(map, r.e)),
                crate::navgrab::RangeEdit::Length => ("Length", timefmt::length(map, r.s, r.e - r.s)),
            }
        };
        let field = cx.new(|cx| { let mut t = TextField::new(label, cx); t.inline(crate::kit::theme::T_XS, 18.0); t.digits = true; t.set_text(text, cx); t.select_whole(cx); t });
        cx.subscribe(&field, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => { if this.apply_edit(which, s, cx) { this.edit = None; } }
                FieldEvent::Cancel => { this.edit = None; this.err = None; }
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }).detach();
        window.focus(&gpui::Focusable::focus_handle(field.read(cx), cx), cx);
        self.err = None;
        self.edit = Some((which, field));
        cx.notify();
    }
    /// "Start: 17.2.1": with selected time a double-click types it (the clips' own are read only).
    fn typed_part(&self, which: crate::navgrab::RangeEdit, label: &'static str, value: &str, typing: bool, editing: &Option<(crate::navgrab::RangeEdit, Entity<crate::kit::field::TextField>)>, cx: &mut Context<Self>) -> gpui::AnyElement {
        if let Some((_, field)) = editing.as_ref().filter(|(w, _)| *w == which && typing) {
            return div().flex_none().flex().items_center().gap(theme::sp(1.)).child(format!("{label}:")).child(div().w(theme::sp(24.)).child(field.clone())).into_any_element();
        }
        let text = format!("{label}: {value}");
        if !typing { return div().child(text).into_any_element(); }
        let id: &'static str = match which { crate::navgrab::RangeEdit::Start => "info-start", crate::navgrab::RangeEdit::End => "info-end", crate::navgrab::RangeEdit::Length => "info-length" };
        let words = match which {
            crate::navgrab::RangeEdit::Start => "Where the time selection starts: double-click to type a new start",
            crate::navgrab::RangeEdit::End => "Where the time selection ends: double-click to type a new end",
            crate::navgrab::RangeEdit::Length => "How long the time selection is, in bars.beats.sixteenths: double-click to type a new length",
        };
        tip(div().id(id).debug_selector(|| id.to_string()).child(text).on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| if crate::kit::types_on_click(ev) { this.open_edit(which, window, cx) })), words).into_any_element()
    }
    /// Typed words become the selected time's new ends. False (with the reason shown) when they don't read.
    fn apply_edit(&mut self, which: crate::navgrab::RangeEdit, s: &str, cx: &mut Context<Self>) -> bool {
        use crate::navgrab::{typed_range, RangeEdit};
        let Some(doc) = self.doc.clone() else { return true };
        let (r, map) = { let d = doc.read(cx); (d.range.clone(), d.song.tempo.clone()) };
        let (Some(r), Some(map)) = (r, map) else { return true };
        let t = match which {
            RangeEdit::Length => timefmt::parse_bars(s, map.ticks_per_bar_at(r.s), map.beat_ticks_at(r.s), true).filter(|l| *l > 0.0),
            _ => timefmt::parse_pos(&map, s),
        };
        let Some(t) = t else {
            self.err = Some(format!("Couldn't read “{}”: type bars.beats.sixteenths, such as {}.", s.trim(), if which == RangeEdit::Length { "2.0.0" } else { "17.2.3" }));
            return false;
        };
        match typed_range(r.s, r.e, which, t) {
            Ok((s0, e0)) => {
                doc.update(cx, |d, cx| d.set_range(Some(crate::ranges::TimeRange { s: s0, e: e0, tracks: r.tracks.clone() }), cx));
                self.err = None;
                true
            }
            Err(e) => { self.err = Some(e.to_string()); false }
        }
    }
}

/// One of the bar's words, never cut: the bar gives way on the left (its own words) first.
fn part(s: impl Into<gpui::SharedString>) -> gpui::Div { div().flex_none().whitespace_nowrap().child(s.into()) }

impl Render for InfoBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let typing = self.doc.as_ref().is_some_and(|d| d.read(cx).range.is_some());
        let (editing, err) = (self.edit.clone(), self.err.clone());
        let info = cx.global::<Info>();
        use crate::kit::icon::Icon;
        let (pointer, audio, in_session, help, midi_map) = (info.pointer.clone(), info.audio.clone(), info.session, info.help(), info.midi_map);
        let (loading, uploading) = (info.loading.clone(), info.uploading.clone());
        let text = if help {
            let t = info.text().to_string();
            if !t.is_empty() { t } else { "Point at anything to see what it does. Press ? to hide this help.".into() }
        } else { String::new() };
        let (sel, saved) = match &self.doc {
            Some(d) => {
                let d = d.read(cx);
                let sel = match &d.range { Some(r) => time_selection(&d.song, r.s, r.e), None => selection(&d.song, d.selected_clips.ids()) };
                (sel, Some(if d.edit.read_only().is_some() { "Read-only: edits aren’t saved. File › Save As…" } else if d.edit.held().is_some() { "Not saved: another project’s file is in the way" } else if d.unsaved() { "Edited" } else { "Saved" }))
            }
            None => (None, None),
        };
        let typed: Vec<gpui::AnyElement> = match &sel {
            Some((_, s, e, len, _)) => {
                use crate::navgrab::RangeEdit::{End, Length, Start};
                vec![self.typed_part(Start, "Start", s, typing, &editing, cx), self.typed_part(End, "End", e, typing, &editing, cx), self.typed_part(Length, "Length", len, typing, &editing, cx)]
            }
            None => vec![],
        };
        div()
            .id("info-bar")
            .h(theme::sp(6.))
            .flex_none()
            .flex()
            .items_center()
            .gap(theme::sp(4.))
            .px(theme::sp(3.))
            .bg(theme::c(theme::FILL_2))
            .border_t_1()
            .border_color(crate::kit::line::clear()).child(crate::kit::line::edge(crate::kit::line::Side::Top)) // kit::line: the debossed line on top
            .text_size(px(theme::T_XS))
            .text_color(theme::c(theme::FG_2))
            .min_w_0()
            .overflow_hidden()
            // Its own words wrap to a second line only when there is no room at all; the right side never shrinks.
            .child(div().id("info-text").flex_1().min_w_0().name_line().child(text))
            .when(!pointer.is_empty(), |d| d.child(part(pointer)))
            .when_some(sel, |d, (what, _, _, _, dur)| d.child(
                div().id("info-sel").flex_none().flex().gap(theme::sp(3.)).whitespace_nowrap()
                    .child(div().text_color(theme::c(theme::FG)).child(what))
                    .children(typed)
                    .child(format!("(Duration: {dur})"))
                    .children(err.map(|e| div().text_color(theme::c(theme::WARNING)).child(e))),
            ))
            .when(!uploading.is_empty(), |d| d.child(tip(div().id("info-upload").flex_none().whitespace_nowrap().child(uploading),
                "Your audio is still uploading: people listening can't hear it until it's up. Keep Togeda open until it's done.")))
            .when(!loading.is_empty(), |d| d.child(tip(div().id("info-loading").flex_none().whitespace_nowrap().child(loading),
                "The project's audio still coming in: Togeda reads each sound in Audio Files before it plays.")))
            // The Chat's way in (Leo 2026-12-02, rec 9 of the agent chat page: moved from the toolbar): "Chat", and how
            // many messages are new to you in the accent.
            .when_some(self.doc.as_ref().map(|d| d.read(cx).unread()), |d, unread| d.child(
                tip(div().id("info-chat").flex_none().flex().items_center().gap(theme::sp(1.)).px(theme::sp(1.5)).h(px(theme::H_CTL_XS)).rounded(px(theme::R2)).whitespace_nowrap()
                    .hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED)))
                    // The agents' sparkle in place of the word (Leo 2026-12-02); the info bar names it on hover.
                    .child(crate::kit::icon::glyph(crate::kit::icon::Icon::Sparkle, crate::kit::theme::ICON).text_color(theme::c(if unread > 0 { theme::ACCENT } else { theme::FG_2 })))
                    .when(unread > 0, |d| d.child(div().text_color(theme::c(theme::ACCENT)).child(format!("{unread} new")))),
                    if unread > 0 { format!("Chat: {unread} new · the project's messages, pins and asks (Show Comments)") } else { "Chat: the project's messages, pins and asks (Show Comments)".to_string() })
                    .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::ShowComments), cx))))
            // The app's state and Saved with their dots (web BridgeState and SyncStatus): green when ready and saved.
            .when(!audio.is_empty(), |d| { let ready = audio == "Audio ready"; d.child(dotted("info-bridge", ready.then_some(theme::LEVEL), audio)) })
            .child(icon_button("audio-toggle", Icon::Gauge, false, "Audio: output, buffer and latency, inputs and calibration, plug-ins")
                .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::ShowAudio), cx)))
            .when_some(saved, |d, s| d.child(dotted("sync", (s == "Saved").then_some(theme::LEVEL), s)))
            .child(div().flex_none().flex().items_center().gap(theme::sp(1.))
                .child(icon_button("midi-toggle", Icon::Midi, midi_map, "MIDI: your controllers, and MIDI Map Mode (Cmd+M) to map their knobs, faders and buttons")
                    .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::ShowMidi), cx)))
                .child(icon_button("info-feedback", Icon::Bug, false, "Send Feedback: tell the Togeda team which features you'd like and what should work better")
                    .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::SendFeedback), cx)))
                .child(icon_button("open-shortcuts", Icon::Keyboard, false, "Keyboard Shortcuts (Cmd+/): every key in Togeda.")
                    .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::KeyboardShortcuts), cx))))
            // Arrangement | Session as one icon at the bottom right (web ViewSwitch, Bitwig's view switch).
            .when(self.doc.is_some(), |d| d.child(
                icon_button(if in_session { "view-arrange" } else { "view-session" }, if in_session { Icon::ViewSession } else { Icon::ViewArrange }, false,
                    if in_session { "Session View: clips to launch and the mixer. Click (or Tab) for the Arrangement." } else { "Arrangement View: the song on a timeline. Click (or Tab) for Session View." })
                    .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::ToggleSessionView), cx)),
            ))
    }
}

/// A word with a status dot before it (web `Dot`): green, or the tertiary grey.
fn dotted(id: &'static str, color: Option<theme::Col>, words: impl Into<gpui::SharedString>) -> gpui::Stateful<gpui::Div> {
    div().id(id).flex_none().flex().items_center().gap(theme::sp(1.)).whitespace_nowrap()
        .child(div().flex_none().size(theme::sp(1.5)).rounded_full().bg(theme::c(color.unwrap_or(theme::FG_3))))
        .child(words.into())
}

/// An icon button of the info bar (web `iconButton`: 18 px square, 2 px corners, fg-2, lit blue while on).
fn icon_button(id: &'static str, icon: crate::kit::icon::Icon, on: bool, words: &'static str) -> gpui::Stateful<gpui::Div> {
    tip(
        div().id(id).flex_none().flex().items_center().justify_center().size(px(theme::H_CTL_XS)).rounded(px(theme::R2))
            .when(on, |d| d.bg(theme::c(theme::ACCENT)))
            .when(!on, |d| d.hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED))))
            .child(crate::kit::icon::glyph(icon, crate::kit::theme::ICON).text_color(theme::c(if on { theme::ON_ACCENT } else { theme::FG_2 }))),
        words,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::Zone;

    /// The fixture project's song (120 BPM, 4/4).
    pub(crate) fn song() -> std::rc::Rc<Song> {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Info").unwrap().togeda;
        crate::edit::EditDoc::open(&file, "t").unwrap().song()
    }

    #[test]
    fn the_timeline_says_what_is_under_the_pointer_in_full_words() {
        let s = song();
        let w = words(&Over::Clip { name: "Bass".into(), s: 0.0, e: PPQ * 8.0, zone: Zone::Name, midi: false }, &s, true);
        assert!(w.starts_with("“Bass” 1.1.1 to 3.1.1 · name bar: drag to move"), "{w}");
        assert_eq!(words(&Over::Ruler { tick: PPQ * 4.0 }, &s, true), "Bar numbers at 2.1.1: click plays from there (playing: jumps there at the next Launch Quantize step) · drag down to zoom in, up to zoom out, sideways to scroll · double-click fits the project");
        let w = words(&Over::Section { i: 0, name: "Verse".into(), tick: PPQ * 4.0, lock: true }, &s, true);
        assert!(w.starts_with("Section 1 “Verse” at 2.1.1: click to go there · drag to move it") && w.ends_with("a tempo change doesn't move it"), "{w}");
        assert_eq!(words(&Over::Clip { name: "Bass".into(), s: 0.0, e: PPQ, zone: Zone::EdgeL, midi: false }, &s, false), "“Bass” 1.1.1 to 1.2.1");
        let d = drag_words(&s, &crate::edit::Plan::Move { dbeats: -4.0, dtracks: 1 }, 2, true);
        assert_eq!(d, "Copying 2 clips by −1.0.0, 1 track down · Option: copy · Cmd: off the grid");
    }
}
