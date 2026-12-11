//! A device's Inside window (Leo 2026-12-08, "do recs" = 1-4 on the look-inside page, after Bitwig's The Grid): the
//! card's Show Plug-In Window opens it for a device made with Claude, which has no window of its own. Its blocks stand
//! in the order they run, in columns, with the cords between them and each input's math in words; its knobs run down
//! the left, and a knob picked there lights the blocks that read it. Nothing here edits the device (Grid's locked
//! mode): Change with Claude writes its next version, and the window draws that from the file again.
//!
//! While playing, a cord thickens with its block's level and the picked block shows its inputs and output as scopes
//! (the engine taps them while the window is open: inside_taps.rs, DeviceHost.cpp `takeTaps`). A block's right-click
//! has Listen Here (hear the device as if it ended there) and Bypass Block, for this person only (nothing is written;
//! prints and exports never hear them), and Ask Claude about it, Change with Claude with that block named.
//!
//! Controls (Leo 2026-12-08, "looks minimalistic can u add controls and bells and whistles", then "do recs" = 1-4):
//! the knobs down the left turn the device as the card's do (the same drag, one Undo step, the card follows) and
//! light the blocks that read them while held; while playing, each input's math shows what it works out to now;
//! LFOs, followers, envelopes, delays, saturate, filters and mixes draw a small picture (devices_inside_pics.rs);
//! and the picked block's foot has Listen Here, Bypass Block and Ask Claude as buttons.

#[path = "devices_inside_pics.rs"]
mod pics;

use super::DevicePanel;
use crate::kit::menu::{Menu, MenuItem};
use crate::kit::theme::{self, UiType};
use crate::kit::{Push, Tone};
use editor_core::inside_taps::{self, Ask, Taps};
use gpui::{anchored, canvas, deferred, div, point, prelude::*, px, size, Bounds, Context, MouseButton, MouseDownEvent, PathBuilder, Pixels, SharedString, WeakEntity, Window};
use std::rc::Rc;
use editor_core::devices::inside::{self as model, End, Inside};

/// How often the window looks for new taps (the engine's levels come about every 30 ms while playing).
const POLL_MS: u64 = 33;

/// A block's width: two wide labels (its name and kind over its lines of math).
const BOX_W: f32 = theme::P_LABEL_LG * 2.0;
/// The room between columns, where the cords bend.
const GAP_X: f32 = theme::SPACE_SECTION * 2.5;
const GAP_Y: f32 = theme::SPACE_SECTION;
/// A source's or an end's box (In, Sidechain, Notes; Output, Moves…).
const END_W: f32 = theme::P_NUM * 1.5;
const HEAD_H: f32 = theme::H_CTL;
const LINE_H: f32 = theme::H_CTL_SM;
/// The knob column down the left.
const KNOBS_W: f32 = theme::P_LABEL_LG;
/// One scope of the picked block.
const SCOPE_W: f32 = theme::P_PANEL_SM;
const SCOPE_H: f32 = theme::H_BAR;

/// Where each part of the inside is drawn, in the graph's own points.
struct Layout { boxes: Vec<Bounds<Pixels>>, sources: Vec<Bounds<Pixels>>, sinks: Vec<Bounds<Pixels>>, size: (f32, f32) }

fn node_h(n: &model::Node) -> f32 { HEAD_H + LINE_H * n.lines.len() as f32 + if pics::has(&n.kind) { pics::PIC_H } else { 0.0 } + theme::SPACE_TIGHT }

/// The unit an input's number is in, by its name (the kinds' own words: `togeda device blocks`).
fn unit_of(slot: &str) -> &'static str {
    match slot {
        "time" | "attack" | "decay" | "release" | "ms" | "hold" => "ms",
        "cutoff" | "rate" | "freq" => "Hz",
        "db" | "drive" | "threshold" | "makeup" => "dB",
        _ => "",
    }
}

/// An input's value now, as the window writes it beside the math: "1840 ms", "−6.0 dB", "0.42".
fn fmt_live(v: f32, unit: &str) -> String {
    let a = v.abs();
    let n = if a >= 100.0 { format!("{v:.0}") } else if a >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") };
    let n = super::true_minus(n);
    if unit.is_empty() { n } else { format!("{n} {unit}") }
}

fn layout(i: &Inside) -> Layout {
    // Rows are as tall as their tallest block, so a cord across a row runs level.
    let rows = i.nodes.iter().map(|n| n.row + 1).chain(i.sinks.iter().map(|s| s.row + 1)).chain([i.sources.len()]).max().unwrap_or(1);
    let mut row_h = vec![HEAD_H; rows];
    for n in &i.nodes { row_h[n.row] = row_h[n.row].max(node_h(n)); }
    let mut row_y = vec![0.0; rows];
    for r in 1..rows { row_y[r] = row_y[r - 1] + row_h[r - 1] + GAP_Y; }
    // Column 0 is the sources'; block column c is c + 1.
    let col_x = |c: usize| if c == 0 { 0.0 } else { END_W + GAP_X + (c - 1) as f32 * (BOX_W + GAP_X) };
    let b = |x: f32, y: f32, w: f32, h: f32| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    let boxes = i.nodes.iter().map(|n| b(col_x(n.col + 1), row_y[n.row], BOX_W, node_h(n))).collect::<Vec<_>>();
    let sources = (0..i.sources.len()).map(|r| b(col_x(0), row_y[r], END_W, HEAD_H)).collect::<Vec<_>>();
    let sinks = i.sinks.iter().map(|s| b(col_x(s.col + 1), row_y[s.row], END_W, HEAD_H)).collect::<Vec<_>>();
    let w = boxes.iter().chain(&sources).chain(&sinks).map(|x| f32::from(x.right())).fold(0.0, f32::max);
    let h = boxes.iter().chain(&sources).chain(&sinks).map(|x| f32::from(x.bottom())).fold(0.0, f32::max);
    Layout { boxes, sources, sinks, size: (w, h) }
}

/// A source's words ("in" is In).
fn source_words(s: &str) -> String { model::source_label(s).to_string() }

pub struct InsideView {
    panel: WeakEntity<DevicePanel>,
    /// The project it reads the slot from; None for a picture (`picture`), which draws a fixed inside.
    doc: Option<gpui::Entity<super::super::state::Doc>>,
    live: Option<super::super::audio::LiveOf>,
    track: String,
    key: String,
    /// The inside as last read, by its settings' fingerprint (an agent's next version draws itself).
    shown: Option<(u64, Rc<Inside>)>,
    pick: Option<usize>,
    knob: Option<String>,
    ask: Ask,
    menu: Option<(usize, (f32, f32))>,
    taps: Option<Taps>,
    scroll: gpui::ScrollHandle,
    /// A knob held in the left column: its id, where the press was and whether it moved (a still click lights or
    /// unlights its readers).
    drag: Option<(String, bool, bool)>,
}

impl InsideView {
    pub(super) fn new(panel: WeakEntity<DevicePanel>, doc: gpui::Entity<super::super::state::Doc>, live: super::super::audio::LiveOf, track: String, key: String, cx: &mut Context<Self>) -> Self {
        let (doc, live) = (Some(doc), Some(live));
        // Its own clock: taps come in with the engine's levels, about every 30 ms while playing.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(POLL_MS)).await;
            if this.update(cx, |v, cx| v.poll(cx)).is_err() { break; }
        }).detach();
        if let Some(d) = &doc { cx.observe(d, |_, _, cx| cx.notify()).detach(); }
        let me = InsideView { panel, doc, live, track, key, shown: None, pick: None, knob: None, ask: Ask::default(), menu: None, taps: None, scroll: gpui::ScrollHandle::new(), drag: None };
        me.send(cx);
        me
    }

    /// A picture of the window with no project or app (shots' `--inside`): this inside, these taps, this block picked.
    pub fn picture(inside: Inside, taps: Option<Taps>, pick: Option<usize>, listen: Option<usize>) -> Self {
        let ask = Ask { listen, bypass: None, pick };
        InsideView { panel: WeakEntity::new_invalid(), doc: None, live: None, track: String::new(), key: String::new(), shown: Some((0, Rc::new(inside))), pick, knob: None, ask, menu: None, taps, scroll: gpui::ScrollHandle::new(), drag: None }
    }

    fn live(&self, cx: &gpui::App) -> Option<std::sync::Arc<editor_core::session::Live>> { self.live.as_ref().and_then(|f| f(cx)) }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live(cx) else { return };
        let t = live.inside_taps(&self.track, &self.key);
        if t.as_ref().map(|t| t.tick) != self.taps.as_ref().map(|t| t.tick) { self.taps = t; cx.notify(); }
    }

    /// What the window asks of the engine now (sent on every change, and once on opening with the taps on).
    fn send(&self, cx: &gpui::App) {
        if let Some(live) = self.live(cx) { live.set_inside(&self.track, &self.key, &self.ask, true); }
    }

    /// The window closed: the slot plays as written again and its taps stop.
    pub(super) fn closed(&self, cx: &gpui::App) {
        if let Some(live) = self.live(cx) { live.set_inside(&self.track, &self.key, &self.ask, false); }
    }

    /// The device's inside from its slot's settings, read again only when they change.
    fn inside(&mut self, cx: &gpui::App) -> Option<Rc<Inside>> {
        use std::hash::{Hash, Hasher};
        let Some(doc) = self.doc.clone() else { return self.shown.as_ref().map(|s| s.1.clone()) };
        let d = doc.read(cx);
        let t = d.song.tracks.iter().chain(d.song.returns.iter()).chain(d.song.main.iter()).find(|t| t.id == self.track)?;
        let s = t.fx.iter().find(|s| s.key == self.key)?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&s.state_hash, &s.state).hash(&mut h);
        let print = h.finish();
        if let Some((p, i)) = &self.shown && *p == print { return Some(i.clone()); }
        let state = editor_core::chains::Chains::slot_state(s, d.edit.plugin_states())?;
        let i = Rc::new(editor_core::devices::inside_of_state(&state)?);
        let fresh = self.shown.is_some();
        self.shown = Some((print, i.clone()));
        // A new version: its blocks may be others, so nothing stays heard alone or bypassed.
        if fresh { self.ask = Ask::default(); self.pick = None; self.knob = None; self.send(cx); }
        Some(i)
    }

    fn pick(&mut self, n: usize, cx: &mut Context<Self>) {
        self.pick = if self.pick == Some(n) { None } else { Some(n) };
        self.ask.pick = self.pick;
        self.send(cx);
        cx.notify();
    }

    fn listen(&mut self, n: usize, cx: &mut Context<Self>) {
        self.ask.listen = if self.ask.listen == Some(n) { None } else { Some(n) };
        self.send(cx);
        cx.notify();
    }

    fn bypass(&mut self, n: usize, through: Option<usize>, cx: &mut Context<Self>) {
        self.ask.bypass = if self.ask.bypass.map(|b| b.0) == Some(n) { None } else { Some((n, through)) };
        self.send(cx);
        cx.notify();
    }

    /// A knob in the left column pressed: it lights its readers and turns as the card's does (Option-click: its
    /// default).
    fn knob_down(&mut self, id: String, y: f32, alt: bool, cx: &mut Context<Self>) {
        let was = self.knob.as_deref() == Some(id.as_str());
        self.knob = Some(id.clone());
        let (t, k, i2) = (self.track.clone(), self.key.clone(), id.clone());
        let _ = self.panel.update(cx, |p, cx| p.inside_knob_down(&t, &k, &i2, y, alt, cx));
        if !alt { self.drag = Some((id, false, was)); }
        cx.notify();
    }

    fn knob_move(&mut self, y: f32, shift: bool, cx: &mut Context<Self>) {
        let Some(d) = self.drag.as_mut() else { return };
        d.1 = true;
        let _ = self.panel.update(cx, |p, cx| p.inside_knob_move(y, shift, cx));
        cx.notify();
    }

    /// The knob let go: one Undo step, as on the card. A still click on the lit knob puts its readers' light out.
    fn knob_up(&mut self, cx: &mut Context<Self>) {
        let Some((_, moved, was)) = self.drag.take() else { return };
        let _ = self.panel.update(cx, |p, cx| p.inside_knob_end(cx));
        if !moved && was { self.knob = None; }
        cx.notify();
    }

    /// Ask Claude about a block or a knob: Change with Claude beside the device, the words naming it.
    fn ask_claude(&mut self, about: String, window: &mut Window, cx: &mut Context<Self>) {
        let (track, key) = (self.track.clone(), self.key.clone());
        let _ = self.panel.update(cx, |p, cx| {
            if let Err(why) = p.change_device_about(&track, &key, &about, cx) { p.doc.update(cx, |d, _| d.last_step = Some(why)); }
        });
        // The chat is in the project's window: it comes to the front.
        let _ = window;
        cx.activate(true);
    }

    fn menu_items(&self, inside: &Inside, n: usize, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let node = &inside.nodes[n];
        let me = cx.entity().downgrade();
        let (m1, m2, m3) = (me.clone(), me.clone(), me);
        let through = node.through;
        let about = format!("{} ({}): ", node.name, node.kind);
        vec![
            MenuItem::new("Listen Here", move |_, cx| { let _ = m1.update(cx, |v, cx| { v.menu = None; v.listen(n, cx) }); })
                .checked(self.ask.listen == Some(n)).disabled(!node.sound),
            MenuItem::new("Bypass Block", move |_, cx| { let _ = m2.update(cx, |v, cx| { v.menu = None; v.bypass(n, through, cx) }); })
                .checked(self.ask.bypass.map(|b| b.0) == Some(n)),
            MenuItem::Divider,
            MenuItem::new(format!("Ask {} about {}…", crate::panels::side::agent_name(), node.name), move |w, cx| { let a = about.clone(); let _ = m3.update(cx, |v, cx| { v.menu = None; v.ask_claude(a, w, cx) }); }),
        ]
    }
}

/// A cord from the right of `a` to the left of `b`, in the graph's points moved by `at`. One that would pass behind a
/// block in a column between them runs along the gap under those blocks; a feedback cord (read through a delay, to an
/// earlier column) curls back under both.
/// `nth` spreads cords that share a gap a few points apart, so each can be followed.
fn cord(pb: &mut PathBuilder, a: Bounds<Pixels>, b: Bounds<Pixels>, boxes: &[Bounds<Pixels>], nth: usize, at: gpui::Point<Pixels>) {
    let spread = px(theme::SPACE_TIGHT * (nth % 3) as f32);
    let from = point(a.right(), a.top() + px(HEAD_H / 2.0));
    let to = point(b.left(), b.top() + px(HEAD_H / 2.0));
    let lane = |l: Pixels, r: Pixels, below: Pixels| {
        let (top, bottom) = (from.y.min(to.y) - px(HEAD_H / 2.0), from.y.max(to.y) + px(HEAD_H / 2.0));
        boxes.iter().filter(|x| x.left() > l && x.right() < r && x.top() < bottom && x.bottom() > top).map(|x| x.bottom()).fold(below, Pixels::max)
    };
    let m = |p: gpui::Point<Pixels>| point(p.x + at.x, p.y + at.y);
    pb.move_to(m(from));
    let r = from.x + px(GAP_X / 2.0);
    let l = to.x - px(GAP_X / 2.0);
    if to.x > from.x {
        let under = lane(from.x, to.x, px(f32::MIN));
        if under == px(f32::MIN) {
            let mid = (to.x - from.x) / 2.0;
            pb.cubic_bezier_to(m(to), m(point(from.x + mid, from.y)), m(point(to.x - mid, to.y)));
            return;
        }
        let y = under + px(GAP_Y / 4.0) + spread;
        pb.cubic_bezier_to(m(point(r, y)), m(point(r, from.y)), m(point(r, from.y)));
        pb.line_to(m(point(l, y)));
        pb.cubic_bezier_to(m(to), m(point(l, to.y)), m(point(l, to.y)));
    } else {
        let y = lane(to.x - px(GAP_X), from.x + px(GAP_X), a.bottom().max(b.bottom())) + px(GAP_Y / 4.0) + spread;
        pb.cubic_bezier_to(m(point(r, y)), m(point(r, from.y)), m(point(r, from.y)));
        pb.line_to(m(point(l, y)));
        pb.cubic_bezier_to(m(to), m(point(l, to.y)), m(point(l, to.y)));
    }
}

/// One scope: lowest and highest per engine block, oldest left; scaled to what it shows.
fn scope(id: String, name: String, q: Vec<Option<(f32, f32)>>, live: bool) -> gpui::AnyElement {
    let top = q.iter().flatten().map(|(a, b)| a.abs().max(b.abs())).fold(0.0f32, f32::max);
    let words = if !live { format!("{name}: plays to show") } else { format!("{name}: ±{}", fmt_value(top)) };
    crate::info::tip(div().id(SharedString::from(id)), format!("{name}: its value through the last third of a second (lowest to highest each block)"))
        .flex().flex_col().gap(px(theme::SPACE_INLINE))
        .child(div().text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2)).child(words))
        .child(div().w(px(SCOPE_W)).h(px(SCOPE_H)).rounded(px(theme::R1)).bg(theme::c(theme::SUNK)).child(canvas(|_, _, _| (), move |b, _, window, _| {
            let scale = if top > 0.0 { top } else { 1.0 };
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let step = w / inside_taps::SCOPE_LEN as f32;
            let first = inside_taps::SCOPE_LEN.saturating_sub(q.len());
            for (i, v) in q.iter().enumerate() {
                let Some((lo, hi)) = v else { continue };
                let y = |v: f32| h / 2.0 - (v / scale).clamp(-1.0, 1.0) * (h / 2.0 - theme::LINE_W);
                let (y0, y1) = (y(*hi), y(*lo));
                let x = (first + i) as f32 * step;
                window.paint_quad(gpui::fill(Bounds::new(point(b.left() + px(x), b.top() + px(y0)), size(px(step.max(theme::LINE_W)), px((y1 - y0).max(theme::LINE_W)))), theme::c(theme::LEVEL)));
            }
        }).size_full()))
        .into_any_element()
}

/// Taps as if playing, for pictures (shots' `--inside --playing`): each block a level by its column, the picked block's
/// inputs and output as slow sines of different sizes.
pub fn picture_taps(inside: &Inside, pick: Option<usize>) -> Taps {
    let mut t = Taps::default();
    let k = pick.map_or(0, |n| model::input_names(&inside.nodes[n].kind).len());
    for b in 0..inside_taps::SCOPE_LEN {
        let ph = b as f32 / inside_taps::SCOPE_LEN as f32 * std::f32::consts::TAU;
        let mut raw = vec![Some(inside.nodes.len() as f32)];
        raw.extend(inside.nodes.iter().map(|n| Some(if n.sound { 0.6 / (1.0 + n.col as f32 * 0.5) } else { 0.02 })));
        raw.push(Some(k as f32));
        for j in 0..k { let a = (j + 1) as f32 * 0.3; let v = a * (ph * (j + 1) as f32).sin(); raw.extend([Some(v - 0.05), Some(v + 0.05)]); }
        let v = 0.5 * (ph * 2.0).sin();
        raw.extend([Some(v - 0.1), Some(v + 0.1)]);
        // Each block's values now: a moving output, its inputs at numbers like a playing device's.
        raw.push(Some(inside.nodes.len() as f32));
        for (i, n) in inside.nodes.iter().enumerate() {
            let names = model::input_names(&n.kind);
            raw.push(Some(names.len() as f32));
            raw.push(Some(if n.sound { 0.5 } else { 0.8 * (ph + i as f32).sin() }));
            raw.extend(names.iter().map(|x| Some(match *x {
                "time" => 1840.0, "feedback" => 0.42, "drive" => 6.0, "cutoff" => 1200.0, "q" => 0.9, "rate" => 0.3, "attack" => 8.0,
                "decay" => 160.0, "sustain" => 0.6, "release" => 120.0, "db" => -4.5, "dry" => 0.5, "wet" => 0.22, _ => 0.35,
            })));
        }
        t.take_block(&raw);
    }
    t
}

/// An input's name as a scope's title: "feedback" → "Feedback".
fn capital(s: &str) -> String { let mut c = s.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() }

/// The window's size for an inside: the whole graph with the knobs and a picked block's signals, within a screen.
pub fn window_size(inside: &Inside) -> (f32, f32) {
    let l = layout(inside);
    let w = KNOBS_W + l.size.0 + theme::SPACE_SECTION * 2.0;
    let h = l.size.1 + theme::SPACE_SECTION * 2.0 + SCOPE_H + HEAD_H * 3.0 + theme::SPACE_GAP * 2.0;
    (w.clamp(theme::P_SHEET, theme::P_SHEET_LG * 2.0), h.clamp(theme::P_SHEET * 0.75, theme::P_SHEET * 2.0))
}

/// A number a scope reaches, short: 0.50, 120, 2.4k.
fn fmt_value(v: f32) -> String {
    if v >= 10_000.0 { format!("{:.0}k", v / 1000.0) } else if v >= 1000.0 { format!("{:.1}k", v / 1000.0) } else if v >= 10.0 { format!("{v:.0}") } else { format!("{v:.2}") }
}

impl Render for InsideView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().id("inside").size_full().ui_type().flex().flex_col().bg(theme::c(theme::PAGE)).text_color(theme::c(theme::FG)).text_size(px(theme::T_XS));
        let Some(inside) = self.inside(cx) else {
            return root.child(div().p(px(theme::SPACE_SECTION)).text_color(theme::c(theme::FG_2)).child("This device's file isn't in its settings, so its inside can't be drawn.")).into_any_element();
        };
        let lay = Rc::new(layout(&inside));
        let lit: Vec<usize> = self.knob.as_ref().map(|k| inside.readers(k)).unwrap_or_default();
        let taps = self.taps.clone();
        let playing = taps.as_ref().is_some_and(|t| t.peaks.iter().any(|p| inside_taps::live(*p)));
        let peaks: Vec<f32> = taps.as_ref().map(|t| t.peaks.clone()).unwrap_or_default();

        // The cords, under the blocks.
        let (i2, l2, pick, p2) = (inside.clone(), lay.clone(), self.pick, peaks.clone());
        let cords = canvas(|_, _, _| (), move |b, _, window, _| {
            let at = b.origin;
            let bounds_of = |e: &End| match e {
                End::Source(s) => i2.sources.iter().position(|x| x == s).map(|r| l2.sources[r]),
                End::Node(n) => l2.boxes.get(*n).copied(),
                End::Sink(n) => l2.sinks.get(*n).copied(),
            };
            for (nth, e) in i2.edges.iter().enumerate() {
                let (Some(a), Some(z)) = (bounds_of(&e.from), bounds_of(&e.to)) else { continue };
                let level = match e.from { End::Node(n) => p2.get(n).copied().unwrap_or(0.0), _ => 0.0 };
                let near = matches!((&e.from, pick), (End::Node(n), Some(p)) if *n == p) || matches!((&e.to, pick), (End::Node(n), Some(p)) if *n == p);
                let w = theme::LINE_W * (1.0 + 2.0 * inside_taps::weight(level));
                let mut pb = PathBuilder::stroke(px(w));
                if e.back { pb = pb.dash_array(&[px(theme::SPACE_TIGHT), px(theme::SPACE_TIGHT)]); }
                cord(&mut pb, a, z, &l2.boxes, nth, at);
                let col = if near { theme::c(theme::FG) } else if inside_taps::live(level) { theme::c(theme::LEVEL) } else { theme::c(theme::FG_3) };
                if let Ok(p) = pb.build() { window.paint_path(p, col); }
            }
        }).absolute().top_0().left_0().size_full();

        let mut graph = div().relative().w(px(lay.size.0)).h(px(lay.size.1)).child(cords);
        for (r, s) in inside.sources.iter().enumerate() {
            let b = lay.sources[r];
            graph = graph.child(crate::info::tip(div().id(SharedString::from(format!("inside-src-{s}"))), format!("{}: what the device hears", source_words(s)))
                .absolute().left(b.left()).top(b.top()).w(b.size.width).h(b.size.height).flex().items_center().px(px(theme::SPACE_TIGHT))
                .rounded(px(theme::R2)).bg(theme::c(theme::FILL_3)).text_color(theme::c(theme::FG_2)).child(source_words(s)));
        }
        for (r, s) in inside.sinks.iter().enumerate() {
            let b = lay.sinks[r];
            graph = graph.child(crate::info::tip(div().id(SharedString::from(format!("inside-end-{r}"))), format!("{}: where the device's sound or moves go", s.name))
                .absolute().left(b.left()).top(b.top()).w(b.size.width).h(b.size.height).flex().items_center().px(px(theme::SPACE_TIGHT))
                .rounded(px(theme::R2)).bg(theme::c(theme::FILL_3)).text_color(theme::c(theme::FG_2)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(s.name.clone()));
        }
        for (n, node) in inside.nodes.iter().enumerate() {
            let b = lay.boxes[n];
            let heard = self.ask.listen == Some(n);
            let off = self.ask.bypass.map(|x| x.0) == Some(n);
            let picked = self.pick == Some(n);
            let title = if node.option.is_empty() { node.kind.clone() } else { format!("{} {}", node.kind, node.option) };
            let state = if heard { " · Listening" } else if off { " · Bypassed" } else { "" };
            let words = format!("{} ({title}{}): {} · click to see its signals and buttons, right-click for Listen Here, Bypass Block and Ask Claude{}", node.name, if node.post { ", after the voices" } else { "" }, node.about,
                if playing { " · the white numbers are each input now" } else { "" });
            let now = taps.as_ref().and_then(|t| t.now.get(n).cloned());
            let names = model::input_names(&node.kind);
            let lines = node.lines.iter().map(|l| {
                let live_v = playing.then(|| names.iter().position(|x| *x == l.slot).and_then(|j| now.as_ref()?.ins.get(j).copied().flatten())).flatten();
                div().flex().gap(px(theme::SPACE_TIGHT)).h(px(LINE_H)).items_center().whitespace_nowrap().overflow_hidden()
                    .child(div().flex_none().text_color(theme::c(theme::FG_3)).child(l.slot.clone()))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_color(theme::c(theme::FG_2)).child(l.text.clone()))
                    .children(live_v.map(|v| div().flex_none().text_color(theme::c(theme::FG)).child(fmt_live(v, unit_of(&l.slot)))))
            }).collect::<Vec<_>>();
            let pic = pics::picture(&node.kind, &node.option, now.clone(), playing);
            graph = graph.child(crate::info::tip(div().id(SharedString::from(format!("inside-block-{n}"))), words).role(gpui::Role::Button).aria_label(SharedString::from(node.name.clone()))
                .absolute().left(b.left()).top(b.top()).w(b.size.width).h(b.size.height).flex().flex_col().px(px(theme::SPACE_TIGHT))
                .rounded(px(theme::R2)).bg(theme::c(theme::FILL_2_TWICE_SOLID)).border_1().border_color(crate::kit::line::clear())
                .when(picked || lit.contains(&n), |d| d.border_color(theme::c(theme::ACCENT)))
                .when(off, |d| d.opacity(theme::O_DIM))
                .on_click(cx.listener(move |v, _, _, cx| v.pick(n, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |v, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    v.menu = Some((n, (f32::from(ev.position.x), f32::from(ev.position.y))));
                    cx.notify();
                }))
                .child(div().flex().items_center().gap(px(theme::SPACE_TIGHT)).h(px(HEAD_H)).whitespace_nowrap().overflow_hidden()
                    .child(div().flex_none().child(node.name.clone()))
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(theme::c(theme::FG_3)).child(format!("{title}{state}")))
                    .when(heard, |d| d.text_color(theme::c(theme::ACCENT))))
                .children(lines)
                .children(pic));
        }

        // The knobs down the left: they turn the device as the card's do, and light the blocks that read them.
        let views = self.panel.upgrade().map(|p| p.read(cx).inside_knob_views(&self.track, &self.key, cx)).unwrap_or_default();
        let held = self.panel.upgrade().and_then(|p| p.read(cx).inside_held(&self.track, &self.key, cx));
        let knobs = div().id("inside-knobs").flex().flex_col().flex_none().w(px(KNOBS_W)).gap(px(theme::SPACE_INLINE)).p(px(theme::SPACE_GAP)).bg(theme::c(theme::FILL_2)).overflow_y_scroll()
            .child(div().h(px(HEAD_H)).flex().items_center().text_color(theme::c(theme::FG_2)).child("Knobs"))
            .when(inside.knobs.is_empty(), |d| d.child(div().text_color(theme::c(theme::FG_3)).child("None")))
            .children(inside.knobs.iter().map(|k| {
                let (id, lit_on) = (k.id.clone(), self.knob.as_deref() == Some(k.id.as_str()));
                let view = views.iter().find(|v| v.id == k.id);
                let hold = held.as_ref().filter(|h| h.0 == k.id);
                let p = &k.param;
                let v = hold.map(|h| h.1).or(view.map(|v| v.v)).unwrap_or(p.norm(p.default) as f32);
                let text = hold.and_then(|h| h.2.clone()).or(view.map(|v| v.text.clone()).filter(|t| !t.is_empty())).unwrap_or_else(|| super::true_minus(p.text(p.plain(v as f64))));
                let zero = if p.min < 0.0 && p.max > 0.0 { p.norm(0.0) as f32 } else { 0.0 };
                let col = if hold.is_some() { theme::c(theme::ACCENT) } else { theme::c(theme::FG_2) };
                let readers = inside.readers(&k.id).iter().map(|&n| inside.nodes[n].name.clone()).collect::<Vec<_>>().join(", ");
                let mut words = format!("{} {text}: drag up or down (Shift: fine) · Option-click: its default", k.label);
                words.push_str(&if readers.is_empty() { " · no block reads it".to_string() } else { format!(" · read by {readers}") });
                let i2 = id.clone();
                crate::info::tip(div().id(SharedString::from(format!("inside-knob-{}", k.id))), words).role(gpui::Role::Slider).aria_label(SharedString::from(k.label.clone()))
                    .h(px(HEAD_H)).flex().items_center().gap(px(theme::SPACE_TIGHT)).px(px(theme::SPACE_TIGHT)).rounded(px(theme::R2))
                    .bg(theme::c(if lit_on { theme::ACCENT_WASH } else { theme::FILL_3 })).whitespace_nowrap().overflow_hidden()
                    .on_mouse_down(MouseButton::Left, cx.listener(move |v, ev: &MouseDownEvent, _, cx| { cx.stop_propagation(); v.knob_down(i2.clone(), f32::from(ev.position.y), ev.modifiers.alt, cx) }))
                    .child(canvas(|_, _, _| (), move |b, _, window, _| crate::kit::knob::paint_lit(window, b, v, zero, false, col)).flex_none().size(px(theme::H_CTL_SM)))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(k.label.clone()))
                    .child(div().flex_none().text_size(px(theme::T_MICRO)).text_color(theme::c(if hold.is_some() { theme::FG } else { theme::FG_2 })).child(text))
            }));

        // The picked block's signals at the foot: each input's scope and its output's.
        let foot = self.pick.and_then(|n| inside.nodes.get(n).map(|node| (n, node))).map(|(n, node)| {
            let t = taps.clone().unwrap_or_default();
            let me = cx.entity().downgrade();
            let (listening, bypassed, through) = (self.ask.listen == Some(n), self.ask.bypass.map(|b| b.0) == Some(n), node.through);
            let about = format!("{} ({}): ", node.name, node.kind);
            let mut scopes: Vec<gpui::AnyElement> = vec![];
            for (j, q) in t.ins.iter().enumerate() {
                let name = model::input_names(&node.kind).get(j).map_or_else(|| format!("Input {}", j + 1), |n| capital(n));
                scopes.push(scope(format!("inside-scope-{n}-{j}"), name, q.iter().copied().collect(), playing));
            }
            scopes.push(scope(format!("inside-scope-{n}-out"), "Output".into(), t.out.iter().copied().collect(), playing));
            div().flex_none().flex().flex_col().gap(px(theme::SPACE_TIGHT)).p(px(theme::SPACE_GAP)).bg(theme::c(theme::FILL_2)).border_t_1().border_color(crate::kit::line::clear())
                .child(crate::kit::line::edge(crate::kit::line::Side::Top))
                .child(div().flex().items_center().gap(px(theme::SPACE_TIGHT))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(theme::c(theme::FG_2)).child(format!("{} · {}", node.name, node.about)))
                    .child({ let me = me.clone(); Push::new("inside-listen", "Listen Here").small().tone(if listening { Tone::Lit } else { Tone::Plain }).disabled(!node.sound)
                        .info(if node.sound { "Hear the device as if it ended at this block: only you, never in exports" } else { "This block moves others: there's no sound to hear at it" })
                        .on_click(move |_, _, cx| { let _ = me.update(cx, |v, cx| v.listen(n, cx)); }) })
                    .child({ let me = me.clone(); Push::new("inside-bypass", "Bypass Block").small().tone(if bypassed { Tone::Lit } else { Tone::Plain })
                        .info("Play the device without this block (its input passes through): only you, never in exports")
                        .on_click(move |_, _, cx| { let _ = me.update(cx, |v, cx| v.bypass(n, through, cx)); }) })
                    .child({ let me = me.clone(); let about = about.clone(); Push::new("inside-ask", format!("Ask {} about {}…", crate::panels::side::agent_name(), node.name)).small()
                        .info("Change with Claude, with this block named")
                        .on_click(move |_, w, cx| { let a = about.clone(); let _ = me.update(cx, |v, cx| v.ask_claude(a, w, cx)); }) }))
                .child(div().id("inside-scopes").flex().gap(px(theme::SPACE_GAP)).overflow_x_scroll().children(scopes))
        });

        let menu = self.menu.and_then(|(n, at)| {
            (n < inside.nodes.len()).then(|| {
                let items = self.menu_items(&inside, n, cx);
                let me = cx.entity().downgrade();
                let close = move |_: &mut Window, cx: &mut gpui::App| { let _ = me.update(cx, |v, cx| { v.menu = None; cx.notify() }); };
                deferred(anchored().position(point(px(at.0), px(at.1))).snap_to_window_with_margin(theme::sp(2.)).child(div().occlude().child(Menu::new("inside-menu", items).on_close(close))))
            })
        });
        let _ = window;
        root.on_mouse_move(cx.listener(|v, ev: &gpui::MouseMoveEvent, _, cx| if v.drag.is_some() { v.knob_move(f32::from(ev.position.y), ev.modifiers.shift, cx) }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _, _, cx| v.knob_up(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|v, _, _, cx| v.knob_up(cx)))
            .child(div().flex().flex_1().min_h_0()
                .child(knobs)
                .child(div().id("inside-graph").flex_1().min_w_0().overflow_scroll().track_scroll(&self.scroll).p(px(theme::SPACE_SECTION)).child(graph)))
            .children(foot)
            .children(menu)
            .into_any_element()
    }
}

impl DevicePanel {
    /// The slot's knobs as the card has them (values and words), for the Inside window's column.
    pub(super) fn inside_knob_views(&self, track: &str, key: &str, cx: &gpui::App) -> Vec<super::KnobView> {
        self.slot_of(track, key, cx).map(|(_, s)| self.knobs_of_all(track, &s, cx).0).unwrap_or_default()
    }
    /// The knob held now on this slot (by the card or the Inside window): its id, value and words.
    pub(super) fn inside_held(&self, track: &str, key: &str, cx: &gpui::App) -> Option<(String, f32, Option<String>)> {
        let d = self.knob.as_ref().filter(|d| d.track == track && d.key == key)?;
        let text = self.slot_of(track, key, cx).and_then(|(t, _)| self.knob_text(&t, key, d.i, cx));
        Some((d.id.clone(), d.v, text))
    }
    /// A press on a knob in the Inside window: what a press on the card's does.
    pub(super) fn inside_knob_down(&mut self, track: &str, key: &str, id: &str, y: f32, alt: bool, cx: &mut Context<Self>) {
        let Some((_, s)) = self.slot_of(track, key, cx) else { return };
        let Some(k) = self.knobs_of_all(track, &s, cx).0.into_iter().find(|k| k.id == id) else { return };
        self.knob_down(track, &s, &k, y, alt, cx);
    }
    pub(super) fn inside_knob_move(&mut self, y: f32, shift: bool, cx: &mut Context<Self>) {
        let Some(d) = &self.knob else { return };
        if d.held { return; }
        let v = crate::kit::knob::drag(d.v0, d.y0 - y, shift);
        self.knob_to(v, cx);
    }
    pub(super) fn inside_knob_end(&mut self, cx: &mut Context<Self>) { self.knob_end(cx); }

    /// Whether the slot is a device made with Claude (its Show Plug-In Window opens the Inside window).
    pub(super) fn is_device_slot(&self, track: &str, key: &str, cx: &gpui::App) -> bool {
        let d = self.doc.read(cx);
        d.song.tracks.iter().chain(d.song.returns.iter()).chain(d.song.main.iter()).find(|t| t.id == track)
            .is_some_and(|t| t.fx.iter().any(|s| s.key == key && s.plugin == editor_core::devices::PLUGIN_ID))
    }

    /// The device's Inside window: opens it, or closes it when it is open (the card's wrench, like a plug-in's window).
    pub(super) fn toggle_inside(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        let k = (track.to_string(), key.to_string());
        if let Some(h) = self.inside_windows.remove(&k) {
            let _ = h.update(cx, |v, window, cx| { v.closed(cx); window.remove_window() });
            return cx.notify();
        }
        if self.inside_opening.remove(&k) { return cx.notify(); }
        let Some(live) = self.live.clone() else { return };
        let name = self.doc.read(cx).song.tracks.iter().chain(self.doc.read(cx).song.returns.iter()).chain(self.doc.read(cx).song.main.iter())
            .find(|t| t.id == track).and_then(|t| t.fx.iter().find(|s| s.key == key)).map(|s| s.name.clone()).unwrap_or_default();
        let title = if name.is_empty() { "Inside".to_string() } else { format!("Inside · {name}") };
        let (w, h) = self.doc.read(cx).song.tracks.iter().chain(self.doc.read(cx).song.returns.iter()).chain(self.doc.read(cx).song.main.iter())
            .find(|t| t.id == track).and_then(|t| t.fx.iter().find(|s| s.key == key))
            .and_then(|s| editor_core::chains::Chains::slot_state(s, self.doc.read(cx).edit.plugin_states()))
            .and_then(|st| editor_core::devices::inside_of_state(&st)).map_or((theme::P_SHEET_LG, theme::P_SHEET), |i| window_size(&i));
        let (me, doc, (t2, k2)) = (cx.entity().downgrade(), self.doc.clone(), k.clone());
        let opts = gpui::WindowOptions {
            titlebar: Some(gpui::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
            kind: gpui::WindowKind::Floating,
            window_bounds: Some(gpui::WindowBounds::Windowed(Bounds::centered(None, size(px(w), px(h)), cx))),
            ..Default::default()
        };
        let back = k.clone();
        // GPUI opens windows on the next turn of the loop (0.3.0): the handle comes back in a task.
        let opening = cx.open_window(theme::p3_window(opts), move |window, cx| {
            let me2 = me.clone();
            let view = cx.new(|cx| InsideView::new(me, doc, live, t2, k2, cx));
            let v2 = view.downgrade();
            window.on_window_should_close(cx, move |_, cx| {
                if let Some(v) = v2.upgrade() { v.read(cx).closed(cx); }
                let _ = me2.update(cx, |p, cx| { p.inside_windows.remove(&back); cx.notify() });
                true
            });
            view
        });
        self.inside_opening.insert(k.clone());
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            let _ = this.update(cx, |p, cx| {
                let wanted = p.inside_opening.remove(&k);
                match opened {
                    Ok(h) if wanted => { p.inside_windows.insert(k, h); }
                    Ok(h) => { let _ = h.update(cx, |v, window, cx| { v.closed(cx); window.remove_window() }); }
                    Err(_) => {}
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUCK: &str = r#"name = "Ducking Delay"
[params]
time = { range = [10, 1000], unit = "ms", default = 375 }
mix = { range = [0, 1], default = 0.3 }
[blocks]
dly = { kind = "delay", max_ms = 2000, time = "time", feedback = "0.35 + 0.1 * out" }
out = { kind = "mix", dry = "in", wet = "dly * mix" }
"#;

    #[test]
    fn blocks_stand_in_running_order_left_to_right_and_never_overlap() {
        let i = editor_core::devices::inside_of_source(DUCK).unwrap();
        let l = layout(&i);
        let dly = i.nodes.iter().position(|n| n.name == "dly").unwrap();
        let out = i.nodes.iter().position(|n| n.name == "out").unwrap();
        assert!(l.boxes[dly].right() < l.boxes[out].left(), "the delay runs before the mix");
        assert!(l.sources.iter().all(|s| s.right() < l.boxes[dly].left()), "what it hears stands left of every block");
        for (a, x) in l.boxes.iter().enumerate() {
            for y in &l.boxes[a + 1..] { assert!(!x.intersects(y), "blocks overlap"); }
        }
        assert!(l.size.0 >= f32::from(l.boxes[out].right()) && l.size.1 > 0.0);
    }

    #[test]
    fn a_scope_number_is_short() {
        assert_eq!(fmt_value(0.5), "0.50");
        assert_eq!(fmt_value(120.0), "120");
        assert_eq!(fmt_value(2400.0), "2.4k");
        assert_eq!(fmt_value(48000.0), "48k");
        assert_eq!(capital("feedback"), "Feedback");
    }
}
