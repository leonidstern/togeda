//! Session View writes (session.ts): scenes, slot clips, move/swap/copy, undo. No Node needed.
use loro::LoroDoc;
use togeda_project::edit::{Editor, Env, NewClip, NewSlotClip, SlotFields};

fn fresh() -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
}

#[test]
fn scenes_add_rename_move_delete() {
    let mut ed = fresh();
    let a = ed.add_scene("Intro", None, true);
    let b = ed.add_scene("Drop", None, true);
    let c = ed.add_scene("", Some(0), true);
    let names = |ed: &Editor| ed.song().session.scenes.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&ed), ["", "Intro", "Drop"]);
    ed.rename_scene(&c, "Start");
    ed.move_scene(&c, 2);
    assert_eq!(names(&ed), ["Intro", "Drop", "Start"]);
    ed.delete_scenes(&[a.clone()]);
    assert_eq!(names(&ed), ["Drop", "Start"]);
    let _ = b;
}

#[test]
fn clips_place_swap_copy_and_undo() {
    let mut ed = fresh();
    let t1 = ed.add_track("Drums", None, None);
    let t2 = ed.add_track("Bass", None, None);
    let m = ed.add_midi_track("Keys", None, None);
    let s1 = ed.add_scene("A", None, true);
    let s2 = ed.add_scene("B", None, true);
    let c1 = ed.add_slot_clip(NewSlotClip::audio(&t1, &s1, "h1", 96000.0, "Beat"), true).unwrap();
    let c2 = ed.add_slot_clip(NewSlotClip::audio(&t2, &s1, "h2", 48000.0, "Line"), true).unwrap();
    // 2 s at 120 BPM in 4/4 is one bar: 3840 ticks.
    assert_eq!(ed.song().session.clips.iter().find(|c| c.id == c1).unwrap().len, 3840.0);
    // Audio never goes on a MIDI track.
    assert!(ed.add_slot_clip(NewSlotClip::audio(&m, &s1, "h3", 100.0, "x"), true).is_none());
    // A move onto a filled slot swaps.
    ed.tx("Move Clip", |e| e.place_slot(&c1, &t2, &s1, false));
    let s = ed.song();
    assert_eq!(s.session.slots.get(&format!("{t2}/{s1}")), Some(&c1));
    assert_eq!(s.session.slots.get(&format!("{t1}/{s1}")), Some(&c2));
    // Undo puts them back.
    ed.undo().unwrap();
    assert_eq!(ed.song().session.slots.get(&format!("{t1}/{s1}")), Some(&c1));
    // A copy into an empty slot.
    let cp = ed.place_slot(&c1, &t1, &s2, true).unwrap();
    let s = ed.song();
    assert_eq!(s.session.clips.iter().find(|c| c.id == cp).unwrap().name, "Beat");
    assert_eq!(s.session.clips.len(), 3);
    ed.set_slot_clip(&cp, SlotFields { r#loop: Some(false), lq: Some("1/4".into()), ..Default::default() });
    let x = ed.song().session.clips.iter().find(|c| c.id == cp).unwrap().clone();
    assert!(!x.r#loop);
    assert_eq!(x.lq, "1/4");
    assert_eq!(ed.quant_ticks("1/4"), 960.0);
    assert_eq!(ed.quant_ticks("global"), 3840.0);
    ed.set_launch_q("none");
    assert_eq!(ed.quant_ticks("global"), 0.0);
    // Deleting a scene takes its clips.
    ed.delete_scenes(&[s2.clone()]);
    assert_eq!(ed.song().session.clips.len(), 2);
}

#[test]
fn scenes_from_sections_and_back_to_the_timeline() {
    let mut ed = fresh();
    let t = ed.add_track("Drums", None, None);
    let m = ed.add_midi_track("Keys", None, None);
    // 120 BPM, 48 kHz: a bar (3840 ticks) is 96,000 frames. A 4-bar drum clip and a 4-bar MIDI clip from bar 1.
    ed.add_clip(NewClip { track: t.clone(), tick: 0.0, blob: Some("h1".into()), frames: 384_000.0, name: "Beat".into(), offset: 0.0, lane: None, ch: None }, true);
    ed.add_midi_clip(&m, 0.0, 4.0 * 3840.0, Some("Chords"), &[(60, 0.0, 960.0, 100), (64, 3840.0 * 2.5, 960.0, 90)], None, true).unwrap();
    // Sections: Intro bars 1-2, Verse bars 3-4.
    ed.add_marker(0.0, "Intro");
    ed.add_marker(2.0 * 3840.0, "Verse");
    let made = ed.tx("Make Scenes from Sections", |e| e.scenes_from_sections());
    assert_eq!(made, 2);
    let s = ed.song();
    assert_eq!(s.session.scenes.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Intro", "Verse"]);
    let verse = &s.session.scenes[1].id;
    let drum = s.session.clips.iter().find(|c| &c.scene == verse && c.track == t).unwrap();
    assert_eq!((drum.o, drum.n, drum.len), (192_000.0, 192_000.0, 7680.0));
    let keys = s.session.clips.iter().find(|c| &c.scene == verse && c.track == m).unwrap();
    let notes = keys.notes.as_ref().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].p, notes[0].t), (64, 3840.0 * 0.5));

    // The Verse scene back onto the timeline at bar 9: one loop long, over nothing.
    let ids = ed.scene_clips(verse);
    assert_eq!(ids.len(), 2);
    let items: Vec<(String, Option<String>)> = ids.iter().map(|i| (i.clone(), None)).collect();
    let out = ed.tx("Scene to Arrangement", |e| e.to_arrangement(&items, 8.0 * 3840.0));
    assert_eq!(out.len(), 2);
    let s = ed.song();
    let a = s.clips.iter().find(|c| c.id == out[0]).unwrap();
    assert_eq!((a.span.s, a.span.o, a.span.n), (8.0 * 3840.0, 192_000.0, 192_000.0));
    let k = s.clips.iter().find(|c| c.id == out[1]).unwrap();
    assert_eq!(k.notes.as_ref().unwrap().len(), 1);
    // One undo step takes both off.
    ed.undo().unwrap();
    assert_eq!(ed.song().clips.len(), 2);
}

/// Files dropped on a slot fill it and the slots below (adding scenes), replace what's there, join Project Audio;
/// a MIDI track takes none. Duplicate to Slot Below copies into the next scene, adding one after the last.
#[test]
fn dropped_files_and_duplicate_down() {
    let mut ed = fresh();
    let t = ed.add_track("Drums", None, None);
    let m = ed.add_midi_track("Keys", None, None);
    let s1 = ed.add_scene("A", None, true);
    let s2 = ed.add_scene("B", None, true);
    let old = ed.add_slot_clip(NewSlotClip::audio(&t, &s2, "old", 1000.0, "Old"), true).unwrap();
    let items = vec![("h1".to_string(), 48000.0, "One".to_string()), ("h2".into(), 24000.0, "Two".into()), ("h3".into(), 12000.0, "Three".into())];
    let made = ed.place_files(&t, Some(&s1), &items);
    assert_eq!(made.len(), 3);
    let song = ed.song();
    assert_eq!(song.session.scenes.len(), 3, "a scene was added for the third file");
    let at = |sc: &str| song.session.slots.get(&format!("{t}/{sc}")).and_then(|id| song.session.clips.iter().find(|c| &c.id == id)).map(|c| c.name.clone());
    assert_eq!(at(&s1).as_deref(), Some("One"));
    assert_eq!(at(&s2).as_deref(), Some("Two"), "the old clip was replaced");
    assert!(!song.session.clips.iter().any(|c| c.id == old));
    assert_eq!(song.files.iter().filter(|f| !f.deleted).count(), 3);
    assert!(ed.place_files(&m, Some(&s1), &items).is_empty(), "a MIDI track's slots hold MIDI clips");
    let one = made[0].clone();
    let copy = ed.duplicate_slot_down(&made[2]).unwrap();
    let song = ed.song();
    assert_eq!(song.session.scenes.len(), 4, "duplicating from the last scene adds one");
    assert_ne!(copy, made[2]);
    let dup = ed.duplicate_slot_down(&one).unwrap();
    let song = ed.song();
    let c = song.session.clips.iter().find(|c| c.id == dup).unwrap();
    assert_eq!((c.scene.as_str(), c.name.as_str()), (s2.as_str(), "One"), "the copy replaces the slot below");
}

#[test]
fn controller_lanes_on_a_midi_clip() {
    let mut ed = fresh();
    let m = ed.add_midi_track("Keys", None, None);
    let a = ed.add_track("Drums", None, None);
    let c = ed.add_midi_clip(&m, 0.0, 3840.0, None, &[(60, 0.0, 960.0, 100)], None, true).unwrap();
    assert!(ed.set_clip_cc(&c, "pb", Some(&[(960.0, 2.0), (0.0, 0.5), (-1.0, 0.3)]), true));
    let lanes = |ed: &Editor| ed.song().clips.iter().find(|x| x.id == c).unwrap().cc.clone();
    assert_eq!(lanes(&ed).unwrap()["pb"], vec![(0.0, 0.5), (960.0, 1.0)], "sorted, clamped, no negative ticks");
    assert!(!ed.set_clip_cc(&c, "120", Some(&[(0.0, 1.0)]), true), "120-127 are channel mode messages");
    assert!(ed.set_clip_cc(&c, "pb", None, true));
    assert!(lanes(&ed).is_none());
    let _ = a;
}

fn user(name: &str, peer: u64) -> Editor {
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

/// Two people drop a clip into the same empty slot at once (CD-35): both see one clip there, only the loser's author
/// moves theirs, to the next free slot below or a new scene, and Undo doesn't take that move back.
#[test]
fn two_people_filling_one_slot() {
    let mut anna = fresh();
    let bass = anna.add_track("Bass", None, None);
    let verse = anna.add_scene("Verse", None, true);
    let chorus = anna.add_scene("Chorus", None, true);
    anna.add_slot_clip(NewSlotClip::audio(&bass, &chorus, "c", 48000.0, "Taken"), true).unwrap();
    let mut ben = user("ben", 2);
    ben.doc.import(&anna.doc.export(loro::ExportMode::Snapshot).unwrap()).unwrap();
    ben.remote_changed();
    let a1 = anna.add_slot_clip(NewSlotClip::audio(&bass, &verse, "1", 48000.0, "Anna's"), true).unwrap();
    let b1 = ben.add_slot_clip(NewSlotClip::audio(&bass, &verse, "2", 48000.0, "Ben's"), true).unwrap();
    sync(&anna, &ben);
    let key = format!("{bass}/{verse}");
    let winner = anna.song().session.slots[&key].clone();
    assert_eq!(ben.song().session.slots[&key], winner, "both see the same clip in the slot");
    let anna_won = winner == a1;
    let loser_id = if anna_won { b1 } else { a1 };
    let (win, lose) = if anna_won { (&mut anna, &mut ben) } else { (&mut ben, &mut anna) };
    assert!(!win.settle_slots(), "only the loser's author moves it");
    assert!(lose.settle_slots());
    sync(win, lose);
    let s = win.song();
    let moved = s.session.clips.iter().find(|c| c.id == loser_id).unwrap();
    assert_eq!(s.session.scenes.len(), 3, "a new scene: the chorus slot was taken");
    assert_eq!(moved.scene, s.session.scenes[2].id);
    assert_eq!(s.session.slots[&format!("{bass}/{}", moved.scene)], loser_id);
    assert!(!win.settle_slots() && !lose.settle_slots(), "nothing left to settle");
    // Undo skips the move: the author's last step is still their own drop.
    lose.undo().unwrap();
    assert!(!lose.song().session.clips.iter().any(|c| c.id == loser_id));
}

/// Launch quantize starts at 1 bar, is shared, and an unknown value from a peer falls back to 1 bar.
#[test]
fn launch_quantize_is_shared() {
    let mut anna = fresh();
    let ben = user("ben", 2);
    sync(&anna, &ben);
    assert_eq!(anna.song().session.launch_q, "1");
    anna.set_launch_q("1/4");
    sync(&anna, &ben);
    assert_eq!(ben.song().session.launch_q, "1/4");
    anna.set_launch_q("3 bars");
    assert_eq!(anna.song().session.launch_q, "1/4", "not a menu value: refused");
    ben.doc.get_map("meta").insert("launchQ", "3 bars").unwrap();
    ben.doc.commit();
    sync(&anna, &ben);
    assert_eq!(anna.song().session.launch_q, "1");
}

/// A peer's unusable Session values are skipped: spans with no frames or a scene that isn't an id, a span that isn't
/// a span, a scene that isn't an id, a scene name that isn't a name.
#[test]
fn a_peers_unusable_session_values_are_skipped() {
    let mut anna = fresh();
    let t = anna.add_track("Drums", None, None);
    let verse = anna.add_scene("Verse", None, true);
    anna.add_scene("Chorus", None, true);
    anna.add_slot_clip(NewSlotClip::audio(&t, &verse, "h", 48000.0, "Beat"), true).unwrap();
    let mallory = user("mallory", 3);
    sync(&anna, &mallory);
    let clips = mallory.doc.get_map("clips");
    let bad = |id: &str, span: loro::LoroValue| {
        let c = clips.insert_container(id, loro::LoroMap::new()).unwrap();
        c.insert("kind", "session").unwrap();
        c.insert("span", span).unwrap();
        c.insert("ct", 1).unwrap();
    };
    let obj = |sc: loro::LoroValue, n: f64| loro::LoroValue::from(std::collections::HashMap::from([
        ("t".to_string(), loro::LoroValue::from(t.as_str())), ("sc".to_string(), sc), ("o".to_string(), 0.0.into()), ("n".to_string(), n.into()),
    ]));
    bad("bad1", obj(verse.as_str().into(), -1.0));
    bad("bad2", obj(7.into(), 100.0));
    bad("bad3", "slot".into());
    mallory.doc.get_movable_list("scenes").insert(0, 42).unwrap();
    mallory.doc.get_map("sceneData").insert(&verse, "Verse").unwrap();
    mallory.doc.commit();
    sync(&anna, &mallory);
    let s = anna.song();
    assert_eq!(s.session.clips.len(), 1, "only the good clip reads");
    assert_eq!(s.session.scenes.len(), 2, "a scene that isn't an id is skipped");
    assert_eq!(s.session.scenes[0].name, "", "a scene name that isn't a name falls back");
}

/// A warped loop (recorded at 60 BPM, the project at 120): its scene clips keep the warp and are cut in source frames.
#[test]
fn scenes_from_sections_cut_a_warped_clip_in_source_frames() {
    let mut ed = fresh();
    let keys = ed.add_track("Keys", None, None);
    let bar = 3840.0;
    let c = ed.add_clip(NewClip::audio(&keys, 0.0, "k", 8.0 * 96_000.0, "Pad"), true);
    ed.set_warp(&c, &togeda_project::types::Warp { on: true, mode: "complex".into(), transpose: 0.0, formants: false }, Some(60.0));
    ed.add_marker(0.0, "Verse");
    ed.add_marker(2.0 * bar, "Chorus");
    ed.scenes_from_sections();
    let s = ed.song();
    let at = |i: usize| s.session.clips.iter().find(|x| x.scene == s.session.scenes[i].id && x.track == keys).unwrap();
    let (v, ch) = (at(0), at(1));
    assert!(v.warp.as_ref().is_some_and(|w| w.on) && v.wb == Some(60.0), "the warp is kept");
    // Two bars are two bars of the 60 BPM source: 8 s, 384,000 frames (the timeline would play 4 s of it).
    assert_eq!((v.o, v.n, v.len, ch.o), (0.0, 384_000.0, 2.0 * bar, 384_000.0));
}

fn note(p: i64, t: f64, d: f64, v: i64, c: Option<f64>) -> togeda_project::types::Note {
    togeda_project::types::Note { id: String::new(), p, t, d, v, lk: false, c, r: None, off: false, op: None }
}

/// A MIDI track's slots hold MIDI clips with their notes (chance kept); audio and MIDI stay apart in moves and copies;
/// a copy keeps the notes; another person reading the project sees them.
#[test]
fn midi_clips_in_slots() {
    let mut ed = fresh();
    let keys = ed.add_midi_track("Keys", None, None);
    let bass = ed.add_midi_track("Bass", None, None);
    let audio = ed.add_track("Audio 1", None, None);
    let s1 = ed.add_scene("Verse A", None, true);
    let s2 = ed.add_scene("Verse B", None, true);
    let notes = [note(60, 0.0, 960.0, 100, None), note(64, 960.0, 960.0, 90, None), note(67, 1920.0, 1920.0, 80, Some(0.5))];
    let id = ed.add_slot_midi(&keys, &s1, 2.0 * 3840.0, "Chords A", &notes, None, true).unwrap();
    let s = ed.song();
    let c = s.session.clips.iter().find(|x| x.id == id).unwrap();
    let ns = c.notes.as_ref().unwrap();
    assert_eq!((ns.len(), ns[1].p, ns[2].c), (3, 64, Some(0.5)));
    assert_eq!(c.len, 2.0 * 3840.0, "its loop is its length in whole bars");
    assert!(c.warp.as_ref().is_some_and(|w| w.on) && c.wb == Some(120.0), "the steady MIDI source");
    assert!(ed.add_slot_midi(&audio, &s1, 3840.0, "x", &notes, None, true).is_none(), "no MIDI clip on an audio track");
    assert!(ed.place_slot(&id, &audio, &s2, false).is_none(), "a MIDI clip doesn't move to an audio track");
    let copy = ed.place_slot(&id, &bass, &s2, true).unwrap();
    let s = ed.song();
    let cc = s.session.clips.iter().find(|x| x.id == copy).unwrap();
    assert_eq!((cc.notes.as_ref().unwrap().len(), cc.len), (3, c.len), "a copy keeps the notes");
    assert_eq!(ed.place_slot(&copy, &keys, &s2, false).as_deref(), Some(copy.as_str()));
    let again = LoroDoc::new();
    again.import(&ed.doc.export(loro::ExportMode::Snapshot).unwrap()).unwrap();
    let other = Editor::new(again, None, "b", Env::fixed(0.0));
    let s = other.song();
    let at = |sc: &str| s.session.slots.get(&format!("{keys}/{sc}")).and_then(|i| s.session.clips.iter().find(|x| &x.id == i)).and_then(|x| x.notes.as_ref()).map(|n| n.len());
    assert_eq!((at(&s1), at(&s2)), (Some(3), Some(3)), "a snapshot reads the MIDI slots back");
}

/// The piano roll edits a MIDI slot clip as it edits a timeline clip: notes keep their ids, the loop and the length
/// change, and the clip shows to the roll as one `len` long from tick 0.
#[test]
fn the_piano_roll_edits_a_midi_clip_in_a_slot() {
    let mut ed = fresh();
    let keys = ed.add_midi_track("Keys", None, None);
    let s1 = ed.add_scene("", None, true);
    let id = ed.add_slot_midi(&keys, &s1, 3840.0, "MIDI", &[], None, true).unwrap();
    let ids = ed.write_notes(&id, &[note(60, 0.0, 480.0, 100, None), note(67, 960.0, 480.0, 90, None)], &[], true).unwrap();
    assert_eq!(ids.len(), 2);
    let mut moved = note(62, 0.0, 480.0, 100, None);
    moved.id = ids[0].clone();
    ed.write_notes(&id, &[moved], &[ids[1].clone()], true);
    ed.set_midi_loop(&id, Some((0.0, 1920.0)), true);
    ed.set_slot_clip(&id, SlotFields { len: Some(2.0 * 3840.0), ..Default::default() });
    let s = ed.song();
    let c = s.session.clips.iter().find(|x| x.id == id).unwrap();
    let ns = c.notes.as_ref().unwrap();
    assert_eq!((ns.len(), ns[0].p, ns[0].id.as_str()), (1, 62, ids[0].as_str()), "the moved note keeps its id, the other is gone");
    assert_eq!((c.ml, c.len), (Some((0.0, 1920.0)), 2.0 * 3840.0));
    assert_eq!(c.n, 2.0 * 3840.0 * (60.0 / 120.0 / 960.0 * 48000.0), "the source grows with the length, so the launcher plays all of it");
    let as_clip = c.as_midi_clip(s.rate).unwrap();
    assert_eq!((as_clip.span.s, as_clip.span.t.as_str(), as_clip.end_tick), (0.0, keys.as_str(), 2.0 * 3840.0));
    assert_eq!(as_clip.span.n, 2.0 * 3840.0 * (60.0 / 120.0 / 960.0 * 48000.0), "len ticks of the steady 120 BPM source");
}

/// Make Scenes from Sections takes a looped MIDI clip's notes where they play in the section.
#[test]
fn scenes_from_sections_take_looped_midi() {
    let mut ed = fresh();
    let bass = ed.add_midi_track("Bass", None, None);
    let bar = 3840.0;
    let c = ed.add_midi_clip(&bass, 0.0, 4.0 * bar, Some("Loop"), &[(40, 0.0, 960.0, 100)], None, true).unwrap();
    ed.set_midi_loop(&c, Some((0.0, bar)), true);
    ed.add_marker(0.0, "A");
    ed.add_marker(2.0 * bar, "B");
    ed.scenes_from_sections();
    let s = ed.song();
    let b = s.session.clips.iter().find(|x| x.scene == s.session.scenes[1].id).unwrap();
    let ts: Vec<f64> = b.notes.as_ref().unwrap().iter().filter(|n| n.p == 40).map(|n| n.t).collect();
    assert!(!ts.is_empty(), "the looped note plays in the second section");
    assert!(ts.iter().all(|t| t % bar == 0.0), "{ts:?}");
}
