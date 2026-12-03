//! Words written bottom to top (CSS `writing-mode: vertical-rl` turned 180°, for folded devices and a rack's view
//! column) and the word wrapping the painters share; drawn as monochrome SVG text in the control's color. The small
//! line icons are `icon::Icon`.
use super::theme;
use gpui::{App, Bounds, Hsla, Pixels, TransformationMatrix, Window};

fn paint_svg(window: &mut Window, cx: &mut App, b: Bounds<Pixels>, key: String, data: String, color: Hsla) {
    let _ = window.paint_svg(b, key.into(), Some(data.as_bytes()), TransformationMatrix::unit(), color, cx);
}

fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }

/// Lines of `s` at most `room` px wide, broken between words, at most `most` lines (the last takes the rest, however
/// wide). `break_long`: a word too wide for a line breaks inside it, else it keeps a line of its own. `width` measures a
/// piece of text. The one word wrap the painters share (folded strips, clip names, notes, Session View slots).
pub fn wrap(s: &str, room: f32, most: usize, break_long: bool, mut width: impl FnMut(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for w in s.split_whitespace() {
        let last = lines.len() >= most.max(1);
        if let Some(l) = lines.last_mut() {
            if last || width(&format!("{l} {w}")) <= room { l.push(' '); l.push_str(w); continue; }
        }
        let mut rest = w.to_string();
        // A word wider than the line: as many letters as fit, the rest on the next line.
        while break_long && lines.len() + 1 < most && rest.chars().count() > 1 && width(&rest) > room {
            let mut head = String::new();
            for ch in rest.chars() {
                let mut t = head.clone();
                t.push(ch);
                if width(&t) > room && !head.is_empty() { break; }
                head = t;
            }
            rest = rest[head.len()..].to_string();
            lines.push(head);
        }
        lines.push(rest);
    }
    lines
}

/// A name in at most two lines of `w` px, broken between words (the first line as long as fits). `break_long`: a name
/// that is one word too long for a line breaks anywhere (the web's `overflow-wrap: anywhere`), else it stays whole.
pub fn wrap_two(s: &str, w: f32, break_long: bool, mut width: impl FnMut(&str) -> f32) -> Vec<String> {
    if width(s) <= w { return vec![s.to_string()]; }
    let words: Vec<&str> = s.split(' ').collect();
    for k in (1..words.len()).rev() {
        let a = words[..k].join(" ");
        if width(&a) <= w { return vec![a, words[k..].join(" ")]; }
    }
    if !break_long { return vec![s.to_string()]; }
    // One long word: as many letters as fit on the first line, the rest on the second.
    let chars: Vec<char> = s.chars().collect();
    let mut n = chars.len();
    while n > 1 && width(&chars[..n].iter().collect::<String>()) > w { n -= 1; }
    vec![chars[..n].iter().collect(), chars[n..].iter().collect()]
}

/// `s` on one line of at most `room` px: whole when it fits, else cut at the end with "…" (Live's, Bitwig's and Logic's
/// track names: the layout around a name never moves for its length, Leo 2026-12-03). The full name is in the info bar.
pub fn ellipsize(s: &str, room: f32, mut width: impl FnMut(&str) -> f32) -> String {
    if width(s) <= room { return s.to_string(); }
    let chars: Vec<char> = s.chars().collect();
    // The longest start that fits with the "…", its trailing spaces dropped ("Open Hat…", not "Open Hat …").
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>().trim_end().to_string() + "\u{2026}";
        if width(&t) <= room { lo = mid; } else { hi = mid - 1; }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_string() + "\u{2026}"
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
    fn long_names_end_in_an_ellipsis_on_one_line() {
        let w = |t: &str| t.chars().count() as f32 * 6.0;
        assert_eq!(ellipsize("Ride", 60.0, w), "Ride");
        assert_eq!(ellipsize("Open Hat 41233412213131 2312", 60.0, w), "Open Hat\u{2026}");
        assert_eq!(ellipsize("Supercalifragilistic", 60.0, w), "Supercali\u{2026}");
        assert!(w(&ellipsize("Open Hat 41233412213131 2312", 100.0, w)) <= 100.0);
        assert_eq!(ellipsize("Kick", 3.0, w), "\u{2026}");
    }

    #[test]
    fn names_wrap_between_words() {
        let w = |s: &str| s.len() as f32 * 6.0;
        assert_eq!(wrap("Valhalla Vintage Verb", 60.0, usize::MAX, false, w), ["Valhalla", "Vintage", "Verb"]);
        assert_eq!(wrap("Test Gain", 120.0, usize::MAX, false, w), ["Test Gain"]);
        assert_eq!(wrap_two("Lead Synth Pad", 70.0, false, w), ["Lead Synth", "Pad"]);
        assert_eq!(wrap_two("Supercalifragilistic", 60.0, false, w), ["Supercalifragilistic"]);
        assert_eq!(wrap_two("Supercalifragilistic", 60.0, true, w), ["Supercalif", "ragilistic"]);
    }

    #[test]
    fn the_last_line_takes_the_rest() {
        let w = |s: &str| s.len() as f32 * 6.0;
        assert_eq!(wrap("Valhalla Vintage Verb", 60.0, 2, false, w), ["Valhalla", "Vintage Verb"]);
        assert_eq!(wrap("a b", 6.0, 1, false, w), ["a b"]);
        assert!(wrap("", 60.0, 2, false, w).is_empty());
    }

    #[test]
    fn a_word_too_long_breaks_inside_it_only_when_asked() {
        let w = |s: &str| s.len() as f32 * 6.0;
        assert_eq!(wrap("Supercalifragilistic", 60.0, 3, true, w), ["Supercalif", "ragilistic"]);
        assert_eq!(wrap("Supercalifragilistic", 60.0, 3, false, w), ["Supercalifragilistic"]);
        // On the last line it stays whole (the painter cuts it at the edge).
        assert_eq!(wrap("Go Supercalifragilistic", 60.0, 2, true, w), ["Go", "Supercalifragilistic"]);
    }
}
