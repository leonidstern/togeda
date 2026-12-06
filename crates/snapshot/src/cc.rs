//! Controller lanes on MIDI clips (web/src/arrange/ccLanes.ts (deleted with the web editor)): a clip keeps one key per lane, `cc:<lane>` =
//! points [source tick, 0..1] sorted by tick, straight lines between points, flat before the first and after the
//! last. Lanes: "pb" pitch bend (0.5 is the middle), "at" channel pressure, "0".."119" control changes. They play
//! only through the track's instrument: each lane becomes controller changes where its 7-bit (14-bit for pitch
//! bend) value changes, at most one every 2 ms.
use crate::input::CcIn;
use std::collections::BTreeMap;

/// The lanes the roll offers by name, in its picker's order; any other CC is "CC <n>".
pub const CC_NAMED: &[(&str, &str)] = &[
    ("pb", "Pitch Bend"), ("1", "Mod Wheel"), ("11", "Expression"), ("64", "Sustain"), ("7", "Volume"),
    ("10", "Pan"), ("74", "Brightness"), ("2", "Breath"), ("at", "Pressure"),
];
const SHORT: &[(&str, &str)] = &[
    ("pb", "Bend"), ("1", "Mod"), ("11", "Expr"), ("64", "Sustain"), ("7", "Volume"), ("10", "Pan"), ("74", "Bright"), ("2", "Breath"), ("at", "Press"),
];

pub fn cc_name(id: &str) -> String { CC_NAMED.iter().find(|x| x.0 == id).map_or_else(|| format!("CC {id}"), |x| x.1.to_string()) }
/// The name on the roll's lane (44 px).
pub fn cc_short(id: &str) -> String { SHORT.iter().find(|x| x.0 == id).map_or_else(|| format!("CC {id}"), |x| x.1.to_string()) }
/// Shown value: pitch bend −100..100, the rest 0..127.
pub fn cc_shown(id: &str, v: f64) -> String {
    if id == "pb" { format!("{}", js_round((v - 0.5) * 200.0)) } else { format!("{}", js_round(v * 127.0)) }
}

use togeda_project::util::js_round;

/// A lane's value at a source tick.
pub fn cc_at(pts: &[(f64, f64)], t: f64) -> f64 {
    let Some(first) = pts.first() else { return 0.0 };
    if t <= first.0 { return first.1; }
    for w in pts.windows(2) {
        let ((t0, v0), (t1, v1)) = (w[0], w[1]);
        if t < t1 { return if t1 > t0 { v0 + (v1 - v0) * (t - t0) / (t1 - t0) } else { v1 }; }
    }
    pts[pts.len() - 1].1
}

fn steps(id: &str) -> f64 { if id == "pb" { 16383.0 } else { 127.0 } }

/// The MIDI bytes for a lane's value.
pub fn cc_bytes(id: &str, v: f64) -> (i64, i64, i64) {
    let q = js_round(v.clamp(0.0, 1.0) * steps(id)) as i64;
    match id {
        "pb" => (0xe0, q & 0x7f, q >> 7),
        "at" => (0xd0, q, 0),
        _ => (0xb0, id.parse().unwrap_or(0), q),
    }
}

/// A lane's changes for source ticks [a, b): its value at a, then one where the quantized value changes, no two
/// closer than min_dt ticks (the newer value takes the older's place).
fn lane_events(id: &str, pts: &[(f64, f64)], a: f64, b: f64, min_dt: f64, out: &mut Vec<CcIn>) {
    if b <= a || pts.is_empty() { return; }
    let n = steps(id);
    let q = |v: f64| js_round(v.clamp(0.0, 1.0) * n) as i64;
    let (mut last, mut last_at): (i64, Option<usize>) = (-1, None);
    let mut put = |out: &mut Vec<CcIn>, t: f64, v: f64| {
        let k = q(v);
        if k == last { return; }
        last = k;
        let (st, d1, d2) = cc_bytes(id, v);
        if let Some(i) = last_at.filter(|&i| t - out[i].t < min_dt) { out[i].d1 = d1; out[i].d2 = d2; return; }
        out.push(CcIn { t, st, d1, d2 });
        last_at = Some(out.len() - 1);
    };
    put(out, a, cc_at(pts, a));
    for w in pts.windows(2) {
        let ((t0, v0), (t1, v1)) = (w[0], w[1]);
        if t1 <= a || t0 >= b { continue; }
        if t1 == t0 || v0 == v1 { if t1 >= a && t1 < b { put(out, t1, v1); } continue; }
        let k = (q(v1) - q(v0)).unsigned_abs() as f64;
        let m = k.min(((t1 - t0) / min_dt).floor()).max(1.0) as i64;
        for j in 1..=m {
            let t = t0 + (t1 - t0) * j as f64 / m as f64;
            if t > a && t < b { put(out, t, v0 + (v1 - v0) * j as f64 / m as f64); }
        }
    }
}

/// Every lane's changes in a clip's source ticks [a, b), in tick order, the clip's loop `ml` applied as for its
/// notes: each pass starts with each lane's value there.
pub fn cc_events(cc: &BTreeMap<String, Vec<(f64, f64)>>, ml: Option<(f64, f64)>, a: f64, b: f64, min_dt: f64) -> Vec<CcIn> {
    let mut out = vec![];
    for (id, pts) in cc {
        let Some((ls, ll)) = ml else { lane_events(id, pts, a, b, min_dt, &mut out); continue };
        if ll <= 0.0 { continue; }
        if a < ls { lane_events(id, pts, a, b.min(ls), min_dt, &mut out); }
        let mut k = ((a - ls) / ll).floor().max(0.0);
        while ls + k * ll < b {
            let (w0, w1, off) = (a.max(ls + k * ll), b.min(ls + (k + 1.0) * ll), k * ll);
            let mut part = vec![];
            lane_events(id, pts, w0 - off, w1 - off, min_dt, &mut part);
            out.extend(part.into_iter().map(|mut e| { e.t += off; e }));
            k += 1.0;
        }
    }
    out.sort_by(|x, y| x.t.total_cmp(&y.t));
    out
}

/// A drawn stroke thinned to the points that matter (Ramer-Douglas-Peucker): a point stays when the line without it
/// would be off by more than `tol` in value. Sorted by tick, one point a tick.
pub fn thin_cc(pts: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    let mut p = pts.to_vec();
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    let p: Vec<(f64, f64)> = p.iter().enumerate().filter(|(i, x)| *i == p.len() - 1 || p[i + 1].0 != x.0).map(|(_, x)| *x).collect();
    if p.len() < 3 { return p; }
    let mut keep = vec![false; p.len()];
    keep[0] = true;
    keep[p.len() - 1] = true;
    let mut stack = vec![(0, p.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        let (mut far, mut worst) = (None, tol);
        for k in i + 1..j {
            let u = (p[k].0 - p[i].0) / (p[j].0 - p[i].0);
            let d = (p[i].1 + (p[j].1 - p[i].1) * u - p[k].1).abs();
            if d > worst { worst = d; far = Some(k); }
        }
        if let Some(f) = far { keep[f] = true; stack.push((i, f)); stack.push((f, j)); }
    }
    p.into_iter().zip(keep).filter(|(_, k)| *k).map(|(x, _)| x).collect()
}

/// The default tolerance of `thin_cc`: half a 7-bit step.
pub const THIN_TOL: f64 = 0.5 / 127.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_lines_and_bytes() {
        let pts = [(0.0, 0.0), (100.0, 1.0)];
        assert_eq!(cc_at(&pts, -5.0), 0.0);
        assert_eq!(cc_at(&pts, 50.0), 0.5);
        assert_eq!(cc_at(&pts, 500.0), 1.0);
        assert_eq!(cc_bytes("pb", 0.5), (0xe0, 0, 64));
        assert_eq!(cc_bytes("1", 1.0), (0xb0, 1, 127));
        assert_eq!(cc_shown("pb", 1.0), "100");
        assert_eq!(cc_name("1"), "Mod Wheel");
        assert_eq!(cc_name("21"), "CC 21");
    }

    #[test]
    fn events_follow_the_line_no_closer_than_the_gap() {
        let cc = BTreeMap::from([("1".to_string(), vec![(0.0, 0.0), (1270.0, 1.0)])]);
        let e = cc_events(&cc, None, 0.0, 2000.0, 10.0);
        assert_eq!(e.first().map(|x| (x.t, x.d2)), Some((0.0, 0)));
        assert_eq!(e.last().map(|x| (x.t, x.d2)), Some((1270.0, 127)));
        assert!(e.windows(2).all(|w| w[1].t - w[0].t >= 10.0 - 1e-9));
        // A loop of 100 ticks from 0: each pass starts again at the lane's value there.
        let e = cc_events(&cc, Some((0.0, 100.0)), 0.0, 300.0, 10.0);
        assert_eq!(e.iter().filter(|x| x.d2 == 0).count(), 3);
    }

    #[test]
    fn a_straight_stroke_keeps_its_ends() {
        let pts: Vec<(f64, f64)> = (0..=10).map(|i| (i as f64 * 10.0, i as f64 / 10.0)).collect();
        assert_eq!(thin_cc(&pts, THIN_TOL), vec![(0.0, 0.0), (100.0, 1.0)]);
    }
}
