use super::fixtures::{edit, OldData};
use super::*;
use loro::{ExportMode, LoroDoc};
use serde_json::json;
use std::collections::BTreeMap;

const ID: &str = "00000000-0000-4000-8000-0000000000a2"; // fixture::make_project's

fn file_doc(file: &Path) -> (LoroDoc, Option<LoroDoc>) {
    let p = project::read_parts(file).unwrap();
    let d = LoroDoc::new();
    d.import(&p.song).unwrap();
    let c = p.comments.map(|b| { let c = LoroDoc::new(); c.import(&b).unwrap(); c });
    (d, c)
}
fn has(doc: &LoroDoc, map: &str, key: &str) -> bool { doc.get_map(map).get(key).is_some() }

#[test]
fn kept_names_round_trip() {
    assert_eq!(kept_file("outbox:1"), "outbox%3A1.json");
    assert_eq!(kept_file(".x"), "%2Ex.json");
    assert_eq!(kept_key("preset%3Aab-c.json").as_deref(), Some("preset:ab-c"));
}

#[test]
fn the_working_copys_edits_come_into_the_file_and_nothing_goes() {
    let tmp = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(&tmp.path().join("Music"), "Night").unwrap().togeda;
    let old = OldData::new(&tmp.path().join("data"));
    // The old window's copy: the file's history, then its own edits (a snapshot after one, two more in the log, the
    // last not acked: an online project's unsent edit); comments only it has.
    let (base, _) = file_doc(&file);
    let win = base.fork();
    win.set_peer_id(777).unwrap();
    edit(&win, "mig", "one", "1");
    let snap = win.fork();
    let u2 = edit(&win, "mig", "two", "2");
    let u3 = edit(&win, "mig", "three", "3");
    let notes = LoroDoc::new();
    notes.set_peer_id(777).unwrap();
    let n1 = edit(&notes, "threads", "t1", "hello");
    old.doc(ID, Some(&snap), &[u2, u3], 1, &[777]);
    old.doc(&format!("{ID}-comments"), None, &[n1], 0, &[777]);
    // Meanwhile the native editor wrote its own edit to the file: it must stay.
    {
        let mut parts = project::read_parts(&file).unwrap();
        let d = LoroDoc::new();
        d.import(&parts.song).unwrap();
        edit(&d, "mig", "native", "n");
        parts.song = d.export(ExportMode::Snapshot).unwrap();
        project::file::write_parts(&file, &parts, 0.0).unwrap();
    }
    let o = Old::at(&old.dir);
    let mut prefs: BTreeMap<String, Value> = BTreeMap::new();
    let m = docs::bring_in(&o, &mut prefs, &file).unwrap();
    assert!(matches!(m, docs::Merge::Brought { song: 3, comments: 1 }), "{m:?}");
    let (d, c) = file_doc(&file);
    for k in ["one", "two", "three", "native"] { assert!(has(&d, "mig", k), "{k}"); }
    assert!(has(c.as_ref().unwrap(), "threads", "t1"));
    // The unsent edit's writer is one the window's rooms send from (collab.rs: every peer in the doc but its own).
    assert!(crate::share::peers_of(&d).contains(&777));
    // Again: nothing to do, and the file is still whole.
    assert_eq!(docs::bring_in(&o, &mut prefs, &file).unwrap(), docs::Merge::Nothing);
    assert!(Editor::open_ok(&file));
    // A new edit in the copy (the old window ran once more) comes in too.
    let u4 = edit(&win, "mig", "four", "4");
    std::fs::write(old.dir.join("Docs").join(ID).join("log").join("000000000003.upd"), u4).unwrap();
    assert!(matches!(docs::bring_in(&o, &mut prefs, &file).unwrap(), docs::Merge::Brought { song: 1, comments: 0 }));
    assert!(has(&file_doc(&file).0, "mig", "four"));
    // A copy with no snapshot, only updates on top of the file's history (the old window's log after the folder copy).
    let u5 = edit(&win, "mig", "five", "5");
    std::fs::remove_file(old.dir.join("Docs").join(ID).join("snap.loro")).unwrap();
    for e in std::fs::read_dir(old.dir.join("Docs").join(ID).join("log")).unwrap() { std::fs::remove_file(e.unwrap().path()).unwrap(); }
    std::fs::write(old.dir.join("Docs").join(ID).join("log").join("000000000004.upd"), u5).unwrap();
    assert!(matches!(docs::bring_in(&o, &mut prefs, &file).unwrap(), docs::Merge::Brought { song: 1, comments: 0 }));
    assert!(has(&file_doc(&file).0, "mig", "five"));
}

struct Editor;
impl Editor { fn open_ok(f: &Path) -> bool { crate::edit::EditDoc::open_with(f, "t", project::edit::Env::real()).is_ok() } }

#[test]
fn another_history_under_the_same_id_is_left_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(&tmp.path().join("Music"), "Night").unwrap().togeda;
    let before = std::fs::read(&file).unwrap();
    let old = OldData::new(&tmp.path().join("data"));
    let other = LoroDoc::new();
    other.set_peer_id(5).unwrap();
    let u = edit(&other, "mig", "x", "1");
    old.doc(ID, None, &[u], 0, &[5]);
    let mut prefs: BTreeMap<String, Value> = BTreeMap::new();
    assert_eq!(docs::bring_in(&Old::at(&old.dir), &mut prefs, &file).unwrap(), docs::Merge::Apart);
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

fn targets(tmp: &Path) -> Targets {
    Targets { presets: tmp.join("data/presets.json"), midi: Some(tmp.join("cfg/midi-map.json")), roll: Some(tmp.join("cfg/roll.json")), roots: vec![tmp.join("Music")] }
}

#[test]
fn a_project_only_the_working_copy_holds_gets_its_folder() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("Music")).unwrap();
    let old = OldData::new(&tmp.path().join("data"));
    let id = "11111111-2222-4333-8444-555555555555";
    let doc = LoroDoc::new();
    doc.set_peer_id(9).unwrap();
    edit(&doc, "meta", "name", "Ghost");
    old.doc(id, Some(&doc), &[], 0, &[9]);
    old.state(&[
        ("togeda.localProjects", json!([{ "id": id, "name": "Ghost Song", "at": 1, "trashed": 1234.0 }]).to_string()),
        ("togeda.pins", json!([id]).to_string()),
        ("togeda.lastProject", id.to_string()),
    ]);
    let mut prefs: BTreeMap<String, Value> = BTreeMap::new();
    let r = launch(&Old::at(&old.dir), &mut prefs, &targets(tmp.path()), 1.0);
    let f = tmp.path().join("Music/Ghost Song/Ghost Song.togeda");
    assert_eq!(r.projects_made, vec![f.clone()]);
    assert_eq!(project_id_of(&f).as_deref(), Some(id));
    assert!(has(&file_doc(&f).0, "meta", "name"));
    assert_eq!(r.last.as_deref(), Some(f.as_path()));
    // It was in the old Projects' Trash: it stays there (and a trashed project isn't pinned).
    let marks = crate::projects::Marks::from_json(&prefs["projects"]);
    assert_eq!(marks.trashed.get(&f), Some(&1234.0));
    assert!(marks.pins.is_empty());
}

#[test]
fn settings_come_over_once_and_never_over_newer_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(&tmp.path().join("Music"), "Night").unwrap().togeda;
    let old = OldData::new(&tmp.path().join("data"));
    old.state(&[
        ("togeda.keys", "logic".into()),
        ("togeda.collections", json!({ "n": ["Mine", "", "", "", ""], "m": { "valhalla dsp\tvintageverb": 3 } }).to_string()),
        ("togeda.fades", json!([{ "name": "Soft", "v": { "fin": { "on": true, "ms": 30, "shape": "eqp" }, "fout": { "on": true, "ms": 80, "shape": "lin" }, "xf": { "on": false, "ms": 10, "place": "center", "link": "auto" } } }]).to_string()),
        ("togeda.pins", json!([ID]).to_string()),
        ("daw.infoHelp", "0".into()), ("togeda.launcher", "1".into()), ("daw.follow", "off".into()), ("daw.stopReturn", "1".into()),
        ("daw.overview", "0".into()), ("togeda.autoFollows", "1".into()), ("daw.sessionMixer", "180".into()), ("togeda.nativeBuffer", "512".into()),
        ("togeda.inputMonitor", "0".into()), ("daw-plugin-sleep", "0".into()), ("daw.detailHidden", "1".into()), ("daw.previewOn", "0".into()),
        ("daw.picture", json!({ "mode": "float", "overlay": { "on": false, "top": true, "size": "large", "box": 50, "bars": true } }).to_string()),
        ("daw.strip", json!({ "db": -40, "silence": 300, "clip": 50, "pre": 10, "post": 80 }).to_string()),
        (&format!("daw.heights.{ID}"), json!([["t1", 120], ["t2", 64]]).to_string()),
        (&format!("daw.view.{ID}"), json!({ "view": "arrange", "scrollTick": 9600, "pxPerTick": 0.05, "scrollY": 40, "stopTick": 1920, "loop": { "on": true, "s": 3840, "e": 7680 }, "selection": ["c1"], "selectedTrack": "t1" }).to_string()),
        (&format!("daw.armed.{ID}"), "t2".into()),
        (&format!("daw.hidden.{ID}"), json!(["t2"]).to_string()),
        ("togeda.roll", json!({ "lanes": ["chance"], "laneH": 80, "row": 14, "expanded": true }).to_string()),
        ("daw.midi", json!([{ "id": "m1", "src": { "port": "Keys", "kind": "cc", "ch": 0, "n": 7 }, "target": "vol:master", "min": 0, "max": 1, "takeover": "pickup", "knob": "abs" }]).to_string()),
    ]);
    let mut prefs: BTreeMap<String, Value> = BTreeMap::new();
    prefs.insert("follow".into(), json!(true)); // the native editor's own choice is newer
    prefs.insert("track_heights".into(), json!({ "t1": 90 }));
    let t = targets(tmp.path());
    let r = launch(&Old::at(&old.dir), &mut prefs, &t, 1.0);
    assert_eq!(prefs["keys"], "logic");
    assert_eq!(crate::collections::Collections::from_json(&prefs["collections"]).name(0), "Mine");
    assert_eq!(crate::fade_dialog::presets_in(&prefs["fadePresets"])[0].name, "Soft");
    assert_eq!((&prefs["infoHelp"], &prefs["follow"], &prefs["stopReturn"], &prefs["overview"]), (&json!(false), &json!(true), &json!(true), &json!(false)));
    // The web's clip launcher choice doesn't come over: the native Arrangement shows it only when asked here (Leo 2026-12-04).
    assert!(!prefs.contains_key("launcher") && !prefs.contains_key("clipLauncher"));
    assert_eq!((&prefs["autoFollows"], &prefs["sessionMixer"], &prefs["buffer"], &prefs["inputMonitor"], &prefs["sleepSilent"]), (&json!(true), &json!(180.0), &json!(512.0), &json!(false), &json!(false)));
    assert_eq!((&prefs["detailHidden"], &prefs["previewOn"]), (&json!(true), &json!(false)));
    assert_eq!(crate::picture_edit::Person::from_json(&prefs["picture"]).overlay.top, true);
    assert_eq!(prefs["strip"]["db"], json!(-40.0));
    assert_eq!(prefs["track_heights"], json!({ "t1": 90, "t2": 64.0 }), "a height set here stays");
    let key = file.display().to_string();
    assert_eq!(prefs[&format!("view:{key}")], json!({ "x": 10.0, "y": 40.0, "ppb": 48.0, "playhead": 2.0, "session": false, "clips": ["c1"], "track": "t1", "armed": "t2" }));
    assert_eq!(prefs[&format!("loop:{key}")], json!({ "on": true, "s": 4.0, "e": 8.0 }));
    assert_eq!(prefs[&format!("hidden:{key}")], json!(["t2"]));
    assert_eq!(crate::projects::Marks::from_json(&prefs["projects"]).pins, vec![file.clone()]);
    assert!(!r.settings.contains(&"follow".to_string()));
    let roll = crate::roll::prefs::Prefs::parse(&std::fs::read_to_string(t.roll.as_ref().unwrap()).unwrap());
    assert_eq!((roll.row, roll.lane_h), (28.0, 80.0)); // the web's rows from before they doubled: twice as tall
    assert_eq!(r.midi, 1);
    let m = crate::midimap::Store::parse(&std::fs::read_to_string(t.midi.as_ref().unwrap()).unwrap());
    assert_eq!(m.global[0].target, "vol:master");
    // Once: a later change in the native editor is never put back.
    prefs.insert("keys".into(), json!("pt"));
    assert_eq!(launch(&Old::at(&old.dir), &mut prefs, &t, 2.0), Report::default());
    assert_eq!(prefs["keys"], "pt");
}

#[test]
fn the_account_fills_in_what_this_mac_never_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let old = OldData::new(&tmp.path().join("data"));
    let session = json!({ "access_token": "x", "refresh_token": "y", "user": { "email": "anna@example.com", "user_metadata": { "full_name": "Anna K", "togedaKeys": "live" } } });
    old.state(&[("sb-abc-auth-token", session.to_string())]);
    let o = Old::at(&old.dir);
    assert_eq!(o.names(), ["Anna K", "Guest"]);
    let mut prefs: BTreeMap<String, Value> = BTreeMap::new();
    launch(&o, &mut prefs, &targets(tmp.path()), 1.0);
    assert_eq!(prefs["keys"], "live");
}

#[test]
fn presets_and_their_settings_come_from_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let old = OldData::new(&tmp.path().join("data"));
    let state = b"plugin state".to_vec();
    let h = project::audio::sha256_hex(&state);
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&state);
    let body = json!({ "v": 1, "rack": null, "slots": [{ "plugin": "AU:aufx:dely:appl", "name": "AUDelay", "vendor": "Apple", "format": "AU", "bypass": false, "sh": h, "params": { "0": 0.5 }, "info": null, "look": { "kind": null, "knobs": null } }] });
    let entry = |id: &str, at: f64| json!({ "id": id, "kind": "plugin", "name": format!("Echo {id}"), "plugin": "apple\taudelay", "plugins": [{ "name": "AUDelay", "vendor": "Apple", "format": "AU" }], "colors": 1, "updatedAt": at });
    old.kept("presets:local", json!([entry("p1", 1.0), entry("p2", 1.0)]));
    old.kept("presets:user-1", json!([entry("p1", 5.0)]));
    old.kept("preset:p1", json!({ "at": 5.0, "body": body }));
    old.kept(&format!("state:{h}"), json!(b64));
    old.kept("voice:abc", json!({ "$blob": "AAAA", "type": "audio/mp4" }));
    let mut prefs: BTreeMap<String, Value> = BTreeMap::new();
    let t = targets(tmp.path());
    let r = launch(&Old::at(&old.dir), &mut prefs, &t, 1.0);
    assert_eq!((r.presets, r.presets_without_body), (1, 1), "p2 has no body kept on this Mac");
    let s = crate::presets::Store::at(t.presets.clone());
    let e = s.get("p1").unwrap();
    assert_eq!((e.updated_at, e.colors, e.body.slots[0].sh.as_deref()), (5.0, 1, Some(h.as_str())));
    assert_eq!(s.states_for(&e.body, &Default::default()), vec![(h.clone(), state)]);
    // Voice notes waiting in Kept/ (and everything else there) stay where they are.
    assert!(old.dir.join("Kept").join(kept_file("voice:abc")).is_file());
    assert_eq!(std::fs::read_dir(old.dir.join("Kept")).unwrap().count(), 5);
}

#[test]
fn a_projects_midi_mappings_and_agent_sessions_come_at_its_open() {
    let tmp = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(&tmp.path().join("Music"), "Night").unwrap().togeda;
    let old = OldData::new(&tmp.path().join("data"));
    old.state(&[("togeda.agentSessions", json!({ "c1": "s-1", "other": "s-9" }).to_string())]);
    let (doc, _) = file_doc(&file);
    let maps = json!([{ "id": "m2", "src": { "port": "Keys", "kind": "cc", "ch": 0, "n": 20 }, "target": "vol:t1", "min": 0, "max": 1, "takeover": "pickup", "knob": "abs" }]);
    doc.get_map("midi").insert("Guest", maps.to_string()).unwrap();
    doc.get_map("midi").insert("Ben", "[]").unwrap();
    doc.commit();
    let midi = tmp.path().join("cfg/midi-map.json");
    let mut prefs: BTreeMap<String, Value> = BTreeMap::new();
    let o = Old::at(&old.dir);
    after_open(&o, &mut prefs, &file, &doc, &["c1".to_string()], Some(&midi));
    let m = crate::midimap::Store::parse(&std::fs::read_to_string(&midi).unwrap());
    assert_eq!(m.for_project(&file.display().to_string())[0].target, "vol:t1");
    let s = crate::agent_ask::Sessions::load(file.parent().unwrap());
    assert_eq!((s.get("c1"), s.get("other")), (Some("s-1"), None));
    // A project only this Mac had: every name's mappings in it are the person's (the session sat in the Keychain).
    let midi2 = tmp.path().join("cfg/midi-map-2.json");
    doc.get_map("midi").insert("Anna K", json!([{ "id": "m3", "src": { "port": "Keys", "kind": "cc", "ch": 0, "n": 21 }, "target": "pan:t1", "min": 0, "max": 1, "takeover": "pickup", "knob": "abs" }]).to_string()).unwrap();
    doc.commit();
    let o2 = { old.state(&[("togeda.localProjects", json!([{ "id": ID, "name": "Night", "at": 1 }]).to_string())]); Old::at(&old.dir) };
    after_open(&o2, &mut BTreeMap::new(), &file, &doc, &[], Some(&midi2));
    let m2 = crate::midimap::Store::parse(&std::fs::read_to_string(&midi2).unwrap());
    assert_eq!(m2.for_project(&file.display().to_string()).len(), 2);
    // Deleted in the native editor later: not brought back.
    std::fs::write(&midi, "{}").unwrap();
    after_open(&o, &mut prefs, &file, &doc, &[], Some(&midi));
    assert!(crate::midimap::Store::parse(&std::fs::read_to_string(&midi).unwrap()).projects.is_empty());
}

#[test]
fn nothing_old_is_nothing_done() {
    let tmp = tempfile::tempdir().unwrap();
    let mut prefs: BTreeMap<String, Value> = BTreeMap::new();
    let r = launch(&Old::at(&tmp.path().join("none")), &mut prefs, &targets(tmp.path()), 1.0);
    assert_eq!(r, Report::default());
    assert!(prefs.contains_key(DONE));
}

