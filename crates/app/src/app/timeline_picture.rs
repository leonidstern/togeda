//! The picture window's own state in the timeline (web arrange/pictureEdit.ts, video.ts): opening the video of the
//! project's Picture folder, opening it again after an edit (a new cut, a playable copy, Delete), this person's offset
//! and timecode overlay, the window's size, and going to a place in the picture. What the person asked for (the
//! sheets, the Finder, writing the project) is in `shell/picture.rs`.
use crate::kit::theme::UiType;
use super::*;
use editor_core::picture_edit::{self as pe, Person};

impl Timeline {
    /// The picture's file and its first frame's place, from the project's keys and its Picture folder.
    fn picture_target(&self, cx: &App) -> Option<(std::path::PathBuf, f64)> {
        let d = self.doc.as_ref()?.read(cx);
        let name = d.song.picture.video.as_ref().and_then(|v| v["name"].as_str().map(str::to_string));
        let path = pm::find_picture(&d.folder(), name.as_deref())?;
        Some((path, d.song.picture.at))
    }

    /// Opens the picture window on the project's video (or closes it when the project has none): after Add Video,
    /// Replace with New Cut, a switch of cuts, Make Playable Copy and Delete Picture Track.
    pub(in crate::app) fn remount_picture(&mut self, show: bool, cx: &mut Context<Self>) {
        self.close_picture_top(cx);
        self.picture = None;
        self.picture_sub = None;
        self.picture_path = None;
        self.picture_song = (0, 0);
        self.pop_at = None;
        self.pop_check += 1;
        let has = self.doc.as_ref().is_some_and(|d| d.read(cx).song.picture.video.is_some());
        if !has { self.picture_on = false; return cx.notify(); }
        if !show && !self.picture_on { return cx.notify(); }
        self.picture_on = false;
        self.toggle_picture(cx); // finds the file and mounts it; says so when it can't
        if show && !self.picture_on { /* the status line says why */ }
        cx.notify();
    }

    /// Changes this person's picture settings (offset, overlay, size) and keeps them.
    pub(in crate::app) fn change_person(&mut self, f: impl FnOnce(&mut Person), cx: &mut Context<Self>) {
        let Some(pv) = self.picture.clone() else {
            // No window yet: the settings are kept for the next time one opens.
            let mut p = Person::load();
            f(&mut p);
            p.save();
            return;
        };
        let mut p = pv.read(cx).person().clone();
        f(&mut p);
        pv.update(cx, |v, cx| v.set_person(p, cx));
        cx.notify();
    }

    /// The window's size as a share of the picture's own (Quarter, Half, Actual, Double): the docked picture takes
    /// that height, and the window shows if it was hidden.
    pub(in crate::app) fn picture_size(&mut self, scale: f64, cx: &mut Context<Self>) {
        if self.picture.is_none() { self.toggle_picture_open(cx); }
        if self.picture.is_none() { return; }
        if let Some(pv) = self.picture.clone() { pv.update(cx, |v, cx| v.set_full(false, cx)); }
        // The floating window that wide (the picture's own width times the scale), where it was; Dock floats it again.
        let wide = self.picture.as_ref().map_or(0, |p| p.read(cx).model().info().width) as f64 * scale;
        self.change_person(|p| { p.scale = Some(scale); p.dock = false; let (x, y, _) = p.win.unwrap_or((-1.0, -1.0, 560.0)); p.win = Some((x, y, wide as f32)); }, cx);
    }
    fn toggle_picture_open(&mut self, cx: &mut Context<Self>) {
        if !self.picture_on { self.toggle_picture(cx); }
    }
    /// View › Show Picture Window (Cmd+9, Option+V).
    pub(in crate::app) fn show_picture_window(&mut self, cx: &mut Context<Self>) {
        if self.doc.as_ref().is_some_and(|d| d.read(cx).song.picture.video.is_none()) { return self.status("This project has no picture: Import Video… adds one"); }
        self.toggle_picture(cx);
    }
    /// View › Full Screen Picture.
    pub(in crate::app) fn picture_full_screen(&mut self, cx: &mut Context<Self>) {
        self.toggle_picture_open(cx);
        if let Some(pv) = self.picture.clone() { pv.update(cx, |v, cx| { let on = !v.full(); v.set_full(on, cx) }); }
        cx.notify();
    }

    /// View › Keep Picture on Top (the web's Keep on Top of Other Apps): the picture moves to a window of its own that
    /// stays above the other windows, other apps' too, at the picture's shape; again (or closing that window) docks
    /// it back over the tracks.
    pub(in crate::app) fn keep_picture_on_top(&mut self, cx: &mut Context<Self>) {
        if self.picture_top.is_some() || self.picture_top_opening != 0 { self.close_picture_top(cx); return cx.notify(); }
        if self.doc.as_ref().is_some_and(|d| d.read(cx).song.picture.video.is_none()) { return self.status("This project has no picture: Import Video… adds one"); }
        if !self.picture_on { self.toggle_picture(cx); }
        let Some(pv) = self.picture.clone() else { return };
        let name = self.doc.as_ref().and_then(|d| d.read(cx).song.picture.video.as_ref().and_then(|v| v["name"].as_str().map(str::to_string))).unwrap_or_default();
        let title = if name.is_empty() { "Picture".to_string() } else { format!("Picture · {name}") };
        let (w, h) = { let i = pv.read(cx).model().info(); (i.width.max(16) as f32, i.height.max(9) as f32) };
        // Half the picture's own size, at most 640 wide (the web's picture-in-picture window).
        let wide = (w / 2.0).clamp(320.0, 640.0);
        let size = gpui::size(px(wide), px(wide * h / w));
        let me = cx.entity().downgrade();
        let opts = gpui::WindowOptions {
            titlebar: Some(gpui::TitlebarOptions { title: Some(title.clone().into()), ..Default::default() }),
            kind: gpui::WindowKind::Floating,
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::centered(None, size, cx))),
            ..Default::default()
        };
        // GPUI opens windows on the next turn of the loop (0.3.0): the rest waits for the outcome.
        let opening = cx.open_window(crate::kit::theme::p3_window(opts), move |window, cx| {
            window.on_window_should_close(cx, move |_, cx| {
                let _ = me.update(cx, |t, cx| { t.picture_top = None; cx.notify() });
                true
            });
            cx.new(|_| PictureTop { pv })
        });
        static ASKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let ask = ASKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.picture_top_opening = ask;
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            let _ = this.update(cx, |this, cx| this.picture_top_opened(ask, opened, title, cx));
        })
        .detach();
    }
    #[cfg_attr(not(feature = "native"), allow(unused_variables))] // title: the Mac's keep-on-top finds it by name
    fn picture_top_opened(&mut self, ask: u64, opened: anyhow::Result<gpui::WindowHandle<PictureTop>>, title: String, cx: &mut Context<Self>) {
        // Turned off, or the picture hidden, while it opened: the window goes again.
        if self.picture_top_opening != ask || !self.picture_on {
            if let Ok(h) = opened { let _ = h.update(cx, |_, window, _| window.remove_window()); }
            return;
        }
        self.picture_top_opening = 0;
        match opened {
            Ok(h) => {
                self.picture_top = Some(h.into());
                // Its own clock: the project window may be minimized and draw nothing, and the picture still plays.
                cx.spawn(async move |this, cx| loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
                    let on = this.update(cx, |t, cx| {
                        if t.picture_top.is_none() { return false; }
                        if t.want_playing && let Some(l) = t.live() { t.view.playhead = l.beat_of_frame(l.heard_frame()); t.feed_picture(cx); }
                        true
                    });
                    if !matches!(on, Ok(true)) { break; }
                }).detach();
                // Panels hide when Togeda isn't the app in front: this one stays above other apps too.
                #[cfg(feature = "native")]
                macshell::mac::keep_on_top(&title);
            }
            Err(e) => self.status(format!("Couldn't open the picture's window: {e}")),
        }
        cx.notify();
    }
    pub(in crate::app) fn close_picture_top(&mut self, cx: &mut Context<Self>) {
        self.picture_top_opening = 0;
        if let Some(h) = self.picture_top.take() { let _ = h.update(cx, |_, window, _| window.remove_window()); }
    }

    /// The playhead to a place of the project, seconds (the picture's late frames, a timecode).
    pub(in crate::app) fn go_to_secs(&mut self, secs: f64, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let beat = pm::beat_of_secs(&doc.read(cx).song, secs.max(0.0));
        self.relocate(beat);
        self.show(beat);
        cx.notify();
    }
}

// ---------- adding, replacing and removing the video ----------

use crate::import as imp;
use editor_core::panels::timecode::{frames_to_tc, tc_to_frames, Rate};
use project::edit::NewClip;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// What the picture is to the project right now: its key, rate, place and what hangs off it.
pub(in crate::app) struct Facts { pub video: serde_json::Value, pub rate: Rate, pub at: f64, pub locked: bool, pub tc: f64, pub song: std::rc::Rc<project::Song> }

fn rate_of(p: &project::types::Picture) -> Rate { pe::picture_rate(p) }
/// The first whole tick at or after `secs` (pictureEdit.ts tickAt): an edit put on a frame never lands just before it.
fn tick_at(song: &project::Song, secs: f64) -> f64 { (pm::beat_of_secs(song, secs) * project::PPQ - 1e-6).ceil() }

impl Timeline {
    pub(in crate::app) fn facts(&self, cx: &App) -> Option<Facts> {
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let video = song.picture.video.clone().filter(|v| v.is_object())?;
        let tc = video["tc"].as_f64().unwrap_or(0.0);
        Some(Facts { rate: rate_of(&song.picture), at: song.picture.at, locked: song.picture.locked, tc, video, song })
    }
    fn needs_picture(&self, cx: &App) -> Option<Facts> {
        let f = self.facts(cx);
        if f.is_none() { self.status("This project has no picture: Import Video… adds one"); }
        f
    }
    /// The picture is locked: says what waits for Unlock and returns true (pictureEdit.ts locked).
    fn picture_locked(&self, what: &str, cx: &App) -> bool {
        let locked = self.doc.as_ref().is_some_and(|d| d.read(cx).song.picture.locked);
        if locked { self.status(format!("The picture is locked, so {what} waits until it's unlocked. Choose Lock Picture in File › Picture to unlock it.")); }
        locked
    }

    /// Files into the project's Audio Files and the app, then `then` with what came in (the pops, the guide sound).
    fn ingest_files(&mut self, files: Vec<PathBuf>, then: impl FnOnce(&mut Self, Vec<imp::Sound>, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (folder, rate) = { let d = doc.read(cx); (d.folder(), if d.song.rate > 0.0 { d.song.rate } else { 48000.0 }) };
        let (live, peaks) = (self.live(), self.data.peaks.clone());
        let job = self.shared.job("An import");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let bg = cx.background_executor().clone();
            let (sounds, fails) = timeline_import::ingest(&files, &folder, rate, live, peaks, &bg).await;
            let _ = this.update(cx, |t, cx| {
                if let Some(f) = fails.first() { t.status(format!("Couldn't add the sound: {f}")); }
                if !sounds.is_empty() { then(t, sounds, cx); }
            });
        }).detach();
    }

    /// Import Video… / Add New Cut… with a file the Finder gave: it is copied into the project's Picture folder (where
    /// agents' `togeda picture --attach` puts it), read for its size, rate and timecode, and becomes the picture, or
    /// a new cut when the project has one. Then its cut marks are found.
    pub(in crate::app) fn take_video(&mut self, path: PathBuf, cx: &mut Context<Self>) { self.take_video_from(path, None, cx) }
    /// [`Self::take_video`] for a file downloaded from `src` (Video from Link…): the address goes in the project, so
    /// everyone else's Togeda downloads it from there.
    fn take_video_from(&mut self, path: PathBuf, src: Option<String>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if editor_core::code_picture::is_code_name(&path.to_string_lossy()) { return self.take_code(path, cx); }
        if !pe::is_video_name(&path.to_string_lossy()) { return self.status("Import Video: pick an .mp4, .mov or .m4v file, or an animated .svg or .html page"); }
        if self.facts(cx).is_some() && self.picture_locked("a new cut", cx) { return; }
        let folder = doc.read(cx).folder();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.status(format!("Adding {name}…"));
        let job = cx.background_spawn(async move {
            let dir = folder.join("Picture");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
            let inside = path.parent().and_then(|p| p.canonicalize().ok()) == dir.canonicalize().ok();
            let mut dest = dir.join(path.file_name().unwrap_or_default());
            let mut copied = false;
            if !inside {
                // The same file again is reused; another one with the same name becomes "name 2".
                let (stem, ext) = (path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default());
                let mut n = 2;
                while dest.exists() && !same_bytes(&path, &dest) {
                    dest = dir.join(format!("{stem} {n}.{ext}"));
                    n += 1;
                }
                if !dest.exists() { std::fs::copy(&path, &dest).map_err(|e| format!("couldn't copy it into the project: {e}"))?; copied = true; }
            }
            match pm::open_source(&dest) {
                Ok(src) => Ok((dest, src.info().clone(), size)),
                Err(e) => { if copied { let _ = std::fs::remove_file(&dest); } Err(format!("{e}. Make Playable Copy… turns it into an H.264 file this Mac plays")) }
            }
        });
        cx.spawn(async move |this, cx| {
            let r = job.await;
            let _ = this.update(cx, |t, cx| match r {
                Ok((dest, info, size)) => t.video_ready(dest, info, size, src, cx),
                Err(e) => t.status(format!("Couldn't use {name}: {e}")),
            });
        }).detach();
    }

    /// An animated .svg or an .html page as the picture (web pictureEdit.ts addCode): its text goes into the project, so
    /// everyone has it, and it plays in a web view off screen at each frame's time. A new cut when there is a picture.
    fn take_code(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = match std::fs::read(&path) {
            Ok(b) => match String::from_utf8(b) { Ok(t) => t, Err(_) => return self.status(format!("Can't use {name}: it isn't text")) },
            Err(e) => return self.status(format!("Can't use {name}: {e}")),
        };
        let r = match editor_core::code_picture::read_code(&name, &text) { Ok(r) => r, Err(e) => return self.status(format!("Can't use {name}: {e}.")) };
        let was = self.facts(cx).is_some();
        if was && self.picture_locked("a new cut", cx) { return; }
        let user = self.doc.as_ref().map(|d| d.read(cx).user.clone()).unwrap_or_default();
        let id = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        let short: String = name.chars().take(255).collect();
        let video = serde_json::json!({ "id": id, "name": short, "size": text.len(), "dur": r.dur, "w": r.w, "h": r.h, "tc": 0, "by": user, "code": r.kind });
        let rate = pe::nearest_rate(r.fps, false);
        let cuts = r.cuts.clone();
        if self.write(if was { "Add New Cut" } else { "Add Video" }, cx, |e| {
            e.put_video_code(&id, &text);
            if was { e.add_video_version(&video, Some((rate.fps, rate.df))); } else { e.set_video(Some(&video), Some((rate.fps, rate.df))); }
        }).is_none() { return; }
        if !cuts.is_empty() && let Some(doc) = self.doc.clone() {
            doc.update(cx, |d, cx| { d.edit.ed.quiet(project::edit::undo::quiet::FOUND, |e| e.set_video_cuts(&id, &cuts)); d.edit.dirty = true; d.changed(cx); });
        }
        self.remount_picture(true, cx);
        let what = if r.kind == "svg" { "animation" } else { "page" };
        let long = if r.dur < 90.0 { format!("{} seconds", (r.dur * 10.0).round() / 10.0) } else { format!("{} minutes", (r.dur / 60.0).round()) };
        self.status(format!("{short} is on the picture track, {}, {long}. The {what} is in the project, so everyone sees it.", editor_core::panels::timecode::rate_label(rate)));
    }

    fn video_ready(&mut self, dest: PathBuf, info: togeda_video::Info, size: u64, src: Option<String>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (user, name) = (doc.read(cx).user.clone(), dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let id = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        let d = pe::describe(&id, &name, size, info.duration, info.width, info.height, info.fps, info.drop_frame, info.start_frame, &user);
        let (mut video, rate) = (d.video.clone(), (d.rate.fps, d.rate.df));
        if let Some(u) = &src { video["src"] = u.clone().into(); }
        let before = self.facts(cx).map(|f| f.video["id"].as_str().unwrap_or("").to_string());
        let was = before.is_some();
        // The picture may have been locked while the file was copied; the copy stays in Picture/ for a later try.
        if was && self.picture_locked("a new cut", cx) { return; }
        let Some(label) = self.write(if was { "Add New Cut" } else { "Add Video" }, cx, |e| {
            if was { e.add_video_version(&video, Some(rate)); } else { e.set_video(Some(&video), Some(rate)); }
            if was { "New cut" } else { "Video" }
        }) else { return };
        self.remount_picture(true, cx);
        let tc = frames_to_tc(info.start_frame as f64, d.rate);
        self.status(format!("{name} is the picture, {}, starting {tc}. {}", editor_core::panels::timecode::rate_label(d.rate), if label == "New cut" { "The cut before it stays in the list of cuts." } else if src.is_some() { "Everyone in the project downloads it from the link." } else { "Your original stays where it is; Togeda keeps a copy in the project's Picture folder." }));
        self.find_cut_marks(dest, id, before, cx);
    }

    /// The cut marks, read frame by frame off the window's thread; kept in the project as found (Undo skips them).
    /// With an earlier cut (`earlier`'s id), the two are compared once the marks are found: Add New Cut… offers Conform.
    fn find_cut_marks(&mut self, path: PathBuf, id: String, earlier: Option<String>, cx: &mut Context<Self>) {
        let job = cx.background_spawn(async move {
            let mut src = pm::open_source(&path).map_err(|e| e.to_string())?;
            let info = src.info().clone();
            let mut finder = editor_core::picture_cuts::CutFinder::new();
            for i in 0..info.frames() {
                let f = src.frame_at(info.time_of(i) + 0.5 / info.fps).map_err(|e| e.to_string())?;
                finder.push(info.time_of(i), &editor_core::picture_cuts::cells_of(&f.rgba, f.width as usize, f.height as usize));
            }
            Ok::<_, String>(finder.cuts)
        });
        cx.spawn(async move |this, cx| {
            let r = job.await;
            let _ = this.update(cx, |t, cx| {
                let (Some(doc), Ok(cuts)) = (t.doc.clone(), r) else { return };
                let n = cuts.len();
                doc.update(cx, |d, cx| {
                    d.edit.ed.quiet(project::edit::undo::quiet::FOUND, |e| e.set_video_cuts(&id, &cuts));
                    d.edit.dirty = true;
                    d.changed(cx);
                });
                if n > 0 { t.status(format!("Found {n} cut mark{}: Option+Shift+. goes to the next, Sections from Cut Marks makes a section at each", if n == 1 { "" } else { "s" })); }
                if let Some(from) = earlier.filter(|_| t.facts(cx).is_some_and(|f| f.video["id"].as_str() == Some(id.as_str()))) { t.compare_cuts(Some(from), cx); }
                cx.notify();
            });
        }).detach();
    }

    /// Video from Link… and New Cut from Link… (web pictureEdit.ts addFromLink): the app downloads an https video file
    /// into the project's Picture folder, then it becomes the picture (or a new cut) with its address kept as `src`.
    /// Err is what the sheet says under the field.
    pub(in crate::app) fn video_from_link(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(doc) = self.doc.clone() else { return Err("No project is open.".into()) };
        let (url, name) = pe::link_video(text)?;
        if self.facts(cx).is_some_and(|f| f.locked) { return Err("The picture is locked: unlock it in File › Picture first.".into()); }
        let Some(live) = self.live().filter(|l| l.can("songDownload")) else { return Err("This version of Togeda can't download videos.".into()) };
        let dir = doc.read(cx).folder().join("Picture");
        let name = free_name(&dir, &name);
        self.status(format!("Downloading {name}…"));
        cx.spawn(async move |this, cx| {
            let r = live.song_download(&url, &name).await;
            let _ = this.update(cx, |t, cx| match r {
                Ok(()) => t.take_video_from(dir.join(&name), Some(url), cx),
                Err(e) => t.status(format!("Couldn't download {name}: {e}.")),
            });
        }).detach();
        Ok(())
    }
    /// The picture isn't in this Mac's Picture folder but came from a link: Togeda downloads it there, once a session.
    pub(in crate::app) fn fetch_linked_picture(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let (src, name) = {
            let d = doc.read(cx);
            let v = d.song.picture.video.as_ref();
            (v.and_then(|v| v["src"].as_str().map(str::to_string)), v.and_then(|v| v["name"].as_str().map(str::to_string)))
        };
        let (Some(src), Some(name)) = (src, name) else { return false };
        let Ok((url, _)) = pe::link_video(&src) else { return false };
        // Once per link and file name: two cuts from one link are two files.
        if !self.fetched_links.insert(format!("{url}\n{name}")) { return false; }
        let Some(live) = self.live().filter(|l| l.can("songDownload")) else { return false };
        let name = name.replace(['/', '\\', ':'], "_");
        // Only on a yes: the address is the other person's, not this computer's (web main.tsx confirmLink).
        let (by, me) = { let d = doc.read(cx); (d.song.picture.video.as_ref().and_then(|v| v["by"].as_str().map(str::to_string)).unwrap_or_default(), d.user.clone()) };
        let who = if by == me { "You" } else { "Someone in the project" };
        let host = url.split("://").nth(1).and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or(&url).to_string();
        let (tx, rx) = tokio::sync::oneshot::channel::<bool>();
        #[cfg(feature = "native")]
        macshell::mac::confirm(&format!("Download {name}?"), &format!("{who} added this cut from a link on {host}. Togeda downloads it to this computer once, then keeps it here."), "Download", "Not Now", move |yes| { let _ = tx.send(yes); });
        #[cfg(not(feature = "native"))]
        { let _ = (who, host); let _ = tx.send(false); }
        cx.spawn(async move |this, cx| {
            if rx.await != Ok(true) { return; }
            let _ = this.update(cx, |t, _| t.status(format!("Downloading the picture, {name}, from its link…")));
            let r = live.song_download(&url, &name).await;
            let _ = this.update(cx, |t, cx| match r {
                Ok(()) => t.remount_picture(true, cx),
                Err(e) => t.status(format!("Couldn't download the picture from its link: {e}.")),
            });
        }).detach();
        true
    }

    /// Share Picture Copy…, after the sheet said yes (web video.ts shareCopy): the app makes a copy at most 720 lines
    /// high from the picture in the project's Picture folder, Togeda uploads it, and once the server has checked it the
    /// project names it, so everyone in the project sees the picture without the file. The original stays here.
    pub(in crate::app) fn share_picture_copy(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.needs_picture(cx) else { return };
        if self.sharing_picture { return self.status("The picture's copy is on its way already"); }
        if f.video.get("code").is_some() { return self.status("This picture is part of the project, so everyone sees it already"); }
        let Some(doc) = self.doc.clone() else { return };
        let (folder, project, user) = { let d = doc.read(cx); (d.folder(), editor_core::quick::online_id(d.edit.project_id()), d.user.clone()) };
        let Some(project) = project else { return self.status("Share Picture Copy needs the project online: choose Put Online and Share in Share first") };
        let Some(live) = self.live().filter(|l| l.can("pictureRead") && l.can_share_video()) else { return self.status("This version of Togeda can't make the picture's copy") };
        let name = f.video["name"].as_str().unwrap_or("").to_string();
        let Some(path) = pm::find_picture(&folder, Some(&name)).filter(|p| p.file_name().and_then(|n| n.to_str()) == Some(name.as_str())) else {
            return self.status(format!("{name} isn't in this project's Picture folder on this Mac, so it can't be shared from here"));
        };
        let (vw, vh) = (f.video["w"].as_f64().unwrap_or(0.0), f.video["h"].as_f64().unwrap_or(0.0));
        if vw <= 0.0 || vh <= 0.0 { return self.status("Togeda doesn't know the picture's size yet: add it again with Add New Cut…"); }
        let o = pe::copy_size(vw, vh);
        let body = serde_json::json!({ "project": project, "read": "copy", "w": o.0, "h": o.1, "bitrate": o.2, "fps": f.rate.fps });
        let id = f.video["id"].as_str().unwrap_or("").to_string();
        // The shared copy as it was: anyone's Share or Stop meanwhile wins over this one.
        let copy_was = f.song.picture.copy.clone();
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.sharing_picture = true;
        self.status("Making the picture's copy…");
        let prog = Arc::new(AtomicU64::new(0f64.to_bits()));
        let step = Arc::new(std::sync::Mutex::new("Making the picture's copy…".to_string()));
        let done = Arc::new(AtomicBool::new(false));
        // The step in the status line while it runs.
        cx.spawn({
            let (prog, step, done) = (prog.clone(), step.clone(), done.clone());
            async move |this, cx| while !done.load(Ordering::Relaxed) {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                let p = f64::from_bits(prog.load(Ordering::Relaxed));
                let line = step.lock().unwrap().clone();
                let line = if line.starts_with("Making") { format!("{line} {}%", (p * 100.0).round()) } else { line };
                if this.update(cx, |t, _| t.status(line)).is_err() { return; }
            }
        }).detach();
        cx.spawn(async move |this, cx| {
            let r: Result<(String, u64, i64, i64), String> = async {
                let token = live.clone().song_picture(&file_name).await?.ok_or("the picture isn't in the project's Picture folder")?;
                let mut body = body;
                body["picture"] = token.into();
                let p2 = prog.clone();
                let made = live.clone().picture_read(body, move |p| p2.store(p.to_bits(), Ordering::Relaxed), Arc::new(AtomicBool::new(false))).await?;
                let file = made.files.into_iter().next().ok_or("the app made no copy")?;
                let (hash, path) = (file.hash.clone().ok_or("the copy has no hash")?, file.path.clone().ok_or("this version of Togeda doesn't say where the copy is")?);
                // A switch of cuts meanwhile: nothing of the cut before goes up (checked again before it's named).
                let still = this.update(cx, |t, cx| t.facts(cx).is_some_and(|f| f.video["id"].as_str() == Some(id.as_str()))).unwrap_or(false);
                if !still { live.discard(vec![file.token.clone()]); return Err("the picture changed while its copy was made".to_string()); }
                *step.lock().unwrap() = "Uploading the picture's copy…".into();
                let (st, client, site, proj, h2) = (step.clone(), live.client.clone(), editor_core::share::Site::from_env(), project.clone(), hash.clone());
                let up = live.handle.spawn(async move { upload_copy(&client, &site, &proj, &h2, std::path::Path::new(&path), &st).await });
                let size = up.await.map_err(|e| format!("the upload stopped: {e}"))?;
                live.discard(vec![file.token.clone()]);
                Ok((hash, size?, o.0, o.1))
            }.await;
            done.store(true, Ordering::Relaxed);
            let _ = this.update(cx, |t, cx| {
                t.sharing_picture = false;
                match r {
                    Ok((hash, size, w, h)) => {
                        // A switch of cuts meanwhile: the copy was of the cut before, so it isn't named.
                        if t.facts(cx).is_none_or(|f| f.video["id"].as_str() != Some(id.as_str())) { return t.status("The picture changed while its copy was made: choose Share Picture Copy… again"); }
                        if t.facts(cx).is_some_and(|f| f.song.picture.copy != copy_was) { return t.status("Someone shared or stopped sharing the picture meanwhile: choose Share Picture Copy… again to share this copy"); }
                        let c = serde_json::json!({ "id": id, "hash": hash, "size": size, "w": w, "h": h, "by": user });
                        t.write("Share Picture Copy", cx, |e| e.set_video_copy(Some(&c)));
                        t.status(format!("The picture is shared: everyone in the project sees a {h}p copy. {name} stays on this computer."));
                    }
                    Err(e) => t.status(format!("Couldn't share the picture: {e}. Choose Share Picture Copy… to try again.")),
                }
                cx.notify();
            });
        }).detach();
    }
    /// Stop Sharing the Picture…, after the sheet said yes: collaborators without the file stop seeing the picture.
    pub(in crate::app) fn stop_sharing_picture(&mut self, cx: &mut Context<Self>) {
        if self.needs_picture(cx).is_none() { return; }
        // A copy still on its way up would name itself again when it's done.
        if self.sharing_picture { return self.status("The picture's copy is still uploading: stop sharing once it's done"); }
        self.write("Stop Sharing the Picture", cx, |e| e.set_video_copy(None));
        self.status("The picture isn't shared any more; your own copy plays as before");
        cx.notify();
    }

    /// Make Playable Copy…: an H.264 copy of a video this Mac can read but the picture can't use as it is.
    pub(in crate::app) fn make_playable(&mut self, src: PathBuf, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if self.facts(cx).is_some() && self.picture_locked("a new cut", cx) { return; }
        let dir = doc.read(cx).folder().join("Picture");
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (prog, done) = (Arc::new(AtomicU64::new(0f64.to_bits())), Arc::new(AtomicBool::new(false)));
        self.status(format!("Making a playable copy of {name}…"));
        let job = cx.background_spawn({
            let (prog, done) = (prog.clone(), done.clone());
            async move { let r = togeda_video::make_playable_copy(&src, &dir, &prog); done.store(true, Ordering::Relaxed); r }
        });
        cx.spawn(async move |this, cx| {
            while !done.load(Ordering::Relaxed) {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                let p = f64::from_bits(prog.load(Ordering::Relaxed));
                if this.update(cx, |t, _| t.status(format!("Making a playable copy of {name}… {}%", (p * 100.0).round()))).is_err() { return; }
            }
            let r = job.await;
            let _ = this.update(cx, |t, cx| match r {
                Ok(copy) => t.take_video(copy, cx),
                Err(e) => t.status(format!("Couldn't make the copy: {e}")),
            });
        }).detach();
    }

    /// Delete Picture Track, after the sheet said yes: the picture leaves the project for everyone (the file stays).
    pub(in crate::app) fn delete_picture(&mut self, cx: &mut Context<Self>) {
        if self.needs_picture(cx).is_none() || self.picture_locked("removing it", cx) { return; }
        self.write("Delete Picture Track", cx, |e| e.set_video(None, None));
        self.remount_picture(false, cx);
        self.status("The picture track is gone; your audio stays as it is");
    }

    /// Lock Picture on or off: Spot Video, the frame rate, new cuts and Delete wait while it is on. Shared.
    pub(in crate::app) fn toggle_picture_lock(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.needs_picture(cx) else { return };
        let on = !f.locked;
        self.write(if on { "Lock Picture" } else { "Unlock Picture" }, cx, |e| e.set_video_locked(on));
        self.status(if on { "The picture is locked: it can't be moved or re-timed until it is unlocked" } else { "The picture is unlocked" });
        cx.notify();
    }

    // ---------- Spot Video, Set Picture Timecode, Offset for You ----------

    /// The start the sheet shows: a bar position.
    pub(in crate::app) fn spot_default(&self, cx: &App) -> Option<String> {
        let f = self.facts(cx)?;
        let tick = pm::beat_of_secs(&f.song, f.at) * project::PPQ;
        Some(editor_core::timefmt::pos(f.song.tempo.as_ref()?, tick))
    }
    /// Spot Video…: where the picture's first frame plays, a bar position or a time. The guide track's clips move with
    /// it, in the same Undo step.
    pub(in crate::app) fn spot_video(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let f = self.needs_picture(cx).ok_or("This project has no picture.")?;
        if self.picture_locked("Spot Video", cx) { return Err("The picture is locked.".into()); }
        let map = f.song.tempo.as_ref().ok_or("The project has no tempo.")?;
        let secs = pe::parse_spot(text, map, f.song.rate).ok_or_else(|| format!("Couldn't read “{}”. Type a position such as 3.1.1, or a time such as 0:04.5.", text.trim()))?;
        let shift = (tick_at(&f.song, secs) - tick_at(&f.song, f.at)).round();
        let guide = f.song.picture.guide.clone();
        self.write("Spot Video", cx, |e| {
            let moves: Vec<project::edit::clips::Move> = match (&guide, shift != 0.0) {
                (Some(g), true) => f.song.clips.iter().filter(|c| &c.span.t == g).map(|c| project::edit::clips::Move { id: c.id.clone(), span: project::types::Span { s: (c.span.s + shift).max(0.0), ..c.span.clone() }, lane: None }).collect(),
                _ => vec![],
            };
            e.set_video_at(secs);
            if !moves.is_empty() { e.place_clips(moves, false); }
        });
        self.status(format!("The picture starts at {}", editor_core::timefmt::time(secs)));
        cx.notify();
        Ok(())
    }

    pub(in crate::app) fn picture_tc_default(&self, cx: &App) -> Option<String> {
        let f = self.facts(cx)?;
        Some(frames_to_tc(f.tc, f.rate))
    }
    /// Set Picture Timecode…: the picture's first frame is this timecode. Nothing moves.
    pub(in crate::app) fn set_picture_tc(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let f = self.needs_picture(cx).ok_or("This project has no picture.")?;
        if self.picture_locked("Set Picture Timecode", cx) { return Err("The picture is locked.".into()); }
        let frames = tc_to_frames(text, f.rate).ok_or_else(|| format!("Type a timecode such as {}.", frames_to_tc(f.tc, f.rate)))?;
        self.write("Set Picture Timecode", cx, |e| e.set_video_tc(frames));
        self.status(format!("The picture's first frame is {}", frames_to_tc(frames, f.rate)));
        cx.notify();
        Ok(())
    }

    pub(in crate::app) fn offset_default(&self, cx: &App) -> String {
        let n = self.picture.as_ref().map_or_else(|| Person::load().offset, |p| p.read(cx).person().offset);
        if n.fract() == 0.0 { format!("{}", n as i64) } else { format!("{n}") }
    }
    /// Offset for You…: frames, positive shows the picture later. Only this person's window; no edit moves.
    pub(in crate::app) fn set_offset(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let n = pe::parse_offset(text).ok_or("Type a number of frames, such as 2 or -1.")?;
        self.change_person(|p| p.offset = n, cx);
        self.status(format!("The picture shows {} frame{} {}", n.abs(), if n.abs() == 1.0 { "" } else { "s" }, if n > 0.0 { "later for you" } else if n < 0.0 { "earlier for you" } else { "as the project has it" }));
        Ok(())
    }

    // ---------- head and tail pops ----------

    pub(in crate::app) fn pops_default(&self, cx: &App) -> Option<(String, String)> {
        let f = self.facts(cx)?;
        let last = f.tc + (f.video["dur"].as_f64().unwrap_or(0.0) * f.rate.fps).round().max(1.0) - 1.0;
        Some((frames_to_tc(pe::default_ffoa(f.tc, last, f.rate), f.rate), frames_to_tc(last, f.rate)))
    }
    /// Add Head and Tail Pops…: one frame of 1 kHz two seconds before FFOA (the 2-pop) and two seconds after LFOA, on a
    /// track of their own, with sections at FFOA and LFOA; then the 2-pop is checked against the picture's flash.
    pub(in crate::app) fn add_pops(&mut self, ffoa: &str, lfoa: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let f = self.needs_picture(cx).ok_or("This project has no picture.")?;
        if f.song.picture.pops.is_some() { return Err("The project has pops already: delete their track first.".into()); }
        let plan = pe::plan_pops(f.tc, f.at, f.rate, ffoa, lfoa)?;
        let dir = std::env::temp_dir().join(format!("togeda-pops-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let wav = dir.join("2-Pop.wav");
        std::fs::write(&wav, pe::pop_wav(if f.song.rate > 0.0 { f.song.rate } else { 48000.0 }, f.rate.fps)).map_err(|e| e.to_string())?;
        let (at0, tc0, fps0, video0) = (f.at, f.tc, f.rate.fps, f.video.clone());
        self.ingest_files(vec![wav], move |t, sounds, cx| {
            let s = sounds[0].clone();
            // Another request, or Spot Video, may have finished while the sound was read.
            let Some(cur) = t.facts(cx) else { return t.status("The picture was removed while the pops were made: choose Add Head and Tail Pops again") };
            if cur.song.picture.pops.is_some() { return t.status("The project has pops already: delete their track first."); }
            // The plan was made from this cut, timecode and frame rate: any of them changed means other frames.
            if cur.at != at0 || cur.tc != tc0 || cur.rate.fps != fps0 || cur.video != video0 { return t.status("The picture changed while the pops were made: choose Add Head and Tail Pops again"); }
            // Seconds to ticks on the tempo map as it is now.
            let (head, tail) = (tick_at(&cur.song, plan.head), tick_at(&cur.song, plan.tail));
            let marks = [(tick_at(&cur.song, plan.ffoa), "FFOA"), (tick_at(&cur.song, plan.lfoa), "LFOA")];
            t.write("Add Head and Tail Pops", cx, |e| {
                let now = e.song();
                let guide = now.picture.guide.clone();
                let track = e.add_track("Pops", None, guide.as_deref());
                if let (None, Some(first)) = (&guide, now.tracks.first()) { e.move_track(&track, Some(&first.id)); }
                e.add_file(&s.hash, "2-Pop", s.frames, None, false);
                let ids: Vec<String> = [(head, "2-Pop"), (tail, "Tail Pop")].iter().map(|(tk, n)| e.add_clip(NewClip::audio(&track, *tk, &s.hash, s.frames, n), false)).collect();
                e.set_clips_spot(&ids);
                for (tk, n) in marks { if !now.markers.iter().any(|m| m.tick == tk) { e.add_marker(tk, n); } }
                e.set_video_pops(&track);
            });
            t.status("The 2-pop and tail pop are on the Pops track, with sections at FFOA and LFOA");
            if !t.picture_on { t.toggle_picture(cx); }
            cx.notify();
        }, cx);
        Ok(())
    }

    /// Check 2-Pop Sync: the picture's flash next to the head pop, frame for frame (the picture's bar says it).
    pub(in crate::app) fn check_pops_now(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.needs_picture(cx) else { return };
        if f.song.picture.pops.is_none() { return self.status("There's no 2-pop to check. Choose Add Head and Tail Pops… first."); }
        if !self.picture_on { self.toggle_picture(cx); } // showing it checks
        else { self.check_pop(cx); }
        self.status("Checking the 2-pop against the picture's flash…");
        cx.notify();
    }

    // ---------- sections, guide audio ----------

    /// Sections from Cut Marks: a section at each cut, in the selected time when there is one, named Shot 1, Shot 2…
    pub(in crate::app) fn sections_from_cuts(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.needs_picture(cx) else { return };
        let cuts = f.song.picture.cuts.clone();
        if cuts.is_empty() { return self.status("There are no cut marks yet: they are found when a video is added"); }
        let range = self.range(cx).map(|r| (r.s, r.e));
        let have: Vec<f64> = f.song.markers.iter().map(|m| pm::secs_of_beat(&f.song, m.tick / project::PPQ)).collect();
        let within = range.map(|(s, e)| (pm::secs_of_beat(&f.song, s / project::PPQ), pm::secs_of_beat(&f.song, e / project::PPQ)));
        let add = pe::shots(&cuts, f.at, within, &have);
        if add.is_empty() { return self.status(if range.is_some() { "There's no cut mark without a section in the selected time" } else { "Every cut mark already has a section" }.to_string()); }
        let n = add.len();
        let song = f.song.clone();
        self.write("Sections from Cut Marks", cx, |e| for (t, name) in &add { e.add_marker(tick_at(&song, *t), name); });
        self.status(format!("{n} section{}, one at each cut mark{}, named after the shots", if n == 1 { "" } else { "s" }, if range.is_some() { " in the selected time" } else { "" }));
        cx.notify();
    }

    /// Add Guide Audio from Video: the video's own sound as a new first track, lined up with the picture; it moves
    /// with Spot Video.
    pub(in crate::app) fn add_guide(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.needs_picture(cx) else { return };
        if f.song.picture.guide.is_some() { return self.status("This cut's sound is on a track already"); }
        let Some(doc) = self.doc.clone() else { return };
        let Some((path, _)) = self.picture_target(cx) else { return self.status("The video isn't in the project's Picture folder") };
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Guide".into());
        let dir = doc.read(cx).folder().join("Picture");
        let wav = std::env::temp_dir().join(format!("togeda-guide-{}", std::process::id())).join(format!("{stem}.wav"));
        let _ = dir;
        self.status("Reading the video's sound…");
        let job = cx.background_spawn({
            let wav = wav.clone();
            async move { std::fs::create_dir_all(wav.parent().unwrap()).map_err(|e| e.to_string())?; togeda_video::export_sound(&path, &wav).map_err(|e| e.to_string()) }
        });
        let id = f.video["id"].clone();
        cx.spawn(async move |this, cx| {
            let r = job.await;
            let _ = this.update(cx, |t, cx| match r {
                Err(e) => t.status(format!("Couldn't read the video's sound: {e}")),
                Ok(()) => t.ingest_files(vec![wav], move |t, sounds, cx| {
                    let s = sounds[0].clone();
                    // The picture may have changed cuts while the sound was read.
                    let Some(cur) = t.facts(cx).filter(|f| f.video["id"] == id) else { return t.status("The picture changed while its sound was read: choose Add Guide Audio from Video again") };
                    if cur.song.picture.guide.is_some() { return t.status("This cut's sound is on a track already"); }
                    let tick = tick_at(&cur.song, cur.at); // where the picture is now, not where it was when the sound was asked for
                    t.write("Add Guide Audio from Video", cx, |e| {
                        let first = e.song().tracks.first().map(|x| x.id.clone());
                        let track = e.add_track(&s.name, None, None);
                        if let Some(first) = first { e.move_track(&track, Some(&first)); }
                        e.add_file(&s.hash, &s.name, s.frames, None, false);
                        let c = e.add_clip(NewClip::audio(&track, tick, &s.hash, s.frames, &s.name), false);
                        e.set_clips_spot(&[c]);
                        e.set_video_guide(&track);
                    });
                    t.status(format!("{} is the first track. It moves with Spot Video", s.name));
                    cx.notify();
                }, cx),
            });
        }).detach();
    }
}

/// The two files hold the same bytes (read in blocks, so a long video isn't held in memory).
fn same_bytes(a: &std::path::Path, b: &std::path::Path) -> bool {
    use std::io::Read;
    let (Ok(mut x), Ok(mut y)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    if x.metadata().map(|m| m.len()).ok() != y.metadata().map(|m| m.len()).ok() { return false; }
    let (mut p, mut q) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let n = match x.read(&mut p) { Ok(n) => n, Err(_) => return false };
        if n == 0 { return true; }
        if y.read_exact(&mut q[..n]).is_err() || p[..n] != q[..n] { return false; }
    }
}

/// The picture's own window (Keep Picture on Top): the same view the dock shows, filling it.
struct PictureTop { pv: Entity<crate::picture::PictureView> }
impl Render for PictureTop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().ui_type().flex().justify_center().bg(theme::c(theme::EDGE)).child(self.pv.clone())
    }
}

/// `name` in `dir`, or "stem 2.ext", "stem 3.ext"… when a file already has it (the app never writes over one).
fn free_name(dir: &std::path::Path, name: &str) -> String {
    project::util::free_path(dir, name).file_name().map_or_else(|| name.to_string(), |n| n.to_string_lossy().into_owned())
}

/// Uploads Share Copy's file as a video blob of `project` and waits until the server has checked it; its size.
async fn upload_copy(client: &applink::Client, site: &editor_core::share::Site, project: &str, hash: &str, path: &std::path::Path, step: &std::sync::Mutex<String>) -> Result<u64, String> {
    use sync::api::{ClaimAnswer, FileClaim};
    let net = editor_core::share::Net::of(site, editor_core::share::credentials(client, site));
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let claim = FileClaim { name: Some("picture.mp4".into()), kind: Some("video".into()), ..FileClaim::audio(hash.to_string(), size as i64) };
    let answers = net.api.blobs_check(project, &[claim]).await.map_err(|e| e.to_string())?;
    match answers.get(hash) {
        Some(ClaimAnswer::Have) => {}
        Some(ClaimAnswer::Upload { upload, token, multipart, part_size, .. }) => {
            net.edge.upload(upload, token, *multipart, *part_size, path, size).await.map_err(|e| e.to_string())?;
            net.api.blobs_complete(hash, upload, Some(token)).await.map_err(|e| e.to_string())?;
        }
        Some(ClaimAnswer::Refused { reason }) => return Err(format!("Togeda didn't take it: {reason}")),
        None => return Err("Togeda didn't answer for it".into()),
    }
    *step.lock().unwrap() = "Checking the picture's copy…".into();
    let hashes = [hash.to_string()];
    for _ in 0..600 {
        let s = net.api.blob_status(project, &hashes).await.map_err(|e| e.to_string())?;
        match s.get(hash).map(|b| b.state.as_str()) {
            Some("ready") => return Ok(size),
            Some("invalid" | "failed") => return Err(s[hash].error.clone().unwrap_or_else(|| "the server couldn't read the copy".into())),
            _ => {}
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    Err("the server took too long to check the copy".into())
}
