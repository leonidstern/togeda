//! Getting audio in (web main.tsx `importAt`, `dropItem`, the Cmd+V rule): File › Import Audio…, files dragged from the
//! Finder onto the arrangement, Cmd+V with files copied in the Finder, and a double-click on a file in Project Audio.
//! Each file is kept in the project's Audio Files and read by the app (WAV only without it), then goes in as one Undo
//! step: the first onto the track it was put on, every other file on a new track right under it
//! (editor_core::import::place_audio).
use super::*;
use crate::import as imp;
use editor_core::project_import as pi;
use project::PPQ;
use std::path::PathBuf;
use crate::panels::browser::FileFrom;

/// Where audio goes: the track it was put on (None: new tracks after `after`, else at the end) and the time.
#[derive(Clone, Debug, Default)]
pub struct Where { pub onto: Option<String>, pub after: Option<String>, pub tick: f64, pub paste: bool }

impl Timeline {
    /// The track under the pointer when it is over a track's row (not Main, not below the tracks).
    pub(super) fn track_under_pointer(&self) -> Option<String> {
        let (x, y) = self.pointer?;
        self.track_at_xy(x, y)
    }
    fn track_at_xy(&self, x: f32, y: f32) -> Option<String> {
        let _ = x;
        if y < self.view.top() || self.in_main(y) { return None; }
        let row = self.data.rows.track_at((y - self.view.top() + self.view.y_px).max(0.0))?;
        self.data.project.tracks.get(row).map(|t| t.id.clone())
    }
    /// The time a file put at canvas x goes at: the grid line under it; over the headers, where Paste would go.
    fn drop_tick(&self, x: f32, cx: &App) -> f64 {
        if x >= self.view.lanes_x() { self.snap_beat(self.beat_at(x), false) * PPQ } else { self.default_tick(cx) }
    }
    /// The insert line's time, else the playhead's.
    fn default_tick(&self, cx: &App) -> f64 {
        self.insert(cx).map(|i| i.tick).unwrap_or_else(|| (self.position() * PPQ).round())
    }

    /// Files dropped from the Finder on the arrangement at window position `at`: on a track's lane they go there at
    /// the grid line under the drop, below the tracks (or on Main) they make new tracks at the end.
    pub(in crate::app) fn drop_on_arrangement(&mut self, paths: Vec<PathBuf>, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let (ox, oy, _, _) = self.area.get();
        let (x, y) = (f32::from(at.x) - ox, f32::from(at.y) - oy);
        let (onto, tick) = (self.track_at_xy(x, y), self.drop_tick(x, cx));
        let Some(files) = self.import_others(paths, onto.clone(), tick, cx) else { return };
        if files.is_empty() { return self.status("Only audio, MIDI, AAF and DAWproject files go on the timeline."); }
        let after = if onto.is_none() { self.rows().last().cloned() } else { None };
        self.import_audio(files, Where { onto, after, tick, paste: false }, cx);
    }

    /// Cmd+V with files copied in the Finder (CLAUDE.md's Cmd+V rule): a selected time wins (its start, its first
    /// track); else the track under the pointer, else the insert line's track, else the selected track, at the insert
    /// line, else the playhead. MIDI, AAF and DAWproject files go in as a drop sends them; audio onto a protected
    /// track is refused, as any edit there is.
    pub(in crate::app) fn paste_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let rows = self.rows();
        let have = |t: &String| rows.contains(t);
        let range = self.range(cx);
        let onto = range.as_ref().and_then(|r| r.tracks.first().cloned()).filter(have)
            .or_else(|| self.track_under_pointer())
            .or_else(|| self.insert(cx).map(|i| i.track).filter(have))
            .or_else(|| self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone()).filter(have));
        let tick = range.map(|r| r.s).unwrap_or_else(|| self.default_tick(cx));
        let Some(files) = self.import_others(paths, onto.clone(), tick, cx) else { return };
        if files.is_empty() { return self.status("Paste: only audio, MIDI, AAF and DAWproject files can be pasted from the Finder."); }
        if let Some(said) = onto.as_deref().and_then(|t| self.protected_said(t, cx)) { return self.status(said); }
        self.import_audio(files, Where { onto, after: None, tick, paste: true }, cx);
    }

    /// File › Import Audio…: new tracks under the selected one (else at the end) at the insert line, else the playhead.
    pub(in crate::app) fn import_picked(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let onto = self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone());
        let tick = self.default_tick(cx);
        let Some(files) = self.import_others(paths, onto, tick, cx) else { return };
        if files.is_empty() {
            return self.status("Import Audio: pick audio, MIDI, AAF or DAWproject files (WAV, AIFF, FLAC, MP3, M4A, CAF, .mid, .aaf or .dawproject).");
        }
        let after = self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone()).filter(|t| self.rows().contains(t)).or_else(|| self.rows().last().cloned());
        let w = Where { onto: None, after, tick, paste: false };
        self.import_audio(files, w, cx);
    }

    /// The AAF and DAWproject files among `paths` go in one after another (web "Audio, DAWproject or AAF…"), the .mid
    /// files onto `onto` (a MIDI track, else new ones) at the bar of `tick`. The audio files are left; None when there
    /// is nothing else to do (only those went in).
    fn import_others(&mut self, paths: Vec<PathBuf>, onto: Option<String>, tick: f64, cx: &mut Context<Self>) -> Option<Vec<PathBuf>> {
        let (projects, paths): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| pi::Kind::of(p).is_some());
        let (mids, paths): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| editor_core::clip_edit::is_midi_file(p));
        let other = !projects.is_empty() || !mids.is_empty();
        if !projects.is_empty() { self.import_project_files(projects, cx); }
        if !mids.is_empty() { self.import_mids(mids, onto, tick, cx); }
        let files: Vec<PathBuf> = paths.into_iter().filter(|p| imp::is_sound(p)).collect();
        (!(files.is_empty() && other)).then_some(files)
    }

    /// "Bass is protected by Anna: …" when `track` is protected (Protect Track), as any edit there says.
    fn protected_said(&self, track: &str, cx: &App) -> Option<String> {
        let doc = self.doc.as_ref()?.read(cx);
        let t = doc.song.tracks.iter().find(|t| t.id == track)?;
        let p = t.protect.as_ref().filter(|p| p.is_object())?;
        Some(crate::header::refused_said(&t.name, p.get("name").and_then(|n| n.as_str()).unwrap_or("")))
    }

    /// .aaf and .dawproject files (web main.tsx `importProjectFile`), one after another: each one's tracks join this
    /// project as one Undo step ("Import AAF", "Import DAWproject"), its audio in Audio Files, and the status line says
    /// what came and what was left out. Each file is read (as opening it does) and its audio copied off the window's
    /// thread; the app learns the new sounds before they go in.
    pub(in crate::app) fn import_project_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static IMPORTING: AtomicBool = AtomicBool::new(false);
        let Some(doc) = self.doc.clone() else { return };
        if paths.is_empty() { return; }
        if IMPORTING.swap(true, Ordering::SeqCst) { return self.status("Another import is still running. Try again when it finishes."); }
        let (folder, rate) = { let d = doc.read(cx); (d.folder(), if d.song.rate > 0.0 { d.song.rate } else { 48000.0 }) };
        let (live, peaks) = (self.live(), self.data.peaks.clone());
        let job = self.shared.job("An import");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let mut lines: Vec<String> = vec![];
            let mut after: Option<String> = None;
            for (i, path) in paths.iter().enumerate() {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let first = i == 0;
                let _ = this.update(cx, |this, cx| {
                    if first { after = doc.read(cx).selected_track.clone(); }
                    this.status(format!("Adding the tracks of {name}{}…", if paths.len() > 1 { format!(" ({} of {})", i + 1, paths.len()) } else { String::new() }));
                    cx.notify();
                });
                // Reading the file (its audio too) and copying the audio into Audio Files: off the window's thread.
                let (at, folder) = (path.clone(), folder.clone());
                let read = cx.background_executor().spawn(async move {
                    let prep = pi::prepare(&at)?;
                    let (plan, dirs) = prep.plan()?;
                    let (kept, missing) = editor_core::trackcopy::copy_files(&dirs, &plan.need.blobs, &folder)?;
                    anyhow::Ok((prep, plan, kept, missing))
                }).await;
                // Only opening the small scratch project happens here.
                let read = read.and_then(|(prep, plan, kept, missing)| Ok((prep.open()?, plan, kept, missing)));
                let (mut inc, plan, kept, missing) = match read {
                    Ok(r) => r,
                    Err(e) => { lines.push(pi::fail_line(path, &e)); continue; }
                };
                // The engine learns each new file, as for a dropped one; a file it can't read is named in the line
                // after (its clips still go in, silent, so the import stays whole and Cmd+Z takes it all away).
                let mut unread = vec![];
                if let Some(l) = &live {
                    for p in &kept {
                        // One file at a time, read off the window's thread.
                        let at = p.clone();
                        let bytes = cx.background_executor().spawn(async move { std::fs::read(at) }).await;
                        let got = match bytes {
                            Ok(bytes) => l.clone().import(imp::name_of(p), bytes, rate).await.map_err(|e| format!("{e:#}")),
                            Err(e) => Err(e.to_string()),
                        };
                        match got {
                            Ok((hash, _, Some(pk))) => { peaks.lock().unwrap().insert(hash, pk); }
                            Ok(_) => {}
                            Err(_) => unread.push(imp::name_of(p)),
                        }
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    let step = inc.kind.step();
                    let at = after.clone().filter(|t| this.rows().contains(t));
                    let mut done = doc.update(cx, |d, cx| d.with_edit(cx, |ed| pi::place(ed, &mut inc, &plan, at.as_deref(), kept, missing)));
                    done.unread = unread;
                    if let Some(first) = done.got.tracks.first().cloned() {
                        let all = done.got.tracks.clone();
                        // The next file's tracks go under these.
                        after = all.last().cloned();
                        doc.update(cx, |d, cx| { d.last_step = Some(step.into()); d.select_tracks(all, cx) });
                        this.show_track(&first);
                    }
                    lines.push(pi::done_line(&inc, &done));
                    this.status(said_once(&lines));
                    cx.notify();
                });
            }
            let _ = this.update(cx, |this, cx| { this.status(said_once(&lines)); cx.notify(); });
            IMPORTING.store(false, Ordering::SeqCst);
        }).detach();
    }

    /// A file of Project Audio put on the selected audio track at the playhead, else on a new track (double-click).
    pub(in crate::app) fn add_project_file(&mut self, hash: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let Some(f) = doc.read(cx).song.files.iter().find(|f| f.hash == hash && !f.deleted).cloned() else { return self.status("That file is gone from the project.") };
        let sel = doc.read(cx).selected_track.clone().filter(|t| self.rows().contains(t));
        let tick = edit::snap(self.position(), self.grid_step()) * PPQ;
        let items = vec![(f.hash.clone(), f.frames, f.name.clone())];
        let w = Where { onto: sel.clone(), after: sel, tick, paste: false };
        self.place_sounds(items, vec![tick; 1], w, HashMap::new(), vec![], "", cx);
    }

    /// A Place's or My Library's file put on the selected audio track at the playhead, else on a new track
    /// (double-click), as a Project Audio file is.
    pub(in crate::app) fn add_fetched_file(&mut self, name: &str, from: &FileFrom, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let sel = doc.read(cx).selected_track.clone().filter(|t| self.rows().contains(t));
        let tick = edit::snap(self.position(), self.grid_step()) * PPQ;
        let w = Where { onto: sel.clone(), after: sel.or_else(|| self.rows().last().cloned()), tick, paste: false };
        self.fetch_then_import(name.to_string(), from.clone(), w, cx);
    }
    /// Reads a Place's file through the app, or downloads a My Library file from the project it came in (checked by
    /// its SHA-256), into a scratch folder; then it goes in as a dropped file does (kept in Audio Files, one Undo step).
    fn fetch_then_import(&mut self, name: String, from: FileFrom, w: Where, cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return self.status("Adding files from Places and My Library needs the Togeda app, which isn't connected.") };
        self.status(format!("Getting {name}…"));
        let dir = crate::panels::browser::scratch_dir();
        let job = self.shared.job("An import");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let got: anyhow::Result<PathBuf> = match from {
                FileFrom::Place { place, path } => match live.clone().read_place(place, path).await {
                    Ok(bytes) => (|| { std::fs::create_dir_all(&dir)?; let p = dir.join(&name); std::fs::write(&p, bytes)?; anyhow::Ok(p) })(),
                    Err(e) => Err(e),
                },
                FileFrom::Library(f) => {
                    let site = editor_core::share::Site::from_env();
                    let l = live.clone();
                    live.handle.spawn(async move {
                        let api = sync::Api::new(site.api.clone(), editor_core::share::credentials(&l.client, &site));
                        editor_core::browse::fetch_library_file(&api, &sync::Edge::new(site.media.clone()), &f, &dir).await
                    }).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")))
                }
                FileFrom::Project => return,
            };
            let _ = this.update(cx, |this, cx| match got {
                Ok(p) => this.import_audio(vec![p], w, cx),
                Err(e) => { this.status(format!("Couldn't add {name}: {e}")); cx.notify(); }
            });
        }).detach();
    }

    /// Where a file dragged from Project Audio would land: the track row under the pointer and the grid line, drawn
    /// as a drop mark 1 px of the accent wide (cleared off the tracks).
    pub(in crate::app) fn file_over(&mut self, ev: &gpui::DragMoveEvent<crate::panels::browser::FileDrag>, cx: &mut Context<Self>) {
        let (ox, oy, _, _) = self.area.get();
        let (x, y) = (f32::from(ev.event.position.x) - ox, f32::from(ev.event.position.y) - oy);
        let inside = ev.bounds.contains(&ev.event.position);
        let mark = (inside && x >= self.view.lanes_x()).then(|| self.track_at_xy(x, y)).flatten().and_then(|t| {
            let ti = self.data.project.tracks.iter().position(|x| x.id == t)?;
            let top = self.view.top() + self.data.rows.top(ti) - self.view.y_px;
            let mx = self.view.lanes_x() + ((self.drop_tick(x, cx) / PPQ - self.view.x_beats) * self.view.ppb) as f32;
            Some((mx, top, self.data.rows.track_h_of(ti)))
        });
        if mark != self.file_drop { self.file_drop = mark; cx.notify(); }
    }
    /// A Project Audio file dropped on the arrangement: on the audio track under the drop at the grid line, else
    /// (below the tracks, on Main, on a MIDI track) on a new track; loops warp as on import.
    pub(in crate::app) fn drop_project_file(&mut self, d: &crate::panels::browser::FileDrag, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        self.file_drop = None;
        let Some(doc) = self.doc.clone() else { return };
        if d.from != FileFrom::Project {
            // A Place's or My Library's file: fetched, then in as a file from the Finder goes in at the drop.
            let (ox, oy, _, _) = self.area.get();
            let (x, y) = (f32::from(at.x) - ox, f32::from(at.y) - oy);
            let onto = self.track_at_xy(x, y);
            let after = if onto.is_none() { self.rows().last().cloned() } else { None };
            let w = Where { onto, after, tick: self.drop_tick(x, cx), paste: false };
            return self.fetch_then_import(d.name.clone(), d.from.clone(), w, cx);
        }
        let Some(f) = doc.read(cx).song.files.iter().find(|f| f.hash == d.hash && !f.deleted).cloned() else { return self.status("That file is gone from the project.") };
        let (ox, oy, _, _) = self.area.get();
        let (x, y) = (f32::from(at.x) - ox, f32::from(at.y) - oy);
        let onto = self.track_at_xy(x, y);
        let after = if onto.is_none() { self.rows().last().cloned() } else { None };
        let tick = self.drop_tick(x, cx);
        let items = vec![(f.hash.clone(), f.frames, f.name.clone())];
        self.place_sounds(items, vec![tick], Where { onto, after, tick, paste: false }, HashMap::new(), vec![], "", cx);
    }
    pub(in crate::app) fn file_drop_element(&self) -> Option<gpui::AnyElement> {
        let (x, y, h) = self.file_drop?;
        let (ox, oy, _, _) = self.area.get();
        Some(gpui::deferred(gpui::anchored().position(gpui::point(gpui::px(ox + x), gpui::px(oy + y))).child(
            gpui::div().w(gpui::px(crate::kit::theme::LINE_W)).h(gpui::px(h)).bg(crate::kit::theme::c(crate::kit::theme::ACCENT)),
        )).with_priority(1).into_any_element())
    }

    /// File › Find Missing Audio… (deeper recs 10): the project's files missing from Audio Files are looked for under
    /// `folder` by their bytes, off the window's thread, copied in, and the engine learns them as it does an import.
    pub(in crate::app) fn find_missing(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (wants, dirs, rate) = {
            let d = doc.read(cx);
            (editor_core::find_audio::wanted(&d.song), editor_core::trackcopy::audio_dirs(&d.edit.path), if d.song.rate > 0.0 { d.song.rate } else { 48000.0 })
        };
        // An alternative's sounds live in its Main's Audio Files (the last of `dirs`).
        let Some(target) = dirs.last().and_then(|d| d.parent()).map(PathBuf::from) else { return };
        let (live, peaks, shared) = (self.live(), self.data.peaks.clone(), self.shared.clone());
        let job = shared.job("Find Missing Audio");
        self.status("Looking for the missing audio…");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let (at, to) = (folder.clone(), target.clone());
            let found = cx.background_executor().spawn(async move {
                let wants = editor_core::find_audio::not_in(wants, &dirs);
                let stop = std::sync::atomic::AtomicBool::new(false);
                editor_core::find_audio::find(&wants, &at, &to, &stop, &|_, _| {})
            }).await;
            let line = match found {
                Ok(f) => {
                    let copied: Vec<PathBuf> = f.copied.iter().map(|(_, _, to)| to.clone()).collect();
                    let (_, fails) = { let bg = cx.background_executor().clone(); ingest(&copied, &target, rate, live, peaks, &bg).await };
                    let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| folder.display().to_string());
                    let mut line = editor_core::find_audio::found_line(&f, &name);
                    if !fails.is_empty() { line = format!("{line} Playback couldn't read {}.", fails.join(", ")); }
                    line
                }
                Err(e) => format!("Couldn't copy the audio into Audio Files: {e}"),
            };
            *MISSING.lock().unwrap() = None; // look again: the menu bar's Find Missing Audio… may go
            let _ = this.update(cx, |this, cx| { this.status(line); this.sync_menus(cx); cx.notify(); });
        }).detach();
    }

    /// Whether some of the project's audio isn't in its Audio Files, for the menu bar: File › Find Missing Audio…
    /// shows only then (menu bar trim, pick 8). The answer is kept per project and number of files and looked for
    /// again off the window's thread at most every few seconds (files can leave Audio Files in the Finder), rehashing
    /// only files that changed; the bar follows when an answer comes. False until a project's first answer.
    pub(crate) fn audio_missing(&self, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let key = { let d = doc.read(cx); (d.edit.path.clone(), d.song.files.len()) };
        let mut m = MISSING.lock().unwrap();
        let same = m.as_ref().is_some_and(|c| c.key == key);
        let answer = if same { m.as_ref().and_then(|c| c.missing).unwrap_or(false) } else { false };
        let due = !same || m.as_ref().is_some_and(|c| !c.looking && c.at.elapsed() >= LOOK_AGAIN);
        if !due { return answer; }
        let missing = if same { m.as_ref().and_then(|c| c.missing) } else { None };
        *m = Some(Missing { key: key.clone(), missing, looking: true, at: std::time::Instant::now() });
        drop(m);
        let (wants, dirs) = { let d = doc.read(cx); (editor_core::find_audio::wanted(&d.song), editor_core::trackcopy::audio_dirs(&d.edit.path)) };
        cx.spawn(async move |this, cx| {
            let gone = cx.background_executor().spawn(async move {
                let mut kept = KEPT_HASHES.lock().unwrap();
                !editor_core::find_audio::not_in_kept(wants, &dirs, &mut kept).is_empty()
            }).await;
            {
                let mut m = MISSING.lock().unwrap();
                let Some(c) = m.as_mut().filter(|c| c.key == key) else { return };
                c.missing = Some(gone);
                c.looking = false;
                c.at = std::time::Instant::now();
            }
            let _ = this.update(cx, |this, cx| this.sync_menus(cx));
        }).detach();
        answer
    }

    /// Export's Add the mix to Project Audio: the mix just written into Bounced Files is kept in Audio Files and listed
    /// in Project Audio as one Undo step, on no track (ExportDialog.tsx addToProject).
    pub(in crate::app) fn add_mix_to_project(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (folder, rate) = { let d = doc.read(cx); (d.folder(), if d.song.rate > 0.0 { d.song.rate } else { 48000.0 }) };
        let (live, peaks, shared) = (self.live(), self.data.peaks.clone(), self.shared.clone());
        let job = shared.job("An import");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let (sounds, fails) = { let bg = cx.background_executor().clone(); ingest(&[path], &folder, rate, live, peaks, &bg).await };
            let _ = this.update(cx, |this, cx| {
                let Some(s) = sounds.first() else {
                    *shared.status.lock().unwrap() = format!("Couldn't add the mix to Project Audio: {}", fails.first().cloned().unwrap_or_default());
                    return;
                };
                let (hash, name, frames) = (s.hash.clone(), s.name.clone(), s.frames);
                this.write("Add Mix to Project Audio", cx, |e| e.add_file(&hash, &name, frames, None, false));
                this.status("Added the mix to Project Audio.");
                cx.notify();
            });
        }).detach();
    }

    /// Load Demo Song (Project Audio, an empty project; old main.tsx loadDemo): the demo's stems are made, kept in
    /// Audio Files and read by the app like dropped files, then its tracks, sections, clips and comped vocal takes go
    /// in as one Undo step.
    pub(in crate::app) fn load_demo(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (folder, rate, bpm, empty) = { let d = doc.read(cx); (d.folder(), if d.song.rate > 0.0 { d.song.rate } else { 48000.0 }, if d.song.bpm > 0.0 { d.song.bpm } else { 120.0 }, d.song.clips.is_empty()) };
        if !empty { return self.status("Load Demo Song works in an empty project: make a New Project first"); }
        let (live, peaks, shared) = (self.live(), self.data.peaks.clone(), self.shared.clone());
        self.status("Making the Demo Song…");
        cx.spawn(async move |this, cx| {
            let scratch = crate::panels::browser::scratch_dir();
            let made = cx.background_executor().spawn({
                let scratch = scratch.clone();
                async move {
                    editor_core::demo::write_stems(&scratch, bpm)?;
                    Ok::<_, anyhow::Error>(editor_core::demo::stems().iter().map(|s| scratch.join(editor_core::demo::file_name(s))).collect::<Vec<_>>())
                }
            }).await;
            let paths = match made { Ok(p) => p, Err(e) => { *shared.status.lock().unwrap() = format!("Couldn't make the Demo Song: {e}"); return; } };
            let (sounds, fails) = { let bg = cx.background_executor().clone(); ingest(&paths, &folder, rate, live, peaks, &bg).await };
            let _ = std::fs::remove_dir_all(&scratch);
            let _ = this.update(cx, |this, cx| {
                if let Some(f) = fails.first() { return this.status(format!("Couldn't make the Demo Song: {f}")); }
                let got: Vec<(String, f64)> = sounds.iter().map(|s| (s.hash.clone(), s.frames)).collect();
                let by = doc.read(cx).user.clone();
                match this.write("Load Demo Song", cx, |e| editor_core::demo::write(e, &got, &by)) {
                    Some(true) => this.status("Loaded the Demo Song"),
                    _ => this.status("Load Demo Song works in an empty project: make a New Project first"),
                }
                cx.notify();
            });
        }).detach();
    }

    /// Files that came into the app by themselves (originals downloaded, a version's mix for Listen, online.rs): their
    /// peaks are drawn and the engine gets them with the next snapshot.
    pub(in crate::app) fn took_files(&mut self, got: Vec<(String, Option<project::Peaks>)>, cx: &mut Context<Self>) {
        {
            let mut p = self.data.peaks.lock().unwrap();
            for (h, pk) in got { if let Some(pk) = pk { p.insert(h, pk); } }
        }
        self.refresh(cx);
    }

    /// Reads and keeps the files, then places them (`place_sounds`).
    pub(in crate::app) fn import_audio(&mut self, paths: Vec<PathBuf>, w: Where, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (folder, rate, song) = { let d = doc.read(cx); (d.folder(), if d.song.rate > 0.0 { d.song.rate } else { 48000.0 }, d.song.clone()) };
        let (live, peaks, shared) = (self.live(), self.data.peaks.clone(), self.shared.clone());
        self.status(format!("Adding {} file{}…", paths.len(), if paths.len() == 1 { "" } else { "s" }));
        let job = shared.job("An import");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let bg = cx.background_executor().clone();
            let (sounds, fails) = ingest(&paths, &folder, rate, live, peaks, &bg).await;
            let _ = this.update(cx, |this, cx| {
                let failed = fails_line(&fails);
                if !failed.is_empty() { *shared.status.lock().unwrap() = failed.clone(); }
                let items: Vec<(String, f64, String)> = sounds.iter().map(|s| (s.hash.clone(), s.frames, s.name.clone())).collect();
                let acid: HashMap<String, f64> = sounds.iter().filter_map(|s| s.acid.map(|b| (s.hash.clone(), b))).collect();
                // A WAV with a BWF time stamp lands at its recorded time (ENG-55), counted from the project's Start Timecode.
                let stamps: Vec<Option<f64>> = sounds.iter().map(|s| s.stamp).collect();
                let map = project::edit::map_of(&song);
                let tick_of = |sec: f64| map.tick_at(sec * song.rate);
                let (ticks, note) = imp::stamped_places(&stamps, editor_core::export::start_seconds(&song), w.tick, &tick_of);
                let stamped: Vec<(String, f64)> = sounds.iter().filter_map(|s| s.stamp.map(|x| (s.hash.clone(), x))).collect();
                // One line: what came in, the time stamp note, then what didn't.
                let tail = [note, failed].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
                if !items.is_empty() { this.place_sounds(items, ticks, w, acid, stamped, &tail, cx); }
                else if !tail.is_empty() { *shared.status.lock().unwrap() = tail; }
            });
        }).detach();
    }

    /// Puts kept sounds on the timeline as one Undo step, selects what came in and brings it into view.
    /// Loops among them warp to the project's tempo right after, as a step of their own (`warp_new_loops`).
    /// Each stamped WAV's file keeps its time stamp, for Spot to Original Time Stamp later (web main.tsx setFileStamp).
    /// `tail` goes after the line saying what came in (a time stamp note, the files that couldn't be added).
    fn place_sounds(&mut self, items: Vec<(String, f64, String)>, ticks: Vec<f64>, w: Where, acid: HashMap<String, f64>, stamped: Vec<(String, f64)>, tail: &str, cx: &mut Context<Self>) {
        let with_tail = |s: String| if tail.is_empty() { s } else { format!("{s} {tail}") };
        let n = items.len();
        let name = if n == 1 { if w.paste { "Paste Audio".to_string() } else { "Import Audio".to_string() } } else { format!("{} {n} Files", if w.paste { "Paste" } else { "Import" }) };
        let Some(got) = self.write(&name, cx, |e| {
            let got = imp::place_audio_at(e, &items, w.onto.as_deref(), w.after.as_deref(), &ticks, w.paste);
            for (h, s) in &stamped { e.set_file_stamp(h, *s, false); }
            if !stamped.is_empty() { e.commit(); }
            got
        }) else { return };
        if got.clips.is_empty() { return self.status(with_tail("Nothing added: a protected track keeps its clips.".into())); }
        self.sel.replace(got.clips.clone());
        self.share_sel(cx);
        let first = got.tracks.first().cloned().or(w.onto.clone());
        if let (Some(doc), Some(t)) = (self.doc.clone(), first.clone()) { doc.update(cx, |d, cx| d.select_track(Some(t), cx)); }
        if let Some(t) = first { self.show_track(&t); }
        self.status(with_tail(format!("{} {} clip{}.", if w.paste { "Pasted" } else { "Added" }, got.clips.len(), if got.clips.len() == 1 { "" } else { "s" })));
        cx.notify();
        self.warp_new_loops(got.clips, acid, cx);
    }
}

/// Keeps each file in Audio Files (only once it reads: a file refused leaves no copy) and has the app read it
/// (hash, length at the project's rate, peaks); without the app only WAV files are read here. A format only Apple's
/// decoders read (M4A, AAC, ALAC, CAF) comes in as the app's 24-bit FLAC of it, kept as "<name>.flac" (web
/// media/index.ts importFiles). Reading, parsing and keeping run on `bg`, off the window's thread, and the bytes are
/// held once. Each failure is "<file>: <why>".
pub(super) async fn ingest(paths: &[PathBuf], folder: &std::path::Path, rate: f64, live: Option<Arc<Live>>, peaks: Arc<Mutex<HashMap<String, Peaks>>>, bg: &gpui::BackgroundExecutor) -> (Vec<imp::Sound>, Vec<String>) {
    let (mut sounds, mut fails) = (vec![], vec![]);
    for p in paths {
        let got: anyhow::Result<imp::Sound> = async {
            let at = p.clone();
            let (bytes, stamp, acid) = bg.spawn(async move {
                let b = imp::read_sound(&at)?;
                let (stamp, acid) = (imp::stamp_of(&b), editor_core::warp_plan::bpm_from_acid(&b));
                anyhow::Ok((Arc::new(b), stamp, acid))
            }).await?;
            let (sound, kept, keep_as) = match &live {
                Some(l) => {
                    let name = imp::name_of(p);
                    let (got, kept, keep_as) = match l.clone().import(name.clone(), bytes.clone(), rate).await {
                        Ok(got) => (got, bytes, p.clone()),
                        Err(e) if imp::needs_apple(p, &e) => {
                            let file = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            let flac = Arc::new(l.clone().convert_audio(file, bytes).await?);
                            (l.clone().import(name.clone(), flac.clone(), rate).await?, flac, p.with_extension("flac"))
                        }
                        Err(e) => return Err(e),
                    };
                    let (hash, frames, pk) = got;
                    if let Some(pk) = pk { peaks.lock().unwrap().insert(hash.clone(), pk); }
                    (imp::Sound { hash, frames: frames.round(), name, stamp, acid }, kept, keep_as)
                }
                None => {
                    let (at, b) = (p.clone(), bytes.clone());
                    (bg.spawn(async move { imp::local(&at, &b, rate) }).await?, bytes, p.clone())
                }
            };
            let folder = folder.to_path_buf();
            bg.spawn(async move { imp::keep(&folder, &keep_as, &kept) }).await?;
            Ok(sound)
        }.await;
        match got { Ok(s) => sounds.push(s), Err(e) => fails.push(format!("{e:#}")) }
    }
    (sounds, fails)
}

/// The line for files that didn't come in: "Couldn't add 2 files: a.wav: …; b.m4a: …".
/// Lines for the status, a line said again left out (several files failing the same way said it once each).
fn said_once(lines: &[String]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for l in lines { if !out.contains(&l.as_str()) { out.push(l); } }
    out.join(" ")
}

pub(super) fn fails_line(fails: &[String]) -> String {
    if fails.is_empty() { return String::new(); }
    format!("Couldn't add {} file{}: {}.", fails.len(), if fails.len() == 1 { "" } else { "s" }, fails.join("; "))
}

/// `Timeline::audio_missing`'s answer for one project: (project file, number of files), whether some are missing
/// (None: no answer yet), whether a look is running and when the answer came.
struct Missing { key: (PathBuf, usize), missing: Option<bool>, looking: bool, at: std::time::Instant }
static MISSING: std::sync::Mutex<Option<Missing>> = std::sync::Mutex::new(None);
/// How old `MISSING`'s answer may be before the next menu update looks again.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(5);
/// The hashes `audio_missing` read, so a look again reads only files that changed.
static KEPT_HASHES: std::sync::LazyLock<std::sync::Mutex<editor_core::find_audio::KeptHashes>> = std::sync::LazyLock::new(Default::default);
