//! `<file>.lock`, shared with `togeda` (`togeda_project::file::lock`): a save takes it and brings in the file's
//! newest edits first.
use anyhow::Result;
use std::path::Path;

pub fn lock(file: &Path) -> Result<project::file::FileLock> {
    project::file::lock(file, |_, l| format!("{} is being written by an agent; try again", l.display()))
}
