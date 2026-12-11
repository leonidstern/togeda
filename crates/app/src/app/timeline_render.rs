//! Consolidate (Pro Tools' Option+Shift+3, Live's Cmd+J; web main.tsx consolidateSel, clipTools.ts consolidate): what
//! plays on each track in the selected time, else across the selected clips, becomes one new clip there. The app
//! renders it pre-fader without plug-ins into Audio Files (`exportRun` `to: "audio"`), then one Undo step puts the
//! new clips in (export_job::place_consolidated). Commit Track (web commit.ts) prints a track through a print copy
//! of its plug-ins the same way, into a new track under it (editor_core::commit).
use super::*;

/// Loads a print copy of `track`'s plug-ins in the app and waits until every plug-in is ready (client.ts loadPrint).
pub(super) async fn print_copy(live: &Arc<Live>, song: &project::Song, track: &str, cx: &mut gpui::AsyncApp) -> Result<String, String> {
    let id = live.load_print(song, track).await?;
    let since = std::time::Instant::now();
    loop {
        match live.print_ready(&id) {
            Some(Ok(())) => return Ok(id),
            Some(Err(e)) => { live.unload_print(&id); return Err(e); }
            None if since.elapsed() > std::time::Duration::from_secs(120) => { live.unload_print(&id); return Err("The plug-ins took too long to load.".into()); }
            None => cx.background_executor().timer(std::time::Duration::from_millis(50)).await,
        }
    }
}

impl Timeline {
    /// Runs `then` once no file of `only` (the tracks' files; None: the whole project) plays from a quick copy: the
    /// window checks and asks (When Ready / With Quick Copies, panels/quickwait.rs). A project only here, or alone
    /// without a window around it, has none to wait for.
    pub(crate) fn originals_first(&mut self, what: &'static str, verb: &'static str, only: Option<&[String]>, cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        let hashes = match self.doc.as_ref() {
            Some(d) if self.in_shell && d.read(cx).online.quick_project(d.read(cx).edit.project_id()).is_some() => editor_core::quick::used_hashes(&d.read(cx).song, only),
            _ => vec![],
        };
        self.originals_of(what, verb, hashes, cx, then)
    }
    /// The same for exactly these files (Render with Plug-in reads one source, muted clips or not).
    pub(crate) fn originals_of(&mut self, what: &'static str, verb: &'static str, hashes: Vec<String>, cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        let online = self.doc.as_ref().is_some_and(|d| self.in_shell && d.read(cx).online.quick_project(d.read(cx).edit.project_id()).is_some());
        if hashes.is_empty() || !online { return then(self, cx); }
        cx.emit(super::timeline::OriginalsAsk { what, verb, hashes, then: Rc::new(RefCell::new(Some(Box::new(then)))) });
    }

    pub(crate) fn consolidate(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        // The plan is made now and run as it is, whatever the selection becomes while the sheet waits.
        let (song, plan) = {
            let d = doc.read(cx);
            let range = d.range.as_ref().map(|r| (r.s, r.e, r.tracks.as_slice()));
            (d.song.clone(), crate::export_job::consolidate_plan(&d.song, range, d.selected_clips.ids()))
        };
        let plan = match plan { Ok(p) => p, Err(e) => { *self.shared.status.lock().unwrap() = e; return } };
        // Only MIDI tracks (#839): their clips join at once, as Live's Cmd+J does; nothing renders.
        if plan.tracks.is_empty() {
            let ids = doc.update(cx, |d, cx| d.write("Consolidate", cx, |e| crate::export_job::place_consolidated(e, &plan, &[], 0.0)));
            let n = ids.len();
            self.sel.replace(ids);
            self.share_sel(cx);
            *self.shared.status.lock().unwrap() = format!("Consolidated into {n} clip{}. Cmd+Z brings the clips back.", if n == 1 { "" } else { "s" });
            return cx.notify();
        }
        let tracks: Vec<String> = plan.tracks.iter().map(|t| t.id.clone()).collect();
        self.originals_first("Consolidate", "Consolidate", Some(&tracks), cx, move |t, cx| t.consolidate_run(song, plan, cx));
    }
    fn consolidate_run(&mut self, song: Rc<project::Song>, plan: editor_core::export::Consolidate, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let shared = self.shared.clone();
        let say = |m: String| *shared.status.lock().unwrap() = m;
        let Some(live) = self.live() else { return say(crate::panels::audio::needs_engine("Consolidate")) };
        let tl = song.timeline();
        let built = crate::session::build_snapshot(&song, &tl, live.rate, &live.frames.lock().unwrap());
        let ids = crate::session::snapshot_track_ids(&song, &tl);
        let files: Vec<(String, String)> = plan.tracks.iter().map(|t| (t.id.clone(), t.file.clone())).collect();
        let body = crate::export_job::audio_body(&song, &live.project, &built.bytes, &built.sources, &editor_core::session::renders_of(&built), &|id| ids.iter().position(|t| t == id), &files, plan.s, plan.e);
        let body = match body { Ok(b) => b, Err(e) => return say(e) };
        say("Consolidating…".into());
        cx.notify();
        let (peaks, song_rate) = (self.data.peaks.clone(), if song.rate > 0.0 { song.rate } else { 48000.0 });
        let stamp = crate::export_job::start_seconds(&song) + crate::export_job::frames_at(&song, plan.s).round() / 48000.0;
        let cancel = self.start_render();
        cx.spawn(async move |this, cx| {
            let (l2, sh) = (live.clone(), shared.clone());
            let progress = move |p: f64| *sh.status.lock().unwrap() = format!("Consolidating… {}% (Esc cancels)", (p * 100.0).round() as i64);
            let done = live.handle.spawn(async move { l2.export(body, progress, cancel).await }).await
                .unwrap_or_else(|e| Err(format!("Consolidate stopped: {e}")));
            let done = match done {
                Ok(d) => d,
                Err(e) if e.starts_with("cancel") => { *shared.status.lock().unwrap() = "Consolidate canceled. Nothing changed.".into(); return; }
                Err(e) => { *shared.status.lock().unwrap() = e; return; }
            };
            // The new files play and draw at once: their lengths to the snapshot, their waveforms to the lanes.
            let mut made = vec![];
            for f in &done.files {
                let Some(hash) = f.hash.clone() else { continue };
                live.frames.lock().unwrap().insert(hash.clone(), done.frames * live.rate as f64 / 48000.0);
                if let Some(pk) = f.peaks.as_deref().and_then(project::peaks_from) { peaks.lock().unwrap().insert(hash.clone(), pk); }
                made.push((f.key.clone(), hash, (done.frames * song_rate / 48000.0).round()));
            }
            let _ = this.update(cx, |this, cx| {
                if made.is_empty() && plan.midi.is_empty() { *shared.status.lock().unwrap() = "There's no audio in the selection to consolidate.".into(); return; }
                let ids = doc.update(cx, |d, cx| d.write("Consolidate", cx, |e| crate::export_job::place_consolidated(e, &plan, &made, stamp)));
                this.sel.replace(ids.clone());
                this.share_sel(cx);
                let n = ids.len();
                let left = match plan.left_out { 0 => String::new(), 1 => " (left out 1 track with takes)".into(), k => format!(" (left out {k} tracks with takes)") };
                *shared.status.lock().unwrap() = format!("Consolidated into {n} clip{}{left}. Cmd+Z brings the clips back.", if n == 1 { "" } else { "s" });
                cx.notify();
            });
        }).detach();
    }

    /// A Commit or Consolidate starts: its cancel flag, which Esc sets (`cancel_render`).
    fn start_render(&mut self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        let c = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.render_cancel = Some(c.clone());
        c
    }
    /// Esc while Commit Track or Consolidate renders: it stops, nothing changes. False when none runs.
    pub(super) fn cancel_render(&mut self) -> bool {
        let Some(c) = self.render_cancel.take() else { return false };
        // Only the job's own copy keeps it running: alone here, the job has ended (however it returned).
        if std::sync::Arc::strong_count(&c) < 2 { return false; }
        c.store(true, std::sync::atomic::Ordering::Relaxed);
        true
    }

    /// Commit Track on `ids` (the header's menu: the selected tracks when it was one of them): each printed by the app
    /// through a print copy of its plug-ins, then one Undo step puts the new tracks in.
    pub(crate) fn commit_tracks(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let only = ids.clone();
        self.originals_first("Commit Track", "Commit", Some(&only), cx, move |t, cx| t.commit_run(ids, cx));
    }
    fn commit_run(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let shared = self.shared.clone();
        let say = |m: String| *shared.status.lock().unwrap() = m;
        let song = doc.read(cx).song.clone();
        let jobs = match editor_core::commit::plan(&song, &ids) { Ok(j) => j, Err(e) => return say(e) };
        if !editor_core::hardware::split_gear(&song, jobs.iter().map(|j| j.id.clone()).collect()).0.is_empty() {
            return say(editor_core::hardware::GEAR_NOT_IN_APP.into());
        }
        let Some(live) = self.live() else { return say(crate::panels::audio::needs_engine("Commit Track")) };
        let tl = song.timeline();
        let built = crate::session::build_snapshot(&song, &tl, live.rate, &live.frames.lock().unwrap());
        let order = crate::session::snapshot_track_ids(&song, &tl);
        let song_rate = if song.rate > 0.0 { song.rate } else { 48000.0 };
        let peaks = self.data.peaks.clone();
        let job = shared.job("Commit Track");
        let cancel = self.start_render();
        cx.spawn(async move |this, cx| {
            let _job = job;
            let mut made = vec![];
            let n = jobs.len();
            for (k, j) in jobs.iter().enumerate() {
                let what = if n == 1 { format!("Committing {}…", j.name.trim_end_matches(" Committed")) } else { format!("Committing {} of {n} tracks…", k + 1) };
                *shared.status.lock().unwrap() = what.clone();
                let Some(index) = order.iter().position(|t| t == &j.id) else {
                    *shared.status.lock().unwrap() = "That track isn't in the project's sound yet. Try again in a moment.".into();
                    return;
                };
                let start = crate::export_job::frames_at(&song, j.s).round();
                let done = {
                    let print = match print_copy(&live, &song, &j.id, cx).await { Ok(id) => id, Err(e) => { *shared.status.lock().unwrap() = e; return; } };
                    let body = crate::export_job::sound_body(&song, &live.project, &built.bytes, &built.sources, &editor_core::session::renders_of(&built), &|id| order.iter().position(|t| t == id),
                        &[(j.id.clone(), format!("{}.wav", j.name))], j.s, j.e, &[(index as i64, print.clone())], editor_core::commit::TAIL);
                    let done = match body {
                        Err(e) => Err(e),
                        Ok(body) => {
                            let (l2, sh, w, c2) = (live.clone(), shared.clone(), what.clone(), cancel.clone());
                            let progress = move |p: f64| *sh.status.lock().unwrap() = format!("{w} {}% (Esc cancels)", (p * 100.0).round() as i64);
                            live.handle.spawn(async move { l2.export(body, progress, c2).await }).await
                                .unwrap_or_else(|e| Err(format!("Commit Track stopped: {e}")))
                        }
                    };
                    live.unload_print(&print);
                    done
                };
                let done = match done {
                    Ok(d) => d,
                    Err(e) if e.starts_with("cancel") => { *shared.status.lock().unwrap() = "Commit Track canceled. Nothing changed.".into(); return; }
                    Err(e) => { *shared.status.lock().unwrap() = e; return; }
                };
                let Some(f) = done.files.iter().find(|f| f.hash.is_some()) else {
                    *shared.status.lock().unwrap() = format!("{} isn't in the project's folder yet. Try again in a moment.", j.name);
                    return;
                };
                let hash = f.hash.clone().unwrap();
                live.frames.lock().unwrap().insert(hash.clone(), done.frames * live.rate as f64 / 48000.0);
                if let Some(pk) = f.peaks.as_deref().and_then(project::peaks_from) { peaks.lock().unwrap().insert(hash.clone(), pk); }
                made.push(editor_core::commit::Made { id: j.id.clone(), hash, frames: (done.frames * song_rate / 48000.0).round(),
                    stamp: crate::export_job::start_seconds(&song) + start / 48000.0 });
            }
            let _ = this.update(cx, |_, cx| {
                let step = if n > 1 { format!("Commit {n} Tracks") } else { "Commit Track".into() };
                let now = doc.read(cx).song.clone();
                // A track edited while it printed would commit what it no longer is (commit.ts signature).
                if let Some(j) = jobs.iter().find(|j| editor_core::commit::plan(&now, std::slice::from_ref(&j.id)).ok().as_deref() != Some(std::slice::from_ref(*j))) {
                    *shared.status.lock().unwrap() = format!("{} changed while it committed. Commit it again.", j.name.trim_end_matches(" Committed"));
                    return;
                }
                doc.update(cx, |d, cx| d.write(&step, cx, |e| editor_core::commit::place(e, &now, &jobs, &made)));
                *shared.status.lock().unwrap() = format!("{step}: the original stays muted with its plug-ins off. Cmd+Z takes it back.");
                cx.notify();
            });
        }).detach();
    }
}
