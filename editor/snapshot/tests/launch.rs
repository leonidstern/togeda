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
        inp.launch.push(LaunchPiece { track: t.clone(), start: k as f64 * 96000.0, length: 96000.0, blob: blob.clone(), offset: 0.0, ch: None, gain_db: 0.0, order: 0.0, warped: false });
    }
    let launched = build(&inp);
    assert!(launched.bytes.len() > cut.bytes.len());
    assert!(launched.gaps.is_empty(), "{:?}", launched.gaps);
    inp.launch.push(LaunchPiece { track: t, start: 0.0, length: 10.0, blob: None, offset: 0.0, ch: None, gain_db: 0.0, order: 0.0, warped: true });
    assert_eq!(build(&inp).gaps.len(), 1);
}
