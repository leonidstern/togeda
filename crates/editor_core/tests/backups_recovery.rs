//! Backups and crash recovery: reopening never pushes out older backups, a project's own name never makes its
//! backups "kept", and a version saved only in the hidden copy is offered after a crash.
use editor_core::autosave::{Auto, BACKUPS_KEPT, BACKUP_EVERY_MS};
use editor_core::edit::{unsaved_path, EditDoc};
use editor_core::{crash, fixture, versions};
use std::path::{Path, PathBuf};

fn project(dir: &Path, name: &str) -> PathBuf { fixture::make_project(dir, name).unwrap().togeda }

fn backups(file: &Path) -> Vec<PathBuf> {
    let dir = file.parent().unwrap().join("Backups");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "togeda")).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Opening a project again (a new launch, a tab that slept and wakes, Open Recent) with a saved file the last backup
/// already holds makes no new backup: "only when the file changed since the last one".
#[test]
fn reopening_an_unchanged_project_makes_no_second_backup() {
    let dir = tempfile::tempdir().unwrap();
    let file = project(dir.path(), "Reopen");
    let t0 = 1_800_000_000_000.0;
    {
        let doc = EditDoc::open(&file, "t").unwrap();
        assert!(Auto::default().tick(&doc, t0).backup.is_some(), "the first backup");
    }
    // The window opens it again a minute later; nothing was saved in between.
    let doc = EditDoc::open(&file, "t").unwrap();
    let again = Auto::default().tick(&doc, t0 + 60_000.0).backup;
    assert!(again.is_none(), "the saved file is the one the newest backup holds, yet a copy was made: {again:?}");
}

/// The consequence: opening a project ten times without saving pushes every real backup (of earlier saves) out of the
/// newest 10, leaving ten copies of the same file.
#[test]
fn reopening_without_saving_prunes_the_backups_of_earlier_saves() {
    let dir = tempfile::tempdir().unwrap();
    let file = project(dir.path(), "Prune");
    let t0 = 1_800_000_000_000.0;
    // A backup of an older saved state.
    let older = {
        let doc = EditDoc::open(&file, "t").unwrap();
        Auto::default().tick(&doc, t0).backup.unwrap()
    };
    // The person saves an edit once.
    {
        let mut doc = EditDoc::open(&file, "t").unwrap();
        doc.ed.tx("Add Section", |e| { e.add_marker(0.0, "Verse"); });
        doc.dirty = true;
        doc.save().unwrap();
    }
    // Then opens it on BACKUPS_KEPT later days without changing anything.
    for i in 1..=BACKUPS_KEPT as u64 {
        std::thread::sleep(std::time::Duration::from_millis(15)); // distinct modified times
        let doc = EditDoc::open(&file, "t").unwrap();
        Auto::default().tick(&doc, t0 + (i as f64) * 86_400_000.0);
    }
    let left = backups(&file);
    assert!(older.exists(), "the backup of the earlier saved state was pruned; Backups now holds {} copies: {left:?}", left.len());
}

/// Save Version… while an agent holds the file (try_save -> Ok(false): "Not saved yet") leaves the new version only in
/// the hidden copy. After a crash, that copy must be offered for recovery, or the named version is lost.
#[test]
fn a_crash_after_an_unsaved_version_change_offers_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let file = project(dir.path(), "Version Crash");
    let mut doc = EditDoc::open(&file, "t").unwrap();
    versions::save_named(&mut doc, "Mix 1").unwrap();
    // try_save found the lock busy: nothing written to the file; the window keeps the hidden copy.
    doc.keep().unwrap();
    assert!(doc.unsaved() && unsaved_path(&file).exists());
    assert!(project::read_parts(&unsaved_path(&file)).unwrap().versions.iter().any(|v| v.name.as_deref() == Some("Mix 1")));
    // Togeda crashes; the next launch checks the copy.
    assert!(crash::newer_copy(&file).is_some(), "the copy holds a version the file doesn't, but Recover isn't offered");
}

/// Backups of a project whose name happens to contain " (damaged " (or " (before format ") are pruned like any
/// other: only the copies Togeda itself set aside are kept for good.
#[test]
fn backups_of_a_project_named_with_damaged_are_still_pruned() {
    let dir = tempfile::tempdir().unwrap();
    let file = project(dir.path(), "Demo (damaged goods)");
    let doc = EditDoc::open(&file, "t").unwrap();
    let t0 = 1_800_000_000_000.0;
    for i in 0..(BACKUPS_KEPT + 3) {
        std::thread::sleep(std::time::Duration::from_millis(15));
        editor_core::autosave::backup(&doc.path, &doc.name, t0 + i as f64 * BACKUP_EVERY_MS).unwrap();
    }
    assert!(backups(&file).len() <= BACKUPS_KEPT, "{} backups kept: a project's own name makes them 'kept copies'", backups(&file).len());
}
