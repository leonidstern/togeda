//! Bring In (web: a .togeda of a project this Mac has "offers its new edits", Leo 2026-11-08, "do 1-4" item 4): a
//! project file opened from somewhere else (another Mac's copy, a download) whose project this Mac already has isn't
//! opened as a second project. The project here opens, and the file's new edits are offered: Bring In saves a version
//! first ("Before bringing in …") and merges the two histories; nothing is replaced. A file that has no new edits
//! just opens the project here. (An online project takes only its own peers' edits: this Mac's projects are local.)
//! No window here.
use crate::edit::EditDoc;
use crate::versions;
use anyhow::{anyhow, Result};
use project::edit::{Editor, Env};
use std::path::{Path, PathBuf};

/// The project in `root` (`<root>/<name>/<name>.togeda`, and its alternatives) that has the same project id as the
/// file at `theirs`, when that is another file. None for a file that is already one of the projects, one without an
/// id, or a project this Mac doesn't have.
pub fn twin_of(theirs: &Path, root: &Path) -> Option<PathBuf> {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let file = crate::session::find_togeda(theirs).ok()?;
    let id = project::file::read_parts(&file).ok()?.project?;
    let mine = canon(&file);
    // Anything inside the projects folder is a project of this Mac already.
    if mine.starts_with(canon(root)) { return None; }
    let mut dirs: Vec<PathBuf> = vec![];
    for d in std::fs::read_dir(root).ok()?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()) {
        if d.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) { continue; }
        for a in project::alt::alternatives_in(&d) { dirs.push(a.dir); }
        dirs.push(d);
    }
    dirs.sort();
    dirs.into_iter().filter_map(|d| crate::session::find_togeda(&d).ok())
        .find(|f| project::file::read_parts(f).ok().and_then(|p| p.project).as_deref() == Some(id.as_str()))
}

/// What the file would add: true when it holds edits (of the song) this project doesn't.
pub fn has_new_edits(ours: &EditDoc, theirs: &Path) -> Result<bool> {
    let parts = project::read_parts(theirs)?;
    let fork = Editor::new(ours.ed.doc.fork(), None, "bring-in", Env::real());
    let before = fork.doc.oplog_vv();
    fork.doc.import(&parts.song).map_err(|e| anyhow!("song.loro: {e}"))?;
    Ok(fork.doc.oplog_vv() != before)
}

/// Bring In: a version of the project as it is now ("Before bringing in “<name>”"), then the file's edits merged
/// in (history never rewinds). Returns the sentence for the status line.
pub fn bring_in(dest: &mut EditDoc, theirs: &Path) -> Result<String> {
    let name = project::read_parts(theirs).ok().and_then(|p| p.name).unwrap_or_else(|| "the other copy".into());
    let before = versions::new_version(&mut dest.ed, "restore", Some(format!("Before bringing in “{name}”")));
    versions::put_version(dest, before);
    let parts = project::read_parts(theirs)?;
    let n0 = dest.ed.doc.oplog_vv();
    dest.ed.doc.import(&parts.song).map_err(|e| anyhow!("song.loro: {e}"))?;
    if let (Some(c), Some(b)) = (&dest.ed.comments, &parts.comments) { c.import(b).map_err(|e| anyhow!("comments.loro: {e}"))?; }
    let changed = dest.ed.doc.oplog_vv() != n0;
    if changed { dest.ed.remote_changed(); }
    dest.add_plugin_states(parts.plugins);
    dest.dirty = true;
    Ok(if changed { format!("Brought in the new edits from “{name}”. The project as it was is a version.") } else { format!("“{name}” had nothing new.") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_from_elsewhere_finds_its_project_and_brings_in_its_edits() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let ours = crate::projects::create(root.path(), Some("Night Drive")).unwrap();
        // Another Mac's copy: the same file, edited there.
        let copy_dir = other.path().join("Night Drive");
        std::fs::create_dir_all(&copy_dir).unwrap();
        let copy = copy_dir.join("Night Drive.togeda");
        std::fs::copy(&ours, &copy).unwrap();
        // A project the Mac doesn't have, and a file inside the projects folder, are not twins.
        assert_eq!(twin_of(&copy, root.path()).as_deref(), Some(ours.as_path()));
        assert_eq!(twin_of(&ours, root.path()), None);
        let mut theirs = EditDoc::open(&copy, "t").unwrap();
        assert!(!has_new_edits(&EditDoc::open(&ours, "t").unwrap(), &copy).unwrap());
        theirs.ed.tx("Add Section", |e| { e.add_marker(960.0, "Chorus"); });
        theirs.dirty = true;
        theirs.save().unwrap();
        // This Mac meanwhile did its own thing.
        let mut mine = EditDoc::open(&ours, "me").unwrap();
        mine.ed.tx("Add Track", |e| { e.add_track("Bass", None, None); });
        assert!(has_new_edits(&mine, &copy).unwrap());
        let line = bring_in(&mut mine, &copy).unwrap();
        assert!(line.starts_with("Brought in the new edits from “Night Drive”."));
        let s = mine.song();
        assert_eq!(s.markers.len(), 1, "their edit came");
        assert!(s.tracks.iter().any(|t| t.name == "Bass"), "ours stayed");
        assert!(mine.versions.iter().any(|v| v.name.as_deref() == Some("Before bringing in “Night Drive”")), "a version first");
        // Nothing new the second time.
        assert!(!has_new_edits(&mine, &copy).unwrap());
    }
}
