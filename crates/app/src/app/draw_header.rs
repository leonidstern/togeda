//! The track headers and Main's as the web lays them out (Headers.tsx TrackRow and MasterRow, Inserts.tsx, Session.tsx's
//! compact controls), laid out as Live's (Leo 2026-12-03, "Live grid"): the color strip, the name (one line, cut with "…")
//! with its chips and chat button, Output, then on a tall track Input and the inserts one per line, on a shorter one the
//! inserts on one line; on the right Live's grid, the number, S and Record Enable over the "0.0" and "C" boxes; then the
//! meter. A child of draw.rs, so it uses the painter's helpers. What it laid out goes into `Data::painted` for
//! the hit tests.
use super::*;
use crate::header::{self as hd, Painted};
use crate::inserts::{self, Kind, Line};
use crate::kit::theme::T_MICRO;

use crate::kit::bounds4 as r4;
pub(super) fn boxed(window: &mut Window, r: (f32, f32, f32, f32), color: Hsla) {
    window.paint_quad(quad(r4(r), Corners::all(px(theme::R1)), color, Edges::default(), transparent_black(), BorderStyle::default()));
}
/// A 1 px frame inside `r` (the web's inset box-shadow).
fn framed(window: &mut Window, r: (f32, f32, f32, f32), color: Hsla) {
    window.paint_quad(quad(r4(r), Corners::all(px(theme::R1)), transparent_black(), Edges::all(px(theme::LINE_W)), color, BorderStyle::default()));
}
/// Words centered in a box.
pub(super) fn centered(window: &mut Window, cx: &mut App, s: &str, r: (f32, f32, f32, f32), sz: f32, color: Hsla) {
    let w = text_width(window, s, sz);
    let (x, y) = (r.0 + (r.2 - w) / 2.0, r.1 + (r.3 - sz - 4.0) / 2.0);
    text(window, cx, s, x, y, sz, color)
}
fn at(ox: f32, y: f32, r: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) { (ox + r.0, y + r.1, r.2, r.3) }

/// The "0.0" or "C" box: the S button's grey (fill-3) with no frame (H6, then "this grey maybe as S", Leo 2026-12-02),
/// the value centered (accent while a lane plays it, fainter at its default).
pub(super) fn value_box(window: &mut Window, cx: &mut App, r: (f32, f32, f32, f32), s: &str, automated: bool, picked: bool, quiet: bool) {
    boxed(window, r, hex(theme::FILL_3));
    // Hover, and Pressed while it is held and dragged (Leo 2026-12-05, states audit 1a, 2a).
    crate::kit::hot::paint(window, r);
    // Picked by a single click: the 1 px accent ring the toolbar's values take while ↑/↓ step them (13a).
    if picked { window.paint_quad(gpui::quad(gpui::Bounds::new(point(px(r.0), px(r.1)), gpui::size(px(r.2), px(r.3))), gpui::Corners::all(px(theme::R1)), gpui::transparent_black(), gpui::Edges::all(px(theme::LINE_W)), hex(theme::ACCENT), gpui::BorderStyle::Solid)); }
    // Tabular digits: the value keeps its place while a fader moves (the counter and toolbar do the same).
    if s.is_empty() { return; }
    let color = if automated { theme::ACCENT } else if quiet { theme::FG_3 } else { theme::FG };
    let run = TextRun { len: s.len(), font: theme::ui_font(), color: hex(color), background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(s.to_string().into(), px(T_XS), &[run], None);
    let (x, y) = (r.0 + (r.2 - f32::from(line.width)) / 2.0, r.1 + (r.3 - T_XS - 4.0) / 2.0);
    line.paint(point(px(x), px(y)), px(T_XS + 4.0), TextAlign::Left, None, window, cx).ok();
}

/// Live's activator (the number, the button grey while it plays, the panel's grey with faint words when off), S (blue while soloed for me; Solo Safe a lock beside it) and Record Enable
/// (a hollow ring at rest, white on red while armed, breathing while a take records on it): the grid's top row.
#[allow(clippy::too_many_arguments)]
fn number_and_solo(window: &mut Window, cx: &mut App, ox: f32, y: f32, label: &str, on: bool, solo: bool, safe: bool, arm: Option<bool>, taking: bool, cue: Option<bool>) {
    let m = at(ox, y, hd::mute());
    boxed(window, m, hex(if on { theme::FILL_3 } else { theme::FILL_2 }));
    crate::kit::hot::paint(window, m);
    centered(window, cx, label, m, T_XS, hex(if on { theme::FG } else { theme::FG_3 }));
    let s = at(ox, y, hd::solo());
    if let Some(cued) = cue {
        crate::kit::toggle::cue(window, cx, r4(s), cued); // Cue mode (G1): S is a headphone
    } else {
        boxed(window, s, hex(if solo { theme::ACCENT } else { theme::FILL_3 }));
        crate::kit::hot::paint(window, s);
        crate::kit::toggle::solo_face(window, cx, s, T_XS, hex(if solo { theme::ON_ACCENT } else { theme::FG }), safe);
    }
    if let Some(armed) = arm {
        let a = at(ox, y, hd::arm());
        boxed(window, a, hex(if armed { theme::DANGER } else { theme::FILL_3 }));
        crate::kit::hot::paint(window, a);
        let d = 8.0;
        // The track a take records on breathes its dot (motion rec 28), so it reads apart from one only armed.
        let (bg, widths, border) = if armed {
            let dot = if taking { Hsla { a: theme::breathe(cx.reduce_motion()), ..hex(theme::WHITE) } } else { hex(theme::WHITE) };
            (dot, Edges::default(), transparent_black())
        } else {
            (transparent_black(), Edges::all(px(theme::LINE_W)), hex(theme::FG_3))
        };
        window.paint_quad(quad(rect(a.0 + (a.2 - d) / 2.0, a.1 + (a.3 - d) / 2.0, d, d), Corners::all(theme::round(d)), bg, widths, border, BorderStyle::default()));
    }
}

/// An Output or Input drop-down in the body (Live's routing choosers): its word, what it is set to (cut with "…"), and
/// the arrow at its right end, on the fields' fill.
pub(super) fn io_box(window: &mut Window, cx: &mut App, r: (f32, f32, f32, f32), word: &str, value: &str, dim: bool) {
    boxed(window, r, hex(theme::FILL_3));
    crate::kit::hot::paint(window, r);
    let ty = r.1 + (r.3 - T_XS - 4.0) / 2.0;
    text(window, cx, word, r.0 + 6.0, ty, T_XS, hex(theme::FG_2));
    let vx = r.0 + 6.0 + text_width(window, word, T_XS) + 5.0;
    let room = r.0 + r.2 - 16.0 - vx;
    let shown = crate::kit::glyph::ellipsize(value, room.max(0.0), |s| text_width(window, s, T_XS));
    text(window, cx, &shown, vx, ty, T_XS, hex(if dim { theme::FG_3 } else { theme::FG }));
    chevron(window, r.0 + r.2 - 8.0, r.1 + r.3 / 2.0, true, hex(theme::FG_2));
}

/// The narrowest a short header's first plug-in box is drawn while a lit end "+" takes room beside it.
const FIRST_MIN: f32 = 40.0;

/// A short track's plug-ins on one line from `x` to `right` (Live's track shows its devices only when opened): each
/// insert as a small fill-1 box with its on/off square and name, "+N" when the rest don't fit (they are in Track View),
/// "+ Add Plug-in" when there are none. Returns the lines shown and each one's (x, width), from the header's left.
/// `end`: a pick waits for the chain's end, so a lit "+" box follows the plug-ins (its room kept before they fit), a
/// line like the empty chain's "+ Add Plug-in" whose press stops the pick.
pub(super) fn across(window: &mut Window, inserts: &[Line], x: f32, right: f32, vca: bool, end: bool) -> (Vec<Line>, Vec<(f32, f32)>) {
    let (mut lines, mut xs) = (vec![], vec![]);
    if inserts.is_empty() {
        if vca { return (lines, xs); }
        let plus = Line { unit: inserts::PLUS.into(), name: "+ Add Plug-in".into(), off: false, rack: false, plus: true, tag: None, warn: false, kind: Kind::Plus, rows: 1 };
        xs.push((x, text_width(window, &plus.name, T_XS) + 12.0));
        lines.push(plus);
        return (lines, xs);
    }
    fn more_w(window: &mut Window, n: usize) -> f32 { text_width(window, &format!("+{n}"), T_MICRO) + 8.0 }
    let full = right;
    // The "+" keeps its room only where the first plug-in's box and a "+N" still fit beside it; else it goes without.
    let end = end && right - x - inserts::H - 3.0 >= FIRST_MIN + 3.0 + more_w(window, inserts.len());
    let right = if end { right - inserts::H - 3.0 } else { right };
    let mut cx0 = x;
    for (k, l) in inserts.iter().enumerate() {
        let mut w = inserts::insert_w(text_width(window, &l.name, T_XS), 0.0, right - x);
        let left = inserts.len() - k - 1;
        // The first insert always shows, cut short so the "+N" after it still fits.
        if k == 0 && left > 0 { w = w.min(right - x - 3.0 - more_w(window, left)); }
        let need = if left > 0 { w + 3.0 + more_w(window, left) } else { w };
        if cx0 + need > right && k > 0 {
            let n = inserts.len() - k;
            let name = format!("+{n}");
            let mw = more_w(window, n);
            xs.push((cx0, mw));
            lines.push(Line { unit: String::new(), name, off: false, rack: false, plus: false, tag: None, warn: false, kind: Kind::More, rows: 1 });
            cx0 += mw + 3.0;
            break;
        }
        xs.push((cx0, w));
        lines.push(l.clone());
        cx0 += w + 3.0;
    }
    if end && cx0 + inserts::H <= full {
        xs.push((cx0, inserts::H));
        lines.push(Line { unit: inserts::PLUS.into(), name: "+".into(), off: false, rack: false, plus: true, tag: None, warn: false, kind: Kind::Plus, rows: 1 });
    }
    (lines, xs)
}

/// One plug-in row in its box `r` (H tall), short header or tall: the fill, the on/off square, the name at NAME_X
/// cut with "…", its tag (latency, a rack's count, why it isn't running) after the name at the right end.
fn insert_row(window: &mut Window, cx: &mut App, r: (f32, f32, f32, f32), l: &Line, dim: bool) {
    boxed(window, r, hex(theme::FILL_2));
    if l.warn { boxed(window, r, hex(theme::WARNING_WASH)); }
    let s = (r.0 + inserts::SQUARE_X, r.1 + (r.3 - inserts::SQUARE) / 2.0, inserts::SQUARE, inserts::SQUARE);
    if l.warn { boxed(window, s, hex(theme::WARNING)) }
    else if l.off { framed(window, s, hex(theme::FG_3)) }
    else { boxed(window, s, hex(theme::ACCENT)) }
    let tag_w = match &l.tag {
        Some(tag) => {
            let w = text_width(window, tag, T_MICRO);
            text(window, cx, tag, r.0 + r.2 - 6.0 - w, r.1 + (r.3 - T_MICRO - 4.0) / 2.0, T_MICRO, hex(if l.warn { theme::WARNING } else { theme::FG_3 }));
            w + 6.0
        }
        None => 0.0,
    };
    let room = r.2 - inserts::NAME_X - 6.0 - tag_w;
    let shown = crate::kit::glyph::ellipsize(&l.name, room.max(0.0), |s| text_width(window, s, T_XS));
    text(window, cx, &shown, r.0 + inserts::NAME_X, r.1 + (r.3 - T_XS - 4.0) / 2.0, T_XS, hex(if dim { theme::FG_3 } else { theme::FG }));
}

/// Paints the one-line plug-ins of `across` at the row whose top is `y0` (from the header's top at `y`).
/// `swap`: the insert a plug-in picked in the browser will replace (Swap…), washed in the accent (no outline).
fn paint_across(window: &mut Window, cx: &mut App, lines: &[Line], xs: &[(f32, f32)], ox: f32, y: f32, y0: f32, track_off: bool, drop: Option<usize>, swap: Option<&str>, lit: bool) {
    for (l, (x, w)) in lines.iter().zip(xs) {
        let r = (ox + x, y + y0, *w, inserts::H);
        let ty = r.1 + (r.3 - T_XS - 4.0) / 2.0;
        match l.kind {
            Kind::Insert => {
                insert_row(window, cx, r, l, l.off || track_off);
                if swap == Some(l.unit.as_str()) { boxed(window, r, hex(theme::ACCENT_WASH)); }
            }
            Kind::More => text(window, cx, &l.name, r.0 + 4.0, r.1 + (r.3 - T_MICRO - 4.0) / 2.0, T_MICRO, hex(theme::FG_2)),
            Kind::Plus => plus_words(window, cx, &l.name, r, ty, lit),
            Kind::Tail => {}
        }
    }
    if let Some(p) = drop {
        // Before the box it lands in front of, or after the last.
        let x = match xs.get(p) { Some((x, _)) => x - 2.0, None => xs.last().map_or(hd::BODY_X, |(x, w)| x + w + 1.0) };
        window.paint_quad(fill(rect(ox + x, y + y0, 1.0, inserts::H), hex(theme::ACCENT)));
    }
}

/// The lines under the name: inserts, "N more", the "+" and the lines after them (Inserts.tsx). `drop` is where a
/// dragged insert would go. H6 (Leo 2026-12-02, "too much black lines in track header"): an insert is a light fill-1
/// row (still a slot to drag), the "+" plain words, no frames or black inside the header.
pub(super) fn paint_lines(window: &mut Window, cx: &mut App, lines: &[Line], ox: f32, y: f32, y0: f32, indent: f32, track_off: bool, drop: Option<usize>, swap: Option<&str>, lit: bool) {
    for (i, l) in lines.iter().enumerate() {
        let r = inserts::rect(ox, y, y0, lines, i, indent);
        let ty = r.1 + (r.3 - T_XS - 4.0) / 2.0;
        match l.kind {
            Kind::Insert => {
                // As wide as its name, as on a short header's one line: a tall header only adds rows.
                let tag_w = l.tag.as_ref().map_or(0.0, |t| text_width(window, t, T_MICRO));
                let w = inserts::insert_w(text_width(window, &l.name, T_XS), tag_w, r.2);
                insert_row(window, cx, (r.0, r.1, w, inserts::H), l, l.off || track_off);
                if swap == Some(l.unit.as_str()) { boxed(window, (r.0, r.1, w, inserts::H), hex(theme::ACCENT_WASH)); }
            }
            Kind::More => text(window, cx, &l.name, r.0 + 4.0, r.1 + (r.3 - T_MICRO - 4.0) / 2.0, T_MICRO, hex(theme::FG_2)),
            Kind::Plus => plus_words(window, cx, &l.name, r, ty, lit),
            Kind::Tail => {
                boxed(window, r, hex(theme::FILL_2));
                let c = if l.warn { theme::DANGER } else if l.off { theme::FG_3 } else { theme::FG_2 };
                let shown = crate::kit::glyph::ellipsize(&l.name, r.2 - 12.0, |s| text_width(window, s, T_MICRO));
                text(window, cx, &shown, r.0 + 6.0, r.1 + (r.3 - T_MICRO - 4.0) / 2.0, T_MICRO, hex(c));
            }
        }
    }
    if let Some(p) = drop {
        // Above the first line it sits a little higher, clear of the name line.
        // A place past the shown inserts (after the hidden ones) shows under the "N more" line.
        let p = inserts::marker_index(lines, p);
        let ly = if p == 0 { y0 - 2.0 } else { inserts::place_line_y(y0, lines, p) };
        window.paint_quad(fill(rect(ox + inserts::X + indent, y + ly, inserts::w() - indent, 1.0), hex(theme::ACCENT)));
    }
}

/// The "+" words; `lit` while a plug-in picked in the browser goes at this chain's end (Leo 2026-12-10, "what is this
/// blue lines fix em": the waiting pick drew a bare accent line under the last insert, which read as a stray mark).
fn plus_words(window: &mut Window, cx: &mut App, name: &str, r: (f32, f32, f32, f32), ty: f32, lit: bool) {
    if lit {
        let w = (text_width(window, name, T_XS) + 12.0).min(r.2);
        boxed(window, (r.0, r.1, w, inserts::H), hex(theme::ACCENT_WASH));
    }
    text(window, cx, name, r.0 + 6.0, ty, T_XS, hex(if lit { theme::FG } else { theme::FG_3 }));
}

/// What a header needs from the overlay beyond the track.
pub(super) struct HeadIn<'a> {
    pub head: &'a hd::Head,
    pub vol: f64, pub pan: f64,
    pub meter: crate::kit::meter::Levels,
    pub inserts: &'a [Line], pub tail: &'a [Line],
    /// The automation pickers under the name (the lane frame and its mode's word).
    pub auto: Option<(&'a lanes::paint::RowFrame, &'a str)>,
    /// Where a dragged insert would land (a 1 px accent line).
    pub drop: Option<usize>,
    /// A plug-in picked in the browser goes at the chain's end: the "+" words are lit.
    pub pick_end: bool,
    /// The insert a plug-in picked in the browser will replace (Swap… waiting).
    pub swap: Option<&'a str>,
    pub takes_open: bool,
    /// A group: whether it is open (its members' rows show).
    pub group_open: bool,
    /// The track's chat: its messages and whether one is new to this person.
    pub chat: (usize, bool),
    /// MIDI Map Mode while it is on (midimap_link::Marks).
    pub map: Option<&'a crate::midimap_link::Marks>,
    /// Its volume (false) or pan (true) box is picked: the ring (13a).
    pub picked: Option<bool>,
    /// Its volume and pan follow a lane now: their words in the accent (motion rec 23).
    pub automated: (bool, bool),
    /// Volume's and pan's boxes washing after an agent set them (motion rec 25): who, strength.
    pub washes: [Option<(String, f32)>; 2],
}

/// MIDI Map Mode over a header's mappable boxes (Live's): each tinted in the accent, the picked one framed, a mapped
/// one covered with its words ("1/CC 7") so its own word never shows through.
fn map_marks(window: &mut Window, cx: &mut App, m: &crate::midimap_link::Marks, ox: f32, y: f32, boxes: &[((f32, f32, f32, f32), String)]) {
    for (r, key) in boxes {
        let Some((picked, text)) = m.of(key) else { continue };
        let b = at(ox, y, *r);
        if text.is_some() { boxed(window, b, hex(theme::FILL_3_SOLID)); }
        boxed(window, b, hex(if picked || m.lit(key) { theme::ACCENT_STRONG } else { theme::ACCENT_PICK })); // lit: a controller moved it (rec 11)
        if picked { framed(window, b, hex(theme::ACCENT)); }
        if let Some(t) = text { centered(window, cx, t, b, T_MICRO, hex(theme::FG)); }
    }
}

/// The chat button (rec 3 of the agent chat page): the chat glyph alone (Leo 2026-12-02, "i dont like number here, just
/// maybe icon change"): an outline while the track has no messages, filled once it has some, filled in the accent
/// while one is new to you. Always drawn, in the same place.
pub(super) fn chat_button(window: &mut Window, _cx: &mut App, r: (f32, f32, f32, f32), count: usize, new: bool) {
    boxed(window, r, hex(theme::FILL_3_SOLID));
    let ink = hex(if new { theme::ACCENT } else if count > 0 { theme::FG } else { theme::FG_2 });
    // The bubble: a rounded box with a tail, 10 x 7, centred.
    let (gx, gy) = (r.0 + (r.2 - 10.0) / 2.0, r.1 + (r.3 - 9.0) / 2.0);
    let fill_in = if count > 0 { ink } else { transparent_black() };
    window.paint_quad(quad(rect(gx, gy, 10.0, 7.0), Corners::all(px(theme::R2)), fill_in, Edges::all(px(theme::LINE_W)), ink, BorderStyle::default()));
    let mut tail = gpui::PathBuilder::fill();
    tail.move_to(point(px(gx + 2.0), px(gy + 6.5)));
    tail.line_to(point(px(gx + 5.0), px(gy + 6.5)));
    tail.line_to(point(px(gx + 2.0), px(gy + 9.0)));
    tail.close();
    if let Ok(p) = tail.build() { window.paint_path(p, ink); }
}

/// A track's header whose top-left is (ox, y), `h` tall; returns what it laid out.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_track(window: &mut Window, cx: &mut App, t: &project::Track, i: &HeadIn, ox: f32, y: f32, h: f32) -> Painted {
    let head = i.head;
    // Selected: a step lighter, as Live's (Leo 2026-12-03, "selecting track should be more visible").
    window.paint_quad(fill(rect(ox, y, header_w(), h), hex(if head.sel { theme::FILL_2_TWICE_SOLID } else { theme::FILL_2_SOLID })));
    // Members sit indented under their group, a line in each group's color down their left (Logic's stacks).
    for (k, c) in head.groups.iter().enumerate() {
        window.paint_quad(fill(rect(ox + k as f32 * 12.0 + 4.0, y, 1.0, h), hex(*c)));
    }
    let indent = head.groups.len() as f32 * 12.0;
    let (sx, sy, sw) = hd::STRIP;
    boxed(window, (ox + indent + sx, y + sy, sw, (h - 2.0 * sy).max(0.0)), hex(t.color));
    let body = indent + hd::BODY_X;
    // A group: the arrow before its name opens or closes it. A track with takes: the arrow shows or hides them.
    let folds = u32::from(t.group) + u32::from(!t.lanes.is_empty());
    if t.group { chevron(window, ox + body + 8.0, y + hd::NAME_DY.0 + 9.0, i.group_open, hex(theme::FG_2)); }
    if !t.lanes.is_empty() { chevron(window, ox + body + 8.0 + if t.group { 20.0 } else { 0.0 }, y + hd::NAME_DY.0 + 9.0, i.takes_open, hex(theme::FG_2)); }
    let name_x = hd::name_x(head.groups.len() as u32, folds);
    // The name: 12 px Medium on one line, cut with "…" where it meets its chips (Live, Bitwig, Logic: a long name never
    // moves the chips, automation or inserts; Leo 2026-12-03, "do not change panel bc of text"). The info bar names it whole.
    let right = hd::chat().0 - 4.0;
    let tags = head.tags();
    let widths: Vec<f32> = tags.iter().map(|(_, l)| text_width(window, l, T_MICRO).ceil() + 12.0).collect();
    let chips_w: f32 = widths.iter().map(|w| w + 4.0).sum();
    // The chips sit on the name's line when they leave the name room enough, else on the line under it: decided by
    // the chips alone, never by how long the name is.
    let inline = chips_w <= right - name_x - hd::NAME_MIN_W;
    let room = if inline { right - name_x - chips_w } else { right - name_x };
    let shown = crate::kit::glyph::ellipsize(&t.name, room.max(0.0), |s| text_width(window, s, T_XS));
    let dim = head.mute || head.off;
    text(window, cx, &shown, ox + name_x, y + hd::NAME_DY.0 + 1.0, T_XS, hex(if dim { theme::FG_3 } else { theme::FG }));
    let name_w = text_width(window, &shown, T_XS);
    let (x0, line_dy) = if inline { (name_x + name_w, hd::NAME_DY.0) } else { (name_x - 4.0, hd::NAME_DY.0 + hd::NAME_DY.1 + 2.0) };
    let chips = hd::chips_by(&tags, x0, line_dy, name_x, &|l| tags.iter().position(|(_, x)| x == l).map_or_else(|| hd::chip_w(l), |i| widths[i]));
    for ((tag, label), (_, cx0, cy, w)) in tags.iter().zip(&chips) {
        boxed(window, (ox + cx0, y + cy, *w, hd::CHIP_H), hex(theme::FILL_3));
        let c = if matches!(tag, hd::Tag::Inactive) { theme::FG_2 } else { theme::FG };
        text(window, cx, label, ox + cx0 + 6.0, y + cy + (hd::CHIP_H - T_MICRO - 4.0) / 2.0, T_MICRO, hex(c));
    }
    let name_h = hd::name_h(&chips, 1);
    chat_button(window, cx, at(ox, y, hd::chat()), i.chat.0, i.chat.1);
    // Automation on the track (A): what it shows and the mode, on the line under the name; the rows under move down one.
    let extra = name_h - hd::NAME_DY.1;
    if let Some((r, mode)) = i.auto { lanes::paint::picker(window, cx, r, mode, ox + indent, y + extra); }
    // Live's routing choosers: Output, then Input on a tall track.
    let io = hd::io(head, name_h, h, i.auto.is_some());
    if let (Some(d), Some(v)) = (io.out, &head.output) { io_box(window, cx, at(ox, y, hd::io_rect(indent, d)), "Out", v, head.off || v == "Main"); }
    // The take chooser (Leo 2026-12-04, "put takes same as out, with selector"): the take that plays, the menu picks.
    if let (Some(d), Some(v)) = (io.take, &head.take) { io_box(window, cx, at(ox, y, hd::io_rect(indent, d)), "Take", v, head.off); }
    if let (Some(d), Some(v)) = (io.inp, &head.input) { io_box(window, cx, at(ox, y, hd::io_rect(indent, d)), "In", v, head.off); }
    let y0 = io.y0;
    // The plug-ins: one per line on a tall track (with the lines after them, but not Output and Input, which have
    // their choosers), else on one line when it fits.
    let tail: Vec<Line> = i.tail.iter().filter(|l| !matches!(l.unit.as_str(), "to" | "from")).cloned().collect();
    let (lines, xs) = if let Some(st) = head.status.as_ref().filter(|_| !hd::tall(h) && y0 + inserts::H <= h - hd::TOP) {
        // The status slot (pick 12): the line takes the plug-ins' place, as a card's status takes its sound row.
        let room = hd::body_r() - hd::BODY_X - indent;
        let shown = crate::kit::glyph::ellipsize(st, room.max(0.0), |s| text_width(window, s, T_MICRO));
        text(window, cx, &shown, ox + hd::BODY_X + indent, y + y0 + (inserts::H - T_MICRO - 4.0) / 2.0, T_MICRO, hex(theme::FG_2));
        (vec![], vec![])
    } else if hd::tall(h) {
        let lines = inserts::fit(i.inserts, &tail, inserts::room(h - hd::TOP, y0), true, head.vca);
        paint_lines(window, cx, &lines, ox, y, y0, indent, head.off, i.drop, i.swap, i.pick_end);
        (lines, vec![])
    } else if y0 + inserts::H <= h - hd::TOP {
        let (lines, xs) = across(window, i.inserts, hd::BODY_X + indent, hd::body_r(), head.vca, i.pick_end);
        paint_across(window, cx, &lines, &xs, ox, y, y0, head.off, i.drop, i.swap, i.pick_end);
        (lines, xs)
    } else { (vec![], vec![]) };
    // Right: Live's grid, the number, S and Record Enable over the volume and pan boxes.
    number_and_solo(window, cx, ox, y, &head.label, !head.mute, head.solo, head.safe, head.can_arm.then_some(head.armed), head.taking, head.cue);
    if h >= hd::BOXES_MIN_H {
        let vol = crate::mixer::values::fmt_vol(i.vol);
        value_box(window, cx, at(ox, y, hd::vol()), &vol, i.automated.0, i.picked == Some(false), vol == crate::mixer::values::DEFAULT_VOL_TEXT);
        if !head.vca {
            let pan = crate::mixer::values::fmt_pan(i.pan);
            value_box(window, cx, at(ox, y, hd::pan()), &pan, i.automated.1, i.picked == Some(true), pan == crate::mixer::values::DEFAULT_PAN_TEXT);
        }
        for (r, w) in [(hd::vol(), &i.washes[0]), (hd::pan(), &i.washes[1])] {
            if let Some((by, a)) = w { crate::app::draw::wash(window, r4(at(ox, y, r)), by, *a, theme::R1); }
        }
    }
    if let Some(m) = i.map {
        let mut boxes = vec![(hd::mute(), format!("mute:{}", t.id)), (hd::solo(), format!("solo:{}", t.id))];
        if h >= hd::BOXES_MIN_H {
            boxes.push((hd::vol(), format!("vol:{}", t.id)));
            if !head.vca { boxes.push((hd::pan(), format!("pan:{}", t.id))); }
        }
        map_marks(window, cx, m, ox, y, &boxes);
    }
    let (mx, my, mw) = hd::meter();
    crate::kit::meter::paint(window, rect(ox + mx, y + my, mw, (h - 2.0 * my).max(0.0)), i.meter);
    if let Some(by) = &head.at_work { at_work(window, cx, by, ox, y + h, indent); }
    if head.off {
        // Pro Tools' Make Inactive: the inserts and the controls at 40 % (a veil in the header's color).
        let veil = hex(theme::VEIL);
        window.paint_quad(fill(rect(ox + body, y + y0 - 1.0, hd::body_r() - body, (h - y0).max(0.0)), veil));
        window.paint_quad(fill(rect(ox + hd::mute().0, y + 2.0, header_w() - hd::mute().0 - 2.0, h - 4.0), veil));
    }
    Painted { indent, name: (name_x, name_w, name_h), chips, y0, lines, io, across: xs }
}

/// An agent at work on the track (motion rec 27): the app's wait line (kit::wait's: a third of the width, running
/// along the bottom once a pulse) in the agent's color. With Reduce Motion it stands, the whole width.
fn at_work(window: &mut Window, cx: &mut App, by: &str, ox: f32, bottom: f32, indent: f32) {
    let ink = hex(crate::app::draw::person_color(by));
    let (x0, w) = (ox + indent, header_w() - indent);
    let y = bottom - theme::LINE_W;
    if cx.reduce_motion() { window.paint_quad(fill(rect(x0, y, w, theme::LINE_W), ink)); return; }
    let t = theme::motion_clock().elapsed().as_secs_f32() % theme::M_PULSE.as_secs_f32() / theme::M_PULSE.as_secs_f32();
    window.paint_quad(fill(rect(x0 + t * 0.7 * w, y, 0.3 * w, theme::LINE_W), ink));
    window.request_animation_frame();
}

/// Main's header, as Live's Main track: the name with its loudness under it, Mono and Bypass where a track has its
/// number and S, the volume box under Mono, then the meter. Its plug-ins are in Track View (a click on the header).
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_main(window: &mut Window, cx: &mut App, i: &HeadIn, checks: (bool, bool), cue: bool, loud: Option<[f64; 4]>, ox: f32, y: f32, h: f32) -> Painted {
    window.paint_quad(fill(rect(ox, y, header_w(), h), hex(theme::FILL_2_SOLID)));
    let (sx, sy, sw) = hd::STRIP;
    boxed(window, (ox + sx, y + sy, sw, (h - 2.0 * sy).max(0.0)), hex(theme::FG));
    text(window, cx, "Main", ox + hd::BODY_X, y + hd::NAME_DY.0 + 1.0, T_XS, hex(theme::FG));
    // Its loudness on a line of its own, so the numbers show in full next to Mono and Bypass (integrated and true peak).
    // Before the engine measures anything it reads −∞ (MainChecks.tsx Loudness `short`).
    {
        let l = loud.unwrap_or([f64::NEG_INFINITY; 4]);
        let f = |v: f64| if v.is_finite() && v > -120.0 { format!("{v:.1}").replace('-', "\u{2212}") } else { "\u{2212}\u{221e}".to_string() };
        let a = format!("{} LUFS \u{b7} ", f(l[2]));
        let ly = y + hd::NAME_DY.0 + hd::NAME_DY.1 - 1.0;
        text(window, cx, &a, ox + hd::BODY_X, ly, T_MICRO, hex(theme::FG_2));
        let aw = text_width(window, &a, T_MICRO);
        text(window, cx, &format!("{} TP", f(l[3])), ox + hd::BODY_X + aw, ly, T_MICRO, hex(if l[3] > -1.0 { theme::DANGER } else { theme::FG_2 }));
    }
    if let Some((r, mode)) = i.auto { lanes::paint::picker(window, cx, r, mode, ox, y + inserts::MAIN_EXTRA); }
    let y0 = inserts::Y0 + inserts::MAIN_EXTRA + if i.auto.is_some() { inserts::AUTO_EXTRA } else { 0.0 };
    // No plug-in lines (Leo 2026-12-03, "do same as live do"): Main's chain is in Track View, as Live's Main track.
    let lines = vec![];
    for (r, on, word) in [(hd::mono(), checks.0, "Mono"), (hd::bypass(), checks.1, "Bypass")] {
        let b = at(ox, y, r);
        // As the header's other buttons: fill-3 at rest, hover and pressed through kit::hot, words on blue ON_ACCENT
        // (improve-ui findings 1 and 3, Leo 2026-12-05 "fix it").
        boxed(window, b, hex(if on { theme::ACCENT } else { theme::FILL_3 }));
        crate::kit::hot::paint(window, b);
        centered(window, cx, word, b, T_XS, hex(if on { theme::ON_ACCENT } else { theme::FG }));
    }
    let vol = crate::mixer::values::fmt_vol(i.vol);
    value_box(window, cx, at(ox, y, hd::vol()), &vol, i.automated.0, i.picked == Some(false), vol == crate::mixer::values::DEFAULT_VOL_TEXT);
    if let Some((by, a)) = &i.washes[0] { crate::app::draw::wash(window, r4(at(ox, y, hd::vol())), by, *a, theme::R1); }
    // The Solo/Cue switch under Bypass (G1 of the cue options), as Live's Main track has it.
    crate::kit::toggle::solo_cue_switch(window, cx, r4(at(ox, y, hd::cue_switch())), cue);
    if let Some(m) = i.map { map_marks(window, cx, m, ox, y, &[(hd::vol(), "vol:master".to_string())]); }
    let (mx, my, mw) = hd::meter();
    crate::kit::meter::paint(window, rect(ox + mx, y + my, mw, (h - 2.0 * my).max(0.0)), i.meter);
    Painted { indent: 0.0, name: (hd::BODY_X, 30.0, hd::NAME_DY.1), chips: vec![], y0, lines, ..Default::default() }
}
