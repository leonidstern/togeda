//! Export > AAF: what is written reads back with the reader (the web's aaf-test.mjs "Writing" tests, ported).
use super::objects::{p, Aaf};
use super::read::read_aaf;
use super::sequence::{mono_wav_24, sequence, Media};
use super::write::*;
use std::sync::Arc;

const R: i64 = 48000;
fn near(a: f64, b: f64, tol: f64, what: &str) { assert!((a - b).abs() <= tol, "{what}: {a} is not {b}"); }
/// A mono 24-bit WAV of `frames` samples, as the export embeds them.
fn mono24(frames: i64, hz: f64) -> Vec<u8> {
    let ch: Vec<f32> = (0..frames).map(|i| ((2.0 * std::f64::consts::PI * hz * i as f64 / R as f64).sin() * 0.5) as f32).collect();
    mono_wav_24(&ch, R as u32)
}
fn clip(name: &str, start: i64, length: i64, parts: Vec<Part>) -> AafOutClip {
    AafOutClip { name: name.into(), start, length, parts, gain_db: 0.0, gain: vec![], fade_in: 0, fade_out: 0, fade_in_lin: true, fade_out_lin: true, xf: None, xf_lin: false, mute: false }
}
fn part(source: &str, ch: usize, offset: i64) -> Part { Part { source: source.into(), ch, offset } }

fn written() -> Vec<u8> {
    let mut verse = clip("Verse", R, 2 * R, vec![part("vox", 0, R / 2)]);
    verse.gain_db = -6.0; verse.fade_in = 4800; verse.fade_out = 9600; verse.fade_out_lin = false;
    let mut chorus = clip("Chorus", 3 * R, 2 * R, vec![part("vox", 0, 4 * R)]);
    chorus.xf = Some(2400); chorus.fade_in = 2400; chorus.xf_lin = false; chorus.gain = vec![(0, 0.0), (R, -12.0), (2 * R, -12.0)];
    let mut adlib = clip("Ad lib", 6 * R, R, vec![part("vox", 0, 8 * R)]);
    adlib.mute = true;
    let seq = AafOut {
        name: "Song for Pro Tools".into(), rate: R, tc: TcOut { start: 90000, fps: 25.0, df: false },
        sources: vec![
            AafOutSource { key: "vox".into(), name: "Vox".into(), frames: R * 10, channels: vec![mono24(R * 10, 220.0)] },
            AafOutSource { key: "gtr".into(), name: "Guitar".into(), frames: R * 6, channels: vec![mono24(R * 6, 330.0), mono24(R * 6, 440.0)] },
        ],
        tracks: vec![
            AafOutTrack { name: "Vox".into(), volume_db: -4.0, pan: 0.0, clips: vec![verse, chorus, adlib], volume: None, pan_auto: None },
            AafOutTrack { name: "Guitar".into(), volume_db: 0.0, pan: -0.5, clips: vec![clip("Riff", 0, 4 * R, vec![part("gtr", 0, 0), part("gtr", 1, 0)])],
                volume: Some(vec![(0, 0.0), (2 * R, -6.0)]), pan_auto: None },
        ],
        markers: vec![(R, "Verse".into()), (3 * R, "Chorus".into())],
        seed: Some(1), now: Some((2026, 10, 28, 0, 0, 0)),
    };
    let mut out = vec![];
    write_aaf(&seq, &mut out).unwrap();
    out
}

#[test]
fn an_exported_sequence_reads_back_tracks_clips_stereo_gain_fades_crossfade_mute_timecode_markers() {
    let plan = read_aaf(written()).unwrap();
    assert_eq!(plan.app, "Togeda");
    assert_eq!(plan.name, "Song for Pro Tools");
    assert_eq!((plan.tc, plan.fps, plan.df), (Some(90000), 25.0, false));
    assert_eq!(plan.markers, vec![(1.0, "Verse".to_string()), (3.0, "Chorus".to_string())]);
    assert_eq!(plan.tracks.iter().map(|t| (t.name.as_str(), t.clips.len())).collect::<Vec<_>>(), [("Vox", 3), ("Guitar", 1)]);
    near(plan.tracks[0].volume_db, -4.0, 1e-6, "track volume");
    let (verse, chorus, adlib) = (&plan.tracks[0].clips[0], &plan.tracks[0].clips[1], &plan.tracks[0].clips[2]);
    near(verse.start, 1.0, 1e-9, "verse start");
    near(verse.length, 2.0, 1e-9, "verse length, to the crossfade's cut");
    near(verse.parts[0].offset, 0.5, 1e-9, "verse offset");
    near(verse.gain_db, -6.0, 1e-6, "clip gain");
    near(verse.fade_in, 0.1, 1e-9, "fade-in");
    assert!(verse.fade_in_lin);
    near(verse.fade_out, 0.0, 1e-9, "the crossfade into the chorus replaces its fade-out");
    near(chorus.start, 3.0, 1e-9, "chorus at the edit");
    near(chorus.length, 2.0, 1e-9, "chorus length");
    near(chorus.parts[0].offset, 4.0, 1e-9, "chorus offset");
    near(chorus.xf.unwrap(), 0.05, 1e-9, "crossfade before the edit");
    near(chorus.fade_in, 0.05, 1e-9, "and after");
    assert!(!chorus.fade_in_lin, "an equal-power crossfade");
    near(chorus.gain[0].1, 0.0, 1e-6, "gain line start");
    near(chorus.gain.last().unwrap().1, -12.0, 1e-6, "gain line end");
    assert!(chorus.gain.len() > 3, "the line in dB has points between, so it stays straight in dB: {:?}", chorus.gain);
    assert!(adlib.mute);
    near(adlib.start, 6.0, 1e-9, "muted clip in place");
    let riff = &plan.tracks[1].clips[0];
    assert_eq!(riff.parts.iter().map(|x| plan.sources[&x.source].name.as_str()).collect::<Vec<_>>(), ["Guitar.L", "Guitar.R"], "stereo as two mono files");
    for s in plan.sources.values() { assert_eq!((s.channels, s.rate, s.bits), (1, R as f64, 24), "{}", s.name); }
    let vox = &plan.sources[&verse.parts[0].source];
    assert_eq!(vox.blob.as_ref().unwrap().len(), 44 + (R * 10 * 3) as usize, "the WAV is in the file");
    assert!(plan.changed.iter().any(|l| l.contains("automation")), "volume automation is noted on import: {:?}", plan.changed);
}

#[test]
fn the_files_definitions_are_the_ones_pro_tools_and_premiere_write() {
    let f = Aaf::open(written()).unwrap();
    let header = f.root().reference(p::RootHeader).unwrap();
    assert_eq!(header.u16(0x3b01), Some(0x4949), "little-endian");
    let content = header.reference(p::HeaderContent).unwrap();
    let mobs = content.list(p::Mobs);
    let counts: Vec<usize> = ["CompositionMob", "MasterMob", "SourceMob"].iter().map(|c| mobs.iter().filter(|m| m.is(c)).count()).collect();
    assert_eq!(counts, [1, 2, 3]);
    assert_eq!(content.list(p::EssenceData).len(), 3, "one embedded file per channel");
}

/// A 16-bit stereo WAV's channels as float samples.
fn planar(wav: &[u8]) -> Vec<Vec<f32>> {
    let pcm = super::pcm::pcm_of(wav).unwrap();
    let (ch, data) = (pcm.channels as usize, &wav[pcm.start..pcm.start + pcm.bytes]);
    (0..ch).map(|c| data.chunks_exact(2 * ch).map(|f| i16::from_le_bytes([f[c * 2], f[c * 2 + 1]]) as f32 / 32768.0).collect()).collect()
}

#[test]
fn a_project_goes_out_as_aaf_and_comes_back_the_same() {
    use crate::edit::EditDoc;
    use project::types::{AutoLane, AutoPt, Marker};
    let dir = tempfile::tempdir().unwrap();
    let fx = crate::fixture::make_project(dir.path(), "Out and back").unwrap();
    let mut song = (*EditDoc::open(&fx.togeda, "t").unwrap().song()).clone();
    let mut media = Media::default();
    for (name, hash) in &fx.sounds { media.pcm.insert(hash.clone(), Arc::new(planar(&std::fs::read(fx.folder.join("Audio Files").join(name)).unwrap()))); }
    for (name, hash) in &fx.sounds {
        song.files.push(project::types::ProjectFile { hash: hash.clone(), name: name.clone(), frames: 16.0 * 48000.0, folder: None, by: "t".into(), at: 0.0, deleted: false, stamp: None });
    }
    let id_of = |n: &str| song.tracks.iter().find(|t| t.name == n).unwrap().id.clone();
    let (chords, bass) = (id_of("Chords"), id_of("Bass"));
    for c in song.clips.iter_mut() {
        let c = Arc::make_mut(c);
        match c.name.as_str() {
            "Chords A" => { c.gain_db = -3.0; c.fades = Some(serde_json::json!([4800.0, 9600.0, "lin", "eqp"])); }
            "Pad" => { c.fades = Some(serde_json::json!([2400.0, 9600.0, "lin", "eqp"])); }
            "Chords B" => { c.span.o = 96000.0; c.xf = Some(2400.0); c.fades = Some(serde_json::json!([2400.0, 0.0, "eqp", "lin"])); }
            "Bass 1" => { c.gp = vec![(0.0, 0.0), (96000.0, -12.0)]; }
            "Bass 2" => { c.mute = true; c.ch = Some(1); }
            _ => {}
        }
    }
    let t = song.tracks.iter_mut().find(|t| t.id == chords).unwrap();
    t.volume_db = -2.0; t.pan = 0.25;
    let pt = |tick: f64, v: f64| AutoPt { id: format!("p{tick}"), tick, v, sub: 0 };
    song.auto_lanes.push(AutoLane { node: bass.clone(), target: "vol".into(), read: true, pts: vec![pt(0.0, 0.0), pt(7680.0, -6.0)], keyed: false, steps: None });
    song.picture.start_tc = Some(serde_json::json!([900000.0, 25.0, false]));
    song.markers.push(Marker { id: "m1".into(), tick: 1920.0, name: "Verse".into(), time: false, color: None, about: None, no_agent: false, extra: Default::default() });

    assert_eq!(super::sequence::needs_files(&song).len(), 2);
    let seq = sequence(&song, &media, "Out and back");
    assert!(seq.missing.is_empty(), "{:?}", seq.missing);
    let file = dir.path().join("Out and back.aaf");
    let size = super::write_file(&seq, &file, &|| false).unwrap();
    assert_eq!(size, std::fs::metadata(&file).unwrap().len());
    let only = |d: &std::path::Path| std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.contains(".aaf")).collect::<Vec<_>>();
    assert_eq!(only(dir.path()), vec!["Out and back.aaf".to_string()], "no half-made file stays");
    // Canceled at the last moment: nothing is kept, the earlier file stays as it was.
    let late = dir.path().join("Late.aaf");
    assert_eq!(super::write_file(&seq, &late, &|| true).unwrap_err().to_string(), "cancel");
    assert_eq!(only(dir.path()), vec!["Out and back.aaf".to_string()]);
    let line = super::export_line(&seq, "Out and back.aaf", size);
    assert!(line.starts_with("Out and back.aaf in Bounced Files: 3 tracks, 5 clips,") && line.contains("starting at 10:00:00:00"), "{line}");

    let plan = read_aaf(std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((plan.tc, plan.fps), (Some(900000), 25.0), "the start timecode");
    assert_eq!(plan.markers, vec![(1.0, "Verse".to_string())], "120 BPM: 1920 ticks is 1 s");
    assert_eq!(plan.tracks.iter().map(|t| (t.name.as_str(), t.clips.len())).collect::<Vec<_>>(), [("Chords", 2), ("Pad", 1), ("Bass", 2)]);
    near(plan.tracks[0].volume_db, -2.0, 1e-6, "track volume");
    near(plan.tracks[1].volume_db, -6.0, 1e-6, "the Pad's volume");
    let (a, b) = (&plan.tracks[0].clips[0], &plan.tracks[0].clips[1]);
    near(a.start, 0.0, 1e-9, "Chords A at the start");
    near(a.length, 8.0, 1e-9, "to the cut");
    near(a.gain_db, -3.0, 1e-6, "clip gain");
    near(a.fade_in, 0.1, 1e-9, "fade-in 4800 frames");
    assert!(a.fade_in_lin, "shape");
    near(a.fade_out, 0.0, 1e-9, "the crossfade into Chords B replaces its fade-out");
    let pad = &plan.tracks[1].clips[0];
    near(pad.fade_in, 0.05, 1e-9, "Pad fade-in 2400 frames");
    near(pad.fade_out, 0.2, 1e-9, "Pad fade-out 9600 frames");
    assert!(pad.fade_in_lin && !pad.fade_out_lin, "shapes");
    assert_eq!(a.parts.iter().map(|x| plan.sources[&x.source].name.as_str()).collect::<Vec<_>>(), ["Chords.L", "Chords.R"], "stereo as two mono files");
    near(b.start, 8.0, 1e-9, "Chords B at the edit");
    near(b.parts[0].offset, 2.0, 1e-9, "its source offset");
    near(b.xf.unwrap(), 0.05, 1e-9, "the crossfade starts as long before the edit");
    near(b.fade_in, 0.05, 1e-9, "and runs on after it");
    assert!(!b.fade_in_lin, "equal power");
    let (bass1, bass2) = (&plan.tracks[2].clips[0], &plan.tracks[2].clips[1]);
    near(bass1.start, 2.0, 1e-9, "Bass 1 at beat 4");
    near(bass1.gain.first().unwrap().1, 0.0, 1e-3, "gain line start");
    near(bass1.gain.last().unwrap().1, -12.0, 1e-3, "gain line end");
    assert!(bass1.gain.len() > 3, "{:?}", bass1.gain);
    assert!(bass2.mute, "muted clips come in muted");
    assert_eq!(bass2.parts.len(), 1);
    assert_eq!(plan.sources[&bass2.parts[0].source].name, "Bass.R", "only the picked channel");
    let src = &plan.sources[&a.parts[0].source];
    assert_eq!(src.blob.as_ref().unwrap().len(), 44 + 16 * 48000 * 3, "the whole file's WAV is inside");
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
}

#[test]
fn what_stays_behind_and_what_is_missing_is_said() {
    use crate::edit::EditDoc;
    let dir = tempfile::tempdir().unwrap();
    let fx = crate::fixture::make_project(dir.path(), "Dry").unwrap();
    let song = (*EditDoc::open(&fx.togeda, "t").unwrap().song()).clone();
    // Only the Chords sound is here: the Bass clips are left out and named.
    let mut media = Media::default();
    media.pcm.insert(fx.sounds[0].1.clone(), Arc::new(planar(&std::fs::read(fx.folder.join("Audio Files").join(&fx.sounds[0].0)).unwrap())));
    let seq = sequence(&song, &media, "Dry");
    assert_eq!(seq.missing, ["Bass 1 on Bass", "Bass 2 on Bass"]);
    assert_eq!(seq.out.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Chords", "Pad"]);
    assert!(super::export_line(&seq, "Dry.aaf", 1_500_000).contains("Left out, no audio: Bass 1 on Bass, Bass 2 on Bass."));
}

#[test]
fn a_clip_that_plays_one_channel_of_many_keeps_that_channel() {
    use crate::edit::EditDoc;
    let dir = tempfile::tempdir().unwrap();
    let fx = crate::fixture::make_project(dir.path(), "Four").unwrap();
    let mut song = (*EditDoc::open(&fx.togeda, "t").unwrap().song()).clone();
    // Every file has four channels here; Bass 1 plays the third.
    let mut media = Media::default();
    for (i, (_, hash)) in fx.sounds.iter().enumerate() {
        media.pcm.insert(hash.clone(), Arc::new((0..4).map(|c| vec![(i * 4 + c) as f32 * 0.01; 48000 * 16]).collect()));
    }
    for c in song.clips.iter_mut() { if c.name == "Bass 1" { Arc::make_mut(c).ch = Some(2); } }
    let seq = sequence(&song, &media, "Four");
    let bass = seq.out.tracks.iter().find(|t| t.name == "Bass").unwrap();
    let b1 = bass.clips.iter().find(|c| c.name == "Bass 1").unwrap();
    assert_eq!(b1.parts.iter().map(|p| p.ch).collect::<Vec<_>>(), [2], "channel 3, not one of the first two");
    let src = seq.out.sources.iter().find(|s| s.key == b1.parts[0].source).unwrap();
    assert_eq!(src.channels.len(), 3, "the source carries channels up to the one picked");
    let chords = seq.out.tracks.iter().find(|t| t.name == "Chords").unwrap();
    assert!(chords.clips.iter().all(|c| c.parts.len() == 2), "a clip that plays them all gets the first two");
}
