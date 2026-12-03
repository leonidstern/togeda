//! A blank device card (Leo 2026-12-03, rec 2 of the device onboarding page; Bitwig's empty FX Grid, Live's blank Max
//! Audio Effect): New Device… in the browser (or its drag onto a track, a header or a Session View column) puts it at
//! the end of the track's chain. It is only on screen, never in the project. It is a small chat with Claude (Leo
//! 2026-12-03, "make chat window in plugins more chat"): Claude asks what the device should do, your words go up as
//! your message (posted in the Chat on the track, Claude asked), Claude's answers come in under them, and the box at the
//! foot sends more (a reply in the same thread, Claude goes on where it was). It goes once a device comes onto the
//! track (then the device's own card stands there); a run that ends without one says so and the box asks again.
//! × or Esc takes it away with nothing left behind.
use super::{DevicePanel, LEAD_XS};
use crate::kit::{theme, FieldEvent, Push, TextField};
use gpui::{div, prelude::*, px, Context, Entity, FontWeight, SharedString, Window};

const BLANK_W: f32 = 264.0; // ds-ok: a device card of four knobs and a bit, room for a chat's messages

pub(crate) struct Blank {
    pub(crate) track: String,
    pub(crate) midi: bool,
    pub(crate) field: Entity<TextField>,
    /// The Chat thread the card talks in, from its first message on.
    pub(crate) thread: Option<String>,
    /// The track's name when the first message went: its ask starts with it, whatever the track is called since.
    pub(crate) asked_on: Option<String>,
    /// A run asked from the card is going (Claude is working on it).
    pub(crate) running: bool,
    /// The keys of the track's device slots when it last asked: a slot outside them means Claude built it.
    pub(crate) before: std::collections::BTreeSet<String>,
    /// Why the last ask came back without a device.
    pub(crate) said: Option<String>,
    pub(crate) focus: bool,
    /// The messages follow the newest (`seen` counts them).
    pub(crate) scroll: gpui::ScrollHandle,
    pub(crate) seen: usize,
}

/// One message in the card's chat: who (Claude on the left, you on the right) and the words.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line { pub(crate) mine: bool, pub(crate) words: String }

impl DevicePanel {
    /// New Device…: a blank card on the selected track (the Track View shows it). False with a reason without a track.
    pub fn new_device(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.blank_free(cx)?;
        let t = self.track(cx).ok_or("Select a track first.")?;
        if t.vca { return Err(format!("{} is a VCA: it has no plug-ins.", t.name)); }
        let (ph, _) = editor_core::devices::blank_words(t.midi);
        let field = cx.new(|cx| TextField::new(ph, cx).light());
        self._subs.push(cx.subscribe(&field, |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
            FieldEvent::Submit(_) => this.build_blank(cx),
            FieldEvent::Cancel => { this.blank = None; cx.notify(); }
            FieldEvent::Changed(_) => cx.notify(),
        }));
        self.blank = Some(Blank { track: t.id.clone(), midi: t.midi, field, thread: None, asked_on: None, running: false, before: editor_core::devices::keys_on(&t), said: None, focus: true, scroll: gpui::ScrollHandle::new(), seen: 0 });
        self.pick = None;
        self.reveal = true;
        self.doc.update(cx, |_, cx| cx.emit(super::super::DocEvent::TrackView));
        cx.notify();
        Ok(())
    }

    /// Whether a blank card may open: not on a project opened Read-only (nothing Claude builds could be saved), nor
    /// while Claude still works on the last device asked for, even after its card went.
    pub(crate) fn blank_free(&self, cx: &gpui::App) -> Result<(), String> {
        if self.doc.read(cx).read_only { return Err("This project is Read-only: File › Save a Copy… to build a device.".into()); }
        let busy = self.blank.as_ref().is_some_and(|b| b.running) || self.building.as_ref().is_some_and(|th| self.doc.read(cx).agent_working(th));
        if busy { Err("Claude is still building the last device.".into()) } else { Ok(()) }
    }

    /// Send: the first message goes into the Chat on the track as the ask to build the device; later ones are replies
    /// in that thread, and Claude goes on where it was.
    pub(crate) fn build_blank(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.blank.as_ref().filter(|b| !b.running) else { return };
        let words = b.field.read(cx).text().trim().to_string();
        if words.is_empty() { return; }
        let (track, midi, thread) = (b.track.clone(), b.midi, b.thread.clone());
        let Some(t) = self.any_track(&track, cx) else { self.blank = None; return cx.notify() };
        if !self.doc.read(cx).can_ask_agent() {
            if let Some(b) = self.blank.as_mut() { b.said = Some("Couldn't ask Claude: the project has no folder here yet.".into()); }
            return cx.notify();
        }
        let body = if thread.is_some() { words.clone() } else { editor_core::devices::build_ask(&t.name, midi, &words) };
        let asked = self.doc.update(cx, |d, cx| {
            let id = match &thread {
                Some(th) => d.edit.ed.reply(th, &body, &[]).then(|| th.clone()),
                None => {
                    let anchor = serde_json::json!({ "k": "time", "s": 0, "e": null, "track": track, "piece": { "k": "track" } });
                    d.edit.ed.add_comment(&anchor, &body, &[], None)
                }
            }
            .ok_or_else(|| ("Couldn't add the message to the Chat.".to_string(), None))?;
            d.edit.dirty = true;
            d.mark_shown_read();
            d.changed(cx);
            d.ask_agent(&id, &body, cx).map(|_| id.clone()).map_err(|e| (e, Some(id)))
        });
        let before = editor_core::devices::keys_on(&t);
        if let Some(b) = self.blank.as_mut() {
            match asked {
                Ok(id) => { self.building = Some(id.clone()); if b.thread.is_none() { b.asked_on = Some(t.name.clone()); } b.thread = Some(id); b.running = true; b.before = before; b.said = None; }
                Err((why, id)) => {
                    // The message is in the Chat even when Claude couldn't be asked: the card keeps talking there.
                    if let Some(id) = id { if b.thread.is_none() { b.asked_on = Some(t.name.clone()); } b.thread = Some(id); }
                    b.said = Some(format!("Couldn't ask Claude: {why}"));
                }
            }
        }
        if let Some(b) = self.blank.as_ref().filter(|b| b.thread.is_some()) {
            b.field.update(cx, |f, cx| { f.set_text("", cx); f.placeholder = "Tell Claude more…".into(); });
        }
        cx.notify();
    }

    /// A track, return or Main by id (the blank card may sit on any of them, as the Track View may show any).
    fn any_track(&self, id: &str, cx: &gpui::App) -> Option<project::types::Track> {
        let d = self.doc.read(cx);
        d.song.tracks.iter().chain(d.song.returns.iter()).chain(d.song.main.iter()).find(|t| t.id == id).cloned()
    }

    /// The card's chat: Claude's question first, then the thread's messages (yours as you typed them).
    pub(crate) fn blank_lines(&self, cx: &gpui::App) -> Vec<Line> {
        let Some(b) = self.blank.as_ref() else { return vec![] };
        let mut v = vec![Line { mine: false, words: editor_core::devices::greeting(b.midi).to_string() }];
        let Some(th) = &b.thread else { return v };
        let d = self.doc.read(cx);
        if let Some(t) = d.chat_threads().into_iter().find(|t| &t.id == th) {
            let me = |a: &str| project::comments::is_me(a, &d.user);
            let name = b.asked_on.clone().or_else(|| self.any_track(&b.track, cx).map(|t| t.name)).unwrap_or_default();
            v.push(Line { mine: me(&t.author), words: editor_core::devices::asked_words(&t.body, &name, b.midi).to_string() });
            v.extend(t.replies.iter().map(|r| Line { mine: me(&r.author), words: r.body.clone() }));
        }
        v
    }

    /// Settles the blank card against the project: gone once Claude's device is on the track; when the run ended
    /// without one, it says why and the box asks again.
    pub(crate) fn settle_blank(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.blank.as_ref() else { return };
        let Some(t) = self.any_track(&b.track, cx) else { self.blank = None; return };
        if !b.running { return; }
        let Some(thread) = b.thread.clone() else { return };
        if editor_core::devices::new_device_on(&t, &b.before) { self.blank = None; return; }
        let d = self.doc.read(cx);
        if d.agent_working(&thread) { return; }
        let why = d.agent.failed.get(&thread).cloned();
        if let Some(b) = self.blank.as_mut() {
            b.running = false;
            b.said = Some(match why { Some(w) => format!("Claude didn't build it: {w}"), None => "No device yet: tell Claude more and it goes on.".into() });
        }
    }

    /// The blank card, when it belongs to the track shown.
    pub(crate) fn blank_card(&mut self, track: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        self.settle_blank(cx);
        if self.blank.as_ref().is_none_or(|b| b.track != track) { return None; }
        let lines = self.blank_lines(cx);
        let b = self.blank.as_mut()?;
        if std::mem::take(&mut b.focus) {
            let h = gpui::Focusable::focus_handle(b.field.read(cx), cx);
            window.focus(&h, cx);
        }
        if lines.len() != b.seen { b.seen = lines.len(); b.scroll.scroll_to_bottom(); }
        let running = b.running;
        let empty = b.field.read(cx).text().trim().is_empty();
        let (said, field, scroll) = (b.said.clone(), b.field.clone(), b.scroll.clone());
        let words = |w: SharedString| div().text_size(px(theme::T_XS)).line_height(px(LEAD_XS)).child(w);
        let bubble = |i: usize, l: &Line| div().id(("blank-msg", i)).max_w(gpui::relative(0.86)).min_w_0().px(theme::sp(2.)).py(theme::sp(1.))
            .rounded(px(theme::R2)).bg(theme::c(if l.mine { theme::FILL_3 } else { theme::FILL_2 })).text_color(theme::c(theme::FG))
            .when(l.mine, |d| d.self_end()).when(!l.mine, |d| d.self_start())
            .child(words(l.words.clone().into()));
        let close = crate::panels::devices::arrow("blank-close", crate::kit::icon::Icon::Close, 0.0, "Close: the card goes (Claude goes on, its messages stay in the Chat)", false)
            .on_click(cx.listener(|p, _, _, cx| { cx.stop_propagation(); p.blank = None; cx.notify(); }));
        let title = crate::info::tip(div().id("blank-title"), "New Device: a chat with Claude, who builds the device on this track")
            .flex().flex_none().items_center().gap(theme::sp(1.)).min_h(theme::sp(5.)).pl(theme::sp(1.5)).pr(theme::sp(0.5)).bg(theme::c(theme::FILL_2))
            .child(div().flex_1().min_w_0().text_size(px(theme::T_XS)).line_height(px(LEAD_XS)).font_weight(FontWeight::MEDIUM).child("New Device"))
            .child(close);
        let send = Push::new("blank-build", "Send").small().tone(crate::kit::button::Tone::Main).disabled(running || empty)
            .info("Send: Claude builds this device on the track (the messages are in the Chat too)")
            .on_click(cx.listener(|p, _, _, cx| p.build_blank(cx)));
        let msgs = div().id("blank-msgs").flex().flex_col().flex_1().min_h_0().gap(theme::sp(1.5)).p(theme::sp(1.5)).overflow_y_scroll().track_scroll(&scroll)
            .children(lines.iter().enumerate().map(|(i, l)| bubble(i, l)))
            .when(running, |d| d.child(div().self_start().px(theme::sp(2.)).py(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                .text_color(theme::c(theme::FG_2)).child(words("Building it…".into()))))
            .children(said.map(|w| div().self_start().text_color(theme::c(theme::WARNING)).child(words(w.into()))));
        let foot = div().flex().flex_none().items_center().gap(theme::sp(1.)).p(theme::sp(1.5)).border_t_1().border_color(theme::c(theme::FILL_2))
            .child(div().flex_1().min_w_0().overflow_hidden().child(field))
            .child(send);
        Some(div().id("fx-blank").flex().flex_col().flex_none().w(px(BLANK_W)).h_full().overflow_hidden().bg(theme::c(theme::FILL_1))
            .child(title).child(msgs).child(foot).into_any_element())
    }
}
