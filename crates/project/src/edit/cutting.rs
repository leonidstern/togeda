//! Sample cutting shared by the editor and `togeda` (web cutting.ts and quantize.ts `cuts`; Leo 2026-11-30, the
//! sample cutting page): Separate Clip at Transients and On Grid. Where each clip is cut, as source-frame pieces for
//! `Editor::cut_into`; hits come from the caller (the app's analysis, or togeda-render's onsets). Pure.
use super::{js_round, length_ticks, map_of, src_to_ticks, ticks_to_src};
use crate::types::Clip;
use crate::Song;

/// Cuts closer than this to a clip's edge or to each other are left out: 10 ms at 48 kHz.
pub const MIN_PIECE: f64 = 480.0;
/// A cut sits this far ahead of its hit, so no attack is cut into (2 ms at 48 kHz).
pub const PRE_HIT: f64 = 96.0;
/// The rate hits and levels are measured at.
pub const RATE: f64 = 48000.0;
/// The most pieces one Separate Clip or Slice to MIDI Track (On Grid, At Transients) or `togeda split`/`kit` makes:
/// past it nothing changes and the person is told (Leo 2026-12-04, "refuse"; an hour-long clip on a fine grid made
/// tens of thousands and the editor stopped answering).
pub const MAX_PIECES: usize = 1000;

/// How many pieces `pieces_at`'s answer cuts the clips into.
pub fn piece_count(pieces: &[(String, Vec<(f64, f64)>)]) -> usize { pieces.iter().map(|(_, p)| p.len()).sum() }

/// Why a cut into these pieces is refused, or None: "On Grid would make 18,400 pieces; the limit is 1,000. Select less
/// or widen the grid." `how` names the cut ("On Grid", "At Transients"), `fix` ends the sentence.
pub fn too_many(pieces: &[(String, Vec<(f64, f64)>)], how: &str, fix: &str) -> Option<String> {
    let n = piece_count(pieces);
    (n > MAX_PIECES).then(|| format!("{how} would make {} pieces; the limit is {}. {fix}", thousands(n), thousands(MAX_PIECES)))
}

/// 18400 as "18,400".
pub fn thousands(n: usize) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() { if i > 0 && (d.len() - i) % 3 == 0 { out.push(','); } out.push(c); }
    out
}

/// A hit in a track's audio: where it is heard (ticks) and how loud its attack is (dB).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit { pub track: String, pub tick: f64, pub db: f64 }

/// How loud a hit at source frame f is: the peak of its first 10 ms, in dB (quantize.ts hitDb).
pub fn hit_db(channels: &[Vec<f32>], f: f64, rate: f64) -> f64 {
    let len = channels.first().map_or(0, Vec::len) as f64;
    let end = (f + (rate * 0.01).round()).min(len);
    let mut peak = 0f32;
    for ch in channels {
        let mut i = f.max(0.0);
        while i < end { peak = peak.max(ch[i as usize].abs()); i += 1.0; }
    }
    if peak > 0.0 { 20.0 * (peak as f64).log10() } else { -120.0 }
}

/// A hit at source frame `f` of clip `c`, at its place on the timeline.
pub fn hit_at(song: &Song, c: &Clip, f: f64, pcm: &[Vec<f32>], rate: f64) -> Hit {
    Hit { track: c.span.t.clone(), tick: c.span.s + src_to_ticks(song, c, f - c.span.o, c.span.o), db: hit_db(pcm, f, rate) }
}

/// How loud a hit at source frame f is from a file's levels (the peak of every `LEVEL_BLOCK` frames, Analyze.cpp):
/// the loudest block in its first 10 ms (to within 3 ms), in dB.
pub fn level_db(levels: &[f32], f: f64, rate: f64) -> f64 {
    let (a, b) = ((f / LEVEL_BLOCK).floor().max(0.0) as usize, (((f + rate * 0.01) / LEVEL_BLOCK).ceil() as usize).min(levels.len()));
    let peak = levels.get(a..b.max(a)).unwrap_or(&[]).iter().fold(0f32, |m, x| m.max(x.abs()));
    if peak > 0.0 { 20.0 * (peak as f64).log10() } else { -120.0 }
}
/// Frames per level (Analyze.cpp kLevelBlock, strip.ts STRIP_BLOCK).
pub const LEVEL_BLOCK: f64 = 128.0;

/// The hits in tracks' audio between ticks s and e (main.tsx quantHits): each unmuted audio clip on these tracks
/// (takes left out), its file's onsets inside the clip at its place on the timeline, each with its attack's level.
/// `found` gives a file's onsets and levels; a file it has nothing for yet is an `Err` with that clip's name.
pub fn hits_in<'a>(song: &Song, tracks: &[String], s: f64, e: f64, found: impl Fn(&str) -> Option<(&'a [f64], &'a [f32])>) -> Result<Vec<Hit>, String> {
    let mut hits = vec![];
    for c in &song.clips {
        if c.lane.as_deref().is_some_and(|l| !l.is_empty()) || c.mute || c.notes.is_some() || !tracks.contains(&c.span.t) { continue; }
        let Some(blob) = c.blob.as_deref() else { continue };
        let (c0, c1) = (c.span.s, c.span.s + length_ticks(song, c));
        if c1 <= s || c0 >= e { continue; }
        let (onsets, levels) = found(blob).ok_or_else(|| c.name.clone())?;
        for &f in onsets.iter().filter(|f| **f >= c.span.o && **f < c.span.o + c.span.n) {
            hits.push(Hit { track: c.span.t.clone(), tick: c0 + src_to_ticks(song, c, f - c.span.o, c.span.o), db: level_db(levels, f, RATE) });
        }
    }
    Ok(hits)
}

/// The cuts: the lead's hits (or every track's), the quiet ones left out by the sensitivity (0 keeps hits within
/// 6 dB of the loudest, 1 within 48 dB), and hits closer than `merge` ticks to the one before joined into it.
pub fn cuts(hits: &[Hit], lead: Option<&str>, sensitivity: f64, merge: f64, s: f64, e: f64) -> Vec<f64> {
    let mine: Vec<&Hit> = hits.iter().filter(|h| lead.is_none_or(|l| h.track == l) && h.tick > s && h.tick < e).collect();
    if mine.is_empty() { return vec![]; }
    let loud = mine.iter().fold(f64::NEG_INFINITY, |m, h| m.max(h.db));
    let floor = loud - 6.0 - 42.0 * sensitivity.clamp(0.0, 1.0);
    let mut ts: Vec<f64> = mine.iter().filter(|h| h.db >= floor).map(|h| h.tick).collect();
    ts.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<f64> = vec![];
    for t in ts { if out.last().is_none_or(|l| t - l >= merge) { out.push(js_round(t)); } }
    out
}

/// Hits fixed by hand (Beat Detective's Edit): `remove` takes out found hits within `tol` ticks, `add` puts hits in.
pub fn edit_hits(found: Vec<f64>, add: &[f64], remove: &[f64], tol: f64) -> Vec<f64> {
    if add.is_empty() && remove.is_empty() { return found; }
    let mut all: Vec<f64> = found.into_iter().filter(|t| !remove.iter().any(|r| (r - t).abs() <= tol)).chain(add.iter().copied()).collect();
    all.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<f64> = vec![];
    for t in all { if out.last().is_none_or(|l| t - l > tol) { out.push(js_round(t)); } }
    out
}

/// Ticks spanning `frames` from tick s (model.ts ticksFor).
pub fn ticks_for(song: &Song, s: f64, frames: f64) -> f64 { let m = map_of(song); m.tick_at(m.frame_at(s) + frames) - s }

/// Grid lines from s to e (both edges in), `step` ticks apart counted from each bar's start (Separate Clip on Grid).
pub fn grid_lines(song: &Song, s: f64, e: f64, step: f64) -> Vec<f64> {
    let mut out = vec![];
    if !(step > 0.0) || e <= s { return out; }
    let map = map_of(song);
    let mut b = map.tick_of_bar((map.bar_at(s.max(0.0)) + 1e-9).floor());
    while b <= e {
        let tpb = map.ticks_per_bar_at(b);
        let mut t = b;
        while t < b + tpb - 0.5 && t <= e { if t >= s { out.push(js_round(t)); } t += step; }
        if !(tpb > 0.0) { break; }
        b += tpb;
    }
    out
}

/// The pieces each audio clip becomes when cut at the ticks `at` gives it (each track's own list), in source frames:
/// everything kept, only cut. A range limits the cuts to it; a cut under MIN_PIECE from an edge or the cut before is
/// left out. Only the clips that get a cut are listed.
pub fn pieces_at<'a>(song: &Song, clips: impl IntoIterator<Item = &'a Clip>, at: impl Fn(&Clip) -> Vec<f64>, range: Option<(f64, f64)>) -> Vec<(String, Vec<(f64, f64)>)> {
    let mut out = vec![];
    for c in clips {
        if c.blob.is_none() || c.notes.is_some() { continue; }
        let (o, end, c0) = (c.span.o, c.span.o + c.span.n, c.span.s);
        let c1 = c0 + length_ticks(song, c);
        let (lo, hi) = (c0.max(range.map_or(f64::NEG_INFINITY, |r| r.0)), c1.min(range.map_or(f64::INFINITY, |r| r.1)));
        let mut frames: Vec<f64> = vec![];
        for t in at(c) {
            if t < lo || t > hi { continue; }
            let f = js_round(o + ticks_to_src(song, c, t - c0, c.span.o));
            if f - o < MIN_PIECE || end - f < MIN_PIECE || frames.last().is_some_and(|l| f - l < MIN_PIECE) { continue; }
            frames.push(f);
        }
        if frames.is_empty() { continue; }
        let mut ps = vec![];
        let mut x = o;
        for f in frames { ps.push((x, f)); x = f; }
        ps.push((x, end));
        out.push((c.id.clone(), ps));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn h(t: &str, tick: f64, db: f64) -> Hit { Hit { track: t.into(), tick, db } }

    #[test]
    fn cuts_drop_quiet_and_join_close_hits() {
        let hits = [h("a", 100.0, -3.0), h("a", 110.0, -4.0), h("a", 960.0, -60.0), h("a", 1920.0, -20.0), h("b", 500.0, 0.0)];
        // Sensitivity 0.5: floor = loudest - 27 dB. a's -60 dB hit is out, 110 joins 100 (merge 30).
        assert_eq!(cuts(&hits, Some("a"), 0.5, 30.0, 0.0, 1e9), vec![100.0, 1920.0]);
        // All tracks: b's 0 dB is the loudest, so the floor is -27 dB.
        assert_eq!(cuts(&hits, None, 0.5, 30.0, 0.0, 1e9), vec![100.0, 500.0, 1920.0]);
        // The range is open at both ends: only 110 is inside (100, 1920), and it is the loudest left.
        assert_eq!(cuts(&hits, Some("a"), 1.0, 30.0, 100.0, 1920.0), vec![110.0]);
        // Sensitivity 1 keeps hits within 48 dB (-51 here: -60 is still out); merge 1 keeps 110 apart from 100.
        assert_eq!(cuts(&hits, Some("a"), 1.0, 1.0, 0.0, 1e9), vec![100.0, 110.0, 1920.0]);
    }

    #[test]
    fn levels_give_a_hits_loudness() {
        let mut lv = vec![0f32; 20];
        lv[5] = 0.5; // frames 640-767
        assert!((level_db(&lv, 600.0, RATE) - 20.0 * 0.5f64.log10()).abs() < 1e-9, "within its first 10 ms");
        assert_eq!(level_db(&lv, 1000.0, RATE), -120.0);
        assert_eq!(level_db(&lv, 1e9, RATE), -120.0);
    }

    #[test]
    fn edits_add_and_remove_hits() {
        assert_eq!(edit_hits(vec![100.0, 500.0, 900.0], &[], &[], 10.0), vec![100.0, 500.0, 900.0]);
        assert_eq!(edit_hits(vec![100.0, 500.0, 900.0], &[700.0, 905.0], &[495.0], 10.0), vec![100.0, 700.0, 900.0]);
    }

    #[test]
    fn hit_level_is_the_first_10_ms_peak() {
        let mut ch = vec![0f32; 2000];
        ch[1000] = 0.5;
        ch[1600] = 1.0; // past 10 ms (480 frames) from 1000
        assert!((hit_db(&[ch.clone()], 1000.0, RATE) - 20.0 * 0.5f64.log10()).abs() < 1e-9);
        assert_eq!(hit_db(&[vec![0f32; 10]], 0.0, RATE), -120.0);
        assert_eq!(hit_db(&[ch], 1990.0, RATE), -120.0);
    }
}
