//! Launched Session clips in the snapshot: an arrangement clip cut where the Session takes its track over, and the
//! launched pieces written after it.
use togeda_snapshot::{adapter, build, launch::LaunchPiece};

#[test]
fn cuts_and_pieces() {
    let p = togeda_project::synthetic(1, 1);
    let frames = |_: &str| Some(48000.0 * 600.0);
    let base = adapter::from_project(&p, 48000.0, &frames);
    let plain = build(&base);
    let mut inp = base.clone();
    let t = inp.tracks[0].id.clone();
    let blob = inp.clips.iter().find_map(|c| c.blob.clone());
    inp.cuts.insert(t.clone(), (0.0, f64::INFINITY));
    let cut = build(&inp);
    assert!(cut.bytes.len() < plain.bytes.len(), "the track's clip is gone under a cut from 0");
    for k in 0..3 {
        inp.launch.push(LaunchPiece { track: t.clone(), start: k as f64 * 96000.0, length: 96000.0, blob: blob.clone(), offset: 0.0, ch: None, gain_db: 0.0, order: 0.0, warped: false, midi: false, src_tick: 0.0, notes: vec![], ..Default::default() });
    }
    let launched = build(&inp);
    assert!(launched.bytes.len() > cut.bytes.len());
    assert!(launched.gaps.is_empty(), "{:?}", launched.gaps);
}

/// A launched MIDI clip's pass plays its notes (engine.ts: as a MIDI clip on the timeline from the piece's start);
/// notes outside the pass's source ticks don't.
#[test]
fn midi_pieces_play_their_notes() {
    use togeda_snapshot::input::NoteIn;
    let p = togeda_project::synthetic(1, 1);
    let base = adapter::from_project(&p, 48000.0, &|_: &str| Some(48000.0 * 600.0));
    let t = base.tracks[0].id.clone();
    let note = |id: &str, t: f64| NoteIn { id: id.into(), p: 60.0, t, d: 480.0, v: 100.0, c: None, r: None, off: false };
    let piece = |notes: Vec<NoteIn>| LaunchPiece { track: t.clone(), start: 0.0, length: 96000.0, blob: None, offset: 0.0, ch: None, gain_db: 0.0, order: 0.0, warped: false, midi: true, src_tick: 3840.0, notes, ..Default::default() };
    let mut none = base.clone();
    none.launch.push(piece(vec![]));
    let mut one = base.clone();
    one.launch.push(piece(vec![note("a", 3840.0)]));
    let mut outside = base.clone();
    outside.launch.push(piece(vec![note("b", 0.0)]));
    let (n0, n1, n2) = (build(&none), build(&one), build(&outside));
    assert!(n1.gaps.is_empty(), "{:?}", n1.gaps);
    assert!(n1.bytes.len() > n0.bytes.len(), "the note in the pass is written");
    assert_eq!(n2.bytes.len(), n0.bytes.len(), "a note before the pass isn't");
}

/// A launched warped clip plays its render (engine.ts `warps.play`): one clip record on a render source, the render's
/// recipe in `Built::renders`, no gap.
#[test]
fn warped_pieces_play_their_render() {
    use togeda_snapshot::warp::WarpIn;
    let p = togeda_project::synthetic(1, 1);
    let mut inp = adapter::from_project(&p, 48000.0, &|_: &str| Some(48000.0 * 600.0));
    inp.clips.clear();
    let t = inp.tracks[0].id.clone();
    let blob = "ab".repeat(32);
    inp.files.insert(blob.clone(), 48000.0 * 8.0);
    let piece = |warped: bool| LaunchPiece { track: t.clone(), start: 0.0, length: 96000.0, blob: Some(blob.clone()), offset: 0.0, warped,
        warp: warped.then(|| WarpIn { on: true, mode: "complex".into(), transpose: 0.0, formants: false }), wb: warped.then_some(90.0), ..Default::default() };
    let mut plain = inp.clone();
    plain.launch.push(piece(false));
    let mut warped = inp.clone();
    warped.launch.push(piece(true));
    let (a, b) = (build(&plain), build(&warped));
    assert!(b.gaps.is_empty(), "{:?}", b.gaps);
    assert!(a.renders.is_empty());
    assert_eq!(b.renders.len(), 1, "the project's tempo differs from the clip's 90 BPM, so it plays a render");
    assert_eq!(b.renders[0].blob, blob);
    assert!(b.sources.iter().any(|(_, k)| *k == b.renders[0].key), "the clip's source is the render");
}
