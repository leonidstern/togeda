//! A drag held at or past the timeline's right edge scrolls the view along (Live's edge auto-scroll), on the fixture's
//! real project in GPUI's test window: the loop brace's end, the whole brace and selected time, faster the further
//! out the pointer is, the same distance a second at 60 or 120 frames a second.
use super::click_tests::open;
use super::*;
use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, VisualTestContext};
use std::time::Duration;

fn press(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: point(px(x), px(y)), modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
    cx.run_until_parked();
}
fn drag_to(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_event(MouseMoveEvent { position: point(px(x), px(y)), pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() });
    cx.run_until_parked();
}
fn let_go(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: point(px(x), px(y)), modifiers: Modifiers::default(), click_count: 1 });
    cx.run_until_parked();
}
/// `n` frames `ms` apart.
fn frames(cx: &mut VisualTestContext, n: usize, ms: u64) {
    for _ in 0..n {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.update(|window, cx| { window.simulate_next_frame(cx); });
        cx.run_until_parked();
    }
}
/// The window x of `beat` on the timeline now, and the play strip's y (the loop brace's band).
fn at_beat(t: &Entity<Timeline>, cx: &mut VisualTestContext, beat: f64) -> (f32, f32) {
    t.read_with(cx, |t, _| {
        let (ox, oy, _, _) = t.area.get();
        (ox + t.view.lanes_x() + ((beat - t.view.x_beats) * t.view.ppb) as f32, oy + RULER_H - 2.0)
    })
}
/// The timeline's right edge in window px.
fn right(t: &Entity<Timeline>, cx: &mut VisualTestContext) -> f32 { t.read_with(cx, |t, _| { let (ox, _, w, _) = t.area.get(); ox + w }) }
fn xb(t: &Entity<Timeline>, cx: &mut VisualTestContext) -> f64 { t.read_with(cx, |t, _| t.view.x_beats) }
fn set_loop(t: &Entity<Timeline>, cx: &mut VisualTestContext, s: f64, e: f64) {
    t.update(cx, |t, cx| { t.view.x_beats = 0.0; t.set_loop(crate::looping::Loop { on: true, s, e }, false, cx); });
    cx.run_until_parked();
}

#[gpui::test]
fn the_loop_end_dragged_past_the_edge_scrolls_and_follows(cx: &mut gpui::TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    set_loop(&t, cx, 4.0, 8.0);
    let (x, y) = at_beat(&t, cx, 8.0);
    press(cx, x - 1.0, y);
    assert!(t.read_with(cx, |t, _| t.loop_drag.as_ref().is_some_and(|d| matches!(d.grab, crate::looping::Grab::End { .. }))), "the press took the brace's end");
    let r = right(&t, cx);
    drag_to(cx, x + 40.0, y); // a real move first, as a hand makes
    drag_to(cx, r + 40.0, y); // then past the edge, off the timeline: only the window hears it
    assert_eq!(xb(&t, cx), 0.0, "nothing scrolls until a frame comes");
    frames(cx, 60, 16);
    let after = xb(&t, cx);
    assert!(after > 0.0, "a second at the edge scrolled the view ({after} beats)");
    let (e, ppb, lx, aw) = t.read_with(cx, |t, _| (t.looped.e, t.view.ppb, t.view.lanes_x(), t.area.get().2));
    let shown_end = after + ((aw - lx) as f64 / ppb);
    assert!(e > 8.0 && e >= shown_end - 2.0 * 4.0, "the loop's end follows the pointer out with the view: end {e}, view ends at {shown_end}");
    let_go(cx, r + 40.0, y);
    frames(cx, 5, 16);
    assert_eq!(xb(&t, cx), after, "letting go stops the scroll");
    assert!(t.read_with(cx, |t, _| t.loop_drag.is_none() && t.looped.s == 4.0), "the start stayed and the drag ended");
}

#[gpui::test]
fn the_scroll_is_faster_further_out_and_the_same_at_120_hz(cx: &mut gpui::TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    // How far a second at the edge goes with the pointer `out` px past it, in frames `ms` apart.
    let run = |out: f32, n: usize, ms: u64, cx: &mut VisualTestContext| -> f64 {
        set_loop(&t, cx, 4.0, 8.0);
        let (x, y) = at_beat(&t, cx, 8.0);
        press(cx, x - 1.0, y);
        let r = right(&t, cx);
        drag_to(cx, x + 40.0, y);
        drag_to(cx, r + out, y);
        frames(cx, 1, ms); // the first frame starts the clock
        let from = xb(&t, cx);
        frames(cx, n, ms);
        let went = (xb(&t, cx) - from) * t.read_with(cx, |t, _| t.view.ppb);
        let_go(cx, r + out, y);
        went
    };
    let near = run(10.0, 60, 16, cx);
    let far = run(50.0, 60, 16, cx);
    assert!(far > near * 1.5, "further out is faster: {near} px then {far} px");
    let at60 = run(30.0, 60, 16, cx);
    let at120 = run(30.0, 120, 8, cx);
    assert!((at60 - at120).abs() <= at60 * 0.02, "the same distance in the same time at 60 and 120 Hz: {at60} px and {at120} px");
}

#[gpui::test]
fn the_whole_brace_and_selected_time_scroll_too(cx: &mut gpui::TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    set_loop(&t, cx, 4.0, 8.0);
    let (x, y) = at_beat(&t, cx, 6.0);
    press(cx, x, y);
    assert!(t.read_with(cx, |t, _| t.loop_drag.as_ref().is_some_and(|d| matches!(d.grab, crate::looping::Grab::Move { .. }))), "the press took the brace");
    let r = right(&t, cx);
    drag_to(cx, x + 40.0, y);
    drag_to(cx, r + 30.0, y);
    frames(cx, 60, 16);
    let (s, e) = t.read_with(cx, |t, _| (t.looped.s, t.looped.e));
    assert!(s > 4.0 && (e - s - 4.0).abs() < 1e-9, "the brace moved on with the view, its length kept: {s}..{e}");
    let_go(cx, r + 30.0, y);

    // Selected time drawn on a track's lane and held past the edge.
    t.update(cx, |t, cx| { t.view.x_beats = 0.0; cx.notify(); });
    cx.run_until_parked();
    let (x, y) = t.read_with(cx, |t, _| { let (ox, oy, _, _) = t.area.get(); (ox + t.view.lanes_x() + 200.0, oy + t.row_top(0) + 30.0) });
    press(cx, x, y);
    drag_to(cx, x + 40.0, y);
    drag_to(cx, r + 30.0, y);
    frames(cx, 60, 16);
    let after = xb(&t, cx);
    let end = t.read_with(cx, |t, cx| t.range(cx).map(|r| r.e / project::PPQ));
    assert!(after > 0.0 && end.is_some_and(|e| e > after), "the view scrolled and the selected time runs on with it: view {after}, end {end:?}");
    let_go(cx, r + 30.0, y);
}

#[gpui::test]
fn a_drag_held_inside_scrolls_nothing(cx: &mut gpui::TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    set_loop(&t, cx, 4.0, 8.0);
    let (x, y) = at_beat(&t, cx, 8.0);
    press(cx, x - 1.0, y);
    drag_to(cx, x + 60.0, y);
    frames(cx, 30, 16);
    assert_eq!(xb(&t, cx), 0.0, "away from the edges the view stays");
    let_go(cx, x + 60.0, y);
}
