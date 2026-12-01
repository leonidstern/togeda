//! web/generative, what agents still call: the seeded random numbers and `vary` (vary.ts).
use crate::util::js_round;

/// JS ToUint32.
pub fn to_u32(x: f64) -> u32 { if !x.is_finite() { 0 } else { x.trunc().rem_euclid(4294967296.0) as u32 } }
/// common.ts seeded: a linear congruential generator in JS doubles (the product rounds past 2^53 as it does there).
pub fn seeded(seed: f64) -> impl FnMut() -> f64 {
    let mut x = match to_u32(seed) { 0 => 1, v => v };
    move || { x = to_u32(x as f64 * 1103515245.0 + 12345.0); x as f64 / 4294967296.0 }
}

#[derive(Clone, Debug)]
pub struct NoteIn { pub pitch: i64, pub at: f64, pub length: f64, pub velocity: f64 }
#[derive(Default)]
pub struct Vary { pub busier: Option<f64>, pub sparser: Option<f64>, pub ghosts: Option<f64>, pub accents: Option<String>, pub rotate: Option<f64>, pub swing: Option<f64>, pub bar: Option<f64>, pub seed: Option<f64> }
fn clamp_v(v: f64) -> f64 { js_round(v).clamp(1.0, 127.0) }
fn truthy(v: Option<f64>) -> Option<f64> { v.filter(|x| *x != 0.0 && !x.is_nan()) }
fn step4(at: f64) -> i64 { js_round(at * 4.0) as i64 }

/// vary.ts vary.
pub fn vary(notes: &[NoteIn], v: &Vary, bars: f64) -> Vec<NoteIn> {
    let mut rand = seeded(v.seed.unwrap_or(1.0) * 131.0 + 5.0);
    let in_bar = |n: &NoteIn| v.bar.is_none_or(|b| (n.at / 4.0).floor() == b - 1.0);
    let mut out: Vec<NoteIn> = notes.to_vec();
    if let Some(r) = truthy(v.rotate) {
        for n in out.iter_mut() { if in_bar(n) { let b = (n.at / 4.0).floor(); n.at = b * 4.0 + ((((n.at - b * 4.0) + r / 4.0) % 4.0) + 4.0) % 4.0; } }
    }
    if let Some(sp) = truthy(v.sparser) { out.retain(|n| !in_bar(n) || (n.at - js_round(n.at)).abs() < 0.01 || rand() >= sp); }
    if let Some(bu) = truthy(v.busier) {
        let mut taken: Vec<(i64, i64)> = out.iter().map(|n| (n.pitch, step4(n.at))).collect();
        let mut add = vec![];
        for n in &out {
            if in_bar(n) && rand() < bu {
                let s = step4(n.at) + 1;
                if (s as f64) < bars * 16.0 && !taken.contains(&(n.pitch, s)) { taken.push((n.pitch, s)); add.push(NoteIn { at: s as f64 / 4.0, velocity: clamp_v(n.velocity * 0.8), ..n.clone() }); }
            }
        }
        out.extend(add);
    }
    if let Some(gh) = truthy(v.ghosts) {
        let mut pitches: Vec<i64> = vec![];
        for n in &out { if !pitches.contains(&n.pitch) { pitches.push(n.pitch); } }
        let snare = |p: i64| [37, 38, 39, 40].contains(&p) || (pitches.len() == 1 && ![36, 35, 42, 44, 46, 49, 51].contains(&p));
        let mut taken: Vec<i64> = out.iter().map(|n| step4(n.at)).collect();
        let mut add = vec![];
        for n in &out {
            if !in_bar(n) || !snare(n.pitch) || n.velocity < 50.0 || rand() >= gh { continue; }
            let s = step4(n.at);
            let Some(to) = [s - 1, s + 1].into_iter().find(|x| *x >= 0 && (*x as f64) < bars * 16.0 && !taken.contains(x)) else { continue };
            taken.push(to);
            add.push(NoteIn { at: to as f64 / 4.0, velocity: 35.0, length: 0.1, ..n.clone() });
        }
        out.extend(add);
    }
    let acc = v.accents.as_deref().filter(|x| !x.is_empty());
    let (mut accent_at, mut soft_at) = (match acc { Some("beats") => 0, Some("offbeats") => 2, _ => 1 }, -1i64);
    if acc == Some("shift") {
        let (mut sum, mut cnt) = ([0.0; 4], [0; 4]);
        for n in out.iter().filter(|n| in_bar(n)) { let s = step4(n.at).rem_euclid(4) as usize; sum[s] += n.velocity; cnt[s] += 1; }
        let used: Vec<usize> = (0..4).filter(|k| cnt[*k] > 0).collect();
        if used.len() > 1 {
            let soft = used.iter().fold(used[0], |a, &k| if sum[k] / cnt[k] as f64 > sum[a] / cnt[a] as f64 { k } else { a });
            let i = used.iter().position(|x| *x == soft).unwrap();
            soft_at = soft as i64; accent_at = used[(i + 1) % used.len()] as i64;
        }
    }
    if acc.is_some() {
        for n in out.iter_mut().filter(|n| in_bar(n)) { let s = step4(n.at).rem_euclid(4); n.velocity = clamp_v(n.velocity * if s == accent_at { 1.25 } else if s == soft_at { 0.75 } else { 0.85 }); }
    }
    if let Some(sw) = truthy(v.swing).filter(|x| *x != 0.5) {
        for n in out.iter_mut().filter(|n| in_bar(n)) {
            let s = step4(n.at);
            if (n.at * 4.0 - s as f64).abs() > 0.05 || s % 2 == 0 { continue; }
            n.at += (sw - 0.5) * 0.5;
        }
    }
    out.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap());
    out
}

/// headless/score.ts kitOf: the project's own one-sound drum tracks (piece → track name, the note it plays); None
/// with a "Drums" track or fewer than two.
pub fn kit_of(s: &togeda_project::types::Song) -> Option<Vec<(String, String, i64)>> {
    let tracks: Vec<_> = s.tracks.iter().filter(|t| t.midi).collect();
    let drums_name = |n: &str| { let l = n.to_lowercase(); let r = l.strip_prefix("drums").or_else(|| l.strip_prefix("drum")); r.is_some_and(|r| r.is_empty() || (r.starts_with(' ') && r.len() > 1 && r[1..].bytes().all(|b| b.is_ascii_digit()))) };
    if tracks.iter().any(|t| drums_name(&t.name)) { return None; }
    let mut kit: Vec<(String, String, i64)> = vec![];
    for t in tracks {
        if t.role.as_deref().is_some_and(|r| r != "drums") { continue; }
        let Some(piece) = crate::check::piece_of_track(&t.name) else { continue };
        if kit.iter().any(|k| k.0 == piece) { continue; }
        if t.role.is_none() && !["kick", "snare", "hat", "clap", "crash", "ride", "tom", "shaker", "rim"].iter().any(|w| t.name.to_lowercase().contains(w)) { continue; }
        let mut count: Vec<(i64, usize)> = vec![];
        for c in s.clips.iter().filter(|c| c.span.t == t.id) { for n in c.notes.iter().flatten() { match count.iter_mut().find(|x| x.0 == n.p) { Some(x) => x.1 += 1, None => count.push((n.p, 1)) } } }
        count.sort_by(|a, b| b.1.cmp(&a.1));
        kit.push((piece.to_string(), t.name.clone(), count.first().map_or(60, |x| x.0)));
    }
    (kit.len() >= 2).then_some(kit)
}

// ---------- saved parts (saved.ts) ----------

pub fn data_dir() -> std::path::PathBuf {
    match std::env::var("TOGEDA_PATTERNS") { Ok(v) => v.into(), Err(_) => std::path::Path::new(&std::env::var("HOME").unwrap_or_default()).join(".togeda").join("patterns") }
}
fn saved_dir() -> std::path::PathBuf { data_dir().join("saved") }
pub fn saved_file(name: &str) -> std::path::PathBuf {
    let mut out = String::new();
    let mut bad = false;
    for c in name.chars() { if c.is_ascii_alphanumeric() || c == '_' || c == ' ' || c == '.' || c == '-' { out.push(c); bad = false; } else if !bad { out.push('_'); bad = true; } }
    saved_dir().join(format!("{out}.json"))
}
/// saved.ts savedPatterns: each file's JSON, by file name (Node's readdirSync sorts; read_dir is the disk's order).
pub fn saved_patterns() -> Vec<serde_json::Value> {
    let Ok(rd) = std::fs::read_dir(saved_dir()) else { return vec![] };
    let mut files: Vec<std::path::PathBuf> = rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".json")).map(|e| e.path()).collect();
    files.sort_by(|a, b| a.file_name().map(|x| x.as_encoded_bytes()).cmp(&b.file_name().map(|x| x.as_encoded_bytes())));
    files.iter().filter_map(|p| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok())).collect()
}
