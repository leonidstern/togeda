//! Paints the roll from a `Frame` (one canvas, like the timeline and Session View): ruler with bar numbers, the keys
//! as soft rounded keys, rows (a faint line each and, with a scale, notes outside it darker), grid lines, notes
//! in the track's color with square corners (N-b) and their pitch names (fainter with a chance under 100 %, selected ones framed in
//! white), the lane as a filled curve with a dot per note (P2 on the component lab, Leo 2026-12-02). Colors and sizes come
//! from the kit's tokens; the pixel positions come from `layout::Geom`, the same numbers a click is tested against.
use super::layout::*;
use super::ops::{lane_of, Shown};
use crate::kit::{theme, toggle};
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
    let area = rb(ox, oy, KEYS, RULER, g.grid_w(), gb - RULER);
    window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
        let (x0, x1) = (KEYS, g.w);
        let hair = 1.0 / window.scale_factor().max(1.0);
        // The arrangement's lane grey under the grid (Leo 2026-12-03, "for piano roll use same colors maybe and grid
        // look like as arrangement"); outside the clip stays darker below.
        block(window, ox, oy, x0, RULER, x1 - x0, gb - RULER, theme::c(theme::FILL_2_TWICE_SOLID));
        // rows: black keys a step darker; with a scale, what's outside it
        let last = (g.top + g.rows() + 1).min(g.list.len());
        for i in g.top..last {
            let p = g.list[i] as i64;
            let y = RULER + (i - g.top) as f32 * g.row;
            // P2 (Leo 2026-12-02): a faint line under every row; with a scale, what's outside it darker.
            if f.scale.is_some() && !in_scale(f.scale.as_ref(), p) { block(window, ox, oy, x0, y, x1 - x0, g.row, theme::c(theme::SUNK)); }
            // Debossed as the arrangement's track lines: a dark hair, a light one under it; stronger under each C and
            // the scale's root.
            let strong = p.rem_euclid(12) == 0 || f.scale.as_ref().is_some_and(|s| p.rem_euclid(12) == s.0.rem_euclid(12));
            block(window, ox, oy, x0, y + g.row - hair, x1 - x0, hair, theme::ca(theme::EDGE, if strong { 0.5 } else { 0.2 }));
            block(window, ox, oy, x0, y + g.row, x1 - x0, hair, theme::ca(theme::WHITE, if strong { 0.06 } else { 0.03 }));
        }
        // outside the clip
        let (cs, ce) = (g.x(f.clip.0).clamp(KEYS, g.w), g.x(f.clip.1).clamp(KEYS, g.w));
        block(window, ox, oy, KEYS, RULER, cs - KEYS, gb - RULER, theme::c(theme::SUNK));
        block(window, ox, oy, ce, RULER, g.w - ce, gb - RULER, theme::c(theme::SUNK));
        vlines(f, window, ox, oy, RULER, gb, true);
        // notes
        for n in &f.ghosts { note(f, n, true, window, cx, ox, oy); }
        for n in &f.notes { note(f, n, false, window, cx, ox, oy); }
        if let Some(t) = f.step_line {
            let x = g.x(t);
            if x >= KEYS && x < g.w { block(window, ox, oy, x, RULER, 1.0, g.grid_bottom() - RULER, theme::c(theme::ACCENT)); }
        }
        if let Some((a, c, d, e)) = f.boxed {
            let (x, y) = (a.min(d), c.min(e));
            let (w, h) = ((a - d).abs(), (c - e).abs());
            block(window, ox, oy, x, y, w, h, theme::ca(theme::ACCENT, 0.15));
            for (bx, by, bw, bh) in [(x, y, w, 1.0), (x, y + h - 1.0, w, 1.0), (x, y, 1.0, h), (x + w - 1.0, y, 1.0, h)] { block(window, ox, oy, bx, by, bw, bh, theme::c(theme::ACCENT)); }
        }
    });

    // ----- the ruler: bar numbers over the grid -----
    block(window, ox, oy, 0.0, 0.0, g.w, RULER, theme::c(theme::FILL_1_SOLID));
    block(window, ox, oy, 0.0, RULER - 1.0, g.w, 1.0, theme::c(theme::EDGE));
    window.with_content_mask(Some(ContentMask { bounds: rb(ox, oy, KEYS, 0.0, g.grid_w(), RULER) }), |window| {
        // Zoomed out, the numbers go every 2, 4, 8 … bars and the ticks with the bar lines (Live), never crowding.
        let bar_px = f.bar * g.ppt;
        let (every, ticks) = (editor_core::roll::view::bars_every(bar_px, editor_core::roll::view::LABEL_PX), editor_core::roll::view::bars_every(bar_px, editor_core::roll::view::LINE_PX));
        let mut k = ((g.tick(KEYS) / f.bar).floor() as i64).div_euclid(ticks) * ticks;
        loop {
            let t = k as f64 * f.bar;
            let x = g.x(t);
            if x > g.w { break; }
            block(window, ox, oy, x, RULER * 0.5, 1.0, RULER * 0.5, theme::c(theme::RULER_TICK));
            if k >= 0 && k.rem_euclid(every) == 0 { label(window, cx, ox, oy, &format!("{}", k + 1), x + 4.0, 0.0, RULER * 0.6, theme::T_XS, theme::c(theme::RULER_TEXT), TextAlign::Left); }
            k += ticks;
        }
    });

    // ----- the keys -----
    block(window, ox, oy, 0.0, RULER, KEYS, gb - RULER, theme::c(theme::PAGE));
    window.with_content_mask(Some(ContentMask { bounds: rb(ox, oy, 0.0, RULER, KEYS, gb - RULER) }), |window| {
        let last = (g.top + g.rows() + 1).min(g.list.len());
        // Soft rounded keys (P2, Leo 2026-12-02): a white key a light rounded bar the column's width, a black key a dark
        // shorter one, each in its own row; names on white keys (every one from 14 px rows, else C) in the page's grey.
        let folded = g.list.len() < 128;
        for i in g.top..last {
            let p = g.list[i] as i64;
            let y = RULER + (i - g.top) as f32 * g.row;
            let black = is_black(p);
            let (c, kw) = if black { (theme::c(theme::SUNK_SOLID), (KEYS * 0.6).round()) } else { (theme::c(theme::FILL_3_SOLID), KEYS - 5.0) };
            window.paint_quad(fill(rb(ox, oy, 2.0, y + 1.0, kw, (g.row - 2.0).max(1.0)), c).corner_radii(px(theme::R2)));
            if !black && (folded || g.row >= NAME_ROW || p.rem_euclid(12) == 0) {
                label(window, cx, ox, oy, &note_name(p), KEYS - 6.0, y, g.row, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Right);
            } else if black && folded {
                label(window, cx, ox, oy, &note_name(p), KEYS - 6.0, y, g.row, theme::T_MICRO, theme::c(theme::FG_3), TextAlign::Right);
            }
        }
        // The pitch every selected note is on: its key lit.
        for i in g.top..last {
            let p = g.list[i] as i64;
            if f.sel_pitch(p) { block(window, ox, oy, 0.0, RULER + (i - g.top) as f32 * g.row, KEYS - 1.0, g.row, theme::ca(theme::ACCENT, 0.35)); }
        }
    });
    crate::app::vgroove(window, ox + KEYS - 1.0, oy + RULER, gb - RULER); // D8: debossed (Leo 2026-12-02)

    // ----- the bar over the lanes (its buttons are elements over it), then each lane -----
    block(window, ox, oy, 0.0, gb, g.w, LANE_BAR, theme::c(theme::FILL_1_SOLID));
    block(window, ox, oy, 0.0, gb, g.w, 1.0, theme::c(theme::EDGE));
    for (i, shown) in f.lanes.iter().enumerate().take(g.lanes) {
        let ly = g.lane_y(i);
        if i > 0 { block(window, ox, oy, 0.0, ly - 1.0, g.w, 1.0, theme::c(theme::EDGE)); }
        window.with_content_mask(Some(ContentMask { bounds: rb(ox, oy, KEYS, ly, g.grid_w(), g.lane_h) }), |window| {
            block(window, ox, oy, KEYS, ly, g.grid_w(), g.lane_h, theme::c(theme::SUNK));
            vlines(f, window, ox, oy, ly, ly + g.lane_h, false);
            match shown {
                Shown::Note(lane) => {
                    for v in [0.0, 0.5, 1.0] { block(window, ox, oy, KEYS, g.lane_at(i, v), g.grid_w(), 1.0, theme::c(theme::FILL_2)); }
                    // P2 (Leo 2026-12-02): the values as one filled curve through each note's start, and a dot there
                    // in the note's color (the hit test takes the same x and value).
                    let bottom = ly + g.lane_h;
                    let at = |x: f32, y: f32| point(px(x + ox), px(y + oy));
                    let mut area = PathBuilder::fill();
                    let mut started = false;
                    let mut last = KEYS;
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
                        if let Ok(p) = area.build() { window.paint_path(p, Hsla { a: 0.35, ..heat(0.5) }); }
                    }
                    for n in &f.notes {
                        let x = g.x(n.t + g.shift);
                        if x < KEYS - 4.0 || x > g.w + 4.0 { continue; }
                        let on = f.sel.contains(&n.id);
                        let v = lane_of(n, *lane) as f32;
                        let y = g.lane_at(i, v as f64);
                        let dot = rb(ox, oy, x - 3.0, y - 3.0, 6.0, 6.0);
                        window.paint_quad(fill(dot, heat(v)).corner_radii(theme::round(6.0)));
                        if on { toggle::boxed(window, rb(ox, oy, x - 4.0, y - 4.0, 8.0, 8.0), theme::ca(theme::WHITE, 0.0), Some(theme::c(theme::WHITE))); }
                    }
                }
                Shown::Cc(id) => cc_lane(f, i, id, window, ox, oy),
            }
        });
        // Under the keys, empty: the bar's tabs above pick what the lane shows (Leo 2026-12-03, "maybe remove vel
        // dropdown hence we have tabs there?").
        block(window, ox, oy, 0.0, ly, KEYS - 1.0, g.lane_h, theme::c(theme::PAGE));
        crate::app::vgroove(window, ox + KEYS - 1.0, oy + ly, g.lane_h); // D8
    }
}

/// A controller lane: its line in the track's color, flat before the first point and after the last, the points as
/// small squares; pitch bend's middle (and Pan's) as a line.
fn cc_lane(f: &Frame, i: usize, id: &str, window: &mut Window, ox: f32, oy: f32) {
    let g = &f.geom;
    let vy = |v: f64| g.lane_at(i, v);
    if id == "pb" || id == "10" { block(window, ox, oy, KEYS, vy(0.5).round(), g.grid_w(), 1.0, theme::c(theme::FILL_3)); }
    let Some(pts) = f.cc.get(id).filter(|p| !p.is_empty()) else { return };
    let at = |x: f32, y: f32| point(px(x + ox), px(y + oy));
    let mut pb = PathBuilder::stroke(px(1.5)); // ds-ok: the web lane line
    pb.move_to(at(KEYS, vy(pts[0].1)));
    for &(t, v) in pts { pb.line_to(at(g.x(t + g.shift), vy(v))); }
    pb.line_to(at(g.w, vy(pts[pts.len() - 1].1)));
    if let Ok(p) = pb.build() { window.paint_path(p, theme::c(f.color)); }
    for &(t, v) in pts {
        let x = g.x(t + g.shift);
        if x >= KEYS - 3.0 && x <= g.w + 3.0 { block(window, ox, oy, x.round() - 2.0, vy(v).round() - 2.0, 4.0, 4.0, theme::c(theme::WHITE)); }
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
    let (a, z) = (g.tick(KEYS), g.tick(g.w));
    // Zebra, as the arrangement (Leo 2026-12-02, "maybe also grid as zebra"): every other bar a step lighter; zoomed
    // out, every other group of the bars the lines show (2, 4, 8 … bars), so it never turns to stripes.
    let group = f.bar * editor_core::roll::view::bars_every(f.bar * g.ppt, editor_core::roll::view::LINE_PX) as f64;
    {
        let mut k = (a / group).floor() as i64;
        while (k as f64) * group <= z {
            if k.rem_euclid(2) == 1 {
                let (x0, x1) = (g.x(k as f64 * group).max(KEYS), g.x((k + 1) as f64 * group));
                if x1 > x0 { block(window, ox, oy, x0, y0, x1 - x0, y1 - y0, theme::ca(theme::WHITE, 0.03)); }
            }
            k += 1;
        }
    }
    // As the arrangement's grid: one dark hair a line, stronger on bars, on device pixels (light halves only on the
    // row lines: Leo 2026-12-03, pick 3); each kind skips the places a stronger one takes.
    let d = window.scale_factor().max(1.0);
    let hair = 1.0 / d;
    let snap = |x: f32| ((x + ox) * d).round() / d - ox;
    let spans = if rows { row_spans(RULER, g.row, (g.top + g.rows() + 1).min(g.list.len()).saturating_sub(g.top), hair, y1) } else { vec![(y0, y1 - y0)] };
    let mut each = |step: f64, dark: f32, skip: f64| {
        if step * g.ppt < 6.0 && step < group { return; }
        let mut t = (a / step).floor() * step;
        while t <= z {
            let x = snap(g.x(t));
            let under = skip > 0.0 && skip * g.ppt >= 6.0 && (t / skip - (t / skip).round()).abs() < 1e-9;
            if x >= KEYS && !under {
                for &(y, h) in &spans { block(window, ox, oy, x - hair, y, hair, h, theme::ca(theme::EDGE, dark)); }
            }
            t += step;
        }
    };
    each(f.step, 0.04, PPQ_BEAT);
    each(PPQ_BEAT, 0.08, f.bar);
    each(group, 0.3, 0.0);
}
const PPQ_BEAT: f64 = project::PPQ;

fn note(f: &Frame, n: &Note, ghost: bool, window: &mut Window, cx: &mut App, ox: f32, oy: f32) {
    let g = &f.geom;
    let Some(y) = g.y(n.p) else { return };
    let (x0, x1) = (g.x(n.t + g.shift), g.x(n.t + n.d + g.shift));
    if x1 < KEYS || x0 > g.w || y + g.row < RULER || y > g.grid_bottom() { return; }
    let on = f.sel.contains(&n.id);
    // On device pixels, a hair in from each end, so a note on a grid line sits beside it, as on the timeline.
    let d = window.scale_factor().max(1.0);
    let hair = 1.0 / d;
    let snap = |x: f32| ((x + ox) * d).round() / d - ox;
    let nx = snap(x0) + hair;
    let w = (snap(x1) - hair - nx).max(2.0);
    let bounds = rb(ox, oy, nx, y + 1.0, w, g.row - 2.0);
    if ghost {
        toggle::boxed(window, bounds, theme::ca(theme::WHITE, 0.0), Some(theme::c(theme::WHITE)));
        return;
    }
    // N-b (Leo 2026-12-02 on the lab): the track's color with square corners, fainter with a chance under 100 %, grey
    // while deactivated; a selected note keeps its color and gets a white frame.
    let base = if n.off { theme::c(theme::FILL_4_SOLID) } else { theme::c(f.color) };
    let a = if n.off { 0.6 } else { n.c.map_or(1.0, |c| 0.45 + 0.55 * c as f32) };
    window.paint_quad(fill(bounds, Hsla { a, ..base }));
    if on { toggle::boxed(window, bounds, theme::ca(theme::WHITE, 0.0), Some(theme::c(theme::WHITE))); }
    // Locked for agents: a 1 px frame, so it reads as held.
    if n.lk { toggle::boxed(window, rb(ox, oy, x0 + 1.0, y + 1.5, (x1 - x0 - 2.0).max(1.0), g.row - 3.0), theme::ca(theme::WHITE, 0.0), Some(theme::c(if on { theme::WHITE } else { theme::FG }))); }
    // Its pitch on it where it fits with room round it, never as tall as the note.
    if let Some(sz) = editor_core::roll::layout::note_name_size(g.row, x1 - x0, &[theme::T_MICRO, theme::T_NANO]) {
        let ink = theme::c(theme::PAGE);
        label(window, cx, ox, oy, &note_name(n.p), x0.max(KEYS) + 3.0, y, g.row, sz, ink, TextAlign::Left);
    }
}

/// Velocity as a ramp from cool (soft) to warm (loud), two of the track colors mixed (P2 on the lab).
fn heat(v: f32) -> Hsla {
    let (a, b, t) = (theme::TRACK[1], theme::TRACK[0], v.clamp(0.0, 1.0));
    let ch = |s: u32| (((a >> s) & 255) as f32 * (1.0 - t) + ((b >> s) & 255) as f32 * t).round() as u32;
    theme::c((ch(16) << 16) | (ch(8) << 8) | ch(0))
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
