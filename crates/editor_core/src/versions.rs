//! Versions of a project on this Mac (web/src/arrange/localVersions.ts (deleted with the web editor) and collab.ts saveVersion, renameVersion,
//! deleteVersion, restoreHere): versions are marks in the project's own history (`LocalVersion::vv`),
//! kept in the .togeda's versions.json. Preview reads the project at a mark; Restore writes that state forward as
//! one undo step "Restore Version" (history is never rewound) after saving a "Before restoring" version of now;
//! There are no auto versions (Leo 2026-12-03, "drop": the person saves, Save Version names one); a file's old
//! "auto" entries are dropped when it is read (`merge`, `drop_autos`). Delete leaves a mark (`deleted`) so a copy of the file brought in later
//! doesn't bring it back. Every function returns the sentence the web shows in its toast.
use crate::edit::EditDoc;
use project::edit::restore::vv_hex;
use project::edit::{Editor, Env};
use project::types::{LocalVersion, Song};
use project::Project;
use std::rc::Rc;


/// A version's name in a sentence: “Name”, else "the version from <when>".
pub fn label(v: &LocalVersion, when: &str) -> String {
    match v.name.as_deref().filter(|n| !n.is_empty()) { Some(n) => format!("“{n}”"), None => format!("the version from {when}") }
}

/// A new version of the project as it is now (`newVersion`).
pub fn new_version(ed: &mut Editor, kind: &str, name: Option<String>) -> LocalVersion {
    ed.commit();
    LocalVersion { id: ed.new_id(), kind: kind.into(), name, at: ed.now(), by: ed.user.clone(), vv: vv_hex(&ed.doc), deleted: false, ed: None }
}

/// A list without auto versions (older Togedas made one after quiet minutes; they're gone from the list and the file).
pub fn drop_autos(list: Vec<LocalVersion>) -> Vec<LocalVersion> {
    list.into_iter().filter(|v| v.kind != "auto").collect()
}

/// Two lists as one: each version once, the newer rename or delete winning (`mergeVersions`).
pub fn merge(a: Vec<LocalVersion>, b: Vec<LocalVersion>) -> Vec<LocalVersion> {
    let mut out: Vec<LocalVersion> = vec![];
    for v in a.into_iter().chain(b) {
        match out.iter().position(|x| x.id == v.id) {
            None => out.push(v),
            Some(i) => {
                let (was, new) = (out[i].ed.unwrap_or(0.0), v.ed.unwrap_or(0.0));
                if new > was || (v.deleted && !out[i].deleted && new >= was) { out[i] = v; }
            }
        }
    }
    out.sort_by(|x, y| x.at.partial_cmp(&y.at).unwrap_or(std::cmp::Ordering::Equal));
    drop_autos(out)
}

/// Adds a version to the project's list (versions.json is written with the file).
pub fn put_version(doc: &mut EditDoc, v: LocalVersion) { put(doc, v) }
fn put(doc: &mut EditDoc, v: LocalVersion) {
    let list = std::mem::take(&mut doc.versions);
    doc.versions = merge(list, vec![v]);
    doc.dirty = true; // versions.json is written with the file
    doc.parts_changed = true;
}
fn find(doc: &EditDoc, id: &str) -> Result<LocalVersion, String> {
    doc.versions.iter().find(|v| v.id == id && !v.deleted).cloned().ok_or_else(|| "That version is gone.".to_string())
}

/// Save Version…: the project exactly as it is now, under a name.
pub fn save_named(doc: &mut EditDoc, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() { return Err("A version needs a name.".into()); }
    let v = new_version(&mut doc.ed, "named", Some(name.chars().take(200).collect()));
    put(doc, v);
    Ok(format!("Saved version “{name}”."))
}

/// Rename Version….
pub fn rename(doc: &mut EditDoc, id: &str, name: &str) -> Result<String, String> {
    let name: String = name.trim().chars().take(200).collect();
    if name.is_empty() { return Err("A version needs a name.".into()); }
    let mut v = find(doc, id)?;
    v.name = Some(name.clone());
    v.ed = Some(doc.ed.now());
    put(doc, v);
    Ok(format!("Renamed to “{name}”."))
}

/// Delete Version…: the mark stays (as deleted) so a copy of the file doesn't bring it back; the project doesn't
/// change. (A version a review was sent from can't be deleted online; local versions have no reviews.)
pub fn delete(doc: &mut EditDoc, id: &str, when: &str) -> Result<String, String> {
    let mut v = find(doc, id)?;
    let line = format!("Deleted {}.", label(&v, when));
    v.deleted = true;
    v.ed = Some(doc.ed.now());
    put(doc, v);
    Ok(line)
}

/// The project as it was at a version, read-only: a fork of the history there, read as a song and a timeline.
pub struct Preview { pub id: String, pub name: String, pub song: Rc<Song>, pub tl: Project }

/// Hook for Bring Back Tracks…: the version's whole song, the way Preview reads it.
pub fn song_of(doc: &EditDoc, id: &str) -> Result<Rc<Song>, String> {
    let v = find(doc, id)?;
    let fork = doc.ed.song_at(&v.vv).map_err(|e| e.to_string())?;
    Ok(Editor::new(fork, None, "version", Env::real()).song())
}

pub fn preview(doc: &EditDoc, id: &str, when: &str) -> Result<Preview, String> {
    let v = find(doc, id)?;
    let song = song_of(doc, id)?;
    let mut tl = song.timeline();
    tl.name = doc.name.clone();
    let name = v.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| format!("the version from {when}"));
    Ok(Preview { id: v.id, name, song, tl })
}

/// Restore: the project changes back to the version as one undo step, "Restore Version". What it was a moment ago
/// stays a version too ("Before restoring …").
pub fn restore(doc: &mut EditDoc, id: &str, when: &str) -> Result<String, String> {
    let v = find(doc, id)?;
    let target = doc.ed.song_at(&v.vv).map_err(|e| e.to_string())?;
    let before = new_version(&mut doc.ed, "restore", Some(format!("Before restoring {}", label(&v, when))));
    doc.ed.tx("Restore Version", |ed| ed.apply_state(&target)).map_err(|_| "Couldn't restore the version.".to_string())?;
    doc.dirty = true;
    put(doc, before);
    Ok(format!("Restored the version from {when}. Cmd+Z undoes it."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> (tempfile::TempDir, EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let doc = EditDoc::open(&file, "t").unwrap();
        (dir, doc)
    }

    #[test]
    fn save_rename_delete_keep_the_list() {
        let (_d, mut doc) = open();
        assert!(save_named(&mut doc, "  ").is_err());
        assert_eq!(save_named(&mut doc, "Mix 1").unwrap(), "Saved version “Mix 1”.");
        save_named(&mut doc, "Mix 2").unwrap();
        let aid = doc.versions.last().unwrap().id.clone();
        assert_eq!(rename(&mut doc, &aid, "Keeper").unwrap(), "Renamed to “Keeper”.");
        let v = doc.versions.iter().find(|v| v.id == aid).unwrap();
        assert_eq!((v.kind.as_str(), v.name.as_deref()), ("named", Some("Keeper")));
        assert_eq!(delete(&mut doc, &aid, "today").unwrap(), "Deleted “Keeper”.");
        assert!(doc.versions.iter().any(|v| v.id == aid && v.deleted), "the mark stays");
        assert_eq!(doc.versions.iter().filter(|v| !v.deleted).count(), 1);
        assert!(rename(&mut doc, &aid, "x").is_err(), "a deleted version can't be renamed");
        // A copy of the file brought in later with the old, undeleted entry doesn't bring it back.
        let old = LocalVersion { id: aid.clone(), kind: "named".into(), name: Some("Mix 2".into()), at: 1.0, by: "t".into(), vv: String::new(), deleted: false, ed: None };
        let merged = merge(doc.versions.clone(), vec![old]);
        assert!(merged.iter().find(|v| v.id == aid).unwrap().deleted);
    }

    /// No auto versions (Leo 2026-12-03, "drop"): an older file's are gone from the list when it is read, and the next
    /// Save writes the file without them; named, restore and review versions stay.
    #[test]
    fn an_older_files_auto_versions_are_dropped() {
        let mk = |i: usize, kind: &str| LocalVersion { id: format!("v{i}"), kind: kind.into(), at: i as f64, ..Default::default() };
        let mut l: Vec<_> = (0..5).map(|i| mk(i, "auto")).collect();
        l.extend([mk(10, "named"), mk(11, "restore")]);
        assert_eq!(merge(l.clone(), vec![]).iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["v10", "v11"]);

        let (_d, mut doc) = open();
        doc.versions = l;
        doc.parts_changed = true;
        doc.save().unwrap();
        let again = EditDoc::open(&doc.path, "t").unwrap();
        assert_eq!(again.versions.iter().filter(|v| v.kind == "auto").count(), 0);
        assert_eq!(again.versions.len(), 2);
        // Read straight from a file that still has them: dropped too.
        let mut parts = project::read_parts(&doc.path).unwrap();
        parts.versions.push(mk(20, "auto"));
        project::file::write_parts(&doc.path, &parts, 1.0).unwrap();
        assert_eq!(EditDoc::open(&doc.path, "t").unwrap().versions.len(), 2);
    }

    #[test]
    fn preview_reads_the_old_project_and_restore_writes_it_forward() {
        let (_d, mut doc) = open();
        let n0 = doc.song().clips.iter().filter(|c| !c.span.t.is_empty()).count();
        let t0 = doc.song().tracks.len();
        save_named(&mut doc, "Before").unwrap();
        let id = doc.versions.last().unwrap().id.clone();
        // Edit after the version: delete a clip, add a section.
        let victim = doc.song().clips[0].id.clone();
        doc.ed.tx("Delete", |e| e.soft_delete(&[victim.clone()]));
        doc.ed.tx("Add Section", |e| { e.add_marker(0.0, "Verse"); });
        assert_eq!(doc.song().clips.len(), n0 - 1);
        let markers_now = doc.song().markers.len();
        // Preview: the old project, the open one untouched.
        let p = preview(&doc, &id, "today").unwrap();
        assert_eq!(p.name, "Before");
        assert_eq!(p.song.clips.len(), n0);
        assert_eq!(p.song.markers.len(), markers_now - 1);
        assert_eq!(doc.song().clips.len(), n0 - 1, "the project itself doesn't change");
        // Restore.
        let line = restore(&mut doc, &id, "today").unwrap();
        assert!(line.starts_with("Restored the version from today."));
        let s = doc.song();
        assert_eq!(s.clips.len(), n0);
        assert_eq!(s.markers.len(), markers_now - 1);
        assert_eq!(s.tracks.len(), t0);
        assert!(doc.versions.iter().any(|v| v.kind == "restore" && v.name.as_deref() == Some("Before restoring “Before”")));
        // One undo step undoes it; history only grew.
        let (undos, _) = doc.ed.undo_steps();
        assert_eq!(undos.last().unwrap().name, "Restore Version");
        assert_eq!(doc.undo().as_deref(), Some("Restore Version"));
        assert_eq!(doc.song().clips.len(), n0 - 1);
        assert_eq!(doc.song().markers.len(), markers_now);
    }

    #[test]
    fn restore_brings_back_a_deleted_track_and_removes_a_new_one() {
        let (_d, mut doc) = open();
        let gone = doc.song().tracks[0].id.clone();
        let names0: Vec<String> = doc.song().tracks.iter().map(|t| t.name.clone()).collect();
        save_named(&mut doc, "Whole").unwrap();
        let id = doc.versions.last().unwrap().id.clone();
        doc.ed.tx("Delete Track", |e| e.delete_track(&gone));
        let added = doc.ed.tx("New Track", |e| e.add_track("Later", None, None));
        assert!(doc.song().tracks.iter().any(|t| t.name == "Later") && !doc.song().tracks.iter().any(|t| t.id == gone));
        let _ = added;
        restore(&mut doc, &id, "today").unwrap();
        let names: Vec<String> = doc.song().tracks.iter().map(|t| t.name.clone()).collect();
        assert_eq!(names, names0, "the same tracks in the same order");
    }

    #[test]
    fn a_version_the_project_doesnt_hold_is_refused() {
        let (_d, mut doc) = open();
        let alien = LocalVersion { id: "x".into(), kind: "named".into(), name: Some("X".into()), at: 1.0, vv: "0101".into(), ..Default::default() };
        doc.versions.push(alien);
        assert!(preview(&doc, "x", "today").is_err());
        assert!(restore(&mut doc, "x", "today").is_err());
    }
}
