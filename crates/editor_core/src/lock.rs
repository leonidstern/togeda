//! `<file>.lock`, shared with `togeda` (`togeda_project::file::lock`): a save takes it and brings in the file's
//! newest edits first.
use anyhow::Result;
use std::path::Path;

pub fn lock(file: &Path) -> Result<project::file::FileLock> {
    project::file::lock(file, |_, l| format!("{} is being written by an agent; try again", l.display()))
}

/// One try, never waiting (the window's thread): `project::file::LockBusy` when an agent holds it.
pub fn try_lock(file: &Path) -> Result<project::file::FileLock> {
    project::file::lock_for(file, |_, l| format!("{} is being written by an agent; try again", l.display()), std::time::Duration::ZERO)
}
