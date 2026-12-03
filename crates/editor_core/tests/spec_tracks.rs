//! Spec docs/specs/editor.md TRACK rules, against the project crate's Editor and the header/track_layout logic.
use project::edit::trackcopy::{CopyOpts, DUPLICATE};
use loro::ToJson;
use project::edit::{Editor, Env, NewClip, TrackFields};
use editor_core::header::{self, Head, Tag};
use editor_core::track_layout as tl;

const BAR: f64 = 4.0 * 960.0;
fn ed() -> Editor { Editor::new(loro::LoroDoc::new(), None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000)) }
fn names(e: &Editor) -> Vec<String> { e.song().tracks.iter().map(|t| t.name.clone()).collect() }
fn ids(e: &Editor) -> Vec<String> { e.song().tracks.iter().map(|t| t.id.clone()).collect() }
fn track(e: &Editor, id: &str) -> project::types::Track { e.song().tracks.iter().find(|t| t.id == id).unwrap().clone() }

// EDT-TRACK-1
#[test]
fn track_1_a_new_track_goes_right_after_the_selected_one() {
    let mut e = ed();
    let a = e.add_track("Audio 1", None, None);
    e.add_track("Audio 2", None, None);
    e.add_track("Audio 3", None, Some(&a));
    assert_eq!(names(&e), ["Audio 1", "Audio 3", "Audio 2"]);
}

// EDT-TRACK-1
#[test]
fn track_1_a_new_track_with_nothing_selected_goes_to_the_end() {
    let mut e = ed();
    e.add_track("A", None, None);
    e.add_track("B", None, None);
    assert_eq!(names(&e), ["A", "B"]);
}

// EDT-TRACK-1
#[test]
fn track_1_a_new_midi_track_is_a_midi_track() {
    let mut e = ed();
    let a = e.add_track("Audio 1", None, None);
    let m = e.add_midi_track("MIDI 1", None, Some(&a));
    assert!(track(&e, &m).midi);
    assert!(!track(&e, &a).midi);
    assert_eq!(names(&e), ["Audio 1", "MIDI 1"]);
}

// EDT-TRACK-2
#[test]
fn track_2_duplicate_track_copies_volume_pan_color_and_clips_right_under_it() {
    let mut e = ed();
    let bass = e.add_track("Bass", Some(3), None);
    e.add_track("Keys", None, None);
    e.set_track(&bass, TrackFields { volume_db: Some(-6.0), pan: Some(0.25), ..Default::default() });
    e.add_clip(NewClip::audio(&bass, BAR, &"a".repeat(64), 48000.0, "Take"), true);
    let scratch = Editor::new(e.doc.fork(), None, "duplicate", Env::fixed_from(1_700_000_000_000.0, 2000));
    let c = e.copy_tracks_from(&scratch, &CopyOpts { ids: vec![bass.clone()], after: Some(bass.clone()), ..Default::default() });
    let copy = track(&e, &c.tracks[0]);
    assert_eq!((copy.volume_db, copy.pan, copy.color), (-6.0, 0.25, 3));
    assert_eq!(e.song().clips.iter().filter(|k| k.span.t == copy.id).count(), 1);
    assert_eq!(e.song().tracks[1].id, copy.id, "right under the original");
}

// EDT-TRACK-2
#[test]
fn track_2_a_duplicate_is_named_like_a_finder_copy() {
    // Leo 2026-12-03: "Bass copy", then "Bass copy 2"; a copy of a copy counts on instead of adding " copy" again.
    let mut e = ed();
    let bass = e.add_track("Bass", None, None);
    let dup = |e: &mut Editor, id: &str| {
        let scratch = Editor::new(e.doc.fork(), None, "duplicate", Env::fixed_from(1_700_000_000_000.0, 2000));
        let c = e.copy_tracks_from(&scratch, &CopyOpts { ids: vec![id.to_string()], after: Some(id.to_string()), suffix: DUPLICATE.into(), ..Default::default() });
        track(e, &c.tracks[0]).name.clone()
    };
    assert_eq!(dup(&mut e, &bass), "Bass copy");
    assert_eq!(dup(&mut e, &bass), "Bass copy 2");
    let copy2 = e.song().tracks.iter().find(|t| t.name == "Bass copy 2").unwrap().id.clone();
    assert_eq!(dup(&mut e, &copy2), "Bass copy 3");
    let name = e.add_track("Copy", None, None);
    assert_eq!(dup(&mut e, &name), "Copy copy", "a name that is only a word stays whole");
    // Copies deleted since: a copy of "Bass copy 2" still counts on from 2.
    let only = e.add_track("Keys copy 2", None, None);
    assert_eq!(dup(&mut e, &only), "Keys copy 3");
    // A long name gives way to the whole suffix and its number, within 64 characters.
    let long = e.add_track(&"x".repeat(64), None, None);
    let c1 = dup(&mut e, &long);
    assert!(c1.ends_with(" copy") && c1.chars().count() <= 64, "{c1}");
    let c2 = dup(&mut e, &long);
    assert!(c2.ends_with(" copy 2") && c2.chars().count() <= 64, "{c2}");
}

// EDT-TRACK-3
#[test]
fn track_3_deleting_tracks_is_one_undo_step_that_restores_their_places() {
    let mut e = ed();
    let (a, b, c) = (e.add_track("A", None, None), e.add_track("B", None, None), e.add_track("C", None, None));
    e.tx("Delete Tracks", |e| { e.delete_track(&a); e.delete_track(&c); });
    assert_eq!(names(&e), ["B"]);
    e.undo().unwrap();
    assert_eq!(ids(&e), [a, b, c.clone()]);
}

// EDT-TRACK-3
#[test]
fn track_3_redo_deletes_them_again() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    e.add_track("B", None, None);
    e.tx("Delete Track", |e| e.delete_track(&a));
    e.undo().unwrap();
    assert_eq!(names(&e), ["A", "B"]);
    e.redo().unwrap();
    assert_eq!(names(&e), ["B"]);
}

// EDT-TRACK-4
#[test]
fn track_4_moving_a_track_up_one_place_swaps_it_with_its_neighbor() {
    let mut e = ed();
    let _a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    e.add_track("C", None, None);
    let a = ids(&e)[0].clone();
    e.move_track(&b, Some(&a));
    assert_eq!(names(&e), ["B", "A", "C"]);
}

// EDT-TRACK-4
#[test]
fn track_4_moving_a_track_down_one_place_keeps_the_others_in_order() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    e.add_track("B", None, None);
    let c = e.add_track("C", None, None);
    e.move_track(&a, Some(&c));
    assert_eq!(names(&e), ["B", "A", "C"]);
}

// EDT-TRACK-4
#[test]
fn track_4_moving_the_last_track_to_the_end_changes_nothing() {
    let mut e = ed();
    e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    e.move_track(&b, None);
    assert_eq!(names(&e), ["A", "B"]);
}

// EDT-TRACK-5
#[test]
fn track_5_heights_are_clamped_to_36_and_200() {
    assert_eq!((tl::clamp_h(0.0), tl::clamp_h(-5.0), tl::clamp_h(1000.0)), (36.0, 36.0, 200.0));
    assert_eq!(tl::clamp_h(100.4), 100.0);
}

// EDT-TRACK-5
#[test]
fn track_5_a_dragged_header_drops_between_rows_by_the_row_middle() {
    let rows = [(0.0, 60.0), (60.0, 60.0), (120.0, 60.0)];
    assert_eq!(tl::drop_slot(&rows, 29.0), 0);
    assert_eq!(tl::drop_slot(&rows, 31.0), 1);
    assert_eq!(tl::drop_slot(&rows, 200.0), 3);
    assert_eq!(tl::slot_y(&rows, 1), 60.0);
}

// EDT-TRACK-5
#[test]
fn track_5_dropping_a_track_next_to_itself_moves_nothing() {
    let ids: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    assert_eq!(tl::move_to(&ids, 1, 1), None);
    assert_eq!(tl::move_to(&ids, 1, 2), None);
    assert_eq!(tl::move_to(&ids, 1, 3), Some(None));
}

// EDT-TRACK-6
#[test]
fn track_6_an_inactive_track_says_inactive_in_its_header() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    e.set_inactive(&[a.clone()], true);
    assert!(track(&e, &a).off);
    let head = Head { off: track(&e, &a).off, ..Default::default() };
    assert!(head.tags().contains(&(Tag::Inactive, "Inactive".to_string())));
    e.set_inactive(&[a.clone()], false);
    assert!(!track(&e, &a).off);
}

// EDT-TRACK-7
#[test]
fn track_7_a_protected_track_refuses_volume_pan_and_mute() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    e.set_protected(&[a.clone()], true, "Anna");
    e.set_track(&a, TrackFields { volume_db: Some(-9.0), pan: Some(0.5), mute: Some(true), ..Default::default() });
    let t = track(&e, &a);
    assert_eq!((t.volume_db, t.pan, t.mute), (0.0, 0.0, false));
    let r = e.refused.clone().unwrap();
    assert_eq!(header::refused_said(&r.track, &r.by), "A is protected by Anna: no edits on it until it's unprotected.");
}

// EDT-TRACK-7
#[test]
fn track_7_a_protected_track_refuses_clip_edits() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let c = e.add_clip(NewClip::audio(&a, 0.0, &"a".repeat(64), 48000.0, "C"), true);
    e.set_protected(&[a.clone()], true, "Anna");
    e.soft_delete(&[c.clone()]);
    assert!(e.song().clips.iter().any(|k| k.id == c), "the clip is still there");
}

// EDT-TRACK-7
#[test]
fn track_7_a_protected_track_refuses_sends_and_delete() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let r = e.add_return("Reverb").unwrap();
    e.set_protected(&[a.clone()], true, "Anna");
    e.set_send(&a, &r, -6.0, false);
    assert!(track(&e, &a).sends.is_empty());
    e.delete_track(&a);
    assert_eq!(names(&e), ["A"]);
}

// EDT-TRACK-7
#[test]
fn track_7_name_and_color_stay_free_on_a_protected_track() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    e.set_protected(&[a.clone()], true, "Anna");
    e.set_track(&a, TrackFields { name: Some("Lead".into()), color: Some(5), ..Default::default() });
    let t = track(&e, &a);
    assert_eq!((t.name.as_str(), t.color), ("Lead", 5));
}

// EDT-TRACK-7
#[test]
fn track_7_unprotecting_lets_edits_through_again() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    e.set_protected(&[a.clone()], true, "Anna");
    e.set_protected(&[a.clone()], false, "Anna");
    e.set_track(&a, TrackFields { volume_db: Some(-3.0), ..Default::default() });
    assert_eq!(track(&e, &a).volume_db, -3.0);
}

// EDT-TRACK-7
#[test]
fn track_7_the_protection_words_name_who_protected() {
    let n = vec!["Bass".to_string()];
    assert_eq!(header::protect_said(&n, false, Some("Ben"), "Anna"), "Bass is unprotected (Ben protected it).");
    assert_eq!(header::protect_said(&n, false, Some("Anna"), "Anna"), "Bass is unprotected.");
}

// EDT-TRACK-8
#[test]
fn track_8_group_goes_in_the_first_tracks_place_with_order_kept() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    let c = e.add_track("C", None, None);
    let d = e.add_track("D", None, None);
    // picked out of order: the group still holds them in track order
    let g = e.group_tracks(&[d.clone(), b.clone(), c.clone()], "Group", false).unwrap();
    let s = e.song();
    let top: Vec<&str> = s.tracks.iter().filter(|t| t.parent.is_none()).map(|t| t.id.as_str()).collect();
    assert_eq!(top, [a.as_str(), g.as_str()]);
    let inside: Vec<&str> = s.tracks.iter().filter(|t| t.parent.as_deref() == Some(g.as_str())).map(|t| t.id.as_str()).collect();
    assert_eq!(inside, [b.as_str(), c.as_str(), d.as_str()]);
}

// EDT-TRACK-8
#[test]
fn track_8_ungroup_puts_the_members_back_where_the_group_was() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    let c = e.add_track("C", None, None);
    let z = e.add_track("Z", None, None);
    let g = e.group_tracks(&[b.clone(), c.clone()], "Group", false).unwrap();
    e.ungroup(&g);
    let s = e.song();
    let top: Vec<&str> = s.tracks.iter().filter(|t| t.parent.is_none()).map(|t| t.id.as_str()).collect();
    assert_eq!(top, [a.as_str(), b.as_str(), c.as_str(), z.as_str()]);
}

// EDT-TRACK-8
#[test]
fn track_8_group_is_one_undo_step() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    e.tx("Group Tracks", |e| { e.group_tracks(&[a.clone(), b.clone()], "Group", false); });
    e.undo().unwrap();
    assert_eq!(names(&e), ["A", "B"]);
    assert!(track(&e, &a).parent.is_none());
}

// EDT-TRACK-9
#[test]
fn track_9_hiding_is_kept_per_person_outside_the_project() {
    // Per-person prefs go to a temporary data folder, never the real editor-prefs.json (the only test in this binary
    // that reads prefs, so setting the variable here is safe).
    let data = tempfile::tempdir().unwrap();
    // SAFETY: no other test in this binary reads DAW_BRIDGE_DATA.
    unsafe { std::env::set_var("DAW_BRIDGE_DATA", data.path()); }
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let before = serde_json::to_string(&e.doc.get_deep_value().to_json()).unwrap();
    let file = std::path::Path::new("/nonexistent/spec-tracks-hidden.togeda");
    let hidden: std::collections::BTreeSet<String> = [a.clone()].into();
    tl::keep_hidden(Some("spec-track-9"), file, &hidden);
    assert_eq!(tl::hidden_of(Some("spec-track-9"), file), hidden);
    tl::keep_hidden(Some("spec-track-9"), file, &Default::default());
    assert!(tl::hidden_of(Some("spec-track-9"), file).is_empty());
    assert_eq!(serde_json::to_string(&e.doc.get_deep_value().to_json()).unwrap(), before, "the project doc is untouched");
    assert_eq!(names(&e), ["A"], "a hidden track is still in the song, so it still plays");
}
