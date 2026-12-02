//! What a MIDI clip's notes and controller lanes become in the snapshot the app hands the engine (engine.ts `midiNotes`,
//! model.ts `playedIn`, ccLanes.ts `ccEvents`): each note keeps its velocity, chance and range, deactivated notes are
//! left out, the clip's loop repeats and note ops apply, and a lane is written once per piece with its own window.
use editor_core::edit::EditDoc;
use editor_core::{fixture, session};
use project::edit::notes2::NoteEdit;
use project::edit::NewFx;
use serde_json::json;

const PPQ: f64 = 960.0;
const FPT: f64 = 25.0; // frames per tick at 48 kHz and 120 BPM (a MIDI clip's steady source)

/// (op, body) of an ESN1 buffer's records.
fn records(b: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let (mut at, mut v) = (8, vec![]);
    while at + 5 <= b.len() {
        let n = u32::from_le_bytes(b[at + 1..at + 5].try_into().unwrap()) as usize;
        v.push((b[at], b[at + 5..(at + 5 + n).min(b.len())].to_vec()));
        at += 5 + n;
    }
    v
}
/// Note records (op 12): (start frame, pitch, velocity).
fn notes(b: &[u8]) -> Vec<(f64, u8, u8)> {
    records(b).into_iter().filter(|r| r.0 == 12).map(|(_, x)| (f64::from_le_bytes(x[4..12].try_into().unwrap()), x[32], x[33])).collect()
}
/// Ctrl records (op 13): (frame, status, d1, d2).
fn ctrls(b: &[u8]) -> Vec<(f64, u8, u8, u8)> {
    records(b).into_iter().filter(|r| r.0 == 13).map(|(_, x)| (f64::from_le_bytes(x[4..12].try_into().unwrap()), x[12], x[13], x[14])).collect()
}

fn doc_with_midi(dir: &std::path::Path, instrument: bool) -> (EditDoc, String, String) {
    let fx = fixture::make_project(dir, "Midi").unwrap();
    let mut d = EditDoc::open(&fx.togeda, "t").unwrap();
    let t = d.ed.add_midi_track("Keys", None, None);
    if instrument {
        let f = NewFx { key: "i1".into(), plugin: "AU:aumu:samp:appl".into(), name: "AUSampler".into(), vendor: "Apple".into(), format: "AU".into(), inst: true };
        assert!(d.ed.add_fx(&t, &f, false));
    }
    // Four beats, far to the right so no other clip is in the way.
    let c = d.ed.add_midi_clip(&t, 0.0, 4.0 * PPQ, Some("Roll"), &[], None, true).unwrap();
    (d, t, c)
}
fn put(p: f64, t: f64, v: f64) -> NoteEdit { NoteEdit { p, t, d: PPQ / 2.0, v, ..Default::default() } }

#[test]
fn a_looped_clip_plays_each_note_at_its_velocity_with_chance_off_and_ops_applied() {
    let dir = tempfile::tempdir().unwrap();
    let (mut d, _t, c) = doc_with_midi(dir.path(), false);
    let put_all = vec![
        put(90.0, 0.0, 40.0), // plain: every pass at velocity 40
        NoteEdit { off: Some(true), ..put(92.0, 0.0, 90.0) }, // deactivated: silent
        NoteEdit { c: Some(Some(0.0)), ..put(94.0, 0.0, 90.0) }, // chance 0: never
        NoteEdit { op: Some(Some(json!({"rp": 4}))), ..put(95.0, 0.0, 100.0) }, // four repeats a pass
        NoteEdit { op: Some(Some(json!({"oc": "first"}))), ..put(97.0, 0.0, 70.0) }, // first pass only
    ];
    assert!(d.ed.edit_notes_full(&c, &put_all, &[], false, false).ids.is_some());
    d.ed.set_midi_loop(&c, Some((0.0, PPQ)), true);
    let (song, tl) = (d.song(), d.timeline());
    let b = session::build_snapshot(&song, &tl, 48_000, &Default::default()).bytes;
    let got = notes(&b);
    let of = |p: u8| { let mut v: Vec<(f64, u8)> = got.iter().filter(|n| n.1 == p).map(|n| (n.0, n.2)).collect(); v.sort_by(|a, b| a.0.total_cmp(&b.0)); v };
    let pass = |k: f64| k * PPQ * FPT;
    assert_eq!(of(90), (0..4).map(|k| (pass(k as f64), 40)).collect::<Vec<_>>(), "velocity 40, in all four passes of the loop");
    assert!(of(92).is_empty(), "a deactivated note is silent");
    assert!(of(94).is_empty(), "chance 0 never plays");
    assert_eq!(of(95).len(), 16, "four repeats in each of four passes");
    assert!(of(95).iter().all(|n| n.1 == 100));
    assert_eq!(of(97), vec![(0.0, 70)], "First plays in the first pass only");
}

#[test]
fn chance_and_velocity_range_follow_the_seed() {
    let dir = tempfile::tempdir().unwrap();
    let (mut d, _t, c) = doc_with_midi(dir.path(), false);
    let ns: Vec<NoteEdit> = (0..32).map(|i| NoteEdit { c: Some(Some(0.5)), r: Some(Some(20.0)), ..put(90.0 + i as f64, i as f64 * 100.0, 100.0) }).collect();
    assert!(d.ed.edit_notes_full(&c, &ns, &[], true, false).ids.is_some());
    let (song, tl) = (d.song(), d.timeline());
    let input = |seed: i64| { let mut i = session::snapshot_input(&song, &tl, 48_000, &Default::default(), |_| {}); i.note_seed = seed; snapshot::build(&i).bytes };
    let mine = |v: Vec<(f64, u8, u8)>| v.into_iter().filter(|n| n.1 >= 90).collect::<Vec<_>>(); // the fixture's own notes sit lower
    let (a, a2, b) = (mine(notes(&input(1))), mine(notes(&input(1))), mine(notes(&input(session::reroll(1)))));
    assert_eq!(a, a2, "the same seed rolls the same");
    assert_ne!(a, b, "another play rolls again");
    assert!(a.len() > 4 && a.len() < 32, "about half play: {}", a.len());
    assert!(a.iter().all(|n| n.2 <= 100 && n.2 >= 80), "the range only lowers the velocity");
    assert_eq!(session::reroll(1), 1015568748, "Engine.reroll: (1 * 1664525 + 1013904223) >>> 0");
}

#[test]
fn a_controller_lane_is_written_once_for_each_piece_inside_its_window() {
    let dir = tempfile::tempdir().unwrap();
    let (mut d, t, c) = doc_with_midi(dir.path(), true);
    assert!(d.ed.set_clip_cc(&c, "1", Some(&[(0.0, 0.0), (4.0 * PPQ, 1.0)]), true));
    let (song, tl) = (d.song(), d.timeline());
    assert_eq!(song.bpm, 120.0);
    let (from, to) = (PPQ * FPT, 2.0 * PPQ * FPT); // a launched clip takes beat 1 to 2
    let b = snapshot::build(&session::snapshot_input(&song, &tl, 48_000, &Default::default(), |i| { i.cuts.insert(t.clone(), (from, to)); })).bytes;
    let cc = ctrls(&b);
    assert!(!cc.is_empty());
    assert!(cc.iter().all(|x| x.0 < from || x.0 >= to), "nothing plays inside the cut: {cc:?}");
    let mut frames: Vec<f64> = cc.iter().map(|x| x.0).collect();
    let n = frames.len();
    frames.dedup();
    assert_eq!(frames.len(), n, "no event twice");
    let second = cc.iter().find(|x| x.0 >= to).unwrap();
    assert_eq!(second.0, to, "the piece after the cut starts with the lane's value there");
    assert_eq!(second.3, 64, "half way up the ramp (beat 2 of 4 is 0.5, 0.5 * 127 rounds to 64)");
}
