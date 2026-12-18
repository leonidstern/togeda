//! Session View's fader drags cut short (#936): when the window goes behind or the release never comes, the value
//! stays where the pointer left it; only Esc puts it back.
use gpui::{point, prelude::*, px, Modifiers, MouseButton, TestAppContext, VisualTestContext};

/// The Night Drive fixture in a Session View test window, its first track's volume box under the pointer and dragged
/// 40 pt down (not let go). Returns the doc and the volume before the drag.
fn dragged(cx: &mut TestAppContext) -> (gpui::Entity<crate::panels::Doc>, &mut VisualTestContext, f64, tempfile::TempDir) {
    use crate::session_view::SessionView;
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let mix = cx.new(|_| crate::mixer::Mix::new());
    let (d2, m2) = (doc.clone(), mix.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| SessionView::new(d2, m2, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(1000.))); // ds-ok: a test's own layout
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let (name, before) = doc.read_with(cx, |d, _| (d.song.tracks[0].name.clone(), d.song.tracks[0].volume_db));
    let spots = view.read_with(cx, |v, cx| v.a11y_spots(cx));
    let (spot, _) = spots.iter().find(|(s, _)| s.label == format!("{name} volume")).expect("the first track's volume box");
    let (x, y) = (spot.r.0 + spot.r.2 / 2.0, spot.r.1 + spot.r.3 / 2.0);
    cx.simulate_mouse_down(point(px(x), px(y)), MouseButton::Left, Modifiers::default());
    for dy in [10.0, 20.0, 40.0] { cx.simulate_mouse_move(point(px(x), px(y + dy)), Some(MouseButton::Left), Modifiers::default()); }
    cx.run_until_parked();
    (doc, cx, before, dir)
}

fn volume(doc: &gpui::Entity<crate::panels::Doc>, cx: &mut VisualTestContext) -> f64 { doc.read_with(cx, |d, _| d.song.tracks[0].volume_db) }

/// The window going behind mid-drag (a plug-in's window taking the keyboard) keeps the dragged volume.
#[gpui::test]
fn a_fader_drag_cut_short_by_the_window_going_behind_keeps_its_value(cx: &mut TestAppContext) {
    let (doc, cx, before, _dir) = dragged(cx);
    assert!(cx.update(|window, cx| crate::drags::let_go(window, cx)), "a drag ran");
    cx.run_until_parked();
    assert!(volume(&doc, cx) < before - 1.0, "the volume stays where the drag left it: {} from {before}", volume(&doc, cx));
}

/// A release that never came (the next press arrives first) keeps the dragged volume too.
#[gpui::test]
fn a_fader_drag_whose_release_never_came_keeps_its_value(cx: &mut TestAppContext) {
    let (doc, cx, before, _dir) = dragged(cx);
    cx.simulate_mouse_down(point(px(5.0), px(5.0)), MouseButton::Left, Modifiers::default()); // ds-ok: a press away from the strips
    cx.simulate_mouse_up(point(px(5.0), px(5.0)), MouseButton::Left, Modifiers::default()); // ds-ok: a press away from the strips
    cx.run_until_parked();
    assert!(volume(&doc, cx) < before - 1.0, "the volume stays where the drag left it: {} from {before}", volume(&doc, cx));
}

/// Esc still puts the volume back.
#[gpui::test]
fn esc_mid_drag_puts_the_volume_back(cx: &mut TestAppContext) {
    let (doc, cx, before, _dir) = dragged(cx);
    assert!(cx.update(|window, cx| crate::drags::cancel(window, cx)), "a drag ran");
    cx.run_until_parked();
    assert_eq!(volume(&doc, cx), before, "Esc leaves the old volume");
}
