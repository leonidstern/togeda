//! Paints the Session View from its layout (one canvas, like the timeline): heads, slots with their clips, scenes in
//! the Main column, the Stop row and the strips (touching, a hairline between them; the edges that size the mixer and
//! the columns are not painted). Colors and sizes come from the kit's tokens.
use super::layout::*;
use crate::kit::{knob, line, meter, theme, toggle};
use crate::mixer::values::*;
use gpui::{App, Bounds, ContentMask, Hsla, PathBuilder, Pixels, TextAlign, Window, fill, point, px, size};
use std::collections::{BTreeSet, HashMap};

/// What one column shows.
#[derive(Clone, Debug)]
pub struct ColView {
    pub id: String, pub name: String, pub label: String, pub color: u32, pub ret: bool, pub holds_clips: bool,
    pub mute: bool, pub safe: bool, pub off: bool, pub vca: bool, pub midi: bool,
    /// Record Enable's dot shows (an audio track with clips, not MIDI).
    pub can_arm: bool,
    pub volume: f64, pub pan: f64,
    /// Each return's send: dB and pre-fader.
    pub sends: Vec<(f64, bool)>,
    pub input: String, pub output: String,
    /// A MIDI track's instrument, shown where an audio track has its Input: the first plug-in's (unit key, name).
    pub instrument: Option<(String, String)>,
    pub selected: bool,
    /// The track is off its arrangement (a launched clip took it over): its arrangement button lights.
    pub off_arr: bool,
    /// A group track: Some(closed for me). Its chevron folds it.
    pub fold: Option<bool>,
}
/// What one slot's clip shows.
#[derive(Clone, Debug)]
pub struct ClipView {
    pub id: String, pub name: String,
    /// MIDI notes as (pitch, start 0..1, length 0..1) of the clip's loop.
    pub notes: Option<Vec<(i64, f32, f32)>>,
    /// An audio clip's waveform as (min, max) in -1..1, `WAVE_COLS` columns over what it plays.
    pub wave: Option<Vec<(f32, f32)>>,
}

/// Everything one frame paints: read from the doc and the mix in `render`, handed to the canvas.
pub struct Frame {
    pub cols: Vec<ColView>,
    pub scenes: Vec<String>,
    /// Clip per (column, scene).
    pub clips: std::rc::Rc<HashMap<(usize, usize), ClipView>>,
    /// Per column: what it plays now, and the loop position.
    pub play: HashMap<usize, super::launcher::TrackState>,
    pub returns: Vec<String>,
    pub main_volume: f64,
    pub peaks: HashMap<String, String>,
    pub meters: HashMap<String, crate::kit::meter::Levels>,
    pub solo: BTreeSet<String>,
    /// Cue (G1 of the cue options): the Solo/Cue switch on Cue, the cued tracks, the Cue volume and meter.
    pub cue_mode: bool,
    pub cue: BTreeSet<String>,
    pub cue_db: f64,
    pub cue_meter: f32,
    pub selected: BTreeSet<String>,
    pub focus: Option<(Option<usize>, usize)>,
    pub drop: Option<(usize, Option<usize>)>,
    pub overriding: bool,
    pub editable: bool,
    /// Record Enable's track, and Main's Mono and Bypass, for me.
    pub armed: Option<String>, pub mono: bool, pub bypass: bool,
    /// The sends box's first row (every strip's), scrolled with the wheel.
    pub sends_scroll: usize,
    /// Per column with a note meter: the velocities (0..1) of the notes sounding now.
    pub notes_on: HashMap<usize, Vec<f32>>,
    /// Per column with a note meter: its last note played (pitch, velocity).
    pub last_note: HashMap<usize, (i64, i64)>,
    /// Track Status (motion rec 17): whole bars left on a playing clip that ends, by column.
    pub bars_left: HashMap<usize, i64>,
    /// Controls automation drives now, "vol:<id>" / "pan:<id>" (motion rec 23).
    pub automated: BTreeSet<String>,
    /// Mix boxes an agent's run just set, washing (motion rec 25): key → (who, strength).
    pub washes: HashMap<String, (String, f32)>,
    /// For blinking: seconds since the view opened.
    pub t: f32,
}

/// What a column's strip shows (None: Main), in a song with `returns` returns, the sends box scrolled `scroll` rows.
pub fn spec(col: Option<&ColView>, returns: usize, compact: bool, scroll: usize) -> Spec {
    let io = col.is_some_and(|c| !c.ret && !c.vca);
    let notes = io && col.is_some_and(|c| c.midi && c.instrument.is_none());
    let out = col.is_some_and(|c| c.ret);
    Spec { compact, track: col.is_some(), io, out, sends: if io { returns } else { 0 }, returns, pan: col.is_some_and(|c| !c.vca), arm: col.is_some_and(|c| c.can_arm), scroll, notes }
}

/// The slots' ground: the Arrangement's track canvas (draw.rs grid_band), so empty slots read as the tracks' lanes (Leo
/// 2026-12-04, pin 89: "greyish as tracks so it would fit"); a step off the boxes' FILL_2_SOLID in every theme.
const SLOTS: theme::Col = theme::FILL_2_TWICE_SOLID;
/// A column's ground under its slots and Stop row: a selected track's is lit a step, as Arrangement lights a selected
/// track's lane (draw.rs, FILL_3_SOLID), so the track picked in one view reads as picked in the other (issue #904: the
/// head alone, a step lighter, didn't show it).
fn ground(selected: bool) -> theme::Col { if selected { theme::FILL_3_SOLID } else { SLOTS } }
/// Whether column `c` has a neighbour on its right in the same box (tracks with tracks, returns with returns).
/// The last return touches Main (Leo 2026-12-04, pin 85: "glue it").
fn joined(f: &Frame, c: usize) -> bool {
    match f.cols.get(c + 1) { Some(n) => n.ret == f.cols[c].ret, None => f.cols[c].ret }
}
/// A column's cell widened over the grid gap to its right neighbour but the divider's device pixel, so the divider sits
/// on the same pixel as the strips' below it (Leo 2026-12-04, pin 71: "make sure these lines aligned").
fn widened(window: &Window, f: &Frame, c: usize, r: R) -> R { if joined(f, c) { R { w: r.w + GAP - line::hair(window), ..r } } else { r } }
/// The divider at column `c`'s right edge, if a neighbour shares its box: the hairline before the next column's x.
fn divider(window: &mut Window, f: &Frame, c: usize, r: R, ox: f32, oy: f32) {
    if joined(f, c) { line::grid_v(window, r.x + r.w + GAP + ox, r.y + oy, r.h, line::Grid::Bar); }
}
/// The slots' lines as the Arrangement's lanes (Leo 2026-12-04, pin 89: "same style as arrangement? for colors/lines?"):
/// the row line between tracks (`line::h`, debossed, in the 1 pt gap under each slot) and the bar line's color down
/// between columns (`divider`), on the lanes' ground (`SLOTS`). The row lines run over the divider so a crossing is one
/// color (rows drawn after it, as draw.rs's row lines after the bar lines). `w` reaches the next column when joined.
fn slot_rows(window: &mut Window, x: f32, y0: f32, h: f32, w: f32) {
    let mut y = y0 + SLOT_H;
    while y + GAP <= y0 + h + 0.01 {
        // One dark hair, no light half: the light half read as a white line over the clip under it (pins 102-104).
        row_line(window, x, y, w);
        y += SLOT_H + GAP;
    }
}
/// A slot row's line: one dark hair in the row gap at `y`, no light half (pins 102-104: the light half read as a white
/// line over a clip under it).
fn row_line(window: &mut Window, x: f32, y: f32, w: f32) { let t = line::hair(window); line::grid_h(window, x, y + t, w, line::Grid::Bar); }
/// The Stop row's arrangement button (Live's): a small bar, lit while the track (Main's: any track) is off its arrangement.
fn arrangement_mark(window: &mut Window, r: R, lit: bool, ox: f32, oy: f32) {
    let b = R::new(r.x + r.w - ARR_W + (ARR_W - 8.0) / 2.0, r.y + r.h / 2.0 - 2.0, 8.0, 4.0);
    toggle::boxed(window, rb(b, ox, oy), theme::c(if lit { theme::WARNING } else { theme::FILL_4_SOLID }), None);
}

fn rb(r: R, ox: f32, oy: f32) -> Bounds<Pixels> { Bounds::new(point(px(r.x + ox), px(r.y + oy)), size(px(r.w), px(r.h))) }
use crate::kit::toggle::tri;
/// A name cut to fit `w`, ending in "…" (the truncation rules; the full name is in the head and the info line).
fn fit<'a>(window: &mut Window, s: &'a str, sz: f32, w: f32) -> std::borrow::Cow<'a, str> {
    if toggle::text_w(window, s, sz) <= w { return s.into(); }
    crate::kit::glyph::ellipsize(s, w.max(0.0), |t| toggle::text_w(window, t, sz)).into()
}
/// Full text where it fits: words onto at most `max` lines of width `w`, breaking between words; a single word
/// wider than a line breaks inside it. Text past the last line ends it in "…" (the truncation rules).
pub fn wrap(window: &mut Window, s: &str, sz: f32, w: f32, max: usize) -> Vec<String> {
    let mut lines = crate::kit::glyph::wrap(s, w, max, true, |t| toggle::text_w(window, t, sz));
    if let Some(last) = lines.last_mut() { *last = crate::kit::glyph::ellipsize(last, w.max(0.0), |t| toggle::text_w(window, t, sz)); }
    lines
}
/// Line height for text of size `sz`.
fn lh(sz: f32) -> f32 { sz + 3.0 }

fn label(window: &mut Window, cx: &mut App, s: &str, r: R, ox: f32, oy: f32, sz: f32, color: impl theme::Tok, align: TextAlign) {
    let x = match align { TextAlign::Center => r.x + r.w / 2.0, TextAlign::Right => r.x + r.w - 6.0, _ => r.x + 6.0 };
    // Two lines where the box is tall enough (heads, scenes); one line in value boxes.
    // (A column head is 26 px: two lines set tight.)
    let max = if r.h >= 2.0 * (sz + 1.0) { 2 } else { 1 };
    let lines = wrap(window, s, sz, r.w - 8.0, max);
    let step = if lines.len() > 1 && r.h < 2.0 * lh(sz) { sz + 1.0 } else { lh(sz) };
    // A strip's 14 pt box: one line set as the boxes' captions are (`menu_box`'s prefix), so a caption and its value
    // share a baseline.
    let top = if lines.len() == 1 && r.h <= 16.0 { r.y + (r.h - sz - 4.0) / 2.0 } else { r.y + (r.h - lines.len() as f32 * step) / 2.0 - 2.0 };
    for (i, line) in lines.iter().enumerate() {
        toggle::text(window, cx, line, x + ox, top + oy + i as f32 * step, sz, theme::c(color), align);
    }
}

pub fn paint(f: &Frame, l: &Layout, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
    crate::kit::hot::frame("session"); // the strips' painted boxes hover and hold (states audit 5a)
    window.paint_quad(fill(b, theme::c(theme::PAGE)));
    // The mixer's band is the lane grey too; its strips are panels.
    for it in &l.items {
        let clip = l.region(it.region).map(|g| rb(g, ox, oy));
        let draw = |window: &mut Window, cx: &mut App| paint_item(f, l, it, ox, oy, window, cx);
        match clip {
            Some(c) if !matches!(it.region, Region::MainHead | Region::MainMixer) => window.with_content_mask(Some(ContentMask { bounds: c }), |w| draw(w, cx)),
            _ => draw(window, cx),
        }
    }
}

fn paint_item(f: &Frame, l: &Layout, it: &Item, ox: f32, oy: f32, window: &mut Window, cx: &mut App) {
    let r = it.r;
    let bnd = rb(r, ox, oy);
    match &it.hit {
        Hit::Head(c) => {
            let col = &f.cols[*c];
            // A compact head (Leo 2026-12-02, S5c on the lab): the name over a thin line in the track's color, no fill;
            // a selected column's head is lit a step. Its controls are on the column's strip and right-click menu.
            if let Some(t) = head_fill(col.selected) { toggle::boxed(window, bnd, theme::c(t), None); }
            window.paint_quad(fill(rb(R::new(r.x, r.y + r.h - 2.0, r.w, 2.0), ox, oy), theme::c(col.color)));
            // A group's chevron (Live): right while closed, down while open; a click there folds it.
            let lead = match col.fold {
                Some(closed) => { fold_chevron(window, R::new(r.x, r.y, FOLD_W, r.h - 2.0), closed, ox, oy); FOLD_W - 4.0 }
                None => 0.0,
            };
            label(window, cx, &col.name, r.inset(lead, 0.0, 0.0, 2.0), ox, oy, theme::T_XS, theme::FG, TextAlign::Left);
        }
        // Heads like the tracks' (Leo 2026-12-04, pin 84 "track and return in style of track headings"): "+ Return" by the
        // returns, "+ Track" after the last track, the words over a thin grey line.
        Hit::AddReturn | Hit::AddTrack => {
            window.paint_quad(fill(rb(R::new(r.x, r.y + r.h - 2.0, r.w, 2.0), ox, oy), theme::c(theme::FILL_4_SOLID)));
            label(window, cx, if it.hit == Hit::AddReturn { "+ Return" } else { "+ Track" }, r.inset(0.0, 0.0, 0.0, 2.0), ox, oy, theme::T_XS, theme::FG_2, TextAlign::Left);
        }
        Hit::MainHead => {
            if f.overriding {
                toggle::boxed(window, bnd, theme::c(theme::FILL_3_SOLID), None);
                let d = R::new(r.x + 8.0, r.y + r.h / 2.0 - 4.0, 8.0, 8.0);
                window.paint_quad(gpui::quad(rb(d, ox, oy), gpui::Corners::all(theme::round(8.0)), theme::c(theme::WARNING), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
                // Main's column is slim (80): the words on two tight lines rather than cut.
                let lines = wrap(window, "Back to Arrangement", theme::T_MICRO, r.w - 22.0, 2);
                let top = r.y + (r.h - lines.len() as f32 * theme::T_MICRO) / 2.0 - 2.0;
                for (i, line) in lines.iter().enumerate() {
                    toggle::text(window, cx, line, r.x + ox + 20.0, top + oy + i as f32 * theme::T_MICRO, theme::T_MICRO, theme::c(theme::FG), TextAlign::Left);
                }
            } else {
                // The scenes column's head, like a track's (Leo 2026-12-02, SC6 on the lab): "Scenes" over a thin grey
                // line. Launch Quantize is in the toolbar, as the web's (it stays over Session View).
                window.paint_quad(fill(rb(R::new(r.x, r.y + r.h - 2.0, r.w, 2.0), ox, oy), theme::c(theme::FILL_4_SOLID)));
                label(window, cx, "Scenes", r.inset(0.0, 0.0, 0.0, 2.0), ox, oy, theme::T_XS, theme::FG, TextAlign::Left);
            }
        }
        Hit::Slot(c, scene) => { let w = widened(window, f, *c, r); paint_slot(f, *c, *scene, w, ox, oy, window, cx) }
        // A column's slots wrapped in one box, a hairline between slots, on down to the mixer (Leo 2026-12-04, pin 67:
        // "connected, wrapped"); every column has it, returns and the Scenes column too ("fill it like in tracks").
        // The box goes on through the Stop row (Leo 2026-12-04, pin 72: "wrap it"); square where it sits on the strips (pin 88).
        Hit::Stack(c) => {
            let w = c.map_or(r, |c| widened(window, f, c, r));
            // Square at the top too, so an empty top cell looks as a clip there does (Leo 2026-12-04, pin 95).
            window.paint_quad(fill(rb(w, ox, oy), theme::c(ground(c.is_some_and(|c| f.cols[c].selected)))));
            if let Some(c) = c { divider(window, f, *c, r, ox, oy); }
            let rw = if c.is_some_and(|c| joined(f, c)) { r.w + GAP } else { r.w };
            // Row lines only down the scenes' rows: the empty rows under them are plain (Leo 2026-12-04, pin 122: "empty
            // slots rows below scenes, apper with lines").
            slot_rows(window, r.x + ox, r.y + oy, (f.scenes.len() as f32 * (SLOT_H + GAP)).min(r.h), rw);
        }
        Hit::Blank(_) | Hit::Fill(_) | Hit::Rest => {}
        Hit::Scene(i) => {
            // A scene is a color bar like a clip (SC6): its play triangle and name at 10 px 45 %. Sections have no color
            // of their own yet, so each scene takes the track palette's next slot.
            let focused = f.focus == Some((None, *i));
            let color = theme::TRACK[project::KEPT[*i % project::KEPT.len()] as usize];
            window.paint_quad(fill(bnd, theme::c(color)));
            // Glued as clips one under another (Leo 2026-12-04, board pin 147: "glue this same as clips together"): the
            // color runs over the row gap, and the faint dark split sits on the gap's first pixel, as the row line does.
            if *i + 1 < f.scenes.len() {
                let hair = line::hair(window);
                window.paint_quad(fill(rb(R::new(r.x, r.y + r.h, r.w, GAP), ox, oy), theme::c(color)));
                window.paint_quad(fill(rb(R::new(r.x, r.y + r.h, r.w, hair), ox, oy), line::seam(theme::c(color))));
            }
            // Motion rec 20: the triangle lights green while the scene's clips play, and blinks while one waits.
            tri(window, r.x + ox + 5.0, r.y + oy + r.h / 2.0 - 3.0, 6.0, lit_ink(theme::c(theme::LABEL), scene_lit(f, *i, cx.reduce_motion())));
            let name = match f.scenes[*i].as_str() { "" => (i + 1).to_string(), n => n.to_string() };
            let name = fit(window, &name, theme::T_MICRO, r.w - 20.0);
            toggle::text(window, cx, &name, r.x + ox + 15.0, r.y + oy + (r.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, Hsla { a: 0.45, ..theme::c(theme::LABEL) }, TextAlign::Left);
            if focused { window.paint_quad(gpui::quad(bnd, gpui::Corners::all(px(theme::R1)), gpui::transparent_black(), gpui::Edges::all(px(theme::RING_W)), theme::c(theme::ACCENT), gpui::BorderStyle::Solid)); }
        }
        // Just a +, drawn as the empty slots' stop square is (Leo 2026-12-04, pin 123: "just + maybe like stop icon").
        Hit::AddScene => {
            let (cx0, cy0) = ((r.x + ox + r.w / 2.0).round(), (r.y + oy + r.h / 2.0).round());
            let c = theme::c(theme::FILL_4_SOLID);
            window.paint_quad(fill(rb(R::new(cx0 - 4.0, cy0 - 1.0, 8.0, 2.0), 0.0, 0.0), c));
            window.paint_quad(fill(rb(R::new(cx0 - 1.0, cy0 - 4.0, 2.0, 8.0), 0.0, 0.0), c));
        }
        // The Stop row: the slots box's last row under a hairline, its foot rounded (Leo 2026-12-04, pin 72: "wrap it,
        // without word and put timeline thing there"): the stop square, and at the right the arrangement button.
        // The room between the boxes: the same empty grid, no columns (Leo 2026-12-04, pin 84).
        // It reaches back over the grid gap after the last track, not a light gap
        // (Leo 2026-12-04, pin 115: "what is this gap"). Under the last scene it is plain, as the slots
        // (pin 122).
        Hit::Spare => {
            window.paint_quad(fill(rb(R::new(r.x - GAP, r.y, r.w + GAP, r.h), ox, oy), theme::c(SLOTS)));
            // A hairline down each edge: after the last track and before the first return (Leo 2026-12-04, pin 125:
            // "hairline pls and on return too"), the tracks' own hairline (board pins 142-144: "same hairline like in returns").
            line::grid_v(window, r.x + ox, r.y + oy, r.h, line::Grid::Beat);
            line::grid_v(window, r.x + r.w + ox, r.y + oy, r.h, line::Grid::Beat);
            // Its rows lined as the slots' beside it, down the scenes only (pin 124: "and this with line").
            slot_rows(window, r.x - GAP + ox, r.y + oy, (f.scenes.len() as f32 * (SLOT_H + GAP)).min(r.h), r.w + GAP);
        }
        // The Stop row and the mixer under the spare grid: the same ground to the strips' foot, rounded there as a box.
        Hit::SpareStop => {
            // Under the Stop row the panel's own grey shows, as under the strips (Leo 2026-12-04, pin 84: "in style of track").
            window.paint_quad(fill(rb(R::new(r.x - GAP, r.y, r.w + GAP, STOP_H), ox, oy), theme::c(SLOTS))); // the Stop row, as the tracks'
            row_line(window, r.x - GAP + ox, r.y + oy, r.w + GAP); // the row line over the Stop row, in its gap
            line::grid_v(window, r.x + ox, r.y + oy, STOP_H, line::Grid::Beat); // its edges' hairlines (pin 125)
            line::grid_v(window, r.x + r.w + ox, r.y + oy, STOP_H, line::Grid::Beat);
        }
        Hit::Stop(c) | Hit::StopRow(c) => {
            let w = widened(window, f, *c, r);
            window.paint_quad(fill(rb(w, ox, oy), theme::c(ground(f.cols[*c].selected)))); // square foot on the strips (pin 88)
            divider(window, f, *c, r, ox, oy);
            row_line(window, r.x + ox, r.y + oy, if joined(f, *c) { r.w + GAP } else { r.w });
            if let Hit::Stop(_) = it.hit {
                let row = R::new(r.x, r.y + GAP, r.w - ARR_W, SLOT_H);
                let on = f.play.get(c).is_some_and(|p| p.playing.is_some());
                let sq = R::new(row.x + row.w / 2.0 - 3.0, row.y + row.h / 2.0 - 3.0, 6.0, 6.0);
                toggle::boxed(window, rb(sq, ox, oy), theme::c(if on { theme::LEVEL } else { theme::FG_2 }), None);
                // Motion rec 17, Track Status (Live's): a looping clip's pie goes round once a pass; a clip that ends
                // counts its bars down. A click there opens the playing clip.
                if let Some(p) = f.play.get(c).filter(|p| p.playing.is_some()) {
                    let (px0, py0) = (row.x + ox + STATUS_X, row.y + oy + row.h / 2.0);
                    match f.bars_left.get(c) {
                        Some(n) if !p.looping => label(window, cx, &format!("\u{2212}{n}"), R::new(row.x + 2.0, row.y, sq.x - row.x - 4.0, row.h), ox, oy, theme::T_MICRO, theme::FG_2, TextAlign::Left),
                        _ => pie(window, px0, py0, PIE_R, p.phase as f32, theme::c(theme::FG_2)),
                    }
                }
                arrangement_mark(window, R::new(r.x, r.y + GAP, r.w, SLOT_H), f.cols[*c].off_arr, ox, oy);
            }
        }
        Hit::StopAll => {
            window.paint_quad(fill(bnd, theme::c(SLOTS)));
            row_line(window, r.x + ox, r.y + oy, r.w);
            let row = R::new(r.x, r.y + GAP, r.w - ARR_W, SLOT_H);
            toggle::boxed(window, rb(R::new(row.x + row.w / 2.0 - 3.0, row.y + row.h / 2.0 - 3.0, 6.0, 6.0), ox, oy), theme::c(theme::FG_2), None);
            arrangement_mark(window, R::new(r.x, r.y + GAP, r.w, SLOT_H), f.overriding, ox, oy);
        }
        // The mixer's top edge and the columns' edges drag; nothing is drawn (Leo 2026-12-04, "no need this line").
        Hit::Grip | Hit::Width(_) => {}
        // Each group's own panel (Leo 2026-12-04, "do them each own placeholders"): tracks, returns, Main with the scenes.
        // Solid, the strips' own grey, so each box reads apart from the page round it (Leo 2026-12-04, "i see it in one grey
        // placeholder"); its slots boxes are page-colored wells inside it.
        // Square, so it meets the browser and the toolbar with no corner of page (Leo 2026-12-04, pin 112: "make it not rounded").
        Hit::Panel => window.paint_quad(fill(bnd, theme::c(theme::FILL_2_SOLID))),
        Hit::Strip(c, compact) => paint_strip(f, l, *c, *compact, r, ox, oy, window, cx),
    }
}

fn paint_slot(f: &Frame, c: usize, scene: Option<usize>, r: R, ox: f32, oy: f32, window: &mut Window, cx: &mut App) {
    let col = &f.cols[c];
    let bnd = rb(r, ox, oy);
    let drop = f.drop == Some((c, scene));
    let clip = scene.and_then(|s| f.clips.get(&(c, s)));
    let focused = scene.is_some_and(|s| f.focus == Some((Some(c), s)));
    let selected = clip.is_some_and(|k| f.selected.contains(&k.id));
    let ring = (drop || selected || focused).then(|| theme::c(theme::ACCENT));
    let Some(k) = clip else {
        // An empty slot is the stack's own ground (its box and hairlines); only a focus or drop ring is drawn, and the
        // row's hover under the pointer (states audit 6b).
        let st = crate::kit::hot::state(window, (bnd.origin.x.into(), bnd.origin.y.into(), bnd.size.width.into(), bnd.size.height.into()));
        if let Some(t) = empty_slot_fill(st) { window.paint_quad(fill(bnd, theme::c(t))); }
        if let Some(ring) = ring { toggle::boxed(window, bnd, gpui::transparent_black(), Some(ring)); }
        if scene.is_some() {
            // The stop square of an empty slot (Live): stops what the track plays.
            toggle::boxed(window, rb(R::new(r.x + r.w / 2.0 - 3.0, r.y + r.h / 2.0 - 3.0, 6.0, 6.0), ox, oy), theme::c(theme::FILL_4_SOLID), None);
        }
        return;
    };
    // A clip is a bar in its track's color with its name small and quiet, as the timeline's clip names (Leo
    // 2026-12-02, S5c on the lab); the launch triangle lights green while it plays and blinks while it waits.
    window.paint_quad(fill(bnd, theme::c(col.color))); // square: the column's stack wraps the slots
    // Under an empty slot the color runs up to the row line, so no light pixel of the gap shows over the clip (Leo
    // 2026-12-04, pins 102 and 111: "pill should fit perfectly (without top line)").
    if scene.is_some_and(|s| s > 0 && !f.clips.contains_key(&(c, s - 1))) {
        let hair = line::hair(window);
        window.paint_quad(fill(rb(R::new(r.x, r.y - GAP + hair, r.w, GAP - hair), ox, oy), theme::c(col.color)));
    }
    let ink = theme::LABEL; // every track color takes the page's dark text (design/tokens.json)
    // Clips one under another read as separate clips, not one block (Leo 2026-12-04, pin 80: "can be hairline separators
    // here"): the color runs on over the row gap and a device-pixel line of the dark ink, faint, splits them on every color.
    // Two clips side by side meet without the column's light divider (Leo 2026-12-04, pin 86: "this white line here
    // looks bad"): the divider's pixel takes the clip's color and the same faint dark split.
    // Beside an empty slot the same (Leo 2026-12-04, board pin 134: "i see small gap here"): the light divider next to a
    // clip read as a gap.
    if joined(f, c) && scene.is_some() {
        let hair = line::hair(window);
        // Down over the row gap too when the split goes on below (a clip on either side there), so no light dot is left
        // where the splits cross (Leo 2026-12-04, board pins 136-139: "same pixel dot?").
        let on_below = scene.is_some_and(|s| f.clips.contains_key(&(c, s + 1)) || f.clips.contains_key(&(c + 1, s + 1)));
        let d = R::new(r.x + r.w, r.y, hair, r.h + if on_below { GAP } else { 0.0 });
        window.paint_quad(fill(rb(d, ox, oy), theme::c(col.color)));
        window.paint_quad(fill(rb(d, ox, oy), line::seam(theme::c(col.color))));
    }
    // An empty slot on the left: its divider's pixel takes the clip's color and the dark split too (pin 134).
    if c > 0 && joined(f, c - 1) && scene.is_some_and(|s| !f.clips.contains_key(&(c - 1, s))) {
        let hair = line::hair(window);
        let on_below = scene.is_some_and(|s| f.clips.contains_key(&(c - 1, s + 1)) || f.clips.contains_key(&(c, s + 1)));
        let d = R::new(r.x - hair, r.y, hair, r.h + if on_below { GAP } else { 0.0 });
        window.paint_quad(fill(rb(d, ox, oy), theme::c(col.color)));
        window.paint_quad(fill(rb(d, ox, oy), line::seam(theme::c(col.color))));
    }
    if scene.is_some_and(|s| f.clips.contains_key(&(c, s + 1))) {
        let hair = line::hair(window);
        window.paint_quad(fill(rb(R::new(r.x, r.y + r.h, r.w, GAP), ox, oy), theme::c(col.color)));
        // The split on the gap's first pixel, the row line's beside an empty slot, so the two meet in one line (Leo
        // 2026-12-04, board pin 146: "make lines seamless with neighboring with empty or with other clips").
        window.paint_quad(fill(rb(R::new(r.x, r.y + r.h, r.w, hair), ox, oy), line::seam(theme::c(col.color))));
    }
    let ts = f.play.get(&c).cloned().unwrap_or_default();
    let mine = ts.playing.as_deref() == Some(k.id.as_str());
    let waiting = ts.pending.as_deref() == Some(k.id.as_str());
    // One blink for every waiting clip, from one clock, at base (motion rec 1); half lit with Reduce Motion (rec 2).
    let blink = theme::blink(cx.reduce_motion());
    let lit = if mine { if ts.stopping || ts.pending.as_ref().is_some_and(|p| p != &k.id) { blink } else { 1.0 } } else if waiting { blink } else { 0.0 };
    // Motion rec 16: the playing clip's body lifts toward the page up to the playhead, inside the clip's own box (its
    // seams and the row's hairlines stay as they are, Leo 2026-12-05 pin: "edges ... same rules as for clips").
    if mine {
        window.paint_quad(fill(rb(R::new(r.x, r.y, r.w * ts.phase as f32, r.h), ox, oy), Hsla { a: theme::O_LIFT, ..theme::c(theme::PAGE) }));
        // Motion rec 19: where it gives way (the waiting clip starts, or it stops), a line of the ink across it.
        if let Some(e) = ts.ends_at.filter(|_| ts.pending.is_some() || ts.stopping) {
            // Drawn as a clip's join: a device pixel of its own color 30 % darker (kit::line::seam, Leo's pin on 19).
            let hair = line::hair(window);
            let x = (r.x + r.w * e as f32).min(r.x + r.w - hair);
            window.paint_quad(fill(rb(R::new(x, r.y, hair, r.h), ox, oy), line::seam(theme::c(col.color))));
        }
    }
    tri(window, r.x + ox + 5.0, r.y + oy + r.h / 2.0 - 3.0, 6.0, lit_ink(theme::c(ink), lit));
    let name = fit(window, &k.name, theme::T_MICRO, r.w - 20.0);
    toggle::text(window, cx, &name, r.x + ox + 15.0, r.y + oy + (r.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, Hsla { a: 0.45, ..theme::c(ink) }, TextAlign::Left);
    if mine {
        window.paint_quad(fill(rb(R::new(r.x, r.y + r.h - 2.0, r.w * ts.phase as f32, 2.0), ox, oy), theme::c(theme::WHITE)));
    }
    if let Some(ring) = ring {
        window.paint_quad(gpui::quad(bnd, gpui::Corners::all(px(theme::R2)), gpui::transparent_black(), gpui::Edges::all(px(theme::RING_W)), ring, gpui::BorderStyle::Solid));
    }
}

/// Track Status's pie: its center a little in from the Stop row's left, its radius.
pub(crate) const STATUS_X: f32 = 9.0;
const PIE_R: f32 = 4.5;

/// A pie `frac` of the way round from twelve o'clock, filled, in a ring.
fn pie(window: &mut Window, x: f32, y: f32, r: f32, frac: f32, color: Hsla) {
    let at = |a: f32, rr: f32| point(px(x + rr * a.sin()), px(y - rr * a.cos()));
    let mut ring = PathBuilder::stroke(px(theme::LINE_W));
    ring.move_to(at(0.0, r));
    for i in 1..=32 { ring.line_to(at(i as f32 / 32.0 * std::f32::consts::TAU, r)); }
    if let Ok(p) = ring.build() { window.paint_path(p, color); }
    let n = (frac.clamp(0.0, 1.0) * 32.0).ceil() as i32;
    if n == 0 { return; }
    let mut wedge = PathBuilder::fill();
    wedge.move_to(point(px(x), px(y)));
    for i in 0..=n { wedge.line_to(at((i as f32 / 32.0).min(frac) * std::f32::consts::TAU, r)); }
    wedge.close();
    if let Ok(p) = wedge.build() { window.paint_path(p, color); }
}

/// A scene's launch light (motion rec 20): blinking while any of its clips waits to start, lit while every clip in its
/// row plays, else dark.
pub(crate) fn scene_lit(f: &Frame, scene: usize, still: bool) -> f32 {
    let row = || f.clips.iter().filter(move |((_, s), _)| *s == scene).map(|((c, _), k)| (*c, k.id.as_str()));
    let st = |c: usize| f.play.get(&c);
    if row().any(|(c, id)| st(c).and_then(|t| t.pending.as_deref()) == Some(id)) { return theme::blink(still); }
    let playing = row().next().is_some() && row().all(|(c, id)| st(c).and_then(|t| t.playing.as_deref()) == Some(id));
    if playing { 1.0 } else { 0.0 }
}

/// Lighter panels P-c (Leo 2026-12-03): the S button's grey with no frame, as the track header's 0.0 and C (H6).
fn value_box(window: &mut Window, cx: &mut App, b: R, ox: f32, oy: f32, text: &str, prefix: Option<&str>, color: impl theme::Tok + Copy) {
    toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None);
    toggle::hot(window, rb(b, ox, oy));
    if let Some(p) = prefix { toggle::text(window, cx, p, b.x + ox + 5.0, b.y + oy + (b.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left); }
    // The value centers in what the prefix leaves, so a short box never draws it over the letter.
    let lead = prefix.map_or(0.0, |p| toggle::text_w(window, p, theme::T_MICRO) + 7.0);
    let vb = R { x: b.x + lead, w: (b.w - lead).max(1.0), ..b };
    // A value that fits with 2 pt each side draws whole ("−16.2" in a slim strip's 36 pt box), never cut at a wrap.
    if toggle::text_w(window, text, theme::T_MICRO) <= vb.w - 4.0 {
        toggle::text(window, cx, text, vb.x + vb.w / 2.0 + ox, b.y + oy + (b.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(color), TextAlign::Center);
        return;
    }
    label(window, cx, text, vb, ox, oy, theme::T_MICRO, color, TextAlign::Center);
}

/// In and Out: a menu button as the web kit's Select (the prefix, the pick, a chevron at the right); fainter when quiet.
fn menu_box(window: &mut Window, cx: &mut App, b: R, ox: f32, oy: f32, text: &str, prefix: &str, quiet: bool) {
    toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None);
    toggle::hot(window, rb(b, ox, oy));
    // As the toolbar's small selects (Leo 2026-12-04, pin 59): a 16 pt box, 10 pt words (8 read too small in Togeda Edge: Leo 2026-12-04, "keep fixes but adapt"), the caption in FG_2.
    toggle::text(window, cx, prefix, b.x + ox + 4.0, b.y + oy + (b.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left);
    // A slim strip's box (COL 80) keeps its words: 3 after the caption (label insets 6), the chevron in the last 10 px.
    let slim = b.w < 100.0;
    let lead = toggle::text_w(window, prefix, theme::T_MICRO) + if slim { 2.0 } else { 9.0 };
    let vb = R { x: b.x + lead, w: (b.w - lead - if slim { 10.0 } else { 14.0 }).max(1.0), ..b };
    label(window, cx, text, vb, ox, oy, theme::T_MICRO, if quiet { theme::FG_3 } else { theme::FG }, TextAlign::Left);
    // The chevron: two 1 px lines, 5 x 2.5, in the last 9 px.
    let (cx0, cy0) = (b.x + b.w - if slim { 9.0 } else { 10.5 } + ox, b.y + b.h / 2.0 - 1.0 + oy);
    let mut pb = PathBuilder::stroke(px(theme::LINE_W));
    pb.move_to(point(px(cx0), px(cy0)));
    pb.line_to(point(px(cx0 + 2.5), px(cy0 + 2.5)));
    pb.line_to(point(px(cx0 + 5.0), px(cy0)));
    if let Ok(p) = pb.build() { window.paint_path(p, theme::c(theme::FG_2)); }
}

/// A column head's fill: none at rest, a selected track's head the step over the head band's panel grey (FILL_2_SOLID)
/// that Arrangement's selected header takes (states audit 6a, Leo 2026-12-05: it was FILL_2_SOLID, the band's own grey,
/// so a selected track's head looked like the others).
pub fn head_fill(selected: bool) -> Option<theme::Col> { selected.then_some(theme::FILL_2_TWICE_SOLID) }

/// An empty slot's fill in state `s`: the list rows' ROW_HOVER under the pointer (states audit 6b, Leo 2026-12-05: it
/// showed nothing), none else.
pub fn empty_slot_fill(s: crate::kit::states::State) -> Option<theme::Col> { (s == crate::kit::states::State::Hover).then_some(theme::ROW_HOVER) }

/// A strip knob's state (states audit 5a): disabled while the set can't be edited, else hover under the pointer and
/// pressed while its drag is held.
fn knob_state(window: &Window, f: &Frame, b: R, ox: f32, oy: f32) -> crate::kit::states::State {
    if !f.editable { return crate::kit::states::State::Disabled; }
    crate::kit::hot::state(window, (b.x + ox, b.y + oy, b.w, b.h))
}

/// The part of a group's column head its chevron takes (a click there folds the group).
pub const FOLD_W: f32 = 16.0;
/// A 1 px chevron, 4 x 7 pointing right (closed) or 7 x 4 pointing down (open), centered in `b`.
fn fold_chevron(window: &mut Window, b: R, closed: bool, ox: f32, oy: f32) {
    let (mx, my) = (b.x + b.w / 2.0 + ox, b.y + b.h / 2.0 + oy);
    let mut pb = PathBuilder::stroke(px(theme::LINE_W));
    if closed {
        pb.move_to(point(px(mx - 1.5), px(my - 3.5)));
        pb.line_to(point(px(mx + 2.0), px(my)));
        pb.line_to(point(px(mx - 1.5), px(my + 3.5)));
    } else {
        pb.move_to(point(px(mx - 3.5), px(my - 1.5)));
        pb.line_to(point(px(mx), px(my + 2.0)));
        pb.line_to(point(px(mx + 3.5), px(my - 1.5)));
    }
    if let Ok(p) = pb.build() { window.paint_path(p, theme::c(theme::FG_2)); }
}

/// The fader's dB scale: fewer marks, a step smaller than the strip's words (Leo 2026-12-04, "too big").
const MARKS: [f64; 6] = [6.0, 0.0, -12.0, -24.0, -36.0, -60.0];

fn paint_strip(f: &Frame, _l: &Layout, c: Option<usize>, compact: bool, r: R, ox: f32, oy: f32, window: &mut Window, cx: &mut App) {
    let col = c.map(|c| &f.cols[c]);
    let id = col.map_or(crate::mixer::MAIN_ID, |c| c.id.as_str());
    let mut panel = theme::c(theme::FILL_2_SOLID);
    if col.is_some_and(|c| c.off) { panel.a = 0.4; }
    // The strips touch (Leo 2026-12-04, "make them all connected"): square panels; a hairline only between two strips of
    // one box, on the pixel of the slots box's divider above (pin 71), none at a box's outer edge (pin 73).
    window.paint_quad(fill(rb(r, ox, oy), panel));
    let inside = match c { Some(c) => c > 0 && f.cols[c - 1].ret == f.cols[c].ret, None => f.cols.last().is_some_and(|k| k.ret) };
    if inside { line::grid_v(window, r.x + ox, r.y + oy, r.h, line::Grid::Beat); }
    let vol = col.map_or(f.main_volume, |c| c.volume);
    let (auto_vol, auto_pan) = (f.automated.contains(&format!("vol:{id}")), f.automated.contains(&format!("pan:{id}")));
    let meter = f.meters.get(id).copied().unwrap_or_default();
    let sp = spec(col, f.returns.len(), compact, f.sends_scroll);
    for (b, part) in strip_parts(r, &sp) {
        match part {
            // Record Enable: a hollow ring at rest, white on red while armed.
            Part::Arm => {
                let on = f.armed.as_deref() == Some(id);
                toggle::boxed(window, rb(b, ox, oy), theme::c(if on { theme::DANGER } else { theme::FILL_3_SOLID }), None);
                if f.editable { toggle::hot(window, rb(b, ox, oy)); }
                let d = 6.0;
                let dot = R::new(b.x + (b.w - d) / 2.0, b.y + (b.h - d) / 2.0, d, d);
                let (bg, widths, border) = if on {
                    (theme::c(theme::FG), gpui::Edges::default(), gpui::transparent_black())
                } else {
                    (gpui::transparent_black(), gpui::Edges::all(px(theme::LINE_W)), theme::c(theme::FG_3))
                };
                window.paint_quad(gpui::quad(rb(dot, ox, oy), gpui::Corners::all(theme::round(d)), bg, widths, border, gpui::BorderStyle::Solid));
            }
            Part::Mono | Part::Bypass => {
                let (on, txt) = if part == Part::Mono { (f.mono, "Mono") } else { (f.bypass, "Bypass") };
                toggle::boxed(window, rb(b, ox, oy), theme::c(if on { theme::ACCENT } else { theme::FILL_3_SOLID }), None);
                toggle::hot(window, rb(b, ox, oy));
                label(window, cx, txt, b, ox, oy, theme::T_MICRO, if on { theme::ON_ACCENT } else { theme::FG }, TextAlign::Center); // 10 pt regular, as the strips' words (Leo 2026-12-04, "smaller fonts")
            }
            // A MIDI track has no Input (its notes come from controllers through the app): its instrument is there instead
            // (Leo 2026-12-04, rec D1, one strip for MIDI tracks), or "+ instrument" while it has none.
            Part::Input if col.is_some_and(|c| c.midi) => match &col.unwrap().instrument {
                Some((_, name)) => {
                    toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None);
                    label(window, cx, name, b, ox, oy, theme::T_MICRO, theme::FG, TextAlign::Left); // as in/out's words
                }
                // A pill as in/out: no instrument yet (the track plays nothing until one is added).
                None => {
                    toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None);
                    label(window, cx, "+ Instrument", b, ox, oy, theme::T_MICRO, theme::FG_2, TextAlign::Left);
                }
            },
            Part::Input => menu_box(window, cx, b, ox, oy, &col.unwrap().input, "In", false),
            Part::Output => {
                let out = &col.unwrap().output;
                menu_box(window, cx, b, ox, oy, out, "Out", out == "Main");
            }
            Part::Send(i) => {
                let (db, _) = col.unwrap().sends[i];
                if compact {
                    let t = if db <= -60.0 { "−∞".to_string() } else { fmt_vol(db) };
                    value_box(window, cx, b, ox, oy, &t, Some(&return_letter(i)), theme::FG);
                } else {
                    knob::paint_in(window, rb(b, ox, oy), send_to_knob(db) as f32, 0.0, knob_state(window, f, b, ox, oy), theme::c(theme::ACCENT));
                }
            }
            Part::SendPre(i) => {
                let (_, pre) = col.unwrap().sends[i];
                if pre { toggle::boxed(window, rb(b, ox, oy), theme::c(theme::ACCENT), None); }
                toggle::text(window, cx, &return_letter(i), b.x + ox + b.w / 2.0, b.y + oy, theme::T_MICRO, theme::c(if pre { theme::WHITE } else { theme::FG_2 }), TextAlign::Center);
            }
            // The sends box's hint that more rows sit above or below (wheel scrolls them, Live's sends box).
            Part::Sends => {
                let max = sends_max_scroll(r.h, f.returns.len());
                let at = f.sends_scroll.min(max);
                let cx0 = b.x + ox + b.w / 2.0;
                let tri = |window: &mut Window, y: f32, down: bool| {
                    let hair = line::hair(window);
                    for i in 0..3 {
                        let w = 6.0 - 2.0 * i as f32;
                        let yy = if down { y + i as f32 } else { y - i as f32 };
                        window.paint_quad(fill(Bounds { origin: point(px(cx0 - w / 2.0), px(yy)), size: size(px(w), px(hair)) }, theme::c(theme::FG_2)));
                    }
                };
                if at < max { tri(window, b.y + oy + b.h - 4.0, true); }
                if at > 0 { tri(window, b.y + oy + 3.0, false); }
            }
            Part::Peak => {
                let t = f.peaks.get(id).cloned().unwrap_or_else(|| "−∞".into());
                let red = t.starts_with('+');
                toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None); // P-c: fill-3, was the page's dark
                label(window, cx, &t, b, ox, oy, theme::T_MICRO, if red { theme::DANGER } else { theme::FG }, TextAlign::Center);
            }
            Part::Volume => {
                let t = fmt_vol(vol);
                let ink = if auto_vol { theme::ACCENT } else if t == DEFAULT_VOL_TEXT { theme::FG_3 } else { theme::FG };
                value_box(window, cx, b, ox, oy, &t, None, ink);
                if let Some((by, a)) = f.washes.get(&format!("vol:{id}")) { crate::app::draw::wash(window, rb(b, ox, oy), by, *a, theme::R1); }
            }
            Part::Pan => {
                let p = col.unwrap().pan;
                let t = fmt_pan(p);
                let quiet = t == DEFAULT_PAN_TEXT;
                if compact {
                    let ink = if auto_pan { theme::ACCENT } else if quiet { theme::FG_3 } else { theme::FG };
                    value_box(window, cx, b, ox, oy, &t, None, ink);
                } else {
                    knob::paint_in(window, rb(b, ox, oy), ((p + 1.0) / 2.0) as f32, 0.5, knob_state(window, f, b, ox, oy), theme::c(theme::ACCENT));
                    let ink = if auto_pan { theme::ACCENT } else if quiet { theme::FG_3 } else { theme::FG_2 };
                    label(window, cx, &t, R::new(b.x - 8.0, b.y + b.h, b.w + 16.0, 10.0), ox, oy, theme::T_MICRO, ink, TextAlign::Center);
                }
                if let Some((by, a)) = f.washes.get(&format!("pan:{id}")) { crate::app::draw::wash(window, rb(b, ox, oy), by, *a, theme::R1); }
            }
            // The kit's activator and S at the strip's size: 10 pt regular words, the number not bold (Live's mixer).
            Part::Activator => {
                let on = !col.unwrap().mute;
                let mut bg = theme::c(if on { theme::FILL_3_SOLID } else { theme::FILL_2_TWICE_SOLID });
                if !f.editable { bg.a = 0.6; }
                toggle::boxed(window, rb(b, ox, oy), bg, None);
                if f.editable { toggle::hot(window, rb(b, ox, oy)); }
                label(window, cx, &col.unwrap().label, b, ox, oy, theme::T_MICRO, if on { theme::FG } else { theme::FG_3 }, TextAlign::Center);
            }
            Part::Solo if f.cue_mode => toggle::cue(window, cx, rb(b, ox, oy), f.cue.contains(id)),
            Part::Solo => {
                let (on, safe) = (f.solo.contains(id), col.unwrap().safe);
                toggle::boxed(window, rb(b, ox, oy), theme::c(if on { theme::ACCENT } else { theme::FILL_3_SOLID }), None);
                if f.editable { toggle::hot(window, rb(b, ox, oy)); }
                if safe {
                    // Solo Safe: a lock beside the S (#919).
                    toggle::solo_face(window, cx, (b.x + ox, b.y + oy, b.w, b.h), theme::T_MICRO, theme::c(if on { theme::ON_ACCENT } else { theme::FG }), true);
                } else {
                    label(window, cx, "S", b, ox, oy, theme::T_MICRO, if on { theme::ON_ACCENT } else { theme::FG }, TextAlign::Center);
                }
            }
            // Main's name: whole, centered on its box (in a slim strip the box is narrower than label's insets allow).
            Part::Name if !compact => toggle::text(window, cx, "Main", b.x + ox + b.w / 2.0, b.y + oy + (b.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG), TextAlign::Center),
            Part::Name => label(window, cx, "Main", b, ox, oy, theme::T_MICRO, theme::FG, TextAlign::Left),
            // Live's MIDI meter: the loudest note fills the well, every sounding note a tick at its velocity.
            Part::Notes => {
                let t = if compact { b } else { fader_track(b) };
                let mw = if compact { b.w } else if t.w < 20.0 { 8.0 } else { 10.0 };
                let m = R::new(t.x + t.w - mw, t.y, mw, t.h);
                window.paint_quad(fill(rb(m, ox, oy), theme::c(theme::SUNK)));
                let inner = m.inset(2.0, 2.0, 2.0, 2.0);
                let vs = c.and_then(|c| f.notes_on.get(&c)).cloned().unwrap_or_default();
                // In the track's color, apart from the level meter's green (Leo 2026-12-04, pin 101).
                let ink = col.map_or(theme::c(theme::ACCENT), |k| theme::c(k.color));
                if let Some(top) = vs.iter().cloned().reduce(f32::max) {
                    let h = inner.h * top.clamp(0.0, 1.0);
                    window.paint_quad(fill(rb(R { y: inner.y + inner.h - h, h, ..inner }, ox, oy), Hsla { a: 0.5, ..ink }));
                    let hair = line::hair(window);
                    for v in vs {
                        let y = inner.y + inner.h * (1.0 - v.clamp(0.0, 1.0));
                        window.paint_quad(fill(rb(R::new(inner.x, y, inner.w, hair), ox, oy), ink));
                    }
                }
                // Velocity marks, as the roll's velocity lane (not the level meter's dB).
                if !compact {
                    let slim = t.w < 20.0;
                    let mx = t.x + t.w + if slim { 2.0 } else { 6.0 };
                    let (tick, gap) = if slim { (3.0, 4.0) } else { (4.0, 6.0) };
                    if mx + gap + toggle::text_w(window, "127", theme::T_MICRO) <= b.x + b.w + 2.0 {
                        for v in [127.0_f32, 64.0, 1.0] {
                            let my = inner.y + inner.h * (1.0 - v / 127.0);
                            window.paint_quad(fill(rb(R::new(mx, my - 0.5, tick, 1.0), ox, oy), theme::c(theme::FILL_4_SOLID))); // centred on `my`, as the thumb's line (board pin 135: "is it aligned on 0 now?")
                            toggle::text(window, cx, &format!("{}", v as i64), mx + gap + ox, my + oy - (theme::T_MICRO + 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left);
                        }
                    }
                }
            }
            Part::Channel => menu_box(window, cx, b, ox, oy, "1", "Ch", false),
            // The last note played, name over velocity, in the peak's and volume's boxes ("–" before any).
            Part::LastNote => {
                let last = c.and_then(|c| f.last_note.get(&c)).copied();
                let (name, vel) = last.map_or(("–".to_string(), "–".to_string()), |(p, v)| (editor_core::roll::layout::note_name(p), v.to_string()));
                if compact || b.h < 2.0 * ROW {
                    value_box(window, cx, b, ox, oy, &format!("{name} {vel}"), None, theme::FG_2);
                } else {
                    value_box(window, cx, R { h: ROW, ..b }, ox, oy, &name, None, theme::FG_2);
                    value_box(window, cx, R { y: b.y + b.h - ROW, h: ROW, ..b }, ox, oy, &vel, None, theme::FG_2);
                }
            }
            Part::CueSwitch => toggle::solo_cue_switch(window, cx, rb(b, ox, oy), f.cue_mode),
            Part::CueVol => {
                if compact { value_box(window, cx, b, ox, oy, &fmt_vol(f.cue_db), Some("Cue"), theme::FG); } else {
                    knob::paint_in(window, rb(b, ox, oy), db_to_pos(f.cue_db) as f32, 0.0, crate::kit::hot::state(window, (b.x + ox, b.y + oy, b.w, b.h)), theme::c(theme::ACCENT));
                    // The Cue meter beside it, and the value under it as a track's pan says its own.
                    let m = R::new(b.x + b.w + 5.0, b.y, 4.0, b.h);
                    window.paint_quad(fill(rb(m, ox, oy), theme::c(theme::SUNK)));
                    meter::paint(window, rb(m, ox, oy), (f.cue_meter, f.cue_meter));
                    label(window, cx, &fmt_vol(f.cue_db), R::new(b.x - 14.0, b.y + b.h, b.w + 28.0, 12.0), ox, oy, theme::T_MICRO, theme::FG_2, TextAlign::Center);
                }
            }
            Part::Fader => {
                if compact {
                    meter::paint(window, rb(b, ox, oy), meter);
                    continue;
                }
                let t = fader_track(b);
                // The meter at the track's right, in its well, then the thumb over it; dB marks to the right.
                let mw = if t.w < 20.0 { 8.0 } else { 10.0 };
                let m = R::new(t.x + t.w - mw, t.y, mw, t.h);
                window.paint_quad(fill(rb(m, ox, oy), theme::c(theme::SUNK)));
                meter::paint(window, rb(m.inset(2.0, 2.0, 2.0, 2.0), ox, oy), meter);
                let y = t.y + t.h * (1.0 - db_to_pos(vol) as f32);
                // 5a: the thumb hovers with the pointer over the fader and stays pressed while its drag is held.
                let s = if f.editable { crate::kit::hot::state(window, (b.x + ox, b.y + oy, b.w, b.h)) } else { crate::kit::states::State::Rest };
                crate::kit::fader::thumb_in(window, t.x + ox, y + oy, t.w, s, auto_vol);
                let slim = t.w < 20.0;
                // Slim (COL 80): the marks 1 pt off the track, words 3 pt on, so "60" fits beside a 36 pt level box.
                let mx = t.x + t.w + if slim { 1.0 } else { 6.0 };
                let (tick, gap) = if slim { (3.0, 3.0) } else { (4.0, 6.0) };
                // The dB marks only where the column leaves room for them (a column dragged narrow drops them).
                if mx + gap + toggle::text_w(window, "60", theme::T_MICRO) > b.x + b.w + 2.0 { continue; }
                for db in MARKS {
                    let my = t.y + t.h * (1.0 - db_to_pos(db) as f32);
                    window.paint_quad(fill(rb(R::new(mx, my - 0.5, tick, 1.0), ox, oy), theme::c(theme::FILL_4_SOLID))); // centred on `my`, as the thumb's line (board pin 135: "is it aligned on 0 now?")
                    toggle::text(window, cx, &format!("{}", db.abs() as i64), mx + gap + ox, my + oy - (theme::T_MICRO + 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left);
                }
            }
        }
    }
    // Motion rec 22: a strip a solo silences fades back to the quiet step (Leo 2026-12-05 pin: "maybe less dim").
    if silenced(f, col) { window.paint_quad(fill(rb(r, ox, oy), Hsla { a: theme::O_HUSH, ..panel })); }
}

/// A track another's solo silences (motion rec 22): someone is soloed, not this track, not solo-safe; not a return or
/// Main, and not while S is Cue (cue doesn't silence).
pub(crate) fn silenced(f: &Frame, col: Option<&ColView>) -> bool {
    let Some(c) = col else { return false };
    !f.cue_mode && !f.solo.is_empty() && !f.solo.contains(&c.id) && !c.safe && !c.ret
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 6a: a selected track's head stands off the head band's panel grey, as Arrangement's selected header does.
    #[test]
    fn a_selected_head_differs_from_the_band() {
        theme::set_theme("paper");
        assert_eq!(head_fill(false), None);
        let sel = theme::c(head_fill(true).unwrap());
        assert_ne!(sel, theme::c(theme::FILL_2_SOLID), "the head band is FILL_2_SOLID: a selected head must differ");
    }

    /// 6b: an empty slot shows the row hover under the pointer, nothing at rest.
    #[test]
    fn an_empty_slot_hovers() {
        use crate::kit::states::State;
        assert_eq!(empty_slot_fill(State::Rest), None);
        assert_eq!(empty_slot_fill(State::Hover), Some(theme::ROW_HOVER));
    }
}

/// A launch triangle's ink at `lit` (0 its rest ink, 1 the level green, between: the green over the ink).
pub(crate) fn lit_ink(rest: gpui::Hsla, lit: f32) -> gpui::Hsla {
    if lit >= 1.0 { theme::c(theme::LEVEL) } else if lit <= 0.0 { rest } else { rest.blend(Hsla { a: lit, ..theme::c(theme::LEVEL) }) }
}
