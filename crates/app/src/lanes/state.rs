//! The lanes' pointer, keys and picker (web/src/arrange/autoEdit.ts (deleted with the web editor) down, move, up, dblclick). `Lanes` is one GPUI entity
//! the timeline owns: the root hands it presses, moves, releases and keys in canvas coordinates and asks for a `Frame` to
//! paint. Writes go through `ops::commit` to the shared `Doc`.
//!
//! A press on a point picks it up (Shift adds to the pick; Option-click or a double-click deletes it); on the line, a click
//! adds a point and a drag moves that stretch of the line up or down; in free lane space a click adds a point at that
//! height and a drag places it where it is let go. The name bar and edges of a clip under the line stay the clip's.
use super::geo::{hit, in_rect, mode_rect, own_buttons, picker_rect, Geo, LaneHit, OwnBtn, MAIN};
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
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Pointer travel before a press counts as a drag, in px.
const DRAG_PX: f32 = 3.0;
/// A selected range's edge in an automation lane takes presses this near (`hit::REACH`, Leo 2026-12-04, hit size).
pub(crate) const RANGE_EDGE_PX: f32 = editor_core::hit::REACH;
/// A freehand line keeps the points it needs to stay this close to what was drawn, in px.
const DRAW_TOL: f64 = 0.75;
/// Main's Song Tempo lane (editor_core tempo_track): drawn and edited by the timeline, not here.
const TEMPO: &str = crate::tempo_track::LANE;
/// The picker lists at most this many lanes.
const MENU_MAX: usize = 60;
/// A plug-in's parameters per page in the Show Plug-in Lane menu, once there are more than two pages of them.
const PARAM_PAGE: usize = 100;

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
    /// How far each track's pickers sit below their usual line (a name on two lines, chips wrapped under it), by track
    /// id, as last painted.
    pub name_dy: std::collections::HashMap<String, (f32, f32)>,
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
    /// Empty lane space: a drag selects a time range (`tick0` is the end that stays); a click adds `add` (tick, value).
    Range { tick0: f64, add: Option<(f64, f64)> },
    /// Option-drag: a freehand line, one (tick, fraction of the height) per pixel column (columns count from the project's
    /// start, so a scrolling view keeps its place); `last` is the newest column and its fraction. A click adds `add`.
    Draw { cols: BTreeMap<i64, (f64, f64)>, last: (i64, f64), add: (f64, f64) },
}
/// Positions are arrangement-relative (right of the headers, under the ruler), as `edit::hit` takes them.
#[derive(Clone, Debug)]
struct Drag { node: String, target: String, ti: usize, own: Option<usize>, kind: Kind, start: (f32, f32), cur: (f32, f32), moved: bool, mods: Mods, grab_tick: f64, geo: Geo,
    /// The view's left at the press (beats): the timeline scrolling at its edge moves a held point on with it.
    xb0: f64 }

#[derive(Clone, Debug, Default)]
struct Sel { node: String, target: String, ids: BTreeSet<String>, range: Option<(f64, f64)> }

/// One plug-in's parameters as Show Plug-in Lane lists them (any parameter the running plug-in reports): its slot key,
/// its name, and (parameter id, name).
#[derive(Clone, Debug, Default)]
pub struct FxLanes { pub key: String, pub name: String, pub params: Vec<(String, String)> }

/// An automation lane named for a comment: its node, target, name and the range selected on it.
pub type LaneSpot = (String, String, String, Option<(f64, f64)>);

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
    /// Names of plug-in lanes picked from Show Plug-in Lane: (node, target) → "Plug-in Parameter".
    names: HashMap<(String, String), String>,
    /// The key Main's lanes were last kept under (`follow_main`).
    main_at: Option<String>,
}
impl Default for Lanes {
    fn default() -> Lanes { Lanes { show: false, picks: HashMap::new(), own: HashMap::new(), sel: Sel::default(), drag: None, hover: None, menu: None, names: HashMap::new(), main_at: None } }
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
        if on { self.show = true; } // web autoEdit.ts: showing a lane shows automation
        let v = self.own.entry(node.to_string()).or_default();
        v.retain(|t| t != target);
        if on { v.push(target.to_string()); }
        if v.is_empty() { self.own.remove(node); }
        self.sel = Sel::default();
    }
    /// Main's lanes follow its key (`ops::main_key`) both ways: its first fader move gives it a node, Undo takes the
    /// node away, Redo brings it back; what was picked and shown moves along, so Song Tempo stays (CodeRabbit on PR 732).
    pub fn follow_main(&mut self, key: &str) {
        // None yet: picks made before the first look were kept under "main" (`main_key` with no node).
        let was = self.main_at.replace(key.to_string()).unwrap_or_else(|| "main".into());
        if was == key { return; }
        // Main's chooser open under its old key closes: its rows would act on a lane that moved (CodeRabbit on PR 732).
        if self.menu_track() == Some(was.as_str()) { self.menu = None; }
        if let Some(t) = self.picks.remove(&was) { self.picks.insert(key.to_string(), t); }
        if let Some(v) = self.own.remove(&was) { self.own.insert(key.to_string(), v); }
    }
    /// Where Main shows Song Tempo: Some(None) over its row, Some(Some(k)) in its own row k, None while hidden.
    pub fn tempo_row(&self, song: &Song) -> Option<Option<usize>> {
        let node = ops::main_key(song);
        if !self.show { return None; }
        // Asked on pointer moves: no String made (`shown` falls back to Volume or Pan, never Song Tempo).
        if self.picks.get(node).is_some_and(|t| t == TEMPO) { return Some(None); }
        self.own_of(node).iter().position(|t| t == TEMPO).map(Some)
    }
    /// View › Show Song Tempo: Main's lane over its row becomes Song Tempo (automation shown), or back to Volume.
    pub fn show_tempo(&mut self, song: &Song, on: bool) {
        let node = ops::main_key(song).to_string();
        if on {
            self.show = true;
            if self.own_of(&node).iter().any(|t| t == TEMPO) { return; }
            let was = self.shown(song, &node);
            if was != TEMPO { self.pick(&node, TEMPO, &was); }
        } else {
            self.set_own(&node, TEMPO, false);
            if self.shown(song, &node) == TEMPO { self.pick(&node, "vol", TEMPO); }
        }
    }
    pub fn selected(&self) -> &BTreeSet<String> { &self.sel.ids }
    /// The picked points as (lane node, target, ids): what the Clip View's point fields edit. None when none are picked.
    pub fn picked(&self) -> Option<(String, String, Vec<String>)> {
        (self.show && !self.sel.ids.is_empty()).then(|| (self.sel.node.clone(), self.sel.target.clone(), self.sel.ids.iter().cloned().collect()))
    }
    pub fn dragging(&self) -> bool { self.drag.is_some() }
    /// A held drag has moved past its first px (the timeline scrolls it at the edge).
    pub fn drag_moved(&self) -> bool { self.drag.as_ref().is_some_and(|d| d.moved) }
    /// The keys the held drag has now.
    pub fn drag_mods(&self) -> Option<Mods> { self.drag.as_ref().map(|d| d.mods) }
    /// Points or time picked on a lane (Delete takes them).
    pub fn any_sel(&self) -> bool { self.show && (!self.sel.ids.is_empty() || self.sel.range.is_some()) }
    pub fn cancel(&mut self) { self.drag = None; }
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
        if target == TEMPO { return (false, None); } // the timeline's (timeline_tempo.rs)
        let pts = ops::points(env.song, &node, &target);
        let st = ops::static_value(env.song, &node, &target);
        let clip = if own.is_some() || ti == MAIN { None } else { crate::edit::hit(env.tl, ax, ay, g.x_beats, g.y_px, g.ppb, &g.rows) };
        let drag = |kind: Kind, grab_tick: f64| Drag { node: node.clone(), target: target.clone(), ti, own, kind, start: (ax, ay), cur: (ax, ay), moved: false, mods: m, grab_tick, geo: g.clone(), xb0: g.x_beats };
        let found = hit(&g, ti, pts, &target, st, ax, ay);
        // Option-drag anywhere but on a point draws the line freehand; an Option-click adds a point at that height.
        if m.alt && !matches!(found, LaneHit::Point(_)) && clip.as_ref().is_none_or(|h| h.zone == Zone::Body) {
            let f = g.frac_at(ti, ay);
            let col = (ax as f64 + g.x_beats * g.ppb).round() as i64;
            let tick = g.tick_at(ax);
            self.sel = Sel::default();
            self.drag = Some(drag(Kind::Draw { cols: BTreeMap::from([(col, (tick, f))]), last: (col, f), add: (g.snap_tick(tick, m.cmd), from_frac(&target, f)) }, tick));
            return (true, None);
        }
        match found {
            LaneHit::Point(id) => {
                if m.alt || clicks >= 2 {
                    self.sel = Sel::default();
                    return (true, Some(plan::remove_points(&node, &target, &[id])));
                }
                if self.sel.node != node || self.sel.target != target { self.sel = Sel { node: node.clone(), target: target.clone(), ids: BTreeSet::new(), range: None }; }
                self.sel.range = None; // picking points leaves the time selection: Delete must take the points, not the old range
                if m.shift { self.sel.ids.insert(id.clone()); } else if !self.sel.ids.contains(&id) { self.sel.ids = BTreeSet::from([id.clone()]); }
                let orig: Vec<AutoPt> = pts.iter().filter(|p| self.sel.ids.contains(&p.id)).cloned().collect();
                let grab = pts.iter().find(|p| p.id == id).map_or(0.0, |p| p.tick);
                self.drag = Some(drag(Kind::Points { orig }, grab));
                (true, None)
            }
            LaneHit::Line { tick } => {
                if clip.as_ref().is_some_and(|h| h.zone != Zone::Body) { return (false, None); } // the name bar and edges are the clip's
                if let Some(keep) = self.range_edge(&node, &target, &g, ax) { self.drag = Some(drag(Kind::Range { tick0: keep, add: None }, tick)); return (true, None); }
                self.sel = Sel::default();
                let kind = if pts.is_empty() { Kind::Place } else { Kind::Line { ends: plan::ends_at(pts, tick), line_v: value_at(pts, &target, g.snap_tick(tick, m.cmd)) } };
                self.drag = Some(drag(kind, tick));
                (true, None)
            }
            LaneHit::Empty { tick, .. } => {
                // Free space is the lane's; over a clip it stays the clip's, except Option-click, which adds a point.
                if clip.as_ref().is_some_and(|h| !(m.alt && h.zone == Zone::Body)) { return (false, None); }
                if let Some(keep) = self.range_edge(&node, &target, &g, ax) { self.drag = Some(drag(Kind::Range { tick0: keep, add: None }, tick)); return (true, None); }
                // A click adds a point at that height; a drag selects a time range.
                self.sel = Sel { node: node.clone(), target: target.clone(), ids: BTreeSet::new(), range: None };
                let add = (g.snap_tick(tick, m.cmd), from_frac(&target, g.frac_at(ti, ay)));
                self.drag = Some(drag(Kind::Range { tick0: tick, add: Some(add) }, tick));
                (true, None)
            }
        }
    }

    /// A press within 4 px of the lane's time selection's edge: the other edge's tick (the one that stays while this one is dragged).
    fn range_edge(&self, node: &str, target: &str, g: &Geo, ax: f32) -> Option<f64> {
        if self.sel.node != node || self.sel.target != target { return None; }
        let (s, e) = self.sel.range?;
        if (ax - g.x_of(s)).abs() <= RANGE_EDGE_PX { Some(e) } else if (ax - g.x_of(e)).abs() <= RANGE_EDGE_PX { Some(s) } else { None }
    }

    /// The pointer moved, button held (a drag) or not (hover). True when something changed that needs a repaint.
    pub fn moved(&mut self, env: &Env, x: f32, y: f32, m: Mods) -> bool {
        let (ax, ay) = Self::rel(env, x, y);
        if let Some(d) = self.drag.as_mut() {
            d.cur = (ax, ay);
            d.mods = Mods { shift: m.shift, alt: d.mods.alt, cmd: m.cmd };
            d.geo = Self::geo_of(env, d.ti, d.own);
            d.moved |= (ax - d.start.0).abs() > DRAG_PX || (ay - d.start.1).abs() > DRAG_PX;
            let (g, ti, moved, free) = (d.geo.clone(), d.ti, d.moved, d.mods.cmd);
            match &mut d.kind {
                Kind::Draw { cols, last, .. } if moved => {
                    // Every pixel column passed gets a value (a fast move fills the gap in a straight line).
                    let col = (ax as f64 + g.x_beats * g.ppb).round() as i64;
                    let f = g.frac_at(ti, ay);
                    let step = if col >= last.0 { 1 } else { -1 };
                    let mut c = last.0 + step;
                    while if step > 0 { c <= col } else { c >= col } {
                        let k = if col == last.0 { 1.0 } else { (c - last.0) as f64 / (col - last.0) as f64 };
                        cols.insert(c, ((c as f64 / g.ppb * PPQ).max(0.0), last.1 + (f - last.1) * k));
                        c += step;
                    }
                    if col == last.0 { cols.insert(col, ((col as f64 / g.ppb * PPQ).max(0.0), f)); }
                    *last = (col, f);
                }
                Kind::Range { tick0, .. } if moved => {
                    let t = g.tick_at(ax);
                    let (a, b) = (g.snap_tick(tick0.min(t), free), g.snap_tick(tick0.max(t), free));
                    let (node, target) = (d.node.clone(), d.target.clone());
                    let ids = plan::ids_in(ops::points(env.song, &node, &target), a, b);
                    self.sel = Sel { node, target, ids: ids.into_iter().collect(), range: Some((a, b)) };
                }
                _ => {}
            }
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
    pub fn words(&self, env: &Env, x: f32, y: f32) -> Option<String> { self.words_of(env, x, y, false) }
    /// A point under the pointer only: it wins over a clip edge, as a press does (#931).
    pub fn point_words(&self, env: &Env, x: f32, y: f32) -> Option<String> { self.words_of(env, x, y, true) }
    fn words_of(&self, env: &Env, x: f32, y: f32, points_only: bool) -> Option<String> {
        if !self.show { return None; }
        let (ax, ay) = Self::rel(env, x, y);
        if ax < 0.0 { return None; }
        let Under { ti, node, target, geo, .. } = self.under(env, ay)?;
        if target == TEMPO { return None; }
        let pts = ops::points(env.song, &node, &target);
        let name = super::values::name(&target);
        match hit(&geo, ti, pts, &target, ops::static_value(env.song, &node, &target), ax, ay) {
            LaneHit::Point(id) => {
                let p = pts.iter().find(|p| p.id == id)?;
                let at = env.song.tempo.as_ref().map(|m| crate::timefmt::pos(m, p.tick)).unwrap_or_default();
                Some(format!("{name} point {} at {at}: drag to move it · Shift-click adds it to the selection · double-click or Option-click deletes it", super::values::fmt(&target, p.v)))
            }
            LaneHit::Line { tick } if !points_only => {
                let v = if pts.is_empty() { ops::static_value(env.song, &node, &target) } else { value_at(pts, &target, tick) };
                Some(format!("{name} line at {}: click to add a point · drag up or down to move this stretch", super::values::fmt(&target, v)))
            }
            LaneHit::Line { .. } | LaneHit::Empty { .. } => None,
        }
    }

    /// The readout while a point or a stretch of line is dragged (web autoEdit.move's text): the value and where.
    pub fn drag_words(&self, env: &Env) -> Option<String> {
        let d = self.drag.as_ref().filter(|d| d.moved)?;
        let e = Self::plan_of(d, env.song);
        let p = e.put.first()?;
        let v = super::values::fmt(&d.target, p.v);
        match d.kind {
            Kind::Points { .. } => {
                let at = env.song.tempo.as_ref().map(|m| crate::timefmt::pos(m, p.tick)).unwrap_or_default();
                Some(format!("{} {v} at {at} · Shift: fine · Cmd: off the grid", name(&d.target)))
            }
            Kind::Line { .. } => Some(format!("{} line: {v} · Shift: fine", name(&d.target))),
            _ => None,
        }
    }

    /// The edit a held drag would write at the pointer's place now: what `up` writes and what the frame shows.
    fn plan_of(d: &Drag, song: &Song) -> LaneEdit {
        let pts = ops::points(song, &d.node, &d.target);
        let g = d.geo.clone();
        let (top, bottom) = g.range(d.ti);
        let d_frac = ((d.start.1 - d.cur.1) / (bottom - top).max(1.0)) as f64 * if d.mods.shift { 0.1 } else { 1.0 };
        let d_ticks = ((d.cur.0 - d.start.0) as f64 / g.ppb + (g.x_beats - d.xb0)) * PPQ;
        let free = d.mods.cmd;
        match &d.kind {
            Kind::Points { orig } => plan::move_points(&d.node, &d.target, orig, d.grab_tick, d_ticks, d_frac, g.step_ticks(free)),
            Kind::Line { ends, line_v } => {
                if d.moved { plan::move_segment(&d.node, &d.target, ends, d_frac) }
                else { plan::add_point(&d.node, &d.target, pts, g.snap_tick(d.grab_tick, free), *line_v) }
            }
            Kind::Range { .. } => LaneEdit { name: "", node: d.node.clone(), target: d.target.clone(), remove: vec![], put: vec![] },
            Kind::Draw { cols, add, .. } => {
                if !d.moved || cols.len() < 2 { return plan::add_point(&d.node, &d.target, pts, add.0, add.1); }
                let ticks: Vec<(f64, f64)> = cols.values().copied().collect();
                plan::draw(pts, &d.node, &d.target, &ticks, (bottom - top).max(1.0) as f64, DRAW_TOL, ops::static_value(song, &d.node, &d.target))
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
        if let Kind::Range { add, .. } = &d.kind {
            // A click adds its point; a drag only selected the time (nothing is written).
            return match (d.moved, add) {
                (false, Some(a)) => { self.sel = Sel::default(); (true, Some(plan::add_point(&d.node, &d.target, ops::points(env.song, &d.node, &d.target), a.0, a.1))) }
                _ => (true, None),
            };
        }
        (true, Some(Self::plan_of(&d, env.song)))
    }

    // ---------- header picker and keys ----------

    /// A press in the track headers: the picker chip opens the lane menu; in an own row's header Read, Off and Hide act.
    /// True when it was on one of them.
    pub fn header_down(&mut self, env: &Env, doc: &Entity<Doc>, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        if !self.show { return false; }
        if let Some((top, h)) = env.main {
            // A project whose Main has no node yet (no fader moved) still opens the chooser, for Song Tempo.
            {
                let node = ops::main_key(env.song);
                let (ay, auto_h, n) = (y - env.ruler_h, env.geo.rows.auto_h(), self.own_of(node).len());
                if ay >= top && ay < top + h + n as f32 * auto_h {
                    if ay < top + h {
                        let at = top + env.ruler_h + crate::inserts::MAIN_EXTRA;
                        let r = picker_rect(0.0, at);
                        if !in_rect(r, x, y) && !in_rect(mode_rect(0.0, at), x, y) { return false; }
                        self.menu = Some(MenuAt { track: node.to_string(), at: (env.origin.0 + r.0, env.origin.1 + r.1 + r.3 + 2.0), w: r.2 });
                        cx.notify();
                        return true;
                    }
                    let k = (((ay - top - h) / auto_h) as usize).min(n.saturating_sub(1));
                    let Some(target) = self.own_of(node).get(k).cloned() else { return false };
                    let rt = top + h + k as f32 * auto_h + env.ruler_h;
                    let Some((b, _)) = own_buttons(0.0, rt).into_iter().find(|(_, r)| in_rect(*r, x, y)) else { return false };
                    match b {
                        // Song Tempo always plays: only Hide.
                        OwnBtn::Read | OwnBtn::Off if target == TEMPO => {}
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
                let (dx, dy) = env.name_dy.get(&env.tl.tracks[ti].id).copied().unwrap_or((0.0, 0.0));
                let at = env.geo.row_top(ti) + env.ruler_h + dy;
                let r = picker_rect(dx, at);
                if !in_rect(r, x, y) && !in_rect(mode_rect(dx, at), x, y) { return false; }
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
        let song = doc.read(cx).song.clone();
        let (used, edit) = self.key_core(key, m, &song);
        if let Some(e) = edit { commit(doc, &e, cx); }
        if used { cx.notify(); }
        used
    }
    /// `key` without the write.
    pub fn key_core(&mut self, key: &str, m: Mods, song: &Song) -> (bool, Option<LaneEdit>) {
        if m.cmd || m.alt { return (false, None); }
        match key {
            "a" if !m.shift => { self.show = !self.show; self.drag = None; self.menu = None; (true, None) }
            "escape" if self.drag.is_some() || self.menu.is_some() => { self.drag = None; self.menu = None; (true, None) }
            // A time selection owns Delete even when it holds no points: the timeline's clips must not take it.
            "delete" | "backspace" if self.show && (self.delete_plan(song).is_some() || self.sel.range.is_some_and(|(s, e)| e > s)) => (true, self.delete_selected(song)),
            _ => (false, None),
        }
    }

    /// Delete: the picked points, or every point in the lane's time selection (the line joins its neighbors).
    fn delete_plan(&self, song: &Song) -> Option<LaneEdit> {
        let Sel { node, target, ids, range } = &self.sel;
        let e = match range {
            Some((s, e)) if e > s => plan::delete_range(node, target, ops::points(song, node, target), *s, *e),
            _ => plan::remove_points(node, target, &ids.iter().cloned().collect::<Vec<_>>()),
        };
        (!e.is_empty()).then_some(e)
    }
    /// Writes `delete_plan` and lets go of the points (a time selection stays, empty).
    pub fn delete_selected(&mut self, song: &Song) -> Option<LaneEdit> {
        let e = self.delete_plan(song)?;
        if self.sel.range.is_some() { self.sel.ids.clear(); } else { self.sel = Sel::default(); }
        Some(e)
    }
    /// Whether the lane `node`/`target` has a time selection (Write to Selection) or picked points (Delete).
    pub fn has_range(&self, node: &str, target: &str) -> bool { self.sel.node == node && self.sel.target == target && self.sel.range.is_some_and(|(s, e)| e > s) }
    pub fn has_sel(&self, node: &str, target: &str) -> bool { self.sel.node == node && self.sel.target == target && (!self.sel.ids.is_empty() || self.has_range(node, target)) }
    /// Write to Selection: the value I hear from the control (the track's fader, pan or kept parameter) flat across
    /// the lane's time selection, the line outside it kept.
    pub fn write_to_selection(&mut self, song: &Song) -> Option<LaneEdit> {
        let (s, e) = self.sel.range.filter(|(s, e)| e > s)?;
        let (node, target) = (self.sel.node.clone(), self.sel.target.clone());
        let v = ops::static_value(song, &node, &target);
        self.sel.ids.clear();
        Some(plan::write_range(ops::points(song, &node, &target), &node, &target, s, e, v, v))
    }

    // ---------- what is painted ----------

    /// The rows `rows` (track indexes in view) as the painter draws them, with a held drag's result on top.
    pub fn frame(&self, env: &Env, rows: std::ops::Range<usize>) -> Frame {
        if !self.show { return Frame::default(); }
        let mut out = vec![];
        // Main's lanes last (its block sits under the tracks), then the tracks in view.
        let main_node = env.main.and(ops::main_node(env.song)).map(str::to_string);
        let nodes = rows.start..rows.end.min(env.tl.tracks.len());
        let todo = nodes.filter(|&ti| !env.geo.rows.hidden(ti)).map(|ti| (ti, self.lane_of(env, ti))).chain(main_node.map(|n| { let t = self.shown(env.song, &n); (MAIN, Some((n, t))) }));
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
                range: if here { self.sel.range.filter(|(s, e)| e > s) } else { None },
                hover: self.hover.as_ref().filter(|h| h.0 == node && h.1 == target).map(|h| h.2.clone()),
                pts, target,
            });
            }
        }
        Frame { show: true, rows: out, main: env.main, auto_h: env.geo.rows.auto_h() }
    }
    /// The automation lane at canvas (x, y), for a comment on it (Add Comment to … Automation…): its node, target,
    /// name, and the range selected on it. None while automation is hidden or off a lane.
    pub fn comment_on(&self, env: &Env, x: f32, y: f32) -> Option<LaneSpot> {
        if !self.show { return None; }
        let (ax, ay) = Self::rel(env, x, y);
        if ax < 0.0 { return None; }
        let u = self.under(env, ay)?;
        if u.target == TEMPO { return None; }
        let range = if self.has_range(&u.node, &u.target) { self.sel.range } else { None };
        Some((u.node.clone(), u.target.clone(), self.label_of(env.song, &u.node, &u.target), range))
    }
    /// A lane's name for a header: "Volume", "Pan", or a plug-in's name and parameter.
    fn label_of(&self, song: &Song, node: &str, target: &str) -> String {
        if let Some(n) = self.names.get(&(node.to_string(), target.to_string())) { return n.clone(); }
        if target == TEMPO { return "Tempo".into(); } // "Song Tempo" in the chooser; the header's box fits "Tempo"
        ops::options(song, node).into_iter().find(|o| o.0 == target).map_or_else(|| name(target), |o| o.1)
    }

    // ---------- the picker menu ----------

    #[allow(clippy::too_many_arguments)]
    fn menu_items(&self, this: &Entity<Lanes>, doc: &Entity<Doc>, mix: &Entity<Mix>, mode: AutoMode, song: &Song, track: &str, fx: &[FxLanes]) -> Vec<MenuItem> {
        let cur = self.shown(song, track);
        let mut items = vec![MenuItem::Heading("Lane".into())];
        for (target, label) in ops::options(song, track).into_iter().take(MENU_MAX) {
            let (this, node, t, cur0) = (this.clone(), track.to_string(), target.clone(), cur.clone());
            items.push(MenuItem::new(label, move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| { l.pick(&node, &t, &cur0); cx.notify(); }); }).checked(target == cur));
        }
        items.push(MenuItem::Divider);
        items.push(self.own_sub(this, song, track));
        items.extend(self.plugin_sub(this, song, track, fx));
        items.push(MenuItem::Divider);
        // Song Tempo always plays and its changes are edited on the line (right-click there for Step, Ramp, Clear).
        if cur == TEMPO {
            let this = this.clone();
            items.push(MenuItem::new("Hide Automation", move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| { l.show = false; cx.notify(); }); }).local_key("A"));
            return items;
        }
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
        // The points and time picked on the lane (Pro Tools' Write to Selection), and Clear Lane.
        items.push(MenuItem::Divider);
        {
            let (this1, this2, doc1, doc2, doc3, node1, node2, t1, t2) = (this.clone(), this.clone(), doc.clone(), doc.clone(), doc.clone(), track.to_string(), track.to_string(), cur.clone(), cur.clone());
            items.push(MenuItem::new("Delete Selected Points", move |_: &mut Window, cx: &mut App| {
                let song = doc1.read(cx).song.clone();
                if let Some(e) = this1.update(cx, |l, cx| { let e = l.delete_selected(&song); cx.notify(); e }) { commit(&doc1, &e, cx); }
            }).disabled(!self.has_sel(track, &cur)));
            items.push(MenuItem::new(format!("Write Current {} to Selection", name(&cur)), move |_: &mut Window, cx: &mut App| {
                let song = doc2.read(cx).song.clone();
                if let Some(e) = this2.update(cx, |l, cx| { let e = l.write_to_selection(&song); cx.notify(); e }) { commit(&doc2, &e, cx); }
            }).disabled(!self.has_range(track, &cur)));
            let has_pts = !ops::points(song, track, &cur).is_empty();
            items.push(MenuItem::new("Clear Lane", move |_: &mut Window, cx: &mut App| {
                let song = doc3.read(cx).song.clone();
                let ids: Vec<String> = ops::points(&song, &node2, &t2).iter().map(|p| p.id.clone()).collect();
                commit(&doc3, &plan::remove_points(&node2, &t2, &ids), cx);
            }).disabled(!has_pts));
            let _ = (node1, t1);
        }
        items.push(MenuItem::Divider);
        let this = this.clone();
        items.push(MenuItem::new("Hide Automation", move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| { l.show = false; cx.notify(); }); }).local_key("A"));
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
    /// "Show Plug-in Lane": any parameter of the track's plug-ins, a lane of its own under the track (target
    /// `fx:<slot>:<param>`). None when the track has no plug-in the app has listed.
    pub fn plugin_sub(&self, this: &Entity<Lanes>, song: &Song, track: &str, fx: &[FxLanes]) -> Option<MenuItem> {
        if fx.is_empty() { return None; }
        let (cur, mine) = (self.shown(song, track), self.own_of(track));
        let plugs = fx.iter().map(|f| {
            let items: Vec<MenuItem> = f.params.iter().map(|(id, pname)| {
                let target = super::values::fx_target(&f.key, id);
                let on = mine.contains(&target) || cur == target;
                let (this, node, cur, label) = (this.clone(), track.to_string(), cur.clone(), format!("{} {}", f.name, pname));
                MenuItem::new(pname.clone(), move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| {
                    l.names.insert((node.clone(), target.clone()), label.clone());
                    if cur != target {
                        if !on { l.picks.entry(node.clone()).or_insert_with(|| cur.clone()); }
                        l.set_own(&node, &target, !on);
                    }
                    cx.notify();
                }); }).checked(on)
            }).collect();
            // A plug-in with hundreds of parameters pages them: "1 – 100", "101 – 200"... so none is out of reach.
            let params = if items.len() <= PARAM_PAGE * 2 { items } else {
                let n = items.len();
                let mut it = items.into_iter();
                (0..n.div_ceil(PARAM_PAGE)).map(|p| MenuItem::sub(format!("{} – {}", p * PARAM_PAGE + 1, ((p + 1) * PARAM_PAGE).min(n)), it.by_ref().take(PARAM_PAGE).collect())).collect()
            };
            MenuItem::sub(f.name.clone(), params).disabled(f.params.is_empty())
        }).collect();
        Some(MenuItem::sub("Show Plug-in Lane", plugs))
    }
    /// The middle of Main's lane chooser, its row's top at canvas y `row_top` (tests drive it like a person).
    pub fn main_picker_mid(row_top: f32) -> (f32, f32) { let r = picker_rect(0.0, row_top + crate::inserts::MAIN_EXTRA); (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0) }
    /// The node whose chooser is open, if one is.
    pub fn menu_on(&self) -> Option<&str> { self.menu.as_ref().map(|m| m.track.as_str()) }
    /// Closes the picker (another menu opened).
    pub fn close_menu(&mut self, cx: &mut Context<Self>) { if self.menu.take().is_some() { cx.notify(); } }
    /// The open picker as an element for the root view to add (None when closed).
    pub fn menu_element(&self, this: &Entity<Lanes>, doc: &Entity<Doc>, mix: &Entity<Mix>, mode: AutoMode, song: &Song, fx: &[FxLanes]) -> Option<AnyElement> {
        let m = self.menu.as_ref()?;
        let items = self.menu_items(this, doc, mix, mode, song, &m.track, fx);
        let close = { let this = this.clone(); move |_: &mut Window, cx: &mut App| { this.update(cx, |l, cx| { l.menu = None; cx.notify(); }); } };
        Some(deferred(anchored().position(point(px(m.at.0), px(m.at.1))).child(div().occlude().child(Menu::new("lane-menu", items).right_click().min_w(m.w).on_close(close)))).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;
    use crate::rows::Rows;
    use std::sync::Arc;

    /// A project, its first track's lane at 10 px a beat with the header 100 px and the ruler 20 px.
    fn setup() -> (EditDoc, Project, Song, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Lanes").unwrap().togeda;
        let d = EditDoc::open(&path, "t").unwrap();
        let (song, tl) = (d.song(), d.timeline());
        let node = tl.tracks[0].id.clone();
        std::mem::forget(dir);
        (d, tl, (*song).clone(), node)
    }
    fn env<'a>(tl: &'a Project, song: &'a Song) -> Env<'a> {
        let rows = Arc::new(Rows::new(80.0, 40.0, tl.tracks.iter().map(|_| 0)));
        Env { tl, song, geo: Geo::new(0.0, 0.0, 10.0, rows), header_w: 100.0, ruler_h: 20.0, origin: (0.0, 0.0), main: None, name_dy: Default::default() }
    }
    fn apply(d: &mut EditDoc, e: Option<LaneEdit>) { if let Some(e) = e { assert!(ops::apply(d, &e)); } }

    #[test]
    fn a_drag_in_empty_lane_space_selects_time_and_delete_clears_it() {
        let (mut d, tl, _, node) = setup();
        // three points on the Volume lane
        for (t, v) in [(96_000.0, -3.0), (97_920.0, -6.0), (105_600.0, -9.0)] {
            let song = d.song();
            apply(&mut d, Some(plan::add_point(&node, "vol", ops::points(&song, &node, "vol"), t, v)));
        }
        let song = (*d.song()).clone();
        let mut l = Lanes { show: true, ..Lanes::default() };
        let e = env(&tl, &song);
        // press well away from the line, the points and the clips (the bottom of the row, beat 99), drag right across the first two
        let (y, x0, x1) = (20.0 + 70.0, 100.0 + 990.0, 100.0 + 1030.0);
        let (took, edit) = l.press(&e, x0, y, Mods::default(), 1);
        assert!(took && edit.is_none());
        assert!(l.moved(&e, x1, y, Mods::default()));
        let (had, edit) = l.finish(&e);
        assert!(had && edit.is_none(), "a range drag only selects");
        assert!(l.has_range(&node, "vol"));
        let (s, en) = l.sel.range.unwrap();
        assert!(s <= 96_000.0 && en >= 97_920.0 && en < 105_600.0, "{s} {en}");
        let del = l.delete_selected(&song).expect("a range delete");
        assert_eq!(del.remove.len(), 2, "the two points inside it go");
        apply(&mut d, Some(del));
        assert_eq!(ops::points(&d.song(), &node, "vol").len(), 1);
        // Write to Selection flattens the range to the fader's value
        let song = (*d.song()).clone();
        let w = l.write_to_selection(&song).expect("a range is selected");
        assert_eq!(w.name, "Write Automation to Selection");
    }

    /// Presses empty lane space at the bottom of the row (beat `b0`) and drags to beat `b1`: a time selection.
    fn range(l: &mut Lanes, e: &Env, b0: f32, b1: f32) {
        let y = 20.0 + 70.0;
        assert!(l.press(e, 100.0 + b0 * 10.0, y, Mods::default(), 1).0);
        l.moved(e, 100.0 + b1 * 10.0, y, Mods::default());
        l.finish(e);
    }

    #[test]
    fn delete_belongs_to_a_lane_time_selection_even_when_it_holds_no_points() {
        let (_, tl, song, node) = setup();
        let mut l = Lanes { show: true, ..Lanes::default() };
        let e = env(&tl, &song);
        range(&mut l, &e, 99.0, 103.0);
        assert!(l.has_range(&node, "vol"));
        let (used, edit) = l.key_core("delete", Mods::default(), &song);
        assert!(used && edit.is_none(), "the key is taken (the timeline's clips don't lose theirs) and nothing is written");
        // and without any selection the key is not the lanes'
        let mut l = Lanes { show: true, ..Lanes::default() };
        assert!(!l.key_core("delete", Mods::default(), &song).0);
    }

    #[test]
    fn picking_a_point_leaves_the_time_selection_so_delete_takes_the_point() {
        let (mut d, tl, _, node) = setup();
        for (t, v) in [(96_000.0, -3.0), (97_920.0, -6.0), (105_600.0, -9.0)] {
            let song = d.song();
            apply(&mut d, Some(plan::add_point(&node, "vol", ops::points(&song, &node, "vol"), t, v)));
        }
        let song = (*d.song()).clone();
        let mut l = Lanes { show: true, ..Lanes::default() };
        let e = env(&tl, &song);
        range(&mut l, &e, 99.0, 103.0); // beats 990..1030 hold the first two points
        assert!(l.sel.range.is_some());
        let third = ops::points(&song, &node, "vol").iter().find(|p| p.tick == 105_600.0).unwrap().clone();
        let g = e.geo.clone();
        let (px_, py) = (100.0 + (third.tick / 96.0) as f32, 20.0 + g.y_of(0, crate::lanes::values::to_frac("vol", third.v)));
        let (took, _) = l.press(&e, px_, py, Mods::default(), 1);
        assert!(took);
        l.finish(&e);
        assert!(l.sel.range.is_none() && l.selected().contains(&third.id), "the range is let go");
        let del = l.delete_selected(&song).expect("a delete");
        assert_eq!(del.remove, vec![third.id.clone()], "only the picked point goes");
    }

    #[test]
    fn a_click_in_empty_space_still_adds_a_point() {
        let (_, tl, song, node) = setup();
        let mut l = Lanes { show: true, ..Lanes::default() };
        let e = env(&tl, &song);
        let (took, _) = l.press(&e, 1150.0, 90.0, Mods::default(), 1);
        assert!(took);
        let (_, edit) = l.finish(&e);
        let edit = edit.expect("a click adds");
        assert_eq!((edit.name, edit.node.as_str(), edit.put.len()), ("Add Automation Point", node.as_str(), 1));
    }

    #[test]
    fn option_drag_draws_a_freehand_line() {
        let (mut d, tl, song, node) = setup();
        let mut l = Lanes { show: true, ..Lanes::default() };
        let e = env(&tl, &song);
        let alt = Mods { alt: true, ..Default::default() };
        assert!(l.press(&e, 1110.0, 50.0, alt, 1).0);
        for i in 1..=60 { l.moved(&e, 1110.0 + i as f32 * 2.0, 50.0 + (i as f32 * 0.4).sin() * 20.0, alt); }
        let (_, edit) = l.finish(&e);
        let edit = edit.expect("a stroke writes");
        assert_eq!(edit.name, "Draw Automation");
        assert!(edit.put.len() >= 4, "edges and the shape: {}", edit.put.len());
        assert!(ops::apply(&mut d, &edit));
        assert!(ops::points(&d.song(), &node, "vol").len() >= 4);
        // an Option-click adds one point
        let (_, tl, song, _) = setup();
        let mut l = Lanes { show: true, ..Lanes::default() };
        let e = env(&tl, &song);
        l.press(&e, 1150.0, 50.0, alt, 1);
        let edit = l.finish(&e).1.unwrap();
        assert_eq!(edit.name, "Add Automation Point");
    }
}
