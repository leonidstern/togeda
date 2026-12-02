//! File › Import Audio… given an .aaf or a .dawproject (web main.tsx `importProjectFile`, "Audio, DAWproject or AAF…"):
//! its tracks join the open project as one Undo step ("Import AAF", "Import DAWproject"), not a new project. The file is
//! read the way opening it does (`aaf::import_new`, `dawproject::import_new`) into a scratch folder, and its tracks are
//! copied in with `Editor::copy_tracks_from`, as Import Tracks… does. As the web's apply.ts: an empty project takes the
//! file's tempo and signature (its empty starter tracks make way); one with clips keeps its own, and the audio lands at
//! the seconds it was heard. Markers come too. The scratch folder goes when the import is done.
use crate::edit::EditDoc;
use crate::trackcopy::{self as tc, Imported, Source};
use anyhow::{anyhow, Result};
use project::edit::holds_clips;
use project::edit::trackcopy::CopyOpts;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Aaf, Dawproject }

impl Kind {
    pub fn of(p: &Path) -> Option<Kind> {
        let ext = p.extension()?.to_string_lossy().to_ascii_lowercase();
        match ext.as_str() { "aaf" => Some(Kind::Aaf), "dawproject" => Some(Kind::Dawproject), _ => None }
    }
    /// The Undo step's name.
    pub fn step(self) -> &'static str { match self { Kind::Aaf => "Import AAF", Kind::Dawproject => "Import DAWproject" } }
}

/// A folder of its own under the system's temporary folder, removed when this goes.
struct Scratch(PathBuf);
impl Drop for Scratch { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

/// The file read into a project of its own, ready to copy from.
pub struct Incoming {
    pub kind: Kind,
    /// The file's name ("Reel 1.aaf").
    pub file: String,
    pub src: Source,
    /// What the read left out, as opening the file says it.
    pub skipped: Vec<String>,
    _scratch: Scratch,
}

/// The file read into a scratch project, not opened yet: everything here can cross threads, so the slow part (parsing,
/// writing its audio, planning and copying the audio into the project) runs off the window's thread, and only
/// `open` (reading the small scratch project) runs on it.
pub struct Prepared {
    pub kind: Kind,
    pub file: String,
    made: PathBuf,
    pub skipped: Vec<String>,
    scratch: Scratch,
}

/// Reads `file` into a scratch project (slow: it reads and writes audio; off the window's thread).
pub fn prepare(file: &Path) -> Result<Prepared> {
    let kind = Kind::of(file).ok_or_else(|| anyhow!("That isn't an AAF or DAWproject file."))?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let scratch = Scratch(std::env::temp_dir().join(format!("togeda-import-{}-{nanos}", std::process::id())));
    std::fs::create_dir_all(&scratch.0)?;
    let (made, skipped) = match kind {
        Kind::Aaf => { let r = crate::aaf::import_new(file, &scratch.0)?; (r.file, r.skipped) }
        Kind::Dawproject => { let r = crate::dawproject::import_new(file, &scratch.0)?; (r.file, r.skipped) }
    };
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    Ok(Prepared { kind, file: name, made, skipped, scratch })
}

impl Prepared {
    /// What `Incoming::plan` will say, read here so the audio can be copied before the window opens the project.
    pub fn plan(&self) -> Result<(tc::Plan, Vec<PathBuf>)> {
        let src = Source::open(&self.made)?;
        Ok((plan_of(&src.song()), src.dirs()))
    }
    /// Opens the scratch project to copy from.
    pub fn open(self) -> Result<Incoming> {
        let src = Source::open(&self.made)?;
        Ok(Incoming { kind: self.kind, file: self.file, src, skipped: self.skipped, _scratch: self.scratch })
    }
}

/// Reads `file` and opens it (both steps on one thread: tests and callers that don't mind waiting).
pub fn read(file: &Path) -> Result<Incoming> { prepare(file)?.open() }

impl Incoming {
    /// Every track that holds clips, and the audio files they need (copied into the project with `tc::copy_files`).
    pub fn plan(&self) -> tc::Plan { plan_of(&self.src.song()) }
    pub fn dirs(&self) -> Vec<PathBuf> { self.src.dirs() }
}

/// The tick here that is heard at the same second as `tick` there (each map counts frames at its own project's rate).
fn heard_at(there: &project::tempo::TempoMap, there_rate: f64, here: &project::tempo::TempoMap, here_rate: f64, tick: f64) -> f64 {
    let secs = there.frame_at(tick) / there_rate.max(1.0);
    here.tick_at(secs * here_rate)
}

fn plan_of(song: &project::types::Song) -> tc::Plan {
    let ids: Vec<String> = song.tracks.iter().filter(|t| holds_clips(Some(t))).map(|t| t.id.clone()).collect();
    tc::Plan { need: tc::needs(song, &ids), ids, shift: 0.0 }
}

/// What the import did, for the line after it.
pub struct Done {
    pub got: Imported, pub markers: usize, pub took_tempo: bool,
    /// Audio files the app couldn't read (their clips are in, silent): named in the line so nobody thinks it's whole.
    pub unread: Vec<String>,
}

/// Writes the file's tracks into `dest` as one Undo step (the audio is in its folder by now: `kept`, `missing`).
pub fn place(dest: &mut EditDoc, inc: &mut Incoming, plan: &tc::Plan, after: Option<&str>, kept: Vec<PathBuf>, missing: usize) -> Done {
    let here = dest.song();
    let there = inc.src.song();
    // An empty project takes the file's tempo; one with clips keeps its own and the audio keeps its seconds: the
    // source's tracks go as Time tracks (they keep their time when the maps differ), then back to Bars here.
    let empty = here.clips.iter().all(|c| c.blob.is_none() && c.notes.is_none());
    if !empty { inc.src.ed.set_timebase(&plan.ids, "time"); }
    let (sm, dm) = (project::edit::map_of(&there).clone(), project::edit::map_of(&here).clone());
    let starters: Vec<String> = if empty {
        here.tracks.iter().filter(|t| holds_clips(Some(t)) && !here.clips.iter().any(|c| c.span.t == t.id)).map(|t| t.id.clone()).collect()
    } else { vec![] };
    let opts = CopyOpts { ids: plan.ids.clone(), after: after.filter(|a| !starters.iter().any(|s| s == a)).map(str::to_string), ..Default::default() };
    let src = &inc.src;
    let markers: Vec<(f64, String)> = there.markers.iter().map(|m| ((if empty { m.tick } else { heard_at(&sm, there.rate, &dm, here.rate, m.tick) }).round().max(0.0), m.name.clone())).collect();
    let copied = dest.ed.tx(inc.kind.step(), |e| {
        if empty {
            e.set_tempo(there.bpm, 0.0);
            e.set_sig(there.sig.0, there.sig.1);
        }
        let c = e.copy_tracks_from(&src.ed, &opts);
        if !empty { e.set_timebase(&c.tracks, "bars"); }
        for id in &starters { e.delete_track(id); }
        for (tick, name) in &markers { e.add_marker(*tick, name); }
        c
    });
    dest.dirty = true;
    Done { got: Imported { tracks: copied.tracks, lost_sends: copied.lost_sends, missing, kept }, markers: markers.len(), took_tempo: empty, unread: vec![] }
}

/// The line after it (web "Imported Reel 1.aaf" with its report): what came, then what was left out.
pub fn done_line(inc: &Incoming, d: &Done) -> String {
    let n = |k: usize, w: &str| format!("{k} {w}{}", if k == 1 { "" } else { "s" });
    let mut s = format!("Imported {}: {}{}.", inc.file, n(d.got.tracks.len(), "track"), if d.markers > 0 { format!(", {}", n(d.markers, "marker")) } else { String::new() });
    if !d.took_tempo { s += " The project keeps its tempo; the audio plays at the times it was heard."; }
    let mut left = inc.skipped.clone();
    if d.got.missing > 0 { left.push(n(d.got.missing, "audio file")); }
    if !left.is_empty() { s += &format!(" Left out: {}.", left.join("; ")); }
    if !d.unread.is_empty() {
        s += &format!(" The app couldn't read {}: {}; {} silent.", n(d.unread.len(), "audio file"), d.unread.join(", "), if d.unread.len() == 1 { "its clips play" } else { "their clips play" });
    }
    s + " Cmd+Z takes it away."
}

/// The line when the file can't be read (web: ZIP, XML and compound file details mean nothing to a musician).
pub fn fail_line(file: &Path, e: &anyhow::Error) -> String {
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let why = e.to_string();
    let why = match Kind::of(file) {
        Some(Kind::Aaf) if ["compound", "sector", "stream", "cut short", "root", "not an AAF"].iter().any(|w| why.to_lowercase().contains(&w.to_lowercase())) => "the file is damaged or isn't an AAF file. Export it again from your editor.".to_string(),
        Some(Kind::Dawproject) if ["zip", "xml", "archive"].iter().any(|w| why.to_lowercase().contains(w)) => "the file is damaged or isn't a DAWproject file. Export it again from your DAW.".to_string(),
        _ => why,
    };
    format!("Couldn't import {name}: {why}")
}

#[cfg(test)]
mod tests {
    use super::*;
    const REEL: &[u8] = include_bytes!("../tests/fixtures/reel.aaf");

    fn dest() -> (tempfile::TempDir, EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Into").unwrap().togeda;
        (dir, EditDoc::open(&file, "t").unwrap())
    }

    #[test]
    fn a_marker_keeps_its_second_when_the_rates_differ() {
        use project::tempo::TempoMap;
        let (a, b) = (TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]), TempoMap::new(120.0, &[], 96000.0, (4, 4), &[]));
        let t = project::PPQ * 2.0; // 1 s at 120 BPM
        assert!((heard_at(&a, 48000.0, &b, 96000.0, t) - t).abs() < 1e-6);
        assert!((heard_at(&a, 48000.0, &a, 48000.0, t) - t).abs() < 1e-6);
        let slow = TempoMap::new(60.0, &[], 96000.0, (4, 4), &[]);
        assert!((heard_at(&a, 48000.0, &slow, 96000.0, t) - project::PPQ).abs() < 1e-6, "1 s is one beat at 60 BPM");
    }

    fn run(d: &mut EditDoc, f: &Path) -> (Incoming, Done) {
        let mut inc = read(f).unwrap();
        let plan = inc.plan();
        let folder = d.path.parent().unwrap().to_path_buf();
        let (kept, missing) = tc::copy_files(&inc.dirs(), &plan.need.blobs, &folder).unwrap();
        let done = place(d, &mut inc, &plan, None, kept, missing);
        (inc, done)
    }

    #[test]
    fn an_aaf_joins_the_open_project_as_one_undo_step_at_the_seconds_heard() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("Reel 1.aaf");
        std::fs::write(&f, REEL).unwrap();
        let (_d, mut d) = dest();
        let before = d.song();
        let tracks0 = before.tracks.len();
        assert!(before.clips.iter().any(|c| c.blob.is_some()), "the fixture has audio");
        let (inc, done) = run(&mut d, &f);
        let s = d.song();
        assert_eq!(done.got.tracks.len(), 3);
        assert_eq!(s.tracks.len(), tracks0 + 3, "the project's own tracks stay");
        assert_eq!(s.bpm, before.bpm, "the project keeps its tempo");
        assert!(done_line(&inc, &done).starts_with("Imported Reel 1.aaf: 3 tracks, 2 markers. The project keeps its tempo"), "{}", done_line(&inc, &done));
        // The AAF's Dialog clip is 1 s in: at the project's tempo, the tick one second is.
        let dialog = s.tracks.iter().find(|t| t.name == "Dialog").unwrap();
        assert_eq!(dialog.timebase, "bars", "back to Bars after the copy");
        let first = s.clips.iter().filter(|c| c.span.t == dialog.id).map(|c| c.span.s).fold(f64::INFINITY, f64::min);
        let map = project::edit::map_of(&s);
        assert!((first - map.tick_at(s.rate)).abs() < 1.0, "{first}");
        assert!(d.path.parent().unwrap().join("Audio Files/Dialog 01.wav").is_file(), "the audio is in this project's folder");
        // One step.
        assert_eq!(d.ed.undo_steps().0.last().unwrap().name, "Import AAF");
        d.ed.undo();
        assert_eq!(d.song().tracks.len(), tracks0);
        drop(inc);
    }

    #[test]
    fn an_empty_project_takes_the_files_tempo_and_its_starter_track_makes_way() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("P");
        std::fs::create_dir_all(&root).unwrap();
        let file = crate::projects::create(&root, Some("Empty")).unwrap();
        let mut d = EditDoc::open(&file, "t").unwrap();
        assert!(d.song().clips.is_empty());
        let xml = r##"<?xml version="1.0"?>
<Project version="1.0"><Application name="Bitwig Studio" version="5"/>
<Transport><Tempo unit="bpm" value="90"/><TimeSignature numerator="3" denominator="4"/></Transport>
<Structure><Track contentType="audio" id="t1" name="Drums"><Channel role="regular"/></Track></Structure>
<Arrangement><Lanes timeUnit="beats"><Lanes track="t1"><Clips><Clip time="4" duration="4" name="Beat"><Audio><File path="audio/beat.wav"/></Audio></Clip></Clips></Lanes></Lanes></Arrangement></Project>"##;
        let f = dir.path().join("Night.dawproject");
        {
            use std::io::Write;
            let mut z = zip::ZipWriter::new(std::fs::File::create(&f).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("project.xml", o).unwrap();
            z.write_all(xml.as_bytes()).unwrap();
            z.start_file("audio/beat.wav", o).unwrap();
            let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
            b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(48000u32.to_le_bytes());
            b.extend(96000u32.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
            b.extend(b"data"); b.extend((48000u32 * 8).to_le_bytes()); b.extend(vec![1u8; 48000 * 8]);
            z.write_all(&b).unwrap();
            z.finish().unwrap();
        }
        let (inc, done) = run(&mut d, &f);
        let s = d.song();
        assert!(done.took_tempo);
        assert_eq!((s.bpm, s.sig), (90.0, (3, 4)));
        assert_eq!(s.tracks.iter().filter(|t| holds_clips(Some(t))).map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Drums"]);
        assert_eq!(s.clips.iter().find(|c| c.name == "Beat").unwrap().span.s, 4.0 * 960.0);
        assert_eq!(d.ed.undo_steps().0.last().unwrap().name, "Import DAWproject");
        assert!(!done_line(&inc, &done).contains("keeps its tempo"));
        let unread = Done { unread: vec!["A.wav".into()], ..done };
        assert!(done_line(&inc, &unread).contains(" The app couldn't read 1 audio file: A.wav; its clips play silent. Cmd+Z"), "{}", done_line(&inc, &unread));
    }

    #[test]
    fn a_damaged_file_says_so_in_plain_words() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("x.dawproject");
        std::fs::write(&f, b"nope").unwrap();
        let e = read(&f).err().unwrap();
        assert!(fail_line(&f, &e).starts_with("Couldn't import x.dawproject: "), "{}", fail_line(&f, &e));
    }
}
