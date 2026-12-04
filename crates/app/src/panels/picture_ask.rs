//! The picture's small questions as one sheet (web askText, askForm and askConfirm in pictureEdit.ts): a title, a few
//! words, up to two typed fields and the two buttons. Offset for You…, Spot Video…, Set Picture Timecode…, Add Head and
//! Tail Pops… and Delete Picture Track… all use it; the shell reads the answers and checks them.
use crate::kit::{sheet, theme, FieldEvent, Push, TextField, Tone};
use gpui::{Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, SharedString, Subscription, Window, div, prelude::*, px};

#[derive(Clone, Debug, PartialEq)]
pub enum AskEvent { Submit(Vec<String>), Close }

/// What to ask: `fields` are (label, first text); `danger` makes the main button red (Delete).
#[derive(Clone, Debug, Default)]
pub struct Ask { pub title: String, pub message: String, pub fields: Vec<(String, String)>, pub ok: String, pub cancel: String, pub danger: bool }

pub struct AskSheet {
    ask: Ask,
    fields: Vec<Entity<TextField>>,
    error: Option<String>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<AskEvent> for AskSheet {}

impl AskSheet {
    pub fn new(ask: Ask, cx: &mut Context<Self>) -> Self {
        let mut fields = vec![];
        let mut subs = vec![];
        for (_, first) in &ask.fields {
            let f = cx.new(|cx| { let mut f = TextField::new("", cx); f.set_text(first.clone(), cx); f.select_whole(cx); f });
            subs.push(cx.subscribe(&f, |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
                FieldEvent::Submit(_) => this.submit(cx),
                FieldEvent::Cancel => cx.emit(AskEvent::Close),
                FieldEvent::Changed(_) => { this.error = None; cx.notify(); }
            }));
            fields.push(f);
        }
        AskSheet { ask, fields, error: None, focus: cx.focus_handle(), _subs: subs }
    }
    /// What to focus when the sheet opens: the first field, else the sheet (Esc closes it).
    pub fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.fields.first().map(|f| f.read(cx).focus_handle(cx)).unwrap_or_else(|| self.focus.clone())
    }
    /// A line in red under the fields (the shell says what it couldn't read); the sheet stays open.
    pub fn fail(&mut self, line: impl Into<String>, cx: &mut Context<Self>) {
        let line = line.into();
        // The first field carries the refusal (its edge and VoiceOver), the line shows under the fields.
        if let Some(f) = self.fields.first() { let l = line.clone(); f.update(cx, |f, cx| f.set_error(Some(l), cx)); }
        self.error = Some(line);
        cx.notify();
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        let v = self.fields.iter().map(|f| f.read(cx).text().to_string()).collect();
        cx.emit(AskEvent::Submit(v));
    }
}

impl Render for AskSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lw = 190.0;
        let mut body = div().flex().flex_col().gap(theme::sp(2.5));
        if !self.ask.message.is_empty() {
            body = body.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(SharedString::from(self.ask.message.clone())));
        }
        for ((label, _), f) in self.ask.fields.iter().zip(&self.fields) {
            body = body.child(sheet::field_row_to(label, lw, f, div().w(theme::sp(40.)).child(f.clone()), None, cx));
        }
        body = body
            .when_some(self.error.clone(), |d, e| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::DANGER)).child(SharedString::from(e))))
            .child(div().flex().justify_end().gap(theme::sp(2.))
                .child(Push::new("ask-cancel", SharedString::from(if self.ask.cancel.is_empty() { "Cancel".to_string() } else { self.ask.cancel.clone() }))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(AskEvent::Close))))
                .child(Push::new("ask-ok", SharedString::from(self.ask.ok.clone())).tone(if self.ask.danger { Tone::Danger } else { Tone::Main })
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx)))));
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                "escape" => cx.emit(AskEvent::Close),
                "enter" if this.fields.is_empty() => this.submit(cx),
                _ => {}
            }))
            .child(sheet::sheet(SharedString::from(self.ask.title.clone()), theme::P_SHEET, body))
    }
}
