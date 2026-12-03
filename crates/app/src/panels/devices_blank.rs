//! A blank device card (Leo 2026-12-03, rec 2 of the device onboarding page; Bitwig's empty FX Grid, Live's blank Max
//! Audio Effect): New Device… in the browser (or its drag onto a track, a header or a Session View column) puts it at
//! the end of the track's chain. It is only on screen, never in the project: one field says what the device should do,
//! Build posts that in the Chat on the track and asks Claude, and the card says Claude is building it until a device
//! comes onto the track (then the device's own card stands there) or the run ends without one (it says so, and Build
//! asks again). × or Esc takes it away with nothing left behind.
use super::{DevicePanel, LEAD_XS};
use crate::kit::{theme, FieldEvent, Push, TextField};
use gpui::{div, prelude::*, px, Context, Entity, FontWeight, SharedString, Window};

const BLANK_W: f32 = 236.0; // ds-ok: four knob columns and a bit, as a device card of four

pub(crate) struct Blank {
    pub(crate) track: String,
    pub(crate) midi: bool,
    pub(crate) field: Entity<TextField>,
    /// The Chat thread Build asked in, while Claude works on it.
    pub(crate) thread: Option<String>,
    /// The keys of the track's device slots when Build asked: a slot outside them means Claude built it.
    pub(crate) before: std::collections::BTreeSet<String>,
    /// Why the last Build came back without a device.
    pub(crate) said: Option<String>,
    pub(crate) focus: bool,
}

impl DevicePanel {
    /// New Device…: a blank card on the selected track (the Track View shows it). False with a reason without a track.
    pub fn new_device(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.blank.as_ref().is_some_and(|b| b.thread.is_some()) { return Err("Claude is still building the last device.".into()); }
        let t = self.track(cx).ok_or("Select a track first.")?;
        if t.vca { return Err(format!("{} is a VCA: it has no plug-ins.", t.name)); }
        let (ph, _) = editor_core::devices::blank_words(t.midi);
        let field = cx.new(|cx| TextField::new(ph, cx).light());
        self._subs.push(cx.subscribe(&field, |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
            FieldEvent::Submit(_) => this.build_blank(cx),
            FieldEvent::Cancel => { if this.blank.as_ref().is_some_and(|b| b.thread.is_none()) { this.blank = None; cx.notify(); } }
            FieldEvent::Changed(_) => cx.notify(),
        }));
        self.blank = Some(Blank { track: t.id.clone(), midi: t.midi, field, thread: None, before: editor_core::devices::keys_on(&t), said: None, focus: true });
        self.pick = None;
        self.reveal = true;
        self.doc.update(cx, |_, cx| cx.emit(super::super::DocEvent::TrackView));
        cx.notify();
        Ok(())
    }

    /// Build: the words go into the Chat on the track, and Claude is asked to build the device.
    pub(crate) fn build_blank(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.blank.as_ref().filter(|b| b.thread.is_none()) else { return };
        let words = b.field.read(cx).text().trim().to_string();
        if words.is_empty() { return; }
        let (track, midi) = (b.track.clone(), b.midi);
        let Some(t) = self.any_track(&track, cx) else { self.blank = None; return cx.notify() };
        if !self.doc.read(cx).can_ask_agent() {
            if let Some(b) = self.blank.as_mut() { b.said = Some("Couldn't ask Claude: the project has no folder here yet.".into()); }
            return cx.notify();
        }
        let body = editor_core::devices::build_ask(&t.name, midi, &words);
        let asked = self.doc.update(cx, |d, cx| {
            let anchor = serde_json::json!({ "k": "time", "s": 0, "e": null, "track": track, "piece": { "k": "track" } });
            let id = d.edit.ed.add_comment(&anchor, &body, &[], None).ok_or_else(|| "Couldn't add the message to the Chat.".to_string())?;
            d.edit.dirty = true;
            d.mark_shown_read();
            d.changed(cx);
            d.ask_agent(&id, &body, cx).map(|_| id)
        });
        let before = editor_core::devices::keys_on(&t);
        if let Some(b) = self.blank.as_mut() {
            match asked {
                Ok(id) => { b.thread = Some(id); b.before = before; b.said = None; }
                Err(e) => b.said = Some(format!("Couldn't ask Claude: {e}")),
            }
        }
        cx.notify();
    }

    /// A track, return or Main by id (the blank card may sit on any of them, as the Track View may show any).
    fn any_track(&self, id: &str, cx: &gpui::App) -> Option<project::types::Track> {
        let d = self.doc.read(cx);
        d.song.tracks.iter().chain(d.song.returns.iter()).chain(d.song.main.iter()).find(|t| t.id == id).cloned()
    }

    /// Settles the blank card against the project: gone once Claude's device is on the track; back to its field, with
    /// why, when the run ended without one.
    pub(crate) fn settle_blank(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.blank.as_ref() else { return };
        let Some(t) = self.any_track(&b.track, cx) else { self.blank = None; return };
        let Some(thread) = b.thread.clone() else { return };
        if editor_core::devices::new_device_on(&t, &b.before) { self.blank = None; return; }
        let d = self.doc.read(cx);
        if d.agent_working(&thread) { return; }
        let why = d.agent.failed.get(&thread).cloned();
        if let Some(b) = self.blank.as_mut() {
            b.thread = None;
            b.said = Some(match why { Some(w) => format!("Claude didn't build it: {w}"), None => "Claude answered in the Chat without building it.".into() });
        }
    }

    /// The blank card, when it belongs to the track shown.
    pub(crate) fn blank_card(&mut self, track: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        self.settle_blank(cx);
        let b = self.blank.as_mut().filter(|b| b.track == track)?;
        if std::mem::take(&mut b.focus) {
            let h = gpui::Focusable::focus_handle(b.field.read(cx), cx);
            window.focus(&h, cx);
        }
        let building = b.thread.is_some();
        let (_, example) = editor_core::devices::blank_words(b.midi);
        let words = b.field.read(cx).text().trim().to_string();
        let foot_words: SharedString = if building { "Claude is building it…".into() } else { example.into() };
        let said = b.said.clone();
        let field = b.field.clone();
        let close = crate::panels::devices::arrow("blank-close", crate::kit::icon::Icon::Close, 0.0, "Remove the blank device", building)
            .on_click(cx.listener(|p, _, _, cx| { cx.stop_propagation(); if p.blank.as_ref().is_some_and(|b| b.thread.is_none()) { p.blank = None; cx.notify(); } }));
        let title = crate::info::tip(div().id("blank-title"), "New Device: describe what it should do and press Build; Claude builds it on this track")
            .flex().flex_none().items_center().gap(theme::sp(1.)).min_h(theme::sp(5.)).pl(theme::sp(1.5)).pr(theme::sp(0.5)).bg(theme::c(theme::FILL_2))
            .child(div().flex_1().min_w_0().text_size(px(theme::T_XS)).line_height(px(LEAD_XS)).font_weight(FontWeight::MEDIUM).child("New Device"))
            .child(close);
        let build = Push::new("blank-build", "Build").small().tone(crate::kit::button::Tone::Main).disabled(building || words.is_empty())
            .info("Build: Claude builds this device on the track (the ask shows in the Chat)")
            .on_click(cx.listener(|p, _, _, cx| p.build_blank(cx)));
        Some(div().id("fx-blank").flex().flex_col().flex_none().w(px(BLANK_W)).h_full().overflow_hidden().bg(theme::c(theme::FILL_2))
            .child(title)
            .child(div().flex().flex_col().flex_1().min_h_0().gap(theme::sp(1.5)).p(theme::sp(1.5))
                // The field is one line that scrolls while typed in; while Claude builds, the words show whole, wrapped.
                .child(if building {
                    div().text_size(px(theme::T_XS)).line_height(px(LEAD_XS)).text_color(theme::c(theme::FG)).child(words.clone()).into_any_element()
                } else {
                    div().overflow_hidden().child(field).into_any_element()
                })
                .children(said.map(|w| div().text_size(px(theme::T_XS)).line_height(px(LEAD_XS)).text_color(theme::c(theme::WARNING)).child(w)))
                .child(div().flex_1())
                .child(div().flex().items_end().gap(theme::sp(1.5))
                    .child(div().flex_1().min_w_0().text_size(px(theme::T_XS)).line_height(px(LEAD_XS)).text_color(theme::c(theme::FG_3)).child(foot_words))
                    .when(!building, |d| d.child(build))))
            .into_any_element())
    }
}
