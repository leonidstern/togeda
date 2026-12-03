//! `togeda conform <project> <new cut video> [--from <old cut video>]`: port of conform.ts (compareCuts, applyConform)
//! and togeda.ts conformTo. The new cut becomes the picture; every clip, automation point, section and comment moves
//! with the picture it was on. The cuts are compared frame by frame on togeda-picture's fingerprints (--prints).
use crate::args::Args;
use crate::ops_core::{Op, Out};
use crate::ops_picture::{home, nearest_rate, picture_bin, run_picture, NO_PICTURE};
use crate::project::Open;
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::path::Path;

const PRINT: usize = 16 * 9;
const COARSE: usize = 6;
const CLOSE: f64 = 4.5;
const SAME: f64 = 12.0;
const RATE: f64 = 48000.0;

pub struct Prints { pub at: Vec<f64>, pub data: Vec<u8> }

#[derive(Clone, Debug)]
pub struct Run { pub n0: i64, pub o0: i64, pub len: i64, pub moved: bool }
pub struct Comparison { pub runs: Vec<Run>, pub added: Vec<(i64, i64)>, pub removed: Vec<(i64, i64)>, pub old_frames: i64, pub new_frames: i64 }

struct Frames { n: i64, norm: Vec<u8>, mean: Vec<u8>, coarse: Vec<u8>, has: Vec<u8>, motion: Vec<f32> }

fn frames(p: &Prints, fps: f64) -> Frames {
    let count = p.at.len();
    let mut n: i64 = 0;
    for &t in &p.at { n = n.max(js_round(t * fps) as i64 + 1); }
    n = n.min(60 * 60 * 24 * 61);
    let nu = n as usize;
    let mut norm = vec![0u8; nu * PRINT];
    let mut mean = vec![0u8; nu];
    let mut coarse = vec![0u8; nu * COARSE];
    let mut has = vec![0u8; nu];
    for i in 0..count {
        let f = js_round(p.at[i] * fps);
        if f < 0.0 || f >= n as f64 { continue; }
        let f = f as usize;
        let src = &p.data[i * PRINT..(i + 1) * PRINT];
        let mut sum = 0.0;
        for &b in src { sum += b as f64; }
        let m = sum / PRINT as f64;
        let mut vr = 0.0;
        for &b in src { vr += (b as f64 - m).powi(2); }
        let sd = 16f64.max((vr / PRINT as f64).sqrt());
        let o = f * PRINT;
        for k in 0..PRINT { norm[o + k] = (js_round(128.0 + ((src[k] as f64 - m) / sd) * 40.0)).clamp(0.0, 255.0) as u8; }
        mean[f] = js_round(m) as u8;
        has[f] = 1;
        for r in 0..COARSE {
            let (rx, ry) = (r % 3, r / 3);
            let (mut s, mut c) = (0.0, 0.0);
            let y1 = 9.min(ry * 4 + 5);
            for y in ry * 4..y1 { for x in (rx * 16) / 3..((rx + 1) * 16) / 3 { s += norm[o + y * 16 + x] as f64; c += 1.0; } }
            coarse[f * COARSE + r] = js_round(s / c) as u8;
        }
    }
    for f in 1..nu {
        if has[f] == 0 && has[f - 1] != 0 {
            norm.copy_within((f - 1) * PRINT..f * PRINT, f * PRINT);
            coarse.copy_within((f - 1) * COARSE..f * COARSE, f * COARSE);
            mean[f] = mean[f - 1];
            has[f] = 2;
        }
    }
    let mut fr = Frames { n, norm, mean, coarse, has, motion: vec![0f32; nu] };
    for f in 0..n {
        let a = if f > 0 { dist(&fr, f, &fr, f - 1) } else { 255.0 };
        let b = if f + 1 < n { dist(&fr, f, &fr, f + 1) } else { 255.0 };
        fr.motion[f as usize] = a.min(b) as f32;
    }
    fr
}

fn dist(a: &Frames, i: i64, b: &Frames, j: i64) -> f64 {
    if i < 0 || j < 0 || i >= a.n || j >= b.n || a.has[i as usize] == 0 || b.has[j as usize] == 0 { return 255.0; }
    let mut d = 0.0;
    let (oa, ob) = (i as usize * PRINT, j as usize * PRINT);
    for k in 0..PRINT { d += (a.norm[oa + k] as f64 - b.norm[ob + k] as f64).abs(); }
    d / PRINT as f64 + 0.15 * (a.mean[i as usize] as f64 - b.mean[j as usize] as f64).abs()
}

fn same(a: &Frames, i: i64, b: &Frames, j: i64) -> bool {
    let d = dist(a, i, b, j);
    if d < CLOSE { return true; }
    if d >= SAME { return false; }
    d < a.motion[i as usize] as f64 * 0.5 || d <= dist(a, i, b, j - 1).min(dist(a, i, b, j + 1)) + 0.25
}

fn walk(a: &Frames, b: &Frames, mid: i64, delta: i64, from: i64, to: i64) -> (i64, i64, f64) {
    let (mut s, mut e) = (mid, mid + 1);
    while s > from && same(a, s - 1, b, s - 1 + delta) { s -= 1; }
    while e < to && same(a, e, b, e + delta) { e += 1; }
    let (mut d, mut k) = (0.0, 0.0);
    let step = 1.max((e - s) / 24);
    let mut j = s;
    while j < e { d += dist(a, j, b, j + delta); k += 1.0; j += step; }
    (s, e, d / k)
}

struct Got { delta: i64, s: i64, e: i64, d: f64 }

/// conform.ts compareCuts.
pub fn compare_cuts(old: &Prints, new: &Prints, fps: f64, new_cuts: &[f64]) -> Comparison {
    let a = frames(new, fps);
    let b = frames(old, fps);
    let mut runs: Vec<(i64, i64, i64)> = vec![];
    let mut added: Vec<(i64, i64)> = vec![];
    let mut bounds: Vec<i64> = vec![0];
    for t in new_cuts { let f = js_round(t * fps) as i64; if f > 0 && f < a.n { bounds.push(f); } }
    bounds.push(a.n);
    let mut todo: Vec<(i64, i64)> = vec![];
    for i in 0..bounds.len() - 1 { if bounds[i + 1] > bounds[i] { todo.push((bounds[i], bounds[i + 1])); } }
    let delta_near = |runs: &Vec<(i64, i64, i64)>, at: i64| -> i64 {
        let mut best: Option<(i64, i64)> = None; // (delta, gap)
        for r in runs {
            let gap = if at < r.0 { r.0 - at } else if at >= r.0 + r.2 { at - (r.0 + r.2) + 1 } else { 0 };
            if best.is_none_or(|bb| gap < bb.1) { best = Some((r.1 - r.0, gap)); }
        }
        best.map_or(0, |x| x.0)
    };
    let mut guard = 0;
    while !todo.is_empty() && guard < 20000 {
        guard += 1;
        todo.sort_by_key(|x| x.0);
        let (from, to) = todo.remove(0);
        let mid = (from + to).div_euclid(2);
        // Nothing matched around `mid`: one frame each side is new picture, and the rest is looked at again.
        let split_added = |todo: &mut Vec<(i64, i64)>, added: &mut Vec<(i64, i64)>, f0: i64, f1: i64, m: i64| {
            if f1 - f0 > 8 {
                let (x, y) = (f0.max(m - 1), f1.min(m + 2));
                added.push((x, y - x));
                if x > f0 { todo.push((f0, x)); }
                if y < f1 { todo.push((y, f1)); }
            } else { added.push((f0, f1 - f0)); }
        };
        if a.has[mid as usize] == 0 { added.push((from, to - from)); continue; }
        let mut cands: Vec<(i64, f64)> = vec![];
        let ca = mid as usize * COARSE;
        for j in 0..b.n {
            if b.has[j as usize] == 0 { continue; }
            let mut ok = true;
            for r in 0..COARSE { if !ok { break; } ok = (a.coarse[ca + r] as f64 - b.coarse[j as usize * COARSE + r] as f64).abs() < 14.0; }
            if !ok { continue; }
            if same(&a, mid, &b, j) { cands.push((j, dist(&a, mid, &b, j))); }
        }
        if cands.is_empty() { split_added(&mut todo, &mut added, from, to, mid); continue; }
        cands.sort_by(|x, y| (x.1 - y.1).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
        let near = delta_near(&runs, mid);
        let keep = cands.iter().position(|c| c.0 - mid == near);
        let mut tried: Vec<(i64, f64)> = cands.iter().take(300).cloned().collect();
        if let Some(k) = keep { if k >= 300 { tried.push(cands[k]); } }
        let walks: Vec<Got> = tried.iter().map(|c| { let delta = c.0 - mid; let (s, e, d) = walk(&a, &b, mid, delta, from, to); Got { delta, s, e, d } }).collect();
        let longest = walks.iter().map(|w| w.e - w.s).max().unwrap();
        let far: Vec<&Got> = walks.iter().filter(|w| (w.e - w.s) as f64 >= longest as f64 * 0.9).collect();
        let closest = far.iter().map(|w| w.d).fold(f64::INFINITY, f64::min);
        let kept = far.iter().find(|w| w.delta == near && w.d <= closest + 0.5);
        let pick: &Got = match kept {
            Some(k) => k,
            None => far.iter().skip(1).fold(far[0], |x, y| if y.d < x.d - 1e-9 || ((y.d - x.d).abs() <= 1e-9 && (y.delta - near).abs() < (x.delta - near).abs()) { y } else { x }),
        };
        let len = pick.e - pick.s;
        if len < 3.min(to - from) { split_added(&mut todo, &mut added, from, to, mid); continue; }
        runs.push((pick.s, pick.s + pick.delta, len));
        if pick.s > from { todo.push((from, pick.s)); }
        if pick.e < to { todo.push((pick.e, to)); }
    }
    for (f0, f1) in &todo { if f1 > f0 { added.push((*f0, f1 - f0)); } }
    runs.sort_by_key(|r| r.0);
    struct M { n0: i64, o0: i64, len: i64, best: i64 }
    let mut merged: Vec<M> = vec![];
    for r in &runs {
        let d = r.1 - r.0;
        let mut join = false;
        if let Some(last) = merged.last() {
            if r.0 - (last.n0 + last.len) <= 4 && (d - (last.o0 - last.n0)).abs() <= 2 {
                let used = if r.2 > last.best { d } else { last.o0 - last.n0 };
                let mut fits = true;
                let mut f = last.n0 + last.len;
                while f < r.0 { if dist(&a, f, &b, f + used) >= SAME { fits = false; break; } f += 1; }
                join = fits;
            }
        }
        if join {
            let last = merged.last_mut().unwrap();
            let end = r.0 + r.2;
            if r.2 > last.best { last.best = r.2; last.o0 = last.n0 + d; }
            last.len = end - last.n0;
        } else { merged.push(M { n0: r.0, o0: r.1, len: r.2, best: r.2 }); }
    }
    let cut_at = |f_: &Frames, f: i64| f <= 0 || f >= f_.n || dist(f_, f, f_, f - 1) >= SAME;
    for r in merged.iter_mut() {
        let score = |k: i64| -> i64 {
            if r.o0 + k < 0 { return -1; }
            (if cut_at(&a, r.n0) && cut_at(&b, r.o0 + k) { 1 } else { 0 }) + (if cut_at(&a, r.n0 + r.len) && cut_at(&b, r.o0 + k + r.len) { 1 } else { 0 })
        };
        let (mut shift, mut top) = (0, score(0));
        for k in [-1, 1, -2, 2] { let s = score(k); if s > top { top = s; shift = k; } }
        r.o0 += shift;
    }
    let mut i = added.len();
    while i > 0 {
        i -= 1;
        let ad = added[i];
        if merged.iter().any(|r| ad.0 >= r.n0 && ad.0 + ad.1 <= r.n0 + r.len) { added.remove(i); }
    }
    let nm = merged.len();
    let mut best = vec![0f64; nm];
    let mut prev = vec![-1i64; nm];
    for i in 0..nm {
        best[i] = merged[i].len as f64;
        for j in 0..i {
            if merged[j].o0 + merged[j].len <= merged[i].o0 && best[j] + merged[i].len as f64 > best[i] { best[i] = best[j] + merged[i].len as f64; prev[i] = j as i64; }
        }
    }
    let mut spine = std::collections::HashSet::new();
    let mut at: i64 = if nm > 0 { let mx = best.iter().cloned().fold(f64::NEG_INFINITY, f64::max); best.iter().position(|x| *x == mx).unwrap() as i64 } else { -1 };
    while at >= 0 { spine.insert(at); at = prev[at as usize]; }
    let out: Vec<Run> = merged.iter().enumerate().map(|(i, r)| Run { n0: r.n0, o0: r.o0, len: r.len, moved: !spine.contains(&(i as i64)) }).collect();
    added.sort_by_key(|x| x.0);
    let mut adds: Vec<(i64, i64)> = vec![];
    for ad in &added {
        if let Some(last) = adds.last_mut() { if last.0 + last.1 >= ad.0 { last.1 = last.1.max(ad.0 + ad.1 - last.0); continue; } }
        adds.push(*ad);
    }
    let mut shown = vec![false; b.n as usize];
    for r in &out { let (s, e) = (r.o0.max(0), (r.o0 + r.len).min(b.n)); for f in s..e { shown[f as usize] = true; } }
    let mut removed = vec![];
    let mut f = 0i64;
    while f < b.n {
        if shown[f as usize] { f += 1; continue; }
        let s = f;
        while f < b.n && !shown[f as usize] { f += 1; }
        removed.push((s, f - s));
    }
    Comparison { runs: out, added: adds, removed, old_frames: b.n, new_frames: a.n }
}

pub fn unchanged(c: &Comparison) -> bool { c.runs.len() == 1 && c.runs[0].n0 == 0 && c.runs[0].o0 == 0 && c.added.is_empty() && c.removed.is_empty() }

fn read_prints(path: &Path) -> Result<Prints> {
    let b = std::fs::read(path)?;
    let rec = 8 + 144;
    let n = b.len() / rec;
    let mut at = Vec::with_capacity(n);
    let mut data = Vec::with_capacity(n * 144);
    for i in 0..n {
        at.push(f64::from_le_bytes(b[i * rec..i * rec + 8].try_into().unwrap()));
        data.extend_from_slice(&b[i * rec + 8..(i + 1) * rec]);
    }
    Ok(Prints { at, data })
}

fn picture_info(file: &Path, prints_to: &Path) -> Result<Value> {
    let exe = picture_bin().ok_or_else(|| anyhow!(NO_PICTURE))?;
    let raw = run_picture(&exe, &[file.to_string_lossy().to_string(), "--prints".into(), prints_to.to_string_lossy().to_string()]);
    let v: Value = serde_json::from_str(raw.trim()).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(e) = v.get("error").filter(|e| !e.is_null() && *e != "") {
        bail!("{}: {}", file.file_name().map_or(String::new(), |f| f.to_string_lossy().to_string()), e.as_str().map_or_else(|| e.to_string(), str::to_string));
    }
    Ok(v)
}

fn conform(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = o.ed.song();
    let Some(old) = sg.picture.video.clone().filter(|v| v.is_object()) else { bail!("the project has no picture yet: togeda picture <video> --to <project> --attach") };
    let old_name = old["name"].as_str().unwrap_or("").to_string();
    let file = a.pos.first().map(|p| home(p)).unwrap_or_default();
    if file.as_os_str().is_empty() || !file.exists() { bail!("conform <project> <new cut video> [--from <old cut video>]"); }
    let from = match a.str("from") { Some(f) => home(&f), None => o.dir.join("Picture").join(&old_name) };
    if !from.exists() { bail!("the project's picture isn't on this computer ({}): --from <old cut video>", from.display()); }
    if crate::util::resolve(&from.to_string_lossy()) == crate::util::resolve(&file.to_string_lossy()) { bail!("that's the cut the project has now"); }
    let tmp = std::env::temp_dir().join(format!("togeda-conform-{}-{}", std::process::id(), o.ed.new_id()));
    std::fs::create_dir_all(&tmp)?;
    let r = (|| -> Result<Out> {
        let was = picture_info(&from, &tmp.join("old.prints"))?;
        let v = picture_info(&file, &tmp.join("new.prints"))?;
        let g = |x: &Value, k: &str| x.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
        let rate = nearest_rate(g(&v, "fps"), false);
        let fps = rate.fps;
        if (nearest_rate(g(&was, "fps"), false).fps - fps).abs() > 1e-6 { bail!("the cuts' frame rates differ ({} and {} fps): conform needs the same rate", crate::json::num(g(&was, "fps")), crate::json::num(g(&v, "fps"))); }
        let vcuts: Vec<f64> = v.get("cuts").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
        let c = compare_cuts(&read_prints(&tmp.join("old.prints"))?, &read_prints(&tmp.join("new.prints"))?, fps, &vcuts);
        let base = file.file_name().map_or(String::new(), |f| f.to_string_lossy().to_string());
        if unchanged(&c) { o.read_only = true; return Ok(Out::Text(format!("{base} has the same picture as {old_name}, frame for frame: nothing to conform"))); }
        if o.ed.time_shut() { bail!("conform moves every track and the tempo map: a protected track or tempo track stops it (unprotect it first); nothing saved"); }
        let id = o.ed.new_id();
        let size = std::fs::metadata(&file).map(|m| m.len() as f64).unwrap_or(0.0);
        let video = serde_json::json!({ "id": id, "name": base, "size": size, "dur": g(&v, "dur"), "w": g(&v, "w"), "h": g(&v, "h"), "tc": js_round(g(&v, "tc") * fps), "by": if o.agent.is_empty() { "Agent".to_string() } else { o.agent.clone() } });
        o.ed.add_video_version(&video, Some((rate.fps, rate.df)));
        if !vcuts.is_empty() { o.ed.set_video_cuts(&id, &vcuts); }
        apply_conform(o, &c);
        o.ed.doc.commit();
        if !crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) {
            let dest = o.dir.join("Picture").join(&base);
            let same_file = crate::util::resolve(&file.to_string_lossy()) == crate::util::resolve(&dest.to_string_lossy());
            let same_size = dest.exists() && std::fs::metadata(&dest).map(|m| m.len()).ok() == std::fs::metadata(&file).map(|m| m.len()).ok();
            if !same_file && !same_size {
                std::fs::create_dir_all(dest.parent().unwrap())?;
                let part = format!("{}.part", dest.display());
                std::fs::copy(&file, &part)?;
                std::fs::rename(&part, &dest)?;
            }
        }
        let kept = c.runs.iter().filter(|r| !r.moved).count();
        let moved = c.runs.iter().filter(|r| r.moved).count();
        let pl = |n: usize| if n == 1 { "" } else { "es" };
        let mut lines = vec![format!("conformed to {base} from {old_name}: {kept} stretch{} in order, {moved} moved, {} new, {} taken out", pl(kept), c.added.len(), c.removed.len())];
        for x in &c.added { lines.push(format!("  new picture at {} s ({} frames): silence there", to_fixed(x.0 as f64 / fps, 2), x.1)); }
        for x in &c.removed { lines.push(format!("  taken out: {} frames from {} s of the old cut, with its audio", x.1, to_fixed(x.0 as f64 / fps, 2))); }
        for r in c.runs.iter().filter(|r| r.moved) { lines.push(format!("  moved: {} frames from {} s to {} s, its audio with it", r.len, to_fixed(r.o0 as f64 / fps, 2), to_fixed(r.n0 as f64 / fps, 2))); }
        Ok(Out::Text(lines.join("\n")))
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

/// conform.ts applyConform: every clip, automation point, section and comment moves with the picture it was on.
fn apply_conform(o: &mut Open, c: &Comparison) {
    let sg = o.ed.song();
    let map = sg.tempo.clone().expect("tempo map");
    let fps = sg.picture.rate.as_ref().and_then(|r| r.get(0).and_then(Value::as_f64)).map_or(24000.0 / 1001.0, |f| nearest_rate(f, false).fps);
    let at = sg.picture.at.max(0.0);
    let sec_of = |tick: f64| map.frame_at(tick) / RATE;
    let tick_of = |sec: f64| map.tick_at(sec * RATE);
    let tick_at = |sec: f64| (tick_of(sec) - 1e-6).ceil();
    let f_ = |f: i64| tick_at(at + f as f64 / fps);
    let mut spine: Vec<&Run> = c.runs.iter().filter(|r| !r.moved).collect();
    spine.sort_by_key(|r| r.n0);
    let mut moved: Vec<&Run> = c.runs.iter().filter(|r| r.moved).collect();
    moved.sort_by_key(|r| r.n0);
    let mut notes: Vec<(String, f64)> = vec![];
    for r in &moved {
        let (s, e, to) = (f_(r.o0), f_(r.o0 + r.len), f_(r.n0));
        for (id, t) in o.ed.time_comment_ticks() { if t >= s && t < e { notes.push((id, to + (t - s))); } }
    }
    let mut marks: Vec<(String, f64)> = vec![];
    for r in &moved {
        let (s, e, to) = (f_(r.o0), f_(r.o0 + r.len), f_(r.n0));
        for m in &sg.markers { if m.tick >= s && m.tick < e { marks.push((m.id.clone(), to + (m.tick - s))); } }
    }
    let mut song_end = 0f64;
    for cl in &sg.clips { song_end = song_end.max(cl.span.s + togeda_project::edit::length_ticks(&sg, cl)); }
    let mut end = song_end.max(f_(c.old_frames)).max(f_(c.new_frames));
    for m in &sg.markers { end = end.max(m.tick); }
    end += tick_of(60.0);
    let mut hold = end;
    let mut holds: Vec<(i64, i64, f64, f64)> = vec![];
    for r in &moved {
        let (s, e) = (f_(r.o0), f_(r.o0 + r.len));
        o.ed.copy_song_range(s, e, hold, None);
        holds.push((r.n0, r.len, hold, e - s));
        hold += e - s;
    }
    let hold_start = end;
    let mut net = 0f64;
    let mut i = spine.len() as i64;
    while i >= 0 {
        let iu = i as usize;
        let old_a = if i == 0 { 0 } else { spine[iu - 1].o0 + spine[iu - 1].len };
        let old_b = if iu == spine.len() { c.old_frames } else { spine[iu].o0 };
        let new_a = if i == 0 { 0 } else { spine[iu - 1].n0 + spine[iu - 1].len };
        let new_b = if iu == spine.len() { c.new_frames } else { spine[iu].n0 };
        let pos = f_(old_a);
        if old_b > old_a { let e = f_(old_b); o.ed.delete_time(pos, e); net -= e - pos; }
        if new_b > new_a { let len = tick_at(sec_of(pos) + (new_b - new_a) as f64 / fps) - pos; o.ed.insert_time(pos, len); net += len; }
        i -= 1;
    }
    let mut drift = net;
    for h in &holds {
        let (to, room) = (f_(h.0), f_(h.0 + h.1) - f_(h.0));
        o.ed.copy_song_range(h.2 + drift, h.2 + drift + h.3, to, None);
        o.ed.delete_time(to + h.3, to + h.3 + room);
        drift += h.3 - room;
    }
    if !holds.is_empty() { o.ed.delete_time(hold_start + drift, hold + drift); }
    if !notes.is_empty() { o.ed.place_comments(&notes); }
    for m in &marks { o.ed.set_marker(&m.0, Some(m.1), None, None); }
}

pub const OPS_CONFORM: &[Op] = &[
    Op { name: "conform", usage: "conform <project> <new cut video> [--from <old cut video>]", write: true,
        help: "Add New Cut and Conform (Mac): compares the new cut with the project's picture frame by frame, moves clips, automation, sections and comments per shot, and makes the new cut the picture (Picture/)", run: conform },
];
