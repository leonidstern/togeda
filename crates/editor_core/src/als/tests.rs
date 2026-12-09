use super::*;
use crate::edit::EditDoc;
use std::io::Write;
use std::path::PathBuf;

fn wav(frames: u32, rate: u32) -> Vec<u8> { project::audio::pcm_wav(1, rate, 16, frames, &[], |_| 1) }
fn v(name: &str, value: impl std::fmt::Display) -> String { format!(r#"<{name} Value="{value}" />"#) }
fn manual(name: &str, value: impl std::fmt::Display, target: u32) -> String { format!(r#"<{name}><Manual Value="{value}" /><AutomationTarget Id="{target}" /></{name}>"#) }
fn file_ref(rel: &str, abs: &str) -> String {
    format!(r#"<SampleRef><FileRef><RelativePathType Value="3" /><RelativePath Value="{rel}" /><Path Value="{abs}" /><OriginalFileSize Value="0" /></FileRef><DefaultDuration Value="96000" /><DefaultSampleRate Value="48000" /></SampleRef>"#)
}
#[allow(clippy::too_many_arguments)]
fn audio_clip(time: f64, end: f64, ls: f64, le: f64, sr: f64, looped: bool, warped: bool, name: &str, rel: &str, extra: &str) -> String {
    format!(r#"<AudioClip Id="0" Time="{time}">{}{}<Loop>{}{}{}{}</Loop>{}{}{}{}{}<WarpMarkers><WarpMarker Id="0" SecTime="0" BeatTime="0" /><WarpMarker Id="1" SecTime="2" BeatTime="4" /></WarpMarkers><Fades>{}{}</Fades>{}</AudioClip>"#,
        v("CurrentStart", time), v("CurrentEnd", end), v("LoopStart", ls), v("LoopEnd", le), v("StartRelative", sr), v("LoopOn", looped), v("Name", name),
        v("IsWarped", warped), v("WarpMode", 4), v("SampleVolume", 0.5), file_ref(rel, &format!("/Users/someone/Music/{rel}")), v("FadeInLength", 1), v("FadeOutLength", 0), extra)
}
fn midi_clip(time: f64, end: f64, notes: &str) -> String {
    format!(r#"<MidiClip Id="0" Time="{time}">{}{}<Loop>{}{}{}{}</Loop>{}<Notes><KeyTracks>{notes}</KeyTracks></Notes></MidiClip>"#,
        v("CurrentStart", time), v("CurrentEnd", end), v("LoopStart", 0), v("LoopEnd", 2), v("StartRelative", 0), v("LoopOn", true), v("Name", "Riff"))
}
fn key_track(key: u32, notes: &[(f64, f64, f64, f64)]) -> String {
    let ns: String = notes.iter().map(|(t, d, vel, p)| format!(r#"<MidiNoteEvent Time="{t}" Duration="{d}" Velocity="{vel}" Probability="{p}" IsEnabled="true" NoteId="1" />"#)).collect();
    format!(r#"<KeyTrack Id="0"><Notes>{ns}</Notes>{}</KeyTrack>"#, v("MidiKey", key))
}
fn mixer(vol: f64, pan: f64, base: u32, sends: &str) -> String {
    format!(r#"<Mixer>{}{}{}<Sends>{sends}</Sends>{}</Mixer>"#, manual("Volume", vol, base), manual("Pan", pan, base + 1), manual("Speaker", true, base + 2), "")
}
fn track(kind: &str, id: u32, name: &str, extra: &str, chain: &str) -> String {
    format!(r#"<{kind} Id="{id}"><Name>{}{}</Name>{}{extra}<DeviceChain>{chain}</DeviceChain></{kind}>"#, v("EffectiveName", name), v("UserName", ""), v("Color", 14))
}
fn vst3_instrument() -> String {
    // Fields as Live writes them: signed 32-bit, ABCDEF01 9182FAEB 55414478 55333933.
    format!(r#"<PluginDevice Id="0">{}<PluginDesc><Vst3PluginInfo Id="0">{}<Uid><Fields.0 Value="-1412567295" /><Fields.1 Value="-1853687061" /><Fields.2 Value="1430340728" /><Fields.3 Value="1429420339" /></Uid>{}<Preset><Vst3Preset Id="0"><ProcessorState>0102
0304</ProcessorState><ControllerState>FF</ControllerState></Vst3Preset></Preset></Vst3PluginInfo></PluginDesc><ParameterList><PluginFloatParameter Id="0">{}<ParameterValue><Manual Value="0.25" /><AutomationTarget Id="900" /></ParameterValue></PluginFloatParameter></ParameterList></PluginDevice>"#,
        manual("On", true, 899), v("Name", "Big Synth"), v("DeviceType", 1), v("ParameterId", 7))
}
fn eq8() -> String {
    format!(r#"<Eq8 Id="1">{}{}<Bands.0><ParameterA>{}{}{}{}{}</ParameterA></Bands.0></Eq8>"#,
        manual("On", true, 950), manual("GlobalGain", 0, 951), manual("IsOn", true, 952), manual("Mode", 3, 953), manual("Freq", 1000, 954), manual("Gain", 6, 955), manual("Q", 1, 956))
}
fn env(id: u32, pts: &[(f64, f64)]) -> String {
    let ev: String = pts.iter().map(|(t, x)| format!(r#"<FloatEvent Id="0" Time="{t}" Value="{x}" />"#)).collect();
    format!(r#"<AutomationEnvelope Id="0"><EnvelopeTarget>{}</EnvelopeTarget><Automation><Events>{ev}</Events></Automation></AutomationEnvelope>"#, v("PointeeId", id))
}

/// A Live 11 set with the parts the import reads, saved beside its samples.
fn live_set(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir.join("Samples/Imported")).unwrap();
    std::fs::write(dir.join("Samples/Imported/beat.wav"), wav(48000 * 4, 48000)).unwrap();
    std::fs::create_dir_all(dir.join("Samples/Processed/Freeze")).unwrap();
    std::fs::write(dir.join("Samples/Processed/Freeze/Freeze Pad.wav"), wav(48000 * 2, 48000)).unwrap();
    // A sample the set points at wrongly, found by its name in a folder below.
    std::fs::create_dir_all(dir.join("Elsewhere/deep")).unwrap();
    std::fs::write(dir.join("Elsewhere/deep/moved.wav"), wav(48000, 48000)).unwrap();

    let take = format!(r#"<TakeLanes><TakeLanes><TakeLane Id="0">{}<ClipAutomation><Events>{}</Events></ClipAutomation></TakeLane></TakeLanes></TakeLanes>"#,
        v("Name", "Take 1"), audio_clip(16.0, 20.0, 0.0, 4.0, 0.0, false, true, "Take clip", "Samples/Imported/beat.wav", ""));
    let drums_clips = audio_clip(4.0, 12.0, 0.0, 4.0, 2.0, true, true, "Loop", "Samples/Imported/beat.wav", "")
        + &audio_clip(16.0, 20.0, 0.0, 4.0, 0.0, false, true, "Comp", "Samples/Imported/beat.wav", "")
        + &audio_clip(24.0, 26.0, 0.0, 2.0, 0.0, false, true, "Moved", "Samples/Gone/moved.wav", "")
        + &audio_clip(28.0, 30.0, 0.0, 2.0, 0.0, false, true, "Lost", "Samples/Gone/lost.wav", "");
    let slot = format!(r#"<ClipSlotList><ClipSlot Id="0"><ClipSlot><Value /></ClipSlot></ClipSlot><ClipSlot Id="1"><ClipSlot><Value>{}</Value></ClipSlot></ClipSlot></ClipSlotList>"#,
        audio_clip(0.0, 4.0, 0.0, 4.0, 0.0, true, true, "Slot loop", "Samples/Imported/beat.wav", ""));
    let drums = track("AudioTrack", 10, "Drums", &format!("{}{}{take}<AutomationEnvelopes><Envelopes>{}</Envelopes></AutomationEnvelopes>", v("TrackGroupId", 30), v("Freeze", false), env(100, &[(-63072000.0, 1.0), (0.0, 1.0), (8.0, 0.5)])),
        &format!(r#"<AudioOutputRouting>{}</AudioOutputRouting>{}<DeviceChain><Devices /></DeviceChain><MainSequencer><Sample><ArrangerAutomation><Events>{drums_clips}</Events></ArrangerAutomation></Sample>{slot}</MainSequencer>"#,
            v("Target", "AudioOut/GroupTrack"), mixer(0.5, -0.5, 100, &format!(r#"<TrackSendHolder Id="0"><Send><Manual Value="0.5" /><AutomationTarget Id="190" /></Send></TrackSendHolder>"#))));
    let keys = track("MidiTrack", 11, "Keys", &format!("{}<AutomationEnvelopes><Envelopes>{}</Envelopes></AutomationEnvelopes>", v("TrackGroupId", -1), env(900, &[(0.0, 0.0), (4.0, 1.0)])),
        &format!(r#"{}<DeviceChain><Devices>{}{}</Devices></DeviceChain><MainSequencer><ClipTimeable><ArrangerAutomation><Events>{}</Events></ArrangerAutomation></ClipTimeable></MainSequencer>"#,
            mixer(1.0, 0.0, 200, ""), vst3_instrument(), eq8(), midi_clip(0.0, 4.0, &(key_track(60, &[(0.0, 1.0, 100.0, 1.0)]) + &key_track(64, &[(1.0, 0.5, 80.0, 0.5)])))));
    let pad = track("MidiTrack", 12, "Pad", &v("Freeze", true),
        &format!(r#"{}<DeviceChain><Devices><Operator Id="0" /></Devices></DeviceChain><FreezeSequencer><Sample><ArrangerAutomation><Events>{}</Events></ArrangerAutomation></Sample></FreezeSequencer>"#,
            mixer(1.0, 0.0, 300, ""), audio_clip(0.0, 4.0, 0.0, 4.0, 0.0, false, true, "Freeze Pad", "Samples/Processed/Freeze/Freeze Pad.wav", "")));
    let bus = track("GroupTrack", 30, "Bus", &v("TrackGroupId", -1), &mixer(1.0, 0.0, 400, ""));
    let verb = track("ReturnTrack", 40, "Verb", "", &format!(r#"{}<DeviceChain><Devices><Reverb Id="0" /></Devices></DeviceChain>"#, mixer(1.0, 0.0, 500, "")));
    let main = format!(r#"<MainTrack><AutomationEnvelopes><Envelopes>{}</Envelopes></AutomationEnvelopes><DeviceChain><Mixer>{}{}{}</Mixer><DeviceChain><Devices /></DeviceChain></DeviceChain></MainTrack>"#,
        env(600, &[(-63072000.0, 120.0), (8.0, 120.0), (8.0, 60.0)]), manual("Volume", 1.0, 601), manual("Tempo", 120, 600), manual("TimeSignature", 201, 602));
    let groove = format!(r#"<GroovePool><Grooves><Groove Id="0">{}<Clip><Value>{}</Value></Clip></Groove></Grooves></GroovePool>"#, v("Name", "Swing 16"),
        midi_clip(0.0, 4.0, &key_track(36, &[(0.0, 0.1, 127.0, 1.0), (0.3, 0.1, 64.0, 1.0)])));
    let xml = format!(r#"<?xml version="1.0" encoding="UTF-8"?><Ableton MajorVersion="5" MinorVersion="11.0_11300" Creator="Ableton Live 11.3.13"><LiveSet><Tracks>{bus}{drums}{keys}{pad}{verb}</Tracks>{main}<SendsPre><SendPreBool Id="0" Value="false" /></SendsPre><Locators><Locators><Locator Id="0">{}{}</Locator></Locators></Locators><Scenes><Scene Id="0">{}</Scene><Scene Id="1">{}</Scene></Scenes>{groove}</LiveSet></Ableton>"#,
        v("Time", 16), v("Name", "Chorus"), v("Name", "Intro"), v("Name", "Drop"));
    let f = dir.join("Night Set.als");
    let mut gz = flate2::write::GzEncoder::new(std::fs::File::create(&f).unwrap(), flate2::Compression::default());
    gz.write_all(xml.as_bytes()).unwrap();
    gz.finish().unwrap();
    f
}

#[test]
fn a_live_set_opens_with_its_tracks_clips_plug_ins_and_report() {
    let dir = tempfile::tempdir().unwrap();
    let set = live_set(&dir.path().join("Night Set Project"));
    let root = dir.path().join("Projects");
    std::fs::create_dir_all(&root).unwrap();
    let r = import_new(&set, &root).unwrap();
    let line = r.line();
    assert!(line.starts_with("Opened “Night Set” as a new project: 3 tracks"), "{line}");
    assert!(line.contains("1 sample was found by name in another folder"), "{line}");
    assert!(line.contains("1 sample not found on this Mac (lost.wav)"), "{line}");
    assert!(line.contains("Live's own devices on Verb (Reverb)"), "the frozen Pad's Operator isn't named: {line}");
    assert!(line.contains("EQ Eight as AUNBandEQ"), "{line}");
    assert!(line.contains("Pad was frozen in Live"), "{line}");

    let d = EditDoc::open(&r.file, "t").unwrap();
    let s = d.song();
    assert_eq!((s.bpm, s.sig), (120.0, (4, 4)));
    assert!(!s.tempo_points.is_empty(), "the tempo drops to 60 at beat 8");
    let by = |n: &str| s.tracks.iter().chain(s.returns.iter()).find(|t| t.name == n).unwrap_or_else(|| panic!("no {n}"));
    let (drums, keys, pad, bus) = (by("Drums"), by("Keys"), by("Pad"), by("Bus"));
    assert!(bus.group && drums.parent.as_deref() == Some(bus.id.as_str()), "Drums sits in the Bus group");
    assert!((drums.volume_db - -6.02).abs() < 0.01 && (drums.pan - -0.5).abs() < 1e-9);
    assert_eq!(drums.sends.len(), 1, "a send to Verb");
    assert!(keys.midi && !pad.midi, "a frozen MIDI track plays its freeze audio");
    assert!(pad.fx.is_empty(), "a frozen track's devices are in its audio");
    assert_eq!(keys.fx.iter().map(|f| (f.plugin.as_str(), f.inst)).collect::<Vec<_>>(), [("VST3:ABCDEF019182FAEB5541447855333933", true), ("AU:aufx:nbeq:appl", false)]);
    use base64::Engine as _;
    let state = base64::engine::general_purpose::STANDARD.decode(keys.fx[0].state.as_deref().unwrap()).unwrap();
    assert_eq!(state, [b"DBV3".as_slice(), &4u32.to_le_bytes(), &[1, 2, 3, 4], &1u32.to_le_bytes(), &[0xff]].concat(), "processor and controller state");
    let eq = &keys.fx[1];
    assert_eq!(eq.params.get("1000"), Some(&0.0), "band 1 on");
    assert!((eq.params["3000"] - (1000.0 - 10.0) / 23510.0).abs() < 1e-9 && (eq.params["4000"] - 102.0 / 120.0).abs() < 1e-9);
    assert_eq!(eq.params.get("1001"), Some(&1.0), "band 2 off");
    assert!(s.auto_lanes.iter().any(|l| l.node == keys.id && l.target.ends_with(":7")), "the plug-in parameter's automation");
    assert!(s.auto_lanes.iter().any(|l| l.node == drums.id && l.target == "vol"), "volume automation");

    let clips = |t: &project::types::Track| s.clips.iter().filter(|c| c.span.t == t.id).cloned().collect::<Vec<_>>();
    let dc = clips(drums);
    let loops: Vec<_> = dc.iter().filter(|c| c.name == "Loop").collect();
    assert_eq!(loops.len(), 1, "a looping clip stays one clip");
    let (a, n) = loops[0].ml.expect("its loop");
    // 8 beats from the start marker at 2 of a 4-beat loop: 2 + 4 + 2 beats, so twice the loop's source in all.
    assert!(((loops[0].span.o - a) - n / 2.0).abs() <= 1.0, "starts halfway into the loop");
    assert!((loops[0].span.n - 2.0 * n).abs() <= 2.0, "plays the loop's length twice");
    assert_eq!(loops[0].span.s, 4.0 * 960.0);
    assert!((loops[0].gain_db - -6.02).abs() < 0.01, "clip gain");
    assert!(loops[0].fades.is_some(), "the fade in");
    assert_eq!(dc.iter().filter(|c| c.name == "Moved").count(), 1, "found by name");
    assert!(dc.iter().any(|c| c.name == "Take clip" && c.lane.is_some()), "the take lane's clip");
    assert!(!drums.lanes.is_empty() && drums.lanes[0].name == "Take 1");
    let kc = clips(keys);
    assert_eq!(kc.len(), 1);
    let notes = kc[0].notes.clone().unwrap();
    assert_eq!(notes.len(), 4, "a 2-beat loop over 4 beats plays its notes twice");
    assert!(notes.iter().any(|n| n.p == 64 && n.c == Some(0.5)), "chance");
    assert_eq!(clips(pad).len(), 1, "the freeze audio");

    assert_eq!(s.markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Chorus"]);
    assert_eq!(s.session.scenes.len(), 1, "only the scene with a clip");
    assert_eq!(s.session.clips.len(), 1);
    assert_eq!(s.grooves.len(), 1);
    assert!(root.join("Night Set/Audio Files/beat.wav").is_file());
}

#[test]
fn something_that_isnt_a_live_set_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("x.als");
    std::fs::write(&f, b"<Project/>").unwrap();
    assert_eq!(import_new(&f, dir.path()).unwrap_err().to_string(), "That isn't an Ableton Live Set.");
}

/// Opens every set in `TOGEDA_ALS_DIR` (a developer's own sets, never in the repo) and prints each report.
#[test]
#[ignore]
fn sets_in_a_folder_open() {
    let Some(dir) = std::env::var_os("TOGEDA_ALS_DIR") else { return };
    let out = tempfile::tempdir().unwrap();
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "als")).collect();
    files.sort();
    for f in files {
        match import_new(&f, out.path()) {
            Ok(r) => println!("{}: {}", f.display(), r.line()),
            Err(e) => println!("{}: ERROR {e}", f.display()),
        }
    }
}

#[test]
fn an_instrument_rack_with_chains_side_by_side_opens_as_a_group_of_tracks() {
    let branch = |id: u32, name: &str, lo: u32, hi: u32, vol: f64| format!(
        r#"<InstrumentBranch Id="{id}"><Name>{}{}</Name><DeviceChain><MidiToAudioDeviceChain Id="0"><Devices>{}</Devices></MidiToAudioDeviceChain></DeviceChain>{}<MixerDevice>{}<Volume><Manual Value="{vol}" /></Volume><Panorama><Manual Value="0" /></Panorama></MixerDevice><ZoneSettings><KeyRange><Min Value="{lo}" /><Max Value="{hi}" /></KeyRange><VelocityRange><Min Value="1" /><Max Value="127" /></VelocityRange></ZoneSettings></InstrumentBranch>"#,
        v("EffectiveName", name), v("UserName", ""), vst3_instrument(), v("IsSoloed", false), manual("Speaker", true, 700 + id));
    let rack = format!(r#"<InstrumentGroupDevice Id="0">{}{}<Branches>{}{}</Branches></InstrumentGroupDevice>"#,
        manual("On", true, 698), v("UserName", "Split Keys"), branch(0, "Low", 0, 59, 0.5), branch(1, "High", 60, 127, 1.0));
    let clip = midi_clip(0.0, 2.0, &(key_track(48, &[(0.0, 1.0, 100.0, 1.0)]) + &key_track(72, &[(1.0, 0.5, 100.0, 1.0)])));
    let keys = track("MidiTrack", 11, "Keys", &v("TrackGroupId", -1),
        &format!(r#"{}<DeviceChain><Devices>{rack}{}</Devices></DeviceChain><MainSequencer><ClipTimeable><ArrangerAutomation><Events>{clip}</Events></ArrangerAutomation></ClipTimeable></MainSequencer>"#,
            mixer(1.0, 0.25, 200, ""), eq8()));
    let main = format!(r#"<MainTrack><DeviceChain><Mixer>{}{}{}</Mixer><DeviceChain><Devices /></DeviceChain></DeviceChain></MainTrack>"#,
        manual("Volume", 1.0, 601), manual("Tempo", 120, 600), manual("TimeSignature", 201, 602));
    let xml = format!(r#"<?xml version="1.0" encoding="UTF-8"?><Ableton MajorVersion="5" MinorVersion="12.0_12049" Creator="Ableton Live 12.1"><LiveSet><Tracks>{keys}</Tracks>{main}</LiveSet></Ableton>"#);
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("Rack.als");
    let mut gz = flate2::write::GzEncoder::new(std::fs::File::create(&f).unwrap(), flate2::Compression::default());
    gz.write_all(xml.as_bytes()).unwrap();
    gz.finish().unwrap();
    let r = import_new(&f, dir.path()).unwrap();
    assert!(r.line().contains("each plays as its own track in the group Keys"), "{}", r.line());

    let d = EditDoc::open(&r.file, "t").unwrap();
    let s = d.song();
    let by = |n: &str| s.tracks.iter().find(|t| t.name == n).unwrap_or_else(|| panic!("no {n}"));
    let (g, low, high) = (by("Keys"), by("Low"), by("High"));
    assert!(g.group && (g.pan - 0.25).abs() < 1e-9, "the track is a group with its mixer");
    assert_eq!(g.fx.iter().map(|f| f.plugin.as_str()).collect::<Vec<_>>(), ["AU:aufx:nbeq:appl"], "what comes after the rack stays on the group");
    for t in [low, high] {
        assert!(t.midi && t.parent.as_deref() == Some(g.id.as_str()));
        assert_eq!(t.fx.len(), 1);
        assert!(t.fx[0].inst);
    }
    assert!((low.volume_db - -6.02).abs() < 0.01 && high.volume_db.abs() < 0.01, "each chain's volume");
    let notes = |t: &project::types::Track| s.clips.iter().filter(|c| c.span.t == t.id).flat_map(|c| c.notes.clone().unwrap_or_default()).map(|n| n.p).collect::<Vec<_>>();
    assert_eq!(notes(low), [48], "the low chain's key zone");
    assert_eq!(notes(high), [72], "the high chain's key zone");
}

#[test]
fn a_plug_in_this_mac_doesnt_have_comes_in_bypassed() {
    use crate::dawproject::read::{Plan, PlanFx, PlanTrack};
    let fx = |p: &str, n: &str| PlanFx { key: n.into(), plugin: p.into(), name: n.into(), ..Default::default() };
    let mut plan = Plan { tracks: vec![PlanTrack { fx: vec![fx("VST3:AA00", "Console 1"), fx("VST3:bb11", "Pro-Q"), fx("AU:aufx:dely:appl", "AUDelay"), fx("AU:aufx:abcd:Xyzw", "Other AU")], ..Default::default() }], ..Default::default() };
    let here = Installed { vst3: Some(["BB11".to_string()].into_iter().collect()), au: None };
    assert_eq!(bypass_missing(&mut plan, &here), ["Console 1"]);
    let b: Vec<bool> = plan.tracks[0].fx.iter().map(|f| f.bypass).collect();
    assert_eq!(b, [true, false, false, false], "only what's known to be missing; an AU it can't tell about stays on");
}

#[test]
fn a_set_naming_a_file_that_isnt_audio_never_reads_it() {
    assert!(!audio_name("/Users/x/.ssh/id_rsa"));
    assert!(audio_name("/a/Kick.WAV"));
    assert!(!looks_like_audio(b"-----BEGIN OPENSSH PRIVATE KEY-----"));
    assert!(looks_like_audio(&wav(10, 48000)));
}

#[test]
fn a_plug_in_the_scan_once_saw_but_that_was_removed_counts_as_missing() {
    let dir = tempfile::tempdir().unwrap();
    let here = dir.path().join("Here.vst3");
    std::fs::create_dir(&here).unwrap();
    let scan = serde_json::json!({ "bundles": {
        here.to_str().unwrap(): { "classes": [{ "uid": "aa11" }] },
        "/Library/Audio/Plug-Ins/VST3/Gone.vst3": { "classes": [{ "uid": "BB22" }] } } });
    let uids = Installed::vst3_uids(&scan);
    assert!(uids.contains("AA11") && !uids.contains("BB22"), "{uids:?}");
}
