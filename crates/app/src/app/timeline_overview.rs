//! The overview above the ruler (M5 of the native parity audit; web overview.ts): the whole project, one thin line per
//! track with its clips, the sections, the loop along the top, and the part the timeline shows lit (no playhead: Leo
//! 2026-12-03, "dont need timeline on here", "playhead"). Drag the box to scroll (it keeps its size), an end of it to zoom, click elsewhere to go there, double-click to
//! zoom the window as on the title bar (Leo 2026-12-02). Cmd+Option+O shows or hides it (per person, prefs `overview`).
use super::{Timeline, BEATS_PER_BAR, MIN_PPB};
use crate::kit::theme;
use crate::overview::{self, Grab};
use gpui::{canvas, div, fill, prelude::*, px, AnyElement, Bounds, Context, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels};
use std::{cell::Cell, rc::Rc};

/// A press on the strip: what it holds, where (window x), the view and the strip's length then.
pub struct OverviewDrag { pub grab: Grab, pub x0: f32, pub view0: (f64, f64), pub total: f64 }

/// What the strip draws, read from the timeline once a frame.
struct Picture {
    /// The project as the timeline has it (shared, not copied: the tracks' lines are drawn from it only when the
    /// kept picture is out of date).
    data: std::sync::Arc<super::Data>,
    sections: Vec<(f64, f64)>,
    looped: crate::looping::Loop,
    view: (f64, f64),
    total: f64,
}

use crate::kit::bounds as rect;

impl Timeline {
    /// The lanes' width in px.
    fn lanes_w(&self) -> f64 { (self.area.get().2 - self.view.lanes_x()).max(1.0) as f64 }
    /// What the timeline shows, start and end in beats.
    pub(super) fn view_range(&self) -> (f64, f64) { (self.view.x_beats, self.view.x_beats + self.lanes_w() / self.view.ppb) }
    /// Shows beats s to e.
    pub(super) fn set_view(&mut self, s: f64, e: f64) {
        let max = crate::samples::max_ppb(self.data.project.bpm);
        self.view.ppb = (self.lanes_w() / (e - s).max(1e-6)).clamp(MIN_PPB, max);
        self.view.x_beats = s.max(0.0);
    }
    /// Zoom to Selection / Zoom to Clip: the beats `s` to `e` fill the lanes.
    pub(crate) fn zoom_beats(&mut self, s: f64, e: f64) { self.set_view(s, e); }
    /// The project's end in beats, at least four bars.
    fn project_end(&self) -> f64 {
        self.data.project.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.start_beats + c.len_beats).fold(4.0 * BEATS_PER_BAR, f64::max)
    }
    pub(super) fn toggle_overview(&mut self, cx: &mut Context<Self>) {
        self.overview_on = !self.overview_on;
        crate::prefs::set("overview", serde_json::Value::Bool(self.overview_on));
        cx.notify();
    }
    fn strip_total(&self) -> f64 { overview::total(self.project_end(), self.view_range().1, self.ov_held) }

    /// A press on the strip (a double-click zooms the window instead, as the title bar does).
    fn ov_down(&mut self, x: f32, cx: &mut Context<Self>) {
        let (sx, w) = (self.ov_strip.get().0, self.ov_strip.get().1);
        let total = self.strip_total();
        let px_of = |b: f64| sx + (b / total) as f32 * w;
        let view = self.view_range();
        let grab = match overview::hit(px_of(view.0), px_of(view.1), x) {
            Some(g) => g,
            None => {
                // Elsewhere: the view, centred there.
                let at = ((x - sx) / w) as f64 * total;
                let span = view.1 - view.0;
                self.set_view((at - span / 2.0).max(0.0), (at - span / 2.0).max(0.0) + span);
                Grab::Move
            }
        };
        self.ov_held = Some(total);
        self.ov_drag = Some(OverviewDrag { grab, x0: x, view0: self.view_range(), total });
        cx.notify();
    }
    pub(super) fn ov_move(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(d) = &self.ov_drag else { return };
        // In the strip's scale as the drag began, so the box keeps its size under the pointer.
        let dt = ((x - d.x0) / self.ov_strip.get().1.max(1.0)) as f64 * d.total;
        let (s, e) = overview::drag(d.grab, d.view0, dt, d.total);
        if d.grab == Grab::Move { self.view.x_beats = s.max(0.0); } else { self.set_view(s, e); } // a move keeps the zoom
        cx.notify();
    }
    pub(super) fn ov_up(&mut self, cx: &mut Context<Self>) {
        if self.ov_drag.take().is_some() { self.ov_held = None; cx.notify(); }
    }

    /// The strip, over the lanes' width (the headers' part stays empty, as on the web).
    pub(super) fn overview_element(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.overview_on || self.doc.is_none() { return None; }
        let sections = self.doc.as_ref().map(|d| {
            let starts: Vec<f64> = d.read(cx).song.markers.iter().map(|m| m.tick / project::PPQ).collect();
            (0..starts.len()).filter_map(|i| crate::sections::time(&starts, i, self.project_end(), BEATS_PER_BAR)).collect()
        }).unwrap_or_default();
        let pic = Picture {
            data: self.data.clone(),
            sections,
            looped: self.looped,
            view: self.view_range(),
            total: self.strip_total(),
        };
        let strip = self.ov_strip.clone();
        let kept = self.ov_pic.clone();
        Some(div()
            .id("overview")
            .h(px(overview::H))
            .flex_none()
            .flex()
            .relative()
            // The edge runs under the strip only, from the corner's fill to the window's edge: no line hangs off the
            // browser's side (Leo 2026-12-04, "no connections and closings", "not sure about this line").
            .child(div().absolute().bottom_0().right_0().left(px(self.view.lanes_x())).h(px(theme::LINE_W)).bg(crate::kit::line::edge_color()))
            // The corner in the heads' ground, as the ruler's corner (Leo 2026-12-04, pin 99).
            .child(div().w(px(self.view.lanes_x())).h_full().flex_none().bg(theme::c(theme::FILL_2_SOLID)).border_r_1().border_color(crate::kit::line::clear()))
            .child(
                div()
                    .id("overview-strip")
                    .flex_1()
                    .h_full()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        // A double-click zooms the window, as on the toolbar (the Mac's title bar; Leo 2026-12-02).
                        if ev.click_count == 2 { this.ov_drag = None; window.titlebar_double_click(); return; }
                        this.ov_down(f32::from(ev.position.x), cx)
                    }))
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        if ev.pressed_button == Some(MouseButton::Left) { this.ov_move(f32::from(ev.position.x), cx); }
                        let words = if this.ov_drag.is_some() { "" } else { "Overview: drag the blue box to scroll, an end of it to zoom · click elsewhere to go there · double-click zooms the window · Cmd+Option+O hides it" };
                        crate::info::canvas(cx, words);
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.ov_up(cx)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.ov_up(cx)))
                    .child(canvas(|_, _, _| (), move |b, _, window, _| paint(&pic, &strip, &kept, b, window)).size_full()),
            )
            .into_any_element())
    }
}

/// The strip's picture (overview.ts draw and drawBase), and where it is for the pointer.
fn paint(p: &Picture, strip: &Rc<Cell<(f32, f32)>>, kept: &Rc<std::cell::RefCell<Kept>>, b: Bounds<Pixels>, window: &mut gpui::Window) {
    let (ox, oy, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    strip.set((ox, w));
    let dpr = window.scale_factor().max(1.0);
    let x = |t: f64| ((ox + (t / p.total) as f32 * w) * dpr).round() / dpr; // whole device pixels, never shimmering
    window.paint_quad(fill(b, theme::c(theme::FILL_2_SOLID)));
    // Sections, every other one a little lighter.
    for (i, (s, e)) in p.sections.iter().enumerate() {
        if i % 2 == 0 { window.paint_quad(fill(rect(x(*s), oy, x(*e) - x(*s), h), theme::c(theme::FILL_2))); }
    }
    // One line per track, squeezed when there are many: drawn into a picture kept until the project, the strip's
    // size or its length changes (a rectangle per clip was 5,000 quads every redraw in a big project, half of it).
    let (top, room) = (6.0, h - 11.0);
    if let Some(img) = kept.borrow_mut().picture(p, w, room, dpr, window) {
        let ib = rect(ox, oy + top, w, room);
        let _ = window.paint_image(ib, ib, gpui::Corners::default(), img, 0, false);
    }
    // The loop along the top, light blue while on.
    if p.looped.has() {
        let c: Hsla = theme::c(if p.looped.on { theme::SEL_TIME } else { theme::FILL_4_SOLID });
        window.paint_quad(fill(rect(x(p.looped.s), oy + 2.0, x(p.looped.e) - x(p.looped.s), 2.0), c));
    }
    // What the timeline shows: everything outside it darkened, no frame (Leo 2026-12-02, O5 on the lab, as Logic).
    let (a, e) = (x(p.view.0), x(p.view.1)); // already on device pixels
    let bw = (e - a).max(2.0);
    let dim = theme::c(theme::SCRIM);
    if a > ox { window.paint_quad(fill(rect(ox, oy, a - ox, h), dim)); }
    if a + bw < ox + w { window.paint_quad(fill(rect(a + bw, oy, ox + w - a - bw, h), dim)); }
}

/// The overview's tracks as one picture (device pixels, see-through between clips), made again only when what it
/// shows changes; pictures let go are dropped from the GPU.
#[derive(Default)]
pub struct Kept {
    key: Option<(usize, u64, u32, u32)>,
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    /// How many pictures were made (`overview_pictures` in the shots glance).
    pub made: u32,
}

impl Kept {
    fn picture(&mut self, p: &Picture, w: f32, room: f32, dpr: f32, window: &mut gpui::Window) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let (dw, dh) = ((w * dpr).round().max(0.0) as u32, (room * dpr).round().max(0.0) as u32);
        if dw == 0 || dh == 0 || p.data.project.tracks.is_empty() { return None; }
        let key = (std::sync::Arc::as_ptr(&p.data) as usize, p.total.to_bits(), dw, dh);
        if self.key != Some(key) {
            if let Some(old) = self.image.take() { let _ = window.drop_image(old); }
            let tracks = p.data.project.tracks.iter().map(|t| {
                let c = gpui::Rgba::from(theme::c(t.color));
                let px = [(c.b * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.r * 255.0).round() as u8, 255]; // BGRA, as the GPU takes it
                (px, t.clips.iter().map(|c| (c.start_beats, c.start_beats + c.len_beats)))
            });
            let rows = overview::rows(p.data.project.tracks.len(), room, dpr);
            let buf = overview::raster(tracks.zip(rows), p.total, dw, dh, dpr);
            let img = image::RgbaImage::from_raw(dw, dh, buf)?;
            self.image = Some(std::sync::Arc::new(gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(img)])));
            self.key = Some(key);
            self.made += 1;
        }
        self.image.clone()
    }
}
