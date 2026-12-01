//! File › Share… (web ShareDialog.tsx, the People tab): signed out, Sign In with Google (the app opens the person's
//! browser, `editor_core::share::sign_in`); a project that's only on this computer, Put Online and Share (a clean
//! copy unless Include history is ticked, with what it sends and the Not sent list); an online project, Invite by
//! email, the people in it and the project link with Copy Link. The sentences and the work are
//! `editor_core::share`; this file is the sheet. Review (Send for Review), role changes, Remove, Make New Link, the
//! agent link and Stop Sharing are the web's still.
use crate::kit::{sheet, theme, Checkbox, FieldEvent, Push, Select, TextField, Tone};
use crate::panels::audio::LiveOf;
use crate::panels::Doc;
use editor_core::share::{self, Online, PutError, PutOpts, SharePlan, Site, Standing};
use editor_core::share_copy::{self, Placed};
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
        let email = cx.new(|cx| TextField::new("Email address", cx));
        let sub = cx.subscribe(&email, |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Changed(s) => this.typed = s.clone(),
                FieldEvent::Submit(_) => this.invite(cx),
                FieldEvent::Cancel => cx.emit(ShareEvent::Close),
            }
            cx.notify();
        });
        let mut s = ShareSheet { doc, live, site: Site::from_env(), stage: Stage::Loading, email, typed: String::new(), role: "editor".into(), msg: None, invited: false, copied: None, linking: false, focus: cx.focus_handle(), _sub: sub };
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
            Ok(Standing::Online { id, info }) => this.stage = Stage::Online { id, info, note },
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
            let o = PutOpts { project, name: d.name().to_string(), history, keep, versions: d.versions().cloned().collect(), new_id: share::new_id() };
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
        }, |this, got: Result<Online, PutError>, cx| match got {
            Ok(online) if online.copy.song.is_some() => this.move_to_copy(online, cx),
            Ok(online) => { crate::collab::recheck(cx); this.stage = Stage::Loading; this.load(Some(online.line()), cx); }
            Err(e) => if let Stage::Local(l) = &mut this.stage { l.going = None; l.error = Some(e.text()); },
        });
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

    /// Put Online is still running (the sheet may close meanwhile: the shell keeps it until it ends).
    pub fn going(&self) -> bool { matches!(&self.stage, Stage::Local(l) if l.going.is_some()) }

    pub(crate) fn invite(&mut self, cx: &mut Context<Self>) {
        let Stage::Online { id, .. } = &self.stage else { return };
        self.invited = false;
        let to = match share::invite_email(&self.typed) {
            Ok(to) => to,
            Err(e) => { self.msg = Some(("invite", e, true)); return cx.notify(); }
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
        body.child(div().flex().items_center().child(div().flex_1()).child(Push::new("done", "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(ShareEvent::Close)))))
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
