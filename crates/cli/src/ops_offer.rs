//! `offer` (togeda.ts `offerCmd`, web/src/arrange/offers.ts): sounds to try in one place. Ported: `--list`, `--keep`,
//! `--clear` and new audio options for a clip from files or `--cut` with `--no-match`. Everything that needs a render,
//! a measure, Freesound, the plug-in host or a kit's pads says it isn't ported yet.
use crate::args::Args;
use crate::json::num;
use crate::ops_core::{add_audio, Out};
use crate::project::Open;
use crate::util::*;
use crate::view::all_tracks;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use togeda_project::edit::OfferAudio;
use togeda_project::types::{Clip, Song};

const MAX_OFFERS: usize = 8;
const RATE: f64 = 48000.0;
const PLUGIN_FOLDER: &str = "Claude";

fn song(o: &Open) -> std::rc::Rc<Song> { o.ed.song() }
fn text(s: String) -> Result<Out> { Ok(Out::Text(s)) }
fn nope(what: &str) -> anyhow::Error { anyhow!("offer: {what} isn't ported to the Rust CLI yet (use the Node togeda)") }

enum Place { Clip(String), Fx { track: String, key: String } }

/// offers.ts `findPlace`: `#<clip id or name>` or `<track>/<plug-in>`. A kit's pads and Main's plug-ins aren't ported.
fn find_place(s: &Song, r: &str) -> Result<Option<Place>> {
    if let Some(want) = r.strip_prefix('#') {
        return Ok(s.clips.iter().find(|c| c.id == want).or_else(|| s.clips.iter().find(|c| c.name == want)).map(|c| Place::Clip(c.id.clone())));
    }
    let u: Vec<u16> = r.encode_utf16().collect();
    let Some(cut) = u.iter().rposition(|c| *c == b'/' as u16).filter(|c| *c > 0) else { return Ok(None) };
    let tn = String::from_utf16_lossy(&u[..cut]).trim().to_string();
    let what = String::from_utf16_lossy(&u[cut + 1..]).trim().to_string();
    let low = what.to_lowercase();
    let all = all_tracks(s);
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    let t = all.iter().find(|x| x.id == tn).or_else(|| all.iter().find(|x| x.name.to_lowercase() == tn.to_lowercase())).copied()
        .or_else(|| if digits(&tn) { tn.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| s.tracks.get(i)) } else { None })
        .or_else(|| if tn.to_lowercase() == "main" { s.main.as_ref() } else { None });
    let Some(t) = t else { return Ok(None) };
    if t.fx.iter().any(|x| x.kit) { return Err(nope("a track with a kit (its pads)")); }
    let slot = (if digits(&what) { what.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| t.fx.get(i)) } else { None })
        .or_else(|| t.fx.iter().find(|x| x.key == what))
        .or_else(|| t.fx.iter().find(|x| x.name.to_lowercase() == low))
        .or_else(|| t.fx.iter().find(|x| x.name.to_lowercase().starts_with(&low)));
    Ok(slot.map(|x| Place::Fx { track: t.id.clone(), key: x.key.clone() }))
}

/// A track, a return or Main by id (Node: `m.track(id) ?? m.masterTrack()`).
fn track_of<'a>(s: &'a Song, id: &str) -> Option<&'a togeda_project::types::Track> { all_tracks(s).into_iter().find(|t| t.id == id).or(s.main.as_ref().filter(|m| m.id == id)) }
fn clip_of(s: &Song, id: &str) -> Option<Clip> { s.clips.iter().find(|c| c.id == id).map(|c| (**c).clone()) }

fn where_of(s: &Song, p: &Place) -> String {
    match p {
        Place::Clip(id) => { let n = clip_of(s, id).map(|c| c.name).unwrap_or_default(); if n.is_empty() { "a clip".into() } else { n } }
        Place::Fx { track, key } => {
            let t = track_of(s, track);
            let slot = t.and_then(|t| t.fx.iter().find(|x| x.key == *key));
            format!("{} {}", t.map_or("a track", |t| t.name.as_str()), slot.map_or("plug-in", |x| x.name.as_str()))
        }
    }
}

fn list_at(s: &Song, p: &Place) -> Vec<Value> {
    match p {
        Place::Clip(id) => clip_of(s, id).and_then(|c| c.offers).and_then(|v| v.as_array().cloned()).unwrap_or_default(),
        Place::Fx { track, key } => {
            let slot = track_of(s, track).and_then(|t| t.fx.iter().find(|x| x.key == *key));
            slot.and_then(|x| x.offers.as_ref()).and_then(|v| v.as_array()).map(|a| a.iter().filter(|x| x.get("pad").is_none()).cloned().collect()).unwrap_or_default()
        }
    }
}

/// offers.ts `onAt`: the option that plays now (a clip's `offerOn`; for a plug-in, the one its preset names).
fn on_at(s: &Song, p: &Place) -> Option<String> {
    let list = list_at(s, p);
    if list.is_empty() { return None; }
    match p {
        Place::Clip(id) => clip_of(s, id).and_then(|c| c.offer_on).or_else(|| list[0]["id"].as_str().map(String::from)),
        Place::Fx { track, key } => {
            let slot = track_of(s, track).and_then(|t| t.fx.iter().find(|x| x.key == *key))?;
            let r = slot.preset.as_ref()?;
            if r["factory"].as_bool() == Some(true) && r["folder"].as_str() == Some(PLUGIN_FOLDER) {
                list.iter().find(|x| x["name"] == r["name"]).and_then(|x| x["id"].as_str().map(String::from))
            } else { None }
        }
    }
}

fn shown(s: &Song, p: &Place) -> String {
    let (w, l) = (where_of(s, p), list_at(s, p));
    if l.is_empty() { return format!("{w}: no sounds to try"); }
    let on = on_at(s, p);
    let mut out = vec![format!("{w}: {} sound{}", l.len(), if l.len() == 1 { "" } else { "s" })];
    for (i, x) in l.iter().enumerate() {
        let st = |k: &str| x[k].as_str().filter(|v| !v.is_empty());
        let db = x["db"].as_f64().filter(|d| *d != 0.0);
        out.push(format!("  {} {}{}{}{}{}", i + 1, x["name"].as_str().unwrap_or(""),
            if on.as_deref() == x["id"].as_str() { "  (plays now)" } else { "" },
            st("why").map_or(String::new(), |v| format!("  {v}")),
            st("credit").map_or(String::new(), |v| format!("  [{v}]")),
            db.map_or(String::new(), |d| format!("  matched {}{} dB", if d > 0.0 { "+" } else { "" }, num(d)))));
    }
    out.join("\n")
}

/// The list written back: a clip's, or a plug-in's with the kit pads' own kept.
fn write(o: &mut Open, p: &Place, next: Option<Vec<Value>>) -> bool {
    match p {
        Place::Clip(id) => o.ed.set_clip_offers(id, next.as_deref()),
        Place::Fx { track, key } => {
            let sg = song(o);
            let others: Vec<Value> = track_of(&sg, track).and_then(|t| t.fx.iter().find(|x| x.key == *key))
                .and_then(|x| x.offers.as_ref()).and_then(|v| v.as_array()).map(|a| a.iter().filter(|x| x.get("pad").is_some()).cloned().collect()).unwrap_or_default();
            let all: Vec<Value> = others.into_iter().chain(next.unwrap_or_default()).collect();
            let ok = o.ed.set_slot_offers(track, key, if all.is_empty() { None } else { Some(&all) });
            o.ed.commit();
            ok
        }
    }
}

fn trunc(s: &str, n: usize) -> String { let u: Vec<u16> = s.encode_utf16().take(n).collect(); String::from_utf16_lossy(&u) }

pub fn offer(o: &mut Open, a: &Args) -> Result<Out> {
    let r = a.pos.first().cloned().unwrap_or_default();
    let sg = song(o);
    let Some(place) = find_place(&sg, &r)? else {
        return Err(crate::ops_project::CliError("not_found", format!("offer: no place \"{r}\": a clip (#id or #name), <track>/<plug-in> (number or name) or <kit track>/<pad> (name or key)")).into());
    };
    let w = where_of(&sg, &place);
    let offered = !list_at(&sg, &place).is_empty();
    drop(sg);
    if a.has("list") { o.read_only = true; return text(shown(&song(o), &place)); }
    if a.has("clear") {
        if !offered { bail!("nothing changed ({w} has no sounds to try)"); }
        if !write(o, &place, None) { bail!("{w} can't be changed (protected or locked)"); }
        return text(format!("{w}: sounds to try cleared (what plays stays)"));
    }
    if let Some(want) = a.str("keep") {
        let sg = song(o);
        let l = list_at(&sg, &place);
        let digits = !want.is_empty() && want.bytes().all(|b| b.is_ascii_digit());
        let x = if digits { want.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| l.get(i)) }
            else { l.iter().find(|y| y["name"].as_str().unwrap_or("").to_lowercase() == want.to_lowercase()) };
        let Some(x) = x.cloned() else {
            return Err(crate::ops_project::CliError("not_found", format!("{w}: no sound \"{want}\"; {}", if l.is_empty() { "none offered".to_string() } else { l.iter().enumerate().map(|(i, y)| format!("{} {}", i + 1, y["name"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", ") })).into());
        };
        if let Place::Fx { track, key } = &place { return keep_fx(o, &w, track, key, &x, &sg); }
        let Place::Clip(id) = &place else { return Err(nope("keeping a sound")) };
        let c = clip_of(&sg, id).ok_or_else(|| anyhow!("{w} couldn't go in"))?;
        let Some(b) = x["b"].as_str() else { bail!("{w}: {} couldn't go in", x["name"].as_str().unwrap_or("")) };
        // offers.ts clipAudioFor: trims since carry over, in the option's own frames
        let on_id = on_at(&sg, &place);
        let on = l.iter().find(|y| y["id"].as_str() == on_id.as_deref());
        let warped = c.warp.as_ref().is_some_and(|w| w.on);
        let wb_on = on.and_then(|y| y["wb"].as_f64()).or(c.wb);
        let wb_x = x["wb"].as_f64().or(c.wb);
        let rr = match (warped, wb_on, wb_x) { (true, Some(a), Some(b)) if a != 0.0 && b != 0.0 => a / b, _ => 1.0 };
        let d = on.map_or(0.0, |y| c.span.o - y["o"].as_f64().unwrap_or(0.0));
        let f = OfferAudio {
            id: x["id"].as_str().unwrap_or("").to_string(), blob: b.to_string(),
            o: (x["o"].as_f64().unwrap_or(0.0) + d * rr).max(0.0), n: c.span.n * rr,
            wb: x["wb"].as_f64().or(c.wb), ch: x["ch"].as_i64(),
            wm: x["wm"].as_array().map(|a| a.iter().map(|m| (m["f"].as_f64().unwrap_or(0.0), m["b"].as_f64().unwrap_or(0.0))).collect()).unwrap_or_default(),
            gain_db: js_round((c.gain_db - on.and_then(|y| y["db"].as_f64()).unwrap_or(0.0) + x["db"].as_f64().unwrap_or(0.0)) * 10.0) / 10.0,
        };
        drop(sg);
        o.ed.set_offer_audio(id, &f);
        o.ed.commit();
        return text(format!("{w}: {} plays now", x["name"].as_str().unwrap_or("")));
    }

    // New options, in the order given: files, then --cut (plug-in settings need the plug-in host).
    let flags: Vec<(String, Option<String>)> = a.order.iter().filter(|(k, _)| ["cut", "patch", "preset", "state", "now"].contains(&k.as_str())).cloned().collect();
    let flag_vals = |k: &str| -> Vec<String> { a.order.iter().filter(|(n, _)| n == k).map(|(_, v)| v.clone().unwrap_or_else(|| "true".into())).collect() };
    let (names, whys) = (flag_vals("name"), flag_vals("why"));
    let by = a.str("by").or_else(|| a.str("agent")).unwrap_or_else(|| o.agent.clone());
    let at = o.ed.now();
    let bars: Option<(f64, f64)> = match a.flags.get("bars") {
        Some(Some(v)) => {
            let bad = || crate::util::usage("--bars <from>-<to>, like 17-24");
            let d = |x: &str| (!x.is_empty() && x.bytes().all(|c| c.is_ascii_digit())).then(|| x.parse::<f64>().unwrap());
            let (b0, b1) = match v.split_once('-') { Some((x, y)) => (d(x).ok_or_else(bad)?, d(y).ok_or_else(bad)?), None => { let x = d(v).ok_or_else(bad)?; (x, x) } };
            let sg = song(o);
            let map = sg.tempo.as_ref().expect("tempo map");
            Some((map.tick_of_bar(b0 - 1.0), map.tick_of_bar(b1)))
        }
        _ => None,
    };
    let mut made: Vec<Value> = vec![];
    let mut add = |made: &mut Vec<Value>, x: Map<String, Value>, name: &str| {
        let i = made.len();
        let mut m = x;
        m.insert("id".into(), json!(uuid()[..8].to_string()));
        m.insert("by".into(), json!(by));
        m.insert("at".into(), json!(at));
        m.insert("name".into(), json!(trunc(names.get(i).map_or(name, |s| s.as_str()), 120)));
        if let Some(wh) = whys.get(i) { m.insert("why".into(), json!(trunc(wh, 300))); }
        if let Some((b0, b1)) = bars { m.insert("bars".into(), json!([b0, b1])); }
        made.push(Value::Object(m));
    };

    match &place {
        Place::Fx { .. } => {
            if a.pos.len() > 1 { bail!("{w} is a plug-in: offer its settings with --patch, --preset, --state or --now, not files"); }
            fx_options(o, &place, &flags, a, &mut made, &mut add)?;
        }
        Place::Clip(id) => {
            if flags.iter().any(|(k, _)| k != "cut") { bail!("{w} takes audio: files, freesound:<id> or --cut <file>@<from>-<to>"); }
            struct Src { path: String, name: String, from: f64, to: Option<f64>, credit: Option<String>, bpm: Option<f64> }
            let mut srcs: Vec<Src> = vec![];
            for p in &a.pos[1..] {
                if p.get(..10).is_some_and(|x| x.eq_ignore_ascii_case("freesound:")) {
                    let fs = crate::freesound::by_id(&p[10..])?;
                    srcs.push(Src { path: fs.file, name: fs.name, from: 0.0, to: None, credit: Some(fs.credit), bpm: fs.bpm });
                    continue;
                }
                let path = resolve(p);
                if !path.exists() { bail!("no file {p}"); }
                srcs.push(Src { path: path.to_string_lossy().to_string(), name: strip_ext(&basename(&path)), from: 0.0, to: None, credit: None, bpm: None });
            }
            for (_, v) in &flags {
                let v = v.clone().unwrap_or_else(|| "true".into());
                let bad = || crate::util::usage(format!("--cut {v}: <file>@<from seconds>-<to seconds>, like take3.wav@12.5-14.5"));
                let (file, rest) = v.rsplit_once('@').ok_or_else(bad)?;
                let secs = |x: &str| { let (i, f) = x.split_once('.').map_or((x, None), |(i, f)| (i, Some(f))); !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit()) && f.map_or(true, |f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit())) };
                let (from, to) = rest.split_once('-').filter(|(x, y)| secs(x) && secs(y)).ok_or_else(bad)?;
                if file.is_empty() { return Err(bad()); }
                let path = resolve(file);
                if !path.exists() { bail!("no file {file}"); }
                // A cut past the file's end is refused, not shortened (OFR-4).
                let have = crate::hits::pcm_of(&path)?.first().map_or(0, |c| c.len()) as f64 / RATE;
                if to.parse::<f64>().unwrap() > have + 0.001 { return Err(crate::util::usage(format!("--cut {v}: {} is {} s long, so the cut ends by {} s", basename(&path), num(js_round(have * 1000.0) / 1000.0), num(js_round(have * 1000.0) / 1000.0)))); }
                srcs.push(Src { path: path.to_string_lossy().to_string(), name: format!("{} {from}-{to} s", strip_ext(&basename(&path))), from: from.parse::<f64>().unwrap(), to: Some(to.parse::<f64>().unwrap()), credit: None, bpm: None });
            }
            if srcs.is_empty() { return Err(crate::util::usage("offer: which sounds? files, freesound:<id>, or --cut <file>@<from>-<to>")); }
            let sg = song(o);
            let c = clip_of(&sg, id).ok_or_else(|| anyhow!("{w} couldn't go in"))?;
            let (onid, cur) = (on_at(&sg, &place), list_at(&sg, &place));
            drop(sg);
            if c.notes.is_some() { return Err(crate::util::usage(format!("{} is a MIDI clip: offer sounds for its instrument (<track>/<plug-in>), not audio", c.name))); }
            // Levels are against the original: what plays now measured, plus its own offset from the original.
            let matching = !a.has("no-match");
            let on_db = cur.iter().find(|x| x["id"].as_str() == onid.as_deref()).and_then(|x| x["db"].as_f64()).unwrap_or(0.0);
            let now = if matching { Some(loud_db(&clip_pcm(o, &c)?, c.span.o, c.span.n)) } else { None };
            let reference = now.flatten().map(|n| n + on_db);
            let warped = c.warp.as_ref().is_some_and(|w| w.on);
            for x in &srcs {
                let file = add_audio(o, &x.path)?;
                let chs = crate::hits::pcm_of(std::path::Path::new(&x.path))?;
                let from = js_round(x.from * RATE);
                let wb = if warped { x.bpm.or_else(|| measured_bpm(&x.path)).or(c.wb) } else { None };
                let r = match (c.wb, wb) { (Some(cw), Some(w)) if warped && cw != 0.0 && w != 0.0 => cw / w, _ => 1.0 };
                let lvl = match reference { Some(_) if matching => loud_db(&chs, from, x.to.map_or(c.span.n * r, |t| js_round(t * RATE) - from)), _ => None };
                let mut m = Map::new();
                m.insert("name".into(), json!(x.name));
                m.insert("b".into(), json!(file.hash));
                m.insert("o".into(), json!(from));
                m.insert("wb".into(), wb.map_or(Value::Null, |w| json!(w)));
                m.insert("ch".into(), Value::Null);
                if let (Some(l), Some(rf)) = (lvl, reference) { m.insert("db".into(), json!((js_round((rf - l) * 10.0) / 10.0).clamp(-24.0, 24.0))); }
                if let Some(cr) = &x.credit { m.insert("credit".into(), json!(cr)); }
                add(&mut made, m, &x.name);
            }
        }
    }
    // Credits for Freesound sounds, as library freesound --import keeps them.
    if !matches!(place, Place::Fx { .. }) {
        let credits: Vec<String> = made.iter().filter_map(|x| x["credit"].as_str().filter(|c| !c.is_empty()).map(String::from)).collect();
        if !credits.is_empty() {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(o.dir.join("Credits.txt"))?;
            f.write_all(credits.iter().map(|c| format!("{c}\n")).collect::<String>().as_bytes())?;
        }
    }

    // The list: the original first for a clip (what plays now), then what was there, then these.
    // --replace keeps the original and whatever plays now; the rest go.
    let sg = song(o);
    let now_on = on_at(&sg, &place);
    let cur = list_at(&sg, &place);
    let is_fx = matches!(place, Place::Fx { .. });
    let before: Vec<Value> = if a.has("replace") { cur.into_iter().filter(|x| (!is_fx && x["id"] == "orig") || x["id"].as_str() == now_on.as_deref()).collect() } else { cur };
    let mut orig = vec![];
    if let Place::Clip(id) = &place {
        if before.is_empty() {
            let c = clip_of(&sg, id).ok_or_else(|| anyhow!("{w} couldn't go in"))?;
            let mut m = Map::new();
            m.insert("id".into(), json!("orig"));
            m.insert("name".into(), json!("Original"));
            m.insert("by".into(), json!(""));
            m.insert("at".into(), json!(at));
            if let Some(b) = &c.blob { m.insert("b".into(), json!(b)); }
            m.insert("o".into(), json!(c.span.o));
            if let Some(wb) = c.wb { m.insert("wb".into(), json!(wb)); }
            if let Some(ch) = c.ch { m.insert("ch".into(), json!(ch)); }
            m.insert("wm".into(), Value::Array(c.wm.iter().map(|x| json!({"f": x.f, "b": x.b})).collect()));
            m.insert("db".into(), json!(0));
            orig.push(Value::Object(m));
        }
    }
    drop(sg);
    let next: Vec<Value> = orig.into_iter().chain(before).chain(made).collect();
    let room = MAX_OFFERS + if is_fx { 0 } else { 1 };
    if next.len() > room {
        bail!("{w}: at most {MAX_OFFERS} sounds to try a place, and these would make {} (--replace swaps the ones there, --clear takes them off)", next.len() - (room - MAX_OFFERS));
    }
    if !write(o, &place, Some(next)) { bail!("{w} can't be changed (protected or locked)"); }
    let mut out = vec![shown(&song(o), &place), "  Nothing heard changed: the person steps through them with ‹ › while playing and keeps one.".to_string()];
    if is_fx { out.push("  In the plug-in card's sound line, Claude list.".to_string()); }
    text(out.join("\n"))
}

/// offers.ts useOffer for a plug-in: its settings from the option (inline or by hash in the file) into the slot.
fn keep_fx(o: &mut Open, w: &str, track: &str, key: &str, x: &Value, sg: &Song) -> Result<Out> {
    let name = x["name"].as_str().unwrap_or("");
    let slot = all_tracks(sg).into_iter().find(|t| t.id == track).or(sg.main.as_ref().filter(|m| m.id == track)).and_then(|t| t.fx.iter().find(|f| f.key == key)).cloned().ok_or_else(|| anyhow!("{w}: {name} couldn't go in"))?;
    let state = x["st"].as_str().map(String::from).or_else(|| x["sh"].as_str().and_then(|h| o.plugins.get(h)).map(|b| String::from_utf8_lossy(b).to_string()));
    let Some(state) = state else { bail!("{name}: its settings aren't in this project file") };
    let params: Vec<togeda_project::edit::FxParam> = slot.info.as_ref().and_then(Value::as_array).map(|l| l.iter().map(|i| {
        let id = i["id"].as_str().unwrap_or("").to_string();
        let v = x["p"][&id].as_f64().or_else(|| slot.params.get(&id).copied()).unwrap_or(0.0);
        togeda_project::edit::FxParam { name: i["name"].as_str().unwrap_or("").into(), unit: i["unit"].as_str().unwrap_or("").into(), text: i["text"].as_str().unwrap_or("").into(), steps: i["steps"].as_i64().unwrap_or(0), v, id }
    }).collect()).unwrap_or_default();
    o.ed.set_surfed(track, key, Some(&json!({"id": null, "name": name, "by": o.ed.user.clone(), "factory": true, "base": null, "folder": PLUGIN_FOLDER})), togeda_project::edit::Was::Keep);
    o.ed.set_fx_state(track, key, &slot.plugin, &state, &params);
    o.ed.commit();
    text(format!("{w}: {name} plays now"))
}

/// `--now`, `--state`, `--patch` and `--preset` for a plug-in, in the order given: each is kept as a stored setting.
fn fx_options(o: &mut Open, place: &Place, flags: &[(String, Option<String>)], a: &Args, made: &mut Vec<Value>, add: &mut dyn FnMut(&mut Vec<Value>, Map<String, Value>, &str)) -> Result<()> {
    use sha2::{Digest, Sha256};
    let Place::Fx { track, key } = place else { return Ok(()) };
    let get = |o: &Open| { let sg = song(o); all_tracks(&sg).into_iter().find(|t| t.id == *track).or(sg.main.as_ref().filter(|m| m.id == *track)).and_then(|t| t.fx.iter().find(|f| f.key == *key)).cloned() };
    let s0 = get(o).ok_or_else(|| anyhow!("no plug-in"))?;
    let tname = { let sg = song(o); all_tracks(&sg).into_iter().find(|t| t.id == *track).or(sg.main.as_ref().filter(|m| m.id == *track)).map(|t| t.name.clone()).unwrap_or_default() };
    let mut keep = |o: &mut Open, b64: String, params: Value, name: &str| {
        let sh = hex(&Sha256::digest(crate::host::b64_decode(&b64).unwrap_or_default()));
        o.plugins.insert(sh.clone(), b64.into_bytes());
        o.parts_changed = true;
        let mut m = Map::new();
        m.insert("name".into(), json!(name));
        m.insert("sh".into(), json!(sh));
        m.insert("p".into(), params);
        add(made, m, name);
    };
    let params_of = |s: &togeda_project::types::FxSlot| Value::Object(s.params.iter().map(|(k, v)| (k.clone(), json!(v))).collect());
    for (k, v) in flags {
        let v = v.clone().unwrap_or_else(|| "true".into());
        match k.as_str() {
            "now" => {
                let Some(st) = crate::ops_fx::stored_state(o, &s0) else { bail!("{} has no settings saved yet to offer (load it in the app, or fx … show)", s0.name) };
                let name = crate::ops_fx::preset_name(Some(&st)).or_else(|| s0.preset.as_ref().and_then(|p| p["name"].as_str().map(String::from))).unwrap_or_else(|| "As it plays now".into());
                keep(o, st, params_of(&s0), &name);
            }
            "state" => {
                let p = crate::ops_midi::home(&v);
                let raw = std::fs::read(&p).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow!("ENOENT: no such file or directory, open '{}'", p.display()) } else { anyhow!("{}: {e}", p.display()) })?;
                let t = String::from_utf8_lossy(&raw).trim().to_string();
                let b64 = if t.len() > 16 && t.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=') || c.is_ascii_whitespace()) { t.split_whitespace().collect::<String>() } else { crate::host::base64(&raw) };
                let name = basename(&p); let name = strip_ext(&name);
                keep(o, b64, params_of(&s0), &name);
            }
            "patch" => {
                // Loaded into a copy of the project, its settings read back; the project stays as it was.
                let mut fo = Open {
                    file: o.file.clone(), dir: o.dir.clone(), own: o.own.clone(),
                    ed: togeda_project::edit::Editor::new(o.ed.doc.fork(), None, "agent", togeda_project::edit::Env::real()),
                    project: o.project.clone(), name: o.name.clone(), plugins: o.plugins.clone(), versions: vec![], read: None,
                    agent: o.agent.clone(), what: String::new(), read_only: false, comments_changed: false, parts_changed: false,
                };
                let mut pa = Args::default();
                if let Some(x) = a.flags.get("part") { pa.flags.insert("part".into(), x.clone()); }
                let pick = |o: &Open| { let sg = song(o); all_tracks(&sg).into_iter().find(|t| t.id == *track).or(sg.main.as_ref().filter(|m| m.id == *track)).cloned().and_then(|t| t.fx.iter().find(|f| f.key == *key).cloned().map(|f| (t, f))) };
                let (tr0, fs0) = pick(&fo).ok_or_else(|| anyhow!("no plug-in"))?;
                crate::omni::patch(&mut fo, track, &tr0, &fs0, &v, &pa)?;
                let (_, now) = pick(&fo).ok_or_else(|| anyhow!("no plug-in"))?;
                let Some(st) = crate::ops_fx::stored_state(&fo, &now) else { bail!("{v}: no settings came back from {}", s0.name) };
                keep(o, st, params_of(&now), &v);
            }
            _ => {
                // A preset: loaded in the plug-in host, its settings read back; the project stays as it was.
                let r = crate::ops_fx::plugin_presets(o, track, &tname, &s0, Some(&v), "", false)?;
                if r.data.is_empty() { bail!("{v}: no settings came back from {}", s0.name); }
                let mut p: std::collections::BTreeMap<String, Value> = s0.params.iter().map(|(k, x)| (k.clone(), json!(x))).collect();
                for x in &r.params { if x.v.is_finite() { p.insert(x.id.clone(), json!(x.v)); } }
                keep(o, r.data, Value::Object(p.into_iter().collect()), &v);
            }
        }
    }
    let _ = a;
    Ok(())
}

fn strip_ext(n: &str) -> String {
    match n.rfind('.') { Some(i) if i + 1 < n.len() => n[..i].to_string(), _ => n.to_string() }
}

/// offers.ts loudDb: the loudest 400 ms (RMS of all channels, dB) of `n` frames from `from`, so a hit and a loop compare alike.
fn loud_db(chs: &[Vec<f32>], from: f64, n: f64) -> Option<f64> {
    let a = from.floor().max(0.0);
    let len = (chs.first().map_or(0, |c| c.len()) as f64).min(a + n.min(1e12).floor()) - a;
    if len <= 0.0 { return None; }
    let step = 4800.0;
    let w = (len / step).floor().max(1.0).min(4.0) as usize;
    let mut e: Vec<f64> = vec![];
    let mut i = a;
    while i + step <= a + len || (i == a && len < step) {
        let mut s2 = 0.0;
        let end = (a + len).min(i + step);
        for ch in chs { for k in (i as usize)..(end as usize) { let x = ch[k] as f64; s2 += x * x; } }
        e.push(s2 / f64::max(1.0, (end - i) * chs.len() as f64));
        if end >= a + len { break; }
        i += step;
    }
    let mut best = 0.0f64;
    for i in 0..(e.len() + 1).saturating_sub(w) { let m: f64 = e[i..i + w].iter().sum(); best = best.max(m / w as f64); }
    if e.is_empty() || best <= 1e-10 { return None; }
    Some(10.0 * best.log10())
}
/// A clip's audio as 48 kHz float channels (togeda.ts clipPcm).
fn clip_pcm(o: &Open, c: &Clip) -> Result<Vec<Vec<f32>>> {
    let path = c.blob.as_ref().and_then(|b| crate::hits::audio_paths(o).get(b).cloned());
    let Some(path) = path else { bail!("{}: its audio isn't in Audio Files", c.name) };
    crate::hits::pcm_of(&path)
}
/// A file's tempo from its audio (togeda-render beats), when it's sure enough.
fn measured_bpm(path: &str) -> Option<f64> {
    let j = crate::hits::render_json(&["beats", path]).ok()?;
    let (b, c) = (j.get("bpm")?.as_f64()?, j.get("confidence")?.as_f64()?);
    (b > 0.0 && c > 2.0).then(|| js_round(b * 10.0) / 10.0)
}
