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
use std::collections::HashSet;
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
<<<<<<< HEAD
        // The very same file (a link to this folder) is not another copy.
        .filter(|f| canon(f) != mine)
=======
}

/// What the file would add: true when it holds edits (of the song) this project doesn't.
pub fn has_new_edits(ours: &EditDoc, theirs: &Path) -> Result<bool> {
    let parts = project::read_parts(theirs)?;
    let fork = Editor::new(ours.ed.doc.fork(), None, "bring-in", Env::real());
    let before = fork.doc.oplog_vv();
    fork.doc.import(&parts.song).map_err(|e| anyhow!("song.loro: {e}"))?;
    Ok(fork.doc.oplog_vv() != before)
}

/// Peers in the file's song and comments that this project's docs don't hold yet and that aren't in `mine`. An online
/// project takes only this account's edits (CD-55): `mine` is the peers known to be this account's, besides the
/// doc's own. Empty: nothing foreign.
pub fn foreign_peers(ours: &EditDoc, theirs: &Path, mine: &HashSet<loro::PeerID>) -> Result<Vec<loro::PeerID>> {
    let parts = project::read_parts(theirs)?;
    let mut out: Vec<loro::PeerID> = vec![];
    let mut scan = |doc: &loro::LoroDoc, bytes: &[u8]| -> Result<()> {
        let have = doc.oplog_vv();
        let f = doc.fork();
        f.import(bytes).map_err(|e| anyhow!("{e}"))?;
        for (p, end) in f.oplog_vv().iter() {
            let had = have.get(p).copied().unwrap_or(0);
            if *end > had && !mine.contains(p) && !have.contains_key(p) && !out.contains(p) { out.push(*p); }
        }
        Ok(())
    };
    scan(&ours.ed.doc, &parts.song)?;
    if let Some(b) = &parts.comments { scan(&ours.ed.comments.clone().unwrap_or_default(), b)?; }
    Ok(out)
}

/// The sounds the project's clips use that `theirs`' Audio Files holds and ours lacks, copied (by SHA-256) into ours.
/// Returns how many came.
fn bring_sounds(dest: &EditDoc, theirs: &Path) -> usize {
    let (Some(mine), Ok(file)) = (dest.path.parent(), crate::session::find_togeda(theirs)) else { return 0 };
    let Some(from) = file.parent().map(|d| d.join("Audio Files")) else { return 0 };
    let Ok(rd) = std::fs::read_dir(&from) else { return 0 };
    let used: HashSet<String> = dest.song().clips.iter().filter_map(|c| c.blob.clone()).collect();
    let mut have: HashSet<String> = std::fs::read_dir(mine.join("Audio Files")).into_iter().flatten().filter_map(|e| e.ok())
        .filter_map(|e| std::fs::read(e.path()).ok()).map(|b| crate::import::sha256(&b)).collect();
    let mut n = 0;
    for p in rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && crate::import::is_sound(p)) {
        let Ok(bytes) = std::fs::read(&p) else { continue };
        let h = crate::import::sha256(&bytes);
        if used.contains(&h) && !have.contains(&h) && crate::import::keep(mine, &p, &bytes).is_ok() { have.insert(h); n += 1; }
    }
    n
}

/// Bring In: a version of the project as it is now ("Before bringing in “<name>”"), then the file's edits merged
/// in (history never rewinds), its comments, versions and plug-in settings, and the sounds its clips use. Returns
/// the sentence for the status line.
pub fn bring_in(dest: &mut EditDoc, theirs: &Path) -> Result<String> { bring_in_as(dest, theirs, None) }

/// `bring_in` for an online project: `Some(mine)` takes only this account's edits (CD-55) and refuses the file
/// (nothing changes) when it holds anyone else's; the caller then offers to open it as a new project.
pub fn bring_in_as(dest: &mut EditDoc, theirs: &Path, online_mine: Option<&HashSet<loro::PeerID>>) -> Result<String> {
    let name = project::read_parts(theirs).ok().and_then(|p| p.name).unwrap_or_else(|| "the other copy".into());
    if let Some(mine) = online_mine
        && !foreign_peers(dest, theirs, mine)?.is_empty() {
        return Err(anyhow!("“{name}” has edits by other people. Only their own Togeda can send those to this project. Open it as a new project instead."));
    }
    let before = versions::new_version(&mut dest.ed, "restore", Some(format!("Before bringing in “{name}”")));
    versions::put_version(dest, before);
    let parts = project::read_parts(theirs)?;
    let n0 = dest.ed.doc.oplog_vv();
    dest.ed.doc.import(&parts.song).map_err(|e| anyhow!("song.loro: {e}"))?;
    let mut changed = dest.ed.doc.oplog_vv() != n0;
    if let (Some(c), Some(b)) = (&dest.ed.comments, &parts.comments) {
        let v = c.oplog_vv();
        c.import(b).map_err(|e| anyhow!("comments.loro: {e}"))?;
        changed |= c.oplog_vv() != v;
    }
    changed |= dest.take_comments(&parts)?;
    changed |= dest.take_versions(&parts);
    if changed { dest.ed.remote_changed(); }
    dest.add_plugin_states(parts.plugins);
    let sounds = bring_sounds(dest, theirs);
    dest.dirty = true;
    Ok(if changed { format!("Brought in the new edits from “{name}”{}. The project as it was is a version.", if sounds > 0 { format!(" and {sounds} sound{}", if sounds == 1 { "" } else { "s" }) } else { String::new() }) } else { format!("“{name}” had nothing new.") })
}

/// "Open as New Project" for a copy an online project refused: the copy's folder (the file and its Audio Files) goes
/// into `root` as a project of its own, under a free name and a new project id, and is saved there. Returns its .togeda.
pub fn open_as_new(theirs: &Path, root: &Path) -> Result<PathBuf> {
    let file = crate::session::find_togeda(theirs)?;
    let name = project::read_parts(&file).ok().and_then(|p| p.name)
        .or_else(|| file.file_stem().map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| "Project".into());
    let folder = crate::projects::free_name(root, &name);
    let dir = root.join(&folder);
    for sub in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(dir.join(sub))?; }
    let dest = dir.join(format!("{folder}.togeda"));
    std::fs::copy(&file, &dest)?;
    if let Some(from) = file.parent().map(|d| d.join("Audio Files")) {
        for e in std::fs::read_dir(from).into_iter().flatten().filter_map(|e| e.ok()).filter(|e| e.path().is_file()) {
            let _ = std::fs::copy(e.path(), dir.join("Audio Files").join(e.file_name()));
        }
    }
    let mut doc = EditDoc::open(&dest, "gpui")?;
    doc.set_project_id(project::util::uuid_v4());
    doc.save()?;
    Ok(dest)
>>>>>>> wt/filea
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

    #[test]
    fn bring_in_takes_sounds_versions_and_refuses_foreign_peers_for_an_online_project() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let ours = crate::projects::create(root.path(), Some("Night Drive")).unwrap();
        let copy_dir = other.path().join("Night Drive");
        std::fs::create_dir_all(&copy_dir).unwrap();
        let copy = copy_dir.join("Night Drive.togeda");
        std::fs::copy(&ours, &copy).unwrap();
        // The copy adds a clip on a new sound in its own Audio Files, and a named version.
        let wav: Vec<u8> = (0..4800u32).map(|i| (i % 97) as u8).collect();
        let hash = crate::import::sha256(&wav);
        std::fs::create_dir_all(copy_dir.join("Audio Files")).unwrap();
        std::fs::write(copy_dir.join("Audio Files/Kick.wav"), &wav).unwrap();
        let mut theirs = EditDoc::open(&copy, "t").unwrap();
        theirs.ed.tx("Add Clip", |e| { crate::import::place_audio(e, &[(hash.clone(), 4800.0, "Kick".into())], None, None, 0.0, false); });
        let v = versions::new_version(&mut theirs.ed, "named", Some("Their mix".into()));
        versions::put_version(&mut theirs, v);
        theirs.dirty = true;
        theirs.save().unwrap();
        // An online project takes only its account's peers: this copy's are nobody's here.
        let mut online = EditDoc::open(&ours, "me").unwrap();
        let err = bring_in_as(&mut online, &copy, Some(&HashSet::new())).unwrap_err().to_string();
        assert!(err.contains("other people"), "{err}");
        assert!(online.song().clips.is_empty() && online.versions.is_empty(), "nothing changed");
        // A local project takes all of it.
        let mut mine = EditDoc::open(&ours, "me").unwrap();
        let line = bring_in(&mut mine, &copy).unwrap();
        assert!(line.contains("1 sound"), "{line}");
        let kept = std::fs::read_dir(root.path().join("Night Drive/Audio Files")).unwrap().filter_map(|e| e.ok()).any(|e| crate::import::sha256(&std::fs::read(e.path()).unwrap()) == hash);
        assert!(kept, "the sound came");
        assert!(mine.versions.iter().any(|v| v.name.as_deref() == Some("Their mix")));
        assert!(mine.versions.iter().any(|v| v.name.as_deref() == Some("Before bringing in “Night Drive”")));
    }

    #[test]
    fn open_as_new_makes_a_separate_project_with_its_sounds() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let ours = crate::projects::create(root.path(), Some("Night Drive")).unwrap();
        let dir = other.path().join("Night Drive");
        std::fs::create_dir_all(dir.join("Audio Files")).unwrap();
        std::fs::copy(&ours, dir.join("Night Drive.togeda")).unwrap();
        std::fs::write(dir.join("Audio Files/Kick.wav"), b"abc").unwrap();
        let made = open_as_new(&dir, root.path()).unwrap();
        assert_eq!(made, root.path().join("Night Drive 2/Night Drive 2.togeda"));
        assert!(root.path().join("Night Drive 2/Audio Files/Kick.wav").exists());
        let (a, b) = (project::read_parts(&ours).unwrap().project, project::read_parts(&made).unwrap().project);
        assert!(a.is_some() && b.is_some() && a != b, "its own id");
    }
}
