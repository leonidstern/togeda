//! The browser panel's parts that draw nothing (web arrange/browser.ts, ui/Browser.tsx): a Place's folders and audio
//! files as rows, My Library's rows and words, the preview bar's words and timing, and the app link calls behind them
//! (list and read a file in Places, play a preview to this person only: Bridge.cpp `nativePreview`).
use crate::session::Live;
use anyhow::{Result, anyhow};
use applink::msg::{ClientMsg, ServerMsg};
use base64::Engine as _;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

// ---------- Places ----------

/// One entry of a Place's folder as the app lists it (Places.cpp: subfolders and audio files only).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub name: String, pub dir: bool, pub size: u64 }

/// What is known of a folder: asked, listed, or why not.
#[derive(Clone, Debug, PartialEq)]
pub enum Listing { Loading, Got(Vec<Entry>), Failed(String) }

/// The app's `listing` entries, folders first, then by name with numbers in order ("Kick 2" before "Kick 10").
pub fn parse_listing(v: &serde_json::Value) -> Vec<Entry> {
    let mut out: Vec<Entry> = v.get("entries").and_then(|e| e.as_array()).map(|a| a.iter().filter_map(|e| Some(Entry {
        name: e.get("name")?.as_str()?.to_string(),
        dir: e.get("dir").and_then(|d| d.as_bool()).unwrap_or(false),
        size: e.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
    })).filter(|e| !e.name.starts_with('.')).collect()).unwrap_or_default();
    out.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| natural(&a.name, &b.name)));
    out
}

/// Names compared as people read them: case-free, runs of digits by their value.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let num = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) { s.push(c); it.next(); }
                    s
                };
                let (m, n) = (num(&mut x), num(&mut y));
                let (m2, n2) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let o = m2.len().cmp(&n2.len()).then_with(|| m2.cmp(n2));
                if o != std::cmp::Ordering::Equal { return o; }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != std::cmp::Ordering::Equal { return o; }
                x.next();
                y.next();
            }
        }
    }
}

/// A folder's key in the open set and the listings: "pl:<place>" for its top, "pl:<place>/<path>" inside.
pub fn folder_key(place: &str, path: &str) -> String {
    if path.is_empty() { format!("pl:{place}") } else { format!("pl:{place}/{path}") }
}

/// One row of the Places list.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceRow { pub key: String, pub title: String, pub sub: Option<String>, pub depth: u8, pub kind: PlaceKind }

#[derive(Clone, Debug, PartialEq)]
pub enum PlaceKind {
    /// A pinned folder or a folder inside one (a click opens or closes it).
    Folder { place: String, path: String, open: bool },
    /// An audio file: previewed on a click, dragged onto the timeline.
    File { place: String, path: String, name: String },
    /// A line that only says something ("Loading…", why a folder can't be read, an empty folder).
    Note,
}

/// The Places list (web Browser.tsx usePlaces `items`): each pinned folder, closed until clicked, and what is open
/// inside, folders before files. A file shows its name without the extension and the extension as its second line.
pub fn place_rows(places: &[(String, String)], open: &BTreeSet<String>, listings: &HashMap<String, Listing>) -> Vec<PlaceRow> {
    fn walk(out: &mut Vec<PlaceRow>, place: &str, path: &str, depth: u8, open: &BTreeSet<String>, listings: &HashMap<String, Listing>) {
        let key = folder_key(place, path);
        let note = |out: &mut Vec<PlaceRow>, t: &str| out.push(PlaceRow { key: format!("{key}/~note"), title: t.into(), sub: None, depth, kind: PlaceKind::Note });
        match listings.get(&key) {
            None | Some(Listing::Loading) => note(out, "Loading…"),
            Some(Listing::Failed(why)) => note(out, why),
            Some(Listing::Got(list)) if list.is_empty() => note(out, "No audio files here."),
            Some(Listing::Got(list)) => for e in list {
                let p = if path.is_empty() { e.name.clone() } else { format!("{path}/{}", e.name) };
                if e.dir {
                    let k = folder_key(place, &p);
                    let o = open.contains(&k);
                    out.push(PlaceRow { key: k, title: e.name.clone(), sub: None, depth, kind: PlaceKind::Folder { place: place.into(), path: p.clone(), open: o } });
                    if o { walk(out, place, &p, depth.saturating_add(1), open, listings); }
                } else {
                    let (stem, ext) = split_ext(&e.name);
                    out.push(PlaceRow { key: format!("pf:{place}/{p}"), title: stem.into(), sub: (!ext.is_empty()).then(|| ext.to_uppercase()), depth,
                        kind: PlaceKind::File { place: place.into(), path: p, name: e.name.clone() } });
                }
            },
        }
    }
    let mut out = vec![];
    for (id, name) in places {
        let k = folder_key(id, "");
        let o = open.contains(&k);
        out.push(PlaceRow { key: k, title: name.clone(), sub: None, depth: 0, kind: PlaceKind::Folder { place: id.clone(), path: String::new(), open: o } });
        if o { walk(&mut out, id, "", 1, open, listings); }
    }
    out
}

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
/// The line under the section's name (web Browser.tsx hint).
pub const LIBRARY_HINT: &str = "Audio you uploaded to any of your projects. Dragging it into this one reuses the stored file, so nothing uploads again.";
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

fn sha256_hex(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

// ---------- Preview ----------

/// Preview on Click (the bar's headphones), on unless turned off; kept per person.
pub fn preview_on() -> bool { crate::prefs::get_bool("previewOn").unwrap_or(true) }
pub fn set_preview_on(on: bool) { crate::prefs::set("previewOn", serde_json::Value::Bool(on)); }

/// A preview that plays: which row, its title, when it was asked (ms), how long to its start and how long it is (s).
#[derive(Clone, Debug, PartialEq)]
pub struct Playing { pub key: String, pub title: String, pub at_ms: f64, pub delay_s: f64, pub secs: f64 }

impl Playing {
    /// 0..1 through the sound.
    pub fn progress(&self, now_ms: f64) -> f64 {
        if self.secs <= 0.0 { return 0.0; }
        (((now_ms - self.at_ms) / 1000.0 - self.delay_s) / self.secs).clamp(0.0, 1.0)
    }
    /// Done playing.
    pub fn over(&self, now_ms: f64) -> bool { (now_ms - self.at_ms) / 1000.0 >= self.delay_s + self.secs }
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

/// What a preview plays: a file the project or the app keeps, or a file in Places.
#[derive(Clone, Debug, PartialEq)]
pub enum Sound { Hash(String), Place { place: String, path: String } }

impl Live {
    /// A Place's folder (`path` "" for its top), as the app lists it.
    pub async fn list_place(self: Arc<Self>, place: String, path: String) -> Result<Vec<Entry>> {
        let me = self.clone();
        self.handle.clone().spawn(async move {
            match me.client.request(|req| ClientMsg::List { req, place, path }).await? {
                ServerMsg::Unknown(v) if v.get("t").and_then(|t| t.as_str()) == Some("listing") => Ok(parse_listing(&v)),
                other => Err(anyhow!("expected a listing, got {other:?}")),
            }
        }).await.map_err(|e| anyhow!("listing stopped: {e}"))?
    }
    /// A file in Places, read a chunk at a time (web client.ts readPlace).
    pub async fn read_place(self: Arc<Self>, place: String, path: String) -> Result<Vec<u8>> {
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let mut out: Vec<u8> = vec![];
            let mut size = 1u64;
            while (out.len() as u64) < size {
                let offset = out.len() as f64;
                let (p, q) = (place.clone(), path.clone());
                let v = match me.client.request_within(Duration::from_secs(60), |req| ClientMsg::Read { req, place: p, path: q, offset }).await? {
                    ServerMsg::Unknown(v) if v.get("t").and_then(|t| t.as_str()) == Some("file") => v,
                    other => return Err(anyhow!("expected a file, got {other:?}")),
                };
                if v.get("offset").and_then(|o| o.as_f64()) != Some(offset) { return Err(anyhow!("the app sent the wrong part of the file")); }
                size = v.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                let data = base64::engine::general_purpose::STANDARD.decode(v.get("data").and_then(|d| d.as_str()).unwrap_or("")).map_err(|e| anyhow!("{e}"))?;
                if data.is_empty() && (out.len() as u64) < size { return Err(anyhow!("the app stopped reading the file")); }
                out.extend_from_slice(&data);
            }
            Ok(out)
        }).await.map_err(|e| anyhow!("reading stopped: {e}"))?
    }
    /// Plays `sound` to this person only, on the song's next beat while it plays; how long it is (s) and how long
    /// until it starts (s).
    pub async fn preview(self: Arc<Self>, sound: Sound) -> Result<(f64, f64)> {
        let t = self.transport();
        let delay = if t.playing { to_next_beat(&self.map.lock().unwrap(), t.pos) * 48000.0 / self.rate.max(1) as f64 } else { 0.0 };
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let (hash, place, path) = match sound { Sound::Hash(h) => (Some(h), None, None), Sound::Place { place, path } => (None, Some(place), Some(path)) };
            match me.client.request_within(Duration::from_secs(60), |req| ClientMsg::NativePreview { req, hash, place, path, delay: delay.round() }).await? {
                ServerMsg::Unknown(v) if v.get("t").and_then(|t| t.as_str()) == Some("nativePreview") => {
                    let rate = v.get("rate").and_then(|r| r.as_f64()).filter(|r| *r > 0.0).unwrap_or(48000.0);
                    Ok((v.get("frames").and_then(|f| f.as_f64()).unwrap_or(0.0) / rate, delay.round() / 48000.0))
                }
                other => Err(anyhow!("expected nativePreview, got {other:?}")),
            }
        }).await.map_err(|e| anyhow!("preview stopped: {e}"))?
    }
    pub fn preview_stop(&self) { let _ = self.client.send(&ClientMsg::NativePreviewStop); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn listings_put_folders_first_and_numbers_in_order() {
        let v = json!({"t": "listing", "entries": [{"name": "Kick 10.wav", "size": 5}, {"name": "Loops", "dir": true}, {"name": "kick 2.wav", "size": 3}, {"name": ".DS_Store"}, {"name": "Hats", "dir": true}]});
        let names: Vec<String> = parse_listing(&v).into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Hats", "Loops", "kick 2.wav", "Kick 10.wav"]);
        assert_ne!(natural("a01", "a1"), std::cmp::Ordering::Equal, "same value: decided by the text, never equal");
    }

    #[test]
    fn places_open_folder_by_folder() {
        let places = vec![("p1".to_string(), "Samples".to_string()), ("p2".to_string(), "Stems".to_string())];
        let mut open = BTreeSet::new();
        let mut got = HashMap::new();
        let rows = place_rows(&places, &open, &got);
        assert_eq!(rows.len(), 2, "closed until clicked");
        open.insert(folder_key("p1", ""));
        assert_eq!(place_rows(&places, &open, &got)[1].title, "Loading…");
        got.insert(folder_key("p1", ""), Listing::Got(vec![Entry { name: "Drums".into(), dir: true, size: 0 }, Entry { name: "Pad.aif".into(), dir: false, size: 9 }]));
        open.insert(folder_key("p1", "Drums"));
        got.insert(folder_key("p1", "Drums"), Listing::Got(vec![Entry { name: "Kick.wav".into(), dir: false, size: 9 }]));
        got.insert(folder_key("p2", ""), Listing::Failed("The Togeda app can't open that folder.".into()));
        open.insert(folder_key("p2", ""));
        let rows = place_rows(&places, &open, &got);
        let shown: Vec<(&str, u8)> = rows.iter().map(|r| (r.title.as_str(), r.depth)).collect();
        assert_eq!(shown, [("Samples", 0), ("Drums", 1), ("Kick", 2), ("Pad", 1), ("Stems", 0), ("The Togeda app can't open that folder.", 1)]);
        assert_eq!(rows[2].kind, PlaceKind::File { place: "p1".into(), path: "Drums/Kick.wav".into(), name: "Kick.wav".into() });
        assert_eq!(rows[3].sub.as_deref(), Some("AIF"));
        assert_eq!(rows[1].kind, PlaceKind::Folder { place: "p1".into(), path: "Drums".into(), open: true });
        got.insert(folder_key("p1", "Drums"), Listing::Got(vec![]));
        assert_eq!(place_rows(&places, &open, &got)[2].title, "No audio files here.");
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

    #[test]
    fn the_preview_bar_says_what_plays_and_when_it_ends() {
        let p = Playing { key: "f:a".into(), title: "Kick".into(), at_ms: 1000.0, delay_s: 0.5, secs: 2.0 };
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
