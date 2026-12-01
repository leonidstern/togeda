//! Timecode text and frame rates (web arrange/timecode.ts): HH:MM:SS:FF, drop frame with ";".

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rate { pub fps: f64, pub df: bool }

pub const RATES: [(&str, &str, Rate); 10] = [
    ("23.976", "23.976 fps", Rate { fps: 24000.0 / 1001.0, df: false }),
    ("24", "24 fps", Rate { fps: 24.0, df: false }),
    ("25", "25 fps", Rate { fps: 25.0, df: false }),
    ("29.97", "29.97 fps", Rate { fps: 30000.0 / 1001.0, df: false }),
    ("29.97df", "29.97 fps Drop", Rate { fps: 30000.0 / 1001.0, df: true }),
    ("30", "30 fps", Rate { fps: 30.0, df: false }),
    ("50", "50 fps", Rate { fps: 50.0, df: false }),
    ("59.94", "59.94 fps", Rate { fps: 60000.0 / 1001.0, df: false }),
    ("59.94df", "59.94 fps Drop", Rate { fps: 60000.0 / 1001.0, df: true }),
    ("60", "60 fps", Rate { fps: 60.0, df: false }),
];

pub fn nominal(fps: f64) -> i64 { fps.round() as i64 }
fn dropable(fps: f64) -> bool { (fps - 30000.0 / 1001.0).abs() < 1e-3 || (fps - 60000.0 / 1001.0).abs() < 1e-3 }

pub fn rate_id(r: Rate) -> &'static str {
    RATES.iter().find(|(_, _, x)| (x.fps - r.fps).abs() < 1e-6 && x.df == r.df).map(|(id, _, _)| *id).unwrap_or("25")
}
pub fn rate_label(r: Rate) -> &'static str {
    RATES.iter().find(|(_, _, x)| (x.fps - r.fps).abs() < 1e-6 && x.df == r.df).map(|(_, l, _)| *l).unwrap_or("25 fps")
}

pub fn frames_to_tc(frames: f64, r: Rate) -> String {
    let n = nominal(r.fps);
    let day = n * 86400;
    let mut f = frames.round() as i64;
    let dfr = r.df && dropable(r.fps);
    if dfr {
        let drop = (n / 30) * 2;
        let (per10, per1) = (n * 600 - drop * 9, n * 60 - drop);
        f = f.rem_euclid(per10 * 144);
        let (d, m) = (f / per10, f % per10);
        f += drop * 9 * d + if m > drop { drop * ((m - drop) / per1) } else { 0 };
    }
    f = f.rem_euclid(day);
    let (ff, s, mi, h) = (f % n, (f / n) % 60, (f / (n * 60)) % 60, f / (n * 3600));
    format!("{h:02}:{mi:02}:{s:02}{}{ff:02}", if dfr { ";" } else { ":" })
}

/// HH:MM:SS:FF (any of : ; . , between; missing leading parts are zero) as frames, or None.
pub fn tc_to_frames(text: &str, r: Rate) -> Option<f64> {
    let mut parts: Vec<&str> = text.trim().split([':', ';', '.', ',']).map(str::trim).collect();
    if parts.is_empty() || parts.len() > 4 || parts.iter().any(|x| x.is_empty() || x.len() > 3 || !x.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    while parts.len() < 4 { parts.insert(0, "0"); }
    let v: Vec<i64> = parts.iter().map(|x| x.parse().unwrap()).collect();
    let (h, mi, s, ff) = (v[0], v[1], v[2], v[3]);
    let n = nominal(r.fps);
    if mi > 59 || s > 59 || ff >= n || h > 23 { return None; }
    let mut f = ((h * 60 + mi) * 60 + s) * n + ff;
    if r.df && dropable(r.fps) {
        let drop = (n / 30) * 2;
        let mins = h * 60 + mi;
        if s == 0 && ff < drop && mins % 10 != 0 { return None; }
        f -= drop * (mins - mins / 10);
    }
    Some(f as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trips() {
        let r25 = RATES[2].2;
        assert_eq!(frames_to_tc(90000.0, r25), "01:00:00:00");
        assert_eq!(tc_to_frames("01:00:00:00", r25), Some(90000.0));
        assert_eq!(tc_to_frames("1:00", r25), Some(25.0));
        let df = RATES[4].2;
        for f in [0.0, 1799.0, 1800.0, 17982.0, 107892.0] {
            assert_eq!(tc_to_frames(&frames_to_tc(f, df), df), Some(f));
        }
        assert_eq!(frames_to_tc(1800.0, df), "00:01:00;02");
        assert_eq!(tc_to_frames("00:01:00;00", df), None);
        assert_eq!(tc_to_frames("x", r25), None);
    }
}
