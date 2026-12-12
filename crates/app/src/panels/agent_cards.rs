//! An agent's edits in the Chat (Leo 2026-12-03, quieter agent chat, picks 1, 3 and 5): one message per ask, or per
//! terminal agent's runs until the person writes, in time order with the other messages. It says what changed in one
//! line (only what still shows: runs the ask took back are left out), the bars it changed (a click shows them), and
//! Listen, Before / After (only when it changed something you can hear: not for names or colors) and Revert. No Keep: an edit stays unless you revert it. Revert turns the message into
//! "Reverted" in place. No ··· menu and no command lines (Leo 2026-12-08: "no need details", "remove it").
use super::agent_state::EditGroup;
use super::side::{author_name, chat_clock, place_of, track_color};
use super::state::{Doc, DocEvent};
use crate::kit::{glyph::Fit, theme, Push};
use editor_core::agent_say::say_edit;
use gpui::{App, Entity, FontWeight, SharedString, div, prelude::*, px};

/// Most phrases a message lists before "and N more".
const MAX: usize = 6;

/// One agent message of the Chat: its time, the ask it answers, and how it draws.
pub struct Card { pub at: f64, pub thread: Option<String>, pub el: gpui::AnyElement }

/// The Chat's agent messages, oldest first (as `Doc::agent_groups` last read them).
pub fn cards(doc: &Entity<Doc>, cx: &App) -> Vec<Card> {
    let groups = doc.read(cx).agent_groups_kept();
    let playing = project::edit::agent_edits::playing_tracks(&doc.read(cx).song);
    groups.iter().map(|g| Card { at: g.at, thread: g.thread.clone(), el: card(doc, g, &playing, cx) }).collect()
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

/// What a message's Revert takes back: every run of the ask not reverted before (newest first), so a value it changed
/// twice goes back to what the ask found; values the person changed since stay.
pub fn revert_ids(d: &Doc, g: &EditGroup) -> Vec<String> {
    g.edits.iter().filter(|e| !d.reverted_edits.contains(&e.id)).map(|e| e.id.clone()).collect()
}

fn card(doc: &Entity<Doc>, g: &EditGroup, playing: &std::collections::HashSet<String>, cx: &App) -> gpui::AnyElement {
    let d = doc.read(cx);
    let key = g.key.clone();
    let ids: Vec<String> = g.edits.iter().map(|e| e.id.clone()).collect();
    let mut rows = phrases(d, g);
    let more = rows.len().saturating_sub(MAX);
    rows.truncate(MAX);
    // One sentence: the phrases after the first start in lower case ("Added the Pad track, set Bass to −3 dB.").
    // Only a leading verb goes lower case: a phrase that starts with a name (a track, a plug-in) keeps it.
    const VERBS: [&str; 15] = ["Added", "Set", "Panned", "Removed", "Moved", "Deleted", "Renamed", "Cleared", "Turned", "Bypassed", "Made", "Inserted", "Duplicated", "Copied", "Changed"];
    let rows: Vec<String> = rows.into_iter().enumerate().map(|(i, r)| match VERBS.iter().find(|v| r.starts_with(&format!("{v} "))) {
        Some(v) if i > 0 => format!("{}{}", v.to_lowercase(), &r[v.len()..]),
        _ => r,
    }).collect();
    let line = format!("{}{}", rows.join(", "), if more > 0 { format!(", and {more} more.") } else { ".".into() });
    let before = d.hear_before.as_deref() == Some(key.as_str());
    // Listen and Before / After only where there is something to hear; a rename or a color keeps Revert alone (Leo
    // 2026-12-10, "if its names or so just keep revert").
    let heard = d.group_heard(g, playing);
    // Where it changed notes or clips (a track's own settings have no bars to point at).
    let places: Vec<(String, (f64, f64, String), Option<u32>)> = if g.reverted { vec![] } else {
        g.edits.iter().zip(&g.left).filter(|(_, l)| **l).flat_map(|(e, _)| d.agent_places_cached(&e.id)).filter(|p| !p.whole).map(|p| {
            let at = serde_json::json!({ "k": "time", "s": p.s, "e": p.e, "track": p.track });
            let (txt, _) = place_of(&d.song, &at);
            (txt.unwrap_or_default(), (p.s, p.e, p.track.clone()), track_color(&d.song, &at))
        }).take(6).collect()
    };
    let (doc_l, doc_b, doc_r) = (doc.clone(), doc.clone(), doc.clone());
    let ids_r = revert_ids(d, g);
    let ids_l = ids.clone();
    let key_b = key.clone();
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
        .bg(super::side::bubble(&format!("agent:{}", g.edits[0].by.to_lowercase().trim_start_matches("agent:")))) // its author's light color, as its other messages (Leo 2026-12-08)
        .child(
            div().flex().items_center().gap(theme::sp(1.5)).min_h(theme::sp(4.))
                .child(div().min_w_0().font_weight(FontWeight::NORMAL).child(author_name(&g.edits[0].by)))
                // A run whose commits carry no time (older `togeda new`) says nothing rather than "20790 days ago".
                .when(g.at > 0.0, |d| d.child(div().flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(chat_clock(g.at)))),
        )
        .child(div().text_size(px(theme::T_BASE)).when(g.reverted, |d| d.text_color(theme::c(theme::FG_3))).child(line))
        .children(places.into_iter().enumerate().map(|(i, (txt, (s, e, track), col))| {
            let doc = doc.clone();
            // The track's color as a small square before the place (Leo 2026-12-08, "accents on bar or instrument").
            // One line inside the bubble: a long track or clip name ends in "…" (issue #903, design-system rule 7), the
            // "›" stays. A click selects those bars on that track and shows them (issue #900).
            crate::targets::mark(div().id(SharedString::from(format!("edit-{key}-at{i}"))), &txt, "control")
                .flex().items_center().gap(theme::sp(1.)).min_w_0().mx(-theme::sp(0.5)).px(theme::sp(0.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).cursor_pointer()
                .when_some(col, |d, c| d.child(div().flex_none().size(theme::sp(3.)).bg(theme::c(c))))
                .child(div().name_line().child(txt))
                .child(div().flex_none().child("›"))
                .on_click(move |_, _, cx| doc.update(cx, |_, cx| cx.emit(DocEvent::ShowBars { s, e, track: track.clone() })))
        }))
        .when(g.reverted, |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Reverted")))
        .when(!g.reverted, |d| d.child(
            div().flex().items_center().gap(theme::sp(1.5)).pt(theme::sp(0.5))
                .when(heard, |r| r
                    .child(Push::new(SharedString::from(format!("listen-{key}")), "Listen").small().on_click(move |_, _, cx| doc_l.update(cx, |d, cx| d.listen_edits(&ids_l, cx))))
                    .child(Push::new(SharedString::from(format!("hear-{key}")), if before { "After" } else { "Before" }).small().on_click(move |_, _, cx| doc_b.update(cx, |d, cx| d.hear(&key_b, !before, cx)))))
                .child(Push::new(SharedString::from(format!("revert-{key}")), "Revert").small().on_click(move |_, _, cx| { doc_r.update(cx, |d, cx| { d.revert_edits(&ids_r, cx); }) })),
        ))
        .into_any_element()
}
