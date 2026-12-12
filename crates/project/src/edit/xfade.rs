//! Crossfades as they play and as the timeline draws them (#849). A crossfade sits on the clip after an edit `b`:
//! `xf` is how far (source frames) `b` starts early, before the edit, and its fade-in `fades[0]` how long it keeps
//! rising after it. The clip before `a` fades out from its own fade-out `fades[1]` (or `xf`, the longer) before the
//! edit and plays on after it as far as its file has audio, up to where `b`'s fade-in ends. Both curves share one
//! shape: `xs` ("eqp", "lin" or a bend -1..1), else equal power, or equal gain across a cut in one recording. The
//! engine reads the same (snapshot fill.rs "Crossfades").
use super::*;
use crate::Shape;
use std::collections::HashMap;

/// The short fade a new audio clip gets at each end, and an automatic crossfade's length where two clips meet end to
/// end: 4 ms at 48 kHz (#847, #848).
pub const MICRO_FRAMES: f64 = 192.0;

/// One crossfade in ticks: the edit, the span the clip before fades out over and the span the clip after fades in
/// over, and their shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Cross { pub edit: f64, pub out: (f64, f64), pub fin: (f64, f64), pub shape: Shape }

/// The crossfade's shape stored in `xs`: "eqp", "lin" or a bend written as a number.
pub fn shape_of_xs(xs: Option<&str>) -> Option<Shape> {
    match xs? {
        "eqp" => Some(Shape::Eqp),
        "lin" => Some(Shape::Lin),
        x => x.parse::<f64>().ok().filter(|b| b.is_finite() && (-1.0..=1.0).contains(b)).map(|b| if b == 0.0 { Shape::Lin } else { Shape::Bend(b) }),
    }
}
/// `xs` for a shape: a bend as its number's text.
pub fn xs_of(shape: &Shape) -> String { match shape { Shape::Eqp => "eqp".into(), Shape::Lin => "lin".into(), Shape::Bend(b) => format!("{b}") } }
/// The value `xs` is kept as in the document: a bend as a number.
pub(crate) fn xs_value(x: &str) -> loro::LoroValue { match x.parse::<f64>() { Ok(b) => lnum(b), Err(_) => x.into() } }

fn is_audio(c: &Clip) -> bool { c.blob.is_some() && c.notes.is_none() }
fn file_frames(song: &Song, c: &Clip) -> Option<f64> {
    let b = c.blob.as_ref()?;
    song.files.iter().find(|f| &f.hash == b).map(|f| f.frames).filter(|f| *f > 0.0)
}
/// The same recording on both sides with no jump in it: the engine plays it straight through (equal gain).
pub fn same_take(a: &Clip, b: &Clip) -> bool {
    a.blob == b.blob && a.ch == b.ch && !is_warped(a) && !is_warped(b) && (a.span.o + a.span.n - b.span.o).abs() <= 2.0
}

/// The crossfade between `a` (ending where `b` starts) and `b`, as the engine plays it; None when `b` has none or
/// neither side reaches over the edit.
pub fn cross_of(song: &Song, a: &Clip, b: &Clip) -> Option<Cross> {
    let xf = b.xf?;
    let t = b.span.s;
    let num = |c: &Clip, i: usize| match &c.fades { Some(Value::Array(v)) => v.get(i).and_then(Value::as_f64).unwrap_or(0.0).max(0.0), _ => 0.0 };
    let (la, lb) = (length_ticks(song, a), length_ticks(song, b));
    let early = xf.min(b.span.o).max(0.0);
    let pre = src_to_ticks(song, b, early, b.span.o - early).min(la);
    let post_b = if b.fades.is_some() { src_to_ticks(song, b, num(b, 0).min(b.span.n), b.span.o).min(lb) } else { 0.0 };
    if pre + post_b < 1.0 { return None; }
    let after = file_frames(song, a).map_or(f64::INFINITY, |f| (f - (a.span.o + a.span.n)).max(0.0));
    let post_a = if after.is_finite() { src_to_ticks(song, a, after, a.span.o + a.span.n) } else { f64::INFINITY }.min(post_b);
    let own = if a.fades.is_some() { let f = num(a, 1).min(a.span.n); src_to_ticks(song, a, f, a.span.o + a.span.n - f) } else { 0.0 };
    let shape = shape_of_xs(b.xs.as_deref()).unwrap_or(if same_take(a, b) { Shape::Lin } else { Shape::Eqp });
    Some(Cross { edit: t, out: (t - pre.max(own).min(la), t + post_a), fin: (t - pre, t + post_b), shape })
}

/// Every crossfade in the song: (clip before, clip after, the crossfade). The clips meet on a track's own lane, at
/// most 2 ticks apart.
pub fn crossfades(song: &Song) -> Vec<(String, String, Cross)> {
    let mut ends: HashMap<(&str, i64), &Clip> = HashMap::new();
    for c in song.clips.iter().filter(|c| c.lane.is_none() && is_audio(c)) { ends.insert((c.span.t.as_str(), c.end_tick.round() as i64), c); }
    let mut out = vec![];
    for b in song.clips.iter().filter(|c| c.lane.is_none() && is_audio(c) && c.xf.is_some()) {
        let at = b.span.s.round() as i64;
        let Some(a) = [0, -1, 1, -2, 2].iter().find_map(|d| ends.get(&(b.span.t.as_str(), at + d)).filter(|x| x.id != b.id)) else { continue };
        if let Some(x) = cross_of(song, a, b) { out.push((a.id.clone(), b.id.clone(), x)); }
    }
    out
}

impl Editor {
    /// The crossfade into clip `id` gets this shape (its shared handle dragged up or down); None: automatic again.
    pub fn set_xfade_shape(&mut self, id: &str, shape: Option<&Shape>) {
        let Some(m) = self.clip(id) else { return };
        match shape { Some(s) => m.insert("xs", xs_value(&xs_of(s))).unwrap(), None => m.delete("xs").unwrap() }
        self.commit();
    }
}
