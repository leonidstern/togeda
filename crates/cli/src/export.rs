//! `comments --csv|--mid`: Export Comments as comment-export.ts and comments.ts exportComments write it.
use crate::util::*;
use crate::view::*;
use crate::num;
use anyhow::Result;
use serde_json::Value;
use togeda_project::{comments::read_comments, tempo::PPQ, types::Song};

struct Th { author: String, at: f64, body: String, anchor: Value, resolved: bool, voice_s: Option<f64>, replies: Vec<(String, String, Option<f64>)> }

fn f(v: &Value, k: &str) -> Option<f64> { v.get(k).and_then(Value::as_f64) }
fn name_of(id: &str) -> String { match id.strip_prefix("agent:") { Some(r) => if r.is_empty() { "Agent".into() } else { r.into() }, None => "Someone".into() } }
fn one_line(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }
fn vclock(s: f64) -> String { format!("{}:{:0>2}", (s / 60.0).floor(), (s % 60.0).floor()) }
fn spoken(body: &str, v: Option<f64>) -> String {
    match v { None => body.to_string(), Some(s) => if !body.trim().is_empty() { format!("{body} (voice note {})", vclock(s)) } else { format!("Voice note, {}", vclock(s)) } }
}
fn tick_of(s: &Song, a: &Value) -> f64 {
    match a["k"].as_str() { Some("song") => 0.0, Some("time") => f(a, "s").unwrap_or(0.0), _ => a["clip"].as_str().and_then(|id| s.clips.iter().find(|c| c.id == id)).map_or(0.0, |c| c.span.s) + f(a, "dt").unwrap_or(0.0) }
}
fn end_of(s: &Song, a: &Value) -> Option<f64> {
    match a["k"].as_str() { Some("time") => f(a, "e"), Some("clip") => f(a, "dl").filter(|d| *d != 0.0).map(|d| tick_of(s, a) + d), _ => None }
}
fn track_of(s: &Song, a: &Value) -> Option<String> {
    match a["k"].as_str() { Some("song") => None, Some("time") => a["track"].as_str().map(str::to_string), _ => a["clip"].as_str().and_then(|id| s.clips.iter().find(|c| c.id == id)).map(|c| c.span.t.clone()) }
}
fn clock(s: &Song, t: f64) -> String {
    let sec = togeda_project::edit::map_of(s).frame_at(t) / s.rate;
    format!("{}:{:0>6}", (sec / 60.0).floor(), to_fixed(sec % 60.0, 3))
}
fn posted(at: f64) -> String {
    let secs = (at / 1000.0).floor() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm); }
    format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}

/// The bytes, how many comments.
pub fn export_comments(s: &Song, doc: Option<&loro::LoroDoc>, mid: bool, all: bool) -> Result<(Vec<u8>, usize)> {
    let mut list: Vec<Th> = vec![];
    for r in doc.map(read_comments).unwrap_or_default() {
        let resolved = r.resolved.as_ref().is_some_and(|x| !x.is_null());
        if !all && resolved { continue; }
        let d = if r.anchor["k"] == "time" { s.shifts.get(&r.id).copied().unwrap_or(0.0) } else { 0.0 };
        let mut anchor = r.anchor.clone();
        if d != 0.0 && anchor["k"] == "time" {
            anchor["s"] = Value::from(f(&r.anchor, "s").unwrap_or(0.0) + d);
            if let Some(e) = f(&r.anchor, "e") { anchor["e"] = Value::from(e + d); }
        }
        let mut reps: Vec<_> = r.replies.iter().collect();
        reps.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
        list.push(Th { author: r.author.clone(), at: r.at, body: r.body.clone(), anchor, resolved, voice_s: r.voice.as_ref().and_then(|v| f(v, "s")),
            replies: reps.iter().map(|x| (x.author.clone(), x.body.clone(), x.voice.as_ref().and_then(|v| f(v, "s")))).collect() });
    }
    list.sort_by(|a, b| tick_of(s, &a.anchor).partial_cmp(&tick_of(s, &b.anchor)).unwrap_or(std::cmp::Ordering::Equal).then(a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal)));
    let n = list.len();
    Ok((if mid { midi(s, &list) } else { csv(s, &list) }, n))
}

fn cell(v: &str) -> String { if v.contains(['"', ',', '\n', '\r']) { format!("\"{}\"", v.replace('"', "\"\"")) } else { v.to_string() } }

fn csv(s: &Song, list: &[Th]) -> Vec<u8> {
    // With a picture: its timecode at the comment's start and end, the frame, and a pin's box (parts of the frame from its top left).
    let pic = s.picture.video.as_ref().is_some_and(|v| v.is_object());
    let mut head: Vec<&str> = vec!["Number", "Status", "Start (Bars)", "Start (Time)", "End (Bars)", "End (Time)", "Track", "From", "Comment", "Voice Note", "Replies", "Posted"];
    if pic { head.extend(["Start (Timecode)", "End (Timecode)", "Frame", "Box X", "Box Y", "Box W", "Box H"]); }
    let mut rows: Vec<Vec<String>> = vec![head.iter().map(|x| x.to_string()).collect()];
    for (i, t) in list.iter().enumerate() {
        let song = t.anchor["k"] == "song";
        let (st, e) = (tick_of(s, &t.anchor), end_of(s, &t.anchor));
        let replies = t.replies.iter().map(|(a, b, v)| format!("{}: {}", name_of(a), one_line(&spoken(b, *v)))).collect::<Vec<_>>().join("\n");
        let track = track_of(s, &t.anchor).and_then(|id| s.tracks.iter().find(|x| x.id == id).map(|x| x.name.clone())).unwrap_or_default();
        rows.push(vec![(i + 1).to_string(), if t.resolved { "Resolved" } else { "Open" }.into(),
            if song { "Whole project".into() } else { bar(s, st) }, if song { String::new() } else { clock(s, st) },
            e.map_or(String::new(), |e| bar(s, e)), e.map_or(String::new(), |e| clock(s, e)),
            track, name_of(&t.author), t.body.clone(), t.voice_s.map_or(String::new(), vclock), replies, posted(t.at)]);
        if pic {
            let row = rows.last_mut().unwrap();
            let start = if song { None } else { crate::comments::picture_at(s, st) };
            row.push(start.as_ref().map_or(String::new(), |x| x.1.clone()));
            row.push(e.and_then(|e| crate::comments::picture_at(s, e)).map_or(String::new(), |x| x.1));
            row.push(start.as_ref().map_or(String::new(), |x| x.0.to_string()));
            match crate::comments::spot_of(s, &t.anchor) {
                Some(sp) => for v in [sp.x, sp.y, sp.w, sp.h] { row.push(num(js_round(v * 1e4) / 1e4)); },
                None => row.extend(std::iter::repeat_n(String::new(), 4)),
            }
        }
    }
    let text = rows.iter().map(|r| r.iter().map(|c| cell(c)).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\r\n");
    format!("\u{feff}{text}\r\n").into_bytes()
}

fn vlq(mut n: i64) -> Vec<u8> {
    let mut out = vec![(n & 0x7f) as u8];
    n >>= 7;
    while n != 0 { out.insert(0, ((n & 0x7f) | 0x80) as u8); n >>= 7; }
    out
}
fn meta(ty: u8, data: &[u8]) -> Vec<u8> { let mut v = vec![0xff, ty]; v.extend(vlq(data.len() as i64)); v.extend_from_slice(data); v }

fn midi(s: &Song, list: &[Th]) -> Vec<u8> {
    let map = togeda_project::edit::map_of(s);
    let tempo = |bpm: f64| { let us = js_round(60_000_000.0 / bpm) as i64; meta(0x51, &[((us >> 16) & 0xff) as u8, ((us >> 8) & 0xff) as u8, (us & 0xff) as u8]) };
    let mut events: Vec<(f64, Vec<u8>)> = vec![(0.0, meta(0x03, b"Comments")), (0.0, tempo(map.bpm0))];
    let mut from = 0.0;
    for p in &map.points {
        if p.ramp { let mut t = from + PPQ / 4.0; while t < p.tick { events.push((js_round(t), tempo(map.bpm_at(t)))); t += PPQ / 4.0; } }
        events.push((p.tick, tempo(p.bpm)));
        from = p.tick;
    }
    for (_, tick, n, d) in map.sig_starts() { events.push((js_round(tick), meta(0x58, &[n as u8, (d as f64).log2().round() as u8, 24, 8]))); }
    for (i, t) in list.iter().enumerate() {
        let end = end_of(s, &t.anchor);
        let range = match end { Some(e) => format!(" (to {})", bar(s, e)), None => if t.anchor["k"] == "song" { " (whole project)".into() } else { String::new() } };
        let full = format!("{} {}: {}", i + 1, name_of(&t.author), one_line(&spoken(&t.body, t.voice_s)));
        // slice(0, 120) counts UTF-16 units
        let (mut cut, mut units) = (String::new(), 0);
        for c in full.chars() { units += c.len_utf16(); if units > 120 { break; } cut.push(c); }
        // With a picture the marker also says the picture's timecode there.
        let tc = if t.anchor["k"] == "song" { None } else { crate::comments::picture_at(s, tick_of(s, &t.anchor)) };
        let at_tc = tc.map_or(String::new(), |x| format!(" @ {}", x.1));
        events.push((js_round(tick_of(s, &t.anchor)), meta(0x06, format!("{cut}{range}{at_tc}").as_bytes())));
    }
    events.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut track: Vec<u8> = vec![];
    let mut last = 0.0;
    for (at, ev) in &events { track.extend(vlq((at - last) as i64)); track.extend_from_slice(ev); last = *at; }
    track.push(0);
    track.extend(meta(0x2f, &[]));
    let mut out = b"MThd".to_vec();
    out.extend([0, 0, 0, 6, 0, 0, 0, 1, (PPQ as i64 >> 8) as u8, (PPQ as i64 & 0xff) as u8]);
    out.extend(b"MTrk");
    out.extend((track.len() as u32).to_be_bytes());
    out.extend(track);
    out
}
