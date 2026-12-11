//! Loop Playback (web main.tsx `toggleLoop`, `setLoopEdge`, `loopSelection`, the play strip's loop drag; canvas.ts
//! `loopLabel`): this person's loop, in beats, never shared. The ruler is two rows (Leo 2026-12-03, "make top ruler
//! same size as time ruler"): sections (0 to `MARKERS_H`), then one row as tall as the time ruler (to `BARS_END`, the
//! ruler's foot) with the bar numbers, the loop brace over them, the punch range and dropouts.

/// Where the ruler's strips end, from its top (canvas.ts MARKERS_H, BARS_END).
pub const MARKERS_H: f32 = 18.0;
pub const BARS_END: f32 = MARKERS_H + 18.0;
/// The bar row's foot: a drag there draws a new loop (elsewhere in the row it zooms and scrolls).
pub const LOOP_BAND: f32 = 6.0;
/// How near (px) a press must be to a brace end to drag that end (main.tsx `loopEdge`; `hit::REACH` since the hit size
/// rule, Leo 2026-12-04).
pub const EDGE_GRAB: f32 = crate::hit::REACH;
/// The brace's middle above the bar row's foot (it is drawn 4 px tall, a px above the foot): over the brace the strip
/// takes presses a reach above it (`in_strip`).
pub const BRACE_MID: f32 = 3.0;
/// A press outside the loop draws a new one only after it is held this long (ms) or moved (main.tsx `loopHold`):
/// a quick click plays from there.
pub const HOLD_MS: u128 = 300;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Loop {
    pub on: bool,
    pub s: f64,
    pub e: f64,
}

impl Loop {
    /// A loop has been set (it may be off).
    pub fn has(&self) -> bool { self.e > self.s }
    /// The engine loops it.
    pub fn heard(&self) -> bool { self.on && self.has() }
    /// L with no selected time: on or off; with no loop yet, four bars from the bar `at` is in.
    pub fn toggle(self, at: f64, bar: f64) -> Loop {
        if !self.has() {
            let b = (at.max(0.0) / bar + 1e-9).floor() * bar;
            return Loop { on: true, s: b, e: b + 4.0 * bar };
        }
        Loop { on: !self.on, ..self }
    }
    /// L with selected time: loops it, or turns the loop off when it already is that loop.
    pub fn selection(self, s: f64, e: f64) -> Loop {
        if self.on && (self.s - s).abs() < 1e-9 && (self.e - e).abs() < 1e-9 { Loop { on: false, ..self } } else { Loop { on: true, s, e } }
    }
    /// Set Loop Start (I) or Set Loop End (O) at `at`: the other end stays when it can, else the loop keeps its length
    /// (four bars when there is none). None when the end would be at the very start.
    pub fn edge(self, start: bool, at: f64, bar: f64) -> Option<Loop> {
        let at = at.max(0.0);
        let len = if self.has() { self.e - self.s } else { 4.0 * bar };
        if start {
            Some(Loop { s: at, e: if self.has() && self.e > at { self.e } else { at + len }, ..self })
        } else if at <= 0.0 {
            None
        } else {
            Some(Loop { s: if self.has() && self.s < at { self.s } else { (at - len).max(0.0) }, e: at, ..self })
        }
    }
    /// The brace's words: whole bars ("4 bars"), else bars.beats.sixteenths as in the toolbar's Length.
    pub fn label(&self, bar: f64) -> String {
        let whole = |b: f64| (b - b.round()).abs() < 1e-6;
        let (b0, b1) = (self.s / bar, self.e / bar);
        if whole(b0) && whole(b1) {
            let n = (b1 - b0).round() as i64;
            return format!("{n} bar{}", if n == 1 { "" } else { "s" });
        }
        let len = self.e - self.s;
        let bars = (len / bar + 1e-9).floor();
        let beats = ((len - bars * bar) + 1e-9).floor();
        let six = ((len - bars * bar - beats) * 4.0).round();
        format!("{bars}.{beats}.{six}")
    }
    /// Live's keys on a picked brace: moved by `by` beats (← → a grid step, ↑ ↓ its own length), never before 0.
    pub fn moved(self, by: f64) -> Loop {
        let by = by.max(-self.s);
        Loop { s: self.s + by, e: self.e + by, ..self }
    }
    /// Cmd+↑ / ↓ (times 2 or 0.5) and Cmd+→ / ← (plus or minus a grid step): the start stays, the length changes,
    /// never below `min`. None when there is no loop.
    pub fn resized(self, len: impl Fn(f64) -> f64, min: f64) -> Option<Loop> {
        self.has().then(|| Loop { e: self.s + len(self.e - self.s).max(min), ..self })
    }
    pub fn to_json(&self) -> serde_json::Value { serde_json::json!({ "on": self.on, "s": self.s, "e": self.e }) }
    pub fn from_json(v: &serde_json::Value) -> Option<Loop> {
        let l = Loop { on: v.get("on")?.as_bool()?, s: v.get("s")?.as_f64()?, e: v.get("e")?.as_f64()? };
        (l.s >= 0.0 && l.e >= l.s).then_some(l)
    }
}

/// What a press in the play strip takes hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grab {
    /// One end of the brace; the other stays (it holds that end's beat).
    End { other: f64 },
    /// Inside the loop: the whole loop moves, held `at` beats after its start.
    Move { at: f64 },
    /// Outside it: a new loop from the press (once held or moved), else a click plays from there.
    New { from: f64 },
}

/// A press at `x` (px, `x_of` places a beat) over `beat` (`snapped` on the grid) in the play strip.
pub fn grab(l: Loop, x: f32, beat: f64, snapped: f64, x_of: impl Fn(f64) -> f32) -> Grab {
    if l.has() {
        // The nearer end, when either is in reach.
        if let Some(other) = crate::hit::nearest([(l.e, x - x_of(l.s)), (l.s, x - x_of(l.e))]) { return Grab::End { other }; }
        if beat > l.s && beat < l.e { return Grab::Move { at: beat - l.s }; }
    }
    Grab::New { from: snapped }
}

/// Is a press `up` px above the bar row's foot, at `x`, in the loop's strip? Its foot (`LOOP_BAND`) everywhere, and over
/// the brace (`brace`: its ends in px, None without a loop) a reach above the brace's middle, so the 4 px brace and its
/// ends take presses over at least `hit::HIT` (Leo 2026-12-04, hit size).
pub fn in_strip(up: f32, x: f32, brace: Option<(f32, f32)>) -> bool {
    if up <= 0.0 { return false; }
    up <= LOOP_BAND || brace.is_some_and(|(a, b)| x >= a - EDGE_GRAB && x <= b + EDGE_GRAB && up <= BRACE_MID + crate::hit::REACH)
}

/// The loop while dragging: `beat` is where the pointer is now and `snapped` that on the grid. None while a new
/// loop has no length yet.
pub fn drag(l0: Loop, g: Grab, beat: f64, snapped: impl Fn(f64) -> f64) -> Option<Loop> {
    match g {
        Grab::End { other } | Grab::New { from: other } => {
            let t = snapped(beat).max(0.0);
            ((t - other).abs() > 1e-9).then(|| Loop { on: true, s: t.min(other), e: t.max(other) })
        }
        Grab::Move { at } => {
            let s = snapped(beat - at).max(0.0);
            Some(Loop { on: true, s, e: s + (l0.e - l0.s) })
        }
    }
}

/// The next place after (dir 1) or before (dir -1) `from` among `stops` (Live's Option+arrows: clip edges and
/// sections), a tick apart at least.
pub fn next_stop(stops: &[f64], from: f64, dir: i32) -> Option<f64> {
    const TICK: f64 = 1.0 / 960.0;
    if dir > 0 { stops.iter().copied().filter(|s| *s > from + TICK / 2.0).min_by(f64::total_cmp) }
    else { stops.iter().copied().filter(|s| *s < from - TICK / 2.0).max_by(f64::total_cmp) }
}

/// Launch Quantize (the toolbar's Nudge in Session View, `meta.launchQ`: "none", "1/16" … "1/4", "1" … "8" bars) in
/// beats, with bars `bar` beats long. 0 for None.
pub fn launch_q_beats(q: &str, bar: f64) -> f64 {
    match q {
        "none" => 0.0,
        q => match q.strip_prefix("1/") {
            Some(d) => 4.0 / d.parse::<f64>().unwrap_or(4.0),
            None => q.parse::<f64>().unwrap_or(1.0) * bar,
        },
    }
}

/// A click on the bar numbers while playing (Live's scrub area, issue #831): the jump waits for the next Launch Quantize
/// step `q` beats after `now` and lands on `to` rounded down to a step, so the music keeps its place in the bar.
/// Returns (when, where) in beats; None with no quantize: jump at once to `to`.
pub fn scrub_jump(now: f64, to: f64, q: f64) -> Option<(f64, f64)> {
    if q <= 0.0 { return None; }
    let step = |b: f64| (b / q + 1e-9).floor() * q;
    Some((step(now.max(0.0)) + q, step(to.max(0.0))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scrub_click_while_playing_waits_for_the_next_launch_quantize_step() {
        assert_eq!(launch_q_beats("1", BAR), 4.0);
        assert_eq!(launch_q_beats("2", BAR), 8.0);
        assert_eq!(launch_q_beats("1/4", BAR), 1.0);
        assert_eq!(launch_q_beats("1/16", BAR), 0.25);
        assert_eq!(launch_q_beats("none", BAR), 0.0);
        // 1 Bar: playing at beat 5.5 (bar 2), a click at beat 21.3 (bar 6) jumps at beat 8 to beat 20.
        assert_eq!(scrub_jump(5.5, 21.3, 4.0), Some((8.0, 20.0)));
        // On a bar line already: the next one.
        assert_eq!(scrub_jump(8.0, 2.0, 4.0), Some((12.0, 0.0)));
        // 1/4: the next beat, to the clicked beat.
        assert_eq!(scrub_jump(5.5, 21.3, 1.0), Some((6.0, 21.0)));
        assert_eq!(scrub_jump(5.5, 21.3, 0.0), None, "None: at once");
    }

    #[test]
    fn live_brace_keys_move_and_size_the_loop() {
        let l = Loop { on: true, s: 4.0, e: 8.0 };
        assert_eq!(l.moved(4.0), Loop { on: true, s: 8.0, e: 12.0 });
        assert_eq!(l.moved(-10.0), Loop { on: true, s: 0.0, e: 4.0 }, "never before the start");
        assert_eq!(l.resized(|n| n * 2.0, 0.25).unwrap().e, 12.0);
        assert_eq!(l.resized(|n| n / 2.0, 0.25).unwrap().e, 6.0);
        assert_eq!(l.resized(|n| n - 10.0, 0.25).unwrap().e, 4.25, "never shorter than a step");
        assert_eq!(Loop::default().resized(|n| n * 2.0, 0.25), None);
    }

    #[test]
    fn option_arrows_go_to_the_next_edge() {
        let stops = [0.0, 4.0, 4.0, 8.0];
        assert_eq!(next_stop(&stops, 4.0, 1), Some(8.0));
        assert_eq!(next_stop(&stops, 4.0, -1), Some(0.0));
        assert_eq!(next_stop(&stops, 5.0, -1), Some(4.0));
        assert_eq!(next_stop(&stops, 8.0, 1), None);
    }
    const BAR: f64 = 4.0;

    #[test]
    fn l_makes_four_bars_then_turns_it_on_and_off() {
        let l = Loop::default().toggle(9.5, BAR);
        assert_eq!(l, Loop { on: true, s: 8.0, e: 24.0 });
        assert_eq!(l.label(BAR), "4 bars");
        assert!(!l.toggle(0.0, BAR).on);
        assert!(l.toggle(0.0, BAR).toggle(0.0, BAR).heard());
        let sel = l.selection(2.0, 3.5);
        assert_eq!(sel, Loop { on: true, s: 2.0, e: 3.5 });
        assert_eq!(sel.label(BAR), "0.1.2");
        assert!(!sel.selection(2.0, 3.5).on, "the same selection again turns it off");
    }

    #[test]
    fn i_and_o_keep_the_other_end_or_the_length() {
        let l = Loop { on: true, s: 8.0, e: 16.0 };
        assert_eq!(l.edge(true, 12.0, BAR), Some(Loop { on: true, s: 12.0, e: 16.0 }));
        assert_eq!(l.edge(true, 20.0, BAR), Some(Loop { on: true, s: 20.0, e: 28.0 }), "past the end: same length");
        assert_eq!(l.edge(false, 4.0, BAR), Some(Loop { on: true, s: 0.0, e: 4.0 }));
        assert_eq!(Loop::default().edge(false, 0.0, BAR), None);
        assert_eq!(Loop::default().edge(true, 2.0, BAR).map(|l| (l.s, l.e)), Some((2.0, 18.0)));
    }

    #[test]
    fn the_play_strip_drags_ends_moves_and_draws_new_loops() {
        let l = Loop { on: false, s: 4.0, e: 8.0 };
        let x_of = |b: f64| (b * 10.0) as f32;
        let snap = |b: f64| b.round();
        assert_eq!(grab(l, 41.0, 4.1, 4.0, x_of), Grab::End { other: 8.0 });
        assert_eq!(grab(l, 79.0, 7.9, 8.0, x_of), Grab::End { other: 4.0 });
        assert_eq!(grab(l, 60.0, 6.0, 6.0, x_of), Grab::Move { at: 2.0 });
        assert_eq!(grab(l, 120.0, 12.0, 12.0, x_of), Grab::New { from: 12.0 });
        assert_eq!(drag(l, Grab::End { other: 8.0 }, 10.2, snap), Some(Loop { on: true, s: 8.0, e: 10.0 }), "an end dragged past the other swaps");
        assert_eq!(drag(l, Grab::Move { at: 2.0 }, 9.0, snap), Some(Loop { on: true, s: 7.0, e: 11.0 }));
        assert_eq!(drag(l, Grab::New { from: 12.0 }, 12.2, snap), None);
        let j = Loop { on: true, s: 1.0, e: 2.0 }.to_json();
        assert_eq!(Loop::from_json(&j), Some(Loop { on: true, s: 1.0, e: 2.0 }));
    }
}
