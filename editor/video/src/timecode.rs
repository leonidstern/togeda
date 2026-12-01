//! Frame numbers and timecode text, the same maths as the web's arrange/timecode.ts and the app's
//! `panels/timecode.rs` (HH:MM:SS:FF, drop frame with ";"). Kept here so the crate has no dependency on the app;
//! when the editor becomes a workspace the app's copy should use this one.

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rate {
    pub fps: f64,
    pub df: bool,
}

/// Whole frames a second (24 for 23.976, 30 for 29.97).
pub fn nominal(fps: f64) -> i64 {
    fps.round() as i64
}

fn dropable(fps: f64) -> bool {
    (fps - 30000.0 / 1001.0).abs() < 1e-3 || (fps - 60000.0 / 1001.0).abs() < 1e-3
}

/// Frame count (0 = 00:00:00:00) as text. Drop frame skips frame numbers 0,1 (59.94: 0-3) at each minute except every
/// tenth; no picture frame is dropped, only the labels.
pub fn frames_to_tc(frames: i64, r: Rate) -> String {
    let n = nominal(r.fps);
    let day = n * 86400;
    let mut f = frames;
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

/// HH:MM:SS:FF (or with ";" / "." before the frames) as a frame count, or None. Inverse of `frames_to_tc`.
pub fn tc_to_frames(text: &str, r: Rate) -> Option<i64> {
    let v: Vec<i64> = text
        .trim()
        .split([':', ';', '.', ','])
        .map(|x| if x.is_empty() || x.len() > 3 || !x.bytes().all(|b| b.is_ascii_digit()) { None } else { x.parse().ok() })
        .collect::<Option<_>>()?;
    let [h, mi, s, ff] = v[..] else { return None };
    let n = nominal(r.fps);
    if mi > 59 || s > 59 || ff >= n || h > 23 {
        return None;
    }
    let mut f = ((h * 60 + mi) * 60 + s) * n + ff;
    if r.df && dropable(r.fps) {
        let drop = (n / 30) * 2;
        let mins = h * 60 + mi;
        if ff < drop && s == 0 && mins % 10 != 0 {
            return None; // a label that doesn't exist
        }
        f -= drop * (mins - mins / 10);
    }
    Some(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DF: Rate = Rate { fps: 30000.0 / 1001.0, df: true };
    const NDF: Rate = Rate { fps: 25.0, df: false };

    #[test]
    fn plain() {
        assert_eq!(frames_to_tc(0, NDF), "00:00:00:00");
        assert_eq!(frames_to_tc(25 * 3600, NDF), "01:00:00:00");
        assert_eq!(frames_to_tc(26, NDF), "00:00:01:01");
    }
    #[test]
    fn drop_frame_labels() {
        // Frame 1800 is the first of minute 1: labels 00 and 01 are skipped.
        assert_eq!(frames_to_tc(1799, DF), "00:00:59;29");
        assert_eq!(frames_to_tc(1800, DF), "00:01:00;02");
        // Minute 10 keeps its frames: 17982 frames in 10 minutes.
        assert_eq!(frames_to_tc(17982, DF), "00:10:00;00");
        // One hour of drop frame is 107892 frames.
        assert_eq!(frames_to_tc(107892, DF), "01:00:00;00");
    }
    #[test]
    fn round_trip() {
        for r in [DF, NDF, Rate { fps: 24000.0 / 1001.0, df: false }] {
            for f in (0..200_000).step_by(37) {
                assert_eq!(tc_to_frames(&frames_to_tc(f, r), r), Some(f), "{f} at {r:?}");
            }
        }
        assert_eq!(tc_to_frames("00:01:00;00", DF), None);
    }
}
