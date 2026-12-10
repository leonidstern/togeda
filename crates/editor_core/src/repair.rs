//! What opening a project checks first (Leo 2026-12-02, recs 2 and 3):
//! * a damaged `.togeda` opens with what can be read (`project::check`): the damaged file is copied untouched into
//!   Backups as `<name> (damaged <date time>).togeda` first, and only then is the repaired one written in its place;
//!   one line says what was repaired or is missing;
//! * a file of an older format (none in its `togeda.json`: older than formats) is copied into Backups as
//!   `<name> (before format N).togeda` before the next save writes the new one.
//! Both copies are kept: the timed backups' pruning skips them (`project::check::is_kept_copy`).
//! Clips whose audio is missing are said by the connect (`AudioStatus::note_missing`), as before.
use project::check::{backups_of, fill_from_backups, older_format, salvage};
use project::file::FORMAT;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Lines waiting for the info bar, by project file (said once the project connects).
static NOTES: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

/// The lines kept for `file` (taken: each is said once).
pub fn take_notes(file: &Path) -> Vec<String> {
    let mut n = NOTES.lock().unwrap();
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *n).into_iter().partition(|(f, _)| f == file);
    *n = rest;
    mine.into_iter().map(|(_, l)| l).collect()
}

/// Keeps a line for the info bar of `file`'s project (said once it connects).
pub fn note(file: &Path, line: String) { NOTES.lock().unwrap().push((file.to_path_buf(), line)); }

/// What `check` did.
#[derive(Debug, Default, PartialEq)]
pub struct Checked {
    /// The line for the person, when there is something to say.
    pub line: Option<String>,
    /// The damaged original's copy in Backups (written before the repaired file).
    pub damaged_copy: Option<PathBuf>,
    /// The older format's copy in Backups.
    pub before_copy: Option<PathBuf>,
}

fn copy_synced(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(d) = to.parent() { std::fs::create_dir_all(d)?; }
    std::fs::copy(from, to)?;
    std::fs::File::open(to)?.sync_all()?;
    project::file::sync_dir(to);
    Ok(())
}

/// Checks the project file before it opens; repairs it and keeps copies as above. `now` is ms since 1970. Never fails:
/// a file that can't be read at all is left for the open to say why.
pub fn check(file: &Path, now: f64) -> Checked {
    let mut out = Checked::default();
    let read = || -> Option<project::check::Salvaged> {
        let mut s = salvage(file).ok()?;
        if s.found.song_bad || s.found.plugins_bad > 0 || !s.found.plugins_missing.is_empty() { fill_from_backups(&mut s, &backups_of(file)); }
        Some(s)
    };
    let Some(mut s) = read() else { return out };
    // A damaged file is read again under the writers' lock, so a save that landed meanwhile isn't written over.
    let _lock = if s.found.damaged() {
        let Ok(l) = crate::lock::lock(file) else { return out };
        let Some(again) = read() else { return out };
        s = again;
        Some(l)
    } else { None };
    let stem = file.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    let name = s.parts.name.clone().unwrap_or(stem);
    let base = crate::trackcopy::folder_name(&name);
    let backups = file.parent().unwrap_or(Path::new(".")).join("Backups");
    let words = s.found.words().join("; ");
    if s.found.song_bad && s.found.song_from.is_none() {
        out.line = Some(format!("“{name}” is damaged and none of its backups could be read, so Togeda left it as it is."));
        return out;
    }
    if s.found.damaged() && _lock.is_some() {
        // The original first, untouched; nothing is written over it unless the copy is on the disk.
        let to = backups.join(format!("{base} (damaged {}).togeda", crate::autosave::stamp_text(now)));
        if let Err(e) = copy_synced(file, &to) {
            out.line = Some(format!("“{name}” is damaged, and Togeda couldn't keep a copy of it ({e}), so it opens what it can and saves nothing over it."));
            return out;
        }
        out.damaged_copy = Some(to);
        let tmp = file.with_extension("togeda.tmp");
        let wrote = project::file::write_parts(&tmp, &s.parts, now).and_then(|()| std::fs::rename(&tmp, file).map_err(Into::into));
        if wrote.is_err() { let _ = std::fs::remove_file(&tmp); return out; }
        project::file::sync_dir(file);
        out.line = Some(format!("Togeda repaired “{name}”: {words}. The damaged file is in Backups."));
        return out;
    }
    if !words.is_empty() { out.line = Some(format!("“{name}”: {words}.")); }
    if older_format(s.format) {
        let to = backups.join(format!("{base} (before format {FORMAT}).togeda"));
        if !to.exists() {
            match copy_synced(file, &to) {
                Ok(()) => out.before_copy = Some(to),
                Err(e) => out.line = Some(format!("Togeda couldn't keep a copy of “{name}” in its older format ({e}); the next save writes the new format.")),
            }
        }
    }
    out
}

/// `check` at open, its line kept for the info bar (`take_notes`).
pub fn on_open(file: &Path) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    let c = check(file, now);
    if let Some(l) = c.line {
        eprintln!("{l}");
        NOTES.lock().unwrap().push((file.to_path_buf(), l));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::file::{read_parts, write_parts};

    fn project() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let f = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        (dir, f)
    }

    #[test]
    fn a_sound_project_is_left_alone() {
        let (_d, f) = project();
        let before = std::fs::read(&f).unwrap();
        assert_eq!(check(&f, 1.8e12), Checked::default());
        assert_eq!(std::fs::read(&f).unwrap(), before);
    }

    #[test]
    fn a_damaged_file_is_copied_first_then_repaired_and_said() {
        let (_d, f) = project();
        let mut p = read_parts(&f).unwrap();
        p.comments = Some(b"not loro".to_vec());
        write_parts(&f, &p, 0.0).unwrap();
        let original = std::fs::read(&f).unwrap();
        let c = check(&f, 1.8e12);
        let copy = c.damaged_copy.expect("the original is kept");
        assert!(copy.starts_with(f.parent().unwrap().join("Backups")));
        assert!(copy.file_name().unwrap().to_string_lossy().starts_with("Night Drive (damaged "));
        assert_eq!(std::fs::read(&copy).unwrap(), original, "untouched");
        let line = c.line.unwrap();
        assert!(line.contains("repaired “Night Drive”") && line.contains("comments couldn't be read") && line.contains("Backups"), "{line}");
        // The file opens now, with its history, and a second open finds nothing.
        assert!(read_parts(&f).unwrap().comments.is_none());
        crate::edit::EditDoc::open(&f, "t").unwrap();
        assert_eq!(check(&f, 1.8e12 + 1.0), Checked::default());
        // The kept copy is never pruned with the timed backups.
        crate::autosave::prune_backups(&f.parent().unwrap().join("Backups"), 0);
        assert!(copy.exists());
    }

    #[test]
    fn an_unreadable_history_comes_back_from_a_backup() {
        let (_d, f) = project();
        crate::autosave::backup(&f, "Night Drive", 1.7e12).unwrap();
        let mut p = read_parts(&f).unwrap();
        p.song = b"\x01\x02broken".to_vec();
        write_parts(&f, &p, 0.0).unwrap();
        assert!(crate::edit::EditDoc::open(&f, "t").is_err(), "it doesn't open as it is");
        let c = check(&f, 1.8e12);
        assert!(c.damaged_copy.is_some() && c.line.unwrap().contains("came back from its backup"));
        crate::edit::EditDoc::open(&f, "t").unwrap();
    }

    #[test]
    fn an_older_format_is_copied_once_before_it_converts() {
        let (_d, f) = project();
        // A file from before formats: a bare history.
        let song = read_parts(&f).unwrap().song;
        std::fs::write(&f, &song).unwrap();
        let c = check(&f, 1.8e12);
        let copy = c.before_copy.expect("copied");
        assert_eq!(copy.file_name().unwrap().to_string_lossy(), format!("Night Drive (before format {FORMAT}).togeda"));
        assert_eq!(std::fs::read(&copy).unwrap(), song);
        assert!(c.line.is_none(), "nothing to say");
        // Opened again before a save: the copy isn't made twice.
        assert!(check(&f, 1.8e12).before_copy.is_none());
        // Once saved, the file has the current format: nothing more.
        let mut d = crate::edit::EditDoc::open(&f, "t").unwrap();
        d.dirty = true;
        d.save().unwrap();
        std::fs::remove_file(&copy).unwrap();
        assert!(check(&f, 1.8e12).before_copy.is_none());
    }

    #[test]
    fn notes_are_said_once_per_file() {
        NOTES.lock().unwrap().push((PathBuf::from("/x/a.togeda"), "one".into()));
        NOTES.lock().unwrap().push((PathBuf::from("/x/b.togeda"), "two".into()));
        assert_eq!(take_notes(Path::new("/x/a.togeda")), ["one"]);
        assert!(take_notes(Path::new("/x/a.togeda")).is_empty());
        assert_eq!(take_notes(Path::new("/x/b.togeda")), ["two"]);
    }
}
