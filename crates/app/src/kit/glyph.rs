//! Small line icons and words written bottom to top, drawn as monochrome SVG in the control's text color (web
//! ui/Icon.tsx: a 16 px box with the drawing centered by its own bounds, a 1 px line). The glyph bodies are the web's,
//! so a card's chevron, swap arrows, ··· and save arrow look as they did there. `vertical` writes a name bottom to top
//! (CSS `writing-mode: vertical-rl` turned 180°), for folded devices and a rack's view column.
use super::theme;
use gpui::{App, Bounds, Hsla, Pixels, TransformationMatrix, Window, canvas, prelude::*, px};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph { Chevron, Swap, Dots, Info, Save, Plus }

/// The drawing (in px, any origin), its center, and whether it is a line (else filled).
fn body(g: Glyph) -> (&'static str, (f32, f32), bool) {
    match g {
        Glyph::Chevron => (r#"<path d="M0 0l3 3 3-3"/>"#, (3.0, 1.5), true),
        Glyph::Swap => (r#"<path d="M10.5 5A4.6 4.6 0 0 0 2.3 3.6M1.5 7a4.6 4.6 0 0 0 8.2 1.4M2.3 1v2.6h2.6M9.7 11V8.4H7.1"/>"#, (6.0, 6.0), true),
        Glyph::Dots => (r#"<circle cx="2" cy="2" r="1.5"/><circle cx="7" cy="2" r="1.5"/><circle cx="12" cy="2" r="1.5"/>"#, (7.0, 2.0), false),
        Glyph::Info => (r#"<circle cx="6" cy="6" r="5"/><path d="M6 3.5v3M6 8.5v0.2"/>"#, (6.0, 6.0), true),
        Glyph::Save => (r#"<path d="M7 1v7.5M4 5.5l3 3 3-3M1.5 9v3.5h11V9"/>"#, (7.0, 6.75), true),
        Glyph::Plus => (r#"<path d="M8 2v12M2 8h12"/>"#, (8.0, 8.0), true),
    }
}

/// The SVG of a glyph in a `size` px box, turned `turn` degrees about its middle (a chevron at -90 points right).
pub fn svg(g: Glyph, size: f32, turn: f32) -> String {
    let (b, (cx, cy), line) = body(g);
    let (x, y, m) = (size / 2.0 - cx, size / 2.0 - cy, size / 2.0);
    let paint = if line { r##"fill="none" stroke="#000" stroke-width="1" stroke-linecap="round" stroke-linejoin="round""## } else { r##"fill="#000""## };
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}"><g transform="rotate({turn} {m} {m}) translate({x} {y})" {paint}>{b}</g></svg>"#)
}

fn paint_svg(window: &mut Window, cx: &mut App, b: Bounds<Pixels>, key: String, data: String, color: Hsla) {
    let _ = window.paint_svg(b, key.into(), Some(data.as_bytes()), TransformationMatrix::unit(), color, cx);
}

/// A glyph as an element: a `size` px box (16, as the web's), in `color`.
pub fn icon(g: Glyph, turn: f32, color: Hsla) -> impl IntoElement {
    icon_sized(g, 16.0, turn, color)
}
pub fn icon_sized(g: Glyph, size: f32, turn: f32, color: Hsla) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, window, cx| {
        paint_svg(window, cx, b, format!("togeda-glyph:{g:?}:{size}:{turn}"), svg(g, size, turn), color);
    }).size(px(size)).flex_none()
}

fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }

/// Lines of `s` that fit `room` px when written bottom to top, breaking between words (a word too long for a line keeps
/// its line). `width` measures a piece of text.
pub fn wrap(s: &str, room: f32, mut width: impl FnMut(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for w in s.split_whitespace() {
        match lines.last_mut() {
            Some(l) if width(&format!("{l} {w}")) <= room => { l.push(' '); l.push_str(w); }
            _ => lines.push(w.to_string()),
        }
    }
    lines
}

/// Words written bottom to top in `b`, one column per line from the left, `size` px, `medium` weight, in `color`. The
/// lines start at the bottom of the box.
pub fn paint_vertical(window: &mut Window, cx: &mut App, b: Bounds<Pixels>, lines: &[String], size: f32, lead: f32, medium: bool, color: Hsla) {
    if lines.is_empty() { return; }
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let family = esc(&format!("{}, sans-serif", theme::font_family())); // Inter, served to GPUI's SVG text by icon::Assets
    let weight = if medium { 500 } else { 400 };
    let mut texts = String::new();
    for (i, l) in lines.iter().enumerate() {
        // Each column's baseline sits a little right of the middle of its line, as text in a 16 px line does.
        let x = lead * i as f32 + lead * 0.5 + size * 0.36;
        texts.push_str(&format!(r#"<text transform="translate({x} {h}) rotate(-90)">{}</text>"#, esc(l)));
    }
    let data = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><g font-family="{family}" font-size="{size}" font-weight="{weight}" fill="#000">{texts}</g></svg>"##);
    paint_svg(window, cx, b, format!("togeda-vtext:{w}x{h}:{size}:{weight}:{}", lines.join("\u{1}")), data, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_wrap_between_words() {
        let w = |s: &str| s.len() as f32 * 6.0;
        assert_eq!(wrap("Valhalla Vintage Verb", 60.0, w), ["Valhalla", "Vintage", "Verb"]);
        assert_eq!(wrap("Test Gain", 120.0, w), ["Test Gain"]);
        assert!(svg(Glyph::Chevron, 16.0, -90.0).contains("rotate(-90 8 8)"));
    }
}
