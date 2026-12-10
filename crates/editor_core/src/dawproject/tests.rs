use super::*;
use std::io::Write;

fn wav(frames: u32, rate: u32) -> Vec<u8> { project::audio::pcm_wav(1, rate, 16, frames, &[], |_| 1) }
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
    assert_eq!((r.tracks, r.clips, r.markers), (3, 2, 1));
    assert!(r.line().starts_with("Opened “Night Session” as a new project: 3 tracks, 2 clips, 1 marker."), "{}", r.line());
    assert!(root.join("Night Session/Audio Files/beat.wav").is_file());
    let d = EditDoc::open(&r.file, "t").unwrap();
    let s = d.song();
    assert_eq!((s.bpm, s.sig), (90.0, (3, 4)));
    assert_eq!(s.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Drums", "Keys", "Bass"], "the starter track made way");
    assert!(s.tracks[1].midi && !s.tracks[0].midi, "a notes track is a MIDI track");
    let drums = &s.tracks[0];
    assert!((drums.volume_db - -6.02).abs() < 0.01 && (drums.pan - -0.5).abs() < 1e-9 && drums.mute);
    assert_eq!(drums.color, 1, "#ff0000 is nearest the second palette color, c97b63 (clay)");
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
  <Track contentType="audio" id="a" name="Kick" color="#c97b63"><Channel role="regular" id="ac" destination="gc">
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
    assert_eq!(kick.color, 1, "#c97b63 is the second palette color");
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

// ---------- The reader on its own (was web/scripts/dawproject-test.mjs): Bitwig's sample projects, then cases they
// don't cover. Plans are read straight from project.xml with the files given beside it.

fn plan_of(xml: &str, files: &[(&str, Vec<u8>)]) -> read::Plan {
    let doc = roxmltree::Document::parse(xml).unwrap();
    let project = read::El::from(doc.root_element());
    let find = |p: &str| files.iter().find(|(n, _)| read::norm_path(n) == read::norm_path(p)).map(|f| f.1.clone());
    read::build_plan(&project, &|p| find(p).is_some(), &find)
}
fn near(a: f64, b: f64, eps: f64, what: &str) { assert!((a - b).abs() <= eps, "{what}: {a} is not within {eps} of {b}"); }
fn said(lines: &[String], what: &str) -> bool { lines.iter().any(|l| l.contains(what)) }

const BITWIG_README: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Project version="1.0">
  <Application name="Bitwig Studio" version="5.0"/>
  <Transport><Tempo max="666.000000" min="20.000000" unit="bpm" value="149.000000" id="id0" name="Tempo"/><TimeSignature denominator="4" numerator="4" id="id1"/></Transport>
  <Structure>
    <Track contentType="notes" loaded="true" id="id2" name="Bass" color="#a2eabf">
      <Channel audioChannels="2" destination="id15" role="regular" solo="false" id="id3">
        <Devices><ClapPlugin deviceID="org.surge-synth-team.surge-xt" deviceName="Surge XT" deviceRole="instrument" loaded="true" id="id7" name="Surge XT">
          <Parameters/><Enabled value="true" id="id8" name="On/Off"/><State path="plugins/d19b1f6e-bbb6-42fe-a6c9-54b41d97a05d.clap-preset"/></ClapPlugin></Devices>
        <Mute value="false" id="id6" name="Mute"/><Pan max="1.000000" min="0.000000" unit="normalized" value="0.500000" id="id5" name="Pan"/>
        <Volume max="2.000000" min="0.000000" unit="linear" value="0.659140" id="id4" name="Volume"/>
      </Channel>
    </Track>
    <Track contentType="audio" loaded="true" id="id9" name="Drumloop" color="#b53bba">
      <Channel audioChannels="2" destination="id15" role="regular" solo="false" id="id10">
        <Mute value="false" id="id13" name="Mute"/><Pan max="1.000000" min="0.000000" unit="normalized" value="0.500000" id="id12" name="Pan"/>
        <Volume max="2.000000" min="0.000000" unit="linear" value="0.177125" id="id11" name="Volume"/>
      </Channel>
    </Track>
    <Track contentType="audio notes" loaded="true" id="id14" name="Master">
      <Channel audioChannels="2" role="master" solo="false" id="id15">
        <Mute value="false" id="id18" name="Mute"/><Pan max="1.000000" min="0.000000" unit="normalized" value="0.500000" id="id17" name="Pan"/>
        <Volume max="2.000000" min="0.000000" unit="linear" value="1.000000" id="id16" name="Volume"/>
      </Channel>
    </Track>
  </Structure>
  <Arrangement id="id19">
    <Lanes timeUnit="beats" id="id20">
      <Lanes track="id2" id="id21"><Clips id="id22"><Clip time="0.0" duration="8.0" playStart="0.0"><Notes id="id23">
        <Note time="0.000000" duration="0.250000" channel="0" key="65" vel="0.787402" rel="0.787402"/>
        <Note time="1.000000" duration="0.250000" channel="0" key="65" vel="0.787402" rel="0.787402"/>
        <Note time="4.000000" duration="0.250000" channel="0" key="65" vel="0.787402" rel="0.787402"/>
        <Note time="5.000000" duration="0.250000" channel="0" key="65" vel="0.787402" rel="0.787402"/>
        <Note time="0.500000" duration="0.250000" channel="0" key="64" vel="0.787402" rel="0.787402"/>
        <Note time="4.500000" duration="0.250000" channel="0" key="64" vel="0.787402" rel="0.787402"/>
        <Note time="1.500000" duration="2.500000" channel="0" key="53" vel="0.787402" rel="0.787402"/>
        <Note time="5.500000" duration="0.250000" channel="0" key="53" vel="0.787402" rel="0.787402"/>
        <Note time="6.000000" duration="2.000000" channel="0" key="53" vel="0.787402" rel="0.787402"/>
      </Notes></Clip></Clips></Lanes>
      <Lanes track="id9" id="id24"><Clips id="id25">
        <Clip time="0.0" duration="8.00003433227539" playStart="0.0" loopStart="0.0" loopEnd="8.00003433227539" fadeTimeUnit="beats" fadeInTime="0.0" fadeOutTime="0.0" name="Drumfunk3 170bpm">
          <Clips id="id26"><Clip time="0.0" duration="8.00003433227539" contentTimeUnit="beats" playStart="0.0" fadeTimeUnit="beats" fadeInTime="0.0" fadeOutTime="0.0">
            <Warps contentTimeUnit="seconds" timeUnit="beats" id="id28">
              <Audio algorithm="stretch" channels="2" duration="2.823541666666667" sampleRate="48000" id="id27"><File path="audio/Drumfunk3 170bpm.wav"/></Audio>
              <Warp time="0.0" contentTime="0.0"/><Warp time="8.00003433227539" contentTime="2.823541666666667"/>
            </Warps></Clip></Clips>
        </Clip>
      </Clips></Lanes>
      <Lanes track="id14" id="id29"><Clips id="id30"/></Lanes>
    </Lanes>
  </Arrangement>
  <Scenes/>
</Project>"##;

#[test]
fn bitwigs_example_brings_the_midi_track_and_stretches_the_drum_loop() {
    let plan = plan_of(BITWIG_README, &[("audio/Drumfunk3 170bpm.wav", wav(100, 48000)), ("plugins/d19b1f6e-bbb6-42fe-a6c9-54b41d97a05d.clap-preset", vec![1, 2, 3])]);
    assert_eq!((plan.app.as_str(), plan.bpm, plan.sig), ("Bitwig Studio 5.0", 149.0, (4, 4)));
    assert_eq!(plan.tracks.len(), 2, "the MIDI track and the audio track");
    let bass = &plan.tracks[0];
    assert!(bass.midi && bass.name == "Bass");
    assert_eq!((bass.midi_clips.len(), bass.midi_clips[0].notes.len()), (1, 9));
    near(bass.midi_clips[0].beats, 8.0, 1e-9, "the clip's 8 beats");
    let n = &bass.midi_clips[0].notes;
    assert_eq!((n[0].p, n[0].v), (65, 100), "key and velocity (0.787 of 127)");
    assert!(n.iter().any(|x| x.p == 53 && (x.t - 1.5).abs() < 1e-9 && (x.d - 2.5).abs() < 1e-9), "{n:?}");
    assert!(bass.fx.iter().any(|f| f.name == "Surge XT" && f.inst), "the instrument comes as the track's instrument: {:?}", bass.fx);
    let t = &plan.tracks[1];
    assert_eq!((t.name.as_str(), t.color.as_deref()), ("Drumloop", Some("#b53bba")));
    near(t.volume_db, 20.0 * 0.177125f64.log10(), 1e-9, "linear volume to dB");
    near(t.pan, 0.0, 1e-9, "normalized pan 0.5 is center");
    let c = &t.clips[0];
    assert_eq!((c.name.as_str(), c.file.as_str()), ("Drumfunk3 170bpm", "audio/Drumfunk3 170bpm.wav"));
    let len = 8.00003433227539 * 60.0 / 149.0;
    near(c.start, 0.0, 1e-9, "start");
    near(c.length, len, 1e-9, "8 beats at 149 BPM");
    let w = c.warp.as_ref().expect("170 BPM loop at 149 BPM is stretched");
    near(w[w.len() - 1].0, len, 1e-6, "warp over the clip");
    near(w[w.len() - 1].1, 2.823541666666667, 1e-9, "warp ends at the end of the file");
    assert_eq!(plan.main.volume_db, 0.0);
    assert!(said(&plan.changed, "Drumloop: 1 stretched clip at 88% speed comes in warped"), "{:?}", plan.changed);
}

fn audio_project(unit: &str, clip: &str, bpm: f64) -> String {
    format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<Project version="1.0"><Application name="Test" version="1.0"/><Transport><Tempo unit="bpm" value="{bpm}" id="id0"/></Transport>
  <Structure>
    <Track contentType="" id="id1" name="Master"><Channel role="master" audioChannels="2" id="id2"><Volume unit="linear" value="1.0" id="id3"/><Pan unit="normalized" value="0.5" id="id4"/></Channel></Track>
    <Track contentType="audio" id="id5" name="Audio"><Channel role="regular" audioChannels="2" destination="id2" id="id6"><Volume unit="linear" value="1.0" id="id7"/><Pan unit="normalized" value="0.5" id="id8"/></Channel></Track>
  </Structure>
  <Arrangement id="id9"><Lanes timeUnit="{unit}" id="id10"><Clips track="id5" id="id11">{clip}</Clips></Lanes></Arrangement><Scenes/>
</Project>"#)
}
const AUDIO_EL: &str = r#"<Audio channels="2" duration="3.097" sampleRate="44100" id="id12"><File path="white-glasses.wav"/></Audio>"#;
fn audio_plan(xml: &str) -> read::Plan { plan_of(xml, &[("white-glasses.wav", wav(100, 44100))]) }

#[test]
fn raw_audio_in_seconds_and_beats_keeps_its_fades_offset_and_start() {
    let clip = format!(r#"<Clip time="1.0" duration="3.097" contentTimeUnit="seconds" playStart="1.0" playStop="3.097" fadeTimeUnit="seconds" fadeInTime="0.1" fadeOutTime="0.1">{AUDIO_EL}</Clip>"#);
    let c = audio_plan(&audio_project("seconds", &clip, 155.0)).tracks[0].clips[0].clone();
    near(c.start, 1.0, 1e-9, "starts at 1 s");
    near(c.offset, 1.0, 1e-9, "plays from 1 s into the file");
    near(c.length, 2.097, 1e-9, "the rest of the file");
    near(c.fade_in, 0.1, 1e-9, "fade in");
    assert_eq!(c.fade_out, 0.0, "the file ends before the clip's fade-out starts");
    assert!(c.warp.is_none());
    let clip = format!(r#"<Clip time="0.0" duration="8.0" contentTimeUnit="seconds" playStart="0.0" playStop="3.097">{AUDIO_EL}</Clip>"#);
    let c = audio_plan(&audio_project("beats", &clip, 155.0)).tracks[0].clips[0].clone();
    near(c.length, 8.0 * 60.0 / 155.0, 1e-9, "8 beats at 155 BPM");
    assert!(c.warp.is_none(), "plain audio is never stretched");
}

#[test]
fn warped_audio_at_its_own_speed_needs_no_warp_and_fades_are_in_beats() {
    let warped = |bpm: f64, play: &str| audio_project("beats", &format!(r#"<Clip time="0.0" duration="8.0" contentTimeUnit="beats" playStart="{play}" fadeTimeUnit="beats" fadeInTime="0.25" fadeOutTime="0.25">
        <Warps contentTimeUnit="seconds">{AUDIO_EL}<Warp time="0.0" contentTime="0.0"/><Warp time="8.0" contentTime="3.097"/></Warps></Clip>"#), bpm);
    let a = audio_plan(&warped(155.0, "0.0")).tracks[0].clips[0].clone();
    assert!(a.warp.is_none(), "3.097 s over 8 beats at 155 BPM is natural speed");
    near(a.fade_in, 0.25 * 60.0 / 155.0, 1e-9, "quarter-beat fade in");
    near(a.fade_out, 0.25 * 60.0 / 155.0, 1e-6, "quarter-beat fade out");
    let b = audio_plan(&warped(120.0, "0.0")).tracks[0].clips[0].clone();
    near(b.length, 4.0, 1e-9, "8 beats at 120 BPM");
    near(b.warp.as_ref().expect("at 120 BPM it is stretched").last().unwrap().1, 3.097, 1e-9, "the whole file over the clip");
    let c = audio_plan(&warped(120.0, "1.0")).tracks[0].clips[0].clone();
    near(c.length, 3.5, 1e-9, "7 beats of audio left");
    near(c.warp.as_ref().unwrap()[0].1, 3.097 / 8.0, 1e-9, "starts one warped beat into the file");
}

#[test]
fn notes_only_tracks_alias_clips_cue_markers_and_a_main_plug_in_without_an_id() {
    let tracks: String = (0..3).map(|i| format!(r##"<Track contentType="notes" id="t{i}" name="Track {}" color="#{}"><Channel role="regular" audioChannels="2" destination="mc" id="c{i}"><Volume unit="linear" value="1.0" id="v{i}"/><Pan unit="normalized" value="0.5" id="p{i}"/></Channel></Track>"##, i + 1, i.to_string().repeat(6))).collect();
    let lanes: String = (0..3).map(|i| {
        let notes: String = (0..8).map(|j| format!(r#"<Note time="{}" duration="0.5" key="{}" vel="0.8" rel="0.5"/>"#, 0.5 * j as f64, 36 + 12 * (j % (1 + i)))).collect();
        let pts = if i == 0 { r#"<Points id="pts"><Target parameter="v0"/><RealPoint time="0.0" value="0.0" interpolation="linear"/><RealPoint time="8.0" value="1.0" interpolation="linear"/></Points>"# } else { "" };
        format!(r#"<Lanes track="t{i}" id="l{i}"><Clips id="cl{i}"><Clip time="{}" duration="4.0" name="Clip {i}"><Notes id="n{i}">{notes}</Notes></Clip><Clip time="{}" duration="4.0" name="Alias Clip {i}" reference="n{i}"/></Clips>{pts}</Lanes>"#, 8 * i, 32 + 8 * i)
    }).collect();
    let plan = audio_plan(&format!(r#"<Project version="1.0"><Application name="Test" version="1.0"/>
    <Structure><Track contentType="" id="mt" name="Master"><Channel role="master" id="mc"><Devices>
      <Vst3Plugin deviceName="Limiter" deviceRole="audioFX" id="lim"><State path="plugin-states/12323545.vstpreset"/></Vst3Plugin>
    </Devices><Volume unit="linear" value="1.0" id="mv"/></Channel></Track>{tracks}</Structure>
    <Arrangement id="a"><Lanes timeUnit="beats" id="al">{lanes}</Lanes><Markers id="m"><Marker time="0" name="Verse"/><Marker time="24" name="Chorus"/></Markers></Arrangement><Scenes/></Project>"#));
    assert_eq!(plan.bpm, 120.0, "no transport: 120 BPM");
    assert_eq!(plan.tracks.iter().filter(|t| t.midi).count(), 3, "notes-only tracks are MIDI");
    assert!(plan.tracks.iter().all(|t| t.midi_clips.len() == 2 && t.midi_clips.iter().all(|c| c.notes.len() == 8)), "alias clips play the same notes");
    assert_eq!(plan.markers, vec![(0.0, "Verse".to_string()), (12.0, "Chorus".to_string())]);
    assert!(plan.skipped.iter().any(|s| s.starts_with("Main: Limiter (no plug-in id)")), "{:?}", plan.skipped);
}

/// A .vstpreset with Comp and Cont chunks.
fn vstpreset(uid: &str, comp: &[u8], cont: &[u8]) -> Vec<u8> {
    let list = 48 + comp.len() + cont.len();
    let mut b = b"VST3".to_vec();
    b.extend(1i32.to_le_bytes()); b.extend(uid.as_bytes()); b.extend((list as i64).to_le_bytes());
    b.extend(comp); b.extend(cont);
    b.extend(b"List"); b.extend(2i32.to_le_bytes());
    b.extend(b"Comp"); b.extend(48i64.to_le_bytes()); b.extend((comp.len() as i64).to_le_bytes());
    b.extend(b"Cont"); b.extend(((48 + comp.len()) as i64).to_le_bytes()); b.extend((cont.len() as i64).to_le_bytes());
    b
}
const AUPRESET: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>data</key><data>AAAA</data>
  <key>manufacturer</key><integer>1634758764</integer>
  <key>name</key><string>Untitled</string>
  <key>subtype</key><integer>1684368505</integer>
  <key>type</key><integer>1635083896</integer>
  <key>version</key><integer>0</integer>
</dict></plist>"#;

#[test]
fn a_vst3_preset_becomes_a_dbv3_blob_an_au_preset_gives_its_id_and_built_ins_are_listed() {
    use base64::Engine;
    let xml = audio_project("beats", &format!(r#"<Clip time="0" duration="4" contentTimeUnit="seconds">{AUDIO_EL}</Clip>"#), 155.0)
        .replace(r#"<Volume unit="linear" value="1.0" id="id7"/>"#, r#"<Devices>
      <Vst3Plugin deviceID="not-the-preset-id" deviceName="Delay" deviceVendor="Steinberg" deviceRole="audioFX" id="d1">
        <Parameters><RealParameter parameterID="100" name="Feedback" unit="normalized" value="0.4" id="d1p"/></Parameters>
        <Enabled value="false" id="d1e"/><State path="plugins/delay.vstpreset"/></Vst3Plugin>
      <AuPlugin deviceID="x" deviceName="AUDelay" deviceVendor="Apple" deviceRole="audioFX" id="d2"><State path="plugins/delay.aupreset"/></AuPlugin>
      <Equalizer deviceName="EQ+" deviceRole="audioFX" id="d3"/>
      <Vst3Plugin deviceName="Huge" deviceRole="audioFX" id="d4"><State path="plugins/huge.vstpreset"/></Vst3Plugin>
    </Devices><Volume unit="linear" value="1.0" id="id7"/>"#)
        .replace("</Lanes></Arrangement>", r#"<Points track="id5"><Target parameter="d1p"/><RealPoint time="0" value="0.2" interpolation="linear"/><RealPoint time="4" value="0.8"/></Points></Lanes></Arrangement>"#);
    let plan = plan_of(&xml, &[("white-glasses.wav", wav(100, 44100)),
        ("plugins/delay.vstpreset", vstpreset("abcdef0123456789abcdef0123456789", &[1, 2, 3, 4, 5], &[9, 8])),
        ("plugins/delay.aupreset", AUPRESET.as_bytes().to_vec()),
        ("plugins/huge.vstpreset", vstpreset(&"A".repeat(32), &vec![0; 180_000], &[]))]);
    let fx = &plan.tracks[0].fx;
    let got: Vec<_> = fx.iter().map(|f| (f.plugin.as_str(), f.format.as_str(), f.name.as_str(), f.bypass)).collect();
    let huge = format!("VST3:{}", "A".repeat(32));
    assert_eq!(got, vec![("VST3:ABCDEF0123456789ABCDEF0123456789", "VST3", "Delay", true), ("AU:aufx:dely:appl", "AU", "AUDelay", false), (huge.as_str(), "VST3", "Huge", false)]);
    let dbv3 = base64::engine::general_purpose::STANDARD.decode(fx[0].state.as_ref().unwrap()).unwrap();
    assert_eq!(dbv3, [0x44, 0x42, 0x56, 0x33, 5, 0, 0, 0, 1, 2, 3, 4, 5, 2, 0, 0, 0, 9, 8], "DBV3: comp then cont");
    assert_eq!(base64::engine::general_purpose::STANDARD.decode(fx[1].state.as_ref().unwrap()).unwrap(), AUPRESET.as_bytes(), "AU preset passes through");
    assert!(fx[2].state.is_none(), "settings over the sync cap stay behind");
    assert!(said(&plan.changed, "Huge are too large"), "{:?}", plan.changed);
    assert!(plan.skipped.iter().any(|s| s.starts_with("Audio: EQ+")), "{:?}", plan.skipped);
    let lane = plan.tracks[0].auto.iter().find(|a| a.target.starts_with("fx:")).expect("a plug-in lane");
    assert_eq!((lane.target.clone(), lane.name.as_str()), (format!("fx:{}:100", fx[0].key), "Feedback"), "keyed by slot and parameter id");
    assert_eq!(lane.points, vec![(0.0, 0.2, false), (4.0 * 60.0 / 155.0, 0.8, true)]);
}

#[test]
fn groups_hold_their_tracks_returns_take_sends_and_volume_pan_and_main_lanes_come_in() {
    let plan = plan_of(r#"<Project version="1.0"><Application name="Cubase" version="14"/><Transport><Tempo unit="bpm" value="100"/></Transport>
    <Structure>
      <Track id="g" name="Drums" contentType="tracks"><Channel id="gc" role="submix" destination="mc">
        <Devices><Vst3Plugin deviceID="ABCDEF0123456789ABCDEF0123456789" deviceName="Glue" deviceRole="audioFX" id="gd"/></Devices>
        <Volume unit="decibel" value="-6" id="gv"/><Pan unit="normalized" value="0.75" id="gp"/><Mute value="true" id="gm"/></Channel>
        <Track id="k" name="Kick" contentType="audio"><Channel id="kc" destination="gc"><Volume unit="decibel" value="-3" id="kv"/><Pan unit="normalized" value="0.25" id="kp"/>
          <Sends><Send destination="rc" type="pre" id="s1"><Volume unit="decibel" value="-12" id="s1v"/></Send><Send destination="rc2" type="post" id="s2"><Volume unit="decibel" value="-inf" id="s2v"/></Send></Sends></Channel></Track>
      </Track>
      <Track id="r" name="Reverb" contentType="audio"><Channel id="rc" role="effect" destination="mc"><Volume unit="decibel" value="-2" id="rv"/></Channel></Track>
      <Track id="r2" name="Delay" contentType="audio"><Channel id="rc2" role="effect" destination="mc"/></Track>
      <Track id="m" name="Master"><Channel id="mc" role="master"><Volume unit="decibel" value="-1" id="mv"/></Channel></Track>
    </Structure>
    <Arrangement><Lanes timeUnit="beats">
      <Lanes track="k"><Clips><Clip time="4" duration="4" contentTimeUnit="seconds"><Audio duration="3" channels="2" sampleRate="48000"><File path="kick.wav"/></Audio></Clip></Clips>
        <Points unit="decibel"><Target parameter="kv"/><RealPoint time="0" value="0"/><RealPoint time="4" value="-inf" interpolation="linear"/></Points>
        <Points><Target parameter="kp"/><RealPoint time="0" value="0" interpolation="linear"/><RealPoint time="2" value="1"/></Points>
        <Points><Target parameter="s1v"/><RealPoint time="0" value="0"/></Points></Lanes>
      <Points track="m"><Target parameter="mv"/><RealPoint time="8" value="-10"/></Points>
    </Lanes></Arrangement></Project>"#, &[("kick.wav", wav(100, 48000))]);
    let got: Vec<_> = plan.tracks.iter().map(|t| (t.name.as_str(), t.is_return)).collect();
    assert_eq!(got, [("Drums", false), ("Kick", false), ("Reverb", true), ("Delay", true)]);
    let (drums, kick) = (&plan.tracks[0], &plan.tracks[1]);
    assert_eq!((drums.volume_db, drums.pan, drums.mute, drums.fx.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), drums.clips.len()), (-6.0, 0.5, true, vec!["Glue"], 0), "the group keeps its own mixer and plug-ins");
    assert!(drums.group, "a Track with Tracks inside is a group");
    assert_eq!(kick.parent.as_ref(), Some(&drums.key), "Kick sits in the group");
    assert_eq!((kick.out.as_ref(), drums.out.as_ref()), (None, None), "Kick plays into the group with no Output, the group to Main");
    assert_eq!((kick.volume_db, kick.mute, kick.pan), (-3.0, false, -0.5));
    near(kick.clips[0].start, 2.4, 1e-9, "beat 4 at 100 BPM");
    near(kick.clips[0].length, 2.4, 1e-9, "clip end before the file end");
    assert_eq!(kick.sends.iter().map(|s| (s.to.clone(), s.db, s.pre)).collect::<Vec<_>>(), [(plan.tracks[2].key.clone(), -12.0, true)], "the -inf send is dropped");
    assert_eq!(kick.auto.iter().map(|a| a.target.as_str()).collect::<Vec<_>>(), ["vol", "pan"]);
    assert_eq!(kick.auto[0].points, [(0.0, 0.0, true), (2.4, -200.0, false)]);
    assert_eq!(kick.auto[1].points.iter().map(|p| (p.0, p.1)).collect::<Vec<_>>(), [(0.0, -1.0), (1.2, 1.0)]);
    assert_eq!((plan.tracks[2].volume_db, plan.main.volume_db), (-2.0, -1.0));
    assert_eq!(plan.main.auto[0].points.iter().map(|p| (p.0, p.1)).collect::<Vec<_>>(), [(4.8, -10.0)]);
    assert!(plan.skipped.iter().any(|s| s == "Kick: automation of send levels"), "{:?}", plan.skipped);
}

#[test]
fn output_goes_to_another_track_a_submix_or_a_return_and_a_track_in_a_group_sits_in_it() {
    let clip = |t: &str| format!(r#"<Lanes track="{t}"><Clips><Clip time="0" duration="4" contentTimeUnit="seconds"><Audio duration="3" channels="2" sampleRate="48000"><File path="a.wav"/></Audio></Clip></Clips></Lanes>"#);
    let lanes: String = ["b", "s", "h", "c", "v", "k"].map(clip).concat();
    let plan = plan_of(&format!(r#"<Project version="1.0"><Transport><Tempo unit="bpm" value="120"/></Transport>
    <Structure>
      <Track id="b" name="Bus" contentType="audio"><Channel id="bc" destination="mc"/></Track>
      <Track id="s" name="Snare" contentType="audio"><Channel id="sc" destination="bc"/></Track>
      <Track id="g" name="Group" contentType="audio"><Channel id="gc" role="submix" destination="bc"/>
        <Track id="h" name="Hat" contentType="audio"><Channel id="hc" destination="gc"/></Track>
        <Track id="c" name="Clap" contentType="audio"><Channel id="cc"/></Track></Track>
      <Track id="v" name="Vox" contentType="audio"><Channel id="vc" destination="rc"/></Track>
      <Track id="k" name="Keys" contentType="audio"><Channel id="kc" destination="mc"/></Track>
      <Track id="r" name="Verb" contentType="audio"><Channel id="rc" role="effect" destination="mc"/></Track>
      <Track id="m" name="Master"><Channel id="mc" role="master"/></Track>
    </Structure><Arrangement><Lanes timeUnit="beats">{lanes}</Lanes></Arrangement></Project>"#), &[("a.wav", wav(100, 48000))]);
    let by = |n: &str| plan.tracks.iter().find(|t| t.name == n).unwrap();
    let key = |n: &str| Some(by(n).key.clone());
    assert_eq!(by("Snare").out, key("Bus"), "into an audio track");
    assert_eq!((by("Hat").parent.clone(), by("Hat").out.clone()), (key("Group"), None), "in the group, routed to it");
    assert_eq!((by("Clap").parent.clone(), by("Clap").out.clone()), (key("Group"), None), "in the group, no destination");
    assert_eq!(by("Group").out, key("Bus"), "the group into the bus");
    assert_eq!(by("Vox").out, key("Verb"), "into a return");
    assert_eq!((by("Keys").out.clone(), by("Bus").out.clone()), (None, None), "Main");
}

#[test]
fn clips_stay_where_they_were_heard_under_tempo_automation() {
    let plan = plan_of(r#"<Project version="1.0"><Transport><Tempo unit="bpm" value="120"/></Transport>
    <Structure><Track id="a" name="A" contentType="audio"><Channel id="ac"/></Track></Structure>
    <Arrangement>
      <TempoAutomation unit="bpm"><RealPoint time="0" value="120"/><RealPoint time="8" value="60"/><RealPoint time="16" value="60" interpolation="linear"/><RealPoint time="24" value="120"/></TempoAutomation>
      <Lanes timeUnit="beats"><Lanes track="a"><Clips>
        <Clip time="16" duration="4" contentTimeUnit="seconds"><Audio duration="10" channels="2" sampleRate="48000"><File path="a.wav"/></Audio></Clip>
        <Clip time="24" duration="4" contentTimeUnit="beats"><Warps contentTimeUnit="seconds"><Audio duration="10" channels="2" sampleRate="48000"><File path="a.wav"/></Audio>
          <Warp time="0" contentTime="0"/><Warp time="4" contentTime="2"/></Warps></Clip>
      </Clips></Lanes></Lanes></Arrangement></Project>"#, &[("a.wav", wav(100, 48000))]);
    assert_eq!(plan.bpm, 120.0);
    let (a, b) = (&plan.tracks[0].clips[0], &plan.tracks[0].clips[1]);
    near(a.start, 12.0, 1e-9, "8 beats at 120 then 8 at 60");
    // Beats 16-24 ramp from 60 to 120 BPM (7.5 BPM per beat): beat x takes 60 / (60 + 7.5 x) s.
    near(a.length, 8.0 * 1.5f64.ln(), 1e-9, "4 beats into the ramp");
    assert!(a.warp.is_none());
    near(b.start, 12.0 + 8.0 * 2f64.ln(), 1e-9, "after the ramp");
    near(b.length, 2.0, 1e-9, "4 beats at 120");
    assert!(b.warp.is_none(), "2 s of audio over 4 beats at 120 BPM is natural speed");
    assert_eq!(plan.tempo, [(0.0, 120.0, false), (8.0, 60.0, false), (16.0, 60.0, true), (24.0, 120.0, false)], "the map comes along");
}

#[test]
fn a_looped_clip_repeats_a_negative_fade_in_starts_early_and_outside_audio_is_said() {
    let clip = format!(r#"
    <Clip time="0" duration="10" contentTimeUnit="seconds" playStart="0.5" loopStart="0" loopEnd="1" name="Loop">{AUDIO_EL}</Clip>
    <Clip time="8" duration="2" contentTimeUnit="seconds" playStart="1" fadeTimeUnit="seconds" fadeInTime="-0.25" name="XF">{AUDIO_EL}</Clip>
    <Clip time="12" duration="2" contentTimeUnit="seconds"><Audio duration="3" channels="2" sampleRate="48000"><File path="/Users/leo/far.wav" external="true"/></Audio></Clip>"#);
    let plan = audio_plan(&audio_project("beats", &clip, 120.0));
    let clips = &plan.tracks[0].clips;
    let lp: Vec<_> = clips.iter().filter(|c| c.name == "Loop").collect();
    assert_eq!(lp.len(), 6, "0.5 s, four whole loops and 0.5 s fill 5 s (10 beats at 120)");
    near(lp[0].offset, 0.5, 1e-9, "first pass starts at playStart");
    near(lp[0].length, 0.5, 1e-9, "first pass runs to loopEnd");
    near(lp[1].start, 0.5, 1e-9, "second pass right after");
    near(lp[1].offset, 0.0, 1e-9, "from loopStart");
    near(lp[5].start + lp[5].length, 5.0, 1e-9, "the last pass ends with the clip");
    let xf = clips.iter().find(|c| c.name == "XF").unwrap();
    near(xf.start, 3.75, 1e-9, "starts 0.25 s early");
    near(xf.offset, 0.75, 1e-9, "and plays the audio before playStart");
    near(xf.fade_in, 0.25, 1e-9, "fading in over the crossfade");
    assert!(said(&plan.skipped, "far.wav"), "{:?}", plan.skipped);
}

#[test]
fn windows_paths_find_their_file_and_a_clip_far_past_a_day_is_left_out() {
    let xml = audio_project("seconds", r#"<Clip time="0" duration="1" contentTimeUnit="seconds"><Audio duration="3" channels="2" sampleRate="44100"><File path="audio\take 1.wav"/></Audio></Clip>"#, 155.0);
    assert_eq!(plan_of(&xml, &[("audio/take 1.wav", wav(100, 44100))]).tracks[0].clips[0].file, "audio/take 1.wav");
    let clip = format!(r#"<Clip time="1.0" duration="3.097" contentTimeUnit="seconds" playStart="0">{AUDIO_EL}</Clip><Clip time="1e9" duration="3.097" contentTimeUnit="seconds" playStart="0">{AUDIO_EL}</Clip>"#);
    let plan = audio_plan(&audio_project("seconds", &clip, 155.0));
    assert_eq!(plan.tracks[0].clips.len(), 1, "the clip at 10^9 s is left out");
    assert!(said(&plan.skipped, "1 clip with times out of range"), "{:?}", plan.skipped);
}

#[test]
fn session_view_slots_other_daws_warp_words_and_stepped_parameters() {
    let modes: Vec<_> = [Some("Complex Pro"), Some("elastique Pro"), Some("Repitch"), Some("Varispeed"), Some("Beats"), Some("Slicing"), Some("Stretch"), None].map(read::warp_mode).into();
    assert_eq!(modes, ["complex", "complex", "repitch", "repitch", "beats", "beats", "complex", "complex"]);
    let xml = audio_project("beats", "", 155.0)
        .replace(r#"<Volume unit="linear" value="1.0" id="id7"/>"#, r#"<Devices>
      <ClapPlugin deviceID="com.test.gate" deviceName="Gate" deviceRole="audioFX" id="d1">
        <Parameters><BoolParameter parameterID="1" name="On" value="true" id="b1"/><EnumParameter parameterID="2" name="Mode" count="5" value="2" id="e1"/></Parameters></ClapPlugin>
    </Devices><Volume unit="linear" value="1.0" id="id7"/>"#)
        .replace("</Lanes></Arrangement>", r#"<Points track="id5"><Target parameter="b1"/><BoolPoint time="0" value="false"/><BoolPoint time="4" value="true"/></Points>
      <Points track="id5"><Target parameter="e1"/><EnumPoint time="0" value="4"/></Points></Lanes></Arrangement>"#)
        .replace("<Scenes/>", r#"<Scenes>
      <Scene id="sc1" name="A"><Lanes timeUnit="beats"><ClipSlot track="id5" hasStop="true" id="cs1">
        <Clip time="0" duration="8" contentTimeUnit="seconds" playStart="0.5" loopStart="0.5" loopEnd="1.5"><Audio channels="2" duration="3.097" sampleRate="44100" algorithm="Slicing" id="a1"><File path="white-glasses.wav"/></Audio></Clip></ClipSlot></Lanes></Scene>
      <Scene id="sc2" name="B"><Lanes timeUnit="beats"/></Scene>
    </Scenes>"#);
    let plan = audio_plan(&xml);
    assert_eq!(plan.scenes, ["A", "B"]);
    let s = &plan.tracks[0].slots[0];
    assert_eq!((s.scene, s.looped, s.len, s.clip.offset, s.clip.length, s.clip.mode), (0, true, 1.0, 0.5, 1.0, "beats"), "one loop from the loop start");
    let values = |i: usize| plan.tracks[0].auto[i].points.iter().map(|p| p.1).collect::<Vec<_>>();
    assert_eq!(values(0), [0.0, 1.0], "BoolPoints as 0 and 1");
    assert_eq!(values(1), [1.0], "enum index 4 of 5 is the top");
}

#[test]
fn a_submix_on_its_own_stays_a_track_others_play_into() {
    let plan = plan_of(r#"<Project version="1.0"><Transport><Tempo unit="bpm" value="120"/></Transport>
    <Structure>
      <Track id="b" name="Sub" contentType="audio"><Channel id="bc" role="submix" destination="mc"/></Track>
      <Track id="t" name="Tom" contentType="audio"><Channel id="tc" destination="bc"/></Track>
      <Track id="m" name="Master"><Channel id="mc" role="master"/></Track>
    </Structure><Arrangement><Lanes timeUnit="beats"/></Arrangement></Project>"#, &[]);
    let by = |n: &str| plan.tracks.iter().find(|t| t.name == n).unwrap();
    assert_eq!((by("Sub").group, by("Tom").parent.clone(), by("Tom").out.clone()), (false, None, Some(by("Sub").key.clone())), "a flat submix keeps its Output");
    assert!(plan.changed.iter().any(|x| x.starts_with("Group “Sub” comes in as a track that its 1 track play")), "{:?}", plan.changed);
}

#[test]
fn a_track_with_only_midi_scene_clips_is_a_midi_track() {
    let plan = plan_of(r#"<Project version="1.0"><Transport><Tempo unit="bpm" value="120"/></Transport>
    <Structure>
      <Track id="t" name="Keys" contentType="notes"><Channel id="tc"/></Track>
      <Track id="m" name="Master"><Channel id="mc" role="master"/></Track>
    </Structure><Arrangement><Lanes timeUnit="beats"/></Arrangement>
    <Scenes><Scene id="sc1" name="A"><Lanes timeUnit="beats"><ClipSlot track="t" id="cs1">
      <Clip time="0" duration="4"><Notes id="n1"><Note time="0" duration="1" channel="0" key="60" vel="0.8"/></Notes></Clip></ClipSlot></Lanes></Scene></Scenes></Project>"#, &[]);
    let t = plan.tracks.iter().find(|t| t.name == "Keys").unwrap();
    assert!(t.midi, "its scene clip needs a MIDI track to play on");
    assert_eq!(t.slots.len(), 1);
    assert_eq!(t.slots[0].midi.as_ref().map(|m| m.notes.len()), Some(1));
}
