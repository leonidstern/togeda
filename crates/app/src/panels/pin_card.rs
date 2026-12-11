//! A comment's card beside its pin on the timeline (web ui/Collab.tsx ThreadCard): the author's dot and where the
//! comment is, its messages as the Chat draws them, a reply box with Reply, Resolve (or Reopen) and Close. The
//! timeline opens one at a time over the pin's dot (a click on the dot, Next and Previous Comment, a pinned message
//! in the Chat). Not yet here: voice notes, Ask Agent and agent edit lists.
use crate::kit::ScrollBar;
use super::side::{chat, message};
use super::state::Doc;
use crate::kit::{theme, FieldEvent, Push, TextField, Tone};
use gpui::{Context, Entity, EventEmitter, SharedString, Subscription, Window, div, prelude::*, px};

/// What the card tells the timeline.
pub enum PinEvent { Close }

pub struct PinCard {
    doc: Entity<Doc>,
    thread: String,
    field: Entity<TextField>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<PinEvent> for PinCard {}

impl PinCard {
    pub fn new(doc: Entity<Doc>, thread: String, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| { let mut f = TextField::new("Reply…", cx); f.breaks = crate::kit::Breaks::Keep; f });
        let subs = vec![
            cx.observe(&doc, |_, _, cx| cx.notify()),
            cx.subscribe(&field, |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
                FieldEvent::Submit(_) => this.send(cx),
                FieldEvent::Cancel => cx.emit(PinEvent::Close),
                FieldEvent::Changed(_) => {}
            }),
        ];
        PinCard { doc, thread, field, _subs: subs }
    }
    pub fn thread(&self) -> &str { &self.thread }
    fn send(&mut self, cx: &mut Context<Self>) {
        let body = self.field.read(cx).text().trim().to_string();
        if body.is_empty() { return; }
        let id = self.thread.clone();
        let sent = self.doc.update(cx, |d, cx| {
            let ok = d.edit.ed.reply(&id, &body, &[]);
            if ok {
                d.edit.dirty = true;
                d.last_step = Some("Reply".into());
                d.changed(cx);
            }
            ok
        });
        if sent { self.field.update(cx, |f, cx| f.set_text("", cx)); }
    }
    fn resolve(&mut self, cx: &mut Context<Self>) {
        let id = self.thread.clone();
        self.doc.update(cx, |d, cx| {
            d.edit.ed.resolve_comment(&id);
            d.edit.dirty = true;
            d.last_step = Some("Resolve Comment".into());
            d.changed(cx);
        });
    }
}

impl Render for PinCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self.doc.read(cx);
        let Some(t) = d.own_threads().iter().find(|t| t.id == self.thread).cloned() else {
            return div().id("pin-card");
        };
        let me = d.user.clone();
        let folder = d.folder();
        let msgs = chat(&d.song, std::slice::from_ref(&t), &d.user, &d.reads);
        let place = crate::pins::pin_of(&d.song, &t).map(|p| p.place).unwrap_or_else(|| "The whole project".into());
        let resolved = t.resolved.is_some();
        let dot = theme::PERSON[crate::pins::person_color(&t.author)];
        let (close, resolve, send) = (cx.entity().downgrade(), cx.entity().downgrade(), cx.entity().downgrade());
        div()
            .id("pin-card")
            .role(gpui::Role::Dialog)
            .aria_label("Comment")
            .occlude()
            .w(theme::sp(80.))
            .flex()
            .flex_col()
            .gap(theme::sp(1.5))
            .p(px(theme::INSET_POP))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FLOAT))
            .border_1()
            .border_color(crate::kit::line::outline())
            .shadow(theme::shadow_pop())
            .text_color(theme::c(theme::FG))
            .text_size(px(theme::T_BASE))
            .child(
                div().flex().items_center().gap(theme::sp(1.5))
                    .child(
                        div().flex_none().size(theme::sp(5.)).rounded_full().flex().items_center().justify_center()
                            .bg(theme::c(dot)).text_size(px(theme::T_XS)).text_color(theme::c(theme::WHITE))
                            .child(crate::pins::initial(&t.author)),
                    )
                    .child(div().flex_1().font_weight(gpui::FontWeight::NORMAL).child(SharedString::from(format!("{place}{}", if resolved { " · Resolved" } else { "" }))))
                    .child(Push::new("pin-close", "Close").small().on_click(move |_, _, cx| { close.update(cx, |_, cx| cx.emit(PinEvent::Close)).ok(); })),
            )
            .child(
                div().id("pin-msgs").flex().flex_col().gap(theme::sp(2.)).max_h(theme::sp(80.)).overflow_y_scroll()
                    .children(msgs.iter().enumerate().map(|(i, m)| message(i, m, &me).children(super::side::pictures(&folder, m)))).scroll_bar(format!("pin-msgs-{}", cx.entity_id())),
            )
            .child(self.field.clone())
            .child(
                div().flex().items_center().justify_end().gap(theme::sp(1.5))
                    .child(Push::new("pin-resolve", if resolved { "Reopen" } else { "Resolve" }).small().on_click(move |_, _, cx| { resolve.update(cx, |t, cx| t.resolve(cx)).ok(); }))
                    .child(Push::new("pin-reply", "Reply").small().tone(Tone::Main).on_click(move |_, _, cx| { send.update(cx, |t, cx| t.send(cx)).ok(); })),
            )
    }
}
