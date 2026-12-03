//! `togeda picture <video | file.svg | file.html | file.cut> [--frames <dir>] [--to <project> [--attach] [--markers]]`
//! (togeda.ts, Leo 2026-11-28): a video's rate, timecode, cuts and a still per shot (togeda-picture, Mac), or a code
//! picture's own numbers; with `--to`, where each cut falls in the project, `--attach` makes it the project's picture
//! (and copies it into Picture/), `--markers` puts a section at each cut.
use crate::args::Args;
use crate::cut_list::{is_code_name, read_code};
use crate::json::{arr, n, num, obj, s, J};
use crate::project::{open, save, Open};
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use togeda_video::timecode::{frames_to_tc, Rate};

const RATE: f64 = 48000.0;

/// The listed rate nearest to `fps` (timecode.ts nearestRate with no drop frame).
pub fn nearest_rate(fps: f64, df: bool) -> Rate {
    const RATES: [(f64, bool); 10] = [(24000.0 / 1001.0, false), (24.0, false), (25.0, false), (30000.0 / 1001.0, false), (30000.0 / 1001.0, true),
        (30.0, false), (50.0, false), (60000.0 / 1001.0, false), (60000.0 / 1001.0, true), (60.0, false)];
    let mut best = RATES[1].0;
    for (r, _) in RATES { if (r - fps).abs() < (best - fps).abs() - 1e-9 { best = r; } }
    let nom = best.round();
    Rate { fps: best, df: df && nom % 30.0 == 0.0 && (best - nom).abs() > 0.01 }
}

/// `home()` of togeda.ts: `~` is the home folder, then `path.resolve`.
pub fn home(p: &str) -> PathBuf {
    let q = match (p.strip_prefix('~'), std::env::var("HOME")) { (Some(r), Ok(h)) if r.is_empty() || r.starts_with('/') => format!("{h}{r}"), _ => p.to_string() };
    resolve(&q)
}

/// togeda-picture: TOGEDA_PICTURE, else the repo's own builds (as togeda.ts `builtTool`).
pub fn picture_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TOGEDA_PICTURE") { if !p.is_empty() { return Some(PathBuf::from(p)); } }
    let name = if cfg!(windows) { "togeda-picture.exe" } else { "togeda-picture" };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    [root.join("build-bridge").join(name), root.join("build").join(name), root.join("build/Release").join(name)].into_iter().find(|p| p.is_file())
}
pub const NO_PICTURE: &str = "no togeda-picture (Mac only): cmake --build build-bridge --target togeda-picture";

/// One run of togeda-picture: its stdout (also when it exits with an error), stderr passed on.
pub fn run_picture(exe: &Path, args: &[String]) -> String {
    match Command::new(exe).args(args).stdin(Stdio::null()).stderr(Stdio::inherit()).output() { Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(), Err(_) => String::new() }
}

fn envelope(cmd: &str, as_json: bool, dry: bool, result: J) -> String {
    let mut o = vec![("ok", J::Bool(true)), ("command", s(cmd)), ("result", result)];
    if dry { o.push(("dryRun", J::Bool(true))); }
    let _ = as_json;
    obj(o).compact()
}

/// nameCommits: every commit of this run is "<agent>: <what>" (with the asking thread, when there is one).
fn name_commits(o: &mut Open, agent: &str, what: &str) -> loro::Subscription {
    let t = std::env::var("TOGEDA_THREAD").ok().filter(|t| !t.is_empty() && t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    let re = t.map_or(String::new(), |t| format!(" (re: comment {t})"));
    let keep = (crate::project::NAME_MAX + 50).saturating_sub(re.len());
    let msg = format!("{}{re}", format!("{agent}: {what}").chars().take(keep).collect::<String>());
    o.ed.doc.set_record_timestamp(true);
    o.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&msg); true }))
}

fn bar_at(o: &Open, frames: f64) -> String {
    let song = o.ed.song();
    let tick = song.tempo.as_ref().expect("tempo map").tick_at(frames);
    crate::view::bar(&song, tick)
}

/// A copy into the project folder's Picture/, never half a file under the name the window looks for.
fn copy_in(file: &Path, dest: &Path, skip_same_size: bool) -> Result<()> {
    if resolve(&file.to_string_lossy()) == resolve(&dest.to_string_lossy()) { return Ok(()); }
    if skip_same_size && dest.exists() && std::fs::metadata(dest)?.len() == std::fs::metadata(file)?.len() { return Ok(()); }
    if let Some(d) = dest.parent() { std::fs::create_dir_all(d)?; }
    let part = PathBuf::from(format!("{}.part", dest.display()));
    std::fs::copy(file, &part)?;
    std::fs::rename(&part, dest)?;
    Ok(())
}

fn utf16_len(t: &str) -> f64 { t.encode_utf16().count() as f64 }

pub fn picture(rest: &[String], agent: &str, as_json: bool, dry: bool) -> Result<String> {
    let a = Args::parse(rest);
    let file = a.pos.first().map(|p| home(p)).unwrap_or_default();
    let usage = "usage: togeda picture <video> [--frames <dir>] [--to <project> [--attach] [--markers]]";
    if a.pos.is_empty() || a.pos[0].is_empty() || !file.exists() { bail!("{usage}"); }
    let base = basename(&file);
    if is_code_name(&base) {
        let text = std::fs::read_to_string(&file)?;
        let r = read_code(&base, &text).map_err(|e| if e.starts_with(crate::cut_list::FPS_REFUSED) { crate::util::usage(format!("{base}: {e}")) } else { anyhow!("{base}: {e}") })?;
        let rate = nearest_rate(r.fps, false);
        let mut cuts: Vec<(usize, f64, Option<String>)> = r.cuts.iter().enumerate().map(|(i, t)| (i + 2, *t, None)).collect();
        let mut attached: Option<String> = None;
        if let Some(to) = a.str("to") {
            let mut o = open(&to)?;
            for c in cuts.iter_mut() { c.2 = Some(bar_at(&o, c.1 * RATE)); }
            if a.has("attach") || a.has("markers") {
                o.agent = agent.to_string(); o.what = format!("picture {base}");
                let what = o.what.clone();
                let _names = name_commits(&mut o, agent, &what);
                if a.has("attach") {
                let now = o.ed.song().picture.video.clone().filter(|v| v.is_object());
                let name: String = String::from_utf16_lossy(&base.encode_utf16().take(255).collect::<Vec<u16>>());
                let size = utf16_len(&text);
                let rate_t = (rate.fps, rate.df);
                match now.as_ref().filter(|v| v.get("code").is_some_and(|c| !c.is_null() && c != "") && v["name"].as_str() == Some(name.as_str())) {
                    Some(now) => {
                        let id = now["id"].as_str().unwrap_or("").to_string();
                        o.ed.set_video_code(&id, &text);
                        let mut v = now.clone();
                        v["code"] = Value::from(r.kind); v["dur"] = Value::from(r.dur); v["w"] = Value::from(r.w); v["h"] = Value::from(r.h); v["size"] = Value::from(size);
                        o.ed.update_video(&v);
                        o.ed.set_video_rate(rate_t);
                        o.ed.set_video_cuts(&id, &r.cuts);
                        attached = Some("updated: the open window plays the new version on the same frame".into());
                    }
                    None => {
                        let id = o.ed.new_id();
                        let v = serde_json::json!({ "id": id, "name": name, "size": size, "dur": r.dur, "w": r.w, "h": r.h, "tc": 0, "by": agent, "code": r.kind });
                        o.ed.set_video_code(&id, &text);
                        if now.is_some() { o.ed.add_video_version(&v, Some(rate_t)); } else { o.ed.set_video(Some(&v), Some(rate_t)); }
                        if !r.cuts.is_empty() { o.ed.set_video_cuts(&id, &r.cuts); }
                        attached = Some(format!("the project's picture now{}", if now.is_some() { " (a new cut; the one before stays in Picture Cut)" } else { "" }));
                    }
                }
                }
                if a.has("markers") {
                    o.ed.add_marker(0.0, "Shot 1");
                    for c in &cuts {
                        let tick = o.ed.song().tempo.as_ref().expect("tempo map").tick_at(c.1 * RATE);
                        o.ed.add_marker(tick, &format!("Shot {}", c.0));
                    }
                }
                o.ed.doc.commit();
                drop(_names);
                if !dry {
                    // (a run asked from a comment checks the project before its file goes in, as the save would)
                    crate::project::writable(&o.file, &o.name)?;
                    if a.has("attach") { copy_in(&file, &o.dir.join("Picture").join(&base), false)?; }
                    save(&mut o)?;
                }
            }
        }
        let size = format!("{}x{}", num(r.w), num(r.h));
        if as_json {
            let mut v = vec![("file", s(&base)), ("kind", s(r.kind)), ("size", s(&size)), ("fps", n(rate.fps)), ("seconds", n(r.dur)),
                ("cuts", arr(cuts.iter().map(|c| { let mut x = vec![("shot", n(c.0 as f64)), ("at", n(c.1))]; if let Some(b) = &c.2 { x.push(("bar", s(b))); } obj(x) }).collect()))];
            if let Some(t) = &attached { v.push(("attached", s(t))); }
            return Ok(envelope("picture", as_json, dry, obj(v)));
        }
        let mut lines = vec![format!("{base}  {}  {size}  {} fps  {} s", match r.kind { "svg" => "SVG animation", "cut" => "cut list", _ => "HTML page" }, num(rate.fps), num(r.dur))];
        for c in &cuts { lines.push(format!("cut to shot {} at {} s{}", c.0, num(c.1), c.2.as_ref().map_or(String::new(), |b| format!("  bar {b}")))); }
        if let Some(t) = &attached { lines.push(format!("attached: {t}")); }
        return Ok(lines.join("\n"));
    }
    let exe = picture_bin().ok_or_else(|| anyhow!(NO_PICTURE))?;
    let mut targs = vec![file.to_string_lossy().to_string()];
    if let Some(f) = a.str("frames") { targs.extend(["--frames".into(), resolve(&f).to_string_lossy().to_string()]); }
    let raw = run_picture(&exe, &targs);
    let v: Value = serde_json::from_str(raw.trim()).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(e) = v.get("error").filter(|e| !e.is_null() && *e != "") { bail!("{base}: {}", e.as_str().map_or_else(|| e.to_string(), str::to_string)); }
    let f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let rate = nearest_rate(f("fps"), false);
    let tc_frames = js_round(f("tc") * rate.fps);
    let tc_of = |sec: f64| frames_to_tc((tc_frames + js_round(sec * rate.fps)) as i64, rate);
    let vcuts: Vec<f64> = v.get("cuts").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    let frames_list: Vec<String> = v.get("frames").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let size = format!("{}x{}", num(f("w")), num(f("h")));
    let fps_out = js_round(f("fps") * 1000.0) / 1000.0;
    let mut cuts: Vec<(usize, f64, String, Option<String>)> = vcuts.iter().enumerate().map(|(i, t)| { let at = js_round(t * 1000.0) / 1000.0; (i + 2, at, tc_of(*t), None) }).collect();
    let start_tc = tc_of(0.0);
    let mut attached: Option<String> = None;
    if let Some(to) = a.str("to") {
        let mut o = open(&to)?;
        for c in cuts.iter_mut() { c.3 = Some(bar_at(&o, c.1 * RATE)); }
        if a.has("attach") || a.has("markers") {
            o.agent = agent.to_string(); o.what = format!("picture {base}");
            let what = o.what.clone();
            let names = name_commits(&mut o, agent, &what);
            if a.has("attach") {
                let id = o.ed.new_id();
                let video = serde_json::json!({ "id": id, "name": base, "size": f("size"), "dur": f("dur"), "w": f("w"), "h": f("h"), "tc": tc_frames, "by": agent });
                o.ed.set_video(Some(&video), Some((rate.fps, rate.df)));
                if !vcuts.is_empty() { o.ed.set_video_cuts(&id, &vcuts); }
                attached = Some(format!("the project's picture now; the Togeda window plays it from Picture/{base}"));
            }
            if a.has("markers") {
                o.ed.add_marker(0.0, "Shot 1");
                for c in &cuts {
                    let tick = o.ed.song().tempo.as_ref().expect("tempo map").tick_at(c.1 * RATE);
                    o.ed.add_marker(tick, &format!("Shot {}", c.0));
                }
            }
            o.ed.doc.commit();
            drop(names);
            // The file first, then the song: a window that takes the song in finds the file there.
            // (a run asked from a comment checks the project before its file goes in, as the save would)
            if !dry { crate::project::writable(&o.file, &o.name)?; }
            if !dry && a.has("attach") { copy_in(&file, &o.dir.join("Picture").join(&base), true)?; }
            if !dry { save(&mut o)?; }
        }
    }
    if as_json {
        let mut x = vec![("file", s(&base)), ("size", s(&size)), ("fps", n(fps_out)), ("seconds", n(f("dur"))), ("startTimecode", s(&start_tc)),
            ("cuts", arr(cuts.iter().map(|c| { let mut y = vec![("shot", n(c.0 as f64)), ("at", n(c.1)), ("timecode", s(&c.2))]; if let Some(b) = &c.3 { y.push(("bar", s(b))); } obj(y) }).collect())),
            ("frames", arr(frames_list.iter().map(s).collect()))];
        if let Some(t) = &attached { x.push(("attached", s(t))); }
        return Ok(envelope("picture", as_json, dry, obj(x)));
    }
    let mut lines = vec![format!("{base}  {size}  {} fps  {} s  starts {start_tc}", num(fps_out), num(f("dur")))];
    for c in &cuts { lines.push(format!("cut to shot {} at {} s  {}{}", c.0, num(c.1), c.2, c.3.as_ref().map_or(String::new(), |b| format!("  bar {b}")))); }
    if !frames_list.is_empty() { lines.push(format!("stills: {}", frames_list.join("  "))); }
    if let Some(t) = &attached { lines.push(format!("attached: {t}")); }
    Ok(lines.join("\n"))
}


