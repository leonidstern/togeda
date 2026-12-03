//! Projects kept open by `togeda serve` (togeda.ts openKept): a serve opens a project once and opens it again only when
//! its file changed on disk since (the window wrote it, another togeda), so repeated commands skip reading the
//! zip, importing the Loro documents and reading the song. A failed run, a `--dry-run` and a command that left
//! unsaved edits in the document drop the project: the next command opens the file again.
use crate::project::{freshen, open_from, open_with, stamp, Open};
use crate::util::SERVING;
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Mutex;

/// An opened project. A serve runs one command at a time (its queue), so a project is only ever touched by one thread
/// at once, though a request's thread isn't always the one that kept it.
struct Slot(Open);
unsafe impl Send for Slot {}

/// Projects a serve keeps at most (the oldest go first when it has more).
const MAX: usize = 8;
static KEPT: Mutex<Vec<(PathBuf, (f64, i64), Slot)>> = Mutex::new(Vec::new());
/// Projects this run read from the window's copy of unsaved edits: `put` doesn't keep them.
static NOT_KEPT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The project to run on: the one kept for `file` when the file is as it was left, else the file opened again.
pub fn take(path: &str, file: &Path) -> Result<Open> {
    if !SERVING.load(Ordering::Relaxed) { return open_with(path, true); }
    // The window's unsaved edits: read from its copy (a kept project can't know them), and not kept after the run (the
    // person may still Don't Save them; the file wouldn't tell).
    if let Some(copy) = freshen(file) {
        KEPT.lock().unwrap_or_else(|e| e.into_inner()).retain(|(f, _, _)| f != file);
        NOT_KEPT.lock().unwrap_or_else(|e| e.into_inner()).push(file.to_path_buf());
        return open_from(path, Some(copy));
    }
    let now = stamp(file);
    let kept = { let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner()); k.iter().position(|(f, _, _)| f == file).map(|i| k.remove(i)) };
    if let Some((_, at, Slot(mut o))) = kept {
        if at == now {
            // what the last run carried over
            o.read = Some(now);
            o.read_only = false; o.comments_changed = false; o.parts_changed = false;
            o.ed.refused = None;
            return Ok(o);
        }
    }
    open_with(path, false)
}

/// Projects this serve has seen since their plug-ins were last looked at for a warm-up (togeda.ts `warmSoon`).
static WARM_SOON: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// Every kept project is looked at for a warm-up again: an edit through serve (fx add) may change what plays.
pub fn warm_all() {
    let files: Vec<PathBuf> = KEPT.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(f, _, _)| f.clone()).collect();
    let mut w = WARM_SOON.lock().unwrap_or_else(|e| e.into_inner());
    for f in files { if !w.contains(&f) { w.push(f); } }
}
/// The next project to look at for a warm-up.
pub fn next_warm() -> Option<PathBuf> { let mut w = WARM_SOON.lock().unwrap_or_else(|e| e.into_inner()); if w.is_empty() { None } else { Some(w.remove(0)) } }
pub fn warm_pending() -> bool { !WARM_SOON.lock().unwrap_or_else(|e| e.into_inner()).is_empty() }

/// Keeps the project for the next command (under a serve; anywhere else it is just dropped by the caller).
pub fn put(o: Open) {
    if !SERVING.load(Ordering::Relaxed) { return; }
    // The file as this project last read or saved it, not as it is now: a write by someone else since (the window,
    // another togeda) makes the next command open the file again instead of taking this copy as current.
    let Some(at) = o.read else { return };
    { let mut n = NOT_KEPT.lock().unwrap_or_else(|e| e.into_inner()); if let Some(i) = n.iter().position(|f| *f == o.file) { n.remove(i); return; } }
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    k.retain(|(f, _, _)| *f != o.file);
    if k.len() >= MAX { k.remove(0); }
    let f = o.file.clone();
    k.push((f.clone(), at, Slot(o)));
    drop(k);
    let mut w = WARM_SOON.lock().unwrap_or_else(|e| e.into_inner());
    if !w.contains(&f) { w.push(f); }
}
