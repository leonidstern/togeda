//! The piano roll in GPUI (M5a; web/src/arrange/ui/PianoRoll.tsx (deleted with the web editor), CLAUDE.md "MIDI tracks and the piano roll"): a MIDI
//! clip's notes in the detail area under the timeline. Keys with their names and a ruler with bar numbers, the grid
//! with Fold (all rows, the clip's pitches, the scale's), notes drawn from the model, a lane under the grid (Velocity
//! or Chance), and beside it the web's column of three tabs: Settings (the clip's Start, End, Length, Loop, Lock for
//! Agents), Notes (the selected notes' values, Scale, Fold, Grid, Draw, Snap to Key) and Tools (Quantize).
//!
//! Mouse (Live's, as the web roll): double-click the grid adds a note, double-click a note removes it, drag a note to
//! move it (Option copies), its right edge changes the length, its left edge the start; drag on the empty grid selects
//! with a box (Shift adds); drag a stem in the lane for velocity or chance; a click on a key selects that pitch's notes;
//! drag on the ruler: sideways scrolls, up/down zooms. Draw mode (B): click and drag lay one note per grid cell. Keys:
//! Delete, arrows (Shift or Cmd+Shift: octave; the key set's, commands::ROLL_KEYS), Cmd+A, Cmd+U Quantize, B, Cmd+Z / Cmd+Shift+Z. Each gesture is one named undo step
//! written through `Doc::write` (`Editor::write_notes`), so the timeline's snapshot resend and save follow by themselves.
//!
//! Pure parts: `layout` (geometry, hit tests, rows, Fold), `ops` (move, resize, lane value, box, nudge, Quantize),
//! `view` (zoom and scroll), `prefs` (per person). `paint` draws a `Frame`; this file wires the gestures.
pub use editor_core::roll::layout;
pub use editor_core::roll::ops;
pub mod paint;
mod pin;
pub use editor_core::roll::prefs;
pub use editor_core::roll::view;

use crate::kit::glyph::Fit as _;
use crate::kit::ScrollBar;
use crate::kit::{theme, Checkbox, Menu, MenuItem, Push, Select, Seg, Tone};
use crate::kit::field::{FieldEvent, TextField};
use gpui::Focusable;
use editor_core::roll::inspect::{self, Bars, Field, FIELDS};
use crate::panels::state::{Doc, DocEvent};
use gpui::{
    Bounds, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    ScrollDelta, ScrollEvent, SharedString, Window, anchored, canvas, deferred, div, point, prelude::*, px,
};
use layout::*;
use ops::*;
use paint::Frame;
use prefs::{Prefs, GRIDS};
use project::tempo::ticks_per_bar;
use project::types::Note;
use project::{Song, PPQ};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;
use view::View;

/// The first MIDI clip among `ids` (what the timeline has selected), the one the roll shows.
pub fn first_midi_clip(song: &Song, ids: &[String]) -> Option<String> {
    project::first_of(song, ids, |c| c.notes.is_some())
}

/// The Session View's selected clip when it's a MIDI clip, the one the roll shows in Session View (Live).
pub fn slot_midi_clip(song: &Song, id: Option<&String>) -> Option<String> {
    id.filter(|id| song.session.clips.iter().any(|c| &c.id == *id && c.midi)).cloned()
}

/// The clip the roll shows: a timeline clip, or a MIDI clip in a Session View slot read as one (`as_midi_clip`: from
/// tick 0, as long as its loop length).
pub fn find_clip(song: &Song, id: &str) -> Option<std::sync::Arc<project::types::Clip>> {
    if let Some(c) = song.clips.iter().find(|c| c.id == id) { return Some(c.clone()); }
    song.session.clips.iter().find(|c| c.id == id)?.as_midi_clip(song.rate).map(std::sync::Arc::new)
}
/// True when `id` is a Session View clip (its length is its loop length, it has no start to trim).
pub fn is_slot_clip(song: &Song, id: &str) -> bool { song.session.clips.iter().any(|c| c.id == id) }

/// What the roll reads of its clip.
#[derive(Clone, Debug)]
pub struct ClipData {
    pub id: String,
    pub name: String,
    pub track: String,
    /// The track's id (what the roll's clicks are heard on).
    pub track_id: String,
    pub color: u32,
    pub notes: Vec<Note>,
    /// Timeline tick of source tick 0, and where the clip starts and ends on the timeline.
    pub shift: f64,
    pub clip: (f64, f64),
    pub bar: f64,
    pub scale: Option<Scale>,
    /// The project's grooves (Quantize's Groove menu).
    pub grooves: Vec<Groove>,
    /// Controller lanes: lane id → points [source tick, 0..1].
    pub cc: BTreeMap<String, Vec<(f64, f64)>>,
    /// The clip's loop on the timeline (ticks), while it loops.
    pub lp: Option<(f64, f64)>,
    /// On a drum track (pick 7): each pad's name by key (the kit's pads, else the General MIDI drums its notes are on).
    pub pads: Option<BTreeMap<i64, String>>,
}

/// A drum track's pad names (pick 7): the kit Togeda made, by its pads' names; else the General MIDI names of the
/// pitches the notes are on ("Kick", "Open Hat"), the note's name where General MIDI has none.
pub fn pad_names(song: &Song, t: &project::types::Track, notes: &[Note]) -> Option<BTreeMap<i64, String>> {
    if !project::music::is_drum_track(t) { return None; }
    if let Some(kit) = t.fx.first().filter(|f| f.kit) {
        let pads = editor_core::kitpads::kit_pads(song, t, kit);
        if !pads.is_empty() { return Some(pads.into_iter().map(|p| (p.key, p.name)).collect()); }
    }
    let title = |s: &str| s.split(' ').map(|w| { let mut c = w.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()) }).collect::<Vec<_>>().join(" ");
    Some(notes.iter().map(|n| (n.p, project::music::drum_name(n.p).map_or_else(|| note_name(n.p), title))).collect())
}

/// Reads a MIDI clip the way the roll shows it (model.ts: a MIDI clip's source ticks are the timeline's, shifted by its
/// offset).
pub fn clip_data(song: &Song, id: &str) -> Option<ClipData> {
    let c = find_clip(song, id)?;
    let notes = c.notes.clone()?;
    let fpt = 60.0 / 120.0 / PPQ * song.rate;
    let (o, len) = (c.span.o / fpt, c.span.n / fpt);
    let t = song.tracks.iter().find(|t| t.id == c.span.t);
    Some(ClipData {
        id: c.id.clone(),
        name: c.name.clone(),
        track: t.map(|t| t.name.clone()).unwrap_or_default(),
        track_id: c.span.t.clone(),
        color: project::PALETTE[t.map_or(0, |t| t.color.rem_euclid(12)) as usize],
        notes,
        shift: c.span.s - o,
        clip: (c.span.s, c.span.s + len),
        bar: ticks_per_bar(song.sig.0, song.sig.1),
        scale: song.scale.as_ref().map(|s| (s.root.round() as i64, s.mode.clone())),
        grooves: song.grooves.iter().filter_map(Groove::read).collect(),
        cc: c.cc.clone().unwrap_or_default(),
        lp: c.ml.map(|l| (l.0 + c.span.s - o, l.0 + l.1 + c.span.s - o)),
        pads: t.and_then(|t| pad_names(song, t, c.notes.as_deref().unwrap_or_default())),
    })
}

/// The notes starting in ticks `s`..`e` of the timeline (a note's start is its tick plus the clip's `shift`).
/// The pitches sounding at timeline tick `ph` (motion rec 10): notes under it, a loop's repeats folded back, a short
/// note held lit for a sixth of a beat so it still shows.
pub fn sounding(notes: &[Note], shift: f64, clip: (f64, f64), lp: Option<(f64, f64)>, ph: f64) -> BTreeSet<i64> {
    let Some(ph) = in_clip(clip, lp, ph) else { return BTreeSet::new() };
    let min = PPQ / 6.0;
    notes.iter().filter(|n| { let s = n.t + shift; ph >= s && ph < s + n.d.max(min) }).map(|n| n.p).collect()
}

/// Where the clip plays at timeline tick `ph`, in the roll's ticks: past its loop's end folded back into the loop, as
/// Live's playhead wraps in a looping clip; None off the clip.
pub fn in_clip(clip: (f64, f64), lp: Option<(f64, f64)>, ph: f64) -> Option<f64> {
    if ph < clip.0 || ph >= clip.1 { return None; }
    Some(match lp { Some((a, b)) if b > a && ph >= b => a + (ph - a) % (b - a), _ => ph })
}

/// The tick the song plays at on this clip's timeline while it plays (the roll's own ticks before any loop fold), or
/// None. An Arrangement clip: the playhead's tick, unless its track plays a Session clip there. A Session clip: where
/// the launcher has it (it loops the whole clip from its start), only while it is the one launched on its track.
pub fn play_tick(song: &Song, mix: &crate::mixer::Mix, d: &ClipData) -> Option<f64> {
    let tr = &mix.transport;
    if !tr.playing { return None; }
    if is_slot_clip(song, &d.id) {
        let st = mix.launcher.state(&d.track_id, tr.pos);
        return (st.playing.as_deref() == Some(d.id.as_str())).then(|| d.clip.0 + st.phase * (d.clip.1 - d.clip.0));
    }
    if mix.launcher.cuts().get(&d.track_id).is_some_and(|o| o.from <= tr.pos && tr.pos < o.to) { return None; }
    Some(song.tempo.as_ref().map_or(0.0, |m| m.tick_at(tr.pos)))
}

pub fn notes_in_range(notes: &[Note], shift: f64, s: f64, e: f64) -> BTreeSet<String> {
    notes.iter().filter(|n| n.t + shift >= s && n.t + shift < e).map(|n| n.id.clone()).collect()
}

/// The notes a drag took, by id: a set shared by every move of the drag, so a move never copies it.
type Picked = Rc<HashSet<String>>;

/// The notes among `notes` a drag took, in their order: one lookup a note, so 5,000 selected notes cost
/// 5,000 lookups a move, not 5,000 x 5,000 compares.
fn picked(notes: &[Note], ids: &HashSet<String>) -> Vec<Note> {
    notes.iter().filter(|n| ids.contains(&n.id)).cloned().collect()
}

/// A held mouse button.
#[derive(Clone, Debug)]
enum Drag {
    /// A note (or the selection) taken by `part`; `copy`: Option held, the originals stay.
    Notes { part: Part, grab: Note, ids: Picked, x0: f32, y0: f32, copy: bool, moved: bool },
    Box { x0: f32, y0: f32, x1: f32, y1: f32, add: bool, base: BTreeSet<String> },
    /// A stem in lane `i` (Velocity or Chance).
    Stem { lane: Lane, grab: Note, ids: Picked, moved: bool },
    /// A stroke drawn over controller lane `lane` (shown as lane `i`): its points so far, source ticks.
    CcDraw { lane: String, i: usize, stroke: Vec<(f64, f64)>, last_x: f32 },
    /// A controller lane's point `k`, taken where it was.
    CcPoint { lane: String, i: usize, k: usize, x0: f32, y0: f32, moved: bool },
    /// The bar over the lanes: up makes them taller.
    Size { y0: f32, h0: f32 },
    /// A field's name in the Notes inspector: up is more, for every selected note.
    Field { f: Field, y0: f32 },
    /// Draw mode: the cells given a note so far.
    Paint { p: i64, cells: BTreeSet<i64>, made: Vec<Note> },
    /// The ruler: where it was taken and the view then.
    Ruler { x0: f32, y0: f32, v0: f64, ppt: f64, at: f64 },
}

/// The column's tabs (web Bottom.tsx MidiProps: Settings, Notes, Tools).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab { Settings, Tools }

/// The panel after Quantize Settings… in the right-click menu: Tools, or none when it was already open (`Settings` is
/// no panel: the clip's own fields and the selected notes' live on the row).
fn next_tab(cur: Tab, to: Tab) -> Tab { if cur == to { Tab::Settings } else { to } }

#[cfg(test)]
mod panel_tests {
    use super::*;
    #[test]
    fn quantize_settings_open_their_panel_and_a_second_pick_closes_it() {
        assert_eq!(next_tab(Tab::Settings, Tab::Tools), Tab::Tools);
        assert_eq!(next_tab(Tab::Tools, Tab::Tools), Tab::Settings);
    }
}
/// The Settings tab's typed fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CF { Start, End, Length, LoopStart, LoopLen }
const CF_ALL: [CF; 5] = [CF::Start, CF::End, CF::Length, CF::LoopStart, CF::LoopLen];
/// The column's width (web 248).
const SIDE_W: f32 = crate::kit::theme::P_PANEL_SM;
const LABEL_W: f32 = crate::kit::theme::P_LABEL;
/// A slot in the row (pick 2): 3 cells of 28, the value's box at its right edge.
const SLOT_W: f32 = crate::kit::theme::P_FIELD;
const SLOT_BOX: f32 = 42.0; // hugs "4.0.0" in 11 pt with its insets (Leo 2026-12-04, "smaller pills")
/// Start while it reads the picture's timecode ("01:00:41:12"): a number keeps its digits, so its box takes the eleven
/// characters (as the audio Clip View's, panels/clip.rs TC_W) and its slot grows by the difference (bug hunt
/// 2026-12-10: the roll's Start read "01:00:" under a picture).
const TC_BOX: f32 = 74.0; // ds-ok: eleven tabular characters at the field's size and its padding

pub struct RollView {
    doc: Entity<Doc>,
    focus: FocusHandle,
    clip: Option<String>,
    sel: BTreeSet<String>,
    prefs: Prefs,
    view: Rc<RefCell<View>>,
    drag: Option<Drag>,
    /// The notes a drag in progress shows in place of the model's (copies and new notes have ids `copy:…` / `new:…`).
    draft: Vec<Note>,
    draw: bool,
    /// The column's tab: the clip's Settings, the Notes, or the Tools (kept while the window is open).
    tab: Tab,
    /// The Settings tab's fields, and what they last showed (clip id and texts), so an edit elsewhere refreshes them.
    cfields: Vec<(CF, Entity<TextField>)>,
    cshown: Option<(String, Vec<String>)>,
    /// The mix, for the playhead Set takes.
    mix: Option<Entity<crate::mixer::Mix>>,
    /// The length of the last note given one (a new note takes it, as Live).
    last_len: f64,
    /// What the toolbar's line says about the last thing done.
    pub info: String,
    /// The hover words last put in the info bar, so leaving the roll clears only its own.
    said: String,
    /// The pointer's look over the roll (PianoRoll.tsx onMove): what a press there would do, or what the drag does.
    cursor: gpui::CursorStyle,
    /// Where the pointer last was over the roll, so a key (B) can set the cursor again without a move.
    ptr: Option<(f32, f32)>,
    /// A controller lane as a drag has it (lane id, points).
    cc_draft: Option<(String, Vec<(f64, f64)>)>,
    /// A lane menu open: for lane `Some(i)` (its name) or the bar's More (None), where (window px).
    menu: Option<(Option<usize>, (f32, f32))>,
    /// The notes' right-click menu (Add Comment…, Ask Agent… on the picked notes), where (window px).
    notes_menu: Option<(f32, f32)>,
    /// The Notes inspector's fields (Bitwig's): the selected notes' values, typed.
    fields: Vec<(Field, Entity<TextField>)>,
    /// The lane corner's field under the keys (lane corner pick 1): the selected notes' value in the first lane, typed.
    lane_field: Entity<TextField>,
    /// Where the canvas was last painted: its origin in window px and the geometry of that frame.
    placed: Rc<RefCell<((f32, f32), Geom)>>,
    /// What `data` read last, by the song it read it from (a song is never changed in place: an edit makes a new
    /// one) and the clip: a redraw reads the clip again only after an edit, not 20,000 notes every frame (waste benches,
    /// Leo 2026-12-07: a still roll of 20,000 notes made 88,000 allocations a frame).
    data_kept: RefCell<Option<(Rc<Song>, String, Rc<ClipData>)>>,
    /// The app, which plays the notes a click sounds on the clip's instrument (None in tests and shots).
    live: Option<crate::panels::audio::LiveOf>,
    /// The note sounding now (track, pitch) and how many have sounded, so only the newest one's timer lets it go.
    heard: Option<(String, i64)>,
    heard_n: u64,
    /// The views before each Z, for X to go back to.
    zoom_back: Vec<View>,
    /// Step input's line (timeline ticks): where the next note from the Computer MIDI Keyboard goes, and whether a
    /// chord is being held there (the line moves on once every key is up).
    step_at: Option<f64>,
    chord: bool,
    /// The Detail View's bar, whose ends the row draws (pick 1).
    bar: Option<Entity<crate::panels::detail::DetailBar>>,
    /// What `send` would send the app (track, bytes), for tests.
    #[cfg(test)]
    pub(crate) sent: Vec<(String, [u8; 3])>,
    /// The Doc's time selection as this roll last took it: a new one over this clip's track selects the notes that
    /// start inside it (Live: one selection for the Arrangement and the Detail View).
    seen_range: Option<editor_core::ranges::TimeRange>,
}

/// How long a click sounds a note (the web roll's tone was as short).
const HEAR_MS: u64 = 300;
/// How long a note of `ticks` sounds when heard at `bpm`: its own length, at least 60 ms and at most 4 s.
pub fn note_ms(ticks: f64, bpm: f64) -> u64 { (ticks / project::PPQ * 60_000.0 / bpm.max(1.0)).clamp(60.0, 4_000.0).round() as u64 }

#[cfg(test)]
mod hear_tests {
    #[test]
    fn a_note_is_heard_as_long_as_it_is_between_a_blip_and_4_s() {
        let q = project::PPQ;
        assert_eq!(super::note_ms(q, 120.0), 500, "a beat at 120 BPM");
        assert_eq!(super::note_ms(q / 2.0, 60.0), 500);
        assert_eq!(super::note_ms(q / 32.0, 120.0), 60, "a tiny hit is still heard");
        assert_eq!(super::note_ms(q * 64.0, 120.0), 4_000, "a long pad stops after 4 s");
    }
}

impl RollView {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> RollView {
        cx.subscribe(&doc, |_, _, _: &DocEvent, cx| cx.notify()).detach();
        cx.observe(&doc, |_, _, cx| cx.notify()).detach();
        // Dragged, a field writes each step, one Undo step a drag (values drag as in Live, Leo 2026-12-05).
        // A length (from 0, not 1) drags and steps its parts down to 0 (CodeRabbit on #737: 4.0.0 went to 4.1.0).
        let num = |len: bool, cx: &mut Context<Self>| cx.new(|cx| { let mut t = TextField::number(cx).light().sm(); t.length = len; crate::panels::state::Doc::drag_writes(&doc, &mut t); t });
        let fields: Vec<(Field, Entity<TextField>)> = FIELDS.iter().map(|f| {
            let e = num(*f == Field::Length, cx);
            // Option-click: velocity 100, chance 100 %.
            if matches!(f, Field::Velocity | Field::Chance) { e.update(cx, |t, _| t.default = Some("100".into())); }
            (*f, e)
        }).collect();
        for (f, e) in &fields {
            let f = *f;
            cx.subscribe(e, move |this: &mut RollView, _, ev: &FieldEvent, cx| {
                if let FieldEvent::Submit(t) = ev { this.typed(f, t, cx); }
                cx.notify();
            }).detach();
        }
        let cfields: Vec<(CF, Entity<TextField>)> = CF_ALL.iter().map(|f| (*f, num(matches!(f, CF::Length | CF::LoopLen), cx))).collect();
        for (f, e) in &cfields {
            let f = *f;
            cx.subscribe(e, move |this: &mut RollView, _, ev: &FieldEvent, cx| {
                match ev { FieldEvent::Submit(t) => this.clip_typed(f, t.trim(), cx), FieldEvent::Cancel => {}, FieldEvent::Changed(_) => return }
                this.cshown = None;
                cx.notify();
            }).detach();
        }
        let lane_field = num(false, cx);
        cx.subscribe(&lane_field, |this: &mut RollView, _, ev: &FieldEvent, cx| {
            if let FieldEvent::Submit(t) = ev { this.lane_typed(t, cx); }
            cx.notify();
        }).detach();
        // A note, stem, controller or box drag: no command in its middle; Esc leaves the notes as they were.
        crate::drags::watch(cx, |r: &RollView, _| r.drag.is_some(), |r, _| {
            // A field name's drag (CodeRabbit on #737): the pointer back too; its value was only a draft.
            if matches!(r.drag, Some(Drag::Field { .. })) { crate::kit::value::scrub_pointer(false); }
            r.drag = None; r.draft.clear(); r.cc_draft = None;
        });
        RollView {
            doc, focus: cx.focus_handle(), clip: None, sel: BTreeSet::new(), prefs: Prefs::default(), view: Rc::new(RefCell::new(View::default())),
            drag: None, draft: vec![], draw: false, tab: Tab::Settings, cfields, cshown: None, mix: None, last_len: 0.0, info: String::new(), said: String::new(), cursor: gpui::CursorStyle::Arrow, ptr: None, cc_draft: None, menu: None, notes_menu: None, fields, lane_field, placed: Rc::new(RefCell::new(((0.0, 0.0), Geom::default()))), data_kept: RefCell::new(None), live: None, heard: None, heard_n: 0, zoom_back: vec![], step_at: None, chord: false, bar: None, seen_range: None,
            #[cfg(test)]
            sent: vec![],
        }
    }
    /// The mix, whose playhead the Settings tab's Set takes.
    pub fn with_mix(mut self, mix: Entity<crate::mixer::Mix>) -> RollView { self.mix = Some(mix); self }
    /// The app, so clicks on keys and notes are heard on the clip's instrument.
    /// The Detail View's bar: the row draws its ends, and redraws when it changes.
    pub fn set_bar(&mut self, bar: Entity<crate::panels::detail::DetailBar>, cx: &mut Context<Self>) {
        cx.observe(&bar, |_, _, cx| cx.notify()).detach();
        self.bar = Some(bar);
    }
    pub fn with_live(mut self, live: crate::panels::audio::LiveOf) -> RollView { self.live = Some(live); self }
    /// Where the canvas was last painted (window px) and its geometry, for tests.
    pub fn placed_for_tests(&self) -> ((f32, f32), Geom) { self.placed.borrow().clone() }
    /// The time view (left tick, px per tick), for tests.
    pub fn view_x_for_tests(&self) -> Option<(f64, f64)> { self.view.borrow().x }
    /// The note last sounded (track id, pitch), for tests.
    pub fn heard(&self) -> Option<&(String, i64)> { self.heard.as_ref() }

    /// Sounds pitch `p` on the clip's track for a moment (Live: a click on a key, a note, a new note or a note moved
    /// to another pitch plays it), letting go of the one sounding before.
    fn hear(&mut self, d: &ClipData, p: i64, v: i64, cx: &mut Context<Self>) { self.hear_for(d, p, v, HEAR_MS, cx) }
    /// A note heard as long as it is (at the tempo where it plays) and as loud (Leo 2026-12-03, "note size in piano roll
    /// doesnt affect preview sound?"), between a blip and a few seconds.
    fn hear_note(&mut self, d: &ClipData, n: &Note, cx: &mut Context<Self>) {
        let bpm = self.doc.read(cx).song.tempo.as_ref().map_or(120.0, |m| m.bpm_at(n.t + d.shift));
        self.hear_for(d, n.p, n.v, note_ms(n.d, bpm), cx)
    }
    fn hear_for(&mut self, d: &ClipData, p: i64, v: i64, ms: u64, cx: &mut Context<Self>) {
        if !self.prefs.preview { return; }
        self.let_go(cx);
        let (p, v) = (p.clamp(0, 127), v.clamp(1, 127));
        self.send(&d.track_id, [0x90, p as u8, v as u8], cx);
        self.heard = Some((d.track_id.clone(), p));
        self.heard_n += 1;
        let n = self.heard_n;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(ms)).await;
            let _ = this.update(cx, |r, cx| if r.heard_n == n { r.let_go(cx) });
        }).detach();
    }
    /// Preview on or off (the person's, in roll.json, for every MIDI track as Live's switch).
    fn toggle_preview(&mut self) {
        self.prefs.preview = !self.prefs.preview;
        self.info = if self.prefs.preview { "Preview on: clicks on keys and notes are heard".into() } else { "Preview off".into() };
        self.keep();
    }
    /// Preview on or off (tests and shots).
    pub fn set_preview(&mut self, on: bool) { self.prefs.preview = on; }
    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some((track, p)) = self.heard.take() { self.send(&track, [0x80, p as u8, 0], cx); }
    }
    fn send(&mut self, track: &str, d: [u8; 3], cx: &mut Context<Self>) {
        #[cfg(test)]
        self.sent.push((track.to_string(), d));
        if let Some(l) = self.live.as_ref().and_then(|f| f(cx)) {
            let _ = l.client.send(&applink::msg::ClientMsg::MidiNote { track: track.to_string(), d: d.to_vec() });
        }
    }
    /// The same with the person's saved settings (the window's own; tests and shots use `new`).
    pub fn with_saved_prefs(mut self) -> RollView { self.prefs = Prefs::load(); self }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    pub fn clip(&self) -> Option<&str> { self.clip.as_deref() }
    pub fn prefs(&self) -> &Prefs { &self.prefs }
    /// Selects the given notes (shots and tests).
    pub fn select(&mut self, ids: impl IntoIterator<Item = String>) { self.sel = ids.into_iter().collect(); }
    pub fn selected(&self) -> &BTreeSet<String> { &self.sel }
    pub fn set_clip(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.clip != id {
            self.clip = id;
            self.sel.clear();
            self.drag = None;
            self.draft.clear();
            self.zoom_back.clear();
            self.step_at = None;
            self.chord = false;
            cx.notify();
        }
    }

    fn data(&self, cx: &gpui::App) -> Option<Rc<ClipData>> {
        let id = self.clip.as_deref()?;
        let song = &self.doc.read(cx).song;
        if let Some((at, kept_id, d)) = &*self.data_kept.borrow() && Rc::ptr_eq(at, song) && kept_id == id { return Some(d.clone()); }
        let d = Rc::new(clip_data(song, id)?);
        *self.data_kept.borrow_mut() = Some((song.clone(), id.to_string(), d.clone()));
        Some(d)
    }
    fn step(&self) -> f64 { grid_ticks(&self.prefs.grid) }
    /// The clip is on the timeline (not a Session View slot's, which has no place in the song's time).
    fn on_timeline(&self, d: &ClipData, cx: &gpui::App) -> bool { self.doc.read(cx).song.clips.iter().any(|c| c.id == d.id) }
    fn keep(&self) { self.prefs.save(); }

    /// The geometry of a frame `w` x `h` px for this clip, fitting the view the first time.
    fn geom(&self, d: &ClipData, w: f32, h: f32) -> Geom {
        let row = self.prefs.row;
        // A drum clip shows its pads (pick 7); Fold is for melodic clips.
        let list = match &d.pads { Some(p) if !p.is_empty() => pad_rows(p, &d.notes), _ => rows_list(self.prefs.fold, &d.notes, d.scale.as_ref()) };
        // A short roll closes its lanes to the bar (pick 8).
        let lanes = lanes_shown(h, self.prefs.lanes.len());
        let lane_h = clamp_lane(self.prefs.lane_h, h, row, lanes);
        let mut g = Geom { w, h, row, v0: 0.0, ppt: 0.1, list, top: 0, lane_h, lanes, shift: d.shift, keys: if d.pads.is_some() { PAD_KEYS } else { KEYS } };
        let mut v = self.view.borrow_mut();
        if v.fitted.as_deref() != Some(d.id.as_str()) || v.x.is_none() {
            v.x = Some(view::fit(d.clip.0, d.clip.1, g.grid_w()));
            v.top_p = Some(view::top_pitch(&d.notes.iter().map(|n| n.p).collect::<Vec<_>>(), g.rows()));
            v.fitted = Some(d.id.clone());
        }
        let (v0, ppt) = v.x.unwrap();
        g.v0 = v0;
        g.ppt = ppt;
        g.top = view::top_index(&g.list, v.top_p.unwrap_or(127), g.rows());
        g
    }
    fn local(&self, p: gpui::Point<Pixels>) -> (f32, f32) {
        let (o, _) = *self.placed.borrow();
        (f32::from(p.x) - o.0, f32::from(p.y) - o.1)
    }
    fn geom_now(&self) -> Geom { self.placed.borrow().1.clone() }

    /// The clip's notes as shown: the drag's draft in place of the originals.
    /// The draft is looked up by id once (a drag of 5,000 selected notes searched the whole draft for each note:
    /// 25 million compares a step).
    fn shown<'a>(&self, d: &'a ClipData) -> std::borrow::Cow<'a, [Note]> {
        if self.draft.is_empty() { return std::borrow::Cow::Borrowed(&d.notes); }
        let by_id: std::collections::HashMap<&str, &Note> = self.draft.iter().map(|n| (n.id.as_str(), n)).collect();
        let mut v: Vec<Note> = d.notes.iter().map(|n| by_id.get(n.id.as_str()).map(|x| (*x).clone()).unwrap_or_else(|| n.clone())).collect();
        v.extend(self.draft.iter().filter(|n| n.id.starts_with("copy:") || n.id.starts_with("new:")).cloned());
        std::borrow::Cow::Owned(v)
    }

    // ---------- step input ----------

    /// Step input (Live's, Logic's): with the clip's track armed and the song stopped, a note from the Computer MIDI
    /// Keyboard goes in at the step line, one grid step long at the keyboard's velocity; keys held together make a
    /// chord there. Whether it took the note (else it only sounds).
    pub(crate) fn step_note(&mut self, p: u8, v: u8, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.data(cx) else { return false };
        let Some(m) = &self.mix else { return false };
        let (playing, armed) = { let m = m.read(cx); (m.transport.playing, m.armed.clone()) };
        if playing || armed.as_deref() != Some(d.track_id.as_str()) { return false; }
        let step = self.step();
        let inside = |t: f64| t >= d.clip.0 && t < d.clip.1;
        // A line moved past the clip's end stays there, so the note is refused below rather than wrapping to the start.
        let at = match self.step_at.filter(|t| *t >= d.clip.0) {
            Some(t) => t,
            None => { let ph = self.playhead(cx); if inside(ph) { cell_start(ph, step, d.bar) } else { d.clip.0 } }
        };
        if !inside(at) { self.info = "Step input: the clip ends here".into(); cx.notify(); return true; }
        if !self.chord { self.sel.clear(); }
        let n = Note { id: String::new(), p: p as i64, t: (at - d.shift).max(0.0), d: step.min(d.clip.1 - at), v: v as i64, lk: false, c: None, r: None, off: false, op: None };
        let ids = self.write("Step Input", vec![n], vec![], cx);
        self.sel.extend(ids);
        self.step_at = Some(at);
        self.chord = true;
        cx.notify();
        true
    }
    /// Every key is up: step input's line moves on a grid step.
    pub(crate) fn step_on(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.chord) { return; }
        if let Some(t) = self.step_at.as_mut() { *t += grid_ticks(&self.prefs.grid); }
        cx.notify();
    }
    /// The step line when step input would take a note now (tests read it too).
    pub(crate) fn step_line(&self, cx: &gpui::App) -> Option<f64> {
        let d = self.data(cx)?;
        let m = self.mix.as_ref()?.read(cx);
        if m.transport.playing || m.armed.as_deref() != Some(d.track_id.as_str()) { return None; }
        let ph = self.playhead(cx);
        let inside = |t: f64| t >= d.clip.0 && t < d.clip.1;
        if self.step_at.is_some_and(|t| t >= d.clip.1) { return None; } // past the end: step input takes no more
        self.step_at.filter(|t| inside(*t)).or_else(|| Some(if inside(ph) { cell_start(ph, self.step(), d.bar) } else { d.clip.0 }))
    }

    // ---------- writing ----------

    /// One named undo step writing notes (an empty id is a new note) and taking `remove` out. Returns the ids written.
    fn write(&mut self, name: &str, put: Vec<Note>, remove: Vec<String>, cx: &mut Context<Self>) -> Vec<String> {
        let Some(clip) = self.clip.clone() else { return vec![] };
        let put: Vec<Note> = put.into_iter().map(|mut n| { if n.id.starts_with("copy:") || n.id.starts_with("new:") { n.id.clear(); } n }).collect();
        let r = self.doc.update(cx, |d, cx| d.write(name, cx, |e| e.write_notes(&clip, &put, &remove, true)));
        match r {
            Some(ids) => { self.info = name.to_string(); ids }
            None => { self.info = format!("{name}: this clip can't change here"); vec![] }
        }
    }
    /// The clip's bars, for the inspector's Start and Length.
    fn bars(&self, d: &ClipData, cx: &gpui::App) -> Bars {
        let sig = self.doc.read(cx).song.sig;
        Bars { shift: d.shift, tpb: d.bar, beat: PPQ * 4.0 / sig.1.max(1) as f64 }
    }
    /// A value typed in the inspector goes to every selected note (one undo step).
    fn typed(&mut self, f: Field, text: &str, cx: &mut Context<Self>) {
        let Some(d) = self.data(cx) else { return };
        let picked = self.selected_notes(&d);
        match inspect::typed(f, &picked, text, self.bars(&d, cx)) {
            Some((name, put)) => { self.write(name, put, vec![], cx); }
            None => self.info = format!("{}: not changed", f.label()),
        }
        let Some(d) = self.data(cx) else { return }; // as written
        let (t, mixed) = inspect::shown(f, &self.selected_notes(&d), self.bars(&d, cx));
        let t = if mixed { "Mixed".to_string() } else { t };
        if let Some((_, e)) = self.fields.iter().find(|(x, _)| *x == f) { e.update(cx, |e, cx| e.set_text(t, cx)); }
    }
    /// A value typed in the lane corner's field goes to every selected note in the first lane shown (Velocity or
    /// Chance), one undo step through the same write as a stem drag.
    pub fn lane_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(d) = self.data(cx) else { return };
        let Some(Shown::Note(lane)) = self.prefs.lanes.first().cloned() else { return };
        let picked = self.selected_notes(&d);
        match lane_set(lane, &picked, text) {
            Some(put) => { self.write(lane_undo(lane), put, vec![], cx); }
            None => self.info = format!("{}: not changed", Shown::Note(lane).name()),
        }
        let Some(d) = self.data(cx) else { return }; // as written
        let t = corner_words(lane, d.notes.iter().filter(|n| self.sel.contains(&n.id)));
        self.lane_field.update(cx, |e, cx| e.set_text(t, cx));
    }
    /// Shows a lane under the notes (tests and shots).
    pub fn show_lane(&mut self, l: Shown) { self.prefs.lanes = vec![l]; }
    fn selected_notes(&self, d: &ClipData) -> Vec<Note> { d.notes.iter().filter(|n| self.sel.contains(&n.id)).cloned().collect() }
    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.sel.iter().cloned().collect();
        if ids.is_empty() { return; }
        self.write(if ids.len() == 1 { "Delete Note" } else { "Delete Notes" }, vec![], ids, cx);
        self.sel.clear();
    }
    fn quantize(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.data(cx) else { return };
        let picked = if self.sel.is_empty() { d.notes.clone() } else { self.selected_notes(&d) };
        if picked.is_empty() { return; }
        // the grid counts from the clip's bar line: source ticks whose timeline tick is a multiple of a bar
        let origin = (-d.shift).rem_euclid(d.bar);
        let q = self.prefs.q.apply(&picked, self.step(), &d.grooves, origin);
        let changed: Vec<Note> = q.into_iter().zip(&picked).filter(|(a, b)| a.t != b.t || a.d != b.d || a.v != b.v).map(|(a, _)| a).collect();
        if changed.is_empty() { self.info = "Quantize: nothing moved".into(); return; }
        let n = changed.len();
        self.write("Quantize Notes", changed, vec![], cx);
        self.info = format!("Quantized {n} note{}", if n == 1 { "" } else { "s" });
    }

    // ---------- the mouse ----------

    /// A right press on the grid: the note under it is picked (unless it already is), then the notes' menu opens.
    fn right_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(d) = self.data(cx) else { return };
        let g = self.geom_now();
        let (x, y) = self.local(ev.position);
        if !matches!(g.region_over(&self.shown(&d), x, y), Region::Grid) { return; }
        if let Some((i, _)) = g.hit_note(&self.shown(&d), x, y) {
            let id = self.shown(&d)[i].id.clone();
            if !self.sel.contains(&id) { self.sel = BTreeSet::from([id]); }
        }
        self.notes_menu = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
        cx.notify();
    }
    /// The notes' menu (PianoRoll.tsx's): Select All Notes, Quantize Notes to Grid, Lock (or Unlock) Notes for Agents,
    /// Deactivate (or Activate) Notes, Delete, then Add Comment… and Ask Agent… on exactly the picked notes, else on the clip.
    fn notes_menu_items(&self, d: &ClipData, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let ids: Vec<String> = self.sel.iter().cloned().collect();
        let chosen = self.selected_notes(d);
        let n = chosen.len();
        let me = cx.entity().downgrade();
        let go = |f: fn(&mut RollView, &mut Context<RollView>)| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut gpui::App| { let _ = me.update(cx, |t, cx| { t.notes_menu = None; f(t, cx); cx.notify(); }); }
        };
        let locked = n > 0 && chosen.iter().all(|x| x.lk);
        let off = n > 0 && chosen.iter().all(|x| x.off);
        let lock = if locked { if n > 1 { "Unlock Notes for Agents" } else { "Unlock Note for Agents" } } else if n > 1 { "Lock Notes for Agents" } else { "Lock Note for Agents" };
        let mut v = vec![
            MenuItem::new("Select All Notes", go(|t, cx| if let Some(d) = t.data(cx) { t.sel = d.notes.iter().map(|n| n.id.clone()).collect(); })).command_key("Select All"),
            MenuItem::new("Quantize Notes to Grid", go(|t, cx| t.quantize(cx))).local_key("Cmd+U").disabled(n == 0),
            MenuItem::new(lock, go(|t, cx| t.lock_notes(cx))).disabled(n == 0),
            MenuItem::new(if off { "Activate Notes" } else { "Deactivate Notes" }, go(|t, cx| t.deactivate_selected(cx))).local_key("0").disabled(n == 0),
            MenuItem::new(if n > 1 { "Delete Notes" } else { "Delete Note" }, go(|t, cx| t.delete_selected(cx))).disabled(n == 0),
            MenuItem::Divider,
        ];
        // The clip's own (pick 2: Set and Lock for Agents left the row), the project's Scale, Quantize's settings.
        let clip = self.clip_now(cx).map(|(_, c)| c);
        let (slot, nl) = clip.as_ref().map_or((true, false), |c| (is_slot_clip(&self.doc.read(cx).song, &c.id), c.nl));
        let at = self.playhead(cx);
        let end_ok = clip.as_ref().is_some_and(|c| at > c.span.s);
        v.push(MenuItem::new("Set Clip Start to Playhead", go(|t, cx| t.set_to_playhead(true, cx))).disabled(slot));
        v.push(MenuItem::new("Set Clip End to Playhead", go(|t, cx| t.set_to_playhead(false, cx))).disabled(slot || !end_ok));
        v.push(MenuItem::new("Lock Clip for Agents", go(|t, cx| t.toggle_agent_lock(cx))).checked(nl));
        v.push(self.scale_menu(d, cx));
        v.push(MenuItem::new("Quantize Settings…", go(|t, _| t.tab = next_tab(t.tab, Tab::Tools))).checked(self.tab == Tab::Tools));
        v.push(MenuItem::Divider);
        let (anchor, place) = editor_core::chat::notes_anchor(&d.id, &d.name, &ids, d.clip.1 - d.clip.0);
        let label = match ids.len() { 0 => "Add Comment to Clip…", 1 => "Add Comment to Note…", _ => "Add Comment to Notes…" };
        v.extend(crate::panels::side::comment_items(&self.doc, label, anchor, place));
        v
    }
    /// Lock Notes for Agents (pick 15): agents can't change, move or delete them; people still can. All locked: unlocks.
    fn lock_notes(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.data(cx) else { return };
        let chosen = self.selected_notes(&d);
        if chosen.is_empty() { return; }
        let on = !chosen.iter().all(|n| n.lk);
        let put: Vec<Note> = chosen.into_iter().filter(|n| n.lk != on).map(|mut n| { n.lk = on; n }).collect();
        self.write(if on { "Lock Notes" } else { "Unlock Notes" }, put, vec![], cx);
    }
    /// Deactivate Notes (Live's 0): a deactivated note stays but doesn't play; all off: they play again.
    fn deactivate_selected(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.data(cx) else { return };
        let chosen = self.selected_notes(&d);
        if chosen.is_empty() { return; }
        let on = chosen.iter().all(|n| n.off);
        let put: Vec<Note> = chosen.into_iter().map(|mut n| { n.off = !on; n }).collect();
        self.write(if on { "Activate Notes" } else { "Deactivate Notes" }, put, vec![], cx);
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(d) = self.data(cx) else { return };
        let g = self.geom_now();
        let (x, y) = self.local(ev.position);
        let m = ev.modifiers;
        let free = m.platform || m.control;
        let shown = self.shown(&d);
        match g.region_over(&shown, x, y) {
            Region::Ruler => {
                let (v0, ppt) = self.view.borrow().x.unwrap_or((g.v0, g.ppt));
                self.drag = Some(Drag::Ruler { x0: x, y0: y, v0, ppt, at: g.tick(x) });
            }
            Region::Keys => {
                let p = g.pitch_at(y);
                self.hear(&d, p, 100, cx);
                let ids: BTreeSet<String> = d.notes.iter().filter(|n| n.p == p).map(|n| n.id.clone()).collect();
                if m.shift { self.sel.extend(ids); } else { self.sel = ids; }
                self.info = format!("{}: {} note{} selected", note_name(p), self.sel.len(), if self.sel.len() == 1 { "" } else { "s" });
            }
            Region::Grid if self.draw => {
                if let Some((i, _)) = g.hit_note(&shown, x, y) {
                    let id = shown[i].id.clone();
                    self.sel.remove(&id);
                    self.write("Delete Note", vec![], vec![id], cx);
                } else {
                    let n = self.drawn(&g, &d, x, y, free);
                    let cell = n.t as i64;
                    self.hear_note(&d, &n, cx);
                    self.draft = vec![Note { id: format!("new:{cell}"), ..n.clone() }];
                    self.drag = Some(Drag::Paint { p: n.p, cells: BTreeSet::from([cell]), made: vec![n] });
                }
            }
            Region::Grid => match g.hit_note(&shown, x, y) {
                Some((i, part)) => {
                    let grab = shown[i].clone();
                    if ev.click_count >= 2 {
                        self.sel.remove(&grab.id);
                        self.write("Delete Note", vec![], vec![grab.id], cx);
                        return;
                    }
                    if m.shift { if !self.sel.remove(&grab.id) { self.sel.insert(grab.id.clone()); } } else if !self.sel.contains(&grab.id) { self.sel = BTreeSet::from([grab.id.clone()]); }
                    self.hear_note(&d, &grab, cx);
                    let ids: Picked = Rc::new(self.sel.iter().cloned().collect());
                    if self.sel.contains(&grab.id) { self.drag = Some(Drag::Notes { part, grab, ids, x0: x, y0: y, copy: m.alt, moved: false }); }
                }
                None if ev.click_count >= 2 => {
                    let n = new_note(&g, x, y, self.step(), d.bar, self.last_len, free, self.snap_scale(&d));
                    self.last_len = n.d;
                    self.hear_note(&d, &n, cx);
                    let ids = self.write("Add Note", vec![n], vec![], cx);
                    self.sel = ids.into_iter().collect();
                }
                None => {
                    self.step_at = Some(cell_start(g.tick(x), self.step(), d.bar)); // step input goes on from here
                    let base = if m.shift { self.sel.clone() } else { BTreeSet::new() };
                    if !m.shift { self.sel.clear(); }
                    self.drag = Some(Drag::Box { x0: x, y0: y, x1: x, y1: y, add: m.shift, base });
                }
            },
            Region::Lane(i) => match self.prefs.lanes.get(i).cloned() {
                Some(Shown::Note(lane)) => {
                    if let Some(k) = g.stem_at(&shown, x) {
                        let grab = shown[k].clone();
                        if !self.sel.contains(&grab.id) { self.sel = BTreeSet::from([grab.id.clone()]); }
                        let ids: Picked = Rc::new(self.sel.iter().cloned().collect());
                        self.drag = Some(Drag::Stem { lane, grab, ids, moved: false });
                        self.mouse_drag(x, y, m, cx);
                    }
                }
                Some(Shown::Cc(lane)) => {
                    let pts = d.cc.get(&lane).cloned().unwrap_or_default();
                    let near = editor_core::hit::nearest_xy(pts.iter().enumerate().map(|(k, &(t, v))| (k, g.x(t + g.shift), g.lane_at(i, v))), x, y);
                    if let Some(k) = near {
                        self.drag = Some(Drag::CcPoint { lane, i, k, x0: x, y0: y, moved: false });
                    } else {
                        let t = self.cc_tick(&g, &d, x, free);
                        let stroke = vec![(t, g.lane_value(i, y))];
                        self.cc_draft = Some((lane.clone(), merge_stroke(&pts, &stroke, false)));
                        self.drag = Some(Drag::CcDraw { lane, i, stroke, last_x: x });
                    }
                }
                None => {}
            },
            // A lane's name (under the keys) picks what it shows.
            Region::LaneName(_) => {} // the bar's tabs pick the lane
            // The line over the lanes: drag up for taller lanes, a double-click is 52 px again (the bar stays on the
            // foot, pick 4).
            Region::LaneEdge if ev.click_count >= 2 => { self.prefs.lane_h = LANE_DEFAULT; self.keep(); }
            Region::LaneEdge => self.drag = Some(Drag::Size { y0: y, h0: g.lane_h }),
            // Fold in the corner steps All, Notes, Scale (Scale only with one).
            Region::Corner => self.step_fold(&d),
            _ => {}
        }
        cx.notify();
    }

    /// Draw mode's note for the cell under the pointer.
    fn drawn(&self, g: &Geom, d: &ClipData, x: f32, y: f32, free: bool) -> Note {
        let step = self.step();
        let cell = cell_start(g.tick(x), step, d.bar);
        let p = if free { g.pitch_at(y) } else { snap_to_scale(self.snap_scale(d), g.pitch_at(y)) };
        Note { id: String::new(), p, t: (cell - g.shift).max(0.0), d: step, v: 100, lk: false, c: None, r: None, off: false, op: None }
    }
    fn snap_scale<'a>(&self, d: &'a ClipData) -> Option<&'a Scale> { if self.prefs.snap_key { d.scale.as_ref() } else { None } }
    /// A controller lane's source tick at `x`: on the grid unless drawing or Cmd is held.
    fn cc_tick(&self, g: &Geom, d: &ClipData, x: f32, free: bool) -> f64 {
        let t = g.tick(x);
        let t = if self.draw || free { t } else { let st = self.step(); let o = (-d.shift).rem_euclid(d.bar); ((t - o) / st).round() * st + o };
        (t - g.shift).max(0.0).round()
    }
    /// One named undo step writing a controller lane (no points: the lane goes).
    fn write_cc(&mut self, name: &str, lane: &str, pts: Vec<(f64, f64)>, cx: &mut Context<Self>) {
        let Some(clip) = self.clip.clone() else { return };
        let lane = lane.to_string();
        let ok = self.doc.update(cx, |d, cx| d.write(name, cx, |e| e.set_clip_cc(&clip, &lane, (!pts.is_empty()).then_some(&pts[..]), true)));
        self.info = if ok { name.to_string() } else { format!("{name}: this clip can't change here") };
    }

    /// The info bar's words for what the pointer is over (nothing pressed).
    fn hover(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(d) = self.data(cx) else { return };
        let g = self.geom_now();
        let shown = self.shown(&d);
        let b = self.bars(&d, cx);
        let lane = |i: usize| self.prefs.lanes.get(i).cloned();
        let words = match g.region_over(&shown, x, y) {
            Region::Grid => match g.hit_note(&shown, x, y) {
                Some((i, _)) => inspect::hover_line(&inspect::Over::Note(&shown[i]), b),
                None => inspect::hover_line(&inspect::Over::Grid { draw: self.draw }, b),
            },
            Region::Keys => inspect::hover_line(&inspect::Over::Key(g.pitch_at(y)), b),
            Region::Ruler => inspect::hover_line(&inspect::Over::Ruler, b),
            Region::LaneBar => inspect::hover_line(&inspect::Over::LaneBar, b),
            Region::LaneEdge => inspect::hover_line(&inspect::Over::LaneEdge, b),
            Region::Corner => inspect::hover_line(&inspect::Over::Corner, b),
            Region::LaneName(_) => String::new(),
            Region::Lane(i) => match lane(i) {
                Some(Shown::Note(l)) => inspect::hover_line(&inspect::Over::Stems { chance: l == Lane::Chance }, b),
                Some(Shown::Cc(l)) => {
                    let t = (g.tick(x) - g.shift).max(0.0);
                    let v = snapshot::cc::cc_at(d.cc.get(&l).map_or(&[][..], |v| &v[..]), t);
                    inspect::hover_line(&inspect::Over::Cc { name: snapshot::cc::cc_name(&l), value: snapshot::cc::cc_shown(&l, v), at: crate::timefmt::bars(t + b.shift, b.tpb, b.beat, false) }, b)
                }
                None => String::new(),
            },
            _ => String::new(),
        };
        if words.is_empty() && cx.try_global::<crate::info::Info>().is_some_and(|i| i.text() != self.said) { return; }
        crate::info::dom(cx, &words);
        self.said = words;
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_none() && ev.pressed_button.is_none() {
            let (x, y) = self.local(ev.position);
            self.ptr = Some((x, y));
            self.set_cursor(self.cursor_at(x, y, ev.modifiers.alt, cx), cx);
            return self.hover(x, y, cx);
        }
        if let Some(c) = self.drag_cursor() { self.set_cursor(c, cx); }
        if self.drag.is_none() || ev.pressed_button != Some(MouseButton::Left) { return; }
        let (x, y) = self.local(ev.position);
        self.mouse_drag(x, y, ev.modifiers, cx);
        cx.notify();
    }

    fn mouse_drag(&mut self, x: f32, y: f32, m: gpui::Modifiers, cx: &mut Context<Self>) {
        let Some(d) = self.data(cx) else { return };
        let g = self.geom_now();
        let (step, free) = (self.step(), m.platform || m.control);
        let Some(drag) = self.drag.clone() else { return };
        match drag {
            Drag::Notes { part, grab, ids, x0, y0, copy, moved } => {
                if !moved && (x - x0).abs() + (y - y0).abs() < 4.0 { return; }
                let moving = picked(&d.notes, &ids);
                let raw_dt = (x - x0) as f64 / g.ppt;
                let mut out = match part {
                    Part::Move => move_notes(&moving, &grab, raw_dt, ((y - y0) / g.row).round() as i32, &g, step, d.bar, free),
                    Part::Len => resize_len(&moving, &grab, g.tick(x), &g, step, d.bar, free),
                    Part::Start => resize_start(&moving, &grab, g.tick(x), &g, step, d.bar, free),
                };
                if copy && part == Part::Move { for n in &mut out { n.id = format!("copy:{}", n.id); } }
                // the grabbed note heard again at each new pitch it's moved to
                let was = self.draft.iter().chain(std::iter::once(&grab)).find(|n| n.id == grab.id || n.id == format!("copy:{}", grab.id)).map(|n| n.p);
                if let Some(g1) = out.iter().find(|n| n.id == grab.id || n.id == format!("copy:{}", grab.id)) && Some(g1.p) != was { self.hear_note(&d, g1, cx); }
                if let Some(g1) = out.iter().find(|n| n.id == grab.id || n.id == format!("copy:{}", grab.id)) {
                    let what = match part { Part::Move => inspect::Dragging::Move { copy }, Part::Len => inspect::Dragging::Length, Part::Start => inspect::Dragging::Start };
                    let w = inspect::drag_line(what, g1, self.bars(&d, cx));
                    crate::info::drag(cx, &w);
                }
                self.draft = out;
                self.drag = Some(Drag::Notes { part, grab, ids, x0, y0, copy, moved: true });
            }
            Drag::Box { x0, y0, add, base, .. } => {
                let mut ids = box_select(&d.notes, &g, (g.tick(x0), g.tick(x)), y0, y);
                if add { ids.extend(base.iter().cloned()); }
                crate::info::drag(cx, &format!("{} note{} selected", ids.len(), if ids.len() == 1 { "" } else { "s" }));
                self.sel = ids;
                self.drag = Some(Drag::Box { x0, y0, x1: x, y1: y, add, base });
            }
            Drag::Stem { lane, grab, ids, .. } => {
                let i = self.prefs.lanes.iter().position(|l| *l == Shown::Note(lane)).unwrap_or(0);
                let moving = picked(&d.notes, &ids);
                self.draft = set_lane_value(&moving, &grab, lane, g.lane_value(i, y));
                if let Some(g1) = self.draft.iter().find(|n| n.id == grab.id) {
                    let what = if lane == Lane::Chance { inspect::Dragging::Chance } else { inspect::Dragging::Velocity };
                    let w = inspect::drag_line(what, g1, self.bars(&d, cx));
                    crate::info::drag(cx, &w);
                }
                self.drag = Some(Drag::Stem { lane, grab, ids, moved: true });
            }
            Drag::CcDraw { lane, i, mut stroke, last_x } => {
                // Freehand: a point every few pixels along the stroke, thinned when it's written.
                if (x - last_x).abs() < 2.0 { return; }
                let v = g.lane_value(i, y);
                stroke.push((self.cc_tick(&g, &d, x, true), v));
                self.cc_draft = Some((lane.clone(), merge_stroke(d.cc.get(&lane).map_or(&[][..], |v| &v[..]), &stroke, false)));
                self.info = format!("{} {}", snapshot::cc::cc_name(&lane), snapshot::cc::cc_shown(&lane, v));
                crate::info::drag(cx, &self.info);
                self.drag = Some(Drag::CcDraw { lane, i, stroke, last_x: x });
            }
            Drag::CcPoint { lane, i, k, x0, y0, moved } => {
                if !moved && (x - x0).abs() + (y - y0).abs() < 3.0 { return; }
                let mut pts = d.cc.get(&lane).cloned().unwrap_or_default();
                if k >= pts.len() { return; }
                let v = g.lane_value(i, y);
                let t = self.cc_tick(&g, &d, g.x(pts[k].0 + g.shift) + (x - x0), free);
                pts[k] = (t, v);
                pts.sort_by(|a, b| a.0.total_cmp(&b.0));
                self.info = format!("{} {}", snapshot::cc::cc_name(&lane), snapshot::cc::cc_shown(&lane, v));
                let b = self.bars(&d, cx);
                let w = format!("{} · {}", self.info, crate::timefmt::bars(t + b.shift, b.tpb, b.beat, false));
                crate::info::drag(cx, &w);
                self.cc_draft = Some((lane.clone(), pts));
                self.drag = Some(Drag::CcPoint { lane, i, k, x0, y0, moved: true });
            }
            Drag::Field { f, y0 } => {
                if (y - y0).abs() >= 3.0 { crate::kit::value::scrub_pointer_by(cx.entity_id().as_u64(), true); }  // as in Live: hidden while it drags
                let picked = self.selected_notes(&d);
                if let Some((_, out)) = inspect::moved(f, &picked, inspect::drag_by(f, y - y0)) {
                    self.info = inspect::shown(f, &out, self.bars(&d, cx)).0;
                    crate::info::drag(cx, &format!("{} {}", f.label(), self.info));
                    self.draft = out;
                } else { self.draft.clear(); }
            }
            Drag::Size { y0, h0 } => {
                // Clamped to what fits now, and a stop at the top or the foot moves the drag's anchor there, so
                // dragging back moves the lanes at once (no dead stretch to drag through first).
                let n = self.prefs.lanes.len().max(1);
                let want = (h0 + (y0 - y) / n as f32).round();
                self.prefs.lane_h = clamp_lane(want, g.h, g.row, n);
                if self.prefs.lane_h != want { self.drag = Some(Drag::Size { y0: y, h0: self.prefs.lane_h }); }
                self.info = format!("Lanes {} px", self.prefs.lane_h);
                crate::info::drag(cx, &self.info);
            }
            Drag::Paint { p, mut cells, mut made } => {
                // a note per grid cell along the row the stroke started on
                let probe = Note { id: String::new(), ..self.drawn(&g, &d, x, y, free) };
                let cell = probe.t as i64;
                if cells.insert(cell) {
                    made.push(Note { p, ..probe });
                    self.draft = made.iter().map(|n| Note { id: format!("new:{}", n.t as i64), ..n.clone() }).collect();
                }
                self.drag = Some(Drag::Paint { p, cells, made });
            }
            Drag::Ruler { x0, y0, v0, ppt, at } => {
                // sideways scrolls, down zooms in (Live), up out; the tick first taken stays under the pointer
                let ppt2 = (ppt * 1.01f64.powf((y - y0) as f64)).clamp(view::MIN_PPT, view::MAX_PPT);
                let v = (at - (x0 - KEYS) as f64 / ppt2 - (x - x0) as f64 / ppt2).max(0.0);
                let _ = v0;
                self.view.borrow_mut().x = Some((v, ppt2));
            }
        }
    }

    fn mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.local(ev.position);
        self.ptr = Some((x, y));
        let after = self.cursor_at(x, y, ev.modifiers.alt, cx);
        self.set_cursor(after, cx);
        let Some(drag) = self.drag.take() else { return };
        crate::info::drag(cx, "");
        if matches!(drag, Drag::Field { .. }) { crate::kit::value::scrub_pointer(false); }
        let draft = std::mem::take(&mut self.draft);
        match drag {
            Drag::Notes { part, moved: true, copy, .. } => {
                let n = draft.len();
                let name = match (part, copy) {
                    (Part::Move, true) => "Copy Notes",
                    (Part::Move, false) => if n == 1 { "Move Note" } else { "Move Notes" },
                    _ => if n == 1 { "Resize Note" } else { "Resize Notes" },
                };
                let ids = self.write(name, draft, vec![], cx);
                if copy { self.sel = ids.into_iter().collect(); }
            }
            Drag::Notes { grab, ids, moved: false, .. } => {
                // a click on one of several selected notes picks just that one
                if ids.len() > 1 && !self.sel.is_empty() { self.sel = BTreeSet::from([grab.id]); }
            }
            Drag::Box { x0, x1, .. } if (x1 - x0).abs() > 2.0 => {
                // The box's time is the Arrangement's selection too, on this clip's track (EDT-SEL-11), and Play
                // starts at its start (#893).
                if let Some(d) = self.data(cx) {
                    let g = self.placed.borrow().1.clone();
                    let (a, b) = (g.tick(x0.min(x1)).max(d.clip.0), g.tick(x0.max(x1)).min(d.clip.1));
                    if b > a {
                        let r = editor_core::ranges::TimeRange { s: a, e: b, tracks: vec![d.track_id.clone()] };
                        self.seen_range = Some(r.clone());
                        let arranged = self.on_timeline(&d, cx);
                        self.doc.update(cx, |doc, cx| {
                            doc.range = Some(r);
                            if arranged { cx.emit(DocEvent::PlayFrom { tick: a, insert: None }); }
                            cx.notify();
                        });
                    }
                }
            }
            // A click on the empty grid: Play starts there, at the nearest grid line (Cmd: where it was pressed), as
            // after a click on the tracks (#893).
            Drag::Box { x0, .. } => {
                if let Some(d) = self.data(cx) && self.on_timeline(&d, cx) {
                    let g = self.placed.borrow().1.clone();
                    let free = ev.modifiers.platform || ev.modifiers.control;
                    let tick = snap_tick(g.tick(x0), self.step(), d.bar, free).max(0.0);
                    let track = d.track_id.clone();
                    self.doc.update(cx, |_, cx| cx.emit(DocEvent::PlayFrom { tick, insert: Some(track) }));
                }
            }
            Drag::Stem { lane, moved: true, .. } => {
                let what = if lane == Lane::Chance { "Chance" } else { "Velocity" };
                self.write(&format!("Set {what}"), draft, vec![], cx);
            }
            Drag::CcDraw { lane, stroke, .. } => {
                self.cc_draft = None;
                let Some(d) = self.data(cx) else { return };
                let pts = merge_stroke(d.cc.get(&lane).map_or(&[][..], |v| &v[..]), &stroke, true);
                self.write_cc(&format!("Draw {}", snapshot::cc::cc_name(&lane)), &lane, pts, cx);
            }
            Drag::CcPoint { lane, moved: true, .. } => {
                if let Some((_, pts)) = self.cc_draft.take() { self.write_cc(&format!("Move {} Point", snapshot::cc::cc_name(&lane)), &lane, pts, cx); }
            }
            Drag::Size { .. } => self.keep(),
            Drag::Field { f, .. } if !draft.is_empty() => {
                let name = inspect::moved(f, &draft, 0.0).map_or(match f { Field::Pitch => "Transpose Notes", Field::Start => "Move Notes", Field::Length => "Change Note Length", Field::Velocity => "Change Velocity", Field::Chance => "Change Chance" }, |x| x.0);
                self.write(name, draft, vec![], cx);
            }
            Drag::Paint { .. } if !draft.is_empty() => {
                if let Some(l) = draft.first().map(|n| n.d) { self.last_len = l; }
                let ids = self.write(if draft.len() == 1 { "Draw Note" } else { "Draw Notes" }, draft, vec![], cx);
                self.sel = ids.into_iter().collect();
            }
            _ => {}
        }
        self.cc_draft = None;
        cx.notify();
    }

    fn scroll(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(d) = self.data(cx) else { return };
        let g = self.geom_now();
        let dl = match ev.delta { ScrollDelta::Pixels(p) => p, ScrollDelta::Lines(l) => point(px(l.x * 40.0), px(l.y * 40.0)) };
        let (dx, dy) = (f32::from(dl.x), f32::from(dl.y));
        let (px_, _) = self.local(ev.position);
        let m = ev.modifiers;
        if m.platform || m.control {
            // As the timeline: exp(0.01) a pixel, a mouse notch (a line counts 33 px) 1.28x.
            let z = match ev.delta { ScrollDelta::Lines(l) => l.y as f64 * editor_core::keynav::ZOOM_LINE_PX, _ => dy as f64 };
            let (v0, ppt) = view::zoom_at(g.v0, g.ppt, px_.max(KEYS), editor_core::keynav::wheel_zoom(z));
            self.view.borrow_mut().x = Some((v0, ppt));
        } else if m.alt {
            self.prefs.row = view::row_after(self.prefs.row, dy);
            self.keep();
        } else if m.shift || dx.abs() > dy.abs() {
            let along = if m.shift && dx.abs() <= dy.abs() { dy } else { dx };
            let v0 = (g.v0 - along as f64 / g.ppt).max(0.0);
            self.view.borrow_mut().x = Some((v0, g.ppt));
        } else {
            let rows = (-dy / g.row).round() as i64;
            let top = (g.top as i64 + rows).clamp(0, g.max_top() as i64) as usize;
            self.view.borrow_mut().top_p = Some(g.list.get(top).copied().unwrap_or(127) as i64);
        }
        let _ = d;
        cx.notify();
    }

    /// A trackpad pinch zooms the notes at the pointer, as Cmd+scroll does.
    fn pinch(&mut self, ev: &gpui::PinchEvent, cx: &mut Context<Self>) {
        if self.data(cx).is_none() { return; }
        let g = self.geom_now();
        let (px_, _) = self.local(ev.position);
        let (v0, ppt) = view::zoom_at(g.v0, g.ppt, px_.max(KEYS), editor_core::keynav::pinch_zoom(ev.delta));
        self.view.borrow_mut().x = Some((v0, ppt));
        cx.notify();
    }

    // ---------- keys ----------

    fn key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let m = ev.keystroke.modifiers;
        let cmd = m.platform || m.control;
        let Some(d) = self.data(cx) else { return };
        let step = self.step();
        let g = self.geom_now();
        let nudge_sel = |this: &mut Self, dt: f64, dp: i64, cx: &mut Context<Self>| {
            let picked = this.selected_notes(&d);
            if picked.is_empty() { return; }
            let moved = nudge(&picked, dt, dp, this.snap_scale(&d));
            // ↑ ↓ heard as a drag to another pitch is (Live): the top note moved
            if dp != 0 && let Some(n) = moved.iter().max_by_key(|n| n.p) { this.hear_note(&d, n, cx); }
            this.write(if picked.len() == 1 { "Move Note" } else { "Move Notes" }, moved, vec![], cx);
        };
        match ev.keystroke.key.as_str() {
            "z" if cmd => {
                let redo = m.shift;
                let n = self.doc.update(cx, |d, cx| if redo { d.redo(cx) } else { d.undo(cx) });
                self.info = match n {
                    Some(_) => self.doc.read(cx).last_step.clone().unwrap_or_default(),
                    None => format!("Nothing to {}", if redo { "redo" } else { "undo" }),
                };
            }
            "a" if cmd => self.sel = d.notes.iter().map(|n| n.id.clone()).collect(),
            "u" if cmd => self.quantize(cx),
            "0" if !cmd => self.deactivate_selected(cx),
            "b" if !cmd => {
                self.draw = !self.draw;
                self.info = if self.draw { "Draw mode".into() } else { "Select mode".into() };
                if let Some((x, y)) = self.ptr { self.set_cursor(self.cursor_at(x, y, m.alt, cx), cx); }
            }
            // Duplicate Notes (pick 37): copies right after the selection, selected.
            "d" if cmd && !m.shift => {
                let picked = self.selected_notes(&d);
                if picked.is_empty() { return; }
                let ids = self.write("Duplicate Notes", editor_core::keynav::duplicate_notes(&picked, step), vec![], cx);
                self.sel = ids.into_iter().collect();
            }
            // Z: zoomed to the selected notes (or all of them), X: back (pick 39, Live).
            "z" if !cmd && !m.alt && !m.shift => {
                let sel = self.selected_notes(&d);
                let these = if sel.is_empty() { &d.notes } else { &sel };
                if these.is_empty() { return; }
                let a = these.iter().map(|n| n.t).fold(f64::INFINITY, f64::min) + g.shift;
                let b = these.iter().map(|n| n.t + n.d).fold(f64::NEG_INFINITY, f64::max) + g.shift;
                let pitches: Vec<i64> = these.iter().map(|n| n.p).collect();
                let was = self.view.borrow().clone();
                self.zoom_back.push(was);
                let mut v = self.view.borrow_mut();
                v.x = Some(view::zoom_to(a, b, g.grid_w()));
                v.top_p = Some(view::top_pitch(&pitches, g.rows()));
            }
            "x" if !cmd && !m.alt && !m.shift => {
                let Some(back) = self.zoom_back.pop() else { return };
                *self.view.borrow_mut() = back;
            }
            // + and − (Live's zoom keys, Cmd too as the timeline's): in or out around the grid's middle.
            "=" | "+" | "-" if !m.alt => {
                let Some((v0, ppt)) = self.view.borrow().x else { return };
                let f = if ev.keystroke.key == "-" { 1.0 / view::ZOOM_KEY } else { view::ZOOM_KEY };
                self.view.borrow_mut().x = Some(view::zoom_at(v0, ppt, KEYS + g.grid_w() / 2.0, f));
            }
            // Length from the keyboard (pick 36): a grid step, Option a 1/16 of one.
            "left" | "right" if !cmd && m.shift => {
                let picked = self.selected_notes(&d);
                if picked.is_empty() { return; }
                self.write("Change Note Length", editor_core::keynav::note_lengths(&picked, step, ev.keystroke.key == "right", m.alt), vec![], cx);
            }
            "delete" | "backspace" if !cmd => self.delete_selected(cx),
            "escape" => { self.sel.clear(); }
            // Transpose (#833): the key set's own keys (commands::ROLL_KEYS); a move past C-2..G8 is refused whole,
            // so an octave stays an octave and the chord keeps its shape.
            "up" | "down" => {
                let typed = format!("{}{}{}{}", if cmd { "cmd-" } else { "" }, if m.alt { "alt-" } else { "" }, if m.shift { "shift-" } else { "" }, ev.keystroke.key);
                // Logic's Select Highest / Lowest Notes: among the selected notes, or all of them with none selected.
                if let Some(highest) = crate::commands::roll_pick(crate::commands::KeySet::saved(), &typed) {
                    let picked = self.selected_notes(&d);
                    let from = if picked.is_empty() { &d.notes } else { &picked };
                    self.sel = chord_edge(from, highest).into_iter().collect();
                    self.info = if highest { "Select Highest Notes".into() } else { "Select Lowest Notes".into() };
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                let Some(dp) = crate::commands::roll_transpose(crate::commands::KeySet::saved(), &typed) else { return };
                let picked = self.selected_notes(&d);
                if !picked.is_empty() && !transpose_fits(&picked, dp) {
                    self.info = "The notes stay within C-2 to G8".into();
                } else {
                    nudge_sel(self, 0.0, dp, cx);
                }
            }
            "left" if !cmd => nudge_sel(self, -step, 0, cx),
            "right" if !cmd => nudge_sel(self, step, 0, cx),
            _ => return,
        }
        let _ = g;
        cx.stop_propagation();
        cx.notify();
    }

    // ---------- the clip's line above the roll, and the Notes or Tools panel ----------

    /// The Detail View's one row over the roll (picks 1, 2, 5, 11): the bar's start (Clip | Track, the color square, the
    /// name), the clip's half in four fixed slots (Start, Length, Loop with its start and length), the half that follows
    /// your hand (the selected notes' Pitch, Start, Length, Velocity and Chance, else the note count), the roll's grid
    /// state (Grid, Draw, Snap to Key, Preview) and the bar's end (Mute, Zoom to Clip, Hide). A 2 px spine in the
    /// track's color down its left edge ties it to the clip (the thread). Set, Lock for Agents and Scale are in the
    /// right-click menu; Quantize's settings open from there too.
    fn top_bar(&mut self, d: &ClipData, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let song = self.doc.read(cx).song.clone();
        // A narrow window wraps the row (as the Detail View's bar did), so every part stays in reach.
        let mut bar = div().id("roll-bar").relative().flex().flex_wrap().flex_none().items_center().gap(theme::sp(2.)).min_h(px(theme::H_BAR)).pl(theme::sp(3.)).pr(theme::sp(2.)).py(theme::sp(0.5))
            // Lighter panels P-h (Leo 2026-12-03): the fields fill-3 with no frame, the line under the row debossed.
            .border_b_1().border_color(crate::kit::line::clear()).child(crate::kit::line::edge(crate::kit::line::Side::Bottom))
            .bg(theme::c(theme::FILL_2_SOLID)).text_size(px(theme::T_XS))
            .child(div().absolute().left_0().top_0().bottom_0().w(theme::sp(0.5)).bg(theme::c(d.color)));
        let ends = self.bar.clone().map(|b| b.update(cx, |b, cx| b.ends(window, cx)));
        let (left_end, right_end) = match ends { Some(e) => (Some(e.left), Some(e.right)), None => (None, None) };
        bar = bar.children(left_end);
        if self.bar.is_none() { bar = bar.child(div().flex_none().max_w(px(LABEL_W * 2.0)).name_line().text_color(theme::c(theme::FG)).child(d.name.clone())); }
        let Some(c) = find_clip(&song, &d.id) else { return bar.children(right_end) };
        let Some(map) = song.tempo.clone() else { return bar.children(right_end) };
        let t = crate::clipprops::texts(&song, &c, None);
        let lp = c.ml;
        // With a picture, Start reads and takes timecode (pick 16).
        let tc = editor_core::comment_export::tick_tc(&song, c.span.s);
        let has_tc = tc.is_some();
        // Its drag then moves the timecode part under the press, at the picture's rate (as ClipPanel::refresh; #737).
        let tc_fps = tc.is_some().then(|| editor_core::picture_edit::picture_rate(&song.picture).fps.round() as u32);
        let start = tc.unwrap_or_else(|| t.start.clone());
        let texts: Vec<String> = vec![start, t.end.clone(), t.length.clone(),
            lp.map_or_else(String::new, |l| crate::timefmt::pos(&map, l.0 + d.shift)), lp.map_or_else(String::new, |l| crate::timefmt::length(&map, l.0 + d.shift, l.1))];
        // The rate on every refresh: a new picture rate can leave the text as it was (CodeRabbit on #737).
        if let Some((_, e)) = self.cfields.iter().find(|(f, _)| *f == CF::Start) { e.update(cx, |e, _| e.tc_fps = tc_fps); }
        // Values changed elsewhere (a drag, Undo) show; a field being typed in keeps its text.
        if self.cshown.as_ref() != Some(&(c.id.clone(), texts.clone())) {
            let first = self.cshown.as_ref().is_none_or(|(id, _)| id != &c.id);
            for (i, (_, e)) in self.cfields.clone().into_iter().enumerate() {
                if !first && e.read(cx).focus_handle(cx).is_focused(window) { continue; }
                let s = texts[i].clone();
                e.update(cx, |e, cx| e.set_text(s, cx));
            }
            self.cshown = Some((c.id.clone(), texts));
        }
        let box_w = |f: CF| if f == CF::Start && has_tc { TC_BOX } else { SLOT_BOX };
        let field = |f: CF| div().w(px(box_w(f))).flex_none().child(self.cfields.iter().find(|x| x.0 == f).unwrap().1.clone());
        let label = |s: &'static str| div().flex_1().name_line().text_color(theme::c(theme::FG_3)).child(s);
        let slot = |s: &'static str, f: CF| div().w(px(SLOT_W + box_w(f) - SLOT_BOX)).flex_none().flex().items_center().gap(theme::sp(1.)).child(label(s)).child(field(f));
        let sep = || div().flex_none().w(px(theme::LINE_W)).h(px(theme::H_CTL_XS)).bg(theme::c(theme::FILL_3));
        let me = cx.entity().downgrade();
        let act = |f: fn(&mut RollView, &mut Context<RollView>)| { let me = me.clone(); move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| { let _ = me.update(cx, |t, cx| { f(t, cx); cx.notify(); }); } };
        let looped = lp.is_some();
        let slot_clip = is_slot_clip(&song, &c.id);
        let others = c.alias.as_ref().map(|a| song.clips.iter().filter(|x| x.alias.as_ref() == Some(a) && x.id != c.id).count());
        // The clip's half: four fixed slots, so its values never move (a Session clip has no place on the timeline:
        // its Start slot stays empty and keeps its room).
        let clip_half = div().flex().flex_none().items_center().gap(theme::sp(1.))
            .child(if slot_clip { div().w(px(SLOT_W)).flex_none() } else { slot("Start", CF::Start) })
            .child(slot("Length", CF::Length))
            .child(div().w(px(SLOT_W)).flex_none().flex().items_center().gap(theme::sp(1.))
                .child(Push::new("roll-loop", "Loop").small().tone(if looped { Tone::Lit } else { Tone::Plain }).on_click(act(|t, cx| t.toggle_loop(cx)))))
            .child(div().w(px(SLOT_W)).flex_none().flex().items_center().gap(theme::sp(1.))
                .when(looped, |d| d.child(field(CF::LoopStart)).child(field(CF::LoopLen))));
        bar = bar.child(sep()).child(clip_half).child(sep()).child(self.hand_half(d, &others, window, cx));
        // The roll's grid state at the row's end (pick 5): Grid, Draw, Snap to Key (with a scale), Preview.
        let has_scale = d.scale.as_ref().is_some_and(|s| scale_steps(&s.1).is_some());
        let mut grid = crate::kit::Select::new("roll-grid-pick", self.prefs.grid.clone()).width(56.).small();
        for g in GRIDS { grid = grid.option(g, format!("1/{g}")); }
        let grid = grid.on_change(bind(me.clone(), |t, v| { t.prefs.grid = v.to_string(); t.info = format!("Grid 1/{v}"); t.keep(); }));
        bar.child(div().flex_1())
            .child(div().flex().flex_none().items_center().gap(theme::sp(1.))
                .child(div().text_color(theme::c(theme::FG_3)).child("Grid")).child(grid)
                .child(Push::new("roll-draw", "Draw").small().tone(if self.draw { Tone::Lit } else { Tone::Plain }).on_click(act(|t, cx| t.toggle_draw(cx))))
                .when(has_scale, |b| b.child(Push::new("roll-key", "Snap to Key").small().tone(if self.prefs.snap_key { Tone::Lit } else { Tone::Plain })
                    .on_click(act(|t, _| { t.prefs.snap_key = !t.prefs.snap_key; t.keep(); }))))
                .child(Push::new("roll-preview", "Preview").small().tone(if self.prefs.preview { Tone::Lit } else { Tone::Plain }).on_click(act(|t, _| t.toggle_preview()))))
            .children(right_end)
    }

    /// The row's half that follows your hand (pick 2): the selected notes' values, each typed (Return) or dragged on
    /// its name ("Mixed" where they differ); with none selected, the clip's note count and its alias line.
    fn hand_half(&mut self, d: &ClipData, others: &Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let picked = self.selected_notes(d);
        let mut half = div().flex().flex_none().items_center().gap(theme::sp(1.));
        if picked.is_empty() {
            let me = cx.entity().downgrade();
            return half.child(div().flex_none().whitespace_nowrap().text_color(theme::c(theme::FG_3)).child(editor_core::roll::settings::count_line(&d.notes).split(" · ").next().unwrap_or_default().to_string()))
                .children(others.map(|n| div().flex().flex_none().items_center().gap(theme::sp(1.)).child(div().text_color(theme::c(theme::FG_2)).child(editor_core::roll::settings::alias_line(n)))
                    .child(Push::new("roll-alias-unlink", "Unlink").small().on_click(move |_, _, cx| { let _ = me.update(cx, |t, cx| { t.unlink_alias(cx); cx.notify(); }); }))));
        }
        let b = self.bars(d, cx);
        for (f, e) in self.fields.clone() {
            let (text, mixed) = inspect::shown(f, &picked, b);
            let text = if mixed { "Mixed".to_string() } else { text };
            if !e.read(cx).focus_handle(cx).is_focused(window) && e.read(cx).text() != text { e.update(cx, |e, cx| e.set_text(text, cx)); }
            half = half.child(div().flex().flex_none().items_center().gap(theme::sp(1.))
                .child(div().id(SharedString::from(format!("note-{}", f.label().to_lowercase())))
                    .whitespace_nowrap().text_color(theme::c(theme::FG_3)).cursor_ns_resize()
                    .on_mouse_down(MouseButton::Left, cx.listener(move |t, ev: &MouseDownEvent, _, cx| {
                        if t.sel.is_empty() { return; }
                        // A field drag whose let-go never came ends first (the pointer back); the pointer comes back here.
                        crate::kit::value::scrub_pointer(false);
                        crate::kit::value::mark_pointer();
                        t.drag = Some(Drag::Field { f, y0: t.local(ev.position).1 });
                        cx.stop_propagation();
                    }))
                    .child(f.label()))
                .child(div().w(px(if f == Field::Start { SLOT_BOX + 8.0 } else { SLOT_BOX })).flex_none().child(e)));
        }
        half
    }
    fn toggle_draw(&mut self, cx: &mut Context<Self>) {
        self.draw = !self.draw;
        self.info = if self.draw { "Draw mode".into() } else { "Select mode".into() };
        if let Some((x, y)) = self.ptr { let c = self.cursor_at(x, y, false, cx); self.set_cursor(c, cx); }
    }

    /// The Notes or Tools panel beside the roll while its button is lit (closed: `Tab::Settings`, the roll full width).
    fn panel(&mut self, d: &ClipData, _window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        let body = match self.tab {
            Tab::Settings => return None,
            // The Notes panel went into the row (pick 2); Quantize's settings open from the right-click menu.
            Tab::Tools => self.quantize_settings(d, cx),
        };
        Some(div().id("roll-side").flex().flex_col().flex_none().w(px(SIDE_W)).h_full().overflow_y_scroll()
            .gap(theme::sp(1.5)).px(theme::sp(2.5)).py(theme::sp(2.))
            .border_r_1().border_color(crate::kit::line::edge_color()).bg(theme::c(theme::FILL_2))
            .text_size(px(theme::T_BASE))
            .child(body).scroll_bar("roll-side"))
    }

    // ---------- the clip's settings ----------

    /// The playhead in ticks (Set).
    fn playhead(&self, cx: &gpui::App) -> f64 {
        let song = self.doc.read(cx).song.clone();
        let pos = self.mix.as_ref().map_or(0.0, |m| m.read(cx).transport.pos);
        song.tempo.as_ref().map_or(0.0, |m| m.tick_at(pos))
    }
    fn clip_now(&self, cx: &gpui::App) -> Option<(std::rc::Rc<Song>, std::sync::Arc<project::types::Clip>)> {
        let song = self.doc.read(cx).song.clone();
        let c = find_clip(&song, self.clip.as_ref()?)?;
        Some((song, c))
    }
    /// Start or End to the playhead (Set), one Undo step.
    fn set_to_playhead(&mut self, start: bool, cx: &mut Context<Self>) {
        let at = self.playhead(cx);
        let Some((song, c)) = self.clip_now(cx) else { return };
        if start { self.trim(crate::clipprops::trim_start(&song, &c, at), "Trim Clip Start", cx) } else { self.trim(crate::clipprops::trim_to(&song, &c, at - c.span.s, None), "Trim Clip End", cx) }
    }
    fn trim(&mut self, span: Option<project::types::Span>, name: &str, cx: &mut Context<Self>) {
        let (Some(span), Some(id)) = (span, self.clip.clone()) else { return };
        let Some((song, c)) = self.clip_now(cx) else { return };
        if c.lock { return; } // Lock Clip: no trimming
        if is_slot_clip(&song, &id) {
            // A Session clip: only its length (its loop length, in ticks of the steady 120 BPM source) changes.
            if span.s != c.span.s || span.o != c.span.o { return; }
            let len = (span.n / (60.0 / 120.0 / PPQ * song.rate)).round();
            self.doc.update(cx, |d, cx| d.write("Change Clip Length", cx, move |e| e.set_slot_clip(&id, project::edit::SlotFields { len: Some(len), ..Default::default() })));
            self.info = "Change Clip Length".into();
            return;
        }
        self.doc.update(cx, |d, cx| d.write(name, cx, move |e| e.set_span(&id, span, true)));
        self.info = name.to_string();
    }
    /// A Settings field typed: Start, End and Length trim the clip; Loop and Loop Len. move and size its loop.
    fn clip_typed(&mut self, f: CF, s: &str, cx: &mut Context<Self>) {
        let Some((song, c)) = self.clip_now(cx) else { return };
        let Some(map) = song.tempo.clone() else { return };
        let Some(d) = self.data(cx) else { return };
        match f {
            CF::Start => if let Some(t) = editor_core::comment_export::tc_tick(&song, s).or_else(|| crate::timefmt::parse_pos(&map, s)) { self.trim(crate::clipprops::trim_start(&song, &c, t), "Trim Clip Start", cx) },
            CF::End => if let Some(t) = crate::timefmt::parse_pos(&map, s) { self.trim(crate::clipprops::trim_to(&song, &c, t - c.span.s, None), "Trim Clip End", cx) },
            CF::Length => {
                let (tpb, beat) = (map.ticks_per_bar_at(c.span.s), map.beat_ticks_at(c.span.s));
                if let Some(len) = crate::timefmt::parse_bars(s, tpb, beat, true) { self.trim(crate::clipprops::trim_to(&song, &c, len, None), "Trim Clip End", cx) }
            }
            CF::LoopStart | CF::LoopLen => {
                let Some(lp) = c.ml else { return };
                let next = if f == CF::LoopStart {
                    crate::timefmt::parse_pos(&map, s).map(|t| editor_core::roll::settings::loop_moved(lp, t, d.shift))
                } else {
                    let at = lp.0 + d.shift;
                    crate::timefmt::parse_bars(s, map.ticks_per_bar_at(at), map.beat_ticks_at(at), true).map(|l| editor_core::roll::settings::loop_sized(lp, l))
                };
                if let Some(n) = next.filter(|n| *n != lp) { self.set_loop(Some(n), if f == CF::LoopStart { "Move Loop" } else { "Change Loop Length" }, cx); }
            }
        }
    }
    fn set_loop(&mut self, lp: Option<(f64, f64)>, name: &str, cx: &mut Context<Self>) {
        let Some(id) = self.clip.clone() else { return };
        self.doc.update(cx, |d, cx| d.write(name, cx, move |e| e.set_midi_loop(&id, lp, true)));
        self.info = name.to_string();
    }
    /// Loop: on, the notes in the loop repeat over the clip (one bar from where it shows); off, they play once.
    fn toggle_loop(&mut self, cx: &mut Context<Self>) {
        let Some((_, c)) = self.clip_now(cx) else { return };
        let Some(d) = self.data(cx) else { return };
        if c.ml.is_some() { return self.set_loop(None, "Unloop Clip", cx); }
        let o = d.clip.0 - d.shift;
        self.set_loop(Some(editor_core::roll::settings::loop_on(o, d.clip.1 - d.clip.0, d.bar)), "Loop Clip", cx);
    }
    /// Lock for Agents (pick 15): agents leave this clip's notes alone; you can still edit them.
    fn toggle_agent_lock(&mut self, cx: &mut Context<Self>) {
        let Some((_, c)) = self.clip_now(cx) else { return };
        let (id, on) = (c.id.clone(), !c.nl);
        self.doc.update(cx, |d, cx| d.write(if on { "Lock Clip for Agents" } else { "Unlock Clip for Agents" }, cx, move |e| e.lock_clip_notes(&id, on, true)));
    }
    fn unlink_alias(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.clip.clone() else { return };
        self.doc.update(cx, |d, cx| d.write("Unlink Alias", cx, move |e| { e.unlink_aliases(&[id]); e.commit(); }));
    }

    // ---------- the lanes' bar and menus ----------

    fn pick_lanes(&mut self, next: Vec<Shown>) { self.prefs.lanes = next; self.keep(); }

    /// What a lane shows, from its name (`at` its place) or the bar's More (None: shown or hidden, as the buttons).
    fn lane_menu(&self, at: Option<usize>, d: &ClipData, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let me = cx.entity().downgrade();
        let cur = self.prefs.lanes.clone();
        let is = |l: &Shown| match at { None => cur.contains(l), Some(i) => cur.get(i) == Some(l) };
        let pick = |l: Shown| {
            let (me, cur) = (me.clone(), cur.clone());
            move |_: &mut Window, cx: &mut gpui::App| {
                let next = match at { None => toggle_lane(&cur, l.clone()), Some(i) => place_lane(&cur, l.clone(), i) };
                let _ = me.update(cx, |t, cx| { t.pick_lanes(next); t.menu = None; cx.notify(); });
            }
        };
        let mut v = vec![];
        if at.is_some() {
            for l in [Shown::Note(Lane::Velocity), Shown::Note(Lane::Chance)] { v.push(MenuItem::new(l.name(), pick(l.clone())).checked(is(&l))); }
            v.push(MenuItem::Divider);
        }
        let used: Vec<&String> = d.cc.keys().collect();
        let mut ccs: Vec<String> = snapshot::cc::CC_NAMED.iter().map(|x| x.0.to_string()).collect();
        let mut extra: Vec<String> = used.iter().filter(|u| !ccs.contains(u)).map(|u| u.to_string()).collect();
        extra.sort_by_key(|x| x.parse::<u32>().unwrap_or(0));
        ccs.extend(extra);
        for id in ccs {
            let l = Shown::Cc(id.clone());
            if at.is_none() && BAR_LANES.contains(&l.id().as_str()) { continue; }
            let hint = if d.cc.contains_key(&id) { Some("in use".to_string()) } else if id.bytes().all(|b| b.is_ascii_digit()) { Some(format!("CC {id}")) } else { None };
            let mut it = MenuItem::new(l.name(), pick(l.clone())).checked(is(&l));
            if let Some(h) = hint { it = it.key(h); }
            v.push(it);
        }
        v
    }

    /// The lanes' bar on the roll's foot (Live 12's lane buttons; pick 4): a tab per lane (on shows it), a dot on a
    /// tab whose lane has data in this clip, More for the other controller lanes, and at the right end the selected
    /// notes' value in the lane shown (or the one being dragged).
    fn lane_bar(&self, d: &ClipData, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let me = cx.entity().downgrade();
        let cur = self.prefs.lanes.clone();
        let has = |l: &Shown| match l {
            Shown::Note(Lane::Velocity) => false, // every note has one: a dot there says nothing (Leo 2026-12-04, pin 100)
            Shown::Note(Lane::Chance) => d.notes.iter().any(|n| n.c.is_some_and(|c| c < 1.0)),
            Shown::Cc(id) => d.cc.get(id).is_some_and(|p| !p.is_empty()),
        };
        let btn = |id: String, label: String, on: bool, dot: bool| {
            div().id(SharedString::from(id)).role(gpui::Role::Button).aria_label(SharedString::from(label.clone()))
                .when(on, |d| d.aria_toggled(gpui::Toggled::True))
                .flex().flex_none().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1))
                // The lane showing is lit grey, as the History and browser toggles (blue is for a pick).
                .bg(theme::c(if on { theme::FILL_4 } else { theme::FILL_3 })).text_color(theme::c(if on { theme::FG } else { theme::FG_2 }))
                .text_size(px(theme::T_XS)).hover(|s| s.opacity(theme::O_HOVER))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(label)
                .when(dot, |b| b.child(div().size(theme::sp(1.)).flex_none().rounded(theme::round(4.)).bg(theme::c(if on { theme::FG } else { theme::FG_2 }))))
        };
        let extra = cur.iter().find(|l| !BAR_LANES.contains(&l.id().as_str())).cloned();
        // The readout: the selected notes' value in the first lane shown, "Mixed" when they differ; a drag's value wins.
        let readout = match (self.held_value(), cur.first()) {
            (Some((_, v)), Some(l)) => Some((l.name(), v)),
            (None, Some(Shown::Note(lane))) => lane_readout(*lane, d.notes.iter().filter(|n| self.sel.contains(&n.id))).map(|w| (Shown::Note(*lane).name(), w)),
            _ => None,
        };
        div().id("roll-lanes").role(gpui::Role::Toolbar).aria_label("Lanes under the piano roll")
            .w_full().h(px(LANE_BAR)).flex().items_center().gap(theme::sp(1.)).px(theme::sp(1.))
            .children(BAR_LANES.iter().map(|id| {
                let l = Shown::parse(id).unwrap();
                let (me, cur, l2) = (me.clone(), cur.clone(), l.clone());
                btn(format!("roll-lane-{id}"), l.name(), cur.contains(&l), has(&l)).on_click(move |_, _, cx| {
                    let next = toggle_lane(&cur, l2.clone());
                    let _ = me.update(cx, |t, cx| { t.pick_lanes(next); cx.notify(); });
                })
            }))
            .child(btn("roll-lane-more".into(), extra.as_ref().map_or("More ▾".into(), |l| format!("{} ▾", l.name())), extra.is_some(), extra.as_ref().is_some_and(|l| has(l)))
                .on_click({ let me = me.clone(); move |ev, _, cx| {
                    let at = (f32::from(ev.position().x), f32::from(ev.position().y));
                    let _ = me.update(cx, |t, cx| { t.menu = Some((None, at)); cx.notify(); });
                } }))
            .child(div().flex_1())
            .children(readout.map(|(l, v)| crate::kit::value_row(l, v)))
    }
}

impl RollView {
    /// Scale ▸ in the roll's right-click menu: None or a root, then the mode for the root picked.
    fn scale_menu(&self, d: &ClipData, cx: &mut Context<Self>) -> MenuItem {
        let me = cx.entity().downgrade();
        let cur = d.scale.clone();
        let pick = |s: Option<(i64, String)>| { let me = me.clone(); move |_: &mut Window, cx: &mut gpui::App| { let s = s.clone(); let _ = me.update(cx, |t, cx| { t.notes_menu = None; t.set_scale(s, cx); }); } };
        let mode = cur.as_ref().map_or("major".to_string(), |s| s.1.clone());
        let mut items = vec![MenuItem::new("None", pick(None)).checked(cur.is_none()), MenuItem::Divider];
        for (i, r) in SCALE_ROOTS.iter().enumerate() {
            items.push(MenuItem::new(*r, pick(Some((i as i64, mode.clone())))).checked(cur.as_ref().is_some_and(|s| s.0.rem_euclid(12) == i as i64)));
        }
        if let Some((root, m)) = &cur {
            items.push(MenuItem::Divider);
            for (id, l) in SCALE_MODES { items.push(MenuItem::new(l, pick(Some((*root, id.to_string())))).checked(m == id)); }
        }
        MenuItem::sub(cur.as_ref().map_or("Scale".to_string(), |s| format!("Scale: {}", scale_name(s))), items)
    }
    fn set_scale(&mut self, s: Option<(i64, String)>, cx: &mut Context<Self>) {
        self.doc.update(cx, |d, cx| d.write("Scale", cx, |e| e.set_scale(s.as_ref().map(|(r, m)| (*r, m.as_str())))));
        self.info = s.as_ref().map_or("No scale".to_string(), |s| format!("Scale: {}", scale_name(s)));
        // Fold's Scale means nothing without one
        if s.is_none() && self.prefs.fold == Fold::Scale { self.prefs.fold = Fold::All; self.keep(); }
        cx.notify();
    }
    /// Fold's next step from the corner: All, Notes, then Scale while the project has one.
    fn step_fold(&mut self, d: &ClipData) {
        let has_scale = d.scale.as_ref().is_some_and(|s| scale_steps(&s.1).is_some());
        self.prefs.fold = next_fold(self.prefs.fold, has_scale);
        self.info = format!("Fold: {}", fold_word(self.prefs.fold));
        self.keep();
    }
    /// The Quantize panel's row (midiTools.ts tool settings): Groove, Feel, Strength, Swing and Ends, then Apply.
    fn quantize_settings(&self, d: &ClipData, cx: &mut Context<Self>) -> gpui::Div {
        let me = cx.entity().downgrade();
        let q = self.prefs.q.clone();
        let pct = |id: &'static str, cur: f64, f: fn(&mut QSet, f64)| {
            let me = me.clone();
            let mut s = Select::new(id, format!("{}", (cur * 100.0).round() as i64)).width(64.);
            for p in (0..=100).step_by(10) { s = s.option(p.to_string(), format!("{p} %")); }
            s.on_change(move |v, _, cx| {
                let x = v.parse::<f64>().unwrap_or(0.0) / 100.0;
                let _ = me.update(cx, |t, cx| { f(&mut t.prefs.q, x); t.keep(); cx.notify(); });
            })
        };
        let mut groove = Select::new("roll-q-groove", ops::groove_option(&q.groove)).width(140.).option("grid", "None (the grid)");
        for g in &d.grooves { groove = groove.option(ops::groove_option(&Some(g.name.clone())), g.name.clone()); }
        let (me1, me2, me3) = (me.clone(), me.clone(), me.clone());
        let on_groove = groove.on_change(move |v, _, cx| {
            let g = ops::groove_pick(v.as_ref());
            let _ = me1.update(cx, |t, cx| { t.prefs.q.groove = g; t.keep(); cx.notify(); });
        });
        let straight = q.groove.as_ref().is_none_or(|n| !d.grooves.iter().any(|g| &g.name == n));
        let mut grid = Seg::new("roll-grid", self.prefs.grid.clone()).small();
        for g in GRIDS { grid = grid.item(g, format!("1/{g}")); }
        let grid = grid.on_change(bind(me.clone(), |t, v| { t.prefs.grid = v.to_string(); t.keep(); }));
        // The web's Tools tab: Quantize on the selected notes, or all of the clip's.
        div().flex().flex_col().gap(theme::sp(1.5))
            .children(straight.then(|| srow().child(slabel("Grid")).child(grid)))
            .child(srow().child(slabel("Groove")).child(on_groove))
            .children((!straight).then(|| srow().child(slabel("Feel")).child(pct("roll-q-feel", q.feel, |q, x| q.feel = x))))
            .child(srow().child(slabel("Strength")).child(pct("roll-q-strength", q.strength, |q, x| q.strength = x)))
            .children(straight.then(|| srow().child(slabel("Swing")).child(pct("roll-q-swing", q.swing, |q, x| q.swing = x))))
            .child(Checkbox::new("roll-q-ends", "Move Ends", q.ends).on_toggle(move |on, _, cx| {
                let _ = me2.update(cx, |t, cx| { t.prefs.q.ends = on; t.keep(); cx.notify(); });
            }))
            .child(div().flex().child(Push::new("roll-q-apply", if self.sel.is_empty() { "Apply to All Notes".to_string() } else { format!("Apply to {} Note{}", self.sel.len(), if self.sel.len() == 1 { "" } else { "s" }) })
                .small().tone(Tone::Main).on_click(move |_, _, cx| { let _ = me3.update(cx, |t, cx| { t.quantize(cx); cx.notify(); }); })))
    }
}

/// The column's rows, labels, units and help lines (the web's grid of label and control).
fn srow() -> gpui::Div { div().flex().items_center().gap(theme::sp(1.5)).min_h(px(theme::H_CTL_SM)) }
fn slabel(s: &'static str) -> gpui::Div { div().w(px(LABEL_W)).flex_none().text_color(theme::c(theme::FG_2)).child(s) }


/// A toolbar control's change handler: runs `f` on the roll and redraws.
fn bind(me: gpui::WeakEntity<RollView>, f: fn(&mut RollView, &str)) -> impl Fn(&gpui::SharedString, &mut Window, &mut gpui::App) + 'static {
    move |v, _, cx| { let _ = me.update(cx, |t, cx| { f(t, v.as_ref()); cx.notify(); }); }
}

impl Render for RollView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(d) = self.data(cx) else {
            return div().size_full().bg(theme::c(theme::PAGE)).flex().items_center().justify_center().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Select a MIDI clip to edit its notes.").into_any_element();
        };
        // notes a collaborator or Undo took out leave the selection
        let have: BTreeSet<&str> = d.notes.iter().map(|n| n.id.as_str()).collect();
        self.sel.retain(|id| have.contains(id.as_str()));
        // A time selection made on the Arrangement over this clip's track picks the notes starting in it.
        let range = self.doc.read(cx).range.clone();
        if range != self.seen_range {
            if let Some(r) = range.as_ref().filter(|r| r.tracks.contains(&d.track_id)) { self.sel = notes_in_range(&d.notes, d.shift, r.s, r.e); }
            self.seen_range = range.clone();
        }
        let shade = range.filter(|r| r.tracks.contains(&d.track_id)).map(|r| (r.s, r.e));
        // Motion rec 10: while the song plays, the keys of the notes sounding on this track light in its color, as
        // Live's piano roll does, and the playhead runs over the notes (folded into the loop past its end); the roll
        // is drawn again each frame while the song plays (the window draws every frame then).
        let at = self.mix.as_ref().and_then(|m| play_tick(&self.doc.read(cx).song, m.read(cx), &d));
        // A Session clip's tick is already inside its pass: the launcher loops the whole clip, not its loop marks.
        let lp_heard = if is_slot_clip(&self.doc.read(cx).song, &d.id) { None } else { d.lp };
        let sounding = at.map_or_else(BTreeSet::new, |ph| sounding(&d.notes, d.shift, d.clip, lp_heard, ph));
        let playhead = at.and_then(|ph| in_clip(d.clip, lp_heard, ph));
        let top = self.top_bar(&d, window, cx);
        let side = self.panel(&d, window, cx);
        let shown = if self.draft.is_empty() { paint::NoteList::Clip(d.clone()) } else { paint::NoteList::Own(self.shown(&d).into_owned()) };
        let (step, lanes, color, scale, clip, bar) = (self.step(), self.prefs.lanes.clone(), d.color, d.scale.clone(), d.clip, d.bar);
        let mut cc = d.cc.clone();
        if let Some((l, pts)) = &self.cc_draft { cc.insert(l.clone(), pts.clone()); }
        // The bar sits on the grid's bottom: placed while the roll is laid out, from its height in this frame (the lanes
        // shrink in a short roll), so it moves with the grid as the Detail View's edge is dragged.
        let (lane_pref, row, n) = (self.prefs.lane_h, self.prefs.row, self.prefs.lanes.len());
        let lane_bar = pin::pin_at(self.lane_bar(&d, cx), LANE_BAR, move |h| bar_top(h, lane_pref, row, n));
        let corner = self.corner(&d, window, cx).map(|c| pin::pin_at(c, theme::H_CTL_SM, move |h| corner_top(h, lane_pref, row, n)));
        let menu = self.menu.map(|(at, pos)| {
            let items = self.lane_menu(at, &d, cx);
            let me = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut gpui::App| { let _ = me.update(cx, |t, cx| { t.menu = None; cx.notify(); }); };
            deferred(anchored().position(point(px(pos.0), px(pos.1))).child(div().occlude().child(Menu::new("roll-lane-menu", items).right_click().min_w(180.).on_close(close))))
        });
        let notes_menu = self.notes_menu.map(|pos| {
            let items = self.notes_menu_items(&d, cx);
            let me = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut gpui::App| { let _ = me.update(cx, |t, cx| { t.notes_menu = None; cx.notify(); }); };
            deferred(anchored().position(point(px(pos.0), px(pos.1))).child(div().occlude().child(Menu::new("roll-notes-menu", items).right_click().min_w(200.).on_close(close))))
        });
        let (sel, ghosts) = (self.sel.clone(), vec![]);
        let step_line = self.step_line(cx);
        let (lp, fold, held, pads) = (d.lp, if d.pads.is_some() { "Pads" } else { fold_word(self.prefs.fold) }, self.held_value(), d.pads.clone());
        let boxed = match &self.drag { Some(Drag::Box { x0, y0, x1, y1, .. }) => Some((*x0, *y0, *x1, *y1)), _ => None };
        let placed = self.placed.clone();
        let this = cx.entity();
        let data = d.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .bg(theme::c(theme::PAGE))
            .text_color(theme::c(theme::FG))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key(ev, window, cx)))
            .on_mouse_move(cx.listener(Self::mouse_move))
            // The keys hover and hold (states audit 8a, kit::hot): repaint when the key under the pointer changes.
            .on_mouse_move(cx.listener(|_, ev: &MouseMoveEvent, _, cx| if crate::kit::hot::moved("roll", ev.position) { cx.notify(); }))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, ev: &MouseDownEvent, _, cx| { crate::kit::hot::down(ev.position); cx.notify(); }))
            .on_mouse_up(MouseButton::Left, cx.listener(|_, _: &MouseUpEvent, _, cx| { crate::kit::hot::up(); cx.notify(); }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|_, _: &MouseUpEvent, _, cx| { crate::kit::hot::up(); cx.notify(); }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .child(top)
            .child(div().flex_1().min_h_0().flex().children(side).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .cursor(self.cursor)
                    // GPUI runs later listeners first: this one runs after the press, so a drag's cursor shows at once.
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| if let Some(c) = this.drag_cursor() { this.set_cursor(c, cx) }))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                    // Option over a note shows the copy cursor without a move.
                    .on_modifiers_changed(cx.listener(|this, ev: &gpui::ModifiersChangedEvent, _, cx| {
                        let c = match this.drag_cursor() { Some(c) => Some(c), None => this.ptr.map(|(x, y)| this.cursor_at(x, y, ev.modifiers.alt, cx)) };
                        if let Some(c) = c { this.set_cursor(c, cx); }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::right_down))
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.scroll(ev, cx)))
                    .on_pinch(cx.listener(|this, ev: &gpui::PinchEvent, _, cx| this.pinch(ev, cx)))
                    .child(
                        canvas(
                            move |b: Bounds<Pixels>, _window, cx| {
                                let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                                let g = this.read(cx).geom(&data, w, h);
                                *placed.borrow_mut() = ((f32::from(b.origin.x), f32::from(b.origin.y)), g.clone());
                                g
                            },
                            move |b, g, window, cx| {
                                // The paint runs once a frame (FnOnce): what it reads moves in, never copied again.
                                let f = Frame { geom: g, notes: shown, ghosts, sel, color, scale, lanes, cc, bar, step, clip, boxed, step_line, lp, held, fold, pads, range: shade, sounding, playhead };
                                paint::paint(&f, b, window, cx);
                            },
                        )
                        .size_full(),
                    )
                    .children(corner)
                    .child(lane_bar),
            ))
            .children(menu)
            .children(notes_menu)
            .into_any_element()
    }
}

impl RollView {
    /// What a press at (x, y) would do (PianoRoll.tsx onMove): Draw mode's crosshair over the grid, a note's ends
    /// resize, its body moves (Option copies), the keys play, the ruler zooms, the bar over the lanes sizes them.
    fn cursor_at(&self, x: f32, y: f32, alt: bool, cx: &mut Context<Self>) -> gpui::CursorStyle {
        use gpui::CursorStyle as C;
        let Some(d) = self.data(cx) else { return C::Arrow };
        let g = self.geom_now();
        match g.region_over(&self.shown(&d), x, y) {
            Region::Grid if self.draw => C::Crosshair, // Draw mode adds a note, or removes the one clicked
            Region::Grid => match g.hit_note(&self.shown(&d), x, y) {
                Some((_, Part::Len | Part::Start)) => C::ResizeLeftRight,
                Some(_) if alt => C::DragCopy,
                Some(_) => C::OpenHand,
                None => C::Arrow,
            },
            Region::Keys => C::PointingHand,
            Region::Ruler => C::ResizeUpDown,
            Region::LaneEdge => C::ResizeRow,
            _ => C::Arrow,
        }
    }
    /// The drag's own cursor while it runs.
    fn drag_cursor(&self) -> Option<gpui::CursorStyle> {
        use gpui::CursorStyle as C;
        Some(match self.drag.as_ref()? {
            Drag::Notes { part: Part::Len | Part::Start, .. } => C::ResizeLeftRight,
            Drag::Notes { copy: true, .. } => C::DragCopy,
            Drag::Notes { .. } => C::ClosedHand,
            Drag::Size { .. } => C::ResizeRow,
            Drag::Field { .. } | Drag::Stem { .. } => C::ResizeUpDown,
            Drag::Paint { .. } | Drag::CcDraw { .. } => C::Crosshair,
            Drag::CcPoint { .. } => C::ClosedHand,
            _ => return None,
        })
    }
    fn set_cursor(&mut self, c: gpui::CursorStyle, cx: &mut Context<Self>) { if c != self.cursor { self.cursor = c; cx.notify(); } }
}

impl RollView {
    /// The lane corner's field (lane corner pick 1), under the keys on the first lane's middle line: the selected
    /// notes' value there, "–" where they differ. None on a controller lane or with no note selected.
    fn corner(&mut self, d: &ClipData, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let Some(Shown::Note(lane)) = self.prefs.lanes.first().cloned() else { return None };
        // with nothing selected the field is left out and the middle label shows (Leo 2026-12-04, "what is this grey square")
        if self.sel.is_empty() && self.held_value().is_none() { return None; }
        let text = match self.held_value() { Some((_, v)) => v, None => corner_words(lane, d.notes.iter().filter(|n| self.sel.contains(&n.id))) };
        let e = self.lane_field.clone();
        if !e.read(cx).focus_handle(cx).is_focused(window) && e.read(cx).text() != text { e.update(cx, |e, cx| e.set_text(text, cx)); }
        let kw = if d.pads.is_some() { PAD_KEYS } else { KEYS };
        Some(div().w_full().h(px(theme::H_CTL_SM)).flex().pl(px(paint::CORNER_INSET))
            .child(div().id("roll-lane-value").w(px(kw - 1.0 - 2.0 * paint::CORNER_INSET)).flex_none()
                .aria_label(SharedString::from(format!("{} of the selected notes", Shown::Note(lane).name())))
                // the roll takes the focus on a press: the field keeps it
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(e)))
    }
    /// The value a lane drag holds now, as its note shows it (pick 5): the grabbed note's velocity or chance.
    fn held_value(&self) -> Option<(String, String)> {
        let Some(Drag::Stem { lane, grab, .. }) = &self.drag else { return None };
        let n = self.draft.iter().find(|n| n.id == grab.id).unwrap_or(grab);
        Some((n.id.clone(), lane_words(*lane, n)))
    }
}

/// A Velocity or Chance value as the roll shows it on a note and in the bar's readout.
pub fn lane_words(lane: Lane, n: &Note) -> String {
    match lane {
        Lane::Velocity => n.v.to_string(),
        Lane::Chance => format!("{} %", (n.c.unwrap_or(1.0) * 100.0).round() as i64),
    }
}

/// The lane bar's readout for the selected notes: their value when they share it, else "Mixed"; nothing with none
/// selected. Compares the values the words come from, so thousands of selected notes make one string, not thousands.
pub fn lane_readout<'a>(lane: Lane, mut picked: impl Iterator<Item = &'a Note>) -> Option<String> {
    let key = |n: &Note| match lane { Lane::Velocity => n.v as i64, Lane::Chance => (n.c.unwrap_or(1.0) * 100.0).round() as i64 };
    let first = picked.next()?;
    let k = key(first);
    Some(if picked.all(|n| key(n) == k) { lane_words(lane, first) } else { "Mixed".into() })
}

/// The lane corner's field top in a roll `h` px tall (roll px): centered on the first lane's middle line, the canvas's
/// own sums; NaN while the lanes are closed or too short for it.
fn corner_top(h: f32, pref: f32, row: f32, n: usize) -> f32 {
    let lanes = lanes_shown(h, n);
    if lanes == 0 { return f32::NAN; }
    let lane_h = clamp_lane(pref, h, row, lanes);
    if !paint::corner_field(lane_h) { return f32::NAN; }
    let ly = h - LANE_BAR - lanes as f32 * (lane_h + 1.0) + 1.0;
    (ly + lane_h - 4.0 - (lane_h - 10.0) * 0.5).round() - theme::H_CTL_SM / 2.0
}

/// What the lane corner's field shows for the selected notes: their value, "–" when they differ, empty with none.
pub fn corner_words<'a>(lane: Lane, picked: impl Iterator<Item = &'a Note>) -> String {
    match lane_readout(lane, picked) { None => String::new(), Some(w) if w == "Mixed" => "\u{2013}".into(), Some(w) => w }
}

/// A value typed in the lane corner (Velocity 1-127, Chance 0-100, "%" allowed) for every selected note, read and
/// clamped as the row's typed fields read it. None when it doesn't read or changes nothing.
pub fn lane_set(lane: Lane, picked: &[Note], text: &str) -> Option<Vec<Note>> {
    let f = match lane { Lane::Velocity => Field::Velocity, Lane::Chance => Field::Chance };
    inspect::typed(f, picked, text, Bars { shift: 0.0, tpb: 1.0, beat: 1.0 }).map(|(_, put)| put)
}
/// The undo step's name: the stem drag's.
fn lane_undo(lane: Lane) -> &'static str { if lane == Lane::Chance { "Set Chance" } else { "Set Velocity" } }

#[cfg(test)]
mod lane_corner_tests {
    use super::*;
    fn n(id: &str, v: i64, c: Option<f64>) -> Note { Note { id: id.into(), p: 60, t: 0.0, d: 240.0, v, lk: false, c, r: None, off: false, op: None } }

    #[test]
    fn the_corner_shows_one_value_a_dash_when_mixed_and_nothing_with_none() {
        let one = [n("a", 96, None)];
        assert_eq!(corner_words(Lane::Velocity, one.iter()), "96");
        let two = [n("a", 96, None), n("b", 40, Some(0.5))];
        assert_eq!(corner_words(Lane::Velocity, two.iter()), "\u{2013}");
        assert_eq!(corner_words(Lane::Chance, two.iter()), "\u{2013}");
        assert_eq!(corner_words(Lane::Velocity, [].iter()), "");
    }

    #[test]
    fn a_typed_value_goes_to_one_note_or_to_every_selected_note() {
        // one note
        let put = lane_set(Lane::Velocity, &[n("a", 96, None)], "110").expect("changed");
        assert_eq!(put.iter().map(|n| n.v).collect::<Vec<_>>(), vec![110]);
        // mixed: every note takes the value, clamped to 1-127
        let two = [n("a", 96, None), n("b", 40, Some(0.5))];
        assert_eq!(lane_set(Lane::Velocity, &two, "64").unwrap().iter().map(|n| n.v).collect::<Vec<_>>(), vec![64, 64]);
        assert_eq!(lane_set(Lane::Velocity, &two, "300").unwrap().iter().map(|n| n.v).collect::<Vec<_>>(), vec![127, 127]);
        // Chance in percent, 100 % stored as none
        let c = lane_set(Lane::Chance, &two, "25%").unwrap();
        assert_eq!(c.iter().map(|n| n.c).collect::<Vec<_>>(), vec![Some(0.25), Some(0.25)]);
        assert_eq!(lane_set(Lane::Chance, &two, "100").unwrap().iter().map(|n| n.c).collect::<Vec<_>>(), vec![None, None]);
        // the dash, words, nothing selected or no change: nothing written
        assert!(lane_set(Lane::Velocity, &two, "\u{2013}").is_none());
        assert!(lane_set(Lane::Velocity, &[], "64").is_none());
        assert!(lane_set(Lane::Velocity, &[n("a", 64, None)], "64").is_none());
    }

    /// Typed in the roll: every selected note takes the value in one undo step, and Undo brings back each note's own.
    #[gpui::test]
    fn the_corner_field_sets_the_selected_notes_in_one_undo_step(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Corner").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "ben").unwrap());
        let mut clip = None;
        doc.update(cx, |d, cx| d.write("Add MIDI Clip", cx, |e| {
            let track = e.add_midi_track("Keys", None, None);
            clip = e.add_midi_clip(&track, 0.0, 4.0 * PPQ * 4.0, None, &[(60, 0.0, PPQ, 90), (64, PPQ, PPQ, 50), (67, 2.0 * PPQ, PPQ, 30)], None, false);
        }));
        let (roll, cx) = cx.add_window_view(|_, cx| RollView::new(doc.clone(), cx));
        roll.update(cx, |r, cx| { r.set_clip(clip.clone(), cx); r.show_lane(Shown::Note(Lane::Velocity)); });
        cx.run_until_parked();
        let c = clip.clone().unwrap();
        let vels = |cx: &mut gpui::VisualTestContext| {
            let mut v: Vec<(i64, i64)> = doc.read_with(cx, |d, _| d.song.clips.iter().find(|x| x.id == c).unwrap().notes.clone().unwrap_or_default().iter().map(|n| (n.p, n.v)).collect());
            v.sort();
            v
        };
        let id_of = |p: i64, cx: &mut gpui::VisualTestContext| doc.read_with(cx, |d, _| d.song.clips.iter().find(|x| x.id == c).unwrap().notes.clone().unwrap().iter().find(|n| n.p == p).unwrap().id.clone());
        // one note
        let a = id_of(60, cx);
        roll.update(cx, |r, cx| { r.select([a]); r.lane_typed("100", cx); });
        assert_eq!(vels(cx), vec![(60, 100), (64, 50), (67, 30)]);
        // two notes with different values
        let (b, d2) = (id_of(64, cx), id_of(67, cx));
        roll.update(cx, |r, cx| { r.select([b, d2]); r.lane_typed("77", cx); });
        assert_eq!(vels(cx), vec![(60, 100), (64, 77), (67, 77)]);
        doc.update(cx, |d, cx| d.undo(cx));
        assert_eq!(vels(cx), vec![(60, 100), (64, 50), (67, 30)], "one undo step brings back both");
        // Esc in a field name's drag (CodeRabbit on #737): the drag ends and the pointer it hid comes back.
        roll.update(cx, |r, _| { r.drag = Some(Drag::Field { f: Field::Velocity, y0: 10.0 }); });
        crate::kit::value::scrub_pointer(true);
        let ended = cx.update(|window, cx| crate::drags::cancel(window, cx));
        assert!(ended, "Esc found the drag");
        assert!(roll.read_with(cx, |r, _| r.drag.is_none()), "the drag ended");
        assert!(!crate::kit::value::pointer_hidden(), "the pointer back");
    }

    /// With a picture the roll's Start reads timecode, and its field knows the picture's rate, so a drag moves the
    /// timecode part under the press (as Clip View's; CodeRabbit on #737).
    #[gpui::test]
    fn the_roll_start_field_takes_the_picture_rate(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Rate").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "ben").unwrap());
        let mut clip = None;
        doc.update(cx, |d, cx| d.write("Add MIDI Clip", cx, |e| {
            let track = e.add_midi_track("Keys", None, None);
            clip = e.add_midi_clip(&track, 0.0, 4.0 * PPQ * 4.0, None, &[(60, 0.0, PPQ, 90)], None, false);
        }));
        let (roll, cx) = cx.add_window_view(|_, cx| RollView::new(doc.clone(), cx));
        roll.update(cx, |r, cx| r.set_clip(clip.clone(), cx));
        cx.run_until_parked();
        let fps = |cx: &mut gpui::VisualTestContext| roll.read_with(cx, |r, cx| r.cfields[0].1.read(cx).tc_fps);
        assert_eq!(fps(cx), None, "no picture: bars and beats");
        doc.update(cx, |d, cx| d.write("Add Video", cx, |e| e.set_video(Some(&serde_json::json!({ "id": "v1", "name": "Cut.mov", "size": 1, "dur": 60.0, "w": 1920, "h": 1080, "tc": 0, "by": "ben" })), Some((25.0, false)))));
        roll.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(fps(cx), Some(25), "the picture's rate");
        // A new rate with the same text (the clip at 00:00:00:00): the field still takes it (CodeRabbit on #737).
        doc.update(cx, |d, cx| d.write("Picture Rate", cx, |e| e.set_video_rate((30.0, false))));
        roll.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(fps(cx), Some(30), "the new rate");
    }
}

/// What the corner says for a Fold.
pub fn fold_word(f: Fold) -> &'static str { match f { Fold::All => "All", Fold::Notes => "Notes", Fold::Scale => "Scale" } }
/// The corner's next Fold: All, Notes, Scale (skipped without a scale), All.
pub fn next_fold(f: Fold, has_scale: bool) -> Fold {
    match f { Fold::All => Fold::Notes, Fold::Notes if has_scale => Fold::Scale, _ => Fold::All }
}

#[cfg(test)]
mod corner_tests {
    use super::*;
    #[test]
    fn the_corner_steps_fold_and_skips_scale_without_one() {
        assert_eq!(next_fold(Fold::All, true), Fold::Notes);
        assert_eq!(next_fold(Fold::Notes, true), Fold::Scale);
        assert_eq!(next_fold(Fold::Scale, true), Fold::All);
        assert_eq!(next_fold(Fold::Notes, false), Fold::All, "no scale: Notes goes back to All");
    }
    #[test]
    fn a_held_value_reads_as_the_lane_says_it() {
        let n = Note { id: "a".into(), p: 60, t: 0.0, d: 1.0, v: 96, lk: false, c: Some(0.25), r: None, off: false, op: None };
        assert_eq!(lane_words(Lane::Velocity, &n), "96");
        assert_eq!(lane_words(Lane::Chance, &n), "25 %");
    }
    #[test]
    fn the_lane_readout_names_a_shared_value_or_says_mixed() {
        let mut b = n("b", 1.0);
        assert_eq!(lane_readout(Lane::Velocity, [n("a", 0.0), b.clone()].iter()).as_deref(), Some("96"));
        b.v = 80;
        assert_eq!(lane_readout(Lane::Velocity, [n("a", 0.0), b.clone()].iter()).as_deref(), Some("Mixed"));
        assert_eq!(lane_readout(Lane::Chance, [n("a", 0.0), b].iter()).as_deref(), Some("100 %"));
        assert_eq!(lane_readout(Lane::Velocity, std::iter::empty()), None);
    }
    fn n(id: &str, t: f64) -> Note { Note { id: id.into(), p: 60, t, d: 1.0, v: 96, lk: false, c: None, r: None, off: false, op: None } }
    #[test]
    fn a_drag_takes_the_picked_notes_in_their_order() {
        let notes = vec![n("a", 0.0), n("b", 1.0), n("c", 2.0), n("d", 3.0)];
        let ids: HashSet<String> = ["d", "b"].iter().map(|s| s.to_string()).collect();
        let got: Vec<String> = picked(&notes, &ids).into_iter().map(|n| n.id).collect();
        assert_eq!(got, ["b", "d"]);
    }
    #[test]
    fn each_move_of_a_drag_shares_its_ids_instead_of_copying_them() {
        let ids: Picked = Rc::new((0..5000).map(|i| format!("n{i}")).collect());
        let d = Drag::Notes { part: Part::Move, grab: n("n0", 0.0), ids: ids.clone(), x0: 0.0, y0: 0.0, copy: false, moved: false };
        let Drag::Notes { ids: moved, .. } = d.clone() else { unreachable!() };
        assert!(Rc::ptr_eq(&moved, &ids), "a move's copy of the drag points at the same set");
    }
}

#[cfg(test)]
mod sounding_tests {
    use super::*;
    fn n(p: i64, t: f64, d: f64) -> Note { Note { id: String::new(), p, t, d, v: 100, lk: false, c: None, r: None, off: false, op: None } }

    #[test]
    fn the_keys_of_the_notes_under_the_playhead_light() {
        let notes = [n(60, 0.0, PPQ), n(64, PPQ, PPQ), n(67, 0.0, 10.0)];
        // The clip starts at bar 2 (shift 3840), four beats long, looped over its first two beats.
        let (shift, clip, lp) = (3840.0, (3840.0, 3840.0 + 4.0 * PPQ), Some((3840.0, 3840.0 + 2.0 * PPQ)));
        assert_eq!(sounding(&notes, shift, clip, lp, 3840.0 + 100.0), BTreeSet::from([60, 67]), "a short note stays lit a moment");
        assert_eq!(sounding(&notes, shift, clip, lp, 3840.0 + PPQ + 1.0), BTreeSet::from([64]));
        assert_eq!(sounding(&notes, shift, clip, lp, 3840.0 + 2.0 * PPQ + 1.0), BTreeSet::from([60, 67]), "the loop comes round");
        assert!(sounding(&notes, shift, clip, lp, 100.0).is_empty(), "nothing before the clip");
    }

    #[test]
    fn the_playhead_wraps_inside_a_looping_clip() {
        // Four beats on the timeline from bar 2, looped over its first two beats: the second pass plays them again.
        let (clip, lp) = ((3840.0, 3840.0 + 4.0 * PPQ), Some((3840.0, 3840.0 + 2.0 * PPQ)));
        assert_eq!(in_clip(clip, lp, 3840.0 + PPQ), Some(3840.0 + PPQ));
        assert_eq!(in_clip(clip, lp, 3840.0 + 2.5 * PPQ), Some(3840.0 + 0.5 * PPQ), "past the loop's end, back in it");
        assert_eq!(in_clip(clip, None, 3840.0 + 2.5 * PPQ), Some(3840.0 + 2.5 * PPQ), "no loop: straight on");
        assert_eq!(in_clip(clip, lp, 3839.0), None, "not before the clip");
        assert_eq!(in_clip(clip, lp, 3840.0 + 4.0 * PPQ), None, "nor after it");
    }
}
