//! Spec tests for LOOP (loop and moving around), docs/specs/editor.md.
//! Not testable here (crates/app): LOOP-6 (the loop is kept in the person's project prefs, `timeline_loop.rs`, never in
//! the doc: nothing in these types touches a project), the pointer side of LOOP-7 (wheel notch, Z/X keys) and the
//! timer side of LOOP-8.
use editor_core::looping::{drag, grab, Grab, Loop};
use editor_core::nav::{bar_step, centered, fit, page_follow, zoom_at, History, Zoom, ZOOM_KEY};
use editor_core::ruler::{marks, Tick, BEAT_LABEL_PPB, SIXTEENTH_PPB, TIME_LABEL_PPB};

const BAR: f64 = 4.0; // beats

fn labels(ppb: f64, left: f64, right: f64) -> Vec<String> {
    marks(left, right, ppb, 120.0, 4.0).into_iter().filter_map(|m| m.label).collect()
}

// EDT-LOOP-1
#[test]
fn loop_1_l_with_no_loop_makes_four_bars_from_the_playheads_bar_and_turns_it_on() {
    let l = Loop::default().toggle(9.5, BAR);
    assert_eq!(l, Loop { on: true, s: 8.0, e: 24.0 });
    assert!(l.heard());
}

// EDT-LOOP-1
#[test]
fn loop_1_a_playhead_exactly_on_a_bar_line_starts_the_loop_on_that_bar() {
    let l = Loop::default().toggle(12.0, BAR);
    assert_eq!((l.s, l.e), (12.0, 28.0));
    assert_eq!(Loop::default().toggle(0.0, BAR).s, 0.0);
}

// EDT-LOOP-2
#[test]
fn loop_2_l_with_a_loop_set_turns_it_on_and_off_without_changing_it() {
    let set = Loop { on: true, s: 8.0, e: 20.0 };
    let off = set.toggle(100.0, BAR);
    assert_eq!(off, Loop { on: false, s: 8.0, e: 20.0 });
    assert!(!off.heard());
    assert_eq!(off.toggle(0.0, BAR), set, "back on, same place wherever the playhead is");
}

// EDT-LOOP-3
#[test]
fn loop_3_l_with_time_selected_loops_exactly_that_time() {
    let l = Loop { on: false, s: 8.0, e: 16.0 }.selection(2.0, 3.5);
    assert_eq!(l, Loop { on: true, s: 2.0, e: 3.5 });
}

// EDT-LOOP-3
#[test]
fn loop_3_l_again_on_the_same_loop_turns_it_off_and_a_different_time_moves_it() {
    let l = Loop { on: true, s: 2.0, e: 3.5 };
    assert_eq!(l.selection(2.0, 3.5), Loop { on: false, s: 2.0, e: 3.5 });
    assert_eq!(l.selection(4.0, 6.0), Loop { on: true, s: 4.0, e: 6.0 });
    let off = Loop { on: false, s: 2.0, e: 3.5 };
    assert!(off.selection(2.0, 3.5).on, "an off loop on that time turns on");
}

// EDT-LOOP-4
#[test]
fn loop_4_i_sets_the_start_and_keeps_the_end_when_it_is_still_after() {
    let l = Loop { on: true, s: 8.0, e: 16.0 };
    assert_eq!(l.edge(true, 12.0, BAR), Some(Loop { on: true, s: 12.0, e: 16.0 }));
}

// EDT-LOOP-4
#[test]
fn loop_4_i_past_the_end_keeps_the_loops_length() {
    let l = Loop { on: true, s: 8.0, e: 16.0 };
    assert_eq!(l.edge(true, 20.0, BAR), Some(Loop { on: true, s: 20.0, e: 28.0 }));
}

// EDT-LOOP-4
#[test]
fn loop_4_o_sets_the_end_and_keeps_the_start_when_it_is_still_before() {
    let l = Loop { on: true, s: 8.0, e: 16.0 };
    assert_eq!(l.edge(false, 12.0, BAR), Some(Loop { on: true, s: 8.0, e: 12.0 }));
}

// EDT-LOOP-4
#[test]
fn loop_4_o_before_the_start_keeps_the_length_and_never_goes_below_zero() {
    let l = Loop { on: true, s: 8.0, e: 16.0 };
    assert_eq!(l.edge(false, 6.0, BAR), Some(Loop { on: true, s: 0.0, e: 6.0 }), "8 beats would start at -2: clamped");
    assert_eq!(l.edge(false, 30.0, BAR).map(|l| (l.s, l.e)), Some((8.0, 30.0)));
}

// EDT-LOOP-4
#[test]
fn loop_4_an_end_at_the_very_start_is_refused() {
    assert_eq!(Loop::default().edge(false, 0.0, BAR), None);
    assert_eq!(Loop { on: true, s: 4.0, e: 8.0 }.edge(false, 0.0, BAR), None);
}

// EDT-LOOP-4
#[test]
fn loop_4_with_no_loop_yet_i_makes_four_bars_and_o_makes_four_bars_before_it() {
    assert_eq!(Loop::default().edge(true, 2.0, BAR).map(|l| (l.s, l.e)), Some((2.0, 18.0)));
    assert_eq!(Loop::default().edge(false, 20.0, BAR).map(|l| (l.s, l.e)), Some((4.0, 20.0)));
}

// EDT-LOOP-5
#[test]
fn loop_5_the_brace_says_whole_bars_as_n_bars_and_one_bar_in_singular() {
    assert_eq!(Loop { on: true, s: 8.0, e: 24.0 }.label(BAR), "4 bars");
    assert_eq!(Loop { on: true, s: 4.0, e: 8.0 }.label(BAR), "1 bar");
    assert_eq!(Loop { on: true, s: 0.0, e: 8.0 }.label(BAR), "2 bars");
}

// EDT-LOOP-5
#[test]
fn loop_5_anything_else_is_bars_beats_sixteenths() {
    assert_eq!(Loop { on: true, s: 2.0, e: 3.5 }.label(BAR), "0.1.2");
    assert_eq!(Loop { on: true, s: 0.0, e: 10.25 }.label(BAR), "2.2.1");
    assert_eq!(Loop { on: true, s: 1.0, e: 5.0 }.label(BAR), "1.0.0", "a bar long but off the bar lines");
}

// EDT-LOOP-6
#[test]
fn loop_6_a_loop_is_kept_as_the_persons_own_json_and_reads_back() {
    let l = Loop { on: true, s: 1.0, e: 2.5 };
    assert_eq!(Loop::from_json(&l.to_json()), Some(l));
    assert_eq!(Loop::from_json(&serde_json::json!({"on": true, "s": 3.0, "e": 1.0})), None, "an end before the start is not a loop");
}

// EDT-LOOP-1
#[test]
fn loop_1_the_play_strip_grabs_an_end_moves_or_draws_a_new_loop() {
    let l = Loop { on: false, s: 4.0, e: 8.0 };
    let x_of = |b: f64| (b * 10.0) as f32;
    assert_eq!(grab(l, 41.0, 4.1, 4.0, x_of), Grab::End { other: 8.0 });
    assert_eq!(grab(l, 60.0, 6.0, 6.0, x_of), Grab::Move { at: 2.0 });
    assert_eq!(grab(l, 200.0, 20.0, 20.0, x_of), Grab::New { from: 20.0 });
    let snap = |b: f64| b.round();
    assert_eq!(drag(l, Grab::Move { at: 2.0 }, 9.0, snap), Some(Loop { on: true, s: 7.0, e: 11.0 }), "keeps its length");
    assert_eq!(drag(l, Grab::Move { at: 2.0 }, 0.0, snap).map(|l| l.s), Some(0.0), "never before the start");
}

// EDT-LOOP-7
#[test]
fn loop_7_zoom_keeps_the_beat_under_the_pointer_where_it_was_on_screen() {
    let z = Zoom { x_beats: 10.0, ppb: 20.0 };
    let anchor = 14.0;
    let px = (anchor - z.x_beats) * z.ppb;
    let n = zoom_at(z, anchor, 1.28, 1.0, 1000.0);
    assert!(((anchor - n.x_beats) * n.ppb - px).abs() < 1e-9, "{n:?}");
    assert!((n.ppb - 25.6).abs() < 1e-9);
    let out = zoom_at(z, anchor, 1.0 / ZOOM_KEY, 1.0, 1000.0);
    assert!(((anchor - out.x_beats) * out.ppb - px).abs() < 1e-9);
}

// EDT-LOOP-7
#[test]
fn loop_7_zoom_stops_at_the_limits_and_the_view_never_starts_before_the_project() {
    let z = Zoom { x_beats: 0.0, ppb: 20.0 };
    assert_eq!(zoom_at(z, 5.0, 100.0, 1.0, 50.0).ppb, 50.0);
    assert_eq!(zoom_at(z, 5.0, 0.001, 2.0, 50.0).ppb, 2.0);
    assert!(zoom_at(Zoom { x_beats: 1.0, ppb: 20.0 }, 1.0, 0.1, 0.5, 50.0).x_beats >= 0.0);
}

// EDT-LOOP-7
#[test]
fn loop_7_zoom_to_selection_fills_the_width_and_back_returns_through_a_stack() {
    let start = Zoom { x_beats: 0.0, ppb: 10.0 };
    let sel = fit(16.0, 32.0, 800.0, 1.0, 1000.0);
    assert!(sel.ppb > 40.0 && sel.ppb < 50.0, "16 beats and a little room across 800 px: {sel:?}");
    assert!(sel.x_beats < 16.0 && sel.x_beats > 15.0, "a little room before the start");
    let mut h = History::default();
    h.note(start);
    h.note(sel);
    assert_eq!(h.back(), Some(sel), "newest first");
    assert_eq!(h.back(), Some(start));
    assert_eq!(h.back(), None);
    assert!(h.is_empty());
}

// EDT-LOOP-7
#[test]
fn loop_7_the_zoom_stack_keeps_twenty_and_skips_a_repeat() {
    let mut h = History::default();
    h.note(Zoom { x_beats: 0.0, ppb: 1.0 });
    h.note(Zoom { x_beats: 0.0, ppb: 1.0 });
    assert_eq!(h.back().is_some() as u8 + h.back().is_some() as u8, 1, "the same zoom twice is one entry");
    for i in 0..30 { h.note(Zoom { x_beats: 0.0, ppb: 2.0 + i as f64 }); }
    let mut n = 0;
    while h.back().is_some() { n += 1; }
    assert_eq!(n, 20);
}

// EDT-LOOP-8
#[test]
fn loop_8_following_playback_pages_the_view_when_the_playhead_leaves_it() {
    assert_eq!(page_follow(0.0, 32.0, 10.0), None, "in view: no move");
    let to = page_follow(0.0, 32.0, 40.0).unwrap();
    assert!(to <= 40.0 && to > 30.0, "the playhead sits near the left edge again: {to}");
    assert!(page_follow(20.0, 32.0, 5.0).is_some(), "a playhead behind the view comes back too");
}

// EDT-LOOP-8
#[test]
fn loop_8_center_playhead_puts_it_in_the_middle_and_never_before_zero() {
    assert_eq!(centered(32.0, 40.0), 24.0);
    assert_eq!(centered(32.0, 5.0), 0.0);
}

// EDT-LOOP-8
#[test]
fn loop_8_back_and_forward_one_bar_step_between_bar_lines() {
    assert_eq!(bar_step(None, 9.5, true, BAR), 12.0);
    assert_eq!(bar_step(None, 9.5, false, BAR), 8.0);
    assert_eq!(bar_step(None, 8.0, false, BAR), 4.0, "from a bar line a whole bar back");
    assert_eq!(bar_step(None, 0.0, false, BAR), 0.0);
}

// EDT-LOOP-9
#[test]
fn loop_9_zoomed_out_the_ruler_numbers_bars_only() {
    let m = marks(0.0, 400.0, 2.0, 120.0, 4.0);
    assert!(m.iter().all(|m| m.tick == Tick::Bar));
    assert_eq!(labels(2.0, 0.0, 400.0)[0], "1");
}

// EDT-LOOP-9
#[test]
fn loop_9_zoomed_in_it_numbers_beats_as_bar_dot_beat() {
    let l = labels(BEAT_LABEL_PPB + 10.0, 0.0, 8.0);
    assert_eq!(&l[..4], ["1", "1.2", "1.3", "1.4"]);
}

// EDT-LOOP-9
#[test]
fn loop_9_sixteenth_ticks_come_in_past_the_sixteenth_zoom() {
    let m = marks(0.0, 4.0, SIXTEENTH_PPB + 4.0, 120.0, 4.0);
    assert_eq!(m.iter().filter(|m| m.tick == Tick::Sixteenth).count(), 12, "three between each of four beats");
    assert!(marks(0.0, 4.0, SIXTEENTH_PPB - 10.0, 120.0, 4.0).iter().all(|m| m.tick != Tick::Sixteenth));
}

// EDT-LOOP-9
#[test]
fn loop_9_deeper_still_the_labels_are_minutes_seconds_and_milliseconds() {
    let l = labels(TIME_LABEL_PPB + 40.0, 0.0, 4.0);
    assert_eq!(l[0], "1 0:00:000");
    assert_eq!(l[1], "0:00:500", "beat 2 at 120 BPM is half a second in");
}
