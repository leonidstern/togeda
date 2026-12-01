//! Tracks from another project (web trackCopy.ts + ui/TrackCopy.tsx): Import Tracks… picks a project on this Mac and
//! some of its tracks and brings them in (At Their Time, or At the Insert Line); Save as New Project… makes a new
//! project folder from some tracks of this one. Bring Back Tracks from a version uses the same `Editor::copy_tracks_from`
//! with a `Source` made from the version's song. The writing is `project::edit::trackcopy`; this file holds the rows
//! and sentences of the picker, what a copy needs (audio files and plug-in settings, which live outside the song),
//! and the two ways in. The app layer shows the sheets and tells the engine about the files that came.
//!
//! Where it stops (the web does these): Session View slots, comments ("Bring their comments") and a drum kit's
//! sample files don't come along. A Time track keeps its time when the two tempo maps differ; the rest keep their bar.
use crate::edit::EditDoc;
use anyhow::{anyhow, Result};
use loro::{LoroDoc, LoroValue, TreeParentId};
use project::edit::trackcopy::{CopyOpts, Copied};
use project::edit::{holds_clips, Editor, Env};
use project::types::{Song, Track};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// Another project's song, read to copy tracks out of it.
pub struct Source {
    pub ed: Editor,
    pub file: PathBuf,
    pub name: String,
    pub plugins: BTreeMap<String, Vec<u8>>,
    /// Bring Back Tracks: this is a version of the project itself (its sounds are already in the folder), and the
    /// ids of the tracks the project holds now (the ones missing there come back ticked).
    pub back: Option<std::collections::HashSet<String>>,
}

impl Source {
    /// A version of `dest` itself, for Bring Back Tracks…: the project as it was at the version, read like Preview.
    pub fn from_version(dest: &EditDoc, id: &str) -> Result<Source> {
        let v = dest.versions.iter().find(|v| v.id == id && !v.deleted).ok_or_else(|| anyhow!("That version is gone."))?;
        let fork = dest.ed.song_at(&v.vv).map_err(|e| anyhow!("{e}"))?;
        let ed = Editor::new(fork, None, "version", Env::real());
        let name = v.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "this version".into());
        let here = dest.song().tracks.iter().map(|t| t.id.clone()).collect();
        Ok(Source { ed, file: dest.path.clone(), name, plugins: dest.plugin_states().clone(), back: Some(here) })
    }
    /// The track ids a Bring Back picker starts with ticked: the ones deleted since the version.
    pub fn gone_since(&self) -> Vec<String> {
        let Some(here) = &self.back else { return vec![] };
        self.rows().into_iter().filter(|r| !here.contains(&r.id)).map(|r| r.id).collect()
    }
    /// A project's `.togeda`, or its folder.
    pub fn open(path: &Path) -> Result<Source> {
        let file = crate::session::find_togeda(path)?;
        let parts = project::read_parts(&file)?;
        let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let ed = Editor::open(&file, "import", Env::real())?;
        Ok(Source { ed, file, name: parts.name.unwrap_or(stem), plugins: parts.plugins, back: None })
    }
    pub fn song(&self) -> std::rc::Rc<Song> { self.ed.song() }
    pub fn rows(&self) -> Vec<Row> { rows(&self.song()) }
    pub fn dirs(&self) -> Vec<PathBuf> { audio_dirs(&self.file) }
}

/// A project's Audio Files folders: its own and, for an alternative, its Main's (the sounds live there).
pub fn audio_dirs(file: &Path) -> Vec<PathBuf> {
    let Some(folder) = file.parent() else { return vec![] };
    let mut v = vec![folder.join("Audio Files")];
    if folder.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "Alternatives") {
        if let Some(main) = folder.parent().and_then(|p| p.parent()) { v.push(main.join("Audio Files")); }
    }
    v
}

/// One line of the picker: a track of the other project.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub color: i64,
    /// "14 clips · 3 plug-ins"
    pub info: String,
}

fn plural(n: usize, word: &str) -> String { format!("{n} {word}{}", if n == 1 { "" } else { "s" }) }

/// The audio tracks of a project (groups, VCAs and returns are left out), in its order.
pub fn rows(song: &Song) -> Vec<Row> {
    song.tracks.iter().filter(|t| holds_clips(Some(t))).map(|t| {
        let (mut n, mut k) = (0, 0);
        for c in song.clips.iter().filter(|c| c.span.t == t.id) { if c.lane.as_deref().is_some_and(|l| !l.is_empty()) { k += 1 } else { n += 1 } }
        let info = [(n > 0 || k == 0).then(|| plural(n, "clip")), (k > 0).then(|| plural(k, "take")), (!t.fx.is_empty()).then(|| plural(t.fx.len(), "plug-in"))]
            .into_iter().flatten().collect::<Vec<_>>().join(" · ");
        Row { id: t.id.clone(), name: t.name.clone(), color: t.color, info }
    }).collect()
}

/// What a copy needs from the source besides the song: the audio files its clips play and the plug-in settings its
/// plug-ins point at (on the tracks and on the returns they send to).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Needs { pub blobs: Vec<String>, pub states: Vec<String> }

pub fn needs(song: &Song, ids: &[String]) -> Needs {
    let mut want: HashSet<&str> = ids.iter().map(String::as_str).collect();
    for t in song.tracks.iter().filter(|t| ids.contains(&t.id)) {
        want.extend(t.sends.keys().map(String::as_str));
        if let Some(o) = &t.out { want.insert(o.as_str()); }
    }
    let (mut blobs, mut states) = (vec![], vec![]);
    for t in song.tracks.iter().chain(song.returns.iter()).filter(|t| want.contains(t.id.as_str())) {
        for h in t.fx.iter().filter_map(|s| s.state_hash.clone()) { if !states.contains(&h) { states.push(h); } }
    }
    for c in song.clips.iter().filter(|c| ids.contains(&c.span.t)) {
        if let Some(b) = &c.blob { if !blobs.contains(b) { blobs.push(b.clone()); } }
    }
    Needs { blobs, states }
}

/// Copies the audio files `blobs` name from `from_dirs` (found by the SHA-256 of their bytes) into
/// `<folder>/Audio Files`, under their own names. Returns the paths now there and how many files weren't found.
pub fn copy_files(from_dirs: &[PathBuf], blobs: &[String], folder: &Path) -> Result<(Vec<PathBuf>, usize)> {
    let mut want: HashSet<&str> = blobs.iter().map(String::as_str).collect();
    let mut kept = vec![];
    for dir in from_dirs {
        if want.is_empty() { break; }
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
        files.sort();
        for f in files {
            if want.is_empty() { break; }
            let bytes = std::fs::read(&f)?;
            let h = project::audio::sha256_hex(&bytes);
            if want.remove(h.as_str()) { kept.push(crate::import::keep(folder, &f, &bytes)?); }
        }
    }
    Ok((kept, want.len()))
}

/// Where the tracks' time goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Place { #[default] Time, Insert }

/// What came in.
#[derive(Clone, Debug, Default)]
pub struct Imported {
    pub tracks: Vec<String>,
    pub lost_sends: usize,
    /// Audio files the other project's folder doesn't hold.
    pub missing: usize,
    /// The audio files copied into this project's Audio Files (the app tells the engine about them).
    pub kept: Vec<PathBuf>,
}

/// What an import will do: the tracks (audio ones of the source, in its order), how far their time moves, and what
/// the copy needs besides the song. Made without touching either project, so the app can copy the files off its
/// window's thread, tell the engine about them, and then `place` the tracks.
#[derive(Clone, Debug)]
pub struct Plan { pub ids: Vec<String>, pub shift: f64, pub need: Needs }

/// Plans Import Tracks of `ids` from `src` into the project at `dest`. At the Insert Line puts the first clip of the
/// lot at `insert_tick`.
pub fn plan(src: &Source, dest: &Path, ids: &[String], place: Place, insert_tick: f64) -> Result<Plan> {
    let song = src.song();
    let ids: Vec<String> = song.tracks.iter().filter(|t| ids.contains(&t.id) && holds_clips(Some(t))).map(|t| t.id.clone()).collect();
    if ids.is_empty() { return Err(anyhow!("Pick the tracks to import.")); }
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if src.back.is_none() && canon(&src.file) == canon(dest) { return Err(anyhow!("That's this project. Duplicate Track copies a track here.")); }
    let mut shift = 0.0;
    if place == Place::Insert {
        let first = song.clips.iter().filter(|c| ids.contains(&c.span.t) && c.lane.as_deref().is_none_or(str::is_empty)).map(|c| c.span.s).fold(f64::INFINITY, f64::min);
        if first.is_finite() { shift = insert_tick - first; }
    }
    let need = needs(&song, &ids);
    Ok(Plan { ids, shift, need })
}

/// Writes the planned tracks into `dest` as one Undo step "Import Tracks" (the audio files are in its folder by now:
/// `kept` and `missing` are what `copy_files` said). The new tracks go right after `after`, else at the end.
pub fn place(dest: &mut EditDoc, src: &Source, plan: &Plan, after: Option<&str>, kept: Vec<PathBuf>, missing: usize) -> Imported {
    dest.add_plugin_states(plan.need.states.iter().filter_map(|h| src.plugins.get(h).map(|b| (h.clone(), b.clone()))));
    // A track still here comes back beside it as "Name (Version)"; one deleted since comes back under its own name.
    let suffix = if src.back.is_some() { format!(" ({})", src.name) } else { String::new() };
    let step = if src.back.is_some() { "Bring Back Tracks" } else { "Import Tracks" };
    let opts = CopyOpts { ids: plan.ids.clone(), shift: plan.shift, after: after.map(str::to_string), suffix, ..Default::default() };
    let Copied { tracks, lost_sends, .. } = dest.ed.tx(step, |e| e.copy_tracks_from(&src.ed, &opts));
    dest.dirty = true;
    Imported { tracks, lost_sends, missing, kept }
}

/// Import Tracks in one go (the app does the steps apart so the files copy off the window's thread).
pub fn import(dest: &mut EditDoc, src: &Source, ids: &[String], place_at: Place, insert_tick: f64, after: Option<&str>) -> Result<Imported> {
    let p = plan(src, &dest.path, ids, place_at, insert_tick)?;
    let folder = dest.path.parent().map(Path::to_path_buf).unwrap_or_default();
    let (kept, missing) = copy_files(&src.dirs(), &p.need.blobs, &folder)?;
    Ok(place(dest, src, &p, after, kept, missing))
}

/// The line after an import (the web's toast).
pub fn done_line(from: &str, i: &Imported) -> String {
    let what = plural(i.tracks.len(), "track");
    let mut s = format!("Imported {what} from “{from}”.");
    if i.lost_sends > 0 { s += &format!(" {} no return to go to (4 at most).", if i.lost_sends == 1 { "A send had".to_string() } else { format!("{} sends had", i.lost_sends) }); }
    if i.missing > 0 { s += &format!(" {} ready in that project yet.", if i.missing == 1 { "1 audio file isn't".to_string() } else { format!("{} audio files aren't", i.missing) }); }
    s + &format!(" Cmd+Z takes {} away.", if i.tracks.len() == 1 { "it" } else { "them" })
}

/// The line after Bring Back Tracks.
pub fn back_line(from: &str, i: &Imported) -> String {
    let mut s = done_line(from, i).replacen("Imported", "Brought back", 1);
    s = s.replacen(&format!(" from “{from}”"), "", 1);
    s.replacen(&format!("Brought back {}.", plural(i.tracks.len(), "track")), &format!("Brought back {} from “{from}”.", plural(i.tracks.len(), "track")), 1)
}

/// Save as New Project's sheet: the tracks it makes a project from and the line that says what comes with them.
#[derive(Clone, Debug, PartialEq)]
pub struct SavePlan { pub tracks: Vec<String>, pub summary: String }

/// The audio tracks among `picked` (in the project's order), else an error to say.
pub fn save_plan(song: &Song, picked: &[String]) -> Result<SavePlan, String> {
    let tracks: Vec<&Track> = song.tracks.iter().filter(|t| picked.contains(&t.id) && holds_clips(Some(t))).collect();
    if tracks.is_empty() { return Err("Pick audio tracks to make a project from.".into()); }
    let names: Vec<&str> = tracks.iter().map(|t| t.name.as_str()).collect();
    let list = if names.len() > 1 { format!("{} and {}", names[..names.len() - 1].join(", "), names[names.len() - 1]) } else { names[0].to_string() };
    let rets: Vec<String> = song.returns.iter().enumerate()
        .filter(|(_, r)| tracks.iter().any(|t| t.sends.contains_key(&r.id) || t.out.as_deref() == Some(r.id.as_str())))
        .map(|(i, _)| format!("Return {}", crate::mixer::values::return_letter(i))).collect();
    let tail = if rets.is_empty() { String::new() } else { format!(", with {} {} to", rets.join(" and "), if tracks.len() == 1 { "it sends" } else { "they send" }) };
    Ok(SavePlan { tracks: tracks.iter().map(|t| t.id.clone()).collect(), summary: format!("{list}{tail}.") })
}

/// A new project's name for a folder: no slashes or colons, trimmed.
pub fn folder_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':') { '-' } else { c }).collect::<String>().trim().trim_start_matches('.').chars().take(80).collect();
    if n.is_empty() { "Untitled".into() } else { n }
}

/// The empty project, as the relay and the window make one (localProjects.ts startSong), with no starter track.
fn genesis(doc: &LoroDoc, name: &str) -> Result<()> {
    let meta = doc.get_map("meta");
    meta.insert("schema", LoroValue::I64(1))?;
    meta.insert("ppq", LoroValue::I64(960))?;
    meta.insert("rate", LoroValue::I64(48000))?;
    meta.insert("bpm", LoroValue::I64(120))?;
    meta.insert("sig", LoroValue::from(vec![LoroValue::I64(4), LoroValue::I64(4)]))?;
    let master = doc.get_tree("structure").create(TreeParentId::Root)?;
    let m = doc.get_tree("structure").get_meta(master)?;
    m.insert("kind", "master")?;
    m.insert("name", "Master")?;
    meta.insert("masterId", master.to_string())?;
    doc.set_next_commit_origin("sys:genesis");
    doc.commit();
    meta.insert("name", name)?;
    doc.commit();
    Ok(())
}

/// What Save as New Project made: the new project's file and folder, and the audio files it still needs copied from
/// `dirs` (`copy_files`: the app does that off its window's thread; `save_as_new` does it at once).
#[derive(Clone, Debug)]
pub struct Saved { pub file: PathBuf, pub folder: PathBuf, pub tracks: usize, pub missing: usize, pub lost_sends: usize, pub dirs: Vec<PathBuf>, pub blobs: Vec<String> }

/// Save as New Project, the project itself: a new folder `<root>/<name>` (" 2" and on when it exists) with its
/// `.togeda` holding `ids` of `src` and the groups they are in, the returns they send to, tempo, signature, sample
/// rate, start timecode and the markers (those inside `range`, with one). `range` cuts the clips to those ticks. The
/// audio files are not copied yet (`Saved::dirs`, `blobs`).
pub fn save_song(src: &EditDoc, ids: &[String], range: Option<(f64, f64)>, name: &str, root: &Path) -> Result<Saved> {
    let name = name.trim();
    if name.is_empty() { return Err(anyhow!("Give the project a name.")); }
    let song = src.song();
    let plan = save_plan(&song, ids).map_err(|e| anyhow!(e))?;
    let base = folder_name(name);
    let folder = (1..).map(|k| root.join(if k == 1 { base.clone() } else { format!("{base} {k}") })).find(|p| !p.exists()).expect("a free name");
    for sub in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(folder.join(sub))?; }
    let made = (|| -> Result<Saved> {
        let doc = LoroDoc::new();
        genesis(&doc, name)?;
        // The new project takes the song's time from this one: tempo, signature and their changes, rate, start timecode.
        let (from, to) = (src.ed.doc.get_map("meta"), doc.get_map("meta"));
        for k in ["bpm", "sig", "rate", "startTc"] {
            if let Some(loro::ValueOrContainer::Value(v)) = from.get(k) { to.insert(k, v)?; }
        }
        for root_map in ["tempo", "sigs"] {
            let (from, to) = (src.ed.doc.get_map(root_map), doc.get_map(root_map));
            for k in from.keys() { if let Some(loro::ValueOrContainer::Value(v)) = from.get(&k) { to.insert(&k, v)?; } }
        }
        doc.commit();
        let mut ed = Editor::new(doc, None, &src.ed.user, Env::real());
        for m in &song.markers { if range.is_none_or(|(s, e)| m.tick >= s && m.tick < e) { let id = ed.new_id(); ed.put_marker(&id, m.tick, &m.name); } }
        let Copied { tracks, lost_sends, .. } = ed.copy_tracks_from(&src.ed, &CopyOpts { ids: plan.tracks.clone(), range, groups: true, ..Default::default() });
        let need = needs(&song, &plan.tracks);
        let plugins: BTreeMap<String, Vec<u8>> = need.states.iter().filter_map(|h| src.plugin_states().get(h).map(|b| (h.clone(), b.clone()))).collect();
        let file = folder.join(format!("{}.togeda", folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
        let at = ed.now();
        ed.save(&file, Some(&project::util::uuid_v4()), name, at, plugins, vec![])?;
        Ok(Saved { file, folder: folder.clone(), tracks: tracks.len(), missing: 0, lost_sends, dirs: audio_dirs(&src.path), blobs: need.blobs })
    })();
    if made.is_err() { let _ = std::fs::remove_dir_all(&folder); }
    made
}

/// Save as New Project in one go: the project and its audio.
pub fn save_as_new(src: &EditDoc, ids: &[String], range: Option<(f64, f64)>, name: &str, root: &Path) -> Result<Saved> {
    let mut saved = save_song(src, ids, range, name, root)?;
    match copy_files(&saved.dirs, &saved.blobs, &saved.folder) {
        Ok((_, missing)) => saved.missing = missing,
        Err(e) => { let _ = std::fs::remove_dir_all(&saved.folder); return Err(e); }
    }
    Ok(saved)
}

/// The line after Save as New Project.
pub fn saved_line(name: &str, s: &Saved) -> String {
    let mut out = format!("Made “{name}” from {} in {}.", plural(s.tracks, "track"), s.folder.display());
    if s.missing > 0 { out += &format!(" {} ready in this project yet.", if s.missing == 1 { "1 audio file isn't".to_string() } else { format!("{} audio files aren't", s.missing) }); }
    out + " Open it with File › Open…."
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::edit::auto::AutoPut;
    use project::edit::NewFx;

    fn open(dir: &Path, name: &str) -> EditDoc {
        let f = crate::fixture::make_project(dir, name).unwrap().togeda;
        EditDoc::open(&f, "t").unwrap()
    }
    fn id_of(song: &Song, name: &str) -> String { song.tracks.iter().find(|t| t.name == name).unwrap().id.clone() }

    #[test]
    fn rows_say_what_a_track_holds() {
        let dir = tempfile::tempdir().unwrap();
        let a = open(dir.path(), "A");
        let r = rows(&a.song());
        assert_eq!(r.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Chords", "Pad", "Bass", "Lead"]);
        assert_eq!(r[0].info, "2 clips");
        assert_eq!(r[1].info, "1 clip");
    }

    #[test]
    fn imports_beside_the_ones_with_the_same_name_in_one_undo_step() {
        let dir = tempfile::tempdir().unwrap();
        let (a, mut b) = (open(dir.path(), "A"), open(dir.path(), "B"));
        let src = Source::open(&a.path).unwrap();
        let (sa, before) = (src.song(), b.song());
        let ids = vec![id_of(&sa, "Bass"), id_of(&sa, "Lead")];
        let got = import(&mut b, &src, &ids, Place::Time, 0.0, Some(&id_of(&before, "Chords"))).unwrap();
        assert_eq!(got.tracks.len(), 2);
        let after = b.song();
        let names: Vec<&str> = after.tracks.iter().map(|t| t.name.as_str()).collect();
        // Right after the selected track, named like the others with a number.
        assert_eq!(names, ["Chords", "Bass 2", "Lead 2", "Pad", "Bass", "Lead"]);
        let bass2 = id_of(&after, "Bass 2");
        let starts: Vec<f64> = after.clips.iter().filter(|c| c.span.t == bass2).map(|c| c.span.s).collect();
        let want: Vec<f64> = sa.clips.iter().filter(|c| c.span.t == ids[0]).map(|c| c.span.s).collect();
        assert_eq!(starts, want, "At Their Time");
        assert!(after.clips.iter().any(|c| c.span.t == id_of(&after, "Lead 2") && c.notes.as_ref().is_some_and(|n| n.len() == 8)), "MIDI notes come too");
        assert!(done_line("A", &got).contains("Imported 2 tracks from “A”."));
        // One step takes them all away.
        assert_eq!(b.undo().as_deref(), Some("Import Tracks"));
        assert_eq!(b.song().tracks.len(), before.tracks.len());
    }

    #[test]
    fn at_the_insert_line_puts_the_first_clip_there() {
        let dir = tempfile::tempdir().unwrap();
        let (a, mut b) = (open(dir.path(), "A"), open(dir.path(), "B"));
        let src = Source::open(&a.path).unwrap();
        let ids = vec![id_of(&src.song(), "Bass")];
        let at = 960.0 * 10.0;
        import(&mut b, &src, &ids, Place::Insert, at, None).unwrap();
        let s = b.song();
        let id = id_of(&s, "Bass 2");
        let starts: Vec<f64> = s.clips.iter().filter(|c| c.span.t == id).map(|c| c.span.s).collect();
        // Bass 1 starts at beat 4, Bass 2 at 20: 16 beats later.
        assert_eq!(starts, vec![at, at + 960.0 * 16.0]);
    }

    #[test]
    fn a_new_project_holds_the_tracks_their_audio_and_the_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = open(dir.path(), "A");
        // (The fixture keeps no files list; a real project has one entry per sound.)
        let hash = a.song().clips.iter().find(|c| c.name == "Pad").and_then(|c| c.blob.clone()).unwrap();
        a.ed.tx("Files", |e| e.add_file(&hash, "Chords", 768000.0, None, true));
        let root = dir.path().join("Projects");
        std::fs::create_dir_all(&root).unwrap();
        let ids = vec![id_of(&a.song(), "Pad")];
        let got = save_as_new(&a, &ids, None, "Pad Only", &root).unwrap();
        assert_eq!((got.tracks, got.missing), (1, 0));
        assert!(got.folder.join("Audio Files/Chords.wav").exists(), "the audio went with it");
        let n = EditDoc::open(&got.file, "t").unwrap();
        let s = n.song();
        assert_eq!(s.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Pad"]);
        assert_eq!((s.bpm, s.rate), (a.song().bpm, a.song().rate));
        assert_eq!(s.clips.len(), 1);
        assert!(s.files.iter().any(|f| !f.deleted && Some(&f.hash) == s.clips[0].blob.as_ref()));
        // The same name again gets a number.
        assert!(save_as_new(&a, &ids, None, "Pad Only", &root).unwrap().folder.ends_with("Pad Only 2"));
        // Importing from it into a project without that audio brings the file.
        let mut c = open(&dir.path().join("C"), "C");
        std::fs::remove_file(dir.path().join("C/C/Audio Files/Chords.wav")).unwrap();
        let src = Source::open(&got.file).unwrap();
        let ids = vec![src.rows()[0].id.clone()];
        let im = import(&mut c, &src, &ids, Place::Time, 0.0, None).unwrap();
        assert_eq!((im.kept.len(), im.missing), (1, 0));
        assert!(dir.path().join("C/C/Audio Files/Chords.wav").exists());
    }

    #[test]
    fn a_range_cuts_the_clips_and_keeps_the_markers_inside() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = open(dir.path(), "A");
        a.ed.tx("Mark", |e| { e.add_marker(960.0 * 4.0, "In"); e.add_marker(960.0 * 40.0, "Out"); });
        let root = dir.path().join("P");
        std::fs::create_dir_all(&root).unwrap();
        let ids = vec![id_of(&a.song(), "Chords")];
        let got = save_as_new(&a, &ids, Some((960.0 * 4.0, 960.0 * 12.0)), "Bars", &root).unwrap();
        let s = EditDoc::open(&got.file, "t").unwrap().song();
        assert_eq!(s.clips.len(), 1);
        assert_eq!((s.clips[0].span.s, s.clips[0].span.o, s.clips[0].span.n), (960.0 * 4.0, 4.0 * 24000.0, 8.0 * 24000.0));
        assert_eq!(s.markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["In"]);
    }

    #[test]
    fn plug_ins_automation_and_sends_come_along() {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, mut b) = (open(dir.path(), "A"), open(dir.path(), "B"));
        let chords = id_of(&a.song(), "Chords");
        let fx = NewFx { key: "k1".into(), plugin: "AU:aufx:dely:appl".into(), name: "AUDelay".into(), vendor: "Apple".into(), format: "AU".into(), inst: false };
        let ret = a.ed.tx("Setup", |e| {
            e.add_fx(&chords, &fx, true);
            e.edit_auto(&chords, "vol", &[], &[AutoPut { id: None, tick: 0.0, v: -6.0, sub: None }, AutoPut { id: None, tick: 960.0 * 8.0, v: 0.0, sub: None }]);
            let r = e.add_return("Reverb").unwrap();
            e.set_send(&chords, &r, -9.0, false);
            r
        });
        let _ = ret;
        let src = Source::open(&{ a.save().unwrap(); a.path.clone() }).unwrap();
        // B has no return: one is copied; its Chords 2 sends to it.
        let got = import(&mut b, &src, &[chords.clone()], Place::Time, 0.0, None).unwrap();
        assert_eq!(got.lost_sends, 0);
        let s = b.song();
        let t = s.tracks.iter().find(|t| t.name == "Chords 2").unwrap();
        assert_eq!(t.fx.len(), 1);
        assert_ne!(t.fx[0].key, "k1", "fresh ids");
        assert_eq!(s.returns.len(), 1);
        assert_eq!(s.returns[0].name, "Reverb");
        assert_eq!(t.sends.get(&s.returns[0].id).map(|x| x.0), Some(-9.0));
        let lane = s.auto_lanes.iter().find(|l| l.node == t.id && l.target == "vol").unwrap();
        assert_eq!(lane.pts.iter().map(|p| p.v).collect::<Vec<_>>(), vec![-6.0, 0.0]);
        // A second import finds the return by name; it makes no second one.
        import(&mut b, &src, &[chords], Place::Time, 0.0, None).unwrap();
        assert_eq!(b.song().returns.len(), 1);
    }

    #[test]
    fn sends_with_no_room_are_counted_and_this_project_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, mut b) = (open(dir.path(), "A"), open(dir.path(), "B"));
        let chords = id_of(&a.song(), "Chords");
        a.ed.tx("Setup", |e| { let r = e.add_return("Reverb").unwrap(); e.set_send(&chords, &r, -9.0, false); });
        b.ed.tx("Setup", |e| { for n in ["W", "X", "Y", "Z"] { e.add_return(n); } });
        a.save().unwrap();
        let src = Source::open(&a.path).unwrap();
        let got = import(&mut b, &src, &[chords.clone()], Place::Time, 0.0, None).unwrap();
        assert_eq!((got.lost_sends, b.song().returns.len()), (1, 4));
        assert!(done_line("A", &got).contains("A send had no return to go to (4 at most)."));
        let mut again = EditDoc::open(&a.path, "t").unwrap();
        assert!(import(&mut again, &src, &[chords], Place::Time, 0.0, None).unwrap_err().to_string().contains("That's this project"));
    }

    #[test]
    fn the_save_line_names_the_tracks_and_returns() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = open(dir.path(), "A");
        let (chords, pad) = (id_of(&a.song(), "Chords"), id_of(&a.song(), "Pad"));
        a.ed.tx("Setup", |e| { let r = e.add_return("Reverb").unwrap(); e.set_send(&pad, &r, -9.0, false); });
        let s = a.song();
        assert_eq!(save_plan(&s, &[chords.clone(), pad.clone()]).unwrap().summary, "Chords and Pad, with Return A they send to.");
        assert_eq!(save_plan(&s, &[chords]).unwrap().summary, "Chords.");
        assert_eq!(save_plan(&s, &[]).unwrap_err(), "Pick audio tracks to make a project from.");
        assert_eq!(folder_name(" a/b: c "), "a-b- c");
    }

    #[test]
    fn bring_back_tracks_from_a_version_in_one_undo_step() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = open(dir.path(), "A");
        crate::versions::save_named(&mut a, "Mix 3").unwrap();
        let vid = a.versions.last().unwrap().id.clone();
        let (bass, lead) = (id_of(&a.song(), "Bass"), id_of(&a.song(), "Lead"));
        let n0 = a.song().tracks.len();
        let bass_clips = a.song().clips.iter().filter(|c| c.span.t == bass).count();
        a.ed.tx("Delete Track", |e| e.delete_track(&bass));
        let src = Source::from_version(&a, &vid).unwrap();
        assert_eq!(src.name, "Mix 3");
        // The track deleted since comes ticked; one that is still here is offered too.
        assert_eq!(src.gone_since(), vec![bass.clone()]);
        assert_eq!(src.rows().len(), n0);
        let folder = a.path.parent().unwrap().to_path_buf();
        let p = plan(&src, &a.path, &[bass.clone(), lead.clone()], Place::Time, 0.0).unwrap();
        let (kept, missing) = copy_files(&src.dirs(), &p.need.blobs, &folder).unwrap();
        assert_eq!(missing, 0, "the sounds are in this folder already");
        let got = place(&mut a, &src, &p, None, kept, missing);
        assert_eq!(got.tracks.len(), 2);
        let s = a.song();
        let names: Vec<&str> = s.tracks.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"Bass"), "a deleted track comes back under its own name: {names:?}");
        assert!(names.contains(&"Lead (Mix 3)"), "a track still here comes back beside it: {names:?}");
        let b = id_of(&s, "Bass");
        assert_eq!(s.clips.iter().filter(|c| c.span.t == b).count(), bass_clips);
        assert_eq!(back_line("Mix 3", &got), "Brought back 2 tracks from “Mix 3”. Cmd+Z takes them away.");
        assert_eq!(a.undo().as_deref(), Some("Bring Back Tracks"));
        assert_eq!(a.song().tracks.len(), n0 - 1);
    }
}
