//! What the panels and the timeline read and change. `Doc` is the open project: its `EditDoc` (the `Editor` with
//! writes and undo by name, the file it saves to) and the `Song` read after each write, plus the person's own view state (selected track, hidden tracks). `Library` is what the
//! computer and the Togeda app offer: Mac projects in ~/Music/Togeda, the app's plug-ins. The root view
//! owns one of each as a GPUI entity and feeds `Library` from the app link; panels observe them.
use applink::msg::PluginDesc;
use gpui::{Context, EventEmitter};
use crate::edit::EditDoc;
use project::edit::agent_edits::AgentEdit;
use project::edit::Editor;
use project::types::LocalVersion;
use project::Song;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum DocEvent {
    /// The song changed (a write here, an undo, or edits brought in).
    Changed,
    /// A held drag or key let go with edits the hidden copy doesn't have yet (rec 9): it is written now, once.
    LetGo,
    /// The selected track changed.
    Selected(Option<String>),
    /// The selected clips changed (`Doc::selected_clips`).
    ClipsSelected,
    /// Plug-in cards picked in Track View (with the keyboard) or plug-ins copied: Edit › Copy and Paste follow (#930).
    PluginsPicked,
    /// A panel asks the timeline to show a place (a section, a comment's bars), in ticks.
    Show { tick: f64 },
    /// A place under an agent's message (issue #900): these bars (ticks) selected on that track, and shown.
    ShowBars { s: f64, e: f64, track: String },
    /// A section clicked in the browser's Sections: the playhead goes there and the view shows it (Browser.tsx "go").
    Go { tick: f64 },
    /// A click on the piano roll's empty grid (`insert`: the insert line goes there on that track) or a box drawn in
    /// it: Play while stopped starts at `tick`, as after a click on the tracks (#893).
    PlayFrom { tick: f64, insert: Option<String> },
    /// A track clicked in the browser's Tracks: the timeline scrolls to it (Browser.tsx showTrack).
    RevealTrack(String),
    /// Tracks were hidden or shown for this person (the Tracks list's tickboxes, `Doc::hide_tracks`): rows again;
    /// `open` names closed groups to open so the tracks kept in them show (Show Only).
    Hidden { open: Vec<String> },
    /// A pinned message in the Chat (or Next Comment) asks the timeline to open that comment's card on its pin.
    OpenPin(String),
    /// A menu's Add Comment… or Ask Agent…: the Chat's box takes the keyboard for `Doc::draft`.
    Compose,
    /// A header's chat button or Show Chat for …: the Chat opens, narrowed to `Doc::narrow`; `again`: it was
    /// already narrowed there, so a second click on the same button closes it (a button that opens a panel toggles it).
    ShowChat { again: bool },
    /// Bring Back Tracks… on this version (its menu, the Preview banner): the shell shows the tracks to pick.
    BringBack(String),
    /// The Chat's New Comment pop-up picked a place; the timeline knows the selection and the playhead.
    NewComment(editor_core::chat::Where),
    /// Listen on an agent's card: loop these bars (ticks) and play.
    Listen { s: f64, e: f64 },
    /// The Clip View's Version row: Edit Settings… (`edit`) or Delete Version on version `k` of a clip; the timeline
    /// renders the versions again through the app.
    Version { clip: String, k: usize, edit: bool },
    /// Update Kit on a kit card: the timeline prints the kit's source tracks again through the app.
    UpdateKit(String),
    /// A header's "+" under its inserts (or Swap… in an insert's menu): the browser shows its Plug-ins for the selected
    /// track, to add at the end or to swap that slot (`swap`); `at` is where the press was (no pop-up opens there).
    PickPlugin { swap: Option<String>, at: Option<(f32, f32)> },
    /// A plug-in from the browser dropped on a track header: the selected track gets it at `index` of its chain, with
    /// `sound` loaded once it plays when it came from inside a plug-in's row (Library, Its Presets).
    AddPlugin { id: String, index: usize, sound: Option<editor_core::surf::Item> },
    /// A plug-in from the browser dropped under the last track (Live): a new track gets it, MIDI for an instrument.
    AddPluginOnNewTrack { id: String },
    /// Show in Track View (an insert's menu): the detail view shows the selected track's devices.
    TrackView,
    /// The Clip View's Warp turned on for a clip with no tempo of its own (`auto` false), or its Auto-Warp (true):
    /// the timeline reads the audio or its beats through the app (timeline_warp.rs).
    Warp { clip: String, auto: bool },
    /// The next `n` Warp events are one press (several clips): the doc's Undo step is held open until they are done.
    WarpBatch(usize),
}

/// A comment being written on one place (a menu's Add Comment… or Ask Agent…; the page's `collab.commentOn`): its
/// anchor as the comments doc keeps it, the place in words for the box, and whether it goes to the agent.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub anchor: serde_json::Value, pub place: String, pub ask: bool,
}

/// What a drag carries between the Arrangement and Session View.
#[derive(Clone, Debug, PartialEq)]
pub enum Carry { Arrangement(Vec<String>), Session(String) }

pub struct Doc {
    /// The project being edited: its `Editor` (one undo history for the timeline and every panel), file and versions.
    pub edit: EditDoc,
    /// The song as of the last write, read once per change.
    pub song: Rc<Song>,
    /// The account or local name writes go out as.
    pub user: String,
    pub selected_track: Option<String>,
    /// The picture track is the picked track (Leo 2026-12-05, "do recs" D2): its header lit, Track View shows it.
    pub picture_picked: bool,
    /// The plug-in picked in the Device View (track, slot key): the one a controller's knobs show.
    pub device_pick: Option<(String, String)>,
    /// Plug-ins copied (Cmd+C on picked cards, Copy Plug-in; #930), as they were then; Paste makes new slots of them.
    pub fx_copy: Option<editor_core::fx_copy::FxCopy>,
    /// Plug-in cards picked in Track View while it has the keyboard (Edit › Copy copies them, not clips).
    pub fx_picked: usize,
    /// Where a plug-in picked in the browser goes while a "+" or Swap… waits (the track header marks it).
    pub plugin_place: Option<super::devices::Placing>,
    /// The clips this person selected on the timeline: one selection for the timeline and every panel.
    pub selected_clips: crate::edit::Selection,
    /// The Session View clip this person selected (Live: in Session View the Detail View shows it): a MIDI slot clip
    /// opens in the piano roll. Apart from `selected_clips`, so timeline edits never take a slot clip.
    pub slot_clip: Option<String>,
    /// More than one selected track (Cmd- or Shift-click on headers or column heads; the page's `st.trackSel`): empty
    /// when one or none is. Edits that go to every selected track read `selected_tracks()`.
    pub track_sel: Vec<String>,
    /// Tracks this person hid (the Tracks list), never shared.
    pub hidden: BTreeSet<String>,
    /// Collaborators' edits read in so far (a tab behind shows a dot once this grows: web tabBar `changed`).
    pub remote_edits: u64,
    /// Agent edits reverted in this window (their Chat message says Reverted); per session.
    pub reverted_edits: BTreeSet<String>,
    /// The agent edit this person hears the project without (Before), for them only: the engine gets that
    /// project, the doc, the file and everyone else stay as they are.
    pub hear_before: Option<String>,
    /// The version this person is previewing (Versions › Preview): the timeline draws it and the engine plays it,
    /// read-only; the doc, the file and everyone else stay as they are. Back or Restore ends it.
    pub preview: Option<editor_core::versions::Preview>,
    /// Render with Plug-in's open panel: the clip through the picked plug-in, on a track only this window hears.
    pub proc_preview: Option<editor_core::process::Preview>,
    /// The name of the last step written, undone or redone (the timeline's status line).
    pub last_step: Option<String>,
    /// Selected time (ranges.rs): the timeline draws it, the info bar types it, the menus act on it.
    pub range: Option<crate::ranges::TimeRange>,
    /// Where a click left the insert line: Paste, Split and Play start there.
    pub insert: Option<crate::ranges::Insert>,
    /// The comment being written on a place, if any (sent from the Chat's box).
    pub draft: Option<Draft>,
    /// When this person last read each comment (the New line, the unread count, Mark All Read); kept per project.
    pub reads: editor_core::chat::Reads,
    /// The project's reviews as the api last gave them (reviewers' comments come back into the Chat; side.rs).
    pub review_data: Vec<sync::api::TeamReview>,
    /// Pick a Spot (the C key): the timeline's next click or drag becomes the comment's place.
    pub pick_spot: bool,
    /// Clips carried from one view to the other in a drag (Live: Tab while dragging), let go in the other view.
    pub carry: Option<Carry>,
    /// Ask Agent runs, edits' places and what plays held back (agent_state.rs).
    pub agent: super::agent_state::AgentState,
    /// Versions' mixes and Download Originals (online.rs).
    pub online: crate::online::OnlineState,
    /// The room says this person may only comment (a commenter or viewer on an online project): edits are refused.
    pub read_only: bool,
    /// The Chat narrowed to one track or the picture (key: the track's id or `chat::PICTURE`, and its name); this
    /// person's view only, nothing stored (Leo 2026-12-02, recs 1, 6, 7, 8 of the agent chat page).
    pub narrow: Option<(String, String)>,
    /// Each track's (and the picture's) message count and whether one is new, kept until the comments, the song or
    /// the reads change, so the headers read it every frame without reading the comments again.
    chats: std::cell::RefCell<Option<(ChatStamp, Rc<std::collections::HashMap<String, (usize, bool)>>)>>,
    /// The Chat's threads (the project's and the reviewers'), kept until the comments doc or the reviews change: the
    /// info bar, the headers and the Chat read them on every frame (a pointer move redraws the info bar), and reading
    /// the comments doc is ~10 ms with a few hundred comments.
    threads: std::cell::RefCell<Option<(ThreadStamp, Rc<Vec<project::types::Thread>>, Rc<Vec<project::types::Thread>>)>>,
    /// The unread count, kept until the threads or the reads change.
    unread: std::cell::Cell<Option<(ThreadStamp, u64, usize)>>,
}

/// What the Chat's threads were read from: the comments doc (its size, and which doc), the reviews.
type ThreadStamp = (usize, usize, usize, usize);

/// What the chat counts were read from: the comments doc's size, the song, the reads.
type ChatStamp = (usize, usize, u64, usize, usize);

/// What a refused edit says (the old page's "View only", with what the person can do).
pub const VIEW_ONLY: &str = "View only: you can comment on this project";

impl EventEmitter<DocEvent> for Doc {}

/// A knob's or fader's keys: an arrow held down is one Undo step until it comes up (UI SDK's slider commits on key
/// release), not one per repeat. Wrap the element whose `on_key_down` steps it.
pub fn held_steps<E: gpui::InteractiveElement>(el: E, doc: Option<gpui::WeakEntity<Doc>>) -> E {
    let Some(doc) = doc else { return el };
    let up = doc.clone();
    // Any other key lets go too (an up missed while the focus moved), and only a nudge key's own up ends the hold,
    // whatever modifiers changed meanwhile (Shift let go while Up stays down is still one step).
    el.capture_key_down(move |ev: &gpui::KeyDownEvent, _, cx| {
        let held = crate::kit::access::nudge(ev).is_some();
        doc.update(cx, |d, cx| if held { d.hold_keys() } else { d.let_go(cx) }).ok();
    })
    .on_key_up(move |ev: &gpui::KeyUpEvent, _, cx| {
        if matches!(ev.keystroke.key.as_str(), "up" | "down" | "left" | "right" | "home" | "end" | "pageup" | "pagedown") { up.update(cx, |d, cx| d.let_go(cx)).ok(); }
    })
}

impl Doc {
    /// An arrow held on a knob or fader: its writes are one Undo step until `let_go` (see `held_steps`).
    /// A number field that writes what it is dragged to into this project: a Submit a step, one Undo step a drag
    /// (values drag as in Live, Leo 2026-12-05).
    pub fn drag_writes(doc: &gpui::Entity<Doc>, t: &mut crate::kit::TextField) {
        let d = doc.downgrade();
        t.drag_submits = true;
        t.on_hold = Some(std::rc::Rc::new({ let d = d.clone(); move |held, cx| { d.update(cx, |d, cx| if held { d.hold_keys() } else { d.let_go(cx) }).ok(); } }));
        t.on_cancel = Some(std::rc::Rc::new(move |cx| { d.update(cx, |d, cx| { d.cancel_held(cx); }).ok(); }));
    }
    pub fn hold_keys(&mut self) { if self.preview.is_none() && !self.read_only { self.edit.ed.hold(); } }
    /// A held drag or key let go: its Undo step closes, and the hidden copy its steps didn't write is written once
    /// (rec 9, Leo 2026-12-05: a write a step cost 20 ms behind the window for nothing a let-go wouldn't keep).
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        let held = self.edit.ed.undo.holding();
        self.edit.ed.release();
        if held && self.edit.dirty { cx.emit(DocEvent::LetGo); }
    }
    /// A step of a held tempo drag, shown and heard before it is written (rec 7, Leo 2026-12-05): the song as read,
    /// with only its tempo at `at` set to `bpm` (as `Editor::set_tempo` would: the change in force there, else the
    /// project's tempo). Nothing is written and nothing saved; the let-go writes the value once (one Undo step) and
    /// `changed` reads the song back. False when a tempo change would move more than the map (Time tracks, spotted
    /// clips…), or a version is shown: the caller writes each step as before.
    pub fn preview_tempo(&mut self, bpm: f64, at: f64, cx: &mut Context<Self>) -> bool {
        if self.preview.is_some() || self.read_only || project::edit::moves_with_tempo(&self.song) { return false; }
        let Some(m) = self.song.tempo.clone() else { return false };
        let next = bpm.clamp(project::tempo::MIN_BPM, project::tempo::MAX_BPM);
        let mut s = (*self.song).clone();
        let mut pts = m.points.clone();
        match pts.iter_mut().filter(|x| x.tick <= at).last() {
            Some(p) => {
                // Stored with hundredths (`edit_tempo`).
                p.bpm = project::util::js_round(next * 100.0) / 100.0;
                for q in s.tempo_points.iter_mut().filter(|q| q.id == p.id) { q.bpm = p.bpm; }
            }
            None => s.bpm = next,
        }
        s.tempo = Some(project::tempo::TempoMap::new(s.bpm, &pts, m.rate, m.sig0, &m.sigs));
        self.song = Rc::new(s);
        cx.emit(DocEvent::Changed);
        cx.notify();
        true
    }
    /// Esc mid-drag (or the window let go of): the drag's held step closes and, if it wrote anything, is undone, out
    /// of Redo's reach. True when something was taken back.
    pub fn cancel_held(&mut self, cx: &mut Context<Self>) -> bool {
        if self.edit.ed.release_dropped().is_none() { return false; }
        self.edit.dirty = true;
        self.changed(cx);
        true
    }
    pub fn new(edit: EditDoc, user: String) -> Doc {
        let song = edit.song();
        let reads = editor_core::chat::Reads::load(&Self::reads_key(&edit));
        // What the old window kept for this project in it (MIDI mappings, Ask Agent sessions) comes over once.
        let threads: Vec<String> = edit.ed.threads().into_iter().map(|t| t.id).collect();
        editor_core::migrate::run_after_open(&edit.path, &edit.ed.doc, &threads);
        // Hidden tracks came from the browser's Tracks list, which is gone (Leo 2026-12-02): nothing could show them
        // again, so a project that kept some opens with every track and forgets them.
        let hidden = BTreeSet::new();
        if !editor_core::track_layout::hidden_of(edit.project_id(), &edit.path).is_empty() {
            editor_core::track_layout::keep_hidden(edit.project_id(), &edit.path, &hidden);
        }
        let selected_track = song.tracks.first().map(|t| t.id.clone());
        Doc { edit, song, reads, review_data: vec![], pick_spot: false, carry: None, user, selected_track, picture_picked: false, device_pick: None, fx_copy: None, fx_picked: 0, plugin_place: None, selected_clips: Default::default(), slot_clip: None, track_sel: vec![], hidden, remote_edits: 0, reverted_edits: BTreeSet::new(), hear_before: None, preview: None, proc_preview: None, last_step: None, range: None, insert: None, draft: None, agent: Default::default(), online: Default::default(), read_only: false, narrow: None, chats: Default::default(), threads: Default::default(), unread: Default::default() }
    }
    /// Opens a project folder or a .togeda.
    pub fn open(path: &Path, user: &str) -> anyhow::Result<Doc> {
        let file = crate::session::find_togeda(path)?;
        Ok(Doc::new(EditDoc::open(&file, user)?, user.to_string()))
    }
    /// Each track's (and the picture's) messages and whether one is new to this person (the headers' chat buttons).
    pub fn chat_counts(&self) -> Rc<std::collections::HashMap<String, (usize, bool)>> {
        let stamp = (self.edit.ed.comments_stamp(), Rc::as_ptr(&self.song) as usize, self.reads.all.to_bits(), self.reads.threads.len(), self.review_data.len());
        if let Some((s, c)) = self.chats.borrow().as_ref() && *s == stamp { return c.clone(); }
        let c = Rc::new(editor_core::chat::chat_counts(&self.song, &self.threads_kept(), &self.reads, &self.user));
        *self.chats.borrow_mut() = Some((stamp, c.clone()));
        c
    }
    /// The Chat narrowed to a track or the picture (a header's chat button, Show Chat for …): the Chat opens on it.
    pub fn show_chat_for(&mut self, key: String, name: String, cx: &mut Context<Self>) {
        let again = self.narrow.as_ref().is_some_and(|n| n.0 == key);
        self.narrow = Some((key, name));
        cx.emit(DocEvent::ShowChat { again });
        cx.notify();
    }
    fn reads_key(edit: &EditDoc) -> String { edit.project_id().map_or_else(|| edit.name.clone(), str::to_string) }
    /// Comments with something new for this person.
    pub fn unread(&self) -> usize {
        let (stamp, reads) = (self.thread_stamp(), self.reads_stamp());
        if let Some((s, r, n)) = self.unread.get() && s == stamp && r == reads { return n; }
        let n = editor_core::chat::unread_count(&self.threads_kept(), &self.reads, &self.user);
        self.unread.set(Some((stamp, reads, n)));
        n
    }
    /// What the Chat lists: the project's comments and the reviewers' that came back (reviewback.rs).
    pub fn chat_threads(&self) -> Vec<project::types::Thread> { self.threads_kept().as_ref().clone() }
    /// The same, shared: read again only when the comments doc or the reviews changed.
    pub fn threads_kept(&self) -> Rc<Vec<project::types::Thread>> { self.kept_threads().1 }
    /// The project's own comment threads (no reviewers'), shared and kept the same way.
    pub fn own_threads(&self) -> Rc<Vec<project::types::Thread>> { self.kept_threads().0 }
    fn kept_threads(&self) -> (Rc<Vec<project::types::Thread>>, Rc<Vec<project::types::Thread>>) {
        let stamp = self.thread_stamp();
        if let Some((s, own, all)) = self.threads.borrow().as_ref() && *s == stamp { return (own.clone(), all.clone()); }
        let own = Rc::new(self.edit.ed.threads());
        let all = if self.review_data.is_empty() { own.clone() } else {
            Rc::new(editor_core::reviewback::merged(own.as_ref().clone(), editor_core::reviewback::threads(&self.song, &self.review_data)))
        };
        *self.threads.borrow_mut() = Some((stamp, own.clone(), all.clone()));
        (own, all)
    }
    fn thread_stamp(&self) -> ThreadStamp {
        let doc = self.edit.ed.comments.as_ref().map_or(0, |c| c as *const _ as usize);
        // The reviewers' threads name the song's sections: a new song reads them again.
        let song = if self.review_data.is_empty() { 0 } else { Rc::as_ptr(&self.song) as usize };
        (self.edit.ed.comments_stamp(), doc, self.review_data.as_ptr() as usize ^ self.review_data.len(), song)
    }
    /// The reads as one number: Mark All Read or a thread read changes it.
    fn reads_stamp(&self) -> u64 {
        self.reads.threads.iter().fold(self.reads.all.to_bits() ^ self.reads.threads.len() as u64, |h, (k, v)| {
            h.rotate_left(7) ^ v.to_bits() ^ k.len() as u64
        })
    }
    /// Everything so far is read (the Chat opened, or Mark All Read).
    /// What the Chat shows is read: everything, or narrowed to a track or the picture only that one's threads.
    pub fn mark_shown_read(&mut self) {
        let now = crate::panels::now_ms();
        match &self.narrow {
            None => self.reads.mark_all(now),
            Some((key, _)) => {
                let ids: Vec<String> = self.threads_kept().iter()
                    .filter(|t| editor_core::chat::chat_key(&self.song, &t.anchor).as_deref() == Some(key.as_str())).map(|t| t.id.clone()).collect();
                self.reads.mark(&ids, now);
            }
        }
        self.reads.save(&Self::reads_key(&self.edit));
    }
    pub fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        self.reads.mark_all(crate::panels::now_ms());
        self.reads.save(&Self::reads_key(&self.edit));
        cx.notify();
    }
    pub fn editor(&self) -> &Editor { &self.edit.ed }
    pub fn path(&self) -> &Path { &self.edit.path }
    /// The project's name (the file's, as the Projects list shows it).
    pub fn name(&self) -> &str { &self.edit.name }
    /// The project's versions, newest last, without deleted ones.
    pub fn versions(&self) -> impl DoubleEndedIterator<Item = &LocalVersion> { self.edit.versions.iter().filter(|v| !v.deleted) }
    /// Runs one named undo step and tells everyone the song changed.
    pub fn write<R>(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Editor) -> R) -> R {
        // A version is shown read-only: a key's edit lands on a throwaway copy of it, never on the project.
        if self.preview.is_some() || self.read_only {
            let mut scratch = Editor::new(self.edit.ed.doc.fork(), None, "preview", project::edit::Env::real());
            return f(&mut scratch);
        }
        let r = self.edit.ed.tx(name, f);
        self.edit.dirty = true;
        self.last_step = Some(name.to_string());
        editor_core::trace::log("edit", name); // the feedback trace keeps each named step
        self.changed(cx);
        r
    }
    /// Writes through the `EditDoc` (the timeline's edits: moves, trims, splits), then tells everyone.
    pub fn with_edit<R>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut EditDoc) -> R) -> R {
        let r = f(&mut self.edit);
        if self.edit.dirty { self.changed(cx); }
        r
    }
    /// Cmd+Z: undoes your last step; returns its name. The status line says when a newer change (an agent's) stayed.
    pub fn undo(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if self.read_only { return None; }
        let u = self.edit.undo_done()?;
        self.bring_back_selection(&u.sel, cx);
        self.last_step = Some(editor_core::edit::undo_line(false, &u));
        editor_core::trace::log("undo", u.name.as_str());
        self.changed(cx);
        Some(u.name)
    }
    pub fn redo(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if self.read_only { return None; }
        let u = self.edit.redo_done()?;
        self.bring_back_selection(&u.sel, cx);
        self.last_step = Some(editor_core::edit::undo_line(true, &u));
        editor_core::trace::log("redo", u.name.as_str());
        self.changed(cx);
        Some(u.name)
    }
    /// Notes typed: the project's shared text takes the change as one splice (Undo skips it); everyone's panels follow.
    pub fn write_notes(&mut self, next: &str, cx: &mut Context<Self>) {
        if self.preview.is_some() || self.read_only { return; }
        if editor_core::notes::write(&mut self.edit.ed, next) {
            self.edit.dirty = true;
            self.changed(cx);
        }
    }
    /// The relay brought in edits: re-read and save them to the file too.
    pub fn edit_remote_changed(&mut self) {
        self.remote_edits += 1;
        self.edit.ed.remote_changed();
        // Two people filled one Session slot at once: my clip that lost it moves to the next free slot (CD-35).
        if !self.read_only && self.preview.is_none() { self.edit.ed.settle_slots(); }
        self.edit.dirty = true;
    }
    /// Agents' edits still open (not kept, not reverted), newest first.
    pub fn open_agent_edits(&self) -> Vec<AgentEdit> {
        if !self.agent.on { return vec![]; }
        self.edit.agent_edits().into_iter().filter(|e| !self.reverted_edits.contains(&e.id)).collect()
    }
    /// The project without the agent's run named by `hear_before`: a fork of the doc with that run taken back.
    /// None when nothing is being compared (or the run is gone).
    pub fn heard_without(&self) -> Option<(Rc<Song>, project::Project)> {
        let id = self.hear_before.as_ref()?;
        // A card of several runs (one ask) lists their ids with commas: the project without all of them.
        let mut es: Vec<AgentEdit> = self.edit.agent_edits().into_iter().filter(|e| id.split(',').any(|i| i == e.id)).collect();
        if es.is_empty() { return None; }
        es.sort_by(|a, b| b.order.cmp(&a.order));
        let mut ed = Editor::new(self.edit.ed.doc.fork(), None, "before", project::edit::Env::real());
        for e in &es { ed.revert_agent_edit(e).ok()?; }
        ed.doc.commit();
        let song = ed.song();
        let mut tl = song.timeline();
        tl.name = self.edit.name.clone();
        Some((song, tl))
    }
    /// What the engine plays: the project, or the project without the run being compared.
    pub fn heard(&self) -> (Rc<Song>, project::Project) {
        if let Some(p) = &self.preview { return (p.song.clone(), p.tl.clone()); }
        if let Some(h) = self.heard_without() { return h; }
        // Render with Plug-in's preview track (heard here only).
        if let Some(p) = &self.proc_preview {
            let base = self.apply_held(&self.song).unwrap_or_else(|| self.song.clone());
            if let Some(song) = editor_core::process::preview_song(&base, p) {
                let song = Rc::new(song);
                let mut tl = song.timeline();
                tl.name = self.edit.name.clone();
                return (song, tl);
            }
        }
        // New tracks and plug-ins play held back while their agent is still at work (for this person only).
        if let Some(song) = self.apply_held(&self.song) {
            let mut tl = song.timeline();
            tl.name = self.edit.name.clone();
            return (song, tl);
        }
        (self.song.clone(), self.edit.timeline())
    }
    /// What the timeline draws: the version being previewed, else the project.
    pub fn shown(&self) -> (Rc<Song>, project::Project) {
        match &self.preview { Some(p) => (p.song.clone(), p.tl.clone()), None => (self.song.clone(), self.edit.timeline()) }
    }
    /// Before / After on an agent's card: hear the project without it, or with it again.
    pub fn hear(&mut self, id: &str, before: bool, cx: &mut Context<Self>) {
        self.hear_before = before.then(|| id.to_string());
        self.last_step = Some(if before { "Hearing the project before the edit".into() } else { "Hearing the project with the edit".into() });
        self.changed(cx);
    }
    /// Revert: takes the agent's run back as one undo step; a value changed since stays.
    pub fn revert_edit(&mut self, id: &str, cx: &mut Context<Self>) -> Option<String> {
        let e = self.edit.agent_edits().into_iter().find(|e| e.id == id)?;
        let r = self.edit.ed.tx(&format!("Revert {}: {}", e.by, e.what), |ed| ed.revert_agent_edit(&e));
        self.edit.dirty = true;
        if r.is_ok() { self.reverted_edits.insert(e.id.clone()); }
        let line = match r {
            Ok(r) if r.kept > 0 => format!("Reverted {}: {} · kept {} newer change{}", e.by, e.what, r.kept, if r.kept == 1 { "" } else { "s" }),
            Ok(_) => format!("Reverted {}: {}", e.by, e.what),
            Err(x) => format!("Couldn't revert: {x}"),
        };
        self.last_step = Some(line.clone());
        self.changed(cx);
        Some(line)
    }
    /// Edits not yet in the hidden copy of unsaved edits (it is written after every edit).
    pub fn dirty(&self) -> bool { self.edit.dirty || self.edit.behind }
    /// Edits since the last Save: the window's edited dot and the save question (explicit save, Leo 2026-12-03).
    pub fn unsaved(&self) -> bool { self.edit.unsaved() }
    /// An agent saved the file: merge what it holds into the open song and tell everyone.
    pub fn bring_in(&mut self, cx: &mut Context<Self>) -> anyhow::Result<bool> {
        let before = self.edit.ed.doc.oplog_vv();
        let r = self.edit.bring_in()?;
        self.brought_in(r, before, cx);
        Ok(r)
    }
    /// The same for a file revision already read (an agent's edit that waited for its bar).
    pub fn bring_in_parts(&mut self, parts: &project::Parts, cx: &mut Context<Self>) -> anyhow::Result<bool> {
        let before = self.edit.ed.doc.oplog_vv();
        let r = self.edit.bring_in_parts(parts)?;
        self.brought_in(r, before, cx);
        Ok(r)
    }
    fn brought_in(&mut self, r: bool, before: loro::VersionVector, cx: &mut Context<Self>) {
        if !r { return; }
        self.last_step = Some("Brought in an agent's edits".into());
        self.changed(cx);
        // An agent's run came in: agent features are in use. The runs that were here before it aren't news.
        if !self.agent.on { self.agent.on = true; self.agent_seen_before(&before); }
        self.note_agent_edits(cx);
    }
    /// Keeps a track selected after a song change (Leo picked 5a: a track is always selected, as in Live).
    fn keep_a_track(&mut self, before: &Song, cx: &mut Context<Self>) {
        let song = &self.song;
        let has = |id: &str| song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).any(|t| t.id == id);
        if self.picture_picked || self.selected_track.as_deref().is_some_and(&has) { return; }
        self.track_sel.retain(|id| has(id));
        let exists = |id: &str| song.tracks.iter().any(|t| t.id == id);
        let id = self.selected_track.as_deref()
            .and_then(|gone| before.tracks.iter().position(|t| t.id == gone))
            .and_then(|i| {
                before.tracks[..i].iter().rev()
                    .chain(before.tracks[i + 1..].iter())
                    .find(|t| exists(&t.id))
                    .map(|t| t.id.clone())
            })
            .or_else(|| song.tracks.first().map(|t| t.id.clone()));
        if self.selected_track != id {
            self.selected_track = id.clone();
            cx.emit(DocEvent::Selected(id));
            cx.notify();
        }
    }
    pub fn changed(&mut self, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.song, self.edit.song()); // the old song, kept for a gone track's place
        self.keep_a_track(&before, cx);
        cx.emit(DocEvent::Changed);
        cx.notify();
    }
    /// Re-reads the song after writes made straight on the editor, without telling anyone (set-up and tests).
    pub fn changed_quiet(&mut self) {
        self.song = self.edit.song();
    }
    pub fn select_clips(&mut self, sel: crate::edit::Selection, cx: &mut Context<Self>) {
        if self.selected_clips.ids() != sel.ids() {
            self.selected_clips = sel;
            self.note_selection();
            cx.emit(DocEvent::ClipsSelected);
            cx.notify();
        }
    }
    /// The selection as Undo keeps it with each step (`EditDoc::set_selection`): clips and tracks.
    fn note_selection(&self) {
        self.edit.set_selection(serde_json::json!({ "clips": self.selected_clips.ids(), "track": self.selected_track, "tracks": self.track_sel }));
    }
    /// After Undo or Redo: the selection from before the step (Redo: from when it was undone), what of it still exists.
    fn bring_back_selection(&mut self, sel: &serde_json::Value, cx: &mut Context<Self>) {
        if !sel.is_object() { return; }
        let song = self.edit.song();
        let strs = |k: &str| sel.get(k).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
        let clips: Vec<String> = strs("clips").into_iter().filter(|id| song.clips.iter().any(|c| &c.id == id)).collect();
        let has_track = |id: &str| song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).any(|t| t.id == id);
        let tracks: Vec<String> = strs("tracks").into_iter().filter(|id| has_track(id)).collect();
        let track = sel.get("track").and_then(|v| v.as_str()).filter(|id| has_track(id)).map(str::to_string);
        let mut s = crate::edit::Selection::default();
        s.replace(clips);
        self.select_clips(s, cx);
        if tracks.len() > 1 { self.select_tracks(tracks, cx) } else { self.select_track(track, cx) }
    }
    /// Selected time, or none; a range has room (its end after its start) and at least one track.
    pub fn set_range(&mut self, r: Option<crate::ranges::TimeRange>, cx: &mut Context<Self>) {
        let r = r.filter(|r| r.e > r.s && !r.tracks.is_empty());
        if self.range != r { self.range = r; cx.notify(); }
    }
    /// Starts a comment on a place: the Chat's box takes it from here.
    pub fn compose(&mut self, d: Draft, cx: &mut Context<Self>) {
        self.draft = Some(d);
        cx.emit(DocEvent::Compose);
        cx.notify();
    }
    /// Render with Plug-in's preview track changes (a plug-in picked, Preview on or off, the panel closed): the engine
    /// hears it with the next send.
    pub fn set_proc_preview(&mut self, p: Option<editor_core::process::Preview>, cx: &mut Context<Self>) {
        if self.proc_preview != p { self.proc_preview = p; self.changed(cx); }
    }
    pub fn set_insert(&mut self, i: Option<crate::ranges::Insert>, cx: &mut Context<Self>) {
        if self.insert != i { self.insert = i; cx.notify(); }
    }
    pub fn select_track(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if !self.track_sel.is_empty() { self.track_sel.clear(); cx.notify(); }
        if self.picture_picked { self.picture_picked = false; cx.notify(); }
        if self.selected_track != id {
            self.selected_track = id.clone();
            self.note_selection();
            cx.emit(DocEvent::Selected(id));
            cx.notify();
        }
    }
    /// Picks the picture track (a click on its header): no track picked, Track View shows the picture.
    pub fn pick_picture(&mut self, cx: &mut Context<Self>) {
        self.select_track(None, cx);
        if !self.picture_picked { self.picture_picked = true; self.note_selection(); cx.notify(); }
    }
    /// Several tracks at once (the first is the selected one); one id is the same as `select_track`.
    pub fn select_tracks(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids.len() <= 1 { return self.select_track(ids.into_iter().next(), cx); }
        let first = ids[0].clone();
        self.track_sel = ids;
        if self.selected_track.as_deref() != Some(first.as_str()) {
            self.selected_track = Some(first.clone());
            cx.emit(DocEvent::Selected(Some(first)));
        }
        self.note_selection();
        cx.notify();
    }
    /// The Session View's selected clip (None: no slot clip selected).
    pub fn select_slot_clip(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.slot_clip != id { self.slot_clip = id; cx.notify(); }
    }
    /// Every selected track, in the order they were picked.
    pub fn selected_tracks(&self) -> Vec<String> {
        if !self.track_sel.is_empty() { self.track_sel.clone() } else { self.selected_track.iter().cloned().collect() }
    }
    /// The project's folder (Audio Files and Bounced Files live here).
    pub fn folder(&self) -> PathBuf {
        self.edit.path.parent().map(Path::to_path_buf).unwrap_or_default()
    }
}

/// A project on this Mac: its .togeda and folder.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectEntry {
    pub name: String,
    pub file: PathBuf,
    /// Modified time, ms since 1970.
    pub at: f64,
}

#[derive(Default)]
pub struct Library {
    pub projects: Vec<ProjectEntry>,
    /// This person's pins and Trash for `projects` (Pin to Top, Move to Trash).
    pub marks: editor_core::projects::Marks,
    pub plugins: Vec<PluginDesc>,
    pub scanning: bool,
    /// Is the Togeda app connected (plug-ins and playback come from it)?
    pub app: bool,
    /// My Library: the account's files, once asked for.
    pub my_library: MyLibrary,
}

/// My Library's list (web main.tsx `library`): not asked yet, on its way, here, or why not.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum MyLibrary { #[default] NotLoaded, Loading, Got(Vec<editor_core::browse::LibraryFile>), Failed(String) }

impl Library {
    /// A fresh library of this Mac's projects (the Projects list and its marks).
    pub fn with_projects() -> Library {
        Library { projects: Library::scan_all(), marks: editor_core::projects::Marks::load(), ..Default::default() }
    }
    /// Reads the projects folder and this person's marks again (after New Project, Rename, Trash...).
    pub fn reload_projects(&mut self) {
        self.projects = Library::scan_all();
        self.marks = editor_core::projects::Marks::load();
    }
    /// ~/Music/Togeda on a Mac (Music\Togeda on Windows later).
    pub fn projects_root() -> PathBuf {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join("Music").join("Togeda")
    }
    /// Every folder projects are kept in on this Mac, ~/Music/Togeda first.
    pub fn project_roots() -> Vec<PathBuf> {
        let mut roots = vec![Library::projects_root()];
        for r in project::link::song_roots() { if !roots.contains(&r) { roots.push(r); } }
        roots
    }
    /// Every place projects are kept on this Mac: ~/Music/Togeda, and the others the old window kept them in
    /// (project::link::song_roots: TOGEDA_SONGS, ~/Togeda when OneDrive synced Music), newest first.
    pub fn scan_all() -> Vec<ProjectEntry> {
        let roots = Library::project_roots();
        let mut out: Vec<ProjectEntry> = roots.iter().flat_map(|r| Library::scan_projects(r)).collect();
        out.sort_by(|a, b| b.at.partial_cmp(&a.at).unwrap_or(std::cmp::Ordering::Equal));
        out
    }
    /// Reads the projects folder: each folder with a .togeda is a project (an older project's alternatives inside
    /// it become groups when it opens). Newest first.
    pub fn scan_projects(root: &Path) -> Vec<ProjectEntry> {
        let mut out: Vec<ProjectEntry> = dirs(root).iter().filter_map(|d| entry(d)).collect();
        out.sort_by(|a, b| b.at.partial_cmp(&a.at).unwrap_or(std::cmp::Ordering::Equal));
        out
    }
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(p) else { return vec![] };
    let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir())
        // Hidden folders (.Trash) are never projects.
        .filter(|p| !p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'))).collect();
    v.sort();
    v
}

fn entry(dir: &Path) -> Option<ProjectEntry> {
    let file = crate::session::find_togeda(dir).ok()?;
    let at = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0);
    let name = dir.file_name()?.to_string_lossy().to_string();
    Some(ProjectEntry { name, file, at })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scans_projects_not_what_is_inside_them() {
        let root = tempfile::tempdir().unwrap();
        let mk = |p: &Path, n: &str| {
            std::fs::create_dir_all(p).unwrap();
            std::fs::write(p.join(format!("{n}.togeda")), b"x").unwrap();
        };
        mk(&root.path().join("Song A"), "Song A");
        mk(&root.path().join("Song A/Alternatives/Faster"), "Faster");
        mk(&root.path().join("Song B"), "Song B");
        std::fs::create_dir_all(root.path().join("Not a project")).unwrap();
        let list = Library::scan_projects(root.path());
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|p| p.name != "Faster"), "an old alternative isn't a project of its own");
    }

    #[test]
    fn the_chats_threads_are_read_once_until_a_comment_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Kept").unwrap().togeda;
        let mut d = Doc::new(EditDoc::open(&file, "anna").unwrap(), "anna".into());
        d.edit.ed.add_comment(&serde_json::json!({"k": "song"}), "first", &[], None);
        let (a, b) = (d.threads_kept(), d.threads_kept());
        assert!(Rc::ptr_eq(&a, &b), "a redraw with nothing new reads the comments doc again");
        assert_eq!(d.unread(), 0, "my own comment isn't new to me");
        d.edit.ed.add_comment(&serde_json::json!({"k": "song"}), "second", &[], None);
        let c = d.threads_kept();
        assert!(!Rc::ptr_eq(&a, &c) && c.len() == 2, "a new comment is read");
    }
}
