#![allow(dead_code, clippy::unnecessary_sort_by, clippy::manual_map, clippy::manual_is_multiple_of, clippy::manual_memcpy, clippy::unnecessary_unwrap)]
//! `togeda listen` and `togeda taste` (togeda.ts "The taste ear" and "Taste profiles, decisions, ranking"): a file or
//! a project as heard (togeda-render `music`, `ear`), listening notes, monotony and transitions, named taste profiles
//! in ~/.togeda/taste, decisions and the fit learned from them. The measuring itself is taste.rs and taste_profile.rs.
//! Not ported: the vibe read (vibe.rs), playing links (needs togeda-listen), instruments printed by the plug-in host.
use crate::args::Args;
use crate::json::*;
use crate::ops_midi::{fnum, home};
use crate::taste::*;
use crate::util::{basename, js_round, sha1_hex};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use togeda_project::types::{Song, Track};

pub fn global(cmd: &str, rest: &[String], agent: &str, as_json: bool) -> Option<Result<String>> {
    match cmd {
        "listen" => Some(listen_cmd(rest, as_json)),
        "taste" => Some(crate::ops_taste_cmd::taste(&Args::parse(rest), as_json, agent)),
        _ => None,
    }
}

fn say(w: &str) { eprintln!("{w}"); }
const RATE: f64 = 48000.0;

/// The vibe read isn't ported: a music read with the space part would carry it into what is written.
pub fn need_no_vibe(ear: &Ear) -> Result<()> {
    if ear.has_space() { bail!("the vibe read (space, sound character, story) isn't ported to the Rust CLI yet: use the Node togeda for this on real audio"); }
    Ok(())
}

// ---------- music, cached ----------

const MUSIC_V: u32 = 5;
/// taste.ts musicOf: togeda-render music for a file, cached by path, size and time (~/.togeda/taste/music-5/).
pub fn music_of(file: &Path) -> Result<Music> {
    use std::os::unix::fs::MetadataExt;
    let f = file.to_string_lossy().to_string();
    let md = std::fs::metadata(file).map_err(|e| anyhow!("ENOENT: no such file or directory, stat '{f}': {e}"))?;
    let (size, mtime) = (md.len() as f64, md.mtime() as f64 * 1000.0 + md.mtime_nsec() as f64 / 1e6);
    let dir = taste_dir().join(format!("music-{MUSIC_V}"));
    let key = dir.join(format!("{}.json", &sha1_hex(f.as_bytes())[..20]));
    if let Ok(t) = std::fs::read_to_string(&key) {
        if let Ok(c) = serde_json::from_str::<Value>(&t) {
            if c.get("size").and_then(Value::as_f64) == Some(size) && c.get("mtime").and_then(Value::as_f64) == Some(mtime) {
                if let Some(m) = c.get("music") { return Ok(Music::from_value(m)); }
            }
        }
    }
    let bin = crate::hits::render_bin()?;
    let out = std::process::Command::new(&bin).args(["music", &f]).output().map_err(|e| anyhow!("can't run {}: {e}", bin.display()))?;
    let so = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() && so.is_empty() { bail!("Command failed: {} music {f}\n{}", bin.display(), String::from_utf8_lossy(&out.stderr)); }
    let j = crate::jsonparse::parse_ordered(&so).ok_or_else(|| anyhow!("Unexpected end of JSON input"))?;
    if let Some(J::Str(e)) = j.get("error") { if !e.is_empty() { bail!("{}: {e}", basename(file)); } }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(&key, obj(vec![("file", s(f.clone())), ("size", n(size)), ("mtime", n(mtime)), ("music", j.clone())]).compact())?;
    Ok(Music::from_value(&serde_json::from_str(&so).map_err(|e| anyhow!("{e}"))?))
}

// ---------- harmony ----------

const NUMERALS: [&str; 12] = ["I", "bII", "II", "bIII", "III", "IV", "#IV", "V", "bVI", "VI", "bVII", "VII"];
/// togeda.ts harmonyOf, as far as the taste measures need it: bars per chord (None: under 2 chords or no key).
pub fn bars_per_chord(chords: &[String], key: Option<&str>) -> Option<f64> {
    let bars = chords.iter().filter(|c| *c != "N").count();
    let key = key?;
    if bars < 2 { return None; }
    let tonic = pc_index(key).map(|i| i as i64).unwrap_or(-1);
    let num = |ch: &str| -> String {
        let Some(r) = pc_index(ch) else { return ch.to_string() };
        if tonic < 0 { return ch.to_string(); }
        let nm = NUMERALS[((r as i64 - tonic + 12) % 12) as usize];
        if ch.ends_with('m') { lower_numeral(nm) } else { nm.to_string() }
    };
    let mut runs: Vec<String> = vec![];
    for c in chords { if c == "N" { continue; } let x = num(c); if runs.last() != Some(&x) { runs.push(x); } }
    Some(r1(bars as f64 / (runs.len().max(1)) as f64))
}
/// `n.replace(/[IV]+/, (r) => r.toLowerCase())`.
fn lower_numeral(t: &str) -> String {
    let b: Vec<char> = t.chars().collect();
    let Some(a) = b.iter().position(|c| *c == 'I' || *c == 'V') else { return t.to_string() };
    let z = b[a..].iter().position(|c| *c != 'I' && *c != 'V').map_or(b.len(), |k| a + k);
    b[..a].iter().collect::<String>() + &b[a..z].iter().collect::<String>().to_lowercase() + &b[z..].iter().collect::<String>()
}
/// The commonest chord's root, as a key for numerals.
fn guess_key(chords: &[String]) -> String {
    let mut c: Vec<(String, usize)> = vec![];
    for x in chords { if x == "N" { continue; } match c.iter_mut().find(|e| &e.0 == x) { Some(e) => e.1 += 1, None => c.push((x.clone(), 1)) } }
    let mut sorted = c.clone();
    sorted.sort_by(|a, b| b.1.cmp(&a.1)); // (stable: the first seen wins a tie)
    sorted.first().map_or("C".to_string(), |x| x.0.clone())
}

// ---------- a project as heard ----------

fn drum_name(t: &str) -> bool { let l = t.to_lowercase(); ["drum", "beat", "kit", "perc"].iter().any(|x| l.contains(x)) }
fn fx_off(t: &Track, f: &togeda_project::types::FxSlot) -> bool { t.off || f.bypass || f.rack.as_ref().is_some_and(|r| t.racks.iter().any(|x| &x.id == r && x.bypass)) }
fn song_end_frames(s: &Song) -> f64 { crate::render::song_end(s) }
fn tempo(s: &Song) -> &togeda_project::tempo::TempoMap { s.tempo.as_ref().expect("tempo map") }

/// Bar lines of the project (frames at 48 kHz), from bar 1 to the bar after the last clip ends.
pub fn bar_lines(s: &Song, end: f64) -> Vec<f64> {
    let map = tempo(s);
    let mut out = vec![];
    for b in 0..2000 {
        let f = map.frame_at(map.tick_of_bar(b as f64));
        out.push(js_round(f));
        if f >= end { break; }
    }
    out
}

pub struct ProjectHeard { pub heard: Heard, pub lufs: Option<f64>, pub music: Option<Music> }

fn temp_dir(what: &str) -> Result<PathBuf> {
    let d = std::env::temp_dir().join(format!("{what}{}-{}", std::process::id(), crate::util::now_ms() as u64));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

/// togeda.ts hearProject: the mix bounced dry, the ear on the project's own bars, music for chords and swing.
pub fn hear_project(o: &crate::project::Open, s: &Song, full: bool, given: Option<&Music>, need_vibe: bool) -> Result<ProjectHeard> {
    let end = song_end_frames(s);
    if end <= 0.0 { bail!("nothing to hear: the project has no clips"); }
    let dir = temp_dir("togeda-ear-")?;
    let r = (|| -> Result<ProjectHeard> {
        let mix = dir.join("mix.wav").to_string_lossy().to_string();
        let instruments = s.tracks.iter().any(|t| !t.mute && t.fx.iter().any(|f| !fx_off(t, f) && f.inst));
        let b = crate::render::bounce_song(o, s, &crate::render::BounceOpts { out: Some(mix.clone()), tail: 0.0, tail_given: true, dry: !instruments, ..Default::default() })?;
        let lufs = match b.get("lufs") { Some(J::Num(x)) => Some(*x), _ => None };
        let lines = bar_lines(s, end);
        let line_text = lines.iter().map(|x| num(*x)).collect::<Vec<_>>().join(",");
        let ear = Ear::from_value(&crate::hits::render_json(&["ear", &mix, "--bars", &line_text])?);
        if need_vibe { need_no_vibe(&ear)?; }
        let mu: Music = match given {
            Some(g) => g.clone(),
            None if full => Music::from_value(&crate::hits::render_json(&["music", &mix])?),
            None => Music { seconds: f64::NAN, bpm: s.bpm, first_bar_at: 0.0, chords: vec![], sections: vec![], key: vec![], swing: None, ear: Ear::default(), top: None, feel: None, raw: Value::Null },
        };
        let map = tempo(s);
        let bar_of = |t: f64| (map.bar_at(t) + 1e-9).floor() + 1.0;
        let nb = ear.bars.len();
        let mut marks: Vec<(String, f64)> = s.markers.iter().map(|k| (k.name.clone(), bar_of(k.tick))).filter(|k| k.1 <= nb as f64).collect();
        marks.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal));
        let mut kept: Vec<(String, f64)> = vec![];
        for k in marks { if kept.last().is_none_or(|p| p.1 != k.1) { kept.push(k); } }
        let mut marks = kept;
        let sections: Vec<Sec> = if marks.len() >= 2 {
            if marks[0].1 > 1.0 { marks.insert(0, ("Start".into(), 1.0)); }
            marks.iter().enumerate().map(|(i, k)| Sec { name: k.0.clone(), from: k.1, to: if i + 1 < marks.len() { marks[i + 1].1 - 1.0 } else { nb as f64 } }).collect()
        } else {
            let mut m2 = mu.clone();
            m2.ear = ear.clone();
            m2.sections = vec![];
            heard_file(&o.name, &m2).sections.into_iter().filter(|x| x.to >= x.from).collect()
        };
        // What plays in each bar, and each track's bars as fingerprints.
        let mut playing: Vec<Vec<String>> = vec![vec![]; nb];
        let mut prints: Vec<(String, Vec<String>)> = vec![];
        for t in &s.tracks {
            if t.mute || t.group { continue; }
            let mut fp: Vec<String> = vec![String::new(); nb];
            for c in s.clips.iter().filter(|c| c.span.t == t.id && !c.mute && c.lane.is_none()) {
                let a = bar_of(c.span.s);
                let z = bar_of(c.span.s.max(c.end_tick - 1.0));
                let mut bi = a;
                while bi <= z.min(nb as f64) {
                    let (s0, s1) = (map.tick_of_bar(bi - 1.0), map.tick_of_bar(bi));
                    let (sound, key) = match &c.notes {
                        None => (true, format!("{}@{}", c.blob.clone().unwrap_or_else(|| "null".into()), num(js_round(map.frame_at(s0) - map.frame_at(c.span.s) + c.span.o)))),
                        Some(ns) => {
                            let mut in_bar: Vec<String> = ns.iter().filter(|x| !x.off).map(|x| (x, crate::midi::on_timeline(s, c, x.t))).filter(|(_, at)| *at >= s0 && *at < s1)
                                .map(|(x, at)| format!("{}:{}:{}:{}", x.p, num(js_round(at - s0)), num(x.d), x.v)).collect();
                            in_bar.sort();
                            (!in_bar.is_empty(), in_bar.join(","))
                        }
                    };
                    if sound {
                        let slot = bi as usize - 1;
                        if !playing[slot].contains(&t.name) { playing[slot].push(t.name.clone()); }
                        fp[slot].push_str(&key);
                    }
                    bi += 1.0;
                }
            }
            match prints.iter_mut().find(|p| p.0 == t.name) { Some(p) => p.1 = fp, None => prints.push((t.name.clone(), fp)) }
        }
        // Repeats: a track playing the same bar (or the same 2 or 4 bars) 8 bars or more in a row, note for note.
        let mut repeats: Vec<Repeat> = vec![];
        for (name, fp) in &prints {
            let mut i = 0;
            while i < nb {
                let mut found: Option<(usize, usize)> = None;
                for p in [1usize, 2, 4] {
                    if fp[i].is_empty() || i + p >= nb { continue; }
                    let mut j = i + p;
                    while j < nb && !fp[j].is_empty() && fp[j] == fp[j - p] { j += 1; }
                    if j - i >= 8.max(2 * p) && found.is_none_or(|f| j > f.1) { found = Some((p, j)); }
                }
                if let Some((period, to)) = found {
                    let what = format!("the same {} {} times with no change", if period == 1 { "bar".to_string() } else { format!("{period} bars") }, num(js_round((to - i) as f64 / period as f64)));
                    repeats.push(Repeat { track: name.clone(), from: (i + 1) as f64, to: to as f64, what });
                    i = to;
                } else { i += 1; }
            }
        }
        let drum_track = s.tracks.iter().find(|t| drum_name(&t.name)).map(|t| t.name.clone());
        let sixteenth = togeda_project::PPQ * 4.0 / 16.0;
        let notes_of = |t: &Track| -> Vec<(i64, f64, i64)> {
            s.clips.iter().filter(|c| c.span.t == t.id && !c.mute && c.lane.is_none() && c.notes.is_some())
                .flat_map(|c| c.notes.as_ref().unwrap().iter().filter(|x| !x.off).map(|x| (x.p, crate::midi::on_timeline(s, c, x.t), x.v)).collect::<Vec<_>>()).collect()
        };
        let mut tracks: Vec<TrackFeel> = vec![];
        for t in &s.tracks {
            let ns = notes_of(t);
            if ns.is_empty() { continue; }
            let mut ms: Vec<f64> = ns.iter().map(|(_, at, _)| { let g = js_round(at / sixteenth) * sixteenth; (map.frame_at(*at) - map.frame_at(g)) / RATE * 1000.0 }).collect();
            ms.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
            let v: Vec<f64> = ns.iter().map(|x| x.2 as f64).collect();
            let vm = mean(&v);
            let vs = mean(&v.iter().map(|y| (y - vm).powi(2)).collect::<Vec<_>>()).sqrt();
            tracks.push(TrackFeel { name: t.name.clone(), ms: Some(js_round(ms[ms.len() / 2] * 10.0) / 10.0), vel_spread: if vm != 0.0 { Some(js_round(vs / vm * 100.0) / 100.0) } else { None }, notes: ns.len() as f64 });
        }
        let mut register: Vec<Register> = vec![];
        for sc in &sections {
            let (a, z) = (map.tick_of_bar(sc.from - 1.0), map.tick_of_bar(sc.to));
            let mut by: Vec<(i64, Vec<String>)> = vec![];
            for t in &s.tracks {
                if drum_name(&t.name) { continue; }
                let mut ps: Vec<i64> = notes_of(t).into_iter().filter(|(_, at, _)| *at >= a && *at < z).map(|x| x.0).collect();
                ps.sort_unstable();
                if ps.len() < 4 { continue; }
                let oct = ps[ps.len() / 2].div_euclid(12);
                match by.iter_mut().find(|e| e.0 == oct) { Some(e) => e.1.push(t.name.clone()), None => by.push((oct, vec![t.name.clone()])) }
            }
            for (octave, names) in by { register.push(Register { section: sc.name.clone(), octave: octave as f64, tracks: names }); }
        }
        let chords: Vec<String> = (0..nb).map(|i| {
            let k = js_round(((lines[i] / RATE - mu.first_bar_at) * mu.bpm) / 240.0);
            let idx = k.min(mu.chords.len() as f64 - 1.0).max(0.0);
            mu.chords.get(idx as usize).cloned().unwrap_or_else(|| "N".into())
        }).collect();
        let heard = Heard {
            name: o.name.clone(), project_kind: true, bpm: s.bpm, ear: ear.clone(), sections, chords, swing: mu.swing,
            pitched: mean(&ear.bars.iter().map(|x| x.flat).collect::<Vec<_>>()) < 0.25, playing: Some(playing), repeats: Some(repeats),
            project: Some(o.own.to_string_lossy().to_string()), drum_track,
            top: if full { mu.top.as_ref().map(|t| t.iter().map(|x| Note { pitch: x.pitch, at: x.at + (mu.first_bar_at * mu.bpm) / 60.0, length: x.length }).collect()) } else { None },
            drum_feel: if full { mu.feel.clone() } else { None },
            tracks: Some(tracks), register: Some(register),
            tonic: if full { tonic_of(mu.key.first().map(String::as_str)) } else { None },
            audio_parts: s.clips.iter().any(|c| c.notes.is_none() && !c.mute && c.lane.is_none()),
            vibe: None,
        };
        Ok(ProjectHeard { heard, lufs, music: if full { Some(mu) } else { None } })
    })();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

pub struct Hearing { pub heard: Heard, pub bars_per_chord: Option<f64>, pub lufs: Option<f64>, pub open: Option<crate::project::Open> }

/// A file or a project as heard, with its harmony's bars per chord (for taste measures).
pub fn hear_any(path: &str, need_vibe: bool) -> Result<Hearing> {
    let p = home(path);
    let is_project = p.exists() && (p.to_string_lossy().ends_with(".togeda") || (p.is_dir() && std::fs::read_dir(&p).map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().ends_with(".togeda"))).unwrap_or(false)));
    if is_project {
        let o = crate::project::open(&p.to_string_lossy())?;
        let sg = o.ed.song();
        let h = hear_project(&o, &sg, true, None, need_vibe)?;
        let bpc = if h.heard.pitched { bars_per_chord(&h.heard.chords, Some(&guess_key(&h.heard.chords))) } else { None };
        return Ok(Hearing { heard: h.heard, bars_per_chord: bpc, lufs: h.lufs, open: Some(o) });
    }
    if !p.exists() { bail!("no file or project at {path}"); }
    let mu = music_of(&p)?;
    if need_vibe { need_no_vibe(&mu.ear)?; }
    let h = heard_file(&strip_ext(&basename(&p)), &mu);
    let bpc = if h.pitched { bars_per_chord(&mu.chords, mu.key.first().map(String::as_str)) } else { None };
    Ok(Hearing { heard: h, bars_per_chord: bpc, lufs: None, open: None })
}
/// `name.replace(/\.[^.]+$/, "")`.
pub fn strip_ext(n: &str) -> String { match n.rfind('.') { Some(i) if i + 1 < n.len() => n[..i].to_string(), _ => n.to_string() } }

// ---------- stock sounds ----------

struct Stock { track: String, file: String, distance: f64 }
/// togeda.ts stockSounds: each audio track bounced alone (dry) against the sound library, flagged when it all but matches a short file.
fn stock_sounds(o: &crate::project::Open) -> Result<Vec<Stock>> {
    let sg = o.ed.song();
    let audio: Vec<&Track> = sg.tracks.iter().filter(|t| !t.mute && sg.clips.iter().any(|c| c.span.t == t.id && c.notes.is_none() && !c.mute && c.lane.is_none())).collect();
    if audio.is_empty() { return Ok(vec![]); }
    let dir = temp_dir("togeda-stock-")?;
    let r = (|| -> Result<Vec<Stock>> {
        let mut out = vec![];
        let roots: Vec<PathBuf> = crate::ops_hear::sound_roots(None).into_iter().chain([crate::ops_hear::keep_dir().join("freesound")]).filter(|d| d.exists()).collect();
        let lib = crate::ops_hear::audio_under(&roots, 20000);
        say(&format!("stock sounds: {} audio track{} against {} library files", audio.len(), if audio.len() == 1 { "" } else { "s" }, lib.len()));
        for t in audio {
            let stem = dir.join(format!("{}.wav", t.id)).to_string_lossy().to_string();
            let cs: Vec<_> = sg.clips.iter().filter(|c| c.span.t == t.id && c.notes.is_none() && !c.mute && c.lane.is_none()).collect();
            let from = cs.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min);
            let to = cs.iter().map(|c| c.end_tick).fold(f64::NEG_INFINITY, f64::max);
            crate::render::bounce_song(o, &sg, &crate::render::BounceOpts { out: Some(stem.clone()), track: Some(t.name.clone()), from: Some(crate::view::bar(&sg, from)), to: Some(crate::view::bar(&sg, to)), from_tick: Some(from), to_tick: Some(to), tail: 0.0, tail_given: true, dry: true, ..Default::default() })?;
            let mut files = vec![stem.clone()];
            files.extend(lib.iter().cloned());
            let mut feats = crate::ops_hear::features_for(&files)?;
            let Some(i) = feats.iter().position(|x| x.0 == stem) else { continue };
            let me = feats.remove(i).1;
            let ranked = crate::ops_hear::rank(&me, &feats, "all");
            if let Some(best) = ranked.first() {
                let secs = feats.iter().find(|x| x.0 == best.0).and_then(|x| x.1.get("seconds").and_then(Value::as_f64)).unwrap_or(99.0);
                if best.1 <= 0.12 && secs <= 30.0 { out.push(Stock { track: t.name.clone(), file: best.0.clone(), distance: best.1 }); }
            }
        }
        Ok(out)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

// ---------- listen ----------

fn listen_cmd(rest: &[String], as_json: bool) -> Result<String> {
    let a = Args::parse(rest);
    let Some(path) = a.pos.first() else { bail!("listen <project | audio file> [--every 4|8] [--stock]") };
    let every = match fnum(&a, "every", "every")? { Some(e) if a.flags.get("every").is_some_and(|v| v.as_deref() != Some("")) => e.max(1.0), _ => 8.0 };
    let h = hear_any(path, false)?;
    let stocks = if a.has("stock") { match &h.open { Some(o) => stock_sounds(o)?, None => vec![] } } else { vec![] };
    let heard = &h.heard;
    let home_dir = std::env::var("HOME").unwrap_or_default();
    let stock_lines: Vec<String> = stocks.iter().map(|x| format!("stock sound: {} all but matches {} (distance {}): as it came from the library?", x.track, if home_dir.is_empty() { x.file.clone() } else { x.file.replacen(&home_dir, "~", 1) }, js(x.distance))).collect();
    let notes = listen(heard, every);
    let mono = monotony(heard);
    let tr = transition_summary(&transitions(heard));
    let over = overall(heard);
    if as_json {
        let mut m = match mono.to_j() { J::Obj(e) => e, _ => vec![] };
        m.push(("said".into(), arr(mono.lines.iter().map(|l| s(l.clone())).collect())));
        return Ok(obj(vec![("ok", J::Bool(true)), ("command", s("listen")), ("result", obj(vec![
            ("name", s(heard.name.clone())), ("every", n(every)), ("bars", n(heard.ear.bars.len() as f64)),
            ("sections", arr(heard.sections.iter().map(|x| obj(vec![("name", s(x.name.clone())), ("fromBar", n(x.from)), ("toBar", n(x.to))])).collect())),
            ("notes", arr(notes.iter().map(|l| s(l.clone())).collect())), ("overall", arr(over.iter().map(|l| s(l.clone())).collect())),
            ("stock", arr(stocks.iter().map(|x| obj(vec![("track", s(x.track.clone())), ("file", s(x.file.clone())), ("distance", n(x.distance))])).collect())),
            ("monotony", J::Obj(m)), ("transitions", tr.to_j()),
        ]))]).compact());
    }
    let mut out: Vec<String> = vec![format!("{}: {} bars, {} sections ({}), one line per {} bars", heard.name, heard.ear.bars.len(), heard.sections.len(), if heard.project_kind { "the project's bars and sections" } else { "bars and sections as heard" }, js(every)), String::new()];
    out.extend(notes);
    out.push(String::new());
    out.push("the song as a whole:".into());
    out.extend(over.iter().chain(stock_lines.iter()).map(|l| format!("  {l}")));
    out.push(String::new());
    out.push("monotony and surprise:".into());
    if mono.lines.is_empty() { out.push("  no run of 16 bars without change, no exact copies".into()); } else { out.extend(mono.lines.iter().map(|l| format!("  {l}"))); }
    if !mono.surprises.is_empty() { out.push(format!("  biggest changes at bars {}", mono.surprises.iter().map(|x| js(*x)).collect::<Vec<_>>().join(", "))); }
    out.push(String::new());
    out.push(format!("transitions ({} change{}, {} with nothing):", tr.changes, if tr.changes == 1 { "" } else { "s" }, tr.nothing));
    out.extend(tr.lines.iter().map(|l| format!("  {l}")));
    Ok(out.join("\n"))
}

