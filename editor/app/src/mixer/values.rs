//! The mixer's numbers as the page shows them (web/src/arrange/values.ts, ui/Session.tsx): the fader law (-60 dB is
//! off, 0 dB at 80 % of the travel, +6 dB at the top), volume and pan text, and the send knob's travel.

pub const VOL_MIN: f64 = -60.0;
pub const VOL_MAX: f64 = 6.0;
pub const SEND_OFF_DB: f64 = -200.0;

pub fn db_to_pos(db: f64) -> f64 {
    if db <= -60.0 { 0.0 } else if db >= 0.0 { 0.8 + db.min(6.0) / 6.0 * 0.2 } else { 0.8 * (1.0 + db / 60.0) }
}
pub fn pos_to_db(p: f64) -> f64 {
    if p <= 0.001 { -60.0 } else if p >= 0.8 { (p - 0.8) / 0.2 * 6.0 } else { (p / 0.8 - 1.0) * 60.0 }
}
/// "−∞", "0.0", "+1.5", "−6.0" (true minus signs).
pub fn fmt_vol(db: f64) -> String {
    if db <= -60.0 { return "−∞".into(); }
    let s = if db > 0.0 { "+" } else if db < 0.0 { "−" } else { "" };
    let a = (db.abs() * 10.0).round() / 10.0;
    if a == 0.0 { "0.0".into() } else { format!("{s}{a:.1}") }
}
/// "C", "L25", "R50".
pub fn fmt_pan(p: f64) -> String {
    if p.abs() < 0.005 { "C".into() } else { format!("{}{}", if p < 0.0 { "L" } else { "R" }, (p.abs() * 50.0).round()) }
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
    fn law_and_text() {
        assert_eq!(db_to_pos(0.0), 0.8);
        assert_eq!(db_to_pos(6.0), 1.0);
        assert!((pos_to_db(db_to_pos(-12.0)) + 12.0).abs() < 1e-9);
        assert_eq!(fmt_vol(-60.0), "−∞");
        assert_eq!(fmt_vol(1.25), "+1.3");
        assert_eq!(fmt_vol(-6.0), "−6.0");
        assert_eq!(fmt_vol(0.0), "0.0");
        assert_eq!(fmt_pan(-0.5), "L25");
        assert_eq!(fmt_pan(0.0), "C");
        assert_eq!(knob_to_send(0.0), SEND_OFF_DB);
        assert!((knob_to_send(send_to_knob(-10.0)) + 10.0).abs() < 1e-9);
        assert_eq!(return_letter(1), "B");
    }
}
