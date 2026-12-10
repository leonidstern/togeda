//! Whether the last launch ended cleanly (Leo 2026-12-02, recs 4 and 5): `running.json` in the app's data folder while
//! Togeda runs, removed by a clean quit. It names the projects open and the one playing, so a launch after a crash or
//! a hang (Togeda forced to quit leaves the file too) knows:
//! * which project may have edits newer than its last Save: those are in its hidden copy of unsaved edits,
//!   `.<file name>.unsaved` beside it (`edit::unsaved_path`, written after every edit), and Recover brings them in the
//!   way Bring In does (a version first, then a merge; plug-in settings included), unsaved until the person saves;
//! * which project played when it ended: it opens with its plug-ins off for this session (safe.rs asks).
//! Nothing here is written into a project.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What a launch's marker says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marker {
    pub pid: u32,
    /// The project files open in tabs.
    pub open: Vec<PathBuf>,
    /// The project id playing (or recording), if one was.
    pub playing: Option<String>,
}

impl Marker {
    fn to_json(&self) -> Value {
        json!({ "pid": self.pid, "open": self.open.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>(), "playing": self.playing })
    }
    fn from_json(v: &Value) -> Marker {
        Marker {
            pid: v.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32,
            open: v.get("open").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(PathBuf::from)).collect()).unwrap_or_default(),
            playing: v.get("playing").and_then(Value::as_str).map(String::from),
        }
    }
}

/// This launch's marker (its file and what it says), once `start` ran.
static NOW: Mutex<Option<(PathBuf, Marker)>> = Mutex::new(None);
/// What the last launch left when it didn't end cleanly; each part is taken once.
static LAST: Mutex<Option<Marker>> = Mutex::new(None);

pub fn marker_path(data_dir: &Path) -> PathBuf { data_dir.join("running.json") }

fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    { pid > 0 && unsafe { libc::kill(pid as i32, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) } }
    #[cfg(not(unix))]
    { let _ = pid; false }
}

fn write(path: &Path, m: &Marker) {
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, m.to_json().to_string()).is_ok() { let _ = std::fs::rename(&tmp, path); }
}

/// The launch starts: what the last one left (None: it quit cleanly, or another Togeda still runs), and this one's
/// marker is written.
pub fn start(data_dir: &Path) -> Option<Marker> {
    let path = marker_path(data_dir);
    let left = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|v| Marker::from_json(&v));
    let me = std::process::id();
    let last = left.filter(|m| m.pid != me && !alive(m.pid));
    let _ = std::fs::create_dir_all(data_dir);
    let mine = Marker { pid: me, ..Default::default() };
    write(&path, &mine);
    *NOW.lock().unwrap() = Some((path, mine));
    *LAST.lock().unwrap() = last.clone();
    last
}

fn update(f: impl FnOnce(&mut Marker)) {
    let mut now = NOW.lock().unwrap();
    let Some((path, m)) = now.as_mut() else { return };
    let was = m.clone();
    f(m);
    if *m != was { write(path, m); }
}

/// The project files open now (the tabs).
pub fn set_open(files: Vec<PathBuf>) { update(|m| m.open = files); }
/// A project starts or stops playing (Live's play and stop).
pub fn set_playing(project: &str, on: bool) {
    update(|m| if on { m.playing = Some(project.to_string()) } else if m.playing.as_deref() == Some(project) { m.playing = None });
}

/// Togeda quits cleanly: the marker goes.
pub fn clean_quit() {
    if let Some((path, _)) = NOW.lock().unwrap().take() { let _ = std::fs::remove_file(path); }
}

/// Whether the last launch ended without a clean quit.
pub fn unclean() -> bool { LAST.lock().unwrap().is_some() }

/// The last launch ended while `project` played: true once (the next ask for it is false).
pub fn take_playing(project: &str) -> bool {
    let mut last = LAST.lock().unwrap();
    match last.as_mut() { Some(m) if m.playing.as_deref() == Some(project) => { m.playing = None; true } _ => false }
}

/// The last launch ended with `file` open: true once.
pub fn take_open(file: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut last = LAST.lock().unwrap();
    let Some(m) = last.as_mut() else { return false };
    let me = canon(file);
    let Some(i) = m.open.iter().position(|p| canon(p) == me) else { return false };
    m.open.remove(i);
    true
}

/// The recovery copy of `file` when it holds edits of this project that the file doesn't (Recover offers it).
pub fn newer_copy(file: &Path) -> Option<PathBuf> {
    let parts = project::read_parts(file).ok()?;
    let copy = crate::edit::unsaved_path(file);
    let theirs = project::read_parts(&copy).ok()?;
    if parts.project.is_some() && theirs.project.is_some() && parts.project != theirs.project { return None; }
    let ours = loro::LoroDoc::new();
    ours.import(&parts.song).ok()?;
    let had = ours.oplog_vv();
    ours.import(&theirs.song).ok()?;
    let comments_new = match (&parts.comments, &theirs.comments) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(a), Some(b)) => { let c = loro::LoroDoc::new(); c.import(a).ok()?; let v = c.oplog_vv(); c.import(b).ok()?; c.oplog_vv() != v }
    };
    let roots = { let mut r = vec![]; let tips: Vec<loro::ID> = ours.oplog_frontiers().iter().collect(); let _ = ours.travel_change_ancestors(&tips, &mut |c| { if c.deps.is_empty() { r.push(c.id); } std::ops::ControlFlow::Continue(()) }); r };
    let same = crate::edit::same_project(&roots, &parts.song) || parts.song.is_empty();
    // A version saved, renamed or deleted while the file was held lives only in the copy too.
    let json = |v: &Vec<project::types::LocalVersion>| serde_json::to_value(v).ok();
    let had_versions = crate::versions::drop_autos(parts.versions.clone());
    let versions_new = json(&crate::versions::merge(had_versions.clone(), theirs.versions)) != json(&had_versions);
    (same && (ours.oplog_vv() != had || comments_new || versions_new)).then_some(copy)
}

/// Offers waiting for the window, by project file: its recovery copy (`at_open` sets them).
static OFFERS: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());

/// At open: after a launch that didn't quit cleanly with this project open, its recovery copy is offered when it
/// holds newer edits. The copy moves into Backups first (`<name> (from crash <date time>).togeda`): the window's own
/// hidden copy is written at the same place after every edit and goes on Save, so left there the edits from before
/// the crash were written over or deleted before Recover read them.
pub fn at_open(file: &Path) {
    at_open_at(file, now_ms());
}
fn at_open_at(file: &Path, now: f64) {
    if !take_open(file) { return; }
    let Some(copy) = newer_copy(file) else { return };
    let kept = backups_of(file).join(format!("{} (from crash {}).togeda", stem_of(file), crate::autosave::stamp_text(now)));
    let moved = kept.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::rename(&copy, &kept).is_ok();
    // Can't move it (a read-only folder): the window writes nothing there either, so it is offered where it is.
    OFFERS.lock().unwrap().push((file.to_path_buf(), if moved { kept } else { copy }));
}

fn now_ms() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0) }
fn stem_of(file: &Path) -> String { file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() }
fn backups_of(file: &Path) -> PathBuf { file.parent().unwrap_or(Path::new(".")).join("Backups") }

/// The recovery copy offered for `file`, if any. An offer whose copy is gone (moved or deleted by hand) is dropped.
pub fn offer(file: &Path) -> Option<PathBuf> {
    let mut o = OFFERS.lock().unwrap();
    o.retain(|(_, c)| c.exists());
    o.iter().find(|(f, _)| f == file).map(|(_, c)| c.clone())
}

/// Recover or Open Last Saved was picked: the offer goes. Open Last Saved moves the copy into Backups under a name
/// that says so (`<name> (not recovered <date time>).togeda`), so it isn't offered again and the next edit doesn't
/// write over it.
/// Recover is called with `recovered` only once the window's own hidden copy holds the edits brought in; the crash
/// copy then goes.
pub fn answered(file: &Path, recovered: bool, now: f64) {
    let copy = { let mut o = OFFERS.lock().unwrap(); let c = o.iter().find(|(f, _)| f == file).map(|(_, c)| c.clone()); o.retain(|(f, _)| f != file); c };
    let Some(copy) = copy else { return };
    if recovered {
        // Only a copy moved into Backups: one still beside the file is the window's own hidden copy now.
        if copy != crate::edit::unsaved_path(file) { let _ = std::fs::remove_file(&copy); }
        return;
    }
    let dir = backups_of(file);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::rename(&copy, dir.join(format!("{} (not recovered {}).togeda", stem_of(file), crate::autosave::stamp_text(now))));
}

/// Recover couldn't read the copy: the offer goes, and the bar says this instead of a file error.
pub fn failed(file: &Path) { OFFERS.lock().unwrap().retain(|(f, _)| f != file); }
pub const RECOVER_GONE: &str = "Couldn't recover the edits: their copy is no longer there. The project is as it was last saved.";
pub const RECOVER_FAILED: &str = "Couldn't recover the edits. Their copy is kept in the project's Backups folder.";

/// The bar's words.
pub const RECOVER_TEXT: &str = "Togeda quit unexpectedly. This project has edits from after its last save.";

#[cfg(test)]
pub(crate) fn reset_for_test(last: Option<Marker>) { *LAST.lock().unwrap() = last; OFFERS.lock().unwrap().clear(); }

#[cfg(test)]
mod tests {
    use super::*;

    // One test touches the statics, so nothing runs beside it.
    #[test]
    fn a_launch_after_a_crash_knows_what_was_open_and_playing_and_offers_newer_edits() {
        let data = tempfile::tempdir().unwrap();
        // A clean quit leaves nothing.
        assert!(start(data.path()).is_none());
        set_open(vec![PathBuf::from("/x/a.togeda")]);
        set_playing("p1", true);
        let m = Marker::from_json(&serde_json::from_str(&std::fs::read_to_string(marker_path(data.path())).unwrap()).unwrap());
        assert_eq!((m.open.len(), m.playing.as_deref()), (1, Some("p1")));
        set_playing("p2", false);
        clean_quit();
        assert!(!marker_path(data.path()).exists());
        assert!(start(data.path()).is_none() && !unclean());

        // A launch that ended without quitting (a process that is gone).
        write(&marker_path(data.path()), &Marker { pid: 999_999_999, open: vec![PathBuf::from("/x/a.togeda")], playing: Some("p1".into()) });
        let last = start(data.path()).expect("the last launch crashed");
        assert_eq!(last.playing.as_deref(), Some("p1"));
        assert!(unclean() && take_playing("p1") && !take_playing("p1"), "asked once");
        assert!(take_open(Path::new("/x/a.togeda")) && !take_open(Path::new("/x/a.togeda")));
        // A marker of a Togeda still running (this process) isn't a crash.
        write(&marker_path(data.path()), &Marker { pid: std::process::id(), ..Default::default() });
        assert!(start(data.path()).is_none());
        clean_quit();

        // Newer edits in the recovery copy are offered; Open Last Saved keeps the copy under another name.
        let dir = tempfile::tempdir().unwrap();
        let f = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let mut doc = crate::edit::EditDoc::open(&f, "t").unwrap();
        doc.ed.tx("Add Section", |e| { e.add_marker(0.0, "Verse"); });
        doc.dirty = true;
        doc.keep().unwrap();
        let copy = crate::edit::unsaved_path(&f);
        reset_for_test(Some(Marker { pid: 1, open: vec![f.clone()], playing: None }));
        at_open(&f);
        let kept = offer(&f).expect("offered");
        assert!(kept.starts_with(f.parent().unwrap().join("Backups")) && kept.to_string_lossy().contains(" (from crash "), "{kept:?}");
        assert!(!copy.exists() && project::check::is_kept_copy(&kept.file_name().unwrap().to_string_lossy()), "moved out of the window's way, never pruned");
        // The window's own hidden copy (an edit, then Save) no longer touches the edits from before the crash.
        let mut window = crate::edit::EditDoc::open(&f, "t").unwrap();
        window.ed.tx("Add Section", |e| { e.add_marker(1920.0, "Bridge"); });
        window.dirty = true;
        window.keep().unwrap();
        window.save().unwrap();
        assert_eq!(offer(&f), Some(kept.clone()));
        answered(&f, false, 1.8e12);
        assert!(offer(&f).is_none() && !kept.exists());
        assert!(std::fs::read_dir(f.parent().unwrap().join("Backups")).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("(not recovered ")));
        // Recover brings the edits in (as Bring In does), then nothing newer is left.
        doc.dirty = true;
        doc.keep().unwrap();
        let copy = crate::edit::unsaved_path(&f);
        reset_for_test(Some(Marker { pid: 1, open: vec![f.clone()], playing: None }));
        at_open(&f);
        let mut fresh = crate::edit::EditDoc::open(&f, "t").unwrap();
        assert_eq!(fresh.song().markers.len(), 1, "the Bridge saved above");
        let kept = offer(&f).unwrap();
        crate::bringin::bring_in(&mut fresh, &kept).unwrap();
        fresh.keep_unsaved().unwrap();
        answered(&f, true, 1.8e12);
        assert!(!kept.exists() && copy.exists(), "the crash copy goes once the window's own copy holds the edits");
        fresh.save().unwrap();
        assert_eq!(fresh.song().markers.len(), 2);
        assert!(newer_copy(&f).is_none(), "{copy:?} holds nothing newer now");
        // A copy that is gone by the time the bar asks isn't offered.
        doc.ed.tx("Add Section", |e| { e.add_marker(2880.0, "Outro"); });
        doc.dirty = true;
        doc.keep().unwrap();
        reset_for_test(Some(Marker { pid: 1, open: vec![f.clone()], playing: None }));
        at_open(&f);
        std::fs::remove_file(offer(&f).unwrap()).unwrap();
        assert!(offer(&f).is_none());
        // Without a crash nothing is offered.
        reset_for_test(None);
        doc.ed.tx("Add Section", |e| { e.add_marker(960.0, "Chorus"); });
        doc.dirty = true;
        doc.keep().unwrap();
        at_open(&f);
        assert!(offer(&f).is_none());
    }
}
