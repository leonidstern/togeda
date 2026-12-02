//! File › Import Tracks… and Save as New Project… (web main.tsx pickGo, saveAsProject, createFromTracks): the Finder
//! picks a project, a sheet picks its tracks, the files are copied off the window's thread and the engine learns them,
//! then the tracks go in as one Undo step. Save as New Project makes a project folder in the projects folder from the
//! selected tracks (all of them when none is selected); opening it is File › Open… (the window shows one project).
use super::*;
use crate::panels::trackcopy::{PickEvent, SaveEvent, SaveSheet, TrackPickSheet};
use editor_core::trackcopy as tc;
use gpui::Focusable;

impl Shell {
    pub(super) fn say(&self, cx: &App, line: impl Into<String>) {
        *self.timeline.read(cx).shared.status.lock().unwrap() = line.into();
    }

    /// Whether this person may only comment here; says so when they asked for an edit.
    pub(super) fn view_only(&self, cx: &App) -> bool {
        let on = self.doc.as_ref().is_some_and(|d| d.read(cx).read_only);
        if on { self.say(cx, crate::panels::state::VIEW_ONLY); }
        on
    }

    /// File › Import Audio…: the Finder picks audio files; they go on new tracks at the insert line.
    pub(super) fn open_import_audio(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc.is_none() || self.export_cancel.is_some() { return; }
        if self.view_only(cx) { return; }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Import Audio".into()) });
        let tl = self.timeline.clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let _ = tl.update(cx, |t, cx| t.import_picked(paths, cx));
        }).detach();
    }

    /// File › Import Tracks…: the Finder picks the other project (its folder or its .togeda), then its tracks show.
    pub(super) fn open_import_tracks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc.is_none() || self.export_cancel.is_some() { return; }
        if self.view_only(cx) { return; }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: true, multiple: false, prompt: Some("Import Tracks".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.show_pick(path, window, cx));
        }).detach();
    }

    pub(super) fn show_pick(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let src = match tc::Source::open(&path) {
            Ok(s) => Rc::new(s),
            Err(e) => return self.say(cx, format!("Couldn't open {}: {e}", path.display())),
        };
        self.show_pick_of(src, window, cx);
    }

    /// Bring Back Tracks… (a version's menu, the Preview banner): the tracks of the version, the ones deleted since ticked.
    pub(super) fn bring_back(&mut self, version: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if self.export_cancel.is_some() || self.view_only(cx) { return; }
        // Back from a preview first: the tracks come into the project, not into the version being looked at.
        doc.update(cx, |d, cx| if d.preview.is_some() { d.preview = None; d.changed(cx); });
        match tc::Source::from_version(&doc.read(cx).edit, version) {
            Ok(s) => self.show_pick_of(Rc::new(s), window, cx),
            Err(e) => self.say(cx, e.to_string()),
        }
    }

    fn show_pick_of(&mut self, src: Rc<tc::Source>, window: &mut Window, cx: &mut Context<Self>) {
        let v = cx.new(|cx| TrackPickSheet::new(src.clone(), cx));
        cx.subscribe_in(&v, window, move |this, v, ev: &PickEvent, window, cx| match ev {
            PickEvent::Cancel => this.close_sheet(window, cx),
            PickEvent::Go { ids, place } => this.run_import(src.clone(), v.clone(), ids.clone(), *place, window, cx),
        }).detach();
        window.focus(&v.read(cx).focus_handle().clone(), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }

    fn run_import(&mut self, src: Rc<tc::Source>, pick: Entity<TrackPickSheet>, ids: Vec<String>, place: tc::Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (dest, folder, after, insert, rate) = {
            let d = doc.read(cx);
            (d.edit.path.clone(), d.folder(), d.selected_track.clone(), d.insert.as_ref().map(|i| i.tick), if d.song.rate > 0.0 { d.song.rate } else { 48000.0 })
        };
        // At the Insert Line: where the click left it, else the playhead (Pro Tools' edit insertion).
        let tick = insert.unwrap_or_else(|| (self.timeline.read(cx).view.playhead * project::PPQ).round());
        let plan = match tc::plan(&src, &dest, &ids, place, tick) {
            Ok(p) => p,
            Err(e) => return pick.update(cx, |s, cx| s.set_state(false, &e.to_string(), cx)),
        };
        pick.update(cx, |s, cx| s.set_state(true, "", cx));
        let (live, peaks) = { let t = self.timeline.read(cx); (t.live(), t.data.peaks.clone()) };
        // A version's sounds are in this project's folder already.
        let back = src.back.is_some();
        let (dirs, blobs) = (src.dirs(), if back { vec![] } else { plan.need.blobs.clone() });
        let job = self.timeline.read(cx).shared.job("Import Tracks");
        cx.spawn_in(window, async move |this, cx| {
            let _job = job;
            // The audio copies off the window's thread; the engine then learns each file, as for a dropped one.
            let copied = cx.background_executor().spawn(async move { tc::copy_files(&dirs, &blobs, &folder) }).await;
            let (kept, missing) = match copied {
                Ok(c) => c,
                Err(e) => return pick.update(cx, |s, cx| s.set_state(false, &format!("Couldn't copy the audio: {e}"), cx)),
            };
            if let Some(l) = &live {
                for p in &kept {
                    // One file at a time, read off the window's thread.
                    let at = p.clone();
                    let Ok(bytes) = cx.background_executor().spawn(async move { std::fs::read(at) }).await else { continue };
                    if let Ok((hash, _, Some(pk))) = l.clone().import(crate::import::name_of(p), bytes, rate).await { peaks.lock().unwrap().insert(hash, pk); }
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                let got = doc.update(cx, |d, cx| d.with_edit(cx, |ed| tc::place(ed, &src, &plan, after.as_deref(), kept, missing)));
                if let Some(first) = got.tracks.first().cloned() {
                    let all = got.tracks.clone();
                    doc.update(cx, |d, cx| { d.last_step = Some(if back { "Bring Back Tracks" } else { "Import Tracks" }.into()); d.select_tracks(all, cx) });
                    this.timeline.update(cx, |t, cx| { t.show_track(&first); cx.notify() });
                }
                this.say(cx, if back { tc::back_line(&src.name, &got) } else { tc::done_line(&src.name, &got) });
                this.close_sheet(window, cx);
            });
        }).detach();
    }

    /// Save as New Project… (File menu, and a track header's menu): the selected tracks, or every audio track.
    pub(super) fn open_save_as_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if self.export_cancel.is_some() { return; }
        let (song, name, picked, range) = {
            let d = doc.read(cx);
            let sel = d.selected_tracks();
            let picked = if sel.is_empty() { d.song.tracks.iter().map(|t| t.id.clone()).collect() } else { sel };
            (d.song.clone(), d.name().to_string(), picked, d.range.as_ref().filter(|r| r.e > r.s).map(|r| (r.s, r.e)))
        };
        let plan = match tc::save_plan(&song, &picked) { Ok(p) => p, Err(e) => return self.say(cx, e) };
        // Only bars 33 to 49: the bars the selected time covers.
        let range_text = range.and_then(|(s, e)| {
            let map = song.tempo.as_ref()?;
            let a = (map.bar_at(s) + 1e-9).floor() as i64 + 1;
            let b = ((map.bar_at(e) - 1e-9).ceil() as i64).max(a);
            Some(if a == b { format!("bar {a}") } else { format!("bars {a} to {b}") })
        });
        let first = song.tracks.iter().find(|t| plan.tracks.contains(&t.id)).map(|t| t.name.clone()).unwrap_or_default();
        let default: String = format!("{name} {}", if plan.tracks.len() == 1 { first } else { "tracks".into() }).chars().take(80).collect();
        let v = cx.new(|cx| SaveSheet::new(default, plan, range_text, cx));
        cx.subscribe_in(&v, window, move |this, v, ev: &SaveEvent, window, cx| match ev {
            SaveEvent::Cancel => this.close_sheet(window, cx),
            SaveEvent::Create { name, ids, only_range } => this.run_save_as_new(v.clone(), name.clone(), ids.clone(), range.filter(|_| *only_range), window, cx),
        }).detach();
        window.focus(&v.read(cx).name_field().read(cx).focus_handle(cx), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }

    fn run_save_as_new(&mut self, sheet: Entity<SaveSheet>, name: String, ids: Vec<String>, range: Option<(f64, f64)>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        sheet.update(cx, |s, cx| s.set_state(true, "", cx));
        let root = Library::projects_root();
        let saved = std::fs::create_dir_all(&root).map_err(anyhow::Error::from).and_then(|_| tc::save_song(&doc.read(cx).edit, &ids, range, &name, &root));
        let saved = match saved {
            Ok(s) => s,
            Err(e) => return sheet.update(cx, |s, cx| s.set_state(false, &format!("Couldn't make the project: {e}"), cx)),
        };
        self.say(cx, format!("Copying the audio into “{name}”…"));
        cx.spawn_in(window, async move |this, cx| {
            let (dirs, blobs, folder) = (saved.dirs.clone(), saved.blobs.clone(), saved.folder.clone());
            let copied = cx.background_executor().spawn(async move { tc::copy_files(&dirs, &blobs, &folder) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match copied {
                    Ok((_, missing)) => {
                        let file = saved.file.clone();
                        let line = tc::saved_line(&name, &tc::Saved { missing, ..saved });
                        // The browser's Projects list shows it.
                        if let Some((browser, _, _)) = &this.panels {
                            browser.read(cx).library().update(cx, |l, cx| { l.reload_projects(); cx.notify(); });
                        }
                        // The new project opens in its own tab, as File › Open… does (the save question first).
                        #[cfg(feature = "native")]
                        let opened = super::super::native_menus::open_project(cx, file);
                        #[cfg(not(feature = "native"))]
                        let opened = { let _ = file; false };
                        this.say(cx, if opened { line.replace(" Open it with File › Open….", " Opening it in a new tab.") } else { line });
                        this.close_sheet(window, cx);
                    }
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&saved.folder);
                        sheet.update(cx, |s, cx| s.set_state(false, &format!("Couldn't copy the audio: {e}"), cx));
                    }
                }
            });
        }).detach();
    }
}
