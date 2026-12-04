//! An agent's edits in the Chat (Leo 2026-12-03, quieter agent chat, picks 1, 3 and 5): one message per ask, or per
//! terminal agent's runs until the person writes, in time order with the other messages. It says what changed in one
//! line (only what still shows: runs the ask took back are left out), the bars it changed (a click shows them), and
//! Listen, Before / After and Revert. No Keep: an edit stays unless you revert it. Revert turns the message into
//! "Reverted" in place. Show Steps (the command lines behind it) is in the message's ··· and right-click menu.
use super::agent_state::EditGroup;
use super::side::{author_name, chat_clock, place_of};
use super::state::{Doc, DocEvent};
use crate::kit::{theme, MenuItem, Push};
use editor_core::agent_say::say_edit;
use gpui::{App, Entity, FontWeight, SharedString, div, prelude::*, px};

/// Most phrases a message lists before "and N more".
const MAX: usize = 6;

/// One agent message of the Chat: its time, the ask it answers, and how it draws.
pub struct Card { pub at: f64, pub thread: Option<String>, pub el: gpui::AnyElement }

/// The Chat's agent messages, oldest first (as `Doc::agent_groups` last read them).
pub fn cards(doc: &Entity<Doc>, cx: &App) -> Vec<Card> {
    let groups = doc.read(cx).agent_groups_kept();
    groups.iter().map(|g| Card { at: g.at, thread: g.thread.clone(), el: card(doc, g, cx) }).collect()
}

/// What a message says: one phrase per thing still changed, newest run first, each once.
pub fn phrases(d: &Doc, g: &EditGroup) -> Vec<String> {
    let mut rows: Vec<String> = vec![];
    for (e, _) in g.edits.iter().zip(&g.left).filter(|(_, l)| **l || g.reverted) {
        let s = say_edit(&e.what, Some(&d.song));
        let ps = if s.phrases.is_empty() { vec![if s.say.is_empty() { e.what.clone() } else { s.say }] } else { s.phrases };
        for p in ps { if !rows.contains(&p) { rows.push(p); } }
    }
    rows
}

/// The message's ··· and right-click menu: Show Steps (or Hide Steps).
pub fn menu_items(doc: &Entity<Doc>, key: &str, cx: &App) -> Vec<MenuItem> {
    let open = doc.read(cx).agent.steps_open.contains(key);
    let (doc, key) = (doc.clone(), key.to_string());
    vec![MenuItem::new(if open { "Hide Steps" } else { "Show Steps" }, move |_, cx| doc.update(cx, |d, cx| d.toggle_steps(&key, cx)))]
}

/// What a message's Revert takes back: every run of the ask not reverted before (newest first), so a value it changed
/// twice goes back to what the ask found; values the person changed since stay.
pub fn revert_ids(d: &Doc, g: &EditGroup) -> Vec<String> {
    g.edits.iter().filter(|e| !d.reverted_edits.contains(&e.id)).map(|e| e.id.clone()).collect()
}

fn card(doc: &Entity<Doc>, g: &EditGroup, cx: &App) -> gpui::AnyElement {
    use crate::kit::icon::{button, Icon};
    let d = doc.read(cx);
    let key = g.key.clone();
    let ids: Vec<String> = g.edits.iter().map(|e| e.id.clone()).collect();
    let mut rows = phrases(d, g);
    let more = rows.len().saturating_sub(MAX);
    rows.truncate(MAX);
    let line = format!("{}{}", rows.join(", "), if more > 0 { format!(", and {more} more.") } else { ".".into() });
    let steps: Vec<String> = g.edits.iter().flat_map(|e| say_edit(&e.what, Some(&d.song)).steps).collect();
    let open = d.agent.steps_open.contains(&key);
    let before = d.hear_before.as_deref() == Some(key.as_str());
    // Where it changed notes or clips (a track's own settings have no bars to point at).
    let places: Vec<(String, f64)> = if g.reverted { vec![] } else {
        g.edits.iter().zip(&g.left).filter(|(_, l)| **l).flat_map(|(e, _)| d.agent_places_cached(&e.id)).filter(|p| !p.whole).map(|p| {
            let (txt, _) = place_of(&d.song, &serde_json::json!({ "k": "time", "s": p.s, "e": p.e, "track": p.track }));
            (txt.unwrap_or_default(), p.s)
        }).take(6).collect()
    };
    let (doc_l, doc_b, doc_r, doc_m, doc_rc) = (doc.clone(), doc.clone(), doc.clone(), doc.clone(), doc.clone());
    let ids_r = revert_ids(d, g);
    let ids_l = ids.clone();
    let (key_b, key_m, key_rc) = (key.clone(), key.clone(), key.clone());
    div()
        .id(SharedString::from(format!("edit-{key}")))
        .flex()
        .flex_col()
        .gap(theme::sp(0.5))
        .max_w(gpui::relative(0.88))
        .min_w_0()
        .self_start()
        .px(theme::sp(2.))
        .py(theme::sp(1.5))
        .rounded(px(theme::R2))
        .bg(theme::c(theme::FILL_2))
        .on_mouse_down(gpui::MouseButton::Right, move |ev: &gpui::MouseDownEvent, _, cx| {
            cx.stop_propagation();
            doc_rc.update(cx, |d, cx| { d.agent.menu = Some((key_rc.clone(), f32::from(ev.position.x), f32::from(ev.position.y))); cx.notify(); });
        })
        .child(
            div().flex().items_center().gap(theme::sp(1.5)).min_h(theme::sp(4.))
                .child(div().min_w_0().font_weight(FontWeight::MEDIUM).child(author_name(&g.edits[0].by)))
                // A run whose commits carry no time (older `togeda new`) says nothing rather than "20790 days ago".
                .when(g.at > 0.0, |d| d.child(div().flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(chat_clock(g.at))))
                .child(div().flex_1())
                .child(button(SharedString::from(format!("edit-more-{key}")), Icon::Dots, "More for this change", false, false)
                    .on_mouse_down(gpui::MouseButton::Left, move |ev: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        doc_m.update(cx, |d, cx| { d.agent.menu = Some((key_m.clone(), f32::from(ev.position.x), f32::from(ev.position.y))); cx.notify(); });
                    })),
        )
        .child(div().text_size(px(theme::T_BASE)).when(g.reverted, |d| d.text_color(theme::c(theme::FG_3))).child(line))
        .children(places.into_iter().enumerate().map(|(i, (txt, tick))| {
            let doc = doc.clone();
            div().id(SharedString::from(format!("edit-{key}-at{i}"))).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).cursor_pointer()
                .child(format!("{txt} ›"))
                .on_click(move |_, _, cx| doc.update(cx, |_, cx| cx.emit(DocEvent::Show { tick })))
        }))
        .when(open, |d| d.children(steps.into_iter().map(|s| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s))))
        .when(g.reverted, |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Reverted")))
        .when(!g.reverted, |d| d.child(
            div().flex().items_center().gap(theme::sp(1.5)).pt(theme::sp(0.5))
                .child(Push::new(SharedString::from(format!("listen-{key}")), "Listen").small().on_click(move |_, _, cx| doc_l.update(cx, |d, cx| d.listen_edits(&ids_l, cx))))
                .child(Push::new(SharedString::from(format!("hear-{key}")), if before { "After" } else { "Before" }).small().on_click(move |_, _, cx| doc_b.update(cx, |d, cx| d.hear(&key_b, !before, cx))))
                .child(Push::new(SharedString::from(format!("revert-{key}")), "Revert").small().on_click(move |_, _, cx| { doc_r.update(cx, |d, cx| { d.revert_edits(&ids_r, cx); }) })),
        ))
        .into_any_element()
}
