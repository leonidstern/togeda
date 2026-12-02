//! Render with Plug-in… (Edit menu and the clip and range menus; Pro Tools' AudioSuite; web process.ts, ui/ProcessView.tsx):
//! a plug-in rendered onto the selected clips' audio by the app, so everyone hears it without the plug-in. The panel
//! picks the plug-in, from the clip's own track (it renders with the settings it has there) or from the app's list (its
//! own defaults); the app renders the clip with handles from its file into Audio Files (`processRun`), then one Undo
//! step puts the new version in (editor_core::process). Plug-in settings can't be set in a window here yet: Preview and
//! Edit Settings are the web's and not built.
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
    _sub: Subscription,
}

/// One plug-in the panel offers.
struct Choice { key: String, title: String, sub: String, settings: Settings }

impl Timeline {
    /// Edit › Render with Plug-in…: opens the panel (again: closes it). One floating panel at a time.
    pub(super) fn process_clips(&mut self, cx: &mut Context<Self>) {
        if self.process.is_some() { return self.process_close(cx); }
        if let Err(e) = self.process_plan(cx) { *self.shared.status.lock().unwrap() = e; return; }
        if self.strip.is_some() { self.strip_close(cx); }
        if self.quant.is_some() { self.quant_close(cx); }
        let query = cx.new(|cx| TextField::new("Search plug-ins", cx));
        let sub = cx.subscribe(&query, |t: &mut Self, _, ev: &FieldEvent, cx| {
            if let (FieldEvent::Changed(_), Some(p)) = (ev, t.process.as_mut()) { p.error = None; cx.notify(); }
        });
        self.process = Some(Process { query, picked: None, error: None, busy: None, _sub: sub });
        cx.notify();
    }
    pub(super) fn process_close(&mut self, cx: &mut Context<Self>) {
        if let Some(b) = self.process.as_ref().and_then(|p| p.busy.as_ref()) { b.store(true, Ordering::Relaxed); }
        self.process = None;
        cx.notify();
    }

    /// What would be rendered: the selected clips, else the audio under the selected time.
    fn process_plan(&self, cx: &gpui::App) -> Result<process::Job, String> {
        let song = self.doc.as_ref().ok_or("Open a project first.")?.read(cx).song.clone();
        let range = self.range(cx);
        let range = range.as_ref().filter(|r| r.e > r.s).map(|r| (r.s, r.e, r.tracks.as_slice()));
        let live = self.live();
        let rate = live.as_ref().map_or(48000.0, |l| l.rate as f64);
        process::plan(&song, self.sel.ids(), range, &|h| live.as_ref().and_then(|l| l.frames.lock().unwrap().get(h).map(|x| x * 48000.0 / rate)))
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
        let hashes = self.process_plan(cx).ok().map(|j| editor_core::quick::process_hashes(&j)).unwrap_or_default();
        self.originals_of("Render with Plug-in", "Render", hashes, cx, |t, cx| t.process_render_run(cx));
    }
    fn process_render_run(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let job = match self.process_plan(cx) { Ok(j) => j, Err(e) => return self.process_fail(e, cx) };
        let Some(live) = self.live() else { return self.process_fail("Render with Plug-in needs the Togeda app: it runs the plug-in.", cx) };
        let Some(p) = self.process.as_ref() else { return };
        let (query, key) = (p.query.read(cx).text().to_string(), p.picked.clone());
        let Some(choice) = self.process_choices(&job, &query, cx).into_iter().find(|c| Some(&c.key) == key.as_ref()) else {
            return self.process_fail("Pick a plug-in to render with.", cx);
        };
        let s = choice.settings;
        if let Some(e) = process::settings_problem(&s) { return self.process_fail(e, cx); }
        let song = doc.read(cx).song.clone();
        let print = match live.load_print_plugin(&s.plug.name, &s.plug.id, s.state.clone(), s.params.clone()) { Ok(id) => id, Err(e) => return self.process_fail(e, cx) };
        let file = process::file_name(&job, &s.plug);
        let body = serde_json::json!({
            "project": live.project, "chain": print, "hash": job.src.hash, "ch": job.src.ch.unwrap_or(-1), "from": job.src.from, "to": job.src.to,
            "tail": job.tail, "name": format!("{file}.wav"), "description": file, "stampAt": job.stamp,
            "bpm": song.bpm, "num": song.sig.0, "den": song.sig.1,
        });
        let cancel = Arc::new(AtomicBool::new(false));
        if let Some(p) = self.process.as_mut() { p.busy = Some(cancel.clone()); p.error = None; }
        let shared = self.shared.clone();
        let say = move |m: String| *shared.status.lock().unwrap() = m;
        let sh2 = self.shared.clone();
        let what = format!("{} with {}", job.name, s.plug.name);
        say(format!("Rendering {what}…"));
        let (peaks, song_rate) = (self.data.peaks.clone(), if song.rate > 0.0 { song.rate } else { 48000.0 });
        cx.notify();
        cx.spawn(async move |this, cx| {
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
                let same = process::plan(&now, &job.clips, None, &|h| live.frames.lock().unwrap().get(h).map(|x| x * 48000.0 / rate))
                    .map(|j| process::Job { left_out: job.left_out, ..j }).ok().as_ref() == Some(&job);
                if !same { *t.shared.status.lock().unwrap() = format!("{} changed while it rendered. Render it again.", job.name); return; }
                let by = doc.read(cx).user.clone();
                let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
                doc.update(cx, |d, cx| d.write("Render with Plug-in", cx, |e| process::place(e, &job, &s, &made, &by, at)));
                t.process = None;
                let left = match job.left_out { 0 => String::new(), n => format!(" ({n} selected clip{} with other audio left out: one recording at a time)", if n == 1 { "" } else { "s" }) };
                let n = job.clips.len();
                *t.shared.status.lock().unwrap() = format!("Rendered {}{} with {}{left}. Cmd+Z puts the clip back.", job.name, if n > 1 { format!(" and {} more of it", n - 1) } else { String::new() }, s.plug.name);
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
        self.process.as_ref()?;
        let plan = self.process_plan(cx);
        let p = self.process.as_ref()?;
        let (busy, picked, error, query) = (p.busy.is_some(), p.picked.clone(), p.error.clone(), p.query.clone());
        let q = query.read(cx).text().to_string();
        let live = self.live();
        let choices = plan.as_ref().ok().map(|j| self.process_choices(j, &q, cx)).unwrap_or_default();
        let what = match &plan {
            Ok(j) if j.clips.len() > 1 => format!("{} and {} more of the same recording.", j.name, j.clips.len() - 1),
            Ok(j) => format!("{}.", j.name),
            Err(e) => e.clone(),
        };
        let me = cx.entity().downgrade();
        let rows: Vec<AnyElement> = choices.iter().map(|c| {
            let (m, key) = (me.clone(), c.key.clone());
            ListRow::new(gpui::SharedString::from(format!("process-{}", c.key)), c.title.clone()).sub(c.sub.clone()).selected(picked.as_deref() == Some(c.key.as_str()))
                .on_click(move |_, _, cx| { let key = key.clone(); m.update(cx, |t, cx| if let Some(p) = t.process.as_mut() { p.picked = Some(key); p.error = None; cx.notify(); }).ok(); })
                .into_any_element()
        }).collect();
        let empty = if live.is_none() { "Plug-ins come from the Togeda app, which isn't connected." } else { "No plug-ins match." };
        let (m1, m3) = (me.clone(), me);
        let ready = plan.is_ok() && picked.is_some() && !busy;
        let body = div().flex().flex_col().gap(theme::sp(2.))
            .child(small(what, theme::FG_2))
            .child(query)
            .child(div().id("process-list").h(px(LIST_H)).overflow_y_scroll().flex().flex_col().gap(px(theme::LINE_W))
                .when(rows.is_empty(), |d| d.child(small(empty, theme::FG_3)))
                .children(rows))
            .child(small("A plug-in from the clip's track renders with the settings it has there; the others start from their own defaults. The clip keeps its original and every version.", theme::FG_2))
            .when_some(error, |d, e| d.child(div().text_color(theme::c(theme::DANGER)).child(e)))
            .child(div().flex().justify_end().gap(theme::sp(2.))
                .child(Push::new("process-cancel", if busy { "Cancel Render" } else { "Cancel" }).on_click(move |_, _, cx| { m1.update(cx, |t, cx| t.process_close(cx)).ok(); }))
                .child(Push::new("process-ok", if busy { "Rendering…" } else { "Render" }).tone(Tone::Main).disabled(!ready)
                    .on_click(move |_, _, cx| { m3.update(cx, |t, cx| t.process_render(cx)).ok(); })));
        Some(self.float_panel("process-panel", "Render with Plug-in", (PANEL_W, PANEL_H), room, |t, cx| t.process_close(cx), body, cx))
    }
}

/// Waits until the print copy's plug-in is ready (timeline_render.rs print_copy, for one plug-in).
async fn wait_ready(live: &Arc<editor_core::session::Live>, id: &str, cx: &mut gpui::AsyncApp) -> Result<(), String> {
    let since = std::time::Instant::now();
    loop {
        match live.print_ready(id) {
            Some(r) => return r,
            None if since.elapsed() > std::time::Duration::from_secs(120) => return Err("The Togeda app took too long to load the plug-in.".into()),
            None => cx.background_executor().timer(std::time::Duration::from_millis(50)).await,
        }
    }
}
