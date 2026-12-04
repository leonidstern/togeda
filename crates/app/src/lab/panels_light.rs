//! Lighter panels (Leo 2026-12-02, after picking H6 for the track headers: "check other panels that can be changed like
//! this and show in section"). Each row is one panel's representative part drawn as its code draws it today ("now",
//! the same tokens and sizes) and with H6's recipe ("lighter"): no black frames or lines inside a panel, list rows on
//! light fill-1 rows with no border, value fields and small boxes on fill-3 with no frame, "+ Add …" as plain words, and
//! the dividers that must stay debossed (draw.rs `hgroove`/`vgroove`: black at half, then white at 6 %, a device pixel
//! each). A field being typed in keeps its 1 pt accent ring. Options only: the app's drawing is unchanged.
use super::{Lab, say, section};
use crate::kit::{knob, meter, theme, toggle};
use editor_core::mixer::values::db_to_pos;
use editor_core::session_view::layout as sl;
use gpui::{AnyElement, prelude::FluentBuilder, App, BorderStyle, Bounds, Corners, Edges, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Styled, TextAlign, TextRun, Window, canvas, div, fill, point, px, quad, size, transparent_black};

const LABEL_W: f32 = theme::H_TRACK * 2.75; // ds-ok: the label column, 176 pt, as the track header page's
const SIDE_BY_SIDE: f32 = 520.0; // ds-ok: the widest mock that fits twice beside the label in a 1480 pt window

/// Paints from (`ox`, `oy`) in points; `hair` is a device pixel in points.
struct P { ox: f32, oy: f32, hair: f32 }

impl P {
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(self.ox + x), px(self.oy + y)), size(px(w.max(0.0)), px(h.max(0.0)))) }
    fn block(&self, w: &mut Window, x: f32, y: f32, bw: f32, bh: f32, c: Hsla) { w.paint_quad(fill(self.r(x, y, bw, bh), c)); }
    /// A box with corner `k` (R1 or R2) and, when `ring` is some, a 1 pt frame inside it.
    #[allow(clippy::too_many_arguments)]
    fn boxed(&self, w: &mut Window, x: f32, y: f32, bw: f32, bh: f32, k: f32, bg: Hsla, ring: Option<Hsla>) {
        let e = if ring.is_some() { theme::LINE_W } else { 0.0 };
        w.paint_quad(quad(self.r(x, y, bw, bh), Corners::all(px(k)), bg, Edges::all(px(e)), ring.unwrap_or(transparent_black()), BorderStyle::Solid)); // ds-ok: k is R1 or R2 from the callers, 0 where the drawn part is square
    }
    /// A dashed 1 pt frame (the Add Plug-in card).
    fn dashed(&self, w: &mut Window, x: f32, y: f32, bw: f32, bh: f32, c: Hsla) {
        w.paint_quad(quad(self.r(x, y, bw, bh), Corners::all(px(theme::R2)), transparent_black(), Edges::all(px(theme::LINE_W)), c, BorderStyle::Dashed));
    }
    fn dot(&self, w: &mut Window, x: f32, y: f32, d: f32, c: Hsla) {
        w.paint_quad(quad(self.r(x, y, d, d), Corners::all(theme::round(d)), c, Edges::default(), transparent_black(), BorderStyle::Solid));
    }
    fn ring(&self, w: &mut Window, x: f32, y: f32, d: f32, c: Hsla) {
        w.paint_quad(quad(self.r(x, y, d, d), Corners::all(theme::round(d)), transparent_black(), Edges::all(px(theme::LINE_W)), c, BorderStyle::Solid));
    }
    fn shape(w: &mut Window, s: &str, sz: f32, medium: bool, c: Hsla) -> gpui::ShapedLine {
        let mut font = theme::ui_font();
        if medium { font.weight = FontWeight::MEDIUM; }
        let run = TextRun { len: s.len(), font, color: c, background_color: None, underline: None, strikethrough: None };
        w.text_system().shape_line(s.to_string().into(), px(sz), &[run], None)
    }
    fn width(w: &mut Window, s: &str, sz: f32, medium: bool) -> f32 { f32::from(Self::shape(w, s, sz, medium, theme::c(theme::FG)).width) }
    /// Words with their top-left at (x, y) on a line `sz` + 4 tall (draw.rs `text`).
    #[allow(clippy::too_many_arguments)]
    fn text(&self, w: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, sz: f32, c: Hsla, medium: bool) {
        let line = Self::shape(w, s, sz, medium, c);
        line.paint(point(px(self.ox + x), px(self.oy + y)), px(sz + 4.0), TextAlign::Left, None, w, cx).ok(); // ds-ok: draw.rs's line height
    }
    /// Words at `x`, centered down a box from `y`, `h` tall.
    #[allow(clippy::too_many_arguments)]
    fn mid(&self, w: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, h: f32, sz: f32, c: Hsla, medium: bool) {
        self.text(w, cx, s, x, y + (h - sz - 4.0) / 2.0, sz, c, medium); // ds-ok: draw.rs's line height
    }
    /// Words centered in a box.
    #[allow(clippy::too_many_arguments)]
    fn centered(&self, w: &mut Window, cx: &mut App, s: &str, b: (f32, f32, f32, f32), sz: f32, c: Hsla, medium: bool) {
        let tw = Self::width(w, s, sz, medium);
        self.mid(w, cx, s, b.0 + (b.2 - tw) / 2.0, b.1, b.3, sz, c, medium);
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
    /// A 1 pt line across: solid black today, debossed when lighter.
    fn hline(&self, w: &mut Window, light: bool, x: f32, y: f32, len: f32) {
        if light { self.hgroove(w, x, y, len) } else { self.block(w, x, y, len, theme::LINE_W, theme::c(theme::EDGE)) }
    }
    fn vline(&self, w: &mut Window, light: bool, x: f32, y: f32, len: f32) {
        if light { self.vgroove(w, x, y, len) } else { self.block(w, x, y, theme::LINE_W, len, theme::c(theme::EDGE)) }
    }
    /// A kit Push: fill-3, words with 8 pt each side (small: 22 pt tall). Returns its width.
    #[allow(clippy::too_many_arguments)]
    fn push(&self, w: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, sz: f32, bg: Hsla, ink: Hsla) -> f32 {
        let bw = Self::width(w, s, sz, false) + theme::sp(4.).to_f64() as f32;
        self.boxed(w, x, y, bw, theme::H_CTL_SM, theme::R2, bg, None);
        self.centered(w, cx, s, (x, y, bw, theme::H_CTL_SM), sz, ink, false);
        bw
    }
}

/// A kit TextField at rest: today the page's dark well with a fill-2 frame (field.rs), lighter fill-3 with none;
/// `typing` draws the accent ring it keeps in both. Words 13 pt, 8 pt in.
#[allow(clippy::too_many_arguments)]
fn field(p: &P, w: &mut Window, cx: &mut App, light: bool, typing: bool, b: (f32, f32, f32, f32), s: &str, ink: Hsla) {
    let ring = if typing { Some(theme::c(theme::ACCENT)) } else if light { None } else { Some(theme::c(theme::FILL_2)) };
    p.boxed(w, b.0, b.1, b.2, b.3, theme::R2, theme::c(if light { theme::FILL_3 } else { theme::PAGE }), ring);
    p.mid(w, cx, s, b.0 + theme::sp(2.).to_f64() as f32, b.1, b.3, theme::T_BASE, ink, false);
}
fn fg() -> Hsla { theme::c(theme::FG) }
fn fg2() -> Hsla { theme::c(theme::FG_2) }
fn fg3() -> Hsla { theme::c(theme::FG_3) }
fn track(k: usize) -> u32 { theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize] }

// ---- P-a: the Clip View's fields (panels/clip.rs, detail.rs) ----
const CV_W: f32 = 600.0; // ds-ok: the mock's width
const CV_H: f32 = 224.0; // ds-ok: the bar and five rows of the clip column
const CV_COL: f32 = 308.0; // ds-ok: clip.rs COL_W
const CV_LABEL: f32 = 64.0; // ds-ok: clip.rs LABEL_W
const CV_FIELD: f32 = 84.0; // ds-ok: clip.rs FIELD_W
const CV_NUM: f32 = 56.0; // ds-ok: clip.rs NUM_W
const CV_WAVE: f32 = 530.0; // ds-ok: where the waveform starts in the mock
fn clip_view(p: &P, w: &mut Window, cx: &mut App, light: bool) {
    p.block(w, 0.0, 0.0, CV_W, CV_H, theme::c(theme::PAGE));
    // The Clip/Track bar (detail.rs): fill-2, 40 pt, black above and under it today.
    let bar = theme::H_BAR;
    p.block(w, 0.0, 0.0, CV_W, bar, theme::c(theme::FILL_2));
    p.block(w, 0.0, 0.0, CV_W, theme::LINE_W, theme::c(theme::EDGE)); // the Detail View's top stays solid (D-picks)
    p.hline(w, light, 0.0, bar - 1.0, CV_W);
    let (sx, sy, sw, sh) = (12.0, (bar - 24.0) / 2.0, 96.0, 24.0); // ds-ok: detail.rs px 3, a 24 pt segment
    p.boxed(w, sx, sy, sw, sh, theme::R2, theme::c(theme::FILL_2), None);
    p.boxed(w, sx + 2.0, sy + 2.0, sw / 2.0 - 2.0, sh - 4.0, theme::R2, theme::c(theme::FILL_4), None); // ds-ok: the chosen segment, 2 pt in
    p.centered(w, cx, "Clip", (sx, sy, sw / 2.0, sh), theme::T_XS, fg(), true);
    p.centered(w, cx, "Track", (sx + sw / 2.0, sy, sw / 2.0, sh), theme::T_XS, fg2(), false);
    p.boxed(w, 120.0, (bar - 8.0) / 2.0, 8.0, 8.0, theme::R1, theme::c(track(1)), None); // ds-ok: the clip's color square, 12 pt after the segment
    field(p, w, cx, light, false, (140.0, (bar - theme::H_CTL) / 2.0, 140.0, theme::H_CTL), "Bass", fg()); // ds-ok: the name field
    p.mid(w, cx, "on Bass", 292.0, 0.0, bar, theme::T_XS, fg2(), false); // ds-ok: 12 pt after the name
    p.push(w, cx, "Mute", CV_W - 60.0, (bar - theme::H_CTL_SM) / 2.0, theme::T_BASE, theme::c(theme::FILL_3), fg()); // ds-ok: at the bar's right
    // The clip column: label, field, then Set, a unit or the gain steps (rows 28 pt, 6 apart, 10 in).
    let rows: [(&str, &str, f32); 5] = [("Start", "5.1.1", CV_FIELD), ("End", "29.1.1", CV_FIELD), ("Length", "24.0.0", CV_FIELD), ("Gain", "0.0", CV_NUM), ("Fade Out", "0", CV_NUM)];
    let pad = theme::sp(2.5).to_f64() as f32;
    let gap = theme::sp(1.5).to_f64() as f32;
    for (i, (l, v, fw)) in rows.iter().enumerate() {
        let y = bar + pad + i as f32 * (theme::H_CTL + gap);
        p.mid(w, cx, l, pad, y, theme::H_CTL, theme::T_BASE, fg2(), false);
        let fx = pad + CV_LABEL + gap;
        field(p, w, cx, light, i == 1, (fx, y, *fw, theme::H_CTL), v, fg());
        let after = fx + fw + gap;
        let py = y + (theme::H_CTL - theme::H_CTL_SM) / 2.0;
        match i {
            0 | 1 => { p.push(w, cx, "Set", after, py, theme::T_BASE, theme::c(theme::FILL_3), fg()); }
            2 => p.mid(w, cx, "bars", after, y, theme::H_CTL, theme::T_BASE, fg2(), false),
            3 => {
                p.mid(w, cx, "dB", after, y, theme::H_CTL, theme::T_BASE, fg2(), false);
                // Bitwig's −6 −1 +1 +6, joined 1 pt apart at the column's right.
                let mut x = CV_COL - pad;
                for s in ["+6", "+1", "−1", "−6"] {
                    let bw = P::width(w, s, theme::T_BASE, false) + theme::sp(4.).to_f64() as f32;
                    x -= bw;
                    p.push(w, cx, s, x, py, theme::T_BASE, theme::c(theme::FILL_3), fg());
                    x -= theme::LINE_W;
                }
            }
            _ => {
                p.mid(w, cx, "ms", after, y, theme::H_CTL, theme::T_BASE, fg2(), false);
                let sw = CV_NUM * 2.0; // clip.rs: the shape select is two number fields wide
                p.boxed(w, CV_COL - pad - sw, y, sw, theme::H_CTL, theme::R2, theme::c(theme::FILL_3), None);
                p.mid(w, cx, "Linear", CV_COL - pad - sw + 8.0, y, theme::H_CTL, theme::T_BASE, fg(), false); // ds-ok: select.rs pl 8
                p.mid(w, cx, "⌄", CV_COL - pad - 14.0, y - 3.0, theme::H_CTL, theme::T_BASE, fg2(), false); // ds-ok: the select's chevron
            }
        }
    }
    // The column's light divider (fill-2 already), then the warp column's first rows.
    p.block(w, CV_COL, bar + pad, theme::LINE_W, CV_H - bar - 2.0 * pad, theme::c(theme::FILL_2));
    let wx = CV_COL + theme::LINE_W + pad;
    let y0 = bar + pad;
    let ww = p.push(w, cx, "Warp", wx, y0 + (theme::H_CTL - theme::H_CTL_SM) / 2.0, theme::T_BASE, theme::c(theme::FILL_3), fg());
    p.boxed(w, wx + ww + gap, y0, CV_NUM * 2.0, theme::H_CTL, theme::R2, theme::c(theme::FILL_3), None);
    p.mid(w, cx, "Complex", wx + ww + gap + 8.0, y0, theme::H_CTL, theme::T_BASE, fg(), false); // ds-ok: select.rs pl 8
    let y1 = y0 + theme::H_CTL + gap;
    p.mid(w, cx, "Seg. BPM", wx, y1, theme::H_CTL, theme::T_BASE, fg2(), false);
    field(p, w, cx, light, false, (wx + CV_LABEL + gap, y1, CV_NUM, theme::H_CTL), "120", fg());
    p.push(w, cx, "÷2", wx + CV_LABEL + CV_NUM + 2.0 * gap, y1 + (theme::H_CTL - theme::H_CTL_SM) / 2.0, theme::T_BASE, theme::c(theme::FILL_3), fg());
    // The waveform, black down its left edge today (clip.rs border_l).
    p.block(w, CV_WAVE, bar, CV_W - CV_WAVE, CV_H - bar, theme::c(track(1)));
    p.block(w, CV_WAVE, bar + (CV_H - bar) * 0.35, CV_W - CV_WAVE, (CV_H - bar) * 0.3, theme::ca(theme::PAGE, 0.85)); // ds-ok: a waveform's dark band
    p.vline(w, light, CV_WAVE - 1.0, bar, CV_H - bar);
}

// ---- P-b: plug-in cards (panels/devices.rs, devices_card.rs) ----
const PB_W: f32 = 560.0; // ds-ok: the mock's width
const PB_H: f32 = 190.0; // ds-ok: the panel's height in the mock
const COL_W: f32 = 56.0; // ds-ok: devices_card.rs COL_W, a knob's column
const KNOB_W: f32 = 52.0; // ds-ok: devices_card.rs KNOB_W
const PIC_H: f32 = 64.0; // ds-ok: devices_card.rs PIC_H
const ADD_W: f32 = 180.0; // ds-ok: devices.rs ADD_W
const LEAD_XS: f32 = 13.0; // ds-ok: devices.rs LEAD_XS
fn card_w(cols: usize) -> f32 { cols as f32 * COL_W + 12.0 } // ds-ok: devices_card.rs card_w, 6 pt each side

/// One knob cell: its name over the knob, the value under it; or a two-step switch's box.
#[allow(clippy::too_many_arguments)]
fn knob_cell(p: &P, w: &mut Window, cx: &mut App, light: bool, x: f32, y: f32, name: &str, v: f32, text: &str, switch: Option<bool>) {
    p.centered(w, cx, name, (x, y, KNOB_W, LEAD_XS), theme::T_XS, fg3(), false);
    let ky = y + LEAD_XS + 2.0; // ds-ok: devices_card.rs gap 0.5
    match switch {
        None => {
            knob::paint(w, p.r(x + (KNOB_W - 28.0) / 2.0, ky, 28.0, 28.0), v, 0.0, false); // ds-ok: devices_card.rs KNOB_BOX
            p.centered(w, cx, text, (x, ky + 28.0, KNOB_W, LEAD_XS), theme::T_XS, fg2(), false); // ds-ok: under the knob box
        }
        Some(on) => {
            let bw = P::width(w, text, theme::T_MICRO, false) + 12.0; // ds-ok: devices_card.rs px 1.5
            let (bx, by, bh) = (x + (KNOB_W - bw) / 2.0, ky + 6.0, 16.0); // ds-ok: devices_card.rs min_h sp(4)
            if on { p.boxed(w, bx, by, bw, bh, 0.0, theme::c(theme::ACCENT), None); } else if light {
                p.boxed(w, bx, by, bw, bh, theme::R1, theme::c(theme::FILL_3), None);
            } else {
                p.boxed(w, bx, by, bw, bh, 0.0, theme::c(theme::PAGE), Some(theme::c(theme::FILL_2)));
            }
            p.centered(w, cx, text, (bx, by, bw, bh), theme::T_MICRO, if on { theme::c(theme::WHITE) } else if light { fg() } else { fg2() }, false);
        }
    }
}
/// A card: title, then the picture and knobs, the foot with Plug-in Window.
#[allow(clippy::too_many_arguments)]
fn card(p: &P, w: &mut Window, cx: &mut App, light: bool, x: f32, y: f32, cols: usize, h: f32, name: &str, eq: bool) {
    let cw = card_w(cols);
    p.block(w, x, y, cw, h, theme::c(theme::FILL_2));
    let th = theme::sp(5.).to_f64() as f32;
    p.boxed(w, x + 5.0, y + 5.0, 10.0, 10.0, 0.0, theme::c(theme::ACCENT), None); // ds-ok: the device switch, 10 pt in a 20 pt box
    p.mid(w, cx, "›", x + 26.0, y, th, theme::T_XS, fg2(), false); // ds-ok: the fold arrow's 16 pt box
    p.mid(w, cx, name, x + 40.0, y, th, theme::T_XS, fg(), true); // ds-ok: after the switch and the arrow
    let mut by = y + th + 4.0; // ds-ok: 4 pt under the title
    if eq {
        p.block(w, x + 6.0, by, cw - 12.0, PIC_H, theme::c(theme::PAGE)); // ds-ok: 6 pt in; the picture stays a dark display
        let mut pb = PathBuilder::stroke(px(theme::LINE_W));
        let at = |u: f32, v: f32| point(px(p.ox + x + 6.0 + u * (cw - 12.0)), px(p.oy + by + v * PIC_H)); // ds-ok: inside the picture
        pb.move_to(at(0.0, 0.55)); // ds-ok: an EQ curve
        pb.curve_to(at(0.35, 0.55), at(0.25, 0.2)); // ds-ok: an EQ curve
        pb.curve_to(at(0.7, 0.62), at(0.5, 0.62)); // ds-ok: an EQ curve
        pb.line_to(at(1.0, 0.5)); // ds-ok: an EQ curve
        if let Ok(path) = pb.build() { w.paint_path(path, theme::c(theme::ACCENT)); }
        by += PIC_H + 4.0; // ds-ok: the knobs 4 pt under the picture
        for (i, (n, v, t)) in [("Freq", 0.55, "1.2k"), ("Gain", 0.62, "+3.0"), ("Q", 0.4, "0.71"), ("Output", 0.5, "0.0")].iter().enumerate() {
            knob_cell(p, w, cx, light, x + 6.0 + i as f32 * COL_W, by, n, *v, t, None); // ds-ok: 6 pt in
        }
    } else {
        knob_cell(p, w, cx, light, x + 6.0, by, "Drive", 0.4, "3.2", None); // ds-ok: 6 pt in
        knob_cell(p, w, cx, light, x + 6.0 + COL_W, by, "Auto", 0.0, "Off", Some(false)); // ds-ok: 6 pt in
        by += LEAD_XS * 2.0 + 28.0 + 8.0; // ds-ok: a knob cell and devices_card.rs's 6 pt row gap
        knob_cell(p, w, cx, light, x + 6.0, by, "Mix", 1.0, "100%", None); // ds-ok: 6 pt in
        knob_cell(p, w, cx, light, x + 6.0 + COL_W, by, "Punish", 1.0, "On", Some(true)); // ds-ok: 6 pt in
    }
    // The foot: Plug-in Window and the parameter count, black over it today.
    let fy = y + h - theme::H_CTL_SM;
    p.hline(w, light, x, fy, cw);
    let tb = P::width(w, "Plug-in Window", theme::T_XS, false) + 12.0; // ds-ok: devices_card.rs tiny px 1.5
    p.boxed(w, x + 6.0, fy + (theme::H_CTL_SM - theme::H_CTL_XS) / 2.0, tb, theme::H_CTL_XS, theme::R1, theme::c(theme::FILL_3), None); // ds-ok: 6 pt in
    p.centered(w, cx, "Plug-in Window", (x + 6.0, fy, tb, theme::H_CTL_SM), theme::T_XS, fg(), false); // ds-ok: 6 pt in
    let n = if eq { "24 params" } else { "8 params" };
    let nw = P::width(w, n, theme::T_XS, false);
    if tb + nw + 18.0 < cw { p.mid(w, cx, n, x + cw - 6.0 - nw, fy, theme::H_CTL_SM, theme::T_XS, fg3(), false); } // ds-ok: 6 pt in each side and between; a narrow card has no room for the count
}
fn plugin_cards(p: &P, w: &mut Window, cx: &mut App, light: bool) {
    p.block(w, 0.0, 0.0, PB_W, PB_H, theme::c(theme::PAGE));
    let pad = theme::sp(2.).to_f64() as f32;
    let h = PB_H - 2.0 * pad - 2.0 * theme::LINE_W;
    let (c1, c2) = (card_w(4), card_w(2));
    let gap = if light { theme::sp(1.).to_f64() as f32 } else { theme::LINE_W };
    let x0 = pad + if light { 0.0 } else { theme::LINE_W };
    if !light {
        // Today the cards sit edge to edge in a black group, 1 pt of black round and between them.
        p.block(w, pad, pad, c1 + c2 + 3.0 * theme::LINE_W, PB_H - 2.0 * pad, theme::c(theme::EDGE));
    }
    let y = pad + theme::LINE_W;
    card(p, w, cx, light, x0, y, 4, h, "Pro-Q 4", true);
    card(p, w, cx, light, x0 + c1 + gap, y, 2, h, "Decapitator", false);
    let ax = x0 + c1 + gap + c2 + theme::LINE_W + pad;
    if light {
        p.mid(w, cx, "+ Add Plug-in", ax, pad, theme::H_CTL, theme::T_XS, fg2(), false);
    } else {
        p.dashed(w, ax, pad, ADD_W, PB_H - 2.0 * pad, theme::c(theme::FILL_3));
        p.centered(w, cx, "+", (ax, pad, ADD_W, PB_H / 2.0 - 4.0), theme::T_BASE, fg2(), false); // ds-ok: the plus over the words
        p.centered(w, cx, "Add Plug-in", (ax, PB_H / 2.0, ADD_W, theme::H_CTL_SM), theme::T_XS, fg2(), false);
    }
}

// ---- P-c: mixer strips (session_view/paint.rs, layout strip_parts) ----
const MX_H: f32 = 284.0; // ds-ok: a strip in the default 300 pt mixer band
const MX_W: f32 = 2.0 * sl::PAD + 2.0 * sl::COL + sl::GAP;
const MARKS: [f64; 9] = [6.0, 0.0, -6.0, -12.0, -18.0, -24.0, -36.0, -48.0, -60.0]; // ds-ok: paint.rs's fader marks
fn strip(p: &P, w: &mut Window, cx: &mut App, light: bool, x: f32, k: usize, num: &str, inp: &str) {
    let r = sl::R::new(x, theme::sp(1.).to_f64() as f32, sl::COL, MX_H - theme::sp(2.).to_f64() as f32);
    p.boxed(w, r.x, r.y, r.w, r.h, theme::R1, theme::c(theme::FILL_2_SOLID), None);
    let _ = k;
    for (b, part) in sl::strip_parts(r, &sl::Spec { compact: false, track: true, io: true, out: false, sends: 2, returns: 2, pan: true, arm: true, scroll: 0, notes: false }) {
        let bb = p.r(b.x, b.y, b.w, b.h);
        match part {
            sl::Part::Input | sl::Part::Output => {
                p.boxed(w, b.x, b.y, b.w, b.h, theme::R1, theme::c(theme::FILL_3_SOLID), None);
                let (pre, val) = if part == sl::Part::Input { ("In", inp) } else { ("Out", "Main") };
                p.mid(w, cx, pre, b.x + 5.0, b.y, b.h, theme::T_MICRO, fg2(), false); // ds-ok: paint.rs menu_box's inset
                let lead = P::width(w, pre, theme::T_MICRO, false) + 9.0; // ds-ok: paint.rs menu_box's gap
                p.mid(w, cx, val, b.x + 5.0 + lead, b.y, b.h, theme::T_XS, fg(), false); // ds-ok: paint.rs menu_box's inset
                p.mid(w, cx, "⌄", b.x + b.w - 13.0, b.y - 3.0, b.h, theme::T_XS, fg2(), false); // ds-ok: the chevron in the last 14 pt
            }
            sl::Part::Send(i) => knob::paint(w, bb, [0.3, 0.0][i], 0.0, false), // ds-ok: two sends
            sl::Part::SendPre(i) => toggle::text(w, cx, ["A", "B"][i], p.ox + b.x + b.w / 2.0, p.oy + b.y - 1.0, theme::T_MICRO, fg2(), TextAlign::Center, false), // ds-ok: paint.rs's letter
            sl::Part::Peak => {
                p.boxed(w, b.x, b.y, b.w, b.h, theme::R1, theme::c(if light { theme::FILL_3_SOLID } else { theme::PAGE }), None);
                p.centered(w, cx, "−4.2", (b.x, b.y, b.w, b.h), theme::T_MICRO, fg(), true);
            }
            sl::Part::Volume => {
                if light { p.boxed(w, b.x, b.y, b.w, b.h, theme::R1, theme::c(theme::FILL_3_SOLID), None); }
                else { p.boxed(w, b.x, b.y, b.w, b.h, theme::R1, theme::c(theme::PAGE), Some(theme::c(theme::FILL_2_TWICE_SOLID))); }
                p.centered(w, cx, "0.0", (b.x, b.y, b.w, b.h), theme::T_XS, fg(), false);
            }
            sl::Part::Pan => {
                knob::paint(w, bb, 0.5, 0.5, false); // ds-ok: centered pan
                p.centered(w, cx, "C", (b.x - 8.0, b.y + b.h, b.w + 16.0, 12.0), theme::T_MICRO, fg2(), false); // ds-ok: paint.rs's pan word
            }
            sl::Part::Activator => toggle::activator(w, cx, bb, num, true, false),
            sl::Part::Solo => toggle::solo(w, cx, bb, false, false),
            sl::Part::Arm => {
                p.boxed(w, b.x, b.y, b.w, b.h, theme::R1, theme::c(theme::FILL_3_SOLID), None);
                p.dot(w, b.x + (b.w - 8.0) / 2.0, b.y + (b.h - 8.0) / 2.0, 8.0, theme::c(theme::DANGER)); // ds-ok: paint.rs's dot
            }
            sl::Part::Fader => {
                let t = sl::fader_track(b);
                let m = sl::R::new(t.x + t.w - 12.0, t.y, 12.0, t.h); // ds-ok: paint.rs's meter well, kept: a meter
                p.block(w, m.x, m.y, m.w, m.h, theme::c(theme::SUNK));
                meter::paint(w, p.r(m.x + 2.0, m.y + 2.0, m.w - 4.0, m.h - 4.0), (0.62, 0.58)); // ds-ok: 2 pt in, some level
                let y = t.y + t.h * (1.0 - db_to_pos(0.0) as f32);
                let mut pb = PathBuilder::fill();
                pb.move_to(point(px(p.ox + t.x), px(p.oy + y - 6.0))); // ds-ok: paint.rs's thumb
                pb.line_to(point(px(p.ox + t.x + 9.0), px(p.oy + y))); // ds-ok: paint.rs's thumb
                pb.line_to(point(px(p.ox + t.x), px(p.oy + y + 6.0))); // ds-ok: paint.rs's thumb
                pb.close();
                if let Ok(path) = pb.build() { w.paint_path(path, fg()); }
                p.block(w, t.x + 9.0, y - 0.5, t.w - 9.0, 1.0, fg()); // ds-ok: paint.rs's thumb line
                let mx = t.x + t.w + 6.0; // ds-ok: paint.rs's marks
                for db in MARKS {
                    let my = t.y + t.h * (1.0 - db_to_pos(db) as f32);
                    p.block(w, mx, my, 4.0, 1.0, theme::c(theme::FILL_4_SOLID)); // ds-ok: paint.rs's mark
                    p.text(w, cx, &format!("{}", db.abs() as i64), mx + 6.0, my - 7.0, theme::T_MICRO, fg2(), false); // ds-ok: paint.rs's mark words
                }
            }
            _ => {}
        }
    }
}
fn mixer_strips(p: &P, w: &mut Window, cx: &mut App, light: bool) {
    p.block(w, 0.0, 0.0, MX_W, MX_H, theme::c(theme::PAGE));
    strip(p, w, cx, light, sl::PAD, 1, "2", "Input 1");
    strip(p, w, cx, light, sl::PAD + sl::COL + sl::GAP, 2, "3", "Input 2");
}

// ---- P-d: Session View slots (session_view/paint.rs) ----
const SV_COLS: usize = 3;
const SV_SCENES: usize = 4;
const GRIP_H: f32 = 5.0; // ds-ok: the grip row this option was drawn with (Session View has none since 2026-12-04)
const SV_W: f32 = 2.0 * sl::PAD + SV_COLS as f32 * (sl::COL + sl::GAP) + sl::ADD_RETURN + 4.0 + sl::MAIN; // ds-ok: 4 pt before the scenes
const SV_H: f32 = sl::HEAD_H + SV_SCENES as f32 * (sl::SLOT_H + sl::GAP) + sl::SLOT_H + sl::STOP_H + GRIP_H + 24.0; // ds-ok: and a strip's top
fn session(p: &P, w: &mut Window, cx: &mut App, light: bool) {
    p.block(w, 0.0, 0.0, SV_W, SV_H, theme::c(theme::PAGE));
    let names = ["Drums", "Bass", "Keys"];
    let clips: [[Option<&str>; SV_SCENES]; SV_COLS] = [[Some("Drums"), Some("Drums"), None, Some("Fill")], [None, Some("Bass"), None, None], [Some("Keys"), Some("Keys"), None, None]];
    let col_x = |c: usize| sl::PAD + c as f32 * (sl::COL + sl::GAP);
    let slot_y = |s: usize| sl::HEAD_H + s as f32 * (sl::SLOT_H + sl::GAP);
    let empty = |p: &P, w: &mut Window, x: f32, y: f32, ww: f32, stop: bool| {
        if light { p.boxed(w, x, y, ww, sl::SLOT_H, theme::R1, theme::c(theme::FILL_2), None); }
        else { p.boxed(w, x, y, ww, sl::SLOT_H, theme::R1, theme::c(theme::PAGE), Some(theme::c(theme::FILL_2_SOLID))); }
        if stop { p.boxed(w, x + ww / 2.0 - 4.0, y + sl::SLOT_H / 2.0 - 4.0, 8.0, 8.0, theme::R1, theme::c(theme::FILL_2_TWICE_SOLID), None); } // ds-ok: paint.rs's stop square
    };
    let bar = |p: &P, w: &mut Window, cx: &mut App, x: f32, y: f32, ww: f32, color: u32, name: &str| {
        p.boxed(w, x, y, ww, sl::SLOT_H, theme::R1, theme::c(color), None);
        let mut tri = PathBuilder::fill();
        let (tx, ty) = (p.ox + x + 5.0, p.oy + y + sl::SLOT_H / 2.0 - 3.5); // ds-ok: paint.rs's triangle
        tri.move_to(point(px(tx), px(ty)));
        tri.line_to(point(px(tx + 6.0), px(ty + 3.5))); // ds-ok: paint.rs's triangle
        tri.line_to(point(px(tx), px(ty + 7.0))); // ds-ok: paint.rs's triangle
        tri.close();
        if let Ok(path) = tri.build() { w.paint_path(path, theme::c(theme::PAGE)); }
        p.mid(w, cx, name, x + 15.0, y, sl::SLOT_H, theme::T_MICRO, theme::ca(theme::PAGE, 0.45), false); // ds-ok: paint.rs's name, 45 %
    };
    for c in 0..SV_COLS {
        let x = col_x(c);
        let hb = sl::HEAD_BOX;
        let hy = (sl::HEAD_H - hb) / 2.0;
        p.mid(w, cx, names[c], x, hy, hb - 2.0, theme::T_XS, fg(), false);
        p.block(w, x, hy + hb - 2.0, sl::COL, 2.0, theme::c(track(c))); // ds-ok: paint.rs's 2 pt color line
        for s in 0..SV_SCENES {
            match clips[c][s] { Some(n) => bar(p, w, cx, x, slot_y(s), sl::COL, track(c), n), None => empty(p, w, x, slot_y(s), sl::COL, true) }
        }
        empty(p, w, x, slot_y(SV_SCENES), sl::COL, false);
    }
    // "+ Return" after the last column, at the heads' row.
    let ax = col_x(SV_COLS);
    let hy = (sl::HEAD_H - sl::HEAD_BOX) / 2.0;
    if light { p.centered(w, cx, "+ Return", (ax, hy, sl::ADD_RETURN, sl::HEAD_BOX), theme::T_XS, fg2(), false); }
    else {
        p.boxed(w, ax, hy, sl::ADD_RETURN, sl::HEAD_BOX, theme::R1, theme::c(theme::PAGE), Some(theme::c(theme::FILL_2_SOLID)));
        p.centered(w, cx, "+ Return", (ax, hy, sl::ADD_RETURN, sl::HEAD_BOX), theme::T_XS, fg2(), false);
    }
    // The scenes column at the right: "Scenes", the scene bars, Add Scene.
    let mx = SV_W - sl::PAD - sl::MAIN;
    p.mid(w, cx, "Scenes", mx, hy, sl::HEAD_BOX - 2.0, theme::T_XS, fg(), false);
    p.block(w, mx, hy + sl::HEAD_BOX - 2.0, sl::MAIN, 2.0, theme::c(theme::FILL_4_SOLID)); // ds-ok: paint.rs's 2 pt line
    for s in 0..SV_SCENES { bar(p, w, cx, mx, slot_y(s), sl::MAIN, track(s + 3), &(s + 1).to_string()); }
    let ay = slot_y(SV_SCENES);
    if light { p.mid(w, cx, "Add Scene", mx + 4.0, ay, sl::SLOT_H, theme::T_XS, fg2(), false); } // ds-ok: paint.rs's 4 pt in
    else {
        p.boxed(w, mx, ay, sl::MAIN, sl::SLOT_H, theme::R1, theme::c(theme::PAGE), Some(theme::c(theme::FILL_2_SOLID)));
        p.mid(w, cx, "Add Scene", mx + 4.0, ay, sl::SLOT_H, theme::T_XS, fg2(), false); // ds-ok: paint.rs's 4 pt in
    }
    // The Stop row, then the mixer's grip (black along its top today) and the strips' tops.
    let sy = ay + sl::SLOT_H + sl::GAP + (sl::STOP_H - sl::STOP_BOX);
    for c in 0..SV_COLS {
        let x = col_x(c);
        p.boxed(w, x, sy, sl::COL, sl::STOP_BOX, theme::R1, theme::c(theme::FILL_2_SOLID), None);
        p.boxed(w, x + sl::COL / 2.0 - 20.0, sy + sl::STOP_BOX / 2.0 - 4.0, 8.0, 8.0, theme::R1, fg2(), None); // ds-ok: paint.rs's stop square
        p.mid(w, cx, "Stop", x + sl::COL / 2.0 - 6.0, sy, sl::STOP_BOX, theme::T_XS, fg2(), false); // ds-ok: paint.rs's word after the square
    }
    p.boxed(w, mx, sy, sl::MAIN, sl::STOP_BOX, theme::R1, theme::c(theme::FILL_2_SOLID), None);
    p.boxed(w, mx + 10.0, sy + sl::STOP_BOX / 2.0 - 4.0, 8.0, 8.0, theme::R1, fg2(), None); // ds-ok: paint.rs's stop square
    p.mid(w, cx, "Stop All Clips", mx + 22.0, sy, sl::STOP_BOX, theme::T_XS, fg(), false); // ds-ok: after the square
    let gy = sy + sl::STOP_BOX;
    p.hline(w, light, 0.0, gy, SV_W);
    for c in 0..SV_COLS { p.boxed(w, col_x(c), gy + GRIP_H, sl::COL, SV_H - gy - GRIP_H + 2.0, theme::R1, theme::c(theme::FILL_2_SOLID), None); } // ds-ok: the strips run on below
}

// ---- P-e: the browser panel (panels/browser.rs) ----
const BR_H: f32 = 300.0; // ds-ok: the mock's height
fn browser(p: &P, w: &mut Window, cx: &mut App, light: bool) {
    let bw = theme::W_BROWSER;
    p.block(w, 0.0, 0.0, bw + theme::LINE_W, BR_H, theme::c(theme::PAGE));
    p.block(w, 0.0, 0.0, bw, BR_H, theme::c(theme::FILL_2));
    p.block(w, bw, 0.0, theme::LINE_W, BR_H, theme::c(theme::EDGE)); // the browser's edge stays solid (D-picks)
    let pad = theme::sp(2.).to_f64() as f32;
    // Search, level with the ruler.
    let sy = (theme::H_RULER - theme::H_CTL) / 2.0;
    field(p, w, cx, light, false, (pad, sy, bw - 2.0 * pad, theme::H_CTL), "", fg3());
    p.ring(w, pad + 9.0, sy + 8.0, 10.0, fg2()); // ds-ok: the magnifier, field.rs lead icon
    p.block(w, pad + 18.0, sy + 18.0, 3.0, 1.5, fg2()); // ds-ok: the magnifier's handle
    p.mid(w, cx, "Search", pad + 30.0, sy, theme::H_CTL, theme::T_BASE, fg3(), false); // ds-ok: after the 16 pt icon and 6 pt
    // The sections in two columns; Project Audio picked.
    let secs = [("Projects", ""), ("Project Audio", "7"), ("Tracks", "5"), ("Sections", "5"), ("Plug-ins", ""), ("Places", "")];
    let colw = (bw - 2.0 * pad) / 2.0;
    for (i, (n, c)) in secs.iter().enumerate() {
        let (x, y) = (pad + (i % 2) as f32 * colw, theme::H_RULER + (i / 2) as f32 * theme::H_CTL);
        if i == 1 { p.boxed(w, x, y, colw - 4.0, theme::H_CTL, theme::R2, theme::c(theme::FILL_3), None); } // ds-ok: 4 pt between the columns
        p.boxed(w, x + pad + 2.0, y + 8.0, 12.0, 12.0, theme::R1, theme::ca(theme::ACCENT, 0.0), Some(theme::c(theme::ACCENT))); // ds-ok: the section's icon
        p.mid(w, cx, n, x + pad + 24.0, y, theme::H_CTL, theme::T_XS, if i == 1 { theme::c(theme::WHITE) } else { fg() }, i == 1); // ds-ok: after the icon
        let cw = P::width(w, c, theme::T_XS, false);
        p.mid(w, cx, c, x + colw - 4.0 - pad - cw, y, theme::H_CTL, theme::T_XS, fg3(), false); // ds-ok: 4 pt between the columns
    }
    let ly = theme::H_RULER + 3.0 * theme::H_CTL + pad;
    p.hline(w, light, 0.0, ly, bw);
    p.mid(w, cx, "Project Audio", pad + 4.0, ly + 6.0, theme::H_CTL_SM, theme::T_XS, fg2(), false); // ds-ok: the list's heading
    for (i, (n, t, k)) in [("Demo Drums.wav", "1:04", 0usize), ("Demo Vocals take 2.wav", "0:48", 3)].iter().enumerate() {
        let y = ly + 32.0 + i as f32 * 38.0; // ds-ok: two-line rows
        p.boxed(w, pad + 4.0, y + 8.0, 10.0, 10.0, theme::R1, theme::c(track(*k)), None); // ds-ok: the file's color
        p.text(w, cx, n, pad + 22.0, y, theme::T_BASE, fg(), false); // ds-ok: after the color
        p.text(w, cx, "1 clip", pad + 22.0, y + 17.0, theme::T_XS, fg2(), false); // ds-ok: the second line
        let tw = P::width(w, t, theme::T_XS, false);
        p.mid(w, cx, t, bw - pad - 4.0 - tw, y, 26.0, theme::T_XS, fg2(), false); // ds-ok: level with the rows' middle
    }
    // The preview bar at the foot, black over it today.
    let ph = theme::H_CTL + 2.0 * pad;
    let py = BR_H - ph;
    p.block(w, 0.0, py, bw, ph, theme::c(theme::FILL_2));
    p.hline(w, light, 0.0, py, bw);
    let bx = theme::sp(2.5).to_f64() as f32;
    p.boxed(w, bx, py + pad, theme::H_CTL, theme::H_CTL, theme::R2, theme::ca(theme::ACCENT, 0.2), None); // ds-ok: the lit phones button
    p.ring(w, bx + 8.0, py + pad + 8.0, 12.0, theme::c(theme::ACCENT)); // ds-ok: the phones icon
    p.boxed(w, bx + theme::H_CTL + pad, py + pad, theme::H_CTL, theme::H_CTL, theme::R2, theme::c(theme::FILL_3), None);
    p.centered(w, cx, "▶", (bx + theme::H_CTL + pad, py + pad, theme::H_CTL, theme::H_CTL), theme::T_MICRO, fg2(), false);
    let tx = bx + 2.0 * (theme::H_CTL + pad);
    p.text(w, cx, "Demo Vocals take 1.wav", tx, py + pad, theme::T_XS, fg(), false);
    p.block(w, tx, py + pad + 22.0, bw - tx - pad, 2.0, theme::c(theme::FILL_3)); // ds-ok: the progress line
}

// ---- P-f: the Chat's box (panels/side.rs; the Notes' lines and Versions' strip the same) ----
const CH_H: f32 = 156.0; // ds-ok: the mock's height
fn chat(p: &P, w: &mut Window, cx: &mut App, light: bool) {
    let sw = theme::W_SIDE;
    p.block(w, 0.0, 0.0, sw + theme::LINE_W, CH_H, theme::c(theme::PAGE));
    p.block(w, 0.0, 0.0, theme::LINE_W, CH_H, theme::c(theme::EDGE)); // the panel floats over the timeline: its edge stays
    let pad = theme::sp(2.5).to_f64() as f32;
    p.boxed(w, 70.0, 10.0, sw - 70.0 - pad, 36.0, theme::R2, theme::c(theme::FILL_2), None); // ds-ok: the last message's bubble
    p.mid(w, cx, "Thanks! The new bridge helps too.", 80.0, 10.0, 36.0, theme::T_BASE, fg(), false); // ds-ok: inside the bubble
    let by = 58.0; // ds-ok: where the box starts in the mock
    p.hline(w, light, theme::LINE_W, by, sw);
    let fy = by + theme::sp(2.).to_f64() as f32;
    let fh = theme::sp(12.).to_f64() as f32;
    let ring = if light { None } else { Some(theme::c(theme::FILL_2)) };
    p.boxed(w, pad, fy, sw - 2.0 * pad, fh, theme::R2, theme::c(if light { theme::FILL_3 } else { theme::PAGE }), ring);
    p.text(w, cx, "Message the project, or ask the agent…", pad + 8.0, fy + 6.0, theme::T_BASE, fg3(), false); // ds-ok: side.rs px 2 py 1.5
    let ry = fy + fh + theme::sp(1.5).to_f64() as f32;
    p.ring(w, pad + 4.0, ry + 5.0, 12.0, fg2()); // ds-ok: the pin icon
    let aw = P::width(w, "Ask Agent", theme::T_BASE, false) + theme::sp(4.).to_f64() as f32;
    p.push(w, cx, "Ask Agent", sw - pad - aw, ry, theme::T_BASE, theme::ca(theme::ACCENT, 0.5), theme::ca(theme::WHITE, 0.6)); // ds-ok: a dimmed Main button
    let sw2 = P::width(w, "Send", theme::T_BASE, false) + theme::sp(4.).to_f64() as f32;
    p.push(w, cx, "Send", sw - pad - aw - 6.0 - sw2, ry, theme::T_BASE, theme::ca(theme::WHITE, 0.07), fg3()); // ds-ok: a dimmed button, 6 pt apart
}

// ---- P-g: the Export sheet's name and file list (panels/export.rs) ----
const EX_W: f32 = 560.0; // ds-ok: the sheet's right column
const EX_H: f32 = 222.0; // ds-ok: the mock's height
const EX_ROW: f32 = 40.0; // ds-ok: a file's two lines with export.rs's padding
fn export(p: &P, w: &mut Window, cx: &mut App, light: bool) {
    p.block(w, 0.0, 0.0, EX_W, EX_H, theme::c(theme::FLOAT));
    let pad = 12.0; // ds-ok: the sheet's inset in the mock
    p.text(w, cx, "File name", pad, 8.0, theme::T_XS, fg(), false); // ds-ok: the label over the field
    field(p, w, cx, light, false, (pad, 30.0, EX_W - 2.0 * pad, theme::H_CTL), "Night Drive - 120bpm - 48k24 - stems", fg()); // ds-ok: under the label
    let ly = 66.0; // ds-ok: the list under the field
    let lw = EX_W - 2.0 * pad;
    let hh = theme::sp(6.5).to_f64() as f32;
    let rows: [(&str, &str, Option<bool>); 3] = [("00 Reference Mix.wav", "Main: Ozone 11 Maximizer", None), ("01 Drums.wav", "Pro-Q 4 and Decapitator", Some(true)), ("02 Bass.wav", "Pro-Q 4 (CLA-76 off)", Some(true))];
    let gap = if light { 2.0 } else { 0.0 }; // ds-ok: H6's 2 pt between rows
    if !light { p.boxed(w, pad, ly, lw, hh + 3.0 * EX_ROW, theme::R2, theme::c(theme::PAGE), None); }
    let ix = pad + theme::sp(2.).to_f64() as f32;
    p.mid(w, cx, "3 of 3 tracks", ix, ly, hh, theme::T_XS, fg2(), false);
    let mut rx = pad + lw - theme::sp(2.).to_f64() as f32;
    for s in ["Selected Tracks", "None", "All"] {
        let tw = P::width(w, s, theme::T_XS, false);
        rx -= tw;
        p.mid(w, cx, s, rx, ly, hh, theme::T_XS, fg(), false);
        rx -= 12.0; // ds-ok: export.rs's text buttons, 4 pt padding and gap
    }
    for (i, (n, line, check)) in rows.iter().enumerate() {
        let y = ly + hh + i as f32 * (EX_ROW + gap);
        if light { p.boxed(w, pad, y, lw, EX_ROW, theme::R1, theme::c(theme::FILL_2), None); }
        else { p.block(w, pad, y, lw, theme::LINE_W, theme::c(theme::FILL_2)); }
        let mut tx = ix;
        if let Some(on) = check {
            p.boxed(w, tx, y + 5.0, 14.0, 14.0, theme::R1, theme::c(theme::ACCENT), None); // ds-ok: check.rs's 14 pt box
            if *on { p.centered(w, cx, "✓", (tx, y + 5.0, 14.0, 14.0), theme::T_MICRO, theme::c(theme::WHITE), false); } // ds-ok: check.rs's 14 pt box
            tx += 22.0; // ds-ok: check.rs gap 8
        }
        p.text(w, cx, n, tx, y + 4.0, theme::T_XS, fg(), false); // ds-ok: export.rs py 1
        p.text(w, cx, line, tx, y + 21.0, theme::T_XS, fg3(), false); // ds-ok: the second line
        let mw = P::width(w, "Stereo", theme::T_XS, false);
        p.text(w, cx, "Stereo", pad + lw - theme::sp(2.).to_f64() as f32 - mw, y + 5.0, theme::T_XS, fg3(), false); // ds-ok: level with the name
    }
}

// ---- P-h: the piano roll's line of fields (roll/mod.rs top_bar) ----
const PR_W: f32 = 600.0; // ds-ok: the mock's width
const PR_H: f32 = 96.0; // ds-ok: the line and the roll's first rows
const PR_FIELD: f32 = 64.0; // ds-ok: roll/mod.rs's 64 pt fields
fn roll_line(p: &P, w: &mut Window, cx: &mut App, light: bool) {
    let bh = theme::H_CTL;
    p.block(w, 0.0, 0.0, PR_W, PR_H, theme::c(theme::PAGE));
    p.block(w, 0.0, 0.0, PR_W, bh, theme::c(theme::FILL_2_SOLID));
    let gap = theme::sp(2.).to_f64() as f32;
    let mut x = gap;
    let word = |p: &P, w: &mut Window, cx: &mut App, x: &mut f32, s: &str, c: Hsla| { p.mid(w, cx, s, *x, 0.0, bh, theme::T_XS, c, false); *x += P::width(w, s, theme::T_XS, false) + gap; };
    let sep = |p: &P, w: &mut Window, x: &mut f32| { p.block(w, *x, (bh - theme::H_CTL_XS) / 2.0, theme::LINE_W, theme::H_CTL_XS, theme::c(theme::FILL_3)); *x += theme::LINE_W + gap; };
    word(p, w, cx, &mut x, "Bass line", fg());
    sep(p, w, &mut x);
    for (l, v, set) in [("Start", "1.1.1", true), ("End", "5.1.1", true), ("Length", "4.0.0", false)] {
        word(p, w, cx, &mut x, l, fg3());
        field(p, w, cx, light, false, (x, 0.0, PR_FIELD, bh), v, fg());
        x += PR_FIELD + gap;
        if set { x += p.push(w, cx, "Set", x, (bh - theme::H_CTL_SM) / 2.0, theme::T_XS, theme::c(theme::FILL_3), fg()) + gap; }
    }
    sep(p, w, &mut x);
    x += p.push(w, cx, "Notes", x, (bh - theme::H_CTL_SM) / 2.0, theme::T_XS, theme::c(theme::FILL_3), fg()) + gap;
    p.push(w, cx, "Tools", x, (bh - theme::H_CTL_SM) / 2.0, theme::T_XS, theme::c(theme::FILL_3), fg());
    p.hline(w, light, 0.0, bh - 1.0, PR_W);
    // The roll's first rows: the keys (debossed already beside them), zebra rows, two notes.
    let kw = 40.0; // ds-ok: the keys column in the mock
    let rh = 12.0; // ds-ok: a 12 pt row
    for i in 0..((PR_H - bh) / rh) as usize {
        let y = bh + i as f32 * rh;
        let black = matches!(i % 12, 1 | 3 | 6 | 8 | 10); // ds-ok: the black keys of an octave
        p.block(w, 0.0, y, kw, rh - theme::LINE_W, theme::c(if black { theme::SUNK } else { theme::FILL_3 }));
        if black { p.block(w, kw, y, PR_W - kw, rh, theme::c(theme::FILL_2)); }
    }
    p.vgroove(w, kw, bh, PR_H - bh);
    p.boxed(w, kw + 40.0, bh + 2.0 * rh, 120.0, rh - 1.0, 0.0, theme::c(track(1)), None); // ds-ok: a note
    p.boxed(w, kw + 200.0, bh + 4.0 * rh, 80.0, rh - 1.0, 0.0, theme::c(track(1)), None); // ds-ok: a note
}

type Draw = fn(&P, &mut Window, &mut App, bool);

/// One mock as a canvas: today's or the lighter one.
fn mock(d: Draw, wd: f32, h: f32, light: bool) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, window, cx| {
        let p = P { ox: f32::from(b.origin.x), oy: f32::from(b.origin.y), hair: 1.0 / window.scale_factor() };
        d(&p, window, cx, light);
    }).w(px(wd)).h(px(h)).flex_none()
}

fn cap(s: &str) -> gpui::Div { div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string()) }

fn opt(lab: &mut Lab, label: &str, d: Draw, wd: f32, h: f32) -> AnyElement {
    say(lab, format!("Lighter panels · {label}"));
    // Two that fit side by side sit side by side; wider ones stack, now over lighter.
    let pair = div().flex().gap(theme::sp(4.)).when(wd > SIDE_BY_SIDE, |d| d.flex_col())
        .child(div().flex().flex_col().gap(theme::sp(1.)).child(cap("now")).child(mock(d, wd, h, false)))
        .child(div().flex().flex_col().gap(theme::sp(1.)).child(cap("lighter")).child(mock(d, wd, h, true)));
    div().flex().items_start().gap(theme::sp(4.)).py(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2))
        .child(div().w(px(LABEL_W)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(pair)
        .into_any_element()
}

pub fn panels_light(lab: &mut Lab, _: &mut Window, _: &mut gpui::Context<Lab>) -> AnyElement {
    let rows = div().flex().flex_col()
        .child(opt(lab, "P-a · Clip View fields (clip.rs, detail.rs): Start, End, Length, Gain, the fades and the clip's name are dark wells with a fill-2 frame today, black under the Clip/Track bar and down the waveform's left. Lighter: the fields fill-3 with no frame (R2: 28 pt controls), the bar's foot and the waveform's edge debossed; the bar's top stays solid (D-picks). A field being typed in keeps its 1 pt accent ring (End here) (rec)", clip_view, CV_W, CV_H))
        .child(opt(lab, "P-b · Plug-in cards and racks (devices.rs, devices_card.rs): today the cards sit in a black group with 1 pt of black between them, black over each card's foot, an off switch (Auto) in a dark framed box, Add Plug-in a dashed card. Lighter: cards 4 pt apart on the page, no black, the foot's line debossed, the off switch fill-3 with no frame, \"+ Add Plug-in\" as words. A rack's black seam between its view column and its plug-ins goes the same way. The EQ picture stays a dark display (rec)", plugin_cards, PB_W, PB_H))
        .child(opt(lab, "P-c · Mixer strips (session_view/paint.rs): 0.0 is a dark box with a frame and the peak a dark box, as the header's were. Lighter: both fill-3 with no frame, like the header's 0.0 and C after H6. The fader's meter keeps its sunk well: it is a meter (DS rule 3) (rec)", mixer_strips, MX_W, MX_H))
        .child(opt(lab, "P-d · Session View (session_view/paint.rs): empty slots are dark with a fill-2 ring, \"+ Return\" and \"Add Scene\" dark framed boxes, black along the mixer's grip. Lighter: empty slots fill-1 bars with no ring, \"+ Return\" and \"Add Scene\" as words, the grip's line debossed. The rings came with S5c (\"drawn as rings only\"), so this undoes part of that pick", session, SV_W, SV_H))
        .child(opt(lab, "P-e · Browser panel (browser.rs): the search field is a dark well with a frame, black under the sections and over the preview bar. Lighter: search fill-3 with no frame (its accent ring while typing stays), both lines debossed. The browser's right edge stays solid (D-picks) (rec)", browser, theme::W_BROWSER + theme::LINE_W, BR_H))
        .child(opt(lab, "P-f · Chat box (side.rs; the Notes' lines in notes.rs and the Versions strip in versions.rs are the same): black over the box, the message field a dark well with a frame. Lighter: the line debossed, the field fill-3 with no frame at rest; while typed in it keeps its accent ring, as today. The panel's left edge stays solid: it floats over the timeline (rec)", chat, theme::W_SIDE + theme::LINE_W, CH_H))
        .child(opt(lab, "P-g · Export sheet (export.rs; other sheets' fields the same): the file name a dark framed well, the files in a dark well with fill-1 lines between them. Lighter: the name fill-3 with no frame, the files on fill-1 rows 2 pt apart with no lines, as H6's plug-in rows. Checkboxes keep their frame: an off box needs it (rec)", export, EX_W, EX_H))
        .child(opt(lab, "P-h · Piano roll's line of fields (roll/mod.rs top_bar): Start, End and Length are dark framed wells, black under the line. Lighter: the fields fill-3 with no frame, the line under it debossed like the key column beside it already is (rec)", roll_line, PR_W, PR_H));
    let note = "Already light, not shown: the toolbar's tempo, signature and position (fill-2 chips, no frame; only the picture's timecode box is a dark framed well), the info bar (fill-2, a fill-2 line over it), the Audio and MIDI menus (fill-3 selects and segments on the menu).";
    say(lab, format!("Lighter panels · {note}"));
    div().flex().flex_col()
        .child(section("P-a to P-h: one panel a row, now and lighter", rows))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(note))
        .into_any_element()
}
