//! The info bar along the window's bottom edge (Live's Info View; web ui/InfoBar.tsx, info.ts). On the left, in full
//! words, the drag in progress, else what the pointer is over: on the timeline (`Over`, `words`) or a control that
//! carries words (`tip`). On the right: where the pointer is on the timeline, the selection's Start, End and Length,
//! the engine, whether the project is saved, and the Arrangement | Session switch. "?" hides the left side's words.
//! Leo calls it the "text bar"; design rule 7 (no hover-only information) relies on it.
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
    /// "?" turned the left side's words off (kept per person).
    hidden: bool,
}
impl Global for Info {}

impl Info {
    pub fn init(cx: &mut App) {
        cx.set_global(Info { hidden: crate::prefs::get_bool("infoHelp") == Some(false), ..Default::default() });
    }
    /// The left side's words: a drag, else a control, else the timeline.
    pub fn text(&self) -> &str {
        if !self.drag.is_empty() { &self.drag } else if !self.dom.is_empty() { &self.dom } else { &self.canvas }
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
/// The drag in progress ("" when it ends).
pub fn drag(cx: &mut App, t: &str) { put(cx, |i| swap(&mut i.drag, t)) }
pub fn pointer(cx: &mut App, t: &str) { put(cx, |i| swap(&mut i.pointer, t)) }
pub fn audio(cx: &mut App, t: &str) { put(cx, |i| swap(&mut i.audio, t)) }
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
    d.on_hover(move |over, _, cx| if *over { dom(cx, &words) } else if cx.global::<Info>().dom == words { dom(cx, "") })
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
        Over::Ruler { tick } => format!("Bar numbers at {}: click to move the playhead there", at(*tick)),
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
            format!("Fade {} curve: {} · Shift: finer · double-click: straight", if *fade_in { "in" } else { "out" }, if b == 0.0 { "straight".to_string() } else { format!("{} start ({}{:.2})", if b > 0.0 { "fast" } else { "slow" }, if b > 0.0 { "+" } else { "" }, b) })
        }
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
    let picked: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    for c in song.clips.iter().filter(|c| picked.contains(c.id.as_str())) {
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
}

impl InfoBar {
    pub fn new(doc: Option<Entity<Doc>>, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Info>(|_, cx| cx.notify()).detach();
        if let Some(d) = &doc { cx.observe(d, |_, _, cx| cx.notify()).detach(); }
        InfoBar { doc }
    }
}

/// One of the bar's words, never cut: the bar gives way on the left (its own words) first.
fn part(s: impl Into<gpui::SharedString>) -> gpui::Div { div().flex_none().whitespace_nowrap().child(s.into()) }

impl Render for InfoBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let info = cx.global::<Info>();
        let (pointer, audio, in_session, help, midi_map) = (info.pointer.clone(), info.audio.clone(), info.session, info.help(), info.midi_map);
        let text = if help {
            let t = info.text().to_string();
            if !t.is_empty() { t } else { "Point at anything to see what it does. Click ? to hide this help.".into() }
        } else { String::new() };
        let (sel, saved) = match &self.doc {
            Some(d) => {
                let d = d.read(cx);
                let sel = match &d.range { Some(r) => time_selection(&d.song, r.s, r.e), None => selection(&d.song, d.selected_clips.ids()) };
                (sel, Some(if d.dirty() { "Saving…" } else { "Saved" }))
            }
            None => (None, None),
        };
        let sw = |id: &'static str, label: &'static str, on: bool, words: &'static str| {
            let b = div().id(id).flex_none().px(theme::sp(1.5)).rounded(px(theme::R1)).cursor_pointer().whitespace_nowrap()
                .bg(theme::c(if on { theme::FILL_4 } else { theme::FILL_3 }))
                .text_color(theme::c(if on { theme::WHITE } else { theme::FG_2 }))
                .child(label)
                .on_click(move |_, w, cx| if !on { w.dispatch_action(Box::new(crate::commands::ToggleSessionView), cx) });
            tip(b, words)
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
            .border_color(theme::c(theme::EDGE))
            .text_size(px(theme::T_XS))
            .text_color(theme::c(theme::FG_2))
            .min_w_0()
            .overflow_hidden()
            // Its own words wrap to a second line only when there is no room at all; the right side never shrinks.
            .child(div().id("info-text").flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(text))
            .when(!pointer.is_empty(), |d| d.child(part(pointer)))
            .when_some(sel, |d, (what, s, e, len, dur)| d.child(
                div().id("info-sel").flex_none().flex().gap(theme::sp(3.)).whitespace_nowrap()
                    .child(div().text_color(theme::c(theme::FG)).child(what))
                    .child(format!("Start: {s}")).child(format!("End: {e}")).child(format!("Length: {len}")).child(format!("(Duration: {dur})")),
            ))
            .when(!audio.is_empty(), |d| d.child(part(audio)))
            .when_some(saved, |d, s| d.child(part(s)))
            .child(tip(
                crate::kit::icon::button("info-feedback", crate::kit::icon::Icon::Bug, "Send Feedback", false, false)
                    .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::SendFeedback), cx)),
                "Send Feedback: tell the Togeda team which features you'd like and what should work better",
            ))
            .child(tip(
                div().id("info-midimap").flex_none().px(theme::sp(1.5)).rounded(px(theme::R1)).cursor_pointer().whitespace_nowrap()
                    .bg(theme::c(if midi_map { theme::FILL_4 } else { theme::FILL_3 })).text_color(theme::c(theme::FG)).child("MIDI Map")
                    .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::MidiMapMode), cx)),
                "MIDI Map: click a control, then move a knob, fader or button on your controller to map it (Option+M)",
            ))
            .child(tip(
                div().id("info-audio").flex_none().px(theme::sp(1.5)).rounded(px(theme::R1)).cursor_pointer().whitespace_nowrap()
                    .bg(theme::c(theme::FILL_3)).text_color(theme::c(theme::FG)).child("Audio")
                    .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::ShowAudio), cx)),
                "Audio: Buffer Size, latency, dropouts, plug-ins, Hardware Interface and MIDI controllers",
            ))
            .child(tip(
                div().id("info-help").flex_none().px(theme::sp(1.5)).rounded(px(theme::R1)).cursor_pointer()
                    .bg(theme::c(if help { theme::FILL_4 } else { theme::FILL_3 })).text_color(theme::c(theme::FG)).child("?")
                    .on_click(|_, _, cx| toggle_help(cx)),
                "Help words in this bar: on or off",
            ))
            .when(self.doc.is_some(), |d| d.child(
                div().flex_none().flex().gap(theme::sp(0.5))
                    .child(sw("view-arrange", "Arrangement", !in_session, "Arrangement View (Tab switches)"))
                    .child(sw("view-session", "Session", in_session, "Session View: the clip launcher and the mixer (Tab switches)")),
            ))
    }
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
        assert_eq!(words(&Over::Ruler { tick: PPQ * 4.0 }, &s, true), "Bar numbers at 2.1.1: click to move the playhead there");
        let w = words(&Over::Section { i: 0, name: "Verse".into(), tick: PPQ * 4.0, lock: true }, &s, true);
        assert!(w.starts_with("Section 1 “Verse” at 2.1.1: click to go there · drag to move it") && w.ends_with("a tempo change doesn't move it"), "{w}");
        assert_eq!(words(&Over::Clip { name: "Bass".into(), s: 0.0, e: PPQ, zone: Zone::EdgeL, midi: false }, &s, false), "“Bass” 1.1.1 to 1.2.1");
        let d = drag_words(&s, &crate::edit::Plan::Move { dbeats: -4.0, dtracks: 1 }, 2, true);
        assert_eq!(d, "Copying 2 clips by −1.0.0, 1 track down · Option: copy · Cmd: off the grid");
    }
}
