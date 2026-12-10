//! Words written bottom to top (CSS `writing-mode: vertical-rl` turned 180°, for folded devices and a rack's view
//! column) and the word wrapping the painters share; drawn as monochrome SVG text in the control's color. The small
//! line icons are `icon::Icon`. Also the truncation rules every one-line text follows (`Fit`, `ellipsize`,
//! `ellipsize_middle`; design-system.md rule 7).
use super::theme;
use gpui::{App, Bounds, Hsla, IntoElement, Pixels, Styled, TransformationMatrix, Window};

/// The truncation rules (Leo 2026-12-07, "consistent truncation everywhere, like Live"), for words in a box that may
/// be too narrow for them. Words never show cut at a box's edge (the `looks` check of `shots` names any that do):
/// - a name a person typed or a plug-in gave (track, clip, plug-in, preset, parameter, a choice a knob shows, a
///   project, a person) keeps its start and ends in "…": `name_line`, `glyph::ellipsize` in painters;
/// - a file or folder keeps its start and its end (the take number, the extension) and loses its middle:
///   `path_line`, `ellipsize_middle`;
/// - a number never loses digits (`value_line` never shrinks): the box makes room for it, as Live's values do;
/// - the app's own words (buttons, headings, menus) get their room or wrap to two lines between words (`wrap_two`);
/// - the whole text is in the info bar while the pointer is over it (Live's Info View; no hover-only tooltips).
/// Centered words follow the same rules: GPUI cuts them before it centers what is left.
pub trait Fit: Styled + Sized {
    /// A name on one line, cut at its end with "…" when it doesn't fit.
    fn name_line(self) -> Self { self.min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis() }
    /// A name in at most `lines` lines between words, the last ending in "…" when it doesn't fit.
    fn name_lines(self, lines: usize) -> Self { self.min_w_0().line_clamp(lines).text_ellipsis() }
    /// A file or folder name on one line, its middle cut with "…" ("Vocal Take…03.wav").
    fn path_line(self) -> Self { self.min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis_middle() }
    /// A number (and its unit) on one line that never shrinks: its box grows instead.
    fn value_line(self) -> Self { self.flex_none().whitespace_nowrap() }
}
impl<T: Styled> Fit for T {}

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

/// `s` on one line of at most `room` px: whole when it fits, else its middle cut with "…" so its start and end stay
/// (files and folders: "Vocal Take…03.wav"). The full name is in the info bar.
pub fn ellipsize_middle(s: &str, room: f32, mut width: impl FnMut(&str) -> f32) -> String {
    if width(s) <= room { return s.to_string(); }
    let chars: Vec<char> = s.chars().collect();
    // The most letters that fit, a little more from the start than the end.
    let piece = |n: usize| -> String {
        let tail = n / 2;
        let head = n - tail;
        let a: String = chars[..head].iter().collect();
        let b: String = chars[chars.len() - tail..].iter().collect();
        format!("{}\u{2026}{}", a.trim_end(), b.trim_start())
    };
    let (mut lo, mut hi) = (0usize, chars.len() - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(&piece(mid)) <= room { lo = mid; } else { hi = mid - 1; }
    }
    piece(lo)
}

/// Whether `s` reads as a number with maybe a unit ("−12.5 dB", "1250 ms", "35 %", "−∞ dB"), not a choice's name.
pub fn is_number(s: &str) -> bool {
    let t = s.trim_start_matches(['-', '\u{2212}', '+']);
    t.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '\u{221e}') || t.starts_with("inf")
}

/// Whether `s` reads as a file's name ("Felt Piano Layer 3.wav"): it ends in a short extension and isn't a number.
pub fn is_file(s: &str) -> bool {
    !is_number(s) && s.rsplit_once('.').is_some_and(|(a, e)| !a.is_empty() && (2..=4).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()) && e.chars().any(|c| c.is_ascii_alphabetic()))
}

/// A number with its unit in at most `room` px, its digits never cut (the truncation rules): whole when it fits, else
/// without its unit ("12500.0"), with fewer decimals ("12500"), in thousands ("12.5k"), and only then cut with "…".
/// Words that aren't a number are cut at their end (`ellipsize`).
pub fn fit_value(s: &str, room: f32, mut width: impl FnMut(&str) -> f32) -> String {
    if width(s) <= room { return s.to_string(); }
    if !is_number(s) { return ellipsize(s, room, width); }
    let end = s.char_indices().find(|&(i, c)| i > 0 && !(c.is_ascii_digit() || c == '.' || c == ',' || c == '\u{221e}')).map_or(s.len(), |x| x.0);
    let num = &s[..end];
    let mut tries: Vec<String> = vec![num.to_string()];
    let (sign, digits) = num.split_at(num.char_indices().find(|c| c.1.is_ascii_digit() || c.1 == '.').map_or(0, |c| c.0));
    if let Ok(v) = digits.replace(',', "").parse::<f64>() {
        let dec = digits.split('.').nth(1).map_or(0, str::len);
        for d in (0..dec).rev() { tries.push(format!("{sign}{v:.d$}")); }
        if v >= 1000.0 {
            let k = v / 1000.0;
            tries.push(format!("{sign}{}k", if k < 100.0 { format!("{k:.1}").trim_end_matches(".0").to_string() } else { format!("{k:.0}") }));
        }
    }
    tries.iter().find(|t| width(t) <= room).cloned().unwrap_or_else(|| ellipsize(tries.last().unwrap(), room, width))
}

/// One line of words that fills its parent's width (`lead` tall), shortened as it is drawn by the truncation rules:
/// a number by `fit_value`, a name by `ellipsize`, a file by `ellipsize_middle`. For words whose room is only known
/// when drawn and that a div can't shorten the right way (a number that must keep its digits).
pub fn line(s: impl Into<String>, size: f32, lead: f32, color: Hsla, center: bool) -> gpui::AnyElement {
    let s: String = s.into();
    gpui::canvas(|_, _, _| (), move |b, _, window, cx| {
        let shape = |window: &mut Window, t: &str| {
            let run = gpui::TextRun { len: t.len(), font: theme::ui_font(), color, background_color: None, underline: None, strikethrough: None };
            window.text_system().shape_line(t.to_string().into(), gpui::px(size), &[run], None)
        };
        let room = f32::from(b.size.width);
        let shown = if is_file(&s) { ellipsize_middle(&s, room, |t| f32::from(shape(window, t).width)) }
            else { fit_value(&s, room, |t| f32::from(shape(window, t).width)) };
        let l = shape(window, &shown);
        let x = if center { f32::from(b.origin.x) + (room - f32::from(l.width)) / 2.0 } else { f32::from(b.origin.x) };
        l.paint(gpui::point(gpui::px(x), b.origin.y), gpui::px(lead), gpui::TextAlign::Left, None, window, cx).ok();
    }).w_full().h(gpui::px(lead)).into_any_element()
}

/// Words written bottom to top in `b`, one column per line from the left, `size` px, Regular, in `color`. The
/// lines start at the bottom of the box.
pub fn paint_vertical(window: &mut Window, cx: &mut App, b: Bounds<Pixels>, lines: &[String], size: f32, lead: f32, color: Hsla) {
    if lines.is_empty() { return; }
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let family = esc(&format!("{}, sans-serif", theme::font_family())); // Inter, served to GPUI's SVG text by icon::Assets
    let weight = 400; // one weight (Leo 2026-12-04, "no bold")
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
    fn numbers_keep_their_digits() {
        let w = |t: &str| t.chars().count() as f32 * 6.0;
        assert_eq!(fit_value("\u{2212}12.5 dB", 60.0, w), "\u{2212}12.5 dB");
        assert_eq!(fit_value("\u{2212}12.5 dB", 40.0, w), "\u{2212}12.5", "the unit goes first");
        assert_eq!(fit_value("12500.0 Hz", 36.0, w), "12500", "then the decimals");
        assert_eq!(fit_value("125000.0 Hz", 30.0, w), "125k", "then thousands");
        assert_eq!(fit_value("Sounds From The Next Room", 60.0, w), "Sounds Fr\u{2026}", "a name ends in an ellipsis");
        assert!(is_number("\u{2212}\u{221e} dB") && is_number("35 %") && !is_number("Off") && !is_number("A"));
        assert!(is_file("Felt Piano Layer 3.wav") && !is_file("12.5 dB") && !is_file("v2.0") && !is_file("Mr. Big"));
    }

    #[test]
    fn files_lose_their_middle() {
        let w = |t: &str| t.chars().count() as f32 * 6.0;
        assert_eq!(ellipsize_middle("Kick.wav", 60.0, w), "Kick.wav");
        let s = ellipsize_middle("Vocal Take 2026-12-07 03.wav", 84.0, w);
        assert!(s.starts_with("Vocal") && s.ends_with("03.wav") && s.contains('\u{2026}'), "{s}");
        assert!(w(&s) <= 84.0, "{s}");
        assert_eq!(ellipsize_middle("Kick drum", 3.0, w), "\u{2026}");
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
