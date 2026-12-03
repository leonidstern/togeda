//! `video` (web/scripts/headless/cut.ts, Leo 2026-12-01): the project's picture as a cut list an agent edits like
//! code: shots from Picture/ and layers over them, looked at as stills, sheets and words, checked, and exported with
//! togeda-picture (Mac). The list's reading, text and motion are in cut_list.rs (web/src/arrange/cutList.ts).
use crate::args::Args;
use crate::cut_list::*;
use crate::json::{arr, n, num, obj, quote, s, J};
use crate::ops_core::Out;
use crate::ops_picture::{nearest_rate, picture_bin, run_picture, NO_PICTURE};
use crate::project::Open;
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

const RATE: f64 = 48000.0;

pub const CUT_USAGE: &str = "video <project> [show | shots [<video>…] [--min s] | grid [<from> <to>] [--by bar|beat|half|cue] | snap [--to bar|beat|half|cue] [--what cuts|layers|keys|all] [--max s] | fit <shot> <from> <to> [--stretch] | spot <t> <x>,<y>[,<w>,<h>] | file <list.cut> | add <video> [--in s] [--out s] [--at t] [--xf s] [--fit] [--zoom a,b] [--speed n] | set shot|layer <n> <key>=<value>… | remove shot|layer <n> | move shot|layer <n> <to> | layer <text|box|shape|image|adjust> <key>=<value>… | title \"<words>\" --from t --to t [<key>=<value>…] | key <layer> t=<s> <prop>=<v>… [ease=…] | follow <layer> <prop> <loudness|low|mid|high> <amount> [--mix <wav>] | env --mix <wav> | frames --at t,t… [--out dir] | sheet [--at t,t… | --every s] [--cols n] [--out jpg] | strip <from> <to> [--n 8] [--out jpg] | describe <t> | check [--mix <wav>] | diff [<other.cut>] | proxies | export [<out.mov>] [--codec h264|prores] [--mix <wav>]]";
pub const CUT_HELP: &str = "the picture as a cut list an agent edits like code (Mac draws it): shots from Picture/ (crossfades, fit or fill, zoom, speed) and layers over them (text by letter or word, boxes, shapes drawn on, images, effects: blur, glow, grade, vignette, LUT; blend modes, masks, track mattes; keys with easing; values following the mix); frames, sheet and strip are JPEGs to look at, describe says what's on screen in words, check finds black and flash frames, text off frame, too small or hard to read, and cuts off the beat; export renders once and keeps each stretch, so the next one renders only what changed. shots finds the shots in raw footage (still, brightness, moving or not); grid, snap and fit cut to the music (bars, beats, the score plan's cues); spot says what's at a point of the frame (as a pin on it means). Times: seconds, \"bar 9\", \"beat 33\" or \"cue <name>\". togeda schema video for the format";

fn dry() -> bool { crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) }
fn sec(x: f64) -> String { format!("{} s", num(r3(x))) }
fn is_video(t: &str) -> bool { let l = t.to_lowercase(); l.ends_with(".mov") || l.ends_with(".mp4") || l.ends_with(".m4v") }
fn utf16_len(t: &str) -> usize { t.encode_utf16().count() }
fn u16_slice(t: &str, k: usize) -> String { String::from_utf16_lossy(&t.encode_utf16().take(k).collect::<Vec<_>>()) }

// ---------- the project's cut list ----------

struct Cur { id: String, name: String, list: CutList }
fn video_of(o: &Open) -> Option<Value> { o.ed.song().picture.video.clone().filter(Value::is_object) }
fn current(o: &Open) -> Result<Option<Cur>> {
    let Some(v) = video_of(o) else { return Ok(None) };
    if v["code"].as_str() != Some("cut") { return Ok(None); }
    let id = v["id"].as_str().unwrap_or("").to_string();
    let text = o.ed.song().picture.code_text.get(&id).cloned().unwrap_or_default();
    let list = parse_cut(&text).map_err(|e| anyhow!("the picture's cut list doesn't read: {e}"))?;
    Ok(Some(Cur { id, name: v["name"].as_str().unwrap_or("").to_string(), list }))
}
fn need(o: &Open) -> Result<Cur> {
    if let Some(v) = video_of(o) {
        if v["code"].as_str() != Some("cut") { bail!("the picture is {}, not a cut list: togeda video … add <video> on a project with no picture starts one (or file <list.cut>)", v["name"].as_str().unwrap_or("")); }
    }
    current(o)?.ok_or_else(|| anyhow::Error::from(crate::ops_project::CliError("not_found", "the project has no cut list yet: togeda video <project> add <video> starts one".into())))
}
/// Writes the list into the project (one text, the window plays it on the same frame) and its copy into Picture/.
fn store(o: &mut Open, agent: &str, cur: Option<&Cur>, list: &CutList, name: Option<&str>) -> Result<()> {
    let name = name.map(str::to_string).or_else(|| cur.map(|c| c.name.clone())).unwrap_or_else(|| "Cut.cut".into());
    let text = cut_text(list);
    let r = read_code(&name, &text).map_err(|e| anyhow!(e))?;
    let rate = nearest_rate(r.fps, false);
    let rate_t = (rate.fps, rate.df);
    let now = video_of(o);
    let size = utf16_len(&text) as f64;
    match (cur, &now) {
        (Some(c), Some(nw)) if nw["id"].as_str() == Some(c.id.as_str()) => {
            o.ed.set_video_code(&c.id, &text);
            let mut v = nw.clone();
            v["dur"] = Value::from(r.dur); v["w"] = Value::from(r.w); v["h"] = Value::from(r.h); v["size"] = Value::from(size);
            o.ed.update_video(&v);
            o.ed.set_video_rate(rate_t);
            o.ed.set_video_cuts(&c.id, &r.cuts);
        }
        _ => {
            let id = o.ed.new_id();
            let v = serde_json::json!({ "id": id, "name": name, "size": size, "dur": r.dur, "w": r.w, "h": r.h, "tc": 0, "by": agent, "code": "cut" });
            o.ed.set_video_code(&id, &text);
            if now.is_some() { o.ed.add_video_version(&v, Some(rate_t)); } else { o.ed.set_video(Some(&v), Some(rate_t)); }
            if !r.cuts.is_empty() { o.ed.set_video_cuts(&id, &r.cuts); }
        }
    }
    o.ed.doc.commit();
    if !dry() {
        let dest = o.dir.join("Picture").join(&name);
        let before = o.dir.join("Picture").join("Looks").join(format!("before {name}"));
        std::fs::create_dir_all(before.parent().unwrap())?;
        if let Some(c) = cur { std::fs::write(&before, cut_text(&c.list))?; }
        let part = PathBuf::from(format!("{}.part", dest.display()));
        std::fs::create_dir_all(dest.parent().unwrap())?;
        std::fs::write(&part, &text)?;
        std::fs::rename(&part, &dest)?;
    }
    Ok(())
}

// ---------- times and values ----------

fn song_tempo(o: &Open) -> (std::rc::Rc<togeda_project::types::Song>, f64) { let s = o.ed.song(); let at = s.picture.at; (s, at) }
fn frames_of(s: &togeda_project::types::Song, tick: f64) -> f64 { js_round(s.tempo.as_ref().expect("tempo map").frame_at(tick)) }

fn digits_dot(t: &str) -> bool { !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit() || c == b'.') }
/// `^(-?\d+(?:\.\d+)?)s?$`
fn plain_seconds(t: &str) -> Option<f64> {
    let b = t.strip_suffix('s').unwrap_or(t);
    let body = b.strip_prefix('-').unwrap_or(b);
    let ok = match body.split_once('.') { Some((i, f)) => !i.is_empty() && !f.is_empty() && i.bytes().all(|c| c.is_ascii_digit()) && f.bytes().all(|c| c.is_ascii_digit()), None => !body.is_empty() && body.bytes().all(|c| c.is_ascii_digit()) };
    ok.then(|| js_number(b))
}
/// A time as seconds of the picture: "12.5", "12.5s", "bar 9", "bar9.3", "beat 33", "cue <name>".
pub fn time_of(o: &Open, text: &str) -> Result<f64> {
    let t = text.trim().to_lowercase();
    if let Some(x) = plain_seconds(&t) { return Ok(x); }
    let (song, off) = song_tempo(o);
    let map = song.tempo.as_ref().expect("tempo map");
    let word = |p: &str| t.strip_prefix(p).map(|r| r.trim_start());
    if let Some(r) = word("bar").filter(|r| digits_dot(r)) {
        let Some(tick) = crate::view::parse_bars_text(map, r) else { bail!("no bar {r}") };
        return Ok(r3(frames_of(&song, tick) / RATE - off));
    }
    if let Some(r) = word("beat").filter(|r| { let (i, f) = r.split_once('.').map_or((*r, None), |(i, f)| (i, Some(f))); !i.is_empty() && i.bytes().all(|c| c.is_ascii_digit()) && f.is_none_or(|f| !f.is_empty() && f.bytes().all(|c| c.is_ascii_digit())) }) {
        let b = js_number(r) - 1.0;
        let tick = b * map.beat_ticks_at(0.0);
        return Ok(r3(frames_of(&song, tick) / RATE - off));
    }
    if let Some(r) = t.strip_prefix("cue").map(|r| r.trim_start()).filter(|r| !r.is_empty()) {
        let cues = crate::plan::read_plan(&song).map(|p| p.cues).unwrap_or_default();
        let k = r.trim();
        let found = cues.iter().find(|c| c.label.as_deref().unwrap_or("").to_lowercase() == k).or_else(|| if !k.is_empty() && k.bytes().all(|c| c.is_ascii_digit()) { k.parse::<usize>().ok().and_then(|i| i.checked_sub(1)).and_then(|i| cues.get(i)) } else { None });
        let Some(c) = found else {
            let names: Vec<String> = cues.iter().enumerate().map(|(i, x)| x.label.clone().unwrap_or_else(|| (i + 1).to_string())).collect();
            bail!("no cue {r} in the score plan ({})", if names.is_empty() { "it has none: togeda score --cues".to_string() } else { names.join(", ") });
        };
        return Ok(r3(c.at - off));
    }
    bail!("\"{text}\" isn't a time: seconds (12.5), \"bar 9\", \"beat 33\" or \"cue <name>\"")
}

/// A JSON value when `v` reads as one (numbers, [..], {..}, true), else words; times take bars and beats.
fn value_of(o: &Open, k: &str, v: &str) -> Result<J> {
    let time_key = ["from", "to", "at", "t"].contains(&k);
    let t = v.trim();
    let lead = t.to_lowercase();
    if time_key && (lead.starts_with("bar") || lead.starts_with("beat") || lead.starts_with("cue")) { return Ok(n(time_of(o, v)?)); }
    if time_key && t.strip_suffix('s').is_some_and(|b| { let body = b.strip_prefix('-').unwrap_or(b); let ok = match body.split_once('.') { Some((i, f)) => !i.is_empty() && !f.is_empty() && i.bytes().all(|c| c.is_ascii_digit()) && f.bytes().all(|c| c.is_ascii_digit()), None => !body.is_empty() && body.bytes().all(|c| c.is_ascii_digit()) }; ok }) {
        return Ok(n(js_number(&t[..t.len() - 1])));
    }
    Ok(match serde_json::from_str::<Value>(v) { Ok(x) => J::from_value(&x), Err(_) => s(v) })
}
type Pairs = Vec<(String, Option<J>)>;
fn pairs(o: &Open, words: &[String]) -> Result<Pairs> {
    let mut out: Pairs = vec![];
    for w in words {
        let i = w.find('=').filter(|i| *i >= 1).ok_or_else(|| anyhow!("\"{w}\": key=value, like x=0.5 or text=\"Hello\""))?;
        let (k, v) = (&w[..i], &w[i + 1..]);
        let val = if v.is_empty() { None } else { Some(value_of(o, k, v)?) };
        match out.iter().position(|e| e.0 == k) { Some(p) => out[p].1 = val, None => out.push((k.to_string(), val)) }
    }
    Ok(out)
}
fn jdel(o: &mut J, k: &str) { if let J::Obj(a) = o { a.retain(|x| x.0 != k); } }
fn to_number(j: &J) -> f64 {
    match j { J::Num(x) => *x, J::Str(t) => js_number(t), J::Bool(b) => if *b { 1.0 } else { 0.0 }, J::Null => 0.0, _ => f64::NAN }
}
/// Checks a changed list by reading its text back, so every error says which shot or layer and why.
fn checked(list: &CutList) -> Result<CutList> { parse_cut(&list.to_j().compact()).map_err(|e| anyhow!(e)) }
fn index(nn: Option<&str>, len: usize, what: &str) -> Result<usize> {
    let i = nn.map_or(f64::NAN, js_number) - 1.0;
    if i.fract() != 0.0 || !i.is_finite() || i < 0.0 || i >= len as f64 { bail!("no {what} {}: there {}", nn.unwrap_or(""), if len == 1 { "is 1".to_string() } else { format!("are {len}") }); }
    Ok(i as usize)
}
/// `Number(flag)`: a flag with no value is `true`, which is 1.
fn fnum(a: &Args, k: &str) -> Option<f64> { a.flags.get(k).map(|v| v.as_deref().map_or(1.0, js_number)) }
fn fstr(a: &Args, k: &str) -> Option<String> { a.flags.get(k).and_then(|v| v.clone()) }
fn fany(a: &Args, k: &str) -> String { a.str(k).unwrap_or_default() }

// ---------- lines for people and agents ----------

fn kind_of(l: &J) -> &str { jstr(l, "kind").unwrap_or("") }
fn layer_line(l: &J, i: usize) -> String {
    let k = kind_of(l);
    let fx_kinds = || jarr(l, "fx").map(|a| a.iter().map(|f| jstr(f, "kind").unwrap_or("").to_string()).collect::<Vec<_>>().join("+")).unwrap_or_default();
    let what = match k {
        "text" => { let t = jstr(l, "text").unwrap_or(""); let mut o = String::new(); quote(&if utf16_len(t) > 60 { format!("{}…", u16_slice(t, 60)) } else { t.to_string() }, &mut o); o }
        "shape" => jstr(l, "shape").unwrap_or("").to_string(),
        "image" => jstr(l, "src").unwrap_or("").to_string(),
        "box" => format!("{}x{}", num(r3(jnum(l, "w").unwrap_or(0.0))), num(r3(jnum(l, "h").unwrap_or(0.0)))),
        _ => fx_kinds(),
    };
    let mut extra: Vec<String> = vec![];
    if let Some(ks) = jarr(l, "keys").filter(|k| !k.is_empty()) { extra.push(format!("{} key{}", ks.len(), if ks.len() == 1 { "" } else { "s" })); }
    if jarr(l, "fx").is_some_and(|f| !f.is_empty()) && k != "adjust" { extra.push(format!("fx {}", fx_kinds())); }
    if let Some(b) = jstr(l, "blend") { extra.push(format!("blend {b}")); }
    if let Some(m) = l.get("mask") { extra.push(format!("mask {}", jstr(m, "shape").unwrap_or(""))); }
    if let Some(m) = jstr(l, "matte") { extra.push(format!("matte {m}")); }
    if let Some(f) = jarr(l, "follow").filter(|f| !f.is_empty()) { extra.push(format!("follows {}", f.iter().map(|x| format!("{}→{}", jstr(x, "by").unwrap_or(""), jstr(x, "prop").unwrap_or(""))).collect::<Vec<_>>().join(", "))); }
    if k == "text" { if let Some(a) = l.get("anim") { extra.push(format!("by {}", jstr(a, "by").unwrap_or(""))); } }
    format!("layer {}  {k} {what}  {}-{}{}{}", i + 1, sec(jnum(l, "from").unwrap_or(0.0)), sec(jnum(l, "to").unwrap_or(0.0)),
        jstr(l, "name").filter(|x| !x.is_empty()).map_or(String::new(), |x| format!("  \"{x}\"")), if extra.is_empty() { String::new() } else { format!("  ({})", extra.join(", ")) })
}
fn shot_line(p: &Placed) -> String {
    format!("shot {}  {} {}-{} s  plays {}-{}{}{}{}{}{}", p.i + 1, p.shot.src, num(r3(p.src_in)), num(r3(p.src_out)), sec(p.start), sec(p.end),
        if p.xf != 0.0 { format!("  xf {} s", num(p.xf)) } else { String::new() }, if p.speed != 1.0 { format!("  speed {}", num(p.speed)) } else { String::new() },
        if p.fit { "  fit".to_string() } else { String::new() }, if p.zoom.0 != 1.0 || p.zoom.1 != 1.0 { format!("  zoom {}→{}", num(p.zoom.0), num(p.zoom.1)) } else { String::new() },
        p.shot.name.as_ref().filter(|x| !x.is_empty()).map_or(String::new(), |x| format!("  \"{x}\"")))
}
fn show(c: &Cur) -> String {
    let placed = place_shots(&c.list);
    let mut out = vec![format!("{}  {}x{}  {} fps  {}  {} shot{}, {} layer{}{}", c.name, num(c.list.w), num(c.list.h), num(c.list.fps), sec(cut_length(&c.list, &placed)), placed.len(), if placed.len() == 1 { "" } else { "s" }, c.list.layers.len(), if c.list.layers.len() == 1 { "" } else { "s" },
        c.list.env.as_ref().map_or(String::new(), |e| format!(", envelopes {}", e.iter().map(|x| x.0.clone()).collect::<Vec<_>>().join(", "))))];
    out.extend(placed.iter().map(shot_line));
    out.extend(c.list.layers.iter().enumerate().map(|(i, l)| layer_line(l, i)));
    out.join("\n")
}
fn round_i(x: f64) -> f64 { js_round(x) }
/// What is on screen at `t`, in words.
fn describe(c: &Cur, t: f64) -> String {
    let placed = place_shots(&c.list);
    let at = cut_at(&c.list, t, &placed);
    let mut out = vec![format!("at {} of {}", sec(t), sec(cut_length(&c.list, &placed)))];
    if at.shots.is_empty() { out.push("no shot: black".into()); }
    for sh in &at.shots {
        out.push(format!("shot {}: {} at {} s{}{}{}", sh.p.i + 1, sh.p.shot.src, num(r3(sh.src)),
            if sh.opacity < 1.0 { format!(", fading in ({}%)", num(round_i(sh.opacity * 100.0))) } else { String::new() },
            if sh.scale != 1.0 { format!(", zoom {}", num(r3(sh.scale))) } else { String::new() }, if sh.p.fit { ", fit" } else { "" }));
    }
    for l in &at.layers {
        let lj = &c.list.layers[l.i];
        let now = l.now;
        let wh = format!("at {}, {}{}{}, {}% opaque", num(r3(now.x)), num(r3(now.y)), if now.scale != 1.0 { format!(" scale {}", num(r3(now.scale))) } else { String::new() },
            if now.rotation != 0.0 { format!(" turned {}°", num(r3(now.rotation))) } else { String::new() }, num(round_i(now.opacity * 100.0)));
        let line = layer_line(lj, l.i);
        let mut what = line.strip_prefix("layer ").map(|r| { let r = r.trim_start_matches(|c: char| c.is_ascii_digit()); r.strip_prefix("  ").unwrap_or(r).to_string() }).unwrap_or(line.clone());
        if kind_of(lj) == "text" {
            let ps: Vec<Piece> = text_pieces(lj, t - jnum(lj, "from").unwrap_or(0.0)).into_iter().filter(|p| !p.text.trim().is_empty()).collect();
            let shown: Vec<&Piece> = ps.iter().filter(|p| p.in_amt > 0.0 && p.out_amt < 1.0).collect();
            if let Some(a) = lj.get("anim") {
                if shown.len() < ps.len() {
                    let by = jstr(a, "by").unwrap_or("");
                    what.push_str(&format!(", {} of {} {by}s showing: \"{}\"", shown.len(), ps.len(), shown.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(if by == "letter" { "" } else { " " })));
                }
            }
        }
        if kind_of(lj) == "shape" && (now.trim.0 > 0.0 || now.trim.1 < 1.0) { what.push_str(&format!(", drawn {}-{}%", num(round_i(now.trim.0 * 100.0)), num(round_i(now.trim.1 * 100.0)))); }
        out.push(format!("layer {}: {what}, {wh}{}", l.i + 1, if l.matte.is_some() { format!(", through layer {}'s {} matte", l.i, jstr(lj, "matte").unwrap_or("")) } else { String::new() }));
    }
    out.join("\n")
}
fn env_j(e: &Envelope) -> J { obj(vec![("rate", n(e.rate)), ("v", arr(e.v.iter().map(|x| n(*x)).collect()))]) }
/// Every line that differs between two lists, by shot and layer.
fn diff(a: &CutList, b: &CutList) -> String {
    let mut out: Vec<String> = vec![];
    for (k, x, y) in [("w", a.w, b.w), ("h", a.h, b.h), ("fps", a.fps, b.fps)] { if x != y { out.push(format!("{k} {} → {}", num(x), num(y))); } }
    let side = |what: &str, x: &[J], y: &[J], out: &mut Vec<String>| {
        for i in 0..x.len().max(y.len()) {
            match (x.get(i), y.get(i)) {
                (None, Some(q)) => out.push(format!("+ {what} {} {}", i + 1, q.compact())),
                (Some(p), None) => out.push(format!("- {what} {} {}", i + 1, p.compact())),
                (Some(p), Some(q)) => {
                    let (J::Obj(pa), J::Obj(qa)) = (p, q) else { continue };
                    let mut keys: Vec<&String> = pa.iter().map(|e| &e.0).collect();
                    for e in qa { if !keys.contains(&&e.0) { keys.push(&e.0); } }
                    let ch: Vec<String> = keys.into_iter().filter(|k| p.get(k).map(J::compact) != q.get(k).map(J::compact))
                        .map(|k| format!("{k} {} → {}", p.get(k).map_or("(none)".to_string(), J::compact), q.get(k).map_or("(none)".to_string(), J::compact))).collect();
                    if !ch.is_empty() { out.push(format!("~ {what} {}: {}", i + 1, ch.join(", "))); }
                }
                _ => {}
            }
        }
    };
    side("shot", &a.shots, &b.shots, &mut out);
    side("layer", &a.layers, &b.layers, &mut out);
    type Envs<'a> = Vec<&'a (String, Envelope)>;
    let (ea, eb): (Envs, Envs) = (a.env.iter().flatten().collect(), b.env.iter().flatten().collect());
    for (k, e) in &eb {
        match ea.iter().find(|x| x.0 == *k) { None => out.push(format!("+ env {k}")), Some(x) => if env_j(&x.1).compact() != env_j(e).compact() { out.push(format!("~ env {k}")); } }
    }
    for (k, _) in &ea { if !eb.iter().any(|x| x.0 == *k) { out.push(format!("- env {k}")); } }
    if out.is_empty() { "no difference".into() } else { out.join("\n") }
}

// ---------- the Mac's drawing (togeda-picture --cut) ----------

fn repo_root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../..") }
fn inter(weight: &str) -> String { let f = repo_root().join("web/public/fonts").join(format!("Inter-{weight}.ttf")); if f.exists() { f.to_string_lossy().to_string() } else { String::new() } }
fn plan_of(o: &Open, list: &CutList) -> Result<J> {
    let pic = o.dir.join("Picture");
    let placed = place_shots(list);
    cut_plan(list, &|name| { let f = pic.join(name); if f.exists() { Ok(f.to_string_lossy().to_string()) } else { Err(format!("{name} isn't in the project's Picture folder")) } }, &inter("Medium"), &inter("Regular"), &placed).map_err(|e| anyhow!(e))
}
fn tool() -> Option<PathBuf> { picture_bin() }
fn draw(o: &Open, list: &CutList, args: &[String]) -> Result<Value> {
    let exe = tool().ok_or_else(|| anyhow!(NO_PICTURE))?;
    let tmp = std::env::temp_dir().join(format!("togeda-cut-{}-{}.json", std::process::id(), now_ms() as u64));
    std::fs::write(&tmp, plan_of(o, list)?.compact())?;
    let mut a = vec!["--cut".to_string(), tmp.to_string_lossy().to_string()];
    a.extend(args.iter().cloned());
    let raw = run_picture(&exe, &a);
    let _ = std::fs::remove_file(&tmp);
    let v: Value = serde_json::from_str(raw.trim()).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(e) = v.get("error").filter(|e| !e.is_null() && *e != "") { bail!("{}", e.as_str().map_or_else(|| e.to_string(), str::to_string)); }
    Ok(v)
}
fn looks(o: &Open, parts: &[&str]) -> PathBuf { let mut p = o.dir.join("Picture").join("Looks"); for x in parts { p = p.join(x); } p }
fn stamp() -> String { iso(now_ms())[11..19].replace(':', "") }

// ---------- envelopes of the mix ----------

fn envelopes(o: &Open, wav: &str, len: f64) -> Result<Vec<(String, Envelope)>> {
    let path = resolve(wav);
    let b = std::fs::read(&path).map_err(|e| anyhow!("{e}"))?;
    let Some((rate, ch)) = crate::hits::wav_samples(&b) else {
        let ok = b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE";
        if !ok { bail!("{}: not a WAV", path.display()); }
        bail!("{}: isn't read here", path.display());
    };
    let nn = ch[0].len();
    let mut mono = vec![0f32; nn];
    for c in &ch { for i in 0..nn { mono[i] = (mono[i] as f64 + c[i] as f64 / ch.len() as f64) as f32; } }
    let lp = |x: &[f32], hz: f64| -> Vec<f32> { let a = 1.0 - (-2.0 * std::f64::consts::PI * hz / rate).exp(); let mut y = vec![0f32; x.len()]; let mut sv = 0f64; for i in 0..x.len() { sv += a * (x[i] as f64 - sv); y[i] = sv as f32; } y };
    let (low, l250, l2k, l4k) = (lp(&mono, 150.0), lp(&mono, 250.0), lp(&mono, 2000.0), lp(&mono, 4000.0));
    let mut mid = vec![0f32; nn];
    let mut high = vec![0f32; nn];
    for i in 0..nn { mid[i] = l2k[i] - l250[i]; high[i] = mono[i] - l4k[i]; }
    let r = 30.0f64;
    let off = o.ed.song().picture.at;
    let count = 1usize.max((len * r).ceil() as usize);
    let rms = |x: &[f32]| -> Vec<f64> {
        let mut v = vec![];
        for k in 0..count {
            let a = ((k as f64 / r + off) * rate).floor();
            let b = (nn as f64).min(a + (rate / r).floor());
            let mut sm = 0f64;
            let mut i = a.max(0.0);
            while i < b { let xv = x[i as usize] as f64; sm += xv * xv; i += 1.0; }
            v.push(if b > a { (sm / (b - a)).sqrt() } else { 0.0 });
        }
        v
    };
    let db = |v: Vec<f64>| -> Vec<f64> { v.into_iter().map(|x| ((20.0 * (x + 1e-9).log10() + 50.0) / 50.0).clamp(0.0, 1.0)).collect() };
    let norm = |v: Vec<f64>| -> Vec<f64> { let top = v.iter().cloned().fold(1e-9, f64::max); v.into_iter().map(|x| x / top).collect() };
    let rd = |v: Vec<f64>| -> Vec<f64> { v.into_iter().map(|x| js_round(x * 1000.0) / 1000.0).collect() };
    let e = |v: Vec<f64>| Envelope { rate: r, v };
    Ok(vec![("loudness".into(), e(rd(db(rms(&mono))))), ("low".into(), e(rd(norm(rms(&low))))), ("mid".into(), e(rd(norm(rms(&mid))))), ("high".into(), e(rd(norm(rms(&high)))))])
}

// ---------- checks ----------

fn lum(hex: Option<&str>, fallback: f64) -> f64 {
    let Some(hex) = hex.filter(|h| !h.is_empty()) else { return fallback };
    let h = hex.replacen('#', "", 1);
    let f: String = if h.chars().count() <= 4 { h.chars().flat_map(|c| [c, c]).collect() } else { h };
    let ch = |i: usize| { let x = f.get(i..i + 2).and_then(|t| u8::from_str_radix(t, 16).ok()).map_or(f64::NAN, |v| v as f64 / 255.0); if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } };
    0.2126 * ch(0) + 0.7152 * ch(2) + 0.0722 * ch(4)
}
fn ratio(a: f64, b: f64) -> f64 { (a.max(b) + 0.05) / (a.min(b) + 0.05) }

fn check(o: &Open, c: &Cur, out: &mut Vec<String>) -> Result<()> {
    let list = &c.list;
    let placed = place_shots(list);
    let len = cut_length(list, &placed);
    let fd = 1.0 / list.fps;
    for (i, l) in list.layers.iter().enumerate() {
        if kind_of(l) != "text" { continue; }
        let text = jstr(l, "text").unwrap_or("");
        let lines: Vec<&str> = text.split('\n').collect();
        let size = jnum(l, "size").unwrap_or(0.06);
        let (from, to) = (jnum(l, "from").unwrap_or(0.0), jnum(l, "to").unwrap_or(0.0));
        let mid = from + (to - from) / 2.0;
        let at = cut_at(list, mid, &placed);
        let now = at.layers.iter().find(|x| x.i == i);
        let x = now.map(|v| v.now.x).or(jnum(l, "x")).unwrap_or(0.5);
        let y = now.map(|v| v.now.y).or(jnum(l, "y")).unwrap_or(0.85);
        let sc = now.map_or(1.0, |v| v.now.scale);
        let maxlen = lines.iter().map(|s| utf16_len(s)).max().unwrap_or(0) as f64;
        let w = maxlen * size * 0.55 * sc * (list.h / list.w);
        let h = lines.len() as f64 * size * 1.25 * sc;
        let x0 = match jstr(l, "align") { Some("left") => x, Some("right") => x - w, _ => x - w / 2.0 };
        let y0 = y - h / 2.0;
        if x0 < 0.0 || y0 < 0.0 || x0 + w > 1.0 || y0 + h > 1.0 { out.push(format!("layer {}: the text runs off the frame (about {}-{} wide, {}-{} high)", i + 1, num(r3(x0)), num(r3(x0 + w)), num(r3(y0)), num(r3(y0 + h)))); }
        else if x0 < 0.05 || y0 < 0.05 || x0 + w > 0.95 || y0 + h > 0.95 { out.push(format!("layer {}: the text is outside title safe (5% from each edge)", i + 1)); }
        if size * sc * list.h < 0.025 * 1080.0 * (list.h / 1080.0) { out.push(format!("layer {}: the text is small ({} px of {}); 0.025 or more reads on a phone", i + 1, num(js_round(size * sc * list.h)), num(list.h))); }
        if let Some(bx) = jstr(l, "box") {
            let r = ratio(lum(jstr(l, "color"), 1.0), lum(Some(&u16_slice(bx, 7)), 0.0));
            if r < 4.5 { out.push(format!("layer {}: the text on its box is hard to read (contrast {}:1, 4.5:1 or more)", i + 1, to_fixed(r, 1))); }
        }
        let words = text.chars().fold((1usize, false), |(k, ws), ch| { let w2 = ch.is_whitespace(); (if w2 && !ws { k + 1 } else { k }, w2) }).0;
        if to - from < 1.2f64.max(words as f64 * 0.25) { out.push(format!("layer {}: on screen {} s, short for {} words", i + 1, num(r3(to - from)), words)); }
    }
    let pic = o.dir.join("Picture");
    let mut missing = false;
    for p in &placed {
        if !p.shot.src.is_empty() && !pic.join(&p.shot.src).exists() { missing = true; out.push(format!("shot {}: {} is missing from Picture/", p.i + 1, p.shot.src)); }
    }
    for (k, b) in placed.iter().enumerate() {
        for a in &placed[..k] {
            let over = a.end.min(b.end) - a.start.max(b.start);
            if over > b.xf.max(a.xf) + 0.5 * fd { out.push(format!("shots {} and {} overlap for {} s ({} s-{} s)", a.i + 1, b.i + 1, num(r3(over)), num(r3(a.start.max(b.start))), num(r3(a.end.min(b.end))))); }
        }
    }
    if placed.is_empty() { return Ok(()); }
    if tool().is_none() { out.push("(black frames, flashes and text on the picture not checked: togeda-picture runs on a Mac)".into()); return Ok(()); }
    if missing { out.push("(black frames, flashes and text on the picture not checked: a shot's file is missing)".into()); return Ok(()); }
    let mut at: Vec<f64> = vec![];
    let mut t = fd;
    while t < len { at.push(r3(t)); t += 0.5f64.max(len / 400.0); }
    for p in &placed { for t in [p.start - fd, p.start + fd] { if t > 0.0 && t < len { at.push(r3(t)); } } }
    let texts: Vec<(usize, &J)> = list.layers.iter().enumerate().filter(|(_, l)| kind_of(l) == "text" && l.get("box").is_none()).collect();
    let mid_of = |l: &J| { let (f, t) = (jnum(l, "from").unwrap_or(0.0), jnum(l, "to").unwrap_or(0.0)); r3(f + (t - f) / 2.0) };
    for (_, l) in &texts { at.push(mid_of(l)); }
    let mut when: Vec<f64> = vec![];
    for t in at { if !when.contains(&t) { when.push(t); } }
    when.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let v = draw(o, list, &["--luma".to_string(), when.iter().map(|t| num(*t)).collect::<Vec<_>>().join(",")])?;
    let nums = |k: &str| -> Vec<Option<f64>> { v.get(k).and_then(Value::as_array).map(|a| a.iter().map(Value::as_f64).collect()).unwrap_or_default() };
    let (frame, shots) = (nums("frame"), nums("shots"));
    let mut black: Option<f64> = None;
    for (k, t) in when.iter().enumerate() {
        let (sk, fk) = (shots.get(k).copied().flatten(), frame.get(k).copied().flatten());
        if sk.is_some_and(|x| x < 0.02) && fk.is_some_and(|x| x < 0.03) { if black.is_none() { black = Some(*t); } }
        else if let Some(b) = black { out.push(format!("black from {} to {}", sec(b), sec(*t))); black = None; }
        if k > 0 && t - when[k - 1] <= 2.0 * fd + 1e-6 {
            if let (Some(a), Some(b)) = (frame.get(k - 1).copied().flatten(), fk) { if (b - a).abs() > 0.45 { out.push(format!("a flash at {} (brightness {} → {})", sec(*t), num(r3(a)), num(r3(b)))); } }
        }
    }
    if let Some(b) = black {
        let lastp = placed.last().unwrap();
        out.push(format!("black from {} to the end{}", sec(b), if b >= lastp.end - 2.0 * fd { format!(" (layers run on past the last shot, which ends at {})", sec(lastp.end)) } else { String::new() }));
    }
    for (i, l) in &texts {
        let k = when.iter().position(|t| *t == mid_of(l));
        let back = k.and_then(|k| shots.get(k).copied().flatten()).unwrap_or(0.5);
        let r = ratio(lum(jstr(l, "color"), 1.0), back * back);
        if r < 3.0 { out.push(format!("layer {}: the text has no box and the picture under it is about as bright (contrast {}:1): give it a box or a darker grade", i + 1, to_fixed(r, 1))); }
    }
    Ok(())
}
/// Cuts more than a frame off the project's beats.
fn off_beat(o: &Open, list: &CutList, out: &mut Vec<String>) {
    let (song, off) = song_tempo(o);
    let map = song.tempo.as_ref().expect("tempo map");
    let fd = 1.0 / list.fps;
    for p in place_shots(list).iter().skip(1) {
        let frames = (p.start + off) * RATE;
        let tick = map.tick_at(frames);
        let bt = map.beat_ticks_at(tick);
        let near = js_round(tick / bt) * bt;
        let d = (frames - js_round(map.frame_at(near))) / RATE;
        if d.abs() > fd { out.push(format!("the cut to shot {} at {} is {} s {} the beat at bar {}", p.i + 1, sec(p.start), num(r3(d.abs())), if d > 0.0 { "after" } else { "before" }, crate::view::bars_text(map, near))); }
    }
}

// ---------- the music's grid ----------

#[derive(Clone, Copy, PartialEq)]
enum Grid { Bar, Beat, Half, Cue }
fn grid_by(t: &str) -> Option<Grid> { Some(match t { "bar" => Grid::Bar, "beat" => Grid::Beat, "half" => Grid::Half, "cue" => Grid::Cue, _ => return None }) }
struct GPoint { t: f64, name: String }
fn grid_of(o: &Open, by: Grid, len: f64) -> Vec<GPoint> {
    let (song, off) = song_tempo(o);
    let map = song.tempo.as_ref().expect("tempo map");
    if by == Grid::Cue {
        return crate::plan::read_plan(&song).map(|p| p.cues).unwrap_or_default().iter().enumerate()
            .map(|(i, c)| GPoint { t: r3(c.at - off), name: format!("cue {}", c.label.clone().unwrap_or_else(|| (i + 1).to_string())) }).filter(|x| x.t >= 0.0 && x.t <= len + 1.0).collect();
    }
    let end = map.tick_at((len + off + 4.0) * RATE);
    let mut out = vec![];
    let mut tick = 0.0;
    let mut k = 0;
    while tick <= end && k < 20000 {
        let t = r3(js_round(map.frame_at(tick)) / RATE - off);
        if t >= -1e-6 { out.push(GPoint { t: t.max(0.0), name: format!("bar {}", crate::view::bars_text(map, tick)) }); }
        tick += match by { Grid::Bar => map.ticks_per_bar_at(tick), Grid::Beat => map.beat_ticks_at(tick), _ => map.beat_ticks_at(tick) / 2.0 };
        k += 1;
    }
    out
}
fn nearest(g: &[GPoint], t: f64) -> &GPoint { let mut a = &g[0]; for b in g { if (b.t - t).abs() < (a.t - t).abs() { a = b; } } a }

fn set_num(j: &mut J, k: &str, v: f64) { jset(j, k, n(v)); }
fn snap(o: &Open, list: &mut CutList, by: Grid, what: &str, max: f64) -> Result<Vec<String>> {
    let g = grid_of(o, by, cut_length(list, &place_shots(list)) + 2.0);
    if g.is_empty() { bail!("{}", if by == Grid::Cue { "no cues in the score plan (togeda score --cues …)" } else { "no grid" }); }
    let mut lines = vec![];
    let near = |t: f64| { let x = nearest(&g, t); if (x.t - t).abs() <= max && (x.t - t).abs() > 1e-4 { Some((x.t, x.name.clone())) } else { None } };
    if what == "cuts" || what == "all" {
        for i in 1..list.shots.len() {
            let placed = place_shots(list);
            let (Some(p), Some(prev)) = (placed.iter().find(|x| x.i == i), placed.iter().find(|x| x.i == i - 1)) else { continue };
            let Some(to) = near(p.start) else { continue };
            let ps = shot_of(&list.shots[i - 1]);
            let out = r3(ps.in_ + (to.0 + p.xf - prev.start) * prev.speed);
            if out <= ps.in_ + 0.04 { continue; }
            set_num(&mut list.shots[i], "at", to.0);
            if out != ps.out { set_num(&mut list.shots[i - 1], "out", out); }
            lines.push(format!("cut to shot {}: {} → {} ({}); shot {} now ends at {} s of {}", i + 1, sec(p.start), sec(to.0), to.1, i, num(r3(out)), ps.src));
        }
    }
    if what == "layers" || what == "all" {
        for (i, l) in list.layers.iter_mut().enumerate() {
            let (lf, lt) = (jnum(l, "from").unwrap_or(0.0), jnum(l, "to").unwrap_or(0.0));
            let (a, b) = (near(lf), near(lt));
            let from = a.as_ref().map_or(lf, |x| x.0);
            let to = match &b { Some(x) if x.0 > from => x.0, _ => lt };
            if from != lf || to != lt {
                lines.push(format!("layer {}: {}-{} → {}-{}{}", i + 1, sec(lf), sec(lt), sec(from), sec(to), a.as_ref().map_or(String::new(), |x| format!(" ({})", x.1))));
                set_num(l, "from", from); set_num(l, "to", to);
            }
        }
    }
    if what == "keys" || what == "all" {
        for (i, l) in list.layers.iter_mut().enumerate() {
            let lf = jnum(l, "from").unwrap_or(0.0);
            let Some(J::Arr(ks)) = l.get("keys").cloned() else { continue };
            let mut ks = ks;
            for j in 0..ks.len() {
                let kt = jnum(&ks[j], "t").unwrap_or(0.0);
                let Some(x) = near(lf + kt) else { continue };
                let t = r3(x.0 - lf);
                if t < 0.0 || (j > 0 && t <= jnum(&ks[j - 1], "t").unwrap_or(0.0) + 1e-3) || (j + 1 < ks.len() && t >= jnum(&ks[j + 1], "t").unwrap_or(0.0) - 1e-3) { continue; }
                lines.push(format!("layer {} key {} → {} ({})", i + 1, sec(kt), sec(t), x.1));
                set_num(&mut ks[j], "t", t);
            }
            ks.sort_by(|a, b| jnum(a, "t").partial_cmp(&jnum(b, "t")).unwrap_or(std::cmp::Ordering::Equal));
            jset(l, "keys", J::Arr(ks));
        }
    }
    Ok(lines)
}

// ---------- shots in raw footage ----------

struct Found { start: f64, end: f64, bright: f64, motion: f64, still: String }
fn shots_of(o: &Open, file: &Path) -> Result<Vec<Found>> {
    let st = std::fs::metadata(file)?;
    let mt = st.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    let key = format!("{}:{}", st.len(), num(js_round(mt)));
    let name = basename(file);
    let kept = looks(o, &["shots", &format!("{name}.json")]);
    if let Ok(t) = std::fs::read_to_string(&kept) {
        if let Ok(k) = serde_json::from_str::<Value>(&t) {
            if k["key"].as_str() == Some(key.as_str()) {
                if let Some(a) = k["shots"].as_array() {
                    return Ok(a.iter().map(|x| Found { start: x["start"].as_f64().unwrap_or(0.0), end: x["end"].as_f64().unwrap_or(0.0), bright: x["bright"].as_f64().unwrap_or(0.0), motion: x["motion"].as_f64().unwrap_or(0.0), still: x["still"].as_str().unwrap_or("").to_string() }).collect());
                }
            }
        }
    }
    let exe = tool().ok_or_else(|| anyhow!(NO_PICTURE))?;
    let stem_name = match name.rfind('.') { Some(i) if i > 0 || name.starts_with('.') => name[..i].to_string(), _ => name.clone() };
    let dir = looks(o, &["shots", &stem_name]);
    std::fs::create_dir_all(&dir)?;
    let prints = std::env::temp_dir().join(format!("togeda-shots-{}.prints", std::process::id()));
    let raw = run_picture(&exe, &[file.to_string_lossy().to_string(), "--frames".into(), dir.to_string_lossy().to_string(), "--prints".into(), prints.to_string_lossy().to_string()]);
    let v: Value = serde_json::from_str(raw.trim()).unwrap_or_else(|_| serde_json::json!({}));
    let res = (|| -> Result<Vec<Found>> {
        if let Some(e) = v.get("error").filter(|e| !e.is_null() && *e != "") { bail!("{name}: {}", e.as_str().unwrap_or("")); }
        let buf = std::fs::read(&prints)?;
        let rec = 8 + 144;
        let cnt = buf.len() / rec;
        let at = |i: usize| f64::from_le_bytes(buf[i * rec..i * rec + 8].try_into().unwrap());
        let px = |i: usize, k: usize| buf[i * rec + 8 + k] as f64;
        let mut bounds = vec![0.0];
        bounds.extend(v["cuts"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default());
        bounds.push(v["dur"].as_f64().unwrap_or(f64::NAN));
        let frames: Vec<String> = v["frames"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let mut shots = vec![];
        for sidx in 0..bounds.len() - 1 {
            let (mut b, mut mo, mut c, mut pairs) = (0.0, 0.0, 0.0, 0.0);
            for i in 0..cnt {
                let t = at(i);
                if t < bounds[sidx] || t >= bounds[sidx + 1] { continue; }
                let (mut sum, mut df) = (0.0, 0.0);
                for k in 0..144 { sum += px(i, k); if i > 0 && at(i - 1) >= bounds[sidx] { df += (px(i, k) - px(i - 1, k)).abs(); } }
                b += sum / 144.0 / 255.0; c += 1.0;
                if i > 0 && at(i - 1) >= bounds[sidx] { mo += df / 144.0 / 255.0; pairs += 1.0; }
            }
            shots.push(Found { start: r3(bounds[sidx]), end: r3(bounds[sidx + 1]), bright: r3(if c > 0.0 { b / c } else { 0.0 }), motion: r3(if pairs > 0.0 { mo / pairs } else { 0.0 }), still: frames.get(sidx).cloned().unwrap_or_default() });
        }
        std::fs::create_dir_all(kept.parent().unwrap())?;
        let j = obj(vec![("key", s(&key)), ("shots", arr(shots.iter().map(|x| obj(vec![("start", n(x.start)), ("end", n(x.end)), ("bright", n(x.bright)), ("motion", n(x.motion)), ("still", s(&x.still))])).collect()))]);
        std::fs::write(&kept, j.compact())?;
        Ok(shots)
    })();
    let _ = std::fs::remove_file(&prints);
    res
}
fn moves(m: f64) -> &'static str { if m < 0.008 { "still" } else if m < 0.03 { "moving" } else { "fast" } }

// ---------- what's at a spot ----------

fn box_of(list: &CutList, l: &J, now: &LayerNow) -> [f64; 4] {
    let (sc, x, y, a) = (now.scale, now.x, now.y, list.w / list.h);
    match kind_of(l) {
        "adjust" => [0.0, 0.0, 1.0, 1.0],
        "text" => {
            let text = jstr(l, "text").unwrap_or("");
            let lines: Vec<&str> = text.split('\n').collect();
            let size = jnum(l, "size").unwrap_or(0.06) * sc;
            let w = lines.iter().map(|q| utf16_len(q)).max().unwrap_or(0) as f64 * size * 0.55 / a;
            let h = lines.len() as f64 * size * 1.25;
            let pad = if l.get("box").is_some() { size / 3.0 } else { 0.0 };
            let x0 = match jstr(l, "align") { Some("left") => x, Some("right") => x - w, _ => x - w / 2.0 };
            [x0 - pad / a, y - h / 2.0 - pad, x0 + w + pad / a, y + h / 2.0 + pad]
        }
        "box" => { let (ax, ay) = pair_default(l, "anchor", (0.0, 0.0)); let (w, h) = (jnum(l, "w").unwrap_or(0.0) * sc, jnum(l, "h").unwrap_or(0.0) * sc); [x - ax * w, y - ay * h, x - ax * w + w, y - ay * h + h] }
        "image" => { let (ax, ay) = pair_default(l, "anchor", (0.5, 0.5)); let w = jnum(l, "w").unwrap_or(0.0) * sc; let h = w * a * 0.6; [x - ax * w, y - ay * h, x - ax * w + w, y - ay * h + h] }
        _ => {
            let pts: Vec<f64> = shape_lines(l, 1.0, 1.0).into_iter().flat_map(|q| q.0).collect();
            let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            let mut i = 0;
            while i + 1 < pts.len() { x0 = x0.min(pts[i]); x1 = x1.max(pts[i]); y0 = y0.min(pts[i + 1]); y1 = y1.max(pts[i + 1]); i += 2; }
            if !x0.is_finite() { return [x, y, x, y]; }
            [x + x0 * sc, y + y0 * sc, x + x1 * sc, y + y1 * sc]
        }
    }
}
fn pair_default(l: &J, k: &str, d: (f64, f64)) -> (f64, f64) { match jarr(l, k) { Some(a) if a.len() == 2 => match (&a[0], &a[1]) { (J::Num(x), J::Num(y)) => (*x, *y), _ => d }, _ => d } }
/// What the picture shows at a point or box of its frame at `t`: the layers over it, topmost first, then the shot.
pub fn under(list: &CutList, t: f64, x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    let placed = place_shots(list);
    let at = cut_at(list, t, &placed);
    let mut out = vec![];
    for l in at.layers.iter().rev() {
        let lj = &list.layers[l.i];
        let [x0, y0, x1, y1] = box_of(list, lj, &l.now);
        if x + w < x0 || x > x1 || y + h < y0 || y > y1 { continue; }
        out.push(format!("{}, drawn about {}-{} across, {}-{} down", layer_line(lj, l.i), num(r3(x0)), num(r3(x1)), num(r3(y0)), num(r3(y1))));
    }
    out.push(match at.shots.last() { Some(sh) => format!("shot {}: {} at {} s of the file", sh.p.i + 1, sh.p.shot.src, num(r3(sh.src))), None => "no shot: black".into() });
    out
}
// ---------- the command ----------

fn text(t: String) -> Result<Out> { Ok(Out::Text(t)) }

pub fn video(o: &mut Open, a: &Args) -> Result<Out> {
    let agent = o.agent.clone();
    let sub = a.pos.first().cloned().unwrap_or_else(|| "show".into());
    let args: Vec<String> = a.pos.iter().skip(1).cloned().collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    let read = |o: &mut Open| { o.read_only = true; };
    if sub == "show" { read(o); return text(match current(o)? { Some(c) => show(&c), None => "no cut list yet: togeda video <project> add <video> starts one".into() }); }
    if sub == "schema" { read(o); return text(include_str!("data/schema_video.json").trim_end_matches('\n').to_string()); }
    if sub == "file" {
        let p = arg(0).map(str::to_string).or_else(|| fstr(a, "file")).unwrap_or_default();
        if p.is_empty() || !resolve(&p).exists() { return Err(crate::util::usage("usage: togeda video <project> file <list.cut>")); }
        let list = parse_cut(&std::fs::read_to_string(resolve(&p))?).map_err(|e| anyhow!(e))?;
        let cur = current(o)?;
        let name = cur.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| if p.to_lowercase().ends_with(".cut") { basename(Path::new(&p)) } else { "Cut.cut".into() });
        store(o, &agent, cur.as_ref(), &list, Some(&name))?;
        return text(show(&need(o)?));
    }
    if sub == "add" {
        let src = arg(0).map(resolve).unwrap_or_default();
        let src_s = src.to_string_lossy().to_string();
        if arg(0).is_none() || !src.exists() || !is_video(&src_s) { return Err(crate::util::usage("usage: togeda video <project> add <video.mov|mp4> [--in s] [--out s] [--at t] [--xf s]")); }
        let name = basename(&src);
        let dest = o.dir.join("Picture").join(&name);
        let cur = current(o)?;
        if video_of(o).is_some() && cur.is_none() { need(o)?; }
        let mut list = cur.as_ref().map_or(CutList { w: 1920.0, h: 1080.0, fps: 25.0, shots: vec![], layers: vec![], env: None }, |c| c.list.clone());
        let exe = tool();
        let mut dur = f64::INFINITY;
        if let Some(exe) = &exe {
            let raw = run_picture(exe, &[src_s.clone(), "--no-cuts".into()]);
            if let Ok(v) = serde_json::from_str::<Value>(raw.trim()) {
                if let Some(d) = v["dur"].as_f64().filter(|d| *d != 0.0) { dur = d; }
                if cur.is_none() {
                    if let (Some(w), Some(h)) = (v["w"].as_f64().filter(|x| *x != 0.0), v["h"].as_f64().filter(|x| *x != 0.0)) {
                        list.w = w - (w % 2.0); list.h = h - (h % 2.0);
                        list.fps = 120f64.min(10f64.max(js_round(v["fps"].as_f64().unwrap_or(f64::NAN) * 1000.0) / 1000.0));
                    }
                }
            }
        }
        let in_s = fnum(a, "in").unwrap_or(0.0);
        let out_s = fnum(a, "out").unwrap_or(if dur.is_finite() { dur } else { in_s + 5.0 });
        let mut shot = vec![("src".to_string(), s(&name)), ("in".to_string(), n(in_s)), ("out".to_string(), n(out_s.min(dur)))];
        if a.has("at") { shot.push(("at".into(), n(time_of(o, &fany(a, "at"))?))); }
        if a.has("xf") { shot.push(("xf".into(), n(fnum(a, "xf").unwrap()))); }
        if a.has("speed") { shot.push(("speed".into(), n(fnum(a, "speed").unwrap()))); }
        if a.flags.get("fit").is_some_and(|v| v.as_deref() != Some("")) { shot.push(("fit".into(), s("fit"))); }
        if let Some(z) = fstr(a, "zoom") { shot.push(("zoom".into(), arr(z.split(',').map(|x| n(js_number(x))).collect()))); }
        if let Some(nm) = fstr(a, "name") { shot.push(("name".into(), s(nm))); }
        let mut next = list.clone();
        next.shots.push(J::Obj(shot));
        let next = checked(&next)?;
        // (copied only once nothing can refuse the add)
        if !dry() && resolve(&src_s) != resolve(&dest.to_string_lossy()) && !(dest.exists() && std::fs::metadata(&dest)?.len() == std::fs::metadata(&src)?.len()) {
            std::fs::create_dir_all(dest.parent().unwrap())?;
            let part = PathBuf::from(format!("{}.part", dest.display()));
            std::fs::copy(&src, &part)?;
            std::fs::rename(&part, &dest)?;
        }
        store(o, &agent, cur.as_ref(), &next, None)?;
        let mut proxy = String::new();
        if let (Some(exe), false) = (&exe, dry()) {
            let stem_name = match name.rfind('.') { Some(i) => name[..i].to_string(), None => name.clone() };
            let p = o.dir.join("Picture").join("Proxies").join(format!("{stem_name}.mp4"));
            if !p.exists() {
                std::fs::create_dir_all(p.parent().unwrap())?;
                let ok = std::process::Command::new(exe).args(["--proxy", &dest.to_string_lossy(), &p.to_string_lossy()]).stdout(std::process::Stdio::piped()).output().is_ok_and(|r| r.status.success());
                proxy = if ok { "  (proxy made)".into() } else { "  (no proxy: the window plays the file)".into() };
            }
        }
        return text(format!("{}{proxy}", show(&need(o)?)));
    }
    if sub == "shots" {
        read(o);
        let files: Vec<PathBuf> = if !args.is_empty() { args.iter().map(|x| resolve(x)).collect() } else {
            let pic = o.dir.join("Picture");
            let mut v: Vec<String> = std::fs::read_dir(&pic).map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| is_video(n) && !n.starts_with('.')).collect()).unwrap_or_default();
            v.sort();
            v.into_iter().map(|n| pic.join(n)).collect()
        };
        if files.is_empty() { bail!("no videos in the project's Picture folder: togeda video <project> shots <video>…"); }
        let min = fnum(a, "min").unwrap_or(0.0);
        let mut out: Vec<String> = vec![];
        for file in &files {
            if !file.exists() { bail!("no {}", file.display()); }
            let found: Vec<Found> = shots_of(o, file)?.into_iter().filter(|x| x.end - x.start >= min).collect();
            out.push(format!("{}: {} shot{}", basename(file), found.len(), if found.len() == 1 { "" } else { "s" }));
            for (k, x) in found.iter().enumerate() {
                out.push(format!("  shot {}  {}-{} s ({} s)  brightness {}  {}{}", k + 1, to_fixed(x.start, 2), to_fixed(x.end, 2), to_fixed(x.end - x.start, 1), to_fixed(x.bright, 2), moves(x.motion), if x.still.is_empty() { String::new() } else { format!("  {}", x.still) }));
            }
        }
        out.push("add one: togeda video <project> add <video> --in <start> --out <end>".into());
        return text(out.join("\n"));
    }
    let c = need(o)?;
    let mut list = c.list.clone();
    if sub == "set" || sub == "remove" || sub == "move" {
        let what = arg(0).unwrap_or("");
        if what != "shot" && what != "layer" { return Err(crate::util::usage(format!("usage: togeda video <project> {sub} shot|layer <n> …"))); }
        let arr_ = if what == "shot" { &mut list.shots } else { &mut list.layers };
        let i = index(arg(1), arr_.len(), what)?;
        if sub == "remove" { arr_.remove(i); }
        else if sub == "move" { let to = index(arg(2), arr_.len(), what)?; let x = arr_.remove(i); arr_.insert(to, x); }
        else {
            let kv = pairs(o, &args[2.min(args.len())..])?;
            if kv.is_empty() { return Err(crate::util::usage("set: key=value, like x=0.5 or in=3.2")); }
            let mut next = arr_[i].clone();
            for (k, v) in &kv { match v { Some(v) => jset(&mut next, k, v.clone()), None => jdel(&mut next, k) } }
            arr_[i] = next;
        }
        let nxt = checked(&list)?;
        store(o, &agent, Some(&c), &nxt, None)?;
        return text(show(&need(o)?));
    }
    if sub == "layer" || sub == "title" {
        let mut kv: Pairs = if sub == "title" { vec![("kind".into(), Some(s("text"))), ("text".into(), arg(0).map(s))] } else { vec![("kind".into(), arg(0).map(s))] };
        for (k, v) in pairs(o, &args[1.min(args.len())..])? { match kv.iter().position(|e| e.0 == k) { Some(p) => kv[p].1 = v, None => kv.push((k, v)) } }
        if sub == "title" && arg(0).is_none_or(str::is_empty) { return Err(crate::util::usage("usage: togeda video <project> title \"<words>\" --from t --to t")); }
        let put = |kv: &mut Pairs, k: &str, v: J| match kv.iter().position(|e| e.0 == k) { Some(p) => kv[p].1 = Some(v), None => kv.push((k.to_string(), Some(v))) };
        if a.has("from") { let t = time_of(o, &fany(a, "from"))?; put(&mut kv, "from", n(t)); }
        if a.has("to") { let t = time_of(o, &fany(a, "to"))?; put(&mut kv, "to", n(t)); }
        let get = |kv: &Pairs, k: &str| kv.iter().find(|e| e.0 == k).and_then(|e| e.1.clone());
        if get(&kv, "from").is_none() { put(&mut kv, "from", n(0.0)); }
        if get(&kv, "to").is_none() { let f = to_number(&get(&kv, "from").unwrap()); put(&mut kv, "to", n((f + 3.0).max(0.0))); }
        list.layers.push(J::Obj(kv.into_iter().filter_map(|(k, v)| v.map(|v| (k, v))).collect()));
        if a.has("at") { let to = index(Some(&fany(a, "at")), list.layers.len(), "layer")?; let x = list.layers.pop().unwrap(); list.layers.insert(to, x); }
        let nxt = checked(&list)?;
        store(o, &agent, Some(&c), &nxt, None)?;
        return text(show(&need(o)?));
    }
    if sub == "key" {
        let i = index(arg(0), list.layers.len(), "layer")?;
        let kv = pairs(o, &args[1.min(args.len())..])?;
        let tv = kv.iter().find(|e| e.0 == "t").and_then(|e| e.1.clone());
        let Some(tv) = tv else { return Err(crate::util::usage("key: t=<seconds from the layer's start> and the values, like t=0 opacity=0 then t=0.5 opacity=1")) };
        for (k, _) in &kv { if k != "t" && k != "ease" && !KEY_PROPS.contains(&k.as_str()) { return Err(crate::util::usage(format!("key: {k} isn't keyable ({})", KEY_PROPS.join(", ")))); } }
        let tn = to_number(&tv);
        let l = &mut list.layers[i];
        let old_keys: Vec<J> = jarr(l, "keys").cloned().unwrap_or_default();
        let mut keys: Vec<J> = old_keys.iter().filter(|k| (jnum(k, "t").unwrap_or(f64::NAN) - tn).abs() > 1e-6).cloned().collect();
        let old = old_keys.iter().find(|k| (jnum(k, "t").unwrap_or(f64::NAN) - tn).abs() <= 1e-6).cloned();
        let mut nk = old.unwrap_or(J::Obj(vec![]));
        for (k, v) in &kv { match v { Some(v) => jset(&mut nk, k, v.clone()), None => jdel(&mut nk, k) } }
        keys.push(nk);
        keys.sort_by(|x, y| jnum(x, "t").partial_cmp(&jnum(y, "t")).unwrap_or(std::cmp::Ordering::Equal));
        jset(l, "keys", J::Arr(keys));
        let nxt = checked(&list)?;
        store(o, &agent, Some(&c), &nxt, None)?;
        return text(show(&need(o)?));
    }
    if sub == "env" || sub == "follow" {
        let mix = fstr(a, "mix").unwrap_or_default();
        if sub == "env" || (!mix.is_empty() && list.env_of(arg(2).unwrap_or("undefined")).is_none()) {
            if mix.is_empty() { bail!("{sub}: --mix <wav>, a bounce of the whole project (togeda bounce)"); }
            let new = envelopes(o, &mix, cut_length(&list, &place_shots(&list)))?;
            let mut env = list.env.take().unwrap_or_default();
            for (k, v) in new { match env.iter().position(|e| e.0 == k) { Some(p) => env[p].1 = v, None => env.push((k, v)) } }
            list.env = Some(env);
        }
        if sub == "follow" {
            let i = index(arg(0), list.layers.len(), "layer")?;
            let (prop, by, amount) = (arg(1).unwrap_or(""), arg(2).unwrap_or(""), arg(3).map_or(f64::NAN, js_number));
            if arg(1).is_none() || !KEY_PROPS.contains(&prop) || by.is_empty() || !amount.is_finite() { return Err(crate::util::usage(format!("usage: togeda video <project> follow <layer> <{}> <loudness|low|mid|high> <amount> [--mix <wav>]", KEY_PROPS.join("|")))); }
            if list.env_of(by).is_none() { bail!("no envelope {by} yet: --mix <wav> makes loudness, low, mid and high"); }
            let l = &mut list.layers[i];
            let mut f: Vec<J> = jarr(l, "follow").cloned().unwrap_or_default().into_iter().filter(|x| !(jstr(x, "prop") == Some(prop) && jstr(x, "by") == Some(by))).collect();
            f.push(obj(vec![("prop", s(prop)), ("by", s(by)), ("amount", n(amount))]));
            jset(l, "follow", J::Arr(f));
        }
        let nxt = checked(&list)?;
        store(o, &agent, Some(&c), &nxt, None)?;
        return text(show(&need(o)?));
    }
    if sub == "grid" {
        read(o);
        let by = fstr(a, "by").unwrap_or_else(|| "bar".into());
        let Some(g) = grid_by(&by) else { return Err(crate::util::usage("--by bar, beat, half or cue")) };
        let from = match arg(0) { Some(x) if !x.is_empty() => time_of(o, x)?, _ => 0.0 };
        let to = match arg(1) { Some(x) if !x.is_empty() => time_of(o, x)?, _ => cut_length(&list, &place_shots(&list)) };
        let pts: Vec<GPoint> = grid_of(o, g, to).into_iter().filter(|x| x.t >= from - 1e-6 && x.t <= to + 1e-6).collect();
        let lines: Vec<String> = pts.iter().take(400).map(|x| format!("{:<12} {} s", x.name, to_fixed(x.t, 3))).collect();
        return text(if lines.is_empty() { "nothing in that stretch".into() } else { lines.join("\n") });
    }
    if sub == "snap" {
        let by = fstr(a, "to").unwrap_or_else(|| "beat".into());
        let what = fstr(a, "what").unwrap_or_else(|| "all".into());
        let Some(g) = grid_by(&by) else { return Err(crate::util::usage("--to bar, beat, half or cue")) };
        if !["cuts", "layers", "keys", "all"].contains(&what.as_str()) { return Err(crate::util::usage("--what cuts, layers, keys or all")); }
        let max = match fnum(a, "max") { Some(m) => m.max(0.0), None => if g == Grid::Bar || g == Grid::Cue { 0.5 } else { 0.25 } };
        let lines = snap(o, &mut list, g, &what, max)?;
        if lines.is_empty() { read(o); return text(format!("everything is on the {} already (or further than --max from them)", if g == Grid::Cue { "cues".to_string() } else { format!("{by}s") })); }
        let nxt = checked(&list)?;
        store(o, &agent, Some(&c), &nxt, None)?;
        return text(lines.join("\n"));
    }
    if sub == "fit" {
        let i = index(arg(0), list.shots.len(), "shot")?;
        if arg(1).is_none_or(str::is_empty) || arg(2).is_none_or(str::is_empty) { return Err(crate::util::usage("usage: togeda video <project> fit <shot> <from> <to> [--stretch]: \"bar 5\" \"bar 9\" plays the shot over those bars")); }
        let (fa, fb) = (time_of(o, arg(1).unwrap())?, time_of(o, arg(2).unwrap())?);
        if fb <= fa { return Err(crate::util::usage("fit: <to> after <from>")); }
        let sh = shot_of(&list.shots[i]);
        set_num(&mut list.shots[i], "at", fa);
        if a.has("stretch") {
            let sp = (sh.out - sh.in_) / (fb - fa);
            if !(0.25..=4.0).contains(&sp) { return Err(crate::util::usage(format!("fit --stretch: that needs speed {}; 0.25 to 4", num(r3(sp))))); }
            set_num(&mut list.shots[i], "speed", r3(sp));
        } else { set_num(&mut list.shots[i], "out", r3(sh.in_ + (fb - fa) * sh.speed.unwrap_or(1.0))); }
        let nxt = checked(&list)?;
        store(o, &agent, Some(&c), &nxt, None)?;
        return text(show(&need(o)?));
    }
    if sub == "spot" {
        read(o);
        let xy: Vec<f64> = arg(1).unwrap_or("").split(',').map(js_number).collect();
        if arg(0).is_none_or(str::is_empty) || xy.len() < 2 || xy.iter().any(|x| !x.is_finite()) { return Err(crate::util::usage("usage: togeda video <project> spot <time> <x>,<y>[,<w>,<h>] (parts of the frame from its top left)")); }
        let t = time_of(o, arg(0).unwrap())?;
        return text(under(&list, t, xy[0], xy[1], xy.get(2).copied().unwrap_or(0.0), xy.get(3).copied().unwrap_or(0.0)).join("\n"));
    }
    if sub == "diff" {
        read(o);
        let other = match arg(0) { Some(x) if !x.is_empty() => resolve(x), _ => o.dir.join("Picture").join("Looks").join(format!("before {}", c.name)) };
        if !other.exists() { bail!("{}", if arg(0).is_some_and(|x| !x.is_empty()) { format!("no {}", other.display()) } else { "no change to show yet: diff shows the last video edit, or diff <other.cut>".to_string() }); }
        let r = parse_cut(&std::fs::read_to_string(&other)?).map_err(|e| anyhow!("{}: {e}", basename(&other)))?;
        return text(if arg(0).is_some_and(|x| !x.is_empty()) { diff(&c.list, &r) } else { diff(&r, &c.list) });
    }
    if sub == "describe" {
        read(o);
        if arg(0).is_none_or(str::is_empty) { return Err(crate::util::usage("usage: togeda video <project> describe <time>")); }
        let t = time_of(o, &args.join(" "))?;
        return text(describe(&c, t));
    }
    if sub == "frames" || sub == "sheet" || sub == "strip" {
        read(o);
        let len = cut_length(&list, &place_shots(&list));
        let fd = 1.0 / list.fps;
        let times = |o: &Open, t: &str| -> Result<Vec<f64>> { t.split(',').map(|x| Ok((len - fd).min(0f64.max(time_of(o, x)?)))).collect() };
        if sub == "frames" {
            let Some(at) = fstr(a, "at") else { return Err(crate::util::usage("usage: togeda video <project> frames --at 1.5,bar 9,… [--out dir]")) };
            let dir = match fstr(a, "out") { Some(x) => resolve(&x), None => looks(o, &[&format!("frames-{}", stamp())]) };
            let ts = times(o, &at)?;
            let mut targs = vec!["--stills".to_string()];
            for t in &ts { targs.push(format!("{}={}", num(*t), dir.join(format!("frame-{:0>7}s.jpg", to_fixed(*t, 2))).display())); }
            targs.extend(["--max-w".into(), a.flags.get("max-w").map_or("960".to_string(), |v| v.clone().unwrap_or_else(|| "true".into()))]);
            let v = draw(o, &list, &targs)?;
            return text(v["stills"].as_array().map(|x| x.iter().map(|y| y.as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join("\n")).unwrap_or_default());
        }
        let (ts, labels): (Vec<f64>, Vec<String>);
        if sub == "strip" {
            if arg(0).is_none_or(str::is_empty) || arg(1).is_none_or(str::is_empty) { return Err(crate::util::usage("usage: togeda video <project> strip <from> <to> [--n 8]")); }
            let (a0, a1) = (time_of(o, arg(0).unwrap())?, time_of(o, arg(1).unwrap())?);
            let cnt = fnum(a, "n").unwrap_or(8.0).clamp(2.0, 24.0);
            let k = if cnt.is_finite() { cnt.floor() as usize } else { 0 };
            ts = (0..k).map(|i| r3(a0 + ((a1 - a0) * i as f64) / (cnt - 1.0))).map(|t| (len - fd).min(0f64.max(t))).collect();
            labels = ts.iter().map(|t| format!("{} s", to_fixed(*t, 2))).collect();
        } else if let Some(at) = fstr(a, "at") { ts = times(o, &at)?; labels = ts.iter().map(|t| format!("{} s", to_fixed(*t, 2))).collect(); }
        else if a.has("every") {
            let st = fnum(a, "every").unwrap().max(0.1);
            let mut v = vec![]; let mut t = 0.0; while t < len { v.push(r3(t)); t += st; }
            v.truncate(120);
            ts = v; labels = ts.iter().map(|t| format!("{} s", to_fixed(*t, 2))).collect();
        } else {
            let placed = place_shots(&list);
            let mut v: Vec<f64> = placed.iter().map(|p| r3(p.start + (p.end - p.start) / 2.0)).collect();
            let mut lb: Vec<String> = placed.iter().map(|p| format!("shot {} · {} s", p.i + 1, to_fixed(p.start + (p.end - p.start) / 2.0, 2))).collect();
            if v.is_empty() {
                v = list.layers.iter().map(|l| { let (f, t) = (jnum(l, "from").unwrap_or(0.0), jnum(l, "to").unwrap_or(0.0)); r3(f + (t - f) / 2.0) }).collect();
                lb = v.iter().enumerate().map(|(k, t)| format!("layer {} · {} s", k + 1, to_fixed(*t, 2))).collect();
            }
            ts = v; labels = lb;
        }
        let out = match fstr(a, "out") { Some(x) => resolve(&x), None => looks(o, &[&format!("{sub}-{}.jpg", stamp())]) };
        std::fs::create_dir_all(out.parent().unwrap())?;
        let cols = a.flags.get("cols").map_or(if sub == "strip" { ts.len().to_string() } else { "4".into() }, |v| v.clone().unwrap_or_else(|| "true".into()));
        draw(o, &list, &["--sheet".into(), out.to_string_lossy().to_string(), "--at".into(), ts.iter().map(|t| num(*t)).collect::<Vec<_>>().join(","), "--labels".into(), labels.join("|"), "--cols".into(), cols])?;
        return text(out.to_string_lossy().to_string());
    }
    if sub == "check" {
        read(o);
        let mut out = vec![];
        check(o, &c, &mut out)?;
        off_beat(o, &list, &mut out);
        return text(if out.is_empty() { "nothing found: no black or flash frames, text in title safe and readable, cuts on the beat".into() } else { out.join("\n") });
    }
    if sub == "proxies" {
        read(o);
        let exe = tool().ok_or_else(|| anyhow!("no togeda-picture (Mac only)"))?;
        let mut made = vec![];
        let mut seen: Vec<String> = vec![];
        for sh in &list.shots {
            let src = jstr(sh, "src").unwrap_or("").to_string();
            if seen.contains(&src) { continue; }
            seen.push(src.clone());
            let stem_name = match src.rfind('.') { Some(i) => src[..i].to_string(), None => src.clone() };
            let p = o.dir.join("Picture").join("Proxies").join(format!("{stem_name}.mp4"));
            if p.exists() || dry() { continue; }
            std::fs::create_dir_all(p.parent().unwrap())?;
            let r = std::process::Command::new(&exe).args(["--proxy", &o.dir.join("Picture").join(&src).to_string_lossy(), &p.to_string_lossy()]).stderr(std::process::Stdio::inherit()).output()?;
            if !r.status.success() { bail!("Command failed: {} --proxy {} {}", exe.display(), o.dir.join("Picture").join(&src).display(), p.display()); }
            made.push(p.to_string_lossy().to_string());
        }
        return text(if made.is_empty() { "every shot has its proxy".into() } else { format!("made {}", made.join("\n")) });
    }
    if sub == "export" {
        read(o);
        let out = match arg(0) { Some(x) if !x.is_empty() => resolve(x), _ => { let nm = c.name.strip_suffix(".cut").or_else(|| c.name.strip_suffix(".CUT")).unwrap_or(&c.name).to_string(); o.dir.join("Bounced Files").join(format!("{nm}.mov")) } };
        let mut files: std::collections::BTreeMap<String, String> = Default::default();
        let mut names: Vec<String> = vec![];
        for sh in &list.shots { let x = jstr(sh, "src").unwrap_or("").to_string(); if !names.contains(&x) { names.push(x); } }
        for l in &list.layers {
            if kind_of(l) == "image" { let x = jstr(l, "src").unwrap_or("").to_string(); if !names.contains(&x) { names.push(x); } }
            for f in jarr(l, "fx").map(Vec::as_slice).unwrap_or(&[]) { if let Some(x) = jstr(f, "file").filter(|x| !x.is_empty()) { if !names.iter().any(|y| y == x) { names.push(x.to_string()); } } }
        }
        for nm in &names {
            let p = o.dir.join("Picture").join(nm);
            if let Ok(st) = std::fs::metadata(&p) {
                let mt = st.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
                files.insert(nm.clone(), format!("{}:{}", st.len(), num(js_round(mt))));
            }
        }
        let placed = place_shots(&list);
        let segs = segments(&list, &files, &|t| sha256_hex(t.as_bytes())[..32].to_string(), &placed);
        if dry() { return text(format!("would render {} stretches into {}", segs.len(), out.display())); }
        let cache = o.dir.join("Picture").join("Render Cache");
        let sf = std::env::temp_dir().join(format!("togeda-cut-segs-{}.json", std::process::id()));
        std::fs::write(&sf, arr(segs.iter().map(|x| obj(vec![("from", n(x.from)), ("to", n(x.to)), ("key", s(&x.key))])).collect()).compact())?;
        std::fs::create_dir_all(out.parent().unwrap())?;
        let t0 = now_ms();
        let mut targs: Vec<String> = vec!["--render".into(), out.to_string_lossy().to_string(), "--cache".into(), cache.to_string_lossy().to_string(), "--segments".into(), sf.to_string_lossy().to_string(),
            "--codec".into(), a.flags.get("codec").map_or("h264".to_string(), |v| v.clone().unwrap_or_else(|| "true".into()))];
        if let Some(m) = fstr(a, "mix") { targs.extend(["--audio".into(), resolve(&m).to_string_lossy().to_string()]); }
        let v = draw(o, &list, &targs);
        let _ = std::fs::remove_file(&sf);
        let v = v?;
        let rendered = v.get("rendered").map_or(f64::NAN, |r| r.as_f64().unwrap_or(f64::NAN));
        let rend_text = v.get("rendered").map_or("undefined".to_string(), |r| match r { Value::Number(x) => num(x.as_f64().unwrap_or(0.0)), Value::String(t) => t.clone(), x => x.to_string() });
        return text(format!("{}  {} stretches, {} rendered now, {} kept ({} s)", out.display(), segs.len(), rend_text, num(segs.len() as f64 - rendered), to_fixed((now_ms() - t0) / 1000.0, 1)));
    }
    Err(crate::util::usage(format!("no video {sub}: togeda help video")))
}

pub const OPS_VIDEO: &[crate::ops_core::Op] = &[
    crate::ops_core::Op { name: "video", usage: CUT_USAGE, write: true, help: CUT_HELP, run: video },
];
