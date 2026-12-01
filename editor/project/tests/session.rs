//! Session View writes (session.ts): scenes, slot clips, move/swap/copy, protection, undo. No Node needed.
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
