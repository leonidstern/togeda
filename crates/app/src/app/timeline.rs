//! The timeline view: the tracks, clips, ruler, launcher column and the keys and mouse that edit them.
use crate::kit::theme::UiType;
use super::*;
use crate::rows::Slot;

// Time selection, clipboard and the insert line: a child module, so it reaches the timeline's own parts.
#[path = "timeline_edit.rs"]
mod timeline_edit;
// Its parts by name for steps by name (crate::targets).
#[path = "timeline_targets.rs"]
mod timeline_targets;
// Right-click menus on clips, selected time, lanes, the ruler and headers.
#[path = "timeline_menu.rs"]
pub(super) mod timeline_menu;
// Comping on take lanes: a take's selection, Copy to Main, Delete on a take.
#[path = "timeline_takes.rs"]
mod timeline_takes;
// Tracks: reorder by header drag, heights, Group Tracks, Restore Last Selection, Select Next Clip.
#[path = "timeline_tracks.rs"]
mod timeline_tracks;
// The pointer's look: what a press would do there, and what a drag is doing.
#[path = "timeline_cursor.rs"]
mod timeline_cursor;
// Main's row at the bottom of the arrangement.
#[path = "timeline_main.rs"]
mod timeline_main;
// Separate Clip at Transients and on Grid.
#[path = "timeline_cut.rs"]
mod timeline_cut;
// The floating panel Strip Silence and Quantize Audio show in.
#[path = "timeline_float.rs"]
mod timeline_float;
// Fades…: the dialog for the picked clips' fade in and out.
#[path = "timeline_fades.rs"]
mod timeline_fades;
// Quantize Audio's panel and preview.
#[path = "timeline_quantize.rs"]
pub(crate) mod timeline_quantize;
// Strip Silence's panel and preview.
#[path = "timeline_strip.rs"]
mod timeline_strip;
#[path = "timeline_kit.rs"]
mod timeline_kit;
#[path = "timeline_tomidi.rs"]
mod timeline_tomidi;
// Crossfade, Trim Clip, Heal, Repeat, Normalize, Reverse, Mute and Lock Clip, Rename Clip.
#[path = "timeline_verbs.rs"]
mod timeline_verbs;
#[path = "timeline_clipedit.rs"]
mod timeline_clipedit;
// The menu bar's own verbs: Paste and Fill, Time ▸, Move to Playhead, aliases, Find Track…, Buffer Size ▸...
#[path = "timeline_menubar.rs"]
mod timeline_menubar;
// What the commands' checks read (editor_core::canrun) and the timeline's drags for crate::drags.
#[path = "timeline_canrun.rs"]
mod timeline_canrun;
use timeline_verbs::TrackCmd;
// Recording a take on the armed track.
#[path = "timeline_record.rs"]
mod timeline_record;

#[path = "timeline_keys.rs"]
mod timeline_keys;
#[path = "timeline_window_settings.rs"]
mod timeline_window_settings;
#[path = "timeline_midi_rec.rs"]
mod timeline_midi_rec;
// MIDI Map mode: controllers mapped to faders, buttons and plug-in knobs.
#[path = "timeline_midimap.rs"]
pub(crate) mod timeline_midimap;
// Controller surfaces: a controller's own layout from its file (the o11's built in).
#[path = "timeline_surface.rs"]
mod timeline_surface;
// Consolidate and Commit Track: sounds the app renders into Audio Files, placed as new clips.
#[path = "timeline_render.rs"]
mod timeline_render;
#[path = "timeline_agents.rs"]
mod timeline_agents;
// Render with Plug-in…: a plug-in rendered onto the selected clips by the app.
#[path = "timeline_process.rs"]
mod timeline_process;
// Loop Playback: L, I and O, and the loop brace in the play strip.
#[path = "timeline_loop.rs"]
mod timeline_loop;
// Sections: the pills in the ruler's top strip and their menu.
#[path = "timeline_sections.rs"]
mod timeline_sections;
pub(super) use timeline_sections::SectionOv;
pub(super) use timeline_tempo::TempoOv;
#[path = "timeline_notes.rs"]
pub(super) mod timeline_notes;
pub(super) use timeline_notes::NotesOv;
// The toolbar's Snap, grid, Nudge, typed displays and the navigation keys.
#[path = "timeline_toolbar.rs"]
pub(super) mod timeline_toolbar;
// Values dragged and stepped in the toolbar (Live's).
#[path = "timeline_value_drag.rs"]
pub(super) mod timeline_value_drag;
// The overview above the ruler.
#[path = "timeline_overview.rs"]
mod timeline_overview;
#[path = "timeline_tempo.rs"]
mod timeline_tempo;
#[path = "timeline_pins.rs"]
mod timeline_pins;
#[path = "timeline_import.rs"]
mod timeline_import;
#[path = "timeline_warp.rs"]
mod timeline_warp;
// Track actions on the headers: rename, inactive, timebase, Record Enable.
#[path = "timeline_header.rs"]
pub(crate) mod timeline_header;
// The corner's "+ Audio" / "+ MIDI" buttons and the inserts in the track headers.
#[path = "timeline_inserts.rs"]
pub(super) mod timeline_inserts;
// The picture window's state: opening it again after an edit, this person's offset and overlay, its size.
#[path = "timeline_picture.rs"]
mod timeline_picture;
// The picture track's row under the ruler: header, filmstrip, cut marks, the ruler's timecode.
#[path = "timeline_picture_win.rs"]
mod timeline_picture_win;
#[path = "timeline_picture_row.rs"]
mod timeline_picture_row;
pub(super) use timeline_picture_row::{PictureOv, Look as PicLook, Sync as PicSync};
// Compare with Earlier Cut… and Conform.
#[path = "timeline_conform.rs"]
mod timeline_conform;

// The bar numbers' drag zoom, the hand, Waveform Zoom, Stop Returns, the selection's flags, snap targets.
#[path = "timeline_nav.rs"]
pub(super) mod timeline_nav;

pub(super) struct Timeline {
    /// Clips the Clip View's Warp still turns on (each finds its tempo first): their writes are one Undo step, held
    /// open until the last is done (`warp_one_done`).
    pub(super) warp_batch: Cell<usize>,
    pub(super) behind: Behind,
    /// A press on the toolbar's empty space, until the pointer moves (then the window moves) or lets go.
    pub(super) chrome_move: Rc<super::shell::TitleBarPress>,
    /// Inside the window's columns (the sidebar's top holds the window buttons), not alone in the window.
    pub(super) in_shell: bool,
    /// The window buttons sit in the toolbar's own row (a window with no tab bar, such as `--bench`): keep their room.
    pub(super) buttons_here: bool,
    /// What the shell shows around the timeline, for the toolbar's lit buttons: the browser, the side panel's tab
    /// ("chat" or "versions", None while it is closed) and the Session View.
    pub(in crate::app) browser_open: bool,
    pub(in crate::app) side_open: Option<&'static str>,
    /// How much of the canvas's right side the Chat or History covers (they float over it, window px): a drag scrolls
    /// at the panel's edge, not under it (#852).
    pub(in crate::app) cover_r: Cell<f32>,
    pub(in crate::app) in_session: bool,
    /// The project was left in Session View last time (its view prefs): the shell opens it there.
    pub(in crate::app) open_in_session: bool,
    pub(super) data: Arc<Data>,
    pub(super) shared: Arc<Shared>,
    pub(super) focus: FocusHandle,
    /// Where Play starts (and where the playhead stands while stopped), in beats.
    pub(super) stopped_at: f64,
    /// Shots: a `motion:play` transport stands as set, with no app to hand it a real one.
    pub(super) shot_playing: bool,
    /// Shots (`engine:fake`): Play and Stop work with no app connected, the playhead standing where play started.
    pub(super) fake_engine: bool,
    /// A click on the bar numbers while playing (Live's scrub area): the jump waits until the playhead reaches the
    /// first beat (Launch Quantize's next step), then goes to the second; the third is where it was clicked, so a
    /// loop's wrap before the step still jumps.
    pub(super) scrub_at: Option<(f64, f64, f64)>,
    /// Shots (`motion:rec@<track>`): a take recording on that track row from that beat, with these peaks.
    pub(super) shot_rec: Option<(usize, f64, Vec<u8>)>,
    /// Shots (`motion:dropout@<beat>`): dropouts the engine reported there while playing, with no app to hear them
    /// (`state`'s `dropouts`; the ruler draws none, issue #901).
    pub(super) shot_drops: Vec<f64>,
    /// Shots (`motion:work@<track>`): an agent at work on these tracks (id, name).
    pub(super) shot_at_work: Vec<(String, String)>,
    pub(super) want_playing: bool,
    /// While playing, a clock that redraws the timeline 120 times a second on its own (#841): the frame requests made
    /// while drawing alone let the window's display link pause until the next mouse move.
    pub(super) play_pump: Option<gpui::Task<()>>,
    pub(super) view: View,
    pub(super) autoplay: bool,
    /// The project being edited (None for a made-up one), shared with the panels; its selection and the drag in progress.
    pub(super) doc: Option<Entity<Doc>>,
    pub(super) sel: edit::Selection,
    pub(super) drag: Option<Drag>,
    /// Where the canvas was last painted (x, y, width, height in window px): the panels around it move it.
    pub(super) area: Rc<Cell<(f32, f32, f32, f32)>>,
    pub(super) _subs: Vec<Subscription>,
    /// This person's mix (solo, launches, meters) and what of it goes into the snapshot.
    pub(super) mix: Entity<Mix>,
    pub(super) patch: playback::Patch,
    pub(super) knob: Option<KnobDrag>,
    /// The clip launcher shows (View › Show Clip Launcher on the web), its sideways scroll, and a press in it.
    pub(super) launcher_on: bool,
    /// The toolbar's Snap, grid, Nudge, typed displays, Follow Playback and zoom history (timeline_toolbar.rs).
    pub(super) tb: timeline_toolbar::Tb,
    pub(super) launch_first: usize,
    pub(super) launch_drag: Option<LaunchDrag>,
    /// Automation lanes drawn over the clips: pointer, keys and the header picker (lanes/).
    pub(super) lanes: Entity<Lanes>,
    /// The picture window (View › Picture): the project's video in its Picture folder, under the playhead.
    pub(super) picture: Option<Entity<crate::picture::PictureView>>,
    pub(super) picture_on: bool,
    /// Pictures from a link this session already downloaded (or tried to), so a failed one isn't asked again and again.
    pub(super) fetched_links: std::collections::HashSet<String>,
    /// Share Picture Copy… is making or uploading the copy.
    pub(super) sharing_picture: bool,
    /// The text of the code picture (.svg, .html or a cut list) the window plays, hashed: an edit to it (an agent's,
    /// a collaborator's) opens the picture again on the same frame, as the web's live reload did.
    pub(super) picture_code: u64,
    /// View › Keep Picture on Top: the picture in a window of its own that floats above the others (else docked).
    pub(super) picture_top: Option<gpui::AnyWindowHandle>,
    /// That window while GPUI opens it (a number per ask, 0 when none): asking again or closing cancels it.
    pub(super) picture_top_opening: u64,
    /// The picture file it plays (the 2-pop check opens its own reader on it) and its event subscription.
    pub(super) picture_path: Option<std::path::PathBuf>,
    pub(super) picture_sub: Option<Subscription>,
    /// The song the picture's pins were last read from (pins are read again only when the doc changed).
    pub(super) picture_song: (usize, usize),
    /// The frames of two cuts are being read for Compare with Earlier Cut….
    pub(super) comparing: bool,
    /// The newest comparison asked for while one runs (the cut's id to compare from, or the one before): it starts next.
    pub(super) compare_next: Option<Option<String>>,
    /// Counts 2-pop checks, so only the newest one's result shows.
    pub(super) pop_check: u64,
    /// The head pop (seconds) the last check read: a moved pop checks again.
    pub(super) pop_at: Option<f64>,
    /// A press on a lane that becomes selected time once it moves (timeline_edit.rs).
    pub(super) range_drag: Option<timeline_edit::RangeDrag>,
    /// What Cut and Copy kept, for Paste.
    pub(super) clipboard: crate::ranges::Clipboard,
    /// Where Play starts while stopped: the selected time or the insert line, until the playhead is moved by hand.
    pub(super) play_from: Option<f64>,
    /// Lets go of a held Space when the keyboard leaves the timeline (its key-up goes elsewhere).
    pub(super) blur_sub: Option<gpui::Subscription>,
    /// The insert line's pulse has a redraw on its way (insert_keep_pulsing).
    pub(super) pulsing: bool,
    /// The open right-click menu (timeline_menu.rs).
    pub(super) ctx_menu: Option<timeline_menu::CtxMenu>,
    /// The clip under the pointer (its fade handles show).
    pub(super) hover_clip: Option<String>,
    /// How many clips Clip FX would render, kept for the project version and selection it was worked out for: the
    /// column and its observer ask on every redraw, and working it out walks every clip (timeline_process.rs). With it
    /// how many times it was worked out (`fx_plans` in the shots glance).
    pub(super) fx_copies: std::cell::RefCell<(Option<(u64, usize)>, u32)>,
    /// The pointer's look over the canvas (timeline_cursor.rs).
    pub(super) cursor: gpui::CursorStyle,
    /// The tracks this person hid in the Tracks list, as the rows were last laid out with (the Doc keeps them).
    pub(super) hidden_mine: std::collections::BTreeSet<String>,
    /// This person's loop (beats) and a press in the play strip (timeline_loop.rs).
    pub(super) looped: crate::looping::Loop,
    /// Click, Countoff and Low Latency Monitoring as this Mac keeps them (recs 1, 2, 4; record.rs ClickPrefs).
    pub(super) click: crate::record::ClickPrefs,
    /// This person's punch range (beats) and whether Punch In/Out is on (recs 3): Record keeps only that range.
    pub(super) punch: Option<(f64, f64)>,
    pub(super) punch_on: bool,
    /// The loop as the app last got it: off while a launched clip plays (loop_wait).
    pub(super) loop_sent: Option<crate::looping::Loop>,
    /// A jump while playing (beats from, to) the launched clips still have to follow (relocate, then the frame).
    pub(super) launch_jump: Option<(f64, f64)>,
    pub(super) loop_drag: Option<timeline_loop::LoopDrag>,
    /// The loop brace was clicked with Live's keys: the arrows move and size it (Live's brace keys, pick 11).
    pub(super) brace_picked: bool,
    /// The press went down on the lanes or the ruler (a moment), not a track's header: only then does the mouse-up
    /// finish a comment's spot pick (Add Comment), so a pan or volume drag on a header stays only that.
    pub(super) press_on_time: bool,
    /// A press on a section's pill, and a section's name being typed.
    pub(super) sec_drag: Option<timeline_sections::SectionDrag>,
    pub(super) naming: Option<timeline_sections::Naming>,
    /// A track's name being typed in place over its header.
    pub(super) head_naming: Option<timeline_header::HeadNaming>,
    /// A volume or pan box being typed in place (a click on it without a drag).
    pub(super) box_typing: Option<timeline_header::BoxTyping>,
    /// A header volume or pan box picked by a single click (track, pan): ↑/↓ step it until Esc or a click elsewhere,
    /// as the toolbar's values (inputs audit 13a, Leo 2026-12-05).
    pub(super) box_picked: Option<(String, bool)>,
    pub(super) box_pick_focus: Option<gpui::FocusHandle>,
    /// A My Library file dragged over a track: the drop mark's x, top and height (canvas px).
    pub(super) file_drop: Option<(f32, f32, f32)>,
    /// The section pills as drawn last frame (marker id, pill), for the pointer.
    pub(super) pills: Rc<RefCell<Vec<(String, crate::sections::Pill)>>>,
    /// The overview: shown (per person), a press on it, its length held while dragging, its x and width as drawn.
    pub(super) overview_on: bool,
    pub(super) ov_drag: Option<timeline_overview::OverviewDrag>,
    pub(super) ov_held: Option<f64>,
    pub(super) ov_strip: Rc<Cell<(f32, f32)>>,
    /// The overview's tracks drawn once into a picture, kept until the project, the strip's size or length changes.
    pub(super) ov_pic: Rc<std::cell::RefCell<timeline_overview::Kept>>,
    /// The tempo track (timeline_tempo.rs): this person's choice to show it, the selected change, a drag, the change
    /// under the pointer.
    pub(super) tempo_choice: Option<bool>,
    pub(super) tempo_sel: Option<String>,
    pub(super) tempo_drag: Option<timeline_tempo::TempoDrag>,
    pub(super) tempo_hover: Option<String>,
    /// The section notes band (timeline_notes.rs).
    pub(super) notes: timeline_notes::NotesState,
    /// The picture track's filmstrip reader (timeline_picture_row.rs) and the screen's device pixels per point.
    pub(super) film: timeline_picture_row::StripState,
    pub(super) dpr: f32,
    /// The floating picture window being moved or sized (timeline_picture_win.rs).
    pub(super) pic_win: timeline_picture_win::WinState,
    /// Tracks whose take lanes show, for this person (main.tsx `takesShown`): hidden until asked for.
    pub(super) takes_shown: HashSet<String>,
    /// Groups folded on this screen (main.tsx `closedGroups`), and the made-closed ones already seen: a group made
    /// closed (tidy, Combine into Kit) starts folded the first time; after that, opening it is the person's own.
    pub(super) closed_groups: HashSet<String>,
    pub(super) seen_closed: HashSet<String>,
    /// Files the song plays that were looked for in Audio Files after connecting (`take_new_sounds`): each once.
    pub(super) sounds_tried: HashSet<String>,
    /// Selected time on one take lane, and the press that makes it (timeline_takes.rs).
    pub(super) lane_sel: Option<timeline_takes::LaneSel>,
    pub(super) lane_drag: Option<timeline_takes::LaneDrag>,
    /// A take pressed on its name bar or an edge (timeline_takes.rs).
    pub(super) take_edit: Option<timeline_takes::TakeEdit>,
    /// A header pressed (it may move its track), a track's bottom edge pressed (its height), and the selections kept.
    pub(super) reorder: Option<timeline_tracks::ReorderDrag>,
    /// The track a plain or Cmd click on a header last picked: where a Shift-click's range starts (Finder, Logic).
    pub(super) track_anchor: Option<String>,
    /// The last press picked a track by its header (Live): Delete then takes the track. Any other press clears it.
    pub(super) head_picked: bool,
    /// An insert line pressed on a header (it may be dragged), and where it or a card would drop (timeline_inserts.rs).
    pub(super) ins_drag: Option<timeline_inserts::InsDrag>,
    pub(super) ins_over: Option<timeline_inserts::InsOver>,
    /// The frame steps that scroll a drag held at the edge are running (timeline_tracks.rs `edge_frame`), the last
    /// step's time, and the pointer during the drag, past the timeline's edges too.
    pub(super) edge_ticking: bool,
    pub(super) edge_at: Option<std::time::Instant>,
    pub(super) edge_ptr: Option<(f32, f32)>,
    pub(super) height_drag: Option<timeline_tracks::HeightDrag>,
    pub(super) sel_history: editor_core::selhist::History,
    /// The last press on a fade's curve diamond (a second one within 400 ms straightens it).
    pub(super) curve_click: Option<(String, bool, std::time::Instant)>,
    /// The take being recorded (timeline_record.rs), and whether the app is starting or saving one.
    pub(super) rec: Option<timeline_record::Rec>,
    /// A Countoff running (motion rec 8): when it ends; the record button blinks until then.
    pub(super) counting: Option<std::time::Instant>,
    pub(super) rec_busy: bool,
    /// The MIDI take being recorded, and the track the app's instrument plays for the controllers (timeline_midi_rec.rs).
    pub(super) midi_rec: Option<timeline_midi_rec::MidiRec>,
    pub(super) midi_thru: Option<String>,
    /// The track each computer-keyboard note held now went to, by pitch (its note off goes there too).
    /// Where each sounding computer-keyboard note went, oldest first: a note-off goes to the oldest note-on of its pitch.
    pub(super) qwerty_tracks: Vec<(String, String)>,
    /// The Computer MIDI Keyboard while it's on (Cmd+K; timeline_midi_rec.rs).
    pub(crate) qwerty: Option<editor_core::qwerty::Qwerty>,
    /// The tracks last sent as Native's focus (native_focus).
    pub(super) native_focus: Vec<String>,
    /// MIDI Map mode (timeline_midimap.rs).
    pub(super) midimap: timeline_midimap::MapUi,
    /// Controllers with a file (timeline_surface.rs).
    pub(super) surface: timeline_surface::SurfaceUi,
    /// Strip Silence's open panel (timeline_strip.rs).
    pub(super) strip: Option<timeline_strip::Strip>,
    /// Quantize Audio's open panel (timeline_quantize.rs).
    pub(super) quant: Option<timeline_quantize::Quant>,
    /// Convert to MIDI's open panel (timeline_tomidi.rs).
    pub(super) to_midi: Option<timeline_tomidi::ToMidi>,
    /// Render with Plug-in's open panel (timeline_process.rs).
    pub(super) process: Option<timeline_process::Process>,
    /// Commit Track or Consolidate running in the app: Esc sets it and the app stops the render (timeline_render.rs).
    pub(super) render_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Fades…'s open dialog (timeline_fades.rs).
    pub(super) fades: Option<timeline_fades::Fades>,
    /// Repeat…, Normalize… and Rename Clip…: the small panel that asks one value (timeline_verbs.rs).
    pub(super) ask: Option<timeline_verbs::Ask>,
    /// Where that panel floats (timeline_float.rs).
    pub(super) float: timeline_float::Float,
    /// The comments with a place, in timeline order, and the card open beside one's dot (timeline_pins.rs).
    pub(super) pins: Vec<crate::pins::Pin>,
    pub(super) pin_open: Option<timeline_pins::OpenPin>,
    /// Where the pointer last was in the canvas (None once it left): Cmd+V with Finder files pastes on the track under it.
    pub(super) pointer: Option<(f32, f32)>,
}

/// What the toolbar asks of the window around the timeline.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ToolbarEvent {
    /// Comments or History: the side panel on that tab ("chat" or "versions"), or closed when it shows it already.
    Side(&'static str),
    /// The sidebar toggle: the browser shown or hidden.
    Browser,
    /// Two cuts of the picture were compared: the Conform sheet lists what changed.
    Conform(Box<editor_core::picture_conform::Report>),
}
impl gpui::EventEmitter<ToolbarEvent> for Timeline {}

/// A job that would print quick copies asks the window to check first (Shell::originals_first): `then` runs when it
/// may (originals here, or With Quick Copies); canceled, it is dropped.
pub(super) struct OriginalsAsk {
    pub what: &'static str,
    pub verb: &'static str,
    pub hashes: Vec<String>,
    pub then: Rc<RefCell<Option<Box<dyn FnOnce(&mut Timeline, &mut Context<Timeline>)>>>>,
}
impl gpui::EventEmitter<OriginalsAsk> for Timeline {}

impl Timeline {
    fn scenes(&self, cx: &App) -> Vec<(String, String)> {
        self.doc.as_ref().map(|d| d.read(cx).song.session.scenes.iter().map(|s| (s.id.clone(), s.name.clone())).collect()).unwrap_or_default()
    }
    /// Audio files dropped on a slot: kept in Audio Files, read by the app (WAV only without it), then placed from
    /// that slot down (one Undo step, "Add Audio"). Their waveforms come with them when the app is connected.
    pub(super) fn drop_files(&mut self, paths: Vec<PathBuf>, track: String, scene: Option<String>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (folder, song_rate) = { let d = doc.read(cx); (d.folder(), if d.song.rate > 0.0 { d.song.rate } else { 48000.0 }) };
        let live = self.live();
        let (peaks, shared) = (self.data.peaks.clone(), self.shared.clone());
        *shared.status.lock().unwrap() = format!("Adding {} file{}…", paths.len(), if paths.len() == 1 { "" } else { "s" });
        let job = shared.job("An import");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let bg = cx.background_executor().clone();
            let (sounds, fails) = timeline_import::ingest(&paths, &folder, song_rate, live, peaks, &bg).await;
            let _ = this.update(cx, |_, cx| {
                let items: Vec<(String, f64, String)> = sounds.iter().map(|s| (s.hash.clone(), s.frames, s.name.clone())).collect();
                // Each stamped WAV's file keeps its time stamp, as on import (Spot to Original Time Stamp later).
                let stamped: Vec<(String, f64)> = sounds.iter().filter_map(|s| s.stamp.map(|x| (s.hash.clone(), x))).collect();
                let made = if items.is_empty() { vec![] } else {
                    doc.update(cx, |d, cx| d.write("Add Audio", cx, |e| {
                        let scene = scene.as_deref().map(|s| if e.slot_fits(false, &track) { crate::session_view::real_scene(e, s) } else { s.to_string() });
                        let made = e.place_files(&track, scene.as_deref(), &items);
                        for (h, s) in &stamped { e.set_file_stamp(h, *s, false); }
                        if !stamped.is_empty() { e.commit(); }
                        made
                    }))
                };
                let added = match made.len() {
                    0 => String::new(),
                    n => format!("Added {n} clip{}.", if n == 1 { "" } else { "s" }),
                };
                *shared.status.lock().unwrap() = [added, timeline_import::fails_line(&fails)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
                cx.notify();
            });
        }).detach();
    }
    /// Shows or hides the clip launcher.
    /// Shows or hides the picture; the first time it finds the video in the project folder and opens it.
    pub(in crate::app) fn toggle_picture(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        self.picture_on = !self.picture_on;
        if self.picture_on && self.picture.is_none() {
            let (folder, name, at) = {
                let d = doc.read(cx);
                (d.folder(), d.song.picture.video.as_ref().and_then(|v| v["name"].as_str().map(str::to_string)), d.song.picture.at)
            };
            let status = |m: String| *self.shared.status.lock().unwrap() = m;
            // A cut list is drawn by the engine from its text and the Picture folder, not read from a file.
            let cut = editor_core::to_share::cut_of(&doc.read(cx).song);
            let code = { let d = doc.read(cx); d.song.picture.video.clone().filter(|v| matches!(v["code"].as_str(), Some("svg" | "html"))).map(|v| {
                let text = d.song.picture.code_text.get(v["id"].as_str().unwrap_or("")).cloned().unwrap_or_default();
                (v, text, rate_fps(&d.song.picture))
            }) };
            let linked = doc.read(cx).song.picture.video.as_ref().is_some_and(|v| v["src"].is_string());
            let found = match (&cut, code) {
                // Text pictures have no file: their path is only a name inside Picture (never a project-given path).
                (_, Some((v, text, fps))) => Some((folder.join("Picture").join(plain_name(v["name"].as_str().unwrap_or("page.html"))), crate::picture_mount::open_code(&v, &text, fps))),
                (Some(c), _) => Some((folder.join("Picture").join(plain_name(&c.name)), crate::picture_mount::open_cut(c, &folder))),
                // A linked picture that isn't here yet is downloaded (below), never stood in for by another video.
                (None, None) if linked && name.as_deref().is_some_and(|n| !folder.join("Picture").join(n).is_file()) => None,
                // A name that isn't a plain file name never reaches outside Picture.
                (None, None) if name.as_deref().is_some_and(|n| n.contains(['/', '\\']) || n == "..") => None,
                (None, None) => crate::picture_mount::find_picture(&folder, name.as_deref()).map(|p| { let s = crate::picture_mount::open_source(&p); (p, s) }),
            };
            match found {
                None => {
                    self.picture_on = false;
                    if !self.fetch_linked_picture(cx) { *self.shared.status.lock().unwrap() = "No picture in this project's Picture folder".into(); }
                }
                Some((path, opened)) => match opened {
                    Ok(src) => {
                        let pv = crate::picture::mount(cx, src, at);
                        self.picture_sub = Some(cx.subscribe(&pv, |this, _, ev: &PictureEvent, cx| this.on_picture(ev, cx)));
                        self.picture = Some(pv);
                        self.picture_code = code_hash(&doc.read(cx).song);
                        self.picture_path = Some(path);
                        self.picture_song = (0, 0);
                    }
                    Err(e) => { self.picture_on = false; status(format!("Can't open the picture: {e}")); }
                },
            }
        }
        // The 2-pop line each time the picture shows (pictureEdit.ts checks after Add Pops).
        if self.picture_on { self.check_pop(cx); } else { self.close_picture_top(cx); } // hidden: its own window goes too
        cx.notify();
    }
    /// Feeds the picture the clock, and its pins when the doc changed (called each render while it shows).
    fn feed_picture(&mut self, cx: &mut Context<Self>) {
        let (Some(pv), Some(doc)) = (self.picture.clone(), self.doc.clone()) else { return };
        let playing = self.want_playing;
        let (secs, pins, at, stamp) = {
            let d = doc.read(cx);
            // Moving or trimming a clip, the frame at the dragged edge (Ardour; main.tsx syncPicture); the playhead after.
            let shown = if playing { None } else { self.drag_edge_beat(cx) };
            let secs = pm::secs_of_beat(&d.song, shown.unwrap_or(self.view.playhead));
            // The song (pins' frames) or the comments doc (pins themselves) changed.
            let at = (Rc::as_ptr(&d.song) as usize, d.editor().comments.as_ref().map_or(0, |c| c.len_ops()));
            let pins = (at != self.picture_song).then(|| {
                self.picture_song = at;
                if code_hash(&d.song) != self.picture_code {
                    cx.spawn(async move |this, cx| { let _ = this.update(cx, |t, cx| t.remount_picture(false, cx)); }).detach();
                }
                let p = pv.read(cx);
                (pm::pins_of(&d.song, &d.own_threads(), p.model().info(), p.model().offset, &d.user), pm::head_pop_secs(&d.song))
            });
            let stamp = d.song.picture.video.as_ref().and_then(|v| v["tc"].as_f64()).map(|tc| (tc, editor_core::picture_edit::picture_rate(&d.song.picture)));
            (secs, pins, d.song.picture.at, stamp)
        };
        let pop_moved = pins.as_ref().is_some_and(|(_, pop)| pop.is_some() && *pop != self.pop_at);
        if pins.as_ref().is_some_and(|(_, pop)| pop.is_none()) { self.pop_at = None; self.pop_check += 1; } // no pop, no line (a check in flight is dropped); a pop put back checks again
        pv.update(cx, |p, cx| {
            p.set_at(at, cx); // Spot Video moved it
            p.set_stamp(stamp, cx);
            p.set_position(secs, playing, cx);
            if let Some((pins, pop)) = pins { p.set_pins(pins, cx); p.set_has_pops(pop.is_some(), cx); }
        });
        if pop_moved { self.check_pop(cx); } // the line never speaks for a pop that has moved
    }
    /// A pin placed, moved, or the 2-pop line clicked in the picture.
    fn on_picture(&mut self, ev: &PictureEvent, cx: &mut Context<Self>) {
        if self.picture_window_event(ev, cx) { return; }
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
            PictureEvent::GoTo(secs) => self.go_to_secs(*secs, cx),
            _ => {}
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
            match pm::open_source(&path) {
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
        crate::prefs::set(super::proj_shell::LAUNCHER_PREF, self.launcher_on.into()); // per person, like the web's togeda.launcher
        self.fit_launcher(cx);
        cx.notify();
    }
    /// Scene columns that fit: at most CELLS_SHOWN, and never more than about a third of the width past the headers,
    /// so a narrow window keeps most of its room for the timeline (the launcher scrolls sideways for the rest).
    fn cells_shown(&self) -> usize {
        let (_, _, w, _) = self.area.get();
        if w <= 0.0 { return CELLS_SHOWN; }
        (((w - header_w()) * 0.35 / CELL).floor() as usize).clamp(1, CELLS_SHOWN)
    }
    fn fit_launcher(&mut self, cx: &App) {
        let n = self.scenes(cx).len();
        let shown = self.cells_shown();
        self.launch_first = self.launch_first.min(n.saturating_sub(shown));
        self.view.launch_w = if self.launcher_on && self.doc.is_some() { n.clamp(1, shown) as f32 * CELL + 1.0 } else { 0.0 };
    }
    /// The scene column and track row under a launcher point (x, y in canvas px); row None on the heads.
    fn launch_at(&self, x: f32, y: f32, cx: &App) -> Option<(String, Option<usize>)> {
        if !self.launcher_on || x < header_w() || x >= self.view.lanes_x() { return None; }
        let i = ((x - header_w()) / CELL) as usize;
        if i as f32 * CELL + CELL > self.view.launch_w { return None; } // the column's 1 px right border, not a hidden scene
        let col = self.launch_first + i;
        let (sc, _) = self.scenes(cx).get(col)?.clone();
        if y < RULER_H { return Some((sc, None)); }
        self.track_row(y).map(|r| (sc, Some(r)))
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
        if x < self.view.lanes_x() || y < self.view.top() { return None; }
        let beat = self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb;
        let bar = (beat / BEATS_PER_BAR).round().max(0.0) * BEATS_PER_BAR;
        Some((bar, self.track_row(y)))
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
    pub(super) fn lane_call<R>(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Lanes, &lanes::Env, &Entity<Doc>, &mut Context<Lanes>) -> R) -> Option<R> {
        let doc = self.doc.clone()?;
        let song = doc.read(cx).song.clone();
        let (ox, oy, _, _) = self.area.get();
        let env = lanes::Env { tl: &self.data.project, song: &song, geo: self.geo(), header_w: self.view.lanes_x(), ruler_h: self.view.top(), origin: (ox, oy), main: self.main_span(), name_dy: self.name_dys() };
        Some(self.lanes.update(cx, |l, lcx| f(l, &env, &doc, lcx)))
    }
    /// The track's plug-ins' parameters for Show Plug-in Lane: what the running plug-in reports, else the kept ones.
    pub(super) fn fx_lanes(&self, song: &project::Song, node: &str) -> Vec<lanes::FxLanes> {
        let Some(t) = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).find(|t| t.id == node) else { return vec![] };
        let live = self.live();
        t.fx.iter().filter(|s| !s.kit).map(|s| {
            let listed = live.as_ref().and_then(|l| l.plug_params.lock().unwrap().list(&t.id, &s.key).cloned());
            let params = match listed {
                Some(l) => l.into_iter().map(|p| (p.id, p.name)).collect(),
                None => s.params.keys().map(|k| (k.clone(), k.clone())).collect(),
            };
            lanes::FxLanes { key: s.key.clone(), name: if s.name.is_empty() { s.plugin.clone() } else { s.name.clone() }, params }
        }).collect()
    }
    fn lane_mods(m: &gpui::Modifiers) -> lanes::Mods { lanes::Mods { shift: m.shift, alt: m.alt, cmd: m.platform } }
    /// A press on a track header's free space: the takes' fold arrow before the name.
    fn header_down(&mut self, x: f32, y: f32, _dbl: bool, cx: &mut Context<Self>) -> bool {
        let Some(row) = self.track_row(y) else { return false };
        let t = &self.data.project.tracks[row];
        let top = self.row_top(row);
        let body = self.data.painted.lock().unwrap().get(&t.id).map_or(crate::header::BODY_X, |p| p.name.0 - 20.0);
        if t.group && x >= body - 2.0 && x < body + 18.0 && y >= top + 4.0 && y < top + 22.0 {
            let id = t.id.clone();
            self.fold_group(&id, cx);
            return true;
        }
        if !t.lanes.is_empty() && x >= body - 2.0 && x < body + 18.0 && y >= top + 4.0 && y < top + 22.0 {
            let id = t.id.clone();
            self.toggle_takes(&id, cx);
            return true;
        }
        false
    }
    /// A press on a volume or pan box ("0.0", "C") of track `id` (Main's `MAIN_ID`): a drag scrubs it, a double-click
    /// types a value (`kit::value_press`: never a single click), an Option-click resets it (0 dB, center). One Undo step
    /// each (ScrubField). `dbl`: a second click (`kit::types_on`).
    pub(super) fn box_down(&mut self, id: &str, pan: bool, x: f32, y: f32, dbl: bool, alt: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let press = crate::kit::ValuePress::of(dbl, alt);
        if press == crate::kit::ValuePress::Reset {
            self.box_typing = None;
            if pan { mixer::write_pan(&doc, id, 0.0, cx) } else { mixer::write_volume(&doc, id, 0.0, cx) }
            return;
        }
        let song = doc.read(cx).song.clone();
        let m = self.mix.read(cx);
        let v0 = if pan { m.pan(&song, id) } else { m.volume(&song, id) };
        // A knob drag whose let-go never came ends first (the pointer back); the pointer comes back to this press.
        if self.knob.take().is_some() { crate::kit::value::scrub_pointer(false); }
        crate::kit::value::mark_pointer();
        self.knob = Some(KnobDrag { id: id.to_string(), pan, v0, x0: x, y0: y, moved: false, types: press == crate::kit::ValuePress::Type });
    }
    fn knob_key(k: &KnobDrag) -> String { if k.pan { format!("pan:{}", k.id) } else { k.id.clone() } }
    fn knob_move(&mut self, x: f32, y: f32, fine: bool, cx: &mut Context<Self>) {
        let Some(k) = self.knob.as_mut() else { return };
        // A double-click types instead; a drag any way is a drag (only up and down change the value), so a sideways one
        // never opens the box, which took the keys and Cmd+Z after it (monkey 2026-12-04).
        if !k.moved && crate::mixer::values::knob_still(x - k.x0, y - k.y0) { return; }
        k.moved = true;
        crate::kit::value::scrub_pointer_by(cx.entity_id().as_u64(), true);  // values drag as in Live: the pointer hides, back where it was after
        let k = k.clone();
        let v = crate::mixer::values::scrub(k.pan, k.v0, (k.y0 - y) as f64, fine);
        let key = Self::knob_key(&k);
        self.mix.update(cx, |m, cx| m.set_live(&key, Some(v), cx));
        if let Some(doc) = self.doc.clone() {
            let song = doc.read(cx).song.clone();
            self.mix.update(cx, |m, _| m.auto_drag(&song, &key, v));
        }
    }
    /// Release: the held value is written (one Undo step) and the live value goes; a double-click without a drag types,
    /// a single click does nothing.
    fn knob_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(k), Some(doc)) = (self.knob.take(), self.doc.clone()) else { return };
        crate::kit::value::scrub_pointer(false);
        if !k.moved { if k.types { self.type_box(&k.id, k.pan, window, cx); } else { self.box_pick(&k.id, k.pan, window, cx); } return; }
        let key = Self::knob_key(&k);
        let v = self.mix.read(cx).live.get(&key).copied();
        // While Touch or Latch records, the move is automation's and the static value stays.
        let song = doc.read(cx).song.clone();
        let rec = self.mix.update(cx, |m, _| m.auto_drop(&song, &key));
        // A drag that ends where it started (sideways) writes nothing: no Undo step for no change.
        if let Some(v) = v.filter(|v| rec.is_none() && *v != k.v0) {
            if k.pan { mixer::write_pan(&doc, &k.id, v, cx) } else { mixer::write_volume(&doc, &k.id, v, cx) }
        }
        if rec != Some(lanes::record::AutoMode::Latch) { self.mix.update(cx, |m, cx| m.set_live(&key, None, cx)); } // Latch holds it until Stop
        mixer::flush_auto(&self.mix, &doc, cx);
    }
    pub(super) fn live(&self) -> Option<Arc<Live>> {
        self.shared.live.lock().unwrap().clone()
    }
    /// The selection changed here: the shared doc gets it, so every panel reads the same one.
    pub(super) fn share_sel(&self, cx: &mut Context<Self>) {
        if let Some(doc) = self.doc.clone() {
            let sel = self.sel.clone();
            doc.update(cx, |d, cx| d.select_clips(sel, cx));
        }
    }
    /// Space: play or stop; while recording, stop keeps the take.
    pub(super) fn play_stop(&mut self, cx: &mut Context<Self>) {
        if self.process_preview_off(cx) { return; } // Render with Plug-in's Preview: Space ends it (AudioSuite)
        if self.midi_rec.is_some() { self.stop_midi_record(cx) } else if self.rec.is_some() { self.stop_record(cx) } else { self.toggle_play() }
    }
    /// Play from where the playhead stands, or stop where it is.
    pub(super) fn toggle_play(&mut self) {
        self.scrub_at = None; // a scrub jump waiting goes with a Stop or a new Play
        let Some(l) = self.live() else {
            if self.fake_engine {
                if self.want_playing { self.want_playing = false; } else { let from = self.play_from.unwrap_or(self.stopped_at); self.start_play(from, 0); }
            }
            return;
        };
        // Render with Plug-in's Preview: Play and Stop end it (AudioSuite); the panel's copy goes quiet on the next frame.
        if let Some(p) = self.process.as_mut() && p.preview.take().is_some() {
            p.resync = true;
            let _ = l.stop();
            let _ = l.set_loop(self.looped);
            self.loop_sent = None; // loop_wait sends it again if a launch is playing
            return;
        }
        if self.want_playing {
            let heard = l.heard_frame(); // where it was heard, not where rendering got to (Leo 2026-11-30, "exact moment")
            let _ = l.stop();
            self.stopped_at = self.stop_spot(l.beat_of_frame(heard)); // Control+N: back to where play started
            self.view.playhead = self.stopped_at;
            self.want_playing = false;
            editor_core::trace::log("play", format!("stop at beat {:.2}", self.stopped_at));
        } else {
            let from = self.play_from.unwrap_or(self.stopped_at);
            self.start_play(from, 0);
        }
    }
    /// Play from `from` (beats) after `count` bars of Countoff (0: at once), with this Mac's Click.
    pub(super) fn start_play(&mut self, from: f64, count: u32) -> bool {
        let Some(l) = self.live() else {
            if !self.fake_engine { return false; }
            (self.stopped_at, self.view.playhead, self.want_playing) = (from, from, true);
            return true;
        };
        let _ = l.set_click(&self.click);
        if l.play_counted(from, count).is_ok() {
            // How long the Countoff lasts, at the tempo where play starts (the bars as the grid counts them).
            let bpm = self.data.project.bpm.max(1.0);
            self.counting = (count > 0).then(|| std::time::Instant::now() + std::time::Duration::from_secs_f64(count as f64 * BEATS_PER_BAR * 60.0 / bpm));
            self.stopped_at = from;
            self.tb.nav.play_start = Some(from);
            (self.tb.follow_at, self.tb.follow_paused) = (None, false); // Play again: Follow Playback resumes (Live)
            self.want_playing = true;
            editor_core::trace::log("play", format!("start at beat {from:.2}{}", if count > 0 { format!(" after {count} bars of Countoff") } else { String::new() }));
            true
        } else {
            editor_core::trace::log("error", "Play didn't start");
            false
        }
    }
    pub(in crate::app) fn relocate(&mut self, beat: f64) {
        self.play_from = None; // a playhead moved by hand wins until the next click
        let was = self.view.playhead;
        self.stopped_at = beat;
        self.view.playhead = beat;
        if let (true, Some(l)) = (self.want_playing, self.live()) {
            let _ = l.play_from(beat);
            // Launched clips play on through the jump (the next frame tells the launcher: it needs a context).
            let from = self.launch_jump.map_or(was, |(f, _)| f);
            self.launch_jump = Some((from, beat));
        }
    }
    /// While clips are moved or an edge trimmed: where the grabbed clip's moving edge is now, in beats.
    fn drag_edge_beat(&self, cx: &App) -> Option<f64> {
        let d = self.drag.as_ref().filter(|d| d.moved && !d.ids.is_empty())?;
        match edit::plan(&self.data.project, &self.spec(d, cx)) {
            Plan::Move { dbeats, .. } => Some(d.grab_start + dbeats),
            Plan::Trim { edge, .. } | Plan::Stretch { edge, .. } | Plan::Roll { edge, .. } => Some(edge),
            _ => None,
        }
    }
    /// While clips are moved or an edge trimmed with Snap on: the place a moving edge snapped to, when it is another
    /// clip's edge, a section, the loop or the playhead rather than only the grid (motion rec 30).
    pub(super) fn snap_line_beat(&self, cx: &App) -> Option<f64> {
        let d = self.drag.as_ref().filter(|d| d.moved && !d.ids.is_empty())?;
        let spec = self.spec(d, cx);
        if spec.marks.is_empty() { return None; }
        let edges = match edit::plan(&self.data.project, &spec) {
            Plan::Move { dbeats, .. } => vec![d.grab_start + dbeats, d.grab_start + d.grab_len + dbeats],
            Plan::Trim { edge, .. } | Plan::Stretch { edge, .. } | Plan::Roll { edge, .. } => vec![edge],
            _ => return None,
        };
        edges.into_iter().find(|e| spec.marks.iter().any(|m| (m - e).abs() < 1e-6))
    }
    fn spec(&self, d: &Drag, cx: &App) -> DragSpec {
        let ppb = self.view.ppb;
        // With Snap on, an edge that comes within a few pixels of a cut mark lands on it (guide 04-picture.md Cut marks).
        let step = self.drag_step(!d.snap);
        let marks = match (&self.doc, step.is_some()) {
            (Some(doc), true) => {
                let song = &doc.read(cx).song;
                let mut m = if song.picture.video.is_some() { cut_beats(song) } else { vec![] };
                m.extend(self.snap_marks(&d.ids, cx)); // other clips' edges, sections, the loop and the playhead (timeline_nav.rs)
                m
            }
            _ => vec![],
        };
        DragSpec {
            zone: d.hit.zone,
            ids: d.ids.clone(),
            grab_id: d.hit.id.clone(),
            grab_start: d.grab_start,
            grab_len: d.grab_len,
            raw_beats: (d.cur.0 - d.start.0) as f64 / ppb + (self.view.x_beats - d.x0_beats),
            raw_tracks: self.data.rows.moved(d.hit.track, d.start.1 - self.view.top() + d.y0_px, d.cur.1 - d.start.1 + (self.view.y_px - d.y0_px)),
            step,
            marks,
            mark_tol: edit::MARK_PX as f64 / ppb,
            mode: d.mode,
            raw_dy: d.cur.1 - d.start.1,
            fine: d.fine,
        }
    }
    /// After every change to the doc (the timeline's edits, a panel's, Undo): redraw from the model, send the app the
    /// new snapshot, write the hidden copy of unsaved edits (the file itself changes only on Save).
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        // On this thread only what is cheap: the small update for the file and the model for drawing. The file's
        // snapshot, the write and the engine's snapshot are made on another thread (`run_behind`).
        let (tl, song, what, save, saved_here, hsong, htl) = doc.update(cx, |d, _| {
            let (save, here) = Self::save_of(d);
            let (hsong, htl) = d.heard();
            let (song, tl) = d.shown();
            (tl, song, d.last_step.clone().unwrap_or_else(|| "Edit".into()), save, here, hsong, htl)
        });
        let have: HashSet<&str> = tl.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.as_str())).collect();
        self.sel.keep(|id| have.contains(id));
        self.share_sel(cx);
        // An auditioned take plays what its lane holds now.
        if self.mix.read(cx).audition.is_some() { let m = self.mix.clone(); self.patch = m.update(cx, |m, _| playback::Patch::of(m, &hsong)); }
        if let Some(live) = self.live() {
            // Settings kept by hash that came with this change (an agent's patch, a device) go to the engine's chains.
            live.take_states(doc.read(cx).edit.plugin_states());
            let splice = self.tempo_held();
            self.behind.send = Some(SendJob { live, song: (*hsong).clone(), tl: htl, patch: self.patch.clone(), turn: self.shared.sends.next(), splice });
        }
        self.take_new_sounds(&song, cx);
        if save.is_some() { self.behind.save = save; }
        self.behind.what = what.clone();
        self.takes_shown.retain(|id| tl.tracks.iter().any(|t| &t.id == id && !t.lanes.is_empty()));
        for id in super::open::made_closed(&tl) { if self.seen_closed.insert(id.clone()) { self.closed_groups.insert(id); } }
        self.closed_groups.retain(|id| tl.tracks.iter().any(|t| &t.id == id && t.group));
        // A take being dragged ends when its track went or moved (Undo of a track add, a reorder).
        if self.take_edit.as_ref().is_some_and(|d| !tl.tracks.get(d.track).is_some_and(|t| t.lanes.iter().any(|l| l.clips.iter().any(|c| c.id == d.id)))) { self.take_edit = None; }
        if self.lane_sel.as_ref().is_some_and(|r| !tl.tracks.iter().any(|t| t.id == r.track && t.lanes.iter().any(|l| l.id == r.lane))) { self.lane_sel = None; }
        self.lanes.update(cx, |l, _| l.follow_main(lanes::ops::main_key(&song)));
        let autos = self.lanes.read(cx).own_counts(&tl, lanes::ops::main_node(&song));
        if let Some(d) = &self.doc { self.hidden_mine = d.read(cx).hidden.clone(); }
        let mine = self.hidden_mine.clone();
        let mut data = data_of(tl, session::offsets_of(&song), false, self.data.peaks.clone(), &self.takes_shown, &self.closed_groups, &mine, &autos, &crate::inserts::counts(&song));
        data.samples = self.data.samples.clone(); // the files' samples stay: an edit doesn't change them
        data.tags = crate::offers::tags(&song);
        data.open = Mutex::new(self.data.open.lock().unwrap().clone());
        data.open_notes = Mutex::new(self.data.open_notes.lock().unwrap().clone());
        data.bars = crate::ruler::Bars::of_song(&song);
        self.data = Arc::new(data);
        self.refresh_pins(cx);
        // Only a save problem, Undo or Redo is a message: an edit's own name stays in Edit › Undo and History, never a toast on each
        // change (Leo 2026-12-02, "no need to show it each change").
        match saved_here {
            Some(Err(e)) => *self.shared.status.lock().unwrap() = format!("{what}: {}", edit::save_problem(&e)),
            Some(Ok(false)) => *self.shared.status.lock().unwrap() = format!("{what}: waiting for an agent to finish writing the file"),
            // Undo and Redo still say what they took back, as the old app's toast did ("Undo Duplicate", "Kept a newer change").
            _ if what.starts_with("Undo") || what.starts_with("Redo") => *self.shared.status.lock().unwrap() = what,
            _ => {}
        }
        self.run_behind(cx);
        self.sync_menus(cx);
        super::edited_dot(cx);
        cx.notify();
    }
    /// The hidden copy's write for the doc's unsaved edits: a job for another thread, or written here when there is
    /// nothing to build on yet. None while a drag or held key holds its steps (rec 9): its let-go writes it once
    /// (`DocEvent::LetGo`, `save_held`).
    fn save_of(d: &mut Doc) -> (Option<edit::SaveJob>, Option<anyhow::Result<bool>>) {
        if !d.edit.dirty || d.edit.ed.undo.holding() { return (None, None); }
        let save = d.edit.save_job();
        let here = if save.is_none() { Some(d.edit.keep().map(|()| true)) } else { None };
        (save, here)
    }
    /// A held drag let go: the hidden copy its steps skipped is written now (rec 9).
    pub(crate) fn save_held(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (save, here) = doc.update(cx, |d, _| Self::save_of(d));
        if let Some(Err(e)) = here { *self.shared.status.lock().unwrap() = format!("{}: {}", self.behind.what, edit::save_problem(&e)); }
        if save.is_some() { self.behind.save = save; self.run_behind(cx); }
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
                    let sent = send.and_then(|s| sends.send(s.turn, || if s.splice { s.live.resend_spliced(&s.song, &s.tl, |i| s.patch.apply(i)) } else { s.live.resend_with(&s.song, &s.tl, |i| s.patch.apply(i)) }));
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
        // Only a problem is said (the old app said nothing after an edit): "Pan: saved, snapshot … bytes sent" read
        // like internals and covered the edit's own words.
        let mut problems = vec![];
        if let (Some((job, r)), Some(doc)) = (saved, self.doc.clone()) {
            // The hidden copy of unsaved edits: a job that stepped back (a write from the doc came after it) is
            // written from the doc when anything is left.
            let r = doc.update(cx, |d, _| match r {
                Ok(true) => { d.edit.saved_behind(&job); Ok(true) }
                Ok(false) => d.edit.keep().map(|()| true),
                // The job took `dirty` when it was made: a failed write is tried again (the agents' watcher each
                // second, the next edit).
                Err(e) => { d.edit.dirty = true; Err(e) }
            });
            match r {
                Err(e) => problems.push(format!("{what}: {}", edit::save_problem(&e))),
                Ok(false) => problems.push(format!("{what}: waiting for an agent to finish writing the file")),
                Ok(true) => {}
            }
        }
        if let Some(Err(e)) = sent { problems.push(format!("Playback didn't get the change: {e}")); }
        if !problems.is_empty() { *self.shared.status.lock().unwrap() = problems.join(" · "); }
        cx.notify();
    }
    /// Solo or launches changed: send the snapshot with this person's mix (nothing is saved: none of it is shared).
    pub(super) fn on_mix(&mut self, mix: Entity<Mix>, ev: &MixEvent, cx: &mut Context<Self>) {
        if let MixEvent::Live { id } = ev {
            // A control picked up or let go changes which lanes play: send the snapshot then (not on every move).
            let now = mix.read(cx).live.clone();
            let changed = now.len() != self.patch.live.len() || now.keys().any(|k| !self.patch.live.contains_key(k));
            self.patch.live = now;
            if changed {
                if let (Some(doc), Some(l)) = (self.doc.clone(), self.live()) {
                    let (song, tl) = { let d = doc.read(cx); d.heard() };
                    let patch = self.patch.clone();
                    self.behind.send = None;
                    let turn = self.shared.sends.next();
                    if let Some(Err(e)) = self.shared.sends.send(turn, || l.resend_with(&song, &tl, |i| patch.apply(i))) {
                        *self.shared.status.lock().unwrap() = format!("Snapshot not sent: {e}");
                    }
                }
            }
            self.live_to_app(&mix, id, cx); // heard from the next block; the doc write on release resends
            return;
        }
        if matches!(ev, MixEvent::Checks) {
            let (mono, bypass) = { let m = mix.read(cx); (m.mono, m.bypass) };
            if let Some(l) = self.live() {
                if let Err(e) = l.set_mono(mono).and_then(|_| l.set_bypass(bypass)) { *self.shared.status.lock().unwrap() = format!("Check not sent: {e}"); }
            }
            self.sync_monitor(cx);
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
    pub(super) fn feed_mix(&mut self, meters: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let Some(l) = self.live() else {
            // No app: the playhead stands where the timeline put it (Scene to Arrangement goes there).
            if self.shot_playing { return; }
            let song = doc.read(cx).song.clone();
            let pos = song.tempo.as_ref().map_or(self.stopped_at * 60.0 / song.bpm.max(1.0) * song.rate, |m| m.frame_at(self.stopped_at * project::PPQ));
            self.mix.update(cx, |m, cx| if m.transport.pos != pos || m.transport.playing {
                m.set_transport(playback::transport(false, pos, song.rate, &song), cx);
            });
            return;
        };
        let song = doc.read(cx).song.clone();
        let (t, heard) = (l.transport(), l.heard_frame());
        let ids: Vec<String> = if meters { session::snapshot_track_ids(&song, &self.data.project) } else { vec![] };
        let peaks = if meters { l.meters.lock().unwrap().clone() } else { vec![] };
        let pairs = l.interface_pairs.load(std::sync::atomic::Ordering::Relaxed);
        let cue_peak = if meters { l.audio.lock().unwrap().cue_peak } else { 0.0 };
        self.mix.update(cx, |m, cx| {
            m.interface_pairs = pairs;
            m.cue_meter = cue_peak;
            // Touch and Latch write where it is heard (main.tsx heardTick), not where rendering got to.
            m.set_transport(playback::transport(t.playing, if t.playing { heard } else { t.pos }, l.rate as f64, &song), cx);
            m.auto_tick(&song, cx);
            if meters {
                m.set_meters(playback::meters(&ids, &peaks));
            }
        });
        mixer::flush_auto(&self.mix, &doc, cx); // Touch and Latch passes that ended (Stop, a wrap)
        // A plug-in knob's pass that ended (Stop, a mode change, lane Off) gives its parameter back to the lane.
        let ended = self.mix.update(cx, |m, _| m.rec.take_ended_fx());
        if !ended.is_empty() {
            let changed = { let mut c = l.chains.lock().unwrap(); ended.iter().fold(false, |a, (t, s, p)| c.release(t, s, p) | a) };
            // flush_auto may have just committed the finished pass: send the lanes as they are now.
            if changed { let song = doc.read(cx).song.clone(); let _ = l.resend_chains(&song); }
        }
    }
    pub(super) fn undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if doc.read(cx).read_only { self.status(crate::panels::state::VIEW_ONLY); return; }
        if doc.update(cx, |d, cx| if redo { d.redo(cx) } else { d.undo(cx) }).is_none() {
            *self.shared.status.lock().unwrap() = format!("Nothing to {}", if redo { "redo" } else { "undo" });
        }
    }
    /// Runs one of the timeline's edits on the shared doc; the doc's Changed event then refreshes and saves.
    fn edit<R>(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut EditDoc) -> R) -> Option<R> {
        let doc = self.doc.clone()?;
        if doc.read(cx).read_only { self.status(crate::panels::state::VIEW_ONLY); return None; }
        editor_core::trace::log("edit", name);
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
    /// The playhead goes to `beat` and the view shows it (a section picked in the browser).
    pub(super) fn go_to(&mut self, beat: f64, cx: &mut Context<Self>) { self.relocate(beat); self.show(beat); cx.notify(); }
    /// Scrolls so `beat` shows near the left edge (a section or comment picked in a panel).
    pub(super) fn show(&mut self, beat: f64) {
        let (_, _, w, _) = self.area.get();
        // What the Chat or History covers isn't shown (they float over the lanes' right side).
        let right = self.view.x_beats + (w - self.view.lanes_x() - self.cover_r.get()).max(0.0) as f64 / self.view.ppb;
        let span = right - self.view.x_beats; // deep in, less than a beat: the margins follow it
        if beat < self.view.x_beats || beat > right - (span * 0.1).min(1.0) {
            self.view.x_beats = (beat - (span * 0.1).min(2.0)).max(-BEATS_PER_BAR);
        }
    }
    /// `x` and `y` are in the canvas (its top-left corner is 0, 0; the ruler is its top strip).
    fn mouse_down(&mut self, x: f32, y: f32, shift: bool, alt: bool, snap: bool, slip: bool, cx: &mut Context<Self>) {
        if self.quant_click(x, y, alt, cx) { return; } // Quantize Audio's hits, fixed by hand
        let ppb = self.view.ppb;
        let (ax, ay) = (x - self.view.lanes_x(), y - self.view.top());
        let heads = self.data.heads.lock().unwrap().clone();
        let hit = edit::hit_with(&self.data.project, ax, ay, self.view.x_beats, self.view.y_px, ppb, &self.data.rows, &|id| heads.get(id).copied().unwrap_or(edit::NAME_H));
        let Some(h) = hit else {
            if !shift {
                self.sel.clear();
                self.share_sel(cx);
            }
            // An empty lane: selected time from here, or the insert line on a click. The drop area under the last track
            // starts selected time too, as in Live (Leo 2026-12-07, "allow to start selections from here"): it begins on
            // the last track and takes the tracks above as the drag goes up; a click there only clears.
            if ay + self.view.y_px < self.total_h() || self.in_drop_zone(y) { self.range_down(x, y, shift, !snap, cx); }
            return;
        };
        if let Zone::CurveIn | Zone::CurveOut = h.zone {
            let fade_in = h.zone == Zone::CurveIn;
            let twice = self.curve_click.as_ref().is_some_and(|(id, i, at)| *id == h.id && *i == fade_in && at.elapsed().as_millis() < 400);
            self.curve_click = Some((h.id.clone(), fade_in, std::time::Instant::now()));
            if twice { self.curve_click = None; return self.straighten_fade(&h.id, fade_in, cx); }
        }
        // Live's keys (Leo 2026-12-02, Live's small details picks 5 to 8): Shift+Option-drag below the name bar slides
        // the audio or notes under the clip, Shift-drag on an edge stretches it, Shift+Option on the name bar selects
        // time, Cmd-click picks clips one by one and Shift-click everything from the first picked to here.
        let live = crate::commands::KeySet::saved() == crate::commands::KeySet::Live;
        let edge = matches!(h.zone, Zone::EdgeL | Zone::EdgeR);
        if live && shift && alt && h.zone == Zone::Name {
            self.range_down(x, y, false, !snap, cx);
            return;
        }
        let slip = slip || (live && shift && (alt && h.zone == Zone::Body || !alt && edge));
        // Control+Cmd (Ctrl+Shift off a Mac): inside a clip the audio slips under it (a MIDI clip's notes too), on an
        // edge an audio clip stretches.
        let can_slip = slip && !matches!(h.zone, Zone::FadeIn | Zone::FadeOut | Zone::CurveIn | Zone::CurveOut | Zone::Crossfade)
            && self.data.project.tracks.get(h.track).is_some_and(|t| t.clips.get(h.clip).is_some_and(|c| if t.midi { !edge } else { c.hash.is_some() }));
        if can_slip {
            if !self.sel.contains(&h.id) { self.sel.replace(vec![h.id.clone()]); self.share_sel(cx); }
            let c = &self.data.project.tracks[h.track].clips[h.clip];
            let (mode, ids) = match h.zone {
                Zone::EdgeL => (editor_core::edit::Mode::StretchL, vec![h.id.clone()]),
                Zone::EdgeR => (editor_core::edit::Mode::StretchR, vec![h.id.clone()]),
                _ => (editor_core::edit::Mode::Slip, self.sel.ids().to_vec()),
            };
            self.drag = Some(Drag { grab_start: c.start_beats, grab_len: c.len_beats, hit: h, start: (x, y), cur: (x, y), copy: false, snap, moved: false, ids, mode, fine: shift, x0_beats: self.view.x_beats, y0_px: self.view.y_px });
            return;
        }
        if live && h.zone == Zone::Name && (shift || !snap) {
            // Live: Shift-click takes everything from the first picked clip to this one, Cmd-click adds or removes one.
            let on = if shift {
                let anchor = self.sel.ids().first().cloned().unwrap_or_else(|| h.id.clone());
                self.sel.replace(edit::clips_between(&self.data.project, &anchor, &h.id));
                true
            } else { self.sel.toggle(&h.id) };
            self.share_sel(cx);
            if !on { return; }
            let c = &self.data.project.tracks[h.track].clips[h.clip];
            self.drag = Some(Drag { grab_start: c.start_beats, grab_len: c.len_beats, ids: self.sel.ids().to_vec(), hit: h, start: (x, y), cur: (x, y), copy: alt, snap, moved: false, mode: editor_core::edit::Mode::Move, fine: shift, x0_beats: self.view.x_beats, y0_px: self.view.y_px });
            return;
        }
        if shift && h.zone == Zone::Body {
            // Shift on a clip's body grows the selected time (or the insert line) to here, as on an empty lane.
            self.range_down(x, y, true, !snap, cx);
            return;
        }
        // A press on a clip's body keeps the insert line and selected time until it lets go or moves (range_up and
        // range_move set them, as on an empty lane): cleared here, a click on the selected track's clip blinked the
        // line off for as long as the button was held (Leo 2026-12-07, "when selecting selected track its flickering").
        if h.zone != Zone::Body {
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
        // Option on an edge where two clips meet: both edges move together (Pro Tools' rolling edit).
        let roll = alt && matches!(h.zone, Zone::EdgeL | Zone::EdgeR) && edit::roll_neighbor(&self.data.project, &h.id, c.start_beats, c.len_beats, h.zone == Zone::EdgeL).is_some();
        let mode = if roll { editor_core::edit::Mode::Roll } else { editor_core::edit::Mode::Move };
        self.drag = Some(Drag { grab_start: c.start_beats, grab_len: c.len_beats, hit: h, start: (x, y), cur: (x, y), copy: alt, snap, moved: false, ids, mode, fine: shift, x0_beats: self.view.x_beats, y0_px: self.view.y_px });
    }
    fn mouse_move(&mut self, x: f32, y: f32, alt: bool, snap: bool, shift: bool) {
        if let Some(d) = self.drag.as_mut() {
            d.cur = (x, y);
            d.copy = alt;
            d.snap = snap;
            d.fine = shift;
            // An Option-drag copies only after a longer move, so an Option-click never leaves a stray copy (Ardour).
            let far = if alt && d.mode == editor_core::edit::Mode::Move { edit::COPY_PX } else { 3.0 };
            d.moved |= (x - d.start.0).abs() > far || (y - d.start.1).abs() > far;
        }
    }
    /// The info bar's words for the pointer at (x, y) in the canvas: the drag in progress, else what is under it,
    /// and where it is on the timeline.
    fn hover(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        use crate::info;
        self.pointer = Some((x, y));
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        if let Some(d) = self.drag.as_ref().filter(|d| d.moved && (d.mode != editor_core::edit::Mode::Move || !matches!(d.hit.zone, Zone::Body))) {
            let spec = self.spec(d, cx);
            let p = edit::plan(&self.data.project, &spec);
            let mut words = info::drag_words(&song, &p, d.ids.len(), d.copy && matches!(p, Plan::Move { .. }));
            if matches!(p, Plan::Move { .. }) && edit::past_last(&self.data.project, &d.ids, spec.raw_tracks) { words.push_str(" · onto a new track"); }
            info::drag(cx, &words);
            return;
        }
        let (ax, ay) = (x - self.view.lanes_x(), y - self.view.top());
        let under = (ax >= 0.0 && !self.in_pin(y)).then(|| edit::hit(&self.data.project, ax, ay, self.view.x_beats, self.view.y_px, self.view.ppb, &self.data.rows)).flatten().map(|h| h.id);
        if under != self.hover_clip { self.hover_clip = under; cx.notify(); }
        let over = self.over_at(x, y, &song, cx);
        let can_edit = !self.doc.as_ref().is_some_and(|d| d.read(cx).read_only);
        info::canvas(cx, &info::words(&over, &song, can_edit));
        let pointer = (x >= self.view.lanes_x() && y >= 0.0).then(|| {
            let beat = self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb;
            let beat = edit::snap(beat.max(0.0), self.grid_step());
            song.tempo.as_ref().map(|m| format!("Pointer {}", crate::timefmt::pos(m, beat * project::PPQ))).unwrap_or_default()
        });
        info::pointer(cx, &pointer.unwrap_or_default());
    }
    fn over_at(&self, x: f32, y: f32, song: &project::Song, cx: &mut Context<Self>) -> crate::info::Over {
        use crate::info::Over;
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
        if let Some(w) = self.height_words(x, y, cx) { return Over::Said(w); }
        if self.in_picture(y) { return Over::Said(self.picture_words(x, y, cx)); }
        if self.in_tempo(x, y, cx) { return Over::Said(self.tempo_words(x, y, cx)); }
        if self.in_notes(y) { return Over::Said(self.notes_words(x, cx)); }
        if y < RULER_H {
            if x < self.view.lanes_x() { return self.corner_words(x, y, cx).map_or(Over::Nothing, Over::Said); }
            let beat = (self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0);
            if self.in_section_strip(x, y) {
                if let Some(d) = self.sec_drag.as_ref().filter(|d| d.moved) { return Over::Said(format!("Moving the section to {}", song.tempo.as_ref().map(|m| crate::timefmt::pos(m, d.at * project::PPQ)).unwrap_or_default())); }
                return match self.pill_at(x).and_then(|(id, _)| song.markers.iter().position(|m| m.id == id)) {
                    Some(i) => Over::Section { i, name: song.markers[i].name.clone(), tick: song.markers[i].tick, lock: song.markers[i].time },
                    None => Over::Section { i: usize::MAX, name: String::new(), tick: beat * project::PPQ, lock: false },
                };
            }
            if self.in_play_strip(x, y) {
                let (lx, xb, ppb) = (self.view.lanes_x(), self.view.x_beats, self.view.ppb);
                let on_loop = match crate::looping::grab(self.looped, x, beat, beat, |b| lx + ((b - xb) * ppb) as f32) {
                    crate::looping::Grab::End { .. } => Some(true),
                    crate::looping::Grab::Move { .. } => Some(false),
                    crate::looping::Grab::New { .. } => None,
                };
                return Over::PlayStrip { tick: beat * project::PPQ, on_loop };
            }
            if let Some(w) = self.ruler_mark_words(x, y, cx) { return Over::Said(w); }
            return Over::Ruler { tick: beat * project::PPQ };
        }
        if self.in_main(y) { return Over::Said(self.main_words(x, y, song, cx)); }
        if let Some(w) = self.ret_words(x, y, cx) { return Over::Said(w); }
        if self.in_drop_zone(y) { return Over::Said(format!("{}: each makes a new track · drag to select time", DROP_WORDS)); }
        let Some(slot) = self.slot_at(y) else { return Over::Nothing };
        let row = slot.track();
        let t = &self.data.project.tracks[row];
        if let Slot::Lane(_, k) = slot {
            let l = &t.lanes[k];
            let by = if l.by.is_empty() { String::new() } else { format!(" by {}", l.by) };
            return Over::Said(if x < header_w() {
                format!("Take “{}”{by} on {}: ▶ hears it throughout (for you) · Copy to Main plays the selection on it, or all of it, on the track", l.name, t.name)
            } else {
                format!("Take “{}”{by}: name bar: drag to move it to another take or onto the track · edges: trim · below: drag to select time, then Copy to Main (Shift+Option+↑) · double-click: the whole take · lit parts (Used) play on {}", l.name, t.name)
            });
        }
        if matches!(slot, Slot::Auto(..)) && x < header_w() {
            return Over::Said(format!("Automation lane on {}: Read plays it, Off keeps the fader's value · Hide takes the row away, the points stay", t.name));
        }
        if x < header_w() {
            if let Some(w) = self.insert_words(x, y, row, cx) { return Over::Said(w); }
            let top = self.row_top(row);
            let head = self.head_of(&t.id, cx);
            if let Some(h) = self.head_hit(&head, &t.id, x, y - top, self.data.rows.track_h_of(row)) {
                // S's words name the key set's Solo Safe click (#919).
                let head = crate::header::Head { safe_how: Some(crate::commands::KeySet::saved().solo_safe_gesture().unwrap_or("")), ..head };
                return Over::Said(crate::header::words(h, &head, &t.name));
            }
            return Over::Header { name: t.name.clone(), knob: None };
        }
        let (ax, ay) = (x - self.view.lanes_x(), y - self.view.top());
        let clip = edit::hit(&self.data.project, ax, ay, self.view.x_beats, self.view.y_px, self.view.ppb, &self.data.rows);
        let clip_over = |h: &Hit| {
            let c = &self.data.project.tracks[h.track].clips[h.clip];
            let sc = song.clips.iter().find(|x| x.id == h.id);
            let (s, e) = sc.map_or((c.start_beats * project::PPQ, (c.start_beats + c.len_beats) * project::PPQ), |x| (x.span.s, x.end_tick));
            Over::Clip { name: c.name.clone(), s, e, zone: h.zone, midi: t.midi }
        };
        let (ox, oy, _, _) = self.area.get();
        let env = lanes::Env { tl: &self.data.project, song, geo: self.geo(), header_w: self.view.lanes_x(), ruler_h: self.view.top(), origin: (ox, oy), main: self.main_span(), name_dy: self.name_dys() };
        // A point wins over a clip edge or name bar, as `Lanes::press_on` does (#931).
        if let Some(w) = self.lanes.read(cx).point_words(&env, x, y) { return Over::Said(w); }
        if let Some(h) = clip.as_ref().filter(|h| h.zone != Zone::Body) { return clip_over(h); }
        if let Some(w) = self.lanes.read(cx).words(&env, x, y) { return Over::Said(w); }
        match clip { Some(h) => clip_over(&h), None => Over::Lane }
    }
    /// Tab while dragging clips by their name bars (Live): the drag ends here and its clips go along to Session View.
    pub(super) fn take_clip_drag(&mut self, cx: &mut Context<Self>) -> Option<Vec<String>> {
        let d = self.drag.as_ref()?;
        if !(d.moved && d.mode == editor_core::edit::Mode::Move && !matches!(d.hit.zone, Zone::Body)) { return None; }
        let d = self.drag.take()?;
        cx.notify();
        Some(d.ids)
    }
    /// A Session clip carried here with Tab let go: it goes on the track under the pointer at the grid line, one loop
    /// long (as a launcher cell dragged onto the timeline).
    fn drop_carried(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let Some(crate::panels::state::Carry::Session(id)) = doc.update(cx, |d, _| d.carry.take()) else { return false };
        let Some((x, y)) = self.pointer else { return true };
        if x < self.view.lanes_x() { return true; }
        let track = self.data.rows.track_at((y - self.view.top() + self.view.y_px).max(0.0)).and_then(|r| self.data.project.tracks.get(r)).map(|t| t.id.clone());
        let tick = self.snap_beat(self.beat_at(x), false) * project::PPQ;
        if let Some(made) = self.write("Clip to Arrangement", cx, |e| e.to_arrangement(&[(id, track)], tick)) {
            if made.is_empty() { self.status("That track can't hold this clip (MIDI and audio stay apart)."); } else { self.sel.replace(made); self.share_sel(cx); }
        }
        true
    }
    /// Keeps the playhead moving with the mouse still (#841): a notify dirties the window, which wakes its display
    /// link even when the link paused between frames. Ends itself once playback stops.
    fn pump_while_playing(&mut self, cx: &mut Context<Self>) {
        if self.play_pump.is_some() { return; }
        self.play_pump = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_micros(8_333)).await;
                let go = this.update(cx, |t, cx| {
                    if !t.want_playing { return false; }
                    cx.notify();
                    true
                });
                if !matches!(go, Ok(true)) { break; }
            }
        }));
    }
    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        crate::info::drag(cx, "");
        if self.drop_carried(cx) { cx.notify(); return; }
        self.range_up(cx);
        if std::mem::take(&mut self.press_on_time) { self.finish_pick(cx); }
        let Some(d) = self.drag.take() else { return };
        // A click (no drag) on a clip's left or right edge: the insert line, where play starts, goes to that edge (#845).
        if !d.moved && matches!(d.hit.zone, Zone::EdgeL | Zone::EdgeR) && d.mode != editor_core::edit::Mode::Slip {
            if let Some(t) = self.data.project.tracks.get(d.hit.track) {
                let beat = if d.hit.zone == Zone::EdgeL { d.grab_start } else { d.grab_start + d.grab_len };
                let track = t.id.clone();
                self.play_from = Some(beat);
                self.set_marks(None, Some(editor_core::ranges::Insert { tick: beat * project::PPQ, track: track.clone() }), cx);
                if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.select_track(Some(track), cx)); }
            }
            return;
        }
        if !d.moved || (d.mode == editor_core::edit::Mode::Move && matches!(d.hit.zone, Zone::Body)) || self.doc.is_none() {
            return;
        }
        let spec = self.spec(&d, cx);
        let p = edit::plan(&self.data.project, &spec);
        match p {
            // Live: dropped below the last track, the clips go onto new tracks there.
            Plan::Move { dbeats, .. } if edit::past_last(&self.data.project, &d.ids, spec.raw_tracks) => {
                if let Some(r) = self.edit(if d.copy { "Copy to New Track" } else { "Move to New Track" }, cx, |e| e.move_clips_to_new_tracks(&d.ids, dbeats, d.copy)) {
                    self.sel.replace(r);
                    self.share_sel(cx);
                }
            }
            Plan::Move { dbeats, dtracks } => {
                let name = if d.copy { "Copy" } else { "Move" };
                // Lock Clip: locked clips stay (an Option-copy of them still works); the line says so.
                if !d.copy {
                    let n = doc_song(self, cx).map_or(0, |s| editor_core::clipverbs::movable(&s, &d.ids).1);
                    if n > 0 { self.status(editor_core::clipverbs::locked_words(n)); }
                }
                if let Some(r) = self.edit(name, cx, |e| e.move_clips(&d.ids, dbeats, dtracks, d.copy)) {
                    if d.copy {
                        self.sel.replace(r);
                        self.share_sel(cx);
                    }
                }
            }
            Plan::Trim { left, edge } => {
                if doc_song(self, cx).is_some_and(|s| editor_core::clipverbs::movable(&s, &[d.hit.id.clone()]).1 > 0) {
                    return self.status(editor_core::clipverbs::locked_words(1));
                }
                self.edit("Trim", cx, |e| e.trim(&d.hit.id, left, edge));
            }
            Plan::Fade { fade_in, beats } => self.set_fade(&d.hit.id, fade_in, beats, cx),
            Plan::Bend { fade_in, shape } => self.set_fade_shape(&d.hit.id, fade_in, shape, cx),
            Plan::XBend { shape } => {
                let id = d.hit.id.clone();
                if self.data.project.tracks.get(d.hit.track).and_then(|t| t.clips.get(d.hit.clip)).and_then(|c| c.xfade.as_ref()).is_some_and(|x| x.shape == shape) { return; }
                self.write("Crossfade Shape", cx, |e| e.set_xfade_shape(&id, Some(&shape)));
            }
            Plan::Slip { dbeats } => {
                let n = doc_song(self, cx).map_or(0, |s| editor_core::clipverbs::movable(&s, &d.ids).1);
                if n > 0 { self.status(editor_core::clipverbs::locked_words(n)); }
                self.edit("Slip", cx, |e| e.slip(&d.ids, dbeats));
            }
            Plan::Stretch { left, edge } => {
                if doc_song(self, cx).is_some_and(|s| editor_core::clipverbs::movable(&s, &[d.hit.id.clone()]).1 > 0) {
                    return self.status(editor_core::clipverbs::locked_words(1));
                }
                self.edit("Stretch", cx, |e| e.stretch(&d.hit.id, left, edge));
            }
            Plan::Roll { left, edge } => {
                if doc_song(self, cx).is_some_and(|s| editor_core::clipverbs::movable(&s, &[d.hit.id.clone()]).1 > 0) {
                    return self.status(editor_core::clipverbs::locked_words(1));
                }
                if self.edit("Rolling Edit", cx, |e| e.roll(&d.hit.id, left, edge)) == Some(false) {
                    self.status("The edit can't roll there: one of the clips has no more audio that way");
                }
            }
            Plan::Repeat { end } => {
                if doc_song(self, cx).is_some_and(|s| editor_core::clipverbs::movable(&s, &[d.hit.id.clone()]).1 > 0) {
                    return self.status(editor_core::clipverbs::locked_words(1));
                }
                if let Some(made) = self.edit("Repeat Clip", cx, |e| e.loop_clip(&d.hit.id, end)) {
                    self.status(if made.is_empty() { "No repeats: drag the loop corner past the clip's end".to_string() } else { format!("Repeated the clip: {} more", made.len()) });
                }
            }
        }
    }
    /// A fade handle let go: the fade's new length (beats) in the clip's source frames, one Undo step.
    fn set_fade(&mut self, id: &str, fade_in: bool, beats: f64, cx: &mut Context<Self>) {
        use crate::clipprops as cp;
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(c) = song.clips.iter().find(|c| c.id == id).cloned() else { return };
        let now = cp::fades_of(&c, cp::frames_of(&song, &c));
        let frames = cp::fade_from_ticks(&song, &c, &now, fade_in, beats * project::PPQ);
        let mut next = now.clone();
        if fade_in { next.fin = frames } else { next.fout = frames }
        if next == now { return; }
        let v = next.value();
        self.write(if fade_in { "Fade In" } else { "Fade Out" }, cx, |e| e.set_clip(&c.id, project::edit::ClipFields { fades: Some(v), ..Default::default() }));
    }
    /// A fade's curve diamond let go: its new shape, one Undo step.
    fn set_fade_shape(&mut self, id: &str, fade_in: bool, shape: project::Shape, cx: &mut Context<Self>) {
        use crate::clipprops as cp;
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(c) = song.clips.iter().find(|c| c.id == id).cloned() else { return };
        let now = cp::fades_of(&c, cp::frames_of(&song, &c));
        let mut next = now.clone();
        if fade_in { next.sin = shape } else { next.sout = shape }
        if next == now { return; }
        let v = next.value();
        self.write("Fade Shape", cx, |e| e.set_clip(&c.id, project::edit::ClipFields { fades: Some(v), ..Default::default() }));
    }
    /// A fade diamond double-clicked: straight again.
    fn straighten_fade(&mut self, id: &str, fade_in: bool, cx: &mut Context<Self>) { self.set_fade_shape(id, fade_in, project::Shape::Lin, cx) }
    pub(super) fn overlay(&self, cx: &App) -> Overlay {
        let mut ov = Overlay { sel: self.sel.set(), looped: self.looped, grid: self.tb.grid, brace: self.brace_picked, punch: self.punch_ov(), sections: self.sections_ov(cx), pills: self.pills.clone(), tempo: self.tempo_ov(cx), notes: self.notes_ov(cx), ..Default::default() };
        (ov.range, ov.insert) = self.marks_ov(cx);
        ov.song = self.doc.as_ref().map(|d| d.read(cx).song.clone());
        ov.insert_alpha = self.insert_alpha(cx.reduce_motion());
        ov.take_sel = self.lane_sel.as_ref().and_then(|r| {
            let ti = self.data.project.tracks.iter().position(|t| t.id == r.track)?;
            let k = self.data.project.tracks[ti].lanes.iter().position(|l| l.id == r.lane)?;
            Some((ti, k, r.s / project::PPQ, r.e / project::PPQ))
        });
        ov.snap_line = self.snap_line_beat(cx);
        ov.recording = self.recording_ov();
        ov.rec_wave = self.rec_wave_ov();
        if let Some((ti, from, p)) = self.shot_rec.as_ref().filter(|(_, from, _)| self.view.playhead > *from) {
            ov.recording = Some((*ti, *from));
            ov.rec_wave = Some((*from, self.view.playhead, p.clone()));
        }
        ov.inserts = self.inserts_ov(cx);
        ov.tails = self.tails_ov(cx);
        ov.video = self.has_video(cx);
        ov.auto_show = self.lanes.read(cx).show;
        if let Some(d) = &self.doc { ov.chats = d.read(cx).chat_counts(); }
        ov.map = self.midimap.map.on.then(|| self.midimap.marks.clone()); // MIDI Map Mode's tints on the headers
        // A drag shows where it drops; else a "+" or Swap… waiting for the browser shows where its pick goes.
        let place = self.doc.as_ref().and_then(|d| d.read(cx).plugin_place.clone());
        // A drag's landing place is a 1 px accent line; a waiting pick draws no line on the header (Leo 2026-12-10, "what
        // is this blue lines fix em"): Track View marks its place, and a pick at the chain's end lights the "+" words.
        ov.ins_drop = self.ins_over.as_ref().map(|o| (o.key.clone(), o.place));
        ov.ins_pick_end = match &place {
            Some(crate::panels::devices::Placing { track, at: crate::panels::devices::PlaceMark::Before(i), .. })
                // `i` counts the header's insert lines (a rack is one), as DevicePanel::placing does.
                // The chain is a track's, a return's or Main's (placing names Main by MAIN_ID).
                if self.doc.as_ref().is_some_and(|d| {
                    let song = &d.read(cx).song;
                    let chain = if track == crate::mixer::MAIN_ID { song.main.as_ref() } else { song.tracks.iter().chain(&song.returns).find(|t| &t.id == track) };
                    chain.is_none_or(|t| *i >= editor_core::inserts::lines(t).iter().filter(|l| l.kind == editor_core::inserts::Kind::Insert).count())
                }) => Some(track.clone()),
            _ => None,
        };
        ov.ins_swap = match place {
            Some(crate::panels::devices::Placing { track, at: crate::panels::devices::PlaceMark::Replace(u), .. }) => Some((track, u)),
            _ => None,
        };
        ov.box_picked = self.box_picked.clone();
        ov.checks = { let m = self.mix.read(cx); (m.mono, m.bypass) };
        ov.cue_mode = self.mix.read(cx).cue_mode;
        ov.loud = self.live().map(|l| l.loudness());
        ov.main_meter = self.mix.read(cx).levels(mixer::MAIN_ID);
        if let Some(doc) = &self.doc {
            let song = doc.read(cx).song.clone();
            let m = self.mix.read(cx);
            let all = || self.data.project.tracks.iter().chain(self.data.project.returns.iter()); // the returns' headers too
            ov.heads = all().map(|t| (t.id.clone(), self.head_of(&t.id, cx))).collect();
            let at_work = doc.read(cx).agent_at_work();
            for (id, by) in at_work.into_iter().chain(self.shot_at_work.iter().cloned()) { if let Some(h) = ov.heads.get_mut(&id) { h.at_work = Some(by); } }
            for id in doc.read(cx).selected_tracks() { if let Some(h) = ov.heads.get_mut(&id) { h.sel = true; } }
            // Tracks holding a selected clip light up too (lit_tracks), marked in place: nothing new allocated per frame.
            for t in &self.data.project.tracks { if self.holds_selected_clip(t) { if let Some(h) = ov.heads.get_mut(&t.id) { h.sel = true; } } }
            ov.mix = all().map(|t| (t.id.clone(), (m.volume(&song, &t.id), m.pan(&song, &t.id)))).collect();
            ov.mix.insert(mixer::MAIN_ID.into(), (m.volume(&song, mixer::MAIN_ID), 0.0));
            ov.meters = all().filter(|t| m.meters.contains_key(&t.id)).map(|t| (t.id.clone(), m.levels(&t.id))).collect();
            ov.automated = crate::lanes::ops::automated_keys(&song, all().map(|t| t.id.clone()));
            let word = |a: lanes::record::AutoMode| a.label().to_string();
            ov.modes = self.data.project.tracks.iter().map(|t| (t.id.clone(), word(m.auto_mode(&t.id)))).collect();
            if let Some(n) = lanes::ops::main_node(&song) { ov.modes.insert(mixer::MAIN_ID.into(), word(m.auto_mode(n))); }
            ov.audition = m.audition.as_ref().and_then(|(t, l)| {
                let ti = self.data.project.tracks.iter().position(|x| &x.id == t)?;
                Some((ti, self.data.project.tracks[ti].lanes.iter().position(|x| &x.id == l)?))
            });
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
            let env = lanes::Env { tl: &self.data.project, song: &song, geo: self.geo(), header_w: self.view.lanes_x(), ruler_h: self.view.top(), origin: (ox, oy), main: self.main_span(), name_dy: self.name_dys() };
            ov.lanes = self.lanes.read(cx).frame(&env, self.data.rows.visible(self.view.y_px, self.view.y_px + ah));
        }
        if let Some(d) = self.drag.as_ref().filter(|d| d.moved && (d.mode != editor_core::edit::Mode::Move || !matches!(d.hit.zone, Zone::Body))) {
            let spec = self.spec(d, cx);
            let p = edit::plan(&self.data.project, &spec);
            ov.ghosts = edit::ghosts(&self.data.project, &spec, &p);
            if let Plan::Fade { fade_in, beats } = p { ov.fade = Some((d.hit.id.clone(), fade_in, beats)); }
            if let Plan::Bend { fade_in, shape } = p { ov.bend = Some((d.hit.id.clone(), fade_in, shape)); }
            else if let Plan::XBend { shape } = p { ov.xbend = Some((d.hit.id.clone(), shape)); }
        }
        if let Some(f) = self.take_fade() { ov.fade = Some(f); }
        ov.hover = self.hover_clip.clone();
        ov.agents = self.agent_cursors(cx);
        ov.proc_at = self.process_preview_at(cx);
        ov.reorder = self.reorder_line();
        ov.take_ghost = self.take_ghost();
        ov
    }
    fn total_h(&self) -> f32 { self.data.rows.total() }
    /// Zoom by `f` round canvas x `x`: the beat under the pointer stays put.
    fn zoom_at_pointer(&mut self, x: f32, f: f64) {
        let mx = (x - self.view.lanes_x()).max(0.0) as f64;
        let end = self.end_beats();
        let at = crate::nav::anchor_on_project(self.view.x_beats + mx / self.view.ppb, end);
        let max = crate::samples::max_ppb(self.data.project.bpm);
        let ppb = (self.view.ppb * f).clamp(MIN_PPB, max);
        let width = (self.area.get().2 - self.view.lanes_x() - self.cover_r.get()).max(1.0) as f64;
        let ax = (at - self.view.x_beats) * self.view.ppb; // where the anchor sits on screen
        let z = crate::nav::limit(crate::nav::Zoom { x_beats: at - ax / ppb, ppb }, end, width, MIN_PPB, max);
        (self.view.x_beats, self.view.ppb) = (z.x_beats, z.ppb);
    }
    /// The project's last clip end, in beats.
    pub(super) fn end_beats(&self) -> f64 {
        self.data.project.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.start_beats + c.len_beats).fold(0.0, f64::max)
    }
    /// Shows or hides a track's take lanes (its header's arrow, U, the header's menu): the rows are laid out again.
    pub(super) fn toggle_takes(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.data.project.tracks.iter().any(|t| t.id == id && !t.lanes.is_empty()) { return; }
        if !self.takes_shown.remove(id) { self.takes_shown.insert(id.to_string()); }
        self.relayout(cx);
    }
    /// Opens or closes a group (its header's arrow, the header's menu): its members' rows go, their clips show dimmed
    /// on the group's row (Logic). Per person, as the web's `foldGroup`.
    pub(super) fn fold_group(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.data.project.tracks.iter().any(|t| t.id == id && t.group) { return; }
        if !self.closed_groups.remove(id) { self.closed_groups.insert(id.to_string()); }
        self.relayout(cx);
        let (_, _, _, ah) = self.area.get();
        if ah > 0.0 { self.clamp(ah); }
    }
    /// Lays the rows out again when the automation lanes in their own rows changed (the picker's Show in Own Lane, A).
    fn sync_autos(&mut self, cx: &mut Context<Self>) {
        if self.lanes.read(cx).own_counts(&self.data.project, self.main_node(cx).as_deref()) != self.data.autos {
            self.relayout(cx);
            // Rows taken away can leave the scroll past the end.
            let (_, _, _, ah) = self.area.get();
            if ah > 0.0 { self.clamp(ah); }
        }
    }
    /// The same project with its rows laid out again (take lanes, own automation lanes).
    pub(super) fn relayout(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = &self.doc { self.hidden_mine = d.read(cx).hidden.clone(); }
        let d = &self.data;
        let autos = self.lanes.read(cx).own_counts(&d.project, self.main_node(cx).as_deref());
        let mine = self.hidden_mine.clone();
        let d = &self.data;
        let mut data = data_of(d.project.clone(), d.offsets.clone(), d.synth, d.peaks.clone(), &self.takes_shown, &self.closed_groups, &mine, &autos, &d.fx);
        data.samples = d.samples.clone();
        data.tags = d.tags.clone();
        data.open = Mutex::new(d.open.lock().unwrap().clone());
        data.open_notes = Mutex::new(d.open_notes.lock().unwrap().clone());
        data.bars = d.bars.clone();
        data.heads = Mutex::new(d.heads.lock().unwrap().clone());
        data.painted = Mutex::new(d.painted.lock().unwrap().clone());
        self.data = Arc::new(data);
        cx.notify();
    }
    /// U: the selected track's takes, else those of the first selected clip's track.
    fn show_takes(&mut self, cx: &mut Context<Self>) {
        let picked = self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone());
        let id = picked.or_else(|| self.data.project.tracks.iter().find(|t| t.clips.iter().any(|c| self.sel.contains(&c.id))).map(|t| t.id.clone()));
        match id {
            Some(id) if self.data.project.tracks.iter().any(|t| t.id == id && !t.lanes.is_empty()) => self.toggle_takes(&id, cx),
            _ => *self.shared.status.lock().unwrap() = "Show Takes: select a track with takes".into(),
        }
    }
    /// What a canvas y is over: a track's row or one of its take lanes.
    pub(super) fn slot_at(&self, y: f32) -> Option<Slot> { if y < self.view.top() || self.in_pin(y) { None } else { self.data.rows.at(y - self.view.top() + self.view.y_px) } }
    /// The track whose own row is under a canvas y (a take lane is not).
    pub(super) fn track_row(&self, y: f32) -> Option<usize> { match self.slot_at(y)? { Slot::Track(t) => Some(t), Slot::Lane(..) | Slot::Auto(..) => None } }
    /// A track row's top in the canvas.
    /// Scrolls the track's top (its name) to the strip's top.
    pub(in crate::app) fn show_track(&mut self, id: &str) {
        let Some(ti) = self.data.project.tracks.iter().position(|t| t.id == id) else { return };
        self.view.y_px = self.data.rows.top(ti).min((self.total_h() - self.data.rows.track_h_of(ti)).max(0.0)).max(0.0);
    }
    pub(super) fn row_top(&self, ti: usize) -> f32 { self.view.top() + self.data.rows.top(ti) - self.view.y_px }
    pub(super) fn geo(&self) -> lanes::Geo { lanes::Geo::new(self.view.x_beats, self.view.y_px, self.view.ppb, self.data.rows.clone()) }
    /// `h` is the canvas's height (ruler included).
    fn clamp(&mut self, h: f32) {
        let max_y = self.data.rows.scroll_max((h - self.view.top()).max(0.0));
        self.view.y_px = self.view.y_px.clamp(0.0, max_y);
        self.view.ppb = self.view.ppb.clamp(MIN_PPB, crate::samples::max_ppb(self.data.project.bpm));
        // Scrolling stops half a screen before the project's end (Z2).
        let span = ((self.area.get().2 - self.view.lanes_x()).max(1.0) as f64) / self.view.ppb;
        let last = (self.end_beats().max(16.0) - span * 0.5).max(0.0);
        self.view.x_beats = self.view.x_beats.max(-BEATS_PER_BAR).min(last);
    }
}

/// Registers one `on_action` listener per action in the list, each with its own value: `$body` runs with it as `$n`.
macro_rules! each_action {
    ($el:expr, $cx:expr, [$($a:ident => $v:expr),* $(,)?], |$this:ident, $n:ident, $w:pat_param, $c:ident| $body:expr) => {{
        let mut el = $el;
        $( el = el.on_action($cx.listener(|$this, _: &commands::$a, $w, $c| { let $n = $v; $body })); )*
        el
    }};
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_autos(cx);
        // Tracks this person hid last time (kept per project) take no room from the first frame.
        if self.doc.as_ref().is_some_and(|d| d.read(cx).hidden != self.hidden_mine) { self.relayout(cx); }
        self.keep_view(cx); // per project, for the next open
        if self.blur_sub.is_none() {
            let focus = self.focus.clone();
            self.blur_sub = Some(cx.on_blur(&focus, window, |t, _, cx| { if t.tb.nav.space.take().is_some() { cx.notify(); } }));
        }
        self.watch_selection(cx);
        // A name field over the timeline (section, track, Plan, tempo) took the keyboard and is gone: the keys come
        // back here, so Cmd+Z right after naming a section undoes, as in the old page.
        if self.naming.is_none() && self.head_naming.is_none() && window.focused(cx).is_none() { window.focus(&self.focus, cx); }
        let vs = window.viewport_size();
        let (vw, vh) = (f32::from(vs.width), f32::from(vs.height));
        // The canvas's size: the window's until it is painted inside the shell.
        let (_, _, aw, ah) = self.area.get();
        let ch = if aw > 0.0 { ah } else { vh - TOOLBAR_H };

        self.notes.tempo_h = if self.tempo_shown(cx) { crate::tempo_track::SIG_H } else { 0.0 };
        self.notes.lines = self.notes_lines(window, cx);
        self.insert_keep_pulsing(cx);
        self.dpr = window.scale_factor();
        self.picture_row_frame(window, cx);
        self.picture_window_frame(window, cx);
        let band = self.notes.pic_h + self.notes.tempo_h + timeline_notes::band_h(self.notes.lines);
        // The tracks' room changed: keep the scroll in range, once the canvas's size is known (a guess from the window's
        // would scroll a tab that just opened, or came back, away from where it was kept).
        if band != self.view.band_h { self.view.band_h = band; if aw > 0.0 { self.clamp(ch); } }
        let live = self.live();
        let status = self.shared.status.lock().unwrap().clone();
        editor_core::trace::status(&status); // the feedback trace keeps the status line when it changes
        crate::info::audio(cx, if live.is_some() { "Audio ready" } else if status.starts_with("Connecting") { "Starting audio…" } else { "No audio" });
        // Audio still coming in while the app reads the project's sounds, and this project's files going up.
        let loading = if live.is_none() && status.starts_with("Connecting") { let (h, t) = *self.shared.loading.lock().unwrap(); editor_core::audio::loading_line(h, t) } else { None };
        let uploading = live.as_ref().and_then(|l| editor_core::audio::upload_line(&l.audio.lock().unwrap().uploads, &l.project));
        crate::info::loads(cx, loading.as_deref().unwrap_or(""), uploading.as_deref().unwrap_or(""));
        if loading.is_some() { window.request_animation_frame(); }
        if live.is_some() {
            self.feed_mix(true, cx); // the headers' meters
        }
        self.midi_thru(cx);
        self.native_focus(cx);
        self.launch_follow(cx);
        self.loop_wait(cx);
        self.midi_map_frame(window, cx);
        if let Some(l) = &live {
            if self.autoplay {
                self.autoplay = false;
                self.toggle_play();
            }
            if self.process.as_ref().is_some_and(|p| p.preview.is_some()) { window.request_animation_frame(); } // Preview's line
            if self.process.as_mut().is_some_and(|p| std::mem::take(&mut p.resync)) { self.process_sync_preview(cx); }
            if self.want_playing {
                // What is heard now: the app's heard frame moved on by the clock between its states (20 a second),
                // the output's latency behind where it rendered to, inside the loop.
                self.view.playhead = l.beat_of_frame(l.heard_frame());
                self.follow_playhead(); // Follow Playback: when it leaves the window, the page turns
                self.check_play_selection();
                self.scrub_due();
                window.request_animation_frame();
                self.pump_while_playing(cx);
            } else {
                self.play_pump = None;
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
        let mut ov = self.overlay(cx);
        ov.flashes = self.agent_flashes(cx);
        ov.box_washes = self.doc.as_ref().map(|d| d.read(cx).agent_box_washes(cx.reduce_motion())).unwrap_or_default();
        if !ov.flashes.is_empty() || !ov.box_washes.is_empty() { window.request_animation_frame(); } // the wash fades (motion rec 3)
        ov.strip = self.strip_ov(cx);
        ov.quant = self.quant_ov(cx);
        ov.pins = self.pin_dots(cx);
        ov.picture = self.picture_ov(cx);
        self.picture_row_after(window);
        let pin_card = self.pin_card_element(cx);
        let strip_panel = self.strip_panel((vw, vh), cx).or_else(|| self.quant_panel((vw, vh), cx)).or_else(|| self.to_midi_panel((vw, vh), cx)).or_else(|| self.process_panel((vw, vh), cx)).or_else(|| self.fades_panel((vw, vh), cx)).or_else(|| self.ask_panel((vw, vh), cx));
        let view = self.view;
        let foot = (ov.tempo.clone(), self.data.project.bpm);
        // Alone in the window (a made-up project) the timeline draws its own toolbar; in the shell the shell puts it
        // over the whole window (ToolbarView).
        let toolbar = (!self.in_shell).then(|| self.toolbar(window, cx));
        let toast = self.toast_element(&status, window, cx);
        let area = self.area.clone();
        let (deep_live, me) = (live.clone(), cx.entity().downgrade());
        let lane_menu = self.doc.clone().and_then(|doc| {
            let song = doc.read(cx).song.clone();
            let mode = self.lanes.read(cx).menu_track().map_or_else(Default::default, |t| self.mix.read(cx).auto_mode(t));
            let fx = self.lanes.read(cx).menu_track().map(|t| self.fx_lanes(&song, t)).unwrap_or_default();
            self.lanes.read(cx).menu_element(&self.lanes, &doc, &self.mix, mode, &song, &fx)
        });
        let ctx_menu = self.context_menu(cx);
        let picture_win = self.picture_window((vw, vh), cx);
        let head_a11y = self.head_a11y_elements(cx);

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            // Commands come from the table (commands.rs); a key no command took still reaches the lanes here.
            .key_context("Editor Timeline")
            .on_action(cx.listener(|this, _: &commands::PlayStop, _, cx| { this.play_stop(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::PasteAndFill, _, cx| { this.paste_and_fill(cx); cx.notify() }))
            // ?: the info bar's help words (the Mac's menu bar has its own handler, which also checks the menu item).
            .when(cfg!(not(feature = "native")), |d| d.on_action(cx.listener(|_, _: &commands::InfoBarHelp, _, cx| crate::info::toggle_help(cx))))
            .on_action(cx.listener(|this, _: &commands::ShuffleDelete, _, cx| { this.shuffle_delete(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::InsertSilenceHere, _, cx| { this.insert_silence_here(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::CloseGaps, _, cx| { this.close_gaps(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SelectAfterInsertLine, _, cx| { this.select_after_insert(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::MoveClipStartToPlayhead, _, cx| { this.move_clips_to_playhead(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::GoToNextHit, _, cx| this.go_to_hit(1, false, cx)))
            .on_action(cx.listener(|this, _: &commands::GoToPreviousHit, _, cx| this.go_to_hit(-1, false, cx)))
            .on_action(cx.listener(|this, _: &commands::SelectToNextHit, _, cx| this.go_to_hit(1, true, cx)))
            .on_action(cx.listener(|this, _: &commands::SelectToPreviousHit, _, cx| this.go_to_hit(-1, true, cx)))
            .on_action(cx.listener(|this, _: &commands::MoveSelectionUp, _, cx| this.range_track(-1, false, cx)))
            .on_action(cx.listener(|this, _: &commands::MoveSelectionDown, _, cx| this.range_track(1, false, cx)))
            .on_action(cx.listener(|this, _: &commands::ExtendSelectionUp, _, cx| this.range_track(-1, true, cx)))
            .on_action(cx.listener(|this, _: &commands::ExtendSelectionDown, _, cx| this.range_track(1, true, cx)))
            .on_action(cx.listener(|this, _: &commands::SpotClip, window, cx| this.spot_open(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SpotToTimeStamp, _, cx| this.spot_to_stamp(cx)))
            .on_action(cx.listener(|this, _: &commands::InsertMidiClip, _, cx| this.insert_midi_clip(cx)))
            .on_action(cx.listener(|this, _: &commands::MoveClipEndToPlayhead, _, cx| { this.move_clips_to_playhead(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SaveAsMidiFile, _, cx| { this.save_as_midi(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::DuplicateAsAlias, _, cx| { this.duplicate_as_alias(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::LinkAsAliases, _, cx| { this.link_as_aliases(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::UnlinkAlias, _, cx| { this.unlink_alias(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::MuteTrack, _, cx| { this.mute_menu_track(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::RecordEnableTrack, _, cx| { this.arm_selected(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SoloTrack, _, cx| { this.solo_menu_track(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SoloSafe, _, cx| { this.solo_safe_menu_track(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::FindTrack, window, cx| this.find_track_open(window, cx)))
            .on_action(cx.listener(|this, _: &commands::MoveTracksUp, _, cx| { this.move_tracks_by(-1, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::MoveTracksDown, _, cx| { this.move_tracks_by(1, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::AllTracksBars, _, cx| { this.all_tracks_timebase("bars", cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::AllTracksTime, _, cx| { this.all_tracks_timebase("time", cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::TrackHeightStandard, _, cx| { this.standard_height(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::AddSection, window, cx| { this.add_section_at_playhead(window, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::PreviousSection, _, cx| { this.section_step(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::NextSection, _, cx| { this.section_step(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SelectTrackAbove, _, cx| if !this.brace_arrow(0, 1, cx) { this.select_track_by(-1, cx) }))
            .on_action(cx.listener(|this, _: &commands::SelectTrackBelow, _, cx| if !this.brace_arrow(0, -1, cx) { this.select_track_by(1, cx) }))
            .on_action(cx.listener(|this, _: &commands::MoveLeftOneFrame, _, cx| this.frame_step(-1.0, cx)))
            .on_action(cx.listener(|this, _: &commands::MoveRightOneFrame, _, cx| this.frame_step(1.0, cx)))
            .on_action(cx.listener(|this, _: &commands::FitTracks, _, cx| this.fit_tracks(cx)))
            .on_action(cx.listener(|this, _: &commands::CenterPlayhead, _, cx| this.center_playhead(cx)))
            .on_action(cx.listener(|this, _: &commands::BarsOrTime, _, cx| this.toggle_clock(cx)))
            .when(true, |d| each_action!(d, cx, [Buffer64 => 64, Buffer128 => 128, Buffer256 => 256, Buffer512 => 512, Buffer1024 => 1024, Buffer2048 => 2048], |this, n, _, cx| this.set_buffer_menu(n, cx)))
            .when(true, |d| each_action!(d, cx, [Rate44 => 44100, Rate48 => 48000, Rate88 => 88200, Rate96 => 96000], |this, n, _, cx| this.set_engine_rate(n, cx)))
            .on_action(cx.listener(|this, _: &commands::RescanPlugins, _, cx| this.rescan_menu(cx)))
            .on_action(cx.listener(|this, _: &commands::Record, _, cx| { this.record(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SeparateAtTransients, _, cx| { this.separate(timeline_cut::At::Transients, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SeparateOnGrid, _, cx| { this.separate(timeline_cut::At::Grid, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::StripSilence, _, cx| this.strip_silence(cx)))
            .on_action(cx.listener(|this, _: &commands::QuantizeAudio, _, cx| this.quantize_audio(cx)))
            .on_action(cx.listener(|this, _: &commands::FadesDialog, _, cx| this.fades_dialog(cx)))
            .on_action(cx.listener(|this, _: &commands::AutomationFollowsEdit, _, cx| this.follows_toggle(cx)))
            .on_action(cx.listener(|this, _: &commands::SliceAtTransients, _, cx| this.make_kit(timeline_kit::KitFrom::Transients, cx)))
            .on_action(cx.listener(|this, _: &commands::SliceOnGrid, _, cx| this.make_kit(timeline_kit::KitFrom::Grid, cx)))
            .on_action(cx.listener(|this, _: &commands::DrumKitFromClips, _, cx| this.make_kit(timeline_kit::KitFrom::Clips, cx)))
            .on_action(cx.listener(|this, _: &commands::ConvertMelodyToMidi, _, cx| this.to_midi(project::edit::tomidi::Kind::Melody, cx)))
            .on_action(cx.listener(|this, _: &commands::ConvertDrumsToMidi, _, cx| this.to_midi(project::edit::tomidi::Kind::Drums, cx)))
            .on_action(cx.listener(|this, _: &commands::ConvertBeatboxToDrums, _, cx| this.to_midi(project::edit::tomidi::Kind::Beatbox, cx)))
            .on_action(cx.listener(|this, _: &commands::ConvertChordsToMidi, _, cx| this.to_midi(project::edit::tomidi::Kind::Chords, cx)))
            .on_action(cx.listener(|this, _: &commands::GoToStart, _, cx| { this.relocate(0.0); this.show(0.0); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SnapToggle, _, cx| this.snap_toggle(cx)))
            .on_action(cx.listener(|this, _: &commands::NarrowGrid, _, cx| this.grid_narrower(cx)))
            .on_action(cx.listener(|this, _: &commands::WidenGrid, _, cx| this.grid_wider(cx)))
            .on_action(cx.listener(|this, _: &commands::TripletGrid, _, cx| this.grid_triplet(cx)))
            .on_action(cx.listener(|this, _: &commands::FixedOrAdaptiveGrid, _, cx| this.grid_adaptive(cx)))
            .on_action(cx.listener(|this, _: &commands::ZoomIn, _, cx| this.zoom_key(crate::nav::ZOOM_KEY, cx)))
            .on_action(cx.listener(|this, _: &commands::ZoomOut, _, cx| this.zoom_key(1.0 / crate::nav::ZOOM_KEY, cx)))
            .on_action(cx.listener(|this, _: &commands::ZoomToSelection, _, cx| { this.zoom_to_selection(cx); }))
            .on_action(cx.listener(|this, _: &commands::ZoomBack, _, cx| this.zoom_back(cx)))
            .on_action(cx.listener(|this, _: &commands::ZoomToggle, _, cx| this.zoom_toggle(cx)))
            .on_action(cx.listener(|this, _: &commands::FitProject, _, cx| this.fit_project_in_window(cx)))
            .on_action(cx.listener(|this, _: &commands::FollowPlayback, _, cx| this.follow_toggle(cx)))
            .on_action(cx.listener(|this, _: &commands::StopReturns, _, cx| this.stop_returns_toggle(cx)))
            .on_action(cx.listener(|this, _: &commands::WaveformZoomIn, _, cx| this.wave_zoom_by(crate::navgrab::WAVE_KEY, cx)))
            .on_action(cx.listener(|this, _: &commands::WaveformZoomOut, _, cx| this.wave_zoom_by(1.0 / crate::navgrab::WAVE_KEY, cx)))
            .on_action(cx.listener(|this, _: &commands::ResetWaveformZoom, _, cx| this.wave_zoom_by(0.0, cx)))
            .on_action(cx.listener(|this, _: &commands::GoToEnd, _, cx| this.go_to_end(cx)))
            .on_action(cx.listener(|this, _: &commands::BackOneBar, _, cx| this.bar_step(false, cx)))
            .on_action(cx.listener(|this, _: &commands::ForwardOneBar, _, cx| this.bar_step(true, cx)))
            .on_action(cx.listener(|this, _: &commands::PlaySelection, _, cx| this.play_selection(cx)))
            .on_action(cx.listener(|this, _: &commands::GoToPosition, window, cx| this.tb_open(timeline_toolbar::Field::Position, window, cx)))
            .on_action(cx.listener(|this, _: &commands::ShowClipLauncher, _, cx| this.toggle_launcher(cx)))
            .on_action(cx.listener(|this, _: &commands::Undo, _, cx| { this.undo(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Redo, _, cx| { this.undo(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Save, _, cx| {
                // File › Save: the only way the .togeda changes with the person's edits (Leo 2026-12-03); never
                // waits for an agent's run on this thread.
                if let Some(doc) = this.doc.clone() {
                    let r = doc.update(cx, |d, _| d.edit.try_save());
                    *this.shared.status.lock().unwrap() = match r {
                        Ok(true) => "Saved".into(),
                        Ok(false) => "Not saved yet: an agent is writing this project. Try again in a moment.".into(),
                        Err(e) => edit::save_problem(&e),
                    };
                    super::edited_dot(cx);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &commands::NextCut, _, cx| { this.go_to_cut(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::NextComment, _, cx| this.step_comment(true, cx)))
            .on_action(cx.listener(|this, _: &commands::PreviousComment, _, cx| this.step_comment(false, cx)))
            .on_action(cx.listener(|this, _: &commands::ShowTakes, _, cx| this.show_takes(cx)))
            .on_action(cx.listener(|this, _: &commands::CopyToMain, _, cx| { this.copy_to_main(None, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::PreviousCut, _, cx| { this.go_to_cut(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::NewMidiTrack, _, cx| { this.new_track(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::CaptureMidi, _, cx| this.capture_midi(cx)))
            .on_action(cx.listener(|this, _: &commands::Consolidate, _, cx| this.consolidate(cx)))
            .on_action(cx.listener(|this, _: &commands::Repeat, window, cx| this.repeat_clips(window, cx)))
            .on_action(cx.listener(|this, _: &commands::Heal, _, cx| { this.heal(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Crossfade, _, cx| { this.crossfade(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::RemoveCrossfade, _, cx| { this.remove_crossfade(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::TrimToSelection, _, cx| { this.trim_to_selection(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::TrimStartToInsertLine, _, cx| { this.trim_to_insert(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::TrimEndToInsertLine, _, cx| { this.trim_to_insert(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::TrimToNextClip, _, cx| { this.trim_to_neighbor(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::TrimToPreviousClip, _, cx| { this.trim_to_neighbor(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::RevertLastAgentEdit, _, cx| { this.revert_last_agent_edit(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::RenameClip, window, cx| this.rename_clip(window, cx)))
            .on_action(cx.listener(|this, _: &commands::ShowMenu, window, cx| this.menu_by_key(window, cx)))
            .on_action(cx.listener(|this, _: &commands::MuteClip, _, cx| { this.mute_clips(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::LockClip, _, cx| { this.lock_clips(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::ResetClipGain, _, cx| { this.reset_gain(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::NormalizeClips, window, cx| this.normalize_clips(window, cx)))
            .on_action(cx.listener(|this, _: &commands::ReverseClips, _, cx| { this.reverse_clips(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::RenameTrack, window, cx| this.track_menu_cmd(TrackCmd::Rename, window, cx)))
            .on_action(cx.listener(|this, _: &commands::TimebaseBars, window, cx| this.track_menu_cmd(TrackCmd::Timebase("bars"), window, cx)))
            .on_action(cx.listener(|this, _: &commands::TimebaseTime, window, cx| this.track_menu_cmd(TrackCmd::Timebase("time"), window, cx)))
            .on_action(cx.listener(|this, _: &commands::MakeInactive, window, cx| this.track_menu_cmd(TrackCmd::Inactive, window, cx)))
            .on_action(cx.listener(|this, _: &commands::DuplicateTrack, window, cx| this.track_menu_cmd(TrackCmd::Duplicate, window, cx)))
            .on_action(cx.listener(|this, _: &commands::DeleteTrack, window, cx| this.track_menu_cmd(TrackCmd::Delete, window, cx)))
            .on_action(cx.listener(|this, _: &commands::CommitTrack, window, cx| this.track_menu_cmd(TrackCmd::Commit, window, cx)))
            .on_action(cx.listener(|this, _: &commands::NewAudioTrack, _, cx| { this.new_track(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::NewReturnTrack, _, cx| { this.new_return(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::ClipColorTrack, _, cx| this.clip_color(None, cx)))
            .when(true, |d| each_action!(d, cx, [ClipColor0 => 0, ClipColor1 => 1, ClipColor2 => 2, ClipColor3 => 3, ClipColor4 => 4, ClipColor5 => 5, ClipColor6 => 6, ClipColor7 => 7, ClipColor8 => 8, ClipColor9 => 9, ClipColor10 => 10, ClipColor11 => 11], |this, n, _, cx| this.clip_color(Some(n), cx)))
            .when(true, |d| each_action!(d, cx, [TrackColor0 => 0, TrackColor1 => 1, TrackColor2 => 2, TrackColor3 => 3, TrackColor4 => 4, TrackColor5 => 5, TrackColor6 => 6, TrackColor7 => 7, TrackColor8 => 8, TrackColor9 => 9, TrackColor10 => 10, TrackColor11 => 11], |this, n, window, cx| this.track_menu_cmd(TrackCmd::Color(n), window, cx)))
            .on_action(cx.listener(|this, _: &commands::RenderWithPlugin, _, cx| this.process_clips(cx)))
            .on_action(cx.listener(|this, _: &commands::Split, _, cx| { if !this.split(cx) { this.split_at_playhead(cx); } cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Cut, _, cx| { this.cut(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Copy, _, cx| { this.copy(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Paste, _, cx| { this.paste(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Duplicate, _, cx| { this.duplicate(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::NudgeLeft, _, cx| { if !this.brace_arrow(-1, 0, cx) { this.nudge(-1.0, cx); } cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::NudgeRight, _, cx| { if !this.brace_arrow(1, 0, cx) { this.nudge(1.0, cx); } cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::InsertToNextEdge, _, cx| this.insert_to_edge(1, cx)))
            .on_action(cx.listener(|this, _: &commands::InsertToPreviousEdge, _, cx| this.insert_to_edge(-1, cx)))
            .on_action(cx.listener(|this, _: &commands::DoubleLoop, _, cx| this.resize_loop(timeline_loop::LoopSize::Double, cx)))
            .on_action(cx.listener(|this, _: &commands::HalveLoop, _, cx| this.resize_loop(timeline_loop::LoopSize::Halve, cx)))
            .on_action(cx.listener(|this, _: &commands::LengthenLoop, _, cx| this.resize_loop(timeline_loop::LoopSize::Longer, cx)))
            .on_action(cx.listener(|this, _: &commands::ShortenLoop, _, cx| this.resize_loop(timeline_loop::LoopSize::Shorter, cx)))
            .on_action(cx.listener(|this, _: &commands::SelectLoopContents, _, cx| { this.select_loop_contents(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::DeleteTime, _, cx| { this.delete_time(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::InsertSilence, _, cx| { this.insert_silence(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::CutTime, _, cx| { this.cut_time(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::PasteTime, _, cx| { this.paste_time(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::DuplicateTime, _, cx| { this.duplicate_time(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::FadeIn, _, cx| { this.fade_to(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::LoopPlayback, _, cx| this.loop_selection(cx)))
            .on_action(cx.listener(|this, _: &commands::PunchInOut, _, cx| this.punch_selection(cx)))
            .on_action(cx.listener(|this, _: &commands::ShowOverview, _, cx| this.toggle_overview(cx)))
            .on_action(cx.listener(|this, _: &commands::ShowTempoTrack, _, cx| this.toggle_tempo(cx)))
            .on_action(cx.listener(|this, _: &commands::ShowTimeSignatures, _, cx| this.toggle_sigs(cx)))
            .on_action(cx.listener(|this, _: &commands::SetLoopStart, _, cx| this.loop_edge(true, cx)))
            .on_action(cx.listener(|this, _: &commands::SetLoopEnd, _, cx| this.loop_edge(false, cx)))
            .on_action(cx.listener(|this, _: &commands::FadeOut, _, cx| { this.fade_to(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::DeleteFades, _, cx| { this.delete_fades(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::ClipGainUp, _, cx| { this.gain_step(1.0, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::ClipGainDown, _, cx| { this.gain_step(-1.0, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SelectAll, _, cx| { this.select_all(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::RestoreSelection, _, cx| { this.restore_selection(true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::RestoreNextSelection, _, cx| { this.restore_selection(false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SelectPreviousClip, _, cx| { this.select_clip_by(-1, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::SelectNextClip, _, cx| { this.select_clip_by(1, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::GroupTracks, _, cx| { this.group_selected(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::UngroupTracks, _, cx| { this.ungroup_selected(cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::TallerTracks, _, cx| { this.tracks_taller(1.25, false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::ShorterTracks, _, cx| { this.tracks_taller(0.8, false, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::TallerSelectedTracks, _, cx| { this.tracks_taller(1.25, true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::ShorterSelectedTracks, _, cx| { this.tracks_taller(0.8, true, cx); cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Deselect, _, cx| { if this.cancel_render() {} else if this.midi_map_escape(cx) {} else if this.cancel_pick(cx) {} else if this.ask.is_some() { this.ask_close(cx) } else if this.strip.is_some() { this.strip_close(cx) } else if this.quant.is_some() { this.quant_close(cx) } else if this.to_midi.is_some() { this.to_midi_close(cx) } else if this.process_shown() { this.process_hide(cx) } else if this.fades.is_some() { this.fades_close(cx) } else if this.pin_open.is_some() { this.close_pin(cx) } else { this.deselect(cx) } cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::Delete, _, cx| {
                // Map mode: the Mapping Browser's selected row. Then selected automation points, then the selected clips;
                // with none of those, a track picked by its header (Leo 2026-12-07, "delete track just delete key", Live).
                if this.midi_map_delete_row(cx) { cx.notify(); return; }
                if !this.tempo_delete_selected(cx) && !this.clear_take(cx)
                    && this.lane_call(cx, |l, _, d, lc| l.key("delete", lanes::Mods { shift: false, alt: false, cmd: false }, d, lc)) != Some(true)
                    && !this.clear_range(cx)
                {
                    if this.sel.ids().is_empty() && this.head_picked {
                        if let Some(id) = this.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone()) { this.delete_tracks(&id, cx); }
                    } else {
                        this.delete_selected(cx);
                    }
                }
                this.head_picked = false;
                cx.notify();
            }))
            .on_key_up(cx.listener(|this, ev: &gpui::KeyUpEvent, window, cx| {
                // Space let go without a drag plays (or stops) as it always did.
                if ev.keystroke.key == "space" && this.tb.nav.space.take() == Some(false) {
                    window.dispatch_action(Box::new(commands::PlayStop), cx);
                }
                if let Some((x, y)) = this.pointer { this.update_cursor(x, y, &ev.keystroke.modifiers, cx); } // the hand goes
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let k = &ev.keystroke;
                let cmd = k.modifiers.platform || k.modifiers.control;
                let m = lanes::Mods { shift: k.modifiers.shift, alt: k.modifiers.alt, cmd };
                if this.lane_call(cx, |l, _, d, lc| l.key(k.key.as_str(), m, d, lc)) == Some(true) {
                    cx.notify();
                } else if let Some(n) = k.key.parse::<usize>().ok().filter(|n| (1..=9).contains(n) && !cmd && !k.modifiers.alt) {
                    this.go_to_section(n - 1, cx); // 1 to 9: Pro Tools' memory locations
                }
            }))
            .bg(theme::c(theme::PAGE))
            .text_color(theme::c(theme::FG))
            .ui_type()
            .line_height(gpui::relative(theme::LEADING))
            .text_size(px(theme::T_BASE))
            .children(toolbar)
            .children(self.overview_element(cx))
            .child(
                div()
                    .id("timeline-area")
                    .flex_1()
                    .relative()
                    .cursor(self.cursor)
                    .on_hover(cx.listener(|this, over: &bool, _, cx| if !*over { this.pointer = None; crate::info::canvas(cx, ""); crate::info::pointer(cx, ""); }))
                    // Audio files from the Finder: onto the track under the drop, or new tracks (timeline_import.rs).
                    // A card from the device chain or a plug-in from the browser onto a track header (timeline_inserts.rs).
                    .on_drag_move::<crate::panels::devices::FxDrag>(cx.listener(|this, ev: &gpui::DragMoveEvent<crate::panels::devices::FxDrag>, _, cx| this.card_over(ev.event.position, ev.bounds.contains(&ev.event.position), cx)))
                    .on_drag_move::<crate::panels::devices::PluginDrag>(cx.listener(|this, ev: &gpui::DragMoveEvent<crate::panels::devices::PluginDrag>, _, cx| this.card_over(ev.event.position, ev.bounds.contains(&ev.event.position), cx)))
                    .on_drop(cx.listener(|this, d: &crate::panels::devices::FxDrag, window, cx| { let (at, alt) = (window.mouse_position(), window.modifiers().alt); this.card_dropped(d, at, alt, cx) }))
                    .on_drop(cx.listener(|this, d: &crate::panels::devices::PluginDrag, window, cx| { let at = window.mouse_position(); this.plugin_dropped(d, at, cx) }))
                    // A My Library file from the browser: onto the track under the drop at its grid line.
                    .on_drag_move::<crate::panels::browser::FileDrag>(cx.listener(|this, ev: &gpui::DragMoveEvent<crate::panels::browser::FileDrag>, _, cx| this.file_over(ev, cx)))
                    .on_drop(cx.listener(|this, d: &crate::panels::browser::FileDrag, window, cx| {
                        this.drop_browser_file(d, window.mouse_position(), cx);
                        window.focus(&this.focus, cx);
                    }))
                    .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                        let at = window.mouse_position();
                        this.drop_on_arrangement(paths.paths().to_vec(), at, cx);
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }))
                    // GPUI runs an element's later listeners first, so this one, set before the press below, runs after
                    // it: a drag that started there shows its own cursor at once.
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        // A header box pressed shows Pressed until the button comes up (states audit 2a).
                        crate::kit::hot::down(ev.position);
                        cx.notify();
                        let (ox, oy, _, _) = this.area.get();
                        this.update_cursor(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, &ev.modifiers, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                            this.tb.edit = None; // a toolbar display being typed closes when the timeline is clicked
                            this.head_picked = false; // a header's body sets it again below
                            // A press outside a track's or clip's name field keeps the typed name and closes it, as in
                            // the Finder, so the press (and the keys after it: Cmd+Z) go to the timeline, not the field.
                            if let Some(f) = this.head_naming.as_ref().map(|n| n.field.clone()) && !f.read(cx).holds(ev.position) {
                                f.update(cx, |f, cx| f.keep_typed(cx));
                                this.head_naming = None;
                            }
                            // A section's name field the same.
                            if let Some(f) = this.naming.as_ref().map(|n| n.field.clone()) && !f.read(cx).holds(ev.position) {
                                f.update(cx, |f, cx| f.keep_typed(cx));
                                this.naming = None;
                            }
                            this.brace_picked = false; // a click anywhere but the brace lets go of it (loop_up picks it again)
                            // A click on the ruler moves the playhead (the app plays on from there while playing).
                            let (ox, oy, _, _) = this.area.get();
                            let (x, y) = (f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy);
                            this.press_on_time = x >= this.view.lanes_x();
                            if this.hand_ready(&ev.modifiers) {
                                // The hand: Space held (or Cmd+Option) and a drag grabs the view.
                                this.grab_down(x, y);
                                window.focus(&this.focus, cx);
                                return;
                            }
                            if y < RULER_H && x < header_w() && this.launcher_on && this.mix.read(cx).launcher.overriding() {
                                this.mix.update(cx, |m, cx| m.back_to_arrangement(cx)); // the corner's Back to Arrangement
                                cx.notify();
                                return;
                            }
                            if let Some(id) = this.pin_at(x, y, cx) {
                                // A comment's dot: its card opens in place.
                                this.open_pin(&id, cx);
                                window.focus(&this.focus, cx);
                                return;
                            }
                            if this.corner_down(x, y, cx) {
                                // "+ Video" asks the Finder (the shell's Import Video…); the others made their track.
                                if this.corner_at(x, y, cx) == Some(crate::inserts::Add::Video) { window.dispatch_action(Box::new(commands::AddVideo), cx); }
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if this.launch_down(x, y, cx) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            this.tempo_sel = None; // the tempo row's press picks one again; elsewhere Delete acts on what's there
                            if this.in_section_strip(x, y) {
                                // A section's pill: go there, drag it, Option-click deletes, double-click renames or adds.
                                this.section_down(x, ev.modifiers.alt, ev.click_count, window, cx);
                                // A name field just opened keeps the keys: the timeline's own focus-on-press stays out.
                                if this.naming.is_some() || this.head_naming.is_some() { window.prevent_default(); } else { window.focus(&this.focus, cx); }
                                cx.notify();
                                return;
                            }
                            if this.in_picture(y) {
                                // The picture track: its header's parts, and the filmstrip (timeline_picture_row.rs).
                                this.picture_down(x, y, ev.position, window, cx);
                                window.focus(&this.focus, cx);
                                return;
                            }
                            if this.in_tempo(x, y, cx) {
                                // Song Tempo on Main and the signature strip (timeline_tempo.rs).
                                this.tempo_down(x, y, ev.modifiers.alt, ev.click_count, window, cx);
                                if this.naming.is_some() { window.prevent_default(); } else { window.focus(&this.focus, cx); }
                                cx.notify();
                                return;
                            }
                            if this.in_notes(y) {
                                // The section notes band (timeline_notes.rs).
                                this.notes_down(x, ev.click_count, window, cx);
                                if this.naming.is_some() { window.prevent_default(); } else { window.focus(&this.focus, cx); }
                                cx.notify();
                                return;
                            }
                            if this.in_play_strip(x, y) {
                                // The play strip: the loop brace's ends, the loop itself, a new loop, or play from here.
                                this.loop_down(x, cx);
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if (0.0..RULER_H).contains(&y) && x >= this.view.lanes_x() {
                                // The bar numbers: a click moves the playhead, a drag zooms and scrolls, a double-click fits.
                                this.ruler_down(x, y, ev.modifiers.shift, ev.click_count, cx);
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            let lm = Self::lane_mods(&ev.modifiers);
                            if this.ret_at(y).is_some() {
                                // A return's row, pinned above Main: its header; its lane holds no clips.
                                this.ret_down(x, y, ev.click_count >= 2, ev.modifiers.alt, cx);
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if this.in_main(y) {
                                // Main's block: the volume knob and inserts, then its lanes; nothing under it is a track.
                                // The lane chooser first: the rest of Main's header selects Main and would take its press.
                                let _ = x < header_w() && this.lane_call(cx, |l, e, d, lc| l.header_down(e, d, x, y, lc)) == Some(true)
                                    || this.on_main_row(y) && this.main_down(x, y, ev.click_count >= 2, ev.modifiers.alt, cx)
                                    || x >= header_w() && this.lane_call(cx, |l, e, d, lc| l.down(e, d, x, y, lm, ev.click_count, lc)) == Some(true);
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if this.height_down(x, y, ev.modifiers.alt, ev.modifiers.shift, ev.click_count >= 2, cx) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if this.take_down(x, y, ev.click_count, ev.modifiers.platform, cx) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if this.lane_sel.take().is_some() { cx.notify(); } // a press anywhere else lets a take's selection go
                            if y >= this.view.top() && x < header_w() && this.lane_call(cx, |l, e, d, lc| l.header_down(e, d, x, y, lc)) == Some(true) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if y >= this.view.top() && x >= header_w() && this.lane_call(cx, |l, e, d, lc| l.down(e, d, x, y, lm, ev.click_count, lc)) == Some(true) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if y >= this.view.top() && x < header_w() && this.inserts_down(x, y, ev.click_count >= 2, cx) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if y >= this.view.top() && x < header_w() && (this.head_press(x, y, ev.click_count >= 2, ev.modifiers.alt, ev.modifiers.platform, window, cx) || this.header_down(x, y, ev.click_count >= 2, cx) || this.header_body_down(y, ev.modifiers.platform, ev.modifiers.shift, cx)) {
                                // A double-click's name field keeps the keys (as the section strip's above).
                                if this.head_naming.is_some() { window.prevent_default(); } else { window.focus(&this.focus, cx); }
                                cx.notify();
                                return;
                            }
                            if y >= this.view.top() && x >= this.view.lanes_x() && ev.click_count == 2 && !ev.modifiers.alt && !ev.modifiers.shift && !ev.modifiers.platform && this.name_bar_double_click(x, y, window, cx) {
                                window.prevent_default(); // the name field keeps the keys
                                cx.notify();
                                return;
                            }
                            if y >= this.view.top() && x >= this.view.lanes_x() && ev.click_count >= 2 && this.midi_double_click(x, y, cx) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                                return;
                            }
                            if y >= this.view.top() && x >= this.view.lanes_x() {
                                this.mouse_down(x, y, ev.modifiers.shift, ev.modifiers.alt, !ev.modifiers.platform, editor_core::drag_modes::slip_keys(ev.modifiers.control, ev.modifiers.platform, ev.modifiers.shift, ev.modifiers.alt), cx);
                            }
                            window.focus(&this.focus, cx);
                            cx.notify();
                        }),
                    )
                    // Option (copy) and Space (the hand) change the cursor without a move.
                    .on_modifiers_changed(cx.listener(|this, ev: &gpui::ModifiersChangedEvent, _, cx| {
                        if let Some(d) = this.drag.as_mut() { d.copy = ev.modifiers.alt; } // Option copies or not, as a move would say
                        if let Some((x, y)) = this.pointer { this.update_cursor(x, y, &ev.modifiers, cx); }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                            // The menu for what is under the pointer (timeline_menu.rs), ours.
                            let (ox, oy, _, _) = this.area.get();
                            let (x, y) = (f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy);
                            this.lanes.update(cx, |l, cx| l.close_menu(cx));
                            if this.context_down(x, y, ev.position, window, cx) { window.focus(&this.focus, cx); }
                        }),
                    )
                    .on_mouse_down(MouseButton::Middle, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        // The middle button grabs the view, as Space-drag does.
                        let (ox, oy, _, _) = this.area.get();
                        this.grab_down(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy);
                        this.update_cursor(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, &ev.modifiers, cx);
                        window.focus(&this.focus, cx);
                    }))
                    .on_mouse_up(MouseButton::Middle, cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                        this.grab_up();
                        let (ox, oy, _, _) = this.area.get();
                        this.update_cursor(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, &ev.modifiers, cx);
                    }))
                    .on_mouse_up_out(MouseButton::Middle, cx.listener(|this, _: &MouseUpEvent, _, _| this.grab_up()))
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                        if this.launch_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) {
                            let (ox, oy, _, _) = this.area.get();
                            this.launch_move(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy);
                            cx.notify();
                        }
                        let (ox, oy, _, _) = this.area.get();
                        let (lx, ly, lm) = (f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, Self::lane_mods(&ev.modifiers));
                        if this.lane_call(cx, |l, e, _, _| l.moved(e, lx, ly, lm)) == Some(true) {
                            if let Some(Some(w)) = this.lane_call(cx, |l, e, _, _| l.drag_words(e)) { crate::info::drag(cx, &w); }
                            cx.notify();
                        }
                        if this.take_edit.is_some() && ev.pressed_button == Some(MouseButton::Left) {
                            this.take_edit_move(lx, ly, ev.modifiers.platform, ev.modifiers.alt);
                            cx.notify();
                        }
                        if this.lane_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) && this.take_move(lx) {
                            cx.notify();
                        }
                        if this.range_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) {
                            this.range_move(lx, ly, cx);
                            cx.notify();
                        }
                        if this.tb.nav.grab.is_some() && ev.pressed_button.is_some() { let (_, _, _, ch) = this.area.get(); this.grab_move(lx, ly, ch, cx); return; }
                        if this.tb.nav.ruler.is_some() && ev.pressed_button == Some(MouseButton::Left) { this.ruler_move(lx, ly, cx); }
                        if this.tb.nav.head && ev.pressed_button == Some(MouseButton::Left) { this.head_move(lx, cx); }
                        if this.height_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) { this.height_move(ly, cx); }
                        if this.reorder.is_some() && ev.pressed_button == Some(MouseButton::Left) { this.reorder_move(ly, cx); }
                        if this.ins_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) { this.ins_move(lx, ly, cx); }
                        if this.loop_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) { this.loop_move(lx, cx); }
                        if this.sec_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) { this.section_move(lx, cx); }
                        if this.tempo_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) { this.tempo_move(lx, ly, ev.modifiers.shift, cx); }
                        if this.ov_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) { this.ov_move(f32::from(ev.position.x), cx); }
                        if this.drag.is_some() {
                            let (ox, oy, _, _) = this.area.get();
                            this.mouse_move(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, ev.modifiers.alt, !ev.modifiers.platform, ev.modifiers.shift);
                            cx.notify();
                        }
                        if ev.pressed_button == Some(MouseButton::Left) && this.edge_drag(cx) { this.edge_pointer(lx, ly, window, cx); }
                        this.tempo_hover_at(lx, ly, cx);
                        // A header box under the pointer changed: its hover shows (kit::hot, states audit 1a).
                        if crate::kit::hot::moved("timeline", ev.position) { cx.notify(); }
                        this.hover(lx, ly, cx);
                        this.update_cursor(lx, ly, &ev.modifiers, cx);
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, ev: &MouseUpEvent, window, cx| {
                        crate::kit::hot::up();
                        cx.notify();
                        this.ruler_up(cx);
                        this.grab_up();
                        this.ins_up(ev.modifiers.alt, cx);
                        this.loop_up(cx);
                        this.section_up(cx);
                        this.tempo_up(cx);
                        this.ov_up(cx);
                        this.launch_up(cx);
                        this.take_up();
                        this.take_edit_up(cx);
                        this.height_up();
                        this.reorder_up(cx);
                        this.lane_call(cx, |l, e, d, lc| l.up(e, d, lc));
                        this.knob_up(window, cx);
                        this.mouse_up(cx);
                        let (ox, oy, _, _) = this.area.get();
                        this.update_cursor(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, &ev.modifiers, cx);
                        cx.notify();
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, window, cx| {
                        crate::kit::hot::up();
                        cx.notify();
                        this.ruler_up(cx);
                        this.grab_up();
                        this.ins_drag = None; // let go outside: nothing moves
                        this.ins_over = None;
                        this.loop_up(cx);
                        this.section_up(cx);
                        this.tempo_up(cx);
                        this.ov_up(cx);
                        this.launch_up(cx);
                        this.take_up();
                        this.take_edit_up(cx);
                        this.height_up();
                        this.reorder_up(cx);
                        this.lane_call(cx, |l, e, d, lc| l.up(e, d, lc));
                        this.knob_up(window, cx);
                        this.mouse_up(cx);
                        cx.notify();
                    }))
                    .on_pinch(cx.listener(|this, ev: &gpui::PinchEvent, _, cx| {
                        // A trackpad pinch zooms at the pointer, as Cmd+scroll does.
                        let (ox, _, _, ch) = this.area.get();
                        this.zoom_at_pointer(f32::from(ev.position.x) - ox, editor_core::keynav::pinch_zoom(ev.delta));
                        this.clamp(ch);
                        cx.notify();
                    }))
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                        let (ox, _, _, ch) = this.area.get();
                        let d = match ev.delta {
                            ScrollDelta::Pixels(p) => p,
                            ScrollDelta::Lines(l) => point(px(l.x * 40.0), px(l.y * 40.0)),
                        };
                        let (dx, dy) = (f32::from(d.x), f32::from(d.y));
                        // Values never change on the wheel (Leo 2026-12-04): over a volume or pan box it scrolls as anywhere.
                        if ev.modifiers.alt && ev.modifiers.shift {
                            // Option+Shift+wheel: the waveforms taller or shorter (Pro Tools' waveform zoom).
                            this.wave_zoom_by(crate::navgrab::wave_wheel(if dy != 0.0 { dy } else { dx }), cx);
                            return;
                        }
                        if ev.modifiers.alt && !ev.modifiers.platform && !ev.modifiers.control && crate::commands::KeySet::saved() == crate::commands::KeySet::Live {
                            // Live's Option+wheel: the height of the track under the pointer (or the selected time's tracks).
                            let (_, oy, _, _) = this.area.get();
                            let z = match ev.delta { ScrollDelta::Lines(l) => (if l.y != 0.0 { l.y } else { l.x }) * 40.0, _ => if dy != 0.0 { dy } else { dx } };
                            this.wheel_height(f32::from(ev.position.y) - oy, z, cx);
                            return;
                        }
                        if ev.modifiers.platform || ev.modifiers.control || ev.modifiers.alt {
                            // Cmd, Control or Option (Logic) + wheel: zoom around the pointer, exp(0.01) a pixel as the
                            // old app (a mouse notch 1.28x).
                            let z = match ev.delta { ScrollDelta::Lines(l) => (if l.y != 0.0 { l.y } else { l.x }) as f64 * editor_core::keynav::ZOOM_LINE_PX, _ => (if dy != 0.0 { dy } else { dx }) as f64 };
                            this.zoom_at_pointer(f32::from(ev.position.x) - ox, editor_core::keynav::wheel_zoom(z));
                        } else if this.launcher_on && (header_w()..this.view.lanes_x()).contains(&(f32::from(ev.position.x) - ox)) && (dx.abs() > dy.abs() || ev.modifiers.shift) {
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
                    )
                    // VoiceOver's view of the painted headers: names, Mute, Solo, Record Enable, volume and pan.
                    .children(head_a11y),
            )
            // Live's time ruler at the foot of the tracks, under Main (draw::paint_time_foot).
            .child(canvas(|_, _, _| (), move |bounds, _, window, cx| draw::paint_time_foot(foot.0.as_ref(), foot.1, view, bounds, window, cx)).w_full().h(px(theme::H_CTL_XS)).flex_none())
            .children(strip_panel)
            .children(toast)
            .children(pin_card)
            .children(lane_menu)
            .children(picture_win)
            .children(ctx_menu)
            .children(self.naming_element())
            .children(self.head_naming_element())
            .children(self.box_typing_element(cx))
            .children(self.box_pick_element(cx))
            .children(self.file_drop_element())
            .children(self.knob_follow(cx))
            .children(self.edge_watch(cx))
    }
}

impl Timeline {
    /// While a volume or pan box is held, the pointer anywhere in the window drags it, as a held knob does in Pro Tools
    /// and Live: the timeline's own move listener sees only moves over it, and a drag that went over something else
    /// (or something drawn over it) kept no move, so the release counted as a click and opened the box for typing
    /// (monkey 2026-12-04).
    fn knob_follow(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        self.knob.as_ref()?;
        let me = cx.entity().downgrade();
        Some(canvas(|_, _, _| (), move |_, _, window, _| {
            let m = me.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture || ev.pressed_button != Some(MouseButton::Left) { return; }
                m.update(cx, |t, cx| {
                    let (ox, oy, _, _) = t.area.get();
                    t.knob_move(f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy, ev.modifiers.shift, cx);
                    cx.notify();
                }).ok();
            });
        }).absolute().size_0().into_any_element())
    }
}

/// The picture's cut marks in beats of the timeline.
pub(super) fn cut_beats(song: &project::types::Song) -> Vec<f64> {
    pm::cut_secs(song).into_iter().map(|t| pm::beat_of_secs(song, t)).collect()
}


/// The project's song as of the last write, for the checks that read it.
fn doc_song(t: &Timeline, cx: &gpui::App) -> Option<std::rc::Rc<project::Song>> { t.doc.as_ref().map(|d| d.read(cx).song.clone()) }

/// The picture's frames a second (meta `videoRate` [fps, drop]), 30 when it has none.
fn rate_fps(p: &project::types::Picture) -> f64 {
    p.rate.as_ref().and_then(|v| v.get(0)).and_then(|v| v.as_f64()).filter(|f| *f > 0.0).unwrap_or(30.0)
}

/// A hash of the code picture's text (0 for a video file): what `picture_code` keeps.
fn code_hash(song: &project::Song) -> u64 {
    use std::hash::{Hash, Hasher};
    let p = &song.picture;
    let Some(v) = p.video.as_ref().filter(|v| v.get("code").is_some()) else { return 0 };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.code_text.get(v["id"].as_str().unwrap_or("")).hash(&mut h);
    h.finish().max(1)
}

/// The last part of a project-given name, so a path built from it stays inside the folder it's joined to.
fn plain_name(n: &str) -> String {
    let n = n.rsplit(['/', '\\']).next().unwrap_or("");
    if n.is_empty() || n == ".." || n == "." { "picture".into() } else { n.into() }
}
