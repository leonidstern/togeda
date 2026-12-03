//! The track headers and Main's as the web lays them out (Headers.tsx TrackRow and MasterRow, Inserts.tsx, Session.tsx's
//! compact controls): the color strip, the name (two lines at most) with its chips and Record Enable, the inserts one per
//! line with "+ Add Plug-in" and the lines after them, and on the right the number and S over the "0.0" and "C" boxes,
//! then the meter. A child of draw.rs, so it uses the painter's helpers. What it laid out goes into `Data::painted` for
//! the hit tests.
use super::*;
use crate::header::{self as hd, Painted};
use crate::inserts::{self, Kind, Line};
use crate::kit::theme::T_MICRO;

fn r4(r: (f32, f32, f32, f32)) -> Bounds<Pixels> { rect(r.0, r.1, r.2, r.3) }
fn boxed(window: &mut Window, r: (f32, f32, f32, f32), color: Hsla) {
    window.paint_quad(quad(r4(r), Corners::all(px(theme::R1)), color, Edges::default(), transparent_black(), BorderStyle::default()));
}
/// A 1 px frame inside `r` (the web's inset box-shadow).
fn framed(window: &mut Window, r: (f32, f32, f32, f32), color: Hsla) {
    window.paint_quad(quad(r4(r), Corners::all(px(theme::R1)), transparent_black(), Edges::all(px(theme::LINE_W)), color, BorderStyle::default()));
}
/// Medium-weight text (names and the compact controls' words).
pub(super) fn text_m(window: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, sz: f32, color: Hsla) {
    if s.is_empty() { return; }
    let mut font = text_font();
    font.weight = gpui::FontWeight::MEDIUM;
    let run = TextRun { len: s.len(), font, color, background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(s.to_string().into(), px(sz), &[run], None);
    line.paint(point(px(x), px(y)), px(sz + 4.0), TextAlign::Left, None, window, cx).ok();
}
fn width_m(window: &mut Window, s: &str, sz: f32) -> f32 {
    if s.is_empty() { return 0.0; }
    let mut font = text_font();
    font.weight = gpui::FontWeight::MEDIUM;
    let run = TextRun { len: s.len(), font, color: hex(0), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(s.to_string().into(), px(sz), &[run], None).width)
}
/// Words centered in a box.
fn centered(window: &mut Window, cx: &mut App, s: &str, r: (f32, f32, f32, f32), sz: f32, color: Hsla, medium: bool) {
    let w = if medium { width_m(window, s, sz) } else { text_width(window, s, sz) };
    let (x, y) = (r.0 + (r.2 - w) / 2.0, r.1 + (r.3 - sz - 4.0) / 2.0);
    if medium { text_m(window, cx, s, x, y, sz, color) } else { text(window, cx, s, x, y, sz, color) }
}
fn at(ox: f32, y: f32, r: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) { (ox + r.0, y + r.1, r.2, r.3) }

/// The "0.0" or "C" box: the S button's grey (fill-3) with no frame (H6, then "this grey maybe as S", Leo 2026-12-02),
/// the value centered (accent while a lane plays it).
fn value_box(window: &mut Window, cx: &mut App, r: (f32, f32, f32, f32), s: &str, automated: bool) {
    boxed(window, r, hex(theme::FILL_3));
    // Tabular digits: the value keeps its place while a fader moves (the counter and toolbar do the same).
    if s.is_empty() { return; }
    let run = TextRun { len: s.len(), font: theme::ui_font_tnum(), color: hex(if automated { theme::ACCENT } else { theme::FG }), background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(s.to_string().into(), px(T_XS), &[run], None);
    let (x, y) = (r.0 + (r.2 - f32::from(line.width)) / 2.0, r.1 + (r.3 - T_XS - 4.0) / 2.0);
    line.paint(point(px(x), px(y)), px(T_XS + 4.0), TextAlign::Left, None, window, cx).ok();
}

/// Live's activator (the number, yellow while it plays) and S (blue while soloed for me; Solo Safe framed).
fn number_and_solo(window: &mut Window, cx: &mut App, ox: f32, y: f32, label: &str, on: bool, solo: bool, safe: bool) {
    let m = at(ox, y, hd::MUTE);
    boxed(window, m, hex(if on { theme::WARNING } else { theme::FILL_2 }));
    centered(window, cx, label, m, T_XS, hex(if on { theme::PAGE } else { theme::FG_3 }), true);
    let s = at(ox, y, hd::SOLO);
    boxed(window, s, hex(if solo { theme::ACCENT } else { theme::FILL_3 }));
    if safe { framed(window, s, hex(if solo { theme::FG } else { theme::FG_2 })); }
    centered(window, cx, "S", s, T_XS, hex(if solo { theme::WHITE } else { theme::FG }), true);
}

/// The lines under the name: inserts, "N more", the "+" and the lines after them (Inserts.tsx). `drop` is where a
/// dragged insert would go. H6 (Leo 2026-12-02, "too much black lines in track header"): an insert is a light fill-1
/// row (still a slot to drag), the "+" plain words, no frames or black inside the header.
pub(super) fn paint_lines(window: &mut Window, cx: &mut App, lines: &[Line], ox: f32, y: f32, y0: f32, indent: f32, track_off: bool, drop: Option<usize>) {
    for (i, l) in lines.iter().enumerate() {
        let r = inserts::rect(ox, y, y0, lines, i, indent);
        let ty = r.1 + (r.3 - T_XS - 4.0) / 2.0;
        match l.kind {
            Kind::Insert => {
                boxed(window, r, hex(theme::FILL_1));
                if l.warn { boxed(window, r, hex(theme::WARNING).opacity(0.22)); }
                let dim = l.off || track_off;
                let s = (r.0 + inserts::SQUARE_X, r.1 + (r.3 - inserts::SQUARE) / 2.0, inserts::SQUARE, inserts::SQUARE);
                if l.warn { boxed(window, s, hex(theme::WARNING)) }
                else if l.off { framed(window, s, hex(theme::FG_3)) }
                else { boxed(window, s, hex(theme::ACCENT)) }
                // The tag at the right end: latency, a rack's count, or why it isn't running.
                let tag_w = match &l.tag {
                    Some(tag) => {
                        let w = text_width(window, tag, T_MICRO);
                        text(window, cx, tag, r.0 + r.2 - 6.0 - w, r.1 + (r.3 - T_MICRO - 4.0) / 2.0, T_MICRO, hex(if l.warn { theme::WARNING } else { theme::FG_3 }));
                        w + 6.0
                    }
                    None => 0.0,
                };
                // The full name: one too wide for the line wraps to a second row (`wrap_inserts`), never cut.
                let room = r.2 - inserts::NAME_X - 6.0 - tag_w;
                let color = hex(if dim { theme::FG_3 } else { theme::FG });
                if l.rows >= 2 {
                    let (a, b) = inserts::split_name(&l.name, |s| text_width(window, s, T_XS) <= room);
                    let ty0 = r.1 + (inserts::H - T_XS - 4.0) / 2.0;
                    text(window, cx, &a, r.0 + inserts::NAME_X, ty0, T_XS, color);
                    text(window, cx, &b, r.0 + inserts::NAME_X, ty0 + inserts::STEP, T_XS, color);
                } else {
                    text(window, cx, &l.name, r.0 + inserts::NAME_X, ty, T_XS, color);
                }
            }
            Kind::More => text(window, cx, &l.name, r.0 + 18.0, r.1 + (r.3 - T_MICRO - 4.0) / 2.0, T_MICRO, hex(theme::FG_2)),
            Kind::Plus => {
                text(window, cx, &l.name, r.0 + 6.0, ty, T_XS, hex(theme::FG_3));
            }
            Kind::Tail => {
                boxed(window, r, hex(theme::FILL_1));
                let c = if l.warn { theme::DANGER } else if l.off { theme::FG_3 } else { theme::FG_2 };
                text(window, cx, &l.name, r.0 + 6.0, r.1 + (r.3 - T_MICRO - 4.0) / 2.0, T_MICRO, hex(c));
            }
        }
    }
    if let Some(p) = drop {
        // Above the first line it sits a little higher, clear of the name line.
        let ly = if p == 0 { y0 - 2.0 } else { inserts::place_line_y(y0, lines, p) };
        window.paint_quad(fill(rect(ox + inserts::X + indent, y + ly, inserts::W - indent, 1.0), hex(theme::ACCENT)));
    }
}

/// The inserts with `rows` 2 where a name is wider than its line (with its tag), so it wraps instead of being cut.
fn wrap_inserts(window: &mut Window, lines: &[Line], indent: f32) -> Vec<Line> {
    lines.iter().map(|l| {
        let mut l = l.clone();
        let tag = l.tag.as_ref().map_or(0.0, |t| text_width(window, t, T_MICRO) + 6.0);
        let room = inserts::W - indent - inserts::NAME_X - 6.0 - tag;
        if l.kind == Kind::Insert && text_width(window, &l.name, T_XS) > room { l.rows = 2; }
        l
    }).collect()
}

/// What a header needs from the overlay beyond the track.
pub(super) struct HeadIn<'a> {
    pub head: &'a hd::Head,
    pub vol: f64, pub pan: f64,
    pub meter: (f32, f32),
    pub inserts: &'a [Line], pub tail: &'a [Line],
    /// The automation pickers under the name (the lane frame and its mode's word).
    pub auto: Option<(&'a lanes::paint::RowFrame, &'a str)>,
    pub drop: Option<usize>,
    pub takes_open: bool,
    /// A group: whether it is open (its members' rows show).
    pub group_open: bool,
    /// The track's chat: its messages and whether one is new to this person.
    pub chat: (usize, bool),
    /// MIDI Map Mode while it is on (midimap_link::Marks).
    pub map: Option<&'a crate::midimap_link::Marks>,
}

/// MIDI Map Mode over a header's mappable boxes (Live's): each tinted in the accent, the picked one framed, a mapped
/// one covered with its words ("1/CC 7") so its own word never shows through.
fn map_marks(window: &mut Window, cx: &mut App, m: &crate::midimap_link::Marks, ox: f32, y: f32, boxes: &[((f32, f32, f32, f32), String)]) {
    for (r, key) in boxes {
        let Some((picked, text)) = m.of(key) else { continue };
        let b = at(ox, y, *r);
        if text.is_some() { boxed(window, b, hex(theme::FILL_3_SOLID)); }
        boxed(window, b, hex(theme::ACCENT).opacity(if picked { 0.55 } else if text.is_some() { 0.35 } else { 0.25 }));
        if picked { framed(window, b, hex(theme::ACCENT)); }
        if let Some(t) = text { centered(window, cx, t, b, T_MICRO, hex(theme::FG), false); }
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
    window.paint_quad(fill(rect(ox, y, HEADER_W, h), hex(theme::FILL_2_SOLID)));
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
    // The name: 12 px Medium, wrapped to two lines between words, then the chips after it.
    let right = hd::CHAT.0 - 4.0;
    let mut font_lines = wrap2m(window, &t.name, right - name_x);
    font_lines.truncate(2);
    let dim = head.mute || head.off;
    let lead = if font_lines.len() > 1 { hd::NAME_LEAD } else { hd::NAME_DY.1 };
    for (k, l) in font_lines.iter().enumerate() {
        text_m(window, cx, l, ox + name_x, y + hd::NAME_DY.0 + 1.0 + k as f32 * lead.min(hd::NAME_LEAD), T_SM, hex(if dim { theme::FG_3 } else { theme::FG }));
    }
    let last_w = font_lines.last().map_or(0.0, |l| width_m(window, l, T_SM));
    let name_w = font_lines.iter().map(|l| width_m(window, l, T_SM)).fold(0.0, f32::max);
    let last_dy = hd::NAME_DY.0 + (font_lines.len().max(1) - 1) as f32 * hd::NAME_LEAD;
    let tags = head.tags();
    let widths: Vec<f32> = tags.iter().map(|(_, l)| text_width(window, l, T_MICRO).ceil() + 12.0).collect();
    let chips = hd::chips_by(&tags, name_x + last_w, last_dy, name_x, &|l| tags.iter().position(|(_, x)| x == l).map_or_else(|| hd::chip_w(l), |i| widths[i]));
    for ((tag, label), (_, cx0, cy, w)) in tags.iter().zip(&chips) {
        boxed(window, (ox + cx0, y + cy, *w, hd::CHIP_H), hex(theme::FILL_3));
        let c = if matches!(tag, hd::Tag::Inactive) { theme::FG_2 } else { theme::FG };
        text(window, cx, label, ox + cx0 + 6.0, y + cy + (hd::CHIP_H - T_MICRO - 4.0) / 2.0, T_MICRO, hex(c));
    }
    let name_h = hd::name_h(&chips, font_lines.len());
    // Record Enable, at the name line's end: red dot, white on red while armed.
    if head.can_arm {
        let a = at(ox, y, hd::ARM);
        boxed(window, a, hex(if head.armed { theme::DANGER } else { theme::FILL_3_SOLID }));
        let d = 8.0;
        window.paint_quad(quad(rect(a.0 + (a.2 - d) / 2.0, a.1 + (a.3 - d) / 2.0, d, d), Corners::all(theme::round(d)), hex(if head.armed { theme::WHITE } else { theme::DANGER }), Edges::default(), transparent_black(), BorderStyle::default()));
    }
    chat_button(window, cx, at(ox, y, hd::CHAT), i.chat.0, i.chat.1);
    // Automation on the track (A): what it shows and the mode, on the line under the name; the inserts move down one.
    let extra = name_h - hd::NAME_DY.1;
    if let Some((r, mode)) = i.auto { lanes::paint::picker(window, cx, r, mode, ox + indent, y + extra); }
    let y0 = inserts::Y0 + extra + if i.auto.is_some() { inserts::AUTO_EXTRA } else { 0.0 };
    let lines = inserts::fit(&wrap_inserts(window, i.inserts, indent), i.tail, inserts::room(h, y0), true, head.vca);
    paint_lines(window, cx, &lines, ox, y, y0, indent, head.off, i.drop);
    // Right: the number, S, and the volume and pan boxes under them.
    number_and_solo(window, cx, ox, y, &head.label, !head.mute, head.solo, head.safe);
    if h >= hd::BOXES_MIN_H {
        value_box(window, cx, at(ox, y, hd::VOL), &crate::mixer::values::fmt_vol(i.vol), false);
        if !head.vca { value_box(window, cx, at(ox, y, hd::PAN), &crate::mixer::values::fmt_pan(i.pan), false); }
    }
    if let Some(m) = i.map {
        let mut boxes = vec![(hd::MUTE, format!("mute:{}", t.id)), (hd::SOLO, format!("solo:{}", t.id))];
        if h >= hd::BOXES_MIN_H {
            boxes.push((hd::VOL, format!("vol:{}", t.id)));
            if !head.vca { boxes.push((hd::PAN, format!("pan:{}", t.id))); }
        }
        map_marks(window, cx, m, ox, y, &boxes);
    }
    let (mx, my, mw) = hd::METER;
    crate::kit::meter::paint(window, rect(ox + mx, y + my, mw, (h - 2.0 * my).max(0.0)), i.meter);
    if head.off {
        // Pro Tools' Make Inactive: the inserts and the controls at 40 % (a veil in the header's color).
        let veil = hex(theme::FILL_2_SOLID).opacity(0.6);
        window.paint_quad(fill(rect(ox + body, y + y0 - 1.0, hd::BODY_R - body, (h - y0).max(0.0)), veil));
        window.paint_quad(fill(rect(ox + hd::MUTE.0, y + 2.0, HEADER_W - hd::MUTE.0 - 2.0, h - 4.0), veil));
    }
    Painted { indent, name: (name_x, name_w, name_h), chips, y0, lines }
}

/// Main's header (Headers.tsx MasterRow): the name with its loudness under it, Main's inserts one per line, Mono and
/// Bypass where a track has its number and S, the volume box under Mono, then the meter.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_main(window: &mut Window, cx: &mut App, i: &HeadIn, checks: (bool, bool), loud: Option<[f64; 4]>, ox: f32, y: f32, h: f32) -> Painted {
    window.paint_quad(fill(rect(ox, y, HEADER_W, h), hex(theme::FILL_1_SOLID)));
    let (sx, sy, sw) = hd::STRIP;
    boxed(window, (ox + sx, y + sy, sw, (h - 2.0 * sy).max(0.0)), hex(theme::FG));
    text_m(window, cx, "Main", ox + hd::BODY_X, y + hd::NAME_DY.0 + 1.0, T_SM, hex(theme::FG));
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
    let lines = inserts::fit(&wrap_inserts(window, i.inserts, 0.0), &[], inserts::room(h, y0), true, false);
    paint_lines(window, cx, &lines, ox, y, y0, 0.0, false, i.drop);
    for (r, on, word) in [(hd::MONO, checks.0, "Mono"), (hd::BYPASS, checks.1, "Bypass")] {
        let b = at(ox, y, r);
        boxed(window, b, hex(if on { theme::ACCENT } else { theme::FILL_2 }));
        centered(window, cx, word, b, T_XS, hex(if on { theme::WHITE } else { theme::FG }), true);
    }
    value_box(window, cx, at(ox, y, hd::VOL), &crate::mixer::values::fmt_vol(i.vol), false);
    if let Some(m) = i.map { map_marks(window, cx, m, ox, y, &[(hd::VOL, "vol:master".to_string())]); }
    let (mx, my, mw) = hd::METER;
    crate::kit::meter::paint(window, rect(ox + mx, y + my, mw, (h - 2.0 * my).max(0.0)), i.meter);
    Painted { indent: 0.0, name: (hd::BODY_X, 30.0, hd::NAME_DY.1), chips: vec![], y0, lines }
}

/// A name in at most two lines of `w` px in Medium, broken between words; a word too long for a line breaks anywhere
/// (the web's `overflow-wrap: anywhere`).
fn wrap2m(window: &mut Window, s: &str, w: f32) -> Vec<String> {
    if width_m(window, s, T_SM) <= w { return vec![s.to_string()]; }
    let words: Vec<&str> = s.split(' ').collect();
    for k in (1..words.len()).rev() {
        let a = words[..k].join(" ");
        if width_m(window, &a, T_SM) <= w { return vec![a, words[k..].join(" ")]; }
    }
    // One long word: as many letters as fit on the first line, the rest on the second.
    let chars: Vec<char> = s.chars().collect();
    let mut n = chars.len();
    while n > 1 && width_m(window, &chars[..n].iter().collect::<String>(), T_SM) > w { n -= 1; }
    vec![chars[..n].iter().collect(), chars[n..].iter().collect()]
}
