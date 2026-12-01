//! The lanes' pointer, keys and picker (web/src/arrange/autoEdit.ts down, move, up, dblclick). `Lanes` is one GPUI entity
//! the timeline owns: the root hands it presses, moves, releases and keys in canvas coordinates and asks for a `Frame` to
//! paint. Writes go through `ops::commit` to the shared `Doc`.
//!
//! A press on a point picks it up (Shift adds to the pick; Option-click or a double-click deletes it); on the line, a click
//! adds a point and a drag moves that stretch of the line up or down; in free lane space a click adds a point at that
//! height and a drag places it where it is let go. The name bar and edges of a clip under the line stay the clip's.
use super::geo::{hit, in_rect, own_buttons, picker_rect, Geo, LaneHit, OwnBtn, MAIN};
use super::ops::{self, commit, commit_read};
use super::record::AutoMode;
use crate::mixer::Mix;
use super::paint::{Frame, RowFrame};
use crate::rows::Slot;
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
    /// Main's row: its top under the arrangement's top and its height (None before the first paint). Main sits outside
    /// `geo.rows`' tracks; its own automation rows follow it (`Rows::auto_h` each).
    pub main: Option<(f32, f32)>,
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
struct Drag { node: String, target: String, ti: usize, own: Option<usize>, kind: Kind, start: (f32, f32), cur: (f32, f32), moved: bool, mods: Mods, grab_tick: f64, geo: Geo }

#[derive(Clone, Debug, Default)]
struct Sel { node: String, target: String, ids: BTreeSet<String> }

struct MenuAt { track: String, at: (f32, f32), w: f32 }

/// The lane under a pointer: its track, what it automates, and which own row it sits in (None: over the track's clips).
struct Under { ti: usize, node: String, target: String, own: Option<usize>, geo: Geo }

pub struct Lanes {
    /// A shows or hides every lane (web: st.autoShow).
    pub show: bool,
    picks: HashMap<String, String>,
    /// The lanes shown in their own rows under a track, after the one over its clips (web: st.autoShown, per person).
    own: HashMap<String, Vec<String>>,
    sel: Sel,
    drag: Option<Drag>,
    hover: Option<(String, String, String)>,
    menu: Option<MenuAt>,
}
impl Default for Lanes {
    fn default() -> Lanes { Lanes { show: true, picks: HashMap::new(), own: HashMap::new(), sel: Sel::default(), drag: None, hover: None, menu: None } }
}

impl Lanes {
    /// The lane a track shows: the one picked, else Volume (Pan when only Pan has points).
    pub fn shown(&self, song: &Song, node: &str) -> String {
        if let Some(t) = self.picks.get(node) { return t.clone(); }
        let has = |t: &str| !ops::points(song, node, t).is_empty();
        if !has("vol") && has("pan") { "pan".into() } else { "vol".into() }
    }
    /// Picking a lane that already has its own row swaps the two (web autoEdit.ts setTarget).
    pub fn pick(&mut self, node: &str, target: &str, was: &str) {
        if let Some(t) = self.own.get_mut(node).and_then(|o| o.iter_mut().find(|t| *t == target)) { *t = was.to_string(); }
        self.picks.insert(node.to_string(), target.to_string());
        self.sel = Sel::default();
    }
    /// The lanes in their own rows under a track, top to bottom.
    pub fn own_of(&self, node: &str) -> &[String] { self.own.get(node).map_or(&[], |v| v) }
    /// How many own rows each track has (what `Rows` lays out), then Main's (`main`: its lane node) last: none while
    /// automation is hidden.
    pub fn own_counts(&self, tl: &Project, main: Option<&str>) -> Vec<usize> {
        let n = |id: &str| if self.show { self.own_of(id).len() } else { 0 };
        tl.tracks.iter().map(|t| n(&t.id)).chain(std::iter::once(main.map_or(0, n))).collect()
    }
    /// Shows `target` in its own row under the track, or takes the row away (the points stay). The lane over the clips can't.
    pub fn set_own(&mut self, node: &str, target: &str, on: bool) {
        let v = self.own.entry(node.to_string()).or_default();
        v.retain(|t| t != target);
        if on { v.push(target.to_string()); }
        if v.is_empty() { self.own.remove(node); }
        self.sel = Sel::default();
    }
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
    /// The lane under arrangement-relative `ay`: the track's own row shows its first lane, an own row its lane.
    fn under(&self, env: &Env, ay: f32) -> Option<Under> {
        if ay < 0.0 { return None; }
        if let Some(u) = self.under_main(env, ay) { return u; }
        let (ti, own) = match env.geo.rows.at(ay + env.geo.y_px)? { Slot::Track(t) => (t, None), Slot::Auto(t, k) => (t, Some(k)), Slot::Lane(..) => return None };
        let node = env.tl.tracks.get(ti)?.id.clone();
        let (target, geo) = match own {
            None => (self.shown(env.song, &node), env.geo.clone()),
            Some(k) => (self.own_of(&node).get(k)?.clone(), env.geo.own(ti, k)),
        };
        Some(Under { ti, node, target, own, geo })
    }
    /// Main's block (its row, then its own rows) when `ay` is on it: Some(its lane, if it has one there).
    fn under_main(&self, env: &Env, ay: f32) -> Option<Option<Under>> {
        let (top, h) = env.main?;
        let node = ops::main_node(env.song)?;
        let (auto_h, n) = (env.geo.rows.auto_h(), if self.show { self.own_of(node).len() } else { 0 });
        if ay < top || ay >= top + h + n as f32 * auto_h { return None; }
        let own = (ay >= top + h).then(|| (((ay - top - h) / auto_h) as usize).min(n.saturating_sub(1)));
        Some(self.lane_in(env, node, own))
    }
    /// Main's lane in its row (`own` None: the one over its row) or in own row `k`.
    fn lane_in(&self, env: &Env, node: &str, own: Option<usize>) -> Option<Under> {
        let (top, h) = env.main?;
        let (target, geo) = match own {
            None => (self.shown(env.song, node), env.geo.main_row(top, h)),
            Some(k) => (self.own_of(node).get(k)?.clone(), env.geo.main_row(top + h + k as f32 * env.geo.rows.auto_h(), env.geo.rows.auto_h())),
        };
        Some(Under { ti: MAIN, node: node.to_string(), target, own, geo })
    }
    /// The geometry of a lane's row (a held drag follows the view).
    fn geo_of(env: &Env, ti: usize, own: Option<usize>) -> Geo {
        match (ti == MAIN, own, env.main) {
            (true, None, Some((top, h))) => env.geo.main_row(top, h),
            (true, Some(k), Some((top, h))) => env.geo.main_row(top + h + k as f32 * env.geo.rows.auto_h(), env.geo.rows.auto_h()),
            (false, Some(k), _) => env.geo.own(ti, k),
            _ => env.geo.clone(),
        }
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
        if ax < 0.0 { return (false, None); }
        let Some(Under { ti, node, target, own, geo: g }) = self.under(env, ay) else { return (false, None) };
        let pts = ops::points(env.song, &node, &target);
        let st = ops::static_value(env.song, &node, &target);
        let clip = if own.is_some() || ti == MAIN { None } else { crate::edit::hit(env.tl, ax, ay, g.x_beats, g.y_px, g.ppb, &g.rows) };
        let drag = |kind: Kind, grab_tick: f64| Drag { node: node.clone(), target: target.clone(), ti, own, kind, start: (ax, ay), cur: (ax, ay), moved: false, mods: m, grab_tick, geo: g.clone() };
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
            d.geo = Self::geo_of(env, d.ti, d.own);
            d.moved |= (ax - d.start.0).abs() > DRAG_PX || (ay - d.start.1).abs() > DRAG_PX;
            return true;
        }
        if !self.show { return false; }
        let now = self.under(env, ay).filter(|_| ax >= 0.0).and_then(|u| {
            let Under { ti, node, target, geo, .. } = u;
            let pts = ops::points(env.song, &node, &target);
            match hit(&geo, ti, pts, &target, ops::static_value(env.song, &node, &target), ax, ay) {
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
        if ax < 0.0 { return None; }
        let Under { ti, node, target, geo, .. } = self.under(env, ay)?;
        let pts = ops::points(env.song, &node, &target);
        let name = super::values::name(&target);
        match hit(&geo, ti, pts, &target, ops::static_value(env.song, &node, &target), ax, ay) {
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

    /// A press in the track headers: the picker chip opens the lane menu; in an own row's header Read, Off and Hide act.
    /// True when it was on one of them.
    pub fn header_down(&mut self, env: &Env, doc: &Entity<Doc>, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        if !self.show { return false; }
        if let Some((top, h)) = env.main {
            if let Some(node) = ops::main_node(env.song) {
                let (ay, auto_h, n) = (y - env.ruler_h, env.geo.rows.auto_h(), self.own_of(node).len());
                if ay >= top && ay < top + h + n as f32 * auto_h {
                    if ay < top + h {
                        let r = picker_rect(0.0, top + env.ruler_h);
                        if !in_rect(r, x, y) { return false; }
                        self.menu = Some(MenuAt { track: node.to_string(), at: (env.origin.0 + r.0, env.origin.1 + r.1 + r.3 + 2.0), w: r.2 });
                        cx.notify();
                        return true;
                    }
                    let k = (((ay - top - h) / auto_h) as usize).min(n.saturating_sub(1));
                    let Some(target) = self.own_of(node).get(k).cloned() else { return false };
                    let rt = top + h + k as f32 * auto_h + env.ruler_h;
                    let Some((b, _)) = own_buttons(0.0, rt).into_iter().find(|(_, r)| in_rect(*r, x, y)) else { return false };
                    match b {
                        OwnBtn::Read => commit_read(doc, node, &target, true, cx),
                        OwnBtn::Off => commit_read(doc, node, &target, false, cx),
                        OwnBtn::Hide => self.set_own(node, &target, false),
                    }
                    cx.notify();
                    return true;
                }
            }
        }
        let Some(slot) = env.geo.rows.at(y - env.ruler_h + env.geo.y_px) else { return false };
        match slot {
            Slot::Track(ti) if ti < env.tl.tracks.len() => {
                let r = picker_rect(0.0, env.geo.row_top(ti) + env.ruler_h);
                if !in_rect(r, x, y) { return false; }
                self.menu = Some(MenuAt { track: env.tl.tracks[ti].id.clone(), at: (env.origin.0 + r.0, env.origin.1 + r.1 + r.3 + 2.0), w: r.2 });
                cx.notify();
                true
            }
            Slot::Auto(ti, k) => {
                let Some(node) = env.tl.tracks.get(ti).map(|t| t.id.clone()) else { return false };
                let Some(target) = self.own_of(&node).get(k).cloned() else { return false };
                let top = env.geo.rows.auto_top(ti, k) - env.geo.y_px + env.ruler_h;
                let hitb = own_buttons(0.0, top).into_iter().find(|(_, r)| in_rect(*r, x, y));
                let Some((b, _)) = hitb else { return false };
                match b {
                    OwnBtn::Read => commit_read(doc, &node, &target, true, cx),
                    OwnBtn::Off => commit_read(doc, &node, &target, false, cx),
                    OwnBtn::Hide => self.set_own(&node, &target, false),
                }
                cx.notify();
                true
            }
            _ => false,
        }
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
        // Main's lanes last (its block sits under the tracks), then the tracks in view.
        let main_node = env.main.and(ops::main_node(env.song)).map(str::to_string);
        let nodes = rows.start..rows.end.min(env.tl.tracks.len());
        let todo = nodes.map(|ti| (ti, self.lane_of(env, ti))).chain(main_node.map(|n| { let t = self.shown(env.song, &n); (MAIN, Some((n, t))) }));
        for (ti, lane) in todo {
            let Some((node, first)) = lane else { continue };
            let own = self.own_of(&node);
            let lanes = std::iter::once((None, first)).chain(own.iter().enumerate().map(|(k, t)| (Some(k), t.clone())));
            for (k, target) in lanes {
            let mut pts = ops::points(env.song, &node, &target).to_vec();
            if let Some(d) = self.drag.as_ref().filter(|d| d.moved && d.node == node && d.target == target && d.own == k) {
                pts = plan::preview(&pts, &Self::plan_of(d, env.song));
            }
            let here = self.sel.node == node && self.sel.target == target;
            out.push(RowFrame {
                ti, own: k, label: self.label_of(env.song, &node, &target), read: ops::reads(env.song, &node, &target), static_v: ops::static_value(env.song, &node, &target),
                sel: if here { self.sel.ids.clone() } else { BTreeSet::new() },
                hover: self.hover.as_ref().filter(|h| h.0 == node && h.1 == target).map(|h| h.2.clone()),
                pts, target,
            });
            }
        }
        Frame { show: true, rows: out, main: env.main, auto_h: env.geo.rows.auto_h() }
    }
    /// A lane's name for a header: "Volume", "Pan", or a plug-in's name and parameter.
    fn label_of(&self, song: &Song, node: &str, target: &str) -> String {
        ops::options(song, node).into_iter().find(|o| o.0 == target).map_or_else(|| name(target), |o| o.1)
    }

    // ---------- the picker menu ----------

    fn menu_items(&self, this: &Entity<Lanes>, doc: &Entity<Doc>, mix: &Entity<Mix>, mode: AutoMode, song: &Song, track: &str) -> Vec<MenuItem> {
        let cur = self.shown(song, track);
        let mut items = vec![MenuItem::Heading("Lane".into())];
        for (target, label) in ops::options(song, track).into_iter().take(MENU_MAX) {
            let (this, node, t, cur0) = (this.clone(), track.to_string(), target.clone(), cur.clone());
            items.push(MenuItem::new(label, move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| { l.pick(&node, &t, &cur0); cx.notify(); }); }).checked(target == cur));
        }
        items.push(MenuItem::Divider);
        items.push(self.own_sub(this, song, track));
        items.push(MenuItem::Divider);
        let read = ops::reads(song, track, &cur);
        // Off (shared), Read (shared), Touch and Latch (mine: they record my moves while playing, and play as Read).
        for (label, m) in [("Off", None), ("Read", Some(AutoMode::Read)), ("Touch", Some(AutoMode::Touch)), ("Latch", Some(AutoMode::Latch))] {
            let (doc, mix, node, t) = (doc.clone(), mix.clone(), track.to_string(), cur.clone());
            let checked = match m { None => !read, Some(m) => read && m == mode };
            items.push(MenuItem::new(label, move |_: &mut Window, cx: &mut App| {
                mix.update(cx, |x, cx| x.set_auto_mode(&node, m.unwrap_or_default(), cx));
                crate::mixer::flush_auto(&mix, &doc, cx);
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
    /// "Show in Own Lane": each lane but the one over the clips, checked when it has its own row (web autoEdit.ts menu).
    pub fn own_sub(&self, this: &Entity<Lanes>, song: &Song, track: &str) -> MenuItem {
        let (cur, mine) = (self.shown(song, track), self.own_of(track));
        let items = ops::options(song, track).into_iter().take(MENU_MAX).filter(|(t, _)| *t != cur).map(|(target, label)| {
            let on = mine.contains(&target);
            let (this, node, t, cur) = (this.clone(), track.to_string(), target, cur.clone());
            // Opening a row pins the lane over the clips, so a first point on the row's lane can't make both show it.
            MenuItem::new(label, move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| {
                if !on { l.picks.entry(node.clone()).or_insert_with(|| cur.clone()); }
                l.set_own(&node, &t, !on); cx.notify();
            }); }).checked(on)
        }).collect();
        MenuItem::sub("Show in Own Lane", items)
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
