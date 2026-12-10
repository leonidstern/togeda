//! Editor tests that need no Node: undo (own steps only, another peer's newer change stays), the 200-step cap
//! and two Rust replicas converging. The TypeScript model's answers are in tests/golden.rs.
use std::path::Path;
use togeda_project::edit::{Editor, Env, TrackFields};

fn open(peer: u64) -> Editor {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/demo.togeda");
    let ed = Editor::open(&p, "u1", Env::fixed_from(1_700_000_000_000.0, peer * 1000)).unwrap();
    ed.doc.set_peer_id(peer).unwrap();
    ed
}
fn rename(ed: &mut Editor, id: &str, name: &str) { ed.set_track(id, TrackFields { name: Some(name.into()), ..Default::default() }); }
fn name_of(ed: &Editor, id: &str) -> String { ed.song().tracks.iter().find(|t| t.id == id).unwrap().name.clone() }

#[test]
fn mains_fader_makes_main_when_the_project_has_none() {
    let mut ed = Editor::new(loro::LoroDoc::new(), None, "u1", Env::fixed_from(1_700_000_000_000.0, 1000));
    assert!(ed.song().main.is_none());
    ed.set_master_volume(-6.0);
    assert_eq!(ed.song().main.as_ref().map(|m| m.volume_db), Some(-6.0));
    ed.set_master_volume(-3.0);
    assert_eq!(ed.song().main.as_ref().map(|m| m.volume_db), Some(-3.0));
}

#[test]
fn undo_names_and_redo() {
    let mut ed = open(1);
    let n = ed.song().tracks.len();
    let id = ed.tx("Add Track", |e| e.add_track("T", None, None));
    assert_eq!(ed.song().tracks.len(), n + 1);
    assert_eq!(ed.undo.next(false).as_deref(), Some("Add Track"));
    assert_eq!(ed.undo.label(false), "Undo Add Track");
    let d = ed.undo().unwrap();
    assert_eq!((d.name.as_deref(), d.kept), (Some("Add Track"), 0));
    assert_eq!(ed.song().tracks.len(), n);
    assert_eq!(ed.undo.label(true), "Redo Add Track");
    ed.redo().unwrap();
    assert!(ed.song().tracks.iter().any(|t| t.id == id));
}

#[test]
fn undo_keeps_a_collaborators_newer_change() {
    let mut a = open(1);
    let mut b = open(2);
    let t = a.song().tracks[0].id.clone();
    a.tx("Rename Track", |e| rename(e, &t, "A"));
    rename(&mut b, &t, "B");
    a.import(&b.export_snapshot()).unwrap();
    assert_eq!(name_of(&a, &t), "B");
    let d = a.undo().unwrap();
    assert_eq!(d.name.as_deref(), Some("Rename Track"));
    assert!(d.kept >= 1, "kept {}", d.kept);
    assert_eq!(name_of(&a, &t), "B", "Undo must not put A's value over B's newer one");
}

#[test]
fn undo_takes_back_only_own_steps() {
    let mut a = open(1);
    let mut b = open(2);
    let n = a.song().tracks.len();
    b.tx("B adds", |e| { e.add_track("B track", None, None); });
    a.tx("A adds", |e| { e.add_track("A track", None, None); });
    a.import(&b.export_snapshot()).unwrap();
    assert_eq!(a.song().tracks.len(), n + 2);
    a.undo().unwrap();
    let names: Vec<_> = a.song().tracks.iter().map(|t| t.name.clone()).collect();
    assert!(names.contains(&"B track".to_string()) && !names.contains(&"A track".to_string()), "{names:?}");
    assert!(a.undo().is_none());
}

#[test]
fn history_is_capped_at_200_steps() {
    let mut ed = open(1);
    let t = ed.song().tracks[0].id.clone();
    for i in 0..230 { ed.tx(&format!("Step {i}"), |e| e.set_track(&t, TrackFields { volume_db: Some(-(i as f64 % 40.0)), ..Default::default() })); }
    assert_eq!(ed.undo.steps().0.len(), 200);
}

#[test]
fn a_step_without_writes_is_no_step() {
    let mut ed = open(1);
    ed.tx("Nothing", |_| {});
    assert!(!ed.undo.can_undo());
}

#[test]
fn two_rust_replicas_converge() {
    let mut a = open(1);
    let mut b = open(2);
    let (t0, t1) = (a.song().tracks[0].id.clone(), a.song().tracks[1].id.clone());
    a.tx("A", |e| { rename(e, &t0, "from A"); e.add_marker(5000.0, "A mark"); e.set_tempo(99.0, 0.0); });
    b.tx("B", |e| { rename(e, &t0, "from B"); e.add_marker(6000.0, "B mark"); e.delete_track(&t1); });
    let (ua, ub) = (a.export_snapshot(), b.export_snapshot());
    a.import(&ub).unwrap();
    b.import(&ua).unwrap();
    let ja = serde_json::to_string(&togeda_project::canon::canonical(&a.song())).unwrap();
    let jb = serde_json::to_string(&togeda_project::canon::canonical(&b.song())).unwrap();
    assert_eq!(ja, jb);
}

#[test]
fn saved_files_load_again() {
    let mut ed = open(1);
    ed.tx("Add", |e| { e.add_track("Saved", None, None); });
    let dir = std::env::temp_dir().join(format!("edit-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("x.togeda");
    ed.save(&f, Some("00000000-0000-4000-8000-000000000001"), "x", 1.0, Default::default(), vec![]).unwrap();
    let s = togeda_project::open_song(&f).unwrap();
    assert!(s.tracks.iter().any(|t| t.name == "Saved"));
}

/// The relay's edits reach the doc before the editor is told (`remote_changed`): a move made in between still
/// stores its place against the Delete Time counters as they are now, not as they were last read.
#[test]
fn a_move_right_after_a_collaborators_delete_time_lands_where_asked() {
    let mut a = open(1);
    let mut b = open(2);
    let c = a.song().clips.iter().max_by(|x, y| x.span.s.total_cmp(&y.span.s)).unwrap().clone();
    let mut span = c.span.clone();
    span.s += 960.0;
    a.set_span(&c.id, span.clone(), true); // reads the counters
    b.delete_time(0.0, 480.0);
    a.doc.import(&b.export_snapshot()).unwrap();
    span.s += 960.0;
    a.set_span(&c.id, span.clone(), true);
    a.remote_changed();
    assert_eq!(a.song().clips.iter().find(|x| x.id == c.id).unwrap().span.s, span.s);
}

#[test]
fn a_range_comes_out_and_goes_back_in_elsewhere() {
    use togeda_project::types::Span;
    let mut ed = open(1);
    let song = ed.song();
    let c = song.clips.iter().find(|c| c.blob.is_some() && c.lane.is_none() && c.end_tick - c.span.s > 960.0).expect("an audio clip").clone();
    let (t, s, e) = (c.span.t.clone(), c.span.s, c.span.s + 960.0);
    let pieces = ed.range_pieces(&[t.clone()], s, e);
    assert_eq!(pieces.len(), 1, "the range holds one piece");
    ed.clear_range(&[t.clone()], s, e);
    assert!(ed.range_pieces(&[t.clone()], s, e).is_empty(), "nothing is left in the range after Cut");
    let to = song.clips.iter().map(|c| c.end_tick).fold(0.0, f64::max) + 960.0 * 4.0;
    let made = ed.paste_clips(pieces.into_iter().map(|p| { let sp = Span { s: to, ..p.span.clone() }; (p, sp) }).collect());
    assert_eq!(made.len(), 1);
    assert_eq!(ed.range_pieces(&[t], to, to + 960.0).len(), 1, "pasted where asked");
}

#[test]
fn shuffle_delete_and_insert_work_on_the_picked_tracks_only() {
    let mut ed = open(1);
    let song = ed.song();
    let c = song.clips.iter().find(|c| c.blob.is_some() && c.lane.is_none()).unwrap().clone();
    let other: Vec<_> = song.clips.iter().filter(|x| x.span.t != c.span.t && x.lane.is_none()).map(|x| (x.id.clone(), x.span.s)).collect();
    let later: Vec<_> = song.clips.iter().filter(|x| x.span.t == c.span.t && x.lane.is_none() && x.span.s >= c.span.s + 960.0).map(|x| (x.id.clone(), x.span.s)).collect();
    ed.delete_time_on(&[c.span.t.clone()], c.span.s, c.span.s + 960.0);
    let now = ed.song();
    for (id, s) in &other { assert_eq!(now.clips.iter().find(|x| &x.id == id).unwrap().span.s, *s, "another track keeps its clips in place"); }
    for (id, s) in &later { assert_eq!(now.clips.iter().find(|x| &x.id == id).unwrap().span.s, s - 960.0, "this track's later clips move up"); }
    ed.insert_time_on(&[c.span.t.clone()], c.span.s, 960.0);
    let back = ed.song();
    for (id, s) in &later { assert_eq!(back.clips.iter().find(|x| &x.id == id).unwrap().span.s, *s, "and move out again"); }
    for (id, s) in &other { assert_eq!(back.clips.iter().find(|x| &x.id == id).unwrap().span.s, *s); }
}

#[test]
fn agent_edits_skip_the_persons_own_earlier_sessions() {
    use togeda_project::edit::agent_edits::{agent_edits, agent_edits_for};
    let mut a = open(1);
    let mut b = open(2); // an earlier session whose commits read like a run
    let t = a.song().tracks[0].id.clone();
    b.doc.set_next_commit_message("Claude: mix --volume -6");
    rename(&mut b, &t, "B");
    a.import(&b.export_snapshot()).unwrap();
    assert_eq!(agent_edits(&a.doc).len(), 1);
    assert!(agent_edits_for(&a.doc, &[2].into()).is_empty());
}

#[test]
fn lock_for_agents_sets_and_clears_a_midi_clips_lock() {
    let mut ed = open(1);
    let t = ed.add_midi_track("Lead", None, None);
    let c = ed.add_midi_clip(&t, 0.0, 3840.0, None, &[(60, 0.0, 480.0, 100)], None, true).unwrap();
    let nl = |ed: &Editor| ed.song().clips.iter().find(|x| x.id == c).unwrap().nl;
    ed.tx("Lock for Agents", |e| e.lock_clip_notes(&c, true, false));
    assert!(nl(&ed));
    ed.tx("Unlock for Agents", |e| e.lock_clip_notes(&c, false, false));
    assert!(!nl(&ed));
    ed.undo().unwrap();
    assert!(nl(&ed));
}

#[test]
fn a_section_name_typed_with_at_keeps_a_note_for_agents() {
    let mut ed = open(1);
    let id = ed.add_marker(0.0, "Intro");
    ed.rename_marker_typed(&id, "Verse @dark,  sparse, hats from bar 9");
    let m = ed.song().markers.iter().find(|m| m.id == id).cloned().unwrap();
    assert_eq!((m.name.as_str(), m.about.as_deref()), ("Verse", Some("dark, sparse, hats from bar 9")));
    ed.rename_marker_typed(&id, "Verse 1");
    let m = ed.song().markers.iter().find(|m| m.id == id).cloned().unwrap();
    assert_eq!((m.name.as_str(), m.about.as_deref()), ("Verse 1", Some("dark, sparse, hats from bar 9")), "no @ keeps the note");
    ed.rename_marker_typed(&id, "@wider now");
    let m = ed.song().markers.iter().find(|m| m.id == id).cloned().unwrap();
    assert_eq!((m.name.as_str(), m.about.as_deref()), ("Verse 1", Some("wider now")), "only @ keeps the name");
    ed.rename_marker_typed(&id, "Verse @");
    assert_eq!(ed.song().markers.iter().find(|m| m.id == id).cloned().unwrap().about, None, "an empty @ clears it");
}

#[test]
fn a_section_locked_from_claude_locks_its_bars() {
    let mut ed = open(1);
    let bar = 4.0 * 960.0;
    for m in ed.song().markers.clone() { ed.delete_marker(&m.id); }
    let a = ed.add_marker(0.0, "Intro");
    let b = ed.add_marker(8.0 * bar, "Verse");
    ed.add_marker(16.0 * bar, "Chorus");
    ed.set_marker_no_agent(&[b.clone()], true);
    assert_eq!(togeda_project::locks::song_locks(&ed.song()), vec![(9, 16)]);
    ed.set_marker_no_agent(&[a], true);
    assert_eq!(togeda_project::locks::song_locks(&ed.song()), vec![(1, 16)], "touching locks join");
    ed.set_marker_no_agent(&[b], false);
    assert_eq!(togeda_project::locks::song_locks(&ed.song()), vec![(1, 8)]);
}

#[test]
fn an_old_plan_folds_into_section_notes_comments_and_locks() {
    let mut ed = open(1);
    let bar = 4.0 * 960.0;
    for m in ed.song().markers.clone() { ed.delete_marker(&m.id); }
    let a = ed.add_marker(0.0, "Intro");
    let b = ed.add_marker(8.0 * bar, "Verse");
    let before = ed.threads().len();
    ed.set_meta("scorePlan", Some(&serde_json::json!({
        "vibes": { a.clone(): "dark, dry", b.clone(): "lifts" },
        "marks": [{ "bar": 5, "text": "hats in" }],
        "locks": [{ "from": 10, "to": 12 }],
        "phrase": 8,
        "energy": [{ "from": 1, "level": 3 }],
    })));
    ed.commit();
    assert!(ed.fold_plan());
    let s = ed.song();
    assert_eq!(s.markers.iter().map(|m| m.about.clone()).collect::<Vec<_>>(), vec![Some("dark, dry".into()), Some("lifts".into())]);
    assert!(s.markers.iter().find(|m| m.id == b).unwrap().no_agent && !s.markers.iter().find(|m| m.id == a).unwrap().no_agent);
    assert_eq!(s.score_plan, Some(serde_json::json!({ "energy": [{ "from": 1, "level": 3 }] })), "agents' energy stays");
    let th = ed.threads();
    assert_eq!(th.len(), before + 1);
    assert!(!ed.fold_plan(), "only once");
}

#[test]
fn locked_bars_before_any_section_stay_locked_after_the_fold() {
    let mut ed = open(1);
    let bar = 4.0 * 960.0;
    for m in ed.song().markers.clone() { ed.delete_marker(&m.id); }
    ed.set_meta("scorePlan", Some(&serde_json::json!({ "locks": [{ "from": 10, "to": 12 }], "vibes": {} })));
    ed.commit();
    assert!(ed.fold_plan());
    assert_eq!(togeda_project::locks::song_locks(&ed.song()), vec![(10, 12)], "no section to carry it: the lock stays");
    assert!(!ed.fold_plan(), "nothing more to fold");
    ed.add_marker(8.0 * bar, "Verse");
    ed.set_meta("scorePlan", Some(&serde_json::json!({ "locks": [{ "from": 3, "to": 12 }] })));
    ed.commit();
    assert!(ed.fold_plan());
    assert_eq!(togeda_project::locks::song_locks(&ed.song()), vec![(3, togeda_project::locks::LAST_BAR)], "bars 3-8 stay, the Verse takes the rest");
    assert!(!ed.fold_plan());
}

#[test]
fn a_copied_section_keeps_its_note_and_its_lock_from_claude() {
    let mut ed = open(1);
    let bar = 4.0 * 960.0;
    for m in ed.song().markers.clone() { ed.delete_marker(&m.id); }
    let a = ed.add_marker(0.0, "Verse");
    ed.add_marker(8.0 * bar, "Chorus");
    ed.set_marker_about(&a, Some("dark, sparse"));
    ed.set_marker_no_agent(&[a.clone()], true);
    let m = ed.song().markers.iter().find(|m| m.id == a).cloned().unwrap();
    let id = ed.copy_song_range(0.0, 8.0 * bar, 16.0 * bar, Some(&m)).unwrap();
    let c = ed.song().markers.iter().find(|m| m.id == id).cloned().unwrap();
    assert_eq!((c.about.as_deref(), c.no_agent), (Some("dark, sparse"), true));
}

#[test]
fn a_held_key_is_one_undo_step() {
    let mut ed = open(1);
    let id = ed.song().tracks[0].id.clone();
    let was = name_of(&ed, &id);
    ed.hold();
    for n in ["A", "AB", "ABC"] {
        ed.tx(&format!("Rename to {n}"), |e| rename(e, &id, n));
        assert_eq!(name_of(&ed, &id), n, "each repeat shows at once");
    }
    ed.release();
    assert_eq!(ed.undo.next(false).as_deref(), Some("Rename to A"), "named by the first press");
    ed.undo().unwrap();
    assert_eq!(name_of(&ed, &id), was, "one Undo takes all the repeats back");
}

#[test]
fn undo_lets_go_of_a_held_step() {
    let mut ed = open(1);
    let id = ed.song().tracks[0].id.clone();
    let was = name_of(&ed, &id);
    ed.hold();
    ed.tx("Rename", |e| rename(e, &id, "X"));
    ed.undo().unwrap();
    assert_eq!(name_of(&ed, &id), was);
    assert!(!ed.undo.holding());
}

#[test]
fn the_last_track_always_stays() {
    // Leo 2026-12-07, "make one track always there, dont allow to delete all (like live does)".
    let mut ed = open(1);
    let ids: Vec<String> = ed.song().tracks.iter().map(|t| t.id.clone()).collect();
    assert!(ids.len() >= 2);
    let (last, rest) = ids.split_last().unwrap();
    for id in rest { assert!(ed.delete_track(id), "{id} goes while others are left"); }
    assert!(!ed.delete_track(last), "the last track stays");
    assert_eq!(ed.song().tracks.len(), 1);
    // A group holding every track is the last too; a return can always go.
    let mut ed = open(1);
    let all: Vec<String> = ed.song().tracks.iter().filter(|t| t.parent.is_none()).map(|t| t.id.clone()).collect();
    let g = ed.group_tracks(&all, "All", false).expect("a group");
    let n = ed.song().tracks.len();
    assert!(!ed.leaves_a_track(&[g.as_str()]));
    assert!(!ed.delete_track(&g));
    assert_eq!(ed.song().tracks.len(), n);
    let r = ed.add_return("Return").expect("a return");
    assert!(ed.delete_track(&r));
}

#[test]
fn only_edits_you_can_hear_count_as_heard() {
    use togeda_project::edit::agent_edits::{agent_edits, edit_heard};
    let mut a = open(1);
    let lead = a.add_midi_track("Lead", None, None);
    a.add_midi_clip(&lead, 0.0, 3840.0, None, &[(60, 0.0, 480.0, 100)], None, true).unwrap();
    a.doc.commit();
    let mut b = open(2);
    b.import(&a.export_snapshot()).unwrap();
    let run = |b: &mut Editor, what: &str, f: &dyn Fn(&mut Editor)| { b.doc.set_next_commit_message(&format!("Claude: {what}")); f(b); b.doc.commit(); };
    run(&mut b, "rename", &|e| e.set_track(&lead, TrackFields { name: Some("Lead 2".into()), color: Some(3), ..Default::default() }));
    run(&mut b, "new track", &|e| { e.add_midi_track("Pad", None, None); });
    let pad = b.song().tracks.iter().find(|t| t.name == "Pad").unwrap().id.clone();
    run(&mut b, "pad down", &|e| e.set_track(&pad, TrackFields { volume_db: Some(-6.0), ..Default::default() }));
    run(&mut b, "lead down", &|e| e.set_track(&lead, TrackFields { volume_db: Some(-6.0), ..Default::default() }));
    run(&mut b, "keys", &|e| { let k = e.add_midi_track("Keys", None, None); e.set_track(&k, TrackFields { volume_db: Some(-3.0), ..Default::default() }); });
    run(&mut b, "scene", &|e| { let id = e.add_scene("Verse", None, false); e.rename_scene(&id, "Chorus"); });
    run(&mut b, "pad notes", &|e| { e.add_midi_clip(&pad, 0.0, 3840.0, None, &[(64, 0.0, 480.0, 100)], None, true).unwrap(); });
    a.import(&b.export_snapshot()).unwrap();
    let song = a.song();
    let heard: Vec<(String, bool)> = agent_edits(&a.doc).iter().rev().map(|e| (e.what.clone(), edit_heard(&a.doc, &song, e))).collect();
    assert_eq!(heard, vec![("rename".into(), false), ("new track".into(), false), ("pad down".into(), true), ("lead down".into(), true), ("keys".into(), false), ("scene".into(), false), ("pad notes".into(), true)]);
}
