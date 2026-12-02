//! The old window's working copies (Docs/<project>/, docs/dev/doc-store.md): a Loro snapshot (`snap.loro`, may be
//! missing) and every update written after it (`log/<seq>.upd`, `.acked.upd` once the relay had it). The folder's
//! .togeda was a copy made every few seconds, held back while the window couldn't merge, or never made; so the working
//! copy can hold edits the file lacks, an online project's unsent ones too. Bringing them in is a Loro import: it only
//! adds, and the same copy twice changes nothing. An online project's edits then go up through the window's rooms as
//! any edit (collab.rs: every peer in the doc is sent from, the relay takes what it lacks).
use super::{Old, Prefs};
use anyhow::{anyhow, Result};
use loro::{ExportMode, LoroDoc, VersionVector};
use project::file::{read_parts, write_parts, Parts};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// One doc's working copy as the old window left it.
#[derive(Clone, Debug, Default)]
pub struct Copy {
    pub snap: Option<Vec<u8>>,
    /// (seq, acked, bytes), by seq.
    pub log: Vec<(u64, bool, Vec<u8>)>,
}

/// A doc's folder name: the project id, letters, digits, `-` and `_` only (DocStore::docName).
pub fn doc_name(project: &str, comments: bool) -> Option<String> {
    let ok = !project.is_empty() && project.len() <= 100 && project.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then(|| if comments { format!("{project}-comments") } else { project.to_string() })
}

/// "000000000012.upd" -> (12, false), "000000000012.acked.upd" -> (12, true).
fn seq_of(name: &str) -> Option<(u64, bool)> {
    let (num, acked) = if let Some(n) = name.strip_suffix(".acked.upd") { (n, true) } else { (name.strip_suffix(".upd")?, false) };
    (num.len() == 12 && num.bytes().all(|b| b.is_ascii_digit())).then(|| num.parse().ok().map(|s| (s, acked))).flatten()
}

/// Reads `Docs/<name>/`; None when it isn't there or holds nothing.
pub fn read(docs: &Path, name: &str) -> Option<Copy> {
    let d = docs.join(name);
    if !d.is_dir() { return None; }
    let snap = std::fs::read(d.join("snap.loro")).ok().filter(|b| !b.is_empty());
    let mut log: Vec<(u64, bool, Vec<u8>)> = std::fs::read_dir(d.join("log")).map(|rd| rd.filter_map(|e| e.ok()).filter_map(|e| {
        let (seq, acked) = seq_of(&e.file_name().to_string_lossy())?;
        Some((seq, acked, std::fs::read(e.path()).ok()?))
    }).collect()).unwrap_or_default();
    log.sort_by_key(|e| e.0);
    (snap.is_some() || !log.is_empty()).then_some(Copy { snap, log })
}

/// What a copy's files look like now (sizes, names), to know it was brought in already.
pub fn signature(docs: &Path, name: &str) -> String {
    let d = docs.join(name);
    let len = |p: PathBuf| std::fs::metadata(p).map_or(0, |m| m.len());
    let mut s = format!("{}", len(d.join("snap.loro")));
    let mut names: Vec<String> = std::fs::read_dir(d.join("log")).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".upd")).collect()).unwrap_or_default();
    names.sort();
    for n in names { s.push(' '); s.push_str(&n); }
    s
}

impl Copy {
    /// The doc it holds: the snapshot, then each update (one that won't import is skipped, never the rest).
    pub fn doc(&self) -> Result<LoroDoc> {
        let doc = LoroDoc::new();
        if let Some(s) = &self.snap { doc.import(s).map_err(|e| anyhow!("snap.loro: {e}"))?; }
        let ups: Vec<Vec<u8>> = self.log.iter().map(|(_, _, b)| b.clone()).collect();
        if doc.import_batch(&ups).is_err() {
            for u in &ups { let _ = doc.import(u); }
        }
        Ok(doc)
    }
}

/// Whether two docs come from the same project's history: one is empty, or both hold ops of a same writer.
fn same_history(a: &VersionVector, b: &VersionVector) -> bool {
    let has = |v: &VersionVector| v.iter().any(|(_, c)| *c > 0);
    !has(a) || !has(b) || a.iter().any(|(p, c)| *c > 0 && b.get(p).is_some_and(|x| *x > 0))
}

/// Imports the copy into `into`: its snapshot, then its updates (an update whose history only `into` holds, as after
/// the old window's compaction or with no snapshot, applies there). The number of ops it added; None when the copy
/// is another history than `into`'s.
fn merge(into: &LoroDoc, copy: &Copy) -> Result<Option<usize>> {
    let theirs = copy.doc()?.oplog_vv();
    let before = into.oplog_vv();
    if !same_history(&before, &theirs) { return Ok(None); }
    let count = |v: &VersionVector| v.values().map(|c| *c as usize).sum::<usize>();
    let was = count(&before);
    if let Some(s) = &copy.snap { into.import(s).map_err(|e| anyhow!("snap.loro: {e}"))?; }
    let ups: Vec<Vec<u8>> = copy.log.iter().map(|(_, _, b)| b.clone()).collect();
    if into.import_batch(&ups).is_err() { for u in &ups { let _ = into.import(u); } }
    Ok(Some(count(&into.oplog_vv()).saturating_sub(was)))
}

/// What bringing in a project's working copy did.
#[derive(Clone, Debug, PartialEq)]
pub enum Merge {
    /// No copy, or it was brought in before, or the file had all of it.
    Nothing,
    /// The file now holds these ops more (the project's, its comments').
    Brought { song: usize, comments: usize },
    /// The copy is another history than the file's (an old copy of a different project under this id): left alone.
    Apart,
}

/// Brings the old window's working copy of the project in `file` into the file: its edits and comments the file
/// lacks, and the plug-in settings they point at that the old window kept (`Kept/fx:<hash>`). Writes the file only
/// when something came in. Once per state of the copy (`migrated.docs` in the prefs).
pub fn bring_in(old: &Old, prefs: &mut dyn Prefs, file: &Path) -> Result<Merge> {
    let docs = old.data.join("Docs");
    let Some(id) = super::project_id_of(file) else { return Ok(Merge::Nothing) };
    let (Some(song_name), Some(notes_name)) = (doc_name(&id, false), doc_name(&id, true)) else { return Ok(Merge::Nothing) };
    let sig = format!("{} | {}", signature(&docs, &song_name), signature(&docs, &notes_name));
    let mut seen = prefs.get("migrated.docs").and_then(|v| v.as_object().cloned()).unwrap_or_default();
    if seen.get(&id).and_then(Value::as_str) == Some(sig.as_str()) { return Ok(Merge::Nothing); }
    let (song_copy, notes_copy) = (read(&docs, &song_name), read(&docs, &notes_name));
    let out = if song_copy.is_none() && notes_copy.is_none() { Merge::Nothing } else {
        let _lock = crate::lock::lock(file)?;
        let mut parts = read_parts(file)?;
        let doc = LoroDoc::new();
        doc.import(&parts.song).map_err(|e| anyhow!("song.loro: {e}"))?;
        let song = match &song_copy { Some(c) => merge(&doc, c)?, None => Some(0) };
        let Some(song) = song else { return Ok(Merge::Apart) };
        let notes_doc = LoroDoc::new();
        if let Some(b) = &parts.comments { notes_doc.import(b).map_err(|e| anyhow!("comments.loro: {e}"))?; }
        let comments = match &notes_copy { Some(c) => merge(&notes_doc, c)?.unwrap_or(0), None => 0 };
        if song + comments == 0 { Merge::Nothing } else {
            if song > 0 { parts.song = doc.export(ExportMode::Snapshot).map_err(|e| anyhow!("export: {e}"))?; }
            if comments > 0 { parts.comments = Some(notes_doc.export(ExportMode::Snapshot).map_err(|e| anyhow!("export: {e}"))?); }
            add_states(old, &doc, &mut parts);
            if let Some(folder) = file.parent() { copy_audio(old, &id, &doc, folder); }
            let tmp = file.with_extension("togeda.tmp");
            write_parts(&tmp, &parts, now_ms())?;
            std::fs::rename(&tmp, file)?;
            Merge::Brought { song, comments }
        }
    };
    seen.insert(id, Value::String(sig));
    prefs.set("migrated.docs", Value::Object(seen));
    Ok(out)
}

fn now_ms() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64) }

/// The plug-in settings a project's slots point at.
pub fn state_hashes(doc: &LoroDoc) -> Vec<String> {
    let song = project::read::read_song(project::read::Inputs { doc, project_id: None, name_hint: String::new(), comments: None, versions: vec![], plugins: Default::default() });
    let mut v: Vec<String> = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter())
        .flat_map(|t| t.fx.iter().filter_map(|s| s.state_hash.clone())).collect();
    v.sort();
    v.dedup();
    v
}
/// Those settings from the old window's kept ones where the file has none.
fn add_states(old: &Old, doc: &LoroDoc, parts: &mut Parts) { add_states_to(old, doc, &mut parts.plugins); }
fn add_states_to(old: &Old, doc: &LoroDoc, plugins: &mut std::collections::BTreeMap<String, Vec<u8>>) {
    for h in state_hashes(doc) {
        if plugins.contains_key(&h) { continue; }
        if let Some(b) = old.plugin_state(&h) { plugins.insert(h, b); }
    }
}

/// A new project folder in `root` for project `id` named `name` (a free folder name), with its .togeda made from the
/// docs: Audio Files, Bounced Files and Backups beside it. Returns the .togeda.
pub fn write_project(root: &Path, id: &str, name: &str, doc: &LoroDoc, comments: Option<&LoroDoc>, plugins: std::collections::BTreeMap<String, Vec<u8>>) -> Result<PathBuf> {
    let base = project::alt::safe_name(name, "Project");
    let folder = (1..100).map(|i| if i == 1 { root.join(&base) } else { root.join(format!("{base} {i}")) }).find(|p| !p.exists())
        .ok_or_else(|| anyhow!("no free folder name for {name}"))?;
    let stem = folder.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or(base);
    let parts = Parts {
        project: Some(id.to_string()), name: Some(name.to_string()),
        song: doc.export(ExportMode::Snapshot).map_err(|e| anyhow!("export: {e}"))?,
        comments: comments.map(|c| c.export(ExportMode::Snapshot)).transpose().map_err(|e| anyhow!("export: {e}"))?,
        plugins, versions: vec![],
    };
    for s in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(folder.join(s))?; }
    let file = folder.join(format!("{stem}.togeda"));
    write_parts(&file, &parts, now_ms())?;
    Ok(file)
}

/// Projects only the working copies hold (the old window never wrote their folder, or it went): each gets a folder
/// in the first root, named after the project, with its .togeda made from the copy. A project in the old window's
/// Trash stays in Trash (the prefs pass marks it). Returns the files made.
pub fn make_missing(old: &Old, t: &super::Targets) -> Vec<PathBuf> {
    let docs = old.data.join("Docs");
    let Some(root) = t.roots.first() else { return vec![] };
    let Ok(rd) = std::fs::read_dir(&docs) else { return vec![] };
    let have = super::project_paths(&t.roots);
    let locals = old.local_projects();
    let folders: Value = std::fs::read(old.data.join("song-folders.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let mut made = vec![];
    let mut ids: Vec<String> = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.ends_with("-comments") && crate::share::is_uuid(n)).collect();
    ids.sort();
    for id in ids {
        if have.contains_key(&id) { continue; }
        let Some(copy) = read(&docs, &id) else { continue };
        let Ok(doc) = copy.doc() else { continue };
        let comments = read(&docs, &format!("{id}-comments")).and_then(|c| c.doc().ok());
        let song = project::read::read_song(project::read::Inputs { doc: &doc, project_id: Some(id.clone()), name_hint: String::new(), comments: None, versions: vec![], plugins: Default::default() });
        let name = locals.iter().find(|p| p.id == id).map(|p| p.name.clone())
            .or_else(|| folders.get(&id).and_then(|f| f.get("name")).and_then(Value::as_str).map(str::to_string))
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| if song.name.trim().is_empty() { "Project".into() } else { song.name.clone() });
        let mut plugins = Default::default();
        add_states_to(old, &doc, &mut plugins);
        let Ok(file) = write_project(root, &id, &name, &doc, comments.as_ref(), plugins) else { continue };
        if let Some(folder) = file.parent() { copy_audio(old, &id, &doc, folder); }
        made.push(file);
    }
    made
}

/// The project's sounds into its Audio Files from the old window's media store (`Media/originals/<sha256>`, the file
/// as it came), for each sound its clips play that the folder doesn't have yet (song-folders.json's `audio` names the
/// ones the old window wrote there). Named as the project names the file.
pub fn copy_audio(old: &Old, id: &str, doc: &LoroDoc, folder: &Path) -> usize {
    let song = project::read::read_song(project::read::Inputs { doc, project_id: None, name_hint: String::new(), comments: None, versions: vec![], plugins: Default::default() });
    let index: Value = std::fs::read(old.data.join("song-folders.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let audio = folder.join("Audio Files");
    let written = |h: &str| index.get(id).and_then(|e| e.get("audio")).and_then(|a| a.get(h)).and_then(Value::as_str).is_some_and(|n| audio.join(n).is_file());
    let mut hashes: Vec<&str> = song.clips.iter().filter_map(|c| c.blob.as_deref()).chain(song.session.clips.iter().filter_map(|c| c.blob.as_deref())).collect();
    hashes.sort();
    hashes.dedup();
    let mut n = 0;
    for h in hashes {
        if !project::schema::is_sha(h) || written(h) { continue; }
        let src = old.data.join("Media").join("originals").join(h);
        if !src.is_file() { continue; }
        let named = song.files.iter().find(|f| f.hash == h).map(|f| f.name.clone()).filter(|n| !n.is_empty());
        let name = project::alt::safe_name(named.as_deref().unwrap_or(h), h);
        let name = if std::path::Path::new(&name).extension().is_some() { name } else { format!("{name}.wav") };
        let dest = audio.join(&name);
        // A file of that name already there is that sound or another one: either way the copy goes beside it.
        let dest = if dest.exists() { audio.join(format!("{h}-{name}")) } else { dest };
        if dest.exists() { continue; }
        if std::fs::create_dir_all(&audio).is_ok() && std::fs::copy(&src, &dest).is_ok() { n += 1; }
    }
    n
}
