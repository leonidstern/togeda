//! GPUI viewer and editor (M2b, M3b): opens a project folder or .togeda with the `project` crate's reader, draws its
//! timeline, hands it to the Togeda app (media, ESN1 snapshot) and plays it there. Space plays and stops, a click on the
//! ruler moves the playhead. Editing (edit.rs, through `project::edit::Editor`): click selects (Shift adds), the name bar
//! drags clips (snap to grid, Cmd frees it, across tracks, Option copies), edges trim, S splits at the playhead, Delete
//! removes, Cmd+Z / Cmd+Shift+Z undo and redo; every edit resends the snapshot and saves the .togeda.
//! A real project opens in the shell: the browser panel on the left, the timeline with the device chain under it, and
//! Comments or History on the right (panels/, PANELS.md). They share one `Entity<Doc>`: one undo history, one
//! selection; every write ends in `DocEvent::Changed`, which is where the timeline resends the snapshot and saves.
//! Tab swaps the timeline for the Session View (clip launcher and mixer: session_view/, mixer/); this person's solo and
//! launches (`Mix`) go into every snapshot sent.
//! Usage: gpui-timeline [project folder | file.togeda | synthetic:TxC] [--app-data DIR] [--no-app] [--play]
//!                      [--seconds N] [--media DIR]
//!        gpui-timeline --check <project> [--app-data DIR] [--seconds N]   (no window: connect, play, print)
//!        gpui-timeline --bench <file.togeda | synthetic:100x50> [--media DIR]
mod bench;
mod draw;
mod rss;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, Subscription, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ScrollDelta, ScrollEvent, Window, WindowBounds, WindowOptions, canvas, div, point, prelude::*, px, size,
};
use gpui_platform::application;
use gpui_timeline::edit::{self, DragSpec, EditDoc, Hit, Plan, Zone};
use gpui_timeline::kit::{self, theme};
use gpui_timeline::lanes::{self, Lanes};
use gpui_timeline::panels::side::Kind as SideKind;
use gpui_timeline::panels::{BrowserPanel, DevicePanel, Doc, DocEvent, Library, SidePanel};
use gpui_timeline::mixer::{self, Mix, MixEvent, playback};
use gpui_timeline::session::{self, Live, Opened};
use gpui_timeline::roll::{self, RollView};
use gpui_timeline::session_view::SessionView;
use project::{Peaks, Project};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

pub static LAUNCH: OnceLock<Instant> = OnceLock::new();

pub const TOOLBAR_H: f32 = theme::H_TOOLBAR; // --spacing-toolbar
pub const RULER_H: f32 = theme::H_RULER; // --spacing-ruler: as tall as the bars level with it
pub const TRACK_H: f32 = theme::H_TRACK; // --spacing-track
pub const HEADER_W: f32 = theme::W_HEADER; // the web's track headers
pub const BEATS_PER_BAR: f64 = 4.0;
pub const ZOOM_NOTCH: f64 = 1.28; // Leo: 1.28x per wheel notch
pub const MIN_PPB: f64 = 0.05;
pub const MAX_PPB: f64 = 400.0;

/// Everything the painter needs, shared cheaply with the canvas closure.
pub struct Data {
    pub project: Project,
    /// Waveform summaries by file hash; the app's answers arrive after the window is up.
    pub peaks: Arc<Mutex<HashMap<String, Peaks>>>,
    /// Where a clip's audio starts inside its file, in beats (the full reader's `span.o`).
    pub offsets: HashMap<String, f64>,
    /// A made-up project: files without peaks draw a made-up waveform (a real project draws a flat line).
    pub synth: bool,
    /// Longest clip per track, so a visible-range search can start from a binary search.
    pub max_len: Vec<f64>,
    pub end_beats: f64,
}

/// What the painter adds over the project: the selection and where a drag would drop.
#[derive(Default, Clone)]
pub struct Overlay {
    pub sel: HashSet<String>,
    /// (track row, start, length) in beats.
    pub ghosts: Vec<(usize, f64, f64)>,
    /// Each track's volume (dB) and pan as this person hears them now (a held knob included), for the header knobs.
    pub mix: HashMap<String, (f64, f64)>,
    /// The automation lanes in view (lanes/).
    pub lanes: lanes::Frame,
}

/// A volume or pan knob held on a track header: the track, which knob, its value (0..1) and the pointer's y at the start.
#[derive(Clone)]
struct KnobDrag { id: String, pan: bool, v0: f32, y0: f32, moved: bool }

/// A pointer drag on a clip: where it began and where it is.
struct Drag {
    hit: Hit,
    start: (f32, f32),
    cur: (f32, f32),
    copy: bool,
    snap: bool,
    moved: bool,
    grab_start: f64,
    grab_len: f64,
    ids: Vec<String>,
}

#[derive(Clone, Copy)]
pub struct View {
    pub x_beats: f64,
    pub y_px: f32,
    pub ppb: f64,
    pub playhead: f64,
}

/// What the app thread tells the window.
#[derive(Default)]
struct Shared {
    live: Mutex<Option<Arc<Live>>>,
    status: Mutex<String>,
    sig: Mutex<(u32, u32)>,
}

struct Timeline {
    data: Arc<Data>,
    shared: Arc<Shared>,
    focus: FocusHandle,
    /// Where Play starts (and where the playhead stands while stopped), in beats.
    stopped_at: f64,
    want_playing: bool,
    view: View,
    bench: Option<bench::Bench>,
    quit_at: Option<Instant>,
    autoplay: bool,
    /// The project being edited (None for a made-up one), shared with the panels; its selection and the drag in progress.
    doc: Option<Entity<Doc>>,
    sel: Vec<String>,
    drag: Option<Drag>,
    /// Where the canvas was last painted (x, y, width, height in window px): the panels around it move it.
    area: Rc<Cell<(f32, f32, f32, f32)>>,
    _subs: Vec<Subscription>,
    /// This person's mix (solo, launches, meters) and what of it goes into the snapshot.
    mix: Entity<Mix>,
    patch: playback::Patch,
    knob: Option<KnobDrag>,
    /// Automation lanes drawn over the clips: pointer, keys and the header picker (lanes/).
    lanes: Entity<Lanes>,
}

impl Timeline {
    /// Runs `f` on the lanes with the timeline's view of now (lanes/).
    fn lane_call<R>(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Lanes, &lanes::Env, &Entity<Doc>, &mut Context<Lanes>) -> R) -> Option<R> {
        let doc = self.doc.clone()?;
        let song = doc.read(cx).song.clone();
        let (ox, oy, _, _) = self.area.get();
        let env = lanes::Env { tl: &self.data.project, song: &song, geo: lanes::Geo::new(self.view.x_beats, self.view.y_px, self.view.ppb, TRACK_H), header_w: HEADER_W, ruler_h: RULER_H, origin: (ox, oy) };
        Some(self.lanes.update(cx, |l, lcx| f(l, &env, &doc, lcx)))
    }
    fn lane_mods(m: &gpui::Modifiers) -> lanes::Mods { lanes::Mods { shift: m.shift, alt: m.alt, cmd: m.platform } }
    /// A press on a track header: the volume or pan knob starts a drag (double-click resets it, one Undo step).
    fn header_down(&mut self, x: f32, y: f32, dbl: bool, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let row = ((y - RULER_H + self.view.y_px) / TRACK_H).floor();
        let Some(t) = (row >= 0.0).then(|| self.data.project.tracks.get(row as usize)).flatten() else { return false };
        let top = RULER_H + row * TRACK_H - self.view.y_px;
        let (vol, pan) = draw::header_knobs(0.0, top);
        let inside = |r: (f32, f32, f32, f32)| x >= r.0 && x < r.0 + r.2 + 40.0 && y >= r.1 && y < r.1 + r.3;
        let is_pan = if inside(pan) { true } else if inside(vol) { false } else { return false };
        let song = doc.read(cx).song.clone();
        if dbl {
            if is_pan { mixer::write_pan(&doc, &t.id, 0.0, cx) } else { mixer::write_volume(&doc, &t.id, 0.0, cx) }
            return true;
        }
        let m = self.mix.read(cx);
        let v0 = if is_pan { (m.pan(&song, &t.id) + 1.0) / 2.0 } else { mixer::values::db_to_pos(m.volume(&song, &t.id)) } as f32;
        self.knob = Some(KnobDrag { id: t.id.clone(), pan: is_pan, v0, y0: y, moved: false });
        true
    }
    fn knob_key(k: &KnobDrag) -> String { if k.pan { format!("pan:{}", k.id) } else { k.id.clone() } }
    fn knob_value(k: &KnobDrag, y: f32, fine: bool) -> f64 {
        let v = gpui_timeline::kit::knob::drag(k.v0, k.y0 - y, fine) as f64;
        if k.pan { v * 2.0 - 1.0 } else { mixer::values::pos_to_db(v) }
    }
    fn knob_move(&mut self, y: f32, fine: bool, cx: &mut Context<Self>) {
        let Some(k) = self.knob.as_mut() else { return };
        k.moved = true;
        let k = k.clone();
        let v = Self::knob_value(&k, y, fine);
        self.mix.update(cx, |m, cx| m.set_live(&Self::knob_key(&k), Some(v), cx));
    }
    /// Release: the held value is written (one Undo step) and the live value goes.
    fn knob_up(&mut self, cx: &mut Context<Self>) {
        let (Some(k), Some(doc)) = (self.knob.take(), self.doc.clone()) else { return };
        let key = Self::knob_key(&k);
        let v = self.mix.read(cx).live.get(&key).copied();
        if let Some(v) = v.filter(|_| k.moved) {
            if k.pan { mixer::write_pan(&doc, &k.id, v, cx) } else { mixer::write_volume(&doc, &k.id, v, cx) }
        }
        self.mix.update(cx, |m, cx| m.set_live(&key, None, cx));
    }
    fn live(&self) -> Option<Arc<Live>> {
        self.shared.live.lock().unwrap().clone()
    }
    /// Space: play from where the playhead stands, or stop where it is.
    fn toggle_play(&mut self) {
        let Some(l) = self.live() else { return };
        if self.want_playing {
            let _ = l.stop();
            self.stopped_at = l.beat_of_frame(l.transport().pos);
            self.want_playing = false;
        } else {
            let sig = *self.shared.sig.lock().unwrap();
            if l.play_from(self.stopped_at, sig).is_ok() {
                self.want_playing = true;
            }
        }
    }
    fn relocate(&mut self, beat: f64) {
        self.stopped_at = beat;
        self.view.playhead = beat;
        if let (true, Some(l)) = (self.want_playing, self.live()) {
            let sig = *self.shared.sig.lock().unwrap();
            let _ = l.play_from(beat, sig);
        }
    }
    fn spec(&self, d: &Drag) -> DragSpec {
        let ppb = self.view.ppb;
        DragSpec {
            zone: d.hit.zone,
            ids: d.ids.clone(),
            grab_id: d.hit.id.clone(),
            grab_start: d.grab_start,
            grab_len: d.grab_len,
            raw_beats: (d.cur.0 - d.start.0) as f64 / ppb,
            raw_tracks: ((d.cur.1 - d.start.1) / TRACK_H).round() as isize,
            step: d.snap.then(|| edit::grid_step(ppb)),
        }
    }
    /// After every change to the doc (the timeline's edits, a panel's, Undo): redraw from the model, send the app the
    /// new snapshot, save the file.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (tl, song, what, saved, hsong, htl) = doc.update(cx, |d, _| {
            let saved = if d.edit.dirty {
                match d.edit.save() {
                    Ok(()) => "saved".to_string(),
                    Err(e) => format!("not saved: {e}"),
                }
            } else {
                "saved".to_string()
            };
            let (hsong, htl) = d.heard();
            (d.edit.timeline(), d.song.clone(), d.last_step.clone().unwrap_or_else(|| "Edit".into()), saved, hsong, htl)
        });
        let have: HashSet<&str> = tl.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.as_str())).collect();
        self.sel.retain(|id| have.contains(id.as_str()));
        let mut note = String::new();
        if let Some(l) = self.shared.live.lock().unwrap().clone() {
            let patch = self.patch.clone();
            match l.resend_with(&hsong, &htl, |i| patch.apply(i)) {
                Ok(n) => note = format!(", snapshot {n} bytes sent"),
                Err(e) => note = format!(", snapshot not sent: {e}"),
            }
        }
        self.data = Arc::new(data_of(tl, session::offsets_of(&song), false, self.data.peaks.clone()));
        *self.shared.status.lock().unwrap() = format!("{what}: {saved}{note}");
        cx.notify();
    }
    /// Solo or launches changed: send the snapshot with this person's mix (nothing is saved: none of it is shared).
    fn on_mix(&mut self, mix: Entity<Mix>, ev: &MixEvent, cx: &mut Context<Self>) {
        if let MixEvent::Live { id } = ev {
            self.live_to_app(&mix, id, cx); // heard from the next block; the doc write on release resends
            return;
        }
        let Some(doc) = self.doc.clone() else { return };
        let (song, tl) = { let d = doc.read(cx); d.heard() };
        self.patch = mix.update(cx, |m, _| playback::Patch::of(m, &song));
        if let Some(l) = self.live() {
            let patch = self.patch.clone();
            if let Err(e) = l.resend_with(&song, &tl, |i| patch.apply(i)) {
                *self.shared.status.lock().unwrap() = format!("Snapshot not sent: {e}");
            }
        }
    }
    /// A fader, pan or send under a held drag, to the app as it moves (engine.ts `live`, bridge `nativeLive`):
    /// keys are a track id or "master" (volume, dB), "pan:<id>" and "send:<id>:<return>" (dB).
    fn live_to_app(&mut self, mix: &Entity<Mix>, key: &str, cx: &mut Context<Self>) {
        let (Some(l), Some(doc)) = (self.live(), self.doc.clone()) else { return };
        let song = doc.read(cx).song.clone();
        let m = mix.read(cx);
        let gain = |db: f64| if db <= -144.0 { 0.0 } else { 10f64.powf(db / 20.0) };
        let index = |id: &str| session::snapshot_track_ids(&song, &self.data.project).iter().position(|t| t == id).map(|i| i as i32);
        let sent = if let Some(id) = key.strip_prefix("pan:") {
            index(id).map(|i| l.live(i, 1, m.pan(&song, id)))
        } else if let Some(rest) = key.strip_prefix("send:") {
            rest.split_once(':').and_then(|(id, ret)| {
                let r = song.returns.iter().position(|x| x.id == ret)? as u32;
                Some(l.live(index(id)?, 2 + r, gain(m.send(&song, id, ret).0)))
            })
        } else if key == mixer::MAIN_ID || song.main.as_ref().is_some_and(|x| x.id == key) {
            Some(l.live(-1, 0, gain(m.volume(&song, key))))
        } else {
            index(key).map(|i| l.live(i, 0, gain(m.volume(&song, key))))
        };
        if let Some(Err(e)) = sent { *self.shared.status.lock().unwrap() = format!("Live mix not sent: {e}"); }
    }
    /// Hands the Mix the app's transport and, with `meters`, its levels (each frame while the Session View shows).
    fn feed_mix(&mut self, meters: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let Some(l) = self.live() else {
            // No app: the playhead stands where the timeline put it (Scene to Arrangement goes there).
            let song = doc.read(cx).song.clone();
            let pos = song.tempo.as_ref().map_or(self.stopped_at * 60.0 / song.bpm.max(1.0) * song.rate, |m| m.frame_at(self.stopped_at * project::PPQ));
            self.mix.update(cx, |m, cx| if m.transport.pos != pos || m.transport.playing {
                m.set_transport(playback::transport(false, pos, song.rate, &song), cx);
            });
            return;
        };
        let song = doc.read(cx).song.clone();
        let t = l.transport();
        let ids: Vec<String> = if meters { session::snapshot_track_ids(&song, &self.data.project) } else { vec![] };
        let peaks = if meters { l.meters.lock().unwrap().clone() } else { vec![] };
        let pairs = l.interface_pairs.load(std::sync::atomic::Ordering::Relaxed);
        self.mix.update(cx, |m, cx| {
            m.interface_pairs = pairs;
            m.set_transport(playback::transport(t.playing, t.pos, l.rate as f64, &song), cx);
            if meters {
                m.set_meters(playback::meters(&ids, &peaks));
            }
        });
    }
    fn undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if doc.update(cx, |d, cx| if redo { d.redo(cx) } else { d.undo(cx) }).is_none() {
            *self.shared.status.lock().unwrap() = format!("Nothing to {}", if redo { "redo" } else { "undo" });
        }
    }
    /// Runs one of the timeline's edits on the shared doc; the doc's Changed event then refreshes and saves.
    fn edit<R>(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut EditDoc) -> R) -> Option<R> {
        let doc = self.doc.clone()?;
        Some(doc.update(cx, |d, cx| {
            d.last_step = Some(name.to_string());
            d.with_edit(cx, f)
        }))
    }
    fn split_at_playhead(&mut self, cx: &mut Context<Self>) {
        let at = if self.want_playing { self.view.playhead } else { self.stopped_at };
        let sel = self.sel.clone();
        if let Some(r) = self.edit("Split", cx, |d| d.split(&sel, at)) {
            if r.is_empty() {
                *self.shared.status.lock().unwrap() = "Split: no clip under the playhead".into();
            }
        }
    }
    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let sel = std::mem::take(&mut self.sel);
        self.edit("Delete", cx, |d| d.delete(&sel));
    }
    /// Scrolls so `beat` shows near the left edge (a section or comment picked in a panel).
    fn show(&mut self, beat: f64) {
        let (_, _, w, _) = self.area.get();
        let right = self.view.x_beats + (w - HEADER_W).max(0.0) as f64 / self.view.ppb;
        if beat < self.view.x_beats || beat > right - 1.0 {
            self.view.x_beats = (beat - 2.0).max(-BEATS_PER_BAR);
        }
    }
    /// `x` and `y` are in the canvas (its top-left corner is 0, 0; the ruler is its top strip).
    fn mouse_down(&mut self, x: f32, y: f32, shift: bool, alt: bool, snap: bool, cx: &mut Context<Self>) {
        let ppb = self.view.ppb;
        let (ax, ay) = (x - HEADER_W, y - RULER_H);
        let hit = edit::hit(&self.data.project, ax, ay, self.view.x_beats, self.view.y_px, ppb, TRACK_H);
        let Some(h) = hit else {
            if !shift {
                self.sel.clear();
            }
            return;
        };
        if shift {
            if let Some(p) = self.sel.iter().position(|i| *i == h.id) {
                self.sel.remove(p);
                return;
            }
            self.sel.push(h.id.clone());
        } else if !self.sel.contains(&h.id) {
            self.sel = vec![h.id.clone()];
        }
        if let Some(doc) = self.doc.clone() {
            let track = self.data.project.tracks[h.track].id.clone();
            doc.update(cx, |d, cx| d.select_track(Some(track), cx));
        }
        let c = &self.data.project.tracks[h.track].clips[h.clip];
        let ids = if matches!(h.zone, Zone::Name) { self.sel.clone() } else { vec![h.id.clone()] };
        self.drag = Some(Drag { grab_start: c.start_beats, grab_len: c.len_beats, hit: h, start: (x, y), cur: (x, y), copy: alt, snap, moved: false, ids });
    }
    fn mouse_move(&mut self, x: f32, y: f32, alt: bool, snap: bool) {
        if let Some(d) = self.drag.as_mut() {
            d.cur = (x, y);
            d.copy = alt;
            d.snap = snap;
            d.moved |= (x - d.start.0).abs() > 3.0 || (y - d.start.1).abs() > 3.0;
        }
    }
    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.drag.take() else { return };
        if !d.moved || matches!(d.hit.zone, Zone::Body) || self.doc.is_none() {
            return;
        }
        let p = edit::plan(&self.data.project, &self.spec(&d));
        match p {
            Plan::Move { dbeats, dtracks } => {
                let name = if d.copy { "Copy" } else { "Move" };
                if let Some(r) = self.edit(name, cx, |e| e.move_clips(&d.ids, dbeats, dtracks, d.copy)) {
                    if d.copy {
                        self.sel = r;
                    }
                }
            }
            Plan::Trim { left, edge } => {
                self.edit("Trim", cx, |e| e.trim(&d.hit.id, left, edge));
            }
        }
    }
    fn overlay(&self, cx: &App) -> Overlay {
        let mut ov = Overlay { sel: self.sel.iter().cloned().collect(), ..Default::default() };
        if let Some(doc) = &self.doc {
            let song = doc.read(cx).song.clone();
            let m = self.mix.read(cx);
            ov.mix = self.data.project.tracks.iter().map(|t| (t.id.clone(), (m.volume(&song, &t.id), m.pan(&song, &t.id)))).collect();
        }
        if let Some(doc) = &self.doc {
            let song = doc.read(cx).song.clone();
            let (ox, oy, _, ah) = self.area.get();
            let env = lanes::Env { tl: &self.data.project, song: &song, geo: lanes::Geo::new(self.view.x_beats, self.view.y_px, self.view.ppb, TRACK_H), header_w: HEADER_W, ruler_h: RULER_H, origin: (ox, oy) };
            let first = (self.view.y_px / TRACK_H).floor().max(0.0) as usize;
            ov.lanes = self.lanes.read(cx).frame(&env, first..first + ((ah / TRACK_H).ceil() as usize + 2));
        }
        if let Some(d) = self.drag.as_ref().filter(|d| d.moved && !matches!(d.hit.zone, Zone::Body)) {
            let spec = self.spec(d);
            let p = edit::plan(&self.data.project, &spec);
            ov.ghosts = edit::ghosts(&self.data.project, &spec, &p);
        }
        ov
    }
    fn total_h(&self) -> f32 {
        self.data.project.tracks.len() as f32 * TRACK_H
    }
    /// `h` is the canvas's height (ruler included).
    fn clamp(&mut self, h: f32) {
        let max_y = (self.total_h() - (h - RULER_H)).max(0.0);
        self.view.y_px = self.view.y_px.clamp(0.0, max_y);
        self.view.x_beats = self.view.x_beats.max(-BEATS_PER_BAR);
        self.view.ppb = self.view.ppb.clamp(MIN_PPB, MAX_PPB);
    }
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vs = window.viewport_size();
        let (vw, vh) = (f32::from(vs.width), f32::from(vs.height));
        // The canvas's size: the window's until it is painted inside the shell.
        let (_, _, aw, ah) = self.area.get();
        let (cw, ch) = if aw > 0.0 { (aw, ah) } else { (vw, vh - TOOLBAR_H) };

        if let Some(b) = self.bench.as_mut() {
            if let Some(v) = b.step(&self.data, vw, vh) {
                self.view = v;
            } else {
                b.finish(&self.data);
                cx.quit();
            }
            self.clamp(ch);
            window.request_animation_frame();
        } else if let Some(q) = self.quit_at {
            if Instant::now() >= q {
                cx.quit();
            }
            window.request_animation_frame();
        }

        let live = self.live();
        let status = self.shared.status.lock().unwrap().clone();
        if live.is_some() {
            self.feed_mix(false, cx);
        }
        if let Some(l) = &live {
            if self.autoplay {
                self.autoplay = false;
                self.toggle_play();
            }
            if self.want_playing {
                self.view.playhead = l.beat_of_frame(l.transport().pos);
                // Follow it: when it leaves the window, page to it.
                let right = self.view.x_beats + (cw - HEADER_W) as f64 / self.view.ppb;
                if self.view.playhead > right - 1.0 || self.view.playhead < self.view.x_beats {
                    self.view.x_beats = self.view.playhead - 2.0;
                }
                window.request_animation_frame();
            } else {
                self.view.playhead = self.stopped_at;
            }
        } else if status.starts_with("Connecting") {
            window.request_animation_frame();
        }

        let data = self.data.clone();
        let ov = self.overlay(cx);
        let view = self.view;
        let name = data.project.name.clone();
        let info = format!(
            "{} BPM   {} tracks   {} clips",
            data.project.bpm,
            data.project.tracks.len(),
            data.project.clip_count()
        );
        let bar = (view.playhead / BEATS_PER_BAR).floor() as i64 + 1;
        let beat = (view.playhead % BEATS_PER_BAR).floor() as i64 + 1;
        let pos = format!("{} {bar}.{beat}", if self.want_playing { "Playing" } else { "Stopped" });
        let level = live.as_ref().map(|l| l.main_peak()).unwrap_or(0.0);
        let meter = format!("{:.0} dB", if level > 0.0 { 20.0 * level.log10() } else { -99.0 });
        let area = self.area.clone();
        let lane_menu = self.doc.as_ref().and_then(|doc| { let song = doc.read(cx).song.clone(); self.lanes.read(cx).menu_element(&self.lanes, doc, &song) });

        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let k = &ev.keystroke;
                let cmd = k.modifiers.platform || k.modifiers.control;
                let m = lanes::Mods { shift: k.modifiers.shift, alt: k.modifiers.alt, cmd };
                if this.lane_call(cx, |l, _, d, lc| l.key(k.key.as_str(), m, d, lc)) == Some(true) {
                    cx.notify();
                    return;
                }
                match k.key.as_str() {
                    "space" => this.toggle_play(),
                    "home" => this.relocate(0.0),
                    "z" if cmd => this.undo(k.modifiers.shift, cx),
                    "s" if cmd => {
                        if let Some(doc) = this.doc.clone() {
                            let r = doc.update(cx, |d, _| d.edit.save());
                            *this.shared.status.lock().unwrap() = match r { Ok(()) => "Saved".into(), Err(e) => format!("Not saved: {e}") };
                        }
                    }
                    "s" => this.split_at_playhead(cx),
                    "delete" | "backspace" => this.delete_selected(cx),
                    _ => return,
                }
                cx.notify();
            }))
            .bg(theme::c(theme::PAGE))
            .text_color(theme::c(theme::FG))
            .font_family(theme::font_family())
            .line_height(gpui::relative(theme::LEADING))
            .text_size(px(theme::T_BASE))
            .child(
                div()
                    .h(px(TOOLBAR_H))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(theme::sp(4.))
                    .px(theme::sp(3.))
                    .bg(theme::c(theme::FILL_2))
                    .border_b_1()
                    .border_color(theme::c(theme::EDGE))
                    .child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(div().text_color(theme::c(theme::FG_2)).child(info))
                    .child(div().font_weight(FontWeight::MEDIUM).child(pos))
                    .child(div().text_color(theme::c(theme::FG_2)).child(meter))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_color(theme::c(theme::FG_2)).child(status))
            )
            .child(
                div()
                    .flex_1()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                            // A click on the ruler moves the playhead (the app plays on from there while playing).
                            let (ox, oy, _, _) = this.area.get();
                            let (x, y) = (f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy);
                            if (0.0..RULER_H).contains(&y) && x >= HEADER_W {
                                let beat = this.view.x_beats + ((x - HEADER_W) as f64) / this.view.ppb;
                                this.relocate(beat.max(0.0));
                            }
                            let lm = Self::lane_mods(&ev.modifiers);
                            if y >= RULER_H && x < HEADER_W && this.lane_call(cx, |l, e, _, lc| l.header_down(e, x, y, lc)) == Some(true) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if y >= RULER_H && x >= HEADER_W && this.lane_call(cx, |l, e, d, lc| l.down(e, d, x, y, lm, ev.click_count, lc)) == Some(true) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if y >= RULER_H && x < HEADER_W && this.header_down(x, y, ev.click_count >= 2, cx) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if y >= RULER_H && x >= HEADER_W {
                                this.mouse_down(x, y, ev.modifiers.shift, ev.modifiers.alt, !ev.modifiers.platform, cx);
                            }
                            window.focus(&this.focus, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        let (ox, oy, _, _) = this.area.get();
                        let (lx, ly, lm) = (f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, Self::lane_mods(&ev.modifiers));
                        if this.lane_call(cx, |l, e, _, _| l.moved(e, lx, ly, lm)) == Some(true) {
                            cx.notify();
                        }
                        if this.knob.is_some() && ev.pressed_button == Some(MouseButton::Left) {
                            let (_, oy, _, _) = this.area.get();
                            this.knob_move(f32::from(ev.position.y) - oy, ev.modifiers.shift, cx);
                            cx.notify();
                        }
                        if this.drag.is_some() {
                            let (ox, oy, _, _) = this.area.get();
                            this.mouse_move(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, ev.modifiers.alt, !ev.modifiers.platform);
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.lane_call(cx, |l, e, d, lc| l.up(e, d, lc));
                        this.knob_up(cx);
                        this.mouse_up(cx);
                        cx.notify();
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.lane_call(cx, |l, e, d, lc| l.up(e, d, lc));
                        this.knob_up(cx);
                        this.mouse_up(cx);
                        cx.notify();
                    }))
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                        let (ox, _, _, ch) = this.area.get();
                        let d = match ev.delta {
                            ScrollDelta::Pixels(p) => p,
                            ScrollDelta::Lines(l) => point(px(l.x * 40.0), px(l.y * 40.0)),
                        };
                        let (dx, dy) = (f32::from(d.x), f32::from(d.y));
                        if ev.modifiers.platform || ev.modifiers.control {
                            // Zoom around the pointer: the beat under it stays put.
                            let mx = (f32::from(ev.position.x) - ox - HEADER_W).max(0.0) as f64;
                            let notches = dy as f64 / 40.0;
                            let at = this.view.x_beats + mx / this.view.ppb;
                            this.view.ppb *= ZOOM_NOTCH.powf(notches);
                            this.view.ppb = this.view.ppb.clamp(MIN_PPB, MAX_PPB);
                            this.view.x_beats = at - mx / this.view.ppb;
                        } else {
                            let (dx, dy) = if ev.modifiers.shift { (dy, dx) } else { (dx, dy) };
                            this.view.x_beats -= dx as f64 / this.view.ppb;
                            this.view.y_px -= dy;
                        }
                        this.clamp(ch);
                        cx.notify();
                    }))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                area.set((f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width), f32::from(bounds.size.height)));
                                draw::paint_all(&data, view, &ov, bounds, window, cx);
                            },
                        )
                        .size_full(),
                    ),
            )
            .children(lane_menu)
    }
}

/// The window: the timeline alone for a made-up project, else the panels around it.
struct Shell {
    timeline: Entity<Timeline>,
    panels: Option<(Entity<BrowserPanel>, Entity<DevicePanel>, Entity<SidePanel>)>,
    /// The Session View (made the first time Tab shows it) and whether it shows in the timeline's place.
    doc: Option<Entity<Doc>>,
    mix: Entity<Mix>,
    session: Option<Entity<SessionView>>,
    in_session: bool,
    /// The piano roll: it takes the device chain's place while a MIDI clip is selected.
    roll: Option<Entity<RollView>>,
}

impl Shell {
    fn new(timeline: Entity<Timeline>, doc: Option<Entity<Doc>>, side: Option<Entity<SidePanel>>, mix: Entity<Mix>, cx: &mut Context<Self>) -> Self {
        let panels = doc.clone().zip(side).map(|(doc, side)| {
            let lib = cx.new(|_| Library { projects: Library::scan_projects(&Library::projects_root()), ..Default::default() });
            let browser = cx.new(|cx| BrowserPanel::new(doc.clone(), lib, cx));
            let devices = cx.new(|cx| DevicePanel::new(doc, cx));
            (browser, devices, side)
        });
        let roll = doc.clone().map(|doc| cx.new(|cx| RollView::new(doc, cx).with_saved_prefs()));
        Shell { timeline, panels, doc, mix, session: None, in_session: false, roll }
    }
    /// Tab: the Session View in the timeline's place, and back.
    fn toggle_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let mix = self.mix.clone();
        let peaks = self.timeline.read(cx).data.peaks.clone();
        let view = self.session.get_or_insert_with(|| cx.new(|cx| { let mut v = SessionView::new(doc, mix, cx); v.set_peaks(peaks); v })).clone();
        self.in_session = !self.in_session;
        let f = if self.in_session { view.read(cx).focus_handle().clone() } else { self.timeline.read(cx).focus.clone() };
        window.focus(&f, cx);
        cx.notify();
    }
    /// Keys while the Session View has the focus that belong to the window (the timeline isn't on the key path then).
    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_session && self.session.as_ref().is_some_and(|v| v.read(cx).typing()) {
            return; // a name is being typed in the Session View
        }
        let k = &ev.keystroke;
        let cmd = k.modifiers.platform || k.modifiers.control;
        match k.key.as_str() {
            "tab" if !cmd && !k.modifiers.alt => self.toggle_session(window, cx),
            _ if !self.in_session && !self.roll.as_ref().is_some_and(|r| r.read(cx).focus_handle().is_focused(window)) => return,
            "space" => self.timeline.update(cx, |t, cx| { t.toggle_play(); cx.notify() }),
            "z" if cmd => {
                let redo = k.modifiers.shift;
                self.timeline.update(cx, |t, cx| t.undo(redo, cx));
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((browser, devices, side)) = self.panels.clone() else {
            return div().size_full().child(self.timeline.clone());
        };
        // The timeline isn't drawn while the Session View shows: feed the mix its transport and meters from here.
        let main: gpui::AnyView = match (&self.session, self.in_session) {
            (Some(v), true) => {
                self.timeline.update(cx, |t, cx| t.feed_mix(true, cx));
                if self.timeline.read(cx).live().is_some() {
                    window.request_animation_frame();
                }
                v.clone().into()
            }
            _ => self.timeline.clone().into(),
        };
        // The detail area: the piano roll for a selected MIDI clip, else the selected track's device chain.
        let clip = self.doc.as_ref().and_then(|d| roll::first_midi_clip(&d.read(cx).song, &self.timeline.read(cx).sel));
        let roll = self.roll.clone().filter(|r| { r.update(cx, |r, cx| r.set_clip(clip.clone(), cx)); clip.is_some() });
        div()
            .size_full()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key(ev, window, cx)))
            .flex()
            .bg(theme::c(theme::PAGE))
            .child(div().w(px(theme::W_BROWSER)).flex_none().h_full().child(browser))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(div().flex_1().min_h_0().child(main))
                    .child(match roll {
                        Some(r) => div().flex_none().h(px(gpui_timeline::panels::devices::HEIGHT)).child(r),
                        None => div().flex_none().child(devices),
                    }),
            )
            .child(div().w(px(theme::W_SIDE)).flex_none().h_full().child(side))
    }
}

fn data_of(project: Project, offsets: HashMap<String, f64>, synth: bool, peaks: Arc<Mutex<HashMap<String, Peaks>>>) -> Data {
    let max_len = project
        .tracks
        .iter()
        .map(|t| t.clips.iter().map(|c| c.len_beats).fold(0.0, f64::max))
        .collect();
    let end_beats = project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(|c| c.start_beats + c.len_beats))
        .fold(16.0, f64::max);
    Data { project, peaks, offsets, synth, max_len, end_beats }
}

/// The project the window shows: a made-up one, or a real one through the full reader. `opened` is kept for the app.
fn load(spec: &str, media: Option<PathBuf>) -> anyhow::Result<(Data, Option<Opened>, Duration, Duration)> {
    let t0 = Instant::now();
    if let Some(dims) = spec.strip_prefix("synthetic:") {
        let (t, c) = dims
            .split_once('x')
            .and_then(|(t, c)| Some((t.parse().ok()?, c.parse().ok()?)))
            .ok_or_else(|| anyhow::anyhow!("synthetic:TRACKSxCLIPS, e.g. synthetic:100x50"))?;
        let project = project::synthetic(t, c);
        let t_open = t0.elapsed();
        let mut peaks = HashMap::new();
        if let Some(root) = media.as_deref() {
            for t in &project.tracks {
                for c in &t.clips {
                    if let Some(h) = &c.hash {
                        if !peaks.contains_key(h) {
                            if let Some(pk) = project::peaks(root, h) {
                                peaks.insert(h.clone(), pk);
                            }
                        }
                    }
                }
            }
        }
        return Ok((data_of(project, HashMap::new(), true, Arc::new(Mutex::new(peaks))), None, t_open, t0.elapsed() - t_open));
    }
    let p = Path::new(spec);
    let opened = session::open(p)?;
    let t_open = t0.elapsed();
    // Peaks from a media folder (a spike's cache) when asked; the app's own arrive after connecting.
    let mut peaks = HashMap::new();
    if let Some(root) = media.as_deref() {
        for t in &opened.tl.tracks {
            for c in &t.clips {
                if let Some(h) = &c.hash {
                    if let Some(pk) = project::peaks(root, h) {
                        peaks.insert(h.clone(), pk);
                    }
                }
            }
        }
    }
    let data = data_of(opened.tl.clone(), opened.offsets.clone(), false, Arc::new(Mutex::new(peaks)));
    Ok((data, Some(opened), t_open, t0.elapsed() - t_open))
}

/// The app thread: connects, keeps the sounds, sends the snapshot; the window picks the result up from `shared`.
fn start_app(opened: Opened, data: Arc<Data>, shared: Arc<Shared>, app_data: PathBuf) {
    *shared.sig.lock().unwrap() = opened.song.sig;
    *shared.status.lock().unwrap() = "Connecting to the Togeda app...".into();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
        rt.block_on(async move {
            match session::connect(&opened, &app_data, 256).await {
                Ok(live) => {
                    let msg = format!("Connected: {} sounds, snapshot {} bytes", live.imported, live.snapshot_bytes);
                    *data.peaks.lock().unwrap() = live.peaks.clone();
                    *shared.live.lock().unwrap() = Some(Arc::new(live));
                    *shared.status.lock().unwrap() = msg;
                }
                Err(e) => *shared.status.lock().unwrap() = format!("No app: {e}"),
            }
            std::future::pending::<()>().await;
        });
    });
}

/// `--check`: no window. Connect, play, print the position and meters, stop. Exit 1 when nothing moved.
fn check(path: &str, app_data: &Path, seconds: f64) -> anyhow::Result<()> {
    let opened = session::open(Path::new(path))?;
    println!("opened {}: {} tracks, {} clips", opened.song.name, opened.tl.tracks.len(), opened.tl.clip_count());
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    rt.block_on(async {
        let live = session::connect(&opened, app_data, 256).await?;
        println!("connected: {} sounds, {} with peaks, snapshot {} bytes, gaps: {}", live.imported, live.peaks.len(), live.snapshot_bytes, live.gaps.len());
        live.play_from(0.0, opened.song.sig)?;
        tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
        let (t, m) = (live.transport(), live.meters.lock().unwrap().clone());
        live.stop()?;
        println!("position {:.2} beats (frame {}), playing {}, peaks {:?}", live.beat_of_frame(t.pos), t.pos, t.playing, m);
        if t.pos <= 0.0 || m.iter().all(|&p| p <= 0.0) {
            anyhow::bail!("nothing moved or nothing sounded");
        }
        anyhow::Ok(())
    })
}

fn main() -> anyhow::Result<()> {
    LAUNCH.set(Instant::now()).ok();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut spec = "synthetic:100x50".to_string();
    let mut bench = false;
    let mut media = None;
    let mut seconds = None;
    let mut app_data = session::default_data_dir();
    let mut no_app = false;
    let mut autoplay = false;
    let mut check_only = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--bench" => {
                bench = true;
                if let Some(s) = it.next() {
                    spec = s.clone();
                }
            }
            "--check" => {
                check_only = true;
                if let Some(s) = it.next() {
                    spec = s.clone();
                }
            }
            "--media" => media = it.next().map(PathBuf::from),
            "--app-data" => app_data = it.next().map(PathBuf::from).unwrap_or(app_data),
            "--no-app" => no_app = true,
            "--play" => autoplay = true,
            "--seconds" => seconds = it.next().and_then(|s| s.parse::<f64>().ok()),
            "-h" | "--help" => {
                println!("gpui-timeline [project folder|file.togeda|synthetic:TxC] [--app-data DIR] [--no-app] [--play] [--seconds N] [--media DIR]\ngpui-timeline --check <project> [--app-data DIR] [--seconds N]\ngpui-timeline --bench <file.togeda|synthetic:TxC> [--media DIR]");
                return Ok(());
            }
            s => spec = s.to_string(),
        }
    }
    if check_only {
        return check(&spec, &app_data, seconds.unwrap_or(1.0));
    }

    let (data, opened, t_open, t_peaks) = load(&spec, media)?;
    // A real project edits: the editor opens the same file (per-user undo, saves back to it).
    let doc = match (&opened, bench) {
        (Some(o), false) => Some(Doc::new(EditDoc::open(&o.path, "gpui")?, "gpui".into())),
        _ => None,
    };
    println!(
        "opened {spec}: {} tracks, {} clips, {} peak files; open {:.0} ms, peaks {:.0} ms",
        data.project.tracks.len(),
        data.project.clip_count(),
        data.peaks.lock().unwrap().len(),
        t_open.as_secs_f64() * 1e3,
        t_peaks.as_secs_f64() * 1e3
    );
    let data = Arc::new(data);
    let shared = Arc::new(Shared::default());
    if let (Some(o), false, false) = (opened, bench, no_app) {
        start_app(o, data.clone(), shared.clone(), app_data);
    } else {
        *shared.status.lock().unwrap() = if bench { String::new() } else { "No app: not connected".into() };
    }

    application().run(move |cx: &mut App| {
        if bench {
            gpui::set_trace_enabled(true);
        }
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx); // ds-ok: window size
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| {
                kit::init(cx);
                let doc = doc.map(|d| cx.new(|_| d));
                if let Some(d) = &doc {
                    gpui_timeline::agents::attach(d, cx, |m| eprintln!("agents: {m}"));
                }
                let mix = cx.new(|_| Mix::new());
                let side = doc.clone().map(|d| cx.new(|cx| SidePanel::new(d, SideKind::Comments, cx)));
                let timeline = cx.new(|cx| {
                    let lanes = cx.new(|_| Lanes::default());
                    let mut subs: Vec<Subscription> = doc
                        .iter()
                        .map(|d| {
                            cx.subscribe(d, |this: &mut Timeline, _, ev: &DocEvent, cx| match ev {
                                DocEvent::Changed => this.refresh(cx),
                                DocEvent::Show { tick } => {
                                    this.show(tick / project::PPQ);
                                    cx.notify();
                                }
                                DocEvent::Selected(_) => {}
                            })
                        })
                        .collect();
                    subs.push(cx.observe(&lanes, |_, _, cx| cx.notify()));
                    Timeline {
                        view: View { x_beats: 0.0, y_px: 0.0, ppb: 12.0, playhead: 0.0 },
                        bench: bench.then(|| bench::Bench::new(spec.clone())),
                        quit_at: seconds.map(|s| Instant::now() + Duration::from_secs_f64(s)),
                        shared,
                        focus: cx.focus_handle(),
                        stopped_at: 0.0,
                        want_playing: false,
                        autoplay,
                        doc: doc.clone(),
                        sel: vec![],
                        drag: None,
                        data,
                        area: Rc::new(Cell::new((0.0, TOOLBAR_H, 0.0, 0.0))),
                        _subs: subs,
                        mix: {
                            cx.subscribe(&mix, Timeline::on_mix).detach();
                            mix.clone()
                        },
                        patch: Default::default(),
                        knob: None,
                        lanes,
                    }
                });
                let focus = timeline.read(cx).focus.clone();
                window.focus(&focus, cx);
                cx.new(|cx| Shell::new(timeline, doc, side, mix, cx))
            },
        )
        .unwrap();
        cx.activate(true);
    });
    Ok(())
}
