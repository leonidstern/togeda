//! A clip's fades, gain and trims as Clip View and the timeline's fade handles edit them (web ui/Bottom.tsx
//! `ClipProps`, ui/ClipEditor.tsx `fadesOf`, model.ts `fadeGain`). Fades are kept in source frames as
//! [in, out, shape in, shape out]; a shape is "lin", "eqp" or a bend (a number). Shown in ms at 48 kHz, played at a
//! warped clip's speed.
use project::edit::{is_warped, length_ticks, map_of, src_to_ticks, ticks_to_src};
use project::types::{Clip, Span};
use project::{Song, PPQ};
use serde_json::{json, Value};

/// A cut's short fades where the audio goes on past the clip (4 ms at 48 kHz, PUX-69).
pub const DEFAULT_FADE_FRAMES: f64 = 192.0;
pub const GAIN_MIN: f64 = -70.0;
pub const GAIN_MAX: f64 = 24.0;

pub use project::Shape;

#[derive(Clone, Debug, PartialEq)]
pub struct Fades { pub fin: f64, pub fout: f64, pub sin: Shape, pub sout: Shape }

impl Fades {
    pub fn value(&self) -> Value { json!([self.fin.round(), self.fout.round(), self.sin.value(), self.sout.value()]) }
    /// The shape Clip View shows: one name for both, or "Curved" when they differ or are bent.
    pub fn shape_name(&self) -> &'static str {
        match (&self.sin, &self.sout) {
            (Shape::Lin, Shape::Lin) => "Linear",
            (Shape::Eqp, Shape::Eqp) => "Equal Power",
            _ => "Curved",
        }
    }
}

/// The clip's fades; a clip without its own has short ones where the audio goes on past an edge (`fadesOf`).
pub fn fades_of(c: &Clip, frames: Option<f64>) -> Fades {
    if let Some(Value::Array(a)) = &c.fades {
        let n = |i: usize| a.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
        return Fades { fin: n(0), fout: n(1), sin: Shape::of(a.get(2)), sout: Shape::of(a.get(3)) };
    }
    Fades {
        fin: if c.span.o > 0.0 { DEFAULT_FADE_FRAMES } else { 0.0 },
        fout: if frames.is_some_and(|f| c.span.o + c.span.n < f) { DEFAULT_FADE_FRAMES } else { 0.0 },
        sin: Shape::Lin,
        sout: Shape::Lin,
    }
}

/// How much faster than its own a warped clip plays (1 when not warped).
pub fn speed(song: &Song, c: &Clip) -> f64 {
    if is_warped(c) { map_of(song).bpm_at(c.span.s) / c.wb.unwrap_or(1.0) } else { 1.0 }
}
/// Source frames as heard ms, and back.
pub fn to_ms(song: &Song, c: &Clip, frames: f64) -> f64 { (frames / speed(song, c) / 48_000.0 * 1000.0).round() }
pub fn to_frames(song: &Song, c: &Clip, ms: f64) -> f64 { (ms / 1000.0 * 48_000.0 * speed(song, c)).round() }

/// A fade set to `ms` (the other one kept), never longer than the clip leaves room for.
pub fn with_fade(song: &Song, c: &Clip, f: &Fades, fade_in: bool, ms: f64) -> Fades {
    let room = |other: f64| (c.span.n - other).max(0.0);
    let frames = to_frames(song, c, ms.max(0.0));
    let mut out = f.clone();
    if fade_in { out.fin = frames.min(room(f.fout)); } else { out.fout = frames.min(room(f.fin)); }
    out
}

/// A fade's length in ticks (the handle's place on the timeline): source frames at the clip's speed.
pub fn fade_ticks(song: &Song, c: &Clip, frames: f64, fade_in: bool) -> f64 {
    let from = if fade_in { c.span.o } else { c.span.o + c.span.n - frames };
    src_to_ticks(song, c, frames, from)
}
/// A fade handle dragged to `ticks` from its edge: its length in source frames, clamped to the clip.
pub fn fade_from_ticks(song: &Song, c: &Clip, f: &Fades, fade_in: bool, ticks: f64) -> f64 {
    let max = (c.span.n - if fade_in { f.fout } else { f.fin }).max(0.0);
    let from = if fade_in { c.span.o } else { c.span.o + c.span.n };
    let frames = if fade_in { ticks_to_src(song, c, ticks.max(0.0), from) } else { -ticks_to_src(song, c, -ticks.max(0.0), from) };
    frames.clamp(0.0, max).round()
}

/// Start typed or Set: trims the clip's start, the audio staying where it is (Live's Clip View; never past the audio
/// or the clip's end less a 32nd).
pub fn trim_start(song: &Song, c: &Clip, to: f64) -> Option<Span> {
    let o = &c.span;
    let end = o.s + src_to_ticks(song, c, o.n, o.o);
    let earliest = o.s - src_to_ticks(song, c, o.o, 0.0);
    let s = (to.max(earliest).max(0.0)).min(end - PPQ / 8.0).round();
    if s == o.s { return None; }
    let cut = ticks_to_src(song, c, s - o.s, o.o);
    Some(Span { t: o.t.clone(), s, o: o.o + cut, n: o.n - cut })
}
/// End or Length typed: the clip's length in ticks, never shorter than a 32nd or past the audio's end.
pub fn trim_to(song: &Song, c: &Clip, ticks: f64, frames: Option<f64>) -> Option<Span> {
    let mut n = ticks_to_src(song, c, PPQ / 8.0, c.span.o).max(ticks_to_src(song, c, ticks, c.span.o));
    if let (Some(f), None) = (frames, c.ml.filter(|_| !c.midi)) { n = n.min(f - c.span.o); }
    let n = n.round();
    (n != c.span.n && n > 0.0).then(|| Span { n, ..c.span.clone() })
}
pub fn end_tick(song: &Song, c: &Clip) -> f64 { c.span.s + length_ticks(song, c) }
/// Gain moved by `step` dB, to a tenth, inside the clip gain's range; None at the edge.
pub fn gain_step(db: f64, step: f64) -> Option<f64> {
    let v = ((db + step) * 10.0).round() / 10.0;
    (GAIN_MIN..=GAIN_MAX).contains(&v).then_some(v)
}

/// A typed number: "−3,5" and "-3.5" alike; None for anything else.
pub fn parse_num(s: &str) -> Option<f64> {
    s.trim().trim_end_matches(|c: char| c.is_alphabetic() || c == ' ').replace('−', "-").replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}
/// Gain as the field shows it: "0.0", "−6.0".
pub fn gain_text(db: f64) -> String { if db < 0.0 { format!("−{:.1}", -db) } else { format!("{db:.1}") } }
/// A tempo as fields show it: whole unless typed otherwise ("120", "87.5").
pub fn bpm_text(b: f64) -> String { if (b - b.round()).abs() < 0.005 { format!("{}", b.round()) } else { format!("{:.2}", b).trim_end_matches('0').to_string() } }

/// What Clip View's fields show for a clip, in order: start, end, length, gain, fade in, fade out, Seg. BPM.
#[derive(Clone, Debug, PartialEq)]
pub struct Texts { pub start: String, pub end: String, pub length: String, pub gain: String, pub fin: String, pub fout: String, pub bpm: String }

pub fn texts(song: &Song, c: &Clip, frames: Option<f64>) -> Texts {
    let map = map_of(song);
    let end = end_tick(song, c);
    let f = fades_of(c, frames);
    Texts {
        start: crate::timefmt::pos(map, c.span.s),
        end: crate::timefmt::pos(map, end),
        length: crate::timefmt::length(map, c.span.s, end - c.span.s),
        gain: gain_text(c.gain_db),
        fin: format!("{}", to_ms(song, c, f.fin)),
        fout: format!("{}", to_ms(song, c, f.fout)),
        bpm: bpm_text(c.wb.unwrap_or_else(|| map.bpm_at(c.span.s))),
    }
}
/// The source's length in frames, when the project knows the file.
pub fn frames_of(song: &Song, c: &Clip) -> Option<f64> {
    let b = c.blob.as_ref()?;
    song.files.iter().find(|f| &f.hash == b).map(|f| f.frames).filter(|f| *f > 0.0)
}

/// D and G (Pro Tools' Fade In to / Fade Out from the insert line, web `fadeTo`): each audio clip `at` falls inside
/// fades in from its start to there, or out from there to its end. `clips` are the ones asked (the selection, or the
/// range's or insert line's tracks' clips). Gives (clip id, fades value) for `Editor::set_fades`.
pub fn fade_to(song: &Song, clips: &[&Clip], at: f64, fade_in: bool) -> Vec<(String, Value)> {
    let mut out = vec![];
    for c in clips {
        if c.blob.is_none() || c.notes.is_some() || at <= c.span.s || at >= end_tick(song, c) { continue; }
        let mut f = fades_of(c, frames_of(song, c));
        let into = ticks_to_src(song, c, at - c.span.s, c.span.o);
        if fade_in { f.fin = into.min(c.span.n - f.fout).max(0.0) } else { f.fout = (c.span.n - into).min(c.span.n - f.fin).max(0.0) }
        out.push((c.id.clone(), f.value()));
    }
    out
}
/// Delete Fades: no fade in or out (shapes kept).
pub fn no_fades(c: &Clip) -> Value {
    let f = fades_of(c, None);
    Fades { fin: 0.0, fout: 0.0, ..f }.value()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;

    fn song() -> (tempfile::TempDir, std::rc::Rc<Song>) {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Clip Props").unwrap().togeda;
        let s = EditDoc::open(&path, "t").unwrap().song();
        (dir, s)
    }

    #[test]
    fn fades_default_where_the_audio_goes_on() {
        let (_d, s) = song();
        let mut c = (**s.clips.iter().find(|c| c.notes.is_none()).unwrap()).clone();
        c.fades = None;
        c.span.o = 0.0;
        assert_eq!(fades_of(&c, Some(c.span.n)).fin, 0.0);
        assert_eq!(fades_of(&c, Some(c.span.n * 2.0)).fout, DEFAULT_FADE_FRAMES);
        c.fades = Some(json!([480, 960, "eqp", "eqp"]));
        let f = fades_of(&c, None);
        assert_eq!((f.fin, f.fout, f.shape_name()), (480.0, 960.0, "Equal Power"));
        assert_eq!(f.value(), json!([480.0, 960.0, "eqp", "eqp"]));
    }

    #[test]
    fn a_fade_never_overlaps_the_other() {
        let (_d, s) = song();
        let c = (**s.clips.iter().find(|c| c.notes.is_none()).unwrap()).clone();
        let f = Fades { fin: 0.0, fout: c.span.n - 100.0, sin: Shape::Lin, sout: Shape::Lin };
        assert_eq!(with_fade(&s, &c, &f, true, 1_000_000.0).fin, 100.0);
        assert_eq!(to_ms(&s, &c, to_frames(&s, &c, 250.0)), 250.0);
    }

    #[test]
    fn trims_keep_the_audio_in_place() {
        let (_d, s) = song();
        let c = (**s.clips.iter().find(|c| c.notes.is_none()).unwrap()).clone();
        let later = trim_start(&s, &c, c.span.s + PPQ).unwrap();
        assert_eq!(later.s, c.span.s + PPQ);
        assert!(later.o > c.span.o && (later.o + later.n - (c.span.o + c.span.n)).abs() < 1.0);
        let short = trim_to(&s, &c, PPQ * 2.0, None).unwrap();
        assert!((src_to_ticks(&s, &c, short.n, short.o) - PPQ * 2.0).abs() < 1.0);
        assert_eq!(gain_step(23.5, 1.0), None);
        assert_eq!(gain_step(-0.2, -1.0), Some(-1.2));
    }

    #[test]
    fn fields_read_and_type_back() {
        let (_d, s) = song();
        let c = s.clips.iter().find(|c| c.notes.is_none()).unwrap();
        let t = texts(&s, c, None);
        assert_eq!(crate::timefmt::parse_pos(map_of(&s), &t.start), Some(c.span.s));
        assert_eq!(parse_num("−6,5 dB"), Some(-6.5));
        assert_eq!(parse_num("abc"), None);
        assert_eq!((gain_text(-6.0), bpm_text(120.0), bpm_text(87.5)), ("−6.0".into(), "120".into(), "87.5".into()));
    }

    #[test]
    fn fade_to_the_insert_line() {
        let (_d, s) = song();
        let c = s.clips.iter().find(|c| c.notes.is_none() && c.blob.is_some()).unwrap();
        let mid = c.span.s + PPQ;
        let got = fade_to(&s, &[c], mid, true);
        assert_eq!(got.len(), 1);
        let fin = got[0].1[0].as_f64().unwrap();
        assert!((src_to_ticks(&s, c, fin, c.span.o) - PPQ).abs() < 1.0, "fades in over one beat");
        assert!(fade_to(&s, &[c], c.span.s, true).is_empty(), "at the clip's start: nothing to fade");
        let out = fade_to(&s, &[c], mid, false);
        assert!((out[0].1[1].as_f64().unwrap() - (c.span.n - fin)).abs() < 1.0);
        assert_eq!(no_fades(c)[0], json!(0.0));
    }
}
