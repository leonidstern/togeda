//! Writes a small made-up project folder (a .togeda and real WAV files in Audio Files) to open with gpui-timeline.
//! Usage: mkproject <dir> [name]
//!        mkproject <dir> --demo     (the Demo Song a first launch makes, editor_core::demo)
//!        mkproject <dir> --demo --tempo  (the same with a ramp up to 132 at bar 9, a step to 100 at bar 17 and a 7/8
//!                                         bar at 13: Song Tempo and the signature strip in shots)
//!        mkproject <dir> --stress   (the Demo Song with real-world long names and many plug-ins, for visual checks)
//!        mkproject <dir> --hostile  (the stress project grown to a real session's size, 50 tracks and about 500 clips,
//!                                    made to break the UI: tiny and very long clips, missing audio and plug-ins,
//!                                    a tempo ramp from 20 to 999, 7/8, nested groups; agentic UI testing option 11)
//!        mkproject <dir> --big 100x50   (the benches' big project: tracks x clips of 2 s each, one made-up file; no
//!                                        audio, for edit, read and drawing costs; web/scripts/perf-native.mjs)
//!        mkproject <dir> --chat 1000    (the Demo Song with that many Chat messages: threads on the project, on
//!                                        tracks' bars and on clips, two of five a reply; the Chat's frame bench)
//!        mkproject <dir> --cards 12     (the Demo Song with that many plug-ins on Main, 24 named parameters each, so
//!                                        Track View draws full cards with no engine; the Track View frame bench)
//!        mkproject <dir> --views        (the view benches' project: 32 MIDI tracks x 16 scenes, every slot a clip, and
//!                                        "Roll", one MIDI clip of 20,000 notes; web/scripts/perf-native.mjs)
fn main() -> anyhow::Result<()> {
    let mut a = std::env::args().skip(1);
    let dir = a.next().ok_or_else(|| anyhow::anyhow!("usage: mkproject <dir> [name | --demo | --big TxC]"))?;
    let name = a.next().unwrap_or_else(|| "Viewer Demo".into());
    let file = if name == "--demo" {
        let file = editor_core::demo::create(std::path::Path::new(&dir))?;
        if a.next().as_deref() == Some("--tempo") { demo_tempo(&file)?; }
        file
    } else if name == "--big" {
        let dims = a.next().unwrap_or_else(|| "100x50".into());
        let (t, c) = dims.split_once('x').and_then(|(t, c)| Some((t.parse::<usize>().ok()?, c.parse::<usize>().ok()?))).ok_or_else(|| anyhow::anyhow!("--big TxC, such as 100x50"))?;
        big(std::path::Path::new(&dir), t, c)?
    } else if name == "--views" {
        views(std::path::Path::new(&dir))?
    } else if name == "--chat" {
        let n = a.next().and_then(|n| n.parse().ok()).unwrap_or(1000);
        chat(std::path::Path::new(&dir), n)?
    } else if name == "--cards" {
        let n = a.next().and_then(|n| n.parse().ok()).unwrap_or(12);
        cards(std::path::Path::new(&dir), n)?
    } else if name == "--stress" {
        stress(std::path::Path::new(&dir))?
    } else if name == "--hostile" {
        hostile(std::path::Path::new(&dir))?
    } else {
        gpui_timeline::fixture::make_project(std::path::Path::new(&dir), &name)?.togeda
    };
    println!("{}", file.display());
    Ok(())
}

/// `--chat N`: the Demo Song with `n` Chat messages, as a long-running project collects: three of five start a thread
/// (on the project, a track's bars or a clip), the rest answer the thread before; every twentieth thread resolved.
fn chat(root: &std::path::Path, n: usize) -> anyhow::Result<std::path::PathBuf> {
    use project::edit::{Editor, Env};
    let file = editor_core::demo::create(root)?;
    let mut ed = Editor::open(&file, "bench", Env::real())?;
    let song = ed.song();
    let tracks: Vec<String> = song.tracks.iter().map(|t| t.id.clone()).collect();
    let clips: Vec<String> = song.clips.iter().map(|c| c.id.clone()).collect();
    drop(song);
    let bar = 4.0 * project::PPQ;
    let (mut threads, mut made) = (Vec::<String>::new(), 0);
    while made < n {
        let k = made % 5;
        if k < 3 || threads.is_empty() {
            let i = threads.len();
            let anchor = match i % 3 {
                0 => serde_json::json!({ "k": "song" }),
                1 if !tracks.is_empty() => serde_json::json!({ "k": "time", "track": tracks[i % tracks.len()], "s": (i % 64) as f64 * bar, "e": ((i % 64) + 2) as f64 * bar }),
                _ if !clips.is_empty() => serde_json::json!({ "k": "clip", "clip": clips[i % clips.len()], "dt": 0, "dl": null }),
                _ => serde_json::json!({ "k": "song" }),
            };
            let body = format!("Note {}: the chorus lift feels late here, try the snare a little earlier and bring the pad down under the vocal.", i + 1);
            if let Some(id) = ed.add_comment(&anchor, &body, &[], None) {
                if i % 20 == 19 { ed.resolve_comment(&id); }
                threads.push(id);
            }
        } else {
            let t = threads[threads.len() - 1].clone();
            ed.reply(&t, &format!("Answer {}: agreed, moved it and it sits better now.", made + 1), &[]);
        }
        made += 1;
    }
    let parts = project::file::read_parts(&file)?;
    let at = ed.now();
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Demo Song"), at, Default::default(), vec![])?;
    Ok(file)
}

/// `--cards N`: the Demo Song with `n` made-up plug-ins on Main, each with 24 parameters' names, values and shown
/// words kept in the project (what a plug-in's window leaves), so a click on Main shows full cards in Track View with no
/// engine running.
fn cards(root: &std::path::Path, n: usize) -> anyhow::Result<std::path::PathBuf> {
    use project::edit::{Editor, Env, NewFx};
    let file = editor_core::demo::create(root)?;
    let mut ed = Editor::open(&file, "bench", Env::real())?;
    let song = ed.song();
    let main = song.main.as_ref().map(|t| t.id.clone()).or(song.master_id.clone()).unwrap_or_else(|| "master".into());
    drop(song);
    let names = ["Gain", "Threshold", "Ratio", "Attack", "Release", "Knee", "Makeup", "Mix", "Low Freq", "Low Gain", "Mid Freq",
        "Mid Gain", "Mid Q", "High Freq", "High Gain", "Drive", "Tone", "Width", "Pre-Delay", "Decay", "Damping", "Size", "Output", "Bypass"];
    let units = ["dB", "dB", ":1", "ms", "ms", "dB", "dB", "%", "Hz", "dB", "Hz", "dB", "", "Hz", "dB", "%", "", "%", "ms", "s", "%", "%", "dB", ""];
    for i in 0..n {
        let key = format!("c{i}");
        let plugin = format!("cards.{key}");
        ed.add_fx(&main, &NewFx { key: key.clone(), plugin: plugin.clone(), name: format!("Channel Strip {}", i + 1), vendor: "Bench Audio".into(), format: "VST3".into(), inst: false }, true);
        let mut info = vec![];
        let mut params = std::collections::BTreeMap::new();
        for (j, (nm, u)) in names.iter().zip(units).enumerate() {
            let v = ((i * 7 + j * 3) % 20) as f64 / 20.0;
            let id = format!("p{j}");
            let mut p = serde_json::json!({"id": id, "name": nm, "unit": u, "text": format!("{:.1}", v * 10.0)});
            if *nm == "Bypass" { p["steps"] = 2.into(); }
            info.push(p);
            ed.set_fx_param(&main, &key, &id, v, true);
            params.insert(id, v);
        }
        ed.set_fx_window_state(&main, &key, &plugin, None, &serde_json::Value::Array(info), &params);
    }
    let parts = project::file::read_parts(&file)?;
    let at = ed.now();
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Demo Song"), at, Default::default(), vec![])?;
    Ok(file)
}

/// `--demo --tempo`: a ramp, a step and a 7/8 bar in the Demo Song.
fn demo_tempo(file: &std::path::Path) -> anyhow::Result<()> {
    use project::edit::{Editor, Env, TempoPut};
    let mut ed = Editor::open(file, "demo", Env::real())?;
    let bar = 4.0 * 960.0;
    ed.edit_tempo(&[TempoPut { id: None, tick: Some(8.0 * bar), bpm: Some(132.0), ramp: Some(true) }, TempoPut { id: None, tick: Some(16.0 * bar), bpm: Some(100.0), ramp: Some(false) }], &[])?;
    ed.edit_sigs(&[(None, 12.0, 7.0, 8), (None, 14.0, 4.0, 4)], &[]);
    let parts = project::file::read_parts(file)?;
    let at = ed.now();
    ed.save(file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Demo Song"), at, Default::default(), vec![])?;
    Ok(())
}

/// `tracks` tracks of `clips` clips each, two seconds long with a second between them, all playing one made-up file.
fn big(root: &std::path::Path, tracks: usize, clips: usize) -> anyhow::Result<std::path::PathBuf> {
    use project::edit::{Editor, Env, NewClip};
    let file = editor_core::projects::create(root, Some(&format!("Big {tracks}x{clips}")))?;
    let mut ed = Editor::open(&file, "bench", Env::real())?;
    let blob = "b".repeat(64);
    let rate = 48000.0;
    let tick_per_s = 960.0 * ed.song().bpm.max(1.0) / 60.0;
    ed.tx("Big project", |e| {
        let first: Vec<String> = e.song().tracks.iter().map(|t| t.id.clone()).collect();
        for i in 0..tracks {
            let id = match first.get(i) { Some(id) if i == 0 => id.clone(), _ => e.add_track(&format!("Track {}", i + 1), Some(project::next_color(i)), None) };
            for k in 0..clips {
                e.add_clip(NewClip::audio(&id, (k as f64 * 3.0 * tick_per_s).round(), &blob, 2.0 * rate, &format!("Clip {}.{}", i + 1, k + 1)), false);
            }
        }
    });
    let parts = project::file::read_parts(&file)?;
    let at = ed.now();
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Big"), at, Default::default(), vec![])?;
    Ok(file)
}

/// `--views`: Session View with a full grid (32 MIDI tracks x 16 scenes, a 16-note clip in every slot) and "Roll", a
/// MIDI track whose one clip holds 20,000 notes (a dense film cue's worth), for the Session View and piano roll frames.
fn views(root: &std::path::Path) -> anyhow::Result<std::path::PathBuf> {
    use project::edit::{Editor, Env};
    let file = editor_core::projects::create(root, Some("Views"))?;
    let mut ed = Editor::open(&file, "bench", Env::real())?;
    let note = |p: i64, t: f64, d: f64, v: i64| project::types::Note { id: String::new(), p, t, d, v, lk: false, c: None, r: None, off: false, op: None };
    ed.tx("Views", |e| {
        // Roll first, so it is on screen in the arrangement.
        let roll = e.add_midi_track("Roll", Some(project::next_color(3)), None);
        // 20,000 notes over 625 bars, one every 32nd, pitches over five octaves.
        let notes: Vec<(i64, f64, f64, i64)> = (0..20_000).map(|j| (36 + ((j * 7) % 60) as i64, j as f64 * 120.0, 110.0, 40 + (j % 80) as i64)).collect();
        e.add_midi_clip(&roll, 0.0, 20_000.0 * 120.0, Some("Roll"), &notes, None, false);
        let scenes: Vec<String> = (0..16).map(|k| e.add_scene(&format!("Scene {}", k + 1), None, false)).collect();
        for i in 0..32 {
            let t = e.add_midi_track(&format!("Part {}", i + 1), Some(project::next_color(i)), None);
            for (k, sc) in scenes.iter().enumerate() {
                let notes: Vec<project::types::Note> = (0..16).map(|j| note(48 + ((i * 7 + j * 5 + k) % 24) as i64, j as f64 * 240.0, 200.0, 64 + (j % 4) as i64 * 16)).collect();
                e.add_slot_midi(&t, sc, 4.0 * 960.0, &format!("Clip {}.{}", i + 1, k + 1), &notes, None, false);
            }
        }
    });
    let parts = project::file::read_parts(&file)?;
    let at = ed.now();
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Views"), at, Default::default(), vec![])?;
    Ok(file)
}

/// The Demo Song with what real sessions have: long clip, section, return, scene and plug-in names, a dozen plug-ins on
/// a track and on Main, and session clips. For layout checks (`shots`): text that wraps, clips and cards that overflow.
fn stress(root: &std::path::Path) -> anyhow::Result<std::path::PathBuf> {
    use project::edit::{ClipFields, Editor, Env, NewFx};
    let file = editor_core::demo::create(root)?;
    let mut ed = Editor::open(&file, "gpui", Env::real())?;
    let fx = |key: &str, name: &str, vendor: &str| NewFx { key: key.into(), plugin: format!("stress.{key}"), name: name.into(), vendor: vendor.into(), format: "VST3".into(), inst: false };
    ed.tx("Stress", |e| {
        let song = e.song();
        let id = |n: &str| song.tracks.iter().find(|t| t.name == n).map(|t| t.id.clone()).unwrap_or_default();
        let (vocals, bass) = (id("Vocals"), id("Bass"));
        let main = song.main.as_ref().map(|t| t.id.clone()).or(song.master_id.clone()).unwrap_or_else(|| "master".into());
        let names = [("FabFilter Pro-Q 4", "FabFilter"), ("CLA-2A Compressor / Limiter Stereo", "Waves Audio Ltd."),
            ("Soundtoys EchoBoy Jr.", "Soundtoys"), ("ValhallaVintageVerb", "Valhalla DSP, LLC"), ("UAD Pultec EQP-1A Program Equalizer", "Universal Audio, Inc."),
            ("Decapitator", "Soundtoys"), ("Pro-DS", "FabFilter"), ("Ozone 11 Imager", "iZotope"), ("Neutron 4 Transient Shaper", "iZotope"),
            ("H-Delay Hybrid Delay Stereo", "Waves Audio Ltd."), ("Little AlterBoy", "Soundtoys"), ("SPL Transient Designer Plus", "Plugin Alliance")];
        for (i, (n, v)) in names.iter().enumerate() { e.add_fx(&vocals, &fx(&format!("v{i}"), n, v), false); }
        for (i, (n, v)) in names.iter().take(6).enumerate() { e.add_fx(&main, &fx(&format!("m{i}"), n, v), false); }
        e.add_fx(&bass, &fx("b0", "Kontakt 7 Multi-Output (16 Stereo Outs) with a very long name", "Native Instruments GmbH"), false);
        for c in song.clips.iter().filter(|c| c.span.t == bass || c.span.t == vocals) {
            e.set_clip(&c.id, ClipFields { name: Some(format!("{} Comp Take 7 Final Final v3 (Edited, Tuned) 2026-11-28.wav", c.name)), ..Default::default() });
        }
        for m in song.markers.iter() {
            let long = format!("{} with Risers, Filter Sweep and the Big Drop @dark, sparse, only the pad and a far away vocal", m.name);
            e.rename_marker_typed(&m.id, &long);
        }
        e.add_return("Long Hall Reverb (Plate, Pre-Delay 1/16)");
        e.add_return("Slap Delay");
        for n in ["Breakdown with Half-Time Drums and Filtered Keys", "Drop", "Outro (Fade to Silence over Eight Bars)"] { e.add_scene(n, None, false); }
    });
    ed.commit();
    let parts = project::file::read_parts(&file)?;
    let at = ed.now();
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Demo Song"), at, std::collections::BTreeMap::new(), vec![])?;
    Ok(file)
}

/// The stress project grown to 50 tracks and about 500 clips (Leo 2026-12-04: UI tests use a real session's size,
/// 5,000 clips only in perf benches), with what breaks layouts and hit tests: names in many scripts and very long,
/// clips one frame long and an hour long, clips playing audio that isn't there, a plug-in that isn't installed, a
/// tempo ramp from 20 to 999 BPM, a 7/8 bar, nested groups and a muted, hidden mix. Seeded: the same file every time.
fn hostile(root: &std::path::Path) -> anyhow::Result<std::path::PathBuf> {
    use project::edit::{ClipFields, Editor, Env, NewClip, NewFx, TempoPut, TrackFields};
    let file = stress(root)?;
    let mut ed = Editor::open(&file, "gpui", Env::real())?;
    let mut seed: u64 = 0x5eed_1234;
    let mut rnd = move |n: u64| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) % n.max(1) };
    let names = ["Kick In", "Kick Out", "Snare Top (Bottom Mic Flipped, −3 dB)", "Hi-Hat", "OH L", "OH R", "Room Mono Crushed",
        "Bass DI", "Bass Amp SVT 8x10", "Gtr 1 — Clean Strat Neck Pickup Through a Twin Reverb, Room Mic Blend", "Gtr 2", "Gtr 3 Solo",
        "Keys", "Rhodes Mk I", "Wurli", "Organ (Leslie Fast)", "Synth Pad", "Arp", "Strings Hi", "Strings Lo", "Brass", "Lead Vox",
        "Dbl Vox", "Harmony 1", "Harmony 2", "Ad Libs", "BGV Stack", "Choir", "Perc", "Shaker", "Tamb", "Claps", "FX Riser",
        "FX Downer", "Ambience", "Dialogue A", "Dialogue B", "Foley Footsteps", "ボーカル", "Гитара", "صوت", "🎸 Fuzz", "x",
        "A Track Whose Name Goes On and On Without Ever Stopping to Breathe or Let the Header Rest"];
    let have: Vec<(String, f64)> = ed.song().clips.iter().filter_map(|c| c.blob.clone().map(|b| (b, (c.span.o + c.span.n).max(1.0)))).collect();
    let rate = 48000.0;
    let tick_per_s = 960.0 * ed.song().bpm.max(1.0) / 60.0;
    ed.tx("Hostile", |e| {
        let before = e.song().tracks.len();
        let mut ids = vec![];
        for (i, n) in names.iter().enumerate().take(50usize.saturating_sub(before)) {
            let id = e.add_track(n, Some(project::next_color(i)), None);
            // About ten clips a track: mostly a few seconds, some a frame long, one an hour; a third play missing audio.
            let mut at = (rnd(8) as f64) * tick_per_s;
            for k in 0..(8 + rnd(5)) {
                let secs = match rnd(20) { 0 => 1.0 / rate, 1 => 3600.0, 2..=4 => 0.05, _ => 1.0 + rnd(12) as f64 };
                let (blob, len) = match (rnd(3), have.get(rnd(have.len() as u64) as usize)) {
                    (0, _) | (_, None) => ("f".repeat(64), secs * rate),
                    (_, Some((b, l))) => (b.clone(), (secs * rate).min(*l)),
                };
                e.add_clip(NewClip::audio(&id, at.round(), &blob, len.max(1.0), &format!("{n} {}", k + 1)), false);
                at += (secs.min(30.0) + rnd(4) as f64) * tick_per_s;
            }
            ids.push(id);
        }
        // A plug-in that isn't on this computer, on a track and on Main.
        let missing = NewFx { key: "gone".into(), plugin: "not.installed.Plugin".into(), name: "Plug-in That Isn't Installed".into(), vendor: "Gone Audio".into(), format: "AU".into(), inst: false };
        if let Some(id) = ids.first() { e.add_fx(id, &missing, false); }
        // Nested groups, a muted track and a quiet one.
        if ids.len() > 8 {
            if let Some(inner) = e.group_tracks(&ids[0..3], "Kick and Snare", false) {
                let mut outer = vec![inner];
                outer.extend(ids[3..7].iter().cloned());
                e.group_tracks(&outer, "Drums Bus (Everything Hit With a Stick)", true);
            }
            e.set_track(&ids[8], TrackFields { mute: Some(true), volume_db: Some(-70.0), ..Default::default() });
        }
    });
    ed.commit();
    // What each feature's monkey needs to find (Leo 2026-12-04, "lots of monkey cases … for each feature"): a MIDI
    // track with notes at the keyboard's ends, one-tick and bar-long notes and chords, take lanes, automation with
    // jumps, and sections with long names close together.
    let bar = 4.0 * 960.0;
    ed.tx("Hostile features", |e| {
        let midi = e.add_midi_track("Synth Lead MIDI (Velocity Layers, Mod Wheel Swells)", Some(project::next_color(3)), None);
        for k in 0..8 {
            let mut notes = vec![];
            for j in 0..(4 + rnd(12)) {
                let pitch = match rnd(10) { 0 => 0, 1 => 127, _ => 36 + rnd(48) as i64 };
                let len = match rnd(6) { 0 => 1.0, 1 => bar, _ => 240.0 * (1 + rnd(4)) as f64 };
                notes.push((pitch, (j as f64) * 240.0, len, 1 + rnd(127) as i64));
            }
            notes.push((60, 0.0, 960.0, 100)); notes.push((64, 0.0, 960.0, 100)); notes.push((67, 0.0, 960.0, 100));
            e.add_midi_clip(&midi, (k as f64) * 2.0 * bar, bar * (1 + rnd(2)) as f64, Some(&format!("Lead {}", k + 1)), &notes, None, false);
        }
        if let Some(t) = e.song().tracks.iter().find(|t| t.name == "Lead Vox").map(|t| t.id.clone()) {
            if let Some((blob, len)) = have.first().cloned() {
                let pass = |n: f64| project::edit::TakePass { tick: 4.0 * bar, offset: 0.0, frames: len.min(8.0 * rate) * n, whole: true };
                e.add_takes(&t, &blob, "Lead Vox Take", "gpui", "mic", &[pass(1.0), pass(0.5), pass(1.0)], false);
            }
            let pts: Vec<project::edit::auto::AutoPut> = (0..24).map(|i| project::edit::auto::AutoPut { id: None, tick: i as f64 * bar / 2.0, v: if i % 3 == 0 { 0.0 } else { (i % 7) as f64 / 7.0 }, sub: None }).collect();
            e.edit_auto(&t, "volume", &[], &pts);
        }
        for (i, n) in ["Intro", "Verse 1 (Sparse, Just Keys and the Whispered Vocal)", "Pre", "Chorus", "Ch", "Bridge @dark, half-time", "Outro"].iter().enumerate() {
            e.add_marker(i as f64 * 3.0 * bar + if i == 4 { -bar / 4.0 } else { 0.0 }, n);
        }
    });
    ed.commit();
    // A big synth whose choices are long (the truncation rules, Leo 2026-12-07: a Bank preset on a card knob read
    // "…om The Next Ro…"): its saved parameter list, as the plug-in reported it, so Track View shows the knobs with no
    // Togeda app running.
    if let Some(t) = ed.song().tracks.iter().find(|t| t.name.starts_with("Synth Lead MIDI")).map(|t| t.id.clone()) {
        let synth = NewFx { key: "synth".into(), plugin: "AU:Hostile Audio:Very Long Synth".into(), name: "Very Long Synth Name With a Multi Setup".into(), vendor: "Hostile Audio".into(), format: "AU".into(), inst: true };
        ed.tx("Add Plug-in", |e| { e.add_fx(&t, &synth, false); });
        let p = |id: &str, name: &str, unit: &str, text: &str, steps: i64, v: f64| project::edit::FxParam { id: id.into(), name: name.into(), unit: unit.into(), text: text.into(), steps, v };
        let params = [
            // Choices a plug-in reports as plain knobs with words (a Bank turned like any knob), so the card draws
            // knob cells; Voice Mode stays a list.
            p("bank", "Bank", "", "Sounds From The Next Room", 0, 0.3),
            p("patch", "Patch", "", "Warm Analog Pad With a Slow Filter Sweep", 0, 0.6),
            p("cutoff", "Filter Cutoff Frequency", "Hz", "12500.0", 0, 0.8),
            p("level", "Output Level", "dB", "-12.5", 0, 0.7),
            p("mode", "Voice Mode", "", "Polyphonic Legato Glide", 0, 0.5),
            p("attack", "Amp Envelope Attack Time", "ms", "1250", 0, 0.4),
            p("mix", "Reverb Mix", "%", "35", 0, 0.35),
            p("file", "Sample", "", "Felt Piano Close Mic Layer 3 Velocity 127.wav", 0, 0.1),
        ];
        ed.set_fx_state(&t, "synth", "AU:Hostile Audio:Very Long Synth", "", &params);
        ed.commit();
    }
    // A plug-in of five knobs (the card's big knobs, as in Leo's screenshot), one turning through presets by name.
    if let Some(t) = ed.song().tracks.iter().find(|t| t.name == "Choir").map(|t| t.id.clone()) {
        let plug = NewFx { key: "texture".into(), plugin: "AU:Hostile Audio:Texture Box".into(), name: "Texture Box".into(), vendor: "Hostile Audio".into(), format: "AU".into(), inst: false };
        ed.tx("Add Plug-in", |e| { e.add_fx(&t, &plug, false); });
        let p = |id: &str, name: &str, unit: &str, text: &str, v: f64| project::edit::FxParam { id: id.into(), name: name.into(), unit: unit.into(), text: text.into(), steps: 0, v };
        let params = [
            p("bank", "Bank", "", "Sounds From The Next Room", 0.3),
            p("texture", "Texture Amount", "%", "100", 0.9),
            p("level", "Output Level", "dB", "-12.5", 0.7),
            p("freq", "Frequency", "Hz", "12500.0", 0.8),
            p("file", "Source", "", "Felt Piano Close Mic Layer 3 Velocity 127.wav", 0.1),
        ];
        ed.set_fx_state(&t, "texture", "AU:Hostile Audio:Texture Box", "", &params);
        ed.commit();
    }
    // A tempo ramp from 20 up to 999 BPM over bars 9 to 17, and a 7/8 bar.
    ed.set_tempo(20.0, 0.0);
    let _ = ed.edit_tempo(&[TempoPut { id: None, tick: Some(8.0 * 4.0 * 960.0), bpm: Some(20.0), ramp: Some(true) }, TempoPut { id: None, tick: Some(16.0 * 4.0 * 960.0), bpm: Some(999.0), ramp: Some(false) }], &[]);
    ed.edit_sigs(&[(None, 20.0, 7.0, 8)], &[]);
    ed.commit();
    // Recorded files' time stamps (BWF), so Spot to Original Time Stamp has clips to put back: each file recorded
    // a few seconds into the session.
    let files: Vec<String> = ed.song().files.iter().map(|f| f.hash.clone()).collect();
    for (i, h) in files.iter().enumerate() { ed.set_file_stamp(h, 4.0 + i as f64 * 3.0, false); }
    ed.commit();
    // Clip gain on every seventh clip (−4.5 dB), so Reset Clip Gain has something to reset.
    let gained: Vec<String> = ed.song().clips.iter().step_by(7).map(|c| c.id.clone()).collect();
    ed.tx("Clip gain", |e| for id in &gained { e.set_clip(id, ClipFields { gain_db: Some(-4.5), ..Default::default() }); });
    ed.commit();
    // A real session's agent history (o11 Spot has hundreds): 500 of Claude's edits, a clip's gain each, under their
    // own command lines, so the Chat's first open has every one's bars to find (speed pick 2, 2026-12-05).
    let clips: Vec<String> = ed.song().clips.iter().take(500).map(|c| c.id.clone()).collect();
    for (i, id) in clips.iter().enumerate() {
        ed.doc.set_next_commit_message(&format!("Claude: clip {id} --gain -{}.{}", i % 9, i % 7));
        ed.tx("Agent edit", |e| e.set_clip(id, ClipFields { gain_db: Some(-((i % 9) as f64) - 0.5), ..Default::default() }));
        ed.commit();
    }
    // An agent's edit, named as the CLI names its commits (`<agent>: <command line>`), so Revert Last Agent Edit and the
    // Chat's agent rows have one to act on.
    if let Some(t) = ed.song().tracks.iter().find(|t| t.name == "Bass DI").map(|t| t.id.clone()) {
        ed.doc.set_next_commit_message("Claude: mix \"Bass DI\" --volume -6");
        ed.tx("Agent edit", |e| e.set_track(&t, TrackFields { volume_db: Some(-6.0), ..Default::default() }));
        ed.commit();
    }
    // A picture, so its track, window and commands are there to reach: a stand-in file in Picture/ (shots draws its
    // frames from TOGEDA_FAKE_PICTURE, no AVFoundation), 2 minutes of 1080p at 23.976 from 01:00:00:00, five cuts.
    let pic = file.parent().unwrap().join("Picture");
    std::fs::create_dir_all(&pic)?;
    std::fs::write(pic.join("Reel 1 v3.mp4"), b"hostile picture")?;
    let v = serde_json::json!({"id": "r1v3", "name": "Reel 1 v3.mp4", "size": 15, "dur": 120.0, "w": 1920, "h": 1080, "tc": 86400, "by": "gpui"});
    ed.set_video(Some(&v), Some((24000.0 / 1001.0, false)));
    ed.set_video_cuts("r1v3", &[3.2, 7.9, 12.4, 19.0, 27.5]);
    ed.commit();
    let parts = project::file::read_parts(&file)?;
    let at = ed.now();
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Demo Song"), at, std::collections::BTreeMap::new(), vec![])?;
    Ok(file)
}
