//! Spec tests for SECT (sections), docs/specs/editor.md.
//! Not testable here: SECT-4 (a new section's made-up name is chosen in crates/app's ruler code; no headless function
//! makes it, `add_marker` takes the name it is given) and the pointer side of SECT-3's drag (crates/app).
use editor_core::sections::{at, drop_to, made_up_name, move_to, note_text, pill, time};
use loro::LoroDoc;
use project::edit::{Editor, Env};

const BAR: f64 = 3840.0;

fn fresh() -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
}
fn marker(ed: &Editor, id: &str) -> project::types::Marker { ed.song().markers.iter().find(|m| m.id == id).unwrap().clone() }

// EDT-SECT-1
#[test]
fn sect_1_text_after_at_is_the_sections_note_and_the_name_keeps_the_part_before() {
    let mut ed = fresh();
    let id = ed.add_marker(0.0, "Intro");
    ed.rename_marker_typed(&id, "Verse @dark, sparse");
    let m = marker(&ed, &id);
    assert_eq!((m.name.as_str(), m.about.as_deref()), ("Verse", Some("dark, sparse")));
}

// EDT-SECT-1
#[test]
fn sect_1_a_name_with_no_at_leaves_the_note_as_it_was() {
    let mut ed = fresh();
    let id = ed.add_marker(0.0, "Intro");
    ed.rename_marker_typed(&id, "Verse @dark");
    ed.rename_marker_typed(&id, "Chorus");
    let m = marker(&ed, &id);
    assert_eq!((m.name.as_str(), m.about.as_deref()), ("Chorus", Some("dark")));
}

// EDT-SECT-1
#[test]
fn sect_1_an_empty_note_after_at_clears_it() {
    let mut ed = fresh();
    let id = ed.add_marker(0.0, "Intro");
    ed.rename_marker_typed(&id, "Verse @dark");
    ed.rename_marker_typed(&id, "Verse @");
    let m = marker(&ed, &id);
    assert_eq!((m.name.as_str(), m.about.as_deref()), ("Verse", None));
}

// EDT-SECT-1
#[test]
fn sect_1_a_name_of_only_at_text_keeps_the_name_and_sets_the_note() {
    let mut ed = fresh();
    let id = ed.add_marker(0.0, "Intro");
    ed.rename_marker_typed(&id, "@big drums");
    let m = marker(&ed, &id);
    assert_eq!((m.name.as_str(), m.about.as_deref()), ("Intro", Some("big drums")));
}

// EDT-SECT-1
#[test]
fn sect_1_the_typed_name_and_note_are_trimmed_and_squeezed() {
    let mut ed = fresh();
    let id = ed.add_marker(0.0, "Intro");
    ed.rename_marker_typed(&id, "  Verse  @ dark   sparse ");
    let m = marker(&ed, &id);
    assert_eq!((m.name.as_str(), m.about.as_deref()), ("Verse", Some("dark sparse")));
}

// EDT-SECT-1
#[test]
fn sect_1_the_notes_band_says_locked_first_then_the_note() {
    assert_eq!(note_text(Some("dark"), true), "Locked from Claude · dark");
    assert_eq!(note_text(None, false), "");
}

// EDT-SECT-2
#[test]
fn sect_2_sections_are_kept_in_time_order_whatever_order_they_were_added() {
    let mut ed = fresh();
    ed.add_marker(8.0 * BAR, "Outro");
    ed.add_marker(0.0, "Intro");
    ed.add_marker(4.0 * BAR, "Chorus");
    let names: Vec<String> = ed.song().markers.iter().map(|m| m.name.clone()).collect();
    assert_eq!(names, ["Intro", "Chorus", "Outro"]);
    let sec: Vec<(String, f64, Option<f64>)> = ed.song().sections.iter().map(|s| (s.name.clone(), s.start, s.end)).collect();
    assert_eq!(sec[1], ("Chorus".to_string(), 4.0 * BAR, Some(8.0 * BAR)));
    assert_eq!(sec[2].2, None, "the last one runs on");
}

// EDT-SECT-2
#[test]
fn sect_2_a_project_with_no_sections_is_one_whole_project_and_one_starting_late_gets_a_start() {
    let mut ed = fresh();
    assert_eq!(ed.song().sections.len(), 1);
    assert_eq!(ed.song().sections[0].name, "Whole Project");
    ed.add_marker(2.0 * BAR, "Verse");
    let s = ed.song().sections.clone();
    assert_eq!((s[0].name.as_str(), s[0].start, s[0].end), ("Start", 0.0, Some(2.0 * BAR)));
}

// EDT-SECT-2
#[test]
fn sect_2_moving_a_section_past_another_reorders_them_by_time() {
    let mut ed = fresh();
    let a = ed.add_marker(0.0, "A");
    ed.add_marker(4.0 * BAR, "B");
    ed.set_marker(&a, Some(8.0 * BAR), None, None);
    let names: Vec<String> = ed.song().markers.iter().map(|m| m.name.clone()).collect();
    assert_eq!(names, ["B", "A"]);
}

// EDT-SECT-2
#[test]
fn sect_2_only_the_first_nine_pills_carry_the_jump_key_number() {
    let w = |s: &str| s.len() as f32 * 6.0;
    assert_eq!(pill(8, "Bridge", false, 0.0, w).num, "9");
    assert_eq!(pill(9, "Bridge", false, 0.0, w).num, "", "the tenth has only its name");
    assert_eq!(pill(9, "Marker 10", false, 0.0, w).num, "10", "a made-up name keeps its number so it can be told apart");
}

// EDT-SECT-2
#[test]
fn sect_2_made_up_names_from_other_daws_are_recognised() {
    for n in ["Marker 3", "Untitled", "Locator 2", "Memory Location 4"] { assert!(made_up_name(n), "{n}"); }
    assert!(!made_up_name("Chorus 2"));
}

// EDT-SECT-2
#[test]
fn sect_2_a_section_runs_to_the_next_and_the_last_ends_on_a_whole_bar() {
    let starts = [0.0, 16.0, 32.0];
    assert_eq!(time(&starts, 0, 50.0, 4.0), Some((0.0, 16.0)));
    assert_eq!(time(&starts, 2, 50.0, 4.0), Some((32.0, 52.0)));
    assert_eq!(time(&starts, 2, 10.0, 4.0), Some((32.0, 36.0)), "at least a bar");
    assert_eq!(time(&starts, 3, 50.0, 4.0), None);
}

// EDT-SECT-2
#[test]
fn sect_2_the_pill_under_the_pointer_is_the_one_drawn_on_top() {
    let w = |s: &str| s.len() as f32 * 6.0;
    let ps = vec![pill(0, "Verse", false, 0.0, w), pill(1, "Chorus", false, 30.0, w)];
    assert_eq!(at(&ps, 35.0), Some(1), "the later one where they overlap");
    assert_eq!(at(&ps, 5.0), Some(0));
    assert_eq!(at(&ps, 900.0), None);
}

// EDT-SECT-3
#[test]
fn sect_3_moving_a_section_keeps_its_name_note_and_lock() {
    let mut ed = fresh();
    let id = ed.add_marker(4.0 * BAR, "Verse");
    ed.rename_marker_typed(&id, "Verse @dark");
    ed.set_marker_no_agent(&[id.clone()], true);
    ed.set_marker(&id, Some(8.0 * BAR), None, None);
    let m = marker(&ed, &id);
    assert_eq!((m.name.as_str(), m.about.as_deref(), m.no_agent, m.tick), ("Verse", Some("dark"), true, 8.0 * BAR));
}

// EDT-SECT-3
#[test]
fn sect_3_a_moved_section_keeps_its_id_and_color() {
    let mut ed = fresh();
    let id = ed.add_marker(BAR, "Verse");
    ed.set_marker(&id, None, None, Some(Some(3.0)));
    ed.set_marker(&id, Some(2.0 * BAR), None, None);
    assert_eq!(ed.song().markers.len(), 1);
    assert_eq!(marker(&ed, &id).color, Some(3.0));
}

// EDT-SECT-3
#[test]
fn sect_3_dropping_a_section_on_another_goes_before_or_after_it_and_refuses_no_change() {
    let starts = [0.0, 16.0, 32.0];
    assert_eq!(drop_to(&starts, 2, 0, false, false, 48.0, 4.0), Some(0.0));
    assert_eq!(drop_to(&starts, 0, 2, true, false, 48.0, 4.0), Some(48.0));
    assert_eq!(drop_to(&starts, 1, 0, true, false, 48.0, 4.0), None, "already there");
    assert_eq!(drop_to(&starts, 1, 1, false, false, 48.0, 4.0), None);
}

// EDT-SECT-3
#[test]
fn sect_3_move_earlier_and_later_go_to_the_neighbours_places() {
    let starts = [0.0, 16.0, 32.0];
    assert_eq!(move_to(&starts, 1, false, 50.0, 4.0), Some(0.0));
    assert_eq!(move_to(&starts, 1, true, 50.0, 4.0), Some(52.0));
    assert_eq!(move_to(&starts, 0, false, 50.0, 4.0), None);
    assert_eq!(move_to(&starts, 2, true, 50.0, 4.0), None);
}

// EDT-SECT-3
#[test]
fn sect_3_a_rename_and_a_move_by_two_people_both_stay() {
    let mut ed = fresh();
    let id = ed.add_marker(BAR, "Verse");
    ed.set_marker(&id, None, Some("Chorus"), None);
    ed.set_marker(&id, Some(2.0 * BAR), None, None);
    let m = marker(&ed, &id);
    assert_eq!((m.name.as_str(), m.tick), ("Chorus", 2.0 * BAR));
}
