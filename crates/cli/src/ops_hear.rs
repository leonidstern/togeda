//! The global commands that read audio and music: `music` (togeda.ts: a reference as tempo, key, chords, sections,
//! groove, energy, motifs, bass and top line, with --sections-to, --groove-to, --build and --drums-to). They take no
//! project argument; the ones that write open the project themselves and save it, as `openKept`/`saveKept` do.
use crate::util::{r1};
use crate::args::Args;
use crate::json::*;
use crate::ops_core::Out;
use crate::ops_midi::home;
use crate::ops_project::parse_j;
use crate::project::{open, Open};
use crate::util::{basename, js_round, to_fixed};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;

pub type Wrap<'a> = &'a dyn Fn(J, Option<&Vec<crate::view::Change>>) -> String;

/// `togeda <cmd> …` for the commands of this file; None for any other word.
pub fn global(cmd: &str, rest: &[String], agent: &str, dry: bool, as_json: bool, wrap: Wrap) -> Option<Result<String>> {
    match cmd {
        "music" => Some(music(rest, agent, dry, as_json, wrap)),
        "patterns" => Some(patterns(rest, agent, dry, as_json, wrap)),
        "similar" => Some(similar(rest, as_json)),
        "sounds" => Some(sounds(rest, agent, dry, as_json, wrap)),
        _ => None,
    }
}

// ---------- small readers on ordered JSON ----------

fn f(j: Option<&J>) -> f64 { match j { Some(J::Num(x)) => *x, _ => f64::NAN } }
fn st(j: Option<&J>) -> String { match j { Some(J::Str(t)) => t.clone(), Some(J::Num(x)) => num(*x), _ => "undefined".into() } }
fn list(j: Option<&J>) -> Vec<J> { match j { Some(J::Arr(a)) => a.clone(), _ => vec![] } }
fn truthy_num(x: Option<f64>) -> bool { x.is_some_and(|v| v != 0.0 && !v.is_nan()) }
fn fixed(x: f64, d: usize) -> String { to_fixed(x, d) }

/// togeda-render's answer as ordered JSON (the Node CLI's `renderJson`; reads aren't kept in ~/.togeda/cache here).
fn render_ordered(args: &[&str]) -> Result<J> {
    let bin = crate::hits::render_bin()?;
    let out = std::process::Command::new(&bin).args(args).output().map_err(|e| anyhow!("can't run {}: {e}", bin.display()))?;
    if !out.status.success() { bail!("Command failed: {} {}\n{}", bin.display(), args.join(" "), String::from_utf8_lossy(&out.stderr)); }
    parse_j(String::from_utf8_lossy(&out.stdout).trim())
}

// ---------- music ----------

struct Stretch { at: f64, bpm: f64, sure: f64, rival: f64 }
const UNSURE: f64 = 0.2;
fn min_sec(sec: f64) -> String { format!("{}:{:0>2}", (sec / 60.0).floor(), num((sec % 60.0).floor())) }
/// togeda.ts tempoWords.
fn tempo_words(bpm: Option<f64>, stretches: &[Stretch]) -> String {
    let Some(bpm) = bpm.filter(|b| *b != 0.0) else { return "free time (no steady beat)".into() };
    let one = |x: &Stretch, b: f64| format!("{} BPM{}", num(r1(b)), if x.sure < UNSURE { format!(" (unsure: {} fits almost as well)", num(r1(x.rival))) } else { String::new() });
    let long: Vec<&Stretch> = stretches.iter().enumerate().filter(|(i, x)| stretches.get(i + 1).map_or(f64::INFINITY, |n| n.at) - x.at >= 12.0 || *i == stretches.len() - 1).map(|(_, x)| x).collect();
    if long.len() <= 1 { return match long.first() { Some(x) => one(x, bpm), None => format!("{} BPM", num(bpm)) }; }
    long.iter().map(|x| format!("{} from {}", one(x, x.bpm), min_sec(x.at))).collect::<Vec<_>>().join(", ")
}

fn hits_in(t: &str) -> usize { t.chars().filter(|c| *c != '.').count() }
fn slice(t: &str, a: usize, b: usize) -> String { t.chars().skip(a).take(b - a).collect() }

struct Groove { bar: f64, kick: String, snare: String, hats: String, kv: Option<String>, sv: Option<String>, hv: Option<String> }
struct GrooveOf { kick: String, snare: String, hats: String, ka: String, sa: String, ha: String }

fn groove_of(rows: &[Groove], from: f64, to: f64) -> GrooveOf {
    let bars: Vec<&Groove> = rows.iter().filter(|g| g.bar >= from && g.bar <= to).collect();
    let keep = |get: &dyn Fn(&Groove) -> &str, ch: char| -> String {
        (0..16).map(|i| if bars.iter().filter(|g| get(g).chars().nth(i) == Some(ch)).count() * 2 > bars.len() { ch } else { '.' }).collect()
    };
    let acc = |vel: &dyn Fn(&Groove) -> Option<&String>, row: &str| -> String {
        row.chars().enumerate().map(|(i, c)| {
            if c == '.' { return ".".to_string(); }
            let v: Vec<f64> = bars.iter().filter_map(|g| vel(g).and_then(|s| s.chars().nth(i)).and_then(|d| d.to_digit(10)).map(|d| d as f64)).filter(|x| *x > 0.0).collect();
            if v.is_empty() { "7".into() } else { num(js_round(v.iter().sum::<f64>() / v.len() as f64)) }
        }).collect()
    };
    let kick = keep(&|g| &g.kick, 'K');
    let snare = keep(&|g| &g.snare, 'S');
    let hats = keep(&|g| &g.hats, 'H');
    GrooveOf { ka: acc(&|g| g.kv.as_ref(), &kick), sa: acc(&|g| g.sv.as_ref(), &snare), ha: acc(&|g| g.hv.as_ref(), &hats), kick, snare, hats }
}

struct Motif { bars: String, length: f64, back: Vec<f64>, shift: Vec<i64> }

/// A folder removed when it goes out of scope (the fallback score's, once the placement ran or failed).
struct Tidy(std::path::PathBuf);
impl Drop for Tidy { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
fn uuid_bits() -> u64 { crate::util::uuid().bytes().fold(0u64, |a, b| a.wrapping_mul(131).wrapping_add(b as u64)) }

fn music(rest: &[String], agent: &str, dry: bool, as_json: bool, wrap: Wrap) -> Result<String> {
    let a = Args::parse(rest);
    let file = a.pos.first().map(|p| home(p));
    let usage = "usage: togeda music <audio file> [--bars] [--sections-to <project>]";
    let Some(file) = file.filter(|p| p.exists()) else { bail!("{usage}") };
    let bars_only = a.has("bars");
    let fs = file.to_string_lossy().to_string();
    let r = if bars_only { render_ordered(&["music", &fs, "--bars"])? } else { render_ordered(&["music", &fs])? };
    let fname = basename(&file);
    let (secs, chords) = (list(r.get("sections")), list(r.get("chords")));
    // Chords as rows of 4 bars, a section's letter where it starts.
    let mut starts: Vec<(f64, String)> = vec![];
    for x in &secs { let (k, l) = (f(x.get("fromBar")), st(x.get("label"))); match starts.iter_mut().find(|e| e.0 == k) { Some(e) => e.1 = l, None => starts.push((k, l)) } }
    let mut rows: Vec<String> = vec![];
    let mut i = 0;
    while i < chords.len() {
        let label = (0..4).find_map(|k| starts.iter().find(|e| e.0 == (i + k + 1) as f64).map(|e| e.1.clone()).filter(|l| !l.is_empty()));
        let cs = chords[i..(i + 4).min(chords.len())].iter().map(|c| format!("{:<4}", st(Some(c)))).collect::<Vec<_>>().join(" | ");
        rows.push(format!("{:>4}  {}{}", i + 1, cs, label.map_or(String::new(), |l| format!("   ← {l}"))));
        i += 4;
    }
    let seconds = r.get("seconds");
    let bpm: Option<f64> = if f(r.get("beatConfidence")) > 2.0 { Some(r1(f(r.get("bpm")))) } else { None };
    let keys = list(r.get("key"));
    let key_out: Vec<String> = keys.iter().enumerate().filter(|(i, x)| *i == 0 || st(x.get("key")) != st(keys[i - 1].get("key"))).map(|(_, x)| format!("{} from bar {}", st(x.get("key")), st(x.get("fromBar")))).collect();
    let tempos = list(r.get("tempo"));
    let tempo_out: Vec<String> = tempos.iter().enumerate().filter(|(i, x)| *i == 0 || num(js_round(f(x.get("bpm")))) != num(js_round(f(tempos[i - 1].get("bpm"))))).map(|(_, x)| format!("{} BPM from bar {}", st(x.get("bpm")), st(x.get("fromBar")))).collect();
    let starts_s = list(r.get("barStarts"));
    let tempo_at: Vec<J> = tempos.iter().filter_map(|x| {
        let bs = starts_s.get(f(x.get("fromBar")) as usize - 1)?;
        let J::Num(v) = bs else { return None };
        Some(obj(vec![("at", n(fixed(v / crate::hits::RATE, 2).parse().unwrap_or(0.0))), ("bpm", x.get("bpm").cloned().unwrap_or(J::Null))]))
    }).collect();
    let stretches_j = list(r.get("stretches"));
    let stretches: Vec<Stretch> = stretches_j.iter().map(|x| Stretch { at: f(x.get("at")), bpm: f(x.get("bpm")), sure: f(x.get("sure")), rival: f(x.get("rival")) }).collect();
    let stretches_out: Vec<J> = stretches_j.iter().zip(&stretches).map(|(x, s)| {
        let J::Obj(mut m) = x.clone() else { return x.clone() };
        let u = J::Bool(s.sure < UNSURE);
        match m.iter_mut().find(|e| e.0 == "unsure") { Some(e) => e.1 = u, None => m.push(("unsure".into(), u)) }
        J::Obj(m)
    }).collect();
    let sections_out: Vec<String> = secs.iter().map(|x| format!("{}  bars {}-{}  {}-{} s  {} dB", st(x.get("label")), st(x.get("fromBar")), st(x.get("toBar")), fixed(f(x.get("start")), 1), fixed(f(x.get("end")), 1), st(x.get("levelDb")))).collect();
    let mut out: Vec<(String, J)> = vec![("file".into(), s(fname.clone()))];
    let put = |out: &mut Vec<(String, J)>, k: &str, v: Option<J>| { if let Some(v) = v { match out.iter_mut().find(|e| e.0 == k) { Some(e) => e.1 = v, None => out.push((k.into(), v)) } } };
    put(&mut out, "seconds", seconds.cloned());
    put(&mut out, "bpm", Some(bpm.map_or(J::Null, n)));
    put(&mut out, "bars", r.get("bars").cloned());
    put(&mut out, "barsAreBeats", r.get("barsAreBeats").cloned());
    put(&mut out, "firstBarAt", r.get("firstBarAt").cloned());
    put(&mut out, "key", Some(arr(key_out.iter().cloned().map(s).collect())));
    put(&mut out, "tempo", Some(arr(tempo_out.into_iter().map(s).collect())));
    put(&mut out, "tempoAt", Some(arr(tempo_at)));
    put(&mut out, "stretches", Some(arr(stretches_out)));
    put(&mut out, "sections", Some(arr(sections_out.iter().cloned().map(s).collect())));
    put(&mut out, "chords", r.get("chords").cloned());
    let seconds_text = seconds.map_or("undefined".to_string(), |x| match x { J::Num(v) => num(*v), J::Str(t) => t.clone(), _ => "undefined".into() });
    let head = format!("{fname}  {seconds_text} s  {}  key {}", tempo_words(bpm, &stretches), if key_out.is_empty() { "?".to_string() } else { key_out.join(", ") });
    let sections_to = |dry: bool| -> Result<()> {
        let Some(p) = a.str("sections-to") else { return Ok(()) };
        let mut o = crate::project::Writing::open(&p, agent, &format!("sections from {fname}"))?;
        if let Some(b) = bpm.filter(|b| *b != 0.0) { o.ed.set_tempo(js_round(b), 0.0); }
        for x in &secs {
            let sg = o.ed.song();
            let at = crate::view::parse_bars_text(sg.tempo.as_ref().expect("tempo map"), &st(x.get("fromBar"))).unwrap_or(0.0);
            drop(sg);
            o.ed.add_marker(at, &st(x.get("label")));
        }
        o.save(dry)
    };
    let text = |v: J| -> String { wrap(v, None) };
    if bars_only {
        if a.has("build") || a.has("groove-to") { return Err(crate::util::usage("--bars leaves out the groove and the lines: --build and --groove-to need the full read (no --bars)")); }
        sections_to(dry)?;
        if as_json { out.push(("barsOnly".into(), J::Bool(true))); return Ok(text(J::Obj(out))); }
        let lines: Vec<String> = [head, format!("sections: {}", sections_out.join(" · ")), "chords (4 bars a row):".into()].into_iter().chain(rows).chain(["(bars only: no --bars for the groove, energy, motifs, bass and top line)".to_string()]).collect();
        return Ok(lines.join("\n"));
    }
    // The groove each section keeps.
    let grooves: Vec<Groove> = list(r.get("groove")).iter().map(|g| Groove { bar: f(g.get("bar")), kick: st(g.get("kick")), snare: st(g.get("snare")), hats: st(g.get("hats")),
        kv: g.get("kickVel").map(|x| st(Some(x))), sv: g.get("snareVel").map(|x| st(Some(x))), hv: g.get("hatsVel").map(|x| st(Some(x))) }).collect();
    let sec_range: Vec<(String, f64, f64)> = secs.iter().map(|x| (st(x.get("label")), f(x.get("fromBar")), f(x.get("toBar")))).collect();
    struct Row { section: String, bars: String, g: GrooveOf }
    // No drums heard (togeda-render's "drums": false): no groove rows, no drum changes, no Drums part.
    // An older togeda-render has no "drums": rows with no hit at all say the same.
    // A read too short for beats has no rows and no "drums": that's unknown, not "none heard".
    let unknown = r.get("drums") != Some(&J::Bool(false)) && grooves.is_empty();
    let no_drums = !unknown && (r.get("drums") == Some(&J::Bool(false)) || grooves.iter().all(|g| hits_in(&format!("{}{}{}", g.kick, g.snare, g.hats)) == 0));
    let groove: Vec<Row> = if no_drums { vec![] } else { sec_range.iter().map(|(l, a0, b0)| Row { section: l.clone(), bars: format!("{}-{}", num(*a0), num(*b0)), g: groove_of(&grooves, *a0, *b0) }).collect() };
    put(&mut out, "drumsHeard", Some(if unknown { J::Null } else { J::Bool(!no_drums) }));
    put(&mut out, "groove", Some(arr(groove.iter().map(|g| obj(vec![("section", s(g.section.clone())), ("bars", s(g.bars.clone())), ("kick", s(g.g.kick.clone())), ("snare", s(g.g.snare.clone())), ("hats", s(g.g.hats.clone())),
        ("kickAccents", s(g.g.ka.clone())), ("snareAccents", s(g.g.sa.clone())), ("hatsAccents", s(g.g.ha.clone()))])).collect())));
    // Fills and changes: bars whose drums differ from their section's groove.
    let mut drum_changes: Vec<(f64, &str)> = vec![];
    for (_, a0, b0) in sec_range.iter().filter(|_| !no_drums) {
        let g = groove_of(&grooves, *a0, *b0);
        let usual: Vec<char> = format!("{}{}{}", g.kick, g.snare, g.hats).chars().collect();
        let usual_s: String = usual.iter().collect();
        if hits_in(&usual_s) < 3 { continue; }
        let late = |t: &str| hits_in(&slice(t, 12, 16)) + hits_in(&slice(t, 28, 32)) + hits_in(&slice(t, 44, 48));
        for b in grooves.iter().filter(|y| y.bar >= *a0 && y.bar <= *b0) {
            let now = format!("{}{}{}", b.kick, b.snare, b.hats);
            let diff = now.chars().enumerate().filter(|(i, c)| (*c != '.') != (usual.get(*i).is_none_or(|u| *u != '.'))).count();
            if (hits_in(&now) as f64) <= hits_in(&usual_s) as f64 / 4.0 || (hits_in(&g.kick) + hits_in(&g.snare) >= 3 && hits_in(&b.kick) == 0 && hits_in(&b.snare) == 0) { drum_changes.push((b.bar, "break (drums out)")); }
            else if hits_in(&b.snare) >= 8 && hits_in(&b.snare) >= 2 * hits_in(&g.snare) { drum_changes.push((b.bar, "snare roll")); }
            else if diff >= 4 && late(&now) >= late(&usual_s) + 3 { drum_changes.push((b.bar, "fill")); }
            else if diff >= 6 { drum_changes.push((b.bar, "another pattern")); }
        }
    }
    put(&mut out, "drumChanges", Some(arr(drum_changes.iter().map(|(b, w)| obj(vec![("bar", n(*b)), ("what", s(*w))])).collect())));
    // The energy map.
    struct E { bar: f64, db: f64, bright: f64, width: f64, low: f64 }
    let energy_j = list(r.get("energy"));
    let energy: Vec<E> = energy_j.iter().map(|e| E { bar: f(e.get("bar")), db: f(e.get("db")), bright: f(e.get("bright")), width: f(e.get("width")), low: f(e.get("low")) }).collect();
    let mut energy_text: Vec<String> = vec![];
    if !energy.is_empty() {
        let avg = |from: f64, to: f64, k: &dyn Fn(&E) -> f64| -> J { let v: Vec<f64> = energy.iter().filter(|e| e.bar >= from && e.bar <= to).map(k).collect(); if v.is_empty() { J::Null } else { n(r1(v.iter().sum::<f64>() / v.len() as f64)) } };
        let (mut builds, mut drops): (Vec<String>, Vec<String>) = (vec![], vec![]);
        let mut i = 1;
        while i < energy.len() {
            let mut j = i;
            while j < energy.len() && (energy[j].db > energy[j - 1].db + 0.3 || energy[j].bright > energy[j - 1].bright * 1.08) { j += 1; }
            if j - i >= 2 && (energy[j - 1].db - energy[i - 1].db >= 3.0 || energy[j - 1].bright >= energy[i - 1].bright * 1.5) { builds.push(format!("bars {}-{}", num(energy[i - 1].bar), num(energy[j - 1].bar))); }
            i = j + 1;
        }
        for i in 1..energy.len() { if energy[i].db >= energy[i - 1].db + 4.0 || energy[i].low >= energy[i - 1].low + 15.0 { drops.push(format!("bar {}", num(energy[i].bar))); } }
        let secs_e: Vec<J> = sec_range.iter().map(|(l, a0, b0)| obj(vec![("section", s(l.clone())), ("bars", s(format!("{}-{}", num(*a0), num(*b0)))), ("db", avg(*a0, *b0, &|e| e.db)), ("brightPercent", avg(*a0, *b0, &|e| e.bright)),
            ("widthPercent", avg(*a0, *b0, &|e| e.width)), ("lowPercent", avg(*a0, *b0, &|e| e.low))])).collect();
        energy_text.push("energy (loudness dB, bright % over 4 kHz, width %, low % under 150 Hz):".into());
        for x in &secs_e { energy_text.push(format!("  {} bars {}: {} dB, bright {}, width {}, low {}", st(x.get("section")), st(x.get("bars")), jn(x.get("db")), jn(x.get("brightPercent")), jn(x.get("widthPercent")), jn(x.get("lowPercent")))); }
        if !builds.is_empty() { energy_text.push(format!("  builds: {}", builds.join(", "))); }
        if !drops.is_empty() { energy_text.push(format!("  drops: {}", drops.join(", "))); }
        put(&mut out, "energy", Some(obj(vec![("sections", arr(secs_e)), ("builds", arr(builds.into_iter().map(s).collect())), ("drops", arr(drops.into_iter().map(s).collect())), ("bars", arr(energy_j.clone()))])));
    }
    // Motifs of the top line.
    let top = list(r.get("top"));
    let nb = f(r.get("bars"));
    let mut motifs: Vec<Motif> = vec![];
    {
        let size = if nb.is_finite() && nb > 0.0 { (nb * 16.0) as usize } else { 0 };
        let mut grid = vec![-1i64; size];
        for t in &top {
            let (p, at, len) = (f(t.get("pitch")), f(t.get("at")), f(t.get("length")));
            for k in 0..(js_round(len * 4.0).max(0.0) as i64) { let i = js_round(at * 4.0) as i64 + k; if i >= 0 && (i as usize) < grid.len() { grid[i as usize] = p as i64; } }
        }
        let nbi = size / 16;
        let mut used = std::collections::HashSet::<usize>::new();
        for l in [2usize, 1] {
            let mut a0 = 0;
            while a0 + l <= nbi {
                if used.contains(&a0) { a0 += 1; continue; }
                let seg = &grid[a0 * 16..(a0 + l) * 16];
                if seg.iter().filter(|p| **p >= 0).count() < 4 * l { a0 += 1; continue; }
                let (mut back, mut shift) = (vec![], vec![]);
                let mut b0 = a0 + l;
                while b0 + l <= nbi {
                    let other = &grid[b0 * 16..(b0 + l) * 16];
                    let mut diffs: Vec<(i64, usize)> = vec![];
                    for (i, p) in seg.iter().enumerate() { if *p >= 0 && other[i] >= 0 { let d = other[i] - p; match diffs.iter_mut().find(|e| e.0 == d) { Some(e) => e.1 += 1, None => diffs.push((d, 1)) } } }
                    diffs.sort_by_key(|x| std::cmp::Reverse(x.1));
                    let (d, cnt) = diffs.first().copied().unwrap_or((0, 0));
                    let both = seg.iter().enumerate().filter(|(i, p)| **p >= 0 || other[*i] >= 0).count();
                    if both > 0 && cnt as f64 / both as f64 >= 0.8 { back.push((b0 + 1) as f64); shift.push(d); }
                    b0 += 1;
                }
                if !back.is_empty() {
                    for b in std::iter::once(a0).chain(back.iter().map(|x| *x as usize - 1)) { for k in 0..l { used.insert(b + k); } }
                    motifs.push(Motif { bars: if l == 1 { format!("{}", a0 + 1) } else { format!("{}-{}", a0 + 1, a0 + l) }, length: l as f64, back, shift });
                }
                a0 += 1;
            }
        }
        motifs.sort_by(|x, y| (y.back.len() as f64 * y.length).partial_cmp(&(x.back.len() as f64 * x.length)).unwrap_or(std::cmp::Ordering::Equal));
        motifs.truncate(4);
    }
    put(&mut out, "motifs", Some(arr(motifs.iter().map(|m| obj(vec![("bars", s(m.bars.clone())), ("length", n(m.length)), ("comesBackAt", arr(m.back.iter().map(|b| n(*b)).collect())), ("transposed", arr(m.shift.iter().map(|d| n(*d as f64)).collect()))])).collect())));
    put(&mut out, "swingPercent", if no_drums { Some(J::Null) } else { r.get("swingPercent").cloned() });
    // The groove as a template: --groove-to keeps it in a project, so Quantize can follow it.
    let tj = r.get("grooveTemplate").filter(|_| !no_drums);
    let tname = match tj.and_then(|t| t.get("name")) { Some(J::Str(t)) => t.clone(), _ => a.str("groove-name").unwrap_or_else(|| { let b = fname.clone(); match b.rfind('.') { Some(i) if i + 1 < b.len() => b[..i].to_string(), _ => b } }) };
    let tpl: Option<(String, Vec<f64>, Vec<f64>)> = (|| {
        let ok = |k: &str| -> Option<Vec<f64>> { let v = list(tj?.get(k)); (v.len() == 16 && v.iter().all(|x| matches!(x, J::Num(y) if y.is_finite()))).then(|| v.iter().map(|x| f(Some(x))).collect()) };
        Some((tname.clone(), ok("offsets")?.into_iter().map(|x| x.clamp(-0.5, 0.5)).collect(), ok("accents")?.into_iter().map(|x| x.clamp(0.0, 1.0)).collect()))
    })();
    if let Some((nm, offs, accs)) = &tpl { put(&mut out, "grooveTemplate", Some(obj(vec![("name", s(nm.clone())), ("offsets", arr(offs.iter().map(|x| n(*x)).collect())), ("accents", arr(accs.iter().map(|x| n(*x)).collect()))]))); }
    if let Some(p) = a.str("groove-to") {
        let Some((nm, offs, accs)) = &tpl else { bail!("no groove heard in it (no drums found)") };
        let mut o = crate::project::Writing::open(&p, agent, &format!("groove {nm}"))?;
        // model.saveGroove: the same name is replaced, the newest 32 stay.
        let sg = o.ed.song();
        let mut l: Vec<J> = sg.grooves.iter().filter(|g| g.get("name").is_some_and(Value::is_string) && g.get("offsets").is_some_and(Value::is_array) && g.get("accents").is_some_and(Value::is_array) && g.get("name").and_then(Value::as_str) != Some(nm.as_str())).map(J::from_value).collect();
        drop(sg);
        l.push(obj(vec![("name", s(nm.clone())), ("offsets", arr(offs.iter().map(|x| n(*x)).collect())), ("accents", arr(accs.iter().map(|x| n(*x)).collect()))]));
        if l.len() > 32 { l.drain(..l.len() - 32); }
        o.ed.set_meta_loro("grooves", Some(crate::plan::j_loro(&arr(l))));
        o.save(dry)?;
        put(&mut out, "grooveSaved", Some(s(format!("{pre}{nm} in {} (Quantize › Groove, or togeda transform … quantize --groove \"{nm}\")", o.name, pre = if dry { "(dry run, not saved) " } else { "" }))));
    }
    put(&mut out, "bass", r.get("bass").cloned());
    put(&mut out, "top", r.get("top").cloned());
    // The timbre, from the same read's ear (the vibe `taste add` keeps): which sounds and room to reach for.
    let timbre = if bars_only { None } else { timbre_of(&r) };
    if let Some((tj, _)) = &timbre { put(&mut out, "timbre", Some(tj.clone())); }
    // --build <project>: a skeleton to start from.
    let mut built: Option<Vec<String>> = None;
    if let Some(p) = a.str("build") {
        let mut o = crate::project::Writing::open(&p, agent, &format!("skeleton from {fname}"))?;
        if let Some(b) = bpm.filter(|b| *b != 0.0) { o.ed.set_tempo(js_round(b), 0.0); }
        if let Some(k) = keys.first().and_then(|k| k.get("key")) { if let Some(sc) = crate::midi::parse_scale(&st(Some(k))) { o.ed.set_scale(Some((sc.root, &sc.mode))); } }
        for x in &secs {
            let sg = o.ed.song();
            let at = crate::view::parse_bars_text(sg.tempo.as_ref().expect("tempo map"), &st(x.get("fromBar"))).unwrap_or(0.0);
            drop(sg);
            o.ed.add_marker(at, &st(x.get("label")));
        }
        let bars = nb.max(1.0);
        const PCS: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
        let note = |p: f64, at: f64, len: f64, v: f64| serde_json::json!({ "pitch": p, "at": at, "length": len, "velocity": v });
        let mut chord_notes: Vec<Value> = vec![];
        for (i, c) in chords.iter().enumerate() {
            let c = st(Some(c));
            if c == "N" { continue; }
            let minor = c.ends_with('m');
            let name = if minor { &c[..c.len() - 1] } else { &c[..] };
            let root = PCS.iter().position(|x| *x == name).map_or(-1, |x| x as i64);
            let base = 57 + (root - 9 + 12).rem_euclid(12);
            for d in [0, if minor { 3 } else { 4 }, 7] { chord_notes.push(note((base + d) as f64, (i * 4) as f64, 4.0, 80.0)); }
        }
        let mut made: Vec<String> = vec![];
        let mut add = |o: &mut Open, name: &str, notes: Vec<Value>| -> Result<()> {
            if notes.is_empty() { return Ok(()); }
            let role = crate::ops_mix::guess_role(name);
            let t = o.ed.add_midi_track(&crate::util::free_track_name(&o.ed.song(), name), None, None);
            if let Some(r) = role { o.ed.set_track_role(&t, Some(r)); }
            let ticks = bars * o.ed.song().tempo.as_ref().expect("tempo map").ticks_per_bar_at(0.0);
            let Some(id) = o.ed.add_midi_clip(&t, 0.0, ticks, Some(name), &[], None, true) else { bail!("couldn\'t add a MIDI clip on {name}") };
            crate::ops_mix::put_notes(o, &id, &notes, &[], false)?;
            made.push(format!("{name} ({} notes)", notes.len()));
            Ok(())
        };
        let with_vel = |l: &[J], v: f64| -> Vec<Value> { l.iter().map(|x| note(f(x.get("pitch")), f(x.get("at")), f(x.get("length")), v)).collect() };
        add(&mut o, "Chords", chord_notes)?;
        add(&mut o, "Bass", with_vel(&list(r.get("bass")), 100.0))?;
        let mut drums: Vec<Value> = vec![];
        let vel = |d: Option<char>, top: f64| js_round(top * 1.25f64.min(d.and_then(|c| c.to_digit(10)).filter(|x| *x != 0).map_or(7.0, |x| x as f64) / 7.0));
        let odd: Vec<f64> = drum_changes.iter().map(|d| d.0).collect();
        for (_, a0, b0) in sec_range.iter().filter(|_| !no_drums) {
            let g = groove_of(&grooves, *a0, *b0);
            let mut b = *a0;
            while b <= *b0 {
                let own = if odd.contains(&b) { grooves.iter().find(|y| y.bar == b) } else { None };
                let (kick, snare, hats, ka, sa, ha): (&str, &str, &str, Option<&str>, Option<&str>, Option<&str>) = match own {
                    Some(w) => (&w.kick, &w.snare, &w.hats, w.kv.as_deref(), w.sv.as_deref(), w.hv.as_deref()),
                    None => (&g.kick, &g.snare, &g.hats, Some(&g.ka), Some(&g.sa), Some(&g.ha)),
                };
                for i in 0..16usize {
                    let at = (b - 1.0) * 4.0 + i as f64 / 4.0;
                    let ch = |t: &str| t.chars().nth(i);
                    if ch(kick) == Some('K') { drums.push(note(36.0, at, 0.25, vel(ka.and_then(ch), 100.0).min(127.0))); }
                    if ch(snare) == Some('S') { drums.push(note(38.0, at, 0.25, vel(sa.and_then(ch), 95.0).min(127.0))); }
                    if ch(hats) == Some('H') { drums.push(note(42.0, at, 0.25, vel(ha.and_then(ch), 75.0).min(127.0))); }
                }
                b += 1.0;
            }
        }
        add(&mut o, "Drums", drums)?;
        add(&mut o, "Melody", with_vel(&top, 90.0))?;
        o.save(dry)?;
        put(&mut out, "built", Some(arr(made.iter().cloned().map(s).collect())));
        built = Some(made);
    }
    // --drums-to <project>: drums like the reference.
    if let Some(project) = a.str("drums-to") {
        let main = groove.iter().fold(None::<&Row>, |best, g| { let len = |g: &Row| { let (x, y) = g.bars.split_once('-').map_or((0.0, 0.0), |(p, q)| (crate::util::js_number(p), crate::util::js_number(q))); y - x }; match best { Some(b) if len(b) >= len(g) => Some(b), _ => Some(g) } });
        let Some(main) = main.filter(|_| !no_drums) else { bail!("no drums heard in it") };
        let bars_n = match a.str("bars") { Some(b) => crate::util::num_of(&b, "bars")?, None => 4.0 };
        let near = crate::patterns::nearest_loop([&main.g.kick, &main.g.snare, &main.g.hats]);
        let mut args: Vec<String>;
        let matched;
        let tidy: Option<Tidy>;
        let heard = obj(vec![("kick", s(main.g.kick.clone())), ("snare", s(main.g.snare.clone())), ("hats", s(main.g.hats.clone())), ("kickAccents", s(main.g.ka.clone())), ("snareAccents", s(main.g.sa.clone())), ("hatsAccents", s(main.g.ha.clone()))]);
        if let Some((pat, dist)) = near.as_ref().filter(|(_, d)| *d <= 12.0) {
            tidy = None;
            args = vec!["pattern".into(), project.clone(), pat.name().to_string()];
            if pat.source() != "lean" { args.push("--loop".into()); }
            args.push("--bars".into()); args.push(num(bars_n));
            if let Some(at) = a.str("at") { args.push("--at".into()); args.push(at); }
            matched = obj(vec![("pattern", s(pat.name().to_string())), ("differentSteps", n(*dist))]);
        } else {
            let o = open(&project)?;
            let sg = o.ed.song();
            let kit = crate::gen::kit_of(&sg);
            let from = { let t = a.str("at").unwrap_or_else(|| "1".into()); let h = t.split('.').next().unwrap_or(""); let v = crate::util::js_number(h); if v.is_nan() || v == 0.0 { 1.0 } else { v } };
            let beats = |row: &str| -> Vec<Value> { row.chars().enumerate().filter(|(_, c)| *c != '.').map(|(i, _)| serde_json::json!(i as f64 / 4.0)).collect() };
            let part = |piece: &str, gm: i64, row: &str| {
                let k = kit.as_ref().and_then(|k| k.iter().find(|e| e.0 == piece));
                serde_json::json!({ "track": k.map_or("Drums".to_string(), |e| e.1.clone()), "bars": format!("{}-{}", num(from), num(from + bars_n - 1.0)), "pattern": { "at": beats(row), "pitch": k.map_or(gm, |e| e.2), "length": 0.25, "velocity": 100 } })
            };
            let score = serde_json::json!({ "parts": { "Kick": part("kick", 36, &main.g.kick), "Snare": part("snare", 38, &main.g.snare), "Hat": part("hat", 42, &main.g.hats) } });
            // (mkdtemp: a fresh private folder made here, never one that was already there)
            let dir = {
                use std::os::unix::fs::DirBuilderExt;
                let mut tries = 0;
                loop {
                    let d = std::env::temp_dir().join(format!("togeda-drums-{}-{:x}", std::process::id(), crate::util::now_ms() as u64 ^ (tries << 40) ^ (uuid_bits() & 0xffff_ffff)));
                    match std::fs::DirBuilder::new().mode(0o700).create(&d) {
                        Ok(()) => break d,
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 100 => tries += 1,
                        Err(e) => return Err(e.into()),
                    }
                }
            };
            let fp = dir.join("score.json");
            tidy = Some(Tidy(dir.clone()));
            std::fs::write(&fp, score.to_string())?;
            args = vec!["score".into(), project.clone(), "--file".into(), fp.to_string_lossy().to_string(), "--keep".into()];
            matched = s("its own rows (no close drummer loop)");
        }
        args.push("--agent".into()); args.push(agent.to_string());
        if dry { args.push("--dry-run".into()); }
        let placed = crate::run(args)?;
        drop(tidy);
        put(&mut out, "drums", Some(obj(vec![("heard", heard), ("matched", matched), ("placed", s(placed))])));
    }
    sections_to(dry)?;
    if as_json { return Ok(text(J::Obj(out))); }
    let mut lines: Vec<String> = vec![head, format!("sections: {}", sections_out.join(" · ")), "chords (4 bars a row):".into()];
    lines.extend(rows);
    if no_drums { lines.push("drums: none heard".into()); }
    if unknown { lines.push("drums: not read (too short for beats)".into()); }
    for g in &groove {
        lines.push(format!("groove {} (bars {}), accents 1-9 under each:", g.section, g.bars));
        lines.push(format!("  kick  {}", g.g.kick)); lines.push(format!("        {}", g.g.ka));
        lines.push(format!("  snare {}", g.g.snare)); lines.push(format!("        {}", g.g.sa));
        lines.push(format!("  hats  {}", g.g.hats)); lines.push(format!("        {}", g.g.ha));
    }
    if !drum_changes.is_empty() { lines.push(format!("drum changes: {}", drum_changes.iter().map(|(b, w)| format!("bar {} {}", num(*b), w)).collect::<Vec<_>>().join(", "))); }
    lines.extend(energy_text);
    for m in &motifs {
        lines.push(format!("motif bars {} comes back at {}", m.bars, m.back.iter().enumerate().map(|(i, b)| format!("{}{}", num(*b), if m.shift[i] != 0 { format!(" ({}{})", if m.shift[i] > 0 { "+" } else { "" }, m.shift[i]) } else { String::new() })).collect::<Vec<_>>().join(", ")));
    }
    if let Some((_, tl)) = &timbre { lines.extend(tl.iter().cloned()); }
    if !no_drums && truthy_num(match r.get("swingPercent") { Some(J::Num(x)) => Some(*x), _ => None }) { lines.push(format!("swing {}% (50 straight, 67 triplet)", st(r.get("swingPercent")))); }
    lines.push(format!("bass: {} notes, top line: {} notes{}", list(r.get("bass")).len(), top.len(), built.map_or(String::new(), |b| format!("\nbuilt: {}", b.join(", ")))));
    Ok(lines.join("\n"))
}

/// A number or null in a template string, as JavaScript writes it.
fn jn(j: Option<&J>) -> String { match j { Some(J::Num(x)) => num(*x), Some(J::Null) | None => "null".into(), Some(J::Str(t)) => t.clone(), _ => String::new() } }

fn _unused(_: Out) {}

/// The timbre part of `music`: the vibe read on the file's ear (vibe.rs, as `taste add` keeps it), in four groups:
/// words, layers, tone and space. Only measures sure enough are given (null otherwise); None when the read has no ear.
fn timbre_of(r: &J) -> Option<(J, Vec<String>)> {
    let v: serde_json::Value = serde_json::from_str(&r.compact()).ok()?;
    let vb = crate::vibe::vibe_of(&crate::taste::Music::from_value(&v))?;
    let m: std::collections::HashMap<String, Option<f64>> = crate::vibe::vibe_measures(&vb).into_iter().collect();
    let g = |k: &str| m.get(k).copied().flatten();
    let group = |ks: &[&str]| obj(ks.iter().map(|k| (*k, g(k).map_or(J::Null, n))).collect());
    const TONE: [&str; 10] = ["centroidHz", "tilt", "attackMs", "sustainMs", "noisy", "saturation", "harshDb", "mudDb", "subDb", "grit"];
    const SPACE: [&str; 7] = ["wet", "decayMs", "predelayMs", "earlyDb", "widthLow", "widthMid", "widthHigh"];
    let layers: Vec<&str> = vb.layers.iter().map(|l| l.0.as_str()).collect();
    let j = obj(vec![("words", crate::vibe::words_j(&vb.words)), ("line", s(crate::vibe::vibe_line(&vb.words))),
        ("layers", arr(layers.iter().map(|l| s(l.to_string())).collect())), ("tone", group(&TONE)), ("space", group(&SPACE))]);
    let say = |parts: Vec<(&str, Option<String>)>| parts.into_iter().filter_map(|(w, x)| x.map(|x| format!("{w} {x}"))).collect::<Vec<_>>().join(", ");
    let pct = |k: &str| g(k).map(|x| format!("{}%", num(js_round(x * 100.0))));
    let unit = |k: &str, u: &str| g(k).map(|x| format!("{}{u}", num(js_round(x * 10.0) / 10.0)));
    let mut lines = vec![format!("timbre: {}{}", crate::vibe::vibe_line(&vb.words), if layers.is_empty() { String::new() } else { format!(" (layers: {})", layers.join(", ")) })];
    let tone = say(vec![("centre", unit("centroidHz", " Hz")), ("tilt", unit("tilt", " dB/oct")), ("attack", unit("attackMs", " ms")), ("sustain", unit("sustainMs", " ms")),
        ("noisy", pct("noisy")), ("saturation", pct("saturation")), ("mud", unit("mudDb", " dB")), ("harsh", unit("harshDb", " dB")), ("sub", unit("subDb", " dB"))]);
    if !tone.is_empty() { lines.push(format!("  tone: {tone}")); }
    let width = match (g("widthLow"), g("widthMid"), g("widthHigh")) { (Some(a), Some(b), Some(c)) => Some(format!("{} · {} · {} (low · mid · high)", num(js_round(a)), num(js_round(b)), num(js_round(c)))), _ => None };
    let space = say(vec![("wet", pct("wet")), ("decay", unit("decayMs", " ms")), ("predelay", unit("predelayMs", " ms")), ("early", unit("earlyDb", " dB")), ("width", width)]);
    if !space.is_empty() { lines.push(format!("  space: {space}")); }
    Some((j, lines))
}

// ---------- patterns ----------

fn read_ordered(p: &std::path::Path) -> Option<J> { std::fs::read_to_string(p).ok().and_then(|t| parse_j(&t).ok()) }
/// groove.ts groovePatterns, lean.ts leanPatterns and saved.ts savedPatterns as ordered JSON, each with its source.
fn set_patterns(id: &str) -> Vec<J> {
    let f = crate::gen::data_dir().join(format!("{id}.json"));
    match read_ordered(&f) {
        Some(J::Arr(l)) => l.into_iter().map(|p| match p { J::Obj(mut m) => { match m.iter_mut().find(|e| e.0 == "source") { Some(e) => e.1 = s(id), None => m.push(("source".into(), s(id))) } J::Obj(m) } o => o }).collect(),
        _ => vec![],
    }
}
/// rmSync's `force`: a file that isn't there is fine, any other failure is reported (and names what is left).
fn gone(r: std::io::Result<()>, p: &std::path::Path) -> Result<()> {
    match r { Err(e) if e.kind() != std::io::ErrorKind::NotFound => bail!("{e}: {}", p.display()), _ => Ok(()) }
}
fn lean_list() -> Vec<J> { match read_ordered(&crate::gen::data_dir().join("lean.json")) { Some(J::Arr(l)) => l, _ => vec![] } }
fn saved_list() -> Vec<J> {
    let d = crate::gen::data_dir().join("saved");
    let Ok(rd) = std::fs::read_dir(d) else { return vec![] };
    rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".json")).filter_map(|e| read_ordered(&e.path())).collect()
}
fn dir_size(p: &std::path::Path) -> u64 {
    match std::fs::metadata(p) { Ok(m) if m.is_dir() => std::fs::read_dir(p).map_or(0, |r| r.flatten().map(|e| dir_size(&e.path())).sum()), Ok(m) => m.len(), Err(_) => 0 }
}
struct Source { id: &'static str, name: &'static str, licence: &'static str, what: &'static str, fill: bool, clean: bool }
const SOURCES: [Source; 4] = [
    Source { id: "lean", name: "Lean drummers", licence: "CC BY 4.0", what: "the drummers' sets distilled: each distinct loop and fill, notes inside, a few MB; built from groove-midi and e-gmd, kept when they're cleaned", fill: true, clean: true },
    Source { id: "saved", name: "Saved parts", licence: "yours", what: "parts you or an agent wrote by hand, kept with togeda groove save: played again (following the chords) or as a --feel", fill: false, clean: false },
    Source { id: "groove-midi", name: "Groove MIDI", licence: "CC BY 4.0", what: "10 drummers' real grooves and fills (rock, funk, jazz, hip-hop, latin…), 3 MB", fill: true, clean: true },
    Source { id: "e-gmd", name: "Expanded Groove MIDI", licence: "CC BY 4.0", what: "the same drummers mapped for 43 kits (808, 909, acoustic…), distinct takes only, about 40 MB", fill: true, clean: true },
];
impl Source {
    fn list(&self) -> Vec<J> { match self.id { "lean" => lean_list(), "saved" => saved_list(), id => set_patterns(id) } }
    fn here(&self) -> bool { !self.list().is_empty() }
    fn size(&self) -> u64 {
        let d = crate::gen::data_dir();
        match self.id { "lean" => std::fs::metadata(d.join("lean.json")).map_or(0, |m| m.len()), "saved" => 0, id => dir_size(&d.join(id)) + dir_size(&d.join(format!("{id}.json"))) }
    }
}
fn source_of(id: &str) -> Option<&'static Source> { SOURCES.iter().find(|x| x.id == id) }

fn patterns(rest: &[String], _agent: &str, _dry: bool, as_json: bool, _wrap: Wrap) -> Result<String> {
    let a = Args::parse(rest);
    let (op, id) = (a.pos.first().map(String::as_str), a.pos.get(1).map(String::as_str));
    let kb = |n: u64| if n > 1_000_000 { format!("{} MB", fixed(n as f64 / 1e6, 1)) } else if n > 0 { format!("{} KB", num(js_round(n as f64 / 1e3))) } else { String::new() };
    if op == Some("sources") {
        return Ok(SOURCES.iter().map(|x| { let here = x.here(); let size = x.size();
            format!("{:<12} {}{}  {}, {}: {}", x.id, if here { "here" } else if x.fill { "not fetched" } else { "" }, if here && size > 0 { format!(" ({})", kb(size)) } else { String::new() }, x.name, x.licence, x.what) }).collect::<Vec<_>>().join("\n"));
    }
    if op == Some("fill") || op == Some("fetch") {
        let want = if op == Some("fetch") { Some(if a.has("expanded") { "e-gmd" } else { "groove-midi" }) } else { id };
        let sres = want.and_then(source_of);
        if !sres.is_some_and(|x| x.fill) { bail!("patterns fill <source>: {}", SOURCES.iter().filter(|x| x.fill).map(|x| x.id).collect::<Vec<_>>().join(", ")); }
        return match sres.map(|x| x.id) {
            Some("lean") => crate::patterns_fetch::build_lean(),
            Some("e-gmd") => Ok(format!("{}\n{}", crate::patterns_fetch::fetch_expanded()?, crate::patterns_fetch::index_repeats()?)),
            _ => Ok(format!("{}\n{}", crate::patterns_fetch::fetch_groove()?, crate::patterns_fetch::index_repeats()?)),
        };
    }
    if op == Some("clean") {
        let sres = id.and_then(source_of);
        let Some(x) = sres.filter(|x| x.clean) else { return Err(crate::util::usage(format!("patterns clean <source>: {}", SOURCES.iter().filter(|x| x.clean).map(|x| x.id).collect::<Vec<_>>().join(", ")))) };
        let d = crate::gen::data_dir();
        if x.id == "lean" {
            let f = d.join("lean.json");
            let had = f.exists();
            gone(std::fs::remove_file(&f), &f)?;
            return Ok(if had { "lean: removed from this computer" } else { "lean: wasn't here" }.into());
        }
        let (dir, idx) = (d.join(x.id), d.join(format!("{}.json", x.id)));
        let had = dir.exists() || idx.exists();
        gone(std::fs::remove_dir_all(&dir), &dir)?;
        gone(std::fs::remove_file(&idx), &idx)?;
        return Ok(if had { format!("{}: removed from this computer", x.id) } else { format!("{}: wasn't here", x.id) });
    }
    if op == Some("repeats") {
        return crate::patterns_fetch::index_repeats();
    }
    let words: Vec<String> = a.pos.iter().filter(|w| *w != "search").map(|w| w.to_lowercase()).collect();
    let all: Vec<J> = SOURCES.iter().filter(|x| x.here()).flat_map(|x| x.list()).collect();
    let pstr = |p: &J, k: &str| -> Option<String> { match p.get(k) { Some(J::Str(t)) => Some(t.clone()), _ => None } };
    let truthy = |j: Option<&J>| match j { None | Some(J::Null) => false, Some(J::Bool(b)) => *b, Some(J::Num(x)) => *x != 0.0 && !x.is_nan(), Some(J::Str(t)) => !t.is_empty(), _ => true };
    let tags = |p: &J| -> Vec<String> { list(p.get("tags")).iter().map(|t| st(Some(t))).collect() };
    let bpm_flag = match a.flags.get("bpm") { Some(v) if v.as_deref() != Some("") => Some(crate::util::num_of(v.as_deref().unwrap_or("true"), "bpm")?), _ => None };
    let list_: Vec<J> = all.into_iter().filter(|p| a.has("all") || !truthy(p.get("group")) || pstr(p, "group") == pstr(p, "name")).filter(|p| {
        let hay = format!("{} {} {}", st(p.get("name")), pstr(p, "style").unwrap_or_else(|| "undefined".into()), tags(p).join(" ")).to_lowercase();
        words.iter().all(|w| hay.contains(w.as_str()))
            && a.flags.get("kind").is_none_or(|k| k.as_deref().is_some_and(|k| pstr(p, "kind").as_deref() == Some(k)))
            && (!a.has("fill") || truthy(p.get("fill")))
            && bpm_flag.is_none_or(|b| !truthy(p.get("file")) || (f(p.get("bpm")) - b).abs() <= 8.0)
            && a.flags.get("source").is_none_or(|k| k.as_deref().is_some_and(|k| pstr(p, "source").as_deref() == Some(k)))
    }).collect();
    let max = match a.flags.get("max") { Some(v) if v.as_deref() != Some("") => crate::util::num_of(v.as_deref().unwrap_or("true"), "max")?, _ => 60.0 };
    let upto = if max.is_nan() { 0 } else if max < 0.0 { (list_.len() as f64 + max.trunc()).max(0.0) as usize } else { (max.trunc() as usize).min(list_.len()) };
    let shown = &list_[..upto];
    if as_json { return Ok(arr(shown.to_vec()).pretty()); }
    let missing: Vec<&str> = SOURCES.iter().filter(|x| x.fill && !x.here()).map(|x| x.id).collect();
    let mut lines: Vec<String> = shown.iter().map(|p| {
        let nm = st(p.get("name"));
        let bars = f(p.get("bars"));
        let src = pstr(p, "source").unwrap_or_default();
        let lp = p.get("loop").filter(|l| !matches!(l, J::Null)).map(|l| format!("  loop: {} bar{} from bar {}, ×{}", st(l.get("bars")), if f(l.get("bars")) > 1.0 { "s" } else { "" }, st(l.get("at")), st(l.get("repeats")))).unwrap_or_default();
        format!("{nm}  {}{}  {} bar{}  {}{}{}{}  {}", pstr(p, "kind").unwrap_or_else(|| "undefined".into()), if truthy(p.get("bpm")) { format!("  {} BPM", st(p.get("bpm"))) } else { String::new() },
            st(p.get("bars")), if bars == 1.0 { "" } else { "s" }, source_of(&src).map_or(src.clone(), |x| x.name.to_string()),
            if truthy(p.get("drummer")) { format!(" ({})", st(p.get("drummer"))) } else { String::new() }, lp,
            if truthy(p.get("sameAs")) { format!("  ({} takes share it)", st(p.get("sameAs"))) } else { String::new() },
            tags(p).into_iter().filter(|t| !t.starts_with("kit ")).collect::<Vec<_>>().join(", "))
    }).collect();
    lines.push(format!("{} found{}", list_.len(), if missing.is_empty() { String::new() } else { format!(" (more after: togeda patterns fill {})", missing.join(" / ")) }));
    Ok(lines.join("\n"))
}

// ---------- similar (similar.ts) ----------

fn home_dir() -> String { std::env::var("HOME").unwrap_or_default() }
pub(crate) fn keep_dir() -> std::path::PathBuf { std::path::PathBuf::from(home_dir()).join(".togeda") }
const AUDIO_EXT: [&str; 9] = ["wav", "wave", "aif", "aiff", "flac", "mp3", "m4a", "ogg", "caf"];
fn audio_name(n: &str) -> bool { n.rsplit_once('.').is_some_and(|(_, e)| AUDIO_EXT.contains(&e.to_lowercase().as_str())) }
/// togeda.ts soundRoots: the app's Places (settings.json), ~/Music and ~/Splice that exist.
pub(crate) fn sound_roots(extra: Option<&str>) -> Vec<std::path::PathBuf> {
    if let Some(e) = extra.filter(|e| !e.is_empty()) { return vec![home(e)]; }
    let mut places: Vec<std::path::PathBuf> = vec![];
    if let Some(Value::Object(m)) = std::fs::read_to_string(crate::ops_alt::app_data().join("settings.json")).ok().and_then(|t| serde_json::from_str(&t).ok()) {
        if let Some(Value::Array(l)) = m.get("places") {
            for p in l { let s = match p { Value::String(s) => s.clone(), Value::Object(o) => o.get("path").and_then(Value::as_str).unwrap_or("").to_string(), _ => String::new() }; if !s.is_empty() { places.push(s.into()); } }
        }
    }
    let h = std::path::PathBuf::from(home_dir());
    places.into_iter().chain([h.join("Music"), h.join("Splice")]).filter(|d| d.exists()).collect()
}
/// similar.ts audioUnder: audio files under folders (not app bundles, libraries, Backups), at most 8 deep.
pub(crate) fn audio_under(roots: &[std::path::PathBuf], max: usize) -> Vec<String> {
    fn walk(d: &std::path::Path, depth: usize, out: &mut Vec<String>, max: usize) {
        if out.len() >= max || depth > 8 { return; }
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut names: Vec<(String, bool)> = rd.flatten().map(|e| (e.file_name().to_string_lossy().to_string(), e.file_type().is_ok_and(|t| t.is_dir()))).collect();
        names.sort();
        for (n, dir) in names {
            let l = n.to_lowercase();
            if n.starts_with('.') || [".app", ".photoslibrary", ".musiclibrary", ".logicx", ".band"].iter().any(|x| l.ends_with(x)) || n == "Backups" { continue; }
            let p = d.join(&n);
            if dir { walk(&p, depth + 1, out, max); } else if audio_name(&n) { out.push(p.to_string_lossy().to_string()); }
            if out.len() >= max { return; }
        }
    }
    let mut out = vec![];
    for r in roots { walk(r, 0, &mut out, max); }
    out
}

/// A file's size and mtime as the cache keeps them (mtimeMs as JavaScript reads it).
fn stat_of(f: &str) -> Option<(f64, f64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(f).ok()?;
    Some((m.len() as f64, m.mtime() as f64 * 1000.0 + m.mtime_nsec() as f64 / 1e6))
}
/// similar.ts featuresFor: fingerprints from ~/.togeda/similar/features-5.json or `togeda-render features`, in parallel.
/// `temp`: a file made for this command only (a bounce), read but not kept in the cache.
pub(crate) fn features_for(files: &[String], temp: Option<&str>) -> Result<Vec<(String, Value)>> {
    let dir = keep_dir().join("similar");
    let cache_file = dir.join("features-5.json");
    let cache: serde_json::Map<String, Value> = match std::fs::read_to_string(&cache_file) {
        // (a cache that doesn't read is a miss: every file is read again and the cache written whole)
        Ok(t) => match serde_json::from_str(&t) { Ok(Value::Object(m)) => m, _ => Default::default() },
        Err(_) => Default::default(),
    };
    let (mut out, mut todo): (Vec<(String, Value)>, Vec<String>) = (vec![], vec![]);
    for f in files {
        let Some((size, mtime)) = stat_of(f) else { continue };
        match cache.get(f) {
            Some(h) if h.get("size").and_then(Value::as_f64) == Some(size) && h.get("mtime").and_then(Value::as_f64) == Some(mtime) => { if let Some(x) = h.get("f").filter(|x| !x.is_null()) { out.push((f.clone(), x.clone())); } }
            _ => todo.push(f.clone()),
        }
    }
    if todo.is_empty() { return Ok(out); }
    let bin = crate::hits::render_bin()?;
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    let workers = cores.saturating_sub(2).clamp(2, 12).min(todo.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new((0usize, Vec::<(String, Option<Value>)>::new(), cache, false));
    let all = todo.len();
    // (written beside the cache and moved into place, so a stopped scan never leaves half a file)
    let save = |c: &serde_json::Map<String, Value>| {
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!("features-5.json.{}.tmp", std::process::id()));
        if std::fs::write(&tmp, Value::Object(c.clone()).to_string()).is_ok() && std::fs::rename(&tmp, &cache_file).is_err() { let _ = std::fs::remove_file(&tmp); }
    };
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(f) = todo.get(i) else { break };
                let before = stat_of(f);
                let ran = std::process::Command::new(&bin).args(["features", f]).output();
                let spawned = ran.is_ok();
                let feat = ran.ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).filter(|j| j.is_object() && !j.get("error").is_some_and(|e| !e.is_null() && e != &Value::Bool(false) && e != &Value::from("")));
                let mut d = done.lock().unwrap();
                // (kept only when the renderer ran and the file stayed the one it read; `temp`, a bounce made for this
                // command and gone after it, isn't kept)
                if let (true, Some((size, mtime)), true, false) = (spawned, stat_of(f), before == stat_of(f), temp == Some(f.as_str())) { d.2.insert(f.clone(), serde_json::json!({ "size": size, "mtime": mtime, "f": feat })); d.3 = true; }
                d.1.push((f.clone(), feat));
                d.0 += 1;
                if all > 50 && d.0.is_multiple_of(50) { eprint!("\rreading {}/{} files…{}", d.0, all, if d.0 == all { "\n" } else { "" }); }
                if d.0.is_multiple_of(100) { save(&d.2); }
            });
        }
    });
    let (_, got, cache, changed) = done.into_inner().unwrap();
    // (nothing new kept, as when only `temp` was read: the cache file stays as it is)
    if changed { save(&cache); }
    let got: std::collections::HashMap<String, Option<Value>> = got.into_iter().collect();
    // (cached files first, then the new ones in the files' order, as the Node CLI does)
    for f in &todo { if let Some(Some(x)) = got.get(f) { out.push((f.clone(), x.clone())); } }
    Ok(out)
}
fn nums(v: &Value, k: &str) -> Vec<f64> { v.get(k).and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default() }
fn numf(v: &Value, k: &str) -> f64 { v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN) }
fn flat_of(v: &Value, dflt: f64) -> f64 { match v.get("flatness") { Some(x) if !x.is_null() => x.as_f64().unwrap_or(f64::NAN), _ => dflt } }
fn group(g: &str, f: &Value) -> Vec<f64> {
    match g {
        "timbre" => { let mut o: Vec<f64> = nums(f, "mfccMean").into_iter().skip(1).collect(); o.extend(nums(f, "mfccStd").into_iter().skip(1).map(|x| x * 0.5)); o.extend(nums(f, "bands").into_iter().map(|x| x * 0.3)); let l = (flat_of(f, 0.5) + 1e-3).log10(); o.extend([l; 4]); o }
        "rhythm" => { let bpm = numf(f, "bpm"); let b = if bpm > 0.0 { bpm.log2() % 1.0 } else { 0.5 }; vec![(2.0 * std::f64::consts::PI * b).cos() * 3.0, (2.0 * std::f64::consts::PI * b).sin() * 3.0, numf(f, "onsetsPerSecond"), numf(f, "onsetLow") * 5.0, numf(f, "onsetMid") * 5.0, numf(f, "onsetHigh") * 5.0, numf(f, "beatStrength").min(30.0) / 5.0] }
        _ => { let mut o: Vec<f64> = nums(f, "chroma").into_iter().map(|x| x * 20.0).collect(); o.push(if f.get("minor").and_then(Value::as_bool).unwrap_or(false) { 1.0 } else { 0.0 }); o }
    }
}
pub(crate) type Ranked = Vec<(String, f64, Vec<(&'static str, f64)>)>;
/// similar.ts rank: files by distance from `reference` (0: the same), each part's features scaled across the set.
pub(crate) fn rank(reference: &Value, items: &[(String, Value)], by: &str) -> Ranked {
    const ALL: [&str; 3] = ["timbre", "rhythm", "harmony"];
    let weight = |g: &str| match g { "timbre" => 0.45, "rhythm" => 0.35, _ => 0.2 };
    let parts: Vec<&'static str> = if by == "all" { ALL.to_vec() } else { ALL.iter().copied().filter(|g| *g == by).collect() };
    // (a record that lacks a part, from an odd cache entry, has fewer numbers and can't be compared: left out)
    let items: Vec<&(String, Value)> = items.iter().filter(|x| parts.iter().all(|g| group(g, &x.1).len() == group(g, reference).len())).collect();
    let mut scale: std::collections::HashMap<&str, Vec<f64>> = Default::default();
    for g in &parts {
        let vecs: Vec<Vec<f64>> = std::iter::once(reference).chain(items.iter().map(|x| &x.1)).map(|f| group(g, f)).collect();
        let n = vecs.len() as f64;
        let dims = vecs[0].len();
        scale.insert(g, (0..dims).map(|i| { let mu = vecs.iter().map(|v| v[i]).sum::<f64>() / n; let sd = (vecs.iter().map(|v| (v[i] - mu).powi(2)).sum::<f64>() / n).sqrt(); if sd == 0.0 || sd.is_nan() { 1.0 } else { sd } }).collect());
    }
    let tonal = |x: &Value| flat_of(x, 1.0) < 0.25;
    let mut out: Ranked = vec![];
    for (file, f) in items.iter().map(|x| (&x.0, &x.1)) {
        let (mut ps, mut total, mut wsum) = (vec![], 0.0, 0.0);
        for g in &parts {
            if *g == "harmony" && by == "all" && !(tonal(reference) && tonal(f)) { continue; }
            let (a, b, sc) = (group(g, reference), group(g, f), &scale[g]);
            let d = (a.iter().enumerate().map(|(i, x)| ((x - b[i]) / sc[i]).powi(2)).sum::<f64>() / a.len() as f64).sqrt();
            ps.push((*g, js_round(d * 100.0) / 100.0));
            total += d * weight(g); wsum += weight(g);
        }
        out.push((file.clone(), js_round(total / f64::max(1e-9, wsum) * 100.0) / 100.0, ps));
    }
    out.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn similar(rest: &[String], as_json: bool) -> Result<String> {
    let a = Args::parse(rest);
    let reference = a.pos.first().map(|p| home(p));
    let Some(mut reference) = reference.filter(|p| p.exists()) else { bail!("usage: togeda similar <audio file | project> [--in <folder>] [--by timbre|rhythm|harmony] [--max n]") };
    let mut rs = reference.to_string_lossy().to_string();
    // (what --json names as the reference: the project given, not its bounce, which is gone when the command ends)
    let given = rs.clone();
    let mut tidy_tmp: Option<Tidy> = None;
    // A project: its mix as it plays now (bounced dry, so no plug-in host is needed), against the library.
    if rs.ends_with(".togeda") || (reference.is_dir() && std::fs::read_dir(&reference).is_ok_and(|r| r.flatten().any(|e| e.file_name().to_string_lossy().ends_with(".togeda")))) {
        let tmp = std::env::temp_dir().join(format!("togeda-similar-{}", &crate::util::uuid().replace('-', "")[..6]));
        std::fs::create_dir_all(&tmp)?;
        tidy_tmp = Some(Tidy(tmp.clone())); // (the bounce is only the reference: gone when the command ends, done or failed)
        let out = tmp.join("mix.wav");
        crate::run(vec!["bounce".into(), rs.clone(), out.to_string_lossy().to_string(), "--dry".into(), "--json".into()])?;
        reference = out;
        rs = reference.to_string_lossy().to_string();
    }
    let _keep = &tidy_tmp;
    let mut ins: Vec<String> = a.str("in").into_iter().collect();
    for (k, v) in &a.order { if k == "in" { if let Some(v) = v { if !ins.contains(v) { ins.push(v.clone()); } } } }
    let roots: Vec<std::path::PathBuf> = if !ins.is_empty() { ins.iter().map(|x| home(x)).collect() } else { sound_roots(None).into_iter().chain([keep_dir().join("freesound")]).filter(|d| d.exists()).collect() };
    let files: Vec<String> = audio_under(&roots, 20000).into_iter().filter(|f| *f != rs).collect();
    let t0 = std::time::Instant::now();
    let all: Vec<String> = std::iter::once(rs.clone()).chain(files).collect();
    let mut feats = features_for(&all, tidy_tmp.as_ref().map(|_| rs.as_str()))?;
    let Some(rf) = feats.iter().find(|x| x.0 == rs).map(|x| x.1.clone()) else { bail!("can't read {rs}") };
    feats.retain(|x| x.0 != rs);
    let by = a.str("by").unwrap_or_else(|| "all".into());
    if !["all", "timbre", "rhythm", "harmony"].contains(&by.as_str()) { bail!("--by timbre, rhythm or harmony"); }
    let max = if a.has("max") { crate::util::num_of(&a.str("max").unwrap_or_default(), "max")? } else { 20.0 };
    let ranked = rank(&rf, &feats, &by);
    let upto = if max.is_nan() { 0 } else if max < 0.0 { (ranked.len() as f64 + max.trunc()).max(0.0) as usize } else { (max.trunc() as usize).min(ranked.len()) };
    let ranked = &ranked[..upto];
    if as_json {
        return Ok(obj(vec![("reference", s(given)), ("compared", n(feats.len() as f64)), ("by", s(by.clone())),
            ("closest", arr(ranked.iter().map(|(f, d, ps)| obj(vec![("file", s(f.clone())), ("distance", n(*d)), ("parts", J::Obj(ps.iter().map(|(k, v)| (k.to_string(), n(*v))).collect()))])).collect()))]).pretty());
    }
    let h = home_dir();
    let mut lines = vec![format!("closest to {} by {by} (of {} files, {} s):", basename(&reference), feats.len(), fixed(t0.elapsed().as_secs_f64(), 1))];
    for (i, (f, d, ps)) in ranked.iter().enumerate() {
        let shown = if !h.is_empty() { f.replacen(&h, "~", 1) } else { f.clone() };
        lines.push(format!("{:>3}  {}  {}{}", i + 1, fixed(*d, 2), if by == "all" { format!("({})  ", ps.iter().map(|(k, v)| format!("{k} {}", num(*v))).collect::<Vec<_>>().join(", ")) } else { String::new() }, shown));
    }
    Ok(lines.join("\n"))
}

// ---------- sounds ----------

struct Sound { path: String, name: String, seconds: Option<f64>, bpm: Option<f64>, key: Option<String> }

fn is_ws(c: char) -> bool { c.is_whitespace() }
/// `(\d{2,3}(?:\.\d+)?)` at `p`, each way the regular expression may try it (longest first), then `tail` decides.
fn number_at(c: &[char], p: usize, tail: &dyn Fn(usize) -> bool) -> Option<f64> {
    let run = c[p..].iter().take_while(|x| x.is_ascii_digit()).count().min(3);
    for k in (2..=run).rev() {
        let q = p + k;
        if c.get(q) == Some(&'.') {
            let frac = c[q + 1..].iter().take_while(|x| x.is_ascii_digit()).count();
            for d in (1..=frac).rev() { if tail(q + 1 + d) { return c[p..q + 1 + d].iter().collect::<String>().parse().ok(); } }
        }
        if tail(q) { return c[p..q].iter().collect::<String>().parse().ok(); }
    }
    None
}
/// togeda.ts fromName: the tempo and key a sound's name says.
fn from_name(name: &str) -> (Option<f64>, Option<String>) {
    let c: Vec<char> = name.chars().collect();
    // "124bpm", "124 - bpm": /(?:^|[^\d.])(\d{2,3}(?:\.\d+)?)\s*-?\s*bpm/i
    let bpm_tail = |q: usize| { let mut i = q; while c.get(i).is_some_and(|x| is_ws(*x)) { i += 1; } if c.get(i) == Some(&'-') { i += 1; } while c.get(i).is_some_and(|x| is_ws(*x)) { i += 1; } c.get(i..i + 3).is_some_and(|w| w.iter().collect::<String>().to_lowercase() == "bpm") };
    let mut said = None;
    for p in 0..=c.len() {
        if p == 0 { if let Some(v) = number_at(&c, 0, &bpm_tail) { said = Some(v); break; } }
        if p < c.len() && !c[p].is_ascii_digit() && c[p] != '.' { if let Some(v) = number_at(&c, p + 1, &bpm_tail) { said = Some(v); break; } }
    }
    // the first separate number of 50-220: matchAll(/[_\s-](\d{2,3})(?=[_\s-])/g) over " name "
    let padded: Vec<char> = std::iter::once(' ').chain(c.iter().copied()).chain(std::iter::once(' ')).collect();
    let sep = |x: char| x == '_' || x == '-' || is_ws(x);
    let mut loose = None;
    let mut i = 0;
    while i < padded.len() {
        if sep(padded[i]) {
            let run = padded[i + 1..].iter().take_while(|x| x.is_ascii_digit()).count().min(3);
            let found = (2..=run).rev().find(|k| padded.get(i + 1 + k).is_some_and(|x| sep(*x)));
            if let Some(k) = found {
                let v: f64 = padded[i + 1..i + 1 + k].iter().collect::<String>().parse().unwrap_or(f64::NAN);
                if (50.0..=220.0).contains(&v) && loose.is_none() { loose = Some(v); }
                i += 1 + k;
                continue;
            }
        }
        i += 1;
    }
    let b = said.or(loose);
    let bpm = b.filter(|b| (50.0..=220.0).contains(b));
    // /(?:^|[\s_-])([A-G](?:#|b)?)\s*(maj|major|min|minor|m)?(?=[\s_.-]|$)/
    let look = |r: usize| r >= c.len() || is_ws(c[r]) || c[r] == '_' || c[r] == '.' || c[r] == '-';
    let mut key = None;
    'scan: for p in 0..c.len() {
        for start in [if p == 0 { Some(0) } else { None }, if sep(c[p]) { Some(p + 1) } else { None }].into_iter().flatten() {
            if !c.get(start).is_some_and(|x| ('A'..='G').contains(x)) { continue; }
            let note = c[start];
            for acc in [true, false] {
                let after = start + 1 + usize::from(acc);
                if acc && !matches!(c.get(start + 1), Some('#' | 'b')) { continue; }
                let ws = c[after.min(c.len())..].iter().take_while(|x| is_ws(**x)).count();
                for w in (0..=ws).rev() {
                    let q = after + w;
                    for g in ["maj", "major", "min", "minor", "m"] {
                        if c.get(q..q + g.len()).is_some_and(|s| s.iter().collect::<String>() == g) && look(q + g.len()) {
                            let a = if acc { c[start + 1].to_string() } else { String::new() };
                            key = Some(format!("{note}{a}{}", if matches!(g, "min" | "minor" | "m") { "m" } else { "" }));
                            break 'scan;
                        }
                    }
                    if look(q) { key = Some(format!("{note}{}", if acc { c[start + 1].to_string() } else { String::new() })); break 'scan; }
                }
            }
        }
    }
    (bpm, key)
}

/// ICU-like order for names: punctuation, digits, letters (case-insensitive first, lowercase before uppercase).
pub(crate) fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn class(c: char) -> (u8, u32) {
        const PUNCT: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
        if let Some(i) = PUNCT.find(c) { return (0, i as u32); }
        if c.is_ascii_digit() { return (1, c as u32); }
        (2, c.to_lowercase().next().unwrap_or(c) as u32)
    }
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    for (p, q) in x.iter().zip(&y) { let o = class(*p).cmp(&class(*q)); if o != std::cmp::Ordering::Equal { return o; } }
    let o = x.len().cmp(&y.len());
    if o != std::cmp::Ordering::Equal { return o; }
    for (p, q) in x.iter().zip(&y) { if p != q { return match (p.is_lowercase(), q.is_lowercase()) { (true, false) => std::cmp::Ordering::Less, (false, true) => std::cmp::Ordering::Greater, _ => p.cmp(q) }; } }
    std::cmp::Ordering::Equal
}

/// A WAV's frames and rate from its first 64 KB (wav.ts wavHead), `total` being the file's size.
fn wav_len(b: &[u8], total: u64) -> Option<f64> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" { return None; }
    let u32at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let u16at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    let mut o = 12usize;
    while o + 8 <= b.len() {
        let id = &b[o..o + 4];
        let size = u32at(o + 4) as usize;
        if id == b"fmt " {
            if size < 16 || o + 8 + size > b.len() { return None; }
            let mut format = u16at(o + 8);
            if format == 0xfffe { if size < 40 { return None; } format = u16at(o + 32); }
            let (ch, rate, align, bits) = (u16at(o + 10), u32at(o + 12), u16at(o + 20), u16at(o + 22));
            if (format != 1 && format != 3) || ch == 0 || rate == 0 || bits == 0 || align as u32 != ch as u32 * (bits as u32).div_ceil(8) { return None; }
            fmt = Some((format, ch, rate, bits));
        }
        if id == b"data" {
            let (_, ch, rate, bits) = fmt?;
            let have = (size as u64).min(total.saturating_sub(o as u64 + 8));
            return Some((have / (ch as u64 * (bits as u64).div_ceil(8))) as f64 / rate as f64);
        }
        o += 8 + size + (size & 1);
    }
    None
}

/// `[...text.matchAll(/#([\w-]+)/g)]`: the ids after each `#`.
fn hash_ids(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (vec![], 0);
    while i < c.len() {
        if c[i] == '#' {
            let n = c[i + 1..].iter().take_while(|x| x.is_ascii_alphanumeric() || **x == '_' || **x == '-').count();
            if n > 0 { out.push(c[i + 1..i + 1 + n].iter().collect()); i += 1 + n; continue; }
        }
        i += 1;
    }
    out
}

/// togeda.ts keyHeard: each file's heard key, asked once per run.
static KEY_HEARD: std::sync::Mutex<Vec<(String, Option<String>)>> = std::sync::Mutex::new(Vec::new());
/// A sound's key as heard (togeda-render analyze-wav, when sure), else its name's; the name's words when they say the same key.
fn sound_key(x: &Sound) -> Option<String> {
    let known = KEY_HEARD.lock().unwrap().iter().find(|e| e.0 == x.path).map(|e| e.1.clone());
    let k = match known {
        Some(k) => k,
        None => {
            let k = render_ordered(&["analyze-wav", &x.path]).ok().and_then(|j| { let key = j.get("key")?; if f(key.get("confidence")) > 0.6 { if let Some(J::Str(nm)) = key.get("name") { return Some(nm.clone()); } } None });
            KEY_HEARD.lock().unwrap().push((x.path.clone(), k.clone()));
            k
        }
    };
    let same = match (&k, &x.key) {
        (Some(a), Some(b)) => match (crate::midi::parse_scale(a), crate::midi::parse_scale(b)) { (Some(p), Some(q)) => p.root == q.root && p.mode == q.mode, _ => false },
        _ => false,
    };
    if same { x.key.clone() } else { k.or_else(|| x.key.clone()) }
}
/// togeda.ts keyShift: the fewest semitones (-6 to 5) that move a loop in `from` into the key `to` (the relative minor or major when one is minor).
fn key_shift(from: &crate::midi::Scale, to: &crate::midi::Scale) -> i64 {
    let minor = |m: &str| ["minor", "dorian", "phrygian", "harmonic", "melodic", "minor-pent", "blues"].contains(&m);
    let target = if minor(&from.mode) == minor(&to.mode) { to.root } else if minor(&from.mode) { (to.root + 9) % 12 } else { (to.root + 3) % 12 };
    (((target - from.root) % 12 + 18) % 12) - 6
}

fn sound_tempo(x: &Sound) -> Option<f64> {
    let rate = crate::hits::RATE;
    let mut secs = x.seconds;
    // probe: togeda-render's (frames at 48 kHz); a failure keeps the list's seconds
    if let Ok(j) = crate::hits::render_json(&["probe", &x.path]) {
        let (fr, rt) = (j.get("frames").and_then(Value::as_f64).unwrap_or(0.0), j.get("rate").and_then(Value::as_f64).unwrap_or(0.0));
        if fr > 0.0 { secs = Some(js_round(fr * rate / rt) / rate); }
    }
    let loop_ = secs.is_some_and(|s| s != 0.0 && (1.0..=40.0).contains(&s));
    let whole = |b: f64| -> Option<f64> { if !loop_ { return None; } let s = secs.unwrap(); [1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0].iter().map(|bars| bars * 4.0 * 60.0 / s).find(|w| (w - b).abs() <= b * 0.02) };
    let mu = crate::hits::render_json(&["music", &x.path]).ok().and_then(|j| { let (b, c) = (j.get("bpm")?.as_f64()?, j.get("beatConfidence")?.as_f64()?); (b > 0.0 && c > 2.0).then(|| r1(b)) });
    let beats = crate::hits::render_json(&["beats", &x.path]).ok().and_then(|j| { let (b, c) = (j.get("bpm")?.as_f64()?, j.get("confidence")?.as_f64()?); (b > 0.0 && c > 2.0).then(|| r1(b)) });
    let ears: Vec<f64> = [mu, beats].into_iter().flatten().collect();
    let heard = ears.iter().copied().find(|b| whole(*b).is_some()).or(ears.first().copied());
    let named = x.bpm;
    let mut bpm = heard.or(named);
    if let (Some(h), Some(nm)) = (heard, named) { for k in [1.0, 0.5, 2.0] { if (h * k - nm).abs() <= f64::max(1.5, nm * 0.02) { bpm = Some(nm); break; } } }
    let bpm = bpm?;
    if let Some(w) = whole(bpm) { return Some(js_round(w * 100.0) / 100.0); }
    if heard.is_none() && loop_ {
        let s = secs.unwrap();
        let mut all: Vec<f64> = [1.0, 2.0, 4.0, 8.0, 16.0].iter().map(|bars| bars * 4.0 * 60.0 / s).filter(|b| (60.0..=200.0).contains(b)).collect();
        if !all.is_empty() { all.sort_by(|p, q| (p - bpm).abs().partial_cmp(&(q - bpm).abs()).unwrap_or(std::cmp::Ordering::Equal)); return Some(js_round(all[0] * 100.0) / 100.0); }
    }
    Some(r1(bpm))
}

fn find_sounds(words: &[String], inn: Option<&str>, limit: f64, min: Option<f64>, max: Option<f64>, bpm: Option<f64>, key: Option<&str>) -> Vec<Sound> {
    let want: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut hits: Vec<Sound> = vec![];
    fn walk(dir: &std::path::Path, depth: usize, want: &[String], bpm: Option<f64>, key: Option<&str>, hits: &mut Vec<Sound>) {
        if depth > 12 { return; }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        names.sort();
        for n in names {
            if n.starts_with('.') || n == "Backups" || n == "Bounced Files" || n.ends_with(".app") || n.ends_with(".photoslibrary") || n.ends_with(".musiclibrary") { continue; }
            let p = dir.join(&n);
            let Ok(st) = std::fs::metadata(&p) else { continue };
            if st.is_dir() {
                if n == "Audio Files" && std::fs::read_dir(dir).is_ok_and(|r| r.flatten().any(|e| e.file_name().to_string_lossy().ends_with(".togeda"))) { continue; }
                walk(&p, depth + 1, want, bpm, key, hits);
                continue;
            }
            if !audio_name(&n) { continue; }
            let ps = p.to_string_lossy().to_string();
            let hay = ps.to_lowercase();
            if !want.iter().all(|w| hay.contains(w.as_str())) { continue; }
            let stem = match n.rfind('.') { Some(i) if i > 0 => n[..i].to_string(), _ => n.clone() };
            let (mb, mk) = from_name(&stem);
            if let (Some(o), Some(m)) = (bpm.filter(|b| *b != 0.0), mb) { if (m - o).abs() > 1.0 { continue; } }
            if let Some(k) = key.filter(|k| !k.is_empty()) { if mk.clone().unwrap_or_default().to_lowercase() != k.to_lowercase() { continue; } }
            hits.push(Sound { path: ps, name: stem, seconds: None, bpm: mb, key: mk });
        }
    }
    for r in sound_roots(inn) { walk(&r, 0, &want, bpm, key, &mut hits); }
    hits.sort_by(|x, y| x.name.encode_utf16().count().cmp(&y.name.encode_utf16().count()).then_with(|| locale_cmp(&x.name, &y.name)).then_with(|| locale_cmp(&x.path, &y.path)));
    let mut out = vec![];
    for mut h in hits {
        if out.len() as f64 >= limit { break; }
        let len = (|| -> Option<f64> {
            use std::io::Read;
            let mut head = vec![0u8; 1 << 16];
            let mut f = std::fs::File::open(&h.path).ok()?;
            let got = f.read(&mut head).ok()?;
            let total = std::fs::metadata(&h.path).ok()?.len();
            if let Some(l) = wav_len(&head[..got], total) { return Some(l); }
            let j = crate::hits::render_json(&["probe", &h.path]).ok()?;
            Some(j.get("frames")?.as_f64()? / j.get("rate")?.as_f64()?)
        })();
        let Some(len) = len else { continue };
        let secs = js_round(len * 100.0) / 100.0;
        h.seconds = Some(secs);
        if min.is_some_and(|m| secs < m) || max.is_some_and(|m| secs > m) { continue; }
        out.push(h);
    }
    out
}

fn sounds(rest: &[String], agent: &str, dry: bool, as_json: bool, wrap: Wrap) -> Result<String> {
    let a = Args::parse(rest);
    let flag_num = |k: &str| -> Result<Option<f64>> { match a.flags.get(k) { None => Ok(None), Some(v) => Ok(Some(crate::util::num_of(v.as_deref().unwrap_or("true"), k)?)) } };
    let truthy_flag = |k: &str| a.flags.get(k).is_some_and(|v| v.as_deref() != Some(""));
    let limit = if truthy_flag("limit") { flag_num("limit")?.unwrap_or(30.0) } else { 30.0 };
    let min = flag_num("min")?;
    let max = flag_num("max")?;
    let bpm = if truthy_flag("bpm") { flag_num("bpm")? } else { None };
    let mut list = find_sounds(&a.pos, a.flags.get("in").map(|v| v.clone().unwrap_or_else(|| "true".into())).as_deref(), limit, min, max, bpm, if truthy_flag("key") { a.str("key") } else { None }.as_deref());
    if let Some(Some(like)) = a.flags.get("like") {
        let r = home(like);
        let rs = r.to_string_lossy().to_string();
        let all: Vec<String> = std::iter::once(rs.clone()).chain(list.iter().map(|x| x.path.clone())).collect();
        let mut feats = features_for(&all, None)?;
        let Some(rf) = feats.iter().find(|x| x.0 == rs).map(|x| x.1.clone()) else { bail!("--like: can't read {like}") };
        feats.retain(|x| x.0 != rs);
        let by = a.str("by").unwrap_or_else(|| "all".into());
        let order: std::collections::HashMap<String, usize> = rank(&rf, &feats, &by).into_iter().enumerate().map(|(i, r)| (r.0, i)).collect();
        list.sort_by_key(|x| order.get(&x.path).copied().unwrap_or(1_000_000_000));
    }
    if truthy_flag("tempo") { for x in list.iter_mut() { x.bpm = sound_tempo(x); } }
    if truthy_flag("import") {
        let project = a.str("import").unwrap_or_default();
        let pick: Vec<f64> = match a.str("pick").filter(|_| truthy_flag("pick")) { Some(p) => p.split(',').map(|x| crate::util::num_of(x, "pick").map(|v| v - 1.0)).collect::<Result<_>>()?, None => vec![0.0] };
        let at = |i: f64| -> Option<&Sound> { if i >= 0.0 && i.fract() == 0.0 { list.get(i as usize) } else { None } };
        // (each imported id pairs with its own sound: a pick that matched nothing leaves a gap in neither list)
        let picked: Vec<&Sound> = pick.iter().filter_map(|i| at(*i)).collect();
        let files: Vec<String> = picked.iter().map(|x| x.path.clone()).collect();
        if files.is_empty() { bail!("no sound to import: nothing matched"); }
        let mut argv: Vec<String> = vec!["import".into(), project.clone()];
        argv.extend(files);
        if truthy_flag("track") { argv.extend(["--track".into(), a.str("track").unwrap_or_default()]); }
        if truthy_flag("at") { argv.extend(["--at".into(), a.str("at").unwrap_or_default()]); }
        argv.extend(["--agent".into(), agent.to_string()]);
        if dry { argv.push("--dry-run".into()); }
        let done = crate::run(argv)?;
        if dry || a.has("no-warp") { return Ok(done); }
        // Loops follow the project's tempo (Warp on at the loop's own tempo: its name, else measured), and its key.
        let (proj, proj_scale) = { let o = open(&project)?; let sg = o.ed.song(); (sg.bpm, crate::midi::song_scale(&sg)) };
        let ids = hash_ids(&done);
        let mut lines: Vec<String> = vec![done];
        for (i, id) in ids.iter().enumerate() {
            let x = picked.get(i).copied();
            let bpm = x.and_then(sound_tempo);
            let mut shift = 0i64;
            if let (Some(ps), Some(x)) = (&proj_scale, x) {
                if !a.has("no-key") && x.seconds.unwrap_or(0.0) >= 1.0 {
                    if let Some(ls) = sound_key(x).and_then(|k| crate::midi::parse_scale(&k)) { shift = key_shift(&ls, ps); }
                }
            }
            if let (Some(x), Some(b)) = (x, bpm) { if let Some(nb) = x.bpm { if (b - nb).abs() >= 0.5 { lines.push(format!("  {}: its name says {} BPM, it plays {}", x.name, num(nb), num(b))); } } }
            if let Some(x) = x { if let Some(k) = x.key.as_ref().filter(|k| !k.is_empty()) { let heard = sound_key(x); if heard.as_deref() != Some(k.as_str()) { lines.push(format!("  {}: its name says {k}, it sounds in {}", x.name, heard.unwrap_or_else(|| "null".into()))); } } }
            let tempo_off = bpm.is_some_and(|b| (b - proj).abs() >= 0.5) && x.and_then(|x| x.seconds).unwrap_or(0.0) >= 1.0;
            if !tempo_off && shift == 0 { continue; }
            let mut w: Vec<String> = vec!["warp".into(), project.clone(), format!("#{id}"), "on".into(), "--bpm".into(), num(bpm.unwrap_or(proj))];
            if shift != 0 { w.extend(["--transpose".into(), shift.to_string()]); }
            w.extend(["--agent".into(), agent.to_string()]);
            lines.push(crate::run(w)?);
        }
        let out = lines.join("\n");
        return Ok(if as_json { wrap(s(out), None) } else { out });
    }
    if as_json {
        return Ok(wrap(arr(list.iter().map(|x| obj(vec![("path", s(x.path.clone())), ("name", s(x.name.clone())), ("seconds", x.seconds.map_or(J::Null, n)), ("bpm", x.bpm.map_or(J::Null, n)), ("key", x.key.clone().map_or(J::Null, s))])).collect()), None));
    }
    let rows: Vec<String> = list.iter().enumerate().map(|(i, x)| format!("{} {}  {} s{}{}  {}", i + 1, x.name, x.seconds.map_or("?".to_string(), num), x.bpm.filter(|b| *b != 0.0).map_or(String::new(), |b| format!("  {} BPM", num(b))), x.key.as_ref().filter(|k| !k.is_empty()).map_or(String::new(), |k| format!("  {k}")), x.path)).collect();
    if rows.is_empty() { return Ok(format!("no sounds with {} in {}", a.pos.join(" "), sound_roots(a.flags.get("in").map(|v| v.clone().unwrap_or_else(|| "true".into())).as_deref()).iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>().join(", "))); }
    Ok(rows.join("\n"))
}
