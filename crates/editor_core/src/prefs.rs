//! This person's view choices on this computer (the web keeps them in localStorage): a small JSON file in the app's
//! data folder, `editor-prefs.json`. Nothing here is shared or goes into a project.
use serde_json::{Map, Value};
use std::path::PathBuf;

fn path() -> PathBuf { crate::session::default_data_dir().join("editor-prefs.json") }

fn read() -> Map<String, Value> {
    std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn get(key: &str) -> Option<Value> { read().remove(key) }
pub fn get_bool(key: &str) -> Option<bool> { get(key).and_then(|v| v.as_bool()) }
pub fn get_f64(key: &str) -> Option<f64> { get(key).and_then(|v| v.as_f64()) }

/// Writes one value; a failure (a read-only folder) only means it isn't remembered.
pub fn set(key: &str, v: Value) {
    let mut m = read();
    m.insert(key.into(), v);
    let p = path();
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    if let Ok(b) = serde_json::to_vec_pretty(&m) { let _ = std::fs::write(p, b); }
}

/// Forgets one value.
pub fn remove(key: &str) {
    let mut m = read();
    if m.remove(key).is_none() { return; }
    let p = path();
    if let Ok(b) = serde_json::to_vec_pretty(&m) { let _ = std::fs::write(p, b); }
}
