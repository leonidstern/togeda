//! M6: working with agents on this computer. An agent is `togeda` (the Rust CLI or the TS one) editing the project's
//! `.togeda`. While this window has the project open it
//!
//! * keeps a heartbeat in the project's folder (`.togeda-window`: pid, time, `inbox: false`) so `togeda` knows a
//!   window is here but writes the file itself (this editor answers no inbox), and
//! * watches the file and merges what an agent saved into the open doc, live (Loro import: nothing of yours is
//!   replaced), then tells every panel the song changed.
//!
//! Saving takes the same `<file>.lock` as `togeda` and brings in the file's newest edits first.

use std::{fs, path::{Path, PathBuf}, time::{Duration, SystemTime}};

use anyhow::Result;
use gpui::{App, Entity};

use crate::panels::Doc;

/// The folder the heartbeat lives in: the project's own folder (a backup or alternative has its own).
fn folder(file: &Path) -> PathBuf { file.parent().map(Path::to_path_buf).unwrap_or_default() }

/// `<file>.lock`, shared with `togeda` (`togeda_project::file::lock`).
pub fn lock(file: &Path) -> Result<project::file::FileLock> {
    project::file::lock(file, |_, l| format!("{} is being written by an agent; try again", l.display()))
}

/// Writes the heartbeat (`dirty`: edits not in the file yet; `togeda` then reads the file as it is).
pub fn heartbeat(file: &Path, dirty: bool) {
    let at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let v = serde_json::json!({ "pid": std::process::id(), "at": at, "inbox": false, "dirty": dirty });
    let dir = folder(file);
    let tmp = dir.join(".togeda-window.tmp");
    if fs::write(&tmp, v.to_string()).is_ok() { let _ = fs::rename(&tmp, dir.join(".togeda-window")); }
}

pub fn heartbeat_end(file: &Path) { let _ = fs::remove_file(folder(file).join(".togeda-window")); }

fn stamp(file: &Path) -> Option<(SystemTime, u64)> {
    let m = fs::metadata(file).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Starts the heartbeat and the watcher for the open project. `on_brought_in` gets a line for the status bar.
pub fn attach(doc: &Entity<Doc>, cx: &mut App, on_brought_in: impl Fn(String) + 'static) {
    let file = doc.read(cx).path().to_path_buf();
    let doc = doc.downgrade();
    cx.spawn(async move |cx| {
        let mut seen = stamp(&file);
        let mut beat = 0u32;
        loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            if beat % 4 == 0 {
                match doc.read_with(cx, |d, _| d.dirty()) {
                    Ok(dirty) => heartbeat(&file, dirty),
                    Err(_) => break,
                }
            }
            beat = beat.wrapping_add(1);
            let now = stamp(&file);
            if now == seen || now.is_none() { continue; }
            seen = now;
            // The window's own save: nothing to bring in (and no file read on the window's thread after every edit).
            if doc.read_with(cx, |d, _| d.edit.wrote_it()).unwrap_or(false) { continue; }
            let r = doc.update(cx, |d, cx| d.bring_in(cx));
            match r {
                Ok(Ok(true)) => on_brought_in("Brought in an agent's edits".into()),
                Ok(Ok(false)) => {}
                Ok(Err(e)) => on_brought_in(format!("Couldn't read the file: {e}")),
                Err(_) => break,
            }
        }
        heartbeat_end(&file);
    })
    .detach();
}
