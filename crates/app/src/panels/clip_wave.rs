//! Clip View's waveform with its warp markers (web ui/ClipEditor.tsx, Live's moves; docs/guide/07-warping.md).
//! The pane shows the whole clip, left edge to right edge, until zoomed: Cmd+scroll or Option+scroll zooms at the
//! pointer, scroll moves along, a drag down or up on the bar numbers zooms (sideways moves along) and a double-click
//! on them shows the whole clip again. Zoomed out past the clip, the rest of its file shows dimmed, and the S and E
//! flags on the ruler drag the clip's start and end (Live's Start and End markers; an edge trim, the audio staying put). Dragging across the waveform selects time on the clip (the arrangement's
//! selection, so Delete, Split, Cut and Copy act on it). A warped clip's markers show as small handles with a line
//! down: double-click the waveform adds one where it plays now, drag a marker to move where that source frame plays
//! (the audio stretches around it), drag in the handles' strip between markers to move the nearest one, Delete or a
//! double-click on a marker removes it; a new marker snaps to a detected hit (faint ticks) within 8 px; the right-click menu deletes one or clears them all. A drag snaps to the grid
//! (Cmd: free). Live's moves too: a press on a hit with no marker makes one there and drags it, Shift-drag on a marker
//! slides the audio under it (the marker keeps its beat), Cmd+I adds one where the selected time starts. Each gesture is one named Undo step through `Editor::set_warp_markers`. The
//! geometry and the next marker lists are `editor_core::warp_view`; this file wires the mouse and paints.
use super::state::Doc;
use crate::kit::menu::{self, MenuItem};
use crate::kit::{theme, toggle};
use editor_core::gain_env as ge;
use editor_core::warp_view::{self as wv, Geo};
use gpui::{
    Bounds, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    ScrollDelta, ScrollEvent, TextAlign, WeakEntity, Window, canvas, div, fill, point, prelude::*, px, size,
};
use crate::clipprops as cp;
use project::edit::is_warped;
use project::tempo::{WarpMap, WarpMarker};
use project::types::Clip;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

const FLAG_W: f32 = crate::kit::theme::P_FLAG_W;
const FLAG_H: f32 = crate::kit::theme::P_FLAG_H;
const COL_STEP: f32 = 2.0;

/// A marker being dragged: its index, the beat it had and where the pointer started (pane px).
#[derive(Clone, Copy, Debug)]
struct Drag { i: usize, beat: f64, x0: f32, moved: bool, slide: bool }

/// What a press on the waveform grabbed besides a warp marker: a gain point, the gain line, a fade's handle or its
/// curve diamond (with the shape's value when the press began).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind { Pt(usize), Line, Fade(bool), Curve(bool, f64) }
#[derive(Clone, Copy, Debug)]
struct Grab { kind: Kind, x0: f32, y0: f32, moved: bool, gain0: f64 }

/// What a press in the waveform took hold of, so the Clip View's row shows that task (pick 9).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WaveTook { Gain, Warp }

pub struct WavePane {
    /// A gain or fade gesture in progress and what it has so far (the clip's own until it ends).
    grab: Option<Grab>,
    draft_gp: Option<Vec<ge::Pt>>,
    draft_gain: Option<f64>,
    /// The clip's gain and points when the gesture began: it ends unwritten if they change under it (an edit brought in).
    gbase: Option<(f64, Vec<ge::Pt>)>,
    draft_fades: Option<cp::Fades>,
    /// The picked gain point (Delete removes it).
    pt: Option<usize>,
    doc: Entity<Doc>,
    clip: Option<String>,
    peaks: crate::PeakStore,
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
    /// The pointer is over what drags up and down (the gain line, a gain point, a fade's curve diamond): the up-down
    /// cursor there, not the left-right one (#844).
    over_ns: bool,
    /// The app, which finds each file's hits (source frames), once per file.
    live: Option<crate::panels::audio::LiveOf>,
    hits: HashMap<String, Arc<Vec<f64>>>,
    asked: HashSet<String>,
    /// Zoomed in: the part of which clip shows (None: the whole clip).
    view: Option<(String, wv::View)>,
    /// A drag on the bar numbers (zoom) from pane (x, y) on the view it began with, or across the waveform (time).
    ruler: Option<(f32, f32, Geo)>,
    sweep: Option<(f32, bool)>,
    /// The S or E flag being dragged (Live's Start and End): which, where the press began, where the pointer is now.
    edge: Option<(bool, f32, Option<f32>)>,
    /// The right-click menu: where it opened (window px) and the press in pane px, its rows made from there.
    menu: Option<(gpui::Point<Pixels>, f32, f32)>,
    /// The mix, whose transport places the playhead while the song plays.
    mix: Entity<crate::mixer::Mix>,
    /// The view's first beat at the last press: a drag the edge scrolls reads its press point where it is now.
    press_b0: f64,
    /// A drag held at the pane's edge scrolls a zoomed view along (as the timeline's): the pointer (window px, past the
    /// pane too) and its keys, whether the frame steps run, and the last step's time.
    edge_ptr: Option<(gpui::Point<Pixels>, gpui::Modifiers)>,
    edge_ticking: bool,
    edge_at: Option<std::time::Instant>,
}

/// What a gesture needs of the clip, read once.
struct Ctx { clip: Arc<Clip>, rate: f64, bpm: f64, src: f64 }

impl gpui::EventEmitter<WaveTook> for WavePane {}

impl WavePane {
    pub fn new(doc: Entity<Doc>, mix: Entity<crate::mixer::Mix>, cx: &mut Context<Self>) -> Self {
        cx.observe(&doc, |this, _, cx| { this.want_hits(cx); cx.notify(); }).detach();
        // A gain point, fade or warp marker dragged: Esc leaves the clip as it was.
        crate::drags::watch(cx, |w: &WavePane, _| w.grab.is_some() || w.drag.is_some() || w.edge.is_some(), |w, _| {
            w.edge = None;
            (w.grab, w.draft_gp, w.draft_gain, w.draft_fades, w.gbase) = (None, None, None, None, None);
            (w.drag, w.draft, w.base) = (None, None, None);
        });
        WavePane { grab: None, draft_gp: None, draft_gain: None, gbase: None, draft_fades: None, pt: None, doc, clip: None, peaks: Arc::default(), focus: cx.focus_handle(), placed: Rc::default(), picked: None, drag: None, draft: None, base: None, over: false, over_ns: false, live: None, hits: HashMap::new(), asked: HashSet::new(), view: None, ruler: None, sweep: None, edge: None, menu: None, press_b0: 0.0, edge_ptr: None, edge_ticking: false, edge_at: None, mix }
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
    /// The detected hit (source frame) within 4 px of x with no marker on it: Live's grey marker.
    fn hit_under(&self, c: &Ctx, g: &Geo, map: &WarpMap, x: f32) -> Option<f64> {
        let hits = self.hits_of(&c.clip);
        let f = hits.iter().copied().filter(|f| (g.x_of_frame(map, *f) - x).abs() <= 4.0).min_by(|a, b| (g.x_of_frame(map, *a) - x).abs().total_cmp(&(g.x_of_frame(map, *b) - x).abs()))?;
        (!c.clip.wm.iter().any(|m| (m.f - f).abs() < 1.0)).then_some(f)
    }
    fn hits_of(&self, clip: &Clip) -> Arc<Vec<f64>> { clip.blob.as_ref().and_then(|b| self.hits.get(b)).cloned().unwrap_or_default() }
    pub fn set_peaks(&mut self, peaks: crate::PeakStore) { self.peaks = peaks; }
    pub fn set_clip(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.clip != id { self.clip = id; self.pt = None; (self.grab, self.draft_gp, self.draft_gain, self.draft_fades, self.gbase) = (None, None, None, None, None); self.picked = None; self.drag = None; self.draft = None; self.want_hits(cx); cx.notify(); }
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


    /// The pane's geometry for a clip (the waveform runs from `top` to `bottom`).
    fn lay<'a>(&self, c: &'a Ctx) -> (WarpMap<'a>, Geo, f32, f32) {
        let wb = c.clip.wb.unwrap_or(c.bpm);
        let none: &[WarpMarker] = &[];
        let map = WarpMap::new(if is_warped(&c.clip) { &c.clip.wm } else { none }, wb, c.rate);
        let g = self.geo(c, &map);
        (map, g, RULER + 4.0, self.placed.get().3 - 4.0)
    }
    /// The zoom on show for this clip.
    fn view_of(&self, c: &Ctx) -> Option<wv::View> { self.view.as_ref().filter(|v| v.0 == c.clip.id).map(|v| v.1) }
    /// The pane's geometry: the whole clip, or the part zoomed in on.
    fn geo(&self, c: &Ctx, map: &WarpMap) -> Geo { Geo::of(map, &c.clip.span, self.width()).within(self.view_of(c)) }
    /// How far the pane can zoom out (Live's Clip View): the whole file, past the clip's edges, for an audio clip
    /// whose file length is known; else the clip itself.
    fn whole(&self, c: &Ctx, map: &WarpMap) -> Geo {
        let span = Geo::of(map, &c.clip.span, self.width());
        if !c.src.is_finite() || c.clip.midi { return span; }
        let file = Geo::of(map, &project::types::Span { o: 0.0, n: c.src, ..c.clip.span.clone() }, self.width());
        let (b0, e) = (file.b0.min(span.b0), (file.b0 + file.beats).max(span.b0 + span.beats));
        Geo { w: self.width(), b0, beats: e - b0 }
    }
    /// A zoom zoomed all the way out shows the whole file (None stays the clip itself, as a double-click asks).
    fn fit(&self, c: &Ctx, map: &WarpMap, whole: &Geo, v: Option<wv::View>) -> Option<wv::View> {
        let span = Geo::of(map, &c.clip.span, self.width());
        v.or_else(|| (whole.beats > span.beats + 1e-6).then_some(wv::View { b0: whole.b0, beats: whole.beats }))
    }
    /// The S or E flag under (x, y) on the ruler: Some(true) for Start.
    fn flag_at(&self, c: &Ctx, x: f32, y: f32) -> Option<bool> {
        if c.clip.midi || c.clip.lock || !(FLAG_Y..FLAG_Y + FLAG_ROW_H).contains(&y) { return None; }
        let (map, g, ..) = self.lay(c);
        let sp = &c.clip.span;
        let (sx, ex) = (g.x_of_frame(&map, sp.o), g.x_of_frame(&map, sp.o + sp.n) - 16.0);
        if (sx..sx + 16.0).contains(&x) { return Some(true); }
        if (ex..ex + 16.0).contains(&x) { return Some(false); }
        None
    }
    /// Where the clip's start or end goes with its flag at pane x, in ticks, on the grid unless `free`; the
    /// audio stays where it plays (as an edge trim on the timeline).
    fn edge_tick(&self, c: &Ctx, x: f32, free: bool, cx: &gpui::App) -> f64 {
        let (map, g, ..) = self.lay(c);
        let song = self.doc.read(cx).song.clone();
        let sp = &c.clip.span;
        let f = g.frame_at(&map, x).max(0.0).min(c.src);
        let d = f - sp.o;
        let t = sp.s + d.signum() * project::edit::src_to_ticks(&song, &c.clip, d.abs(), if d < 0.0 { f } else { sp.o });
        let step = editor_core::edit::grid_step(g.ppb()) * project::PPQ;
        if free || step.is_nan() || step <= 0.0 { t } else { (t / step).round() * step }
    }
    /// No closer than about 4 px a sample (web ClipEditor `view`).
    fn least(&self, c: &Ctx) -> f64 { self.width() as f64 / 4.0 * c.clip.wb.unwrap_or(c.bpm) / (60.0 * c.rate) }
    fn set_view(&mut self, c: &Ctx, v: Option<wv::View>, cx: &mut Context<Self>) {
        self.view = v.map(|v| (c.clip.id.clone(), v));
        cx.notify();
    }
    /// Cmd, Control or Option + scroll (or a pinch) zooms at the pointer; scroll moves a zoomed view along.
    fn wheel(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.ctx(cx) else { return };
        let d = match ev.delta { ScrollDelta::Pixels(p) => p, ScrollDelta::Lines(l) => point(px(l.x * 40.0), px(l.y * 40.0)) };
        let (dx, dy) = (f32::from(d.x), f32::from(d.y));
        let (map, g, ..) = self.lay(&c);
        let whole = self.whole(&c, &map);
        let (x, _) = self.local(ev.position);
        let v = if ev.modifiers.platform || ev.modifiers.control || ev.modifiers.alt {
            // As the timeline: exp(0.01) a pixel, a mouse notch (a line counts 33 px) 1.28x.
            let z = match ev.delta { ScrollDelta::Lines(l) => (if l.y != 0.0 { l.y } else { l.x }) as f64 * editor_core::keynav::ZOOM_LINE_PX, _ => (if dy != 0.0 { dy } else { dx }) as f64 };
            wv::zoom_at(&whole, &g, x, editor_core::keynav::wheel_zoom(z), self.least(&c))
        } else {
            if g.beats >= whole.beats - 1e-9 { return; }
            let along = if ev.modifiers.shift || dx == 0.0 { dy } else { dx };
            wv::scroll_by(&whole, &g, -along, self.least(&c))
        };
        let v = self.fit(&c, &map, &whole, v);
        self.set_view(&c, v, cx);
        cx.stop_propagation();
    }
    /// A trackpad pinch over the waveform zooms at the pointer, as Cmd+scroll does.
    fn pinch(&mut self, ev: &gpui::PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.ctx(cx) else { return };
        let (map, g, ..) = self.lay(&c);
        let whole = self.whole(&c, &map);
        let (x, _) = self.local(ev.position);
        let v = wv::zoom_at(&whole, &g, x, editor_core::keynav::pinch_zoom(ev.delta), self.least(&c));
        let v = self.fit(&c, &map, &whole, v);
        self.set_view(&c, v, cx);
        cx.stop_propagation();
    }
    /// A pane x as a project tick on the clip (the selection is the arrangement's), snapped to the grid unless `free`.
    fn tick_at(&self, c: &Ctx, x: f32, free: bool, cx: &gpui::App) -> f64 {
        let (map, g, ..) = self.lay(c);
        let song = self.doc.read(cx).song.clone();
        let sp = &c.clip.span;
        let t = sp.s + project::edit::src_to_ticks(&song, &c.clip, g.frame_at(&map, x) - sp.o, sp.o);
        let step = editor_core::edit::grid_step(g.ppb()) * project::PPQ;
        let t = if free || step.is_nan() || step <= 0.0 { t } else { (t / step).round() * step };
        t.clamp(sp.s, cp::end_tick(&song, &c.clip))
    }
    fn sweep_to(&mut self, c: &Ctx, x: f32, free: bool, cx: &mut Context<Self>) {
        let Some((x0, _)) = self.sweep else { return };
        let x0 = self.x_now(x0, &self.lay(c).1);
        let (a, b) = (self.tick_at(c, x0, free, cx), self.tick_at(c, x, free, cx));
        let r = (a.min(b) < a.max(b)).then(|| crate::ranges::TimeRange { s: a.min(b), e: a.max(b), tracks: vec![c.clip.span.t.clone()] });
        self.doc.update(cx, |d, cx| d.set_range(r, cx));
    }
    fn fades(&self, c: &Ctx) -> cp::Fades { cp::fades_of(&c.clip, c.src.is_finite().then_some(c.src)) }
    /// What the pointer at (x, y) would grab: fade handles, curve diamonds, gain points, then the gain line.
    fn grab_at(&self, c: &Ctx, x: f32, y: f32) -> Option<Kind> {
        let (map, g, top, bottom) = self.lay(c);
        let (sp, w) = (&c.clip.span, self.width());
        let f = self.fades(c);
        let (xin, xout) = (g.x_of_frame(&map, sp.o + f.fin), g.x_of_frame(&map, sp.o + sp.n - f.fout));
        let (xs0, xs1) = (g.x_of_frame(&map, sp.o).max(0.0), g.x_of_frame(&map, sp.o + sp.n).min(w));
        if (y - top).abs() <= 8.0 && (x - xin).abs() <= 8.0 { return Some(Kind::Fade(true)); }
        if (y - top).abs() <= 8.0 && (x - xout).abs() <= 8.0 { return Some(Kind::Fade(false)); }
        for (x0, x1, shape, fade_in) in [(xs0, xin, &f.sin, true), (xout, xs1, &f.sout, false)] {
            if x1 - x0 < 20.0 { continue; }
            let (dx, dy) = ge::diamond(x0, x1, shape, top, bottom);
            if (x - dx).abs() <= 7.0 && (y - dy).abs() <= 7.0 { return Some(Kind::Curve(fade_in, ge::bend_value(shape))); }
        }
        let pts: Vec<(f32, f32)> = c.clip.gp.iter().map(|p| (g.x_of_frame(&map, p.0), ge::y_of(ge::line_db(c.clip.gain_db, &c.clip.gp, p.0), top, bottom))).collect();
        if let Some(i) = ge::point_at(&pts, x, y) { return Some(Kind::Pt(i)); }
        let ly = ge::y_of(ge::line_db(c.clip.gain_db, &c.clip.gp, g.frame_at(&map, x)), top, bottom);
        if (xs0..=xs1).contains(&x) && (y - ly).abs() <= ge::LINE_PX { return Some(Kind::Line); }
        None
    }
    fn write_fields(&mut self, name: &str, id: &str, f: project::edit::ClipFields, cx: &mut Context<Self>) {
        let id = id.to_string();
        self.doc.update(cx, |d, cx| d.write(name, cx, move |e| e.set_clip(&id, f)));
    }
    fn grab_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(mut gb) = self.grab else { return };
        let Some(c) = self.ctx(cx) else { return };
        let (x, y) = self.local(ev.position);
        if !gb.moved && (x - gb.x0).abs() < 3.0 && (y - gb.y0).abs() < 3.0 { return; }
        gb.moved = true;
        let (map, g, top, bottom) = self.lay(&c);
        let sp = &c.clip.span;
        let at = g.frame_at(&map, x);
        let f = self.fades(&c);
        match gb.kind {
            Kind::Pt(i) if i < c.clip.gp.len() => {
                let d = ge::db_at(y, top, bottom);
                self.draft_gp = Some(ge::moved(c.clip.gain_db, &c.clip.gp, i, at, d, c.src));
                crate::info::drag(cx, &ge::drag_words(Some(d), None));
            }
            Kind::Line => {
                let g = ge::shifted(gb.gain0, gb.y0, y, top, bottom);
                self.draft_gain = Some(g);
                crate::info::drag(cx, &ge::drag_words(None, Some((g, !c.clip.gp.is_empty()))));
            }
            Kind::Fade(true) => self.draft_fades = Some(cp::Fades { fin: (at - sp.o).clamp(0.0, sp.n).min(sp.n - f.fout).round(), ..f }),
            Kind::Fade(false) => self.draft_fades = Some(cp::Fades { fout: (sp.o + sp.n - at).clamp(0.0, sp.n).min(sp.n - f.fin).round(), ..f }),
            Kind::Curve(fade_in, from) => {
                let _ = from;
                let s = ge::bend_shape(&if fade_in { f.sin.clone() } else { f.sout.clone() }, y - gb.y0, ev.modifiers.shift);
                self.draft_fades = Some(if fade_in { cp::Fades { sin: s, ..f } } else { cp::Fades { sout: s, ..f } });
            }
            _ => {}
        }
        self.grab = Some(gb);
        cx.notify();
    }
    /// A gain or fade gesture ends: a click on the line adds a point, a drag writes what it made, one Undo step.
    fn grab_up(&mut self, cx: &mut Context<Self>) {
        crate::info::drag(cx, "");
        let (gb, gp, gain, fades, base) = (self.grab.take(), self.draft_gp.take(), self.draft_gain.take(), self.draft_fades.take(), self.gbase.take());
        let (Some(gb), Some(c)) = (gb, self.ctx(cx)) else { return cx.notify() };
        let id = c.clip.id.clone();
        if !gb.moved {
            match gb.kind {
                Kind::Pt(i) => self.pt = Some(i),
                Kind::Line => {
                    let (map, g, ..) = self.lay(&c);
                    if let Some(next) = ge::added(c.clip.gain_db, &c.clip.gp, g.frame_at(&map, gb.x0)) {
                        self.pt = next.iter().position(|p| p.0 == g.frame_at(&map, gb.x0).round());
                        self.write_fields("Add Gain Point", &id, project::edit::ClipFields { gp: Some(next), ..Default::default() }, cx);
                    }
                }
                _ => {}
            }
            return cx.notify();
        }
        // Dropped when the line changed under the gesture (a collaborator's edit): theirs stays.
        let same = base.as_ref().is_none_or(|b| b.0 == c.clip.gain_db && b.1 == c.clip.gp);
        if !same && (gp.is_some() || gain.is_some()) { return cx.notify(); }
        if let Some(gp) = gp { self.write_fields("Move Gain Point", &id, project::edit::ClipFields { gp: Some(ge::tidy(&gp)), ..Default::default() }, cx); }
        else if let Some(db) = gain { self.write_fields("Clip Gain", &id, project::edit::ClipFields { gain_db: Some(db), ..Default::default() }, cx); }
        else if let Some(f) = fades {
            let name = match gb.kind { Kind::Fade(true) => "Fade In", Kind::Fade(false) => "Fade Out", _ => "Fade Shape" };
            self.write_fields(name, &id, project::edit::ClipFields { fades: Some(f.value()), ..Default::default() }, cx);
        }
        cx.notify();
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(c) = self.ctx(cx) else { return };
        let (x, y) = self.local(ev.position);
        self.press_b0 = self.lay(&c).1.b0;
        if let Some(kind) = self.grab_at(&c, x, y) {
            // A gain point goes with a double-click or an Option-click; otherwise the press starts a gesture.
            if let (Kind::Pt(i), true) = (kind, ev.click_count >= 2 || ev.modifiers.alt) {
                self.pt = None;
                let id = c.clip.id.clone();
                self.write_fields("Delete Gain Point", &id, project::edit::ClipFields { gp: Some(ge::removed(&c.clip.gp, i)), ..Default::default() }, cx);
            } else {
                self.grab = Some(Grab { kind, x0: x, y0: y, moved: false, gain0: c.clip.gain_db });
                self.gbase = Some((c.clip.gain_db, c.clip.gp.clone()));
                if !matches!(kind, Kind::Pt(_)) { self.pt = None; }
                cx.emit(WaveTook::Gain);
            }
            return cx.notify();
        }
        self.pt = None;
        // The S and E flags: a drag moves where the clip starts or ends (Live); the rest of the bar numbers zoom.
        if let Some(left) = self.flag_at(&c, x, y) {
            self.edge = Some((left, x, None));
            return cx.notify();
        }
        // The bar numbers: a drag zooms, a double-click shows the whole clip.
        if y < RULER {
            if ev.click_count >= 2 { self.ruler = None; self.set_view(&c, None, cx); return; }
            let (_, g, ..) = self.lay(&c);
            self.ruler = Some((x, y, g));
            return cx.notify();
        }
        let in_flags = y <= RULER + FLAG_H + 2.0;
        if !is_warped(&c.clip) { self.sweep = Some((x, false)); return cx.notify(); }
        let wb = c.clip.wb.unwrap_or(c.bpm);
        let map = WarpMap::new(&c.clip.wm, wb, c.rate);
        let g = self.geo(&c, &map);
        let xs: Vec<f32> = c.clip.wm.iter().map(|m| g.x_of_beat(m.b)).collect();
        let id = c.clip.id.clone();
        if let Some(i) = wv::hit_marker(&xs, x) {
            if ev.click_count >= 2 {
                self.picked = None;
                self.write("Delete Warp Marker", &id, wv::removed(&c.clip.wm, i), c.src, cx);
            } else {
                self.picked = Some(c.clip.wm[i].f);
                self.drag = Some(Drag { i, beat: c.clip.wm[i].b, x0: x, moved: false, slide: ev.modifiers.shift });
                self.base = Some(c.clip.wm.clone());
                cx.emit(WaveTook::Warp);
            }
        } else if let Some(f) = (ev.click_count < 2).then(|| self.hit_under(&c, &g, &map, x)).flatten() {
            // Live's grey marker on a hit: a press on it makes a warp marker there, and the drag moves it.
            if let Some(next) = wv::added(&c.clip.wm, &map, &c.clip.span, f, c.src) {
                self.picked = Some(f.round());
                self.write("Add Warp Marker", &id, next, c.src, cx);
                if let Some(c) = self.ctx(cx) && let Some(i) = c.clip.wm.iter().position(|m| m.f == f.round()) {
                    self.drag = Some(Drag { i, beat: c.clip.wm[i].b, x0: x, moved: false, slide: false });
                    self.base = Some(c.clip.wm.clone());
                }
            }
        } else if ev.click_count >= 2 {
            let f = wv::snap_to_hit(&self.hits_of(&c.clip), &g, &map, &c.clip.span, x);
            if let Some(next) = wv::added(&c.clip.wm, &map, &c.clip.span, f, c.src) {
                self.picked = Some(f.round());
                self.write("Add Warp Marker", &id, next, c.src, cx);
            }
        } else if let (true, Some(i)) = (in_flags, wv::nearest(&xs, x)) {
            // Between markers in the handles' strip: the nearest one moves.
            self.picked = Some(c.clip.wm[i].f);
            self.drag = Some(Drag { i, beat: c.clip.wm[i].b, x0: x, moved: false, slide: ev.modifiers.shift });
            self.base = Some(c.clip.wm.clone());
        } else {
            // Anywhere else: the drag selects time on the clip.
            self.picked = None;
            self.sweep = Some((x, false));
        }
        cx.notify();
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.grab.is_some() { return self.grab_move(ev, cx); }
        self.pointer_to(ev, cx);
        if ev.pressed_button == Some(MouseButton::Left) { self.edge_pointer(ev.position, ev.modifiers, window, cx); }
    }
    /// The pointer at `ev` with a flag, a sweep, the bar numbers or a warp marker held (also from the edge's frame steps).
    fn pointer_to(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.grab.is_some() { return; }
        if let Some((left, x0, at)) = self.edge {
            let (x, _) = self.local(ev.position);
            if at.is_none() && (x - x0).abs() < 2.0 { return; }
            self.edge = Some((left, x0, Some(x)));
            if let Some(c) = self.ctx(cx) {
                let t = self.edge_tick(&c, x, ev.modifiers.platform, cx);
                let bar = self.doc.read(cx).song.tempo.as_ref().map(|m| format!("bar {:.2}", m.bar_at(t) + 1.0)).unwrap_or_default();
                crate::info::drag(cx, &format!("{} at {bar}", if left { "Clip start" } else { "Clip end" }));
            }
            return cx.notify();
        }
        if let Some((x0, y0, from)) = self.ruler {
            let Some(c) = self.ctx(cx) else { return };
            let (x, y) = self.local(ev.position);
            if (x - x0).abs() < 4.0 && (y - y0).abs() < 4.0 { return; }
            let (map, ..) = self.lay(&c);
            let whole = self.whole(&c, &map);
            let v = wv::ruler_drag(&whole, &from, x0, y0, x, y, self.least(&c));
            let v = self.fit(&c, &map, &whole, v);
            return self.set_view(&c, v, cx);
        }
        if let Some((x0, moved)) = self.sweep {
            let Some(c) = self.ctx(cx) else { return };
            let (x, _) = self.local(ev.position);
            if !moved && (x - x0).abs() < 4.0 { return; }
            self.sweep = Some((x0, true));
            return self.sweep_to(&c, x, ev.modifiers.shift, cx);
        }
        let Some(d) = self.drag else { return self.hover(ev, cx) };
        let Some(c) = self.ctx(cx) else { return };
        if self.base.as_ref() != Some(&c.clip.wm) { self.drag = None; self.draft = None; self.base = None; return cx.notify(); }
        let (x, _) = self.local(ev.position);
        if !d.moved && (x - d.x0).abs() < 2.0 { return; }
        let wb = c.clip.wb.unwrap_or(c.bpm);
        let map = WarpMap::new(&c.clip.wm, wb, c.rate);
        let g = self.geo(&c, &map);
        let d = Drag { x0: self.x_now(d.x0, &g), ..d }; // where the press point is after the edge scrolled
        if d.slide {
            // Shift (Live): the audio under the marker slides; the marker keeps its beat.
            let f = g.frame_at(&map, x) - g.frame_at(&map, d.x0) + c.clip.wm[d.i].f;
            self.draft = Some(wv::slid(&c.clip.wm, d.i, f));
        } else {
            let want = d.beat + (x - d.x0) as f64 / g.ppb();
            // Cmd skips the grid, as on the timeline (Live).
            let want = wv::snap_beat(want, editor_core::edit::grid_step(g.ppb()), ev.modifiers.platform);
            let b = wv::clamp_beat(&c.clip.wm, d.i, want, c.bpm, c.rate);
            self.draft = Some(wv::moved(&c.clip.wm, d.i, b));
        }
        self.drag = Some(Drag { moved: true, x0: self.drag.map_or(d.x0, |o| o.x0), ..d });
        cx.notify();
    }

    /// Pane x of a point pressed at `x0` (pane px then), after the view scrolled since the press.
    fn x_now(&self, x0: f32, g: &Geo) -> f32 { x0 - ((g.b0 - self.press_b0) * g.ppb()) as f32 }
    /// A flag, a sweep or a warp marker is being dragged (past its first px).
    fn edge_drag(&self) -> bool {
        self.edge.is_some_and(|e| e.2.is_some()) || self.sweep.is_some_and(|s| s.1) || self.drag.is_some_and(|d| d.moved)
    }
    /// The scroll speed now, px a second: at or past the pane's left or right edge with a drag held, while zoomed.
    fn edge_speed(&self, cx: &gpui::App) -> f32 {
        let Some((p, _)) = self.edge_ptr.filter(|_| self.edge_drag()) else { return 0.0 };
        let Some(c) = self.ctx(cx) else { return 0.0 };
        let (map, g, ..) = self.lay(&c);
        let whole = self.whole(&c, &map);
        if g.beats >= whole.beats - 1e-9 { return 0.0; } // the whole file shows: nowhere to go
        editor_core::edit::edge_scroll_speed(self.local(p).0, 0.0, self.width(), g.b0 > whole.b0 + 1e-9)
    }
    fn edge_pointer(&mut self, p: gpui::Point<Pixels>, m: gpui::Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        self.edge_ptr = Some((p, m));
        if self.edge_ticking || self.edge_speed(cx) == 0.0 { return; }
        self.edge_ticking = true;
        self.edge_at = None;
        let me = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| { let _ = me.update(cx, |w, cx| w.edge_frame(window, cx)); });
    }
    /// One frame: the zoomed view moves by the speed times this frame's time, the held drag follows, next frame.
    fn edge_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.edge_speed(cx);
        let (Some((p, m)), Some(c)) = (self.edge_ptr, self.ctx(cx)) else { self.edge_ticking = false; return };
        if v == 0.0 { self.edge_ticking = false; self.edge_at = None; return; }
        let now = cx.background_executor().now();
        let dt = self.edge_at.map(|t| now.saturating_duration_since(t).as_secs_f64());
        self.edge_at = Some(now);
        let (map, g, ..) = self.lay(&c);
        let whole = self.whole(&c, &map);
        let next = wv::scroll_by(&whole, &g, editor_core::edit::edge_scroll_step(v, dt) as f32, self.least(&c));
        let next = self.fit(&c, &map, &whole, next);
        self.set_view(&c, next, cx);
        self.pointer_to(&MouseMoveEvent { position: p, pressed_button: Some(MouseButton::Left), modifiers: m }, cx);
        let me = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| { let _ = me.update(cx, |w, cx| w.edge_frame(window, cx)); });
    }
    /// While a flag, sweep or marker is held, moves anywhere in the window reach it (the pane's own listener hears
    /// only moves over it): past the pane's edge the drag goes on and scrolls.
    fn edge_watch(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.edge.is_none() && self.sweep.is_none() && self.drag.is_none() { return None; }
        let me = cx.entity().downgrade();
        let placed = self.placed.clone();
        Some(canvas(|_, _, _| (), move |_, _, window, _| {
            let (me, placed) = (me.clone(), placed.clone());
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase != gpui::DispatchPhase::Capture || ev.pressed_button != Some(MouseButton::Left) { return; }
                let (x, y, w, h) = placed.get();
                let inside = (x..x + w).contains(&f32::from(ev.position.x)) && (y..y + h).contains(&f32::from(ev.position.y));
                if inside { return; } // the pane's own listener has it
                let _ = me.update(cx, |p, cx| { p.pointer_to(ev, cx); p.edge_pointer(ev.position, ev.modifiers, window, cx); });
            });
        }).absolute().size_0().into_any_element())
    }

    /// A gain gesture (line, point, curve) runs or would start under the pointer: the up-down cursor (#844). A gain
    /// point also moves sideways, but up-down is what it mostly does.
    fn vertical_grab(&self) -> bool {
        match self.grab { Some(g) => matches!(g.kind, Kind::Line | Kind::Pt(_) | Kind::Curve(..)), None => self.drag.is_none() && self.edge.is_none() && self.over_ns }
    }
    /// The resize cursor shows over a marker's line.
    fn hover(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (px, py) = self.local(ev.position);
        let kind = self.ctx(cx).and_then(|c| self.grab_at(&c, px, py));
        let on_gain = kind.is_some();
        let ns = matches!(kind, Some(Kind::Line | Kind::Pt(_) | Kind::Curve(..)));
        if ns != self.over_ns { self.over_ns = ns; cx.notify(); }
        if let Some(c) = self.ctx(cx) {
            let zoomed = self.view_of(&c).is_some();
            let (w, h) = (self.width(), self.placed.get().3);
            let o = match self.grab_at(&c, px, py) {
                Some(Kind::Pt(i)) => c.clip.gp.get(i).map(|p| ge::Over::Point(ge::line_db(c.clip.gain_db, &c.clip.gp, p.0))),
                Some(Kind::Line) => Some(ge::Over::Line { gain: c.clip.gain_db, points: !c.clip.gp.is_empty() }),
                Some(_) => None,
                None if !(0.0..w).contains(&px) || !(0.0..h).contains(&py) => None,
                None if py < RULER => Some(ge::Over::Ruler { zoomed }),
                None => Some(ge::Over::Wave { zoomed }),
            };
            let words = o.map(|o| ge::hover_words(&o)).unwrap_or_default();
            crate::info::dom(cx, &words);
        }
        let over = on_gain || self.ctx(cx).filter(|c| is_warped(&c.clip)).is_some_and(|c| {
            let map = WarpMap::new(&c.clip.wm, c.clip.wb.unwrap_or(c.bpm), c.rate);
            let g = self.geo(&c, &map);
            let xs: Vec<f32> = c.clip.wm.iter().map(|m| g.x_of_beat(m.b)).collect();
            let x = self.local(ev.position).0;
            wv::hit_marker(&xs, x).is_some() || self.hit_under(&c, &g, &map, x).is_some()
        });
        if over != self.over { self.over = over; cx.notify(); }
    }

    /// Right-click: Add or Delete Gain Point, Clear Gain Points, and on a warped clip Delete Warp Marker (on one), Add
    /// Warp Marker (elsewhere) and Clear Warp Markers.
    fn context(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.ctx(cx).is_none() { return; }
        let (x, y) = self.local(ev.position);
        self.menu = Some((ev.position, x, y));
        cx.notify();
    }
    /// The right-click menu's rows for a press at pane (x, y).
    fn context_items(&self, x: f32, y: f32, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(c) = self.ctx(cx) else { return vec![] };
        let (map, g, ..) = self.lay(&c);
        let me: WeakEntity<Self> = cx.entity().downgrade();
        let id = c.clip.id.clone();
        // Gain points: on a point delete it, else add one on the line at the press; Clear drops them all.
        let gp = c.clip.gp.clone();
        let gain_run = {
            let (me, id, base) = (me.clone(), id.clone(), gp.clone());
            move |name: &'static str, next: Vec<ge::Pt>| {
                let (me, id, base) = (me.clone(), id.clone(), base.clone());
                move |_: &mut Window, cx: &mut gpui::App| {
                    me.update(cx, |p, cx| {
                        if p.doc.read(cx).song.clips.iter().find(|c| c.id == id).is_none_or(|c| c.gp != base) { return; }
                        p.pt = None;
                        p.write_fields(name, &id, project::edit::ClipFields { gp: Some(next.clone()), ..Default::default() }, cx);
                        cx.notify();
                    }).ok();
                }
            }
        };
        let mut items = vec![];
        items.push(match self.grab_at(&c, x, y) {
            Some(Kind::Pt(i)) => MenuItem::new("Delete Gain Point", gain_run("Delete Gain Point", ge::removed(&gp, i))),
            _ => match ge::added(c.clip.gain_db, &gp, g.frame_at(&map, x)) {
                Some(next) => MenuItem::new("Add Gain Point", gain_run("Add Gain Point", next)),
                None => MenuItem::new("Add Gain Point", |_, _| {}).disabled(true),
            },
        });
        items.push(MenuItem::new("Clear Gain Points", gain_run("Clear Gain Points", vec![])).disabled(gp.is_empty()));
        if is_warped(&c.clip) {
            let xs: Vec<f32> = c.clip.wm.iter().map(|m| g.x_of_beat(m.b)).collect();
            let src = c.src;
            let base = c.clip.wm.clone();
            let run = {
                let (me, id) = (me.clone(), id.clone());
                move |name: &'static str, next: Vec<WarpMarker>| {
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
                }
            };
            items.push(MenuItem::Divider);
            items.push(match wv::hit_marker(&xs, x) {
                Some(i) => MenuItem::new("Delete Warp Marker", run("Delete Warp Marker", wv::removed(&c.clip.wm, i))),
                None => match wv::added(&c.clip.wm, &map, &c.clip.span, wv::snap_to_hit(&self.hits_of(&c.clip), &g, &map, &c.clip.span, x), c.src) {
                    Some(next) => MenuItem::new("Add Warp Marker", run("Add Warp Marker", next)),
                    None => MenuItem::new("Add Warp Marker", |_, _| {}).disabled(true),
                },
            });
            items.push(MenuItem::new("Clear Warp Markers", run("Clear Warp Markers", vec![])).disabled(c.clip.wm.is_empty()));
            let (me, clip) = (me.clone(), id.clone());
            items.push(MenuItem::new("Auto-Warp", move |_: &mut Window, cx: &mut gpui::App| {
                let clip = clip.clone();
                me.update(cx, |p, cx| p.doc.update(cx, |_, cx| cx.emit(crate::panels::state::DocEvent::Warp { clip, auto: true }))).ok();
            }));
        }
        items
    }

    fn mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.grab.is_some() { return self.grab_up(cx); }
        if let Some((left, _, at)) = self.edge.take() {
            crate::info::drag(cx, "");
            let (Some(x), Some(c)) = (at, self.ctx(cx)) else { return cx.notify() };
            let t = self.edge_tick(&c, x, ev.modifiers.platform, cx);
            // The pane keeps showing what it shows: the audio doesn't jump when the clip's edges move.
            let (map, g, ..) = self.lay(&c);
            let whole = self.whole(&c, &map);
            let keep = (g.beats < whole.beats - 1e-9 || whole.beats > Geo::of(&map, &c.clip.span, self.width()).beats + 1e-6)
                .then_some(wv::View { b0: g.b0, beats: g.beats });
            let span = editor_core::clip_edit::trimmed_span(&self.doc.read(cx).song, &c.clip, left, t);
            if let Some(span) = span {
                self.set_view(&c, keep, cx);
                let id = c.clip.id.clone();
                self.doc.update(cx, |d, cx| d.write(if left { "Move Clip Start" } else { "Move Clip End" }, cx, move |e| e.set_span(&id, span, true)));
            }
            return cx.notify();
        }
        if self.ruler.take().is_some() { return cx.notify(); }
        // A click without a drag clears the selected time.
        if let Some((_, moved)) = self.sweep.take() { if !moved { self.doc.update(cx, |d, cx| d.set_range(None, cx)); } return cx.notify(); }
        let (drag, draft, base) = (self.drag.take(), self.draft.take(), self.base.take());
        let (Some(d), Some(next), Some(c)) = (drag, draft, self.ctx(cx)) else { return cx.notify() };
        if base.as_ref() == Some(&c.clip.wm) && d.moved && next != c.clip.wm { let id = c.clip.id.clone(); self.write(if d.slide { "Slide Audio Under Warp Marker" } else { "Move Warp Marker" }, &id, next, c.src, cx); }
        cx.notify();
    }

    fn key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match ev.keystroke.key.as_str() {
            "delete" | "backspace" if self.pt.is_some() => {
                let (Some(c), Some(i)) = (self.ctx(cx), self.pt.take()) else { return };
                if i >= c.clip.gp.len() { return; }
                (self.grab, self.draft_gp, self.draft_gain, self.gbase) = (None, None, None, None); // releasing must not put it back
                let id = c.clip.id.clone();
                self.write_fields("Delete Gain Point", &id, project::edit::ClipFields { gp: Some(ge::removed(&c.clip.gp, i)), ..Default::default() }, cx);
                cx.stop_propagation();
            }
            "escape" if self.grab.is_some() => { (self.grab, self.draft_gp, self.draft_gain, self.draft_fades, self.gbase) = (None, None, None, None, None); cx.notify(); cx.stop_propagation(); }
            "delete" | "backspace" => {
                let (Some(c), Some(f)) = (self.ctx(cx), self.picked) else { return };
                let Some(i) = c.clip.wm.iter().position(|m| m.f == f) else { return };
                self.picked = None;
                (self.drag, self.draft, self.base) = (None, None, None); // releasing must not put it back
                let id = c.clip.id.clone();
                self.write("Delete Warp Marker", &id, wv::removed(&c.clip.wm, i), c.src, cx);
                cx.stop_propagation();
            }
            "escape" if self.sweep.is_some() => { self.sweep = None; self.doc.update(cx, |d, cx| d.set_range(None, cx)); cx.stop_propagation(); }
            // Live's Cmd+I: a warp marker where the selected time starts on this clip.
            "i" if ev.keystroke.modifiers.platform && !ev.keystroke.modifiers.shift => {
                let Some(c) = self.ctx(cx).filter(|c| is_warped(&c.clip)) else { return };
                let Some((x, _)) = self.range_px(&c, cx) else { return };
                let (map, g, ..) = self.lay(&c);
                let f = g.frame_at(&map, x);
                if let Some(next) = wv::added(&c.clip.wm, &map, &c.clip.span, f, c.src) {
                    self.picked = Some(f.round());
                    let id = c.clip.id.clone();
                    self.write("Add Warp Marker", &id, next, c.src, cx);
                }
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
    peaks: crate::PeakStore,
    hits: Arc<Vec<f64>>,
    /// The clip's color (its own, else its track's), its gain, and the tempo map the ruler's bar lines come from.
    color: u32,
    gain_db: f64,
    gp: Vec<ge::Pt>,
    fades: cp::Fades,
    pt: Option<usize>,
    tempo: Option<project::tempo::TempoMap>,
    /// The zoom on show (None: the whole clip), and the selected time on this clip in pane px.
    view: Option<wv::View>,
    range: Option<(f32, f32)>,
    /// The S or E flag being dragged and where (pane px).
    edge: Option<(bool, f32)>,
    /// Where the song plays in this clip (pane px), while it does.
    playhead: Option<f32>,
}

const RULER: f32 = 18.0; // the bar numbers' strip on top, the piano roll's height (Leo 2026-12-04, pin 81)
const FLAG_ROW_H: f32 = 16.0;
const FLAG_Y: f32 = 1.0; // the S and E flags' top: inside the ruler, above its line (pin 120)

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
    let whole = Geo::of(&committed, &f.clip.span, w);
    let g = whole.within(f.view);
    let map = WarpMap::new(if f.warped { &f.wm } else { none }, wb, f.rate);
    let col = theme::c(f.color);
    let ink = theme::c(theme::LABEL);
    // The ruler: bar numbers, then the clip in its color below (the web's look D), as the old Clip View drew it.
    // As the piano roll's ruler (Leo 2026-12-04, pin 81): its fill, a quiet bar-strength hairline at the foot.
    let hair = crate::kit::line::hair(window);
    quad(window, 0.0, 0.0, w, RULER, theme::c(theme::FILL_2_SOLID));
    quad(window, 0.0, RULER - hair, w, hair, crate::kit::line::Grid::Bar.color());
    // The ticks on show: the clip's, or the zoomed part of it.
    let tick = |b: f64| f.clip.span.s + (b - whole.b0) / whole.beats * (f.clip.end_tick - f.clip.span.s);
    let marks = f.tempo.as_ref().map(|m| wv::bar_marks(m, tick(g.b0), tick(g.b0 + g.beats), w, 40.0)).unwrap_or_default();
    for &(x, bar) in &marks {
        // The roll's ticks and numbers: a hairline from 40 % down, the number small and grey.
        let d = window.scale_factor().max(1.0);
        let xs = ((x + ox) * d).round() / d - ox;
        quad(window, xs - hair, RULER * 0.4, hair, RULER * 0.6, theme::c(theme::RULER_TICK));
        toggle::text(window, cx, &bar.to_string(), ox + xs + 3.0, oy + (RULER - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG_3), TextAlign::Left);
    }
    let (top, bottom) = (RULER + 4.0, h - 4.0);
    // The piano roll's grid (Leo 2026-12-08, "maybe match clip midi and audio grid colors?"): the lane grey with every
    // other bar a step lighter (the zebra, in groups of the bars the ruler numbers), bar and beat hairlines in the
    // arrangement's grid tokens, so MIDI and audio clips show one grid in every theme. Was the near-black well.
    quad(window, 0.0, RULER, w, h - RULER, theme::c(theme::PAGE));
    let bars = wv_bar_lines(&marks, w);
    for &(a, b) in &bars.zebra { quad(window, a, RULER, b - a, h - RULER, theme::c(theme::ZEBRA)); }
    // The selected time on this clip as the arrangement draws it (Leo 2026-12-07, "maybe same selection?"): solid
    // light blue under the waveform, the beat lines dark through it, its ends a 1 px accent line (drawn last, below).
    let sel = f.range.map(|(a, b)| (a.clamp(0.0, w), b.clamp(0.0, w))).filter(|(a, b)| b > a);
    if let Some((a, b)) = sel { quad(window, a, RULER, b - a, h - RULER, theme::c(theme::SEL_TIME)); }
    // Beat lines once they are at least a few px apart, bar lines at the ruler's numbers: hairlines, as the roll's.
    let d = window.scale_factor().max(1.0);
    let line_at = |window: &mut Window, x: f32, kind: crate::kit::line::Grid| {
        let xs = ((x + ox) * d).round() / d - ox;
        let inside = sel.is_some_and(|(a, b)| xs > a + 1.0 && xs < b);
        let c = if inside { gpui::Hsla { a: 0.14, ..theme::c(theme::PAGE) } } else { kind.color() };
        quad(window, xs - hair, RULER, hair, h - RULER, c);
    };
    if g.ppb() >= 12.0 {
        let mut beat = g.b0.ceil();
        while g.x_of_beat(beat) < w {
            let x = g.x_of_beat(beat);
            if !bars.lines.iter().any(|&b| (b - x).abs() < 0.5) { line_at(window, x, crate::kit::line::Grid::Beat); }
            beat += 1.0;
        }
    }
    for &x in &bars.lines { line_at(window, x, crate::kit::line::Grid::Bar); }
    let mid = (top + bottom) * 0.5;
    let amp = (bottom - top) * 0.5;
    let peaks = f.peaks.lock().unwrap();
    let pk = f.clip.blob.as_ref().and_then(|k| peaks.get(k));
    match pk {
        Some(pk) => {
            let k = pk.rate as f64 / f.rate;
            // Columns tied to the clip's start (samples::Grid), so a scroll or a zoom around the pointer doesn't cut
            // the audio somewhere new each frame (the shimmer).
            let anchor = g.x_of_beat(whole.b0) as f64;
            let cg = editor_core::samples::Grid::new(anchor, 0.0, w as f64, COL_STEP as f64, window.scale_factor() as f64);
            let mut cols: Vec<(f32, f32, f32)> = Vec::with_capacity(cg.n);
            for i in 0..cg.n {
                let x = cg.x(i) as f32;
                if x >= w { break; }
                // The audio from the unsnapped anchor (the same frames whatever the scroll); the snap only places it.
                let xs = (anchor + (cg.first + i as i64) as f64 * COL_STEP as f64) as f32;
                let (a, z) = (g.frame_at(&map, xs), g.frame_at(&map, xs + COL_STEP));
                // A looping clip past its loop's end plays the loop again (pick 28): draw what it plays.
                let (a, z) = match f.clip.ml.filter(|l| !f.clip.midi && l.1 > 0.0 && a >= l.0 + l.1 && a < f.clip.span.o + f.clip.span.n) {
                    Some((ls, ll)) => { let w = ls + (a - ls).rem_euclid(ll); (w, w + (z - a)) }
                    None => (a, z),
                };
                let gain = 10f64.powf(ge::line_db(f.gain_db, &f.gp, (a + z) * 0.5) / 20.0) as f32;
                let (lo, hi) = (a.min(z).max(0.0), a.max(z).max(0.0));
                let (mn, mx) = pk.columns_at(lo * k, ((hi - lo) * k).max(1.0), 1)[0];
                let (mn, mx) = ((mn * gain).max(-1.0), (mx * gain).min(1.0));
                cols.push((x.max(0.0) + COL_STEP * 0.5, mn, mx)); // the first column may start a little left of the pane
            }
            // One filled, smoothed shape as on the timeline (Leo 2026-12-02, W3, "update waveforms everywhere"): the top
            // edge left to right, the bottom back, each column the mean of it and its neighbours, at least a pixel thick.
            if !cols.is_empty() {
                let n = cols.len();
                let edge = |k: usize, top: bool| {
                    let v = |i: usize| if top { cols[i].2 } else { cols[i].1 };
                    let m = (v(k.saturating_sub(1)) + v(k) + v((k + 1).min(n - 1))) / 3.0;
                    let y = mid - m * amp;
                    if top { y.min(mid - 0.5) } else { y.max(mid + 0.5) }
                };
                let mut pb = gpui::PathBuilder::fill();
                pb.move_to(gpui::point(px(ox + cols[0].0), px(oy + edge(0, true))));
                for k in 1..n { pb.line_to(gpui::point(px(ox + cols[k].0), px(oy + edge(k, true)))); }
                for k in (0..n).rev() { pb.line_to(gpui::point(px(ox + cols[k].0), px(oy + edge(k, false)))); }
                pb.close();
                if let Ok(p) = pb.build() { window.paint_path(p, gpui::Hsla { a: 0.85, ..col }); }
            }
        }
        // Peaks still loading (or no audio): the clip's color as it is, with the words, as the web drew it.
        None => toggle::text(window, cx, if f.clip.blob.is_some() { "Loading audio…" } else { "No audio" }, ox + w * 0.5, oy + mid - 6.0, theme::T_XS, theme::c(theme::FG_2), TextAlign::Center),
    }
    drop(peaks);
    // Fades: the part a fade quiets shaded, its curve as a line, handles on the top corners, a diamond in the middle.
    let sp = &f.clip.span;
    // Zoomed out past the clip's edges: the rest of the file, dimmed (Live's Clip View).
    let (xs0, xs1) = (g.x_of_frame(&map, sp.o).clamp(0.0, w), g.x_of_frame(&map, sp.o + sp.n).clamp(0.0, w));
    let dim = gpui::Hsla { a: 0.6, ..theme::c(theme::SUNK) };
    quad(window, 0.0, RULER, xs0, h - RULER, dim);
    quad(window, xs1, RULER, w - xs1, h - RULER, dim);
    let (xin, xout) = (g.x_of_frame(&map, sp.o + f.fades.fin).clamp(0.0, w), g.x_of_frame(&map, sp.o + sp.n - f.fades.fout).clamp(0.0, w));
    let shade = gpui::Hsla { a: 0.45, ..ink };
    for (x0, x1, shape, rising) in [(xs0, xin, &f.fades.sin, true), (xout, xs1, &f.fades.sout, false)] {
        if x1 - x0 < 1.0 { continue; }
        let mut x = x0;
        while x < x1 {
            let u = ((x + COL_STEP * 0.5 - x0) / (x1 - x0)).clamp(0.0, 1.0) as f64;
            let gn = shape.gain(if rising { u } else { 1.0 - u }) as f32;
            let cy = bottom - gn * (bottom - top);
            quad(window, x, top, COL_STEP.min(x1 - x), cy - top, shade);
            quad(window, x, cy, COL_STEP.min(x1 - x), 1.0, gpui::Hsla { a: 0.9, ..theme::c(theme::FG) });
            x += COL_STEP;
        }
        if x1 - x0 >= 20.0 {
            let (dx, dy) = ge::diamond(x0, x1, shape, top, bottom);
            for r in -3i32..=3 {
                let half = 3 - r.abs();
                quad(window, dx - half as f32, dy + r as f32, 2.0 * half as f32 + 1.0, 1.0, theme::c(theme::FG));
            }
        }
    }
    for hx in [xin, xout] { quad(window, (hx - 3.0).clamp(0.0, (w - 6.0).max(0.0)), top - 3.0, 6.0, 6.0, theme::c(theme::FG)); }
    // Clip gain: a dashed line (through its points) and its value.
    let line_y = |fr: f64| ge::y_of(ge::line_db(f.gain_db, &f.gp, fr), top, bottom).round();
    let mut x = xs0;
    let mut prev = line_y(g.frame_at(&map, xs0));
    let mut i = 0;
    while x < xs1 {
        let y1 = line_y(g.frame_at(&map, x + COL_STEP));
        if i % 4 < 2 { quad(window, x, prev.min(y1), COL_STEP, (prev - y1).abs() + 1.0, gpui::Hsla { a: 0.8, ..theme::c(theme::FG) }); }
        prev = y1;
        x += COL_STEP;
        i += 1;
    }
    for (k, p) in f.gp.iter().enumerate() {
        let (px_, py_) = (g.x_of_frame(&map, p.0).round(), line_y(p.0));
        if !(-4.0..=w + 4.0).contains(&px_) { continue; }
        let c = if f.pt == Some(k) { theme::c(theme::WARNING) } else { theme::c(theme::FG) };
        quad(window, px_ - 3.0, py_ - 3.0, 7.0, 7.0, c);
        quad(window, px_ - 2.0, py_ - 2.0, 5.0, 5.0, gpui::Hsla { a: 0.9, ..col });
    }
    let gy = line_y(g.frame_at(&map, w * 0.5)).max(top).min(bottom);
    let label = format!("Gain {}{:.1} dB{}", if f.gain_db > 0.0 { "+" } else if f.gain_db < 0.0 { "−" } else { "" }, f.gain_db.abs(),
        if f.gp.is_empty() { String::new() } else { format!(" · {} point{}", f.gp.len(), if f.gp.len() == 1 { "" } else { "s" }) });
    let ly = (gy - 18.0).clamp(top + 2.0, bottom - 16.0);
    quad(window, 8.0, ly, 6.0 * label.chars().count() as f32 + 10.0, 15.0, gpui::Hsla { a: 0.85, ..theme::c(theme::PAGE) });
    toggle::text(window, cx, &label, ox + 13.0, oy + ly + 2.0, theme::T_XS, theme::c(theme::FG), TextAlign::Left);
    // The selected time's ends: a 1 px accent line each, over the fades and gain (its fill is under the waveform).
    if let Some((a, b)) = sel {
        quad(window, a.round(), RULER, 1.0, h - RULER, theme::c(theme::ACCENT));
        quad(window, b.round() - 1.0, RULER, 1.0, h - RULER, theme::c(theme::ACCENT));
    }
    // S and E flags on the ruler: where the clip starts and ends (off screen while zoomed past them).
    for (left, fx, t) in [(true, g.x_of_beat(whole.b0), "S"), (false, g.x_of_beat(whole.b0 + whole.beats) - 16.0, "E")] {
        // A flag being dragged follows the pointer, with a line down where the edge would go.
        let fx = match f.edge { Some((l, x)) if l == left => {
            quad(window, x.round(), RULER, 1.0, h - RULER, theme::c(theme::ACCENT));
            if left { x } else { x - 16.0 }
        } _ => fx };
        if fx < -16.0 || fx > w { continue; }
        // Inside the ruler, above its line, clear of the fade handles under it (Leo 2026-12-04, pin 120: "why its here
        // overlaping?").
        let fy = FLAG_Y;
        quad(window, fx, fy, 16.0, FLAG_ROW_H, col);
        toggle::text(window, cx, t, ox + fx + 8.0, oy + fy + 3.0, theme::T_XS, ink, TextAlign::Center);
    }
    // Detected hits, faint ticks along the top (the web's grey ticks): where a double-click snaps a new marker.
    for &hf in f.hits.iter().filter(|h| **h >= f.clip.span.o && **h < f.clip.span.o + f.clip.span.n) {
        let x = g.x_of_frame(&map, hf).round();
        if (0.0..w).contains(&x) { quad(window, x, RULER, 1.0, 6.0, theme::c(theme::RULER_TICK)); }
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
    // The playhead while the song plays this clip (Live's Clip View), last, over everything, as on the timeline.
    if let Some(x) = f.playhead { crate::kit::line::playhead(window, ox + x, oy, oy + h); }
}

impl WavePane {
    /// The arrangement's selected time where it covers this clip's track, as pane px.
    fn range_px(&self, c: &Ctx, cx: &gpui::App) -> Option<(f32, f32)> {
        let d = self.doc.read(cx);
        let r = d.range.as_ref().filter(|r| r.tracks.contains(&c.clip.span.t) && r.e > r.s)?;
        let song = d.song.clone();
        let (map, g, ..) = self.lay(c);
        let sp = &c.clip.span;
        let x = |t: f64| g.x_of_frame(&map, sp.o + project::edit::ticks_to_src(&song, &c.clip, t - sp.s, sp.o));
        Some((x(r.s.max(sp.s)), x(r.e.min(c.clip.end_tick))))
    }
    /// Where the song plays in this clip, as pane px: while it plays and the playhead is on the clip, and the track
    /// isn't playing a Session clip instead. The pane draws a looping clip's repeats where they play (pick 28), so
    /// the line runs on through them as the audio under it does.
    fn playhead_px(&self, c: &Ctx, cx: &gpui::App) -> Option<f32> {
        let m = self.mix.read(cx);
        let pos = m.transport.pos;
        if !m.transport.playing || m.launcher.cuts().get(&c.clip.span.t).is_some_and(|o| o.from <= pos && pos < o.to) { return None; }
        let song = self.doc.read(cx).song.clone();
        let t = song.tempo.as_ref()?.tick_at(pos);
        let sp = &c.clip.span;
        if t < sp.s || t >= c.clip.end_tick { return None; }
        let (map, g, ..) = self.lay(c);
        let x = g.x_of_frame(&map, sp.o + project::edit::ticks_to_src(&song, &c.clip, t - sp.s, sp.o));
        (0.0..self.width()).contains(&x).then_some(x)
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
            .border_color(crate::kit::line::outline());
        let Some(c) = self.ctx(cx) else { return base.into_any_element() };
        let warped = is_warped(&c.clip);
        let hits = self.hits_of(&c.clip);
        let (color, tempo) = {
            let d = self.doc.read(cx);
            let track = d.song.tracks.iter().find(|t| t.id == c.clip.span.t);
            (project::PALETTE[c.clip.color.or(track.map(|t| t.color)).unwrap_or(0).rem_euclid(12) as usize], d.song.tempo.clone())
        };
        let gain_db = self.draft_gain.unwrap_or(c.clip.gain_db);
        let fades = self.draft_fades.clone().unwrap_or_else(|| self.fades(&c));
        let view = self.view_of(&c);
        let range = self.range_px(&c, cx);
        let playhead = self.playhead_px(&c, cx);
        let frame = Frame {
            view, range, playhead, edge: self.edge.and_then(|(l, _, x)| x.map(|x| (l, x))),
            color, gain_db, tempo, fades, pt: self.pt, gp: self.draft_gp.clone().unwrap_or_else(|| c.clip.gp.clone()),
            wm: self.draft.clone().unwrap_or_else(|| c.clip.wm.clone()),
            clip: c.clip, picked: self.picked, rate: c.rate, bpm: c.bpm, warped, peaks: self.peaks.clone(), hits,
        };
        let placed = self.placed.clone();
        let menu = self.menu.map(|(at, x, y)| {
            let items = self.context_items(x, y, cx);
            let me = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| { p.menu = None; cx.notify(); }).ok(); };
            gpui::deferred(gpui::anchored().position(at).child(div().occlude().child(menu::Menu::new("wave-menu", items).right_click().min_w(200.).on_close(close)))).with_priority(theme::Z_POP)
        });
        base
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::context))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_hover(|over, _, cx| if !*over { crate::info::dom(cx, "") })
            .on_scroll(cx.listener(Self::wheel))
            .on_pinch(cx.listener(Self::pinch))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .when(self.vertical_grab(), |d| d.cursor_ns_resize())
            .when(!self.vertical_grab() && (self.drag.is_some() || self.grab.is_some() || self.edge.is_some() || self.over), |d| d.cursor_ew_resize())
            .child(
                canvas(
                    move |b: Bounds<Pixels>, _, _| { placed.set((f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))); },
                    move |b, _, window, cx| paint(&frame, b, window, cx),
                )
                .size_full(),
            )
            .children(menu)
            .children(self.edge_watch(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod edge_tests {
    //! A sweep or a flag held at a zoomed Clip View's edge scrolls the view along, as the timeline's drags do.
    use super::*;
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext, VisualTestContext};
    use std::time::Duration;

    fn frames(cx: &mut VisualTestContext, n: usize) {
        for _ in 0..n {
            cx.executor().advance_clock(Duration::from_millis(8));
            cx.update(|window, cx| { window.simulate_next_frame(cx); });
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn a_sweep_held_past_the_edge_scrolls_a_zoomed_clip_view(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        cx.update(|cx| { crate::kit::init(cx); crate::info::Info::init(cx); });
        let doc = cx.new(|_| Doc::new(crate::edit::EditDoc::open(&file, "gpui").unwrap(), "gpui".into()));
        let mix = cx.new(|_| crate::mixer::Mix::new());
        let (pane, cx) = cx.add_window_view(|_, cx| WavePane::new(doc.clone(), mix.clone(), cx));
        // The project's first audio clip, long enough to zoom into, shown zoomed to its first eighth.
        let id = doc.read_with(cx, |d, _| d.song.clips.iter().filter(|c| !c.midi && c.blob.is_some()).max_by(|a, b| a.span.n.total_cmp(&b.span.n)).map(|c| c.id.clone())).expect("an audio clip");
        pane.update(cx, |p, cx| p.set_clip(Some(id.clone()), cx));
        cx.run_until_parked();
        pane.update(cx, |p, cx| {
            let c = p.ctx(cx).unwrap();
            let (_, g, ..) = p.lay(&c);
            p.view = Some((id.clone(), wv::View { b0: g.b0, beats: g.beats / 8.0 }));
            cx.notify();
        });
        cx.run_until_parked();
        let (x0, y0, w, h) = pane.read_with(cx, |p, _| p.placed.get());
        assert!(w > 100.0 && h > 60.0, "the pane was laid out: {w} x {h}");
        let b0 = |cx: &mut VisualTestContext| pane.read_with(cx, |p, _| p.view.as_ref().map(|v| v.1.b0).unwrap());
        let start = b0(cx);
        let y = y0 + h - 8.0; // low in the waveform, away from the gain line
        cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: point(px(x0 + 40.0), px(y)), modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
        cx.run_until_parked();
        assert!(pane.read_with(cx, |p, _| p.sweep.is_some()), "the press began a sweep");
        let mv = |x: f32, cx: &mut VisualTestContext| { cx.simulate_event(MouseMoveEvent { position: point(px(x), px(y)), pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() }); cx.run_until_parked(); };
        mv(x0 + 120.0, cx);
        frames(cx, 20);
        assert_eq!(b0(cx), start, "inside the pane the view stays");
        mv(x0 + w + 40.0, cx); // past the pane's right edge
        frames(cx, 60);
        let after = b0(cx);
        assert!(after > start, "the zoomed view scrolled along: {start} → {after}");
        let end = doc.read_with(cx, |d, _| d.range.as_ref().map(|r| r.e));
        assert!(end.is_some(), "the sweep selected time");
        cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: point(px(x0 + w + 40.0), px(y)), modifiers: Modifiers::default(), click_count: 1 });
        cx.run_until_parked();
        frames(cx, 10);
        assert_eq!(b0(cx), after, "letting go stops it");
    }
}

/// Where the audio Clip View's grid goes: bar lines at the ruler's numbered bars and the zebra's lighter stretches,
/// every other group of them (the ruler numbers every bar, or every 2, 4 … zoomed out), as the piano roll's.
pub struct BarLines { pub lines: Vec<f32>, pub zebra: Vec<(f32, f32)> }
pub fn wv_bar_lines(marks: &[(f32, i64)], w: f32) -> BarLines {
    let lines = marks.iter().map(|m| m.0).filter(|x| *x > 0.0 && *x < w).collect();
    let Some(&(_, first)) = marks.first() else { return BarLines { lines, zebra: vec![] } };
    let step = marks.get(1).map_or(1, |m| (m.1 - first).max(1));
    // A group's number (bar 1 starts group 0); odd groups are the lighter ones.
    let lit = |bar: i64| ((bar - 1).div_euclid(step)).rem_euclid(2) == 1;
    let mut zebra = vec![];
    if lit(first - step) && marks[0].0 > 0.0 { zebra.push((0.0, marks[0].0.min(w))); }
    for (i, &(x, bar)) in marks.iter().enumerate() {
        let end = marks.get(i + 1).map_or(w, |m| m.0).min(w);
        if lit(bar) && end > x.max(0.0) { zebra.push((x.max(0.0), end)); }
    }
    BarLines { lines, zebra }
}

#[cfg(test)]
mod grid_tests {
    use super::*;
    /// The audio Clip View's zebra lights every other bar, as the piano roll and the arrangement do.
    #[test]
    fn every_other_bar_is_lighter_as_in_the_piano_roll() {
        let marks = [(10.0, 1), (60.0, 2), (110.0, 3), (160.0, 4)];
        let g = wv_bar_lines(&marks, 200.0);
        assert_eq!(g.lines, vec![10.0, 60.0, 110.0, 160.0]);
        // Bars 2 and 4 lit, and the stretch before bar 1 (bar 0's) too, so the stripes keep alternating.
        assert_eq!(g.zebra, vec![(0.0, 10.0), (60.0, 110.0), (160.0, 200.0)]);
    }
    /// Zoomed out the ruler numbers every 2 bars: the zebra goes by those groups, so it never turns to stripes.
    #[test]
    fn zoomed_out_the_zebra_goes_by_the_ruler_groups() {
        let marks = [(20.0, 3), (40.0, 5), (60.0, 7)];
        let g = wv_bar_lines(&marks, 80.0);
        // Bars 1-2 group 0, 3-4 group 1 (lit), 5-6 group 2, 7-8 group 3 (lit).
        assert_eq!(g.zebra, vec![(20.0, 40.0), (60.0, 80.0)]);
    }
}
