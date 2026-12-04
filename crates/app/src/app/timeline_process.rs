//! Render with Plug-in… (Edit menu and the clip and range menus; Pro Tools' AudioSuite; web process.ts, ui/ProcessView.tsx):
//! a plug-in rendered onto the selected clips' audio by the app, so everyone hears it without the plug-in. The panel
//! picks the plug-in, from the clip's own track (it renders with the settings it has there) or from the app's list (its
//! own defaults); the app renders the clip with handles from its file into Audio Files (`processRun`), then one Undo
//! step puts the new version in (editor_core::process). The Clip View's Version row asks for Edit Settings… (this panel
//! renders that version again with the settings picked here, then the versions after it as they were) and Delete
//! Version (the later versions render again without it). With copies of the clip, This Clip or All Copies picks which
//! clips move onto the new version. The picked plug-in also plays on a track only this window's engine hears
//! (editor_core::process::preview_song): Plug-in Window opens it there, so its settings are set before rendering and
//! Render reads them back; Preview loops the clip (or the time selection inside it) through it with the rest muted, as
//! Pro Tools' AudioSuite Preview: the playhead stays, Play, Space and Stop end it, a line moves over the clip.
//!
//! The Clip View's Clip FX column (web ui/ProcessView.tsx) is the same state seen from the clip: Choose Plug-in opens this
//! panel, whose pick closes it again; Plug-in Window, Preview, Render, Cancel and This Clip / All Copies act from the
//! column. The panel shows only while `shown`; its pick stays with the column until another is picked or it is canceled.
use crate::kit::ScrollBar;
use project::util::plural;
use super::timeline_float::small;
use super::Timeline;
use crate::kit::{theme, FieldEvent, ListRow, Push, TextField, Tone};
use editor_core::process::{self, Plug, Settings};
use gpui::{AnyElement, Context, Entity, Subscription, div, prelude::*, px};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

const PANEL_W: f32 = 380.0; // the Quantize panel's width
const PANEL_H: f32 = 420.0; // about its height, for keeping it in view
const LIST_H: f32 = 224.0; // eight list rows
/// The list shows at most this many of the app's plug-ins that match.
const LIB_MAX: usize = 40;

/// The open panel.
pub struct Process {
    query: Entity<TextField>,
    /// The picked choice's key ("ins:<slot key>" or "lib:<plug-in id>").
    picked: Option<String>,
    error: Option<String>,
    /// While the app renders: Cancel's flag.
    busy: Option<Arc<AtomicBool>>,
    /// Edit Settings…: the clip and the version (1-based) rendered again; None for a new render.
    edit: Option<(String, usize)>,
    /// This Clip (false) or All Copies (true) of a clip that has copies.
    all: bool,
    /// The plug-in's own window was opened: Render reads its settings back from the preview's copy.
    window: bool,
    /// Preview plays: the part it loops (beats).
    pub(super) preview: Option<(f64, f64)>,
    /// Preview ended outside the panel (Play): the copy is muted again on the next frame.
    pub(super) resync: bool,
    /// The floating panel shows (else only the Clip View's column shows this state).
    shown: bool,
    /// Opened by the column's Choose Plug-in: a pick closes the panel again.
    column: bool,
    _sub: Subscription,
}

/// One plug-in the panel offers.
struct Choice { key: String, title: String, sub: String, settings: Settings }

impl Timeline {
    /// Edit › Render with Plug-in…: opens the panel (again: closes it). One floating panel at a time.
    pub(super) fn process_clips(&mut self, cx: &mut Context<Self>) {
        if self.process_shown() { return self.process_close(cx); }
        // The column's pick is still there: the panel shows it again.
        if let Some(p) = self.process.as_mut().filter(|p| p.edit.is_none() && p.busy.is_none()) { p.shown = true; p.column = false; return cx.notify(); }
        self.process_open(None, cx);
    }
    /// Whether the floating panel shows.
    pub(in crate::app) fn process_shown(&self) -> bool { self.process.as_ref().is_some_and(|p| p.shown) }
    /// Another panel opens or Esc: the panel goes; a pick the column holds stays (Edit Settings' doesn't).
    pub(super) fn process_hide(&mut self, cx: &mut Context<Self>) {
        match self.process.as_mut() {
            Some(p) if p.edit.is_none() && (p.picked.is_some() || p.busy.is_some()) => { p.shown = false; cx.notify(); }
            Some(_) => self.process_close(cx),
            None => {}
        }
    }
    /// Edit Settings… on a clip's version (the Clip View's Version row): the panel renders that version again.
    pub(crate) fn process_edit(&mut self, clip: &str, k: usize, cx: &mut Context<Self>) {
        if self.process.as_ref().is_some_and(|p| p.busy.is_some()) { return self.status("Wait for the render to finish."); }
        self.process_close(cx);
        self.process_open(Some((clip.to_string(), k)), cx);
    }
    fn process_open(&mut self, edit: Option<(String, usize)>, cx: &mut Context<Self>) {
        if edit.is_none() && let Err(e) = self.process_plan(cx) { *self.shared.status.lock().unwrap() = e; return; }
        if self.strip.is_some() { self.strip_close(cx); }
        if self.quant.is_some() { self.quant_close(cx); }
        let query = cx.new(|cx| TextField::new("Search plug-ins", cx));
        let sub = cx.subscribe(&query, |t: &mut Self, _, ev: &FieldEvent, cx| {
            if let (FieldEvent::Changed(_), Some(p)) = (ev, t.process.as_mut()) { p.error = None; cx.notify(); }
        });
        let picked = edit.as_ref().map(|_| "ver".to_string());
        self.process = Some(Process { query, picked, error: None, busy: None, edit, all: true, window: false, preview: None, resync: false, shown: true, column: false, _sub: sub });
        self.process_sync_preview(cx);
        cx.notify();
    }
    pub(super) fn process_close(&mut self, cx: &mut Context<Self>) {
        if let Some(b) = self.process.as_ref().and_then(|p| p.busy.as_ref()) { b.store(true, Ordering::Relaxed); }
        self.process_preview_off(cx);
        self.process = None;
        if let Some(d) = self.doc.clone() { d.update(cx, |d, cx| d.set_proc_preview(None, cx)); }
        cx.notify();
    }

    // ---------- the preview's copy, its window and Preview ----------

    /// The clip the panel renders: the plan's first, or the clip whose version is edited.
    fn process_clip(&self, cx: &gpui::App) -> Option<String> {
        match self.process.as_ref()?.edit.as_ref() {
            Some((clip, _)) => Some(clip.clone()),
            None => self.process_plan(cx).ok()?.clips.first().cloned(),
        }
    }
    /// The picked choice's settings as the panel lists them.
    fn process_picked(&self, cx: &gpui::App) -> Option<Settings> {
        let p = self.process.as_ref()?;
        let (query, key) = (p.query.read(cx).text().to_string(), p.picked.clone()?);
        let choices = match &p.edit {
            Some((clip, _)) => self.edit_choices(clip, &query, cx),
            None => self.process_choices(&self.process_plan(cx).ok()?, &query, cx),
        };
        choices.into_iter().find(|c| c.key == key).map(|c| c.settings)
    }
    /// The engine hears the picked plug-in on the clip's copy (muted until Preview plays).
    pub(super) fn process_sync_preview(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let on = self.process.as_ref().is_some_and(|p| p.preview.is_some());
        let want = match (self.process_clip(cx), self.process_picked(cx)) {
            (Some(clip), Some(settings)) => Some(process::Preview { clip, settings, on }),
            _ => None,
        };
        doc.update(cx, |d, cx| d.set_proc_preview(want, cx));
    }
    /// Another plug-in picked: the copy plays through it (its window was the old plug-in's).
    fn process_pick(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(p) = self.process.as_mut() else { return };
        if p.column { p.shown = false; }
        if p.picked.as_deref() == Some(key.as_str()) { return cx.notify(); }
        p.picked = Some(key);
        p.error = None;
        p.window = false;
        self.process_sync_preview(cx);
        cx.notify();
    }
    /// Plug-in Window: the picked plug-in's own window, on the preview's copy.
    fn process_window(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return self.process_fail(crate::panels::audio::needs_engine("The plug-in's window"), cx) };
        if self.doc.as_ref().is_none_or(|d| d.read(cx).proc_preview.is_none()) { return self.process_fail("Pick a plug-in first.", cx); }
        let _ = live.client.send(&applink::msg::ClientMsg::Editor { track: process::PREVIEW_TRACK.into(), key: process::PREVIEW_KEY.into(), close: false });
        if let Some(p) = self.process.as_mut() { p.window = true; p.error = None; }
        cx.notify();
    }
    /// Preview on or off.
    fn process_preview_toggle(&mut self, cx: &mut Context<Self>) {
        if self.process.as_ref().is_some_and(|p| p.preview.is_some()) { self.process_preview_off(cx); return; }
        let Some(live) = self.live() else { return self.process_fail(crate::panels::audio::needs_engine("Preview"), cx) };
        let Some(doc) = self.doc.clone() else { return };
        let Some(clip) = self.process_clip(cx) else { return };
        let song = doc.read(cx).song.clone();
        let range = self.range(cx);
        let Some((s, e)) = process::preview_part(&song, &clip, range.as_ref().map(|r| (r.s, r.e, r.tracks.as_slice()))) else { return };
        let (s, e) = (s / project::PPQ, e / project::PPQ);
        // It stops the song if it plays (AudioSuite Preview); the playhead stays where it was.
        if self.want_playing { self.toggle_play(); }
        if let Some(p) = self.process.as_mut() { p.preview = Some((s, e)); p.error = None; }
        self.process_sync_preview(cx);
        let _ = live.set_loop(crate::looping::Loop { on: true, s, e });
        if live.play_from(s).is_err() { self.process_fail("Preview didn't start.", cx); self.process_preview_off(cx); }
        cx.notify();
    }
    /// Preview ends (its toggle, Play, Space, Stop, Render or the panel closing): the loop is the person's again.
    /// True when one was playing.
    pub(super) fn process_preview_off(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.process.as_mut() else { return false };
        if p.preview.take().is_none() { return false; }
        if let Some(live) = self.live() {
            let _ = live.stop();
            let _ = live.set_loop(self.looped);
        }
        self.process_sync_preview(cx);
        cx.notify();
        true
    }
    /// Where Preview plays now, for the line over the clip: the clip's track row and the beat.
    pub(super) fn process_preview_at(&self, cx: &gpui::App) -> Option<(usize, f64)> {
        self.process.as_ref()?.preview?;
        let clip = self.process_clip(cx)?;
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let t = &song.clips.iter().find(|c| c.id == clip)?.span.t;
        let row = self.data.project.tracks.iter().position(|x| &x.id == t)?;
        let l = self.live()?;
        Some((row, l.beat_of_frame(l.heard_frame())))
    }
    /// The settings to render with: what the plug-in's own window was set to (read back from the copy), else the
    /// picked choice's.
    async fn tweaked(live: &Arc<editor_core::session::Live>, s: Settings, window: bool) -> Settings {
        if !window { return s; }
        match live.clone().read_state(process::PREVIEW_TRACK.into(), process::PREVIEW_KEY.into()).await {
            Ok((data, params)) => Settings { state: Some(data), params, ..s },
            Err(_) => s,
        }
    }

    /// What the Clip View's Clip FX column shows (panels/clip.rs).
    pub(crate) fn clip_fx_view(&self, cx: &gpui::App) -> crate::panels::clip::FxView {
        let live = self.live();
        let p = self.process.as_ref().filter(|p| p.edit.is_none());
        let picked = p.and_then(|_| self.process_picked(cx)).map(|s| s.plug.name);
        let copy = self.doc.as_ref().is_some_and(|d| d.read(cx).proc_preview.is_some());
        let copies = self.fx_copies(cx);
        let busy = p.is_some_and(|p| p.busy.is_some());
        crate::panels::clip::FxView {
            app: live.is_some(),
            ready: picked.is_some() && live.is_some() && !busy,
            picked,
            busy,
            error: p.and_then(|p| p.error.clone()),
            window: copy && live.is_some() && !busy,
            previewing: p.is_some_and(|p| p.preview.is_some()),
            copies,
            all: p.is_none_or(|p| p.all),
        }
    }
    /// The column's buttons.
    pub(crate) fn clip_fx(&mut self, act: crate::panels::clip::FxAct, cx: &mut Context<Self>) {
        use crate::panels::clip::FxAct;
        match act {
            FxAct::Choose => {
                if self.process.as_ref().is_some_and(|p| p.edit.is_some()) { self.process_close(cx); }
                if self.process.is_none() { self.process_open(None, cx); }
                if let Some(p) = self.process.as_mut() { p.shown = true; p.column = true; }
            }
            FxAct::Window => self.process_window(cx),
            FxAct::Preview => self.process_preview_toggle(cx),
            FxAct::Render => if self.process.as_ref().is_some_and(|p| p.picked.is_some() && p.busy.is_none()) { self.process_render(cx) },
            FxAct::Cancel => if let Some(b) = self.process.as_ref().and_then(|p| p.busy.as_ref()) { b.store(true, Ordering::Relaxed) },
            FxAct::All(on) => {
                if let Some(p) = self.process.as_mut() { p.all = on; }
                self.process_sync_preview(cx);
            }
        }
        cx.notify();
    }

    /// What would be rendered: the selected clips, else the audio under the selected time (only the first with This Clip).
    /// How many clips a render of the selection reaches with All Copies, worked out once for each project version,
    /// selection and selected time (it walks every clip, and the Clip View asks on every redraw and playing frame).
    fn fx_copies(&self, cx: &gpui::App) -> usize {
        use std::hash::{Hash, Hasher};
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (std::rc::Rc::as_ptr(&doc.read(cx).song) as usize, doc.read(cx).song.clips.len()).hash(&mut h);
        self.sel.ids().hash(&mut h);
        if let Some(r) = self.range(cx) { r.s.to_bits().hash(&mut h); r.e.to_bits().hash(&mut h); r.tracks.hash(&mut h); }
        self.process.as_ref().is_none_or(|p| p.all).hash(&mut h);
        self.live().map(|l| l.frames.lock().unwrap().len()).hash(&mut h);
        let key = h.finish();
        if let (Some((k, n)), _) = *self.fx_copies.borrow() && k == key { return n; }
        let n = match self.process_plan(cx) { Ok(j) => j.clips.first().map_or(0, |c| process::copies(&doc.read(cx).song, c)), _ => 0 };
        { let mut f = self.fx_copies.borrow_mut(); f.0 = Some((key, n)); f.1 += 1; }
        n
    }
    fn process_plan(&self, cx: &gpui::App) -> Result<process::Job, String> {
        let song = self.doc.as_ref().ok_or("Open a project first.")?.read(cx).song.clone();
        let range = self.range(cx);
        let range = range.as_ref().filter(|r| r.e > r.s).map(|r| (r.s, r.e, r.tracks.as_slice()));
        let all = self.process.as_ref().is_none_or(|p| p.all);
        process::plan_for(&song, self.sel.ids(), range, &|h| self.file_frames(h), all)
    }
    /// A file's length in the clips' frames (48 kHz), when the app said it.
    fn file_frames(&self, h: &str) -> Option<f64> {
        let l = self.live()?;
        let rate = l.rate as f64;
        l.frames.lock().unwrap().get(h).map(|x| x * 48000.0 / rate)
    }
    /// Edit Settings or Delete Version: the versions to render again (`first`: the new settings of version `k`).
    fn process_redo_plan(&self, clip: &str, k: usize, first: Option<Settings>, cx: &gpui::App) -> Result<process::Redo, String> {
        let doc = self.doc.as_ref().ok_or("Open a project first.")?.read(cx);
        process::redo_plan(&doc.song, clip, k, first, &doc.user, now_ms(), &|h| self.file_frames(h))
    }

    /// The plug-ins the panel lists: the clip's track's own inserts, then the app's, as the search matches.
    fn process_choices(&self, job: &process::Job, query: &str, cx: &gpui::App) -> Vec<Choice> {
        let q = query.trim().to_lowercase();
        let Some(song) = self.doc.as_ref().map(|d| d.read(cx).song.clone()) else { return vec![] };
        let live = self.live();
        let mut out = vec![];
        if let Some(t) = song.tracks.iter().find(|t| t.id == job.track) {
            for s in t.fx.iter().filter(|s| !s.inst && !s.kit && !s.plugin.starts_with("Hardware:")) {
                let name = if s.name.is_empty() { s.plugin.clone() } else { s.name.clone() };
                if !q.is_empty() && !format!("{name} {}", s.vendor).to_lowercase().contains(&q) { continue; }
                let state = live.as_ref().map_or_else(|| s.state.clone(), |l| l.slot_state(s));
                out.push(Choice { key: format!("ins:{}", s.key), title: name.clone(), sub: format!("On {} · its settings", t.name),
                    settings: Settings { plug: Plug { id: s.plugin.clone(), name, vendor: s.vendor.clone(), format: s.format.clone() }, state, params: s.params.clone() } });
            }
        }
        if let Some(l) = &live {
            let list = l.plugins.lock().unwrap().list.clone();
            for p in crate::panels::devices::offered(&list, &q, false).into_iter().filter(|p| !p.id.starts_with("Hardware:")).take(LIB_MAX) {
                out.push(Choice { key: format!("lib:{}", p.id), title: p.name.clone(), sub: format!("{} · {} · {}", p.vendor, p.category, p.format.to_uppercase()),
                    settings: Settings { plug: Plug { id: p.id.clone(), name: p.name.clone(), vendor: p.vendor.clone(), format: p.format.clone() }, state: None, params: Default::default() } });
            }
        }
        out
    }

    fn process_fail(&mut self, m: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(p) = self.process.as_mut() { p.error = Some(m.into()); }
        cx.notify();
    }

    /// Render: the app renders the clip through the picked plug-in, then the new version goes in as one Undo step.
    fn process_render(&mut self, cx: &mut Context<Self>) {
        if let Some((clip, k)) = self.process.as_ref().and_then(|p| p.edit.clone()) { return self.process_change(&clip, k, cx); }
        let hashes = self.process_plan(cx).ok().map(|j| editor_core::quick::process_hashes(&j)).unwrap_or_default();
        self.originals_of("Render with Plug-in", "Render", hashes, cx, |t, cx| t.process_render_run(cx));
    }
    fn process_render_run(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let job = match self.process_plan(cx) { Ok(j) => j, Err(e) => return self.process_fail(e, cx) };
        let Some(live) = self.live() else { return self.process_fail(crate::panels::audio::needs_engine("Render with Plug-in"), cx) };
        let Some(p) = self.process.as_ref() else { return };
        let (query, key) = (p.query.read(cx).text().to_string(), p.picked.clone());
        let Some(choice) = self.process_choices(&job, &query, cx).into_iter().find(|c| Some(&c.key) == key.as_ref()) else {
            return self.process_fail("Pick a plug-in to render with.", cx);
        };
        let s = choice.settings;
        if let Some(e) = process::settings_problem(&s) { return self.process_fail(e, cx); }
        let window = p.window;
        self.process_preview_off(cx);
        let song = doc.read(cx).song.clone();
        let file = process::file_name(&job, &s.plug);
        let cancel = Arc::new(AtomicBool::new(false));
        let all = self.process.as_ref().is_none_or(|p| p.all);
        if let Some(p) = self.process.as_mut() { p.busy = Some(cancel.clone()); p.error = None; }
        let shared = self.shared.clone();
        let say = move |m: String| *shared.status.lock().unwrap() = m;
        let sh2 = self.shared.clone();
        let what = format!("{} with {}", job.name, s.plug.name);
        say(format!("Rendering {what}…"));
        let (peaks, song_rate) = (self.data.peaks.clone(), if song.rate > 0.0 { song.rate } else { 48000.0 });
        cx.notify();
        let running = self.shared.job("Render with Plug-in");
        cx.spawn(async move |this, cx| {
            let _running = running;
            let s = Self::tweaked(&live, s, window).await;
            let print = match live.load_print_plugin(&s.plug.name, &s.plug.id, s.state.clone(), s.params.clone()) {
                Ok(id) => id,
                Err(e) => { let _ = this.update(cx, |t, cx| { t.process_idle(cx); t.process_fail(e, cx) }); return; }
            };
            let body = serde_json::json!({
                "project": live.project, "chain": print, "hash": job.src.hash, "ch": job.src.ch.unwrap_or(-1), "from": job.src.from, "to": job.src.to,
                "tail": job.tail, "name": format!("{file}.wav"), "description": file, "stampAt": job.stamp,
                "bpm": song.bpm, "num": song.sig.0, "den": song.sig.1,
            });
            let ready = wait_ready(&live, &print, cx).await;
            let done = match ready {
                Err(e) => Err(e),
                Ok(()) => {
                    let (l2, c2, sh3, w) = (live.clone(), cancel.clone(), sh2.clone(), what.clone());
                    let r = live.handle.spawn(async move {
                        l2.process(body, move |p| *sh3.status.lock().unwrap() = format!("Rendering {w}: {:.0}%", p * 100.0), c2).await
                    }).await.unwrap_or_else(|e| Err(format!("Render with Plug-in stopped: {e}")));
                    r.map_err(|e| e.replace("Togeda couldn't export:", "Togeda couldn't render it:"))
                }
            };
            live.unload_print(&print);
            let mut stopped = |m: String| { let _ = this.update(cx, |t, cx| { t.process_idle(cx); *t.shared.status.lock().unwrap() = m; cx.notify(); }); };
            let done = match done {
                Ok(d) => d,
                Err(e) if e.starts_with("cancel") => return stopped("Render with Plug-in canceled. Nothing changed.".into()),
                Err(e) => return stopped(format!("Render with Plug-in didn't finish: {e}")),
            };
            let Some(f) = done.files.iter().find(|f| f.hash.is_some()) else {
                return stopped("The rendered file isn't in the project's folder yet. Try again in a moment.".into());
            };
            let hash = f.hash.clone().unwrap();
            live.frames.lock().unwrap().insert(hash.clone(), done.frames * live.rate as f64 / 48000.0);
            if let Some(pk) = f.peaks.as_deref().and_then(project::peaks_from) { peaks.lock().unwrap().insert(hash.clone(), pk); }
            let made = process::Made { hash, frames: (done.frames * song_rate / 48000.0).round() };
            let _ = this.update(cx, |t, cx| {
                t.process_idle(cx);
                let now = doc.read(cx).song.clone();
                // Clips edited while it rendered would move onto audio they no longer match (process.ts apply).
                let rate = live.rate as f64;
                let same = process::plan_for(&now, &job.clips, None, &|h| live.frames.lock().unwrap().get(h).map(|x| x * 48000.0 / rate), all)
                    .map(|j| process::Job { left_out: job.left_out, ..j }).ok().as_ref() == Some(&job);
                if !same { *t.shared.status.lock().unwrap() = format!("{} changed while it rendered. Render it again.", job.name); return; }
                let by = doc.read(cx).user.clone();
                let at = now_ms();
                doc.update(cx, |d, cx| { d.write("Render with Plug-in", cx, |e| process::place(e, &job, &s, &made, &by, at)); d.set_proc_preview(None, cx); });
                t.process = None;
                let left = match job.left_out { 0 => String::new(), n => format!(" ({n} selected clip{} with other audio left out: one recording at a time)", if n == 1 { "" } else { "s" }) };
                let n = job.clips.len();
                *t.shared.status.lock().unwrap() = format!("Rendered {}{} with {}{left}. Cmd+Z puts the clip back.", job.name, if n > 1 { format!(" and {} more of it", n - 1) } else { String::new() }, s.plug.name);
                cx.notify();
            });
        }).detach();
    }

    /// The choices of Edit Settings: the version's own plug-in with the settings it was rendered with, then the clip's
    /// track's inserts and the app's plug-ins, as for a new render.
    fn edit_choices(&self, clip: &str, query: &str, cx: &gpui::App) -> Vec<Choice> {
        let Some(song) = self.doc.as_ref().map(|d| d.read(cx).song.clone()) else { return vec![] };
        let Some(c) = song.clips.iter().find(|c| c.id == clip) else { return vec![] };
        let job = process::Job { clips: vec![c.id.clone()], name: c.name.clone(), track: c.span.t.clone(), ob: String::new(), ch: None, kept: vec![],
            src: process::Src { hash: String::new(), ch: None, from: 0.0, to: 0.0 }, at: 0.0, before_at: 0.0, tail: false, stamp: 0.0, left_out: 0 };
        let mut out = vec![];
        if let Some((_, k)) = self.process.as_ref().and_then(|p| p.edit.clone()) && let Ok(settings) = process::version_settings(c, k) {
            let q = query.trim().to_lowercase();
            if q.is_empty() || settings.plug.name.to_lowercase().contains(&q) {
                out.push(Choice { key: "ver".into(), title: settings.plug.name.clone(), sub: format!("Version {k}'s settings"), settings });
            }
        }
        out.extend(self.process_choices(&job, query, cx));
        out
    }

    /// Edit Settings' Render: version `k` with the picked settings, then the later versions as they were.
    fn process_change(&mut self, clip: &str, k: usize, cx: &mut Context<Self>) {
        let Some(p) = self.process.as_ref() else { return };
        let (query, key) = (p.query.read(cx).text().to_string(), p.picked.clone());
        let Some(choice) = self.edit_choices(clip, &query, cx).into_iter().find(|c| Some(&c.key) == key.as_ref()) else {
            return self.process_fail("Pick a plug-in to render with.", cx);
        };
        if let Some(e) = process::settings_problem(&choice.settings) { return self.process_fail(e, cx); }
        let window = p.window;
        self.process_preview_off(cx);
        let (live, clip) = (self.live(), clip.to_string());
        let s = choice.settings;
        cx.spawn(async move |this, cx| {
            let s = match &live { Some(l) => Self::tweaked(l, s, window).await, None => s };
            let _ = this.update(cx, |t, cx| match t.process_redo_plan(&clip, k, Some(s), cx) {
                Ok(r) => t.process_redo(r, cx),
                Err(e) => t.process_fail(e, cx),
            });
        }).detach();
    }
    /// Delete Version (the Clip View's Version row): version `k` goes and the later ones render again without it.
    pub(crate) fn process_delete(&mut self, clip: &str, k: usize, cx: &mut Context<Self>) {
        if self.process.as_ref().is_some_and(|p| p.busy.is_some()) { return self.status("Wait for the render to finish."); }
        match self.process_redo_plan(clip, k, None, cx) {
            Ok(r) => self.process_redo(r, cx),
            Err(e) => self.status(e),
        }
    }

    /// Renders a redo's versions one after another in the app, each from the one before, then puts them in as one
    /// Undo step. Nothing to render (the last version deleted): written at once.
    fn process_redo(&mut self, r: process::Redo, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if r.jobs.is_empty() {
            doc.update(cx, |d, cx| { d.write(r.step_name(), cx, |e| process::redo_place(e, &r, &[])); d.set_proc_preview(None, cx); });
            self.process = None;
            return self.status(format!("{}: {} plays its original again. Cmd+Z brings the version back.", r.step_name(), r.name));
        }
        let Some(live) = self.live() else {
            let m = "Rendering versions again needs the audio engine, which didn't start. Choose Try Native in the Audio menu to try again.";
            if self.process.is_some() { return self.process_fail(m, cx); }
            return self.status(m);
        };
        let cancel = Arc::new(AtomicBool::new(false));
        if let Some(p) = self.process.as_mut() { p.busy = Some(cancel.clone()); p.error = None; }
        let song = doc.read(cx).song.clone();
        let (peaks, song_rate) = (self.data.peaks.clone(), if song.rate > 0.0 { song.rate } else { 48000.0 });
        let shared = self.shared.clone();
        let n = r.jobs.len();
        *shared.status.lock().unwrap() = format!("Rendering {} again: {}…", r.name, plural(n, "version"));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut made: Vec<process::Made> = vec![];
            let mut fail = None;
            for (i, j) in r.jobs.iter().enumerate() {
                let s = &j.settings;
                let src = r.src_of(i, &made);
                let print = match live.load_print_plugin(&s.plug.name, &s.plug.id, s.state.clone(), s.params.clone()) { Ok(id) => id, Err(e) => { fail = Some(e); break } };
                let done = match wait_ready(&live, &print, cx).await {
                    Err(e) => Err(e),
                    Ok(()) => {
                        let job = process::Job { clips: vec![], name: r.name.clone(), track: String::new(), ob: r.ob.clone(), ch: None, kept: vec![], src: src.clone(),
                            at: r.at, before_at: 0.0, tail: false, stamp: r.stamp, left_out: 0 };
                        let file = process::file_name(&job, &s.plug);
                        let body = serde_json::json!({
                            "project": live.project, "chain": print, "hash": src.hash, "ch": src.ch.unwrap_or(-1), "from": src.from, "to": src.to,
                            "tail": r.at + (src.to - src.from) >= r.end, "name": format!("{file}.wav"), "description": file, "stampAt": r.stamp,
                            "bpm": song.bpm, "num": song.sig.0, "den": song.sig.1,
                        });
                        let (l2, c2, sh3, w) = (live.clone(), cancel.clone(), shared.clone(), format!("{} ({} of {n})", s.plug.name, i + 1));
                        live.handle.spawn(async move {
                            l2.process(body, move |p| *sh3.status.lock().unwrap() = format!("Rendering {w}: {:.0}%", p * 100.0), c2).await
                        }).await.unwrap_or_else(|e| Err(format!("Render with Plug-in stopped: {e}")))
                    }
                };
                live.unload_print(&print);
                let done = match done { Ok(d) => d, Err(e) => { fail = Some(e); break } };
                let Some(f) = done.files.iter().find(|f| f.hash.is_some()) else { fail = Some("A rendered file isn't in the project's folder yet. Try again in a moment.".into()); break };
                let hash = f.hash.clone().unwrap();
                live.frames.lock().unwrap().insert(hash.clone(), done.frames * live.rate as f64 / 48000.0);
                if let Some(pk) = f.peaks.as_deref().and_then(project::peaks_from) { peaks.lock().unwrap().insert(hash.clone(), pk); }
                made.push(process::Made { hash, frames: (done.frames * song_rate / 48000.0).round() });
            }
            let _ = this.update(cx, |t, cx| {
                t.process_idle(cx);
                if let Some(e) = fail {
                    let m = if e.starts_with("cancel") { format!("{} canceled. Nothing changed.", r.step_name()) } else { format!("{} didn't finish: {}", r.step_name(), e.replace("Togeda couldn't export:", "Togeda couldn't render it:")) };
                    return t.status(m);
                }
                // Clips edited meanwhile would move onto audio they no longer match.
                let now = doc.read(cx).song.clone();
                let same = r.clips.iter().all(|id| now.clips.iter().any(|c| &c.id == id && song.clips.iter().any(|o| o.id == c.id && o.pv == c.pv && o.span.o == c.span.o && o.span.n == c.span.n)));
                if !same { return t.status(format!("{} changed while it rendered. Try again.", r.name)); }
                doc.update(cx, |d, cx| { d.write(r.step_name(), cx, |e| process::redo_place(e, &r, &made)); d.set_proc_preview(None, cx); });
                t.process = None;
                t.status(format!("{}: {} rendered again. Cmd+Z undoes it.", r.step_name(), plural(n, "version")));
                cx.notify();
            });
        }).detach();
    }

    fn process_idle(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.process.as_mut() { p.busy = None; }
        cx.notify();
    }

    /// The panel (timeline_float.rs).
    pub(super) fn process_panel(&mut self, room: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.process_shown() { return None; }
        let plan = self.process_plan(cx);
        let p = self.process.as_ref()?;
        let (busy, picked, error, query) = (p.busy.is_some(), p.picked.clone(), p.error.clone(), p.query.clone());
        let (edit, all) = (p.edit.clone(), p.all);
        let q = query.read(cx).text().to_string();
        let live = self.live();
        let choices = match &edit {
            Some((clip, _)) => self.edit_choices(clip, &q, cx),
            None => plan.as_ref().ok().map(|j| self.process_choices(j, &q, cx)).unwrap_or_default(),
        };
        let song = self.doc.as_ref().map(|d| d.read(cx).song.clone());
        let what = match (&edit, &plan) {
            (Some((clip, k)), _) => {
                let c = song.as_ref().and_then(|s| s.clips.iter().find(|c| &c.id == clip).cloned());
                let later = c.as_ref().and_then(|c| process::versions(c)).map_or(0, |(n, _)| n.len() - 1 - k);
                format!("Renders version {k} of {} again with the plug-in picked here{}.", c.map_or_else(String::new, |c| c.name.clone()),
                    match later { 0 => String::new(), 1 => ", and the version after it as it was".into(), n => format!(", and the {n} versions after it as they were") })
            }
            (None, Ok(j)) if j.clips.len() > 1 => format!("{} and {} more of the same recording.", j.name, j.clips.len() - 1),
            (None, Ok(j)) => format!("{}.", j.name),
            (None, Err(e)) => e.clone(),
        };
        // This Clip or All Copies, when the first clip has copies playing the same audio.
        let n_copies = match (&song, &plan) { (Some(s), Ok(j)) if edit.is_none() => j.clips.first().map_or(0, |c| process::copies(s, c)), _ => 0 };
        let me = cx.entity().downgrade();
        let rows: Vec<AnyElement> = choices.iter().map(|c| {
            let (m, key) = (me.clone(), c.key.clone());
            ListRow::new(gpui::SharedString::from(format!("process-{}", c.key)), c.title.clone()).sub(c.sub.clone()).selected(picked.as_deref() == Some(c.key.as_str()))
                .on_click(move |_, _, cx| { let key = key.clone(); m.update(cx, |t, cx| t.process_pick(key, cx)).ok(); })
                .into_any_element()
        }).collect();
        let empty = if live.is_none() { "Plug-ins load once the audio engine starts." } else { "No plug-ins match." };
        let (m1, m2, m3, m4, m5) = (me.clone(), me.clone(), me.clone(), me.clone(), me);
        let previewing = p.preview.is_some();
        let tools = div().flex().gap(theme::sp(2.))
            .child(Push::new("process-window", "Plug-in Window").small().disabled(picked.is_none() || busy || live.is_none())
                .on_click(move |_, _, cx| { m4.update(cx, |t, cx| t.process_window(cx)).ok(); }))
            .child(Push::new("process-preview", "Preview").small().tone(if previewing { Tone::Lit } else { Tone::Plain }).disabled(picked.is_none() || busy || live.is_none())
                .on_click(move |_, _, cx| { m5.update(cx, |t, cx| t.process_preview_toggle(cx)).ok(); }));
        let ready = (edit.is_some() || plan.is_ok()) && picked.is_some() && !busy;
        let which = (n_copies > 1).then(|| crate::kit::Seg::new("process-which", if all { "all" } else { "one" }).small()
            .item("all", format!("All {n_copies} Copies")).item("one", "This Clip")
            .on_change(move |v, _, cx| { let on = v.as_ref() == "all"; m2.update(cx, |t, cx| if let Some(p) = t.process.as_mut() { p.all = on; cx.notify(); }).ok(); }));
        let body = div().flex().flex_col().gap(theme::sp(2.))
            .child(small(what, theme::FG_2))
            .child(query)
            .child(div().id("process-list").h(px(LIST_H)).overflow_y_scroll().flex().flex_col().gap(px(theme::LINE_W))
                .when(rows.is_empty(), |d| d.child(small(empty, theme::FG_3)))
                .children(rows).scroll_bar("process-list"))
            .child(tools)
            .child(small("A plug-in from the clip's track starts with the settings it has there, the others with their own defaults; Plug-in Window sets it before rendering, Preview loops the clip through it for you only. The clip keeps its original and every version.", theme::FG_2))
            .children(which)
            .when_some(error, |d, e| d.child(div().text_color(theme::c(theme::DANGER)).child(e)))
            .child(div().flex().justify_end().gap(theme::sp(2.))
                .child(Push::new("process-cancel", if busy { "Cancel Render" } else { "Cancel" }).on_click(move |_, _, cx| { m1.update(cx, |t, cx| t.process_close(cx)).ok(); }))
                .child(Push::new("process-ok", if busy { "Rendering…" } else { "Render" }).tone(Tone::Main).disabled(!ready)
                    .on_click(move |_, _, cx| { m3.update(cx, |t, cx| t.process_render(cx)).ok(); })));
        Some(self.float_panel("process-panel", if edit.is_some() { "Edit Settings" } else { "Render with Plug-in" }, (PANEL_W, PANEL_H), room, |t, cx| t.process_close(cx), body, cx))
    }
}

use project::util::now_ms;

/// Waits until the print copy's plug-in is ready (timeline_render.rs print_copy, for one plug-in).
async fn wait_ready(live: &Arc<editor_core::session::Live>, id: &str, cx: &mut gpui::AsyncApp) -> Result<(), String> {
    let since = std::time::Instant::now();
    loop {
        match live.print_ready(id) {
            Some(r) => return r,
            None if since.elapsed() > std::time::Duration::from_secs(120) => return Err("The plug-in took too long to load.".into()),
            None => cx.background_executor().timer(std::time::Duration::from_millis(50)).await,
        }
    }
}
