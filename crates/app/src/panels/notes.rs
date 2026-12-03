//! The Notes tab (web arrange/ui/Collab.tsx Notes): one text for the whole project that everyone edits (lyrics,
//! credits, mics, delivery specs, to-dos). It is a column of one-line fields that read as one text: Return splits a
//! line, Backspace at the start and Delete at the end join lines, the arrows move between them. Every edit goes into
//! the project's shared `notes` text as the smallest splice (editor_core::notes), so a collaborator typing at the
//! same time keeps their words, and Undo skips it. Stems exports put it in Session info.txt.
use crate::kit::ScrollBar;
use super::state::{Doc, DocEvent};
use crate::kit::{theme, FieldEvent, PastedLines, TextField};
use gpui::{ClipboardItem, Context, Entity, EventEmitter, InteractiveElement, KeyDownEvent, Subscription, Window, div, prelude::*, px};
use crate::{commands, kit::field as kf};

const HINT: &str = "Lyrics, credits, the mic list, delivery specs, to-dos…";

pub struct NotesEditor {
    doc: Entity<Doc>,
    lines: Vec<Entity<TextField>>,
    subs: Vec<Subscription>,
    /// A line and byte offset to put the caret on once the lines are drawn.
    pending: Option<(usize, usize)>,
    /// Select All took every line (one selection can't cross the one-line fields): Copy, Cut and Delete act on the
    /// whole text until a click or another key ends it.
    all: bool,
    _doc: Subscription,
}

impl EventEmitter<()> for NotesEditor {}

impl NotesEditor {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        let sub = cx.subscribe(&doc, |_, _, ev: &DocEvent, cx| if matches!(ev, DocEvent::Changed) { cx.notify() });
        let mut me = NotesEditor { doc, lines: vec![], subs: vec![], pending: None, all: false, _doc: sub };
        let text = me.doc.read(cx).song.notes.clone();
        me.build(&text, cx);
        me
    }

    fn build(&mut self, text: &str, cx: &mut Context<Self>) {
        self.lines.clear();
        self.subs.clear();
        for l in editor_core::notes::lines(text) {
            let f = self.make_line(l, cx);
            self.lines.push(f);
        }
    }
    /// A line's field: typing, Return and a paste of several lines come back here.
    fn make_line(&mut self, text: String, cx: &mut Context<Self>) -> Entity<TextField> {
        let f = cx.new(|cx| { let mut f = TextField::new("", cx); f.bare = true; f.breaks = kf::Breaks::Lines; f.set_text(text, cx); f });
        self.subs.push(cx.subscribe(&f, |this, f, ev: &FieldEvent, cx| match ev {
            FieldEvent::Changed(_) => this.typed(cx),
            FieldEvent::Submit(_) => if let Some(i) = this.index_of(&f) { this.split(i, cx) },
            FieldEvent::Cancel => {}
        }));
        self.subs.push(cx.subscribe(&f, |this, f, ev: &PastedLines, cx| if let Some(i) = this.index_of(&f) { this.paste_lines(i, &ev.0, cx) }));
        f
    }
    fn index_of(&self, f: &Entity<TextField>) -> Option<usize> { self.lines.iter().position(|l| l.entity_id() == f.entity_id()) }
    fn joined(&self, cx: &Context<Self>) -> String { self.lines.iter().map(|l| l.read(cx).text().to_string()).collect::<Vec<_>>().join("\n") }

    /// The fields' text goes into the project (one splice, no Undo step).
    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.joined(cx);
        self.doc.update(cx, |d, cx| d.write_notes(&text, cx));
    }
    /// Return: the line breaks at the caret.
    fn split(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.locked(cx) { return; }
        let (text, at) = { let f = self.lines[i].read(cx); (f.text().to_string(), f.caret().min(f.text().len())) };
        let (a, b) = text.split_at(at);
        let rest = b.to_string();
        self.lines[i].update(cx, |f, cx| f.set_text(a.to_string(), cx));
        let f = self.make_line(rest, cx);
        self.lines.insert(i + 1, f);
        self.pending = Some((i + 1, 0));
        self.typed(cx);
        cx.notify();
    }
    /// Puts the caret on a line (tests and the Notes tab opening).
    pub fn focus_line(&mut self, line: usize, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.lines.get(line).cloned() else { return };
        l.update(cx, |f, cx| f.set_caret(at, cx));
        let h = gpui::Focusable::focus_handle(l.read(cx), cx);
        window.focus(&h, cx);
    }
    /// What each line holds.
    pub fn line_texts(&self, cx: &gpui::App) -> Vec<String> { self.lines.iter().map(|l| l.read(cx).text().to_string()).collect() }
    fn locked(&self, cx: &Context<Self>) -> bool { self.doc.read(cx).read_only }
    /// A paste of several lines: it goes in at the caret (over the selection) and each break starts a line.
    fn paste_lines(&mut self, i: usize, pasted: &str, cx: &mut Context<Self>) {
        if self.locked(cx) { return; }
        let (text, sel) = { let f = self.lines[i].read(cx); (f.text().to_string(), f.selection()) };
        let (new, caret) = editor_core::notes::paste_lines(&text, sel, pasted);
        let mut it = new.into_iter();
        let first = it.next().unwrap_or_default();
        self.lines[i].update(cx, |f, cx| f.set_text(first, cx));
        let mut at = i;
        for l in it {
            at += 1;
            let f = self.make_line(l, cx);
            self.lines.insert(at, f);
        }
        self.pending = Some((at, caret));
        self.typed(cx);
        cx.notify();
    }
    /// The whole text, every line.
    fn all_text(&self, cx: &Context<Self>) -> String { self.joined(cx) }
    /// Select All, Copy, Cut and Delete over every line.
    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.all = true;
        for l in &self.lines { l.update(cx, |f, cx| f.select_whole(cx)); }
        cx.notify();
    }
    fn end_all(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.all) { return; }
        for l in &self.lines { l.update(cx, |f, cx| { let n = f.text().len(); f.set_caret(n, cx); }); }
        cx.notify();
    }
    /// Everything is gone but one empty line (or the typed text), the caret there.
    fn clear_all(&mut self, with: &str, cx: &mut Context<Self>) {
        self.all = false;
        self.lines.truncate(1);
        let n = with.len();
        self.lines[0].update(cx, |f, cx| f.set_text(with.to_string(), cx));
        self.pending = Some((0, n));
        self.typed(cx);
        cx.notify();
    }
    /// A command for the text as a whole while every line is selected. Returns whether it was taken.
    fn whole(&mut self, what: Whole, cx: &mut Context<Self>) -> bool {
        match what {
            Whole::SelectAll => { self.select_all(cx); true }
            _ if !self.all => false,
            Whole::Copy => { cx.write_to_clipboard(ClipboardItem::new_string(self.all_text(cx))); true }
            Whole::Cut => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.all_text(cx)));
                if !self.locked(cx) { self.clear_all("", cx); }
                true
            }
            Whole::Paste => {
                if self.locked(cx) { return true; }
                let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) else { return true };
                let t = editor_core::notes::normalize_breaks(&t);
                let mut it = t.split('\n').map(str::to_string);
                let first = it.next().unwrap_or_default();
                self.clear_all(&first, cx);
                let mut at = 0;
                for l in it {
                    at += 1;
                    let f = self.make_line(l, cx);
                    self.lines.insert(at, f);
                }
                let n = self.lines[at].read(cx).text().len();
                self.pending = Some((at, n));
                self.typed(cx);
                true
            }
        }
    }
    /// Backspace at the start of a line joins it to the one above; Delete at the end takes the one below in.
    fn join(&mut self, upper: usize, cx: &mut Context<Self>) {
        if self.locked(cx) { return; }
        let low = self.lines.remove(upper + 1);
        let tail = low.read(cx).text().to_string();
        let at = self.lines[upper].read(cx).text().len();
        self.lines[upper].update(cx, |f, cx| { let t = format!("{}{tail}", f.text()); f.set_text(t, cx); });
        self.pending = Some((upper, at));
        self.typed(cx);
        cx.notify();
    }
    fn key(&mut self, i: usize, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let m = ev.keystroke.modifiers;
        if self.all {
            // Every line selected: Delete clears them, a typed letter replaces them, anything else lets go.
            let key = ev.keystroke.key.as_str();
            if m.platform || m.control { return false; } // the commands (Copy, Cut...) come as actions
            if self.locked(cx) { if !matches!(key, "up" | "down" | "left" | "right") { return true; } self.end_all(cx); return false; }
            match (key, ev.keystroke.key_char.as_deref()) {
                ("backspace" | "delete" | "enter", _) => self.clear_all("", cx),
                (_, Some(c)) if !m.alt && !c.chars().any(char::is_control) => self.clear_all(c, cx),
                _ => { self.end_all(cx); return false; }
            }
            return true;
        }
        if m.platform || m.control || m.alt || m.shift { return false; }
        let f = self.lines[i].read(cx);
        let (at, len, sel) = (f.caret(), f.text().len(), f.has_selection());
        match ev.keystroke.key.as_str() {
            "backspace" if at == 0 && !sel && i > 0 => self.join(i - 1, cx),
            "delete" if at == len && !sel && i + 1 < self.lines.len() => self.join(i, cx),
            "up" if i > 0 => { self.pending = Some((i - 1, at)); cx.notify(); }
            "down" if i + 1 < self.lines.len() => { self.pending = Some((i + 1, at)); cx.notify(); }
            _ => return false,
        }
        true
    }
}

#[derive(Clone, Copy)]
enum Whole { SelectAll, Copy, Cut, Paste }

impl Render for NotesEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Someone else typed: the lines follow the project's text (the caret stays on its line and place).
        let text = self.doc.read(cx).song.notes.clone();
        if self.joined(cx) != text {
            let at = self.lines.iter().enumerate().find_map(|(i, l)| l.read(cx).focus_handle_is(window, cx).then(|| (i, l.read(cx).caret())));
            self.build(&text, cx);
            if let Some((i, c)) = at { self.pending = Some((i.min(self.lines.len() - 1), c)); }
        }
        if let Some((at, l)) = self.pending.take().and_then(|(i, at)| Some((at, self.lines.get(i).cloned()?))) {
            l.update(cx, |f, cx| f.set_caret(at, cx));
            let h = gpui::Focusable::focus_handle(l.read(cx), cx);
            window.focus(&h, cx);
        }
        // The hint shows wrapped over the empty box (a one-line field would cut it), so the fields keep no placeholder.
        let empty = self.lines.len() == 1 && self.lines[0].read(cx).text().is_empty();
        let focused = self.lines.iter().any(|l| l.read(cx).focus_handle_is(window, cx));
        let locked = self.locked(cx);
        let rows = self.lines.iter().enumerate().map(|(i, l)| {
            l.update(cx, |f, _| f.locked = locked);
            div().id(("note-line", i)).w_full()
                .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| if this.key(i, ev, cx) { cx.stop_propagation() }))
                .child(l.clone())
        }).collect::<Vec<_>>();
        let last = self.lines.last().cloned();
        // A box like the web's text area: the page's dark field with an edge, the accent while you type in it.
        div().flex().flex_col().flex_1().min_h_0().key_context("Notes").gap(theme::sp(1.5)).px(theme::sp(2.5)).pb(theme::sp(3.))
            // Select All, Copy, Cut and Paste reach the whole text before the line's field takes them (capture phase, which
            // only stops when told to).
            .capture_action(cx.listener(|this, _: &kf::SelectAll, _, cx| { if this.whole(Whole::SelectAll, cx) { cx.stop_propagation() } }))
            .capture_action(cx.listener(|this, _: &commands::SelectAll, _, cx| { if this.whole(Whole::SelectAll, cx) { cx.stop_propagation() } }))
            .capture_action(cx.listener(|this, _: &kf::Copy, _, cx| if this.whole(Whole::Copy, cx) { cx.stop_propagation() }))
            .capture_action(cx.listener(|this, _: &commands::Copy, _, cx| if this.whole(Whole::Copy, cx) { cx.stop_propagation() }))
            .capture_action(cx.listener(|this, _: &kf::Cut, _, cx| if this.whole(Whole::Cut, cx) { cx.stop_propagation() }))
            .capture_action(cx.listener(|this, _: &commands::Cut, _, cx| if this.whole(Whole::Cut, cx) { cx.stop_propagation() }))
            .capture_action(cx.listener(|this, _: &kf::Paste, _, cx| if this.whole(Whole::Paste, cx) { cx.stop_propagation() }))
            .capture_action(cx.listener(|this, _: &commands::Paste, _, cx| if this.whole(Whole::Paste, cx) { cx.stop_propagation() }))
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.end_all(cx)))
            .child(div().id("notes").relative().flex_1().min_h_0().py(theme::sp(1.)).overflow_y_scroll()
                // Lighter panels P-f (Leo 2026-12-03): fill-3 with no frame at rest, the accent ring while typed in.
                .rounded(px(theme::R2)).bg(theme::c(theme::FILL_3)).border_1().border_color(if focused { theme::c(theme::ACCENT) } else { crate::kit::groove::clear() })
                .text_size(px(theme::T_BASE)).cursor_text()
                // A click under the last line puts the caret at its end.
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(l) = &last {
                        if this.lines.iter().any(|x| x.read(cx).focus_handle_is(window, cx)) { return; }
                        let at = l.read(cx).text().len();
                        l.update(cx, |f, cx| f.set_caret(at, cx));
                        let h = gpui::Focusable::focus_handle(l.read(cx), cx);
                        window.focus(&h, cx);
                    }
                }))
                .children(rows)
                .when(empty, |d| d.child(div().absolute().top_0().left_0().right_0().px(theme::sp(2.)).py(theme::sp(2.5)).text_color(theme::c(theme::FG_3)).child(HINT)))
                .scroll_bar(format!("notes-{}", cx.entity_id()))) // its own scroll per window
            .child(div().flex_none().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2))
                .child("Everyone in the project sees this as you type. Stems exports put it in Session info.txt."))
    }
}
