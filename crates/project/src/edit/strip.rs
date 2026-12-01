//! Strip Silence (Pro Tools' Strip Silence; web strip.ts and main.tsx stripPlan/stripPieces): the loud stretches of a
//! clip's audio from its levels, and the pieces Strip (keeps them) or Separate (cuts there, keeps all) makes of each
//! clip for `Editor::cut_into`. Pure: levels in, source-frame pieces out.
use super::{length_ticks, src_to_ticks, ticks_to_src};
use crate::types::Clip;
use crate::Song;

/// Threshold in dBFS; the rest in ms.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Audio under this level counts as silence.
    pub db: f64,
    /// A quiet stretch shorter than this stays (Minimum Strip Duration).
    pub silence: f64,
    /// A loud stretch shorter than this goes (a click, a breath).
    pub clip: f64,
    /// Kept before each loud stretch, so its attack stays (Clip Start Pad).
    pub pre: f64,
    /// Kept after it, so its tail rings out (Clip End Pad).
    pub post: f64,
}
impl Default for Settings { fn default() -> Self { Settings { db: -48.0, silence: 250.0, clip: 50.0, pre: 10.0, post: 80.0 } } }

/// The stretches of [from, to) (source frames) to keep: louder than the threshold after the clip's gain, quiet gaps
/// shorter than the minimum joined up, loud bits shorter than the minimum dropped, then the pads added. `lv` holds
/// one level per `block` frames from frame 0.
pub fn loud_parts(lv: &[f32], block: f64, from: f64, to: f64, s: &Settings, rate: f64, gain_db: f64) -> Vec<(f64, f64)> {
    let ms = |v: f64| (v / 1000.0 * rate).max(0.0);
    let thr = 10f64.powf((s.db - gain_db) / 20.0);
    let mut runs: Vec<(f64, f64)> = vec![];
    let (b0, b1) = ((from / block).floor().max(0.0) as usize, ((to / block).ceil().max(0.0) as usize).min(lv.len()));
    for b in b0..b1 {
        if (lv[b] as f64) < thr { continue; }
        let (a, e) = (from.max(b as f64 * block), to.min((b + 1) as f64 * block));
        match runs.last_mut() { Some(l) if l.1 >= a => l.1 = e, _ => runs.push((a, e)) }
    }
    let mut joined: Vec<(f64, f64)> = vec![];
    for r in runs {
        match joined.last_mut() { Some(l) if r.0 - l.1 < ms(s.silence) => l.1 = r.1, _ => joined.push(r) }
    }
    let mut out: Vec<(f64, f64)> = vec![];
    for (a, e) in joined {
        if e - a < ms(s.clip) { continue; }
        let (pa, pe) = (from.max((a - ms(s.pre)).round()), to.min((e + ms(s.post)).round()));
        match out.last_mut() { Some(l) if l.1 >= pa => l.1 = l.1.max(pe), _ => out.push((pa, pe)) }
    }
    out
}

/// Separate: [from, to) cut at every edge of the kept stretches, nothing taken out.
pub fn separate_parts(keep: &[(f64, f64)], from: f64, to: f64) -> Vec<(f64, f64)> {
    let mut cuts: Vec<f64> = std::iter::once(from).chain(keep.iter().flat_map(|&(a, e)| [a, e])).chain(std::iter::once(to))
        .filter(|f| *f >= from && *f <= to).collect();
    cuts.sort_by(|a, b| a.total_cmp(b));
    cuts.dedup();
    cuts.windows(2).map(|w| (w[0], w[1])).filter(|(a, e)| e > a).collect()
}

/// What Strip Silence looks at in one clip: the stretch [from, to) in source frames (the range's part of it, else
/// all of it) and what stays there.
#[derive(Clone, Debug, PartialEq)]
pub struct Part { pub clip: String, pub track: String, pub from: f64, pub to: f64, pub keep: Vec<(f64, f64)> }

/// The plan for these clips with their levels (`levels(clip)`, one per `block` frames; None: not found yet).
pub fn plan<'a>(song: &Song, clips: impl IntoIterator<Item = &'a Clip>, range: Option<(f64, f64)>, s: &Settings, block: f64,
    levels: impl Fn(&Clip) -> Option<std::sync::Arc<Vec<f32>>>) -> (Vec<Part>, Option<String>) {
    let (mut parts, mut waiting) = (vec![], None);
    for c in clips {
        if c.lane.as_deref().is_some_and(|l| !l.is_empty()) || c.blob.is_none() || c.notes.is_some() { continue; }
        let Some(lv) = levels(c) else { waiting.get_or_insert_with(|| c.name.clone()); continue };
        let (o, end, len) = (c.span.o, c.span.o + c.span.n, length_ticks(song, c));
        let (from, to) = match range {
            Some((rs, re)) => (o + ticks_to_src(song, c, (rs - c.span.s).max(0.0), o), end.min(o + ticks_to_src(song, c, len.min(re - c.span.s), o))),
            None => (o, end),
        };
        if to > from { parts.push(Part { clip: c.id.clone(), track: c.span.t.clone(), from, to, keep: loud_parts(&lv, block, from, to, s, song.rate, c.gain_db) }); }
    }
    (parts, waiting)
}

/// The pieces each clip becomes: Strip keeps the loud stretches, Separate cuts there and keeps all. Outside a range,
/// clips stay whole.
pub fn pieces(song: &Song, parts: &[Part], separate: bool) -> Vec<(String, Vec<(f64, f64)>)> {
    parts.iter().filter_map(|p| {
        let c = song.clips.iter().find(|c| c.id == p.clip)?;
        let (o, end) = (c.span.o, c.span.o + c.span.n);
        let inner = if separate { separate_parts(&p.keep, p.from, p.to) } else { p.keep.clone() };
        let mut ps: Vec<(f64, f64)> = vec![];
        let all = (p.from > o).then_some((o, p.from)).into_iter().chain(inner).chain((p.to < end).then_some((p.to, end)));
        for q in all {
            match ps.last_mut() { Some(l) if !separate && l.1 >= q.0 => l.1 = l.1.max(q.1), _ => ps.push(q) }
        }
        Some((p.clip.clone(), ps))
    }).collect()
}

/// The preview on the timeline, in ticks: (track, start, end, kept) for every stretch looked at.
pub fn preview(song: &Song, parts: &[Part]) -> Vec<(String, f64, f64, bool)> {
    let mut out = vec![];
    for p in parts {
        let Some(c) = song.clips.iter().find(|c| c.id == p.clip) else { continue };
        let tick = |f: f64| c.span.s + src_to_ticks(song, c, f - c.span.o, c.span.o);
        let mut at = p.from;
        for &(a, e) in &p.keep {
            if a > at { out.push((p.track.clone(), tick(at), tick(a), false)); }
            out.push((p.track.clone(), tick(a), tick(e), true));
            at = e;
        }
        if p.to > at { out.push((p.track.clone(), tick(at), tick(p.to), false)); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loud_parts_join_gaps_drop_clicks_and_pad() {
        // 128-frame blocks at 48 kHz: loud 0-10, quiet 10-12 (5 ms gap), loud 12-40, quiet, a click at 150 (over 250 ms on), quiet.
        let mut lv = vec![0f32; 200];
        for b in (0..10).chain(12..40) { lv[b] = 0.5; }
        lv[150] = 0.5;
        let s = Settings::default();
        let k = loud_parts(&lv, 128.0, 0.0, 200.0 * 128.0, &s, 48000.0, 0.0);
        assert_eq!(k, vec![(0.0, 40.0 * 128.0 + 3840.0)], "the 5 ms gap joins, the click goes, 80 ms of tail");
        // Clip gain: -10 dB makes 0.5 (-6 dBFS) quieter than a -12 dB threshold.
        assert!(loud_parts(&lv, 128.0, 0.0, 25600.0, &Settings { db: -12.0, ..s }, 48000.0, -10.0).is_empty());
    }

    #[test]
    fn separate_cuts_at_every_edge() {
        assert_eq!(separate_parts(&[(10.0, 20.0), (30.0, 40.0)], 0.0, 50.0), vec![(0.0, 10.0), (10.0, 20.0), (20.0, 30.0), (30.0, 40.0), (40.0, 50.0)]);
        assert_eq!(separate_parts(&[(0.0, 50.0)], 0.0, 50.0), vec![(0.0, 50.0)]);
    }
}
