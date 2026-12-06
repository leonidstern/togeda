//! What an online project keeps in step with the server besides its doc (web media/index.ts `queueUpload`, arrange/
//! fxstates.ts `storeFxState`/`loadFxState`): the audio it uses goes up when it isn't there, and the plug-in settings
//! its inserts point at go up and come down by their hash. Draws nothing; the window's side is crates/app/src/online.rs.
//!
//! - Audio added after a project went online (an import, a take, a render) is claimed and sent from Audio Files
//!   (`to_upload`, `upload_files`). Uploads the old page queued under Kept "upload:<project>/<hash>" are read too
//!   (`kept_uploads`) and dropped once they are on the server.
//! - Settings: `unsent_states` go up (`put_states`), `missing_states` (a remote edit pointed a slot at settings this Mac
//!   lacks) come down (`fetch_states`).
use crate::share::Net;
use project::types::Song;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use sync::api::{BlobStatus, ClaimAnswer, FileClaim};

/// A file hash as the project names them (SHA-256, 64 lowercase hex), so safe as a file name.
pub(crate) fn hash_ok(h: &str) -> bool { h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) }

/// The files the project plays (arrangement and Session View clips), once each.
pub fn used_blobs(song: &Song) -> Vec<String> {
    let mut v: Vec<String> = song.clips.iter().filter_map(|c| c.blob.clone()).chain(song.session.clips.iter().filter_map(|c| c.blob.clone())).filter(|h| hash_ok(h)).collect();
    v.sort();
    v.dedup();
    v
}

/// The plug-in settings (by hash) the inserts on Main, returns and tracks point at, once each.
pub fn used_states(song: &Song) -> Vec<String> {
    let mut v: Vec<String> = song.main.iter().chain(song.returns.iter()).chain(song.tracks.iter()).flat_map(|t| t.fx.iter())
        .filter_map(|f| f.state_hash.clone()).filter(|h| hash_ok(h)).collect();
    v.sort();
    v.dedup();
    v
}

/// Of the files in use, the ones the server has no record of for this project: they need claiming and sending. A file
/// the status lists in any state (uploading, verifying, ready, refused) isn't sent again.
pub fn to_upload(used: &[String], status: &HashMap<String, BlobStatus>) -> Vec<String> {
    used.iter().filter(|h| !status.contains_key(*h)).cloned().collect()
}

/// Settings the inserts use that this Mac doesn't hold: they come down from the server.
pub fn missing_states(song: &Song, have: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    used_states(song).into_iter().filter(|h| !have.contains_key(h)).collect()
}

/// Settings the inserts use that this Mac holds and hasn't sent yet (`sent`: what this window already put).
pub fn unsent_states(song: &Song, have: &BTreeMap<String, Vec<u8>>, sent: &HashSet<String>) -> Vec<String> {
    used_states(song).into_iter().filter(|h| have.contains_key(h) && !sent.contains(h)).collect()
}

/// The result of sending files.
#[derive(Debug, Default, PartialEq)]
pub struct Uploaded {
    /// On the server now: sent, or it already had them.
    pub done: Vec<String>,
    /// Not sent: not in Audio Files, or refused or failed (tried again at the next look).
    pub left: Vec<String>,
}

/// Claims `hashes` for `project` and sends each one found in `index` (hash to file and size) to the media edge, then
/// completes it. Share's way for a file (`put_online`).
pub async fn upload_files(net: &Net, project: &str, hashes: &[String], index: &HashMap<String, (PathBuf, u64)>) -> Uploaded {
    let mut out = Uploaded::default();
    let (here, away): (Vec<&String>, Vec<&String>) = hashes.iter().partition(|h| index.contains_key(*h));
    out.left.extend(away.into_iter().cloned());
    if here.is_empty() { return out; }
    let claims: Vec<FileClaim> = here.iter().map(|h| FileClaim { name: index[*h].0.file_name().map(|n| n.to_string_lossy().to_string()), ..FileClaim::audio((*h).clone(), index[*h].1 as i64) }).collect();
    let Ok(answers) = net.api.blobs_check(project, &claims).await else { out.left.extend(here.into_iter().cloned()); return out };
    for h in here {
        let (path, size) = &index[h];
        let sent = match answers.get(h) {
            Some(ClaimAnswer::Have) => true,
            Some(ClaimAnswer::Upload { upload, token, multipart, part_size, .. }) => {
                net.edge.upload(upload, token, *multipart, *part_size, path, *size).await.is_ok() && net.api.blobs_complete(h, upload, Some(token)).await.is_ok()
            }
            _ => false,
        };
        if sent { out.done.push(h.clone()); } else { out.left.push(h.clone()); }
    }
    out
}

/// Sends settings (hash, bytes) to the project. The hashes the server took.
pub async fn put_states(net: &Net, project: &str, states: Vec<(String, Vec<u8>)>) -> Vec<String> {
    let mut ok = vec![];
    for (h, b) in states {
        if net.api.put_fx_state(project, &h, b).await.is_ok() { ok.push(h); }
    }
    ok
}

/// Settings by hash from the server, each checked against its hash.
pub async fn fetch_states(net: &Net, project: &str, hashes: &[String]) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    for h in hashes {
        if let Ok(b) = net.api.fx_state(project, h).await {
            if project::audio::sha256_hex(&b) == *h { out.push((h.clone(), b)); }
        }
    }
    out
}

/// The page's pending uploads for `project` (Kept `upload:<project>/<hash>`, written in the app's Kept folder with
/// ":" and "/" as %3A and %2F): hash and the file that holds the entry. Voice notes (kind "voice") are left to the
/// comments' side.
pub fn kept_uploads(kept_dir: &Path, project: &str) -> Vec<(String, PathBuf)> {
    let prefix = format!("upload%3A{project}%2F");
    let Ok(rd) = std::fs::read_dir(kept_dir) else { return vec![] };
    let mut out: Vec<(String, PathBuf)> = rd.filter_map(|e| e.ok()).filter_map(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        let hash = name.strip_prefix(&prefix)?.strip_suffix(".json")?.to_string();
        if !hash_ok(&hash) { return None; }
        let voice = std::fs::read_to_string(e.path()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).is_some_and(|v| v.get("kind").and_then(|k| k.as_str()) == Some("voice"));
        if voice { None } else { Some((hash, e.path())) }
    }).collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(c: char) -> String { std::iter::repeat_n(c, 64).collect() }
    fn st(state: &str) -> BlobStatus { BlobStatus { state: state.into(), ..Default::default() } }

    #[test]
    fn what_the_server_has_no_record_of_is_listed_and_nothing_else() {
        let used = vec![h('a'), h('b'), h('c'), h('d')];
        let status = HashMap::from([(h('a'), st("ready")), (h('b'), st("uploading")), (h('d'), st("invalid"))]);
        assert_eq!(to_upload(&used, &status), vec![h('c')]);
        assert!(to_upload(&[], &status).is_empty());
    }

    #[test]
    fn pending_uploads_of_the_old_page_are_found_by_project() {
        let dir = tempfile::tempdir().unwrap();
        let (p, other) = ("11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222");
        for (proj, hash, body) in [(p, h('a'), r#"{"project":"x","size":3}"#), (p, h('b'), r#"{"kind":"voice"}"#), (other, h('c'), "{}")] {
            std::fs::write(dir.path().join(format!("upload%3A{proj}%2F{hash}.json")), body).unwrap();
        }
        std::fs::write(dir.path().join(format!("outbox%3A{p}.json")), "[]").unwrap();
        let got = kept_uploads(dir.path(), p);
        assert_eq!(got.iter().map(|(h, _)| h.clone()).collect::<Vec<_>>(), vec![h('a')]);
        assert!(kept_uploads(&dir.path().join("none"), p).is_empty());
    }
}
