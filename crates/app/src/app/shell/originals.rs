//! Quick copies before work that prints them (web ui/QuickWait.tsx originalsFirst): Export, Commit Track, Render with
//! Plug-in and Consolidate ask the api which files still play from quick copies. None: the work runs. Some: the
//! sheet asks When Ready (wait for the originals) or With Quick Copies (run now; Session info.txt names them).
use super::*;
use crate::panels::quickwait::{QuickEvent, QuickWait};
use editor_core::quick::{self, Choice};
use editor_core::share::Site;

/// What runs once the files may be printed; it gets the names of the quick copies used (empty: originals).
pub(in crate::app) type Go = Box<dyn FnOnce(&mut Shell, Vec<String>, &mut Window, &mut Context<Shell>)>;

impl Shell {
    /// Checks `hashes` against the api, then runs `go`, after the person's pick when some are still quick copies.
    pub(in crate::app) fn originals_first(&mut self, what: &'static str, verb: &'static str, hashes: Vec<String>, window: &mut Window, cx: &mut Context<Self>, go: Go) {
        let project = self.doc.as_ref().and_then(|d| quick::online_id(d.read(cx).edit.project_id()));
        let live = self.timeline.read(cx).live();
        let (Some(project), Some(live)) = (project, live) else { return go(self, vec![], window, cx) };
        if hashes.is_empty() { return go(self, vec![], window, cx); }
        let (site, h2, p2, all) = (Site::from_env(), hashes.clone(), project.clone(), hashes.clone());
        // The sheet this came from (Export's); if it's gone or another one is up when the answer comes, the person canceled.
        let from = self.sheet.as_ref().map(|s| s.entity_id());
        cx.spawn_in(window, async move |this, cx| {
            let l = live.clone();
            // A check that can't be made (offline, signed out) on an online project may hide quick copies: ask about
            // every file rather than printing them unannounced (the web reads a status it already holds).
            let left = live.handle.spawn(async move { quick::still_quick(&l.client, &site, &p2, &h2).await }).await.ok().and_then(|r| r.ok()).unwrap_or(all);
            let _ = this.update_in(cx, |this, window, cx| {
                if this.sheet.as_ref().map(|s| s.entity_id()) != from { return; }
                if left.is_empty() { return go(this, vec![], window, cx); }
                this.ask_quick(what, verb, project, left, window, cx, go);
            });
        }).detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn ask_quick(&mut self, what: &'static str, verb: &'static str, project: String, left: Vec<String>, window: &mut Window, cx: &mut Context<Self>, go: Go) {
        let tl = self.timeline.clone();
        let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
        let song = self.doc.as_ref().map(|d| d.read(cx).song.clone());
        let v = cx.new(|cx| QuickWait::new(what, verb, project, left, live, cx));
        let go = RefCell::new(Some(go));
        cx.subscribe_in(&v, window, move |this, v, ev: &QuickEvent, window, cx| {
            let QuickEvent::Done(choice) = ev;
            let names: Vec<String> = match (choice, &song) {
                (Choice::WithQuick, Some(s)) => v.read(cx).hashes().iter().map(|h| quick::file_name(s, h)).collect(),
                _ => vec![],
            };
            this.close_sheet(window, cx);
            if *choice == Choice::Cancel { return; }
            if let Some(go) = go.borrow_mut().take() { go(this, names, window, cx); }
        }).detach();
        window.focus(&v.read(cx).focus_handle().clone(), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }

    /// A Timeline job's ask (Consolidate, Commit Track, Render with Plug-in): on the window's turn, check, then run it.
    pub(in crate::app) fn timeline_originals(&mut self, ask: &super::super::timeline::OriginalsAsk, cx: &mut Context<Self>) {
        let Some(wh) = self.win else { return };
        let (what, verb, hashes, then) = (ask.what, ask.verb, ask.hashes.clone(), ask.then.clone());
        cx.spawn(async move |this, cx| {
            let _ = wh.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.originals_first(what, verb, hashes, window, cx, Box::new(move |this, _, _, cx| {
                        if let Some(f) = then.borrow_mut().take() { this.timeline.update(cx, |t, cx| f(t, cx)); }
                    }));
                });
            });
        }).detach();
    }
}
