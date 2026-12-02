//! The Fades… dialog (web ui/FadesSheet.tsx, main.tsx applyFades, fadePresets.ts; Pro Tools' Fades, Cmd+F): a fade in, a
//! fade out and crossfades for the selected clips or the selected time. Each fade is on or off with a length in ms and
//! a shape (Linear, Equal Power, Fast Start, Slow Start; a bend drawn on the clip shows as Curved). Crossfades have a
//! length, a place on the edit (Pro Tools' pre-splice, centered, post-splice) and a link (Automatic, Equal Power,
//! Equal Gain); across a range they reach its start and end. An end that is a crossfade keeps it. Presets are kept on
//! this computer (`fadePresets`, the web's `togeda.fades` shape). Nothing here draws.
use crate::clipprops::{fades_of, frames_of, Fades};
use crate::clipverbs::{audio_after, edits_here, Edit};
use project::edit::{length_ticks, src_to_ticks, ticks_to_src};
use project::{Shape, Song};
use project::types::Clip;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

/// The shapes the dialog offers (fadePresets.ts FADE_SHAPES): (id, label, shape).
pub const SHAPES: [(&str, &str, Shape); 4] = [
    ("lin", "Linear", Shape::Lin),
    ("eqp", "Equal Power", Shape::Eqp),
    ("fast", "Fast Start", Shape::Bend(0.5)),
    ("slow", "Slow Start", Shape::Bend(-0.5)),
];
/// A shape's id in SHAPES, or "curve" for a bend drawn by hand.
pub fn shape_id(s: &Shape) -> &'static str { SHAPES.iter().find(|x| &x.2 == s).map_or("curve", |x| x.0) }
/// The shape an id picks (an unknown id keeps `was`).
pub fn shape_of(id: &str, was: &Shape) -> Shape { SHAPES.iter().find(|x| x.0 == id).map_or_else(|| was.clone(), |x| x.2.clone()) }

/// Where a crossfade sits on the edit.
pub const PLACES: [(&str, &str); 3] = [("before", "Ending at the Edit"), ("center", "Centered on the Edit"), ("after", "Starting at the Edit")];
/// Equal power, equal gain, or Togeda's pick: equal gain across a cut in one recording, equal power elsewhere.
pub const LINKS: [(&str, &str); 3] = [("auto", "Automatic"), ("eqp", "Equal Power"), ("lin", "Equal Gain")];

/// One fade's setting: on or off, its length in ms and its shape.
#[derive(Clone, Debug, PartialEq)]
pub struct One { pub on: bool, pub ms: f64, pub shape: Shape }
/// The crossfades' setting: on, length in ms, place ("before", "center", "after") and link ("auto", "eqp", "lin").
#[derive(Clone, Debug, PartialEq)]
pub struct Xf { pub on: bool, pub ms: f64, pub place: String, pub link: String }
#[derive(Clone, Debug, PartialEq)]
pub struct Settings { pub fin: One, pub fout: One, pub xf: Xf }

const XFADE_MS: f64 = crate::clipverbs::XFADE_MS;

impl Default for Settings {
    fn default() -> Self {
        let one = One { on: true, ms: XFADE_MS, shape: Shape::Lin };
        Settings { fin: one.clone(), fout: one, xf: Xf { on: false, ms: XFADE_MS, place: "before".into(), link: "auto".into() } }
    }
}

/// What the dialog works on: the clips, the edits where they meet, and the range (start, end) when time is selected.
pub struct Targets<'a> { pub clips: Vec<&'a Clip>, pub edits: Vec<Edit>, pub range: Option<(f64, f64)> }

/// The range's clips, else the selected ones (audio on main lanes), and the edits between them.
pub fn targets<'a>(song: &'a Song, range: Option<(f64, f64, &[String])>, sel: &[String]) -> Targets<'a> {
    let audio = |c: &&Clip| c.lane.is_none() && c.blob.is_some() && c.notes.is_none();
    let clips: Vec<&Clip> = match range {
        Some((s, e, tracks)) => song.clips.iter().map(|c| &**c).filter(audio).filter(|c| tracks.contains(&c.span.t) && c.span.s < e && c.span.s + length_ticks(song, c) > s).collect(),
        None => song.clips.iter().map(|c| &**c).filter(audio).filter(|c| sel.contains(&c.id)).collect(),
    };
    Targets { clips, edits: edits_here(song, range, sel), range: range.map(|(s, e, _)| (s, e)) }
}

/// The dialog's start (main.tsx fadesApi.info): the last settings applied, else the first clip's fades (a fade only
/// as long as the default edge fade starts at 10 ms), fades on unless clips meet, crossfades on when they do.
pub fn start(song: &Song, t: &Targets, last: Option<&Settings>) -> Settings {
    if let Some(l) = last { return l.clone(); }
    let Some(c) = t.clips.first() else { return Settings::default() };
    let own = c.fades.is_some();
    let f = fades_of(c, frames_of(song, c));
    let meet = !t.edits.is_empty();
    let ms = |fr: f64| if own && fr > crate::clipprops::DEFAULT_FADE_FRAMES { crate::clipprops::to_ms(song, c, fr) } else { XFADE_MS };
    let shape = |s: &Shape| if own { s.clone() } else { Shape::Lin };
    Settings {
        fin: One { on: !meet, ms: ms(f.fin), shape: shape(&f.sin) },
        fout: One { on: !meet, ms: ms(f.fout), shape: shape(&f.sout) },
        xf: Xf { on: meet, ms: XFADE_MS, place: "before".into(), link: "auto".into() },
    }
}

/// One clip's new fades for `Editor::set_fades`: (clip, fades, xf, xs: None leaves it, Some(None) clears it).
pub type Write = (String, Value, Option<f64>, Option<Option<String>>);

/// Applies the settings (main.tsx applyFades): crossfades at the edits first, then the fades on the clips, an end that
/// is a crossfade keeping it; fades too long for a clip share what's left. Ok: the writes and the words for the status
/// line; Err: why nothing changed.
pub fn apply(song: &Song, t: &Targets, v: &Settings) -> Result<(Vec<Write>, String), String> {
    #[derive(Clone)]
    struct E { f: Fades, xf: Option<f64>, xs: Option<Option<String>> }
    let mut next: BTreeMap<String, E> = BTreeMap::new();
    let get = |next: &BTreeMap<String, E>, c: &Clip| next.get(&c.id).cloned().unwrap_or_else(|| E { f: fades_of(c, frames_of(song, c)), xf: c.xf, xs: None });
    // Clips whose end, or start, is a crossfade already.
    let all: Vec<String> = { let mut v: Vec<String> = song.clips.iter().map(|c| c.span.t.clone()).collect(); v.sort(); v.dedup(); v };
    let mut before: HashSet<String> = HashSet::new();
    let mut after: HashSet<String> = HashSet::new();
    for e in crate::clipverbs::edits(song, &all) { if e.b.xf.is_some() { before.insert(e.a.id.clone()); after.insert(e.b.id.clone()); } }
    let mut crossed = 0;
    if v.xf.on {
        for Edit { a, b, t: at } in &t.edits {
            let len = src_to_ticks(song, b, song.rate * v.xf.ms.max(0.0) / 1000.0, b.span.o);
            let back = src_to_ticks(song, b, b.span.o, 0.0);
            let fwd = match audio_after(song, a) { Some(af) => src_to_ticks(song, a, af.max(0.0), a.span.o + a.span.n), None => f64::INFINITY };
            let mut pre = match t.range { Some((s, _)) => at - s, None => match v.xf.place.as_str() { "before" => len, "center" => len / 2.0, _ => 0.0 } };
            let mut post = match t.range { Some((_, e)) => e - at, None => len - pre };
            pre = pre.min(back).min(length_ticks(song, a));
            post = post.min(fwd).min(length_ticks(song, b));
            if pre + post < 1.0 { continue; }
            let mut e = get(&next, b);
            e.f.fin = ticks_to_src(song, b, post, b.span.o).max(0.0);
            e.f.sin = Shape::Eqp;
            e.xf = Some(-ticks_to_src(song, b, -pre, b.span.o));
            e.xs = Some(if v.xf.link == "auto" { None } else { Some(v.xf.link.clone()) });
            next.insert(b.id.clone(), e);
            before.insert(a.id.clone());
            after.insert(b.id.clone());
            crossed += 1;
        }
    }
    let mut faded = 0;
    for c in &t.clips {
        let (set_in, set_out) = (v.fin.on && !after.contains(&c.id), v.fout.on && !before.contains(&c.id));
        if !set_in && !set_out { continue; }
        let mut e = get(&next, c);
        let n = c.span.n;
        let fr = |ms: f64| crate::clipprops::to_frames(song, c, ms.max(0.0));
        let mut fin = if set_in { fr(v.fin.ms) } else { e.f.fin };
        let mut fout = if set_out { fr(v.fout.ms) } else { e.f.fout };
        if fin + fout > n {
            let fixed = (if set_in { 0.0 } else { fin }) + (if set_out { 0.0 } else { fout });
            let room = (n - fixed).max(0.0);
            let want = (if set_in { fin } else { 0.0 }) + (if set_out { fout } else { 0.0 });
            if want > 0.0 {
                if set_in { fin = (fin / want * room).floor(); }
                if set_out { fout = (fout / want * room).floor(); }
            }
        }
        e.f.fin = fin;
        e.f.fout = fout;
        if set_in { e.f.sin = v.fin.shape.clone(); }
        if set_out { e.f.sout = v.fout.shape.clone(); }
        next.insert(c.id.clone(), e);
        faded += 1;
    }
    if next.is_empty() {
        return Err(if v.xf.on && !v.fin.on && !v.fout.on { "No clips meet here: a crossfade goes where one clip ends and the next starts.".into() }
            else { "Nothing to change: turn on Fade In, Fade Out or Crossfades.".into() });
    }
    let plural = |n: usize, w: &str| if n == 1 { format!("1 {w}") } else { format!("{n} {w}s") };
    let parts: Vec<String> = [(crossed, "crossfaded", "edit"), (faded, "faded", "clip")].iter().filter(|x| x.0 > 0).map(|(n, verb, w)| format!("{verb} {}", plural(*n, w))).collect();
    let mut said = parts.join(" and ");
    if let Some(f) = said.get_mut(0..1) { f.make_ascii_uppercase(); }
    let writes = next.into_iter().map(|(id, e)| { let f = json!([e.f.fin.round(), e.f.fout.round(), e.f.sin.value(), e.f.sout.value()]); (id, f, e.xf, e.xs) }).collect();
    Ok((writes, said))
}

/// The words under the rows: what Automatic means when clips meet, else that there's nothing to crossfade.
pub fn note(edits: usize) -> &'static str {
    if edits > 0 { "Automatic link: equal gain across a cut in one recording, where both sides are the same sound, and equal power between different audio. An end that is a crossfade keeps it." }
    else { "No clips meet in the selection, so there's nothing to crossfade. An end that is a crossfade keeps it." }
}

// ---------- presets ----------

/// A saved preset: its name and settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset { pub name: String, pub v: Settings }
const MAX_PRESETS: usize = 24;
const PREF: &str = "fadePresets";

fn one_json(o: &One) -> Value { json!({ "on": o.on, "ms": o.ms, "shape": o.shape.value() }) }
fn settings_json(s: &Settings) -> Value {
    json!({ "fin": one_json(&s.fin), "fout": one_json(&s.fout), "xf": { "on": s.xf.on, "ms": s.xf.ms, "place": s.xf.place, "link": s.xf.link } })
}
fn ms_ok(v: Option<&Value>) -> Option<f64> { v?.as_f64().filter(|m| m.is_finite() && (0.0..=60_000.0).contains(m)) }
fn read_one(v: &Value) -> Option<One> {
    let shape = match v.get("shape")? {
        Value::String(s) if s == "lin" => Shape::Lin,
        Value::String(s) if s == "eqp" => Shape::Eqp,
        Value::Number(n) => Shape::Bend(n.as_f64().filter(|b| (-1.0..=1.0).contains(b))?),
        _ => return None,
    };
    Some(One { on: v.get("on")?.as_bool()?, ms: ms_ok(v.get("ms"))?, shape })
}
fn read_settings(v: &Value) -> Option<Settings> {
    let x = v.get("xf")?;
    let place = x.get("place")?.as_str().filter(|p| PLACES.iter().any(|q| q.0 == *p))?;
    let link = x.get("link")?.as_str().filter(|l| LINKS.iter().any(|q| q.0 == *l))?;
    Some(Settings { fin: read_one(v.get("fin")?)?, fout: read_one(v.get("fout")?)?, xf: Xf { on: x.get("on")?.as_bool()?, ms: ms_ok(x.get("ms"))?, place: place.into(), link: link.into() } })
}
/// Presets from their JSON list (the web's shape); anything malformed is left out.
pub fn read_presets(v: &Value) -> Vec<Preset> {
    v.as_array().map(|a| a.iter().filter_map(|p| {
        let name = p.get("name")?.as_str().filter(|n| !n.is_empty() && n.chars().count() <= 40)?;
        Some(Preset { name: name.into(), v: read_settings(p.get("v")?)? })
    }).take(MAX_PRESETS).collect()).unwrap_or_default()
}
/// The web's list (`togeda.fades`, the account's `togedaFades`) as kept here: the valid ones, at most 24 (the settings
/// migration reads the old window's through this).
pub fn presets_from_web(v: &Value) -> Vec<Value> { presets_json(&read_presets(v)).as_array().cloned().unwrap_or_default() }
pub fn presets_in(list: &Value) -> Vec<Preset> { read_presets(list) }
pub fn presets_json(list: &[Preset]) -> Value { Value::Array(list.iter().map(|p| json!({ "name": p.name, "v": settings_json(&p.v) })).collect()) }
/// This computer's presets.
pub fn presets() -> Vec<Preset> { crate::prefs::get(PREF).map(|v| read_presets(&v)).unwrap_or_default() }
/// The list with a preset saved under `name` (one of that name is replaced; names up to 40 letters; at most 24 kept).
pub fn with_preset(list: &[Preset], name: &str, v: &Settings) -> Vec<Preset> {
    let name: String = name.trim().chars().take(40).collect();
    if name.is_empty() { return list.to_vec(); }
    let mut out: Vec<Preset> = list.iter().filter(|p| p.name != name).cloned().collect();
    out.push(Preset { name, v: v.clone() });
    let n = out.len();
    if n > MAX_PRESETS { out.drain(0..n - MAX_PRESETS); }
    out
}
pub fn save_presets(list: &[Preset]) { crate::prefs::set(PREF, presets_json(list)); }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;

    #[test]
    fn the_dialog_writes_lengths_and_shapes() {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Fades").unwrap().togeda;
        let mut d = EditDoc::open(&path, "t").unwrap();
        let song = d.song();
        let c = song.clips.iter().find(|c| c.blob.is_some() && c.notes.is_none() && c.lane.is_none()).unwrap();
        let sel = vec![c.id.clone()];
        let t = targets(&song, None, &sel);
        let mut s = start(&song, &t, None);
        s.fin = One { on: true, ms: 250.0, shape: Shape::Bend(0.5) };
        s.fout.on = false;
        s.xf.on = false;
        let (out, said) = apply(&song, &t, &s).unwrap();
        assert_eq!(said, "Faded 1 clip");
        assert_eq!(out.len(), 1);
        let f = &out[0].1;
        assert_eq!(f[2].as_f64(), Some(0.5), "Fast Start is a bend of 0.5");
        assert!((crate::clipprops::to_ms(&song, c, f[0].as_f64().unwrap()) - 250.0).abs() <= 1.0);
        d.ed.tx("Fades", |e| e.set_fades(&out));
        let after = d.song().clips.iter().find(|x| x.id == c.id).cloned().unwrap();
        let g = fades_of(&after, None);
        assert!(g.fin > 0.0 && g.sin == Shape::Bend(0.5));
        assert_eq!(shape_id(&g.sin), "fast");
        // Too long: the fades share the clip.
        let long = Settings { fin: One { on: true, ms: 1e9, shape: Shape::Lin }, fout: One { on: true, ms: 1e9, shape: Shape::Lin }, ..Settings::default() };
        let (w, _) = apply(&song, &t, &long).unwrap();
        assert!(w[0].1[0].as_f64().unwrap() + w[0].1[1].as_f64().unwrap() <= c.span.n);
        // Nothing on: says why.
        let none = Settings { fin: One { on: false, ..long.fin.clone() }, fout: One { on: false, ..long.fout.clone() }, ..Settings::default() };
        assert!(apply(&song, &t, &none).is_err());
    }

    #[test]
    fn crossfades_at_edits_keep_their_link_and_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Xf").unwrap().togeda;
        let mut d = EditDoc::open(&path, "t").unwrap();
        let song = d.song();
        let c = song.clips.iter().find(|c| c.blob.is_some() && c.notes.is_none() && c.lane.is_none()).unwrap().clone();
        let mid = c.span.s + length_ticks(&song, &c) / 2.0;
        d.ed.tx("Split", |e| { e.split(std::slice::from_ref(&c.id), mid); });
        let song = d.song();
        let ids: Vec<String> = song.clips.iter().filter(|x| x.span.t == c.span.t && x.lane.is_none()).map(|x| x.id.clone()).collect();
        let t = targets(&song, None, &ids);
        assert!(!t.edits.is_empty());
        let mut s = start(&song, &t, None);
        assert!(s.xf.on && !s.fin.on, "clips that meet start with crossfades");
        s.xf.link = "lin".into();
        s.xf.place = "center".into();
        let (w, said) = apply(&song, &t, &s).unwrap();
        assert!(said.starts_with("Crossfaded ") && said.contains(" edit"), "{said}");
        let b = w.iter().find(|x| x.2.is_some_and(|v| v > 0.0)).expect("the clip after the edit crossfades before it");
        assert_eq!(b.3, Some(Some("lin".into())));
        assert!(b.2.unwrap() > 0.0 && b.1[0].as_f64().unwrap() > 0.0, "centered: some before and some after the edit: {w:?}");
    }

    #[test]
    fn presets_round_trip_in_the_webs_shape() {
        let s = Settings { fin: One { on: true, ms: 30.0, shape: Shape::Bend(-0.5) }, ..Settings::default() };
        let list = with_preset(&[], " Slow in ", &s);
        let list = with_preset(&list, "Slow in", &Settings::default());
        assert_eq!(list.len(), 1, "same name replaces");
        let back = read_presets(&presets_json(&with_preset(&list, "Other", &s)));
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].v, s);
        let web = json!([{ "name": "Web", "v": { "fin": { "on": true, "ms": 10, "shape": "eqp" }, "fout": { "on": false, "ms": 5, "shape": 0.5 },
            "xf": { "on": true, "ms": 10, "place": "after", "link": "auto" } } }, { "name": "", "v": {} }]);
        let r = read_presets(&web);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].v.fout.shape, Shape::Bend(0.5));
    }
}
