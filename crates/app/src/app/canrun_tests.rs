//! Commands that can't run now (editor_core::canrun), on the fixture's real project in GPUI's test window: a drag
//! keeps Undo from running until it ends or Esc cancels it, and the menu bar greys what has nothing to act on.
use super::click_tests::open;
use super::*;
use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, VisualTestContext};

/// Presses an empty lane of the first track far past the project's end and moves: selected time is being drawn.
fn start_range_drag(t: &Entity<Timeline>, cx: &mut VisualTestContext) -> (f32, f32) {
    t.update(cx, |t, cx| { t.view.x_beats = 4000.0; cx.notify(); });
    cx.run_until_parked();
    let (x, y) = t.read_with(cx, |t, _| { let (ox, oy, w, _) = t.area.get(); (ox + w - 120.0, oy + t.row_top(0) + 30.0) });
    let position = point(px(x), px(y));
    cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
    cx.simulate_event(MouseMoveEvent { position: point(px(x + 60.0), px(y)), pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() });
    cx.run_until_parked();
    (x + 60.0, y)
}

#[gpui::test]
fn undo_waits_for_a_drag_and_esc_cancels_it(cx: &mut gpui::TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let id = t.read_with(cx, |t, _| t.data.project.tracks[0].id.clone());
    cx.update(|_, cx| crate::mixer::write_volume(&doc, &id, -6.0, cx));
    cx.run_until_parked();
    let vol = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks.iter().find(|x| x.id == id).map(|x| x.volume_db));
    start_range_drag(&t, cx);
    assert!(cx.update(|_, cx| t.read(cx).dragging(cx) && crate::drags::active(cx)), "the press and move began a drag");

    cx.simulate_keystrokes("cmd-z");
    assert_eq!(vol(cx), Some(-6.0), "Cmd+Z waits: the drag is in its middle");
    cx.update(|window, cx| window.dispatch_action(Box::new(commands::Undo), cx)); // the menu bar's Undo waits too
    cx.run_until_parked();
    assert_eq!(vol(cx), Some(-6.0), "Edit › Undo waits too");

    cx.simulate_keystrokes("escape");
    assert!(!cx.update(|_, cx| crate::drags::active(cx)), "Esc cancels the drag");
    assert!(t.read_with(cx, |t, cx| t.range(cx).is_none()), "and the time it was drawing goes");
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(vol(cx), Some(0.0), "after it, Cmd+Z undoes the volume");
}

#[gpui::test]
fn a_released_drag_lets_the_keys_run_again(cx: &mut gpui::TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let id = t.read_with(cx, |t, _| t.data.project.tracks[0].id.clone());
    cx.update(|_, cx| crate::mixer::write_volume(&doc, &id, -3.0, cx));
    cx.run_until_parked();
    let (x, y) = start_range_drag(&t, cx);
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: point(px(x), px(y)), modifiers: Modifiers::default(), click_count: 1 });
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| crate::drags::active(cx)));
    assert!(t.read_with(cx, |t, cx| t.range(cx).is_some()), "the drag kept its selected time");
    cx.simulate_keystrokes("cmd-z");
    let vol = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|x| x.id == id).map(|x| x.volume_db));
    assert_eq!(vol, Some(0.0));
}

#[gpui::test]
fn the_menu_bar_greys_what_has_nothing_to_act_on(cx: &mut gpui::TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    let bar = |t: &Entity<Timeline>, cx: &mut VisualTestContext| {
        let off = cx.update(|_, cx| t.read(cx).menu_disabled(cx));
        commands::menus_for(&commands::MenuState { disabled: off, ..Default::default() })
    };
    let grey = |bar: &[gpui::Menu], menu: &str, name: &str| fn_grey(bar, menu, name);
    let b = bar(&t, cx);
    assert_eq!(grey(&b, "Edit", "Paste"), Some(true), "nothing copied");
    assert_eq!(grey(&b, "Edit", "Cut"), Some(true), "no clip and no time selected");
    assert_eq!(grey(&b, "Track", "Ungroup Tracks"), Some(true), "no group track selected");
    assert_eq!(grey(&b, "Transport", "Play or Stop"), Some(false), "play always runs");

    // Selected time lights Cut and Time ▸ (Delete and Close Gap) and the key then runs.
    let (x, y) = start_range_drag(&t, cx);
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: point(px(x), px(y)), modifiers: Modifiers::default(), click_count: 1 });
    cx.run_until_parked();
    let b = bar(&t, cx);
    assert_eq!(grey(&b, "Edit", "Cut"), Some(false));
    assert_eq!(grey(&b, "Edit", "Delete and Close Gap"), Some(false));
    assert_eq!(grey(&b, "Edit", "Paste"), Some(true), "still nothing copied");
    // While a drag runs, the timeline's checks grey nothing themselves: the drag stops the command when it is sent.
    start_range_drag(&t, cx);
    assert!(!cx.update(|_, cx| editor_core::canrun::can_run("Play or Stop", &{ let mut n = t.read(cx).can_now(cx); n.dragging = crate::drags::active(cx); n })));
}

/// Whether the bar's `menu` › `name` (in a submenu too) is greyed; None when it isn't there.
fn fn_grey(bar: &[gpui::Menu], menu: &str, name: &str) -> Option<bool> {
    fn find(items: &[gpui::MenuItem], name: &str) -> Option<bool> {
        items.iter().find_map(|i| match i {
            gpui::MenuItem::Action { name: n, disabled, .. } if n.as_ref() == name => Some(*disabled),
            gpui::MenuItem::Submenu(m) => find(&m.items, name),
            _ => None,
        })
    }
    find(&bar.iter().find(|m| m.name == menu)?.items, name)
}

#[test]
fn every_name_the_rules_check_is_a_command_of_the_table() {
    for n in editor_core::canrun::names() {
        assert!(commands::COMMANDS.iter().any(|c| c.name == n), "canrun names “{n}”, which no command of the table is called");
    }
}
