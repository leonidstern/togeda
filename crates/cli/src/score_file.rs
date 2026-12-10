//! headless/scoreFile.ts: the score file an agent writes as the composer, rendered into MIDI clips by
//! `togeda score <project> --file score.json`. Parts per track (bar patterns, notes at beats, seconds, bar.beat or
//! cue names, chords voiced by name, swing and velocity, rests), helpers only where asked (vary, a feel, a
//! drummer's take or a saved part); its chords, sections and cues go into the plan.
use crate::util::{r3};
use crate::gen::{kit_of, vary, NoteIn, Vary};
use crate::patterns::{all_patterns, bass_pitch, make_notes, route_drums, voicing, with_feel, Place};
use crate::plan::{chord_at_bar, parse_chords, read_plan, stored_plan, plan_empty, EnergyMark, Level, ScorePlan};
use crate::project::Open;
use crate::json::{in_order, num, JsKeys};
use crate::util::js_round;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use togeda_project::tempo::PPQ;

const RATE: f64 = 48000.0;

/// The last bar a score file may name (about 5 hours at 120 BPM in 4/4): a bigger range is a typo, not a song.
const MAX_BAR: i64 = 9999;
/// Bars like "3-21", "12,18", "9-11,13": the bar numbers (1-based).
fn bar_list(s: &str) -> Result<Vec<i64>> {
    let mut out = vec![];
    for x in s.split(',') {
        let t = x.trim();
        let (a, b) = match t.split_once('-') { Some((a, b)) => (a.trim(), Some(b.trim())), None => (t, None) };
        let ok = |v: &str| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit());
        if !ok(a) || b.is_some_and(|b| !ok(b)) { bail!("bars \"{x}\": like 3-21 or 12,18"); }
        let a: i64 = a.parse()?;
        let b: i64 = match b { Some(b) => b.parse()?, None => a };
        if b < a { bail!("bars \"{x}\": like 3-21 or 12,18"); }
        if a < 1 || b > MAX_BAR { bail!("bars \"{x}\": bars go from 1 to {MAX_BAR}"); }
        out.extend(a..=b);
    }
    Ok(out)
}
fn as_list(v: Option<&Value>) -> Vec<Value> { match v { None => vec![], Some(Value::Array(a)) => a.clone(), Some(x) => vec![x.clone()] } }
fn pick(v: Option<&Value>, i: usize, d: Value) -> Value { match v { None | Some(Value::Null) => d, Some(Value::Array(a)) => if a.is_empty() { d } else { a[i % a.len()].clone() }, Some(x) => x.clone() } }
fn f64_of(v: &Value, what: &str) -> Result<f64> { v.as_f64().ok_or_else(|| anyhow!("{what}: a number")) }
fn opt_f(p: &Value, k: &str) -> Option<f64> { p.get(k).and_then(Value::as_f64) }
fn opt_s<'a>(p: &'a Value, k: &str) -> Option<&'a str> { p.get(k).and_then(Value::as_str).filter(|x| !x.is_empty()) }
fn shown(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Number(n) => num(n.as_f64().unwrap_or(0.0)), x => x.to_string() } }
fn push_to(l: &mut Vec<(String, Vec<NoteIn>)>, k: &str, ns: Vec<NoteIn>) { match l.iter_mut().find(|x| x.0 == k) { Some(x) => x.1.extend(ns), None => l.push((k.to_string(), ns)) } }

pub struct Opts<'a> { pub replace: bool, pub tidy: bool, pub keys: &'a JsKeys }

/// scoreFile.ts renderScore: one clip per part's track over the whole song (what was on those tracks goes).
pub fn render_score(o: &mut Open, f: &Value, opts: Opts) -> Result<Vec<String>> {
    let parts: Vec<(String, Value)> = match f.get("parts") { Some(Value::Object(p)) => in_order(p, &opts.keys.keys_at(&["parts"])).into_iter().map(|(k, v)| (k.clone(), v.clone())).collect(), _ => bail!("a score file is JSON with parts (see togeda guide: score files)") };
    let sg = o.ed.song();
    let map = sg.tempo.clone().unwrap();
    let bar_beats = sg.sig.0 as f64 * 4.0 / sg.sig.1 as f64;
    let beat_ticks = PPQ;
    let time_of = |v: &Value| -> Result<f64> {
        if let Some(x) = v.as_f64() { return Ok(x); }
        let s = v.as_str().map(str::trim).unwrap_or("");
        let is_num = |t: &str| { let mut it = t.splitn(2, '.'); let a = it.next().unwrap_or(""); let b = it.next(); !a.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.is_none_or(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit())) };
        if let Some(sec) = s.strip_suffix('s').filter(|t| is_num(t)) { return Ok(map.tick_at(sec.parse::<f64>()? * RATE) / beat_ticks); }
        if let Some((b, beat)) = s.split_once('.') {
            if !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()) && is_num(beat) { return Ok(map.tick_of_bar(b.parse::<f64>()? - 1.0) / beat_ticks + beat.parse::<f64>()? - 1.0); }
        }
        if is_num(s) { return Ok(s.parse()?); }
        bail!("\"{}\": beats (16), seconds (4.25s), bar.beat (9.3) or a cue's name", shown(v))
    };
    let mut cues: Vec<(String, Vec<f64>)> = vec![];
    if let Some(Value::Object(c)) = f.get("cues") { for (k, v) in in_order(c, &opts.keys.keys_at(&["cues"])) { cues.push((k.clone(), as_list(Some(v)).iter().map(&time_of).collect::<Result<_>>()?)); } }
    let at = |v: &Value| -> Result<Vec<f64>> {
        let mut out = vec![];
        for x in as_list(Some(v)) {
            match x.as_str().and_then(|s| cues.iter().find(|c| c.0 == s)) { Some(c) => out.extend(c.1.iter().copied()), None => out.push(time_of(&x)?) }
        }
        Ok(out)
    };
    let chords = match f.get("chords") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) => parse_chords(&a.iter().map(shown).collect::<Vec<_>>().join(" "), 1.0)?,
        Some(x) => parse_chords(&shown(x), 1.0)?,
    };
    let plan0 = read_plan(&sg).unwrap_or_default();
    let plan = ScorePlan { chords: if chords.is_empty() { plan0.chords.clone() } else { chords }, ..plan0.clone() };
    let bar_of = |beat: f64| (beat / bar_beats).floor() + 1.0;
    let chord_at = |beat: f64| chord_at_bar(&plan, bar_of(beat));
    let chord_name = |beat: f64| plan.chords.iter().rev().find(|c| c.0 <= bar_of(beat)).or(plan.chords.first()).map_or(String::new(), |c| c.1.clone());
    let mut last_voicing: Option<Vec<i64>> = None;
    let pitch_of = |v: &Value| crate::ops_mix::pitch_of(v);
    let pitches = |p: &Value, beat: f64, set: Option<&str>, last: &mut Option<Vec<i64>>| -> Result<Vec<i64>> {
        if let Some(x) = p.as_f64() { return Ok(vec![x as i64]); }
        let tok = p.as_str().unwrap_or("").trim().to_string();
        let word = ["chord", "root", "fifth", "third", "seventh", "ninth"].into_iter().find(|w| tok.starts_with(w));
        let shift = word.and_then(|w| { let r = &tok[w.len()..]; if r.is_empty() { Some(0) } else if (r.starts_with('+') || r.starts_with('-')) && r.len() > 1 && r[1..].bytes().all(|c| c.is_ascii_digit()) { r.parse::<i64>().ok() } else { None } });
        let (Some(w), Some(shift)) = (word, shift) else {
            return pitch_of(&Value::from(tok.clone())).map(|q| vec![q]).ok_or_else(|| anyhow!("\"{}\" isn't a pitch (C3, 60, root, fifth, third, seventh, chord, chord+12)", shown(p)));
        };
        if w == "chord" {
            let name = chord_name(beat);
            if let Some(given) = set.and_then(|s| f.get("voicings")?.get(s)?.get(&name)).and_then(Value::as_array) {
                return given.iter().map(|q| pitch_of(q).map(|x| x + shift).ok_or_else(|| anyhow!("voicings.{}.{name}: \"{}\" isn't a pitch", set.unwrap(), shown(q)))).collect();
            }
            let Some(h) = chord_at(beat) else { bail!("\"chord\" at beat {}: the score has no chords (chords: \"1=Fmaj9 3=Bbmaj9\")", num(beat)) };
            let v = voicing(&h, 60, 4, last.as_deref());
            *last = Some(v.clone());
            return Ok(v.into_iter().map(|x| x + shift).collect());
        }
        let Some(h) = chord_at(beat) else { bail!("\"{tok}\": the score has no chords") };
        let iv = match w { "root" => 0, "third" => h.tones.iter().copied().find(|t| *t == 3 || *t == 4).unwrap_or(4), "fifth" => h.tones.iter().copied().find(|t| *t == 7 || *t == 6 || *t == 8).unwrap_or(7),
            "seventh" => h.tones.iter().copied().find(|t| *t == 10 || *t == 11).unwrap_or(10), _ => 14 };
        let mut q = bass_pitch(if w == "root" { h.bass } else { h.root }) + iv;
        while q >= 52 { q -= 12; }
        Ok(vec![q + shift])
    };
    let mut end_beat = bar_beats;
    for (pn, p) in &parts {
        if let Some(b) = opt_s(p, "bars") { for x in bar_list(b)? { end_beat = end_beat.max(x as f64 * bar_beats); } }
        if let Some(Value::Object(a)) = p.get("at") { for (k, _) in in_order(a, &opts.keys.keys_at(&["parts", pn, "at"])) { for x in bar_list(k)? { end_beat = end_beat.max(x as f64 * bar_beats); } } }
        for n in as_list(p.get("notes")) { for x in at(n.get("at").unwrap_or(&Value::Null))? { end_beat = end_beat.max(x + opt_f(&n, "length").unwrap_or(1.0)); } }
        for g in as_list(p.get("generate")) { if let Some(x) = at(g.get("at").unwrap_or(&Value::Null))?.first() { let bars = opt_f(&g, "bars").or_else(|| { let w = opt_s(&g, "pattern").unwrap_or("").to_lowercase(); all_patterns().into_iter().find(|x| x.name().to_lowercase() == w).map(|x| x.bars()) }).unwrap_or(1.0); end_beat = end_beat.max(x + bars * bar_beats); } }
    }
    for c in &plan.chords { end_beat = end_beat.max(c.0 * bar_beats); }
    let song_bars = (end_beat / bar_beats - 1e-6).ceil();
    let mut said: Vec<String> = vec![];
    let kit = kit_of(&sg);
    let mut extra: Vec<(String, Vec<NoteIn>)> = vec![];
    for (name, p) in &parts {
        let swing = opt_f(p, "swing").or(opt_f(f, "swing")).unwrap_or(50.0) / 100.0;
        let late = (swing - 0.5) * 0.5;
        let sw = |beat: f64| { let q = js_round((beat % 1.0) * 4.0); if (beat * 4.0 - js_round(beat * 4.0)).abs() < 1e-6 && (q == 1.0 || q == 3.0) { beat + late } else { beat } };
        let mut rests: Vec<(f64, f64)> = vec![];
        for r in as_list(p.get("rest")) {
            let r = shown(&r);
            let mut it = r.split('-');
            let a = it.next().unwrap_or("");
            let b = it.next().unwrap_or(a);
            let first = |s: &str| -> Result<f64> { at(&Value::from(s))?.first().copied().ok_or_else(|| anyhow!("rest \"{r}\": no time")) };
            rests.push((first(a)?, first(b)?));
        }
        let pv = opt_f(p, "velocity").unwrap_or(100.0);
        // A drum part with no pitch plays its GM note, by the track's name (Kick 36, Snare 38, Hat 42…): SCORE-9.
        let track_name = opt_s(p, "track").unwrap_or(name).to_string();
        let drum_part = opt_s(p, "role").map_or_else(|| crate::ops_mix::guess_role(&track_name) == Some("drums"), |r| r == "drums");
        let default_pitch: Value = if drum_part { pitch_of(&Value::from(track_name.clone())).map_or_else(|| json!("C3"), |q| json!(q)) } else { json!("C3") };
        let mut out: Vec<NoteIn> = vec![];
        let mut push = |pitch: i64, beat: f64, length: f64, velocity: f64| {
            if beat >= 0.0 && !rests.iter().any(|(a, b)| beat >= a - 1e-6 && beat < b - 1e-6) {
                out.push(NoteIn { pitch, at: r3(beat), length: length.max(0.01), velocity: js_round(velocity * pv / 100.0).clamp(1.0, 127.0) });
            }
        };
        let voicing_set = opt_s(p, "voicing");
        let mut over: Vec<(i64, Value)> = vec![];
        if let Some(Value::Object(a)) = p.get("at") { for (bars, pat) in in_order(a, &opts.keys.keys_at(&["parts", name, "at"])) { for b in bar_list(bars)? { match over.iter_mut().find(|x| x.0 == b) { Some(x) => x.1 = pat.clone(), None => over.push((b, pat.clone())) } } } }
        let mut playing: Vec<i64> = vec![];
        let base: Vec<i64> = if let Some(b) = opt_s(p, "bars") { bar_list(b)? } else if p.get("pattern").is_some_and(|x| !x.is_null()) { (1..=song_bars as i64).collect() } else { vec![] };
        for b in base.into_iter().chain(over.iter().map(|x| x.0)) { if !playing.contains(&b) { playing.push(b); } }
        let mut sorted = playing.clone();
        sorted.sort();
        let mut turn: Vec<(String, usize)> = vec![];
        for bar in sorted {
            let pats = match over.iter().find(|x| x.0 == bar) { Some(x) => x.1.clone(), None => p.get("pattern").cloned().unwrap_or(Value::Null) };
            if pats.is_null() { continue; }
            let list = as_list(Some(&pats));
            let key = pats.to_string();
            let k = match turn.iter_mut().find(|x| x.0 == key) { Some(x) => { x.1 += 1; x.1 - 1 } None => { turn.push((key, 1)); 0 } };
            if list.is_empty() { continue; }
            let pat = &list[k % list.len()];
            let b0 = (bar - 1) as f64 * bar_beats;
            for (i, x) in as_list(pat.get("at")).iter().enumerate() {
                let x = f64_of(x, &format!("parts.{name}.pattern.at"))?;
                let beat = sw(b0 + x);
                let len = pick(pat.get("length"), i, json!(0.25)).as_f64().unwrap_or(0.25);
                let vel = pick(pat.get("velocity"), i, json!(100)).as_f64().unwrap_or(100.0);
                for q in pitches(&pick(pat.get("pitch"), i, default_pitch.clone()), b0 + x, voicing_set, &mut last_voicing)? { push(q, beat, len, vel); }
            }
        }
        for n in as_list(p.get("notes")) {
            for tm in at(n.get("at").unwrap_or(&Value::Null))? {
                for q in pitches(n.get("pitch").filter(|x| !x.is_null()).unwrap_or(&default_pitch), tm, voicing_set, &mut last_voicing)? { push(q, tm, opt_f(&n, "length").unwrap_or(0.5), opt_f(&n, "velocity").unwrap_or(100.0)); }
            }
        }
        let mut notes = out;
        notes.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap());
        for v in as_list(p.get("vary")) {
            let bars: Vec<i64> = match opt_s(&v, "bars") { Some(b) => bar_list(b)?, None => playing.clone() };
            for (i, bar) in bars.iter().enumerate() {
                let b0 = (*bar - 1) as f64 * bar_beats;
                let in_bar: Vec<NoteIn> = notes.iter().filter(|n| n.at >= b0 && n.at < b0 + bar_beats).map(|n| NoteIn { at: n.at - b0, ..n.clone() }).collect();
                let vy = Vary { busier: opt_f(&v, "busier"), sparser: opt_f(&v, "sparser"), ghosts: opt_f(&v, "ghosts"), accents: opt_s(&v, "accents").map(str::to_string), rotate: opt_f(&v, "rotate"),
                    swing: opt_f(&v, "swing"), bar: opt_f(&v, "bar"), seed: Some(opt_f(&v, "seed").unwrap_or(1.0) * 101.0 + i as f64) };
                let changed: Vec<NoteIn> = vary(&in_bar, &vy, 1.0).into_iter().map(|n| NoteIn { at: n.at + b0, ..n }).collect();
                notes.retain(|n| n.at < b0 || n.at >= b0 + bar_beats);
                notes.extend(changed);
            }
            notes.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap());
        }
        let track = opt_s(p, "track").unwrap_or(name).to_string();
        if let Some(feel) = opt_s(p, "feel") {
            let piece = crate::check::piece_of_track(&track);
            let as_ = opt_s(p, "feelAs").map(str::to_string).or_else(|| match piece { Some("kick") => Some("kick".into()), Some("snare" | "clap" | "rim") => Some("snare".into()), Some("hat" | "openhat" | "ride" | "shaker") => Some("hat".into()), _ => None });
            let amount = opt_f(p, "amount");
            let r = with_feel(&notes, feel, amount, as_.as_deref())?;
            notes = r.0;
            said.push(format!("{name}: feel of {}{} at {}", r.2, as_.as_ref().map_or(String::new(), |a| format!(" (its {a})")), num(amount.unwrap_or(1.0))));
        }
        for g in as_list(p.get("generate")) {
            let want = opt_s(&g, "pattern").unwrap_or("").to_string();
            let Some(pat) = all_patterns().into_iter().find(|x| x.name().to_lowercase() == want.to_lowercase()) else { bail!("parts.{name}.generate: no pattern {want} (togeda patterns: a drummer's take or fill, lean, or a saved part)") };
            let start = at(g.get("at").unwrap_or(&Value::Null))?.first().copied().unwrap_or(f64::NAN);
            let bars = opt_f(&g, "bars").unwrap_or(pat.bars());
            let start_bar = (start / bar_beats).floor();
            let ca = |b: f64| chord_at_bar(&plan, start_bar + b + 1.0);
            let (first, _) = make_notes(&pat, &Place { bars, chord_at: Some(&ca), time: None, from: opt_f(&g, "from"), looped: g.get("loop").and_then(Value::as_bool).unwrap_or(false), feel: opt_s(&g, "feel").map(str::to_string), amount: opt_f(&g, "amount") })?;
            let first: Vec<NoteIn> = first.into_iter().map(|n| NoteIn { at: n.at + start, ..n }).collect();
            match (&kit, pat.kind() == "drums") {
                (Some(k), true) => {
                    let r = route_drums(&first, k);
                    for (t, ns) in r.by_track { if t == track { notes.extend(ns); } else { push_to(&mut extra, &t, ns); } }
                    if !r.moved.is_empty() { said.push(format!("{name}: {want} played {}", r.moved.join(", "))); }
                    if !r.dropped.is_empty() { said.push(format!("{name}: {want} left out {} (no track in the kit)", r.dropped.join(", "))); }
                }
                _ => notes.extend(first),
            }
        }
        push_to(&mut extra, &track, notes);
        if !sg.tracks.iter().any(|t| t.midi && t.name.to_lowercase() == track.to_lowercase()) { said.push(format!("new MIDI track {track}")); }
    }
    drop(sg);
    // Write: per track, one clip over the song; what was on it goes (with --keep it stays).
    let mut out: Vec<String> = vec![];
    for (track, mut notes) in extra {
        let part = parts.iter().map(|x| &x.1).find(|p| opt_s(p, "track").unwrap_or("") == track).or_else(|| parts.iter().find(|x| x.0 == track).map(|x| &x.1));
        let found = o.ed.song().tracks.iter().find(|x| x.midi && x.name.to_lowercase() == track.to_lowercase()).map(|x| x.id.clone());
        let t = match found {
            Some(t) => t,
            None => {
                let id = o.ed.add_midi_track(&crate::util::free_track_name(&o.ed.song(), &track), None, None);
                let role = part.and_then(|p| opt_s(p, "role")).map(str::to_string).or_else(|| crate::ops_mix::guess_role(&track).map(str::to_string));
                if let Some(r) = &role { o.ed.set_track_role(&id, Some(r)); }
                id
            }
        };
        if opts.replace {
            let old: Vec<String> = o.ed.song().clips.iter().filter(|c| c.span.t == t && c.lane.is_none()).map(|c| c.id.clone()).collect();
            // Notes locked for agents (piano roll pick 15) stay, as with delete: the score doesn't write over them.
            let held = crate::ops_core::is_held(o, &old);
            if !held.is_empty() { bail!("{track}: {} has notes locked for agents, so the score leaves it (--keep writes beside it)", held.join(", ")); }
            if !old.is_empty() { o.ed.soft_delete(&old); }
        }
        let ticks = song_bars * o.ed.song().tempo.as_ref().unwrap().ticks_per_bar_at(0.0);
        let Some(id) = o.ed.add_midi_clip(&t, 0.0, ticks, Some(&format!("score: {track}")), &[], None, true) else { bail!("couldn\'t add a MIDI clip on {track}") };
        notes.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap());
        if !notes.is_empty() {
            let add: Vec<Value> = notes.iter().map(|n| json!({"pitch": n.pitch, "at": n.at, "length": n.length, "velocity": n.velocity})).collect();
            crate::ops_mix::put_notes(o, &id, &add, &[], false)?;
        }
        out.push(format!("{track}: {} notes  #{id}", notes.len()));
    }
    // Groups: the parts' own `group`, else, with many tracks, by name.
    let mut asked: Vec<(String, Vec<String>)> = vec![];
    for (name, p) in &parts {
        let Some(g) = opt_s(p, "group") else { continue };
        let tn = opt_s(p, "track").unwrap_or(name).to_lowercase();
        let sg = o.ed.song();
        let Some(tr) = sg.tracks.iter().find(|t| t.midi && t.name.to_lowercase() == tn) else { continue };
        if tr.parent.is_some() { continue; }
        let id = tr.id.clone();
        match asked.iter_mut().find(|x| x.0 == g) { Some(x) => { if !x.1.contains(&id) { x.1.push(id); } } None => asked.push((g.to_string(), vec![id])) }
    }
    let mut grouped: Vec<String> = vec![];
    if !asked.is_empty() { grouped.extend(crate::kit_tracks::make_groups(o, &asked)); }
    else if opts.tidy {
        let plan = crate::kit_tracks::tidy_plan(&o.ed.song(), true);
        let loose = plan.kit.as_ref().map_or(0, |k| k.1.len()) + plan.groups.iter().map(|g| g.1.len()).sum::<usize>() + plan.kept.len();
        if loose >= 8 {
            grouped.extend(crate::kit_tracks::make_groups(o, &plan.groups));
            if let Some((_, ids)) = &plan.kit {
                let sg = o.ed.song();
                let names: Vec<String> = ids.iter().map(|id| sg.tracks.iter().find(|t| &t.id == id).map_or("undefined".into(), |t| t.name.clone())).collect();
                grouped.push(format!("{} sound like one-shots: togeda tidy <project> makes them one kit", names.join(", ")));
            }
        }
    }
    // The plan: chords, sections' energy and markers, cues (the rest of a stored plan stays).
    let sections = as_list(f.get("sections"));
    let mut energy: Vec<EnergyMark> = vec![];
    for s in &sections {
        let Some(e) = s.get("energy").filter(|x| !x.is_null()) else { continue };
        let b = bar_list(opt_s(s, "bars").unwrap_or(""))?;
        let build = e.as_str() == Some("build");
        energy.push(EnergyMark { from: b[0] as f64, to: build.then(|| *b.last().unwrap() as f64), level: if build { Level::Build } else { Level::N(e.as_f64().unwrap_or(0.0)) } });
    }
    let map = o.ed.song().tempo.clone().unwrap();
    let mut cue_list: Vec<(f64, String)> = cues.iter().flat_map(|(k, v)| v.iter().map(|beat| (r3(map.frame_at(beat * beat_ticks) / RATE), k.clone())).collect::<Vec<_>>()).collect();
    cue_list.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let mut stored: Map<String, Value> = stored_plan(&o.ed.song());
    stored.insert("chords".into(), Value::Array(plan.chords.iter().map(|(b, c)| json!({"bar": b, "chord": c})).collect()));
    stored.insert("energy".into(), Value::Array(if energy.is_empty() { plan.energy.iter().map(EnergyMark::to_value).collect() } else { energy.iter().map(EnergyMark::to_value).collect() }));
    stored.insert("cues".into(), if cue_list.is_empty() { Value::Array(plan.cues.iter().map(|c| { let mut x = Map::new(); x.insert("at".into(), json!(c.at)); if let Some(l) = &c.label { x.insert("label".into(), json!(l)); } Value::Object(x) }).collect()) }
        else { Value::Array(cue_list.iter().map(|(a, l)| json!({"at": a, "label": l})).collect()) });
    if plan_empty(&stored) { o.ed.set_meta("scorePlan", None); } else { o.ed.set_meta("scorePlan", Some(&Value::Object(stored))); }
    o.ed.commit();
    for s in &sections {
        let b = bar_list(opt_s(s, "bars").unwrap_or(""))?[0] as f64;
        let has = o.ed.song().markers.iter().any(|k| js_round(map.bar_at(k.tick)) == b - 1.0);
        if !has { o.ed.add_marker(map.tick_of_bar(b - 1.0), opt_s(s, "name").unwrap_or("")); }
    }
    let mut lines = vec![format!("{} bars, {} tracks:", num(song_bars), out.len())];
    lines.extend(out.iter().map(|x| format!("  {x}")));
    lines.extend(said);
    lines.extend(grouped);
    Ok(lines)
}

#[cfg(test)]
mod bar_tests {
    #[test]
    fn bar_lists_start_at_1_and_stay_short_of_a_typo() {
        assert_eq!(super::bar_list("2-3,5").unwrap(), [2, 3, 5]);
        assert!(super::bar_list("0").is_err());
        assert!(super::bar_list("1-4000000000").is_err());
    }
}
