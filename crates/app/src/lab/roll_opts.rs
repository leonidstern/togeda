//! Piano roll looks to pick from (Leo 2026-12-02, a pin over the whole roll on the lab's Piano roll part: "show options
//! pls i dont like almost everything here"): the keys column, the grid, the notes and the velocity lane, each varied on
//! its own with the rest as today, then the recommended ones together. Drawn here in the roll's own tokens from the
//! same bass line as the shot (roll/paint.rs is the real painter); the first of each group is today's.
use super::{Lab, say, section, waves::mix_col};
use crate::kit::theme;
use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, App, BorderStyle, Bounds, Context, Corners, Div, Edges, Hsla, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div, fill, point, px, quad, size, transparent_black};

#[derive(Clone, Copy, PartialEq)]
enum Keys { Now, Named, NamesOnly, Stripes }
#[derive(Clone, Copy, PartialEq)]
enum Grid { Now, BarsBeats, Rows, Bare }
#[derive(Clone, Copy, PartialEq)]
enum Notes { Now, Outlined, Velocity, WideNames, NoNames }
#[derive(Clone, Copy, PartialEq)]
enum Vel { Now, Bars, Line, Small }

#[derive(Clone, Copy)]
struct Look { keys: Keys, grid: Grid, notes: Notes, vel: Vel }
const NOW: Look = Look { keys: Keys::Now, grid: Grid::Now, notes: Notes::Now, vel: Vel::Now };

/// The bass line of the shot (midi_setup's "Bass line", bars 5 to 8): (beat, pitch, velocity), each 0.9 beat long.
/// The velocities vary here so the velocity looks have something to show.
const LINE: [(f32, i64, u8); 16] = [
    (0.0, 45, 100), (1.5, 45, 70), (2.0, 48, 110), (3.0, 47, 80), (4.0, 41, 120), (5.5, 41, 64), (6.0, 43, 96), (7.0, 45, 84),
    (8.0, 48, 112), (9.5, 48, 60), (10.0, 50, 100), (11.0, 52, 90), (12.0, 43, 118), (13.5, 43, 72), (14.0, 47, 98), (15.0, 50, 86),
];
const LO: i64 = 41; // F1
const HI: i64 = 52; // E2
const LEN: f32 = 0.9;

fn black(p: i64) -> bool { matches!(p.rem_euclid(12), 1 | 3 | 6 | 8 | 10) }
fn name(p: i64) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", N[p.rem_euclid(12) as usize], p.div_euclid(12) - 2) // C3 = 60, as the roll names them
}
fn r(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x), px(y)), size(px(w.max(0.0)), px(h.max(0.0)))) }
fn block(window: &mut Window, x: f32, y: f32, w: f32, h: f32, c: Hsla) { window.paint_quad(fill(r(x, y, w, h), c)); }

fn paint_roll(look: Look, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (ox, oy, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let color = theme::TRACK[project::KEPT[1] as usize]; // the Bass's
    const RULER: f32 = 16.0;
    let keys_w = match look.keys { Keys::Now => 44.0, Keys::Named => 52.0, Keys::NamesOnly => 32.0, Keys::Stripes => 0.0 };
    let lane_h = if look.vel == Vel::Small { 22.0 } else { 40.0 };
    let (gx, gw) = (ox + keys_w, w - keys_w);
    let (gy, gb) = (oy + RULER, oy + h - lane_h - 1.0);
    let rows = (HI - LO + 1) as f32;
    let row = (gb - gy) / rows;
    let y_of = |p: i64| gy + (HI - p) as f32 * row;
    let beat_w = gw / 16.0;
    let x_of = |beat: f32| gx + beat * beat_w;
    block(window, ox, oy, w, h, theme::c(theme::PAGE));

    // The grid: rows, then the lines down it.
    for p in LO..=HI {
        let y = y_of(p);
        let shade = match look.grid {
            Grid::Now | Grid::BarsBeats => black(p).then(|| theme::c(theme::SUNK)),
            Grid::Rows => Some(if black(p) { theme::c(theme::SUNK_SOLID) } else { theme::c(theme::FILL_1) }),
            Grid::Bare => None,
        };
        if look.keys == Keys::Stripes && black(p) { block(window, gx, y, gw, row, theme::c(theme::SUNK_SOLID)); } else if let Some(c) = shade { block(window, gx, y, gw, row, c); }
        if look.grid == Grid::Rows { block(window, gx, y + row - 1.0, gw, 1.0, theme::c(theme::FILL_1)); }
        if look.grid == Grid::Now && p.rem_euclid(12) == 0 { block(window, gx, y + row - 1.0, gw, 1.0, theme::c(theme::FILL_2)); }
    }
    for k in 0..=64 {
        let x = (gx + k as f32 * beat_w / 4.0).round();
        let (bar, beat) = (k % 16 == 0, k % 4 == 0);
        let c = match look.grid {
            Grid::Now => Some(if bar { theme::FILL_4 } else if beat { theme::FILL_2 } else { theme::FILL_1 }),
            Grid::BarsBeats | Grid::Rows => if bar { Some(theme::FILL_4) } else if beat { Some(theme::FILL_1) } else { None },
            Grid::Bare => if bar { Some(theme::FILL_3) } else if beat { Some(theme::FILL_1) } else { None },
        };
        if let Some(c) = c { block(window, x, gy, 1.0, gb - gy, theme::c(c)); }
    }

    // The notes.
    let max_v = 127.0f32;
    for &(beat, p, v) in &LINE {
        let (x0, x1) = (x_of(beat), x_of(beat + LEN));
        let y = y_of(p);
        let nw = (x1 - x0 - 1.0).max(2.0);
        let nb = r(x0 + 0.5, y + 1.0, nw, row - 2.0);
        let vv = v as f32 / max_v;
        match look.notes {
            Notes::Now => window.paint_quad(fill(nb, theme::ca(color, 0.55 + 0.45 * vv)).corner_radii(px(theme::R1))),
            Notes::Outlined | Notes::WideNames | Notes::NoNames => window.paint_quad(quad(nb, Corners::all(px(theme::R2)), theme::c(color), Edges::all(px(theme::LINE_W)), mix_col(color, theme::EDGE.rgb, 0.45), BorderStyle::default())),
            Notes::Velocity => window.paint_quad(quad(nb, Corners::all(px(theme::R2)), theme::ca(color, ((0.2 + 0.8 * vv * vv) * 20.0).round() / 20.0), Edges::all(px(theme::LINE_W)), theme::c(color), BorderStyle::default())),
        }
        let room = match look.notes { Notes::NoNames => f32::MAX, Notes::WideNames => 60.0, _ => 34.0 };
        if x1 - x0 > room && row >= 9.0 {
            crate::app::lab_text(window, cx, &name(p), x0 + 4.0, y + (row - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::c(theme::PAGE));
        }
    }

    // The ruler over the grid: bar numbers.
    block(window, ox, oy, w, RULER, theme::c(theme::FILL_1_SOLID));
    block(window, ox, oy + RULER - 1.0, w, 1.0, theme::c(theme::EDGE));
    for bar in 0..4 {
        let x = x_of(bar as f32 * 4.0).round();
        block(window, x, oy + RULER * 0.5, 1.0, RULER * 0.5, theme::c(theme::RULER_TICK));
        crate::app::lab_text(window, cx, &format!("{}", bar + 5), x + 4.0, oy + 1.0, theme::T_XS, theme::c(theme::RULER_TEXT));
    }

    // The keys column.
    match look.keys {
        Keys::Now => {
            for p in LO..=HI {
                if black(p) { continue; }
                let y = y_of(p);
                block(window, ox, y, keys_w - 1.0, row, theme::c(theme::FG_2));
                if matches!(p.rem_euclid(12), 0 | 5) { block(window, ox, y + row - 1.0, keys_w - 1.0, 1.0, theme::c(theme::FILL_4_SOLID)); }
                if p.rem_euclid(12) == 0 { crate::app::lab_text(window, cx, &name(p), ox + keys_w - 20.0, y + (row - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::c(theme::PAGE)); }
            }
            for p in LO..=HI { if black(p) { block(window, ox, y_of(p), (keys_w * 0.58).round(), row, theme::c(theme::SUNK_SOLID)); } }
        }
        Keys::Named => {
            // Live's: a thin keyboard strip at the left, every row named beside it on the page's grey.
            for p in LO..=HI {
                let y = y_of(p);
                block(window, ox, y, 12.0, row, theme::c(if black(p) { theme::SUNK_SOLID } else { theme::FG_2 }));
                block(window, ox, y + row - 1.0, keys_w - 1.0, 1.0, theme::c(theme::FILL_1));
                crate::app::lab_text(window, cx, &name(p), ox + 16.0, y + (row - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::c(if black(p) { theme::FG_3 } else { theme::FG_2 }));
            }
        }
        Keys::NamesOnly => for p in LO..=HI {
            let y = y_of(p);
            crate::app::lab_text(window, cx, &name(p), ox + 4.0, y + (row - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::c(if black(p) { theme::FG_3 } else { theme::FG_2 }));
        },
        Keys::Stripes => for p in LO..=HI {
            if p.rem_euclid(12) == 0 || p == LO { crate::app::lab_text(window, cx, &name(p), gx + 3.0, y_of(p) + (row - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::c(theme::FG_3)); }
        },
    }
    if keys_w > 0.0 { block(window, ox + keys_w - 1.0, gy, 1.0, gb - gy, theme::c(theme::EDGE)); }

    // The velocity lane.
    let (ly, lh) = (gb + 1.0, lane_h);
    block(window, ox, gb, w, 1.0, theme::c(theme::EDGE));
    block(window, gx, ly, gw, lh, theme::c(theme::SUNK));
    if keys_w > 0.0 { crate::app::lab_text(window, cx, "Vel", ox + 4.0, ly + 2.0, theme::T_MICRO, theme::c(theme::FG_2)); }
    let vy = |v: u8| ly + lh - 3.0 - (lh - 6.0) * v as f32 / max_v;
    match look.vel {
        Vel::Now | Vel::Small => for &(beat, _, v) in &LINE {
            let x = x_of(beat).round();
            let y = vy(v);
            block(window, x, y, 2.0, ly + lh - 3.0 - y, theme::c(color));
            block(window, x - 2.0, y, 6.0, 2.0, theme::c(color));
        },
        Vel::Bars => for &(beat, _, v) in &LINE {
            let (x0, x1) = (x_of(beat), x_of(beat + LEN));
            let y = vy(v);
            block(window, x0 + 0.5, y, (x1 - x0 - 1.0).max(2.0), ly + lh - 3.0 - y, theme::ca(color, 0.55));
            block(window, x0 + 0.5, y, (x1 - x0 - 1.0).max(2.0), 1.0, theme::c(color));
        },
        Vel::Line => {
            let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W));
            for (i, &(beat, _, v)) in LINE.iter().enumerate() {
                let p = point(px(x_of(beat)), px(vy(v)));
                if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
            }
            if let Ok(p) = pb.build() { window.paint_path(p, theme::c(color)); }
            for &(beat, _, v) in &LINE { window.paint_quad(quad(r(x_of(beat) - 2.5, vy(v) - 2.5, 5.0, 5.0), Corners::all(theme::round(5.0)), theme::c(color), Edges::default(), transparent_black(), BorderStyle::default())); }
        }
    }
}

fn row(lab: &mut Lab, group: &str, label: &str, look: Look) -> AnyElement {
    say(lab, format!("Piano roll options · {group} · {label}"));
    div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
        .child(div().w(px(theme::H_TRACK * 3.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(canvas(|_, _, _| (), move |b, _, window, cx| paint_roll(look, b, window, cx)).w(px(theme::H_TRACK * 14.0)).h(px(theme::H_TRACK * 2.8)).flex_none())
        .into_any_element()
}

// ---------- The roll's left panel (Leo, "show options pls" on Settings / Notes / Tools, the fields, Loop and Lock for
// Agents): the same contents laid out other ways, drawn with the kit's tokens.

fn words(s: &str, c: theme::Col, sz: f32) -> Div { div().text_size(px(sz)).text_color(theme::c(c)).whitespace_nowrap().child(s.to_string()) }
fn chip(s: &str, lit: bool) -> Div {
    div().flex().items_center().h(px(theme::H_CTL_SM)).px(theme::sp(2.)).rounded(px(theme::R2))
        .bg(theme::c(if lit { theme::FILL_4 } else { theme::FILL_3 })).text_size(px(theme::T_SM)).text_color(theme::c(theme::FG)).child(s.to_string())
}
fn value(s: &str) -> Div {
    div().flex().items_center().h(px(theme::H_CTL_SM)).px(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::PAGE))
        .text_size(px(theme::T_SM)).text_color(theme::c(theme::FG)).child(s.to_string())
}
const FIELDS: [(&str, &str, bool); 3] = [("Start", "5.1.1", true), ("End", "9.1.1", true), ("Length", "4.0.0 bars", false)];

fn panel_box() -> Div { div().flex().flex_col().gap(theme::sp(2.)).p(theme::sp(3.)).w(px(theme::W_SIDE)).flex_none().bg(theme::c(theme::FILL_1_SOLID)).rounded(px(theme::R2)) }
fn tabs_text() -> Div {
    div().flex().gap(theme::sp(1.)).child(chip("Settings", true)).child(chip("Notes", false)).child(chip("Tools", false))
}
fn buttons() -> Div { div().flex().gap(theme::sp(2.)).child(chip("Loop", false)).child(chip("Lock for Agents", false)) }
fn info() -> Div { words("16 notes · plays a test tone", theme::FG_2, theme::T_XS) }

#[derive(Clone, Copy)]
enum PanelLook { Now, TwoColumns, SegTop, Strip, Inspector, Dense, Grid2, TextTabs, Narrow, TopBar }

fn panel(look: PanelLook) -> AnyElement {
    match look {
        PanelLook::Now => {
            let mut p = panel_box().child(tabs_text());
            for (l, v, set) in FIELDS {
                p = p.child(div().flex().items_center().gap(theme::sp(2.))
                    .child(div().w(px(theme::H_TRACK)).flex_none().child(words(l, theme::FG, theme::T_SM)))
                    .child(value(v)).when(set, |d| d.child(chip("Set", false))));
            }
            p.child(buttons()).child(info()).into_any_element()
        }
        PanelLook::TwoColumns => {
            let cell = |l: &str, v: &str| div().flex().flex_col().gap(theme::sp(0.5)).child(words(l, theme::FG_3, theme::T_MICRO)).child(value(v));
            panel_box().child(tabs_text())
                .child(div().flex().gap(theme::sp(2.)).child(cell("Start", "5.1.1")).child(cell("End", "9.1.1")))
                .child(div().flex().gap(theme::sp(2.)).child(cell("Length", "4.0.0")).child(div().flex().items_end().child(chip("Set to selection", false))))
                .child(buttons()).child(info()).into_any_element()
        }
        PanelLook::SegTop => {
            let seg = div().flex().p(theme::sp(0.5)).gap(theme::sp(0.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                .child(chip("Settings", true)).child(chip("Notes", false)).child(chip("Tools", false));
            let mut p = panel_box()
                .child(div().flex().items_center().gap(theme::sp(2.)).child(words("Bass line", theme::FG, theme::T_BASE)).child(info()))
                .child(seg);
            for (l, v, set) in FIELDS {
                p = p.child(div().flex().items_center().gap(theme::sp(2.))
                    .child(div().w(px(theme::H_TRACK)).flex_none().child(words(l, theme::FG_2, theme::T_SM)))
                    .child(value(v)).when(set, |d| d.child(chip("Set", false))));
            }
            p.child(buttons()).into_any_element()
        }
        PanelLook::Strip => {
            // Folded to a strip: each tab a short word stacked (no hover needed), a click opens the panel on it.
            let item = |s: &str, lit: bool| div().flex().items_center().justify_center().h(px(theme::H_CTL)).w_full().rounded(px(theme::R2))
                .bg(theme::c(if lit { theme::FILL_4 } else { theme::FILL_2 })).text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG)).child(s.to_string());
            div().flex().gap(theme::sp(3.))
                .child(div().flex().flex_col().gap(theme::sp(1.)).p(theme::sp(1.)).w(px(theme::H_TRACK * 0.75)).flex_none().bg(theme::c(theme::FILL_1_SOLID)).rounded(px(theme::R2))
                    .child(item("Clip", true)).child(item("Notes", false)).child(item("Tools", false)).child(item("Loop", false)).child(item("Lock", false)))
                .child(div().flex().flex_col().justify_center().child(words("Folded: the roll gets the room; a click opens the panel on that tab.", theme::FG_2, theme::T_XS)))
                .into_any_element()
        }
        PanelLook::Dense => {
            // One dense row per field at T_XS, no Set buttons (Set lives in the field's right-click menu).
            let line = |l: &str, v: &str| div().flex().items_center().gap(theme::sp(2.)).h(px(theme::H_CTL_XS))
                .child(div().w(px(theme::H_TRACK * 0.75)).flex_none().child(words(l, theme::FG_3, theme::T_XS)))
                .child(div().flex().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1)).bg(theme::c(theme::PAGE)).child(words(v, theme::FG, theme::T_XS)));
            div().flex().flex_col().gap(theme::sp(0.5)).p(theme::sp(2.)).w(px(theme::W_SIDE * 0.6)).flex_none().bg(theme::c(theme::FILL_1_SOLID)).rounded(px(theme::R2))
                .child(div().flex().gap(theme::sp(2.)).child(words("Settings", theme::FG, theme::T_XS)).child(words("Notes", theme::FG_3, theme::T_XS)).child(words("Tools", theme::FG_3, theme::T_XS)))
                .child(line("Start", "5.1.1")).child(line("End", "9.1.1")).child(line("Length", "4.0.0"))
                .child(words("16 notes · test tone · right-click a field to Set", theme::FG_3, theme::T_MICRO))
                .into_any_element()
        }
        PanelLook::Grid2 => {
            // Values only, 2 x 2, each field carrying its tiny label inside.
            let f = |l: &str, v: &str| div().flex().flex_col().justify_center().w(px(theme::H_TRACK * 1.25)).h(px(theme::H_CTL)).px(theme::sp(1.5)).rounded(px(theme::R1)).bg(theme::c(theme::PAGE))
                .child(words(l, theme::FG_3, theme::T_MICRO)).child(words(v, theme::FG, theme::T_XS));
            div().flex().flex_col().gap(theme::sp(1.)).p(theme::sp(2.)).flex_none().bg(theme::c(theme::FILL_1_SOLID)).rounded(px(theme::R2))
                .child(div().flex().gap(theme::sp(1.)).child(f("Start", "5.1.1")).child(f("End", "9.1.1")))
                .child(div().flex().gap(theme::sp(1.)).child(f("Length", "4.0.0")).child(f("Notes", "16")))
                .into_any_element()
        }
        PanelLook::TextTabs => {
            // Tabs as plain words (the picked one bright, underlined), Loop and Lock as small toggles in one row.
            let tab = |s: &str, on: bool| div().pb(theme::sp(0.5)).when(on, |d| d.border_b_1().border_color(theme::c(theme::FG))).child(words(s, if on { theme::FG } else { theme::FG_3 }, theme::T_XS));
            let toggle = |s: &str, on: bool| div().flex().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1))
                .bg(theme::c(if on { theme::FILL_4 } else { theme::FILL_2 })).child(words(s, theme::FG, theme::T_XS));
            let line = |l: &str, v: &str| div().flex().items_center().justify_between().h(px(theme::H_CTL_XS)).child(words(l, theme::FG_3, theme::T_XS)).child(words(v, theme::FG, theme::T_XS));
            div().flex().flex_col().gap(theme::sp(1.)).p(theme::sp(2.)).w(px(theme::W_SIDE * 0.55)).flex_none().bg(theme::c(theme::FILL_1_SOLID)).rounded(px(theme::R2))
                .child(div().flex().gap(theme::sp(3.)).child(tab("Settings", true)).child(tab("Notes", false)).child(tab("Tools", false)))
                .child(line("Start", "5.1.1")).child(line("End", "9.1.1")).child(line("Length", "4.0.0"))
                .child(div().flex().gap(theme::sp(1.)).child(toggle("Loop", false)).child(toggle("Lock", false)))
                .into_any_element()
        }
        PanelLook::Narrow => {
            // A 96 pt column: label over value, stacked.
            let f = |l: &str, v: &str| div().flex().flex_col().child(words(l, theme::FG_3, theme::T_MICRO)).child(words(v, theme::FG, theme::T_XS));
            div().flex().flex_col().gap(theme::sp(1.5)).p(theme::sp(2.)).w(px(theme::H_TRACK * 1.5)).flex_none().bg(theme::c(theme::FILL_1_SOLID)).rounded(px(theme::R2))
                .child(words("Settings ▾", theme::FG, theme::T_XS))
                .child(f("Start", "5.1.1")).child(f("End", "9.1.1")).child(f("Length", "4.0.0"))
                .child(words("Loop · Lock", theme::FG_2, theme::T_XS)).child(words("16 notes", theme::FG_3, theme::T_MICRO))
                .into_any_element()
        }
        PanelLook::TopBar => {
            // Everything on one line above the roll (Live 12's clip view top bar); the roll gets the whole width.
            let f = |l: &str, v: &str| div().flex().items_center().gap(theme::sp(1.)).child(words(l, theme::FG_3, theme::T_XS))
                .child(div().flex().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1)).bg(theme::c(theme::PAGE)).child(words(v, theme::FG, theme::T_XS)));
            let sep = || div().w(px(theme::LINE_W)).h(px(theme::H_CTL_XS)).bg(theme::c(theme::FILL_3));
            div().flex().items_center().gap(theme::sp(3.)).h(px(theme::H_CTL)).px(theme::sp(2.)).flex_none().bg(theme::c(theme::FILL_1_SOLID)).rounded(px(theme::R2))
                .child(words("Bass line", theme::FG, theme::T_XS)).child(sep())
                .child(f("Start", "5.1.1")).child(f("End", "9.1.1")).child(f("Length", "4.0.0")).child(sep())
                .child(words("Loop", theme::FG_2, theme::T_XS)).child(words("Lock", theme::FG_2, theme::T_XS)).child(sep())
                .child(words("Notes", theme::FG_2, theme::T_XS)).child(words("Tools", theme::FG_2, theme::T_XS)).child(words("16 notes", theme::FG_3, theme::T_MICRO))
                .into_any_element()
        }
        PanelLook::Inspector => {
            let line = |l: &str, v: &str| div().flex().items_center().justify_between().h(px(theme::H_CTL_SM)).border_b_1().border_color(theme::c(theme::FILL_2))
                .child(words(l, theme::FG_2, theme::T_SM)).child(words(v, theme::FG, theme::T_SM));
            panel_box().child(tabs_text())
                .child(line("Start", "5.1.1")).child(line("End", "9.1.1")).child(line("Length", "4.0.0 bars"))
                .child(line("Loop", "Off")).child(line("Lock for Agents", "Off")).child(line("Notes", "16")).child(line("Sound", "Test tone"))
                .into_any_element()
        }
    }
}

fn panel_row(lab: &mut Lab, label: &str, look: PanelLook) -> AnyElement {
    say(lab, format!("Piano roll options · Left panel · {label}"));
    div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
        .child(div().w(px(theme::H_TRACK * 3.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(panel(look))
        .into_any_element()
}

// ---------- Fresh looks (Leo 2026-12-02, "dont like anything, propose different piano with notes, maybe more fun/colors,
// for midi notes propose different color for sure, also maybe bigger pills, and propose different velocity panel, it all
// doesnt fit well together"): five whole designs, keys, grid, notes and velocity made to go together.

#[derive(Clone, Copy, PartialEq)]
enum Fresh { Pills, Heat, Caps, Mono, Bold }

/// A color per pitch class: the track palette around the wheel (red, orange, yellow, sand, teal, sky, indigo, lilac,
/// pink, slate), two mixed in where it has none.
fn wheel(pc: i64) -> Hsla {
    let t = |k: usize| theme::TRACK[k];
    match pc.rem_euclid(12) {
        0 => theme::c(t(4)), 1 => theme::c(t(0)), 2 => theme::c(t(2)), 3 => theme::c(t(8)), 4 => mix_col(t(2), t(5), 0.5), 5 => theme::c(t(5)),
        6 => theme::c(t(7)), 7 => theme::c(t(1)), 8 => theme::c(t(10)), 9 => theme::c(t(6)), 10 => mix_col(t(6), t(4), 0.5), _ => theme::c(t(11)),
    }
}
/// Velocity as a ramp from cool (indigo) to warm (orange), both track colors.
fn heat(v: f32) -> Hsla { mix_col(theme::TRACK[1], theme::TRACK[0], v.clamp(0.0, 1.0)) }
fn with_a(c: Hsla, a: f32) -> Hsla { Hsla { a, ..c } }

fn paint_fresh(d: Fresh, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (ox, oy, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let track = theme::TRACK[project::KEPT[1] as usize];
    const RULER: f32 = 16.0;
    let keys_w = match d { Fresh::Pills => 40.0, Fresh::Heat => 46.0, Fresh::Caps => 56.0, Fresh::Mono => 36.0, Fresh::Bold => 52.0 };
    let lane_h = match d { Fresh::Mono => 24.0, Fresh::Bold => 56.0, _ => 64.0 };
    let (gx, gw) = (ox + keys_w, w - keys_w);
    let (gy, gb) = (oy + RULER, oy + h - lane_h - 1.0);
    let row = (gb - gy) / (HI - LO + 1) as f32;
    let y_of = |p: i64| gy + (HI - p) as f32 * row;
    let beat_w = gw / 16.0;
    let x_of = |beat: f32| gx + beat * beat_w;
    let selected = |i: usize| i == 4 || i == 5; // two notes picked, for the looks that show a selection
    block(window, ox, oy, w, h, theme::c(theme::PAGE));

    // Grid.
    for p in LO..=HI {
        let y = y_of(p);
        match d {
            Fresh::Pills | Fresh::Bold => if black(p) { block(window, gx, y, gw, row, theme::c(theme::SUNK)) },
            Fresh::Heat => block(window, gx, y + row - 1.0, gw, 1.0, theme::c(theme::FILL_1)),
            Fresh::Caps => if black(p) { block(window, gx, y, gw, row, with_a(mix_col(track, theme::EDGE.rgb, 0.85), 0.5)) },
            Fresh::Mono => if black(p) { block(window, gx, y, gw, row, theme::c(theme::SUNK_SOLID)) },
        }
    }
    for k in 0..=16 {
        let x = x_of(k as f32).round();
        let c = if k % 4 == 0 { theme::FILL_4 } else { theme::FILL_1 };
        block(window, x, gy, 1.0, gb - gy, theme::c(c));
    }

    // Notes.
    for (i, &(beat, p, v)) in LINE.iter().enumerate() {
        let (x0, x1) = (x_of(beat), x_of(beat + LEN));
        let vv = v as f32 / 127.0;
        let y = y_of(p);
        let nw = (x1 - x0 - 2.0).max(4.0);
        match d {
            Fresh::Pills => {
                let nh = row - 2.0;
                window.paint_quad(quad(r(x0 + 1.0, y + 1.0, nw, nh), Corners::all(theme::round(nh)), wheel(p), Edges::default(), transparent_black(), BorderStyle::default()));
                if nw > 30.0 { crate::app::lab_text(window, cx, &name(p), x0 + 6.0, y + (row - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::c(theme::PAGE)); }
            }
            Fresh::Heat => {
                let nh = row - 3.0;
                window.paint_quad(quad(r(x0 + 1.0, y + 1.5, nw, nh), Corners::all(px(theme::R2)), heat(vv), Edges::default(), transparent_black(), BorderStyle::default()));
            }
            Fresh::Caps => {
                let nh = row - 2.0;
                window.paint_quad(quad(r(x0 + 1.0, y + 1.0, nw, nh), Corners::all(px(theme::R2)), theme::c(track), Edges::default(), transparent_black(), BorderStyle::default()));
                block(window, x0 + 1.0, y + 1.0, 3.0, nh, mix_col(track, theme::WHITE.rgb, 0.6));
                if nw > 30.0 { crate::app::lab_text(window, cx, &name(p), x0 + 7.0, y + (row - theme::T_MICRO) / 2.0 - 2.0, theme::T_MICRO, theme::c(theme::PAGE)); }
            }
            Fresh::Mono => {
                let c = if selected(i) { theme::c(theme::ACCENT) } else { theme::c(theme::FILL_4_SOLID) };
                window.paint_quad(quad(r(x0 + 1.0, y + 1.0, nw, row - 2.0), Corners::all(px(theme::R1)), c, Edges::default(), transparent_black(), BorderStyle::default()));
            }
            Fresh::Bold => {
                // Thick as it is loud: a pill whose height is its velocity, centred on its row, a lighter top half.
                let nh = (row * (0.45 + 0.75 * vv)).min(row + 4.0);
                let ny = y + (row - nh) / 2.0;
                let c = wheel(p);
                window.paint_quad(quad(r(x0 + 1.0, ny, nw, nh), Corners::all(theme::round(nh)), c, Edges::default(), transparent_black(), BorderStyle::default()));
                window.paint_quad(quad(r(x0 + 3.0, ny + 2.0, (nw - 4.0).max(1.0), (nh / 2.0 - 2.0).max(1.0)), Corners::all(theme::round(nh / 2.0)), with_a(theme::c(theme::WHITE), 0.25), Edges::default(), transparent_black(), BorderStyle::default()));
            }
        }
    }

    // Ruler.
    block(window, ox, oy, w, RULER, theme::c(theme::FILL_1_SOLID));
    block(window, ox, oy + RULER - 1.0, w, 1.0, theme::c(theme::EDGE));
    for bar in 0..4 {
        let x = x_of(bar as f32 * 4.0).round();
        block(window, x, oy + RULER * 0.5, 1.0, RULER * 0.5, theme::c(theme::RULER_TICK));
        crate::app::lab_text(window, cx, &format!("{}", bar + 5), x + 4.0, oy + 1.0, theme::T_XS, theme::c(theme::RULER_TEXT));
    }

    // Keys.
    block(window, ox, gy, keys_w, gb - gy, theme::c(theme::PAGE));
    for p in LO..=HI {
        let y = y_of(p);
        let text_y = y + (row - theme::T_MICRO) / 2.0 - 2.0;
        match d {
            Fresh::Pills => {
                window.paint_quad(quad(r(ox + 6.0, y + row / 2.0 - 3.0, 6.0, 6.0), Corners::all(theme::round(6.0)), wheel(p), Edges::default(), transparent_black(), BorderStyle::default()));
                crate::app::lab_text(window, cx, &name(p), ox + 16.0, text_y, theme::T_MICRO, theme::c(if black(p) { theme::FG_3 } else { theme::FG_2 }));
            }
            Fresh::Heat => {
                let c = if black(p) { theme::c(theme::SUNK_SOLID) } else { theme::c(theme::FILL_3_SOLID) };
                let kw = if black(p) { keys_w * 0.6 } else { keys_w - 4.0 };
                window.paint_quad(quad(r(ox + 2.0, y + 1.0, kw, row - 2.0), Corners::all(px(theme::R2)), c, Edges::default(), transparent_black(), BorderStyle::default()));
                if !black(p) { crate::app::lab_text(window, cx, &name(p), ox + keys_w - 24.0, text_y, theme::T_MICRO, theme::c(theme::FG_2)); }
            }
            Fresh::Caps => {
                if !black(p) {
                    block(window, ox, y, keys_w - 1.0, row, mix_col(track, theme::WHITE.rgb, 0.8));
                    block(window, ox, y + row - 1.0, keys_w - 1.0, 1.0, mix_col(track, theme::EDGE.rgb, 0.3));
                    crate::app::lab_text(window, cx, &name(p), ox + keys_w - 22.0, text_y, theme::T_MICRO, theme::c(theme::PAGE));
                }
            }
            Fresh::Mono => crate::app::lab_text(window, cx, &name(p), ox + 4.0, text_y, theme::T_MICRO, theme::c(if black(p) { theme::FG_3 } else { theme::FG_2 })),
            Fresh::Bold => {
                block(window, ox, y, 6.0, row, wheel(p));
                crate::app::lab_text(window, cx, &name(p), ox + 12.0, text_y, theme::T_MICRO, wheel(p));
            }
        }
    }
    if d == Fresh::Caps {
        for p in LO..=HI { if black(p) { block(window, ox, y_of(p), (keys_w * 0.58).round(), row, mix_col(track, theme::EDGE.rgb, 0.7)); } }
    }
    block(window, ox + keys_w - 1.0, gy, 1.0, gb - gy, theme::c(theme::EDGE));

    // Velocity.
    let (ly, lh) = (gb + 1.0, lane_h);
    block(window, ox, gb, w, 1.0, theme::c(theme::EDGE));
    block(window, gx, ly, gw, lh, theme::c(theme::SUNK));
    crate::app::lab_text(window, cx, "Velocity", ox + 4.0, ly + 2.0, theme::T_MICRO, theme::c(theme::FG_3));
    let vy = |v: u8| ly + lh - 4.0 - (lh - 10.0) * v as f32 / 127.0;
    match d {
        Fresh::Pills => for &(beat, p, v) in &LINE {
            let (x, y) = (x_of(beat) + 4.0, vy(v));
            block(window, x, y, 1.0, ly + lh - 4.0 - y, with_a(wheel(p), 0.6));
            window.paint_quad(quad(r(x - 3.5, y - 3.5, 8.0, 8.0), Corners::all(theme::round(8.0)), wheel(p), Edges::default(), transparent_black(), BorderStyle::default()));
        },
        Fresh::Heat => {
            let mut area = gpui::PathBuilder::fill();
            area.move_to(point(px(x_of(LINE[0].0)), px(ly + lh)));
            for &(beat, _, v) in &LINE { area.line_to(point(px(x_of(beat + LEN / 2.0)), px(vy(v)))); }
            area.line_to(point(px(x_of(LINE[LINE.len() - 1].0 + LEN)), px(ly + lh)));
            area.close();
            if let Ok(p) = area.build() { window.paint_path(p, with_a(heat(0.5), 0.35)); }
            for &(beat, _, v) in &LINE {
                let (x, y) = (x_of(beat + LEN / 2.0), vy(v));
                window.paint_quad(quad(r(x - 3.0, y - 3.0, 6.0, 6.0), Corners::all(theme::round(6.0)), heat(v as f32 / 127.0), Edges::default(), transparent_black(), BorderStyle::default()));
            }
        }
        Fresh::Caps => for &(beat, _, v) in &LINE {
            let (x0, x1) = (x_of(beat), x_of(beat + LEN));
            let y = vy(v);
            window.paint_quad(quad(r(x0 + 1.0, y, (x1 - x0 - 2.0).max(2.0), ly + lh - 4.0 - y), Corners::all(px(theme::R1)), with_a(theme::c(track), 0.7), Edges::default(), transparent_black(), BorderStyle::default()));
            block(window, x0 + 1.0, y, 3.0, ly + lh - 4.0 - y, mix_col(track, theme::WHITE.rgb, 0.6));
        },
        Fresh::Mono => for (i, &(beat, _, v)) in LINE.iter().enumerate() {
            let (x0, x1) = (x_of(beat), x_of(beat + LEN));
            let y = vy(v);
            block(window, x0 + 1.0, y, ((x1 - x0) * 0.5).max(2.0), ly + lh - 4.0 - y, theme::c(if selected(i) { theme::ACCENT } else { theme::FG_3 }));
        },
        Fresh::Bold => for &(beat, p, v) in &LINE {
            // Velocity as circles, bigger as louder, in the note's color.
            let dsz = 6.0 + 16.0 * v as f32 / 127.0;
            let x = x_of(beat + LEN / 2.0);
            window.paint_quad(quad(r(x - dsz / 2.0, ly + lh / 2.0 - dsz / 2.0, dsz, dsz), Corners::all(theme::round(dsz)), with_a(wheel(p), 0.85), Edges::default(), transparent_black(), BorderStyle::default()));
        },
    }
}

fn fresh_row(lab: &mut Lab, label: &str, d: Fresh) -> AnyElement {
    say(lab, format!("Piano roll options · Fresh looks · {label}"));
    div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
        .child(div().w(px(theme::H_TRACK * 2.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(canvas(|_, _, _| (), move |b, _, window, cx| paint_fresh(d, b, window, cx)).w(px(theme::H_TRACK * 15.5)).h(px(theme::H_TRACK * 4.0)).flex_none())
        .into_any_element()
}

// ---------- The lanes bar (Leo 2026-12-02, on Velocity | Chance | Pitch Bend | Mod Wheel | More: "need this more smart
// ux"), each under the P2 roll.

#[derive(Clone, Copy)]
enum Glyph { Vel, Chance, Bend, Mod }

/// A lane's small drawing, 12 x 12: stems, a die's dot, a bend, a wave.
fn glyph(g: Glyph, ink: theme::Col) -> AnyElement {
    canvas(|_, _, _| (), move |b, _, window, _| {
        let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
        let c = theme::c(ink);
        match g {
            Glyph::Vel => for (k, hh) in [6.0f32, 10.0, 4.0].iter().enumerate() { block(window, x + 2.0 + k as f32 * 4.0, y + 12.0 - hh, 1.0, *hh, c); },
            Glyph::Chance => {
                window.paint_quad(quad(r(x + 1.0, y + 1.0, 10.0, 10.0), Corners::all(px(theme::R2)), transparent_black(), Edges::all(px(theme::LINE_W)), c, BorderStyle::default()));
                block(window, x + 5.0, y + 5.0, 2.0, 2.0, c);
            }
            Glyph::Bend | Glyph::Mod => {
                let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W));
                pb.move_to(point(px(x + 1.0), px(y + 6.0)));
                for k in 1..=10 {
                    let t = k as f32 / 10.0;
                    let v = if matches!(g, Glyph::Bend) { (t * std::f32::consts::PI).sin() * -4.0 } else { (t * std::f32::consts::TAU * 2.0).sin() * 3.0 };
                    pb.line_to(point(px(x + 1.0 + t * 10.0), px(y + 6.0 + v)));
                }
                if let Ok(p) = pb.build() { window.paint_path(p, c); }
            }
        }
    }).size(theme::sp(3.)).flex_none().into_any_element()
}

fn lane_bar(look: usize) -> AnyElement {
    let bar = || div().flex().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL)).px(theme::sp(2.)).bg(theme::c(theme::FILL_1_SOLID)).w(px(theme::H_TRACK * 15.5));
    let dot = |on: bool| div().size(theme::sp(1.5)).flex_none().rounded(theme::round(6.0)).bg(theme::c(if on { theme::ACCENT } else { theme::FILL_3 }));
    let item = |g: Glyph, s: &str, lit: bool| div().flex().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).px(theme::sp(2.)).rounded(px(theme::R1))
        .bg(theme::c(if lit { theme::FILL_4 } else { theme::FILL_2 })).child(glyph(g, if lit { theme::FG } else { theme::FG_2 })).child(words(s, theme::FG, theme::T_XS));
    match look {
        0 => bar().child(chip("Velocity", true)).child(chip("Chance", false)).child(chip("Pitch Bend", false)).child(chip("Mod Wheel", false)).child(chip("More ▾", false)).into_any_element(),
        1 => bar().child(div().flex().p(theme::sp(0.5)).gap(theme::sp(0.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                .child(item(Glyph::Vel, "Vel", true)).child(item(Glyph::Chance, "Chance", false)).child(item(Glyph::Bend, "Bend", false)).child(item(Glyph::Mod, "Mod", false)))
            .child(chip("+", false)).into_any_element(),
        2 => bar()
            .child(div().flex().items_center().gap(theme::sp(1.)).child(dot(true)).child(item(Glyph::Vel, "Vel", true)))
            .child(div().flex().items_center().gap(theme::sp(1.)).child(dot(true)).child(item(Glyph::Bend, "Bend", false)))
            .child(div().w(theme::sp(2.)))
            .child(chip("+ Chance, Mod, CC…", false))
            .child(words("the lanes with data come first, a dot on each", theme::FG_3, theme::T_MICRO)).into_any_element(),
        3 => div().flex().items_center().gap(theme::sp(2.)).h(px(theme::H_CTL)).px(theme::sp(2.))
            .child(words("No bar: the lane's name is a drop-down in its own top-left corner (above, in the lane)", theme::FG_3, theme::T_XS)).into_any_element(),
        _ => {
            let lane = |g: Glyph, s: &str| div().flex().h(px(theme::H_TRACK * 0.6)).w(px(theme::H_TRACK * 15.5)).border_t_1().border_color(theme::c(theme::EDGE))
                .child(div().flex().items_center().gap(theme::sp(1.)).px(theme::sp(1.)).w(theme::sp(11.5)).flex_none().bg(theme::c(theme::PAGE)).child(glyph(g, theme::FG_2)).child(words(s, theme::FG_2, theme::T_MICRO)))
                .child(div().flex_1().bg(theme::c(theme::SUNK)));
            div().flex().flex_col().child(lane(Glyph::Bend, "Bend")).child(lane(Glyph::Mod, "Mod"))
                .child(div().flex().items_center().h(px(theme::H_CTL_SM)).px(theme::sp(1.)).child(words("+ lane", theme::FG_2, theme::T_XS)))
                .into_any_element()
        }
    }
}

fn lanes_row(lab: &mut Lab, label: &str, look: usize) -> AnyElement {
    say(lab, format!("Piano roll options · Lanes bar · {label}"));
    let roll = canvas(|_, _, _| (), move |b, _, window, cx| paint_fresh(Fresh::Heat, b, window, cx)).w(px(theme::H_TRACK * 15.5)).h(px(theme::H_TRACK * 4.0)).flex_none();
    let mut stack = div().relative().flex().flex_col().child(roll);
    if look == 3 {
        // The drop-down over the velocity lane's corner.
        stack = stack.child(div().absolute().left(theme::sp(11.5)).top(px(theme::H_TRACK * 3.0))
            .child(div().flex().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_3_SOLID)).child(words("Velocity ▾", theme::FG, theme::T_XS))));
    }
    stack = stack.child(lane_bar(look));
    div().flex().items_start().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
        .child(div().w(px(theme::H_TRACK * 2.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(stack)
        .into_any_element()
}

pub fn roll_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let keys = div().flex().flex_col()
        .child(row(lab, "Keys", "K1 · now: grey piano keys, only C named", NOW))
        .child(row(lab, "Keys", "K2 · a thin keyboard, every row named (Live) (rec)", Look { keys: Keys::Named, ..NOW }))
        .child(row(lab, "Keys", "K3 · no keyboard, just the note names", Look { keys: Keys::NamesOnly, ..NOW }))
        .child(row(lab, "Keys", "K4 · no column: black-key rows striped across the grid", Look { keys: Keys::Stripes, ..NOW }));
    let grid = div().flex().flex_col()
        .child(row(lab, "Grid", "G1 · now: bar, beat and sixteenth lines, a line under each C", NOW))
        .child(row(lab, "Grid", "G2 · bars strong, beats faint, no sixteenths (rec)", Look { grid: Grid::BarsBeats, ..NOW }))
        .child(row(lab, "Grid", "G3 · every row shaded, black keys darker (Logic)", Look { grid: Grid::Rows, ..NOW }))
        .child(row(lab, "Grid", "G4 · no rows at all, only bars and beats", Look { grid: Grid::Bare, ..NOW }));
    let notes = div().flex().flex_col()
        .child(row(lab, "Notes", "N1 · now: flat bars, a little fainter when soft, the name inside", NOW))
        .child(row(lab, "Notes", "N2 · solid, rounded, a darker outline (rec)", Look { notes: Notes::Outlined, ..NOW }))
        .child(row(lab, "Notes", "N3 · velocity as strength, as the timeline's MIDI clips", Look { notes: Notes::Velocity, ..NOW }))
        .child(row(lab, "Notes", "N4 · N2, the name only on long notes", Look { notes: Notes::WideNames, ..NOW }))
        .child(row(lab, "Notes", "N5 · N2 with no names", Look { notes: Notes::NoNames, ..NOW }));
    let vel = div().flex().flex_col()
        .child(row(lab, "Velocity", "V1 · now: a stem with a cap per note", NOW))
        .child(row(lab, "Velocity", "V2 · a bar as long as the note, filled to its value (rec)", Look { vel: Vel::Bars, ..NOW }))
        .child(row(lab, "Velocity", "V3 · one line through the values", Look { vel: Vel::Line, ..NOW }))
        .child(row(lab, "Velocity", "V4 · today's stems in a lane half as tall", Look { vel: Vel::Small, ..NOW }));
    let all = div().flex().flex_col()
        .child(row(lab, "Together", "Now", NOW))
        .child(row(lab, "Together", "Recs: K2 + G2 + N2 + V2", Look { keys: Keys::Named, grid: Grid::BarsBeats, notes: Notes::Outlined, vel: Vel::Bars }))
        .child(row(lab, "Together", "Recs with N3: velocity as strength", Look { keys: Keys::Named, grid: Grid::BarsBeats, notes: Notes::Velocity, vel: Vel::Bars }));
    let left = div().flex().flex_col()
        .child(panel_row(lab, "L1 · now: tabs as buttons, a row per field with Set, Loop and Lock, the count", PanelLook::Now))
        .child(panel_row(lab, "L2 · fields in two columns, small labels over the values", PanelLook::TwoColumns))
        .child(panel_row(lab, "L3 · the clip's name on top, the tabs as a Seg", PanelLook::SegTop))
        .child(panel_row(lab, "L4 · folded to a strip of words, opened by a click", PanelLook::Strip))
        .child(panel_row(lab, "L5 · an inspector list: name left, value right, a row each (Bitwig)", PanelLook::Inspector))
        .child(panel_row(lab, "L6 · one dense row per field, 11 px, Set in the field's right-click menu", PanelLook::Dense))
        .child(panel_row(lab, "L7 · values only, 2 x 2, the label tiny inside each field", PanelLook::Grid2))
        .child(panel_row(lab, "L8 · text tabs, compact rows, Loop and Lock as small toggles", PanelLook::TextTabs))
        .child(panel_row(lab, "L9 · a 96 pt column, label over value", PanelLook::Narrow))
        .child(panel_row(lab, "L10 · everything on one line above the roll (Live 12) (rec)", PanelLook::TopBar));
    let fresh = div().flex().flex_col()
        .child(fresh_row(lab, "P1 · pills, a color per note name, taller rows; velocity as dots on stems in the same colors (rec)", Fresh::Pills))
        .child(fresh_row(lab, "P2 · notes colored by velocity, cool to warm; soft rounded keys; velocity as a filled curve", Fresh::Heat))
        .child(fresh_row(lab, "P3 · the track's color with a bright left cap and the name; tinted piano keys; velocity bars in the note's color", Fresh::Caps))
        .child(fresh_row(lab, "P4 · dark and quiet, only the selected notes in color (Bitwig); small velocity bars", Fresh::Mono))
        .child(fresh_row(lab, "P5 · bold: a color per note name, thick as it is loud, a shine on top; velocity as circles", Fresh::Bold));
    let lanes = div().flex().flex_col()
        .child(lanes_row(lab, "B1 · now: Velocity, Chance, Pitch Bend, Mod Wheel, More", 0))
        .child(lanes_row(lab, "B2 · one Seg with small drawings and short words, + adds a lane", 1))
        .child(lanes_row(lab, "B3 · lanes with data first with a dot, the empty ones under + (rec)", 2))
        .child(lanes_row(lab, "B4 · no bar: the name a drop-down in the lane's corner (Live)", 3))
        .child(lanes_row(lab, "B5 · two lanes stacked, names in the keys column, + lane under them", 4));
    div().flex().flex_col()
        .child(section("Fresh looks: keys, notes and velocity designed together", fresh))
        .child(section("The lanes bar (under the P2 roll)", lanes))
        .child(section("Together: today's, then the recommended looks combined", all))
        .child(section("The left panel (Settings, Notes, Tools)", left))
        .child(section("The keys column", keys))
        .child(section("The grid", grid))
        .child(section("The notes", notes))
        .child(section("The velocity lane", vel))
        .into_any_element()
}
