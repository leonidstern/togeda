//! `togeda patterns fill|fetch|repeats` (web/generative/groove.ts fetchGroove, fetchExpanded, indexRepeats and
//! lean.ts buildLean): the drummers' MIDI sets fetched to this computer on request, indexed, checked for repeats, and
//! distilled into the lean source. Material played by people (Google Magenta, CC BY 4.0); the credit goes with every
//! pattern. The download is the system's `curl`, the unpacking its `unzip` (`tar` on Windows), as Node uses
//! `fetch` and `unzip`.
use crate::gen::data_dir;
use crate::json::*;
use crate::jsonparse::parse_ordered;
use crate::util::{js_round, sha1_hex};
use anyhow::{anyhow, bail, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

const GMD_URL: &str = "https://storage.googleapis.com/magentadata/datasets/groove/groove-v1.0.0-midionly.zip";
const EGMD_URL: &str = "https://storage.googleapis.com/magentadata/datasets/e-gmd/v1.0.0/e-gmd-v1.0.0-midi.zip";
pub const EGMD_CREDIT: &str = "Expanded Groove MIDI Dataset, Callender, Hawthorne and Engel (Google Magenta), CC BY 4.0, https://magenta.tensorflow.org/datasets/e-gmd";
pub const GMD_CREDIT: &str = "Groove MIDI Dataset, Gillick, Roberts, Engel, Eck and Bamman (Google Magenta), CC BY 4.0, https://magenta.tensorflow.org/datasets/groove";

/// Node's readFileSync(…, "utf8") failing: its own words.
fn read_text(p: &Path) -> Result<String> {
    std::fs::read_to_string(p).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow!("ENOENT: no such file or directory, open '{}'", p.display()) } else { anyhow!("{}: {e}", p.display()) })
}
/// JavaScript's Number(text).
fn js_num(t: &str) -> f64 { let t = t.trim(); if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) } }
fn max1(x: f64) -> f64 { if x.is_nan() { x } else { x.max(1.0) } }

/// A set's zip downloaded into `dir` and unpacked there.
fn fetch_zip(url: &str, dir: &Path, zip_name: &str, what: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let zip = dir.join(zip_name);
    let out = Command::new("curl").args(["-sS", "-L", "-o"]).arg(&zip).args(["-w", "%{http_code}", url]).output().map_err(|_| anyhow!("fetch failed"))?;
    if !out.status.success() { bail!("fetch failed"); }
    let code: u32 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0);
    if !(200..300).contains(&code) { bail!("{what} download failed ({code})"); }
    let st = if cfg!(windows) { Command::new("tar").arg("-xf").arg(&zip).arg("-C").arg(dir).status() } else { Command::new("unzip").args(["-q", "-o"]).arg(&zip).arg("-d").arg(dir).status() };
    if !st.is_ok_and(|s| s.success()) { bail!("Command failed: {}", if cfg!(windows) { "tar" } else { "unzip" }); }
    Ok(zip)
}

fn pattern(fields: Vec<(&str, J)>) -> J { obj(fields) }
fn get_s(p: &J, k: &str) -> String { match p.get(k) { Some(J::Str(t)) => t.clone(), _ => String::new() } }
fn get_f(p: &J, k: &str) -> f64 { match p.get(k) { Some(J::Num(x)) => *x, _ => f64::NAN } }
fn set(p: &mut J, k: &str, v: J) {
    if let J::Obj(m) = p { match m.iter_mut().find(|e| e.0 == k) { Some(e) => e.1 = v, None => m.push((k.to_string(), v)) } }
}
fn cell<'a>(row: &[&'a str], i: usize) -> &'a str { row.get(i).copied().unwrap_or("") }

/// groove.ts fetchGroove: Groove MIDI's MIDI files downloaded and indexed.
pub fn fetch_groove() -> Result<String> {
    fetch_zip(GMD_URL, &data_dir().join("groove-midi"), "groove.zip", "Groove MIDI")?;
    index_groove()
}
pub fn index_groove() -> Result<String> {
    let root = data_dir().join("groove-midi").join("groove");
    let text = read_text(&root.join("info.csv"))?;
    let mut list: Vec<J> = vec![];
    for line in text.trim().lines().skip(1) {
        let c: Vec<&str> = line.split(',').collect();
        if cell(&c, 6) != "4-4" { continue; }
        let (id, style, bpm, dur) = (cell(&c, 2), cell(&c, 3), js_num(cell(&c, 4)), js_num(cell(&c, 9)));
        let bars = max1(js_round(dur * bpm / 240.0));
        let st = style.split('/').next().unwrap_or("");
        list.push(pattern(vec![("name", s(format!("gmd-{}", id.replace('/', "-")))), ("source", s("groove-midi")), ("kind", s("drums")), ("style", s(st)), ("bpm", n(bpm)), ("bars", n(bars)),
            ("fill", J::Bool(cell(&c, 5) == "fill")), ("tags", arr(vec![s(style), s(cell(&c, 5)), s(cell(&c, 0))])), ("file", s(root.join(cell(&c, 7)).to_string_lossy().to_string())), ("credit", s(GMD_CREDIT)), ("drummer", s(cell(&c, 0)))]));
    }
    std::fs::write(data_dir().join("groove-midi.json"), arr(list.clone()).compact())?;
    let mut styles: Vec<(String, usize)> = vec![];
    for p in &list { let st = get_s(p, "style"); match styles.iter_mut().find(|e| e.0 == st) { Some(e) => e.1 += 1, None => styles.push((st, 1)) } }
    styles.sort_by(|a, b| b.1.cmp(&a.1));
    let fills = list.iter().filter(|p| matches!(p.get("fill"), Some(J::Bool(true)))).count();
    Ok(format!("Groove MIDI: {} takes ({} grooves, {fills} fills): {}", list.len(), list.len() - fills, styles.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")))
}

/// groove.ts fetchExpanded: Expanded Groove MIDI; of a take's 43 files only the distinct ones are kept, tagged with their kits.
pub fn fetch_expanded() -> Result<String> {
    let dir = data_dir().join("e-gmd");
    let zip = fetch_zip(EGMD_URL, &dir, "e-gmd-midi.zip", "Expanded Groove MIDI")?;
    let _ = std::fs::remove_file(zip);
    index_expanded()
}
pub fn index_expanded() -> Result<String> {
    let root = data_dir().join("e-gmd").join("e-gmd-v1.0.0");
    let text = read_text(&root.join("e-gmd-v1.0.0.csv"))?;
    let rows: Vec<Vec<&str>> = text.trim().lines().skip(1).map(|l| l.split(',').collect()).collect();
    let mut by_hash: Vec<(String, usize, Vec<String>)> = vec![];
    for (ri, row) in rows.iter().enumerate() {
        let f = root.join(cell(row, 9));
        let kit = row.get(11..).map_or(String::new(), |k| k.join(","));
        if cell(row, 6) != "4-4" || !f.exists() { continue; }
        let h = sha1_hex(&std::fs::read(&f)?);
        match by_hash.iter_mut().find(|e| e.0 == h) { Some(e) => { e.2.push(kit); let _ = std::fs::remove_file(&f); } None => by_hash.push((h, ri, vec![kit])) }
    }
    let mut list: Vec<J> = vec![];
    for (_, ri, kits) in &by_hash {
        let row = &rows[*ri];
        let (drummer, id, style, bpm, ty, dur, midi) = (cell(row, 0), cell(row, 2), cell(row, 3), js_num(cell(row, 4)), cell(row, 5), js_num(cell(row, 7)), cell(row, 9));
        let variant = midi.strip_suffix(".midi").and_then(|m| { let d: String = m.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect(); let rest = &m[..m.len() - d.len()]; (!d.is_empty() && rest.ends_with('_')).then_some(d) }).unwrap_or_else(|| "1".into());
        let mut tags = vec![s(style), s(ty), s(drummer)];
        tags.extend(kits.iter().map(|k| s(format!("kit {k}"))));
        list.push(pattern(vec![("name", s(format!("egmd-{}-{variant}", id.replace('/', "-")))), ("source", s("e-gmd")), ("kind", s("drums")), ("style", s(style.split('/').next().unwrap_or(""))), ("bpm", n(bpm)),
            ("bars", n(max1(js_round(dur * bpm / 240.0)))), ("fill", J::Bool(ty == "fill")), ("tags", arr(tags)), ("file", s(root.join(midi).to_string_lossy().to_string())), ("credit", s(EGMD_CREDIT)), ("drummer", s(drummer))]));
    }
    std::fs::write(data_dir().join("e-gmd.json"), arr(list.clone()).compact())?;
    Ok(format!("Expanded Groove MIDI: {} distinct takes kept (of {}; the rest were the same notes for other kits), tagged with their kits (808 Simple, 909 Simple, Acoustic Kit…)", list.len(), rows.len()))
}

// ---------- Repeats ----------

/// Roland TD-11 (the sets' kit) to General MIDI.
fn td11(p: i64) -> i64 { match p { 22 => 42, 26 => 46, 40 => 38, 58 => 41, 59 => 51, 55 | 57 | 52 => 49, 53 => 51, 47 => 45, 50 => 48, 43 => 41, x => x } }

/// groove.ts barPrints: a bar's kick, snare and hats on the 16th grid as three 16-character rows (ghosts under velocity 40 left out).
fn bar_prints(file: &str) -> Result<Vec<String>> {
    let notes: Vec<crate::midi::SmfNote> = crate::midi::read_smf(&std::fs::read(file).map_err(|e| anyhow!("{file}: {e}"))?)?.into_iter().flat_map(|t| t.notes).collect();
    let end = notes.iter().fold(0.0f64, |m, x| m.max(x.t));
    let bars = ((end + 0.01) / 4.0).ceil().max(1.0) as usize;
    let mut rows: Vec<[[u8; 16]; 3]> = vec![[[b'.'; 16]; 3]; bars];
    for x in &notes {
        if x.v < 40 { continue; }
        let g = td11(x.p);
        let role = if g == 36 || g == 35 { 0 } else if [38, 39, 37, 40].contains(&g) { 1 } else if [42, 46, 44, 51, 53].contains(&g) { 2 } else { -1 };
        if role < 0 { continue; }
        let s16 = js_round(x.t * 4.0) as i64;
        let b = (s16 as f64 / 16.0).floor() as i64;
        if b >= 0 && (b as usize) < bars { rows[b as usize][role as usize][s16.rem_euclid(16) as usize] = b'x'; }
    }
    Ok(rows.iter().map(|r| r.iter().map(|x| String::from_utf8_lossy(x).to_string()).collect::<Vec<_>>().join("|")).collect())
}

struct Loop { bars: f64, at: f64, repeats: f64, key: String }
/// groove.ts markRepeats: each take's main loop and the groups of takes that share one, set in place.
fn mark_repeats(list: &mut [J]) -> (usize, usize, usize) {
    let mut by_key: Vec<(String, Vec<usize>)> = vec![];
    let mut loops = 0;
    for (pi, p) in list.iter_mut().enumerate() {
        let file = match p.get("file") { Some(J::Str(f)) if !f.is_empty() => f.clone(), _ => continue };
        if !Path::new(&file).exists() { continue; }
        let Ok(prints) = bar_prints(&file) else { continue };
        let mut best: Option<Loop> = None;
        for len in [1usize, 2] {
            // (key, n, at, last), in the order a key first shows
            let mut count: Vec<(String, f64, usize, i64)> = vec![];
            let mut i = 0;
            while i + len <= prints.len() {
                let k = prints[i..i + len].join("/");
                if k.contains('x') {
                    let at = match count.iter().position(|c| c.0 == k) { Some(j) => j, None => { count.push((k.clone(), 0.0, i, -(len as i64))); count.len() - 1 } };
                    if i as i64 - count[at].3 >= len as i64 { count[at].1 += 1.0; count[at].3 = i as i64; }
                }
                i += 1;
            }
            for (k, nn, at, _) in count {
                let cover = nn * len as f64;
                if nn >= 2.0 && best.as_ref().is_none_or(|b| cover > b.repeats * b.bars * 1.25) { best = Some(Loop { bars: len as f64, at: at as f64 + 1.0, repeats: nn, key: k }); }
            }
        }
        if let Some(b) = best {
            set(p, "loop", obj(vec![("bars", n(b.bars)), ("at", n(b.at)), ("repeats", n(b.repeats)), ("key", s(b.key.clone()))]));
            loops += 1;
            match by_key.iter_mut().find(|e| e.0 == b.key) { Some(e) => e.1.push(pi), None => by_key.push((b.key, vec![pi])) }
        }
    }
    let (mut groups, mut in_groups) = (0, 0);
    for (key, ps) in by_key {
        // Only loops with a kick or snare make takes "the same": a bar of ride alone is shared by half of jazz.
        let first = key.split('/').next().unwrap_or("");
        let mut it = first.split('|');
        let (kick, snare) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
        if ps.len() < 2 || (!kick.contains('x') && !snare.contains('x')) { continue; }
        groups += 1; in_groups += ps.len();
        let g = get_s(&list[ps[0]], "name");
        for (i, &pi) in ps.iter().enumerate() {
            let p = &mut list[pi];
            set(p, "group", s(g.clone()));
            set(p, "sameAs", n(ps.len() as f64));
            if i > 0 {
                let mut tags: Vec<J> = match p.get("tags") { Some(J::Arr(t)) => t.iter().filter(|t| !matches!(t, J::Str(x) if x == "same loop as another take")).cloned().collect(), _ => vec![] };
                tags.push(s("same loop as another take"));
                set(p, "tags", arr(tags));
            }
        }
    }
    (loops, groups, in_groups)
}

/// groove.ts indexRepeats: marks repeats in every indexed source and saves the indexes again.
pub fn index_repeats() -> Result<String> {
    let mut out = vec![];
    for name in ["groove-midi.json", "e-gmd.json"] {
        let f = data_dir().join(name);
        if !f.exists() { continue; }
        let text = read_text(&f)?;
        let Some(J::Arr(mut list)) = parse_ordered(&text) else { bail!("{name}: not a list") };
        let (loops, groups, in_groups) = mark_repeats(&mut list);
        std::fs::write(&f, arr(list.clone()).compact())?;
        out.push(format!("{}: {} takes, {loops} with a main loop, {groups} groups of takes sharing a loop ({in_groups} takes)", name.replace(".json", ""), list.len()));
    }
    Ok(if out.is_empty() { "nothing fetched yet: togeda patterns fetch".to_string() } else { out.join("\n") })
}

// ---------- Lean ----------

fn groove_pack(file: &str, bars: f64, from: f64) -> Result<Vec<J>> {
    let notes: Vec<crate::midi::SmfNote> = crate::midi::read_smf(&std::fs::read(file).map_err(|e| anyhow!("{file}: {e}"))?)?.into_iter().flat_map(|t| t.notes).collect();
    let (st, en) = ((from - 1.0) * 4.0, (from - 1.0) * 4.0 + bars * 4.0);
    let r3 = |x: f64| js_round(x * 1000.0) / 1000.0;
    Ok(notes.iter().filter(|x| x.t >= st && x.t < en).map(|x| arr(vec![n(td11(x.p) as f64), n(r3(x.t - st)), n(r3(x.d.clamp(0.05, 0.5))), n(x.v as f64)])).collect())
}

/// lean.ts buildLean: every distinct loop and fill of the sets here, their notes inside.
pub fn build_lean() -> Result<String> {
    let mut takes: Vec<J> = vec![];
    for id in ["groove-midi", "e-gmd"] {
        if let Some(J::Arr(l)) = std::fs::read_to_string(data_dir().join(format!("{id}.json"))).ok().and_then(|t| parse_ordered(&t)) {
            for mut p in l { set(&mut p, "source", s(id)); takes.push(p); }
        }
    }
    if takes.is_empty() { bail!("lean is made from the drummers' sets: togeda patterns fill groove-midi (and e-gmd) first"); }
    let (mut out, mut seen_loop, mut seen_fill): (Vec<J>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    let mut count: Vec<(String, usize)> = vec![];
    let mut nth = |k: String| -> usize { match count.iter_mut().find(|e| e.0 == k) { Some(e) => { e.1 += 1; e.1 } None => { count.push((k, 1)); 1 } } };
    for p in &takes {
        let file = match p.get("file") { Some(J::Str(f)) if !f.is_empty() => f.clone(), _ => continue };
        if !Path::new(&file).exists() { continue; }
        let (style, drummer) = (get_s(p, "style"), p.get("drummer").cloned());
        let credit = if get_s(p, "source") == "e-gmd" { EGMD_CREDIT } else { GMD_CREDIT };
        let truthy_fill = matches!(p.get("fill"), Some(J::Bool(true)));
        let dr_tag = match &drummer { Some(J::Str(d)) => d.clone(), _ => String::new() };
        let tail = |mut v: Vec<(&'static str, J)>| { if let Some(d) = &drummer { v.push(("drummer", d.clone())); } v };
        if truthy_fill {
            let Ok(prints) = bar_prints(&file) else { continue };
            let key = prints.join("/");
            if !key.contains('x') || seen_fill.contains(&key) { continue; }
            seen_fill.push(key);
            let bars = get_f(p, "bars").min(2.0);
            let notes = groove_pack(&file, bars, 1.0)?;
            let mut f = vec![("name", s(format!("lean-fill-{style}-{}", nth(format!("fill-{style}"))))), ("source", s("lean")), ("kind", s("drums")), ("style", s(style.clone())), ("bpm", n(get_f(p, "bpm"))), ("bars", n(bars)), ("fill", J::Bool(true)),
                ("tags", arr(vec![s(style.clone()), s("fill"), s(dr_tag)])), ("credit", s(credit))];
            f = tail(f);
            f.push(("notes", arr(notes)));
            out.push(obj(f));
        } else if let Some(l) = p.get("loop") {
            let key = get_s(l, "key");
            if seen_loop.contains(&key) { continue; }
            seen_loop.push(key);
            let notes = groove_pack(&file, get_f(l, "bars"), get_f(l, "at"))?;
            let mut f = vec![("name", s(format!("lean-{style}-{}", nth(style.clone())))), ("source", s("lean")), ("kind", s("drums")), ("style", s(style.clone())), ("bpm", n(get_f(p, "bpm"))), ("bars", n(get_f(l, "bars"))),
                ("tags", arr(vec![s(style.clone()), s("loop"), s(dr_tag)])), ("credit", s(credit))];
            f = tail(f);
            f.push(("notes", arr(notes)));
            out.push(obj(f));
        }
    }
    let text = arr(out.clone()).compact();
    std::fs::write(data_dir().join("lean.json"), &text)?;
    let loops = out.iter().filter(|x| !matches!(x.get("fill"), Some(J::Bool(true)))).count();
    Ok(format!("lean: {loops} distinct loops and {} distinct fills, from {} takes; {} MB", out.len() - loops, takes.len(), num(js_round(text.len() as f64 / 1e5) / 10.0)))
}
