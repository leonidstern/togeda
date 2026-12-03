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
        let (project, known) = self.doc.as_ref().map_or((None, false), |d| { let d = d.read(cx); (d.online.quick_project(d.edit.project_id()), d.online.standing_online == Some(true)) });
        let live = self.timeline.read(cx).live();
        let (Some(project), Some(live)) = (project, live) else { return go(self, vec![], window, cx) };
        if hashes.is_empty() { return go(self, vec![], window, cx); }
        let (site, h2, p2, all, checked) = (Site::from_env(), hashes.clone(), project.clone(), hashes.clone(), hashes.clone());
        // The sheet this came from (Export's); if it's gone or another one is up when the answer comes, the person canceled.
        let from = self.sheet.as_ref().map(|s| s.entity_id());
        let before = self.song_now(cx);
        cx.spawn_in(window, async move |this, cx| {
            let l = live.clone();
            // A check that can't be made (offline, signed out) on a project known to be online may hide quick copies:
            // ask about every file rather than printing them unannounced (the web reads a status it already holds). A
            // project not known to be online (made here, never shared, or never looked at) goes ahead: asking would
            // only wait for an answer that never comes ("Couldn't check the originals just now").
            let left = live.handle.spawn(async move { quick::still_quick(&l.client, &site, &p2, &h2).await }).await.ok().and_then(|r| r.ok())
                .unwrap_or(if known { all } else { vec![] });
            let _ = this.update_in(cx, |this, window, cx| {
                if this.sheet.as_ref().map(|s| s.entity_id()) != from { return; }
                // Audio added while the check ran was never asked about: check again with it.
                let new = this.new_audio_since(before.as_deref(), &checked, cx);
                if !new.is_empty() { return this.originals_first(what, verb, checked.into_iter().chain(new).collect(), window, cx, go); }
                if left.is_empty() { return go(this, vec![], window, cx); }
                this.ask_quick(what, verb, project, left, window, cx, go);
            });
        }).detach();
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::app) fn ask_quick(&mut self, what: &'static str, verb: &'static str, project: String, left: Vec<String>, window: &mut Window, cx: &mut Context<Self>, go: Go) {
        let tl = self.timeline.clone();
        let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
        let song = self.song_now(cx);
        let asked = left.clone();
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
            let Some(go) = go.borrow_mut().take() else { return };
            // Audio added while the sheet was up: ask about it too before running.
            let new = this.new_audio_since(song.as_deref(), &asked, cx);
            if !new.is_empty() {
                return this.originals_first(what, verb, new, window, cx, Box::new(move |this, mut more, window, cx| { more.extend(names); go(this, more, window, cx) }));
            }
            go(this, names, window, cx);
        }).detach();
        window.focus(&v.read(cx).focus_handle().clone(), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }

    fn song_now(&self, cx: &App) -> Option<Rc<project::Song>> { self.doc.as_ref().map(|d| d.read(cx).song.clone()) }

    /// Files the project plays now that it didn't play in `before` and that aren't in `asked`.
    fn new_audio_since(&self, before: Option<&project::Song>, asked: &[String], cx: &App) -> Vec<String> {
        let (Some(before), Some(now)) = (before, self.song_now(cx)) else { return vec![] };
        let was = quick::used_hashes(before, None);
        quick::used_hashes(&now, None).into_iter().filter(|h| !was.contains(h) && !asked.contains(h)).collect()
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
