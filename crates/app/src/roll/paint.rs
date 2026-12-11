//! Paints the roll from a `Frame` (one canvas, like the timeline and Session View): the 18 pt ruler with bar numbers and
//! the loop brace, Fold in the corner, the keys as soft rounded keys, and the notes in a near-black well with the track's
//! color as their ink (Leo 2026-12-04, roll picks 3, 6, 10: the plug-in cards' well): rows of the project's scale a step
//! lighter and its root a step more, faint light grid lines, notes in the track's color with square corners, as strong as
//! their velocity (never under 45 %), selected ones in the track's color at full strength with the rest at 70 %, and outside the clip or its loop the
//! well dimmed. The lanes sit under the notes in the same well, the velocity a filled curve in the track's color, and the
//! lanes' bar is the roll's foot. Colors and sizes come from the kit's tokens; the pixel positions come from
//! `layout::Geom`, the same numbers a click is tested against.
use super::layout::*;
use super::ops::{lane_of, Lane, Shown};
use crate::kit::{line, theme, toggle};
use gpui::{App, Bounds, ContentMask, Hsla, PathBuilder, Pixels, TextAlign, Window, fill, point, px, size};
use project::types::Note;
use std::collections::{BTreeMap, BTreeSet};

/// Everything one frame paints.
/// A frame's notes: the clip's own as `RollView::data` keeps them (no copy while nothing is dragged), or a drag's.
pub enum NoteList { Clip(std::rc::Rc<super::ClipData>), Own(Vec<Note>) }
impl std::ops::Deref for NoteList {
    type Target = [Note];
    fn deref(&self) -> &[Note] { match self { NoteList::Clip(d) => &d.notes, NoteList::Own(v) => v } }
}

pub struct Frame {
    pub geom: Geom,
    /// The notes as shown: the clip's, with a drag in progress applied.
    pub notes: NoteList,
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
    /// The Doc's time selection over this clip's track, in timeline ticks: shaded as on the Arrangement.
    pub range: Option<(f64, f64)>,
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
    /// Pitches sounding now on the clip's track while the song plays: their keys light in the track's color.
    pub sounding: BTreeSet<i64>,
    /// Where the song plays in the clip (timeline ticks, a loop's repeats folded back), while it does.
    pub playhead: Option<f64>,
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
    toggle::text(window, cx, s, x + ox, y + oy + (h - (sz + 4.0)) / 2.0, sz, color, align);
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
            // A row line under each row, a bar's strength under each C: a hairline, as the arrangement's grid (Leo 2026-12-04).
            block(window, ox, oy, x0, y + g.row - half, x1 - x0, line::hair(window), (if p.rem_euclid(12) == 0 { line::Grid::Bar } else { line::Grid::Beat }).color());
        }
        // Where lines cross, the stronger runs through (Leo 2026-12-04, pin 109 "why not connected here?"): the bar and beat
        // lines run unbroken over the rows' lines, and the C rows' bar-strength lines go over them again.
        vlines(f, window, ox, oy, RULER, gb, false);
        for i in g.top..last {
            if (g.list[i] as i64).rem_euclid(12) != 0 { continue; }
            let y = RULER + (i - g.top) as f32 * g.row;
            block(window, ox, oy, x0, y + g.row - half, x1 - x0, line::hair(window), line::Grid::Bar.color());
        }
        // notes
        for n in &f.ghosts { note(f, n, true, window, cx, ox, oy, None); }
        if let Some((s, e)) = f.range {
            let (a, b) = (g.x(s).max(g.kw()), g.x(e).min(g.w));
            if b > a { block(window, ox, oy, a, RULER, b - a, g.grid_bottom() - RULER, Hsla { a: 0.35, ..theme::c(theme::SEL_TIME) }); }
        }
        notes(f, window, cx, ox, oy);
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
    block(window, ox, oy, 0.0, 0.0, g.w, RULER, theme::c(theme::FILL_2_SOLID));
    // The ruler's foot a bar-strength hairline, quieter than an edge (Leo 2026-12-04, "can be less visible").
    block(window, ox, oy, 0.0, RULER - line::hair(window), g.w, line::hair(window), line::Grid::Bar.color());
    window.with_content_mask(Some(ContentMask { bounds: rb(ox, oy, g.kw(), 0.0, g.grid_w(), RULER) }), |window| {
        // Zoomed out, the numbers go every 2, 4, 8 … bars and the ticks with the bar lines (Live), never crowding.
        let bar_px = f.bar * g.ppt;
        let (every, ticks) = (editor_core::roll::view::bars_every(bar_px, editor_core::roll::view::LABEL_PX), editor_core::roll::view::bars_every(bar_px, editor_core::roll::view::LINE_PX));
        let mut k = ((g.tick(g.kw()) / f.bar).floor() as i64).div_euclid(ticks) * ticks;
        loop {
            let t = k as f64 * f.bar;
            let x = g.x(t);
            if x > g.w { break; }
            // The tick the bar line's own hairline, on the device pixel the grid's line takes (Leo 2026-12-04, "not exactly on grid").
            let d = window.scale_factor().max(1.0);
            let xs = ((x + ox) * d).round() / d - ox;
            block(window, ox, oy, xs - 1.0 / d, RULER * 0.4, 1.0 / d, RULER * 0.6, theme::c(theme::RULER_TICK));
            // Numbers small and grey, as the "All" in the corner (Leo 2026-12-04).
            if k >= 0 && k.rem_euclid(every) == 0 { label(window, cx, ox, oy, &format!("{}", k + 1), xs + 3.0, 0.0, RULER - LOOP_STRIP, theme::T_MICRO, theme::c(theme::FG_3), TextAlign::Left); }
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
    crate::kit::hot::frame("roll"); // the keys hover (states audit 8a, kit::hot)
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
                crate::kit::hot::paint(window, (ox + 2.0, oy + y + 1.0, g.kw() - 5.0, (g.row - 2.0).max(1.0)));
                let name = pads.get(&p).cloned().unwrap_or_else(|| note_name(p));
                let shown = crate::kit::glyph::ellipsize(&name, g.kw() - 14.0, |s| s.chars().count() as f32 * 5.6);
                if g.row >= 10.0 { label(window, cx, ox, oy, &shown, 6.0, y, g.row, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left); }
                continue;
            }
            let black = is_black(p);
            let (c, kw) = if black { (theme::c(theme::SUNK_SOLID), (g.kw() * 0.6).round()) } else { (theme::c(theme::FILL_3_SOLID), g.kw() - 5.0) };
            window.paint_quad(fill(rb(ox, oy, 2.0, y + 1.0, kw, (g.row - 2.0).max(1.0)), c).corner_radii(px(theme::R2)));
            // 8a (Leo 2026-12-05): a key under the pointer takes HOVER, PRESSED while it is held; a note stays as it is.
            crate::kit::hot::paint(window, (ox + 2.0, oy + y + 1.0, kw, (g.row - 2.0).max(1.0)));
            if !black && (folded || g.row >= NAME_ROW || p.rem_euclid(12) == 0) {
                label(window, cx, ox, oy, &note_name(p), g.kw() - 6.0, y, g.row, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Right);
            } else if black && folded {
                label(window, cx, ox, oy, &note_name(p), g.kw() - 6.0, y, g.row, theme::T_MICRO, theme::c(theme::FG_3), TextAlign::Right);
            }
        }
        // The pitch every selected note is on: its key lit (found once, not once a key row).
        let lit = f.sel_pitch();
        for i in g.top..last {
            let p = g.list[i] as i64;
            if lit == Some(p) { block(window, ox, oy, 0.0, RULER + (i - g.top) as f32 * g.row, g.kw() - 1.0, g.row, theme::c(theme::ACCENT_PICK)); }
            if f.sounding.contains(&p) {
                let kw = if f.pads.is_none() && is_black(p) { (g.kw() * 0.6).round() } else { g.kw() - 5.0 };
                window.paint_quad(fill(rb(ox, oy, 2.0, RULER + (i - g.top) as f32 * g.row + 1.0, kw, (g.row - 2.0).max(1.0)), theme::c(f.color)).corner_radii(px(theme::R2)));
            }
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
            // The lane's value lines, faint hairlines at its top, middle and foot: the corner's labels sit on them.
            let hair = line::hair(window);
            for (v, _) in lane_scale(shown) { block(window, ox, oy, g.kw(), g.lane_at(i, v).round(), g.grid_w(), hair, line::Grid::Beat.color()); }
            match shown {
                Shown::Note(lane) => {
                    // The values as one filled curve through each note's start in the track's color (pick 4: the
                    // track's color on the well, no brown), a dot there (the hit test takes the same x and value).
                    let bottom = ly + g.lane_h;
                    let at = |x: f32, y: f32| point(px(x + ox), px(y + oy));
                    let pts = curve_points(f.notes.iter().map(|n| (g.x(n.t + g.shift), g.lane_at(i, lane_of(n, *lane)))), g.kw(), g.w, CURVE_COL);
                    if let (Some(&(x0, _)), Some(&(x1, _))) = (pts.first(), pts.last()) {
                        let mut area = PathBuilder::fill();
                        area.move_to(at(x0, bottom));
                        for &(x, y) in &pts { area.line_to(at(x, y)); }
                        area.line_to(at(x1, bottom));
                        area.close();
                        if let Ok(p) = area.build() { window.paint_path(p, theme::ca(f.color, 0.3)); } // ds-ok: the velocity lane's fill in the track's color
                    }
                    let any = !f.sel.is_empty();
                    // Dots too close to tell apart (more than one every DOT_GAP px on average) aren't drawn, selected or
                    // not (selected notes are at full strength in the grid): the curve says the values, and 5,000 dots were half a
                    // frame.
                    let crowded = dots_crowded(f.notes.iter().map(|n| g.x(n.t + g.shift)), g.kw(), g.w);
                    for n in f.notes.iter() {
                        let x = g.x(n.t + g.shift);
                        if x < g.kw() - 4.0 || x > g.w + 4.0 { continue; }
                        if crowded { break; }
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
        // Under the keys (Leo 2026-12-04, lane corner pick 1): the lane's scale in small grey numbers on its value lines,
        // right-aligned at the lane's edge; the first note lane's middle gives way to the selected notes' value field while notes are selected
        // (an element over the canvas, `corner_field`) when the lane is tall enough for it.
        block(window, ox, oy, 0.0, ly, g.kw() - 1.0, g.lane_h, theme::c(theme::PAGE));
        crate::app::vgroove(window, ox + g.kw() - 1.0, oy + ly, g.lane_h); // D8
        let field = i == 0 && matches!(shown, Shown::Note(_)) && corner_field(g.lane_h) && (!f.sel.is_empty() || f.held.is_some());
        let lead = theme::T_MICRO + 4.0;
        for (k, (v, s)) in lane_scale(shown).iter().enumerate() {
            if k == 1 && (field || g.lane_h < CORNER_MID_MIN) { continue; }
            let top = (g.lane_at(i, *v).round() - lead / 2.0).clamp(ly + 1.0, ly + g.lane_h - lead - 1.0);
            label(window, cx, ox, oy, s, g.kw() - 1.0 - CORNER_INSET, top, lead, theme::T_MICRO, theme::c(theme::FG_3), TextAlign::Right);
        }
    }
    // The bar (its tabs and readout are elements over it).
    block(window, ox, oy, 0.0, g.bar_y(), g.w, LANE_BAR, theme::c(theme::FILL_2_SOLID));
    block(window, ox, oy, 0.0, g.bar_y(), g.w, 1.0, theme::c(theme::LINE_EDGE));
    // The playhead while the song plays the clip (Live's piano roll): from the ruler's top down through the notes and
    // the lanes, last, as on the timeline; a looping clip's wraps back to the loop's start.
    if let Some(t) = f.playhead {
        let x = g.x(t);
        if x >= g.kw() && x < g.w {
            window.with_content_mask(Some(ContentMask { bounds: rb(ox, oy, g.kw(), 0.0, g.grid_w(), g.bar_y()) }), |window| {
                crate::kit::line::playhead_haloed(window, ox + x, oy, oy + g.bar_y());
            });
        }
    }
}

/// The lane's scale as the corner under the keys labels it: (value 0..1, words) at its top, middle and foot. Velocity
/// 127 · 64 · 1, Chance 100% · 50% · 0%, pitch bend +100 · 0 · −100 (its shown range), other controllers 127 · 64 · 0.
pub fn lane_scale(l: &Shown) -> [(f64, String); 3] {
    let at = |a: &str, b: &str, c: &str| [(1.0, a.to_string()), (0.5, b.to_string()), (0.0, c.to_string())];
    match l {
        Shown::Note(Lane::Velocity) => at("127", "64", "1"),
        Shown::Note(Lane::Chance) => at("100%", "50%", "0%"),
        Shown::Cc(id) if id == "pb" => at("+100", "0", "\u{2212}100"),
        Shown::Cc(id) => at(&snapshot::cc::cc_shown(id, 1.0), &snapshot::cc::cc_shown(id, 0.5), &snapshot::cc::cc_shown(id, 0.0)),
    }
}
/// The corner's right inset: the labels end this far before the keys' groove, the field starts as far from the left.
pub const CORNER_INSET: f32 = 3.0;
/// A lane this tall or taller has room for the value field between its top and foot labels.
pub const CORNER_FIELD_MIN: f32 = 48.0;
/// Under this the middle label is left out (it would touch the top and foot ones).
const CORNER_MID_MIN: f32 = 40.0;
/// Does a lane `lane_h` px tall show the selected notes' value field in its corner?
pub fn corner_field(lane_h: f32) -> bool { lane_h >= CORNER_FIELD_MIN }

#[cfg(test)]
mod scale_tests {
    use super::*;
    #[test]
    fn each_lane_labels_its_top_middle_and_foot() {
        let words = |l: Shown| lane_scale(&l).map(|(_, s)| s);
        assert_eq!(words(Shown::Note(Lane::Velocity)), ["127", "64", "1"]);
        assert_eq!(words(Shown::Note(Lane::Chance)), ["100%", "50%", "0%"]);
        assert_eq!(words(Shown::Cc("pb".into())), ["+100", "0", "\u{2212}100"]);
        assert_eq!(words(Shown::Cc("1".into())), ["127", "64", "0"]);
        assert_eq!(lane_scale(&Shown::Note(Lane::Velocity)).map(|(v, _)| v), [1.0, 0.5, 0.0]);
    }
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
    fn sel_pitch(&self) -> Option<i64> {
        if self.sel.is_empty() { return None; }
        let mut on = self.notes.iter().filter(|n| self.sel.contains(&n.id)).map(|n| n.p);
        let p = on.next()?;
        on.all(|q| q == p).then_some(p)
    }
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
                for &(y, h) in &spans { block(window, ox, oy, x - 1.0 / d, y, 1.0 / d, h, kind.color()); } // a hairline, as the arrangement's (Leo 2026-12-04, "hairlines for pianoroll too?")
            }
            t += step;
        }
    };
    each(f.step, line::Grid::Beat, PPQ_BEAT);
    each(PPQ_BEAT, line::Grid::Beat, f.bar);
    each(group, line::Grid::Bar, 0.0);
}
const PPQ_BEAT: f64 = project::PPQ;

/// Velocity dots are left out when there would be more than one every this many px across the lane.
pub const DOT_GAP: f32 = 4.0;

/// Are the dots of notes starting at `xs` (roll px) too crowded to tell apart between `x0` and `x1`?
pub fn dots_crowded(xs: impl Iterator<Item = f32>, x0: f32, x1: f32) -> bool {
    let n = xs.filter(|x| *x >= x0 && *x <= x1).count();
    n as f32 * DOT_GAP > (x1 - x0).max(1.0)
}

/// The velocity curve's corners (roll px, in the notes' order) as drawn between `x0` and `x1`: one point just outside
/// each edge so the curve runs to it, and within `width` px only the first, highest, lowest and last, so the shape is
/// the same as through every note (the filled curve under 2 px is a band either way) but with at most 4 corners a column.
pub const CURVE_COL: f32 = 2.0;
pub fn curve_points(pts: impl Iterator<Item = (f32, f32)>, x0: f32, x1: f32, width: f32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    let mut before: Option<(f32, f32)> = None;
    // The column being gathered: its x, first, highest (smallest y), lowest, last.
    let mut col: Option<(f32, (f32, f32), (f32, f32), (f32, f32), (f32, f32))> = None;
    let flush = |out: &mut Vec<(f32, f32)>, c: (f32, (f32, f32), (f32, f32), (f32, f32), (f32, f32))| {
        let (_, first, hi, lo, last) = c;
        let mut put = |p: (f32, f32)| if out.last() != Some(&p) { out.push(p) };
        put(first);
        if hi.0 <= lo.0 { put(hi); put(lo); } else { put(lo); put(hi); }
        put(last);
    };
    for (x, y) in pts {
        if x < x0 { before = Some((x, y)); continue; }
        if let Some(b) = before.take() { out.push(b); }
        let p = (x, y);
        match &mut col {
            Some(c) if x - c.0 < width => {
                if y < c.2.1 { c.2 = p; }
                if y > c.3.1 { c.3 = p; }
                c.4 = p;
            }
            _ => {
                if let Some(c) = col.take() { flush(&mut out, c); }
                col = Some((x, p, p, p, p));
            }
        }
        if x > x1 { break; }
    }
    if let Some(c) = col.take() { flush(&mut out, c); }
    if out.is_empty() && let Some(b) = before { out.push(b); }
    out
}

/// One note's box with nothing else on it (too small for its name, not locked, not held): `(row y, x0, x1, ink)`.
type Plain = (f32, f32, f32, Hsla);

/// The notes. Boxes with nothing on them that overlap or meet on the same row are one box: in the same ink, or with
/// their strongest ink when one is thinner than `THIN` px (a note is never drawn under 2 px, so zoomed out they pile
/// up). A gap between notes always shows: a zoomed-out clip of 5,000 notes was 5,000 boxes,
/// each costing GPUI a place in its order tree. Notes with words, a lock frame or a held value draw one by one.
pub const THIN: f32 = 2.5;
fn notes(f: &Frame, window: &mut Window, cx: &mut App, ox: f32, oy: f32) {
    let g = &f.geom;
    let d = window.scale_factor().max(1.0);
    let hair = 1.0 / d;
    let snap = |x: f32| ((x + ox) * d).round() / d - ox;
    let mut rows: BTreeMap<i64, Vec<&Note>> = BTreeMap::new();
    for n in f.notes.iter() { rows.entry(n.p).or_default().push(n); }
    let mut plain: Vec<Plain> = Vec::new();
    let mut seams: Vec<(f32, f32, &Note, &Note)> = Vec::new();
    for (p, row) in &rows {
        let Some(y) = g.y(*p) else { continue };
        if y + g.row < RULER || y > g.grid_bottom() { continue; }
        // Each stretch of the row is the latest-starting note's over it: overlaps draw once, in one note's ink, and a
        // name has only its own note's part (Leo 2026-12-04, a C3 row of overlapping notes piled up).
        let spans: Vec<(f64, f64)> = row.iter().map(|n| (n.t, n.t + n.d)).collect();
        let parts = editor_core::roll::layout::row_owners(&spans);
        for (k, &(i, a, b)) in parts.iter().enumerate() {
            let n = row[i];
            let (x0, x1) = (g.x(a + g.shift), g.x(b + g.shift));
            // The later note's start where it meets the one before: a seam, as notes end to end.
            if k > 0 && (a - n.t).abs() < 1e-9 && let Some(&(j, _, pb)) = parts.get(k - 1) && j != i && (pb - a).abs() < 1e-9 {
                seams.push((snap(x0), y, row[j], n));
            }
            if x1 < g.kw() || x0 > g.w { continue; }
            let first = (a - n.t).abs() < 1e-9;
            let held = f.held.as_ref().is_some_and(|(id, _)| *id == n.id);
            if first && (n.lk || held || editor_core::roll::layout::note_name_size(g.row, x1 - x0, &[theme::T_MICRO, theme::T_NANO]).is_some()) {
                note(f, n, false, window, cx, ox, oy, Some((x0, x1)));
                continue;
            }
            let nx = snap(x0) + hair;
            let w = (snap(x1) - hair - nx).max(2.0);
            plain.push((y, nx, nx + w, note_ink(f, n)));
        }
    }
    for (y, a, b, ink) in merge_plain(plain) {
        window.paint_quad(fill(rb(ox, oy, a, y + 1.0, b - a, g.row - 2.0), ink));
    }
    // Where a note starts at the end of, or inside, the one before on its row: the two hairs between them take the
    // later note's ink, the first its own darker shade (Leo 2026-12-04, clip-splits option 2, "and for piano roll").
    for (x, y, a, b) in seams {
        if x < g.kw() || x > g.w { continue; }
        window.paint_quad(fill(rb(ox, oy, x - hair, y + 1.0, 2.0 * hair, g.row - 2.0), note_ink(f, b)));
        window.paint_quad(fill(rb(ox, oy, x - hair, y + 1.0, hair, g.row - 2.0), crate::kit::line::seam(note_ink(f, a))));
    }
}

/// Joins `plain` boxes as `notes` says (sorted by row, then x).
pub fn merge_plain(mut plain: Vec<Plain>) -> Vec<Plain> {
    plain.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
    let mut out: Vec<Plain> = Vec::with_capacity(plain.len());
    for p in plain {
        // Only boxes that overlap or meet: a gap between notes, however thin, stays on screen.
        if let Some(l) = out.last_mut() && l.0 == p.0 && p.1 <= l.2 + 0.01 {
            let thin = l.2 - l.1 < THIN || p.2 - p.1 < THIN;
            if thin || l.3 == p.3 {
                l.2 = l.2.max(p.2);
                if p.3.a > l.3.a { l.3 = p.3; }
                continue;
            }
        }
        out.push(p);
    }
    out
}

/// A note's ink: the track's color as strong as its velocity (never under 45 %), fainter with a chance under 100 %,
/// grey while deactivated; selected notes the track's color at full strength (the theme's `track-use` note step
/// toward white; Leo 2026-12-04: a fixed white came out black in Paper), the rest at 70 % while any are (pick 3).
fn note_ink(f: &Frame, n: &Note) -> Hsla { ink_of(f.color, n, f.sel.contains(&n.id), !f.sel.is_empty()) }

fn ink_of(color: u32, n: &Note, on: bool, any: bool) -> Hsla {
    let base = if n.off { theme::c(theme::FILL_4_SOLID) } else if on { picked_note(theme::c(color)) } else { theme::c(color) };
    let a = if n.off { 0.6 } else if on { 1.0 } else { note_alpha(n.v, n.c, any) };
    Hsla { a, ..base }
}

#[cfg(test)]
mod picked_note_tests {
    use super::*;

    /// Leo 2026-12-04, "active on note is black should be probably in note color active": a selected note is its
    /// track's color at full strength in every theme, never a fixed white that turns black in a light theme.
    #[test]
    fn a_selected_note_is_its_track_color_in_every_theme() {
        let n = Note { id: "n".into(), p: 60, t: 0.0, d: 480.0, v: 40, lk: false, c: None, r: None, off: false, op: None };
        for th in theme::THEMES {
            theme::set_theme(th.key);
            let col = project::PALETTE[6];
            let track = theme::c(col);
            let on = ink_of(col, &n, true, true);
            assert_eq!(on, Hsla { a: 1.0, ..track }, "{}: the selected note is the track color at full strength", th.key);
            let off = ink_of(col, &n, false, true);
            assert!(off.a < 1.0 && Hsla { a: 1.0, ..off } == Hsla { a: 1.0, ..track }, "{}: the rest stay the track color, fainter", th.key);
        }
        theme::set_theme("paper");
    }
}

/// A selected note's color: the track's own, `track-use` note of the way toward white.
pub(crate) fn picked_note(c: Hsla) -> Hsla {
    let t = theme::track_note();
    Hsla { l: c.l + (1.0 - c.l) * t, s: c.s * (1.0 - t), ..c }
}

/// A note, or its own part of its row (`part`, x from to) when later notes overlap it.
#[allow(clippy::too_many_arguments)]
fn note(f: &Frame, n: &Note, ghost: bool, window: &mut Window, cx: &mut App, ox: f32, oy: f32, part: Option<(f32, f32)>) {
    let g = &f.geom;
    let Some(y) = g.y(n.p) else { return };
    let (x0, x1) = part.unwrap_or((g.x(n.t + g.shift), g.x(n.t + n.d + g.shift)));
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
    window.paint_quad(fill(bounds, note_ink(f, n)));
    // Locked for agents: a 1 px frame, so it reads as held.
    if n.lk { toggle::boxed(window, rb(ox, oy, x0 + 1.0, y + 1.5, (x1 - x0 - 2.0).max(1.0), g.row - 3.0), crate::kit::line::clear(), Some(theme::c(if on { theme::LABEL } else { theme::FG }))); }
    // Its pitch on it where it fits with room round it, never as tall as the note.
    // A value being dragged in a lane shows on its note, so stacked chord notes say which is which (pick 5).
    let words = match &f.held { Some((id, v)) if *id == n.id => v.clone(), _ => note_name(n.p) };
    if let Some(sz) = editor_core::roll::layout::note_name_size(g.row, x1 - x0, &[theme::T_MICRO, theme::T_NANO]) {
        // Faint, as a clip's name on its clip (Leo 2026-12-04); a dragged value at full strength.
        let held = f.held.as_ref().is_some_and(|(id, _)| *id == n.id);
        let ink = name_ink(held);
        label(window, cx, ox, oy, &words, x0.max(g.kw()) + 3.0, y, g.row, sz, ink, TextAlign::Left);
    } else if f.held.as_ref().is_some_and(|(id, _)| *id == n.id) {
        // Too small for words inside: over it.
        label(window, cx, ox, oy, &words, x0.max(g.kw()), y - 14.0, 14.0, theme::T_MICRO, theme::c(theme::WHITE), TextAlign::Left);
    }
}

/// A note's name on it: as faint as a clip's name on its clip, a value being dragged at full strength.
fn name_ink(held: bool) -> Hsla { Hsla { a: if held { 1.0 } else { crate::app::draw::clip_name_a() }, ..theme::c(theme::LABEL) } }

#[cfg(test)]
mod name_ink_tests {
    /// Leo 2026-12-04, "maybe same faint text color as on clips": a note's name is the clip name's ink.
    #[test]
    fn a_note_name_is_as_faint_as_a_clip_name() {
        let n = super::name_ink(false);
        assert_eq!(n.a, crate::app::draw::clip_name_a());
        assert_eq!((n.h, n.s, n.l), { let l = crate::kit::theme::c(crate::kit::theme::LABEL); (l.h, l.s, l.l) });
        assert_eq!(super::name_ink(true).a, 1.0, "a dragged value reads at full strength");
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

#[cfg(test)]
mod dense_tests {
    use super::*;

    fn ink(a: f32) -> Hsla { Hsla { h: 0.1, s: 0.5, l: 0.5, a } }

    #[test]
    fn a_zoomed_out_row_of_thin_notes_is_one_box_with_its_strongest_ink() {
        // 200 notes drawn 2 px wide but 1.5 px apart (zoomed out) on one row, velocities varying.
        let plain: Vec<Plain> = (0..200).map(|i| { let x = i as f32 * 1.5; (10.0, x, x + 2.0, ink(0.45 + (i % 5) as f32 * 0.1)) }).collect();
        let out = merge_plain(plain);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].3.a, 0.85);
        assert!(out[0].2 > 300.0);
    }

    #[test]
    fn a_gap_between_thin_notes_stays() {
        let plain: Vec<Plain> = (0..4).map(|i| { let x = i as f32 * 3.0; (10.0, x, x + 2.0, ink(0.8)) }).collect();
        assert_eq!(merge_plain(plain).len(), 4);
    }

    #[test]
    fn wide_notes_end_to_end_keep_their_own_boxes() {
        let hair = 0.5;
        let plain: Vec<Plain> = (0..4).map(|i| { let x = i as f32 * 20.0; (10.0, x + hair, x + 20.0 - hair, ink(0.8)) }).collect();
        assert_eq!(merge_plain(plain).len(), 4);
    }

    #[test]
    fn notes_on_other_rows_never_join() {
        let plain: Vec<Plain> = vec![(10.0, 0.0, 2.0, ink(1.0)), (20.0, 0.0, 2.0, ink(1.0))];
        assert_eq!(merge_plain(plain).len(), 2);
    }

    #[test]
    fn dots_are_left_out_only_when_closer_than_the_gap() {
        assert!(!dots_crowded((0..100).map(|i| i as f32 * 5.0), 0.0, 500.0));
        assert!(dots_crowded((0..5000).map(|i| i as f32 * 0.4), 0.0, 2000.0));
        // Notes off screen don't count.
        assert!(!dots_crowded((0..5000).map(|i| 3000.0 + i as f32), 0.0, 2000.0));
    }

    #[test]
    fn the_curve_keeps_its_shape_with_a_few_corners_a_pixel() {
        // 5,000 notes over 1,000 px, values going up and down.
        let pts: Vec<(f32, f32)> = (0..5000).map(|i| (i as f32 * 0.2, if i % 2 == 0 { 10.0 } else { 50.0 })).collect();
        let out = curve_points(pts.iter().copied(), 0.0, 1000.0, CURVE_COL);
        assert!(out.len() <= 4 * 500, "{} corners", out.len());
        let (lo, hi) = out.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        assert_eq!((lo, hi), (10.0, 50.0), "the highest and lowest values stay");
    }

    #[test]
    fn the_curve_runs_to_one_point_past_each_edge_and_skips_the_rest() {
        let pts: Vec<(f32, f32)> = (0..100).map(|i| (i as f32 * 10.0 - 200.0, i as f32)).collect();
        let out = curve_points(pts.iter().copied(), 0.0, 300.0, CURVE_COL);
        assert_eq!(out.first().unwrap().0, -10.0);
        assert_eq!(out.last().unwrap().0, 310.0);
        assert_eq!(out.len(), 33);
    }
}
