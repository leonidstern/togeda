//! File › Send for Review… (web ShareDialog.tsx ReviewTab): the review's name, who it goes to (email addresses and a
//! link for anyone), an optional square cover, how long the links work, and Send. The app makes the mix (an export
//! into Bounced Files with its AAC copy, `mix_render`), this program uploads it with the project's section names and
//! makes the review (`editor_core::review`); the sheet ends with each person's link and Copy Link. Signed out, it
//! signs in the way the Share sheet does (`share::sign_in`). A project that stays on this Mac sends only the mix, its
//! cover and the section names; it never goes online.
//! Reviewers' comments come back into the Chat (crates/app/src/online.rs). Not here: the picture's copy, More People
//! on a review already sent.
use crate::kit::{sheet, theme, Checkbox, FieldEvent, Push, Select, TextField, Tone};
use crate::panels::audio::LiveOf;
use crate::panels::Doc;
use editor_core::review::{self, Link, SendOpts};
use editor_core::share::{self, PutError, Site, Standing};
use editor_core::versions as logic;
use gpui::{App, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, FontWeight, SharedString, Subscription, Window, div, prelude::*, px};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum ReviewEvent { Close, /// The send ended (a sheet put behind says so).
    Ended }

/// The links a review has: its number and each person's address.
#[derive(Clone, Debug, PartialEq)]
pub struct Made { pub n: i64, pub links: Vec<Link>, pub note: Option<String> }

enum Stage {
    Loading,
    /// No app, no connection, or not allowed: the sentence.
    Problem(String),
    SignedOut { waiting: bool, error: Option<String> },
    Form { error: Option<String> },
    /// Making and sending: the step in words and how far (0..1).
    Sending { step: Arc<Mutex<(String, f64)>>, cancel: Arc<AtomicBool>, gate: Arc<review::Gate> },
    Sent(Made),
}

pub struct ReviewSheet {
    doc: Entity<Doc>,
    live: LiveOf,
    site: Site,
    stage: Stage,
    /// The online project's id (the project itself or its shared copy), None while it's only on this Mac.
    online: Option<String>,
    name: Entity<TextField>,
    to: Entity<TextField>,
    /// Which review this will be (its default name), and whether the typed name is still that one.
    next: usize,
    link: bool,
    days: SharedString,
    /// The picked cover: the file's name and the square picture made of it.
    cover: Option<(String, Vec<u8>)>,
    copied: Option<usize>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}
impl EventEmitter<ReviewEvent> for ReviewSheet {}

const DAYS: [(&str, &str); 4] = [("7", "7 days"), ("14", "14 days"), ("30", "30 days"), ("90", "90 days")];

fn grey(s: impl Into<SharedString>) -> gpui::Div { div().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2)).child(s.into()) }
fn danger(s: impl Into<SharedString>) -> gpui::Div { div().text_size(px(theme::T_SM)).text_color(theme::c(theme::DANGER)).child(s.into()) }

impl ReviewSheet {
    pub fn new(doc: Entity<Doc>, live: LiveOf, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| TextField::new("Review name", cx));
        let to = cx.new(|cx| TextField::new("Email addresses, separated by commas", cx));
        let subs = [&name, &to].map(|f| cx.subscribe(f, |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(_) => this.send(cx),
                FieldEvent::Cancel => this.close(cx),
                FieldEvent::Changed(_) => {}
            }
            cx.notify();
        })).into_iter().collect::<Vec<_>>();
        // The next review's number: this project's Review versions here, plus one.
        let (next, project) = {
            let d = doc.read(cx);
            (d.versions().filter(|v| v.name.as_deref().is_some_and(|n| n.starts_with("Review "))).count() + 1, d.name().to_string())
        };
        name.update(cx, |f, cx| f.set_text(review::default_name(&project, next), cx));
        let mut s = ReviewSheet { doc, live, site: Site::from_env(), stage: Stage::Loading, online: None, name, to, next, link: true, days: "14".into(), cover: None, copied: None, focus: cx.focus_handle(), _subs: subs };
        s.load(cx);
        s
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    /// Tests put the sheet at its form, as the app's standing answer would.
    #[cfg(test)]
    pub(crate) fn stand(&mut self, online: Option<String>, cx: &mut Context<Self>) { self.online = online; self.stage = Stage::Form { error: None }; cx.notify(); }
    /// The sheet's state in words, for tests: "form" with its error, "sent", and so on.
    #[cfg(test)]
    pub(crate) fn seen(&self) -> (&'static str, Option<String>) {
        match &self.stage {
            Stage::Loading => ("loading", None), Stage::Problem(e) => ("problem", Some(e.clone())), Stage::SignedOut { .. } => ("signed out", None),
            Stage::Form { error } => ("form", error.clone()), Stage::Sending { .. } => ("sending", None), Stage::Sent(_) => ("sent", None),
        }
    }
    #[cfg(test)]
    pub(crate) fn set_people(&mut self, text: &str, link: bool, cx: &mut Context<Self>) { self.to.update(cx, |f, cx| f.set_text(text.to_string(), cx)); self.link = link; }
    #[cfg(test)]
    pub(crate) fn send_now(&mut self, cx: &mut Context<Self>) { self.send(cx); }
    #[cfg(test)]
    pub(crate) fn name_text(&self, cx: &App) -> String { self.name.read(cx).text().to_string() }
    /// Making and sending is running.
    pub fn sending(&self) -> bool { matches!(self.stage, Stage::Sending { .. }) }

    fn close(&mut self, cx: &mut Context<Self>) {
        // A running send is stopped, not closed over: it ends by itself and then the sheet says so.
        // Once the review's request is out there is nothing to cancel: it ends as a review.
        if let Stage::Sending { cancel, gate, .. } = &self.stage { if gate.cancel() { cancel.store(true, Ordering::Relaxed); } return; }
        cx.emit(ReviewEvent::Close);
    }

    fn run<T: Send + 'static, F: std::future::Future<Output = T> + Send + 'static>(&mut self, cx: &mut Context<Self>, work: impl FnOnce(applink::Client, Site) -> F, then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static) {
        let Some(live) = (self.live)(cx) else {
            self.stage = Stage::Problem("Sending for review needs the Togeda app, which isn't connected.".into());
            return cx.notify();
        };
        let job = live.handle.spawn(work(live.client.clone(), self.site.clone()));
        cx.spawn(async move |this, cx| {
            if let Ok(v) = job.await { let _ = this.update(cx, |s, cx| { then(s, v, cx); cx.notify(); }); }
        }).detach();
    }

    fn project(&self, cx: &App) -> String {
        let d = self.doc.read(cx);
        d.edit.project_id().map(String::from).or_else(|| (self.live)(cx).map(|l| l.project.clone())).unwrap_or_default()
    }

    /// Where the project stands: signed out, only here, or online.
    fn load(&mut self, cx: &mut Context<Self>) {
        let project = self.project(cx);
        self.run(cx, move |client, site| async move { share::standing(&client, &site, &project).await }, |this, got, cx| match got {
            Err(e) => this.stage = Stage::Problem(e),
            Ok(Standing::SignedOut) => this.stage = Stage::SignedOut { waiting: false, error: None },
            Ok(Standing::Online { id, info }) => {
                if matches!(info.role.as_str(), "owner" | "editor") {
                    this.online = Some(id);
                    this.stage = Stage::Form { error: None };
                } else {
                    this.stage = Stage::Problem("Only people who can edit this project can send it for review.".into());
                }
            }
            Ok(Standing::Local { .. }) => {
                let project = this.project(cx);
                this.online = None;
                this.stage = if share::is_uuid(&project) { Stage::Form { error: None } } else { Stage::Problem("This project's file has no id of its own yet, so it can't send a review.".into()) };
            }
        });
    }

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::SignedOut { waiting: true, error: None };
        self.run(cx, |client, site| async move { share::sign_in(&client, &site).await }, |this, got, cx| match got {
            Ok(_) => { crate::collab::recheck(cx); this.stage = Stage::Loading; this.load(cx); }
            Err(e) => this.stage = Stage::SignedOut { waiting: false, error: Some(e) },
        });
        cx.notify();
    }

    /// Choose Picture…: a JPEG or PNG, cropped to its middle square.
    fn pick_cover(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let made = cx.background_executor().spawn(async move {
                let bytes = std::fs::read(&path).map_err(|_| "That picture didn't open. Choose a JPEG or PNG.".to_string())?;
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                review::square_cover(&bytes).map(|png| (name, png))
            }).await;
            let _ = this.update(cx, |s, cx| {
                match made { Ok(c) => { s.cover = Some(c); if let Stage::Form { error } = &mut s.stage { *error = None; } } Err(e) => if let Stage::Form { error } = &mut s.stage { *error = Some(e); } }
                cx.notify();
            });
        }).detach();
    }

    fn fail(&mut self, text: String) { self.stage = Stage::Form { error: Some(text) }; }

    /// Makes the mix in the app, sends it, makes the review and shows the links.
    fn send(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Form { .. }) { return; }
        let typed = self.to.read(cx).text().to_string();
        let people = match review::people(&typed, self.link) { Ok(p) => p, Err(e) => return self.fail(e) };
        let Some(live) = (self.live)(cx) else { return self.fail("Sending for review needs the Togeda app, which isn't connected.".into()) };
        let (song, project_name) = { let d = self.doc.read(cx); (d.song.clone(), d.name().to_string()) };
        if song.clips.is_empty() { return self.fail("There's nothing to play yet. Add audio first.".into()); }
        let name = self.name.read(cx).text().to_string();
        let o = SendOpts {
            project: self.project(cx), online: self.online.clone(), name: project_name.clone(),
            label: review::label_for(&name, &project_name, self.next), people, days: self.days.parse().unwrap_or(14), times: "bars".into(),
            cover: self.cover.as_ref().map(|c| c.1.clone()),
        };
        let base = review::base_info(&song);
        let step = Arc::new(Mutex::new(("Making the mix…".to_string(), 0.0)));
        let cancel = Arc::new(AtomicBool::new(false));
        let gate = Arc::new(review::Gate::default());
        self.stage = Stage::Sending { step: step.clone(), cancel: cancel.clone(), gate: gate.clone() };
        let (site, client, handle) = (self.site.clone(), live.client.clone(), live.handle.clone());
        // The step in words, a few times a second while it runs.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            if !this.update(cx, |s, cx| { cx.notify(); s.sending() }).unwrap_or(false) { break; }
        }).detach();
        let sent_name = if name.trim().is_empty() { review::default_name(&project_name, self.next) } else { name.trim().to_string() };
        cx.spawn(async move |this, cx| {
            // The mix: a float WAV for the levels and the AAC copy for the reviewers, made by the app.
            let mut eo = crate::panels::export::ExportOpts::new(&song);
            eo.kind = crate::panels::export::Kind::Mix;
            eo.format = crate::panels::export::Format::Float32;
            eo.m4a = true;
            let job = eo.job(&project_name, None);
            let st = step.clone();
            let progress = Rc::new(move |p: f64| *st.lock().unwrap() = (format!("Making the mix… {:.0}%", p * 100.0), p * 0.6));
            let done = crate::mix_render::render_in_app(live.clone(), song.clone(), job, eo.printed, false, cancel.clone(), progress, cx).await;
            // Whatever the app wrote for the review is the review's own: removed on every way out.
            let made = done.and_then(|d| { let m = review::made_files(&d); if m.is_err() { review::clean_files(&d); } m });
            let result: Result<(review::Sent, Vec<PathBuf>), String> = match made {
                Err(e) if e.starts_with("cancel") => Err(review::error_text(&PutError::Failed(review::CANCELED.into()))),
                Err(e) => Err(e),
                Ok((wav, m4a)) => {
                    *step.lock().unwrap() = ("Reading the mix…".into(), 0.62);
                    let (w2, m2) = (wav.clone(), m4a.clone());
                    let mix = cx.background_executor().spawn(async move { review::prepare(&w2, &m2) }).await;
                    let sent = match mix {
                        Err(e) => Err(e),
                        Ok(_) if gate.canceled() => Err(review::error_text(&PutError::Failed(review::CANCELED.into()))),
                        Ok(mix) => {
                            let (st, g2) = (step.clone(), gate.clone());
                            // Uploading runs on the app connection's runtime (the api's tokens come from the app).
                            let job = handle.spawn(async move {
                                review::send_from_app(&client, &site, &base, &mix, &o, &g2, move |s| { let mut g = st.lock().unwrap(); g.1 = (g.1).max(0.65); g.0 = s; }).await
                            });
                            job.await.map_err(|e| format!("The send stopped: {e}")).and_then(|r| r.map_err(|e: PutError| review::error_text(&e)))
                        }
                    };
                    // A review's mix isn't an export: the files go once the review has them.
                    for f in [&wav, &m4a] { let _ = std::fs::remove_file(f); }
                    sent.map(|s| (s, vec![]))
                }
            };
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok((sent, _)) => {
                        // The project as it was sent, kept in its history (the web keeps it for a project that stays here).
                        s.doc.update(cx, |d, cx| { let _ = logic::save_named(&mut d.edit, &format!("Review {sent_name}")); d.changed(cx); });
                        let note = sent.cover_failed.then(|| "The cover didn't go up, so the review was sent without it.".to_string());
                        crate::collab::recheck(cx); // the window reads the new review's comments from now on
                        s.stage = Stage::Sent(Made { n: sent.n, links: sent.links, note });
                    }
                    Err(e) => s.stage = Stage::Form { error: Some(e) },
                }
                cx.emit(ReviewEvent::Ended);
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn copy(&mut self, i: usize, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(i);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let _ = this.update(cx, |s, cx| { s.copied = None; cx.notify(); });
        }).detach();
    }

    fn form(&self, error: &Option<String>, cx: &mut Context<Self>) -> gpui::Div {
        let view = cx.entity().downgrade();
        let v = view.clone();
        let days = Select::new("review-days", self.days.clone()).width(120.0).on_change(move |d: &SharedString, _, cx: &mut App| {
            let d = d.clone();
            v.update(cx, |s, cx| { s.days = d; cx.notify(); }).ok();
        });
        let days = DAYS.iter().fold(days, |s, (v, l)| s.option(*v, *l));
        let cover = match &self.cover {
            Some((name, _)) => div().flex().items_center().gap(theme::sp(2.))
                .child(div().min_w_0().text_size(px(theme::T_SM)).child(name.clone()))
                .child(Push::new("cover-remove", "Remove").small().on_click(cx.listener(|this, _, _, cx| { this.cover = None; cx.notify(); }))),
            None => div().flex().child(Push::new("cover-pick", "Choose Picture…").small().on_click(cx.listener(|this, _, _, cx| this.pick_cover(cx)))),
        };
        let lw = 96.0;
        div().flex().flex_col().gap(theme::sp(2.5))
            .child(grey(if self.online.is_some() { review::ONLINE_TEXT } else { review::LOCAL_TEXT }))
            .child(sheet::field_row_to("Name", lw, &self.name, div().flex_1().min_w_0().child(self.name.clone()), None, cx))
            .child(sheet::field_row_to("To", lw, &self.to, div().flex_1().min_w_0().child(self.to.clone()), Some("Togeda doesn't email reviewers yet. Copy each link and send it yourself.".into()), cx))
            .child(div().pl(px(lw + 10.)).child(Checkbox::new("review-link", "Also make a link for anyone", self.link).on_toggle(move |on, _, cx| {
                view.update(cx, |s, cx| { s.link = on; cx.notify(); }).ok();
            })))
            .child(sheet::field_row("Cover", lw, cover, Some("A square picture on the review page. Optional.".into())))
            .child(sheet::field_row("Links work for", lw, div().flex().child(days), None))
            .when_some(error.clone(), |d, e| d.child(danger(e)))
            .child(div().flex().items_center().gap(theme::sp(2.))
                .child(div().flex_1())
                .child(Push::new("cancel", "Cancel").on_click(cx.listener(|this, _, _, cx| this.close(cx))))
                .child(Push::new("send-review", "Send for Review").tone(Tone::Main).on_click(cx.listener(|this, _, _, cx| this.send(cx)))))
    }

    fn sent(&self, m: &Made, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(theme::sp(2.5))
            .child(div().font_weight(FontWeight::MEDIUM).child(format!("Review v{} is ready.", m.n)))
            .child(grey("Togeda doesn't email reviewers yet. Copy each link and send it yourself."))
            .when_some(m.note.clone(), |d, n| d.child(grey(n)));
        for (i, l) in m.links.iter().enumerate() {
            let url = l.url.clone();
            let who = if l.email.is_empty() { l.name.clone() } else { format!("{} · {}", l.name, l.email) };
            let label = if self.copied == Some(i) { "Copied" } else { "Copy Link" };
            body = body.child(div().flex().flex_col().gap(theme::sp(1.))
                .child(div().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2)).child(who))
                .child(div().flex().items_center().gap(theme::sp(2.))
                    .child(div().flex_1().min_w_0().text_size(px(theme::T_SM)).child(l.url.clone()))
                    .child(Push::new(SharedString::from(format!("copy-{i}")), label).small().tone(Tone::Main)
                        .on_click(cx.listener(move |this, _, _, cx| this.copy(i, url.clone(), cx))))));
        }
        body.child(div().flex().child(div().flex_1()).child(Push::new("done", "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(ReviewEvent::Close)))))
    }
}

impl Render for ReviewSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let committed = matches!(&self.stage, Stage::Sending { gate, .. } if gate.committed());
        let cancel = |cx: &mut Context<Self>| div().flex().child(div().flex_1()).child(Push::new("cancel", "Cancel").on_click(cx.listener(|this, _, _, cx| this.close(cx))));
        let stage = std::mem::replace(&mut self.stage, Stage::Loading);
        let body = match &stage {
            Stage::Loading => div().flex().flex_col().gap(theme::sp(2.5)).child(grey("Loading…")).child(cancel(cx)),
            Stage::Problem(e) => div().flex().flex_col().gap(theme::sp(2.5)).child(grey(e.clone())).child(cancel(cx)),
            Stage::SignedOut { waiting, error } => div().flex().flex_col().gap(theme::sp(2.5))
                .child(grey(if *waiting { "Finish signing in with Google in your browser, then come back to Togeda." } else { "Sign in with Google to send this project for review. Togeda opens your browser for it. The project itself stays where it is." }))
                .when_some(error.clone(), |d, e| d.child(danger(e)))
                .child(div().flex().items_center().gap(theme::sp(2.))
                    .child(div().flex_1())
                    .child(Push::new("cancel", "Cancel").on_click(cx.listener(|this, _, _, cx| this.close(cx))))
                    .child(Push::new("sign-in", if *waiting { "Waiting for Your Browser…" } else { "Sign In with Google" }).tone(Tone::Main).disabled(*waiting)
                        .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))))),
            Stage::Form { error } => self.form(error, cx),
            Stage::Sending { step, .. } => {
                let (text, p) = step.lock().unwrap().clone();
                div().flex().flex_col().gap(theme::sp(2.5))
                    .child(div().text_color(theme::c(theme::FG_2)).child(text))
                    .child(div().h(px(theme::LINE_W * 2.)).w_full().bg(theme::c(theme::FILL_2))
                        .child(div().h_full().w(gpui::relative(p.clamp(0.0, 1.0) as f32)).bg(theme::c(theme::ACCENT))))
                    .when(!committed, |d| d.child(cancel(cx)))
            }
            Stage::Sent(m) => self.sent(m, cx),
        };
        self.stage = stage;
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { this.close(cx) }))
            .child(sheet::sheet("Send for Review", 520.0, body))
    }
}
