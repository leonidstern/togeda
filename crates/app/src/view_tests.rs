//! Views driven like a person would, with no screen: GPUI's test window lays a view out, takes clicks and keys and
//! redraws, on any machine. New view tests go here: build the view in a window, `simulate_click` or
//! `simulate_keystrokes`, then read the model. (In the library, not tests/: an integration test links the window
//! binary, which a machine without the window libraries can't.) The math under the views stays in the other tests.
use gpui::{div, point, prelude::*, px, Context, Entity, Modifiers, Render, TestAppContext, Window};
use crate::kit::check::Checkbox;
use crate::kit::seg::Seg;
use std::cell::Cell;
use std::rc::Rc;

/// A checkbox and a segmented control at the window's top-left corner, writing into the view.
struct Controls { ticked: bool, mode: String }
impl Render for Controls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let me2 = me.clone();
        div().size_full().flex().flex_col().items_start()
            .child(Checkbox::new("tick", "Include history", self.ticked).on_toggle(move |on, _, cx| me.update(cx, |v, cx| { v.ticked = on; cx.notify(); })))
            .child(Seg::new("mode", self.mode.clone()).item("stems", "Stems").item("mix", "Mix")
                .on_change(move |v, _, cx| { let v = v.to_string(); me2.update(cx, |c, cx| { c.mode = v; cx.notify(); }) }))
    }
}

#[gpui::test]
fn a_click_ticks_a_checkbox_and_picks_a_segment(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, _| Controls { ticked: false, mode: "stems".into() });
    cx.run_until_parked();
    let row = crate::kit::theme::H_CTL_SM; // the checkbox's row; its box sits in the middle
    cx.simulate_click(point(px(7.), px(row / 2.)), Modifiers::default()); // ds-ok: a test's own layout
    assert!(view.read_with(cx, |v, _| v.ticked), "the first click ticks it");
    cx.simulate_click(point(px(7.), px(row / 2.)), Modifiers::default()); // ds-ok: a test's own layout
    assert!(!view.read_with(cx, |v, _| v.ticked), "the second unticks it");
    // The Seg sits under the checkbox's row: its second item starts after "Stems" (at least 50 px in).
    cx.simulate_click(point(px(70.), px(row + crate::kit::theme::H_CTL / 2.)), Modifiers::default()); // ds-ok: a test's own layout
    assert_eq!(view.read_with(cx, |v, _| v.mode.clone()), "mix");
}

/// What a panel reads (the shell's Doc stands behind this in the app).
struct Model { n: usize }
/// A panel: counts how often it is drawn.
struct Panel { model: Entity<Model>, draws: Rc<Cell<usize>> }
impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draws.set(self.draws.get() + 1);
        div().size_full().child(format!("{}", self.model.read(cx).n))
    }
}
/// The shell: redrawn every frame of playback, with one panel kept (`Entity::cached`) and one not.
struct Shell { kept: Entity<Panel>, plain: Entity<Panel> }
impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex()
            .child(div().w(px(200.)).h_full().child(self.kept.clone().cached(gpui::StyleRefinement::default().size_full()))) // ds-ok: a test's own layout
            .child(div().w(px(200.)).h_full().child(self.plain.clone())) // ds-ok: a test's own layout
    }
}

/// The shell's panels are kept views (app/shell.rs `kept()`): a frame that only moves the playhead doesn't draw them
/// again, and a change to what they read still does.
#[gpui::test]
fn a_kept_panel_is_drawn_again_only_when_what_it_reads_changes(cx: &mut TestAppContext) {
    let (kept, plain) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let model = cx.new(|_| Model { n: 1 });
    let (k, p, m) = (kept.clone(), plain.clone(), model.clone());
    let (shell, cx) = cx.add_window_view(move |_, cx| {
        let panel = |draws: Rc<Cell<usize>>, cx: &mut Context<Shell>| {
            let m = m.clone();
            cx.new(|cx| { cx.observe(&m, |_, _, cx| cx.notify()).detach(); Panel { model: m, draws } })
        };
        Shell { kept: panel(k, cx), plain: panel(p, cx) }
    });
    cx.run_until_parked();
    let (k0, p0) = (kept.get(), plain.get());
    for _ in 0..5 {
        shell.update(cx, |_, cx| cx.notify()); // a playing frame: only the shell asks to be drawn
        cx.run_until_parked();
    }
    assert_eq!(kept.get(), k0, "the kept panel reuses its drawing");
    assert_eq!(plain.get(), p0 + 5, "a plain child is drawn with every frame of its parent");
    model.update(cx, |m, cx| { m.n = 2; cx.notify(); });
    cx.run_until_parked();
    assert_eq!(kept.get(), k0 + 1, "a change to what it reads draws it again");
}

/// A stand-in for the timeline: it takes the table's commands in its key context and holds a text field.
struct Keys { focus: gpui::FocusHandle, field: Entity<crate::kit::field::TextField>, ran: Vec<&'static str>, loose: Vec<String> }
impl Render for Keys {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::commands as c;
        div().size_full().track_focus(&self.focus).key_context("Editor Timeline")
            .on_action(cx.listener(|v, _: &c::PlayStop, _, _| v.ran.push("play")))
            .on_action(cx.listener(|v, _: &c::Split, _, _| v.ran.push("split")))
            .on_action(cx.listener(|v, _: &c::Delete, _, _| v.ran.push("delete")))
            .on_action(cx.listener(|v, _: &c::Redo, _, _| v.ran.push("redo")))
            .on_key_down(cx.listener(|v, ev: &gpui::KeyDownEvent, _, _| v.loose.push(ev.keystroke.key.clone())))
            .child(self.field.clone())
    }
}

/// Keys run the table's commands in their place; a key no command has still reaches the view; a text field keeps
/// every key it is typed.
#[gpui::test]
fn a_key_runs_its_command_but_never_while_a_text_field_is_typed_in(cx: &mut TestAppContext) {
    // The keyboard binds the saved key set: not while another test has Live or Logic saved.
    let _g = crate::commands::PREFS_TEST.lock().unwrap_or_else(|e| e.into_inner());
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, cx| Keys { focus: cx.focus_handle(), field: cx.new(|cx| crate::kit::field::TextField::new("Name", cx)), ran: vec![], loose: vec![] });
    view.update_in(cx, |v, window, cx| window.focus(&v.focus, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("space cmd-e backspace cmd-shift-z a"); // Live's keys, the default
    assert_eq!(view.read_with(cx, |v, _| v.ran.clone()), ["play", "split", "delete", "redo"]);
    assert_eq!(view.read_with(cx, |v, _| v.loose.clone()), ["a"], "a key with no command reaches the view");

    view.update_in(cx, |v, window, cx| { let f = gpui::Focusable::focus_handle(v.field.read(cx), cx); window.focus(&f, cx) });
    cx.run_until_parked();
    cx.simulate_keystrokes("b space");
    cx.simulate_input("ass");
    assert_eq!(view.read_with(cx, |v, _| v.ran.len()), 4, "no command ran from the field");
}

/// Picking a key set puts the keyboard on it at once: Pro Tools' B splits, Live's doesn't.
#[gpui::test]
fn picking_a_key_set_rebinds_the_keyboard(cx: &mut TestAppContext) {
    let _g = crate::commands::PREFS_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("togeda-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir); // a run before this one with the same process id (the Mac runner keeps temp)
    std::fs::create_dir_all(&dir).unwrap();
    unsafe { std::env::set_var("DAW_BRIDGE_DATA", &dir); }
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, cx| Keys { focus: cx.focus_handle(), field: cx.new(|cx| crate::kit::field::TextField::new("Name", cx)), ran: vec![], loose: vec![] });
    view.update_in(cx, |v, window, cx| window.focus(&v.focus, cx));
    cx.update(|_, cx| crate::commands::use_keys(crate::commands::KeySet::ProTools, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("b");
    assert_eq!(view.read_with(cx, |v, _| v.ran.clone()), ["split"], "Pro Tools' B");
    cx.update(|_, cx| crate::commands::use_keys(crate::commands::KeySet::Live, cx));
    cx.simulate_keystrokes("b cmd-e");
    assert_eq!(view.read_with(cx, |v, _| v.ran.clone()), ["split", "split"], "Live has no B; Cmd+E still splits");
    assert_eq!(view.read_with(cx, |v, _| v.loose.clone()), ["b"], "Live's B reaches the view");
    assert_eq!(crate::commands::KeySet::saved(), crate::commands::KeySet::Live);
    crate::commands::KeySet::ProTools.save(); // the next test that binds keys starts on the default again
    let _ = std::fs::remove_dir_all(&dir);
}

/// File › Share… with no Togeda app connected says so and Esc closes it; with the fixture's real project behind it.
#[gpui::test]
fn share_without_the_app_says_so_and_escape_closes_it(cx: &mut TestAppContext) {
    use crate::panels::share::{ShareEvent, ShareSheet};
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let (view, cx) = cx.add_window_view(|_, cx| ShareSheet::new(doc, Rc::new(|_| None), cx));
    let closed = Rc::new(Cell::new(false));
    let c = closed.clone();
    let _sub = cx.update(|_, cx| cx.subscribe(&view, move |_, ev: &ShareEvent, _| c.set(*ev == ShareEvent::Close)));
    cx.run_until_parked();
    view.update_in(cx, |v, window, cx| window.focus(&v.focus_handle().clone(), cx));
    cx.simulate_keystrokes("escape");
    assert!(closed.get(), "Esc closes the sheet");

    // Only on this computer: the plan's lines draw, and the buttons do what they say.
    use editor_core::share::{ShareFile, SharePlan};
    let file = |h: &str, name: &str| ShareFile { hash: h.repeat(64), name: name.into(), size: 2_000_000, path: Some("/x".into()) };
    let plan = SharePlan { versions: 2, used: vec![file("a", "kick.wav")], unused: vec![file("b", "spare.wav")] };
    view.update_in(cx, |v, _, cx| v.stand(Ok(plan), cx));
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.seen()), (false, vec![], None));

    // Online: the link draws (an old edit link shows as a comment link); there is no invite row or member list.
    let info: sync::api::ProjectInfo = serde_json::from_value(serde_json::json!({
        "id": "11111111-1111-4111-8111-111111111111", "name": "Night Drive", "owner": "u1", "role": "owner", "me": "u1",
        "people": [{ "id": "u1", "name": "Anna", "email": "anna@dev.local", "role": "owner" }],
        "link": { "mode": "edit", "token": "t", "code": "AbCdEfGh12345678" } })).unwrap();
    view.update_in(cx, |v, _, cx| v.stand(Err((info.id.clone(), info)), cx));
    cx.run_until_parked();

    // Stop Sharing: from the project before sharing it says it can't; for the online project's owner the confirm shows.
    view.update_in(cx, |v, _, cx| v.ask_stop(cx));
    let (confirming, line) = view.read_with(cx, |v, _| v.stop_seen());
    assert!(!confirming && line.is_some_and(|l| l.contains("only on this Mac")));
    let mut info: sync::api::ProjectInfo = serde_json::from_value(serde_json::json!({
        "id": "", "name": "Night Drive", "owner": "u1", "role": "owner", "me": "u1", "people": [], "link": null })).unwrap();
    let here = view.read_with(cx, |v, cx| v.here(cx));
    info.id = here.clone();
    view.update_in(cx, |v, _, cx| v.stand(Err((here.clone(), info.clone())), cx));
    view.update_in(cx, |v, _, cx| v.ask_stop(cx));
    assert_eq!(view.read_with(cx, |v, _| v.stop_seen()), (true, None));
    info.role = "editor".into();
    view.update_in(cx, |v, _, cx| v.stand(Err((here.clone(), info)), cx));
    view.update_in(cx, |v, _, cx| v.ask_stop(cx));
    assert_eq!(view.read_with(cx, |v, _| v.stop_seen().1).as_deref(), Some("Only the owner can stop sharing."));
    cx.run_until_parked();
}

/// File › Send for Review… with no Togeda app connected says so and Esc closes it; at its form the name starts as
/// "<project> v<n>", and Send with nobody to send to says what's missing.
#[gpui::test]
fn send_for_review_names_the_review_and_asks_for_a_person(cx: &mut TestAppContext) {
    use crate::panels::review::{ReviewEvent, ReviewSheet};
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let (view, cx) = cx.add_window_view(|_, cx| ReviewSheet::new(doc, Rc::new(|_| None), cx));
    let closed = Rc::new(Cell::new(false));
    let c = closed.clone();
    let _sub = cx.update(|_, cx| cx.subscribe(&view, move |_, ev: &ReviewEvent, _| c.set(*ev == ReviewEvent::Close)));
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.seen()).0, "problem", "no app, no review");
    view.update_in(cx, |v, window, cx| window.focus(&v.focus_handle().clone(), cx));
    cx.simulate_keystrokes("escape");
    assert!(closed.get(), "Esc closes the sheet");

    view.update_in(cx, |v, _, cx| v.stand(None, cx));
    view.update_in(cx, |v, _, cx| { v.set_people("", false, cx); });
    cx.run_until_parked();
    view.update_in(cx, |v, _, cx| v.send_now(cx));
    assert_eq!(view.read_with(cx, |v, _| v.seen()), ("form", Some("Add an email address, or make a link.".into())));
    assert_eq!(view.read_with(cx, |v, cx| v.name_text(cx)), "Night Drive v1");
}


/// A panel with a button, drawn as the window's part "#panel", with the trace's senses listening.
struct Traced;
impl Render for Traced {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::app::trace_hooks::new_frame();
        div().size_full().relative()
            .child(crate::app::trace_hooks::region("#panel", 0.0, 0.0))
            .child(crate::kit::Push::new("trace-push", "Press Me").on_click(|_, _, _| {}))
            .child(crate::app::trace_hooks::senses())
    }
}

/// The feedback trace names where a press was, says a click that ran nothing named as a press at its place, and
/// after it settles, what it did ("→ nothing changed" here: no project behind it).
#[gpui::test]
fn the_trace_names_presses_and_says_what_they_did(cx: &mut TestAppContext) {
    let lines = || editor_core::trace::global().lock().unwrap().events().iter().map(|e| format!("{} {}", e.k, e.d)).collect::<Vec<_>>();
    let (_view, cx) = cx.add_window_view(|_, _| Traced);
    cx.run_until_parked();
    cx.simulate_click(point(px(20.), px(10.)), Modifiers::default()); // on the button // ds-ok: a test's own layout
    cx.run_until_parked();
    assert!(lines().iter().any(|l| l == "press trace-push #panel"), "{:?}", lines());
    // The trace is the process's own, so another test running beside this one can end the probe early: try again until
    // the others are done (the whole library runs in a few seconds; on the Mac runner 5 tries weren't enough).
    let mut did = false;
    for _ in 0..40 {
        cx.simulate_click(point(px(300.), px(200.)), Modifiers::default()); // nothing there // ds-ok: a test's own layout
        cx.run_until_parked();
        assert!(lines().iter().any(|l| l.starts_with("press #panel at 300,200")), "{:?}", lines());
        // The probe reads the window again 300 ms (wall clock) after the line.
        std::thread::sleep(std::time::Duration::from_millis(350));
        cx.executor().advance_clock(std::time::Duration::from_millis(400));
        cx.run_until_parked();
        if lines().iter().any(|l| l.starts_with("press #panel at 300,200 → nothing changed")) { did = true; break; }
    }
    assert!(did, "{:?}", lines());
}

/// A header's accessible controls (what VoiceOver reads over the painted ones): the name, Mute, Solo and Record
/// Enable as named switches, the volume and pan as sliders with their words; Main has its volume only; a short
/// header has no boxes.
#[test]
fn a_track_header_offers_named_controls() {
    use crate::app::timeline::timeline_header::{head_spots, Act};
    use crate::header::Head;
    use crate::kit::access::Kind;
    let head = Head { mute: true, solo: false, armed: true, can_arm: true, ..Head::default() };
    let spots = head_spots("t1", "Bass", &head, -6.0, -0.5, 100.0, 60.0);
    let find = |id: &str| spots.iter().find(|(s, _)| s.id == id).unwrap_or_else(|| panic!("no {id}"));
    assert_eq!(find("header-name-t1").0.label, "Bass");
    let (mute, act) = find("header-mute-t1");
    assert_eq!((mute.label.as_str(), &mute.kind, act), ("Mute Bass", &Kind::Toggle(true), &Act::Mute("t1".into())));
    assert_eq!(find("header-solo-t1").0.kind, Kind::Toggle(false));
    assert_eq!(find("header-arm-t1").0.label, "Record Enable Bass");
    let Kind::Slider { text, now, .. } = &find("header-volume-t1").0.kind else { panic!("volume is a slider") };
    assert_eq!((text.as_str(), *now), ("−6.0 dB", -6.0));
    let Kind::Slider { text, .. } = &find("header-pan-t1").0.kind else { panic!("pan is a slider") };
    assert_eq!(text, "Left 25");
    assert_eq!(find("header-mute-t1").0.r.1, 100.0 + crate::header::TOP, "over the painted box: the header's top plus the box's offset (header::TOP)");
    // A track that can't arm has no Record Enable; a short header no volume or pan; Main only a volume.
    let plain = head_spots("t2", "Keys", &Head::default(), 0.0, 0.0, 0.0, 30.0);
    assert!(plain.iter().all(|(s, _)| !s.id.contains("arm") && !s.id.contains("volume") && !s.id.contains("pan")));
    let main = head_spots(crate::mixer::MAIN_ID, "Main", &Head::default(), 0.0, 0.0, 0.0, 60.0);
    assert_eq!(main.iter().map(|(s, _)| s.label.as_str()).collect::<Vec<_>>(), ["Main", "Main volume"]);
}

/// Session View's controls for VoiceOver, from a real project: slots and strips are named, and a focused volume
/// slider takes the arrow keys (Shift finer) as one Undo step each.
#[gpui::test]
fn session_view_controls_are_named_and_a_slider_takes_arrow_keys(cx: &mut TestAppContext) {
    use crate::kit::access::Kind;
    use crate::session_view::SessionView;
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    doc.update(cx, |d, cx| { d.write("Add Scene", cx, |e| { e.add_scene("", None, true); }); });
    let mix = cx.new(|_| crate::mixer::Mix::new());
    let (d2, m2) = (doc.clone(), mix.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| SessionView::new(d2, m2, cx));
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify()); // the second frame lays the elements over the first's layout
    cx.run_until_parked();
    let spots = view.read_with(cx, |v, cx| v.a11y_spots(cx));
    assert!(spots.iter().any(|(s, _)| s.id.starts_with("session-head-")), "column heads are named");
    assert!(spots.iter().any(|(s, _)| s.label.starts_with("Empty slot on ") || s.label.contains(" on ")), "slots say their track and scene");
    assert!(spots.iter().any(|(s, _)| matches!(s.kind, Kind::Toggle(_)) && s.label.starts_with("Mute ")), "Mute is a switch");
    let (vol, _) = spots.iter().find(|(s, _)| s.id.starts_with("session-volume-") && s.label.ends_with(" volume") && !s.id.ends_with("main")).expect("a track's volume slider").clone();
    let v0 = doc.read_with(cx, |d, _| d.song.tracks[0].volume_db);
    // The keys step the slider whether it has the keyboard or VoiceOver asks (Increment).
    let first = doc.read_with(cx, |d, _| d.song.tracks[0].id.clone());
    assert!(vol.id.ends_with(&first), "the first track's strip comes first");
    // What the arrow keys and VoiceOver's Increment and Decrement run: a dB up, a tenth down with Shift.
    use crate::kit::access::Nudge;
    view.update(cx, |v, cx| { v.step(Some(0), &crate::session_view::layout::Part::Volume, Nudge::Up, false, cx); v.step(Some(0), &crate::session_view::layout::Part::Volume, Nudge::Down, true, cx); });
    let v1 = doc.read_with(cx, |d, _| d.song.tracks[0].volume_db);
    assert!((v1 - (v0 + 1.0 - 0.1)).abs() < 1e-6, "a step is a dB, a fine step a tenth: {v0} -> {v1}");
}

/// Scenes hold MIDI as in Live: a double-click on an empty slot of a MIDI track makes an empty one-bar MIDI clip there,
/// selected and picked for the Detail View, which the piano roll reads from tick 0; Cmd+Shift+M does the same in the
/// selected empty slot, and an audio track's slot takes none.
#[gpui::test]
fn a_double_click_on_an_empty_midi_slot_makes_a_midi_clip_for_the_piano_roll(cx: &mut TestAppContext) {
    use crate::session_view::SessionView;
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let keys = doc.update(cx, |d, cx| d.write("Add Scenes", cx, |e| { e.add_scene("", None, true); e.add_scene("", None, true); let k = e.add_midi_track("Keys", None, None); e.commit(); k }));
    let mix = cx.new(|_| crate::mixer::Mix::new());
    let (d2, m2) = (doc.clone(), mix.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| SessionView::new(d2, m2, cx));
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let spots = view.read_with(cx, |v, cx| v.a11y_spots(cx));
    let slot = |label: &str| spots.iter().find(|(s, _)| s.label == label).map(|(s, _)| s.r).unwrap_or_else(|| panic!("no {label}"));
    let (x, y, w, h) = slot("Empty slot on Keys, scene 1");
    let at = point(px(x + w / 2.0), px(y + h - 3.0)); // ds-ok: a test's own layout
    cx.simulate_click(at, Modifiers::default());
    cx.simulate_event(gpui::MouseDownEvent { position: at, button: gpui::MouseButton::Left, modifiers: Modifiers::default(), click_count: 2, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: at, button: gpui::MouseButton::Left, modifiers: Modifiers::default(), click_count: 2 });
    cx.run_until_parked();
    let (song, open) = doc.read_with(cx, |d, _| (d.song.clone(), d.slot_clip.clone()));
    let c = song.session.clips.iter().find(|c| c.track == keys).expect("a MIDI clip in the Keys slot");
    assert!(c.midi && c.notes.as_ref().is_some_and(|n| n.is_empty()), "an empty MIDI clip");
    assert_eq!(c.len, 3840.0, "one bar of 4/4");
    assert_eq!(open.as_deref(), Some(c.id.as_str()), "it opens in the Detail View");
    let d = crate::roll::clip_data(&song, &c.id).expect("the piano roll reads it");
    assert_eq!((d.clip, d.track.as_str()), ((0.0, 3840.0), "Keys"));
    // Cmd+Shift+M in the selected empty slot below.
    let (x, y, w, h) = slot("Empty slot on Keys, scene 2");
    cx.simulate_click(point(px(x + w / 2.0), px(y + h - 3.0)), Modifiers::default()); // ds-ok: a test's own layout
    cx.dispatch_action(crate::commands::InsertMidiClip);
    cx.run_until_parked();
    let n = doc.read_with(cx, |d, _| d.song.session.clips.iter().filter(|c| c.track == keys && c.midi).count());
    assert_eq!(n, 2, "Insert MIDI Clip fills the selected slot");
    // An audio track's empty slot takes no MIDI clip.
    let audio = spots.iter().find(|(s, _)| s.label.starts_with("Empty slot on ") && !s.label.contains("Keys")).map(|(s, _)| s.r).unwrap();
    let at = point(px(audio.0 + audio.2 / 2.0), px(audio.1 + audio.3 - 3.0)); // ds-ok: a test's own layout
    cx.simulate_event(gpui::MouseDownEvent { position: at, button: gpui::MouseButton::Left, modifiers: Modifiers::default(), click_count: 2, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: at, button: gpui::MouseButton::Left, modifiers: Modifiers::default(), click_count: 2 });
    cx.run_until_parked();
    assert_eq!(doc.read_with(cx, |d, _| d.song.session.clips.iter().filter(|c| c.midi).count()), 2, "no MIDI clip on an audio track");
}

/// A stand-in for the window: the timeline's Edit commands (counting what reaches it) over a focused text field.
struct EditHost { focus: gpui::FocusHandle, field: Entity<crate::kit::field::TextField>, project: Vec<&'static str> }
impl Render for EditHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::commands as c;
        div().size_full().track_focus(&self.focus).key_context("Editor Timeline")
            .on_action(cx.listener(|v, _: &c::Undo, _, _| v.project.push("undo")))
            .on_action(cx.listener(|v, _: &c::Paste, _, _| v.project.push("paste")))
            .on_action(cx.listener(|v, _: &c::SelectAll, _, _| v.project.push("select all")))
            .on_action(cx.listener(|v, _: &c::Copy, _, _| v.project.push("copy")))
            .on_action(cx.listener(|v, _: &c::Cut, _, _| v.project.push("cut")))
            .child(self.field.clone())
    }
}

/// Edit › Undo, Cut, Copy, Paste and Select All (and Cmd+Z) with a text field typed in act on the field, never on the
/// project behind it; with nothing typed in (or nothing left to undo) they reach the project.
#[gpui::test]
fn edit_menu_items_go_to_a_field_that_has_the_keyboard(cx: &mut TestAppContext) {
    use crate::commands as c;
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, cx| EditHost { focus: cx.focus_handle(), field: cx.new(|cx| crate::kit::field::TextField::new("Name", cx)), project: vec![] });
    view.update_in(cx, |v, window, cx| window.focus(&v.focus, cx));
    cx.run_until_parked();
    cx.dispatch_action(c::Paste);
    assert_eq!(view.read_with(cx, |v, _| v.project.clone()), ["paste"], "no field typed in: the project gets it");

    view.update_in(cx, |v, window, cx| { let f = gpui::Focusable::focus_handle(v.field.read(cx), cx); window.focus(&f, cx) });
    cx.run_until_parked();
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("one\r\ntwo".into()));
    cx.dispatch_action(c::Paste);
    assert_eq!(view.read_with(cx, |v, cx| v.field.read(cx).text().to_string()), "one two", "a one-line field flattens the break");
    cx.dispatch_action(c::SelectAll);
    cx.dispatch_action(c::Copy);
    cx.dispatch_action(c::Cut);
    assert_eq!(view.read_with(cx, |v, cx| v.field.read(cx).text().to_string()), "");
    cx.dispatch_action(c::Undo); // the field's own Undo brings the text back
    assert_eq!(view.read_with(cx, |v, cx| v.field.read(cx).text().to_string()), "one two");
    cx.simulate_keystrokes("cmd-z"); // typed Cmd+Z too: back to the empty field before the paste
    assert_eq!(view.read_with(cx, |v, cx| v.field.read(cx).text().to_string()), "");
    assert_eq!(view.read_with(cx, |v, _| v.project.clone()), ["paste"], "the project saw none of it");
    // Nothing left to undo in the field: Cmd+Z and Edit › Undo go on to the project (monkey 2026-12-04).
    cx.simulate_keystrokes("cmd-z");
    cx.dispatch_action(c::Undo);
    assert_eq!(view.read_with(cx, |v, _| v.project.clone()), ["paste", "undo", "undo"], "an empty field hands Undo on");
}

/// The Notes keep a pasted text's lines; Select All and Copy take every line; a commenter's Notes don't change.
#[gpui::test]
fn notes_keep_pasted_lines_and_select_all_takes_every_line(cx: &mut TestAppContext) {
    use crate::commands as c;
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Notes").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let d2 = doc.clone();
    let (view, cx) = cx.add_window_view(move |_, cx| crate::panels::notes::NotesEditor::new(d2, cx));
    view.update_in(cx, |_, _, cx| doc.update(cx, |d, cx| d.write_notes("a", cx)));
    cx.run_until_parked();
    // Focus the one line, caret at its end, and paste three lines.
    view.update_in(cx, |v, window, cx| { v.focus_line(0, 1, window, cx) });
    cx.run_until_parked();
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("x\r\ny\nz".into()));
    cx.dispatch_action(c::Paste);
    cx.run_until_parked();
    assert_eq!(doc.read_with(cx, |d, _| d.song.notes.clone()), "ax\ny\nz");
    assert_eq!(view.read_with(cx, |v, cx| v.line_texts(cx)), ["ax", "y", "z"]);

    cx.dispatch_action(c::SelectAll);
    cx.dispatch_action(c::Copy);
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("ax\ny\nz"), "Copy takes every line");

    // A commenter reads and copies, but typing and pasting change nothing.
    doc.update(cx, |d, _| d.read_only = true);
    cx.run_until_parked();
    cx.simulate_keystrokes("backspace");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("nope".into()));
    cx.dispatch_action(c::Paste);
    cx.run_until_parked();
    assert_eq!(doc.read_with(cx, |d, _| d.song.notes.clone()), "ax\ny\nz");
}

/// A commenter or viewer's edits are refused: nothing is written and the edit commands are greyed.
#[gpui::test]
fn a_view_only_project_refuses_edits(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Viewer").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "ben").unwrap());
    doc.update(cx, |d, cx| { d.read_only = true; d.write("Add Track", cx, |e| e.add_track("Zed Track", None, None)); });
    assert!(doc.read_with(cx, |d, _| d.editor().song().tracks.iter().all(|t| t.name != "Zed Track")), "the write landed on a throwaway copy");
    assert_eq!(doc.update(cx, |d, cx| d.undo(cx)), None);
    doc.update(cx, |d, cx| d.write_notes("hello", cx));
    assert_eq!(doc.read_with(cx, |d, _| d.song.notes.clone()), "");
    doc.update(cx, |d, cx| { d.read_only = false; d.write("Add Track", cx, |e| e.add_track("Zed Track", None, None)); });
    assert!(doc.read_with(cx, |d, _| d.editor().song().tracks.iter().any(|t| t.name == "Zed Track")));
    let off = crate::commands::edit_commands();
    assert!(["Cut", "Paste", "Delete", "Split", "Undo"].iter().all(|n| off.contains(n)));
    assert!(!off.contains(&"Copy") && !off.contains(&"Select All"));
}

/// A click on a key or on a note in the piano roll, and ↑ ↓, are heard on the clip's track while Preview is on (Live).
#[gpui::test]
fn a_click_on_a_key_or_a_note_in_the_piano_roll_sounds_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Roll").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "ben").unwrap());
    let (mut track, mut clip) = (String::new(), None);
    doc.update(cx, |d, cx| d.write("Add MIDI Clip", cx, |e| {
        track = e.add_midi_track("Keys", None, None);
        clip = e.add_midi_clip(&track, 0.0, 4.0 * project::PPQ * 4.0, None, &[(60, 0.0, project::PPQ * 4.0, 90)], None, false);
    }));
    let (roll, cx) = cx.add_window_view(|_, cx| crate::roll::RollView::new(doc.clone(), cx));
    roll.update(cx, |r, cx| r.set_clip(clip.clone(), cx));
    cx.run_until_parked();
    assert_eq!(roll.read_with(cx, |r, _| r.heard().cloned()), None, "nothing sounds before a click");
    let (origin, g) = roll.read_with(cx, |r, _| r.placed_for_tests());
    // A key: the top row's pitch sounds.
    let y = editor_core::roll::layout::RULER + g.row / 2.0;
    let key = g.pitch_at(y);
    assert_ne!(key, 60);
    cx.simulate_click(point(px(origin.0 + 10.), px(origin.1 + y)), Modifiers::default()); // ds-ok: a test's own layout
    assert_eq!(roll.read_with(cx, |r, _| r.heard().cloned()), Some((track.clone(), key)), "the key's pitch, on the clip's track");
    // The note at C3 (60), clicked in its middle.
    let (x, y) = (g.x(project::PPQ * 2.0 + g.shift), g.y(60).expect("the note's row is in view") + g.row / 2.0);
    cx.simulate_click(point(px(origin.0 + x), px(origin.1 + y)), Modifiers::default()); // ds-ok: a test's own layout
    assert_eq!(roll.read_with(cx, |r, _| r.heard().cloned()), Some((track.clone(), 60)), "the note's pitch");
    // What goes to the app: the key's note on, its note off before the next note's on.
    let t = track.clone();
    assert_eq!(roll.read_with(cx, |r, _| r.sent.clone()), vec![(t.clone(), [0x90, key as u8, 100]), (t.clone(), [0x80, key as u8, 0]), (t.clone(), [0x90, 60, 90])]);
    // The note sounds as long as it is: a whole note at 120 BPM, 2 s, then lets go by itself.
    cx.executor().advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(roll.read_with(cx, |r, _| r.heard().cloned()), Some((track.clone(), 60)), "still held after 400 ms: the note is longer");
    cx.executor().advance_clock(std::time::Duration::from_millis(1700));
    cx.run_until_parked();
    assert_eq!(roll.read_with(cx, |r, _| r.sent.last().cloned()), Some((t.clone(), [0x80, 60, 0])), "the note off after its 2 s");
    assert_eq!(roll.read_with(cx, |r, _| r.heard().cloned()), None);
    // ↑ moves the selected note a semitone, heard at its new pitch (Live).
    cx.simulate_keystrokes("up");
    assert_eq!(roll.read_with(cx, |r, _| r.heard().cloned()), Some((track.clone(), 61)), "↑ is heard");
    let n = roll.read_with(cx, |r, _| r.sent.len());
    // Preview off: nothing sounds.
    roll.update(cx, |r, _| r.set_preview(false));
    cx.simulate_click(point(px(origin.0 + 10.), px(origin.1 + editor_core::roll::layout::RULER + g.row / 2.0)), Modifiers::default()); // ds-ok: a test's own layout
    assert_eq!(roll.read_with(cx, |r, _| r.heard().cloned()), Some((track.clone(), 61)), "Preview off: the key isn't heard");
    assert_eq!(roll.read_with(cx, |r, _| r.sent.len()), n, "and nothing goes to the app");
}

/// Step input (Live's): with the clip's track armed and the song stopped, notes from the Computer MIDI Keyboard go in
/// at the step line, a grid step long; keys held together make a chord, and the line moves on once every key is up.
#[gpui::test]
fn the_computer_keyboard_steps_notes_into_an_armed_clip(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Steps").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "ben").unwrap());
    let (mut track, mut clip) = (String::new(), None);
    doc.update(cx, |d, cx| d.write("Add MIDI Clip", cx, |e| {
        track = e.add_midi_track("Keys", None, None);
        clip = e.add_midi_clip(&track, 0.0, 4.0 * project::PPQ * 4.0, None, &[], None, false);
    }));
    let mix = cx.new(|_| crate::mixer::Mix::default());
    let (roll, cx) = cx.add_window_view(|_, cx| crate::roll::RollView::new(doc.clone(), cx).with_mix(mix.clone()));
    roll.update(cx, |r, cx| r.set_clip(clip.clone(), cx));
    cx.run_until_parked();
    let notes = |cx: &mut gpui::VisualTestContext| {
        let c = clip.clone().unwrap();
        let mut v: Vec<(i64, f64)> = doc.read_with(cx, |d, _| d.song.clips.iter().find(|x| x.id == c).unwrap().notes.clone().unwrap_or_default().iter().map(|n| (n.p, n.t)).collect());
        v.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        v
    };
    // Not armed: the keys only sound.
    assert!(!roll.update(cx, |r, cx| r.step_note(60, 100, cx)), "not armed: no note goes in");
    mix.update(cx, |m, _| m.armed = Some(track.clone()));
    // Armed and stopped: C3 at the clip's start, then E3 and G3 held together a 16th later.
    let step = project::PPQ / 4.0;
    assert!(roll.update(cx, |r, cx| r.step_note(60, 100, cx)));
    roll.update(cx, |r, cx| r.step_on(cx));
    roll.update(cx, |r, cx| { r.step_note(64, 100, cx); r.step_note(67, 100, cx); r.step_on(cx); });
    assert_eq!(notes(cx), vec![(60, 0.0), (64, step), (67, step)]);
    assert_eq!(roll.read_with(cx, |r, cx| r.step_line(cx)), Some(2.0 * step), "the line waits a step on");
    // Playing: no step input.
    mix.update(cx, |m, _| m.transport.playing = true);
    assert!(!roll.update(cx, |r, cx| r.step_note(72, 100, cx)));
    assert_eq!(notes(cx).len(), 3);
}

/// Z zooms the piano roll to the selected notes and X goes back (Live; the guide's shortcut list names both).
#[gpui::test]
fn z_zooms_the_piano_roll_to_the_notes_and_x_goes_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Zoom").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "ben").unwrap());
    let mut clip = None;
    doc.update(cx, |d, cx| d.write("Add MIDI Clip", cx, |e| {
        let track = e.add_midi_track("Keys", None, None);
        clip = e.add_midi_clip(&track, 0.0, 16.0 * project::PPQ * 4.0, None, &[(60, 0.0, project::PPQ, 90)], None, false);
    }));
    let (roll, cx) = cx.add_window_view(|_, cx| crate::roll::RollView::new(doc.clone(), cx));
    roll.update(cx, |r, cx| r.set_clip(clip.clone(), cx));
    cx.run_until_parked();
    let (origin, _) = roll.read_with(cx, |r, _| r.placed_for_tests());
    cx.simulate_click(point(px(origin.0 + 300.), px(origin.1 + 5.)), Modifiers::default()); // the ruler: focus, nothing else // ds-ok: a test's own layout
    let before = roll.read_with(cx, |r, _| r.view_x_for_tests()).expect("fitted to the clip");
    cx.simulate_keystrokes("z");
    let zoomed = roll.read_with(cx, |r, _| r.view_x_for_tests()).unwrap();
    assert!(zoomed.1 > before.1 * 4.0, "one beat fills the roll ({before:?} -> {zoomed:?})");
    cx.simulate_keystrokes("x");
    assert_eq!(roll.read_with(cx, |r, _| r.view_x_for_tests()), Some(before), "X is the view before");
}

/// EDT-SEL-11 (Leo 2026-12-04, "selecting on arrangement should select in clip as well?"): a time selection on the
/// Arrangement over a clip's track selects the notes starting in it in the piano roll, and a box drawn in the roll is
/// the Arrangement's selection on that track.
#[gpui::test]
fn a_time_selection_is_one_for_the_arrangement_and_the_piano_roll(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Sel").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "ben").unwrap());
    let (mut clip, mut track) = (None, String::new());
    let q = project::PPQ;
    doc.update(cx, |d, cx| d.write("Add MIDI Clip", cx, |e| {
        track = e.add_midi_track("Keys", None, None);
        let notes: Vec<(i64, f64, f64, i64)> = (0..8).map(|i| (60 + i, i as f64 * q, q / 2.0, 90)).collect();
        clip = e.add_midi_clip(&track, 0.0, 8.0 * q, None, &notes, None, false);
    }));
    let (roll, cx) = cx.add_window_view(|_, cx| crate::roll::RollView::new(doc.clone(), cx));
    roll.update(cx, |r, cx| r.set_clip(clip.clone(), cx));
    cx.run_until_parked();
    // Arrangement -> roll: beats 2 to 5 pick the notes starting at 2, 3 and 4.
    doc.update(cx, |d, cx| { d.range = Some(editor_core::ranges::TimeRange { s: 2.0 * q, e: 5.0 * q, tracks: vec![track.clone()] }); cx.notify(); });
    cx.run_until_parked();
    assert_eq!(roll.read_with(cx, |r, _| r.selected().len()), 3, "the notes starting inside the range");
    // A range on another track leaves the roll's notes alone.
    doc.update(cx, |d, cx| { d.range = Some(editor_core::ranges::TimeRange { s: 0.0, e: 8.0 * q, tracks: vec!["other".into()] }); cx.notify(); });
    cx.run_until_parked();
    assert_eq!(roll.read_with(cx, |r, _| r.selected().len()), 3);
    // Roll -> Arrangement: a box over empty grid sets the Doc's range on the clip's track.
    doc.update(cx, |d, cx| { d.range = None; cx.notify(); });
    cx.run_until_parked();
    let (origin, g) = roll.read_with(cx, |r, _| r.placed_for_tests());
    let (x0, x1) = (g.x(1.0 * q) + 2.0, g.x(3.0 * q) - 2.0);
    let y = g.y(70).or(g.y(56)).expect("a row on screen") + g.row / 2.0;
    cx.simulate_mouse_down(point(px(origin.0 + x0), px(origin.1 + y)), gpui::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(px(origin.0 + x1), px(origin.1 + y)), Some(gpui::MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(point(px(origin.0 + x1), px(origin.1 + y)), gpui::MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let r = doc.read_with(cx, |d, _| d.range.clone()).expect("the box is the Arrangement's range");
    assert_eq!(r.tracks, vec![track]);
    assert!((r.s - q).abs() < q / 4.0 && (r.e - 3.0 * q).abs() < q / 4.0, "{r:?}");
}

/// A sheet whose body is `tall` px high, recording where its body's top is drawn.
struct SheetProbe { tall: f32, top: Rc<Cell<f32>> }
impl Render for SheetProbe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let top = self.top.clone();
        let probe = gpui::canvas(move |b, _, _| top.set(f32::from(b.origin.y)), |_, _, _, _| {}).w_full().h(px(self.tall)); // ds-ok: a test's own layout
        div().size_full().relative().child(crate::kit::sheet::sheet("Delete the picture track?", crate::kit::theme::P_PANEL_LG, div().child(probe)))
    }
}

/// Confirmations sit in the middle of the window, not at its top (Leo 2026-12-03, "should be in central screen"), and a
/// sheet taller than the window keeps its title on screen and scrolls its body.
/// Where a sheet's body starts in an 800 by 600 window, for a body `tall` px high.
fn sheet_body_top(tall: f32, cx: &mut TestAppContext) -> f32 {
    let top = Rc::new(Cell::new(f32::NAN));
    let t = top.clone();
    let (_view, cx) = cx.add_window_view(move |_, _| SheetProbe { tall, top: t });
    cx.simulate_resize(gpui::size(px(800.), px(600.))); // ds-ok: a test's own layout
    cx.run_until_parked();
    top.get()
}

#[gpui::test]
fn a_sheet_sits_in_the_middle_of_the_window_and_never_past_its_top(cx: &mut TestAppContext) {
    let y = sheet_body_top(40.0, cx);
    assert!(y > 230.0 && y < 330.0, "a small sheet's body is near the middle of a 600 px window, not at its top: {y}");
    let y = sheet_body_top(2000.0, cx);
    assert!(y > 16.0 && y < 120.0, "a sheet taller than the window starts on screen, under its title: {y}");
}

/// An agent's Chat message follows the project: the person's own edit over everything it did hides it, and an Undo of
/// its Revert brings its buttons back (quieter agent chat, CodeRabbit on #690).
#[gpui::test]
fn an_agent_message_follows_the_persons_edits_and_undo(cx: &mut TestAppContext) {
    use project::edit::TrackFields;
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Follow").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let mut agent = crate::edit::EditDoc::open(&file, "agent").unwrap();
    let t = agent.song().tracks[0].id.clone();
    let was = agent.song().tracks[0].volume_db;
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: mix Bass --volume -3"); true }));
    agent.ed.set_track(&t, TrackFields { volume_db: Some(was - 3.0), ..Default::default() });
    agent.save().unwrap();
    let seen = |cx: &mut TestAppContext| doc.update(cx, |d, _| d.agent_groups().iter().map(|g| g.reverted).collect::<Vec<_>>());
    doc.update(cx, |d, cx| { d.bring_in(cx).unwrap(); });
    assert_eq!(seen(cx), vec![false], "one message, with its buttons");

    // Revert, then Undo: the message says Reverted, then has its buttons again.
    doc.update(cx, |d, cx| { let ids: Vec<String> = d.agent_groups()[0].edits.iter().map(|e| e.id.clone()).collect(); d.revert_edits(&ids, cx); });
    assert_eq!(seen(cx), vec![true], "Reverted");
    doc.update(cx, |d, cx| { d.undo(cx); });
    assert_eq!(seen(cx), vec![false], "the Undo brought the edit back, and its buttons");

    // The person sets the fader: nothing the agent did shows any more, so its message goes.
    doc.update(cx, |d, cx| d.with_edit(cx, |e| e.ed.set_track(&t, TrackFields { volume_db: Some(was - 1.0), ..Default::default() })));
    assert_eq!(seen(cx), Vec::<bool>::new());
}

/// An edit of the person's (Add Scene) checks the agent's messages against the project again but never reads the
/// agent's runs from the history again: that walk, on every edit, stalled the window for seconds in a long-used
/// project (Leo 2026-12-04, "adding scenes is super laggy", "loader almost every click").
#[gpui::test]
fn an_edit_checks_agent_messages_without_reading_the_history_again(cx: &mut TestAppContext) {
    use project::edit::TrackFields;
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Quick").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let mut agent = crate::edit::EditDoc::open(&file, "agent").unwrap();
    let t = agent.song().tracks[0].id.clone();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: mix Bass --volume -3"); true }));
    agent.ed.set_track(&t, TrackFields { volume_db: Some(-3.0), ..Default::default() });
    agent.save().unwrap();
    doc.update(cx, |d, cx| { d.bring_in(cx).unwrap(); });
    let shown = |cx: &mut TestAppContext| doc.update(cx, |d, _| { let n = d.agent_groups().len(); d.claude_params(); n });
    assert_eq!(shown(cx), 1);
    let read = project::edit::agent_edits::traces_read();
    for _ in 0..5 {
        doc.update(cx, |d, cx| { d.write("Add Scene", cx, |e| e.add_scene("", None, true)); });
        assert_eq!(shown(cx), 1, "the message still shows: the scene changed nothing it did");
    }
    assert_eq!(project::edit::agent_edits::traces_read(), read, "five edits read no run from the history again");
}

/// The agents' runs are read from the history once, however many parts of the window ask (the plug-in panel, the
/// Chat, what is held, the menus), and again only when another peer's changes came in: that walk, several times an
/// edit, was most of Split's 115 ms on o11 Spot (Leo 2026-12-05, speed pick 4).
#[gpui::test]
fn the_agents_runs_are_read_once_and_not_on_the_persons_edits(cx: &mut TestAppContext) {
    use project::edit::agent_edits::agent_runs_read;
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Once").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let read = |cx: &mut TestAppContext| doc.update(cx, |d, _| { for _ in 0..4 { d.edit.agent_edits(); } });
    let n = agent_runs_read();
    read(cx);
    assert_eq!(agent_runs_read(), n + 1, "four asks, one walk");
    doc.update(cx, |d, cx| { d.write("Add Scene", cx, |e| e.add_scene("", None, true)); });
    let n = agent_runs_read();
    read(cx);
    assert_eq!(agent_runs_read(), n, "the person's own edit adds no agent's run: not read again");
    // An agent's run comes in: read again, and it's there.
    let mut agent = crate::edit::EditDoc::open(&file, "agent").unwrap();
    let t = agent.song().tracks[0].id.clone();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: mix Drums --volume -3"); true }));
    agent.ed.set_track(&t, project::edit::TrackFields { volume_db: Some(-3.0), ..Default::default() });
    agent.save().unwrap();
    let n = agent_runs_read();
    doc.update(cx, |d, cx| { d.bring_in(cx).unwrap(); });
    assert_eq!(doc.update(cx, |d, _| d.edit.agent_edits().len()), 1, "the agent's run shows");
    assert_eq!(agent_runs_read(), n + 1, "another peer's changes: read again, once");
}

/// The plug-in panel's Claude marks don't hold up a frame: the first asks get what was read before (nothing on open)
/// while a copy of the history is read in the background, then the marks are there (Leo 2026-12-05, speed pick 1:
/// that reading was 2.5 s of the o11 Spot open).
#[gpui::test]
fn the_claude_marks_fill_in_after_the_first_frame(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Marks").unwrap().togeda;
    let mut agent = crate::edit::EditDoc::open(&file, "agent").unwrap();
    let t = agent.song().tracks[0].id.clone();
    let fx = project::edit::NewFx { key: "eq1".into(), plugin: "eq".into(), name: "EQ".into(), vendor: "Togeda".into(), format: "builtin".into(), inst: false };
    agent.ed.add_fx(&t, &fx, true);
    agent.save().unwrap();
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: fx EQ gain 0.7"); true }));
    agent.ed.set_fx_param(&t, "eq1", "gain", 0.7, true);
    agent.save().unwrap();
    doc.update(cx, |d, cx| { d.bring_in(cx).unwrap(); });
    let first = doc.update(cx, |d, cx| d.claude_params_soon(cx));
    assert!(first.is_empty(), "the first frame doesn't wait for the history: {first:?}");
    cx.run_until_parked();
    let then = doc.update(cx, |d, cx| d.claude_params_soon(cx));
    assert!(then.contains_key(&("eq1".to_string(), "gain".to_string())), "the mark is there once read: {then:?}");
}

/// The Chat opened first on a cold cache (no plug-in panel read the agents' runs yet) never reads them on the window's
/// thread: its first frame draws what was read (nothing), a copy of the history is read in the background, and then
/// the message and where its edit landed are there (CodeRabbit on #736).
#[gpui::test]
fn the_chats_first_frame_never_reads_the_agents_runs_on_the_windows_thread(cx: &mut TestAppContext) {
    use project::edit::TrackFields;
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Cold").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let mut agent = crate::edit::EditDoc::open(&file, "agent").unwrap();
    let t = agent.song().tracks[0].id.clone();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: mix Bass --volume -3"); true }));
    agent.ed.set_track(&t, TrackFields { volume_db: Some(-3.0), ..Default::default() });
    agent.save().unwrap();
    doc.update(cx, |d, cx| { d.bring_in(cx).unwrap(); });
    let read = project::edit::agent_edits::traces_read();
    let more = doc.update(cx, |d, cx| d.fill_places(20, std::time::Duration::from_secs(1), cx));
    assert!(!more, "nothing to come next frame: the notify brings the rest");
    assert_eq!(project::edit::agent_edits::traces_read(), read, "the first frame read no run on the window's thread");
    assert!(doc.read_with(cx, |d, _| d.agent_groups_kept().is_empty()), "it draws what was read: nothing yet");
    cx.run_until_parked();
    doc.update(cx, |d, cx| d.fill_places(20, std::time::Duration::from_secs(1), cx));
    let groups = doc.read_with(cx, |d, _| d.agent_groups_kept());
    assert_eq!(groups.len(), 1, "the message is there once read");
    let id = groups[0].edits[0].id.clone();
    assert!(!doc.read_with(cx, |d, _| d.agent_places_cached(&id)).is_empty(), "and where its edit landed");
}

/// A project with agents' runs in it opens without reading them: the plug-in panel, what is held, the menus and the
/// open's own note ask and get nothing until the person uses an agent feature (here the Chat), then they're read
/// once (Leo 2026-12-05, "agent read only when user activate any agent features first not before").
#[gpui::test]
fn the_agents_runs_are_read_only_once_an_agent_feature_is_used(cx: &mut TestAppContext) {
    use project::edit::agent_edits::agent_runs_read;
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Later").unwrap().togeda;
    let mut agent = crate::edit::EditDoc::open(&file, "agent").unwrap();
    let t = agent.song().tracks[0].id.clone();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: mix Bass --volume -3"); true }));
    agent.ed.set_track(&t, project::edit::TrackFields { volume_db: Some(-3.0), ..Default::default() });
    agent.save().unwrap();
    let n = agent_runs_read();
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    doc.update(cx, |d, cx| {
        d.note_agent_edits(cx);
        d.held_refresh(cx);
        assert!(d.claude_params_soon(cx).is_empty());
        assert!(d.open_agent_edits().is_empty());
    });
    cx.run_until_parked();
    assert_eq!(agent_runs_read(), n, "nothing read before an agent feature is used");
    // The Chat shows: now they're read, once, and the run already there isn't news.
    doc.update(cx, |d, cx| { d.fill_places(20, std::time::Duration::from_secs(1), cx); });
    cx.run_until_parked();
    assert_eq!(doc.update(cx, |d, _| d.open_agent_edits().len()), 1, "the agent's run shows once agent features are in use");
    assert_eq!(agent_runs_read(), n + 1, "read once");
    assert_eq!(doc.read_with(cx, |d, _| d.last_step.clone()), None, "a run that was there on open isn't news");
}

/// A message's Revert puts a value the ask changed twice back to what the ask found (−6 dB, then −3 dB: back to 0),
/// though only the −3 dB shows in its line (CodeRabbit on #690).
#[gpui::test]
fn a_messages_revert_puts_back_what_the_ask_found(cx: &mut TestAppContext) {
    use project::edit::TrackFields;
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Twice").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let mut agent = crate::edit::EditDoc::open(&file, "agent").unwrap();
    let t = agent.song().tracks[0].id.clone();
    let was = agent.song().tracks[0].volume_db;
    let name = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let n2 = name.clone();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&n2.lock().unwrap()); true }));
    for (what, db) in [("mix Bass --volume -6", -6.0), ("mix Bass --volume -3", -3.0)] {
        *name.lock().unwrap() = format!("Claude: {what}");
        agent.ed.set_track(&t, TrackFields { volume_db: Some(was + db), ..Default::default() });
    }
    agent.save().unwrap();
    doc.update(cx, |d, cx| { d.bring_in(cx).unwrap(); });
    doc.update(cx, |d, cx| {
        let g = d.agent_groups()[0].clone();
        assert_eq!(g.left, vec![true, false], "only the −3 dB shows");
        let ids = crate::panels::agent_cards::revert_ids(d, &g);
        d.revert_edits(&ids, cx);
    });
    let now = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|x| x.id == t).unwrap().volume_db);
    assert_eq!(now, was, "back to what the ask found");
    assert_eq!(doc.update(cx, |d, _| d.agent_groups().iter().map(|g| g.reverted).collect::<Vec<_>>()), vec![true]);
}


/// Listen and Before / After only on a message with something to hear (Leo 2026-12-10, "if its names or so just keep
/// revert"): a rename alone has Revert only; the fader the same ask moves next brings them.
#[gpui::test]
fn a_rename_alone_has_nothing_to_listen_to(cx: &mut TestAppContext) {
    use project::edit::TrackFields;
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Names").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let mut agent = crate::edit::EditDoc::open(&file, "agent").unwrap();
    let t = agent.song().tracks[0].id.clone();
    let name = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let n2 = name.clone();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&n2.lock().unwrap()); true }));
    *name.lock().unwrap() = "Claude: track Bass --name Low".into();
    agent.ed.set_track(&t, TrackFields { name: Some("Low".into()), color: Some(4), ..Default::default() });
    agent.save().unwrap();
    let heard = |doc: &gpui::Entity<crate::panels::Doc>, cx: &mut TestAppContext| doc.update(cx, |d, cx| {
        d.bring_in(cx).unwrap();
        d.fill_places(20, std::time::Duration::from_secs(5), cx);
        let g = d.agent_groups();
        assert_eq!(g.len(), 1);
        d.group_heard(&g[0], &project::edit::agent_edits::playing_tracks(&d.song))
    });
    heard(&doc, cx);
    cx.run_until_parked();
    assert!(!heard(&doc, cx), "a rename and a color: Revert only");
    *name.lock().unwrap() = "Claude: mix Low --volume -3".into();
    agent.ed.set_track(&t, TrackFields { volume_db: Some(-3.0), ..Default::default() });
    agent.save().unwrap();
    heard(&doc, cx);
    cx.run_until_parked();
    assert!(heard(&doc, cx), "a fader on a track with clips: Listen and Before / After");
}

/// Values are typed on double-click only (Leo 2026-12-04): a Session View strip's volume box opens no field on a
/// single click, types on a double-click (what is typed lands), and only an Option-click resets it to 0 dB.
#[gpui::test]
fn a_session_strips_volume_box_types_on_a_double_click_only(cx: &mut TestAppContext) {
    use crate::session_view::SessionView;
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    doc.update(cx, |d, cx| { d.write("Add Scene", cx, |e| { e.add_scene("", None, true); }); });
    let mix = cx.new(|_| crate::mixer::Mix::new());
    let (d2, m2) = (doc.clone(), mix.clone());
    let (view, cx) = cx.add_window_view(move |_, cx| SessionView::new(d2, m2, cx));
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let first = doc.read_with(cx, |d, _| d.song.tracks[0].id.clone());
    cx.update(|_, cx| crate::mixer::write_volume(&doc, &first, -6.0, cx));
    cx.run_until_parked();
    let spots = view.read_with(cx, |v, cx| v.a11y_spots(cx));
    let (x, y, w, h) = spots.iter().find(|(s, _)| s.id == format!("session-volume-{first}")).map(|(s, _)| s.r).expect("the first track's volume box");
    let at = point(px(x + w / 2.0), px(y + h / 2.0)); // ds-ok: a test's own layout
    let press = |cx: &mut gpui::VisualTestContext, n: usize, alt: bool| {
        let modifiers = Modifiers { alt, ..Default::default() };
        cx.simulate_event(gpui::MouseDownEvent { position: at, button: gpui::MouseButton::Left, modifiers, click_count: n, first_mouse: false });
        cx.simulate_event(gpui::MouseUpEvent { position: at, button: gpui::MouseButton::Left, modifiers, click_count: n });
        cx.run_until_parked();
    };
    let vol = |cx: &mut gpui::VisualTestContext| doc.read_with(cx, |d, _| d.song.tracks[0].volume_db);
    press(cx, 1, false);
    assert!(!view.read_with(cx, |v, _| v.typing()), "a single click never types");
    assert_eq!(vol(cx), -6.0);
    press(cx, 2, false);
    assert!(view.read_with(cx, |v, _| v.typing()), "a double-click types");
    assert_eq!(vol(cx), -6.0, "a double-click doesn't reset");
    cx.simulate_input("-3");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!view.read_with(cx, |v, _| v.typing()), "Return closes the field");
    assert_eq!(vol(cx), -3.0, "the typed value lands");
    press(cx, 1, true);
    assert_eq!(vol(cx), 0.0, "Option-click resets it");
}

/// A number field (`TextField::digits`: Clip View, the piano roll, sheets) takes the keyboard on a double-click, with
/// its whole value selected, never on a single click; a name field still types on a click.
struct Fields { number: Entity<crate::kit::field::TextField>, name: Entity<crate::kit::field::TextField> }
impl Render for Fields {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().flex_col().items_start()
            .child(div().w(px(120.)).child(self.number.clone())) // ds-ok: a test's own layout
            .child(div().w(px(120.)).child(self.name.clone())) // ds-ok: a test's own layout
    }
}

#[gpui::test]
fn a_number_field_types_on_a_double_click_only(cx: &mut TestAppContext) {
    use crate::kit::field::TextField;
    cx.update(crate::kit::init);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let number = cx.new(|cx| { let mut t = TextField::number(cx); t.set_text("120", cx); t });
        let name = cx.new(|cx| TextField::new("Name", cx));
        Fields { number, name }
    });
    cx.run_until_parked();
    let (number, name) = view.read_with(cx, |v, _| (v.number.clone(), v.name.clone()));
    let row = crate::kit::theme::H_CTL;
    let at = point(px(40.), px(row / 2.)); // ds-ok: a test's own layout
    let press = |cx: &mut gpui::VisualTestContext, at: gpui::Point<gpui::Pixels>, n: usize| {
        cx.simulate_event(gpui::MouseDownEvent { position: at, button: gpui::MouseButton::Left, modifiers: Modifiers::default(), click_count: n, first_mouse: false });
        cx.simulate_event(gpui::MouseUpEvent { position: at, button: gpui::MouseButton::Left, modifiers: Modifiers::default(), click_count: n });
        cx.run_until_parked();
    };
    let focused = |cx: &mut gpui::VisualTestContext, f: &Entity<TextField>| { let f = f.clone(); cx.update(|w, cx| f.read(cx).focus_handle_is(w, cx)) };
    press(cx, at, 1);
    assert!(!focused(cx, &number), "a single click never types into a number");
    press(cx, at, 2);
    assert!(focused(cx, &number), "a double-click types");
    assert!(number.read_with(cx, |f, _| f.has_selection()), "with the whole value selected");
    cx.simulate_input("96");
    assert_eq!(number.read_with(cx, |f, _| f.text().to_string()), "96", "typing replaces the value");
    // A name is text, not a value: a click still types.
    press(cx, point(px(40.), px(row * 1.5)), 1); // ds-ok: a test's own layout
    assert!(focused(cx, &name), "a click types into a name");
}

/// A Grid pop-up button at the window's top-left corner, writing the pick into the view.
struct GridPick { grid: String }
impl Render for GridPick {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let mut s = crate::kit::select::Select::new("grid", self.grid.clone()).width(120.);
        for g in ["1/4", "1/8", "1/16", "1/32", "Bar"] { s = s.option(g, g); }
        div().size_full().child(s.on_change(move |v, _, cx| { let v = v.to_string(); me.update(cx, |g, cx| { g.grid = v; cx.notify(); }) }))
    }
}

/// Leo 2026-12-04, option 1 on drop-downs: a drop-down is the kit's own menu in every build: a click opens it under
/// the button, the arrows move from the picked row, Return picks, Esc closes with nothing picked, and typed letters go
/// to the row that starts with them.
#[gpui::test]
fn a_drop_down_opens_our_menu_and_takes_the_arrows_return_and_typing(cx: &mut TestAppContext) {
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, _| GridPick { grid: "1/8".into() });
    cx.run_until_parked();
    let at = point(px(20.), px(crate::kit::theme::H_CTL / 2.)); // ds-ok: a test's own layout
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.grid.clone()), "1/16", "down from the picked 1/8, then Return");
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.grid.clone()), "1/16", "Esc picks nothing");
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("b enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.grid.clone()), "Bar", "typing b goes to Bar");
}

/// CodeRabbit on PR 733: the row under the pointer is the row Return picks. With 1/8 picked and the pointer on 1/32,
/// only 1/32 lights and Return picks it, not 1/8. Tab closes the open menu, as Esc does, so the keys don't leave it open.
#[gpui::test]
fn a_drop_downs_hovered_row_is_the_one_return_picks(cx: &mut TestAppContext) {
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, _| GridPick { grid: "1/8".into() });
    cx.run_until_parked();
    let at = point(px(20.), px(crate::kit::theme::H_CTL / 2.)); // ds-ok: a test's own layout
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    let row = cx.debug_bounds("menu-row-1/32").expect("the menu shows 1/32");
    cx.simulate_mouse_move(row.center(), None, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.grid.clone()), "1/32", "Return picks the hovered row");
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu-row-1/4").is_some(), "open again");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu-row-1/4").is_none(), "Tab closed it");
    assert_eq!(view.read_with(cx, |v, _| v.grid.clone()), "1/32", "Tab picks nothing");
}

/// A drop-down menu its owner builds again each frame (as the timeline's are), with a greyed row put first on request.
struct Rebuilt { ahead: bool, picked: Option<String>, names: [&'static str; 3] }
impl Render for Rebuilt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let mut items = vec![];
        if self.ahead { items.push(crate::kit::menu::MenuItem::new("Comp", |_, _| {}).disabled(true)); }
        for (i, name) in self.names.into_iter().enumerate() {
            let me = me.clone();
            items.push(crate::kit::menu::MenuItem::new(name, move |_, cx| { me.update(cx, |v, cx| { v.picked = Some(format!("{name} #{i}")); cx.notify(); }); }));
        }
        div().size_full().child(crate::kit::menu::Menu::new("rebuilt", items))
    }
}

/// CodeRabbit on PR 733: the lit row is kept by its words, so a row the owner puts ahead of it on a later frame doesn't
/// make Return run another one.
#[gpui::test]
fn a_rebuilt_drop_down_keeps_the_lit_row_when_a_row_comes_ahead(cx: &mut TestAppContext) {
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, _| Rebuilt { ahead: false, picked: None, names: ["Take 1", "Take 2", "Take 3"] });
    cx.run_until_parked();
    cx.simulate_keystrokes("down down"); // Take 2
    cx.run_until_parked();
    view.update(cx, |v, cx| { v.ahead = true; cx.notify(); });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.picked.clone()).as_deref(), Some("Take 2 #1"), "Return runs the row that lit");
}

/// CodeRabbit on PR 733: two rows with the same words (two takes with one name): the second one lit stays the second
/// when a row comes ahead, not the first of that name.
#[gpui::test]
fn a_rebuilt_drop_down_keeps_the_second_of_two_same_named_rows(cx: &mut TestAppContext) {
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, _| Rebuilt { ahead: false, picked: None, names: ["Vox", "Vox", "Gtr"] });
    cx.run_until_parked();
    cx.simulate_keystrokes("down down"); // the second Vox
    cx.run_until_parked();
    view.update(cx, |v, cx| { v.ahead = true; cx.notify(); });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.picked.clone()).as_deref(), Some("Vox #1"), "Return runs the second Vox");
}

/// CodeRabbit on PR 733: a lane named Comp lit, then the greyed Comp row comes ahead: Return still runs the lane.
#[gpui::test]
fn a_greyed_row_of_the_same_name_doesnt_take_the_lit_rows_place(cx: &mut TestAppContext) {
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, _| Rebuilt { ahead: false, picked: None, names: ["Comp", "Take 2", "Take 3"] });
    cx.run_until_parked();
    cx.simulate_keystrokes("down"); // the lane named Comp
    cx.run_until_parked();
    view.update(cx, |v, cx| { v.ahead = true; cx.notify(); });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.picked.clone()).as_deref(), Some("Comp #0"), "Return runs the lane");
}

/// CodeRabbit on PR 733: the lit row gone after a rebuild: nothing lights, and Return runs no other row.
#[gpui::test]
fn a_lit_row_gone_on_a_rebuild_leaves_nothing_lit(cx: &mut TestAppContext) {
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, _| Rebuilt { ahead: false, picked: None, names: ["Take 1", "Take 2", "Take 3"] });
    cx.run_until_parked();
    cx.simulate_keystrokes("down down");
    cx.run_until_parked();
    view.update(cx, |v, cx| { v.names = ["Take 1", "Take 4", "Take 3"]; cx.notify(); });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.picked.clone()), None, "Return runs nothing");
}

/// A right-click menu as its owners draw it (Leo 2026-12-05, "make right clicks menu ours too"): a row, a submenu and a
/// color row, drawn while `open`, closed by its `on_close`. The owner had the keys before it opened.
struct RightClick { open: bool, picked: Option<String>, focus: gpui::FocusHandle }
impl Render for RightClick {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::kit::menu::{Menu, MenuItem, Swatch};
        let me = cx.entity();
        let pick = |what: &'static str| { let me = me.clone(); move |_: &mut Window, cx: &mut gpui::App| me.update(cx, |v, cx| { v.picked = Some(what.into()); cx.notify(); }) };
        let close = { let me = me.clone(); move |_: &mut Window, cx: &mut gpui::App| me.update(cx, |v, cx| { v.open = false; cx.notify(); }) };
        let menu = self.open.then(|| Menu::new("right-click", vec![
            MenuItem::new("Split", pick("Split")),
            MenuItem::sub("Fades", vec![MenuItem::new("Fade In", pick("Fade In"))]),
            MenuItem::colors("Clip Color", vec![Swatch::new(None, true, pick("no color")), Swatch::new(Some(project::PALETTE[1]), false, pick("color 1"))]),
        ]).on_close(close));
        div().size_full().track_focus(&self.focus).child(div().w(px(220.)).children(menu)) // ds-ok: a test's own layout
    }
}

/// Opens the right-click menu with the owner holding the keys first.
fn right_click(cx: &mut TestAppContext) -> (gpui::Entity<RightClick>, &mut gpui::VisualTestContext) {
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, cx| RightClick { open: false, picked: None, focus: cx.focus_handle() });
    view.update_in(cx, |v, w, cx| { w.focus(&v.focus, cx); v.open = true; cx.notify(); });
    cx.run_until_parked();
    (view, cx)
}

/// A right-click menu takes the keys when it opens; Esc and Tab close it and give them back.
#[gpui::test]
fn a_right_click_menu_takes_the_keys_and_esc_or_tab_gives_them_back(cx: &mut TestAppContext) {
    for key in ["escape", "tab"] {
        let (view, cx) = right_click(cx);
        let owner = view.read_with(cx, |v, _| v.focus.clone());
        assert!(!cx.update(|w, _| owner.is_focused(w)), "the open menu has the keys");
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| !v.open), "{key} closed it");
        assert!(cx.update(|w, _| owner.is_focused(w)), "after {key} the owner has the keys again");
    }
    let (view, cx) = right_click(cx);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| (v.picked.clone(), v.open)), (Some("Split".into()), false), "Down then Return runs the row");
}

/// A right-click menu's submenu opens under the pointer and its row runs; a square of its color row runs too.
#[gpui::test]
fn a_right_click_menus_submenu_and_color_row_run(cx: &mut TestAppContext) {
    let (view, cx) = right_click(cx);
    let fades = cx.debug_bounds("menu-row-Fades").expect("the Fades row").center();
    cx.simulate_mouse_move(fades, None, gpui::Modifiers::default());
    cx.executor().advance_clock(std::time::Duration::from_millis(150));
    cx.run_until_parked();
    let fade_in = cx.debug_bounds("menu-row-Fade In").expect("the submenu opened").center();
    cx.simulate_click(fade_in, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| (v.picked.clone(), v.open)), (Some("Fade In".into()), false), "the submenu's row ran and closed it");
    let (view, cx) = right_click(cx);
    let sq = cx.debug_bounds("menu-swatch-1").expect("the color row").center();
    cx.simulate_click(sq, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| (v.picked.clone(), v.open)), (Some("color 1".into()), false), "the square ran and closed it");
}

/// Dragging the lanes' edge far up and back down moves the lanes at once on the way back: the height never goes past
/// what fits, so there is no dead stretch to drag through first.
#[gpui::test]
fn dragging_the_lanes_edge_back_down_moves_them_at_once(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Lanes").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "ben").unwrap());
    let mut clip = None;
    doc.update(cx, |d, cx| d.write("Add MIDI Clip", cx, |e| {
        let track = e.add_midi_track("Keys", None, None);
        clip = e.add_midi_clip(&track, 0.0, 4.0 * project::PPQ * 4.0, None, &[(60, 0.0, project::PPQ, 90)], None, false);
    }));
    let (roll, cx) = cx.add_window_view(|_, cx| crate::roll::RollView::new(doc.clone(), cx));
    roll.update(cx, |r, cx| r.set_clip(clip.clone(), cx));
    cx.run_until_parked();
    let (origin, g) = roll.read_with(cx, |r, _| r.placed_for_tests());
    assert!(g.lanes > 0, "a lane shows");
    let (x, y) = (origin.0 + g.kw() + 40.0, origin.1 + g.grid_bottom());
    cx.simulate_mouse_down(point(px(x), px(y)), gpui::MouseButton::Left, Modifiers::default()); // ds-ok: a test's own layout
    cx.simulate_mouse_move(point(px(x), px(y - 940.0)), Some(gpui::MouseButton::Left), Modifiers::default()); // ds-ok: a test's own layout
    cx.run_until_parked();
    let top = roll.read_with(cx, |r, _| r.placed_for_tests()).1.lane_h;
    assert!(top > editor_core::roll::layout::LANE_DEFAULT, "the drag up made the lanes taller ({top})");
    cx.simulate_mouse_move(point(px(x), px(y - 920.0)), Some(gpui::MouseButton::Left), Modifiers::default()); // ds-ok: a test's own layout
    cx.simulate_mouse_up(point(px(x), px(y - 920.0)), gpui::MouseButton::Left, Modifiers::default()); // ds-ok: a test's own layout
    cx.run_until_parked();
    let back = roll.read_with(cx, |r, _| r.placed_for_tests()).1.lane_h;
    assert!(back < top, "20 px back down shrinks the lanes at once ({top} → {back})");
}

/// A drop-down (a mixer strip's Output, say) with a button beside it and a place that opens a right-click menu, each
/// counting what reached it.
struct Beside { out: String, presses: usize, right_opens: usize, menu: Option<gpui::Point<gpui::Pixels>>, picked: Option<String> }
impl Render for Beside {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::kit::menu::{Menu, MenuItem};
        use gpui::{anchored, deferred};
        let me = cx.entity();
        let mut s = crate::kit::select::Select::new("out", self.out.clone()).width(120.); // ds-ok: a test's own layout
        for o in ["Main", "Drums", "Bass", "Keys", "Guitar"] { s = s.option(o, o); }
        let (m1, m2, m3, m4) = (me.clone(), me.clone(), me.clone(), me.clone());
        let menu = self.menu.map(|at| deferred(anchored().position(at).child(div().occlude().child(
            Menu::new("beside-menu", vec![MenuItem::new("Split", move |_, cx| m3.update(cx, |v, cx| { v.picked = Some("Split".into()); cx.notify(); }))])
                .on_close(move |_, cx| m4.update(cx, |v, cx| { v.menu = None; cx.notify(); }))))));
        div().size_full().flex().items_start().gap(px(100.)) // ds-ok: a test's own layout
            .child(s.on_change(move |v, _, cx| { let v = v.to_string(); m1.update(cx, |b, cx| { b.out = v; cx.notify(); }) }))
            .child(div().id("beside-button").debug_selector(|| "beside-button".into()).w(px(80.)).h(px(40.)) // ds-ok: a test's own layout
                .on_click(move |_, _, cx| m2.update(cx, |v, cx| { v.presses += 1; cx.notify(); })))
            .child(div().id("beside-lane").debug_selector(|| "beside-lane".into()).w(px(200.)).h(px(300.)) // ds-ok: a test's own layout
                .on_mouse_down(gpui::MouseButton::Right, cx.listener(|v, ev: &gpui::MouseDownEvent, _, cx| { v.right_opens += 1; v.menu = Some(ev.position); cx.notify(); })))
            .children(menu)
    }
}

fn beside(cx: &mut TestAppContext) -> (Entity<Beside>, &mut gpui::VisualTestContext) {
    cx.update(|cx| { crate::kit::init(cx); crate::commands::init(cx); });
    let (view, cx) = cx.add_window_view(|_, _| Beside { out: "Main".into(), presses: 0, right_opens: 0, menu: None, picked: None });
    cx.run_until_parked();
    (view, cx)
}
fn click(cx: &mut gpui::VisualTestContext, at: gpui::Point<gpui::Pixels>) { cx.simulate_click(at, Modifiers::default()); cx.run_until_parked(); }
fn drop_down_open(cx: &mut gpui::VisualTestContext) -> bool { cx.debug_bounds("menu-row-Drums").is_some() }

/// Leo 2026-12-07 (a mixer strip's Output drop-down): as in Live and on the Mac, a click on the button that opened a
/// drop-down closes it and doesn't open it again; the next click opens it.
#[gpui::test]
fn a_click_on_an_open_drop_downs_button_closes_it(cx: &mut TestAppContext) {
    let (view, cx) = beside(cx);
    let button = point(px(20.), px(crate::kit::theme::H_CTL / 2.)); // ds-ok: a test's own layout
    click(cx, button);
    assert!(drop_down_open(cx), "a click opens it");
    click(cx, button);
    assert!(!drop_down_open(cx), "a second click on its button closes it");
    assert_eq!(view.read_with(cx, |v, _| v.out.clone()), "Main", "closing picks nothing");
    click(cx, button);
    assert!(drop_down_open(cx), "the next click opens it again");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!drop_down_open(cx));
}

/// A click outside an open drop-down or right-click menu closes it and does nothing else: the button under the pointer
/// isn't pressed and a right-click there opens no menu. The next click acts as usual.
#[gpui::test]
fn a_click_outside_an_open_menu_only_closes_it(cx: &mut TestAppContext) {
    let (view, cx) = beside(cx);
    let button = point(px(20.), px(crate::kit::theme::H_CTL / 2.)); // ds-ok: a test's own layout
    let other = cx.debug_bounds("beside-button").expect("the button beside").center();
    let lane = cx.debug_bounds("beside-lane").expect("the lane").center();
    click(cx, button);
    assert!(drop_down_open(cx));
    click(cx, other);
    assert!(!drop_down_open(cx), "a click outside closes it");
    assert_eq!(view.read_with(cx, |v, _| v.presses), 0, "the click that closed it didn't press the button under it");
    click(cx, other);
    assert_eq!(view.read_with(cx, |v, _| v.presses), 1, "with nothing open the button presses");
    // A right-click outside the drop-down closes it and opens no menu where it landed.
    click(cx, button);
    cx.simulate_event(gpui::MouseDownEvent { position: lane, button: gpui::MouseButton::Right, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: lane, button: gpui::MouseButton::Right, modifiers: Modifiers::default(), click_count: 1 });
    cx.run_until_parked();
    assert!(!drop_down_open(cx), "a right-click outside closes it");
    assert_eq!(view.read_with(cx, |v, _| v.right_opens), 0, "and opens no right-click menu");
    // A right-click menu: a left click on the button closes it without pressing it, the drop-down's button closes it
    // without opening the drop-down.
    let right = |cx: &mut gpui::VisualTestContext| {
        cx.simulate_event(gpui::MouseDownEvent { position: lane, button: gpui::MouseButton::Right, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
        cx.simulate_event(gpui::MouseUpEvent { position: lane, button: gpui::MouseButton::Right, modifiers: Modifiers::default(), click_count: 1 });
        cx.run_until_parked();
    };
    right(cx);
    assert!(cx.debug_bounds("menu-row-Split").is_some(), "the right-click menu opened");
    click(cx, other);
    assert!(cx.debug_bounds("menu-row-Split").is_none(), "a click outside closes the right-click menu");
    assert_eq!(view.read_with(cx, |v, _| (v.presses, v.picked.clone())), (1, None), "and presses nothing");
    right(cx);
    click(cx, button);
    assert!(cx.debug_bounds("menu-row-Split").is_none() && !drop_down_open(cx), "the drop-down's button closes the menu and opens nothing");
    // A right-click outside an open right-click menu closes it and opens no other (as on the Mac).
    right(cx);
    let opens = view.read_with(cx, |v, _| v.right_opens);
    let elsewhere = point(lane.x - px(80.), lane.y - px(120.)); // ds-ok: a test's own layout; above and left of the menu
    cx.simulate_event(gpui::MouseDownEvent { position: elsewhere, button: gpui::MouseButton::Right, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: elsewhere, button: gpui::MouseButton::Right, modifiers: Modifiers::default(), click_count: 1 });
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu-row-Split").is_none(), "a second right-click closes it");
    assert_eq!(view.read_with(cx, |v, _| v.right_opens), opens, "and doesn't open another");
}

/// Leo 2026-12-07 ("menu here lagging af", Fixed Grid): a submenu opens as soon as the pointer is on its row, with no
/// wait, and a move down to the next row closes it at once (only a move toward it keeps it a moment, the Mac's
/// diagonal).
#[gpui::test]
fn a_submenu_opens_at_once_and_a_move_down_closes_it_at_once(cx: &mut TestAppContext) {
    let (_view, cx) = right_click(cx);
    let fades = cx.debug_bounds("menu-row-Fades").expect("the Fades row").center();
    let split = cx.debug_bounds("menu-row-Split").expect("the Split row").center();
    cx.simulate_mouse_move(split, None, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_move(fades, None, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu-row-Fade In").is_some(), "the submenu opened with no wait");
    let below = point(fades.x, fades.y + px(crate::kit::seg::SEG_ITEM)); // the color row under it
    cx.simulate_mouse_move(below, None, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu-row-Fade In").is_none(), "a move down closed it at once");
}
