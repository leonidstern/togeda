//! The commands that hear audio through togeda-render: `match-groove` (a reference's groove and bassline against the
//! project's drums and bass) and `words` (what the person's words mean, by ear). Both call togeda-render as
//! togeda.ts does (`music <file>`), then match and write in Rust. See crates/cli/README.md for what `words` leaves.
use crate::args::Args;
use crate::json::*;
use crate::midi::{map, sounding};
use crate::ops_core::{Op, Out};
use crate::ops_midi::{fnum, home};
use crate::plan::{j_loro, read_page_plan, word_of, Example};
use crate::project::Open;
use crate::util::{basename, js_round};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use togeda_project::tempo::PPQ;
use togeda_project::types::Song;

fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }

pub const OPS_EAR: &[Op] = &[
    Op { name: "match-groove", usage: "match-groove <project> <reference audio> [--at <bar>] | match-groove <project> --like <profile> [--keep]", write: true,
        help: "the project's drums and bass against the groove and bassline `music` hears in a reference (% alike, the bars most different); --like: against a profile's kept numbers as statistics (each step's chance, timing against its groove template), --keep saves its template for Quantize › Groove", run: match_groove },
    Op { name: "words", usage: "words <project>", write: false,
        help: "what the person's words mean, by ear (words rec 1): bars kept as what a word means (plan --means) are bounced dry and measured into the taste folder (words.json, every project's examples together), then each section is held to the words in its vibe that have examples (\"Verse, dark: brighter (+2.4) than your dark\"); the Notes' Words list and what Keep and Revert taught (taste words) are in togeda plan and taste words", run: words },
];

// ---------- the taste folder ----------

/// taste.ts TASTE(): TOGEDA_TASTE_DIR, else ~/.togeda/taste.
fn taste_dir() -> PathBuf {
    match std::env::var("TOGEDA_TASTE_DIR") {
        Ok(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".togeda").join("taste"),
    }
}
/// taste.ts profileFile: the name with each run of characters outside \w space . - made `_`, trimmed.
fn profile_file(name: &str) -> PathBuf {
    let mut out = String::new();
    let mut in_run = false;
    for c in name.chars() {
        if (c.is_ascii_alphanumeric()) || c == '_' || c == ' ' || c == '.' || c == '-' { out.push(c); in_run = false; } else if !in_run { out.push('_'); in_run = true; }
    }
    taste_dir().join(format!("{}.json", out.trim()))
}
pub(crate) fn load_profile(name: &str) -> Result<Option<Value>> {
    let f = profile_file(name);
    if !f.exists() { return Ok(None); }
    Ok(Some(serde_json::from_str(&std::fs::read_to_string(&f)?).map_err(|e| anyhow!("{e}"))?))
}

/// SHA-1 (togeda.ts keys a played link's measurements by its hash).
fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend(((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]); }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i { 0..=19 => ((b & c) | (!b & d), 0x5A827999u32), 20..=39 => (b ^ c ^ d, 0x6ED9EBA1), 40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC), _ => (b ^ c ^ d, 0xCA62C1D6) };
            let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d; d = c; c = b.rotate_left(30); b = a; a = tmp;
        }
        h = [h[0].wrapping_add(a), h[1].wrapping_add(b), h[2].wrapping_add(c), h[3].wrapping_add(d), h[4].wrapping_add(e)];
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// togeda.ts linkMusicFile(`played:<link without its scheme and query, but a ?v= id kept>`).
pub(crate) fn link_music_file(file: &str) -> PathBuf {
    let rest = file.strip_prefix("https://").or_else(|| file.strip_prefix("http://")).unwrap_or(file);
    let (head, q) = match rest.find(['?', '#']) { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "") };
    // /[?&]v=/.test(q) ? q.match(/[?&]v=[\w-]+/)[0] : ""
    let mut keep = String::new();
    let b = q.as_bytes();
    for i in 0..b.len() {
        if (b[i] == b'?' || b[i] == b'&') && q[i + 1..].starts_with("v=") {
            let id: String = q[i + 3..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
            if !id.is_empty() { keep = format!("{}v={id}", b[i] as char); break; }
        }
    }
    let key = format!("played:{head}{keep}");
    taste_dir().join("links").join("music").join(format!("{}.json", &sha1_hex(key.as_bytes())[..20]))
}

// ---------- match-groove ----------

struct Hit { track: String, role: Option<String>, p: i64, s: f64, e: f64 }
/// midiOps.ts allNotes: every playing note of the MIDI tracks, on the timeline.
fn all_notes(s: &Song) -> Vec<Hit> {
    let mut out = vec![];
    for c in &s.clips {
        if c.notes.is_none() || c.lane.is_some() || c.mute { continue; }
        let Some(t) = s.tracks.iter().find(|t| t.id == c.span.t) else { continue };
        if !t.midi { continue; }
        for (n, a, b) in sounding(s, c) { out.push(Hit { track: t.name.clone(), role: t.role.clone(), p: n.p, s: a, e: b }); }
    }
    out
}
#[derive(Clone, Copy, PartialEq)]
enum Kit { Kick, Snare, Hats }
const KITS: [(Kit, &[i64]); 3] = [(Kit::Kick, &[35, 36]), (Kit::Snare, &[37, 38, 39, 40]), (Kit::Hats, &[42, 44, 46])];
fn is_w(c: u8) -> bool { c.is_ascii_alphanumeric() || c == b'_' }
/// `\bword\b` somewhere in `n`.
fn has_word(n: &str, w: &str) -> bool {
    let b = n.as_bytes();
    n.match_indices(w).any(|(i, _)| (i == 0 || !is_w(b[i - 1])) && b.get(i + w.len()).is_none_or(|c| !is_w(*c)))
}
/// midiOps.ts kitOf: by the track's name when the kit is split into roles (Kick, Rim, Shaker), else the GM pitch.
fn kit_of(h: &Hit) -> Option<Kit> {
    let n = h.track.to_lowercase();
    if n.contains("kick") || n.contains("low perc") { return Some(Kit::Kick); }
    if has_word(&n, "rim") || n.contains("snare") || n.contains("clack") || n.contains("clap") { return Some(Kit::Snare); }
    // /shaker|\btop\b|hats?\b/
    let b = n.as_bytes();
    let hats = n.match_indices("hat").any(|(i, _)| { let j = i + 3; b.get(j).is_none_or(|c| !is_w(*c)) || (b[j] == b's' && b.get(j + 1).is_none_or(|c| !is_w(*c))) });
    if n.contains("shaker") || has_word(&n, "top") || hats { return Some(Kit::Hats); }
    KITS.iter().find(|k| k.1.contains(&h.p)).map(|k| k.0)
}

/// `togeda music`'s answer, as matchReference reads it.
struct RefAnalysis { groove: Vec<(f64, [String; 3])>, bass: Vec<(f64, f64, f64)>, template: Option<(Vec<f64>, Vec<f64>)>, swing: Option<f64> }
fn parse_ref(v: &Value) -> RefAnalysis {
    let f = |x: &Value, k: &str| x.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let groove = v.get("groove").and_then(Value::as_array).map(|a| a.iter().map(|g| (f(g, "bar"), ["kick", "snare", "hats"].map(|k| g.get(k).and_then(Value::as_str).unwrap_or("").to_string()))).collect()).unwrap_or_default();
    let bass = v.get("bass").and_then(Value::as_array).map(|a| a.iter().map(|x| (f(x, "pitch"), f(x, "at"), f(x, "length"))).collect()).unwrap_or_default();
    let nums = |x: Option<&Value>| x.and_then(Value::as_array).map(|a| a.iter().map(|y| y.as_f64().unwrap_or(f64::NAN)).collect::<Vec<_>>()).unwrap_or_default();
    let template = v.get("grooveTemplate").filter(|g| g.is_object()).map(|g| (nums(g.get("offsets")), nums(g.get("accents"))));
    RefAnalysis { groove, bass, template, swing: v.get("swingPercent").and_then(Value::as_f64) }
}

struct Matched { drums: [Option<f64>; 3], bass: Option<f64>, bars: Vec<(f64, f64)>, steps: [Option<f64>; 3], timing_ms: Option<f64> }
/// midiOps.ts matchReference.
fn match_reference(s: &Song, r: &RefAnalysis, at_bar: f64) -> Matched {
    let tm = map(s);
    let notes = all_notes(s);
    let s16 = PPQ / 4.0;
    let origin = tm.tick_of_bar(at_bar - 1.0);
    let slot_of = |t: f64| js_round((t - origin) / s16);
    let drums: Vec<&Hit> = notes.iter().filter(|h| h.role.as_deref() == Some("drums")).collect();
    let mut out = Matched { drums: [None; 3], bass: None, bars: vec![], steps: [None; 3], timing_ms: None };
    let mut per_bar: Vec<(f64, Vec<f64>)> = vec![];
    // g[k][i] !== ".": a string shorter than 16 reads undefined, which is not "." either
    let hit_at = |x: &str, i: usize| x.as_bytes().get(i).copied() != Some(b'.');
    for (ki, (k, _)) in KITS.iter().enumerate() {
        let (mut both, mut any) = (0.0, 0.0);
        for g in &r.groove {
            let mine: Vec<f64> = drums.iter().filter(|h| kit_of(h) == Some(*k)).map(|h| slot_of(h.s)).filter(|x| (x / 16.0).floor() == g.0 - 1.0).map(|x| x % 16.0).collect();
            let (mut b, mut a) = (0.0, 0.0);
            for i in 0..16 {
                let rr = hit_at(&g.1[ki], i);
                let m = mine.contains(&(i as f64));
                if rr && m { b += 1.0; }
                if rr || m { a += 1.0; }
            }
            both += b; any += a;
            if a > 0.0 { match per_bar.iter_mut().find(|x| x.0 == g.0) { Some(x) => x.1.push(b / a), None => per_bar.push((g.0, vec![b / a])) } }
        }
        out.drums[ki] = if !drums.is_empty() && any > 0.0 { Some(js_round(100.0 * both / any)) } else { None };
    }
    let bass_track = s.tracks.iter().find(|t| t.role.as_deref() == Some("bass")).map(|t| t.name.clone()).or_else(|| s.tracks.iter().find(|t| t.midi && t.name.to_lowercase().contains("bass")).map(|t| t.name.clone()));
    if let (Some(bt), false) = (&bass_track, r.bass.is_empty()) {
        let mine: Vec<&Hit> = notes.iter().filter(|h| &h.track == bt).collect();
        let ref_end = r.bass.iter().fold(f64::NEG_INFINITY, |m, n| m.max(n.1 + n.2)) * 4.0;
        let (mut same, mut plays) = (0.0, 0.0);
        let mut i = 0.0;
        while i < ref_end {
            if let Some(rn) = r.bass.iter().find(|n| i >= n.1 * 4.0 && i < (n.1 + n.2) * 4.0) {
                plays += 1.0;
                let tt = origin + i * s16;
                if let Some(m) = mine.iter().find(|h| tt >= h.s && tt < h.e) { if (m.p % 12) as f64 == rn.0 % 12.0 { same += 1.0; } }
            }
            i += 1.0;
        }
        out.bass = if plays > 0.0 { Some(js_round(100.0 * same / plays)) } else { None };
    }
    // The groove as statistics: each step's chance of a hit across the bars the drums play, against the reference's.
    let mut playing: Vec<f64> = vec![];
    for h in &drums { let b = (slot_of(h.s) / 16.0).floor(); if !playing.contains(&b) { playing.push(b); } }
    for (ki, (k, _)) in KITS.iter().enumerate() {
        if r.groove.is_empty() || playing.is_empty() { out.steps[ki] = None; continue; }
        let theirs: Vec<f64> = (0..16).map(|i| r.groove.iter().filter(|g| hit_at(&g.1[ki], i)).count() as f64 / r.groove.len() as f64).collect();
        let hits: Vec<&&Hit> = drums.iter().filter(|h| kit_of(h) == Some(*k)).collect();
        let mine: Vec<f64> = (0..16).map(|i| playing.iter().filter(|b| hits.iter().any(|h| slot_of(h.s) == **b * 16.0 + i as f64)).count() as f64 / playing.len() as f64).collect();
        let mut sum = 0.0;
        for i in 0..16 { sum += (mine[i] - theirs[i]).abs(); }
        out.steps[ki] = if hits.is_empty() { None } else { Some(js_round(100.0 * (1.0 - sum / 16.0))) };
    }
    // …and where my hits sit off the grid by step against its groove template (ms, at this tempo).
    if let (Some(tpl), false) = (&r.template, drums.is_empty()) {
        let ms_per16 = (60_000.0 / s.bpm) / 4.0;
        let mut offs: Vec<Vec<f64>> = vec![vec![]; 16];
        for h in &drums { let x = (h.s - origin) / s16; let st = js_round(x); offs[(((st % 16.0) + 16.0) % 16.0) as usize].push(x - st); }
        let med = |v: &[f64]| { let mut q = v.to_vec(); q.sort_by(|a, b| a.total_cmp(b)); q[q.len() / 2] };
        let used: Vec<f64> = offs.iter().enumerate().filter(|(_, v)| !v.is_empty()).map(|(i, v)| (med(v) - tpl.0.get(i).copied().unwrap_or(f64::NAN)).abs() * ms_per16).collect();
        out.timing_ms = if used.is_empty() { None } else { Some(js_round(used.iter().sum::<f64>() / used.len() as f64 * 10.0) / 10.0) };
    }
    let mut bars: Vec<(f64, f64)> = per_bar.iter().map(|(bar, xs)| (bar + at_bar - 1.0, js_round(100.0 * xs.iter().sum::<f64>() / xs.len() as f64))).collect();
    bars.sort_by(|a, b| a.1.total_cmp(&b.1));
    bars.truncate(6);
    out.bars = bars;
    out
}

/// togeda-render `music <file>`, as togeda.ts's `renderJson(["music", file])`.
fn music_of(file: &Path) -> Result<Value> { crate::hits::render_json(&["music", &file.to_string_lossy()]) }

/// midiTools.ts readGroove: 16 finite offsets and 16 accents, clamped.
fn read_groove(tpl: &Option<(Vec<f64>, Vec<f64>)>) -> Option<(Vec<f64>, Vec<f64>)> {
    let (o, a) = tpl.as_ref()?;
    let ok = |v: &Vec<f64>| v.len() == 16 && v.iter().all(|x| x.is_finite());
    if ok(o) && ok(a) { Some((o.iter().map(|x| x.clamp(-0.5, 0.5)).collect(), a.iter().map(|x| x.clamp(0.0, 1.0)).collect())) } else { None }
}

fn match_groove(o: &mut Open, a: &Args) -> Result<Out> {
    let like_flag = a.has("like");
    let (r, label): (RefAnalysis, String);
    if let Some(name) = a.flags.get("like").cloned().flatten() {
        // A profile's song as kept numbers (links: no audio; files: read again), its first song with a groove.
        let Some(p) = load_profile(&name)? else { bail!("no taste profile \"{name}\"") };
        let songs = p.get("songs").and_then(Value::as_array).cloned().unwrap_or_default();
        let is_link = |f: &str| { let l = f.to_lowercase(); l.starts_with("http://") || l.starts_with("https://") };
        let mut got: Vec<Option<Value>> = vec![];
        for sg in &songs {
            let f = sg.get("file").and_then(Value::as_str).unwrap_or("");
            if is_link(f) { let lf = link_music_file(f); got.push(if lf.exists() { Some(serde_json::from_str(&std::fs::read_to_string(&lf)?)?) } else { None }); }
            else { got.push(if Path::new(f).exists() { Some(music_of(Path::new(f))?) } else { None }); }
        }
        let pname = p.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let Some(v) = got.into_iter().flatten().find(|x| x.get("groove").and_then(Value::as_array).is_some_and(|g| !g.is_empty())) else { bail!("{pname} has no kept groove (taste add its songs again)") };
        r = parse_ref(&v); label = pname.clone();
        if a.has("keep") {
            let Some((offs, accs)) = read_groove(&r.template) else { bail!("{pname}'s kept numbers have no groove template") };
            // model.saveGroove: the same name is replaced, the newest 32 stay.
            let sg = o.ed.song();
            let mut list: Vec<J> = sg.grooves.iter().filter(|g| g.get("name").is_some_and(Value::is_string) && g.get("offsets").is_some_and(Value::is_array) && g.get("accents").is_some_and(Value::is_array) && g.get("name").and_then(Value::as_str) != Some(pname.as_str())).map(J::from_value).collect();
            list.push(obj(vec![("name", s(pname.clone())), ("offsets", arr(offs.into_iter().map(n).collect())), ("accents", arr(accs.into_iter().map(n).collect()))]));
            if list.len() > 32 { list.drain(..list.len() - 32); }
            drop(sg);
            o.ed.set_meta_loro("grooves", Some(j_loro(&arr(list))));
        } else { o.read_only = true; }
    } else {
        let file = home(a.pos.first().map_or("", |x| x));
        if !file.exists() { bail!("usage: togeda match-groove <project> <reference audio> [--at <bar>] | --like <profile> [--keep]"); }
        r = parse_ref(&music_of(&file)?); label = basename(&file); o.read_only = true;
    }
    let at = match a.flags.get("at") { Some(_) => fnum(a, "at", "at")?.unwrap_or(1.0), None => 1.0 };
    let sg = o.ed.song();
    let m = match_reference(&sg, &r, at);
    let pcj = |v: Option<f64>| v.map_or(J::Null, n);
    // (togeda.ts reads only the op's own `a.flags.json`; the global --json is taken before the op sees it)
    if a.has("json") {
        return Ok(Out::Json(obj(vec![
            ("drums", obj(vec![("kick", pcj(m.drums[0])), ("snare", pcj(m.drums[1])), ("hats", pcj(m.drums[2]))])),
            ("bass", pcj(m.bass)),
            ("bars", arr(m.bars.iter().map(|(b, sc)| obj(vec![("bar", n(*b)), ("score", n(*sc)), ("detail", s(""))])).collect())),
            ("steps", obj(vec![("kick", pcj(m.steps[0])), ("snare", pcj(m.steps[1])), ("hats", pcj(m.steps[2]))])),
            ("timingMs", pcj(m.timing_ms)),
        ])));
    }
    let pc = |v: Option<f64>| v.map_or("—".to_string(), |x| format!("{}%", num(x)));
    let mut lines: Vec<String> = vec![];
    if !like_flag {
        lines.push(format!("drums against {label}: kick {}, snare {}, hats {}", pc(m.drums[0]), pc(m.drums[1]), pc(m.drums[2])));
        lines.push(format!("bass: {} on the same notes", pc(m.bass)));
    }
    lines.push(format!("step chances against {label}: kick {}, snare/rim {}, hats/shaker {} alike{}{}", pc(m.steps[0]), pc(m.steps[1]), pc(m.steps[2]),
        m.timing_ms.map_or(String::new(), |x| format!("; timing {} ms off its groove template a step", num(x))),
        r.swing.filter(|x| *x != 0.0 && !x.is_nan()).map_or(String::new(), |x| format!("; its swing {}%", num(x)))));
    if like_flag && a.has("keep") { lines.push(format!("groove \"{label}\" kept in the project (togeda transform … quantize --groove \"{label}\" --feel 1)")); }
    if !m.bars.is_empty() && !like_flag { lines.push(format!("most different bars: {}", m.bars.iter().map(|(b, sc)| format!("{} ({}%)", num(*b), num(*sc))).collect::<Vec<_>>().join(", "))); }
    t(lines.join("\n"))
}

// ---------- words ----------

fn words(o: &mut Open, _a: &Args) -> Result<Out> {
    use crate::taste::transitions;
    use crate::taste_profile::region_features;
    use crate::taste_profile::{against_word, save_word_examples, word_examples, word_sound, WordExample};
    o.read_only = true;
    let sg = o.ed.song();
    let p = read_page_plan(&sg);
    // taste.ts wordExamples: words.json in the taste folder.
    let all = word_examples();
    let here = |e: &WordExample| e.project == o.project;
    let same = |w: &Example, e: &WordExample| w.word == e.word && w.from == e.from && w.to == e.to;
    let keep: Vec<&WordExample> = all.iter().filter(|e| !here(e) || p.examples.iter().any(|w| same(w, e))).collect();
    let fresh: Vec<&Example> = p.examples.iter().filter(|w| !keep.iter().any(|e| here(e) && same(w, e))).collect();
    let map = map(&sg);
    let bar_of = |t: f64| (map.bar_at(t) + 1e-9).floor() + 1.0;
    let end = crate::ops_taste::bar_lines(&sg, crate::render::song_end(&sg)).len() as f64 - 1.0;
    struct Sec { name: String, a: f64, z: f64, words: Vec<String> }
    let secs: Vec<Sec> = sg.markers.iter().enumerate().map(|(i, x)| Sec {
        name: x.name.clone(), a: bar_of(x.tick),
        z: bar_of(x.tick).max(sg.markers.get(i + 1).map_or(end, |n| bar_of(n.tick) - 1.0)),
        // the section's note (folded vibe words land there), else an older project's vibe words
        words: x.about.as_deref().or_else(|| p.vibes.iter().find(|(id, _)| *id == x.id).map(|v| v.1.as_str())).unwrap_or("").split([',', '·']).map(word_of).filter(|w| !w.is_empty()).collect(),
    }).collect();
    let mut known: Vec<String> = keep.iter().map(|e| e.word.clone()).collect();
    known.extend(fresh.iter().map(|f| f.word.clone()));
    let asked: Vec<&Sec> = secs.iter().filter(|x| x.words.iter().any(|w| known.contains(w))).collect();
    if fresh.is_empty() && asked.is_empty() {
        let mut names: Vec<String> = vec![];
        for e in &keep { if !names.contains(&e.word) { names.push(e.word.clone()); } }
        return t(if !names.is_empty() { format!("no new examples here, and no section's vibe words have examples ({} word{} known: {})", names.len(), if names.len() == 1 { "" } else { "s" }, names.join(", ")) }
            else { "no words shown by example yet: togeda plan <project> --means \"dark=1-8\" keeps bars as one".to_string() });
    }
    // Hearing the project: a dry bounce, togeda-render ear on its bars, the features of each region.
    let h = crate::ops_taste::hear_project(o, &sg, false, None, false)?;
    let tr = transitions(&h.heard);
    let at = |a: f64, z: f64| region_features(&h.heard.ear, a, z, h.lufs.unwrap_or(-70.0), 0.0, &tr);
    let added: Vec<WordExample> = fresh.iter().map(|w| WordExample::make(&w.word, &o.project, w.from, w.to, &at(w.from, w.to), crate::util::now_ms())).collect();
    let mut list: Vec<WordExample> = keep.iter().map(|e| (*e).clone()).collect();
    list.extend(added.iter().cloned());
    if !added.is_empty() || keep.len() != all.len() { save_word_examples(&list)?; }
    let mut lines: Vec<String> = added.iter().map(|e| format!("measured \"{}\" from bars {}-{}", e.word, crate::taste::js(e.from), crate::taste::js(e.to))).collect();
    for x in &asked {
        for w in &x.words {
            let Some((wx, n)) = word_sound(w, &list) else { continue };
            let d = against_word(&at(x.a, x.z), &wx);
            lines.push(format!("{} (bars {}-{}), \"{w}\": {} ({n} example{})", x.name, crate::taste::js(x.a), crate::taste::js(x.z),
                match d { Some(d) => format!("{d} next to your \"{w}\""), None => format!("sounds like your \"{w}\"") }, if n == 1 { "" } else { "s" }));
        }
    }
    t(lines.join("\n"))
}
