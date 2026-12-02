//! Session View looks to pick from (Leo 2026-12-02, a pin on the lab's Session View shot: "show options, smaller,
//! thin lines"). Mini Session Views drawn here in the theme's tokens, the same set in each: Drums, Bass, Keys and
//! Vocals, scenes Intro to Outro, some clips, the Bass playing, the Keys queued, the Stop row. S1 is today's (sizes
//! from editor_core::session_view::layout: 124 pt columns, 40 pt slots, 4 pt gaps, boxed slots).
use super::{Lab, say, section};
use crate::kit::theme;
use gpui::{AnyElement, Bounds, Context, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div, fill, point, px, size};

const TRACKS: [(&str, usize); 4] = [("Drums", 0), ("Bass", 1), ("Keys", 2), ("Vocals", 3)];
const SCENES: [&str; 5] = ["Intro", "Verse", "Chorus", "Bridge", "Outro"];
/// (track, scene, clip name): the filled slots.
const CLIPS: [(usize, usize, &str); 11] = [
    (0, 1, "Beat A"), (0, 2, "Beat B"), (0, 3, "Fill"), (0, 4, "Beat A"),
    (1, 1, "Bass line"), (1, 2, "Bass line 2"),
    (2, 0, "Pad"), (2, 2, "Chords"), (2, 3, "Chords 2"),
    (3, 2, "Hook"), (3, 4, "Ad libs"),
];
const PLAYING: (usize, usize) = (1, 2);
const QUEUED: (usize, usize) = (2, 3);

#[derive(Clone, Copy)]
enum Look {
    /// Today: boxed slots 40 tall, 4 apart, heads with their buttons, a name bar on each clip.
    Now,
    /// Smaller slots (20 tall), 1 px lines between them.
    Small,
    /// No slot boxes: a 1 px grid, filled slots in the track color.
    Grid,
    /// Live: a clip is a thin bar with its name, an empty slot a faint square.
    Bars,
    /// Compact heads (the name only) and thin lines.
    CompactHeads,
    /// Together: compact heads, 22 tall rows on a 1 px grid, clips as color bars with their names.
    Best,
}

fn track(k: usize) -> u32 { theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize] }
fn rr(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x), px(y)), size(px(w), px(h))) }
fn clip_at(t: usize, s: usize) -> Option<&'static str> { CLIPS.iter().find(|c| c.0 == t && c.1 == s).map(|c| c.2) }

fn mixc(a: u32, b: u32, t: f32) -> gpui::Hsla { super::waves::mix_col(a, b, t) }

/// A small triangle (play) at (x, y), `s` tall.
fn tri(window: &mut Window, x: f32, y: f32, s: f32, c: gpui::Hsla) {
    let mut pb = gpui::PathBuilder::fill();
    pb.move_to(point(px(x), px(y)));
    pb.line_to(point(px(x + s * 0.85), px(y + s / 2.0)));
    pb.line_to(point(px(x), px(y + s)));
    pb.close();
    if let Ok(p) = pb.build() { window.paint_path(p, c); }
}

fn text(window: &mut Window, cx: &mut gpui::App, s: &str, x: f32, y: f32, sz: f32, c: gpui::Hsla) { crate::app::lab_text(window, cx, s, x, y, sz, c) }

fn paint(look: Look, b: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let (x0, y0, w) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width));
    window.paint_quad(fill(b, theme::c(theme::PAGE)));
    // Sizes per look: column width, slot height, gap, head height, scene column width.
    let (col, slot, gap, head, scene_w) = match look {
        Look::Now => (124.0, 40.0, 4.0, 35.0, 156.0),
        Look::Small => (124.0, 20.0, 1.0, 35.0, 156.0),
        Look::Grid => (124.0, 24.0, 0.0, 35.0, 156.0),
        Look::Bars => (124.0, 22.0, 2.0, 35.0, 156.0),
        Look::CompactHeads => (124.0, 24.0, 0.0, 22.0, 120.0),
        Look::Best => (124.0, 22.0, 0.0, 22.0, 120.0),
    };
    let grid_lines = matches!(look, Look::Small | Look::Grid | Look::CompactHeads | Look::Best);
    let line = theme::c(theme::FILL_2_SOLID);
    let left = x0 + 8.0;
    let scene_x = x0 + w - scene_w - 8.0;
    // Column heads.
    for (k, (name, c)) in TRACKS.iter().enumerate() {
        let x = left + k as f32 * (col + if grid_lines { 0.0 } else { gap });
        let hb = if matches!(look, Look::CompactHeads | Look::Best) { (x, y0 + 2.0, col - 1.0, head - 4.0) } else { (x, y0 + 6.0, col, 26.0) };
        window.paint_quad(fill(rr(hb.0, hb.1, hb.2, hb.3), theme::c(theme::FILL_2_SOLID)));
        window.paint_quad(fill(rr(hb.0, hb.1, 3.0, hb.3), theme::c(track(*c))));
        let sz = if matches!(look, Look::CompactHeads | Look::Best) { theme::T_SM } else { theme::T_BASE };
        text(window, cx, name, hb.0 + 9.0, hb.1 + (hb.3 - sz) / 2.0 - 2.0, sz, theme::c(theme::FG));
        if !matches!(look, Look::CompactHeads | Look::Best) {
            // Today's head buttons: record, the number and S on the right.
            for (i, w2) in [(0usize, 18.0f32), (1, 18.0), (2, 18.0)] {
                let bx = hb.0 + hb.2 - 4.0 - (3 - i) as f32 * (w2 + 2.0);
                window.paint_quad(fill(rr(bx, hb.1 + 4.0, w2, hb.3 - 8.0), theme::c(theme::FILL_3_SOLID)));
            }
        }
    }
    // The scenes' column head.
    window.paint_quad(fill(rr(scene_x, y0 + if matches!(look, Look::CompactHeads | Look::Best) { 2.0 } else { 6.0 }, scene_w, if matches!(look, Look::CompactHeads | Look::Best) { head - 4.0 } else { 26.0 }), theme::c(theme::FILL_2_SOLID)));
    text(window, cx, "Main", scene_x + 6.0, y0 + if matches!(look, Look::CompactHeads | Look::Best) { 5.0 } else { 11.0 }, theme::T_SM, theme::c(theme::FG));
    let top = y0 + head;
    let row = slot + gap;
    let ncols = TRACKS.len();
    let grid_w = ncols as f32 * col;
    if grid_lines {
        // A 1 px grid: a line under each row and beside each column.
        let lines_h = SCENES.len() as f32 * row;
        for s in 0..=SCENES.len() { window.paint_quad(fill(rr(left, top + s as f32 * row, grid_w, 1.0), line)); }
        for k in 0..=ncols { window.paint_quad(fill(rr(left + k as f32 * col, top, 1.0, lines_h), line)); }
    }
    for (s, scene) in SCENES.iter().enumerate() {
        let y = top + s as f32 * row + if grid_lines { 1.0 } else { 0.0 };
        let sh = if grid_lines { slot - 1.0 } else { slot };
        for (k, (_, c)) in TRACKS.iter().enumerate() {
            let x = left + k as f32 * (col + if grid_lines { 0.0 } else { gap }) + if grid_lines { 1.0 } else { 0.0 };
            let cw = if grid_lines { col - 1.0 } else { col };
            let color = track(*c);
            let playing = (k, s) == PLAYING;
            let queued = (k, s) == QUEUED;
            match (clip_at(k, s), look) {
                (Some(name), Look::Now) => {
                    window.paint_quad(fill(rr(x, y, cw, sh), mixc(color, theme::PAGE.rgb, 0.15)));
                    window.paint_quad(fill(rr(x, y, cw, 16.0), theme::c(color)));
                    tri(window, x + 6.0, y + 4.0, 8.0, theme::c(if playing { theme::LEVEL } else { theme::PAGE }));
                    text(window, cx, name, x + 18.0, y + 1.0, theme::T_XS, theme::c(theme::PAGE));
                    // A faint wave stand-in under the name bar.
                    window.paint_quad(fill(rr(x + 4.0, y + 24.0, cw - 8.0, 6.0), mixc(color, theme::EDGE.rgb, 0.45)));
                }
                (Some(name), Look::Small) => {
                    window.paint_quad(fill(rr(x, y, cw, sh), theme::c(color)));
                    tri(window, x + 5.0, y + (sh - 7.0) / 2.0, 7.0, theme::c(if playing { theme::LEVEL } else { theme::PAGE }));
                    text(window, cx, name, x + 16.0, y + (sh - theme::T_XS) / 2.0 - 2.0, theme::T_XS, theme::c(theme::PAGE));
                }
                (Some(name), Look::Grid) | (Some(name), Look::CompactHeads) => {
                    window.paint_quad(fill(rr(x, y, cw, sh), theme::c(color)));
                    tri(window, x + 6.0, y + (sh - 8.0) / 2.0, 8.0, theme::c(if playing { theme::LEVEL } else { theme::PAGE }));
                    text(window, cx, name, x + 18.0, y + (sh - theme::T_XS) / 2.0 - 2.0, theme::T_XS, theme::c(theme::PAGE));
                }
                (Some(name), Look::Bars) | (Some(name), Look::Best) => {
                    // A thin bar of the track's color on the left, the name beside it, the slot a soft fill.
                    window.paint_quad(fill(rr(x, y, cw, sh), mixc(color, theme::PAGE.rgb, 0.72)));
                    window.paint_quad(fill(rr(x, y, 3.0, sh), theme::c(color)));
                    tri(window, x + 8.0, y + (sh - 7.0) / 2.0, 7.0, theme::c(if playing { theme::LEVEL } else { theme::FG_2 }));
                    text(window, cx, name, x + 19.0, y + (sh - theme::T_XS) / 2.0 - 2.0, theme::T_XS, theme::c(theme::FG));
                }
                (None, Look::Now) => {
                    window.paint_quad(fill(rr(x, y, cw, sh), theme::c(theme::FILL_2_SOLID)));
                    window.paint_quad(fill(rr(x + 1.0, y + 1.0, cw - 2.0, sh - 2.0), theme::c(theme::PAGE)));
                    window.paint_quad(fill(rr(x + cw / 2.0 - 4.0, y + sh / 2.0 - 4.0, 8.0, 8.0), theme::c(theme::FILL_2_TWICE_SOLID)));
                }
                (None, Look::Bars) | (None, Look::Best) => {
                    window.paint_quad(fill(rr(x + 6.0, y + sh / 2.0 - 3.0, 6.0, 6.0), theme::c(theme::FILL_2_SOLID)));
                }
                (None, _) => {}
            }
            if playing {
                // The play progress along the slot's foot.
                window.paint_quad(fill(rr(x, y + sh - 2.0, cw * 0.4, 2.0), theme::c(theme::WHITE)));
            }
            if queued {
                // Queued: the triangle blinks in the real thing; here a 1 px ring in the level color.
                let c = theme::c(theme::LEVEL);
                for (a, b2, ww, hh) in [(x, y, cw, 1.0), (x, y + sh - 1.0, cw, 1.0), (x, y, 1.0, sh), (x + cw - 1.0, y, 1.0, sh)] {
                    window.paint_quad(fill(rr(a, b2, ww, hh), c));
                }
            }
        }
        // The scene's launch and name.
        let sy = y;
        if !grid_lines { window.paint_quad(fill(rr(scene_x, sy, scene_w, sh), theme::c(theme::FILL_2_SOLID))); }
        else { window.paint_quad(fill(rr(scene_x, top + s as f32 * row, scene_w, 1.0), line)); }
        tri(window, scene_x + 8.0, sy + (sh - 8.0) / 2.0, 8.0, theme::c(theme::FG_2));
        text(window, cx, scene, scene_x + 20.0, sy + (sh - theme::T_SM) / 2.0 - 2.0, theme::T_SM, theme::c(theme::FG));
    }
    // The Stop row.
    let stop_y = top + SCENES.len() as f32 * row + 4.0;
    let stop_h = if matches!(look, Look::Now) { 26.0 } else { 18.0 };
    for k in 0..ncols {
        let x = left + k as f32 * (col + if grid_lines { 0.0 } else { gap });
        if matches!(look, Look::Now) { window.paint_quad(fill(rr(x, stop_y, col, stop_h), theme::c(theme::FILL_2_SOLID))); }
        let on = k == PLAYING.0;
        window.paint_quad(fill(rr(x + 10.0, stop_y + stop_h / 2.0 - 4.0, 8.0, 8.0), theme::c(if on { theme::LEVEL } else { theme::FG_2 })));
        text(window, cx, "Stop", x + 24.0, stop_y + (stop_h - theme::T_SM) / 2.0 - 2.0, theme::T_SM, theme::c(if on { theme::FG } else { theme::FG_2 }));
    }
}

fn height(look: Look) -> f32 {
    let (slot, gap, head) = match look { Look::Now => (40.0, 4.0, 35.0), Look::Small => (20.0, 1.0, 35.0), Look::Grid => (24.0, 0.0, 35.0), Look::Bars => (22.0, 2.0, 35.0), Look::CompactHeads => (24.0, 0.0, 22.0), Look::Best => (22.0, 0.0, 22.0) };
    head + SCENES.len() as f32 * (slot + gap) + 4.0 + if matches!(look, Look::Now) { 26.0 } else { 18.0 } + 6.0
}

pub fn session_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let looks = [
        (Look::Now, "S1 · now: boxed 40 pt slots, 4 pt apart, heads with their buttons"),
        (Look::Small, "S2 · smaller: 20 pt slots, 1 px lines"),
        (Look::Grid, "S3 · no slot boxes: a 1 px grid, clips in the track color"),
        (Look::Bars, "S4 · Live: a clip is a thin bar and its name, an empty slot a faint square"),
        (Look::CompactHeads, "S5 · compact heads (the name only), thin lines"),
        (Look::Best, "S6 · together: compact heads, 22 pt rows on a 1 px grid, clips as color bars (rec)"),
    ];
    let mut col = div().flex().flex_col();
    for (look, label) in looks {
        say(lab, format!("Session View options · {label}"));
        let h = height(look);
        col = col.child(div().flex().items_start().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(2.))
            .child(div().w(px(theme::H_TRACK * 3.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label))
            .child(canvas(|_, _, _| (), move |b, _, window, cx| paint(look, b, window, cx)).w(px(theme::H_TRACK * 11.0)).h(px(h)).flex_none()));
    }
    let more = more_s5(lab);
    let scenes = scenes_column(lab);
    div().flex().flex_col()
        .child(section("Session View: slot size, lines and heads (4 tracks, 5 scenes; the Bass plays, the Keys are queued)", col))
        .child(section("More of S5: each row adds one change to the one above", more))
        .child(section("The scenes column, on S5c", scenes))
        .into_any_element()
}

// ---------- More of S5 (Leo leans to S5, "more of S5 first"): each row adds one change to the one above it.

/// S5 with its variations stacked: 1 heads underlined in the track color, 2 slots 18 pt, 3 clips as color bars with
/// names at 10 px 45 %, 4 empty slots drawn as nothing and a narrower scene column with numbers, 5 the playing clip
/// marked only by a thin progress line and the queued one by a dashed outline.
/// How the scenes column is drawn (Leo on S5c's scene column: "doesnt fit well"). `Auto` is the More-of-S5 rows' own.
#[derive(Clone, Copy, PartialEq)]
enum Sc { Auto, Now, Narrow, Labels, Chips, Track, Color }

fn paint_s5(level: u8, b: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) { paint_s5_sc(level, Sc::Auto, b, window, cx) }

fn paint_s5_sc(level: u8, sc: Sc, b: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let (x0, y0, w) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width));
    window.paint_quad(fill(b, theme::c(theme::PAGE)));
    let col = 124.0;
    let slot = if level >= 2 { 18.0 } else { 24.0 };
    let head = 22.0;
    let scene_w = match sc { Sc::Auto => if level >= 4 { 96.0 } else { 120.0 }, Sc::Now => 120.0, Sc::Narrow => 84.0, Sc::Labels => 24.0, Sc::Chips => 0.0, Sc::Track | Sc::Color => col };
    let line = theme::c(theme::FILL_2_SOLID);
    // Labels: the scenes' names in a row-label column left of the tracks, the play triangles on the right.
    let left = x0 + 8.0 + if sc == Sc::Labels { 56.0 } else { 0.0 };
    let scene_x = match sc { Sc::Track | Sc::Color => left + TRACKS.len() as f32 * col, _ => x0 + w - scene_w - 8.0 };
    for (k, (name, c)) in TRACKS.iter().enumerate() {
        let x = left + k as f32 * col;
        if level >= 1 {
            text(window, cx, name, x + 6.0, y0 + 3.0, theme::T_SM, theme::c(theme::FG));
            window.paint_quad(fill(rr(x + 1.0, y0 + head - 3.0, col - 2.0, 2.0), theme::c(track(*c))));
        }
    }
    match sc {
        Sc::Track | Sc::Color => {
            text(window, cx, "Scenes", scene_x + 6.0, y0 + 3.0, theme::T_SM, theme::c(theme::FG));
            window.paint_quad(fill(rr(scene_x + 1.0, y0 + head - 3.0, col - 2.0, 2.0), theme::c(theme::FG_3)));
        }
        Sc::Chips | Sc::Labels => {}
        _ => text(window, cx, "Main", scene_x + 6.0, y0 + 3.0, theme::T_SM, theme::c(theme::FG)),
    }
    let top = y0 + head;
    let ncols = TRACKS.len();
    let grid_w = ncols as f32 * col;
    for s in 0..=SCENES.len() { window.paint_quad(fill(rr(left, top + s as f32 * slot, grid_w, 1.0), line)); }
    for k in 0..=ncols { window.paint_quad(fill(rr(left + k as f32 * col, top, 1.0, SCENES.len() as f32 * slot), line)); }
    for (s, scene) in SCENES.iter().enumerate() {
        let y = top + s as f32 * slot + 1.0;
        let sh = slot - 1.0;
        for (k, (_, c)) in TRACKS.iter().enumerate() {
            let x = left + k as f32 * col + 1.0;
            let cw = col - 1.0;
            let color = track(*c);
            let (playing, queued) = ((k, s) == PLAYING, (k, s) == QUEUED);
            match clip_at(k, s) {
                Some(name) => {
                    window.paint_quad(fill(rr(x, y, cw, sh), theme::c(color)));
                    let (sz, ink) = if level >= 3 { (theme::T_MICRO, theme::ca(theme::PAGE, 0.45)) } else { (theme::T_XS, theme::c(theme::PAGE)) };
                    let tx = if level >= 5 { x + 5.0 } else { tri(window, x + 5.0, y + (sh - 7.0) / 2.0, 7.0, theme::c(if playing { theme::LEVEL } else { theme::PAGE })); x + 16.0 };
                    text(window, cx, name, tx, y + (sh - sz) / 2.0 - 2.0, sz, ink);
                }
                None if level < 4 => window.paint_quad(fill(rr(x + 6.0, y + sh / 2.0 - 3.0, 6.0, 6.0), line)),
                None => {}
            }
            if playing { window.paint_quad(fill(rr(x, y + sh - if level >= 5 { 1.0 } else { 2.0 }, cw * 0.4, if level >= 5 { 1.0 } else { 2.0 }), theme::c(theme::WHITE))); }
            if queued {
                let c = theme::c(theme::LEVEL);
                if level >= 5 {
                    // Dashed: 3 on, 3 off, round the slot (it blinks in the app; drawn still here).
                    let mut d = 0.0;
                    while d < cw { window.paint_quad(fill(rr(x + d, y, 3.0f32.min(cw - d), 1.0), c)); window.paint_quad(fill(rr(x + d, y + sh - 1.0, 3.0f32.min(cw - d), 1.0), c)); d += 6.0; }
                    let mut d = 0.0;
                    while d < sh { window.paint_quad(fill(rr(x, y + d, 1.0, 3.0f32.min(sh - d)), c)); window.paint_quad(fill(rr(x + cw - 1.0, y + d, 1.0, 3.0f32.min(sh - d)), c)); d += 6.0; }
                } else {
                    for (a, b2, ww, hh) in [(x, y, cw, 1.0), (x, y + sh - 1.0, cw, 1.0), (x, y, 1.0, sh), (x + cw - 1.0, y, 1.0, sh)] { window.paint_quad(fill(rr(a, b2, ww, hh), c)); }
                }
            }
        }
        match sc {
            Sc::Auto | Sc::Now => {
                window.paint_quad(fill(rr(scene_x, top + s as f32 * slot, scene_w, 1.0), line));
                tri(window, scene_x + 6.0, y + (sh - 7.0) / 2.0, 7.0, theme::c(theme::FG_2));
                let label = if sc == Sc::Auto && level >= 4 { format!("{}  {}", s + 1, scene) } else { scene.to_string() };
                text(window, cx, &label, scene_x + 17.0, y + (sh - theme::T_XS) / 2.0 - 2.0, theme::T_XS, theme::c(theme::FG));
            }
            Sc::Narrow => {
                window.paint_quad(fill(rr(scene_x, top + s as f32 * slot, scene_w, 1.0), line));
                tri(window, scene_x + 4.0, y + (sh - 7.0) / 2.0, 7.0, theme::c(theme::FG_2));
                text(window, cx, &format!("{} {}", s + 1, scene), scene_x + 15.0, y + (sh - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::ca(theme::FG, 0.45));
            }
            Sc::Labels => {
                text(window, cx, scene, x0 + 8.0, y + (sh - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::ca(theme::FG, 0.6));
                tri(window, scene_x + 8.0, y + (sh - 7.0) / 2.0, 7.0, theme::c(theme::FG_2));
            }
            Sc::Chips => {
                // A chip over the last column's right edge: the triangle and the name, on the float grey.
                let cw2 = 6.5 * scene.len() as f32 + 22.0;
                let cx0 = left + TRACKS.len() as f32 * col - cw2 / 2.0;
                window.paint_quad(fill(rr(cx0, y + 2.0, cw2, sh - 4.0), theme::c(theme::FILL_3_SOLID)));
                tri(window, cx0 + 5.0, y + (sh - 6.0) / 2.0, 6.0, theme::c(theme::FG_2));
                text(window, cx, scene, cx0 + 14.0, y + (sh - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::c(theme::FG));
            }
            Sc::Track | Sc::Color => {
                let (x, cw) = (scene_x + 1.0, col - 1.0);
                window.paint_quad(fill(rr(scene_x, top + s as f32 * slot, col, 1.0), line));
                window.paint_quad(fill(rr(scene_x + col, top + s as f32 * slot, 1.0, slot), line));
                let ink = if sc == Sc::Color {
                    // Each scene in a section color, as a clip.
                    window.paint_quad(fill(rr(x, y, cw, sh), theme::c(track(4 + s))));
                    theme::ca(theme::PAGE, 0.45)
                } else { theme::ca(theme::FG, 0.6) };
                tri(window, x + 5.0, y + (sh - 7.0) / 2.0, 7.0, if sc == Sc::Color { theme::ca(theme::PAGE, 0.6) } else { theme::c(theme::FG_2) });
                text(window, cx, scene, x + 16.0, y + (sh - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, ink);
            }
        }
    }
    let stop_y = top + SCENES.len() as f32 * slot + 4.0;
    for k in 0..ncols {
        let x = left + k as f32 * col;
        let on = k == PLAYING.0;
        window.paint_quad(fill(rr(x + 8.0, stop_y + 5.0, 8.0, 8.0), theme::c(if on { theme::LEVEL } else { theme::FG_2 })));
        text(window, cx, "Stop", x + 22.0, stop_y + 2.0, theme::T_SM, theme::c(if on { theme::FG } else { theme::FG_2 }));
    }
}

fn more_s5(lab: &mut Lab) -> AnyElement {
    let rows: [(u8, &str); 5] = [
        (1, "S5a · heads: the name over a thin line in the track color, no fill"),
        (2, "S5b · S5a with 18 pt slots"),
        (3, "S5c · S5b, clips as color bars with names at 10 px 45 % (as the timeline's names)"),
        (4, "S5d · S5c, empty slots drawn as nothing, a narrower scene column with numbers"),
        (5, "S5e · S5d, playing shown by a thin progress line only, queued by a dashed outline (rec)"),
    ];
    let mut col = div().flex().flex_col();
    for (level, label) in rows {
        say(lab, format!("Session View options · More of S5 · {label}"));
        let slot = if level >= 2 { 18.0 } else { 24.0 };
        let h = 22.0 + SCENES.len() as f32 * slot + 4.0 + 18.0 + 6.0;
        col = col.child(div().flex().items_start().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(2.))
            .child(div().w(px(theme::H_TRACK * 3.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label))
            .child(canvas(|_, _, _| (), move |b, _, window, cx| paint_s5(level, b, window, cx)).w(px(theme::H_TRACK * 11.0)).h(px(h)).flex_none()));
    }
    col.into_any_element()
}

fn scenes_column(lab: &mut Lab) -> AnyElement {
    let rows: [(Sc, &str); 6] = [
        (Sc::Now, "SC1 · now: Main over play and the name, a column of its own"),
        (Sc::Narrow, "SC2 · narrower, number and name at 10 px 45 % like clip names"),
        (Sc::Labels, "SC3 · the names as row labels on the left, only the play triangles on the right"),
        (Sc::Chips, "SC4 · no column: a chip per scene over the grid's right edge"),
        (Sc::Track, "SC5 · a column like a track's: head \"Scenes\" with a thin line, same width and lines (rec)"),
        (Sc::Color, "SC6 · C5 with each scene a color bar, as clips (section colors)"),
    ];
    let mut col = div().flex().flex_col();
    for (sc, label) in rows {
        say(lab, format!("Session View options · Scenes column · {label}"));
        let h = 22.0 + SCENES.len() as f32 * 18.0 + 4.0 + 18.0 + 6.0;
        col = col.child(div().flex().items_start().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(2.))
            .child(div().w(px(theme::H_TRACK * 3.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label))
            .child(canvas(|_, _, _| (), move |b, _, window, cx| paint_s5_sc(3, sc, b, window, cx)).w(px(theme::H_TRACK * 11.0)).h(px(h)).flex_none()));
    }
    col.into_any_element()
}
