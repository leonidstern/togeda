//! A project's snapshot input from the full reader and the timeline view, shared by the app (editor_core) and the
//! `togeda` command line, so both hand the engine the same bytes.
use crate::SnapshotInput;
use std::collections::HashMap;
use togeda_project::types::{fx_off, quiet_pitches};
use togeda_project::{Project, Song};

/// What the engine plays of a project as it stands (`Engine.fill`): the timeline view through the adapter, then what
/// the full reader knows and the adapter's small `Project` doesn't (fader, pan, switches; each clip's source offset and
/// exact length, gain and mute, fades, notes as played), the mix around the clips, the tempo map, automation and comps,
/// at `rate`. `frames` are the sounds' lengths at `rate`; `patch` writes into the input last (the app's solo and
/// launches, offers' files). The app and `togeda` both build from here, so an agent's bounce is what the app plays.
pub fn input(song: &Song, tl: &Project, rate: u32, frames: &HashMap<String, f64>, patch: impl FnOnce(&mut SnapshotInput)) -> SnapshotInput {
    let by_id: HashMap<&str, &togeda_project::types::Track> = song.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let scale = rate as f64 / song.rate.max(1.0);
    let fpt = (60.0 / 120.0 / togeda_project::PPQ) * rate as f64;
    let fpt_song = (60.0 / 120.0 / togeda_project::PPQ) * song.rate;
    let by_clip: HashMap<&str, &togeda_project::types::Clip> = song.clips.iter().map(|c| (c.id.as_str(), &**c)).collect();
    // One pass: each track and clip row is made from the timeline view and finished from the full reader as it goes.
    let mut input = crate::adapter::from_project_with(tl, rate as f64, &|h| frames.get(h).copied(), &mut |t| {
        let Some(s) = by_id.get(t.id.as_str()) else { return };
        t.volume_db = s.volume_db;
        t.pan = s.pan;
        t.mute = s.mute;
        t.off = s.off;
        t.safe = s.safe;
        // An instrument first on a MIDI track plays the notes (and hears the lanes), not the test tone.
        // A user device on a MIDI track hears its notes too (a modulator or MIDI device with no instrument: silent, as Live).
        t.instrument = (s.midi && s.fx.iter().find(|f| !togeda_project::edit::is_note_fx(f)).is_some_and(|f| f.inst && !fx_off(s, f)))
            || togeda_project::edit::device_hears_notes(s);
        // (MIDI devices before it play into it: DEV-12.)
        // A kit's muted pads (and, with a solo on, every pad not soloed) make no sound (model.ts `quietPads`).
        t.quiet_pitches = s.fx.iter().find(|f| f.kit && !f.bypass).map(quiet_pitches).unwrap_or_default();
        t.side = togeda_project::edit::side_of(s);  // a user device's sidechain
    }, &mut |c| {
        let Some(sc) = by_clip.get(c.id.as_str()) else { return };
        c.span.o = (sc.span.o * scale).round();
        c.span.n = (sc.span.n * scale).round();
        c.gain_db = sc.gain_db;
        c.mute = sc.mute;
        // Everything else the engine reads of a clip (engine.ts fill): fades, gain line, crossfade, channel, order.
        c.ct = sc.ct;
        c.ch = sc.ch.map(|n| n as i32);
        c.fades = sc.fades.as_ref().and_then(|v| serde_json::from_value::<(f64, f64, crate::input::Shape, crate::input::Shape)>(v.clone()).ok())
            .map(|(i, o, a, b)| ((i * scale).round(), (o * scale).round(), a, b));
        c.gp = sc.gp.iter().map(|&(f, db)| (f * scale, db)).collect();
        c.xf = sc.xf.map(|x| x * scale);
        // The crossfade's shape: "eqp", "lin" or a bend (its shared handle dragged, #849).
        c.xs = sc.xs.as_deref().and_then(|x| serde_json::from_value(serde_json::Value::String(x.into())).ok()
            .or_else(|| x.parse::<f64>().ok().filter(|b| b.is_finite() && (-1.0..=1.0).contains(b)).map(crate::input::Shape::Bend)));
        // A looping audio clip (pick 28): its loop (start, length) in the file's frames, which crate::audio_loops plays pass by pass.
        if !c.midi { c.ml = sc.ml.filter(|_| sc.blob.is_some()).map(|(a, b)| ((a * scale).round(), (b * scale).round())); }
        // A Time clip starts on its anchor frame while the tempo map is the one it was anchored under (Model.clipFrame).
        if let (Some(tf), Some(m)) = (&sc.tf, &song.tempo) {
            if tf.0 == sc.span.s && tf.2 == togeda_project::edit::map_hash(m) { c.frame = Some(tf.1 * scale); }
        }
        if !c.midi && sc.warp.is_some() {
            // Warped audio plays its render (snapshot warp.rs); markers are in the file's own frames.
            c.warp = sc.warp.as_ref().map(|w| crate::warp::WarpIn { on: w.on, mode: w.mode.clone(), transpose: w.transpose, formants: w.formants });
            c.wb = sc.wb;
            c.wm = sc.wm.iter().map(|m| (m.f * scale, m.b)).collect();
        }
        if c.midi {
            c.length_ticks = Some(c.span.n / fpt);
            // What plays in the clip's whole range: its loop repeated, note ops applied, each note's own velocity,
            // chance, velocity range and deactivation (model.ts playedIn; engine.ts midiNotes rolls them).
            let (a, b) = (sc.span.o / fpt_song, (sc.span.o + sc.span.n) / fpt_song);
            c.notes = togeda_project::edit::played_in(sc.notes.as_deref().unwrap_or(&[]), sc.ml, a, b).into_iter().map(|n| crate::input::NoteIn {
                id: n.id, p: n.p as f64, t: n.t, d: n.d, v: n.v as f64, c: n.c, r: n.r, off: n.off,
            }).collect();
            // Controller lanes stay raw: the writer reads each piece's own window (`ccEvents(c, a, b)`).
            c.cc = vec![];
            c.cc_lanes = sc.cc.clone();
            c.ml = sc.ml;
        }
    });
    input.note_seed = 1; // Engine.noteSeed starts at 1; the live session rerolls it on each play
    mix_of(song, &mut input);
    // The tempo map: clips, notes and automation land on its frames, and warped clips render through it.
    if let Some(m) = &song.tempo { input.bpm = m.bpm0; input.tempo = m.points.clone(); }
    crate::autos::apply(song, &mut input); // volume and pan lanes in Read (lanes/)
    // Takes play through the comp, at the model's own ticks (the timeline's beats are rounded).
    input.comps = song.tracks.iter().filter(|t| !t.lanes.is_empty()).flat_map(|t| {
        togeda_project::edit::Editor::comp_pieces(song, t, None).into_iter().map(|(c, s, e)| crate::input::CompIn { track: t.id.clone(), clip: c.id.clone(), s, e })
    }).collect();
    patch(&mut input);
    // Warped clips play their renders, whose lengths the first pass learns (togeda.ts `snapshot`: a second pass with
    // `renderFrames`), so a clip that plays to the render's end gets no declick tail.
    if input.clips.iter().any(|c| !c.midi && c.warp.as_ref().is_some_and(|w| w.on)) || input.launch.iter().any(|p| p.warped) {
        for r in crate::build(&input).renders {
            if r.map.len() >= 2 { input.files.insert(r.key.clone(), (r.map[r.map.len() - 2] - r.map[0]).round()); }
        }
    }
    input
}

/// The mix around the clips, which the timeline's `Project` doesn't carry: group and VCA tracks (after the audio
/// tracks, so the audio tracks keep their places), returns, sends, each track's Output and Main's volume.
fn mix_of(song: &Song, input: &mut SnapshotInput) {
    let fields = |t: &togeda_project::types::Track, ret: bool| crate::input::TrackIn {
        id: t.id.clone(), ret, vca: t.vca, off: t.off, mute: t.mute, safe: t.safe, vca_of: t.vca_of.clone(),
        pan: t.pan, volume_db: t.volume_db,
        sends: t.sends.iter().map(|(r, (db, pre))| (r.clone(), *db, *pre)).collect(),
        side: togeda_project::edit::side_of(t),
        ..Default::default()
    };
    let by_id: HashMap<&str, &togeda_project::types::Track> = song.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    for t in &mut input.tracks {
        if let Some(s) = by_id.get(t.id.as_str()) {
            t.vca_of = s.vca_of.clone();
            t.sends = s.sends.iter().map(|(r, (db, pre))| (r.clone(), *db, *pre)).collect();
        }
    }
    for t in song.tracks.iter().filter(|t| t.group || t.vca) {
        input.tracks.push(fields(t, false));
    }
    input.returns = song.returns.iter().map(|r| fields(r, true)).collect();
    input.routes = song.routes.iter().map(|(id, r)| (id.clone(), r.to.clone())).collect();
    input.master_db = Some(song.main.as_ref().map_or(0.0, |m| m.volume_db));
}

