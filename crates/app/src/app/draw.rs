//! The arrangement painter: headers, ruler, clips, waveforms, MIDI notes, playhead.
//! Everything is painted from one canvas; only what is in view is touched.
use super::{PIN_R, BEATS_PER_BAR, CELL, CELL_H, Data, header_w, LAUNCH, LauncherOv, Overlay, RULER_H, View};
use gpui::{
    App, Bounds, ContentMask, Corners, Edges, Font, Hsla, Pixels, TextAlign, TextRun, Window, fill,
    point, px, quad, transparent_black, BorderStyle,
};
use crate::kit::theme::{self, T_MICRO, T_XS};
use crate::kit::line;
use crate::{lanes, samples};
use super::draw_keep;
use crate::edit::{name_head, NAME_H, NAME_LINE};
use std::sync::Mutex;
use std::time::Instant;

/// (paint start, paint duration in ms) of every frame; read by the bench.
pub static FRAMES: Mutex<Vec<(Instant, f64)>> = Mutex::new(Vec::new());
/// At most this many frames are kept (a bench's run is far shorter).
const FRAMES_KEPT: usize = 1 << 16;
pub static FIRST_FRAME: Mutex<Option<f64>> = Mutex::new(None);

/// A theme color (`kit::theme`) as GPUI wants it.
pub fn hex(h: impl theme::Tok) -> Hsla {
    theme::c(h)
}

#[path = "draw_notes.rs"]
mod draw_notes;
#[path = "draw_picture.rs"]
mod draw_picture;
#[path = "draw_header.rs"]
mod draw_header;

/// Mix two 0xRRGGBB colors, t = 0 is a, t = 1 is b.
fn mix(a: u32, b: u32, t: f32) -> Hsla {
    let ch = |s: u32| ((a >> s) & 255) as f32 * (1.0 - t) + ((b >> s) & 255) as f32 * t;
    let (r, g, bl) = (ch(16) as u32, ch(8) as u32, ch(0) as u32);
    hex((r << 16) | (g << 8) | bl)
}

/// The open clip's body (#837): Live's selection light blue (`SEL_TIME`) `OPEN_SHADE` of the way over the clip's color,
/// quieter than a time selection's solid blue, as Live's StandbySelection is next to its Selection.
const OPEN_SHADE: f32 = 0.7;
fn open_shade(color: u32) -> Hsla { mix(color, theme::SEL_TIME.now().rgb, OPEN_SHADE) }

/// A clip's fill and its waveform/notes ink. Selecting a clip changes neither: the selection shows on its track's lane
/// and header, a step lighter as in Live (Leo 2026-12-08, "dont change clip color change only track timeline color
/// lightly like live does"; was the whole clip a `picked` step, S2).
fn clip_colors(color: u32, _selected: bool) -> (u32, Hsla) { (color, mix(color, theme::track_ink_to(), wave_ink())) }

/// A debossed line in a 1 pt slot (Leo 2026-12-02, D1-D8 on the lab): a dark device pixel, then a light one below
/// (`hgroove`); a line down (`vgroove`) is the dark pixel alone, drawn before the lines across it.
pub(crate) fn hgroove(window: &mut Window, x: f32, y: f32, w: f32) { crate::kit::line::h(window, x, y, w) }
pub(crate) fn vgroove(window: &mut Window, x: f32, y: f32, h: f32) { crate::kit::line::v(window, x, y, h) }

/// A moved or trimmed clip's ghost: the clip's own color at half strength (states audit 4a, Leo 2026-12-05: the
/// accent at a quarter read as a muddy violet on Paper, unlike any token).
fn ghost_fill(color: u32) -> Hsla { Hsla { a: 0.5, ..hex(color) } }
/// A 1 px frame (a ghost's accent outline, 4a).
fn hairline_box(window: &mut Window, x: f32, y: f32, w: f32, h: f32, c: Hsla) {
    let t = theme::LINE_W;
    for (rx, ry, rw, rh) in [(x, y, w, t), (x, y + h - t, w, t), (x, y, t, h), (x + w - t, y, t, h)] { window.paint_quad(fill(rect(rx, ry, rw, rh), c)); }
}

/// A 1.5 px frame.
fn outline(window: &mut Window, x: f32, y: f32, w: f32, h: f32, c: Hsla) {
    let t = 1.5;
    window.paint_quad(fill(rect(x, y, w, t), c));
    window.paint_quad(fill(rect(x, y + h - t, w, t), c));
    window.paint_quad(fill(rect(x, y, t, h), c));
    window.paint_quad(fill(rect(x + w - t, y, t, h), c));
}

use crate::kit::bounds as rect;

fn text_font() -> Font {
    theme::ui_font()
}

pub(super) fn text_width(window: &mut Window, s: &str, sz: f32) -> f32 {
    if s.is_empty() { return 0.0; }
    let run = TextRun { len: s.len(), font: text_font(), color: hex(0), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(s.to_string().into(), px(sz), &[run], None).width)
}

pub(crate) fn text(window: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, sz: f32, color: Hsla) {
    if s.is_empty() {
        return;
    }
    let run = TextRun {
        len: s.len(),
        font: text_font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(s.to_string().into(), px(sz), &[run], None);
    line.paint(point(px(x), px(y)), px(sz + 4.0), TextAlign::Left, None, window, cx).ok();
}

/// A ruler notch at `x` stays clear of the bar numbers' words (`words`: each one's left and right, with a pixel spare
/// on either side).
pub(crate) fn clear_of(words: &[(f32, f32)], x: f32) -> bool {
    !words.iter().any(|&(a, b)| x >= a - 2.0 && x <= b + 2.0)
}

/// Cheap min/max shape seeded by the clip id: value noise on a 1/4-beat lattice.
fn lattice(seed: u32, k: i64) -> f32 {
    let mut h = seed ^ (k as u32).wrapping_mul(0x9E37_79B1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    (h & 0xFFFF) as f32 / 65535.0
}
fn synth_col(seed: u32, beat: f64) -> (f32, f32) {
    let u = beat * 4.0;
    let k = u.floor();
    let f = (u - k) as f32;
    let a = lattice(seed, k as i64);
    let b = lattice(seed, k as i64 + 1);
    let v = 0.15 + 0.8 * (a + (b - a) * f);
    let w = 0.6 + 0.4 * lattice(seed ^ 0x55, k as i64);
    (-v * w, v)
}
fn fnv(s: &str) -> u32 {
    s.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

pub fn paint_all(data: &Data, v: View, ov: &Overlay, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    // A muted or Inactive track's clips fade as a muted clip does (the web drew them alike).
    let quiet = |id: &str| ov.heads.get(id).is_some_and(|h| h.mute || h.off);
    let sel_on = |i: usize| ov.range.as_ref().filter(|r| r.2.contains(&i)).map(|r| (r.0, r.1));
    let t_start = Instant::now();
    draw_keep::frame();
    data.samples.lock().unwrap().frame();
    // The view's left edge on a whole device pixel: a trackpad scrolls by fractions of a pixel, and drawn at those
    // fractions every clip edge, name, bar number and section label shimmered as it moved. Snapped, everything at a
    // given beat moves in whole device pixels and looks the same in every frame.
    let dpr = window.scale_factor().max(1.0);
    let v = View { x_beats: ((v.x_beats * v.ppb * dpr as f64).round()) / (v.ppb * dpr as f64), ..v };
    let on_px = |x: f32| (x * dpr).round() / dpr; // a line or mark on a whole device pixel
    let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (ax, ay) = (ox + v.lanes_x(), oy + v.top()); // arrangement origin (after the headers and the clip launcher)
    let (aw, ah) = ((w - v.lanes_x()).max(0.0), (h - v.top()).max(0.0));
    let ppb = v.ppb as f32;
    let left = v.x_beats;
    let right = left + aw as f64 / v.ppb;
    let x_of = |beat: f64| ax + ((beat - left) * v.ppb) as f32;
    let tracks = &data.project.tracks;
    let rows = &*data.rows;
    let shown = rows.visible(v.y_px, v.y_px + ah);
    let (first, last) = (shown.start, shown.end);
    let top = |i: usize| ay + rows.top(i) - v.y_px;
    // The returns and Main, pinned at the foot whatever the track count (Live's): the tracks' area ends at their top.
    let (main_h, main_block) = (rows.main_h(), rows.main_block_h()); // the row, and with its own automation rows
    let th = |i: usize| rows.track_h_of(i);
    let main_y = ay + rows.main_top(ah);
    let ah_tr = rows.pin_top(ah);
    let rets = &data.project.returns;
    let ret_y = |k: usize| ay + rows.ret_top(ah, k);
    // Live's drop area between the last track and the pinned block: the grid runs on through it (B2).
    let dz = rows.drop_zone(v.y_px, ah).map(|(t, h)| (ay + t, h));

    let peaks = data.peaks.lock().unwrap();
    // The grid's lines in view, once a frame: lanes, clips, the returns, Main and the ruler draw the same ones.
    let bars = ruler_bars(ov);
    let glines = ov.grid.lines(&bars, v.ppb, left - 1.0, right + 1.0);
    let dpr_px = dpr as f64;
    window.paint_quad(fill(bounds, hex(theme::PAGE)));

    // Arrangement area: lanes, grid, clips.
    let arr = rect(ax, ay, aw, ah_tr);
    window.with_content_mask(Some(ContentMask { bounds: arr }), |window| {
        // Lanes
        for i in first..last {
            if rows.hidden(i) { continue; } // inside a closed group
            let y = top(i);
            // A lighter grey canvas, as Logic's (Leo 2026-12-02, C6 on the lab: "try this").
            // The selected track's lane a step lighter too, with its header (Live's).
            let lit = ov.heads.get(&tracks[i].id).is_some_and(|h| h.sel);
            window.paint_quad(fill(rect(ax, y, aw, th(i)), hex(if lit { theme::FILL_3_SOLID } else { theme::FILL_2_TWICE_SOLID })));
        }
        // The drop area reads as more timeline, not a hole: the lanes' canvas, zebra and grid go on down to the returns.
        if let Some((y, h)) = dz { window.paint_quad(fill(rect(ax, y, aw, h), hex(theme::FILL_2_TWICE_SOLID))); }
        // Zebra, as Bitwig's (Leo 2026-12-02, C6 "but maybe make zebra lines"): every other bar a step lighter, on the
        // tracks, by the project's signatures (a 3/4 bar is 3 beats), following the grid's bar step when zoomed far out.
        let bars = ruler_bars(ov);
        let bar_step = bar_step(&bars, ppb);
        let lines = bars.bar_lines(left, right);
        for (b0, b1) in zebra(&lines, bar_step, right) {
            let (x0, x1) = (x_of(b0), x_of(b1));
            for i in first..last {
                if rows.hidden(i) { continue; }
                window.paint_quad(fill(rect(x0, top(i), x1 - x0, th(i)), theme::c(theme::ZEBRA)));
            }
            if let Some((y, h)) = dz { window.paint_quad(fill(rect(x0, y, x1 - x0, h), theme::c(theme::ZEBRA))); }
        }
        // Selected time: Live's light blue on its tracks, under the grid and the clips (clips turn blue there too).
        if let Some((s0, e0, picked)) = &ov.range {
            let (x0, x1) = (x_of(*s0).max(ax - 1.0), x_of(*e0).min(ax + aw + 1.0));
            for &i in picked.iter().filter(|i| (first..last).contains(*i) && !rows.hidden(**i)) {
                window.paint_quad(fill(rect(x0, top(i), (x1 - x0).max(1.0), th(i) - 1.0), hex(theme::SEL_TIME)));
                // Its ends a 1 px accent line, so they read on a light track color too (clips draw theirs).
                for x in [x_of(*s0).round(), x_of(*e0).round() - 1.0] {
                    window.paint_quad(fill(rect(x, top(i), 1.0, th(i) - 1.0), hex(theme::ACCENT)));
                }
            }
        }
        // Grid: the toolbar grid's lines by the project's signatures, 1 pt (kit::line, line system 2026-12-04): the
        // lines edits snap to at this zoom, bars a step stronger (Leo 2026-12-08, "grid is on zoom level invisible").
        for &(b, bar) in glines.iter() {
            let x = on_px(x_of(b));
            let kind = if bar { line::Grid::Bar } else { line::Grid::Beat };
            // One dark hair, row by row, stopping short of the row line, so a crossing is the row line's colors only
            // (Leo 2026-12-03, pick 3 of the crossing options, "where they interact there several colors on square").
            for i in (first..last).filter(|i| !rows.hidden(*i)) {
                let (y, h) = between_rows(top(i), th(i));
                line::grid_v(window, x, y, h, kind);
            }
            if let Some((y, h)) = dz { let (y, h) = between_rows(y, h); line::grid_v(window, x, y, h, kind); }
        }
        for i in first..last {
            if rows.hidden(i) { continue; } // inside a closed group
            // Take and automation lanes' lines (the line between tracks is `row_line`, drawn after the clips).
            for k in 0..rows.lanes_of(i) {
                let ly = ay + rows.lane_top(i, k) - v.y_px;
                window.paint_quad(fill(rect(ax, ly + rows.lane_h() - 1.0, aw, 1.0), hex(theme::EDGE)));
            }
            for k in 0..rows.autos_of(i) {
                let ly = ay + rows.auto_top(i, k) - v.y_px;
                window.paint_quad(fill(rect(ax, ly + rows.auto_h() - 1.0, aw, 1.0), hex(theme::EDGE)));
            }
        }
        // Clips
        for i in first..last {
            if rows.hidden(i) { continue; } // inside a closed group
            let t = &tracks[i];
            let y = top(i);
            // A closed group shows its members' clips on its own row, dimmed (Logic; main.tsx `foldedInto`).
            if t.group {
                for (j, m) in tracks.iter().enumerate().skip(i + 1).take_while(|(_, m)| m.parents.contains(&t.id)) {
                    if !rows.hidden(j) { continue; }
                    for c in m.clips.iter().filter(|c| c.start_beats <= right && c.start_beats + c.len_beats >= left) {
                        let ex = |beat: f64| ax as f64 + (beat - left) * v.ppb;
                        let (e0, e1) = (ex(c.start_beats), ex(c.start_beats + c.len_beats));
                        if e1 - e0 < 0.5 { continue; }
                        let (x0, x1) = (e0.max(ax as f64 - 8.0) as f32, e1.min((ax + aw) as f64 + 8.0) as f32);
                        paint_clip(data, &peaks, m.color, false, false, m.midi, c, x0, y, x1 - x0, th(i), ax, aw, v.ppb, left, &glines, true, true, quiet(&m.id), None, window, cx);
                        clip_start(window, e0, y, th(i), ax, dpr_px, None);
                    }
                }
            }
            let from = t.clips.partition_point(|c| c.start_beats + data.max_len[i] < left);
            for (k, c) in t.clips[from..].iter().enumerate() {
                if c.start_beats > right {
                    break;
                }
                // Deep in, a clip can be millions of px wide: its edges are found and kept near the screen in f64
                // (an f32 that far out is pixels off), and what's inside it is placed from beats in f64 too.
                let ex = |beat: f64| ax as f64 + (beat - left) * v.ppb;
                let (e0, e1) = (ex(c.start_beats), ex(c.start_beats + c.len_beats));
                if e1 - e0 < 0.5 || e1 < ax as f64 {
                    continue;
                }
                let (x0, x1) = (e0.max(ax as f64 - 8.0) as f32, e1.min((ax + aw) as f64 + 8.0) as f32);
                paint_clip(data, &peaks, t.color, ov.sel.contains(&c.id), data.open.lock().unwrap().as_deref() == Some(c.id.as_str()), t.midi, c, x0, y, x1 - x0, th(i), ax, aw, v.ppb, left, &glines, false, false, quiet(&t.id), sel_on(i), window, cx);
                // The grid's own line over clips at the clip's start and along its bottom, so clips and rows read as one
                // grid (Leo 2026-12-03, "like between clips can be shared?", then "shared line in too and bottom too?").
                let joined = (from + k).checked_sub(1).is_some_and(|p| (t.clips[p].start_beats + t.clips[p].len_beats - c.start_beats).abs() < 1e-6);
                let on_bar = glines.iter().any(|(b, _)| (b - c.start_beats).abs() < 1e-6); // the lane's own grid line is there
                // The dark half: the clip before's grid line when they touch, the lane's own bar line when it's there.
                clip_start(window, e0, y, th(i), ax, dpr_px, if joined { None } else if on_bar { None } else { Some(0.3) });
                // Two clips end to end split in the clip's own darker shade, as the Session View's (Leo 2026-12-04,
                // clip-splits option 2: "show for arrangement same here", "yes").
                if joined && e0 >= ax as f64 {
                    let sx = ((e0 * dpr_px).round() / dpr_px) as f32;
                    let (ry, rh) = between_rows(y, th(i));
                    let hair = line::hair(window);
                    window.paint_quad(gpui::fill(crate::kit::bounds(sx - hair, ry, hair, rh), line::seam(theme::c(t.color))));
                }
                if !c.gain.is_empty() {
                    let head = data.heads.lock().unwrap().get(&c.id).copied().unwrap_or(NAME_H);
                    let cx0 = ex(c.start_beats) as f32;
                    let pts: Vec<(f32, f64)> = c.gain.iter().map(|(b, db)| (cx0 + (*b * v.ppb) as f32, *db)).collect();
                    paint_gain(window, (x0, x1), y + head, y + th(i) - 2.0, &pts);
                }
                if let Some(f) = &c.fades {
                    // The fade being dragged shows its new length; handles on the selected clips and the one pointed at.
                    let mut len = f.0;
                    if let Some((_, fade_in, beats)) = ov.fade.as_ref().filter(|d| d.0 == c.id) { len[if *fade_in { 0 } else { 1 }] = *beats; }
                    let handles = ov.sel.contains(&c.id) || ov.hover.as_deref() == Some(c.id.as_str()) || ov.fade.as_ref().is_some_and(|d| d.0 == c.id);
                    let head = data.heads.lock().unwrap().get(&c.id).copied().unwrap_or(NAME_H);
                    let (cx0, cx1) = (ex(c.start_beats) as f32, ex(c.start_beats + c.len_beats) as f32);
                    let mut shapes = f.1.clone();
                    if let Some((_, fade_in, shape)) = ov.bend.as_ref().filter(|d| d.0 == c.id) { shapes[if *fade_in { 0 } else { 1 }] = shape.clone(); }
                    let handles = handles || ov.bend.as_ref().is_some_and(|d| d.0 == c.id);
                    paint_fades(window, (cx0, cx1), (x0, x1), y + head, y + th(i) - 2.0, len.map(|b| (b * v.ppb) as f32), &shapes, handles, handles, c.color.unwrap_or(t.color), head, [c.xfade.is_some(), c.xf_tail]);
                }
                // The crossfade into it, over both clips, with its one shared handle where the curves cross (#849).
                if let Some(xf) = &c.xfade {
                    let mut xf = xf.clone();
                    if let Some((_, shape)) = ov.xbend.as_ref().filter(|d| d.0 == c.id) { xf.shape = shape.clone(); }
                    let before = from + k;
                    let prev = before.checked_sub(1).and_then(|p| t.clips.get(p)).map(|p| p.id.as_str());
                    let lit = |id: Option<&str>| id.is_some_and(|id| ov.sel.contains(id) || ov.hover.as_deref() == Some(id));
                    let handle = lit(Some(c.id.as_str())) || lit(prev) || ov.xbend.as_ref().is_some_and(|d| d.0 == c.id);
                    let head = data.heads.lock().unwrap().get(&c.id).copied().unwrap_or(NAME_H);
                    paint_xfade(window, &|b| ex(b) as f32, (ax, ax + aw), y + head, y + th(i) - 2.0, &xf, handle);
                }
            }
            // Its take lanes when they show: each take dim, the parts the track plays from it lit (canvas.ts highlights).
            for (k, lane) in t.lanes.iter().enumerate().take(rows.lanes_of(i)) {
                let ly = ay + rows.lane_top(i, k) - v.y_px;
                for c in lane.clips.iter().filter(|c| c.start_beats <= right && c.start_beats + c.len_beats >= left) {
                    let ex = |beat: f64| ax as f64 + (beat - left) * v.ppb;
                    let (e0, e1) = (ex(c.start_beats), ex(c.start_beats + c.len_beats));
                    if e1 - e0 < 0.5 { continue; }
                    let (x0, x1) = (e0.max(ax as f64 - 8.0) as f32, e1.min((ax + aw) as f64 + 8.0) as f32);
                    let (cy, ch) = (ly, rows.lane_h());
                    // The parts the track plays, with one "Used" tag per stretch however many pieces it is made of.
                    let mut used: Vec<(f64, f64)> = vec![];
                    for u in t.comp.iter().filter(|u| u.lane == lane.id && u.clip == c.id) {
                        match used.last_mut() { Some(l) if (u.start_beats - l.1).abs() < 1e-6 => l.1 = u.start_beats + u.len_beats, _ => used.push((u.start_beats, u.start_beats + u.len_beats)) }
                    }
                    // A take the track plays from shows its "Used" tags instead of its name (canvas.ts).
                    let unnamed;
                    let shown = if used.is_empty() { c } else { unnamed = project::Clip { name: String::new(), ..c.clone() }; &unnamed };
                    paint_clip(data, &peaks, t.color, false, false, t.midi, shown, x0, cy, x1 - x0, ch, ax, aw, v.ppb, left, &glines, true, false, quiet(&t.id), None, window, cx);
                    let color = c.color.unwrap_or(t.color);
                    // The take's fades and their corner handles (a take edits like a clip: a corner drag fades it).
                    {
                        let mut len = c.fades.as_ref().map_or([0.0, 0.0], |f| f.0);
                        if let Some((_, fade_in, beats)) = ov.fade.as_ref().filter(|d| d.0 == c.id) { len[if *fade_in { 0 } else { 1 }] = *beats; }
                        let shapes = c.fades.as_ref().map_or([project::Shape::Lin, project::Shape::Lin], |f| f.1.clone());
                        let head = NAME_H;
                        let (cx0, cx1) = (ex(c.start_beats) as f32, ex(c.start_beats + c.len_beats) as f32);
                        paint_fades(window, (cx0, cx1), (x0, x1), ly + head, ly + rows.lane_h() - 2.0, len.map(|b| (b * v.ppb) as f32), &shapes, true, false, color, head, [false, false]); // a take's fades bend by their corners only: a diamond there couldn't be grabbed
                    }
                    for (a, b) in used {
                        let (u0, u1) = (x_of(a).max(x0), x_of(b).min(x1));
                        if u1 > u0 { window.paint_quad(fill(rect(u0, cy, u1 - u0, ch), Hsla { a: 0.3, ..hex(color) })); }
                        // A dark chip with a green dot (canvas.ts highlights): "● Used".
                        let hx = x_of(a).max(x0) + 4.0;
                        let tw = text_width(window, "Used", theme::T_MICRO) + 20.0;
                        if u1 - u0 >= tw + 8.0 {
                            window.paint_quad(quad(rect(hx, cy + 2.0, tw, 15.0), Corners::all(px(theme::R2)), Hsla { a: 0.85, ..hex(theme::PAGE) }, Edges::default(), transparent_black(), BorderStyle::default()));
                            window.paint_quad(quad(rect(hx + 5.0, cy + 6.5, 6.0, 6.0), Corners::all(theme::round(6.0)), hex(theme::LEVEL), Edges::default(), transparent_black(), BorderStyle::default()));
                            text(window, cx, "Used", hx + 15.0, cy + 2.0 + (15.0 - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, hex(theme::FG));
                        }
                    }
                }
            }
            // What the track plays from its takes (model.ts compPieces), named by its take, as the web draws it.
            for k in &t.comp {
                if k.start_beats > right || k.start_beats + k.len_beats < left { continue; }
                let Some(take) = t.lanes.iter().find(|l| l.id == k.lane).and_then(|l| l.clips.iter().find(|c| c.id == k.clip)) else { continue };
                let ex = |beat: f64| ax as f64 + (beat - left) * v.ppb;
                let (e0, e1) = (ex(k.start_beats), ex(k.start_beats + k.len_beats));
                if e1 - e0 < 0.5 { continue; }
                let (x0, x1) = (e0.max(ax as f64 - 8.0) as f32, e1.min((ax + aw) as f64 + 8.0) as f32);
                let c = project::Clip { id: k.key.clone(), name: k.name.clone(), start_beats: k.start_beats, len_beats: k.len_beats, hash: take.hash.clone(), notes: vec![], vel: vec![], note_keys: vec![], pitch: (0, 0), repeats: vec![], color: take.color, mute: take.mute, lock: false, fades: None, gain: vec![], xfade: None, xf_tail: false };
                paint_clip(data, &peaks, t.color, ov.sel.contains(&c.id), false, t.midi, &c, x0, y, x1 - x0, th(i), ax, aw, v.ppb, left, &glines, false, false, quiet(&t.id), sel_on(i), window, cx);
            }
        }
        // Tracks a launched clip plays over: their arrangement clips grey out until Back to Arrangement.
        if let Some(l) = &ov.launcher {
            for &i in l.over.iter().filter(|i| (first..last).contains(*i)) {
                let y = top(i);
                window.paint_quad(fill(rect(ax, y, aw, th(i)), hex(theme::VEIL)));
            }
        }
        // A range on a take lane (comping), faint light blue.
        if let Some((ti, k, s0, e0)) = ov.take_sel.filter(|(ti, k, _, _)| (first..last).contains(ti) && *k < rows.lanes_of(*ti)) {
            let ly = ay + rows.lane_top(ti, k) - v.y_px;
            let (x0, x1) = (x_of(s0).max(ax - 1.0), x_of(e0).min(ax + aw + 1.0));
            window.paint_quad(fill(rect(x0, ly, (x1 - x0).max(1.0), rows.lane_h() - 1.0), Hsla { a: 0.3, ..hex(theme::SEL_TIME) }));
        }
        // A take recording: red from where it started to the playhead (the web's recordingDraw).
        if let Some((i, s0)) = ov.recording.filter(|(i, _)| (first..last).contains(i)) {
            let (x0, x1) = (x_of(s0).max(ax - 1.0), x_of(v.playhead).min(ax + aw + 1.0));
            if x1 > x0 {
                let y = top(i);
                window.paint_quad(fill(rect(x0, y, x1 - x0, th(i)), Hsla { a: 0.3, ..hex(theme::DANGER) }));
                window.paint_quad(fill(rect(x0, y, x1 - x0, 2.0), hex(theme::DANGER)));
                // Its waveform as it comes in (motion rec 26): each pixel column the loudest peak under it.
                if let Some((b0, b1, p)) = ov.rec_wave.as_ref().filter(|(b0, b1, p)| b1 > b0 && !p.is_empty()) {
                    let (xa, xb) = (x_of(*b0), x_of(*b1));
                    let (mid, half) = (y + th(i) / 2.0 + 1.0, (th(i) - 8.0).max(2.0) / 2.0);
                    let ink = hex(theme::DANGER);
                    let per = (xb - xa) / p.len() as f32;
                    let mut x = xa.max(ax).floor();
                    while x < xb.min(ax + aw) {
                        let (k0, k1) = (((x - xa) / per).floor().max(0.0) as usize, (((x + 1.0 - xa) / per).ceil() as usize).min(p.len()));
                        let v = p[k0.min(p.len() - 1)..k1.max(k0 + 1).min(p.len())].iter().copied().max().unwrap_or(0) as f32 / 255.0;
                        let h = (half * v).max(0.5);
                        window.paint_quad(fill(rect(x, mid - h, 1.0, h * 2.0), ink));
                        x += 1.0;
                    }
                }
            }
        }
        // Strip Silence's preview: dark where audio goes, an outline round each stretch that stays (web canvas.ts).
        for &(i, s0, e0, keep) in ov.strip.iter().filter(|(i, ..)| (first..last).contains(i)) {
            let (x0, x1) = (x_of(s0).round(), x_of(e0).round().max(x_of(s0).round() + 1.0));
            if x1 < ax - 1.0 || x0 > ax + aw + 1.0 { continue; }
            let y = top(i) + 3.0;
            if keep { outline(window, x0, y, x1 - x0, th(i) - 7.0, Hsla { a: 0.9, ..hex(theme::WHITE) }); }
            else { window.paint_quad(fill(rect(x0, y, x1 - x0, th(i) - 7.0), Hsla { a: 0.6, ..hex(theme::EDGE) })); }
        }
        // Quantize Audio's preview: a yellow line at each hit, and a dark line from it to where it goes (web canvas.ts).
        if let Some((qrows, mv)) = &ov.quant {
            for &i in qrows.iter().filter(|i| (first..last).contains(*i)) {
                let y = top(i);
                for &(from, to) in mv {
                    let (xf, xt) = (x_of(from).round(), x_of(to).round());
                    if xf.max(xt) < ax || xf.min(xt) > ax + aw { continue; }
                    window.paint_quad(fill(rect(xf, y + 2.0, 1.0, th(i) - 5.0), hex(theme::WARNING)));
                    if xt == xf { continue; }
                    window.paint_quad(fill(rect(xt, y + 2.0, 1.0, th(i) - 5.0), hex(theme::EDGE)));
                    window.paint_quad(fill(rect(xf.min(xt), y + (th(i) - 1.0) / 2.0, (xf - xt).abs() + 1.0, 1.0), hex(theme::EDGE)));
                }
            }
        }
        if let Some((b, i)) = ov.insert.filter(|(_, i)| (first..last).contains(i)) {
            let y = top(i);
            // Over a selected clip (light blue) the line is dark, as the grid lines there are (web placeMark `lit`).
            let lit = tracks[i].clips.iter().any(|c| ov.sel.contains(&c.id) && b >= c.start_beats && b < c.start_beats + c.len_beats);
            // In the grid's slot (the point before the place, snapped as the grid is), so on a bar or beat it covers that line
            // instead of sitting beside it (Leo 2026-12-04, "should be exactly on timeline line (instad) not nearby").
            window.paint_quad(fill(rect(on_px(x_of(b)) - 1.0, y, 1.0, th(i) - 1.0), Hsla { a: ov.insert_alpha, ..if lit { hex(theme::PAGE) } else { hex(theme::INSERT) } }));
        }
        // The line between tracks (Leo 2026-12-02: a device pixel at half strength, "black one is too harsh", then
        // debossed), once, over the lanes and the clips alike, so it runs unbroken along the row.
        for i in first..last {
            if rows.hidden(i) { continue; }
            row_line(window, ax, aw, top(i) + th(i));
        }
        // A selected clip keeps its colors; its track's lane is lit (above); the drag's ghosts.
        let accent = hex(theme::ACCENT);
        for &(ti, start, len) in &ov.ghosts {
            if ti >= tracks.len() {
                continue;
            }
            let y = top(ti);
            let (gx, gw) = (x_of(start), (len * v.ppb) as f32);
            window.paint_quad(fill(rect(gx, y, gw, th(ti)), ghost_fill(tracks[ti].color)));
            hairline_box(window, gx, y, gw, th(ti), accent);
        }
        if let Some((ti, k, start, len)) = ov.take_ghost.filter(|g| (first..last).contains(&g.0)) {
            let (gy, gh) = match k { Some(k) => (ay + rows.lane_top(ti, k) - v.y_px, rows.lane_h()), None => (top(ti), th(ti)) };
            let (gx, gw) = (x_of(start), (len * v.ppb) as f32);
            window.paint_quad(fill(rect(gx, gy, gw, gh), ghost_fill(tracks[ti].color)));
            hairline_box(window, gx, gy, gw, gh, accent);
        }
        if let Some(ry) = ov.reorder {
            let y = ay + ry - v.y_px;
            window.paint_quad(fill(rect(ox, y - 1.0, header_w() + (aw + v.launch_w), 2.0), accent));
        }
        lanes::paint::paint(window, &ov.lanes, &lanes::Geo::new(v.x_beats, v.y_px, v.ppb, data.rows.clone()), (ax, ay, aw, ah), false); // automation lanes over the clips
        // No line down the tracks where a section starts (Leo 2026-12-02, "what is this white line": removed; the
        // sections strip shows where each starts).
        // The loop while on: a dark line down the tracks at each end, no tint (canvas.ts, as in Live).
        if ov.looped.heard() {
            let bottom = (ay + data.rows.total() - v.y_px).min(ay + ah);
            for x in [x_of(ov.looped.s).round(), x_of(ov.looped.e).round() - 1.0] {
                window.paint_quad(fill(rect(x, ay, 1.0, (bottom - ay).max(0.0)), Hsla { a: 0.9, ..hex(theme::EDGE) }));
            }
        }
        // Punch In/Out while on: a red line down the tracks at each end (Pro Tools' red punch markers).
        if let Some((s0, e0)) = ov.punch {
            let bottom = (ay + data.rows.total() - v.y_px).min(ay + ah);
            for x in [x_of(s0).round(), x_of(e0).round() - 1.0] {
                window.paint_quad(fill(rect(x, ay, 1.0, (bottom - ay).max(0.0)), Hsla { a: 0.7, ..hex(theme::DANGER) }));
            }
        }
        // A dragged edge snapped to something (motion rec 30, as Logic's and Figma's guides): a line down the tracks there.
        if let Some(b) = ov.snap_line {
            let bottom = (ay + data.rows.total() - v.y_px).min(ay + ah);
            window.paint_quad(fill(rect(x_of(b).round(), ay, 1.0, (bottom - ay).max(0.0)), accent));
        }
    });

    // The tracks' canvas, zebra and grid on a band with no clips (the returns, Main): one grid down the whole
    // arrangement, nothing to drop there (Leo 2026-12-04, "should be same grid on main", "and on returns").
    let grid_band = |window: &mut Window, y: f32, h: f32| {
        window.paint_quad(fill(rect(ax, y, aw, h), hex(theme::FILL_2_TWICE_SOLID)));
        let bar_step = bar_step(&bars, ppb);
        for (b0, b1) in zebra(&bars.bar_lines(left, right), bar_step, right) { let (x0, x1) = (x_of(b0), x_of(b1)); window.paint_quad(fill(rect(x0, y, x1 - x0, h), theme::c(theme::ZEBRA))); }
        let (gy, gh) = between_rows(y, h);
        for &(b, bar) in glines.iter() { line::grid_v(window, on_px(x_of(b)), gy, gh, if bar { line::Grid::Bar } else { line::Grid::Beat }); }
    };
    // The returns' lanes, pinned above Main: no clips, the tracks' grid, a row line under each.
    if !rets.is_empty() {
        let rh = rows.ret_h();
        window.with_content_mask(Some(ContentMask { bounds: rect(ax, ret_y(0) - 1.0, aw, rets.len() as f32 * rh + 1.0) }), |window| {
            for k in 0..rets.len() { grid_band(window, ret_y(k), rh); }
            hgroove(window, ax, ret_y(0) - 1.0, aw); // D6: the block's top
            for k in 1..rets.len() { row_line(window, ax, aw, ret_y(k)); }
        });
    }
    // Main's lane: no clips, the playhead through it.
    window.with_content_mask(Some(ContentMask { bounds: rect(ax, main_y - 1.0, aw, main_block + 1.0) }), |window| {
        // The tracks' canvas and grid, not the page: no bright band between the tracks and Main (Leo 2026-12-04,
        // "less visible hole", "should be same grid on main").
        grid_band(window, main_y, main_h);
        if main_block > main_h { window.paint_quad(fill(rect(ax, main_y + main_h, aw, main_block - main_h), hex(theme::FILL_2_TWICE_SOLID))); }
        // Under Main: a line only over its own automation lanes. Nothing where Main sits on the Detail View's edge
        // (that edge is the line there), nor over the empty space under a short project, which is Main's own color
        // (Leo 2026-12-03, "black line under main i think its a bug", then "black line under main looks like a bug").
        if line_under_main(rows.main_autos()) { hgroove(window, ax, main_y + main_h - 1.0, aw); }
        for k in 0..rows.main_autos() { window.paint_quad(fill(rect(ax, main_y + rows.main_auto_top(k) + rows.auto_h() - 1.0, aw, 1.0), hex(theme::EDGE))); }
        hgroove(window, ax, main_y - 1.0, aw); // D6: the block's top, or the line under the last return
        lanes::paint::paint(window, &ov.lanes, &lanes::Geo::new(v.x_beats, v.y_px, v.ppb, data.rows.clone()), (ax, ay, aw, ah), true); // Main's automation lanes
    });

    // Ruler, as the old app's canvas.ts drawRuler: the sections strip, the bar numbers lighter (fill-3) and the play
    // strip with the bars' lines through it, as in Live (Leo 2026-10-28).
    window.paint_quad(fill(rect(ox, oy, w, RULER_H), hex(theme::FILL_2_SOLID)));
    window.with_content_mask(Some(ContentMask { bounds: rect(ax, oy, aw, RULER_H) }), |window| {
        use crate::looping::{BARS_END, MARKERS_H};
        window.paint_quad(fill(rect(ax, oy + MARKERS_H, aw, BARS_END - MARKERS_H), hex(theme::FILL_3_SOLID)));
        // No play strip under it any more: the bar row carries the loop brace (Leo 2026-12-03, one row like the time ruler).
        let marks = ruler_marks(ov, left, right, v.ppb, data.project.bpm);
        window.paint_quad(fill(rect(ax, oy + RULER_H - 1.0, aw, 1.0), hex(theme::EDGE)));
        if let Some((s0, e0, _)) = &ov.range {
            // The selected time on the bar numbers, as the web's ruler shows it.
            let (x0, x1) = (x_of(*s0).max(ax - 1.0), x_of(*e0).min(ax + aw + 1.0));
            window.paint_quad(fill(rect(x0, oy + BARS_END - 9.0, (x1 - x0).max(1.0), 8.0), Hsla { a: 0.5, ..hex(theme::SEL_TIME) }));
        }
        if let Some((s0, e0, _)) = &ov.range {
            // The ends of the selected time as small blue flags at the top of the bar numbers; they drag (Pro Tools' markers).
            for (t, dir) in [(*s0, 1.0f32), (*e0, -1.0)] {
                let x = x_of(t).round() - if dir < 0.0 { 1.0 } else { 0.0 };
                if x < ax - 8.0 || x > ax + aw + 8.0 { continue; }
                window.paint_quad(fill(rect(x, oy + crate::looping::MARKERS_H, 1.0, BARS_END - crate::looping::MARKERS_H), hex(theme::ACCENT)));
                for k in 0..7 { // the triangle at the top, a row at a time
                    let w = 7.0 - k as f32;
                    window.paint_quad(fill(rect(if dir > 0.0 { x } else { x + 1.0 - w }, oy + crate::looping::MARKERS_H + k as f32, w, 1.0), hex(theme::ACCENT)));
                }
            }
        }
        // Bar numbers as Live writes them (Leo 2026-12-02, R7 on the lab's ruler options): a numbered place gets a line
        // the numbers' strip high and its number beside it, small (N5), bars bright and beats (1.2, 1.3) quieter; other
        // bars a short notch at the foot. Beats and sixteenths get numbers only when the zoom has room for them.
        let notch_foot = oy + RULER_H - 1.0 - LOOP_STRIP_H; // the brace's top
        // Where the numbers are written: no notch crosses them (Leo 2026-12-10, "overlay lines": the beat notches ran
        // through the digits).
        let words: Vec<(f32, f32)> = marks.iter().filter_map(|m| m.label.as_ref().map(|l| {
            let x = on_px(x_of(m.beat)).round() + 4.0;
            (x, x + text_width(window, l.split(' ').next().unwrap_or(l), theme::T_XS))
        })).collect();
        for m in &marks {
            let x = on_px(x_of(m.beat)); // the lanes' grid snaps to device pixels the same way
            let xr = x.round();
            if let Some(label) = &m.label {
                let bar = m.tick == crate::ruler::Tick::Bar;
                crate::kit::line::tick_v(window, x, oy + MARKERS_H, BARS_END - MARKERS_H, hex(if bar { theme::RULER_TICK } else { theme::FILL_2_SOLID }));
                // The number only (the time goes to the time ruler under it).
                let label = label.split(' ').next().unwrap_or(label);
                text(window, cx, label, xr + 4.0, oy + MARKERS_H + 2.0, theme::T_XS, hex(if bar { theme::RULER_TEXT } else { theme::FG_2 }));
            } else if m.tick == crate::ruler::Tick::Bar && clear_of(&words, x) {
                crate::kit::line::tick_v(window, x, notch_foot - 6.0, 6.0, hex(theme::FILL_2_SOLID));
            }
        }
        // The grid's lines as notches standing on the loop brace's strip, so they show over a loop too and the loop's
        // ends read against them (Leo 2026-12-08: the beat notches sat under the brace and the grid looked missing).
        for &(b, bar) in glines.iter() {
            if bar { continue; } // bars have their line or notch above
            let x = on_px(x_of(b));
            if !clear_of(&words, x) { continue; }
            crate::kit::line::tick_v(window, x, notch_foot - 3.0, 3.0, hex(theme::FILL_2_SOLID));
        }
        // The loop brace over the bar lines' feet, under the numbers (drawn after the lines so they don't cut it).
        if ov.looped.has() {
            paint_brace(window, &ov.looped, ov.brace, x_of(ov.looped.s), x_of(ov.looped.e), oy);
        }
        // The punch range: a red bar along the ruler's bottom edge.
        if let Some((s0, e0)) = ov.punch {
            let (a, b) = (x_of(s0).round(), x_of(e0).round());
            window.paint_quad(fill(rect(a, oy + RULER_H - 3.0, (b - a).max(1.0), 2.0), hex(theme::DANGER)));
        }
        // The time ruler is at the foot of the tracks now (`paint_time_foot`); a picture's timecode stays here.
        paint_sections(window, cx, &ov.sections, &ov.pills, |b| x_of(b), ax, aw, oy);
        // The picture's cut marks show only on the picture's row as short ticks (Leo 2026-12-02, K5 on the lab's ruler
        // options: "dont like this yellow lines"), not down the ruler.
        if let Some(p) = &ov.picture { draw_picture::paint_ruler_tc(window, cx, p, ox, ax, ax + aw, oy); }
        // Dropouts (canvas.ts): a yellow line down the play strip with a small peak at its foot, to play the spot again.
        for &d in ov.drops.iter().filter(|d| **d >= left && **d <= right) {
            let x = x_of(d).round();
            window.paint_quad(fill(rect(x, oy + MARKERS_H, 1.0, RULER_H - 1.0 - MARKERS_H), hex(theme::WARNING)));
            let mut pb = gpui::PathBuilder::fill();
            pb.move_to(gpui::point(px(x - 3.0), px(oy + RULER_H - 1.0)));
            pb.line_to(gpui::point(px(x + 4.0), px(oy + RULER_H - 1.0)));
            pb.line_to(gpui::point(px(x + 0.5), px(oy + RULER_H - 6.0)));
            pb.close();
            if let Ok(p) = pb.build() { window.paint_path(p, hex(theme::WARNING)); }
        }
    });

    // Headers
    // The line under each track header sits where the lanes' row line does (`row_line`: dark half the row's last device
    // pixel, light half the next one's first), drawn after every header and the drop area, so neither covers its light
    // half (Leo 2026-12-04, pin 114: "why lines are not aligned here perfectly?").
    let mut head_lines: Vec<f32> = vec![];
    // The headers' boxes hover and stay pressed while held (kit::hot, states audit 1a, 2a).
    crate::kit::hot::frame("timeline");
    window.with_content_mask(Some(ContentMask { bounds: rect(ox, ay, header_w(), ah_tr) }), |window| {
        for i in first..last {
            if rows.hidden(i) { continue; } // inside a closed group
            let t = &tracks[i];
            let y = top(i);
            let head = ov.heads.get(&t.id).cloned().unwrap_or_default();
            let (vol, pan) = ov.mix.get(&t.id).copied().unwrap_or((0.0, 0.0));
            let none: Vec<crate::inserts::Line> = vec![];
            let auto = ov.lanes.row(i).map(|r| (r, ov.modes.get(&t.id).map_or("Read", String::as_str)));
            let hin = draw_header::HeadIn {
                head: &head, vol, pan, meter: ov.meters.get(&t.id).copied().unwrap_or_default(),
                inserts: ov.inserts.get(&t.id).unwrap_or(&none), tail: ov.tails.get(&t.id).unwrap_or(&none),
                auto, drop: ov.ins_drop.as_ref().filter(|(k, _)| k == &t.id).map(|(_, p)| *p), pick_end: ov.ins_pick_end.as_deref() == Some(t.id.as_str()), swap: ov.ins_swap.as_ref().filter(|(k, _)| k == &t.id).map(|(_, u)| u.as_str()), takes_open: rows.lanes_of(i) > 0,
                group_open: !tracks.get(i + 1).is_some_and(|m| m.parents.contains(&t.id) && rows.hidden(i + 1)),
                chat: ov.chats.get(&t.id).copied().unwrap_or((0, false)), map: ov.map.as_deref(),
                picked: ov.box_picked.as_ref().filter(|(k, _)| k == &t.id).map(|(_, p)| *p),
                automated: (ov.automated.contains(&format!("vol:{}", t.id)), ov.automated.contains(&format!("pan:{}", t.id))),
                washes: [ov.box_washes.get(&format!("vol:{}", t.id)).cloned(), ov.box_washes.get(&format!("pan:{}", t.id)).cloned()],
            };
            let painted = draw_header::paint_track(window, cx, t, &hin, ox, y, th(i));
            head_lines.push(y + th(i)); // D1, drawn after the drop area
            data.painted.lock().unwrap().insert(t.id.clone(), painted);
            for (k, lane) in t.lanes.iter().enumerate().take(rows.lanes_of(i)) {
                // A take lane's header: who recorded it in their color's dot, its name and theirs.
                let ly = ay + rows.lane_top(i, k) - v.y_px;
                let lh = rows.lane_h();
                window.paint_quad(fill(rect(ox, ly, header_w(), lh), hex(theme::FILL_2_SOLID)));
                window.paint_quad(fill(rect(ox, ly, 3.0, lh), hex(t.color)));
                window.paint_quad(fill(rect(ox, ly + lh - 1.0, header_w(), 1.0), hex(theme::EDGE)));
                // Play: hear this take throughout instead of the comp (blue while on).
                let p = super::TAKE_PLAY_BTN;
                let on = ov.audition == Some((i, k));
                window.paint_quad(quad(rect(ox + p.0, ly + p.1, p.2, p.3), Corners::all(px(theme::R2)), hex(if on { theme::ACCENT } else { theme::FILL_3_SOLID }), Edges::default(), transparent_black(), BorderStyle::default()));
                tri(window, ox + p.0 + 7.0, ly + p.1 + p.3 / 2.0 - 4.0, 8.0, hex(theme::FG));
                let dot = rect(ox + 38.0, ly + lh / 2.0 - 4.0, 8.0, 8.0);
                window.paint_quad(quad(dot, Corners::all(theme::round(8.0)), hex(person_color(&lane.by)), Edges::default(), transparent_black(), BorderStyle::default()));
                let name = if lane.by.is_empty() { lane.name.clone() } else { format!("{} · {}", lane.name, lane.by) };
                text(window, cx, &name, ox + 52.0, ly + lh / 2.0 - 7.0, T_XS, hex(theme::FG));
                // Pro Tools' up arrow on a playlist lane: the range selected on this take (or all of it) plays on the track.
                let b = super::take_copy_btn();
                window.paint_quad(quad(rect(ox + b.0, ly + b.1, b.2, b.3), Corners::all(px(theme::R2)), hex(theme::FILL_3_SOLID), Edges::default(), transparent_black(), BorderStyle::default()));
                let w = text_width(window, "Copy to Main", T_XS);
                text(window, cx, "Copy to Main", ox + b.0 + (b.2 - w) / 2.0, ly + b.1 + 3.0, T_XS, hex(theme::FG));
            }
            // Automation lanes in their own rows: name, Read, Off and Hide (the lines are drawn with the lanes' frame).
            for r in ov.lanes.rows.iter().filter(|r| r.ti == i && r.own.is_some()) {
                let ly = ay + rows.auto_top(i, r.own.unwrap_or(0)) - v.y_px;
                let lh = rows.auto_h();
                lanes::paint::own_header(window, cx, r, ox, ly, header_w(), lh, hex(t.color));
                window.paint_quad(fill(rect(ox, ly + lh - 1.0, header_w(), 1.0), hex(theme::EDGE)));
            }
        }
    });
    // The drop area's quiet words in the header column (Live's "Drop Files and Devices Here").
    // Under the headers it takes the headers' own fill, not the page: no bright hole (Leo 2026-12-04, "less visible
    // hole", "i talked about this new drop files section").
    if let Some((y, h)) = dz { window.paint_quad(fill(rect(ox, y, header_w(), h), hex(theme::FILL_2_SOLID))); }
    if let Some((y, h)) = dz.filter(|d| d.1 >= theme::T_XS + theme::SPACE_SECTION) {
        let tw = text_width(window, super::DROP_WORDS, T_XS);
        window.with_content_mask(Some(ContentMask { bounds: rect(ox, y, header_w(), h) }), |window| {
            text(window, cx, super::DROP_WORDS, ox + ((header_w() - tw) / 2.0).max(theme::SPACE_GAP), y + (h - T_XS - 4.0) / 2.0, T_XS, hex(theme::FG_3));
        });
    }
    window.with_content_mask(Some(ContentMask { bounds: rect(ox, ay, header_w(), ah_tr) }), |window| {
        for at in &head_lines { row_line(window, ox, header_w(), *at); }
    });
    // The returns' headers, pinned above Main: track headers with their letter (A, B), no Output or Input.
    if !rets.is_empty() {
        let rh = rows.ret_h();
        window.with_content_mask(Some(ContentMask { bounds: rect(ox, ret_y(0) - 1.0, header_w(), rets.len() as f32 * rh + 1.0) }), |window| {
            let none: Vec<crate::inserts::Line> = vec![];
            for (k, t) in rets.iter().enumerate() {
                let y = ret_y(k);
                let head = ov.heads.get(&t.id).cloned().unwrap_or_default();
                let (vol, pan) = ov.mix.get(&t.id).copied().unwrap_or((0.0, 0.0));
                let hin = draw_header::HeadIn {
                    head: &head, vol, pan, meter: ov.meters.get(&t.id).copied().unwrap_or_default(),
                    inserts: ov.inserts.get(&t.id).unwrap_or(&none), tail: &none, auto: None,
                    drop: ov.ins_drop.as_ref().filter(|(key, _)| key == &t.id).map(|(_, p)| *p), pick_end: ov.ins_pick_end.as_deref() == Some(t.id.as_str()), swap: ov.ins_swap.as_ref().filter(|(key, _)| key == &t.id).map(|(_, u)| u.as_str()), takes_open: false, group_open: true,
                    chat: (0, false), map: ov.map.as_deref(),
                    picked: ov.box_picked.as_ref().filter(|(key, _)| key == &t.id).map(|(_, p)| *p),
                    automated: (ov.automated.contains(&format!("vol:{}", t.id)), ov.automated.contains(&format!("pan:{}", t.id))),
                washes: [ov.box_washes.get(&format!("vol:{}", t.id)).cloned(), ov.box_washes.get(&format!("pan:{}", t.id)).cloned()],
                };
                let painted = draw_header::paint_track(window, cx, t, &hin, ox, y, rh);
                data.painted.lock().unwrap().insert(t.id.clone(), painted);
                if k > 0 { hgroove(window, ox, y - 1.0, header_w()); }
            }
            hgroove(window, ox, ret_y(0) - 1.0, header_w()); // D6: the block's top
        });
    }
    // Main's header (Headers.tsx MasterRow): a white strip, its name, the volume knob.
    window.with_content_mask(Some(ContentMask { bounds: rect(ox, main_y - 1.0, header_w(), main_block + 1.0) }), |window| {
        let y = main_y;
        let none: Vec<crate::inserts::Line> = vec![];
        let head = crate::header::Head::default();
        let auto = ov.lanes.row(lanes::geo::MAIN).map(|r| (r, ov.modes.get(crate::mixer::MAIN_ID).map_or("Read", String::as_str)));
        let hin = draw_header::HeadIn {
            head: &head, vol: ov.mix.get(crate::mixer::MAIN_ID).map_or(0.0, |m| m.0), pan: 0.0, meter: ov.main_meter,
            inserts: ov.inserts.get(crate::mixer::MAIN_ID).unwrap_or(&none), tail: &none, auto,
            drop: ov.ins_drop.as_ref().filter(|(k, _)| k == crate::mixer::MAIN_ID).map(|(_, p)| *p), pick_end: ov.ins_pick_end.as_deref() == Some(crate::mixer::MAIN_ID), swap: ov.ins_swap.as_ref().filter(|(k, _)| k == crate::mixer::MAIN_ID).map(|(_, u)| u.as_str()), takes_open: false, group_open: true, chat: (0, false), map: ov.map.as_deref(),
            picked: ov.box_picked.as_ref().filter(|(k, _)| k == crate::mixer::MAIN_ID).map(|(_, p)| *p),
            automated: (ov.automated.contains(&format!("vol:{}", crate::mixer::MAIN_ID)), false),
            washes: [ov.box_washes.get(&format!("vol:{}", crate::mixer::MAIN_ID)).cloned(), None],
        };
        let painted = draw_header::paint_main(window, cx, &hin, ov.checks, ov.cue_mode, ov.loud, ox, y, main_h);
        data.painted.lock().unwrap().insert(crate::mixer::MAIN_ID.to_string(), painted);
        if line_under_main(rows.main_autos()) { hgroove(window, ox, y + main_h - 1.0, header_w()); }
        hgroove(window, ox, y - 1.0, header_w()); // D6: the block's top, or the line under the last return
        // Its automation: the lane's picker, and the lanes in their own rows under it (name, Read, Off, Hide).
        for r in ov.lanes.rows.iter().filter(|r| r.ti == lanes::geo::MAIN && r.own.is_some()) {
            let ly = y + rows.main_auto_top(r.own.unwrap_or(0));
            lanes::paint::own_header(window, cx, r, ox, ly, header_w(), rows.auto_h(), hex(theme::FG));
            hgroove(window, ox, ly + rows.auto_h() - 1.0, header_w());
        }
    });
    // Corner above the headers. No line between the heads and the lanes anywhere: the grounds part them (Leo 2026-12-04, pins 96-98).
    window.paint_quad(fill(rect(ox, oy, header_w(), RULER_H), hex(theme::FILL_2_SOLID)));
    // No line at the corner's foot: the corner and the first header share one fill (Leo 2026-12-04, pin 113: "maybe without
    // this line?").
    if !ov.launcher.as_ref().is_some_and(|l| l.back) { super::timeline::timeline_inserts::paint_corner(window, cx, tracks.len(), ov.auto_show, ov.video, ox, oy); }
    if let Some(l) = &ov.launcher {
        if l.back {
            // Back to Arrangement over the headers (Launcher.tsx), in amber like Live's.
            let b = rect(ox + 6.0, oy + 4.0, header_w() - 12.0, RULER_H - 8.0);
            window.paint_quad(quad(b, Corners::all(px(theme::R2)), hex(theme::FILL_3_SOLID), Edges::default(), transparent_black(), BorderStyle::default()));
            window.paint_quad(quad(rect(ox + 13.0, oy + RULER_H / 2.0 - 3.0, 6.0, 6.0), Corners::all(theme::round(6.0)), hex(theme::WARNING), Edges::default(), transparent_black(), BorderStyle::default()));
            text(window, cx, "Back to Arrangement", ox + 25.0, oy + 7.0, T_XS, hex(theme::FG));
        }
        paint_launcher(l, tracks, rows, v, ox, oy, ah_tr, first, last, window, cx);
    }
    if let Some(p) = &ov.notes { draw_notes::paint_note_locks(window, p, v, ox, oy, oy + v.top(), w, h); }
    let pic_h = ov.picture.as_ref().map_or(0.0, |p| p.h);
    if let Some(p) = &ov.picture {
        // The picture's lane takes the tracks' bar lines (Leo 2026-12-05, the filmstrip on the design system).
        let aw = (w - v.lanes_x()).max(0.0);
        let dpr_px = window.scale_factor().max(1.0) as f64;
        let bar_xs: Vec<f32> = glines.iter().filter(|(b, bar)| *bar && *b >= v.x_beats && *b <= v.x_beats + aw as f64 / v.ppb)
            .map(|(b, _)| { let x = ox + v.lanes_x() + ((b - v.x_beats) * v.ppb) as f32; ((x as f64 * dpr_px).round() / dpr_px) as f32 }).collect();
        draw_picture::paint_picture(window, cx, p, v, ox, oy + RULER_H, w, &bar_xs);
    }
    if let Some(t) = &ov.tempo {
        if t.strip.is_some() { paint_sigs(window, cx, t, v, ox, oy + RULER_H + pic_h, w); }
        if let Some(a) = t.area { paint_song_tempo(window, cx, t, v, ox, oy, a, w); }
    }
    if let Some(p) = &ov.notes { draw_notes::paint_notes(window, cx, p, v, ox, oy + RULER_H + p.y, w); }

    // Comment pins: the author's dot at its start on its track, or on the ruler.
    let mask = rect(ax, oy, aw, h);
    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
        for d in &ov.pins {
            let x = x_of(d.beat) + d.dx;
            let y = match d.row {
                Some(r) if (first..last).contains(&r) => top(r) + 3.0,
                Some(_) => continue,
                None => oy + RULER_H - PIN_R * 2.0 - 3.0,
            };
            if x + PIN_R * 2.0 < ax || x > ax + aw { continue; }
            let col = Hsla { a: if d.resolved { 0.4 } else { 1.0 }, ..hex(d.color) };
            let ring = if d.open { Edges::all(theme::sp(0.5)) } else { Edges::default() };
            window.paint_quad(quad(rect(x, y, PIN_R * 2.0, PIN_R * 2.0), Corners::all(theme::round(PIN_R * 2.0)), col, ring, hex(theme::WHITE), BorderStyle::default()));
        }
        // Render with Plug-in's Preview: a line over the clip where it plays.
        if let Some((r, beat)) = ov.proc_at && (first..last).contains(&r) {
            let x = x_of(beat).round();
            if x >= ax && x <= ax + aw { window.paint_quad(fill(rect(x, top(r), theme::LINE_W, th(r)), hex(theme::WARNING))); }
        }
        // An agent's run that just came in (motion rec 3): its bars on their rows washed in its color, fading out.
        for (b0, b1, row, name, a) in &ov.flashes {
            if !(first..last).contains(row) { continue; }
            let (x0, x1) = (x_of(*b0).max(ax), x_of(*b1).min(ax + aw));
            if x1 <= x0 { continue; }
            wash(window, rect(x0, top(*row), x1 - x0, th(*row)), name, *a, 0.0); // lifted first: shows on a clip of the agent's own hue
            // The row line's light half on top would stay white against the lifted clip (Leo 2026-12-05 pin: "white lines
            // back too harsh?", "yes" to washing it too): it takes the agent's color at the same strength, then fades back.
            window.paint_quad(fill(rect(x0, top(*row), x1 - x0, theme::LINE_W / 2.0), Hsla { a: *a, ..hex(person_color(name)) }));
        }
        // Agents' cursors: a line in the agent's color down its track's row, its initial on a tag at the top.
        for (beat, row, name) in &ov.agents {
            let x = x_of(*beat).round();
            if x + AGENT_TAG < ax || x > ax + aw { continue; }
            let col = hex(person_color(name));
            let (y, hgt) = match row { Some(r) if (first..last).contains(r) => (top(*r), th(*r)), Some(_) => continue, None => (ay, ah_tr) };
            window.paint_quad(fill(rect(x, y, theme::LINE_W, hgt), col));
            window.paint_quad(quad(rect(x, y, AGENT_TAG, AGENT_TAG), Corners::all(theme::round(2.0)), col, Edges::default(), transparent_black(), BorderStyle::default()));
            let initial = editor_core::pins::initial(name);
            let tw = text_width(window, &initial, theme::T_MICRO);
            text(window, cx, &initial, x + (AGENT_TAG - tw) * 0.5, y + (AGENT_TAG - theme::T_MICRO - 4.0) * 0.5, theme::T_MICRO, hex(theme::WHITE));
        }
    });

    // My playhead, last, over everything the canvas draws (Leo 2026-12-03, "timeline white thing should be over
    // everything"): its triangle under the sections strip (7 x 5, T2 on the lab) and one line down the bar numbers,
    // the picture, tempo and notes bands, the tracks and Main.
    window.with_content_mask(Some(ContentMask { bounds: rect(ax, oy, aw, h) }), |window| {
        // White in every theme (Leo 2026-12-04, "trackhead white pls"), as the Clip View's and the piano roll's.
        crate::kit::line::playhead(window, x_of(v.playhead), oy + crate::looping::MARKERS_H, ay + ah);
    });

    let dt = t_start.elapsed().as_secs_f64() * 1e3;
    {
        // A bench reads the newest frames; an app left open (the insert line pulses while stopped) keeps only those.
        let mut f = FRAMES.lock().unwrap();
        if f.len() >= FRAMES_KEPT { f.drain(..FRAMES_KEPT / 2); }
        f.push((t_start, dt));
    }
    let mut ff = FIRST_FRAME.lock().unwrap();
    if ff.is_none() {
        *ff = Some(LAUNCH.get().map_or(0.0, |l| l.elapsed().as_secs_f64() * 1e3));
    }
}

/// Time signatures in a thin strip under the ruler (Live's signature markers): a tag at each start. `y` is the strip's
/// top, `w` the canvas's width.
fn paint_sigs(window: &mut Window, cx: &mut App, t: &super::TempoOv, v: View, ox: f32, y: f32, w: f32) {
    use crate::tempo_track::SIG_H;
    let (lx, lw) = (ox + v.lanes_x(), (w - v.lanes_x()).max(0.0));
    let x_of = |tick: f64| lx + ((tick / project::PPQ - v.x_beats) * v.ppb) as f32;
    window.paint_quad(fill(rect(ox, y, v.lanes_x(), SIG_H), hex(theme::FILL_2_SOLID)));
    text(window, cx, "Signature", ox + 12.0, y + (SIG_H - T_XS - 4.0) / 2.0, T_XS, hex(theme::FG_2));
    window.paint_quad(fill(rect(ox + v.lanes_x() - 1.0, y, 1.0, SIG_H), hex(theme::EDGE)));
    window.paint_quad(fill(rect(ox, y + SIG_H - 1.0, w, 1.0), hex(theme::EDGE)));
    window.with_content_mask(Some(ContentMask { bounds: rect(lx, y, lw, SIG_H - 1.0) }), |window| {
        window.paint_quad(fill(rect(lx, y, lw, SIG_H - 1.0), hex(theme::SUNK_SOLID)));
        for (i, (tick, label)) in t.sigs.iter().enumerate() {
            let x = x_of(*tick);
            let next = t.sigs.get(i + 1).map_or(f32::INFINITY, |(n, _)| x_of(*n));
            if next < lx || x > lx + lw { continue; }
            let tw = text_width(window, label, T_XS) + 8.0;
            let at = x.max(lx.min(next - tw - 2.0));
            window.paint_quad(quad(rect(at + 1.0, y + 2.0, tw, SIG_H - 5.0), Corners::all(px(theme::R1)), hex(theme::FILL_2_TWICE_SOLID), Edges::default(), transparent_black(), BorderStyle::default()));
            text(window, cx, label, at + 5.0, y + (SIG_H - T_XS - 5.0) / 2.0, T_XS, hex(theme::FG));
        }
    });
}

/// Main's Song Tempo lane (Leo 2026-12-04, tempo on Main as Live): the tempo as a line over the lane (flat, a jump at
/// a step, straight along a ramp), each change a square with its BPM beside it. `(y, h)` is the lane's canvas top and
/// height, `w` the canvas's width.
fn paint_song_tempo(window: &mut Window, cx: &mut App, t: &super::TempoOv, v: View, ox: f32, oy: f32, (y, h): (f32, f32), w: f32) {
    use crate::tempo_track::y_of;
    let y = oy + y;
    let (lx, lw) = (ox + v.lanes_x(), (w - v.lanes_x()).max(0.0));
    let x_of = |tick: f64| lx + ((tick / project::PPQ - v.x_beats) * v.ppb) as f32;
    let yb = |b: f64| y_of(b, t.range, y, h);
    window.with_content_mask(Some(ContentMask { bounds: rect(lx, y, lw, h) }), |window| {
        let (left, right) = (lx.min(x_of(0.0)), (lx + lw).max(t.pts.last().map_or(lx, |p| x_of(p.0))));
        let mut line = vec![point(px(left), px(yb(t.bpm0)))];
        let mut prev = t.bpm0;
        for &(tick, bpm, ramp, _, _) in &t.pts {
            let x = x_of(tick);
            if !ramp { line.push(point(px(x), px(yb(prev)))); }
            line.push(point(px(x), px(yb(bpm))));
            prev = bpm;
        }
        line.push(point(px(right), px(yb(prev))));
        // A dark halo under the line so it reads on Main's row, as the automation lanes draw theirs.
        for (wid, col) in [(3.5, theme::c(theme::HALO)), (theme::RING_W, hex(theme::FG))] {
            let mut stroke = gpui::PathBuilder::stroke(px(wid));
            for (i, p) in line.iter().enumerate() { if i == 0 { stroke.move_to(*p) } else { stroke.line_to(*p) } }
            if let Ok(p) = stroke.build() { window.paint_path(p, col); }
        }
        let label = |window: &mut Window, cx: &mut App, b: f64, x: f32| {
            let ty = (yb(b) - 15.0).clamp(y + 1.0, y + h - 14.0);
            text(window, cx, &crate::tempo_track::fmt_bpm(b), x, ty, T_XS, hex(theme::FG));
        };
        if t.pts.iter().find(|p| x_of(p.0) > lx).is_none_or(|p| x_of(p.0) > lx + 40.0) { label(window, cx, t.left, lx + 4.0); }
        let mut last_x = f32::NEG_INFINITY;
        for &(tick, bpm, _, sel, hov) in &t.pts {
            let x = x_of(tick);
            if x < lx - 40.0 || x > lx + lw + 4.0 { continue; }
            let s = if sel || hov { 7.0 } else { 5.0 };
            let sq = rect((x - s / 2.0).round(), (yb(bpm) - s / 2.0).round(), s, s);
            window.paint_quad(fill(sq, hex(theme::FG)));
            if sel { window.paint_quad(gpui::outline(sq.dilate(px(theme::LINE_W)), hex(theme::ACCENT), BorderStyle::default())); }
            if x - last_x > 36.0 { label(window, cx, bpm, x + 5.0); last_x = x; }
        }
    });
}

/// A header's chips after its name (Inactive, Time), Record Enable's button and an inactive track's faded controls.
/// The clip launcher between the headers and the lanes: scene heads in the ruler row, a strip per track and scene.
#[allow(clippy::too_many_arguments)]
fn paint_launcher(l: &LauncherOv, tracks: &[project::Track], rows: &crate::rows::Rows, v: View, ox: f32, oy: f32, ah: f32, first: usize, last: usize, window: &mut Window, cx: &mut App) {
    let (lx, lw) = (ox + header_w(), v.launch_w);
    let ay = oy + v.top();
    window.paint_quad(fill(rect(lx, oy, lw, v.top() + ah), hex(theme::PAGE)));
    // Heads: a launch triangle and the name, two lines when it needs them.
    window.paint_quad(fill(rect(lx, oy, lw, RULER_H), hex(theme::FLOAT)));
    if l.scenes.is_empty() {
        text(window, cx, "No scenes", lx + 6.0, oy + 7.0, T_XS, hex(theme::FG_2));
    }
    for (c, name) in l.scenes.iter().enumerate() {
        let x = lx + c as f32 * CELL;
        tri(window, x + 5.0, oy + 10.0, 7.0, hex(theme::FG_2));
        let lines = wrap2(window, name, T_XS, CELL - 20.0);
        let top = if lines.len() > 1 { oy + 1.0 } else { oy + 7.0 };
        for (k, line) in lines.iter().enumerate() { text(window, cx, line, x + 15.0, top + k as f32 * 12.0, T_XS, hex(theme::FG)); }
        window.paint_quad(fill(rect(x + CELL - 1.0, oy, 1.0, RULER_H), hex(theme::EDGE)));
    }
    window.paint_quad(fill(rect(lx, oy + RULER_H - 1.0, lw, 1.0), hex(theme::EDGE)));
    window.with_content_mask(Some(ContentMask { bounds: rect(lx, ay, lw, ah) }), |window| {
        for i in first..last {
            if rows.hidden(i) { continue; } // inside a closed group
            let y = ay + rows.top(i) - v.y_px;
            window.paint_quad(fill(rect(lx, y + rows.track_h_of(i) - 1.0, lw, 1.0), hex(theme::EDGE)));
            for c in 0..l.scenes.len() {
                let x = lx + c as f32 * CELL;
                let lines = l.cells.get(&(i, c)).map_or(vec![], |(name, _, _)| wrap2(window, name, T_XS, CELL - 23.0));
                let ch = CELL_H + (lines.len().max(1) - 1) as f32 * 12.0; // a long name wraps: the strip grows
                let cell = rect(x + 2.0, y + 2.0, CELL - 4.0, ch);
                match l.cells.get(&(i, c)) {
                    Some((_, state, phase)) => {
                        let color = hex(tracks[i].color);
                        window.paint_quad(quad(cell, Corners::all(px(theme::R2)), color, Edges::default(), transparent_black(), BorderStyle::default()));
                        let ink = hex(theme::LABEL); // every track color takes the page's dark text (design/tokens.json)
                        // The Session View's blink, same clock and rate (motion recs 1, 2).
                        let lit = if *state == 1 { 1.0 } else if *state == 2 || *state == 3 { theme::blink(cx.reduce_motion()) } else { 0.0 };
                        tri(window, x + 6.0, y + 2.0 + CELL_H / 2.0 - 4.0, 8.0, crate::session_view::paint::lit_ink(ink, lit));
                        for (k, line) in lines.iter().enumerate() { text(window, cx, line, x + 17.0, y + 5.0 + k as f32 * 12.0, T_XS, ink); }
                        if *state == 1 || *state == 3 {
                            window.paint_quad(fill(rect(x + 2.0, y + ch, (CELL - 4.0) * phase, 2.0), hex(theme::WHITE)));
                        }
                    }
                    None => {
                        // An empty slot's stop square (Live): stops what the track plays.
                        window.paint_quad(quad(cell, Corners::all(px(theme::R2)), transparent_black(), Edges::all(px(theme::LINE_W)), hex(theme::FLOAT), BorderStyle::default()));
                        let q = rect(x + CELL / 2.0 - 3.0, y + 2.0 + CELL_H / 2.0 - 3.0, 6.0, 6.0);
                        window.paint_quad(quad(q, Corners::all(px(theme::R1)), hex(theme::FILL_3_SOLID), Edges::default(), transparent_black(), BorderStyle::default()));
                    }
                }
                window.paint_quad(fill(rect(x + CELL - 1.0, y, 1.0, rows.track_h_of(i)), hex(theme::EDGE)));
            }
        }
    });
    window.paint_quad(fill(rect(lx + lw - 1.0, oy, 1.0, v.top() + ah), hex(theme::EDGE)));
}
/// An agent cursor's tag: a square with the agent's initial.
const AGENT_TAG: f32 = theme::H_CTL_XS - 4.0;
/// A person's color by name (palette.ts personColor: a hash of the name into the colors people take).
/// An agent's wash over a box or a stretch of bars (motion recs 3, 25): lifted toward the page first, so it shows on
/// any color, then the agent's color, `a` strong.
/// `radius`: the box's own corners, so the wash keeps its edges.
pub(crate) fn wash(window: &mut Window, b: gpui::Bounds<gpui::Pixels>, name: &str, a: f32, radius: f32) {
    window.paint_quad(fill(b, Hsla { a, ..theme::c(theme::PAGE) }).corner_radii(px(radius)));
    window.paint_quad(fill(b, Hsla { a: a * 0.6, ..hex(person_color(name)) }).corner_radii(px(radius)));
}
pub(crate) fn person_color(name: &str) -> u32 {
    let h = name.encode_utf16().fold(0u32, |h, u| h.wrapping_mul(31).wrapping_add(u as u32));
    theme::PERSON[h as usize % theme::PERSON.len()]
}
/// A disclosure arrow centered at (x, y): right while closed, down while open.
fn chevron(window: &mut Window, x: f32, y: f32, open: bool, color: Hsla) {
    let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W));
    if open {
        pb.move_to(point(px(x - 3.5), px(y - 1.5)));
        pb.line_to(point(px(x), px(y + 2.0)));
        pb.line_to(point(px(x + 3.5), px(y - 1.5)));
    } else {
        pb.move_to(point(px(x - 1.5), px(y - 3.5)));
        pb.line_to(point(px(x + 2.0), px(y)));
        pb.line_to(point(px(x - 1.5), px(y + 3.5)));
    }
    if let Ok(p) = pb.build() { window.paint_path(p, color); }
}
/// The sections as pills in the ruler's top strip (canvas.ts "Markers as pills"): the first nine carry their number
/// (that key jumps there), a made-up name isn't drawn, a colored one has dark words on its color, a locked one a
/// padlock. Leaves each pill's place in `pills` for the pointer.
#[allow(clippy::too_many_arguments)]
fn paint_sections(window: &mut Window, cx: &mut App, secs: &[super::SectionOv], pills: &std::cell::RefCell<Vec<(String, crate::sections::Pill)>>,
    x_of: impl Fn(f64) -> f32, ax: f32, aw: f32, oy: f32) {
    let sz = theme::T_MICRO;
    let mut out = Vec::with_capacity(secs.len());
    for (i, m) in secs.iter().enumerate() {
        let mut p = crate::sections::pill(i, &m.name, m.lock, x_of(m.beat).round(), |t| text_width(window, t, sz));
        // The next section's pill starts where this one must end (Live's locators): a name that runs into it ends in
        // "…" instead of running under it (the truncation rules, Leo 2026-12-07).
        if let Some(next) = secs.get(i + 1).map(|n| x_of(n.beat).round()) {
            let most = next - p.x - 2.0;
            if p.w > most && !p.name.is_empty() {
                let room = (most - 12.0 - p.lock_w - p.num_w).max(0.0);
                p.name = crate::kit::glyph::ellipsize(&p.name, room, |t| text_width(window, t, sz));
                // Not one letter fits: the number alone says which section it is (its name is in the info bar).
                if p.name == "\u{2026}" { p.name.clear(); }
                p.w = p.lock_w + p.num_w + text_width(window, &p.name, sz) + 12.0;
            }
        }
        if p.x <= ax + aw && p.x + p.w >= ax {
            let (bg, ink) = match m.color { Some(c) => (hex(c), theme::LABEL), None => (hex(theme::FILL_2_TWICE_SOLID), theme::FG) };
            window.paint_quad(quad(rect(p.x + 1.0, oy + 2.0, p.w, 14.0), Corners::all(px(theme::R2)), bg, Edges::default(), transparent_black(), BorderStyle::default()));
            let soft = if m.color.is_some() { theme::ca(theme::LABEL, theme::O_QUIET) } else { hex(theme::FG_2) };
            if p.lock { padlock(window, p.x + 7.0, oy + 5.0, if m.color.is_some() { hex(theme::LABEL) } else { hex(theme::FG_2) }); }
            text(window, cx, &p.num, p.x + 7.0 + p.lock_w, oy + 2.0, sz, soft);
            text(window, cx, &p.name, p.x + 7.0 + p.lock_w + p.num_w, oy + 2.0, sz, hex(ink));
        }
        out.push((m.id.clone(), p));
    }
    *pills.borrow_mut() = out;
}
/// A 7×5 padlock body under a 4 px shackle, its top-left corner at (x, y) (canvas.ts drawLock).
fn padlock(window: &mut Window, x: f32, y: f32, c: Hsla) {
    window.paint_quad(fill(rect(x, y + 4.0, 7.0, 5.0), c));
    outline(window, x + 1.5, y + 0.5, 4.0, 4.0, c);
}
/// The loop brace (Live's): a thin filled strip along the bar row's foot, under the bar numbers so they stay readable
/// (Leo 2026-12-03, "maybe loop slightly below not on top of timeline", "smaller and filled"): light blue while the
/// loop plays, grey while off, the accent while it is picked for the arrows. Its length is the bar numbers over it.
fn paint_brace(window: &mut Window, l: &crate::looping::Loop, picked: bool, a: f32, b: f32, oy: f32) {
    let (top, h) = (oy + RULER_H - 1.0 - LOOP_STRIP_H, LOOP_STRIP_H);
    let (a, b) = (a.round(), b.round());
    let color = if picked { theme::ACCENT } else if l.on { theme::SEL_TIME } else { theme::FILL_4_SOLID };
    window.paint_quad(fill(rect(a, top, (b - a).max(1.0), h), hex(color)));
}
/// The loop brace's height: below the bar numbers' glyphs, inside the row's foot where a drag draws a new loop.
pub(crate) const LOOP_STRIP_H: f32 = 4.0;
use crate::kit::toggle::tri;
/// `s` in lines of at most `w` px, broken between words, at most `most` lines; a line still too wide (the last, which
/// takes the rest, or one long word) ends in "…" (the truncation rules: never cut by the clip's edge). Never no line:
/// an empty name is one empty line.
pub(super) fn wrap_lines(window: &mut Window, s: &str, size: f32, w: f32, most: usize) -> Vec<String> {
    let lines = crate::kit::glyph::wrap(s, w, most, false, |t| text_width(window, t, size));
    if lines.is_empty() { return vec![String::new()]; }
    lines.into_iter().map(|l| crate::kit::glyph::ellipsize(&l, w.max(0.0), |t| text_width(window, t, size))).collect()
}

/// A name in at most two lines of `w` px, broken between words; a second line still too wide ends in "…".
fn wrap2(window: &mut Window, s: &str, size: f32, w: f32) -> Vec<String> {
    let lines = crate::kit::glyph::wrap_two(s, w, false, |t| text_width(window, t, size));
    lines.into_iter().map(|l| crate::kit::glyph::ellipsize(&l, w.max(0.0), |t| text_width(window, t, size))).collect()
}

/// A clip's start edge: one dark hair on the side before it (the lane's or the clip before's), none where a lane bar
/// line already sits there. Vertical lines have no light half (pick 3); only row lines do.
fn clip_start(window: &mut Window, e0: f64, y: f32, h: f32, ax: f32, dpr: f64, dark: Option<f32>) {
    if e0 < ax as f64 { return; }
    let sx = ((e0 * dpr).round() / dpr) as f32;
    let (y, h) = between_rows(y, h);
    if let Some(a) = dark { line::grid_v(window, sx, y, h, if a >= 0.2 { line::Grid::Bar } else { line::Grid::Beat }); }
}

/// Is there a line under Main's row? Only over its own automation lanes: under it is otherwise the Detail View's edge
/// or the empty space of a short project, in Main's own color, where a line looks like a stray bug.
fn line_under_main(autos: usize) -> bool { autos > 0 }

/// A row's height between the row lines' halves (the light one at its top, the dark one at its foot), for the
/// vertical lines, so they never cross the row line.
fn between_rows(y: f32, h: f32) -> (f32, f32) { let half = theme::LINE_W / 2.0; (y + half, (h - 2.0 * half).max(0.0)) }

/// The line between rows, shared: the dark half the upper row's last device pixel, the light half the next row's
/// first, the same over clips and empty lanes.
fn row_line(window: &mut Window, x: f32, w: f32, at: f32) {
    line::h(window, x, at - theme::LINE_W / 2.0, w);
}

/// A note's x and width inside a clip spanning `clip` (x0, x1): a hair in from each end, never thinner than a device
/// pixel, and never past the clip's end (at 1x a hair-wide note at the very end would be masked away).
fn note_px(n0: f64, n1: f64, dpr: f32, clip: (f32, f32)) -> (f32, f32) {
    let (d, hair) = (dpr as f64, 1.0 / dpr);
    let snap = |x: f64| ((x * d).round() / d) as f32;
    let nx = snap(n0) + hair;
    let w = (snap(n1) - hair - nx).max(hair);
    (nx.min(clip.1 - w).max(clip.0), w)
}

/// Clips by width (pick 13): marks from this wide, the name from NAMED, under it a grab strip, under COLOR_ONLY the color.
const WIDE_MARKS: f32 = 120.0;
const NAMED: f32 = 40.0;
const GRAB_STRIP: f32 = crate::kit::theme::P_GRAB;
const COLOR_ONLY: f32 = 8.0;

fn paint_clip(
    data: &Data,
    peaks: &std::collections::HashMap<String, project::Peaks>,
    color: u32,
    // A selected clip: its colors stay as they are (clip_colors); its track's lane shows the selection (Leo
    // 2026-12-08, "dont change clip color change only track timeline color lightly like live does").
    picked: bool,
    // The clip the Detail View shows (#837): its body in Live's selection shade, the notes selected in the roll on it.
    open: bool,
    midi: bool,
    c: &project::Clip,
    x0: f32,
    y0: f32,
    cw: f32,
    ch: f32,
    ax: f32,
    aw: f32,
    ppb64: f64,
    left: f64,
    // The grid's lines (beat, a bar line), for the grid drawn inside the clip (`Grid::lines`).
    grid: &[(f64, bool)],
    // A take on its lane: faint in the track color, its waveform in the color (canvas.ts `dim`).
    dim: bool,
    // A member's clip on its closed group's row (main.tsx `foldedInto`): dim, but with its solid name bar, so clips
    // that overlap there cover each other's names instead of stacking the words (canvas.ts drew a head for them).
    folded: bool,
    // Its track is muted or Inactive: faded like Clip Mute (main.tsx `muted: t.mute || t.off || c.mute`).
    quiet: bool,
    // My selected time over this clip's row, in beats: the body turns Live's light blue there, under the waveform.
    sel: Option<(f64, f64)>,
    window: &mut Window,
    cx: &mut App,
) {
    let color = c.color.unwrap_or(color); // Clip Color, else the track's
    let (color, wave_dark) = clip_colors(color, picked);
    // The clip on whole device pixels, as its waveform (samples::Grid): body, name and waves move in the same steps.
    let dpr = window.scale_factor().max(1.0);
    let snap = |v: f32| (v * dpr).round() / dpr;
    let (x0, cw) = (snap(x0), snap(x0 + cw) - snap(x0));
    let clip = rect(x0, y0, cw, ch);
    // Visible slice of the clip, in px.
    let vx0 = x0.max(ax);
    let vx1 = (x0 + cw).min(ax + aw);
    // A MIDI clip's name too long for its name bar wraps to more name-bar lines (CLAUDE.md "MIDI clips on the
    // timeline"; no "…"), at most as many as leave half the clip for the notes. The hit test reads the same height.
    // The loop corner's words (LC6: ∞, or ×N on a looped clip) at the name bar's right end, when the clip shows its end.
    // Clips by width (pick 13): the loop count and "2 of 4" from 120 px, the name from 40, under 40 a grab strip where
    // the name bar is (it still moves the clip), under 8 only the color.
    let loop_mark = (!dim && !midi && c.hash.is_some() && cw >= editor_core::edit::LOOP_MIN.max(WIDE_MARKS) && x0 + cw <= ax + aw)
        .then(|| if c.repeats.is_empty() { "∞".to_string() } else { format!("×{}", c.repeats.len() + 1) });
    let names = if cw >= NAMED && vx1 > vx0 {
        let most = if midi { (((ch * 0.5 - NAME_H) / NAME_LINE).floor() as usize + 1).max(1) } else { 1 };
        let w = (vx1 - vx0 - 8.0).max(1.0);
        // Kept between frames (draw_keep): the same words in the same width wrap the same way.
        let k = draw_keep::key((&c.name, c.lock, c.mute, w.to_bits(), most, dpr.to_bits()));
        draw_keep::names(k, || wrap_lines(window, &clip_label(c), T_MICRO, w, most))
    } else { vec![] };
    let head = name_head(names.len());
    {
        let mut heads = data.heads.lock().unwrap();
        if head > NAME_H { heads.insert(c.id.clone(), head); } else { heads.remove(&c.id); }
    }
    window.paint_quad(quad(
        clip,
        Corners::default(),
        // As the web (canvas.ts): audio solid in the track color (look D), MIDI a dark shade of it (midiBody).
        if dim { Hsla { a: 0.1, ..hex(color) } } else { hex(color) }, // MIDI in the track color too (Leo 2026-12-02, M2d)
        Edges::default(),
        transparent_black(),
        BorderStyle::default(),
    ));
    // The open clip (the Detail View's, #837; Leo 2026-12-10, "highlight it like in live"): its body under the name bar
    // in Live's selection shade, the one Live keeps on the selected clip while you edit in the Detail View (its theme's
    // StandbySelection: the selection's light blue, quieter); the name bar keeps the clip's color, so it's still its
    // track's. Other selected clips keep their color (Leo 2026-12-08) and their track's lane is lit. A time selection
    // over it is solid light blue with accent ends (below), so the two never look alike.
    if open && !dim { window.paint_quad(fill(rect(x0, y0 + head, cw, ch - head), open_shade(color))); }
    if !dim || folded { window.paint_quad(fill(rect(x0, y0, cw, head), hex(color))); }
    // The clip fills its stretch of the grid edge to edge, square, with no line round it (Leo 2026-12-03, "fit
    // perfectly in the grid", "clip also has some lines around can we remove them").
    if vx1 <= vx0 || cw < COLOR_ONLY {
        return;
    }
    if names.is_empty() && !dim {
        window.paint_quad(fill(rect(x0, y0, cw, GRAB_STRIP), Hsla { a: 0.22, ..hex(theme::EDGE) }));
    }
    // Selected time inside the clip: the whole clip's height solid light blue, name bar too, the waves and notes on
    // top (Leo 2026-10-28, "selected time is light blue with the grid through it"; 2026-12-03, "selection is wrong i
    // think": it left the name bar out and its ends didn't show on a light clip), its ends a 1 px accent line.
    if let Some((s0, e0)) = sel.filter(|_| !dim) {
        let bx = |b: f64| (ax as f64 + (b - left) * ppb64) as f32;
        let (a, b) = (bx(s0.max(c.start_beats)).max(vx0), bx(e0.min(c.start_beats + c.len_beats)).min(vx1));
        if b > a {
            window.paint_quad(fill(rect(a, y0, b - a, ch), hex(theme::SEL_TIME)));
            for (edge, x) in [(s0, bx(s0).round()), (e0, bx(e0).round() - 1.0)] {
                if edge >= c.start_beats && edge <= c.start_beats + c.len_beats && x >= vx0 && x < vx1 {
                    window.paint_quad(fill(rect(x, y0, 1.0, ch), hex(theme::ACCENT)));
                }
            }
            // The grid through it, dark as on the web (canvas.ts drawSelTime: bars 30 %, beats 14 %), under the waves.
            // By the project's signatures, as the lanes' grid.
            let beat_at = |x: f32| left + (x - ax) as f64 / ppb64;
            let (g0, g1) = (beat_at(a), beat_at(b));
            let line = |window: &mut Window, g: f64, alpha: f32| {
                let x = bx(g);
                if x > a + 1.0 && x < b { window.paint_quad(fill(rect(x, y0 + head, 1.0, ch - head), Hsla { a: alpha, ..hex(theme::PAGE) })); }
            };
            for &(g, bar) in grid.iter().filter(|(g, _)| *g >= g0 && *g <= g1) { line(window, g, if bar { 0.3 } else { 0.14 }); }
        }
    }
    // The grid again, faint across the clip and under its waveform and notes (Leo 2026-12-02, "dont see there zoomed
    // grid lines", picked: faint over clips as Live and Logic; 2026-12-03, "wave form should be over lines?"): bars a
    // little stronger than beats, 1 pt as everywhere (kit::line), only the part on screen.
    if !dim {
        let bx = |b: f64| snap((ax as f64 + (b - left) * ppb64) as f32);
        let beat_at = |x: f32| left + (x - ax) as f64 / ppb64;
        let (s0, e0) = (c.start_beats.max(beat_at(vx0)), (c.start_beats + c.len_beats).min(beat_at(vx1)));
        // The lanes' grid lines (the toolbar grid's), the ones inside the clip after its start.
        let (y, h) = between_rows(y0, ch);
        for &(b, bar) in grid.iter().filter(|(b, _)| *b > c.start_beats + 1e-9 && *b < e0 && *b >= s0) {
            line::grid_v(window, bx(b), y, h, if bar { line::Grid::Bar } else { line::Grid::Beat });
        }
    }
    window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
        // One label color on every track color (Leo 2026-12-01: the colors that needed white text are retired).
        let ink = if dim && !folded { theme::FG } else { theme::LABEL };
        // Clip names small and quiet (Leo 2026-12-02, N3e on the lab: 10 px at 45 %), so the waveform leads; the open
        // clip's in its color on the dark bar.
        let (name_ink, name_a) = (ink, clip_name_a());
        for (k, line) in names.iter().enumerate() {
            text(window, cx, line, vx0 + 4.0, y0 + 2.0 + k as f32 * NAME_LINE, T_MICRO, Hsla { a: name_a, ..hex(name_ink) });
        }
        // "2 of 4" at the name bar's right end while other sounds are offered for the clip (sound options).
        if let Some(tag) = data.tags.get(&c.id).filter(|_| !names.is_empty() && cw >= WIDE_MARKS) {
            let w = text_width(window, tag, T_XS);
            let name_w = names.iter().map(|l| text_width(window, l, T_XS)).fold(0.0, f32::max);
            if vx1 - vx0 > name_w + w + 16.0 { text(window, cx, tag, vx1 - w - 4.0, y0 + 1.0, T_XS, Hsla { a: 0.7, ..hex(ink) }); }
        }
        // The loop corner (Logic's loop pointer): always drawn, so it can be found without hovering.
        let x1 = x0 + cw;
        // Only where the name leaves room for it: on a short clip the name wins and the two never print over each
        // other (the corner still drags the loop out).
        let name_w = names.first().map_or(0.0, |l| text_width(window, l, T_MICRO));
        let mark = loop_mark.as_ref().filter(|_| !names.is_empty()).map(|w| (w, text_width(window, w, T_MICRO)));
        if let Some((words, w)) = mark.filter(|(_, w)| vx0 + 4.0 + name_w + 4.0 + w + 4.0 <= x0 + cw) {
            // LC6 (Leo 2026-12-02 on the lab): ∞ on a clip that can loop, the count (×2) on a looped one, in the name's
            // ink a little stronger; the corner still drags the loop out.
            text(window, cx, words, x1 - w - 4.0, y0 + 2.0, T_MICRO, Hsla { a: 0.6, ..hex(ink) });
        }
        let by = y0 + head;
        let bh = ch - head;
        let mid = by + bh * 0.5;
        let dark = if dim { Hsla { a: 0.8, ..hex(color) } } else { wave_dark };
        // canvas.ts: a dotted line with a notch at the top and bottom where a loop starts over (a MIDI clip's, also
        // over a stretch with no notes, or a looping audio clip's).
        let x_at = |beat: f64| ax as f64 + (c.start_beats + beat - left) * ppb64;
        if !dim {
            for &r in &c.repeats {
                // Live's loop mark: a small notch cut down into the clip's top edge where the loop starts over, the
                // body left alone (Leo 2026-12-03, "show live loop marks").
                // Its tip centered on the grid's hairline there, the device pixel before the place (Leo 2026-12-04, "align
                // with timeline this too pls").
                let x = ((x_at(r) * dpr as f64).round() / dpr as f64) as f32 - 0.5 / dpr;
                if x <= x0 + 4.0 || x >= x0 + cw - 4.0 || x < vx0 - 4.0 || x > vx1 + 4.0 { continue; }
                let mut pb = gpui::PathBuilder::fill();
                pb.move_to(point(px(x - 4.0), px(y0)));
                pb.line_to(point(px(x + 4.0), px(y0)));
                pb.line_to(point(px(x), px(y0 + 4.0)));
                pb.close();
                if let Ok(p) = pb.build() { window.paint_path(p, hex(theme::FILL_2_TWICE_SOLID)); }
            }
        }
        if midi {
            // The track's pitch range filling the body (every clip on it on one scale, as Live draws them, #843), rows
            // up to 8 px with a pixel between them, each note as strong as its velocity.
            if c.notes.is_empty() {
                return;
            }
            let own = c.notes.iter().fold((127u8, 0u8), |(l, h), n| (l.min(n.0), h.max(n.0)));
            let (lo, hi) = if c.pitch.0 <= c.pitch.1 && c.pitch != (0, 0) { (c.pitch.0.min(own.0), c.pitch.1.max(own.1)) } else { own };
            let rows = (hi - lo) as f32 + 1.0;
            let (top, bottom) = (by + 3.0, by + bh - 3.0);
            // Under 1 px a row when the range is wider than the body, so every note stays inside the clip.
            let rh = ((bottom - top) / rows).min(8.0);
            let first = top + (bottom - top - rows * rh) / 2.0;
            let nh = if rows > 1.0 && rh >= 3.0 { rh - 1.0 } else { rh.max(0.5) };
            // Notes in the waveform's ink, dark on the track color, so audio and MIDI clips read alike (Leo 2026-12-03, "and black
            // midi notes on arrangement maybe?"; was white, M2d).
            let bright = if dim { Hsla { a: 0.4, ..hex(theme::LABEL) } } else { dark };
            // The notes selected in the roll (#838), on the open clip only: in the track's color at full strength as the
            // roll draws them (its `track-use` note step), framed in the notes' ink so they read on the shade.
            let picked = open.then(|| data.open_notes.lock().unwrap().clone()).filter(|k| !k.is_empty());
            let on_ink = crate::roll::paint::picked_note(hex(color));
            for (i, &(p, s, l)) in c.notes.iter().enumerate() {
                // Both ends in f64, kept near the screen before they become f32 (deep in, a note can be huge).
                let n0 = x_at(s);
                let n1 = x_at(s + l);
                if n1 < vx0 as f64 || n0 > vx1 as f64 || n1 <= n0 {
                    continue;
                }
                // On device pixels, a hair in from each end, so a note starting or ending on a grid line sits beside
                // it, never under it (Leo 2026-12-03, "midi notes on lines").
                let (nx, nw) = note_px(n0.max(vx0 as f64 - 8.0), n1.min(vx1 as f64 + 8.0), dpr, (x0, x0 + cw));
                let ny = first + (hi - p) as f32 * rh;
                // M2d: every note the same white on the track color, solid (Leo 2026-12-03, "and opacity").
                if picked.as_ref().is_some_and(|k| c.note_keys.get(i).is_some_and(|n| k.contains(n))) {
                    // Framed where there's room for color inside the frame; a thin note is the color alone.
                    let frame = if nh >= 4.0 * theme::LINE_W && nw >= 4.0 * theme::LINE_W { theme::LINE_W } else { 0.0 };
                    window.paint_quad(quad(rect(nx, ny, nw, nh), Corners::default(), on_ink, Edges::all(px(frame)), bright, BorderStyle::default()));
                } else {
                    window.paint_quad(fill(rect(nx, ny, nw, nh), bright));
                }
            }
            return;
        }
        // Audio: columns every 2 px from the peaks; deep in (past the finest peak), every px from the samples. The
        // columns are tied to the file's frame 0 (samples::Grid), not to the window's edge, so a scroll slides them
        // along instead of cutting the audio somewhere new each frame (the waveforms used to shimmer).
        let skip = data.offsets.get(&c.id).copied().unwrap_or(0.0);
        // The file's frame 0 on screen, a whole number of device pixels from the clip's snapped start, so the
        // waves keep their place in the clip while it scrolls.
        let dpr = dpr as f64;
        let start = ax as f64 + (c.start_beats - left) * ppb64; // the clip's start
        let origin = ((start * dpr).round() + (-skip * ppb64 * dpr).round()) / dpr;
        let wz = crate::navgrab::wave_zoom(); // Waveform Zoom: taller waves, the same sound
        let amp = bh * 0.5 - 2.0;
        let real = c.hash.as_ref().and_then(|h| peaks.get(h).map(|pk| (h, pk)));
        // A looping audio clip draws each pass from the loop's start (in the same beats as `skip`).
        let lp = if c.repeats.is_empty() { None } else { data.offsets.get(&crate::session::loop_key(&c.id)).copied() };
        if let Some((h, pk)) = real {
            let fpb = pk.rate as f64 * 60.0 / data.project.bpm;
            let fpp = fpb / ppb64;
            let finest = pk.finest().map_or(64, |l| l.frames_per_peak);
            if lp.is_none() && samples::deep(fpp, finest) {
                // A column a device pixel (two a point on Retina), so the curve's steps are half as wide.
                let g = samples::Grid::new(origin, vx0 as f64, vx1 as f64, 1.0 / dpr, dpr);
                let (n, fpd) = (g.n, fpp / dpr);
                let f0 = g.first as f64 * fpd;
                let (a, b) = (f0.floor() as i64 - samples::TAPS - 1, (f0 + n as f64 * fpd).ceil() as i64 + samples::TAPS + 1);
                let got = {
                    let mut s = data.samples.lock().unwrap();
                    let got = s.range(h, a, b);
                    // Half a screen's worth more each side asked for too, so a zoom out or a scroll finds its samples
                    // already here instead of drawing the peaks for a frame while they come (a flicker).
                    let more = (b - a) / 2;
                    s.prefetch(h, a - more, (b + more).min(pk.frames as i64));
                    got
                };
                if let Some((off, d)) = got {
                    draw_keep::drew(draw_keep::key(&c.id), true);
                    let cols = samples::columns(&d, off, f0, fpd, n);
                    let taller: Vec<_>; // Waveform Zoom: the values taller, clamped in the clip by paint_samples
                    let cols = if wz != 1.0 { taller = cols.iter().map(|c| c.map(|(a, b)| (a * wz, b * wz))).collect(); &taller } else { &cols };
                    paint_samples(window, cols, g.x(0) as f32, 1.0 / dpr as f32, mid, amp, samples::curve(fpd), color, dark);
                    return;
                }
                // Not here yet: the finest peaks, stretched, until they are.
            }
            draw_keep::drew(draw_keep::key(&c.id), false);
        }
        let step = 2.0f32;
        let g = samples::Grid::new(origin, vx0 as f64, vx1 as f64, step as f64, dpr);
        // The peaks as one filled shape (Leo 2026-12-02, W3 on the lab's waveform options, "i like filled"): the top
        // edge left to right, the bottom back, each column the mean of it and its neighbours so the edge reads smooth,
        // at least a pixel thick so silence stays a line.
        // Kept between frames (draw_keep) by everything the shape is made of: the audio (and how much of its peaks
        // are here), the clip's place in it, the zoom, its place on screen and its height.
        let wave_key = draw_keep::key((
            (c.hash.as_deref(), real.map(|(_, pk)| (pk.levels.len(), pk.finest().map(|l| l.count), pk.rate, pk.frames)), data.synth, fnv(&c.id)),
            (origin.to_bits(), g.first, g.n, step.to_bits(), ppb64.to_bits(), data.project.bpm.to_bits()),
            (skip.to_bits(), lp.map(f64::to_bits), c.repeats.iter().fold(0u64, |h, r| h.rotate_left(7) ^ r.to_bits())),
            (mid.to_bits(), amp.to_bits(), wz.to_bits()),
        ));
        // The columns' values by what they're read from alone (not the clip's place on screen, its height or Waveform
        // Zoom): a scroll, an overview drag or another track's height only moves them (draw_keep::columns).
        let cols_key = draw_keep::key((
            (c.hash.as_deref(), real.map(|(_, pk)| (pk.levels.len(), pk.finest().map(|l| l.count), pk.rate, pk.frames)), data.synth, fnv(&c.id)),
            (step.to_bits(), ppb64.to_bits(), data.project.bpm.to_bits()),
            (skip.to_bits(), lp.map(f64::to_bits), c.repeats.iter().fold(0u64, |h, r| h.rotate_left(7) ^ r.to_bits())),
        ));
        if g.n > 0 && let Some(p) = draw_keep::wave(wave_key, || {
            let (cols, at) = draw_keep::columns(cols_key, g.first, g.n, |k0, len| {
                let seed = fnv(&c.id);
                match real {
                    Some((_, pk)) => {
                        let fpc = pk.rate as f64 * 60.0 / data.project.bpm / ppb64 * step as f64; // frames a column
                        match lp {
                            None => pk.columns_k(k0, fpc, len),
                            Some(a) => {
                                let fpb = pk.rate as f64 * 60.0 / data.project.bpm;
                                (0..len).map(|i| {
                                    let t = (k0 + i as i64) as f64 * step as f64 / ppb64 - skip; // beats from the clip's start
                                    let pass = c.repeats.partition_point(|&r| r <= t);
                                    let fb = if pass == 0 { skip + t } else { a + (t - c.repeats[pass - 1]) };
                                    pk.columns_at(fb * fpb, fpc, 1)[0]
                                }).collect()
                            }
                        }
                    }
                    None if !data.synth => vec![(-0.02, 0.02); len], // a sound the app doesn't have (yet): a flat line
                    None => (0..len).map(|i| synth_col(seed, (k0 + i as i64) as f64 * step as f64 / ppb64 - skip)).collect(),
                }
            });
            let col = |k: usize| cols[at + k];
            let edge = |k: usize, top: bool| {
                let (a, z) = (k.saturating_sub(1), (k + 1).min(g.n - 1));
                let v = |i: usize| { let (mn, mx) = col(i); crate::navgrab::wave_draw(if top { mx } else { mn }, wz) };
                let m = (v(a) + v(k) + v(z)) / 3.0;
                let y = mid - m * amp;
                if top { y.min(mid - 0.5) } else { y.max(mid + 0.5) }
            };
            let x = |k: usize| g.x(k) as f32 + step * 0.5;
            let mut pb = gpui::PathBuilder::fill();
            pb.move_to(point(px(x(0)), px(edge(0, true))));
            for k in 1..g.n { pb.line_to(point(px(x(k)), px(edge(k, true)))); }
            for k in (0..g.n).rev() { pb.line_to(point(px(x(k)), px(edge(k, false)))); }
            pb.close();
            pb.build().ok()
        }) { window.paint_path(p, dark); }
    });
    // Clip Mute: faded as the web's (alpha 0.4 over the track).
    if c.mute || quiet { window.paint_quad(quad(clip, Corners::default(), hex(theme::VEIL), Edges::default(), transparent_black(), BorderStyle::default())); }
}

/// A clip's gain line over its waveform when it has points, drawn as an automation line (Leo 2026-12-02, G7 on the
/// lab): 1.5 px with a dark edge, flat before the first point and after the last, a square on each point. dB runs from
/// the waveform's bottom (the scale's floor) to its top, as in Clip View.
fn paint_gain(window: &mut Window, seen: (f32, f32), top: f32, bottom: f32, pts: &[(f32, f64)]) {
    let y = |db: f64| editor_core::gain_env::y_of(db, top, bottom).round();
    let (Some(first), Some(last)) = (pts.first(), pts.last()) else { return };
    let mut line: Vec<(f32, f32)> = vec![(seen.0, y(first.1))];
    line.extend(pts.iter().map(|p| (p.0, y(p.1))));
    line.push((seen.1, y(last.1)));
    // Only the part on screen: a clip can be millions of px wide when zoomed deep, so each segment is cut to `seen`.
    let mut on: Vec<(f32, f32)> = Vec::with_capacity(line.len());
    for w in line.windows(2) {
        let ((x1, y1), (x2, y2)) = (w[0], w[1]);
        if x2 < seen.0 || x1 > seen.1 { continue; }
        let at = |x: f32| if (x2 - x1).abs() < 1e-3 { y1 } else { y1 + (y2 - y1) * (x - x1) / (x2 - x1) };
        let (a, b) = (x1.max(seen.0), x2.min(seen.1));
        if on.last() != Some(&(a, at(a))) { on.push((a, at(a))); }
        on.push((b, at(b)));
    }
    let ink = hex(theme::FG);
    window.with_content_mask(Some(ContentMask { bounds: rect(seen.0, top, (seen.1 - seen.0).max(0.0), (bottom - top).max(0.0)) }), |window| {
        for (wd, c) in [(3.5, theme::c(theme::HALO)), (theme::RING_W, ink)] {
            let mut p = gpui::PathBuilder::stroke(px(wd));
            for (i, &(x, yy)) in on.iter().enumerate() { if i == 0 { p.move_to(point(px(x), px(yy))) } else { p.line_to(point(px(x), px(yy))) } }
            if on.len() > 1 { if let Ok(p) = p.build() { window.paint_path(p, c); } }
        }
        for p in pts.iter().filter(|p| p.0 >= seen.0 - 4.0 && p.0 <= seen.1 + 4.0) {
            window.paint_quad(fill(rect(p.0 - 3.5, y(p.1) - 3.5, 7.0, 7.0), hex(theme::EDGE)));
            window.paint_quad(fill(rect(p.0 - 2.5, y(p.1) - 2.5, 5.0, 5.0), ink));
        }
    });
}

/// A crossfade (#849): the clip before's fade-out and the clip after's fade-in, each shaded where it quiets the audio
/// and drawn as a line, so the two cross over the edit; with `handle` the one shared handle where they cross (a drag
/// up or down bends both). `x_of` places a beat, `seen` is the lanes' part on screen.
fn paint_xfade(window: &mut Window, x_of: &dyn Fn(f64) -> f32, seen: (f32, f32), top: f32, bottom: f32, xf: &project::XFade, handle: bool) {
    let mask = rect(seen.0, top, (seen.1 - seen.0).max(0.0), bottom - top);
    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
        for ((a, b), rising) in [(xf.out, false), (xf.fin, true)] {
            let (xa, xb) = (x_of(a), x_of(b));
            if xb - xa < 1.0 || xb < seen.0 || xa > seen.1 { continue; }
            let pts: Vec<_> = (0..=24).map(|i| {
                let u = i as f64 / 24.0;
                let g = xf.shape.gain(if rising { u } else { 1.0 - u }) as f32;
                point(px(xa + (xb - xa) * u as f32), px(bottom - g * (bottom - top)))
            }).collect();
            let mut shade = gpui::PathBuilder::fill();
            for (i, p) in pts.iter().enumerate() { if i == 0 { shade.move_to(*p) } else { shade.line_to(*p) } }
            shade.line_to(point(px(if rising { xa } else { xb }), px(top)));
            shade.close();
            if let Ok(p) = shade.build() { window.paint_path(p, Hsla { a: 0.3, ..hex(theme::LABEL) }); }
            let mut line = gpui::PathBuilder::stroke(px(theme::LINE_W));
            for (i, p) in pts.iter().enumerate() { if i == 0 { line.move_to(*p) } else { line.line_to(*p) } }
            if let Ok(p) = line.build() { window.paint_path(p, hex(theme::LABEL)); }
        }
    });
    if !handle { return; }
    let (b, _) = crate::edit::xfade_handle(xf);
    let (_, hy) = crate::edit::xfade_handle_px(xf, 0.0, 1.0, top, bottom);
    let hx = x_of(b);
    if hx < seen.0 - 4.0 || hx > seen.1 + 4.0 { return; }
    // The fade handles' lime square with its dark edge, where the curves cross.
    window.paint_quad(fill(rect(hx - 4.0, hy - 4.0, 8.0, 8.0), hex(theme::EDGE)));
    window.paint_quad(fill(rect(hx - 3.0, hy - 3.0, 6.0, 6.0), hex(theme::FADE_HANDLE)));
}

/// A clip's fades over its waveform (canvas.ts drawFades): the part a fade quiets shaded, its curve as a line, and
/// with `handles` the small squares on the waveform's top corners (Live's, in the clip's color inside a dark edge).
/// `edge` is the clip's real left and right in px (its fades are measured from them), `seen` what is drawn of it.
#[allow(clippy::too_many_arguments)]
fn paint_fades(window: &mut Window, edge: (f32, f32), seen: (f32, f32), top: f32, bottom: f32, len: [f32; 2], shapes: &[project::Shape; 2], handles: bool, diamonds: bool, color: u32, head: f32, xfaded: [bool; 2]) {
    let (x0, x1) = edge;
    let w = x1 - x0;
    let fin = len[0].min(w).max(0.0);
    let fout = len[1].min(w - fin).max(0.0);
    let clip = rect(seen.0, top, (seen.1 - seen.0).max(0.0), bottom - top);
    window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
        for (a, b, rising, shape) in [(x0, x0 + fin, true, &shapes[0]), (x1 - fout, x1, false, &shapes[1])] {
            if b - a < 1.0 || b < seen.0 || a > seen.1 { continue; }
            let pts: Vec<_> = (0..=24).map(|i| {
                let u = i as f64 / 24.0;
                let g = shape.gain(if rising { u } else { 1.0 - u }) as f32;
                point(px(a + (b - a) * u as f32), px(bottom - g * (bottom - top)))
            }).collect();
            let mut shade = gpui::PathBuilder::fill();
            for (i, p) in pts.iter().enumerate() { if i == 0 { shade.move_to(*p) } else { shade.line_to(*p) } }
            shade.line_to(point(px(if rising { a } else { b }), px(top)));
            shade.close();
            if let Ok(p) = shade.build() { window.paint_path(p, Hsla { a: 0.45, ..hex(theme::LABEL) }); }
            // No curve line over it (Leo 2026-12-02, "white line, maybe without it?", then "show f3 b"): the shading is
            // the fade's shape.
        }
    });
    if !handles { return; }
    let hy = top - head + crate::edit::fade_handle_y(head);
    for (k, hx) in [x0 + fin, x1 - fout].into_iter().enumerate() {
        // An end that is part of a crossfade has the crossfade's one handle instead (#849).
        if xfaded[k] || hx < seen.0 - 4.0 || hx > seen.1 + 4.0 { continue; }
        // Live's lime square with a dark edge (F5), its centre where the fade meets the body's top edge.
        window.paint_quad(fill(rect(hx - 4.0, hy - 4.0, 8.0, 8.0), hex(theme::EDGE)));
        window.paint_quad(fill(rect(hx - 3.0, hy - 3.0, 6.0, 6.0), hex(theme::FADE_HANDLE)));
    }
    // The curve's diamonds: drag up or down to bend a fade (a double-click straightens it).
    if !diamonds { return; }
    for (a, b, shape) in [(x0, x0 + fin, &shapes[0]), (x1 - fout, x1, &shapes[1])] {
        if b - a < 16.0 { continue; }
        let (dx, dy) = crate::edit::diamond_at(a, b, shape, top, bottom);
        if dx < seen.0 || dx > seen.1 { continue; }
        for (r, col) in [(4.0, hex(theme::EDGE)), (3.0, hex(color))] {
            let mut p = gpui::PathBuilder::fill();
            p.move_to(point(px(dx), px(dy - r)));
            p.line_to(point(px(dx + r), px(dy)));
            p.line_to(point(px(dx), px(dy + r)));
            p.line_to(point(px(dx - r), px(dy)));
            p.close();
            if let Ok(p) = p.build() { window.paint_path(p, col); }
        }
    }
}

/// A deep-zoomed waveform, a column every `step` px from `x`, every shape one antialiased path (quads aren't):
/// the curve the samples make, filled to the center line under it, while a device pixel holds under a few samples;
/// past that the band from each column's lowest to highest sample, over the same fill to the center line.
#[allow(clippy::too_many_arguments)]
fn paint_samples(window: &mut Window, cols: &[Option<(f32, f32)>], x: f32, step: f32, mid: f32, amp: f32, curve: bool, color: u32, dark: Hsla) {
    let y = |v: f32| mid - v.clamp(-1.0, 1.0) * amp;
    let under = mix(color, theme::EDGE.rgb, 0.3);
    let pt = |k: usize, py: f32| point(px(x + k as f32 * step), px(py));
    // Runs of columns with samples (none outside the file).
    let mut runs: Vec<(usize, usize)> = vec![];
    for (k, c) in cols.iter().enumerate() {
        match (c, runs.last_mut()) {
            (Some(_), Some(r)) if r.1 == k => r.1 = k + 1,
            (Some(_), _) => runs.push((k, k + 1)),
            _ => {}
        }
    }
    for (a, b) in runs {
        let run = || (a..b).map(|k| (k, cols[k].unwrap()));
        // The fill: along the top (the curve, or the highs kept at or above the center), back along the bottom.
        let mut f = gpui::PathBuilder::fill();
        let (top, bot): (Vec<_>, Vec<_>) = if curve {
            (run().map(|(k, (v, _))| pt(k, y(v))).collect(), vec![pt(b - 1, mid), pt(a, mid)])
        } else {
            (run().map(|(k, (_, hi))| pt(k, y(hi).min(mid))).collect(), run().rev().map(|(k, (lo, _))| pt(k, y(lo).max(mid))).collect())
        };
        for (i, p) in top.iter().chain(bot.iter()).enumerate() {
            if i == 0 { f.move_to(*p) } else { f.line_to(*p) }
        }
        f.close();
        if let Ok(p) = f.build() { window.paint_path(p, under); }
        if curve {
            let mut line = gpui::PathBuilder::stroke(px(theme::LINE_W));
            for (i, (k, (v, _))) in run().enumerate() {
                if i == 0 { line.move_to(pt(k, y(v))) } else { line.line_to(pt(k, y(v))) }
            }
            if let Ok(p) = line.build() { window.paint_path(p, dark); }
        } else {
            // The band: along the highs, back along the lows, at least a line wide.
            let half = theme::LINE_W * 0.5;
            let mut band = gpui::PathBuilder::fill();
            let fwd = run().map(|(k, (lo, hi))| pt(k, y(hi).min((y(hi) + y(lo)) * 0.5 - half)));
            let back = run().rev().map(|(k, (lo, hi))| pt(k, y(lo).max((y(hi) + y(lo)) * 0.5 + half)));
            for (i, p) in fwd.chain(back).enumerate() {
                if i == 0 { band.move_to(p) } else { band.line_to(p) }
            }
            band.close();
            if let Ok(p) = band.build() { window.paint_path(p, dark); }
        }
    }
}

/// The loop corner at a name bar's right end (canvas.ts drawLoopCorner): a hairline and a circular arrow, 1 px lines.
pub(crate) fn paint_loop_corner(window: &mut Window, x1: f32, y0: f32, ink: theme::Col) {
    use editor_core::edit::LOOP_GRAB;
    window.paint_quad(fill(rect(x1 - LOOP_GRAB, y0 + 3.0, theme::LINE_W, NAME_H - 6.0), Hsla { a: 0.25, ..hex(ink) }));
    let (cx, cy, r) = (x1 - LOOP_GRAB / 2.0, y0 + NAME_H / 2.0, 3.5f32);
    let at = |deg: f32, rr: f32| { let a = deg.to_radians(); gpui::point(px(cx + rr * a.cos()), px(cy + rr * a.sin())) };
    let color = Hsla { a: 0.85, ..hex(ink) };
    let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W));
    pb.move_to(at(-40.0, r));
    for i in 1..=12 { pb.line_to(at(-40.0 + i as f32 * 25.0, r)); }
    if let Ok(p) = pb.build() { window.paint_path(p, color); }
    // The arrow's head at the arc's end (260°), pointing along it.
    let a = 260f32.to_radians();
    let (ex, ey, tx, ty, nx, ny) = (cx + r * a.cos(), cy + r * a.sin(), -a.sin(), a.cos(), a.cos(), a.sin());
    let mut pb = gpui::PathBuilder::fill();
    pb.move_to(gpui::point(px(ex + tx * 2.5), px(ey + ty * 2.5)));
    pb.line_to(gpui::point(px(ex + nx * 2.0), px(ey + ny * 2.0)));
    pb.line_to(gpui::point(px(ex - nx * 2.0), px(ey - ny * 2.0)));
    pb.close();
    if let Ok(p) = pb.build() { window.paint_path(p, color); }
}

/// How strong a clip's name is on its color: the theme's `track-use` clip-name, faint (0.45) so the clip reads first
/// (the piano roll's note names too, Leo 2026-12-04, "maybe same faint text color as on clips"); solid in Paper · Live
/// contrast.
pub(crate) fn clip_name_a() -> f32 { theme::track_clip_name() }
/// A clip's name as its name bar shows it: "Locked · Muted · Name" (main.tsx's clip label).
fn clip_label(c: &project::Clip) -> String {
    format!("{}{}{}", if c.lock { "Locked · " } else { "" }, if c.mute { "Muted · " } else { "" }, c.name)
}

/// One clip as the arrangement paints it, for the component lab (src/lab "Waveforms"): the same painter, the clip from
/// its start across `bounds`, `peaks` under the clip's own hash (none: the flat line of audio not here yet). `take`: on
/// a take lane; `folded`: on a closed group's row; `handles`: the fade handles of a selected clip.
#[allow(clippy::too_many_arguments)]
pub fn paint_lab_clip(c: &project::Clip, color: u32, midi: bool, peaks: Option<project::Peaks>, take: bool, folded: bool, handles: bool, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    use std::collections::{BTreeSet, HashMap, HashSet};
    let mut have = HashMap::new();
    if let (Some(h), Some(p)) = (&c.hash, peaks) { have.insert(h.clone(), p); }
    let project = project::Project { name: String::new(), bpm: 120.0, tracks: vec![], returns: vec![] };
    let data = super::open::data_of(project, HashMap::new(), false, std::sync::Arc::new(Mutex::new(have)), &HashSet::new(), &HashSet::new(), &BTreeSet::new(), &[], &HashMap::new());
    let (ax, y, aw, h) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width), f32::from(bounds.size.height));
    let ppb = aw as f64 / c.len_beats.max(1e-6);
    // As draw_all: a pixel's gap at the clip's start, so touching clips read apart.
    let (x0, x1) = (ax + 1.0, ax + aw);
    let peaks = data.peaks.lock().unwrap().clone();
    paint_clip(&data, &peaks, color, false, false, midi, c, x0, y, x1 - x0, h, ax, aw, ppb, c.start_beats, &crate::grid::Grid::default().lines(&crate::ruler::Bars::steady(BEATS_PER_BAR), ppb, c.start_beats, c.start_beats + c.len_beats), take, folded, false, None, window, cx);
    let head = data.heads.lock().unwrap().get(&c.id).copied().unwrap_or(NAME_H);
    if !c.gain.is_empty() {
        let pts: Vec<(f32, f64)> = c.gain.iter().map(|(b, db)| (ax + (*b * ppb) as f32, *db)).collect();
        paint_gain(window, (x0, x1), y + head, y + h - 1.0, &pts);
    }
    if let Some(f) = &c.fades {
        paint_fades(window, (ax, x1), (x0, x1), y + head, y + h - 1.0, f.0.map(|b| (b * ppb) as f32), &f.1, handles, handles, c.color.unwrap_or(color), head, [c.xfade.is_some(), c.xf_tail]);
    }
}

/// Seconds from the project's start to `beat` along the tempo track's changes (steps and straight ramps; none: `bpm`).
/// Live's time ruler along the foot of the tracks (Leo 2026-12-03, "maybe time timeline indicators to the bottom?"; was in
/// the ruler's play strip, R8): minutes and seconds from the project's start along the tempo map, a label every 1, 2, 5,
/// 10, 30 or 60 s as the zoom leaves room, the same view as the lanes above it.
pub fn paint_time_foot(tempo: Option<&super::TempoOv>, bpm: f64, v: View, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let dpr = window.scale_factor().max(1.0);
    let v = View { x_beats: ((v.x_beats * v.ppb * dpr as f64).round()) / (v.ppb * dpr as f64), ..v };
    let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (ax, aw) = (ox + v.lanes_x(), (w - v.lanes_x()).max(0.0));
    window.paint_quad(fill(bounds, hex(theme::FILL_2_SOLID)));
    // Only over the lanes, a hairline (Leo 2026-12-04, pin 82: no line under the headers).
    window.paint_quad(fill(rect(ax, oy, aw, 1.0 / dpr), line::Grid::Bar.color()));
    let left = v.x_beats;
    let right = left + aw as f64 / v.ppb;
    let x_of = |beat: f64| ax + ((beat - left) * v.ppb) as f32;
    window.with_content_mask(Some(ContentMask { bounds: rect(ax, oy, aw, h) }), |window| {
        let secs = |beat: f64| secs_at(tempo, bpm, beat);
        let (s0, s1) = (secs(left.max(0.0)), secs(right.max(0.0)));
        let px_per_s = if s1 > s0 { aw as f64 / (s1 - s0) } else { 0.0 };
        let Some(every) = [1.0f64, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0].into_iter().find(|e| e * px_per_s >= 52.0) else { return };
        let mut t = (s0 / every).floor() * every;
        let mut beat = beat_at_secs(tempo, bpm, t);
        while beat <= right {
            let x = (x_of(beat) * dpr).round() / dpr;
            if x >= ax - 40.0 {
                window.paint_quad(fill(rect(x, oy + 1.0, 1.0, 4.0), hex(theme::RULER_TICK)));
                let ts = t.round() as i64;
                text(window, cx, &format!("{}:{:02}", ts / 60, ts % 60), x + 3.0, oy + (h - theme::T_XS - 4.0) / 2.0 + 0.5, theme::T_XS, hex(theme::FG_3));
            }
            t += every;
            beat = beat_at_secs(tempo, bpm, t);
        }
    });
}

/// No allocation: the ruler draws it every frame.
fn secs_at(t: Option<&super::TempoOv>, bpm: f64, beat: f64) -> f64 {
    let Some(t) = t else { return beat * 60.0 / bpm.max(1.0) };
    let (mut at, mut b, mut secs) = (0.0f64, t.bpm0.max(1.0), 0.0f64);
    for &(tick, to, ramp, _, _) in &t.pts {
        let next = tick / project::PPQ;
        if next >= beat { return secs + seg_secs(beat - at, b, if ramp { b + (to - b) * ((beat - at) / (next - at).max(1e-9)) } else { b }); }
        secs += seg_secs(next - at, b, if ramp { to } else { b });
        at = next;
        b = to.max(1.0);
    }
    secs + (beat - at) * 60.0 / b
}
/// Seconds over `len` beats while the tempo goes straight from `a` to `b` BPM.
fn seg_secs(len: f64, a: f64, b: f64) -> f64 {
    if len <= 0.0 { return 0.0; }
    if (b - a).abs() < 1e-6 { return len * 60.0 / a; }
    len * 60.0 / (b - a) * (b / a).ln()
}
/// The beat at `secs` (the inverse of `secs_at`, by halving: a few dozen steps, a label's worth of work).
fn beat_at_secs(t: Option<&super::TempoOv>, bpm: f64, secs: f64) -> f64 {
    if t.is_none() { return secs * bpm.max(1.0) / 60.0; }
    let (mut lo, mut hi) = (0.0f64, secs * 400.0 / 60.0 + 1.0);
    for _ in 0..40 { let mid = (lo + hi) / 2.0; if secs_at(t, bpm, mid) < secs { lo = mid } else { hi = mid } }
    (lo + hi) / 2.0
}

/// How far a clip's waveform goes from its color toward black: the theme's `track-use` ink, 0.75 in Graphite (Leo
/// 2026-12-02, V2 on the lab, darker than 0.55); the component lab's render variants set their own around one paint
/// (`with_lab_look`), NaN meaning the theme's.
static LAB_INK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x7fc0_0000);
fn wave_ink() -> f32 {
    let v = f32::from_bits(LAB_INK.load(std::sync::atomic::Ordering::Relaxed));
    if v.is_nan() { theme::track_ink() } else { v }
}

/// Paints with another waveform ink and Waveform Zoom for the lab's variants, then puts both back.
pub fn with_lab_look(ink: f32, zoom: f32, f: impl FnOnce()) {
    use std::sync::atomic::Ordering::Relaxed;
    let (ink0, zoom0) = (LAB_INK.load(Relaxed), crate::navgrab::wave_zoom());
    LAB_INK.store(ink.to_bits(), Relaxed);
    crate::navgrab::set_wave_zoom(zoom);
    f();
    LAB_INK.store(ink0, Relaxed);
    crate::navgrab::set_wave_zoom(zoom0);
}

/// Every how many bars a bar line is drawn: each while a bar is 8 px or more, thinned when zoomed far out.
fn bar_step(bars: &crate::ruler::Bars, ppb: f32) -> i64 {
    let px = ppb * bars.runs.iter().map(|r| r.len).fold(f64::INFINITY, f64::min) as f32;
    if px >= 8.0 { 1 } else { (8.0 / px).ceil() as i64 }
}
/// The zebra's lighter stretches (beats from, to): every other `step` bars of the bar lines, by the signatures.
fn zebra(lines: &[(f64, i64)], step: i64, right: f64) -> Vec<(f64, f64)> {
    lines.iter().enumerate().filter(|(_, (_, bar))| bar.div_euclid(step).rem_euclid(2) == 1)
        .map(|(k, &(b, _))| (b, lines.get(k + 1).map_or(right, |l| l.0))).collect()
}
/// The project's bars (its signature changes), or 4/4 without a song.
fn ruler_bars(ov: &Overlay) -> crate::ruler::Bars {
    match ov.song.as_ref().and_then(|s| s.tempo.as_ref()) { Some(m) => crate::ruler::Bars::of_map(m), None => crate::ruler::Bars::steady(BEATS_PER_BAR) }
}
/// The ruler's marks by the project's tempo map, or 4/4 at the first tempo without one.
fn ruler_marks(ov: &Overlay, left: f64, right: f64, ppb: f64, bpm: f64) -> Vec<crate::ruler::Mark> {
    match ov.song.as_ref().and_then(|s| s.tempo.as_ref().map(|m| (m, s.rate))) {
        Some((m, rate)) => crate::ruler::marks_map(left, right, ppb, m, rate),
        None => crate::ruler::marks(left, right, ppb, bpm, BEATS_PER_BAR),
    }
}

#[cfg(test)]
mod note_px_tests {
    use super::note_px;

    #[test]
    fn a_note_on_a_grid_line_starts_a_device_pixel_after_it() {
        // A line at x = 100.3 is drawn on the device pixel 100.5 (2x); the note starts on the next one.
        let (x, w) = note_px(100.3, 120.0, 2.0, (0.0, 500.0));
        assert_eq!(x, 101.0);
        assert_eq!(x + w, 119.5, "and stops a device pixel before the next line");
        assert_eq!(note_px(10.0, 10.2, 2.0, (0.0, 500.0)).1, 0.5, "never thinner than a device pixel");
    }

    #[test]
    fn a_device_pixel_note_at_the_clip_end_stays_inside_the_clip() {
        // At 1x a clip and its note both span 100..101: the inset alone would put the note at 101, outside.
        let (x, w) = note_px(100.0, 101.0, 1.0, (100.0, 101.0));
        assert_eq!((x, w), (100.0, 1.0));
    }
}

#[cfg(test)]
mod line_tests {
    /// Leo 2026-12-10, "overlay lines": the ruler's notches stop at a bar number's words, before and after it.
    #[test]
    fn a_ruler_notch_never_crosses_a_bar_number() {
        let words = [(104.0, 118.0)];
        assert!(!super::clear_of(&words, 110.0), "inside the digits");
        assert!(!super::clear_of(&words, 119.5), "a pixel past them");
        assert!(super::clear_of(&words, 125.0), "clear of them");
        assert!(super::clear_of(&words, 100.0), "the bar's own line, before its number");
    }

    #[test]
    fn main_has_no_line_under_it_over_empty_space() {
        assert!(!super::line_under_main(0));
        assert!(super::line_under_main(1));
    }
}

#[cfg(test)]
mod picked_tests {
    /// Leo 2026-12-08: selecting a clip changes neither its color nor its waveform's ink.
    #[test]
    fn selecting_a_clip_keeps_its_colors() {
        let c = 0xd0_60_40;
        let (a, b) = (super::clip_colors(c, false), super::clip_colors(c, true));
        assert_eq!(a.0, b.0);
        assert_eq!(a.1, b.1);
    }

    /// 4a: a ghost is its clip's color at half strength, not the accent.
    #[test]
    fn a_ghost_is_its_clips_color_at_half() {
        let g = super::ghost_fill(0xd0_60_40);
        let c = super::hex(0xd0_60_40);
        assert_eq!((g.h, g.s, g.l, g.a), (c.h, c.s, c.l, 0.5));
    }
}
