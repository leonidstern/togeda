//! `togeda_project::Project` (today's reader) into a `SnapshotInput`. The reader carries tracks, clips (start,
//! length in beats at the project tempo, file hash, MIDI notes) and the tempo; everything else the engine hears
//! takes the model's defaults (0 dB, centered, no sends, no fades) until the full reader lands.

use crate::input::*;
use crate::tempo::{js_round, PPQ};
use std::collections::HashMap;
use togeda_project::Project;

/// `frames_of`: the frames of an audio file by hash (None: not known, the clip plays nothing).
pub fn from_project(p: &Project, rate: f64, frames_of: &dyn Fn(&str) -> Option<f64>) -> SnapshotInput {
    let mut input = from_project_with(p, rate, frames_of, &mut |_| {}, &mut |_| {});
    input.comps = comps_of(p);
    input
}

/// The same in one pass: `track` and `clip` finish each row as it is made (the caller's own values over the defaults),
/// so nothing is built twice. `comps` stay empty: `comps_of` or the caller's own.
pub fn from_project_with(p: &Project, rate: f64, frames_of: &dyn Fn(&str) -> Option<f64>, track: &mut dyn FnMut(&mut TrackIn), clip: &mut dyn FnMut(&mut ClipIn)) -> SnapshotInput {
    let fpb = 60.0 / p.bpm * rate;
    let mfpb = 60.0 / 120.0 * rate;
    let mut files: HashMap<String, f64> = HashMap::new();
    let mut clips = vec![];
    let mut ct = 0.0;
    // Groups and VCAs have rows but no clips: the caller adds them after the tracks (session.rs `mix_of`).
    let tracks = p.tracks.iter().filter(|t| !t.group && !t.vca).map(|t| {
        // The track's own clips, then each take lane's (they play only where the comp says: SnapshotInput::comps).
        let all = t.clips.iter().map(|c| (c, None)).chain(t.lanes.iter().flat_map(|l| l.clips.iter().map(move |c| (c, Some(l.id.clone())))));
        for (c, lane) in all {
            let midi = t.midi;
            let n = js_round(c.len_beats * if midi { mfpb } else { fpb });
            if let Some(h) = &c.hash {
                if !files.contains_key(h) { if let Some(f) = frames_of(h) { files.insert(h.clone(), f); } }
            }
            let mut row = ClipIn {
                id: c.id.clone(),
                span: Span { t: t.id.clone(), s: js_round(c.start_beats * PPQ), o: 0.0, n },
                lane, mute: false, midi, warp: None, wb: None, wm: vec![], frame: None,
                blob: if midi { None } else { c.hash.clone() },
                ch: None, gain_db: 0.0, fades: None, ct, gp: vec![], xf: None, xs: None,
                length_ticks: midi.then(|| n / ((60.0 / 120.0 / PPQ) * rate)),
                notes: if midi {
                    c.notes.iter().enumerate().map(|(k, &(pitch, start, len))| NoteIn {
                        id: format!("n{k}"), p: pitch as f64, t: js_round(start * PPQ), d: js_round(len * PPQ), v: c.vel.get(k).map_or(100.0, |&v| v as f64), c: None, r: None, off: false,
                    }).collect()
                } else { vec![] },
                cc: vec![], cc_lanes: None, ml: None,
            };
            clip(&mut row);
            clips.push(row);
            ct += 1.0;
        }
        let mut row = TrackIn { id: t.id.clone(), ..Default::default() };
        track(&mut row);
        row
    }).collect();
    SnapshotInput {
        rate, bpm: p.bpm, tempo: vec![], tracks, returns: vec![], main_id: None, routes: vec![], autos: vec![], clips, files,
        solo: vec![], master_db: None, until: None, note_seed: 0, launch: vec![], cuts: Default::default(), comps: vec![], links: Default::default(), main_link: None, cue: vec![], cue_only: vec![], cue_db: 0.0,
    }
}

/// What the reader's tracks play from their comp (`SnapshotInput::comps`).
pub fn comps_of(p: &Project) -> Vec<CompIn> {
    p.tracks.iter().flat_map(|t| t.comp.iter().map(|k| CompIn {
        track: t.id.clone(), clip: k.clip.clone(), s: js_round(k.start_beats * PPQ), e: js_round((k.start_beats + k.len_beats) * PPQ),
    })).collect()
}
