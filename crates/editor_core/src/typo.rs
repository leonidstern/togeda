//! Numbers as type (Leo 2026-12-03, "do apple tricks for fonts and numbers"): a number's sign is a true minus sign
//! (U+2212, as wide as the plus and the digits in Inter's tabular figures), never the hyphen, so "−6.0" and "+1.5"
//! line up and read as numbers. The kit's text shows every digit tabular (kit/theme.rs `features`).

/// The minus sign.
pub const MINUS: char = '\u{2212}';

/// `v` to `places` decimals with its sign: "+1.5", "−6.0", "0.0" (no sign once it rounds to zero).
pub fn signed(v: f64, places: usize) -> String {
    let s = format!("{:.*}", places, v.abs());
    if s.chars().all(|c| c == '0' || c == '.') { s } else if v < 0.0 { format!("{MINUS}{s}") } else { format!("+{s}") }
}

/// `s` with each hyphen that stands for a minus (before a digit, a point or ∞, and not inside a word: "−6.0 dB",
/// but "Low-pass", "Track-2" and "2026-12-03" keep theirs) made a minus sign.
pub fn minus(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    cs.iter().enumerate().map(|(i, &c)| {
        let next = cs.get(i + 1).is_some_and(|n| n.is_ascii_digit() || *n == '.' || *n == '∞');
        let after_word = i > 0 && cs[i - 1].is_alphanumeric();
        if c == '-' && next && !after_word { MINUS } else { c }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signed_number_takes_a_true_minus_and_a_plus() {
        assert_eq!((signed(-6.0, 1), signed(1.5, 1), signed(0.0, 1), signed(-0.04, 1)), ("−6.0".into(), "+1.5".into(), "0.0".into(), "0.0".into()));
        assert_eq!(signed(-25.0, 0), "−25");
    }

    #[test]
    fn only_a_hyphen_before_a_number_becomes_a_minus() {
        assert_eq!(minus("-6.0 dB, -∞, -.5"), "−6.0 dB, −∞, −.5");
        assert_eq!(minus("Low-pass Track-2 2026-12-03 Re-amp"), "Low-pass Track-2 2026-12-03 Re-amp");
        assert_eq!(minus("Gain (-3.0)"), "Gain (−3.0)");
    }
}
