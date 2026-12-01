//! Clip View's waveform with its warp markers (web ui/ClipEditor.tsx, Live's moves; docs/guide/07-warping.md).
//! The pane shows the whole clip, left edge to right edge, and a warped clip's markers as small handles with a line
//! down: double-click the waveform adds one where it plays now, drag a marker to move where that source frame plays
//! (the audio stretches around it), drag the waveform between markers to move the nearest one, Delete or a
//! double-click on a marker removes it; a new marker snaps to a detected hit (faint ticks) within 8 px; the right-click menu deletes one or clears them all. A drag snaps to the grid
//! (Shift: free). Each gesture is one named Undo step through `Editor::set_warp_markers`. The
//! geometry and the next marker lists are `editor_core::warp_view`; this file wires the mouse and paints.
use super::state::Doc;
use crate::kit::menu::{self, MenuItem};
use crate::kit::{theme, toggle};
use editor_core::warp_view::{self as wv, Geo};
use gpui::{
    Bounds, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    TextAlign, WeakEntity, Window, canvas, div, fill, point, prelude::*, px, size,
};
use crate::clipprops as cp;
use project::edit::is_warped;
use project::tempo::{WarpMap, WarpMarker};
use project::types::Clip;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const FLAG_W: f32 = 8.0;
const FLAG_H: f32 = 10.0;
const COL_STEP: f32 = 2.0;

/// A marker being dragged: its index, the beat it had and where the pointer started (pane px).
#[derive(Clone, Copy, Debug)]
struct Drag { i: usize, beat: f64, x0: f32, moved: bool }

pub struct WavePane {
    doc: Entity<Doc>,
    clip: Option<String>,
    peaks: Arc<Mutex<HashMap<String, project::Peaks>>>,
    focus: FocusHandle,
    /// The pane's left, top, width, height in window px (set while painting).
    placed: Rc<Cell<(f32, f32, f32, f32)>>,
    /// The picked marker's source frame (Delete removes it).
    picked: Option<f64>,
    drag: Option<Drag>,
    /// The markers as the drag has them so far; the clip's own until it ends.
    draft: Option<Vec<WarpMarker>>,
    /// The markers a drag started from: a drag ends unwritten if they change under it (an edit brought in).
    base: Option<Vec<WarpMarker>>,
    /// The pointer is over a marker's handle (resize cursor).
    over: bool,
    /// The app, which finds each file's hits (source frames), once per file.
    live: Option<crate::panels::audio::LiveOf>,
    hits: HashMap<String, Arc<Vec<f64>>>,
    asked: HashSet<String>,
}

/// What a gesture needs of the clip, read once.
struct Ctx { clip: Arc<Clip>, rate: f64, bpm: f64, src: f64 }

impl WavePane {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        cx.observe(&doc, |this, _, cx| { this.want_hits(cx); cx.notify(); }).detach();
        WavePane { doc, clip: None, peaks: Arc::default(), focus: cx.focus_handle(), placed: Rc::default(), picked: None, drag: None, draft: None, base: None, over: false, live: None, hits: HashMap::new(), asked: HashSet::new() }
    }
    pub fn set_live(&mut self, live: crate::panels::audio::LiveOf, cx: &mut Context<Self>) { self.live = Some(live); self.want_hits(cx); }
    /// Asks the app for the shown warped clip's hits once (never blocks; no hits yet draws and snaps as before).
    fn want_hits(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.ctx(cx) else { return };
        let Some(blob) = c.clip.blob.clone() else { return };
        if !is_warped(&c.clip) || self.asked.contains(&blob) { return; }
        let Some(live) = self.live.as_ref().and_then(|l| l(cx)) else { return };
        self.asked.insert(blob.clone());
        // The app finds hits at 48 kHz; spans and markers count the song's frames.
        let k = c.rate / project::edit::cutting::RATE;
        cx.spawn(async move |this, cx| {
            let found = live.analysis(vec![blob.clone()]).await;
            let _ = this.update(cx, |t, cx| match found {
                Ok(f) => { if let Some(a) = f.get(&blob) { t.hits.insert(blob, Arc::new(a.0.iter().map(|f| f * k).collect())); cx.notify(); } }
                Err(_) => { t.asked.remove(&blob); }
            });
        }).detach();
    }
    fn hits_of(&self, clip: &Clip) -> Arc<Vec<f64>> { clip.blob.as_ref().and_then(|b| self.hits.get(b)).cloned().unwrap_or_default() }
    pub fn set_peaks(&mut self, peaks: Arc<Mutex<HashMap<String, project::Peaks>>>) { self.peaks = peaks; }
    pub fn set_clip(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.clip != id { self.clip = id; self.picked = None; self.drag = None; self.draft = None; self.want_hits(cx); cx.notify(); }
    }

    fn ctx(&self, cx: &gpui::App) -> Option<Ctx> {
        let id = self.clip.as_ref()?;
        let d = self.doc.read(cx);
        let clip = d.song.clips.iter().find(|c| &c.id == id).cloned()?;
        let rate = if d.song.rate > 0.0 { d.song.rate } else { 48000.0 };
        let bpm = d.song.tempo.as_ref().map_or(120.0, |m| m.bpm_at(clip.span.s));
        let src = clip.blob.as_ref().and_then(|h| self.peaks.lock().unwrap().get(h).map(|pk| pk.frames as f64 * rate / pk.rate.max(1) as f64)).unwrap_or(f64::INFINITY);
        Some(Ctx { clip, rate, bpm, src })
    }
    /// A position in the pane, from a window position.
    fn local(&self, p: gpui::Point<Pixels>) -> (f32, f32) {
        let (x, y, ..) = self.placed.get();
        (f32::from(p.x) - x, f32::from(p.y) - y)
    }
    fn width(&self) -> f32 { self.placed.get().2.max(1.0) }

    fn write(&mut self, name: &str, id: &str, next: Vec<WarpMarker>, src: f64, cx: &mut Context<Self>) {
        let id = id.to_string();
        let src = src.is_finite().then_some(src);
        self.doc.update(cx, |d, cx| d.write(name, cx, move |e| e.set_warp_markers(&id, &next, src)));
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(c) = self.ctx(cx) else { return };
        if !is_warped(&c.clip) { return; }
        let wb = c.clip.wb.unwrap_or(c.bpm);
        let map = WarpMap::new(&c.clip.wm, wb, c.rate);
        let g = Geo::of(&map, &c.clip.span, self.width());
        let (x, _) = self.local(ev.position);
        let xs: Vec<f32> = c.clip.wm.iter().map(|m| g.x_of_beat(m.b)).collect();
        let id = c.clip.id.clone();
        if let Some(i) = wv::hit_marker(&xs, x) {
            if ev.click_count >= 2 {
                self.picked = None;
                self.write("Delete Warp Marker", &id, wv::removed(&c.clip.wm, i), c.src, cx);
            } else {
                self.picked = Some(c.clip.wm[i].f);
                self.drag = Some(Drag { i, beat: c.clip.wm[i].b, x0: x, moved: false });
                self.base = Some(c.clip.wm.clone());
            }
        } else if ev.click_count >= 2 {
            let f = wv::snap_to_hit(&self.hits_of(&c.clip), &g, &map, &c.clip.span, x);
            if let Some(next) = wv::added(&c.clip.wm, &map, &c.clip.span, f, c.src) {
                self.picked = Some(f.round());
                self.write("Add Warp Marker", &id, next, c.src, cx);
            }
        } else if let Some(i) = wv::nearest(&xs, x) {
            // Between markers: the waveform moves the nearest one.
            self.picked = Some(c.clip.wm[i].f);
            self.drag = Some(Drag { i, beat: c.clip.wm[i].b, x0: x, moved: false });
            self.base = Some(c.clip.wm.clone());
        } else {
            self.picked = None;
        }
        cx.notify();
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.drag else { return self.hover(ev, cx) };
        let Some(c) = self.ctx(cx) else { return };
        if self.base.as_ref() != Some(&c.clip.wm) { self.drag = None; self.draft = None; self.base = None; return cx.notify(); }
        let (x, _) = self.local(ev.position);
        if !d.moved && (x - d.x0).abs() < 2.0 { return; }
        let wb = c.clip.wb.unwrap_or(c.bpm);
        let map = WarpMap::new(&c.clip.wm, wb, c.rate);
        let g = Geo::of(&map, &c.clip.span, self.width());
        let want = d.beat + (x - d.x0) as f64 / g.ppb();
        let want = wv::snap_beat(want, editor_core::edit::grid_step(g.ppb()), ev.modifiers.shift);
        let b = wv::clamp_beat(&c.clip.wm, d.i, want, c.bpm, c.rate);
        self.draft = Some(wv::moved(&c.clip.wm, d.i, b));
        self.drag = Some(Drag { moved: true, ..d });
        cx.notify();
    }

    /// The resize cursor shows over a marker's line.
    fn hover(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let over = self.ctx(cx).filter(|c| is_warped(&c.clip)).is_some_and(|c| {
            let map = WarpMap::new(&c.clip.wm, c.clip.wb.unwrap_or(c.bpm), c.rate);
            let g = Geo::of(&map, &c.clip.span, self.width());
            let xs: Vec<f32> = c.clip.wm.iter().map(|m| g.x_of_beat(m.b)).collect();
            wv::hit_marker(&xs, self.local(ev.position).0).is_some()
        });
        if over != self.over { self.over = over; cx.notify(); }
    }

    /// Right-click: Delete Warp Marker (on one), Add Warp Marker (elsewhere), Clear Warp Markers.
    fn context(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(c) = self.ctx(cx) else { return };
        if !is_warped(&c.clip) || !menu::native(cx) { return; }
        let map = WarpMap::new(&c.clip.wm, c.clip.wb.unwrap_or(c.bpm), c.rate);
        let g = Geo::of(&map, &c.clip.span, self.width());
        let (x, _) = self.local(ev.position);
        let xs: Vec<f32> = c.clip.wm.iter().map(|m| g.x_of_beat(m.b)).collect();
        let (id, src) = (c.clip.id.clone(), c.src);
        let me: WeakEntity<Self> = cx.entity().downgrade();
        let base = c.clip.wm.clone();
        let run = move |name: &'static str, next: Vec<WarpMarker>| {
            let (me, id, base) = (me.clone(), id.clone(), base.clone());
            move |_: &mut Window, cx: &mut gpui::App| {
                me.update(cx, |p, cx| {
                    // Markers changed while the menu was open (an edit brought in): do nothing rather than undo it.
                    if p.doc.read(cx).song.clips.iter().find(|c| c.id == id).is_none_or(|c| c.wm != base) { return; }
                    p.picked = None;
                    p.write(name, &id, next.clone(), src, cx);
                    cx.notify();
                }).ok();
            }
        };
        let first = match wv::hit_marker(&xs, x) {
            Some(i) => MenuItem::new("Delete Warp Marker", run("Delete Warp Marker", wv::removed(&c.clip.wm, i))),
            None => match wv::added(&c.clip.wm, &map, &c.clip.span, wv::snap_to_hit(&self.hits_of(&c.clip), &g, &map, &c.clip.span, x), c.src) {
                Some(next) => MenuItem::new("Add Warp Marker", run("Add Warp Marker", next)),
                None => MenuItem::new("Add Warp Marker", |_, _| {}).disabled(true),
            },
        };
        let clear = MenuItem::new("Clear Warp Markers", run("Clear Warp Markers", vec![])).disabled(c.clip.wm.is_empty());
        menu::pop(vec![first, MenuItem::Divider, clear], ev.position, window, cx, |_, _| {});
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (drag, draft, base) = (self.drag.take(), self.draft.take(), self.base.take());
        let (Some(d), Some(next), Some(c)) = (drag, draft, self.ctx(cx)) else { return cx.notify() };
        if base.as_ref() == Some(&c.clip.wm) && d.moved && next != c.clip.wm { let id = c.clip.id.clone(); self.write("Move Warp Marker", &id, next, c.src, cx); }
        cx.notify();
    }

    fn key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match ev.keystroke.key.as_str() {
            "delete" | "backspace" => {
                let (Some(c), Some(f)) = (self.ctx(cx), self.picked) else { return };
                let Some(i) = c.clip.wm.iter().position(|m| m.f == f) else { return };
                self.picked = None;
                (self.drag, self.draft, self.base) = (None, None, None); // releasing must not put it back
                let id = c.clip.id.clone();
                self.write("Delete Warp Marker", &id, wv::removed(&c.clip.wm, i), c.src, cx);
                cx.stop_propagation();
            }
            "escape" if self.drag.is_some() => { (self.drag, self.draft, self.base) = (None, None, None); cx.notify(); cx.stop_propagation(); }
            _ => {}
        }
    }
}

/// Everything one frame paints.
struct Frame {
    clip: Arc<Clip>,
    wm: Vec<WarpMarker>,
    picked: Option<f64>,
    rate: f64,
    bpm: f64,
    warped: bool,
    peaks: Arc<Mutex<HashMap<String, project::Peaks>>>,
    hits: Arc<Vec<f64>>,
    /// The clip's color (its own, else its track's), its gain, and the tempo map the ruler's bar lines come from.
    color: u32,
    gain_db: f64,
    tempo: Option<project::tempo::TempoMap>,
}

const RULER: f32 = 22.0; // the bar numbers' strip on top (the web's RULER)
const FLAG_ROW_H: f32 = 16.0;

fn paint(f: &Frame, b: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let quad = |window: &mut Window, x: f32, y: f32, qw: f32, qh: f32, c: gpui::Hsla| {
        window.paint_quad(fill(Bounds::new(point(px(ox + x), px(oy + y)), size(px(qw.max(0.0)), px(qh.max(0.0)))), c));
    };
    let wb = f.clip.wb.unwrap_or(f.bpm);
    // Unwarped, the clip plays at its own speed whatever markers it keeps for later.
    let none: &[WarpMarker] = &[];
    let committed = WarpMap::new(if f.warped { &f.clip.wm } else { none }, wb, f.rate);
    let g = Geo::of(&committed, &f.clip.span, w);
    let map = WarpMap::new(if f.warped { &f.wm } else { none }, wb, f.rate);
    let col = theme::c(f.color);
    let ink = theme::c(theme::PAGE);
    // The ruler: bar numbers, then the clip in its color below (the web's look D), as the old Clip View drew it.
    quad(window, 0.0, 0.0, w, RULER, theme::c(theme::FILL_2));
    quad(window, 0.0, RULER - 1.0, w, 1.0, theme::c(theme::EDGE));
    let marks = f.tempo.as_ref().map(|m| wv::bar_marks(m, f.clip.span.s, f.clip.end_tick, w, 40.0)).unwrap_or_default();
    for (x, bar) in marks {
        quad(window, x.round(), 0.0, 1.0, RULER, theme::c(theme::FILL_3));
        toggle::text(window, cx, &bar.to_string(), ox + x.round() + 4.0, oy + 5.0, theme::T_XS, theme::c(theme::FG_2), TextAlign::Left, false);
    }
    let (top, bottom) = (RULER + 4.0, h - 4.0);
    quad(window, 0.0, RULER, w, h - RULER, gpui::Hsla { a: 0.85, ..col });
    // Beat lines, once they are at least a few px apart.
    if g.ppb() >= 12.0 {
        let mut beat = g.b0.ceil();
        while g.x_of_beat(beat) < w {
            quad(window, g.x_of_beat(beat), RULER, 1.0, h - RULER, gpui::Hsla { a: 0.12, ..ink });
            beat += 1.0;
        }
    }
    let mid = (top + bottom) * 0.5;
    let amp = (bottom - top) * 0.5;
    let peaks = f.peaks.lock().unwrap();
    let pk = f.clip.blob.as_ref().and_then(|k| peaks.get(k));
    match pk {
        Some(pk) => {
            let k = pk.rate as f64 / f.rate;
            let n = (w / COL_STEP).ceil() as usize;
            let gain = 10f64.powf(f.gain_db / 20.0) as f32;
            for i in 0..n {
                let x = i as f32 * COL_STEP;
                let (a, z) = (g.frame_at(&map, x), g.frame_at(&map, x + COL_STEP));
                let (lo, hi) = (a.min(z).max(0.0), a.max(z).max(0.0));
                let (mn, mx) = pk.columns((lo * k) as u64, ((hi - lo) * k).max(1.0), 1)[0];
                let (mn, mx) = ((mn * gain).max(-1.0), (mx * gain).min(1.0));
                quad(window, x, mid - mx * amp, COL_STEP - 0.5, ((mx - mn) * amp).max(1.0), gpui::Hsla { a: 0.85, ..ink });
            }
        }
        // Peaks still loading (or no audio): the clip's color as it is, with the words, as the web drew it.
        None => toggle::text(window, cx, if f.clip.blob.is_some() { "Loading audio…" } else { "No audio" }, ox + w * 0.5, oy + mid - 6.0, theme::T_SM, ink, TextAlign::Center, false),
    }
    drop(peaks);
    // Clip gain: a dashed line and its value.
    let gy = (bottom - ((f.gain_db.clamp(cp::GAIN_MIN, cp::GAIN_MAX) - cp::GAIN_MIN) / (cp::GAIN_MAX - cp::GAIN_MIN)) as f32 * (bottom - top)).round();
    let mut x = 0.0;
    while x < w { quad(window, x, gy, 4.0f32.min(w - x), 1.0, gpui::Hsla { a: 0.7, ..theme::c(theme::FG) }); x += 7.0; }
    let label = format!("Gain {}{:.1} dB", if f.gain_db > 0.0 { "+" } else if f.gain_db < 0.0 { "−" } else { "" }, f.gain_db.abs());
    let ly = (gy - 18.0).clamp(top + 2.0, bottom - 16.0);
    quad(window, 8.0, ly, 6.0 * label.chars().count() as f32 + 10.0, 15.0, gpui::Hsla { a: 0.85, ..theme::c(theme::PAGE) });
    toggle::text(window, cx, &label, ox + 13.0, oy + ly + 2.0, theme::T_XS, theme::c(theme::FG), TextAlign::Left, false);
    // S and E flags on the ruler: where the clip starts and ends.
    for (fx, t) in [(0.0, "S"), (w - 16.0, "E")] {
        quad(window, fx, 4.0, 16.0, FLAG_ROW_H, col);
        toggle::text(window, cx, t, ox + fx + 8.0, oy + 7.0, theme::T_XS, ink, TextAlign::Center, true);
    }
    // Detected hits, faint ticks along the top (the web's grey ticks): where a double-click snaps a new marker.
    for &hf in f.hits.iter().filter(|h| **h >= f.clip.span.o && **h < f.clip.span.o + f.clip.span.n) {
        let x = g.x_of_frame(&map, hf).round();
        if (0.0..w).contains(&x) { quad(window, x, RULER, 1.0, 6.0, theme::c(theme::FG_3)); }
    }
    // Markers: a line down and a small handle on top, the yellow of problems and warnings, bright when picked.
    for m in &f.wm {
        let x = g.x_of_frame(&map, m.f).round();
        if !(-FLAG_W..=w + FLAG_W).contains(&x) { continue; }
        let a = if f.picked == Some(m.f) { 1.0 } else { 0.75 };
        let c = gpui::Hsla { a, ..theme::c(theme::WARNING) };
        quad(window, x, RULER + 12.0, 1.0, h - RULER - 12.0, c);
        quad(window, x, RULER, FLAG_W, FLAG_H, c);
    }
}

impl Render for WavePane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let base = div()
            .id("clip-wave")
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .bg(theme::c(theme::SUNK))
            .border_l_1()
            .border_color(theme::c(theme::FILL_2));
        let Some(c) = self.ctx(cx) else { return base.into_any_element() };
        let warped = is_warped(&c.clip);
        let hits = self.hits_of(&c.clip);
        let (color, tempo) = {
            let d = self.doc.read(cx);
            let track = d.song.tracks.iter().find(|t| t.id == c.clip.span.t);
            (project::PALETTE[c.clip.color.or(track.map(|t| t.color)).unwrap_or(0).rem_euclid(12) as usize], d.song.tempo.clone())
        };
        let gain_db = c.clip.gain_db;
        let frame = Frame {
            color, gain_db, tempo,
            wm: self.draft.clone().unwrap_or_else(|| c.clip.wm.clone()),
            clip: c.clip, picked: self.picked, rate: c.rate, bpm: c.bpm, warped, peaks: self.peaks.clone(), hits,
        };
        let placed = self.placed.clone();
        base
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::context))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .when(self.drag.is_some() || self.over, |d| d.cursor_ew_resize())
            .child(
                canvas(
                    move |b: Bounds<Pixels>, _, _| { placed.set((f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))); },
                    move |b, _, window, cx| paint(&frame, b, window, cx),
                )
                .size_full(),
            )
            .into_any_element()
    }
}
