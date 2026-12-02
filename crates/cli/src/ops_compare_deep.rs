#![allow(clippy::type_complexity, clippy::needless_range_loop, clippy::manual_range_contains)]
//! `compare <project> <reference> --deep` (togeda.ts `compareDeep`, `harmonyOf`): the mix (bounced dry) and the first
//! reference read as music (sections, energy by bar, groove by bar, swing) and fingerprinted (low end): section by
//! section, the arrangement's shape, the groove, the low end, the harmony and how each goes as heard, each difference
//! with a command to try.
use crate::json::*;
use crate::ops_measure::r1;
use crate::project::Open;
use crate::taste::*;
use crate::util::{basename, js_round};
use anyhow::{bail, Result};
use serde_json::Value;
use std::path::Path;

fn g(v: &Value, k: &str) -> Option<f64> { v.get(k).and_then(Value::as_f64) }
fn nj(x: Option<f64>) -> J { x.map_or(J::Null, n) }
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] { v.get(k).and_then(Value::as_array).map_or(&[], |a| a.as_slice()) }
fn text(v: &Value, k: &str) -> String { v.get(k).and_then(Value::as_str).unwrap_or("").to_string() }
fn jn(x: f64) -> String { js(x) }

// ---------- harmony ----------

const NUMERALS: [&str; 12] = ["I", "bII", "II", "bIII", "III", "IV", "#IV", "V", "bVI", "VI", "bVII", "VII"];
/// `s.replace(/[IV]+/, lower)` (`upper`: `[iv]+` to upper case): the first run of those letters.
fn map_run(t: &str, up: bool) -> String {
    let b: Vec<char> = t.chars().collect();
    let hit = |c: char| if up { c == 'i' || c == 'v' } else { c == 'I' || c == 'V' };
    let Some(a) = b.iter().position(|c| hit(*c)) else { return t.to_string() };
    let z = b[a..].iter().position(|c| !hit(*c)).map_or(b.len(), |k| a + k);
    let mid: String = b[a..z].iter().collect();
    b[..a].iter().collect::<String>() + &(if up { mid.to_uppercase() } else { mid.to_lowercase() }) + &b[z..].iter().collect::<String>()
}
fn pc_at(c: &str) -> i64 { PCS.iter().position(|x| *x == c.strip_suffix('m').unwrap_or(c)).map_or(-1, |i| i as i64) }

struct Harmony { key: String, bars_per_chord: f64, distinct: usize, loop_bars: Option<usize>, lp: Vec<String>, loop_chords: Vec<String>, as_major: Vec<String>, outside: f64 }
impl Harmony {
    fn to_j(&self) -> J {
        let l = |v: &Vec<String>| arr(v.iter().map(|x| s(x.clone())).collect());
        obj(vec![("key", s(self.key.clone())), ("barsPerChord", n(self.bars_per_chord)), ("distinct", n(self.distinct as f64)), ("loopBars", self.loop_bars.map_or(J::Null, |x| n(x as f64))),
            ("loop", l(&self.lp)), ("loopChords", l(&self.loop_chords)), ("asMajor", l(&self.as_major)), ("outsideKeyPercent", n(self.outside))])
    }
}
/// A file's harmony from togeda-render's chords by bar: numerals against its first key (lower case = minor), bars per
/// chord, chords used, the shortest loop (1-8 bars) that 80% of bars repeat, chords outside the key.
fn harmony_of(m: &Value) -> Option<Harmony> {
    let chords: Vec<String> = list(m, "chords").iter().map(|c| c.as_str().unwrap_or("").to_string()).collect();
    let bars: Vec<&String> = chords.iter().filter(|c| *c != "N").collect();
    let keys = list(m, "key");
    if bars.len() < 2 || keys.is_empty() { return None; }
    let key = text(&keys[0], "key");
    let tonic = pc_at(key.strip_suffix('m').unwrap_or(&key));
    let minor = key.ends_with('m');
    let num = |ch: &str| -> String {
        let r = pc_at(ch);
        if r < 0 || tonic < 0 { return ch.to_string(); }
        let nm = NUMERALS[((r - tonic + 12) % 12) as usize];
        if ch.ends_with('m') { map_run(nm, false) } else { nm.to_string() }
    };
    let seq: Vec<String> = chords.iter().map(|c| if c == "N" { "-".to_string() } else { num(c) }).collect();
    let mut runs: Vec<String> = vec![];
    for x in &seq { if x != "-" && runs.last() != Some(x) { runs.push(x.clone()); } }
    let mut loop_bars = 0usize;
    let mut p = 1;
    while p <= 8 && loop_bars == 0 {
        let (mut same, mut all) = (0usize, 0usize);
        for i in p..seq.len() { if seq[i] != "-" { all += 1; if seq[i] == seq[i - p] { same += 1; } } }
        if all >= p && same as f64 / all as f64 >= 0.8 { loop_bars = p; }
        p += 1;
    }
    let src: Vec<String> = if loop_bars > 0 {
        let first = seq.iter().position(|y| y != "-").unwrap_or(0);
        seq[first..].iter().take(loop_bars).cloned().collect()
    } else { runs.iter().take(8).cloned().collect() };
    let mut loop_nums: Vec<String> = vec![];
    for x in src { if x != "-" && loop_nums.last() != Some(&x) { loop_nums.push(x); } }
    let in_key: &[&str] = if minor { &["i", "ii", "bIII", "iv", "v", "V", "bVI", "bVII"] } else { &["I", "ii", "iii", "IV", "V", "vi"] };
    let named = |nm: &str| -> String {
        let up = map_run(nm, true);
        let Some(i) = NUMERALS.iter().position(|x| *x == up) else { return nm.to_string() };
        if tonic < 0 { return nm.to_string(); }
        format!("{}{}", PCS[((tonic + i as i64) % 12) as usize], if nm == up { "" } else { "m" })
    };
    let as_major: Vec<String> = loop_nums.iter().map(|nm| {
        let c2 = named(nm);
        let r = pc_at(&c2);
        let t = (tonic + if minor { 3 } else { 0 }) % 12;
        let x = NUMERALS[(r - t + 12).rem_euclid(12) as usize];
        if c2.ends_with('m') { map_run(x, false) } else { x.to_string() }
    }).collect();
    let outside = seq.iter().filter(|x| *x != "-" && !in_key.contains(&x.as_str())).count();
    let mut distinct: Vec<&String> = bars.clone();
    distinct.sort();
    distinct.dedup();
    Some(Harmony {
        key, bars_per_chord: r1(bars.len() as f64 / runs.len().max(1) as f64), distinct: distinct.len(), loop_bars: if loop_bars > 0 { Some(loop_bars) } else { None },
        loop_chords: loop_nums.iter().map(|x| named(x)).collect(), lp: loop_nums, as_major, outside: js_round(100.0 * outside as f64 / bars.len() as f64),
    })
}

// ---------- the report ----------

/// togeda.ts's `clipAt` of hearProject: the clip sounding in a track's bar (the last one that does).
fn clip_at(s: &togeda_project::types::Song, nb: usize) -> std::collections::HashMap<(String, usize), String> {
    let map = s.tempo.as_ref().expect("tempo map");
    let bar_of = |t: f64| (map.bar_at(t) + 1e-9).floor() + 1.0;
    let mut out = std::collections::HashMap::new();
    for t in &s.tracks {
        if t.mute || t.group { continue; }
        for c in s.clips.iter().filter(|c| c.span.t == t.id && !c.mute && c.lane.is_none()) {
            let (a, z) = (bar_of(c.span.s), bar_of(c.span.s.max(c.end_tick - 1.0)));
            let mut bi = a;
            while bi <= z.min(nb as f64) {
                let (s0, s1) = (map.tick_of_bar(bi - 1.0), map.tick_of_bar(bi));
                let sound = match &c.notes {
                    None => true,
                    Some(ns) => ns.iter().filter(|x| !x.off).any(|x| { let at = crate::midi::on_timeline(s, c, x.t); at >= s0 && at < s1 }),
                };
                if sound { out.insert((t.name.clone(), bi as usize), c.id.clone()); }
                bi += 1.0;
            }
        }
    }
    out
}

fn avg_in(m: &Value, a: f64, z: f64, k: &str) -> Option<f64> {
    let v: Vec<f64> = list(m, "energy").iter().filter(|e| g(e, "bar").is_some_and(|b| b >= a && b <= z)).map(|e| g(e, k).unwrap_or(f64::NAN)).collect();
    if v.is_empty() { None } else { Some(r1(v.iter().fold(0.0, |x, y| x + y) / v.len() as f64)) }
}
fn full(m: &Value) -> Option<f64> {
    let e = list(m, "energy");
    let top = e.iter().fold(f64::NEG_INFINITY, |a, x| { let d = g(x, "db").unwrap_or(f64::NAN); if a.is_nan() || d.is_nan() { f64::NAN } else { a.max(d) } });
    e.iter().find(|x| g(x, "db").is_some_and(|d| d >= top - 1.5)).and_then(|x| g(x, "bar"))
}
fn usual(m: &Value, k: &str) -> String {
    let mut c: Vec<(String, usize)> = vec![];
    for x in list(m, "groove") {
        let r = text(x, k);
        if r.chars().any(|ch| ch == 'K' || ch == 'S' || ch == 'H') { match c.iter_mut().find(|e| e.0 == r) { Some(e) => e.1 += 1, None => c.push((r, 1)) } }
    }
    c.sort_by(|a, b| b.1.cmp(&a.1)); // (stable: the first seen wins a tie)
    c.into_iter().next().map_or(".".repeat(16), |x| x.0)
}

/// `compareDeep(o, ref)`: the report (key `deep` of the result) and the commands to try.
pub fn compare_deep(o: &Open, reference: &Path) -> Result<(J, Vec<String>)> {
    let rf_path = reference.to_string_lossy().to_string();
    if !reference.exists() { bail!("no reference file {rf_path}"); }
    let dir = std::env::temp_dir().join(format!("togeda-deep-{}-{}", std::process::id(), crate::util::now_ms() as u64));
    std::fs::create_dir_all(&dir)?;
    let mix = dir.join("mix.wav").to_string_lossy().to_string();
    let r = (|| -> Result<(Value, Value, Value, Value)> {
        let rm = crate::hits::render_json(&["music", &rf_path])?;
        let rf = crate::hits::render_json(&["features", &rf_path])?;
        let sg = o.ed.song();
        crate::render::bounce_song(o, &sg, &crate::render::BounceOpts { out: Some(mix.clone()), tail: 0.0, tail_given: false, dry: true, ..Default::default() })?;
        let mm = crate::hits::render_json(&["music", &mix])?;
        let mf = crate::hits::render_json(&["features", &mix])?;
        Ok((mm, mf, rm, rf))
    })();
    let (mm, mf, rm, rf) = match r { Ok(x) => x, Err(e) => { let _ = std::fs::remove_dir_all(&dir); return Err(e); } };
    let _ = std::fs::remove_dir_all(&dir);
    let p = s(o.own.to_string_lossy().to_string()).compact();
    let mut suggested: Vec<String> = vec![];
    let mut say: Vec<String> = vec![];
    // 1. Section by section, in order.
    let (ms, rs) = (list(&mm, "sections"), list(&rm, "sections"));
    let cnt = ms.len().min(rs.len());
    let mut sections: Vec<J> = vec![];
    for i in 0..cnt {
        let (a, c) = (&ms[i], &rs[i]);
        let (af, at_, cf, ct) = (g(a, "fromBar").unwrap_or(f64::NAN), g(a, "toBar").unwrap_or(f64::NAN), g(c, "fromBar").unwrap_or(f64::NAN), g(c, "toBar").unwrap_or(f64::NAN));
        let row = |k: &str| -> (Option<f64>, Option<f64>, Option<f64>) {
            let (x, y) = (avg_in(&mm, af, at_, k), avg_in(&rm, cf, ct, k));
            (x, y, match (x, y) { (Some(x), Some(y)) => Some(r1(x - y)), _ => None })
        };
        let tri = |t: (Option<f64>, Option<f64>, Option<f64>)| obj(vec![("mix", nj(t.0)), ("reference", nj(t.1)), ("difference", nj(t.2))]);
        let (mix_t, ref_t) = (format!("{} bars {}-{}", text(a, "label"), jn(af), jn(at_)), format!("{} bars {}-{}", text(c, "label"), jn(cf), jn(ct)));
        let (db, bright, width, low) = (row("db"), row("bright"), row("width"), row("low"));
        if let Some(d) = db.2.filter(|d| d.abs() >= 3.0) { say.push(format!("section {} ({mix_t}) is {} dB {} than theirs ({ref_t}) against the rest of the song", i + 1, jn(d.abs()), if d > 0.0 { "louder" } else { "quieter" })); }
        if let Some(d) = low.2.filter(|d| d.abs() >= 10.0) { say.push(format!("section {} has {} points {} low end than theirs", i + 1, jn(d.abs()), if d > 0.0 { "more" } else { "less" })); }
        sections.push(obj(vec![("mix", s(mix_t)), ("reference", s(ref_t)), ("loudnessDb", tri(db)), ("brightPercent", tri(bright)), ("widthPercent", tri(width)), ("lowPercent", tri(low))]));
    }
    // 2. The arrangement.
    let (fm, fr) = (full(&mm), full(&rm));
    let arrangement = obj(vec![("sections", arr(vec![n(ms.len() as f64), n(rs.len() as f64)])), ("bars", arr(vec![n(list(&mm, "energy").len() as f64), n(list(&rm, "energy").len() as f64)])), ("fullEnergyAtBar", arr(vec![nj(fm), nj(fr)]))]);
    if let (Some(a), Some(b)) = (fm.filter(|x| *x != 0.0), fr.filter(|x| *x != 0.0)) {
        if (a - b).abs() >= 8.0 { say.push(format!("your track reaches full energy at bar {}, theirs at bar {}", jn(a), jn(b))); }
    }
    // 3. The groove.
    struct Gv { drum: &'static str, mix: String, reference: String, diff: usize }
    let grooves: Vec<Gv> = ["kick", "snare", "hats"].iter().map(|k| {
        let (a, c) = (usual(&mm, k), usual(&rm, k));
        let (ac, cc): (Vec<char>, Vec<char>) = (a.chars().collect(), c.chars().collect());
        let diff = ac.iter().enumerate().filter(|(i, x)| (**x != '.') != (cc.get(*i) != Some(&'.'))).count();
        Gv { drum: k, mix: a, reference: c, diff }
    }).collect();
    let (sw_m, sw_r) = (g(&mm, "swingPercent"), g(&rm, "swingPercent"));
    let off: Vec<&Gv> = grooves.iter().filter(|x| x.diff >= 3).collect();
    if !off.is_empty() {
        say.push(format!("the groove differs on {}", off.iter().map(|x| format!("{} ({} steps)", x.drum, x.diff)).collect::<Vec<_>>().join(", ")));
        let beats = |row: &str| arr(row.chars().enumerate().filter(|(_, x)| *x != '.').map(|(i, _)| n(i as f64 / 4.0)).collect()).compact();
        suggested.push(format!("togeda score {p} --file score.json   # their groove in your drum parts: Kick at {}, Snare at {}, Hat at {}", beats(&grooves[0].reference), beats(&grooves[1].reference), beats(&grooves[2].reference)));
    }
    if let (Some(a), Some(b)) = (sw_m, sw_r) {
        if (a - b).abs() >= 4.0 {
            say.push(format!("swing: yours {}%, theirs {}%", jn(a), jn(b)));
            suggested.push(format!("togeda vary {p} '#<drums clip>' --swing {} --dry-run   # their swing", jn(r1(b / 100.0))));
        }
    }
    // 4. The low end.
    let (mls, rls, mdk, rdk) = (g(&mf, "lowSidePercent").unwrap_or(f64::NAN), g(&rf, "lowSidePercent").unwrap_or(f64::NAN), g(&mf, "duckDb").unwrap_or(f64::NAN), g(&rf, "duckDb").unwrap_or(f64::NAN));
    let low = obj(vec![("sidePercentUnder120Hz", obj(vec![("mix", n(r1(mls))), ("reference", n(r1(rls)))])), ("duckAfterBeatDb", obj(vec![("mix", n(r1(mdk))), ("reference", n(r1(rdk)))]))]);
    if mls - rls >= 5.0 { say.push(format!("your low end is wider: {}% side under 120 Hz, theirs {}% (keep bass mono)", jn(r1(mls)), jn(r1(rls)))); }
    if rdk - mdk <= -2.0 {
        say.push(format!("theirs pumps: the mids dip {} dB more after each beat than yours (sidechain)", jn(r1(mdk - rdk))));
        suggested.push(format!("togeda auto {p} <pad or bass track> vol --shape duck --from 1 --to 9 --depth {} --dry-run   # a pump like theirs", jn(10f64.min(js_round(mdk - rdk + 2.0)))));
    }
    // 5. Harmony.
    let pitched = g(&mf, "flatness").unwrap_or(f64::NAN) < 0.25 && g(&rf, "flatness").unwrap_or(f64::NAN) < 0.25;
    let harmony: J = if pitched {
        match (harmony_of(&mm), harmony_of(&rm)) {
            (Some(a), Some(c)) => {
                if (a.bars_per_chord - c.bars_per_chord).abs() >= 1.0 { say.push(format!("chord rhythm: yours changes chord every {} bars, theirs every {}", jn(a.bars_per_chord), jn(c.bars_per_chord))); }
                if (a.distinct as f64 - c.distinct as f64).abs() >= 3.0 { say.push(format!("{} different chords in yours, {} in theirs", a.distinct, c.distinct)); }
                if a.as_major.join(" ") == c.as_major.join(" ") { say.push(format!("the same progression as theirs ({} in their key)", c.loop_chords.join(" "))); }
                else if let (Some(x), Some(y)) = (a.loop_bars, c.loop_bars) { if x != y { say.push(format!("your chords repeat every {x} bars, theirs every {y}")); } }
                if (a.outside - c.outside).abs() >= 20.0 { say.push(format!("{}% of your bars have a chord outside the key, {}% of theirs", jn(a.outside), jn(c.outside))); }
                obj(vec![("mix", a.to_j()), ("reference", c.to_j())])
            }
            _ => s("no chords found"),
        }
    } else { s("left out: one of them has no notes (drums or noise)") };
    // 6. The ear.
    let sg = o.ed.song();
    let mu = Music::from_value(&mm);
    let mine = crate::ops_taste::hear_project(o, &sg, true, Some(&mu), false)?.heard;
    let theirs = heard_file(&basename(reference), &Music::from_value(&rm));
    let (mt, rt) = (transition_summary(&transitions(&mine)), transition_summary(&transitions(&theirs)));
    let (m_mono, r_mono) = (monotony(&mine), monotony(&theirs));
    let kinds = |t: &TransitionSummary| -> Vec<String> {
        ["fill", "gap", "riser", "impact", "reverse"].iter().filter(|k| t.share_of(k) >= 0.3).map(|k| match *k { "gap" => "a gap".to_string(), "impact" => "an impact".to_string(), k => format!("a {k}") }).collect()
    };
    if mt.changes > 0 && mt.nothing as f64 / mt.changes as f64 > rt.nothing as f64 / rt.changes.max(1) as f64 + 0.2 {
        let k = kinds(&rt);
        say.push(format!("{} of {} changes have nothing{}", mt.nothing, mt.changes, if !k.is_empty() { format!(", theirs have {}", k.join(" or ")) } else { format!("; {} of {} of theirs", rt.nothing, rt.changes) }));
    }
    if m_mono.longest_still >= 16.0 && m_mono.longest_still > r_mono.longest_still + 4.0 {
        say.push(format!("nothing changes for {} bars at a stretch in yours ({}), at most {} in theirs", jn(m_mono.longest_still),
            m_mono.still_runs.iter().map(|x| format!("bars {}-{}", jn(x.from), jn(x.to))).collect::<Vec<_>>().join(", "), jn(r_mono.longest_still)));
        let ca = clip_at(&sg, mine.ear.bars.len());
        for st in m_mono.still_runs.iter().take(2) {
            let clip_id = mine.drum_track.as_ref().and_then(|t| ca.get(&(t.clone(), (st.from + 7.0) as usize)).cloned());
            suggested.push(match clip_id {
                Some(id) => {
                    let c = sg.clips.iter().find(|c| c.id == id);
                    let off = c.map_or(0.0, |c| (sg.tempo.as_ref().expect("tempo map").bar_at(c.span.s) + 1e-9).floor());
                    format!("togeda vary {p} '#{id}' --busier 0.4 --bar {} --dry-run   # something new in bars {}-{}", jn(st.from + 7.0 - off), jn(st.from), jn(st.to))
                }
                None => format!("togeda score {p} --file score.json   # a fill in bar {} to break bars {}-{} (write it, or a drummer's: togeda patterns --fill)", jn(st.from + 7.0), jn(st.from), jn(st.to)),
            });
        }
    }
    let nothing: Vec<Change> = transitions(&mine).into_iter().filter(|x| change_text(x) == "nothing").collect();
    let drum_json = s(mine.drum_track.clone().unwrap_or_else(|| "Drums".into())).compact();
    if rt.share_of("fill") >= 0.3 {
        for c in nothing.iter().take(3) {
            suggested.push(format!("togeda patterns --fill   # then: togeda pattern {p} <a drummer's fill> --at {} --bars 1 --track {drum_json} --dry-run, or write a fill into bar {} in your score file (into {})", jn(c.bar - 1.0), jn(c.bar - 1.0), c.name));
        }
    }
    if rt.share_of("gap") >= 0.3 {
        for c in nothing.iter().take(2) {
            let b = jn(c.bar - 1.0);
            suggested.push(format!("togeda auto {p} main vol {b}.4.1=0 {b}.4.2=-60 {b}.4.4=-60 {}=0 --dry-run   # a gap on the last beat before {}", jn(c.bar), c.name));
        }
    }
    if let (Some(a), Some(b)) = (contrast(&mine), contrast(&theirs)) {
        if b.db - a.db >= 3.0 { say.push(format!("less contrast than theirs: your loudest section is {} dB over your quietest, theirs {} dB", jn(a.db), jn(b.db))); }
    }
    if let (Some(a), Some(b)) = (hook(&mine), hook(&theirs)) {
        if b.comes_back - a.comes_back >= 0.25 { say.push(format!("your top line repeats its phrases {}% of the time, theirs {}% (a hook comes back)", jn(js_round(a.comes_back * 100.0)), jn(js_round(b.comes_back * 100.0)))); }
    }
    if let (Some(a), Some(b)) = (tension(&mine), tension(&theirs)) {
        if let (Some(x), Some(y)) = (a.built, b.built) {
            if y - x >= 0.4 { say.push(format!("your tension peaks are built up to {}% of the time, theirs {}%", jn(js_round(x * 100.0)), jn(js_round(y * 100.0)))); }
        }
    }
    let strs = |v: &[String]| arr(v.iter().map(|x| s(x.clone())).collect());
    let ear = obj(vec![
        ("overall", obj(vec![("mix", strs(&overall(&mine))), ("reference", strs(&overall(&theirs)))])), ("listen", strs(&listen(&mine, 8.0))),
        ("monotony", obj(vec![("mix", strs(&m_mono.lines)), ("reference", strs(&r_mono.lines))])), ("transitions", obj(vec![("mix", strs(&mt.lines)), ("reference", strs(&rt.lines))])),
    ]);
    let groove_j = arr(grooves.iter().map(|x| obj(vec![("drum", s(x.drum)), ("mix", s(x.mix.clone())), ("reference", s(x.reference.clone())), ("differentSteps", n(x.diff as f64))])).collect());
    let report = obj(vec![("sections", arr(sections)), ("arrangement", arrangement), ("groove", groove_j), ("swing", obj(vec![("mix", nj(sw_m)), ("reference", nj(sw_r))])), ("lowEnd", low), ("harmony", harmony), ("ear", ear), ("summary", strs(&say))]);
    Ok((report, suggested))
}
