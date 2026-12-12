#![allow(clippy::needless_range_loop, clippy::possible_missing_else, clippy::collapsible_else_if, clippy::manual_range_contains, clippy::redundant_closure)]
//! `level`, `analyze`, `ab` and the shared reading of the mix's numbers (crates/cli `analyze`,
//! `lookOf`, `heardDiff`, `analyzeVs`, `level`, `abClips`). The mix is heard by togeda-render through the project's engine
//! snapshot (render.rs, the same one `bounce` writes); `compare`, `match` and `masking` are in ops_compare.rs and ops_freq.rs.
use crate::args::Args;
use crate::hits::{render_json, render_json_text};
use crate::json::*;
use crate::jsonparse::parse_ordered;
use crate::ops_core::{Op, Out};
use crate::ops_midi::home;
use crate::project::Open;
use crate::readbounce::{self, Req};
use crate::render::{playing_plugins, render_tool, song_end};
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use togeda_project::edit::{Editor, Env, TrackFields};

pub const OPS_MEASURE: &[Op] = &[
    Op { name: "compare", usage: "compare <project> <reference.wav…> [--deep] [--taste <profile>] | --before [--runs n] | --since 10m | --with <project> [--from <bar>] [--to <bar>]", write: false,
        help: "the mix next to references (averaged), itself before the last run, or another project: loudness, dynamics, 10 bands, width, tempo, key, streaming, suggested commands; --deep: section by section, the arrangement, the groove and the low end against the first reference, how yours goes as heard (listen), its monotony and its transitions next to theirs; --taste: where it falls outside a taste profile's ranges",
        run: crate::ops_compare::compare_op },
    Op { name: "match", usage: "match <project> <reference.wav> [--track <track|main>] [--from <bar>] [--to <bar>] | match <project> --track <track> --cut <hz> [--db -4] [--width 0.66]", write: true,
        help: "EQ match: an EQ (Apple's AUNBandEQ, on every Mac) on Main or a track, set from the octave-band differences to the reference: half of each gap of 2 dB or more, ±6 dB at most, shelves at the ends; then compare --before tells if it got closer",
        run: crate::ops_compare::match_op },
    Op { name: "ab", usage: "ab <project> <reference.wav> [--from <bar> --to <bar>] [--seconds 10] [--out <file>]", write: false,
        help: "a level-matched A/B: your mix (its loudest stretch, or the bars given) then the reference's loudest stretch, both at -16 LUFS, twice, as one WAV in Bounced Files/ (and A and B apart), to judge by ear without louder-sounds-better",
        run: ab_op },
    Op { name: "level", usage: "level <project> [--target -20] [--tracks Bass,Keys]", write: true,
        help: "gain staging: each track's fader so it plays at the target LUFS in the mix (not tracks with volume automation)",
        run: level_op },
    Op { name: "masking", usage: "masking <project> [--from <bar>] [--to <bar>] [--like <profile>] [--deltas] [--max 3] [--dry]", write: false,
        help: "every track as a stem: its 1/3-octave spectrum alone and worst second, which parts share each band and hide which (dB buried), the top clashes with fixes (a cut, a register move, another patch), the mix against a profile; --deltas: the mix without each track (level, low share, hits a second by band)",
        run: crate::ops_freq::masking_op },
    Op { name: "analyze", usage: "analyze <project> [--from <bar>] [--to <bar>] [--at <track>/<plug-in> | --vs [last|<runs>|<10m>|<backup.togeda>]] [--dry]", write: false,
        help: "the mix in numbers: loudness (and per section), peaks, clipping, low/mid/high balance, silence, mono, each track's share; --at: what one plug-in does here (its chain before and with it, in words); --vs: what changed audibly since the last run (or n runs, an age, a backup), with the edits",
        run: analyze_op },
];

fn songr(o: &Open) -> std::rc::Rc<togeda_project::types::Song> { o.ed.song() }

// ---------- reading a Look ----------

/// A value at a path (None when a key is missing).
pub fn at<'a>(j: &'a J, path: &[&str]) -> Option<&'a J> {
    let mut c = j;
    for k in path { c = c.get(k)?; }
    Some(c)
}
/// A number at a path: None for null, missing or not a number.
pub fn nf(j: &J, path: &[&str]) -> Option<f64> { match at(j, path) { Some(J::Num(x)) => Some(*x), _ => None } }
pub fn sf(j: &J, path: &[&str]) -> String { match at(j, path) { Some(J::Str(t)) => t.clone(), _ => String::new() } }
/// A name as a template string prints it (`${undefined}` for a missing one).
fn txt_name(j: &J) -> String { match at(j, &["name"]) { Some(J::Str(t)) => t.clone(), _ => "undefined".into() } }
pub fn list<'a>(j: &'a J, path: &[&str]) -> &'a [J] { match at(j, path) { Some(J::Arr(a)) => a, _ => &[] } }
/// An object whose undefined values are left out (`JSON.stringify` drops them).
fn ob(v: Vec<(&str, Option<J>)>) -> J { J::Obj(v.into_iter().filter_map(|(k, x)| x.map(|x| (k.to_string(), x))).collect()) }
fn txt(x: f64) -> String { num(x) }

/// togeda.ts `analyze`: the mix in numbers, `lookOf` of togeda-render's `--analyze`.
pub fn analyze(o: &Open, from: Option<&str>, to: Option<&str>) -> Result<J> {
    render_tool()?; // here first: no tool, no files written
    let sg = songr(o);
    let map = sg.tempo.as_ref().expect("tempo map");
    let end = song_end(&sg);
    let f_of = |t: f64| js_round(map.frame_at(t));
    let from_f = match from.filter(|x| !x.is_empty()) { Some(x) => f_of(tick(&sg, x)?), None => 0.0 };
    let to_f = match to.filter(|x| !x.is_empty()) { Some(x) => f_of(tick(&sg, x)?), None => end };
    if to_f <= from_f { bail!("nothing to analyze: the range is empty"); }
    let mut marks: Vec<(String, f64)> = sg.markers.iter().map(|k| (k.name.clone(), f_of(k.tick))).collect();
    marks.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal));
    let sections: Vec<(String, f64, f64)> = marks.iter().enumerate().map(|(i, k)| (k.0.clone(), k.1, if i + 1 < marks.len() { marks[i + 1].1 } else { end })).filter(|x| x.2 > x.1).collect();
    let sec_args = |l: &[(String, f64, f64)]| -> Vec<String> { l.iter().flat_map(|x| ["--section".to_string(), format!("{}:{}:{}", num(js_round(x.1)), num(js_round(x.2)), x.0.replace(':', " "))]).collect() };
    let tmp = readbounce::prep_render("analyze", o)?;
    let run = (|| -> Result<J> {
        let mut args: Vec<String> = vec![tmp.join("song.esn1").to_string_lossy().into(), tmp.join("sources.tsv").to_string_lossy().into(), num(js_round(to_f - from_f)), "-".into(), "--from".into(), num(js_round(from_f)), "--analyze".into()];
        args.extend(sec_args(&sections));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let (_, text) = render_json_text(&refs)?;
        parse_ordered(&text).ok_or_else(|| anyhow!("Unexpected end of JSON input"))
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    let dry = run?;
    let mut a = dry.clone();
    let mut printed = false;
    let playing = !playing_plugins(&sg, None).is_empty();
    if playing && !crate::render::dry() {
        let out = togeda_project::cache::project(&o.dir).join("analyze.wav");
        let r = readbounce::bounce("analyze", o, &print_req(out.clone(), from, to))?;
        let file = sf(&r, &["file"]);
        // The print starts at `from`: its sections counted from there, then put back on the project's time.
        let shifted: Vec<(String, f64, f64)> = sections.iter().map(|x| (x.0.clone(), x.1 - from_f, x.2 - from_f)).collect();
        let mut args: Vec<String> = vec!["analyze-wav".into(), file];
        args.extend(sec_args(&shifted));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let got = render_json_text(&refs);
        // Scratch: the print was only for these numbers.
        let _ = std::fs::remove_file(&out);
        let (_, text) = got?;
        let mut w = parse_ordered(&text).ok_or_else(|| anyhow!("Unexpected end of JSON input"))?;
        if let J::Obj(m) = &mut w {
            for (k, v) in m.iter_mut() {
                if k == "sections" { if let J::Arr(l) = v { for x in l.iter_mut() { if let J::Obj(f) = x { for (kk, vv) in f.iter_mut() { if kk == "start" || kk == "end" { if let J::Num(nn) = vv { *nn += from_f; } } } } } } }
                if k == "silent" { if let J::Arr(l) = v { for x in l.iter_mut() { if let J::Arr(p) = x { for y in p.iter_mut() { if let J::Num(n) = y { *n += from_f; } } } } } }
            }
            let tracks = dry.get("tracks").cloned().unwrap_or(J::Null);
            match m.iter_mut().find(|(k, _)| k == "tracks") { Some(e) => e.1 = tracks, None => m.push(("tracks".into(), tracks)) }
        }
        a = w;
        printed = true;
    }
    let names: Vec<String> = sg.tracks.iter().chain(sg.returns.iter()).map(|t| t.name.clone()).collect();
    let bar_at = |f: f64| bar(&sg, map.tick_at(f));
    let mut tracks: Vec<(Option<String>, J, J, f64)> = list(&dry, &["tracks"]).iter().map(|t| {
        let idx = nf(t, &["track"]).unwrap_or(-1.0);
        (if idx >= 0.0 { names.get(idx as usize).cloned() } else { None }, at(t, &["lufs"]).cloned().unwrap_or(J::Null), at(t, &["peak"]).cloned().unwrap_or(J::Null), nf(t, &["energyPercent"]).unwrap_or(f64::NAN))
    }).collect();
    tracks.sort_by(|x, y| (y.3).partial_cmp(&x.3).unwrap_or(std::cmp::Ordering::Equal));
    let plugins = if printed { "printed (the mix's numbers); track shares without them" } else if playing { "left out" } else { "none" };
    Ok(look_of(&a, &format!("{}-{}", bar_at(from_f), bar_at(to_f)), nf_default(sg.tempo.as_ref().map(|m| m.bpm0)), plugins,
        list(&a, &["silent"]).iter().map(|p| match p { J::Arr(p) => format!("{}-{}", bar_at(num_of_j(p.first())), bar_at(num_of_j(p.get(1)))), _ => String::new() }).collect(),
        list(&a, &["sections"]).iter().map(|x| ob(vec![("name", at(x, &["name"]).cloned()), ("range", Some(s(format!("{}-{}", bar_at(nf(x, &["start"]).unwrap_or(f64::NAN)), bar_at(nf(x, &["end"]).unwrap_or(f64::NAN)))))), ("lufs", at(x, &["lufs"]).cloned()), ("peak", at(x, &["peak"]).cloned())])).collect(),
        tracks.into_iter().map(|t| ob(vec![("name", t.0.map(J::Str)), ("lufs", Some(t.1)), ("peak", Some(t.2)), ("sharePercent", Some(J::Num(t.3)))])).collect()))
}
/// The print `analyze` measures: exactly the asked range, no tail. With Tail Until Silent the print ran on up to 10 s
/// past `--to` while the song kept playing, so every bar of a song measured much the same stretch.
fn print_req(out: std::path::PathBuf, from: Option<&str>, to: Option<&str>) -> Req {
    Req { out, tail: 0.0, tail_given: true, from: from.map(String::from), to: to.map(String::from), ..Default::default() }
}
fn nf_default(x: Option<f64>) -> f64 { x.unwrap_or(0.0) }
fn num_of_j(x: Option<&J>) -> f64 { match x { Some(J::Num(n)) => *n, _ => f64::NAN } }

/// togeda.ts `lookOf`.
pub fn look_of(a: &J, range: &str, bpm: f64, plugins: &str, silent: Vec<String>, sections: Vec<J>, tracks: Vec<J>) -> J {
    let tp = nf(a, &["truePeak"]);
    let lu = nf(a, &["lufs"]);
    let mut dynamics: Vec<(String, J)> = vec![("plrDb".into(), match (tp, lu) { (Some(t), Some(l)) => J::Num(r1(t - l)), _ => J::Null })];
    if let Some(J::Obj(d)) = at(a, &["dynamics"]) { for (k, v) in d { match dynamics.iter_mut().find(|e| e.0 == *k) { Some(e) => e.1 = v.clone(), None => dynamics.push((k.clone(), v.clone())) } } }
    let tempo_ok = nf(a, &["tempo", "confidence"]).is_some_and(|c| c > 2.0);
    let key_ok = nf(a, &["key", "confidence"]).is_some_and(|c| c > 0.5);
    ob(vec![
        ("range", Some(s(range))), ("seconds", at(a, &["seconds"]).cloned()), ("lufs", at(a, &["lufs"]).cloned()), ("loudnessRange", at(a, &["range"]).cloned()),
        ("truePeak", at(a, &["truePeak"]).cloned()), ("samplePeak", at(a, &["samplePeak"]).cloned()), ("clippedSamples", at(a, &["clippedSamples"]).cloned()),
        ("bands", at(a, &["bands"]).cloned()), ("dynamics", Some(J::Obj(dynamics))),
        ("tempo", Some(if tempo_ok { at(a, &["tempo", "bpm"]).cloned().unwrap_or(J::Null) } else { J::Null })),
        ("key", Some(if key_ok { at(a, &["key", "name"]).cloned().unwrap_or(J::Null) } else { J::Null })),
        ("project", Some(obj(vec![("bpm", n(bpm))]))), ("balance", at(a, &["balance"]).cloned()), ("mono", at(a, &["mono"]).cloned()),
        ("plugins", Some(s(plugins))), ("silent", Some(arr(silent.into_iter().map(J::Str).collect()))), ("sections", Some(arr(sections))), ("tracks", Some(arr(tracks))),
    ])
}

/// A reference file in the same numbers as analyze (togeda-render analyze-wav).
pub fn look_at_file(file: &str) -> Result<J> {
    let (_, text) = render_json_text(&["analyze-wav", file])?;
    let a = parse_ordered(&text).ok_or_else(|| anyhow!("Unexpected end of JSON input"))?;
    Ok(look_of(&a, "", 0.0, "", vec![], vec![], vec![]))
}

// ---------- what changed between two analyses ----------

fn dd(a: Option<f64>, b: Option<f64>) -> Option<f64> { match (a, b) { (Some(x), Some(y)) => Some(r1(y - x)), _ => None } }
fn sign(v: f64) -> String { if v > 0.0 { format!("+{}", txt(v)) } else { txt(v) } }
fn opt_txt(x: Option<f64>) -> String { x.map_or("null".into(), txt) }

/// togeda.ts `heardDiff`.
pub fn heard_diff(a: &J, b: &J) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let n = |j: &J, p: &[&str]| nf(j, p);
    if let Some(lu) = dd(n(a, &["lufs"]), n(b, &["lufs"])) { if lu.abs() >= 0.3 { out.push(format!("loudness {} LU ({} → {} LUFS)", sign(lu), opt_txt(n(a, &["lufs"])), opt_txt(n(b, &["lufs"])))); } }
    if let Some(tp) = dd(n(a, &["truePeak"]), n(b, &["truePeak"])) { if tp.abs() >= 0.3 { out.push(format!("true peak {} dB ({} → {} dBTP)", sign(tp), opt_txt(n(a, &["truePeak"])), opt_txt(n(b, &["truePeak"])))); } }
    if let Some(l) = dd(n(a, &["loudnessRange"]), n(b, &["loudnessRange"])) { if l.abs() >= 0.5 { out.push(format!("loudness range {} LU", sign(l))); } }
    if let Some(c) = dd(n(a, &["dynamics", "crestDb"]), n(b, &["dynamics", "crestDb"])) { if c.abs() >= 0.5 { out.push(format!("crest {} dB ({})", sign(c), if c < 0.0 { "more compressed, less peaky" } else { "more open, peakier" })); } }
    if let Some(p) = dd(n(a, &["dynamics", "punchDb"]), n(b, &["dynamics", "punchDb"])) { if p.abs() >= 0.5 { out.push(format!("punch {} dB", sign(p))); } }
    for k in ["lowPercent", "midPercent", "highPercent"] {
        if let Some(v) = dd(n(a, &["balance", k]), n(b, &["balance", k])) { if v.abs() >= 2.0 { out.push(format!("{} share {} points ({} → {} %)", k.replace("Percent", ""), sign(v), opt_txt(n(a, &["balance", k])), opt_txt(n(b, &["balance", k])))); } }
    }
    // Tone: each band in dB against the whole, so a louder mix doesn't read as "more of everything".
    let ab = list(a, &["bands"]);
    let mut tone: Vec<(f64, f64)> = list(b, &["bands"]).iter().enumerate().filter_map(|(i, x)| {
        let v = dd(ab.get(i).and_then(|y| nf(y, &["db"])), nf(x, &["db"]))?;
        (v.is_finite() && v.abs() >= 1.5).then_some((nf(x, &["hz"]).unwrap_or(f64::NAN), v))
    }).collect();
    tone.sort_by(|x, y| y.1.abs().partial_cmp(&x.1.abs()).unwrap_or(std::cmp::Ordering::Equal));
    for (hz, v) in tone.into_iter().take(6) {
        out.push(format!("{} around {}: {} dB against the rest", if v > 0.0 { "more" } else { "less" }, if hz >= 1000.0 { format!("{} kHz", txt(r1(hz / 1000.0))) } else { format!("{} Hz", txt(js_round(hz))) }, sign(v)));
    }
    let (ca, cb) = (n(a, &["mono", "correlation"]), n(b, &["mono", "correlation"]));
    if let (Some(x), Some(y)) = (ca, cb) {
        let corr = js_round((y - x) * 100.0) / 100.0;
        if corr.abs() >= 0.05 { out.push(format!("{}: L/R correlation {} → {}", if corr < 0.0 { "wider" } else { "narrower" }, txt(x), txt(y))); }
    }
    if let Some(d) = dd(n(a, &["mono", "dropLu"]), n(b, &["mono", "dropLu"])) { if d.abs() >= 0.5 { out.push(format!("in mono it loses {} LU (was {})", opt_txt(n(b, &["mono", "dropLu"])), opt_txt(n(a, &["mono", "dropLu"])))); } }
    for x in list(b, &["sections"]) {
        let w = list(a, &["sections"]).iter().find(|y| sf(y, &["name"]) == sf(x, &["name"]));
        if let Some(v) = dd(w.and_then(|w| nf(w, &["lufs"])), nf(x, &["lufs"])) { if v.abs() >= 0.5 { out.push(format!("section {} {} LU", sf(x, &["name"]), sign(v))); } }
    }
    for x in list(b, &["tracks"]) {
        let name = sf(x, &["name"]);
        let Some(w) = list(a, &["tracks"]).iter().find(|y| sf(y, &["name"]) == name) else { out.push(format!("track {} is new ({} % of the mix)", txt_name(x), opt_txt(nf(x, &["sharePercent"])))); continue };
        let v = dd(nf(w, &["lufs"]), nf(x, &["lufs"]));
        let sh = r1(nf(x, &["sharePercent"]).unwrap_or(f64::NAN) - nf(w, &["sharePercent"]).unwrap_or(f64::NAN));
        if v.is_some_and(|v| v.abs() >= 0.5) || sh.abs() >= 2.0 {
            out.push(format!("track {}{}, {} points of the mix ({} → {} %)", txt_name(x), v.map_or(String::new(), |v| format!(" {} LU", sign(v))), sign(sh), opt_txt(nf(w, &["sharePercent"])), opt_txt(nf(x, &["sharePercent"]))));
        }
    }
    for w in list(a, &["tracks"]) {
        let name = sf(w, &["name"]);
        if !list(b, &["tracks"]).iter().any(|x| sf(x, &["name"]) == name) { out.push(format!("track {} is gone (was {} %)", txt_name(w), opt_txt(nf(w, &["sharePercent"])))); }
    }
    out
}

// ---------- analyze ----------

/// The project as it was (hist::before), opened for a read of its numbers beside `o`.
pub fn was_open(o: &Open, doc: loro::LoroDoc) -> Open {
    Open {
        file: o.file.clone(), dir: o.dir.clone(), own: o.own.clone(), ed: Editor::new(doc, None, "agent", Env::real()), project: o.project.clone(), name: o.name.clone(),
        plugins: o.plugins.clone(), versions: vec![], read: None, agent: o.agent.clone(), what: o.what.clone(), read_only: true, comments_changed: false, parts_changed: false, from_copy: false,
    }
}
/// togeda.ts `before(o, …)`: `last`, a number of runs, or an age or time.
pub fn before_open(o: &Open, spec: &str) -> Result<Option<Open>> {
    let runs = spec == "last" || !spec.is_empty() && spec.bytes().all(|c| c.is_ascii_digit());
    if runs || is_age_or_time(spec) {
        let doc = if spec == "last" { crate::hist::before(&o.ed.doc, None, Some(1.0))? } else if runs { crate::hist::before(&o.ed.doc, None, spec.parse::<f64>().ok())? } else { crate::hist::before(&o.ed.doc, Some(spec), None)? };
        return Ok(Some(was_open(o, doc)));
    }
    let p = home(spec);
    if p.exists() { return Ok(Some(crate::project::open(&p.to_string_lossy())?)); }
    Ok(None)
}

fn analyze_op(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    if a.has("dry") { crate::render::DRY.store(true, std::sync::atomic::Ordering::Relaxed); }
    if a.has("at") && a.has("vs") { bail!("analyze: --at or --vs, not both"); }
    if a.has("at") && a.has("dry") { bail!("analyze: --at prints that plug-in, so not with --dry"); }
    if let Some(Some(spec)) = a.flags.get("at") {
        if spec.rfind('/').is_none_or(|i| i == 0) { bail!("--at {spec}: <track>/<plug-in>, like Vocals/2 or \"Vocals/Pro-Q 3\""); }
        render_tool()?;
        if crate::host::host_bin().is_none() { bail!("{}", crate::host::NO_HOST); }
        let (from, to) = (a.str("from").filter(|x| !x.is_empty()), a.str("to").filter(|x| !x.is_empty()));
        return Ok(Out::Json(analyze_at(o, spec, from.as_deref(), to.as_deref())?));
    }
    let (from, to) = (a.str("from").filter(|x| !x.is_empty()), a.str("to").filter(|x| !x.is_empty()));
    if a.has("vs") {
        let v = match a.flags.get("vs") { Some(Some(v)) => v.clone(), _ => "last".into() };
        let Some(was) = before_open(o, &v)? else { bail!("--vs {v}: last, a number of runs (2), an age (10m, 2h), a time (2026-11-29T09:00) or a backup .togeda") };
        let then = analyze(&was, from.as_deref(), to.as_deref())?;
        let now = analyze(o, from.as_deref(), to.as_deref())?;
        let (sw, sn) = (songr(&was), songr(o));
        let edits: Vec<String> = changes(&looking(&was, &sw), &looking(o, &sn)).iter().map(change_line).collect();
        let heard = heard_diff(&then, &now);
        let edits = if edits.len() > 12 { let mut e: Vec<String> = edits[..12].to_vec(); e.push(format!("… and {} more (togeda diff)", edits.len() - 12)); e } else { edits };
        return Ok(Out::Json(obj(vec![
            ("vs", s(v)), ("range", at(&now, &["range"]).cloned().unwrap_or(J::Null)),
            ("heard", arr(if heard.is_empty() { vec![s("no audible change past the thresholds (0.3 LU, 0.5 dB crest, 2 points of balance, 1.5 dB of tone)")] } else { heard.into_iter().map(J::Str).collect() })),
            ("edits", arr(edits.into_iter().map(J::Str).collect())),
            ("then", obj(vec![("lufs", at(&then, &["lufs"]).cloned().unwrap_or(J::Null)), ("truePeak", at(&then, &["truePeak"]).cloned().unwrap_or(J::Null))])),
            ("now", obj(vec![("lufs", at(&now, &["lufs"]).cloned().unwrap_or(J::Null)), ("truePeak", at(&now, &["truePeak"]).cloned().unwrap_or(J::Null))])),
        ])));
    }
    Ok(Out::Json(analyze(o, from.as_deref(), to.as_deref())?))
}
/// togeda.ts `analyzeAt` (analyze --at <track>/<plug-in>): what one plug-in does to this song. The track's input as it
/// plays here (with the prints that feed a bus or Main), through the chain up to the plug-in and up to and with it, both
/// read as analyze reads the mix, and the difference said in words.
fn analyze_at(o: &Open, spec: &str, from_s: Option<&str>, to_s: Option<&str>) -> Result<J> {
    use crate::print::{print_one, print_plugins, run_render, slots_of, fx_off, Job, PREROLL};
    let cut = spec.rfind('/').unwrap_or(0);
    let bin = render_tool()?;
    let sg = songr(o);
    let map = sg.tempo.as_ref().expect("tempo map");
    let name = &spec[..cut];
    let main = sg.main.as_ref();
    let t = match main { Some(m) if name.eq_ignore_ascii_case("main") => m, _ => find_track(&sg, name)? };
    let sl = crate::ops_fx::slot(t, &spec[cut + 1..])?;
    let k = t.fx.iter().position(|x| std::ptr::eq(x, sl)).unwrap_or(0);
    let all: Vec<&togeda_project::types::Track> = sg.tracks.iter().chain(sg.returns.iter()).collect();
    let idx: i64 = if main.is_some_and(|m| m.id == t.id) { -1 } else { all.iter().position(|x| x.id == t.id).map_or(-1, |i| i as i64) };
    let end = song_end(&sg);
    let f_of = |t: f64| js_round(map.frame_at(t));
    let from = match from_s { Some(x) => f_of(tick(&sg, x)?), None => 0.0 };
    let to = match to_s { Some(x) => f_of(tick(&sg, x)?), None => end };
    if to <= from { bail!("nothing to analyze: the range is empty"); }
    let at_f = (from - PREROLL).max(0.0);
    let frames = js_round(to - at_f);
    let skip = js_round(from - at_f) as usize;
    let tmp = readbounce::prep_render("analyze", o)?;
    let mut pr: Option<crate::print::Printed> = None;
    let mut host: Option<crate::host::Host> = None;
    let r = (|| -> Result<J> {
        let order = run_render(&bin, &[tmp.join("song.esn1").to_string_lossy().into(), tmp.join("sources.tsv").to_string_lossy().into(), "0".into(), "-".into(), "--order".into()])?;
        let order = parse_ordered(order.trim()).ok_or_else(|| anyhow!("Unexpected end of JSON input"))?;
        // A bus or Main hears the prints of what plays into it (print cache); a track on the first level hears only its clips.
        let level = if idx < 0 { 0.0 } else { list(&order, &["levels"]).get(idx as usize).and_then(|x| if let J::Num(n) = x { Some(*n) } else { None }).unwrap_or(0.0) };
        if idx < 0 || level > 0.0 { pr = Some(print_plugins(o, &sg, from, to, false, None, false)?); }
        let dir = pr.as_ref().map_or_else(|| tmp.join("prints"), |p| p.dir.clone());
        let base = pr.as_ref().map_or_else(|| tmp.clone(), |p| p.scratch.clone());
        std::fs::create_dir_all(&dir)?;
        let input = dir.join(if idx < 0 { "tap-main.f32".to_string() } else { format!("in{idx}.f32") });
        let mut args: Vec<String> = vec![base.join("song.esn1").to_string_lossy().into(), base.join("sources.tsv").to_string_lossy().into(), num(frames), "-".into(), "--from".into(), num(at_f), "--prints".into(), dir.to_string_lossy().into(), "--prints-at".into(), num(at_f)];
        if idx < 0 { args.extend(["--print-input".into(), "-1".into(), input.to_string_lossy().into()]); } else { args.extend(["--print-inputs".into(), idx.to_string(), dir.to_string_lossy().into()]); }
        run_render(&bin, &args)?;
        let at_tick = map.tick_at(at_f);
        let (bpm, sig) = (map.bpm_at(at_tick), map.sig_at(at_tick));
        let turn = t.fx.iter().any(|x| crate::host::takes_turns(&x.plugin, &x.name, &x.vendor));
        // (`force`: the plug-in looked at plays even when it's off; the ones before it play as the project has them)
        let mut through = |upto: usize, force: bool, out: &std::path::Path| -> Result<()> {
            if host.is_none() { host = Some(crate::host::Host::open(turn)?); }
            let slots = slots_of(o, &sg, t, Some((upto, force)))?;
            // print_one deletes its input and events when done: each pass gets its own copies.
            let ev = dir.join(format!("ev{idx}.bin"));
            let (in_copy, ev_copy) = (dir.join(format!("tap-in-{upto}.f32")), dir.join(format!("tap-ev-{upto}.bin")));
            std::fs::copy(&input, &in_copy)?;
            let has_ev = idx >= 0 && ev.exists();
            if has_ev { std::fs::copy(&ev, &ev_copy)?; }
            let job = Job { id: format!("render:tap:{}", &uuid()[..8]), name: t.name.clone(), track_name: format!("{} (analyze)", t.name), project: o.project.clone(), project_name: o.name.clone(),
                slots, input: in_copy, output: out.to_path_buf(), events: has_ev.then_some(ev_copy), frames: frames as usize, at: at_f, bpm, sig: (sig.0 as i32, sig.1 as i32) };
            print_one(&mut host.as_mut().unwrap().ws, &job)
        };
        let look = |f32p: &std::path::Path, wav: &std::path::Path| -> Result<J> {
            let buf = std::fs::read(f32p).map_err(|e| anyhow!("ENOENT: {}: {e}", f32p.display()))?;
            let x: Vec<f32> = buf.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let n = frames as usize;
            if x.len() < n * 2 { bail!("Invalid typed array length: {}", n * 2); }
            // (float: a plug-in that goes past full scale is measured as it plays, not clipped)
            wav_f32(wav, &x[skip.min(n)..n], &x[n + skip.min(n)..n * 2])?;
            look_at_file(&wav.to_string_lossy())
        };
        // Before: the chain up to the plug-in (the input itself for the first one); after: with it.
        let pre = if k > 0 { let p = dir.join("tap-before.f32"); through(k - 1, false, &p)?; p } else { input.clone() };
        let post = dir.join("tap-after.f32");
        through(k, true, &post)?;
        let a1 = look(&pre, &dir.join("tap-before.wav"))?;
        let a2 = look(&post, &dir.join("tap-after.wav"))?;
        let bar_at = |f: f64| bar(&sg, map.tick_at(f));
        let brief = |l: &J| ob(vec![("lufs", at(l, &["lufs"]).cloned()), ("truePeak", at(l, &["truePeak"]).cloned()), ("loudnessRange", at(l, &["loudnessRange"]).cloned()),
            ("crestDb", at(l, &["dynamics", "crestDb"]).cloned()), ("punchDb", at(l, &["dynamics", "punchDb"]).cloned()), ("balance", at(l, &["balance"]).cloned()), ("correlation", at(l, &["mono", "correlation"]).cloned())]);
        let heard = heard_diff(&a1, &a2);
        Ok(obj(vec![
            ("at", s(format!("{} / {} {}{}", t.name, k + 1, sl.name, if fx_off(t, sl) { " (off in the project: heard as if on)" } else { "" }))),
            ("range", s(format!("{}-{}", bar_at(from), bar_at(to)))),
            ("heard", arr(if heard.is_empty() { vec![s("no audible change past the thresholds (0.3 LU, 0.5 dB crest, 2 points of balance, 1.5 dB of tone)")] } else { heard.into_iter().map(J::Str).collect() })),
            ("before", brief(&a1)), ("after", brief(&a2)), ("later", arr(t.fx[k + 1..].iter().map(|x| s(x.name.clone())).collect())),
        ]))
    })();
    if let Some(h) = host.take() { h.close(); }
    let _ = std::fs::remove_dir_all(&tmp);
    if let Some(p) = &pr { let _ = std::fs::remove_dir_all(&p.scratch); }
    r
}
/// `/^\d+(?:\.\d+)?\s*(s|m|h)$/` or `/^\d{4}-\d\d-\d\d/`.
pub fn is_age_or_time(v: &str) -> bool {
    let b = v.as_bytes();
    if b.len() >= 10 && b[..4].iter().all(u8::is_ascii_digit) && b[4] == b'-' && b[5..7].iter().all(u8::is_ascii_digit) && b[7] == b'-' && b[8..10].iter().all(u8::is_ascii_digit) { return true; }
    let t = v.trim_end_matches(['s', 'm', 'h']);
    if t.len() + 1 != v.len() { return false; }
    let num = t.trim_end();
    let mut parts = num.splitn(2, '.');
    let (i, f) = (parts.next().unwrap_or(""), parts.next());
    !i.is_empty() && i.bytes().all(|c| c.is_ascii_digit()) && f.is_none_or(|f| !f.is_empty() && f.bytes().all(|c| c.is_ascii_digit()))
}

// ---------- level ----------

fn level_op(o: &mut Open, a: &Args) -> Result<Out> {
    let target = match a.flags.get("target") { None => -20.0, Some(None) => 1.0, Some(Some(v)) => num_of(v, "target")? };
    let only: Option<Vec<String>> = a.flags.get("tracks").map(|v| v.clone().unwrap_or_else(|| "true".into()).split(',').map(String::from).collect());
    let an = analyze(o, None, None)?;
    let sg = songr(o);
    let mut out: Vec<String> = vec![];
    // Faders set in this run (Node reads the live model, so a second track of the same name sees the first one's new fader).
    let mut set: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    for t in list(&an, &["tracks"]) {
        let name = sf(t, &["name"]);
        let Some(tr) = sg.tracks.iter().chain(sg.returns.iter()).find(|x| x.name == name) else { continue };
        if only.as_ref().is_some_and(|ns| !ns.iter().any(|n| n.to_lowercase() == tr.name.to_lowercase())) { continue; }
        let Some(lufs) = nf(t, &["lufs"]) else { out.push(format!("{}: silent, left", tr.name)); continue };
        if sg.auto_lanes.iter().any(|l| l.node == tr.id && l.target == "vol" && !l.pts.is_empty()) { out.push(format!("{}: has volume automation, left", tr.name)); continue; }
        let vol = set.get(&tr.id).copied().unwrap_or(tr.volume_db);
        let next = (-60f64).max(6f64.min(r1(vol + (target - lufs))));
        if (next - vol).abs() < 0.1 { out.push(format!("{}: {} dB (already there)", tr.name, txt(vol))); continue; }
        o.ed.set_track(&tr.id, TrackFields { volume_db: Some(next), ..Default::default() });
        set.insert(tr.id.clone(), next);
        out.push(format!("{}: {} → {} dB (was {} LUFS)", tr.name, txt(vol), txt(next), txt(lufs)));
    }
    Ok(Out::Text(out.join("\n")))
}

// ---------- ab ----------

/// A WAV (24-bit stereo, 48 kHz) from planar samples.
pub fn wav24(path: &std::path::Path, l: &[f32], r: &[f32]) -> Result<()> {
    let n = l.len();
    let mut b: Vec<u8> = Vec::with_capacity(44 + n * 6);
    b.extend(b"RIFF"); b.extend(((36 + n * 6) as u32).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(2u16.to_le_bytes());
    b.extend(48000u32.to_le_bytes()); b.extend((48000u32 * 6).to_le_bytes()); b.extend(6u16.to_le_bytes()); b.extend(24u16.to_le_bytes()); b.extend(b"data"); b.extend(((n * 6) as u32).to_le_bytes());
    for i in 0..n {
        for x in [l[i], r[i]] {
            let v = js_round((x as f64).clamp(-1.0, 1.0) * 8388607.0) as i32;
            b.extend(&v.to_le_bytes()[..3]);
        }
    }
    std::fs::write(path, b).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow::anyhow!("ENOENT: no such file or directory, open '{}'", path.display()) } else { anyhow::anyhow!("{e}") })?;
    Ok(())
}

/// A WAV (32-bit float stereo, 48 kHz) from planar samples: nothing past full scale is clipped.
pub fn wav_f32(path: &std::path::Path, l: &[f32], r: &[f32]) -> Result<()> {
    std::fs::write(path, float_wav(&[l.to_vec(), r.to_vec()], &[])).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow::anyhow!("ENOENT: no such file or directory, open '{}'", path.display()) } else { anyhow::anyhow!("{e}") })?;
    Ok(())
}

type Stereo = (Vec<f32>, Vec<f32>);
fn read_stereo(f: &std::path::Path) -> Result<Stereo> {
    let ch = crate::hits::decode_f32(f)?;
    let l = ch.first().cloned().unwrap_or_default();
    let r = ch.get(1).cloned().unwrap_or_else(|| l.clone());
    Ok((l, r))
}
/// The window of `len` frames with the most energy (in 0.1 s steps).
fn loudest(x: &Stereo, len: usize) -> Stereo {
    let step = 4800usize;
    let mut e: Vec<f64> = vec![];
    let mut i = 0;
    while i + step <= x.0.len() { let mut s2 = 0.0; for k in i..i + step { s2 += x.0[k] as f64 * x.0[k] as f64 + x.1[k] as f64 * x.1[k] as f64; } e.push(s2); i += step; }
    let w = 1usize.max(len / step);
    let (mut best, mut best_e) = (0usize, -1.0f64);
    let mut run2: f64 = e.iter().take(w).sum();
    let mut i = 0;
    // (only starts where the whole stretch fits: a loud last block can't cut it short)
    while i + w <= e.len() && (i == 0 || i * step + len <= x.0.len()) { if i > 0 { run2 += e[i + w - 1] - e[i - 1]; } if run2 > best_e { best_e = run2; best = i; } i += 1; }
    let at = best * step;
    let end = (at + len).min(x.0.len());
    (x.0[at.min(x.0.len())..end].to_vec(), x.1[at.min(x.1.len())..end.min(x.1.len())].to_vec())
}

fn ab_op(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    let r = a.pos.first().filter(|x| !x.is_empty()).map(|x| home(x));
    let Some(refp) = r.filter(|r| r.exists()) else { bail!("ab <project> <reference.wav>") };
    let dir = std::env::temp_dir().join(format!("togeda-ab-{}", &uuid().replace('-', "")[..6]));
    std::fs::create_dir_all(&dir)?;
    let res = (|| -> Result<Out> {
        let mix = dir.join("mix.wav");
        let truthy = |k: &str| a.flags.get(k).is_some_and(|v| v.as_deref() != Some(""));
        let ranged = truthy("from") || truthy("to");
        readbounce::bounce("ab", o, &Req { out: mix.clone(), tail: 0.0, tail_given: ranged, from: a.str("from").filter(|x| !x.is_empty()), to: a.str("to").filter(|x| !x.is_empty()), ..Default::default() })?;
        let a0 = read_stereo(&mix)?;
        let b0 = read_stereo(&refp)?;
        let secs = if truthy("seconds") { crate::ops_midi::fnum(a, "seconds", "seconds")?.unwrap_or(10.0) } else { 10.0 };
        let n = if ranged { a0.0.len() } else { a0.0.len().min(js_round(secs * 48000.0).max(0.0) as usize) };
        let aa: Stereo = if ranged { (a0.0[..n].to_vec(), a0.1[..n].to_vec()) } else { loudest(&a0, n) };
        let bb = loudest(&b0, n.min(b0.0.len()));
        // Each to -16 LUFS (its integrated loudness from togeda-render).
        let lufs_of = |x: &Stereo, name: &str| -> Result<f64> {
            let f = dir.join(name);
            wav24(&f, &x.0, &x.1)?;
            let v = render_json(&["analyze-wav", &f.to_string_lossy()])?;
            Ok(v["lufs"].as_f64().unwrap_or(f64::NAN))
        };
        let (la, lb) = (lufs_of(&aa, "a.wav")?, lufs_of(&bb, "b.wav")?);
        // (a stretch too quiet to measure stays as it is: its loudness says null)
        let gain = |l: f64| if l.is_finite() { 10f64.powf((-16.0 - l) / 20.0) } else { 1.0 };
        let (ga, gb) = (gain(la), gain(lb));
        let scale = |x: &Stereo, g: f64| -> Stereo { (x.0.iter().map(|v| (*v as f64 * g) as f32).collect(), x.1.iter().map(|v| (*v as f64 * g) as f32).collect()) };
        let (as_, bs) = (scale(&aa, ga), scale(&bb, gb));
        let gap = 24000usize;
        let seq = [&as_, &bs, &as_, &bs];
        let total: usize = seq.iter().map(|x| x.0.len() + gap).sum();
        let (mut lo, mut ro) = (vec![0f32; total], vec![0f32; total]);
        let mut at = 0;
        for x in seq { lo[at..at + x.0.len()].copy_from_slice(&x.0); ro[at..at + x.1.len()].copy_from_slice(&x.1); at += x.0.len() + gap; }
        let out_dir = o.dir.join("Bounced Files");
        std::fs::create_dir_all(&out_dir)?;
        let stem_of_ref = { let b = basename(&refp); match b.rfind('.') { Some(i) => b[..i].to_string(), None => b } };
        let out = match a.flags.get("out") { Some(v) if v.as_deref() != Some("") => resolve(v.as_deref().unwrap_or("true")), _ => out_dir.join(format!("{} - AB with {}.wav", o.name, stem_of_ref)) };
        wav24(&out, &lo, &ro)?;
        let out_s = out.to_string_lossy().to_string();
        // (A and B beside it: " - A.wav" in place of ".wav", else after the whole name, never the sequence's own path)
        let apart = |suffix: &str| match out_s.strip_suffix(".wav") { Some(h) => format!("{h}{suffix}"), None => format!("{out_s}{suffix}") };
        wav24(std::path::Path::new(&apart(" - A.wav")), &as_.0, &as_.1)?;
        wav24(std::path::Path::new(&apart(" - B.wav")), &bs.0, &bs.1)?;
        let clip = [&as_.0, &as_.1, &bs.0, &bs.1].iter().flat_map(|x| x.iter()).fold(0f64, |m, v| m.max((*v as f64).abs()));
        let mut v = vec![("file", s(out_s)), ("order", s("A (yours), B (reference), A, B")), ("seconds", n_f(r1(aa.0.len() as f64 / 48000.0))),
            ("loudness", obj(vec![("mixWas", n_f(la)), ("referenceWas", n_f(lb)), ("both", if la.is_finite() && lb.is_finite() { J::Num(-16.0) } else { J::Null })]))];
        if clip > 1.0 { v.push(("note", s("a quieter part was raised past full scale and clipped: try --seconds or other bars"))); }
        Ok(Out::Text(obj(v).pretty()))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    res
}
fn n_f(x: f64) -> J { J::Num(x) }

#[cfg(test)]
mod tests {
    #[test]
    fn a_ranged_analyze_prints_only_its_range() {
        let r = super::print_req("a.wav".into(), Some("5"), Some("6"));
        assert!(r.tail_given && r.tail == 0.0, "no Tail Until Silent past --to: the song plays on there");
        assert_eq!((r.from.as_deref(), r.to.as_deref()), (Some("5"), Some("6")));
    }
}
