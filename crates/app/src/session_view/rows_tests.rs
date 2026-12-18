//! Session View's scene rows, driven like a person would with no screen (as crate::view_tests): at least eight rows
//! show, placeholders write nothing until something goes in one.
use gpui::{point, prelude::*, px, Modifiers, TestAppContext};

/// Session View always shows at least eight scene rows (as Live); rows past the stored scenes are empty placeholders
/// that write nothing to the project when it opens or draws.
#[gpui::test]
fn session_view_shows_eight_placeholder_rows_without_writing(cx: &mut TestAppContext) {
    use crate::session_view::SessionView;
    cx.update(|cx| {
        crate::kit::init(cx);
        crate::commands::init(cx);
    });
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive")
        .unwrap()
        .togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let mix = cx.new(|_| crate::mixer::Mix::new());
    let (d2, m2) = (doc.clone(), mix.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| SessionView::new(d2, m2, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(1000.))); // ds-ok: a test's own layout
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let spots = view.read_with(cx, |v, cx| v.a11y_spots(cx));
    let first = doc.read_with(cx, |d, _| d.song.tracks[0].name.clone());
    assert_eq!(
        spots
            .iter()
            .filter(|(s, _)| s.id.starts_with("session-scene-"))
            .count(),
        8,
        "eight scene rows show"
    );
    assert_eq!(
        spots
            .iter()
            .filter(|(s, _)| s
                .label
                .starts_with(&format!("Empty slot on {first}, scene ")))
            .count(),
        8,
        "eight empty slots on the first track"
    );
    assert_eq!(
        doc.read_with(cx, |d, _| d.song.session.scenes.len()),
        0,
        "drawing writes no scenes"
    );
    assert_eq!(
        doc.read_with(cx, |d, _| d.last_step.clone()),
        None,
        "no new write"
    );
    assert_eq!(doc.update(cx, |d, cx| d.undo(cx)), None, "nothing to undo");
}

/// Acting on a placeholder row fills empty scenes up to it inside the same write: double-clicking row 5 on a MIDI
/// track makes five scenes with the clip in scene index 4, and one Undo removes both.
#[gpui::test]
fn double_clicking_a_placeholder_midi_slot_materializes_scenes_in_one_undo(
    cx: &mut TestAppContext,
) {
    use crate::session_view::SessionView;
    cx.update(|cx| {
        crate::kit::init(cx);
        crate::commands::init(cx);
    });
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive")
        .unwrap()
        .togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let keys = doc.update(cx, |d, cx| {
        d.write("Add MIDI Track", cx, |e| {
            let k = e.add_midi_track("Keys", None, None);
            e.commit();
            k
        })
    });
    let mix = cx.new(|_| crate::mixer::Mix::new());
    let (d2, m2) = (doc.clone(), mix.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| SessionView::new(d2, m2, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(1000.))); // ds-ok: a test's own layout
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let spots = view.read_with(cx, |v, cx| v.a11y_spots(cx));
    let (x, y, w, h) = spots
        .iter()
        .find(|(s, _)| s.label == "Empty slot on Keys, scene 5")
        .map(|(s, _)| s.r)
        .expect("Empty slot on Keys, scene 5");
    let at = point(px(x + w / 2.0), px(y + h - 3.0)); // ds-ok: a test's own layout
    cx.simulate_click(at, Modifiers::default());
    cx.simulate_event(gpui::MouseDownEvent {
        position: at,
        button: gpui::MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        position: at,
        button: gpui::MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 2,
    });
    cx.run_until_parked();
    let song = doc.read_with(cx, |d, _| d.song.clone());
    assert_eq!(song.session.scenes.len(), 5, "five stored scenes");
    let c = song
        .session
        .clips
        .iter()
        .find(|c| c.track == keys)
        .expect("a MIDI clip in the Keys slot");
    assert_eq!(
        c.scene, song.session.scenes[4].id,
        "the clip is in scene index 4"
    );
    assert_eq!(
        song.session
            .slots
            .get(&format!("{keys}/{}", song.session.scenes[4].id))
            .map(String::as_str),
        Some(c.id.as_str())
    );
    assert!(
        doc.update(cx, |d, cx| d.undo(cx)).is_some(),
        "one Undo undoes the double-click"
    );
    let song = doc.read_with(cx, |d, _| d.song.clone());
    assert_eq!(song.session.scenes.len(), 0, "one Undo leaves 0 scenes");
    assert!(
        song.session.clips.is_empty() && song.session.slots.is_empty(),
        "and no session clips"
    );
}

/// A project with more than eight stored scenes shows all of them (no cap at eight).
#[gpui::test]
fn session_view_shows_all_twelve_stored_scenes(cx: &mut TestAppContext) {
    use crate::session_view::SessionView;
    cx.update(|cx| {
        crate::kit::init(cx);
        crate::commands::init(cx);
    });
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive")
        .unwrap()
        .togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    doc.update(cx, |d, cx| {
        d.write("Add Scenes", cx, |e| {
            for _ in 0..12 {
                e.add_scene("", None, false);
            }
            e.commit();
        })
    });
    let mix = cx.new(|_| crate::mixer::Mix::new());
    let (d2, m2) = (doc.clone(), mix.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| SessionView::new(d2, m2, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(1000.))); // ds-ok: a test's own layout
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let spots = view.read_with(cx, |v, cx| v.a11y_spots(cx));
    assert_eq!(
        spots
            .iter()
            .filter(|(s, _)| s.id.starts_with("session-scene-"))
            .count(),
        12,
        "twelve scene rows show"
    );
}

/// Placeholder scene ids have no lasting id, so MIDI Map may only store real scenes.
#[test]
fn placeholder_rows_are_not_mappable() {
    assert_eq!(super::mappable_row("+row3"), None);
    assert_eq!(super::mappable_row("abc"), Some("abc"));
}

/// Dragging a clip onto a wrong-kind placeholder slot is refused and writes no scenes.
#[gpui::test]
fn a_clip_dragged_onto_a_wrong_kind_placeholder_slot_writes_nothing(cx: &mut TestAppContext) {
    use crate::session_view::SessionView;
    cx.update(|cx| {
        crate::kit::init(cx);
        crate::commands::init(cx);
    });
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive")
        .unwrap()
        .togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let keys = doc.update(cx, |d, cx| {
        d.write("Add MIDI Clip", cx, |e| {
            let sc = e.add_scene("", None, false);
            let k = e.add_midi_track("Keys", None, None);
            e.add_slot_midi(&k, &sc, 3840.0, "Riff", &[], None, false);
            e.commit();
            k
        })
    });
    let mix = cx.new(|_| crate::mixer::Mix::new());
    let (d2, m2) = (doc.clone(), mix.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| SessionView::new(d2, m2, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(1000.))); // ds-ok: a test's own layout
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let spots = view.read_with(cx, |v, cx| v.a11y_spots(cx));
    let first = doc.read_with(cx, |d, _| d.song.tracks[0].name.clone());
    let (cx0, cy0, cw, _) = spots
        .iter()
        .find(|(s, _)| s.label.starts_with("Riff on Keys"))
        .map(|(s, _)| s.r)
        .expect("Riff on Keys");
    let (tx, ty, tw, th) = spots
        .iter()
        .find(|(s, _)| s.label == format!("Empty slot on {first}, scene 5"))
        .map(|(s, _)| s.r)
        .expect("Empty slot on first track, scene 5");
    let from = point(px(cx0 + cw * 0.6), px(cy0 + 6.0)); // ds-ok: a test's own layout
    let to = point(px(tx + tw / 2.0), px(ty + th / 2.0)); // ds-ok: a test's own layout
    let mid = point(
        px((cx0 + cw * 0.6 + tx + tw / 2.0) / 2.0),
        px((cy0 + 6.0 + ty + th / 2.0) / 2.0),
    ); // ds-ok: a test's own layout
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(mid, Some(gpui::MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let song = doc.read_with(cx, |d, _| d.song.clone());
    assert_eq!(song.session.scenes.len(), 1, "still one stored scene");
    let c = song
        .session
        .clips
        .iter()
        .find(|c| c.name == "Riff")
        .expect("Riff clip still exists");
    assert_eq!(c.track, keys, "Riff clip still on Keys");
    assert_eq!(
        c.scene, song.session.scenes[0].id,
        "Riff clip still in scene 0"
    );
    assert_eq!(
        song.session
            .slots
            .get(&format!("{keys}/{}", song.session.scenes[0].id))
            .map(String::as_str),
        Some(c.id.as_str())
    );
}
