//! The write side of a Togeda project: an `Editor` over a LoroDoc that writes the same document shape, with
//! the same rules, as web/src/arrange/model.ts (one commit per action; `tx` groups ops into one named
//! undo step; Undo never reverts a collaborator's later change; `setSpan`/`stored` keep Delete Time
//! counters; protected tracks refuse edits; MIDI and audio stay apart). Ids, creation stamps and
//! clocks come from `Env`, which tests make deterministic so the TypeScript model and this one write
//! the same bytes of meaning from the same starting file.
//!
//! Not in this pass (next): piano roll note edits, automation lanes, plug-in state, Session View,
//! Delete Time / Insert Silence, mix groups, picture. `keep_times` leaves automation points and
//! comments alone (only matters with Time tracks or a picture).
pub mod undo;
pub mod clips;
pub mod loopclip;
mod collab;
pub mod agent;
pub mod agent_edits;
pub mod notes;
pub mod roll;
pub mod auto;
mod time;
pub use time::{map_hash, split_note, NOTE_MAX};
pub mod script;
mod tracks;
mod session;
mod view;
mod cut;
pub mod cutting;
pub mod strip;
pub mod quantize;
pub mod kit;
mod scene2;
mod range;
mod template;
pub mod trackcopy;
mod auto2;
pub mod notes2;
mod clipboard;
pub mod fx;
pub mod import_dp;
pub mod restore;
pub mod presets;
mod offers;
pub mod conform;
pub mod picture;

use crate::read::{read_song, read_song_with, Dirty, Inputs, ReadCache};
use crate::tempo::{TempoMap, WarpMap, PPQ};
use crate::types::*;
use anyhow::{anyhow, Result};
use loro::{Container, LoroDoc, LoroMap, LoroTree, LoroValue, TreeID, TreeParentId, ValueOrContainer};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The empty project, as the relay and the window make one (localProjects.ts startSong): Main (the code's "Master"),
/// and with `first_track` an "Audio 1" to start on. The one place a new project's first change is written.
pub fn genesis(doc: &LoroDoc, name: &str, first_track: bool) -> Result<()> {
    let meta = doc.get_map("meta");
    meta.insert("schema", LoroValue::I64(1))?;
    meta.insert("ppq", LoroValue::I64(960))?;
    meta.insert("rate", LoroValue::I64(48000))?;
    meta.insert("bpm", LoroValue::I64(120))?;
    meta.insert("sig", LoroValue::from(vec![LoroValue::I64(4), LoroValue::I64(4)]))?;
    let tree = doc.get_tree("structure");
    let master = tree.create(TreeParentId::Root)?;
    let m = tree.get_meta(master)?;
    m.insert("kind", "master")?;
    m.insert("name", "Master")?;
    meta.insert("masterId", master.to_string())?;
    if first_track {
        let track = tree.create(TreeParentId::Root)?;
        let d = tree.get_meta(track)?;
        d.insert("kind", "audio")?;
        d.insert("name", "Audio 1")?;
        d.insert("color", LoroValue::I64(0))?;
        d.insert("volumeDb", LoroValue::I64(0))?;
        d.insert("pan", LoroValue::I64(0))?;
        d.insert("mute", false)?;
    }
    doc.set_next_commit_origin("sys:genesis");
    doc.commit();
    meta.insert("name", name)?;
    doc.commit();
    Ok(())
}

pub use clips::{ClipFields, Move, NewClip, TakePass};
pub use time::TempoPut;
pub use tracks::TrackFields;
pub use scene2::notes_in_range;
pub use session::{launch_q_label, notes_in, notes_in_max, notes_in_pass, played_in, NewSlotClip, SlotFields, LAUNCH_Q};
pub use undo::{Done, Step};
pub use fx::{device_hears_notes, fx_side, is_note_fx, mod_maps, side_of, FxParam, ModMap, NewFx, RackFields};
pub use offers::{OfferAudio, Was};

pub const MAIN_OUT: &str = "master";
pub const MAX_RETURNS: usize = 4;
pub const SEND_OFF_DB: f64 = -200.0;
pub const MAX_DEPTH: usize = 8;

/// Where ids and times come from.
pub struct Env {
    pub now: Box<dyn FnMut() -> f64 + Send>,
    pub id: Box<dyn FnMut() -> String + Send>,
}

pub fn b64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(A[(n >> 18) as usize & 63] as char);
        s.push(A[(n >> 12) as usize & 63] as char);
        if c.len() > 1 { s.push(A[(n >> 6) as usize & 63] as char); }
        if c.len() > 2 { s.push(A[n as usize & 63] as char); }
    }
    s
}

impl Env {
    /// Real time and random ids (12 random bytes, base64url: model.ts `newId`).
    pub fn real() -> Env {
        Env {
            now: Box::new(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)),
            id: Box::new(|| { let mut b = [0u8; 12]; getrandom::getrandom(&mut b).expect("random"); b64url(&b) }),
        }
    }
    /// A fixed clock and counting ids: id n is the 12 bytes `0 0 0 0` + n big-endian (the parity script's stub).
    pub fn fixed(now: f64) -> Env { Env::fixed_from(now, 0) }
    /// Like `fixed`, with the id counter starting at `start` (two replicas must not mint the same ids).
    pub fn fixed_from(now: f64, start: u64) -> Env {
        let mut n = start;
        Env {
            now: Box::new(move || now),
            id: Box::new(move || { n += 1; let mut b = [0u8; 12]; b[4..].copy_from_slice(&n.to_be_bytes()); b64url(&b) }),
        }
    }
}

/// The last edit a protected track turned away, for a toast.
#[derive(Debug, Clone)]
pub struct Refused { pub track: String, pub by: String, pub id: String }

pub struct Editor {
    pub doc: LoroDoc,
    pub comments: Option<LoroDoc>,
    pub user: String,
    pub undo: undo::Undo,
    pub env: Env,
    pub refused: Option<Refused>,
    cache: RefCell<Option<Rc<Song>>>,
    /// What the last read kept, and what the doc's events say changed since (see `read::ReadCache`).
    kept: RefCell<ReadCache>,
    changed: std::sync::Arc<std::sync::Mutex<Option<Dirty>>>,
    _changes: loro::Subscription,
    /// Set by a doc event that isn't this editor's own write (an import from the relay or a file): `shifts` and
    /// `ct_max` are read again before their next use, even if `remote_changed` hasn't been called yet.
    outside: std::sync::Arc<std::sync::atomic::AtomicBool>,
    song_file: std::sync::Arc<FileSnapshot>,
    comments_file: std::sync::Arc<FileSnapshot>,
    ct_max: Cell<Option<f64>>,
    last_ct: Cell<f64>,
    shifts: RefCell<Option<std::collections::HashMap<String, f64>>>,
    /// The last Session clip ct written since the song was last read (several slot clips before a commit).
    slot_ct: Cell<Option<f64>>,
}

/// A doc's snapshot for the file, made beside the doc: the last snapshot plus the updates since go into a doc of
/// their own, and that one is exported. The doc being edited is never asked for a whole snapshot twice: in Loro
/// 1.19 every snapshot export of a doc that isn't then read whole keeps its bytes (about the file's size a save),
/// and the editor reads only what changed. It also needs nothing from the editor but the small update.
#[derive(Default)]
pub struct FileSnapshot { last: std::sync::Mutex<Option<(Vec<u8>, loro::VersionVector)>> }
impl FileSnapshot {
    /// Starts from the bytes the doc was opened from.
    pub fn from_file(bytes: Vec<u8>, doc: &LoroDoc) -> FileSnapshot { FileSnapshot { last: std::sync::Mutex::new(Some((bytes, doc.oplog_vv()))) } }
    /// The doc's snapshot as it is now (commit first).
    pub fn next(&self, doc: &LoroDoc) -> Result<Vec<u8>> {
        let mut last = self.last.lock().unwrap();
        let now = doc.oplog_vv();
        let snap = match last.as_ref() {
            Some((snap, vv)) if *vv == now => snap.clone(),
            Some((snap, vv)) => {
                let updates = doc.export(loro::ExportMode::updates(vv)).map_err(|e| anyhow!("export: {e}"))?;
                let beside = LoroDoc::new();
                beside.import(snap).and_then(|_| beside.import(&updates)).map_err(|e| anyhow!("export: {e}"))?;
                // Whatever went wrong beside the doc, the doc itself still has it all.
                if beside.oplog_vv() == now { beside.export(loro::ExportMode::Snapshot) } else { doc.export(loro::ExportMode::Snapshot) }.map_err(|e| anyhow!("export: {e}"))?
            }
            None => doc.export(loro::ExportMode::Snapshot).map_err(|e| anyhow!("export: {e}"))?,
        };
        *last = Some((snap.clone(), now));
        Ok(snap)
    }
    /// What a save on another thread needs from the doc (commit first): the small update since the last snapshot.
    /// A doc never opened from or saved to a file (a project's first comment makes its comments doc) builds on an
    /// empty one: its whole history is the update.
    pub fn since(&self, doc: &LoroDoc) -> Option<Since> {
        let last = self.last.lock().unwrap();
        let empty = loro::VersionVector::default();
        let vv = last.as_ref().map_or(&empty, |(_, vv)| vv);
        let now = doc.oplog_vv();
        let updates = if *vv == now { vec![] } else { doc.export(loro::ExportMode::updates(vv)).ok()? };
        Some(Since { updates, vv: now })
    }
    /// The snapshot with `since` in it, made beside the doc: any thread, the doc isn't needed. A newer `since` holds
    /// everything an older one did, so only the newest of a row needs to run. Err when it doesn't add up (the
    /// caller then saves from the doc itself).
    pub fn with(&self, since: &Since) -> Result<Vec<u8>> {
        let mut last = self.last.lock().unwrap();
        let beside = LoroDoc::new();
        match last.as_ref() {
            Some((snap, vv)) if vv.includes_vv(&since.vv) => return Ok(snap.clone()),
            Some((snap, _)) => beside.import(snap).map(|_| ()).map_err(|e| anyhow!("export: {e}"))?,
            None => {} // nothing saved yet: the update is the whole doc
        }
        if !since.updates.is_empty() { beside.import(&since.updates).map_err(|e| anyhow!("export: {e}"))?; }
        let now = beside.oplog_vv();
        if !now.includes_vv(&since.vv) { return Err(anyhow!("the update doesn't reach the doc's version")); }
        let snap = beside.export(loro::ExportMode::Snapshot).map_err(|e| anyhow!("export: {e}"))?;
        *last = Some((snap.clone(), now));
        Ok(snap)
    }
}

/// A doc's edits since its file's last snapshot, and the version they reach.
pub struct Since { updates: Vec<u8>, pub vv: loro::VersionVector }

/// A save that can run on another thread: `Editor::save_behind` takes it on the editor's thread (cheap), `write`
/// builds the snapshots and writes the file anywhere.
pub struct SaveBehind {
    song: (std::sync::Arc<FileSnapshot>, Since),
    comments: Option<(std::sync::Arc<FileSnapshot>, Since)>,
}
impl SaveBehind {
    /// The song's version this save holds.
    pub fn version(&self) -> &loro::VersionVector { &self.song.1.vv }
    pub fn write(&self, path: &std::path::Path, project: Option<&str>, name: &str, at: f64, plugins: std::collections::BTreeMap<String, Vec<u8>>, versions: Vec<LocalVersion>) -> Result<()> {
        let parts = crate::file::Parts {
            project: project.map(str::to_string), name: Some(name.to_string()),
            song: self.song.0.with(&self.song.1)?,
            comments: match &self.comments { Some((f, s)) => Some(f.with(s)?), None => None },
            plugins, versions,
        };
        crate::file::write_parts(path, &parts, at)
    }
}

// ---------- values ----------

pub fn lnum(f: f64) -> LoroValue { if f.fract() == 0.0 && f.abs() < 9e15 { LoroValue::I64(f as i64) } else { LoroValue::Double(f) } }
pub fn lv(v: &Value) -> LoroValue {
    match v {
        Value::Null => LoroValue::Null,
        Value::Bool(b) => LoroValue::Bool(*b),
        Value::Number(n) => lnum(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => LoroValue::from(s.as_str()),
        Value::Array(a) => LoroValue::List(a.iter().map(lv).collect::<Vec<_>>().into()),
        Value::Object(o) => LoroValue::Map(o.iter().map(|(k, x)| (k.clone(), lv(x))).collect::<Vec<_>>().into()),
    }
}
pub fn lobj(pairs: Vec<(&str, LoroValue)>) -> LoroValue { LoroValue::Map(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect::<Vec<_>>().into()) }
pub fn llist(items: Vec<LoroValue>) -> LoroValue { LoroValue::List(items.into()) }
pub use crate::util::js_round;

pub fn getv(m: &LoroMap, k: &str) -> Option<LoroValue> {
    Some(m.get(k)?.get_deep_value())
}
fn is_true(m: &LoroMap, k: &str) -> bool { matches!(getv(m, k), Some(LoroValue::Bool(true))) }
fn truthy(v: Option<LoroValue>) -> bool {
    match v { None | Some(LoroValue::Null) => false, Some(LoroValue::Bool(b)) => b, Some(LoroValue::I64(i)) => i != 0, Some(LoroValue::Double(d)) => d != 0.0, Some(LoroValue::String(s)) => !s.is_empty(), _ => true }
}
fn getstr(m: &LoroMap, k: &str) -> Option<String> { if let Some(LoroValue::String(s)) = getv(m, k) { Some(s.to_string()) } else { None } }

// ---------- timing (model.ts srcToTicks and friends) ----------

pub fn is_warped(c: &Clip) -> bool { c.warp.as_ref().is_some_and(|w| w.on) && c.wb.is_some_and(|b| b != 0.0) }
pub fn map_of(s: &Song) -> &TempoMap { s.tempo.as_ref().expect("song has a tempo map") }
fn src_per_tick(s: &Song, c: &Clip) -> f64 {
    let bpm = if is_warped(c) { c.wb.unwrap() } else { map_of(s).bpm_at(c.span.s) };
    60.0 / bpm / PPQ * s.rate
}
pub fn src_to_ticks(s: &Song, c: &Clip, frames: f64, from: f64) -> f64 {
    if is_warped(c) { let w = WarpMap::new(&c.wm, c.wb.unwrap(), s.rate); return (w.beat(from + frames) - w.beat(from)) * PPQ; }
    let map = map_of(s);
    if map.steady() { return frames / src_per_tick(s, c); }
    let f = map.frame_at(c.span.s) + from - c.span.o;
    map.tick_at(f + frames) - map.tick_at(f)
}
pub fn ticks_to_src(s: &Song, c: &Clip, ticks: f64, from: f64) -> f64 {
    if is_warped(c) { let w = WarpMap::new(&c.wm, c.wb.unwrap(), s.rate); return js_round(w.frame(w.beat(from) + ticks / PPQ) - from); }
    let map = map_of(s);
    if map.steady() { return js_round(ticks * src_per_tick(s, c)); }
    let f = map.frame_at(c.span.s) + from - c.span.o;
    js_round(map.frame_at(map.tick_at(f) + ticks) - f)
}
pub fn length_ticks(s: &Song, c: &Clip) -> f64 { src_to_ticks(s, c, c.span.n, c.span.o) }
pub fn holds_clips(t: Option<&Track>) -> bool { t.is_some_and(|t| t.kind == "audio" && !t.group && !t.vca) }
pub fn fits_track(c: &Clip, t: Option<&Track>) -> bool { holds_clips(t) && c.notes.is_some() == t.unwrap().midi }
pub fn find_track<'a>(s: &'a Song, id: &str) -> Option<&'a Track> { s.tracks.iter().chain(s.returns.iter()).find(|t| t.id == id) }

impl Editor {
    pub fn new(doc: LoroDoc, comments: Option<LoroDoc>, user: &str, env: Env) -> Editor {
        let undo = undo::Undo::new(&doc);
        // None until the first read: nothing is kept yet, so there is nothing to mark.
        let changed = std::sync::Arc::new(std::sync::Mutex::new(None::<Dirty>));
        let c2 = changed.clone();
        let outside = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let o2 = outside.clone();
        let _changes = doc.subscribe_root(std::sync::Arc::new(move |ev| {
            if !matches!(ev.triggered_by, loro::EventTriggerKind::Local) { o2.store(true, std::sync::atomic::Ordering::Relaxed); }
            if let Some(d) = c2.lock().unwrap().as_mut() { d.note(&ev); }
        }));
        Editor { doc, comments, user: user.to_string(), undo, env, refused: None, cache: RefCell::new(None), kept: RefCell::new(ReadCache::default()), changed, _changes, outside, song_file: Default::default(), comments_file: Default::default(), ct_max: Cell::new(None), last_ct: Cell::new(0.0), shifts: RefCell::new(None), slot_ct: Cell::new(None) }
    }
    /// Opens a `.togeda` (zip or bare snapshot).
    pub fn open(path: &std::path::Path, user: &str, env: Env) -> Result<Editor> {
        let parts = crate::file::read_parts(path)?;
        let doc = LoroDoc::new();
        doc.import(&parts.song).map_err(|e| anyhow!("song.loro: {e}"))?;
        let comments = match &parts.comments { Some(b) => { let c = LoroDoc::new(); c.import(b).map_err(|e| anyhow!("comments.loro: {e}"))?; Some(c) } None => None };
        let (song_file, comments_file) = (FileSnapshot::from_file(parts.song, &doc), match (parts.comments, &comments) { (Some(b), Some(c)) => FileSnapshot::from_file(b, c), _ => FileSnapshot::default() });
        let mut ed = Editor::new(doc, comments, user, env);
        ed.song_file = song_file.into();
        ed.comments_file = comments_file.into();
        Ok(ed)
    }

    // ---------- reading ----------

    /// The song as the page reads it (kept until the next write).
    pub fn song(&self) -> Rc<Song> { self.song_after(None) }
    /// `song()` when the caller knows which roots the writes not committed yet touched (and that none were pending
    /// before them): those roots are read again instead of the whole song.
    pub(crate) fn song_after(&self, wrote: Option<&[&str]>) -> Rc<Song> {
        if let Some(s) = self.cache.borrow().as_ref() { return s.clone(); }
        let inputs = || Inputs { doc: &self.doc, project_id: None, name_hint: String::new(), comments: None, versions: vec![], plugins: Default::default() };
        // Writes not committed yet send no events: read everything, and leave what's kept for after the commit.
        let s = if self.doc.get_pending_txn_len() > 0 && wrote.is_none() { read_song(inputs()) } else {
            let mut dirty = self.changed.lock().unwrap().replace(Dirty::default());
            if let (Some(d), Some(w)) = (dirty.as_mut(), wrote) { d.roots.extend(w.iter().map(|r| r.to_string())); }
            let mut kept = self.kept.borrow_mut();
            if dirty.is_none() { *kept = ReadCache::default(); }
            let s = read_song_with(inputs(), Some((&mut kept, dirty.unwrap_or_default())));
            if crate::read::verifying() {
                let (a, b) = (serde_json::to_value(&s).unwrap(), serde_json::to_value(&read_song(inputs())).unwrap());
                assert!(a == b, "the song read from what changed differs from the song read whole");
            }
            s
        };
        let s = Rc::new(s);
        *self.cache.borrow_mut() = Some(s.clone());
        s
    }
    /// A write happened (or an import): what's read is stale.
    pub(crate) fn touch(&self) { *self.cache.borrow_mut() = None; self.slot_ct.set(None); }
    /// The doc changed from outside this editor's own writes (an import, undo): the Delete Time counters and the
    /// highest creation stamp are read again too. Its own writes keep both current (`shift_by`, `next_ct`).
    pub(crate) fn fresh(&self) { self.touch(); *self.shifts.borrow_mut() = None; self.ct_max.set(None); }
    /// Drops the kept counters and creation stamp when the doc took someone else's edits since they were read.
    fn settle(&self) { if self.outside.swap(false, std::sync::atomic::Ordering::Relaxed) { *self.shifts.borrow_mut() = None; self.ct_max.set(None); } }
    /// The doc took edits from the relay: what's read is stale (undo history keeps only your own steps).
    pub fn remote_changed(&self) { self.fresh(); }

    pub fn now(&mut self) -> f64 { (self.env.now)() }
    pub fn new_id(&mut self) -> String { (self.env.id)() }

    /// Saves what's pending (one commit).
    pub fn commit(&self) { self.touch(); self.doc.commit(); }

    // ---------- transactions and undo ----------

    /// `fn`'s writes as one undo step called `name`.
    pub fn tx<R>(&mut self, name: &str, f: impl FnOnce(&mut Editor) -> R) -> R {
        let now = self.now();
        self.undo.set_now(now);
        let doc = self.doc.clone();
        self.undo.open(&doc, Some(name));
        let r = f(self);
        self.undo.close(&doc);
        self.touch();
        r
    }
    pub fn undo(&mut self) -> Option<Done> { self.release(); let doc = self.doc.clone(); let r = self.undo.undo(&doc); self.fresh(); r }
    pub fn redo(&mut self) -> Option<Done> { self.release(); let doc = self.doc.clone(); let r = self.undo.redo(&doc); self.fresh(); r }
    /// A key held on a stepper: its repeats are one Undo step until `release` (the key comes up).
    pub fn hold(&mut self) { let doc = self.doc.clone(); self.undo.hold(&doc); }
    pub fn release(&mut self) { let doc = self.doc.clone(); self.undo.release(&doc); }
    /// Writes Undo skips (origin `found`, `midi-map`, `notes`).
    pub fn quiet<R>(&mut self, origin: &str, f: impl FnOnce(&mut Editor) -> R) -> R {
        self.doc.commit();
        let r = f(self);
        self.doc.commit_with(loro::CommitOptions::new().origin(origin));
        self.touch();
        r
    }

    /// A collaborator's update (an import): what's cached is stale.
    pub fn import(&mut self, bytes: &[u8]) -> Result<()> {
        self.doc.commit();
        self.doc.import(bytes).map_err(|e| anyhow!("import: {e}"))?;
        self.fresh();
        Ok(())
    }
    pub fn export_snapshot(&self) -> Vec<u8> { self.doc.commit(); self.doc.export(loro::ExportMode::Snapshot).unwrap_or_default() }

    // ---------- tree and maps ----------

    pub(crate) fn tree(&self) -> LoroTree { self.doc.get_tree("structure") }
    /// A track's tree node by its id: the tree id, else the node that kept it as its `id`.
    pub(crate) fn node(&self, id: &str) -> Option<TreeID> {
        let tree = self.tree();
        if let Ok(t) = TreeID::try_from(id) { if tree.contains(t) && !tree.is_node_deleted(&t).unwrap_or(true) { return Some(t); } }
        tree.nodes().into_iter().find(|t| !tree.is_node_deleted(t).unwrap_or(true) && tree.get_meta(*t).ok().and_then(|m| getstr(&m, "id")).as_deref() == Some(id))
    }
    pub(crate) fn data(&self, n: TreeID) -> LoroMap { self.tree().get_meta(n).expect("a node has data") }
    pub(crate) fn clip(&self, id: &str) -> Option<LoroMap> {
        match self.doc.get_map("clips").get(id)? { ValueOrContainer::Container(Container::Map(m)) => Some(m), _ => None }
    }
    pub(crate) fn parent_of(&self, n: TreeID) -> Option<TreeID> {
        match self.tree().parent(n) { Some(TreeParentId::Node(p)) => Some(p), _ => None }
    }
    pub(crate) fn siblings(&self, n: TreeID) -> Vec<TreeID> {
        match self.parent_of(n) { Some(p) => self.tree().children(TreeParentId::Node(p)).unwrap_or_default(), None => self.tree().roots() }
    }
    /// How many audio tracks the song has (what `song().tracks.len()` says), read from the tree alone: no clips read.
    pub(crate) fn count_tracks(&self) -> usize {
        fn go(ed: &Editor, nodes: Vec<TreeID>, depth: usize) -> usize {
            let mut n = 0;
            for t in nodes {
                let Some(d) = ed.tree().get_meta(t).ok() else { continue };
                if truthy(getv(&d, "deleted")) { continue; }
                if getstr(&d, "kind").as_deref() == Some("audio") { n += 1; }
                if matches!(getv(&d, "group"), Some(LoroValue::Bool(true))) && depth < MAX_DEPTH {
                    n += go(ed, ed.tree().children(TreeParentId::Node(t)).unwrap_or_default(), depth + 1);
                }
            }
            n
        }
        go(self, self.tree().roots(), 0)
    }
    pub(crate) fn index_of(&self, n: TreeID) -> usize { self.siblings(n).iter().position(|x| *x == n).unwrap_or(0) }

    // ---------- protection (Protect Track) ----------

    fn protection_of(&self, v: Option<LoroValue>) -> Option<Value> {
        let j = serde_json::to_value(v?).ok()?;
        crate::peer::PEER.protection.parse(Some(&j)).ok().map(|_| j)
    }
    /// Who protected a track ("tempo" for the tempo track), or None.
    pub fn protected_by(&self, id: &str) -> Option<Value> {
        if id.is_empty() { return None; }
        if id == "tempo" { return self.protection_of(getv(&self.doc.get_map("meta"), "tempoProtect")); }
        let n = self.node(id)?;
        let m = self.data(n);
        // only audio and return tracks carry a protection that counts
        if !matches!(getstr(&m, "kind").as_deref(), Some("audio") | Some("return")) { return None; }
        self.protection_of(getv(&m, "protect"))
    }
    /// True (and noted) when `id` is protected: the edit must not happen.
    pub fn shut(&mut self, id: &str) -> bool {
        let Some(p) = self.protected_by(id) else { return false };
        let name = if id == "tempo" { "The tempo track".to_string() } else { self.node(id).and_then(|n| getstr(&self.data(n), "name")).unwrap_or_else(|| "That track".into()) };
        self.refused = Some(Refused { track: name, by: p["name"].as_str().unwrap_or("").to_string(), id: id.to_string() });
        true
    }
    pub(crate) fn clip_track(&self, id: &str) -> Option<String> {
        let m = self.clip(id)?;
        match getv(&m, "span")? { LoroValue::Map(s) => match s.get("t") { Some(LoroValue::String(t)) => Some(t.to_string()), _ => None }, _ => None }
    }
    /// The clips not on a protected track (the others are noted).
    pub(crate) fn free(&mut self, ids: &[String]) -> Vec<String> {
        ids.iter().filter(|id| { let t = self.clip_track(id).unwrap_or_default(); !self.shut(&t) }).cloned().collect()
    }
    pub(crate) fn open_tracks(&mut self, ids: &[String]) -> Vec<String> { ids.iter().filter(|id| !self.shut(id)).cloned().collect() }

    // ---------- creation stamps ----------

    fn max_ct(&self) -> f64 {
        self.settle();
        if let Some(m) = self.ct_max.get() { return m; }
        let clips = self.doc.get_map("clips");
        let mut m = 0.0f64;
        for k in clips.keys() {
            if let Some(ValueOrContainer::Container(Container::Map(c))) = clips.get(&k) {
                if let Some(v) = getv(&c, "ct") { let f = match v { LoroValue::I64(i) => i as f64, LoroValue::Double(d) => d, _ => 0.0 }; if f.is_finite() { m = m.max(f); } }
            }
        }
        self.ct_max.set(Some(m));
        m
    }
    /// CD-28: a creation stamp above every other.
    /// A new Session clip's ct (session.ts addClipRaw): now, or past every Session clip's.
    pub(crate) fn next_slot_ct(&mut self) -> f64 {
        let now = self.now();
        let ct = match self.slot_ct.get() {
            Some(last) => now.max(last + 1.0),
            None => self.song().session.clips.iter().map(|c| c.ct + 1.0).fold(now, f64::max),
        };
        // Also above every other clip's stamp (deleted ones too, and other kinds) and this run's last: this CLI makes clips far
        // faster than the page does (a few a millisecond), and two clips with one stamp are read in the order of their random ids.
        // (only while the stamps aren't ahead of this clock: a test's fixed clock keeps the TypeScript model's stamps)
        let top = self.max_ct();
        let ct = if top <= now { ct.max(top + 1.0).max(self.last_ct.get() + 1.0) } else { ct };
        self.last_ct.set(ct);
        self.slot_ct.set(Some(ct));
        ct
    }
    pub(crate) fn next_ct(&mut self) -> f64 {
        let now = self.now();
        let ct = now.max(self.max_ct() + 1.0).max(self.last_ct.get() + 1.0);
        self.last_ct.set(ct);
        ct
    }
    /// A clip's Delete Time counter.
    pub(crate) fn shift_of(&self, id: &str) -> f64 {
        self.settle();
        let mut c = self.shifts.borrow_mut();
        let m = c.get_or_insert_with(|| {
            let mut m = std::collections::HashMap::new();
            if let LoroValue::Map(top) = self.doc.get_value() {
                for (k, _) in top.iter() { if let Some(i) = k.strip_prefix("dt:") { m.insert(i.to_string(), self.doc.get_counter(k.as_str()).get_value()); } }
            }
            m
        });
        m.get(id).copied().unwrap_or(0.0)
    }
    /// A clip's span as stored: the place less its Delete Time counter.
    pub(crate) fn stored(&self, id: &str, span: &Span) -> LoroValue {
        let d = self.shift_of(id);
        span_value(&Span { s: span.s - d, ..span.clone() })
    }
}

pub fn span_value(s: &Span) -> LoroValue {
    lobj(vec![("t", LoroValue::from(s.t.as_str())), ("s", lnum(s.s)), ("o", lnum(s.o)), ("n", lnum(s.n))])
}

impl Editor {
    /// Saves the project as a `.togeda` at `path`: this song with its history, the comments, and `plugins`.
    pub fn save(&self, path: &std::path::Path, project: Option<&str>, name: &str, at: f64, plugins: std::collections::BTreeMap<String, Vec<u8>>, versions: Vec<LocalVersion>) -> Result<()> {
        self.doc.commit();
        let parts = crate::file::Parts {
            project: project.map(str::to_string), name: Some(name.to_string()),
            song: self.song_file.next(&self.doc)?,
            comments: match &self.comments { Some(c) => { c.commit(); Some(self.comments_file.next(c)?) } None => None },
            plugins, versions,
        };
        crate::file::write_parts(path, &parts, at)
    }
    /// The same save, to finish on another thread: only the small updates are taken here. None when there is no
    /// file snapshot to build on yet (save here once first).
    pub fn save_behind(&self) -> Option<SaveBehind> {
        self.doc.commit();
        let song = (self.song_file.clone(), self.song_file.since(&self.doc)?);
        let comments = match &self.comments {
            Some(c) => { c.commit(); Some((self.comments_file.clone(), self.comments_file.since(c)?)) }
            None => None,
        };
        Some(SaveBehind { song, comments })
    }
    /// The song doc's version (what a `SaveBehind` is compared with).
    pub fn version(&self) -> loro::VersionVector { self.doc.oplog_vv() }
}
