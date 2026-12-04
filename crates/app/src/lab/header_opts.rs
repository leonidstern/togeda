//! Track header options (Leo 2026-12-02, "too much black lines in track header can u propose redesign, use debossed
//! dividers where it make sense and lines too if it neccessary"). Each row is the same three headers (Drums with two
//! plug-ins, Bass on a MIDI track with none, Keys with one) drawn at real size in the sizes and colors of
//! app/draw_header.rs, the lanes' first stretch beside them, and the Drums header twice as big so the hairlines show.
//! A debossed line is draw.rs's: a dark device pixel (black at half) then a light one (white at 6 %), in a 1 pt slot.
//! H1 is today's. Options only: the app's drawing is unchanged.
use super::{Lab, say, section};
use crate::kit::theme;
use editor_core::header as hd;
use editor_core::inserts as ins;
use gpui::{AnyElement, App, BorderStyle, Bounds, ContentMask, Corners, Edges, FontWeight, Hsla, IntoElement, ParentElement, Pixels, Styled, TextAlign, TextRun, Window, canvas, div, fill, point, px, quad, size, transparent_black};

#[derive(Clone, Copy, PartialEq)]
enum O { H1, H2, H3, H4, H5, H6 }

/// A track as a header shows it: name, color slot, MIDI, its plug-ins, its number.
struct Tr { name: &'static str, k: usize, midi: bool, ins: &'static [&'static str], num: &'static str }
const TRACKS: [Tr; 3] = [
    Tr { name: "Drums", k: 0, midi: false, ins: &["Pro-Q 4", "Decapitator"], num: "1" },
    Tr { name: "Bass", k: 1, midi: true, ins: &[], num: "2" },
    Tr { name: "Keys", k: 2, midi: false, ins: &["ValhallaRoom"], num: "3" },
];

const HW: f32 = theme::W_HEADER;
const STUB: f32 = theme::W_HEADER * 0.625; // ds-ok: 160 pt of lanes beside the headers
const GAP: f32 = theme::H_CTL_SM; // ds-ok: between the headers and the magnified copy
const MAG: f32 = 2.0; // ds-ok: the magnified copy's zoom
const MAG_W: f32 = HW + 30.0; // ds-ok: the header and 30 pt of its lane
const MAG_H: f32 = 100.0; // ds-ok: Drums, the line under it and Bass's top
const LABEL_W: f32 = theme::H_TRACK * 2.75; // ds-ok: the label column, 176 pt
const ROW3: f32 = theme::H_CTL_XS; // H3's text lines, 18 pt apart
const SQ: f32 = theme::H_CTL_XS; // H5's square buttons
const H5_INS_X: f32 = 120.0; // ds-ok: H5's plug-in column
const H5_DIV_X: f32 = 113.0; // ds-ok: H5's divider, between its two columns
const H3_DIV_X: f32 = hd::BODY_R + 1.0; // ds-ok: H3's divider, in the 4 pt between the plug-ins and the number

fn track(k: usize) -> u32 { theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize] }

/// Paints at scale `k` from (`ox`, `oy`), `hair` a device pixel in points.
struct P { ox: f32, oy: f32, k: f32, hair: f32 }

impl P {
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(self.ox + x * self.k), px(self.oy + y * self.k)), size(px((w * self.k).max(0.0)), px((h * self.k).max(0.0))))
    }
    fn block(&self, w: &mut Window, x: f32, y: f32, bw: f32, bh: f32, c: Hsla) { w.paint_quad(fill(self.r(x, y, bw, bh), c)); }
    /// A box with R1 corners (draw_header.rs `boxed`).
    fn boxed(&self, w: &mut Window, x: f32, y: f32, bw: f32, bh: f32, c: Hsla) {
        w.paint_quad(quad(self.r(x, y, bw, bh), Corners::all(px(theme::R1 * self.k)), c, Edges::default(), transparent_black(), BorderStyle::default())); // ds-ok: R1, scaled with the magnifier
    }
    /// A 1 pt frame inside the box (draw_header.rs `framed`).
    fn framed(&self, w: &mut Window, x: f32, y: f32, bw: f32, bh: f32, c: Hsla) {
        w.paint_quad(quad(self.r(x, y, bw, bh), Corners::all(px(theme::R1 * self.k)), transparent_black(), Edges::all(px(theme::LINE_W * self.k)), c, BorderStyle::default())); // ds-ok: R1, scaled with the magnifier
    }
    fn dot(&self, w: &mut Window, x: f32, y: f32, d: f32, c: Hsla) {
        w.paint_quad(quad(self.r(x, y, d, d), Corners::all(theme::round(d * self.k)), c, Edges::default(), transparent_black(), BorderStyle::default()));
    }
    fn shape(w: &mut Window, s: &str, sz: f32, medium: bool, tnum: bool, c: Hsla) -> gpui::ShapedLine {
        let mut font = theme::ui_font();
        if !tnum { font.features = Default::default(); } // the proportional digits it compares with
        if medium { font.weight = FontWeight::MEDIUM; }
        let run = TextRun { len: s.len(), font, color: c, background_color: None, underline: None, strikethrough: None };
        w.text_system().shape_line(s.to_string().into(), px(sz), &[run], None)
    }
    /// Words with their top-left at (x, y) on a line `sz` + 4 tall (draw.rs `text`).
    #[allow(clippy::too_many_arguments)]
    fn text(&self, w: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, sz: f32, c: Hsla, medium: bool) {
        let line = Self::shape(w, s, sz * self.k, medium, false, c);
        line.paint(point(px(self.ox + x * self.k), px(self.oy + y * self.k)), px((sz + 4.0) * self.k), TextAlign::Left, None, w, cx).ok(); // ds-ok: draw.rs's line height
    }
    fn width(w: &mut Window, s: &str, sz: f32, medium: bool) -> f32 { f32::from(Self::shape(w, s, sz, medium, false, theme::c(theme::FG)).width) }
    /// Words centered in a box, Medium or tabular digits.
    #[allow(clippy::too_many_arguments)]
    fn centered(&self, w: &mut Window, cx: &mut App, s: &str, b: (f32, f32, f32, f32), sz: f32, c: Hsla, medium: bool, tnum: bool) {
        let tw = f32::from(Self::shape(w, s, sz, medium, tnum, c).width);
        let line = Self::shape(w, s, sz * self.k, medium, tnum, c);
        let (x, y) = (b.0 + (b.2 - tw) / 2.0, b.1 + (b.3 - sz - 4.0) / 2.0); // ds-ok: draw.rs's line height
        line.paint(point(px(self.ox + x * self.k), px(self.oy + y * self.k)), px((sz + 4.0) * self.k), TextAlign::Left, None, w, cx).ok(); // ds-ok: draw.rs's line height
    }
    /// A debossed line across in the 1 pt slot at `y` (draw.rs `hgroove`).
    fn hgroove(&self, w: &mut Window, x: f32, y: f32, len: f32) {
        self.block(w, x, y + 1.0 - 2.0 * self.hair, len, self.hair, theme::ca(theme::EDGE, 0.5)); // ds-ok: draw.rs's debossed line
        self.block(w, x, y + 1.0 - self.hair, len, self.hair, theme::ca(theme::WHITE, 0.06)); // ds-ok: draw.rs's debossed line
    }
    /// A debossed line down in the 1 pt slot at `x`, the light pixel on its right (draw.rs `vgroove`).
    fn vgroove(&self, w: &mut Window, x: f32, y: f32, len: f32) {
        self.block(w, x + 1.0 - 2.0 * self.hair, y, self.hair, len, theme::ca(theme::EDGE, 0.5)); // ds-ok: draw.rs's debossed line
        self.block(w, x + 1.0 - self.hair, y, self.hair, len, theme::ca(theme::WHITE, 0.06)); // ds-ok: draw.rs's debossed line
    }
}

/// How tall a header is in each option.
fn height(o: O, t: &Tr) -> f32 {
    let n = t.ins.len() + 1; // the plug-ins and the "+" line
    match o {
        O::H1 | O::H2 | O::H6 => ins::height(theme::H_TRACK, n, false),
        O::H3 => (ins::Y0 + n as f32 * ROW3 + 4.0).max(theme::H_TRACK), // ds-ok: 4 pt under the last line
        O::H4 | O::H5 => theme::H_TRACK,
    }
}

/// The chat button: the bubble outline on a fill-3 box (draw_header.rs `chat_button`, no messages).
fn chat(p: &P, w: &mut Window, r: (f32, f32, f32, f32)) {
    p.boxed(w, r.0, r.1, r.2, r.3, theme::c(theme::FILL_3_SOLID));
    let ink = theme::c(theme::FG_2);
    let (gx, gy) = (r.0 + (r.2 - 10.0) / 2.0, r.1 + (r.3 - 9.0) / 2.0); // ds-ok: the 10 x 9 bubble, centered
    w.paint_quad(quad(p.r(gx, gy, 10.0, 7.0), Corners::all(px(theme::R2 * p.k)), transparent_black(), Edges::all(px(theme::LINE_W * p.k)), ink, BorderStyle::default())); // ds-ok: draw_header.rs's bubble, R2 scaled
    let at = |x: f32, y: f32| point(px(p.ox + x * p.k), px(p.oy + y * p.k));
    let mut tail = gpui::PathBuilder::fill();
    tail.move_to(at(gx + 2.0, gy + 6.5)); // ds-ok: draw_header.rs's tail
    tail.line_to(at(gx + 5.0, gy + 6.5)); // ds-ok: draw_header.rs's tail
    tail.line_to(at(gx + 2.0, gy + 9.0)); // ds-ok: draw_header.rs's tail
    tail.close();
    if let Ok(path) = tail.build() { w.paint_path(path, ink); }
}
/// Record Enable: a red dot on a fill-3 box.
fn arm(p: &P, w: &mut Window, r: (f32, f32, f32, f32)) {
    p.boxed(w, r.0, r.1, r.2, r.3, theme::c(theme::FILL_3_SOLID));
    let d = 8.0; // ds-ok: draw_header.rs's dot
    p.dot(w, r.0 + (r.2 - d) / 2.0, r.1 + (r.3 - d) / 2.0, d, theme::c(theme::DANGER));
}
/// The number (yellow while the track plays) and S.
fn number_solo(p: &P, w: &mut Window, cx: &mut App, num: &str, m: (f32, f32, f32, f32), s: (f32, f32, f32, f32)) {
    p.boxed(w, m.0, m.1, m.2, m.3, theme::c(theme::WARNING));
    p.centered(w, cx, num, m, theme::T_XS, theme::c(theme::PAGE), true, false);
    p.boxed(w, s.0, s.1, s.2, s.3, theme::c(theme::FILL_3_SOLID));
    p.centered(w, cx, "S", s, theme::T_XS, theme::c(theme::FG), true, false);
}
#[derive(Clone, Copy)]
enum Val { Dark, Fill3, Sunk }
/// The "0.0" or "C" box: today dark with a faint frame, else fill-3 or a soft well, no frame.
fn value(p: &P, w: &mut Window, cx: &mut App, r: (f32, f32, f32, f32), s: &str, v: Val) {
    match v {
        Val::Dark => { p.boxed(w, r.0, r.1, r.2, r.3, theme::c(theme::PAGE)); p.framed(w, r.0, r.1, r.2, r.3, theme::c(theme::FILL_2)); }
        Val::Fill3 => p.boxed(w, r.0, r.1, r.2, r.3, theme::c(theme::FILL_3_SOLID)),
        Val::Sunk => p.boxed(w, r.0, r.1, r.2, r.3, theme::c(theme::SUNK)),
    }
    p.centered(w, cx, s, r, theme::T_XS, theme::c(theme::FG), false, true);
}
/// A plug-in's on square (accent) and name on its line (inserts.rs SQUARE_X, NAME_X).
fn insert_words(p: &P, w: &mut Window, cx: &mut App, name: &str, x: f32, y: f32, h: f32) {
    p.boxed(w, x + ins::SQUARE_X, y + (h - ins::SQUARE) / 2.0, ins::SQUARE, ins::SQUARE, theme::c(theme::ACCENT));
    p.text(w, cx, name, x + ins::NAME_X, y + (h - theme::T_XS - 4.0) / 2.0, theme::T_XS, theme::c(theme::FG), false); // ds-ok: draw.rs's line height
}
/// The "+" line's words: "+" after plug-ins, "+ Add Plug-in" on a track with none (inserts.rs `fit`).
fn plus_words(t: &Tr) -> &'static str { if t.ins.is_empty() { "+ Add Plug-in" } else { "+" } }

fn head(p: &P, w: &mut Window, cx: &mut App, o: O, t: &Tr, y: f32, h: f32) {
    p.block(w, 0.0, y, HW, h, theme::c(theme::FILL_2_SOLID));
    let (sx, sy, sw) = hd::STRIP;
    p.boxed(w, sx, y + sy, sw, h - 2.0 * sy, theme::c(track(t.k)));
    // The name, 12 px Medium, and the MIDI chip after it.
    let nx = hd::BODY_X;
    p.text(w, cx, t.name, nx, y + hd::NAME_DY.0 + 1.0, theme::T_XS, theme::c(theme::FG), true); // ds-ok: draw_header.rs's name
    if t.midi {
        let cx0 = nx + P::width(w, t.name, theme::T_XS, true) + 4.0; // ds-ok: header.rs chips_by's gap
        let cw = P::width(w, "MIDI", theme::T_MICRO, false).ceil() + 12.0; // ds-ok: header.rs chip_w's padding
        let cy = y + hd::NAME_DY.0 + hd::CHIP_DY;
        p.boxed(w, cx0, cy, cw, hd::CHIP_H, theme::c(theme::FILL_3));
        p.text(w, cx, "MIDI", cx0 + 6.0, cy + (hd::CHIP_H - theme::T_MICRO - 4.0) / 2.0, theme::T_MICRO, theme::c(theme::FG), false); // ds-ok: the chip's padding
    }
    let at = |r: (f32, f32, f32, f32)| (r.0, y + r.1, r.2, r.3);
    let vol = "0.0";
    let pan = "C";
    if o == O::H5 {
        // Logic: the number, S, Record and Chat as squares in one row under the name, 0.0 and C under them.
        let sq = |i: f32| (nx + i * (SQ + 2.0), y + ins::Y0, SQ, SQ); // ds-ok: 2 pt apart
        number_solo(p, w, cx, t.num, sq(0.0), sq(1.0));
        arm(p, w, sq(2.0));
        chat(p, w, sq(3.0));
        let fw = (SQ * 4.0 + 6.0 - 2.0) / 2.0; // ds-ok: the two fields as wide as the squares' row, 2 pt apart
        let fy = y + ins::Y0 + SQ + 2.0; // ds-ok: 2 pt under the squares
        value(p, w, cx, (nx, fy, fw, SQ), vol, Val::Fill3);
        value(p, w, cx, (nx + fw + 2.0, fy, fw, SQ), pan, Val::Fill3); // ds-ok: 2 pt apart
        // The plug-ins in their own column, light slots with no outline.
        let iw = hd::METER.0 - 6.0 - H5_INS_X; // ds-ok: 6 pt before the meter
        for (i, name) in t.ins.iter().enumerate() {
            let ry = y + hd::NAME_DY.0 + i as f32 * ins::STEP;
            p.boxed(w, H5_INS_X, ry, iw, ins::H, theme::c(theme::FILL_2));
            insert_words(p, w, cx, name, H5_INS_X, ry, ins::H);
        }
        let ry = y + hd::NAME_DY.0 + t.ins.len() as f32 * ins::STEP;
        p.text(w, cx, plus_words(t), H5_INS_X + 6.0, ry + (ins::H - theme::T_XS - 4.0) / 2.0, theme::T_XS, theme::c(theme::FG_3), false); // ds-ok: the "+" line's inset
        p.vgroove(w, H5_DIV_X, y + hd::STRIP.1, h - 2.0 * hd::STRIP.1);
    } else {
        chat(p, w, at(hd::CHAT));
        arm(p, w, at(hd::ARM));
        number_solo(p, w, cx, t.num, at(hd::MUTE), at(hd::SOLO));
        let v = match o { O::H1 => Val::Dark, O::H6 => Val::Sunk, _ => Val::Fill3 };
        value(p, w, cx, at(hd::VOL), vol, v);
        value(p, w, cx, at(hd::PAN), pan, v);
        let n = t.ins.len();
        let row = |i: usize| (ins::X, y + ins::Y0 + i as f32 * ins::STEP, ins::W, ins::H);
        match o {
            O::H1 | O::H2 | O::H6 => {
                for (i, name) in t.ins.iter().enumerate() {
                    let r = row(i);
                    match o {
                        O::H1 => p.boxed(w, r.0, r.1, r.2, r.3, theme::c(theme::PAGE)),
                        O::H6 => p.boxed(w, r.0, r.1, r.2, r.3, theme::c(theme::FILL_2)),
                        _ => p.hgroove(w, r.0, r.1 + r.3, r.2), // H2: a debossed divider in the 2 pt under each plug-in
                    }
                    insert_words(p, w, cx, name, r.0, r.1, r.3);
                }
                let r = row(n);
                if o == O::H1 { p.framed(w, r.0, r.1, r.2, r.3, theme::c(theme::PAGE)); }
                p.text(w, cx, plus_words(t), r.0 + 6.0, r.1 + (r.3 - theme::T_XS - 4.0) / 2.0, theme::T_XS, theme::c(theme::FG_3), false); // ds-ok: the "+" line's inset
            }
            O::H3 => {
                // Text lines with a small dot, no boxes; one divider down between them and the controls.
                let d = 6.0; // ds-ok: the dot
                for (i, name) in t.ins.iter().enumerate() {
                    let ly = y + ins::Y0 + i as f32 * ROW3;
                    p.dot(w, ins::X + 2.0, ly + (ROW3 - d) / 2.0, d, theme::c(theme::ACCENT)); // ds-ok: 2 pt in
                    p.text(w, cx, name, ins::X + 14.0, ly + (ROW3 - theme::T_XS - 4.0) / 2.0, theme::T_XS, theme::c(theme::FG), false); // ds-ok: after the dot
                }
                let ly = y + ins::Y0 + n as f32 * ROW3;
                p.text(w, cx, "+ Add Plug-in", ins::X, ly + (ROW3 - theme::T_XS - 4.0) / 2.0, theme::T_XS, theme::c(theme::FG_3), false); // ds-ok: draw.rs's line height
                p.vgroove(w, H3_DIV_X, y + hd::STRIP.1, h - 2.0 * hd::STRIP.1);
            }
            O::H4 => {
                // Live: the plug-ins folded to a count on one button, a click opens them.
                let r = row(0);
                p.boxed(w, r.0, r.1, r.2, r.3, theme::c(theme::FILL_3_SOLID));
                let words = match n { 0 => "+ Add Plug-in".to_string(), 1 => "1 plug-in".to_string(), _ => format!("{n} plug-ins") };
                let ty = r.1 + (r.3 - theme::T_XS - 4.0) / 2.0; // ds-ok: draw.rs's line height
                p.text(w, cx, &words, r.0 + 6.0, ty, theme::T_XS, theme::c(if n == 0 { theme::FG_2 } else { theme::FG }), false); // ds-ok: the button's inset
                if n > 0 { p.text(w, cx, "›", r.0 + r.2 - 12.0, ty, theme::T_XS, theme::c(theme::FG_2), false); } // ds-ok: the arrow at its end
            }
            O::H5 => {}
        }
    }
    let (mx, my, mw) = hd::METER;
    crate::kit::meter::paint(w, p.r(mx, y + my, mw, h - 2.0 * my), (0.0, 0.0));
    // The line under the track (debossed since D1) and the edge on the right: solid black today, debossed in the rest.
    p.hgroove(w, 0.0, y + h - 1.0, HW);
    if o == O::H1 { p.block(w, HW - 1.0, y, 1.0, h, theme::c(theme::EDGE)); } else { p.vgroove(w, HW - 1.0, y, h); }
}

/// The three headers stacked as in the window, the lanes' first stretch beside them; returns the height.
fn stack(p: &P, w: &mut Window, cx: &mut App, o: O) -> f32 {
    let mut y = 0.0;
    for t in &TRACKS {
        let h = height(o, t);
        p.block(w, HW, y, STUB, h, theme::c(theme::PAGE));
        p.hgroove(w, HW, y + h - 1.0, STUB);
        head(p, w, cx, o, t, y, h);
        y += h;
    }
    if o == O::H4 && p.k == 1.0 {
        // What a click on Drums' "2 plug-ins" opens, beside it over the lanes (not in the magnified copy).
        let (x, py, pw) = (HW + 8.0, ins::Y0 - 4.0, STUB - 16.0); // ds-ok: 8 pt into the lanes, level with the button
        let rh = theme::H_CTL_SM;
        p.boxed(w, x, py, pw, rh * 3.0 + 8.0, theme::c(theme::FLOAT)); // ds-ok: three rows and 4 pt top and bottom
        for (i, name) in TRACKS[0].ins.iter().enumerate() { insert_words(p, w, cx, name, x + 4.0, py + 4.0 + i as f32 * rh, rh); } // ds-ok: 4 pt in
        p.text(w, cx, "+ Add Plug-in", x + 10.0, py + 4.0 + 2.0 * rh + (rh - theme::T_XS - 4.0) / 2.0, theme::T_XS, theme::c(theme::FG_2), false); // ds-ok: 4 pt in, the row's inset
    }
    y
}

fn stack_h(o: O) -> f32 { TRACKS.iter().map(|t| height(o, t)).sum() }

/// The headers at real size and, beside them, Drums magnified.
fn mock(o: O) -> impl IntoElement {
    let h = stack_h(o).max(MAG_H * MAG);
    let wd = HW + STUB + GAP + MAG_W * MAG;
    canvas(|_, _, _| (), move |b, _, window, cx| {
        let (bx, by) = (f32::from(b.origin.x), f32::from(b.origin.y));
        let hair = 1.0 / window.scale_factor();
        stack(&P { ox: bx, oy: by, k: 1.0, hair }, window, cx, o);
        let mx = bx + HW + STUB + GAP;
        let mask = Bounds::new(point(px(mx), px(by)), size(px(MAG_W * MAG), px(MAG_H * MAG)));
        window.with_content_mask(Some(ContentMask { bounds: mask }), |window| { stack(&P { ox: mx, oy: by, k: MAG, hair }, window, cx, o); });
    }).w(px(wd)).h(px(h)).flex_none()
}

fn opt(lab: &mut Lab, label: &str, o: O) -> AnyElement {
    say(lab, format!("Track header options · {label}"));
    div().flex().items_start().gap(theme::sp(4.)).py(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2))
        .child(div().w(px(LABEL_W)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(mock(o)).into_any_element()
}

pub fn header_options(lab: &mut Lab, _: &mut Window, _: &mut gpui::Context<Lab>) -> AnyElement {
    let cap = |s: &str, wd: f32| div().w(px(wd)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string());
    let head = div().flex().gap(theme::sp(4.)).pb(theme::sp(1.))
        .child(cap("", LABEL_W)).child(cap("Drums (2 plug-ins), Bass (MIDI), Keys, real size", HW + STUB + GAP)).child(cap("Drums × 2", MAG_W * MAG));
    let rows = div().flex().flex_col().child(head)
        .child(opt(lab, "H1 · today: plug-ins in dark boxes, \"+\" in a dark outline, 0.0 and C dark with a frame. Lines: debossed under each track, solid black down the right edge", O::H1))
        .child(opt(lab, "H2 · same layout, no black: plug-ins as rows with a debossed divider under each, \"+\" as words, 0.0 and C fill-3 boxes with no outline. Lines: debossed between plug-ins, under each track and down the right edge", O::H2))
        .child(opt(lab, "H3 · plug-ins as text lines with a small dot, no boxes, \"+ Add Plug-in\" as words; 0.0 and C fill-3. Lines: one debossed divider down between the plug-ins and the controls, debossed under each track and down the right edge", O::H3))
        .child(opt(lab, "H4 · Live-like compact: plug-ins folded to a count (\"2 plug-ins ›\", a click opens the list, drawn beside Drums), every track 64 pt; 0.0 and C fill-3. Lines: none inside the header, debossed under each track and down the right edge", O::H4))
        .child(opt(lab, "H5 · Logic-like: the number, S, Record and Chat as square buttons in one row, 0.0 and C under them, plug-ins in their own column on light slots; every track 64 pt. Lines: one debossed divider between the columns, debossed under each track and down the right edge", O::H5))
        .child(opt(lab, "H6 · today's layout, lighter: plug-ins on light fill-1 rows (still slots to drag), \"+\" as words, 0.0 and C in soft sunk wells with no frame. Lines: none inside the header, debossed under each track and down the right edge (rec)", O::H6));
    div().flex().flex_col().child(section("Track header redesigns: the same three tracks in each, fewer black lines", rows)).into_any_element()
}
