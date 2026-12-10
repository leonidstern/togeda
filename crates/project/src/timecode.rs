//! Timecode text and frame rates (web arrange/timecode.ts): HH:MM:SS:FF, drop frame with ";". The one copy: the editor,
//! the CLI and the video crate all use it.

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
/// The rate's name; a rate that isn't listed shows its own number ("48 fps").
pub fn rate_label(r: Rate) -> String {
    RATES.iter().find(|(_, _, x)| (x.fps - r.fps).abs() < 1e-6 && x.df == r.df).map(|(_, l, _)| l.to_string())
        .unwrap_or_else(|| format!("{} fps{}", (r.fps * 1000.0).round() / 1000.0, if r.df { " Drop" } else { "" }))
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

/// Song positions are whole samples, and a frame at 29.97 or 23.976 starts between two (1601.6 samples at 48 kHz): a
/// position put on a frame can sit up to half a sample before it. A thousandth of a frame still counts as that frame.
pub const FRAME_SLACK: f64 = 1e-3;
/// The picture's frame (from its first) heard at song second `t`, its first frame at song second `at`.
pub fn frame_at(at: f64, r: Rate, t: f64) -> f64 { ((t - at) * r.fps + FRAME_SLACK).floor() }
/// The timecode at song second `t` of a picture whose first frame (timecode `tc`, in frames) plays at `at`.
pub fn tc_at(tc: f64, at: f64, r: Rate, t: f64) -> String { frames_to_tc((tc + frame_at(at, r, t)).max(0.0), r) }

/// The listed rate nearest `fps` (23.976 for 23.98, 25 for 25.0...), drop frame only where it can be.
pub fn nearest_rate(fps: f64, df: bool) -> Rate {
    let mut best = RATES[1].2;
    for (_, _, r) in RATES.iter() {
        if (r.fps - fps).abs() < (best.fps - fps).abs() - 1e-9 { best = *r; }
    }
    let dropable = nominal(best.fps) % 30 == 0 && (best.fps - nominal(best.fps) as f64).abs() > 0.01;
    Rate { fps: best.fps, df: df && dropable }
}

/// The project's picture rate (model.ts videoRate): the stored one nearest a listed rate, else 23.976.
pub fn picture_rate(p: &crate::types::Picture) -> Rate {
    match p.rate.as_ref().and_then(serde_json::Value::as_array) {
        Some(a) if !a.is_empty() => nearest_rate(a[0].as_f64().unwrap_or(24.0), a.get(1).and_then(serde_json::Value::as_bool).unwrap_or(false)),
        _ => RATES[0].2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The song second where frame `f` of the picture starts.
    fn time_of_frame(at: f64, r: Rate, f: f64) -> f64 { at + f / r.fps }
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

    // The rest of web/scripts/timecode-test.mjs (deleted with the web editor).
    fn rate(id: &str) -> Rate { RATES.iter().find(|x| x.0 == id).unwrap().2 }

    #[test]
    fn labels_at_every_rate_with_drop_frame_and_the_day_wrap() {
        assert_eq!(frames_to_tc(24.0 * 3600.0, rate("24")), "01:00:00:00");
        assert_eq!(frames_to_tc(24.0 * 60.0 + 23.0, rate("23.976")), "00:01:00:23");
        assert_eq!(frames_to_tc(25.0 * 61.0 + 3.0, rate("25")), "00:01:01:03");
        let df = rate("29.97df");
        assert_eq!(frames_to_tc(1799.0, df), "00:00:59;29");
        assert_eq!(frames_to_tc(1800.0, df), "00:01:00;02");
        assert_eq!(frames_to_tc(17982.0, df), "00:10:00;00");
        assert_eq!(frames_to_tc(107892.0, df), "01:00:00;00");
        assert_eq!(frames_to_tc(3600.0, rate("59.94df")), "00:01:00;04");
        assert_eq!(frames_to_tc(107892.0, rate("29.97")), "00:59:56:12");
        assert_eq!(frames_to_tc(-1.0, rate("25")), "23:59:59:24");
        for (id, _, r) in RATES {
            for f in [0.0, 1.0, 1799.0, 1800.0, 17982.0, 107892.0, 2000000.0] {
                assert_eq!(tc_to_frames(&frames_to_tc(f, r), r), Some(f), "{id} {f}");
            }
        }
        assert_eq!(tc_to_frames("01.00.00.00", rate("25")), Some(25.0 * 3600.0));
        assert_eq!(tc_to_frames("00:00:00:24", rate("24")), None, "a frame past the rate is refused");
        assert_eq!(tc_to_frames("1h", rate("24")), None);
        assert_eq!(tc_to_frames("00:01:00;01", df), None, "a dropped label is refused");
        assert_eq!(tc_to_frames("00:01:00;03", rate("59.94df")), None, "59.94 drop refuses 00 to 03");
        assert_eq!(rate_label(Rate { fps: 48.0, df: false }), "48 fps", "a rate that isn't listed shows its own number");
        assert_eq!(rate_label(df), "29.97 fps Drop");
    }

    #[test]
    fn the_frame_at_a_song_time_counts_whole_frames_even_from_a_whole_sample() {
        let r = rate("23.976");
        let (tc, at) = (24.0 * 3600.0, 2.0);
        assert_eq!(frame_at(at, r, 2.0), 0.0);
        assert_eq!(frame_at(at, r, 2.0 + 1001.0 / 24000.0), 1.0);
        assert_eq!(frame_at(at, r, 2.0 + 1.5 * 1001.0 / 24000.0), 1.0, "half way through a frame is still that frame");
        assert_eq!(tc_at(tc, at, r, 2.0 + 48.0 * 1001.0 / 24000.0), "01:00:02:00");
        assert_eq!(frame_at(at, r, time_of_frame(at, r, 500.0)), 500.0);
        for (id, sr) in [("29.97", 48000.0), ("59.94", 48000.0), ("23.976", 44100.0), ("25", 48000.0)] {
            let q = rate(id);
            let early = (0..2000).filter(|&f| frame_at(0.0, q, (time_of_frame(0.0, q, f as f64) * sr).round() / sr) != f as f64).count();
            assert_eq!(early, 0, "{id} at {sr} Hz: a frame at a whole sample reads as that frame");
        }
    }
}
