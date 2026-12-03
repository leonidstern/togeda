//! An agent's edits in the Chat (web ui/Collab.tsx EditGroup and AgentActions): one card per ask (all its runs) or per
//! run of a terminal agent: what it did in a few words, the bars it changed (a click shows them), and Listen, Before /
//! After, Revert (All) and Keep (All), with Show Steps for the command lines behind it.
use super::side::{author_name, place_of};
use super::state::{Doc, DocEvent};
use crate::kit::{theme, Push};
use editor_core::agent_say::{group_edits, say_edit};
use gpui::{App, Entity, FontWeight, SharedString, div, prelude::*, px};
use project::edit::agent_edits::AgentEdit;

/// Most phrases a card lists before "and N more".
const MAX: usize = 6;

/// The Chat's cards for the open agent edits, newest first.
pub fn cards(doc: &Entity<Doc>, cx: &App) -> Vec<gpui::AnyElement> {
    let d = doc.read(cx);
    let edits = d.open_agent_edits();
    let threads: Vec<Option<&str>> = edits.iter().map(|e| e.thread.as_deref()).collect();
    group_edits(&threads).into_iter().map(|g| card(doc, &edits.iter().enumerate().filter(|(i, _)| g.contains(i)).map(|(_, e)| e.clone()).collect::<Vec<_>>(), cx)).collect()
}

fn card(doc: &Entity<Doc>, es: &[AgentEdit], cx: &App) -> gpui::AnyElement {
    let d = doc.read(cx);
    let ids: Vec<String> = es.iter().map(|e| e.id.clone()).collect();
    let key = ids.join(",");
    let all = es.len() > 1;
    let newest = &es[0];
    let said: Vec<_> = es.iter().map(|e| say_edit(&e.what, Some(&d.song))).collect();
    let mut rows: Vec<String> = vec![];
    for p in said.iter().flat_map(|s| s.phrases.iter()) { if !rows.contains(p) { rows.push(p.clone()); } }
    let more = rows.len().saturating_sub(MAX);
    rows.truncate(MAX);
    let steps: Vec<String> = said.iter().flat_map(|s| s.steps.iter().cloned()).collect();
    let open = d.agent.steps_open.contains(&key);
    let before = d.hear_before.as_deref() == Some(key.as_str());
    // Where it changed notes or clips (a track's own settings have no bars to point at).
    let places: Vec<(String, f64)> = es.iter().flat_map(|e| d.agent_places_cached(&e.id)).filter(|p| !p.whole).map(|p| {
        let (txt, _) = place_of(&d.song, &serde_json::json!({ "k": "time", "s": p.s, "e": p.e, "track": p.track }));
        (txt.unwrap_or_default(), p.s)
    }).take(6).collect();
    let (doc_l, doc_b, doc_r, doc_k, doc_s) = (doc.clone(), doc.clone(), doc.clone(), doc.clone(), doc.clone());
    let (ids_l, ids_r, ids_k) = (ids.clone(), ids.clone(), ids.clone());
    let (key_b, key_s) = (key.clone(), key.clone());
    div()
        .id(SharedString::from(format!("edit-{key}")))
        .flex()
        .flex_col()
        .gap(theme::sp(1.))
        .px(theme::sp(2.))
        .py(theme::sp(1.5))
        .rounded(px(theme::R2))
        .bg(theme::c(theme::FILL_2))
        .child(div().text_size(px(theme::T_XS)).font_weight(FontWeight::MEDIUM).text_color(theme::c(theme::FG_2))
            .child(format!("{} changed the project{}", author_name(&newest.by), if all { format!(" · {} edits", es.len()) } else { String::new() })))
        .children(rows.into_iter().map(|r| div().text_size(px(theme::T_BASE)).child(format!("· {r}"))))
        .when(more > 0, |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(format!("and {more} more"))))
        .children(places.into_iter().enumerate().map(|(i, (txt, tick))| {
            let doc = doc.clone();
            div().id(SharedString::from(format!("edit-{key}-at{i}"))).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).cursor_pointer()
                .child(format!("{txt} ›"))
                .on_click(move |_, _, cx| doc.update(cx, |_, cx| cx.emit(DocEvent::Show { tick })))
        }))
        .when(open, |d| d.children(steps.into_iter().map(|s| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s))))
        // A run whose commits carry no time (older `togeda new`) says nothing rather than "20790 days ago".
        .when(newest.at > 0.0, |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(super::ago(newest.at, super::now_ms()))))
        .child(
            div().flex().flex_wrap().items_center().gap(theme::sp(1.5))
                .child(Push::new(SharedString::from(format!("listen-{key}")), "Listen").small().on_click(move |_, _, cx| doc_l.update(cx, |d, cx| d.listen_edits(&ids_l, cx))))
                .child(Push::new(SharedString::from(format!("hear-{key}")), if before { "After" } else { "Before" }).small().on_click(move |_, _, cx| doc_b.update(cx, |d, cx| d.hear(&key_b, !before, cx))))
                .child(Push::new(SharedString::from(format!("revert-{key}")), if all { "Revert All" } else { "Revert" }).small().on_click(move |_, _, cx| { doc_r.update(cx, |d, cx| { d.revert_edits(&ids_r, cx); }) }))
                .child(Push::new(SharedString::from(format!("keep-{key}")), if all { "Keep All" } else { "Keep" }).small().on_click(move |_, _, cx| doc_k.update(cx, |d, cx| d.keep_edits(&ids_k, cx))))
                .child(Push::new(SharedString::from(format!("steps-{key}")), if open { "Hide Steps" } else { "Show Steps" }).small().on_click(move |_, _, cx| doc_s.update(cx, |d, cx| d.toggle_steps(&key_s, cx)))),
        )
        .into_any_element()
}
