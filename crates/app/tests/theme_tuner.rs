//! The Theme tuner the way Leo uses it (Leo 2026-12-04, "how i can quickly test new options for themes and track
//! colors, contrasts?"; in Togeda Settings › Theme since Leo 2026-12-08, "add this to theme in settings"): a seed
//! dragged up or down, the custom theme written, and the theme in use redrawn from it, with no build and no Node. Its
//! own test binary: it puts the custom theme in use, which is global.
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
use gpui_timeline::kit::{theme, theme_live};
use gpui_timeline::lab::Lab;
use gpui_timeline::panels::app_settings::{AppSettings, System, Tab};
use std::rc::Rc;

fn page_l(file: &std::path::Path) -> f64 {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    v["page"].as_f64().unwrap()
}

/// Holds the Page L value (seed 2) and moves it down 60 px (Paper's page is near the top).
fn drag_page_down(cx: &mut VisualTestContext) {
    let b = cx.debug_bounds("tune-seed-2").expect("the Page L value is drawn");
    let at = b.center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(at.x, at.y + px(30.)), Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_move(point(at.x, at.y + px(60.)), Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(point(at.x, at.y + px(60.)), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn dragging_a_seed_writes_the_custom_theme_and_the_app_follows(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("custom.json");
    // SAFETY: this binary's only test; nothing else reads the environment meanwhile.
    unsafe { std::env::set_var("TOGEDA_LIVE_THEME", &file) };
    cx.update(|cx| { gpui_timeline::kit::init(cx); gpui_timeline::commands::init(cx); });

    // ---- Togeda Settings › Theme: pick Custom, then drag a value.
    theme::set_theme("paper");
    let paper = theme::c(theme::PAGE);
    let (settings, scx) = cx.add_window_view(|_, cx| AppSettings::new(Rc::new(|_| None), System::default(), cx));
    settings.update_in(scx, |s, _, cx| { s.show_tab(Tab::Theme, cx); s.use_custom(cx); });
    scx.run_until_parked();
    assert!(file.is_file(), "Custom wrote the theme in use as a file to tune");
    assert_eq!(theme::theme_key(), theme_live::KEY, "Custom is the theme in use");
    assert!((page_l(&file) - 98.0).abs() < 1e-6, "it starts as Paper");
    drag_page_down(scx);
    assert!(page_l(&file) < 98.0, "Page L went down from Paper's 98: {}", page_l(&file));
    // Each move is read at once, in the app (no watcher wait, no Node).
    let custom = theme::c(theme::PAGE);
    assert!(custom.l < paper.l, "the page is darker in the custom theme: {} vs {}", custom.l, paper.l);

    // ---- The lab's Theme tuner page: the same controls, the same file.
    let (lab, lcx) = cx.add_window_view(|_, cx| { let mut l = Lab::new(cx); assert!(l.open("Theme tuner", cx)); l });
    lcx.run_until_parked();
    // Audio clips with waveforms under the values (Leo 2026-12-04, "show waveforms"): drawn, a track's height and tall.
    let said = lab.read_with(lcx, |l, _| l.said.clone());
    assert!(said.iter().any(|w| w.starts_with("Theme tuner · Audio clips")), "the audio clips are on the page");
    let before = page_l(&file);
    drag_page_down(lcx);
    assert!(page_l(&file) < before, "the lab's drag moved the same file: {before} → {}", page_l(&file));
    assert!(theme::c(theme::PAGE).l < custom.l, "and the app followed");
}
