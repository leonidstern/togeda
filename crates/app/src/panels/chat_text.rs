//! A Chat message's words as text you can select and copy (Leo 2026-12-07, "text in chat pls align it and make it
//! copyable"): drag over them, double-click a word or triple-click the whole message, then Cmd+C (the Chat keeps the
//! keys while a selection is there; Esc or a press elsewhere lets go). A right-click opens the message's menu, whose
//! Copy takes the selection, or the whole message when nothing is selected (side.rs `msg_items`). One selection in the whole Chat at a time, kept by the side panel.
use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{div, prelude::*, ClipboardItem, FocusHandle, HighlightStyle, MouseButton, StyledText};

use crate::kit::theme;

/// What is selected: the message (its id) and the byte range in its words, from where the press was to where it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sel { pub msg: String, pub anchor: usize, pub head: usize, pub dragging: bool }

impl Sel {
    pub fn range(&self) -> Range<usize> { self.anchor.min(self.head)..self.anchor.max(self.head) }
}

/// The Chat's one selection, shared by every message's words and the side panel's Copy.
pub type Shared = Rc<RefCell<Option<Sel>>>;

/// The words of one message, `body`, with its "@Name"s in the accent color; selectable when `sel` is given.
pub fn body(msg: &str, body: &str, mentions: &[String], sel: Option<(&Shared, &FocusHandle)>) -> gpui::AnyElement {
    let accent = HighlightStyle { color: Some(theme::c(theme::ACCENT)), ..Default::default() };
    let picked = HighlightStyle {
        background_color: Some(theme::c(crate::kit::states::look(crate::kit::states::Control::TextField, crate::kit::states::State::On).mark.unwrap_or(theme::ACCENT_PICK))),
        ..Default::default()
    };
    let mention_spans = editor_core::chat::mention_spans(body, mentions);
    let Some((shared, focus)) = sel else {
        return StyledText::new(body.to_string()).with_highlights(mention_spans.into_iter().map(|r| (r, accent))).into_any_element();
    };
    let range = shared.borrow().as_ref().filter(|s| s.msg == msg).map(Sel::range).filter(|r| !r.is_empty());
    let text = StyledText::new(body.to_string()).with_highlights(runs(mention_spans, range, accent, picked));
    let layout = text.layout().clone();
    let (s_down, s_move, s_up, f_down) = (shared.clone(), shared.clone(), shared.clone(), focus.clone());
    let (m_down, m_move, words) = (msg.to_string(), msg.to_string(), body.to_string());
    let l_move = layout.clone();
    div()
        .id(gpui::SharedString::from(format!("chat-text-{msg}")))
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            let at = clamp_index(&words, layout.index_for_position(ev.position).unwrap_or_else(|i| i));
            let (anchor, head) = match ev.click_count {
                1 => (at, at),
                2 => { let w = word_at(&words, at); (w.start, w.end) }
                _ => (0, words.len()),
            };
            *s_down.borrow_mut() = Some(Sel { msg: m_down.clone(), anchor, head, dragging: ev.click_count == 1 });
            window.focus(&f_down, cx);
            cx.stop_propagation();
            window.refresh();
        })
        .on_mouse_move(move |ev, window, _| {
            let mut s = s_move.borrow_mut();
            let Some(sel) = s.as_mut().filter(|s| s.dragging && s.msg == m_move) else { return };
            if ev.pressed_button != Some(MouseButton::Left) { sel.dragging = false; return; }
            let at = l_move.index_for_position(ev.position).unwrap_or_else(|i| i);
            let at = clamp_index(&l_move.text(), at);
            if at != sel.head { sel.head = at; window.refresh(); }
        })
        .on_mouse_up(MouseButton::Left, move |_, _, _| { if let Some(s) = s_up.borrow_mut().as_mut() { s.dragging = false; } })
        .child(text)
        .into_any_element()
}

/// The words a selection covers in `body` (empty when it is a caret or on another message).
pub fn selected<'a>(sel: &Option<Sel>, msg: &str, body: &'a str) -> Option<&'a str> {
    let r = sel.as_ref().filter(|s| s.msg == msg)?.range();
    (!r.is_empty()).then(|| body.get(r)).flatten()
}

/// Puts `text` on the clipboard.
pub fn copy(text: &str, cx: &mut gpui::App) { cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())); }

/// The highlight runs for a message's words: the selection in the picked color, the mentions in the accent color
/// around it (GPUI wants them in order and not overlapping).
pub fn runs(mentions: Vec<Range<usize>>, sel: Option<Range<usize>>, accent: HighlightStyle, picked: HighlightStyle) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut v: Vec<(Range<usize>, HighlightStyle)> = vec![];
    for m in mentions {
        match &sel {
            Some(s) if s.start < m.end && m.start < s.end => {
                if m.start < s.start { v.push((m.start..s.start, accent)); }
                if s.end < m.end { v.push((s.end..m.end, accent)); }
            }
            _ => v.push((m, accent)),
        }
    }
    if let Some(s) = sel { v.push((s, picked)); }
    v.sort_by_key(|(r, _)| r.start);
    v
}

/// The word around byte `at` (a run of letters and digits), or the one character there.
pub fn word_at(s: &str, at: usize) -> Range<usize> {
    use unicode_segmentation::UnicodeSegmentation;
    for (i, w) in s.split_word_bound_indices() {
        if at >= i && at < i + w.len() { return i..i + w.len(); }
    }
    s.len()..s.len()
}

fn clamp_index(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) { i -= 1; }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_over_a_mention_splits_it() {
        let (a, p) = (HighlightStyle { underline: Some(Default::default()), ..Default::default() }, HighlightStyle::default());
        let r: Vec<_> = runs(vec![0..4, 10..14], Some(2..12), a, p).into_iter().map(|(r, h)| (r, h == a)).collect();
        assert_eq!(r, vec![(0..2, true), (2..12, false), (12..14, true)]);
        assert_eq!(runs(vec![0..4], None, a, p).len(), 1);
    }

    #[test]
    fn double_click_takes_the_word() {
        let s = "Demo Song: 120 BPM";
        assert_eq!(&s[word_at(s, 6)], "Song");
        assert_eq!(&s[word_at(s, 12)], "120");
    }

    #[test]
    fn the_selected_words_are_the_ones_dragged_over() {
        let sel = Some(Sel { msg: "m1".into(), anchor: 10, head: 5, dragging: false });
        assert_eq!(selected(&sel, "m1", "make this cooking video"), Some("this "));
        assert_eq!(selected(&sel, "m2", "make this cooking video"), None, "another message's words aren't selected");
        let caret = Some(Sel { msg: "m1".into(), anchor: 3, head: 3, dragging: false });
        assert_eq!(selected(&caret, "m1", "make"), None);
    }
}
