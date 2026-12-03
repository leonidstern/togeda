#![allow(clippy::type_complexity, clippy::manual_range_contains, clippy::needless_range_loop, clippy::redundant_closure, clippy::assigning_clones, clippy::useless_asref, clippy::unnecessary_to_owned)]
//! `compare` and `match` (web/scripts/headless/togeda.ts `compare`, `streaming`, `eqMatch`): the mix next to references,
//! to itself before the last run or to another project, and the EQ that follows from the gaps. `compare --deep` is
//! ops_compare_deep.rs; `compare --taste` is a `taste check` of the project.
use crate::args::Args;
use crate::json::*;
use crate::ops_core::Out;
use crate::ops_fx::find_plugin;
use crate::ops_measure::{analyze, at, list, look_at_file, nf, sf};
use crate::util::r1;
use crate::ops_midi::home;
use crate::ops_spectrum::hz_text;
use crate::project::Open;
use crate::util::*;
use crate::view::*;
use anyhow::{bail, Result};
use togeda_project::edit::NewFx;

fn nj(x: Option<f64>) -> J { x.map_or(J::Null, J::Num) }
fn sign1(v: f64) -> &'static str { if v > 0.0 { "+" } else { "" } }

/// How streaming services would play the mix: the gain each applies to reach its loudness, and whether a true peak
/// over -1 dBTP may clip after their lossy encoding.
fn streaming(l: &J) -> J {
    let (Some(lufs), Some(tp)) = (nf(l, &["lufs"]), nf(l, &["truePeak"])) else { return J::Null };
    let spotify = (-14.0 - lufs).min((-1.0 - tp).max(0.0));
    let apple = -16.0 - lufs;
    let youtube = 0f64.min(-14.0 - lufs);
    let clip = tp > -1.0;
    let sp = if -14.0 - lufs > 0.0 { spotify } else { -14.0 - lufs };
    obj(vec![
        ("spotify", obj(vec![("gainDb", n(r1(sp))), ("plays", n(r1(lufs + sp)))])),
        ("appleMusic", obj(vec![("gainDb", n(r1(apple))), ("plays", n(r1(lufs + apple)))])),
        ("youtube", obj(vec![("gainDb", n(r1(youtube))), ("plays", n(r1(lufs + youtube)))])),
        ("clipRisk", if clip { s(format!("true peak {} dBTP: may clip after encoding (keep it under -1)", num(tp))) } else { J::Null }),
    ])
}

fn first_plugin(names: &[&str]) -> Option<String> { names.iter().find_map(|n| find_plugin(n).ok().map(|p| p.name)) }

pub fn compare_op(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    Ok(Out::Json(compare(o, &a.pos, a)?))
}

/// `compare(o, refs, {from, to, before, runs, since, with, deep, taste})`.
pub fn compare(o: &Open, refs: &[String], a: &Args) -> Result<J> {
    let (from, to) = (a.str("from").filter(|x| !x.is_empty()), a.str("to").filter(|x| !x.is_empty()));
    let truthy = |k: &str| a.flags.get(k).is_some_and(|v| v.as_deref() != Some(""));
    let before_flag = truthy("before");
    let runs: Option<f64> = if truthy("runs") { crate::ops_midi::fnum(a, "runs", "runs")?.filter(|r| *r != 0.0) } else { None };
    let since = a.str("since").filter(|x| !x.is_empty());
    let with = a.str("with").filter(|x| !x.is_empty());
    let deep = truthy("deep");
    // --taste <profile> (taste ear 1): where the project falls outside a taste profile's ranges, alone or with references.
    let tasted: Option<J> = if truthy("taste") {
        let name = match a.flags.get("taste") { Some(Some(v)) => v.clone(), _ => "true".to_string() };
        Some(crate::ops_taste_cmd::taste_check(&o.own.to_string_lossy(), &name)?.0)
    } else { None };
    let list_of = |k: &str| -> Vec<J> { match tasted.as_ref().and_then(|t| t.get(k)) { Some(J::Arr(l)) => l.clone(), _ => vec![] } };
    if let Some(ts) = &tasted {
        if refs.is_empty() && !before_flag && runs.is_none() && since.is_none() && with.is_none() {
            let label = match ts.get("profile") { Some(J::Str(p)) => p.clone(), _ => String::new() };
            return Ok(obj(vec![("comparedWith", s(format!("taste {label}"))), ("summary", arr(list_of("outside"))), ("taste", ts.clone()), ("suggested", arr(list_of("suggested")))]));
        }
    }
    let mine = analyze(o, from.as_deref(), to.as_deref())?;
    let deep = if deep && !refs.is_empty() { Some(crate::ops_compare_deep::compare_deep(o, &home(&refs[0]))?) } else { None };
    let (theirs, label): (Vec<J>, String);
    if before_flag || runs.is_some() || since.is_some() {
        let was = match &since {
            Some(sn) => before_open_since(o, sn)?,
            None => crate::ops_measure::was_open(o, crate::hist::before(&o.ed.doc, None, Some(runs.unwrap_or(1.0)))?),
        };
        theirs = vec![analyze(&was, from.as_deref(), to.as_deref())?];
        label = match &since { Some(sn) => format!("the project {sn} ago"), None => format!("before the last {}", if runs.is_some_and(|r| r > 1.0) { format!("{} runs", num(runs.unwrap())) } else { "run".to_string() }) };
    } else if let Some(w) = &with {
        let other = crate::project::open(w)?;
        theirs = vec![analyze(&other, from.as_deref(), to.as_deref())?];
        label = basename(&other.file);
    } else {
        if refs.is_empty() { bail!("compare: a reference file (or several), or --before / --with <project>"); }
        let mut v = vec![];
        for f in refs {
            let file = home(f);
            if !file.exists() { bail!("no reference file {f}"); }
            v.push(look_at_file(&file.to_string_lossy())?);
        }
        label = if v.len() == 1 { basename(std::path::Path::new(&refs[0])) } else { format!("the average of {} references", v.len()) };
        theirs = v;
    }
    let avg = |get: &dyn Fn(&J) -> Option<f64>| -> Option<f64> {
        let v: Vec<f64> = theirs.iter().filter_map(|l| get(l)).filter(|x| x.is_finite()).collect();
        if v.is_empty() { None } else { Some(r1(v.iter().fold(0.0, |a, c| a + c) / v.len() as f64)) }
    };
    let row = |path: &'static [&'static str]| -> (Option<f64>, Option<f64>, Option<f64>) {
        let x = nf(&mine, path);
        let y = avg(&|l: &J| nf(l, path));
        (x, y, match (x, y) { (Some(x), Some(y)) => Some(r1(x - y)), _ => None })
    };
    let rows: Vec<(&str, (Option<f64>, Option<f64>, Option<f64>))> = vec![
        ("lufs", row(&["lufs"])), ("loudnessRange", row(&["loudnessRange"])), ("truePeak", row(&["truePeak"])), ("plrDb", row(&["dynamics", "plrDb"])),
        ("crestDb", row(&["dynamics", "crestDb"])), ("punchDb", row(&["dynamics", "punchDb"])), ("transientsPerSecond", row(&["dynamics", "transientsPerSecond"])),
        ("correlation", row(&["mono", "correlation"])), ("lowPercent", row(&["balance", "lowPercent"])), ("midPercent", row(&["balance", "midPercent"])), ("highPercent", row(&["balance", "highPercent"])),
    ];
    let rv = |k: &str| rows.iter().find(|r| r.0 == k).map(|r| r.1).unwrap();
    // bands: hz, mix, reference, difference
    let bands: Vec<(f64, Option<f64>, Option<f64>, Option<f64>)> = list(&mine, &["bands"]).iter().enumerate().map(|(i, bd)| {
        let hz = nf(bd, &["hz"]).unwrap_or(f64::NAN);
        let db = nf(bd, &["db"]);
        let rf = avg(&|l: &J| list(l, &["bands"]).get(i).and_then(|x| nf(x, &["db"])));
        (hz, db, rf, db.map(|d| r1(d - rf.unwrap_or(d))))
    }).collect();
    let mut say: Vec<String> = vec![];
    let lu = rv("lufs").2;
    if let Some(l) = lu { if l.abs() >= 1.0 { say.push(format!("{} LU {} than {}", num(l.abs()), if l < 0.0 { "quieter" } else { "louder" }, label)); } }
    let mut off: Vec<&(f64, Option<f64>, Option<f64>, Option<f64>)> = bands.iter().filter(|x| x.3.is_some_and(|d| d.abs() >= 2.0)).collect();
    off.sort_by(|x, y| y.3.unwrap().abs().partial_cmp(&x.3.unwrap().abs()).unwrap_or(std::cmp::Ordering::Equal));
    for bd in off.iter().take(3) { let d = bd.3.unwrap(); say.push(format!("{} dB {} around {}", num(d.abs()), if d > 0.0 { "more" } else { "less" }, hz_text(bd.0))); }
    if let Some(p) = rv("plrDb").2 { if p.abs() >= 2.0 { say.push(if p > 0.0 { format!("more open: {} dB more peak over loudness", num(p)) } else { format!("more squashed: {} dB less peak over loudness", num(-p)) }); } }
    if let Some(w) = rv("correlation").2 { if w.abs() >= 0.1 { say.push(if w > 0.0 { "narrower (more mono)".into() } else { "wider".into() }); } }
    // Suggested moves: commands to try, never run here.
    let mut moves: Vec<String> = vec![];
    let sg = o.ed.song();
    let pq = s(o.own.to_string_lossy().to_string()).compact();
    let mine_tp = nf(&mine, &["truePeak"]);
    if let (Some(l), Some(tp)) = (lu, mine_tp) {
        if l <= -1.0 {
            let room = -1.0 - tp;
            if room >= 0.5 {
                moves.push(format!("togeda mix {pq} main --volume {} --dry-run   # louder by {} dB, keeping the true peak under -1 dBTP", num(r1((-l).min(room) + sg.main.as_ref().map_or(0.0, |m| m.volume_db))), num(r1((-l).min(room)))));
            }
            if -l > room + 0.5 {
                if let Some(lim) = first_plugin(&["Pro-L 2", "AUPeakLimiter"]) {
                    moves.push(format!("togeda fx {pq} main add {} --dry-run   # the rest ({} dB) needs a limiter on Main", s(lim).compact(), num(r1(-l - 0f64.max(room)))));
                }
            }
        }
    }
    let mut big: Vec<&(f64, Option<f64>, Option<f64>, Option<f64>)> = bands.iter().filter(|x| x.3.is_some_and(|d| d.abs() >= 3.0)).collect();
    big.sort_by(|x, y| y.3.unwrap().abs().partial_cmp(&x.3.unwrap().abs()).unwrap_or(std::cmp::Ordering::Equal));
    if !big.is_empty() {
        if let Some(eq) = first_plugin(&["Pro-Q 3", "Pro-Q 4", "AUNBandEQ"]) {
            let what: Vec<String> = big.iter().take(3).map(|x| { let d = x.3.unwrap(); format!("{} ~{} dB at {}", if d > 0.0 { "cut" } else { "boost" }, num(6f64.min(js_round(d / 2.0).abs())), hz_text(x.0)) }).collect();
            moves.push(format!("togeda fx {pq} main add {} --dry-run   # then {}", s(eq).compact(), what.join(", ")));
        }
    }
    let tempos: Vec<f64> = theirs.iter().filter_map(|l| nf(l, &["tempo"])).filter(|x| *x != 0.0).collect();
    let bpm = nf(&mine, &["project", "bpm"]).unwrap_or(0.0);
    if !refs.is_empty() && !tempos.is_empty() && bpm != 0.0 && (tempos[0] - bpm).abs() > 1.0 { moves.push(format!("togeda tempo {pq} {} --dry-run   # the reference's tempo", num(js_round(tempos[0])))); }
    let tri = |v: (Option<f64>, Option<f64>, Option<f64>)| arr(vec![nj(v.0), nj(v.1), nj(v.2)]);
    let mut out: Vec<(&str, J)> = vec![("comparedWith", s(label.clone())), ("columns", arr(vec![s("mix"), s("reference"), s("difference")]))];
    for (k, v) in &rows { out.push((k, tri(*v))); }
    out.push(("bands", arr(bands.iter().map(|b| obj(vec![("hz", n(b.0)), ("mix", nj(b.1)), ("reference", nj(b.2)), ("difference", nj(b.3))])).collect())));
    out.push(("tempo", obj(vec![("project", n(bpm)), ("mix", at(&mine, &["tempo"]).cloned().unwrap_or(J::Null)), ("reference", arr(theirs.iter().map(|l| at(l, &["tempo"]).cloned().unwrap_or(J::Null)).collect()))])));
    out.push(("key", obj(vec![("mix", at(&mine, &["key"]).cloned().unwrap_or(J::Null)), ("reference", arr(theirs.iter().map(|l| at(l, &["key"]).cloned().unwrap_or(J::Null)).collect()))])));
    out.push(("summary", arr(if say.is_empty() { vec![s(format!("close to {label}"))] } else { say.into_iter().map(J::Str).collect() })));
    out.push(("streaming", streaming(&mine)));
    if let Some(d) = &deep { moves.extend(d.1.iter().cloned()); }
    out.push(("suggested", arr(moves.into_iter().map(J::Str).chain(list_of("suggested")).collect())));
    out.push(("plugins", s(sf(&mine, &["plugins"]))));
    if let Some(d) = deep { out.push(("deep", d.0)); }
    if let Some(ts) = tasted { out.push(("taste", ts)); }
    Ok(J::Obj(out.into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
}

fn before_open_since(o: &Open, since: &str) -> Result<Open> {
    Ok(crate::ops_measure::was_open(o, crate::hist::before(&o.ed.doc, Some(since), None)?))
}

/// EQ match: the octave bands where the mix differs from the reference by 2 dB or more, each moved half the way, at
/// most 6 dB, on an AUNBandEQ (or `--cut <hz>`: one band cut where two parts clash).
pub fn match_op(o: &mut Open, a: &Args) -> Result<Out> {
    if std::env::consts::OS != "macos" { bail!("match uses Apple's AUNBandEQ: a Mac only for now"); }
    let lin = |v: f64, lo: f64, hi: f64| 0f64.max(1f64.min((v - lo) / (hi - lo)));
    let sg = o.ed.song();
    let target_of = |a: &Args| -> Result<togeda_project::types::Track> {
        match a.flags.get("track") {
            Some(Some(t)) if t.to_lowercase() != "main" => Ok(find_track(&sg, t)?.clone()),
            _ => sg.main.clone().ok_or_else(|| anyhow::anyhow!("no Main to put it on")),
        }
    };
    if a.has("cut") {
        let target = target_of(a)?;
        let hz = crate::ops_midi::fnum(a, "cut", "cut")?.unwrap_or(1.0);
        let gain = crate::ops_midi::fnum(a, "db", "db")?.unwrap_or(-4.0);
        let width = crate::ops_midi::fnum(a, "width", "width")?.unwrap_or(0.66);
        if !(hz >= 20.0 && hz <= 20000.0) || !(gain >= -24.0 && gain <= 12.0) { bail!("--cut 20-20000 Hz, --db -24 to 12"); }
        let eq = find_plugin("AU:aufx:nbeq:appl")?;
        let fx_of = |o: &Open| -> Vec<togeda_project::types::FxSlot> { let s = o.ed.song(); track_by_id(&s, &target.id).map_or(vec![], |t| t.fx.clone()) };
        let key = match fx_of(o).into_iter().find(|x| x.plugin == eq.id) {
            Some(x) => x.key,
            None => {
                let key: String = uuid().replace('-', "").chars().take(16).collect();
                o.ed.add_fx(&target.id, &NewFx { key: key.clone(), plugin: eq.id.clone(), name: eq.name.clone(), vendor: eq.vendor.clone(), format: eq.format.clone(), inst: false }, true);
                for i in 0..16 { o.ed.set_fx_param(&target.id, &key, &(1000 + i).to_string(), 1.0, false); }
                key
            }
        };
        let fresh = fx_of(o).into_iter().find(|x| x.key == key).ok_or_else(|| anyhow::anyhow!("no slot"))?;
        let p = |k: usize| fresh.params.get(&k.to_string()).copied();
        // The band already at this frequency (within a third), else the first one off.
        let mut i = (0..16usize).find(|k| p(1000 + k) == Some(0.0) && ((10.0 + p(3000 + k).unwrap_or(0.0) * 23510.0) / hz).log2().abs() < 1.0 / 3.0);
        if i.is_none() { i = (0..16usize).find(|k| p(1000 + k).unwrap_or(1.0) != 0.0); }
        let Some(i) = i else { bail!("{}'s EQ has all 16 bands in use", target.name) };
        for (base, v) in [(1000, 0.0), (2000, 0.0), (3000, lin(hz, 10.0, 23520.0)), (4000, lin(gain, -96.0, 24.0)), (5000, lin(width, 0.05, 5.0))] {
            o.ed.set_fx_param(&target.id, &key, &(base + i).to_string(), v, false);
        }
        return Ok(Out::Text(format!("{}: {}{} dB bell at {}, {} octaves (AUNBandEQ band {}); then togeda masking to see the clash again", target.name, sign1(gain), num(gain), hz_text(hz), num(width), i + 1)));
    }
    let Some(reference) = a.pos.first().cloned() else { bail!("match <project> <reference.wav>") };
    let c = compare(o, std::slice::from_ref(&reference), a)?;
    let mut moves: Vec<(f64, f64)> = list(&c, &["bands"]).iter().filter_map(|b| {
        let (hz, d) = (nf(b, &["hz"])?, nf(b, &["difference"])?);
        (d.abs() >= 2.0 && hz >= 60.0 && hz <= 8500.0).then_some((hz, d))
    }).collect();
    moves.sort_by(|x, y| y.1.abs().partial_cmp(&x.1.abs()).unwrap_or(std::cmp::Ordering::Equal));
    moves.truncate(6);
    moves.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    let moves: Vec<(f64, f64)> = moves.into_iter().map(|(hz, d)| (hz, (-6f64).max(6f64.min(r1(-d / 2.0))))).collect();
    let base = basename(std::path::Path::new(&reference));
    if moves.is_empty() { return Ok(Out::Text(format!("already within 2 dB of {base} in every band from 62 Hz to 8 kHz: no EQ added"))); }
    let target = target_of(a)?;
    let eq = find_plugin("AU:aufx:nbeq:appl")?;
    let key: String = uuid().replace('-', "").chars().take(16).collect();
    o.ed.add_fx(&target.id, &NewFx { key: key.clone(), plugin: eq.id.clone(), name: eq.name.clone(), vendor: eq.vendor.clone(), format: eq.format.clone(), inst: false }, true);
    for (i, (hz, gain)) in moves.iter().enumerate() {
        let shelf = if *hz < 70.0 { 7.0 } else if *hz >= 8000.0 { 8.0 } else { 0.0 };
        for (b, v) in [(1000, 0.0), (2000, shelf / 10.0), (3000, lin(*hz, 10.0, 23520.0)), (4000, lin(*gain, -96.0, 24.0)), (5000, lin(1.0, 0.05, 5.0))] {
            o.ed.set_fx_param(&target.id, &key, &(b + i).to_string(), v, false);
        }
    }
    // The bands not used stay off.
    for i in moves.len()..16 { o.ed.set_fx_param(&target.id, &key, &(1000 + i).to_string(), 1.0, false); }
    let mut lines = vec![format!("EQ match to {base} on {} (AUNBandEQ):", target.name)];
    for (hz, gain) in &moves { lines.push(format!("  {}{} dB {} at {}", sign1(*gain), num(*gain), if *hz < 70.0 { "low shelf" } else if *hz >= 8000.0 { "high shelf" } else { "bell, 1 octave" }, hz_text(*hz))); }
    lines.push(format!("then: togeda compare {} {} (or compare --before) to see it closer; Revert takes it out", s(o.own.to_string_lossy().to_string()).compact(), s(reference).compact()));
    Ok(Out::Text(lines.join("\n")))
}
