//! A Chat message's words as text you can select and copy (Leo 2026-12-07, "text in chat pls align it and make it
//! copyable"): drag over them, double-click a word or triple-click the whole message, then Cmd+C (the Chat keeps the
//! keys while a selection is there; Esc or a press elsewhere lets go). No right-click menu on messages: keys only (Leo
//! 2026-12-10, "just make text selectable and copy with shortcuts"). One selection in the whole Chat at a time, kept by
//! the side panel. A drag held at or past the Chat's top or bottom edge scrolls it, faster the further out, and the
//! selection follows the pointer over the words scrolling under it (#947), as a Mac's text does.
use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{div, prelude::*, ClipboardItem, FocusHandle, HighlightStyle, MouseButton, Pixels, Point, ScrollHandle, SharedString, StyledText, TextLayout};

use crate::kit::theme;

/// What is selected: the message (its id) and the byte range in its words, from where the press was to where it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sel { pub msg: String, pub anchor: usize, pub head: usize, pub dragging: bool }

impl Sel {
    pub fn range(&self) -> Range<usize> { self.anchor.min(self.head)..self.anchor.max(self.head) }
}

/// The Chat's one selection, shared by every message's words, the side panel's Copy and the scroll at the edge.
pub type Shared = Rc<SelCell>;

/// The selection (what `borrow()` and `borrow_mut()` reach) and the drag holding it.
#[derive(Default)]
pub struct SelCell { sel: RefCell<Option<Sel>>, drag: RefCell<Drag> }

impl std::ops::Deref for SelCell {
    type Target = RefCell<Option<Sel>>;
    fn deref(&self) -> &Self::Target { &self.sel }
}

/// A held drag over a message's words: those words and their layout as last drawn, where the pointer is (window px),
/// and the edge scroll's frame steps (one chain at a time; the last frame's time).
#[derive(Default)]
struct Drag { layout: Option<(TextLayout, SharedString)>, ptr: Option<Point<Pixels>>, ticking: bool, at: Option<std::time::Instant> }

/// Find in the Chat's matches in one message's words (#912): all of them lit in the selected-time color, the current
/// one also underlined in the accent. Empty while the find is closed.
#[derive(Clone, Copy, Default)]
pub struct Lit<'a> { pub found: &'a [Range<usize>], pub current: Option<&'a Range<usize>> }

/// The words of one message, `body`, with its "@Name"s in the accent color; selectable when `sel` is given.
pub fn body(msg: &str, body: &str, mentions: &[String], sel: Option<(&Shared, &FocusHandle)>) -> gpui::AnyElement { body_lit(msg, body, mentions, sel, Lit::default()) }

/// `body` with Find's matches lit.
pub fn body_lit(msg: &str, body: &str, mentions: &[String], sel: Option<(&Shared, &FocusHandle)>, lit: Lit) -> gpui::AnyElement {
    let accent = HighlightStyle { color: Some(theme::c(theme::ACCENT)), ..Default::default() };
    let picked = HighlightStyle {
        background_color: Some(theme::c(crate::kit::states::look(crate::kit::states::Control::TextField, crate::kit::states::State::On).mark.unwrap_or(theme::ACCENT_PICK))),
        ..Default::default()
    };
    let mention_spans = editor_core::chat::mention_spans(body, mentions);
    let fits = |r: &&Range<usize>| r.start < r.end && r.end <= body.len() && body.is_char_boundary(r.start) && body.is_char_boundary(r.end);
    let found: Vec<Range<usize>> = lit.found.iter().filter(fits).cloned().collect();
    let current = lit.current.filter(fits).cloned();
    let found_style = HighlightStyle { background_color: Some(theme::c(theme::SEL_TIME)), ..Default::default() };
    let current_style = HighlightStyle {
        background_color: Some(theme::c(theme::SEL_TIME)),
        underline: Some(gpui::UnderlineStyle { thickness: gpui::px(theme::LINE_W), color: Some(theme::c(theme::ACCENT)), wavy: false }),
        ..Default::default()
    };
    let Some((shared, focus)) = sel else {
        return StyledText::new(body.to_string()).with_highlights(runs_found(mention_spans, None, &found, current, [accent, picked, found_style, current_style])).into_any_element();
    };
    let range = shared.borrow().as_ref().filter(|s| s.msg == msg).map(Sel::range).filter(|r| !r.is_empty());
    let words = SharedString::from(body.to_string());
    let text = StyledText::new(words.clone()).with_highlights(runs_found(mention_spans, range, &found, current, [accent, picked, found_style, current_style]));
    let layout = text.layout().clone();
    let (s_down, s_move, s_up, s_drawn, f_down) = (shared.clone(), shared.clone(), shared.clone(), shared.clone(), focus.clone());
    let (m_down, m_move, m_drawn) = (msg.to_string(), msg.to_string(), msg.to_string());
    let (l_move, l_drawn, w_drawn) = (layout.clone(), layout.clone(), words.clone());
    div()
        // The dragged message's words as just laid out: the edge scroll reads the selection's head from them.
        .on_children_prepainted(move |_, _, _| {
            if s_drawn.sel.borrow().as_ref().is_some_and(|s| s.dragging && s.msg == m_drawn) { s_drawn.drag.borrow_mut().layout = Some((l_drawn.clone(), w_drawn.clone())); }
        })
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
            { let mut d = s_down.drag.borrow_mut(); d.layout = Some((layout.clone(), words.clone())); d.ptr = Some(ev.position); }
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

/// While words are being drag-selected, a watcher over the whole window: the drag follows the pointer anywhere (a
/// message's own listener hears only moves over it), a press let go anywhere ends it, and the pointer at or past the
/// Chat's top or bottom edge (`scroll`'s bounds) scrolls it, the selection following.
pub fn drag_watch(shared: &Shared, scroll: &ScrollHandle) -> Option<gpui::AnyElement> {
    if !shared.sel.borrow().as_ref().is_some_and(|s| s.dragging) { return None; }
    let (s_move, s_up, h) = (shared.clone(), shared.clone(), scroll.clone());
    Some(gpui::canvas(|_, _, _| (), move |_, _, window, _| {
        let (s, h) = (s_move.clone(), h.clone());
        window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, window, _| {
            if phase != gpui::DispatchPhase::Capture { return; }
            if ev.pressed_button != Some(MouseButton::Left) { let_go(&s); return; }
            s.drag.borrow_mut().ptr = Some(ev.position);
            if follow(&s) { window.refresh(); }
            edge_frames(&s, &h, window);
        });
        let s = s_up.clone();
        window.on_mouse_event(move |ev: &gpui::MouseUpEvent, phase, _, _| if phase == gpui::DispatchPhase::Capture && ev.button == MouseButton::Left { let_go(&s); });
    }).absolute().size_0().into_any_element())
}

/// The drag ends: the selection stays, the edge scroll stops at its next frame.
fn let_go(shared: &SelCell) {
    if let Some(s) = shared.sel.borrow_mut().as_mut() { s.dragging = false; }
    let mut d = shared.drag.borrow_mut();
    (d.layout, d.ptr) = (None, None);
}

/// The selection's head to the words under the pointer, as last drawn (the start or end of the message past its top or
/// bottom). True when it moved.
fn follow(shared: &SelCell) -> bool {
    let d = shared.drag.borrow();
    let (Some((layout, words)), Some(p)) = (d.layout.as_ref(), d.ptr) else { return false };
    let mut s = shared.sel.borrow_mut();
    let Some(sel) = s.as_mut().filter(|s| s.dragging) else { return false };
    let at = clamp_index(words, layout.index_for_position(p).unwrap_or_else(|i| i));
    if at == sel.head { return false; }
    sel.head = at;
    true
}

/// How fast the Chat scrolls for the drag now, px a second (positive: down, toward the newest; 0: not at an edge, or
/// already at that end).
fn edge_speed(shared: &SelCell, scroll: &ScrollHandle) -> f32 {
    let Some(p) = shared.drag.borrow().ptr.filter(|_| shared.sel.borrow().as_ref().is_some_and(|s| s.dragging)) else { return 0.0 };
    let b = scroll.bounds();
    let (down, max) = (-f32::from(scroll.offset().y), f32::from(scroll.max_offset().y));
    let v = editor_core::edit::edge_scroll_speed(f32::from(p.y), f32::from(b.top()), f32::from(b.bottom()), down > 0.0);
    if v > 0.0 && down >= max { 0.0 } else { v }
}

/// Starts the frame steps when the pointer reached an edge (one chain at a time; it ends itself).
fn edge_frames(shared: &Shared, scroll: &ScrollHandle, window: &mut gpui::Window) {
    if shared.drag.borrow().ticking || edge_speed(shared, scroll) == 0.0 { return; }
    { let mut d = shared.drag.borrow_mut(); (d.ticking, d.at) = (true, None); }
    let (s, h) = (shared.clone(), scroll.clone());
    window.on_next_frame(move |window, cx| edge_frame(s, h, window, cx));
}

/// One frame: the Chat moves on by the speed times the time since the last frame and the selection follows the pointer
/// over the words as drawn last frame; then the next frame, until the drag ends or leaves the edge.
fn edge_frame(shared: Shared, scroll: ScrollHandle, window: &mut gpui::Window, cx: &mut gpui::App) {
    let v = edge_speed(&shared, &scroll);
    if follow(&shared) { window.refresh(); }
    if v == 0.0 { let mut d = shared.drag.borrow_mut(); (d.ticking, d.at) = (false, None); return; }
    let now = cx.background_executor().now();
    let dt = { let mut d = shared.drag.borrow_mut(); let dt = d.at.map(|t| now.saturating_duration_since(t).as_secs_f64()); d.at = Some(now); dt };
    let (off, max) = (scroll.offset(), scroll.max_offset().y);
    let y = (off.y - gpui::px(editor_core::edit::edge_scroll_step(v, dt) as f32)).clamp(-max, gpui::px(0.0));
    scroll.set_offset(gpui::point(off.x, y));
    window.refresh();
    window.on_next_frame(move |window, cx| edge_frame(shared, scroll, window, cx));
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
    runs_found(mentions, sel, &[], None, [accent, picked, HighlightStyle::default(), HighlightStyle::default()])
}

/// `runs` with Find's matches (`found`, the `current` one) too: a match keeps a mention's color and takes the found
/// style; selected words take the picked style alone. `styles`: accent, picked, found, current. With no matches it is
/// `runs` exactly.
pub fn runs_found(mentions: Vec<Range<usize>>, sel: Option<Range<usize>>, found: &[Range<usize>], current: Option<Range<usize>>, styles: [HighlightStyle; 4]) -> Vec<(Range<usize>, HighlightStyle)> {
    let [accent, picked, lit, now] = styles;
    if found.is_empty() && current.is_none() { return runs_plain(mentions, sel, accent, picked); }
    // Cut at every edge, then style each piece by what covers it; neighbours of one style join again.
    let mut cuts: Vec<usize> = mentions.iter().chain(found).chain(sel.iter()).chain(current.iter()).flat_map(|r| [r.start, r.end]).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let has = |rs: &[Range<usize>], a: usize, b: usize| rs.iter().any(|r| r.start <= a && b <= r.end);
    let mut v: Vec<(Range<usize>, HighlightStyle)> = vec![];
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let style = if sel.as_ref().is_some_and(|s| s.start <= a && b <= s.end) { Some(picked) } else {
            let mut st: Option<HighlightStyle> = None;
            for (on, s) in [(has(&mentions, a, b), accent), (has(found, a, b), lit), (current.as_ref().is_some_and(|c| c.start <= a && b <= c.end), now)] {
                if on { st = Some(match st { Some(x) => x.highlight(s), None => s }); }
            }
            st
        };
        let Some(style) = style else { continue };
        match v.last_mut() {
            Some((r, s)) if r.end == a && *s == style => r.end = b,
            _ => v.push((a..b, style)),
        }
    }
    v
}

fn runs_plain(mentions: Vec<Range<usize>>, sel: Option<Range<usize>>, accent: HighlightStyle, picked: HighlightStyle) -> Vec<(Range<usize>, HighlightStyle)> {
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

    /// #912: Find's matches are lit (a mention inside keeps its color too), the current one has its own style, and
    /// selected words still show as selected.
    #[test]
    fn find_matches_are_lit_and_the_selection_wins() {
        let st = |n: u8| HighlightStyle { fade_out: Some(n as f32 / 10.0), ..Default::default() };
        let (accent, picked, lit, now) = (HighlightStyle { underline: Some(Default::default()), ..Default::default() }, st(1), st(2), st(3));
        let r = runs_found(vec![0..4], None, &[2..6, 8..10], Some(8..10), [accent, picked, lit, now]);
        let (both, cur) = (accent.highlight(lit), lit.highlight(now));
        assert_eq!(r, vec![(0..2, accent), (2..4, both), (4..6, lit), (8..10, cur)]);
        assert_eq!(runs_found(vec![], Some(0..9), &[2..6], None, [accent, picked, lit, now]), vec![(0..9, picked)], "selected words show as selected");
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
