//! File › Share… (web ShareDialog.tsx, the People tab): signed out, Sign In with Google (the app opens the person's
//! browser, `editor_core::share::sign_in`); a project that's only on this computer, Put Online and Share (a clean
//! copy unless Include history is ticked, with what it sends and the Not sent list); an online project, Invite by
//! email, the people in it and the project link with Copy Link. The sentences and the work are
//! `editor_core::share`; this file is the sheet. Review (Send for Review), role changes, Remove, Make New Link, the
//! agent link are the web's still. An online project's owner also gets Stop Sharing… (`editor_core::stop_sharing`):
//! a confirm with the online copy to Trash or deleted now, what this Mac lacks coming down, then the project is local.
use crate::kit::{sheet, theme, Checkbox, FieldEvent, Push, Select, TextField, Tone};
use crate::panels::audio::LiveOf;
use crate::panels::Doc;
use editor_core::share::{self, Online, PutError, PutOpts, SharePlan, Site, Standing};
use editor_core::share_copy::{self, Placed};
use editor_core::stop_sharing::{self, StopError, StopOpts};
use gpui::{App, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, FontWeight, Global, SharedString, Subscription, Window, div, prelude::*, px};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sync::api::ProjectInfo;

#[derive(Clone, Debug, PartialEq)]
pub enum ShareEvent {
    Close,
    /// A clean copy went online and is a project on this Mac now: the window moves to it.
    Moved(Placed, String),
    /// Stop Sharing worked: the project is local again in this window; the line says so.
    Stopped(String),
}

/// Where a togeda-bridge://auth link goes when the system hands it to this program: on to the app's sign-in
/// (`ClientMsg::SignInBack`). The window sets it once it has the app's connection.
pub struct SignInLink(pub Arc<dyn Fn(String) + Send + Sync>);
impl Global for SignInLink {}

/// A project that's only here.
#[derive(Default)]
struct Local {
    plan: Option<SharePlan>,
    history: bool,
    /// Unused Project Audio files ticked to go along.
    keep: Vec<String>,
    choosing: bool,
    /// Put Online is running: its step in words.
    going: Option<Arc<Mutex<String>>>,
    error: Option<String>,
    /// Locked to this Mac, or an alternative: why it can't go online.
    blocked: Option<&'static str>,
}

/// Stop Sharing, from the button or File › Stop Sharing….
#[derive(Default)]
struct Stop {
    /// The confirm is showing.
    confirming: bool,
    /// The online copy is deleted at the next cleanup instead of waiting in Trash.
    delete_now: bool,
    /// It is running: its step in words.
    going: Option<Arc<Mutex<String>>>,
    error: Option<String>,
    /// Files couldn't come down: the next try goes on without them.
    anyway: bool,
}

enum Stage {
    Loading,
    /// No app, no connection: the sentence.
    Problem(String),
    SignedOut { waiting: bool, error: Option<String> },
    Local(Local),
    Online { id: String, info: ProjectInfo, note: Option<String> },
}

pub struct ShareSheet {
    doc: Entity<Doc>,
    live: LiveOf,
    site: Site,
    stage: Stage,
    email: Entity<TextField>,
    typed: String,
    role: SharedString,
    /// The line under Invite or under the link ("invite", "link"), and whether it's an error.
    msg: Option<(&'static str, String, bool)>,
    /// The address just invited: its link shows under the line.
    invited: bool,
    /// The Copy Link button that says Copied.
    copied: Option<String>,
    /// A link change on its way: picks wait for it (and the list's refresh).
    linking: bool,
    stop: Stop,
    /// File › Stop Sharing… asked before the stage was read: the confirm shows once it is.
    stop_when_ready: bool,
    focus: FocusHandle,
    _sub: Subscription,
}
impl EventEmitter<ShareEvent> for ShareSheet {}

fn grey(s: impl Into<SharedString>) -> gpui::Div { div().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2)).child(s.into()) }
fn head(s: &'static str) -> gpui::Div { div().font_weight(FontWeight::MEDIUM).text_size(px(theme::T_BASE)).child(s) }
fn danger(s: impl Into<SharedString>) -> gpui::Div { div().text_size(px(theme::T_SM)).text_color(theme::c(theme::DANGER)).child(s.into()) }
/// An address in full, wrapping anywhere.
fn linkbox(s: impl Into<SharedString>) -> gpui::Div { div().flex_1().min_w_0().text_size(px(theme::T_SM)).child(s.into()) }

impl ShareSheet {
    pub fn new(doc: Entity<Doc>, live: LiveOf, cx: &mut Context<Self>) -> Self {
        let mut typed = String::new();
        let email = cx.new(|cx| { let mut t = TextField::new("Email address", cx); typed = t.keep_draft("share-email", cx); t });
        let sub = cx.subscribe(&email, |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Changed(s) => this.typed = s.clone(),
                FieldEvent::Submit(_) => this.invite(cx),
                FieldEvent::Cancel => cx.emit(ShareEvent::Close),
            }
            cx.notify();
        });
        let mut s = ShareSheet { doc, live, site: Site::from_env(), stage: Stage::Loading, email, typed, role: "editor".into(), msg: None, invited: false, copied: None, linking: false, stop: Stop::default(), stop_when_ready: false, focus: cx.focus_handle(), _sub: sub };
        s.load(None, cx);
        s
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    /// Tests put the sheet where the app's answers would: only here with a plan, or online.
    #[cfg(test)]
    pub(crate) fn stand(&mut self, at: Result<SharePlan, (String, ProjectInfo)>, cx: &mut Context<Self>) {
        self.stage = match at {
            Ok(plan) => Stage::Local(Local { plan: Some(plan), ..Default::default() }),
            Err((id, info)) => Stage::Online { id, info, note: None },
        };
        cx.notify();
    }
    /// Include history ticked, the files ticked, and the line under Invite, for tests.
    #[cfg(test)]
    pub(crate) fn seen(&self) -> (bool, Vec<String>, Option<String>) {
        let (history, keep) = match &self.stage { Stage::Local(l) => (l.history, l.keep.clone()), _ => (false, vec![]) };
        (history, keep, self.msg.as_ref().map(|m| m.1.clone()))
    }

    /// The project this window has (tests make it the online one).
    #[cfg(test)]
    pub(crate) fn here(&self, cx: &App) -> String { self.project(cx) }
    /// Whether Stop Sharing's confirm shows, and its line under the buttons, for tests.
    #[cfg(test)]
    pub(crate) fn stop_seen(&self) -> (bool, Option<String>) {
        (self.stop.confirming, self.msg.as_ref().filter(|m| m.0 == "stop").map(|m| m.1.clone()))
    }

    /// Runs `work` on the app connection's runtime and hands its answer back to the sheet.
    fn run<T: Send + 'static, F: Future<Output = T> + Send + 'static>(&mut self, cx: &mut Context<Self>, work: impl FnOnce(applink::Client, Site) -> F, then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static) {
        let Some(live) = (self.live)(cx) else {
            self.stage = Stage::Problem("Sharing needs the Togeda app, which isn't connected.".into());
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

    /// Where the project stands: signed out, only here, or online. `note`: what just happened (it went up, or its copy
    /// couldn't open), kept whatever the answer.
    fn load(&mut self, note: Option<String>, cx: &mut Context<Self>) {
        let project = self.project(cx);
        self.run(cx, move |client, site| async move { share::standing(&client, &site, &project).await }, move |this, got, cx| match got {
            Err(e) => this.stage = Stage::Problem(note.map_or(e.clone(), |n| format!("{n} {e}"))),
            Ok(Standing::SignedOut) => this.stage = Stage::SignedOut { waiting: false, error: note },
            Ok(Standing::Online { id, info }) => {
                this.stage = Stage::Online { id, info, note };
                if std::mem::take(&mut this.stop_when_ready) { this.ask_stop(cx); }
            }
            Ok(Standing::Local { locked }) => {
                let alt = editor_core::alternatives::is_alternative(this.doc.read(cx).path());
                let blocked = if alt { Some(share::ALT_TEXT) } else if locked { Some(share::LOCKED_TEXT) } else { None };
                this.stage = Stage::Local(Local { blocked, error: note, ..Default::default() });
                if blocked.is_none() { this.plan(cx); }
            }
        });
    }

    /// What Put Online would send: the project's Audio Files are read off the window's thread.
    fn plan(&mut self, cx: &mut Context<Self>) {
        let (song, dirs, versions) = {
            let d = self.doc.read(cx);
            (d.edit.ed.doc.fork(), editor_core::trackcopy::audio_dirs(d.path()), d.versions().filter(|v| v.kind == "named").count())
        };
        cx.spawn(async move |this, cx| {
            let plan = cx.background_executor().spawn(async move { share::plan(&song, versions, &share::audio_index(&dirs)) }).await;
            let _ = this.update(cx, |s, cx| {
                if let Stage::Local(l) = &mut s.stage {
                    match plan { Ok(p) => l.plan = Some(p), Err(e) => l.error = Some(match l.error.take() { Some(n) => format!("{n} {e}"), None => e }) }
                }
                cx.notify();
            });
        }).detach();
    }

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::SignedOut { waiting: true, error: None };
        self.run(cx, |client, site| async move { share::sign_in(&client, &site).await }, |this, got, cx| match got {
            Ok(_) => { crate::collab::recheck(cx); this.stage = Stage::Loading; this.load(None, cx); }
            Err(e) => this.stage = Stage::SignedOut { waiting: false, error: Some(e) },
        });
        cx.notify();
    }

    fn put_online(&mut self, cx: &mut Context<Self>) {
        let project = self.project(cx);
        let Stage::Local(l) = &mut self.stage else { return };
        let Some(plan) = l.plan.clone().filter(|_| l.going.is_none()) else { return };
        let said = Arc::new(Mutex::new("Putting online…".to_string()));
        l.going = Some(said.clone());
        l.error = None;
        let (history, keep) = (l.history, l.keep.clone());
        let (song, comments, o) = {
            let d = self.doc.read(cx);
            let o = PutOpts { project, name: d.name().to_string(), history, keep, versions: d.versions().cloned().collect(), new_id: share::new_id(), states: d.edit.plugin_states().clone() };
            (d.edit.ed.doc.fork(), d.edit.ed.comments.as_ref().map(|c| c.fork()), o)
        };
        // The step in words, a few times a second while it runs.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let going = this.update(cx, |s, cx| { cx.notify(); matches!(&s.stage, Stage::Local(l) if l.going.is_some()) });
            if !going.unwrap_or(false) { break; }
        }).detach();
        self.run(cx, move |client, site| async move {
            share::put_online_from_app(&client, &site, &song, comments.as_ref(), &plan, &o, move |s| *said.lock().unwrap() = s).await
        }, |this, got: Result<Online, PutError>, cx| {
            // The project that went up saves a "Put Online" version with its mix once its window sees it online.
            if let Ok(online) = &got { crate::online::put_online(cx, &online.id); }
            match got {
            Ok(online) if online.copy.song.is_some() => this.move_to_copy(online, cx),
            Ok(online) => { crate::collab::recheck(cx); this.stage = Stage::Loading; this.load(Some(online.line()), cx); }
            Err(e) => if let Stage::Local(l) = &mut this.stage { l.going = None; l.error = Some(e.text()); },
        }});
        cx.notify();
    }

    /// A clean copy is online: it becomes a project on this Mac (the original steps aside as "<Name> (before sharing)")
    /// and the window moves to it. If that can't be done the sheet shows the online project and says why.
    fn move_to_copy(&mut self, online: Online, cx: &mut Context<Self>) {
        let project = self.project(cx);
        // The copy and its audio are written off the window's thread; only the renames happen on it.
        let (file, name, plugins, user) = {
            let d = self.doc.read(cx);
            (d.edit.path.clone(), d.edit.name.clone(), d.edit.plugin_states().clone(), d.edit.ed.user.clone())
        };
        let (copy, id) = (online.copy.clone(), online.id.clone());
        cx.spawn(async move |this, cx| {
            let staged = cx.background_executor().spawn(async move { share_copy::stage(&file, &name, &plugins, &copy, &id, &user) }).await;
            // The staged copy is the sheet's until `swap` moves it; if the sheet is gone by then, it goes.
            let mut staged = Some(staged);
            let done = this.update(cx, |s, cx| {
                let placed = staged.take().unwrap_or_else(|| Err(anyhow::anyhow!("The copy wasn't made.")))
                    .and_then(|st| s.doc.update(cx, |d, _| share_copy::swap(&mut d.edit, st)));
                match placed {
                    Ok(p) => {
                        // The online line comes first, then where things are; the shell says the rest.
                        let id = online.id.clone();
                        let noted = p.clone();
                        s.run(cx, move |client, _| async move { share_copy::note_in_app(&client, &project, &noted, &id).await }, |_, _, _| {});
                        cx.emit(ShareEvent::Moved(p, online.line()));
                    }
                    Err(e) => { s.stage = Stage::Loading; s.load(Some(format!("{} {e}", online.line())), cx); }
                }
                cx.notify();
            });
            if done.is_err() { if let Some(Ok(st)) = staged { st.discard(); } }
        }).detach();
    }

    /// Stop Sharing… (the button, File › Stop Sharing…): the confirm, when this window's project is the online one and
    /// the person owns it; else the line says why not. Before the stage is read, it waits for it.
    pub fn ask_stop(&mut self, cx: &mut Context<Self>) {
        if self.stopping() { return; } // a run is going: its state stays
        let here = self.project(cx);
        let why = match &self.stage {
            Stage::Loading => { self.stop_when_ready = true; return; }
            Stage::Online { id, info, .. } if info.role == "owner" && *id == here => None,
            Stage::Online { id, .. } if *id != here => Some("This window has the project from before sharing, which is only on this Mac. Its online copy can't be stopped from here."),
            Stage::Online { .. } => Some("Only the owner can stop sharing."),
            _ => Some("This project isn't online."),
        };
        match why {
            Some(w) => self.msg = Some(("stop", w.into(), true)),
            None => { self.msg = None; self.stop = Stop { confirming: true, ..Stop::default() }; }
        }
        cx.notify();
    }
    /// Stopping is running (the sheet closes only when it ends).
    fn stopping(&self) -> bool { self.stop.going.is_some() }

    /// Brings down what this Mac lacks, closes the online project and makes the open project local again under a new
    /// id (`editor_core::stop_sharing`); a failure at any step leaves the online project as it was and says so.
    fn stop_sharing(&mut self, cx: &mut Context<Self>) {
        let Stage::Online { id, .. } = &self.stage else { return };
        if self.stopping() { return; }
        let said = Arc::new(Mutex::new("Stopping…".to_string()));
        let (delete_now, allow_missing) = (self.stop.delete_now, self.stop.anyway);
        self.stop.going = Some(said.clone());
        self.stop.error = None;
        let (project, name, user, dirs) = {
            let d = self.doc.read(cx);
            (id.clone(), d.name().to_string(), d.edit.ed.user.clone(), editor_core::trackcopy::audio_dirs(d.path()))
        };
        // The project's docs belong to this thread: the run asks for what it needs and gets it from here.
        let (link, mut asks) = stop_sharing::link();
        let doc = self.doc.downgrade();
        cx.spawn(async move |_, cx| {
            while let Some(ask) = asks.recv().await {
                if doc.update(cx, |d, cx| { stop_sharing::answer(ask, &mut d.edit); d.changed(cx); }).is_err() { break; }
            }
        }).detach();
        // The step in words, a few times a second while it runs.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            if !this.update(cx, |s, cx| { cx.notify(); s.stopping() }).unwrap_or(false) { break; }
        }).detach();
        let o = StopOpts { project: project.clone(), user, dirs, delete_now, allow_missing };
        self.run(cx, move |client, site| async move {
            let net = share::Net::of(&site, share::credentials(&client, &site));
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
            let done = stop_sharing::stop_sharing(&net, &o, &link, move |s| *said.lock().unwrap() = s).await;
            if let Ok(d) = &done { stop_sharing::note_in_app(&client, &o.project, &d.id, &name, at).await; }
            done
        }, move |this, got: Result<stop_sharing::Stopped, StopError>, cx| {
            this.stop.going = None;
            match got {
                Ok(done) => { this.stop = Stop::default(); cx.emit(ShareEvent::Stopped(done.line(delete_now))); }
                Err(e) => {
                    this.stop.anyway = matches!(e, StopError::Missing(_));
                    this.stop.error = Some(e.text());
                }
            }
        });
        cx.notify();
    }

    /// Put Online is still running (the sheet may close meanwhile: the shell keeps it until it ends).
    pub fn going(&self) -> bool { self.stopping() || matches!(&self.stage, Stage::Local(l) if l.going.is_some()) }

    pub(crate) fn invite(&mut self, cx: &mut Context<Self>) {
        let Stage::Online { id, .. } = &self.stage else { return };
        self.invited = false;
        let to = match share::invite_email(&self.typed) {
            Ok(to) => to,
            Err(e) => { let l = e.clone(); self.email.update(cx, |f, cx| f.set_error(Some(l), cx)); self.msg = Some(("invite", e, true)); return cx.notify(); }
        };
        let (id, role, sent) = (id.clone(), self.role.to_string(), to.clone());
        self.run(cx, move |client, site| async move {
            sync::Api::new(site.api.clone(), share::credentials(&client, &site)).invite(&id, &to, &role).await
        }, move |this, got, cx| match got {
            Ok(status) => {
                this.msg = Some(("invite", share::invited_line(&sent, &status), false));
                this.invited = true;
                this.typed.clear();
                this.email.update(cx, |f, cx| f.set_text("", cx));
                this.reload(false, cx);
            }
            Err(_) => this.msg = Some(("invite", "Couldn't save the change. Try again.".into(), true)),
        });
    }

    fn set_link(&mut self, mode: String, cx: &mut Context<Self>) {
        let Stage::Online { id, .. } = &self.stage else { return };
        if self.linking { return; }
        self.linking = true;
        let id = id.clone();
        self.run(cx, move |client, site| async move {
            sync::Api::new(site.api.clone(), share::credentials(&client, &site)).set_link_mode(&id, &mode).await
        }, |this, got, cx| match got {
            Ok(()) => { this.msg = None; this.reload(true, cx); }
            Err(_) => { this.linking = false; this.msg = Some(("link", "Couldn't save the change. Try again.".into(), true)); }
        });
    }

    /// The people and the link again, after a change that was saved.
    /// `link`: after a link change, whose wait ends with this refresh (an invite's refresh leaves it alone).
    fn reload(&mut self, link: bool, cx: &mut Context<Self>) {
        let Stage::Online { id, .. } = &self.stage else { return };
        let id = id.clone();
        self.run(cx, move |client, site| async move {
            sync::Api::new(site.api.clone(), share::credentials(&client, &site)).project(&id).await
        }, move |this, got, _| match { if link { this.linking = false; } (got, &mut this.stage) } {
            (Ok(new), Stage::Online { info, .. }) => *info = new,
            (Err(_), _) => this.msg = Some((this.msg.as_ref().map_or("invite", |m| m.0), "The change was saved, but the list couldn't refresh. Close and reopen Share to see it.".into(), true)),
            _ => {}
        });
    }

    fn copy(&mut self, key: &str, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(key.to_string());
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let _ = this.update(cx, |s, cx| { s.copied = None; cx.notify(); });
        }).detach();
    }
    fn copy_button(&self, key: &str, text: String, main: bool, cx: &mut Context<Self>) -> Push {
        let label = if self.copied.as_deref() == Some(key) { "Copied" } else { "Copy Link" };
        let k = key.to_string();
        Push::new(SharedString::from(format!("copy-{key}")), label).small().tone(if main { Tone::Main } else { Tone::Plain })
            .on_click(cx.listener(move |this, _, _, cx| this.copy(&k, text.clone(), cx)))
    }
    fn line_at(&self, at: &str) -> Option<gpui::Div> {
        self.msg.as_ref().filter(|m| m.0 == at && !m.1.is_empty()).map(|(_, text, err)| if *err { danger(text.clone()) } else { grey(text.clone()) })
    }

    fn signed_out(&self, waiting: bool, error: &Option<String>, cx: &mut Context<Self>) -> gpui::Div {
        div().flex().flex_col().gap(theme::sp(2.5))
            .child(grey(if waiting { "Finish signing in with Google in your browser, then come back to Togeda." } else { "Sign in with Google to share this project. Togeda opens your browser for it. Nothing goes online until you put the project online." }))
            .when_some(error.clone(), |d, e| d.child(danger(e)))
            .child(div().flex().items_center().gap(theme::sp(2.))
                .child(div().flex_1())
                .child(Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(ShareEvent::Close))))
                .child(Push::new("sign-in", if waiting { "Waiting for Your Browser…" } else { "Sign In with Google" }).tone(Tone::Main).disabled(waiting)
                    .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx)))))
    }

    fn local(&self, l: &Local, cx: &mut Context<Self>) -> gpui::Div {
        let clean = !l.history;
        let view = cx.entity().downgrade();
        let going = l.going.as_ref().map(|g| g.lock().unwrap().clone());
        let mut body = div().flex().flex_col().gap(theme::sp(2.5)).child(grey(l.blocked.unwrap_or(share::put_online_text(clean))));
        if let (None, Some(plan)) = (l.blocked, &l.plan) {
            if clean {
                body = body.child(div().text_size(px(theme::T_SM)).child(plan.sends_line(&l.keep)));
                if plan.sent_bytes(&l.keep) > 5_000_000_000 { body = body.child(grey(share::BIG_TEXT)); }
                if !plan.unused.is_empty() {
                    body = body.child(div().flex().items_center().gap(theme::sp(2.))
                        .child(div().flex_1().min_w_0().text_size(px(theme::T_SM)).child(plan.not_sent_line(&l.keep).unwrap_or_else(|| "Every file in Project Audio is sent.".into())))
                        .child(Push::new("choose", if l.choosing { "Done Choosing" } else { "Choose Files…" }).small().disabled(going.is_some())
                            .on_click(cx.listener(|this, _, _, cx| { if let Stage::Local(l) = &mut this.stage { l.choosing = !l.choosing; } cx.notify(); }))));
                }
                if l.choosing {
                    let mut list = div().id("share-files").flex().flex_col().gap(theme::sp(1.)).max_h(theme::sp(50.)).overflow_y_scroll()
                        .p(theme::sp(1.5)).rounded(px(theme::R2)).border_1().border_color(theme::c(theme::EDGE));
                    for (i, f) in plan.unused.iter().enumerate() {
                        let (hash, view) = (f.hash.clone(), view.clone());
                        list = list.child(Checkbox::new(("share-file", i), SharePlan::file_label(f), l.keep.contains(&f.hash)).on_toggle(move |on, _, cx| {
                            let hash = hash.clone();
                            view.update(cx, |s, cx| {
                                if let Stage::Local(l) = &mut s.stage { if on { if !l.keep.contains(&hash) { l.keep.push(hash) } } else { l.keep.retain(|h| h != &hash) } }
                                cx.notify();
                            }).ok();
                        }));
                    }
                    body = body.child(list);
                }
            }
            let missing = if clean { plan.missing().len() } else { plan.all().iter().filter(|f| f.path.is_none()).count() };
            if missing > 0 {
                body = body.child(grey(format!("{missing} audio file{} in the project's Audio Files and won't go up.", if missing == 1 { " isn't" } else { "s aren't" })));
            }
            let view = view.clone();
            body = body.child(Checkbox::new("share-history", plan.history_label(), l.history).on_toggle(move |on, _, cx| {
                view.update(cx, |s, cx| { if let Stage::Local(l) = &mut s.stage { if l.going.is_none() { l.history = on; } } cx.notify(); }).ok();
            }));
        } else if l.blocked.is_none() && l.error.is_none() {
            body = body.child(grey("Reading the project's audio…"));
        }
        body.when_some(l.error.clone(), |d, e| d.child(danger(e)))
            .when_some(going.clone(), |d, g| d.child(grey(format!("{g} It goes on if you close this."))))
            .child(div().flex().items_center().gap(theme::sp(2.))
                .child(div().flex_1())
                .child(Push::new("cancel", if l.blocked.is_some() { "Done" } else if going.is_some() { "Close" } else { "Cancel" }).on_click(cx.listener(|_, _, _, cx| cx.emit(ShareEvent::Close))))
                .when(l.blocked.is_none(), |d| d.child(Push::new("put-online", if going.is_some() { "Putting Online…" } else { "Put Online and Share" }).tone(Tone::Main)
                    .disabled(going.is_some() || l.plan.is_none()).on_click(cx.listener(|this, _, _, cx| this.put_online(cx))))))
    }

    fn online(&self, id: &str, info: &ProjectInfo, note: &Option<String>, cx: &mut Context<Self>) -> gpui::Div {
        let (owner, can_invite) = (info.role == "owner", matches!(info.role.as_str(), "owner" | "editor"));
        let address = share::invite_url(&self.site.web, id);
        let view = cx.entity().downgrade();
        // A clean copy went online: this window's project is the one from before sharing, kept on this Mac alone.
        let here = self.project(cx) != id;
        let mut body = div().flex().flex_col().gap(theme::sp(3.)).when_some(note.clone(), |d, n| d.child(grey(n)))
            .when(here, |d| d.child(grey("This window has the project from before sharing: its edits stay on this Mac. People you invite work in the online copy.")));
        if can_invite {
            let v = view.clone();
            let mut roles = Select::new("invite-role", self.role.clone()).width(120.0).on_change(move |r: &SharedString, _, cx: &mut App| {
                let r = r.clone();
                v.update(cx, |s, cx| { s.role = r; cx.notify(); }).ok();
            });
            for (id, label) in share::ROLES { roles = roles.option(id, label); }
            body = body.child(div().flex().flex_col().gap(theme::sp(1.5))
                .child(head("Invite to project"))
                .child(div().flex().items_center().gap(theme::sp(2.))
                    .child(div().flex_1().min_w_0().child(self.email.clone()))
                    .child(roles)
                    .child(Push::new("invite", "Invite").tone(Tone::Main).on_click(cx.listener(|this, _, _, cx| this.invite(cx)))))
                .children(self.line_at("invite"))
                .when(self.invited && self.msg.as_ref().is_some_and(|m| m.0 == "invite" && !m.2), |d| d.child(div().flex().items_center().gap(theme::sp(2.))
                    .child(linkbox(address.clone()))
                    .child(self.copy_button("invite", address.clone(), true, cx)))));
        }
        let mut people = div().flex().flex_col().gap(theme::sp(1.5)).child(head("People in this project"));
        for p in &info.people {
            let you = if info.me.as_deref() == Some(p.id.as_str()) { " (you)" } else { "" };
            people = people.child(div().flex().items_center().gap(theme::sp(2.))
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .child(div().child(format!("{}{you}", p.name)))
                    .when(!p.email.is_empty(), |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(p.email.clone()))))
                .child(grey(share::role_name(&p.role).to_string())));
        }
        for i in info.invites.iter().flatten() {
            people = people.child(div().flex().items_center().gap(theme::sp(2.))
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .child(div().child(i.email.clone()))
                    .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(format!("Invited · {} · joins when they sign in with this email", share::role_name(&i.role)))))
                .when(can_invite, |d| d.child(self.copy_button(&i.email, address.clone(), false, cx))));
        }
        body = body.child(people);
        if let Some(link) = &info.link {
            let v = view.clone();
            let mut modes = Select::new("link-mode", SharedString::from(link.mode.clone())).width(280.0).disabled(!owner).on_change(move |m: &SharedString, _, cx: &mut App| {
                let m = m.to_string();
                v.update(cx, |s, cx| s.set_link(m, cx)).ok();
            });
            for (id, label) in share::LINK_MODES { modes = modes.option(id, label); }
            let url = share::link_url(&self.site.web, id, &info.name, link).filter(|_| link.mode != "off");
            body = body.child(div().flex().flex_col().gap(theme::sp(1.5))
                .child(head("Project link"))
                .child(div().flex().child(modes))
                .when(link.mode == "edit", |d| d.child(danger("Anyone who gets this link can change the project.")))
                .when_some(url, |d, url| d
                    .child(linkbox(url.clone()))
                    .child(div().flex().items_center().gap(theme::sp(2.))
                        .child(div().flex_1().min_w_0().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(share::link_note(&link.mode)))
                        .child(self.copy_button("link", url, true, cx))))
                .children(self.line_at("link")));
        }
        if self.stop.confirming { body = body.child(self.confirm_stop(cx)); }
        let can_stop = owner && !here && !self.stop.confirming;
        body.children(self.line_at("stop")).child(div().flex().items_center().gap(theme::sp(2.))
            .when(can_stop, |d| d.child(Push::new("stop-sharing", "Stop Sharing…").tone(Tone::Danger).on_click(cx.listener(|this, _, _, cx| this.ask_stop(cx)))))
            .child(div().flex_1())
            .child(Push::new("done", if self.stopping() { "Close" } else { "Done" }).on_click(cx.listener(|_, _, _, cx| cx.emit(ShareEvent::Close)))))
    }

    /// Stop Sharing's confirm: what happens, and what becomes of the online copy.
    fn confirm_stop(&self, cx: &mut Context<Self>) -> gpui::Div {
        let going = self.stop.going.as_ref().map(|g| g.lock().unwrap().clone());
        let view = cx.entity().downgrade();
        let pick = Select::new("stop-copy", SharedString::from(if self.stop.delete_now { "delete" } else { "trash" })).width(280.0).disabled(going.is_some())
            .option("trash", "Move the online copy to Trash").option("delete", "Delete the online copy now")
            .on_change(move |v: &SharedString, _, cx: &mut App| {
                let now = v.as_ref() == "delete";
                view.update(cx, |s, cx| { s.stop.delete_now = now; cx.notify(); }).ok();
            });
        div().flex().flex_col().gap(theme::sp(2.)).p(theme::sp(2.5)).rounded(px(theme::R2)).border_1().border_color(theme::c(theme::EDGE))
            .child(head("Stop sharing this project?"))
            .child(grey("Everyone else loses access and review links stop. Togeda first copies everything the project plays that isn't on this Mac, then the project is only here, with its history, comments and versions. Copies people already have stay theirs."))
            .child(pick)
            .when_some(self.stop.error.clone(), |d, e| d.child(danger(e)))
            .when_some(going.clone(), |d, g| d.child(grey(format!("{g} It goes on if you close this."))))
            .child(div().flex().items_center().gap(theme::sp(2.))
                .child(div().flex_1())
                .child(Push::new("stop-cancel", "Cancel").disabled(going.is_some()).on_click(cx.listener(|this, _, _, cx| { this.stop = Stop::default(); cx.notify(); })))
                .child(Push::new("stop-go", if going.is_some() { "Stopping…" } else if self.stop.anyway { "Stop Sharing Anyway" } else { "Stop Sharing" }).tone(Tone::Danger).disabled(going.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.stop_sharing(cx)))))
    }
}

impl Render for ShareSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = match &self.stage { Stage::Online { info, .. } => info.name.clone(), _ => self.doc.read(cx).name().to_string() };
        let cancel = |cx: &mut Context<Self>| div().flex().child(div().flex_1()).child(Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(ShareEvent::Close))));
        // The stage is read while the body is built with `cx`: take it out for that long.
        let stage = std::mem::replace(&mut self.stage, Stage::Loading);
        let body = match &stage {
            Stage::Loading => div().flex().flex_col().gap(theme::sp(2.5)).child(grey("Loading people and link…")).child(cancel(cx)),
            Stage::Problem(e) => div().flex().flex_col().gap(theme::sp(2.5)).child(grey(e.clone())).child(cancel(cx)),
            Stage::SignedOut { waiting, error } => self.signed_out(*waiting, error, cx),
            Stage::Local(l) => self.local(l, cx),
            Stage::Online { id, info, note } => self.online(id, info, note, cx),
        };
        self.stage = stage;
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &gpui::KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(ShareEvent::Close) }))
            .child(sheet::sheet(format!("Share “{name}”"), 480.0, body))
    }
}
