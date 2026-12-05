//! File › Alternatives… and the questions of New Alternative…, Rename Alternative…, Use as Main and Delete Alternative…
//! (web main.tsx altItems and its askText/askConfirm sheets). One sheet in three shapes: the list of Main and the
//! alternatives to open, a name, or a question. It only collects the answer and says it in an event; the shell does the
//! work (app/shell/alternatives.rs) with `editor_core::alternatives`.
use crate::kit::ScrollBar;
use crate::kit::{sheet, theme, Checkbox, FieldEvent, ListRow, Push, TextField, Tone};
use editor_core::alternatives::Entry;
use gpui::{Context, Entity, EventEmitter, FocusHandle, Subscription, Window, div, prelude::*, px};
use std::path::PathBuf;

#[derive(Clone)]
pub enum AltEvent { Cancel, Open(PathBuf), Name(String), Yes }

pub enum Shape {
    /// Main and each alternative; a click opens one.
    List(Vec<Entry>),
    /// A name (New Alternative…, Rename Alternative…).
    Name { title: String, ok: String, text: String },
    /// A question (Use as Main, Delete Alternative…).
    Ask { title: String, message: String, ok: String, danger: bool },
}

pub struct AltSheet {
    shape: Shape,
    name: Option<Entity<TextField>>,
    typed: String,
    /// Tickboxes under a name (Save as Template…'s Include Audio): label and whether ticked.
    ticks: Vec<(String, bool)>,
    error: String,
    /// Still finding what to list (Clean Up Project… looks through the folder off the window's thread): the main
    /// button waits.
    busy: bool,
    focus: FocusHandle,
    _sub: Option<Subscription>,
}
impl EventEmitter<AltEvent> for AltSheet {}

impl AltSheet {
    pub fn new(shape: Shape, cx: &mut Context<Self>) -> Self {
        let (mut name, mut sub, mut typed) = (None, None, String::new());
        if let Shape::Name { text, .. } = &shape {
            typed = text.clone();
            let f = cx.new(|cx| { let mut f = TextField::new("Name", cx); f.set_text(text.clone(), cx); f });
            sub = Some(cx.subscribe(&f, |this: &mut Self, _, ev: &FieldEvent, cx| {
                match ev {
                    FieldEvent::Changed(s) => this.typed = s.clone(),
                    FieldEvent::Submit(_) => this.go(cx),
                    FieldEvent::Cancel => cx.emit(AltEvent::Cancel),
                }
                cx.notify();
            }));
            name = Some(f);
        }
        AltSheet { shape, name, typed, ticks: vec![], error: String::new(), busy: false, focus: cx.focus_handle(), _sub: sub }
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    /// Tickboxes with their first states (Clean Up Project…'s list, under an Ask's message).
    pub fn with_ticks_set(mut self, ticks: Vec<(String, bool)>) -> Self { self.ticks = ticks; self }
    /// Tickboxes under the name, each off to start.
    pub fn with_ticks(mut self, labels: &[&str]) -> Self { self.ticks = labels.iter().map(|l| (l.to_string(), false)).collect(); self }
    /// Opens still finding what to list: the main button waits for `set_found`.
    pub fn checking(mut self) -> Self { self.busy = true; self }
    pub fn is_checking(&self) -> bool { self.busy }
    /// What was found: an Ask's message and its tickboxes; the main button can be pressed.
    pub fn set_found(&mut self, message: String, ticks: Vec<(String, bool)>, cx: &mut Context<Self>) {
        if let Shape::Ask { message: m, .. } = &mut self.shape { *m = message; }
        self.ticks = ticks;
        self.busy = false;
        cx.notify();
    }
    /// Nothing was found: the message says so, the main button stays off and Cancel closes it (the sheet keeps its
    /// size: no jump a moment after it opened).
    pub fn set_nothing(&mut self, message: String, cx: &mut Context<Self>) {
        if let Shape::Ask { message: m, .. } = &mut self.shape { *m = message; }
        self.ticks.clear();
        self.busy = true;
        cx.notify();
    }
    /// Whether tickbox `i` is ticked.
    pub fn ticked(&self, i: usize) -> bool { self.ticks.get(i).is_some_and(|t| t.1) }
    pub fn name_field(&self) -> Option<Entity<TextField>> { self.name.clone() }
    /// The work failed: the sheet says why and stays.
    pub fn set_error(&mut self, error: &str, cx: &mut Context<Self>) {
        self.error = error.to_string();
        cx.notify();
    }
    fn go(&mut self, cx: &mut Context<Self>) {
        match &self.shape {
            Shape::Name { .. } => { if !self.typed.trim().is_empty() { cx.emit(AltEvent::Name(self.typed.trim().to_string())); } }
            Shape::Ask { .. } => if !self.busy { cx.emit(AltEvent::Yes) },
            Shape::List(_) => {}
        }
    }
}

impl Render for AltSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let err = (!self.error.is_empty()).then(|| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::DANGER)).child(self.error.clone()));
        let cancel = Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(AltEvent::Cancel)));
        let me = cx.entity().downgrade();
        let ticks: Vec<_> = self.ticks.iter().enumerate().map(|(i, (label, on))| {
            let me = me.clone();
            Checkbox::new(("alt-tick", i), label.clone(), *on).on_toggle(move |v, _, cx| {
                let _ = me.update(cx, |s, cx| { if let Some(t) = s.ticks.get_mut(i) { t.1 = v; } cx.notify(); });
            })
        }).collect();
        let (title, body) = match &self.shape {
            Shape::List(entries) => {
                let mut list = div().id("alt-rows").flex().flex_col().max_h(theme::sp(75.)).overflow_y_scroll();
                for (i, e) in entries.iter().enumerate() {
                    let file = e.file.clone();
                    list = list.child(ListRow::new(("alt", i), e.name.clone()).selected(e.current).right(if e.current { "✓" } else { "" })
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(AltEvent::Open(file.clone())))));
                }
                ("Alternatives".to_string(), div().flex().flex_col().gap(theme::sp(2.5)).child(list.scroll_bar("alt-rows"))
                    .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Each alternative is its own copy of the project's edits; they share its audio. Opening one keeps the playhead, the view and the loop."))
                    .child(div().flex().child(div().flex_1()).child(Push::new("close", "Close").on_click(cx.listener(|_, _, _, cx| cx.emit(AltEvent::Cancel))))))
            }
            Shape::Name { title, ok, .. } => {
                let ok_label = ok.clone();
                (title.clone(), div().flex().flex_col().gap(theme::sp(2.5))
                    .child({ let f = self.name.clone().expect("a name field"); sheet::field_row_to("Name", 48.0, &f, div().flex_1().child(f.clone()), None, cx) })
                    .child(div().id("alt-ticks").flex().flex_col().max_h(theme::sp(80.)).overflow_y_scroll().children(ticks).scroll_bar("alt-ticks"))
                    .children(err)
                    .child(div().flex().items_center().gap(theme::sp(2.)).child(div().flex_1()).child(cancel)
                        .child(Push::new("ok", ok_label).tone(Tone::Main).disabled(self.typed.trim().is_empty()).on_click(cx.listener(|this, _, _, cx| this.go(cx))))))
            }
            Shape::Ask { title, message, ok, danger } => {
                let ok_label = ok.clone();
                (title.clone(), div().flex().flex_col().gap(theme::sp(2.5))
                    // Two lines kept, so "Checking…" turning into what was found doesn't move the buttons.
                    .child(div().min_h(theme::sp(8.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(message.clone()))
                    .child(div().id("alt-ticks").flex().flex_col().max_h(theme::sp(80.)).overflow_y_scroll().children(ticks).scroll_bar("alt-ticks"))
                    .children(err)
                    .child(div().flex().items_center().gap(theme::sp(2.)).child(div().flex_1()).child(cancel)
                        .child(Push::new("ok", ok_label).tone(if *danger { Tone::Danger } else { Tone::Main }).disabled(self.busy).on_click(cx.listener(|this, _, _, cx| this.go(cx))))))
            }
        };
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                "escape" => cx.emit(AltEvent::Cancel),
                "enter" if matches!(this.shape, Shape::Ask { .. }) => this.go(cx),
                _ => {}
            }))
            .child(sheet::sheet(title, theme::P_PANEL_LG, body))
    }
}
