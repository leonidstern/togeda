//! Positions and lengths in words, as the web writes them (values.ts fmtBars/parseBars, main.tsx fmtPos): a position
//! is "bar.beat.sixteenth" from 1 under the tempo map's signatures, a length the same from 0, a time "m:ss:mmm".
use project::tempo::{TempoMap, PPQ};

/// `fmtBars`: `t` ticks as bars.beats.sixteenths in bars of `tpb` ticks and beats of `beat` ticks; a length counts from 0.
pub fn bars(t: f64, tpb: f64, beat: f64, length: bool) -> String {
    let o = if length { 0.0 } else { 1.0 };
    let b = (t / tpb).floor();
    let rest = t - b * tpb;
    let beats = (rest / beat).floor();
    let six = ((rest - beats * beat) / (beat / 4.0)).floor();
    format!("{}.{}.{}", b + o, beats + o, six + o)
}

/// `parseBars`: reads what `bars` writes; missing parts count as their first value ("3" is bar 3).
pub fn parse_bars(s: &str, tpb: f64, beat: f64, length: bool) -> Option<f64> {
    let parts: Vec<f64> = s.trim().split(|c: char| c == '.' || c == ':' || c.is_whitespace()).filter(|p| !p.is_empty()).map(|p| p.parse::<f64>().ok()).collect::<Option<_>>()?;
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(|n| !n.is_finite() || *n < 0.0) { return None; }
    let o = if length { 0.0 } else { 1.0 };
    let (bar, b, six) = (parts[0], parts.get(1).copied().unwrap_or(o), parts.get(2).copied().unwrap_or(o));
    if !length && (bar < 1.0 || b < 1.0 || six < 1.0) { return None; }
    Some((bar - o) * tpb + (b - o) * beat + (six - o) * (beat / 4.0))
}

/// A position under the tempo map: its signature's bars from where that signature starts.
pub fn pos(map: &TempoMap, t: f64) -> String {
    let starts = map.sig_starts();
    let (sbar, stick, n, d) = if t < 0.0 { starts[0] } else { *starts.iter().rev().find(|s| s.1 <= t).unwrap_or(&starts[0]) };
    let tpb = PPQ * 4.0 * n as f64 / d as f64;
    let bt = PPQ * 4.0 / d as f64;
    let into = t - stick;
    let bar = sbar + (into / tpb).floor();
    let in_bar = into - (into / tpb).floor() * tpb;
    let beat = (in_bar / bt).floor();
    let six = ((in_bar - beat * bt) / (bt / 4.0)).floor();
    format!("{}.{}.{}", bar + 1.0, beat + 1.0, six + 1.0)
}

/// Reads a typed position ("17.2.3", "9"): the bar through the map's signatures, then beats and sixteenths in it.
pub fn parse_pos(map: &TempoMap, s: &str) -> Option<f64> {
    let parts: Vec<f64> = s.trim().split(|c: char| c == '.' || c == ':' || c.is_whitespace()).filter(|p| !p.is_empty()).map(|p| p.parse::<f64>().ok()).collect::<Option<_>>()?;
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(|n| !n.is_finite() || *n < 1.0) { return None; }
    let bar0 = map.tick_of_bar(parts[0] - 1.0);
    let beat = map.beat_ticks_at(bar0);
    Some(bar0 + (parts.get(1).copied().unwrap_or(1.0) - 1.0) * beat + (parts.get(2).copied().unwrap_or(1.0) - 1.0) * beat / 4.0)
}

/// A length starting at `s`, in the bars where it starts.
pub fn length(map: &TempoMap, s: f64, len: f64) -> String { bars(len, map.ticks_per_bar_at(s), map.beat_ticks_at(s), true) }

/// Live's minutes:seconds:milliseconds.
pub fn time(secs: f64) -> String {
    let ms = (secs.max(0.0) * 1000.0).round() as i64;
    format!("{}:{:02}:{:03}", ms / 60000, (ms / 1000) % 60, ms % 1000)
}

/// Seconds at tick `t`.
pub fn secs(map: &TempoMap, rate: f64, t: f64) -> f64 { map.frame_at(t) / rate.max(1.0) }

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> TempoMap { TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]) }

    #[test]
    fn positions_and_lengths_read_as_on_the_web() {
        let m = map();
        assert_eq!(pos(&m, 0.0), "1.1.1");
        assert_eq!(pos(&m, PPQ * 4.0 + PPQ + PPQ / 4.0), "2.2.2");
        assert_eq!(length(&m, 0.0, PPQ * 8.0), "2.0.0");
        assert_eq!(parse_pos(&m, "2.2.2"), Some(PPQ * 4.0 + PPQ + PPQ / 4.0));
        assert_eq!(parse_pos(&m, "3"), Some(PPQ * 8.0));
        assert_eq!(parse_pos(&m, "0.1"), None);
        assert_eq!(parse_bars("2.0.0", PPQ * 4.0, PPQ, true), Some(PPQ * 8.0));
        assert_eq!(time(61.5), "1:01:500");
    }
}
