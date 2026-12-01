//! User flows of the native editor with no window and no sound, on any machine (Linux too): what a person does
//! through `EditDoc` and the snapshot the app hands the engine. The comparison with the old app (the TypeScript model and
//! the same engine) is crates/project/parity/flows.mjs; these tests hold what needs no Node: the flows run, the file
//! round-trips, and the snapshot carries what the person set.
//!
//! The two `#[ignore]` tests state what the snapshot must hold and does not yet (found by flows.mjs: renders differ from
//! the old app's); run them with `cargo test -p togeda-editor-core --test flows -- --ignored` to see them fail.
use editor_core::edit::EditDoc;
use editor_core::{fixture, session};
use project::edit::{ClipFields, Env};
use serde_json::json;
use std::collections::HashMap;

fn open(dir: &std::path::Path) -> (EditDoc, std::path::PathBuf) {
    let fx = fixture::make_project(dir, "Flows").unwrap();
    (EditDoc::open_with(&fx.togeda, "anna", Env::fixed_from(1_700_000_000_000.0, 1_000_000)).unwrap(), fx.togeda)
}
fn id(doc: &EditDoc, name: &str) -> String { doc.song().clips.iter().find(|c| c.name == name).unwrap().id.clone() }
fn frames_of(dir: &std::path::Path) -> HashMap<String, f64> {
    let fx = fixture::make_project(dir, "Frames").unwrap();
    fx.sounds.iter().map(|(_, h)| (h.clone(), fixture::RATE as f64 * 16.0)).collect()
}

/// Open, move, trim, split, copy, delete, Undo, save, open again: the file holds exactly what the editor held.
#[test]
fn edits_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let (mut doc, file) = open(dir.path());
    let (chords_a, bass) = (id(&doc, "Chords A"), id(&doc, "Bass 1"));
    let before = doc.song().clips.len();
    doc.move_clips(&[chords_a.clone()], 2.0, 0, false);
    assert!(doc.trim(&bass, true, 6.0), "the left edge moves in");
    let right = doc.split(&[chords_a.clone()], 8.0);
    assert_eq!(right.len(), 1, "one right-hand clip");
    doc.move_clips(&[id(&doc, "Pad")], 4.0, 0, true);
    doc.delete(&[id(&doc, "Bass 2")]);
    assert_eq!(doc.undo().as_deref(), Some("Delete Clips"));
    assert_eq!(doc.song().clips.len(), before + 2, "a split and a copy added two clips, the delete was undone");
    doc.save().unwrap();

    let again = EditDoc::open_with(&file, "anna", Env::fixed_from(1_700_000_000_000.0, 2_000_000)).unwrap();
    let (a, b) = (doc.song(), again.song());
    let key = |c: &std::sync::Arc<project::types::Clip>| (c.span.t.clone(), c.span.s as i64, c.span.o as i64, c.span.n as i64, c.name.clone());
    let (mut ka, mut kb): (Vec<_>, Vec<_>) = (a.clips.iter().map(key).collect(), b.clips.iter().map(key).collect());
    ka.sort(); kb.sort();
    assert_eq!(ka, kb, "a saved project reads back as the editor held it");
    // The trim kept the audio in place: the clip starts at beat 4, so 2 beats of the file (24,000 frames a beat at 120 BPM) are skipped.
    let t = b.clips.iter().find(|c| c.name == "Bass 1").unwrap();
    assert_eq!((t.span.s, t.span.o), (6.0 * 960.0, 2.0 * 24_000.0));
}

/// Every edit above is one named Undo step, and Redo brings it back.
#[test]
fn undo_and_redo_walk_the_edits() {
    let dir = tempfile::tempdir().unwrap();
    let (mut doc, _) = open(dir.path());
    let pad = id(&doc, "Pad");
    let at = doc.song().clips.iter().find(|c| c.id == pad).unwrap().span.s;
    doc.move_clips(&[pad.clone()], 3.0, 0, false);
    assert_eq!(doc.undo().as_deref(), Some("Move Clips"));
    assert_eq!(doc.song().clips.iter().find(|c| c.id == pad).unwrap().span.s, at);
    assert_eq!(doc.redo().as_deref(), Some("Move Clips"));
    assert_eq!(doc.song().clips.iter().find(|c| c.id == pad).unwrap().span.s, at + 3.0 * 960.0);
}

/// The snapshot the app plays: one track per audio track, the mix the person set, clips where they were put.
#[test]
fn the_snapshot_carries_the_mix_and_the_edits() {
    let dir = tempfile::tempdir().unwrap();
    let (mut doc, file) = open(dir.path());
    let pad = doc.song().tracks.iter().find(|t| t.name == "Pad").unwrap().id.clone();
    doc.ed.set_track(&pad, project::edit::TrackFields { volume_db: Some(-9.0), pan: Some(0.5), ..Default::default() });
    doc.move_clips(&[id(&doc, "Bass 2")], 1.0, 0, false);
    doc.save().unwrap();
    let op = session::open(&file).unwrap();
    let input = session::snapshot_input(&op.song, &op.tl, 48_000, &frames_of(dir.path()), |_| {});
    let t = input.tracks.iter().find(|t| t.id == pad).unwrap();
    assert_eq!((t.volume_db, t.pan), (-9.0, 0.5));
    let moved = input.clips.iter().find(|c| c.id == id(&doc, "Bass 2")).unwrap();
    assert_eq!(moved.span.s, 21.0 * 960.0, "Bass 2 sits a beat later");
    assert!(input.clips.iter().filter(|c| !c.midi).all(|c| c.blob.is_some()));
}

/// A take recorded over a loop: two passes, each its own take lane, the newest whole pass playing from Main.
#[test]
fn a_loop_take_makes_a_lane_per_pass() {
    let dir = tempfile::tempdir().unwrap();
    let (mut doc, _) = open(dir.path());
    let track = doc.song().tracks.iter().find(|t| t.name == "Bass").unwrap().id.clone();
    let (start, total, rate) = (16.0 * 24_000.0, 192_000.0, 48_000.0);
    let ps = editor_core::record::passes(start, total, Some((start, start + 96_000.0)), rate);
    assert_eq!(ps.len(), 2);
    let takes = editor_core::record::take_passes(&ps, 1.0, |f| (f / 24_000.0 * 960.0).round());
    let lanes = doc.ed.add_takes(&track, &"a".repeat(64), "Bass take 1", "anna", "Scratch take", &takes, true);
    assert_eq!(lanes.len(), 2);
    let song = doc.song();
    let t = song.tracks.iter().find(|t| t.id == track).unwrap();
    assert_eq!(t.lanes.len(), 2);
    assert_eq!(t.comps.len(), 1, "one comp piece: the newest whole pass");
}

/// Share with no server: the clean copy keeps what the project plays, and the plan lists those sounds.
#[test]
fn share_builds_a_clean_copy_and_a_plan() {
    let dir = tempfile::tempdir().unwrap();
    let (_, file) = open(dir.path());
    let parts = project::file::read_parts(&file).unwrap();
    let src = loro::LoroDoc::new();
    src.import(&parts.song).unwrap();
    let index = editor_core::share::audio_index(&[dir.path().join("Flows/Audio Files")]);
    let plan = editor_core::share::plan(&src, 0, &index).unwrap();
    assert_eq!(plan.used.len(), 2, "Chords and Bass");
    assert!(plan.unused.is_empty() && plan.missing().is_empty());
    let played = editor_core::share::played_audio(&editor_core::share::clean_song(&src, |_| true).unwrap().0);
    assert_eq!(played.len(), 2);
}

/// PARITY BUG (flows.mjs `fades`): a clip's fades are in the file but the snapshot gives the engine none.
#[test]
#[ignore = "parity bug: session::snapshot_input does not copy fades, gain lines or crossfades into the snapshot"]
fn fades_reach_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let (mut doc, file) = open(dir.path());
    let c = id(&doc, "Chords A");
    doc.ed.tx("Change Fades", |e| e.set_clip(&c, ClipFields { fades: Some(json!([4800, 9600, "eqp", "lin"])), ..Default::default() }));
    doc.save().unwrap();
    let op = session::open(&file).unwrap();
    let input = session::snapshot_input(&op.song, &op.tl, 48_000, &frames_of(dir.path()), |_| {});
    let got = input.clips.iter().find(|x| x.id == c).unwrap();
    assert!(got.fades.is_some(), "the clip's 4800 and 9600 frame fades are heard");
}

/// PARITY BUG (flows.mjs `warp`): a warped clip's render has no known length, so its last 4 ms is faded out.
#[test]
#[ignore = "parity bug: the warp render's frames never reach SnapshotInput::files, so fill.rs adds a 192-frame tail declick"]
fn a_warped_clip_plays_to_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let (mut doc, file) = open(dir.path());
    let c = id(&doc, "Bass 1");
    doc.ed.tx("Warp", |e| e.set_warp(&c, &project::types::Warp { on: true, mode: "complex".into(), transpose: 0.0, formants: false }, Some(100.0)));
    doc.save().unwrap();
    let op = session::open(&file).unwrap();
    let built = session::build_snapshot(&op.song, &op.tl, 48_000, &frames_of(dir.path()));
    assert_eq!(built.renders.len(), 1);
    // The clip record's fade-out (the old app writes 0 here: the render ends where the clip does).
    let recs = records(&built.bytes);
    let clip = recs.iter().filter(|(op, _)| *op == 11).find(|(_, b)| i32::from_le_bytes(b[20..24].try_into().unwrap()) >= 0).unwrap();
    assert_eq!(i32::from_le_bytes(clip.1[44..48].try_into().unwrap()), 0, "no fade-out at the end of a warp render");
}

fn records(b: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let (mut at, mut v) = (8, vec![]);
    while at + 5 <= b.len() {
        let n = u32::from_le_bytes(b[at + 1..at + 5].try_into().unwrap()) as usize;
        v.push((b[at], b[at + 5..at + 5 + n].to_vec()));
        at += 5 + n;
    }
    v
}
