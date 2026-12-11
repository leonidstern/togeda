//! Convert to MIDI (Leo 2026-12-11, "do recs" 1-6 of the audio and voice to MIDI page): audio clips, or the selected
//! time on them, heard as notes on a new MIDI track under each source track; the audio stays as it is, so both can be
//! heard. The hearing is crate::transcribe; this file takes clips to source frames and back to ticks, snaps the notes
//! to the key and the grid, and places the track. The app (timeline_tomidi.rs) and `togeda tomidi` both come here.
use super::*;
use super::cutting::PRE_HIT;
use super::kit::{self, Label};
use crate::music::{quantize, snap_to_scale, Quantize};
use crate::transcribe::{self as tr, Heard, MelodyOpts};
use crate::types::Note;

/// What the audio is heard as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Melody, Drums, Beatbox, Chords }
impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Melody, Kind::Drums, Kind::Beatbox, Kind::Chords];
    /// The menu's words.
    pub fn label(self) -> &'static str {
        match self { Kind::Melody => "Melody", Kind::Drums => "Drums", Kind::Beatbox => "Beatbox to Drums", Kind::Chords => "Chords" }
    }
    /// `togeda tomidi --<word>`.
    pub fn word(self) -> &'static str {
        match self { Kind::Melody => "melody", Kind::Drums => "drums", Kind::Beatbox => "beatbox", Kind::Chords => "chords" }
    }
    pub fn from_word(w: &str) -> Option<Kind> { Kind::ALL.into_iter().find(|k| k.word() == w) }
    /// What the new track is called after its source track's name.
    fn suffix(self) -> &'static str {
        match self { Kind::Melody => "Melody", Kind::Drums => "Drums", Kind::Beatbox => "Beat", Kind::Chords => "Chords" }
    }
    /// Drums and beatbox need the hits the engine finds (findHits); the others hear the audio itself.
    pub fn needs_hits(self) -> bool { matches!(self, Kind::Drums | Kind::Beatbox) }
}

/// How it's done. The defaults are what the menu does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opts {
    pub kind: Kind,
    /// A melody's slides and vibrato as the pitch bend lane (±2 semitones).
    pub bend: bool,
    /// A melody's notes a little off the key move onto it (the project's scale, else the key the notes say).
    pub key: bool,
    /// Note starts move toward this grid (ticks; 0 none) by `amount` (0..1).
    pub grid: f64,
    pub amount: f64,
    /// 0..1: higher keeps quieter notes and splits on softer attacks (melody).
    pub sensitivity: f64,
    /// The shortest melody note, ms.
    pub shortest_ms: f64,
}
impl Opts {
    pub fn new(kind: Kind) -> Opts { Opts { kind, bend: false, key: true, grid: PPQ / 4.0, amount: 0.5, sensitivity: 0.5, shortest_ms: 70.0 } }
}

/// A piece of a clip to hear: [a, b) in its source frames.
#[derive(Clone, Debug)]
pub struct Source { pub clip: String, pub a: f64, pub b: f64 }

/// A note made: pitch, start and length in song ticks, velocity, and how sure the hearing was (0..1).
#[derive(Clone, Debug, PartialEq)]
pub struct Made { pub p: i64, pub t: f64, pub d: f64, pub v: i64, pub sure: f64 }

/// One new track's worth: which track it was heard from, its name, role, notes, pitch bend (song ticks, 0..1) and a
/// line on what was heard ("in A Minor, 4 cents flat").
#[derive(Clone, Debug)]
pub struct Heard2 { pub from: String, pub name: String, pub role: &'static str, pub notes: Vec<Made>, pub bend: Vec<(f64, f64)>, pub said: String }

/// The audio clips' pieces to hear: each whole, or its part between song ticks s and e.
pub fn sources_of<'a>(song: &Song, clips: impl IntoIterator<Item = &'a Clip>, range: Option<(f64, f64)>) -> Vec<Source> {
    clips.into_iter().filter(|c| c.blob.is_some() && c.notes.is_none()).filter_map(|c| {
        let (mut a, mut b) = (c.span.o, c.span.o + c.span.n);
        if let Some((s, e)) = range {
            if s > c.span.s { a = a.max(c.span.o + ticks_to_src(song, c, s - c.span.s, c.span.o)); }
            if e < c.end_tick { b = b.min(c.span.o + ticks_to_src(song, c, e - c.span.s, c.span.o)); }
        }
        (b > a).then(|| Source { clip: c.id.clone(), a, b })
    }).collect()
}

/// The tick of source frame `f` of clip `c`.
fn tick_of(song: &Song, c: &Clip, f: f64) -> f64 { c.span.s + src_to_ticks(song, c, f - c.span.o, c.span.o) }

/// A clip's channel (or its first two) between source frames a and b, each as long as b - a: what a file lacks (a
/// channel shorter than another, past its end) is silence, and so is a sample that isn't a number.
fn chans_of(c: &Clip, chs: &[Vec<f32>], a: f64, b: f64) -> Vec<Vec<f32>> {
    let (a, b) = (a.max(0.0) as usize, b.max(0.0) as usize);
    let pick: Vec<&Vec<f32>> = match c.ch { Some(k) => chs.get(k as usize).or(chs.first()).into_iter().collect(), None => chs.iter().take(2).collect() };
    if pick.is_empty() || b <= a { return vec![vec![0.0; b.saturating_sub(a)]]; }
    pick.iter().map(|ch| (a..b).map(|i| ch.get(i).copied().filter(|x| x.is_finite()).unwrap_or(0.0)).collect()).collect()
}

/// The same, as one: the channels' mean, or the first channel alone when they cancel (a stereo take out of phase).
fn mono_of(c: &Clip, chs: &[Vec<f32>], a: f64, b: f64) -> Vec<f32> {
    let x = chans_of(c, chs, a, b);
    if x.len() == 1 { return x.into_iter().next().unwrap(); }
    let mix: Vec<f32> = (0..x[0].len()).map(|i| x.iter().map(|ch| ch[i]).sum::<f32>() / x.len() as f32).collect();
    let pow = |v: &[f32]| v.iter().map(|s| (*s as f64).powi(2)).sum::<f64>();
    let each = x.iter().map(|ch| pow(ch)).sum::<f64>() / x.len() as f64;
    if each > 0.0 && pow(&mix) < 0.1 * each { return x.into_iter().next().unwrap(); }
    mix
}

/// The clips' pieces heard: one result for each source track, in the order the tracks first come. `audio` gives a
/// file's channels at `rate` (clips' source frames) by its hash; `hits` (drums and beatbox) its hits in the same frames.
pub fn hear<'a>(song: &Song, sources: &[Source], rate: f64, audio: impl Fn(&str) -> Option<&'a [Vec<f32>]>, hits: impl Fn(&str) -> Option<&'a [f64]>, o: &Opts) -> Result<Vec<Heard2>, String> {
    if sources.is_empty() { return Err("Select audio clips, or time on audio tracks, to convert".into()); }
    let clip = |id: &str| song.clips.iter().find(|c| c.id == id).cloned();
    let mut tracks: Vec<String> = vec![];
    let mut by: Vec<Vec<(std::sync::Arc<Clip>, f64, f64)>> = vec![];
    for s in sources {
        let c = clip(&s.clip).ok_or("A clip went away")?;
        if c.blob.is_none() || c.notes.is_some() { continue; }
        let i = match tracks.iter().position(|t| *t == c.span.t) { Some(i) => i, None => { tracks.push(c.span.t.clone()); by.push(vec![]); tracks.len() - 1 } };
        let (a, b) = (s.a.max(c.span.o), s.b.min(c.span.o + c.span.n));
        if b > a { by[i].push((c, a, b)); }
    }
    if tracks.is_empty() { return Err("Convert to MIDI works on audio clips".into()); }
    let mut out = vec![];
    for (tid, pieces) in tracks.iter().zip(by) {
        let name = find_track(song, tid).map_or("Audio".to_string(), |t| t.name.clone());
        let mut made: Vec<Made> = vec![];
        let mut bend: Vec<(f64, f64)> = vec![];
        let mut said = String::new();
        match o.kind {
            Kind::Melody => {
                let mo = MelodyOpts { sensitivity: o.sensitivity, shortest: o.shortest_ms / 1000.0, ..MelodyOpts::default() };
                let mut heard: Vec<(std::sync::Arc<Clip>, f64, Heard)> = vec![];
                let mut tunes = vec![];
                for (c, a, b) in &pieces {
                    let h = c.blob.as_deref().and_then(&audio).ok_or_else(|| format!("{}: its audio isn't here yet", c.name))?;
                    let (hs, tune) = tr::melody(&mono_of(c, h, *a, *b), rate, mo);
                    if !hs.is_empty() { tunes.push(tune); }
                    heard.extend(hs.into_iter().map(|x| (c.clone(), *a, x)));
                }
                let top = heard.iter().map(|x| x.2.db).fold(f64::NEG_INFINITY, f64::max);
                let lens: Vec<(i64, f64)> = heard.iter().map(|x| (x.2.pitch, x.2.b - x.2.a)).collect();
                let scale: Option<(i64, String)> = if !o.key { None } else {
                    song.scale.as_ref().map(|s| (s.root as i64, s.mode.clone()))
                        .or_else(|| tr::key_of(&lens).filter(|k| k.2 >= 0.6).map(|k| (k.0, k.1.to_string())))
                };
                if let Some((r, m)) = &scale { said = format!("in {}", crate::music::scale_name(*r, m)); }
                if let Some(t) = tunes.first().filter(|t| t.abs() >= 0.1) {
                    let c = (t * 100.0).round();
                    said = [said, format!("{} cents {}", c.abs(), if c < 0.0 { "flat" } else { "sharp" })].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
                }
                for (c, a, h) in &heard {
                    let f = |s: f64| a + s * rate;
                    let (t0, t1) = (tick_of(song, c, f(h.a)), tick_of(song, c, f(h.b)));
                    // A note a little off the key (within 3/4 of a semitone of a key note) moves onto it.
                    let mut p = h.pitch;
                    if let Some((r, m)) = &scale {
                        let s = snap_to_scale(Some((*r, m.as_str())), p);
                        if s != p && (h.raw - s as f64).abs() <= 0.75 { p = s; }
                    }
                    made.push(Made { p, t: t0, d: (t1 - t0).max(1.0), v: tr::velocity(h.db, top), sure: h.sure });
                    if o.bend {
                        let off = (h.pitch - p) as f64;
                        let shifted = Heard { bend: h.bend.iter().map(|&(t, d)| (t, d + off)).collect(), ..h.clone() };
                        bend.extend(tr::bend_points(&shifted).into_iter().map(|(s, v)| (tick_of(song, c, f(s)), v)));
                    }
                }
            }
            Kind::Drums | Kind::Beatbox => {
                let mut sounds = vec![];
                let mut at: Vec<f64> = vec![];
                for (c, a, b) in &pieces {
                    let blob = c.blob.as_deref().unwrap_or_default();
                    let chs = audio(blob).ok_or_else(|| format!("{}: its audio isn't here yet", c.name))?;
                    let all = hits(blob).ok_or_else(|| format!("{}: its hits aren't found yet", c.name))?;
                    // In order, once each, at least 30 ms apart (two hits closer than that are one).
                    let mut inside: Vec<f64> = all.iter().copied().filter(|h| h.is_finite() && *h >= *a && *h < *b).collect();
                    inside.sort_by(f64::total_cmp);
                    let gap = rate * 0.03;
                    inside.dedup_by(|x, keep| *x - *keep < gap);
                    let src = chans_of(c, chs, 0.0, *b);
                    for (i, &h) in inside.iter().enumerate() {
                        let s = (h - PRE_HIT).max(*a);
                        let e = inside.get(i + 1).map_or(*b, |n| n - PRE_HIT).min(s + rate).max(s + 1.0);
                        let slice: Vec<Vec<f32>> = src.iter().map(|ch| ch[(s as usize).min(ch.len())..(e as usize).min(ch.len())].to_vec()).collect();
                        // Too short to hear, or silence (under -100 dB): no hit.
                        if slice[0].len() < 64 || slice.iter().flatten().all(|x| x.abs() < 1e-5) { continue; }
                        sounds.push(kit::hit_sound(&slice, rate, Some(&kit::before_of(&src, s))));
                        at.push(tick_of(song, c, h));
                    }
                }
                if sounds.is_empty() { return Err(format!("{name}: no hits found to make notes of")); }
                let labels: Vec<Label> = if o.kind == Kind::Beatbox {
                    sounds.iter().map(|s| tr::beatbox_label(s.low_all, s.high, s.centroid, s.noise, s.decay_ms)).collect()
                } else {
                    // The kit's own sorting (a low hit like the loop's kicks is a kick).
                    match kit::sort_kit(&sounds, true, None, kit::LAST_KEY) {
                        Ok((pads, of)) => of.iter().map(|o| pads[o.0].label.unwrap_or(Label::Perc)).collect(),
                        Err(_) => sounds.iter().map(|s| s.label).collect(),
                    }
                };
                let keys = gm_keys(&sounds, &labels);
                let mut top: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
                for (k, s) in keys.iter().zip(&sounds) { let e = top.entry(*k).or_insert(f64::NEG_INFINITY); *e = e.max(s.db); }
                for i in 0..sounds.len() {
                    made.push(Made { p: keys[i], t: at[i], d: PPQ / 4.0, v: tr::velocity(sounds[i].db, top[&keys[i]]), sure: 1.0 });
                }
                let mut count: Vec<(i64, usize)> = vec![];
                for k in &keys { match count.iter_mut().find(|x| x.0 == *k) { Some(x) => x.1 += 1, None => count.push((*k, 1)) } }
                count.sort();
                said = count.iter().map(|(k, n)| format!("{} {n}", crate::music::drum_name(*k).unwrap_or("Perc"))).collect::<Vec<_>>().join(", ");
            }
            Kind::Chords => {
                let mut frames: Vec<(f64, tr::Chroma)> = vec![];
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                for (c, a, b) in &pieces {
                    let h = c.blob.as_deref().and_then(&audio).ok_or_else(|| format!("{}: its audio isn't here yet", c.name))?;
                    lo = lo.min(tick_of(song, c, *a));
                    hi = hi.max(tick_of(song, c, *b));
                    frames.extend(tr::chroma(&mono_of(c, h, *a, *b), rate).into_iter().map(|x| (tick_of(song, c, a + x.t * rate), x)));
                }
                let (k0, k1) = ((lo / PPQ).floor() as i64, (hi / PPQ).ceil() as i64);
                let spans: Vec<Vec<&tr::Chroma>> = (k0..k1).map(|k| frames.iter().filter(|f| f.0 >= k as f64 * PPQ && f.0 < (k + 1) as f64 * PPQ).map(|f| &f.1).collect()).collect();
                let ch = tr::chords(&spans);
                let mut i = 0;
                let mut names = vec![];
                while i < ch.len() {
                    let mut j = i + 1;
                    while j < ch.len() && ch[j] == ch[i] { j += 1; }
                    if let Some(c) = ch[i] {
                        let (s, e) = (((k0 + i as i64) as f64 * PPQ).max(lo), ((k0 + j as i64) as f64 * PPQ).min(hi));
                        if e > s {
                            for (n, p) in tr::voicing(c).into_iter().enumerate() { made.push(Made { p, t: s, d: e - s, v: if n == 0 { 96 } else { 84 }, sure: 1.0 }); }
                            names.push(tr::chord_name(ch[i]));
                        }
                    }
                    i = j;
                }
                said = names.join(" ");
            }
        }
        // Toward the grid (starts only; a melody's notes then end before the next one starts).
        if o.grid > 0.0 && o.amount > 0.0 && o.kind != Kind::Chords {
            let as_notes: Vec<Note> = made.iter().map(|m| Note { id: String::new(), p: m.p, t: m.t, d: m.d, v: m.v, lk: false, c: None, r: None, off: false, op: None }).collect();
            let q = quantize(&as_notes, Quantize { grid: o.grid, strength: o.amount.clamp(0.0, 1.0), swing: 0.0, ends: false }, 0.0);
            for (m, n) in made.iter_mut().zip(q) { m.t = n.t; m.d = n.d; }
        }
        made.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.p.cmp(&b.p)));
        if o.kind == Kind::Melody {
            // One voice: of notes starting together (clips over each other) the loudest stays.
            made.dedup_by(|x, keep| { if (x.t - keep.t).abs() < 1.0 { if x.v > keep.v { std::mem::swap(x, keep); } true } else { false } });
            for i in 0..made.len().saturating_sub(1) { let next = made[i + 1].t; if made[i].t + made[i].d > next { made[i].d = (next - made[i].t).max(1.0); } }
        }
        let role = match o.kind {
            Kind::Drums | Kind::Beatbox => "drums",
            Kind::Chords => "chords",
            Kind::Melody => {
                let mut ps: Vec<f64> = made.iter().map(|m| m.p as f64).collect();
                ps.sort_by(|a, b| a.total_cmp(b));
                if ps.get(ps.len() / 2).is_some_and(|p| *p < 48.0) { "bass" } else { "lead" }
            }
        };
        bend.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.push(Heard2 { from: tid.clone(), name: format!("{name} {}", o.kind.suffix()), role, notes: made, bend, said });
    }
    Ok(out)
}

/// General MIDI keys for the hits: Kick 36, Snare 38, Hat 42, Open Hat 46, Cymbal 49, Perc 39 (Hand Clap); toms by
/// their pitch, low to high on 41, 45, 48, 50 (alike pitches, within 12 %, one key).
fn gm_keys(sounds: &[kit::HitSound], labels: &[Label]) -> Vec<i64> {
    let mut toms: Vec<f64> = sounds.iter().zip(labels).filter(|(_, l)| **l == Label::Tom).map(|(s, _)| s.low_hz.max(1.0)).collect();
    toms.sort_by(|a, b| a.total_cmp(b));
    let mut groups: Vec<f64> = vec![];
    for t in toms { if groups.last().is_none_or(|g| t > g * 1.12) { groups.push(t); } }
    let tom_keys = [41, 45, 48, 50];
    sounds.iter().zip(labels).map(|(s, l)| match l {
        Label::Kick => 36, Label::Snare => 38, Label::Hat => 42, Label::OpenHat => 46, Label::Cymbal => 49, Label::Perc => 39,
        Label::Tom => {
            let g = groups.iter().rposition(|g| s.low_hz.max(1.0) >= *g * 0.999).unwrap_or(0);
            // More than 4 tom pitches: spread over the 4 keys.
            let k = if groups.len() <= 4 { g } else { g * 4 / groups.len() };
            tom_keys[k.min(3)]
        }
    }).collect()
}

impl Editor {
    /// One heard result as a new MIDI track right after its source track: one MIDI clip on whole bars with the notes
    /// (and the pitch bend lane). Returns the track and the clip.
    pub fn place_heard(&mut self, h: &Heard2) -> Result<(String, String), String> {
        if h.notes.is_empty() { return Err(format!("{}: no notes heard", h.name)); }
        let song = self.song();
        let taken = |n: &str| song.tracks.iter().chain(song.returns.iter()).any(|t| t.name.eq_ignore_ascii_case(n));
        let mut name = h.name.clone();
        let mut k = 2;
        while taken(&name) { name = format!("{} {k}", h.name); k += 1; }
        let track = self.add_midi_track(&name, None, Some(&h.from));
        self.set_track_role(&track, Some(h.role));
        let song = self.song();
        let tm = map_of(&song);
        let s = h.notes.iter().map(|n| n.t).fold(f64::INFINITY, f64::min);
        let e = h.notes.iter().map(|n| n.t + n.d).fold(f64::NEG_INFINITY, f64::max);
        let b0 = tm.tick_of_bar((tm.bar_at(s) + 1e-9).floor());
        let b1 = tm.tick_of_bar(tm.bar_at(e - 1.0).ceil()).max(b0 + PPQ);
        let notes: Vec<(i64, f64, f64, i64)> = h.notes.iter().map(|n| (n.p, (n.t - b0).max(0.0).round(), n.d.round().max(1.0), n.v)).collect();
        let clip = self.add_midi_clip(&track, b0, b1 - b0, Some(&name), &notes, None, true).ok_or_else(|| format!("{name} can't take a MIDI clip"))?;
        if !h.bend.is_empty() {
            let pts: Vec<(f64, f64)> = h.bend.iter().map(|(t, v)| ((t - b0).max(0.0).round(), *v)).collect();
            self.set_clip_cc(&clip, "pb", Some(&pts), false);
        }
        self.commit();
        Ok((track, clip))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_word() {
        for k in Kind::ALL { assert_eq!(Kind::from_word(k.word()), Some(k)); }
        assert!(Kind::Beatbox.needs_hits() && !Kind::Chords.needs_hits());
    }

    #[test]
    fn toms_take_keys_low_to_high() {
        let mk = |hz: f64| kit::HitSound {
            label: Label::Tom, db: -10.0, decay_ms: 200.0, ring_ms: 200.0, low: 0.5, mid: 0.4, high: 0.1, low_all: 0.5, low_hz: hz, sweep: 1.0,
            attack: 0, frames: 100.0, env: vec![], centroid: 300.0, noise: 0.01, sub: 0.1, shape: vec![],
        };
        let s = vec![mk(200.0), mk(90.0), mk(140.0), mk(92.0)];
        let l = vec![Label::Tom; 4];
        assert_eq!(gm_keys(&s, &l), vec![48, 41, 45, 41]);
    }
}
