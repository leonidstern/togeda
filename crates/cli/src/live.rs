//! `togeda watch`: what changes in a project as it happens (togeda.ts `watch` and `watchWindow`).
//! `watch <project>` follows the project's file (the window's edits, written a few seconds after they settle, and
//! agents' named runs); `watch <project> --window` follows the Togeda window's own events (.togeda-events.jsonl).
use crate::args::Args;
use crate::json::*;
use crate::jsonparse::parse_ordered;
use crate::project::{main_file_of, open, stamp, window_has};
use crate::view::{change_line, changes, looking};
use anyhow::{bail, Result};
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn say(text: &str) { let mut o = std::io::stdout().lock(); let _ = o.write_all(text.as_bytes()); let _ = o.flush(); }

/// `a.flags.timeout ? Number(a.flags.timeout) : 0`: a flag with no value is JavaScript's `true`, which is 1; text that
/// isn't a number is NaN, which waits for ever like no timeout.
fn timeout_of(a: &Args) -> f64 {
    match a.flags.get("timeout") {
        None => 0.0,
        Some(None) => 1.0,
        Some(Some(v)) => { let t = v.trim(); if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) } }
    }
}

pub fn watch_cmd(rest: &[String]) -> Result<()> {
    let a = Args::parse(rest);
    if a.pos.is_empty() { bail!("usage: togeda watch <project> [--once] [--timeout s] [--json] [--window]"); }
    let (json, once, timeout) = (a.has("json"), a.has("once"), timeout_of(&a));
    if a.has("window") { return watch_window(&a.pos[0], once, timeout, json); }
    watch(&a.pos[0], json, once, timeout)
}

type Key = (u64, i32);

/// The look at a project: its data and every change's (peer, counter) with the change's message.
struct Look { data: J, changes: Vec<(Key, Option<String>)> }
fn look(file: &str) -> Result<Look> {
    let o = open(file)?;
    let sg = o.ed.song();
    let d = looking(&o, &sg);
    let ch = crate::hist::all_changes(&o.ed.doc).into_iter().map(|c| ((c.peer, c.counter), c.msg)).collect();
    Ok(Look { data: d, changes: ch })
}

/// Seconds of the day in UTC, `new Date().toISOString().slice(11, 19)`.
fn utc_clock() -> String {
    let secs = (crate::util::now_ms() / 1000.0) as i64;
    let d = secs.rem_euclid(86400);
    format!("{:02}:{:02}:{:02}", d / 3600, d % 3600 / 60, d % 60)
}

/// `secs` from now; None (no deadline) when it is too long to be a time (no panic on 1e100).
fn deadline(secs: f64) -> Option<Instant> { Duration::try_from_secs_f64(secs).ok().and_then(|d| Instant::now().checked_add(d)) }

fn watch(path: &str, json: bool, once: bool, timeout: f64) -> Result<()> {
    let file = main_file_of(path)?;
    let fs = file.to_string_lossy().to_string();
    // (the stamp is read before the look, so a save in between shows up as a change)
    let first = stamp(&file);
    let mut prev = look(&fs)?;
    let mut seen = first;
    let mut known: HashSet<Key> = prev.changes.iter().map(|c| c.0).collect();
    let end = if timeout > 0.0 { deadline(timeout) } else { None };
    if !json && !once { say(&format!("watching {fs}\n")); }
    loop {
        std::thread::sleep(Duration::from_millis(300));
        if end.is_some_and(|e| Instant::now() > e) { say(&if json { format!("{}\n", obj(vec![("ok", J::Bool(true)), ("timeout", J::Bool(true))]).compact()) } else { "no change\n".to_string() }); return Ok(()); }
        let now = stamp(&file);
        if now.0 == seen.0 && now.1 == seen.1 { continue; }
        let Ok(next) = look(&fs) else { continue }; // mid-write: the next look (the stamp stays, so it is tried again)
        seen = now;
        let fresh: Vec<&(Key, Option<String>)> = next.changes.iter().filter(|c| !known.contains(&c.0)).collect();
        let mut by: Vec<String> = vec![];
        for c in &fresh { let b = c.1.as_ref().map_or("you".to_string(), |m| m.split(':').next().unwrap_or("").to_string()); if !by.contains(&b) { by.push(b); } }
        let mut runs: Vec<String> = vec![];
        for c in &fresh { if let Some(m) = c.1.as_ref().filter(|m| !m.is_empty()) { if !runs.contains(m) { runs.push(m.clone()); } } }
        for c in &next.changes { known.insert(c.0); }
        let chg = changes(&prev.data, &next.data);
        prev = next;
        if chg.is_empty() { continue; }
        let at = utc_clock();
        if json {
            say(&format!("{}\n", obj(vec![("at", s(at)), ("by", arr(by.into_iter().map(J::Str).collect())), ("runs", arr(runs.into_iter().map(J::Str).collect())), ("changes", arr(chg.iter().map(|c| s(change_line(c))).collect()))]).compact()));
        } else {
            say(&format!("{at}  {}\n{}\n", by.join(", "), chg.iter().map(|c| format!("  {}", change_line(c))).collect::<Vec<_>>().join("\n")));
        }
        if once { return Ok(()); }
    }
}

// ---------- the window's events ----------

/// `${x}` in a JavaScript template.
fn js_text(x: Option<&J>) -> String {
    match x {
        None => "undefined".into(),
        Some(J::Null) => "null".into(),
        Some(J::Str(t)) => t.clone(),
        Some(J::Num(v)) => num(*v),
        Some(J::Bool(b)) => b.to_string(),
        Some(J::Arr(a)) => a.iter().map(|e| match e { J::Null => String::new(), e => js_text(Some(e)) }).collect::<Vec<_>>().join(","),
        Some(J::Obj(_)) => "[object Object]".into(),
    }
}
fn truthy(x: Option<&J>) -> bool {
    match x { None | Some(J::Null) => false, Some(J::Bool(b)) => *b, Some(J::Num(v)) => *v != 0.0 && !v.is_nan(), Some(J::Str(t)) => !t.is_empty(), _ => true }
}

/// `new Date(ms).toTimeString().slice(0, 8)`: the local time of day.
fn local_clock(ms: f64) -> String {
    if !ms.is_finite() || ms.abs() > 8.64e15 { return "Invalid ".into(); }
    let t = (ms / 1000.0).floor() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm); }
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// One event as a line; None where the JavaScript line() throws (the line is skipped).
fn event_line(e: &J, json: bool) -> Option<String> {
    if json { return Some(e.compact()); }
    if matches!(e, J::Null) { return None; }
    let t = match e.get("at") { Some(J::Num(v)) => local_clock(*v), None | Some(J::Null) => local_clock(crate::util::now_ms()), Some(_) => "Invalid ".into() };
    let g = |k: &str| e.get(k);
    let what = match g("t") {
        Some(J::Str(k)) if k == "edit" => format!("edit: {}", js_text(g("what"))),
        Some(J::Str(k)) if k == "select" => {
            let tracks = match g("tracks") {
                Some(J::Arr(a)) if !a.is_empty() => a.iter().map(|x| match x { J::Null => String::new(), x => js_text(Some(x)) }).collect::<Vec<_>>().join(", "),
                Some(J::Str(x)) if !x.is_empty() => return None, // a string has no join()
                _ => String::new(),
            };
            let range = match g("range") { Some(r) if truthy(Some(r)) => format!("{}-{}", js_text(r.get("from")), js_text(r.get("to"))), _ => String::new() };
            let clips = if truthy(g("clips")) { format!("{} clips", js_text(g("clips"))) } else { String::new() };
            let notes = if truthy(g("notes")) { format!("{} notes", js_text(g("notes"))) } else { String::new() };
            let parts: Vec<String> = [tracks, range, clips, notes].into_iter().filter(|x| !x.is_empty()).collect();
            format!("selected: {}", if parts.is_empty() { "nothing".to_string() } else { parts.join(" · ") })
        }
        Some(J::Str(k)) if k == "play" => format!("play from bar {}", js_text(g("bar"))),
        Some(J::Str(k)) if k == "stop" => format!("stop at bar {}", js_text(g("bar"))),
        Some(J::Str(k)) if k == "position" => format!("playing bar {}", js_text(g("bar"))),
        Some(J::Str(k)) if k == "comment" => "comments changed (togeda comments)".into(),
        _ => e.compact(),
    };
    Some(format!("{t}  {what}"))
}

fn watch_window(path: &str, once: bool, timeout: f64, json: bool) -> Result<()> {
    let dir = main_file_of(path)?.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let file: PathBuf = dir.join(".togeda-events.jsonl");
    if !window_has(&dir) { eprintln!("the project isn't open in the Togeda app here yet: events start when it is"); }
    let mut pos = std::fs::metadata(&file).map_or(0, |m| m.len());
    let until = if timeout != 0.0 && !timeout.is_nan() { deadline(timeout.max(0.0)) } else { None };
    while until.is_none_or(|u| Instant::now() < u) {
        if let Ok(m) = std::fs::metadata(&file) {
            let size = m.len();
            if size < pos { pos = 0; } // trimmed: from its start
            if size > pos {
                let mut buf = vec![0u8; (size - pos) as usize];
                let read = std::fs::File::open(&file).and_then(|mut f| { f.seek(SeekFrom::Start(pos))?; f.read_exact(&mut buf) });
                if read.is_ok() {
                    if let Some(end) = buf.iter().rposition(|b| *b == b'\n') {
                        pos += (end + 1) as u64;
                        let text = String::from_utf8_lossy(&buf[..end]).to_string();
                        for l in text.split('\n') {
                            if l.trim().is_empty() { continue; }
                            let Some(e) = parse_ordered(l) else { continue };
                            let Some(line) = event_line(&e, json) else { continue };
                            say(&format!("{line}\n"));
                            if once { return Ok(()); }
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(t: &str) -> Option<String> { event_line(&parse_ordered(t).unwrap(), false).map(|l| l[l.find("  ").unwrap() + 2..].to_string()) }
    #[test]
    fn event_words() {
        assert_eq!(line(r#"{"t":"edit","what":"Undo Split","at":1}"#).unwrap(), "edit: Undo Split");
        assert_eq!(line(r#"{"t":"select","tracks":["a","b"],"range":{"from":"2","to":"4"},"clips":3}"#).unwrap(), "selected: a, b · 2-4 · 3 clips");
        assert_eq!(line(r#"{"t":"select","tracks":[]}"#).unwrap(), "selected: nothing");
        assert_eq!(line(r#"{"t":"play","bar":3}"#).unwrap(), "play from bar 3");
        assert_eq!(line(r#"{"t":"position","bar":4.5}"#).unwrap(), "playing bar 4.5");
        assert_eq!(line(r#"{"t":"zap","b":1}"#).unwrap(), r#"{"t":"zap","b":1}"#);
        assert_eq!(line(r#"{"t":"edit"}"#).unwrap(), "edit: undefined");
        assert!(line("null").is_none());
    }
    #[test]
    fn timeouts() {
        let t = |v: &[&str]| timeout_of(&Args::parse(&v.iter().map(|x| x.to_string()).collect::<Vec<_>>()));
        assert_eq!(t(&["p"]), 0.0); assert_eq!(t(&["p", "--timeout"]), 1.0); assert_eq!(t(&["p", "--timeout", "2.5"]), 2.5); assert!(t(&["p", "--timeout", "x"]).is_nan());
    }
}
