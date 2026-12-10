//! The custom theme (Leo 2026-12-04, "lets do 1,2" on quick theme testing; Leo 2026-12-08, "add this to theme in
//! settings"): a theme's seeds in a JSON file, the same seeds as design/tokens.json `themes` has. Settings › Theme and
//! the lab's Theme tuner write it; the app reads it on each write (and watches it, so a write from the lab or by hand
//! redraws every window within a second). Its colors come from kit::theme_derive, tokens.mjs's derivation in the app,
//! so no repository or Node is needed. It is the theme "Custom" in Settings and `TOGEDA_THEME=live`; the file is this
//! Mac's (`custom-theme.json` in the app's data folder, or `TOGEDA_LIVE_THEME`).
use super::theme::{self, Col, Theme};
use super::theme_derive::{self as td, Data};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The theme key the custom theme goes by (Settings, `TOGEDA_THEME`).
pub const KEY: &str = "live";

/// The repository this build came from (the lab's Save as Theme writes its design/tokens.json).
pub fn repo() -> PathBuf { PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")) }
/// The custom theme's file: `TOGEDA_LIVE_THEME`, else custom-theme.json in the app's data folder (this Mac's).
pub fn path() -> PathBuf {
    std::env::var_os("TOGEDA_LIVE_THEME").map(PathBuf::from).unwrap_or_else(|| editor_core::session::default_data_dir().join("custom-theme.json"))
}
/// Whether there is a custom theme to pick.
pub fn exists() -> bool { path().is_file() }

/// The seeds in the file (without its `key`), if it reads.
pub fn read_seeds(file: &Path) -> Result<Map<String, Value>, String> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut m = v.as_object().cloned().ok_or("not a theme: the file isn't a JSON object")?;
    m.remove("key");
    if !m.contains_key("mode") { return Err("not a theme: no mode".into()); }
    Ok(m)
}

/// A theme as the app takes it.
pub struct Derived(Data);
impl Derived {
    /// Its color tokens, in tokens.json's order.
    pub fn cols(&self) -> Vec<Col> {
        self.0.cols.iter().map(|c| { let k = Col::solid(c.rgb).alpha(c.a); match c.wide { Some(w) => k.wide(w), None => k } }).collect()
    }
    pub fn tracks(&self) -> &[(u32, u32)] { &self.0.tracks }
    pub fn tracks_p3(&self) -> &[[f32; 3]] { &self.0.tracks_p3 }
    pub fn light(&self) -> bool { self.0.light }
    pub fn use_amounts(&self) -> (f32, f32, f32, f32) { (self.0.ink, self.0.picked, self.0.note, self.0.clip_name) }
    /// As a theme the app can use (kept for the run: a few kB each save).
    fn leak(self) -> &'static Theme {
        let cols: &'static [Col] = Box::leak(self.cols().into_boxed_slice());
        let d = self.0;
        let tracks: &'static [(u32, u32)] = Box::leak(d.tracks.into_boxed_slice());
        let tracks_p3: &'static [[f32; 3]] = Box::leak(d.tracks_p3.into_boxed_slice());
        Box::leak(Box::new(Theme { key: KEY, name: Box::leak(format!("Custom ({})", d.name).into_boxed_str()), light: d.light, cols, tracks, tracks_p3, ink: d.ink, picked: d.picked, note: d.note, clip_name: d.clip_name }))
    }
}

/// The theme a seeds file makes.
pub fn derive(file: &Path) -> Result<Derived, String> { Ok(Derived(td::derive(KEY, &read_seeds(file)?))) }
/// The theme tokens.json's `themes.<key>` (or a start) makes.
pub fn derive_key(key: &str) -> Result<Derived, String> {
    td::seeds_of(key).map(|s| Derived(td::derive(key, s))).ok_or_else(|| format!("no theme {key}"))
}
/// Writes the file's seeds into the repository's tokens.json `themes` under its `key` and regenerates theme.rs and
/// theme.css (the lab's Save as Theme; needs the repository and Node).
pub fn save_to_tokens() -> Result<String, String> {
    let out = std::process::Command::new("node").arg(repo().join("design/tokens.mjs")).args(["--save", &path().to_string_lossy()]).output()
        .map_err(|e| format!("node: {e}"))?;
    if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).trim().to_string()); }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
/// Writes seeds (with a `key`) to the file, reads it into the theme in place, and puts it in use for this Mac.
pub fn write(key: &str, seeds: &Map<String, Value>) -> Result<(), String> {
    let mut out = Map::new();
    out.insert("key".into(), key.into());
    out.extend(seeds.clone());
    let p = path();
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    std::fs::write(&p, serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default() + "\n").map_err(|e| format!("Couldn't write {}: {e}", p.display()))?;
    reload()?;
    if theme::theme_key() != KEY { theme::save_theme(KEY); }
    Ok(())
}

/// Reads the live file again and puts it in place of the last one (in use if "live" is the theme).
pub fn reload() -> Result<(), String> {
    let t = derive(&path())?.leak();
    theme::set_live(t);
    *LAST_ERROR.lock().unwrap() = None;
    Ok(())
}
/// What went wrong the last time the file was read (a seed out of range, a file that isn't JSON), for the tuner.
pub static LAST_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// How many times the live theme has been read: the tuner redraws on a change.
pub static GENERATION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn stamp(p: &Path) -> Option<SystemTime> { std::fs::metadata(p).and_then(|m| m.modified()).ok() }

/// Watches the live file: a quarter second after it changes, its theme is read (off the main thread) and every
/// window redraws. kit::init starts it.
pub fn watch(cx: &mut gpui::App) {
    cx.spawn(async move |cx| {
        let mut seen = None;
        loop {
            cx.background_executor().timer(Duration::from_millis(250)).await; // ds-ok: how often a file is looked at, not motion
            let p = path();
            let now = stamp(&p);
            if now.is_none() || now == seen { continue; }
            seen = now;
            let got = cx.background_executor().spawn(async move { derive(&p) }).await;
            match got {
                Ok(d) => { theme::set_live(d.leak()); *LAST_ERROR.lock().unwrap() = None; }
                Err(e) => *LAST_ERROR.lock().unwrap() = Some(e),
            }
            GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            cx.update(|cx| cx.refresh_windows());
        }
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    /// One derivation: every shipped theme read the custom way is THEMES's numbers exactly.
    #[test]
    fn the_live_path_makes_the_shipped_themes_exactly() {
        for t in theme::THEMES {
            let d = derive_key(t.key).unwrap_or_else(|e| panic!("{}: {e}", t.key));
            assert_eq!(d.cols(), t.cols, "{}: colors", t.key);
            assert_eq!(d.tracks(), t.tracks, "{}: track colors", t.key);
            assert_eq!(d.tracks_p3(), t.tracks_p3, "{}: wide track colors", t.key);
            assert_eq!(d.light(), t.light, "{}: light", t.key);
            assert_eq!(d.use_amounts(), (t.ink, t.picked, t.note, t.clip_name), "{}: track use", t.key);
        }
    }
}
