//! Spec tests for docs/specs/editor.md "ROLL: Piano roll" (EDT-ROLL-1..9). The roll's gestures are pure functions
//! (roll/ops.rs, layout.rs, view.rs) and the writes are the Editor's, so everything runs with no window, fixed ids and
//! no sleeps.
//!
//! Not testable headless (GPUI pointer and drawing code in crates/app/src/roll): that a double-click is what calls
//! `new_note`, Shift-click adding to a selection (ROLL-6: only "which notes touch the box" is pure), Cmd and Option
//! being read from the event, the Shift-arrow octave key mapping (only `nudge` with 12 is pure), the scroll wheel and
//! pinch going into `zoom_at`, drawing, and the lane stroke being sampled from the mouse. The view tests in
//! crates/app/tests/roll.rs cover some of that with a fake window.
use editor_core::midi::to_take;
use editor_core::roll::layout::{clamp_row, in_scale, rows_list, snap_to_scale, Fold, Geom, Part, Scale, KEYS, ROW_MAX, ROW_MIN};
use editor_core::roll::ops::*;
use editor_core::roll::prefs::Prefs;
use editor_core::roll::view::{row_after, zoom_at, MAX_PPT, MIN_PPT, ZOOM_NOTCH};
use loro::LoroDoc;
use project::edit::{Editor, Env};
use project::types::Note;
use project::PPQ;

const BAR: f64 = 4.0 * PPQ;
const STEP: f64 = PPQ / 4.0; // a sixteenth

fn note(id: &str, p: i64, t: f64, d: f64, v: i64) -> Note { Note { id: id.into(), p, t, d, v, lk: false, c: None, r: None, off: false, op: None } }
/// The roll at 0.25 px a tick (a bar is 960 px), top row C5 (72), rows 10 px, one lane.
fn geom() -> Geom { Geom { w: 1200.0, h: 400.0, row: 10.0, v0: 0.0, ppt: 0.25, list: (0..=127u8).rev().collect(), top: 127 - 72, lane_h: 52.0, lanes: 1, shift: 0.0, keys: 0.0 } }
fn c_major() -> Scale { (0, "major".to_string()) }
fn open() -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000))
}
/// A MIDI clip two bars long on a new MIDI track.
fn clip(ed: &mut Editor) -> String {
    let t = ed.add_midi_track("Keys", None, None);
    ed.add_midi_clip(&t, 0.0, 2.0 * BAR, None, &[], None, true).unwrap()
}
fn notes_of(ed: &Editor, id: &str) -> Vec<Note> { ed.song().clips.iter().find(|c| c.id == id).unwrap().notes.clone().unwrap() }

// EDT-ROLL-1
#[test]
fn roll_1_a_new_note_is_one_grid_step_long_at_the_snapped_cell_under_the_pointer() {
    let g = geom();
    // tick 500 is nearer the line at 480 than 720; y of C5's row.
    let n = new_note(&g, g.x(500.0), g.y(72).unwrap() + 3.0, STEP, BAR, 0.0, false, None);
    assert_eq!((n.p, n.t, n.d, n.v), (72, 480.0, STEP, 100));
    assert!(n.id.is_empty(), "a new note has no id yet");
    // The last length the person used carries over.
    assert_eq!(new_note(&g, g.x(500.0), g.y(60).unwrap(), STEP, BAR, 480.0, false, None).d, 480.0);
}

// EDT-ROLL-1
#[test]
fn roll_1_a_double_click_in_the_later_half_of_a_cell_lands_in_that_cell() {
    // As in Live and Logic: the note goes in the cell the pointer is in, not on the nearest line (700 -> 480, not 720).
    let g = geom();
    let n = new_note(&g, g.x(700.0), g.y(60).unwrap(), STEP, BAR, 0.0, false, None);
    assert_eq!(n.t, 480.0);
    assert_eq!(n.t % STEP, 0.0, "always on the grid");
    assert_eq!(cell_start(700.0, STEP, BAR), 480.0, "Draw mode uses the cell's start");
}

// EDT-ROLL-1
#[test]
fn roll_1_the_grid_is_a_sixteenth_when_it_is_bar_or_off_and_triplets_are_two_thirds() {
    assert_eq!(grid_ticks("16"), 240.0);
    assert_eq!(grid_ticks("4"), 960.0);
    assert_eq!(grid_ticks("32"), 120.0);
    assert_eq!(grid_ticks("bar"), 240.0, "Bar falls back to 1/16");
    assert_eq!(grid_ticks("off"), 240.0, "Off falls back to 1/16");
    assert_eq!(grid_ticks(""), 240.0);
    assert_eq!(grid_ticks("0"), 240.0, "no division by zero");
    assert_eq!(grid_ticks("8t"), 320.0);
}

// EDT-ROLL-1
#[test]
fn roll_1_cmd_places_a_note_freely_where_the_pointer_is() {
    let g = geom();
    let n = new_note(&g, g.x(500.0), g.y(60).unwrap(), STEP, BAR, 0.0, true, Some(&c_major()));
    assert_eq!(n.t, 500.0);
    // Free also skips Snap to Key: C#3 (61) stays, where a snapped click would move it into the scale.
    let free = new_note(&g, g.x(0.0), g.y(61).unwrap(), STEP, BAR, 0.0, true, Some(&c_major()));
    assert_eq!(free.p, 61);
    let snapped = new_note(&g, g.x(0.0), g.y(61).unwrap(), STEP, BAR, 0.0, false, Some(&c_major()));
    assert_eq!(snapped.p, 60, "down on a tie");
}

// EDT-ROLL-1
#[test]
fn roll_1_a_note_added_left_of_the_clip_start_starts_at_zero_and_counts_from_the_bar_lines() {
    let mut g = geom();
    g.shift = BAR; // the clip starts at bar 2 of the timeline
    let n = new_note(&g, g.x(0.0), g.y(60).unwrap(), STEP, BAR, 0.0, false, None);
    assert_eq!(n.t, 0.0, "never before the clip's start");
    let n = new_note(&g, g.x(BAR + 500.0), g.y(60).unwrap(), STEP, BAR, 0.0, false, None);
    assert_eq!(n.t, 480.0, "a note's tick is in the clip's own ticks");
}

// EDT-ROLL-2
#[test]
fn roll_2_moving_notes_keeps_their_lengths_and_velocities_and_their_distance_apart() {
    let g = geom();
    let a = note("a", 60, 960.0, 480.0, 90);
    let b = note("b", 64, 1920.0, 240.0, 30);
    let out = move_notes(&[a.clone(), b.clone()], &a, 480.0, -3, &g, STEP, BAR, false);
    assert_eq!((out[0].t, out[0].p), (1440.0, 63));
    assert_eq!((out[1].t, out[1].p), (2400.0, 67), "the other note follows by the same");
    assert_eq!((out[0].d, out[0].v, out[1].d, out[1].v), (480.0, 90, 240.0, 30));
    assert_eq!((out[0].id.as_str(), out[1].id.as_str()), ("a", "b"));
}

// EDT-ROLL-2
#[test]
fn roll_2_a_note_at_pitch_127_dragged_up_stays_at_127() {
    let g = geom();
    let top = note("a", 127, 0.0, 240.0, 100);
    let out = move_notes(&[top.clone()], &top, 0.0, -20, &g, STEP, BAR, false);
    assert_eq!(out[0].p, 127);
    let bottom = note("b", 0, 0.0, 240.0, 100);
    assert_eq!(move_notes(&[bottom.clone()], &bottom, 0.0, 20, &g, STEP, BAR, false)[0].p, 0, "and 0 stays at 0");
}

// EDT-ROLL-2
#[test]
fn roll_2_a_group_moved_past_the_top_keeps_its_shape_instead_of_squashing() {
    let g = geom();
    let (lo, hi) = (note("lo", 100, 0.0, 240.0, 100), note("hi", 125, 0.0, 240.0, 100));
    // Grab the low one and drag 12 rows up: the high one stops at 127, so the group moves only 2.
    let out = move_notes(&[lo.clone(), hi.clone()], &lo, 0.0, -12, &g, STEP, BAR, false);
    assert_eq!((out[0].p, out[1].p), (102, 127));
    assert_eq!(out[1].p - out[0].p, hi.p - lo.p, "the interval is kept");
}

// EDT-ROLL-2
#[test]
fn roll_2_notes_dragged_before_the_clip_start_stop_at_zero_together() {
    let g = geom();
    let (a, b) = (note("a", 60, 240.0, 240.0, 100), note("b", 62, 720.0, 240.0, 100));
    let out = move_notes(&[a.clone(), b.clone()], &b, -5000.0, 0, &g, STEP, BAR, false);
    assert_eq!((out[0].t, out[1].t), (0.0, 480.0), "the earliest note stops at 0 and the gap stays");
}

// EDT-ROLL-2
#[test]
fn roll_2_in_a_folded_roll_a_move_steps_from_row_to_row_not_semitone_to_semitone() {
    let mut g = geom();
    g.list = vec![72, 67, 64, 60]; // Fold: only the pitches with notes
    g.top = 0;
    let n = note("a", 67, 0.0, 240.0, 100);
    assert_eq!(move_notes(&[n.clone()], &n, 0.0, 1, &g, STEP, BAR, false)[0].p, 64);
    assert_eq!(move_notes(&[n.clone()], &n, 0.0, 9, &g, STEP, BAR, false)[0].p, 60, "clamped to the last row");
}

// EDT-ROLL-2
#[test]
fn roll_2_a_move_snaps_the_grabbed_note_to_the_grid_and_cmd_moves_freely() {
    let g = geom();
    let n = note("a", 60, 0.0, 240.0, 100);
    assert_eq!(move_notes(&[n.clone()], &n, 370.0, 0, &g, STEP, BAR, false)[0].t, 480.0);
    assert_eq!(move_notes(&[n.clone()], &n, 370.0, 0, &g, STEP, BAR, true)[0].t, 370.0);
}

// EDT-ROLL-2
#[test]
fn roll_2_writing_moved_notes_keeps_their_ids_and_clamps_values_into_range() {
    let mut ed = open();
    let c = clip(&mut ed);
    let ids = ed.write_notes(&c, &[note("", 60, 0.0, 480.0, 90)], &[], true).unwrap();
    let moved = Note { id: ids[0].clone(), p: 200, t: -50.0, d: 480.0, v: 90, ..note("", 0, 0.0, 0.0, 0) };
    ed.write_notes(&c, &[moved], &[], true).unwrap();
    let ns = notes_of(&ed, &c);
    assert_eq!(ns.len(), 1, "same note, not a copy");
    assert_eq!((ns[0].id.as_str(), ns[0].p, ns[0].t, ns[0].d, ns[0].v), (ids[0].as_str(), 127, 0.0, 480.0, 90));
}

// EDT-ROLL-2
#[test]
fn roll_2_a_note_a_collaborator_deleted_is_not_brought_back_by_a_stale_move() {
    let mut ed = open();
    let c = clip(&mut ed);
    let ids = ed.write_notes(&c, &[note("", 60, 0.0, 480.0, 90)], &[], true).unwrap();
    ed.write_notes(&c, &[], &ids, true).unwrap();
    let stale = note(&ids[0], 62, 0.0, 480.0, 90);
    ed.write_notes(&c, &[stale], &[], true).unwrap();
    assert!(notes_of(&ed, &c).is_empty());
}

// EDT-ROLL-3
#[test]
fn roll_3_resizing_the_end_back_past_the_start_never_makes_the_note_shorter_than_the_minimum() {
    let g = geom();
    let n = note("a", 60, 960.0, 960.0, 100);
    // Free (Cmd): one tick. The raw end is far left of the start.
    let free = resize_len(&[n.clone()], &n, 100.0, &g, STEP, BAR, true);
    assert_eq!(free[0].d, 1.0);
    // On the grid: one grid step, so it never vanishes or turns negative either.
    let grid = resize_len(&[n.clone()], &n, 100.0, &g, STEP, BAR, false);
    assert_eq!(grid[0].d, STEP);
    assert_eq!(resize_len(&[n.clone()], &n, 960.0, &g, STEP, BAR, true)[0].d, 1.0, "end exactly at the start");
}

// EDT-ROLL-3
#[test]
fn roll_3_resizing_the_end_snaps_it_to_the_grid_and_the_start_stays() {
    let g = geom();
    let n = note("a", 60, 960.0, 480.0, 100);
    let out = resize_len(&[n.clone()], &n, 1900.0, &g, STEP, BAR, false);
    assert_eq!((out[0].t, out[0].d), (960.0, 960.0), "end 1900 snaps to 1920");
}

// EDT-ROLL-3
#[test]
fn roll_3_resizing_several_notes_changes_each_by_the_same_amount_and_none_goes_under_the_minimum() {
    let g = geom();
    let (a, b) = (note("a", 60, 0.0, 960.0, 100), note("b", 62, 0.0, 480.0, 100));
    let out = resize_len(&[a.clone(), b.clone()], &a, 240.0, &g, STEP, BAR, false);
    assert_eq!(out[0].d, 240.0);
    assert_eq!(out[1].d, STEP, "the shorter note lost 720 but stops at the minimum, positive");
}

// EDT-ROLL-3
#[test]
fn roll_3_resizing_the_start_keeps_the_end_where_it_is() {
    let g = geom();
    let n = note("a", 60, 960.0, 960.0, 100);
    let out = resize_start(&[n.clone()], &n, 480.0, &g, STEP, BAR, false);
    assert_eq!((out[0].t, out[0].t + out[0].d), (480.0, 1920.0));
}

// EDT-ROLL-3
#[test]
fn roll_3_dragging_the_start_past_the_end_stops_one_step_before_the_end() {
    let g = geom();
    let n = note("a", 60, 960.0, 960.0, 100);
    let out = resize_start(&[n.clone()], &n, 5000.0, &g, STEP, BAR, false);
    assert_eq!(out[0].t + out[0].d, 1920.0, "the end did not move");
    assert_eq!(out[0].d, STEP);
    let free = resize_start(&[n.clone()], &n, 5000.0, &g, STEP, BAR, true);
    assert_eq!(free[0].d, 1.0);
    let left = resize_start(&[n.clone()], &n, -5000.0, &g, STEP, BAR, false);
    assert_eq!((left[0].t, left[0].t + left[0].d), (0.0, 1920.0), "never before the clip's start");
}

// EDT-ROLL-3
#[test]
fn roll_3_a_note_written_with_zero_negative_or_huge_length_is_made_valid() {
    let mut ed = open();
    let c = clip(&mut ed);
    let ids = ed.write_notes(&c, &[note("", 60, 0.0, 0.0, 100), note("", 62, 0.0, -300.0, 100), note("", 64, 0.0, 1e12, 100)], &[], true).unwrap();
    assert_eq!(ids.len(), 3, "none is lost");
    let ns = notes_of(&ed, &c);
    let by = |p| ns.iter().find(|n| n.p == p).unwrap().d;
    assert_eq!(by(60), 1.0);
    assert_eq!(by(62), 1.0);
    assert_eq!(by(64), 1024.0 * BAR, "at most 1,024 bars");
}

// EDT-ROLL-3
#[test]
fn roll_3_the_edges_resize_only_a_note_wide_enough_and_a_narrow_note_just_moves() {
    let g = geom();
    let wide = [note("w", 72, 0.0, 480.0, 100)]; // 120 px
    let y = g.y(72).unwrap() + 2.0;
    assert_eq!(g.hit_note(&wide, g.x(480.0) - 2.0, y), Some((0, Part::Len)));
    assert_eq!(g.hit_note(&wide, g.x(0.0) + 2.0, y), Some((0, Part::Start)));
    assert_eq!(g.hit_note(&wide, g.x(240.0), y), Some((0, Part::Move)));
    let narrow = [note("n", 72, 0.0, 40.0, 100)]; // 10 px
    assert_eq!(g.hit_note(&narrow, g.x(40.0) - 2.0, y), Some((0, Part::Move)));
}

// EDT-ROLL-4
#[test]
fn roll_4_up_and_down_move_a_semitone_and_shift_an_octave() {
    let n = note("a", 60, 0.0, 240.0, 100);
    assert_eq!(nudge(&[n.clone()], 0.0, 1, None)[0].p, 61);
    assert_eq!(nudge(&[n.clone()], 0.0, -1, None)[0].p, 59);
    assert_eq!(nudge(&[n.clone()], 0.0, 12, None)[0].p, 72);
    assert_eq!(nudge(&[n.clone()], 0.0, -12, None)[0].p, 48);
}

// EDT-ROLL-4
#[test]
fn roll_4_with_a_scale_up_and_down_step_to_the_next_pitch_in_key() {
    let s = c_major();
    let up = |p| nudge(&[note("a", p, 0.0, 240.0, 100)], 0.0, 1, Some(&s))[0].p;
    let down = |p| nudge(&[note("a", p, 0.0, 240.0, 100)], 0.0, -1, Some(&s))[0].p;
    assert_eq!(up(64), 65, "E to F");
    assert_eq!(up(65), 67, "F skips F# to G");
    assert_eq!(up(71), 72, "B to C");
    assert_eq!(down(60), 59);
    assert_eq!(down(67), 65, "G down skips F# to F");
    // An octave is an octave, in key or not.
    assert_eq!(nudge(&[note("a", 64, 0.0, 240.0, 100)], 0.0, 12, Some(&s))[0].p, 76);
}

// EDT-ROLL-4
#[test]
fn roll_4_at_the_top_and_bottom_of_the_keyboard_the_arrows_stop_at_the_ends() {
    let s = c_major();
    assert_eq!(nudge(&[note("a", 127, 0.0, 240.0, 100)], 0.0, 1, None)[0].p, 127);
    assert_eq!(nudge(&[note("a", 127, 0.0, 240.0, 100)], 0.0, 1, Some(&s))[0].p, 127);
    assert_eq!(nudge(&[note("a", 0, 0.0, 240.0, 100)], 0.0, -1, Some(&s))[0].p, 0);
    assert_eq!(nudge(&[note("a", 120, 0.0, 240.0, 100)], 0.0, 12, None)[0].p, 127, "an octave that does not fit goes as far as 127");
    // A note whose next in-key pitch would be off the top stays inside 0..127.
    let out = nudge(&[note("a", 125, 0.0, 240.0, 100)], 0.0, 1, Some(&(1, "major".into())))[0].p;
    assert!((0..=127).contains(&out));
}

// EDT-ROLL-4
#[test]
fn roll_4_left_and_right_nudge_never_pushes_a_note_before_the_clip_start() {
    let n = note("a", 60, 100.0, 240.0, 100);
    assert_eq!(nudge(&[n.clone()], -240.0, 0, None)[0].t, 0.0);
    assert_eq!(nudge(&[n.clone()], 240.0, 0, None)[0].t, 340.0);
}

// EDT-ROLL-4
#[test]
fn roll_4_snap_to_key_picks_the_nearest_pitch_in_the_scale_and_leaves_no_scale_alone() {
    let s = c_major();
    assert!(in_scale(Some(&s), 60) && !in_scale(Some(&s), 61));
    assert_eq!(snap_to_scale(Some(&s), 61), 60, "down on a tie");
    assert_eq!(snap_to_scale(Some(&s), 66), 65, "F# is between F and G: down");
    assert_eq!(snap_to_scale(None, 61), 61);
    assert_eq!(snap_to_scale(Some(&(0, "nonsense".into())), 61), 61, "an unknown mode is no scale");
    assert!(in_scale(Some(&(0, "nonsense".into())), 61));
}

// EDT-ROLL-5
#[test]
fn roll_5_a_velocity_drag_on_several_notes_moves_all_by_the_same_amount() {
    let (a, b, c) = (note("a", 60, 0.0, 240.0, 50), note("b", 62, 0.0, 240.0, 80), note("c", 64, 0.0, 240.0, 100));
    // Grab b and drag its stem up by 20 steps of velocity.
    let v = lane_of(&b, Lane::Velocity) + 20.0 / 126.0;
    let out = set_lane_value(&[a.clone(), b.clone(), c.clone()], &b, Lane::Velocity, v);
    assert_eq!((out[0].v, out[1].v, out[2].v), (70, 100, 120), "each +20: not flattened to one value");
}

// EDT-ROLL-5
#[test]
fn roll_5_a_velocity_drag_clamps_each_note_to_1_to_127_and_still_moves_the_others() {
    let (a, b) = (note("a", 60, 0.0, 240.0, 120), note("b", 62, 0.0, 240.0, 60));
    let up = set_lane_value(&[a.clone(), b.clone()], &a, Lane::Velocity, 1.0);
    assert_eq!((up[0].v, up[1].v), (127, 67), "the grabbed note stops at 127, the other still got the same step");
    let down = set_lane_value(&[a.clone(), b.clone()], &a, Lane::Velocity, 0.0);
    assert_eq!(down[0].v, 1);
    assert_eq!(down[1].v, 1, "60 - 119 is under 1: clamped, never 0 or negative");
    let over = set_lane_value(&[a.clone()], &a, Lane::Velocity, 5.0);
    assert_eq!(over[0].v, 127, "a drag far above the lane is still 127");
}

// EDT-ROLL-5
#[test]
fn roll_5_a_note_written_with_velocity_zero_or_over_127_is_clamped_into_1_to_127() {
    let mut ed = open();
    let c = clip(&mut ed);
    ed.write_notes(&c, &[note("", 60, 0.0, 240.0, 0), note("", 62, 0.0, 240.0, 999), note("", 64, 0.0, 240.0, -5)], &[], true).unwrap();
    let vs: Vec<i64> = notes_of(&ed, &c).iter().map(|n| n.v).collect();
    assert!(vs.iter().all(|v| (1..=127).contains(v)), "{vs:?}");
}

// EDT-ROLL-5
#[test]
fn roll_5_the_chance_lane_stores_a_hundred_percent_as_no_chance_and_clamps() {
    let a = note("a", 60, 0.0, 240.0, 100);
    assert_eq!(set_lane_value(&[a.clone()], &a, Lane::Chance, 1.0)[0].c, None);
    assert_eq!(set_lane_value(&[a.clone()], &a, Lane::Chance, 7.0)[0].c, None);
    assert_eq!(set_lane_value(&[a.clone()], &a, Lane::Chance, -3.0)[0].c, Some(0.0));
    assert_eq!(set_lane_value(&[a.clone()], &a, Lane::Chance, 0.456)[0].c, Some(0.46));
}

// EDT-ROLL-6
#[test]
fn roll_6_a_box_selects_the_notes_it_touches_even_a_little() {
    let g = geom();
    let ns = [note("in", 72, 480.0, 480.0, 100), note("edge", 72, 960.0, 480.0, 100), note("far", 72, 4000.0, 480.0, 100), note("low", 60, 480.0, 480.0, 100)];
    let y = g.y(72).unwrap();
    // The box covers ticks 900..1000 on C5's row: it touches "in" (ends at 960) and "edge" (starts at 960).
    let got = box_select(&ns, &g, (900.0, 1000.0), y + 1.0, y + 4.0);
    assert_eq!(got.into_iter().collect::<Vec<_>>(), vec!["edge".to_string(), "in".to_string()]);
}

// EDT-ROLL-6
#[test]
fn roll_6_a_box_that_only_meets_a_notes_edge_or_another_row_selects_nothing() {
    let g = geom();
    let ns = [note("a", 72, 480.0, 480.0, 100)];
    let y = g.y(72).unwrap();
    assert!(box_select(&ns, &g, (960.0, 2000.0), y, y + 5.0).is_empty(), "the box starts exactly where the note ends");
    assert!(box_select(&ns, &g, (0.0, 480.0), y, y + 5.0).is_empty(), "or ends where it starts");
    assert!(box_select(&ns, &g, (500.0, 900.0), y + g.row, y + 2.0 * g.row).is_empty(), "the row below");
}

// EDT-ROLL-6
#[test]
fn roll_6_a_box_dragged_backwards_or_up_selects_the_same_notes() {
    let g = geom();
    let ns = [note("a", 72, 480.0, 480.0, 100), note("b", 71, 480.0, 480.0, 100)];
    let (y0, y1) = (g.y(72).unwrap(), g.y(71).unwrap() + 5.0);
    assert_eq!(box_select(&ns, &g, (400.0, 1000.0), y0, y1), box_select(&ns, &g, (1000.0, 400.0), y1, y0));
    assert_eq!(box_select(&ns, &g, (400.0, 1000.0), y0, y1).len(), 2);
}

// EDT-ROLL-6
#[test]
fn roll_6_notes_on_a_row_folded_away_are_never_picked() {
    let mut g = geom();
    g.list = vec![72, 60];
    g.top = 0;
    let ns = [note("a", 72, 0.0, 480.0, 100), note("gone", 66, 0.0, 480.0, 100)];
    let got = box_select(&ns, &g, (0.0, 480.0), 0.0, 400.0);
    assert_eq!(got.into_iter().collect::<Vec<_>>(), vec!["a".to_string()]);
}

// EDT-ROLL-7
#[test]
fn roll_7_quantize_at_full_strength_puts_every_start_on_the_grid_and_keeps_lengths() {
    let ns = [note("a", 60, 250.0, 100.0, 90), note("b", 62, 1000.0, 333.0, 80), note("c", 64, 475.0, 1.0, 70)];
    let out = quantize(&ns, Quantize::to_grid(STEP), 0.0);
    assert_eq!((out[0].t, out[1].t, out[2].t), (240.0, 960.0, 480.0));
    assert_eq!((out[0].d, out[1].d, out[2].d), (100.0, 333.0, 1.0), "lengths kept");
    assert_eq!((out[0].v, out[1].v, out[0].id.as_str()), (90, 80, "a"));
}

// EDT-ROLL-7
#[test]
fn roll_7_quantize_at_zero_strength_changes_nothing_and_at_half_goes_halfway() {
    let ns = [note("a", 60, 250.0, 100.0, 90)];
    let none = quantize(&ns, Quantize { grid: STEP, strength: 0.0, swing: 0.0, ends: false }, 0.0);
    assert_eq!(none[0].t, 250.0);
    let half = quantize(&[note("a", 60, 300.0, 100.0, 90)], Quantize { grid: STEP, strength: 0.5, swing: 0.0, ends: false }, 0.0);
    assert_eq!(half[0].t, 270.0, "halfway from 300 to 240");
    let over = quantize(&ns, Quantize { grid: STEP, strength: 7.0, swing: 0.0, ends: false }, 0.0);
    assert_eq!(over[0].t, 240.0, "a strength over 100% is 100%");
}

// EDT-ROLL-7
#[test]
fn roll_7_swing_delays_every_second_step_by_up_to_a_third_of_a_step() {
    let ns = [note("on", 60, 0.0, 100.0, 90), note("off", 60, 240.0, 100.0, 90), note("on2", 60, 480.0, 100.0, 90), note("off2", 60, 720.0, 100.0, 90)];
    let full = quantize(&ns, Quantize { grid: STEP, strength: 1.0, swing: 1.0, ends: false }, 0.0);
    assert_eq!(full.iter().map(|n| n.t).collect::<Vec<_>>(), vec![0.0, 320.0, 480.0, 800.0], "odd steps +80 (a third of 240)");
    let none = quantize(&ns, Quantize { grid: STEP, strength: 1.0, swing: 0.0, ends: false }, 0.0);
    assert_eq!(none.iter().map(|n| n.t).collect::<Vec<_>>(), vec![0.0, 240.0, 480.0, 720.0]);
}

// EDT-ROLL-7
#[test]
fn roll_7_quantize_counts_from_the_clips_bar_line_and_never_goes_before_zero() {
    // The clip's first bar line is 100 ticks into its source: the grid is 100, 340, 580...
    let out = quantize(&[note("a", 60, 330.0, 50.0, 90)], Quantize::to_grid(STEP), 100.0);
    assert_eq!(out[0].t, 340.0);
    let early = quantize(&[note("a", 60, 3.0, 50.0, 90)], Quantize::to_grid(STEP), 200.0);
    assert!(early[0].t >= 0.0, "{}", early[0].t);
}

// EDT-ROLL-7
#[test]
fn roll_7_quantizing_the_ends_too_never_makes_a_note_zero_or_negative_long() {
    let out = quantize(&[note("a", 60, 250.0, 5.0, 90)], Quantize { grid: STEP, strength: 1.0, swing: 0.0, ends: true }, 0.0);
    assert!(out[0].d >= 1.0, "{}", out[0].d);
    assert_eq!(out[0].t, 240.0);
}

// EDT-ROLL-8
#[test]
fn roll_8_a_row_is_always_6_to_48_px_whatever_the_wheel_or_a_saved_file_says() {
    assert_eq!(clamp_row(1.0), ROW_MIN);
    assert_eq!(clamp_row(500.0), ROW_MAX);
    assert_eq!(clamp_row(10.4), 10.0);
    assert_eq!((ROW_MIN, ROW_MAX), (6.0, 48.0));
    assert_eq!(row_after(10.0, 400.0), 6.0);
    assert_eq!(row_after(47.0, -400.0), 48.0);
    assert_eq!(Prefs::parse(r#"{"row": 100, "rowScale": 2}"#).row, Prefs::default().row, "an out of range saved row falls back");
    assert_eq!(Prefs::parse(r#"{"row": 12, "rowScale": 2}"#).row, 12.0);
    assert_eq!(Prefs::parse(r#"{"row": 12}"#).row, 24.0, "a file from before rows doubled shows them twice as tall");
    assert_eq!(Prefs::parse(&Prefs { row: 30.0, ..Prefs::default() }.to_json()).row, 30.0, "a saved row reads back as it was");
    assert_eq!(Prefs::parse("not json").row, Prefs::default().row);
}

// EDT-ROLL-8
#[test]
fn roll_8_zooming_keeps_the_tick_under_the_pointer_still_at_any_pointer_position() {
    for (v0, ppt, off) in [(0.0, 0.1, 10.0f32), (1000.0, 0.25, 300.0), (5000.0, 0.01, 777.0)] {
        let x = KEYS + off;
        let at = v0 + off as f64 / ppt;
        for f in [ZOOM_NOTCH, 1.0 / ZOOM_NOTCH, 2.0] {
            let (n0, np) = zoom_at(v0, ppt, x, f);
            if n0 > 0.0 { assert!((n0 + off as f64 / np - at).abs() < 1e-6, "v0 {v0} ppt {ppt} factor {f}"); }
        }
    }
}

// EDT-ROLL-8
#[test]
fn roll_8_zoom_stops_at_its_limits_and_never_scrolls_before_tick_zero() {
    assert_eq!(zoom_at(0.0, MAX_PPT, KEYS, 100.0).1, MAX_PPT);
    assert_eq!(zoom_at(0.0, MIN_PPT, KEYS, 0.001).1, MIN_PPT);
    let (v0, _) = zoom_at(0.0, 0.1, KEYS + 400.0, 0.2);
    assert!(v0 >= 0.0, "zooming out near the start leaves the left edge at 0: {v0}");
}

// EDT-ROLL-8
#[test]
fn roll_8_the_pitch_under_the_pointer_is_read_from_the_row_at_any_row_height() {
    // Pitch at a y is read from the rows: pitch_at and y are inverse over every visible row.
    let g = geom();
    for p in [72i64, 70, 65, 60] {
        let y = g.y(p).unwrap();
        assert_eq!(g.pitch_at(y + 1.0), p);
        assert_eq!(g.pitch_at(y + g.row - 0.5), p);
    }
    let mut tall = g.clone();
    tall.row = 20.0;
    assert_eq!(tall.pitch_at(tall.y(65).unwrap() + 5.0), 65);
    assert_eq!(g.pitch_at(-100_000.0), 127, "above all the rows is the top pitch, not a panic");
    assert_eq!(g.pitch_at(100_000.0), 0, "below the rows is the lowest");
}

// EDT-ROLL-9
#[test]
fn roll_9_a_stroke_replaces_the_points_under_it_and_keeps_the_rest_in_order() {
    let pts = [(0.0, 0.1), (100.0, 0.2), (200.0, 0.3), (300.0, 0.4), (400.0, 0.5)];
    let out = merge_stroke(&pts, &[(150.0, 0.9), (250.0, 0.8)], false);
    assert_eq!(out, vec![(0.0, 0.1), (100.0, 0.2), (150.0, 0.9), (250.0, 0.8), (300.0, 0.4), (400.0, 0.5)]);
    assert_eq!(merge_stroke(&pts, &[], false), pts.to_vec(), "no stroke, no change");
    // A stroke drawn right to left is the same stroke.
    assert_eq!(merge_stroke(&pts, &[(250.0, 0.8), (150.0, 0.9)], false), out);
    // A point exactly at the stroke's end is under it.
    assert!(!merge_stroke(&pts, &[(100.0, 0.9), (200.0, 0.9)], false).contains(&(200.0, 0.3)));
}

// EDT-ROLL-9
#[test]
fn roll_9_a_lane_value_read_from_the_pointer_is_held_to_0_to_1() {
    let g = geom();
    assert_eq!(g.lane_value(0, g.lane_y(0) - 500.0), 1.0);
    assert_eq!(g.lane_value(0, g.lane_y(0) + 5000.0), 0.0);
    let mid = g.lane_value(0, g.lane_at(0, 0.5));
    assert!((mid - 0.5).abs() < 1e-3);
}

// EDT-ROLL-9
#[test]
fn roll_9_controller_points_written_to_a_clip_are_clamped_sorted_and_the_lane_can_be_taken_away() {
    let mut ed = open();
    let c = clip(&mut ed);
    assert!(ed.set_clip_cc(&c, "pb", Some(&[(480.0, 2.5), (0.0, -1.0), (240.0, 0.5), (-10.0, 0.7), (f64::NAN, 0.1)]), true));
    let cc = ed.song().clips.iter().find(|x| x.id == c).unwrap().cc.clone().unwrap();
    assert_eq!(cc["pb"], vec![(0.0, 0.0), (240.0, 0.5), (480.0, 1.0)], "clamped, sorted, bad points dropped");
    assert!(!ed.set_clip_cc(&c, "nonsense", Some(&[(0.0, 0.5)]), true), "an unknown lane is refused");
    assert!(!ed.set_clip_cc(&c, "120", Some(&[(0.0, 0.5)]), true), "120 and up are channel messages, not lanes");
    assert!(ed.set_clip_cc(&c, "pb", None, true));
    assert!(ed.song().clips.iter().find(|x| x.id == c).unwrap().cc.as_ref().map_or(true, |m| !m.contains_key("pb")));
}

// EDT-ROLL-9
#[test]
fn roll_9_the_bar_shows_one_lane_at_a_time_and_a_pick_replaces_it() {
    // Leo 2026-12-02, "one at a time picked at top".
    let v = Shown::Note(Lane::Velocity);
    let c = Shown::Note(Lane::Chance);
    let pb = Shown::parse("cc:pb").unwrap();
    assert_eq!(toggle_lane(&[v.clone()], c.clone()), vec![c.clone()], "a pick replaces the shown lane");
    assert_eq!(toggle_lane(&[c.clone()], pb.clone()), vec![pb.clone()]);
    assert_eq!(toggle_lane(&[v.clone()], v.clone()), vec![v.clone()], "pressing the shown one keeps it");
    assert!(Shown::parse("cc:300").is_none() && Shown::parse("cc:120").is_none() && Shown::parse("junk").is_none());
    assert_eq!(place_lane(&[v.clone()], pb.clone(), 0), vec![pb.clone()], "the lane menu swaps the one lane");
}

// EDT-ROLL-3
#[test]
fn roll_3_a_played_note_is_never_zero_long_and_a_note_still_held_ends_at_the_take_end() {
    let evs = vec![(100.0, vec![0x90, 60, 100]), (100.0, vec![0x80, 60, 0]), (200.0, vec![0x90, 62, 90]), (900.0, vec![0x90, 64, 80]), (350.0, vec![0x80, 70, 0])];
    let t = to_take(&evs, 1000.0);
    let d = |p: i64| t.notes.iter().find(|n| n.p == p).map(|n| n.d);
    assert_eq!(d(60), Some(1.0), "on and off on the same tick: one tick");
    assert_eq!(d(62), Some(800.0), "held to the end");
    assert_eq!(d(64), Some(100.0));
    assert_eq!(d(70), None, "a note off with no note on is left out");
    assert!(t.notes.iter().all(|n| n.d >= 1.0 && (0..=127).contains(&n.p) && (1..=127).contains(&n.v) || n.v == 0));
}

// EDT-ROLL-1
#[test]
fn roll_1_fold_shows_only_the_pitches_with_notes_or_the_scale_and_an_empty_clip_shows_all() {
    let ns = [note("a", 72, 0.0, 240.0, 100), note("b", 60, 0.0, 240.0, 100), note("c", 60, 480.0, 240.0, 100)];
    assert_eq!(rows_list(Fold::Notes, &ns, None), vec![72, 60]);
    assert_eq!(rows_list(Fold::Notes, &[], None).len(), 128, "nothing to fold to");
    let s = c_major();
    let rows = rows_list(Fold::Scale, &ns, Some(&s));
    assert!(rows.iter().all(|p| in_scale(Some(&s), *p as i64)));
    assert_eq!(rows[0], 127 - 0, "G at 127 is in C major");
    assert_eq!(rows_list(Fold::Scale, &ns, None).len(), 128, "no scale, no fold");
}
