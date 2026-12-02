//! A collaborator's app can write any value into the project doc. The read skips or defaults what it can't use and
//! keeps everything valid (peer.ts's checks, read.rs's schema). Two people's routes that would make a loop resolve
//! the same on both sides.
use loro::{LoroDoc, LoroMap, LoroValue, TreeID};
use serde_json::json;
use togeda_project::edit::{Editor, Env, NewClip};

fn open(name: &str, peer: u64) -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(peer).unwrap();
    Editor::new(doc, None, name, Env::fixed_from(1_700_000_000_000.0, peer * 1000))
}
fn sync(a: &Editor, b: &Editor) {
    a.doc.import(&b.doc.export(loro::ExportMode::updates(&a.doc.oplog_vv())).unwrap()).unwrap();
    b.doc.import(&a.doc.export(loro::ExportMode::updates(&b.doc.oplog_vv())).unwrap()).unwrap();
    a.remote_changed();
    b.remote_changed();
}
fn lv(v: serde_json::Value) -> LoroValue { LoroValue::from(v) }
fn node(ed: &Editor, id: &str) -> LoroMap { ed.doc.get_tree("structure").get_meta(TreeID::try_from(id).unwrap()).unwrap() }

#[test]
fn a_peers_unusable_values_are_skipped_or_defaulted() {
    let mut anna = open("anna", 1);
    let t = anna.add_track("Bass", None, None);
    let good = anna.add_clip(NewClip::audio(&t, 0.0, &"a".repeat(64), 48000.0, "Good"), true);
    anna.add_marker(3840.0, "Verse");
    let mallory = open("mallory", 2);
    sync(&anna, &mallory);
    let clips = mallory.doc.get_map("clips");
    for (i, span) in [json!({ "t": t, "s": "soon", "o": 0, "n": 48000 }), json!({ "t": t, "s": 0, "o": 0, "n": -5 }), json!([1, 2, 3]), json!(null)].into_iter().enumerate() {
        let c = clips.insert_container(&format!("bad{i}"), LoroMap::new()).unwrap();
        c.insert("kind", "audio").unwrap();
        c.insert("span", lv(span)).unwrap();
        c.insert("ct", 1).unwrap();
    }
    let Some(loro::ValueOrContainer::Container(loro::Container::Map(gc))) = clips.get(&good) else { panic!("the good clip") };
    gc.insert("gainDb", "loud").unwrap();
    gc.insert("fades", lv(json!([10, "x", "lin", "lin"]))).unwrap();
    gc.insert("name", 42).unwrap();
    gc.insert("warp", lv(json!([true, "complex", "up", false]))).unwrap();
    gc.insert("wb", -5).unwrap();
    let markers = mallory.doc.get_map("markers");
    markers.insert("m2", lv(json!({ "tick": "soon", "name": "Before" }))).unwrap();
    markers.insert("m3", "chorus").unwrap();
    let d = node(&mallory, &t);
    d.insert("pan", 9).unwrap();
    d.insert("volumeDb", "max").unwrap();
    d.insert("name", lv(json!({ "x": 1 }))).unwrap();
    d.insert("lane:x", lv(json!({ "name": 1 }))).unwrap();
    d.insert("comp:all", 7).unwrap();
    d.insert("cmp:a", lv(json!({ "s": 10, "e": 5, "lane": "x", "at": 1 }))).unwrap();
    d.insert("cmp:b", lv(json!({ "s": 0, "e": "end", "lane": "x", "at": 1 }))).unwrap();
    d.insert("cmp:c", 3).unwrap();
    let meta = mallory.doc.get_map("meta");
    meta.insert("bpm", 0).unwrap();
    meta.insert("sig", lv(json!([4, 3]))).unwrap();
    mallory.doc.commit();
    sync(&anna, &mallory);

    let s = anna.song();
    assert_eq!(s.clips.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), [good.as_str()], "clips with unusable spans are skipped");
    let c = &s.clips[0];
    assert_eq!((c.gain_db, c.fades.is_none(), c.name.as_str()), (0.0, true, ""), "bad clip fields fall back to defaults");
    assert!(c.warp.is_none() && c.wb.is_none(), "bad warp settings are ignored");
    assert_eq!(c.end_tick, 1920.0, "the clip plays unwarped: one second at 120");
    assert_eq!(s.markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Verse"], "bad markers are skipped");
    let tr = s.tracks.iter().find(|x| x.id == t).unwrap();
    assert_eq!((tr.pan, tr.volume_db, tr.name.as_str()), (0.0, 0.0, "Track"), "bad track fields fall back");
    assert!(tr.lanes.is_empty() && !tr.comp.contains_key("all") && tr.comps.is_empty());
    assert_eq!((s.bpm, s.sig), (120.0, (4, 4)), "bad tempo and meter fall back");
}

/// Kick into Bus and Bus into Kick at once: the later track in order loses its route on both sides; a junk route or
/// one to a missing track plays to Main; deleting the bus sends its sources to Main.
#[test]
fn two_routes_that_make_a_loop() {
    let mut a = open("anna", 1);
    let kick = a.add_track("Kick", None, None);
    let bus = a.add_track("Bus", None, None);
    let keys = a.add_track("Keys", None, None);
    let mut b = open("ben", 2);
    sync(&a, &b);
    a.set_audio_to(&kick, Some(&bus));
    b.set_audio_to(&bus, Some(&kick));
    sync(&a, &b);
    let route = |ed: &Editor, id: &str| ed.song().routes.iter().find(|(t, _)| t == id).unwrap().1.clone();
    let (ra, rb) = (route(&a, &bus), route(&b, &bus));
    assert_eq!((ra.to.clone(), ra.problem.clone()), (rb.to, rb.problem), "the same result for both");
    assert_eq!(route(&a, &kick).to.as_deref(), Some(bus.as_str()), "the first track keeps its route");
    assert_eq!((ra.to, ra.problem.as_deref()), (None, Some("loop")));
    node(&a, &keys).insert("out", 42).unwrap();
    a.doc.commit();
    a.remote_changed();
    assert_eq!(route(&a, &keys).to, None, "a junk route plays to Main");
    node(&a, &keys).insert("out", "1@999").unwrap();
    a.doc.commit();
    a.remote_changed();
    let r = route(&a, &keys);
    assert_eq!((r.to, r.problem.as_deref()), (None, Some("missing")));
    a.delete_track(&bus);
    assert_eq!(route(&a, &kick).to, None, "deleting the bus sends its sources to Main");
}

/// Only what an edit touched is read again: a fader move keeps every clip, a collaborator's clip edit re-reads that
/// clip only, their Delete Time moves what comes after, and the kept read always equals a whole read.
#[test]
fn only_what_an_edit_touched_is_read_again() {
    use togeda_project::edit::TrackFields;
    let mut m = open("anna", 1);
    let a = m.add_track("A", None, None);
    let b = m.add_track("B", None, None);
    let ids: Vec<String> = (0..3).map(|i| m.add_clip(NewClip::audio(&a, i as f64 * 3840.0, &"a".repeat(64), 48000.0, &format!("c{i}")), true)).collect();
    let clip = |s: &togeda_project::types::Song, id: &str| s.clips.iter().find(|c| c.id == id).unwrap().clone();
    let s0 = m.song();
    m.set_track(&b, TrackFields { volume_db: Some(-6.0), ..Default::default() });
    let s1 = m.song();
    assert!(ids.iter().all(|id| std::sync::Arc::ptr_eq(&clip(&s0, id), &clip(&s1, id))), "a fader move keeps every clip");
    let mut ben = open("ben", 2);
    sync(&m, &ben);
    let Some(loro::ValueOrContainer::Container(loro::Container::Map(c))) = ben.doc.get_map("clips").get(&ids[1]) else { panic!() };
    c.insert("name", "Ben's").unwrap();
    ben.doc.commit();
    sync(&m, &ben);
    let s2 = m.song();
    assert_eq!(clip(&s2, &ids[1]).name, "Ben's");
    assert!(!std::sync::Arc::ptr_eq(&clip(&s1, &ids[1]), &clip(&s2, &ids[1])));
    assert!(std::sync::Arc::ptr_eq(&clip(&s1, &ids[0]), &clip(&s2, &ids[0])) && std::sync::Arc::ptr_eq(&clip(&s1, &ids[2]), &clip(&s2, &ids[2])), "the others are kept");
    ben.delete_time(0.0, 3840.0);
    sync(&m, &ben);
    let s3 = m.song();
    assert_eq!((clip(&s3, &ids[1]).span.s, clip(&s3, &ids[2]).span.s), (0.0, 3840.0), "a collaborator's Delete Time moves the clips after it");
    let whole = Editor::new({ let d = LoroDoc::new(); d.import(&m.doc.export(loro::ExportMode::Snapshot).unwrap()).unwrap(); d }, None, "x", Env::fixed(0.0)).song();
    assert_eq!(serde_json::to_value(&s3.clips).unwrap(), serde_json::to_value(&whole.clips).unwrap(), "reads as a fresh read would");
    assert_eq!(serde_json::to_value(&s3.clips).unwrap(), serde_json::to_value(&ben.song().clips).unwrap(), "and as theirs");
}
