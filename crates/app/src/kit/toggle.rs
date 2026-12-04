//! The mixer's small boxes, shared by Session View strips and the arrangement's track headers (Leo 2026-10-27,
//! "match"): the activator (the track's number or return letter, lit orange while it plays, dark grey when muted;
//! it switches mute, as in Live) and S (solo, for this person only: blue when on, a ring when solo safe). Painted;
//! the owner hit-tests the same rectangle.
use super::theme;
use gpui::{App, BorderStyle, Bounds, Corners, Edges, Hsla, Pixels, TextAlign, TextRun, Window, fill, point, px, quad, transparent_black};

pub use theme::ui_font;

/// One line of text at `x, y` (top), `sz` px. `align` centers it on `x` when Center.
pub fn text(window: &mut Window, cx: &mut App, s: &str, x: f32, y: f32, sz: f32, color: Hsla, align: TextAlign, medium: bool) {
    if s.is_empty() { return; }
    let mut f = ui_font();
    if medium { f.weight = gpui::FontWeight::NORMAL; }
    let run = TextRun { len: s.len(), font: f, color, background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(s.to_string().into(), px(sz), &[run], None);
    let w = f32::from(line.width);
    let x = match align { TextAlign::Center => x - w / 2.0, TextAlign::Right => x - w, _ => x };
    line.paint(point(px(x), px(y)), px(sz + 4.0), TextAlign::Left, None, window, cx).ok();
}
/// How wide `s` is.
pub fn text_w(window: &mut Window, s: &str, sz: f32, medium: bool) -> f32 {
    if s.is_empty() { return 0.0; }
    let mut f = ui_font();
    if medium { f.weight = gpui::FontWeight::NORMAL; }
    let run = TextRun { len: s.len(), font: f, color: theme::c(theme::FG), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(s.to_string().into(), px(sz), &[run], None).width)
}

/// A filled 1 px-corner box with an optional 1 px inset ring.
pub fn boxed(window: &mut Window, b: Bounds<Pixels>, bg: Hsla, ring: Option<Hsla>) {
    window.paint_quad(quad(b, Corners::all(px(theme::R1)), bg, Edges::all(px(if ring.is_some() { 1.0 } else { 0.0 })), ring.unwrap_or(transparent_black()), BorderStyle::Solid));
}

/// The activator: `label` ("1", "A"), on = not muted.
pub fn activator(window: &mut Window, cx: &mut App, b: Bounds<Pixels>, label: &str, on: bool, disabled: bool) {
    let (bg, fg) = if on { (theme::WARNING, theme::LABEL) } else { (theme::FILL_2_TWICE_SOLID, theme::FG_3) };
    let mut bg = theme::c(bg);
    if disabled { bg.a = 0.6; }
    boxed(window, b, bg, None);
    let (x, y, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    text(window, cx, label, x + w / 2.0, y + (h - theme::T_XS - 4.0) / 2.0, theme::T_XS, theme::c(fg), TextAlign::Center, true);
}

/// S: soloed (for me) or not; `safe` draws Solo Safe's ring.
pub fn solo(window: &mut Window, cx: &mut App, b: Bounds<Pixels>, on: bool, safe: bool) {
    let (bg, fg) = if on { (theme::ACCENT, theme::ON_ACCENT) } else { (theme::FILL_3_SOLID, theme::FG) };
    let ring = safe.then(|| theme::c(if on { theme::FG } else { theme::FG_2 }));
    boxed(window, b, theme::c(bg), ring);
    let (x, y, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    text(window, cx, "S", x + w / 2.0, y + (h - theme::T_XS - 4.0) / 2.0, theme::T_XS, theme::c(fg), TextAlign::Center, true);
}

/// S in Cue mode (Leo 2026-12-04, G1 of the cue options; Live's Cue): a headphone, blue while the track is cued.
pub fn cue(window: &mut Window, cx: &mut App, b: Bounds<Pixels>, on: bool) {
    let (bg, fg) = if on { (theme::ACCENT, theme::ON_ACCENT) } else { (theme::FILL_3_SOLID, theme::FG) };
    boxed(window, b, theme::c(bg), None);
    let s = theme::P_ICON.min(f32::from(b.size.height) - 6.0).max(8.0);
    let at = point(b.origin.x + (b.size.width - px(s)) / 2.0, b.origin.y + (b.size.height - px(s)) / 2.0);
    let _ = window.paint_svg(Bounds::new(at, gpui::size(px(s), px(s))), "icons/headphones-16.svg".into(), None, gpui::TransformationMatrix::unit(), theme::c(fg), cx);
}

/// The Solo/Cue switch (Live's, on Main): two halves, "solo" and "cue", the one in use blue. Lowercase small words
/// (Leo's pick).
pub fn solo_cue_switch(window: &mut Window, cx: &mut App, b: Bounds<Pixels>, cue: bool) {
    boxed(window, b, theme::c(theme::FILL_3_SOLID), None);
    let (x, y, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let half = w / 2.0;
    let sz = if half < 28.0 { theme::T_MICRO } else { theme::T_XS }; // the arrangement's narrow switch
    for (i, (word, on)) in [("solo", !cue), ("cue", cue)].into_iter().enumerate() {
        let hx = x + i as f32 * half;
        if on { boxed(window, Bounds::new(point(px(hx), px(y)), gpui::size(px(half), px(h))), theme::c(theme::ACCENT), None); }
        text(window, cx, word, hx + half / 2.0, y + (h - sz - 4.0) / 2.0, sz, theme::c(if on { theme::ON_ACCENT } else { theme::FG_2 }), TextAlign::Center, false);
    }
}
/// Which half of the switch `x` is over: true is cue.
pub fn switch_cue_at(b_x: f32, b_w: f32, x: f32) -> bool { x >= b_x + b_w / 2.0 }

/// A launch triangle pointing right, `s` px tall, its top-left at (x, y).
pub fn tri(window: &mut Window, x: f32, y: f32, s: f32, color: Hsla) {
    let mut pb = gpui::PathBuilder::fill();
    pb.move_to(point(px(x), px(y)));
    pb.line_to(point(px(x + s * 0.85), px(y + s / 2.0)));
    pb.line_to(point(px(x), px(y + s)));
    pb.close();
    if let Ok(p) = pb.build() { window.paint_path(p, color); }
}

/// A plain fill, for callers that only need a rectangle.
pub fn rect(window: &mut Window, b: Bounds<Pixels>, color: impl theme::Tok) { window.paint_quad(fill(b, theme::c(color))); }
