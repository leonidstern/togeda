//! Coming over from the old Togeda window (Leo 2026-12-02: a person who updates from the web-view app to the native
//! one loses nothing). The old window kept its things in the same data folder (`~/Library/Application Support/DAW
//! Bridge`), in the app's files that outlive it:
//!
//! - `app-state.json` (native/services/AppState.h, web/src/appState.ts): the page's old localStorage keys and values,
//!   one JSON object of strings. Per-person settings, the projects on this Mac, pins, the key set, collections, fade
//!   presets, MIDI mappings, each project's view.
//! - `Kept/<key>.json` (KeptStore.h, web/src/kept.ts (deleted with the web editor)): presets and their bodies, plug-in settings (`fx:<hash>`,
//!   `state:<hash>`), voice notes waiting to upload, the outbox.
//! - `Docs/<project>/` and `Docs/<project>-comments/` (DocStore.h, docs/dev/doc-store.md): each project's working copy,
//!   a Loro snapshot and the updates after it, with edits the folder's .togeda may not have yet.
//!
//! Two passes: [`launch`] once on the first start (settings, presets, MIDI mappings, pins and Trash, each project's
//! view, projects only the working copies hold), and [`docs::bring_in`] plus [`after_open`] every time a project opens
//! (its working copy's edits, its MIDI mappings and Ask Agent sessions). Nothing here deletes or rewrites an old file,
//! and nothing overwrites what the native editor already keeps: a key it has wins, and the whole first pass runs once
//! (`migrated` in editor-prefs.json). Not here: the outbox (another part sends it).
pub mod docs;
pub mod settings;

use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The old window's files in a data folder, read only.
#[derive(Clone, Debug, Default)]
pub struct Old {
    pub data: PathBuf,
    state: BTreeMap<String, String>,
}

impl Old {
    /// Reads `app-state.json` in `data` (missing or broken: nothing).
    pub fn at(data: &Path) -> Old {
        let state = std::fs::read(data.join("app-state.json")).ok()
            .and_then(|b| serde_json::from_slice::<Map<String, Value>>(&b).ok())
            .map(|m| m.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_string()))).collect())
            .unwrap_or_default();
        Old { data: data.to_path_buf(), state }
    }
    /// The same with the app's own state as it hands it (the sign-in session read from the Keychain included).
    pub fn with_state(data: &Path, state: impl IntoIterator<Item = (String, String)>) -> Old {
        let mut o = Old::at(data);
        o.state.extend(state);
        o
    }
    pub fn get(&self, key: &str) -> Option<&str> { self.state.get(key).map(String::as_str) }
    /// A value the page stored as JSON.
    pub fn json(&self, key: &str) -> Option<Value> { serde_json::from_str(self.get(key)?).ok() }
    /// Keys that start with `prefix`, with what follows it.
    pub fn with_prefix<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
        self.state.iter().filter_map(move |(k, v)| Some((k.strip_prefix(prefix)?, v.as_str())))
    }

    /// The signed-in account's user, from supabase-js's kept session ("sb-<ref>-auth-token"); None when signed out or
    /// the session sits in the Keychain (the file then only says so).
    pub fn user(&self) -> Option<Value> {
        self.state.iter().filter(|(k, _)| k.starts_with("sb-") && k.ends_with("-auth-token"))
            .find_map(|(_, v)| serde_json::from_str::<Value>(v).ok()?.get("user").filter(|u| u.is_object()).cloned())
    }
    /// What the account kept in its user metadata (`togedaKeys`, `togedaFades`, `togedaCollections`, `togedaPins`,
    /// `togedaMidi`): the old window wrote it with every change, as it wrote the key here.
    pub fn account(&self, key: &str) -> Option<Value> { self.user()?.get("user_metadata")?.get(key).cloned() }
    /// The name the old window wrote with (account.ts `nameOf`), which keyed each person's MIDI mappings in a project
    /// (none read when the session sits in the Keychain: see `settings::midi_project` for local projects).
    pub fn names(&self) -> Vec<String> {
        let mut out = vec![];
        if let Some(u) = self.user() {
            let m = |k: &str| u.get("user_metadata").and_then(|x| x.get(k)).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
            let email = u.get("email").and_then(Value::as_str).and_then(|e| e.split('@').next()).filter(|s| !s.is_empty()).map(str::to_string);
            if let Some(n) = m("full_name").or_else(|| m("name")).or(email) { out.push(n); }
        }
        out.push("Guest".into());
        out
    }

    /// `Kept/<key>.json`, decoded.
    pub fn kept(&self, key: &str) -> Option<Value> {
        serde_json::from_slice(&std::fs::read(self.data.join("Kept").join(kept_file(key))).ok()?).ok()
    }
    /// Every kept key that starts with `prefix`, by key.
    pub fn kept_list(&self, prefix: &str) -> Vec<(String, Value)> {
        let Ok(rd) = std::fs::read_dir(self.data.join("Kept")) else { return vec![] };
        let mut out: Vec<(String, Value)> = rd.filter_map(|e| e.ok()).filter_map(|e| {
            let key = kept_key(&e.file_name().to_string_lossy())?;
            if !key.starts_with(prefix) { return None; }
            Some((key, serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()?))
        }).collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
    /// Plug-in settings the old window kept for its projects (`fx:<hash>`, base64), checked against their hash.
    pub fn plugin_state(&self, hash: &str) -> Option<Vec<u8>> {
        let b = b64(self.kept(&format!("fx:{hash}"))?.as_str()?)?;
        (project::audio::sha256_hex(&b) == hash).then_some(b)
    }

    /// The old window's projects on this Mac (localProjects.ts): id, name, trashed when, alternative of.
    pub fn local_projects(&self) -> Vec<LocalProject> {
        self.json("togeda.localProjects").and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().filter_map(|p| Some(LocalProject {
            id: p.get("id")?.as_str()?.to_string(),
            name: p.get("name")?.as_str()?.to_string(),
            trashed: p.get("trashed").and_then(Value::as_f64),
            alt_of: p.get("altOf").and_then(Value::as_str).map(str::to_string),
        })).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalProject { pub id: String, pub name: String, pub trashed: Option<f64>, pub alt_of: Option<String> }

/// KeptStore::fileName: letters, digits, `-` `_` and a `.` after the first character stay, the rest is %XX.
pub fn kept_file(key: &str) -> String {
    let mut out = String::new();
    for b in key.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || (b == b'.' && !out.is_empty()) { out.push(b as char); }
        else { out.push_str(&format!("%{b:02X}")); }
    }
    out + ".json"
}
fn kept_key(file: &str) -> Option<String> {
    let s = file.strip_suffix(".json")?;
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?, 16).ok()?);
            i += 3;
        } else { out.push(b[i]); i += 1; }
    }
    String::from_utf8(out).ok()
}

pub(crate) fn b64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(s.trim()).ok()
}

/// Where the native editor keeps a person's settings: editor-prefs.json (`crate::prefs`), or a map in tests.
pub trait Prefs {
    fn get(&self, key: &str) -> Option<Value>;
    fn set(&mut self, key: &str, v: Value);
}
/// The real editor-prefs.json.
pub struct RealPrefs;
impl Prefs for RealPrefs {
    fn get(&self, key: &str) -> Option<Value> { crate::prefs::get(key) }
    fn set(&mut self, key: &str, v: Value) { crate::prefs::set(key, v) }
}
impl Prefs for BTreeMap<String, Value> {
    fn get(&self, key: &str) -> Option<Value> { BTreeMap::get(self, key).cloned() }
    fn set(&mut self, key: &str, v: Value) { self.insert(key.to_string(), v); }
}

/// The first-launch pass is done (and when, ms).
pub const DONE: &str = "migrated";

/// Where the first pass writes besides the prefs.
#[derive(Clone, Debug)]
pub struct Targets {
    /// presets.json (`presets::Store`).
    pub presets: PathBuf,
    /// midi-map.json (`midimap::Store::path`).
    pub midi: Option<PathBuf>,
    /// roll.json (`roll::prefs::Prefs::path`).
    pub roll: Option<PathBuf>,
    /// Where project folders are: the first is where a project only the working copies hold gets its folder.
    pub roots: Vec<PathBuf>,
}

impl Targets {
    pub fn real(data: &Path) -> Targets {
        let mut roots = project::link::song_roots();
        let music = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join("Music").join("Togeda");
        if !roots.contains(&music) { roots.insert(0, music); }
        Targets { presets: data.join("presets.json"), midi: crate::midimap::Store::path(), roll: crate::roll::prefs::Prefs::path(), roots }
    }
}

/// What the first pass brought over, for the log and the tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub settings: Vec<String>,
    pub presets: usize,
    pub presets_without_body: usize,
    pub midi: usize,
    pub projects_made: Vec<PathBuf>,
    /// The project the old window had open last, on this Mac.
    pub last: Option<PathBuf>,
}

/// The first launch after the update: everything the old window kept for the person, into the native editor's
/// places. Runs once (`DONE`); a second call does nothing.
pub fn launch(old: &Old, prefs: &mut dyn Prefs, t: &Targets, now_ms: f64) -> Report {
    if prefs.get(DONE).is_some() { return Report::default(); }
    let mut r = Report::default();
    if old.state.is_empty() && !old.data.join("Docs").is_dir() && !old.data.join("Kept").is_dir() {
        prefs.set(DONE, serde_json::json!({ "v": 1, "at": now_ms, "nothing": true }));
        return r;
    }
    // Projects the working copies alone hold get their folder first, so the rest finds them by id.
    r.projects_made = docs::make_missing(old, t);
    let paths = project_paths(&t.roots);
    r.settings = settings::apply(old, prefs, &paths);
    let (n, without) = settings::presets(old, &t.presets);
    (r.presets, r.presets_without_body) = (n, without);
    r.midi = t.midi.as_deref().map_or(0, |p| settings::midi_global(old, p));
    if let Some(p) = &t.roll { settings::roll(old, p); }
    r.last = old.json("togeda.lastProject").and_then(|v| v.as_str().map(str::to_string)).or_else(|| old.get("togeda.lastProject").map(str::to_string))
        .and_then(|id| paths.get(&id).cloned());
    prefs.set(DONE, serde_json::json!({ "v": 1, "at": now_ms }));
    r
}

/// Each project's .togeda on this computer by its id: the folders in `roots` and their alternatives. Only each file's
/// `togeda.json` is read.
pub fn project_paths(roots: &[PathBuf]) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    let dirs = |p: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(p).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()
            && !p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'))).collect()).unwrap_or_default()
    };
    for root in roots {
        for d in dirs(root) {
            for f in std::iter::once(d.clone()).chain(dirs(&d.join("Alternatives"))) {
                let Ok(file) = crate::session::find_togeda(&f) else { continue };
                if let Some(id) = project_id_of(&file) { out.entry(id).or_insert(file); }
            }
        }
    }
    out
}

/// The project id in a .togeda's `togeda.json`, without reading the rest.
pub fn project_id_of(file: &Path) -> Option<String> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(file).ok()?).ok()?;
    let mut s = String::new();
    z.by_name("togeda.json").ok()?.read_to_string(&mut s).ok()?;
    serde_json::from_str::<Value>(&s).ok()?.get("project")?.as_str().map(str::to_lowercase)
}

/// The project-open pass's part after the doc is read: this person's MIDI mappings the old window kept in the
/// project (doc map `midi`, by their name) and the Claude sessions of its Ask Agent threads (`togeda.agentSessions`).
/// Each only where the native editor has none yet, and the mappings once per project (`migrated.midi`).
pub fn after_open(old: &Old, prefs: &mut dyn Prefs, file: &Path, doc: &loro::LoroDoc, threads: &[String], midi: Option<&Path>) {
    let key = file.display().to_string();
    let mut done: Vec<String> = prefs.get("migrated.midi").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    if let (Some(p), false) = (midi, done.contains(&key)) {
        let local = project_id_of(file).is_some_and(|id| old.local_projects().iter().any(|l| l.id == id));
        settings::midi_project(old, doc, &key, p, local);
        done.push(key);
        prefs.set("migrated.midi", serde_json::json!(done));
    }
    if let Some(folder) = file.parent() { settings::agent_sessions(old, folder, threads); }
}

/// The real first-launch pass, for the app's start: returns the project the old window had open last (opened when
/// the Mac has no recent one yet).
pub fn run_launch(data: &Path) -> Option<PathBuf> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
    let r = launch(&Old::at(data), &mut RealPrefs, &Targets::real(data), now);
    if r != Report::default() {
        println!("from the old window: {} settings, {} presets ({} without a body here), {} MIDI mappings, {} projects made from working copies",
            r.settings.len(), r.presets, r.presets_without_body, r.midi, r.projects_made.len());
    }
    r.last
}

/// The real project-open pass after the doc is read (`after_open` with this computer's files).
pub fn run_after_open(file: &Path, doc: &loro::LoroDoc, threads: &[String]) {
    let data = crate::session::default_data_dir();
    if !data.join("app-state.json").is_file() { return; }
    after_open(&Old::at(&data), &mut RealPrefs, file, doc, threads, crate::midimap::Store::path().as_deref());
}

/// The real thing at a project's open: its working copy's edits in first (`docs::bring_in`), quietly when there is
/// nothing (no data folder, no working copy). Returns the line for the log.
pub fn on_open(file: &Path) -> Option<String> {
    let data = crate::session::default_data_dir();
    if !data.join("Docs").is_dir() { return None; }
    let old = Old::at(&data);
    match docs::bring_in(&old, &mut RealPrefs, file) {
        Ok(docs::Merge::Nothing) => None,
        Ok(m) => Some(format!("{}: {m:?}", file.display())),
        Err(e) => Some(format!("{}: the old window's working copy wasn't read: {e}", file.display())),
    }
}

#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod tests;
