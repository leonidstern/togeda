//! Frame numbers and timecode text: the maths is `togeda_project::timecode` (the one copy, HH:MM:SS:FF, drop frame with
//! ";"); this keeps the crate's whole-frame signatures.

pub use togeda_project::timecode::{nominal, Rate};

/// Frame count (0 = 00:00:00:00) as text.
pub fn frames_to_tc(frames: i64, r: Rate) -> String {
    togeda_project::timecode::frames_to_tc(frames as f64, r)
}

/// HH:MM:SS:FF as a frame count, or None. Inverse of `frames_to_tc`.
pub fn tc_to_frames(text: &str, r: Rate) -> Option<i64> {
    togeda_project::timecode::tc_to_frames(text, r).map(|f| f as i64)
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
