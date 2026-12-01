//! `togeda check` without a mix: the brief's rules (midiOps.ts checkBrief), the score plan (headless/score.ts
//! checkPlan and checkParts) and how the notes sound together, as the Node CLI words them.
use crate::midi::{drum_name, in_scale, map, pitch_name, scale_name, song_scale, sounding};
use crate::ops_midi::read_bars;
use crate::plan::{chord_at_bar, chord_classes, energy_sections, ScorePlan, EnergySection};
use crate::json::num;
use crate::util::{js_round, round_to};
use anyhow::Result;
use togeda_project::tempo::PPQ;
use togeda_project::types::Song;

const RATE: f64 = 48000.0;
fn r1(x: f64) -> f64 { round_to(x, 1) }
fn mean(v: &[f64]) -> f64 { if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 } }
fn maxf(v: impl IntoIterator<Item = f64>) -> f64 { v.into_iter().fold(f64::NEG_INFINITY, f64::max) }
fn minf(v: impl IntoIterator<Item = f64>) -> f64 { v.into_iter().fold(f64::INFINITY, f64::min) }
fn bar_of_tick(s: &Song, t: f64) -> f64 { (map(s).bar_at(t) + 1e-9).floor() + 1.0 }
// score.ts beatTicks: a bar's ticks over its quarter notes, so a quarter note (read_bars gives `at` in quarters).
fn beat_ticks(_s: &Song) -> f64 { PPQ }
fn sec_of_tick(s: &Song, t: f64) -> f64 { map(s).frame_at(t) / RATE }
fn has(name: &str, words: &[&str]) -> bool { let l = name.to_lowercase(); words.iter().any(|w| l.contains(w)) }
const KIT_WORDS: &[&str] = &["kick", "snare", "hat", "clap", "crash", "ride", "tom", "shaker", "rim"];
const RISER: &[&str] = &["riser", "sweep", "uplift", "swell"];
const FLAT: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
fn range(a: f64, b: f64) -> String { if a == b { format!("bar {}", num(a)) } else { format!("bars {}-{}", num(a), num(b)) } }
fn uniq(v: impl Iterator<Item = String>) -> Vec<String> { let mut o: Vec<String> = vec![]; for x in v { if !o.contains(&x) { o.push(x); } } o }

// ---------- generative/score.ts: drum pieces and note energy ----------

/// score.ts pieceOf: a drum note's piece by General MIDI.
pub fn piece_of(p: i64) -> &'static str {
    match p { 35 | 36 => "kick", 38 | 40 => "snare", 39 => "clap", 37 => "rim", 42 | 44 => "hat", 46 => "openhat", 49 | 52 | 55 | 57 => "crash", 51 | 53 | 59 => "ride",
        41 | 43 | 45 | 47 | 48 | 50 => "tom", 69 | 70 | 82 => "shaker", _ => "perc" }
}
fn word_at(l: &str, w: &str) -> bool {
    // \bw\b for the two-letter names (bd, sd, hh).
    let b = l.as_bytes();
    let mut i = 0;
    while let Some(k) = l[i..].find(w) {
        let s = i + k; let e = s + w.len();
        if (s == 0 || !is_w(b[s - 1])) && (e == b.len() || !is_w(b[e])) { return true; }
        i = s + 1;
    }
    false
}
/// score.ts pieceOfTrack: which piece a drum track plays, from its name.
pub fn piece_of_track(name: &str) -> Option<&'static str> {
    let l = name.to_lowercase();
    let c = |w: &str| l.contains(w);
    if c("open") { return Some("openhat"); }
    if c("kick") || word_at(&l, "bd") || c("bass drum") || c("bassdrum") { return Some("kick"); }
    if c("snare") || word_at(&l, "sd") { return Some("snare"); }
    if c("clap") { return Some("clap"); }
    if c("rim") { return Some("rim"); }
    if c("crash") || c("cymbal") { return Some("crash"); }
    if c("ride") { return Some("ride"); }
    if c("tom") { return Some("tom"); }
    if c("shaker") || c("shake") || c("maraca") || c("tamb") { return Some("shaker"); }
    if c("hat") || word_at(&l, "hh") { return Some("hat"); }
    if c("perc") || c("conga") || c("bongo") { return Some("perc"); }
    None
}
/// score.ts noteEnergy.
pub fn note_energy(p: i64, vel: i64, len: f64, drums: bool) -> f64 {
    let v = (vel as f64 / 127.0).powi(2);
    if drums {
        let w = match piece_of(p) { "kick" => 3.0, "snare" | "clap" => 1.6, "crash" => 3.0, "openhat" => 0.8, "tom" => 1.2, "rim" => 0.6, _ => f64::NAN };
        let x = v * w;
        return if x.is_nan() || x == 0.0 { v * 0.45 } else { x };
    }
    v * 1.5f64.min(0.4 + len) * if p < 48 { 1.6 } else { 1.0 }
}

// ---------- the brief's rules ----------

fn is_w(c: u8) -> bool { c.is_ascii_alphanumeric() || c == b'_' }
fn is_wsp(c: u8) -> bool { is_w(c) || c == b' ' }
fn boundary_after(b: &[u8], i: usize) -> bool { i >= b.len() || !is_w(b[i]) }
fn boundary_before(b: &[u8], i: usize) -> bool { i == 0 || !is_w(b[i - 1]) }

/// /\bno (close |muddy )?low voicings?\b|^no mud\b|^clear low end\b/ on the lower-cased line.
fn low_rule(l: &str) -> bool {
    let b = l.as_bytes();
    if (l.starts_with("no mud") && boundary_after(b, 6)) || (l.starts_with("clear low end") && boundary_after(b, 13)) { return true; }
    let mut i = 0;
    while let Some(k) = l[i..].find("no ") {
        let s = i + k;
        if boundary_before(b, s) {
            for pre in ["close ", "muddy ", ""] {
                let p = format!("no {pre}low voicing");
                if l[s..].starts_with(&p) {
                    let e = s + p.len();
                    if (e < b.len() && b[e] == b's' && boundary_after(b, e + 1)) || boundary_after(b, e) { return true; }
                }
            }
        }
        i = s + 1;
    }
    false
}
/// /\b(in (the )?(scale|key))\b/.
fn scale_rule(l: &str) -> bool {
    let b = l.as_bytes();
    let mut i = 0;
    while let Some(k) = l[i..].find("in ") {
        let s = i + k;
        if boundary_before(b, s) {
            for p in ["in the scale", "in the key", "in scale", "in key"] { if l[s..].starts_with(p) && boundary_after(b, s + p.len()) { return true; } }
        }
        i = s + 1;
    }
    false
}
/// [a-g][#b]?-?\d\b at i (case-insensitive): the note's text.
fn note_at(b: &[u8], i: usize) -> Option<usize> {
    if i >= b.len() || !matches!(b[i].to_ascii_lowercase(), b'a'..=b'g') { return None; }
    let tail = |j: usize| -> Option<usize> { let j = if j < b.len() && b[j] == b'-' { j + 1 } else { j }; (j < b.len() && b[j].is_ascii_digit() && boundary_after(b, j + 1)).then_some(j + 1) };
    if i + 1 < b.len() && matches!(b[i + 1].to_ascii_lowercase(), b'#' | b'b') { if let Some(e) = tail(i + 2) { return Some(e); } }
    tail(i + 1)
}
/// /^(?:keep )?(?:the )?([\w ]+?) (below|under|above|over) ([a-g][#b]?-?\d)\b/i: (part, word, note).
fn limit_rule(line: &str) -> Option<(String, String, String)> {
    let b = line.as_bytes();
    let lb: Vec<u8> = b.iter().map(u8::to_ascii_lowercase).collect();
    let starts = |i: usize, w: &str| lb[i..].starts_with(w.as_bytes());
    for (k, th) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut st = 0;
        if k { if !starts(st, "keep ") { continue; } st += 5; }
        if th { if !starts(st, "the ") { continue; } st += 4; }
        for i in st + 1..=b.len() {
            if !is_wsp(b[i - 1]) { break; }
            if i >= b.len() || b[i] != b' ' { continue; }
            for w in ["below", "under", "above", "over"] {
                let j = i + 1;
                if starts(j, w) && j + w.len() < b.len() && b[j + w.len()] == b' ' {
                    if let Some(e) = note_at(b, j + w.len() + 1) { return Some((line[st..i].to_string(), line[j..j + w.len()].to_string(), line[j + w.len() + 1..e].to_string())); }
                }
            }
        }
    }
    None
}
fn digits_at(b: &[u8], i: usize) -> Option<(usize, f64)> {
    let mut e = i; while e < b.len() && b[e].is_ascii_digit() { e += 1; }
    (e > i).then(|| (e, std::str::from_utf8(&b[i..e]).unwrap().parse().unwrap()))
}
/// /^no ([\w ]+?) (?:in |on )?bars? (\d+)(?:\s*-\s*(\d+))?/i.
fn no_bars_rule(line: &str) -> Option<(String, f64, f64)> {
    let b = line.as_bytes();
    let lb: Vec<u8> = b.iter().map(u8::to_ascii_lowercase).collect();
    if !lb.starts_with(b"no ") { return None; }
    for i in 4..=b.len() {
        if !is_wsp(b[i - 1]) { break; }
        if i >= b.len() || b[i] != b' ' { continue; }
        for pre in ["in ", "on ", ""] { for bar in ["bars ", "bar "] {
            let p = format!(" {pre}{bar}");
            if lb[i..].starts_with(p.as_bytes()) {
                if let Some((e, a)) = digits_at(b, i + p.len()) {
                    let mut j = e; while j < b.len() && (b[j] as char).is_ascii_whitespace() { j += 1; }
                    let mut to = a;
                    if j < b.len() && b[j] == b'-' { let mut k = j + 1; while k < b.len() && (b[k] as char).is_ascii_whitespace() { k += 1; } if let Some((_, z)) = digits_at(b, k) { to = z; } }
                    return Some((line[3..i].to_string(), a, to));
                }
            }
        } }
    }
    None
}
/// /^max(?:imum)? (\d+) notes? (?:a|per) beat(?: on ([\w ]+))?/i.
fn max_rule(line: &str) -> Option<(f64, Option<String>)> {
    let b = line.as_bytes();
    let lb: Vec<u8> = b.iter().map(u8::to_ascii_lowercase).collect();
    let mut i = if lb.starts_with(b"maximum ") { 8 } else if lb.starts_with(b"max ") { 4 } else { return None };
    let (e, n) = digits_at(b, i)?;
    i = e;
    let rest = &lb[i..];
    let mut j = None;
    for p in [" notes a beat", " notes per beat", " note a beat", " note per beat"] { if rest.starts_with(p.as_bytes()) { j = Some(i + p.len()); break; } }
    let j = j?;
    let part = if lb[j..].starts_with(b" on ") && j + 4 < b.len() && is_wsp(b[j + 4]) {
        let mut k = j + 4; while k < b.len() && is_wsp(b[k]) { k += 1; }
        Some(line[j + 4..k].to_string())
    } else { None };
    Some((n, part))
}

struct Hit { track: String, role: Option<String>, p: i64, s: f64 }
fn all_notes(s: &Song) -> Vec<Hit> {
    let mut out = vec![];
    for c in &s.clips {
        if c.notes.is_none() || c.lane.is_some() || c.mute { continue; }
        let Some(t) = s.tracks.iter().find(|t| t.id == c.span.t) else { continue };
        if !t.midi { continue; }
        for (n, a, _) in sounding(s, c) { out.push(Hit { track: t.name.clone(), role: t.role.clone(), p: n.p, s: a }); }
    }
    out
}

/// midiOps.ts checkBrief: (rules, broken).
pub fn check_brief(s: &Song, brief: &str) -> Result<(Vec<String>, Vec<String>)> {
    let notes = all_notes(s);
    let m = map(s);
    let scale = song_scale(s);
    let (mut rules, mut broken) = (vec![], vec![]);
    let bar_of = |t: f64| (m.bar_at(t) + 1e-9).floor() + 1.0;
    let part = |w: &str| -> Box<dyn Fn(&Hit) -> bool> {
        let w2 = w.trim().to_lowercase();
        let k = w2.strip_suffix('s').unwrap_or(&w2).to_string();
        let drum: Vec<i64> = crate::ops_mix::DRUMS.iter().filter(|(n, _)| *n == k || n.ends_with(&format!(" {k}")) || n.starts_with(&format!("{k} "))).map(|x| x.1).collect();
        Box::new(move |h: &Hit| {
            let tl = h.track.to_lowercase();
            let r = h.role.as_deref();
            tl == w2 || tl.strip_suffix('s').unwrap_or(&tl) == k || r == Some(&w2) || r == Some(&k) || (r == Some("drums") && drum.contains(&h.p))
        })
    };
    let at = |h: &Hit| format!("{} on {} in bar {}", if h.role.as_deref() == Some("drums") { drum_name(h.p).map_or_else(|| pitch_name(h.p), str::to_string) } else { pitch_name(h.p) }, h.track, num(bar_of(h.s)));
    let list = |hs: Vec<&Hit>| uniq(hs.into_iter().map(at));
    let mut harm: Option<crate::ops_midi::Harmony> = None;
    for raw in brief.split('\n') {
        let line = raw.trim_start_matches(|c: char| c.is_whitespace() || "-*•".contains(c)).trim();
        let l = line.to_lowercase();
        if l.is_empty() { continue; }
        if low_rule(&line.to_ascii_lowercase()) {
            rules.push(line.to_string());
            if harm.is_none() { harm = Some(crate::ops_midi::harmony(s, None)?); }
            for b in &harm.as_ref().unwrap().bars { for x in &b.low { broken.push(format!("\"{line}\": {x} in bar {}", num(b.bar))); } }
        } else if scale_rule(&line.to_ascii_lowercase()) {
            rules.push(line.to_string());
            match &scale {
                None => broken.push(format!("\"{line}\": no scale set (togeda scale)")),
                Some(sc) => for x in list(notes.iter().filter(|h| h.role.as_deref() != Some("drums") && !in_scale(Some(sc), h.p)).collect()) { broken.push(format!("\"{line}\": {x} is outside {}", scale_name(sc))); },
            }
        } else if let Some((who, word, note)) = limit_rule(line) {
            let mut cs = note.chars();
            let name = cs.next().map(|c| c.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default();
            let Some(lim) = crate::ops_mix::pitch_of(&serde_json::Value::String(name)) else { continue };
            rules.push(line.to_string());
            let below = matches!(word.to_lowercase().as_str(), "below" | "under");
            let is = part(&who);
            for x in list(notes.iter().filter(|h| is(h) && if below { h.p >= lim } else { h.p <= lim }).collect()) { broken.push(format!("\"{line}\": {x}")); }
        } else if let Some((who, a, b)) = no_bars_rule(line) {
            rules.push(line.to_string());
            let is = part(&who);
            for x in list(notes.iter().filter(|h| is(h) && bar_of(h.s) >= a && bar_of(h.s) <= b).collect()) { broken.push(format!("\"{line}\": {x}")); }
        } else if let Some((max, who)) = max_rule(line) {
            rules.push(line.to_string());
            let is: Box<dyn Fn(&Hit) -> bool> = match &who { Some(w) => part(w), None => Box::new(|_| true) };
            let mut beats: Vec<(f64, usize)> = vec![];
            for h in &notes { if is(h) { let k = (h.s / PPQ).floor(); match beats.iter_mut().find(|x| x.0 == k) { Some(x) => x.1 += 1, None => beats.push((k, 1)) } } }
            for (k, n) in beats {
                if n as f64 > max {
                    let bb = bar_of(k * PPQ);
                    broken.push(format!("\"{line}\": {n} notes in bar {}, beat {}", num(bb), num(((k * PPQ - m.tick_of_bar(bb - 1.0)) / PPQ).floor() + 1.0)));
                }
            }
        }
    }
    Ok((rules, broken))
}

// ---------- the score plan ----------

struct PN { track: String, drums: bool, p: i64, v: i64, len: f64, bar: f64, sec: f64 }
fn last_bar(s: &Song) -> f64 { maxf(std::iter::once(1.0).chain(s.clips.iter().map(|c| bar_of_tick(s, c.end_tick - 1.0)))) }

/// score.ts checkPlan without a mix: (lines, broken).
pub fn check_plan(s: &Song, plan: &ScorePlan) -> Result<(Vec<String>, Vec<String>)> {
    let (mut lines, mut broken) = (vec![], vec![]);
    let m = map(s);
    let n = maxf([last_bar(s)].into_iter().chain(plan.chords.iter().map(|c| c.0)).chain(plan.energy.iter().map(|e| e.to.unwrap_or(e.from))));
    let bt = beat_ticks(s);
    let mut notes: Vec<PN> = vec![];
    let muted: std::collections::HashSet<&str> = s.clips.iter().filter(|c| c.mute).map(|c| c.id.as_str()).collect();
    for t in s.tracks.iter().filter(|x| x.midi && !x.mute) {
        let drums = t.role.as_deref() == Some("drums") || (piece_of_track(&t.name).is_some() && has(&t.name, &[KIT_WORDS, &["drum"]].concat()));
        for x in read_bars(s, &t.id, &format!("1-{}", num(n)))? {
            if x.off || muted.contains(x.clip.as_str()) { continue; }
            let tick = m.tick_of_bar(0.0) + x.at * bt;
            notes.push(PN { track: t.name.clone(), drums, p: x.p, v: x.v, len: x.length, bar: bar_of_tick(s, tick), sec: sec_of_tick(s, tick) });
        }
    }
    // 1. Chords.
    if !plan.chords.is_empty() {
        let mut off = vec![];
        let mut cnt = 0;
        let top = maxf(std::iter::once(0.0).chain(notes.iter().map(|x| x.bar)));
        let mut b = 1.0;
        while b <= top {
            let here: Vec<&PN> = notes.iter().filter(|x| x.bar == b && !x.drums).collect();
            if let (Some(want), false) = (chord_at_bar(plan, b), here.is_empty()) {
                cnt += 1;
                let cls = chord_classes(&want);
                let outside: Vec<&&PN> = here.iter().filter(|x| !cls.contains(&x.p.rem_euclid(12))).collect();
                if outside.len() as f64 > here.len() as f64 / 4.0 {
                    let names: Vec<String> = uniq(outside.iter().map(|x| format!("{} on {}", FLAT[x.p.rem_euclid(12) as usize], x.track))).into_iter().take(4).collect();
                    off.push(format!("bar {}: {} of {} notes off {} ({})", num(b), outside.len(), here.len(), want.name, names.join(", ")));
                }
            }
            b += 1.0;
        }
        lines.push(format!("chords: {} of {cnt} bars follow the plan", cnt - off.len()));
        broken.extend(off);
    }
    // 2. Cues.
    if !plan.cues.is_empty() {
        let mut med: Vec<(String, i64)> = vec![];
        for t in uniq(notes.iter().map(|x| x.track.clone())) { let mut v: Vec<i64> = notes.iter().filter(|x| x.track == t).map(|x| x.v).collect(); v.sort(); med.push((t, v.get(v.len() / 2).copied().unwrap_or(0))); }
        let md = |t: &str| med.iter().find(|x| x.0 == t).map_or(0, |x| x.1);
        let mut hit = 0;
        for c in &plan.cues {
            if notes.iter().any(|x| (x.sec - c.at).abs() <= 0.03 && x.v >= md(&x.track)) { hit += 1; continue; }
            let mut loud: Vec<&PN> = notes.iter().filter(|x| x.v >= md(&x.track)).collect();
            loud.sort_by(|a, b| (a.sec - c.at).abs().partial_cmp(&(b.sec - c.at).abs()).unwrap());
            let near = loud.first().map_or(String::new(), |x| format!("; nearest {} {} ms away", x.track, num(js_round((x.sec - c.at) * 1000.0))));
            broken.push(format!("cue {}s{} at {}: no hit{near}", num(c.at), c.label.as_ref().map_or(String::new(), |l| format!(" ({l})")), crate::ops_music::cue_bar(s, c.at)));
        }
        lines.push(format!("cues: {hit} of {} have a hit within 30 ms", plan.cues.len()));
    }
    // 3. Energy.
    if !plan.energy.is_empty() {
        let nb = n as usize;
        let mut bars = vec![0.0; nb];
        let bar_beats = s.sig.0 as f64;
        for x in &notes {
            if x.bar < 1.0 || x.bar > n { continue; }
            if has(&x.track, RISER) && x.len > bar_beats {
                let span = (x.len / bar_beats - 1e-6).ceil();
                let mut k = 0.0;
                while k < span && x.bar + k <= n { bars[(x.bar - 1.0 + k) as usize] += 2.5 * ((k + 1.0) / span) * (x.v as f64 / 127.0).powi(2); k += 1.0; }
                continue;
            }
            bars[(x.bar - 1.0) as usize] += note_energy(x.p, x.v, x.len, x.drums);
        }
        let secs = energy_sections(&plan.energy, nb);
        let midi = |a: f64, b: f64| mean(&bars[(a as usize - 1)..(b as usize).min(nb)]);
        lines.push("energy by section (MIDI scaled to the plan's top):".into());
        let top = maxf(secs.iter().map(|s| s.level));
        let most = maxf(secs.iter().map(|s| midi(s.from, s.to)).chain(std::iter::once(1e-9)));
        for sc in &secs {
            let e = midi(sc.from, sc.to);
            lines.push(format!("  {}: plan {}, MIDI {}", range(sc.from, sc.to), if sc.build { "build".into() } else { num(sc.level) }, num(r1((e / most) * top))));
            if sc.build && sc.to > sc.from {
                let (a, b) = (midi(sc.from, sc.from), midi(sc.to, sc.to));
                let riser = notes.iter().any(|x| has(&x.track, RISER) && x.bar <= sc.to && x.bar + x.len / bar_beats > sc.to - 1.0 + 0.5);
                if b <= a * 1.05 && !riser { broken.push(format!("bars {}-{}: the build doesn't climb (its last bar {} against its first {}) and has no riser", num(sc.from), num(sc.to), num(r1(b)), num(r1(a)))); }
            }
        }
        for i in 1..secs.len() {
            let (a, b) = (&secs[i - 1], &secs[i]);
            let want = b.level - a.level;
            if b.build || (want.abs() < 1.0 && !a.build) { continue; }
            let up = if a.build { true } else { want > 0.0 };
            let before = if a.build { midi(a.to, a.to) } else { midi(a.from, a.to) };
            let after = midi(b.from, b.to);
            let by = if want.abs() >= 2.0 || a.build { 0.05 } else { 0.0 };
            let ok = if up { after > before * (1.0 + by) } else { after < before * (1.0 - by) };
            if !ok { broken.push(format!("bar {}: the plan goes {} ({} → {}), the MIDI goes {} ({} → {})", num(b.from), if up { "up" } else { "down" }, if a.build { "build".into() } else { num(a.level) }, num(b.level), if after >= before { "up" } else { "down" }, num(r1(before)), num(r1(after)))); }
        }
        let peak: Vec<&EnergySection> = secs.iter().filter(|s| s.level == top && !s.build).collect();
        let mut sorted: Vec<&EnergySection> = secs.iter().collect();
        sorted.sort_by(|a, b| midi(b.from, b.to).partial_cmp(&midi(a.from, a.to)).unwrap());
        if let Some(full) = sorted.first() {
            if !peak.is_empty() && !peak.iter().any(|s| s.from == full.from) && midi(full.from, full.to) > maxf(peak.iter().map(|s| midi(s.from, s.to))) * 1.05 {
                broken.push(format!("the fullest section is bars {}-{}, not the one planned highest (bars {}, {})", num(full.from), num(full.to), peak.iter().map(|s| format!("{}-{}", num(s.from), num(s.to))).collect::<Vec<_>>().join(", "), num(top)));
            }
        }
    }
    Ok((lines, broken))
}

// ---------- parts ----------

struct PartNote { track: String, part: String, p: i64, v: i64, len: f64, bar: f64, pos: f64 }
fn part_of_track(name: &str, role: Option<&str>) -> Option<String> {
    let piece = piece_of_track(name);
    if role == Some("drums") || (piece.is_some() && has(name, KIT_WORDS)) {
        let l = name.to_lowercase();
        let drums_word = (l.starts_with("drums") && boundary_after(l.as_bytes(), 5)) || (l.starts_with("drum") && boundary_after(l.as_bytes(), 4));
        return Some(if drums_word { "drums".into() } else { piece.unwrap_or("drums").into() });
    }
    if role == Some("bass") || has(name, &["bass"]) { return Some("bass".into()); }
    if role == Some("lead") || has(name, &["lead", "melody", "bell", "hook", "vocal"]) { return Some("lead".into()); }
    if role == Some("pad") || has(name, &["pad", "string"]) { return Some("pad".into()); }
    if has(name, &["riser", "sweep", "fx", "cue"]) { return None; }
    Some("chords".into())
}
fn part_notes(s: &Song) -> Result<Vec<PartNote>> {
    let m = map(s);
    let bt = beat_ticks(s);
    let last = last_bar(s);
    let mut out = vec![];
    let muted: std::collections::HashSet<&str> = s.clips.iter().filter(|c| c.mute).map(|c| c.id.as_str()).collect();
    for t in s.tracks.iter().filter(|x| x.midi && !x.mute) {
        let Some(part) = part_of_track(&t.name, t.role.as_deref()) else { continue };
        for x in read_bars(s, &t.id, &format!("1-{}", num(last)))? {
            if x.off || muted.contains(x.clip.as_str()) { continue; }
            let tick = m.tick_of_bar(0.0) + x.at * bt;
            let bar = bar_of_tick(s, tick);
            let p = if part == "drums" { piece_of(x.p).to_string() } else { part.clone() };
            out.push(PartNote { track: t.name.clone(), part: p, p: x.p, v: x.v, len: x.length, bar, pos: (tick - m.tick_of_bar(bar - 1.0)) / bt });
        }
    }
    Ok(out)
}
const PARTS: [&str; 11] = ["kick", "snare", "clap", "hat", "openhat", "shaker", "crash", "bass", "chords", "pad", "lead"];
const PIECES: [&str; 12] = ["kick", "snare", "clap", "hat", "openhat", "shaker", "crash", "ride", "rim", "tom", "perc", "drums"];
fn density(ns: &[PartNote], a: f64, b: f64) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = vec![];
    let n = b - a + 1.0;
    for x in ns.iter().filter(|x| x.bar >= a && x.bar <= b) { match out.iter_mut().find(|y| y.0 == x.part) { Some(y) => y.1 += 1.0 / n, None => out.push((x.part.clone(), 1.0 / n)) } }
    for y in out.iter_mut() { y.1 = r1(y.1); }
    out
}
fn get(d: &[(String, f64)], k: &str) -> f64 { d.iter().find(|x| x.0 == k).map_or(0.0, |x| x.1) }
fn swing_of(ns: &[&PartNote]) -> Option<f64> {
    let mut d: Vec<f64> = ns.iter().map(|x| x.pos - x.pos.floor()).filter(|f| *f > 0.4 && *f < 0.75).map(|f| f - 0.5).collect();
    if d.len() < 8 { return None; }
    d.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Some(js_round(50.0 + d[d.len() / 2] * 100.0))
}
fn pn(p: Option<i64>) -> String { p.map_or("-".into(), |p| format!("{}{}", FLAT[p.rem_euclid(12) as usize], p.div_euclid(12) - 2)) }

struct Change { inn: Vec<String>, out: Vec<String>, crash: bool, step: f64, size: f64 }
fn change_at(ns: &[PartNote], b: f64, e: &[f64]) -> Change {
    let before = uniq(ns.iter().filter(|x| x.bar == b - 1.0).map(|x| x.part.clone()));
    let now = uniq(ns.iter().filter(|x| x.bar == b).map(|x| x.part.clone()));
    let inn: Vec<String> = now.iter().filter(|p| !before.contains(p)).cloned().collect();
    let out: Vec<String> = before.iter().filter(|p| !now.contains(p)).cloned().collect();
    let crash = ns.iter().any(|x| x.bar == b && x.part == "crash" && x.pos < 0.1);
    let at = |i: f64| if i >= 0.0 { e.get(i as usize).copied().unwrap_or(0.0) } else { 0.0 };
    let step = at(b - 1.0) - at(b - 2.0);
    let size = (inn.len() + out.len()) as f64 + if crash { 1.0 } else { 0.0 } + step.abs() / 1e-9f64.max(maxf(e.iter().copied())) * 4.0;
    Change { inn, out, crash, step, size }
}

/// score.ts checkParts: (lines, broken).
pub fn check_parts(s: &Song, plan: &ScorePlan, reference: Option<&Song>, repeats: Option<f64>) -> Result<(Vec<String>, Vec<String>)> {
    let (mut lines, mut broken) = (vec![], vec![]);
    let ns = part_notes(s)?;
    let n = maxf(std::iter::once(1.0).chain(ns.iter().map(|x| x.bar)));
    let rs = match reference { Some(r) => Some(part_notes(r)?), None => None };
    let secs = if plan.energy.is_empty() { vec![EnergySection { from: 1.0, to: n, level: 5.0, build: false }] } else { energy_sections(&plan.energy, n as usize) };
    lines.push(format!("notes a bar by section{}:", if rs.is_some() { " (yours / the reference's)" } else { "" }));
    let mut flat: Vec<(String, Vec<f64>)> = vec![];
    for sc in &secs {
        let d = density(&ns, sc.from, sc.to);
        let rd = rs.as_ref().map(|r| density(r, sc.from, sc.to));
        let parts: Vec<&str> = PARTS.iter().copied().filter(|p| get(&d, p) != 0.0 || rd.as_ref().is_some_and(|r| get(r, p) != 0.0)).collect();
        let txt = parts.iter().map(|p| format!("{p} {}{}", num(get(&d, p)), rd.as_ref().map_or(String::new(), |r| format!("/{}", num(get(r, p)))))).collect::<Vec<_>>().join(", ");
        lines.push(format!("  {} ({}): {}", range(sc.from, sc.to), if sc.build { "build".into() } else { num(sc.level) }, if txt.is_empty() { "nothing".into() } else { txt }));
        for p in &parts {
            if let Some(r) = &rd { if get(r, p) >= 1.0 && get(&d, p) < get(r, p) * 0.6 { broken.push(format!("{}: {p} plays {} a bar, the reference {}", range(sc.from, sc.to), num(get(&d, p)), num(get(r, p)))); } }
            if !sc.build { match flat.iter_mut().find(|x| x.0 == *p) { Some(x) => x.1.push(get(&d, p)), None => flat.push((p.to_string(), vec![get(&d, p)])) } }
        }
    }
    if rs.is_none() && secs.len() > 2 {
        let lv: Vec<f64> = secs.iter().filter(|s| !s.build).map(|s| s.level).collect();
        for (p, v) in &flat {
            if v.len() == lv.len() && v.iter().all(|x| *x > 0.0) && maxf(lv.iter().copied()) - minf(lv.iter().copied()) >= 4.0 && maxf(v.iter().copied()) <= minf(v.iter().copied()) * 1.15 && ["kick", "hat", "bass", "lead"].contains(&p.as_str()) {
                broken.push(format!("{p} plays about {} a bar in every section, whatever its energy", num(v[0])));
            }
        }
    }
    fn drums(v: &[PartNote]) -> Vec<&PartNote> { v.iter().filter(|x| PIECES.contains(&x.part.as_str())).collect() }
    let sw = swing_of(&drums(&ns));
    let rsw = rs.as_ref().and_then(|r| swing_of(&drums(r)));
    let o = |x: Option<f64>| x.map_or("-".into(), num);
    if sw.is_some() || rsw.is_some() { lines.push(format!("swing: {}%{}", o(sw), if rs.is_some() { format!(" (reference {}%)", o(rsw)) } else { String::new() })); }
    if let (Some(a), Some(b)) = (sw, rsw) { if (a - b).abs() >= 5.0 { broken.push(format!("swing {}%, the reference {}%", num(a), num(b))); } }
    let register = |v: &[PartNote]| {
        let pitched: Vec<i64> = v.iter().filter(|x| ["chords", "pad", "lead"].contains(&x.part.as_str())).map(|x| x.p).collect();
        let mid = |part: &str| { let mut q: Vec<i64> = v.iter().filter(|x| x.part == part).map(|x| x.p).collect(); q.sort(); q.get(q.len() / 2).copied() };
        let mut best = 0;
        for lo in 24..108 { best = best.max(pitched.iter().filter(|p| **p >= lo && **p < lo + 12).count()); }
        (mid("pad"), mid("chords"), mid("lead"), if pitched.is_empty() { 0.0 } else { best as f64 / pitched.len() as f64 })
    };
    let reg = register(&ns);
    let rreg = rs.as_ref().map(|r| register(r));
    lines.push(format!("register: pad {}, chords {}, lead {}; {}% of the pitched notes in one octave{}", pn(reg.0), pn(reg.1), pn(reg.2), num(js_round(reg.3 * 100.0)),
        rreg.map_or(String::new(), |r| format!(" (reference {}, {}, {}; {}%)", pn(r.0), pn(r.1), pn(r.2), num(js_round(r.3 * 100.0))))));
    if reg.3 > 0.7 && rreg.is_none_or(|r| r.3 < reg.3 - 0.1) { broken.push(format!("{}% of the pitched notes sit in one octave", num(js_round(reg.3 * 100.0)))); }
    // Exact repeats.
    let max = repeats.unwrap_or(8.0);
    let mut reps: Vec<(String, f64, f64)> = vec![];
    for t in uniq(ns.iter().map(|x| x.track.clone())) {
        let mut prints: Vec<(f64, String)> = vec![];
        for x in ns.iter().filter(|y| y.track == t) {
            let add = format!("{}@{}:{};", x.p, num(js_round(x.pos * 48.0)), x.v);
            match prints.iter_mut().find(|y| y.0 == x.bar) { Some(y) => y.1 += &add, None => prints.push((x.bar, add)) }
        }
        prints.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let mut i = 0;
        while i < prints.len() {
            let mut j = i;
            while j + 1 < prints.len() && prints[j + 1].0 == prints[j].0 + 1.0 && prints[j + 1].1 == prints[i].1 { j += 1; }
            if prints[j].0 - prints[i].0 + 1.0 >= max { reps.push((t.clone(), prints[i].0, prints[j].0)); }
            i = j + 1;
        }
    }
    reps.sort_by(|a, b| (b.2 - b.1).partial_cmp(&(a.2 - a.1)).unwrap());
    for r in reps.iter().take(8) { broken.push(format!("{} plays bars {}-{} exactly the same ({} bars)", r.0, num(r.1), num(r.2), num(r.2 - r.1 + 1.0))); }
    // At each bar the plan marks.
    let mut e = vec![0.0; n as usize];
    for x in &ns { if x.bar >= 1.0 && x.bar <= n { e[(x.bar - 1.0) as usize] += note_energy(x.p, x.v, x.len, PIECES.contains(&x.part.as_str())); } }
    let mut marks: Vec<f64> = vec![];
    for x in &plan.energy { for b in std::iter::once(x.from).chain(x.to.filter(|t| *t != 0.0).map(|t| t + 1.0)) { if b > 1.0 && b <= n && !marks.contains(&b) { marks.push(b); } } }
    marks.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let emax = maxf(e.iter().copied());
    for &b in &marks {
        let c = change_at(&ns, b, &e);
        let parts: Vec<String> = [if c.inn.is_empty() { String::new() } else { format!("in {}", c.inn.join(", ")) }, if c.out.is_empty() { String::new() } else { format!("out {}", c.out.join(", ")) },
            if c.crash { "a crash".into() } else { String::new() }, format!("energy {}{}", if c.step >= 0.0 { "+" } else { "" }, num(r1(c.step)))].into_iter().filter(|x| !x.is_empty()).collect();
        lines.push(format!("  bar {}: {}", num(b), parts.join(", ")));
        if c.inn.is_empty() && c.out.is_empty() && !c.crash && c.step.abs() < emax * 0.1 { broken.push(format!("bar {}: nothing happens where the plan changes (no part in or out, no crash, energy the same)", num(b))); }
    }
    if !marks.is_empty() { let at = lines.len() - marks.len(); lines.insert(at, "at the plan's changes:".into()); }
    if secs.len() > 1 {
        let (mut want, mut rise) = (secs[1].from, f64::NEG_INFINITY);
        for i in 1..secs.len() { let d = secs[i].level - secs[i - 1].level; if !secs[i].build && d > rise { rise = d; want = secs[i].from; } }
        let (mut big, mut size) = (2.0, -1.0);
        let mut b = 2.0;
        while b <= n { let c = change_at(&ns, b, &e); if c.size > size { size = c.size; big = b; } b += 1.0; }
        lines.push(format!("the biggest change is at bar {}; the plan rises most at bar {}", num(big), num(want)));
        if (big - want).abs() >= 1.0 && change_at(&ns, want, &e).size < size * 0.8 { broken.push(format!("the biggest change lands at bar {}, not at bar {} where the plan rises most", num(big), num(want))); }
    }
    Ok((lines, broken))
}

/// The harmony summary line ("notes together: …") and the per-bar JSON rows.
pub fn together(sg: &Song) -> Result<(Vec<String>, crate::json::J)> {
    use crate::json::*;
    let hm = crate::ops_midi::harmony(sg, None)?;
    let rows = arr(hm.bars.iter().map(|b| obj(vec![("bar", n(b.bar)), ("rough", n(b.rough)), ("periodicity", n(b.periodicity)), ("low", arr(b.low.iter().map(|x| J::Str(x.clone())).collect()))])).collect());
    if !hm.bars.iter().any(|b| b.rough > 0.0) { return Ok((vec![], rows)); }
    let mut rough: Vec<_> = hm.bars.iter().filter(|b| b.rough > 0.0).collect();
    rough.sort_by(|x, y| y.rough.partial_cmp(&x.rough).unwrap());
    let mut all: Vec<f64> = hm.bars.iter().map(|b| b.rough).collect();
    all.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let lows: Vec<_> = hm.bars.iter().filter(|b| !b.low.is_empty()).collect();
    let low = if lows.is_empty() { String::new() } else { format!("; close low voicings in bars {}{} (togeda harmony shows the notes)", lows.iter().take(10).map(|b| num(b.bar)).collect::<Vec<_>>().join(", "), if lows.len() > 10 { " …" } else { "" }) };
    Ok((vec![format!("notes together: roughest bars {}; median {}{low}", rough.iter().take(3).map(|b| format!("{} ({})", num(b.bar), num(b.rough))).collect::<Vec<_>>().join(", "), num(all[all.len() / 2]))], rows))
}
