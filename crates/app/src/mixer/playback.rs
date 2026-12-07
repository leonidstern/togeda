//! What the root view calls to play the mix as this person hears it (see README.md in this folder): the transport
//! and meters in, solo and launches out to the snapshot. Small standalone functions, so the window wires them
//! without knowing the Session View.
use super::{MAIN_ID, Mix, Transport};
use project::{Song, PPQ};
use snapshot::SnapshotInput;
use snapshot::launch::LaunchPiece;
use std::collections::HashMap;

/// The app's transport (device frames at `device_rate`) as the Mix counts it (song frames).
pub fn transport(playing: bool, device_pos: f64, device_rate: f64, song: &Song) -> Transport {
    let r = if song.rate > 0.0 { song.rate } else { 48000.0 };
    Transport { playing, pos: device_pos * r / device_rate.max(1.0) }
}

/// The app's meters (one peak per snapshot track, in `input.tracks` order, then Main) by track id.
pub fn meters(track_ids: &[String], peaks: &[f64]) -> HashMap<String, (f64, f64)> {
    let mut m: HashMap<String, (f64, f64)> = track_ids.iter().zip(peaks.iter()).map(|(id, p)| (id.clone(), (*p, *p))).collect();
    if peaks.len() > track_ids.len() {
        let p = *peaks.last().unwrap();
        m.insert(MAIN_ID.into(), (p, p));
    }
    m
}

/// This person's part of the snapshot (solo, launched pieces, cut stretches of the arrangement), in song frames.
/// Taken from the `Mix` when it changes, so the window can rebuild the snapshot later without the Mix at hand.
#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub solo: Vec<String>,
    pub launch: Vec<LaunchPiece>,
    pub cuts: HashMap<String, (f64, f64)>,
    pub song_rate: f64,
    /// The auditioned take's track and what it plays instead of its comp (ticks).
    pub audition: Option<(String, Vec<snapshot::input::CompIn>)>,
    /// Offered sounds this person tries on clips: the clip and the audio it plays instead (sound options).
    pub tries: Vec<(String, project::edit::OfferAudio)>,
    /// Faders, pans and sends held under a drag (the Mix's live values: "id", "pan:id", "send:id:ret", MAIN_ID). The
    /// hand plays instead of a lane in Read (engine.ts `auto(..., held)`) and survives a resend mid-drag.
    pub live: HashMap<String, f64>,
    /// Cue (G1, G3): cued tracks, tracks on Cue Out only (surfed with Preview to Cue) and the Cue volume.
    pub cue: Vec<String>,
    pub cue_only: Vec<String>,
    pub cue_db: f64,
}

impl Patch {
    pub fn of(mix: &mut Mix, song: &Song) -> Patch {
        let warped: HashMap<&str, &project::types::SessionClip> = song.session.clips.iter()
            .filter(|c| !c.midi && c.warp.as_ref().is_some_and(|w| w.on)).map(|c| (c.id.as_str(), c)).collect();
        let midi: HashMap<&str, &project::types::SessionClip> = song.session.clips.iter().filter(|c| c.midi).map(|c| (c.id.as_str(), c)).collect();
        let rate = if song.rate > 0.0 { song.rate } else { 48000.0 };
        let tick_at = |f: f64| song.tempo.as_ref().map_or(f * song.bpm.max(1.0) * PPQ / (60.0 * rate), |m| m.tick_at(f));
        let mfpt = 60.0 / 120.0 / PPQ * rate; // a MIDI clip's source frames per tick
        let pos = mix.transport.pos;
        let (cue, cue_only) = mix.cue_sets();
        Patch {
            cue, cue_only, cue_db: mix.cue_db,
            live: mix.live.clone(),
            solo: mix.solo.iter().cloned().collect(),
            launch: mix.launcher.pieces(pos).into_iter().map(|p| {
                let mc = midi.get(p.id.as_str());
                let src_tick = if mc.is_some() { p.offset / mfpt } else { 0.0 };
                let notes = mc.map(|c| {
                    let (a, b) = (src_tick, src_tick + tick_at(p.start + p.length) - tick_at(p.start));
                    project::edit::notes_in(c.notes.as_deref().unwrap_or(&[]), c.ml, a, b).into_iter().map(|n| snapshot::input::NoteIn {
                        id: n.id, p: n.p as f64, t: n.t, d: n.d, v: n.v as f64, c: n.c, r: n.r, off: n.off,
                    }).collect()
                }).unwrap_or_default();
                let w = warped.get(p.id.as_str());
                LaunchPiece {
                    warped: w.is_some(),
                    warp: w.and_then(|c| c.warp.as_ref()).map(|w| snapshot::warp::WarpIn { on: w.on, mode: w.mode.clone(), transpose: w.transpose, formants: w.formants }),
                    wb: w.and_then(|c| c.wb), wm: w.map(|c| c.wm.iter().map(|m| (m.f, m.b)).collect()).unwrap_or_default(), midi: mc.is_some(), src_tick, notes, track: p.track, start: p.start, length: p.length,
                    blob: p.blob, offset: p.offset, ch: p.ch.map(|c| c as i32), gain_db: p.gain_db, order: 0.0,
                }
            }).collect(),
            cuts: mix.launcher.cuts().iter().map(|(t, o)| (t.clone(), (o.from, o.to))).collect(),
            song_rate: if song.rate > 0.0 { song.rate } else { 48000.0 },
            tries: mix.tries.iter().filter_map(|(c, id)| Some((c.clone(), editor_core::offers::clip_option(song, c, id)?))).collect(),
            audition: mix.audition.as_ref().and_then(|(t, l)| {
                let tr = song.tracks.iter().find(|x| &x.id == t && x.lanes.iter().any(|y| &y.id == l))?;
                let pieces = project::edit::Editor::comp_pieces(song, tr, Some(l)).into_iter()
                    .map(|(c, s, e)| snapshot::input::CompIn { track: t.clone(), clip: c.id.clone(), s, e }).collect();
                Some((t.clone(), pieces))
            }),
        }
    }
    /// Held controls: their value is the gain, pan or send, and their lane is left out while held.
    fn apply_live(&self, input: &mut SnapshotInput) {
        if self.live.is_empty() { return; }
        let main = input.main_id.clone();
        for t in input.tracks.iter_mut().chain(input.returns.iter_mut()) {
            if let Some(v) = self.live.get(&t.id) { t.volume_db = *v; }
            if let Some(v) = self.live.get(&format!("pan:{}", t.id)) { t.pan = *v; }
            for (ret, db, _) in t.sends.iter_mut() {
                if let Some(v) = self.live.get(&format!("send:{}:{}", t.id, ret)) { *db = *v; }
            }
        }
        if let Some(v) = self.live.get(MAIN_ID).or_else(|| main.as_ref().and_then(|m| self.live.get(m))) { input.master_db = Some(*v); }
        let held = |node: &str, target: &str| {
            if node == MAIN_ID || main.as_deref() == Some(node) { target == "vol" && (self.live.contains_key(MAIN_ID) || self.live.contains_key(node)) }
            else if target == "pan" { self.live.contains_key(&format!("pan:{node}")) } else { self.live.contains_key(node) }
        };
        input.autos.retain(|a| !held(&a.node, &a.target));
    }
    /// Puts it into a snapshot input before `snapshot::build`, scaled from the song's rate to the input's.
    pub fn apply(&self, input: &mut SnapshotInput) {
        let k = input.rate / self.song_rate.max(1.0);
        input.solo = self.solo.clone();
        input.cue = self.cue.clone();
        input.cue_only = self.cue_only.clone();
        input.cue_db = self.cue_db;
        input.launch = self.launch.iter().cloned().map(|p| LaunchPiece { start: (p.start * k).round(), length: (p.length * k).round(), ..p }).collect();
        input.cuts = self.cuts.iter().map(|(t, (a, b))| (t.clone(), (a * k, if b.is_finite() { b * k } else { f64::INFINITY }))).collect();
        editor_core::offers::apply_tries(input, self.song_rate, &self.tries);
        self.apply_live(input);
        if let Some((t, pieces)) = &self.audition {
            input.comps.retain(|c| &c.track != t);
            for c in input.clips.iter_mut().filter(|c| &c.span.t == t && c.lane.is_none()) { c.mute = true; } // the track's own clips give way too
            input.comps.extend(pieces.iter().cloned());
        }
    }
}

/// Puts this person's solo and launches into a snapshot input before `snapshot::build`.
pub fn apply(mix: &mut Mix, song: &Song, input: &mut SnapshotInput) {
    Patch::of(mix, song).apply(input);
}

#[cfg(test)]
mod tests {
    #[test]
    fn meters_map() {
        let m = super::meters(&["a".into(), "b".into()], &[0.1, 0.2, 0.5]);
        assert_eq!(m["b"], (0.2, 0.2));
        assert_eq!(m["master"], (0.5, 0.5));
    }
    /// An auditioned take plays throughout its track instead of the comp; the other tracks keep theirs.
    #[test]
    fn audition_replaces_the_comp() {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let mut e = project::edit::Editor::new(doc, None, "t", project::edit::Env::real());
        let a = e.add_track("A", None, None);
        let l1 = e.add_lane(&a, "Take 1", "", "", true);
        let l2 = e.add_lane(&a, "Take 2", "", "", true);
        let take = |lane: &str| project::edit::NewClip { lane: Some(lane.into()), ..project::edit::NewClip::audio(&a, 0.0, "h", 96000.0, "x") };
        let c1 = e.add_clip(take(&l1), true);
        let c2 = e.add_clip(take(&l2), true);
        let song = e.song();
        let tl = song.timeline();
        let mut mix = super::Mix::new();
        let comps = |mix: &mut super::Mix| {
            let patch = super::Patch::of(mix, &song);
            let mut seen = vec![];
            crate::session::build_snapshot_with(&song, &tl, 48000, &Default::default(), |i| { patch.apply(i); seen = i.comps.iter().map(|c| c.clip.clone()).collect(); });
            seen
        };
        assert_eq!(comps(&mut mix), vec![c1.clone()], "no audition: the comp plays Take 1");
        mix.audition = Some((a.clone(), l2.clone()));
        assert_eq!(comps(&mut mix), vec![c2.clone()]);
    }
    /// A held fader plays instead of its lane in Read; with nothing held the lane plays.
    #[test]
    fn held_control_replaces_its_lane() {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let mut e = project::edit::Editor::new(doc, None, "t", project::edit::Env::real());
        let a = e.add_track("A", None, None);
        let b = e.add_track("B", None, None);
        let song = e.song();
        let tl = song.timeline();
        let lane = |n: &str, t: &str| snapshot::input::AutoIn { node: n.into(), target: t.into(), pts: vec![(0.0, -6.0), (960.0, 0.0)] };
        let run = |live: &[(&str, f64)]| {
            let patch = super::Patch { live: live.iter().map(|(k, v)| (k.to_string(), *v)).collect(), song_rate: 48000.0, ..Default::default() };
            let mut seen = None;
            crate::session::build_snapshot_with(&song, &tl, 48000, &Default::default(), |i| {
                i.autos = vec![lane(&a, "vol"), lane(&a, "pan"), lane(&b, "vol")];
                patch.apply(i);
                seen = Some((i.autos.iter().map(|x| (x.node.clone(), x.target.clone())).collect::<Vec<_>>(), i.tracks[0].volume_db, i.tracks[0].pan));
            });
            seen.unwrap()
        };
        let (autos, ..) = run(&[]);
        assert_eq!(autos.len(), 3, "nothing held: every lane plays");
        let (autos, vol, pan) = run(&[(&a, -12.0)]);
        assert_eq!(autos, vec![(a.clone(), "pan".into()), (b.clone(), "vol".into())]);
        assert_eq!((vol, pan), (-12.0, 0.0));
        let (autos, _, pan) = run(&[(&format!("pan:{a}"), 0.5)]);
        assert_eq!(autos.len(), 2);
        assert_eq!(pan, 0.5);
    }
    /// Returns, sends and Main's volume reach the snapshot input (the timeline's Project carries none of them).
    #[test]
    fn mix_in_snapshot() {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let mut e = project::edit::Editor::new(doc, None, "t", project::edit::Env::real());
        let a = e.add_track("A", None, None);
        let r = e.add_return("Reverb").unwrap();
        e.set_send(&a, &r, -6.0, true);
        let song = e.song();
        let tl = song.timeline();
        let mut seen = None;
        let built = crate::session::build_snapshot_with(&song, &tl, 48000, &Default::default(), |i| {
            seen = Some((i.returns.len(), i.tracks[0].sends.clone(), i.master_db));
        });
        assert!(!built.bytes.is_empty());
        let (rets, sends, main) = seen.unwrap();
        assert_eq!(rets, 1);
        assert_eq!(sends, vec![(r.clone(), -6.0, true)]);
        assert_eq!(main, Some(0.0)); // a doc without a Main node plays Main at 0 dB
        assert_eq!(crate::session::snapshot_track_ids(&song, &tl), vec![a, r]);
    }
    /// A launched MIDI slot clip plays its notes in every loop pass, and its track leaves the arrangement.
    #[test]
    fn launched_midi_pieces_carry_the_notes() {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let mut e = project::edit::Editor::new(doc, None, "t", project::edit::Env::real());
        let keys = e.add_midi_track("Keys", None, None);
        let sc = e.add_scene("A", None, true);
        let n = |p: i64, t: f64| project::types::Note { id: String::new(), p, t, d: 960.0, v: 100, lk: false, c: None, r: None, off: false, op: None };
        let id = e.add_slot_midi(&keys, &sc, 2.0 * 3840.0, "Chords", &[n(60, 0.0), n(64, 960.0), n(67, 1920.0)], None, true).unwrap();
        let song = e.song();
        let c = song.session.clips.iter().find(|c| c.id == id).unwrap();
        let mut mix = super::super::Mix::new();
        mix.launcher.launch(&keys, super::super::Mix::launch_clip(&song, c), 0.0);
        let ps = super::Patch::of(&mut mix, &song).launch;
        assert!(ps.len() > 3, "{}", ps.len());
        assert!(ps.iter().all(|p| p.midi && p.notes.len() == 3));
        assert_eq!(ps[1].start, 192_000.0, "a pass is two bars");
        assert!(mix.launcher.overridden(&keys));
    }
}
