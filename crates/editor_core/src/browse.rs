//! The browser panel's parts that draw nothing (web arrange/browser.ts, ui/Browser.tsx): My Library's rows and words,
//! the preview bar's words and timing, and the app link call behind them (play a preview to this person only:
//! Bridge.cpp `nativePreview`).
use crate::session::Live;
use anyhow::{Result, anyhow};
use applink::msg::{ClientMsg, ServerMsg};
use std::sync::Arc;
use std::time::Duration;

/// "Kick 01.wav" as ("Kick 01", "wav"); a name with no extension keeps it whole.
pub fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') { Some(i) if i > 0 => (&name[..i], &name[i + 1..]), _ => (name, "") }
}

// ---------- My Library ----------

pub use sync::api::LibraryFile;

/// What My Library shows when its list didn't come (web main.tsx refreshLibrary).
pub fn library_error(status: Option<u16>) -> &'static str {
    if status == Some(401) { "Sign in to see your library." } else { "Couldn't load your library." }
}
/// An empty library.
pub const LIBRARY_EMPTY: &str = "Audio you add to any of your projects shows up here.";

/// A library file's row: its name without the extension, where it came from (else when it was added), its length.
pub fn library_row(f: &LibraryFile, ago: impl Fn(f64) -> String) -> (String, String, Option<String>) {
    let title = split_ext(&f.name).0.to_string();
    let sub = match &f.project_name { Some(p) if !p.is_empty() => format!("From {p}"), _ => format!("Added {}", ago(f.added)) };
    let len = f.seconds.filter(|s| *s > 0.0).map(fmt_seconds);
    (title, sub, len)
}

/// "1:05", or "0:04.2" under ten seconds (as the browser's lengths).
pub fn fmt_seconds(s: f64) -> String {
    if s < 10.0 { format!("0:{:04.1}", s) } else { format!("{}:{:02}", (s / 60.0) as i64, (s % 60.0) as i64) }
}

/// A library file already on this Mac: `<root>/<its project>/Audio Files/<name>` (its project's folder first, then
/// every project's) with the same SHA-256. Names are taken as they are: brackets and spaces are no pattern.
pub fn local_copy(f: &LibraryFile, roots: &[std::path::PathBuf]) -> Option<std::path::PathBuf> {
    if f.name.is_empty() || f.name.contains(['/', '\\']) { return None; }
    let same = |p: &std::path::Path| {
        let Ok(m) = std::fs::metadata(p) else { return false };
        m.is_file() && (f.size <= 0 || m.len() as i64 == f.size) && std::fs::read(p).is_ok_and(|b| sha256_hex(&b) == f.hash)
    };
    for root in roots {
        let first = f.project_name.as_deref().map(|n| root.join(n).join("Audio Files").join(&f.name));
        if let Some(p) = first.filter(|p| same(p)) { return Some(p); }
        let Ok(dirs) = std::fs::read_dir(root) else { continue };
        for d in dirs.flatten() {
            let p = d.path().join("Audio Files").join(&f.name);
            if same(&p) { return Some(p); }
        }
    }
    None
}

/// A library file for a preview or an add: the copy on this Mac when there is one, else downloaded into `dir`. The
/// error says why ("Couldn't load <name>: <why>").
pub async fn library_file(api: &sync::Api, edge: &sync::Edge, f: &LibraryFile, dir: &std::path::Path, roots: &[std::path::PathBuf]) -> Result<std::path::PathBuf> {
    if let Some(p) = local_copy(f, roots) { return Ok(p); }
    fetch_library_file(api, edge, f, dir).await
}

/// A library file downloaded for this project: from the project it first came in, checked by its SHA-256, written
/// into `dir` under its own name. Its upload later answers "have" (CD-80), so nothing uploads again.
pub async fn fetch_library_file(api: &sync::Api, edge: &sync::Edge, f: &LibraryFile, dir: &std::path::Path) -> Result<std::path::PathBuf> {
    let project = f.project.clone().ok_or_else(|| anyhow!("its project is gone"))?;
    let tokens = api.download_tokens(&project, std::slice::from_ref(&f.hash)).await.map_err(|e| anyhow!("{e}"))?;
    let token = tokens.tokens.get(&f.hash).ok_or_else(|| anyhow!("it isn't readable any more"))?;
    std::fs::create_dir_all(dir)?;
    let safe: String = f.name.chars().map(|c| if matches!(c, '/' | '\\' | ':') { '_' } else { c }).collect();
    let dest = dir.join(if safe.is_empty() || safe.starts_with('.') { format!("{}.wav", &f.hash[..f.hash.len().min(12)]) } else { safe });
    edge.download(&f.hash, token, &dest).await.map_err(|e| anyhow!("{e}"))?;
    let bytes = std::fs::read(&dest)?;
    if sha256_hex(&bytes) != f.hash {
        let _ = std::fs::remove_file(&dest);
        return Err(anyhow!("the download didn't match the file"));
    }
    Ok(dest)
}

use project::audio::sha256_hex;

// ---------- Preview ----------

/// Preview on Click (the bar's headphones), on unless turned off; kept per person.
pub fn preview_on() -> bool { crate::prefs::get_bool("previewOn").unwrap_or(true) }
pub fn set_preview_on(on: bool) { crate::prefs::set("previewOn", serde_json::Value::Bool(on)); }

/// A preview that plays: which row, its title, when it was asked (ms), how long to its start and how long it is (s).
#[derive(Clone, Debug, PartialEq)]
pub struct Playing { pub key: String, pub title: String, pub at_ms: f64, pub delay_s: f64, pub secs: f64, pub from_s: f64 }

impl Playing {
    /// Seconds into the sound (it started `from_s` in, `delay_s` after `at_ms`).
    fn at_s(&self, now_ms: f64) -> f64 { self.from_s + ((now_ms - self.at_ms) / 1000.0 - self.delay_s).max(0.0) }
    /// 0..1 through the sound.
    pub fn progress(&self, now_ms: f64) -> f64 {
        if self.secs <= 0.0 { return 0.0; }
        (self.at_s(now_ms) / self.secs).clamp(0.0, 1.0)
    }
    /// Done playing.
    pub fn over(&self, now_ms: f64) -> bool { self.secs > 0.0 && self.at_s(now_ms) >= self.secs }
    /// It jumped to `fraction` of the sound at `now_ms` (a click or drag on the bar's line), at once.
    pub fn seek(&mut self, fraction: f64, now_ms: f64) {
        self.from_s = fraction.clamp(0.0, 1.0) * self.secs.max(0.0);
        self.at_ms = now_ms;
        self.delay_s = 0.0;
    }
    /// Waiting for, or started on, the song's next beat.
    pub fn on_beat(&self) -> bool { self.delay_s > 0.0 }
}

/// The bar's line: what plays (and "· on the beat"), else the row a click would play, else what to do.
pub fn bar_line(playing: Option<&Playing>, target: Option<&str>, on: bool) -> String {
    match (playing, target) {
        (Some(p), _) => if p.on_beat() { format!("{} · on the beat", p.title) } else { p.title.clone() },
        (None, Some(t)) => t.to_string(),
        (None, None) => if on { "Click a file to hear it".into() } else { "Preview is off".into() },
    }
}

/// Frames from `frame` to the song's next beat (the signature's beat, counted from the bar's start), so a preview
/// lands on it while the song plays (web main.tsx previewDelay).
pub fn to_next_beat(map: &project::tempo::TempoMap, frame: f64) -> f64 {
    let t = map.tick_at(frame);
    let bt = map.beat_ticks_at(t);
    let bs = map.tick_of_bar(map.bar_at(t).floor());
    let next = bs + ((t - bs) / bt - 1e-9).ceil() * bt;
    (map.frame_at(next) - frame).max(0.0)
}

/// What a preview plays: a file the project or the app keeps.
#[derive(Clone, Debug, PartialEq)]
pub enum Sound { Hash(String) }

impl Live {
    /// Plays `sound` to this person only from `at` (0..1) of it, on the song's next beat while it plays: how long it
    /// is, how long until it starts and its waveform.
    pub async fn preview(self: Arc<Self>, sound: Sound, at: f64) -> Result<Heard> {
        let t = self.transport();
        let delay = if t.playing { to_next_beat(&self.map.lock().unwrap(), t.pos) * 48000.0 / self.rate.max(1) as f64 } else { 0.0 };
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let (hash, place, path) = match sound { Sound::Hash(h) => (Some(h), None::<String>, None::<String>) };
            match me.client.request_within(Duration::from_secs(60), |req| ClientMsg::NativePreview { req, hash, place, path, delay: delay.round(), at: (at > 0.0).then_some(at.clamp(0.0, 1.0)) }).await? {
                ServerMsg::Unknown(v) if v.get("t").and_then(|t| t.as_str()) == Some("nativePreview") => Ok(Heard::from_answer(&v, delay.round() / 48000.0)),
                other => Err(anyhow!("expected nativePreview, got {other:?}")),
            }
        }).await.map_err(|e| anyhow!("preview stopped: {e}"))?
    }
    pub fn preview_stop(&self) { let _ = self.client.send(&ClientMsg::NativePreviewStop); }
    /// The preview playing jumps to `at` (0..1) of it.
    pub fn preview_seek(&self, at: f64) { let _ = self.client.send(&ClientMsg::NativePreviewSeek { at: at.clamp(0.0, 1.0) }); }
}

/// What the app said about a preview it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    /// How long the sound is (s).
    pub secs: f64,
    /// How long until it starts (s): the song's next beat while it plays.
    pub delay_s: f64,
    /// Its waveform: the loudest sample in each even slice, 0..255 (none from an older app).
    pub peaks: Vec<u8>,
}

impl Heard {
    fn from_answer(v: &serde_json::Value, delay_s: f64) -> Self {
        let rate = v.get("rate").and_then(|r| r.as_f64()).filter(|r| *r > 0.0).unwrap_or(48000.0);
        let peaks = v.get("peaks").and_then(|p| p.as_array()).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0).clamp(0.0, 255.0) as u8).collect()).unwrap_or_default();
        Heard { secs: v.get("frames").and_then(|f| f.as_f64()).unwrap_or(0.0) / rate, delay_s, peaks }
    }
}

/// Where on the bar's line a press at `x` lands, 0..1 (`left` and `width` the line's).
pub fn line_fraction(x: f32, left: f32, width: f32) -> f64 { if width <= 0.0 { 0.0 } else { ((x - left) / width).clamp(0.0, 1.0) as f64 } }

/// The waveform's columns for a line `columns` wide: each column's height 0..1 (the loudest peak it covers), so
/// any width shows the whole sound.
pub fn wave_columns(peaks: &[u8], columns: usize) -> Vec<f32> {
    if peaks.is_empty() || columns == 0 { return vec![]; }
    (0..columns).map(|c| {
        let a = c * peaks.len() / columns;
        let b = ((c + 1) * peaks.len() / columns).max(a + 1).min(peaks.len());
        peaks[a..b].iter().copied().max().unwrap_or(0) as f32 / 255.0
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn seek_moves_progress_and_end() {
        let mut p = Playing { key: "k".into(), title: "t".into(), at_ms: 0.0, delay_s: 0.5, secs: 10.0, from_s: 0.0 };
        assert_eq!(p.progress(500.0), 0.0);
        assert!((p.progress(1500.0) - 0.1).abs() < 1e-9);
        p.seek(0.8, 2000.0);
        assert!((p.progress(2000.0) - 0.8).abs() < 1e-9);
        assert!((p.progress(3000.0) - 0.9).abs() < 1e-9);
        assert!(!p.over(3900.0));
        assert!(p.over(4000.0));
        p.seek(2.0, 0.0);
        assert_eq!(p.progress(0.0), 1.0);
    }

    #[test]
    fn heard_and_columns() {
        let h = Heard::from_answer(&json!({"t": "nativePreview", "frames": 96000.0, "rate": 48000.0, "peaks": [0, 255, 300, 128]}), 0.25);
        assert_eq!(h, Heard { secs: 2.0, delay_s: 0.25, peaks: vec![0, 255, 255, 128] });
        assert!(Heard::from_answer(&json!({"frames": 48000.0}), 0.0).peaks.is_empty());
        assert_eq!(wave_columns(&[0, 255, 51, 102], 2), vec![1.0, 0.4]);
        assert_eq!(wave_columns(&[255], 3), vec![1.0, 1.0, 1.0]);
        assert!(wave_columns(&[], 3).is_empty());
        assert_eq!(line_fraction(50.0, 0.0, 200.0), 0.25);
        assert_eq!(line_fraction(-5.0, 0.0, 200.0), 0.0);
        assert_eq!(line_fraction(500.0, 0.0, 200.0), 1.0);
    }

    #[test]
    fn library_rows_and_words() {
        let f = LibraryFile { hash: "a".repeat(64), name: "Bass Take.wav".into(), size: 10, seconds: Some(65.0), project: Some("p".into()), project_name: Some("Night Drive".into()), added: 0.0 };
        assert_eq!(library_row(&f, |_| "now".into()), ("Bass Take".to_string(), "From Night Drive".to_string(), Some("1:05".to_string())));
        let g = LibraryFile { project_name: None, seconds: None, ..f };
        assert_eq!(library_row(&g, |_| "2 days ago".into()).1, "Added 2 days ago");
        assert_eq!(library_error(Some(401)), "Sign in to see your library.");
        assert_eq!(library_error(Some(500)), "Couldn't load your library.");
        assert_eq!(library_error(None), "Couldn't load your library.");
        let reply: Vec<LibraryFile> = serde_json::from_value(json!([{"hash": "ab", "name": "x.wav", "size": 3, "seconds": null, "project": null, "projectName": null, "added": 5}])).unwrap();
        assert_eq!(reply[0].added, 5.0);
    }

    /// The api lists the library and hands a token; the edge serves the file (a wrong one once).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_library_file_is_listed_downloaded_and_checked() {
        use axum::extract::Request;
        use axum::response::IntoResponse;
        let bytes = b"RIFF fake wave".to_vec();
        let hash = sha256_hex(&bytes);
        let (h2, b2) = (hash.clone(), bytes.clone());
        let handle = move |req: Request| {
            let (h, b) = (h2.clone(), b2.clone());
            async move {
                let path = req.uri().path().to_string();
                if path == "/v1/library" {
                    return axum::Json(json!({"files": [{"hash": h, "name": "Bass Take.wav", "size": 14, "seconds": 2.5, "project": "p1", "projectName": "Night Drive", "added": 1}]})).into_response();
                }
                if path == "/v1/blobs/tokens" { return axum::Json(json!({"expires": 0, "tokens": {h.clone(): "t1"}})).into_response(); }
                if path == format!("/{h}") && req.headers().get("X-Media-Token").is_some_and(|t| t == "t1") { return b.into_response(); }
                if path.len() == 65 { return b"not it".to_vec().into_response(); }
                axum::http::StatusCode::NOT_FOUND.into_response()
            }
        };
        let app = axum::Router::new().fallback(handle);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let api = sync::Api::new(url.clone(), sync::Credentials::dev("anna")).without_backoff();
        let files = api.library().await.unwrap();
        assert_eq!((files.len(), files[0].project_name.as_deref()), (1, Some("Night Drive")));
        let dir = tempfile::tempdir().unwrap();
        let got = fetch_library_file(&api, &sync::Edge::new(url.clone()), &files[0], dir.path()).await.unwrap();
        assert_eq!((got.file_name().unwrap().to_str().unwrap(), std::fs::read(&got).unwrap()), ("Bass Take.wav", bytes));
        // Another file under that hash is refused and left nowhere.
        let wrong = LibraryFile { hash: "b".repeat(64), name: "Other.wav".into(), ..files[0].clone() };
        assert!(fetch_library_file(&api, &sync::Edge::new(url), &wrong, dir.path()).await.is_err());
        assert!(!dir.path().join("Other.wav").exists());
    }

    /// Leo 2026-12-04: "Couldn't load MIX 0006 [2026-05-05 180507].mp3" in Edge. A file whose project is on this
    /// Mac plays from its Audio Files, brackets and spaces in its name and all, without the network.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_library_file_on_this_mac_is_used_from_its_audio_files() {
        let root = tempfile::tempdir().unwrap();
        let name = "MIX 0006 [2026-05-05 180507].mp3";
        let bytes = b"ID3 fake mp3".to_vec();
        let audio = root.path().join("test computer").join("Audio Files");
        std::fs::create_dir_all(&audio).unwrap();
        std::fs::write(audio.join(name), &bytes).unwrap();
        // A file of that name in another project but other bytes is not it.
        std::fs::create_dir_all(root.path().join("Other").join("Audio Files")).unwrap();
        std::fs::write(root.path().join("Other").join("Audio Files").join(name), b"else").unwrap();
        let f = LibraryFile { hash: sha256_hex(&bytes), name: name.into(), size: bytes.len() as i64, seconds: Some(116.6), project: Some("p".into()), project_name: Some("Renamed".into()), added: 0.0 };
        let roots = vec![root.path().to_path_buf()];
        assert_eq!(local_copy(&f, &roots), Some(audio.join(name)), "found by hash in any project's Audio Files");
        // No server at all: the local copy is enough.
        let api = sync::Api::new("http://127.0.0.1:9", sync::Credentials::dev("anna")).without_backoff();
        let got = library_file(&api, &sync::Edge::new("http://127.0.0.1:9"), &f, root.path(), &roots).await.unwrap();
        assert_eq!(std::fs::read(got).unwrap(), bytes);
        // Not on this Mac and no server: an error that says why.
        let gone = LibraryFile { hash: "c".repeat(64), ..f };
        let e = library_file(&api, &sync::Edge::new("http://127.0.0.1:9"), &gone, root.path(), &roots).await.unwrap_err();
        assert!(!e.to_string().is_empty());
    }

    #[test]
    fn the_preview_bar_says_what_plays_and_when_it_ends() {
        let p = Playing { key: "f:a".into(), title: "Kick".into(), at_ms: 1000.0, delay_s: 0.5, secs: 2.0, from_s: 0.0 };
        assert_eq!(p.progress(1000.0), 0.0);
        assert_eq!(p.progress(2500.0), 0.5);
        assert!(!p.over(3400.0) && p.over(3500.0));
        assert_eq!(bar_line(Some(&p), None, true), "Kick · on the beat");
        assert_eq!(bar_line(None, Some("Snare"), true), "Snare");
        assert_eq!(bar_line(None, None, true), "Click a file to hear it");
        assert_eq!(bar_line(None, None, false), "Preview is off");
    }

    #[test]
    fn a_preview_waits_for_the_next_beat() {
        // 120 BPM at 48 kHz: a beat is 24,000 frames.
        let map = project::tempo::TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]);
        assert_eq!(to_next_beat(&map, 0.0), 0.0);
        assert!((to_next_beat(&map, 1000.0) - 23000.0).abs() < 1e-6);
        assert!((to_next_beat(&map, 24000.0)).abs() < 1e-6);
        // 6/8: the beat is an eighth (12,000 frames).
        let map = project::tempo::TempoMap::new(120.0, &[], 48000.0, (6, 8), &[]);
        assert!((to_next_beat(&map, 13000.0) - 11000.0).abs() < 1e-6);
    }
}
