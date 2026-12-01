//! Open a .dawproject as a new local project (web arrange/dawproject/read.ts + apply.ts, import only: Leo 2026-11-08,
//! "let dawproject be extra on import only"). The file is a zip with `project.xml` and the audio inside; it becomes
//! `<root>/<name>/<name>.togeda` with its sounds in Audio Files. What comes: tempo and signature, audio tracks with
//! name, volume, pan and mute, their audio clips (where they play, how much of the file, the file's own start), the
//! arrangement's markers. What doesn't (the report says so): MIDI notes, plug-ins, automation, fades, Session View
//! clips, groups' routing and warping (a warped clip plays unwarped at its start). No window here.
use crate::{edit::EditDoc, import as imp, projects};
use anyhow::{anyhow, bail, Result};
use project::edit::NewClip;
use project::PPQ;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// What the import made.
#[derive(Clone, Debug, Default)]
pub struct Report { pub file: PathBuf, pub name: String, pub app: String, pub tracks: usize, pub clips: usize, pub markers: usize, pub skipped: Vec<String> }

impl Report {
    /// The status line: what came in, then what was left out.
    pub fn line(&self) -> String {
        let n = |k: usize, w: &str| format!("{k} {w}{}", if k == 1 { "" } else { "s" });
        let mut s = format!("Opened “{}” as a new project: {}, {}{}.", self.name, n(self.tracks, "track"), n(self.clips, "clip"), if self.markers > 0 { format!(", {}", n(self.markers, "marker")) } else { String::new() });
        if !self.skipped.is_empty() { s += &format!(" Left out: {}.", self.skipped.join("; ")); }
        s
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Unit { Beats, Seconds }
fn unit_of(n: roxmltree::Node, was: Unit) -> Unit {
    match n.attribute("timeUnit") { Some("seconds") => Unit::Seconds, Some("beats") => Unit::Beats, _ => was }
}
fn num(n: roxmltree::Node, a: &str) -> Option<f64> { n.attribute(a)?.trim().parse().ok().filter(|x: &f64| x.is_finite()) }
fn kid<'a, 'b>(n: roxmltree::Node<'a, 'b>, name: &str) -> Option<roxmltree::Node<'a, 'b>> { n.children().find(|c| c.is_element() && c.tag_name().name() == name) }

/// Linear gain, decibels or normalized: a fader in dB (−96 to +6).
fn db_of(e: roxmltree::Node) -> f64 {
    let v = num(e, "value").unwrap_or(1.0);
    let db = if e.attribute("unit") == Some("decibel") { v } else if v <= 0.0 { -96.0 } else { 20.0 * v.log10() };
    db.clamp(-96.0, 6.0)
}
/// Pan from its range (normalized 0..1 unless the element says another) to −1..1.
fn pan_of(e: roxmltree::Node) -> f64 {
    let v = num(e, "value").unwrap_or(0.5);
    let (mut lo, mut hi) = (num(e, "min"), num(e, "max"));
    match e.attribute("unit") { Some("normalized") | None if lo.is_none() => { lo = Some(0.0); hi = Some(1.0); } Some("percent") if lo.is_none() => { lo = Some(-100.0); hi = Some(100.0); } _ => {} }
    let (lo, hi) = (lo.unwrap_or(-1.0), hi.unwrap_or(1.0));
    if hi <= lo { return 0.0; }
    (((v - lo) / (hi - lo)) * 2.0 - 1.0).clamp(-1.0, 1.0)
}

/// One clip found in the arrangement, in seconds or beats as the file says.
struct Found { track: String, name: String, start: f64, len: Option<f64>, play_start: f64, unit: Unit, content_unit: Unit, file: String, warped: bool }

fn clips_in(n: roxmltree::Node, unit: Unit, track: Option<&str>, out: &mut Vec<Found>) {
    for c in n.children().filter(|c| c.is_element()) {
        let u = unit_of(c, unit);
        match c.tag_name().name() {
            "Lanes" => clips_in(c, u, c.attribute("track").or(track), out),
            "Clips" => clips_in(c, u, track, out),
            "Clip" => {
                if let Some(t) = track {
                    let audio = c.descendants().find(|d| d.is_element() && d.tag_name().name() == "Audio");
                    let file = audio.and_then(|a| a.descendants().find(|d| d.is_element() && d.tag_name().name() == "File")).and_then(|f| f.attribute("path"));
                    let warped = c.children().any(|k| k.is_element() && k.tag_name().name() == "Warps");
                    if let Some(file) = file {
                        let content = match c.attribute("contentTimeUnit") { Some("beats") => Unit::Beats, Some("seconds") => Unit::Seconds, _ => if warped { Unit::Seconds } else { u } };
                        out.push(Found { track: t.to_string(), name: c.attribute("name").unwrap_or("").to_string(), start: num(c, "time").unwrap_or(0.0), len: num(c, "duration"),
                            play_start: num(c, "playStart").unwrap_or(0.0), unit: u, content_unit: content, file: file.to_string(), warped });
                    }
                }
                // A clip holding clips (a Clips inside it).
                clips_in(c, u, track, out);
            }
            _ => {}
        }
    }
}

/// Reads `file` and makes a new project in `root` from it.
pub fn import_new(file: &Path, root: &Path) -> Result<Report> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?).map_err(|_| anyhow!("That isn't a DAWproject file (a zip with project.xml)."))?;
    let xml = { let mut s = String::new(); zip.by_name("project.xml").map_err(|_| anyhow!("That DAWproject has no project.xml."))?.read_to_string(&mut s)?; s };
    let doc = roxmltree::Document::parse_with_options(&xml, roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() }).map_err(|e| anyhow!("project.xml: {e}"))?;
    let p = doc.root_element();
    if p.tag_name().name() != "Project" { bail!("project.xml isn't a DAWproject."); }
    let app = kid(p, "Application").and_then(|a| a.attribute("name")).unwrap_or("").to_string();
    let name = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "DAWproject".into());
    let mut rep = Report { name: name.clone(), app, ..Default::default() };

    // Tempo and signature.
    let transport = kid(p, "Transport");
    let bpm = transport.and_then(|t| kid(t, "Tempo")).and_then(|t| num(t, "value")).unwrap_or(120.0).clamp(project::tempo::MIN_BPM, project::tempo::MAX_BPM);
    let sig = transport.and_then(|t| kid(t, "TimeSignature")).and_then(|t| Some((num(t, "numerator")? as u32, num(t, "denominator")? as u32)));

    // Tracks: audio ones, in the file's order (groups hold tracks; the tracks come, the grouping doesn't).
    struct T { id: String, name: String, vol: f64, pan: f64, mute: bool }
    let mut tracks: Vec<T> = vec![];
    if let Some(s) = kid(p, "Structure") {
        for t in s.descendants().filter(|d| d.is_element() && d.tag_name().name() == "Track") {
            let ct = t.attribute("contentType").unwrap_or("");
            let is_audio = ct.split_whitespace().any(|c| c == "audio") && !ct.split_whitespace().any(|c| c == "notes");
            let ch = kid(t, "Channel");
            if ch.and_then(|c| c.attribute("role")) == Some("master") { rep.skipped.push("Main's volume and plug-ins".into()); continue; }
            if !is_audio { if ct.contains("notes") { rep.skipped.push(format!("MIDI track “{}”", t.attribute("name").unwrap_or(""))); } continue; }
            tracks.push(T { id: t.attribute("id").unwrap_or("").to_string(), name: t.attribute("name").unwrap_or("Audio").to_string(),
                vol: ch.and_then(|c| kid(c, "Volume")).map_or(0.0, db_of), pan: ch.and_then(|c| kid(c, "Pan")).map_or(0.0, pan_of),
                mute: ch.and_then(|c| kid(c, "Mute")).and_then(|m| m.attribute("value")) == Some("true") });
        }
        if s.descendants().any(|d| d.is_element() && matches!(d.tag_name().name(), "Plugin" | "Vst3Plugin" | "ClapPlugin" | "AuPlugin" | "Vst2Plugin" | "BuiltinDevice" | "Equalizer" | "Compressor" | "Limiter")) {
            rep.skipped.push("plug-ins and their settings".into());
        }
    }
    if tracks.is_empty() { bail!("That DAWproject has no audio tracks."); }

    // The arrangement: clips and markers.
    let arr = kid(p, "Arrangement");
    let mut found = vec![];
    let mut markers: Vec<(f64, Unit, String)> = vec![];
    if let Some(a) = arr {
        let unit = unit_of(a, Unit::Beats);
        if let Some(l) = kid(a, "Lanes") { clips_in(l, unit_of(l, unit), None, &mut found); }
        if let Some(m) = kid(a, "Markers") {
            let mu = unit_of(m, unit);
            for k in m.children().filter(|k| k.is_element() && k.tag_name().name() == "Marker") { markers.push((num(k, "time").unwrap_or(0.0), mu, k.attribute("name").unwrap_or("").to_string())); }
        }
        if a.descendants().any(|d| d.is_element() && matches!(d.tag_name().name(), "Points" | "TempoAutomation" | "SignatureAutomation")) { rep.skipped.push("automation and tempo changes".into()); }
    }
    if found.iter().any(|c| c.warped) { rep.skipped.push("warping (warped clips play unwarped from their start)".into()); }

    // The project.
    let want = projects::free_name(root, &name);
    let made = match projects::create(root, Some(&want)) {
        Ok(f) => f,
        Err(_) => { let f = projects::create(root, None)?; projects::rename(&f, &want)? }
    };
    let folder = made.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut ed = EditDoc::open(&made, "dawproject")?;
    let rate = ed.song().rate.max(1.0);
    let beat_secs = 60.0 / bpm;
    let tick_of = |t: f64, u: Unit| (if u == Unit::Beats { t } else { t / beat_secs }) * PPQ;
    let secs_of = |t: f64, u: Unit| if u == Unit::Beats { t * beat_secs } else { t };

    // Audio: every file once, kept in Audio Files and read here (WAV; the app reads other formats).
    let mut sounds: HashMap<String, Option<imp::Sound>> = HashMap::new();
    for f in found.iter().map(|c| c.file.clone()).collect::<std::collections::BTreeSet<_>>() {
        let bytes = zip.by_name(&f).ok().and_then(|mut z| { let mut b = vec![]; z.read_to_end(&mut b).ok()?; Some(b) });
        let sound = match bytes {
            None => { rep.skipped.push(format!("audio stored outside the file: {}", f.rsplit('/').next().unwrap_or(&f))); None }
            Some(b) => match imp::local(Path::new(&f), &b, rate) {
                Ok(s) => { imp::keep(&folder, Path::new(&f), &b)?; Some(s) }
                Err(_) => { rep.skipped.push(format!("{} (only WAV audio opens here)", f.rsplit('/').next().unwrap_or(&f))); None }
            },
        };
        sounds.insert(f, sound);
    }

    let mut ids: HashMap<String, String> = HashMap::new();
    ed.ed.tx("Import DAWproject", |e| {
        e.set_tempo(bpm, 0.0);
        if let Some((n, d)) = sig { e.set_sig(n, d); }
        // The new project's empty "Audio 1" makes way for the file's tracks.
        let starter: Vec<String> = e.song().tracks.iter().map(|t| t.id.clone()).collect();
        for (i, t) in tracks.iter().enumerate() {
            let id = e.add_track(&t.name, Some((i % 12) as i64), None);
            e.set_track(&id, project::edit::TrackFields { name: None, volume_db: Some(t.vol), pan: Some(t.pan), mute: Some(t.mute), color: None });
            ids.insert(t.id.clone(), id);
        }
        for id in starter { e.delete_track(&id); }
        for c in &found {
            let (Some(track), Some(Some(s))) = (ids.get(&c.track), sounds.get(&c.file)) else { continue };
            let file_secs = s.frames / rate;
            let play = secs_of(c.play_start, c.content_unit).clamp(0.0, file_secs);
            let len = c.len.map(|l| secs_of(l, c.unit)).unwrap_or(file_secs - play).min(file_secs - play);
            if len <= 0.0 { continue; }
            e.add_file(&s.hash, &s.name, s.frames, None, false);
            let nm = if c.name.is_empty() { s.name.clone() } else { c.name.clone() };
            e.add_clip(NewClip { track: track.clone(), tick: tick_of(c.start, c.unit).max(0.0), blob: Some(s.hash.clone()), frames: (len * rate).round(), name: nm, offset: (play * rate).round(), lane: None, ch: None }, false);
            rep.clips += 1;
        }
        for (t, u, n) in &markers { e.add_marker(tick_of(*t, *u).max(0.0), n); rep.markers += 1; }
    });
    ed.dirty = true;
    ed.save()?;
    rep.tracks = ids.len();
    rep.file = made;
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn wav(frames: u32, rate: u32) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
        b.extend(b"data"); b.extend((frames * 2).to_le_bytes()); b.extend(vec![1u8; frames as usize * 2]);
        b
    }
    fn pack(dir: &Path, xml: &str, files: &[(&str, Vec<u8>)]) -> PathBuf {
        let f = dir.join("Night Session.dawproject");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&f).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("project.xml", o).unwrap();
        z.write_all(xml.as_bytes()).unwrap();
        for (n, b) in files { z.start_file(*n, o).unwrap(); z.write_all(b).unwrap(); }
        z.finish().unwrap();
        f
    }

    #[test]
    fn a_dawproject_becomes_a_new_project_with_its_tracks_clips_and_audio() {
        let dir = tempfile::tempdir().unwrap();
        let xml = r##"<?xml version="1.0"?>
<Project version="1.0"><Application name="Bitwig Studio" version="5"/>
<Transport><Tempo unit="bpm" value="90"/><TimeSignature numerator="3" denominator="4"/></Transport>
<Structure>
 <Track contentType="audio" id="t1" name="Drums" color="#ff0000"><Channel role="regular" audioChannels="2"><Volume unit="linear" value="0.5"/><Pan unit="normalized" value="0.25"/><Mute value="true"/></Channel></Track>
 <Track contentType="notes" id="t2" name="Keys"><Channel role="regular"/></Track>
 <Track contentType="audio" id="t3" name="Bass"><Channel role="regular"><Volume unit="linear" value="1"/></Channel></Track>
 <Track contentType="audio" id="m" name="Master"><Channel role="master"/></Track>
</Structure>
<Arrangement><Lanes timeUnit="beats">
 <Lanes track="t1"><Clips><Clip time="4" duration="4" playStart="0.5" name="Beat"><Audio duration="4" sampleRate="48000" channels="1"><File path="audio/beat.wav"/></Audio></Clip></Clips></Lanes>
 <Lanes track="t3"><Clips><Clip time="0" duration="2" contentTimeUnit="seconds"><Warps><Audio><File path="audio/beat.wav"/></Audio><Warp time="0" contentTime="0"/></Warps></Clip></Clips></Lanes>
</Lanes><Markers timeUnit="beats"><Marker time="8" name="Chorus"/></Markers></Arrangement></Project>"##;
        let f = pack(dir.path(), xml, &[("audio/beat.wav", wav(48000 * 4, 48000))]);
        let root = dir.path().join("Projects");
        std::fs::create_dir_all(&root).unwrap();
        let r = import_new(&f, &root).unwrap();
        assert_eq!((r.tracks, r.clips, r.markers), (2, 2, 1));
        assert!(r.line().starts_with("Opened “Night Session” as a new project: 2 tracks, 2 clips, 1 marker."), "{}", r.line());
        assert!(r.line().contains("MIDI track “Keys”") && r.line().contains("warping"), "{}", r.line());
        assert!(root.join("Night Session/Audio Files/beat.wav").is_file());
        let d = EditDoc::open(&r.file, "t").unwrap();
        let s = d.song();
        assert_eq!((s.bpm, s.sig), (90.0, (3, 4)));
        assert_eq!(s.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Drums", "Bass"], "the starter track made way");
        let drums = &s.tracks[0];
        assert!((drums.volume_db - -6.02).abs() < 0.01 && (drums.pan - -0.5).abs() < 1e-9 && drums.mute);
        let beat = s.clips.iter().find(|c| c.name == "Beat").unwrap();
        assert_eq!(beat.span.s, 4.0 * 960.0, "beat 4");
        assert_eq!(beat.span.o, 0.5 * (60.0 / 90.0) * 48000.0, "the file's own start");
        assert_eq!(s.markers[0].name, "Chorus");
        // Opened again by name: a second project, never over the first.
        assert!(import_new(&f, &root).unwrap().file.to_string_lossy().contains("Night Session 2"));
    }

    #[test]
    fn a_file_that_is_not_a_dawproject_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("x.dawproject");
        std::fs::write(&f, b"nope").unwrap();
        assert!(import_new(&f, dir.path()).unwrap_err().to_string().contains("isn't a DAWproject"));
    }
}
