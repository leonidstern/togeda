//! The Notes tab (web arrange/ui/Collab.tsx Notes): one text for the whole project that everyone edits (lyrics,
//! credits, mics, delivery specs, to-dos). It is a column of one-line fields that read as one text: Return splits a
//! line, Backspace at the start and Delete at the end join lines, the arrows move between them. Every edit goes into
//! the project's shared `notes` text as the smallest splice (editor_core::notes), so a collaborator typing at the
//! same time keeps their words, and Undo skips it. Stems exports put it in Session info.txt.
use super::state::{Doc, DocEvent};
use crate::kit::{theme, FieldEvent, TextField};
use gpui::{Context, Entity, EventEmitter, InteractiveElement, KeyDownEvent, Subscription, Window, div, prelude::*, px};

const HINT: &str = "Lyrics, credits, the mic list, delivery specs, to-dos…";

pub struct NotesEditor {
    doc: Entity<Doc>,
    lines: Vec<Entity<TextField>>,
    subs: Vec<Subscription>,
    /// A line and byte offset to put the caret on once the lines are drawn.
    pending: Option<(usize, usize)>,
    _doc: Subscription,
}

impl EventEmitter<()> for NotesEditor {}

impl NotesEditor {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        let sub = cx.subscribe(&doc, |_, _, ev: &DocEvent, cx| if matches!(ev, DocEvent::Changed) { cx.notify() });
        let mut me = NotesEditor { doc, lines: vec![], subs: vec![], pending: None, _doc: sub };
        let text = me.doc.read(cx).song.notes.clone();
        me.build(&text, cx);
        me
    }

    fn build(&mut self, text: &str, cx: &mut Context<Self>) {
        self.lines.clear();
        self.subs.clear();
        for l in editor_core::notes::lines(text) {
            let f = cx.new(|cx| { let mut f = TextField::new("", cx); f.bare = true; f.set_text(l, cx); f });
            self.subs.push(cx.subscribe(&f, |this, f, ev: &FieldEvent, cx| match ev {
                FieldEvent::Changed(_) => this.typed(cx),
                FieldEvent::Submit(_) => if let Some(i) = this.index_of(&f) { this.split(i, cx) },
                FieldEvent::Cancel => {}
            }));
            self.lines.push(f);
        }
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
        let (text, at) = { let f = self.lines[i].read(cx); (f.text().to_string(), f.caret().min(f.text().len())) };
        let (a, b) = text.split_at(at);
        let rest = b.to_string();
        self.lines[i].update(cx, |f, cx| f.set_text(a.to_string(), cx));
        let f = cx.new(|cx| { let mut f = TextField::new("", cx); f.bare = true; f.set_text(rest, cx); f });
        let sub = cx.subscribe(&f, |this, f, ev: &FieldEvent, cx| match ev {
            FieldEvent::Changed(_) => this.typed(cx),
            FieldEvent::Submit(_) => if let Some(i) = this.index_of(&f) { this.split(i, cx) },
            FieldEvent::Cancel => {}
        });
        self.lines.insert(i + 1, f);
        self.subs.push(sub);
        self.pending = Some((i + 1, 0));
        self.typed(cx);
        cx.notify();
    }
    /// Backspace at the start of a line joins it to the one above; Delete at the end takes the one below in.
    fn join(&mut self, upper: usize, cx: &mut Context<Self>) {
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
        let rows = self.lines.iter().enumerate().map(|(i, l)| {
            div().id(("note-line", i)).w_full()
                .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| if this.key(i, ev, cx) { cx.stop_propagation() }))
                .child(l.clone())
        }).collect::<Vec<_>>();
        let last = self.lines.last().cloned();
        // A box like the web's text area: the page's dark field with an edge, the accent while you type in it.
        div().flex().flex_col().flex_1().min_h_0().gap(theme::sp(1.5)).px(theme::sp(2.5)).pb(theme::sp(3.))
            .child(div().id("notes").relative().flex_1().min_h_0().py(theme::sp(1.)).overflow_y_scroll()
                .rounded(px(theme::R2)).bg(theme::c(theme::PAGE)).border_1().border_color(theme::c(if focused { theme::ACCENT } else { theme::FILL_2 }))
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
                .when(empty, |d| d.child(div().absolute().top_0().left_0().right_0().px(theme::sp(2.)).py(theme::sp(2.5)).text_color(theme::c(theme::FG_3)).child(HINT))))
            .child(div().flex_none().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2))
                .child("Everyone in the project sees this as you type. Stems exports put it in Session info.txt."))
    }
}
