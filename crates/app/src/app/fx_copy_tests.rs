//! Copy and Paste of plug-ins on the timeline (#930): a header insert's menu, and Cmd+V where the last copy wins
//! between clips and plug-ins.
use super::click_tests::open;
use crate::kit::menu::MenuItem;
use gpui::{TestAppContext, VisualTestContext};
use project::edit::NewFx;

fn slot(key: &str, name: &str) -> NewFx { NewFx { key: key.into(), plugin: format!("AU:Apple:{name}"), name: name.into(), vendor: "Apple".into(), format: "AU".into(), inst: false } }

fn names(doc: &gpui::Entity<crate::panels::state::Doc>, track: &str, cx: &mut VisualTestContext) -> Vec<String> {
    doc.read_with(cx, |d, _| editor_core::fx_copy::find(&d.song, track).unwrap().fx.iter().map(|s| s.name.clone()).collect())
}

#[gpui::test]
fn paste_plug_in_from_an_inserts_menu_goes_after_that_insert(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (a, b) = t.read_with(cx, |t, _| (t.data.project.tracks[0].id.clone(), t.data.project.tracks[1].id.clone()));
    let (a2, b2) = (a.clone(), b.clone());
    doc.update(cx, |d, cx| d.write("Set Up", cx, |e| {
        e.add_fx(&a2, &slot("comp", "AUDynamicsProcessor"), true);
        e.set_fx_param(&a2, "comp", "ratio", 0.25, true);
        e.add_fx(&b2, &slot("eq", "AUNBandEQ"), true);
        e.add_fx(&b2, &slot("dly", "AUDelay"), true);
    }));
    cx.run_until_parked();
    let row = |unit: &str, track: &str, label: &str, cx: &mut VisualTestContext| {
        let items = t.update(cx, |t, cx| t.insert_menu(track, unit, cx));
        items.into_iter().find_map(|i| match i { MenuItem::Item { label: l, act, disabled, .. } if l.as_ref() == label => Some((act, disabled)), _ => None }).expect(label)
    };
    assert!(row("eq", &b, "Paste Plug-in", cx).1, "grey while nothing is copied");
    let (copy, _) = row("comp", &a, "Copy Plug-in", cx);
    cx.update(|w, cx| copy(w, cx));
    let (paste, off) = row("eq", &b, "Paste Plug-in", cx);
    assert!(!off);
    cx.update(|w, cx| paste(w, cx));
    cx.run_until_parked();
    assert_eq!(names(&doc, &b, cx), ["AUNBandEQ", "AUDynamicsProcessor", "AUDelay"]);
    let ratio = doc.read_with(cx, |d, _| editor_core::fx_copy::find(&d.song, &b).unwrap().fx[1].params.get("ratio").copied());
    assert_eq!(ratio, Some(0.25), "with its settings");
}

#[gpui::test]
fn on_the_timeline_cmd_v_pastes_whatever_was_copied_last(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (a, clip) = t.read_with(cx, |t, _| { let tr = t.data.project.tracks.iter().find(|x| !x.clips.is_empty()).unwrap(); (tr.id.clone(), tr.clips[0].id.clone()) });
    let a2 = a.clone();
    doc.update(cx, |d, cx| d.write("Set Up", cx, |e| e.add_fx(&a2, &slot("comp", "AUDynamicsProcessor"), true)));
    doc.update(cx, |d, cx| d.select_track(Some(a.clone()), cx));
    cx.run_until_parked();
    let step = |cx: &mut VisualTestContext| doc.read_with(cx, |d, _| d.last_step.clone().unwrap_or_default());
    // Plug-ins first, then clips: the clips paste, no plug-in.
    doc.update(cx, |d, cx| { d.copy_fx(&a, &["comp".into()], cx); });
    t.update(cx, |t, cx| { t.sel.replace(vec![clip.clone()]); t.copy(cx); });
    assert!(!t.read_with(cx, |t, cx| t.can_now(cx).fx_copied), "the clips are the newest copy");
    t.update(cx, |t, cx| t.paste(cx));
    cx.run_until_parked();
    assert_eq!((step(cx), names(&doc, &a, cx).len()), ("Paste".to_string(), 1), "the clip pasted, no plug-in");
    // Then plug-ins again: they go at the end of the selected track's chain, no clip.
    doc.update(cx, |d, cx| { d.copy_fx(&a, &["comp".into()], cx); });
    assert!(t.read_with(cx, |t, cx| t.can_now(cx).fx_copied));
    t.update(cx, |t, cx| t.paste(cx));
    cx.run_until_parked();
    assert_eq!((step(cx), names(&doc, &a, cx).len()), ("Paste Plug-in".to_string(), 2), "a plug-in pasted at the chain's end, no clip");
}
