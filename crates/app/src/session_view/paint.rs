//! Paints the Session View from its layout (one canvas, like the timeline): heads, slots with their clips, scenes in
//! the Main column, the Stop row, the mixer grip and the strips. Colors and sizes come from the kit's tokens.
use super::layout::*;
use crate::kit::{knob, meter, theme, toggle};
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
    /// Another person on a slot (their focus or a clip they selected): their color and name.
    pub people: HashMap<(usize, usize), (u32, String)>,
}

fn rb(r: R, ox: f32, oy: f32) -> Bounds<Pixels> { Bounds::new(point(px(r.x + ox), px(r.y + oy)), size(px(r.w), px(r.h))) }
fn mix(a: u32, b: u32, t: f32) -> Hsla {
    let ch = |s: u32| ((a >> s) & 255) as f32 * (1.0 - t) + ((b >> s) & 255) as f32 * t;
    theme::c(((ch(16) as u32) << 16) | ((ch(8) as u32) << 8) | ch(0) as u32)
}
/// Dark or light text on a fill, whichever reads (palette.ts inkOn).
fn ink_on(c: u32) -> theme::Col {
    let (r, g, b) = (((c >> 16) & 255) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32);
    if 0.299 * r + 0.587 * g + 0.114 * b > 150.0 { theme::PAGE } else { theme::WHITE }
}
fn tri(window: &mut Window, x: f32, y: f32, s: f32, color: Hsla) {
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(x), px(y)));
    pb.line_to(point(px(x + s * 0.85), px(y + s / 2.0)));
    pb.line_to(point(px(x), px(y + s)));
    pb.close();
    if let Ok(p) = pb.build() { window.paint_path(p, color); }
}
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
    let mut lines: Vec<String> = vec![];
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let try_ = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if toggle::text_w(window, &try_, sz, medium) <= w { cur = try_; continue; }
        if !cur.is_empty() { lines.push(std::mem::take(&mut cur)); }
        // A word wider than the line: as many letters as fit, the rest on the next line.
        let mut rest = word.to_string();
        while toggle::text_w(window, &rest, sz, medium) > w && rest.chars().count() > 1 {
            let mut head = String::new();
            for ch in rest.chars() {
                let mut t = head.clone(); t.push(ch);
                if toggle::text_w(window, &t, sz, medium) > w && !head.is_empty() { break; }
                head = t;
            }
            rest = rest[head.len()..].to_string();
            lines.push(head);
        }
        cur = rest;
    }
    if !cur.is_empty() { lines.push(cur); }
    if lines.len() > max {
        let tail = lines.split_off(max - 1).join(" ");
        lines.push(fit(window, &tail, sz, medium, w));
    }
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
    let top = r.y + (r.h - lines.len() as f32 * step) / 2.0 - 2.0;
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
            toggle::boxed(window, bnd, theme::c(if col.selected { theme::FILL_2_TWICE_SOLID } else { theme::FILL_2_SOLID }), None);
            window.paint_quad(fill(rb(R::new(r.x, r.y, 3.0, r.h), ox, oy), theme::c(col.color)));
            // A group's chevron (Live): right while closed, down while open; a click there folds it.
            let lead = match col.fold {
                Some(closed) => { fold_chevron(window, R::new(r.x + 3.0, r.y, FOLD_W, r.h), closed, ox, oy); FOLD_W }
                None => 4.0,
            };
            label(window, cx, &col.name, r.inset(lead, 0.0, 0.0, 0.0), ox, oy, theme::T_BASE, theme::FG, TextAlign::Left, false);
        }
        Hit::AddReturn => {
            toggle::boxed(window, bnd, theme::c(theme::PAGE), Some(theme::c(theme::FILL_2_SOLID)));
            label(window, cx, "+ Return", r, ox, oy, theme::T_SM, theme::FG_2, TextAlign::Center, false);
        }
        Hit::MainHead => {
            if f.overriding {
                toggle::boxed(window, bnd, theme::c(theme::FILL_3_SOLID), None);
                let d = R::new(r.x + 8.0, r.y + r.h / 2.0 - 4.0, 8.0, 8.0);
                window.paint_quad(gpui::quad(rb(d, ox, oy), gpui::Corners::all(theme::round(8.0)), theme::c(theme::WARNING), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
                label(window, cx, "Back to Arrangement", r.inset(16.0, 0.0, 0.0, 0.0), ox, oy, theme::T_BASE, theme::FG, TextAlign::Left, false);
            } else {
                toggle::boxed(window, bnd, theme::c(theme::FILL_2_SOLID), None);
                // Launch Quantize is in the toolbar, as the web's (it stays over Session View).
                label(window, cx, "Main", r.inset(4.0, 0.0, 0.0, 0.0), ox, oy, theme::T_BASE, theme::FG, TextAlign::Left, false);
            }
        }
        Hit::Blank(_) => {}
        Hit::Slot(c, scene) => paint_slot(f, *c, *scene, r, ox, oy, window, cx),
        Hit::Fill(_) => {
            // Empty slots on down to the mixer (Live), drawn as rings only.
            let mut y = r.y;
            while y < r.y + r.h {
                toggle::boxed(window, rb(R::new(r.x, y, r.w, SLOT_H), ox, oy), theme::c(theme::PAGE), Some(theme::c(theme::FILL_2_SOLID)));
                y += SLOT_H + GAP;
            }
        }
        Hit::Scene(i) => {
            let focused = f.focus == Some((None, *i));
            toggle::boxed(window, bnd, theme::c(theme::FILL_2_SOLID), focused.then(|| theme::c(theme::ACCENT)));
            tri(window, r.x + ox + 8.0, r.y + oy + r.h / 2.0 - 4.0, 8.0, theme::c(theme::FG_2));
            let (name, color) = match f.scenes[*i].as_str() { "" => ((i + 1).to_string(), theme::FG_2), n => (n.to_string(), theme::FG) };
            label(window, cx, &name, r.inset(18.0, 0.0, 0.0, 0.0), ox, oy, theme::T_SM, color, TextAlign::Left, false);
        }
        Hit::AddScene => {
            toggle::boxed(window, bnd, theme::c(theme::PAGE), Some(theme::c(theme::FILL_2_SOLID)));
            label(window, cx, "Add Scene", r.inset(4.0, 0.0, 0.0, 0.0), ox, oy, theme::T_SM, theme::FG_2, TextAlign::Left, false);
        }
        Hit::Stop(c) => {
            let on = f.play.get(c).is_some_and(|p| p.playing.is_some());
            toggle::boxed(window, bnd, theme::c(theme::FILL_2_SOLID), None);
            let sq = R::new(r.x + r.w / 2.0 - 20.0, r.y + r.h / 2.0 - 4.0, 8.0, 8.0);
            toggle::boxed(window, rb(sq, ox, oy), theme::c(if on { theme::LEVEL } else { theme::FG_2 }), None);
            toggle::text(window, cx, "Stop", sq.x + 14.0 + ox, r.y + oy + (r.h - theme::T_SM - 4.0) / 2.0, theme::T_SM, theme::c(if on { theme::FG } else { theme::FG_2 }), TextAlign::Left, false);
        }
        Hit::StopAll => {
            toggle::boxed(window, bnd, theme::c(theme::FILL_2_SOLID), None);
            toggle::boxed(window, rb(R::new(r.x + 10.0, r.y + r.h / 2.0 - 4.0, 8.0, 8.0), ox, oy), theme::c(theme::FG_2), None);
            label(window, cx, "Stop All Clips", r.inset(18.0, 0.0, 0.0, 0.0), ox, oy, theme::T_SM, theme::FG, TextAlign::Left, false);
        }
        Hit::Grip => {
            window.paint_quad(fill(rb(R::new(r.x, r.y, r.w, 1.0), ox, oy), theme::c(theme::EDGE)));
        }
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
    // Someone else on it: a ring in their color and their name, unless it's mine too.
    let who = scene.and_then(|s| f.people.get(&(c, s))).filter(|_| !(drop || selected || focused));
    let ring = if drop || selected || focused { Some(theme::c(theme::ACCENT)) } else { who.map(|w| theme::c(w.0)) };
    let Some(k) = clip else {
        toggle::boxed(window, bnd, theme::c(theme::PAGE), Some(ring.unwrap_or(theme::c(theme::FILL_2_SOLID))));
        if scene.is_some() {
            // The stop square of an empty slot (Live): stops what the track plays.
            toggle::boxed(window, rb(R::new(r.x + r.w / 2.0 - 4.0, r.y + r.h / 2.0 - 4.0, 8.0, 8.0), ox, oy), theme::c(theme::FILL_2_TWICE_SOLID), None);
        }
        if let Some((color, name)) = who { name_tag(window, cx, r, ox, oy, *color, name); }
        return;
    };
    window.paint_quad(gpui::quad(bnd, gpui::Corners::all(px(theme::R2)), mix(col.color, theme::PAGE.rgb, 0.15), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
    // Name bar in the track color, with the launch button; a long name wraps to a second line (the bar grows).
    let lines = wrap(window, &k.name, theme::T_XS, true, r.w - 24.0, 2);
    let bar_h = 16.0 + (lines.len() as f32 - 1.0) * lh(theme::T_XS);
    window.paint_quad(fill(rb(R::new(r.x, r.y, r.w, bar_h), ox, oy), theme::c(col.color)));
    let ink = ink_on(col.color);
    let ts = f.play.get(&c).cloned().unwrap_or_default();
    let mine = ts.playing.as_deref() == Some(k.id.as_str());
    let waiting = ts.pending.as_deref() == Some(k.id.as_str());
    let blink = (f.t * 4.0) as i32 % 2 == 0;
    // Green while it plays, blinking while it waits to start or to stop (Live).
    let lit = if mine { if ts.stopping || ts.pending.as_ref().is_some_and(|p| p != &k.id) { blink } else { true } } else { waiting && blink };
    tri(window, r.x + ox + 6.0, r.y + oy + 4.0, 8.0, theme::c(if lit { theme::LEVEL } else { ink }));
    for (i, line) in lines.iter().enumerate() {
        toggle::text(window, cx, line, r.x + ox + 18.0, r.y + oy + 0.5 + i as f32 * lh(theme::T_XS), theme::T_XS, theme::c(ink), TextAlign::Left, true);
    }
    // An audio clip's waveform, darker than the clip (the timeline's look: solid track color, darker waveform).
    if let Some(wave) = &k.wave {
        let ink = mix(col.color, theme::PAGE.rgb, 0.6);
        let body = R::new(r.x + 2.0, r.y + bar_h + 2.0, r.w - 4.0, (r.h - bar_h - 4.0).max(2.0));
        let mid = body.y + body.h / 2.0;
        let cw = body.w / wave.len().max(1) as f32;
        for (i, (mn, mx)) in wave.iter().enumerate() {
            let (top, bot) = (mid - mx.max(0.0) * body.h / 2.0, mid - mn.min(0.0) * body.h / 2.0);
            window.paint_quad(fill(rb(R::new(body.x + i as f32 * cw, top, cw + 0.25, (bot - top).max(1.0)), ox, oy), ink));
        }
    }
    // Notes for a MIDI clip.
    if let Some(notes) = &k.notes {
        let body = R::new(r.x + 4.0, r.y + bar_h + 3.0, r.w - 8.0, (r.h - bar_h - 6.0).max(2.0));
        let (lo, hi) = notes.iter().fold((i64::MAX, i64::MIN), |(a, b), n| (a.min(n.0), b.max(n.0)));
        let span = (hi - lo + 1).max(1) as f32;
        let rh = (body.h / span).clamp(1.0, 4.0);
        for (p, s, d) in notes {
            let y = body.y + body.h - ((*p - lo) as f32 + 1.0) * body.h / span;
            window.paint_quad(fill(rb(R::new(body.x + s * body.w, y, (d * body.w).max(1.0), rh), ox, oy), theme::c(col.color)));
        }
    }
    if mine {
        window.paint_quad(fill(rb(R::new(r.x, r.y + r.h - 2.0, r.w * ts.phase as f32, 2.0), ox, oy), theme::c(theme::WHITE)));
    }
    if let Some(ring) = ring {
        window.paint_quad(gpui::quad(bnd, gpui::Corners::all(px(theme::R2)), gpui::transparent_black(), gpui::Edges::all(px(theme::RING_W)), ring, gpui::BorderStyle::Solid));
    }
    if let Some((color, name)) = who { name_tag(window, cx, r, ox, oy, *color, name); }
}

/// A person's name in their color at a slot's bottom right (the timeline's tag on a clip they selected).
fn name_tag(window: &mut Window, cx: &mut App, r: R, ox: f32, oy: f32, color: u32, name: &str) {
    let h = theme::T_MICRO + 6.0;
    let w = (toggle::text_w(window, name, theme::T_MICRO, true) + 10.0).min(r.w);
    let b = R::new(r.x + r.w - w, r.y + r.h - h, w, h);
    window.paint_quad(gpui::quad(rb(b, ox, oy), gpui::Corners::all(px(theme::R2)), theme::c(color), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
    toggle::text(window, cx, name, b.x + ox + 5.0, b.y + oy + 1.0, theme::T_MICRO, theme::c(ink_on(color)), TextAlign::Left, true);
}

fn value_box(window: &mut Window, cx: &mut App, b: R, ox: f32, oy: f32, text: &str, prefix: Option<&str>, color: impl theme::Tok + Copy) {
    toggle::boxed(window, rb(b, ox, oy), theme::c(theme::PAGE), Some(theme::c(theme::FILL_2_TWICE_SOLID)));
    if let Some(p) = prefix { toggle::text(window, cx, p, b.x + ox + 5.0, b.y + oy + (b.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left, false); }
    // The value centers in what the prefix leaves, so a short box never draws it over the letter.
    let lead = prefix.map_or(0.0, |p| toggle::text_w(window, p, theme::T_MICRO, false) + 7.0);
    let vb = R { x: b.x + lead, w: (b.w - lead).max(1.0), ..b };
    label(window, cx, text, vb, ox, oy, theme::T_XS, color, TextAlign::Center, false);
}

/// In and Out: a menu button as the web kit's Select (the prefix, the pick, a chevron at the right).
fn menu_box(window: &mut Window, cx: &mut App, b: R, ox: f32, oy: f32, text: &str, prefix: &str) {
    toggle::boxed(window, rb(b, ox, oy), theme::c(theme::FILL_3_SOLID), None);
    toggle::text(window, cx, prefix, b.x + ox + 5.0, b.y + oy + (b.h - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left, false);
    let lead = toggle::text_w(window, prefix, theme::T_MICRO, false) + 9.0;
    let vb = R { x: b.x + lead, w: (b.w - lead - 14.0).max(1.0), ..b };
    label(window, cx, text, vb, ox, oy, theme::T_XS, theme::FG, TextAlign::Left, false);
    // The chevron: two 1 px lines, 7 x 4, centered in the last 14 px.
    let (cx0, cy0) = (b.x + b.w - 10.5 + ox, b.y + b.h / 2.0 - 1.5 + oy);
    let mut pb = PathBuilder::stroke(px(theme::LINE_W));
    pb.move_to(point(px(cx0), px(cy0)));
    pb.line_to(point(px(cx0 + 3.5), px(cy0 + 3.5)));
    pb.line_to(point(px(cx0 + 7.0), px(cy0)));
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

const MARKS: [f64; 9] = [6.0, 0.0, -6.0, -12.0, -18.0, -24.0, -36.0, -48.0, -60.0];

fn paint_strip(f: &Frame, _l: &Layout, c: Option<usize>, compact: bool, r: R, ox: f32, oy: f32, window: &mut Window, cx: &mut App) {
    let col = c.map(|c| &f.cols[c]);
    let id = col.map_or(crate::mixer::MAIN_ID, |c| c.id.as_str());
    let mut panel = theme::c(theme::FILL_2_SOLID);
    if col.is_some_and(|c| c.off) { panel.a = 0.4; }
    toggle::boxed(window, rb(r, ox, oy), panel, None);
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
                let d = 8.0;
                let dot = R::new(b.x + (b.w - d) / 2.0, b.y + (b.h - d) / 2.0, d, d);
                window.paint_quad(gpui::quad(rb(dot, ox, oy), gpui::Corners::all(theme::round(d)), theme::c(if on { theme::FG } else { theme::DANGER }), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
            }
            Part::Mono | Part::Bypass => {
                let (on, txt) = if part == Part::Mono { (f.mono, "Mono") } else { (f.bypass, "Bypass") };
                toggle::boxed(window, rb(b, ox, oy), theme::c(if on { theme::ACCENT } else { theme::FILL_3_SOLID }), None);
                label(window, cx, txt, b, ox, oy, theme::T_XS, if on { theme::WHITE } else { theme::FG }, TextAlign::Center, true);
            }
            // A MIDI track has no Input (its notes come from controllers through the app): its place stays empty.
            Part::Input if col.is_some_and(|c| c.midi) => {}
            Part::Input => menu_box(window, cx, b, ox, oy, &col.unwrap().input, "In"),
            Part::Output => menu_box(window, cx, b, ox, oy, &col.unwrap().output, "Out"),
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
                toggle::boxed(window, rb(b, ox, oy), theme::c(theme::PAGE), None);
                label(window, cx, &t, b, ox, oy, theme::T_MICRO, if red { theme::DANGER } else { theme::FG }, TextAlign::Center, true);
            }
            Part::Volume => value_box(window, cx, b, ox, oy, &fmt_vol(vol), None, theme::FG),
            Part::Pan => {
                let p = col.unwrap().pan;
                if compact { value_box(window, cx, b, ox, oy, &fmt_pan(p), None, theme::FG); } else {
                    knob::paint(window, rb(b, ox, oy), ((p + 1.0) / 2.0) as f32, 0.5, !f.editable);
                    label(window, cx, &fmt_pan(p), R::new(b.x - 8.0, b.y + b.h, b.w + 16.0, 12.0), ox, oy, theme::T_MICRO, theme::FG_2, TextAlign::Center, false);
                }
            }
            Part::Activator => toggle::activator(window, cx, rb(b, ox, oy), &col.unwrap().label, !col.unwrap().mute, !f.editable),
            Part::Solo => toggle::solo(window, cx, rb(b, ox, oy), f.solo.contains(id), col.unwrap().safe),
            Part::Name => label(window, cx, "Main", b, ox, oy, theme::T_SM, theme::FG, if compact { TextAlign::Left } else { TextAlign::Center }, true),
            Part::Fader => {
                if compact {
                    meter::paint(window, rb(b, ox, oy), (meter.0, meter.1));
                    continue;
                }
                let t = fader_track(b);
                // The meter at the track's right, in its well, then the thumb over it; dB marks to the right.
                let m = R::new(t.x + t.w - 12.0, t.y, 12.0, t.h);
                window.paint_quad(fill(rb(m, ox, oy), theme::c(theme::SUNK)));
                meter::paint(window, rb(m.inset(2.0, 2.0, 2.0, 2.0), ox, oy), (meter.0, meter.1));
                let y = t.y + t.h * (1.0 - db_to_pos(vol) as f32);
                let mut pb = PathBuilder::fill();
                pb.move_to(point(px(t.x + ox), px(y + oy - 6.0)));
                pb.line_to(point(px(t.x + ox + 9.0), px(y + oy)));
                pb.line_to(point(px(t.x + ox), px(y + oy + 6.0)));
                pb.close();
                if let Ok(p) = pb.build() { window.paint_path(p, theme::c(theme::FG)); }
                window.paint_quad(fill(rb(R::new(t.x + 9.0, y - 0.5, t.w - 9.0, 1.0), ox, oy), theme::c(theme::FG)));
                let mx = t.x + t.w + 6.0;
                for db in MARKS {
                    let my = t.y + t.h * (1.0 - db_to_pos(db) as f32);
                    window.paint_quad(fill(rb(R::new(mx, my, 4.0, 1.0), ox, oy), theme::c(theme::FILL_4_SOLID)));
                    toggle::text(window, cx, &format!("{}", db.abs() as i64), mx + 6.0 + ox, my + oy - 7.0, theme::T_MICRO, theme::c(theme::FG_2), TextAlign::Left, false);
                }
            }
        }
    }
}
