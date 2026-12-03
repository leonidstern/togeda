//! Playheads to pick from (Leo 2026-12-02, a pin on the piano roll in Expanded view: "propose playhead designs", meaning
//! the playhead line everywhere): each design over the same stretch of the arrangement (the ruler, an audio and a MIDI
//! clip) and over the P2 roll. PH1 is today's (app/draw.rs "My playhead").
use super::{Lab, roll_opts, say, section, waves::{Algo, Sound, mix_col, paint_algo}};
use crate::kit::theme;
use crate::looping::{BARS_END, MARKERS_H};
use gpui::{AnyElement, App, BorderStyle, Bounds, Context, Corners, Edges, Hsla, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div, fill, point, px, quad, size, transparent_black};

#[derive(Clone, Copy, PartialEq)]
enum Head { Now, Thin, Accent, Glow, Live, Logic, Tracks, Tri(u8) }

fn r(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x), px(y)), size(px(w.max(0.0)), px(h.max(0.0)))) }
fn block(window: &mut Window, x: f32, y: f32, w: f32, h: f32, c: Hsla) { window.paint_quad(fill(r(x, y, w, h), c)); }

/// A triangle pointing down, `w` wide and `h` tall, its top edge at `top`, centered on the line at `x` (1 px wide).
fn tri(window: &mut Window, x: f32, top: f32, w: f32, h: f32, c: Hsla) {
    let mid = x + 0.5; // ds-ok: the line's center
    let mut pb = gpui::PathBuilder::fill();
    pb.move_to(point(px(mid - w / 2.0), px(top)));
    pb.line_to(point(px(mid + w / 2.0), px(top)));
    pb.line_to(point(px(mid), px(top + h)));
    pb.close();
    if let Ok(p) = pb.build() { window.paint_path(p, c); }
}

/// The playhead at `x`: its head in the ruler (from `cap`, the ruler's foot at `foot`), its line through the lanes,
/// each lane `(top, bottom, its track's color, over a clip)`.
fn paint_head(look: Head, window: &mut Window, x: f32, ruler: (f32, f32), cap: f32, lanes: &[(f32, f32, u32, bool)]) {
    let (rt, foot) = ruler;
    let (lt, lb) = (lanes.first().map_or(foot, |l| l.0), lanes.last().map_or(foot, |l| l.1));
    let white = theme::c(theme::WHITE);
    let fg = theme::c(theme::FG);
    let (tw, th) = (10.0, 7.0); // ds-ok: today's triangle, 10 x 7
    match look {
        Head::Now => {
            tri(window, x, cap, tw, th, white);
            block(window, x, cap, 1.0, foot - cap, white);
            block(window, x, lt, 1.0, lb - lt, fg);
        }
        Head::Thin => {
            let hair = 0.5; // ds-ok: one device pixel on a Retina screen
            tri(window, x, cap, 7.0, 5.0, fg); // ds-ok: a smaller triangle, 7 x 5
            block(window, x + 0.25, cap, hair, foot - cap, fg); // ds-ok: centered in the 1 px column
            block(window, x + 0.25, lt, hair, lb - lt, theme::c(theme::FG_2)); // ds-ok: centered in the 1 px column
        }
        Head::Accent => {
            let a = theme::c(theme::ACCENT);
            tri(window, x, cap, tw, th, a);
            block(window, x, cap, 1.0, lb - cap, a);
        }
        Head::Glow => {
            for (dx, w, al) in [(-4.0, 9.0, 0.08), (-1.0, 3.0, 0.14)] { block(window, x + dx, rt, w, lb - rt, theme::ca(theme::WHITE, al)); } // ds-ok: a soft band 9 px wide, brighter near the line
            tri(window, x, cap, tw, th, white);
            block(window, x, cap, 1.0, lb - cap, white);
        }
        Head::Live => {
            // Live: nothing down the ruler but a triangle at its foot, pointing at the line in the lanes.
            tri(window, x, foot - th - 1.0, tw, th, white); // ds-ok: over the ruler's bottom edge
            block(window, x, lt, 1.0, lb - lt, fg);
        }
        Head::Logic => {
            // Logic: a thin line with a small flag at the top of the ruler.
            window.paint_quad(quad(r(x - 4.0, cap, 9.0, 11.0), Corners::all(px(theme::R1)), white, Edges::default(), transparent_black(), BorderStyle::default())); // ds-ok: the flag, 9 x 11
            block(window, x, cap, 1.0, foot - cap, white);
            block(window, x, lt, 1.0, lb - lt, fg);
        }
        // PH1 with another head (Leo 2026-12-02, "i like this one but explore more options on triangle").
        Head::Tri(k) => {
            match k {
                1 => tri(window, x, cap, 7.0, 5.0, white), // ds-ok: small, 7 x 5
                2 => tri(window, x, cap, 14.0, 6.0, white), // ds-ok: wide and flat, 14 x 6
                3 => tri(window, x, cap, 8.0, 11.0, white), // ds-ok: narrow and tall, 8 x 11
                4 => {
                    // a pentagon: a square head with a point (Pro Tools' and Logic's playhead caps)
                    block(window, x - 4.0, cap, 9.0, 5.0, white); // ds-ok: the head's square part, 9 x 5
                    tri(window, x, cap + 5.0, 9.0, 4.0, white); // ds-ok: its point, 4 tall
                }
                5 => {
                    // outlined: the edge only, the line through it
                    let mid = x + 0.5; // ds-ok: the line's center
                    let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W));
                    pb.move_to(point(px(mid - 5.0), px(cap + 0.5))); // ds-ok: today's 10 x 7
                    pb.line_to(point(px(mid + 5.0), px(cap + 0.5)));
                    pb.line_to(point(px(mid), px(cap + 7.0)));
                    pb.close();
                    if let Ok(p) = pb.build() { window.paint_path(p, white); }
                }
                _ => tri(window, x, foot - 8.0, 10.0, 7.0, white), // ds-ok: today's, moved down to the play strip's foot
            }
            block(window, x, cap, 1.0, foot - cap, white);
            block(window, x, lt, 1.0, lb - lt, fg);
        }
        Head::Tracks => {
            tri(window, x, cap, tw, th, white);
            block(window, x, cap, 1.0, foot - cap, white);
            for &(a, b, c, on_clip) in lanes { block(window, x, a, 1.0, b - a, if on_clip { mix_col(c, theme::EDGE.rgb, 0.6) } else { theme::c(c) }); } // ds-ok: over its clip the color darkened as the waveform ink
        }
    }
}

/// Four bars of the arrangement (bars 9 to 12): the ruler as the app draws it, Drums (audio) and Bass (MIDI), the
/// playhead in the third bar.
fn paint_arr(look: Head, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (ox, oy, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let ruler = theme::H_RULER;
    let bar_w = w / 4.0; // ds-ok: four bars
    let x_of = |beat: f32| ox + beat * bar_w / 4.0; // ds-ok: four beats a bar
    let track = |k: usize| theme::TRACK[project::KEPT[k] as usize];
    // The ruler: sections strip, bar numbers, play strip.
    block(window, ox, oy, w, ruler, theme::c(theme::FILL_1_SOLID));
    block(window, ox, oy + MARKERS_H, w, BARS_END - MARKERS_H, theme::c(theme::FILL_3_SOLID));
    block(window, ox, oy + BARS_END, w, ruler - BARS_END, theme::c(theme::FILL_2_TWICE_SOLID));
    for k in 0..16 { // ds-ok: beats in four bars
        let x = x_of(k as f32).round();
        if k % 4 == 0 { // ds-ok: a bar
            block(window, x, oy + MARKERS_H, 1.0, BARS_END - MARKERS_H, theme::c(theme::RULER_TICK));
            block(window, x, oy + BARS_END, 1.0, ruler - BARS_END, theme::c(theme::FILL_2_SOLID));
            crate::app::lab_text(window, cx, &format!("{}", k / 4 + 9), x + 4.0, oy + MARKERS_H + 2.0, theme::T_XS, theme::c(theme::RULER_TEXT)); // ds-ok: bars 9-12, text inset
        } else {
            block(window, x, oy + BARS_END - 3.0, 1.0, 3.0, theme::c(theme::FILL_2_SOLID)); // ds-ok: a beat's notch
        }
    }
    block(window, ox, oy + ruler - 1.0, w, 1.0, theme::c(theme::EDGE));
    // The lanes: page grey, every other bar lighter, bar lines, a black line under each track.
    let lane_h = (h - ruler) / 2.0;
    let ly = oy + ruler;
    block(window, ox, ly, w, h - ruler, theme::c(theme::PAGE));
    for k in [1.0f32, 3.0] { block(window, x_of(k * 4.0), ly, bar_w, h - ruler, theme::ca(theme::WHITE, 0.025)); } // ds-ok: odd bars, the canvas zebra
    for k in 0..4 { block(window, x_of(k as f32 * 4.0).round(), ly, 1.0, h - ruler, theme::c(theme::FILL_2_SOLID)); } // ds-ok: bar lines
    for i in 0..2 { block(window, ox, ly + (i + 1) as f32 * lane_h - 1.0, w, 1.0, theme::c(theme::EDGE)); }
    // Drums: an audio clip over the whole stretch; Bass: a MIDI clip with white notes (M2d).
    paint_algo(Sound::Drums, track(0), Algo::Envelope, (0.0, 1.0), r(ox, ly + 1.0, w, lane_h - 2.0), window);
    let (my, mh) = (ly + lane_h + 1.0, lane_h - 2.0);
    window.paint_quad(quad(r(ox + 1.0, my, w - 2.0, mh), Corners::all(px(theme::R2)), theme::c(track(1)), Edges::default(), transparent_black(), BorderStyle::default()));
    let head = editor_core::edit::NAME_H;
    crate::app::lab_text(window, cx, "Bass line", ox + 5.0, my + 1.0, theme::T_XS, theme::c(theme::PAGE)); // ds-ok: text inset
    let body = (my + head, mh - head - 2.0); // ds-ok: a 2 px foot
    let notes: [(f32, f32, f32); 12] = [(0.0, 0.8, 0.3), (1.5, 0.4, 0.3), (2.0, 0.8, 0.6), (3.0, 0.8, 0.5), (4.0, 1.4, 0.0), (6.0, 0.8, 0.15), (7.0, 0.8, 0.3), (8.0, 0.8, 0.6), (10.0, 0.8, 0.75), (11.0, 0.8, 1.0), (12.0, 1.4, 0.15), (14.0, 1.6, 0.45)]; // ds-ok: a bass line (beat, length, height)
    for (beat, len, ht) in notes {
        let nh = 3.0; // ds-ok: a note row
        block(window, x_of(beat) + 1.0, body.0 + (1.0 - ht) * (body.1 - nh), bar_w / 4.0 * len - 2.0, nh, theme::c(theme::WHITE)); // ds-ok: notes inset 1 px
    }
    let x = x_of(9.5).round(); // ds-ok: the playhead in bar 11
    paint_head(look, window, x, (oy, oy + ruler), oy + MARKERS_H, &[(ly, ly + lane_h - 1.0, track(0), true), (ly + lane_h, ly + 2.0 * lane_h - 1.0, track(1), true)]);
}

/// The P2 roll with the playhead over it (the place Leo pinned).
fn paint_roll(look: Head, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    roll_opts::paint_p2(b, window, cx);
    let (ox, oy, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let gw = w - roll_opts::P2_KEYS;
    let x = (ox + roll_opts::P2_KEYS + gw * 9.5 / 16.0).round(); // ds-ok: the same beat as on the arrangement
    let bass = theme::TRACK[project::KEPT[1] as usize];
    let ruler = roll_opts::P2_RULER;
    // The roll's ruler is short: the head sits at its top.
    paint_head(look, window, x, (oy, oy + ruler), oy, &[(oy + ruler, oy + h - roll_opts::P2_LANE - 1.0, bass, false), (oy + h - roll_opts::P2_LANE, oy + h, bass, false)]);
}

fn opt(lab: &mut Lab, label: &str, look: Head) -> AnyElement {
    say(lab, format!("Playhead options · {label}"));
    let w = px(theme::H_TRACK * 7.5);
    div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
        .child(div().w(px(theme::H_TRACK * 2.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(canvas(|_, _, _| (), move |b, _, window, cx| paint_arr(look, b, window, cx)).w(w).h(px(theme::H_RULER + theme::H_TRACK * 2.0)).flex_none())
        .child(canvas(|_, _, _| (), move |b, _, window, cx| paint_roll(look, b, window, cx)).w(w).h(px(theme::H_RULER + theme::H_TRACK * 2.0)).flex_none())
        .into_any_element()
}

pub fn playhead_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let col = div().flex().flex_col()
        .child(opt(lab, "PH1 · now: a white triangle under the sections strip, a 1 pt line down the ruler and the lanes", Head::Now))
        .child(opt(lab, "PH2 · thinner: a half-point line (one Retina pixel), a smaller triangle, softer in the lanes", Head::Thin))
        .child(opt(lab, "PH3 · in the accent blue, triangle and line", Head::Accent))
        .child(opt(lab, "PH4 · a soft glow band the full height round the white line", Head::Glow))
        .child(opt(lab, "PH5 · Live's: no line in the ruler, a triangle at its foot, the line in the lanes (rec)", Head::Live))
        .child(opt(lab, "PH6 · Logic's: a thin line with a small flag at the top of the ruler", Head::Logic))
        .child(opt(lab, "PH7 · the line in the track's color: darkened over its clips, as is over the roll; white in the ruler", Head::Tracks));
    let heads = div().flex().flex_col()
        .child(opt(lab, "T1 · now: 10 x 7", Head::Now))
        .child(opt(lab, "T2 · smaller, 7 x 5", Head::Tri(1)))
        .child(opt(lab, "T3 · wide and flat, 14 x 6", Head::Tri(2)))
        .child(opt(lab, "T4 · narrow and tall, 8 x 11", Head::Tri(3)))
        .child(opt(lab, "T5 · a pentagon: a square head with a point (rec)", Head::Tri(4)))
        .child(opt(lab, "T6 · outlined", Head::Tri(5)))
        .child(opt(lab, "T7 · today's, at the play strip's foot instead of its top", Head::Tri(6)));
    div().flex().flex_col()
        .child(section("PH1's head: triangle shapes", heads))
        .child(section("The playhead over the arrangement (left) and the P2 piano roll (right)", col)).into_any_element()
}
