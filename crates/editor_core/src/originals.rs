//! Download Originals (Leo 2026-11-09, cloud upload pick 9; web media/index.ts `askAbove`/`weigh`, ui/OriginalsBar.tsx,
//! main.tsx `originalsOk`): a shared project's audio that isn't on this Mac comes down into its Audio Files. Up to
//! 2 GB of it comes by itself; more waits for the person's yes on the Download Originals bar (Not Now hides the bar
//! for this visit). A yes is kept per project in the app's state (`togeda.originalsOk`), so it isn't asked again.
//! Sizes come from the api's blob status; a file the server has no ready copy of has nothing to download yet.
//! Draws nothing; the window's side is crates/app/src/online.rs.
use crate::share::Net;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use sync::api::BlobStatus;

/// More than this many bytes of originals not here wait for Download Originals.
pub const ASK_ABOVE: u64 = 2_000_000_000;
/// The app's state key: the projects whose originals the person said yes to.
pub const OK_KEY: &str = "togeda.originalsOk";
/// The newest this many yeses are kept.
const OK_KEEP: usize = 500;

/// "2.4 GB", "350 MB" (OriginalsBar.tsx `gbText`).
pub fn gb_text(bytes: u64) -> String {
    if bytes >= 1_000_000_000 { format!("{:.1} GB", bytes as f64 / 1e9) } else { format!("{} MB", ((bytes as f64 / 1e6).round() as u64).max(1)) }
}

/// What the bar says.
pub fn bar_text(bytes: u64, files: usize) -> String {
    format!("This project's original audio is {} ({files} file{}) and isn't on this Mac yet. Its clips stay silent until you download the originals.", gb_text(bytes), if files == 1 { "" } else { "s" })
}

/// Whether the person already said yes for `project` (`state`: the key's value in the app's state).
pub fn ok_has(state: Option<&str>, project: &str) -> bool { ok_list(state).iter().any(|p| p == project) }
fn ok_list(state: Option<&str>) -> Vec<String> {
    state.and_then(|s| serde_json::from_str::<Value>(s).ok()).and_then(|v| v.as_array().cloned()).unwrap_or_default()
        .into_iter().filter_map(|v| v.as_str().map(String::from)).collect()
}
/// The key's new value with `project` added (each once, the newest `OK_KEEP`).
pub fn ok_with(state: Option<&str>, project: &str) -> String {
    let mut list: Vec<String> = ok_list(state).into_iter().filter(|p| p != project).collect();
    list.push(project.to_string());
    let skip = list.len().saturating_sub(OK_KEEP);
    serde_json::to_string(&list[skip..]).unwrap_or_else(|_| "[]".into())
}

/// What the status says of the files not here.
#[derive(Clone, Debug, PartialEq)]
pub enum Weighed {
    /// Nothing to bring (none missing, or none on the server yet).
    Nothing,
    /// These come down now: their total is small enough, or the person said yes.
    Go(Vec<String>),
    /// These wait for Download Originals: their total in bytes, and how many.
    Ask { hashes: Vec<String>, bytes: u64 },
}

/// Weighs the `missing` hashes (files the project plays that aren't in Audio Files) by their status. A file whose
/// original isn't ready on the server has nothing to download yet; a ready one with no size counts as nothing.
pub fn weigh(missing: &[String], status: &HashMap<String, BlobStatus>, said_yes: bool) -> Weighed {
    let mut hashes: Vec<String> = vec![];
    let mut bytes = 0u64;
    for h in missing {
        if hashes.contains(h) { continue; }
        let Some(s) = status.get(h).filter(|s| s.state == "ready") else { continue };
        bytes += s.size.unwrap_or(0).max(0) as u64;
        hashes.push(h.clone());
    }
    if hashes.is_empty() { Weighed::Nothing } else if said_yes || bytes <= ASK_ABOVE { Weighed::Go(hashes) } else { Weighed::Ask { hashes, bytes } }
}

/// The hashes of `missing` the status doesn't show ready yet (still uploading or verifying for whoever sent them, or
/// not listed): they are asked about again at the next look, since a file Ben just imported isn't downloadable until
/// the server has checked it (the relay's BLOB frame says when).
pub fn still_missing(missing: &[String], status: &HashMap<String, BlobStatus>) -> Vec<String> {
    missing.iter().filter(|h| status.get(*h).is_none_or(|s| s.state != "ready")).cloned().collect()
}

/// What a look remembers of the set it weighed (`seen`): the set itself once every file of it is ready (the decision
/// to bring or ask is made and isn't made again), else None so the next look asks again.
pub fn remember(missing: &[String], status: &HashMap<String, BlobStatus>) -> Option<Vec<String>> {
    still_missing(missing, status).is_empty().then(|| missing.to_vec())
}

/// The name a file comes down under in Audio Files: its name in the project (made safe for a file name), else the
/// start of its hash.
pub fn clean_name(name: &str, hash: &str) -> String {
    let n: String = name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '\0') && !c.is_control()).collect();
    let n = n.trim().trim_start_matches('.').to_string();
    if n.is_empty() { hash.chars().take(12).collect() } else { n }
}
/// A free file name in `dir` for `name` ("kick.wav", then "kick 2.wav").
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') { Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")), _ => (name.to_string(), String::new()) };
    (1..).map(|k| dir.join(if k == 1 { name.to_string() } else { format!("{stem} {k}{ext}") })).find(|p| !p.exists()).expect("a free name")
}

/// The file `hash` of `project` into `dest` (a hidden temporary name first), checked against its hash.
pub async fn fetch(net: &Net, project: &str, hash: &str, dest: &Path) -> Result<(), String> {
    let tokens = net.api.download_tokens(project, &[hash.to_string()]).await.map_err(|e| e.to_string())?;
    let token = tokens.tokens.get(hash).ok_or("the server has no copy")?;
    let part = dest.with_file_name(format!(".{hash}.part"));
    let got = net.edge.download(hash, token, &part).await;
    let checked = match got {
        Ok(_) => { let p = part.clone(); tokio::task::spawn_blocking(move || project::audio::sha256_file(&p)).await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())) }
        Err(e) => Err(e.to_string()),
    };
    match checked {
        Ok((h, _)) if h == hash => std::fs::rename(&part, dest).map_err(|e| e.to_string()),
        other => { let _ = std::fs::remove_file(&part); Err(other.err().unwrap_or_else(|| "the file didn't arrive whole".into())) }
    }
}

/// Brings `hashes` into `audio_dir` under their names (`names`: hash to the project's name for it). `each` hears each
/// file as it lands. Returns the names that didn't come.
pub async fn bring(net: &Net, project: &str, hashes: &[String], names: &HashMap<String, String>, audio_dir: &Path, each: impl Fn(usize, &Path)) -> Vec<String> {
    let mut failed = vec![];
    if std::fs::create_dir_all(audio_dir).is_err() { return hashes.iter().map(|h| names.get(h).cloned().unwrap_or_default()).collect(); }
    for (i, h) in hashes.iter().enumerate() {
        let name = names.get(h).cloned().unwrap_or_default();
        let dest = free_name(audio_dir, &clean_name(&name, h));
        match fetch(net, project, h, &dest).await {
            Ok(()) => each(i, &dest),
            Err(_) => failed.push(if name.is_empty() { "an untitled audio file".into() } else { name }),
        }
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(state: &str, size: Option<i64>) -> BlobStatus { BlobStatus { state: state.into(), size, ..Default::default() } }

    #[test]
    fn more_than_two_gigabytes_waits_unless_the_person_said_yes() {
        let mut m = HashMap::new();
        m.insert("a".to_string(), st("ready", Some(1_500_000_000)));
        m.insert("b".to_string(), st("ready", Some(800_000_000)));
        m.insert("c".to_string(), st("uploading", Some(9_000_000_000)));
        let hs: Vec<String> = ["a", "b", "c", "d", "a"].iter().map(|s| s.to_string()).collect();
        assert_eq!(weigh(&hs, &m, false), Weighed::Ask { hashes: vec!["a".into(), "b".into()], bytes: 2_300_000_000 });
        assert_eq!(weigh(&hs, &m, true), Weighed::Go(vec!["a".into(), "b".into()]));
        assert_eq!(weigh(&hs[..1], &m, false), Weighed::Go(vec!["a".into()]));
        assert_eq!(weigh(&["c".to_string(), "d".to_string()], &m, false), Weighed::Nothing);
    }

    #[test]
    fn a_file_not_ready_is_asked_about_again_at_the_next_look() {
        let hs: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let first: HashMap<String, BlobStatus> = HashMap::from([("a".to_string(), st("ready", Some(5))), ("b".to_string(), st("uploading", None))]);
        assert_eq!(still_missing(&hs, &first), vec!["b".to_string(), "c".to_string()]);
        assert_eq!(remember(&hs, &first), None, "the set is not settled while some file isn't ready");
        // Later the same set is all ready: it is remembered, and weighing it brings all three.
        let later: HashMap<String, BlobStatus> = hs.iter().map(|h| (h.clone(), st("ready", Some(5)))).collect();
        assert!(still_missing(&hs, &later).is_empty());
        assert_eq!(remember(&hs, &later), Some(hs.clone()));
        assert_eq!(weigh(&hs, &later, false), Weighed::Go(hs.clone()));
    }

    #[test]
    fn the_yes_is_kept_per_project() {
        assert!(!ok_has(None, "p1"));
        let s = ok_with(None, "p1");
        let s = ok_with(Some(&s), "p2");
        let s = ok_with(Some(&s), "p1");
        assert!(ok_has(Some(&s), "p1") && ok_has(Some(&s), "p2") && !ok_has(Some(&s), "p3"));
        assert_eq!(s, r#"["p2","p1"]"#);
        assert!(!ok_has(Some("not json"), "p1"));
    }

    #[test]
    fn words() {
        assert_eq!(gb_text(2_400_000_000), "2.4 GB");
        assert_eq!(gb_text(350_000_000), "350 MB");
        assert_eq!(gb_text(10), "1 MB");
        assert_eq!(bar_text(2_400_000_000, 1), "This project's original audio is 2.4 GB (1 file) and isn't on this Mac yet. Its clips stay silent until you download the originals.");
        assert_eq!(clean_name("a/b:c.wav", "0123456789abcdef"), "abc.wav");
        assert_eq!(clean_name(" ", "0123456789abcdef"), "0123456789ab");
    }
}
