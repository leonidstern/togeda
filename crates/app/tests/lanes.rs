//! Automation lanes without a window (M5b): edits and Undo against the made-up project, the saved file read back by the page's
//! TypeScript reader, the lanes in the ESN1 snapshot, and (with a daw-bridge-headless) an automated fader changing the level
//! that plays.
//!   DAW_BRIDGE_HEADLESS=/path/to/daw-bridge-headless TOGEDA_DUMP=/path/to/dump cargo test --release --test lanes
use gpui_timeline::edit::EditDoc;
use gpui_timeline::lanes::{ops, plan, Env as LaneEnv, Geo, Lanes, Mods};
use gpui_timeline::{fixture, session};
use project::edit::Env;
use project::types::AutoPt;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn open(root: &Path, name: &str) -> (EditDoc, fixture::Fixture) {
    let f = fixture::make_project(root, name).unwrap();
    (EditDoc::open_with(&f.togeda, "u1", Env::fixed(1_700_000_000_000.0)).unwrap(), f)
}
fn track(d: &EditDoc, name: &str) -> String { d.song().tracks.iter().find(|t| t.name == name).unwrap().id.clone() }
fn pts(d: &EditDoc, node: &str, target: &str) -> Vec<AutoPt> { ops::points(&d.song(), node, target).to_vec() }
fn add(d: &mut EditDoc, node: &str, target: &str, beat: f64, v: f64) {
    let p = pts(d, node, target);
    assert!(ops::apply(d, &plan::add_point(node, target, &p, beat * 960.0, v)), "added at beat {beat}");
}
fn run(d: &mut EditDoc, f: impl FnOnce(&EditDoc) -> plan::LaneEdit) -> bool { let e = f(d); ops::apply(d, &e) }
fn shape(d: &EditDoc, node: &str, target: &str) -> Vec<(f64, f64)> { pts(d, node, target).iter().map(|x| (x.tick, x.v)).collect() }

#[test]
fn points_are_added_moved_deleted_and_undone_by_name() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, _f) = open(tmp.path(), "Lanes");
    let pad = track(&d, "Pad");
    assert!(pts(&d, &pad, "vol").is_empty());
    add(&mut d, &pad, "vol", 0.0, -6.0);
    add(&mut d, &pad, "vol", 8.0, 0.0);
    add(&mut d, &pad, "vol", 16.0, -12.0);
    assert_eq!(shape(&d, &pad, "vol"), vec![(0.0, -6.0), (7680.0, 0.0), (15360.0, -12.0)]);
    assert!(ops::reads(&d.song(), &pad, "vol"), "the first point switches the lane on");
    assert_eq!(d.ed.undo.label(false), "Undo Add Automation Point");

    // Drag the middle point 2.2 beats later (snapped to the 2-beat grid: 5 grid steps) and a quarter of the travel down.
    let mid = pts(&d, &pad, "vol")[1].clone();
    let e = plan::move_points(&pad, "vol", &[mid.clone()], mid.tick, 960.0 * 2.2, -0.25, Some(1920.0));
    assert_eq!(e.name, "Move Automation Point");
    assert!(ops::apply(&mut d, &e));
    let now = pts(&d, &pad, "vol");
    assert_eq!(now.len(), 3, "the same point moved, no new one");
    assert_eq!((now[1].id.as_str(), now[1].tick), (mid.id.as_str(), 9600.0));
    assert!((now[1].v - -18.75).abs() < 1e-9, "a quarter of the fader's travel below 0 dB: {}", now[1].v);
    assert_eq!(d.ed.undo.label(false), "Undo Move Automation Point");

    // The line between points: a stretch moved up lifts both ends.
    let ends = plan::ends_at(&now, 4000.0);
    assert_eq!(ends.len(), 2);
    assert!(ops::apply(&mut d, &plan::move_segment(&pad, "vol", &ends, 0.1)));
    assert!(pts(&d, &pad, "vol")[0].v > -6.0 && pts(&d, &pad, "vol")[1].v > -18.75);

    // Delete a point; the line joins its neighbors.
    let id = pts(&d, &pad, "vol")[1].id.clone();
    assert!(ops::apply(&mut d, &plan::remove_points(&pad, "vol", &[id])));
    assert_eq!(pts(&d, &pad, "vol").len(), 2);
    assert_eq!(d.ed.undo.label(false), "Undo Delete Automation Point");

    // Read and Off are a shared switch with their own steps.
    assert!(ops::apply_read(&mut d, &pad, "vol", false));
    assert!(!ops::reads(&d.song(), &pad, "vol"));
    assert_eq!(pts(&d, &pad, "vol").len(), 2, "Off keeps the points");
    assert_eq!(d.ed.undo.label(false), "Undo Automation Off");

    // Undo walks back through every step by name, to a lane with nothing in it, and redo brings the last back.
    let mut names = vec![];
    while let Some(n) = d.undo() { names.push(n); }
    assert_eq!(names, ["Automation Off", "Delete Automation Point", "Move Automation Line", "Move Automation Point", "Add Automation Point", "Add Automation Point", "Add Automation Point"]);
    assert!(pts(&d, &pad, "vol").is_empty());
    assert_eq!(d.redo().as_deref(), Some("Add Automation Point"));
    assert_eq!(pts(&d, &pad, "vol").len(), 1);
}

/// The timeline's canvas: headers 260 px wide, ruler 56 px, tracks 64 px, 10 px a beat (a grid of 2 beats).
const HEADER_W: f32 = 260.0;
const RULER_H: f32 = 56.0;
fn with_env<R>(d: &EditDoc, f: impl FnOnce(&LaneEnv) -> R) -> R {
    let (tl, song) = (d.timeline(), d.song());
    f(&LaneEnv { tl: &tl, song: &song, geo: Geo::new(0.0, 0.0, 10.0, std::sync::Arc::new(gpui_timeline::rows::Rows::uniform(8, 64.0))), header_w: HEADER_W, ruler_h: RULER_H, origin: (0.0, 0.0), main: Some((8.0 * 64.0, 64.0)), name_dy: Default::default() })
}
/// Canvas coordinates of beat `b` at `frac` (0..1) of the lane in track row `ti`.
fn at(b: f64, ti: usize, frac: f64) -> (f32, f32) {
    let g = Geo::new(0.0, 0.0, 10.0, std::sync::Arc::new(gpui_timeline::rows::Rows::uniform(8, 64.0)));
    (HEADER_W + g.x_of(b * 960.0), RULER_H + g.y_of(ti, frac))
}
const NONE: Mods = Mods { shift: false, alt: false, cmd: false };
/// A press, the pointer going to `to`, the release; the edit written like the window writes it.
fn gesture(d: &mut EditDoc, l: &mut Lanes, from: (f32, f32), to: (f32, f32), m: Mods) -> (bool, bool) {
    let (took, now) = with_env(d, |e| l.press(e, from.0, from.1, m, 1));
    assert!(now.is_none());
    if !took { return (false, false); }
    with_env(d, |e| l.moved(e, to.0, to.1, m));
    let (_, edit) = with_env(d, |e| l.finish(e));
    let wrote = edit.as_ref().is_some_and(|e| ops::apply(d, e));
    (true, wrote)
}

#[test]
fn the_pointer_adds_moves_and_deletes_points_like_the_page() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, _f) = open(tmp.path(), "Pointer");
    let (pad, chords) = (track(&d, "Pad"), track(&d, "Chords"));
    let mut l = Lanes { show: true, ..Lanes::default() };

    // Free lane space on the Pad (it has no clip before beat 8): a click adds a point on the grid, at the height pressed.
    let p = at(2.9, 1, 0.5);
    assert_eq!(gesture(&mut d, &mut l, p, p, NONE), (true, true));
    let v = shape(&d, &pad, "vol");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].0, 1920.0, "2.9 beats snaps to the 2-beat grid");
    assert!((v[0].1 - gpui_timeline::mixer::values::pos_to_db(0.5)).abs() < 0.2, "half the fader's travel: {}", v[0].1);
    assert_eq!(d.ed.undo.label(false), "Undo Add Automation Point");

    // A drag in free space selects a time range and writes nothing (autoEdit.ts: "a drag selects a time range").
    let (from, to) = (at(0.2, 1, 0.9), at(1.4, 1, 0.2));
    assert_eq!(gesture(&mut d, &mut l, from, to, NONE), (true, false));
    assert!(l.has_range(&pad, "vol"));
    // A click in free space outside it adds the next point, on the grid.
    let p = at(5.2, 1, 0.2);
    assert_eq!(gesture(&mut d, &mut l, p, p, NONE), (true, true));
    assert_eq!(shape(&d, &pad, "vol").len(), 2);
    assert_eq!(shape(&d, &pad, "vol")[1].0, 5760.0, "beat 5.2 is nearer beat 6 than beat 4 on the 2-beat grid");

    // Drag the first point to the right and up; Cmd frees it from the grid.
    let first = pts(&d, &pad, "vol")[0].clone();
    let grab = at(2.0, 1, gpui_timeline::lanes::values::to_frac("vol", first.v));
    let (took, wrote) = gesture(&mut d, &mut l, grab, (grab.0 + 25.0, grab.1 - 10.0), NONE);
    assert!(took && wrote);
    let moved = pts(&d, &pad, "vol").into_iter().find(|p| p.id == first.id).unwrap();
    assert_eq!(moved.tick, 3840.0, "2.5 beats later (4.5), snapped to the grid of 2 beats: beat 4");
    assert!(moved.v > first.v, "up");
    assert_eq!(d.ed.undo.label(false), "Undo Move Automation Point");
    // A click without moving only picks: nothing is written.
    let steps = d.ed.undo.steps().0.len();
    let grab = at(moved.tick / 960.0, 1, gpui_timeline::lanes::values::to_frac("vol", moved.v));
    assert_eq!(gesture(&mut d, &mut l, grab, grab, NONE), (true, false));
    assert_eq!(d.ed.undo.steps().0.len(), steps);
    assert!(l.selected().contains(&moved.id));

    // The held drag shows in the frame before anything is written.
    with_env(&d, |e| l.press(e, grab.0, grab.1, NONE, 1));
    with_env(&d, |e| l.moved(e, grab.0, grab.1 - 20.0, NONE));
    let f = with_env(&d, |e| l.frame(e, 0..4));
    let shown = f.row(1).unwrap().pts.iter().find(|p| p.id == moved.id).unwrap().v;
    assert!(shown > moved.v, "the frame has the point where the pointer holds it");
    assert_eq!(pts(&d, &pad, "vol").iter().find(|p| p.id == moved.id).unwrap().v, moved.v, "the project doesn't yet");
    // Esc lets it go: nothing is written.
    let (used, edit) = l.key_core("escape", NONE, &d.song());
    assert!(used && edit.is_none() && !l.dragging());

    // Delete takes the picked points out (one step) and clears the pick.
    with_env(&d, |e| l.press(e, grab.0, grab.1, NONE, 1));
    with_env(&d, |e| l.finish(e));
    let (used, edit) = l.key_core("delete", NONE, &d.song());
    assert!(used && ops::apply(&mut d, &edit.unwrap()));
    assert_eq!(pts(&d, &pad, "vol").len(), 1);
    assert!(l.selected().is_empty());
    // A double-click removes the point under it.
    let last = pts(&d, &pad, "vol")[0].clone();
    let at_last = at(last.tick / 960.0, 1, gpui_timeline::lanes::values::to_frac("vol", last.v));
    let (took, edit) = with_env(&d, |e| l.press(e, at_last.0, at_last.1, NONE, 2));
    assert!(took && ops::apply(&mut d, &edit.unwrap()));
    assert!(pts(&d, &pad, "vol").is_empty());

    // On a clip: the line is the lane's, the clip's name bar and body are the clip's, Option-click on the body adds a point.
    add(&mut d, &chords, "vol", 0.0, -10.0);
    add(&mut d, &chords, "vol", 16.0, -10.0);
    let on_line = at(8.0, 0, gpui_timeline::lanes::values::to_frac("vol", -10.0));
    let (took, _) = with_env(&d, |e| l.press(e, on_line.0, on_line.1, NONE, 1));
    assert!(took, "the line over a clip's body is the lane's");
    let (_, edit) = with_env(&d, |e| l.finish(e));
    assert_eq!(edit.unwrap().name, "Add Automation Point", "a click on the line adds a point there");
    let name_bar = (HEADER_W + 80.0, RULER_H + 8.0);
    assert!(!with_env(&d, |e| l.press(e, name_bar.0, name_bar.1, NONE, 1)).0, "a clip's name bar is the clip's");
    let body_free = at(8.0, 0, 0.1);
    assert!(!with_env(&d, |e| l.press(e, body_free.0, body_free.1, NONE, 1)).0, "free space over a clip's body is the clip's");
    let alt = Mods { alt: true, ..NONE };
    let (took, _) = with_env(&d, |e| l.press(e, body_free.0, body_free.1, alt, 1));
    assert!(took, "Option-click adds a point over a clip");
    with_env(&d, |e| l.finish(e));

    // A hides the lanes: nothing takes a press then.
    let (used, edit) = l.key_core("a", NONE, &d.song());
    assert!(used && edit.is_none());
    assert!(!with_env(&d, |e| l.press(e, on_line.0, on_line.1, NONE, 1)).0);
    assert!(with_env(&d, |e| l.frame(e, 0..4)).rows.is_empty());
}

/// Main's row sits under the 8 tracks (top 512 under the ruler, 64 tall); its own rows follow it, 44 each.
fn main_at(b: f64, down: f32, h: f32, frac: f64) -> (f32, f32) {
    let g = Geo::new(0.0, 0.0, 10.0, std::sync::Arc::new(gpui_timeline::rows::Rows::uniform(8, 64.0))).main_row(down, h);
    (HEADER_W + g.x_of(b * 960.0), RULER_H + g.y_of(gpui_timeline::lanes::geo::MAIN, frac))
}

/// The made-up project has no Main node (the page and the app's own genesis make one): add it as they do.
fn give_main(d: &mut EditDoc) {
    let tree = d.ed.doc.get_tree("structure");
    let m = tree.create(loro::TreeParentId::Root).unwrap();
    let meta = tree.get_meta(m).unwrap();
    meta.insert("kind", "master").unwrap();
    meta.insert("name", "Master").unwrap();
    d.ed.doc.get_map("meta").insert("masterId", m.to_string()).unwrap();
    d.ed.doc.commit();
}

#[test]
fn main_has_lanes_like_a_track_and_plays_its_volume() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, f) = open(tmp.path(), "MainLane");
    give_main(&mut d);
    let main = ops::main_node(&d.song()).expect("a project has a Main").to_string();
    assert_eq!(ops::options(&d.song(), &main)[0].0, "vol");
    assert!(!ops::options(&d.song(), &main).iter().any(|o| o.0 == "pan"), "Main has no pan");
    let mut l = Lanes { show: true, ..Lanes::default() };

    // A click on Main's lane adds a volume point (the line over its row, as on a track).
    let p = main_at(2.9, 8.0 * 64.0, 64.0, 0.5);
    assert_eq!(gesture(&mut d, &mut l, p, p, NONE), (true, true));
    let v = shape(&d, &main, "vol");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].0, 1920.0);
    assert!((v[0].1 - gpui_timeline::mixer::values::pos_to_db(0.5)).abs() < 0.2);
    assert_eq!(d.ed.undo.label(false), "Undo Add Automation Point");
    // The point is found and dragged there, and the frame names Main's row.
    let first = pts(&d, &main, "vol")[0].clone();
    let grab = main_at(2.0, 8.0 * 64.0, 64.0, gpui_timeline::lanes::values::to_frac("vol", first.v));
    let (took, wrote) = gesture(&mut d, &mut l, grab, (grab.0 + 25.0, grab.1 - 10.0), NONE);
    assert!(took && wrote);
    assert_eq!(d.ed.undo.label(false), "Undo Move Automation Point");
    let fr = with_env(&d, |e| l.frame(e, 0..8));
    assert_eq!(fr.row(gpui_timeline::lanes::geo::MAIN).unwrap().label, "Volume");
    assert!(fr.main.is_some());
    // Over a track's row nothing of Main's is touched: a press above Main's top lands on the Pad (row 1).
    let on_track = at(2.9, 1, 0.5);
    assert_eq!(gesture(&mut d, &mut l, on_track, on_track, NONE), (true, true));
    assert_eq!(shape(&d, &main, "vol").len(), 1);

    // A lane in its own row under Main: its header-less row takes the press at its own height.
    l.set_own(&main, "fx:s1:Cutoff", true);
    let own = main_at(4.0, 8.0 * 64.0 + 64.0, 44.0, 0.25);
    assert_eq!(gesture(&mut d, &mut l, own, own, NONE), (true, true));
    assert_eq!(pts(&d, &main, "fx:s1:Cutoff").len(), 1);
    assert_eq!(shape(&d, &main, "vol").len(), 1, "the row's lane is its own");

    // Delete takes picked points out as on a track; Off keeps them but the engine no longer plays the lane.
    let frames: HashMap<String, f64> = f.sounds.iter().map(|(_, h)| (h.clone(), 16.0 * 48000.0)).collect();
    let plays = |d: &EditDoc| autos_in(&session::build_snapshot(&d.song(), &d.timeline(), 48000, &frames).bytes);
    let a = plays(&d);
    assert_eq!(a.len(), 2, "the Pad's and Main's volume lanes: {a:?}");
    let m = a.iter().find(|x| x.0 == -1).expect("Main's volume lane plays (track index -1)");
    assert_eq!(m.1, 0, "volume");
    assert!(ops::apply_read(&mut d, &main, "vol", false));
    assert!(plays(&d).iter().all(|x| x.0 != -1), "Off: Main's lane no longer plays");
}

#[test]
fn hold_and_typed_values_write_as_one_step_each() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, _f) = open(tmp.path(), "Hold");
    let t = track(&d, "Chords");
    add(&mut d, &t, "pan", 0.0, -1.0);
    add(&mut d, &t, "pan", 4.0, 1.0);
    let a = pts(&d, &t, "pan")[0].clone();
    assert!(run(&mut d, |d| plan::toggle_hold(&t, "pan", &pts(d, &t, "pan"), &[a.id.clone()])));
    assert_eq!(shape(&d, &t, "pan"), vec![(0.0, -1.0), (3840.0, -1.0), (3840.0, 1.0)], "the value holds, then jumps");
    assert!(plan::is_held(&pts(&d, &t, "pan"), &a.id));
    assert!(run(&mut d, |d| plan::toggle_hold(&t, "pan", &pts(d, &t, "pan"), &[a.id.clone()])));
    assert_eq!(shape(&d, &t, "pan"), vec![(0.0, -1.0), (3840.0, 1.0)], "Hold off gives the line back");
    // Typed Time and Value (Bitwig's inspector).
    assert!(ops::apply(&mut d, &plan::set_point(&t, "pan", &a, Some(480.0), Some(-0.5))));
    assert_eq!(shape(&d, &t, "pan")[0], (480.0, -0.5));
}

#[test]
fn a_protected_track_refuses_lane_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, _f) = open(tmp.path(), "Protected");
    let t = track(&d, "Bass");
    add(&mut d, &t, "vol", 0.0, 0.0);
    d.ed.tx("Protect Track", |e| e.set_protected(&[t.clone()], true, "Anna"));
    assert!(d.ed.protected_by(&t).is_some());
    let label = d.ed.undo.label(false);
    assert!(!run(&mut d, |d| plan::add_point(&t, "vol", &pts(d, &t, "vol"), 960.0, -3.0)));
    assert_eq!(d.ed.undo.label(false), label, "a refused edit leaves no step");
    assert_eq!(pts(&d, &t, "vol").len(), 1);
}

#[test]
fn saved_lanes_reload_and_reach_the_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, f) = open(tmp.path(), "Saved");
    let (pad, chords) = (track(&d, "Pad"), track(&d, "Chords"));
    let frames: HashMap<String, f64> = f.sounds.iter().map(|(_, h)| (h.clone(), 16.0 * 48000.0)).collect();
    let plain = session::build_snapshot(&d.song(), &d.timeline(), 48000, &frames);
    add(&mut d, &pad, "vol", 0.0, -6.0);
    add(&mut d, &pad, "vol", 8.0, -30.0);
    add(&mut d, &chords, "pan", 4.0, 0.5);
    add(&mut d, &chords, "fx:s1:Cutoff", 4.0, 0.25);
    d.save().unwrap();
    let op = session::open(&f.folder).unwrap();
    assert_eq!(ops::points(&op.song, &pad, "vol").iter().map(|p| (p.tick, p.v)).collect::<Vec<_>>(), vec![(0.0, -6.0), (7680.0, -30.0)]);
    assert_eq!(ops::points(&op.song, &chords, "fx:s1:Cutoff").len(), 1, "a plug-in lane is saved");

    // The snapshot has the lanes in Read with points: volume of Pad (kind 0), pan of Chords (kind 1). Not the plug-in's.
    let with = session::build_snapshot(&op.song, &op.tl, 48000, &frames);
    assert_ne!(plain.bytes, with.bytes);
    assert!(autos_in(&plain.bytes).is_empty());
    let autos = autos_in(&with.bytes);
    assert_eq!(autos.len(), 2, "{autos:?}");
    let pad_i = op.tl.tracks.iter().position(|t| t.id == pad).unwrap() as i32;
    let chords_i = op.tl.tracks.iter().position(|t| t.id == chords).unwrap() as i32;
    let vol = autos.iter().find(|a| a.0 == pad_i && a.1 == 0).unwrap();
    // Frames at 48 kHz and 120 BPM: a beat is 24000; the values are fader positions (-6 dB: 0.72, -30 dB: 0.4).
    assert_eq!(vol.2.iter().map(|p| p.0).collect::<Vec<_>>(), vec![0.0, 8.0 * 24000.0]);
    assert!((vol.2[0].1 - 0.72).abs() < 1e-5 && (vol.2[1].1 - 0.4).abs() < 1e-5, "{:?}", vol.2);
    let pan = autos.iter().find(|a| a.0 == chords_i && a.1 == 1).unwrap();
    assert_eq!(pan.2, vec![(4.0 * 24000.0, 0.5)]);

    // Off: the lane stays in the file but not in the snapshot.
    ops::apply_read(&mut d, &pad, "vol", false);
    let off = session::build_snapshot(&d.song(), &d.timeline(), 48000, &frames);
    assert_eq!(autos_in(&off.bytes).len(), 1);
}

/// (track index, kind, points (frame, value)) of every automation record in an ESN1 buffer.
fn autos_in(b: &[u8]) -> Vec<(i32, u8, Vec<(f64, f32)>)> {
    let mut at = 8;
    let mut out = vec![];
    while at + 5 <= b.len() {
        let n = u32::from_le_bytes(b[at + 1..at + 5].try_into().unwrap()) as usize;
        let body = &b[at + 5..at + 5 + n];
        if b[at] == 7 {
            let (i, kind, cnt) = (i32::from_le_bytes(body[0..4].try_into().unwrap()), body[4], u32::from_le_bytes(body[5..9].try_into().unwrap()) as usize);
            let pts = (0..cnt).map(|k| {
                let o = 9 + k * 12;
                (f64::from_le_bytes(body[o..o + 8].try_into().unwrap()), f32::from_le_bytes(body[o + 8..o + 12].try_into().unwrap()))
            }).collect();
            out.push((i, kind, pts));
        }
        at += 5 + n;
    }
    out
}

fn dump_bin() -> Option<PathBuf> {
    let p = std::env::var_os("TOGEDA_DUMP").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/release/dump"));
    p.exists().then_some(p)
}

#[test]
fn the_typescript_reader_agrees_with_the_saved_lanes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ready = Command::new("node").arg("--version").output().is_ok() && root.join("web/node_modules/loro-crdt").exists();
    let Some(dump) = dump_bin().filter(|_| ready) else {
        eprintln!("SKIPPED: needs node, `pnpm install` at the repo root and crates/project's `dump` (TOGEDA_DUMP)");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let (mut d, f) = open(tmp.path(), "LaneParity");
    let (pad, bass) = (track(&d, "Pad"), track(&d, "Bass"));
    add(&mut d, &pad, "vol", 0.0, -6.0);
    add(&mut d, &pad, "vol", 8.0, 0.0);
    add(&mut d, &pad, "vol", 16.0, -12.0);
    add(&mut d, &bass, "pan", 2.0, -0.75);
    add(&mut d, &bass, "fx:s1:Cutoff", 2.0, 0.5);
    let mid = pts(&d, &pad, "vol")[1].clone();
    ops::apply(&mut d, &plan::move_points(&pad, "vol", &[mid], 7680.0, 1000.0, 0.1, Some(960.0)));
    let first = pts(&d, &pad, "vol")[0].clone();
    run(&mut d, |d| plan::toggle_hold(&pad, "vol", &pts(d, &pad, "vol"), &[first.id]));
    run(&mut d, |d| plan::remove_points(&bass, "pan", &[pts(d, &bass, "pan")[0].id.clone()]));
    ops::apply_read(&mut d, &bass, "fx:s1:Cutoff", false);
    d.undo(); // the Off goes: the lane reads again
    d.save().unwrap();

    let out = Command::new("node").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/parity.mjs")).arg(&f.togeda).env("TOGEDA_DUMP", dump).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "TS reader and Rust reader differ on the saved lanes:\n{text}\n{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("PASS"));
}

// ---------- the app ----------

struct Headless { child: Child, data: PathBuf, _tmp: tempfile::TempDir }
impl Drop for Headless {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}
fn start(bin: &PathBuf) -> Headless {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = Command::new(bin)
        .env("DAW_BRIDGE_DATA", &data)
        .env("DAW_BRIDGE_PORT", port.to_string())
        .env("DAW_BRIDGE_FORMATS", "test")
        .env("DAW_BRIDGE_APP_ORIGIN", "http://127.0.0.1:47801")
        .env("DAW_BRIDGE_SONGS", tmp.path().join("Music"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("starts daw-bridge-headless");
    Headless { child, data, _tmp: tmp }
}

/// The Chords track plays at its fader; an automated volume lane on it moves what the app plays: a lane at -40 dB is nearly
/// silent, a ramp is quieter at the end than at the start, and Off gives the fader's own level back. The other tracks keep
/// their level.
#[tokio::test(flavor = "multi_thread")]
async fn an_automated_volume_lane_changes_the_level_that_plays() {
    let Some(bin) = std::env::var("DAW_BRIDGE_HEADLESS").ok().map(PathBuf::from) else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let app = start(&bin);
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Ride").unwrap();
    let op = session::open(&f.folder).unwrap();
    let live = session::connect(&op, &app.data, 256).await.unwrap();
    let mut doc = EditDoc::open_with(&f.togeda, "u1", Env::fixed(1_700_000_000_000.0)).unwrap();
    let chords = track(&doc, "Chords");
    let sig = op.song.sig;
    let level = |i: usize| live.meters.lock().unwrap().get(i).copied().unwrap_or(0.0); // peaks per snapshot track
    let play = |beat: f64, ms: u64| { live.play_from(beat, sig).unwrap(); async move { tokio::time::sleep(Duration::from_millis(ms)).await } };

    // Before: the fader's own level.
    play(0.0, 900).await;
    let before = level(0);
    live.stop().unwrap();
    assert!(before > 0.1, "Chords sounds at its fader: {before}");

    // A flat lane at -40 dB over the whole clip.
    add(&mut doc, &chords, "vol", 0.0, -40.0);
    add(&mut doc, &chords, "vol", 32.0, -40.0);
    live.resend(&doc.song(), &doc.timeline()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    play(0.0, 900).await;
    let ducked = level(0);
    live.stop().unwrap();
    assert!(ducked < before * 0.1, "the lane's -40 dB is heard: {ducked} against {before}");
    // Another track keeps its level: the Pad starts at beat 8 and has no lane.
    play(8.0, 700).await;
    assert!(level(1) > 0.05, "the Pad is untouched: {}", level(1));
    live.stop().unwrap();

    // Off: the lane stays, the fader's level is back.
    ops::apply_read(&mut doc, &chords, "vol", false);
    live.resend(&doc.song(), &doc.timeline()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    play(0.0, 900).await;
    let off = level(0);
    live.stop().unwrap();
    assert!(off > before * 0.8, "Off plays the fader again: {off} against {before}");

    // A ramp from 0 dB at beat 0 down to -60 at beat 12: the end of it is much quieter than the start.
    let lane = pts(&doc, &chords, "vol");
    ops::apply(&mut doc, &plan::remove_points(&chords, "vol", &lane.iter().map(|p| p.id.clone()).collect::<Vec<_>>()));
    add(&mut doc, &chords, "vol", 0.0, 0.0);
    add(&mut doc, &chords, "vol", 12.0, -60.0);
    ops::apply_read(&mut doc, &chords, "vol", true);
    live.resend(&doc.song(), &doc.timeline()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    play(0.0, 700).await;
    let early = level(0);
    live.stop().unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    play(10.0, 700).await;
    let late = level(0);
    live.stop().unwrap();
    assert!(early > late * 3.0, "the ride goes down: {early} then {late}");
    // (A headless build without audio gear answers the interface question with "unsupported": not a lane problem.)
    assert!(live.errors.lock().unwrap().iter().all(|e| e.contains("unsupported")), "{:?}", live.errors.lock().unwrap());
}

/// Makes a project with lanes on every track for a screenshot: `LANES_SHOT_DIR=/dir cargo test --release --test lanes shot_project -- --ignored`,
/// then `gpui-timeline /dir/Lanes --no-app --seconds 4` (under xvfb-run, `import -window root`).
#[test]
#[ignore]
fn shot_project() {
    let Some(dir) = std::env::var_os("LANES_SHOT_DIR").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let f = fixture::make_project(&dir, "Lanes").unwrap();
    let mut d = EditDoc::open_with(&f.togeda, "u1", Env::fixed(1_700_000_000_000.0)).unwrap();
    let (chords, pad, bass, lead) = (track(&d, "Chords"), track(&d, "Pad"), track(&d, "Bass"), track(&d, "Lead"));
    for (b, v) in [(0.0, -3.0), (6.0, -3.0), (10.0, -18.0), (14.0, -6.0), (24.0, 0.0)] { add(&mut d, &chords, "vol", b, v); }
    for (b, v) in [(8.0, -1.0), (16.0, 1.0), (24.0, -0.5)] { add(&mut d, &pad, "pan", b, v); }
    for (b, v) in [(0.0, -9.0), (12.0, -9.0), (20.0, -30.0), (28.0, -4.0)] { add(&mut d, &bass, "vol", b, v); }
    let first = pts(&d, &bass, "vol")[0].id.clone();
    run(&mut d, |d| plan::toggle_hold(&bass, "vol", &pts(d, &bass, "vol"), &[first]));
    add(&mut d, &lead, "vol", 0.0, 0.0);
    ops::apply_read(&mut d, &lead, "vol", false);
    d.save().unwrap();
}