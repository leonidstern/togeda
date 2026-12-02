//! Automation values at a tick, shared by track copies and templates (`Editor::make_template_from` in trackcopy.rs).
use super::*;

fn db_to_pos(db: f64) -> f64 { if db <= -60.0 { 0.0 } else if db >= 0.0 { 0.8 + (db.min(6.0) / 6.0) * 0.2 } else { 0.8 * (1.0 + db / 60.0) } }
fn pos_to_db(p: f64) -> f64 { if p <= 0.001 { -60.0 } else if p >= 0.8 { ((p - 0.8) / 0.2) * 6.0 } else { (p / 0.8 - 1.0) * 60.0 } }
/// model.ts autoValueAt: a lane's value at a tick (dB lanes blend along the fader's own curve).
pub(super) fn auto_value_at(pts: &[AutoPt], target: &str, tick: f64) -> f64 {
    if pts.is_empty() { return 0.0; }
    let (mut lo, mut hi) = (0usize, pts.len());
    while lo < hi { let m = (lo + hi) >> 1; if pts[m].tick <= tick { lo = m + 1; } else { hi = m; } }
    if lo == 0 { return pts[0].v; }
    if lo == pts.len() { return pts[lo - 1].v; }
    let (a, b) = (&pts[lo - 1], &pts[lo]);
    let u = (tick - a.tick) / (b.tick - a.tick);
    if target != "vol" { return a.v + (b.v - a.v) * u; }
    let (pa, pb) = (db_to_pos(a.v), db_to_pos(b.v));
    pos_to_db(pa + (pb - pa) * u)
}
