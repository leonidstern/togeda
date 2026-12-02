//! Others in the room on this window, with a fake peer handed in as the relay would (collab.rs `crowd`): what the
//! window sends of its pointer, drag and selections, and what it draws of theirs.
use super::*;
use crate::presence::{Drag as DragOut, Person};
use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext, VisualTestContext};

struct Host { shell: Entity<Shell> }
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div().size_full().child(self.shell.clone()) }
}

fn open(cx: &mut TestAppContext) -> (Entity<Shell>, Entity<Timeline>, &mut VisualTestContext, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    super::click_tests::own_id(&file);
    let spec = file.to_string_lossy().into_owned();
    let (data, opened, _, _) = load(&spec, None).unwrap();
    let doc = Doc::new(EditDoc::open(&opened.unwrap().path, "gpui").unwrap(), "gpui".into());
    let (data, shared) = (Arc::new(data), Arc::new(Shared::default()));
    *shared.status.lock().unwrap() = "No app".into();
    cx.update(|cx| { kit::init(cx); crate::info::Info::init(cx); commands::init(cx); });
    let (host, cx) = cx.add_window_view(move |window, cx| {
        let shell = proj_shell::make_project(proj_shell::ProjectIn { spec, data, doc: Some(doc), shared, bench: false, seconds: None, autoplay: false }, window, cx);
        Host { shell }
    });
    cx.run_until_parked();
    let shell = host.read_with(cx, |h, _| h.shell.clone());
    let t = shell.read_with(cx, |s, _| s.timeline());
    (shell, t, cx, dir)
}

fn ben() -> Person {
    Person { key: "2".into(), user: "Ben".into(), color: 3, play: None, view: None, sel: vec![], session: false, cursor: None, drag: None, range: None, track: None, slot: None }
}

/// A point inside track `ti`'s lane at `beat`, in the window.
fn at(t: &Entity<Timeline>, ti: usize, beat: f64, cx: &mut VisualTestContext) -> (f32, f32) {
    t.read_with(cx, |t, _| {
        let (ox, oy, _, _) = t.area.get();
        (ox + t.view.lanes_x() + ((beat - t.view.x_beats) * t.view.ppb) as f32, oy + t.row_top(ti) + t.data.rows.track_h_of(ti) / 2.0)
    })
}

#[gpui::test]
fn my_pointer_and_selected_time_go_out_on_the_track_under_it(cx: &mut TestAppContext) {
    let (_shell, t, cx, _dir) = open(cx);
    t.update(cx, |t, _| t.view.x_beats = 0.0); // a view saved by another test may start further on
    let (x, y) = at(&t, 1, 2.0, cx);
    cx.simulate_event(MouseMoveEvent { position: point(px(x), px(y)), modifiers: Modifiers::default(), pressed_button: None });
    cx.run_until_parked();
    let (m, id) = t.read_with(cx, |t, cx| (t.mine(cx), t.data.project.tracks[1].id.clone()));
    let (beat, key) = m.cursor.expect("the pointer over a lane is sent");
    assert_eq!(key, id);
    assert!((beat - 2.0).abs() < 0.05, "{beat}");
    assert!(m.drag.is_none() && !m.session);
    // A drag over an empty lane selects time: it goes out with its tracks.
    let (x2, _) = at(&t, 1, 6.0, cx);
    let m0 = Modifiers::default();
    cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: point(px(x), px(y)), modifiers: m0, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseMoveEvent { position: point(px(x2), px(y)), modifiers: m0, pressed_button: Some(MouseButton::Left) });
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: point(px(x2), px(y)), modifiers: m0, click_count: 1 });
    cx.run_until_parked();
    let m = t.read_with(cx, |t, cx| t.mine(cx));
    if let Some((s, e, tracks)) = m.range { // the fixture may have a clip there: then it is a selection of clips
        assert!(e > s && tracks.contains(&id));
    } else {
        assert!(!m.sel.is_empty() || m.track.is_some(), "a click there selects something");
    }
}

#[gpui::test]
fn a_peers_pointer_selection_range_and_drag_show_in_their_color(cx: &mut TestAppContext) {
    let (shell, t, cx, _dir) = open(cx);
    let (tracks, clip) = t.read_with(cx, |t, _| {
        let ids: Vec<String> = t.data.project.tracks.iter().map(|x| x.id.clone()).collect();
        let c = t.data.project.tracks.iter().flat_map(|x| x.clips.iter()).next().unwrap().clone();
        (ids, c)
    });
    let mut p = ben();
    p.cursor = Some((4.0, tracks[0].clone()));
    p.sel = vec![clip.id.clone()];
    p.range = Some((8.0, 12.0, vec![tracks[0].clone(), tracks[1].clone()]));
    p.drag = Some(DragOut { target: clip.id.clone(), track: tracks[1].clone(), s: 16.0, o: 0.0, n: 0.0, end: Some(20.0) });
    let mut gone = ben();
    gone.key = "3".into();
    gone.session = true; // in Session View: nothing of theirs on the timeline
    gone.cursor = Some((1.0, tracks[0].clone()));
    t.update(cx, |t, cx| t.set_people(vec![p.clone(), gone], cx));
    let ov = t.read_with(cx, |t, cx| t.people_ov(cx));
    let col = project::PALETTE[3];
    assert_eq!(ov.cursors.len(), 1);
    assert_eq!((ov.cursors[0].0, ov.cursors[0].2, ov.cursors[0].3.as_str()), (4.0, col, "Ben"));
    assert_eq!(ov.sel.get(&clip.id), Some(&(col, "Ben".to_string())));
    assert_eq!(ov.ranges, vec![(8.0, 12.0, vec![0, 1], col)]);
    assert_eq!(ov.ghosts, vec![(1, 16.0, 4.0, col)]);
    // My own selection wins over theirs: no ring on a clip I selected too.
    t.update(cx, |t, _| t.sel.replace(vec![clip.id.clone()]));
    assert!(t.read_with(cx, |t, cx| t.people_ov(cx)).sel.is_empty());
    // They leave: nothing of theirs is drawn.
    t.update(cx, |t, cx| t.set_people(vec![], cx));
    let ov = t.read_with(cx, |t, cx| t.people_ov(cx));
    assert!(ov.cursors.is_empty() && ov.ghosts.is_empty() && ov.ranges.is_empty());
    // Session View: their focused slot reaches it once it opens, and mine goes out with area "session".
    p.session = true;
    p.slot = Some((tracks[0].clone(), "s1".into()));
    t.update(cx, |t, cx| t.set_people(vec![p], cx));
    cx.dispatch_action(commands::ToggleSessionView);
    cx.run_until_parked();
    let m = t.read_with(cx, |t, cx| t.mine(cx));
    assert!(m.session && m.cursor.is_none());
    let sv = t.read_with(cx, |t, _| t.crowd.session.clone()).and_then(|w| w.upgrade()).expect("the Session View got the people");
    let _ = (shell, sv);
}
