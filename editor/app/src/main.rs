//! GPUI viewer and editor (M2b, M3b): opens a project folder or .togeda with the `project` crate's reader, draws its
//! timeline, hands it to the Togeda app (media, ESN1 snapshot) and plays it there. Space plays and stops, a click on the
//! ruler moves the playhead. Editing (edit.rs, through `project::edit::Editor`): click selects (Shift adds), the name bar
//! drags clips (snap to grid, Cmd frees it, across tracks, Option copies), edges trim, S splits at the playhead, Delete
//! removes, Cmd+Z / Cmd+Shift+Z undo and redo; every edit resends the snapshot and saves the .togeda.
//! Tab switches to the Session View (clip launcher and mixer, session_view/ and mixer/): while it shows, the project's
//! `Editor` moves into its `Doc`, so both views keep one Editor and one Undo; its writes save and resend as edits here.
//! Usage: gpui-timeline [project folder | file.togeda | synthetic:TxC] [--app-data DIR] [--no-app] [--play]
//!                      [--seconds N] [--media DIR]
//!        gpui-timeline --check <project> [--app-data DIR] [--seconds N]   (no window: connect, play, print)
//!        gpui-timeline --bench <file.togeda | synthetic:100x50> [--media DIR]
mod bench;
mod draw;
mod rss;

use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ScrollDelta, ScrollEvent, Window, WindowBounds, WindowOptions, canvas, div, point, prelude::*, px, size,
};
use gpui_platform::application;
use gpui_timeline::edit::{self, DragSpec, EditDoc, Hit, Plan, Zone};
use gpui_timeline::mixer::{Mix, MixEvent, playback};
use gpui_timeline::panels::state::{Doc, DocEvent};
use gpui_timeline::session::{self, Live, Opened};
use gpui_timeline::session_view::SessionView;
use project::{Peaks, Project};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

pub static LAUNCH: OnceLock<Instant> = OnceLock::new();

pub const TOOLBAR_H: f32 = 40.0; // --spacing-bar
pub const RULER_H: f32 = 28.0;
pub const TRACK_H: f32 = 64.0; // --spacing-track
pub const HEADER_W: f32 = 184.0;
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
}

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
    /// The project being edited (None for a made-up one), its selection and the drag in progress.
    doc: Option<EditDoc>,
    sel: Vec<String>,
    drag: Option<Drag>,
    /// This person's mix (solo, launches, meters) and, once Tab showed it, the Session View with its `Doc`.
    mix: gpui::Entity<Mix>,
    patch: playback::Patch,
    sv: Option<(gpui::Entity<Doc>, gpui::Entity<SessionView>)>,
    in_session: bool,
}

impl Timeline {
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
    /// After an edit: redraw from the model, send the app the new snapshot, save the file.
    fn refresh(&mut self, what: &str) {
        let Some(doc) = self.doc.as_mut() else { return };
        let tl = doc.timeline();
        let song = doc.song();
        let have: HashSet<&str> = tl.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.as_str())).collect();
        self.sel.retain(|id| have.contains(id.as_str()));
        let mut note = String::new();
        if let Some(l) = self.shared.live.lock().unwrap().clone() {
            let patch = self.patch.clone();
            match l.resend_with(&song, &tl, |i| patch.apply(i)) {
                Ok(n) => note = format!(", snapshot {n} bytes sent"),
                Err(e) => note = format!(", snapshot not sent: {e}"),
            }
        }
        let saved = match doc.save() {
            Ok(()) => "saved".to_string(),
            Err(e) => format!("not saved: {e}"),
        };
        self.data = Arc::new(data_of(tl, session::offsets_of(&song), false, self.data.peaks.clone()));
        *self.shared.status.lock().unwrap() = format!("{what}: {saved}{note}");
    }
    fn undo(&mut self, redo: bool) {
        let Some(doc) = self.doc.as_mut() else { return };
        let name = if redo { doc.redo() } else { doc.undo() };
        match name {
            Some(n) => self.refresh(&format!("{} {n}", if redo { "Redo" } else { "Undo" })),
            None => *self.shared.status.lock().unwrap() = format!("Nothing to {}", if redo { "redo" } else { "undo" }),
        }
    }
    fn split_at_playhead(&mut self) {
        let at = if self.want_playing { self.view.playhead } else { self.stopped_at };
        let sel = self.sel.clone();
        let Some(doc) = self.doc.as_mut() else { return };
        if doc.split(&sel, at).is_empty() {
            *self.shared.status.lock().unwrap() = "Split: no clip under the playhead".into();
        } else {
            self.refresh("Split");
        }
    }
    fn delete_selected(&mut self) {
        let sel = std::mem::take(&mut self.sel);
        let Some(doc) = self.doc.as_mut() else { return };
        if !doc.delete(&sel).is_empty() {
            self.refresh("Delete");
        }
    }
    fn mouse_down(&mut self, x: f32, y: f32, shift: bool, alt: bool, snap: bool) {
        let ppb = self.view.ppb;
        let (ax, ay) = (x - HEADER_W, y - TOOLBAR_H - RULER_H);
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
    fn mouse_up(&mut self) {
        let Some(d) = self.drag.take() else { return };
        if !d.moved || matches!(d.hit.zone, Zone::Body) || self.doc.is_none() {
            return;
        }
        let p = edit::plan(&self.data.project, &self.spec(&d));
        let doc = self.doc.as_mut().unwrap();
        let what = match p {
            Plan::Move { dbeats, dtracks } => {
                let r = doc.move_clips(&d.ids, dbeats, dtracks, d.copy);
                if d.copy {
                    self.sel = r;
                }
                if d.copy { "Copy" } else { "Move" }
            }
            Plan::Trim { left, edge } => {
                if !doc.trim(&d.hit.id, left, edge) {
                    return;
                }
                "Trim"
            }
        };
        self.refresh(what);
    }
    fn overlay(&self) -> Overlay {
        let mut ov = Overlay { sel: self.sel.iter().cloned().collect(), ghosts: vec![] };
        if let Some(d) = self.drag.as_ref().filter(|d| d.moved && !matches!(d.hit.zone, Zone::Body)) {
            let spec = self.spec(d);
            let p = edit::plan(&self.data.project, &spec);
            ov.ghosts = edit::ghosts(&self.data.project, &spec, &p);
        }
        ov
    }
    /// Runs `f` with the Editor back in `self.doc` (it sits in the Session View's `Doc` while that shows).
    fn with_editor<R>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Self, &mut Context<Self>) -> R) -> R {
        let swap = |this: &mut Self, cx: &mut Context<Self>| {
            if let (true, Some((doc, _)), Some(ed)) = (this.in_session, this.sv.as_ref(), this.doc.as_mut()) {
                doc.update(cx, |d, _| std::mem::swap(&mut d.editor, &mut ed.ed));
            }
        };
        swap(self, cx);
        let r = f(self, cx);
        swap(self, cx);
        r
    }
    /// Tab: the Session View in place of the timeline, and back.
    fn toggle_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.doc.as_mut() else {
            *self.shared.status.lock().unwrap() = "Session View needs a project file".into();
            return;
        };
        if self.sv.is_none() {
            let blank = project::edit::Editor::new(loro::LoroDoc::new(), None, "gpui", project::edit::Env::real());
            let doc = cx.new(|_| Doc::new(blank, ed.path.clone(), "gpui".into()));
            cx.subscribe(&doc, |this: &mut Self, _, ev: &DocEvent, cx| {
                if matches!(ev, DocEvent::Changed) && this.in_session {
                    this.with_editor(cx, |this, _| this.refresh("Session View"));
                }
            })
            .detach();
            let mix = self.mix.clone();
            let view = cx.new(|cx| SessionView::new(doc.clone(), mix, cx));
            self.sv = Some((doc, view));
        }
        let (doc, view) = self.sv.clone().unwrap();
        let ed = self.doc.as_mut().unwrap();
        doc.update(cx, |d, cx| {
            std::mem::swap(&mut d.editor, &mut ed.ed);
            d.song = d.editor.song();
            cx.notify();
        });
        self.in_session = !self.in_session;
        if self.in_session {
            let f = view.read(cx).focus_handle().clone();
            window.focus(&f, cx);
        } else {
            self.drag = None;
            window.focus(&self.focus, cx);
        }
    }
    /// Solo or launches changed: send the snapshot with this person's mix.
    fn on_mix(&mut self, mix: gpui::Entity<Mix>, ev: &MixEvent, cx: &mut Context<Self>) {
        if matches!(ev, MixEvent::Live { .. }) {
            return; // no live-mix message to the app yet: the doc write on release resends
        }
        self.with_editor(cx, |this, cx| {
            let Some(ed) = this.doc.as_ref() else { return };
            let (song, tl) = (ed.song(), ed.timeline());
            this.patch = mix.update(cx, |m, _| playback::Patch::of(m, &song));
            if let Some(l) = this.live() {
                let patch = this.patch.clone();
                if let Err(e) = l.resend_with(&song, &tl, |i| patch.apply(i)) {
                    *this.shared.status.lock().unwrap() = format!("Snapshot not sent: {e}");
                }
            }
        });
    }
    fn total_h(&self) -> f32 {
        self.data.project.tracks.len() as f32 * TRACK_H
    }
    fn clamp(&mut self, vh: f32) {
        let max_y = (self.total_h() - (vh - TOOLBAR_H - RULER_H)).max(0.0);
        self.view.y_px = self.view.y_px.clamp(0.0, max_y);
        self.view.x_beats = self.view.x_beats.max(-BEATS_PER_BAR);
        self.view.ppb = self.view.ppb.clamp(MIN_PPB, MAX_PPB);
    }
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vs = window.viewport_size();
        let (vw, vh) = (f32::from(vs.width), f32::from(vs.height));

        if let Some(b) = self.bench.as_mut() {
            if let Some(v) = b.step(&self.data, vw, vh) {
                self.view = v;
            } else {
                b.finish(&self.data);
                cx.quit();
            }
            self.clamp(vh);
            window.request_animation_frame();
        } else if let Some(q) = self.quit_at {
            if Instant::now() >= q {
                cx.quit();
            }
            window.request_animation_frame();
        }

        let live = self.live();
        let status = self.shared.status.lock().unwrap().clone();
        if let Some(l) = &live {
            if let Some(ed) = self.doc.as_ref().filter(|_| !self.in_session) {
                let song = ed.song();
                let t = l.transport();
                self.mix.update(cx, |m, cx| m.set_transport(playback::transport(t.playing, t.pos, l.rate as f64, &song), cx));
            } else if let Some((doc, _)) = self.sv.as_ref().filter(|_| self.in_session) {
                let song = doc.read(cx).song.clone();
                let t = l.transport();
                let ids: Vec<String> = self.data.project.tracks.iter().map(|t| t.id.clone()).collect();
                let peaks = l.meters.lock().unwrap().clone();
                self.mix.update(cx, |m, cx| {
                    m.set_transport(playback::transport(t.playing, t.pos, l.rate as f64, &song), cx);
                    m.set_meters(playback::meters(&ids, &peaks));
                });
                window.request_animation_frame();
            }
            if self.autoplay {
                self.autoplay = false;
                self.toggle_play();
            }
            if self.want_playing {
                self.view.playhead = l.beat_of_frame(l.transport().pos);
                // Follow it: when it leaves the window, page to it.
                let right = self.view.x_beats + (vw - HEADER_W) as f64 / self.view.ppb;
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
        let ov = self.overlay();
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

        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                let cmd = k.modifiers.platform || k.modifiers.control;
                match k.key.as_str() {
                    "space" => this.toggle_play(),
                    "home" => this.relocate(0.0),
                    "tab" if !cmd => this.toggle_session(window, cx),
                    "z" if cmd && this.in_session => {
                        // The Editor is in the Session View's Doc: undo there; its Changed saves and resends.
                        if let Some((doc, _)) = this.sv.clone() {
                            doc.update(cx, |d, cx| {
                                if if k.modifiers.shift { d.editor.redo() } else { d.editor.undo() }.is_some() {
                                    d.changed(cx);
                                }
                            });
                        }
                    }
                    "z" if cmd => this.undo(k.modifiers.shift),
                    "s" if cmd => {
                        let r = this.with_editor(cx, |this, _| this.doc.as_mut().map(|d| d.save()));
                        if let Some(r) = r {
                            *this.shared.status.lock().unwrap() = match r { Ok(()) => "Saved".into(), Err(e) => format!("Not saved: {e}") };
                        }
                    }
                    _ if this.in_session => return, // the Session View has its own keys
                    "s" => this.split_at_playhead(),
                    "delete" | "backspace" => this.delete_selected(),
                    _ => return,
                }
                cx.notify();
            }))
            .bg(draw::hex(0x1c1c1e))
            .text_color(draw::hex(0xe5e5e7))
            .text_size(px(13.0))
            .child(
                div()
                    .h(px(TOOLBAR_H))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_3()
                    .bg(draw::hex(0x2c2c2e))
                    .border_b_1()
                    .border_color(draw::hex(0x000000))
                    .child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(div().text_color(draw::hex(0xa1a1a6)).child(info))
                    .child(div().font_weight(FontWeight::MEDIUM).child(pos))
                    .child(div().text_color(draw::hex(0xa1a1a6)).child(meter))
                    .child(div().text_color(draw::hex(0xa1a1a6)).child(status)),
            )
            .when_some(self.sv.as_ref().filter(|_| self.in_session).map(|(_, v)| v.clone()), |d, v| d.child(div().flex_1().min_h_0().child(v)))
            .when(!self.in_session, |d| d.child(
                div()
                    .flex_1()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                            // A click on the ruler moves the playhead (the app plays on from there while playing).
                            let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
                            if (TOOLBAR_H..TOOLBAR_H + RULER_H).contains(&y) && x >= HEADER_W {
                                let beat = this.view.x_beats + ((x - HEADER_W) as f64) / this.view.ppb;
                                this.relocate(beat.max(0.0));
                            }
                            if y >= TOOLBAR_H + RULER_H && x >= HEADER_W {
                                this.mouse_down(x, y, ev.modifiers.shift, ev.modifiers.alt, !ev.modifiers.platform);
                            }
                            window.focus(&this.focus, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        if this.drag.is_some() {
                            this.mouse_move(f32::from(ev.position.x), f32::from(ev.position.y), ev.modifiers.alt, !ev.modifiers.platform);
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.mouse_up();
                        cx.notify();
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.mouse_up();
                        cx.notify();
                    }))
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                        let vs = window.viewport_size();
                        let d = match ev.delta {
                            ScrollDelta::Pixels(p) => p,
                            ScrollDelta::Lines(l) => point(px(l.x * 40.0), px(l.y * 40.0)),
                        };
                        let (dx, dy) = (f32::from(d.x), f32::from(d.y));
                        if ev.modifiers.platform || ev.modifiers.control {
                            // Zoom around the pointer: the beat under it stays put.
                            let mx = (f32::from(ev.position.x) - HEADER_W).max(0.0) as f64;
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
                        this.clamp(f32::from(vs.height));
                        cx.notify();
                    }))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                draw::paint_all(&data, view, &ov, bounds, window, cx);
                            },
                        )
                        .size_full(),
                    ),
            ))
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
        (Some(o), false) => Some(EditDoc::open(&o.path, "gpui")?),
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
        gpui_timeline::kit::init(cx);
        if bench {
            gpui::set_trace_enabled(true);
        }
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| {
                let mix = cx.new(|_| Mix::new());
                let view = cx.new(|cx| Timeline {
                    view: View { x_beats: 0.0, y_px: 0.0, ppb: 12.0, playhead: 0.0 },
                    bench: bench.then(|| bench::Bench::new(spec.clone())),
                    quit_at: seconds.map(|s| Instant::now() + Duration::from_secs_f64(s)),
                    shared,
                    focus: cx.focus_handle(),
                    stopped_at: 0.0,
                    want_playing: false,
                    autoplay,
                    doc,
                    sel: vec![],
                    drag: None,
                    mix: {
                        cx.subscribe(&mix, Timeline::on_mix).detach();
                        mix
                    },
                    patch: Default::default(),
                    sv: None,
                    in_session: false,
                    data,
                });
                let focus = view.read(cx).focus.clone();
                window.focus(&focus, cx);
                view
            },
        )
        .unwrap();
        cx.activate(true);
    });
    Ok(())
}
