//! Moving around with the mouse, beyond the wheel (web main.tsx pointerdown/pointermove "zoom" and "pan" drags,
//! `waveZoomBy`, `magnetFor`, `rangeFlag`, `stopReturns`): a drag on the bar numbers zooms and scrolls as in Live,
//! Space-drag or the middle button grabs the view, Waveform Zoom draws the waves taller, snap targets beyond the
//! grid, the selection's flags on the ruler with typed Start, End and Length, and Stop Returns to Play Start.
//! Beats and pixels only; no window in here.
use crate::nav::Zoom;
use std::sync::atomic::{AtomicU32, Ordering};

// ---------- The bar numbers: drag to zoom and scroll (Live) ----------

/// How much one pixel of vertical drag zooms (the web's `exp(dy * 0.012)`).
pub const ZOOM_PER_PX: f64 = 0.012;
/// A press that stays within this many pixels is a click (it moves the playhead).
pub const DEAD_PX: f32 = 3.0;

/// A press on the bar numbers: the beat under it stays under the pointer while it moves. Down zooms in, up zooms
/// out, sideways scrolls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RulerDrag {
    x0: f32,
    y0: f32,
    anchor: f64,
    ppb0: f64,
    pub moved: bool,
    /// The view when it was pressed (Zoom Back goes here).
    pub from: Zoom,
}

impl RulerDrag {
    /// `x`, `y` in pixels (x from the lanes' left edge), `anchor` the beat under the press.
    pub fn new(x: f32, y: f32, anchor: f64, from: Zoom) -> RulerDrag {
        RulerDrag { x0: x, y0: y, anchor, ppb0: from.ppb, moved: false, from }
    }
    /// The view for the pointer at (`x`, `y`); None while it is still a click.
    pub fn step(&mut self, x: f32, y: f32, min: f64, max: f64) -> Option<Zoom> {
        if !self.moved && (x - self.x0).abs() < DEAD_PX && (y - self.y0).abs() < DEAD_PX { return None; }
        self.moved = true;
        let ppb = (self.ppb0 * ((y - self.y0) as f64 * ZOOM_PER_PX).exp()).clamp(min, max);
        Some(Zoom { x_beats: (self.anchor - x as f64 / ppb).max(0.0), ppb })
    }
}

// ---------- The hand: Space-drag, middle button ----------

/// The view grabbed at a point: it follows the pointer both ways.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grab {
    x0: f32,
    y0: f32,
    x_beats0: f64,
    y_px0: f32,
}

impl Grab {
    pub fn new(x: f32, y: f32, x_beats: f64, y_px: f32) -> Grab { Grab { x0: x, y0: y, x_beats0: x_beats, y_px0: y_px } }
    /// (first beat shown, rows' scroll) with the pointer at (`x`, `y`) at `ppb` pixels a beat. The caller clamps.
    pub fn step(&self, x: f32, y: f32, ppb: f64) -> (f64, f32) {
        ((self.x_beats0 - (x - self.x0) as f64 / ppb).max(0.0), self.y_px0 - (y - self.y0))
    }
}

// ---------- Waveform Zoom ----------

/// The tallest waveform zoom (Pro Tools' waveform zoom: only the picture is taller, not the sound).
pub const WAVE_MAX: f32 = 64.0;
/// A key's step (Cmd+Option+] and [).
pub const WAVE_KEY: f32 = 1.5;
static WAVE: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0

/// How much taller the waveforms draw now (1 = real height).
pub fn wave_zoom() -> f32 { f32::from_bits(WAVE.load(Ordering::Relaxed)) }
pub fn set_wave_zoom(z: f32) { WAVE.store(z.clamp(1.0, WAVE_MAX).to_bits(), Ordering::Relaxed) }
/// `z` zoomed by the factor `f` (0 puts it back to 1), within 1 to 64.
pub fn wave_by(z: f32, f: f32) -> f32 { if f == 0.0 { 1.0 } else { (z * f).clamp(1.0, WAVE_MAX) } }
/// Option+Shift+wheel: the factor for a wheel's `delta` (pixels, either way).
pub fn wave_wheel(delta: f32) -> f32 { (-delta.clamp(-25.0, 25.0) * 0.006).exp() }
/// What the status says after a change.
pub fn wave_words(z: f32) -> String {
    if z <= 1.0 { "Waveforms at their real height.".into() }
    else { format!("Waveforms drawn {}× taller: what you hear doesn't change.", if z >= 10.0 { format!("{}", z.round()) } else { format!("{z:.1}") }) }
}
/// A waveform value (-1..1) as drawn at zoom `z`: taller, but never out of the clip.
pub fn wave_draw(v: f32, z: f32) -> f32 { (v * z).clamp(-1.0, 1.0) }

// ---------- Snap targets beyond the grid ----------

/// What an edge snaps to besides the grid and the picture's cut marks (Ardour's snap targets, web `magnetFor`):
/// other clips' starts and ends, sections, the loop's ends and the playhead, inside `lo..=hi` (the view, with a
/// little room). `clips` are (id, start, end) in beats and `skip` the ids being dragged.
pub fn targets<'a>(
    clips: impl IntoIterator<Item = (&'a str, f64, f64)>,
    skip: &[String],
    sections: &[f64],
    looped: Option<(f64, f64)>,
    playhead: f64,
    lo: f64,
    hi: f64,
) -> Vec<f64> {
    let mut out = Vec::new();
    for (id, s, e) in clips {
        if skip.iter().any(|k| k == id) { continue; }
        out.push(s);
        out.push(e);
    }
    out.extend_from_slice(sections);
    if let Some((s, e)) = looped.filter(|(s, e)| e > s) { out.push(s); out.push(e); }
    out.push(playhead);
    out.retain(|t| *t >= lo && *t <= hi);
    out.sort_by(f64::total_cmp);
    out.dedup();
    out
}

// ---------- The selection's flags on the ruler ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag { Start, End }

/// Which flag a press at (`x`, `y`) takes: the flags sit at the top of the bar numbers (`top`), a 7 px triangle each,
/// the start's to the right of `xs` and the end's to the left of `xe`. Each takes presses `hit::REACH` around its
/// middle (Leo 2026-12-04, hit size), down to `FLAG_H` under the top; two flags close together share by nearness.
pub fn flag_at(x: f32, y: f32, xs: f32, xe: f32, top: f32) -> Option<Flag> {
    if y < top || y > top + FLAG_H { return None; }
    crate::hit::nearest([(Flag::Start, x - (xs + FLAG_MID)), (Flag::End, x - (xe - FLAG_MID))])
}
/// A flag's middle from its line (the 7 px triangle's), across and down.
pub const FLAG_MID: f32 = 2.0;
/// How far under the bar numbers' top a flag takes a press: its middle and a reach.
pub const FLAG_H: f32 = FLAG_MID + crate::hit::REACH;

/// What a press at the top of the bar numbers takes: a flag of the selected time, or the playhead's triangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulerMark { Flag(Flag), Playhead }
/// The playhead's triangle is 7 x 5 px under the sections strip: its middle this far down.
pub const HEAD_MID: f32 = 2.5;
/// The mark at (`x`, `y`): the flags at `range` (None: no selected time), the playhead's triangle at `head` (px), the
/// nearest winning. `top` is the bar numbers' top.
pub fn ruler_mark(x: f32, y: f32, top: f32, range: Option<(f32, f32)>, head: f32) -> Option<RulerMark> {
    let mut marks = vec![];
    if let Some((xs, xe)) = range.filter(|_| y >= top && y <= top + FLAG_H) {
        marks.push((RulerMark::Flag(Flag::Start), x - (xs + FLAG_MID)));
        marks.push((RulerMark::Flag(Flag::End), x - (xe - FLAG_MID)));
    }
    if y >= top && y <= top + HEAD_MID + crate::hit::REACH { marks.push((RulerMark::Playhead, x - (head + 0.5))); }
    crate::hit::nearest(marks)
}

/// One of the info bar's typed numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeEdit { Start, End, Length }

/// The selection (`s`, `e` ticks) after typing `t` ticks (a place for Start and End, a length for Length).
pub fn typed_range(s: f64, e: f64, which: RangeEdit, t: f64) -> Result<(f64, f64), &'static str> {
    let (s, e) = match which {
        RangeEdit::Start => (t, e),
        RangeEdit::End => (s, t),
        RangeEdit::Length => (s, s + t),
    };
    if s < 0.0 || e <= s { return Err("The selection would end before it starts."); }
    Ok((s, e))
}

// ---------- Stop returns to play start ----------

/// Where a Stop leaves the playhead: where play started when Stop Returns to Play Start is on (Pro Tools'
/// Control+N), else where it was heard.
pub fn stop_place(returns: bool, started: Option<f64>, heard: f64) -> f64 {
    if returns { started.unwrap_or(heard) } else { heard }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_press_on_the_bar_numbers_is_a_click() {
        let mut d = RulerDrag::new(100.0, 10.0, 8.0, Zoom { x_beats: 0.0, ppb: 12.0 });
        assert_eq!(d.step(101.0, 11.0, 1.0, 500.0), None);
        assert!(!d.moved);
    }

    #[test]
    fn dragging_down_zooms_in_and_the_beat_under_the_pointer_stays() {
        let mut d = RulerDrag::new(120.0, 10.0, 10.0, Zoom { x_beats: 0.0, ppb: 12.0 });
        let z = d.step(120.0, 60.0, 1.0, 500.0).unwrap();
        assert!(z.ppb > 12.0);
        assert!((z.x_beats + 120.0 / z.ppb - 10.0).abs() < 1e-9);
        let out = d.step(120.0, -30.0, 1.0, 500.0).unwrap();
        assert!(out.ppb < 12.0);
    }

    #[test]
    fn the_ruler_drag_scrolls_sideways_and_respects_the_limits() {
        let mut d = RulerDrag::new(200.0, 10.0, 20.0, Zoom { x_beats: 10.0, ppb: 10.0 });
        let z = d.step(100.0, 10.0, 1.0, 500.0).unwrap(); // left: the beat under the press follows the pointer
        assert_eq!(z.ppb, 10.0);
        assert!((z.x_beats - 10.0).abs() < 1e-9);
        let far = d.step(100.0, 4000.0, 1.0, 50.0).unwrap();
        assert_eq!(far.ppb, 50.0);
        let back = d.step(5000.0, 10.0, 1.0, 50.0).unwrap();
        assert_eq!(back.x_beats, 0.0);
    }

    #[test]
    fn the_hand_follows_the_pointer() {
        let g = Grab::new(300.0, 200.0, 16.0, 40.0);
        assert_eq!(g.step(250.0, 210.0, 10.0), (21.0, 30.0));
        assert_eq!(g.step(900.0, 200.0, 10.0).0, 0.0);
    }

    #[test]
    fn waveform_zoom_stays_between_1_and_64() {
        assert_eq!(wave_by(1.0, 1.0 / WAVE_KEY), 1.0);
        assert_eq!(wave_by(1.0, WAVE_KEY), 1.5);
        assert_eq!(wave_by(60.0, WAVE_KEY), WAVE_MAX);
        assert_eq!(wave_by(12.0, 0.0), 1.0);
        assert!(wave_wheel(10.0) < 1.0 && wave_wheel(-10.0) > 1.0);
        assert_eq!(wave_wheel(1000.0), wave_wheel(25.0));
        assert_eq!(wave_draw(0.4, 4.0), 1.0);
        assert_eq!(wave_draw(-0.1, 2.0), -0.2);
    }

    #[test]
    fn waveform_zoom_words_say_the_sound_is_the_same() {
        assert_eq!(wave_words(1.0), "Waveforms at their real height.");
        assert!(wave_words(2.25).contains("2.2× taller") || wave_words(2.25).contains("2.3× taller"));
        assert!(wave_words(24.0).contains("24× taller"));
    }

    #[test]
    fn the_shared_waveform_zoom_clamps() {
        set_wave_zoom(100.0);
        assert_eq!(wave_zoom(), WAVE_MAX);
        set_wave_zoom(1.0);
        assert_eq!(wave_zoom(), 1.0);
    }

    #[test]
    fn snap_targets_skip_what_is_dragged_and_what_is_off_screen() {
        let clips = [("a", 0.0, 4.0), ("b", 6.0, 10.0), ("far", 500.0, 504.0)];
        let t = targets(clips, &["a".to_string()], &[8.0], Some((2.0, 12.0)), 6.0, 0.0, 100.0);
        assert_eq!(t, vec![2.0, 6.0, 8.0, 10.0, 12.0]); // b's ends, the section, the loop's ends, the playhead (6 once)
        let none = targets(clips, &[], &[], Some((5.0, 5.0)), 50.0, 20.0, 40.0);
        assert!(none.is_empty()); // an empty loop is no target
    }

    #[test]
    fn flags_take_presses_at_the_top_of_the_bar_numbers() {
        assert_eq!(flag_at(101.0, 20.0, 100.0, 300.0, 18.0), Some(Flag::Start));
        assert_eq!(flag_at(295.0, 20.0, 100.0, 300.0, 18.0), Some(Flag::End));
        assert_eq!(flag_at(200.0, 20.0, 100.0, 300.0, 18.0), None);
        assert_eq!(flag_at(101.0, 40.0, 100.0, 300.0, 18.0), None);
        // Close together: the left half takes the start, the right half the end.
        assert_eq!(flag_at(104.0, 20.0, 100.0, 108.0, 18.0), Some(Flag::Start));
        assert_eq!(flag_at(106.0, 20.0, 100.0, 108.0, 18.0), Some(Flag::End));
        // 7 px off a flag's middle still takes it (hit size); the playhead's triangle too, the nearest winning.
        assert_eq!(flag_at(100.0 + FLAG_MID - 7.0, 20.0, 100.0, 300.0, 18.0), Some(Flag::Start));
        assert_eq!(ruler_mark(207.5, 20.0, 18.0, Some((100.0, 300.0)), 200.0), Some(RulerMark::Playhead));
        assert_eq!(ruler_mark(104.0, 20.0, 18.0, Some((100.0, 300.0)), 108.0), Some(RulerMark::Flag(Flag::Start)));
        assert_eq!(ruler_mark(150.0, 20.0, 18.0, Some((100.0, 300.0)), 200.0), None);
    }

    #[test]
    fn typed_start_end_and_length() {
        assert_eq!(typed_range(100.0, 500.0, RangeEdit::Start, 200.0), Ok((200.0, 500.0)));
        assert_eq!(typed_range(100.0, 500.0, RangeEdit::End, 900.0), Ok((100.0, 900.0)));
        assert_eq!(typed_range(100.0, 500.0, RangeEdit::Length, 50.0), Ok((100.0, 150.0)));
        assert!(typed_range(100.0, 500.0, RangeEdit::Start, 600.0).is_err());
        assert!(typed_range(100.0, 500.0, RangeEdit::End, 100.0).is_err());
        assert!(typed_range(100.0, 500.0, RangeEdit::Length, 0.0).is_err());
    }

    #[test]
    fn stop_returns_only_when_it_is_on_and_play_had_started() {
        assert_eq!(stop_place(false, Some(4.0), 9.5), 9.5);
        assert_eq!(stop_place(true, Some(4.0), 9.5), 4.0);
        assert_eq!(stop_place(true, None, 9.5), 9.5);
    }
}
