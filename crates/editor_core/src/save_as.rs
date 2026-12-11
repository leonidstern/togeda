//! File › Save As… (#835): the open project, unsaved edits included, under a new name in a new place. The whole
//! folder comes along (Audio Files, Bounced Files, Backups, whatever else is the person's), the .togeda is written
//! fresh from the window under the folder's name, and the old project is left as it was last saved. The copy is a
//! new local project (its own id, not linked online), so it is never taken for the old one (`bringin::twin_of`).
//! `check` and `begin` run on the window's thread (they need the project); `Plan::copy_rest` may run anywhere.
use crate::edit::EditDoc;
use anyhow::{Result, anyhow, bail};
use std::path::{Path, PathBuf};

/// What Save As writes: the new folder and its .togeda (written by `begin`), and what is still to be copied there.
#[derive(Clone, Debug)]
pub struct Plan {
    pub folder: PathBuf,
    pub file: PathBuf,
    /// (from, to) files to copy, `to` inside `folder`.
    pub copies: Vec<(PathBuf, PathBuf)>,
    pub bytes: u64,
}

/// The folder a picked path names: a "<name>.togeda" typed in the save panel means the folder "<name>".
pub fn folder_of(picked: &Path) -> PathBuf {
    if picked.extension().is_some_and(|x| x.eq_ignore_ascii_case("togeda")) { picked.with_extension("") } else { picked.to_path_buf() }
}

fn canon(p: &Path) -> PathBuf {
    // A folder that isn't there yet: its parent's real path and its name.
    std::fs::canonicalize(p).unwrap_or_else(|_| match (p.parent(), p.file_name()) {
        (Some(d), Some(n)) => std::fs::canonicalize(d).unwrap_or_else(|_| d.to_path_buf()).join(n),
        _ => p.to_path_buf(),
    })
}

/// What the old folder holds that goes along: everything but its .togeda (written fresh), the window's own files
/// (hidden ones: the copy of unsaved edits, the inbox, the events log) and leftovers (.tmp, .lock). Audio a project
/// reads from outside its folder (an old alternative's Main's) comes into Audio Files.
fn to_copy(old_file: &Path, folder: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut out = vec![];
    let Some(old) = old_file.parent() else { return out };
    fn walk(from: &Path, to: &Path, depth: usize, out: &mut Vec<(PathBuf, PathBuf)>) {
        if depth > 32 { return; }
        let Ok(rd) = std::fs::read_dir(from) else { return };
        for e in rd.flatten() {
            let n = e.file_name();
            let s = n.to_string_lossy();
            if s.starts_with('.') || s.ends_with(".tmp") || s.ends_with(".lock") { continue; }
            let p = e.path();
            if p.is_dir() { walk(&p, &to.join(&n), depth + 1, out) } else if p.is_file() { out.push((p, to.join(&n))) }
        }
    }
    let Ok(rd) = std::fs::read_dir(old) else { return out };
    for e in rd.flatten() {
        let n = e.file_name();
        let s = n.to_string_lossy();
        if s.starts_with('.') || s.ends_with(".tmp") || s.ends_with(".lock") || s.ends_with(".togeda") { continue; }
        let p = e.path();
        if p.is_dir() { walk(&p, &folder.join(&n), 1, &mut out) } else if p.is_file() { out.push((p, folder.join(&n))) }
    }
    let own = canon(&old.join("Audio Files"));
    for dir in crate::trackcopy::audio_dirs(old_file).into_iter().filter(|d| canon(d) != own) {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let to = folder.join("Audio Files").join(e.file_name());
            if e.path().is_file() && !e.file_name().to_string_lossy().starts_with('.') && !out.iter().any(|(_, t)| *t == to) { out.push((e.path(), to)); }
        }
    }
    out
}

/// Why Save As can't write to `folder` (None: it can). `replace`: the person said Replace in the save panel (it asks
/// itself when the name is taken); a folder there is moved to the Trash then, as Apple's apps do, but only an empty
/// one or a Togeda project's: never this project's own folder, one holding it, one inside it, or any other folder.
pub fn refusal(old_file: &Path, folder: &Path, replace: bool) -> Option<String> {
    let old = canon(old_file.parent()?);
    let new = canon(folder);
    if new == old { return Some("That's where this project already is: File › Save (Cmd+S) saves it there".into()); }
    if new.starts_with(&old) { return Some("Pick a place outside this project's folder".into()); }
    if old.starts_with(&new) { return Some(format!("“{}” holds this project: pick another name", name(folder))); }
    if folder.exists() {
        if !replace { return Some(format!("“{}” already exists: pick another name", name(folder))); }
        if folder.is_dir() {
            let empty = std::fs::read_dir(folder).map(|mut d| d.next().is_none()).unwrap_or(false);
            if !empty && crate::session::find_togeda(folder).is_err() {
                return Some(format!("“{}” is a folder that isn't a Togeda project: pick another name", name(folder)));
            }
        }
    }
    None
}

fn name(p: &Path) -> String { p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() }

/// "1.2 GB", "340 MB", "12 KB".
pub fn size_words(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 { format!("{:.1} GB", b / 1e9) } else if b >= 1e6 { format!("{:.0} MB", b / 1e6) } else { format!("{:.0} KB", (b / 1e3).max(1.0)) }
}

/// Room needed on the new place's disk: the files, the .togeda (about the old one's size) and a little over.
fn needs(old_file: &Path, copies: &[(PathBuf, PathBuf)]) -> u64 {
    let files: u64 = copies.iter().filter_map(|(f, _)| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    files + std::fs::metadata(old_file).map(|m| m.len()).unwrap_or(0) + 1_000_000
}

/// Checks the place, the room, takes away what the person replaces, makes the folder and writes the new .togeda from
/// the window (`EditDoc::write_as`, a new local id). The rest is in `Plan::copies`. `free` is the disk's free bytes
/// (None: unknown, tried anyway).
pub fn begin(doc: &mut EditDoc, picked: &Path, replace: bool, free: Option<u64>) -> Result<Plan> {
    let folder = folder_of(picked);
    if let Some(why) = refusal(&doc.path, &folder, replace) { bail!(why); }
    if name(&folder).trim().is_empty() || name(&folder).starts_with('.') { bail!("Pick a name for the project"); }
    let copies = to_copy(&doc.path, &folder);
    let bytes = needs(&doc.path, &copies);
    if let Some(free) = free && free < bytes {
        bail!("Not enough room there: the project needs {}, the disk has {} free", size_words(bytes), size_words(free));
    }
    if folder.exists() { project::alt::to_trash(&folder).map_err(|e| anyhow!("couldn't move the old “{}” to the Trash: {e}", name(&folder)))?; }
    std::fs::create_dir_all(&folder)?;
    let made = (|| -> Result<PathBuf> {
        for sub in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(folder.join(sub))?; }
        doc.write_as(&folder, &project::util::uuid_v4())
    })();
    match made {
        Ok(file) => Ok(Plan { folder, file, copies, bytes }),
        Err(e) => { let _ = std::fs::remove_dir_all(&folder); Err(e) }
    }
}

impl Plan {
    /// Copies the rest of the folder (off the window's thread is fine). On failure the new folder goes, so nothing
    /// half made is left; the old project was never touched.
    pub fn copy_rest(&self) -> Result<()> {
        let r = (|| -> Result<()> {
            for (from, to) in &self.copies {
                if let Some(d) = to.parent() { std::fs::create_dir_all(d)?; }
                std::fs::copy(from, to).map_err(|e| anyhow!("{}: {e}", from.display()))?;
            }
            project::file::sync_dir(&self.file);
            Ok(())
        })();
        if r.is_err() { let _ = std::fs::remove_dir_all(&self.folder); }
        r
    }
}

/// Save As in one go (tests, and anything with no window): `begin`, then `copy_rest`, then the window's project is
/// done with its old place: its hidden copy of unsaved edits goes (they went to the new one, so the old project is
/// left as last saved and offers no Recover). Returns the new .togeda; the caller opens it there.
pub fn save_as(doc: &mut EditDoc, picked: &Path, replace: bool) -> Result<PathBuf> {
    let free = crate::record::free_bytes(&folder_of(picked));
    let plan = begin(doc, picked, replace, free)?;
    plan.copy_rest()?;
    doc.discard();
    Ok(plan.file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::unsaved_path;

    fn project(root: &Path, name: &str) -> PathBuf {
        let f = crate::fixture::make_project(root, name).unwrap().togeda;
        let dir = f.parent().unwrap();
        std::fs::create_dir_all(dir.join("Bounced Files")).unwrap();
        std::fs::write(dir.join("Bounced Files").join("Mix.wav"), b"mix").unwrap();
        std::fs::create_dir_all(dir.join("Backups")).unwrap();
        std::fs::write(dir.join("Backups").join(format!("{name} 1.togeda")), b"old backup").unwrap();
        f
    }
    fn audio(f: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(f.parent().unwrap().join("Audio Files")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        v.sort();
        v
    }

    /// #835: the whole folder under the new name in the new place, unsaved edits in it, a new local id; the old
    /// project as it was last saved, no hidden copy left to offer Recover.
    #[test]
    fn save_as_writes_the_whole_project_under_a_new_name_and_leaves_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let file = project(dir.path(), "Song");
        let bytes = std::fs::read(&file).unwrap();
        let mut doc = EditDoc::open(&file, "u1").unwrap();
        let before = doc.timeline().tracks[0].clips.len();
        let ids: Vec<String> = doc.timeline().tracks[0].clips.iter().take(1).map(|c| c.id.clone()).collect();
        doc.delete(&ids);
        doc.keep().unwrap();
        assert!(unsaved_path(&file).exists(), "the edit is in the hidden copy");

        let to = tempfile::tempdir().unwrap();
        let new = save_as(&mut doc, &to.path().join("Song Remix"), false).unwrap();
        assert_eq!(new, to.path().join("Song Remix").join("Song Remix.togeda"));
        let again = EditDoc::open(&new, "u1").unwrap();
        assert_eq!(again.timeline().tracks[0].clips.len(), before - 1, "the unsaved edit is in the new one");
        assert_eq!(again.name, "Song Remix", "under the new name");
        assert!(again.project_id().is_some() && again.project_id() != doc.project_id(), "a new local project");
        assert_eq!(audio(&new), audio(&file), "every audio file it plays");
        let nd = new.parent().unwrap();
        assert_eq!(std::fs::read(nd.join("Bounced Files").join("Mix.wav")).unwrap(), b"mix", "bounces too");
        assert!(nd.join("Backups").join("Song 1.togeda").exists(), "and backups");
        assert!(!nd.join("Song.togeda").exists(), "not the old file beside the new one");

        assert_eq!(std::fs::read(&file).unwrap(), bytes, "the old file is as last saved");
        assert!(!unsaved_path(&file).exists(), "and offers no Recover");
        assert_eq!(EditDoc::open(&file, "u1").unwrap().timeline().tracks[0].clips.len(), before);
    }

    /// Typing "<name>.togeda" in the panel names the folder "<name>".
    #[test]
    fn a_name_typed_with_togeda_names_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = project(dir.path(), "A");
        let mut doc = EditDoc::open(&file, "u1").unwrap();
        let new = save_as(&mut doc, &dir.path().join("B.togeda"), false).unwrap();
        assert_eq!(new, dir.path().join("B").join("B.togeda"));
    }

    /// Save As is the way out of read-only: it works there, and the locked file stays as it is.
    #[test]
    fn save_as_works_on_a_read_only_project() {
        let dir = tempfile::tempdir().unwrap();
        let file = project(dir.path(), "Locked");
        let mut p = std::fs::metadata(&file).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&file, p.clone()).unwrap();
        let mut doc = EditDoc::open(&file, "u1").unwrap();
        assert!(doc.read_only().is_some());
        let ids: Vec<String> = doc.timeline().tracks[0].clips.iter().take(1).map(|c| c.id.clone()).collect();
        let before = doc.timeline().tracks[0].clips.len();
        doc.delete(&ids);
        let bytes = std::fs::read(&file).unwrap();
        let new = save_as(&mut doc, &dir.path().join("Unlocked"), false).unwrap();
        let again = EditDoc::open(&new, "u1").unwrap();
        assert!(again.read_only().is_none(), "the new one can be written");
        assert_eq!(again.timeline().tracks[0].clips.len(), before - 1);
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        p.set_readonly(false);
        std::fs::set_permissions(&file, p).unwrap();
    }

    /// Refused: the same place, inside it, a folder holding it, a taken name without Replace, a folder that isn't a
    /// project even with Replace. Replace moves a project folder there to the Trash.
    #[test]
    fn save_as_refuses_the_same_place_and_replaces_only_projects() {
        let dir = tempfile::tempdir().unwrap();
        let file = project(dir.path(), "Here");
        let mut doc = EditDoc::open(&file, "u1").unwrap();
        let err = |doc: &mut EditDoc, p: PathBuf, r: bool| save_as(doc, &p, r).unwrap_err().to_string();
        assert!(err(&mut doc, dir.path().join("Here"), true).contains("already is"));
        assert!(err(&mut doc, dir.path().join("Here").join("Inner"), false).contains("outside"));
        assert!(err(&mut doc, dir.path().to_path_buf(), true).contains("holds this project"));
        let other = project(dir.path(), "Other");
        assert!(err(&mut doc, dir.path().join("Other"), false).contains("already exists"));
        std::fs::create_dir_all(dir.path().join("Stuff")).unwrap();
        std::fs::write(dir.path().join("Stuff").join("notes.txt"), b"x").unwrap();
        assert!(err(&mut doc, dir.path().join("Stuff"), true).contains("isn't a Togeda project"));
        assert!(dir.path().join("Stuff").join("notes.txt").exists(), "left alone");
        let new = save_as(&mut doc, &dir.path().join("Other"), true).unwrap();
        assert_eq!(new, other, "replaced");
        assert_eq!(EditDoc::open(&new, "u1").unwrap().name, "Other");
        assert!(dir.path().join(".Trash").exists(), "the old one went to the Trash");
    }

    /// Not enough room: refused before anything is written.
    #[test]
    fn save_as_refuses_without_room() {
        let dir = tempfile::tempdir().unwrap();
        let file = project(dir.path(), "Big");
        let mut doc = EditDoc::open(&file, "u1").unwrap();
        let e = begin(&mut doc, &dir.path().join("Copy"), false, Some(10)).unwrap_err().to_string();
        assert!(e.contains("Not enough room"), "{e}");
        assert!(!dir.path().join("Copy").exists());
    }
}
