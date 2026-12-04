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
    pub clips: HashMap<(usize, usize), ClipView>,
    /// Per column: what it plays now, and the loop position.
    pub play: HashMap<usize, super::launcher::TrackState>,
    pub returns: Vec<String>,
    pub main_volume: f64,
    pub peaks: HashMap<String, String>,
    pub meters: HashMap<String, (f32, f32)>,
    pub solo: BTreeSet<String>,
    pub selected: BTreeSet<String>,
    pub focus: Option<(Option<usize>, usize)>,
    pub drop: Option<(usize, Option<usize>)>,
    pub overriding: bool,
    pub editable: bool,
    /// Record Enable's track, and Main's Mono and Bypass, for me.
    pub armed: Option<String>, pub mono: bool, pub bypass: bool,
    /// For blinking: seconds since the view opened.
    pub t: f32,
}

fn rb(r: R, ox: f32, oy: f32) -> Bounds<Pixels> { Bounds::new(point(px(r.x + ox), px(r.y + oy)), size(px(r.w), px(r.h))) }
use crate::kit::toggle::tri;
/// Text cut to fit `w` (whole characters; the full name is in the head and the info line).
fn fit(window: &mut Window, s: &str, sz: f32, medium: bool, w: f32) -> String {
    if toggle::text_w(window, s, sz, medium) <= w { return s.to_string(); }
    let mut out: String = s.to_string();
    while !out.is_empty() && toggle::text_w(window, &out, sz, medium) > w { out.pop(); }
    out
}
/// Full text (Leo: no cut names): words onto at most `max` lines of width `w`, breaking between words; a single word
/// wider than a line breaks inside it. Only text past the last line is lost, which needs a name of 40+ letters.
pub fn wrap(window: &mut Window, s: &str, sz: f32, medium: bool, w: f32, max: usize) -> Vec<String> {
    let mut lines = crate::kit::glyph::wrap(s, w, max, true, |t| toggle::text_w(window, t, sz, medium));
    if let Some(last) = lines.last_mut() { *last = fit(window, last, sz, medium, w); }
    lines
}
/// Line height for text of size `sz`.
fn lh(sz: f32) -> f32 { sz + 3.0 }

fn label(window: &mut Window, cx: &mut App, s: &str, r: R, ox: f32, oy: f32, sz: f32, color: impl theme::Tok, align: TextAlign, medium: bool) {
    let x = match align { TextAlign::Center => r.x + r.w / 2.0, TextAlign::Right => r.x + r.w - 6.0, _ => r.x + 6.0 };
    // Two lines where the box is tall enough (heads, scenes); one line in value boxes.
    // (A column head is 26 px: two lines set tight.)
    let max = if r.h >= 2.0 * (sz + 1.0) { 2 } else { 1 };
    let lines = wrap(window, s, sz, medium, r.w - 8.0, max);
    let step = if lines.len() > 1 && r.h < 2.0 * lh(sz) { sz + 1.0 } else { lh(sz) };
    // A strip's 14 pt box: one line set as the boxes' captions are (`menu_box`'s prefix), so a caption and its value
    // share a baseline.
    let top = if lines.len() == 1 && r.h <= 16.0 { r.y + (r.h - sz - 4.0) / 2.0 } else { r.y + (r.h - lines.len() as f32 * step) / 2.0 - 2.0 };
    for (i, line) in lines.iter().enumerate() {
        toggle::text(window, cx, line, x + ox, top + oy + i as f32 * step, sz, theme::c(color), align, medium);
    }
}

pub fn paint(f: &Frame, l: &Layout, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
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
            if col.selected { toggle::boxed(window, bnd, theme::c(theme::FILL_2_SOLID), None); }
            window.paint_quad(fill(rb(R::new(r.x, r.y + r.h - 2.0, r.w, 2.0), ox, oy), theme::c(col.color)));
            // A group's chevron (Live): right while closed, down while open; a click there folds it.
            let lead = match col.fold {
                Some(closed) => { fold_chevron(window, R::new(r.x, r.y, FOLD_W, r.h - 2.0), closed, ox, oy); FOLD_W - 4.0 }
                None => 0.0,
            };
            label(window, cx, &col.name, r.inset(lead, 0.0, 0.0, 2.0), ox, oy, theme::T_XS, theme::FG, TextAlign::Left, false);
        }
        // Small pills on the head row, as the strips' In and Out (Leo 2026-12-04, pin 69): "+ return" by the returns,
        // "+ track" after the last track.
        Hit::AddReturn | Hit::AddTrack => {
            toggle::boxed(window, bnd, theme::c(theme::FILL_3_SOLID), None);
            label(window, cx, if it.hit == Hit::AddReturn { "+ return" } else { "+ track" }, r, ox, oy, theme::T_XS, theme::FG_2, TextAlign::Center, false);
        }
        Hit::MainHead => {
            if f.overriding {
                toggle::boxed(window, bnd, theme::c(theme::FILL_3_SOLID), None);
                let d = R::new(r.x + 8.0, r.y + r.h / 2.0 - 4.0, 8.0, 8.0);
                window.paint_quad(gpui::quad(rb(d, ox, oy), gpui::Corners::all(theme::round(8.0)), theme::c(theme::WARNING), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
                // Main's column is slim (80): the words on two tight lines rather than cut.
                let lines = wrap(window, "back to arrangement", theme::T_MICRO, false, r.w - 22.0, 2);
                let top = r.y + (r.h - lines.len() as f32 * theme::T_MICRO) / 2.0 - 2.0;
                for (i, line) in lines.iter().enumerate() {
                    toggle::text(window, cx, line, r.x + ox + 20.0, top + oy + i as f32 * theme::T_MICRO, theme::T_MICRO, theme::c(theme::FG), TextAlign::Left, false);
                }
            } else {
                // The scenes column's head, like a track's (Leo 2026-12-02, SC6 on the lab): "Scenes" over a thin grey
                // line. Launch Quantize is in the toolbar, as the web's (it stays over Session View).
                window.paint_quad(fill(rb(R::new(r.x, r.y + r.h - 2.0, r.w, 2.0), ox, oy), theme::c(theme::FILL_4_SOLID)));
                label(window, cx, "Scenes", r.inset(0.0, 0.0, 0.0, 2.0), ox, oy, theme::T_XS, theme::FG, TextAlign::Left, false);
            }
        }
        Hit::Slot(c, scene) => paint_slot(f, *c, *scene, r, ox, oy, window, cx),
        // A column's slots wrapped in one box, a hairline between slots, on down to the mixer (Leo 2026-12-04, pin 67:
        // "connected, wrapped"); every column has it, returns and the Scenes column too ("fill it like in tracks").
        Hit::Stack => {
            toggle::boxed(window, rb(r, ox, oy), theme::c(theme::PAGE), None);
            let mut y = r.y + SLOT_H + GAP;
            while y < r.y + r.h {
                line::grid_h(window, r.x + ox, y + oy, r.w, line::Grid::Beat);
                y += SLOT_H + GAP;
            }
        }
        Hit::Blank(_) | Hit::Fill(_) | Hit::Rest => {}
        Hit::Scene(i) => {
            // A scene is a color bar like a clip (SC6): its play triangle and name at 10 px 45 %. Sections have no color
            // of their own yet, so each scene takes the track palette's next slot.
            let focused = f.focus == Some((None, *i));
            let color = theme::TRACK[project::KEPT[*i % project::KEPT.len()] as usize];
            window.paint_quad(fill(bnd, theme::c(color)));
            tri(window, r.x + ox + 5.0, r.y + oy + r.h / 2.0 - 3.0, 6.0, theme::c(theme::LABEL));
            let name = match f.scenes[*i].as_str() { "" => (i + 1).to_string(), n => n.to_string() };
            let name = fit(window, &name, theme::T_MICRO, false, r.w - 20.0);
            toggle::text(window, cx, &name, r.x + ox + 15.0, r.y + oy + (r.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, Hsla { a: 0.45, ..theme::c(theme::LABEL) }, TextAlign::Left, false);
            if focused { window.paint_quad(gpui::quad(bnd, gpui::Corners::all(px(theme::R1)), gpui::transparent_black(), gpui::Edges::all(px(theme::RING_W)), theme::c(theme::ACCENT), gpui::BorderStyle::Solid)); }
        }
        Hit::AddScene => {
            label(window, cx, "add scene", r.inset(4.0, 0.0, 0.0, 0.0), ox, oy, theme::T_XS, theme::FG_2, TextAlign::Left, false);
        }
        Hit::Stop(c) => {
            let on = f.play.get(c).is_some_and(|p| p.playing.is_some());
            toggle::boxed(window, bnd, theme::c(theme::FILL_2_SOLID), None);
            // As small as the strips' controls (Leo 2026-12-04, "too big … especially font sizes and containers").
            let sq = R::new(r.x + r.w / 2.0 - 16.0, r.y + r.h / 2.0 - 3.0, 6.0, 6.0);
            toggle::boxed(window, rb(sq, ox, oy), theme::c(if on { theme::LEVEL } else { theme::FG_2 }), None);
            label(window, cx, "stop", R::new(sq.x + 4.0, r.y, r.w, r.h), ox, oy, theme::T_MICRO, if on { theme::FG } else { theme::FG_2 }, TextAlign::Left, false);
        }
        Hit::StopAll => {
            toggle::boxed(window, bnd, theme::c(theme::FILL_2_SOLID), None);
            toggle::boxed(window, rb(R::new(r.x + 6.0, r.y + r.h / 2.0 - 3.0, 6.0, 6.0), ox, oy), theme::c(theme::FG_2), None);
            // Main's slim column: "Stop All" where the whole name doesn't fit (the info bar says it whole).
            // Small buttons' words are lowercase, names keep their case (Leo 2026-12-04, "everything lowercase but names").
            let words = if toggle::text_w(window, "stop all clips", theme::T_MICRO, false) <= r.w - 24.0 { "stop all clips" } else { "stop all" };
            label(window, cx, words, r.inset(10.0, 0.0, 0.0, 0.0), ox, oy, theme::T_MICRO, theme::FG, TextAlign::Left, false);
        }
        // The mixer's top edge and the columns' edges drag; nothing is drawn (Leo 2026-12-04, "no need this line").
        Hit::Grip | Hit::Width(_) => {}
        // Each group's own panel (Leo 2026-12-04, "do them each own placeholders"): tracks, returns, Main with the scenes.
        Hit::Panel => window.paint_quad(gpui::quad(bnd, gpui::Corners::all(px(theme::R2)), theme::c(theme::FILL_2), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid)),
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
        // An empty slot is the stack's own ground (its box and hairlines); only a focus or drop ring is drawn.
        if let Some(ring) = ring { toggle::boxed(window, bnd, gpui::transparent_black(), Some(ring)); }
        if scene.is_some() {
            // The stop square of an empty slot (Live): stops what the track plays.
            toggle::boxed(window, rb(R::new(r.x + r.w / 2.0 - 3.0, r.y + r.h / 2.0 - 3.0, 6.0, 6.0), ox, oy), theme::c(theme::FILL_2_TWICE_SOLID), None);
        }
        return;
    };
    // A clip is a bar in its track's color with its name small and quiet, as the timeline's clip names (Leo
    // 2026-12-02, S5c on the lab); the launch triangle lights green while it plays and blinks while it waits.
    window.paint_quad(fill(bnd, theme::c(col.color))); // square: the column's stack wraps the slots
    let ink = theme::LABEL; // every track color takes the page's dark text (design/tokens.json)
    let ts = f.play.get(&c).cloned().unwrap_or_default();
    let mine = ts.playing.as_deref() == Some(k.id.as_str());
    let waiting = ts.pending.as_deref() == Some(k.id.as_str());
    let blink = (f.t * 4.0) as i32 % 2 == 0;
    let lit = if mine { if ts.stopping || ts.pending.as_ref().is_some_and(|p| p != &k.id) { blink } else { true } } else { waiting && blink };
    tri(window, r.x + ox + 5.0, r.y + oy + r.h / 2.0 - 3.0, 6.0, theme::c(if lit { theme::LEVEL } else { ink }));
    let name = fit(window, &k.name, theme::T_MICRO, false, r.w - 20.0);
    toggle::text(window, cx, &name, r.x + ox + 15.0, r.y + oy + (r.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, Hsla { a: 0.45, ..theme::c(ink) }, TextAlign::Left, false);
    if mine {
        window.paint_quad(fill(rb(R::new(r.x, r.y + r.h - 2.0, r.w * ts.phase as f32, 2.0), ox, oy), theme::c(theme::WHITE)));
    }
    if let Some(ring) = ring {
        window.paint_quad(gpui::quad(bnd, gpui::Corners::all(px(theme::R2)), gpui::transparent_black(), gpui::Edges::all(px(theme::RING_W)), ring, gpui::BorderStyle::Solid));
    }
}

/// Lighter panels P-c (Leo 2026-12-03): the S button's grey with no frame, as the track header's 0.0 and C (H6).
fn value_box(window: &mut Window, cx: &mut App, b: R, ox: f32, oy: f32, text: &str, prefix: Option<&str>, color: impl theme::Tok + Copy) {
    toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None);
    if let Some(p) = prefix { toggle::text(window, cx, p, b.x + ox + 5.0, b.y + oy + (b.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left, false); }
    // The value centers in what the prefix leaves, so a short box never draws it over the letter.
    let lead = prefix.map_or(0.0, |p| toggle::text_w(window, p, theme::T_MICRO, false) + 7.0);
    let vb = R { x: b.x + lead, w: (b.w - lead).max(1.0), ..b };
    label(window, cx, text, vb, ox, oy, theme::T_MICRO, color, TextAlign::Center, false);
}

/// In and Out: a menu button as the web kit's Select (the prefix, the pick, a chevron at the right).
fn menu_box(window: &mut Window, cx: &mut App, b: R, ox: f32, oy: f32, text: &str, prefix: &str) {
    toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None);
    // As the toolbar's small selects (Leo 2026-12-04, pin 59): a 16 pt box, 11 pt words, the caption lowercase in FG_2.
    toggle::text(window, cx, prefix, b.x + ox + 4.0, b.y + oy + (b.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left, false);
    // A slim strip's box (COL 80) keeps its words: 3 after the caption (label insets 6), the chevron in the last 10 px.
    let slim = b.w < 100.0;
    let lead = toggle::text_w(window, prefix, theme::T_MICRO, false) + if slim { 2.0 } else { 9.0 };
    let vb = R { x: b.x + lead, w: (b.w - lead - if slim { 10.0 } else { 14.0 }).max(1.0), ..b };
    label(window, cx, text, vb, ox, oy, theme::T_MICRO, theme::FG, TextAlign::Left, false);
    // The chevron: two 1 px lines, 5 x 2.5, in the last 9 px.
    let (cx0, cy0) = (b.x + b.w - if slim { 9.0 } else { 10.5 } + ox, b.y + b.h / 2.0 - 1.0 + oy);
    let mut pb = PathBuilder::stroke(px(theme::LINE_W));
    pb.move_to(point(px(cx0), px(cy0)));
    pb.line_to(point(px(cx0 + 2.5), px(cy0 + 2.5)));
    pb.line_to(point(px(cx0 + 5.0), px(cy0)));
    if let Ok(p) = pb.build() { window.paint_path(p, theme::c(theme::FG_2)); }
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
    // The strips touch (Leo 2026-12-04, "make them all connected"): square panels, a hairline at each one's left.
    // A column with no Stop button (a return, a group, a VCA) starts its strip in the Stop row, so its top lines up with
    // the tracks' Stop and Main's Stop All (Leo 2026-12-04, pin 60: "is it connected right?").
    let lift = if !f.scenes.is_empty() && col.is_some_and(|c| c.ret || !c.holds_clips) { STOP_H - GAP } else { 0.0 };
    let face = R { y: r.y - lift, h: r.h + lift, ..r };
    window.paint_quad(fill(rb(face, ox, oy), panel));
    line::grid_v(window, face.x + ox + line::hair(window), face.y + oy, face.h, line::Grid::Beat);
    let io = col.is_some_and(|c| !c.ret && !c.vca);
    let sends = if io { f.returns.len() } else { 0 };
    let pan = col.is_some_and(|c| !c.vca);
    let vol = col.map_or(f.main_volume, |c| c.volume);
    let meter = f.meters.get(id).copied().unwrap_or((0.0, 0.0));
    let arm = col.is_some_and(|c| c.can_arm);
    for (b, part) in strip_parts(r, compact, col.is_some(), io, sends, pan, arm) {
        match part {
            Part::Arm => {
                let on = f.armed.as_deref() == Some(id);
                toggle::boxed(window, rb(b, ox, oy), theme::c(if on { theme::DANGER } else { theme::FILL_3_SOLID }), None);
                let d = 6.0;
                let dot = R::new(b.x + (b.w - d) / 2.0, b.y + (b.h - d) / 2.0, d, d);
                window.paint_quad(gpui::quad(rb(dot, ox, oy), gpui::Corners::all(theme::round(d)), theme::c(if on { theme::FG } else { theme::DANGER }), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
            }
            Part::Mono | Part::Bypass => {
                let (on, txt) = if part == Part::Mono { (f.mono, "mono") } else { (f.bypass, "bypass") };
                toggle::boxed(window, rb(b, ox, oy), theme::c(if on { theme::ACCENT } else { theme::FILL_3_SOLID }), None);
                label(window, cx, txt, b, ox, oy, theme::T_MICRO, if on { theme::WHITE } else { theme::FG }, TextAlign::Center, false); // 10 pt regular, as the strips' words (Leo 2026-12-04, "smaller fonts")
            }
            // A MIDI track has no Input (its notes come from controllers through the app): its instrument is there instead
            // (Leo 2026-12-04, rec D1, one strip for MIDI tracks), or "+ instrument" while it has none.
            Part::Input if col.is_some_and(|c| c.midi) => match &col.unwrap().instrument {
                Some((_, name)) => {
                    toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None);
                    label(window, cx, name, b, ox, oy, theme::T_XS, theme::FG, TextAlign::Left, false);
                }
                None => label(window, cx, "+ instrument", b, ox, oy, theme::T_XS, theme::FG_2, TextAlign::Left, false),
            },
            Part::Input => menu_box(window, cx, b, ox, oy, &col.unwrap().input, "in"),
            Part::Output => menu_box(window, cx, b, ox, oy, &col.unwrap().output, "out"),
            Part::Send(i) => {
                let (db, _) = col.unwrap().sends[i];
                if compact {
                    let t = if db <= -60.0 { "−∞".to_string() } else { fmt_vol(db) };
                    value_box(window, cx, b, ox, oy, &t, Some(&return_letter(i)), theme::FG);
                } else {
                    knob::paint(window, rb(b, ox, oy), send_to_knob(db) as f32, 0.0, !f.editable);
                }
            }
            Part::SendPre(i) => {
                let (_, pre) = col.unwrap().sends[i];
                if pre { toggle::boxed(window, rb(b, ox, oy), theme::c(theme::ACCENT), None); }
                toggle::text(window, cx, &return_letter(i), b.x + ox + b.w / 2.0, b.y + oy - 1.0, theme::T_MICRO, theme::c(if pre { theme::WHITE } else { theme::FG_2 }), TextAlign::Center, false);
            }
            Part::Peak => {
                let t = f.peaks.get(id).cloned().unwrap_or_else(|| "−∞".into());
                let red = t.starts_with('+');
                toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None); // P-c: fill-3, was the page's dark
                label(window, cx, &t, b, ox, oy, theme::T_MICRO, if red { theme::DANGER } else { theme::FG }, TextAlign::Center, false);
            }
            Part::Volume => value_box(window, cx, b, ox, oy, &fmt_vol(vol), None, theme::FG),
            Part::Pan => {
                let p = col.unwrap().pan;
                if compact { value_box(window, cx, b, ox, oy, &fmt_pan(p), None, theme::FG); } else {
                    knob::paint(window, rb(b, ox, oy), ((p + 1.0) / 2.0) as f32, 0.5, !f.editable);
                    label(window, cx, &fmt_pan(p), R::new(b.x - 8.0, b.y + b.h, b.w + 16.0, 10.0), ox, oy, theme::T_MICRO, theme::FG_2, TextAlign::Center, false);
                }
            }
            // The kit's activator and S at the strip's size: 10 pt regular words, the number not bold (Live's mixer).
            Part::Activator => {
                let on = !col.unwrap().mute;
                let mut bg = theme::c(if on { theme::WARNING } else { theme::FILL_2_TWICE_SOLID });
                if !f.editable { bg.a = 0.6; }
                toggle::boxed(window, rb(b, ox, oy), bg, None);
                label(window, cx, &col.unwrap().label, b, ox, oy, theme::T_MICRO, if on { theme::LABEL } else { theme::FG_3 }, TextAlign::Center, false);
            }
            Part::Solo => {
                let (on, safe) = (f.solo.contains(id), col.unwrap().safe);
                let ring = safe.then(|| theme::c(if on { theme::FG } else { theme::FG_2 }));
                toggle::boxed(window, rb(b, ox, oy), theme::c(if on { theme::ACCENT } else { theme::FILL_3_SOLID }), ring);
                label(window, cx, "S", b, ox, oy, theme::T_MICRO, if on { theme::ON_ACCENT } else { theme::FG }, TextAlign::Center, false);
            }
            // Main's name: whole, centered on its box (in a slim strip the box is narrower than label's insets allow).
            Part::Name if !compact => toggle::text(window, cx, "Main", b.x + ox + b.w / 2.0, b.y + oy + (b.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG), TextAlign::Center, false),
            Part::Name => label(window, cx, "Main", b, ox, oy, theme::T_MICRO, theme::FG, TextAlign::Left, false),
            Part::Fader => {
                if compact {
                    meter::paint(window, rb(b, ox, oy), (meter.0, meter.1));
                    continue;
                }
                let t = fader_track(b);
                // The meter at the track's right, in its well, then the thumb over it; dB marks to the right.
                let mw = if t.w < 20.0 { 8.0 } else { 10.0 };
                let m = R::new(t.x + t.w - mw, t.y, mw, t.h);
                window.paint_quad(fill(rb(m, ox, oy), theme::c(theme::SUNK)));
                meter::paint(window, rb(m.inset(2.0, 2.0, 2.0, 2.0), ox, oy), (meter.0, meter.1));
                let y = t.y + t.h * (1.0 - db_to_pos(vol) as f32);
                let mut pb = PathBuilder::fill();
                pb.move_to(point(px(t.x + ox), px(y + oy - 5.0)));
                pb.line_to(point(px(t.x + ox + 7.0), px(y + oy)));
                pb.line_to(point(px(t.x + ox), px(y + oy + 5.0)));
                pb.close();
                if let Ok(p) = pb.build() { window.paint_path(p, theme::c(theme::FG)); }
                window.paint_quad(fill(rb(R::new(t.x + 7.0, y - 0.5, t.w - 7.0, 1.0), ox, oy), theme::c(theme::FG)));
                let slim = t.w < 20.0;
                let mx = t.x + t.w + if slim { 2.0 } else { 6.0 };
                let (tick, gap) = if slim { (3.0, 4.0) } else { (4.0, 6.0) };
                // The dB marks only where the column leaves room for them (a column dragged narrow drops them).
                if mx + gap + toggle::text_w(window, "60", theme::T_NANO, false) > b.x + b.w + 2.0 { continue; }
                for db in MARKS {
                    let my = t.y + t.h * (1.0 - db_to_pos(db) as f32);
                    window.paint_quad(fill(rb(R::new(mx, my, tick, 1.0), ox, oy), theme::c(theme::FILL_4_SOLID)));
                    toggle::text(window, cx, &format!("{}", db.abs() as i64), mx + gap + ox, my + oy - (theme::T_NANO + 4.0) / 2.0, theme::T_NANO, theme::c(theme::FG_2), TextAlign::Left, false);
                }
            }
        }
    }
}
