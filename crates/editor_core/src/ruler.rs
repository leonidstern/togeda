//! The ruler's ticks and labels for one view, as the Live-style look wants them: bar numbers always, beat ticks and beat
//! numbers ("2.3" = bar 2, beat 3) once a beat is wide enough, sixteenth ticks a little further in, and "m:ss:mmm" times
//! at the deepest zoom. Pure numbers and words: the painter in `crates/app` only places them.
//!
//! Positions are in beats (quarter notes) from the project's start; `ppb` is pixels per beat.

/// A bar number needs its own width (about 7 px a digit) and this much air before the next one: every bar is numbered
/// while that fits (it was every second bar at normal zoom, with a fixed 56 px).
pub const BAR_AIR_PX: f64 = 14.0;
pub const DIGIT_PX: f64 = 7.0;
/// From this `ppb` on every beat gets a tick.
pub const BEAT_TICK_PPB: f64 = 24.0;
/// From this `ppb` on beats carry their number ("1.2").
pub const BEAT_LABEL_PPB: f64 = 40.0;
/// From this `ppb` on sixteenths get a small tick.
pub const SIXTEENTH_PPB: f64 = 96.0;
/// From this `ppb` on labels are times ("0:01:500") instead of beat numbers.
pub const TIME_LABEL_PPB: f64 = 160.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Bar,
    Beat,
    Sixteenth,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub beat: f64,
    pub tick: Tick,
    pub label: Option<String>,
}

/// `m:ss:mmm` for `secs` (rounded to the millisecond).
pub fn time_label(secs: f64) -> String {
    let ms = (secs.max(0.0) * 1000.0).round() as u64;
    format!("{}:{:02}:{:03}", ms / 60000, (ms / 1000) % 60, ms % 1000)
}

/// Where bars are: one run per time signature, from `beat` (quarter notes) on, bar number `bar` (0 is bar 1), each bar
/// `len` quarter notes long, counted in beats `step` quarter notes long (4/4: 4 and 1; 7/8: 3.5 and 0.5).
#[derive(Clone, Debug, PartialEq)]
pub struct Run { pub beat: f64, pub bar: i64, pub len: f64, pub step: f64 }

/// A project's bars: its signature changes (tempomap.ts sigs), or one signature throughout.
#[derive(Clone, Debug, PartialEq)]
pub struct Bars { pub runs: Vec<Run> }
impl Bars {
    pub fn steady(beats_per_bar: f64) -> Bars { Bars { runs: vec![Run { beat: 0.0, bar: 0, len: beats_per_bar, step: 1.0 }] } }
    pub fn of_map(map: &project::tempo::TempoMap) -> Bars {
        let runs: Vec<Run> = map.sig_starts().into_iter()
            .map(|(bar, tick, n, d)| Run { beat: tick / project::PPQ, bar: bar as i64, len: 4.0 * n as f64 / d as f64, step: 4.0 / d as f64 })
            .filter(|r| r.len > 0.0 && r.step > 0.0).collect();
        if runs.is_empty() { Bars::steady(4.0) } else { Bars { runs } }
    }
    /// The song's bars, or 4/4 without a tempo map.
    pub fn of_song(song: &project::types::Song) -> Bars { song.tempo.as_ref().map_or_else(|| Bars::steady(4.0), Bars::of_map) }
    /// A bar's length in quarter notes at `beat` (3 in 3/4).
    pub fn len_at(&self, beat: f64) -> f64 { self.runs[self.index_at(beat)].len }
    fn run(&self, i: usize) -> (&Run, f64) {
        (&self.runs[i], self.runs.get(i + 1).map_or(f64::INFINITY, |n| n.beat))
    }
    /// The run a beat is in (the first one before the song's start).
    fn index_at(&self, beat: f64) -> usize { self.runs.iter().rposition(|r| r.beat <= beat).unwrap_or(0) }
    /// The bar `beat` is in: where it starts, how long it is (quarter notes) and its number (0 is bar 1).
    pub fn bar_at(&self, beat: f64) -> (f64, f64, i64) {
        let r = &self.runs[self.index_at(beat)];
        let k = ((beat - r.beat) / r.len + 1e-9).floor();
        (r.beat + k * r.len, r.len, r.bar + k as i64)
    }
    /// Every bar line from `left` to `right`, each with its bar number (0 is bar 1).
    pub fn bar_lines(&self, left: f64, right: f64) -> Vec<(f64, i64)> {
        let mut out = vec![];
        for i in self.index_at(left)..self.runs.len() {
            let (r, end) = self.run(i);
            if r.beat > right { break; }
            let mut k = ((left - r.beat) / r.len).floor().max(if i == 0 { f64::NEG_INFINITY } else { 0.0 }) as i64;
            loop {
                let b = r.beat + k as f64 * r.len;
                if b > right || b >= end - 1e-9 { break; }
                if b >= left - r.len { out.push((b, r.bar + k)); }
                k += 1;
            }
        }
        out
    }
    /// Every counted beat from `left` to `right`: where, its bar number and its place in the bar (0 is on the bar).
    pub fn beats(&self, left: f64, right: f64) -> Vec<(f64, i64, i64, f64)> {
        let mut out = vec![];
        for i in self.index_at(left)..self.runs.len() {
            let (r, end) = self.run(i);
            if r.beat > right { break; }
            let per_bar = (r.len / r.step).round().max(1.0) as i64;
            let mut k = ((left - r.beat) / r.step).floor().max(if i == 0 { f64::NEG_INFINITY } else { 0.0 }) as i64;
            loop {
                let b = r.beat + k as f64 * r.step;
                if b > right || b >= end - 1e-9 { break; }
                out.push((b, r.bar + k.div_euclid(per_bar), k.rem_euclid(per_bar), r.step));
                k += 1;
            }
        }
        out
    }
}

/// The marks between `left` and `right` (beats), from the zoom `ppb`, the tempo `bpm` and `beats_per_bar`.
pub fn marks(left: f64, right: f64, ppb: f64, bpm: f64, beats_per_bar: f64) -> Vec<Mark> {
    if !(beats_per_bar >= 1.0) { return vec![]; }
    let sec_per_beat = if bpm > 0.0 { 60.0 / bpm } else { 0.5 };
    marks_in(left, right, ppb, &Bars::steady(beats_per_bar), &|b| b * sec_per_beat)
}

/// The marks for a project's own tempo map: its signature changes number their bars and beats, and times follow its tempo.
pub fn marks_map(left: f64, right: f64, ppb: f64, map: &project::tempo::TempoMap, rate: f64) -> Vec<Mark> {
    let rate = if rate > 0.0 { rate } else { 48000.0 };
    marks_in(left, right, ppb, &Bars::of_map(map), &|b| map.frame_at(b * project::PPQ) / rate)
}

/// The marks between `left` and `right` (beats) for these bars; `secs` gives a beat's time for the deepest zoom's labels.
pub fn marks_in(left: f64, right: f64, ppb: f64, bars: &Bars, secs: &dyn Fn(f64) -> f64) -> Vec<Mark> {
    let mut out = Vec::new();
    if !(ppb > 0.0) || !(right >= left) || bars.runs.is_empty() {
        return out;
    }
    let bar_label = |bar: i64, beat: f64, time: bool| {
        if time { format!("{} {}", bar + 1, time_label(secs(beat))) } else { format!("{}", bar + 1) }
    };
    if ppb < BEAT_TICK_PPB {
        // Bars only, every few bars so the numbers stay apart (the shortest bar in view decides).
        let lines = bars.bar_lines(left, right);
        let last_bar = lines.last().map_or(0, |l| l.1).max(0) as f64;
        let digits = ((last_bar + 1.0).log10().floor() + 1.0).max(2.0);
        let shortest = bars.runs.iter().filter(|r| r.beat <= right).map(|r| r.len).fold(f64::INFINITY, f64::min);
        let bar_step = ((digits * DIGIT_PX + BAR_AIR_PX) / (ppb * shortest)).ceil().max(1.0) as i64;
        for (beat, bar) in lines {
            if bar.rem_euclid(bar_step) != 0 { continue; }
            out.push(Mark { beat, tick: Tick::Bar, label: (bar >= 0).then(|| bar_label(bar, beat, false)) });
        }
        out.retain(|m| m.beat >= left - 1.0 && m.beat <= right);
        return out;
    }
    let time = ppb >= TIME_LABEL_PPB;
    let sixteenths = ppb >= SIXTEENTH_PPB;
    let numbered = ppb >= BEAT_LABEL_PPB;
    for (beat, bar, in_bar, step) in bars.beats(left.floor(), right) {
        let on_bar = in_bar == 0;
        let label = if beat < 0.0 {
            None
        } else if on_bar {
            Some(bar_label(bar, beat, time))
        } else if time {
            Some(time_label(secs(beat)))
        } else if numbered && ppb * step >= BEAT_LABEL_PPB {
            // A counted beat shorter than a quarter (7/8's eighths) is numbered once it is as wide as a quarter would be.
            Some(format!("{}.{}", bar + 1, in_bar + 1))
        } else {
            None
        };
        out.push(Mark { beat, tick: if on_bar { Tick::Bar } else { Tick::Beat }, label });
        if sixteenths {
            let mut q = 1.0;
            while q * 0.25 < step - 1e-9 {
                let b = beat + q * 0.25;
                if b >= left && b <= right { out.push(Mark { beat: b, tick: Tick::Sixteenth, label: None }); }
                q += 1.0;
            }
        }
    }
    out.retain(|m| m.beat >= left - 1.0 && m.beat <= right);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(m: &[Mark]) -> Vec<String> {
        m.iter().filter_map(|m| m.label.clone()).collect()
    }

    #[test]
    fn far_out_shows_bars_only_spaced_apart() {
        let m = marks(0.0, 400.0, 2.0, 120.0, 4.0); // bar = 8 px, three digits and their air need 35 px: every 5th bar
        assert!(m.iter().all(|m| m.tick == Tick::Bar));
        assert_eq!(labels(&m)[..3], ["1", "6", "11"]);
    }

    #[test]
    fn at_normal_zoom_every_bar_is_numbered_while_it_fits() {
        let m = marks(0.0, 80.0, 12.0, 120.0, 4.0); // a bar is 48 px
        assert_eq!(labels(&m)[..4], ["1", "2", "3", "4"]);
        let m = marks(0.0, 80.0, 8.0, 120.0, 4.0); // 32 px: still room for two digits
        assert_eq!(labels(&m)[..3], ["1", "2", "3"]);
        let m = marks(0.0, 80.0, 5.0, 120.0, 4.0); // 20 px: every second bar
        assert_eq!(labels(&m)[..3], ["1", "3", "5"]);
        let m = marks(0.0, 4000.0, 8.0, 120.0, 4.0); // four-digit bar numbers need 42 px: every second
        assert_eq!(labels(&m)[..3], ["1", "3", "5"]);
    }

    #[test]
    fn mid_zoom_has_beat_ticks_without_numbers() {
        let m = marks(0.0, 8.0, 30.0, 120.0, 4.0);
        assert_eq!(m.iter().filter(|m| m.tick == Tick::Beat).count(), 6);
        assert_eq!(labels(&m), ["1", "2", "3"]);
    }

    #[test]
    fn close_in_numbers_the_beats() {
        let m = marks(0.0, 8.0, 50.0, 120.0, 4.0);
        assert_eq!(labels(&m), ["1", "1.2", "1.3", "1.4", "2", "2.2", "2.3", "2.4", "3"]);
    }

    #[test]
    fn deepest_zoom_writes_times() {
        let m = marks(0.0, 4.0, 200.0, 120.0, 4.0); // a beat is 0.5 s
        let l = labels(&m);
        assert_eq!(l[0], "1 0:00:000");
        assert_eq!(l[1], "0:00:500");
        assert_eq!(l[2], "0:01:000");
        assert!(m.iter().any(|m| m.tick == Tick::Sixteenth));
    }

    #[test]
    fn time_wraps_minutes() {
        assert_eq!(time_label(61.2504), "1:01:250");
        assert_eq!(time_label(-1.0), "0:00:000");
    }

    #[test]
    fn scrolled_view_and_negative_beats() {
        let m = marks(-3.0, 5.0, 50.0, 120.0, 4.0);
        assert!(m.iter().filter(|m| m.beat < 0.0).all(|m| m.label.is_none()));
        assert!(labels(&m).contains(&"2.2".to_string()));
        let m = marks(6.0, 10.0, 50.0, 120.0, 4.0);
        assert!(m.iter().all(|m| m.beat >= 5.0));
        assert!(labels(&m).contains(&"2.3".to_string()));
    }

    #[test]
    fn bad_input_gives_nothing() {
        assert!(marks(0.0, 4.0, 0.0, 120.0, 4.0).is_empty());
        assert!(marks(4.0, 0.0, 10.0, 120.0, 4.0).is_empty());
    }

    // Signature changes (was web/scripts/ruler-test.mjs): a 7/8 bar after 4/4 ones numbers its own beats (eighths).
    fn sevens() -> Bars { Bars { runs: vec![Run { beat: 0.0, bar: 0, len: 4.0, step: 1.0 }, Run { beat: 8.0, bar: 2, len: 3.5, step: 0.5 }] } }

    #[test]
    fn a_seven_eight_bar_after_four_four_numbers_its_eighths() {
        let m = marks_in(8.0, 12.0, 120.0, &sevens(), &|b| b / 2.0);
        assert_eq!(labels(&m)[..3], ["3", "3.2", "3.3"]);
        let bars: Vec<f64> = sevens().bar_lines(0.0, 16.0).iter().map(|b| b.0).collect();
        assert_eq!(bars, [0.0, 4.0, 8.0, 11.5, 15.0], "bars 3 and on are 3.5 beats long");
        let far = marks_in(0.0, 400.0, 2.0, &sevens(), &|b| b / 2.0);
        assert!(far.windows(2).all(|w| (w[1].beat - w[0].beat) * 2.0 >= 2.0 * DIGIT_PX), "numbers stay apart");
    }

    #[test]
    fn every_zoom_has_numbers_that_never_overlap() {
        let room = |s: &str| s.len() as f64 * 6.0;
        let mut ppb = 0.03;
        while ppb < 800.0 {
            for left in [0.0, 1.3, 8.3, 1000.0] {
                let m = marks_in(left, left + 900.0 / ppb, ppb, &sevens(), &|b| b / 2.0);
                let l: Vec<&Mark> = m.iter().filter(|m| m.label.is_some()).collect();
                assert!(!l.is_empty() || 900.0 / ppb < 3.5, "ppb {ppb} left {left}: no number");
                for w in l.windows(2) { assert!((w[1].beat - w[0].beat) * ppb >= room(w[0].label.as_ref().unwrap()) - 1e-9, "ppb {ppb}: {:?} and {:?} overlap", w[0].label, w[1].label); }
            }
            ppb *= 1.3;
        }
    }

    #[test]
    fn a_projects_map_gives_its_bars_and_times() {
        use project::tempo::{SigChange, TempoMap};
        let map = TempoMap::new(120.0, &[], 48000.0, (3, 4), &[SigChange { id: "s".into(), bar: 2.0, n: 4, d: 4 }]);
        let m = marks_map(0.0, 12.0, 50.0, &map, 48000.0);
        assert_eq!(labels(&m)[..5], ["1", "1.2", "1.3", "2", "2.2"], "3/4 bars");
        assert!(labels(&m).contains(&"3.4".to_string()), "then 4/4");
    }
}
