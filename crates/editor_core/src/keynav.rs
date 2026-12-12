//! The numbers behind keys and gestures that move around (web main.tsx `wheel`, `selectTrackBy`, `fitTracks`,
//! pictureEdit.ts `byFrame`, PianoRoll.tsx's keys): the wheel's and a pinch's zoom, the track above or below, Fit
//! Tracks' height, a frame step, the keypad's keys on a Mac, and the piano roll's note length and Duplicate Notes.
use project::types::Note;

/// A wheel's line (a mouse notch on some Macs) as pixels, for zooming (web `deltaMode === 1 ? 33`).
pub const ZOOM_LINE_PX: f64 = 33.0;
/// The most one wheel event zooms, in pixels: a mouse notch (about 100 px) is one step of 1.28x.
pub const ZOOM_CAP_PX: f64 = 25.0;

/// Cmd, Control or Option + wheel (and the web's pinch): the zoom factor for `d` pixels, up (GPUI's positive y)
/// zooming in. exp(0.01 per px), capped at 25 px an event, so one mouse notch is 1.28x and a trackpad's small steps
/// stay smooth (CLAUDE.md: don't slow it).
pub fn wheel_zoom(d: f64) -> f64 { (d.clamp(-ZOOM_CAP_PX, ZOOM_CAP_PX) * 0.01).exp() }

/// How much more a pinch zooms than the fingers spread (#902): a Mac's whole pinch adds up its steps
/// (`NSEvent.magnification`) to about 0.5-1.0, which as 1 + step a time zoomed only 1.6-2.7x and took many pinches to
/// go from the whole project to a few bars. Four times that in powers of e: a whole pinch is 7-55x. The wheel's and
/// the keys' zoom stay as they are (CLAUDE.md: 1.28x a notch, 1.5x a key).
pub const PINCH_SPEED: f64 = 4.0;

/// A trackpad pinch's step (GPUI's `PinchEvent::delta`, the Mac's magnification, + spreading): the zoom factor,
/// exp(PINCH_SPEED x step), so the steps of one pinch multiply up to the same zoom however the Mac splits them; one
/// step never more than 4x either way.
pub fn pinch_zoom(delta: f32) -> f64 { (PINCH_SPEED * delta as f64).exp().clamp(0.25, 4.0) }

/// ↑ and ↓: the track above (`dir` -1) or below the selected one in `order`; none selected, the first track.
pub fn track_step(order: &[String], cur: Option<&str>, dir: i32) -> Option<String> {
    if order.is_empty() { return None; }
    let i = cur.and_then(|c| order.iter().position(|t| t == c));
    let to = match i { Some(i) => (i as i64 + dir as i64).clamp(0, order.len() as i64 - 1) as usize, None => 0 };
    Some(order[to].clone())
}

/// Fit Tracks in Window (H): what every track's height is multiplied by so all of them fit in `visible` px. `total`
/// is every row's height (Main and lanes too), `used` the tracks' own. None when there are no tracks.
pub fn fit_tracks_factor(visible: f32, total: f32, used: f32) -> Option<f32> {
    (used > 0.0).then(|| ((visible - (total - used)).max(1.0) / used).max(0.01))
}

/// Shift+, and Shift+.: `dir` frames on from `secs` (project seconds) for a picture starting at `at` with `fps`
/// frames a second: from a frame's start to the next frame's start, so repeated steps stay on frames; from between
/// frames, by a frame's length. Never before 0.
pub fn frame_step(secs: f64, at: f64, fps: f64, dir: f64) -> f64 {
    let fps = if fps > 0.0 { fps } else { 24.0 };
    let x = (secs - at) * fps;
    let f = x.round();
    let to = if (x - f).abs() < 1e-3 { at + (f + dir) / fps } else { secs + dir / fps };
    to.max(0.0)
}

/// A Mac key code of the numeric keypad, as the command table names it ("num0", "numenter"…). The Mac reports the
/// keypad's keys with the same characters as the main keys, so the shell tells the editor the code.
pub fn keypad_key(code: u16) -> Option<&'static str> {
    Some(match code {
        82 => "num0", 83 => "num1", 84 => "num2", 85 => "num3", 86 => "num4", 87 => "num5", 88 => "num6", 89 => "num7",
        91 => "num8", 92 => "num9", 76 => "numenter", 78 => "numsub", 69 => "numadd", 67 => "nummul", 81 => "numeq",
        75 => "numdiv", 65 => "numdec",
        _ => return None,
    })
}

/// Shift+← and Shift+→ in the piano roll: each note a grid `step` shorter or longer (Option: a 1/16 of a step), never
/// shorter than a quarter step (Option: one tick).
pub fn note_lengths(notes: &[Note], step: f64, longer: bool, fine: bool) -> Vec<Note> {
    let dd = if longer { 1.0 } else { -1.0 } * if fine { step / 16.0 } else { step };
    let least = if fine { 1.0 } else { step / 4.0 };
    notes.iter().map(|n| Note { d: (n.d + dd).round().max(least), ..n.clone() }).collect()
}

/// Cmd+D in the piano roll: copies of the notes right after them, by their span rounded up to whole grid steps
/// (the copies have no id yet).
pub fn duplicate_notes(notes: &[Note], step: f64) -> Vec<Note> {
    if notes.is_empty() { return vec![]; }
    let a = notes.iter().map(|n| n.t).fold(f64::INFINITY, f64::min);
    let b = notes.iter().map(|n| n.t + n.d).fold(f64::NEG_INFINITY, f64::max);
    let step = if step > 0.0 { step } else { 1.0 };
    let span = ((b - a) / step).ceil().max(1.0) * step;
    notes.iter().map(|n| Note { id: String::new(), t: n.t + span, ..n.clone() }).collect()
}

/// 0 in the piano roll: the notes deactivated, or all active again when every one was off. The step's name too.
pub fn toggle_active(notes: &[Note]) -> (&'static str, Vec<Note>) {
    let all_off = notes.iter().all(|n| n.off);
    (if all_off { "Activate Notes" } else { "Deactivate Notes" }, notes.iter().map(|n| Note { off: !all_off, ..n.clone() }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, t: f64, d: f64, off: bool) -> Note {
        Note { id: id.into(), p: 60, t, d, v: 100, lk: false, c: None, r: None, off, op: None }
    }

    #[test]
    fn a_mouse_notch_zooms_1_28x_and_small_steps_stay_smooth() {
        // A notch: about 100 px (or a line of 33) is capped at 25 px.
        assert!((wheel_zoom(100.0) - 1.284).abs() < 1e-3);
        assert_eq!(wheel_zoom(ZOOM_LINE_PX), wheel_zoom(25.0));
        assert!((wheel_zoom(-100.0) * wheel_zoom(100.0) - 1.0).abs() < 1e-12);
        // Per pixel it is exp(0.01): not slower than the old app.
        assert!((wheel_zoom(4.0) - (0.04f64).exp()).abs() < 1e-12);
        assert!(wheel_zoom(4.0) > 1.28f64.powf(4.0 / 40.0));
        assert!(pinch_zoom(-5.0) == 0.25 && pinch_zoom(5.0) == 4.0, "one step at most 4x");
    }

    /// #902: a whole pinch (its steps adding up to 0.8, as a Mac sends them) zooms over 20x, not the 2.2x it did, and
    /// pinching back as far comes back to where it was; however the steps are split, the zoom is the same.
    #[test]
    fn a_whole_pinch_zooms_far() {
        let out: f64 = std::iter::repeat_n(0.02f32, 40).map(pinch_zoom).product();
        assert!(out > 20.0, "a whole pinch out zooms {out:.1}x");
        let back: f64 = std::iter::repeat_n(-0.02f32, 40).map(pinch_zoom).product();
        assert!((out * back - 1.0).abs() < 1e-6, "and back again");
        let coarse: f64 = std::iter::repeat_n(0.08f32, 10).map(pinch_zoom).product();
        assert!((coarse / out - 1.0).abs() < 1e-4, "the same zoom in bigger steps");
        // Small steps stay small: a pinch starts smoothly.
        assert!(pinch_zoom(0.005) < 1.03);
    }

    #[test]
    fn the_arrows_select_the_neighbor_track() {
        let o: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(track_step(&o, Some("b"), -1).as_deref(), Some("a"));
        assert_eq!(track_step(&o, Some("a"), -1).as_deref(), Some("a"), "the top stays");
        assert_eq!(track_step(&o, Some("c"), 1).as_deref(), Some("c"));
        assert_eq!(track_step(&o, None, 1).as_deref(), Some("a"));
        assert_eq!(track_step(&[], None, 1), None);
    }

    #[test]
    fn fit_tracks_leaves_room_for_main() {
        // 400 px of room, Main's 100 px, two tracks of 100: they shrink to 150 each.
        assert_eq!(fit_tracks_factor(400.0, 300.0, 200.0), Some(1.5));
        assert_eq!(fit_tracks_factor(400.0, 100.0, 0.0), None);
    }

    #[test]
    fn frame_steps_stay_on_frames() {
        // 25 fps from 0: on a frame, to the next one; between frames, by a frame.
        assert!((frame_step(1.0, 0.0, 25.0, 1.0) - 1.04).abs() < 1e-9);
        assert!((frame_step(1.01, 0.0, 25.0, -1.0) - 0.97).abs() < 1e-9);
        assert_eq!(frame_step(0.0, 0.0, 25.0, -1.0), 0.0);
    }

    #[test]
    fn the_keypad_has_its_own_names() {
        assert_eq!((keypad_key(82), keypad_key(76), keypad_key(81), keypad_key(29)), (Some("num0"), Some("numenter"), Some("numeq"), None));
    }

    #[test]
    fn roll_keys_change_length_duplicate_and_deactivate() {
        let n = [note("a", 0.0, 240.0, false), note("b", 240.0, 120.0, false)];
        let l = note_lengths(&n, 240.0, true, false);
        assert_eq!((l[0].d, l[1].d), (480.0, 360.0));
        assert_eq!(note_lengths(&n, 240.0, false, false)[1].d, 60.0, "never under a quarter step");
        assert_eq!(note_lengths(&n, 240.0, true, true)[0].d, 255.0, "Option: a 1/16 step");
        let d = duplicate_notes(&n, 240.0);
        assert_eq!((d[0].t, d[1].t, d[0].id.as_str()), (480.0, 720.0, ""));
        let (name, off) = toggle_active(&n);
        assert_eq!(name, "Deactivate Notes");
        assert!(off.iter().all(|n| n.off));
        assert_eq!(toggle_active(&off).0, "Activate Notes");
    }
}
