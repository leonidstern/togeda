//! web/generative's pattern sources and helpers (index.ts, groove.ts, lean.ts, saved.ts, score.ts): the drummers'
//! takes and the parts saved by hand as patterns to place, their feel laid on other notes, chords voiced, and drum
//! notes routed onto a project's own one-sound drum tracks. Material played by people only; no generators.
use crate::gen::{data_dir, saved_patterns, NoteIn};
use crate::plan::{chord_classes, Harm};
use crate::util::js_round;
use anyhow::{bail, Result};
use serde_json::Value;

fn pc(n: i64) -> i64 { n.rem_euclid(12) }
fn r3(x: f64) -> f64 { js_round(x * 1000.0) / 1000.0 }
fn read_json(p: &std::path::Path) -> Option<Value> { std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()) }

/// A pattern as its source keeps it (common.ts Pattern), with the source it came from.
#[derive(Clone, Debug)]
pub struct Pattern(pub Value);
impl Pattern {
    pub fn str(&self, k: &str) -> Option<&str> { self.0.get(k).and_then(Value::as_str) }
    pub fn name(&self) -> &str { self.str("name").unwrap_or("") }
    pub fn source(&self) -> &str { self.str("source").unwrap_or("") }
    pub fn kind(&self) -> &str { self.str("kind").unwrap_or("drums") }
    pub fn bars(&self) -> f64 { self.0.get("bars").and_then(Value::as_f64).unwrap_or(1.0) }
    pub fn fill(&self) -> bool { self.0.get("fill").and_then(Value::as_bool).unwrap_or(false) }
    pub fn credit(&self) -> Option<&str> { self.str("credit").filter(|c| !c.is_empty()) }
    pub fn file(&self) -> Option<&str> { self.str("file") }
    /// Notes kept inside: [pitch, beat, length, velocity].
    pub fn notes(&self) -> Option<Vec<(i64, f64, f64, f64)>> {
        self.0.get("notes").and_then(Value::as_array).map(|l| l.iter().filter_map(|n| { let a = n.as_array()?; Some((a.first()?.as_f64()? as i64, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?, a.get(3)?.as_f64()?)) }).collect())
    }
    fn loop_(&self) -> Option<(f64, f64)> { let l = self.0.get("loop")?; Some((l.get("bars")?.as_f64()?, l.get("at")?.as_f64()?)) }
}

/// groove.ts groovePatterns: the indexed drummers' takes (groove-midi, then e-gmd).
pub fn groove_patterns() -> Vec<Pattern> {
    ["groove-midi", "e-gmd"].iter().flat_map(|id| {
        let l = read_json(&data_dir().join(format!("{id}.json"))).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        l.into_iter().map(move |mut p| { if let Value::Object(m) = &mut p { m.insert("source".into(), Value::from(*id)); } Pattern(p) })
    }).collect()
}
fn lean_patterns() -> Vec<Pattern> { read_json(&data_dir().join("lean.json")).and_then(|v| v.as_array().cloned()).unwrap_or_default().into_iter().map(Pattern).collect() }
fn saved() -> Vec<Pattern> { saved_patterns().into_iter().map(Pattern).collect() }
/// index.ts allPatterns: every pattern the sources on this computer offer (lean, saved, groove-midi, e-gmd).
pub fn all_patterns() -> Vec<Pattern> {
    let g = groove_patterns();
    let mut out = lean_patterns();
    out.extend(saved());
    out.extend(g.iter().filter(|p| p.source() == "groove-midi").cloned());
    out.extend(g.iter().filter(|p| p.source() == "e-gmd").cloned());
    out
}
fn saved_pattern(name: &str) -> Option<Pattern> { let l = name.to_lowercase(); saved().into_iter().find(|p| p.name().to_lowercase() == l) }

/// Roland TD-11 (the sets' kit) to General MIDI.
fn td11(p: i64) -> i64 { match p { 22 => 42, 26 => 46, 40 => 38, 58 => 41, 59 => 51, 55 | 57 | 52 => 49, 53 => 51, 47 => 45, 50 => 48, 43 => 41, x => x } }
fn take_notes(p: &Pattern) -> Result<Vec<crate::midi::SmfNote>> {
    let Some(f) = p.file() else { return Ok(vec![]) };
    let b = std::fs::read(f).map_err(|e| anyhow::anyhow!("{f}: {e}"))?;
    Ok(crate::midi::read_smf(&b)?.into_iter().flat_map(|t| t.notes).collect())
}
/// groove.ts grooveNotes: a take as General MIDI drum notes, `bars` bars from bar `from` (1-based), in beats.
fn groove_notes(p: &Pattern, bars: f64, from: f64) -> Result<Vec<NoteIn>> {
    let (s, e) = ((from - 1.0) * 4.0, (from - 1.0) * 4.0 + bars * 4.0);
    Ok(take_notes(p)?.into_iter().filter(|x| x.t >= s && x.t < e).map(|x| NoteIn { pitch: td11(x.p), at: r3(x.t - s), length: x.d.clamp(0.05, 0.5), velocity: x.v as f64 }).collect())
}

/// saved.ts savedNotes: played again from its start; a pitched part moves each bar to the chord there.
fn saved_notes(p: &Pattern, bars: f64, chord_at: Option<&dyn Fn(f64) -> Option<Harm>>) -> Vec<NoteIn> {
    let roots: Vec<Option<i64>> = p.0.get("roots").and_then(Value::as_array).map(|l| l.iter().map(|x| x.as_i64()).collect()).unwrap_or_default();
    let has_roots = p.0.get("roots").is_some();
    let (pb, notes) = (p.bars(), p.notes().unwrap_or_default());
    let mut out = vec![];
    let mut b = 0.0;
    while b < bars {
        for &(pitch, at, length, velocity) in &notes {
            if b * 4.0 + at >= bars * 4.0 { continue; }
            let bar = (at / 4.0).floor();
            let was = if has_roots { roots.get(bar as usize).copied().flatten() } else { None };
            let h = chord_at.and_then(|f| f(b + bar));
            let mv = match (was, &h) { (Some(w), Some(h)) => (((h.root - w) % 12) + 18) % 12 - 6, _ => 0 };
            let mut q = pitch + mv;
            if let Some(h) = &h { if mv != 0 { let cls = chord_classes(h); if !cls.contains(&pc(q)) { if let Some(d) = [-1, 1].into_iter().find(|x| cls.contains(&pc(q + x))) { q += d; } } } }
            out.push(NoteIn { pitch: q, at: b * 4.0 + at, length, velocity });
        }
        b += pb;
    }
    out
}

/// common.ts fitTime: notes written in 4/4 16ths, fitted to another bar length (beats) and grid (steps).
pub fn fit_time(notes: Vec<NoteIn>, bars: f64, beats: f64, steps: f64) -> Vec<NoteIn> {
    if beats == 4.0 && steps == 16.0 { return notes; }
    let spb = steps / beats;
    let mut out = vec![];
    let mut place = |n: &NoteIn, b: f64, pos: f64| {
        let q = if spb == 4.0 { pos } else { js_round(pos * spb) / spb };
        if q < beats - 1e-6 && b < bars { out.push(NoteIn { at: r3(b * beats + q), length: n.length.min(beats), ..n.clone() }); }
    };
    for n in &notes {
        let b = (n.at / 4.0 + 1e-9).floor();
        let pos = n.at - b * 4.0;
        place(n, b, pos);
        let mut extra = 4.0;
        while extra < beats { place(n, b, pos + extra); extra += 4.0; }
    }
    out.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap());
    out
}

pub struct Place<'a> { pub bars: f64, pub chord_at: Option<&'a dyn Fn(f64) -> Option<Harm>>, pub time: Option<(f64, f64)>, pub from: Option<f64>, pub looped: bool, pub feel: Option<String>, pub amount: Option<f64> }
/// index.ts makeNotes: a pattern's notes and the credits they need.
pub fn make_notes(p: &Pattern, o: &Place) -> Result<(Vec<NoteIn>, Vec<String>)> {
    let mut credits: Vec<String> = p.credit().map(|c| vec![format!("{}: {c}", p.name())]).unwrap_or_default();
    let mut notes: Vec<NoteIn>;
    if p.source() == "saved" {
        notes = saved_notes(p, o.bars, o.chord_at);
    } else if let Some(kept) = p.notes() {
        notes = vec![];
        let mut b = 0.0;
        while b < o.bars { for &(pitch, at, length, velocity) in &kept { if b * 4.0 + at < o.bars * 4.0 { notes.push(NoteIn { pitch, at: b * 4.0 + at, length, velocity }); } } b += p.bars(); }
    } else if p.file().is_some() && o.looped {
        let Some((lb, lat)) = p.loop_() else { bail!("{} has no repeating loop (a fill, or played freely); place it whole", p.name()) };
        let unit = groove_notes(p, lb, lat)?;
        notes = vec![];
        let mut b = 0.0;
        while b < o.bars { for x in &unit { if b * 4.0 + x.at < o.bars * 4.0 { notes.push(NoteIn { at: b * 4.0 + x.at, ..x.clone() }); } } b += lb; }
    } else if p.file().is_some() { notes = groove_notes(p, o.bars, o.from.unwrap_or(1.0))?; }
    else { bail!("{}: no notes", p.name()); }
    if let Some((beats, steps)) = o.time { notes = fit_time(notes, o.bars, beats, steps); }
    if let Some(f) = o.feel.as_deref().filter(|f| !f.is_empty()) { let r = with_feel(&notes, f, o.amount, None)?; notes = r.0; credits.extend(r.1); }
    Ok((notes, credits))
}

/// The piece a feel is read for (index.ts FeelPiece).
fn piece_feel(piece: &str) -> Option<&'static str> {
    match piece { "kick" => Some("kick"), "snare" | "clap" | "rim" => Some("snare"), "hat" | "openhat" | "ride" | "shaker" => Some("hat"), _ => None }
}
pub struct Feel { offset: [f64; 16], velocity: [f64; 16], notes: usize }
/// groove.ts feelFrom: per 16th, the median timing and the loudness against the mean, re-centred.
fn feel_from(notes: &[(i64, f64, f64)], piece: Option<&dyn Fn(i64) -> bool>) -> Feel {
    let mut off: Vec<Vec<f64>> = vec![vec![]; 16];
    let mut vel: Vec<Vec<f64>> = vec![vec![]; 16];
    let mut n = 0;
    for &(p, at, v) in notes {
        if piece.is_some_and(|f| !f(p)) { continue; }
        let s = js_round(at * 4.0);
        let slot = s.rem_euclid(16.0) as usize;
        off[slot].push(at - s / 4.0);
        vel[slot].push(v);
        n += 1;
    }
    let median = |v: &Vec<f64>| { if v.is_empty() { 0.0 } else { let mut s = v.clone(); s.sort_by(|a, b| a.partial_cmp(b).unwrap()); s[s.len() / 2] } };
    let all: Vec<f64> = vel.iter().flatten().copied().collect();
    let mean = if all.is_empty() { 100.0 } else { all.iter().sum::<f64>() / all.len() as f64 };
    let offset: Vec<f64> = off.iter().map(median).collect();
    let centre = off.iter().enumerate().map(|(i, v)| v.len() as f64 * offset[i]).sum::<f64>() / (n.max(1) as f64);
    let mut f = Feel { offset: [0.0; 16], velocity: [1.0; 16], notes: n };
    for i in 0..16 {
        f.offset[i] = if off[i].is_empty() { 0.0 } else { r3(offset[i] - centre) };
        f.velocity[i] = if vel[i].is_empty() { 1.0 } else { js_round(vel[i].iter().sum::<f64>() / vel[i].len() as f64 / mean * 100.0) / 100.0 };
    }
    f
}
/// groove.ts applyFeel (one note).
fn apply_feel(x: &NoteIn, f: &Feel, amount: f64) -> NoteIn {
    let s = js_round(x.at * 4.0);
    if (x.at * 4.0 - s).abs() > 0.3 { return x.clone(); }
    let slot = s.rem_euclid(16.0) as usize;
    NoteIn { at: (x.at + f.offset[slot] * amount).max(0.0), velocity: js_round(x.velocity * (1.0 + (f.velocity[slot] - 1.0) * amount)).clamp(1.0, 127.0), ..x.clone() }
}
/// index.ts withFeel: a take's (or saved part's) feel laid on notes; (notes, credits, the take's name).
pub fn with_feel(notes: &[NoteIn], take: &str, amount: Option<f64>, as_: Option<&str>) -> Result<(Vec<NoteIn>, Vec<String>, String)> {
    let want = take.to_lowercase();
    let p = match saved_pattern(take) {
        Some(p) => p,
        None => match all_patterns().into_iter().find(|x| x.name().to_lowercase() == want) {
            Some(p) => p,
            None => {
                let g = groove_patterns();
                match g.iter().find(|x| !x.fill() && (x.str("style") == Some(want.as_str()) || x.0.get("tags").and_then(Value::as_array).is_some_and(|t| t.iter().filter_map(Value::as_str).any(|t| t.to_lowercase().contains(&want))))) {
                    Some(p) => p.clone(),
                    None => bail!("no take, saved part or style \"{take}\"{}", if g.is_empty() { " (togeda patterns fill groove-midi for the drummers)" } else { "" }),
                }
            }
        },
    };
    let source: Vec<(i64, f64, f64)> = match p.notes() { Some(n) => n.into_iter().map(|(pi, at, _, v)| (pi, at, v)).collect(), None if p.file().is_some() => take_notes(&p)?.into_iter().map(|x| (td11(x.p), x.t, x.v as f64)).collect(), None => vec![] };
    let amount = amount.unwrap_or(1.0);
    let mut cache: Vec<(&str, Feel)> = vec![];
    let gm = notes.iter().any(|n| [35, 36, 38, 40, 42, 44, 46].contains(&n.pitch)) && { let mut s: Vec<i64> = notes.iter().map(|n| n.pitch).collect(); s.sort(); s.dedup(); s.len() > 1 };
    let mut out = vec![];
    for n in notes {
        let piece: &str = match as_ { Some(a) => a, None => if gm { piece_feel(crate::check::piece_of(n.pitch)).unwrap_or("all") } else { "all" } };
        if !cache.iter().any(|c| c.0 == piece) {
            let f = if piece == "all" { feel_from(&source, None) } else { let inp = |q: i64| piece_feel(crate::check::piece_of(q)) == Some(piece); let f = feel_from(&source, Some(&inp)); if f.notes > 0 { f } else { feel_from(&source, None) } };
            cache.push((piece, f));
        }
        out.push(apply_feel(n, &cache.iter().find(|c| c.0 == piece).unwrap().1, amount));
    }
    Ok((out, p.credit().map(|c| vec![format!("feel of {}: {c}", p.name())]).unwrap_or_default(), p.name().to_string()))
}

/// score.ts voicing: a chord in close position near `center`, at most `max` tones, the inversion moving least from `prev`.
pub fn voicing(h: &Harm, center: i64, max: usize, prev: Option<&[i64]>) -> Vec<i64> {
    let mut ts: Vec<i64> = vec![];
    for t in &h.tones { let x = pc(*t); if !ts.contains(&x) { ts.push(x); } }
    while ts.len() > max && ts.contains(&7) && ts.len() > 3 { ts.retain(|t| *t != 7); }
    while ts.len() > max && ts.contains(&0) { ts.retain(|t| *t != 0); }
    ts.truncate(max);
    ts.sort();
    let pcs: Vec<i64> = ts.iter().map(|t| pc(h.root + t)).collect();
    let (mut best, mut score): (Vec<i64>, f64) = (vec![], f64::INFINITY);
    for inv in 0..pcs.len() {
        for low in [-1i64, 0, 1] {
            let order: Vec<i64> = pcs[inv..].iter().chain(pcs[..inv].iter()).copied().collect();
            let mut p = center - 6 + low * 12 + pc(order[0] - (center - 6));
            let mut out = vec![p];
            for x in &order[1..] { let d = pc(x - p); p += if d == 0 { 12 } else { d }; out.push(p); }
            if out[0] < 40 || *out.last().unwrap() > 88 { continue; }
            let mid = (out[0] + out[out.len() - 1]) as f64 / 2.0;
            let s = match prev.filter(|p| !p.is_empty()) {
                Some(pr) => out.iter().map(|q| pr.iter().map(|r| (r - q).abs()).min().unwrap() as f64).sum::<f64>() + (mid - center as f64).abs() * 0.3,
                None => (mid - center as f64).abs(),
            };
            if s < score { score = s; best = out; }
        }
    }
    best
}
/// score.ts bassPitch: the chord's bass note low (E1 to D#2).
pub fn bass_pitch(bass: i64) -> i64 { 40 + pc(bass - 4) }

/// A kit's drum notes per track, in the order the tracks were first played (score.ts routeDrums).
pub struct Routed { pub by_track: Vec<(String, Vec<NoteIn>)>, pub moved: Vec<String>, pub dropped: Vec<String> }
pub fn route_drums(notes: &[NoteIn], kit: &[(String, String, i64)]) -> Routed {
    let stand_in = |p: &str| -> &'static [&'static str] { match p { "clap" => &["snare"], "snare" => &["clap"], "rim" => &["snare", "clap"], "openhat" => &["hat"], "ride" => &["hat"], "tom" => &["snare"], "shaker" => &["hat"], "perc" => &["rim", "snare"], _ => &[] } };
    let find = |p: &str| kit.iter().find(|k| k.0 == p);
    let mut r = Routed { by_track: vec![], moved: vec![], dropped: vec![] };
    let add = |l: &mut Vec<String>, s: String| if !l.contains(&s) { l.push(s) };
    for n in notes {
        let piece = crate::check::piece_of(n.pitch);
        let shown = if piece == "tom" { "toms" } else { piece };
        let mut to = find(piece);
        if to.is_none() { if let Some(s) = stand_in(piece).iter().find(|x| find(x).is_some()) { to = find(s); add(&mut r.moved, format!("{shown} on {}", to.unwrap().1)); } }
        let Some(to) = to else { add(&mut r.dropped, shown.to_string()); continue };
        let v = if piece == "tom" { js_round(n.velocity * 0.85).clamp(1.0, 127.0) } else { n.velocity };
        let nn = NoteIn { pitch: to.2, velocity: v, ..n.clone() };
        match r.by_track.iter_mut().find(|x| x.0 == to.1) { Some(x) => x.1.push(nn), None => r.by_track.push((to.1.clone(), vec![nn])) }
    }
    r
}

/// generative/index.ts leanKey: a lean loop's first bar as rows, from its notes.
fn lean_key(p: &Pattern) -> Option<String> {
    let notes = p.notes()?;
    let mut rows = [[b'.'; 16], [b'.'; 16], [b'.'; 16]];
    for (pitch, at, _, v) in notes {
        if at >= 4.0 || v < 40.0 { continue; }
        let r = if pitch == 36 || pitch == 35 { 0 } else if [37, 38, 39, 40].contains(&pitch) { 1 } else if [42, 44, 46, 51, 53].contains(&pitch) { 2 } else { continue };
        rows[r][(js_round(at * 4.0) as i64).rem_euclid(16) as usize] = b'x';
    }
    Some(rows.iter().map(|r| String::from_utf8_lossy(r).to_string()).collect::<Vec<_>>().join("|"))
}
/// generative/index.ts nearestLoop: the drummer loop whose first bar is closest to these three rows (kick, snare, hats).
pub fn nearest_loop(rows: [&str; 3]) -> Option<(Pattern, f64)> {
    let mut best: Option<(Pattern, f64)> = None;
    for p in all_patterns().into_iter().filter(|p| (p.0.get("loop").is_some_and(|l| !l.is_null()) || (p.source() == "lean" && !p.fill())) && p.kind() == "drums") {
        let key = p.0.get("loop").and_then(|l| l.get("key")).and_then(Value::as_str).map(str::to_string).or_else(|| lean_key(&p));
        let Some(key) = key.filter(|k| !k.is_empty()) else { continue };
        let first = key.split('/').next().unwrap_or("");
        let bar: Vec<&str> = first.split('|').collect();
        let mut d = 0.0;
        for k in 0..3 { for i in 0..16 {
            let a = bar.get(k).and_then(|b| b.chars().nth(i)) == Some('x');
            let b = rows[k].chars().nth(i).is_none_or(|c| c != '.');
            if a != b { d += if k < 2 { 2.0 } else { 1.0 }; }
        } }
        if best.as_ref().is_none_or(|b| d < b.1) { best = Some((p, d)); }
    }
    best
}
