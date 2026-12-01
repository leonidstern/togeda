//! The lanes' pointer, keys and picker (web/src/arrange/autoEdit.ts down, move, up, dblclick). `Lanes` is one GPUI entity
//! the timeline owns: the root hands it presses, moves, releases and keys in canvas coordinates and asks for a `Frame` to
//! paint. Writes go through `ops::commit` to the shared `Doc`.
//!
//! A press on a point picks it up (Shift adds to the pick; Option-click or a double-click deletes it); on the line, a click
//! adds a point and a drag moves that stretch of the line up or down; in free lane space a click adds a point at that
//! height and a drag places it where it is let go. The name bar and edges of a clip under the line stay the clip's.
use super::geo::{hit, in_rect, picker_rect, Geo, LaneHit};
use super::ops::{self, commit, commit_read};
use super::record::AutoMode;
use crate::mixer::Mix;
use super::paint::{Frame, RowFrame};
use super::plan::{self, LaneEdit};
use super::values::{from_frac, name, value_at};
use crate::edit::Zone;
use crate::kit::menu::{Menu, MenuItem};
use crate::panels::state::Doc;
use gpui::{AnyElement, App, Context, Entity, IntoElement, Window, anchored, deferred, div, point, prelude::*, px};
use project::types::AutoPt;
use project::{Project, Song, PPQ};
use std::collections::{BTreeSet, HashMap};

/// Pointer travel before a press counts as a drag, in px.
const DRAG_PX: f32 = 3.0;
/// The picker lists at most this many lanes.
const MENU_MAX: usize = 60;

/// What the timeline knows right now: the timeline view, the song, the view's geometry and where the canvas sits.
pub struct Env<'a> {
    pub tl: &'a Project,
    pub song: &'a Song,
    pub geo: Geo,
    pub header_w: f32,
    pub ruler_h: f32,
    /// The canvas's top-left in the window (a menu opens in window coordinates).
    pub origin: (f32, f32),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    /// Cmd frees the pointer from the grid.
    pub cmd: bool,
}

#[derive(Clone, Debug)]
enum Kind {
    /// Points picked up (the selection when the grabbed one is in it).
    Points { orig: Vec<AutoPt> },
    /// The line between the points around the press, moved up or down.
    Line { ends: Vec<AutoPt>, line_v: f64 },
    /// Free lane space (or a lane with no points yet): a point goes where the pointer is let go.
    Place,
}
/// Positions are arrangement-relative (right of the headers, under the ruler), as `edit::hit` takes them.
#[derive(Clone, Debug)]
struct Drag { node: String, target: String, ti: usize, kind: Kind, start: (f32, f32), cur: (f32, f32), moved: bool, mods: Mods, grab_tick: f64, geo: Geo }

#[derive(Clone, Debug, Default)]
struct Sel { node: String, target: String, ids: BTreeSet<String> }

struct MenuAt { track: String, at: (f32, f32), w: f32 }

pub struct Lanes {
    /// A shows or hides every lane (web: st.autoShow).
    pub show: bool,
    picks: HashMap<String, String>,
    sel: Sel,
    drag: Option<Drag>,
    hover: Option<(String, String, String)>,
    menu: Option<MenuAt>,
}
impl Default for Lanes {
    fn default() -> Lanes { Lanes { show: true, picks: HashMap::new(), sel: Sel::default(), drag: None, hover: None, menu: None } }
}

impl Lanes {
    /// The lane a track shows: the one picked, else Volume (Pan when only Pan has points).
    pub fn shown(&self, song: &Song, node: &str) -> String {
        if let Some(t) = self.picks.get(node) { return t.clone(); }
        let has = |t: &str| !ops::points(song, node, t).is_empty();
        if !has("vol") && has("pan") { "pan".into() } else { "vol".into() }
    }
    pub fn pick(&mut self, node: &str, target: &str) { self.picks.insert(node.to_string(), target.to_string()); self.sel = Sel::default(); }
    pub fn selected(&self) -> &BTreeSet<String> { &self.sel.ids }
    pub fn dragging(&self) -> bool { self.drag.is_some() }
    pub fn cancel(&mut self) { self.drag = None; }
    pub fn menu_open(&self) -> bool { self.menu.is_some() }
    /// The track whose picker menu is open.
    pub fn menu_track(&self) -> Option<&str> { self.menu.as_ref().map(|m| m.track.as_str()) }

    fn lane_of(&self, env: &Env, ti: usize) -> Option<(String, String)> {
        let node = env.tl.tracks.get(ti)?.id.clone();
        let target = self.shown(env.song, &node);
        Some((node, target))
    }
    fn rel(env: &Env, x: f32, y: f32) -> (f32, f32) { (x - env.header_w, y - env.ruler_h) }

    // ---------- pointer ----------

    /// A press in the arrangement (canvas coordinates). True when a lane took it; a press the clips take lets go of the
    /// picked points, so Delete goes to the clips then.
    pub fn down(&mut self, env: &Env, doc: &Entity<Doc>, x: f32, y: f32, m: Mods, clicks: usize, cx: &mut Context<Self>) -> bool {
        let (took, edit) = self.press(env, x, y, m, clicks);
        if let Some(e) = edit { commit(doc, &e, cx); }
        if took { cx.notify(); }
        took
    }
    /// `down` without the write: whether a lane took the press and the edit it makes at once (a delete), if any.
    pub fn press(&mut self, env: &Env, x: f32, y: f32, m: Mods, clicks: usize) -> (bool, Option<LaneEdit>) {
        let (took, edit) = if self.show { self.press_on(env, x, y, m, clicks) } else { (false, None) };
        if !took { self.sel = Sel::default(); }
        (took, edit)
    }
    fn press_on(&mut self, env: &Env, x: f32, y: f32, m: Mods, clicks: usize) -> (bool, Option<LaneEdit>) {
        let (ax, ay) = Self::rel(env, x, y);
        let g = env.geo.clone();
        let Some(ti) = g.row_at(ay).filter(|&r| r < env.tl.tracks.len()).filter(|_| ax >= 0.0) else { return (false, None) };
        let Some((node, target)) = self.lane_of(env, ti) else { return (false, None) };
        let pts = ops::points(env.song, &node, &target);
        let st = ops::static_value(env.song, &node, &target);
        let clip = crate::edit::hit(env.tl, ax, ay, g.x_beats, g.y_px, g.ppb, &g.rows);
        let drag = |kind: Kind, grab_tick: f64| Drag { node: node.clone(), target: target.clone(), ti, kind, start: (ax, ay), cur: (ax, ay), moved: false, mods: m, grab_tick, geo: g.clone() };
        match hit(&g, ti, pts, &target, st, ax, ay) {
            LaneHit::Point(id) => {
                if m.alt || clicks >= 2 {
                    self.sel = Sel::default();
                    return (true, Some(plan::remove_points(&node, &target, &[id])));
                }
                if self.sel.node != node || self.sel.target != target { self.sel = Sel { node: node.clone(), target: target.clone(), ids: BTreeSet::new() }; }
                if m.shift { self.sel.ids.insert(id.clone()); } else if !self.sel.ids.contains(&id) { self.sel.ids = BTreeSet::from([id.clone()]); }
                let orig: Vec<AutoPt> = pts.iter().filter(|p| self.sel.ids.contains(&p.id)).cloned().collect();
                let grab = pts.iter().find(|p| p.id == id).map_or(0.0, |p| p.tick);
                self.drag = Some(drag(Kind::Points { orig }, grab));
                (true, None)
            }
            LaneHit::Line { tick } => {
                if clip.as_ref().is_some_and(|h| h.zone != Zone::Body) { return (false, None); } // the name bar and edges are the clip's
                self.sel = Sel::default();
                let kind = if pts.is_empty() { Kind::Place } else { Kind::Line { ends: plan::ends_at(pts, tick), line_v: value_at(pts, &target, g.snap_tick(tick, m.cmd)) } };
                self.drag = Some(drag(kind, tick));
                (true, None)
            }
            LaneHit::Empty { tick, .. } => {
                // Free space is the lane's; over a clip it stays the clip's, except Option-click, which adds a point.
                if clip.as_ref().is_some_and(|h| !(m.alt && h.zone == Zone::Body)) { return (false, None); }
                if !m.shift { self.sel = Sel::default(); }
                self.drag = Some(drag(Kind::Place, tick));
                (true, None)
            }
        }
    }

    /// The pointer moved, button held (a drag) or not (hover). True when something changed that needs a repaint.
    pub fn moved(&mut self, env: &Env, x: f32, y: f32, m: Mods) -> bool {
        let (ax, ay) = Self::rel(env, x, y);
        if let Some(d) = self.drag.as_mut() {
            d.cur = (ax, ay);
            d.mods = Mods { shift: m.shift, alt: d.mods.alt, cmd: m.cmd };
            d.geo = env.geo.clone();
            d.moved |= (ax - d.start.0).abs() > DRAG_PX || (ay - d.start.1).abs() > DRAG_PX;
            return true;
        }
        if !self.show { return false; }
        let now = env.geo.row_at(ay).filter(|&r| r < env.tl.tracks.len()).filter(|_| ax >= 0.0).and_then(|ti| {
            let (node, target) = self.lane_of(env, ti)?;
            let pts = ops::points(env.song, &node, &target);
            match hit(&env.geo, ti, pts, &target, ops::static_value(env.song, &node, &target), ax, ay) {
                LaneHit::Point(id) => Some((node, target, id)),
                _ => None,
            }
        });
        let changed = now != self.hover;
        self.hover = now;
        changed
    }

    /// The info bar's words for the lane under the pointer (canvas coordinates): a point, the line, or None where the
    /// clips speak for themselves.
    pub fn words(&self, env: &Env, x: f32, y: f32) -> Option<String> {
        if !self.show { return None; }
        let (ax, ay) = Self::rel(env, x, y);
        let ti = env.geo.row_at(ay).filter(|&r| r < env.tl.tracks.len()).filter(|_| ax >= 0.0)?;
        let (node, target) = self.lane_of(env, ti)?;
        let pts = ops::points(env.song, &node, &target);
        let name = super::values::name(&target);
        match hit(&env.geo, ti, pts, &target, ops::static_value(env.song, &node, &target), ax, ay) {
            LaneHit::Point(id) => {
                let p = pts.iter().find(|p| p.id == id)?;
                let at = env.song.tempo.as_ref().map(|m| crate::timefmt::pos(m, p.tick)).unwrap_or_default();
                Some(format!("{name} point {} at {at}: drag to move it · Shift-click adds it to the selection · double-click or Option-click deletes it", super::values::fmt(&target, p.v)))
            }
            LaneHit::Line { tick } => {
                let v = if pts.is_empty() { ops::static_value(env.song, &node, &target) } else { value_at(pts, &target, tick) };
                Some(format!("{name} line at {}: click to add a point · drag up or down to move this stretch", super::values::fmt(&target, v)))
            }
            LaneHit::Empty { .. } => None,
        }
    }

    /// The edit a held drag would write at the pointer's place now: what `up` writes and what the frame shows.
    fn plan_of(d: &Drag, song: &Song) -> LaneEdit {
        let pts = ops::points(song, &d.node, &d.target);
        let g = d.geo.clone();
        let (top, bottom) = g.range(d.ti);
        let d_frac = ((d.start.1 - d.cur.1) / (bottom - top).max(1.0)) as f64 * if d.mods.shift { 0.1 } else { 1.0 };
        let d_ticks = (d.cur.0 - d.start.0) as f64 / g.ppb * PPQ;
        let free = d.mods.cmd;
        match &d.kind {
            Kind::Points { orig } => plan::move_points(&d.node, &d.target, orig, d.grab_tick, d_ticks, d_frac, g.step_ticks(free)),
            Kind::Line { ends, line_v } => {
                if d.moved { plan::move_segment(&d.node, &d.target, ends, d_frac) }
                else { plan::add_point(&d.node, &d.target, pts, g.snap_tick(d.grab_tick, free), *line_v) }
            }
            Kind::Place => {
                let (tick, y) = if d.moved { (d.grab_tick + d_ticks, d.cur.1) } else { (d.grab_tick, d.start.1) };
                plan::add_point(&d.node, &d.target, pts, g.snap_tick(tick, free), from_frac(&d.target, g.frac_at(d.ti, y)))
            }
        }
    }

    /// The button went up: the drag is written as one named step. True when a drag was held.
    pub fn up(&mut self, env: &Env, doc: &Entity<Doc>, cx: &mut Context<Self>) -> bool {
        let (had, edit) = self.finish(env);
        if let Some(e) = edit { commit(doc, &e, cx); }
        if had { cx.notify(); }
        had
    }
    /// `up` without the write: whether a drag was held and what it writes (a click on a point only picks it: nothing).
    pub fn finish(&mut self, env: &Env) -> (bool, Option<LaneEdit>) {
        let Some(d) = self.drag.take() else { return (false, None) };
        if matches!(d.kind, Kind::Points { .. }) && !d.moved { return (true, None); }
        (true, Some(Self::plan_of(&d, env.song)))
    }

    // ---------- header picker and keys ----------

    /// A press in the track headers: the picker chip opens the lane menu. True when it was on the chip.
    pub fn header_down(&mut self, env: &Env, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        if !self.show { return false; }
        let Some(ti) = env.geo.row_at(y - env.ruler_h).filter(|&r| r < env.tl.tracks.len()) else { return false };
        let r = picker_rect(0.0, env.geo.row_top(ti) + env.ruler_h);
        if !in_rect(r, x, y) { return false; }
        self.menu = Some(MenuAt { track: env.tl.tracks[ti].id.clone(), at: (env.origin.0 + r.0, env.origin.1 + r.1 + r.3 + 2.0), w: r.2 });
        cx.notify();
        true
    }
    /// Keys the lanes own: A shows or hides them, Delete takes the picked points out, Esc lets a drag go. True when used.
    pub fn key(&mut self, key: &str, m: Mods, doc: &Entity<Doc>, cx: &mut Context<Self>) -> bool {
        let (used, edit) = self.key_core(key, m);
        if let Some(e) = edit { commit(doc, &e, cx); }
        if used { cx.notify(); }
        used
    }
    /// `key` without the write.
    pub fn key_core(&mut self, key: &str, m: Mods) -> (bool, Option<LaneEdit>) {
        if m.cmd || m.alt { return (false, None); }
        match key {
            "a" if !m.shift => { self.show = !self.show; self.drag = None; self.menu = None; (true, None) }
            "escape" if self.drag.is_some() || self.menu.is_some() => { self.drag = None; self.menu = None; (true, None) }
            "delete" | "backspace" if self.show && !self.sel.ids.is_empty() => {
                let ids: Vec<String> = self.sel.ids.iter().cloned().collect();
                let e = plan::remove_points(&self.sel.node, &self.sel.target, &ids);
                self.sel = Sel::default();
                (true, Some(e))
            }
            _ => (false, None),
        }
    }

    // ---------- what is painted ----------

    /// The rows `rows` (track indexes in view) as the painter draws them, with a held drag's result on top.
    pub fn frame(&self, env: &Env, rows: std::ops::Range<usize>) -> Frame {
        if !self.show { return Frame::default(); }
        let mut out = vec![];
        for ti in rows.start..rows.end.min(env.tl.tracks.len()) {
            let Some((node, target)) = self.lane_of(env, ti) else { continue };
            let mut pts = ops::points(env.song, &node, &target).to_vec();
            if let Some(d) = self.drag.as_ref().filter(|d| d.moved && d.node == node && d.target == target) {
                pts = plan::preview(&pts, &Self::plan_of(d, env.song));
            }
            let here = self.sel.node == node && self.sel.target == target;
            out.push(RowFrame {
                ti, label: name(&target), read: ops::reads(env.song, &node, &target), static_v: ops::static_value(env.song, &node, &target),
                sel: if here { self.sel.ids.clone() } else { BTreeSet::new() },
                hover: self.hover.as_ref().filter(|h| h.0 == node && h.1 == target).map(|h| h.2.clone()),
                pts, target,
            });
        }
        Frame { show: true, rows: out }
    }

    // ---------- the picker menu ----------

    fn menu_items(&self, this: &Entity<Lanes>, doc: &Entity<Doc>, mix: &Entity<Mix>, mode: AutoMode, song: &Song, track: &str) -> Vec<MenuItem> {
        let cur = self.shown(song, track);
        let mut items = vec![MenuItem::Heading("Lane".into())];
        for (target, label) in ops::options(song, track).into_iter().take(MENU_MAX) {
            let (this, node, t) = (this.clone(), track.to_string(), target.clone());
            items.push(MenuItem::new(label, move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| { l.pick(&node, &t); cx.notify(); }); }).checked(target == cur));
        }
        items.push(MenuItem::Divider);
        let read = ops::reads(song, track, &cur);
        // Off (shared), Read (shared), Touch and Latch (mine: they record my moves while playing, and play as Read).
        for (label, m) in [("Off", None), ("Read", Some(AutoMode::Read)), ("Touch", Some(AutoMode::Touch)), ("Latch", Some(AutoMode::Latch))] {
            let (doc, mix, node, t) = (doc.clone(), mix.clone(), track.to_string(), cur.clone());
            let checked = match m { None => !read, Some(m) => read && m == mode };
            items.push(MenuItem::new(label, move |_: &mut Window, cx: &mut App| {
                mix.update(cx, |x, cx| x.set_auto_mode(&node, m.unwrap_or_default(), cx));
                let on = m.is_some();
                if on != ops::reads(&doc.read(cx).song, &node, &t) { commit_read(&doc, &node, &t, on, cx); }
            }).checked(checked));
        }
        if self.sel.node == track && self.sel.target == cur && !self.sel.ids.is_empty() {
            let (doc, ids, node, t) = (doc.clone(), self.sel.ids.iter().cloned().collect::<Vec<_>>(), track.to_string(), cur.clone());
            items.push(MenuItem::Divider);
            items.push(MenuItem::new("Toggle Hold", move |_: &mut Window, cx: &mut App| {
                let song = doc.read(cx).song.clone();
                commit(&doc, &plan::toggle_hold(&node, &t, ops::points(&song, &node, &t), &ids), cx);
            }));
        }
        items.push(MenuItem::Divider);
        let this = this.clone();
        items.push(MenuItem::new("Hide Automation", move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| { l.show = false; cx.notify(); }); }).key("A"));
        items
    }
    /// Closes the picker (another menu opened).
    pub fn close_menu(&mut self, cx: &mut Context<Self>) { if self.menu.take().is_some() { cx.notify(); } }
    /// The open picker as an element for the root view to add (None when closed).
    pub fn menu_element(&self, this: &Entity<Lanes>, doc: &Entity<Doc>, mix: &Entity<Mix>, mode: AutoMode, song: &Song) -> Option<AnyElement> {
        let m = self.menu.as_ref()?;
        let items = self.menu_items(this, doc, mix, mode, song, &m.track);
        let close = { let this = this.clone(); move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| { l.menu = None; cx.notify(); }); } };
        Some(deferred(anchored().position(point(px(m.at.0), px(m.at.1))).child(div().occlude().child(Menu::new("lane-menu", items).min_w(m.w).on_close(close)))).into_any_element())
    }
}
