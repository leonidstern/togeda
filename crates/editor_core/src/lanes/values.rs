//! A lane's numbers as the page has them (web/src/arrange/automation.ts (deleted with the web editor) toFrac, fromFrac, fmtAuto, targetName; model.ts
//! autoClamp, autoValueAt): volume in dB on the fader law, pan -1..1, a plug-in's parameter 0..1.
use crate::mixer::values::{db_to_pos, fmt_pan, fmt_vol, pos_to_db};
use project::types::AutoPt;

pub fn clamp(target: &str, v: f64) -> f64 {
    match target { "pan" => v.clamp(-1.0, 1.0), "vol" => v.clamp(-60.0, 6.0), _ => v.clamp(0.0, 1.0) }
}
/// Where a value sits in a lane: 0 at the bottom, 1 at the top.
pub fn to_frac(target: &str, v: f64) -> f64 {
    match target { "vol" => db_to_pos(v), "pan" => (v + 1.0) / 2.0, _ => v }
}
pub fn from_frac(target: &str, f: f64) -> f64 {
    let f = f.clamp(0.0, 1.0);
    clamp(target, match target { "vol" => pos_to_db(f), "pan" => f * 2.0 - 1.0, _ => f })
}
pub fn fmt(target: &str, v: f64) -> String {
    match target { "vol" => format!("{} dB", fmt_vol(v)), "pan" => fmt_pan(v), _ => format!("{}%", (v * 100.0).round()) }
}
/// A value as its field shows it: dB ("−6.0", "−∞"), pan ("L25", "C", "R50"), a parameter's percent without the sign.
pub fn field_text(target: &str, v: f64) -> String {
    match target { "vol" => fmt_vol(v), "pan" => fmt_pan(v), _ => format!("{}", (v * 100.0).round()) }
}
/// A typed value: dB ("-6", "-inf"), pan ("L25", "R50", "C", or -1..1 as a number), a parameter's percent.
pub fn parse_field(target: &str, s: &str) -> Option<f64> {
    let t = s.trim().replace('−', "-").replace(',', ".");
    let low = t.to_lowercase();
    match target {
        "vol" => if low.starts_with("-inf") || low.starts_with("-∞") || low == "−∞" { Some(-60.0) } else { low.trim_end_matches("db").trim().parse::<f64>().ok().map(|v| clamp(target, v)) },
        "pan" => {
            let (side, num) = match low.chars().next() { Some('l') => (-1.0, &low[1..]), Some('r') => (1.0, &low[1..]), Some('c') => return Some(0.0), _ => (0.0, low.as_str()) };
            if side == 0.0 { return num.parse::<f64>().ok().map(|v| clamp(target, v)); }
            // "Rfoo" is no pan: it must not become Center for every picked point.
            num.trim().parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| clamp(target, side * n / 50.0))
        }
        _ => low.trim_end_matches('%').trim().parse::<f64>().ok().map(|v| clamp(target, v / 100.0)),
    }
}
/// `fx:<slot>:<param>` into the slot's key and the parameter's id (a "/" or "%" in it is written %2F, %25).
pub fn parse_fx(target: &str) -> Option<(String, String)> {
    let rest = target.strip_prefix("fx:")?;
    let at = rest.find(':')?;
    Some((rest[..at].to_string(), rest[at + 1..].replace("%2F", "/").replace("%25", "%")))
}
pub fn fx_target(slot: &str, param: &str) -> String { format!("fx:{slot}:{}", param.replace('%', "%25").replace('/', "%2F")) }
/// A lane's name for the picker: "Volume", "Pan", else the parameter's id.
pub fn name(target: &str) -> String {
    match target { "vol" => "Volume".into(), "pan" => "Pan".into(), t => parse_fx(t).map_or(t.to_string(), |(_, p)| p) }
}
/// The lane's value at `tick`: the line between points (volume straight on the fader's travel, as the engine plays it),
/// flat before the first and after the last; at a jump (two points on one tick) the later one.
pub fn value_at(pts: &[AutoPt], target: &str, tick: f64) -> f64 {
    if pts.is_empty() { return 0.0; }
    let hi = pts.partition_point(|p| p.tick <= tick);
    if hi == 0 { return pts[0].v; }
    if hi == pts.len() { return pts[hi - 1].v; }
    let (a, b) = (&pts[hi - 1], &pts[hi]);
    let u = (tick - a.tick) / (b.tick - a.tick);
    if target != "vol" { return a.v + (b.v - a.v) * u; }
    let (pa, pb) = (db_to_pos(a.v), db_to_pos(b.v));
    pos_to_db(pa + (pb - pa) * u)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(id: &str, tick: f64, v: f64, sub: i64) -> AutoPt { AutoPt { id: id.into(), tick, v, sub } }

    #[test]
    fn typed_values_read_as_the_fields_show_them() {
        assert_eq!(parse_field("vol", "−6"), Some(-6.0));
        assert_eq!(parse_field("vol", "-inf"), Some(-60.0));
        assert_eq!(parse_field("vol", "99"), Some(6.0));
        assert_eq!(parse_field("pan", "L25"), Some(-0.5));
        assert_eq!(parse_field("pan", "r50"), Some(1.0));
        assert_eq!(parse_field("pan", "C"), Some(0.0));
        assert_eq!(parse_field("pan", "Rfoo"), None, "not Center");
        assert_eq!(parse_field("pan", "L"), None);
        assert_eq!(parse_field("pan", "Lx5"), None);
        assert_eq!(parse_field("fx:a:b", "50%"), Some(0.5));
        assert_eq!(parse_field("vol", "x"), None);
        assert_eq!(field_text("pan", -0.5), "L25");
        assert_eq!(parse_field("vol", &field_text("vol", -12.5)), Some(-12.5));
    }
    #[test]
    fn fractions_round_trip() {
        for (t, v) in [("vol", -12.0), ("vol", 0.0), ("vol", 6.0), ("pan", -0.5), ("pan", 1.0), ("fx:a:p1", 0.25)] {
            assert!((from_frac(t, to_frac(t, v)) - v).abs() < 1e-9, "{t} {v}");
        }
        assert_eq!(from_frac("vol", 0.0), -60.0);
        assert_eq!(from_frac("pan", 2.0), 1.0, "clamped");
        assert_eq!(to_frac("vol", 0.0), 0.8);
        assert_eq!(clamp("vol", 40.0), 6.0);
    }
    #[test]
    fn text() {
        assert_eq!(fmt("vol", -6.0), "−6.0 dB");
        assert_eq!(fmt("pan", -0.5), "L25");
        assert_eq!(fmt("fx:a:p", 0.504), "50%");
        assert_eq!(name("vol"), "Volume");
        assert_eq!(parse_fx(&fx_target("s1", "a/b%c")), Some(("s1".into(), "a/b%c".into())));
        assert_eq!(name(&fx_target("s1", "Cutoff")), "Cutoff");
        assert_eq!(parse_fx("vol"), None);
    }
    #[test]
    fn line_between_points() {
        let pts = vec![p("a", 0.0, -60.0, 0), p("b", 960.0, 0.0, 0)];
        // volume is straight on the fader's travel, not in dB
        assert!((to_frac("vol", value_at(&pts, "vol", 480.0)) - 0.4).abs() < 1e-9);
        assert_eq!(value_at(&pts, "pan", 480.0), -30.0, "other targets are straight in their own value");
        assert_eq!(value_at(&pts, "vol", -5.0), -60.0);
        assert_eq!(value_at(&pts, "vol", 5000.0), 0.0);
        // a jump: two points on one tick, the later one wins from there on
        let j = vec![p("a", 0.0, 0.0, 0), p("b", 960.0, 0.0, 0), p("c", 960.0, -12.0, 1)];
        assert_eq!(value_at(&j, "vol", 959.0), 0.0);
        assert_eq!(value_at(&j, "vol", 960.0), -12.0);
    }
}
