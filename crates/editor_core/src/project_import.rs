//! File › Import Audio… given an .aaf or a .dawproject (web main.tsx `importProjectFile`, "Audio, DAWproject or AAF…"):
//! its tracks join the open project as one Undo step ("Import AAF", "Import DAWproject"), not a new project. The file is
//! read the way opening it does (`aaf::import_new`, `dawproject::import_new`) into a scratch folder, and its tracks are
//! copied in with `Editor::copy_tracks_from`, as Import Tracks… does. As the web's apply.ts: an empty project takes a
//! DAWproject's whole tempo map (its empty starter tracks make way); one with clips keeps its own, and the audio lands at
//! the seconds it was heard. An AAF never changes the tempo and lines up with the picture by timecode. Markers come
//! too; a DAWproject's groups, Main and Session View scenes as well (`place`). The scratch folder goes when the import is done.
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
    let mut need = tc::needs(song, &ids);
    // Session View clips on those tracks come too (DAWproject scenes).
    for c in song.session.clips.iter().filter(|c| ids.contains(&c.track)) {
        if let Some(b) = &c.blob { if !need.blobs.contains(b) { need.blobs.push(b.clone()); } }
    }
    tc::Plan { need, ids, shift: 0.0 }
}

/// What the import did, for the line after it.
pub struct Done {
    pub got: Imported, pub markers: usize, pub took_tempo: bool,
    /// Main's plug-ins and automation lanes, Session View scenes and their clips that came (a DAWproject's).
    pub main_fx: usize, pub main_lanes: usize, pub scenes: usize, pub slot_clips: usize,
    /// Where an AAF's sequence went (its start timecode against the picture's).
    pub notes: Vec<String>,
    /// Audio files the app couldn't read (their clips are in, silent): named in the line so nobody thinks it's whole.
    pub unread: Vec<String>,
}

/// An AAF's start timecode (the scratch project's Start Timecode: frames, fps, drop frame) as text and seconds.
fn start_tc(song: &project::types::Song) -> Option<(String, f64)> {
    let a = song.picture.start_tc.as_ref()?.as_array()?;
    let (frames, fps, df) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(|d| d.as_bool()).unwrap_or(false));
    (fps > 0.0).then(|| (crate::panels::timecode::frames_to_tc(frames, crate::panels::timecode::Rate { fps, df }), frames / fps))
}
/// Seconds of the song where the picture's first frame's timecode plays (Some only with a picture that has one):
/// (seconds, the first frame's timecode in seconds).
fn picture_tc(song: &project::types::Song) -> Option<(f64, f64)> {
    let v = song.picture.video.as_ref()?;
    let fps = song.picture.rate.as_ref().and_then(|r| r.get(0)).and_then(|f| f.as_f64()).filter(|f| *f > 0.0)?;
    Some((song.picture.at, v.get("tc").and_then(|t| t.as_f64()).unwrap_or(0.0) / fps))
}

/// Writes the file's tracks into `dest` as one Undo step (the audio is in its folder by now: `kept`, `missing`).
/// As the web's apply.ts: an empty project takes a DAWproject's whole tempo map (steps, ramps, signature changes); a
/// project with clips keeps its own and the audio keeps its seconds. An AAF carries no tempo, so the project always
/// keeps its own; with a picture, the sequence lines up with it by timecode (aaf/apply.ts). A DAWproject's groups,
/// Main (volume, plug-ins after this Main's own, lanes) and Session View scenes come too.
pub fn place(dest: &mut EditDoc, inc: &mut Incoming, plan: &tc::Plan, after: Option<&str>, kept: Vec<PathBuf>, missing: usize) -> Done {
    let here = dest.song();
    let aaf = inc.kind == Kind::Aaf;
    let mut notes = vec![];
    // An AAF with a picture here: everything moves so the sequence's start plays at its timecode on the picture.
    if aaf {
        let there = inc.src.song();
        match (start_tc(&there), picture_tc(&here)) {
            (Some((tc, secs)), Some((at, first))) => {
                let shift = at + secs - first;
                if shift >= 0.0 {
                    let ticks = project::edit::map_of(&there).tick_at(shift * there.rate.max(1.0));
                    inc.src.ed.insert_time(0.0, ticks);
                    notes.push(format!("The sequence starts at {tc}, so its clips line up with the picture by timecode."));
                } else {
                    notes.push(format!("The sequence starts at {tc}, before the picture's first frame, so it plays from the project's start."));
                }
            }
            (Some((tc, _)), None) => notes.push(format!("The sequence starts at {tc}; with no picture in the project it plays from the project's start.")),
            _ => {}
        }
    }
    let there = inc.src.song();
    let empty = here.clips.iter().all(|c| c.blob.is_none() && c.notes.is_none());
    let take_tempo = empty && !aaf;
    // Keeping this project's tempo: the source's tracks go as Time tracks (they keep their time when the maps differ),
    // then back to Bars here.
    if !take_tempo { inc.src.ed.set_timebase(&plan.ids, "time"); }
    let (sm, dm) = (project::edit::map_of(&there).clone(), project::edit::map_of(&here).clone());
    let heard = |t: f64| if take_tempo { t } else { heard_at(&sm, there.rate, &dm, here.rate, t) };
    let starters: Vec<String> = if empty {
        here.tracks.iter().filter(|t| holds_clips(Some(t)) && !here.clips.iter().any(|c| c.span.t == t.id)).map(|t| t.id.clone()).collect()
    } else { vec![] };
    let opts = CopyOpts { ids: plan.ids.clone(), after: after.filter(|a| !starters.iter().any(|s| s == a)).map(str::to_string), groups: true, ..Default::default() };
    let src = &inc.src;
    let markers: Vec<(f64, String)> = there.markers.iter().map(|m| (heard(m.tick).round().max(0.0), m.name.clone())).collect();
    let (copied, (main_fx, main_lanes), (scenes, slot_clips)) = dest.ed.tx(inc.kind.step(), |e| {
        if take_tempo {
            // The whole map: the first tempo, its steps and ramps, the signature and its changes.
            e.set_tempo(sm.bpm0, 0.0);
            let pts: Vec<project::edit::TempoPut> = sm.points.iter().map(|p| project::edit::TempoPut { id: None, tick: Some(p.tick), bpm: Some(p.bpm), ramp: Some(p.ramp) }).collect();
            if !pts.is_empty() { let _ = e.edit_tempo(&pts, &[]); }
            e.set_sig(sm.sig0.0, sm.sig0.1);
            let sigs: Vec<(Option<String>, f64, f64, u32)> = sm.sigs.iter().map(|s| (None, s.bar, s.n as f64, s.d)).collect();
            if !sigs.is_empty() { e.edit_sigs(&sigs, &[]); }
        }
        let c = e.copy_tracks_from(&src.ed, &opts);
        if !take_tempo { e.set_timebase(&c.tracks, "bars"); }
        for id in &starters { e.delete_track(id); }
        for (tick, name) in &markers { e.add_marker(*tick, name); }
        let main = if aaf { (0, 0) } else { e.copy_main_from(&src.ed, &heard) };
        let scenes = if aaf { (0, 0) } else { e.copy_scenes_from(&src.ed, &c.track_map) };
        (c, main, scenes)
    });
    dest.dirty = true;
    Done { got: Imported { tracks: copied.tracks, lost_sends: copied.lost_sends, missing, kept }, markers: markers.len(), took_tempo: take_tempo,
        main_fx, main_lanes, scenes, slot_clips, notes, unread: vec![] }
}

/// The line after it (web "Imported Reel 1.aaf" with its report): what came, then what was left out.
pub fn done_line(inc: &Incoming, d: &Done) -> String {
    let n = |k: usize, w: &str| format!("{k} {w}{}", if k == 1 { "" } else { "s" });
    let mut came = vec![n(d.got.tracks.len(), "track")];
    if d.markers > 0 { came.push(n(d.markers, "marker")); }
    if d.scenes > 0 { came.push(format!("{} with {}", n(d.scenes, "scene"), n(d.slot_clips, "Session View clip"))); }
    if d.main_fx > 0 { came.push(format!("{} on Main", n(d.main_fx, "plug-in"))); }
    if d.main_lanes > 0 { came.push(format!("{} on Main", n(d.main_lanes, "automation lane"))); }
    let mut s = format!("Imported {}: {}.", inc.file, came.join(", "));
    if !d.took_tempo && inc.kind == Kind::Dawproject { s += " The project keeps its tempo; the audio plays at the times it was heard."; }
    for note in &d.notes { s += &format!(" {note}"); }
    let mut left = inc.skipped.clone();
    if d.got.missing > 0 { left.push(n(d.got.missing, "audio file")); }
    if d.got.lost_sends > 0 { left.push(format!("{} (this project has no room for another return)", n(d.got.lost_sends, "send"))); }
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
        assert!(done_line(&inc, &done).starts_with("Imported Reel 1.aaf: 3 tracks, 2 markers. The sequence starts at 10:00:00:00; with no picture in the project it plays from the project's start."), "{}", done_line(&inc, &done));
        assert!(!done_line(&inc, &done).contains("tempo"), "an AAF has no tempo to keep or take");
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

    fn empty_project(dir: &Path, name: &str) -> EditDoc {
        let root = dir.join("P");
        std::fs::create_dir_all(&root).unwrap();
        let file = crate::projects::create(&root, Some(name)).unwrap();
        EditDoc::open(&file, "t").unwrap()
    }

    #[test]
    fn an_aaf_never_changes_the_tempo_and_lines_up_with_the_picture_by_timecode() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("Reel 1.aaf");
        std::fs::write(&f, REEL).unwrap();
        // An empty project at 90 BPM in 3/4 keeps it (the AAF's scratch project is at 120).
        let mut d = empty_project(dir.path(), "Empty");
        d.ed.tx("t", |e| { e.set_tempo(90.0, 0.0); e.set_sig(3, 4); });
        let (_inc, done) = run(&mut d, &f);
        let s = d.song();
        assert!(!done.took_tempo);
        assert_eq!((s.bpm, s.sig), (90.0, (3, 4)));
        // A picture whose first frame is 09:59:56:00 at 25 fps, playing from 2 s: the sequence (10:00:00:00) starts
        // 4 s into the picture, so 6 s into the song; Dialog's first clip is 1 s in.
        let mut d = empty_project(dir.path(), "Pictured");
        d.ed.tx("v", |e| {
            e.set_video(Some(&serde_json::json!({"id": "v", "name": "Reel.mov", "size": 1, "dur": 60.0, "w": 1920, "h": 1080, "tc": 900000 - 100, "by": "t"})), Some((25.0, false)));
            e.set_video_at(2.0);
        });
        let (inc, done) = run(&mut d, &f);
        assert!(done_line(&inc, &done).contains("The sequence starts at 10:00:00:00, so its clips line up with the picture by timecode."), "{}", done_line(&inc, &done));
        let s = d.song();
        let dialog = s.tracks.iter().find(|t| t.name == "Dialog").unwrap();
        let first = s.clips.iter().filter(|c| c.span.t == dialog.id).map(|c| c.span.s).fold(f64::INFINITY, f64::min);
        let map = project::edit::map_of(&s);
        assert!((first - map.tick_at(7.0 * s.rate)).abs() < 1.0, "{first} vs {}", map.tick_at(7.0 * s.rate));
    }

    #[test]
    fn a_dawproject_brings_its_tempo_map_groups_main_and_scenes() {
        let dir = tempfile::tempdir().unwrap();
        let mut d = empty_project(dir.path(), "Empty");
        let xml = r##"<?xml version="1.0"?>
<Project version="1.0"><Application name="Bitwig Studio" version="5"/>
<Transport><Tempo unit="bpm" value="100"/><TimeSignature numerator="4" denominator="4"/></Transport>
<Structure>
<Track contentType="audio" id="g1" name="Band"><Channel role="submix" id="gc"/>
<Track contentType="audio" id="t1" name="Drums"><Channel role="regular" destination="gc"/></Track></Track>
<Track contentType="audio" id="m" name="Master"><Channel role="master" id="mc" volume="0.5"/></Track>
</Structure>
<Arrangement>
<TempoAutomation unit="bpm"><RealPoint time="0" value="100" interpolation="hold"/><RealPoint time="8" value="140" interpolation="hold"/></TempoAutomation>
<Lanes timeUnit="beats"><Lanes track="t1"><Clips><Clip time="0" duration="4" name="Beat"><Audio><File path="audio/beat.wav"/></Audio></Clip></Clips></Lanes></Lanes></Arrangement>
<Scenes><Scene id="s1" name="Verse"><Lanes><ClipSlot track="t1"><Clip time="0" duration="4" name="Loop"><Audio><File path="audio/beat.wav"/></Audio></Clip></ClipSlot></Lanes></Scene></Scenes>
</Project>"##;
        let f = dir.path().join("Band.dawproject");
        write_dawproject(&f, xml);
        let (inc, done) = run(&mut d, &f);
        let s = d.song();
        let line = done_line(&inc, &done);
        assert!(done.took_tempo);
        let map = project::edit::map_of(&s);
        assert_eq!(map.bpm0, 100.0);
        assert!(map.points.iter().any(|p| (p.bpm - 140.0).abs() < 1e-6), "the tempo change came: {:?} ({line})", map.points);
        let drums = s.tracks.iter().find(|t| t.name == "Drums").unwrap();
        let band = s.tracks.iter().find(|t| t.name == "Band");
        assert!(band.is_some_and(|b| b.group) && drums.parent.as_deref() == band.map(|b| b.id.as_str()), "the group came, holding Drums ({line})");
        assert!(!s.session.scenes.is_empty() && s.session.clips.iter().any(|c| c.track == drums.id), "the scene and its clip came ({line})");
        assert!(line.contains("scene"), "{line}");
    }

    fn write_dawproject(f: &Path, xml: &str) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(f).unwrap());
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
