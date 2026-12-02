use super::*;
use std::io::Write;

fn wav(frames: u32, rate: u32) -> Vec<u8> {
    let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(rate.to_le_bytes());
    b.extend((rate * 2).to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
    b.extend(b"data"); b.extend((frames * 2).to_le_bytes()); b.extend(vec![1u8; frames as usize * 2]);
    b
}
/// A FLAC header (STREAMINFO only) for `frames` at `rate`: enough for its length.
fn flac(frames: u64, rate: u32) -> Vec<u8> {
    let mut b = b"fLaC".to_vec();
    b.extend([0x80, 0, 0, 34]);
    let mut si = vec![0u8; 34];
    si[10] = (rate >> 12) as u8; si[11] = (rate >> 4) as u8; si[12] = ((rate & 15) << 4) as u8 | 0x02; // 2 channels
    si[13] = ((frames >> 32) & 15) as u8 | 0x70; // 16 bits
    si[14..18].copy_from_slice(&(frames as u32).to_be_bytes());
    b.extend(si);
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
fn root(dir: &Path) -> PathBuf { let r = dir.join("Projects"); std::fs::create_dir_all(&r).unwrap(); r }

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
    let root = root(dir.path());
    let r = import_new(&f, &root).unwrap();
    assert_eq!((r.tracks, r.clips, r.markers), (2, 2, 1));
    assert!(r.line().starts_with("Opened “Night Session” as a new project: 2 tracks, 2 clips, 1 marker."), "{}", r.line());
    assert!(r.line().contains("MIDI tracks: Keys"), "{}", r.line());
    assert!(root.join("Night Session/Audio Files/beat.wav").is_file());
    let d = EditDoc::open(&r.file, "t").unwrap();
    let s = d.song();
    assert_eq!((s.bpm, s.sig), (90.0, (3, 4)));
    assert_eq!(s.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Drums", "Bass"], "the starter track made way");
    let drums = &s.tracks[0];
    assert!((drums.volume_db - -6.02).abs() < 0.01 && (drums.pan - -0.5).abs() < 1e-9 && drums.mute);
    assert_eq!(drums.color, 4, "#ff0000 is nearest the fifth palette color, f35b04");
    let beat = s.clips.iter().find(|c| c.name == "Beat").unwrap();
    assert_eq!(beat.span.s, 4.0 * 960.0, "beat 4");
    assert_eq!(beat.span.o, 0.5 * (60.0 / 90.0) * 48000.0, "the file's own start");
    assert_eq!(s.markers[0].name, "Chorus");
    // Opened again by name: a second project, never over the first.
    assert!(import_new(&f, &root).unwrap().file.to_string_lossy().contains("Night Session 2"));
}

#[test]
fn flac_audio_fades_returns_groups_tempo_automation_and_plug_ins_come_through() {
    let dir = tempfile::tempdir().unwrap();
    let uid = "00112233445566778899AABBCCDDEEFF";
    let xml = format!(r##"<?xml version="1.0"?>
<Project version="1.0"><Application name="Test" version="1"/>
<Transport><Tempo unit="bpm" value="120" id="tp"/><TimeSignature numerator="4" denominator="4"/></Transport>
<Structure>
 <Track contentType="audio" id="m" name="Master"><Channel role="master" id="mc"><Volume unit="linear" value="1"/></Channel></Track>
 <Track contentType="audio" id="g" name="Drum Bus" color="#2ec4b6"><Channel role="submix" id="gc" destination="mc"><Volume unit="linear" value="1"/></Channel>
  <Track contentType="audio" id="a" name="Kick" color="#7678ed"><Channel role="regular" id="ac" destination="gc">
    <Volume unit="linear" value="1" id="av"/><Pan unit="normalized" value="0.5"/>
    <Sends><Send destination="rc" type="post"><Volume unit="decibel" value="-6"/></Send></Sends>
    <Devices><Vst3Plugin deviceName="EQ" deviceVendor="Acme" deviceID="{uid}" deviceRole="audioFX"><Parameters><RealParameter parameterID="7" name="Gain" min="0" max="1" unit="normalized" value="0.25" id="p7"/></Parameters></Vst3Plugin></Devices></Channel></Track>
  <Track contentType="audio" id="b" name="Snare"><Channel role="regular" id="bc" destination="gc"><Volume unit="linear" value="1"/></Channel></Track>
 </Track>
 <Track contentType="audio" id="r" name="Reverb"><Channel role="effect" id="rc" destination="mc"><Volume unit="linear" value="1"/></Channel></Track>
</Structure>
<Arrangement>
 <TempoAutomation timeUnit="beats"><RealPoint time="0" value="120"/><RealPoint time="8" value="120" interpolation="linear"/><RealPoint time="16" value="150"/></TempoAutomation>
 <TimeSignatureAutomation timeUnit="beats"><TimeSignaturePoint time="0" numerator="4" denominator="4"/><TimeSignaturePoint time="16" numerator="3" denominator="4"/></TimeSignatureAutomation>
 <Lanes timeUnit="beats">
  <Lanes track="a"><Clips><Clip time="0" duration="4" contentTimeUnit="seconds" fadeTimeUnit="seconds" fadeInTime="0.1" fadeOutTime="0.25" name="Kick Loop"><Audio duration="2" sampleRate="48000" channels="2"><File path="audio/kick.flac"/></Audio></Clip></Clips></Lanes>
  <Lanes track="b"><Clips><Clip time="0" duration="8" contentTimeUnit="beats"><Warps contentTimeUnit="seconds" timeUnit="beats"><Audio algorithm="stretch" duration="3" sampleRate="48000" channels="2"><File path="audio/kick.flac"/></Audio><Warp time="0" contentTime="0"/><Warp time="8" contentTime="3"/></Warps></Clip></Clips></Lanes>
  <Points unit="linear" id="auto1"><Target parameter="av"/><RealPoint time="0" value="1" interpolation="linear"/><RealPoint time="4" value="0.5"/></Points>
 </Lanes>
 <Markers timeUnit="beats"><Marker time="8" name="Drop"/></Markers></Arrangement>
<Scenes><Scene name="Intro"><ClipSlot track="a"><Clip time="0" duration="4" contentTimeUnit="seconds" name="Slot"><Audio duration="2" sampleRate="48000" channels="2"><File path="audio/kick.flac"/></Audio></Clip></ClipSlot></Scene></Scenes>
</Project>"##);
    let f = pack(dir.path(), &xml, &[("audio/kick.flac", flac(96000, 48000))]);
    let root = root(dir.path());
    let r = import_new(&f, &root).unwrap();
    assert!(root.join("Night Session/Audio Files/kick.flac").is_file(), "{}", r.line());
    assert!(!r.skipped.iter().any(|s| s.contains("only WAV")), "{}", r.line());
    assert_eq!((r.tracks, r.returns, r.groups, r.clips, r.plugins, r.scenes, r.slot_clips), (2, 1, 1, 2, 1, 1, 1), "{}", r.line());
    assert_eq!((r.tempo_changes, r.sig_changes), (2, 1), "{}", r.line());
    let d = EditDoc::open(&r.file, "t").unwrap();
    let s = d.song();
    // Tempo map: a ramp from beat 8 to 16 into 150, and 3/4 from bar 5.
    assert_eq!(s.bpm, 120.0);
    assert!(s.tempo_points.iter().any(|p| p.tick == 16.0 * 960.0 && p.bpm == 150.0 && p.ramp), "{:?}", s.tempo_points);
    assert_eq!(s.sig_changes.len(), 1);
    assert_eq!((s.sig_changes[0].n, s.sig_changes[0].d), (3, 4));
    // Colors, group and output.
    let kick = s.tracks.iter().find(|t| t.name == "Kick").unwrap();
    assert_eq!(kick.color, 1, "#7678ed is the second palette color");
    let group = s.tracks.iter().find(|t| t.name == "Drum Bus").unwrap();
    assert!(group.group);
    assert_eq!(group.color, 5);
    assert_eq!(s.tracks.iter().find(|t| t.name == "Snare").unwrap().parent.as_deref(), Some(group.id.as_str()));
    // A return and the send into it.
    assert_eq!(s.returns.len(), 1);
    assert_eq!(s.returns[0].name, "Reverb");
    assert!(kick.sends.get(&s.returns[0].id).is_some_and(|(db, _)| (*db - -6.0).abs() < 0.2), "{:?}", kick.sends);
    // Audio from FLAC, with the file's fades.
    let loop_ = s.clips.iter().find(|c| c.name == "Kick Loop").unwrap();
    assert_eq!(loop_.span.n, 96000.0, "two seconds of the FLAC, read from its header");
    let fades = loop_.fades.as_ref().unwrap().as_array().unwrap();
    assert_eq!((fades[0].as_f64().unwrap(), fades[1].as_f64().unwrap()), (4800.0, 12000.0));
    // The stretched clip comes in warped, with its markers.
    let snare = s.tracks.iter().find(|t| t.name == "Snare").unwrap();
    let warped = s.clips.iter().find(|c| c.span.t == snare.id).unwrap();
    assert!(warped.warp.as_ref().is_some_and(|w| w.on && w.mode == "complex") && warped.wm.len() == 2, "{:?}", warped.wm);
    // Volume automation and the plug-in with its parameter.
    assert!(s.auto_lanes.iter().any(|l| l.node == kick.id && l.target == "vol" && l.pts.len() == 2), "{:?} {:?}", s.auto_lanes, r.skipped);
    assert!(s.auto_lanes.iter().any(|l| l.node == kick.id && l.target == "vol" && l.pts.len() == 2));
    let _ = ();
    assert!(s.auto_lanes.iter().all(|l| l.pts.iter().all(|p| p.v.is_finite())));
    assert_eq!(kick.fx.len(), 1);
    assert_eq!(kick.fx[0].plugin, format!("VST3:{uid}"));
    // Session View and the marker.
    assert_eq!(s.session.clips.len(), 1);
    assert_eq!(s.markers[0].name, "Drop");
}

#[test]
fn a_file_that_is_not_a_dawproject_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("x.dawproject");
    std::fs::write(&f, b"nope").unwrap();
    assert!(import_new(&f, dir.path()).unwrap_err().to_string().contains("isn't a DAWproject"));
}

#[test]
fn a_warp_map_becomes_markers_with_a_seg_bpm_and_a_segment_past_8x_is_refused() {
    let beats = |t: f64| t * 2.0; // 120 BPM: seconds to beats
    let (wb, wm, o, n) = live_warp(&[(0.0, 0.0), (2.0, 1.6)], &beats, 48000.0).unwrap();
    assert_eq!((wb, o, n), (150.0, 0.0, 76800.0), "a straight stretch: Seg. BPM from the speed");
    assert_eq!(wm.iter().map(|w| (w.f, w.b)).collect::<Vec<_>>(), vec![(0.0, 0.0), (76800.0, 4.0)]);
    let (_, bent, o, n) = live_warp(&[(0.0, 1.0), (1.0, 2.0), (2.0, 2.5), (2.0, 2.6)], &beats, 48000.0).unwrap();
    assert_eq!((bent.len(), o, n), (3, 48000.0, 72000.0), "a bent map keeps every point, a repeated time is skipped");
    assert!(live_warp(&[(0.0, 0.0), (0.1, 1.0)], &beats, 48000.0).is_none(), "past 8x can't be played live");
}
