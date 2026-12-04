//! The live theme file (Leo 2026-12-04, "lets do 1,2" on quick theme testing): a theme's seeds in a JSON file
//! (`design/themes.live.json`, or `TOGEDA_LIVE_THEME`), the same seeds as design/tokens.json `themes` has. The app and
//! the lab watch it and redraw within a second of a save, with no build; it is the theme "Live file" in Settings ›
//! General › Theme and `TOGEDA_THEME=live`. Its colors come from design/tokens.mjs (`--theme FILE`), the one place
//! seeds become tokens, so a shipped theme and the same seeds live are the same numbers (a test holds THEMES to it).
//! The lab's Theme tuner page writes the file and saves it into tokens.json (`--save`).
use super::theme::{self, Col, Theme};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The theme key the live file goes by (Settings, `TOGEDA_THEME`).
pub const KEY: &str = "live";

/// The repository this build came from: design/tokens.mjs and the default live file are there.
pub fn repo() -> PathBuf { PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")) }
/// The live theme file: `TOGEDA_LIVE_THEME`, else design/themes.live.json in the repository (git ignores it).
pub fn path() -> PathBuf {
    std::env::var_os("TOGEDA_LIVE_THEME").map(PathBuf::from).unwrap_or_else(|| repo().join("design/themes.live.json"))
}
/// Whether there is a live file to pick.
pub fn exists() -> bool { path().is_file() }

struct OutCol { rgb: u32, a: f32, wide: Option<[f32; 3]> }
/// A theme as `tokens.mjs --theme` prints it.
pub struct Derived { key: String, name: String, light: bool, ink: f32, picked: f32, note: f32, clip_name: f32, cols: Vec<OutCol>, tracks_p3: Vec<[f32; 3]>, tracks: Vec<(u32, u32)> }
impl Derived {
    fn parse(s: &str) -> Result<Derived, String> {
        let v: serde_json::Value = serde_json::from_str(s).map_err(|e| e.to_string())?;
        let f = |v: &serde_json::Value| v.as_f64().ok_or("not a number") .map(|x| x as f32);
        let u = |v: &serde_json::Value| v.as_u64().ok_or("not a whole number").map(|x| x as u32);
        let cols = v["cols"].as_array().ok_or("no cols")?.iter().map(|c| Ok(OutCol {
            rgb: u(&c["rgb"])?, a: f(&c["a"])?,
            wide: match c["wide"].as_array() { Some(w) if w.len() == 3 => Some([f(&w[0])?, f(&w[1])?, f(&w[2])?]), _ => None },
        })).collect::<Result<Vec<_>, &str>>()?;
        let tracks = v["tracks"].as_array().ok_or("no tracks")?.iter().map(|t| Ok((u(&t[0])?, u(&t[1])?))).collect::<Result<Vec<_>, &str>>()?;
        let tracks_p3 = v["tracksP3"].as_array().map(|a| a.iter().map(|w| Ok([f(&w[0])?, f(&w[1])?, f(&w[2])?])).collect::<Result<Vec<_>, &str>>())
            .transpose()?.unwrap_or_default();
        Ok(Derived { key: v["key"].as_str().unwrap_or(KEY).into(), name: v["name"].as_str().unwrap_or("Live").into(),
            light: v["light"].as_bool().unwrap_or(false), ink: f(&v["ink"])?, picked: f(&v["picked"])?, note: f(&v["note"])?, clip_name: f(&v["clipName"])?, cols, tracks_p3, tracks })
    }
    /// Its color tokens, in tokens.json's order.
    pub fn cols(&self) -> Vec<Col> {
        self.cols.iter().map(|c| { let k = Col::solid(c.rgb).alpha(c.a); match c.wide { Some(w) => k.wide(w), None => k } }).collect()
    }
    pub fn tracks(&self) -> &[(u32, u32)] { &self.tracks }
    pub fn tracks_p3(&self) -> &[[f32; 3]] { &self.tracks_p3 }
    pub fn light(&self) -> bool { self.light }
    pub fn use_amounts(&self) -> (f32, f32, f32, f32) { (self.ink, self.picked, self.note, self.clip_name) }
    /// As a theme the app can use (kept for the run: a few kB each save).
    fn leak(self) -> &'static Theme {
        let cols: &'static [Col] = Box::leak(self.cols().into_boxed_slice());
        let tracks: &'static [(u32, u32)] = Box::leak(self.tracks.into_boxed_slice());
        let tracks_p3: &'static [[f32; 3]] = Box::leak(self.tracks_p3.into_boxed_slice());
        let _ = self.key;
        Box::leak(Box::new(Theme { key: KEY, name: Box::leak(format!("Live file ({})", self.name).into_boxed_str()), light: self.light, cols, tracks, tracks_p3, ink: self.ink, picked: self.picked, note: self.note, clip_name: self.clip_name }))
    }
}

fn node(args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("node").arg(repo().join("design/tokens.mjs")).args(args).output()
        .map_err(|e| format!("node: {e}"))?;
    if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).trim().to_string()); }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
/// The theme a seeds file makes.
pub fn derive(file: &Path) -> Result<Derived, String> {
    Derived::parse(&node(&["--theme", &file.to_string_lossy()])?)
}
/// The theme tokens.json's `themes.<key>` makes (the test that THEMES and the live path agree).
pub fn derive_key(key: &str) -> Result<Derived, String> {
    Derived::parse(&node(&["--theme-key", key])?)
}
/// Writes the live file's seeds into tokens.json `themes` under its `key` and regenerates theme.rs and theme.css.
pub fn save_to_tokens() -> Result<String, String> { node(&["--save", &path().to_string_lossy()]) }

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
    /// One derivation: every shipped theme read the live way (tokens.mjs --theme-key) is THEMES's numbers exactly.
    #[test]
    fn the_live_path_makes_the_shipped_themes_exactly() {
        if std::process::Command::new("node").arg("--version").output().is_err() { eprintln!("no node: skipped"); return; }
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
