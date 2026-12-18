//! The mixer's numbers as the page shows them (web/src/arrange/values.ts (deleted with the web editor), ui/Session.tsx): the fader law (-60 dB is
//! off, 0 dB at 80 % of the travel, +6 dB at the top), volume and pan text, and the send knob's travel.

pub const VOL_MIN: f64 = -60.0;
pub const VOL_MAX: f64 = 6.0;
pub const SEND_OFF_DB: f64 = -200.0;
/// Default volume and pan text (0.0 dB and center), drawn fainter than changed values.
pub const DEFAULT_VOL_TEXT: &str = "0.0";
pub const DEFAULT_PAN_TEXT: &str = "C";

pub use project::fader::{db_to_pos, pos_to_db};
/// "−∞", "0.0", "+1.5", "−6.0" (true minus signs).
pub fn fmt_vol(db: f64) -> String {
    if db <= -60.0 { return "−∞".into(); }
    let s = if db > 0.0 { "+" } else if db < 0.0 { "−" } else { "" };
    let a = (db.abs() * 10.0).round() / 10.0;
    if a == 0.0 { DEFAULT_VOL_TEXT.into() } else { format!("{s}{a:.1}") }
}
/// "C", "L25", "R50".
pub fn fmt_pan(p: f64) -> String {
    if p.abs() < 0.005 { DEFAULT_PAN_TEXT.into() } else { format!("{}{}", if p < 0.0 { "L" } else { "R" }, (p.abs() * 50.0).round()) }
}
/// A typed volume: "-6", "−6.0", "-6 dB", "-inf" (off). None when it isn't a number (Session.tsx parseVol).
pub fn parse_vol(s: &str) -> Option<f64> {
    let t = s.trim().replace('−', "-");
    let t = t.trim_end_matches(['b', 'B', 'd', 'D']).trim();
    if t.contains('∞') || t.trim_start_matches('-').eq_ignore_ascii_case("inf") { return Some(VOL_MIN); }
    t.parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n.clamp(VOL_MIN, VOL_MAX))
}
/// A typed pan: "C", "0", "L20", "20L", "R 10" (Session.tsx parsePan).
pub fn parse_pan(s: &str) -> Option<f64> {
    let t = s.trim().to_uppercase().replace(' ', "");
    if t == "C" || t == "0" { return Some(0.0); }
    let (side, n) = match t.strip_prefix('L').or_else(|| t.strip_suffix('L')) {
        Some(n) => (-1.0, n),
        None => (1.0, t.strip_prefix('R').or_else(|| t.strip_suffix('R'))?),
    };
    n.parse::<u32>().ok().map(|n| (side * n as f64 / 50.0).clamp(-1.0, 1.0))
}
/// The volume and pan boxes' drags and wheel (ScrubField): a pixel up moves the volume 0.5 dB (Shift 0.1) and the pan
/// 0.01; a wheel notch 1 dB (Shift 0.1) or 0.04 (Shift 0.02).
pub fn scrub(pan: bool, v0: f64, dy_up: f64, fine: bool) -> f64 {
    if pan { (v0 + dy_up * if fine { 0.005 } else { 0.01 }).clamp(-1.0, 1.0) } else { (v0 + dy_up * if fine { 0.1 } else { 0.5 }).clamp(VOL_MIN, VOL_MAX) }
}
/// Whether a pointer moved (`dx`, `dy` points from the press) is still a click on a volume or pan box: under 3 points
/// every way. A drag sideways is a drag too (it changes nothing), never a click that opens the box for typing.
pub fn knob_still(dx: f32, dy: f32) -> bool { dx.abs() < 3.0 && dy.abs() < 3.0 }
pub fn notch(pan: bool, v0: f64, up: bool, fine: bool) -> f64 {
    let d = if pan { if fine { 0.02 } else { 0.04 } } else if fine { 0.1 } else { 1.0 };
    let v = v0 + if up { d } else { -d };
    if pan { v.clamp(-1.0, 1.0) } else { ((v * 10.0).round() / 10.0).clamp(VOL_MIN, VOL_MAX) }
}
/// Send knob travel 0..1 is the fader law's -inf..0 dB part.
pub fn send_to_knob(db: f64) -> f64 { db_to_pos(db.min(0.0)) / 0.8 }
pub fn knob_to_send(v: f64) -> f64 { if v <= 0.001 { SEND_OFF_DB } else { pos_to_db(v.min(1.0) * 0.8) } }
/// A return's letter: A, B, C, D.
pub fn return_letter(i: usize) -> String { char::from(b'A' + (i as u8 % 26)).to_string() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_sideways_drag_on_a_volume_box_is_a_drag_not_a_click() {
        assert!(knob_still(2.0, -2.0));
        assert!(!knob_still(300.0, 0.0), "sideways");
        assert!(!knob_still(0.0, -3.0), "up");
    }
    #[test]
    fn law_and_text() {
        assert_eq!(db_to_pos(0.0), 0.8);
        assert_eq!(db_to_pos(6.0), 1.0);
        assert!((pos_to_db(db_to_pos(-12.0)) + 12.0).abs() < 1e-9);
        assert_eq!(fmt_vol(-60.0), "−∞");
        assert_eq!(fmt_vol(1.25), "+1.3");
        assert_eq!(fmt_vol(-6.0), "−6.0");
        assert_eq!(fmt_vol(0.0), DEFAULT_VOL_TEXT);
        assert_eq!(DEFAULT_VOL_TEXT, "0.0");
        assert_eq!(fmt_pan(-0.5), "L25");
        assert_eq!(fmt_pan(0.0), DEFAULT_PAN_TEXT);
        assert_eq!(DEFAULT_PAN_TEXT, "C");
        assert_eq!(knob_to_send(0.0), SEND_OFF_DB);
        assert!((knob_to_send(send_to_knob(-10.0)) + 10.0).abs() < 1e-9);
        assert_eq!(return_letter(1), "B");
        assert_eq!(parse_vol("−6.0"), Some(-6.0));
        assert_eq!(parse_vol("-3 dB"), Some(-3.0));
        assert_eq!(parse_vol("-inf"), Some(-60.0));
        assert_eq!(parse_vol("loud"), None);
        assert_eq!(parse_pan("L25"), Some(-0.5));
        assert_eq!(parse_pan("50r"), Some(1.0));
        assert_eq!(parse_pan("c"), Some(0.0));
        assert_eq!(parse_pan("x"), None);
        assert_eq!(scrub(false, 0.0, 10.0, false), 5.0);
        assert_eq!(scrub(true, 0.0, -200.0, false), -1.0);
        assert_eq!(notch(false, -6.0, true, false), -5.0);
    }
}
