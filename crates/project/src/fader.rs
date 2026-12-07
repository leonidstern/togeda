//! The fader law (values.ts dbToPos/posToDb): -60 dB is off, 0 dB at 80 % of the travel, +6 dB at the top. The one
//! copy: the snapshot (what the engine hears), the editor's strips, automation reads and the AAF/DAWproject writers use it.
use crate::types::AutoPt;

/// A fader position (0..1) for a dB value.
pub fn db_to_pos(db: f64) -> f64 {
    if db <= -60.0 { 0.0 } else if db >= 0.0 { 0.8 + (db.min(6.0) / 6.0) * 0.2 } else { 0.8 * (1.0 + db / 60.0) }
}
/// The dB value at a fader position (0..1).
pub fn pos_to_db(p: f64) -> f64 {
    if p <= 0.001 { -60.0 } else if p >= 0.8 { ((p - 0.8) / 0.2) * 6.0 } else { (p / 0.8 - 1.0) * 60.0 }
}
/// Linear gain for a dB value, -60 dB and below silent.
pub fn db_to_gain(db: f64) -> f64 { if db <= -60.0 { 0.0 } else { 10f64.powf(db / 20.0) } }

/// model.ts autoValueAt: a lane's value at a tick (dB lanes blend along the fader's own curve).
pub fn auto_value_at(pts: &[AutoPt], target: &str, tick: f64) -> f64 {
    if pts.is_empty() { return 0.0; }
    let lo = pts.partition_point(|p| p.tick <= tick);
    if lo == 0 { return pts[0].v; }
    if lo == pts.len() { return pts[lo - 1].v; }
    let (a, b) = (&pts[lo - 1], &pts[lo]);
    let u = (tick - a.tick) / (b.tick - a.tick);
    if target != "vol" { return a.v + (b.v - a.v) * u; }
    let (pa, pb) = (db_to_pos(a.v), db_to_pos(b.v));
    pos_to_db(pa + (pb - pa) * u)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_fader_law_round_trips() {
        assert_eq!(db_to_pos(0.0), 0.8);
        assert_eq!(db_to_pos(6.0), 1.0);
        assert_eq!(db_to_pos(-60.0), 0.0);
        for db in [-59.0, -30.0, -6.0, -0.5, 0.0, 3.0, 6.0] { assert!((pos_to_db(db_to_pos(db)) - db).abs() < 1e-9, "{db}"); }
    }
}
