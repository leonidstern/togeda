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
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    // Each test's project gets its own id: this person's view of a project (selected time, scroll) is kept in the
    // editor's prefs by id, so one fixed id let a test see the selected time another test kept.
    let mut e = EditDoc::open(&file, "gpui").unwrap();
    e.set_project_id(editor_core::share::new_id());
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
    let mut rename = |to: &str, cx: &mut VisualTestContext| {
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
    assert!(after.name.0 + after.name.1 <= crate::header::CHAT.0, "the cut name ends before the chat button");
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
    click(cx, x + super::HEADER_W + 300.0, y + 30.0, 1);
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
    let v = crate::header::VOL;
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
