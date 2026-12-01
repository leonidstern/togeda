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
#[cfg(feature = "native")]
mod native;
#[cfg(feature = "native")]
mod native_menus;
mod draw;
mod timeline_edit;
mod rss;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, Subscription, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ScrollDelta, ScrollEvent, Window, WindowBounds, WindowOptions, canvas, div, point, prelude::*, px, size,
};
use gpui_platform::application;
use gpui_timeline::commands;
use gpui_timeline::edit::{self, DragSpec, EditDoc, Hit, Plan, Zone};
use gpui_timeline::picture::PictureEvent;
use gpui_timeline::picture_mount as pm;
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
/// The Mac's window buttons in the toolbar: their left edge, and the toolbar's left padding that keeps them clear
/// (three 14 px buttons 20 px apart, then the toolbar's own gap), as the web window's `html.in-app`.
const CHROME_X: f32 = 18.0; // ds-ok: AppKit window buttons
const CHROME_W: f32 = 86.0; // ds-ok: AppKit window buttons

/// A Mac title bar's behavior on a bar of ours: its empty space moves the window, and a double-click does what System
/// Settings says (zoom or minimize). A press moves it only once the pointer moves, so buttons on it still click.
fn title_bar(d: gpui::Stateful<gpui::Div>, pressed: &Rc<Cell<bool>>) -> gpui::Stateful<gpui::Div> {
    let (down, up, moved) = (pressed.clone(), pressed.clone(), pressed.clone());
    d.on_mouse_down(MouseButton::Left, move |_, _, _| down.set(true))
        .on_mouse_up(MouseButton::Left, move |_, _, _| up.set(false))
        .on_mouse_move(move |_, window, _| if moved.replace(false) { window.start_window_move() })
        .on_click(|ev, window, _| if ev.click_count() == 2 { window.titlebar_double_click() })
}
pub const RULER_H: f32 = theme::H_RULER; // --spacing-ruler: as tall as the bars level with it
pub const TRACK_H: f32 = theme::H_TRACK; // --spacing-track
pub const HEADER_W: f32 = theme::W_HEADER; // the web's track headers
pub const BEATS_PER_BAR: f64 = 4.0;
pub const ZOOM_NOTCH: f64 = 1.28; // Leo: 1.28x per wheel notch
pub const MIN_PPB: f64 = 0.05;

/// Everything the painter needs, shared cheaply with the canvas closure.
pub struct Data {
    pub project: Project,
    /// Waveform summaries by file hash; the app's answers arrive after the window is up.
    pub peaks: Arc<Mutex<HashMap<String, Peaks>>>,
    /// Samples read for a deep zoom (past the finest peak), by file hash and chunk.
    pub samples: Arc<Mutex<gpui_timeline::samples::Samples>>,
    /// Where a clip's audio starts inside its file, in beats (the full reader's `span.o`).
    pub offsets: HashMap<String, f64>,
    /// A made-up project: files without peaks draw a made-up waveform (a real project draws a flat line).
    pub synth: bool,
    /// Longest clip per track, so a visible-range search can start from a binary search.
    pub max_len: Vec<f64>,
    pub end_beats: f64,
    /// Name bars taller than one line (a MIDI clip's wrapped name), by clip id, as last painted; the hit test reads them.
    pub heads: Mutex<HashMap<String, f32>>,
}

/// What the painter adds over the project: the selection and where a drag would drop.
#[derive(Default, Clone)]
pub struct Overlay {
    pub sel: Arc<HashSet<String>>,
    /// (track row, start, length) in beats.
    pub ghosts: Vec<(usize, f64, f64)>,
    /// Each track's volume (dB) and pan as this person hears them now (a held knob included), for the header knobs.
    pub mix: HashMap<String, (f64, f64)>,
    pub launcher: Option<LauncherOv>,
    /// The automation lanes in view (lanes/).
    pub lanes: lanes::Frame,
    /// The picture's cut marks, in beats (yellow lines in the ruler).
    pub cuts: Vec<f64>,
    /// Selected time: start and end in beats, the rows it covers.
    pub range: Option<(f64, f64, Vec<usize>)>,
    /// The insert line: beat and row.
    pub insert: Option<(f64, usize)>,
}

/// A volume or pan knob held on a track header: the track, which knob, its value (0..1) and the pointer's y at the start.
#[derive(Clone)]
struct KnobDrag { id: String, pan: bool, v0: f32, y0: f32, moved: bool }

/// A press in the clip launcher: a scene head or a cell; a drag past the launcher puts its clips on the timeline.
#[derive(Clone)]
struct LaunchDrag { scene: String, track: Option<String>, x0: f32, y0: f32, at: Option<(f32, f32)> }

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
    /// The clip launcher's width between the headers and the lanes (0 while hidden).
    pub launch_w: f32,
}
impl View {
    /// Where the lanes start: after the headers and the clip launcher.
    pub fn lanes_x(&self) -> f32 { HEADER_W + self.launch_w }
}

/// A scene's column in the arrangement's clip launcher (Launcher.tsx CELL), and how many show before it scrolls.
pub const CELL: f32 = 76.0;
pub const CELLS_SHOWN: usize = 4;
/// A cell's strip at the top of its track's row.
pub const CELL_H: f32 = 20.0;

/// The clip launcher beside the headers (Bitwig, Logic's Live Loops): scene heads over the ruler, one cell per track row.
#[derive(Default, Clone)]
pub struct LauncherOv {
    /// Scene names (numbered when unnamed) from the first one shown.
    pub scenes: Vec<String>,
    /// (track row, shown column) → (clip name, played state: 0 idle, 1 playing, 2 waiting to start, 3 stopping, phase 0..1).
    pub cells: HashMap<(usize, usize), (String, u8, f32)>,
    /// Rows whose arrangement clips a launched clip plays over (greyed).
    pub over: HashSet<usize>,
    /// Back to Arrangement shows over the headers' corner.
    pub back: bool,
    /// Columns hidden to the left (scrolled).
    pub first: usize,
}

/// What the app thread tells the window.
#[derive(Default)]
struct Shared {
    live: Mutex<Option<Arc<Live>>>,
    sends: Arc<Sends>,
    status: Mutex<String>,
    sig: Mutex<(u32, u32)>,
}

/// The engine's snapshots go out in the order they were made, from whichever thread: each takes a turn when it is
/// made, and one whose turn has passed (a newer one was made since) isn't sent.
#[derive(Default)]
struct Sends { made: std::sync::atomic::AtomicU64, gate: Mutex<()> }
impl Sends {
    fn next(&self) -> u64 { self.made.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1 }
    fn send<R>(&self, turn: u64, f: impl FnOnce() -> R) -> Option<R> {
        let _gate = self.gate.lock().unwrap();
        (self.made.load(std::sync::atomic::Ordering::SeqCst) == turn).then(f)
    }
}
/// The engine's snapshot of the project as it was at an edit, to build and send off the window's thread.
struct SendJob { live: Arc<Live>, song: project::Song, tl: Project, patch: playback::Patch, turn: u64 }
/// What edits left for another thread (`Timeline::run_behind`): the newest save and snapshot only.
#[derive(Default)]
struct Behind { save: Option<edit::SaveJob>, send: Option<SendJob>, what: String, running: bool }

struct Timeline {
    behind: Behind,
    /// A press on the toolbar's empty space, until the pointer moves (then the window moves) or lets go.
    chrome_move: Rc<Cell<bool>>,
    /// Inside the window's columns (the sidebar's top holds the window buttons), not alone in the window.
    in_shell: bool,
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
    sel: edit::Selection,
    drag: Option<Drag>,
    /// Where the canvas was last painted (x, y, width, height in window px): the panels around it move it.
    area: Rc<Cell<(f32, f32, f32, f32)>>,
    _subs: Vec<Subscription>,
    /// This person's mix (solo, launches, meters) and what of it goes into the snapshot.
    mix: Entity<Mix>,
    patch: playback::Patch,
    knob: Option<KnobDrag>,
    /// The clip launcher shows (View › Show Clip Launcher on the web), its sideways scroll, and a press in it.
    launcher_on: bool,
    launch_first: usize,
    launch_drag: Option<LaunchDrag>,
    /// Automation lanes drawn over the clips: pointer, keys and the header picker (lanes/).
    lanes: Entity<Lanes>,
    /// The picture window (View › Picture): the project's video in its Picture folder, under the playhead.
    picture: Option<Entity<gpui_timeline::picture::PictureView>>,
    picture_on: bool,
    /// The picture file it plays (the 2-pop check opens its own reader on it) and its event subscription.
    picture_path: Option<std::path::PathBuf>,
    picture_sub: Option<Subscription>,
    /// The song the picture's pins were last read from (pins are read again only when the doc changed).
    picture_song: (usize, usize),
    /// Counts 2-pop checks, so only the newest one's result shows.
    pop_check: u64,
    /// The head pop (seconds) the last check read: a moved pop checks again.
    pop_at: Option<f64>,
    /// A press on a lane that becomes selected time once it moves (timeline_edit.rs).
    range_drag: Option<timeline_edit::RangeDrag>,
    /// What Cut and Copy kept, for Paste.
    clipboard: gpui_timeline::ranges::Clipboard,
    /// Where Play starts while stopped: the selected time or the insert line, until the playhead is moved by hand.
    play_from: Option<f64>,
}

impl Timeline {
    fn scenes(&self, cx: &App) -> Vec<(String, String)> {
        self.doc.as_ref().map(|d| d.read(cx).song.session.scenes.iter().map(|s| (s.id.clone(), s.name.clone())).collect()).unwrap_or_default()
    }
    /// Audio files dropped on a slot: kept in Audio Files, read by the app (WAV only without it), then placed from
    /// that slot down (one Undo step, "Add Audio"). Their waveforms come with them when the app is connected.
    fn drop_files(&mut self, paths: Vec<PathBuf>, track: String, scene: Option<String>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (folder, song_rate) = { let d = doc.read(cx); (d.folder(), if d.song.rate > 0.0 { d.song.rate } else { 48000.0 }) };
        let live = self.live();
        let (peaks, shared) = (self.data.peaks.clone(), self.shared.clone());
        *shared.status.lock().unwrap() = format!("Adding {} file{}...", paths.len(), if paths.len() == 1 { "" } else { "s" });
        cx.spawn(async move |this, cx| {
            let mut sounds = vec![];
            let mut fails = vec![];
            for p in &paths {
                let got: anyhow::Result<gpui_timeline::import::Sound> = async {
                    let bytes = std::fs::read(p)?;
                    gpui_timeline::import::keep(&folder, p, &bytes)?;
                    match &live {
                        Some(l) => {
                            let (hash, frames, pk) = l.clone().import(gpui_timeline::import::name_of(p), bytes, song_rate).await?;
                            if let Some(pk) = pk { peaks.lock().unwrap().insert(hash.clone(), pk); }
                            Ok(gpui_timeline::import::Sound { hash, frames: frames.round(), name: gpui_timeline::import::name_of(p) })
                        }
                        None => gpui_timeline::import::local(p, &bytes, song_rate),
                    }
                }.await;
                match got { Ok(s) => sounds.push(s), Err(e) => fails.push(e.to_string()) }
            }
            let _ = this.update(cx, |_, cx| {
                let items: Vec<(String, f64, String)> = sounds.iter().map(|s| (s.hash.clone(), s.frames, s.name.clone())).collect();
                let made = if items.is_empty() { vec![] } else {
                    doc.update(cx, |d, cx| d.write("Add Audio", cx, |e| e.place_files(&track, scene.as_deref(), &items)))
                };
                *shared.status.lock().unwrap() = match (made.len(), fails.first()) {
                    (_, Some(f)) => format!("Couldn't add {} file{}: {f}", fails.len(), if fails.len() == 1 { "" } else { "s" }),
                    (0, None) => "Nothing added: a protected track keeps its slots".into(),
                    (n, None) => format!("Added {n} clip{}", if n == 1 { "" } else { "s" }),
                };
                cx.notify();
            });
        }).detach();
    }
    /// Shows or hides the clip launcher.
    /// Shows or hides the picture; the first time it finds the video in the project folder and opens it.
    fn toggle_picture(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        self.picture_on = !self.picture_on;
        if self.picture_on && self.picture.is_none() {
            let (folder, name, at) = {
                let d = doc.read(cx);
                (d.folder(), d.song.picture.video.as_ref().and_then(|v| v["name"].as_str().map(str::to_string)), d.song.picture.at)
            };
            let status = |m: String| *self.shared.status.lock().unwrap() = m;
            match gpui_timeline::picture_mount::find_picture(&folder, name.as_deref()) {
                None => { self.picture_on = false; status("No picture in this project's Picture folder".into()); }
                Some(path) => match togeda_video::open_native(&path) {
                    Ok(src) => {
                        let pv = gpui_timeline::picture::mount(cx, src, at);
                        self.picture_sub = Some(cx.subscribe(&pv, |this, _, ev: &PictureEvent, cx| this.on_picture(ev, cx)));
                        self.picture = Some(pv);
                        self.picture_path = Some(path);
                        self.picture_song = (0, 0);
                    }
                    Err(e) => { self.picture_on = false; status(format!("Can't open the picture: {e}")); }
                },
            }
        }
        // The 2-pop line each time the picture shows (pictureEdit.ts checks after Add Pops).
        if self.picture_on { self.check_pop(cx); }
        cx.notify();
    }
    /// Feeds the picture the clock, and its pins when the doc changed (called each render while it shows).
    fn feed_picture(&mut self, cx: &mut Context<Self>) {
        let (Some(pv), Some(doc)) = (self.picture.clone(), self.doc.clone()) else { return };
        let playing = self.want_playing;
        let (secs, pins) = {
            let d = doc.read(cx);
            let secs = pm::secs_of_beat(&d.song, self.view.playhead);
            // The song (pins' frames) or the comments doc (pins themselves) changed.
            let at = (Rc::as_ptr(&d.song) as usize, d.editor().comments.as_ref().map_or(0, |c| c.len_ops()));
            let pins = (at != self.picture_song).then(|| {
                self.picture_song = at;
                let p = pv.read(cx);
                (pm::pins_of(&d.song, &d.editor().threads(), p.model().info(), p.model().offset, &d.user), pm::head_pop_secs(&d.song))
            });
            (secs, pins)
        };
        let pop_moved = pins.as_ref().is_some_and(|(_, pop)| pop.is_some() && *pop != self.pop_at);
        if pins.as_ref().is_some_and(|(_, pop)| pop.is_none()) { self.pop_at = None; self.pop_check += 1; } // no pop, no line (a check in flight is dropped); a pop put back checks again
        pv.update(cx, |p, cx| {
            p.set_position(secs, playing, cx);
            if let Some((pins, pop)) = pins { p.set_pins(pins, cx); p.set_has_pops(pop.is_some(), cx); }
        });
        if pop_moved { self.check_pop(cx); } // the line never speaks for a pop that has moved
    }
    /// A pin placed, moved, or the 2-pop line clicked in the picture.
    fn on_picture(&mut self, ev: &PictureEvent, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        match ev {
            PictureEvent::AddPin { spot, body, secs } => {
                // On the frame it was placed on (collab.ts commentOnPicture: the playhead when the pin went down).
                let anchor = pm::pin_anchor(pm::beat_of_secs(&doc.read(cx).song, *secs) * project::PPQ, *spot);
                doc.update(cx, |d, cx| {
                    if d.edit.ed.add_comment(&anchor, body, &[], None).is_some() {
                        d.edit.dirty = true;
                        d.last_step = Some("Add Comment".into());
                        d.changed(cx);
                    }
                });
            }
            PictureEvent::MovePin { id, spot } => {
                doc.update(cx, |d, cx| {
                    if d.edit.ed.move_spot(id, &pm::spot_json(*spot)) {
                        d.edit.dirty = true;
                        d.last_step = Some("Move Pin".into());
                        d.changed(cx);
                    }
                });
            }
            PictureEvent::CheckPop => self.check_pop(cx),
        }
        self.refresh(cx);
    }
    /// Check 2-Pop Sync (pictureEdit.ts checkPops): reads the frames around the head pop on a reader of its own, off the
    /// main thread, and gives the picture its line.
    fn check_pop(&mut self, cx: &mut Context<Self>) {
        let (Some(pv), Some(doc), Some(path)) = (self.picture.clone(), self.doc.clone(), self.picture_path.clone()) else { return };
        let Some(pop) = pm::head_pop_secs(&doc.read(cx).song) else { return };
        self.pop_at = Some(pop);
        let into = pop - pv.read(cx).model().offset;
        self.pop_check += 1;
        let check = self.pop_check;
        pv.update(cx, |p, cx| p.set_pop(None, cx)); // no old line while the new pop is read
        let job = cx.background_spawn(async move {
            match togeda_video::open_native(&path) {
                Ok(mut src) => pm::check_pop(src.as_mut(), into),
                Err(e) => pm::PopCheck { ok: false, text: format!("2-pop not checked: {e}") },
            }
        });
        cx.spawn(async move |this, cx| {
            let r = job.await;
            let _ = this.update(cx, |t, cx| if t.pop_check == check { pv.update(cx, |p, cx| p.set_pop(Some(r), cx)) });
        }).detach();
    }
    /// Option+Shift+. and , (pictureEdit.ts goToCut): the playhead to the next or previous cut mark, or to the
    /// picture's first or last frame, as Pro Tools' Tab on a video track.
    fn go_to_cut(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        if song.picture.video.is_none() { return; }
        let info = self.picture.as_ref().map(|p| p.read(cx).model().info().clone());
        let fps = info.as_ref().map(|i| i.fps).or_else(|| song.picture.rate.as_ref()?.get(0)?.as_f64()).unwrap_or(24.0);
        let stops = pm::stops(&song, info.map(|i| i.duration), fps);
        let now = pm::secs_of_beat(&song, self.view.playhead);
        match pm::next_stop(&stops, now, forward) {
            Some(t) => {
                let beat = pm::beat_of_secs(&song, t);
                self.relocate(beat);
                self.show(beat); // stopped, the view doesn't follow the playhead
            }
            None => *self.shared.status.lock().unwrap() = format!("No cut mark {}", if forward { "after the playhead" } else { "before the playhead" }),
        }
        cx.notify();
    }
    fn toggle_launcher(&mut self, cx: &mut Context<Self>) {
        self.launcher_on = !self.launcher_on && self.doc.is_some();
        gpui_timeline::prefs::set("launcher", self.launcher_on.into()); // per person, like the web's togeda.launcher
        self.fit_launcher(cx);
        cx.notify();
    }
    /// Scene columns that fit: at most CELLS_SHOWN, and never more than about a third of the width past the headers,
    /// so a narrow window keeps most of its room for the timeline (the launcher scrolls sideways for the rest).
    fn cells_shown(&self) -> usize {
        let (_, _, w, _) = self.area.get();
        if w <= 0.0 { return CELLS_SHOWN; }
        (((w - HEADER_W) * 0.35 / CELL).floor() as usize).clamp(1, CELLS_SHOWN)
    }
    fn fit_launcher(&mut self, cx: &App) {
        let n = self.scenes(cx).len();
        let shown = self.cells_shown();
        self.launch_first = self.launch_first.min(n.saturating_sub(shown));
        self.view.launch_w = if self.launcher_on && self.doc.is_some() { n.clamp(1, shown) as f32 * CELL + 1.0 } else { 0.0 };
    }
    /// The scene column and track row under a launcher point (x, y in canvas px); row None on the heads.
    fn launch_at(&self, x: f32, y: f32, cx: &App) -> Option<(String, Option<usize>)> {
        if !self.launcher_on || x < HEADER_W || x >= self.view.lanes_x() { return None; }
        let col = self.launch_first + ((x - HEADER_W) / CELL) as usize;
        let (sc, _) = self.scenes(cx).get(col)?.clone();
        if y < RULER_H { return Some((sc, None)); }
        let row = ((y - RULER_H + self.view.y_px) / TRACK_H).floor();
        (row >= 0.0 && (row as usize) < self.data.project.tracks.len()).then(|| (sc, Some(row as usize)))
    }
    fn launch_down(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let Some((scene, row)) = self.launch_at(x, y, cx) else { return false };
        let track = row.map(|r| self.data.project.tracks[r].id.clone());
        self.launch_drag = Some(LaunchDrag { scene, track, x0: x, y0: y, at: None });
        true
    }
    /// The Session clips a launcher drag carries: a cell's clip, or a scene's clips (each with its track).
    fn launch_items(&self, d: &LaunchDrag, cx: &App) -> Vec<project::types::SessionClip> {
        let Some(doc) = &self.doc else { return vec![] };
        let song = doc.read(cx).song.clone();
        let slot = |t: &str| song.session.slots.get(&format!("{t}/{}", d.scene)).and_then(|id| song.session.clips.iter().find(|c| &c.id == id)).cloned();
        match &d.track {
            Some(t) => slot(t).into_iter().collect(),
            None => self.data.project.tracks.iter().filter_map(|t| slot(&t.id)).collect(),
        }
    }
    /// Where a launcher drag drops on the timeline: the bar under the pointer and, for a cell, the row under it.
    fn launch_drop(&self, x: f32, y: f32) -> Option<(f64, Option<usize>)> {
        if x < self.view.lanes_x() || y < RULER_H { return None; }
        let beat = self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb;
        let bar = (beat / BEATS_PER_BAR).round().max(0.0) * BEATS_PER_BAR;
        let row = ((y - RULER_H + self.view.y_px) / TRACK_H).floor();
        Some((bar, (row >= 0.0 && (row as usize) < self.data.project.tracks.len()).then_some(row as usize)))
    }
    fn launch_move(&mut self, x: f32, y: f32) {
        if let Some(d) = self.launch_drag.as_mut() {
            if d.at.is_some() || (x - d.x0).abs() + (y - d.y0).abs() > 4.0 { d.at = Some((x, y)); }
        }
    }
    /// Release: a click launches (an empty cell stops its track); a drag onto the lanes puts the clips there, one Undo step.
    fn launch_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.launch_drag.take() else { return };
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        match d.at {
            None => self.mix.update(cx, |m, cx| match &d.track {
                Some(t) if song.session.slots.contains_key(&format!("{t}/{}", d.scene)) => m.launch(&song, t, &d.scene, cx),
                Some(t) => m.stop_track(&song, t, cx),
                None => m.launch_scene(&song, &d.scene, cx),
            }),
            Some((x, y)) => {
                let Some((bar, row)) = self.launch_drop(x, y) else { return };
                let to = match (&d.track, row) { (Some(_), Some(r)) => Some(self.data.project.tracks[r].id.clone()), _ => None };
                let items: Vec<(String, Option<String>)> = self.launch_items(&d, cx).into_iter().map(|c| (c.id, to.clone())).collect();
                if items.is_empty() { return; }
                let name = if d.track.is_some() { "Clip to Arrangement" } else { "Scene to Arrangement" };
                let tick = bar * project::PPQ;
                doc.update(cx, |d, cx| { d.write(name, cx, |e| e.to_arrangement(&items, tick)); });
            }
        }
    }
    /// The launcher's picture for this frame.
    fn launcher_ov(&self, ov: &mut Overlay, cx: &App) {
        let Some(doc) = self.doc.as_ref().filter(|_| self.launcher_on) else { return };
        let song = doc.read(cx).song.clone();
        let m = self.mix.read(cx);
        let pos = m.transport.pos;
        let mut l = LauncherOv { first: self.launch_first, back: m.launcher.overriding(), ..Default::default() };
        let scenes = &song.session.scenes;
        for (k, sc) in scenes.iter().enumerate().skip(self.launch_first).take(self.cells_shown()) {
            l.scenes.push(if sc.name.is_empty() { (k + 1).to_string() } else { sc.name.clone() });
        }
        for (r, t) in self.data.project.tracks.iter().enumerate() {
            let st = m.launcher.state(&t.id, pos);
            if m.launcher.overridden(&t.id) { l.over.insert(r); }
            for (c, sc) in scenes.iter().skip(self.launch_first).take(self.cells_shown()).enumerate() {
                let Some(clip) = song.session.slots.get(&format!("{}/{}", t.id, sc.id)).and_then(|id| song.session.clips.iter().find(|c| &c.id == id)) else { continue };
                let mine = st.playing.as_deref() == Some(clip.id.as_str());
                let state = if st.pending.as_deref() == Some(clip.id.as_str()) { 2 } else if mine && st.stopping { 3 } else if mine { 1 } else { 0 };
                l.cells.insert((r, c), (clip.name.clone(), state, if mine { st.phase as f32 } else { 0.0 }));
            }
        }
        ov.launcher = Some(l);
    }
    /// Runs `f` on the lanes with the timeline's view of now (lanes/).
    fn lane_call<R>(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Lanes, &lanes::Env, &Entity<Doc>, &mut Context<Lanes>) -> R) -> Option<R> {
        let doc = self.doc.clone()?;
        let song = doc.read(cx).song.clone();
        let (ox, oy, _, _) = self.area.get();
        let env = lanes::Env { tl: &self.data.project, song: &song, geo: lanes::Geo::new(self.view.x_beats, self.view.y_px, self.view.ppb, TRACK_H), header_w: self.view.lanes_x(), ruler_h: RULER_H, origin: (ox, oy) };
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
    /// The selection changed here: the shared doc gets it, so every panel reads the same one.
    fn share_sel(&self, cx: &mut Context<Self>) {
        if let Some(doc) = self.doc.clone() {
            let sel = self.sel.clone();
            doc.update(cx, |d, cx| d.select_clips(sel, cx));
        }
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
            let from = self.play_from.unwrap_or(self.stopped_at);
            if l.play_from(from, sig).is_ok() {
                self.stopped_at = from;
                self.want_playing = true;
            }
        }
    }
    fn relocate(&mut self, beat: f64) {
        self.play_from = None; // a playhead moved by hand wins until the next click
        self.stopped_at = beat;
        self.view.playhead = beat;
        if let (true, Some(l)) = (self.want_playing, self.live()) {
            let sig = *self.shared.sig.lock().unwrap();
            let _ = l.play_from(beat, sig);
        }
    }
    fn spec(&self, d: &Drag, cx: &App) -> DragSpec {
        let ppb = self.view.ppb;
        // With Snap on, an edge that comes within a few pixels of a cut mark lands on it (guide 04-picture.md Cut marks).
        let marks = match (&self.doc, d.snap) {
            (Some(doc), true) => { let song = &doc.read(cx).song; if song.picture.video.is_some() { cut_beats(song) } else { vec![] } }
            _ => vec![],
        };
        DragSpec {
            zone: d.hit.zone,
            ids: d.ids.clone(),
            grab_id: d.hit.id.clone(),
            grab_start: d.grab_start,
            grab_len: d.grab_len,
            raw_beats: (d.cur.0 - d.start.0) as f64 / ppb,
            raw_tracks: ((d.cur.1 - d.start.1) / TRACK_H).round() as isize,
            step: d.snap.then(|| edit::grid_step(ppb)),
            marks,
            mark_tol: edit::MARK_PX as f64 / ppb,
        }
    }
    /// After every change to the doc (the timeline's edits, a panel's, Undo): redraw from the model, send the app the
    /// new snapshot, save the file.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        // On this thread only what is cheap: the small update for the file and the model for drawing. The file's
        // snapshot, the write and the engine's snapshot are made on another thread (`run_behind`).
        let (tl, song, what, save, saved_here, hsong, htl) = doc.update(cx, |d, _| {
            let (mut save, mut here) = (None, None);
            if d.edit.dirty {
                save = d.edit.save_job();
                if save.is_none() { here = Some(d.edit.save()); }
            }
            let (hsong, htl) = d.heard();
            (d.edit.timeline(), d.song.clone(), d.last_step.clone().unwrap_or_else(|| "Edit".into()), save, here, hsong, htl)
        });
        let have: HashSet<&str> = tl.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.as_str())).collect();
        self.sel.keep(|id| have.contains(id));
        self.share_sel(cx);
        if let Some(live) = self.live() {
            self.behind.send = Some(SendJob { live, song: (*hsong).clone(), tl: htl, patch: self.patch.clone(), turn: self.shared.sends.next() });
        }
        if save.is_some() { self.behind.save = save; }
        self.behind.what = what.clone();
        let mut data = data_of(tl, session::offsets_of(&song), false, self.data.peaks.clone());
        data.samples = self.data.samples.clone(); // the files' samples stay: an edit doesn't change them
        self.data = Arc::new(data);
        *self.shared.status.lock().unwrap() = match saved_here {
            Some(Err(e)) => format!("{what}: not saved: {e}"),
            _ => what,
        };
        self.run_behind(cx);
        cx.notify();
    }
    /// Runs what edits left to do off the window's thread, one round at a time, the newest of each kind only: the
    /// engine's snapshot first (it is heard), then the file.
    fn run_behind(&mut self, cx: &mut Context<Self>) {
        if self.behind.running { return; }
        self.behind.running = true;
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(round) = this.update(cx, |t, _| {
                    let r = (t.behind.send.take(), t.behind.save.take(), t.behind.what.clone());
                    if r.0.is_none() && r.1.is_none() { t.behind.running = false; None } else { Some(r) }
                }) else { return };
                let Some((send, save, what)) = round else { return };
                let sends = this.read_with(cx, |t, _| t.shared.sends.clone());
                let Ok(sends) = sends else { return };
                let (sent, saved) = cx.background_executor().spawn(async move {
                    let sent = send.and_then(|s| sends.send(s.turn, || s.live.resend_with(&s.song, &s.tl, |i| s.patch.apply(i))));
                    let saved = save.map(|j| { let r = j.run(); (j, r) });
                    (sent, saved)
                }).await;
                if this.update(cx, |t, cx| t.after_behind(what, sent, saved, cx)).is_err() { return; }
            }
        }).detach();
    }
    /// A round of `run_behind` came back: the status line, and a save from the doc itself when the job couldn't
    /// (an agent wrote the file meanwhile, or the write failed).
    fn after_behind(&mut self, what: String, sent: Option<anyhow::Result<usize>>, saved: Option<(edit::SaveJob, anyhow::Result<bool>)>, cx: &mut Context<Self>) {
        let mut line = what;
        if let (Some((job, r)), Some(doc)) = (saved, self.doc.clone()) {
            let r = doc.update(cx, |d, _| match r {
                Ok(true) => { d.edit.saved_behind(&job); Ok(()) }
                _ => d.edit.save(),
            });
            line += &match r { Ok(()) => ": saved".to_string(), Err(e) => format!(": not saved: {e}") };
        }
        match sent {
            Some(Ok(n)) => line += &format!(", snapshot {n} bytes sent"),
            Some(Err(e)) => line += &format!(", snapshot not sent: {e}"),
            None => {}
        }
        *self.shared.status.lock().unwrap() = line;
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
            // Here and now (a launch may start the transport next); an older snapshot still on its way is dropped.
            self.behind.send = None;
            let turn = self.shared.sends.next();
            if let Some(Err(e)) = self.shared.sends.send(turn, || l.resend_with(&song, &tl, |i| patch.apply(i))) {
                *self.shared.status.lock().unwrap() = format!("Snapshot not sent: {e}");
            }
        }
        // Launching while stopped starts the transport (Live; sessionActions.ts go()).
        if matches!(ev, MixEvent::Start) && !self.want_playing { self.toggle_play(); cx.notify(); }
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
        let sel = self.sel.ids().to_vec();
        if let Some(r) = self.edit("Split", cx, |d| d.split(&sel, at)) {
            if r.is_empty() {
                *self.shared.status.lock().unwrap() = "Split: no clip under the playhead".into();
            }
        }
    }
    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let sel = self.sel.take();
        self.share_sel(cx);
        self.edit("Delete", cx, |d| d.delete(&sel));
    }
    /// Scrolls so `beat` shows near the left edge (a section or comment picked in a panel).
    fn show(&mut self, beat: f64) {
        let (_, _, w, _) = self.area.get();
        let right = self.view.x_beats + (w - self.view.lanes_x()).max(0.0) as f64 / self.view.ppb;
        let span = right - self.view.x_beats; // deep in, less than a beat: the margins follow it
        if beat < self.view.x_beats || beat > right - (span * 0.1).min(1.0) {
            self.view.x_beats = (beat - (span * 0.1).min(2.0)).max(-BEATS_PER_BAR);
        }
    }
    /// `x` and `y` are in the canvas (its top-left corner is 0, 0; the ruler is its top strip).
    fn mouse_down(&mut self, x: f32, y: f32, shift: bool, alt: bool, snap: bool, cx: &mut Context<Self>) {
        let ppb = self.view.ppb;
        let (ax, ay) = (x - self.view.lanes_x(), y - RULER_H);
        let heads = self.data.heads.lock().unwrap().clone();
        let hit = edit::hit_with(&self.data.project, ax, ay, self.view.x_beats, self.view.y_px, ppb, TRACK_H, &|id| heads.get(id).copied().unwrap_or(edit::NAME_H));
        let Some(h) = hit else {
            if !shift {
                self.sel.clear();
                self.share_sel(cx);
            }
            // An empty lane: selected time from here, or the insert line on a click.
            if ay + self.view.y_px < self.total_h() { self.range_down(x, y, shift, !snap, cx); }
            return;
        };
        if !matches!(h.zone, Zone::Body) || !shift {
            if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| { d.set_range(None, cx); d.set_insert(None, cx); }); }
        }
        if shift {
            let on = self.sel.toggle(&h.id);
            self.share_sel(cx);
            if !on { return; }
        } else if !self.sel.contains(&h.id) {
            self.sel.replace(vec![h.id.clone()]);
            self.share_sel(cx);
        }
        if let Some(doc) = self.doc.clone() {
            let track = self.data.project.tracks[h.track].id.clone();
            doc.update(cx, |d, cx| d.select_track(Some(track), cx));
        }
        if h.zone == Zone::Body {
            // Below the name bar a clip selects time, as in Live; the name bar moves it.
            self.range_down(x, y, false, !snap, cx);
            return;
        }
        let c = &self.data.project.tracks[h.track].clips[h.clip];
        let ids = if matches!(h.zone, Zone::Name) { self.sel.ids().to_vec() } else { vec![h.id.clone()] };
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
    /// The info bar's words for the pointer at (x, y) in the canvas: the drag in progress, else what is under it,
    /// and where it is on the timeline.
    fn hover(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        use gpui_timeline::info;
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        if let Some(d) = self.drag.as_ref().filter(|d| d.moved && !matches!(d.hit.zone, Zone::Body)) {
            let p = edit::plan(&self.data.project, &self.spec(d, cx));
            info::drag(cx, &info::drag_words(&song, &p, d.ids.len(), d.copy && matches!(p, Plan::Move { .. })));
            return;
        }
        let over = self.over_at(x, y, &song, cx);
        info::canvas(cx, &info::words(&over, &song, true));
        let pointer = (x >= self.view.lanes_x() && y >= 0.0).then(|| {
            let beat = self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb;
            let beat = edit::snap(beat.max(0.0), edit::grid_step(self.view.ppb));
            song.tempo.as_ref().map(|m| format!("Pointer {}", gpui_timeline::timefmt::pos(m, beat * project::PPQ))).unwrap_or_default()
        });
        info::pointer(cx, &pointer.unwrap_or_default());
    }
    fn over_at(&self, x: f32, y: f32, song: &project::Song, cx: &mut Context<Self>) -> gpui_timeline::info::Over {
        use gpui_timeline::info::Over;
        if let Some((scene, row)) = self.launch_at(x, y, cx) {
            let name = song.session.scenes.iter().position(|s| s.id == scene).map(|i| {
                let s = &song.session.scenes[i];
                if s.name.is_empty() { (i + 1).to_string() } else { s.name.clone() }
            }).unwrap_or_default();
            return Over::Said(match row {
                None => format!("Scene {name}: click to launch it · drag onto the timeline to put its clips there"),
                Some(r) => {
                    let t = &self.data.project.tracks[r];
                    match song.session.slots.get(&format!("{}/{scene}", t.id)).and_then(|id| song.session.clips.iter().find(|c| &c.id == id)) {
                        Some(c) => format!("Clip “{}” in scene {name}: click to launch it · drag onto the timeline to put it there", c.name),
                        None => format!("Empty slot on {}: click to stop the track's launched clip", t.name),
                    }
                }
            });
        }
        if y < RULER_H {
            if x < self.view.lanes_x() { return Over::Nothing; }
            return Over::Ruler { tick: (self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0) * project::PPQ };
        }
        let row = ((y - RULER_H + self.view.y_px) / TRACK_H).floor();
        let Some(t) = (row >= 0.0).then(|| self.data.project.tracks.get(row as usize)).flatten() else { return Over::Nothing };
        if x < HEADER_W {
            let top = RULER_H + row * TRACK_H - self.view.y_px;
            let (vol, pan) = draw::header_knobs(0.0, top);
            let inside = |r: (f32, f32, f32, f32)| x >= r.0 && x < r.0 + r.2 + 40.0 && y >= r.1 && y < r.1 + r.3;
            let knob = if inside(pan) { Some(true) } else if inside(vol) { Some(false) } else { None };
            return Over::Header { name: t.name.clone(), knob };
        }
        let (ax, ay) = (x - self.view.lanes_x(), y - RULER_H);
        let clip = edit::hit(&self.data.project, ax, ay, self.view.x_beats, self.view.y_px, self.view.ppb, TRACK_H);
        let clip_over = |h: &Hit| {
            let c = &self.data.project.tracks[h.track].clips[h.clip];
            let sc = song.clips.iter().find(|x| x.id == h.id);
            let (s, e) = sc.map_or((c.start_beats * project::PPQ, (c.start_beats + c.len_beats) * project::PPQ), |x| (x.span.s, x.end_tick));
            Over::Clip { name: c.name.clone(), s, e, zone: h.zone, midi: t.midi }
        };
        if let Some(h) = clip.as_ref().filter(|h| h.zone != Zone::Body) { return clip_over(h); }
        let (ox, oy, _, _) = self.area.get();
        let env = lanes::Env { tl: &self.data.project, song, geo: lanes::Geo::new(self.view.x_beats, self.view.y_px, self.view.ppb, TRACK_H), header_w: self.view.lanes_x(), ruler_h: RULER_H, origin: (ox, oy) };
        if let Some(w) = self.lanes.read(cx).words(&env, x, y) { return Over::Said(w); }
        match clip { Some(h) => clip_over(&h), None => Over::Lane }
    }
    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        gpui_timeline::info::drag(cx, "");
        self.range_up(cx);
        let Some(d) = self.drag.take() else { return };
        if !d.moved || matches!(d.hit.zone, Zone::Body) || self.doc.is_none() {
            return;
        }
        let p = edit::plan(&self.data.project, &self.spec(&d, cx));
        match p {
            Plan::Move { dbeats, dtracks } => {
                let name = if d.copy { "Copy" } else { "Move" };
                if let Some(r) = self.edit(name, cx, |e| e.move_clips(&d.ids, dbeats, dtracks, d.copy)) {
                    if d.copy {
                        self.sel.replace(r);
                        self.share_sel(cx);
                    }
                }
            }
            Plan::Trim { left, edge } => {
                self.edit("Trim", cx, |e| e.trim(&d.hit.id, left, edge));
            }
        }
    }
    fn overlay(&self, cx: &App) -> Overlay {
        let mut ov = Overlay { sel: self.sel.set(), ..Default::default() };
        (ov.range, ov.insert) = self.marks_ov(cx);
        if let Some(doc) = &self.doc {
            let song = doc.read(cx).song.clone();
            let m = self.mix.read(cx);
            ov.mix = self.data.project.tracks.iter().map(|t| (t.id.clone(), (m.volume(&song, &t.id), m.pan(&song, &t.id)))).collect();
            if song.picture.video.is_some() { ov.cuts = cut_beats(&song); }
        }
        self.launcher_ov(&mut ov, cx);
        // A launcher drag over the lanes: where its clips would land, one loop long each.
        if let Some(d) = &self.launch_drag {
            if let Some((bar, row)) = d.at.and_then(|(x, y)| self.launch_drop(x, y)) {
                let rows: HashMap<&str, usize> = self.data.project.tracks.iter().enumerate().map(|(i, t)| (t.id.as_str(), i)).collect();
                for c in self.launch_items(d, cx) {
                    let r = if d.track.is_some() { row } else { rows.get(c.track.as_str()).copied() };
                    if let Some(r) = r { ov.ghosts.push((r, bar, c.len.max(1.0) / project::PPQ)); }
                }
            }
        }
        if let Some(doc) = &self.doc {
            let song = doc.read(cx).song.clone();
            let (ox, oy, _, ah) = self.area.get();
            let env = lanes::Env { tl: &self.data.project, song: &song, geo: lanes::Geo::new(self.view.x_beats, self.view.y_px, self.view.ppb, TRACK_H), header_w: self.view.lanes_x(), ruler_h: RULER_H, origin: (ox, oy) };
            let first = (self.view.y_px / TRACK_H).floor().max(0.0) as usize;
            ov.lanes = self.lanes.read(cx).frame(&env, first..first + ((ah / TRACK_H).ceil() as usize + 2));
        }
        if let Some(d) = self.drag.as_ref().filter(|d| d.moved && !matches!(d.hit.zone, Zone::Body)) {
            let spec = self.spec(d, cx);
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
        self.view.ppb = self.view.ppb.clamp(MIN_PPB, gpui_timeline::samples::max_ppb(self.data.project.bpm));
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
        gpui_timeline::info::audio(cx, if live.is_some() { "Audio ready" } else if status.starts_with("Connecting") { "Starting audio…" } else { "No audio" });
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
                let right = self.view.x_beats + (cw - self.view.lanes_x()) as f64 / self.view.ppb;
                // Margins from what's in view: deep in, the window holds less than a beat.
                let span = right - self.view.x_beats;
                if self.view.playhead > right - (span * 0.1).min(1.0) || self.view.playhead < self.view.x_beats {
                    self.view.x_beats = self.view.playhead - (span * 0.1).min(2.0);
                }
                window.request_animation_frame();
            } else {
                self.view.playhead = self.stopped_at;
            }
        } else if status.starts_with("Connecting") {
            window.request_animation_frame();
        }

        if self.picture_on { self.feed_picture(cx); }
        self.fit_launcher(cx);
        if self.launcher_on && live.is_none() { self.feed_mix(false, cx); } // the playhead for launches without the app
        if self.launcher_on && self.mix.read(cx).launcher.active() { window.request_animation_frame(); }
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
        // Nothing in the toolbar is cut or squeezed to a letter a line (Leo: full text): the name wraps between words
        // inside a header's width, and the status, then the meter, then the info show only while the column has room for them whole.
        // Widths are estimated from the characters (about 6.3 px each at the body size); the launcher's controls ~260 px.
        let est = |s: &str| s.chars().count() as f32 * 6.3 + 16.0; // + the toolbar's gap
        let room = self.area.get().2;
        let fixed = est(&name).min(theme::W_HEADER) + est(&pos) + if self.in_shell { 0.0 } else { CHROME_W }
            + if self.launcher_on { 260.0 } else { 120.0 } + if self.doc.as_ref().is_some_and(|d| d.read(cx).song.picture.video.is_some()) { 80.0 } else { 0.0 };
        let show_status = room >= fixed + est(&status);
        let fixed = fixed + if show_status { est(&status) } else { 0.0 };
        let show_meter = room >= fixed + est(&meter);
        let show_info = show_meter && room >= fixed + est(&meter) + est(&info);
        let area = self.area.clone();
        let (deep_live, me) = (live.clone(), cx.entity().downgrade());
        let lane_menu = self.doc.as_ref().and_then(|doc| { let song = doc.read(cx).song.clone(); self.lanes.read(cx).menu_element(&self.lanes, doc, &song) });

        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            // Commands come from the table (commands.rs); a key no command took still reaches the lanes here.
            .key_context("Editor Timeline")
            .on_action(cx.listener(|this, _: &commands::PlayStop, _, cx| { this.toggle_play(); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::GoToStart, _, cx| { this.relocate(0.0); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Undo, _, cx| { this.undo(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Redo, _, cx| { this.undo(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Save, _, cx| {
                if let Some(doc) = this.doc.clone() {
                    let r = doc.update(cx, |d, _| d.edit.save());
                    *this.shared.status.lock().unwrap() = match r { Ok(()) => "Saved".into(), Err(e) => format!("Not saved: {e}") };
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &commands::NextCut, _, cx| { this.go_to_cut(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::PreviousCut, _, cx| { this.go_to_cut(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Split, _, cx| { if !this.split(cx) { this.split_at_playhead(cx); } cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Cut, _, cx| { this.cut(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Copy, _, cx| { this.copy(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Paste, _, cx| { this.paste(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Duplicate, _, cx| { this.duplicate(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::NudgeLeft, _, cx| { this.nudge(-1.0, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::NudgeRight, _, cx| { this.nudge(1.0, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::DeleteTime, _, cx| { this.delete_time(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::InsertSilence, _, cx| { this.insert_silence(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SelectAll, _, cx| { this.select_all(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Deselect, _, cx| { this.deselect(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Delete, _, cx| {
                // Selected automation points go first, then the selected clips.
                if this.lane_call(cx, |l, _, d, lc| l.key("delete", lanes::Mods { shift: false, alt: false, cmd: false }, d, lc)) != Some(true)
                    && !this.clear_range(cx)
                {
                    this.delete_selected(cx);
                }
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let k = &ev.keystroke;
                let cmd = k.modifiers.platform || k.modifiers.control;
                let m = lanes::Mods { shift: k.modifiers.shift, alt: k.modifiers.alt, cmd };
                if this.lane_call(cx, |l, _, d, lc| l.key(k.key.as_str(), m, d, lc)) == Some(true) {
                    cx.notify();
                }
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
                    .when(!self.in_shell && !window.is_fullscreen(), |d| d.pl(px(CHROME_W))) // alone: the window buttons' room
                    .bg(theme::c(theme::FILL_2))
                    .border_b_1()
                    .border_color(theme::c(theme::EDGE))
                    .id("toolbar")
                    .map(|d| title_bar(d, &self.chrome_move))
                    // The toolbar never grows past its column (its controls stayed over the side panel's tabs):
                    // the name, info and status wrap to a second line between words (no cut text), the position and the launcher controls keep their place.
                    .min_w_0()
                    .overflow_hidden()
                    .child(div().flex_none().max_w(px(theme::W_HEADER)).font_weight(FontWeight::MEDIUM).child(name))
                    .when(show_info, |d| d.child(div().flex_none().whitespace_nowrap().text_color(theme::c(theme::FG_2)).child(info)))
                    .child(div().flex_none().whitespace_nowrap().font_weight(FontWeight::MEDIUM).child(pos))
                    .when(show_meter, |d| d.child(div().flex_none().whitespace_nowrap().text_color(theme::c(theme::FG_2)).child(meter)))
                    .child(div().flex_1().when(show_status, |d| d.whitespace_nowrap().text_color(theme::c(theme::FG_2)).child(status)))
                    .when(self.doc.as_ref().is_some_and(|d| d.read(cx).song.picture.video.is_some()), |d| d.child(
                        div().id("picture").flex_none().px(theme::sp(2.)).py(theme::sp(0.5)).rounded(px(theme::R2)).cursor_pointer()
                            .bg(theme::c(if self.picture_on { theme::FILL_4 } else { theme::FILL_3 })) // a lit toggle is grey: blue is for the main action
                            .text_color(theme::c(if self.picture_on { theme::WHITE } else { theme::FG }))
                            .child("Picture")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_picture(cx))),
                    ))
                    .when(self.doc.is_some(), |d| d.child(
                        // View › Show Clip Launcher on the web: lit while it shows.
                        div().id("clip-launcher").flex_none().px(theme::sp(2.)).py(theme::sp(0.5)).rounded(px(theme::R2)).cursor_pointer()
                            .bg(theme::c(if self.launcher_on { theme::ACCENT } else { theme::FILL_3 }))
                            .text_color(theme::c(if self.launcher_on { theme::WHITE } else { theme::FG }))
                            .child("Clip Launcher")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_launcher(cx))),
                    ))
                    .when_some(self.doc.clone().filter(|_| self.launcher_on), |d, doc| {
                        // Launch Quantize beside the launcher, as the web's toolbar select (shared, like the tempo).
                        let lq = doc.read(cx).song.session.launch_q.clone();
                        let mut sel = kit::select::Select::new("launch-q", lq).width(84.0);
                        for q in project::edit::LAUNCH_Q { sel = sel.option(q, project::edit::launch_q_label(q)); }
                        d.child(div().flex_none().text_color(theme::c(theme::FG_2)).child("Launch"))
                            .child(sel.on_change(move |v, _, cx| {
                                let v = v.to_string();
                                doc.update(cx, |d, cx| { d.write("Launch Quantize", cx, |e| e.set_launch_q(&v)); });
                            }))
                    })
            )
            .when_some(self.picture.clone().filter(|_| self.picture_on), |d, pv| {
                d.child(div().h(theme::sp(70.)).flex_none().border_b_1().border_color(theme::c(theme::EDGE)).child(pv))
            })
            .child(
                div()
                    .id("timeline-area")
                    .flex_1()
                    .on_hover(|over, _, cx| if !*over { gpui_timeline::info::canvas(cx, ""); gpui_timeline::info::pointer(cx, ""); })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                            // A click on the ruler moves the playhead (the app plays on from there while playing).
                            let (ox, oy, _, _) = this.area.get();
                            let (x, y) = (f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy);
                            if y < RULER_H && x < HEADER_W && this.launcher_on && this.mix.read(cx).launcher.overriding() {
                                this.mix.update(cx, |m, cx| m.back_to_arrangement(cx)); // the corner's Back to Arrangement
                                cx.notify();
                                return;
                            }
                            if this.launch_down(x, y, cx) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if (0.0..RULER_H).contains(&y) && x >= this.view.lanes_x() {
                                let beat = this.view.x_beats + ((x - this.view.lanes_x()) as f64) / this.view.ppb;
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
                            if y >= RULER_H && x >= this.view.lanes_x() {
                                this.mouse_down(x, y, ev.modifiers.shift, ev.modifiers.alt, !ev.modifiers.platform, cx);
                            }
                            window.focus(&this.focus, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        if this.launch_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) {
                            let (ox, oy, _, _) = this.area.get();
                            this.launch_move(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy);
                            cx.notify();
                        }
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
                        if this.range_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) {
                            this.range_move(lx, ly, cx);
                            cx.notify();
                        }
                        if this.drag.is_some() {
                            let (ox, oy, _, _) = this.area.get();
                            this.mouse_move(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, ev.modifiers.alt, !ev.modifiers.platform);
                            cx.notify();
                        }
                        this.hover(lx, ly, cx);
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.launch_up(cx);
                        this.lane_call(cx, |l, e, d, lc| l.up(e, d, lc));
                        this.knob_up(cx);
                        this.mouse_up(cx);
                        cx.notify();
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.launch_up(cx);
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
                            let mx = (f32::from(ev.position.x) - ox - this.view.lanes_x()).max(0.0) as f64;
                            let notches = dy as f64 / 40.0;
                            let at = this.view.x_beats + mx / this.view.ppb;
                            this.view.ppb *= ZOOM_NOTCH.powf(notches);
                            this.view.ppb = this.view.ppb.clamp(MIN_PPB, gpui_timeline::samples::max_ppb(this.data.project.bpm));
                            this.view.x_beats = at - mx / this.view.ppb;
                        } else if this.launcher_on && (HEADER_W..this.view.lanes_x()).contains(&(f32::from(ev.position.x) - ox)) && (dx.abs() > dy.abs() || ev.modifiers.shift) {
                            // Sideways over the launcher: its scene columns scroll, a column at a time.
                            let d = if ev.modifiers.shift { dy } else { dx };
                            let n = this.scenes(cx).len();
                            let f = this.launch_first as i64 - (d / 30.0).round() as i64;
                            this.launch_first = f.clamp(0, n.saturating_sub(this.cells_shown()) as i64) as usize;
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
                                // Samples the deep zoom asked for: fetched now, drawn the frame they arrive.
                                if let Some(l) = &deep_live { // without the app they wait for it
                                    let want = std::mem::take(&mut data.samples.lock().unwrap().want);
                                    if !want.is_empty() { fetch_samples(l, &data, want, &me, cx); }
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
            .children(lane_menu)
    }
}

/// The picture's cut marks in beats of the timeline.
fn cut_beats(song: &project::types::Song) -> Vec<f64> {
    pm::cut_secs(song).into_iter().map(|t| pm::beat_of_secs(song, t)).collect()
}

/// A panel drawn once and kept: GPUI reuses its last drawing until the panel (or something it read) is notified, so
/// a frame of playback redraws the timeline alone, not the browser list, the Chat and the device chain with it.
/// A kept view takes its size from this style, not from its content: each panel fills the box the shell gives it.
fn kept() -> gpui::StyleRefinement {
    gpui::StyleRefinement::default().size_full()
}

/// The window: the timeline alone for a made-up project, else the panels around it.
struct Shell {
    /// A press on the sidebar's top strip (title_bar).
    chrome_move: Rc<Cell<bool>>,
    timeline: Entity<Timeline>,
    panels: Option<(Entity<BrowserPanel>, Entity<DevicePanel>, Entity<SidePanel>)>,
    /// The Session View (made the first time Tab shows it) and whether it shows in the timeline's place.
    doc: Option<Entity<Doc>>,
    mix: Entity<Mix>,
    session: Option<Entity<SessionView>>,
    in_session: bool,
    /// The piano roll: it takes the device chain's place while a MIDI clip is selected.
    roll: Option<Entity<RollView>>,
    /// The info bar along the window's bottom edge.
    info: Entity<gpui_timeline::info::InfoBar>,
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
        timeline.update(cx, |t, _| t.in_shell = true);
        let info = cx.new(|cx| gpui_timeline::info::InfoBar::new(doc.clone(), cx));
        Shell { chrome_move: Rc::default(), timeline, panels, doc, mix, session: None, in_session: false, roll, info }
    }
    /// Tab: the Session View in the timeline's place, and back.
    fn toggle_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let mix = self.mix.clone();
        let peaks = self.timeline.read(cx).data.peaks.clone();
        if self.session.is_none() {
            let v = cx.new(|cx| { let mut v = SessionView::new(doc, mix, cx); v.set_peaks(peaks); v });
            let tl = self.timeline.clone();
            cx.subscribe(&v, move |_, _, ev: &gpui_timeline::session_view::SessionEvent, cx| match ev {
                gpui_timeline::session_view::SessionEvent::Files { paths, track, scene } =>
                    tl.update(cx, |t, cx| t.drop_files(paths.clone(), track.clone(), scene.clone(), cx)),
            }).detach();
            self.session = Some(v);
        }
        let view = self.session.clone().unwrap();
        self.in_session = !self.in_session;
        gpui_timeline::info::session(cx, self.in_session);
        let f = if self.in_session { view.read(cx).focus_handle().clone() } else { self.timeline.read(cx).focus.clone() };
        window.focus(&f, cx);
        cx.notify();
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((browser, devices, side)) = self.panels.clone() else {
            return div().size_full().flex().flex_col().child(div().flex_1().min_h_0().child(self.timeline.clone())).child(self.info.clone());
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
        let clip = self.doc.as_ref().and_then(|d| roll::first_midi_clip(&d.read(cx).song, d.read(cx).selected_clips.ids()));
        let roll = self.roll.clone().filter(|r| { r.update(cx, |r, cx| r.set_clip(clip.clone(), cx)); clip.is_some() });
        div()
            .size_full()
            // The window's commands; the timeline answers Play, Undo and Redo itself while it has the keyboard.
            .key_context("Editor")
            .on_action(cx.listener(|this, _: &commands::ToggleSessionView, window, cx| this.toggle_session(window, cx)))
            .on_action(cx.listener(|this, _: &commands::PlayStop, _, cx| this.timeline.update(cx, |t, cx| { t.toggle_play(); cx.notify() })))
            .on_action(cx.listener(|this, _: &commands::Undo, _, cx| this.timeline.update(cx, |t, cx| t.undo(false, cx))))
            .on_action(cx.listener(|this, _: &commands::Redo, _, cx| this.timeline.update(cx, |t, cx| t.undo(true, cx))))
            .flex()
            .flex_col()
            .bg(theme::c(theme::PAGE))
            .child(div().flex_1().min_h_0().flex().child(
                // The sidebar runs the window's height, as Finder's and Mail's: its top strip, level with the toolbar,
                // holds the window buttons and moves the window.
                div()
                    .w(px(theme::W_BROWSER))
                    .flex_none()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("sidebar-top")
                            .h(px(TOOLBAR_H))
                            .flex_none()
                            .bg(theme::c(theme::FILL_2))
                            .border_b_1()
                            .border_r_1()
                            .border_color(theme::c(theme::EDGE))
                            .map(|d| title_bar(d, &self.chrome_move)),
                    )
                    .child(div().flex_1().min_h_0().child(browser.cached(kept()))),
            )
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
                        None => div().flex_none().h(px(gpui_timeline::panels::devices::HEIGHT)).child(devices.cached(kept())),
                    }),
            )
            .child(div().w(px(theme::W_SIDE)).flex_none().h_full().child(side.cached(kept()))))
            .child(self.info.clone())
    }
}

/// Reads chunks of the files' samples from the app's media store (at each file's own rate, its first channel) and
/// redraws the timeline as each arrives. A chunk that fails is asked again 2 s later, at most 3 times.
fn fetch_samples(l: &Arc<Live>, data: &Data, want: Vec<(String, u64)>, me: &gpui::WeakEntity<Timeline>, cx: &mut App) {
    use gpui_timeline::samples::CHUNK;
    for (hash, chunk) in want {
        let Some(rate) = data.peaks.lock().unwrap().get(&hash).map(|p| p.rate) else { continue };
        let (media, samples, me) = (l.media.clone(), data.samples.clone(), me.clone());
        let h = hash.clone();
        let job = l.handle.spawn(async move { media.pcm(&h, rate, chunk * CHUNK, CHUNK).await });
        cx.spawn(async move |cx| {
            match job.await {
                Ok(Ok(got)) => samples.lock().unwrap().put(&hash, chunk, got.channels.into_iter().next().unwrap_or_default()),
                _ => {
                    cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                    if !samples.lock().unwrap().retry(&hash, chunk) { return; }
                }
            }
            let _ = me.update(cx, |_, cx| cx.notify());
        })
        .detach();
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
    Data { project, peaks, samples: Arc::default(), offsets, synth, max_len, end_beats, heads: Mutex::new(HashMap::new()) }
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
    #[cfg(feature = "native")]
    native::run_helper_if_asked();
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
    #[cfg(feature = "native")]
    let native = (!no_app && !bench).then(|| native::start_engine(&app_data, check_only));
    #[cfg(feature = "native")]
    if native.is_some() && !check_only && spec == "synthetic:100x50" {
        if let Some(p) = native::last_project() {
            spec = p; // state restoration: the project that was open last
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
    #[cfg(feature = "native")]
    let opened_path = opened.as_ref().filter(|_| !bench).map(|o| o.path.clone());
    if let (Some(o), false, false) = (opened, bench, no_app) {
        start_app(o, data.clone(), shared.clone(), app_data.clone());
    } else {
        *shared.status.lock().unwrap() = if bench { String::new() } else { "No app: not connected".into() };
    }

    let app = application();
    #[cfg(feature = "native")]
    if let Some(n) = &native {
        app.on_open_urls(native::open_urls(n));
    }
    app.run(move |cx: &mut App| {
        #[cfg(feature = "native")]
        if let Some(n) = &native {
            native::in_app(n, cx);
            if let Some(p) = &opened_path {
                native::opened(p, cx); // Open Recent and the next launch's project
            }
        }
        if bench {
            gpui::set_trace_enabled(true);
        }
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx); // ds-ok: window size
        #[allow(unused_mut)]
        let mut window_bounds = WindowBounds::Windowed(bounds);
        #[cfg(feature = "native")]
        let places = native.is_some().then(|| app_data.clone());
        #[cfg(feature = "native")]
        if let Some(b) = places.as_deref().and_then(native::window_bounds) {
            window_bounds = b; // where it was on this screen setup
        }
        let title = data.project.name.clone(); // the Window menu's and Mission Control's name
        cx.open_window(
            WindowOptions {
                window_bounds: Some(window_bounds),
                // The toolbar is the title bar (Mac HIG, unified toolbar): the window buttons sit inside it.
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(title.into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(CHROME_X), px((TOOLBAR_H - 16.0) / 2.0))), // ds-ok: AppKit's 16 px window buttons
                }),
                ..Default::default()
            },
            move |window, cx| {
                kit::init(cx);
                gpui_timeline::info::Info::init(cx);
                commands::init(cx);
                #[cfg(feature = "native")]
                native_menus::set_editor_menus(cx, std::sync::Arc::new(commands::menus));
                let doc = doc.map(|d| cx.new(|_| d));
                #[cfg(feature = "native")]
                native::set_open(opened_path.clone(), doc.clone(), cx); // the save question and Open know it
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
                                DocEvent::Selected(_) | DocEvent::ClipsSelected => {}
                            })
                        })
                        .collect();
                    subs.push(cx.observe(&lanes, |_, _, cx| cx.notify()));
                    Timeline {
                        view: View { x_beats: 0.0, y_px: 0.0, ppb: 12.0, playhead: 0.0, launch_w: 0.0 },
                        bench: bench.then(|| bench::Bench::new(spec.clone())),
                        quit_at: seconds.map(|s| Instant::now() + Duration::from_secs_f64(s)),
                        shared,
                        focus: cx.focus_handle(),
                        stopped_at: 0.0,
                        want_playing: false,
                        autoplay,
                        doc: doc.clone(),
                        sel: Default::default(),
                        behind: Default::default(),
                        drag: None,
                        data,
                        area: Rc::new(Cell::new((0.0, TOOLBAR_H, 0.0, 0.0))),
                        chrome_move: Rc::default(),
                        in_shell: false,
                        _subs: subs,
                        mix: {
                            cx.subscribe(&mix, Timeline::on_mix).detach();
                            mix.clone()
                        },
                        patch: Default::default(),
                        knob: None,
                        launcher_on: gpui_timeline::prefs::get_bool("launcher").unwrap_or(false),
                        picture: None,
                        picture_on: false,
                        picture_path: None,
                        picture_sub: None,
                        picture_song: (0, 0),
                        pop_check: 0,
                        pop_at: None,
                        launch_first: 0,
                        launch_drag: None,
                        range_drag: None,
                        clipboard: Default::default(),
                        play_from: None,
                        lanes,
                    }
                });
                let focus = timeline.read(cx).focus.clone();
                window.focus(&focus, cx);
                #[cfg(feature = "native")]
                if let Some(dir) = places {
                    // GPUI on a Mac opens a window at a content size but reports its frame (title bar included):
                    // keep the place minus that difference, or it grows by a title bar each launch.
                    let pad = native::frame_pad(window_bounds, window.window_bounds());
                    native::save_window_bounds(&dir, window.window_bounds(), pad);
                    // Keeps the window's place as it moves, resizes or goes full screen.
                    timeline.update(cx, |_, cx| {
                        cx.observe_window_bounds(window, move |_, w, _| {
                            native::save_window_bounds(&dir, w.window_bounds(), pad)
                        })
                        .detach()
                    });
                }
                cx.new(|cx| Shell::new(timeline, doc, side, mix, cx))
            },
        )
        .unwrap();
        cx.activate(true);
    });
    Ok(())
}
