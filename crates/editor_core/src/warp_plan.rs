//! Warping by the audio's own tempo (web tempo.ts `bpmFromName`, `bpmFromAcid`, `bpmFromLoop`, `guessTempo`,
//! `settleBeats`, and main.tsx `warpLoop`, `autoWarp`, `autoWarpSong`): a loop's tempo from its name, its ACID chunk
//! or its length; a song's found beats made usable and turned into a marker on every bar. Pure plans: the window
//! reads the audio and the app's beat grid, then applies a plan with `apply_loop` or `apply_auto` in one Undo step.
//! Our own code, as the web's: the usual tempo libraries are GPL or AGPL.
use project::tempo::{TempoMap, WarpMap, WarpMarker, MAX_MARKERS};
use project::types::{Span, Warp};
use project::PPQ;

pub const MIN_BPM: f64 = 60.0;
pub const MAX_BPM: f64 = 200.0;
/// Longest file treated as a loop (a longer one is a song: it stays as it is until Auto-Warp).
pub const LOOP_SECONDS: f64 = 30.0;
/// Under this the beats are too unclear to trust (on-beat onsets against the average; drums score 10 and more).
pub const MIN_BEAT_CONFIDENCE: f64 = 1.6;
const HOP: usize = 512;
/// The rise from one hop to the next that counts as a hit, in dB.
const ONSET_DB: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum From { Name, File, Length }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guess { pub bpm: f64, pub from: From }

/// "Drum Loop 92bpm", "92 BPM Keys", "bpm_120_bass": the number next to "bpm".
pub fn bpm_from_name(name: &str) -> Option<f64> {
    let b = name.to_lowercase().into_bytes();
    let ok = |v: f64| (MIN_BPM / 2.0..=MAX_BPM * 2.0).contains(&v).then_some(v);
    // A number at `at`: 2 or 3 digits, then up to two decimals. Returns it and where it ends.
    let number = |at: usize| -> Option<(f64, usize)> {
        let mut e = at;
        while e < b.len() && b[e].is_ascii_digit() { e += 1; }
        if !(2..=3).contains(&(e - at)) { return None; }
        let mut end = e;
        if e < b.len() && b[e] == b'.' {
            let mut d = e + 1;
            while d < b.len() && b[d].is_ascii_digit() { d += 1; }
            if (1..=2).contains(&(d - e - 1)) { end = d; }
        }
        std::str::from_utf8(&b[at..end]).ok()?.parse().ok().map(|v| (v, end))
    };
    let gap = |mut i: usize| { while i < b.len() && b[i].is_ascii_whitespace() { i += 1; } if i < b.len() && matches!(b[i], b'-' | b'_' | b' ') { i += 1; } while i < b.len() && b[i].is_ascii_whitespace() { i += 1; } i };
    // The number before "bpm" (a digit or point right before it is part of a longer number, not a tempo).
    for at in 0..b.len() {
        if at > 0 && (b[at - 1].is_ascii_digit() || b[at - 1] == b'.') { continue; }
        if let Some((v, end)) = number(at) {
            let i = gap(end);
            if b[i..].starts_with(b"bpm") && !b.get(i + 3).is_some_and(|c| c.is_ascii_lowercase()) && let Some(v) = ok(v) { return Some(v); }
        }
    }
    // The number after it.
    let mut from = 0;
    while let Some(p) = b[from..].windows(3).position(|w| w == b"bpm") {
        let i = gap(from + p + 3);
        if let Some((v, end)) = number(i) && !b.get(end).is_some_and(|c| c.is_ascii_digit()) && let Some(v) = ok(v) { return Some(v); }
        from += p + 3;
    }
    None
}

/// The tempo in a WAV file's ACID chunk (Acidized loops from sample packs): flags u32 (bit 0 one-shot), root note
/// u16, 2 + 4 bytes unused, beats u32, meter u16 + u16, tempo f32. One-shots have no tempo. RF64 and BW64 files
/// (past 4 GB, Togeda's own exports among them) are read the same way.
pub fn bpm_from_acid(b: &[u8]) -> Option<f64> {
    if b.len() < 12 || !matches!(&b[..4], b"RIFF" | b"RF64" | b"BW64") || &b[8..12] != b"WAVE" { return None; }
    let mut at = 12usize;
    while at + 8 <= b.len() {
        let size = u32::from_le_bytes(b[at + 4..at + 8].try_into().ok()?) as usize;
        if &b[at..at + 4] == b"acid" && size >= 24 && at + 8 + 24 <= b.len() {
            if u32::from_le_bytes(b[at + 8..at + 12].try_into().ok()?) & 1 != 0 { return None; }
            let bpm = f32::from_le_bytes(b[at + 28..at + 32].try_into().ok()?) as f64;
            return (20.0..=999.0).contains(&bpm).then(|| (bpm * 100.0).round() / 100.0);
        }
        at = at.checked_add(8 + size + (size & 1))?;
    }
    None
}

/// Onset strength per hop: the rise in loudness (dB) of the mono mix, never negative.
fn onset_envelope(ch: &[Vec<f32>], frames: usize) -> Vec<f32> {
    let hops = frames / HOP;
    let level: Vec<f32> = (0..hops).map(|h| {
        let mut e = 0.0f32;
        for c in ch { for x in &c[h * HOP..(h + 1) * HOP] { e += x * x; } }
        10.0 * (e / (HOP * ch.len()) as f32 + 1e-10).log10()
    }).collect();
    let mut out = vec![0.0; hops];
    for h in 1..hops { out[h] = (level[h] - level[h - 1]).max(0.0); }
    out
}

/// A loop's tempo from its length: every beat count from 2 to 64 gives a tempo, and the onsets' self-similarity at
/// that beat, weighted towards 120 BPM, picks the best fit. None when the audio has no steady pulse (a one-shot, a
/// pad, speech) or is not a loop's length.
pub fn bpm_from_loop(ch: &[Vec<f32>], rate: f64) -> Option<f64> {
    let frames = ch.iter().map(|c| c.len()).min()?;
    let seconds = frames as f64 / rate;
    if !(1.0..=LOOP_SECONDS).contains(&seconds) { return None; }
    let env = onset_envelope(ch, frames);
    let n = env.len();
    if n < 8 { return None; }
    // Hits, not wobble: a steady tone or noise varies by a fraction of a dB from hop to hop.
    let hits = (0..n).filter(|&h| env[h] >= ONSET_DB && !(h > 0 && env[h - 1] >= ONSET_DB)).count();
    if (hits as f64) < 2f64.max(seconds / 2.0) { return None; }
    let mean = env.iter().sum::<f32>() / n as f32;
    let z: Vec<f64> = env.iter().map(|x| (x - mean) as f64).collect();
    let energy: f64 = z.iter().map(|x| x * x).sum();
    if energy.is_nan() || energy <= 0.0 { return None; }
    // Circular autocorrelation: a loop wraps around. Lags in hops, fractional.
    let ac = |lag: f64| {
        let (l0, f) = (lag.floor() as usize, lag - lag.floor());
        let (mut a, mut b) = (0.0, 0.0);
        for i in 0..n { a += z[i] * z[(i + l0) % n]; b += z[i] * z[(i + l0 + 1) % n]; }
        ((1.0 - f) * a + f * b) / energy
    };
    let hops_per_second = rate / HOP as f64;
    let mut best: Option<(f64, f64)> = None;
    for beats in 2..=64 {
        let bpm = beats as f64 * 60.0 / seconds;
        if !(MIN_BPM..=MAX_BPM).contains(&bpm) { continue; }
        let lag = 60.0 / bpm * hops_per_second;
        if lag < 4.0 { continue; }
        // The beat and the half beat both repeat in groove-based loops; a weight an octave wide around 120 picks the usual reading.
        let o = (bpm / 120.0).log2();
        let score = (ac(lag) + 0.5 * ac(lag / 2.0)) * (-0.5 * o * o).exp();
        if best.is_none_or(|b| score > b.1) { best = Some((bpm, score)); }
    }
    let (bpm, _) = best?;
    // A steady pulse: the beat repeats clearly better than lags between beats do.
    let lag = 60.0 / bpm * hops_per_second;
    let off: f64 = [0.3, 0.37, 0.63, 0.7].iter().map(|f| ac(lag * f)).sum::<f64>() / 4.0;
    if ac(lag) < 0.25 || ac(lag) - off < 0.2 { return None; }
    // Decoders add a few ms (MP3 padding): a tempo near a whole number is that number.
    let r = bpm.round();
    Some(if (bpm - r).abs() < bpm * 0.003 { r } else { (bpm * 100.0).round() / 100.0 })
}

/// The best guess for a file: its name, then its ACID chunk, then (for a loop) its length. `pcm` is only read for a
/// file up to `LOOP_SECONDS`; a caller passes None for a longer one.
pub fn guess_tempo(name: &str, acid: Option<f64>, pcm: Option<&[Vec<f32>]>, rate: f64) -> Option<Guess> {
    if let Some(bpm) = bpm_from_name(name) { return Some(Guess { bpm, from: From::Name }); }
    if let Some(bpm) = acid { return Some(Guess { bpm, from: From::File }); }
    pcm.and_then(|p| bpm_from_loop(p, rate)).map(|bpm| Guess { bpm, from: From::Length })
}

/// What a loop's warp comes to (main.tsx `warpLoop`): the Seg. BPM (a tempo found from the length is whole, as found
/// tempos are), a loop a few ms longer than its beats trimmed to them, and, when the loop is made at another tempo
/// (8 bars at 87.5), a marker at each end that keeps it exactly its beats long.
#[derive(Clone, Debug, PartialEq)]
pub struct LoopWarp { pub bpm: f64, pub trim_to: Option<f64>, pub markers: Vec<WarpMarker> }

pub fn loop_warp(g: Guess, span: &Span, rate: f64) -> LoopWarp {
    let exact = g.bpm;
    let bpm = if g.from == From::Length { exact.round() } else { exact };
    let mut out = LoopWarp { bpm, trim_to: None, markers: vec![] };
    let beats = span.n / rate * (exact / 60.0);
    let whole = beats.round();
    if whole <= 0.0 || (beats - whole).abs() >= 0.05 { return out; }
    let n = span.n.min((whole * 60.0 * rate / exact).round());
    if n != span.n { out.trim_to = Some(n); }
    if bpm != exact { out.markers = vec![WarpMarker { f: span.o, b: 0.0 }, WarpMarker { f: span.o + n, b: whole }]; }
    out
}

/// Warps a clip as a loop of the guessed tempo (one write step: call inside one Undo step).
pub fn apply_loop(e: &mut project::edit::Editor, id: &str, span: &Span, plan: &LoopWarp, warp: &Warp) {
    e.set_warp(id, warp, Some(plan.bpm));
    if let Some(n) = plan.trim_to { e.set_span(id, Span { n, ..span.clone() }, false); }
    if !plan.markers.is_empty() { e.set_warp_markers(id, &plan.markers, Some(span.o + plan.trim_to.unwrap_or(span.n))); }
}

/// A file's beats as the app finds them: frames, the tempo, which beat starts the first bar, how sure.
#[derive(Clone, Debug, PartialEq)]
pub struct Beats { pub beats: Vec<f64>, pub bpm: f64, pub downbeat: usize }

/// Auto-Warp's beats made usable: a tracker can lock onto every eighth (a kick at 100 read as 199) or every half
/// note. A tempo past 180 or under 70 moves by octaves into that range, to the octave nearest the project's tempo
/// where the clip sits, keeping the beats in step (every other one, or one between each). Then the tempo is a whole
/// number (found tempos are whole, only typed ones have decimals).
pub fn settle_beats(b: &Beats, near: f64) -> Beats {
    let (mut beats, mut bpm, mut downbeat) = (b.beats.clone(), b.bpm, b.downbeat as i64);
    const LO: f64 = 70.0;
    const HI: f64 = 180.0;
    if bpm > HI || bpm < LO {
        let mut options: Vec<f64> = [-2, -1, 1, 2].iter().map(|k| bpm * 2f64.powi(*k)).filter(|x| (LO..=HI).contains(x)).collect();
        options.sort_by(|x, y| (x / near).ln().abs().total_cmp(&(y / near).ln().abs()));
        if let Some(&to) = options.first() {
            while bpm > to * 1.5 && beats.len() >= 16 {
                let keep: Vec<f64> = beats.iter().enumerate().filter(|(i, _)| (*i as i64 - downbeat).rem_euclid(2) == 0).map(|(_, f)| *f).collect();
                downbeat = keep.iter().position(|f| Some(f) == beats.get(downbeat.max(0) as usize)).map_or(-1, |p| p as i64);
                beats = keep;
                bpm /= 2.0;
            }
            while bpm < to / 1.5 && beats.len() >= 2 {
                let mut more = Vec::with_capacity(beats.len() * 2);
                for (i, f) in beats.iter().enumerate() {
                    more.push(*f);
                    if let Some(nx) = beats.get(i + 1) { more.push(((f + nx) / 2.0).round()); }
                }
                beats = more; bpm *= 2.0; downbeat *= 2;
            }
        }
    }
    Beats { beats, bpm: bpm.round(), downbeat: downbeat.max(0) as usize }
}

/// What Auto-Warp does to a clip: its Seg. BPM, a marker on every bar, and where the clip starts.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoWarp { pub bpm: f64, pub markers: Vec<WarpMarker>, pub start: f64 }

/// Auto-Warp (Live's Auto-Warp Long Samples): the tempo and beats of the whole file, a marker on every bar, so a band
/// that drifts stays on the grid. Audio already in time (its first downbeat within a 32nd of a beat line) stays
/// where it is heard, nudged onto that beat; otherwise the clip moves so its first downbeat sits on the nearest bar
/// line. None when the beats are unclear (under `MIN_BEAT_CONFIDENCE`, or fewer than 8).
pub fn auto_warp(grid: &Beats, confidence: f64, span: &Span, map: &TempoMap, rate: f64) -> Option<AutoWarp> {
    if confidence < MIN_BEAT_CONFIDENCE || grid.beats.len() < 8 { return None; }
    let g = settle_beats(grid, map.bpm_at(span.s));
    let (bpm, fpb) = (g.bpm, rate * 60.0 / g.bpm);
    // A clip that starts on a bar with a beat at its first sample: that beat is the downbeat, so warping doesn't
    // move Start (it moved an in-time loop to 1.4.3).
    let mut down = g.downbeat;
    let bar_start = |t: f64| map.tick_of_bar(map.bar_at(t + 1e-9).floor());
    if let Some(near) = g.beats.iter().position(|f| (f - span.o).abs() < rate * 0.03) && (bar_start(span.s) - span.s).abs() < 1e-6 {
        down = near % 4;
    }
    let bars: Vec<f64> = g.beats.iter().skip(down).step_by(4).copied().collect();
    let first = *bars.first()?;
    let b0 = 4.0 * (first / fpb / 4.0).ceil();
    let markers: Vec<WarpMarker> = bars.iter().take(MAX_MARKERS).enumerate().map(|(j, &f)| WarpMarker { f, b: b0 + 4.0 * j as f64 }).collect();
    // Where the first downbeat lands once warped.
    let wm = WarpMap::new(&markers, bpm, rate);
    let at = span.s + (wm.beat(first) - wm.beat(span.o)) * PPQ;
    let (beat, bs) = (map.beat_ticks_at(at), bar_start(at));
    let beats = (at - bs) / beat;
    let in_time = (beats - beats.round()).abs() < 1.0 / 8.0;
    let to = if in_time { bs + beats.round() * beat } else { map.tick_of_bar(map.bar_at(at).round().max(0.0)) };
    let mut s = (span.s + to - at).round();
    if s < 0.0 && s > -PPQ / 32.0 { s = 0.0; } // a few ms early at the very start: start at 0 instead of a beat later
    while s < 0.0 { s += if in_time { beat } else { map.ticks_per_bar_at(0.0) }; }
    Some(AutoWarp { bpm, markers, start: s })
}

/// Applies Auto-Warp inside one Undo step (main.tsx: setWarp at the found tempo, the bar markers, the new start).
pub fn apply_auto(e: &mut project::edit::Editor, id: &str, span: &Span, warp: &Warp, plan: &AutoWarp) {
    e.set_warp(id, &Warp { on: true, ..warp.clone() }, Some(plan.bpm));
    e.set_warp_markers(id, &plan.markers, None);
    e.set_span(id, Span { s: plan.start, ..span.clone() }, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_their_tempo() {
        assert_eq!(bpm_from_name("Drum Loop 92bpm"), Some(92.0));
        assert_eq!(bpm_from_name("92 BPM Keys"), Some(92.0));
        assert_eq!(bpm_from_name("bpm_120_bass"), Some(120.0));
        assert_eq!(bpm_from_name("Pad 87.5 bpm"), Some(87.5));
        assert_eq!(bpm_from_name("Kick 5bpm"), None, "one digit is no tempo");
        assert_eq!(bpm_from_name("Kick"), None);
        assert_eq!(bpm_from_name("take 1234bpm"), None);
        assert_eq!(bpm_from_name("Drum bpmx 90"), None);
    }

    fn acid_wav(bpm: f32, flags: u32) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend(16u32.to_le_bytes()); b.extend([0u8; 16]);
        b.extend(b"acid"); b.extend(24u32.to_le_bytes());
        b.extend(flags.to_le_bytes()); b.extend([0u8; 16]); b.extend(bpm.to_le_bytes());
        b
    }

    #[test]
    fn an_acid_chunk_gives_the_tempo_unless_it_is_a_one_shot() {
        assert_eq!(bpm_from_acid(&acid_wav(128.0, 0)), Some(128.0));
        assert_eq!(bpm_from_acid(&acid_wav(128.0, 1)), None);
        assert_eq!(bpm_from_acid(&acid_wav(5.0, 0)), None);
        assert_eq!(bpm_from_acid(b"nope"), None);
        // An RF64 export past 4 GB (daw/wav.h): ds64 after WAVE, then the same acid chunk.
        let mut rf = b"RF64\xff\xff\xff\xffWAVEds64".to_vec();
        rf.extend(28u32.to_le_bytes()); rf.extend([0u8; 28]);
        rf.extend(&acid_wav(96.0, 6)[12..]);
        assert_eq!(bpm_from_acid(&rf), Some(96.0));
    }

    /// `beats` beats at `bpm`, a kick click on each beat and a softer one on each off-beat.
    fn loop_audio(bpm: f64, beats: usize, rate: f64) -> Vec<Vec<f32>> {
        let n = (beats as f64 * 60.0 / bpm * rate).round() as usize;
        let mut v = vec![0.0f32; n];
        for b in 0..beats * 2 {
            let at = (b as f64 * 30.0 / bpm * rate) as usize;
            let a = if b % 2 == 0 { 0.9 } else { 0.35 };
            for i in 0..2000.min(n.saturating_sub(at)) { v[at + i] += a * (-(i as f32) / 300.0).exp() * (i as f32 * 0.2).sin(); }
        }
        vec![v]
    }

    #[test]
    fn a_loops_length_gives_its_tempo() {
        let r: f64 = 48000.0;
        assert_eq!(bpm_from_loop(&loop_audio(120.0, 16, r), r), Some(120.0));
        assert_eq!(bpm_from_loop(&loop_audio(100.0, 16, r), r), Some(100.0));
        // A steady tone has no hits: not a loop.
        let tone: Vec<f32> = (0..(r as usize * 8)).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        assert_eq!(bpm_from_loop(&[tone], r), None);
        // Silence and short files neither.
        assert_eq!(bpm_from_loop(&[vec![0.0; 100]], r), None);
        assert_eq!(bpm_from_loop(&[vec![0.0; r as usize * 8]], r), None);
    }

    #[test]
    fn the_name_wins_over_the_file_and_the_file_over_the_length() {
        let r: f64 = 48000.0;
        let pcm = loop_audio(120.0, 16, r);
        assert_eq!(guess_tempo("Loop 90bpm", Some(100.0), Some(&pcm), r), Some(Guess { bpm: 90.0, from: From::Name }));
        assert_eq!(guess_tempo("Loop", Some(100.0), Some(&pcm), r), Some(Guess { bpm: 100.0, from: From::File }));
        assert_eq!(guess_tempo("Loop", None, Some(&pcm), r), Some(Guess { bpm: 120.0, from: From::Length }));
        assert_eq!(guess_tempo("Loop", None, None, r), None);
    }

    #[test]
    fn eight_bars_at_87_and_a_half_warp_at_88_with_a_marker_at_each_end() {
        let r: f64 = 48000.0;
        let n = (32.0 * 60.0 / 87.5 * r).round();
        let span = Span { t: "t".into(), s: 0.0, o: 0.0, n };
        let w = loop_warp(Guess { bpm: 87.5, from: From::Length }, &span, r);
        assert_eq!(w.bpm, 88.0);
        assert_eq!(w.trim_to, None);
        assert_eq!(w.markers, vec![WarpMarker { f: 0.0, b: 0.0 }, WarpMarker { f: n, b: 32.0 }]);
        // A stated tempo is kept as stated, no markers.
        let w = loop_warp(Guess { bpm: 87.5, from: From::Name }, &span, r);
        assert_eq!((w.bpm, w.markers.len()), (87.5, 0));
        // A whole tempo needs none either.
        let n = (32.0 * 60.0 / 120.0 * r).round();
        let w = loop_warp(Guess { bpm: 120.0, from: From::Length }, &Span { n, ..span.clone() }, r);
        assert_eq!((w.bpm, w.trim_to, w.markers.len()), (120.0, None, 0));
    }

    #[test]
    fn a_loop_a_few_ms_over_its_beats_is_trimmed_to_them() {
        let r: f64 = 48000.0;
        let exact = (16.0 * 60.0 / 120.0 * r).round();
        let span = Span { t: "t".into(), s: 0.0, o: 0.0, n: exact + 240.0 };
        let w = loop_warp(Guess { bpm: 120.0, from: From::Name }, &span, r);
        assert_eq!(w.trim_to, Some(exact));
        // Not near whole beats: left alone.
        let odd = Span { n: exact + 12000.0, ..span };
        assert_eq!(loop_warp(Guess { bpm: 120.0, from: From::Name }, &odd, r).trim_to, None);
    }

    fn grid(bpm: f64, n: usize, r: f64, down: usize) -> Beats {
        Beats { beats: (0..n).map(|i| (i as f64 * 60.0 / bpm * r).round()).collect(), bpm, downbeat: down }
    }

    #[test]
    fn a_tempo_out_of_range_moves_by_octaves_toward_the_projects() {
        let r: f64 = 48000.0;
        let g = settle_beats(&grid(200.0, 64, r, 0), 100.0);
        assert_eq!((g.bpm, g.beats.len()), (100.0, 32), "every other beat");
        let g = settle_beats(&grid(50.0, 16, r, 0), 100.0);
        assert_eq!((g.bpm, g.beats.len()), (100.0, 31), "one beat between each");
        let g = settle_beats(&grid(119.84, 16, r, 2), 120.0);
        assert_eq!((g.bpm, g.downbeat), (120.0, 2), "whole, in range: as it is");
    }

    fn map() -> TempoMap { TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]) }

    #[test]
    fn auto_warp_puts_a_marker_on_each_bar() {
        let r: f64 = 48000.0;
        // 120 BPM, beats from the file's start: a clip at bar 1 starting on a beat stays where it is.
        let g = grid(120.0, 32, r, 0);
        let span = Span { t: "t".into(), s: 0.0, o: 0.0, n: 32.0 * 24000.0 };
        let a = auto_warp(&g, 5.0, &span, &map(), r).unwrap();
        assert_eq!(a.bpm, 120.0);
        assert_eq!(a.markers.len(), 8, "a marker per bar");
        assert_eq!(a.markers[1], WarpMarker { f: 96000.0, b: 4.0 });
        assert_eq!(a.start, 0.0);
    }

    #[test]
    fn auto_warp_moves_a_late_first_downbeat_onto_a_bar_line() {
        let r: f64 = 48000.0;
        // The first downbeat is the third beat and lands half a beat off the grid: the clip moves it onto a bar line.
        let g = grid(120.0, 32, r, 2);
        let span = Span { t: "t".into(), s: 5280.0, o: 0.0, n: 32.0 * 24000.0 };
        let a = auto_warp(&g, 5.0, &span, &map(), r).unwrap();
        assert_eq!(a.markers[0].f, 48000.0);
        // The downbeat sits on a bar line afterwards.
        let wm = WarpMap::new(&a.markers, a.bpm, r);
        let at = a.start + (wm.beat(48000.0) - wm.beat(0.0)) * PPQ;
        assert!(((at / (4.0 * PPQ)) - (at / (4.0 * PPQ)).round()).abs() < 1e-6, "{at}");
    }

    #[test]
    fn unclear_beats_warp_nothing() {
        let r: f64 = 48000.0;
        let span = Span { t: "t".into(), s: 0.0, o: 0.0, n: 1000000.0 };
        assert!(auto_warp(&grid(120.0, 32, r, 0), 1.0, &span, &map(), r).is_none(), "low confidence");
        assert!(auto_warp(&grid(120.0, 6, r, 0), 5.0, &span, &map(), r).is_none(), "too few beats");
    }

    use crate::edit::EditDoc;

    #[test]
    fn a_loop_and_a_song_warp_in_one_undo_step() {
        let dir = tempfile::tempdir().unwrap();
        let f = crate::fixture::make_project(dir.path(), "P").unwrap().togeda;
        let mut d = EditDoc::open(&f, "t").unwrap();
        let track = d.song().tracks.iter().find(|t| !t.midi).unwrap().id.clone();
        let r = d.song().rate.max(48000.0);
        let n = (32.0 * 60.0 / 87.5 * r).round();
        let id = d.ed.tx("Import Audio", |e| {
            e.add_file("loopfile", "Loop", n, None, false);
            let id = e.add_clip(project::edit::NewClip { track: track.clone(), tick: 0.0, blob: Some("loopfile".into()), frames: n, name: "Loop".into(), offset: 0.0, lane: None, ch: None }, false);
            e.commit();
            id
        });
        let song = d.song();
        let c = song.clips.iter().find(|c| c.id == id).unwrap().clone();
        let plan = loop_warp(Guess { bpm: 87.5, from: From::Length }, &c.span, r);
        d.ed.tx("Warp", |e| apply_loop(e, &id, &c.span, &plan, &Warp { on: true, mode: "complex".into(), transpose: 0.0, formants: false }));
        let c = d.song().clips.iter().find(|c| c.id == id).unwrap().clone();
        assert_eq!(c.wb, Some(88.0));
        assert!(c.warp.as_ref().unwrap().on);
        assert_eq!(c.wm.len(), 2, "a marker at each end");
        assert!(d.undo().is_some());
        let c = d.song().clips.iter().find(|c| c.id == id).unwrap().clone();
        assert!(c.warp.is_none() || !c.warp.as_ref().unwrap().on);
        assert!(c.wm.is_empty());
    }

    // The rest of web/scripts/tempo-test.mjs (deleted with the web editor): made-up drum loops, sounds with no pulse, and Auto-Warp's settled beats.
    struct Lcg(u64);
    impl Lcg { fn next(&mut self) -> f32 { self.0 = self.0 * 16807 % 2147483647; (self.0 as f64 / 2147483647.0 * 2.0 - 1.0) as f32 } }
    const RATE: f64 = 48000.0;
    /// Kick on 1 and 3, snare on 2 and 4, hats on eighths (or sixteenths).
    fn drums(r: &mut Lcg, bpm: f64, bars: usize, sixteenths: bool, extra: usize, swing: f64, hats: f32) -> Vec<Vec<f32>> {
        let beat = 60.0 / bpm * RATE;
        let frames = (bars as f64 * 4.0 * beat).round() as usize + extra;
        let mut x = vec![0f32; frames];
        let hit = |x: &mut Vec<f32>, at: usize, len: usize, f: &mut dyn FnMut(usize) -> f32| { for i in 0..len { if at + i < frames { x[at + i] += f(i); } } };
        for b in 0..bars * 4 {
            let at = (b as f64 * beat).round() as usize;
            if b % 2 == 0 { hit(&mut x, at, 9000, &mut |i| 0.9 * (2.0 * std::f32::consts::PI * 55.0 * i as f32 / RATE as f32).sin() * (-(i as f32) / 2500.0).exp()); }
            else { hit(&mut x, at, 6000, &mut |i| 0.6 * r.next() * (-(i as f32) / 1500.0).exp()); }
            let subs = if sixteenths { 4 } else { 2 };
            for sub in 0..subs {
                let off = (at as f64 + sub as f64 * beat / subs as f64 + if sub % 2 == 1 { swing * beat / subs as f64 } else { 0.0 }).round() as usize;
                if hats > 0.0 { hit(&mut x, off, 1500, &mut |i| hats * r.next() * (-(i as f32) / 300.0).exp()); }
            }
        }
        vec![x]
    }

    #[test]
    fn drum_loops_read_their_tempo_and_steady_sounds_have_none() {
        let mut r = Lcg(1);
        let g = |x: &[Vec<f32>]| bpm_from_loop(x, RATE);
        assert_eq!(g(&drums(&mut r, 92.0, 4, false, 0, 0.0, 0.25)), Some(92.0));
        assert_eq!(g(&drums(&mut r, 140.0, 2, false, 0, 0.0, 0.25)), Some(140.0));
        assert_eq!(g(&drums(&mut r, 120.0, 1, false, 0, 0.0, 0.25)), Some(120.0));
        assert_eq!(g(&drums(&mut r, 87.5, 8, false, 0, 0.0, 0.25)), Some(87.5), "8 bars at 87.5 keeps the fraction");
        assert_eq!(g(&drums(&mut r, 100.0, 2, false, 0, 0.3, 0.25)), Some(100.0), "swing");
        assert_eq!(g(&drums(&mut r, 120.0, 4, true, 0, 0.0, 0.25)), Some(120.0), "sixteenth hats");
        for bpm in [100.0, 120.0, 128.0, 140.0] { assert_eq!(g(&drums(&mut r, bpm, 4, false, 0, 0.0, 0.0)), Some(bpm), "kick and snare only at {bpm}"); }
        let mut five = vec![0f32; (2.5 * RATE) as usize];
        for b in 0..5 { let at = (b as f64 * 0.5 * RATE) as usize; for i in 0..9000 { if at + i < five.len() { five[at + i] += 0.9 * (2.0 * std::f32::consts::PI * 55.0 * i as f32 / 48000.0).sin() * (-(i as f32) / 2500.0).exp(); } } }
        assert_eq!(g(&[five]), Some(120.0), "five beats in 2.5 s");
        let dnb = g(&drums(&mut r, 174.0, 8, true, 0, 0.0, 0.25));
        assert!(dnb == Some(174.0) || dnb == Some(87.0), "174 or its half time: {dnb:?}");
        assert_eq!(g(&drums(&mut r, 92.0, 4, false, 1105, 0.0, 0.25)), Some(92.0), "MP3 padding");

        let one_shot: Vec<f32> = (0..72000).map(|i| 0.9 * (2.0 * std::f32::consts::PI * 55.0 * i as f32 / 48000.0).sin() * (-(i as f32) / 4000.0).exp()).collect();
        assert_eq!(g(&[one_shot]), None, "a one-shot");
        let pad: Vec<f32> = (0..384000).map(|i| 0.3 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48000.0).sin() * (0.8 + 0.2 * (i as f32 / 30000.0).sin())).collect();
        assert_eq!(g(&[pad]), None, "a pad");
        let mut scattered = vec![0f32; (RATE * 9.3).round() as usize];
        for _ in 0..14 { let at = (((r.next() + 1.0) / 2.0) * (scattered.len() - 5000) as f32) as usize; for i in 0..4000 { scattered[at + i] += 0.5 * r.next() * (-(i as f32) / 800.0).exp(); } }
        assert_eq!(g(&[scattered]), None, "scattered hits");
        for secs in [2usize, 5, 10, 30] {
            let n = 48000 * secs;
            let sine: Vec<f32> = (0..n).map(|i| 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin()).collect();
            assert_eq!(g(&[sine]), None, "a {secs} s 1 kHz sine");
            let tone: Vec<f32> = (0..n).map(|i| 0.5 * (2.0 * std::f32::consts::PI * 441.0 * i as f32 / 48000.0).sin()).collect();
            assert_eq!(g(&[tone]), None, "a {secs} s 441 Hz tone");
            for k in 0..5 { let noise: Vec<f32> = (0..n).map(|_| 0.3 * r.next()).collect(); assert_eq!(g(&[noise]), None, "{secs} s of white noise ({k})"); }
        }
        assert_eq!(g(&drums(&mut r, 120.0, 20, false, 0, 0.0, 0.25)), None, "over 30 s is not a loop");
        assert_eq!(bpm_from_name("Mix 2024 final"), None);
        assert_eq!(bpm_from_name("Groove_87.5_BPM"), Some(87.5));
    }

    #[test]
    fn found_beats_settle_by_octaves_toward_the_project_and_round_to_whole_bpm() {
        let grid = |bpm: f64, n: usize, from: f64| -> Vec<f64> { (0..n).map(|i| (from + i as f64 * 60.0 * RATE / bpm).round()).collect() };
        let kick = settle_beats(&Beats { beats: grid(199.34, 64, 1000.0), bpm: 199.34, downbeat: 3 }, 100.0);
        assert_eq!((kick.bpm, kick.beats.len(), kick.beats[kick.downbeat]), (100.0, 32, grid(199.34, 64, 1000.0)[3]));
        assert_eq!(settle_beats(&Beats { beats: grid(199.34, 64, 0.0), bpm: 199.34, downbeat: 0 }, 120.0).bpm, 100.0);
        let slow = settle_beats(&Beats { beats: grid(60.0, 20, 0.0), bpm: 60.0, downbeat: 1 }, 120.0);
        assert_eq!((slow.bpm, slow.beats.len(), slow.downbeat, slow.beats[1]), (120.0, 39, 2, 24000.0), "half time is doubled");
        assert_eq!(settle_beats(&Beats { beats: grid(119.84, 32, 0.0), bpm: 119.84, downbeat: 0 }, 120.0).bpm, 120.0);
        assert_eq!(settle_beats(&Beats { beats: grid(97.4, 32, 0.0), bpm: 97.4, downbeat: 0 }, 100.0).bpm, 97.0);
        assert_eq!(settle_beats(&Beats { beats: grid(150.0, 32, 0.0), bpm: 150.0, downbeat: 0 }, 100.0).bpm, 150.0, "a real tempo isn't folded");
    }
}
