//! The picture track's row under the ruler (web ui/Picture.tsx PictureRow, canvas.ts drawPicture, pictureEdit.ts
//! menu and rulerTc): the header (the cut playing, the file, its rate and size, where it starts, the last play's late
//! frames, the 2-pop line, the guide audio; Show, Lock, this person's offset and Sync), the filmstrip with the cut
//! marks, and the timecode along the ruler's play strip. A click on the filmstrip shows that frame; a right-click on the
//! row, or a click on the file's name, opens the track's menu. Geometry: `picture_row`; painting: `draw_picture.rs`.
use super::{Timeline, header_w, RULER_H};
use crate::commands;
use crate::edit;
use crate::filmstrip::Filmstrip;
use crate::kit::menu::MenuItem;
use crate::picture_mount as pm;
use crate::picture_row::{self as pr, Part};
use gpui::{App, Context, Point, Pixels, RenderImage, Window};
use std::rc::Rc;
use std::sync::Arc;

/// How a header line looks.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Look { #[default] Dim, Warn, Add }

/// The Sync box: in time, off by some frames (red), or nothing to say (stopped, outside the picture).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sync { In, Off, None }

/// The row as the overlay paints it; x in the canvas's points.
#[derive(Clone, Default)]
pub struct PictureOv {
    pub h: f32,
    pub cut: String,
    pub name: String,
    pub info: String,
    /// The third line: the rate, size and start timecode, or what needs a look (a late play, the 2-pop, not here).
    pub line3: (String, Look, Option<Part>),
    /// The picture track is the picked track (D2): its header and lane a step lighter, as a track's.
    pub picked: bool,
    pub show: bool,
    pub lock: bool,
    pub offset: String,
    pub sync: Option<(String, Sync)>,
    /// The picture's first and last frames, the cut marks.
    pub s_x: f32,
    pub e_x: f32,
    pub cuts_x: Vec<f32>,
    /// When the picture isn't on this computer: what to do, over the strip.
    pub text: Option<String>,
    /// The filmstrip's tiles: x and the picture (None while it's made), each `tile_w` wide.
    pub tiles: Vec<(f32, Option<Arc<RenderImage>>)>,
    pub tile_w: f32,
    /// The picture's whole-minute ticks on the ruler (x), no labels (D1).
    pub tc: Vec<f32>,
    /// The picture's chat: its messages and whether one is new to this person.
    pub chat: (usize, bool),
}

/// The filmstrip's reader, for the video (id and file) it was opened on.
#[derive(Default)]
pub struct StripState {
    key: String,
    strip: Option<Rc<Filmstrip>>,
    /// Pictures to drop from the GPU's atlas next frame (a closed strip's).
    gone: Vec<Arc<RenderImage>>,
    /// The strip's count of made pictures when the overlay last read it: one made since needs another frame.
    seen: std::cell::Cell<u64>,
    /// What the strip last asked the reader for (a hash of the reader, the view, the tiles' size and frames): asked
    /// again only when it changes, not every frame.
    asked: std::cell::Cell<u64>,
}

impl Timeline {
    /// Whether (x, y) of the canvas is on the picture track's row.
    pub(super) fn in_picture(&self, y: f32) -> bool { self.notes.pic_h > 0.0 && (RULER_H..RULER_H + self.notes.pic_h).contains(&y) }

    /// Each frame: the row's height, the filmstrip's reader for the project's video (opened again for a new cut, a
    /// file linked later), pictures let go dropped from the GPU, and another frame while pictures are being made.
    pub(super) fn picture_row_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let facts = self.facts(cx);
        self.notes.pic_h = facts.as_ref().map_or(0.0, |_| pr::H);
        let key = facts.as_ref().map_or_else(String::new, |f| format!("{}|{}|{}", f.video["id"], f.video["name"], self.picture_path.as_ref().map_or(String::new(), |p| p.display().to_string())));
        if key != self.film.key {
            if let Some(s) = self.film.strip.take() { self.film.gone.extend(s.take_all()); }
            self.film.key = key;
            self.film.strip = facts.as_ref().and_then(|f| self.open_strip(f, cx)).map(Rc::new);
        }
        for img in std::mem::take(&mut self.film.gone) { let _ = window.drop_image(img); }
        if let Some(s) = &self.film.strip { for img in s.take_gone() { let _ = window.drop_image(img); } }
    }
    /// After the overlay asked for the tiles in view: draw again while any is being made.
    /// For the shots glance: shown tiles with no picture of their own yet, and pictures made in all.
    pub(in crate::app) fn film_glance(&self) -> (usize, u64) { self.film.strip.as_ref().map_or((0, 0), |s| (s.missing(), s.made_all())) }
    pub(super) fn picture_row_after(&self, window: &mut Window) {
        if self.film.strip.as_ref().is_some_and(|s| s.busy() || s.made_count() != self.film.seen.get()) { window.request_animation_frame(); }
    }

    /// The filmstrip's own reader on the picture's file (not the window's), or None when it isn't here.
    fn open_strip(&self, f: &super::timeline_picture::Facts, cx: &App) -> Option<Filmstrip> {
        let d = self.doc.as_ref()?.read(cx);
        // A picture made of code draws in a web view: its strip stays empty rather than open a second one.
        if f.video["code"].is_string() { return None; }
        let src = match editor_core::to_share::cut_of(&d.song) {
            Some(c) => pm::open_cut(&c, &d.folder()).ok()?,
            None => {
                let name = f.video["name"].as_str().map(str::to_string);
                let path = pm::find_picture(&d.folder(), name.as_deref())?;
                pm::open_source(&path).ok()?
            }
        };
        Some(Filmstrip::new(src))
    }

    /// The header's third line (a track's "+ Add Plug-in" line): what needs a look first (not on this computer, the last
    /// play's late frames, the 2-pop), else the rate, size and where the picture starts. Starts and the guide audio
    /// moved to the track's menu (Leo 2026-12-05, "do recs" A).
    fn picture_line3(&self, cx: &App) -> (String, Look, Option<Part>) {
        let Some(f) = self.facts(cx) else { return (String::new(), Look::Dim, None) };
        let here = self.film.strip.is_some() || self.picture_path.is_some();
        if !here && !f.video["code"].is_string() { return ("Not on this computer yet".to_string(), Look::Add, None); }
        if let Some(pv) = &self.picture {
            let v = pv.read(cx);
            if let Some((late, from)) = v.last_pass().filter(|p| p.0 > 0) {
                let at = v.model().info().timecode(v.model().info().index_at((from - v.model().offset - v.model().shift).max(0.0)));
                return (format!("Last play: {late} frame{} late, from {at}", if late == 1 { "" } else { "s" }), Look::Warn, Some(Part::Pass));
            }
            if let Some(p) = v.pop().filter(|p| !p.ok) { return (p.text.clone(), Look::Warn, Some(Part::Pops)); }
        }
        let (w, h) = (f.video["w"].as_f64().unwrap_or(0.0), f.video["h"].as_f64().unwrap_or(0.0));
        let tc = crate::panels::timecode::frames_to_tc(f.tc, f.rate);
        (format!("{} · {}×{} · {tc}", editor_core::panels::timecode::rate_label(f.rate), w as i64, h as i64), Look::Dim, Some(Part::Rate))
    }

    /// The cut playing ("v12", "Cut 2") and the list of cuts with it: (id, label, file name, playing).
    pub(in crate::app) fn picture_cuts(&self, cx: &App) -> Vec<(String, String, String, bool)> {
        let Some(f) = self.facts(cx) else { return vec![] };
        let now = f.video["id"].as_str().unwrap_or("").to_string();
        let mut list: Vec<serde_json::Value> = f.song.picture.versions.iter().map(|x| x["v"].clone()).collect();
        if !list.iter().any(|v| v["id"] == f.video["id"]) { list.push(f.video.clone()); }
        list.iter().enumerate().map(|(i, v)| {
            let name = v["name"].as_str().unwrap_or("").to_string();
            let id = v["id"].as_str().unwrap_or("").to_string();
            (id.clone(), editor_core::picture_conform::version_label(&name, i), name, id == now)
        }).collect()
    }

    /// The row for the overlay: the header's words, the strip's tiles in view and the ruler's timecode.
    pub(super) fn picture_ov(&self, cx: &App) -> Option<PictureOv> {
        let f = self.facts(cx)?;
        let song = &f.song;
        let line3 = self.picture_line3(cx);
        let h = pr::H;
        let (lx, (_, _, aw, _)) = (self.view.lanes_x(), self.area.get());
        let right = if aw > 0.0 { aw } else { 4000.0 };
        let x_of_beat = |b: f64| lx + ((b - self.view.x_beats) * self.view.ppb) as f32;
        let beat_at_x = |x: f32| self.view.x_beats + (x - lx) as f64 / self.view.ppb;
        let x_of_secs = |s: f64| x_of_beat(pm::beat_of_secs(song, s));
        let dur = f.video["dur"].as_f64().unwrap_or(0.0).max(0.0);
        let (s_x, e_x) = (x_of_secs(f.at), x_of_secs(f.at + dur));
        let cut = self.picture_cuts(cx).into_iter().find(|c| c.3).map(|c| c.1).unwrap_or_default();
        let (w, hgt) = (f.video["w"].as_f64().unwrap_or(0.0), f.video["h"].as_f64().unwrap_or(0.0));
        let aspect = if w > 0.0 && hgt > 0.0 { (w / hgt) as f32 } else { 16.0 / 9.0 };
        let strip_h = h - 2.0 * pr::PAD - crate::kit::theme::LINE_W;
        let tile_w = (strip_h * aspect).max(16.0);
        let fps = f.rate.fps.max(1.0);
        let tiles = match &self.film.strip {
            // Nothing until the timeline knows its width: a guessed one asked for tiles that never showed.
            Some(s) if aw > 0.0 => {
                // Read before asking, so a picture made meanwhile shows as new to `picture_row_after`.
                self.film.seen.set(s.made_count());
                let dpr = self.dpr.max(1.0);
                let (dw, dh) = (((tile_w - 1.0) * dpr).round().max(1.0) as u32, (strip_h * dpr).round().max(1.0) as u32);
                // The strip's tiles for a view (its left beat and zoom) between two x's of the lanes.
                let strip_at = |x_beats: f64, ppb: f64, left: f32, right: f32| {
                    let x_of = |b: f64| lx + ((b - x_beats) * ppb) as f32;
                    let (s_x, e_x) = (x_of(pm::beat_of_secs(song, f.at)), x_of(pm::beat_of_secs(song, f.at + dur)));
                    let frame = |x: f32| ((pm::secs_of_beat(song, x_beats + (x - lx) as f64 / ppb) - f.at) * fps + 1e-3).floor() as i64;
                    // Half a tile's span in seconds: how far a picture may be from its tile's frame.
                    let tol = (tile_w as f64 / ppb) * 0.5 * 60.0 / song.bpm.max(1.0);
                    let x_of_frame = |fr: i64| x_of(pm::beat_of_secs(song, f.at + fr as f64 / fps));
                    pr::frame_tiles(s_x, e_x, left, right, tile_w, frame, x_of_frame).into_iter().map(move |(x, fr)| (x, fr, tol)).collect::<Vec<_>>()
                };
                let shown = strip_at(self.view.x_beats, self.view.ppb, lx, right);
                let span = shown.windows(2).map(|w| w[1].1 - w[0].1).max().unwrap_or(1).max(1);
                let mut h = std::collections::hash_map::DefaultHasher::new();
                {
                    use std::hash::{Hash, Hasher};
                    // The reader itself (a new cut or file opens a new one with nothing asked) and every tile's frame
                    // and tolerance (the picture's start, frame rate and the tempo map move them at the same zoom).
                    (Rc::as_ptr(s) as usize, self.view.x_beats.to_bits(), self.view.ppb.to_bits(), lx.to_bits(), right.to_bits(), dw, dh).hash(&mut h);
                    for &(x, fr, tol) in &shown { (x.to_bits(), fr, tol.to_bits()).hash(&mut h); }
                    let key = h.finish();
                    if self.film.asked.replace(key) != key {
                        let mid = (lx + right) / 2.0;
                        let mut first: Vec<_> = shown.iter().map(|&(x, fr, tol)| ((x + tile_w / 2.0 - mid).abs(), (s.key(fr, dw, dh), tol))).collect();
                        first.sort_by(|a, b| a.0.total_cmp(&b.0));
                        // Read ahead while idle: one zoom step in and out (as = and - would go), then a screen each side.
                        let wide = right - lx;
                        let zin = self.key_zoom(crate::nav::ZOOM_KEY);
                        let zout = self.key_zoom(1.0 / crate::nav::ZOOM_KEY);
                        let near = |v: &[(f32, i64, f64)]| { let mut v: Vec<_> = v.iter().map(|&(x, fr, tol)| ((x + tile_w / 2.0 - mid).abs(), (s.key(fr, dw, dh), tol))).collect(); v.sort_by(|a, b| a.0.total_cmp(&b.0)); v.into_iter().map(|p| p.1) };
                        let next_page = strip_at(self.view.x_beats, self.view.ppb, right, right + wide).into_iter().map(|(_, fr, tol)| (s.key(fr, dw, dh), tol));
                        let page_before = strip_at(self.view.x_beats, self.view.ppb, lx - wide, lx).into_iter().rev().map(|(_, fr, tol)| (s.key(fr, dw, dh), tol));
                        let zooms = near(&strip_at(zin.x_beats, zin.ppb, lx, right)).chain(near(&strip_at(zout.x_beats, zout.ppb, lx, right)));
                        // While playing the view turns to the next page: that one first, so it isn't grey when it
                        // comes (Leo 2026-12-08, "when played and super zoomed picture track is bad"); else zooms first.
                        let ahead: Vec<_> = if self.want_playing { next_page.chain(zooms).chain(page_before).collect() } else { zooms.chain(next_page).chain(page_before).collect() };
                        s.ask(first.into_iter().map(|p| p.1).collect(), ahead);
                    }
                }
                // A tile with no picture yet shows the nearest made one at its place (the zoom before's), not grey.
                shown.into_iter().map(|(x, fr, _)| { let k = s.key(fr, dw, dh); (x, s.thumb(k).or_else(|| s.nearby(k, span))) }).collect()
            }
            _ => vec![],
        };
        let here = self.film.strip.is_some() || self.picture_path.is_some() || f.video["code"].is_string();
        let user = self.doc.as_ref().map(|d| d.read(cx).user.clone()).unwrap_or_default();
        let by = f.video["by"].as_str().unwrap_or("");
        let text = (!here).then(|| pr::not_here_text(f.video["name"].as_str().unwrap_or("The video"), by == user, by, None));
        // The ruler's ticks: whole minutes of the picture's clock, at least 96 px apart.
        let (t0, t1) = (pm::secs_of_beat(song, beat_at_x(lx).max(0.0)), pm::secs_of_beat(song, beat_at_x(right)));
        let min = pm::secs_of_beat(song, beat_at_x(lx + 96.0).max(0.0)) - t0;
        let tc = pr::ruler_ticks(t0, t1, min.max(1e-3), f.at, f.tc, f.rate).into_iter().map(x_of_secs).collect();
        let (show, offset, sync) = match &self.picture {
            Some(pv) if self.picture_on => {
                let v = pv.read(cx);
                let sync = match v.sync() {
                    Some(0) => ("Sync".to_string(), Sync::In),
                    Some(n) => (format!("{}{}", if n < 0 { "−" } else { "+" }, n.abs()), Sync::Off),
                    None => ("Sync".to_string(), Sync::None),
                };
                (true, pr::offset_text(v.person().offset), Some(sync))
            }
            _ => (false, pr::offset_text(editor_core::picture_edit::Person::load().offset), None),
        };
        Some(PictureOv {
            h, cut, name: f.video["name"].as_str().unwrap_or("").to_string(),
            info: format!("{} · {}×{}", editor_core::panels::timecode::rate_label(f.rate), w as i64, hgt as i64),
            line3, show, lock: f.locked, picked: self.doc.as_ref().is_some_and(|d| d.read(cx).picture_picked), offset, sync, s_x, e_x,
            cuts_x: pm::cut_secs(song).into_iter().map(x_of_secs).collect(),
            text, tiles, tile_w, tc,
            chat: self.doc.as_ref().and_then(|d| d.read(cx).chat_counts().get(editor_core::chat::PICTURE).copied()).unwrap_or((0, false)),
        })
    }

    fn picture_parts(&self, cx: &App) -> (f32, Option<Part>) {
        let cut = self.picture_cuts(cx).into_iter().find(|c| c.3).map(|c| c.1).unwrap_or_default();
        (pr::cut_w(&cut), self.picture_line3(cx).2)
    }

    /// A press on the row: the header's parts, else the filmstrip (the playhead to that frame).
    pub(super) fn picture_down(&mut self, x: f32, y: f32, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if x < header_w() {
            let (cw, l3) = self.picture_parts(cx);
            match pr::part_at(x, y - RULER_H, cw, l3) {
                Some(Part::Cut) => self.pop_menu(true, at, window, cx),
                Some(Part::Name) => self.pop_menu(false, at, window, cx),
                Some(Part::Rate) => self.pop_rates(at, window, cx),
                Some(Part::Chat) => if let Some(d) = self.doc.clone() { d.update(cx, |d, cx| d.show_chat_for(editor_core::chat::PICTURE.into(), "the picture".into(), cx)); },
                Some(Part::Show) => self.toggle_picture(cx),
                Some(Part::Lock) => self.toggle_picture_lock(cx),
                Some(Part::Offset) => window.dispatch_action(Box::new(commands::PictureOffset), cx),
                Some(Part::Pops) => self.check_pops_now(cx),
                Some(Part::Pass) => {
                    let from = self.picture.as_ref().and_then(|p| p.read(cx).last_pass()).map(|p| p.1);
                    if let Some(s) = from { self.go_to_secs(s, cx); }
                }
                Some(Part::Sync) | None => {}
            }
            // Any press on the header picks the picture track (D2), as a press on a track's header picks it.
            if let Some(d) = self.doc.clone() { d.update(cx, |d, cx| d.pick_picture(cx)); }
            return cx.notify();
        }
        if x < self.view.lanes_x() { return; }
        // A click on the filmstrip shows that frame (pictureEdit: locate(snap(tick))); the only lane that moves the playhead.
        let beat = (self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0);
        let beat = if self.tb.grid.on { edit::snap(beat, self.grid_step()) } else { beat };
        self.relocate(beat);
        cx.notify();
    }

    /// A right-click on the row: the track's menu.
    pub(super) fn picture_context(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.pop_menu(false, at, window, cx);
    }

    /// The words for the info bar over the row.
    pub(super) fn picture_words(&self, x: f32, y: f32, cx: &App) -> String {
        if x < header_w() {
            let (cw, l3) = self.picture_parts(cx);
            return match pr::part_at(x, y - RULER_H, cw, l3) {
                Some(Part::Cut) => "The cut playing. Earlier cuts stay here with their cut marks.".into(),
                Some(Part::Name) => "The picture's file: click for the picture track's menu".into(),
                Some(Part::Chat) => "Chat on the picture: its frame pins and comments, and the box asks about the picture · the number counts them, blue when one is new".into(),
                Some(Part::Rate) => if self.facts(cx).is_some_and(|f| f.locked) { "The picture's frame rate, size and start timecode (locked)".into() } else { "The picture's frame rate, size and start timecode: click to change the rate".into() },
                Some(Part::Show) => "The picture window (Option+V)".into(),
                Some(Part::Lock) => if self.facts(cx).is_some_and(|f| f.locked) { "Locked for everyone: Spot Video, Frame Rate, new cuts and removing the track wait until it's unlocked".into() } else { "Lock the picture for everyone, so it can't be moved or re-timed by mistake".into() },
                Some(Part::Offset) => "Your picture offset in frames. Positive shows the picture later, for a screen that runs early. Only for you.".into(),
                Some(Part::Sync) => "Sync: red with the frames when the picture falls behind (−) or runs ahead (+) of the sound".into(),
                Some(Part::Pass) => "Frames the picture dropped or fell behind in the last play. Click to go where it started.".into(),
                Some(Part::Pops) => "The head pop against the picture's 2-pop flash. Click to check again.".into(),
                None => "Picture track: right-click for its menu".into(),
            };
        }
        let Some(f) = self.facts(cx) else { return String::new() };
        let beat = (self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0);
        let secs = pm::secs_of_beat(&f.song, beat);
        format!("Picture {}: click to see this frame · right-click for the picture track's menu", crate::panels::timecode::tc_at(f.tc, f.at, f.rate, secs))
    }

    fn pop_menu(&mut self, cut: bool, at: Point<Pixels>, _window: &mut Window, cx: &mut Context<Self>) {
        self.ctx_menu = Some(super::timeline_menu::CtxMenu { at, what: super::timeline_menu::Ctx::Picture { cut }, drop: None });
        cx.notify();
    }

    /// The rate line's menu: the frame rates, the picture's checked.
    fn pop_rates(&mut self, at: Point<Pixels>, _window: &mut Window, cx: &mut Context<Self>) {
        self.ctx_menu = Some(super::timeline_menu::CtxMenu { at, what: super::timeline_menu::Ctx::Rates, drop: None });
        cx.notify();
    }

    /// The frame rates (the toolbar's Frame Rate field until 2026-12-02), the picture's checked.
    pub(super) fn rate_items(&self, cx: &Context<Self>) -> Vec<MenuItem> {
        use editor_core::panels::timecode::{RATES, rate_id};
        let Some(f) = self.facts(cx) else { return vec![] };
        let now = rate_id(f.rate);
        RATES.iter().map(|(id, label, r)| {
            let me = cx.entity().downgrade();
            let r = (r.fps, r.df);
            MenuItem::new(*label, move |_, cx| { me.update(cx, |t, cx| { t.write("Frame Rate", cx, |e| e.set_video_rate(r)); cx.notify(); }).ok(); })
                .checked(*id == now).disabled(f.locked)
        }).collect()
    }

    /// The cut chip's menu: each cut (the playing one checked) and Add New Cut….
    pub(super) fn cut_items(&self, cx: &Context<Self>) -> Vec<MenuItem> {
        let me = cx.entity().downgrade();
        let locked = self.facts(cx).is_some_and(|f| f.locked);
        let mut items: Vec<MenuItem> = self.picture_cuts(cx).into_iter().map(|(id, label, name, playing)| {
            let me = me.clone();
            MenuItem::new(format!("{label} · {name}"), move |_, cx| { let id = id.clone(); me.update(cx, |t, cx| t.use_cut(&id, cx)).ok(); }).checked(playing).disabled(locked && !playing)
        }).collect();
        items.push(MenuItem::Divider);
        items.push(MenuItem::new("Add New Cut…", |w, cx| w.dispatch_action(Box::new(commands::NewCut), cx)).disabled(locked));
        items
    }

    /// Plays another cut, with its own cut marks and shared copy (pictureEdit.ts useVersion).
    pub(in crate::app) fn use_cut(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.facts(cx).is_some_and(|f| f.video["id"] == id) { return; }
        if self.facts(cx).is_some_and(|f| f.locked) { return self.status("The picture is locked, so switching cuts waits until it's unlocked. Choose Lock Picture in File › Picture to unlock it."); }
        let id = id.to_string();
        self.write("Picture Cut", cx, |e| e.use_video_version(&id));
        self.remount_picture(self.picture_on, cx);
    }

    /// The picture track's menu (pictureEdit.ts menu): the window, going to cut marks, the cuts, Compare and Conform,
    /// Spot Video, Lock, sharing and Delete.
    pub(super) fn picture_menu(&self, cx: &Context<Self>) -> Vec<MenuItem> {
        let me = cx.entity().downgrade();
        let shown = self.picture_on;
        let docked = self.picture.as_ref().is_some_and(|p| p.read(cx).docked());
        let f = self.facts(cx);
        let locked = f.as_ref().is_some_and(|f| f.locked);
        let shared = f.as_ref().is_some_and(|f| f.song.picture.copy.is_some());
        let dispatch = |a: fn() -> Box<dyn gpui::Action>| move |w: &mut Window, cx: &mut App| w.dispatch_action(a(), cx);
        let m1 = me.clone();
        let m2 = me.clone();
        let m3 = me.clone();
        let m4 = me.clone();
        let m5 = me.clone();
        let start = f.as_ref().map_or("Start Timecode…".to_string(), |f| format!("Start Timecode {}…", crate::panels::timecode::frames_to_tc(f.tc, f.rate)));
        let here = self.film.strip.is_some() || self.picture_path.is_some();
        let guide = match f.as_ref().and_then(|f| f.song.picture.guide.as_ref().and_then(|g| f.song.tracks.iter().find(|t| &t.id == g)).map(|t| t.name.clone())) {
            Some(n) => MenuItem::new(format!("Guide Audio: {n}"), |_, _| {}).disabled(true),
            None => MenuItem::new("Add Guide Audio", move |_, cx| { m5.update(cx, |t, cx| t.add_guide(cx)).ok(); })
                .disabled(!here || f.as_ref().is_none_or(|f| !f.video["code"].is_null())),
        };
        vec![
            MenuItem::new(if shown { "Hide Picture Window" } else { "Show Picture Window" }, move |_, cx| { m1.update(cx, |t, cx| t.toggle_picture(cx)).ok(); }).command_key("Show Picture Window"),
            MenuItem::new(if docked { "Float Picture Window" } else { "Dock in Detail View" }, move |_, cx| { m2.update(cx, |t, cx| t.dock_picture(!docked, cx)).ok(); }),
            MenuItem::Divider,
            MenuItem::new("Go to Next Cut Mark", move |_, cx| { m3.update(cx, |t, cx| t.go_to_cut(true, cx)).ok(); }).command_key("Next Cut Mark"),
            MenuItem::new("Go to Previous Cut Mark", move |_, cx| { m4.update(cx, |t, cx| t.go_to_cut(false, cx)).ok(); }).command_key("Previous Cut Mark"),
            MenuItem::Divider,
            MenuItem::sub("Picture Cut", self.cut_items(cx)),
            MenuItem::sub("Frame Rate", self.rate_items(cx)),
            MenuItem::new("Compare with Earlier Cut and Conform…", dispatch(|| Box::new(commands::CompareCuts))).disabled(self.picture_cuts(cx).len() < 2),
            MenuItem::new("Spot Video…", dispatch(|| Box::new(commands::SpotVideo))).disabled(locked),
            MenuItem::new("Lock Picture", dispatch(|| Box::new(commands::LockPicture))).checked(locked),
            MenuItem::Divider,
            // The header's old Starts and Guide Audio lines (Leo 2026-12-05, "do recs" A).
            MenuItem::new(start, dispatch(|| Box::new(commands::SetStartTimecode))),
            guide,
            if shared { MenuItem::new("Stop Sharing the Picture…", dispatch(|| Box::new(commands::StopSharingPicture))) } else { MenuItem::new("Share Picture Copy…", dispatch(|| Box::new(commands::SharePicture))) },
            MenuItem::Divider,
            MenuItem::new("Delete Picture Track…", dispatch(|| Box::new(commands::DeletePicture))).disabled(locked),
        ]
    }

    /// Dock in Detail View or Float Picture Window: the window shows either way.
    pub(in crate::app) fn dock_picture(&mut self, dock: bool, cx: &mut Context<Self>) {
        if !self.picture_on { self.toggle_picture(cx); }
        self.change_person(|p| p.dock = dock, cx);
        cx.notify();
    }
}

