//! Values drag as in Live (Leo 2026-12-05, "recs" on the number drag options 1-5): a press on a value and a drag up
//! makes it more, down less, Shift for fine; a single click picks the value and ↑/↓ step it. This is the arithmetic:
//! how far a drag has gone in steps, and what a step does to a tempo, a signature and a bars.beats.sixteenths value
//! (the part under the press moves alone). The kit (`kit::value`) keeps the press and hides the pointer.

/// Points of drag for one step (Live: a value moves about one step every few points).
pub const PX_PER_STEP: f32 = 4.0;

/// Whole steps a drag `dy_up` points up has made (negative down). Shift is fine: ten times the travel for each step of
/// a by-part value, a tenth of the step for a number (`number_after`).
pub fn steps(dy_up: f32, fine: bool) -> i64 {
    let per = if fine { PX_PER_STEP * 10.0 } else { PX_PER_STEP };
    (dy_up / per).trunc() as i64
}

/// A number's value after a drag of `dy_up` points from `v0`: `step` per step, a tenth of it with Shift, kept in
/// `lo..=hi`, its own hundredths kept (130.02 + 1 is 131.02) and no 120.00000001.
pub fn number_after(v0: f64, dy_up: f32, fine: bool, step: f64, lo: f64, hi: f64) -> f64 {
    let (n, unit) = if fine { ((dy_up / PX_PER_STEP).trunc() as f64, step / 10.0) } else { (steps(dy_up, false) as f64, step) };
    round_to(v0 + n * unit, unit.min(0.01)).clamp(lo, hi)
}

/// A number stepped by `n` keys (↑ +1, ↓ −1): `step` each, `big` each with Shift.
pub fn number_stepped(v0: f64, n: i64, shift: bool, step: f64, big: f64, lo: f64, hi: f64) -> f64 {
    let unit = if shift { big } else { step };
    round_to(v0 + n as f64 * unit, step.min(unit).min(0.01)).clamp(lo, hi)
}

fn round_to(v: f64, unit: f64) -> f64 {
    if unit <= 0.0 { return v; }
    let places = (-unit.log10()).ceil().max(0.0) as i32;
    let m = 10f64.powi(places);
    (v * m).round() / m
}

/// A tempo's step: a whole BPM, or 0.01 when the press was on its decimals.
pub fn tempo_step(on_decimals: bool) -> f64 { if on_decimals { 0.01 } else { 1.0 } }

/// The signature's numerator after `n` steps: 1 to 32.
pub fn sig_num_after(n0: u32, n: i64) -> u32 { (n0 as i64 + n).clamp(1, 32) as u32 }

/// The denominators a signature goes through, in order.
pub const DENOMS: [u32; 5] = [1, 2, 4, 8, 16];

/// The denominator after `n` steps through `DENOMS` (one it isn't among starts from the nearest below).
pub fn sig_den_after(d0: u32, n: i64) -> u32 {
    let i = DENOMS.iter().rposition(|d| *d <= d0).unwrap_or(0) as i64;
    DENOMS[(i + n).clamp(0, DENOMS.len() as i64 - 1) as usize]
}

/// A part of bars.beats.sixteenths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part { Bar, Beat, Sixteenth }

impl Part {
    /// The part at character `i` of a bars.beats.sixteenths text ("17.2.3"): before the first dot the bar, then the
    /// beat, then the sixteenth (a dot belongs to the part after it).
    pub fn at(text: &str, i: usize) -> Part {
        match text.chars().take(i + 1).filter(|c| *c == '.').count() { 0 => Part::Bar, 1 => Part::Beat, _ => Part::Sixteenth }
    }
    /// Its length in ticks where a bar is `bar` ticks and a beat `beat` (a sixteenth is a quarter of the beat).
    pub fn ticks(self, bar: f64, beat: f64) -> f64 {
        match self { Part::Bar => bar, Part::Beat => beat, Part::Sixteenth => beat / 4.0 }
    }
}

/// A bars.beats.sixteenths value (ticks) after `n` steps of `part`, at least `min` ticks.
pub fn part_after(t0: f64, part: Part, n: i64, bar: f64, beat: f64, min: f64) -> f64 {
    (t0 + n as f64 * part.ticks(bar, beat)).max(min)
}

/// What an arrow key steps on a by-part value: the picked part, a bar with Shift.
pub fn arrow_part(picked: Part, shift: bool) -> Part { if shift { Part::Bar } else { picked } }

/// A bars.beats.sixteenths text ("17.2.3") after `n` steps of the part at character `i` (the dot goes with the part
/// after it), parts kept at 1 or more (0 or more for a length). No carry: the owner reads "1.5.1" in 4/4 as 2.1.1, as
/// typing it does. None when the text isn't one.
pub fn text_part_after(text: &str, i: usize, n: i64, length: bool) -> Option<String> {
    let mut parts: Vec<i64> = text.trim().split('.').map(|p| p.parse::<i64>().ok()).collect::<Option<_>>()?;
    if parts.len() != 3 { return None; }
    let k = match Part::at(text.trim(), i) { Part::Bar => 0, Part::Beat => 1, Part::Sixteenth => 2 };
    let min = if length { 0 } else { 1 };
    parts[k] = (parts[k] + n).max(min);
    Some(format!("{}.{}.{}", parts[0], parts[1], parts[2]))
}

/// A timecode's text ("01:00:59:24", drop-frame with ";" before the frames) after `n` steps of the part under index
/// `i`: hours, minutes, seconds or frames, carried at `fps` frames a second (59:24 + 1 frame is 1:00:00:00), never
/// before 00:00:00:00. None when the text isn't a timecode.
pub fn tc_part_after(text: &str, i: usize, n: i64, fps: u32) -> Option<String> {
    let t = text.trim();
    let fps = fps.max(1) as i64;
    let seps: Vec<(usize, char)> = t.char_indices().filter(|&(_, c)| c == ':' || c == ';').collect();
    if seps.len() != 3 { return None; }
    let p: Vec<i64> = t.split([':', ';']).map(|x| x.parse::<i64>().ok().filter(|_| !x.is_empty() && x.len() <= 3)).collect::<Option<_>>()?;
    let k = seps.iter().take_while(|(j, _)| i > *j).count();
    let unit = [3600 * fps, 60 * fps, fps, 1][k];
    let total = (((p[0] * 60 + p[1]) * 60 + p[2]) * fps + p[3] + n * unit).max(0);
    let (h, rest) = (total / (3600 * fps), total % (3600 * fps));
    let (m, rest) = (rest / (60 * fps), rest % (60 * fps));
    let (sec, mut f) = (rest / fps, rest % fps);
    // Drop frame (29.97 or 59.94 with ";"): frames step through the real frames (59;29 + 1 is 1:00;02, the labels
    // ;00 and ;01 skipped every minute but each tenth; CodeRabbit on #737); a bigger part steps its label and moves
    // off a skipped one.
    let drop = fps / 30 * 2;
    if seps[2].1 == ';' && (fps == 30 || fps == 60) {
        let r = project::timecode::Rate { fps: fps as f64 * 1000.0 / 1001.0, df: true };
        if k == 3 {
            let f0 = project::timecode::tc_to_frames(t, r)?;
            return Some(project::timecode::frames_to_tc((f0 + n as f64).max(0.0), r));
        }
        if sec == 0 && f < drop && m % 10 != 0 { f = drop; }
    }
    Some(format!("{h:02}:{m:02}:{sec:02}{}{f:02}", seps[2].1))
}

/// A number's text ("-3.5 dB", "250") after a drag of `dy_up` points: a step of its last decimal place (Shift: a tenth
/// of that, one more place), the words after it kept. None when it doesn't start with a number.
pub fn text_number_after(text: &str, dy_up: f32, fine: bool) -> Option<String> {
    // A true minus ("−6.0 dB", as gains and volumes read): stepped as "-", given back as it came.
    if let Some(rest) = text.trim().strip_prefix('\u{2212}') {
        return text_number_after(&format!("-{rest}"), dy_up, fine).map(|x| x.strip_prefix('-').map_or(x.clone(), |r| format!("\u{2212}{r}")));
    }
    let t = text.trim();
    let end = t.char_indices().find(|&(j, c)| !(c.is_ascii_digit() || c == '.' || (j == 0 && (c == '-' || c == '+')))).map_or(t.len(), |(j, _)| j);
    let (num, rest) = t.split_at(end);
    let v0: f64 = num.parse().ok()?;
    let places = num.split_once('.').map_or(0, |(_, d)| d.len());
    let step = 10f64.powi(-(places as i32));
    let v = number_after(v0, dy_up, fine, step, f64::MIN, f64::MAX);
    let shown = if fine { places + 1 } else { places };
    Some(format!("{v:.shown$}{rest}"))
}

/// A field's number after `n` arrow steps (a picked value, option 5): its last place a step, Shift ten.
pub fn text_number_stepped(text: &str, n: i64, shift: bool) -> Option<String> {
    // A true minus ("−6.0 dB", as gains and volumes read): stepped as "-", given back as it came.
    if let Some(rest) = text.trim().strip_prefix('\u{2212}') {
        return text_number_stepped(&format!("-{rest}"), n, shift).map(|x| x.strip_prefix('-').map_or(x.clone(), |r| format!("\u{2212}{r}")));
    }
    let t = text.trim();
    let end = t.char_indices().find(|&(j, c)| !(c.is_ascii_digit() || c == '.' || (j == 0 && (c == '-' || c == '+')))).map_or(t.len(), |(j, _)| j);
    let (num, rest) = t.split_at(end);
    let v0: f64 = num.parse().ok()?;
    let places = num.split_once('.').map_or(0, |(_, d)| d.len());
    let step = 10f64.powi(-(places as i32));
    let v = number_stepped(v0, n, shift, step, step * 10.0, f64::MIN, f64::MAX);
    Some(format!("{v:.places$}{rest}"))
}

/// How much of a scaled value one step is (`scaled_step`): about 5 %, so the value doubles every 14 to 16 steps (60
/// points of drag), as Live's time values move: a few ms near 0, tens of ms past a second.
pub const SCALE: f64 = 0.05;

/// A step for a value whose step grows with it (times in ms: fades, pads): `SCALE` of it on 1-2-5 steps, at least
/// `min` (Leo 2026-12-07: a Fade In of 1318 ms moved 1 ms a step).
pub fn scaled_step(v: f64, min: f64) -> f64 {
    let raw = v.abs() * SCALE;
    if raw <= min { return min; }
    let p = 10f64.powf(raw.log10().floor());
    let m = raw / p;
    // The nearest 1, 2 or 5 on a log scale (√2, √10, √50 between them).
    let nice = if m < 2f64.sqrt() { 1.0 } else if m < 10f64.sqrt() { 2.0 } else if m < 50f64.sqrt() { 5.0 } else { 10.0 };
    (nice * p).max(min)
}
/// `n` steps of a scaled value from `v0` (each its own size, landing on its step: 1318 + 1 is 1350), in `lo..=hi`.
pub fn scaled_by(v0: f64, n: i64, min: f64, lo: f64, hi: f64) -> f64 {
    let mut v = v0;
    for _ in 0..n.unsigned_abs().min(10_000) {
        let next = if n > 0 {
            // The next multiple of its step above it.
            let s = scaled_step(v, min);
            ((v / s).floor() + 1.0) * s
        } else {
            // The multiple below it that a step up comes back from: of its own step, or of the smaller step below a
            // change of step size, so a drag up and back meets the same values.
            let s = scaled_step(v, min);
            let c = ((v / s).ceil() - 1.0) * s;
            let s2 = scaled_step(c.max(0.0), min);
            if s2 < s { ((v / s2).ceil() - 1.0) * s2 } else { c }
        };
        v = next.clamp(lo, hi);
        if v == lo || v == hi { break; }
    }
    v
}
/// A scaled value after a drag of `dy_up` points: a step every `PX_PER_STEP`, growing with the value; Shift is fine,
/// a tenth of the step where the press was (at least `min`), the same each step.
pub fn scaled_after(v0: f64, dy_up: f32, fine: bool, min: f64, lo: f64, hi: f64) -> f64 {
    let n = (dy_up / PX_PER_STEP).trunc() as i64;
    if !fine { return scaled_by(v0, n, min, lo, hi); }
    let unit = (scaled_step(v0, min) / 10.0).max(min);
    (((v0 + n as f64 * unit) / unit).round() * unit).clamp(lo, hi)
}
/// Places a number with steps of at least `min` shows (1 → 0, 0.1 → 1).
fn places_of(min: f64) -> usize { if min >= 1.0 { 0 } else { (-min.log10()).ceil().max(0.0) as usize } }
/// Splits "1318 ms" into its number and the words after it.
fn split_num(t: &str) -> Option<(f64, &str)> {
    let t = t.trim();
    let end = t.char_indices().find(|&(j, c)| !(c.is_ascii_digit() || c == '.' || (j == 0 && (c == '-' || c == '+')))).map_or(t.len(), |(j, _)| j);
    let (num, rest) = t.split_at(end);
    Some((num.parse().ok()?, rest))
}
/// A scaled field's text ("1318 ms") after a drag (`scaled_after`), never below 0, the words after it kept.
pub fn text_scaled_after(text: &str, dy_up: f32, fine: bool, min: f64) -> Option<String> {
    let (v0, rest) = split_num(text)?;
    let v = scaled_after(v0, dy_up, fine, min, 0.0, f64::MAX);
    Some(format!("{v:.p$}{rest}", p = places_of(min)))
}
/// A scaled field's text after `n` arrow steps: each its own size (`scaled_by`), Shift ten of them.
pub fn text_scaled_stepped(text: &str, n: i64, shift: bool, min: f64) -> Option<String> {
    let (v0, rest) = split_num(text)?;
    let v = scaled_by(v0, if shift { n * 10 } else { n }, min, 0.0, f64::MAX);
    Some(format!("{v:.p$}{rest}", p = places_of(min)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_true_minus_drags_like_a_minus() {
        assert_eq!(text_number_stepped("\u{2212}6.0 dB", 1, false).as_deref(), Some("\u{2212}5.9 dB"));
        assert_eq!(text_number_after("\u{2212}0.1", 8.0, false).as_deref(), Some("0.1"), "past zero it reads plainly");
    }
    #[test]
    fn a_timecode_drags_the_part_under_the_press_with_carry() {
        assert_eq!(tc_part_after("01:00:59:24", 10, 1, 25).as_deref(), Some("01:01:00:00"), "a frame up carries");
        assert_eq!(tc_part_after("01:00:59:24", 0, 1, 25).as_deref(), Some("02:00:59:24"), "the hours");
        assert_eq!(tc_part_after("01:00:59:24", 4, -1, 25).as_deref(), Some("00:59:59:24"), "a minute down borrows");
        assert_eq!(tc_part_after("00:00:00:05", 7, -3, 30).as_deref(), Some("00:00:00:00"), "never before zero");
        assert_eq!(tc_part_after("00:59:59;29", 10, 1, 30).as_deref(), Some("01:00:00;00"), "drop-frame keeps its ;");
        assert_eq!(tc_part_after("17.2.3", 0, 1, 25), None, "bars are not timecode");
    }
    /// Drop frame steps real frames: across a minute the labels ;00 and ;01 (;00-;03 at 59.94) are skipped, but not on
    /// each tenth minute; every result reads back (CodeRabbit on #737).
    #[test]
    fn a_drop_frame_timecode_steps_through_real_frames() {
        let at = |t: &str, n: i64, fps: u32| tc_part_after(t, 10, n, fps);
        // 29.97 DF
        assert_eq!(at("00:00:59;29", 1, 30).as_deref(), Some("00:01:00;02"), "a minute boundary skips ;00 and ;01");
        assert_eq!(at("00:01:00;02", -1, 30).as_deref(), Some("00:00:59;29"), "and back");
        assert_eq!(at("00:09:59;29", 1, 30).as_deref(), Some("00:10:00;00"), "the tenth minute keeps ;00");
        assert_eq!(at("00:10:00;00", -1, 30).as_deref(), Some("00:09:59;29"));
        assert_eq!(at("00:10:59;29", 1, 30).as_deref(), Some("00:11:00;02"));
        assert_eq!(at("00:19:59;29", 1, 30).as_deref(), Some("00:20:00;00"));
        assert_eq!(at("00:00:59;28", 3, 30).as_deref(), Some("00:01:00;03"), "several frames at once");
        // 59.94 DF: four labels a minute
        assert_eq!(at("00:00:59;59", 1, 60).as_deref(), Some("00:01:00;04"));
        assert_eq!(at("00:01:00;04", -1, 60).as_deref(), Some("00:00:59;59"));
        assert_eq!(at("00:29:59;59", 1, 60).as_deref(), Some("00:30:00;00"), "the tenth minute keeps ;00");
        assert_eq!(at("00:30:59;59", 1, 60).as_deref(), Some("00:31:00;04"));
        // A bigger part lands off a skipped label; non-drop is unchanged.
        assert_eq!(tc_part_after("00:00:59;00", 7, 1, 30).as_deref(), Some("00:01:00;02"), "a second up to a skipped label");
        assert_eq!(tc_part_after("00:00:00;01", 4, 1, 30).as_deref(), Some("00:01:00;02"), "a minute up to a skipped label");
        assert_eq!(tc_part_after("00:09:00;01", 4, 1, 30).as_deref(), Some("00:10:00;01"), "the tenth minute keeps it");
        assert_eq!(at("00:00:59:29", 1, 30).as_deref(), Some("00:01:00:00"), "non-drop counts every label");
        // Every step from every frame of a stretch round each kind of minute reads back.
        for fps in [30u32, 60] {
            let r = project::timecode::Rate { fps: fps as f64 * 1000.0 / 1001.0, df: true };
            for start in [0.0, 17_000.0, 35_960.0] {
                for k in 0..(fps as i64 * 130) {
                    let t = project::timecode::frames_to_tc(start + k as f64, r);
                    let up = at(&t, 1, fps).unwrap();
                    assert_eq!(project::timecode::tc_to_frames(&up, r), Some(start + k as f64 + 1.0), "{t} + 1 = {up}");
                }
            }
        }
    }
    use super::*;

    #[test]
    fn a_fields_text_drags_by_the_part_under_the_press_or_by_its_last_place() {
        assert_eq!(text_part_after("17.2.3", 0, 2, false).as_deref(), Some("19.2.3"));
        assert_eq!(text_part_after("17.2.3", 3, -5, false).as_deref(), Some("17.1.3"), "a position's parts stay at 1 or more");
        assert_eq!(text_part_after("4.0.0", 4, -1, true).as_deref(), Some("4.0.0"), "a length's at 0 or more");
        assert_eq!(text_part_after("4.0.0", 5, 3, true).as_deref(), Some("4.0.3"));
        assert_eq!(text_part_after("Bass", 0, 1, false), None);
        assert_eq!(text_number_after("250", 8.0, false).as_deref(), Some("252"));
        assert_eq!(text_number_after("-3.5 dB", -4.0, false).as_deref(), Some("-3.6 dB"));
        assert_eq!(text_number_after("10", 4.0, true).as_deref(), Some("10.1"), "Shift: a tenth, one more place");
        assert_eq!(text_number_stepped("-3.5 dB", 2, false).as_deref(), Some("-3.3 dB"), "arrows: the last place a step");
        assert_eq!(text_number_stepped("250", -1, true).as_deref(), Some("240"), "Shift: ten steps");
        assert_eq!(text_number_after("Bass", 4.0, false), None);
    }

    #[test]
    fn a_drag_counts_whole_steps_up_and_down_and_shift_takes_ten_times_the_travel() {
        assert_eq!(steps(3.9, false), 0);
        assert_eq!(steps(4.0, false), 1);
        assert_eq!(steps(41.0, false), 10);
        assert_eq!(steps(-8.5, false), -2);
        assert_eq!(steps(39.0, true), 0);
        assert_eq!(steps(40.0, true), 1);
    }

    #[test]
    fn a_tempo_drags_by_whole_bpm_by_hundredths_on_its_decimals_and_by_tenths_with_shift() {
        assert_eq!(number_after(120.0, 20.0, false, tempo_step(false), 20.0, 999.0), 125.0);
        assert_eq!(number_after(120.0, -8.0, false, tempo_step(false), 20.0, 999.0), 118.0);
        assert_eq!(number_after(120.0, 12.0, true, tempo_step(false), 20.0, 999.0), 120.3);
        assert_eq!(number_after(120.5, 8.0, false, tempo_step(true), 20.0, 999.0), 120.52);
        assert_eq!(number_after(21.0, -400.0, false, 1.0, 20.0, 999.0), 20.0, "kept in range");
    }

    #[test]
    fn arrows_step_a_number_and_shift_takes_the_big_step() {
        assert_eq!(number_stepped(120.0, 2, false, 1.0, 10.0, 20.0, 999.0), 122.0);
        assert_eq!(number_stepped(120.0, -1, true, 1.0, 10.0, 20.0, 999.0), 110.0);
    }

    #[test]
    fn a_signature_drags_its_numerator_and_its_denominator_through_powers_of_two() {
        assert_eq!(sig_num_after(4, 3), 7);
        assert_eq!(sig_num_after(2, -5), 1);
        assert_eq!(sig_num_after(30, 5), 32);
        assert_eq!(sig_den_after(4, 1), 8);
        assert_eq!(sig_den_after(4, -2), 1);
        assert_eq!(sig_den_after(16, 3), 16);
        assert_eq!(sig_den_after(32, -1), 8, "an unlisted 32 starts from 16");
    }

    #[test]
    fn the_part_under_the_press_moves_alone() {
        assert_eq!(Part::at("17.2.3", 0), Part::Bar);
        assert_eq!(Part::at("17.2.3", 1), Part::Bar);
        assert_eq!(Part::at("17.2.3", 2), Part::Beat);
        assert_eq!(Part::at("17.2.3", 3), Part::Beat);
        assert_eq!(Part::at("17.2.3", 5), Part::Sixteenth);
        let (bar, beat) = (3840.0, 960.0);
        assert_eq!(part_after(0.0, Part::Bar, 2, bar, beat, 0.0), 7680.0);
        assert_eq!(part_after(3840.0, Part::Beat, -1, bar, beat, 0.0), 2880.0);
        assert_eq!(part_after(240.0, Part::Sixteenth, -3, bar, beat, 0.0), 0.0, "never before the start");
        assert_eq!(part_after(960.0, Part::Sixteenth, -9, bar, beat, 240.0), 240.0, "a length stays a sixteenth");
        assert_eq!(arrow_part(Part::Sixteenth, true), Part::Bar);
        assert_eq!(arrow_part(Part::Beat, false), Part::Beat);
    }

    #[test]
    fn a_time_steps_by_its_size_on_1_2_5_steps() {
        assert_eq!(scaled_step(0.0, 1.0), 1.0, "at least the smallest step");
        assert_eq!(scaled_step(20.0, 1.0), 1.0);
        assert_eq!(scaled_step(122.0, 1.0), 5.0);
        assert_eq!(scaled_step(1318.0, 1.0), 50.0);
        assert_eq!(scaled_step(10_000.0, 1.0), 500.0);
        assert_eq!(scaled_by(1318.0, 1, 1.0, 0.0, f64::MAX), 1350.0, "lands on its step");
        assert_eq!(scaled_by(1318.0, -1, 1.0, 0.0, f64::MAX), 1300.0, "or the one below");
        assert_eq!(scaled_by(3.0, -10, 1.0, 0.0, f64::MAX), 0.0, "never below 0");
    }
    #[test]
    fn a_fade_drag_covers_its_range_in_a_few_hundred_points() {
        // The complaint: 1318 ms moved 1 ms each 4 points. Now 100 points up is about three times it, down to 0 in 450.
        let up = scaled_after(1318.0, 100.0, false, 1.0, 0.0, f64::MAX);
        assert!(up > 2500.0 && up < 5000.0, "{up}");
        let gone = scaled_after(1318.0, -480.0, false, 1.0, 0.0, f64::MAX);
        assert_eq!(gone, 0.0);
        // From 0: whole ms for the first 30 (short fades want them), then growing: a second in under 450 points.
        assert_eq!(scaled_after(0.0, 80.0, false, 1.0, 0.0, f64::MAX), 20.0);
        let from0 = scaled_after(0.0, 440.0, false, 1.0, 0.0, f64::MAX);
        assert!(from0 > 1000.0 && from0 < 2000.0, "0 to a long fade in one drag: {from0}");
        // Every step goes the way of the drag, up and down the whole range.
        let mut last = 0.0;
        for i in 1..200 { let v = scaled_after(0.0, i as f32 * PX_PER_STEP, false, 1.0, 0.0, f64::MAX); assert!(v > last, "step {i}"); last = v; }
        for i in 1..200 { let v = scaled_by(last, -1, 1.0, 0.0, f64::MAX); assert!(v < last || last == 0.0, "down {i}"); last = v; }
    }
    #[test]
    fn up_then_back_down_meets_the_same_values() {
        let mut v = 0.0;
        let mut seen = vec![v];
        for _ in 0..120 { v = scaled_by(v, 1, 1.0, 0.0, f64::MAX); seen.push(v); }
        for want in seen.iter().rev().skip(1) { v = scaled_by(v, -1, 1.0, 0.0, f64::MAX); assert_eq!(v, *want); }
    }
    #[test]
    fn shift_fine_is_a_tenth_of_the_step_and_whole_ms_stay_whole() {
        assert_eq!(scaled_after(1318.0, 4.0, true, 1.0, 0.0, f64::MAX), 1325.0, "a 5 ms step at 1318");
        assert_eq!(scaled_after(122.0, 4.0, true, 1.0, 0.0, f64::MAX), 123.0, "at least 1 ms");
        assert_eq!(text_scaled_after("1318", 4.0, true, 1.0).as_deref(), Some("1325"), "no decimals on ms");
        assert_eq!(text_scaled_after("122 ms", 8.0, false, 1.0).as_deref(), Some("130 ms"), "the unit kept");
        assert_eq!(text_scaled_stepped("1318", 1, false, 1.0).as_deref(), Some("1350"));
        assert_eq!(text_scaled_stepped("1318", 1, true, 1.0), text_scaled_after("1318", 40.0, false, 1.0), "Shift ↑ is ten steps");
        assert_eq!(text_scaled_after("Bass", 4.0, false, 1.0), None);
    }
}
