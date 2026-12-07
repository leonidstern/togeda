//! This person's view choices on this computer (the web keeps them in localStorage): a small JSON file in the app's
//! data folder, `editor-prefs.json`. Nothing here is shared or goes into a project.
use serde_json::{Map, Value};
use std::path::PathBuf;

fn path() -> PathBuf { crate::session::default_data_dir().join("editor-prefs.json") }

/// Every read-modify-write holds this: the connection's task and the UI thread both write prefs.
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Writes the whole file by a temp file and a rename, so a reader never sees half of it. Runs on the writer thread
/// (`hand_off`), never on the window's.
/// Whether the file now holds `m`.
fn write_file(p: &std::path::Path, m: &Map<String, Value>) -> bool {
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    let Ok(b) = serde_json::to_vec_pretty(m) else { return false };
    let tmp = p.with_extension("json.tmp");
    let ok = std::fs::write(&tmp, b).is_ok() && std::fs::rename(&tmp, p).is_ok();
    if !ok { let _ = std::fs::remove_file(&tmp); }
    #[cfg(test)]
    WROTE_ON.lock().unwrap_or_else(|e| e.into_inner()).push(std::thread::current().id());
    ok
}

/// After a write: memory is read from the disk again only once the disk holds what memory does (no newer set
/// meanwhile, and the write worked; a failed one keeps the setting in memory for this launch). The next read parses
/// the file once instead of trusting a stamp taken after the write: another process may have written in between.
fn written(p: &std::path::Path, m: &std::sync::Arc<Map<String, Value>>, ok: bool) {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if ok && let Some(e) = c.as_mut() && e.0 == p && std::sync::Arc::ptr_eq(&e.2, m) { e.1 = None; e.3 = false; }
}

/// The new map is what every read gets at once; the disk gets it behind (Leo 2026-12-04, "do recs" on the 120 fps
/// page, 4): a click that changes a setting (the Detail View's tab, the side panel) used to wait 0.3-1 ms for the file
/// on the window's thread. One writer thread writes the newest map; maps set meanwhile are skipped, since the newest
/// holds them.
fn write(m: Map<String, Value>) {
    let p = path();
    let m = std::sync::Arc::new(m);
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((p.clone(), None, m.clone(), true));
    hand_off(p, m);
}

struct Out { next: Option<(PathBuf, std::sync::Arc<Map<String, Value>>)>, busy: bool }
static OUT: std::sync::Mutex<Out> = std::sync::Mutex::new(Out { next: None, busy: false });
static BELL: std::sync::Condvar = std::sync::Condvar::new();
#[cfg(test)]
static WROTE_ON: std::sync::Mutex<Vec<std::thread::ThreadId>> = std::sync::Mutex::new(Vec::new());

fn hand_off(p: PathBuf, m: std::sync::Arc<Map<String, Value>>) {
    // The writer thread, started once; if it couldn't start, settings are written here, as before.
    static WRITER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let running = *WRITER.get_or_init(|| {
        std::thread::Builder::new().name("prefs".into()).spawn(|| loop {
            let (p, m) = {
                let mut o = OUT.lock().unwrap_or_else(|e| e.into_inner());
                while o.next.is_none() { o = BELL.wait(o).unwrap_or_else(|e| e.into_inner()); }
                o.busy = true;
                o.next.take().unwrap()
            };
            let ok = write_file(&p, &m);
            written(&p, &m, ok);
            OUT.lock().unwrap_or_else(|e| e.into_inner()).busy = false;
            BELL.notify_all();
        }).is_ok()
    });
    if !running {
        let ok = write_file(&p, &m);
        written(&p, &m, ok);
        return;
    }
    OUT.lock().unwrap_or_else(|e| e.into_inner()).next = Some((p, m));
    BELL.notify_all();
}

/// Waits until every setting set so far is on disk (quitting, tests).
pub fn flush() {
    let mut o = OUT.lock().unwrap_or_else(|e| e.into_inner());
    while o.next.is_some() || o.busy { o = BELL.wait(o).unwrap_or_else(|e| e.into_inner()); }
}

/// The file as last read or written, by its path and what the disk said about it (size, modified time): redraws ask
/// for prefs many times a frame (shortcut labels, the Detail View, menus), and reading and parsing the whole file each
/// time cost milliseconds a frame once it grew (84 KB on a long-used Mac). Another process's write changes the stamp,
/// so it is read again.
type Stamp = Option<(u64, std::time::SystemTime)>;
/// The last field: set but not on disk yet, so it is what reads get whatever the disk says.
static CACHE: std::sync::Mutex<Option<(PathBuf, Stamp, std::sync::Arc<Map<String, Value>>, bool)>> = std::sync::Mutex::new(None);

/// How many times the file was parsed (tests check redraw-style reads don't parse it again).
static PARSES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn stamp(p: &std::path::Path) -> Stamp {
    std::fs::metadata(p).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

/// The whole map, from memory while the file is unchanged.
fn cached() -> std::sync::Arc<Map<String, Value>> {
    let p = path();
    let st = stamp(&p);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cp, cs, m, held)) = c.as_ref() && *cp == p && (*held || (*cs == st && st.is_some())) { return m.clone(); }
    PARSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let m: std::sync::Arc<Map<String, Value>> = std::sync::Arc::new(std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    *c = Some((p, st, m.clone(), false));
    m
}

fn read() -> Map<String, Value> { (*cached()).clone() }

pub fn get(key: &str) -> Option<Value> { cached().get(key).cloned() }
pub fn get_bool(key: &str) -> Option<bool> { get(key).and_then(|v| v.as_bool()) }
pub fn get_f64(key: &str) -> Option<f64> { get(key).and_then(|v| v.as_f64()) }
pub fn get_str(key: &str) -> Option<String> { get(key).and_then(|v| v.as_str().map(str::to_string)) }

/// Writes one value; a failure (a read-only folder) only means it isn't remembered.
pub fn set(key: &str, v: Value) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read();
    m.insert(key.into(), v);
    write(m);
}

/// A per-project key (`view`, `loop`, `hidden`): by the project's id when it has one (`<kind>:id:<id>`), so the
/// person's view stays through a rename, a move or Use as Main; else by its file (`<kind>:<path>`).
pub fn project_key(kind: &str, id: Option<&str>, file: &std::path::Path) -> String {
    match id.filter(|i| !i.is_empty()) { Some(i) => format!("{kind}:id:{i}"), None => format!("{kind}:{}", file.display()) }
}
/// A per-project value: by id, else the one older builds kept by the file's path, moved to the id's key once read.
pub fn get_project(kind: &str, id: Option<&str>, file: &std::path::Path) -> Option<Value> {
    let key = project_key(kind, id, file);
    if let Some(v) = get(&key) { return Some(v); }
    let old = format!("{kind}:{}", file.display());
    if old == key { return None; }
    let v = get(&old)?;
    set(&key, v.clone());
    remove(&old);
    Some(v)
}

/// A prefs file of its own (roll.json, midi-map.json) in the same folder as editor-prefs.json and presets.json, so one
/// folder holds all of this person's settings (a reset or a backup gets them all). Earlier builds kept these two in
/// `…/Togeda/` of the config folder: the first ask moves the old file here, so nothing is lost.
pub fn own_file(name: &str) -> PathBuf {
    let new = crate::session::default_data_dir().join(name);
    if !new.exists() && let Some(old) = legacy_dir().map(|d| d.join(name)).filter(|p| p.is_file()) { move_file(&old, &new); }
    new
}

/// Where roll.json and midi-map.json used to be.
fn legacy_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        Some(if cfg!(target_os = "macos") { home.join("Library/Application Support") } else { home.join(".config") })
    })?;
    Some(base.join("Togeda"))
}

/// Moves `old` to `new`; across disks a copy, and the old file stays only when the copy failed.
fn move_file(old: &std::path::Path, new: &std::path::Path) {
    if let Some(d) = new.parent() { let _ = std::fs::create_dir_all(d); }
    if std::fs::rename(old, new).is_ok() { return; }
    if std::fs::copy(old, new).is_ok() { let _ = std::fs::remove_file(old); }
}

/// Forgets one value.
pub fn remove(key: &str) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read();
    if m.remove(key).is_none() { return; }
    write(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No test run reads or writes this Mac's real prefs or app state (Leo 2026-12-04: a test left `cardView` in them):
    /// a test binary's data folder is its own, under the temp folder.
    #[test]
    fn a_test_run_never_touches_the_real_prefs() {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
        let real = home.join("Library/Application Support/DAW Bridge");
        assert!(crate::session::is_test_binary(), "cargo names its test binaries <crate>-<hash>");
        assert_ne!(crate::session::default_data_dir(), real);
        assert!(!path().starts_with(&real), "prefs at {}", path().display());
    }

    #[test]
    fn threads_writing_at_once_lose_no_key() {
        let d = tempfile::tempdir().unwrap();
        // SAFETY: only this test in the crate reads DAW_BRIDGE_DATA through prefs.
        unsafe { std::env::set_var("DAW_BRIDGE_DATA", d.path()); }
        let hs: Vec<_> = (0..8).map(|i| std::thread::spawn(move || {
            for n in 0..200 { set(&format!("k{i}"), Value::from(n)); }
        })).collect();
        for h in hs { h.join().unwrap(); }
        for i in 0..8 { assert_eq!(get(&format!("k{i}")), Some(Value::from(199)), "k{i}"); }
        flush();
        assert!(!d.path().join("editor-prefs.json.tmp").exists());
        // Per project: by id, an older build's key by path read once and moved.
        let f = std::path::Path::new("/Music/Togeda/Song/Song.togeda");
        set("view:/Music/Togeda/Song/Song.togeda", Value::from(1));
        assert_eq!(get_project("view", Some("abc"), f), Some(Value::from(1)));
        assert_eq!(get("view:/Music/Togeda/Song/Song.togeda"), None, "moved to the id's key");
        assert_eq!(get_project("view", Some("abc"), std::path::Path::new("/elsewhere/Renamed.togeda")), Some(Value::from(1)), "a renamed project keeps it");
        assert_eq!(project_key("loop", None, f), "loop:/Music/Togeda/Song/Song.togeda");
        // Reads come from memory, but another process's write (the file changed on disk) is read again.
        let file = d.path().join("editor-prefs.json");
        flush();
        std::fs::write(&file, r#"{"keys":"logic","other":"a much longer value than before"}"#).unwrap();
        assert_eq!(get("keys"), Some(Value::from("logic")));
        assert_eq!(get("k0"), None, "the old map is gone");
        let n = PARSES.load(std::sync::atomic::Ordering::Relaxed);
        for _ in 0..50 { let _ = get("keys"); }
        assert_eq!(PARSES.load(std::sync::atomic::Ordering::Relaxed), n, "a frame's many reads parse the file no more");
        set("keys", Value::from("live"));
        assert_eq!(get("keys"), Some(Value::from("live")), "read back at once, before the disk has it");
        flush();
        assert!(std::fs::read_to_string(&file).unwrap().contains("live"), "written through to disk");
        // The file is written on the prefs thread, never the caller's (a click doesn't wait for the disk).
        let me = std::thread::current().id();
        let on = WROTE_ON.lock().unwrap().clone();
        assert!(!on.is_empty() && on.iter().all(|t| *t != me), "written behind, not on the setting thread");
    }

    #[test]
    fn an_old_prefs_file_moves_into_the_one_folder() {
        let old = std::path::PathBuf::from("/tmp").join(format!("togeda-oldprefs-{}", std::process::id()));
        let (from, to) = (old.join("Togeda/x.json"), old.join("data/x.json"));
        std::fs::create_dir_all(from.parent().unwrap()).unwrap();
        std::fs::write(&from, "{}").unwrap();
        super::move_file(&from, &to);
        assert!(to.is_file() && !from.exists());
        let _ = std::fs::remove_dir_all(&old);
    }
}
