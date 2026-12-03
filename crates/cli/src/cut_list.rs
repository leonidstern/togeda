//! A cut list as the picture (web/src/arrange/cutList.ts and codeInfo.ts): read, checked, kept as text, placed, and
//! asked what shows at a time. Shots and layers stay as ordered JSON objects (`J`), in the order `parseCut` builds
//! them, so the text kept in the project and `video … diff` come out as the Node CLI's.
use crate::json::{arr, n, num, obj, quote, s, J, JsKeys};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub const MAX_SHOTS: usize = 5000;
pub const MAX_LAYERS: usize = 2000;
pub const CODE_MAX: usize = 2_000_000;
pub const KEY_PROPS: [&str; 6] = ["x", "y", "scale", "rotation", "opacity", "trim"];
pub const EFFECTS: [&str; 5] = ["blur", "glow", "grade", "vignette", "lut"];
pub const BLENDS: [&str; 5] = ["normal", "multiply", "screen", "overlay", "add"];

type R<T> = Result<T, String>;

#[derive(Clone, Debug)]
pub struct Envelope { pub rate: f64, pub v: Vec<f64> }
#[derive(Clone, Debug)]
pub struct CutList { pub w: f64, pub h: f64, pub fps: f64, pub shots: Vec<J>, pub layers: Vec<J>, pub env: Option<Vec<(String, Envelope)>> }

// ---------- J helpers ----------

pub fn jnum(j: &J, k: &str) -> Option<f64> { match j.get(k) { Some(J::Num(x)) => Some(*x), _ => None } }
pub fn jstr<'a>(j: &'a J, k: &str) -> Option<&'a str> { match j.get(k) { Some(J::Str(x)) => Some(x.as_str()), _ => None } }
pub fn jarr<'a>(j: &'a J, k: &str) -> Option<&'a Vec<J>> { match j.get(k) { Some(J::Arr(x)) => Some(x), _ => None } }
fn pair_of(j: &J, k: &str) -> Option<(f64, f64)> { let a = jarr(j, k)?; match (a.first(), a.get(1)) { (Some(J::Num(x)), Some(J::Num(y))) => Some((*x, *y)), _ => None } }
/// `JSON.stringify` of a value that may be missing.
pub fn jset(o: &mut J, k: &str, v: J) { if let J::Obj(a) = o { if let Some(x) = a.iter_mut().find(|x| x.0 == k) { x.1 = v; } else { a.push((k.to_string(), v)); } } }

// ---------- reading ----------

fn need(ok: bool, why: impl Into<String>) -> R<()> { if ok { Ok(()) } else { Err(why.into()) } }
fn fin(v: &Value) -> Option<f64> { match v { Value::Number(x) => x.as_f64().filter(|x| x.is_finite()), _ => None } }
pub fn r6(x: f64) -> f64 { ((x * 1e6) + 0.5).floor() / 1e6 }
pub fn r3(x: f64) -> f64 { ((x * 1000.0) + 0.5).floor() / 1000.0 }
fn clamp(x: f64, a: f64, b: f64) -> f64 { x.max(a).min(b) }
pub fn plain_src(t: &str) -> bool { !t.is_empty() && t.encode_utf16().count() <= 255 && !t.contains('/') && !t.contains('\\') && !t.starts_with('.') && t != ".." }
fn is_color(t: &str) -> bool {
    let Some(h) = t.strip_prefix('#') else { return false };
    matches!(h.len(), 3 | 4 | 6 | 8) && h.bytes().all(|c| c.is_ascii_hexdigit())
}
fn is_image(t: &str) -> bool { let l = t.to_lowercase(); l.ends_with(".png") || l.ends_with(".jpg") || l.ends_with(".jpeg") }
fn u16_take(t: &str, k: usize) -> String { let u: Vec<u16> = t.encode_utf16().take(k).collect(); String::from_utf16_lossy(&u) }
fn js_trim_empty(t: &str) -> bool { t.trim().is_empty() }

fn nn(o: &Map<String, Value>, k: &str, lo: f64, hi: f64, why: &str) -> R<Option<f64>> {
    match o.get(k) {
        None => Ok(None),
        Some(v) => { let ok = fin(v).filter(|x| *x >= lo && *x <= hi); need(ok.is_some(), format!("{k} {why}"))?; Ok(ok) }
    }
}
fn color(o: &Map<String, Value>, k: &str) -> R<Option<String>> {
    match o.get(k) {
        None => Ok(None),
        Some(v) => { need(v.as_str().is_some_and(is_color), format!("{k} is #rgb, #rgba, #rrggbb or #rrggbbaa"))?; Ok(v.as_str().map(str::to_string)) }
    }
}
fn one_of(o: &Map<String, Value>, k: &str, list: &[&str]) -> R<Option<String>> {
    match o.get(k) {
        None => Ok(None),
        Some(v) => { need(v.as_str().is_some_and(|t| list.contains(&t)), format!("{k} is {}", list.join(", ")))?; Ok(v.as_str().map(str::to_string)) }
    }
}
fn pair(o: &Map<String, Value>, k: &str, lo: f64, hi: f64) -> R<Option<(f64, f64)>> {
    match o.get(k) {
        None => Ok(None),
        Some(v) => {
            let ok = v.as_array().filter(|a| a.len() == 2).and_then(|a| Some((fin(&a[0]).filter(|x| *x >= lo && *x <= hi)?, fin(&a[1]).filter(|x| *x >= lo && *x <= hi)?)));
            need(ok.is_some(), format!("{k} is [a, b], each {} to {}", num(lo), num(hi)))?;
            Ok(ok)
        }
    }
}
fn objv<'a>(v: &'a Value, what: &str) -> R<&'a Map<String, Value>> { match v { Value::Object(m) => Ok(m), _ => Err(format!("{what} is an object")) } }
fn jp(p: Option<(f64, f64)>) -> Option<J> { p.map(|(a, b)| arr(vec![n(a), n(b)])) }
fn jo(x: Option<f64>) -> Option<J> { x.map(n) }
fn js_o(x: Option<String>) -> Option<J> { x.map(J::Str) }
/// `clean`: the keys that have a value, in the order given.
fn clean(items: Vec<(&str, Option<J>)>) -> J { J::Obj(items.into_iter().filter_map(|(k, v)| v.map(|v| (k.to_string(), v))).collect()) }

fn ease(v: Option<&Value>) -> R<Option<J>> {
    let Some(v) = v else { return Ok(None) };
    if let Value::Array(a) = v {
        let ok = a.len() == 4 && a.iter().all(|x| fin(x).is_some()) && fin(&a[0]).unwrap() >= 0.0 && fin(&a[0]).unwrap() <= 1.0 && fin(&a[2]).unwrap() >= 0.0 && fin(&a[2]).unwrap() <= 1.0;
        need(ok, "ease as a bezier is [x1, y1, x2, y2], x in 0 to 1")?;
        return Ok(Some(arr(a.iter().map(|x| n(fin(x).unwrap())).collect())));
    }
    need(v.as_str().is_some_and(|t| ["ease", "linear", "in", "out", "hold"].contains(&t)), "ease is ease, linear, in, out, hold or [x1, y1, x2, y2]")?;
    Ok(if v.as_str() == Some("ease") { None } else { Some(s(v.as_str().unwrap())) })
}
fn effect(v: &Value) -> R<J> {
    let o = objv(v, "an effect")?;
    let kind = one_of(o, "kind", &EFFECTS)?;
    need(kind.is_some(), format!("an effect's kind is {}", EFFECTS.join(", ")))?;
    let kind = kind.unwrap();
    if kind == "lut" { need(o.get("file").and_then(Value::as_str).is_some_and(|f| plain_src(f) && f.to_lowercase().ends_with(".cube")), "a lut's file is a .cube in the project's Picture folder")?; }
    Ok(clean(vec![("kind", Some(s(&kind))), ("radius", jo(nn(o, "radius", 0.0, 0.5, "is 0 to 0.5 of the frame's height")?)), ("amount", jo(nn(o, "amount", 0.0, 4.0, "is 0 to 4")?)),
        ("exposure", jo(nn(o, "exposure", -4.0, 4.0, "is -4 to 4 stops")?)), ("contrast", jo(nn(o, "contrast", 0.0, 4.0, "is 0 to 4 (1: as it was)")?)),
        ("saturation", jo(nn(o, "saturation", 0.0, 4.0, "is 0 to 4 (1: as it was)")?)), ("temperature", jo(nn(o, "temperature", -1.0, 1.0, "is -1 (cool) to 1 (warm)")?)),
        ("file", if kind == "lut" { o.get("file").and_then(Value::as_str).map(s) } else { None })]))
}
fn base(x: &Map<String, Value>) -> R<Vec<(&'static str, Option<J>)>> {
    let (from, to) = (x.get("from").and_then(fin), x.get("to").and_then(fin));
    need(from.is_some_and(|f| to.is_some_and(|t| f >= 0.0 && t > f)), "from and to are seconds of the picture, to after from")?;
    let (from, to) = (from.unwrap(), to.unwrap());
    let keys = match x.get("keys") {
        None => None,
        Some(k) => {
            need(k.as_array().is_some_and(|a| a.len() <= 500), "keys is a list of at most 500")?;
            let mut list: Vec<(f64, J)> = vec![];
            for kv in k.as_array().unwrap() {
                let o = objv(kv, "a key")?;
                let t = o.get("t").and_then(fin).filter(|t| *t >= 0.0);
                need(t.is_some(), "each key has t, seconds from the layer's start")?;
                let mut items = vec![("t".to_string(), n(t.unwrap()))];
                for f in KEY_PROPS { if let Some(v) = o.get(f) { need(fin(v).is_some(), format!("a key's {f} is a number"))?; items.push((f.to_string(), n(fin(v).unwrap()))); } }
                if let Some(e) = ease(o.get("ease"))? { items.push(("ease".to_string(), e)); }
                list.push((t.unwrap(), J::Obj(items)));
            }
            list.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            Some(list.into_iter().map(|e| e.1).collect::<Vec<_>>())
        }
    };
    let fx = match x.get("fx") {
        None => None,
        Some(f) => { need(f.as_array().is_some_and(|a| a.len() <= 8), "fx is a list of at most 8 effects")?; Some(f.as_array().unwrap().iter().map(effect).collect::<R<Vec<_>>>()?) }
    };
    let mask = match x.get("mask") {
        None => None,
        Some(m) => {
            let o = objv(m, "mask")?;
            let shape = one_of(o, "shape", &["rect", "ellipse"])?.unwrap_or_else(|| "rect".into());
            for k in ["x", "y", "w", "h"] { need(o.get(k).and_then(fin).is_some(), "mask has x, y, w and h, parts of the frame")?; }
            Some(clean(vec![("shape", Some(s(&shape))), ("x", jo(o.get("x").and_then(fin))), ("y", jo(o.get("y").and_then(fin))), ("w", jo(o.get("w").and_then(fin))), ("h", jo(o.get("h").and_then(fin))),
                ("invert", if o.get("invert") == Some(&Value::Bool(true)) { Some(J::Bool(true)) } else { None })]))
        }
    };
    let follow = match x.get("follow") {
        None => None,
        Some(f) => {
            need(f.as_array().is_some_and(|a| a.len() <= 6), "follow is a list of at most 6")?;
            let mut out = vec![];
            for fv in f.as_array().unwrap() {
                let o = objv(fv, "a follow")?;
                let prop = one_of(o, "prop", &KEY_PROPS)?;
                let by_ok = o.get("by").and_then(Value::as_str).filter(|b| (1..=24).contains(&b.len()) && b.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'));
                need(prop.is_some() && by_ok.is_some() && o.get("amount").and_then(fin).is_some(), "a follow has prop, by (an envelope's name) and amount")?;
                out.push(clean(vec![("prop", Some(s(prop.unwrap()))), ("by", Some(s(by_ok.unwrap()))), ("amount", jo(o.get("amount").and_then(fin)))]));
            }
            Some(out)
        }
    };
    let blend = one_of(x, "blend", &BLENDS)?.filter(|b| b != "normal");
    let matte = one_of(x, "matte", &["alpha", "inverted"])?;
    Ok(vec![("from", Some(n(r6(from)))), ("to", Some(n(r6(to)))),
        ("x", jo(nn(x, "x", -2.0, 3.0, "is a part of the frame")?)), ("y", jo(nn(x, "y", -2.0, 3.0, "is a part of the frame")?)),
        ("scale", jo(nn(x, "scale", 0.0, 20.0, "is 0 to 20")?)), ("rotation", jo(nn(x, "rotation", -36000.0, 36000.0, "is degrees")?)),
        ("opacity", jo(nn(x, "opacity", 0.0, 1.0, "is 0 to 1")?)), ("fade", jo(nn(x, "fade", 0.0, 3600.0, "is seconds")?)),
        ("keys", keys.filter(|k| !k.is_empty()).map(arr)), ("fx", fx.filter(|k| !k.is_empty()).map(arr)),
        ("blend", js_o(blend)), ("mask", mask), ("matte", js_o(matte)), ("follow", follow.filter(|k| !k.is_empty()).map(arr)),
        ("name", x.get("name").and_then(Value::as_str).filter(|t| !t.is_empty()).map(|t| s(u16_take(t, 120))))])
}
fn layer(v: &Value) -> R<J> {
    let x = objv(v, "it")?;
    let b = base(x)?;
    let kind = match x.get("kind") { None => "text".to_string(), Some(Value::String(t)) => t.clone(), Some(_) => "?".to_string() };
    let mut items: Vec<(&str, Option<J>)> = vec![("kind", Some(s(&kind)))];
    items.extend(b);
    if kind == "text" {
        let text = x.get("text").and_then(Value::as_str).filter(|t| !js_trim_empty(t) && t.encode_utf16().count() <= 2000);
        need(text.is_some(), "text is the words to show")?;
        let anim = match x.get("anim") {
            None => None,
            Some(a) => {
                let o = objv(a, "anim")?;
                let by = one_of(o, "by", &["letter", "word", "line"])?;
                need(by.is_some(), "anim.by is letter, word or line")?;
                Some(clean(vec![("by", js_o(by)), ("in", js_o(one_of(o, "in", &["fade", "type", "slide", "rise", "scale"])?)), ("out", js_o(one_of(o, "out", &["fade", "slide", "rise", "scale"])?)),
                    ("stagger", jo(nn(o, "stagger", 0.0, 10.0, "is seconds")?)), ("dur", jo(nn(o, "dur", 0.0, 10.0, "is seconds")?))]))
            }
        };
        let align = one_of(x, "align", &["left", "center", "right"])?;
        let weight = one_of(x, "weight", &["regular", "medium"])?;
        items.extend([("text", text.map(s)), ("size", jo(nn(x, "size", 0.005, 1.0, "is the type's height as a part of the frame's (0.06 is a title)")?)),
            ("color", js_o(color(x, "color")?)), ("box", js_o(color(x, "box")?)), ("align", js_o(align.filter(|a| a != "center"))), ("weight", js_o(weight.filter(|a| a != "medium"))), ("anim", anim)]);
        return Ok(clean(items));
    }
    if kind == "box" {
        let (w, h) = (x.get("w").and_then(fin), x.get("h").and_then(fin));
        need(w.is_some_and(|w| h.is_some_and(|h| w > 0.0 && h > 0.0 && w <= 4.0 && h <= 4.0)), "a box has w and h, parts of the frame")?;
        items.extend([("w", jo(w)), ("h", jo(h)), ("color", js_o(color(x, "color")?)), ("round", jo(nn(x, "round", 0.0, 1.0, "is a part of the frame's height")?)), ("anchor", jp(pair(x, "anchor", 0.0, 1.0)?))]);
        return Ok(clean(items));
    }
    if kind == "shape" {
        let shape = one_of(x, "shape", &["rect", "ellipse", "line", "path"])?;
        need(shape.is_some(), "shape is rect, ellipse, line or path")?;
        let shape = shape.unwrap();
        if shape == "path" {
            need(x.get("d").and_then(Value::as_str).is_some_and(|d| d.encode_utf16().count() <= 20000), "a path has d, SVG path letters in parts of the frame")?;
            if let Err(e) = path_points(x["d"].as_str().unwrap()) { return Err(format!("d: {e}")); }
        } else { need(x.get("w").and_then(fin).is_some() && x.get("h").and_then(fin).is_some(), format!("a {shape} has w and h, parts of the frame"))?; }
        let (fill, stroke) = (color(x, "fill")?, color(x, "stroke")?);
        need(fill.is_some() || stroke.is_some(), "a shape has a fill, a stroke or both")?;
        let path = shape == "path";
        items.extend([("shape", Some(s(&shape))), ("w", if path { None } else { jo(x.get("w").and_then(fin)) }), ("h", if path { None } else { jo(x.get("h").and_then(fin)) }),
            ("d", if path { x.get("d").and_then(Value::as_str).map(s) } else { None }), ("fill", js_o(fill)), ("stroke", js_o(stroke)),
            ("width", jo(nn(x, "width", 0.0, 0.5, "is the stroke's width, a part of the frame's height")?)), ("round", jo(nn(x, "round", 0.0, 1.0, "is a part of the frame's height")?)), ("trim", jp(pair(x, "trim", 0.0, 1.0)?))]);
        return Ok(clean(items));
    }
    if kind == "image" {
        need(x.get("src").and_then(Value::as_str).is_some_and(|t| plain_src(t) && is_image(t)), "src is a PNG or JPEG in the project's Picture folder")?;
        need(x.get("w").and_then(fin).is_some_and(|w| w > 0.0 && w <= 4.0), "w is the image's width, a part of the frame's")?;
        items.extend([("src", x.get("src").and_then(Value::as_str).map(s)), ("w", jo(x.get("w").and_then(fin))), ("anchor", jp(pair(x, "anchor", 0.0, 1.0)?))]);
        return Ok(clean(items));
    }
    need(kind == "adjust", "kind is text, box, shape, image or adjust")?;
    need(items.iter().any(|(k, v)| *k == "fx" && v.is_some()), "an adjust layer has fx")?;
    Ok(J::Obj(items.into_iter().filter_map(|(k, v)| v.map(|v| (k.to_string(), v))).collect()))
}

/// Reads a list (its JSON text), checks it and fills what it leaves out; an error says what's wrong, by shot or layer.
pub fn parse_cut(text: &str) -> R<CutList> {
    if text.encode_utf16().count() > 2_000_000 { return Err("a cut list can be at most 2 MB".into()); }
    let j: Value = serde_json::from_str(text).map_err(|e| format!("it isn't JSON ({})", js_json_error(&e)))?;
    let Value::Object(o) = &j else { return Err("it should be an object with shots and layers".into()) };
    let w = o.get("w").and_then(fin).map_or(1920.0, |x| (x + 0.5).floor());
    let h = o.get("h").and_then(fin).map_or(1080.0, |x| (x + 0.5).floor());
    let fps = o.get("fps").and_then(fin).unwrap_or(25.0);
    if w < 16.0 || h < 16.0 || w > 8192.0 || h > 8192.0 { return Err("w and h are 16 to 8192 pixels".into()); }
    if !(10.0..=120.0).contains(&fps) { return Err("fps is 10 to 120".into()); }
    let empty = Value::Array(vec![]);
    let (shots_in, layers_in) = (o.get("shots").unwrap_or(&empty), o.get("layers").unwrap_or(&empty));
    let (Value::Array(shots_in), Value::Array(layers_in)) = (shots_in, layers_in) else { return Err("shots and layers are lists".into()) };
    if shots_in.len() > MAX_SHOTS { return Err(format!("at most {MAX_SHOTS} shots")); }
    if layers_in.len() > MAX_LAYERS { return Err(format!("at most {MAX_LAYERS} layers")); }
    let mut shots = vec![];
    for (i, sv) in shots_in.iter().enumerate() {
        let one = || -> R<J> {
            let x = objv(sv, "it")?;
            need(x.get("src").and_then(Value::as_str).is_some_and(plain_src), "src is a file name in the project's Picture folder")?;
            let (i0, o0) = (x.get("in").and_then(fin), x.get("out").and_then(fin));
            need(i0.is_some_and(|a| o0.is_some_and(|b| a >= 0.0 && b > a)), "in and out are seconds of the file, out after in")?;
            let speed = nn(x, "speed", 0.25, 4.0, "is 0.25 to 4")?;
            let zoom = pair(x, "zoom", 0.5, 4.0)?;
            let at = nn(x, "at", 0.0, 86400.0, "is seconds of the picture")?;
            let xf = nn(x, "xf", 0.0, 60.0, "is seconds of crossfade")?.filter(|v| *v != 0.0);
            let fit = one_of(x, "fit", &["fill", "fit"])?.filter(|f| f == "fit");
            Ok(clean(vec![("src", x.get("src").and_then(Value::as_str).map(s)), ("in", jo(i0.map(r6))), ("out", jo(o0.map(r6))), ("at", jo(at)), ("xf", jo(xf)),
                ("speed", jo(speed.filter(|v| *v != 1.0))), ("fit", js_o(fit)), ("zoom", jp(zoom.filter(|z| z.0 != 1.0 || z.1 != 1.0))),
                ("name", x.get("name").and_then(Value::as_str).filter(|t| !t.is_empty()).map(|t| s(u16_take(t, 120))))]))
        };
        shots.push(one().map_err(|e| format!("shot {}: {e}", i + 1))?);
    }
    let mut layers = vec![];
    for (i, lv) in layers_in.iter().enumerate() { layers.push(layer(lv).map_err(|e| format!("layer {}: {e}", i + 1))?); }
    let mut env: Option<Vec<(String, Envelope)>> = None;
    if let Some(ev) = o.get("env") {
        let Value::Object(m) = ev else { return Err("env is an object of envelopes".into()) };
        let order = JsKeys::parse(text).keys_at(&["env"]);
        let mut list = vec![];
        for (k, v) in crate::json::in_order(m, &order) {
            let ok_name = (1..=24).contains(&k.len()) && k.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
            let rate = v.get("rate").and_then(fin).filter(|r| *r > 0.0 && *r <= 240.0);
            let vs = v.get("v").and_then(Value::as_array).and_then(|a| a.iter().map(fin).collect::<Option<Vec<f64>>>());
            let (true, Some(rate), Some(vs)) = (ok_name, rate, vs) else { return Err(format!("env {k}: rate and v (values 0 to 1)")) };
            list.push((k.clone(), Envelope { rate, v: vs }));
        }
        env = Some(list);
    }
    for (i, l) in layers.iter().enumerate() {
        for f in jarr(l, "follow").map(Vec::as_slice).unwrap_or(&[]) {
            let by = jstr(f, "by").unwrap_or("");
            if !env.as_ref().is_some_and(|e| e.iter().any(|x| x.0 == by)) { return Err(format!("layer {}: follows {by}, which isn't in env (togeda video … env --mix makes it from the mix)", i + 1)); }
        }
    }
    if layers.first().is_some_and(|l| l.get("matte").is_some()) { return Err("layer 1: a matte uses the layer before it, and there's none".into()); }
    Ok(CutList { w: w - (w % 2.0), h: h - (h % 2.0), fps, shots, layers, env })
}

/// V8's JSON.parse messages for the cases an agent is likely to hit; the rest read as "Unexpected token".
fn js_json_error(e: &serde_json::Error) -> String {
    use serde_json::error::Category;
    match e.classify() {
        Category::Eof => "Unexpected end of JSON input".into(),
        _ => format!("{e}"),
    }
}

impl CutList {
    /// The list as an object, for JSON.stringify and for `checked`.
    pub fn to_j(&self) -> J {
        let mut o = vec![("w", n(self.w)), ("h", n(self.h)), ("fps", n(self.fps)), ("shots", arr(self.shots.clone())), ("layers", arr(self.layers.clone()))];
        if let Some(e) = &self.env { o.push(("env", J::Obj(e.iter().map(|(k, v)| (k.clone(), obj(vec![("rate", n(v.rate)), ("v", arr(v.v.iter().map(|x| n(*x)).collect()))]))).collect()))); }
        obj(o)
    }
    pub fn env_of(&self, k: &str) -> Option<&Envelope> { self.env.as_ref().and_then(|e| e.iter().find(|x| x.0 == k).map(|x| &x.1)) }
}

/// The list as it is kept: one shot or layer a line, so a diff reads as edits.
pub fn cut_text(c: &CutList) -> String {
    let list = |a: &[J]| if a.is_empty() { String::new() } else { format!("\n{}\n  ", a.iter().map(|x| format!("    {}", x.compact())).collect::<Vec<_>>().join(",\n")) };
    let env = match &c.env {
        Some(e) if !e.is_empty() => {
            let items: Vec<String> = e.iter().map(|(k, v)| { let mut q = String::new(); quote(k, &mut q); format!("    {q}: {{\"rate\": {}, \"v\": [{}]}}", num(v.rate), v.v.iter().map(|x| num(((x * 1000.0) + 0.5).floor() / 1000.0)).collect::<Vec<_>>().join(",")) }).collect();
            format!(",\n  \"env\": {{\n{}\n  }}", items.join(",\n"))
        }
        _ => String::new(),
    };
    format!("{{\n  \"w\": {}, \"h\": {}, \"fps\": {},\n  \"shots\": [{}],\n  \"layers\": [{}]{env}\n}}\n", num(c.w), num(c.h), num(c.fps), list(&c.shots), list(&c.layers))
}

// ---------- placing ----------

#[derive(Clone, Debug)]
pub struct Shot { pub src: String, pub in_: f64, pub out: f64, pub at: Option<f64>, pub xf: Option<f64>, pub speed: Option<f64>, pub fit: bool, pub zoom: Option<(f64, f64)>, pub name: Option<String> }
pub fn shot_of(j: &J) -> Shot {
    Shot { src: jstr(j, "src").unwrap_or("").to_string(), in_: jnum(j, "in").unwrap_or(0.0), out: jnum(j, "out").unwrap_or(0.0), at: jnum(j, "at"), xf: jnum(j, "xf"), speed: jnum(j, "speed"),
        fit: jstr(j, "fit") == Some("fit"), zoom: pair_of(j, "zoom"), name: jstr(j, "name").map(str::to_string) }
}
/// A shot where it plays: [start, end) of the picture, from `src_in` of its source at `speed`, crossfading in for `xf`.
#[derive(Clone, Debug)]
pub struct Placed { pub i: usize, pub shot: Shot, pub start: f64, pub end: f64, pub src_in: f64, pub src_out: f64, pub speed: f64, pub xf: f64, pub fit: bool, pub zoom: (f64, f64) }

pub fn place_shots(c: &CutList) -> Vec<Placed> {
    let mut out: Vec<Placed> = vec![];
    let mut end = 0.0f64;
    for (i, sj) in c.shots.iter().enumerate() {
        let shot = shot_of(sj);
        let speed = shot.speed.unwrap_or(1.0);
        let len = (shot.out - shot.in_) / speed;
        let xf = match out.last() { None => 0.0, Some(_) if i == 0 => 0.0, Some(prev) => shot.xf.unwrap_or(0.0).min(len / 2.0).min((prev.end - prev.start) / 2.0) };
        let start = r6(shot.at.unwrap_or_else(|| (end - xf).max(0.0)));
        let p = Placed { i, start, end: r6(start + len), src_in: shot.in_, src_out: shot.out, speed, xf: if shot.at.is_some() && start >= end { 0.0 } else { xf }, fit: shot.fit, zoom: shot.zoom.unwrap_or((1.0, 1.0)), shot };
        end = end.max(p.end);
        out.push(p);
    }
    out.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal).then(a.i.cmp(&b.i)));
    out
}
pub fn cut_length(c: &CutList, placed: &[Placed]) -> f64 {
    let mut m = 0.0f64;
    for p in placed { m = m.max(p.end); }
    for l in &c.layers { m = m.max(jnum(l, "to").unwrap_or(0.0)); }
    r6(m)
}
pub fn cut_marks(_c: &CutList, placed: &[Placed]) -> Vec<f64> {
    let m: Vec<f64> = placed.iter().skip(1).map(|p| r6(p.start + p.xf / 2.0)).collect();
    m.iter().enumerate().filter(|(i, t)| **t > 0.0 && (*i == 0 || **t - m[*i - 1] > 1e-3)).map(|(_, t)| *t).collect()
}

// ---------- motion ----------

fn smooth(x: f64) -> f64 { x * x * (3.0 - 2.0 * x) }
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    let at = |a: f64, b: f64, s: f64| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 { let m = (lo + hi) / 2.0; if at(x1, x2, m) < x { lo = m; } else { hi = m; } }
    at(y1, y2, (lo + hi) / 2.0)
}
fn eased(e: Option<&J>, s: f64) -> f64 {
    match e {
        Some(J::Str(t)) if t == "linear" => s,
        Some(J::Str(t)) if t == "hold" => if s >= 1.0 { 1.0 } else { 0.0 },
        Some(J::Str(t)) if t == "in" => s * s * s,
        Some(J::Str(t)) if t == "out" => 1.0 - (1.0 - s).powi(3),
        Some(J::Arr(a)) if a.len() == 4 => { let v: Vec<f64> = a.iter().map(|x| if let J::Num(x) = x { *x } else { 0.0 }).collect(); bezier(v[0], v[1], v[2], v[3], s) }
        _ => smooth(s),
    }
}
pub fn env_at(e: Option<&Envelope>, t: f64) -> f64 {
    let Some(e) = e.filter(|e| !e.v.is_empty()) else { return 0.0 };
    let (p, ) = (t * e.rate, );
    let i = p.floor();
    if i < 0.0 || i >= e.v.len() as f64 { return 0.0; }
    let i = i as usize;
    let (a, b) = (e.v[i], e.v[(e.v.len() - 1).min(i + 1)]);
    a + (b - a) * (p - i as f64)
}
fn default_at(kind: &str) -> (f64, f64) { match kind { "text" => (0.5, 0.85), "shape" | "image" => (0.5, 0.5), _ => (0.0, 0.0) } }

#[derive(Clone, Copy, Debug)]
pub struct LayerNow { pub x: f64, pub y: f64, pub scale: f64, pub rotation: f64, pub opacity: f64, pub trim: (f64, f64) }
pub fn layer_at(l: &J, t: f64, env: Option<&Vec<(String, Envelope)>>) -> LayerNow {
    let u = t - jnum(l, "from").unwrap_or(0.0);
    let kind = jstr(l, "kind").unwrap_or("");
    let d = default_at(kind);
    let shape = kind == "shape";
    let mut v = [jnum(l, "x").unwrap_or(d.0), jnum(l, "y").unwrap_or(d.1), jnum(l, "scale").unwrap_or(1.0), jnum(l, "rotation").unwrap_or(0.0), jnum(l, "opacity").unwrap_or(1.0),
        if shape { pair_of(l, "trim").map_or(1.0, |p| p.1) } else { 1.0 }];
    if let Some(keys) = jarr(l, "keys").filter(|k| !k.is_empty()) {
        for (fi, f) in KEY_PROPS.iter().enumerate() {
            let ks: Vec<&J> = keys.iter().filter(|k| jnum(k, f).is_some()).collect();
            if ks.is_empty() { continue; }
            if u <= jnum(ks[0], "t").unwrap() { v[fi] = jnum(ks[0], f).unwrap(); continue; }
            let mut set = false;
            for j in 1..ks.len() {
                if u <= jnum(ks[j], "t").unwrap() {
                    let (a, b) = (ks[j - 1], ks[j]);
                    let (at, bt) = (jnum(a, "t").unwrap(), jnum(b, "t").unwrap());
                    let s = if bt > at { (u - at) / (bt - at) } else { 1.0 };
                    v[fi] = jnum(a, f).unwrap() + (jnum(b, f).unwrap() - jnum(a, f).unwrap()) * eased(b.get("ease"), s);
                    set = true;
                    break;
                }
            }
            if !set { v[fi] = jnum(ks[ks.len() - 1], f).unwrap(); }
        }
    }
    for f in jarr(l, "follow").map(Vec::as_slice).unwrap_or(&[]) {
        let by = jstr(f, "by").unwrap_or("");
        let e = env.and_then(|e| e.iter().find(|x| x.0 == by).map(|x| &x.1));
        if let Some(i) = KEY_PROPS.iter().position(|p| Some(*p) == jstr(f, "prop")) { v[i] += jnum(f, "amount").unwrap_or(0.0) * env_at(e, t); }
    }
    let fade = jnum(l, "fade").unwrap_or(0.0);
    let (from, to) = (jnum(l, "from").unwrap_or(0.0), jnum(l, "to").unwrap_or(0.0));
    let opacity = clamp(v[4], 0.0, 1.0) * if fade > 0.0 { smooth(clamp((t - from).min(to - t) / fade, 0.0, 1.0)) } else { 1.0 };
    let trim0 = if shape { pair_of(l, "trim").map_or(0.0, |p| p.0) } else { 0.0 };
    LayerNow { x: v[0], y: v[1], scale: v[2].max(0.0), rotation: v[3], opacity, trim: (clamp(trim0, 0.0, 1.0), clamp(v[5], 0.0, 1.0)) }
}

pub struct AtShot { pub p: Placed, pub src: f64, pub opacity: f64, pub scale: f64 }
pub struct AtLayer { pub i: usize, pub matte: Option<usize>, pub now: LayerNow }
pub struct At { pub shots: Vec<AtShot>, pub layers: Vec<AtLayer> }
pub fn cut_at(c: &CutList, t: f64, placed: &[Placed]) -> At {
    let mut shots: Vec<AtShot> = vec![];
    for p in placed {
        if t < p.start || t >= p.end { continue; }
        let (u, len) = (t - p.start, p.end - p.start);
        let opacity = if p.xf > 0.0 && u < p.xf { u / p.xf } else { 1.0 };
        let scale = p.zoom.0 + (p.zoom.1 - p.zoom.0) * if len > 0.0 { u / len } else { 0.0 };
        shots.push(AtShot { p: p.clone(), src: r6(p.src_in + u * p.speed), opacity, scale });
    }
    let last_full = shots.iter().rposition(|s| s.opacity >= 1.0);
    let mut layers = vec![];
    for (i, l) in c.layers.iter().enumerate() {
        let (from, to) = (jnum(l, "from").unwrap_or(0.0), jnum(l, "to").unwrap_or(0.0));
        if t < from || t >= to || c.layers.get(i + 1).is_some_and(|x| x.get("matte").is_some()) { continue; }
        let now = layer_at(l, t, c.env.as_ref());
        if now.opacity <= 0.0 { continue; }
        let m = if l.get("matte").is_some() && i > 0 { Some(i - 1) } else { None };
        let m_on = m.filter(|mi| { let (a, b) = (jnum(&c.layers[*mi], "from").unwrap_or(0.0), jnum(&c.layers[*mi], "to").unwrap_or(0.0)); t >= a && t < b });
        if jstr(l, "matte") == Some("alpha") && m_on.is_none() { continue; }
        layers.push(AtLayer { i, matte: m_on, now });
    }
    let shots = match last_full { Some(k) if k > 0 => shots.into_iter().skip(k).collect(), _ => shots };
    At { shots, layers }
}

// ---------- shapes ----------

fn path_tokens(d: &str) -> Vec<String> {
    let c: Vec<char> = d.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        if "MLHVCQZmlhvcqz".contains(c[i]) { out.push(c[i].to_string()); i += 1; continue; }
        let st = i;
        let mut j = i;
        if c[j] == '-' { j += 1; }
        let digits = |mut k: usize| { while k < c.len() && c[k].is_ascii_digit() { k += 1; } k };
        let k = digits(j);
        let ok;
        if k > j { j = k; if j < c.len() && c[j] == '.' { j += 1; } j = digits(j); ok = true; }
        else if j < c.len() && c[j] == '.' && digits(j + 1) > j + 1 { j = digits(j + 1); ok = true; }
        else { ok = false; }
        if !ok { i = st + 1; continue; }
        if j < c.len() && c[j] == 'e' {
            let mut e = j + 1;
            if e < c.len() && (c[e] == '-' || c[e] == '+') { e += 1; }
            let e2 = digits(e);
            if e2 > e { j = e2; }
        }
        out.push(c[st..j].iter().collect());
        i = j;
    }
    out
}
pub type Lines = Vec<(Vec<f64>, bool)>;
/// A path's d as polylines (each a list of x, y pairs; closed when it ends with Z), curves flattened to 16 steps.
pub fn path_points(d: &str) -> Result<Lines, String> {
    let toks = path_tokens(d);
    let mut lines: Lines = vec![];
    let (mut i, mut cmd, mut x, mut y, mut sx, mut sy) = (0usize, String::new(), 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut cur = false;
    let num_at = |i: &mut usize| -> Result<f64, String> {
        let v = toks.get(*i).map_or(f64::NAN, |t| t.parse::<f64>().unwrap_or(f64::NAN));
        *i += 1;
        if v.is_finite() { Ok(v) } else { Err("a number is missing".into()) }
    };
    while i < toks.len() {
        if toks[i].chars().next().is_some_and(|c| c.is_ascii_alphabetic()) { cmd = toks[i].clone(); i += 1; }
        else if cmd.is_empty() { return Err("it starts with M".into()); }
        let rel = cmd == cmd.to_lowercase();
        let cc = cmd.to_uppercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        if cc == "Z" { if cur { lines.last_mut().unwrap().1 = true; x = sx; y = sy; cur = false; } cmd.clear(); continue; }
        if cc == "M" {
            x = ox + num_at(&mut i)?; y = oy + num_at(&mut i)?; sx = x; sy = y;
            lines.push((vec![x, y], false)); cur = true;
            cmd = if rel { "l".into() } else { "L".into() };
            continue;
        }
        if !cur { lines.push((vec![x, y], false)); cur = true; }
        let li = lines.len() - 1;
        match cc.as_str() {
            "L" => { x = ox + num_at(&mut i)?; y = oy + num_at(&mut i)?; lines[li].0.extend([x, y]); }
            "H" => { x = ox + num_at(&mut i)?; lines[li].0.extend([x, y]); }
            "V" => { y = oy + num_at(&mut i)?; lines[li].0.extend([x, y]); }
            "C" | "Q" => {
                let ps: Vec<f64> = if cc == "C" { vec![ox + num_at(&mut i)?, oy + num_at(&mut i)?, ox + num_at(&mut i)?, oy + num_at(&mut i)?] } else { vec![ox + num_at(&mut i)?, oy + num_at(&mut i)?] };
                let (ex, ey) = (ox + num_at(&mut i)?, oy + num_at(&mut i)?);
                for st in 1..=16 {
                    let (u, v) = (st as f64 / 16.0, 1.0 - st as f64 / 16.0);
                    if cc == "C" { lines[li].0.extend([v.powi(3) * x + 3.0 * v * v * u * ps[0] + 3.0 * v * u * u * ps[2] + u.powi(3) * ex, v.powi(3) * y + 3.0 * v * v * u * ps[1] + 3.0 * v * u * u * ps[3] + u.powi(3) * ey]); }
                    else { lines[li].0.extend([v * v * x + 2.0 * v * u * ps[0] + u * u * ex, v * v * y + 2.0 * v * u * ps[1] + u * u * ey]); }
                }
                x = ex; y = ey;
            }
            _ => return Err(format!("{cmd} isn't one of M L H V C Q Z")),
        }
        if lines.len() > 500 { return Err("at most 500 parts".into()); }
    }
    if lines.is_empty() { return Err("it's empty".into()); }
    Ok(lines)
}
/// A shape's outline as polylines in pixels around its point.
pub fn shape_lines(l: &J, w_: f64, h_: f64) -> Lines {
    let (w, h) = (jnum(l, "w").unwrap_or(0.0) * w_, jnum(l, "h").unwrap_or(0.0) * h_);
    match jstr(l, "shape") {
        Some("line") => vec![(vec![0.0, 0.0, w, h], false)],
        Some("ellipse") => {
            let mut pts = vec![];
            for st in 0..96 { let a = (st as f64 / 96.0) * 2.0 * std::f64::consts::PI - std::f64::consts::PI / 2.0; pts.extend([a.cos() * w / 2.0, a.sin() * h / 2.0]); }
            vec![(pts, true)]
        }
        Some("rect") => vec![(vec![-w / 2.0, -h / 2.0, w / 2.0, -h / 2.0, w / 2.0, h / 2.0, -w / 2.0, h / 2.0], true)],
        _ => match path_points(jstr(l, "d").unwrap_or("")) {
            Err(_) => vec![],
            Ok(ls) => ls.into_iter().map(|(pts, closed)| (pts.iter().enumerate().map(|(k, v)| if k % 2 == 1 { v * h_ } else { v * w_ }).collect(), closed)).collect(),
        },
    }
}

// ---------- text animation ----------

pub struct Piece { pub text: String, pub in_amt: f64, pub out_amt: f64 }
pub fn text_pieces(l: &J, u: f64) -> Vec<Piece> {
    let text = jstr(l, "text").unwrap_or("");
    let anim = l.get("anim");
    let by = anim.and_then(|a| jstr(a, "by"));
    let mut out: Vec<Piece> = vec![];
    for line in text.split('\n') {
        let parts: Vec<String> = match by {
            None | Some("line") => vec![line.to_string()],
            Some("word") => {
                let mut v: Vec<String> = vec![];
                let mut cur = String::new();
                let mut ws = None::<bool>;
                for ch in line.chars() {
                    let w = ch.is_whitespace();
                    if ws.is_some() && ws != Some(w) { v.push(std::mem::take(&mut cur)); }
                    ws = Some(w); cur.push(ch);
                }
                if !cur.is_empty() { v.push(cur); }
                v
            }
            _ => line.chars().map(|c| c.to_string()).collect(),
        };
        for p in parts { out.push(Piece { text: p, in_amt: 1.0, out_amt: 0.0 }); }
    }
    let Some(a) = anim else { return out };
    let stagger = jnum(a, "stagger").unwrap_or(match by { Some("letter") => 0.03, Some("word") => 0.1, _ => 0.25 });
    let in_k = jstr(a, "in");
    let dur = jnum(a, "dur").unwrap_or(if in_k == Some("type") { 0.0 } else { 0.4 });
    let len = jnum(l, "to").unwrap_or(0.0) - jnum(l, "from").unwrap_or(0.0);
    let count = out.iter().filter(|p| !p.text.trim().is_empty()).count();
    let mut k = 0usize;
    for p in out.iter_mut() {
        if p.text.trim().is_empty() { continue; }
        if in_k.is_some() { let t0 = k as f64 * stagger; p.in_amt = if dur > 0.0 { clamp((u - t0) / dur, 0.0, 1.0) } else if u >= t0 { 1.0 } else { 0.0 }; }
        if jstr(a, "out").is_some() {
            let od = jnum(a, "dur").unwrap_or(0.4);
            let t0 = len - od - (count - 1 - k) as f64 * stagger;
            p.out_amt = if od > 0.0 { clamp((u - t0) / od, 0.0, 1.0) } else if u >= len { 1.0 } else { 0.0 };
        }
        k += 1;
    }
    out
}

// ---------- export ----------

pub struct Segment { pub from: f64, pub to: f64, pub key: String }
/// The stretches an export renders and keeps: one per shot, with a key of everything that can change its frames.
pub fn segments(c: &CutList, files: &BTreeMap<String, String>, hash: &dyn Fn(&str) -> String, placed: &[Placed]) -> Vec<Segment> {
    let fd = 1.0 / c.fps;
    let snap = |t: f64| ((t * c.fps) + 0.5).floor() * fd;
    let len = snap(cut_length(c, placed));
    let mut bounds: Vec<f64> = vec![0.0];
    for p in placed { bounds.push(snap(p.start)); }
    bounds.push(len);
    let mut uniq: Vec<f64> = vec![];
    for b in bounds { if !uniq.contains(&b) { uniq.push(b); } }
    let mut bounds: Vec<f64> = uniq.into_iter().filter(|t| *t <= len).collect();
    bounds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![];
    for j in 0..bounds.len().saturating_sub(1) {
        let (from, to) = (bounds[j], bounds[j + 1]);
        if to - from < fd / 2.0 { continue; }
        let inside: Vec<&Placed> = placed.iter().filter(|p| p.start < to && p.end > from).collect();
        let layers: Vec<&J> = c.layers.iter().filter(|l| jnum(l, "from").unwrap_or(0.0) < to && jnum(l, "to").unwrap_or(0.0) > from).collect();
        let mut names: Vec<String> = vec![];
        for l in &layers { for f in jarr(l, "follow").map(Vec::as_slice).unwrap_or(&[]) { let b = jstr(f, "by").unwrap_or("").to_string(); if !names.contains(&b) { names.push(b); } } }
        let envs: Vec<J> = names.iter().map(|k| {
            let e = c.env_of(k).cloned().unwrap_or(Envelope { rate: 0.0, v: vec![] });
            let (a, b) = ((from * e.rate).floor(), (to * e.rate).ceil() + 1.0);
            let a0 = a.max(0.0) as usize;
            let b0 = (b.max(0.0) as usize).min(e.v.len());
            arr(vec![s(k), n(e.rate), arr(if a0 < b0 { e.v[a0..b0].iter().map(|x| n(*x)).collect() } else { vec![] })])
        }).collect();
        let mut imgs: Vec<String> = vec![];
        for l in &layers {
            if jstr(l, "kind") == Some("image") { imgs.push(jstr(l, "src").unwrap_or("").to_string()); }
            for f in jarr(l, "fx").map(Vec::as_slice).unwrap_or(&[]) { if let Some(x) = jstr(f, "file").filter(|x| !x.is_empty()) { imgs.push(x.to_string()); } }
        }
        let shots_j: Vec<J> = inside.iter().map(|p| {
            let mut o = c.shots[p.i].clone();
            jset(&mut o, "start", n(p.start)); jset(&mut o, "end", n(p.end)); jset(&mut o, "xf", n(p.xf));
            jset(&mut o, "file", s(files.get(&p.shot.src).cloned().unwrap_or_default()));
            o
        }).collect();
        let what = obj(vec![("v", n(1.0)), ("w", n(c.w)), ("h", n(c.h)), ("fps", n(c.fps)), ("from", n(r6(from))), ("to", n(r6(to))), ("shots", arr(shots_j)),
            ("layers", arr(layers.iter().map(|l| (*l).clone()).collect())), ("envs", arr(envs)),
            ("imgs", arr(imgs.iter().map(|x| arr(vec![s(x), s(files.get(x).cloned().unwrap_or_default())])).collect()))]);
        out.push(Segment { from: r6(from), to: r6(to), key: hash(&what.compact()) });
    }
    out
}

/// The list as the Mac draws it (cutPlan): shots placed, each file through `path`, shapes as polylines, envelopes.
pub fn cut_plan(c: &CutList, path: &dyn Fn(&str) -> Result<String, String>, font: &str, font_regular: &str, placed: &[Placed]) -> Result<J, String> {
    let mut shots = vec![];
    for p in placed {
        shots.push(obj(vec![("path", s(path(&p.shot.src)?)), ("start", n(p.start)), ("end", n(p.end)), ("srcIn", n(p.src_in)), ("speed", n(p.speed)), ("xf", n(p.xf)),
            ("fit", s(if p.fit { "fit" } else { "fill" })), ("zoom", arr(vec![n(p.zoom.0), n(p.zoom.1)]))]));
    }
    let mut layers = vec![];
    for l in &c.layers {
        let mut o = l.clone();
        if jstr(l, "kind") == Some("image") { jset(&mut o, "path", s(path(jstr(l, "src").unwrap_or(""))?)); }
        if jstr(l, "kind") == Some("shape") {
            let lines = shape_lines(l, 1.0, 1.0);
            jset(&mut o, "lines", arr(lines.into_iter().map(|(pts, closed)| obj(vec![("pts", arr(pts.into_iter().map(n).collect())), ("closed", J::Bool(closed))])).collect()));
        }
        if let Some(fx) = jarr(l, "fx") {
            let mut v = vec![];
            for f in fx { let mut f = f.clone(); if let Some(file) = jstr(&f, "file").filter(|x| !x.is_empty()).map(str::to_string) { jset(&mut f, "path", s(path(&file)?)); } v.push(f); }
            jset(&mut o, "fx", arr(v));
        }
        layers.push(o);
    }
    let env = J::Obj(c.env.as_ref().map(|e| e.iter().map(|(k, v)| (k.clone(), obj(vec![("rate", n(v.rate)), ("v", arr(v.v.iter().map(|x| n(*x)).collect()))]))).collect()).unwrap_or_default());
    Ok(obj(vec![("w", n(c.w)), ("h", n(c.h)), ("fps", n(c.fps)), ("dur", n(cut_length(c, placed))), ("font", s(font)), ("fontRegular", s(font_regular)), ("shots", arr(shots)), ("layers", arr(layers)), ("env", env)]))
}

// ---------- code pictures (codeInfo.ts) ----------

pub fn is_code_name(name: &str) -> bool { let l = name.to_lowercase(); l.ends_with(".svg") || l.ends_with(".html") || l.ends_with(".htm") || l.ends_with(".cut") }
pub fn code_kind(name: &str) -> &'static str { let l = name.to_lowercase(); if l.ends_with(".svg") { "svg" } else if l.ends_with(".cut") { "cut" } else { "html" } }

pub struct CodeInfo { pub kind: &'static str, pub dur: f64, pub w: f64, pub h: f64, pub fps: f64, pub cuts: Vec<f64> }

fn is_word(c: char) -> bool { c.is_ascii_alphanumeric() || c == '_' }
/// `<name\b[^>]*>` for every occurrence (case-insensitive).
fn tag_texts(text: &str, name: &str) -> Vec<String> {
    let low = text.to_lowercase();
    let pat = format!("<{}", name.to_lowercase());
    let mut out = vec![];
    let mut from = 0;
    while let Some(p) = low[from..].find(&pat) {
        let at = from + p;
        let after = at + pat.len();
        let boundary = low[after..].chars().next().is_none_or(|c| !is_word(c));
        if boundary {
            if let Some(e) = text[after..].find('>') { out.push(text[at..after + e + 1].to_string()); from = after + e + 1; continue; }
            break;
        }
        from = after;
    }
    out
}
/// An element's attributes from its start tag's text (lower-cased names).
fn attrs(tag: &str) -> Vec<(String, String)> {
    let c: Vec<char> = tag.chars().collect();
    let mut out: Vec<(String, String)> = vec![];
    let mut i = 0;
    while i < c.len() {
        if !(is_word(c[i]) || c[i] == ':' || c[i] == '-') { i += 1; continue; }
        let st = i;
        while i < c.len() && (is_word(c[i]) || c[i] == ':' || c[i] == '-') { i += 1; }
        let mut j = i;
        while j < c.len() && c[j].is_whitespace() { j += 1; }
        if j >= c.len() || c[j] != '=' { continue; }
        j += 1;
        while j < c.len() && c[j].is_whitespace() { j += 1; }
        let name: String = c[st..i].iter().collect::<String>().to_lowercase();
        let val: String;
        if j < c.len() && (c[j] == '"' || c[j] == '\'') {
            let q = c[j];
            match c[j + 1..].iter().position(|x| *x == q) {
                Some(e) => { val = c[j + 1..j + 1 + e].iter().collect(); i = j + 1 + e + 1; }
                None => { i = j + 1; continue; }
            }
        } else {
            let e = c[j..].iter().position(|x| x.is_whitespace() || *x == '>').map_or(c.len(), |p| j + p);
            if e == j { i = j; continue; }
            val = c[j..e].iter().collect(); i = e;
        }
        match out.iter().position(|(k, _)| *k == name) { Some(p) => out[p].1 = val, None => out.push((name, val)) }
    }
    out
}
fn attr<'a>(a: &'a [(String, String)], k: &str) -> Option<&'a str> { a.iter().find(|(x, _)| x == k).map(|(_, v)| v.as_str()) }
fn pnum(v: Option<&str>) -> Option<f64> { v.and_then(|t| { let x = crate::util::js_number(t); (x.is_finite() && x > 0.0).then_some(x) }) }
fn cuts_of(v: Option<&str>) -> Vec<f64> {
    let Some(v) = v.filter(|t| !t.is_empty()) else { return vec![] };
    let mut x: Vec<f64> = v.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).map(crate::util::js_number).filter(|x| x.is_finite() && *x > 0.0).collect();
    x.sort_by(|a, b| a.partial_cmp(b).unwrap());
    x
}
fn clock(v: Option<&str>) -> Option<f64> {
    let t = v?.trim();
    if t.is_empty() { return None; }
    for (suf, k) in [("ms", 0.001), ("min", 60.0), ("s", 1.0), ("h", 3600.0)] {
        if let Some(b) = t.strip_suffix(suf) { let b = b.trim(); if !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit() || c == b'.') { return Some(crate::util::js_number(b) * k); } }
    }
    if !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit() || c == b'.') { return Some(crate::util::js_number(t)); }
    let parts: Vec<&str> = t.split(':').collect();
    let d = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
    match parts.as_slice() {
        [m, sec] if d(m) && !sec.is_empty() && sec.bytes().all(|c| c.is_ascii_digit() || c == b'.') => Some(crate::util::js_number(m) * 60.0 + crate::util::js_number(sec)),
        [h, m, sec] if d(h) && d(m) && !sec.is_empty() && sec.bytes().all(|c| c.is_ascii_digit() || c == b'.') => Some(crate::util::js_number(h) * 3600.0 + crate::util::js_number(m) * 60.0 + crate::util::js_number(sec)),
        _ => None,
    }
}
fn smil_end(text: &str) -> Option<f64> {
    let mut end = 0.0f64;
    for name in ["animate", "animateTransform", "animateMotion", "set"] {
        for t in tag_texts(text, name) {
            let a = attrs(&t);
            if attr(&a, "repeatcount") == Some("indefinite") || attr(&a, "repeatdur") == Some("indefinite") { continue; }
            let d = clock(attr(&a, "dur"));
            let b = clock(attr(&a, "begin")).unwrap_or(0.0);
            if let Some(d) = d { end = end.max(b + d * pnum(attr(&a, "repeatcount")).unwrap_or(1.0)); }
        }
    }
    (end > 0.0).then_some(end)
}

/// Reads a code picture's text (readCode): its length, size, frame rate and cut marks.
/// What `read_code` says when a page's fps is outside 10-120 (a usage error to the caller).
pub const FPS_REFUSED: &str = "fps is 10 to 120";
pub fn read_code(name: &str, text: &str) -> Result<CodeInfo, String> {
    if text.encode_utf16().count() > CODE_MAX { return Err(format!("it's {} MB of text, and a code picture can be at most 2 MB", crate::util::to_fixed(text.encode_utf16().count() as f64 / 1e6, 1))); }
    let kind = code_kind(name);
    if kind == "cut" {
        let list = parse_cut(text)?;
        let placed = place_shots(&list);
        return Ok(CodeInfo { kind, dur: (86400f64).min((1.0 / list.fps).max(cut_length(&list, &placed))), w: list.w, h: list.h, fps: list.fps, cuts: cut_marks(&list, &placed) });
    }
    let svg = tag_texts(text, "svg").first().map(|t| attrs(t));
    if kind == "svg" && svg.is_none() { return Err("it isn't an SVG file".into()); }
    let root: Vec<(String, String)> = if kind == "svg" { svg.clone().unwrap() } else { tag_texts(text, "html").first().map(|t| attrs(t)).unwrap_or_default() };
    let mut metas: Vec<(String, String)> = vec![];
    for t in tag_texts(text, "meta") { let a = attrs(&t); if let Some(nm) = attr(&a, "name").filter(|x| x.starts_with("togeda:")) { let nm = nm[7..].to_string(); let c = attr(&a, "content").unwrap_or("").to_string(); if !metas.iter().any(|m| m.0 == nm) { metas.push((nm, c)); } else { let i = metas.iter().position(|m| m.0 == nm).unwrap(); metas[i].1 = c; } } }
    let data = |nm: &str| -> Option<String> { attr(&root, &format!("data-{nm}")).or_else(|| svg.as_ref().and_then(|s| attr(s, &format!("data-{nm}")))).map(str::to_string) };
    let get = |nm: &str| -> Option<String> { metas.iter().find(|m| m.0 == nm).map(|m| m.1.clone()).or_else(|| data(nm)) };
    let (mut w, mut h) = (0.0f64, 0.0f64);
    if let Some(sz) = get("size") {
        let t = sz.as_str();
        let (a, b) = t.split_once(['x', '×']).map_or((t, ""), |(a, b)| (a, b));
        let (a, b) = (a.trim(), b.trim());
        if !a.is_empty() && !b.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.bytes().all(|c| c.is_ascii_digit()) { w = crate::util::js_number(a); h = crate::util::js_number(b); }
    }
    if w == 0.0 {
        if let Some(sv) = &svg {
            let vb: Vec<f64> = attr(sv, "viewbox").unwrap_or("").trim().split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).map(crate::util::js_number).collect();
            if vb.len() == 4 && vb[2] > 0.0 && vb[3] > 0.0 { w = vb[2]; h = vb[3]; }
            else {
                let px = |k: &str| pnum(attr(sv, k).map(|t| t.strip_suffix("px").unwrap_or(t))).unwrap_or(0.0);
                w = px("width"); h = px("height");
            }
        }
    }
    if w == 0.0 || h == 0.0 || w.is_nan() || h.is_nan() { w = 1920.0; h = 1080.0; }
    let k = 1f64.min(4096.0 / w.max(h));
    let even = |v: f64| 2f64.max((((v * k) / 2.0) + 0.5).floor() * 2.0);
    let (w, h) = (even(w), even(h));
    let dur = 86400f64.min(pnum(get("duration").as_deref()).or_else(|| smil_end(text)).unwrap_or(30.0));
    // An fps outside 10-120 is refused, not clamped.
    let fps = pnum(get("fps").as_deref()).unwrap_or(30.0);
    if !(10.0..=120.0).contains(&fps) { return Err(format!("{FPS_REFUSED}, not {}", crate::json::num(fps))); }
    let cuts = cuts_of(get("cuts").as_deref()).into_iter().filter(|c| *c < dur).collect();
    Ok(CodeInfo { kind, dur, w, h, fps, cuts })
}
