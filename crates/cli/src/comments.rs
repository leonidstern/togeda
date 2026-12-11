//! `togeda comments`: the open comments with their place, as `comments.ts` listComments reads them.
use crate::json::*;
use crate::view::*;
use serde_json::Value;
use togeda_project::{comments::read_comments, types::Song};

/// A word for a shell command line: as it is when plain, else in single quotes, where nothing ($, `, \\, !) is live.
fn q(s: &str) -> String {
    if !s.is_empty() && !s.starts_with('#') && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.#:/-".contains(c)) { s.to_string() } else { format!("'{}'", s.replace('\'', "'\\''")) }
}
fn f(v: &Value, k: &str) -> Option<f64> { v.get(k).and_then(Value::as_f64) }

/// A pin on the picture (comments.ts spotOf): its frame (from the picture's first, and in seconds of the video
/// file), the picture's timecode there, and the spot as parts of the frame from the top left.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot { pub frame: i64, pub video_seconds: f64, pub timecode: String, pub x: f64, pub y: f64, pub w: f64, pub h: f64, pub boxed: bool }

/// The picture's rate for this project (the listed rate nearest to its own, 23.976 when it has none).
fn picture_rate(s: &Song) -> togeda_video::timecode::Rate { togeda_project::timecode::picture_rate(&s.picture) }

/// The picture's frame (from its first) and timecode at a project tick, or None without a picture.
pub fn picture_at(s: &Song, tick: f64) -> Option<(i64, String)> {
    let v = s.picture.video.as_ref().filter(|v| v.is_object())?;
    let r = picture_rate(s);
    let map = s.tempo.as_ref()?;
    let sec = map.frame_at(tick) / s.rate - s.picture.at.max(0.0);
    let frame = ((sec * r.fps + 1e-6).floor() as i64).max(0);
    let tc = togeda_project::edit::js_round(f(v, "tc").unwrap_or(0.0)) as i64;
    Some((frame, togeda_video::timecode::frames_to_tc(tc + frame, r)))
}

pub fn spot_of(s: &Song, a: &Value) -> Option<Spot> {
    if a["k"] != "time" || a["piece"]["k"] != "spot" { return None; }
    let (frame, timecode) = picture_at(s, f(a, "s").unwrap_or(0.0))?;
    let r = picture_rate(s);
    let p = &a["piece"];
    let (x, y, w, h) = (f(p, "x").unwrap_or(0.0), f(p, "y").unwrap_or(0.0), f(p, "w").unwrap_or(0.0), f(p, "h").unwrap_or(0.0));
    Some(Spot { frame, video_seconds: togeda_project::edit::js_round((frame as f64 + 0.5) / r.fps * 1e4) / 1e4, timecode, x, y, w, h, boxed: w > 0.0 || h > 0.0 })
}

/// `underPin`: what a pin on a cut list's frame points at (None for a picture that isn't one).
fn under_pin(s: &Song, video_seconds: f64, x: f64, y: f64, w: f64, h: f64) -> Option<Vec<String>> {
    let v = s.picture.video.as_ref().filter(|v| v.is_object())?;
    if v["code"].as_str() != Some("cut") { return None; }
    let text = v["id"].as_str().and_then(|id| s.picture.code_text.get(id)).cloned().unwrap_or_default();
    let list = crate::cut_list::parse_cut(&text).ok()?;
    Some(crate::ops_video::under(&list, video_seconds, x, y, w, h))
}

struct Where { track: Option<String>, from: Option<String>, to: Option<String>, text: String }

fn where_(s: &Song, a: &Value) -> Where {
    match a["k"].as_str() {
        Some("clip") => {
            let c = a["clip"].as_str().and_then(|id| s.clips.iter().find(|c| c.id == id));
            let t = c.and_then(|c| track_by_id(s, &c.span.t)).map(|t| t.name.clone());
            let (dt, dl) = (f(a, "dt").unwrap_or(0.0), f(a, "dl").filter(|x| *x != 0.0));
            let mut st = c.map(|c| c.span.s + dt);
            let mut en = c.and_then(|c| dl.map(|dl| c.span.s + dt + dl));
            // On notes: where they are now, from the first's start to the last's end.
            if let (Some(c), Some("notes")) = (c, a["piece"]["k"].as_str()) {
                let ids: Vec<&str> = a["piece"]["ids"].as_array().map(|x| x.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                let on: Vec<_> = c.notes.iter().flatten().filter(|n| ids.contains(&n.id.as_str())).collect();
                if !on.is_empty() {
                    let fpt = (60.0 / MIDI_BPM / togeda_project::tempo::PPQ) * s.rate;
                    let at = |t: f64| c.span.s + t - c.span.o / fpt;
                    st = Some(at(on.iter().fold(f64::INFINITY, |m, n| m.min(n.t))));
                    en = Some(at(on.iter().fold(f64::NEG_INFINITY, |m, n| m.max(n.t + n.d))));
                }
            }
            let text = format!("{}{}{}", c.map_or("a clip", |c| c.name.as_str()), t.as_ref().map_or(String::new(), |t| format!(" on {t}")), st.map_or(String::new(), |x| format!(" at {}", bar(s, x))));
            Where { track: t, from: st.map(|x| bar(s, x)), to: en.map(|x| bar(s, x)), text }
        }
        Some("time") => {
            let t = a["track"].as_str().and_then(|id| track_by_id(s, id)).map(|t| t.name.clone());
            let (st, en) = (f(a, "s").unwrap_or(0.0), f(a, "e"));
            let gone = t.is_none() && a["track"].as_str().is_some_and(|id| !id.is_empty());
            let text = format!("{}{}", t.as_ref().map_or(if gone { "(deleted track), ".to_string() } else { String::new() }, |t| format!("{t}, ")), match en { Some(e) => format!("{} to {}", bar(s, st), bar(s, e)), None => bar(s, st) });
            Where { track: t, from: Some(bar(s, st)), to: en.map(|e| bar(s, e)), text }
        }
        _ => Where { track: None, from: None, to: None, text: "the whole project".into() },
    }
}

/// What a comment points at, and the command that reads exactly that.
fn piece_of(s: &Song, a: &Value) -> Option<(String, String)> {
    let p = a.get("piece").filter(|p| p.is_object())?;
    let k = p["k"].as_str().unwrap_or("");
    if k == "notes" && a["k"] == "clip" {
        let cid = a["clip"].as_str().unwrap_or("");
        let c = s.clips.iter().find(|c| c.id == cid);
        let ids: Vec<&str> = p["ids"].as_array().map(|x| x.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let have: Vec<&str> = c.and_then(|c| c.notes.as_ref()).map(|n| n.iter().filter(|n| ids.contains(&n.id.as_str())).map(|n| n.id.as_str()).collect()).unwrap_or_default();
        let t = c.and_then(|c| track_by_id(s, &c.span.t)).map(|t| t.name.clone());
        if have.is_empty() { return Some((format!("notes in #{cid} (deleted since)"), format!("togeda notes . #{cid}"))); }
        return Some((format!("{} note{} in #{cid}{}", have.len(), if have.len() == 1 { "" } else { "s" }, t.map_or(String::new(), |t| format!(" ({t}{})", c.map_or(String::new(), |c| format!(", {}", c.name))))),
            format!("togeda notes . #{cid} --ids {}", have.join(","))));
    }
    if k == "spot" {
        let pct = |v: f64| format!("{}%", togeda_project::edit::js_round(v * 100.0));
        let what = match spot_of(s, a) {
            None => "a spot on the picture (no picture now)".to_string(),
            Some(sp) if sp.boxed => format!("a box on the picture at {}: {} to {} across, {} to {} down", sp.timecode, pct(sp.x), pct(sp.x + sp.w), pct(sp.y), pct(sp.y + sp.h)),
            Some(sp) => format!("a spot on the picture at {}: {} across, {} down", sp.timecode, pct(sp.x), pct(sp.y)),
        };
        return Some((what, "togeda comments . --frames <dir> (that frame with the pin drawn on it)".into()));
    }
    let track = if a["k"] == "time" { a["track"].as_str() } else if k == "slot" { p["track"].as_str() } else { None };
    let t = track.and_then(|id| track_by_id(s, id).or(if id == "master" { s.main.as_ref() } else { None }));
    let tn = t.map_or(String::new(), |t| if t.id == "master" { "main".into() } else { q(&t.name) });
    let tname = t.map_or("a track", |t| t.name.as_str());
    match k {
        "track" => Some((format!("the whole track {}", t.map_or("(deleted)", |t| t.name.as_str())), format!("togeda fx . {tn}; togeda auto . {tn}"))),
        "fx" => {
            let slot = p["slot"].as_str().unwrap_or("");
            let i = t.and_then(|t| t.fx.iter().position(|f| f.key == slot));
            let name = p["name"].as_str().unwrap_or("");
            Some(match i {
                None => (format!("{name} on {tname} (removed since)"), format!("togeda fx . {tn}")),
                Some(i) => (format!("plug-in {} on {} ({name})", i + 1, t.unwrap().name), format!("togeda fx . {tn} show {}", i + 1)),
            })
        }
        "lane" => {
            let target = p["target"].as_str().unwrap_or("");
            let fx = target.strip_prefix("fx:").and_then(|r| r.split_once(':'));
            let i = fx.and_then(|(slot, _)| t.and_then(|t| t.fx.iter().position(|f| f.key == slot)));
            let spec = if target == "vol" || target == "pan" { Some(target.to_string()) } else { fx.zip(i).map(|((_, param), i)| format!("{}/{}", i + 1, param)) };
            Some((format!("{} automation on {tname}", p["name"].as_str().unwrap_or("")), match spec { Some(sp) => format!("togeda auto . {tn} {}", q(&sp)), None => format!("togeda auto . {tn}") }))
        }
        "slot" => Some((format!("the clip slot of {tname} in scene {}", nonempty(p["name"].as_str()).unwrap_or_else(|| p["scene"].as_str().unwrap_or("").to_string())), "togeda scene . list".into())),
        _ => Some((format!("scene {}", nonempty(p["name"].as_str()).unwrap_or_else(|| p["scene"].as_str().unwrap_or("").to_string())), "togeda scene . list".into())),
    }
}
fn nonempty(x: Option<&str>) -> Option<String> { x.filter(|s| !s.is_empty()).map(str::to_string) }

/// A comment's anchor where it is now: a comment on a time moves with Delete Time, Insert Silence, tempo changes
/// and Conform.
fn shifted(s: &Song, id: &str, a: &Value) -> Value {
    let d = if a["k"] == "time" { s.shifts.get(id).copied().unwrap_or(0.0) } else { 0.0 };
    let mut anchor = a.clone();
    if d != 0.0 && anchor["k"] == "time" {
        anchor["s"] = Value::from(f(a, "s").unwrap_or(0.0) + d);
        if let Some(e) = f(a, "e") { anchor["e"] = Value::from(e + d); }
    }
    anchor
}

/// The comments with a pin on the picture, oldest first (open ones unless `all`): id, words, pin.
pub fn pins(s: &Song, doc: Option<&loro::LoroDoc>, all: bool) -> Vec<(String, String, Spot)> {
    let mut out: Vec<(f64, (String, String, Spot))> = doc.map(read_comments).unwrap_or_default().into_iter()
        .filter(|r| all || !r.resolved.as_ref().is_some_and(|x| !x.is_null()))
        .filter_map(|r| spot_of(s, &shifted(s, &r.id, &r.anchor)).map(|sp| (r.at, (r.id.clone(), r.body.clone(), sp))))
        .collect();
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out.into_iter().map(|x| x.1).collect()
}

/// The comments, oldest first; open ones only unless `all`; `for_name`: only those that @mention it.
/// A message's pictures as an agent opens them: paths from the project's folder ("Chat Images/<name>").
fn pictures(names: &[String]) -> J { arr(names.iter().map(|x| J::Str(togeda_project::chat_images::relative(x))).collect()) }

pub fn list_comments(s: &Song, doc: Option<&loro::LoroDoc>, all: bool, for_name: Option<&str>) -> J {
    let threads = doc.map(read_comments).unwrap_or_default();
    let mut out: Vec<(f64, J)> = vec![];
    for r in threads {
        let resolved = r.resolved.as_ref().is_some_and(|x| !x.is_null());
        if !all && resolved { continue; }
        let replies: Vec<(f64, J)> = r.replies.iter().map(|x| {
            let mut o = vec![("id", J::Str(x.id.clone())), ("author", J::Str(x.author.clone())), ("at", n(x.at)), ("body", J::Str(x.body.clone()))];
            if !x.images.is_empty() { o.push(("images", pictures(&x.images))); }
            if let Some(ch) = x.choices.as_ref().and_then(|c| c.as_array()) {
                o.push(("choices", arr(ch.iter().enumerate().map(|(i, c)| J::Str(format!("{}: {}{}{}", (b'A' + i as u8) as char, c["label"].as_str().unwrap_or(""), c["hint"].as_str().filter(|h| !h.is_empty()).map_or(String::new(), |h| format!(" - {h}")), if x.recommend == Some(i as i64) { " (recommended)" } else { "" }))).collect())));
            }
            (x.at, obj(o))
        }).collect();
        if let Some(name) = for_name {
            let needle = format!("@{}", name.to_lowercase());
            let has = |b: &str| { let b = b.to_lowercase(); b.match_indices(&needle).any(|(i, _)| !b[i + needle.len()..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_')) };
            if !std::iter::once(r.body.as_str()).chain(r.replies.iter().map(|x| x.body.as_str())).any(has) { continue; }
        }
        let anchor = shifted(s, &r.id, &r.anchor);
        let w = where_(s, &anchor);
        let mut o = vec![("id", J::Str(r.id.clone())), ("author", J::Str(r.author.clone())), ("at", n(r.at)), ("body", J::Str(r.body.clone())),
            ("where", obj(vec![("track", w.track.map_or(J::Null, J::Str)), ("from", w.from.map_or(J::Null, J::Str)), ("to", w.to.map_or(J::Null, J::Str)), ("text", J::Str(w.text))]))];
        if let Some((piece, read)) = piece_of(s, &anchor) { o.push(("piece", J::Str(piece))); o.push(("read", J::Str(read))); }
        if !r.images.is_empty() { o.push(("images", pictures(&r.images))); }
        if let Some(sp) = spot_of(s, &anchor) {
            // A pin on a cut list's frame (agent video pick 3): the layers and shot under it, so the agent edits that one.
            let below = under_pin(s, sp.video_seconds, sp.x, sp.y, sp.w, sp.h);
            let mut spot = vec![("frame", n(sp.frame as f64)), ("videoSeconds", n(sp.video_seconds)), ("timecode", J::Str(sp.timecode)),
                ("x", n(sp.x)), ("y", n(sp.y)), ("w", n(sp.w)), ("h", n(sp.h)), ("box", J::Bool(sp.boxed))];
            if let Some(b) = below { spot.push(("under", arr(b.into_iter().map(J::Str).collect()))); }
            o.push(("spot", obj(spot)));
        }
        if r.heard.as_ref().and_then(|h| h.as_array()).is_some_and(|h| !h.is_empty()) { o.push(("heard", J::Str(format!("togeda diff . --comment {}", r.id)))); }
        o.push(("resolved", J::Bool(resolved)));
        if r.suggest { o.push(("suggestion", J::Bool(true))); }
        if let Some(p) = r.progress.as_ref().filter(|p| p.is_object()) { o.push(("progress", obj(vec![("by", J::from_value(&p["by"])), ("text", J::from_value(&p["text"]))]))); }
        let mut replies = replies;
        replies.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        o.push(("replies", arr(replies.into_iter().map(|x| x.1).collect())));
        out.push((r.at, obj(o)));
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    arr(out.into_iter().map(|x| x.1).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_name_in_a_read_line_runs_as_written_in_a_shell() {
        assert_eq!(super::q("Bass"), "Bass");
        assert_eq!(super::q("$(id)"), "'$(id)'");
        assert_eq!(super::q("Bass\\"), "'Bass\\'");
        assert_eq!(super::q("Joe's"), "'Joe'\\''s'");
        assert_eq!(super::q("#1 Lead"), "'#1 Lead'");
        assert_eq!(super::q("#c1"), "'#c1'");
        assert_eq!(super::q("Lead#2"), "Lead#2");
    }
}
