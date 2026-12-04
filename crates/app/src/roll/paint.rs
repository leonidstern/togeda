//! Paints the roll from a `Frame` (one canvas, like the timeline and Session View): the 18 pt ruler with bar numbers and
//! the loop brace, Fold in the corner, the keys as soft rounded keys, and the notes in a near-black well with the track's
//! color as their ink (Leo 2026-12-04, roll picks 3, 6, 10: the plug-in cards' well): rows of the project's scale a step
//! lighter and its root a step more, faint light grid lines, notes in the track's color with square corners, as strong as
//! their velocity (never under 45 %), selected ones white with the rest at 70 %, and outside the clip or its loop the
//! well dimmed. The lanes sit under the notes in the same well, the velocity a filled curve in the track's color, and the
//! lanes' bar is the roll's foot. Colors and sizes come from the kit's tokens; the pixel positions come from
//! `layout::Geom`, the same numbers a click is tested against.
use super::layout::*;
use super::ops::{lane_of, Shown};
use crate::kit::{line, theme, toggle};
use gpui::{App, Bounds, ContentMask, Hsla, PathBuilder, Pixels, TextAlign, Window, fill, point, px, size};
use project::types::Note;
use std::collections::{BTreeMap, BTreeSet};

/// Everything one frame paints.
pub struct Frame {
    pub geom: Geom,
    /// The notes as shown: the clip's, with a drag in progress applied.
    pub notes: Vec<Note>,
    /// Copies being dragged out (Option-drag), drawn as outlines.
    pub ghosts: Vec<Note>,
    pub sel: BTreeSet<String>,
    /// The track's color.
    pub color: u32,
    pub scale: Option<Scale>,
    /// The lanes under the grid, top to bottom, and the clip's controller lanes (a drag's applied).
    pub lanes: Vec<Shown>,
    pub cc: BTreeMap<String, Vec<(f64, f64)>>,
    /// Ticks in a bar, and the grid step in ticks.
    pub bar: f64,
    pub step: f64,
    /// Where the clip starts and ends on the timeline, ticks.
    pub clip: (f64, f64),
    /// The selection box, roll px: x0, y0, x1, y1.
    pub boxed: Option<(f32, f32, f32, f32)>,
    /// Step input's line (timeline ticks), while the clip's track is armed and the song stopped.
    pub step_line: Option<f64>,
    /// The clip's loop on the timeline (ticks), drawn as the brace in the ruler; outside it the well dims.
    pub lp: Option<(f64, f64)>,
    /// A value being dragged in a lane (note id, the value's words), shown on its note too (pick 5).
    pub held: Option<(String, String)>,
    /// What the corner's Fold says.
    pub fold: &'static str,
    /// A drum clip's pad names by key (pick 7): the keys column names its rows instead of drawing a keyboard.
    pub pads: Option<BTreeMap<i64, String>>,
}

/// How strong a note's color is: its velocity, never under 45 % so a soft note stays in sight, less with a chance under
/// 100 %, and 70 % of that while other notes are selected (pick 3).
pub fn note_alpha(v: i64, chance: Option<f64>, dimmed: bool) -> f32 {
    let vel = 0.45 + 0.55 * (v.clamp(0, 127) as f32 / 127.0);
    let c = chance.map_or(1.0, |c| 0.5 + 0.5 * c.clamp(0.0, 1.0) as f32);
    vel * c * if dimmed { 0.7 } else { 1.0 }
}

#[cfg(test)]
mod alpha_tests {
    use super::note_alpha;
    #[test]
    fn a_soft_note_stays_in_sight_and_a_loud_one_is_full() {
        assert_eq!(note_alpha(127, None, false), 1.0);
        assert!((note_alpha(0, None, false) - 0.45).abs() < 1e-6, "velocity 0 still 45 %");
        assert!(note_alpha(64, None, false) < note_alpha(100, None, false));
        assert!((note_alpha(127, None, true) - 0.7).abs() < 1e-6, "others selected: 70 %");
        assert!(note_alpha(127, Some(0.2), false) < 1.0, "a chance under 100 % is fainter");
    }
}

fn rb(ox: f32, oy: f32, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x + ox), px(y + oy)), size(px(w.max(0.0)), px(h.max(0.0)))) }
fn block(window: &mut Window, ox: f32, oy: f32, x: f32, y: f32, w: f32, h: f32, c: Hsla) { window.paint_quad(fill(rb(ox, oy, x, y, w, h), c)); }
/// Text centered in a band of height `h` starting at `y`.
fn label(window: &mut Window, cx: &mut App, ox: f32, oy: f32, s: &str, x: f32, y: f32, h: f32, sz: f32, color: Hsla, align: TextAlign) {
    toggle::text(window, cx, s, x + ox, y + oy + (h - (sz + 4.0)) / 2.0, sz, color, align, false);
}

pub fn paint(f: &Frame, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let g = &f.geom;
    let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let gb = g.grid_bottom();
    window.paint_quad(fill(b, theme::c(theme::PAGE)));

    // ----- the grid, clipped to its own area -----
    let area = rb(ox, oy, g.kw(), RULER, g.grid_w(), gb - RULER);
    window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
        let (x0, x1) = (g.kw(), g.w);
        let half = theme::LINE_W / 2.0;
        // The grid (Leo 2026-12-04, back to grey from pick 3): the arrangement lane's grey; rows of the scale a step lighter, its root a
        // step more (Live 12's scale rows, pick 6); without a scale the white keys' rows.
        block(window, ox, oy, x0, RULER, x1 - x0, gb - RULER, theme::c(theme::PAGE));
        let last = (g.top + g.rows() + 1).min(g.list.len());
        for i in g.top..last {
            let p = g.list[i] as i64;
            let y = RULER + (i - g.top) as f32 * g.row;
            let lit = match f.scale.as_ref().filter(|s| scale_steps(&s.1).is_some()) {
                Some(s) if p.rem_euclid(12) == s.0.rem_euclid(12) => 0.075,
                Some(_) if in_scale(f.scale.as_ref(), p) => 0.04,
                Some(_) => 0.0,
                None if !is_black(p) => 0.035,
                None => 0.0,
            };
            if lit > 0.0 { block(window, ox, oy, x0, y, x1 - x0, g.row - half, theme::ca(theme::WHITE, lit)); } // ds-ok: scale rows a step lighter, the step set above
            // A row line under each row, a bar's strength under each C (kit::line's grid, 1 pt, centered on the row's foot).
            block(window, ox, oy, x0, y + g.row - half, x1 - x0, theme::LINE_W, (if p.rem_euclid(12) == 0 { line::Grid::Bar } else { line::Grid::Beat }).color());
        }
        vlines(f, window, ox, oy, RULER, gb, true);
        // notes
        for n in &f.ghosts { note(f, n, true, window, cx, ox, oy); }
        for n in &f.notes { note(f, n, false, window, cx, ox, oy); }
        // Outside the clip, and outside its loop, the well and what's in it dim (pick 10).
        dim_outside(f, window, ox, oy, RULER, gb);
        if let Some(t) = f.step_line {
            let x = g.x(t);
            if x >= g.kw() && x < g.w { block(window, ox, oy, x, RULER, 1.0, g.grid_bottom() - RULER, theme::c(theme::ACCENT)); }
        }
        if let Some((a, c, d, e)) = f.boxed {
            let (x, y) = (a.min(d), c.min(e));
            let (w, h) = ((a - d).abs(), (c - e).abs());
            block(window, ox, oy, x, y, w, h, theme::c(theme::ACCENT_WASH));
            for (bx, by, bw, bh) in [(x, y, w, 1.0), (x, y + h - 1.0, w, 1.0), (x, y, 1.0, h), (x + w - 1.0, y, 1.0, h)] { block(window, ox, oy, bx, by, bw, bh, theme::c(theme::ACCENT)); }
        }
    });

    // ----- the ruler: bar numbers over the grid -----
    block(window, ox, oy, 0.0, 0.0, g.w, RULER, theme::c(theme::FILL_1_SOLID));
    block(window, ox, oy, 0.0, RULER - 1.0, g.w, 1.0, theme::c(theme::LINE_EDGE));
    window.with_content_mask(Some(ContentMask { bounds: rb(ox, oy, g.kw(), 0.0, g.grid_w(), RULER) }), |window| {
        // Zoomed out, the numbers go every 2, 4, 8 … bars and the ticks with the bar lines (Live), never crowding.
        let bar_px = f.bar * g.ppt;
        let (every, ticks) = (editor_core::roll::view::bars_every(bar_px, editor_core::roll::view::LABEL_PX), editor_core::roll::view::bars_every(bar_px, editor_core::roll::view::LINE_PX));
        let mut k = ((g.tick(g.kw()) / f.bar).floor() as i64).div_euclid(ticks) * ticks;
        loop {
            let t = k as f64 * f.bar;
            let x = g.x(t);
            if x > g.w { break; }
            block(window, ox, oy, x, RULER * 0.4, 1.0, RULER * 0.6, theme::c(theme::RULER_TICK));
            if k >= 0 && k.rem_euclid(every) == 0 { label(window, cx, ox, oy, &format!("{}", k + 1), x + 4.0, 0.0, RULER - LOOP_STRIP, theme::T_XS, theme::c(theme::RULER_TEXT), TextAlign::Left); }
            k += ticks;
        }
        // The loop as the arrangement's brace (pick 10): a thin filled strip along the ruler's foot, light blue.
        if let Some((a, b)) = f.lp {
            let (xa, xb) = (g.x(a).round(), g.x(b).round());
            block(window, ox, oy, xa, RULER - 1.0 - LOOP_STRIP, (xb - xa).max(1.0), LOOP_STRIP, theme::c(theme::SEL_TIME));
        }
    });
    // Fold in the corner over the keys (pick 6): All, Notes or Scale; a click steps it.
    label(window, cx, ox, oy, f.fold, g.kw() / 2.0, 0.0, RULER, theme::T_MICRO, theme::c(if f.fold == "All" { theme::FG_3 } else { theme::FG }), TextAlign::Center);

    // ----- the keys -----
    block(window, ox, oy, 0.0, RULER, g.kw(), gb - RULER, theme::c(theme::PAGE));
    window.with_content_mask(Some(ContentMask { bounds: rb(ox, oy, 0.0, RULER, g.kw(), gb - RULER) }), |window| {
        let last = (g.top + g.rows() + 1).min(g.list.len());
        // Soft rounded keys (P2, Leo 2026-12-02): a white key a light rounded bar the column's width, a black key a dark
        // shorter one, each in its own row; names on white keys (every one from 14 px rows, else C) in the page's grey.
        let folded = g.list.len() < 128;
        for i in g.top..last {
            let p = g.list[i] as i64;
            let y = RULER + (i - g.top) as f32 * g.row;
            if let Some(pads) = &f.pads {
                // A pad row: one light bar the column's width, its name from the left, cut with "…" (pick 7).
                window.paint_quad(fill(rb(ox, oy, 2.0, y + 1.0, g.kw() - 5.0, (g.row - 2.0).max(1.0)), theme::c(theme::FILL_3_SOLID)).corner_radii(px(theme::R2)));
                let name = pads.get(&p).cloned().unwrap_or_else(|| note_name(p));
                let shown = crate::kit::glyph::ellipsize(&name, g.kw() - 14.0, |s| s.chars().count() as f32 * 5.6);
                if g.row >= 10.0 { label(window, cx, ox, oy, &shown, 6.0, y, g.row, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left); }
                continue;
            }
            let black = is_black(p);
            let (c, kw) = if black { (theme::c(theme::SUNK_SOLID), (g.kw() * 0.6).round()) } else { (theme::c(theme::FILL_3_SOLID), g.kw() - 5.0) };
            window.paint_quad(fill(rb(ox, oy, 2.0, y + 1.0, kw, (g.row - 2.0).max(1.0)), c).corner_radii(px(theme::R2)));
            if !black && (folded || g.row >= NAME_ROW || p.rem_euclid(12) == 0) {
                label(window, cx, ox, oy, &note_name(p), g.kw() - 6.0, y, g.row, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Right);
            } else if black && folded {
                label(window, cx, ox, oy, &note_name(p), g.kw() - 6.0, y, g.row, theme::T_MICRO, theme::c(theme::FG_3), TextAlign::Right);
            }
        }
        // The pitch every selected note is on: its key lit.
        for i in g.top..last {
            let p = g.list[i] as i64;
            if f.sel_pitch(p) { block(window, ox, oy, 0.0, RULER + (i - g.top) as f32 * g.row, g.kw() - 1.0, g.row, theme::c(theme::ACCENT_PICK)); }
        }
    });
    crate::app::vgroove(window, ox + g.kw() - 1.0, oy + RULER, gb - RULER); // D8: debossed (Leo 2026-12-02)

    // ----- the lanes between the notes and the bar, in the same well, then the bar on the foot -----
    for (i, shown) in f.lanes.iter().enumerate().take(g.lanes) {
        let ly = g.lane_y(i);
        block(window, ox, oy, 0.0, ly - 1.0, g.w, 1.0, theme::c(theme::LINE_EDGE));
        window.with_content_mask(Some(ContentMask { bounds: rb(ox, oy, g.kw(), ly, g.grid_w(), g.lane_h) }), |window| {
            block(window, ox, oy, g.kw(), ly, g.grid_w(), g.lane_h, theme::c(theme::PAGE));
            vlines(f, window, ox, oy, ly, ly + g.lane_h, false);
            match shown {
                Shown::Note(lane) => {
                    for v in [0.5, 1.0] { block(window, ox, oy, g.kw(), g.lane_at(i, v), g.grid_w(), 1.0, line::Grid::Beat.color()); }
                    // The values as one filled curve through each note's start in the track's color (pick 4: the
                    // track's color on the well, no brown), a dot there (the hit test takes the same x and value).
                    let bottom = ly + g.lane_h;
                    let at = |x: f32, y: f32| point(px(x + ox), px(y + oy));
                    let mut area = PathBuilder::fill();
                    let mut started = false;
                    let mut last = g.kw();
                    for n in &f.notes {
                        let x = g.x(n.t + g.shift);
                        let y = g.lane_at(i, lane_of(n, *lane));
                        if !started { area.move_to(at(x, bottom)); started = true; }
                        area.line_to(at(x, y));
                        last = x;
                    }
                    if started {
                        area.line_to(at(last, bottom));
                        area.close();
                        if let Ok(p) = area.build() { window.paint_path(p, theme::ca(f.color, 0.3)); } // ds-ok: the velocity lane's fill in the track's color
                    }
                    let any = !f.sel.is_empty();
                    for n in &f.notes {
                        let x = g.x(n.t + g.shift);
                        if x < g.kw() - 4.0 || x > g.w + 4.0 { continue; }
                        let on = f.sel.contains(&n.id);
                        let y = g.lane_at(i, lane_of(n, *lane));
                        let dot = rb(ox, oy, x - 3.0, y - 3.0, 6.0, 6.0);
                        let ink = if on { theme::c(theme::WHITE) } else { Hsla { a: if any { 0.7 } else { 1.0 }, ..theme::c(f.color) } };
                        window.paint_quad(fill(dot, ink).corner_radii(theme::round(6.0)));
                    }
                }
                Shown::Cc(id) => cc_lane(f, i, id, window, ox, oy),
            }
            dim_outside(f, window, ox, oy, ly, ly + g.lane_h);
        });
        // Under the keys, empty: the bar's tabs pick what the lane shows.
        block(window, ox, oy, 0.0, ly, g.kw() - 1.0, g.lane_h, theme::c(theme::PAGE));
        crate::app::vgroove(window, ox + g.kw() - 1.0, oy + ly, g.lane_h); // D8
    }
    // The bar (its tabs and readout are elements over it).
    block(window, ox, oy, 0.0, g.bar_y(), g.w, LANE_BAR, theme::c(theme::FILL_1_SOLID));
    block(window, ox, oy, 0.0, g.bar_y(), g.w, 1.0, theme::c(theme::LINE_EDGE));
}

/// The loop brace's height in the roll's ruler (the arrangement's).
const LOOP_STRIP: f32 = crate::kit::theme::P_LOOP_STRIP;

/// Dims the well between `y0` and `y1` outside the clip and, while it loops, outside its loop (pick 10).
fn dim_outside(f: &Frame, window: &mut Window, ox: f32, oy: f32, y0: f32, y1: f32) {
    let g = &f.geom;
    let (a, b) = f.lp.map_or(f.clip, |(s, e)| (s.max(f.clip.0), e.min(f.clip.1)));
    let (xa, xb) = (g.x(a).clamp(g.kw(), g.w), g.x(b).clamp(g.kw(), g.w));
    let shade = theme::c(theme::SCRIM);
    block(window, ox, oy, g.kw(), y0, xa - g.kw(), y1 - y0, shade);
    block(window, ox, oy, xb, y0, g.w - xb, y1 - y0, shade);
}

/// A controller lane: its line in the track's color, flat before the first point and after the last, the points as
/// small squares; pitch bend's middle (and Pan's) as a line.
fn cc_lane(f: &Frame, i: usize, id: &str, window: &mut Window, ox: f32, oy: f32) {
    let g = &f.geom;
    let vy = |v: f64| g.lane_at(i, v);
    if id == "pb" || id == "10" { block(window, ox, oy, g.kw(), vy(0.5).round(), g.grid_w(), 1.0, line::Grid::Bar.color()); }
    let Some(pts) = f.cc.get(id).filter(|p| !p.is_empty()) else { return };
    let at = |x: f32, y: f32| point(px(x + ox), px(y + oy));
    let mut pb = PathBuilder::stroke(px(1.5)); // ds-ok: the web lane line
    pb.move_to(at(g.kw(), vy(pts[0].1)));
    for &(t, v) in pts { pb.line_to(at(g.x(t + g.shift), vy(v))); }
    pb.line_to(at(g.w, vy(pts[pts.len() - 1].1)));
    if let Ok(p) = pb.build() { window.paint_path(p, theme::c(f.color)); }
    for &(t, v) in pts {
        let x = g.x(t + g.shift);
        if x >= g.kw() - 3.0 && x <= g.w + 3.0 { block(window, ox, oy, x.round() - 2.0, vy(v).round() - 2.0, 4.0, 4.0, theme::c(theme::WHITE)); }
    }
}

impl Frame {
    /// Is a pitch the one every selected note is on (a click on its key selects them)?
    fn sel_pitch(&self, p: i64) -> bool { !self.sel.is_empty() && self.notes.iter().filter(|n| self.sel.contains(&n.id)).all(|n| n.p == p) && self.notes.iter().any(|n| self.sel.contains(&n.id)) }
}

/// Where vertical lines go over `n` note rows of height `row` from `y0`: each row's height less the row line's halves
/// (the light one at its top, the dark one at its foot), so they never cross a row line.
fn row_spans(y0: f32, row: f32, n: usize, hair: f32, y1: f32) -> Vec<(f32, f32)> {
    (0..n).map(|i| y0 + i as f32 * row).map(|y| (y + hair, (row - 2.0 * hair).max(0.0))).filter(|(y, h)| *h > 0.0 && *y < y1).collect()
}

/// Bar lines, beat lines and the grid's own lines when they are at least 6 px apart. Over the note rows (`rows`) they
/// stop short of each row line, so a crossing is the row line's colors only, as the arrangement's.
fn vlines(f: &Frame, window: &mut Window, ox: f32, oy: f32, y0: f32, y1: f32, rows: bool) {
    let g = &f.geom;
    let (a, z) = (g.tick(g.kw()), g.tick(g.w));
    // Zebra, as the arrangement (Leo 2026-12-02, "maybe also grid as zebra"): every other bar a step lighter; zoomed
    // out, every other group of the bars the lines show (2, 4, 8 … bars), so it never turns to stripes.
    let group = f.bar * editor_core::roll::view::bars_every(f.bar * g.ppt, editor_core::roll::view::LINE_PX) as f64;
    {
        let mut k = (a / group).floor() as i64;
        while (k as f64) * group <= z {
            if k.rem_euclid(2) == 1 {
                let (x0, x1) = (g.x(k as f64 * group).max(g.kw()), g.x((k + 1) as f64 * group));
                if x1 > x0 { block(window, ox, oy, x0, y0, x1 - x0, y1 - y0, theme::c(theme::ZEBRA)); }
            }
            k += 1;
        }
    }
    // As the arrangement's grid (kit::line, 1 pt): beats and steps at a beat's strength, bars at a bar's, the 1 pt
    // before each place, stopping short of the row lines; each kind skips the places a stronger one takes.
    let d = window.scale_factor().max(1.0);
    let half = theme::LINE_W / 2.0;
    let snap = |x: f32| ((x + ox) * d).round() / d - ox;
    let spans = if rows { row_spans(RULER, g.row, (g.top + g.rows() + 1).min(g.list.len()).saturating_sub(g.top), half, y1) } else { vec![(y0, y1 - y0)] };
    let mut each = |step: f64, kind: line::Grid, skip: f64| {
        if step * g.ppt < 6.0 && step < group { return; }
        let mut t = (a / step).floor() * step;
        while t <= z {
            let x = snap(g.x(t));
            let under = skip > 0.0 && skip * g.ppt >= 6.0 && (t / skip - (t / skip).round()).abs() < 1e-9;
            if x >= g.kw() && !under {
                for &(y, h) in &spans { block(window, ox, oy, x - theme::LINE_W, y, theme::LINE_W, h, kind.color()); }
            }
            t += step;
        }
    };
    each(f.step, line::Grid::Beat, PPQ_BEAT);
    each(PPQ_BEAT, line::Grid::Beat, f.bar);
    each(group, line::Grid::Bar, 0.0);
}
const PPQ_BEAT: f64 = project::PPQ;

fn note(f: &Frame, n: &Note, ghost: bool, window: &mut Window, cx: &mut App, ox: f32, oy: f32) {
    let g = &f.geom;
    let Some(y) = g.y(n.p) else { return };
    let (x0, x1) = (g.x(n.t + g.shift), g.x(n.t + n.d + g.shift));
    if x1 < g.kw() || x0 > g.w || y + g.row < RULER || y > g.grid_bottom() { return; }
    let on = f.sel.contains(&n.id);
    // On device pixels, a hair in from each end, so a note on a grid line sits beside it, as on the timeline.
    let d = window.scale_factor().max(1.0);
    let hair = 1.0 / d;
    let snap = |x: f32| ((x + ox) * d).round() / d - ox;
    let nx = snap(x0) + hair;
    let w = (snap(x1) - hair - nx).max(2.0);
    let bounds = rb(ox, oy, nx, y + 1.0, w, g.row - 2.0);
    if ghost {
        toggle::boxed(window, bounds, crate::kit::line::clear(), Some(theme::c(theme::WHITE)));
        return;
    }
    // The track's color with square corners, as strong as its velocity (never under 45 %), fainter with a chance under
    // 100 %, grey while deactivated; selected notes white, the rest at 70 % while any are (pick 3).
    let base = if n.off { theme::c(theme::FILL_4_SOLID) } else if on { theme::c(theme::WHITE) } else { theme::c(f.color) };
    let a = if n.off { 0.6 } else if on { 1.0 } else { note_alpha(n.v, n.c, !f.sel.is_empty()) };
    window.paint_quad(fill(bounds, Hsla { a, ..base }));
    // Locked for agents: a 1 px frame, so it reads as held.
    if n.lk { toggle::boxed(window, rb(ox, oy, x0 + 1.0, y + 1.5, (x1 - x0 - 2.0).max(1.0), g.row - 3.0), crate::kit::line::clear(), Some(theme::c(if on { theme::WHITE } else { theme::FG }))); }
    // Its pitch on it where it fits with room round it, never as tall as the note.
    // A value being dragged in a lane shows on its note, so stacked chord notes say which is which (pick 5).
    let words = match &f.held { Some((id, v)) if *id == n.id => v.clone(), _ => note_name(n.p) };
    if let Some(sz) = editor_core::roll::layout::note_name_size(g.row, x1 - x0, &[theme::T_MICRO, theme::T_NANO]) {
        let ink = theme::c(theme::LABEL);
        label(window, cx, ox, oy, &words, x0.max(g.kw()) + 3.0, y, g.row, sz, ink, TextAlign::Left);
    } else if f.held.as_ref().is_some_and(|(id, _)| *id == n.id) {
        // Too small for words inside: over it.
        label(window, cx, ox, oy, &words, x0.max(g.kw()), y - 14.0, 14.0, theme::T_MICRO, theme::c(theme::WHITE), TextAlign::Left);
    }
}

#[cfg(test)]
mod row_span_tests {
    use super::row_spans;

    #[test]
    fn grid_lines_stop_short_of_every_row_line() {
        let (row, hair) = (12.0_f32, 0.5_f32);
        let spans = row_spans(20.0, row, 5, hair, 1000.0);
        assert_eq!(spans.len(), 5);
        for i in 1..5 {
            // Row line i: its dark half on the row above's last device pixel, its light half on this row's first.
            let at = 20.0 + i as f32 * row;
            for &(y, h) in &spans { assert!(y + h <= at - hair || y >= at + hair, "span {y}+{h} crosses the row line at {at}"); }
        }
    }
}
