//! The piano roll's writes against the made-up project (no window): add, move, resize, velocity, chance, delete and
//! Quantize through `Editor::write_notes` as named undo steps, undo and redo, save and reload, refusals, and the page's
//! TypeScript reader reading the saved file (it skips, saying so, without node, the web dependencies and `dump`).
use gpui_timeline::edit::EditDoc;
use gpui_timeline::roll::{clip_data, ops};
use gpui_timeline::{fixture, session};
use project::edit::Env;
use project::types::Note;
use std::path::{Path, PathBuf};

fn open(root: &Path, name: &str) -> (EditDoc, fixture::Fixture) {
    let f = fixture::make_project(root, name).unwrap();
    (EditDoc::open_with(&f.togeda, "u1", Env::fixed(1_700_000_000_000.0)).unwrap(), f)
}
fn clip_id(d: &EditDoc, name: &str) -> String { d.song().clips.iter().find(|c| c.name == name).unwrap().id.clone() }
fn notes(d: &EditDoc, clip: &str) -> Vec<Note> { clip_data(&d.song(), clip).unwrap().notes }
fn brief(ns: &[Note]) -> Vec<(String, i64, f64, f64, i64, Option<f64>)> {
    let mut v: Vec<_> = ns.iter().map(|n| (n.id.clone(), n.p, n.t, n.d, n.v, n.c)).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}
fn new_note(p: i64, t: f64, d: f64) -> Note { Note { id: String::new(), p, t, d, v: 100, lk: false, c: None, r: None, off: false, op: None } }
fn write(d: &mut EditDoc, name: &str, clip: &str, put: Vec<Note>, remove: Vec<String>) -> Option<Vec<String>> {
    let r = d.ed.tx(name, |e| e.write_notes(clip, &put, &remove, true));
    d.dirty = true;
    r
}

#[test]
fn reads_the_clip_the_way_the_roll_shows_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (d, _f) = open(tmp.path(), "Reads");
    let riff = clip_id(&d, "Riff 2");
    let c = clip_data(&d.song(), &riff).unwrap();
    assert_eq!(c.notes.len(), 8);
    assert_eq!(c.track, "Lead");
    assert_eq!((c.clip.0, c.clip.1, c.shift), (8.0 * 960.0, 16.0 * 960.0, 8.0 * 960.0), "a clip at beat 8, 8 beats long: source tick 0 sits at its start");
    assert_eq!(c.bar, 3840.0);
    assert!(clip_data(&d.song(), &clip_id(&d, "Pad")).is_none(), "an audio clip has no roll");
    assert_eq!(gpui_timeline::roll::first_midi_clip(&d.song(), &[clip_id(&d, "Pad"), riff.clone()]), Some(riff));
}

#[test]
fn every_gesture_is_one_named_undo_step() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, _f) = open(tmp.path(), "Steps");
    let clip = clip_id(&d, "Riff 1");
    let before = brief(&notes(&d, &clip));
    assert_eq!(before.len(), 8);

    // Add Note: a new id, the rest untouched.
    let ids = write(&mut d, "Add Note", &clip, vec![new_note(61, 3840.0, 240.0)], vec![]).unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(notes(&d, &clip).len(), 9);
    assert_eq!(d.ed.undo.label(false), "Undo Add Note");
    let added = notes(&d, &clip).into_iter().find(|n| n.id == ids[0]).unwrap();
    assert_eq!((added.p, added.t, added.d, added.v), (61, 3840.0, 240.0, 100));

    // Move Note keeps the id: pitch up two, a sixteenth later.
    let first = before[0].0.clone();
    let mut m = notes(&d, &clip).into_iter().find(|n| n.id == first).unwrap();
    (m.p, m.t) = (m.p + 2, m.t + 240.0);
    assert_eq!(write(&mut d, "Move Note", &clip, vec![m.clone()], vec![]).unwrap(), vec![first.clone()]);
    let now = notes(&d, &clip);
    assert_eq!(now.len(), 9, "a move is not an add");
    let moved = now.iter().find(|n| n.id == first).unwrap();
    assert_eq!((moved.p, moved.t), (m.p, m.t));
    assert_eq!(d.ed.undo.label(false), "Undo Move Note");

    // Resize, velocity and chance on the same note.
    let mut r = moved.clone();
    r.d = 1200.0;
    write(&mut d, "Resize Note", &clip, vec![r.clone()], vec![]).unwrap();
    r.v = 40;
    write(&mut d, "Set Velocity", &clip, vec![r.clone()], vec![]).unwrap();
    r.c = Some(0.5);
    write(&mut d, "Set Chance", &clip, vec![r.clone()], vec![]).unwrap();
    let n = notes(&d, &clip).into_iter().find(|n| n.id == first).unwrap();
    assert_eq!((n.d, n.v, n.c), (1200.0, 40, Some(0.5)));
    r.c = None;
    write(&mut d, "Set Chance", &clip, vec![r], vec![]).unwrap();
    assert_eq!(notes(&d, &clip).into_iter().find(|n| n.id == first).unwrap().c, None, "100 % is no chance");

    // Quantize through the roll's own function: starts onto an eighth.
    let picked: Vec<Note> = notes(&d, &clip);
    let q = ops::quantize(&picked, ops::Quantize::to_grid(480.0), 0.0);
    let changed: Vec<Note> = q.into_iter().zip(&picked).filter(|(a, b)| a.t != b.t).map(|(a, _)| a).collect();
    assert!(!changed.is_empty());
    write(&mut d, "Quantize Notes", &clip, changed, vec![]).unwrap();
    assert!(notes(&d, &clip).iter().all(|n| n.t % 480.0 == 0.0), "every start is on the grid");
    assert_eq!(d.ed.undo.label(false), "Undo Quantize Notes");

    // Delete Notes.
    let gone: Vec<String> = notes(&d, &clip).iter().take(3).map(|n| n.id.clone()).collect();
    write(&mut d, "Delete Notes", &clip, vec![], gone.clone()).unwrap();
    assert_eq!(notes(&d, &clip).len(), 6);

    // Undo walks back through the names, one step each; redo goes forward.
    let mut names = vec![];
    while let Some(n) = d.undo() { names.push(n); }
    assert_eq!(names, ["Delete Notes", "Quantize Notes", "Set Chance", "Set Chance", "Set Velocity", "Resize Note", "Move Note", "Add Note"]);
    assert_eq!(brief(&notes(&d, &clip)), before, "back to the file as it was");
    assert_eq!(d.redo().as_deref(), Some("Add Note"));
    assert_eq!(notes(&d, &clip).len(), 9);
}

#[test]
fn values_are_clamped_and_refusals_hold() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, _f) = open(tmp.path(), "Refuses");
    let clip = clip_id(&d, "Riff 1");
    let mut wild = new_note(200, -50.0, 0.0);
    wild.v = 999;
    wild.c = Some(0.004);
    let ids = write(&mut d, "Add Note", &clip, vec![wild], vec![]).unwrap();
    let n = notes(&d, &clip).into_iter().find(|n| n.id == ids[0]).unwrap();
    assert_eq!((n.p, n.t, n.d, n.v, n.c), (127, 0.0, 1.0, 127, Some(0.0)));

    // A note a collaborator removed isn't brought back by a late write.
    let mut ghost = new_note(60, 0.0, 10.0);
    ghost.id = "no-such-note".into();
    assert_eq!(write(&mut d, "Move Note", &clip, vec![ghost], vec![]).unwrap(), Vec::<String>::new());
    assert!(notes(&d, &clip).iter().all(|n| n.id != "no-such-note"));

    // An audio clip takes no notes; the model refuses and nothing changes.
    let pad = clip_id(&d, "Pad");
    let count = d.song().clips.len();
    assert!(write(&mut d, "Add Note", &pad, vec![new_note(60, 0.0, 10.0)], vec![]).is_none());
    assert_eq!(d.song().clips.len(), count);
}

#[test]
fn saves_and_reloads_the_notes() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, f) = open(tmp.path(), "Saved Roll");
    let clip = clip_id(&d, "Riff 1");
    write(&mut d, "Add Note", &clip, vec![new_note(65, 1920.0, 480.0)], vec![]).unwrap();
    let victim = notes(&d, &clip)[0].id.clone();
    write(&mut d, "Delete Note", &clip, vec![], vec![victim]).unwrap();
    d.save().unwrap();
    let op = session::open(&f.folder).unwrap();
    let saved = clip_data(&op.song, &clip).unwrap().notes;
    assert_eq!(brief(&saved), brief(&notes(&d, &clip)));
    // The timeline's own view of the clip follows (the snapshot the app plays is built from it).
    assert_eq!(op.tl.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip).unwrap().notes.len(), 8);
}

fn dump_bin() -> Option<PathBuf> {
    let p = std::env::var_os("TOGEDA_DUMP").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../project/target/release/dump"));
    p.exists().then_some(p)
}

#[test]
fn the_typescript_reader_agrees_with_the_saved_notes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ready = std::process::Command::new("node").arg("--version").output().is_ok() && root.join("web/node_modules/loro-crdt").exists();
    let Some(dump) = dump_bin().filter(|_| ready) else {
        eprintln!("SKIPPED: needs node, `pnpm install` at the repo root and editor/project's `dump` (TOGEDA_DUMP)");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, f) = open(tmp.path(), "Roll Parity");
    let clip = clip_id(&d, "Riff 1");
    write(&mut d, "Add Note", &clip, vec![new_note(61, 3840.0, 240.0)], vec![]).unwrap();
    let mut n = notes(&d, &clip)[2].clone();
    (n.t, n.d, n.v, n.c) = (n.t + 240.0, 1200.0, 40, Some(0.5));
    write(&mut d, "Edit Note", &clip, vec![n], vec![]).unwrap();
    let gone = notes(&d, &clip)[5].id.clone();
    write(&mut d, "Delete Note", &clip, vec![], vec![gone]).unwrap();
    write(&mut d, "Add Note", &clip, vec![new_note(70, 100.0, 50.0)], vec![]).unwrap();
    d.undo(); // the last add goes
    d.save().unwrap();

    let out = std::process::Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/roll_parity.mjs"))
        .arg(&f.togeda)
        .arg("Riff 1")
        .env("TOGEDA_DUMP", dump)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "TS reader and Rust reader differ:\n{text}\n{}", String::from_utf8_lossy(&out.stderr));
    let ts: Vec<(String, i64, f64, f64, i64, Option<f64>)> = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(ts, brief(&notes(&d, &clip)), "the TS model reads the notes the roll wrote");
    assert_eq!(ts.len(), 8, "8 + added - deleted");
}
