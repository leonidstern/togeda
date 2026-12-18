//! Session View in GPUI (web/src/arrange/ui/Session.tsx (deleted with the web editor); design https://claude.ai/artifact/XGbvbL9JeMq6gDUoKy3YJA,
//! Leo 2026-10-27): tracks are columns, scenes rows, a Live-style mixer under each column that folds into compact boxes
//! when the mixer is short, scene names and Main's strip in the Main column at the right edge. Session View is the
//! mixer (Leo 2026-10-27: no separate Mixer panel).
//!
//! The shared edits go to the `Doc` (one named undo step each): moving and copying clips between slots, scenes,
//! volume, pan, mute, sends, Solo Safe. Launches and solo are this person's and live in the `Mix` entity; the root
//! view feeds them to playback on `MixEvent`s. Mount: `SessionView::new(doc, mix, cx)` from the view switch.
pub use editor_core::session_view::launcher;
pub use editor_core::session_view::layout;
pub mod access;
pub use editor_core::session_view::words;
pub mod paint;
#[cfg(test)]
mod rows_tests;
#[cfg(test)]
mod drag_tests;

use crate::kit::menu::{Menu, MenuItem};
use crate::kit::{field, knob, theme, FieldEvent, TextField};
use crate::mixer::{self, Mix, values::*};
use crate::panels::state::{Doc, DocEvent};
use gpui::{
    Bounds, Context, Entity, FocusHandle, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    DragMoveEvent, EventEmitter, ExternalPaths, Pixels, ScrollDelta, ScrollEvent, Window, anchored, canvas, deferred, div, point,
    prelude::*, px,
};
use layout::*;
use paint::{ClipView, ColView, Frame};
use project::Song;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

/// What a held mouse button is doing.
#[derive(Clone, Debug)]
enum Drag {
    /// A clip picked up from a slot: moves (Option: copies) to the slot it's let go on.
    Clip { id: String, x0: f32, y0: f32, moved: bool },
    /// A fader, knob or send: `key` as in `Mix::live`, value at the press, the press's y.
    Value { key: String, kind: Kind, v0: f64, y0: f32, travel: f32, with: Vec<(String, f64)> },
    /// The mixer's top edge.
    Grip { y0: f32, h0: f32 },
    /// A column's edge (`key`: its track id, or "main"): its width at the press and the press's x; `left`: the edge is the
    /// column's left one (a return's or Main's: they keep to the right and grow to the left).
    Width { key: String, x0: f32, w0: f32, left: bool },
    /// Main's Cue volume knob: dB at the press and the press's y (heard as it moves, kept on release).
    Cue { db0: f64, y0: f32 },
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind { Volume, Pan, Send }

/// What a rename (double-click, Cmd+R) is changing, or a strip's value being typed (a double-click on it).
#[derive(Clone, Debug)]
enum Naming { Scene(String), Clip(String), Track(String), Value(String, Typed) }

/// A strip value typed in its box: a track's volume or pan, a send (its return, pre-fader or not), the Cue volume.
#[derive(Clone, Debug, PartialEq)]
enum Typed { Volume, Pan, Send(String, bool), Cue }

/// An open menu: what it's for, where it hangs (window px) and how wide.
#[derive(Clone, Debug)]
struct IoMenu { what: Pop, at: (f32, f32), w: f32 }
#[derive(Clone, Debug, PartialEq)]
enum Pop {
    /// A track's Input or Output box.
    Input(String), Output(String),
    /// Right-click on a scene (or on the grid with no scene: None).
    Scene(Option<String>),
    /// Right-click on a Session clip.
    Clip(String),
    /// Right-click on an empty slot: track, scene.
    Slot(String, String),
    /// Right-click on a column head: the track's menu (groups, mix groups, VCAs, returns).
    Track(String),
}

/// What the window does for the Session View: files dropped on a slot are imported there (the app reads them).
pub enum SessionEvent {
    /// Audio files dropped from the Finder on `track`'s slot in `scene` (None: below the last scene).
    Files { paths: Vec<std::path::PathBuf>, track: String, scene: Option<String> },
    /// What the view says about the last thing done ("Scene 2 launched.", "Bass is armed …"), for the status line.
    Said(String),
    /// A new MIDI clip was made in a slot: show it in the Detail View (Live opens its Clip View).
    ShowClip,
}

pub struct SessionView {
    doc: Entity<Doc>,
    mix: Entity<Mix>,
    focus: FocusHandle,
    scroll: (f32, f32),
    mixer_h: f32,
    /// Columns this person sized (track id, or "main" for the Main column): prefs `sessionWidths`; the rest are `COL`.
    widths: HashMap<String, f32>,
    /// The sends box's first row on every strip, and the wheel's travel toward the next row.
    sends_scroll: usize, sends_acc: f32,
    /// The running plug-ins, to open an instrument's window from its strip (the app hands it over; None in tests).
    live: Option<crate::panels::audio::LiveOf>,
    /// Selected Session clips, and the focused slot (column id or "main", scene id).
    sel: Vec<String>,
    slot: Option<(String, String)>,
    drag: Option<Drag>,
    drop: Option<(usize, Option<usize>)>,
    /// The last layout and where the canvas sat, for clicks.
    placed: Rc<RefCell<(Layout, (f32, f32))>>,
    /// What the info line says about the last thing touched (no hover-only information: Leo); shown in the window's
    /// status line (`SessionEvent::Said`) when it changes.
    pub info: String,
    said: String,
    /// The info bar's words this view last put there for what the pointer is over.
    hover: String,
    /// The pointer's look: what a press there would do, or what the drag does.
    cursor: gpui::CursorStyle,
    /// Where the pointer last was, so Option pressed or let go during a drag changes the cursor without a move.
    ptr: Option<(f32, f32)>,
    opened: Instant,
    menu: Option<IoMenu>,
    /// A rename in progress: what, where (view px) and its text field.
    naming: Option<(Naming, R, Entity<TextField>)>,
    /// Take the keyboard back at the next frame (after a rename ends).
    refocus: bool,
    /// The name field got the keyboard once (a click elsewhere in it must not take it back).
    typed: bool,
    /// Waveform summaries by sound hash, shared with the timeline (filled once the app hands the sounds over).
    peaks: crate::PeakStore,
    /// The clips drawn in the slots, kept while the song, the columns and the peaks stay the same (a still frame
    /// built them again: 2,600 allocations of a 14,600 a frame with 512 slots; waste benches, Leo 2026-12-07).
    clips_kept: RefCell<Option<ClipsKept>>,
}

/// What `clips_kept` was built from: the song (the same Rc), the columns' ids in order and how many peaks there were.
struct ClipsKept { song: Rc<Song>, cols: Vec<String>, peaks: usize, clips: Rc<HashMap<(usize, usize), ClipView>> }

/// Columns a Session clip's waveform is drawn from (stretched to the slot's width).
pub const WAVE_COLS: usize = 96;
/// Minimum scene rows shown in Session View (as Live): rows past the stored scenes are empty placeholders.
pub const MIN_ROWS: usize = 8;
/// Every shown scene row's id: stored scenes first, then placeholder ids `"+row{i}"` up to `MIN_ROWS`.
pub fn row_ids(song: &Song) -> Vec<String> {
    let n = song.session.scenes.len();
    song.session.scenes.iter().map(|s| s.id.clone()).chain((n..n.max(MIN_ROWS)).map(|i| format!("+row{i}"))).collect()
}
/// The row index of a placeholder scene id (`"+row{i}"`), or None for a stored scene id.
pub fn placeholder_row(id: &str) -> Option<usize> { id.strip_prefix("+row")?.parse().ok() }
/// A row id MIDI Map may store: a stored scene only (a placeholder row has no lasting id).
pub fn mappable_row(id: &str) -> Option<&str> { placeholder_row(id).is_none().then_some(id) }
/// Materializes a placeholder scene id into a stored scene (filling and committing empty scenes up to it inside the open write); stored ids stay unchanged.
pub fn real_scene(e: &mut project::edit::Editor, id: &str) -> String {
    let Some(i) = placeholder_row(id) else { return id.to_string() };
    let have = e.song().session.scenes.len();
    if i < have { return e.song().session.scenes[i].id.clone(); }
    let mut last = String::new();
    for _ in have..=i { last = e.add_scene("", None, false); }
    e.commit();
    last
}

/// What the view reads from a song, in column order: tracks (a group's members hidden while it's closed for me),
/// then returns. `selected`: every selected track.
pub fn columns(song: &Song, selected: &[String], mix: &Mix) -> Vec<ColView> {
    let name_of = |id: &str| song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id).map(|t| t.name.clone());
    let mut out = vec![];
    for (i, t) in song.tracks.iter().enumerate() {
        if mix.hidden_in_group(song, t) { continue; }
        let mut c = col_of(song, t, (i + 1).to_string(), t.name.clone(), false, selected, mix, &name_of);
        if t.group { c.fold = Some(mix.closed(song, &t.id)); }
        out.push(c);
    }
    for (i, r) in song.returns.iter().enumerate() {
        let letter = return_letter(i);
        out.push(col_of(song, r, letter.clone(), format!("{letter} {}", r.name), true, selected, mix, &name_of));
    }
    out
}
/// The last note each MIDI track with no instrument played (track id: pitch, velocity), for its strip; kept while the
/// app runs, not in the project.
static LAST_NOTES: std::sync::Mutex<std::collections::BTreeMap<String, (i64, i64)>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
/// Marks `track`'s last note played (the strip shows it until the next).
pub fn heard_note(track: &str, pitch: i64, velocity: i64) { LAST_NOTES.lock().unwrap().insert(track.to_string(), (pitch, velocity)); }

#[allow(clippy::too_many_arguments)]
fn col_of(song: &Song, t: &project::types::Track, label: String, name: String, ret: bool, selected: &[String], mix: &Mix, name_of: &dyn Fn(&str) -> Option<String>) -> ColView {
    // A MIDI track with no instrument plays to a MIDI port, not an audio bus (Live): none until one is picked.
    let bare_midi = t.midi && !ret && t.fx.is_empty();
    let output = if bare_midi { "None".to_string() } else { match mixer::route_to(song, &t.id) { None => "Main".to_string(), Some(o) => name_of(&o).unwrap_or_else(|| "Main".into()) } };
    let input = match t.input.as_deref() { None => "None".to_string(), Some("mic") => "Microphone".into(), Some(i) if i.starts_with("hw:") => format!("In {}", i[3..].parse::<usize>().map_or("1-2".into(), |n| format!("{}-{}", n * 2 + 1, n * 2 + 2))), Some(i) => name_of(i).unwrap_or_else(|| "None".into()) };
    ColView {
        id: t.id.clone(), name, label, color: project::PALETTE[t.color.rem_euclid(12) as usize], ret,
        holds_clips: !ret && !t.group && !t.vca, can_arm: !ret && editor_core::header::can_arm(t), mute: t.mute, safe: t.safe, off: t.off, vca: t.vca, midi: t.midi,
        volume: mix.volume(song, &t.id), pan: mix.pan(song, &t.id),
        sends: song.returns.iter().map(|r| mix.send(song, &t.id, &r.id)).collect(),
        input, output,
        // The instrument: the first plug-in that is one, else the first plug-in (a MIDI track's chain starts with it).
        instrument: t.midi.then(|| t.fx.iter().find(|f| f.inst).or(t.fx.first()).map(|f| (f.key.clone(), f.name.clone()))).flatten(),
        selected: selected.iter().any(|x| x == &t.id),
        off_arr: mix.launcher.overridden(&t.id),
        fold: None,
    }
}

impl SessionView {
    pub fn new(doc: Entity<Doc>, mix: Entity<Mix>, cx: &mut Context<Self>) -> SessionView {
        cx.subscribe(&doc, |_, _, _: &DocEvent, cx| cx.notify()).detach();
        cx.observe(&mix, |_, _, cx| cx.notify()).detach();
        crate::drags::watch_end(cx, |s: &SessionView, _| s.drag.is_some(), SessionView::cancel_drag, SessionView::end_drag);
        SessionView {
            doc, mix, focus: cx.focus_handle(), scroll: (0.0, 0.0), mixer_h: crate::prefs::get_f64("sessionMixer").map_or(MIXER_DEFAULT, |h| (h as f32).max(MIXER_DEFAULT)), sel: vec![], slot: None,
            widths: crate::prefs::get("sessionWidths").and_then(|v| serde_json::from_value::<HashMap<String, f32>>(v).ok()).unwrap_or_default(), live: None, sends_scroll: 0, sends_acc: 0.0,
            drag: None, drop: None, placed: Rc::new(RefCell::new((Layout::default(), (0.0, 0.0)))), info: String::new(), said: String::new(), hover: String::new(), cursor: gpui::CursorStyle::Arrow, ptr: None,
            opened: Instant::now(),
            menu: None,
            naming: None,
            refocus: false,
            typed: false,
            peaks: Arc::default(),
            clips_kept: RefCell::new(None),
        }
    }
    /// The focused slot and the selected Session clips (the glance's words).
    pub fn here(&self) -> (Option<(String, String)>, Vec<String>) { (self.slot.clone(), self.sel.clone()) }
    /// The timeline's peaks, so audio clips show their waveforms.
    pub fn set_peaks(&mut self, peaks: crate::PeakStore) { self.peaks = peaks; }
    /// The running plug-ins (the app's `Timeline::live`), so a MIDI strip's instrument opens its window.
    pub fn set_live(&mut self, live: crate::panels::audio::LiveOf) { self.live = Some(live); }
    /// A column's width (`key`: track id, or "main").
    fn width_of(&self, key: &str) -> f32 { self.widths.get(key).copied().map_or(if key == "main" { MAIN } else { COL }, clamp_w) }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    /// A name is being typed: the window's own keys (Space, Tab) leave the keyboard to it.
    pub fn typing(&self) -> bool { self.naming.is_some() }

    // ---------- renaming (Live: double-click or Cmd+R) ----------

    fn start_naming(&mut self, what: Naming, r: R, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        self.open_field(what, r, text, cx)
    }
    /// The field over `r`; it takes the keyboard (its text selected) once it is in the tree (render).
    fn open_field(&mut self, what: Naming, r: R, text: &str, cx: &mut Context<Self>) {
        use crate::kit::theme::{T_BASE, T_XS};
        // The field sits on the name's own words (paint.rs `label` and `paint_slot`): same place, size and weight.
        let (lead, size, h) = match &what {
            Naming::Track(id) => {
                let fold = self.cols(cx).iter().find(|c| &c.id == id).is_some_and(|c| c.fold.is_some());
                (if fold { 3.0 + paint::FOLD_W } else { 4.0 } + 6.0, T_BASE, r.h)
            }
            Naming::Scene(_) => (24.0, T_XS, r.h),
            Naming::Clip(_) => (18.0, T_XS, 16.0_f32.min(r.h)),
            // A value is typed over its own box, which it fills.
            Naming::Value(..) => (3.0, T_XS, r.h),
        };
        // Words at r.x + lead; the field's edge and padding are 3 px.
        let r = R::new(r.x + lead - 3.0, r.y, (r.w - lead + 1.0).max(24.0), h);
        let label = match &what { Naming::Value(_, Typed::Pan) => "Pan", Naming::Value(_, Typed::Volume) => "Volume", Naming::Value(_, Typed::Send(..)) => "Send", Naming::Value(_, Typed::Cue) => "Cue volume", _ => "Name" };
        let digits = matches!(what, Naming::Value(..));
        let f = cx.new(|cx| { let mut f = TextField::new(label, cx); f.inline(size, h); f.digits = digits; f.set_text(text.to_string(), cx); f });
        cx.subscribe(&f, |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
            FieldEvent::Submit(t) => { let t = t.clone(); this.finish_naming(Some(t), cx) }
            FieldEvent::Cancel => this.finish_naming(None, cx),
            FieldEvent::Changed(_) => {}
        }).detach();
        self.typed = false;
        self.naming = Some((what, r, f));
        cx.notify();
    }
    /// Writes the typed name (None: Esc, nothing changes) and gives the keyboard back to the view.
    fn finish_naming(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        let Some((what, _, _)) = self.naming.take() else { return };
        if let Some(t) = text.map(|t| t.trim().to_string()) {
            match what {
                Naming::Scene(id) if !t.is_empty() || placeholder_row(&id).is_none() => {
                    let sc = self.doc.update(cx, |d, cx| d.write("Rename Scene", cx, |e| { let sc = real_scene(e, &id); e.rename_scene(&sc, &t); sc }));
                    if self.song(cx).session.scenes.iter().any(|x| x.id == sc) {
                        if let Some((_, s)) = &mut self.slot { if *s == id { *s = sc; } }
                    }
                }
                Naming::Clip(id) if !t.is_empty() => self.doc.update(cx, |d, cx| d.write("Rename Clip", cx, |e| e.set_slot_clip(&id, project::edit::SlotFields { name: Some(t), ..Default::default() }))),
                Naming::Track(id) if !t.is_empty() => self.doc.update(cx, |d, cx| d.write("Rename Track", cx, |e| e.set_track(&id, project::edit::TrackFields { name: Some(t), ..Default::default() }))),
                Naming::Value(id, typed) => self.typed_value(&id, &typed, &t, cx),
                _ => {}
            }
        }
        self.refocus = true;
        cx.notify();
    }
    /// A strip value typed in its box: "-6", "-inf", "L20", "C". Words that aren't a value change nothing and say so.
    fn typed_value(&mut self, id: &str, typed: &Typed, t: &str, cx: &mut Context<Self>) {
        use mixer::values::{parse_pan, parse_vol};
        let read = match typed { Typed::Pan => parse_pan(t), _ => parse_vol(t) };
        let Some(v) = read else {
            if !t.is_empty() { self.info = format!("“{t}” isn't a value: type dB as -6 or -inf, a pan as L20, C or R20."); }
            return;
        };
        match typed {
            Typed::Volume => mixer::write_volumes(&self.doc, &[(id.to_string(), v)], cx),
            Typed::Pan => mixer::write_pan(&self.doc, id, v, cx),
            Typed::Send(ret, pre) => mixer::write_send(&self.doc, id, ret, if v <= mixer::values::VOL_MIN { SEND_OFF_DB } else { v }, *pre, cx),
            Typed::Cue => self.mix.update(cx, |mx, cx| mx.set_cue_db(v, true, cx)),
        }
    }
    /// Starts renaming what the keyboard points at (Cmd+R): the selected clip, else the focused scene.
    fn rename_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let song = self.song(cx);
        let rows = row_ids(&song);
        let l = self.placed.borrow().0.clone();
        if let Some(id) = self.sel.first().cloned() {
            let Some(k) = song.session.clips.iter().find(|k| k.id == id) else { return };
            let at = song.session.slots.iter().find(|(_, v)| **v == id).map(|(k, _)| k.clone()).unwrap_or_default();
            let (t, sc) = at.split_once('/').unwrap_or(("", ""));
            let si = rows.iter().position(|s| s.as_str() == sc);
            let r = l.items.iter().find(|it| matches!(it.hit, Hit::Slot(c, s) if s == si && self.cols(cx).get(c).is_some_and(|x| x.id == t))).map(|it| it.r);
            if let Some(r) = r { self.start_naming(Naming::Clip(id), r, &k.name, window, cx); }
        } else if let Some((t, sc)) = self.slot.clone().filter(|(t, _)| t == "main") {
            let _ = t;
            let Some(i) = rows.iter().position(|s| s == &sc) else { return };
            let r = l.items.iter().find(|it| it.hit == Hit::Scene(i)).map(|it| it.r);
            let name = song.session.scenes.get(i).map_or("", |s| s.name.as_str());
            if let Some(r) = r { self.start_naming(Naming::Scene(sc), r, name, window, cx); }
        }
    }

    fn song(&self, cx: &gpui::App) -> Rc<Song> { self.doc.read(cx).song.clone() }
    fn cols(&self, cx: &gpui::App) -> Vec<ColView> {
        let d = self.doc.read(cx);
        columns(&d.song, &d.selected_tracks(), self.mix.read(cx))
    }
    fn editable(&self, _cx: &gpui::App) -> bool { true }

    /// The clips in the slots by (column, scene): kept while nothing they're made of changed.
    fn clips(&self, song: &Rc<Song>, cols: &[ColView], col_ix: &HashMap<&str, usize>, scene_ix: &HashMap<&str, usize>) -> Rc<HashMap<(usize, usize), ClipView>> {
        let peaks = self.peaks.lock().unwrap();
        if let Some(k) = self.clips_kept.borrow().as_ref() {
            if Rc::ptr_eq(&k.song, song) && k.peaks == peaks.len() && k.cols.len() == cols.len() && k.cols.iter().zip(cols).all(|(a, c)| *a == c.id) {
                return k.clips.clone();
            }
        }
        let mut clips = HashMap::new();
        for (k, id) in &song.session.slots {
            let Some((t, s)) = k.split_once('/') else { continue };
            let (Some(&ci), Some(&si)) = (col_ix.get(t), scene_ix.get(s)) else { continue };
            let Some(c) = song.session.clips.iter().find(|c| &c.id == id) else { continue };
            let notes = c.notes.as_ref().map(|ns| {
                let fpt = 60.0 / 120.0 / 960.0 * song.rate.max(1.0);
                let (a, len) = (c.o / fpt, c.len.max(1.0));
                ns.iter().filter(|n| n.t >= a && n.t < a + len).map(|n| (n.p, ((n.t - a) / len) as f32, (n.d / len) as f32)).collect()
            });
            // Audio: the part of the sound the clip plays (o, n in the project's frames), in the peaks' own rate.
            let wave = if c.midi { None } else {
                c.blob.as_ref().and_then(|h| peaks.get(h)).map(|pk| {
                    let k = pk.rate as f64 / song.rate.max(1.0);
                    let n = if c.n > 0.0 { c.n } else { pk.frames as f64 / k };
                    pk.columns((c.o.max(0.0) * k) as u64, n * k / WAVE_COLS as f64, WAVE_COLS)
                })
            };
            clips.insert((ci, si), ClipView { id: c.id.clone(), name: c.name.clone(), notes, wave });
        }
        let clips = Rc::new(clips);
        *self.clips_kept.borrow_mut() = Some(ClipsKept { song: song.clone(), cols: cols.iter().map(|c| c.id.clone()).collect(), peaks: peaks.len(), clips: clips.clone() });
        clips
    }

    fn frame(&self, cx: &gpui::App) -> Frame {
        let song = self.song(cx);
        let mix = self.mix.read(cx);
        let cols = self.cols(cx);
        let rows = row_ids(&song);
        let scenes: Vec<String> = (0..rows.len()).map(|i| song.session.scenes.get(i).map_or(String::new(), |s| s.name.clone())).collect();
        let col_ix: HashMap<&str, usize> = cols.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
        let scene_ix: HashMap<&str, usize> = rows.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
        let clips = self.clips(&song, &cols, &col_ix, &scene_ix);
        let pos = mix.transport.pos;
        let play: HashMap<usize, editor_core::session_view::launcher::TrackState> = cols.iter().enumerate().map(|(i, c)| (i, mix.launcher.state(&c.id, pos))).collect();
        // Track Status (motion rec 17): whole bars left on a clip that ends, counted at the tempo where it plays.
        let tpb = project::tempo::ticks_per_bar(song.sig.0, song.sig.1);
        let bars_left: HashMap<usize, i64> = play.iter().filter_map(|(&i, p)| {
            let until = p.until.filter(|_| !p.looping)?;
            let m = song.tempo.as_ref()?;
            Some((i, ((m.tick_at(pos + until) - m.tick_at(pos)) / tpb).ceil().max(1.0) as i64))
        }).collect();
        // The note meter's notes: what the playing clip sounds at its loop position (a MIDI track with no instrument).
        let bare: Vec<usize> = cols.iter().enumerate().filter(|(_, c)| c.midi && c.instrument.is_none() && !c.ret).map(|(i, _)| i).collect();
        let notes_on: HashMap<usize, Vec<f32>> = bare.iter().filter_map(|&i| {
            let id = play.get(&i)?.playing.as_ref()?;
            let c = song.session.clips.iter().find(|c| &c.id == id)?;
            let fpt = 60.0 / 120.0 / 960.0 * song.rate.max(1.0);
            let (a, len) = (c.o / fpt, c.len.max(1.0));
            let at = a + play[&i].phase * len;
            let on: Vec<&project::types::Note> = c.notes.as_ref()?.iter().filter(|n| !n.off && n.t <= at && at < n.t + n.d).collect();
            // The newest of them is the strip's last note played.
            if let Some(n) = on.iter().max_by(|x, y| x.t.total_cmp(&y.t)) { heard_note(&cols[i].id, n.p, n.v); }
            Some((i, on.iter().map(|n| n.v as f32 / 127.0).collect()))
        }).collect();
        let last_note = { let kept = LAST_NOTES.lock().unwrap(); bare.iter().filter_map(|&i| kept.get(&cols[i].id).map(|n| (i, *n))).collect() };
        let mut ids: Vec<String> = cols.iter().map(|c| c.id.clone()).collect();
        ids.push(mixer::MAIN_ID.into());
        let focus = self.slot.as_ref().and_then(|(t, s)| {
            let si = *scene_ix.get(s.as_str())?;
            Some((if t == "main" { None } else { Some(*col_ix.get(t.as_str())?) }, si))
        });
        Frame {
            returns: song.returns.iter().map(|r| r.id.clone()).collect(),
            main_volume: mix.volume(&song, mixer::MAIN_ID),
            peaks: ids.iter().map(|i| (i.clone(), mix.peak_text(i))).collect(),
            meters: mix.meters.keys().map(|k| (k.clone(), mix.levels(k))).collect(),
            solo: mix.solo.clone(),
            cue_mode: mix.cue_mode, cue: mix.cue.clone(), cue_db: mix.cue_db, cue_meter: crate::kit::meter::level(mix.cue_meter),
            selected: self.sel.iter().cloned().collect(),
            focus, drop: self.drop, overriding: mix.launcher.overriding(),
            editable: self.editable(cx),
            armed: mix.armed.clone(), mono: mix.mono, bypass: mix.bypass, sends_scroll: self.sends_scroll, notes_on, last_note, bars_left,
            automated: crate::lanes::ops::automated_keys(&song, cols.iter().map(|c| c.id.clone())),
            washes: self.doc.read(cx).agent_box_washes(cx.reduce_motion()),
            t: self.opened.elapsed().as_secs_f32(),
            cols, scenes, clips, play,
        }
    }

    // ---------- the info bar's words ----------

    /// A strip's words as `words::strip` needs them (None: Main).
    fn strip_info(&self, song: &Song, col: Option<&ColView>, cx: &gpui::App) -> words::Strip {
        let mix = self.mix.read(cx);
        let id = col.map_or(mixer::MAIN_ID.to_string(), |c| c.id.clone());
        match col {
            None => words::Strip { name: "Main".into(), main: true, volume: mix.volume(song, mixer::MAIN_ID), pan: mix.pan(song, mixer::MAIN_ID), mono: mix.mono, bypass: mix.bypass,
                cue_mode: mix.cue_mode, cue_db: mix.cue_db, ..Default::default() },
            Some(c) => words::Strip {
                name: c.name.clone(), label: c.label.clone(), main: false, mute: c.mute, soloed: mix.solo.contains(&id), safe: c.safe,
                armed: mix.armed.as_deref() == Some(id.as_str()), volume: c.volume, pan: c.pan,
                sends: song.returns.iter().enumerate().zip(&c.sends).map(|((i, r), (db, pre))| (return_letter(i), r.name.clone(), *db, *pre)).collect(),
                input: c.input.clone(), output: c.output.clone(), mono: false, bypass: false,
                midi: c.midi, instrument: c.instrument.as_ref().map(|(_, n)| n.clone()),
                cue_mode: mix.cue_mode, cued: mix.cue.contains(&id), cue_db: mix.cue_db,
                safe_how: crate::commands::KeySet::saved().solo_safe_gesture().unwrap_or(""),
            },
        }
    }
    /// The words for what is under (x, y) in the view (web Session.tsx `data-info` and its controls' labels).
    fn hover_words(&self, x: f32, y: f32, cx: &gpui::App) -> String {
        let Some(it) = self.hit_at(x, y) else { return String::new() };
        let song = self.song(cx);
        let cols = self.cols(cx);
        let name = |c: usize| cols.get(c).map_or("", |c| c.name.as_str());
        match it.hit {
            Hit::Strip(c, compact) => {
                let col = c.and_then(|c| cols.get(c));
                let parts = strip_parts(it.r, &paint::spec(col, song.returns.len(), compact, self.sends_scroll));
                let Some((_, part)) = parts.into_iter().find(|(b, _)| b.contains(x, y)) else {
                    return col.map_or("Main's strip".into(), |c| format!("{}'s strip", c.name));
                };
                words::strip(part, &self.strip_info(&song, col, cx))
            }
            Hit::Head(c) => words::grid(&words::Spot::Head { name: name(c), group: cols.get(c).is_some_and(|c| c.fold.is_some()) }),
            Hit::AddReturn => words::grid(&words::Spot::AddReturn),
            Hit::AddTrack => words::grid(&words::Spot::AddTrack),
            Hit::MainHead => words::grid(&words::Spot::MainHead { overriding: self.mix.read(cx).launcher.overriding() }),
            Hit::Slot(c, Some(si)) => {
                let rows = row_ids(&song);
                let key = format!("{}/{}", cols.get(c).map_or("", |c| c.id.as_str()), rows.get(si).map_or("", |s| s.as_str()));
                let clip = song.session.slots.get(&key).and_then(|id| song.session.clips.iter().find(|k| &k.id == id)).map(|k| k.name.as_str());
                words::grid(&words::Spot::Slot { track: name(c), clip, midi: cols.get(c).is_some_and(|c| c.midi) })
            }
            Hit::Slot(c, None) => words::grid(&words::Spot::NewSceneSlot { track: name(c) }),
            Hit::Fill(c) => words::grid(&words::Spot::Slot { track: name(c), clip: None, midi: cols.get(c).is_some_and(|c| c.midi) }),
            Hit::Blank(c) => words::grid(&words::Spot::Blank { track: name(c) }),
            Hit::Rest | Hit::Panel | Hit::Spare | Hit::SpareStop | Hit::Stack(_) | Hit::StopRow(_) => String::new(),
            Hit::Scene(i) => words::grid(&words::Spot::Scene { name: song.session.scenes.get(i).map_or("", |s| s.name.as_str()) }),
            Hit::AddScene => words::grid(&words::Spot::AddScene),
            Hit::Stop(c) if x >= it.r.x + it.r.w - ARR_W => words::grid(&words::Spot::Arrangement { track: Some(name(c)), off: cols.get(c).is_some_and(|c| c.off_arr) }),
            Hit::Stop(c) => words::grid(&words::Spot::Stop { track: name(c) }),
            Hit::StopAll if x >= it.r.x + it.r.w - ARR_W => words::grid(&words::Spot::Arrangement { track: None, off: self.mix.read(cx).launcher.overriding() }),
            Hit::StopAll => words::grid(&words::Spot::StopAll),
            Hit::Grip => words::grid(&words::Spot::Grip),
            Hit::Width(c) => words::grid(&words::Spot::Width { name: c.and_then(|c| cols.get(c)).map_or("Main", |c| c.name.as_str()) }),
        }
    }
    /// The name a value drag reads out: the track's, or Main's (`key` as in `Mix::live`).
    fn drag_name(&self, key: &str, cx: &gpui::App) -> String {
        let id = key.strip_prefix("pan:").or_else(|| key.strip_prefix("send:").and_then(|k| k.split(':').next())).unwrap_or(key);
        if id == mixer::MAIN_ID { return "Main".into(); }
        self.cols(cx).into_iter().find(|c| c.id == id).map_or_else(String::new, |c| c.name)
    }

    // ---------- pointer ----------

    fn local(&self, p: gpui::Point<Pixels>) -> (f32, f32) {
        let o = self.placed.borrow().1;
        (f32::from(p.x) - o.0, f32::from(p.y) - o.1)
    }
    fn hit_at(&self, x: f32, y: f32) -> Option<Item> { self.placed.borrow().0.hit(x, y).cloned() }
    /// The slot under a point a file can go in: (column, scene) of an audio track's slot, or its fill below.
    fn file_slot(&self, x: f32, y: f32, cx: &gpui::App) -> Option<(usize, Option<usize>)> {
        let cols = self.cols(cx);
        let s = match self.hit_at(x, y).map(|i| i.hit) { Some(Hit::Slot(c, s)) => (c, s), Some(Hit::Fill(c)) => (c, None), _ => return None };
        cols.get(s.0).filter(|c| c.holds_clips && !c.midi).map(|_| s)
    }
    /// Files from the Finder over the grid: the slot they'd land in lights up as a clip drag's does.
    fn files_over(&mut self, ev: &DragMoveEvent<ExternalPaths>, _: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.local(ev.event.position);
        let at = if ev.bounds.contains(&ev.event.position) { self.file_slot(x, y, cx) } else { None };
        if at != self.drop { self.drop = at; cx.notify(); }
    }
    fn files_dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.local(window.mouse_position());
        self.drop = None;
        let song = self.song(cx);
        let cols = self.cols(cx);
        let files: Vec<std::path::PathBuf> = paths.paths().iter().filter(|p| crate::import::is_sound(p)).cloned().collect();
        let col = match self.hit_at(x, y).map(|i| i.hit) { Some(Hit::Slot(c, _)) | Some(Hit::Fill(c)) => cols.get(c).cloned(), _ => None };
        match (col, self.file_slot(x, y, cx)) {
            (Some(c), _) if c.midi => self.info = "A MIDI track's slots hold MIDI clips: drop audio on an audio track.".into(),
            (_, Some((c, s))) if !files.is_empty() => {
                let rows = row_ids(&song);
                let scene = s.and_then(|s| rows.get(s).cloned());
                cx.emit(SessionEvent::Files { paths: files, track: cols[c].id.clone(), scene });
            }
            (_, Some(_)) => self.info = "Only audio files go in a slot.".into(),
            _ => {}
        }
        cx.notify();
    }

    /// The track (or Main) whose column is under (x, y): its head, slots, stop button or strip (Live: a device dropped
    /// on a Session track goes on that track).
    fn column_track(&self, x: f32, y: f32, cx: &gpui::App) -> Option<project::types::Track> {
        let song = self.song(cx);
        let cols = self.cols(cx);
        let id = match self.hit_at(x, y)?.hit {
            Hit::Head(c) | Hit::Slot(c, _) | Hit::Blank(c) | Hit::Fill(c) | Hit::Stop(c) | Hit::Strip(Some(c), _) => cols.get(c)?.id.clone(),
            Hit::MainHead | Hit::Strip(None, _) => song.main.as_ref()?.id.clone(),
            _ => return None,
        };
        song.tracks.iter().chain(&song.returns).chain(&song.main).find(|t| t.id == id).filter(|t| !t.vca).cloned()
    }
    /// A plug-in from the browser dropped on a column: that track gets it at the end of its chain.
    fn plugin_dropped(&mut self, d: &crate::panels::devices::PluginDrag, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.local(window.mouse_position());
        let Some(t) = self.column_track(x, y, cx) else { return };
        let (id, index, sound) = (d.id.clone(), t.fx.len(), d.sound.clone());
        self.doc.update(cx, |doc, cx| { doc.select_track(Some(t.id.clone()), cx); cx.emit(crate::panels::DocEvent::AddPlugin { id, index, sound }); });
        cx.notify();
    }
    /// A card from the device chain dropped on another column: it moves there (Option copies), at the end of the chain.
    fn card_dropped(&mut self, d: &crate::panels::devices::FxDrag, alt: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.local(window.mouse_position());
        let Some(t) = self.column_track(x, y, cx) else { return };
        if t.id == d.track && !alt { return; }
        let song = self.song(cx);
        let refused = song.tracks.iter().chain(&song.returns).chain(&song.main).find(|f| f.id == d.track).and_then(|f| editor_core::inserts::refused(f, &d.unit, &t));
        if let Some(why) = refused { self.info = why.to_string(); cx.notify(); return; }
        let (from, unit, to, at) = (d.track.clone(), d.unit.clone(), t.id.clone(), t.fx.len());
        let what = if alt { format!("Copy {}", d.name) } else { format!("Move {}", d.name) };
        self.doc.update(cx, |doc, cx| { doc.write(&what, cx, |e| e.copy_unit_to(&from, &unit, &to, at, !alt)); doc.select_track(Some(to.clone()), cx); });
        cx.notify();
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        // A drag whose release never came here (the window lost the mouse) finishes now: values keep where the pointer left them (#936), the rest go back.
        if self.drag.is_some() { self.end_drag(cx); }
        // A click beside an open menu only closes it (the menu itself blocks clicks from reaching the view).
        if self.menu.take().is_some() { cx.notify(); return; }
        if let Some((_, _, f)) = &self.naming {
            let t = f.read(cx).text().to_string();
            self.finish_naming(Some(t), cx);
            return;
        }
        let (x, y) = self.local(ev.position);
        let Some(it) = self.hit_at(x, y) else { return };
        let song = self.song(cx);
        let cols = self.cols(cx);
        let rows = row_ids(&song);
        let m = ev.modifiers;
        let dbl = ev.click_count >= 2;
        if crate::midimap_link::on() {
            let key = match it.hit {
                Hit::StopAll => Some("stopall".to_string()),
                Hit::Scene(i) if x < it.r.x + 22.0 => rows.get(i).and_then(|s| mappable_row(s)).map(|s| format!("scene:{s}")),
                Hit::Slot(c, Some(si)) => cols.get(c).zip(rows.get(si).and_then(|s| mappable_row(s))).map(|(c, s)| format!("clip:{}:{s}", c.id)),
                _ => None,
            };
            if let Some(k) = key { crate::midimap_link::arm(k); self.info = "MIDI Map: now move a control on your controller.".into(); cx.notify(); return; }
            if !matches!(it.hit, Hit::Strip(..)) { return; }
        }
        match it.hit {
            Hit::Head(c) if dbl => {
                let name = song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == cols[c].id).map(|t| t.name.clone()).unwrap_or_default();
                self.start_naming(Naming::Track(cols[c].id.clone()), it.r, &name, window, cx);
                return;
            }
            Hit::Head(c) if cols[c].fold.is_some() && x < it.r.x + 3.0 + paint::FOLD_W => {
                let id = cols[c].id.clone();
                self.mix.update(cx, |mx, cx| mx.toggle_fold(&song, &id, cx));
                self.info = format!("{} is {} for you.", cols[c].name, if cols[c].fold == Some(true) { "open" } else { "closed" });
            }
            Hit::Head(c) => self.head_down(&song, &cols, c, m, cx),
            // "+ track": a new audio track after the last one, named as New Audio Track names it (Live's empty-space click).
            Hit::AddTrack => {
                let n = song.tracks.iter().filter(|t| !t.midi && t.kind == "audio").count() + 1;
                let name = format!("Audio {n}");
                let id = self.doc.update(cx, |d, cx| d.write("New Track", cx, |e| e.add_track(&name, None, None)));
                self.doc.update(cx, |d, cx| d.select_track(Some(id), cx));
            }
            Hit::AddReturn => {
                self.doc.update(cx, |d, cx| { d.write("New Return Track", cx, |e| e.add_return(&project::edit::free_return_name(&e.song()))); });
            }
            Hit::MainHead => {
                if self.mix.read(cx).launcher.overriding() { self.mix.update(cx, |m, cx| m.back_to_arrangement(cx)); }
            }
            // Live: a double-click on an empty slot of a MIDI track makes an empty one-bar MIDI clip there.
            Hit::Slot(c, Some(si)) if dbl && cols[c].midi && cols[c].holds_clips && rows.get(si).is_some_and(|sc| !song.session.slots.contains_key(&format!("{}/{sc}", cols[c].id))) => {
                let (t, sc) = (cols[c].id.clone(), rows[si].clone());
                self.insert_midi_clip(&t, &sc, cx);
            }
            Hit::Slot(c, Some(si)) if dbl && y < it.r.y + 16.0 => {
                let key = format!("{}/{}", cols[c].id, rows.get(si).map_or("", |s| s.as_str()));
                if let Some(k) = song.session.slots.get(&key).and_then(|id| song.session.clips.iter().find(|k| &k.id == id)) {
                    self.sel = vec![k.id.clone()];
                    self.start_naming(Naming::Clip(k.id.clone()), it.r, &k.name, window, cx);
                    return;
                }
            }
            Hit::Slot(c, scene) => self.slot_down(&song, &cols, c, scene, it.r, x, y, m, cx),
            Hit::Fill(_) | Hit::Blank(_) | Hit::Rest | Hit::Panel | Hit::Spare | Hit::SpareStop | Hit::Stack(_) | Hit::StopRow(_) => { self.sel.clear(); self.slot = None; }
            Hit::Scene(i) if dbl && x >= it.r.x + 22.0 => {
                if let Some(sc) = rows.get(i).cloned() {
                    let name = song.session.scenes.get(i).map_or("", |s| s.name.as_str());
                    self.start_naming(Naming::Scene(sc), it.r, name, window, cx);
                }
                return;
            }
            Hit::Scene(i) => {
                if let Some(sc) = rows.get(i).cloned() {
                    self.slot = Some(("main".into(), sc.clone()));
                    self.sel.clear();
                    if x < it.r.x + 22.0 && placeholder_row(&sc).is_none() {
                        self.mix.update(cx, |mx, cx| mx.launch_scene(&song, &sc, cx));
                        self.info = format!("Scene {} launched.", i + 1);
                    }
                }
            }
            Hit::AddScene => { self.doc.update(cx, |d, cx| { d.write("Add Scene", cx, |e| e.add_scene("", None, true)); }); }
            // The Stop row's arrangement button (Live): this track plays its arrangement again; Main's, every track.
            Hit::Stop(c) if x >= it.r.x + it.r.w - ARR_W => {
                let t = cols[c].id.clone();
                self.mix.update(cx, |mx, cx| { let at = mx.transport.pos; mx.launcher.back_track(&t, at); cx.emit(mixer::MixEvent::Launch); cx.notify(); });
                self.info = format!("{} plays the arrangement again.", cols[c].name);
            }
            // Track Status (motion rec 17): the pie or bar count at the row's left opens the playing clip.
            Hit::Stop(c) if x < it.r.x + 2.0 * paint::STATUS_X && self.mix.read(cx).launcher.state(&cols[c].id, self.mix.read(cx).transport.pos).playing.is_some() => {
                let pos = self.mix.read(cx).transport.pos;
                if let Some(id) = self.mix.read(cx).launcher.state(&cols[c].id, pos).playing { self.select_clip(&id, cx); }
            }
            Hit::Stop(c) => { let t = cols[c].id.clone(); self.mix.update(cx, |mx, cx| mx.stop_track(&song, &t, cx)); }
            Hit::StopAll if x >= it.r.x + it.r.w - ARR_W => { self.mix.update(cx, |m, cx| m.back_to_arrangement(cx)); self.info = "Every track plays the arrangement again.".into(); }
            Hit::StopAll => self.mix.update(cx, |mx, cx| mx.stop_all(&song, cx)),
            Hit::Grip => {
                if dbl { self.mixer_h = MIXER_DEFAULT; crate::prefs::set("sessionMixer", (self.mixer_h as f64).into()); } else { self.drag = Some(Drag::Grip { y0: y, h0: self.placed.borrow().0.mixer_h }); }
            }
            Hit::Width(c) => {
                let key = c.and_then(|c| cols.get(c)).map_or("main".to_string(), |c| c.id.clone());
                let left = c.is_none_or(|c| cols.get(c).is_some_and(|c| c.ret));
                if dbl { self.widths.remove(&key); self.save_widths(); } else { self.drag = Some(Drag::Width { w0: self.width_of(&key), key, x0: x, left }); }
            }
            Hit::Strip(c, compact) => self.strip_down(&song, &cols, c, compact, it.r, x, y, m, dbl, cx),
        }
        self.open_selected(cx);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    fn slot_down(&mut self, song: &Song, cols: &[ColView], c: usize, scene: Option<usize>, r: R, x: f32, y: f32, m: Modifiers, cx: &mut Context<Self>) {
        let track = cols[c].id.clone();
        let Some(si) = scene else { self.sel.clear(); self.slot = None; return };
        let rows = row_ids(song);
        let Some(sc) = rows.get(si).cloned() else { self.sel.clear(); self.slot = None; return };
        self.slot = Some((track.clone(), sc.clone()));
        let clip = song.session.slots.get(&format!("{track}/{sc}")).cloned();
        match clip {
            None => {
                self.sel.clear();
                // The stop square in the middle of an empty slot.
                if (x - (r.x + r.w / 2.0)).abs() < 10.0 && (y - (r.y + r.h / 2.0)).abs() < 10.0 {
                    self.mix.update(cx, |mx, cx| mx.stop_track(song, &track, cx));
                }
            }
            Some(id) => {
                // The launch triangle in the name bar launches; anywhere else selects (and may start a drag).
                if x < r.x + 18.0 && y < r.y + 16.0 {
                    self.mix.update(cx, |mx, cx| mx.launch(song, &track, &sc, cx));
                    let name = song.session.clips.iter().find(|k| k.id == id).map(|k| k.name.clone()).unwrap_or_default();
                    self.info = format!("{name} launched on {}.", cols[c].name);
                    return;
                }
                let add = m.shift || m.platform || m.control;
                if add {
                    if let Some(p) = self.sel.iter().position(|s| s == &id) { self.sel.remove(p); } else { self.sel.push(id.clone()); }
                } else if !self.sel.contains(&id) {
                    self.sel = vec![id.clone()];
                }
                self.drag = Some(Drag::Clip { id, x0: x, y0: y, moved: false });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn strip_down(&mut self, song: &Song, cols: &[ColView], c: Option<usize>, compact: bool, r: R, x: f32, y: f32, m: Modifiers, dbl: bool, cx: &mut Context<Self>) {
        let col = c.map(|c| cols[c].clone());
        let id = col.as_ref().map_or(mixer::MAIN_ID.to_string(), |c| c.id.clone());
        let parts = strip_parts(r, &paint::spec(col.as_ref(), song.returns.len(), compact, self.sends_scroll));
        let Some((b, part)) = parts.iter().copied().find(|(b, _)| b.contains(x, y)) else { return };
        // MIDI Map mode: a click arms the control for a controller instead of using it.
        if crate::midimap_link::on() {
            let key = match part {
                Part::Volume | Part::Fader => Some(format!("vol:{id}")),
                Part::Pan => Some(format!("pan:{id}")),
                Part::Send(i) => song.returns.get(i).map(|r| format!("send:{id}:{}", r.id)),
                Part::Activator => col.as_ref().map(|_| format!("mute:{id}")),
                Part::Solo => col.as_ref().map(|_| format!("solo:{id}")),
                _ => None,
            };
            if let Some(k) = key { crate::midimap_link::arm(k); self.info = "MIDI Map: now move a control on your controller.".into(); cx.notify(); }
            return;
        }
        // Values (volume, pan, sends, Cue): Option-click resets, a double-click types in the box, never a single click.
        let press = crate::kit::ValuePress::of(dbl, m.alt);
        let reset = press == crate::kit::ValuePress::Reset;
        if press == crate::kit::ValuePress::Type {
            let mix = self.mix.read(cx);
            let typed = match part {
                Part::Volume | Part::Fader => Some((Typed::Volume, mixer::values::fmt_vol(mix.volume(song, &id)))),
                Part::Pan => Some((Typed::Pan, mixer::values::fmt_pan(mix.pan(song, &id)))),
                Part::Send(i) => song.returns.get(i).map(|r| { let (db, pre) = mix.send(song, &id, &r.id); (Typed::Send(r.id.clone(), pre), mixer::values::fmt_vol(db)) }),
                Part::CueVol => Some((Typed::Cue, mixer::values::fmt_vol(mix.cue_db))),
                _ => None,
            };
            if let Some((typed, text)) = typed {
                // A fader's value is typed in the strip's volume box (the fader's own when it has none).
                let at = if part == Part::Fader { parts.iter().find(|(_, p)| *p == Part::Volume).map_or(b, |(r, _)| *r) } else { b };
                self.drag = None;
                self.open_field(Naming::Value(id.clone(), typed), at, &text, cx);
                return;
            }
        }
        let mix = self.mix.read(cx);
        match part {
            Part::Activator => {
                let col = col.unwrap();
                let ids: Vec<String> = if m.alt { cols.iter().map(|c| c.id.clone()).collect() } else { mixer::targets(song, &id, &self.doc.read(cx).selected_tracks(), true) };
                mixer::write_mute(&self.doc, &ids, !col.mute, cx);
                self.info = format!("{} is {}.", col.name, if col.mute { "on" } else { "off (muted)" });
            }
            // Cue mode (G1): S cues the track for me; Cmd-click cues it alone, Option-click every track.
            Part::Solo if mix.cue_mode => {
                let col = col.unwrap();
                let all: Vec<String> = cols.iter().map(|c| c.id.clone()).collect();
                let was = mix.cue.contains(&id);
                self.mix.update(cx, |mx, cx| mx.toggle_cue(&id, m.platform, m.alt.then_some(all.as_slice()), cx));
                let cued = self.mix.read(cx).cue.contains(&id);
                self.info = if cued { format!("{} is cued: you hear it on Cue Out, before its fader.", col.name) } else if was { format!("{} is no longer cued.", col.name) } else { String::new() };
            }
            Part::CueSwitch => {
                let cue = crate::kit::toggle::switch_cue_at(b.x, b.w, x);
                self.mix.update(cx, |mx, cx| mx.set_cue_mode(cue, cx));
                self.info = if cue { "Cue: S cues tracks on Cue Out (Audio menu), before their faders.".into() } else { "Solo: S solos tracks again, for you only.".into() };
            }
            Part::CueVol => {
                if reset { self.mix.update(cx, |mx, cx| mx.set_cue_db(0.0, true, cx)); return; }
                self.drag = Some(Drag::Cue { db0: mix.cue_db, y0: y });
            }
            Part::Solo => {
                let col = col.unwrap();
                // The key set's Solo Safe click (#919): Pro Tools' Cmd-click; Logic's Control-click is a right press.
                if crate::commands::KeySet::saved().solo_safe_click(m.platform, false) {
                    mixer::write_solo_safe(&self.doc, &id, !col.safe, cx);
                    self.info = format!("Solo safe {} for {}.", if col.safe { "off" } else { "on" }, col.name);
                } else {
                    let all: Vec<String> = cols.iter().map(|c| c.id.clone()).collect();
                    let linked = mixer::targets(song, &id, &self.doc.read(cx).selected_tracks(), true);
                    let set = if m.alt { Some(all) } else if linked.len() > 1 { Some(linked) } else { None };
                    self.mix.update(cx, |mx, cx| mx.solo_tracks(&id, set.as_deref(), m.alt, cx));
                    self.info = format!("Solo {}: for you only.", col.name);
                }
            }
            Part::Peak => { self.mix.update(cx, |mx, _| mx.reset_peak(&id)); }
            // The sends box itself (only the wheel scrolls it); the note meter and last note (shown only); the channel (one
            // channel until the song keeps a MIDI output per track).
            Part::Sends | Part::Notes | Part::LastNote | Part::Channel => return,
            Part::Volume | Part::Fader => {
                if reset {
                    let ids = if col.is_some() { mixer::targets(song, &id, &self.doc.read(cx).selected_tracks(), true) } else { vec![id.clone()] };
                    mixer::write_volumes(&self.doc, &ids.into_iter().map(|x| (x, 0.0)).collect::<Vec<_>>(), cx);
                    return;
                }
                let v0 = mix.volume(song, &id);
                let travel = if part == Part::Fader && !compact { fader_track(b).h } else { 150.0 };
                // The selection's and the mix group's other faders move by the same dB (Pro Tools: relative).
                let with: Vec<(String, f64)> = if col.is_some() { mixer::targets(song, &id, &self.doc.read(cx).selected_tracks(), true).into_iter().skip(1).map(|x| { let v = mix.volume(song, &x); (x, v) }).collect() } else { vec![] };
                self.drag = Some(Drag::Value { key: id.clone(), kind: Kind::Volume, v0: db_to_pos(v0), y0: y, travel, with });
            }
            Part::Pan => {
                if reset { mixer::write_pan(&self.doc, &id, 0.0, cx); return; }
                let p = mix.pan(song, &id);
                self.drag = Some(Drag::Value { key: format!("pan:{id}"), kind: Kind::Pan, v0: (p + 1.0) / 2.0, y0: y, travel: 150.0, with: vec![] });
            }
            Part::Send(i) => {
                let ret = song.returns[i].id.clone();
                let (db, pre) = mix.send(song, &id, &ret);
                if reset { mixer::write_send(&self.doc, &id, &ret, SEND_OFF_DB, pre, cx); return; }
                self.drag = Some(Drag::Value { key: format!("send:{id}:{ret}"), kind: Kind::Send, v0: send_to_knob(db), y0: y, travel: 150.0, with: vec![] });
            }
            Part::SendPre(i) => {
                let ret = song.returns[i].id.clone();
                let (db, pre) = mix.send(song, &id, &ret);
                mixer::write_send(&self.doc, &id, &ret, db, !pre, cx);
                self.info = format!("Send {} is {}.", return_letter(i), if pre { "post-fader: it follows the volume" } else { "pre-fader: it doesn't follow the volume" });
            }
            Part::Input | Part::Output => {
                let col = col.unwrap();
                if part == Part::Input && col.midi { self.instrument_down(&col, b, cx); return; } // a MIDI track's instrument
                let o = self.placed.borrow().1;
                let what = if part == Part::Input { Pop::Input(id.clone()) } else { Pop::Output(id.clone()) };
                self.menu = Some(IoMenu { what, at: (b.x + o.0, b.y + b.h + o.1 + 2.0), w: b.w.max(140.0) });
            }
            Part::Name => {}
            Part::Arm => {
                let on = mix.armed.as_deref() == Some(id.as_str());
                self.mix.update(cx, |m, cx| m.set_armed((!on).then(|| id.clone()), cx));
                let name = col.map(|c| c.name).unwrap_or_default();
                self.info = format!("{name} is {}.", if on { "disarmed" } else { "armed: Record records on it (one track at a time)" });
            }
            Part::Mono => self.mix.update(cx, |m, cx| m.toggle_mono(cx)),
            Part::Bypass => self.mix.update(cx, |m, cx| m.toggle_bypass(cx)),
        }
    }

    /// The columns' widths, kept per person (prefs `sessionWidths`).
    fn save_widths(&self) {
        crate::prefs::set("sessionWidths", serde_json::to_value(&self.widths).unwrap_or_default());
    }
    /// A click on a MIDI strip's instrument box: the instrument's window opens (a second click closes it, as an insert in
    /// the track header does); with none, the browser shows its plug-ins to add one, as the header's "+ Add Plug-in"
    /// does.
    fn instrument_down(&mut self, col: &ColView, b: R, cx: &mut Context<Self>) {
        let id = col.id.clone();
        self.doc.update(cx, |d, cx| d.select_track(Some(id.clone()), cx));
        match &col.instrument {
            Some((unit, name)) => {
                let live = self.live.as_ref().and_then(|f| f(cx));
                match live {
                    Some(live) if !unit.starts_with("rack:") => { live.toggle_editor(&id, unit); self.info = format!("{name}'s window, {}.", col.name); }
                    // Nothing plays the plug-ins yet: its card shows in Track View, where it opens.
                    _ => { self.doc.update(cx, |_, cx| cx.emit(crate::panels::DocEvent::TrackView)); self.info = format!("{name} is in Track View below."); }
                }
            }
            None => {
                let o = self.placed.borrow().1;
                let at = Some((b.x + o.0, b.y + b.h + o.1));
                self.doc.update(cx, |_, cx| cx.emit(crate::panels::DocEvent::PickPlugin { swap: None, at }));
            }
        }
    }

    /// The Output or Input menu's rows (Routing.tsx): Main or None first, then every other track; a route that would
    /// make a loop is greyed out.
    fn io_items(&self, m: &IoMenu, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let (input, id) = match &m.what {
            Pop::Input(t) => (true, t.clone()),
            Pop::Output(t) => (false, t.clone()),
            Pop::Scene(sc) => return self.scene_items(sc.clone(), cx),
            Pop::Clip(c) => return self.clip_items(c.clone(), cx),
            Pop::Slot(t, sc) => return self.slot_items(t.clone(), sc.clone(), cx),
            Pop::Track(t) => return self.track_items(t.clone(), cx),
        };
        let song = self.song(cx);
        let others: Vec<(String, String)> = song.tracks.iter().chain(song.returns.iter()).filter(|t| t.id != id).map(|t| (t.id.clone(), t.name.clone())).collect();
        let doc = self.doc.clone();
        let mut items = vec![];
        if input {
            // The same Input menu as the track header's and the timeline's (mixer::io_menu): None, Microphone, the
            // interface's pairs (one already picked stays listed), then every other track but a VCA.
            items = mixer::io_menu(&song, &id, true, self.mix.read(cx).interface_pairs, &doc);
        } else if mixer::track(&song, &id).is_some_and(|t| t.midi && t.fx.is_empty()) {
            // A MIDI track with no instrument (Live): its notes go to a MIDI port and channel. The song keeps no
            // per-track MIDI output yet, so only None is real; the ports list here once the app hands them over.
            items.push(MenuItem::new("None", |_, _| {}).checked(true));
            items.push(MenuItem::Divider);
            items.push(MenuItem::new("No MIDI output ports", |_, _| {}).disabled(true));
        } else {
            let now = mixer::route_to(&song, &id);
            let pick = |to: Option<String>| { let (doc, id) = (doc.clone(), id.clone()); move |_: &mut Window, cx: &mut gpui::App| mixer::write_output(&doc, &id, to.as_deref(), cx) };
            items.push(MenuItem::new("Main", pick(None)).checked(now.is_none()));
            items.push(MenuItem::Divider);
            for (t, name) in others {
                let ok = mixer::can_route(&song, &id, &t);
                let on = now.as_deref() == Some(t.as_str());
                items.push(MenuItem::new(name, pick(Some(t))).checked(on).disabled(!ok));
            }
        }
        items
    }

    /// Right-click: a scene's menu, a clip's menu, or (on the grid) Make Scenes from Sections.
    fn right_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.naming.is_some() { return; }
        let (x, y) = self.local(ev.position);
        let song = self.song(cx);
        let cols = self.cols(cx);
        let rows = row_ids(&song);
        let what = match self.hit_at(x, y).map(|i| i.hit) {
            Some(Hit::Scene(i)) => {
                let Some(sc) = rows.get(i).cloned() else { return };
                self.sel.clear();
                self.slot = Some(("main".into(), sc.clone()));
                Pop::Scene(Some(sc))
            }
            Some(Hit::Slot(c, Some(si))) => {
                let Some(sc) = rows.get(si).cloned() else { return };
                let key = format!("{}/{sc}", cols[c].id);
                match song.session.slots.get(&key) {
                    Some(id) => { self.sel = vec![id.clone()]; self.slot = Some((cols[c].id.clone(), sc)); Pop::Clip(id.clone()) }
                    None => {
                        self.sel.clear();
                        self.slot = Some((cols[c].id.clone(), sc.clone()));
                        Pop::Slot(cols[c].id.clone(), sc)
                    }
                }
            }
            Some(Hit::Head(c)) => {
                let id = cols[c].id.clone();
                // The menu acts on every selected track when the clicked one is among them, else it selects it.
                if !self.doc.read(cx).selected_tracks().contains(&id) { self.head_down(&song, &cols, c, Modifiers::default(), cx); }
                Pop::Track(id)
            }
            Some(Hit::Strip(c, compact)) => {
                // Logic's Control-click on S (a right press on a Mac) is its Solo Safe (#919); the strip has no menu.
                if let Some(c) = c.filter(|_| crate::commands::KeySet::saved().solo_safe_click(false, true) && !self.mix.read(cx).cue_mode) {
                    let r = self.hit_at(x, y).map(|i| i.r);
                    let parts = r.map(|r| strip_parts(r, &paint::spec(Some(&cols[c]), song.returns.len(), compact, self.sends_scroll))).unwrap_or_default();
                    if parts.iter().any(|(b, p)| *p == Part::Solo && b.contains(x, y)) && self.editable(cx) && !cols[c].ret {
                        mixer::write_solo_safe(&self.doc, &cols[c].id, !cols[c].safe, cx);
                        self.info = format!("Solo safe {} for {}.", if cols[c].safe { "off" } else { "on" }, cols[c].name);
                        cx.notify();
                    }
                }
                return;
            }
            Some(Hit::Grip) | Some(Hit::Width(_)) => return,
            _ => Pop::Scene(None),
        };
        let o = self.placed.borrow().1;
        let m = IoMenu { what, at: (x + o.0, y + o.1), w: 200.0 };
        self.menu = Some(m);
        cx.notify();
    }

    /// Where Scene/Clip to Arrangement puts clips: the playhead, as a tick.
    fn playhead_tick(&self, cx: &gpui::App) -> f64 {
        let song = self.song(cx);
        let f = self.mix.read(cx).transport.pos;
        song.tempo.as_ref().map_or(0.0, |m| m.tick_at(f))
    }

    fn scene_items(&self, scene: Option<String>, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let doc = self.doc.clone();
        let editable = self.editable(cx);
        let mut items = vec![];
        if let Some(sc) = scene.clone() {
            let tick = self.playhead_tick(cx);
            let (m, d, s) = (self.mix.clone(), doc.clone(), sc.clone());
            items.push(MenuItem::new("Launch Scene", move |_: &mut Window, cx: &mut gpui::App| {
                if placeholder_row(&s).is_some() { return; }
                let song = d.read(cx).song.clone();
                m.update(cx, |m, cx| m.launch_scene(&song, &s, cx));
            }));
            let (d, s) = (doc.clone(), sc.clone());
            items.push(MenuItem::new("Copy Scene to Arrangement at Playhead", move |_: &mut Window, cx: &mut gpui::App| {
                if placeholder_row(&s).is_some() { return; }
                d.update(cx, |d, cx| { d.write("Scene to Arrangement", cx, |e| { let ids: Vec<(String, Option<String>)> = e.scene_clips(&s).into_iter().map(|i| (i, None)).collect(); e.to_arrangement(&ids, tick) }); });
            }).disabled(!editable));
            items.push(MenuItem::Divider);
            let me = cx.entity().downgrade();
            items.push(MenuItem::new("Rename Scene…", move |window: &mut Window, cx: &mut gpui::App| {
                let _ = me.update(cx, |v, cx| v.rename_focused(window, cx));
            }).disabled(!editable));
            let (d, s) = (doc.clone(), sc.clone());
            items.push(MenuItem::new("Insert Scene Above", move |_: &mut Window, cx: &mut gpui::App| {
                d.update(cx, |d, cx| { d.write("Insert Scene", cx, |e| { let sc = real_scene(e, &s); let at = e.song().session.scenes.iter().position(|x| x.id == sc); e.add_scene("", at, true) }); });
            }).disabled(!editable));
        }
        let d = doc.clone();
        items.push(MenuItem::new("Add Scene", move |_: &mut Window, cx: &mut gpui::App| {
            d.update(cx, |d, cx| { d.write("Add Scene", cx, |e| e.add_scene("", None, true)); });
        }).disabled(!editable));
        let has_clips = !self.song(cx).clips.is_empty();
        let d = doc.clone();
        items.push(MenuItem::new("Make Scenes from Sections", move |_: &mut Window, cx: &mut gpui::App| {
            d.update(cx, |d, cx| { d.write("Make Scenes from Sections", cx, |e| e.scenes_from_sections()); });
        }).disabled(!editable || !has_clips));
        if let Some(sc) = scene {
            items.push(MenuItem::Divider);
            let (d, s) = (doc.clone(), sc.clone());
            items.push(MenuItem::new("Delete Scene", move |_: &mut Window, cx: &mut gpui::App| {
                if placeholder_row(&s).is_some() { return; }
                d.update(cx, |d, cx| { d.write("Delete Scene", cx, |e| e.delete_scenes(&[s.clone()])); });
            }).disabled(!editable));
            let name = self.song(cx).session.scenes.iter().find(|x| x.id == sc).map_or(String::new(), |x| x.name.clone());
            let (anchor, place) = editor_core::chat::piece_anchor("scene", &sc, "", &name);
            items.push(MenuItem::Divider);
            items.extend(crate::panels::side::comment_items(&doc, "Add Comment to Scene…", anchor, place));
        }
        items
    }

    /// An empty slot's menu (sessionActions.ts clipMenu): a scene goes in above it, or at the end.
    fn slot_items(&self, track: String, scene: String, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let doc = self.doc.clone();
        let editable = self.editable(cx);
        let mut items = vec![];
        if self.cols(cx).iter().any(|c| c.id == track && c.midi && c.holds_clips) {
            let me = cx.entity().downgrade();
            let sc = scene.clone();
            items.push(MenuItem::new("Insert MIDI Clip", move |_: &mut Window, cx: &mut gpui::App| {
                let _ = me.update(cx, |v, cx| v.insert_midi_clip(&track, &sc, cx));
            }).command_key("Insert MIDI Clip").disabled(!editable));
            items.push(MenuItem::Divider);
        }
        let d = doc.clone();
        items.push(MenuItem::new("Insert Scene Here", move |_: &mut Window, cx: &mut gpui::App| {
            d.update(cx, |d, cx| { d.write("Insert Scene", cx, |e| { let sc = real_scene(e, &scene); let at = e.song().session.scenes.iter().position(|x| x.id == sc); e.add_scene("", at, true) }); });
        }).disabled(!editable));
        let d = doc.clone();
        items.push(MenuItem::new("Add Scene", move |_: &mut Window, cx: &mut gpui::App| {
            d.update(cx, |d, cx| { d.write("Add Scene", cx, |e| e.add_scene("", None, true)); });
        }).disabled(!editable));
        items
    }

    fn clip_items(&self, clip: String, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let doc = self.doc.clone();
        let editable = self.editable(cx);
        let tick = self.playhead_tick(cx);
        let me = cx.entity().downgrade();
        let slot = {
            let song = doc.read(cx).song.clone();
            song.session.clips.iter().find(|c| c.id == clip).map(|c| {
                let sc = song.session.scenes.iter().find(|s| s.id == c.scene).map_or("", |s| s.name.as_str()).to_string();
                editor_core::chat::piece_anchor("slot", &c.track, &c.scene, &sc)
            })
        };
        let mut items = vec![MenuItem::new("Rename Clip…", move |window: &mut Window, cx: &mut gpui::App| {
            let _ = me.update(cx, |v, cx| v.rename_focused(window, cx));
        }).disabled(!editable)];
        let (d, c) = (doc.clone(), clip.clone());
        let me = cx.entity().downgrade();
        items.push(MenuItem::new("Duplicate to Slot Below", move |_: &mut Window, cx: &mut gpui::App| {
            let out = d.update(cx, |d, cx| d.write("Duplicate Clip", cx, |e| e.duplicate_slot_down(&c)));
            if let Some(id) = out { let _ = me.update(cx, |v, cx| { v.select_clip(&id, cx); }); }
        }).disabled(!editable));
        let (d, c) = (doc.clone(), clip.clone());
        items.push(MenuItem::new("Clip to Arrangement", move |_: &mut Window, cx: &mut gpui::App| {
            d.update(cx, |d, cx| { d.write("Clip to Arrangement", cx, |e| e.to_arrangement(&[(c.clone(), None)], tick)); });
        }).disabled(!editable));
        items.push(MenuItem::Divider);
        let (d, c) = (doc.clone(), clip.clone());
        items.push(MenuItem::new("Delete Clip", move |_: &mut Window, cx: &mut gpui::App| {
            d.update(cx, |d, cx| { d.write("Delete Clip", cx, |e| e.delete_slot_clips(&[c.clone()], true)); });
        }).disabled(!editable));
        if let Some((anchor, place)) = slot {
            items.push(MenuItem::Divider);
            items.extend(crate::panels::side::comment_items(&doc, "Add Comment to Slot…", anchor, place));
        }
        items
    }

    /// A click on a column head (main.tsx selectTrack): alone, Cmd to add or take out one, Shift for every column
    /// from the selected one; a track in a mix group that's on brings its group along (Pro Tools).
    fn head_down(&mut self, song: &Song, cols: &[ColView], c: usize, m: Modifiers, cx: &mut Context<Self>) {
        let id = cols[c].id.clone();
        let link = mixer::linked(song, &id);
        let cur = self.doc.read(cx).selected_tracks();
        let next: Vec<String> = if m.platform || m.control {
            if cur.contains(&id) { cur.into_iter().filter(|x| !link.contains(x)).collect() }
            else { cur.into_iter().chain(link.iter().cloned()).collect() }
        } else if m.shift && !cur.is_empty() {
            let at = |x: &str| cols.iter().position(|c| c.id == x);
            let (a, b) = (at(&cur[0]).unwrap_or(c), c);
            let (lo, hi) = (a.min(b), a.max(b));
            let mut v: Vec<String> = vec![cur[0].clone()];
            for col in &cols[lo..=hi] { if !v.contains(&col.id) { v.push(col.id.clone()); } }
            v
        } else {
            let order: Vec<&str> = cols.iter().map(|c| c.id.as_str()).collect();
            let mut v = link.clone();
            v.sort_by_key(|x| order.iter().position(|o| o == x).unwrap_or(usize::MAX));
            if let Some(p) = v.iter().position(|x| x == &id) { let x = v.remove(p); v.insert(0, x); }
            v
        };
        let n = next.len();
        self.info = if n > 1 { format!("{n} tracks selected.") } else { format!("{}: selected.", cols[c].name) };
        self.doc.update(cx, |d, cx| d.select_tracks(next, cx));
    }

    /// The selected tracks a group, mix group or VCA can take: tracks and groups, not returns or VCAs.
    fn picked(&self, id: &str, cx: &gpui::App) -> Vec<String> {
        let d = self.doc.read(cx);
        let sel = d.selected_tracks();
        let ids = if sel.iter().any(|x| x == id) { sel } else { vec![id.to_string()] };
        ids.into_iter().filter(|x| d.song.tracks.iter().any(|t| &t.id == x && !t.vca)).collect()
    }

    /// Cmd+G (main.tsx groupSelectedTracks): a group track for the selected tracks, open for me.
    fn group_selected(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = { let d = self.doc.read(cx); d.selected_tracks().into_iter().filter(|x| d.song.tracks.iter().any(|t| &t.id == x && !t.vca)).collect() };
        if ids.is_empty() { self.info = "Select tracks to group first.".into(); return; }
        let name = project::edit::new_group_name(&self.doc.read(cx).song);
        let id = self.doc.update(cx, |d, cx| d.write("Group", cx, |e| e.group_tracks(&ids, &name, false)));
        let Some(id) = id else { self.info = "These tracks can't be grouped (groups nest at most a few levels deep).".into(); return };
        self.mix.update(cx, |m, _| { m.folds.remove(&id); });
        self.doc.update(cx, |d, cx| d.select_track(Some(id), cx));
        self.info = format!("Grouped {} track{}. Cmd+Shift+G ungroups them.", ids.len(), if ids.len() == 1 { "" } else { "s" });
    }
    /// Cmd+Shift+G: the selected group's tracks go back where it was.
    fn ungroup_selected(&mut self, cx: &mut Context<Self>) {
        let (g, first) = {
            let d = self.doc.read(cx);
            let g = d.selected_track.clone().filter(|id| d.song.tracks.iter().any(|t| &t.id == id && t.group));
            let first = g.as_ref().and_then(|g| d.song.tracks.iter().find(|t| t.parent.as_deref() == Some(g.as_str())).map(|t| t.id.clone()));
            (g, first)
        };
        let Some(g) = g else { self.info = "Select a group track to ungroup.".into(); return };
        self.doc.update(cx, |d, cx| { d.write("Ungroup", cx, |e| e.ungroup(&g)); d.select_track(first, cx); });
    }

    /// A column head's menu (main.tsx trackMenu, the mixer's part): rename, grouping, mix groups and VCAs, delete.
    /// Mix Group and VCA are headed sections (no submenus in the kit).
    fn track_items(&self, id: String, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let song = self.song(cx);
        let Some(t) = mixer::track(&song, &id).cloned() else { return vec![] };
        let doc = self.doc.clone();
        let editable = self.editable(cx);
        let me = cx.entity().downgrade();
        let ret = song.returns.iter().any(|r| r.id == id);
        let what = if ret { "Return Track" } else if t.vca { "VCA" } else if t.group { "Group" } else { "Track" };
        let mut items = vec![];
        let (w, i) = (me.clone(), id.clone());
        items.push(MenuItem::new(format!("Rename {what}…"), move |window: &mut Window, cx: &mut gpui::App| {
            let _ = w.update(cx, |v, cx| v.rename_track(&i, window, cx));
        }).disabled(!editable));
        let delete = |label: String, ids: Vec<String>, step: &'static str| {
            let d = doc.clone();
            MenuItem::new(label, move |_: &mut Window, cx: &mut gpui::App| {
                d.update(cx, |d, cx| { d.write(step, cx, |e| for x in &ids { e.delete_track(x); }); });
            }).disabled(!editable)
        };
        if ret {
            items.push(MenuItem::Divider);
            items.push(delete("Delete Return Track".into(), vec![id.clone()], "Delete Return Track"));
            return items;
        }
        if t.vca {
            items.push(MenuItem::Divider);
            let (d, v) = (doc.clone(), id.clone());
            items.push(MenuItem::new("Select Its Tracks", move |_: &mut Window, cx: &mut gpui::App| {
                let ids: Vec<String> = d.read(cx).song.tracks.iter().filter(|t| t.vca_of.as_deref() == Some(v.as_str())).map(|t| t.id.clone()).collect();
                d.update(cx, |d, cx| d.select_tracks(ids, cx));
            }));
            items.push(MenuItem::Divider);
            items.push(delete("Delete VCA".into(), vec![id.clone()], "Delete VCA"));
            return items;
        }
        let picked = self.picked(&id, cx);
        let n = picked.len();
        items.push(MenuItem::Divider);
        if t.group {
            let closed = self.mix.read(cx).closed(&song, &id);
            let (m, i) = (self.mix.clone(), id.clone());
            let d = doc.clone();
            items.push(MenuItem::new(if closed { "Open Group" } else { "Close Group" }, move |_: &mut Window, cx: &mut gpui::App| {
                let song = d.read(cx).song.clone();
                m.update(cx, |m, cx| m.toggle_fold(&song, &i, cx));
            }));
            let (w, i) = (me.clone(), id.clone());
            items.push(MenuItem::new("Ungroup Tracks", move |_: &mut Window, cx: &mut gpui::App| {
                let _ = w.update(cx, |v, cx| { v.doc.update(cx, |d, cx| d.select_track(Some(i.clone()), cx)); v.ungroup_selected(cx); });
            }).command_key("Ungroup Tracks").disabled(!editable));
        } else {
            let w = me.clone();
            items.push(MenuItem::new(if n > 1 { format!("Group {n} Tracks") } else { "Group Tracks".into() }, move |_: &mut Window, cx: &mut gpui::App| {
                let _ = w.update(cx, |v, cx| v.group_selected(cx));
            }).command_key("Group Tracks").disabled(!editable));
        }
        if t.parent.is_some() {
            let (d, i) = (doc.clone(), id.clone());
            items.push(MenuItem::new("Move Out of Group", move |_: &mut Window, cx: &mut gpui::App| {
                d.update(cx, |d, cx| { d.write("Move Out of Group", cx, |e| e.move_into_group(&i, None)); });
            }).disabled(!editable));
        }
        // Solo Safe in every key set (#919: Live has no click for it, so this row is its way in).
        let (d, i, safe) = (doc.clone(), id.clone(), t.safe);
        items.push(MenuItem::new("Solo Safe", move |_: &mut Window, cx: &mut gpui::App| mixer::write_solo_safe(&d, &i, !safe, cx)).checked(safe).disabled(!editable));
        // Mix groups (Pro Tools): volume (relative), mute, solo and selection move together.
        items.push(MenuItem::Divider);
        items.push(MenuItem::Heading("Mix Group".into()));
        let (d, p) = (doc.clone(), picked.clone());
        let next = song.mix_groups.len() + 1;
        items.push(MenuItem::new(if n > 1 { format!("New Mix Group from {n} Tracks") } else { "New Mix Group".into() }, move |_: &mut Window, cx: &mut gpui::App| {
            d.update(cx, |d, cx| { d.write("New Mix Group", cx, |e| e.add_mix_group(&p, &format!("Mix {next}"))); });
        }).disabled(!editable || picked.is_empty()));
        for g in &song.mix_groups {
            let on = t.mix.as_deref() == Some(g.id.as_str());
            let (d, p, gid) = (doc.clone(), picked.clone(), g.id.clone());
            items.push(MenuItem::new(g.name.clone(), move |_: &mut Window, cx: &mut gpui::App| {
                d.update(cx, |d, cx| { d.write("Mix Group", cx, |e| for x in &p { e.set_mix(x, if on { None } else { Some(&gid) }) }); });
            }).checked(on).disabled(!editable));
        }
        if let Some(g) = t.mix.as_ref().and_then(|m| song.mix_groups.iter().find(|g| &g.id == m)) {
            let (d, gid, was) = (doc.clone(), g.id.clone(), g.on);
            items.push(MenuItem::new(format!("{} {}", if g.on { "Turn Off" } else { "Turn On" }, g.name), move |_: &mut Window, cx: &mut gpui::App| {
                d.update(cx, |d, cx| { d.write("Mix Group", cx, |e| e.set_mix_group(&gid, None, Some(!was))); });
            }).disabled(!editable));
            let (d, gid) = (doc.clone(), g.id.clone());
            items.push(MenuItem::new(format!("Delete {}", g.name), move |_: &mut Window, cx: &mut gpui::App| {
                d.update(cx, |d, cx| { d.write("Delete Mix Group", cx, |e| e.delete_mix_group(&gid)); });
            }).disabled(!editable));
        }
        // VCAs (Pro Tools' VCA Master): a fader that moves its tracks' volume, mute and solo.
        items.push(MenuItem::Divider);
        items.push(MenuItem::Heading("VCA".into()));
        let (w, p) = (me.clone(), picked.clone());
        let next = song.tracks.iter().filter(|t| t.vca).count() + 1;
        items.push(MenuItem::new(if n > 1 { format!("New VCA for {n} Tracks") } else { "New VCA for This Track".into() }, move |_: &mut Window, cx: &mut gpui::App| {
            let _ = w.update(cx, |v, cx| {
                let id = v.doc.update(cx, |d, cx| d.write("New VCA", cx, |e| e.add_vca(&p, &format!("VCA {next}"))));
                if let Some(id) = id { v.doc.update(cx, |d, cx| d.select_track(Some(id), cx)); }
            });
        }).disabled(!editable || picked.is_empty()));
        for vca in song.tracks.iter().filter(|x| x.vca) {
            let on = t.vca_of.as_deref() == Some(vca.id.as_str());
            let (d, p, vid) = (doc.clone(), picked.clone(), vca.id.clone());
            items.push(MenuItem::new(vca.name.clone(), move |_: &mut Window, cx: &mut gpui::App| {
                d.update(cx, |d, cx| { d.write("VCA", cx, |e| for x in &p { e.set_vca(x, if on { None } else { Some(&vid) }) }); });
            }).checked(on).disabled(!editable));
        }
        items.push(MenuItem::Divider);
        let sel = if n > 1 { picked.clone() } else { vec![id.clone()] };
        let label = if sel.len() > 1 { format!("Delete {} Tracks", sel.len()) } else if t.group { "Delete Group and Its Tracks".into() } else { "Delete Track".into() };
        items.push(delete(label, sel, "Delete Track"));
        items
    }

    /// Rename a track from its menu: the name field over its column head.
    fn rename_track(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let cols = self.cols(cx);
        let Some(c) = cols.iter().position(|c| c.id == id) else { return };
        let r = self.placed.borrow().0.items.iter().find(|it| it.hit == Hit::Head(c)).map(|it| it.r);
        let Some(r) = r else { return };
        let name = mixer::track(&self.song(cx), id).map(|t| t.name.clone()).unwrap_or_default();
        self.start_naming(Naming::Track(id.to_string()), r, &name, window, cx);
    }

    /// Selects one Session clip and its slot (after a duplicate).
    fn select_clip(&mut self, id: &str, cx: &mut Context<Self>) {
        let song = self.song(cx);
        if let Some((k, _)) = song.session.slots.iter().find(|(_, v)| *v == id) {
            if let Some((t, sc)) = k.split_once('/') { self.slot = Some((t.to_string(), sc.to_string())); }
        }
        self.sel = vec![id.to_string()];
        cx.notify();
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.local(ev.position);
        self.ptr = Some((x, y));
        let c = self.cursor_at(x, y, ev.modifiers.alt, cx);
        if c != self.cursor { self.cursor = c; cx.notify(); }
        let Some(d) = self.drag.clone() else {
            let w = self.hover_words(x, y, cx);
            if w != self.hover { crate::info::dom(cx, &w); self.hover = w; }
            return;
        };
        match d {
            // Today's height is the least; the layout keeps two rows of slots above it (`mixer_max`).
            Drag::Grip { y0, h0 } => { self.mixer_h = (h0 + (y0 - y)).max(MIXER_DEFAULT); }
            Drag::Width { key, x0, w0, left } => {
                let w = clamp_w(w0 + if left { x0 - x } else { x - x0 });
                self.widths.insert(key, w);
            }
            Drag::Clip { id, x0, y0, moved } => {
                let moved = moved || (x - x0).abs() + (y - y0).abs() > 4.0;
                self.drag = Some(Drag::Clip { id, x0, y0, moved });
                let c = self.cursor_at(x, y, ev.modifiers.alt, cx); // past the threshold: the drag's own cursor at once
                if c != self.cursor { self.cursor = c; cx.notify(); }
                self.drop = if moved { match self.hit_at(x, y).map(|i| i.hit) { Some(Hit::Slot(c, s)) => Some((c, s)), Some(Hit::Fill(c)) => Some((c, None)), _ => None } } else { None };
            }
            Drag::Cue { db0, y0 } => {
                let v = knob::drag(db_to_pos(db0) as f32, y0 - y, ev.modifiers.shift) as f64;
                let db = pos_to_db(v);
                self.mix.update(cx, |m, cx| m.set_cue_db(db, false, cx));
                crate::info::drag(cx, &format!("Cue volume {}", fmt_vol(db)));
                self.drag = Some(Drag::Cue { db0, y0 });
            }
            Drag::Value { key, kind, v0, y0, travel, with } => {
                let fine = ev.modifiers.shift;
                let v = match kind {
                    Kind::Volume if travel != 150.0 => (v0 + ((y0 - y) / travel / if fine { 4.0 } else { 1.0 }) as f64).clamp(0.0, 1.0),
                    _ => knob::drag(v0 as f32, y0 - y, fine) as f64,
                };
                let shown = match kind { Kind::Volume => pos_to_db(v), Kind::Pan => ((v * 2.0 - 1.0) * 100.0).round() / 100.0, Kind::Send => knob_to_send(v) };
                self.mix.update(cx, |m, cx| {
                    m.set_live(&key, Some(shown), cx);
                    if !with.is_empty() {
                        let d = shown - pos_to_db(v0);
                        for (x, db) in &with { m.set_live(x, Some((db + d).clamp(VOL_MIN, VOL_MAX)), cx); }
                    }
                });
                if !matches!(kind, Kind::Send) {
                    let song = self.song(cx);
                    self.mix.update(cx, |m, _| m.auto_drag(&song, &key, shown)); // Touch or Latch records it while playing
                }
                // The drag's readout goes to the info bar (web info.drag), not the status line.
                let name = self.drag_name(&key, cx);
                let part = match kind { Kind::Volume => Part::Volume, Kind::Pan => Part::Pan, Kind::Send => Part::Send(0) };
                crate::info::drag(cx, &words::dragging(part, &name, shown));
            }
        }
        cx.notify();
    }

    /// Esc in a drag's middle: a clip stays in its slot, a fader, pan or send goes back to where it was.
    fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        self.drop = None;
        if let Some(Drag::Cue { db0, .. }) = &self.drag {
            let db0 = *db0;
            self.drag = None;
            self.mix.update(cx, |m, cx| m.set_cue_db(db0, true, cx));
            return;
        }
        if let Some(Drag::Value { key, with, .. }) = self.drag.take() {
            let song = self.song(cx);
            self.mix.update(cx, |m, cx| { m.auto_drop(&song, &key); m.set_live(&key, None, cx); for (x, _) in &with { m.set_live(x, None, cx); } });
        }
    }

    /// Writes a finished volume, pan or send drag to the song and clears its live override (release or window behind, #936).
    fn finish_value(&mut self, key: String, kind: Kind, with: Vec<(String, f64)>, cx: &mut Context<Self>) {
        let v = self.mix.read(cx).live.get(&key).copied();
        let others: Vec<(String, f64)> = with.iter().filter_map(|(x, _)| self.mix.read(cx).live.get(x).map(|v| (x.clone(), *v))).collect();
        let song = self.song(cx);
        let rec = self.mix.update(cx, |m, _| m.auto_drop(&song, &key));
        let hold = rec == Some(crate::lanes::record::AutoMode::Latch); // Latch holds the value until Stop
        // The value is written before the live one goes (as the timeline's knob_up does): cleared first, the
        // fader would show and play the old value for a moment and snap back.
        if let Some(v) = v.filter(|_| rec.is_none()) {
            match kind {
                Kind::Volume => mixer::write_volumes(&self.doc, &std::iter::once((key.clone(), v)).chain(others).collect::<Vec<_>>(), cx),
                Kind::Pan => mixer::write_pan(&self.doc, key.trim_start_matches("pan:"), v, cx),
                Kind::Send => {
                    let rest = key.trim_start_matches("send:");
                    if let Some((t, r)) = rest.split_once(':') {
                        let pre = self.song(cx).tracks.iter().find(|x| x.id == t).and_then(|x| x.sends.get(r)).is_some_and(|s| s.1);
                        mixer::write_send(&self.doc, t, r, v, pre, cx);
                    }
                }
            }
        }
        self.mix.update(cx, |m, cx| { if !hold { m.set_live(&key, None, cx); } for (x, _) in &with { m.set_live(x, None, cx); } });
    }

    /// The window went behind or a release never came mid-drag (#936): a fader, pan, send or Cue keeps where the
    /// pointer left it; clips, grip and widths go back as on Esc.
    fn end_drag(&mut self, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Value { key, kind, with, .. }) => {
                self.drop = None;
                crate::info::drag(cx, "");
                self.finish_value(key, kind, with, cx);
                mixer::flush_auto(&self.mix, &self.doc, cx);
                cx.notify();
            }
            Some(Drag::Cue { .. }) => {
                self.drop = None;
                crate::info::drag(cx, "");
                let db = self.mix.read(cx).cue_db;
                self.mix.update(cx, |m, cx| m.set_cue_db(db, true, cx));
                cx.notify();
            }
            other => {
                self.drag = other;
                self.cancel_drag(cx);
            }
        }
    }

    /// Tab while dragging a clip from a slot (Live): the drag ends here and the clip goes along to the Arrangement.
    pub fn take_clip_drag(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if !matches!(self.drag, Some(Drag::Clip { moved: true, .. })) { return None; }
        let Some(Drag::Clip { id, .. }) = self.drag.take() else { return None };
        self.drop = None;
        cx.notify();
        Some(id)
    }
    /// Arrangement clips carried here with Tab let go on a slot: each goes into the slot of its track's column (the
    /// first track's at the slot let go on, the next tracks' to the right), later clips of one track in the scenes
    /// below. Live replaces what was in the slot. One undo step.
    fn drop_carried(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let Some(super::panels::state::Carry::Arrangement(ids)) = self.doc.update(cx, |d, _| d.carry.take()) else { return false };
        let (song, cols) = (self.song(cx), self.cols(cx));
        let Some((c0, s0)) = (match self.hit_at(x, y).map(|i| i.hit) { Some(Hit::Slot(c, s)) => Some((c, s)), Some(Hit::Fill(c)) => Some((c, None)), _ => None }) else { return true };
        // The carried clips by track (in track order) and start.
        let mut picked: Vec<&project::types::Clip> = song.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| c.as_ref()).collect();
        let order = |t: &str| song.tracks.iter().position(|x| x.id == t).unwrap_or(usize::MAX);
        picked.sort_by(|a, b| order(&a.span.t).cmp(&order(&b.span.t)).then(a.span.s.total_cmp(&b.span.s)));
        let mut tracks: Vec<&str> = picked.iter().map(|c| c.span.t.as_str()).collect();
        tracks.dedup();
        let plan: Vec<(String, String, usize)> = picked.iter().enumerate().filter_map(|(i, c)| {
            let col = c0 + tracks.iter().position(|t| *t == c.span.t)?;
            let k = picked[..i].iter().filter(|x| x.span.t == c.span.t).count();
            Some((c.id.clone(), cols.get(col)?.id.clone(), k))
        }).collect();
        let rows = row_ids(&song);
        let first = s0.unwrap_or(rows.len());
        let made = self.doc.update(cx, |d, cx| d.write("Clips to Session", cx, |e| {
            let mut made = 0;
            for (id, track, k) in &plan {
                let midi = e.song().clips.iter().find(|c| c.id == *id).map(|c| c.midi);
                if !midi.is_some_and(|m| e.slot_fits(m, track)) { continue; }
                let target = rows.get(first + k).cloned().unwrap_or_else(|| format!("+row{}", first + k));
                let scene = real_scene(e, &target);
                if e.arrangement_to_slot(id, track, &scene).is_some() { made += 1; }
            }
            made
        }));
        if made < plan.len() { self.info = "A slot takes clips of its track's kind: MIDI on MIDI tracks, audio on audio tracks.".into(); }
        true
    }
    fn mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        { let (x, y) = self.local(ev.position); if self.drop_carried(x, y, cx) { crate::info::drag(cx, ""); cx.notify(); return; } }
        let Some(d) = self.drag.take() else { return };
        let (x, y) = self.local(ev.position);
        self.cursor = self.cursor_at(x, y, ev.modifiers.alt, cx);
        crate::info::drag(cx, "");
        if matches!(d, Drag::Grip { .. }) { crate::prefs::set("sessionMixer", (self.mixer_h as f64).into()); } // per person (daw.sessionMixer)
        if matches!(d, Drag::Width { .. }) { self.save_widths(); }
        match d {
            Drag::Clip { id, moved: true, .. } => {
                let song = self.song(cx);
                let cols = self.cols(cx);
                if let Some((c, s)) = self.drop.take() {
                    let track = cols[c].id.clone();
                    let copy = ev.modifiers.alt;
                    let rows = row_ids(&song);
                    let target = match s { Some(i) => rows.get(i).cloned().unwrap_or_else(|| format!("+row{i}")), None => format!("+row{}", rows.len()) };
                    let fits = song.session.clips.iter().find(|k| k.id == id).is_some_and(|k| song.tracks.iter().chain(song.returns.iter()).any(|t| t.id == track && !t.group && !t.vca && t.midi == k.midi));
                    self.doc.update(cx, |d, cx| d.write(if copy { "Copy Clip" } else { "Move Clip" }, cx, |e| {
                        let fits = e.song().session.clips.iter().find(|k| k.id == id).is_some_and(|k| e.slot_fits(k.midi, &track));
                        if !fits { return None; }
                        let scene = real_scene(e, &target);
                        e.place_slot(&id, &track, &scene, copy)
                    }));
                    if !fits { self.info = "A slot takes clips of its track's kind: MIDI on MIDI tracks, audio on audio tracks.".into(); }
                }
            }
            Drag::Value { key, kind, with, .. } => self.finish_value(key, kind, with, cx),
            Drag::Cue { .. } => { let db = self.mix.read(cx).cue_db; self.mix.update(cx, |m, cx| m.set_cue_db(db, true, cx)); }
            _ => {}
        }
        mixer::flush_auto(&self.mix, &self.doc, cx);
        self.drop = None;
        cx.notify();
    }

    fn scroll_by(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let d = match ev.delta { ScrollDelta::Pixels(p) => p, ScrollDelta::Lines(l) => point(px(l.x * 40.0), px(l.y * 40.0)) };
        let (mut dx, mut dy) = (f32::from(d.x), f32::from(d.y));
        if ev.modifiers.shift { std::mem::swap(&mut dx, &mut dy); }
        // Over a strip's sends box: the wheel scrolls its rows (every strip's together), when it holds more than it shows.
        let (x, y) = self.local(ev.position);
        if let Some(Item { hit: Hit::Strip(c, compact), r, .. }) = self.hit_at(x, y) {
            let returns = self.song(cx).returns.len();
            let cols = self.cols(cx);
            let over = strip_parts(r, &paint::spec(c.and_then(|c| cols.get(c)), returns, compact, self.sends_scroll)).into_iter()
                .any(|(b, p)| matches!(p, Part::Sends | Part::Send(_) | Part::SendPre(_)) && b.contains(x, y));
            let max = sends_max_scroll(r.h, returns);
            if over && max > 0 {
                self.sends_acc -= dy;
                while self.sends_acc >= SEND_ROW { self.sends_acc -= SEND_ROW; self.sends_scroll = (self.sends_scroll + 1).min(max); }
                while self.sends_acc <= -SEND_ROW { self.sends_acc += SEND_ROW; self.sends_scroll = self.sends_scroll.saturating_sub(1); }
                cx.notify();
                return;
            }
        }
        let max = self.placed.borrow().0.max_scroll;
        self.scroll.0 = (self.scroll.0 - dx).clamp(0.0, max.0);
        self.scroll.1 = (self.scroll.1 - dy).clamp(0.0, max.1);
        cx.notify();
    }

    // ---------- keys (sessionActions.ts sessionKey) ----------

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming.is_some() { return; } // the text field has the keyboard
        let m = ev.keystroke.modifiers;
        if (m.platform || m.control) && !m.shift && !m.alt && ev.keystroke.key == "r" {
            self.rename_focused(window, cx);
            cx.stop_propagation();
            return;
        }
        if (m.platform || m.control) && !m.alt && ev.keystroke.key == "g" {
            if m.shift { self.ungroup_selected(cx) } else { self.group_selected(cx) }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if m.platform || m.control || m.alt { return; }
        let song = self.song(cx);
        let cols = self.cols(cx);
        let scenes = row_ids(&song);
        let mut keys: Vec<String> = cols.iter().filter(|c| c.holds_clips).map(|c| c.id.clone()).collect();
        keys.push("main".into());
        let at = self.slot.clone().or_else(|| scenes.first().map(|s| (keys[0].clone(), s.clone())));
        let go = |this: &mut Self, dc: i32, dr: i32| {
            let Some((t, s)) = &at else { return };
            if scenes.is_empty() { return; }
            let c = (keys.iter().position(|k| k == t).unwrap_or(0) as i32 + dc).clamp(0, keys.len() as i32 - 1) as usize;
            let r = (scenes.iter().position(|k| k == s).unwrap_or(0) as i32 + dr).clamp(0, scenes.len() as i32 - 1) as usize;
            let (t, s) = (keys[c].clone(), scenes[r].clone());
            this.sel = song.session.slots.get(&format!("{t}/{s}")).cloned().into_iter().collect();
            this.slot = Some((t, s));
        };
        match ev.keystroke.key.as_str() {
            "left" => go(self, -1, 0),
            "right" => go(self, 1, 0),
            "up" => go(self, 0, -1),
            "down" => go(self, 0, 1),
            "escape" if self.menu.is_some() => { self.menu = None; }
            "escape" => { self.sel.clear(); self.slot = None; }
            "enter" => {
                let Some((t, s)) = at else { return };
                if placeholder_row(&s).is_some() { self.slot = Some((t, s)); }
                else if t == "main" { self.mix.update(cx, |mx, cx| mx.launch_scene(&song, &s, cx)); }
                else { self.mix.update(cx, |mx, cx| mx.launch(&song, &t, &s, cx)); }
            }
            "delete" | "backspace" => {
                if !self.sel.is_empty() {
                    let ids = std::mem::take(&mut self.sel);
                    self.doc.update(cx, |d, cx| d.write(if ids.len() == 1 { "Delete Clip" } else { "Delete Clips" }, cx, |e| e.delete_slot_clips(&ids, true)));
                } else if let Some((t, s)) = &self.slot {
                    if t == "main" && placeholder_row(s).is_none() {
                        let s = s.clone();
                        self.slot = None;
                        self.doc.update(cx, |d, cx| d.write("Delete Scene", cx, |e| e.delete_scenes(&[s])));
                    }
                }
            }
            _ => return,
        }
        self.open_selected(cx);
        cx.notify();
    }

    /// The selected clip goes to the Detail View (Live: in Session View it shows the selected slot's clip); an empty
    /// slot or none shows the track.
    fn open_selected(&mut self, cx: &mut Context<Self>) {
        let id = (self.sel.len() == 1).then(|| self.sel[0].clone());
        self.doc.update(cx, |d, cx| d.select_slot_clip(id, cx));
    }

    /// Insert MIDI Clip in a slot (Live's double-click on an empty MIDI slot, Cmd+Shift+M): an empty one-bar MIDI clip,
    /// selected and open in the piano roll.
    pub fn insert_midi_clip(&mut self, track: &str, scene: &str, cx: &mut Context<Self>) {
        if !self.editable(cx) { return; }
        let song = self.song(cx);
        if !song.tracks.iter().any(|x| x.id == track && x.midi && !x.group && !x.vca) {
            self.info = "A MIDI clip goes in a MIDI track's slot.".into(); cx.notify(); return;
        }
        let bar = project::tempo::ticks_per_bar(song.sig.0, song.sig.1);
        let (t, sc) = (track.to_string(), scene.to_string());
        let (sc, id) = self.doc.update(cx, |d, cx| d.write("Insert MIDI Clip", cx, move |e| {
            let sc = real_scene(e, &sc);
            let id = e.add_slot_midi(&t, &sc, bar, "MIDI", &[], None, true);
            (sc, id)
        }));
        let Some(id) = id else { self.info = "A MIDI clip goes in a MIDI track's slot.".into(); cx.notify(); return };
        self.slot = Some((track.to_string(), sc));
        self.sel = vec![id];
        self.open_selected(cx);
        self.info = "Insert MIDI Clip".into();
        cx.emit(SessionEvent::ShowClip);
        cx.notify();
    }
    /// Cmd+Shift+M in Session View: a MIDI clip in the selected slot when it's an empty one on a MIDI track.
    fn insert_midi_here(&mut self, cx: &mut Context<Self>) {
        let song = self.song(cx);
        let Some((t, sc)) = self.slot.clone() else { self.info = "Select an empty slot on a MIDI track first.".into(); cx.notify(); return };
        let midi = self.cols(cx).iter().any(|c| c.id == t && c.midi && c.holds_clips);
        if !midi || song.session.slots.contains_key(&format!("{t}/{sc}")) { self.info = "Select an empty slot on a MIDI track first.".into(); cx.notify(); return; }
        self.insert_midi_clip(&t, &sc, cx);
    }
}

impl SessionView {
    /// The accessible controls of the last painted frame (for VoiceOver and tests).
    pub fn a11y_spots(&self, cx: &gpui::App) -> Vec<(crate::kit::access::Spot, access::Act)> { access::spots(&self.frame(cx), &self.placed.borrow().0) }
    /// The controls in view as invisible named elements over the painted ones (`access::spots`), with the actions the
    /// painted controls have: a click, and for sliders VoiceOver's up and down and the arrow keys (Shift finer).
    fn a11y_elements(&self, frame: &Frame, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        use crate::kit::access as ax;
        let layout = self.placed.borrow().0.clone();
        access::spots(frame, &layout).into_iter().map(|(spot, act)| {
            let me = cx.entity().downgrade();
            let el = spot.element();
            let (x, y) = (spot.r.0 + 2.0, spot.r.1 + 2.0);
            let el = match act {
                access::Act::Strip { c, compact, strip, part, b } if matches!(part, Part::Volume | Part::Pan | Part::Send(_)) => {
                    let (m2, p2) = (me.clone(), part.clone());
                    let _ = (compact, strip, b);
                    crate::panels::state::held_steps(ax::on_step(el, move |n, _, cx| { m2.update(cx, |v, cx| v.step(c, &p2, n, false, cx)).ok(); }), Some(self.doc.downgrade()))
                        .on_key_down(move |ev, _, cx| {
                            if let Some((n, fine)) = ax::nudge(ev) { cx.stop_propagation(); me.update(cx, |v, cx| v.step(c, &part, n, fine, cx)).ok(); }
                        })
                }
                access::Act::Strip { c, compact, strip, part, b } => {
                    if matches!(part, Part::Fader) { el } else {
                        ax::on_click(el, move |_, cx| { me.update(cx, |v, cx| { let (song, cols) = (v.song(cx), v.cols(cx)); v.strip_down(&song, &cols, c, compact, strip, b.x + 2.0, b.y + 2.0, Modifiers::default(), false, cx); cx.notify(); }).ok(); })
                    }
                }
                access::Act::Head(c) => ax::on_click(el, move |_, cx| { me.update(cx, |v, cx| { let (song, cols) = (v.song(cx), v.cols(cx)); v.head_down(&song, &cols, c, Modifiers::default(), cx); cx.notify(); }).ok(); }),
                access::Act::Slot(c, si) => ax::on_click(el, move |_, cx| { me.update(cx, |v, cx| {
                    let (song, cols) = (v.song(cx), v.cols(cx));
                    // The launch triangle's corner: a click on a slot with a clip launches it.
                    let r = R::new(x - 2.0, y - 2.0, COL, SLOT_H);
                    v.slot_down(&song, &cols, c, Some(si), r, x, y, Modifiers::default(), cx);
                    cx.notify();
                }).ok(); }),
                access::Act::Scene(i) => ax::on_click(el, move |_, cx| { me.update(cx, |v, cx| {
                    let song = v.song(cx);
                    let rows = row_ids(&song);
                    let Some(sc) = rows.get(i).cloned() else { return };
                    v.slot = Some(("main".into(), sc.clone()));
                    if placeholder_row(&sc).is_none() {
                        v.mix.update(cx, |mx, cx| mx.launch_scene(&song, &sc, cx));
                        v.info = format!("Scene {} launched.", i + 1);
                    }
                    cx.notify();
                }).ok(); }),
                access::Act::Stop(c) => ax::on_click(el, move |_, cx| { me.update(cx, |v, cx| {
                    let (song, cols) = (v.song(cx), v.cols(cx));
                    if let Some(k) = cols.get(c) { let t = k.id.clone(); v.mix.update(cx, |mx, cx| mx.stop_track(&song, &t, cx)); }
                }).ok(); }),
                access::Act::StopAll => ax::on_click(el, move |_, cx| { me.update(cx, |v, cx| { let song = v.song(cx); v.mix.update(cx, |mx, cx| mx.stop_all(&song, cx)); }).ok(); }),
            };
            el.into_any_element()
        }).collect()
    }
    /// A key or VoiceOver's up and down on a strip's volume, pan or send: one step (Shift finer), one Undo step;
    /// the volume moves the selection's and the mix group's faders by the same dB, as a drag does.
    pub fn step(&mut self, c: Option<usize>, part: &Part, n: crate::kit::access::Nudge, fine: bool, cx: &mut Context<Self>) {
        use crate::kit::access::Nudge;
        let (song, cols) = (self.song(cx), self.cols(cx));
        let id = c.and_then(|c| cols.get(c)).map_or(mixer::MAIN_ID.to_string(), |k| k.id.clone());
        let up = matches!(n, Nudge::Up | Nudge::PageUp);
        let times = if matches!(n, Nudge::PageUp | Nudge::PageDown) { 10 } else { 1 };
        let reset = n == Nudge::Home;
        let mix = self.mix.read(cx);
        match part {
            Part::Volume => {
                let v0 = mix.volume(&song, &id);
                let v1 = if reset { 0.0 } else { (0..times).fold(v0, |v, _| notch(false, v, up, fine)) };
                let ids = if c.is_some() { mixer::targets(&song, &id, &self.doc.read(cx).selected_tracks(), true) } else { vec![id.clone()] };
                let moves: Vec<(String, f64)> = ids.into_iter().map(|x| { let w = if x == id { v1 } else { mix.volume(&song, &x) + (v1 - v0) }; (x, w) }).collect();
                mixer::write_volumes(&self.doc, &moves, cx);
            }
            Part::Pan => { let p = if reset { 0.0 } else { (0..times).fold(mix.pan(&song, &id), |v, _| notch(true, v, up, fine)) }; mixer::write_pan(&self.doc, &id, p, cx); }
            Part::Send(i) => {
                let Some(ret) = song.returns.get(*i).map(|r| r.id.clone()) else { return };
                let (db, pre) = mix.send(&song, &id, &ret);
                let k = if reset { 0.0 } else { knob::key_step(send_to_knob(db) as f32, n, fine, 0) };
                mixer::write_send(&self.doc, &id, &ret, knob_to_send(k as f64), pre, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

impl Render for SessionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.info != self.said {
            self.said = self.info.clone();
            if !self.said.is_empty() { cx.emit(SessionEvent::Said(self.said.clone())); }
        }
        let frame = Rc::new(self.frame(cx));
        let cols: Vec<Col> = frame.cols.iter().map(|c| Col { id: c.id.clone(), ret: c.ret, holds_clips: c.holds_clips, w: self.width_of(&c.id) }).collect();
        let main_w = self.width_of("main");
        let scenes = frame.scenes.len();
        let add_return = self.song(cx).returns.len() < 4;
        let (scroll, mixer_h) = (self.scroll, self.mixer_h);
        let placed = self.placed.clone();
        // Blink and progress while anything plays or waits.
        if self.mix.read(cx).launcher.playing() || !frame.washes.is_empty() { window.request_animation_frame(); }
        if std::mem::take(&mut self.refocus) { window.focus(&self.focus, cx); }
        // A new name field takes the keyboard once it is in the tree, with its text selected (Live).
        if let Some((_, _, f)) = &self.naming {
            let h = gpui::Focusable::focus_handle(f.read(cx), cx);
            if !h.is_focused(window) && !self.typed {
                self.typed = true;
                window.focus(&h, cx);
                let f = f.clone();
                window.defer(cx, move |window, cx| { let _ = f; window.dispatch_action(Box::new(field::SelectAll), cx); });
            }
        }
        let naming = self.naming.as_ref().map(|(_, r, f)| {
            let o = self.placed.borrow().1;
            let _ = o;
            div().absolute().left(px(r.x)).top(px(r.y)).w(px(r.w)).h(px(r.h)).occlude().child(f.clone())
        });
        let menu = self.menu.clone().map(|m| {
            let items = self.io_items(&m, cx);
            let this = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |v, cx| { v.menu = None; cx.notify(); }); };
            deferred(anchored().position(point(px(m.at.0), px(m.at.1))).child(
                div().occlude().child(Menu::new(match m.what { Pop::Input(_) => "session-input", Pop::Output(_) => "session-output", Pop::Scene(_) => "session-scene", Pop::Clip(_) => "session-clip", Pop::Slot(..) => "session-slot", Pop::Track(_) => "session-track" }, items).min_w(m.w).on_close(close)),
            ))
        });
        // VoiceOver's elements come from the layout the last frame painted: the first frame asks for a second.
        if self.placed.borrow().0.items.is_empty() { cx.notify(); }
        let a11y = self.a11y_elements(&frame, cx);
        div()
            .id("session-view")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            // The pointer left the view: its words leave the info bar.
            .on_hover(cx.listener(|this, over: &bool, _, cx| if !*over && !this.hover.is_empty() {
                if cx.global::<crate::info::Info>().text() == this.hover { crate::info::dom(cx, ""); }
                this.hover.clear();
            }))
            .bg(theme::c(theme::PAGE))
            .text_color(theme::c(theme::FG))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key(ev, window, cx)))
            .on_action(cx.listener(|this, _: &crate::commands::InsertMidiClip, _, cx| this.insert_midi_here(cx)))
            .cursor(self.cursor)
            // GPUI runs later listeners first: this one runs after the press, so a drag's cursor shows at once.
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                let (x, y) = this.local(ev.position);
                let c = this.cursor_at(x, y, ev.modifiers.alt, cx);
                if c != this.cursor { this.cursor = c; cx.notify(); }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_down))
            .on_modifiers_changed(cx.listener(|this, ev: &gpui::ModifiersChangedEvent, _, cx| {
                let Some((x, y)) = this.ptr else { return };
                let c = this.cursor_at(x, y, ev.modifiers.alt, cx);
                if c != this.cursor { this.cursor = c; cx.notify(); }
            }))
            .on_mouse_move(cx.listener(Self::mouse_move))
            // The strips' painted boxes hover and hold (states audit 5a, kit::hot): repaint when the box under the
            // pointer changes, and on press and release.
            .on_mouse_move(cx.listener(|_, ev: &MouseMoveEvent, _, cx| if crate::kit::hot::moved("session", ev.position) { cx.notify(); }))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, ev: &MouseDownEvent, _, cx| { crate::kit::hot::down(ev.position); cx.notify(); }))
            .on_mouse_up(MouseButton::Left, cx.listener(|_, _: &MouseUpEvent, _, cx| { crate::kit::hot::up(); cx.notify(); }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|_, _: &MouseUpEvent, _, cx| { crate::kit::hot::up(); cx.notify(); }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            // A drag let go outside the view ends there too: else it stayed and the next press's release wrote it,
            // after (and so undone before) that press's own edit (monkey 2026-12-04).
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_drag_move::<ExternalPaths>(cx.listener(Self::files_over))
            .on_drop(cx.listener(Self::files_dropped))
            .on_drop(cx.listener(|this, d: &crate::panels::devices::PluginDrag, window, cx| this.plugin_dropped(d, window, cx)))
            .on_drop(cx.listener(|this, d: &crate::panels::devices::FxDrag, window, cx| { let alt = window.modifiers().alt; this.card_dropped(d, alt, window, cx) }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.scroll_by(ev, cx)))
            .child(
                canvas(
                    move |b: Bounds<Pixels>, _, _| {
                        let l = layout(&Input { w: f32::from(b.size.width), h: f32::from(b.size.height), cols: &cols, scenes, add_return, scroll, mixer_h, main_w });
                        *placed.borrow_mut() = (l, (f32::from(b.origin.x), f32::from(b.origin.y)));
                    },
                    {
                        let placed = self.placed.clone();
                        move |b, _, window, cx| {
                            let l = placed.borrow().0.clone();
                            paint::paint(&frame, &l, b, window, cx);
                        }
                    },
                )
                .size_full(),
            )
            .children(a11y)
            .children(naming)
            .children(menu)
    }
}

impl EventEmitter<SessionEvent> for SessionView {}

impl SessionView {
    /// The cursor (Live's): faders, knobs and sends drag up or down, the mixer's top edge sizes it, a clip moves
    /// (Option copies), buttons and slots press; a drag keeps its own cursor wherever the pointer goes.
    fn cursor_at(&self, x: f32, y: f32, alt: bool, cx: &gpui::App) -> gpui::CursorStyle {
        use gpui::CursorStyle as C;
        match &self.drag {
            Some(Drag::Value { .. }) | Some(Drag::Cue { .. }) => return C::ResizeUpDown,
            Some(Drag::Grip { .. }) => return C::ResizeRow,
            Some(Drag::Width { .. }) => return C::ResizeLeftRight,
            Some(Drag::Clip { moved: true, .. }) => return if alt { C::DragCopy } else { C::ClosedHand },
            _ => {}
        }
        let Some(it) = self.hit_at(x, y) else { return C::Arrow };
        match it.hit {
            Hit::Grip => C::ResizeRow,
            Hit::Width(_) => C::ResizeLeftRight,
            Hit::Strip(c, compact) => {
                let cols = self.cols(cx);
                let col = c.and_then(|c| cols.get(c));
                let parts = strip_parts(it.r, &paint::spec(col, self.song(cx).returns.len(), compact, self.sends_scroll));
                match parts.into_iter().find(|(b, _)| b.contains(x, y)).map(|(_, p)| p) {
                    Some(Part::Volume | Part::Pan | Part::Send(_) | Part::Fader) => C::ResizeUpDown,
                    _ => C::Arrow,
                }
            }
            _ => C::Arrow,
        }
    }
}
