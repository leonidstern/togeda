//! Help › Send Feedback… and the info bar's bug icon (web arrange/ui/Feedback.tsx): which features the person would
//! like and what should work better, sent to the Togeda team (`POST /v1/feedback`, services/api/src/feedback.rs) as the
//! person who is signed in. With the words goes what they were doing (issue #218), made from the app's own trace
//! (`editor_core::trace`): commands, keys, presses on named controls, sheets, edits, play and stop, errors and the
//! status line, and the window's layout as text. Ticked in the sheet: where you are (on), an earlier session and names
//! (off). Ids, not names, unless "Include names" is ticked; "Show What's Sent" shows exactly the bundle; nothing
//! leaves before Send. Not here: the voice note (the native app has no recorder for it yet).
use crate::kit::ScrollBar;
use crate::kit::{sheet, theme, Checkbox, FieldEvent, Push, Select, TextField, Tone};
use crate::panels::audio::LiveOf;
use editor_core::share::{self, Site};
use editor_core::trace::{self, Opts, SessionInfo};
use gpui::{App, Context, Entity, EventEmitter, FocusHandle, SharedString, Subscription, Window, div, prelude::*, px};
use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum FeedbackEvent { Close }

/// Where the person is when the sheet opens: names for the ids in the lines, the view's ids, the window as text.
#[derive(Clone, Default)]
pub struct Where {
    pub known: Vec<(String, String)>,
    pub state: Map<String, Value>,
    pub layout: Vec<String>,
    /// The online project's id, when it is one.
    pub project: Option<String>,
}

/// The longest feedback the api takes.
pub const BODY_MAX: usize = 4000;

/// "Today 13:02", "Tue 09:40"-style words for an earlier session, from its start in ms and the zone.
pub fn when_text(from: i64, now: i64, tz_min: i32) -> String {
    let day = |t: i64| (t / 1000 + tz_min as i64 * 60).div_euclid(86_400);
    let hm = trace::clock(from, tz_min)[..5].to_string();
    match day(now) - day(from) {
        0 => format!("Today {hm}"),
        1 => format!("Yesterday {hm}"),
        n => format!("{n} days ago {hm}"),
    }
}

/// The sentence for how a send failed.
pub fn failure_text(status: u16) -> &'static str {
    match status {
        401 => "Sign in to send feedback: File › Share… signs you in with Google.",
        429 => "You've sent a lot of feedback today. Try again tomorrow.",
        413 => "That's too much to send at once. Untick Include an earlier session, then press Send again.",
        _ => "Couldn't send your feedback. Check your connection and try again.",
    }
}

pub struct FeedbackSheet {
    live: LiveOf,
    site: Site,
    at: Where,
    text: Entity<TextField>,
    body: String,
    here: bool,
    with_session: bool,
    names: bool,
    /// The optional ticks and their words, closed by default (Leo 2026-12-02, "make it much simpler").
    options: bool,
    sessions: Vec<SessionInfo>,
    pick: Option<String>,
    shown: Option<String>,
    busy: bool,
    msg: Option<(String, bool)>,
    sent: bool,
    focus: FocusHandle,
    _sub: Subscription,
}
impl EventEmitter<FeedbackEvent> for FeedbackSheet {}

fn grey(s: impl Into<SharedString>) -> gpui::Div { div().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2)).child(s.into()) }
fn note(s: &'static str) -> gpui::Div { grey(s).pl(theme::sp(5.5)) }

impl FeedbackSheet {
    pub fn new(live: LiveOf, at: Where, cx: &mut Context<Self>) -> Self {
        trace::global().lock().unwrap().keep_layout(trace::now_ms(), at.layout.clone());
        let mut body = String::new();
        let text = cx.new(|cx| { let mut t = TextField::new("What should work better, or what would you like?", cx); body = t.keep_draft("feedback", cx).chars().take(BODY_MAX).collect(); t });
        let sub = cx.subscribe(&text, |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Changed(s) => { this.body = s.chars().take(BODY_MAX).collect(); this.shown = None; }
                FieldEvent::Submit(_) => this.send(cx),
                FieldEvent::Cancel => cx.emit(FeedbackEvent::Close),
            }
            cx.notify();
        });
        let sessions = trace::global().lock().unwrap().earlier();
        let pick = sessions.first().map(|s| s.id.clone());
        FeedbackSheet { live, site: Site::from_env(), at, text, body, here: true, with_session: false, names: false, options: false, sessions, pick, shown: None, busy: false, msg: None, sent: false, focus: cx.focus_handle(), _sub: sub }
    }
    /// The words box takes the keyboard when the sheet opens.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle { gpui::Focusable::focus_handle(self.text.read(cx), cx) }

    /// The bundle as it will be sent, or None without consent.
    fn context(&self) -> Option<Value> {
        if !self.here { return None; }
        let now = trace::now_ms();
        let o = Opts {
            names: self.names,
            earlier: self.with_session.then(|| self.pick.clone()).flatten(),
            known: self.at.known.clone(),
            state: self.at.state.clone(),
            tz_min: trace::tz_minutes(),
            build: env!("CARGO_PKG_VERSION").to_string(),
            now,
        };
        let mut t = trace::global().lock().unwrap();
        t.flush(now);
        Some(t.bundle(&o))
    }

    fn show(&mut self) {
        self.shown = match self.shown {
            Some(_) => None,
            None => Some(self.context().map_or_else(|| "Only your words are sent.".to_string(), |c| serde_json::to_string_pretty(&c).unwrap_or_default())),
        };
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.sent || self.body.trim().is_empty() { return; }
        let Some(live) = (self.live)(cx) else {
            self.msg = Some(("Sending feedback needs the Togeda app, which isn't connected.".into(), true));
            return cx.notify();
        };
        self.busy = true;
        self.msg = None;
        let body = serde_json::json!({ "body": self.body.trim(), "project": self.at.project, "context": self.context() });
        let site = self.site.clone();
        let (client, handle) = (live.client.clone(), live.handle.clone());
        let job = handle.spawn(async move {
            sync::Api::new(site.api.clone(), share::credentials(&client, &site)).raw("POST", "/v1/feedback", Some(body), None, None).await
        });
        cx.spawn(async move |this, cx| {
            let got = job.await;
            // Sent: the draft goes even when the sheet was closed meanwhile, so it never comes back to send twice.
            if matches!(got, Ok(Ok(()))) { crate::kit::field::forget_draft("feedback"); }
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                s.msg = Some(match got {
                    Ok(Ok(())) => { s.sent = true; s.shown = None; ("Thank you! Your feedback was sent to the Togeda team.".into(), false) }
                    Ok(Err(sync::Error::Http { status, .. })) => (failure_text(status).into(), true),
                    _ => (failure_text(0).into(), true),
                });
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn sent_with(&self, cx: &mut Context<Self>) -> gpui::Div {
        let view = cx.entity().downgrade();
        let v = |f: fn(&mut Self, bool)| { let view = view.clone(); move |on: bool, _: &mut Window, cx: &mut App| { view.update(cx, |s, cx| { f(s, on); s.shown = None; cx.notify(); }).ok(); } };
        // One quiet line says what goes with the words; Show and Options sit on it (Leo 2026-12-02, "make it much simpler").
        let line = if self.here { "Sends what you did in this project (no audio, no screen)." } else { "Sends only your words." };
        let mut d = div().flex().flex_col().gap(theme::sp(2.))
            .child(grey(line))
            .child(div().flex().items_center().gap(theme::sp(2.))
                .child(Push::new("feedback-show", if self.shown.is_none() { "Show What's Sent" } else { "Hide What's Sent" }).small()
                    .on_click(cx.listener(|this, _, _, cx| { this.show(); cx.notify(); })))
                .child(Push::new("feedback-options", if self.options { "Options ▾" } else { "Options ▸" }).small()
                    .on_click(cx.listener(|this, _, _, cx| { this.options = !this.options; cx.notify(); }))));
        if self.options {
            d = d.child(Checkbox::new("feedback-where", "Where you are and what you just did", self.here).on_toggle(v(|s, on| s.here = on)))
                .child(note("Your view, selection and what you did in this project, summed up. No audio, no pictures of your screen, no text you typed."));
            if self.here {
                let tz = trace::tz_minutes();
                let chosen = self.sessions.iter().find(|s| Some(&s.id) == self.pick.as_ref()).or(self.sessions.first());
                let label = match chosen { Some(c) => format!("Include an earlier session ({})", c.length()), None => "Include an earlier session (none yet on this Mac)".to_string() };
                d = d.child(div().flex().child(Checkbox::new("feedback-session", label, self.with_session && chosen.is_some()).on_toggle(v(|s, on| s.with_session = on && !s.sessions.is_empty()))));
                if self.with_session && self.sessions.len() > 1 {
                    let now = trace::now_ms();
                    let view = view.clone();
                    let mut pick = Select::new("feedback-session-pick", SharedString::from(chosen.map(|c| c.id.clone()).unwrap_or_default())).width(240.0)
                        .on_change(move |id: &SharedString, _, cx: &mut App| { let id = id.to_string(); view.update(cx, |s, cx| { s.pick = Some(id); s.shown = None; cx.notify(); }).ok(); });
                    for s in &self.sessions { pick = pick.option(s.id.clone(), format!("{} · {}", when_text(s.from, now, tz), s.length())); }
                    d = d.child(div().pl(theme::sp(5.5)).flex().child(pick));
                }
                d = d.child(Checkbox::new("feedback-names", "Include names of tracks, clips and the project", self.names).on_toggle(v(|s, on| s.names = on)));
            }
        }
        d.when_some(self.shown.clone(), |d, s| d.child(div().id("feedback-preview").max_h(theme::sp(50.)).overflow_y_scroll().p(theme::sp(2.)).rounded(px(theme::R2))
                .bg(theme::c(theme::PAGE)).text_size(px(theme::T_XS)).child(s).scroll_bar(format!("feedback-preview-{}", cx.entity_id()))))
    }

    /// Whether the optional ticks show (for tests).
    pub fn options_open(&self) -> bool { self.options }
}

impl Render for FeedbackSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let msg = self.msg.clone();
        let buttons = if self.sent {
            div().flex().items_center().child(div().flex_1()).child(Push::new("done", "Done").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(FeedbackEvent::Close))))
        } else {
            div().flex().items_center().gap(theme::sp(2.)).child(div().flex_1())
                .child(Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(FeedbackEvent::Close))))
                .child(Push::new("send", if self.busy { "Sending…" } else { "Send" }).tone(Tone::Main).disabled(self.busy || self.body.trim().is_empty())
                    .on_click(cx.listener(|this, _, _, cx| this.send(cx))))
        };
        let body = div().flex().flex_col().gap(theme::sp(3.))
            .child(self.text.clone())
            .when(!self.sent, |d| d.child(self.sent_with(cx)))
            .when_some(msg, |d, (m, err)| d.child(if err { grey(m).text_color(theme::c(theme::DANGER)) } else { grey(m) }))
            .child(buttons);
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &gpui::KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(FeedbackEvent::Close) }))
            .child(sheet::sheet("Send Feedback", 480.0, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_earlier_session_is_named_by_day() {
        let day = 86_400_000;
        let now = 20_000 * day + 14 * 3_600_000;
        assert_eq!(when_text(now - 3_600_000, now, 0), "Today 13:00");
        assert_eq!(when_text(now - day, now, 0), "Yesterday 14:00");
        assert_eq!(when_text(now - 3 * day, now, 0), "3 days ago 14:00");
    }

    /// The sheet opens simple: the optional ticks stay behind Options until it is opened, and where you are is still sent.
    #[gpui::test]
    fn the_options_are_closed_until_asked_and_the_trace_still_goes(cx: &mut gpui::TestAppContext) {
        cx.update(crate::kit::init);
        let live: LiveOf = std::rc::Rc::new(|_| None);
        let (view, cx) = cx.add_window_view(|_, cx| FeedbackSheet::new(live, Where::default(), cx));
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| v.options_open()), "closed by default");
        assert!(view.read_with(cx, |v, _| v.context().is_some()), "where you are goes with the words by default");
        view.update(cx, |v, cx| { v.options = true; cx.notify(); });
        assert!(view.read_with(cx, |v, _| v.options_open()));
    }

    #[test]
    fn a_failed_send_says_why() {
        assert!(failure_text(401).contains("Sign in"));
        assert!(failure_text(429).contains("tomorrow"));
        assert!(failure_text(413).contains("too much"));
        assert!(failure_text(500).contains("Check your connection"));
    }
}
