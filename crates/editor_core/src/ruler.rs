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

/// The marks between `left` and `right` (beats), from the zoom `ppb`, the tempo `bpm` and `beats_per_bar`.
pub fn marks(left: f64, right: f64, ppb: f64, bpm: f64, beats_per_bar: f64) -> Vec<Mark> {
    let mut out = Vec::new();
    if !(ppb > 0.0) || !(right >= left) || !(beats_per_bar >= 1.0) {
        return out;
    }
    let bar_px = ppb * beats_per_bar;
    let sec_per_beat = if bpm > 0.0 { 60.0 / bpm } else { 0.5 };
    let bar_label = |bar: i64, beat: f64, time: bool| {
        if time {
            format!("{} {}", bar + 1, time_label(beat * sec_per_beat))
        } else {
            format!("{}", bar + 1)
        }
    };
    if ppb < BEAT_TICK_PPB {
        // Bars only, every few bars so the numbers stay apart.
        let digits = (((right / beats_per_bar).max(0.0) + 1.0).log10().floor() + 1.0).max(2.0);
        let bar_step = ((digits * DIGIT_PX + BAR_AIR_PX) / bar_px).ceil().max(1.0) as i64;
        let mut bar = (left / beats_per_bar).floor() as i64;
        bar -= bar.rem_euclid(bar_step);
        while (bar as f64) * beats_per_bar <= right {
            let beat = bar as f64 * beats_per_bar;
            let label = (bar >= 0).then(|| bar_label(bar, beat, false));
            out.push(Mark { beat, tick: Tick::Bar, label });
            bar += bar_step;
        }
        return out;
    }
    let per_bar = beats_per_bar.round().max(1.0) as i64;
    let time = ppb >= TIME_LABEL_PPB;
    let sixteenths = ppb >= SIXTEENTH_PPB;
    let numbered = ppb >= BEAT_LABEL_PPB;
    let first = left.floor() as i64;
    let mut n = first;
    while (n as f64) <= right {
        let bar = n.div_euclid(per_bar);
        let in_bar = n.rem_euclid(per_bar);
        let beat = n as f64;
        let on_bar = in_bar == 0;
        let label = if n < 0 {
            None
        } else if on_bar {
            Some(bar_label(bar, beat, time))
        } else if time {
            Some(time_label(beat * sec_per_beat))
        } else if numbered {
            Some(format!("{}.{}", bar + 1, in_bar + 1))
        } else {
            None
        };
        out.push(Mark { beat, tick: if on_bar { Tick::Bar } else { Tick::Beat }, label });
        if sixteenths {
            for q in 1..4 {
                let b = beat + q as f64 / 4.0;
                if b >= left && b <= right {
                    out.push(Mark { beat: b, tick: Tick::Sixteenth, label: None });
                }
            }
        }
        n += 1;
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
}
