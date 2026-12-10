//! Reviewers' comments in the Chat (web collab.ts `loadReviews`, `reviewReply`; editor_core/reviewback.rs): the Chat reads
//! the project's reviews from the api when it opens and every 30 seconds while it is open, and the box answers a
//! reviewer's newest comment through the api. Both an online project (or the online copy it was shared as) and a
//! project that stays on this Mac (its review-only entry, under its own id) are read; signed out, offline or with no
//! review sent, the Chat stays as it was.
use super::audio::LiveOf;
use super::side::SidePanel;
use editor_core::reviewback;
use editor_core::share::{self, Site, Standing};
use gpui::{Context, SharedString};
use std::time::Duration;
use sync::api::{Api, TeamReview};

/// What the Chat keeps to talk to the api.
#[derive(Default)]
pub struct Back {
    pub live: Option<LiveOf>,
    /// The project the api knows the reviews under (found once).
    target: Option<String>,
    /// The document's project id `target` was found for (Stop Sharing gives the document a new one).
    target_of: Option<String>,
    busy: bool,
    /// An answer is on its way: the box sends no second one until it lands.
    sending: bool,
    /// An answer went out and the Chat said so (the line over the box), or why it didn't.
    pub note: Option<SharedString>,
}

impl SidePanel {
    /// The app, which holds the sign-in the api calls use; starts the 30 second look while the Chat is open.
    pub fn set_live(&mut self, live: LiveOf, cx: &mut Context<Self>) {
        self.back.live = Some(live);
        self.pull_reviews(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(reviewback::EVERY_MS)).await;
            if this.update(cx, |s, cx| if s.chat_open() { s.pull_reviews(cx) }).is_err() { break; }
        }).detach();
    }

    /// Reads the reviews now (no second look while one is out).
    pub(super) fn pull_reviews(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.back.live.as_ref().and_then(|l| l(cx)) else { return };
        if self.back.busy { return; }
        let project = match self.doc.read(cx).edit.project_id() { Some(p) if share::is_uuid(p) => p.to_string(), _ => return };
        // Another project now (Stop Sharing made a new one): find its target again and drop the old reviews.
        if self.back.target_of.as_deref() != Some(project.as_str()) {
            self.back.target = None;
            self.back.target_of = Some(project.clone());
            self.set_reviews(vec![], cx);
        }
        self.back.busy = true;
        let (client, site, known) = (live.client.clone(), Site::from_env(), self.back.target.clone());
        let job = live.handle.spawn(async move {
            let target = match known {
                Some(t) => t,
                None => match share::standing(&client, &site, &project).await {
                    Ok(Standing::Online { id, .. }) => id,
                    // Only on this Mac: a review sent from it lives under the project's own id.
                    Ok(Standing::Local { .. }) => project,
                    _ => return None,
                },
            };
            let api = Api::new(site.api.clone(), share::credentials(&client, &site));
            api.reviews(&target).await.ok().map(|r| (target, r))
        });
        cx.spawn(async move |this, cx| {
            let got = job.await.ok().flatten();
            let _ = this.update(cx, |s, cx| {
                s.back.busy = false;
                // A late answer for a project the document no longer is: left out.
                let same = s.doc.read(cx).edit.project_id() == s.back.target_of.as_deref();
                if let Some((target, reviews)) = got.filter(|_| same) { s.back.target = Some(target); s.set_reviews(reviews, cx); }
            });
        }).detach();
    }

    fn set_reviews(&mut self, reviews: Vec<TeamReview>, cx: &mut Context<Self>) {
        let doc = self.doc.clone();
        doc.update(cx, |d, cx| if d.review_data != reviews { d.review_data = reviews; cx.notify(); });
    }

    /// The box's words go to the reviewer whose comment is the newest message (the team's answer in their thread).
    pub(super) fn answer_review(&mut self, cx: &mut Context<Self>) {
        let body = self.field.read(cx).text().trim().to_string();
        let (Some(live), Some(target)) = (self.back.live.as_ref().and_then(|l| l(cx)), self.back.target.clone()) else { return };
        let Some((_, _, (review, comment))) = self.review_answering(cx) else { return };
        if body.is_empty() || self.back.sending { return; }
        if self.doc.read(cx).edit.project_id() != self.back.target_of.as_deref() { return; }
        self.back.sending = true;
        cx.notify();
        let (client, site, sent_body) = (live.client.clone(), Site::from_env(), body.clone());
        let job = live.handle.spawn(async move {
            Api::new(site.api.clone(), share::credentials(&client, &site)).reply_to_review(&target, &review, &comment, &body).await.map(|_| ()).map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let sent = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |s, cx| {
                s.back.sending = false;
                match sent {
                    Ok(()) => {
                        // Words typed while it was sending stay.
                        if s.field.read(cx).text().trim() == sent_body { s.field.update(cx, |f, cx| f.set_text("", cx)); }
                        s.back.note = None; s.pull_reviews(cx);
                    }
                    Err(_) => s.back.note = Some("Couldn't send the answer. Check your connection and try again.".into()),
                }
                cx.notify();
            });
        }).detach();
    }

    /// An answer is on its way (the box's Answer button waits).
    pub(super) fn review_sending(&self) -> bool { self.back.sending }

    /// The reviewer the box can answer now, as `reviewback::answering` says.
    pub(super) fn review_answering(&self, cx: &gpui::App) -> Option<(String, String, (String, String))> {
        let d = self.doc.read(cx);
        reviewback::answering(&d.threads_kept(), &d.user)
    }
}
