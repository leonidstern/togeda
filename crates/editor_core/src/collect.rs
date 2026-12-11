//! File › Collect All and Save (#834, Leo 2026-12-10 "do like in live"): as Live's, everything the project uses that
//! lives outside its folder is copied in and the project points at the copies, then it is saved.
//!
//! What can be outside: Togeda already copies imported audio, video, cut-list media, device samples and an Ableton
//! set's samples in when they come in, and clips name their sound by its bytes (find_audio). What stays outside is
//! (1) files a plug-in's settings name by path (an AUSampler's zones, an IR or sample a plug-in keeps as text), and
//! (2) a sound the project plays that isn't in its Audio Files but is on this Mac (another project's Audio Files).
//! `survey` lists them by where they are (no copying); `collect` copies the ticked ones in (`project::import::keep`:
//! never the same bytes twice) and points the settings at them: an AUSampler at `togeda-audio:<sha256>` (each Mac's
//! app puts its own path there, as for Togeda's kits), other text settings at the copy's path. Settings that aren't
//! text keep their paths (named in `left`). The caller saves.
use project::edit::Editor;
use project::find_audio::{self, Want};
use project::types::Song;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Where a file was found: the sheet groups by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source { OtherProjects, Elsewhere }
impl Source {
    pub const ALL: [Source; 2] = [Source::Elsewhere, Source::OtherProjects];
    pub fn words(self) -> &'static str {
        match self { Source::Elsewhere => "Elsewhere on this Mac", Source::OtherProjects => "In other projects' folders" }
    }
    pub fn code(self) -> &'static str { match self { Source::Elsewhere => "elsewhere", Source::OtherProjects => "projects" } }
}

/// What uses the file.
#[derive(Clone, Debug, PartialEq)]
pub enum Use {
    /// A sound a clip or the project's files list plays, missing from Audio Files.
    Sound { hash: String },
    /// A path inside a plug-in's settings, as written there.
    Setting { track: String, key: String, plugin: String, written: String },
    /// The picture (or an earlier cut), missing from the Picture folder: kept there under its own name.
    Picture { name: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub source: Source, pub from: PathBuf, pub bytes: u64, pub what: String, pub used: Use }

/// What Collect would do.
#[derive(Clone, Debug, Default)]
pub struct Survey {
    pub items: Vec<Item>,
    /// Sounds found nowhere on this Mac (File › Find Missing Audio… looks in a folder you pick).
    pub missing: Vec<Want>,
    /// Plug-ins whose settings name files outside but aren't text Togeda can change: "Kontakt 7 on Drums".
    pub left: Vec<String>,
}
impl Survey {
    /// The groups in order with their item count and bytes (a file used twice counted once).
    pub fn groups(&self) -> Vec<(Source, usize, u64)> {
        Source::ALL.iter().filter_map(|&s| {
            let mut seen = std::collections::HashSet::new();
            let (mut n, mut b) = (0, 0);
            for i in self.items.iter().filter(|i| i.source == s) { if seen.insert(&i.from) { n += 1; b += i.bytes; } }
            (n > 0).then_some((s, n, b))
        }).collect()
    }
    pub fn bytes_of(&self, ticked: &[Source]) -> u64 { self.groups().iter().filter(|g| ticked.contains(&g.0)).map(|g| g.2).sum() }
}

/// What Collect did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collected { pub files: usize, pub bytes: u64, pub settings: usize }
impl Collected {
    /// The status line after the save.
    pub fn line(&self) -> String {
        if self.files == 0 { return "Collected nothing: everything the project uses is in its folder. Saved.".into(); }
        let f = if self.files == 1 { "1 file".to_string() } else { format!("{} files", self.files) };
        format!("Collected {f} ({}) into the project's folder and saved.", crate::save_as::size_words(self.bytes))
    }
}

const MEDIA: &[&str] = &["wav", "wave", "aif", "aiff", "aifc", "flac", "mp3", "m4a", "caf", "ogg", "opus", "rex", "rx2", "sfz", "sf2", "nki", "exs", "ir"];

/// A slot's settings as bytes: inline (base64) or from the file's plug-in parts.
fn state_bytes(slot: &project::types::FxSlot, plugins: &BTreeMap<String, Vec<u8>>) -> Option<Vec<u8>> {
    if let Some(s) = slot.state.as_deref().filter(|s| !s.is_empty()) { return project::util::b64_decode(s); }
    slot.state_hash.as_ref().and_then(|h| plugins.get(h)).cloned()
}

fn unescape(t: &str) -> String { t.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&") }
fn escape(t: &str) -> String { t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }
fn unpercent(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) { out.push(v); i += 3; continue; }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Paths to media files written in `bytes` (text or not): (as written, the file it names). A path starts with "/" or
/// "file:///" where a value starts (after a quote, ">", "=", a control byte or at the start) and runs to the next of
/// those; it counts when it ends in a sound's or IR's extension.
pub fn paths_in(bytes: &[u8]) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = vec![];
    let starts = |c: u8| c < 0x20 || matches!(c, b'>' | b'"' | b'\'' | b'=' | 0x7f);
    let mut i = 0;
    while i < bytes.len() {
        let url = bytes[i..].starts_with(b"file:///");
        if !(bytes[i] == b'/' || url) || (i > 0 && !starts(bytes[i - 1])) { i += 1; continue; }
        let end = bytes[i..].iter().position(|&c| c < 0x20 || matches!(c, b'<' | b'"' | b'\'' | 0x7f)).map_or(bytes.len(), |p| p + i);
        let span = &bytes[i..end];
        i = end.max(i + 1);
        let Ok(written) = std::str::from_utf8(span) else { continue };
        let written = written.trim_end().to_string();
        let plain = match written.strip_prefix("file://") { Some(p) => unpercent(p), None => unescape(&written) };
        let p = PathBuf::from(&plain);
        if !p.extension().is_some_and(|x| MEDIA.contains(&x.to_string_lossy().to_lowercase().as_str())) { continue; }
        if !out.iter().any(|(w, _)| *w == written) { out.push((written, p)); }
    }
    out
}

fn canon(p: &Path) -> PathBuf { std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()) }

fn source_of(p: &Path, projects_root: Option<&Path>) -> Source {
    match projects_root { Some(r) if canon(p).starts_with(canon(r)) => Source::OtherProjects, _ => Source::Elsewhere }
}

/// What the project at `folder` uses from outside it. `projects_root`: Music › Togeda, where sounds missing from
/// Audio Files are looked for in the other projects' folders (None: not looked for).
pub fn survey(song: &Song, plugins: &BTreeMap<String, Vec<u8>>, folder: &Path, projects_root: Option<&Path>) -> Survey {
    let mut sv = Survey::default();
    let inside = canon(folder);
    let tracks = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter());
    for t in tracks {
        for slot in &t.fx {
            let Some(b) = state_bytes(slot, plugins) else { continue };
            let found: Vec<(String, PathBuf)> = paths_in(&b).into_iter().filter(|(_, p)| p.is_file() && !canon(p).starts_with(&inside)).collect();
            if found.is_empty() { continue; }
            let name = if slot.name.is_empty() { slot.plugin.clone() } else { slot.name.clone() };
            if std::str::from_utf8(&b).is_err() { sv.left.push(format!("{name} on {}", t.name)); continue; }
            for (written, p) in found {
                let bytes = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                let what = format!("{} ({name} on {})", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), t.name);
                sv.items.push(Item { source: source_of(&p, projects_root), from: p, bytes, what,
                    used: Use::Setting { track: t.id.clone(), key: slot.key.clone(), plugin: slot.plugin.clone(), written } });
            }
        }
    }
    pictures(song, folder, projects_root, &mut sv);
    let wants = find_audio::missing(song, &crate::trackcopy::audio_dirs(&find_togeda_in(folder)));
    if wants.is_empty() { return sv; }
    let mut found: Vec<(String, PathBuf)> = vec![];
    if let Some(root) = projects_root.filter(|r| r.is_dir()) {
        let stop = AtomicBool::new(false);
        let skip = vec![folder.join("Audio Files"), folder.to_path_buf()];
        found = find_audio::locate(&wants, root, &skip, &stop).0;
    }
    for w in wants {
        match found.iter().find(|(h, _)| *h == w.hash) {
            Some((_, p)) => sv.items.push(Item { source: source_of(p, projects_root), from: p.clone(), bytes: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
                what: if w.name.is_empty() { p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { w.name.clone() }, used: Use::Sound { hash: w.hash.clone() } }),
            None => sv.missing.push(w),
        }
    }
    sv
}

/// Picture files the project names (the picture and its earlier cuts, by name and size) that aren't in its Picture
/// folder, looked for in the other projects' Picture folders. A linked picture downloads by itself; text pictures
/// (cut lists, .svg, .html) are in the project.
fn pictures(song: &Song, folder: &Path, projects_root: Option<&Path>, sv: &mut Survey) {
    let p = &song.picture;
    let vids = p.video.iter().chain(p.versions.iter().filter_map(|v| v.get("v")));
    for v in vids {
        if v.get("code").is_some_and(|c| c.is_string()) || v.get("src").is_some_and(|c| c.is_string()) { continue; }
        let Some(name) = v.get("name").and_then(|n| n.as_str()).filter(|n| crate::picture_edit::is_video_name(n) && !n.contains(['/', '\\']) && !n.starts_with('.')) else { continue };
        if folder.join("Picture").join(name).is_file() || sv.items.iter().any(|i| i.used == Use::Picture { name: name.into() }) { continue; }
        let size = v.get("size").and_then(|s| s.as_u64());
        let Some(root) = projects_root.filter(|r| r.is_dir()) else { continue };
        let inside = canon(folder);
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        let found = rd.flatten().map(|e| e.path().join("Picture").join(name))
            .filter(|f| !canon(f).starts_with(&inside))
            .find(|f| std::fs::metadata(f).is_ok_and(|m| m.is_file() && size.is_none_or(|s| s == 0 || s == m.len())));
        if let Some(f) = found {
            let bytes = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
            sv.items.push(Item { source: source_of(&f, projects_root), from: f, bytes, what: format!("{name} (the picture)"), used: Use::Picture { name: name.into() } });
        }
    }
}

/// The folder's .togeda (for `audio_dirs`); the folder itself when there is none.
fn find_togeda_in(folder: &Path) -> PathBuf { crate::session::find_togeda(folder).unwrap_or_else(|_| folder.join("x.togeda")) }

/// Copies `items` into `folder` and points the settings at the copies, as one Undo step named "Collect All and Save".
/// Returns what it did and the plug-in parts to add (settings kept by hash: new bytes, new hash). A file that can't be
/// New plug-in settings (sha256 → bytes) for the project's plugins map.
pub type Parts = Vec<(String, Vec<u8>)>;
/// A slot's plug-in and its (written, copy) path pairs.
type Slot = (String, Vec<(String, String)>);

/// read stops it before any setting changes.
pub fn collect(ed: &mut Editor, plugins: &BTreeMap<String, Vec<u8>>, folder: &Path, items: &[Item]) -> anyhow::Result<(Collected, Parts)> {
    let mut done = Collected::default();
    let mut copied: HashMap<PathBuf, (PathBuf, String)> = HashMap::new();
    for i in items {
        if copied.contains_key(&i.from) { continue; }
        let bytes = std::fs::read(&i.from).map_err(|e| anyhow::anyhow!("{}: {e}", i.from.display()))?;
        let to = match &i.used {
            // The picture keeps its name in Picture (the project finds it by name); copied whole, not read twice.
            Use::Picture { name } => {
                let to = folder.join("Picture").join(name);
                std::fs::create_dir_all(folder.join("Picture"))?;
                if !to.exists() { std::fs::copy(&i.from, &to)?; }
                to
            }
            _ => project::import::keep(folder, &i.from, &bytes)?,
        };
        done.files += 1;
        done.bytes += bytes.len() as u64;
        copied.insert(i.from.clone(), (to, project::audio::sha256_hex(&bytes)));
    }
    // Each slot's paths and what goes in their place.
    let mut by_slot: BTreeMap<(String, String), Slot> = BTreeMap::new();
    for i in items {
        let Use::Setting { track, key, plugin, written } = &i.used else { continue };
        let Some((to, hash)) = copied.get(&i.from) else { continue };
        let now = if plugin == project::edit::kit::SAMPLER_ID && !written.starts_with("file://") { format!("{}{hash}", project::edit::kit::AUDIO_REF) }
            else if written.starts_with("file://") { format!("file://{}", to.display().to_string().replace(' ', "%20")) }
            else if *written != unescape(written) { escape(&to.display().to_string()) }
            else { to.display().to_string() };
        by_slot.entry((track.clone(), key.clone())).or_insert_with(|| (plugin.clone(), vec![])).1.push((written.clone(), now));
    }
    let song = ed.song();
    let mut parts = vec![];
    let mut writes: Vec<(String, String, Option<String>, Option<String>)> = vec![];
    for ((track, key), (_, swaps)) in by_slot {
        let Some(slot) = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).find(|t| t.id == track).and_then(|t| t.fx.iter().find(|x| x.key == key)) else { continue };
        let Some(b) = state_bytes(slot, plugins) else { continue };
        let Ok(mut text) = String::from_utf8(b) else { continue };
        for (w, now) in &swaps { text = text.replace(w.as_str(), now); }
        if slot.state.as_deref().is_some_and(|s| !s.is_empty()) {
            writes.push((track, key, Some(project::util::b64_encode(text.as_bytes())), None));
        } else {
            let h = project::audio::sha256_hex(text.as_bytes());
            parts.push((h.clone(), text.into_bytes()));
            writes.push((track, key, None, Some(h)));
        }
        done.settings += 1;
    }
    if !writes.is_empty() {
        ed.tx("Collect All and Save", |e| { for (t, k, s, h) in &writes { e.repoint_fx_state(t, k, s.as_deref(), h.as_deref()); } });
    }
    Ok((done, parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;

    #[test]
    fn paths_are_found_in_text_and_urls_and_not_inside_other_paths() {
        let xml = b"<dict><string>/Users/me/Samples/Kick One.wav</string><string>file:///Volumes/Drive/IR%20Hall.wav</string><string>/Users/me/readme.txt</string></dict>";
        let p = paths_in(xml);
        assert_eq!(p.iter().map(|(w, _)| w.as_str()).collect::<Vec<_>>(), ["/Users/me/Samples/Kick One.wav", "file:///Volumes/Drive/IR%20Hall.wav"]);
        assert_eq!(p[1].1, PathBuf::from("/Volumes/Drive/IR Hall.wav"));
        assert_eq!(paths_in(b"<string>/Volumes/x/Users/y.wav</string>").len(), 1, "one path, not its tail too");
        assert!(paths_in(b"a/b.wav").is_empty(), "not a path in the middle of a word");
    }

    /// #834: an AUSampler zone and a sound missing from Audio Files (found in another project's folder) come in, the
    /// settings point at the copy, and after the save the project needs nothing outside its folder.
    #[test]
    fn collect_brings_in_outside_samples_and_missing_sounds_and_repoints() {
        let music = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(music.path(), "Song").unwrap().togeda;
        let folder = file.parent().unwrap().to_path_buf();
        // A sound the project plays moves to another project's folder (as after a copy by hand).
        let audio = folder.join("Audio Files");
        let moved: PathBuf = std::fs::read_dir(&audio).unwrap().flatten().next().unwrap().path();
        let other = music.path().join("Other").join("Audio Files");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::rename(&moved, other.join(moved.file_name().unwrap())).unwrap();
        // A sample outside, named by an AUSampler's settings.
        let outside = tempfile::tempdir().unwrap();
        let sample = outside.path().join("Snare.wav");
        std::fs::write(&sample, b"RIFF....WAVEsnare").unwrap();
        // The picture is in another project's Picture folder, not this one's.
        std::fs::create_dir_all(music.path().join("Other").join("Picture")).unwrap();
        std::fs::write(music.path().join("Other").join("Picture").join("Reel 1.mov"), b"moov").unwrap();
        let mut doc = EditDoc::open(&file, "u1").unwrap();
        let video = serde_json::json!({ "id": "v1", "name": "Reel 1.mov", "size": 4, "dur": 10.0, "w": 1920, "h": 1080, "tc": 0, "by": "u1" });
        doc.ed.tx("Add Video", |e| e.set_video(Some(&video), Some((24.0, false))));
        let track = doc.song().tracks[0].id.clone();
        let xml = format!("<plist><dict><key>file-references</key><dict><key>Sample:1</key><string>{}</string></dict></dict></plist>", sample.display());
        let key = "sampler1".to_string();
        let fx = project::edit::fx::NewFx { key: key.clone(), plugin: project::edit::kit::SAMPLER_ID.into(), name: "AUSampler".into(), vendor: "Apple".into(), format: "AU".into(), inst: false };
        assert!(doc.ed.tx("add", |e| e.add_fx(&track, &fx, false)));
        doc.ed.tx("state", |e| e.repoint_fx_state(&track, &key, Some(&project::util::b64_encode(xml.as_bytes())), None));

        let sv = survey(&doc.song(), doc.plugin_states(), &folder, Some(music.path()));
        assert_eq!(sv.groups().iter().map(|g| (g.0, g.1)).collect::<Vec<_>>(), [(Source::Elsewhere, 1), (Source::OtherProjects, 2)]);
        assert!(sv.missing.is_empty() && sv.left.is_empty());

        let states = doc.plugin_states().clone();
        let (done, parts) = collect(&mut doc.ed, &states, &folder, &sv.items).unwrap();
        doc.add_plugin_states(parts);
        doc.dirty = true;
        doc.save().unwrap();
        assert_eq!(done.files, 3);
        assert_eq!(std::fs::read(folder.join("Picture").join("Reel 1.mov")).unwrap(), b"moov", "the picture is in Picture");
        assert_eq!(done.settings, 1);
        assert!(audio.join(moved.file_name().unwrap()).exists(), "the missing sound is back in Audio Files");
        assert!(audio.join("Snare.wav").exists(), "the sample is in Audio Files");
        let again = EditDoc::open(&file, "u1").unwrap();
        let slot = again.song().tracks[0].fx.iter().find(|x| x.key == key).cloned().unwrap();
        let now = String::from_utf8(project::util::b64_decode(slot.state.as_deref().unwrap()).unwrap()).unwrap();
        assert!(now.contains(&format!("togeda-audio:{}", project::audio::sha256_hex(b"RIFF....WAVEsnare"))), "{now}");
        assert!(!now.contains(&sample.display().to_string()), "no path outside left");
        let after = survey(&again.song(), again.plugin_states(), &folder, Some(music.path()));
        assert!(after.items.is_empty() && after.missing.is_empty(), "nothing left to collect");
        assert_eq!(Collected::default().line(), "Collected nothing: everything the project uses is in its folder. Saved.");
    }
}
