//! The GPUI app (M2b, M3b): opens a project folder or .togeda with the `project` crate's reader, draws its
//! timeline, hands it to the Togeda app (media, ESN1 snapshot) and plays it there. Space plays and stops, a click on the
//! ruler moves the playhead. Editing (edit.rs, through `project::edit::Editor`): click selects (Shift adds), the name bar
//! drags clips (snap to grid, Cmd frees it, across tracks, Option copies), edges trim, S splits at the playhead, Delete
//! removes, Cmd+Z / Cmd+Shift+Z undo and redo; every edit resends the snapshot and saves the .togeda.
//! A real project opens in the shell: the browser panel on the left, the timeline with the device chain under it, and
//! Comments or History on the right (panels/). They share one `Entity<Doc>`: one undo history, one
//! selection; every write ends in `DocEvent::Changed`, which is where the timeline resends the snapshot and saves.
//! Tab swaps the timeline for the Session View (clip launcher and mixer: session_view/, mixer/); this person's solo and
//! launches (`Mix`) go into every snapshot sent.
//! Usage: gpui-timeline [project folder | file.togeda | synthetic:TxC] [--app-data DIR] [--no-app]
pub mod zoom;
pub(crate) mod linux_bar;
#[cfg(feature = "native")]
mod native;
#[cfg(feature = "native")]
pub(crate) mod native_menus;
#[cfg(all(feature = "native", not(target_os = "macos")))]
mod desktop_shell;
pub(crate) mod draw;
mod draw_keep;
mod picture_view;
pub use draw::{paint_lab_clip, with_lab_look};
pub(crate) use draw::{paint_loop_corner, text as lab_text, vgroove};
pub(crate) mod timeline;
pub(crate) mod trace_hooks;
mod shell;
pub(crate) mod splitter;
mod toolbar_view;
mod loader;
mod open;
mod run;
mod proj_shell;
mod tabs;
#[cfg(test)]
mod click_tests;
#[cfg(test)]
mod hit_tests;
#[cfg(test)]
#[cfg(test)]
mod canrun_tests;
#[cfg(test)]
mod edge_scroll_tests;

pub use run::run;

/// The window's edited dot follows the open projects: on while any has edits since its last Save.
pub(crate) fn edited_dot(cx: &mut App) {
    #[cfg(feature = "native")]
    native::sync_edited(cx);
    #[cfg(not(feature = "native"))]
    let _ = cx;
}

/// The project as a doc holds it, for the engine (unsaved edits included).
pub(crate) fn opened_now(doc: &crate::panels::Doc) -> editor_core::session::Opened {
    editor_core::session::opened_from(&doc.edit.path, (*doc.edit.song()).clone(), doc.edit.plugin_states().clone())
}
#[cfg(feature = "shots")]
mod shots;
#[cfg(feature = "shots")]
pub use shots::shots;
#[cfg(feature = "shots")]
pub use shots::Counting;
#[cfg(feature = "shots")]
mod guide_shots;
#[cfg(feature = "shots")]
pub use guide_shots::{PartPage, guide_shots, lab_parts};
use timeline::*;
use shell::*;
use open::*;


use gpui::{
    App, Bounds, Context, Entity, FocusHandle, KeyDownEvent, Subscription, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ScrollDelta, ScrollEvent, Window, WindowBounds, WindowOptions, canvas, div, point, prelude::*, px, size,
};
use crate::app::zoom::application;
use crate::commands;
use crate::edit::{self, DragSpec, EditDoc, Hit, Plan, Zone};
use crate::picture::PictureEvent;
use crate::picture_mount as pm;
use crate::kit::{self, theme};
use crate::lanes::{self, Lanes};
use crate::panels::side::Kind as SideKind;
use crate::panels::{BrowserPanel, DevicePanel, Doc, DocEvent, Library, SidePanel};
use crate::mixer::{self, Mix, MixEvent, playback};
use crate::session::{self, Live, Opened};
use crate::roll::{self, RollView};
use crate::session_view::SessionView;
use project::Project;
use std::{
    cell::{Cell, RefCell},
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
/// A take lane header's Copy to Main button, from the header's left and the lane's top: x, y, w, h.
pub fn take_copy_btn() -> (f32, f32, f32, f32) { (header_w() - 96.0, 4.0, 88.0, theme::H_CTL - 8.0) }
/// A take lane header's play button (hear this take throughout), the same way.
pub const TAKE_PLAY_BTN: (f32, f32, f32, f32) = (10.0, 4.0, 20.0, theme::H_CTL - 8.0);
/// The track headers' width: the splitter between them and the lanes sizes it (`editor_core::header::w`).
pub fn header_w() -> f32 { crate::header::w() }
pub const BEATS_PER_BAR: f64 = 4.0;
/// The quiet words in the drop area between the last track and the pinned returns and Main (Live's).
pub const DROP_WORDS: &str = "Drop files and plug-ins here";
pub const ZOOM_NOTCH: f64 = 1.28; // Leo: 1.28x per wheel notch
pub const MIN_PPB: f64 = 0.05;

/// Everything the painter needs, shared cheaply with the canvas closure.
pub struct Data {
    /// Shared, so laying the rows out again (a track height, take lanes) never copies the clips.
    pub project: Arc<Project>,
    /// Waveform summaries by file hash; the app's answers arrive after the window is up.
    pub peaks: crate::PeakStore,
    /// Samples read for a deep zoom (past the finest peak), by file hash and chunk.
    pub samples: Arc<Mutex<crate::samples::Samples>>,
    /// Where a clip's audio starts inside its file, in beats (the full reader's `span.o`).
    pub offsets: Arc<HashMap<String, f64>>,
    /// A made-up project: files without peaks draw a made-up waveform (a real project draws a flat line).
    pub synth: bool,
    /// Longest clip per track, so a visible-range search can start from a binary search.
    pub max_len: Vec<f64>,
    pub end_beats: f64,
    /// Name bars taller than one line (a MIDI clip's wrapped name), by clip id, as last painted; the hit test reads them.
    pub heads: Mutex<HashMap<String, f32>>,
    /// Each header as last painted (its name, chips and lines), by track id and Main's `MAIN_ID`: the hit tests read it.
    pub painted: Mutex<HashMap<String, crate::header::Painted>>,
    /// The rows from top to bottom: each track, then its take lanes when they show (editor_core::rows).
    pub rows: Arc<crate::rows::Rows>,
    /// Automation lanes in their own rows under each track, as laid out in `rows`.
    pub autos: Vec<usize>,
    /// Each track's number of inserts (Main's under `MAIN_ID`), which sets its header's height (`inserts::counts`).
    pub fx: HashMap<String, usize>,
    /// "2 of 4" on a clip's name bar when other sounds are offered for it (sound options), by clip id.
    pub tags: HashMap<String, String>,
    /// The clip the Detail View shows (the thread, pick 11): its body in Live's selection shade (#837).
    pub open: Mutex<Option<String>>,
    /// The notes selected in the piano roll (`project::note_key` of their ids): the open clip draws them as the roll
    /// does (#838).
    pub open_notes: Mutex<Arc<HashSet<u64>>>,
    /// The project's bars (its signatures): the Bar grid, Nudge and the loop's bars go by them.
    pub bars: crate::ruler::Bars,
}

/// What the painter adds over the project: the selection and where a drag would drop.
#[derive(Default, Clone)]
pub struct Overlay {
    pub sel: Arc<HashSet<String>>,
    /// This person's loop (beats): the brace, and lines down the tracks while it plays.
    pub looped: crate::looping::Loop,
    /// The toolbar's grid: the lines drawn down the lanes, through clips and on the ruler are the ones edits snap to.
    pub grid: crate::grid::Grid,
    /// The brace is picked (Live's keys): drawn with the accent's outline.
    pub brace: bool,
    /// Punch In/Out's range while it's on (beats): a red bar under the loop's place in the ruler and lines down the tracks.
    pub punch: Option<(f64, f64)>,
    /// While a clip is dragged and its edge snapped to another clip's edge, a section, the loop or the playhead
    /// (motion rec 30): that place (beats), a line down the tracks for as long as it holds.
    pub snap_line: Option<f64>,
    /// The sections' pills in the ruler's top strip, and where the painter leaves them for the pointer.
    pub sections: Vec<SectionOv>,
    pub pills: Rc<RefCell<Vec<(String, crate::sections::Pill)>>>,
    /// (track row, start, length) in beats.
    pub ghosts: Vec<(usize, f64, f64)>,
    /// Each track's volume (dB) and pan as this person hears them now (a held knob included), for the header knobs.
    pub mix: HashMap<String, (f64, f64)>,
    /// Each track header's chips and Record Enable (timeline_header.rs).
    pub heads: HashMap<String, crate::header::Head>,
    /// Each track's (and the picture's) chat: its messages and whether one is new to this person (`Doc::chat_counts`).
    pub chats: std::rc::Rc<HashMap<String, (usize, bool)>>,
    /// MIDI Map Mode while it is on: the headers' controls tinted, the picked one outlined, mapped ones' words.
    pub map: Option<std::rc::Rc<crate::midimap_link::Marks>>,
    pub launcher: Option<LauncherOv>,
    /// The automation lanes in view (lanes/).
    pub lanes: lanes::Frame,
    /// Each track's inserts in its header with what the app reports of them, and the lines after them (Output, mix
    /// group, Input); the painter fits them to the header (timeline_inserts.rs).
    pub inserts: HashMap<String, Vec<crate::inserts::Line>>,
    pub tails: HashMap<String, Vec<crate::inserts::Line>>,
    /// Each track's output level (left, right) on the fader's scale, for the meter at its header's right.
    pub meters: HashMap<String, crate::kit::meter::Levels>,
    /// Controls automation drives now, "vol:<id>" / "pan:<id>" (motion rec 23).
    pub automated: std::collections::BTreeSet<String>,
    /// Each track's automation mode as its header's picker says it ("Read", "Touch", "Latch"), Main's under `MAIN_ID`.
    pub modes: HashMap<String, String>,
    /// Automation shows (the corner's Automation button is lit); the project has a picture (no "+ Video").
    pub auto_show: bool,
    pub video: bool,
    /// Where a dragged insert or card would drop: the header's key in `inserts` (Main's `MAIN_ID`) and the place.
    pub ins_drop: Option<(String, usize)>,
    /// The track whose chain's end a plug-in picked in the browser goes to (its header's "+" lit).
    pub ins_pick_end: Option<String>,
    /// The insert a plug-in picked in the browser will replace (Swap… waiting): the header's key and the unit.
    pub ins_swap: Option<(String, String)>,
    /// The header volume or pan box a single click picked (its track, whether it is the pan): drawn with the ring (13a).
    pub box_picked: Option<(String, bool)>,
    /// Main's output level (left, right) on the fader's scale, for the meter in its header.
    pub main_meter: crate::kit::meter::Levels,
    /// Main's Mono and Bypass checks, lit while on (mixer::Mix, for me only).
    pub checks: (bool, bool),
    /// The Solo/Cue switch on Cue (G1 of the cue options): S shows a headphone, Main's switch says cue.
    pub cue_mode: bool,
    /// Main's loudness while the app plays: momentary, short-term, integrated LUFS and true peak (None without the app).
    pub loud: Option<[f64; 4]>,
    /// The picture's cut marks, in beats (yellow lines in the ruler).
    pub cuts: Vec<f64>,
    /// The song, for the ruler's and grid's bars (its signature changes) and the times at the deepest zoom.
    pub song: Option<std::rc::Rc<project::Song>>,
    /// Dropouts heard while playing, in beats (yellow marks in the play strip; the Audio panel lists them).
    pub drops: Vec<f64>,
    /// Selected time: start and end in beats, the rows it covers.
    pub range: Option<(f64, f64, Vec<usize>)>,
    /// The insert line: beat and row.
    pub insert: Option<(f64, usize)>,
    /// The insert line's soft pulse while stopped (web micro-pulse: 1 to 0.55 and back every 1.2 s): its opacity.
    pub insert_alpha: f32,
    /// A fade handle being dragged: the clip, which fade, its length in beats.
    pub fade: Option<(String, bool, f64)>,
    /// A fade's curve diamond being dragged: the clip, which fade, the shape it would get.
    pub bend: Option<(String, bool, project::Shape)>,
    /// A crossfade's shared handle being dragged: the clip after the edit, the shape both curves would get.
    pub xbend: Option<(String, project::Shape)>,
    /// A header dragged to a new place: the y (in the rows) of the line that shows where it lands.
    pub reorder: Option<f32>,
    /// A take dragged: its track, the take lane it would sit on (None: the track's row), start and length in beats.
    pub take_ghost: Option<(usize, Option<usize>, f64, f64)>,
    /// The clip under the pointer: it shows its fade handles, as the selected clips do.
    pub hover: Option<String>,
    /// Selected time on a take lane: track row, lane, start and end in beats.
    pub take_sel: Option<(usize, usize, f64, f64)>,
    /// The take this person hears throughout its track: track row, lane.
    pub audition: Option<(usize, usize)>,
    /// The take being recorded: its track row and where it started (beats); it reaches the playhead.
    pub recording: Option<(usize, f64)>,
    /// That take's waveform so far (motion rec 26): this pass's peaks (0-255) spread from its start to its end (beats).
    pub rec_wave: Option<(f64, f64, Vec<u8>)>,
    /// Strip Silence's preview: track row, start and end in beats, whether that stretch stays.
    pub strip: Vec<(usize, f64, f64, bool)>,
    /// Quantize Audio's preview: its tracks' rows, and each hit with where it goes (beats).
    pub quant: Option<(Vec<usize>, Vec<(f64, f64)>)>,
    /// The tempo track under the ruler while it shows.
    pub tempo: Option<TempoOv>,
    /// Comment pins (timeline_pins.rs).
    pub pins: Vec<PinOv>,
    /// Agents' cursors (where an agent's last run changed things): beat, track row (None: off the tracks shown) and name.
    pub agents: Vec<(f64, Option<usize>, String)>,
    /// An agent's run that just came in, washed once in its color (motion rec 3): beats from and to, row, name, strength.
    pub flashes: Vec<(f64, f64, usize, String, f32)>,
    /// Mix boxes an agent's run just set, washing (motion rec 25): key → (who, strength).
    pub box_washes: HashMap<String, (String, f32)>,
    /// Render with Plug-in's Preview: the clip's track row and where it plays (beats), a line over the clip.
    pub proc_at: Option<(usize, f64)>,
    /// The section notes band under the tempo track while any section has a note or a lock (timeline_notes.rs).
    pub notes: Option<NotesOv>,
    /// The picture track's row at the top of the band under the ruler (timeline_picture_row.rs).
    pub picture: Option<PictureOv>,
}

/// A comment's dot on the timeline: its thread, track row (None: the ruler), start (beats), a shift sideways when
/// several start together, the author's color, whether it is resolved, and whether its card is open.
#[derive(Clone)]
pub struct PinOv { pub thread: String, pub row: Option<usize>, pub beat: f64, pub dx: f32, pub color: u32, pub resolved: bool, pub open: bool }
/// A dot's radius, px.
pub const PIN_R: f32 = crate::kit::theme::P_PIN;

/// A volume or pan box held on a track header: the track, which box, its value (dB or pan), the pointer's y at the start
/// and whether it was a double-click (released without a drag, it types: `kit::types_on`).
#[derive(Clone)]
struct KnobDrag { id: String, pan: bool, v0: f64, x0: f32, y0: f32, moved: bool, types: bool }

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
    /// Control+Cmd (Ctrl+Shift off a Mac): slip inside the clip, stretch on an edge.
    mode: editor_core::edit::Mode,
    /// Shift is down (a fade diamond bends finer).
    fine: bool,
    /// The view's left when the drag began: scrolling by the edge counts as the pointer moving on.
    x0_beats: f64,
    /// The tracks' scroll when the drag began: scrolling by the top or bottom edge counts as the pointer moving on.
    y0_px: f32,
}

#[derive(Clone, Copy)]
pub struct View {
    pub x_beats: f64,
    pub y_px: f32,
    pub ppb: f64,
    pub playhead: f64,
    /// The clip launcher's width between the headers and the lanes (0 while hidden).
    pub launch_w: f32,
    /// The rows under the ruler that stay put (the tempo track), 0 when none show.
    pub band_h: f32,
}
impl View {
    /// Where the tracks start: under the ruler and the rows that stay put.
    pub fn top(&self) -> f32 { RULER_H + self.band_h }
    /// Where the lanes start: after the headers and the clip launcher.
    pub fn lanes_x(&self) -> f32 { header_w() + self.launch_w }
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
    /// This person's loop: sent once the app connects (timeline_loop.rs).
    looped: Mutex<crate::looping::Loop>,
    /// Ends the app thread's link (`start_app`) when dropped.
    link: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    /// While connecting: the project's sound files the app has read, of how many (the info bar's loading line).
    loading: Mutex<(usize, usize)>,
    /// Why the app couldn't be reached or couldn't start its engine, for the Audio menu; cleared once connected.
    why: Mutex<Option<String>>,
    /// The Audio menu's Try Again: the app thread's wait before the next try ends now.
    retry: tokio::sync::Notify,
    /// What the last `start_app` connected (the project file and the app's data folder), for `relink`.
    linked: Mutex<Option<(PathBuf, PathBuf)>>,
    /// Long jobs running for this tab (Commit Track, Render with Plug-in, kits, imports): the Quit question lists them,
    /// and a tab sent behind keeps its link to the engine while one runs, so the job finishes.
    jobs: Mutex<Vec<&'static str>>,
}

/// A running job (`Shared::job`): it is listed until this drops, wherever the job's task ends.
struct JobGuard { shared: Arc<Shared>, name: &'static str }
impl Drop for JobGuard {
    fn drop(&mut self) {
        let mut j = self.shared.jobs.lock().unwrap();
        if let Some(i) = j.iter().position(|n| *n == self.name) { j.remove(i); }
    }
}

impl Shared {
    /// Starts listing a job named `name` (the Quit question's words); move the guard into the job's task.
    fn job(self: &Arc<Self>, name: &'static str) -> JobGuard {
        self.jobs.lock().unwrap().push(name);
        JobGuard { shared: self.clone(), name }
    }

    /// The names of the jobs running now.
    fn running_jobs(&self) -> Vec<&'static str> { self.jobs.lock().unwrap().clone() }

    /// A tab sent behind lets go of the engine: its connection ends, the engine plays the front tab's project.
    fn unlink(&self) {
        drop(self.link.lock().unwrap().take());
        *self.live.lock().unwrap() = None;
    }

    /// Connects again to what it last connected (Engine Rate: the engine starts again at the new rate, and the
    /// project's snapshot, sounds and plug-ins follow it). Only a tab that is linked now. `now`: the project as the
    /// window holds it (its unsaved edits: the file changes only on Save); else the file is read.
    fn relink(self: &Arc<Self>, data: Arc<Data>, now: Option<editor_core::session::Opened>) -> bool {
        let Some((file, app_data)) = self.linked.lock().unwrap().clone() else { return false };
        if self.link.lock().unwrap().is_none() { return false; }
        let o = match now { Some(o) => o, None => match editor_core::session::open(&file) { Ok(o) => o, Err(_) => return false } };
        self.unlink();
        open::start_app(o, data, self.clone(), app_data);
        true
    }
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
/// `splice`: a step of a held tempo drag, sent without a relocate (`Live::resend_spliced`, rec 8).
struct SendJob { live: Arc<Live>, song: project::Song, tl: Project, patch: playback::Patch, turn: u64, splice: bool }
/// What edits left for another thread (`Timeline::run_behind`): the newest save and snapshot only.
#[derive(Default)]
struct Behind { save: Option<edit::SaveJob>, send: Option<SendJob>, what: String, running: bool }

