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

/// The audio files the project plays on its timeline (the web's `quickAudio`): non-take clips and comp pieces with a file, once each,
/// and the clips of the tracks in `only` when given (Commit Track, Consolidate) and of every track that plays into
/// them (a return's stem holds what is sent to it, a group's or Main's what is routed into it).
pub fn used_hashes(song: &Song, only: Option<&[String]>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let tracks = only.map(|o| feeding(song, o));
    for c in song.clips.iter().filter(|c| c.lane.is_none() && !c.midi && !c.mute) {
        if tracks.as_ref().is_some_and(|t| !t.contains(&c.span.t)) { continue; }
        if let Some(h) = &c.blob { if !out.contains(h) { out.push(h.clone()); } }
    }
    // A track's comp plays pieces of its take lanes.
    for t in song.tracks.iter().filter(|t| tracks.as_ref().is_none_or(|o| o.contains(&t.id))) {
        for (c, _, _) in project::edit::Editor::comp_pieces(song, t, None) {
            if c.midi || c.mute { continue; }
            if let Some(h) = &c.blob { if !out.contains(h) { out.push(h.clone()); } }
        }
    }
    out
}

/// `ids` and, transitively, every track whose Output is one of them or that sends (above -60 dB) to one of them.
pub fn feeding(song: &Song, ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = ids.to_vec();
    let mut i = 0;
    while i < out.len() {
        let target = out[i].clone();
        i += 1;
        let routed = song.routes.iter().filter(|(_, r)| r.to.as_deref() == Some(target.as_str())).map(|(id, _)| id.clone());
        let sent = song.tracks.iter().chain(song.returns.iter()).filter(|t| t.sends.get(&target).is_some_and(|s| s.0 > -60.0)).map(|t| t.id.clone());
        for id in routed.chain(sent).collect::<Vec<_>>() { if !out.contains(&id) { out.push(id); } }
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
/// signed out) is an Err: the first check lets the work go ahead as it would have, the waiting sheet keeps waiting.
pub async fn still_quick(client: &applink::Client, site: &Site, project: &str, hashes: &[String]) -> Result<Vec<String>, String> {
    if hashes.is_empty() { return Ok(vec![]); }
    let api = sync::Api::new(site.api.clone(), share::credentials(client, site));
    api.blob_status(project, hashes).await.map(|s| quick_of(&s, hashes)).map_err(|e| e.to_string())
}

/// Checks in a row that may fail (3 s apart) before When Ready stops waiting and says so: the person goes ahead with
/// the quick copies, tries again or cancels, instead of a sheet that waits for ever offline.
pub const GIVE_UP_AFTER: u32 = 5;

/// What one poll of the waiting sheet means: every original is here, some are still quick, or the check failed (keep waiting).
#[derive(Debug, PartialEq, Eq)]
pub enum Poll { Ready, Left(Vec<String>), Unknown }
pub fn poll(r: Result<Vec<String>, String>) -> Poll {
    match r { Ok(l) if l.is_empty() => Poll::Ready, Ok(l) => Poll::Left(l), Err(_) => Poll::Unknown }
}

/// The files Render with Plug-in reads: its source and the original it renders from, muted clips or not.
pub fn process_hashes(job: &crate::process::Job) -> Vec<String> {
    let mut out = vec![job.src.hash.clone()];
    if !job.ob.is_empty() && !out.contains(&job.ob) { out.push(job.ob.clone()); }
    out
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
    fn a_failed_poll_is_not_ready() {
        assert_eq!(poll(Ok(vec![])), Poll::Ready);
        assert_eq!(poll(Ok(vec!["a".into()])), Poll::Left(vec!["a".into()]));
        assert_eq!(poll(Err("offline".into())), Poll::Unknown);
    }

    #[test]
    fn render_reads_its_source_even_from_a_muted_clip() {
        use crate::process::{Job, Src};
        let job = Job { clips: vec![], name: String::new(), track: "t".into(), ob: "orig".into(), ch: None, kept: vec![],
            src: Src { hash: "step".into(), ch: None, from: 0.0, to: 1.0 }, at: 0.0, before_at: 0.0, tail: false, stamp: 0.0, left_out: 0 };
        assert_eq!(process_hashes(&job), vec!["step".to_string(), "orig".to_string()]);
        let same = Job { src: Src { hash: "orig".into(), ..job.src.clone() }, ..job };
        assert_eq!(process_hashes(&same), vec!["orig".to_string()]);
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
    fn a_comp_take_counts() {
        use project::types::Lane;
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let mut song = (*crate::edit::EditDoc::open(&file, "t").unwrap().song()).clone();
        let i = song.clips.iter().position(|c| c.blob.is_some() && c.lane.is_none() && !c.midi).unwrap();
        let t = song.clips[i].span.t.clone();
        let mut take = (*song.clips[i]).clone();
        take.lane = Some("L1".into());
        take.blob = Some("take-only".into());
        take.mute = false;
        song.clips.push(std::sync::Arc::new(take));
        song.tracks.iter_mut().find(|x| x.id == t).unwrap().lanes = vec![Lane { id: "L1".into(), name: "Take 1".into(), by: String::new(), src: String::new(), n: 1.0 }];
        assert!(used_hashes(&song, None).contains(&"take-only".to_string()));
        assert!(used_hashes(&song, Some(&[t])).contains(&"take-only".to_string()));
        assert!(!used_hashes(&song, Some(&["nope".to_string()])).contains(&"take-only".to_string()));
    }

    #[test]
    fn a_stem_holds_what_plays_into_it() {
        use project::types::Route;
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let mut song = (*crate::edit::EditDoc::open(&file, "t").unwrap().song()).clone();
        let ids: Vec<String> = song.tracks.iter().map(|t| t.id.clone()).collect();
        assert!(ids.len() >= 3);
        let (a, b, c) = (ids[0].clone(), ids[1].clone(), ids[2].clone());
        song.routes.clear();
        for t in song.tracks.iter_mut() { t.sends.clear(); }
        assert_eq!(feeding(&song, &[a.clone()]), vec![a.clone()]);
        // b plays into a, c sends to b (a stand-in for a return): both feed a.
        song.routes.push((b.clone(), Route { to: Some(a.clone()), wanted: None, problem: None }));
        song.tracks[2].sends.insert(b.clone(), (-6.0, false));
        let got = feeding(&song, &[a.clone()]);
        assert!(got.contains(&b) && got.contains(&c) && got.len() == 3);
        song.tracks[2].sends.insert(b.clone(), (-80.0, false));
        assert!(!feeding(&song, &[a.clone()]).contains(&c));
        let all = used_hashes(&song, None);
        assert!(used_hashes(&song, Some(&[a])).len() <= all.len());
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
