//! Undo and redo with tracks, markers by several people, the start timecode and files' time stamps (undo-test.mjs).
use loro::LoroDoc;
use togeda_project::edit::{Editor, Env, NewClip};

fn open(name: &str, peer: u64) -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(peer).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, name, Env::fixed_from(1_700_000_000_000.0, peer * 1000))
}
fn sync(eds: &[&Editor]) {
    for a in eds { for b in eds { if !std::ptr::eq(*a, *b) { b.doc.import(&a.doc.export(loro::ExportMode::updates(&b.doc.oplog_vv())).unwrap()).unwrap(); } } }
    for e in eds { e.remote_changed(); }
}

/// Loro's redo makes an undone tree node again under a new tree id; the track keeps the id it was made with, so its
/// clip, its send and edits by id still find it, every time, and a collaborator sees the same id.
#[test]
fn redo_brings_a_track_back_under_its_id() {
    let mut m = open("anna", 7);
    let ret = m.add_return("Reverb").unwrap();
    let t = m.tx("Import Audio", |e| {
        let t = e.add_track("Vox", None, None);
        e.add_clip(NewClip::audio(&t, 0.0, &"a".repeat(64), 48000.0, "Vox"), true);
        t
    });
    m.tx("Send", |e| e.set_send(&t, &ret, -6.0, false));
    m.undo().unwrap();
    m.undo().unwrap();
    let s = m.song();
    assert!(s.tracks.is_empty() && s.clips.is_empty(), "the track and its clip were one step");
    for round in 0..3 {
        m.redo().unwrap();
        m.redo().unwrap();
        let s = m.song();
        assert_eq!(s.tracks.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), [t.as_str()], "round {round}");
        assert_eq!(s.clips[0].span.t, t, "the clip is on that track");
        assert_eq!(s.tracks[0].sends.get(&ret).map(|x| x.0), Some(-6.0), "its send is there");
        if round < 2 { m.undo().unwrap(); m.undo().unwrap(); }
    }
    m.set_track(&t, togeda_project::edit::TrackFields { volume_db: Some(-3.0), ..Default::default() });
    assert_eq!(m.song().tracks[0].volume_db, -3.0, "edits reach the redone track by its id");
    let ben = open("ben", 8);
    sync(&[&m, &ben]);
    let s = ben.song();
    assert_eq!((s.tracks[0].id.as_str(), s.clips[0].span.t.as_str()), (t.as_str(), t.as_str()));
}

/// Three people edit sections at once: a rename and a move both stay; a delete wins over both. A marker stored as
/// one plain value (projects from before) reads and renames.
#[test]
fn sections_edited_by_three_people_at_once() {
    let (mut a, mut b, mut c) = (open("anna", 1), open("ben", 2), open("cleo", 3));
    sync(&[&a, &b, &c]);
    let v = a.add_marker(1920.0, "Verse");
    let ch = a.add_marker(7680.0, "Chorus");
    sync(&[&a, &b, &c]);
    a.set_marker(&v, None, Some("Verse 1"), None);
    b.set_marker(&v, Some(3840.0), None, None);
    sync(&[&a, &b, &c]);
    let got = c.song().markers.iter().find(|x| x.id == v).cloned().unwrap();
    assert_eq!((got.name.as_str(), got.tick), ("Verse 1", 3840.0));
    a.set_marker(&ch, None, Some("Hook"), None);
    b.set_marker(&ch, Some(9600.0), None, None);
    c.delete_marker(&ch);
    sync(&[&a, &b, &c]);
    for e in [&a, &b, &c] { assert!(!e.song().markers.iter().any(|x| x.id == ch), "a delete at the same time wins"); }
    let mut old = open("anna", 4);
    old.doc.get_map("markers").insert("m1", loro::LoroValue::from(serde_json::json!({ "tick": 960, "name": "Intro" }))).unwrap();
    old.doc.commit();
    old.remote_changed();
    old.set_marker("m1", None, Some("Start"), None);
    let ms = old.song().markers.clone();
    assert_eq!((ms.len(), ms[0].tick, ms[0].name.as_str(), ms[0].time), (1, 960.0, "Start", false));
}

/// The start timecode is shared; a file's time stamp stays when it moves into a folder and goes with Undo.
#[test]
fn start_timecode_and_time_stamps() {
    let mut a = open("anna", 1);
    let b = open("ben", 2);
    assert!(a.song().picture.start_tc.is_none(), "a new project starts at 00:00:00:00");
    a.set_start_tc(86_400.0, 24.0, false);
    sync(&[&a, &b]);
    assert_eq!(b.song().picture.start_tc, Some(serde_json::json!([86_400, 24.0, false])), "shared");
    let h = "f".repeat(64);
    a.add_file(&h, "Take.wav", 48000.0, None, true);
    a.tx("Spot", |e| e.set_file_stamp(&h, 3600.0, true));
    let stamp = |e: &Editor| e.song().files.iter().find(|f| f.hash == h).unwrap().stamp;
    assert_eq!(stamp(&a), Some(3600.0));
    let folder = a.add_folder("Takes");
    a.move_files(&[h.clone()], Some(&folder));
    assert_eq!(stamp(&a), Some(3600.0), "moving a file keeps its time stamp");
    a.undo().unwrap();
    a.undo().unwrap();
    a.undo().unwrap();
    assert_eq!(stamp(&a), None, "undo takes the time stamp off again");
}

/// The Undo History list: each step once, oldest first, a drag one row, an unnamed step named by what it wrote; going
/// back leaves the later ones for Redo, next first; a new edit drops them.
#[test]
fn the_undo_history_list() {
    use togeda_project::edit::TrackFields;
    let mut m = open("anna", 1);
    let names = |l: &[togeda_project::edit::undo::Step]| l.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join(",");
    let a = m.tx("Add Track", |e| e.add_track("Bass", None, None));
    m.tx("Rename", |e| e.set_track(&a, TrackFields { name: Some("Bass 2".into()), ..Default::default() }));
    m.tx("Plug-in Parameter", |e| { e.hold(); for i in 1..=5 { e.set_track(&a, TrackFields { volume_db: Some(-(i as f64)), ..Default::default() }); } });
    m.release();
    m.set_track(&a, TrackFields { pan: Some(0.5), ..Default::default() });
    let (u, r) = m.undo_steps();
    assert_eq!(names(&u), "Add Track,Rename,Plug-in Parameter,Change Tracks");
    assert!(r.is_empty() && u.iter().all(|s| s.at > 0.0));
    m.undo().unwrap();
    m.undo().unwrap();
    let t = m.song().tracks[0].clone();
    assert_eq!((t.name.as_str(), t.volume_db, t.pan), ("Bass 2", 0.0, 0.0), "back to just after Rename");
    let (u, r) = m.undo_steps();
    assert_eq!((names(&u).as_str(), names(&r).as_str()), ("Add Track,Rename", "Plug-in Parameter,Change Tracks"));
    m.redo().unwrap();
    m.redo().unwrap();
    assert_eq!(m.song().tracks[0].pan, 0.5);
    m.undo().unwrap();
    m.undo().unwrap();
    m.undo().unwrap();
    m.tx("Mute", |e| e.set_track(&a, TrackFields { mute: Some(true), ..Default::default() }));
    let (u, r) = m.undo_steps();
    assert_eq!(names(&u), "Add Track,Mute");
    assert!(r.is_empty(), "a new edit drops what Redo had");
}
