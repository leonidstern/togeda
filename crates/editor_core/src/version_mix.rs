//! A mix with every named version (Leo 2026-11-30, B4; web main.tsx `versionMix`, `onlineMixWanted`, listen/player.ts):
//! in the Togeda window a named version saved of an online project (Save Version…, and Put Online, which saves one
//! called "Put Online") gets its mix: made by the app as a review's is (`review::prepare`), uploaded to the project and
//! kept on the version (`PUT /v1/projects/{id}/versions/{v}/mix`), so the browser's listen view plays the newest and
//! Versions › Listen each one. The version goes to the server first (its time and version vector, as a version saved
//! offline does), since a version here lives in the project file. Listen in the window plays a version's mix to this
//! person only, read-only, the way Preview plays a version. Draws nothing.
use crate::review::{self, Mix};
use crate::share::{self, Net, PutError};
use project::edit::{Editor, Env};
use project::types::{LocalVersion, Song};
use project::Project;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use sync::api::NewVersion;

/// The named version Put Online saves.
pub const PUT_ONLINE: &str = "Put Online";

/// The server's copy of a version saved here: a new id (the api takes only UUIDs; this Mac's ids aren't), the same
/// name, time and version vector.
pub fn new_version(v: &LocalVersion) -> NewVersion {
    NewVersion { name: v.name.clone().unwrap_or_default(), id: Some(share::new_id()), at: Some(v.at), vv: Some(v.vv.clone()), ..Default::default() }
}

/// Saves `v` on the server and returns its id there. "Not here yet" (409: the relay hasn't passed every edit it names
/// on yet) is tried again for about half a minute.
pub async fn save_on_server(net: &Net, project: &str, v: &LocalVersion) -> Result<String, PutError> {
    let new = new_version(v);
    let mut i = 0;
    loop {
        match net.api.create_version(project, &new).await {
            Ok(id) => return Ok(id),
            Err(sync::Error::Http { status: 409, .. }) if i < 15 => { i += 1; tokio::time::sleep(Duration::from_secs(2)).await; }
            Err(e) => return Err(PutError::of(e)),
        }
    }
}

/// Uploads the mix, waits until the server has checked it, and keeps it on the server's version `version`.
pub async fn send(net: &Net, project: &str, version: &str, mix: &Mix, base: &Value, say: impl Fn(String)) -> Result<(), PutError> {
    say("Uploading the mix…".into());
    review::upload(net, project, mix).await?;
    say("Checking the upload…".into());
    review::wait_ready(net, project, &mix.hash).await?;
    say("Saving…".into());
    net.api.put_version_mix(project, version, &review::version_mix_body(mix, review::with_sync(base.clone(), mix))).await.map_err(PutError::of)
}

/// The line when a version's mix couldn't be made (the version itself is saved either way).
pub fn failed_line(name: &str, why: &str) -> String { format!("“{name}” was saved without its mix for listening: {why}.") }

/// Which versions here have a mix on the server, by this Mac's id: the server's id for each. A version is the same one
/// when its name and time match (the server keeps the time to the millisecond).
pub fn with_mix(local: &[LocalVersion], server: &[sync::api::Version]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for v in local.iter().filter(|v| !v.deleted && v.kind != "auto") {
        let name = v.name.clone().unwrap_or_default();
        if let Some(s) = server.iter().find(|s| s.mix && s.name.clone().unwrap_or_default() == name && (s.at as f64 - v.at).abs() < 1000.0) {
            out.insert(v.id.clone(), s.id.clone());
        }
    }
    out
}

/// A version's mix as the server keeps it: the file's hash and how long it is (seconds).
pub fn mix_of(v: &Value) -> Option<(String, f64)> {
    let hash = v.get("hash")?.as_str()?.to_string();
    (hash.len() == 64).then_some((hash, v.get("duration").and_then(Value::as_f64).unwrap_or(0.0)))
}

/// Brings the mix of the server's version `version` into `dir` (kept there by its hash, so a second Listen reads it
/// again): its path, hash and length in seconds.
pub async fn fetch_mix(net: &Net, project: &str, version: &str, dir: &Path) -> Result<(PathBuf, String, f64), String> {
    let got = net.api.mix(project, Some(version)).await.map_err(|e| e.to_string())?;
    let (hash, duration) = got.as_ref().and_then(mix_of).ok_or("this version has no mix")?;
    let path = dir.join(format!("{hash}.m4a"));
    if !path.exists() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        crate::originals::fetch(net, project, &hash, &path).await?;
    }
    Ok((path, hash, duration))
}

/// What Listen plays and draws: a project of one track, "Mix", holding the mix from the start (`frames` at 48 kHz).
pub fn listen_song(hash: &str, frames: f64, bpm: f64) -> (Rc<Song>, Project) {
    let doc = loro::LoroDoc::new();
    let meta = doc.get_map("meta");
    let _ = meta.insert("bpm", if bpm > 0.0 { bpm } else { 120.0 });
    let _ = meta.insert("rate", 48000);
    doc.commit();
    let mut e = Editor::new(doc, None, "listen", Env::real());
    crate::import::place_audio(&mut e, &[(hash.to_string(), frames.max(1.0).round(), "Mix".into())], None, None, 0.0, false);
    e.commit();
    let song = e.song();
    let tl = song.timeline();
    (song, tl)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lv(id: &str, name: &str, at: f64, kind: &str) -> LocalVersion { LocalVersion { id: id.into(), kind: kind.into(), name: Some(name.into()), at, vv: "00".into(), ..Default::default() } }
    fn sv(id: &str, name: &str, at: i64, mix: bool) -> sync::api::Version {
        sync::api::Version { id: id.into(), kind: "named".into(), name: Some(name.into()), note: None, summary: String::new(), at, seq: 0, authors: vec![], mix }
    }

    #[test]
    fn a_version_here_finds_its_mix_on_the_server_by_name_and_time() {
        let local = [lv("a", "Verse done", 1_000_500.0, "named"), lv("b", "Put Online", 2_000_000.0, "named"), lv("c", "Old", 5.0, "named")];
        let server = [sv("s1", "Verse done", 1_000_500, true), sv("s2", "Put Online", 2_000_000, false), sv("s3", "Old", 900_000, true)];
        let m = with_mix(&local, &server);
        assert_eq!(m.get("a").map(String::as_str), Some("s1"));
        assert!(!m.contains_key("b") && !m.contains_key("c"));
    }

    #[test]
    fn the_server_gets_a_uuid_with_the_versions_time_and_vector() {
        let n = new_version(&lv("x", "Mix 1", 7.0, "named"));
        assert!(share::is_uuid(n.id.as_deref().unwrap()));
        assert_eq!((n.name.as_str(), n.at, n.vv.as_deref()), ("Mix 1", Some(7.0), Some("00")));
    }

    #[test]
    fn listen_plays_one_track_with_the_mix() {
        let h = "a".repeat(64);
        let (song, tl) = listen_song(&h, 96000.0, 100.0);
        assert_eq!(song.tracks.len(), 1);
        assert_eq!(song.clips.len(), 1);
        assert_eq!(song.clips[0].blob.as_deref(), Some(h.as_str()));
        assert_eq!(tl.tracks.len(), 1);
        assert_eq!(mix_of(&serde_json::json!({ "hash": h, "duration": 2.0 })), Some((h.clone(), 2.0)));
        assert_eq!(mix_of(&serde_json::json!({ "hash": "short" })), None);
    }
}
