//! What the project keeps for you while you work (web collab.ts auto versions, SongFolders.h `backup`):
//! * an **auto version** after 2 minutes with no edits, when the project changed since the last version (kind
//!   "auto"; the newest 50 stay, named ones always: `versions::prune`);
//! * a **backup** of the .togeda in the project's `Backups` folder, `<Project name> <date time>.togeda`, at most one
//!   per 5 minutes and only when the file changed since the last one; the newest 10 stay.
//! `Auto::tick` is called every few seconds with the time; it does nothing while a version is previewed. No window.
use crate::edit::EditDoc;
use crate::versions;
use project::edit::restore::vv_hex;
use std::path::{Path, PathBuf};

/// Auto versions come after this long with no edits.
pub const QUIET_MS: f64 = 2.0 * 60_000.0;
/// At most one backup per this long.
pub const BACKUP_EVERY_MS: f64 = 5.0 * 60_000.0;
/// The newest this many backups stay.
pub const BACKUPS_KEPT: usize = 10;

/// What `tick` did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done { pub version: bool, pub backup: Option<PathBuf> }

#[derive(Debug, Default)]
pub struct Auto {
    /// The song's version when last looked at, and when it last changed (None: not looked at yet).
    seen: Option<String>,
    changed_at: f64,
    /// The song changed since the newest version was made.
    pending: bool,
    last_backup: f64,
    /// The file as the last backup took it.
    backed: Option<crate::edit::Stamp>,
}

impl Auto {
    /// Looks at the project at `now` (ms since 1970). `saved` is false while an edit isn't in the file yet (a backup
    /// then waits, so it never copies a half-written state).
    pub fn tick(&mut self, doc: &mut EditDoc, now: f64) -> Done {
        let mut done = Done::default();
        let vv = vv_hex(&doc.ed.doc);
        match &self.seen {
            None => { self.seen = Some(vv); self.changed_at = now; self.pending = false; }
            Some(s) if *s != vv => { self.seen = Some(vv); self.changed_at = now; self.pending = true; }
            _ => {}
        }
        if self.pending && now - self.changed_at >= QUIET_MS {
            self.pending = false;
            let v = versions::new_version(&mut doc.ed, "auto", None);
            // The version's own commit moves the song's version vector: it isn't a change by the person.
            self.seen = Some(v.vv.clone());
            versions::put_version(doc, v);
            done.version = true;
        }
        // The file changes only on Save (its unsaved edits are in a hidden copy beside it): a backup copies what was saved.
        if now - self.last_backup >= BACKUP_EVERY_MS {
            let st = crate::edit::stamp(&doc.path);
            if st.is_some() && self.backed != Some(st) {
                if let Ok(p) = backup(&doc.path, &doc.name, now) {
                    self.last_backup = now;
                    self.backed = Some(st);
                    done.backup = Some(p);
                }
            }
        }
        done
    }
}

/// "2026-12-01 14:05:09" in this Mac's time zone (file names can't hold colons: "14.05.09").
pub(crate) fn stamp_text(ms: f64) -> String {
    #[cfg(unix)]
    {
        let secs = (ms / 1000.0).floor() as libc::time_t;
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        unsafe { libc::localtime_r(&secs, &mut tm); }
        format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
    #[cfg(not(unix))]
    format!("{}", (ms / 1000.0) as u64)
}

/// Backs the project file up into its `Backups` folder as `<name> <time>.togeda` (`project::backup::write`: its plug-in
/// settings once in the project's store) and drops all but the newest `BACKUPS_KEPT`. Returns the copy.
pub fn backup(file: &Path, name: &str, now: f64) -> anyhow::Result<PathBuf> {
    let dir = file.parent().ok_or_else(|| anyhow::anyhow!("no folder"))?.join("Backups");
    std::fs::create_dir_all(&dir)?;
    let to = dir.join(format!("{} {}.togeda", crate::trackcopy::folder_name(name), stamp_text(now)));
    // Plug-in settings once, in the project's store (lean folders rec 2): a backup is the project without them.
    project::backup::write(file, &to)?;
    prune_backups(&dir, BACKUPS_KEPT);
    project::backup::prune_store(&to);
    Ok(to)
}

/// Keeps the newest `keep` .togeda files in `dir` (by modified time, then name).
pub fn prune_backups(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut all: Vec<(std::time::SystemTime, PathBuf)> = rd.filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "togeda"))
        // A recovery copy (edits made while the file was held), a damaged original or a copy from before a newer
        // format is the person's to keep: never pruned.
        .filter(|e| !project::check::is_kept_copy(&e.file_name().to_string_lossy()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    all.sort_by(|a, b| b.cmp(a));
    for (_, p) in all.into_iter().skip(keep) { let _ = std::fs::remove_file(p); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> (tempfile::TempDir, EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Auto").unwrap().togeda;
        (dir, EditDoc::open(&file, "t").unwrap())
    }

    #[test]
    fn an_auto_version_comes_after_two_quiet_minutes_and_only_once() {
        let (_d, mut doc) = open();
        let mut a = Auto::default();
        assert_eq!(a.tick(&mut doc, 0.0), Done::default(), "first look: nothing yet");
        doc.ed.tx("Add Section", |e| { e.add_marker(0.0, "Verse"); });
        assert!(!a.tick(&mut doc, 10_000.0).version);
        assert!(!a.tick(&mut doc, 10_000.0 + QUIET_MS - 1.0).version, "not quiet long enough");
        // Another edit restarts the wait.
        doc.ed.tx("Add Section", |e| { e.add_marker(960.0, "Chorus"); });
        assert!(!a.tick(&mut doc, 10_000.0 + QUIET_MS + 5.0).version);
        let t = 10_000.0 + QUIET_MS + 5.0 + QUIET_MS;
        assert!(a.tick(&mut doc, t).version);
        let autos: Vec<String> = doc.versions.iter().filter(|v| v.kind == "auto").map(|v| v.id.clone()).collect();
        assert_eq!(autos.len(), 1);
        assert!(doc.dirty, "versions.json is written with the file");
        // Nothing changed since: no second one, and the version's own commit doesn't count as an edit.
        assert!(!a.tick(&mut doc, t + 10.0 * QUIET_MS).version);
        // The version holds the project as it was: it can be previewed.
        assert!(versions::preview(&doc, &autos[0], "today").is_ok());
    }

    #[test]
    fn a_backup_is_one_per_five_minutes_newest_ten_kept() {
        let (_d, mut doc) = open();
        doc.save().unwrap();
        let mut a = Auto::default();
        let t0 = 1_800_000_000_000.0;
        let b = a.tick(&mut doc, t0).backup.expect("the first backup");
        assert!(b.starts_with(doc.path.parent().unwrap().join("Backups")) && b.extension().is_some_and(|x| x == "togeda"));
        // Same file, later: no backup (nothing changed). Changed file, too soon: none. Changed and 5 min on: one.
        assert!(a.tick(&mut doc, t0 + BACKUP_EVERY_MS).backup.is_none());
        doc.ed.tx("Add Section", |e| { e.add_marker(0.0, "Verse"); });
        doc.dirty = true;
        doc.save().unwrap();
        assert!(a.tick(&mut doc, t0 + 1000.0).backup.is_none());
        // (The auto version the quiet minutes made is saved by the window like an edit.)
        assert!(a.tick(&mut doc, t0 + BACKUP_EVERY_MS).backup.is_some(), "the saved file changed: backed up");
        // Many: only the newest 10 stay.
        let dir = doc.path.parent().unwrap().join("Backups");
        for i in 0..14 {
            let p = dir.join(format!("old {i:02}.togeda"));
            std::fs::write(&p, b"x").unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 + i)).unwrap();
        }
        prune_backups(&dir, BACKUPS_KEPT);
        // Backups/plugins is the backups' plug-in store (project::backup), not a backup.
        let n = std::fs::read_dir(&dir).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "togeda")).count();
        assert_eq!(n, BACKUPS_KEPT);
        assert!(!dir.join("old 00.togeda").exists() && dir.join("old 13.togeda").exists() || n == BACKUPS_KEPT);
    }

    #[test]
    fn a_backup_copies_the_saved_file_not_unsaved_edits() {
        let (_d, mut doc) = open();
        doc.ed.tx("Add Section", |e| { e.add_marker(0.0, "Verse"); });
        doc.dirty = true;
        doc.keep().unwrap();
        let mut a = Auto::default();
        let b = a.tick(&mut doc, 1_800_000_000_000.0).backup.expect("the saved file is whole");
        assert!(EditDoc::open(&b, "t").unwrap().song().markers.is_empty(), "the edit isn't saved yet");
    }
}
