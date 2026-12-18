//! Copy and Paste of plug-ins in Track View (#930), with the keys in GPUI's test window over the fixture's project.
use super::*;
use gpui::{TestAppContext, VisualTestContext};

const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn slot(key: &str, name: &str, inst: bool) -> NewFx {
    NewFx { key: key.into(), plugin: format!("AU:Apple:{name}"), name: name.into(), vendor: "Apple".into(), format: "AU".into(), inst }
}

/// The fixture's project with Comp (a set ratio and settings kept by hash) on its first audio track and Delay on its
/// second, a MIDI track with Synth, and Track View in a test window with the first track shown.
fn chain(cx: &mut TestAppContext) -> (Entity<DevicePanel>, Entity<Doc>, [String; 3], &mut VisualTestContext, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let file = editor_core::fixture::make_project(dir.path(), "Copy").unwrap().togeda;
    let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
    let audio: Vec<String> = doc.read_with(cx, |d, _| d.song.tracks.iter().filter(|t| t.kind == "audio" && !t.midi && !t.group && !t.vca).map(|t| t.id.clone()).collect());
    let (a, b) = (audio[0].clone(), audio[1].clone());
    let (a2, b2) = (a.clone(), b.clone());
    let m = doc.update(cx, |d, cx| d.write("Set Up", cx, |e| {
        e.add_fx(&a2, &slot("comp", "AUDynamicsProcessor", false), true);
        e.set_fx_param(&a2, "comp", "ratio", 0.25, true);
        let p = project::edit::FxParam { id: "ratio".into(), name: "Ratio".into(), unit: String::new(), text: "4:1".into(), steps: 0, v: 0.25 };
        e.set_fx_state_hash(&a2, "comp", "AU:Apple:AUDynamicsProcessor", HASH, &[p]);
        e.add_fx(&b2, &slot("dly", "AUDelay", false), true);
        let m = e.add_midi_track("Keys", None, None);
        e.add_fx(&m, &slot("syn", "DLSMusicDevice", true), true);
        m
    }));
    doc.update(cx, |d, cx| d.select_track(Some(a.clone()), cx));
    let (panel, cx) = cx.add_window_view(|_, cx| DevicePanel::new(doc.clone(), cx));
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(420.))); // ds-ok: a test's own layout
    cx.run_until_parked();
    (panel, doc, [a, b, m], cx, dir)
}

fn focus(panel: &Entity<DevicePanel>, cx: &mut VisualTestContext) {
    cx.update(|w, cx| { let h = panel.read(cx).focus.clone(); w.focus(&h, cx); });
    cx.run_until_parked();
}
fn show(panel: &Entity<DevicePanel>, doc: &Entity<Doc>, track: &str, cx: &mut VisualTestContext) {
    doc.update(cx, |d, cx| d.select_track(Some(track.to_string()), cx));
    cx.run_until_parked();
    focus(panel, cx);
}
fn fx(doc: &Entity<Doc>, track: &str, cx: &mut VisualTestContext) -> Vec<FxSlot> {
    doc.read_with(cx, |d, _| editor_core::fx_copy::find(&d.song, track).unwrap().fx.clone())
}

#[gpui::test]
fn cmd_c_on_a_card_then_cmd_v_on_another_track_pastes_it_with_its_settings(cx: &mut TestAppContext) {
    let (panel, doc, [a, b, _], cx, _dir) = chain(cx);
    focus(&panel, cx);
    panel.update(cx, |p, cx| { p.sel = vec!["comp".into()]; cx.notify() });
    cx.run_until_parked();
    assert_eq!(doc.read_with(cx, |d, _| d.fx_picked), 1, "the picked card counts while Track View has the keyboard");
    cx.simulate_keystrokes("cmd-c");
    assert_eq!(doc.read_with(cx, |d, _| d.last_step.clone()).as_deref(), Some("Copied AUDynamicsProcessor"));
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some(editor_core::fx_copy::MARKER), "the last copy is plug-ins");
    // Turning the source after the copy changes nothing that pastes.
    let a2 = a.clone();
    doc.update(cx, |d, cx| d.write("Ratio", cx, |e| e.set_fx_param(&a2, "comp", "ratio", 0.9, true)));
    show(&panel, &doc, &b, cx);
    cx.simulate_keystrokes("cmd-v");
    let after = fx(&doc, &b, cx);
    assert_eq!(after.len(), 2, "Delay and the copy");
    let new = &after[1];
    assert_ne!(new.key, "comp", "a slot of its own");
    assert_eq!((new.plugin.as_str(), new.params.get("ratio"), new.state_hash.as_deref()), ("AU:Apple:AUDynamicsProcessor", Some(&0.25), Some(HASH)), "the plug-in, its p: values and its settings' hash as copied");
    assert_eq!(panel.read_with(cx, |p, _| p.sel.clone()), vec![new.key.clone()], "the pasted card is picked");
    assert_eq!(doc.read_with(cx, |d, _| d.last_step.clone()).as_deref(), Some("Paste Plug-in"));
    // Pasting again, after the picked (pasted) card: any number of times.
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(fx(&doc, &b, cx).len(), 3);
    // One Undo takes one paste back.
    doc.update(cx, |d, cx| { d.undo(cx); });
    doc.update(cx, |d, cx| { d.undo(cx); });
    assert_eq!(fx(&doc, &b, cx).iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["dly"], "two Undo steps, two pastes gone");
    assert_eq!(fx(&doc, &a, cx).len(), 1, "the source keeps its plug-in");
}

#[gpui::test]
fn an_instrument_pasted_on_an_audio_track_is_refused_and_writes_nothing(cx: &mut TestAppContext) {
    let (panel, doc, [_, b, m], cx, _dir) = chain(cx);
    show(&panel, &doc, &m, cx);
    panel.update(cx, |p, cx| { p.sel = vec!["syn".into()]; cx.notify() });
    cx.simulate_keystrokes("cmd-c");
    show(&panel, &doc, &b, cx);
    let steps = doc.read_with(cx, |d, _| d.editor().undo_steps().0.len());
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(fx(&doc, &b, cx).len(), 1, "nothing pasted");
    assert_eq!(doc.read_with(cx, |d, _| d.editor().undo_steps().0.len()), steps, "no Undo step");
    assert_eq!(doc.read_with(cx, |d, _| d.last_step.clone()).as_deref(), Some("DLSMusicDevice is an instrument: put it on a MIDI track."));
}

#[gpui::test]
fn picked_cards_count_for_edit_copy_only_while_track_view_has_the_keyboard(cx: &mut TestAppContext) {
    let (panel, doc, _, cx, _dir) = chain(cx);
    focus(&panel, cx);
    panel.update(cx, |p, cx| { p.sel = vec!["comp".into()]; cx.notify() });
    cx.run_until_parked();
    assert_eq!(doc.read_with(cx, |d, _| d.fx_picked), 1);
    // The keyboard goes elsewhere (the timeline, say): Edit › Copy copies clips again.
    cx.update(|w, cx| { let h = cx.focus_handle(); w.focus(&h, cx); });
    cx.run_until_parked();
    assert_eq!(doc.read_with(cx, |d, _| d.fx_picked), 0);
    focus(&panel, cx);
    assert_eq!(doc.read_with(cx, |d, _| d.fx_picked), 1, "and back");
}

#[gpui::test]
fn a_cards_menu_copies_and_pastes_after_itself(cx: &mut TestAppContext) {
    let (panel, doc, [_, b, _], cx, _dir) = chain(cx);
    let row = |panel: &Entity<DevicePanel>, unit: &str, label: &str, cx: &mut VisualTestContext| {
        let items = panel.update(cx, |p, cx| p.menu_items(unit, cx));
        let act = items.into_iter().find_map(|i| match i { MenuItem::Item { label: l, act, disabled, .. } if l.as_ref() == label => Some((act, disabled)), _ => None }).expect(label);
        act
    };
    let (_, off) = row(&panel, "comp", "Paste Plug-in", cx);
    assert!(off, "Paste Plug-in is grey while nothing is copied");
    let (copy, _) = row(&panel, "comp", "Copy Plug-in", cx);
    cx.update(|w, cx| copy(w, cx));
    show(&panel, &doc, &b, cx);
    let (paste, off) = row(&panel, "dly", "Paste Plug-in", cx);
    assert!(!off);
    cx.update(|w, cx| paste(w, cx));
    cx.run_until_parked();
    assert_eq!(fx(&doc, &b, cx).iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["AUDelay", "AUDynamicsProcessor"], "after the card its menu was on");
}
