//! Stop Sharing (web arrange/stopSharing.ts; Leo 2026-11-09, cloud upload pick 7): the owner takes an online project
//! back to this Mac. First everything it uses that this Mac lacks comes down (audio originals into Audio Files,
//! voice notes into Voice Notes, plug-in settings into the project file), then the server is asked to close the
//! online project (`POST /v1/projects/{id}/stop-sharing`), and only then does the open project become a local one
//! under a new id, in the same file and folder, with its history, comments and named versions (the window keeps
//! playing it). A failure before the server answers leaves the online project as it was and says what failed.
//!
//! The work runs on the app link's runtime (`stop_sharing`) and asks the window, which holds the docs, through a
//! `DocLink` (what the project uses now, a save to prove the file takes writes, the last step); `answer` is the
//! window's side of it. No GPUI here: `crates/app/src/panels/share.rs` is the sheet.
//!
//! Where it differs from the web: the folder doesn't move (the project's file and folder stay where they are, so
//! the app's own id-to-folder index isn't touched); voice notes go into the project's `Voice Notes` folder, which
//! nothing plays yet in this editor; files that can't come down stop the run with their names until the person
//! says to go on without them (`allow_missing`).
use crate::edit::EditDoc;
use crate::share::{hashes_under, is_hash, js_truthy, played_audio, Net};
use project::edit::restore::vv_hex;
use project::types::LocalVersion;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use tokio::sync::{mpsc, oneshot};

/// What the project uses now: audio by hash (with the name Project Audio gives it), voice notes, plug-in settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Need {
    pub audio: BTreeMap<String, String>,
    pub voices: BTreeSet<String>,
    pub settings: BTreeSet<String>,
}

impl Need {
    /// Every audio file the project has (Project Audio's and what clips play, Clip FX steps too), the voice notes on
    /// its comments and the plug-in settings its slots and Clip FX steps use (`projectAudio`, `voiceNotes`,
    /// `usedSettings`).
    pub fn of(song: &loro::LoroDoc, comments: Option<&loro::LoroDoc>) -> Need {
        use loro::ToJson;
        let mut need = Need::default();
        let files = song.get_map("files").get_deep_value().to_json_value();
        for (h, f) in files.as_object().into_iter().flatten() {
            if is_hash(h) && !js_truthy(f.get("deleted")) {
                need.audio.insert(h.clone(), f.get("name").and_then(Value::as_str).unwrap_or("").to_string());
            }
        }
        for h in played_audio(song) { need.audio.entry(h).or_default(); }
        let mut out = BTreeSet::new();
        hashes_under(&song.get_deep_value().to_json_value(), &["sh"], &mut out);
        need.settings = out;
        let mut out = BTreeSet::new();
        if let Some(c) = comments { hashes_under(&c.get_deep_value().to_json_value(), &["h"], &mut out); }
        need.voices = out;
        need
    }
    /// What `brought` hasn't looked at yet.
    fn lacking(&self, b: &Brought) -> bool {
        self.audio.keys().any(|h| !b.audio.contains(h)) || self.voices.iter().any(|h| !b.voices.contains(h)) || self.settings.iter().any(|h| !b.settings_tried.contains(h))
    }
}

/// What came down, and what couldn't.
#[derive(Debug, Default)]
pub struct Brought {
    /// Audio looked at: here already, downloaded, or lost.
    audio: BTreeSet<String>,
    voices: BTreeSet<String>,
    settings_tried: BTreeSet<String>,
    /// Plug-in settings by hash.
    pub settings: BTreeMap<String, Vec<u8>>,
    /// What couldn't be had, in words (each once).
    pub missing: Vec<String>,
    /// The named versions, as versions saved here.
    pub versions: Vec<LocalVersion>,
    /// Each named version's snapshot, to import into the project's own history (so every kept vector is held).
    history: Vec<Vec<u8>>,
    /// Files that came down.
    pub downloaded: usize,
}

/// What the project here keeps of the online one: named versions (and the history behind them) and plug-in settings.
#[derive(Debug, Default)]
pub struct Keep {
    pub versions: Vec<LocalVersion>,
    pub settings: BTreeMap<String, Vec<u8>>,
    pub history: Vec<Vec<u8>>,
}

/// The last step, on the window's thread.
#[derive(Debug)]
pub struct Finish {
    pub id: String,
    pub keep: Keep,
}

/// What the run asks of the window; each carries where its answer goes.
pub enum Ask {
    Need(oneshot::Sender<Need>),
    /// Save the project now, which proves its file takes writes before anything online closes.
    Preflight(oneshot::Sender<Result<(), String>>),
    /// Take in what is kept and save it, still under the online id: the file is ready before the server closes.
    Prepare(Keep, oneshot::Sender<Result<(), String>>),
    Finish(Finish, oneshot::Sender<Result<(), String>>),
}

/// The window's end of the asks, for the run.
#[derive(Clone)]
pub struct DocLink(pub mpsc::UnboundedSender<Ask>);

/// A link and the receiver the window answers from.
pub fn link() -> (DocLink, mpsc::UnboundedReceiver<Ask>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (DocLink(tx), rx)
}

/// The window's answer to one ask (call it on the window's thread, where the project is).
pub fn answer(ask: Ask, doc: &mut EditDoc) {
    match ask {
        Ask::Need(to) => {
            let mut need = Need::of(&doc.ed.doc, doc.ed.comments.as_ref());
            need.settings.retain(|h| !doc.plugin_states().contains_key(h)); // the file keeps these already
            let _ = to.send(need);
        }
        Ask::Preflight(to) => { let _ = to.send(doc.save().map_err(|e| e.to_string())); } // a real write, even when clean: an unwritable folder fails before the close
        Ask::Prepare(k, to) => { let _ = to.send(keep(doc, k).and_then(|()| doc.save().map_err(|e| e.to_string()))); }
        Ask::Finish(f, to) => { let _ = to.send(finish(doc, f)); }
    }
}

/// The project is local now: the settings that came down go into the file, the named versions join its own, the file
/// gets the new id and is saved.
pub fn finish(doc: &mut EditDoc, f: Finish) -> Result<(), String> {
    keep(doc, f.keep)?;
    doc.set_project_id(f.id);
    doc.save().map_err(|e| e.to_string())
}

/// Takes `k` into the project (again is harmless): the versions' snapshots join its history, so a kept version vector
/// is never one the doc lacks the operations for.
fn keep(doc: &mut EditDoc, k: Keep) -> Result<(), String> {
    let mut changed = false;
    for bytes in &k.history {
        let before = doc.ed.doc.oplog_vv();
        doc.ed.doc.import(bytes).map_err(|e| format!("a version's history: {e}"))?;
        changed |= before != doc.ed.doc.oplog_vv();
    }
    if changed { doc.ed.remote_changed(); doc.dirty = true; }
    doc.add_plugin_states(k.settings);
    doc.versions = crate::versions::merge(std::mem::take(&mut doc.versions), k.versions);
    doc.dirty = true;
    Ok(())
}

fn gone() -> StopError { StopError::Failed("The project was closed in this window.".into()) }
impl DocLink {
    async fn need(&self) -> Result<Need, StopError> {
        let (tx, rx) = oneshot::channel();
        self.0.send(Ask::Need(tx)).map_err(|_| gone())?;
        rx.await.map_err(|_| gone())
    }
    async fn preflight(&self) -> Result<(), StopError> {
        let (tx, rx) = oneshot::channel();
        self.0.send(Ask::Preflight(tx)).map_err(|_| gone())?;
        rx.await.map_err(|_| gone())?.map_err(|e| StopError::Failed(format!("Togeda couldn't save the project on this Mac first ({e}).")))
    }
    async fn prepare(&self, k: Keep) -> Result<(), StopError> {
        let (tx, rx) = oneshot::channel();
        self.0.send(Ask::Prepare(k, tx)).map_err(|_| gone())?;
        rx.await.map_err(|_| gone())?.map_err(|e| StopError::Failed(format!("Togeda couldn't save the project on this Mac first ({e}).")))
    }
    async fn finish(&self, f: Finish) -> Result<(), StopError> {
        let (tx, rx) = oneshot::channel();
        self.0.send(Ask::Finish(f, tx)).map_err(|_| StopError::Closed("the window closed first".into()))?;
        rx.await.map_err(|_| StopError::Closed("the window closed first".into()))?.map_err(StopError::Closed)
    }
}

/// Why it didn't finish, in words for the sheet.
#[derive(Clone, Debug, PartialEq)]
pub enum StopError {
    /// No connection, or the services didn't answer: the online project is as it was.
    Offline,
    /// These couldn't come down; nothing was closed. Go on without them with `allow_missing`.
    Missing(Vec<String>),
    /// Something failed before the server closed the project: it is as it was.
    Failed(String),
    /// The close request got no clear answer and the server can't say either way: the online project may be closed.
    Unknown,
    /// The server closed the online project, but the project here couldn't be finished.
    Closed(String),
}

impl StopError {
    fn of(e: sync::Error) -> StopError {
        match e {
            sync::Error::Http { status: 403, .. } => StopError::Failed("Only the owner can stop sharing.".into()),
            sync::Error::Http { status, message } if status != 401 && status < 500 => StopError::Failed(message),
            sync::Error::NeedReload => StopError::Failed("This Togeda is older than its services. Update Togeda first.".into()),
            sync::Error::Io(e) => StopError::Failed(e),
            _ => StopError::Offline,
        }
    }
    pub fn text(&self) -> String {
        match self {
            StopError::Offline => "There's no connection now. The project is still online and unchanged; try again when there is.".into(),
            StopError::Missing(m) => format!("Can't copy {} to this Mac. The project is still online; Stop Sharing Anyway goes on without {}.", list(m), if m.len() == 1 { "it" } else { "them" }),
            StopError::Unknown => "Togeda couldn't tell whether the online project was closed (the services didn't answer). The project is unchanged on this Mac. Check the project's sharing in Projects before you try again.".into(),
            StopError::Failed(e) => format!("Couldn't stop sharing: {} The project is still online.", end(e)),
            StopError::Closed(e) => format!("The online project is closed, but Togeda couldn't finish the project on this Mac: {} It stays open here; save it again with File › Save.", end(e)),
        }
    }
}
fn end(s: &str) -> String { if s.ends_with('.') || s.ends_with('!') || s.ends_with('?') { s.to_string() } else { format!("{s}.") } }
fn list(m: &[String]) -> String {
    match m { [a] => a.clone(), [a, b] => format!("{a} and {b}"), [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()), [] => String::new() }
}

/// What to run.
#[derive(Clone, Debug)]
pub struct StopOpts {
    /// The online project's id (the open project's).
    pub project: String,
    pub user: String,
    /// The folders the project's audio is in (`trackcopy::audio_dirs`); files come down into the first.
    pub dirs: Vec<PathBuf>,
    /// The online copy is deleted at the next cleanup instead of waiting 30 days in Trash.
    pub delete_now: bool,
    /// Go on although some files couldn't come down.
    pub allow_missing: bool,
}

/// What the run made.
#[derive(Clone, Debug, PartialEq)]
pub struct Stopped {
    /// The project's new id on this Mac.
    pub id: String,
    /// Audio files, voice notes and plug-in settings that couldn't come down and were left.
    pub left: Vec<String>,
}

impl Stopped {
    /// The line after it worked.
    pub fn line(&self, delete_now: bool) -> String {
        let mut s = format!("Stopped sharing. The project is only on this Mac now; the online copy {}.", if delete_now { "is deleted" } else { "is in Trash for 30 days" });
        if !self.left.is_empty() { s += &format!(" Couldn't copy {}.", list(&self.left)); }
        s
    }
}

fn clean_name(name: &str, hash: &str) -> String {
    let n: String = name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '\0') && !c.is_control()).collect();
    let n = n.trim().trim_start_matches('.').to_string();
    if n.is_empty() { hash[..12].to_string() } else { n }
}
/// A free file name in `dir` for `name` ("kick.wav", then "kick 2.wav").
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') { Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")), _ => (name.to_string(), String::new()) };
    (1..).map(|k| dir.join(if k == 1 { name.to_string() } else { format!("{stem} {k}{ext}") })).find(|p| !p.exists()).expect("a free name")
}

struct Run<'a> {
    net: &'a Net,
    o: &'a StopOpts,
    /// Audio on this Mac, by hash.
    have: HashSet<String>,
    b: Brought,
}

impl Run<'_> {
    /// The file `hash` into `dest` (a temporary name first), checked against its hash.
    async fn fetch(&self, hash: &str, dest: &Path) -> Result<(), String> {
        let tokens = self.net.api.download_tokens(&self.o.project, &[hash.to_string()]).await.map_err(|e| e.to_string())?;
        let token = tokens.tokens.get(hash).ok_or("the server has no copy")?;
        let part = dest.with_file_name(format!(".{hash}.part"));
        let got = self.net.edge.download(hash, token, &part).await;
        let checked = match got {
            Ok(_) => { let p = part.clone(); tokio::task::spawn_blocking(move || project::audio::sha256_file(&p)).await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())) }
            Err(e) => Err(e.to_string()),
        };
        match checked {
            Ok((h, _)) if h == hash => std::fs::rename(&part, dest).map_err(|e| e.to_string()),
            other => { let _ = std::fs::remove_file(&part); Err(other.err().unwrap_or_else(|| "the file didn't arrive whole".into())) }
        }
    }

    /// Brings down whatever `need` has that wasn't looked at yet. Failures go to `missing`.
    async fn gather(&mut self, need: &Need, say: &impl Fn(String)) -> Result<(), StopError> {
        let audio_dir = self.o.dirs.first().cloned().ok_or_else(|| StopError::Failed("The project has no folder.".into()))?;
        let voice_dir = audio_dir.parent().map(|p| p.join("Voice Notes")).unwrap_or_else(|| audio_dir.join("Voice Notes"));
        for (hash, name) in &need.audio {
            if !self.b.audio.insert(hash.clone()) || self.have.contains(hash) { continue; }
            say(format!("Copying audio to this Mac: {}…", self.b.downloaded + 1));
            std::fs::create_dir_all(&audio_dir).map_err(|e| StopError::Failed(format!("Couldn't make Audio Files: {e}.")))?;
            let dest = free_name(&audio_dir, &clean_name(name, hash));
            match self.fetch(hash, &dest).await {
                Ok(()) => { self.have.insert(hash.clone()); self.b.downloaded += 1; }
                Err(_) => self.lose(if name.is_empty() { "an untitled audio file".into() } else { name.clone() }),
            }
        }
        for hash in &need.voices {
            if !self.b.voices.insert(hash.clone()) { continue; }
            let dest = voice_dir.join(hash);
            if dest.exists() { continue; }
            say("Copying voice notes to this Mac…".into());
            let made = std::fs::create_dir_all(&voice_dir).map_err(|e| e.to_string());
            if made.is_err() || self.fetch(hash, &dest).await.is_err() { self.lose("a voice note".into()); }
        }
        for hash in &need.settings {
            if !self.b.settings_tried.insert(hash.clone()) { continue; }
            say("Copying plug-in settings…".into());
            match self.net.api.fx_state(&self.o.project, hash).await {
                Ok(bytes) if project::audio::sha256_hex(&bytes) == *hash => { self.b.settings.insert(hash.clone(), bytes); }
                _ => self.lose("plug-in settings".into()),
            }
        }
        Ok(())
    }
    fn lose(&mut self, what: String) { if !self.b.missing.contains(&what) { self.b.missing.push(what); } }

    /// The named versions, each as a version saved here (the project's version vector at it). One that can't be read
    /// is tried again, then counts as missing: the history doesn't recreate its name.
    async fn versions(&mut self) -> Result<(), StopError> {
        let list = self.net.api.versions(&self.o.project).await.map_err(StopError::of)?;
        for v in list.into_iter().filter(|v| v.kind == "named" && v.name.as_deref().is_some_and(|n| !n.is_empty())) {
            let name = v.name.clone().unwrap_or_default();
            let mut got = None;
            for _ in 0..3 {
                let Ok(bytes) = self.net.api.version_snapshot(&self.o.project, &v.id).await else { continue };
                let doc = loro::LoroDoc::new();
                if doc.import(&bytes).is_ok() { got = Some((vv_hex(&doc), bytes)); break; }
            }
            match got {
                Some((vv, bytes)) => { self.b.history.push(bytes); self.b.versions.push(LocalVersion { id: v.id.clone(), kind: "named".into(), name: Some(name), at: v.at as f64, by: v.authors.first().cloned().unwrap_or_else(|| self.o.user.clone()), vv, deleted: false, ed: None }); }
                None => self.lose(format!("the version “{name}”")),
            }
        }
        Ok(())
    }
}

/// Stop Sharing, start to end. `say` gets each step in words.
pub async fn stop_sharing(net: &Net, o: &StopOpts, link: &DocLink, say: impl Fn(String)) -> Result<Stopped, StopError> {
    let dirs = o.dirs.clone();
    let have: HashSet<String> = tokio::task::spawn_blocking(move || crate::share::audio_index(&dirs).into_keys().collect()).await.map_err(|e| StopError::Failed(e.to_string()))?;
    let mut run = Run { net, o, have, b: Brought::default() };
    say("Copying the project's versions…".into());
    run.versions().await?;
    // Files first, round after round until the project uses nothing that wasn't looked at: a collaborator may add a
    // clip meanwhile.
    let mut asked: BTreeSet<String> = BTreeSet::new();
    let mut stable = false;
    for _ in 0..10 {
        let need = link.need().await?;
        if !need.lacking(&run.b) && run.b.missing.iter().all(|m| asked.contains(m)) { stable = true; break; }
        run.gather(&need, &say).await?;
        let fresh: Vec<String> = run.b.missing.iter().filter(|m| !asked.contains(*m)).cloned().collect();
        if !fresh.is_empty() {
            if !o.allow_missing { return Err(StopError::Missing(run.b.missing.clone())); }
            asked.extend(fresh);
        }
    }
    if !stable { return Err(StopError::Failed("The project kept changing while it was copied. Try again in a moment.".into())); }
    say("Saving the project on this Mac…".into());
    link.preflight().await?;
    // One last look: an edit that came in while the file was saved.
    if link.need().await?.lacking(&run.b) { return Err(StopError::Failed("Someone kept editing the project while it was copied. Nothing was closed; try again.".into())); }
    // The file takes the history, versions and settings now (as the web prepares the new local project first), so
    // what is left after the server closes is only the new id.
    say("Keeping the versions and settings on this Mac…".into());
    link.prepare(Keep { versions: run.b.versions.clone(), settings: run.b.settings.clone(), history: std::mem::take(&mut run.b.history) }).await?;
    say("Closing the online project…".into());
    if let Err(e) = net.api.stop_sharing(&o.project, o.delete_now).await.map_err(StopError::of) {
        if e != StopError::Offline { return Err(e); }
        // No clear answer: the request may have gone through. Ask the server before saying anything.
        match net.api.project(&o.project).await {
            Err(sync::Error::Http { status: 404 | 410, .. }) => {} // gone for us: it closed
            _ => return Err(StopError::Unknown),
        }
    }
    // The server has closed it. Whatever a collaborator added since the last look is fetched if it still can be; the
    // rest is said as left.
    let mut late = Keep::default();
    if let Ok(need) = link.need().await {
        if need.lacking(&run.b) {
            say("Copying the last changes…".into());
            let before: BTreeSet<String> = run.b.settings.keys().cloned().collect();
            // The project is already closed, so a failure here can't stop it: it is said as left instead.
            if run.gather(&need, &say).await.is_err() { run.lose("the last changes since the check (they couldn't be copied)".into()); }
            late.settings = run.b.settings.iter().filter(|(h, _)| !before.contains(*h)).map(|(h, b)| (h.clone(), b.clone())).collect();
        }
    }
    let id = crate::share::new_id();
    say("Making the project local…".into());
    let Run { b, .. } = run;
    link.finish(Finish { id: id.clone(), keep: late }).await?;
    Ok(Stopped { id, left: b.missing })
}

/// Notes the project in the app's state: listed as a project on this Mac under `id`, and no clean copy of the old id
/// kept as its online one.
pub async fn note_in_app(client: &applink::Client, old: &str, id: &str, name: &str, at: f64) {
    let Ok(state) = client.app_state().await else { return }; // a failed read never replaces the lists
    let get = |k: &str| state.get(k).map(String::as_str);
    let _ = client.app_state_set(crate::share::LOCAL_KEY, Some(crate::share::with_local(get(crate::share::LOCAL_KEY), id, name, at))).await;
    if let Some(shared) = crate::share::without_shared(get(crate::share::SHARED_KEY), old) { let _ = client.app_state_set(crate::share::SHARED_KEY, Some(shared)).await; }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::extract::{Request, State};
    use axum::http::{Method, StatusCode};
    use axum::response::{IntoResponse, Response};
    use loro::{ExportMode, LoroDoc};
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use sync::{Api, Credentials, Edge};

    const P: &str = "11111111-1111-4111-8111-111111111111";

    /// A fake api and media edge: the project's versions, the bytes behind each hash (a hash it lacks has no token),
    /// plug-in settings, and a log of every call.
    #[derive(Default)]
    struct Srv {
        log: Mutex<Vec<(String, String, Value)>>,
        blobs: Mutex<BTreeMap<String, Vec<u8>>>,
        settings: Mutex<BTreeMap<String, Vec<u8>>>,
        version: Mutex<Vec<u8>>,
        /// Stop Sharing answers this status.
        stop: Mutex<u16>,
        /// The project's own address answers 404 (it was closed).
        closed: Mutex<bool>,
    }

    async fn handle(State(s): State<Arc<Srv>>, req: Request) -> Response {
        let (method, path) = (req.method().clone(), req.uri().path().to_string());
        let headers = req.headers().clone();
        let bytes = to_bytes(req.into_body(), 64 << 20).await.unwrap().to_vec();
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        s.log.lock().unwrap().push((method.to_string(), path.clone(), body.clone()));
        let err = |code: u16, msg: &str| (StatusCode::from_u16(code).unwrap(), axum::Json(json!({ "error": msg }))).into_response();
        let part: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        match (method, part.as_slice()) {
            // The media edge takes the download token alone.
            (Method::GET, [hash]) if hash.len() == 64 => {
                if headers.get("x-media-token").and_then(|v| v.to_str().ok()) != Some("tok") { return err(403, "no token"); }
                match s.blobs.lock().unwrap().get(*hash) { Some(b) => b.clone().into_response(), None => err(404, "no file") }
            }
            _ if headers.get("x-dev-user").is_none() => err(401, "sign in"),
            (Method::GET, ["v1", "projects", _, "versions"]) => axum::Json(json!({ "versions": [
                { "id": "v1", "kind": "named", "name": "Mix 1", "at": 5000, "seq": 1, "authors": ["anna"] },
                { "id": "v2", "kind": "auto", "at": 6000, "seq": 2 }] })).into_response(),
            (Method::GET, ["v1", "projects", _, "versions", _, "snapshot"]) => s.version.lock().unwrap().clone().into_response(),
            (Method::POST, ["v1", "blobs", "tokens"]) => {
                let have = s.blobs.lock().unwrap();
                let tokens: serde_json::Map<String, Value> = body["hashes"].as_array().unwrap().iter().filter_map(|h| h.as_str()).filter(|h| have.contains_key(*h)).map(|h| (h.to_string(), json!("tok"))).collect();
                axum::Json(json!({ "expires": 9_999_999_999u64, "tokens": tokens })).into_response()
            }
            (Method::GET, ["v1", "projects", _, "fx-states", hash]) => match s.settings.lock().unwrap().get(*hash) { Some(b) => b.clone().into_response(), None => err(404, "no settings") },
            (Method::GET, ["v1", "projects", _]) => if *s.closed.lock().unwrap() { err(404, "no project") } else { err(503, "busy") },
            (Method::POST, ["v1", "projects", _, "stop-sharing"]) => match *s.stop.lock().unwrap() {
                0 | 204 => StatusCode::NO_CONTENT.into_response(),
                code => err(code, "only the owner can do that"),
            },
            _ => err(404, "no such route"),
        }
    }

    async fn stack() -> (Net, Arc<Srv>) {
        let s = Arc::new(Srv::default());
        let app = axum::Router::new().fallback(handle).with_state(s.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let creds = Credentials::dev("anna");
        let net = Net { api: Api::new(url.clone(), creds.clone()).without_backoff(), edge: Edge::new(url), relay: "ws://fake/v1".into(), origin: None, credentials: creds, transport: Arc::new(sync::WsTransport), wait: Duration::from_secs(10) };
        (net, s)
    }

    struct World {
        dir: tempfile::TempDir,
        doc: EditDoc,
        setting: String,
        voice: String,
        version_vv: String,
        then: loro::VersionVector,
    }

    /// An online project: the fixture's two sounds are here; one more audio file, a file the server lost, plug-in
    /// settings and a voice note are only online; the server keeps one named version.
    async fn world(s: &Srv) -> World {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let mut doc = EditDoc::open(&file, "anna").unwrap();
        doc.set_project_id(P.into());
        let hash = |b: &[u8]| project::audio::sha256_hex(b);
        let (remote, setting, voice) = (hash(b"remote audio"), hash(b"plug-in settings"), hash(b"voice note"));
        let lost = "e".repeat(64);
        s.blobs.lock().unwrap().extend([(remote.clone(), b"remote audio".to_vec()), (voice.clone(), b"voice note".to_vec())]);
        s.settings.lock().unwrap().insert(setting.clone(), b"plug-in settings".to_vec());
        let files = doc.ed.doc.get_map("files");
        files.insert(&remote, project::edit::lv(&json!({ "name": "remote.wav" }))).unwrap();
        files.insert(&lost, project::edit::lv(&json!({ "name": "lost.wav" }))).unwrap();
        doc.ed.doc.get_map("meta").insert("sh", setting.as_str()).unwrap();
        let comments = LoroDoc::new();
        let c = comments.get_map("comments").insert_container("k1", loro::LoroMap::new()).unwrap();
        c.insert("voice", project::edit::lv(&json!({ "h": voice }))).unwrap();
        comments.commit();
        doc.ed.comments = Some(comments);
        doc.ed.doc.commit();
        doc.dirty = true;
        doc.save().unwrap();
        let then = LoroDoc::new();
        then.get_map("meta").insert("name", "Night Drive").unwrap();
        then.commit();
        *s.version.lock().unwrap() = then.export(ExportMode::Snapshot).unwrap();
        World { dir, doc, setting, voice, version_vv: vv_hex(&then), then: then.oplog_vv() }
    }

    fn opts(w: &World, delete_now: bool, allow_missing: bool) -> StopOpts {
        StopOpts { project: P.into(), user: "anna".into(), dirs: crate::trackcopy::audio_dirs(&w.doc.path), delete_now, allow_missing }
    }

    /// Runs Stop Sharing with the window answering from `w.doc`.
    async fn run(net: &Net, w: &mut World, o: StopOpts) -> Result<Stopped, StopError> {
        let (link, mut rx) = link();
        let work = async move { stop_sharing(net, &o, &link, |_| {}).await };
        let doc = &mut w.doc;
        let window = async { while let Some(ask) = rx.recv().await { answer(ask, doc); } };
        let (r, ()) = tokio::join!(work, window);
        r
    }

    fn stops(s: &Srv) -> Vec<Value> {
        s.log.lock().unwrap().iter().filter(|(m, p, _)| m == "POST" && p.ends_with("/stop-sharing")).map(|(_, _, b)| b.clone()).collect()
    }

    #[tokio::test]
    async fn everything_comes_down_before_the_project_turns_local() {
        let (net, s) = stack().await;
        let mut w = world(&s).await;
        let o = opts(&w, false, true);
        let done = run(&net, &mut w, o).await.unwrap();
        // The file the server lost is left, in words; the rest is here.
        assert_eq!(done.left, vec!["lost.wav".to_string()]);
        assert!(done.line(false).contains("in Trash for 30 days") && done.line(false).contains("Couldn't copy lost.wav."), "{}", done.line(false));
        assert!(done.line(true).contains("is deleted"));
        let audio = w.dir.path().join("Night Drive/Audio Files");
        assert_eq!(std::fs::read(audio.join("remote.wav")).unwrap(), b"remote audio");
        assert!(!audio.join(".").read_dir().unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".part")));
        assert_eq!(std::fs::read(w.dir.path().join("Night Drive/Voice Notes").join(&w.voice)).unwrap(), b"voice note");
        assert_eq!(w.doc.plugin_states().get(&w.setting).map(Vec::as_slice), Some(&b"plug-in settings"[..]));
        // The server was asked once, to keep the online copy in Trash.
        assert_eq!(stops(&s), vec![json!({ "delete": false })]);
        // The project is local now: a new id, in the same file, with the named version marked in its history.
        assert!(crate::share::is_uuid(&done.id) && done.id != P);
        let again = EditDoc::open(&w.doc.path, "anna").unwrap();
        assert_eq!(again.project_id(), Some(done.id.as_str()));
        assert_eq!(w.doc.path, w.dir.path().join("Night Drive/Night Drive.togeda"));
        assert_eq!(again.plugin_states().get(&w.setting).map(Vec::as_slice), Some(&b"plug-in settings"[..]));
        let named: Vec<(&str, f64, &str)> = again.versions.iter().filter(|v| v.kind == "named").map(|v| (v.name.as_deref().unwrap_or(""), v.at, v.vv.as_str())).collect();
        assert_eq!(named, vec![("Mix 1", 5000.0, w.version_vv.as_str())]);
        assert!(again.ed.comments.as_ref().is_some_and(|c| !c.get_map("comments").is_empty()), "the comments stay");
        // The version's own operations are held now, so its vector is one the history can open.
        assert!(matches!(again.ed.doc.oplog_vv().partial_cmp(&w.then), Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)), "the version's history is imported");
        // The doc it still has is the project's history, not a fresh start.
        assert!(again.song().tracks.len() >= 3);
    }

    #[tokio::test]
    async fn files_that_cant_come_down_stop_it_until_the_person_says_go_on() {
        let (net, s) = stack().await;
        let mut w = world(&s).await;
        let o = opts(&w, false, false);
        let e = run(&net, &mut w, o).await.unwrap_err();
        assert_eq!(e, StopError::Missing(vec!["lost.wav".into()]));
        assert!(e.text().contains("Can't copy lost.wav") && e.text().contains("still online"), "{}", e.text());
        // Nothing closed and nothing changed: the project keeps its online id.
        assert!(stops(&s).is_empty());
        assert_eq!(w.doc.project_id(), Some(P));
        assert_eq!(EditDoc::open(&w.doc.path, "anna").unwrap().project_id(), Some(P));
    }

    #[tokio::test]
    async fn a_refusal_leaves_the_online_project_untouched_and_says_why() {
        let (net, s) = stack().await;
        let mut w = world(&s).await;
        *s.stop.lock().unwrap() = 403;
        let o = opts(&w, true, true);
        let e = run(&net, &mut w, o).await.unwrap_err();
        assert_eq!(e, StopError::Failed("Only the owner can stop sharing.".into()));
        assert_eq!(e.text(), "Couldn't stop sharing: Only the owner can stop sharing. The project is still online.");
        assert_eq!(stops(&s), vec![json!({ "delete": true })], "Delete Now is what was asked");
        assert_eq!(w.doc.project_id(), Some(P));
        assert_eq!(EditDoc::open(&w.doc.path, "anna").unwrap().project_id(), Some(P));
    }

    #[tokio::test]
    async fn a_close_with_no_clear_answer_is_checked_with_the_server() {
        let (net, s) = stack().await;
        let mut w = world(&s).await;
        *s.stop.lock().unwrap() = 500;
        *s.closed.lock().unwrap() = true;
        let o = opts(&w, false, true);
        let done = run(&net, &mut w, o).await.unwrap();
        assert_eq!(EditDoc::open(&w.doc.path, "anna").unwrap().project_id(), Some(done.id.as_str()), "it closed, so the project is local");
        // Not knowing is said as not knowing, and nothing here changes its id.
        let (net, s) = stack().await;
        let mut w = world(&s).await;
        *s.stop.lock().unwrap() = 500;
        let o = opts(&w, false, true);
        let e = run(&net, &mut w, o).await.unwrap_err();
        assert_eq!(e, StopError::Unknown);
        assert!(!e.text().contains("still online and unchanged"));
        assert_eq!(w.doc.project_id(), Some(P));
    }

    #[tokio::test]
    async fn no_connection_is_said_before_anything_changes() {
        let (mut net, s) = stack().await;
        let mut w = world(&s).await;
        net.api = Api::new("http://127.0.0.1:9", Credentials::dev("anna")).without_backoff();
        let o = opts(&w, false, true);
        let e = run(&net, &mut w, o).await.unwrap_err();
        assert_eq!(e, StopError::Offline);
        assert!(e.text().contains("still online and unchanged"));
        assert_eq!(w.doc.project_id(), Some(P));
    }

    #[test]
    fn the_app_remembers_a_local_project_and_forgets_its_online_copy() {
        let list = json!([{ "id": "a", "name": "Other", "at": 1 }]).to_string();
        let out: Value = serde_json::from_str(&crate::share::with_local(Some(&list), "b", "Night Drive", 7.0)).unwrap();
        assert_eq!(out, json!([{ "id": "a", "name": "Other", "at": 1 }, { "id": "b", "name": "Night Drive", "at": 7.0 }]));
        let again: Value = serde_json::from_str(&crate::share::with_local(Some(&out.to_string()), "b", "Renamed", 9.0)).unwrap();
        assert_eq!(again.as_array().unwrap().len(), 2, "listed once");
        assert_eq!(serde_json::from_str::<Value>(&crate::share::with_local(None, "b", "N", 1.0)).unwrap(), json!([{ "id": "b", "name": "N", "at": 1.0 }]));
        let shared = crate::share::with_shared(None, "old", "copy");
        let left: Value = serde_json::from_str(&crate::share::without_shared(Some(&shared), "old").unwrap()).unwrap();
        assert_eq!(left, json!({}));
        assert_eq!(crate::share::without_shared(Some(&shared), "nope"), None);
    }

    #[test]
    fn what_the_project_uses_is_read_from_its_docs() {
        let song = LoroDoc::new();
        let (a, b, c) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
        let files = song.get_map("files");
        files.insert(&a, project::edit::lv(&json!({ "name": "kick.wav" }))).unwrap();
        files.insert(&b, project::edit::lv(&json!({ "name": "gone.wav", "deleted": 1 }))).unwrap();
        let clip = song.get_map("clips").insert_container("c1", loro::LoroMap::new()).unwrap();
        clip.insert("blob", c.as_str()).unwrap();
        song.get_map("meta").insert("sh", "d".repeat(64).as_str()).unwrap();
        song.commit();
        let need = Need::of(&song, None);
        assert_eq!(need.audio, BTreeMap::from([(a, "kick.wav".to_string()), (c, String::new())]));
        assert_eq!(need.settings, BTreeSet::from(["d".repeat(64)]));
        assert!(need.voices.is_empty());
        assert_eq!(clean_name("a/b:c.wav", &"f".repeat(64)), "abc.wav");
        assert_eq!(clean_name("  ", &"f".repeat(64)), "f".repeat(12));
    }
}
