//! The timeline's own clicks, driven like a person would in GPUI's test window over the fixture's real project
//! (the click audit, 2026-12-02): a header's double-clicks and the browser's Go and reveal.
use super::*;
use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext};

struct Host { shell: Entity<Shell> }
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div().size_full().child(self.shell.clone()) }
}

/// The fixture's project in a shell: its timeline, its doc and the test window.
pub(super) fn open(cx: &mut TestAppContext) -> (Entity<Timeline>, Entity<Doc>, &mut VisualTestContext, tempfile::TempDir) {
    let (_, t, d, cx, dir) = open_shell(cx);
    (t, d, cx, dir)
}

/// The same, with its shell.
fn open_shell(cx: &mut TestAppContext) -> (Entity<Shell>, Entity<Timeline>, Entity<Doc>, &mut VisualTestContext, tempfile::TempDir) {
    open_shell_with(cx, |_| {})
}

/// `open_shell` with `prep` run on the saved project before it opens (a project made earlier, its tempo map say).
fn open_shell_with(cx: &mut TestAppContext, prep: impl FnOnce(&mut EditDoc)) -> (Entity<Shell>, Entity<Timeline>, Entity<Doc>, &mut VisualTestContext, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    // Each test's project gets its own id: this person's view of a project (selected time, scroll) is kept in the
    // editor's prefs by id, so one fixed id let a test see the selected time another test kept.
    let mut e = EditDoc::open(&file, "gpui").unwrap();
    e.set_project_id(editor_core::share::new_id());
    prep(&mut e);
    e.save().unwrap();
    drop(e);
    let spec = file.to_string_lossy().into_owned();
    let (data, opened, _, _) = load(&spec).unwrap();
    let doc = Doc::new(EditDoc::open(&opened.unwrap().path, "gpui").unwrap(), "gpui".into());
    let (data, shared) = (Arc::new(data), Arc::new(Shared::default()));
    *shared.status.lock().unwrap() = "No app".into(); // no engine here: the loader steps aside at once
    cx.update(|cx| { kit::init(cx); crate::info::Info::init(cx); commands::init(cx); });
    let (host, cx) = cx.add_window_view(move |window, cx| {
        let shell = proj_shell::make_project(proj_shell::ProjectIn { data, doc: Some(doc), shared }, window, cx);
        Host { shell }
    });
    cx.run_until_parked();
    let shell = host.read_with(cx, |h, _| h.shell.clone());
    let (t, d) = shell.read_with(cx, |s, _| (s.timeline(), s.doc().unwrap()));
    // The side panel comes back as the editor's prefs (shared by every test, and on a Mac the real ones) left it: each
    // test starts with it closed, so a Chat another test left open doesn't cover the timeline's right end.
    shell.update(cx, |s, cx| s.set_side(None, cx));
    cx.run_until_parked();
    (shell, t, d, cx, dir)
}

/// A press and release at window (x, y), `n` the click count (2 for a double-click's second).
pub(super) fn click(cx: &mut VisualTestContext, x: f32, y: f32, n: usize) {
    let position = point(px(x), px(y));
    cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position, modifiers: Modifiers::default(), click_count: n, first_mouse: false });
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position, modifiers: Modifiers::default(), click_count: n });
    cx.run_until_parked();
}
fn dbl(cx: &mut VisualTestContext, x: f32, y: f32) { click(cx, x, y, 1); click(cx, x, y, 2); }

/// The first track's id and its header's top-left corner in the window.
fn first_head(t: &Entity<Timeline>, cx: &mut VisualTestContext) -> (String, f32, f32) {
    t.read_with(cx, |t, _| {
        let (ox, oy, _, _) = t.area.get();
        (t.data.project.tracks[0].id.clone(), ox, oy + t.row_top(0))
    })
}

#[gpui::test]
fn a_long_track_name_stays_on_one_line_and_moves_nothing(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    let (id, x, y) = first_head(&t, cx);
    let painted = |t: &Entity<Timeline>, cx: &mut VisualTestContext| t.read_with(cx, |t, _| t.data.painted.lock().unwrap().get(&id).cloned()).expect("the header was painted");
    let rename = |to: &str, cx: &mut VisualTestContext| {
        let name_x = painted(&t, cx).name.0;
        dbl(cx, x + name_x + 4.0, y + 10.0);
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input(to);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    };
    // Selected by the first rename (its automation pickers show), then compared long against short.
    rename("Kick", cx);
    rename("Open Hat 41233412213131 2312 with a very long name indeed", cx);
    let after = painted(&t, cx);
    rename("Kick", cx);
    let before = painted(&t, cx);
    assert_eq!(after.name.2, crate::header::NAME_DY.1, "the name is one line high");
    assert_eq!(after.y0, before.y0, "the inserts start where they did");
    assert_eq!(after.chips.iter().map(|c| c.2).collect::<Vec<_>>(), before.chips.iter().map(|c| c.2).collect::<Vec<_>>(), "the chips stay on their line");
    assert!(after.name.0 + after.name.1 <= crate::header::chat().0, "the cut name ends before the chat button");
}

#[gpui::test]
fn the_header_output_chooser_opens_the_output_menu_and_a_tall_track_shows_input(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    let (id, x, y) = first_head(&t, cx);
    let io = |t: &Entity<Timeline>, cx: &mut VisualTestContext| t.read_with(cx, |t, _| t.data.painted.lock().unwrap().get(&id).map(|p| p.io)).expect("the header was painted");
    let out = io(&t, cx).out.expect("a 64 px track shows Output");
    assert_eq!(io(&t, cx).inp, None, "Input only on a tall track");
    click(cx, x + 40.0, y + out + 9.0, 1);
    let opened = t.read_with(cx, |t, _| t.ctx_menu.as_ref().map(|m| m.what.clone()));
    assert!(matches!(opened, Some(super::timeline_menu::Ctx::Io { input: false, .. })), "the Output menu opened: {opened:?}");
    t.update(cx, |t, cx| { t.ctx_menu = None; editor_core::track_layout::set_heights(std::slice::from_ref(&id), Some(120.0), false); t.relayout(cx); });
    cx.run_until_parked();
    assert!(io(&t, cx).inp.is_some(), "made taller, it shows Input");
    editor_core::track_layout::set_heights(std::slice::from_ref(&id), None, false);
}

/// Leo 2026-12-07 (a header's "Out Main" with its menu open): a click on the open drop-down's button closes it and doesn't
/// open it again; a click anywhere else (a lane, a clip) closes it and does nothing there, as in Live and on the Mac.
/// The same for a right-click menu.
#[gpui::test]
fn a_header_output_menu_closes_on_its_button_and_a_click_outside_does_nothing_else(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (id, x, y) = first_head(&t, cx);
    let out = t.read_with(cx, |t, _| t.data.painted.lock().unwrap().get(&id).map(|p| p.io.out)).flatten().expect("a 64 px track shows Output");
    let (bx, by) = (x + 40.0, y + out + 9.0);
    let open_menu = |t: &Entity<Timeline>, cx: &mut VisualTestContext| t.read_with(cx, |t, _| t.ctx_menu.as_ref().map(|m| m.what.clone()));
    click(cx, bx, by, 1);
    assert!(matches!(open_menu(&t, cx), Some(super::timeline_menu::Ctx::Io { input: false, .. })), "a click opens Output's menu");
    click(cx, bx, by, 1);
    assert!(open_menu(&t, cx).is_none(), "a second click on its button closes it, and it doesn't open again");
    click(cx, bx, by, 1);
    assert!(open_menu(&t, cx).is_some(), "the next click opens it");
    // A click on a lane while it is open: it closes, and the insert line, selection and selected track stay.
    let seen = |t: &Entity<Timeline>, doc: &Entity<Doc>, cx: &mut VisualTestContext| {
        let tl = t.read_with(cx, |t, _| (t.stopped_at, t.play_from));
        let d = doc.read_with(cx, |d, _| (d.selected_clips.ids().len(), d.selected_track.clone()));
        (tl, d)
    };
    let before = seen(&t, &doc, cx);
    let lane = t.read_with(cx, |t, _| { let (ox, oy, w, _) = t.area.get(); (ox + w - 60.0, oy + t.row_top(1) + 30.0) });
    click(cx, lane.0, lane.1, 1);
    assert!(open_menu(&t, cx).is_none(), "a click outside closes it");
    assert_eq!(seen(&t, &doc, cx), before, "and the click did nothing on the lane under it");
    // A right-click menu on the lane: the drop-down's button closes it without opening the drop-down.
    let right = |cx: &mut VisualTestContext, at: (f32, f32)| {
        let position = point(px(at.0), px(at.1));
        cx.simulate_event(MouseDownEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
        cx.simulate_event(MouseUpEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1 });
        cx.run_until_parked();
    };
    right(cx, lane);
    assert!(open_menu(&t, cx).is_some_and(|m| !matches!(m, super::timeline_menu::Ctx::Io { .. })), "a right-click opens the lane's menu");
    click(cx, bx, by, 1);
    assert!(open_menu(&t, cx).is_none(), "a click on Output's button only closes the right-click menu");
    // A right-click elsewhere while one is open only closes it (as on the Mac).
    right(cx, lane);
    right(cx, (bx, by));
    assert!(open_menu(&t, cx).is_none(), "a second right-click closes the menu and opens none");
}

#[gpui::test]
fn a_double_click_on_a_track_name_renames_it_with_the_keys(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (id, x, y) = first_head(&t, cx);
    let name_x = t.read_with(cx, |t, _| t.data.painted.lock().unwrap().get(&id).map(|p| p.name.0)).expect("the header was painted");
    dbl(cx, x + name_x + 4.0, y + 10.0);
    assert!(t.read_with(cx, |t, _| t.head_naming.is_some()), "the name field opens");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Drumz");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let name = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|x| x.id == id).map(|x| x.name.clone()));
    assert_eq!(name.as_deref(), Some("Drumz"), "the typed name lands: the timeline didn't take the field's keys");
}

#[gpui::test]
fn a_press_outside_a_track_name_field_keeps_the_name_and_gives_the_keys_back(cx: &mut TestAppContext) {
    // The monkey found it (shots --monkey, seed 11): a press elsewhere left the field holding the keyboard, so after
    // a track drag Cmd+Z undid the field's typing instead of the drag.
    let (t, doc, cx, _dir) = open(cx);
    let (id, x, y) = first_head(&t, cx);
    let was = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|x| x.id == id).map(|x| x.name.clone())).unwrap();
    let name_x = t.read_with(cx, |t, _| t.data.painted.lock().unwrap().get(&id).map(|p| p.name.0)).expect("the header was painted");
    dbl(cx, x + name_x + 4.0, y + 10.0);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Drumz");
    click(cx, x + super::header_w() + 300.0, y + 30.0, 1);
    assert!(t.read_with(cx, |t, _| t.head_naming.is_none()), "the press closes the field");
    let name = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks.iter().find(|x| x.id == id).map(|x| x.name.clone())).unwrap();
    assert_eq!(name(cx), "Drumz", "and keeps the typed name, as the Finder does");
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    assert_eq!(name(cx), was, "Cmd+Z reaches the project: it undoes the rename, not the field's typing");
}

#[gpui::test]
fn rename_clip_opens_on_the_clips_name_bar_and_keeps_the_typed_name(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let id = t.read_with(cx, |t, _| t.data.project.tracks.iter().flat_map(|t| t.clips.iter()).next().map(|c| c.id.clone())).expect("a clip");
    t.update_in(cx, |t, window, cx| { t.view.x_beats = 0.0; t.sel.replace(vec![id.clone()]); t.rename_clip(window, cx) });
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, _| t.head_naming.as_ref().is_some_and(|n| n.clip.as_ref().is_some_and(|c| c.0 == id))), "the field is on the clip, not a panel");
    assert!(t.read_with(cx, |t, _| t.ask.is_none()), "no Rename Clip panel");
    cx.simulate_input("Low End");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let name = doc.read_with(cx, |d, _| d.song.clips.iter().find(|c| c.id == id).map(|c| c.name.clone()));
    assert_eq!(name.as_deref(), Some("Low End"));
    assert!(t.read_with(cx, |t, _| t.head_naming.is_none()), "and the field closes");
}

/// An Option-click at window (x, y).
fn alt_click(cx: &mut VisualTestContext, x: f32, y: f32) {
    let (position, modifiers) = (point(px(x), px(y)), Modifiers { alt: true, ..Default::default() });
    cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position, modifiers, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position, modifiers, click_count: 1 });
    cx.run_until_parked();
}

#[gpui::test]
fn a_volume_box_types_on_a_double_click_only_and_option_click_resets_it(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (id, x, y) = first_head(&t, cx);
    cx.update(|_, cx| crate::mixer::write_volume(&doc, &id, -6.0, cx));
    cx.run_until_parked();
    let v = crate::header::vol();
    let (bx, by) = (x + v.0 + v.2 / 2.0, y + v.1 + v.3 / 2.0);
    let vol = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks.iter().find(|x| x.id == id).map(|x| x.volume_db));
    // A single click: no field, nothing changes (values are typed on double-click only, Leo 2026-12-04).
    click(cx, bx, by, 1);
    assert!(t.read_with(cx, |t, _| t.box_typing.is_none()), "a single click never types");
    assert_eq!(vol(cx), Some(-6.0));
    // The double-click's second click: the field, its value selected; what is typed lands.
    click(cx, bx, by, 2);
    assert!(t.read_with(cx, |t, _| t.box_typing.is_some()), "a double-click types");
    assert_eq!(vol(cx), Some(-6.0), "a double-click doesn't reset");
    cx.simulate_input("-3");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(vol(cx), Some(-3.0));
    assert!(t.read_with(cx, |t, _| t.box_typing.is_none()), "and the field closes");
    // Option-click alone resets it to 0 dB.
    alt_click(cx, bx, by);
    assert_eq!(vol(cx), Some(0.0));
    assert!(t.read_with(cx, |t, _| t.box_typing.is_none()));
}

#[gpui::test]
fn go_to_start_and_a_browser_section_scroll_the_view_to_the_playhead(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    t.update(cx, |t, _| t.view.x_beats = 400.0);
    cx.dispatch_action(commands::GoToStart);
    cx.run_until_parked();
    assert_eq!(t.read_with(cx, |t, _| (t.view.playhead, t.view.x_beats <= 0.0)), (0.0, true), "Go to Start shows the start");
    // A section clicked in the browser: the playhead goes there and the view shows it.
    doc.update(cx, |_, cx| cx.emit(DocEvent::Go { tick: 400.0 * project::PPQ }));
    cx.run_until_parked();
    let (ph, x0) = t.read_with(cx, |t, _| (t.view.playhead, t.view.x_beats));
    assert_eq!(ph, 400.0);
    assert!(x0 > 300.0 && x0 <= 400.0, "the view follows ({x0})");
    // A track clicked in the browser: the view scrolls to it.
    let first = t.read_with(cx, |t, _| t.data.project.tracks[0].id.clone());
    t.update(cx, |t, _| t.view.y_px = 500.0);
    doc.update(cx, |_, cx| cx.emit(DocEvent::RevealTrack(first)));
    cx.run_until_parked();
    assert_eq!(t.read_with(cx, |t, _| t.view.y_px), 0.0, "the first track shows at the top");
}

#[gpui::test]
fn a_tab_that_comes_back_keeps_its_view_selected_time_and_insert_line(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (a, b) = t.read_with(cx, |t, _| (t.data.project.tracks[0].id.clone(), t.data.project.tracks[1].id.clone()));
    let range = crate::ranges::TimeRange { s: 8.0 * project::PPQ, e: 16.0 * project::PPQ, tracks: vec![a.clone(), b.clone()] };
    let insert = crate::ranges::Insert { tick: 12.0 * project::PPQ, track: b.clone() };
    t.update(cx, |t, cx| {
        t.view.x_beats = 37.0;
        t.view.ppb = 20.0;
        t.set_marks(Some(range.clone()), Some(insert.clone()), cx);
    });
    cx.run_until_parked();
    // The tab goes behind (or to sleep): what it shows is kept; the same project made again reads it back.
    t.read_with(cx, |t, cx| t.keep_view_now(cx));
    let file = doc.read_with(cx, |d, _| d.edit.path.clone());
    let (data, opened, _, _) = load(&file.to_string_lossy()).unwrap();
    let doc2 = Doc::new(EditDoc::open(&opened.unwrap().path, "gpui").unwrap(), "gpui".into());
    let shared = Arc::new(Shared::default());
    *shared.status.lock().unwrap() = "No app".into();
    let shell = cx.update(|window, cx| proj_shell::make_project(proj_shell::ProjectIn { data: Arc::new(data), doc: Some(doc2), shared }, window, cx));
    cx.run_until_parked();
    let (t2, d2) = shell.read_with(cx, |s, _| (s.timeline(), s.doc().unwrap()));
    assert_eq!(t2.read_with(cx, |t, _| (t.view.x_beats, t.view.ppb)), (37.0, 20.0), "the scroll and zoom come back");
    assert_eq!(d2.read_with(cx, |d, _| (d.range.clone(), d.insert.clone())), (Some(range), Some(insert)), "the selected time and insert line come back");
}

#[gpui::test]
fn show_menu_opens_the_selected_clips_menu_when_it_is_scrolled_away(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    let (id, end) = t.read_with(cx, |t, _| {
        let c = t.data.project.tracks.iter().flat_map(|x| x.clips.iter()).next().unwrap();
        (c.id.clone(), c.start_beats + c.len_beats)
    });
    // The clip ends left of the view: Shift+F10 must not press whatever lies at the view's left edge.
    t.update_in(cx, |t, window, cx| { t.view.x_beats = end + 64.0; t.sel.replace(vec![id.clone()]); t.menu_by_key(window, cx) });
    cx.run_until_parked();
    let (what, picked) = t.read_with(cx, |t, cx| (t.ctx_menu.as_ref().map(|m| m.what.clone()), t.picked_clips(cx)));
    assert!(matches!(what, Some(super::timeline::timeline_menu::Ctx::Clip { id: ref m, .. }) if *m == id), "{what:?}");
    assert_eq!(picked, vec![id]);
}

/// A project tab sent behind another in the same window lets go of its Computer MIDI Keyboard's notes, and its
/// keyboard leaves the keys to the tab in front (CodeRabbit on #644).
#[gpui::test]
fn a_tab_behind_lets_go_of_its_keyboard_notes_and_leaves_the_keys(cx: &mut TestAppContext) {
    let (shell, t, _doc, cx, _dir) = open_shell(cx);
    t.update(cx, |t, cx| t.toggle_qwerty(cx));
    cx.simulate_keystrokes("a");
    assert!(t.read_with(cx, |t, _| !t.qwerty.as_ref().unwrap().idle()), "A is down");
    // Sent behind (tabs.rs send_behind).
    shell.update(cx, |s, cx| { s.qwerty_let_go(cx); s.behind = true; });
    assert!(t.read_with(cx, |t, _| t.qwerty.as_ref().unwrap().idle()), "its note let go");
    cx.simulate_keystrokes("s");
    assert!(t.read_with(cx, |t, _| t.qwerty.as_ref().unwrap().idle()), "a tab behind plays nothing");
}

/// Two computer-keyboard notes of one pitch on two tracks, from two keys (A, then Z for an octave down and K on another
/// armed track): each key's note-off goes to the track its own note-on went to, whichever key lets go first (CodeRabbit
/// on #644).
#[gpui::test]
fn same_pitch_notes_on_two_tracks_each_get_their_note_off(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (mut a, mut b) = (String::new(), String::new());
    doc.update(cx, |d, cx| d.write("Add MIDI Tracks", cx, |e| { a = e.add_midi_track("A", None, None); b = e.add_midi_track("B", None, None); }));
    cx.run_until_parked();
    let arm = |id: &str, cx: &mut VisualTestContext| { let id = id.to_string(); t.update(cx, |t, cx| t.mix.update(cx, |m, _| m.armed = Some(id))); };
    t.update(cx, |t, _| t.qwerty = Some(Default::default()));
    arm(&a, cx);
    cx.update(|w, _| w.activate_window()); // an inactive window lets go of held keys when it draws
    cx.run_until_parked();
    t.update(cx, |t, cx| t.qwerty_down("a", cx));
    t.update(cx, |t, cx| t.qwerty_down("z", cx));
    arm(&b, cx);
    assert_eq!(t.update(cx, |t, cx| t.qwerty_down("k", cx)), Some(editor_core::qwerty::Press::Note([0x90, 60, 100])), "K is the same C an octave down");
    assert_eq!(t.read_with(cx, |t, _| t.qwerty_tracks.clone()), vec![("a".to_string(), a.clone()), ("k".to_string(), b.clone())], "both notes are kept");
    t.update(cx, |t, cx| t.qwerty_up("k", cx));
    assert_eq!(t.read_with(cx, |t, _| t.qwerty_tracks.clone()), vec![("a".to_string(), a.clone())], "K's note-off went to B, its own track");
    t.update(cx, |t, cx| t.qwerty_up("a", cx));
    assert!(t.read_with(cx, |t, _| t.qwerty_tracks.is_empty()), "and A's to A");
}

/// A key GPUI names otherwise than the keyboard's table (semicolon, ";") still lets go on its own track when the
/// keyboard is turned off after the armed track changed (CodeRabbit on #644).
#[gpui::test]
fn turning_the_keyboard_off_lets_go_on_each_keys_own_track(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (mut a, mut b) = (String::new(), String::new());
    doc.update(cx, |d, cx| d.write("Add MIDI Tracks", cx, |e| { a = e.add_midi_track("A", None, None); b = e.add_midi_track("B", None, None); }));
    cx.run_until_parked();
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    t.update(cx, |t, _| t.qwerty = Some(Default::default()));
    let id = a.clone();
    t.update(cx, |t, cx| t.mix.update(cx, |m, _| m.armed = Some(id)));
    assert!(matches!(t.update(cx, |t, cx| t.qwerty_down("semicolon", cx)), Some(editor_core::qwerty::Press::Note(_))));
    let id = b.clone();
    t.update(cx, |t, cx| t.mix.update(cx, |m, _| m.armed = Some(id)));
    t.update(cx, |t, cx| t.toggle_qwerty(cx));
    assert!(t.read_with(cx, |t, _| t.qwerty_tracks.is_empty()), "the note-off found A's note, not B");
}

/// A step chord still held when the window goes behind moves step input on a step, as its key-ups would have
/// (CodeRabbit on #644).
#[gpui::test]
fn a_held_step_chord_let_go_by_the_window_moves_step_input_on(cx: &mut TestAppContext) {
    let (shell, t, doc, cx, _dir) = open_shell(cx);
    let (mut track, mut clip) = (String::new(), None);
    doc.update(cx, |d, cx| d.write("Add MIDI Clip", cx, |e| {
        track = e.add_midi_track("Keys", None, None);
        clip = e.add_midi_clip(&track, 0.0, 4.0 * project::PPQ * 4.0, None, &[], None, false);
    }));
    let id = track.clone();
    t.update(cx, |t, cx| t.mix.update(cx, |m, _| m.armed = Some(id)));
    let roll = shell.read_with(cx, |s, _| s.roll_for_tests()).expect("the shell has a piano roll");
    // The clip selected: the shell opens it in the roll.
    let c = clip.clone().unwrap();
    t.update(cx, |t, cx| { t.sel.replace(vec![c]); t.share_sel(cx); });
    cx.run_until_parked();
    t.update(cx, |t, cx| t.toggle_qwerty(cx));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    let before = roll.read_with(cx, |r, cx| r.step_line(cx)).expect("step input is on");
    shell.update(cx, |s, cx| { s.qwerty_down("a", cx); s.qwerty_down("d", cx); }); // C and E held: a chord
    // The window goes behind another app: its next draw lets go of the keys whose key-ups went elsewhere.
    cx.deactivate_window();
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, _| t.qwerty.as_ref().unwrap().idle()), "the chord was let go");
    let after = roll.read_with(cx, |r, cx| r.step_line(cx)).unwrap();
    assert!(after > before, "the line moved on a step ({before} -> {after})");
    // Back in front: the next note goes in at the moved line, not over the chord.
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    shell.update(cx, |s, cx| { s.qwerty_down("g", cx); s.qwerty_up("g", cx); });
    let c = clip.clone().unwrap();
    let at: Vec<(i64, f64)> = doc.read_with(cx, |d, _| d.song.clips.iter().find(|x| x.id == c).unwrap().notes.clone().unwrap_or_default().iter().map(|n| (n.p, n.t)).collect());
    assert!(at.contains(&(67, after)), "G went in at {after}: {at:?}");
}

/// A track header's right-click menu deletes and duplicates the track, as the guide says (Leo 2026-12-03, "why there
/// is no delete track").
#[gpui::test]
fn a_track_headers_menu_deletes_and_duplicates_the_track(cx: &mut TestAppContext) {
    use super::timeline::timeline_menu::{CtxMenu, Ctx};
    let (t, doc, cx, _dir) = open(cx);
    let id = t.read_with(cx, |t, _| t.data.project.tracks[0].id.clone());
    let names = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks.iter().map(|x| x.name.clone()).collect::<Vec<_>>());
    let before = names(cx);
    let run = |label: &'static str, cx: &mut VisualTestContext| {
        // A right press on a header selects its track first (open_menu).
        doc.update(cx, |d, cx| d.select_track(Some(id.clone()), cx));
        let items = t.update(cx, |t, cx| {
            t.ctx_menu = Some(CtxMenu { at: gpui::point(gpui::px(10.), gpui::px(10.)), what: Ctx::Header { track: id.clone() }, drop: None });
            t.open_menu_items(cx).unwrap()
        });
        let (grey, act) = crate::kit::menu::find(&items, label).unwrap_or_else(|| panic!("{label}: {:?}", crate::kit::menu::labels(&items)));
        assert!(!grey, "{label} is greyed");
        cx.update(|window, cx| act(window, cx));
        cx.run_until_parked();
    };
    run("Duplicate Track", cx);
    assert_eq!(names(cx).len(), before.len() + 1, "a copy");
    run("Delete Track", cx);
    let after = names(cx);
    assert_eq!(after.len(), before.len(), "{after:?}");
    assert!(!doc.read_with(cx, |d, _| d.song.tracks.iter().any(|x| x.id == id)), "the track is gone");
}

/// Two tracks selected: their header menu groups them (#858), and the group's own menu ungroups it.
#[gpui::test]
fn a_header_menu_groups_the_selected_tracks(cx: &mut TestAppContext) {
    use super::timeline::timeline_menu::{CtxMenu, Ctx};
    let (t, doc, cx, _dir) = open(cx);
    let ids: Vec<String> = t.read_with(cx, |t, _| t.data.project.tracks.iter().filter(|x| !x.group).take(2).map(|x| x.id.clone()).collect());
    let groups = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks.iter().filter(|x| x.group).count());
    let before = groups(cx);
    let run = |on: &str, label: &str, cx: &mut VisualTestContext| {
        let items = t.update(cx, |t, cx| {
            t.ctx_menu = Some(CtxMenu { at: gpui::point(gpui::px(10.), gpui::px(10.)), what: Ctx::Header { track: on.to_string() }, drop: None });
            t.open_menu_items(cx).unwrap()
        });
        let (grey, act) = crate::kit::menu::find(&items, label).unwrap_or_else(|| panic!("{label}: {:?}", crate::kit::menu::labels(&items)));
        assert!(!grey, "{label} is greyed");
        cx.update(|window, cx| act(window, cx));
        cx.run_until_parked();
    };
    doc.update(cx, |d, cx| d.select_tracks(ids.clone(), cx));
    run(&ids[0], "Group 2 Tracks", cx);
    assert_eq!(groups(cx), before + 1, "a group");
    let g = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|x| x.id == ids[0]).and_then(|x| x.parent.clone())).expect("the track is in a group");
    run(&g, "Ungroup Tracks", cx);
    assert_eq!(groups(cx), before, "ungrouped");
}

/// A selected track's header (and lane) is drawn lit: the painter is told which one (Leo 2026-12-03, "selecting track
/// should be more visible").
#[gpui::test]
fn the_selected_track_is_lit_and_only_it(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let ids: Vec<String> = t.read_with(cx, |t, _| t.data.project.tracks.iter().map(|x| x.id.clone()).collect());
    doc.update(cx, |d, cx| d.select_track(Some(ids[1].clone()), cx));
    cx.run_until_parked();
    let lit: Vec<bool> = t.read_with(cx, |t, cx| { let ov = t.overlay(cx); ids.iter().map(|id| ov.heads[id].sel).collect() });
    assert!(lit[1], "{lit:?}");
    assert_eq!(lit.iter().filter(|x| **x).count(), 1, "{lit:?}");
}

/// A selected clip keeps its colors, so the tracks holding selected clips light up instead, every one of them (Leo
/// 2026-12-08, "dont change clip color change only track timeline color lightly like live does").
#[gpui::test]
fn tracks_holding_selected_clips_are_lit_and_only_they(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (ids, with_clips): (Vec<String>, Vec<usize>) = t.read_with(cx, |t, _| {
        let tr = &t.data.project.tracks;
        (tr.iter().map(|x| x.id.clone()).collect(), tr.iter().enumerate().filter(|(_, x)| !x.clips.is_empty()).map(|(i, _)| i).collect())
    });
    assert!(with_clips.len() >= 3, "the test project has clips on three tracks: {with_clips:?}");
    let (a, b, left) = (with_clips[0], with_clips[2], with_clips[1]);
    doc.update(cx, |d, cx| d.select_track(Some(ids[a].clone()), cx));
    t.update(cx, |t, _| {
        let pick: Vec<String> = [a, b].iter().map(|&i| t.data.project.tracks[i].clips[0].id.clone()).collect();
        t.sel.replace(pick);
    });
    cx.run_until_parked();
    let lit: Vec<bool> = t.read_with(cx, |t, cx| { let ov = t.overlay(cx); ids.iter().map(|id| ov.heads[id].sel).collect() });
    assert!(lit[a] && lit[b], "both tracks with a selected clip: {lit:?}");
    assert!(!lit[left], "a track with no selected clip stays unlit: {lit:?}");
}

/// Riff 1 (the fixture's MIDI clip: 60, 64, 67, 72, 67, 64, 62, 65) selected, so the Detail View shows it in the
/// piano roll; the roll and the clip's id.
fn open_riff(cx: &mut TestAppContext) -> (Entity<Timeline>, Entity<Doc>, Entity<crate::roll::RollView>, String, &mut VisualTestContext, tempfile::TempDir) {
    let (shell, t, doc, cx, dir) = open_shell(cx);
    let id = doc.read_with(cx, |d, _| d.song.clips.iter().find(|c| c.name == "Riff 1").unwrap().id.clone());
    let mut sel = crate::edit::Selection::default();
    sel.replace(vec![id.clone()]);
    t.update(cx, |t, _| t.sel = sel.clone());
    doc.update(cx, |d, cx| d.select_clips(sel, cx));
    cx.run_until_parked();
    shell.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let roll = shell.read_with(cx, |s, _| s.roll()).expect("the piano roll");
    (t, doc, roll, id, cx, dir)
}

/// The notes of Riff 1 the roll has selected, by pitch.
fn riff_pitches(doc: &Entity<Doc>, id: &str, cx: &mut VisualTestContext) -> Vec<i64> {
    doc.read_with(cx, |d, _| { let mut v: Vec<i64> = crate::roll::clip_data(&d.song, id).unwrap().notes.iter().map(|n| n.p).collect(); v.sort(); v })
}

/// #833: Cmd+Shift+↑/↓ in the piano roll moves the selected notes an octave, one Undo step a press, and a move that
/// would take a note past G8 is refused whole (the chord keeps its shape).
#[gpui::test]
fn cmd_shift_arrows_move_the_selected_notes_an_octave(cx: &mut TestAppContext) {
    // Live's and Logic's sets (Pro Tools' Cmd+Shift+↑/↓ is velocity, 2026-12-11).
    let _g = commands::PREFS_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let was = commands::KeySet::saved();
    commands::KeySet::Live.save();
    let (_t, doc, roll, id, cx, _dir) = open_riff(cx);
    let before = riff_pitches(&doc, &id, cx);
    let ids: Vec<String> = doc.read_with(cx, |d, _| crate::roll::clip_data(&d.song, &id).unwrap().notes.iter().filter(|n| n.p == 60 || n.p == 72).map(|n| n.id.clone()).collect());
    roll.update(cx, |r, _| r.select(ids.clone()));
    cx.update(|window, cx| { let f = roll.read(cx).focus_handle().clone(); window.focus(&f, cx) });
    cx.simulate_keystrokes("cmd-shift-up");
    let mut up: Vec<i64> = before.iter().map(|&p| if p == 60 || p == 72 { p + 12 } else { p }).collect();
    up.sort();
    assert_eq!(riff_pitches(&doc, &id, cx), up, "60 and 72 went up an octave");
    assert_eq!(doc.read_with(cx, |d, _| d.edit.ed.undo.label(false)), "Undo Move Notes", "one step");
    cx.simulate_keystrokes("cmd-shift-down");
    assert_eq!(riff_pitches(&doc, &id, cx), before, "and down again");
    // Up past the top: 84 is fine, 96, 108, 120 too; a fifth press would put 132 past 127, so nothing moves.
    for _ in 0..4 { cx.simulate_keystrokes("cmd-shift-up"); }
    let top = riff_pitches(&doc, &id, cx);
    assert_eq!(*top.last().unwrap(), 120);
    cx.simulate_keystrokes("cmd-shift-up");
    assert_eq!(riff_pitches(&doc, &id, cx), top, "refused whole, not clamped");
    was.save();
}

/// Logic's Shift+↑ in the piano roll selects the highest note of each chord (Select Highest Notes), not an octave; with
/// no notes selected it looks at all of them.
#[gpui::test]
fn logic_keys_shift_up_selects_each_chords_highest_note(cx: &mut TestAppContext) {
    let (_t, doc, roll, id, cx, _dir) = open_riff(cx);
    // A 55 under the first note (60 at tick 0) makes a chord.
    doc.update(cx, |d, _| {
        let n = project::types::Note { id: String::new(), p: 55, t: 0.0, d: 960.0, v: 100, lk: false, c: None, r: None, off: false, op: None };
        d.edit.ed.tx("Add Note", |e| e.write_notes(&id, &[n], &[], true));
        d.changed_quiet();
    });
    cx.run_until_parked();
    let before = riff_pitches(&doc, &id, cx);
    let _g = commands::PREFS_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let was = commands::KeySet::saved();
    commands::KeySet::Logic.save();
    cx.update(|window, cx| { let f = roll.read(cx).focus_handle().clone(); window.focus(&f, cx) });
    cx.simulate_keystrokes("shift-up");
    let picked: Vec<i64> = doc.read_with(cx, |d, _| crate::roll::clip_data(&d.song, &id).unwrap().notes).iter().filter(|n| roll.read_with(cx, |r, _| r.selected().contains(&n.id))).map(|n| n.p).collect();
    cx.simulate_keystrokes("escape shift-down");
    let low: Vec<i64> = doc.read_with(cx, |d, _| crate::roll::clip_data(&d.song, &id).unwrap().notes).iter().filter(|n| roll.read_with(cx, |r, _| r.selected().contains(&n.id))).map(|n| n.p).collect();
    was.save();
    assert_eq!(riff_pitches(&doc, &id, cx), before, "nothing moved");
    assert_eq!(picked.len(), 8, "one note a chord: {picked:?}");
    assert!(picked.contains(&60) && !picked.contains(&55), "the chord's top note: {picked:?}");
    assert!(low.len() == 8 && low.contains(&55) && !low.contains(&60), "Shift+↓: the chord's bottom note: {low:?}");
}

/// #837 and #838: the clip open in the piano roll is the one the timeline marks, and the notes selected in the roll are
/// the ones its arrangement preview draws as selected.
#[gpui::test]
fn the_open_clip_and_its_selected_notes_show_on_the_timeline(cx: &mut TestAppContext) {
    let (t, doc, roll, id, cx, _dir) = open_riff(cx);
    assert_eq!(t.read_with(cx, |t, _| t.data.open.lock().unwrap().clone()), Some(id.clone()), "Riff 1 is the open clip");
    let lit = |t: &Entity<Timeline>, cx: &mut VisualTestContext| t.read_with(cx, |t, _| {
        let keys = t.data.open_notes.lock().unwrap().clone();
        let c = t.data.project.tracks.iter().flat_map(|x| x.clips.iter()).find(|c| c.id == id).unwrap().clone();
        c.notes.iter().zip(&c.note_keys).filter(|(_, k)| keys.contains(k)).map(|(n, _)| n.0).collect::<Vec<u8>>()
    });
    assert!(lit(&t, cx).is_empty(), "nothing selected yet");
    let ids: Vec<String> = doc.read_with(cx, |d, _| crate::roll::clip_data(&d.song, &id).unwrap().notes.iter().filter(|n| n.p == 67).map(|n| n.id.clone()).collect());
    roll.update(cx, |r, cx| { r.select(ids); cx.notify(); });
    cx.run_until_parked();
    assert_eq!(lit(&t, cx), vec![67, 67], "both 67s are marked on the clip");
}

#[gpui::test]
fn the_chat_button_opens_the_chat_with_its_box_typing_and_a_second_press_closes_it(cx: &mut TestAppContext) {
    let (shell, _t, _doc, cx, _dir) = open_shell(cx);
    // Tests side by side share the editor's prefs: start with the side panel closed, whatever another test left.
    shell.update(cx, |s, cx| s.set_side(None, cx));
    let show = |cx: &mut VisualTestContext| { cx.dispatch_action(commands::ShowComments); cx.run_until_parked(); };
    show(cx);
    assert_eq!(shell.read_with(cx, |s, _| s.side_open()), Some("chat"), "the first press opens the Chat");
    let typing = shell.update_in(cx, |s, window, cx| s.chat_box_focused(window, cx));
    assert!(typing, "the Chat opens with its box taking the keyboard");
    show(cx);
    assert_eq!(shell.read_with(cx, |s, _| s.side_open()), None, "the second press closes it");
}

#[gpui::test]
fn a_tracks_chat_button_pressed_again_closes_the_chat(cx: &mut TestAppContext) {
    let (shell, t, doc, cx, _dir) = open_shell(cx);
    shell.update(cx, |s, cx| s.set_side(None, cx));
    let id = t.read_with(cx, |t, _| t.data.project.tracks[0].id.clone());
    let press = |cx: &mut VisualTestContext| { doc.update(cx, |d, cx| d.show_chat_for(id.clone(), "Drums".into(), cx)); cx.run_until_parked(); };
    press(cx);
    assert_eq!(shell.read_with(cx, |s, _| s.side_open()), Some("chat"));
    press(cx);
    assert_eq!(shell.read_with(cx, |s, _| s.side_open()), None, "the same track's button closes it");
}

#[gpui::test]
fn a_tracks_chat_button_over_notes_shows_the_chat(cx: &mut TestAppContext) {
    let (shell, t, doc, cx, _dir) = open_shell(cx);
    shell.update(cx, |s, cx| s.set_side(None, cx));
    let id = t.read_with(cx, |t, _| t.data.project.tracks[0].id.clone());
    let press = |cx: &mut VisualTestContext| { doc.update(cx, |d, cx| d.show_chat_for(id.clone(), "Drums".into(), cx)); cx.run_until_parked(); };
    press(cx);
    shell.update(cx, |s, cx| s.show_tab("notes", cx));
    cx.run_until_parked();
    assert!(!shell.read_with(cx, |s, cx| s.chat_showing(cx)), "Notes shows");
    press(cx);
    assert!(shell.read_with(cx, |s, cx| s.chat_showing(cx)), "the track's button brings the Chat back over Notes");
}

#[gpui::test]
fn sizing_a_track_lays_the_rows_out_again_without_copying_the_clips(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    let (id, _, _) = first_head(&t, cx);
    let before = t.read_with(cx, |t, _| (t.data.project.clone(), t.data.offsets.clone(), t.data.rows.track_h_of(0)));
    // Option+wheel with Live's keys, as a trackpad sends it: many events (120 fps rec 1 of the burst test).
    t.update(cx, |t, cx| for _ in 0..5 { editor_core::track_layout::set_heights(std::slice::from_ref(&id), Some(120.0), false); t.relayout(cx); });
    let (same_project, same_offsets, h) = t.read_with(cx, |t, _| (std::sync::Arc::ptr_eq(&t.data.project, &before.0), std::sync::Arc::ptr_eq(&t.data.offsets, &before.1), t.data.rows.track_h_of(0)));
    editor_core::track_layout::set_heights(std::slice::from_ref(&id), None, false);
    assert!(same_project && same_offsets, "the project and clip offsets are shared, not copied");
    assert!(h > before.2, "the track is taller: {} -> {h}", before.2);
}

/// The take chooser (Leo 2026-12-04, "put takes same as out, with selector"): a track with takes shows "Take 1 of 3" on
/// a row under Output, a click opens its menu (the takes, the one that plays ticked, then Show Takes), and picking a
/// take makes it play throughout in one Undo step.
#[gpui::test]
fn the_take_chooser_opens_its_menu_and_a_pick_plays_that_take_in_one_step(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (id, x, y) = first_head(&t, cx);
    let mut lanes = vec![];
    let tid = id.clone();
    // Each take in its own step, so each lane's number follows the one before (as recorded passes do).
    for n in 1..=3 {
        doc.update(cx, |d, cx| d.write("Record", cx, |e| {
            let l = e.add_lane(&tid, &format!("Take {n}"), "", "", false);
            e.add_clip(project::edit::NewClip { lane: Some(l.clone()), ..project::edit::NewClip::audio(&tid, 0.0, "b", 48000.0, "v") }, false);
            lanes.push(l);
        }));
    }
    cx.run_until_parked();
    let word = |cx: &mut VisualTestContext| t.read_with(cx, |t, cx| t.head_of(&id, cx).take);
    assert_eq!(word(cx).as_deref(), Some("1 of 3"));
    let io = t.read_with(cx, |t, _| t.data.painted.lock().unwrap().get(&id).map(|p| p.io)).expect("the header was painted");
    let take = io.take.expect("a 64 px track with takes shows the chooser");
    assert_eq!(Some(take), io.out.map(|o| o + crate::header::ROW), "on its own row under Output");
    click(cx, x + 40.0, y + take + 9.0, 1);
    let opened = t.read_with(cx, |t, _| t.ctx_menu.as_ref().map(|m| m.what.clone()));
    assert!(matches!(opened, Some(super::timeline_menu::Ctx::Takes { .. })), "the take menu opened: {opened:?}");
    let rows: Vec<(String, bool)> = t.update(cx, |t, cx| t.open_menu_items(cx)).unwrap().iter().filter_map(|i| match i {
        crate::kit::menu::MenuItem::Item { label, checked, .. } => Some((label.to_string(), *checked)),
        _ => None,
    }).collect();
    assert_eq!(rows, [("Take 1".into(), true), ("Take 2".into(), false), ("Take 3".into(), false), ("Show Takes".into(), false)]);
    let (tr, lane) = (id.clone(), lanes[1].clone());
    t.update(cx, |t, cx| { t.ctx_menu = None; t.use_take(&tr, &lane, cx); });
    cx.run_until_parked();
    assert_eq!(word(cx).as_deref(), Some("2 of 3"), "picked: take 2 plays");
    doc.update(cx, |d, cx| { d.undo(cx); });
    cx.run_until_parked();
    assert_eq!(word(cx).as_deref(), Some("1 of 3"), "one Undo step takes it back");
}

/// The scripts' `typing` word for the shell (`glance`): which value is being typed, or "no".
fn typing(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.read_with(cx, |s, cx| s.typing_glance(cx))
}
/// The middle of the element drawn with `selector` (`debug_selector`) in the window, if it is drawn.
fn middle(cx: &mut VisualTestContext, selector: &'static str) -> Option<(f32, f32)> {
    let b = cx.debug_bounds(selector)?;
    Some((f32::from(b.origin.x + b.size.width / 2.0), f32::from(b.origin.y + b.size.height / 2.0)))
}

/// Values are typed on double-click only (Leo 2026-12-04): a single click on the toolbar's tempo opens no field, the
/// double-click's second click does, and what is typed lands. The position and the loop's fields follow the same rule.
#[gpui::test]
fn the_toolbar_tempo_types_on_a_double_click_only(cx: &mut TestAppContext) {
    let (shell, _t, doc, cx, _dir) = open_shell(cx);
    let (x, y) = middle(cx, "tb-field-1").expect("the tempo is drawn");
    click(cx, x, y, 1);
    assert_eq!(typing(&shell, cx), "no", "a single click never types");
    click(cx, x, y, 2);
    assert_eq!(typing(&shell, cx), "bpm", "a double-click types the tempo");
    cx.simulate_input("97");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(typing(&shell, cx), "no");
    assert_eq!(doc.read_with(cx, |d, _| d.song.bpm), 97.0, "the typed tempo lands");
    for (sel, word) in [("tb-field-0", "position"), ("tb-field-3", "loopstart")] {
        let Some((x, y)) = middle(cx, sel) else { continue }; // the loop's fields show only with room
        click(cx, x, y, 1);
        assert_eq!(typing(&shell, cx), "no", "{sel}: a single click never types");
        click(cx, x, y, 2);
        assert_eq!(typing(&shell, cx), word, "{sel}: a double-click types");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
}

/// The info bar's Start of selected time: a single click opens no field, a double-click does.
#[gpui::test]
fn the_info_bars_selected_time_types_on_a_double_click_only(cx: &mut TestAppContext) {
    let (shell, _t, doc, cx, _dir) = open_shell(cx);
    let first = doc.read_with(cx, |d, _| d.song.tracks[0].id.clone());
    doc.update(cx, |d, cx| d.set_range(Some(crate::ranges::TimeRange { s: 0.0, e: 4.0 * project::PPQ, tracks: vec![first] }), cx));
    cx.run_until_parked();
    let (x, y) = middle(cx, "info-start").expect("Start is drawn");
    click(cx, x, y, 1);
    assert_eq!(typing(&shell, cx), "no", "a single click never types");
    click(cx, x, y, 2);
    assert_eq!(typing(&shell, cx), "start", "a double-click types the start");
}

// Tempo on Main (Leo 2026-12-05, like Live): no Tempo track; the song's tempo is Main's "Song Tempo" lane and the
// signatures a thin strip under the ruler, over the same stored map.

/// A ramp up at bar 9, a step down at bar 17 and a 7/8 bar at 13, saved in the project before it opens.
fn ramps(e: &mut EditDoc) {
    use project::edit::TempoPut;
    let bar = 4.0 * project::PPQ;
    e.ed.edit_tempo(&[TempoPut { id: None, tick: Some(8.0 * bar), bpm: Some(132.0), ramp: Some(true) }, TempoPut { id: None, tick: Some(16.0 * bar), bpm: Some(100.0), ramp: None }], &[]).unwrap();
    e.ed.edit_sigs(&[(None, 12.0, 7.0, 8)], &[]);
}
fn map_of(t: &Entity<Timeline>, cx: &mut VisualTestContext) -> Vec<(f64, f64, bool)> {
    t.read_with(cx, |t, cx| t.tempo_map(cx).unwrap().points.iter().map(|p| (p.tick, p.bpm, p.ramp)).collect())
}

#[gpui::test]
fn a_project_with_ramps_opens_with_the_same_tempo_map_and_no_tempo_row(cx: &mut TestAppContext) {
    let (_, t, _, cx, _dir) = open_shell_with(cx, ramps);
    let bar = 4.0 * project::PPQ;
    assert_eq!(map_of(&t, cx), vec![(8.0 * bar, 132.0, true), (16.0 * bar, 100.0, false)]);
    assert_eq!(t.read_with(cx, |t, cx| t.tempo_map(cx).unwrap().sigs.len()), 1);
    // The signatures take only their thin strip: hiding it lifts the tracks by just that, so no tempo row is there.
    let top = t.read_with(cx, |t, _| t.row_top(0));
    t.update(cx, |t, cx| t.toggle_sigs(cx));
    cx.run_until_parked();
    assert_eq!(top - t.read_with(cx, |t, _| t.row_top(0)), crate::tempo_track::SIG_H, "only the signature strip comes between the ruler and the tracks");
    t.update(cx, |t, cx| t.toggle_sigs(cx));
    cx.run_until_parked();
    // Song Tempo is not shown until it is picked, and it then sits on Main, not in a row of its own.
    assert!(t.read_with(cx, |t, cx| t.tempo_area(cx)).is_none());
    t.update(cx, |t, cx| t.toggle_tempo(cx));
    cx.run_until_parked();
    let (a, main) = t.read_with(cx, |t, cx| (t.tempo_area(cx).unwrap(), t.main_span().unwrap()));
    assert_eq!(a, (t.read_with(cx, |t, _| t.view.top()) + main.0, main.1), "Song Tempo is drawn over Main's row");
    assert_eq!(t.read_with(cx, |t, _| t.row_top(0)), top, "showing Song Tempo moves no track");
}

#[gpui::test]
fn a_double_click_on_mains_song_tempo_lane_adds_a_tempo_change(cx: &mut TestAppContext) {
    let (_, t, d, cx, _dir) = open_shell_with(cx, ramps);
    t.update(cx, |t, cx| t.toggle_tempo(cx));
    cx.run_until_parked();
    let before = map_of(&t, cx);
    // Halfway along bar 5 (before the ramp), in the middle of the lane's height.
    let (wx, wy) = t.read_with(cx, |t, cx| {
        let (ox, oy, _, _) = t.area.get();
        let (top, h) = t.tempo_area(cx).unwrap();
        let x = t.view.lanes_x() + ((4.5 * 4.0 - t.view.x_beats) * t.view.ppb) as f32;
        (ox + x, oy + top + h / 2.0)
    });
    dbl(cx, wx, wy);
    let after = map_of(&t, cx);
    assert_eq!(after.len(), before.len() + 1, "one change added: {after:?}");
    let new = after.iter().find(|p| !before.contains(p)).unwrap();
    assert!(new.0 > 0.0 && new.0 < 8.0 * 4.0 * project::PPQ, "it lands before the ramp, on the grid: {new:?}");
    // It's the song's map that changed, saved in the project (undo takes it back in one step).
    assert_eq!(d.read_with(cx, |d, _| d.song.tempo.as_ref().unwrap().points.len()), after.len());
}

#[gpui::test]
fn mains_lane_chooser_lists_song_tempo_even_before_main_has_a_node(cx: &mut TestAppContext) {
    // A new project's Main gets its node only when its fader first moves; its chooser still offers Song Tempo.
    let (_, t, _, cx, _dir) = open_shell(cx);
    t.read_with(cx, |t, cx| {
        let song = &t.doc.as_ref().unwrap().read(cx).song;
        assert!(crate::lanes::ops::main_node(song).is_none());
        let opts = crate::lanes::ops::options(song, crate::lanes::ops::main_key(song));
        assert!(opts.iter().any(|(k, l)| k == crate::tempo_track::LANE && l == "Song Tempo"), "{opts:?}");
        assert!(!opts.iter().any(|(k, _)| k == "pan"), "Main has no Pan lane");
    });
}

#[gpui::test]
fn a_click_on_mains_lane_chooser_opens_it_and_doesnt_just_select_main(cx: &mut TestAppContext) {
    let (_, t, _, cx, _dir) = open_shell(cx);
    t.update(cx, |t, cx| t.toggle_tempo(cx)); // automation shown, Main's chooser on Song Tempo
    cx.run_until_parked();
    let (wx, wy) = t.read_with(cx, |t, _| {
        let (ox, oy, _, _) = t.area.get();
        let (top, _) = t.main_span().unwrap();
        let (x, y) = crate::lanes::Lanes::main_picker_mid(t.view.top() + top);
        (ox + x, oy + y)
    });
    click(cx, wx, wy, 1);
    let open = t.read_with(cx, |t, cx| t.lanes.read(cx).menu_on().map(str::to_string));
    let key = t.read_with(cx, |t, cx| crate::lanes::ops::main_key(&t.doc.as_ref().unwrap().read(cx).song).to_string());
    assert_eq!(open.as_deref(), Some(key.as_str()), "Main's chooser opened");
}

/// A right-click on the Song Tempo line over Main's row opens the tempo menu (Main's other lanes have none yet).
#[gpui::test]
fn a_right_click_on_song_tempo_over_main_opens_the_tempo_menu(cx: &mut TestAppContext) {
    use super::timeline::timeline_menu::Ctx;
    let (_, t, _, cx, _dir) = open_shell_with(cx, ramps);
    t.update(cx, |t, cx| t.toggle_tempo(cx));
    cx.run_until_parked();
    let (wx, wy) = t.read_with(cx, |t, cx| {
        let (ox, oy, _, _) = t.area.get();
        let (top, h) = t.tempo_area(cx).unwrap();
        (ox + t.view.lanes_x() + 40.0, oy + top + h / 2.0)
    });
    let position = point(px(wx), px(wy));
    cx.simulate_event(MouseDownEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1 });
    cx.run_until_parked();
    let tempo = t.read_with(cx, |t, _| t.ctx_menu.as_ref().map(|m| matches!(m.what, Ctx::Tempo { .. })));
    assert_eq!(tempo, Some(true), "the tempo menu opened");
    let items = t.update(cx, |t, cx| t.open_menu_items(cx).unwrap());
    assert!(crate::kit::menu::find(&items, "Clear Tempo Changes").is_some(), "{:?}", crate::kit::menu::labels(&items));
}

/// CodeRabbit on PR 732: Song Tempo shown on a new project's Main (no node yet) stays shown after the first fader
/// move gives Main its node.
#[gpui::test]
fn song_tempo_on_a_new_main_stays_when_its_fader_first_moves(cx: &mut TestAppContext) {
    let (_, t, d, cx, _dir) = open_shell_with(cx, ramps);
    assert!(d.read_with(cx, |d, _| crate::lanes::ops::main_node(&d.song).is_none()), "Main has no node yet");
    t.update(cx, |t, cx| t.toggle_tempo(cx));
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, cx| t.tempo_area(cx).is_some()), "Song Tempo shows over Main");
    d.update(cx, |d, cx| d.write("Main Volume", cx, |e| e.set_master_volume(-3.0)));
    cx.run_until_parked();
    assert!(d.read_with(cx, |d, _| crate::lanes::ops::main_node(&d.song).is_some()), "the fader gave Main its node");
    assert!(t.read_with(cx, |t, cx| t.tempo_area(cx).is_some()), "Song Tempo still shows");
    // Undo takes Main's node away again, Redo brings it back: Song Tempo shows all along.
    d.update(cx, |d, cx| { d.undo(cx); });
    cx.run_until_parked();
    assert!(d.read_with(cx, |d, _| crate::lanes::ops::main_node(&d.song).is_none()), "Undo took the node away");
    assert!(t.read_with(cx, |t, cx| t.tempo_area(cx).is_some()), "Song Tempo shows after Undo");
    d.update(cx, |d, cx| { d.redo(cx); });
    cx.run_until_parked();
    assert!(d.read_with(cx, |d, _| crate::lanes::ops::main_node(&d.song).is_some()), "Redo brought it back");
    assert!(t.read_with(cx, |t, cx| t.tempo_area(cx).is_some()), "Song Tempo shows after Redo");
}

/// CodeRabbit on PR 732: with the lanes hidden (A), Delete leaves a picked tempo change alone: it can't be seen.
#[gpui::test]
fn delete_leaves_a_hidden_tempo_change_alone(cx: &mut TestAppContext) {
    let (_, t, _, cx, _dir) = open_shell_with(cx, ramps);
    t.update(cx, |t, cx| t.toggle_tempo(cx));
    cx.run_until_parked();
    let before = map_of(&t, cx);
    let id = t.read_with(cx, |t, cx| t.tempo_map(cx).unwrap().points.last().unwrap().id.clone());
    t.update(cx, |t, cx| { t.tempo_sel = Some(id); t.lanes.update(cx, |l, _| l.show = false); });
    cx.run_until_parked();
    assert!(!t.update(cx, |t, cx| t.tempo_delete_selected(cx)), "Delete doesn't take it");
    assert_eq!(map_of(&t, cx), before, "the map is as it was");
}

/// CodeRabbit on PR 732: Main's lane chooser open when its key changes (the first fader move, its Undo) closes.
#[gpui::test]
fn mains_open_chooser_closes_when_main_gets_its_node(cx: &mut TestAppContext) {
    let (_, t, d, cx, _dir) = open_shell(cx);
    t.update(cx, |t, cx| t.toggle_tempo(cx));
    cx.run_until_parked();
    let (wx, wy) = t.read_with(cx, |t, _| {
        let (ox, oy, _, _) = t.area.get();
        let (top, _) = t.main_span().unwrap();
        let (x, y) = crate::lanes::Lanes::main_picker_mid(t.view.top() + top);
        (ox + x, oy + y)
    });
    click(cx, wx, wy, 1);
    assert_eq!(t.read_with(cx, |t, cx| t.lanes.read(cx).menu_on().map(str::to_string)).as_deref(), Some("main"), "open under \"main\"");
    d.update(cx, |d, cx| d.write("Main Volume", cx, |e| e.set_master_volume(-3.0)));
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, cx| t.lanes.read(cx).menu_on().is_none()), "it closed when Main got its node");
}

/// CodeRabbit on PR 732: Song Tempo hidden (A) during a drag of a tempo change: the drag ends, nothing is written.
#[gpui::test]
fn hiding_song_tempo_mid_drag_drops_the_drag(cx: &mut TestAppContext) {
    let (_, t, _, cx, _dir) = open_shell_with(cx, ramps);
    t.update(cx, |t, cx| t.toggle_tempo(cx));
    cx.run_until_parked();
    let before = map_of(&t, cx);
    let (x, y) = t.read_with(cx, |t, cx| {
        let m = t.tempo_map(cx).unwrap();
        let (top, h) = t.tempo_area(cx).unwrap();
        let p = m.points.first().unwrap();
        (t.x_of_tick(p.tick), crate::tempo_track::y_of(p.bpm, t.tempo_range(&m), top, h))
    });
    cx.update(|w, cx| t.update(cx, |t, cx| t.tempo_down(x, y, false, 1, w, cx)));
    t.update(cx, |t, cx| t.tempo_move(x, y - 20.0, false, cx));
    assert!(t.read_with(cx, |t, _| t.tempo_drag.is_some()), "dragging");
    t.update(cx, |t, cx| t.lanes.update(cx, |l, _| l.show = false));
    t.update(cx, |t, cx| { t.tempo_move(x, y - 40.0, false, cx); t.tempo_up(cx); });
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, _| t.tempo_drag.is_none()), "the drag ended");
    assert_eq!(map_of(&t, cx), before, "nothing moved");
}

/// CodeRabbit on PR 733: a timeline header's drop-down (no Control round it) closes on Tab as on Esc, and either way
/// the keys go back to the timeline that had them.
#[gpui::test]
fn a_header_drop_down_closes_on_tab_and_esc_and_gives_the_keys_back(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    let (id, x, y) = first_head(&t, cx);
    let out = t.read_with(cx, |t, _| t.data.painted.lock().unwrap().get(&id).map(|p| p.io.out)).flatten().expect("Output shows");
    for key in ["tab", "escape"] {
        let f = t.read_with(cx, |t, _| t.focus.clone());
        cx.update(|w, cx| w.focus(&f, cx));
        click(cx, x + 40.0, y + out + 9.0, 1);
        assert!(t.read_with(cx, |t, _| t.ctx_menu.is_some()), "the Output menu opened");
        assert!(!cx.update(|w, _| f.is_focused(w)), "the open menu has the keys");
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        assert!(t.read_with(cx, |t, _| t.ctx_menu.is_none()), "{key} closed it");
        assert!(cx.update(|w, _| f.is_focused(w)), "after {key} the timeline has the keys again");
    }
}

/// The window going behind mid-drag (its mouse-up goes to another app): the drag ends as on Esc, the tempo from before
/// it, its Undo step closed, the pointer back (CodeRabbit on #737).
#[gpui::test]
fn the_window_going_behind_mid_drag_ends_the_drag(cx: &mut TestAppContext) {
    use super::timeline::timeline_toolbar::Field;
    use super::timeline::timeline_value_drag::Bit;
    let (_shell, t, d, cx, _dir) = open_shell(cx);
    let bpm = |cx: &mut VisualTestContext| t.read_with(cx, |t, cx| t.tb_text(Field::Bpm, cx));
    let before = bpm(cx);
    t.update(cx, |t, cx| { t.tb_press(Field::Bpm, Bit::Whole, 100.0, 100.0, cx); t.tb_drag_move(100.0, 60.0, false, cx); });
    crate::kit::value::scrub_pointer(true);
    cx.run_until_parked();
    assert_ne!(bpm(cx), before, "the drag moved the tempo");
    assert!(d.read_with(cx, |d, _| d.edit.ed.undo.holding()), "one Undo step while it is held");
    cx.update(|w, _| w.activate_window());
    _shell.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(cx.update(|w, _| w.is_window_active()), "the window in front");
    cx.deactivate_window();
    // The next frame sees the window behind.
    _shell.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, _| t.tb.vdrag.is_none()), "the drag ended");
    assert_eq!(bpm(cx), before, "the tempo from before the drag");
    assert!(!d.read_with(cx, |d, _| d.edit.ed.undo.holding()), "its Undo step closed");
    assert!(!crate::kit::value::pointer_hidden(), "the pointer back");
}

/// The tempo map as words: the opening tempo and signature, every tempo point (ramps marked) and signature change.
fn map_words(d: &Entity<Doc>, cx: &mut VisualTestContext) -> String {
    d.read_with(cx, |d, _| d.song.tempo.as_ref().map(|m| format!("{} {:?} {:?} {:?}", m.bpm0, m.sig0, m.points, m.sigs)).unwrap_or_default())
}

/// A signature drag with a later signature change (CodeRabbit on #737): the change in force at the playhead takes it,
/// not the opening signature.
#[gpui::test]
fn a_signature_drag_changes_the_signature_in_force_at_the_playhead(cx: &mut TestAppContext) {
    use super::timeline::timeline_toolbar::Field;
    use super::timeline::timeline_value_drag::Bit;
    let (_shell, t, d, cx, _dir) = open_shell(cx);
    d.update(cx, |d, cx| { d.write("Time Signature Change", cx, |e| e.edit_sigs(&[(None, 4.0, 3.0, 4)], &[])); });
    // The playhead in bar 7 (0-based 6): past the change at bar 5 (0-based 4).
    let at = d.read_with(cx, |d, _| d.song.tempo.as_ref().unwrap().tick_of_bar(6.0)) / project::PPQ;
    t.update(cx, |t, cx| { t.relocate(at); t.tb_press(Field::Sig, Bit::Num, 100.0, 100.0, cx); t.tb_drag_move(100.0, 76.0, false, cx); t.tb_drag_up_for_test(cx); });
    let (sig0, sigs) = d.read_with(cx, |d, _| { let m = d.song.tempo.as_ref().unwrap(); (m.sig0, m.sigs.iter().map(|s| (s.bar, s.n, s.d)).collect::<Vec<_>>()) });
    assert_eq!(sig0, (4, 4), "the opening signature stays");
    assert_eq!(sigs.len(), 1, "no new change");
    assert_eq!((sigs[0].0, sigs[0].2), (4.0, 4), "the change stays on its bar");
    assert!(sigs[0].1 > 3, "the change in force took the drag: {sigs:?}");
}

/// A signature drag edits the change it pressed on for the whole drag (CodeRabbit on #737): an earlier step can move bar
/// lines so that a later change is in force at the playhead, but that change stays as it was.
#[gpui::test]
fn a_signature_drag_keeps_the_change_it_started_on(cx: &mut TestAppContext) {
    use super::timeline::timeline_toolbar::Field;
    use super::timeline::timeline_value_drag::Bit;
    let (_shell, t, d, cx, _dir) = open_shell(cx);
    // 4/4, 3/4 at bar 4 (0-based), 5/4 at bar 8; the playhead at beat 22 is in the 3/4 stretch.
    d.update(cx, |d, cx| { d.write("Time Signature Change", cx, |e| e.edit_sigs(&[(None, 4.0, 3.0, 4), (None, 8.0, 5.0, 4)], &[])); });
    let step = editor_core::value_drag::PX_PER_STEP;
    t.update(cx, |t, cx| {
        t.relocate(22.0);
        t.tb_press(Field::Sig, Bit::Num, 100.0, 100.0, cx);
        // Down a step at a time: at 1/4 the bar lines before the playhead shrink and 5/4 is in force at beat 22.
        for k in 1..=4 { t.tb_drag_move(100.0, 100.0 + step * k as f32 + 1.0, false, cx); }
        t.tb_drag_up_for_test(cx);
    });
    let sigs = d.read_with(cx, |d, _| d.song.tempo.as_ref().unwrap().sigs.iter().map(|s| (s.bar, s.n, s.d)).collect::<Vec<_>>());
    assert_eq!(sigs, vec![(4.0, 1, 4), (8.0, 5, 4)], "only the change at bar 4 took the drag");
}

/// Esc in a tempo drag inside a ramp (CodeRabbit on #737): the drag's step is taken back whole, the ramp exactly as it
/// was, and Redo doesn't offer the canceled drag.
#[gpui::test]
fn esc_in_a_tempo_drag_inside_a_ramp_puts_the_map_back_exactly(cx: &mut TestAppContext) {
    use super::timeline::timeline_toolbar::Field;
    use super::timeline::timeline_value_drag::Bit;
    let (_shell, t, d, cx, _dir) = open_shell(cx);
    d.update(cx, |d, cx| { d.write("Add Tempo Change", cx, |e| { let _ = e.edit_tempo(&[project::edit::TempoPut { tick: Some(16.0 * project::PPQ), bpm: Some(140.0), ramp: Some(true), ..Default::default() }], &[]); }); });
    let before = map_words(&d, cx);
    t.update(cx, |t, cx| { t.relocate(8.0); t.tb_press(Field::Bpm, Bit::Whole, 100.0, 100.0, cx); t.tb_drag_move(100.0, 60.0, false, cx); });
    cx.run_until_parked();
    assert_ne!(map_words(&d, cx), before, "the drag moved the tempo");
    t.update(cx, |t, cx| t.cancel_drags(cx));
    cx.run_until_parked();
    assert_eq!(map_words(&d, cx), before, "the map exactly as before");
    assert!(!d.read_with(cx, |d, _| d.edit.ed.undo.holding()), "no step held");
    assert!(!d.read_with(cx, |d, _| d.edit.ed.undo.can_redo()), "Redo doesn't offer the canceled drag");
    assert_eq!(d.read_with(cx, |d, _| d.edit.ed.undo.next(false)), Some("Add Tempo Change".to_string()), "Undo's next is the step before the drag");
}

/// Rec 7 (Leo 2026-12-05, "do recs"): a held tempo drag shows and plays each step without writing it (each write read
/// the whole song again, 14-18 ms a step on a real project): the project, its hidden copy and Undo are untouched until
/// the let-go, which writes the last value as one "Tempo" step. Undo takes it back whole.
#[gpui::test]
fn a_tempo_drag_writes_once_at_the_let_go(cx: &mut TestAppContext) {
    use super::timeline::timeline_toolbar::Field;
    use super::timeline::timeline_value_drag::Bit;
    let (_shell, t, d, cx, _dir) = open_shell(cx);
    let written = |cx: &mut VisualTestContext| d.read_with(cx, |d, _| d.edit.song().tempo.as_ref().map(|m| m.bpm0).unwrap());
    let before = written(cx);
    let step = editor_core::value_drag::PX_PER_STEP;
    t.update(cx, |t, cx| { t.tb_press(Field::Bpm, Bit::Whole, 100.0, 100.0, cx); for k in 1..=5 { t.tb_drag_move(100.0, 100.0 - step * k as f32 - 1.0, false, cx); } });
    cx.run_until_parked();
    let shown = t.read_with(cx, |t, cx| t.tb_text(Field::Bpm, cx));
    assert_ne!(shown, format!("{before:.2} BPM"), "the drag shows its tempo");
    assert_eq!(written(cx), before, "nothing written mid-drag");
    assert!(!d.read_with(cx, |d, _| d.edit.dirty), "nothing to save mid-drag");
    t.update(cx, |t, cx| t.tb_drag_up_for_test(cx));
    cx.run_until_parked();
    assert_eq!(format!("{:.2} BPM", written(cx)), shown, "the let-go writes what the drag showed");
    assert_eq!(t.read_with(cx, |t, cx| t.tb_text(Field::Bpm, cx)), shown);
    assert_eq!(d.read_with(cx, |d, _| d.edit.ed.undo.next(false)), Some("Tempo".to_string()), "one Tempo step");
    d.update(cx, |d, cx| { d.undo(cx); });
    assert_eq!(written(cx), before, "Undo takes the whole drag back");
}

/// Rec 7's fallback: with a Time track a tempo change moves its clips, so each step of the drag is written as before
/// (still one Undo step).
#[gpui::test]
fn a_tempo_drag_with_a_time_track_writes_each_step(cx: &mut TestAppContext) {
    use super::timeline::timeline_toolbar::Field;
    use super::timeline::timeline_value_drag::Bit;
    let (_shell, t, d, cx, _dir) = open_shell(cx);
    let id = d.read_with(cx, |d, _| d.song.tracks[0].id.clone());
    d.update(cx, |d, cx| { d.write("Timebase", cx, |e| e.set_timebase(std::slice::from_ref(&id), "time")); });
    let written = |cx: &mut VisualTestContext| d.read_with(cx, |d, _| d.edit.song().tempo.as_ref().map(|m| m.bpm0).unwrap());
    let before = written(cx);
    t.update(cx, |t, cx| { t.tb_press(Field::Bpm, Bit::Whole, 100.0, 100.0, cx); t.tb_drag_move(100.0, 60.0, false, cx); });
    cx.run_until_parked();
    assert_ne!(written(cx), before, "written mid-drag: the Time track's clips keep their time");
    t.update(cx, |t, cx| t.tb_drag_up_for_test(cx));
    d.update(cx, |d, cx| { d.undo(cx); });
    assert_eq!(written(cx), before, "one Undo step");
}

/// Rec 9 (Leo 2026-12-05, "do recs"): a held drag's steps don't each write the hidden copy (20 ms behind the window
/// a step on a real project): the copy is written once, at the let-go.
#[gpui::test]
fn a_held_drag_writes_the_hidden_copy_once_at_the_let_go(cx: &mut TestAppContext) {
    use super::timeline::timeline_toolbar::Field;
    use super::timeline::timeline_value_drag::Bit;
    let (_shell, t, d, cx, _dir) = open_shell(cx);
    let copy = d.read_with(cx, |d, _| editor_core::edit::unsaved_path(&d.edit.path));
    let _ = std::fs::remove_file(&copy);
    let step = editor_core::value_drag::PX_PER_STEP;
    t.update(cx, |t, cx| t.tb_press(Field::Sig, Bit::Num, 100.0, 100.0, cx));
    for k in 1..=3 {
        t.update(cx, |t, cx| t.tb_drag_move(100.0, 100.0 - step * k as f32 - 1.0, false, cx));
        cx.run_until_parked();
        assert!(d.read_with(cx, |d, _| d.edit.dirty), "step {k}: its edit waits for the let-go");
        assert!(!copy.exists(), "step {k}: no copy written");
    }
    t.update(cx, |t, cx| t.tb_drag_up_for_test(cx));
    cx.run_until_parked();
    assert!(!d.read_with(cx, |d, _| d.edit.dirty), "the let-go wrote it");
    let look = copy.with_file_name("Copy.togeda");
    std::fs::copy(&copy, &look).unwrap();
    let back = EditDoc::open(&look, "gpui").unwrap().song().tempo.as_ref().unwrap().sig0;
    assert_eq!(back, d.read_with(cx, |d, _| d.song.tempo.as_ref().unwrap().sig0), "the copy has the last step");
}

/// Leo 2026-12-05, "make right clicks menu ours too": a track header's right-click menu takes the keys: Down lights a
/// row, Esc closes it and the timeline has the keys again.
#[gpui::test]
fn a_headers_right_click_menu_takes_the_keys(cx: &mut TestAppContext) {
    let (_, t, d, cx, _dir) = open_shell(cx);
    let (_, x, y) = first_head(&t, cx);
    let position = point(px(x + 40.0), px(y + 6.0));
    cx.simulate_event(MouseDownEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1 });
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, _| t.ctx_menu.is_some()), "the track menu opened");
    let f = t.read_with(cx, |t, _| t.focus.clone());
    assert!(!cx.update(|w, _| f.is_focused(w)), "the menu has the keys");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, _| t.ctx_menu.is_none()), "Esc closed it");
    assert!(cx.update(|w, _| f.is_focused(w)), "the timeline has the keys again");
    // Down and Return run a row (Up and Down pick tracks in the timeline: not while the menu is open).
    let open = |cx: &mut VisualTestContext| {
        cx.simulate_event(MouseDownEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
        cx.simulate_event(MouseUpEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1 });
        cx.run_until_parked();
    };
    open(cx);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    // The second row after Track Color is Solo Safe (#919: the header's menu has it in every key set).
    assert_eq!(d.read_with(cx, |d, _| d.last_step.clone()).as_deref(), Some("Solo Safe"), "the second row ran");
    // A typed letter goes to its row (S is a tool in the timeline: not while the menu is open): the first S row.
    open(cx);
    cx.simulate_keystrokes("s enter");
    cx.run_until_parked();
    assert_eq!(d.read_with(cx, |d, _| d.last_step.clone()).as_deref(), Some("Solo Safe Off"), "S's row ran");
}

/// Inputs audit 10a, 17a (Leo 2026-12-05): the tempo box opens over the whole number, and a tempo it can't read keeps
/// it open, its words selected and its edge red, the reason in the info bar; a good one then lands and closes it.
#[gpui::test]
fn the_tempo_box_covers_the_number_and_a_bad_tempo_keeps_it_open(cx: &mut TestAppContext) {
    use super::timeline::timeline_toolbar::Field;
    let (_shell, t, _d, cx, _dir) = open_shell(cx);
    let bpm = |cx: &mut VisualTestContext| t.read_with(cx, |t, cx| t.tb_text(Field::Bpm, cx));
    let before = bpm(cx);
    t.update_in(cx, |t, window, cx| t.tb_open(Field::Bpm, window, cx));
    cx.run_until_parked();
    let shown_w = cx.update(|window, _| crate::kit::toggle::text_w(window, before.trim_end_matches(" BPM"), crate::kit::theme::T_XS));
    assert!(t.read_with(cx, |t, _| t.tb.edit_w) >= shown_w - 0.5, "the box is at least the number's width (was 18 pt)");
    cx.simulate_input("abc");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let field = t.read_with(cx, |t, _| t.tb.edit.as_ref().map(|(_, f)| f.clone())).expect("a bad tempo keeps the box open");
    assert!(field.read_with(cx, |f, _| f.error.is_some()), "its edge says it was refused");
    assert_eq!(cx.update(|_, cx| cx.global::<crate::info::Info>().text().to_string()), "Type a tempo in BPM.", "the reason in the info bar");
    assert_eq!(bpm(cx), before, "nothing written");
    cx.simulate_input("100");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, _| t.tb.edit.is_none()), "a good tempo closes it");
    assert!(bpm(cx).starts_with("100.00"), "and lands: {}", bpm(cx));
    assert_eq!(cx.update(|_, cx| cx.global::<crate::info::Info>().text().to_string()), "", "the reason goes with it");
}

/// Inputs audit 11a, 13a (Leo 2026-12-05): a single click on a header volume box picks it (the ring, ↑/↓ step it, Esc
/// gives the arrows back); a double-click types in the box's own rect, its words centered.
#[gpui::test]
fn a_click_picks_a_volume_box_and_the_arrows_step_it(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (id, x, y) = first_head(&t, cx);
    cx.update(|_, cx| crate::mixer::write_volume(&doc, &id, -6.0, cx));
    cx.run_until_parked();
    let v = crate::header::vol();
    let (bx, by) = (x + v.0 + v.2 / 2.0, y + v.1 + v.3 / 2.0);
    let vol = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks.iter().find(|x| x.id == id).map(|x| x.volume_db));
    click(cx, bx, by, 1);
    assert_eq!(t.read_with(cx, |t, _| t.box_picked.clone()), Some((id.clone(), false)), "a single click picks it");
    cx.simulate_keystrokes("up");
    assert_eq!(vol(cx), Some(-5.9), "↑ steps the value, not the track selection");
    cx.simulate_keystrokes("shift-down");
    assert_eq!(vol(cx), Some(-6.9));
    cx.simulate_keystrokes("escape");
    assert!(t.read_with(cx, |t, _| t.box_picked.is_none()), "Esc gives the arrows back");
    click(cx, bx, by, 1);
    click(cx, bx, by, 2);
    let f = t.read_with(cx, |t, _| t.box_typing.as_ref().map(|b| b.field.clone())).expect("a double-click types");
    let (inline, center) = f.read_with(cx, |f, _| (f.inline.map(|i| i.h), f.center));
    assert_eq!(inline, Some(v.3), "the box's own height");
    assert!(center, "its words centered as the box shows them");
}

/// Inputs audit 15a (Leo 2026-12-05): a double-click on a clip's name bar renames it there, as Live and Pro Tools.
#[gpui::test]
fn a_double_click_on_a_clip_name_bar_renames_it(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    t.update(cx, |t, cx| { t.view.x_beats = 0.0; cx.notify(); });
    cx.run_until_parked();
    let (cid, cx0, cy0) = t.read_with(cx, |t, _| {
        let (ox, oy, _, _) = t.area.get();
        let (row, c) = t.data.project.tracks.iter().enumerate().find_map(|(i, tr)| tr.clips.first().map(|c| (i, c.clone()))).unwrap();
        let x = ox + t.view.lanes_x() + ((c.start_beats - t.view.x_beats) * t.view.ppb) as f32 + 12.0;
        (c.id.clone(), x, oy + t.row_top(row) + editor_core::edit::NAME_H / 2.0)
    });
    dbl(cx, cx0, cy0);
    assert!(t.read_with(cx, |t, _| t.head_naming.as_ref().is_some_and(|n| n.clip.as_ref().is_some_and(|c| c.0 == cid))), "the name bar's field opened");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Hook");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let name = t.read_with(cx, |t, _| t.data.project.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == cid).map(|c| c.name.clone()));
    assert_eq!(name.as_deref(), Some("Hook"));
}

/// Inputs audit 18a (Leo 2026-12-05): in the Export sheet Tab walks on from File name to the sheet's other controls
/// (it stayed on File name: segments, ticks and buttons had no keyboard stop with Keyboard Navigation off).
#[gpui::test]
fn tab_walks_the_export_sheet(cx: &mut TestAppContext) {
    let (shell, t, _d, cx, _dir) = open_shell(cx);
    let h = t.read_with(cx, |t, _| t.focus.clone());
    cx.update(|window, cx| window.focus(&h, cx));
    cx.dispatch_action(crate::commands::Export);
    cx.run_until_parked();
    assert!(shell.read_with(cx, |s, _| s.sheet.is_some()), "the Export sheet is open");
    let mut seen = vec![];
    for _ in 0..4 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        seen.push(cx.update(|window, cx| window.focused(cx)).expect("something has the keyboard"));
    }
    seen.dedup();
    assert!(seen.len() >= 3, "Tab goes past File name to the sheet's other controls ({} stops)", seen.len());
}

/// Inputs audit 19a (Leo 2026-12-05): Tab keeps a number that was typed, as Return does, then moves on (Clip View's
/// Start kept a raw, unsaved "7").
#[gpui::test]
fn tab_commits_a_typed_number_field(cx: &mut TestAppContext) {
    use crate::kit::field::{FieldEvent, TextField};
    struct Two { a: Entity<TextField>, b: Entity<TextField>, got: Vec<String> }
    impl Render for Two {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div().child(self.a.clone()).child(self.b.clone()) }
    }
    cx.update(|cx| { kit::init(cx); crate::info::Info::init(cx); });
    let (view, cx) = cx.add_window_view(|_, cx| {
        let a = cx.new(|cx| { let mut f = TextField::number(cx); f.set_text("5.1.1", cx); f });
        let b = cx.new(|cx| { let mut f = TextField::number(cx); f.set_text("1.0.0", cx); f });
        cx.subscribe(&a, |this: &mut Two, _, ev: &FieldEvent, _| if let FieldEvent::Submit(s) = ev { this.got.push(s.clone()); }).detach();
        Two { a, b, got: vec![] }
    });
    let (a, b) = view.read_with(cx, |v, _| (v.a.clone(), v.b.clone()));
    let ha = a.read_with(cx, |f, cx| gpui::Focusable::focus_handle(f, cx));
    cx.update(|window, cx| window.focus(&ha, cx));
    a.update(cx, |f, cx| f.select_whole(cx));
    cx.simulate_input("7");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.got.clone()), vec!["7".to_string()], "Tab kept the typed 7");
    let hb = b.read_with(cx, |f, cx| gpui::Focusable::focus_handle(f, cx));
    assert!(cx.update(|window, _| hb.is_focused(window)), "and moved on to the next field");
}

/// Leo 2026-12-07 ("delete track just delete key", "make one track always there"): a track picked by its header goes on
/// Cmd+R with Live keys renames what is picked: a track picked by its header opens its name (Leo 2026-12-07).
#[gpui::test]
fn cmd_r_renames_a_picked_track(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    cx.run_until_parked();
    let first = doc.read_with(cx, |d, _| d.song.tracks[0].id.clone());
    t.update(cx, |t, cx| { let y = t.row_top(0) + 20.0; assert!(t.header_body_down(y, false, false, cx)); t.reorder = None; });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-r");
    cx.run_until_parked();
    assert!(t.read_with(cx, |t, _| t.head_naming.as_ref().is_some_and(|n| n.track == first && n.clip.is_none())), "the track's name opens");
}

/// Delete, as in Live; clips picked go first and a second Delete doesn't take their track; the last track stays.
#[gpui::test]
fn delete_takes_a_picked_track_and_the_last_track_stays(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    t.update(cx, |t, cx| { t.view.x_beats = 0.0; cx.notify(); });
    cx.run_until_parked();
    let tracks = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks.iter().map(|t| t.id.clone()).collect::<Vec<_>>());
    let n = tracks(cx).len();
    assert!(n >= 2);
    // A clip picked: Delete takes the clip, and Delete again leaves its track.
    let (cid, cx0, cy0) = t.read_with(cx, |t, _| {
        let (ox, oy, _, _) = t.area.get();
        let (row, c) = t.data.project.tracks.iter().enumerate().find_map(|(i, tr)| tr.clips.first().map(|c| (i, c.clone()))).unwrap();
        let x = ox + t.view.lanes_x() + ((c.start_beats - t.view.x_beats) * t.view.ppb) as f32 + 12.0;
        (c.id.clone(), x, oy + t.row_top(row) + editor_core::edit::NAME_H / 2.0)
    });
    click(cx, cx0, cy0, 1);
    assert!(t.read_with(cx, |t, _| t.sel.ids().contains(&cid)));
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert!(doc.read_with(cx, |d, _| d.song.clips.iter().all(|c| c.id != cid)), "the clip went");
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(tracks(cx).len(), n, "its track stays");
    // A header picked: Delete takes the track.
    let pick = |row: usize, cx: &mut VisualTestContext| {
        t.update(cx, |t, cx| { let y = t.row_top(row) + 20.0; assert!(t.header_body_down(y, false, false, cx)); t.reorder = None; });
        cx.run_until_parked();
    };
    let first = tracks(cx)[0].clone();
    pick(0, cx);
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert!(!tracks(cx).contains(&first), "the picked track went");
    assert_eq!(tracks(cx).len(), n - 1);
    // Down to one: the last track stays, and says why.
    while tracks(cx).len() > 1 { pick(0, cx); cx.simulate_keystrokes("backspace"); cx.run_until_parked(); }
    pick(0, cx);
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(tracks(cx).len(), 1, "a project keeps one track");
    assert!(t.read_with(cx, |t, _| t.shared.status.lock().unwrap().contains("keeps one track")));
    assert!(t.read_with(cx, |t, cx| t.menu_disabled(cx).contains(&"Delete Track")), "the menu greys Delete Track");
}

/// Leo 2026-12-07 ("duplicate track cmdd?"): Cmd+D on a track picked by its header copies the track, as in Live; with
/// a clip picked it copies the clip.
#[gpui::test]
fn cmd_d_copies_a_picked_track_and_a_picked_clip(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    t.update(cx, |t, cx| { t.view.x_beats = 0.0; cx.notify(); });
    cx.run_until_parked();
    let tracks = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks.len());
    let n = tracks(cx);
    let (row, cx0, cy0) = t.read_with(cx, |t, _| {
        let (ox, oy, _, _) = t.area.get();
        let (row, c) = t.data.project.tracks.iter().enumerate().find_map(|(i, tr)| tr.clips.first().map(|c| (i, c.clone()))).unwrap();
        let x = ox + t.view.lanes_x() + ((c.start_beats - t.view.x_beats) * t.view.ppb) as f32 + 12.0;
        (row, x, oy + t.row_top(row) + editor_core::edit::NAME_H / 2.0)
    });
    click(cx, cx0, cy0, 1);
    let before: Vec<String> = doc.read_with(cx, |d, _| d.song.clips.iter().map(|c| c.id.clone()).collect());
    cx.simulate_keystrokes("cmd-d");
    cx.run_until_parked();
    assert_eq!(tracks(cx), n, "a picked clip is copied, not its track");
    assert!(t.read_with(cx, |t, _| t.sel.ids().iter().any(|id| !before.contains(id))), "the copy is a new clip, picked");
    t.update(cx, |t, cx| { let y = t.row_top(row) + 20.0; assert!(t.header_body_down(y, false, false, cx)); t.reorder = None; });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-d");
    cx.run_until_parked();
    assert_eq!(tracks(cx), n + 1, "the picked track is copied");
    assert!(t.read_with(cx, |t, _| t.shared.status.lock().unwrap().starts_with("Duplicated")));
}

/// #893: a click on the piano roll's empty grid is where Play starts while stopped (at the nearest grid line), with
/// the insert line there on the clip's track, as a click on the tracks; a box drawn there starts Play at its start.
#[gpui::test]
fn a_click_on_the_rolls_empty_grid_is_where_play_starts(cx: &mut TestAppContext) {
    let (t, doc, roll, id, cx, _dir) = open_riff(cx);
    let q = project::PPQ;
    let (track, start) = doc.read_with(cx, |d, _| { let c = d.song.clips.iter().find(|c| c.id == id).unwrap(); (c.span.t.clone(), c.span.s) });
    let (origin, g) = roll.read_with(cx, |r, _| r.placed_for_tests());
    // A row with no note of the riff's on it.
    let riff = riff_pitches(&doc, &id, cx);
    let shown = |p: i64| g.y(p).is_some_and(|y| y >= editor_core::roll::layout::RULER && y + g.row <= g.grid_bottom());
    let p = g.list.iter().map(|p| *p as i64).find(|p| shown(*p) && !riff.contains(p)).expect("an empty row in view");
    let y = origin.1 + g.y(p).unwrap() + g.row / 2.0;
    let at = |tick: f64| origin.0 + g.x(tick);
    assert_ne!(t.read_with(cx, |t, _| t.play_from), Some((start + 2.0 * q) / q), "not there before the click");
    click(cx, at(start + 2.0 * q + 20.0), y, 1);
    assert_eq!(t.read_with(cx, |t, _| t.play_from), Some((start + 2.0 * q) / q), "Play starts at the grid line by the click");
    let ins = doc.read_with(cx, |d, _| d.insert.clone()).expect("the insert line is there");
    assert_eq!((ins.tick, ins.track.as_str()), (start + 2.0 * q, track.as_str()), "on the clip's track");
    // A box over empty grid: its time is selected and Play starts at its start.
    let (x0, x1) = (at(start + 1.0 * q), at(start + 3.0 * q));
    cx.simulate_mouse_down(point(px(x0), px(y)), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(px(x1), px(y)), Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(point(px(x1), px(y)), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let r = doc.read_with(cx, |d, _| d.range.clone()).expect("the box's time is selected");
    assert_eq!(t.read_with(cx, |t, _| t.play_from), Some(r.s / q), "Play starts at the box's start");
}

/// #896: a right-click on the headers' column under the last track offers New Audio Track and New MIDI Track, with
/// their keys, and they add the track.
#[gpui::test]
fn a_right_click_under_the_track_headers_adds_a_track(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    cx.simulate_resize(gpui::size(px(1400.), px(1200.))); // ds-ok: a test's own layout, tall enough for room under the tracks
    cx.run_until_parked();
    let (x, y) = t.read_with(cx, |t, _| {
        let (ox, oy, _, _) = t.area.get();
        let (top, h) = t.data.rows.drop_zone(t.view.y_px, t.avail_h()).expect("room under the last track");
        (ox + 20.0, oy + t.view.top() + top + h / 2.0)
    });
    let position = point(px(x), px(y));
    cx.simulate_event(MouseDownEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { button: MouseButton::Right, position, modifiers: Modifiers::default(), click_count: 1 });
    cx.run_until_parked();
    let items = t.update(cx, |t, cx| t.open_menu_items(cx)).expect("a menu opens there");
    assert_eq!(crate::kit::menu::labels(&items), vec!["New Audio Track", "New MIDI Track"]);
    for it in &items {
        if let crate::kit::menu::MenuItem::Item { label, key, .. } = it { assert!(key.is_some(), "{label} shows its key"); }
    }
    let midi = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks.iter().filter(|x| x.midi).count());
    let before = midi(cx);
    let (_, act) = crate::kit::menu::find(&items, "New MIDI Track").unwrap();
    cx.update(|window, cx| act(window, cx));
    cx.run_until_parked();
    assert_eq!(midi(cx), before + 1, "a MIDI track");
}

/// A project opens with its top track selected and no unsaved edits.
#[gpui::test]
fn a_project_opens_with_its_first_track_selected(cx: &mut TestAppContext) {
    let (_t, doc, cx, _dir) = open(cx);
    let (sel, first, unsaved) = doc.read_with(cx, |d, _| {
        (
            d.selected_track.clone(),
            d.song.tracks[0].id.clone(),
            d.unsaved(),
        )
    });
    assert_eq!(sel, Some(first), "the top track is selected on open");
    assert!(
        !unsaved,
        "opening selects the track without marking the project unsaved"
    );
}

/// Pressing Delete right after opening a project leaves every track and the selection alone.
#[gpui::test]
fn delete_right_after_open_deletes_no_track(cx: &mut TestAppContext) {
    let (_t, doc, cx, _dir) = open(cx);
    let before = doc.read_with(cx, |d, _| (d.song.tracks.len(), d.selected_track.clone()));
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    let after = doc.read_with(cx, |d, _| (d.song.tracks.len(), d.selected_track.clone()));
    assert_eq!(after, before, "Delete right after open takes no track");
}

/// Deleting a picked track selects the track above it, or the one below when the top track goes.
#[gpui::test]
fn deleting_the_selected_track_selects_the_one_above(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let tracks = |cx: &mut VisualTestContext| {
        doc.read_with(cx, |d, _| {
            d.song
                .tracks
                .iter()
                .map(|t| t.id.clone())
                .collect::<Vec<_>>()
        })
    };
    let sel = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.selected_track.clone());
    let pick = |row: usize, cx: &mut VisualTestContext| {
        t.update(cx, |t, cx| {
            let y = t.row_top(row) + 20.0;
            assert!(t.header_body_down(y, false, false, cx));
            t.reorder = None;
        });
        cx.run_until_parked();
    };
    let old = tracks(cx);
    assert!(
        old.len() >= 3,
        "the fixture has at least three tracks: {old:?}"
    );
    pick(1, cx);
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert!(!tracks(cx).contains(&old[1]), "track 1 went");
    assert_eq!(
        sel(cx).as_deref(),
        Some(old[0].as_str()),
        "deleting track 1 selects track 0 above it"
    );
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(
        tracks(cx).len(),
        old.len() - 1,
        "a second Delete without picking a header takes no track"
    );
    pick(0, cx);
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    let now = tracks(cx);
    assert!(!now.contains(&old[0]), "track 0 went");
    assert_eq!(
        sel(cx).as_deref(),
        Some(now[0].as_str()),
        "deleting the top track selects the new top track"
    );
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    let after_undo = tracks(cx);
    assert!(
        sel(cx).is_some_and(|id| after_undo.contains(&id)),
        "Undo leaves an existing track selected"
    );
}

/// Pressing Escape clears clip and range selections while keeping the selected track.
#[gpui::test]
fn deselect_keeps_the_selected_track(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    t.update(cx, |t, cx| {
        let y = t.row_top(1) + 20.0;
        assert!(t.header_body_down(y, false, false, cx));
        t.reorder = None;
    });
    cx.run_until_parked();
    let picked = doc.read_with(cx, |d, _| d.selected_track.clone());
    assert!(picked.is_some(), "picking a header selects its track");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(
        doc.read_with(cx, |d, _| d.selected_track.clone()),
        picked,
        "Escape keeps the selected track"
    );
}
