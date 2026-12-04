//! The quick-copy question (web ui/QuickWait.tsx): files of an online project that still play from their quick copies
//! would be printed small. When Ready waits for the originals and then runs; With Quick Copies runs now (and Session
//! info.txt says so); Cancel stops. The words and the check are `editor_core::quick`.
use crate::kit::{sheet, theme, Push, Tone};
use crate::panels::audio::LiveOf;
use editor_core::quick::{self, Choice};
use editor_core::share::Site;
use gpui::{Context, EventEmitter, FocusHandle, Window, div, prelude::*, px};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickEvent {
    /// Cancel, With Quick Copies, or When Ready once every original was here.
    Done(Choice),
}

pub struct QuickWait {
    what: String,
    verb: String,
    hashes: Vec<String>,
    left: usize,
    waiting: bool,
    /// The last check failed (offline, signed out): still waiting, trying again.
    unsure: bool,
    /// Checks failed in a row; at `quick::GIVE_UP_AFTER` the wait stops (`gave_up`) until When Ready is pressed again.
    fails: u32,
    gave_up: bool,
    live: LiveOf,
    site: Site,
    project: String,
    focus: FocusHandle,
}
impl EventEmitter<QuickEvent> for QuickWait {}

impl QuickWait {
    pub fn new(what: &str, verb: &str, project: String, hashes: Vec<String>, live: LiveOf, cx: &mut Context<Self>) -> Self {
        QuickWait { what: what.into(), verb: verb.into(), left: hashes.len(), hashes, waiting: false, unsure: false, fails: 0, gave_up: false, live, site: Site::from_env(), project, focus: cx.focus_handle() }
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    /// The files still quick (what Session info.txt names after With Quick Copies).
    pub fn hashes(&self) -> &[String] { &self.hashes }

    /// When Ready: ask the api every few seconds; once no original is missing the work runs.
    fn ready(&mut self, cx: &mut Context<Self>) {
        if self.waiting { return; }
        self.waiting = true;
        self.fails = 0;
        self.gave_up = false;
        cx.notify();
        cx.spawn(async move |this, cx| loop {
            let Ok(got) = this.update(cx, |s, cx| (s.live)(cx).map(|l| (l, s.site.clone(), s.project.clone(), s.hashes.clone()))) else { return };
            // The app went away: nothing to check with, so the wait stops instead of hanging.
            let Some((live, site, project, hashes)) = got else {
                let _ = this.update(cx, |s, cx| { s.waiting = false; s.unsure = false; s.gave_up = true; cx.notify(); });
                return;
            };
            let l = live.clone();
            let polled = live.handle.spawn(async move { quick::still_quick(&l.client, &site, &project, &hashes).await }).await
                .unwrap_or_else(|e| Err(e.to_string()));
            let Ok(done) = this.update(cx, |s, cx| {
                s.unsure = false;
                match quick::poll(polled) {
                    quick::Poll::Ready => { s.left = 0; cx.emit(QuickEvent::Done(Choice::WhenReady)); }
                    quick::Poll::Left(left) => { s.fails = 0; s.left = left.len(); s.hashes = left; }
                    quick::Poll::Unknown => {
                        s.unsure = true;
                        s.fails += 1;
                        if s.fails >= quick::GIVE_UP_AFTER { s.waiting = false; s.unsure = false; s.gave_up = true; }
                    }
                }
                cx.notify();
                s.left == 0 || s.gave_up
            }) else { return };
            if done { return; }
            cx.background_executor().timer(Duration::from_secs(3)).await;
        }).detach();
    }
}

impl Render for QuickWait {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = quick::still_line(self.left);
        let body = div().flex().flex_col().gap(theme::sp(3.))
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(quick::body(&self.what, &self.verb, self.left, self.waiting)))
            .children(self.unsure.then(|| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Couldn't check the originals just now. Trying again.")))
            .children(self.gave_up.then(|| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::WARNING))
                .child(format!("Couldn't check the originals. Try again, or {} with the quick copies.", self.verb.to_lowercase()))))
            .child(div().flex().justify_end().gap(theme::sp(2.))
                .child(Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(QuickEvent::Done(Choice::Cancel)))))
                .child(Push::new("quick", format!("{} with Quick Copies", self.verb)).on_click(cx.listener(|_, _, _, cx| cx.emit(QuickEvent::Done(Choice::WithQuick)))))
                .child(Push::new("ready", if self.waiting { "Waiting for Originals…".to_string() } else { format!("{} When Ready", self.verb) })
                    .tone(Tone::Main).disabled(self.waiting).on_click(cx.listener(|this, _, _, cx| this.ready(cx)))));
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &gpui::KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(QuickEvent::Done(Choice::Cancel)) }))
            .child(sheet::sheet(title, theme::P_SHEET, body))
    }
}
