//! Quick copies (web arrange/media.ts `quickOf`, ui/QuickWait.tsx, export.ts `quickAudio`): a file of an online project
//! plays from its quick copy (a small Opus proxy) until its original is here. Export, Commit Track, Render with
//! Plug-in and Consolidate would print the small one, so they ask first: When Ready waits for the originals, With Quick
//! Copies goes ahead and says so in Session info.txt. The api's blob status tells which files are still quick
//! (`quick` set, original not ready). A project only on this Mac has none. Draws nothing.
use crate::share::{self, Site};
use project::Song;
use std::collections::HashMap;
use sync::api::BlobStatus;

/// What the person picks on the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice { Cancel, WithQuick, WhenReady }

/// The audio files the project plays on its timeline (the web's `quickAudio`): non-take clips with a file, once each,
/// and the clips of the tracks in `only` when given (Commit Track, Consolidate).
pub fn used_hashes(song: &Song, only: Option<&[String]>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for c in song.clips.iter().filter(|c| c.lane.is_none() && !c.midi && !c.mute) {
        if only.is_some_and(|t| !t.contains(&c.span.t)) { continue; }
        if let Some(h) = &c.blob { if !out.contains(h) { out.push(h.clone()); } }
    }
    out
}

/// Of `hashes`, those the status says still play from a quick copy: its copy is there and the original isn't ready.
pub fn quick_of(status: &HashMap<String, BlobStatus>, hashes: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for h in hashes {
        if out.contains(h) { continue; }
        if status.get(h).is_some_and(|s| s.quick.is_some() && s.state != "ready") { out.push(h.clone()); }
    }
    out
}

/// A file's name in Project Audio, else its first clip's, else the start of its hash (Session info.txt names them).
pub fn file_name(song: &Song, hash: &str) -> String {
    song.files.iter().find(|f| f.hash == hash && !f.name.is_empty()).map(|f| f.name.clone())
        .or_else(|| song.clips.iter().find(|c| c.blob.as_deref() == Some(hash) && !c.name.is_empty()).map(|c| c.name.clone()))
        .unwrap_or_else(|| hash.chars().take(8).collect())
}

/// The online project's id when `id` is one (a project only here has no quick copies to wait for).
pub fn online_id(id: Option<&str>) -> Option<String> { id.filter(|i| share::is_uuid(i)).map(String::from) }

/// Which of `hashes` are still quick copies, asked of the api as this person. An answer that can't be had (offline,
/// signed out) says none: the work goes ahead as it would have.
pub async fn still_quick(client: &applink::Client, site: &Site, project: &str, hashes: &[String]) -> Vec<String> {
    if hashes.is_empty() { return vec![]; }
    let api = sync::Api::new(site.api.clone(), share::credentials(client, site));
    match api.blob_status(project, hashes).await {
        Ok(s) => quick_of(&s, hashes),
        Err(_) => vec![],
    }
}

// ---------- the sheet's words (QuickWait.tsx) ----------

pub fn files(n: usize) -> String { if n == 1 { "1 file".into() } else { format!("{n} files") } }
/// "1 file is still a quick copy", "3 files are still quick copies".
pub fn still_line(n: usize) -> String {
    if n == 1 { "1 file is still a quick copy".into() } else { format!("{n} files are still quick copies") }
}
/// The sentence under the title: what would happen, or what is awaited.
pub fn body(what: &str, verb: &str, left: usize, waiting: bool) -> String {
    if waiting { format!("{what} runs when their originals are here. {} to go.", files(left)) }
    else { format!("{what} would print {} smaller and a little lower in quality. {verb} When Ready waits for the originals, then runs.", if left == 1 { "it" } else { "them" }) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(state: &str, quick: Option<&str>) -> BlobStatus { BlobStatus { state: state.into(), quick: quick.map(String::from), ..Default::default() } }

    #[test]
    fn only_files_with_a_copy_and_no_original_wait() {
        let mut m = HashMap::new();
        m.insert("a".to_string(), st("uploading", Some("p1")));
        m.insert("b".to_string(), st("ready", Some("p2")));
        m.insert("c".to_string(), st("ready", None));
        let hs: Vec<String> = ["a", "b", "c", "d", "a"].iter().map(|s| s.to_string()).collect();
        assert_eq!(quick_of(&m, &hs), vec!["a".to_string()]);
        assert!(quick_of(&HashMap::new(), &hs).is_empty());
    }

    #[test]
    fn the_projects_files_by_track() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let song = crate::edit::EditDoc::open(&file, "t").unwrap().song();
        let all = used_hashes(&song, None);
        assert!(!all.is_empty());
        assert!(all.iter().all(|h| song.clips.iter().any(|c| c.blob.as_ref() == Some(h))));
        assert_eq!(all.len(), all.iter().collect::<std::collections::HashSet<_>>().len());
        let t = song.clips.iter().find(|c| c.blob.is_some() && c.lane.is_none() && !c.midi).unwrap().span.t.clone();
        assert!(used_hashes(&song, Some(&[t])).len() <= all.len());
        assert!(used_hashes(&song, Some(&["nope".to_string()])).is_empty());
        assert!(!file_name(&song, &all[0]).is_empty());
    }

    #[test]
    fn words_and_ids() {
        assert_eq!(still_line(1), "1 file is still a quick copy");
        assert_eq!(still_line(3), "3 files are still quick copies");
        assert!(body("Export", "Export", 2, false).contains("print them smaller"));
        assert_eq!(body("Export", "Export", 1, true), "Export runs when their originals are here. 1 file to go.");
        assert_eq!(online_id(Some("not-a-uuid")), None);
        assert!(online_id(Some("123e4567-e89b-12d3-a456-426614174000")).is_some());
    }
}
