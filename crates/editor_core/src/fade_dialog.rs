//! The Fades… dialog (web ui/FadesSheet.tsx; Pro Tools' Fades, Cmd+F): a fade in and a fade out for the selected clips, each on
//! or off with a length in ms and a shape (Linear, Equal Power). An off fade is taken away. Crossfades have their own
//! command (F), which keeps the clips' places and shapes.
use crate::clipprops::{fades_of, frames_of, to_frames, Fades};
use project::{Shape, Song};
use project::types::Clip;
use serde_json::Value;

/// One fade's setting: on or off, its length in ms and its shape ("lin" or "eqp").
#[derive(Clone, Debug, PartialEq)]
pub struct One { pub on: bool, pub ms: f64, pub eqp: bool }
#[derive(Clone, Debug, PartialEq)]
pub struct Settings { pub fin: One, pub fout: One }

impl Default for Settings {
    fn default() -> Self { Settings { fin: One { on: true, ms: 10.0, eqp: false }, fout: One { on: true, ms: 10.0, eqp: false } } }
}

/// The dialog's start for these clips: the first one's fades as they are (an off fade starts at 10 ms, its shape kept).
pub fn start(song: &Song, clips: &[&Clip]) -> Settings {
    let Some(c) = clips.first() else { return Settings::default() };
    let f = fades_of(c, frames_of(song, c));
    let one = |frames: f64, s: &Shape| One { on: frames > 0.0, ms: if frames > 0.0 { crate::clipprops::to_ms(song, c, frames) } else { 10.0 }, eqp: *s == Shape::Eqp };
    Settings { fin: one(f.fin, &f.sin), fout: one(f.fout, &f.sout) }
}

/// The fades value for each audio clip, with the dialog's settings applied (a fade never longer than the room the
/// other leaves); (id, fades) for `Editor::set_fades` after `with_xf`.
pub fn apply(song: &Song, clips: &[&Clip], s: &Settings) -> Vec<(String, Value)> {
    let shape = |eqp: bool| if eqp { Shape::Eqp } else { Shape::Lin };
    clips.iter().filter(|c| c.blob.is_some() && c.notes.is_none()).map(|c| {
        let was = fades_of(c, frames_of(song, c));
        let fin = if s.fin.on { to_frames(song, c, s.fin.ms.max(0.0)).min(c.span.n) } else { 0.0 };
        let fout = if s.fout.on { to_frames(song, c, s.fout.ms.max(0.0)).min((c.span.n - fin).max(0.0)) } else { 0.0 };
        let _ = was;
        (c.id.clone(), Fades { fin, fout, sin: shape(s.fin.eqp), sout: shape(s.fout.eqp) }.value())
    }).collect()
}

// ---------- Presets (web fadePresets.ts) ----------

/// The most presets kept (web MAX_PRESETS).
pub const MAX_PRESETS: usize = 24;
/// Where they are kept: editor-prefs.json, in the web's shape (`{name, v: {fin, fout, xf}}`), so presets saved in the
/// old window keep their crossfade and curve settings even where this dialog shows only on, length and Equal Power.
const PREF: &str = "fadePresets";

fn shape_ok(v: &Value) -> bool { v.as_str().is_some_and(|s| s == "lin" || s == "eqp") || v.as_f64().is_some_and(|x| (-1.0..=1.0).contains(&x)) }
fn ms_ok(v: &Value) -> bool { v.as_f64().is_some_and(|x| x.is_finite() && (0.0..=60_000.0).contains(&x)) }
fn one_ok(v: &Value) -> bool { v["on"].is_boolean() && ms_ok(&v["ms"]) && shape_ok(&v["shape"]) }
fn valid(p: &Value) -> bool {
    let name_ok = p["name"].as_str().is_some_and(|n| !n.is_empty() && n.chars().count() <= 40);
    let v = &p["v"];
    let xf = &v["xf"];
    name_ok && one_ok(&v["fin"]) && one_ok(&v["fout"]) && xf["on"].is_boolean() && ms_ok(&xf["ms"])
        && xf["place"].as_str().is_some_and(|s| ["before", "center", "after"].contains(&s)) && xf["link"].as_str().is_some_and(|s| ["auto", "eqp", "lin"].contains(&s))
}
/// The web's list (`togeda.fades`, the account's `togedaFades`) as kept here: the valid ones, at most 24.
pub fn presets_from_web(v: &Value) -> Vec<Value> { v.as_array().map(|a| a.iter().filter(|p| valid(p)).take(MAX_PRESETS).cloned().collect()).unwrap_or_default() }

/// A saved preset: its name and what it sets.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset { pub name: String, pub v: Value }
impl Preset {
    /// The dialog's settings from it (a curve shape other than Equal Power reads as Linear here).
    pub fn settings(&self) -> Settings {
        let one = |o: &Value| One { on: o["on"].as_bool().unwrap_or(true), ms: o["ms"].as_f64().unwrap_or(10.0), eqp: o["shape"].as_str() == Some("eqp") };
        Settings { fin: one(&self.v["fin"]), fout: one(&self.v["fout"]) }
    }
}
pub fn presets_in(list: &Value) -> Vec<Preset> {
    presets_from_web(list).into_iter().map(|p| Preset { name: p["name"].as_str().unwrap_or_default().to_string(), v: p["v"].clone() }).collect()
}
/// The list with `s` saved as `name` (one of that name is replaced, in its place; a new one goes last).
pub fn with_saved(list: &Value, name: &str, s: &Settings) -> Value {
    let one = |o: &One| serde_json::json!({ "on": o.on, "ms": o.ms, "shape": if o.eqp { "eqp" } else { "lin" } });
    let name: String = name.trim().chars().take(40).collect();
    let mut all = presets_from_web(list);
    let xf = all.iter().find(|p| p["name"] == name.as_str()).map(|p| p["v"]["xf"].clone())
        .unwrap_or_else(|| serde_json::json!({ "on": false, "ms": 10, "place": "center", "link": "auto" }));
    let p = serde_json::json!({ "name": name, "v": { "fin": one(&s.fin), "fout": one(&s.fout), "xf": xf } });
    if name.is_empty() { return Value::Array(all); }
    match all.iter().position(|x| x["name"] == p["name"]) { Some(i) => all[i] = p, None => { if all.len() < MAX_PRESETS { all.push(p) } } }
    Value::Array(all)
}
pub fn without(list: &Value, name: &str) -> Value { Value::Array(presets_from_web(list).into_iter().filter(|p| p["name"] != name).collect()) }
/// This person's presets.
pub fn presets() -> Vec<Preset> { presets_in(&crate::prefs::get(PREF).unwrap_or(Value::Null)) }
pub fn save_preset(name: &str, s: &Settings) { crate::prefs::set(PREF, with_saved(&crate::prefs::get(PREF).unwrap_or(Value::Null), name, s)); }
pub fn delete_preset(name: &str) { crate::prefs::set(PREF, without(&crate::prefs::get(PREF).unwrap_or(Value::Null), name)); }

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
        let c = song.clips.iter().find(|c| c.blob.is_some() && c.notes.is_none()).unwrap();
        let mut s = start(&song, &[c]);
        s.fin = One { on: true, ms: 250.0, eqp: true };
        s.fout.on = false;
        let out = apply(&song, &[c], &s);
        assert_eq!(out.len(), 1);
        let f = &out[0].1;
        assert_eq!((f[1].as_f64(), f[2].as_str(), f[3].as_str()), (Some(0.0), Some("eqp"), Some("lin")));
        assert!((crate::clipprops::to_ms(&song, c, f[0].as_f64().unwrap()) - 250.0).abs() <= 1.0);
        let edits: Vec<_> = out.into_iter().map(|(id, v)| (id, v, None, None)).collect();
        d.ed.tx("Fades", |e| e.set_fades(&edits));
        let after = d.song().clips.iter().find(|x| x.id == c.id).cloned().unwrap();
        let g = fades_of(&after, None);
        assert!(g.fin > 0.0 && g.fout == 0.0 && g.sin == Shape::Eqp);
        // A fade can't be longer than the clip.
        let long = apply(&song, &[c], &Settings { fin: One { on: true, ms: 1e9, eqp: false }, fout: One { on: true, ms: 1e9, eqp: false } });
        assert_eq!(long[0].1[0].as_f64().unwrap() + long[0].1[1].as_f64().unwrap(), c.span.n);
    }

    #[test]
    fn presets_keep_the_webs_shape() {
        let web = serde_json::json!([
            { "name": "Soft", "v": { "fin": { "on": true, "ms": 30, "shape": "eqp" }, "fout": { "on": false, "ms": 200, "shape": 0.5 }, "xf": { "on": true, "ms": 12, "place": "before", "link": "eqp" } } },
            { "name": "", "v": {} },
        ]);
        let list = Value::Array(presets_from_web(&web));
        let p = presets_in(&list);
        assert_eq!(p.len(), 1, "a broken one is left out");
        assert_eq!(p[0].settings(), Settings { fin: One { on: true, ms: 30.0, eqp: true }, fout: One { on: false, ms: 200.0, eqp: false } });
        // Saving over it keeps its crossfade; a new one goes last.
        let s = Settings { fin: One { on: true, ms: 5.0, eqp: false }, fout: One { on: true, ms: 7.0, eqp: true } };
        let list = with_saved(&list, "Soft", &s);
        assert_eq!(list[0]["v"]["xf"]["place"], "before");
        assert_eq!(presets_in(&list)[0].settings(), s);
        let list = with_saved(&list, "Hard", &s);
        assert_eq!(presets_in(&list).iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Soft", "Hard"]);
        assert_eq!(presets_in(&without(&list, "Soft")).len(), 1);
    }
}
