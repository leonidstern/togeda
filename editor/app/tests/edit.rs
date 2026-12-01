//! Editing without a window: open the made-up project, move, trim, split, delete, undo, save, reload and compare.
//! The last test reads the saved file with the page's TypeScript reader (editor/project/parity) when node, the web
//! dependencies and `dump` (TOGEDA_DUMP, or editor/project/target/release/dump) are there; else it says SKIPPED.
use gpui_timeline::edit::EditDoc;
use gpui_timeline::{fixture, session};
use project::edit::Env;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn open(root: &Path, name: &str) -> (EditDoc, fixture::Fixture) {
    let f = fixture::make_project(root, name).unwrap();
    (EditDoc::open_with(&f.togeda, "u1", Env::fixed(1_700_000_000_000.0)).unwrap(), f)
}
fn id_of(d: &EditDoc, name: &str) -> String { d.song().clips.iter().find(|c| c.name == name).unwrap().id.clone() }
fn spans(d: &EditDoc) -> Vec<(String, String, f64, f64, f64)> {
    let mut v: Vec<_> = d.song().clips.iter().map(|c| (c.id.clone(), c.span.t.clone(), c.span.s, c.span.o, c.span.n)).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

#[test]
fn move_trim_split_delete_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, _f) = open(tmp.path(), "Edits");
    assert_eq!(d.timeline().clip_count(), 7);
    let tracks: Vec<String> = d.timeline().tracks.iter().map(|t| t.id.clone()).collect();
    let before = spans(&d);

    // Move Bass 2 (beat 20, track 2) two beats later and one track up (Pad).
    let b2 = id_of(&d, "Bass 2");
    d.move_clips(&[b2.clone()], 2.0, -1, false);
    let c = d.song().clips.iter().find(|c| c.id == b2).cloned().unwrap();
    assert_eq!((c.span.t.as_str(), c.span.s), (tracks[1].as_str(), 22.0 * 960.0));
    assert_eq!(d.ed.undo.label(false), "Undo Move Clips");

    // Option-drag copies: the original stays, a new clip appears.
    let n = d.timeline().clip_count();
    let copy = d.move_clips(&[id_of(&d, "Chords A")], 0.0, 3, true);
    assert_eq!(copy.len(), 0, "the MIDI track refuses an audio copy");
    assert_eq!(d.timeline().clip_count(), n);
    let copy = d.move_clips(&[id_of(&d, "Bass 1")], 0.0, -1, true);
    assert_eq!(copy.len(), 1);
    assert_eq!(d.timeline().clip_count(), n + 1);

    // Trim Chords B's left edge to beat 18 (audio stays put: offset grows by 2 beats of frames).
    let cb = id_of(&d, "Chords B");
    assert!(d.trim(&cb, true, 18.0));
    let c = d.song().clips.iter().find(|c| c.id == cb).cloned().unwrap();
    assert_eq!((c.span.s, c.span.o, c.span.n), (18.0 * 960.0, 2.0 * 24000.0, 6.0 * 24000.0));
    // And its right edge to beat 22.
    assert!(d.trim(&cb, false, 22.0));
    let c = d.song().clips.iter().find(|c| c.id == cb).cloned().unwrap();
    assert_eq!(c.span.n, 4.0 * 24000.0);
    // The left edge can't go before the sound's start.
    assert!(d.trim(&cb, true, 0.0));
    let c = d.song().clips.iter().find(|c| c.id == cb).cloned().unwrap();
    assert_eq!(c.span.o, 0.0);

    // Split Chords A at beat 10: two clips, the right one starts 10 beats into the sound.
    let ca = id_of(&d, "Chords A");
    let right = d.split(&[ca.clone()], 10.0);
    assert_eq!(right.len(), 1);
    let r = d.song().clips.iter().find(|c| c.id == right[0]).cloned().unwrap();
    assert_eq!((r.span.s, r.span.o, r.span.n), (10.0 * 960.0, 10.0 * 24000.0, 6.0 * 24000.0));
    // Nothing selected: the split takes the clips under the playhead (Chords A's two halves don't straddle 10 now).
    assert_eq!(d.split(&[], 12.0).len(), 4, "Chords A's right half, Bass 1, the Bass copy and the Pad straddle beat 12");

    // Delete and undo it.
    let n = d.timeline().clip_count();
    assert_eq!(d.delete(&[right[0].clone()]).len(), 1);
    assert_eq!(d.timeline().clip_count(), n - 1);
    assert_eq!(d.undo().as_deref(), Some("Delete Clips"));
    assert_eq!(d.timeline().clip_count(), n);
    assert_eq!(d.redo().as_deref(), Some("Delete Clips"));
    assert_eq!(d.undo().as_deref(), Some("Delete Clips"));

    // Undo everything back to the start, step by step, then redo one.
    let mut steps = 0;
    while d.undo().is_some() { steps += 1; }
    assert_eq!(steps, 7);
    assert_eq!(spans(&d), before);
    assert_eq!(d.redo().as_deref(), Some("Move Clips"));
}

#[test]
fn saves_and_reloads_the_same_project() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, f) = open(tmp.path(), "Saved");
    let (b1, pad) = (id_of(&d, "Bass 1"), id_of(&d, "Pad"));
    d.move_clips(&[pad], 4.0, -1, false);
    d.split(&[b1], 10.0);
    d.undo(); // the split goes, the move stays
    d.split(&[id_of(&d, "Bass 1")], 6.0);
    assert!(d.dirty);
    d.save().unwrap();
    assert!(!d.dirty);
    assert!(!f.togeda.with_extension("togeda.tmp").exists());

    // The file opens again with the project crate's reader and holds what the editor showed.
    let op = session::open(&f.folder).unwrap();
    assert_eq!(format!("{:?}", op.tl.tracks.iter().map(|t| &t.clips).collect::<Vec<_>>()), format!("{:?}", d.timeline().tracks.iter().map(|t| &t.clips).collect::<Vec<_>>()));
    assert_eq!(op.song.project_id.as_deref(), Some("00000000-0000-4000-8000-0000000000a2"));
    assert_eq!(op.song.name, "Saved");
    // A second editor on the saved file sees the history: it can undo the first session's last step.
    let mut again = EditDoc::open_with(&f.togeda, "u1", Env::fixed_from(1_700_000_000_000.0, 5000)).unwrap();
    assert_eq!(spans(&again), spans(&d));
    again.split(&[id_of(&again, "Chords A")], 3.0);
    again.save().unwrap();
    assert_eq!(session::open(&f.folder).unwrap().tl.clip_count(), op.tl.clip_count() + 1);

    // The snapshot follows the edit: the right half of a split carries its source offset.
    let frames: HashMap<String, f64> = f.sounds.iter().map(|(_, h)| (h.clone(), 16.0 * 48000.0)).collect();
    let before = session::build_snapshot(&op.song, &op.tl, 48000, &frames);
    let mut dd = EditDoc::open_with(&f.togeda, "u1", Env::fixed_from(1_700_000_000_000.0, 9000)).unwrap();
    dd.split(&[id_of(&dd, "Chords A")], 6.0);
    let after = session::build_snapshot(&dd.song(), &dd.timeline(), 48000, &frames);
    assert_ne!(before.bytes, after.bytes);
    assert!(after.bytes.len() > before.bytes.len(), "one more clip");
}

fn dump_bin() -> Option<PathBuf> {
    let p = std::env::var_os("TOGEDA_DUMP").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../project/target/release/dump"));
    p.exists().then_some(p)
}

#[test]
fn the_typescript_reader_agrees_with_the_saved_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ready = std::process::Command::new("node").arg("--version").output().is_ok() && root.join("web/node_modules/loro-crdt").exists();
    let Some(dump) = dump_bin().filter(|_| ready) else {
        eprintln!("SKIPPED: needs node, `pnpm install` at the repo root and editor/project's `dump` (TOGEDA_DUMP)");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, f) = open(tmp.path(), "Parity");
    let (b1, pad, ca) = (id_of(&d, "Bass 1"), id_of(&d, "Pad"), id_of(&d, "Chords A"));
    d.move_clips(&[pad], 4.0, -1, false);
    d.split(&[b1.clone()], 10.0);
    d.trim(&ca, false, 9.0);
    d.split(&[ca], 6.0);
    d.undo(); // the last split goes
    d.delete(&[id_of(&d, "Bass 2")]);
    d.save().unwrap();

    let out = std::process::Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/parity.mjs"))
        .arg(&f.togeda)
        .env("TOGEDA_DUMP", dump)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "TS reader and Rust reader differ:\n{text}\n{}", String::from_utf8_lossy(&out.stderr));
    let last = text.lines().last().unwrap();
    let ts: Vec<(String, String, f64, f64, f64)> = serde_json::from_str(last).unwrap();
    let mut ts_sorted = ts;
    ts_sorted.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(ts_sorted, spans(&d), "the TS model reads the clips the editor wrote");
}
