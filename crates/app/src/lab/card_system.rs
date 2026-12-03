//! Plug-in card system (Leo 2026-12-03, "we need more love to plugin card, to make design system that fits various user
//! created plugins or current ones … also need to add ask agent there"). Options only: the app's cards are unchanged.
//!
//! One anatomy every card shares (title bar, sound line, body, foot), a body laid out on a grid of units (a unit is a
//! knob cell, 56 pt: today's COL_W, two control heights), and only the kit's controls in the slots: knob, toggle,
//! two-step, menu, meter, XY, curve display, pad grid, value field, plus a group heading, a page line and search.
//! CA–CF are ways to fill that grid, each drawn for the same six plug-ins (an EQ, a compressor, a reverb, a synth
//! with many parameters, a kit and a user device from #633); AA–AE are ways for Ask Agent to build a look on a card.
//! Everything is drawn at real size from the tokens; the mocks are divs, the knob is the kit's own drawing.
use super::{Lab, say, section};
use crate::kit::{icon::{self, Icon}, knob, theme};
use gpui::{AnyElement, BorderStyle, Bounds, Corners, Edges, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Styled, Window, canvas, div, point, prelude::FluentBuilder, px, quad, size, transparent_black};

/// One unit of the card grid: a knob cell, 56 pt (devices_card.rs COL_W), two control heights.
const U: f32 = theme::H_CTL * 2.0;
/// A knob's face box, one control height (devices_card.rs KNOB_BOX).
const KNOB: f32 = theme::H_CTL;
/// Two-line words in 11 pt (devices_card.rs LEAD_XS).
const LEAD: f32 = 13.0; // ds-ok: the web's leading for 11 pt names and values, as devices_card.rs
/// Icons on cards (icon::glyph takes 16 or 20).
const GLYPH: u8 = 16; // ds-ok: the cards' glyph size
/// The body's height in units: Live's device height, what the Detail View holds with no scrolling.
const BODY_H: f32 = 3.0; // ds-ok: three units, 168 pt
/// The label column of the anatomy and the tray's width.
const NOTE_W: f32 = U * 6.0;

fn f(p: Pixels) -> f32 { f32::from(p) }
fn pad() -> f32 { f(theme::sp(1.5)) }
fn fg() -> Hsla { theme::c(theme::FG) }
fn fg2() -> Hsla { theme::c(theme::FG_2) }
fn fg3() -> Hsla { theme::c(theme::FG_3) }

// ---------------------------------------------------------------------------------------------------------------
// The controls a slot can hold (the kit's, nothing drawn free-form).

#[derive(Clone, Copy)]
enum Curve { Eq, Comp, Decay, Env }

#[derive(Clone, Copy)]
enum C {
    /// A knob cell: name, value 0..1, value words.
    K(&'static str, f32, &'static str),
    /// The same knob drawn a unit across (2 x 2).
    KL(&'static str, f32, &'static str),
    /// A pinned macro: a knob with the pin mark.
    Pin(&'static str, f32, &'static str),
    /// A two-step parameter: its word, on.
    T(&'static str, bool),
    /// Three steps or a pair of words: a segmented two-step, the second picked when true.
    Two(&'static str, &'static str, bool),
    /// 4-16 steps: a menu with its name and the value.
    M(&'static str, &'static str),
    /// A meter: name, level 0..1, squash (amber from the top, a compressor's) or level (green from the bottom).
    Me(&'static str, f32, bool),
    /// An XY pad over two parameters.
    Xy(&'static str, &'static str),
    /// A curve display.
    Cv(Curve),
    /// The kit's pad grid: four across, this many rows.
    Pads(usize),
    /// A value field: name, value.
    F(&'static str, &'static str),
    /// A group heading, a quarter unit tall.
    H(&'static str),
    /// A page line: ‹ page ▾ › and "n of N".
    Pg(&'static str, &'static str),
    /// Search over every parameter: placeholder or what was typed (typed when true).
    S(&'static str, bool),
    /// A slot whose parameter is gone.
    Gone(&'static str),
    /// An empty slot (a page of eight with fewer).
    Empty,
    /// A line of small words.
    Note(&'static str),
}

/// x, y, w, h in units, and the control.
type Slot = (f32, f32, f32, f32, C);

#[derive(Clone, Copy)]
enum Foot {
    /// Plug-in Window, then the count or the look's source on the right.
    Count(&'static str),
    /// Claude's look, playing: Back and Keep.
    Keep(&'static str),
    /// Edit Look: Revert and Done.
    Edit,
}

#[derive(Clone, Copy)]
struct Spec { name: &'static str, sound: Option<&'static str>, w: f32, slots: &'static [Slot], foot: Foot }

/// What a frame adds to a card.
#[derive(Clone, Copy, Default)]
struct Ex {
    /// A ✦ in the title bar; lit (blue: on) when its prompt is open.
    spark: Option<bool>,
    /// The search glyph in the title bar.
    search: bool,
    /// The body turned into a prompt with these words.
    prompt: Option<&'static str>,
    /// A floating prompt under the title bar.
    float_prompt: Option<&'static str>,
    /// The unit grid shown (Edit Look, the anatomy).
    grid: bool,
    /// One slot picked in Edit Look (its index).
    pick: Option<usize>,
    /// A Look line under the sound line.
    look: Option<&'static str>,
    /// A prompt line over the foot (Edit Look).
    ask_line: bool,
    /// The card picked (blue edge).
    picked: bool,
}

// ---------------------------------------------------------------------------------------------------------------
// Drawing.

/// Words in one line, 11 pt.
fn words(s: &str, c: Hsla) -> gpui::Div { div().text_size(px(theme::T_XS)).line_height(px(LEAD)).text_color(c).child(s.to_string()) }
fn micro(s: &str, c: Hsla) -> gpui::Div { div().text_size(px(theme::T_MICRO)).line_height(px(LEAD)).text_color(c).child(s.to_string()) }

/// The kit's tiny button (devices_card.rs `tiny`): 18 pt, 11 pt words, a 1 pt corner; `main` is the one blue action.
fn tiny(s: &str, main: bool) -> gpui::Div {
    div().flex().flex_none().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1))
        .text_size(px(theme::T_XS)).line_height(px(theme::T_XS))
        .bg(theme::c(if main { theme::ACCENT } else { theme::FILL_3 })).text_color(theme::c(if main { theme::WHITE } else { theme::FG }))
        .child(s.to_string())
}

/// A knob face of `d` points.
fn knob_face(v: f32, d: f32) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, window, _| knob::paint(window, b, v, 0.0, false)).size(px(d)).flex_none()
}

fn paint_line(w: &mut Window, b: Bounds<Pixels>, pts: &[(f32, f32)], width: f32, c: Hsla) {
    if pts.len() < 2 { return; }
    let (ox, oy, bw, bh) = (f(b.origin.x), f(b.origin.y), f(b.size.width), f(b.size.height));
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(ox + pts[0].0 * bw), px(oy + pts[0].1 * bh)));
    for p in &pts[1..] { pb.line_to(point(px(ox + p.0 * bw), px(oy + p.1 * bh))); }
    if let Ok(p) = pb.build() { w.paint_path(p, c); }
}
fn paint_fill(w: &mut Window, b: Bounds<Pixels>, pts: &[(f32, f32)], c: Hsla) {
    if pts.len() < 3 { return; }
    let (ox, oy, bw, bh) = (f(b.origin.x), f(b.origin.y), f(b.size.width), f(b.size.height));
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(ox + pts[0].0 * bw), px(oy + pts[0].1 * bh)));
    for p in &pts[1..] { pb.line_to(point(px(ox + p.0 * bw), px(oy + p.1 * bh))); }
    pb.close();
    if let Ok(p) = pb.build() { w.paint_path(p, c); }
}
fn paint_dot(w: &mut Window, b: Bounds<Pixels>, (x, y): (f32, f32), d: f32, c: Hsla, ring: bool) {
    let (cx, cy) = (f(b.origin.x) + x * f(b.size.width), f(b.origin.y) + y * f(b.size.height));
    let r = Bounds::new(point(px(cx - d / 2.0), px(cy - d / 2.0)), size(px(d), px(d)));
    if ring { w.paint_quad(quad(r, Corners::all(theme::round(d)), transparent_black(), Edges::all(px(theme::LINE_W)), c, BorderStyle::Solid)); }
    else { w.paint_quad(quad(r, Corners::all(theme::round(d)), c, Edges::default(), transparent_black(), BorderStyle::Solid)); }
}

/// The bands of the drawn EQ: center, gain (up is +), width, as fractions of the display.
const EQ_BANDS: [(f32, f32, f32); 4] = [(0.14, 0.10, 0.06), (0.42, -0.2, 0.09), (0.68, 0.12, 0.05), (0.9, 0.16, 0.1)]; // ds-ok: the drawn curve's shape
fn eq_y(x: f32) -> f32 {
    let low = if x < 0.08 { (0.08 - x) * 4.0 } else { 0.0 }; // ds-ok: the low cut's slope in the drawn curve
    0.5 + low - EQ_BANDS.iter().map(|(c, g, wd)| g * (-((x - c) / wd).powi(2)).exp()).sum::<f32>() // ds-ok: the drawn curve's middle line
}

/// A curve display: the page's dark, a faint grid, the curve in the accent (a picture stays a dark display, P-b).
fn curve_el(k: Curve) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, w, _| {
        let grid = theme::c(theme::FILL_2);
        for i in 1..4 { let x = i as f32 / 4.0; paint_line(w, b, &[(x, 0.0), (x, 1.0)], theme::LINE_W, grid); } // ds-ok: quarters
        paint_line(w, b, &[(0.0, 0.5), (1.0, 0.5)], theme::LINE_W, grid); // ds-ok: the middle line
        let acc = theme::c(theme::ACCENT);
        let n = 64; // ds-ok: points along a drawn curve
        let along = |g: &dyn Fn(f32) -> f32| (0..=n).map(|i| { let x = i as f32 / n as f32; (x, g(x)) }).collect::<Vec<_>>();
        match k {
            Curve::Eq => {
                let pts = along(&eq_y);
                let mut area = pts.clone();
                area.push((1.0, 1.0));
                area.push((0.0, 1.0));
                paint_fill(w, b, &area, theme::ca(theme::ACCENT, 0.12)); // ds-ok: the curve's soft fill
                paint_line(w, b, &pts, theme::RING_W, acc);
                for (i, (c, _, _)) in EQ_BANDS.iter().enumerate() {
                    paint_dot(w, b, (*c, eq_y(*c)), theme::sp(2.).to_f64() as f32, if i == 1 { fg() } else { acc }, i == 1);
                }
            }
            Curve::Comp => {
                paint_line(w, b, &[(0.0, 1.0), (1.0, 0.0)], theme::LINE_W, theme::c(theme::FILL_3));
                paint_line(w, b, &[(0.0, 1.0), (0.55, 0.45), (1.0, 0.3)], theme::RING_W, acc); // ds-ok: a knee's shape
                paint_dot(w, b, (0.55, 0.45), theme::sp(2.).to_f64() as f32, fg(), true); // ds-ok: the threshold on the knee
            }
            Curve::Decay => {
                let pts = along(&|x: f32| if x < 0.08 { 1.0 } else { 1.0 - 0.85 * (-(x - 0.08) * 4.0).exp() }); // ds-ok: predelay, then the tail
                let mut area = pts.clone();
                area.push((1.0, 1.0));
                paint_fill(w, b, &area, theme::ca(theme::ACCENT, 0.2)); // ds-ok: the tail's soft fill
                paint_line(w, b, &pts, theme::RING_W, acc);
            }
            Curve::Env => {
                let pts = [(0.0, 0.95), (0.12, 0.1), (0.3, 0.4), (0.72, 0.4), (1.0, 0.95)]; // ds-ok: attack, decay, sustain, release
                paint_line(w, b, &pts, theme::RING_W, acc);
                for p in &pts[1..4] { paint_dot(w, b, *p, theme::sp(1.5).to_f64() as f32, fg(), false); }
            }
        }
    }).size_full()
}

/// Pads' names and keys (a kit Togeda made from tracks).
const PADS: [(&str, &str); 16] = [
    ("Kick", "C1"), ("Snare", "D1"), ("Clap", "D#1"), ("Hat", "F#1"), ("Open Hat", "A#1"), ("Tom", "A1"), ("Rim", "C#1"), ("Crash", "C#2"),
    ("Ride", "D#2"), ("Shaker", "A#2"), ("Perc 1", "G1"), ("Perc 2", "G#1"), ("Snap", "E1"), ("Sub", "B0"), ("Fx 1", "C2"), ("Fx 2", "D2"),
];

/// One slot's control, filling its box.
fn control(c: C, w: f32, h: f32) -> AnyElement {
    let center = || div().w(px(w)).h(px(h)).flex().flex_col().items_center().justify_center();
    match c {
        C::K(n, v, t) | C::Pin(n, v, t) => center().relative().gap(px(theme::LINE_W))
            .child(words(n, fg3()).w_full().text_center().whitespace_nowrap())
            .child(knob_face(v, KNOB))
            .child(words(t, fg2()).w_full().text_center().whitespace_nowrap())
            .when(matches!(c, C::Pin(..)), |d| d.child(div().absolute().top(theme::sp(0.5)).right(theme::sp(1.)).size(theme::sp(1.5)).rounded(theme::round(f(theme::sp(1.5)))).bg(theme::c(theme::ACCENT))))
            .into_any_element(),
        C::KL(n, v, t) => center().gap(theme::sp(1.))
            .child(words(n, fg3()).text_center())
            .child(knob_face(v, U))
            .child(div().text_size(px(theme::T_BASE)).text_color(fg()).child(t.to_string()))
            .into_any_element(),
        C::T(n, on) => center().child(div().flex().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1))
            .text_size(px(theme::T_MICRO)).bg(theme::c(if on { theme::ACCENT } else { theme::FILL_3 })).text_color(theme::c(if on { theme::WHITE } else { theme::FG }))
            .child(n.to_string())).into_any_element(),
        C::Two(a, b, second) => {
            let half = |s: &str, on: bool| div().flex_1().h_full().flex().items_center().justify_center().rounded(px(theme::R1))
                .when(on, |d| d.bg(theme::c(theme::FILL_4))).text_size(px(theme::T_XS)).text_color(if on { fg() } else { fg2() }).child(s.to_string());
            center().px(theme::sp(0.5)).child(div().w_full().h(px(theme::H_CTL_SM)).flex().p(px(theme::LINE_W)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                .child(half(a, !second)).child(half(b, second))).into_any_element()
        }
        C::M(n, v) => center().px(theme::sp(0.5)).child(div().w_full().h(px(theme::H_CTL_SM)).flex().items_center().gap(theme::sp(1.)).px(theme::sp(1.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3))
            .when(!n.is_empty(), |d| d.child(words(n, fg3()).flex_none()))
            .child(words(v, fg()).flex_1().min_w_0().whitespace_nowrap())
            .child(icon::glyph(Icon::Chevron, GLYPH).text_color(fg2()))).into_any_element(),
        C::Me(n, lvl, squash) => {
            let well_h = h - 2.0 * LEAD - f(theme::sp(2.));
            let lit = well_h * lvl;
            center().gap(theme::sp(0.5))
                .child(words(n, fg3()))
                .child(div().relative().w(theme::sp(2.)).h(px(well_h)).bg(theme::c(theme::SUNK)).rounded(px(theme::R1))
                    .child(div().absolute().left_0().right_0().h(px(lit)).bg(theme::c(if squash { theme::WARNING } else { theme::LEVEL }))
                        .map(|d| if squash { d.top_0() } else { d.bottom_0() })))
                .child(words(if squash { "−6.2" } else { "−12" }, fg2()))
                .into_any_element()
        }
        C::Xy(a, b) => div().w(px(w)).h(px(h)).p(theme::sp(0.5)).child(div().relative().size_full().rounded(px(theme::R1)).bg(theme::c(theme::PAGE)).overflow_hidden()
            .child(canvas(|_, _, _| (), |b, _, w, _| {
                let g = theme::c(theme::FILL_2);
                paint_line(w, b, &[(0.62, 0.0), (0.62, 1.0)], theme::LINE_W, g); // ds-ok: the dot's cross
                paint_line(w, b, &[(0.0, 0.35), (1.0, 0.35)], theme::LINE_W, g); // ds-ok: the dot's cross
                paint_dot(w, b, (0.62, 0.35), theme::sp(2.5).to_f64() as f32, theme::c(theme::ACCENT), false); // ds-ok: the dot
            }).size_full())
            .child(micro(a, fg3()).absolute().bottom(theme::sp(0.5)).left(theme::sp(1.)))
            .child(micro(b, fg3()).absolute().top(theme::sp(0.5)).left(theme::sp(1.))))
            .into_any_element(),
        C::Cv(k) => div().w(px(w)).h(px(h)).p(theme::sp(0.5)).child(div().size_full().rounded(px(theme::R1)).bg(theme::c(theme::PAGE)).overflow_hidden().child(curve_el(k))).into_any_element(),
        C::Pads(rows) => {
            let (pw, ph) = (w / 4.0, h / rows as f32);
            let mut g = div().w(px(w)).h(px(h)).flex().flex_wrap();
            for (i, (n, key)) in PADS.iter().take(rows * 4).enumerate() {
                let picked = i == 0;
                let playing = i == 3;
                g = g.child(div().w(px(pw)).h(px(ph)).p(px(theme::LINE_W)).child(div().size_full().flex().flex_col().justify_between().px(theme::sp(0.5)).py(theme::sp(0.5)).rounded(px(theme::R1))
                    .bg(theme::c(if playing { theme::FILL_4 } else { theme::FILL_3 }))
                    .when(picked, |d| d.border_1().border_color(theme::c(theme::ACCENT)))
                    .child(words(n, fg()))
                    .child(div().flex().justify_between().child(micro(key, fg3())).when(pw > U * 0.9, |d| d.child(micro("M S", fg3())))))); // ds-ok: M and S where the pad is wide enough
            }
            g.into_any_element()
        }
        C::F(n, v) => center().px(theme::sp(0.5)).child(div().w_full().h(px(theme::H_CTL_SM)).flex().items_center().justify_between().gap(theme::sp(1.)).px(theme::sp(1.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3))
            .child(words(n, fg3())).child(words(v, fg()))).into_any_element(),
        C::H(n) => div().relative().w(px(w)).h(px(h)).flex().items_end().px(theme::sp(0.5))
            .child(micro(n, fg2()).font_weight(FontWeight::MEDIUM))
            .child(crate::kit::groove::edge(crate::kit::groove::Side::Bottom)).into_any_element(),
        C::Pg(n, of) => center().px(theme::sp(0.5)).child(div().w_full().h(px(theme::H_CTL_SM)).flex().items_center().gap(theme::sp(0.5)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_1))
            .child(icon::turned(Icon::Chevron, GLYPH, 90.0).text_color(fg2()))
            .child(words(n, fg()).font_weight(FontWeight::MEDIUM).whitespace_nowrap())
            .child(icon::glyph(Icon::Chevron, GLYPH).text_color(fg2()))
            .child(div().flex_1())
            .child(words(of, fg3()).whitespace_nowrap())
            .child(icon::turned(Icon::Chevron, GLYPH, -90.0).text_color(fg2()))).into_any_element(),
        C::S(s, typed) => center().px(theme::sp(0.5)).child(div().w_full().h(px(theme::H_CTL_SM)).flex().items_center().gap(theme::sp(1.)).px(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3))
            .when(typed, |d| d.border_1().border_color(theme::c(theme::ACCENT)))
            .child(icon::glyph(Icon::Search, GLYPH).text_color(fg2()))
            .child(words(s, if typed { fg() } else { fg3() }).whitespace_nowrap())).into_any_element(),
        C::Gone(n) => div().w(px(w)).h(px(h)).p(theme::sp(0.5)).child(div().size_full().flex().flex_col().items_center().justify_center().gap(theme::sp(0.5)).px(theme::sp(1.)).rounded(px(theme::R1))
            .border_1().border_dashed().border_color(theme::c(theme::WARNING))
            .child(icon::glyph(Icon::Info, GLYPH).text_color(theme::c(theme::WARNING)))
            .child(words(n, fg2()).text_center())).into_any_element(),
        C::Empty => div().w(px(w)).h(px(h)).p(theme::sp(1.)).child(div().size_full().rounded(px(theme::R1)).border_1().border_dashed().border_color(theme::c(theme::FILL_3))).into_any_element(),
        C::Note(s) => div().w(px(w)).h(px(h)).flex().items_center().px(theme::sp(0.5)).child(words(s, fg3())).into_any_element(),
    }
}

fn slot_el(s: &Slot, picked: bool) -> AnyElement {
    let (x, y, w, h, c) = *s;
    let (w, h) = (w * U, h * U);
    div().absolute().left(px(x * U)).top(px(y * U)).w(px(w)).h(px(h))
        .when(picked, |d| d.border_1().border_color(theme::c(theme::ACCENT)).rounded(px(theme::R1)).bg(theme::ca(theme::ACCENT, 0.1)) // ds-ok: a picked slot's tint
            .child(div().absolute().right_0().bottom_0().size(theme::sp(1.5)).bg(theme::c(theme::ACCENT))))
        .child(control(c, w, h))
        .into_any_element()
}

/// The dashed unit grid under the slots (the anatomy, Edit Look).
fn unit_grid(cols: f32) -> AnyElement {
    let mut g = div().absolute().top_0().left_0().size_full();
    for j in 0..BODY_H as usize {
        for i in 0..cols as usize {
            g = g.child(div().absolute().left(px(i as f32 * U)).top(px(j as f32 * U)).size(px(U)).border_1().border_dashed().border_color(theme::c(theme::FILL_3)));
        }
    }
    g.into_any_element()
}

fn title_bar(name: &str, ex: &Ex) -> gpui::Div {
    div().flex().flex_none().items_center().gap(theme::sp(0.5)).h(theme::sp(5.)).pr(theme::sp(0.5))
        .child(div().flex().flex_none().items_center().justify_center().size(theme::sp(5.)).child(div().size(theme::sp(2.5)).bg(theme::c(theme::ACCENT))))
        .child(icon::glyph(Icon::Chevron, GLYPH).text_color(fg2()))
        .child(div().flex_1().min_w_0().text_size(px(theme::T_XS)).font_weight(FontWeight::MEDIUM).whitespace_nowrap().child(name.to_string()))
        .when(ex.search, |d| d.child(icon::glyph(Icon::Search, GLYPH).text_color(fg2())))
        .when_some(ex.spark, |d, lit| d.child(div().flex().items_center().justify_center().size(theme::sp(5.)).rounded(px(theme::R1))
            .when(lit, |d| d.bg(theme::c(theme::ACCENT))).child(icon::glyph(Icon::Sparkle, GLYPH).text_color(if lit { theme::c(theme::WHITE) } else { fg2() }))))
        .child(icon::glyph(Icon::Dots, GLYPH).text_color(fg2()))
}

/// The sound line (surf.rs) or the Look line: ‹ name ▾ › on fill-1.
fn line(prefix: Option<&str>, name: &str) -> gpui::Div {
    div().flex().flex_none().items_center().gap(theme::sp(0.5)).h(theme::sp(5.)).bg(theme::c(theme::FILL_1))
        .child(icon::turned(Icon::Chevron, GLYPH, 90.0).text_color(fg2()))
        .when_some(prefix, |d, p| d.child(words(p, fg3())))
        .child(words(name, fg()).flex_1().min_w_0().whitespace_nowrap())
        .child(icon::glyph(Icon::Chevron, GLYPH).text_color(fg2()))
        .child(icon::turned(Icon::Chevron, GLYPH, -90.0).text_color(fg2()))
}

/// The foot; a card under 4 units shows Plug-in Window as its glyph, so the look's source fits beside it.
fn foot(ft: Foot, narrow: bool) -> gpui::Div {
    let bar = div().relative().flex().flex_none().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).px(theme::sp(1.5))
        .child(crate::kit::groove::edge(crate::kit::groove::Side::Top));
    match ft {
        Foot::Count(s) => bar.child(if narrow { div().flex().flex_none().items_center().justify_center().size(px(theme::H_CTL_XS)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_3))
                .child(icon::glyph(Icon::Plug, GLYPH).text_color(fg())) } else { tiny("Plug-in Window", false) }).child(div().flex_1()).child(words(s, fg3()).whitespace_nowrap()),
        Foot::Keep(s) => bar.child(icon::glyph(Icon::Sparkle, GLYPH).text_color(fg2())).child(words(s, fg2()).whitespace_nowrap()).child(div().flex_1())
            .child(tiny("Back", false)).child(tiny("Keep", true)),
        Foot::Edit => bar.child(words("Edit Look", fg2())).child(div().flex_1()).child(tiny("Revert", false)).child(tiny("Done", true)),
    }
}

/// A card: title bar, sound line (and a Look line), the body's slots on the unit grid, the foot.
fn card(sp: &Spec, ex: Ex) -> AnyElement {
    let bw = sp.w * U;
    let mut body = div().relative().w(px(bw)).h(px(BODY_H * U));
    if ex.grid { body = body.child(unit_grid(sp.w)); }
    for (i, s) in sp.slots.iter().enumerate() { body = body.child(slot_el(s, ex.pick == Some(i))); }
    if let Some(p) = ex.prompt {
        body = body.child(div().absolute().top_0().left_0().size_full().flex().flex_col().gap(theme::sp(1.5)).bg(theme::c(theme::FILL_2_SOLID))
            .child(words("Ask Agent for a look", fg2()))
            .child(div().flex_1().p(theme::sp(1.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3)).border_1().border_color(theme::c(theme::ACCENT))
                .text_size(px(theme::T_XS)).line_height(px(LEAD)).text_color(fg()).child(p.to_string()))
            .child(micro("Togeda's controls only: knobs, meters, displays, pads", fg3()))
            .child(div().flex().gap(theme::sp(1.)).justify_end().child(tiny("Cancel", false)).child(tiny("Ask", true))));
    }
    let inner = div().p(px(pad())).child(body);
    div().relative().flex().flex_col().flex_none().w(px(bw + 2.0 * pad())).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
        .when(ex.picked, |d| d.border_1().border_color(theme::c(theme::ACCENT)))
        .child(title_bar(sp.name, &ex))
        .when_some(sp.sound, |d, s| d.child(line(None, s)))
        .when_some(ex.look, |d, s| d.child(line(Some("Look"), s)))
        .child(inner)
        .when(ex.ask_line, |d| d.child(div().px(theme::sp(1.5)).pb(theme::sp(1.5)).child(div().flex().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).px(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3))
            .child(icon::glyph(Icon::Sparkle, GLYPH).text_color(fg2())).child(words("Ask Claude for a change…", fg3())))))
        .child(foot(sp.foot, sp.w < 4.0)) // ds-ok: four units hold Plug-in Window in words
        .when_some(ex.float_prompt, |d, p| d.child(div().absolute().top(theme::sp(5.)).left(theme::sp(2.)).right(theme::sp(2.)).flex().flex_col().gap(theme::sp(1.5)).p(theme::sp(2.))
            .rounded(px(theme::R2)).bg(theme::c(theme::FLOAT)).shadow(theme::shadow_pop())
            .child(div().h(px(U)).p(theme::sp(1.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3)).border_1().border_color(theme::c(theme::ACCENT))
                .text_size(px(theme::T_XS)).line_height(px(LEAD)).text_color(fg()).child(p.to_string()))
            .child(div().flex().gap(theme::sp(1.)).justify_end().child(tiny("Cancel", false)).child(tiny("Ask", true)))))
        .into_any_element()
}

// ---------------------------------------------------------------------------------------------------------------
// The six plug-ins under each system. Names are generic; values are made up but plausible.

use C::*;
use Curve as V;

// CA: today's card on the unit grid.
static EQ_CA: &[Slot] = &[(0., 0., 4., 1., Cv(V::Eq)), (0., 1., 4., 0.25, Note("Band 2 · Bell")),
    (0., 1.25, 1., 1., K("Freq", 0.55, "1.2 kHz")), (1., 1.25, 1., 1., K("Gain", 0.62, "+3.0 dB")), (2., 1.25, 1., 1., K("Q", 0.4, "0.71")), (3., 1.25, 1., 1., K("Output", 0.5, "0.0 dB"))];
static COMP_CA: &[Slot] = &[(0., 0., 1., 1., K("Gain", 0.5, "+4.0")), (1., 0., 1., 1., K("Peak Red.", 0.7, "62")), (2., 0.25, 1., 0.5, T("Limit", false))];
static REV_CA: &[Slot] = &[(0., 0., 1., 1., K("Mix", 0.3, "30 %")), (1., 0., 1., 1., K("Predelay", 0.2, "12 ms")), (2., 0., 1., 1., K("Decay", 0.55, "2.4 s")), (3., 0., 1., 1., K("Size", 0.6, "60 %")),
    (0., 1., 1., 1., K("Attack", 0.3, "40 %")), (1., 1., 1., 1., K("Early", 0.4, "−6 dB")), (2., 1., 1., 1., K("Late", 0.6, "−2 dB")), (3., 1., 1., 1., K("Hi Cut", 0.7, "8 kHz"))];
static SYN_CA: &[Slot] = &[(0., 0., 1., 1., K("Volume", 0.7, "−3 dB")), (1., 0., 1., 1., K("Part A", 0.8, "0 dB")), (2., 0., 1., 1., K("Cutoff", 0.45, "900 Hz")), (3., 0., 1., 1., K("Reso", 0.3, "30 %")),
    (0., 1., 1., 1., K("Attack", 0.1, "5 ms")), (1., 1., 1., 1., K("Decay", 0.4, "400 ms")), (2., 1., 1., 1., K("Sustain", 0.6, "60 %")), (3., 1., 1., 1., K("Release", 0.5, "1.2 s"))];
static KIT_CA: &[Slot] = &[(0., 0., 5.25, 3., Pads(4)), (5.5, 0., 2., 0.25, H("Kick · C1")), (5.5, 0.5, 2., 0.5, Two("M", "S", false)),
    (5.5, 1.0, 1., 1., K("Level", 0.6, "0.0 dB")), (5.5, 2.25, 2., 0.5, T("Listen", false))];
static DEV_CA: &[Slot] = &[(0., 0., 1., 1., K("Time", 0.4, "3/16")), (1., 0., 1., 1., K("Feedback", 0.45, "45 %")), (2., 0., 1., 1., K("Duck", 0.6, "−9 dB")),
    (0., 1., 1., 1., K("Wobble", 0.3, "0.4 Hz")), (1., 1., 1., 1., K("Mix", 0.35, "35 %"))];

// CB: pages of eight, every card 4 x 2 knobs.
static EQ_CB: &[Slot] = &[(0., 0., 4., 0.5, Pg("Band 2", "2 of 25")),
    (0., 0.5, 1., 1., K("Freq", 0.55, "1.2 kHz")), (1., 0.5, 1., 1., K("Gain", 0.62, "+3.0 dB")), (2., 0.5, 1., 1., K("Q", 0.4, "0.71")), (3., 0.5, 1., 1., K("Shape", 0.2, "Bell")),
    (0., 1.5, 1., 1., K("Dynamic", 0.5, "0.0 dB")), (1., 1.5, 1., 1., K("Thresh", 0.6, "−18 dB")), (2., 1.5, 1., 1., K("Slope", 0.3, "12 dB")), (3., 1.5, 1., 1., K("Stereo", 0.5, "Both"))];
static COMP_CB: &[Slot] = &[(0., 0., 4., 0.5, Pg("Main", "1 of 1")),
    (0., 0.5, 1., 1., K("Gain", 0.5, "+4.0")), (1., 0.5, 1., 1., K("Peak Red.", 0.7, "62")), (2., 0.5, 1., 1., K("Mode", 0.0, "Comp")), (3., 0.5, 1., 1., Empty),
    (0., 1.5, 1., 1., Empty), (1., 1.5, 1., 1., Empty), (2., 1.5, 1., 1., Empty), (3., 1.5, 1., 1., Empty)];
static REV_CB: &[Slot] = &[(0., 0., 4., 0.5, Pg("Main", "1 of 3")),
    (0., 0.5, 1., 1., K("Mix", 0.3, "30 %")), (1., 0.5, 1., 1., K("Predelay", 0.2, "12 ms")), (2., 0.5, 1., 1., K("Decay", 0.55, "2.4 s")), (3., 0.5, 1., 1., K("Size", 0.6, "60 %")),
    (0., 1.5, 1., 1., K("Hi Cut", 0.7, "8 kHz")), (1., 1.5, 1., 1., K("Lo Cut", 0.15, "120 Hz")), (2., 1.5, 1., 1., K("Early", 0.4, "−6 dB")), (3., 1.5, 1., 1., K("Late", 0.6, "−2 dB"))];
static SYN_CB: &[Slot] = &[(0., 0., 4., 0.5, Pg("A · Filter", "4 of 151")),
    (0., 0.5, 1., 1., K("Cutoff", 0.45, "900 Hz")), (1., 0.5, 1., 1., K("Reso", 0.3, "30 %")), (2., 0.5, 1., 1., K("Env Amt", 0.6, "+40 %")), (3., 0.5, 1., 1., K("Key Track", 0.5, "50 %")),
    (0., 1.5, 1., 1., K("Drive", 0.2, "2 dB")), (1., 1.5, 1., 1., K("Type", 0.1, "LP 24")), (2., 1.5, 1., 1., K("Attack", 0.1, "5 ms")), (3., 1.5, 1., 1., K("Release", 0.5, "1.2 s"))];
static KIT_CB: &[Slot] = &[(0., 0., 4., 0.5, Pg("Levels 1–8", "1 of 2")),
    (0., 0.5, 1., 1., K("Kick", 0.6, "0.0")), (1., 0.5, 1., 1., K("Snare", 0.55, "−1.5")), (2., 0.5, 1., 1., K("Clap", 0.5, "−3.0")), (3., 0.5, 1., 1., K("Hat", 0.4, "−6.0")),
    (0., 1.5, 1., 1., K("Open Hat", 0.4, "−6.0")), (1., 1.5, 1., 1., K("Tom", 0.5, "−2.0")), (2., 1.5, 1., 1., K("Rim", 0.45, "−4.0")), (3., 1.5, 1., 1., K("Crash", 0.35, "−8.0"))];
static DEV_CB: &[Slot] = &[(0., 0., 4., 0.5, Pg("Device", "1 of 1")),
    (0., 0.5, 1., 1., K("Time", 0.4, "3/16")), (1., 0.5, 1., 1., K("Feedback", 0.45, "45 %")), (2., 0.5, 1., 1., K("Duck", 0.6, "−9 dB")), (3., 0.5, 1., 1., K("Wobble", 0.3, "0.4 Hz")),
    (0., 1.5, 1., 1., K("Mix", 0.35, "35 %")), (1., 1.5, 1., 1., Empty), (2., 1.5, 1., 1., Empty), (3., 1.5, 1., 1., Empty)];

// CC: Live's device view, columns and a display.
static EQ_CC: &[Slot] = &[(0., 0., 3., 2.5, Cv(V::Eq)), (0., 2.5, 3., 0.5, M("Band", "2 · Bell")),
    (3., 0., 1., 1., K("Freq", 0.55, "1.2 kHz")), (3., 1., 1., 1., K("Gain", 0.62, "+3.0 dB")), (3., 2., 1., 1., K("Q", 0.4, "0.71")),
    (4., 0., 1., 1., K("Output", 0.5, "0.0 dB")), (4., 1., 1., 1., K("Scale", 0.7, "100 %")), (4., 2.25, 1., 0.5, T("Solo", false))];
static COMP_CC: &[Slot] = &[(0., 0., 2., 2., Cv(V::Comp)), (0., 2., 1., 1., K("Gain", 0.5, "+4.0")), (1., 2., 1., 1., K("Peak Red.", 0.7, "62")),
    (2., 0., 1., 2.25, Me("GR", 0.35, true)), (2., 2.25, 1., 0.5, T("Limit", false))];
static REV_CC: &[Slot] = &[(0., 0., 2., 2.25, Cv(V::Decay)), (0., 2.25, 2., 0.5, Two("Hall", "Plate", false)),
    (2., 0., 1., 1., K("Mix", 0.3, "30 %")), (2., 1., 1., 1., K("Predelay", 0.2, "12 ms")), (2., 2., 1., 1., K("Decay", 0.55, "2.4 s")),
    (3., 0., 1., 1., K("Size", 0.6, "60 %")), (3., 1., 1., 1., K("Hi Cut", 0.7, "8 kHz")), (3., 2., 1., 1., K("Lo Cut", 0.15, "120 Hz"))];
static SYN_CC: &[Slot] = &[(0., 0., 1., 1., K("Cutoff", 0.45, "900 Hz")), (0., 1., 1., 1., K("Reso", 0.3, "30 %")), (0., 2., 1., 1., K("Env Amt", 0.6, "+40 %")),
    (1., 0., 3., 1., Cv(V::Env)), (1., 1., 1., 1., K("Attack", 0.1, "5 ms")), (2., 1., 1., 1., K("Decay", 0.4, "400 ms")), (3., 1., 1., 1., K("Sustain", 0.6, "60 %")),
    (1., 2., 1., 1., K("Release", 0.5, "1.2 s")), (2., 2., 1., 1., K("Volume", 0.7, "−3 dB")), (3., 2.25, 1., 0.5, M("", "A"))];
static KIT_CC: &[Slot] = &[(0., 0., 4., 3., Pads(4)), (4.25, 0., 1., 0.25, H("Kick")), (4.25, 0.25, 1., 1., K("Level", 0.6, "0.0 dB")),
    (4.25, 1.5, 1., 0.5, Two("M", "S", false)), (4.25, 2.25, 1., 0.5, T("Listen", false))];
static DEV_CC: &[Slot] = &[(0., 0., 1., 0.25, H("Delay")), (0., 0.25, 1., 1., K("Time", 0.4, "3/16")), (0., 1.25, 1., 1., K("Feedback", 0.45, "45 %")),
    (1., 0., 1., 0.25, H("Duck")), (1., 0.25, 1., 1., K("Duck", 0.6, "−9 dB")), (1., 1.25, 1., 1., K("Wobble", 0.3, "0.4 Hz")),
    (2., 0., 1., 0.25, H("Out")), (2., 0.25, 1., 1., K("Mix", 0.35, "35 %"))];

// CD: a look file per plug-in places kit controls freely on the grid.
static EQ_CD: &[Slot] = &[(0., 0., 4., 2., Cv(V::Eq)),
    (0., 2., 1., 1., K("Freq", 0.55, "1.2 kHz")), (1., 2., 1., 1., K("Gain", 0.62, "+3.0 dB")), (2., 2., 1., 1., K("Q", 0.4, "0.71")), (3., 2., 1., 1., K("Output", 0.5, "0.0 dB"))];
static COMP_CD: &[Slot] = &[(0., 0., 2., 2., KL("Peak Reduction", 0.7, "62")), (2., 0., 1., 2., Me("GR", 0.4, true)),
    (0., 2., 1., 1., K("Gain", 0.5, "+4.0")), (1., 2.25, 2., 0.5, Two("Comp", "Limit", false))];
static REV_CD: &[Slot] = &[(0., 0., 3., 1., Cv(V::Decay)),
    (0., 1., 1., 1., K("Mix", 0.3, "30 %")), (1., 1., 1., 1., K("Decay", 0.55, "2.4 s")), (2., 1., 1., 1., K("Size", 0.6, "60 %")),
    (0., 2.25, 1.5, 0.5, F("Pre", "12 ms")), (1.5, 2.25, 1.5, 0.5, M("", "Hall"))];
static SYN_CD: &[Slot] = &[(0., 0., 2., 2., Xy("Timbre", "Motion")),
    (2., 0., 1., 1., K("Cutoff", 0.45, "900 Hz")), (3., 0., 1., 1., K("Reso", 0.3, "30 %")), (2., 1., 1., 1., K("Attack", 0.1, "5 ms")), (3., 1., 1., 1., K("Release", 0.5, "1.2 s")),
    (0., 2.25, 2., 0.5, M("Part", "A · Warm Pad")), (2., 2., 1., 1., K("Volume", 0.7, "−3 dB")), (3., 2., 1., 1., K("Space", 0.4, "40 %"))];
static KIT_CD: &[Slot] = &[(0., 0., 4., 3., Pads(4))];
static DEV_CD: &[Slot] = &[(0., 0., 2., 2., KL("Wobble", 0.3, "0.4 Hz")), (2., 0., 1., 2., Me("Duck", 0.5, true)),
    (0., 2., 1., 1., K("Time", 0.4, "3/16")), (1., 2., 1., 1., K("Feedback", 0.45, "45 %")), (2., 2., 1., 1., K("Mix", 0.35, "35 %"))];

// CE: laid out from the parameter data alone.
static EQ_CE: &[Slot] = &[(0., 0., 4., 1.25, Cv(V::Eq)), (0., 1.25, 4., 0.25, H("Band 2 · click a band on the curve")),
    (0., 1.5, 1., 1., K("Freq", 0.55, "1.2 kHz")), (1., 1.5, 1., 1., K("Gain", 0.62, "+3.0 dB")), (2., 1.5, 1., 1., K("Q", 0.4, "0.71")), (3., 1.75, 1., 0.5, M("", "Bell")),
    (0., 2.5, 2., 0.5, F("Output", "0.0 dB")), (2., 2.5, 1., 0.5, T("Solo", false)), (3., 2.5, 1., 0.5, T("On", true))];
static COMP_CE: &[Slot] = &[(0., 0., 1., 1., K("Gain", 0.5, "+4.0")), (1., 0., 1., 1., K("Peak Red.", 0.7, "62")), (0., 1.25, 2., 0.5, Two("Comp", "Limit", false))];
static REV_CE: &[Slot] = &[(0., 0., 3., 0.25, H("Main")), (0., 0.25, 1., 1., K("Mix", 0.3, "30 %")), (1., 0.25, 1., 1., K("Predelay", 0.2, "12 ms")), (2., 0.25, 1., 1., K("Decay", 0.55, "2.4 s")),
    (0., 1.25, 3., 0.25, H("EQ")), (0., 1.5, 1., 1., K("Hi Cut", 0.7, "8 kHz")), (1., 1.5, 1., 1., K("Lo Cut", 0.15, "120 Hz")), (2., 1.75, 1., 0.5, M("", "Hall")),
    (0., 2.5, 3., 0.5, Pg("Early", "2 of 3"))];
static SYN_CE: &[Slot] = &[(0., 0., 4., 0.5, S("Search 1,204 parameters", false)), (0., 0.5, 4., 0.5, Pg("A · Filter", "3 of 40")),
    (0., 1., 1., 1., K("Cutoff", 0.45, "900 Hz")), (1., 1., 1., 1., K("Reso", 0.3, "30 %")), (2., 1., 1., 1., K("Env Amt", 0.6, "+40 %")), (3., 1., 1., 1., K("Drive", 0.2, "2 dB")),
    (0., 2.25, 2., 0.5, T("Key Track", true)), (2., 2.25, 2., 0.5, M("Type", "LP 24"))];
static KIT_CE: &[Slot] = &[(0., 0., 4., 3., Pads(4))];
static DEV_CE: &[Slot] = &[(0., 0., 2., 0.25, H("Delay")), (0., 0.25, 1., 1., K("Time", 0.4, "3/16")), (1., 0.25, 1., 1., K("Feedback", 0.45, "45 %")),
    (0., 1.25, 2., 0.25, H("Duck")), (0., 1.5, 1., 1., K("Duck", 0.6, "−9 dB")), (1., 1.5, 1., 1., K("Wobble", 0.3, "0.4 Hz")),
    (2., 0., 1., 0.25, H("Out")), (2., 0.25, 1., 1., K("Mix", 0.35, "35 %"))];

// CF: Auto, then a look, then pins on top; search finds the rest.
static REV_CF: &[Slot] = &[(0., 0., 1., 1., Pin("Mix", 0.3, "30 %")), (1., 0., 1., 1., Pin("Decay", 0.55, "2.4 s")), (2., 0., 1., 1., Pin("Size", 0.6, "60 %")),
    (0., 1., 3., 1., Cv(V::Decay)), (0., 2., 1., 1., K("Predelay", 0.2, "12 ms")), (1., 2., 1., 1., K("Hi Cut", 0.7, "8 kHz")), (2., 2.25, 1., 0.5, M("", "Hall"))];
static SYN_CF: &[Slot] = &[(0., 0., 1., 1., Pin("Cutoff", 0.45, "900 Hz")), (1., 0., 1., 1., Pin("Motion", 0.6, "60 %")), (2., 0., 1., 1., Pin("Volume", 0.7, "−3 dB")), (3., 0., 1., 1., Pin("Space", 0.4, "40 %")),
    (0., 1., 4., 0.5, Pg("A · Filter", "3 of 40")),
    (0., 1.5, 1., 1., K("Reso", 0.3, "30 %")), (1., 1.5, 1., 1., K("Env Amt", 0.6, "+40 %")), (2., 1.5, 1., 1., K("Drive", 0.2, "2 dB")), (3., 1.75, 1., 0.5, M("", "LP")),
    (0., 2.5, 4., 0.5, S("Search 1,204 · pin any", false))];

// Counts, in CF.
static N3: &[Slot] = &[(0., 0., 1., 1., K("Thresh", 0.6, "−30 dB")), (1., 0., 1., 1., K("Release", 0.4, "80 ms")), (0., 1.25, 2., 0.5, Two("Gate", "Duck", false))];
static N12: &[Slot] = &[(0., 0., 4., 0.25, H("Mod")), (0., 0.25, 1., 1., K("Rate", 0.3, "0.8 Hz")), (1., 0.25, 1., 1., K("Depth", 0.5, "50 %")), (2., 0.25, 1., 1., K("Delay", 0.2, "7 ms")), (3., 0.25, 1., 1., K("Feedback", 0.1, "10 %")),
    (0., 1.25, 4., 0.25, H("Out")), (0., 1.5, 1., 1., K("Mix", 0.5, "50 %")), (1., 1.5, 1., 1., K("Width", 0.8, "100 %")), (2., 1.5, 1., 1., K("Hi Cut", 0.7, "9 kHz")), (3., 1.5, 1., 1., K("Lo Cut", 0.1, "80 Hz")),
    (0., 2.5, 1., 0.5, T("Sync", true)), (1., 2.5, 1., 0.5, M("", "3")), (2., 2.5, 2., 0.5, Two("Stereo", "Mono", false))];
static N200S: &[Slot] = &[(0., 0., 4., 0.5, S("cut", true)), (0., 0.5, 4., 0.25, Note("5 of 1,204 · drag one to the pins")),
    (0., 0.75, 1., 1., K("Cutoff A", 0.45, "900 Hz")), (1., 0.75, 1., 1., K("Cutoff B", 0.6, "2.1 kHz")), (2., 0.75, 1., 1., K("Cut Env", 0.5, "+20 %")), (3., 0.75, 1., 1., K("Lo Cut", 0.1, "40 Hz")),
    (0., 1.75, 1., 1., K("Hi Cut", 0.8, "16 kHz"))];

// Ask Agent frames.
static COMP_GONE: &[Slot] = &[(0., 0., 2., 2., KL("Peak Reduction", 0.7, "62")), (2., 0., 1., 2., Gone("GR: gone")),
    (0., 2., 1., 1., K("Gain", 0.5, "+4.0")), (1., 2.25, 2., 0.5, Two("Comp", "Limit", false))];
static REV_EDIT: &[Slot] = &[(0., 0., 3., 1., Cv(V::Decay)), (0., 1., 1., 1., K("Mix", 0.3, "30 %")), (1., 1., 2., 2., KL("Decay", 0.55, "2.4 s")),
    (0., 2., 1., 1., K("Size", 0.6, "60 %"))];
static DEV_GONE: &[Slot] = &[(0., 0., 2., 2., Gone("Wobble: gone in version 3")), (2., 0., 1., 2., Me("Duck", 0.5, true)),
    (0., 2., 1., 1., K("Time", 0.4, "3/16")), (1., 2., 1., 1., K("Feedback", 0.45, "45 %")), (2., 2., 1., 1., K("Mix", 0.35, "35 %"))];
static DEV_FILLED: &[Slot] = &[(0., 0., 2., 2., KL("Shimmer", 0.2, "20 %")), (2., 0., 1., 2., Me("Duck", 0.5, true)),
    (0., 2., 1., 1., K("Time", 0.4, "3/16")), (1., 2., 1., 1., K("Feedback", 0.45, "45 %")), (2., 2., 1., 1., K("Mix", 0.35, "35 %"))];
static ANATOMY: &[Slot] = &[(0., 0., 4., 1., Cv(V::Eq)), (0., 1., 1., 1., Pin("Freq", 0.55, "1.2 kHz")), (1., 1., 1., 1., K("Gain", 0.62, "+3.0 dB")), (2., 1., 1., 1., K("Q", 0.4, "0.71")),
    (3., 1., 1., 2., Me("Out", 0.6, false)), (0., 2., 2., 0.25, H("Band 2")), (0., 2.25, 2., 0.5, Two("Bell", "Shelf", false)), (2., 2.25, 1., 0.5, T("Solo", false))];

const fn spec(name: &'static str, sound: Option<&'static str>, w: f32, slots: &'static [Slot], foot: Foot) -> Spec { Spec { name, sound, w, slots, foot } }

/// The six plug-ins of a system, captioned.
fn six(sys: [(&'static [Slot], f32, &'static str); 6]) -> Vec<(&'static str, Spec, Ex)> {
    let names = ["EQ", "Compressor", "Reverb", "Synth", "Kit", "Ducking Delay"];
    let sounds = [Some("Vocal Air"), Some("Slow Glue"), Some("Big Hall"), Some("Warm Pad"), None, Some("Version 3")];
    let caps = ["EQ · 214 params", "Compressor · 3 params", "Reverb · 21 params", "Synth · 1,204 params", "Kit · 16 pads", "User device (#633) · 5 knobs"];
    (0..6).map(|i| (caps[i], spec(names[i], sounds[i], sys[i].1, sys[i].0, Foot::Count(sys[i].2)), Ex::default())).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Page parts.

fn cap(s: &str) -> gpui::Div { div().text_size(px(theme::T_XS)).line_height(px(LEAD)).text_color(fg3()).child(s.to_string()) }

/// A frame: its caption over the element.
fn framed(caption: &str, e: AnyElement) -> AnyElement {
    div().flex().flex_col().flex_none().gap(theme::sp(1.)).child(cap(caption)).child(e).into_any_element()
}

/// An option row: code and words, then its frames side by side (wrapping).
fn opt(lab: &mut Lab, code: &str, title: &str, text: &str, frames: Vec<AnyElement>) -> AnyElement {
    say(lab, format!("Plug-in card system · {code} {title} · {text}"));
    div().flex().flex_col().gap(theme::sp(2.)).py(theme::sp(4.)).border_b_1().border_color(theme::c(theme::FILL_2))
        .child(div().flex().flex_col().gap(theme::sp(1.))
            .child(div().text_size(px(theme::T_BASE)).font_weight(FontWeight::MEDIUM).text_color(fg()).child(format!("{code} · {title}")))
            .child(div().max_w(px(U * 20.)).text_size(px(theme::T_SM)).text_color(fg2()).child(text.to_string())))
        .child(div().flex().flex_wrap().items_start().gap(theme::sp(3.)).children(frames))
        .into_any_element()
}

fn cards(list: Vec<(&'static str, Spec, Ex)>) -> Vec<AnyElement> { list.into_iter().map(|(c, s, e)| framed(c, card(&s, e))).collect() }

/// A box of small words (a look file, a list).
fn text_box(lines: &[&str], w: f32) -> AnyElement {
    div().flex().flex_col().flex_none().w(px(w)).p(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_1))
        .children(lines.iter().map(|l| div().text_size(px(theme::T_XS)).line_height(px(LEAD + 2.0)).text_color(if l.starts_with('#') { fg3() } else { fg2() }).child(l.to_string()))) // ds-ok: a code line's leading
        .into_any_element()
}

/// A drawn menu (the Mac's own in the app): rows, one lit.
fn menu(rows: &[(&str, bool, bool)], w: f32) -> AnyElement {
    let mut m = div().flex().flex_col().flex_none().w(px(w)).py(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FLOAT)).shadow(theme::shadow_pop());
    for (s, lit, head) in rows {
        if s.is_empty() { m = m.child(div().my(theme::sp(1.)).h(px(theme::LINE_W)).bg(theme::c(theme::FILL_2))); continue; }
        m = m.child(div().mx(theme::sp(1.)).px(theme::sp(2.)).h(px(theme::H_CTL_SM)).flex().items_center().rounded(px(theme::R1))
            .when(*lit, |d| d.bg(theme::c(theme::ACCENT)))
            .text_size(px(if *head { theme::T_XS } else { theme::T_BASE })).text_color(if *lit { theme::c(theme::WHITE) } else if *head { fg3() } else { fg() }).child(s.to_string()));
    }
    m.into_any_element()
}

/// The Chat narrowed to a plug-in, with Claude's look as an agent edit card (AC).
fn chat() -> AnyElement {
    let bubble = |s: &str, mine: bool| div().flex().when(mine, |d| d.justify_end()).child(div().max_w(px(U * 4.)).px(theme::sp(2.)).py(theme::sp(1.5)).rounded(px(theme::R2))
        .bg(theme::c(if mine { theme::FILL_3 } else { theme::FILL_2 })).text_size(px(theme::T_XS)).line_height(px(LEAD)).text_color(fg()).child(s.to_string()));
    div().flex().flex_col().flex_none().w(px(theme::W_SIDE)).h(px(BODY_H * U + U * 1.25)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_1)).overflow_hidden()
        .child(div().flex().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL)).px(theme::sp(2.)).bg(theme::c(theme::FILL_2))
            .child(words("Chat", fg()).font_weight(FontWeight::MEDIUM)).child(div().flex_1()).child(words("Only EQ ×", fg2())))
        .child(div().flex().flex_col().flex_1().gap(theme::sp(2.)).p(theme::sp(2.))
            .child(bubble("Make EQ's card a big curve with the picked band's knobs under it, Output pinned", true))
            .child(div().flex().flex_col().gap(theme::sp(1.)).p(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                .child(div().flex().items_center().gap(theme::sp(1.)).child(icon::glyph(Icon::Sparkle, GLYPH).text_color(fg2())).child(words("Claude · EQ look", fg2())))
                .child(words("Curve 4 × 2, band knobs, Output", fg()))
                .child(div().flex().gap(theme::sp(1.)).child(tiny("Before", false)).child(tiny("After", false)).child(div().flex_1()).child(tiny("Revert", false)).child(tiny("Keep", true)))))
        .child(div().flex().items_center().gap(theme::sp(1.)).p(theme::sp(2.))
            .child(div().flex_1().h(px(theme::H_CTL_SM)).flex().items_center().px(theme::sp(1.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3)).child(words("Ask Claude about EQ", fg3())))
            .child(tiny("Ask Agent", true)))
        .into_any_element()
}

/// Edit Look's tray: what isn't on the card and the controls a slot can be (AD).
fn tray() -> AnyElement {
    let row = |s: &str, lit: bool| div().flex().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1)).bg(theme::c(if lit { theme::FILL_3 } else { theme::FILL_1 }))
        .text_size(px(theme::T_XS)).text_color(if lit { fg() } else { fg2() }).child(s.to_string());
    let chip = |s: &str, lit: bool| div().flex().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1)).bg(theme::c(if lit { theme::FILL_4 } else { theme::FILL_3 }))
        .text_size(px(theme::T_XS)).text_color(fg()).child(s.to_string());
    div().flex().flex_col().flex_none().gap(theme::sp(1.)).w(px(U * 3.5)).p(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
        .child(words("Not on the card (17)", fg3()))
        .child(row("Predelay", true)).child(row("Hi Cut", false)).child(row("Lo Cut", false)).child(row("Early", false)).child(row("Late", false)).child(row("Mode", false))
        .child(div().h(theme::sp(1.)))
        .child(words("Decay is a", fg3()))
        .child(div().flex().flex_wrap().gap(theme::sp(1.))
            .child(chip("Knob", false)).child(chip("Large Knob", true)).child(chip("Field", false)).child(chip("Meter", false)).child(chip("Display", false)))
        .into_any_element()
}

/// The anatomy: a card with its grid and the parts named; the controls a slot can hold, each in its box.
fn anatomy(lab: &mut Lab) -> AnyElement {
    let sp_ = spec("EQ", Some("Vocal Air"), 4., ANATOMY, Foot::Count("Look: Auto · 214 params"));
    let parts = [
        "Title bar · 20 pt: the switch, fold, name (one line, wraps to two), ✦ Ask Agent where an option puts it, ···",
        "Sound line · 20 pt: ‹ preset ▾ › (Preset surfing, Sound options); none on a kit",
        "Body · a grid of units: 1 unit = a knob cell, 56 pt (2 x H_CTL); 3 units tall (168 pt, Live's device height, no scrolling); 1–6 units wide; slots snap to ¼ unit",
        "Foot · 22 pt, debossed line over it: Plug-in Window, where the look comes from, the count",
        "Slots: kit controls only, each with a size in units (below); a pinned macro has the blue dot; a display is a dark picture box (P-b)",
        "Spacing: 6 pt round the body (sp 1.5), cards 4 pt apart on the page, corners R2, fills fill-2 card, fill-1 lines, fill-3 controls",
    ];
    for p in parts { say(lab, format!("Plug-in card system · Anatomy · {p}")); }
    let left = framed("A card on its unit grid (EQ, 4 units)", card(&sp_, Ex { grid: true, spark: Some(false), ..Ex::default() }));
    let right = div().flex().flex_col().gap(theme::sp(1.5)).w(px(NOTE_W * 1.6))
        .children(parts.iter().enumerate().map(|(i, p)| div().flex().gap(theme::sp(2.))
            .child(div().w(theme::sp(4.)).flex_none().text_size(px(theme::T_SM)).text_color(fg3()).child(format!("{}", i + 1)))
            .child(div().text_size(px(theme::T_SM)).text_color(fg2()).child(p.to_string()))));
    let catalog: [(&str, f32, f32, C); 13] = [
        ("Knob · 1 × 1", 1., 1., K("Freq", 0.55, "1.2 kHz")), ("Large knob · 2 × 2", 2., 2., KL("Peak Reduction", 0.7, "62")),
        ("Toggle · 1 × ½ (2 steps)", 1., 0.5, T("Limit", true)), ("Two-step · 2 × ½ (3 steps or a pair)", 2., 0.5, Two("Comp", "Limit", false)),
        ("Menu · 1–2 × ½ (4–16 steps)", 2., 0.5, M("Mode", "Hall")), ("Value field · 1–2 × ½", 2., 0.5, F("Pre", "12 ms")),
        ("Meter · 1 × 2–3", 1., 2., Me("GR", 0.4, true)), ("XY · 2 × 2", 2., 2., Xy("Timbre", "Motion")),
        ("Curve display · 2–6 × 1–3", 3., 1., Cv(V::Eq)), ("Pad grid · 4 × 3 (kit)", 4., 2., Pads(3)),
        ("Heading · n × ¼", 2., 0.25, H("Band 2")), ("Page line · 4 × ½", 4., 0.5, Pg("A · Filter", "3 of 40")), ("Search · 4 × ½", 4., 0.5, S("Search 214 parameters", false)),
    ];
    for (c, ..) in &catalog { say(lab, format!("Plug-in card system · Controls · {c}")); }
    let cat = div().flex().flex_wrap().items_start().gap(theme::sp(3.)).children(catalog.iter().map(|(c, w, h, k)| {
        framed(c, div().relative().w(px(w * U)).h(px(h * U)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_2)).child(slot_el(&(0., 0., *w, *h, *k), false)).into_any_element())
    }));
    div().flex().flex_col().gap(theme::sp(4.))
        .child(div().flex().items_start().gap(theme::sp(6.)).child(left).child(right))
        .child(cat)
        .into_any_element()
}

pub fn card_system(lab: &mut Lab, _: &mut Window, _: &mut gpui::Context<Lab>) -> AnyElement {
    let intro = "Plug-in cards today: a picture (one of twelve kinds) and up to eight knobs, Configure picks them, a kit has its pad grid, everything else is in Plug-in Window. \
        The host gives each parameter an id, name, unit, value words, steps and default, no groups; a #633 device adds its own [groups] and labels. \
        Below: the parts every card shares, then six ways to lay a card out (CA–CF), how 3, 12 and 200 parameters look in the recommended one, and five ways for Ask Agent to build a look (AA–AE). Recs: CD, CE, CF; AA, AD.";
    say(lab, format!("Plug-in card system · {intro}"));

    // CA–CF
    let ca = cards(six([(EQ_CA, 4., "214 params"), (COMP_CA, 3., "3 params"), (REV_CA, 4., "21 params"), (SYN_CA, 4., "1,204 params"), (KIT_CA, 7.5, "16 pads"), (DEV_CA, 3., "5 params")]));
    let cb = cards(six([(EQ_CB, 4., "25 pages"), (COMP_CB, 4., "1 page"), (REV_CB, 4., "3 pages"), (SYN_CB, 4., "151 pages"), (KIT_CB, 4., "2 pages"), (DEV_CB, 4., "1 page")]));
    let cc = cards(six([(EQ_CC, 5., "214 params"), (COMP_CC, 3., "3 params"), (REV_CC, 4., "+13 in Configure"), (SYN_CC, 4., "+1,194 in Configure"), (KIT_CC, 5.25, "16 pads"), (DEV_CC, 3., "5 params")]));
    let mut cd = cards(six([(EQ_CD, 4., "Look: Mine"), (COMP_CD, 3., "Look: Mine"), (REV_CD, 3., "Look: Project"), (SYN_CD, 4., "Look: Claude"), (KIT_CD, 4., "Look: Kit"), (DEV_CD, 3., "Look: Device")]));
    cd.push(framed("~/Music/Togeda/Looks/Compressor.toml", text_box(&[
        "# The Compressor card above, as its look file",
        "plugin = \"AU:Compressor\"",
        "size = [3, 3]          # units across, down",
        "[[slot]]",
        "at = [0, 0, 2, 2]      # x, y, w, h in units",
        "control = \"knob\"",
        "param = \"peak_reduction\"",
        "[[slot]]",
        "at = [2, 0, 1, 2]",
        "control = \"meter\"",
        "param = \"gain_reduction\"",
        "squash = true",
        "[[slot]]",
        "at = [0, 2]",
        "control = \"knob\"",
        "param = \"gain\"",
        "[[slot]]",
        "at = [1, 2.25, 2, 0.5]",
        "control = \"two-step\"",
        "param = \"comp_limit\"",
    ], U * 4.5)));
    let ce = cards(six([(EQ_CE, 4., "Look: Auto"), (COMP_CE, 2., "Look: Auto"), (REV_CE, 3., "Look: Auto"), (SYN_CE, 4., "Look: Auto"), (KIT_CE, 4., "Look: Kit"), (DEV_CE, 3., "Look: Auto")]));
    let mut cf_list = six([(EQ_CE, 4., "Look: Auto"), (COMP_CD, 3., "Look: Mine"), (REV_CF, 3., "Look: Project"), (SYN_CF, 4., "Look: Auto · 4 pinned"), (KIT_CE, 4., "Look: Kit"), (DEV_CE, 3., "Look: Auto")]);
    cf_list[3].2.search = true;
    let cf = cards(cf_list);

    let systems = div().flex().flex_col()
        .child(opt(lab, "CA", "Today's card, cleaned up", "The card as it is, put on the unit grid: knob cells 1 × 1, the picture a 4 × 1 display, a two-step parameter a ½-tall box, at most 8 knobs (the first 8 or Configure's), the kit's pad grid and picked-pad column as now. No groups, pages or search: a 3-param compressor gets a 3-unit card with empty room, a 1,204-param synth shows 8 knobs and the rest only in Plug-in Window, a #633 device its first 8 in file order. Smallest change; leaves big plug-ins and devices where they are.", ca))
        .child(opt(lab, "CB", "Pages of 8, like Bitwig's Remote Controls", "Every card is 4 × 2 knobs under a page line ‹ Filter ▾ › 4 of 151: pages come from the plug-in's groups (a device's [groups]), else 8 at a time in its order, and the page menu lists them all. One width everywhere, each slot always in the same place, and a controller's 8 knobs map one to one. Costs: everything is a knob (no curve, meter or pads), a 3-param compressor is as wide as a synth with five empty slots, and a kit loses its pad grid.", cb))
        .child(opt(lab, "CC", "Live's device view: columns and a display", "Parameters stand in columns of up to 3 under a group's name, a display (curve, envelope, meter) takes a 2–3-unit block, and the card grows a column at a time. Reads like Live's own devices, the kit as the drum rack's pads plus the picked pad's column. The columns still have to come from somewhere (CE's grouping or a look), and past 5 columns the rest is “+N in Configure”: no answer for 1,204.", cc))
        .child(opt(lab, "CD", "A look file per plug-in (rec)", "~/Music/Togeda/Looks/<plug-in>.toml places kit controls on the grid: at = [x, y, w, h] in units, control = knob | large-knob | toggle | two-step | menu | field | meter | xy | display | pads | heading | page | search, param = the host's id (name as a second match). Nothing else can be drawn, so every look stays in the system. A person, Ask Agent or Togeda writes it; a device's look sits inside its .togeda-device file as [look] and travels with it. Parameters not placed stay one click away in All Parameters.", cd))
        .child(opt(lab, "CE", "Adaptive layout from the parameter data (rec)", "Built from what the host gives (id, name, unit, steps, default): a shared name prefix (“Band 2 …”, “Env …”) makes a group with a heading; Hz, dB and Q in numbered bands make an EQ display whose dots pick the band; 2 steps a toggle, 3 a two-step, 4–16 a menu, the rest knobs; a device's own [groups] are used as written. Cards fill 3 units down and grow 1–4 across; more groups go behind a page line, and Search finds any parameter. Works for any plug-in with no file, but only as well as its names.", ce))
        .child(opt(lab, "CF", "Layers: Auto, then a look, then pins (rec)", "CE draws every card nobody styled; a look file (CD) replaces it when one exists (the project's first, then the person's); up to a card-width of pinned macros (blue dot) stay in the top row whatever the look, and the title bar's search finds any of 1,204 parameters and pins it. The foot says where the look comes from: Auto, Mine, Project, Claude, Device, Kit. One system for 3 parameters and 1,204; Ask Agent writes the middle layer.", cf));

    // Counts
    let counts = div().flex().flex_col().child(opt(lab, "CF-n", "3, 12 and 200 parameters in CF", "3: one row, no headings, no pages, no search; the card is 2 units. 12: two groups with headings fill a 4-unit card, toggles and menus half-tall at the foot. 200 and more: pins on top, a page line over the groups, search under them; typing shows the matches as knobs in place of the page until it is cleared, and a match dragged onto the pins stays.", cards(vec![
        ("3 params · Gate", spec("Gate", Some("Tight"), 2., N3, Foot::Count("Look: Auto")), Ex::default()),
        ("12 params · Chorus", spec("Chorus", Some("Wide"), 4., N12, Foot::Count("Look: Auto")), Ex::default()),
        ("1,204 params · Synth", spec("Synth", Some("Warm Pad"), 4., SYN_CF, Foot::Count("Look: Auto · 4 pinned")), Ex { search: true, ..Ex::default() }),
        ("1,204 params · searching “cut”", spec("Synth", Some("Warm Pad"), 4., N200S, Foot::Count("5 matches")), Ex { search: true, ..Ex::default() }),
    ])));

    // AA–AE
    let comp = |slots, ft| spec("Compressor", Some("Slow Glue"), 3., slots, ft);
    let syn = |slots, ft| spec("Synth", Some("Warm Pad"), 4., slots, ft);
    let aa = cards(vec![
        ("1 · ··· › Ask Agent for a Look…", comp(COMP_CA, Foot::Count("3 params")), Ex { prompt: Some("Big Peak Reduction knob with the gain reduction meter beside it, Gain and Comp/Limit small under it"), ..Ex::default() }),
        ("2 · Claude's look plays at once", comp(COMP_CD, Foot::Keep("Claude's look")), Ex::default()),
        ("3 · Kept: saved as Mine (··· › Use in Project shares it)", comp(COMP_CD, Foot::Count("Look: Mine")), Ex::default()),
    ]);
    let ab = cards(vec![
        ("1 · ✦ in the title bar", syn(SYN_CA, Foot::Count("1,204 params")), Ex { spark: Some(true), float_prompt: Some("An XY for Timbre and Motion, filter and envelope beside it, part and Volume under it"), ..Ex::default() }),
        ("2 · Before", syn(SYN_CA, Foot::Count("1,204 params")), Ex { spark: Some(false), ..Ex::default() }),
        ("2 · Claude (picked)", syn(SYN_CD, Foot::Keep("Claude's look")), Ex { spark: Some(false), picked: true, ..Ex::default() }),
    ]);
    let mut ac = vec![framed("1 · Right-click the card", div().flex().gap(theme::sp(2.)).items_start()
        .child(card(&spec("EQ", Some("Vocal Air"), 4., EQ_CA, Foot::Count("214 params")), Ex::default()))
        .child(menu(&[("Add Comment…", false, false), ("Ask Agent…", true, false), ("", false, false), ("Fold", false, false), ("Configure…", false, false), ("Save Preset…", false, false)], U * 3.))
        .into_any_element())];
    ac.push(framed("2 · The Chat, narrowed to EQ", chat()));
    ac.extend(cards(vec![("3 · The card shows After while picked", spec("EQ", Some("Vocal Air"), 4., EQ_CD, Foot::Count("Look: Project (Claude)")), Ex::default())]));
    let rev = |slots, ft| spec("Reverb", Some("Big Hall"), 3., slots, ft);
    let mut ad = cards(vec![("1 · Edit Look: grid, handles, a prompt line", rev(REV_EDIT, Foot::Edit), Ex { grid: true, pick: Some(2), ask_line: true, ..Ex::default() })]);
    ad.push(framed("2 · The tray: what's not on the card, what a slot can be", tray()));
    ad.extend(cards(vec![("3 · A parameter gone: its slot waits", comp(COMP_GONE, Foot::Edit), Ex { grid: true, ask_line: true, ..Ex::default() })]));
    let mut ae = cards(vec![("1 · A Look line under the sound line", syn(SYN_CE, Foot::Count("Look: Auto")), Ex { look: Some("Auto"), ..Ex::default() })]);
    ae.push(framed("2 · Its list", menu(&[("Auto", false, false), ("In This Project", false, true), ("Mix Look (Anna)", false, false), ("Mine", false, true), ("XY Pad", true, false), ("Filter Only", false, false),
        ("Shared With Me", false, true), ("Big Knobs (Sam)", false, false), ("", false, false), ("Ask for a Look…", false, false), ("Save Look…", false, false)], U * 3.5)));
    ae.extend(cards(vec![("3 · Surfed to XY Pad: Back or Keep", syn(SYN_CD, Foot::Keep("Mine: XY Pad")), Ex { look: Some("Mine: XY Pad"), ..Ex::default() })]));

    let ask = div().flex().flex_col()
        .child(opt(lab, "AA", "From the ··· menu, in the card (rec)", "··· › Ask Agent for a Look… turns the card's body into a prompt; Ask sends the words and the plug-in's data (ids, names, ranges, units, steps, groups; a device's file) to Claude, which writes a look file (CD) using only the kit's controls and the tokens, checked like a device file. The card plays it at once with Back and Keep at the foot, like sound surfing. Keep saves it as Mine for this plug-in in ~/Music/Togeda/Looks; Use in Project copies it into the slot for everyone. Ask again on a kept look to change it.", aa))
        .child(opt(lab, "AB", "A ✦ in the title bar, before and after", "A ✦ beside ··· on every card opens a prompt floating under the title bar; Claude's look opens as a second card beside the old one, and the person picks one and keeps it. Easy to find, but one more button on every title bar (H6 took buttons away), and the pair doubles the card's width in the Detail View.", ab))
        .child(opt(lab, "AC", "Right-click › Ask Agent…, in the Chat", "The Ask Agent… every right-click menu has opens the Chat narrowed to the plug-in (“Ask Claude about EQ”); the look comes back as an agent edit card (Before, After, Revert, Keep) and the card shows After while it is picked. The same path as every other ask, the thread keeps each version; it saves into the project, as agent edits do, so a personal look needs a second step.", ac))
        .child(opt(lab, "AD", "Edit Look: drag slots, ask in a line (rec)", "Edit Look (in ···, or after Ask) shows the unit grid; a slot drags to move, its corner to resize; a parameter drops in from the tray, and the tray's chips change what control a slot is (only what fits its steps). The prompt line asks Claude for a change to the same file (“make Decay big”). Revert or Done; one Undo step. A parameter that disappeared keeps its slot dashed with its name until a person or Claude fills it. Hand and agent edit one look.", ad))
        .child(opt(lab, "AE", "Looks as a preset-like line", "A Look line under the sound line surfs looks as the sound line surfs presets: Auto, In This Project, Mine, Shared With Me, then Ask for a Look… and Save Look…. Each step shows only for this person until Keep. Looks become things to collect and share, but a second line on every card costs 20 pt of its height.", ae));

    // Fallback
    let fallback = div().flex().flex_col().child(opt(lab, "Fallback", "When a parameter disappears (every option)", "A look finds its parameters by id, then by name. A slot whose parameter is gone (a plug-in update, a device's next version) is drawn dashed with its name and nothing is taken out of the file; the next time the card is drawn, Auto puts the first parameter no slot holds there and the foot says so; Ask Agent or Edit Look can redo it, and Keep writes the change.", cards(vec![
        ("Version 3 dropped Wobble", spec("Ducking Delay", Some("Version 3"), 3., DEV_GONE, Foot::Count("Look: Device · 1 gone")), Ex::default()),
        ("Auto fills the slot with Shimmer", spec("Ducking Delay", Some("Version 3"), 3., DEV_FILLED, Foot::Count("Look: Device · 1 Auto")), Ex::default()),
    ])));

    let what_633 = "What #633 gives: a .togeda-device file (TOML) with name, kind, version, by, about, [params] (id, label, unit, range, default, lin/log curve, step, choices; at most 32) and [groups] (name = [param ids]); crates/device checks and compiles it, the slot's settings hold the program, My Devices lists the files. No look yet: its card is today's first 8 knobs. A [look] table in the same file (CD's slots) is the natural home for a device's look.";
    say(lab, format!("Plug-in card system · {what_633}"));

    div().flex().flex_col()
        .child(div().max_w(px(U * 20.)).pb(theme::sp(4.)).text_size(px(theme::T_SM)).text_color(fg2()).child(intro))
        .child(section("The parts every card shares", anatomy(lab)))
        .child(section("CA–CF · six systems, each drawn for the same six plug-ins", systems))
        .child(section("Parameter counts", counts))
        .child(section("AA–AE · Ask Agent on the card", ask))
        .child(section("Fallback", fallback))
        .child(div().max_w(px(U * 20.)).text_size(px(theme::T_XS)).text_color(fg3()).child(what_633))
        .into_any_element()
}
