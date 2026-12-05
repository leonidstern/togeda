//! The Theme tuner the way Leo uses it (Leo 2026-12-04, "how i can quickly test new options for themes and track
//! colors, contrasts?"): the lab's Theme tuner page, a seed dragged up, the live file written, and the theme in use
//! redrawn from it, with no build. Its own test binary: it puts the live theme in use, which is global.
use gpui::{Modifiers, MouseButton, TestAppContext, point, px};
use gpui_timeline::kit::{theme, theme_live};
use gpui_timeline::lab::Lab;

fn page_l(file: &std::path::Path) -> f64 {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    v["page"].as_f64().unwrap()
}

#[gpui::test]
fn dragging_a_seed_writes_the_live_file_and_the_theme_follows(cx: &mut TestAppContext) {
    if std::process::Command::new("node").arg("--version").output().is_err() { eprintln!("no node: skipped"); return; }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("live.json");
    // SAFETY: this binary's only test; nothing else reads the environment meanwhile.
    unsafe { std::env::set_var("TOGEDA_LIVE_THEME", &file) };
    theme::set_theme("paper");
    let paper = theme::c(theme::PAGE);
    cx.update(|cx| { gpui_timeline::kit::init(cx); gpui_timeline::commands::init(cx); });
    let (lab, cx) = cx.add_window_view(|_, cx| { let mut l = Lab::new(cx); assert!(l.open("Theme tuner", cx)); l });
    cx.run_until_parked();
    // Audio clips with waveforms under the values (Leo 2026-12-04, "show waveforms"): drawn, a track's height and tall.
    let said = lab.read_with(cx, |l, _| l.said.clone());
    assert!(said.iter().any(|w| w.starts_with("Theme tuner · Audio clips")), "the audio clips are on the page");

    // Page L (seed 2): held and moved down 60 px (Paper's page is near the top).
    let b = cx.debug_bounds("tune-seed-2").expect("the Page L value is drawn");
    let at = b.center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(at.x, at.y + px(30.)), Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_move(point(at.x, at.y + px(60.)), Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(point(at.x, at.y + px(60.)), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();

    assert!(file.is_file(), "the drag wrote the live file");
    assert!(page_l(&file) < 98.0, "Page L went down from Paper's 98: {}", page_l(&file));
    assert_eq!(theme::theme_key(), theme_live::KEY, "the live file is the theme in use");
    // What the watcher does a quarter second after a save.
    theme_live::reload().unwrap();
    let live = theme::c(theme::PAGE);
    assert!(live.l < paper.l, "the page is darker in the live theme: {} vs {}", live.l, paper.l);
    let _ = lab;
}
