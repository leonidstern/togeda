//! A blank device card (Leo 2026-12-03, rec 2 of the device onboarding page; Bitwig's empty FX Grid, Live's blank Max
//! Audio Effect): New Device… in the browser (or its drag onto a track, a header or a Session View column) puts it at
//! the end of the track's chain. It is only on screen, never in the project. It is a small chat with Claude (Leo
//! 2026-12-03, "make chat window in plugins more chat"): Claude asks what the device should do, your words go up as
//! your message (posted in the Chat on the track, Claude asked), Claude's answers come in under them, and the box at the
//! foot sends more (a reply in the same thread, Claude goes on where it was). It goes once a device comes onto the
//! track (then the device's own card stands there); a run that ends without one says so and the box asks again.
//! × or Esc takes it away with nothing left behind.
//!
//! The same chat changes a device already on the track (Leo 2026-12-03, "chat for changing existing plugin?", option
//! 1): the device card's Change with Claude opens it beside that device, its messages on the device in the Chat; Claude
//! writes the next version and answers, and the chat stays open for the next change until × or Esc.
use super::DevicePanel;
use crate::kit::{theme, FieldEvent, TextField};
use gpui::{div, prelude::*, px, Context, Entity, SharedString, Window};

const BLANK_W: f32 = crate::kit::theme::P_PANEL_SM;

pub(crate) struct Blank {
    pub(crate) track: String,
    /// Changing a device already on the track (its slot key and name) instead of building a new one.
    pub(crate) change: Option<Change>,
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
    /// Whether the card last drew Claude as working (Send off, the working bubble): what the person saw.
    pub(crate) drawn_running: bool,
}

/// The device a Change with Claude chat is about.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Change { pub(crate) key: String, pub(crate) name: String }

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
        self.open_chat(&t, None, ph, cx);
        Ok(())
    }

    /// Change with Claude on a device's card: the chat beside that device.
    pub fn change_device(&mut self, track: &str, key: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.blank.as_ref().and_then(|b| b.change.as_ref()).is_some_and(|c| c.key == key) && self.blank.as_ref().is_some_and(|b| b.track == track) {
            if let Some(b) = self.blank.as_mut() { b.focus = true; }
            cx.notify();
            return Ok(());
        }
        self.blank_free(cx)?;
        let t = self.any_track(track, cx).ok_or("That track is gone.")?;
        let s = t.fx.iter().find(|s| s.key == key && s.plugin == editor_core::devices::PLUGIN_ID).ok_or("That device is gone.")?;
        let name = if s.name.is_empty() { "the device".to_string() } else { s.name.clone() };
        self.open_chat(&t, Some(Change { key: key.into(), name }), "Say what should change…", cx);
        Ok(())
    }

    /// Ask Claude about a block or knob in the Inside window: Change with Claude beside the device, its box starting
    /// with the block's name so the ask is about it.
    pub fn change_device_about(&mut self, track: &str, key: &str, about: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.change_device(track, key, cx)?;
        if let Some(b) = self.blank.as_mut() {
            b.focus = true;
            let (f, words) = (b.field.clone(), about.to_string());
            f.update(cx, |f, cx| f.set_text(words, cx));
        }
        cx.notify();
        Ok(())
    }

    fn open_chat(&mut self, t: &project::types::Track, change: Option<Change>, ph: &str, cx: &mut Context<Self>) {
        let field = cx.new(|cx| TextField::new(ph, cx).light());
        self._subs.push(cx.subscribe(&field, |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
            FieldEvent::Submit(_) => this.build_blank(cx),
            FieldEvent::Cancel => { this.blank = None; cx.notify(); }
            FieldEvent::Changed(_) => cx.notify(),
        }));
        self.blank = Some(Blank { track: t.id.clone(), change, midi: t.midi, field, thread: None, asked_on: None, running: false, before: editor_core::devices::keys_on(t), said: None, focus: true, scroll: gpui::ScrollHandle::new(), seen: 0, drawn_running: false });
        self.pick = None;
        self.reveal = true;
        self.doc.update(cx, |_, cx| cx.emit(super::super::DocEvent::TrackView));
        cx.notify();
    }

    /// Whether a blank card may open: not on a project opened Read-only (nothing Claude builds could be saved), nor
    /// while Claude still works on the last device asked for, even after its card went.
    pub(crate) fn blank_free(&self, cx: &gpui::App) -> Result<(), String> {
        if self.doc.read(cx).read_only { return Err("This project is Read-only: File › Save a Copy… to build or change a device.".into()); }
        let busy = self.blank.as_ref().is_some_and(|b| b.running) || self.building.as_ref().is_some_and(|th| self.doc.read(cx).agent_working(th));
        if busy { Err("Claude is still working on the last device.".into()) } else { Ok(()) }
    }

    /// Send: the first message goes into the Chat on the track as the ask to build the device; later ones are replies
    /// in that thread, and Claude goes on where it was.
    pub(crate) fn build_blank(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.blank.as_ref().filter(|b| !b.running) else { return };
        let words = b.field.read(cx).text().trim().to_string();
        if words.is_empty() { return; }
        let (track, midi, thread, change) = (b.track.clone(), b.midi, b.thread.clone(), b.change.clone());
        let Some(t) = self.any_track(&track, cx) else { self.blank = None; return cx.notify() };
        // The project can turn Read-only after the chat opened (an online role read later): nothing is sent then.
        if self.doc.read(cx).read_only {
            if let Some(b) = self.blank.as_mut() { b.said = Some("This project is Read-only: File › Save a Copy… to build or change a device.".into()); }
            return cx.notify();
        }
        if !self.doc.read(cx).can_ask_agent() {
            if let Some(b) = self.blank.as_mut() { b.said = Some("Couldn't ask Claude: the project has no folder here yet.".into()); }
            return cx.notify();
        }
        // A change goes on the device itself in your own words (the Chat names the device); a new one asks to build it.
        let body = if thread.is_some() || change.is_some() { words.clone() } else { editor_core::devices::build_ask(&t.name, midi, &words) };
        let tname = t.name.clone();
        let asked = self.doc.update(cx, |d, cx| {
            let id = match &thread {
                Some(th) => d.edit.ed.reply(th, &body, &[]).then(|| th.clone()),
                None => {
                    let anchor = match &change {
                        Some(c) => device_anchor(&c.key, &c.name, &tname),
                        None => serde_json::json!({ "k": "time", "s": 0, "e": null, "track": track, "piece": { "k": "track" } }),
                    };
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
        let hello = match &b.change { Some(c) => editor_core::devices::change_greeting(&c.name), None => editor_core::devices::greeting(b.midi).to_string() };
        let mut v = vec![Line { mine: false, words: hello }];
        let Some(th) = &b.thread else { return v };
        let d = self.doc.read(cx);
        if let Some(t) = d.chat_threads().into_iter().find(|t| &t.id == th) {
            let me = |a: &str| project::comments::is_me(a, &d.user);
            if b.change.is_some() {
                v.push(Line { mine: me(&t.author), words: t.body.clone() });
                v.extend(t.replies.iter().map(|r| Line { mine: me(&r.author), words: r.body.clone() }));
                return v;
            }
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
        // A changed device taken off the track takes its chat with it.
        if let Some(c) = &b.change { if !t.fx.iter().any(|s| s.key == c.key) { self.blank = None; return; } }
        let Some(thread) = b.thread.clone() else { return };
        // A run asked on the same thread from the Chat shows here too: Send waits for it like for its own.
        if !b.running {
            if self.doc.read(cx).agent_working(&thread) { if let Some(b) = self.blank.as_mut() { b.running = true; b.said = None; } }
            return;
        }
        let changing = b.change.is_some();
        if !changing && editor_core::devices::new_device_on(&t, &b.before) { self.blank = None; return; }
        let d = self.doc.read(cx);
        if d.agent_working(&thread) { return; }
        let why = d.agent.failed.get(&thread).cloned();
        if let Some(b) = self.blank.as_mut() {
            b.running = false;
            // A change keeps its chat open: Claude's answer is in it and the box asks for the next change.
            b.said = match (why, changing) {
                (Some(w), true) => Some(format!("Claude didn't change it: {w}")),
                (Some(w), false) => Some(format!("Claude didn't build it: {w}")),
                (None, true) => None,
                (None, false) => Some("No device yet: tell Claude more and it goes on.".into()),
            };
        }
    }

    /// The chat card, when it belongs to the track shown and this place in its chain: a new device's at the end
    /// (`after` None), a change's right after its device (`after` its key), else at the end (`tail`: its device is
    /// inside a rack).
    pub(crate) fn blank_card(&mut self, track: &str, after: Option<&str>, tail: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let here = self.blank.as_ref().is_some_and(|b| b.track == track && match (&b.change, after) {
            (None, None) => true,
            (Some(c), Some(k)) => c.key == k,
            (Some(_), None) => tail,
            (None, Some(_)) => false,
        });
        if !here { return None; }
        let lines = self.blank_lines(cx);
        let b = self.blank.as_mut()?;
        if std::mem::take(&mut b.focus) {
            let h = gpui::Focusable::focus_handle(b.field.read(cx), cx);
            window.focus(&h, cx);
        }
        if lines.len() != b.seen { b.seen = lines.len(); b.scroll.scroll_to_bottom(); }
        let running = b.running;
        b.drawn_running = running;
        let change = b.change.clone();
        let empty = b.field.read(cx).text().trim().is_empty();
        let (said, field, scroll) = (b.said.clone(), b.field.clone(), b.scroll.clone());
        let words = |w: SharedString| div().text_size(px(theme::T_XS)).line_height(px(crate::kit::theme::TS_LABEL.lead)).child(w);
        let bubble = |i: usize, l: &Line| div().id(("blank-msg", i)).max_w(gpui::relative(0.86)).min_w_0().px(theme::sp(2.)).py(theme::sp(1.))
            .rounded(px(theme::R2)).bg(theme::c(if l.mine { theme::FILL_3 } else { theme::FILL_2 })).text_color(theme::c(theme::FG))
            .when(l.mine, |d| d.self_end()).when(!l.mine, |d| d.self_start())
            .child(words(l.words.clone().into()));
        let close = crate::panels::devices::arrow("blank-close", crate::kit::icon::Icon::Close, 0.0, "Close: the card goes (Claude goes on, its messages stay in the Chat)", false)
            .on_click(cx.listener(|p, _, _, cx| { cx.stop_propagation(); p.blank = None; cx.notify(); }));
        let (head, tip, send_tip, working) = match &change {
            Some(c) => (format!("Change {}", c.name), format!("Change {} with Claude: say what should change and Claude writes its next version", c.name),
                format!("Send: Claude changes {} (the messages are in the Chat too)", c.name), "Changing it…"),
            None => ("New Device".to_string(), "New Device: a chat with Claude, who builds the device on this track".to_string(),
                "Send: Claude builds this device on the track (the messages are in the Chat too)".to_string(), "Building it…"),
        };
        // The plug-in card's design (Leo 2026-12-08, "adapt it to new plugins design"): Bitwig's side strip down the
        // left with Close at its top and the name written bottom to top, the body beside it; the box at the foot holds
        // Send inside it as the Chat's does (an arrow, lit once there are words).
        let strip_name = head.clone();
        let strip = crate::info::tip(div().id("blank-title"), tip)
            .flex().flex_col().flex_none().items_center().gap(theme::sp(0.5)).w(px(super::card::STRIP_W)).h_full().py(theme::sp(0.5))
            .bg(theme::c(theme::FILL_2))
            .child(close)
            .child(gpui::canvas(|_, _, _| (), move |b, _, window, cx| {
                let room = f32::from(b.size.height);
                let lead = theme::TS_BODY.lead;
                let first = vec![super::card::fit_line(&strip_name, room, |s| crate::kit::toggle::text_w(window, s, theme::T_XS))];
                let col = gpui::Bounds::new(b.origin, gpui::size(px(lead), b.size.height));
                crate::kit::glyph::paint_vertical(window, cx, col, &first, theme::T_XS, lead, theme::c(theme::FG));
            }).w(px(theme::TS_BODY.lead)).flex_1().min_h_0())
            // Claude's mark at the foot where a device's ··· is, so the name ends where theirs do (Leo 2026-12-08, "align it").
            .child(div().flex_none().size(px(theme::H_CTL_SM)).flex().items_center().justify_center()
                .child(crate::kit::icon::glyph(crate::kit::icon::Icon::Sparkle, theme::ICON).text_color(theme::c(theme::FG_2))));
        let off = running || empty;
        let send = crate::info::tip(div().id("blank-build"), send_tip)
            .flex().flex_none().items_center().justify_center().size(px(theme::H_CTL_SM)).rounded(px(theme::R1))
            .bg(theme::c(if off { theme::FILL_2 } else { theme::FG })) // the Chat's arrow (labit's): dark once ready
            .when(!off, |d| d.cursor_pointer())
            .child(crate::kit::icon::glyph(crate::kit::icon::Icon::Send, theme::ICON).text_color(theme::c(if off { theme::FG_3 } else { theme::PAGE })))
            .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); if !off { p.build_blank(cx) } }));
        let msgs = div().id("blank-msgs").flex().flex_col().flex_1().min_h_0().gap(theme::sp(1.5)).p(theme::sp(1.5)).overflow_y_scroll().track_scroll(&scroll)
            .children(lines.iter().enumerate().map(|(i, l)| bubble(i, l)))
            .when(running, |d| d.child(div().self_start().px(theme::sp(2.)).py(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                .text_color(theme::c(theme::FG_2)).child(words(working.into()))))
            .children(said.map(|w| div().self_start().text_color(theme::c(theme::WARNING)).child(words(w.into()))));
        // On the same line as a device's "Change with Claude…" row beside it: its insets, its foot.
        let foot = div().flex().flex_none().px(theme::sp(1.5)).pt(theme::sp(1.)).pb(theme::sp(1.))
            .child(div().flex().flex_1().min_w_0().h(px(theme::H_CTL)).items_center().gap(theme::sp(1.)).pl(theme::sp(1.5)).pr(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3))
                .child(div().flex_1().min_w_0().overflow_hidden().child(field))
                .child(send));
        Some(div().id("fx-blank").debug_selector(|| "fx-blank".into()).flex().flex_row().flex_none().w(px(BLANK_W + super::card::STRIP_W)).h_full().overflow_hidden().bg(theme::c(theme::FILL_2_TWICE_SOLID))
            .child(strip)
            .child(div().flex().flex_col().flex_1().min_w_0().h_full().child(msgs).child(foot)).into_any_element())
    }
}

/// The Chat anchor on a device slot (the same as the card's Change with Claude always used).
pub(crate) fn device_anchor(key: &str, name: &str, track: &str) -> serde_json::Value {
    let (mut a, _) = editor_core::chat::piece_anchor("fx", key, "", &format!("{name} · {track}"));
    a["piece"]["name"] = serde_json::Value::from(name.to_string());
    a
}
