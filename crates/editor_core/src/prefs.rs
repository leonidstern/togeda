//! This person's view choices on this computer (the web keeps them in localStorage): a small JSON file in the app's
//! data folder, `editor-prefs.json`. Nothing here is shared or goes into a project.
use serde_json::{Map, Value};
use std::path::PathBuf;

fn path() -> PathBuf { crate::session::default_data_dir().join("editor-prefs.json") }

/// Every read-modify-write holds this: the connection's task and the UI thread both write prefs.
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Writes the whole file by a temp file and a rename, so a reader never sees half of it.
fn write(m: &Map<String, Value>) {
    let p = path();
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    let Ok(b) = serde_json::to_vec_pretty(m) else { return };
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, b).is_ok() && std::fs::rename(&tmp, &p).is_err() { let _ = std::fs::remove_file(&tmp); }
}

fn read() -> Map<String, Value> {
    std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn get(key: &str) -> Option<Value> { read().remove(key) }
pub fn get_bool(key: &str) -> Option<bool> { get(key).and_then(|v| v.as_bool()) }
pub fn get_f64(key: &str) -> Option<f64> { get(key).and_then(|v| v.as_f64()) }

/// Writes one value; a failure (a read-only folder) only means it isn't remembered.
pub fn set(key: &str, v: Value) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read();
    m.insert(key.into(), v);
    write(&m);
}

/// Forgets one value.
pub fn remove(key: &str) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read();
    if m.remove(key).is_none() { return; }
    write(&m);
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(!d.path().join("editor-prefs.json.tmp").exists());
    }
}
