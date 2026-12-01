//! The music commands of togeda.ts's op table that read and write the plans: plan, score (the plan and --cue-track;
//! a score file is not here yet), time and brief.
use crate::args::Args;
use crate::json::*;
use crate::ops_core::{Op, Out};
use crate::plan::*;
use crate::project::Open;
use crate::util::*;
use crate::view::{bar, tick};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use togeda_project::tempo::PPQ;
use togeda_project::types::Song;

fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }
fn song(o: &Open) -> std::rc::Rc<Song> { o.ed.song() }
const RATE: f64 = 48000.0;

pub const OPS5: &[Op] = &[
    Op { name: "score", usage: "score <project> --file score.json [--keep] [--no-tidy] | score <project> [--chords \"1=Fmaj9 3=Bbmaj9 4=Am7\" | \"F Bb Am Gm C\"] [--energy \"1=2 3=4 5-8=build 9=9 22=2\"] [--cues 1.75s,4.25s=land | picture] [--add-cues …] [--cue-track] [--clear]", write: true,
        help: "--file: a score file an agent writes as the composer (parts with bar patterns, notes at beats, seconds or cue names, chords voiced by name, swing and velocity per part, rests; generators only where asked: fills, ghosts, vary, feel, takes) rendered into MIDI clips, one per part's track (--keep leaves what's there); a part's group puts its track in that group track (closed), and with no groups asked and 8 or more tracks the tracks that share a name are grouped by themselves (--no-tidy leaves them); its chords, sections and cues become the plan. Without --file, the score plan every generator follows: chords by bar (7ths, 9ths, sus, slash), an energy level 0-10 by bar (or a build between two), and cue hits in seconds (or the picture's cuts); kept in the project; --cue-track writes the cues as notes on a muted Cues track to see on the timeline; check tests the project against it", run: score },
    Op { name: "plan", usage: "plan <project> [--vibe \"Verse=dark, dry\"] [--mark \"9=hats in\" | \"9=\"] [--tension \"1=2 9=4 17-24=build 25=8\"] [--phrase 4|8|16|32] [--means \"dark=1-8\"] [--lock 33-40]", write: true,
        help: "the person's plan from the window's Plan row, to read before every ask: key and tempo, the phrase length, each section's vibe words and tension, what changes at which bar (and whether the last check heard it), bars locked from Claude (a run that changes them is refused), the Words list from Notes and bars kept as what a word means. --vibe, --mark, --tension, --phrase and --means write it; --lock locks bars (only the person unlocks them, in the window)", run: plan },
    Op { name: "brief", usage: "brief <project> [<text> | --file <f> | --add <line>]", write: true,
        help: "the plan in the project's Notes (what was asked, the reference, mood, length, sections): show it, write it, or add a line", run: brief },
    Op { name: "check", usage: "check <project> [--rules <text>] [--mix <wav>] [--against <project>] [--repeats 8]", write: true,
        help: "the brief's rules checked against the MIDI (in scale, <part> below/above <note>, no <part> in bars a-b, max n notes a beat, no low voicings) and the score plan: chords by bar, a hit within 30 ms of each cue, each section's energy and its direction at the changes (the MIDI's, and the sound's with --mix, a bounce of the project); with --mix it also writes what it heard to the Plan row (tension per bar on the plan's scale, each mark heard or not)", run: check },
    Op { name: "vary", usage: "vary <project> <#clip> [--busier 0-1] [--sparser 0-1] [--ghosts 0-1] [--accents beats|offbeats|shift] [--rotate n] [--swing 0.5-0.67] [--bar n] [--seed n]", write: true,
        help: "a MIDI clip made a little different: busier or sparser, ghost notes, accents moved, rotated by 16ths, swung; --bar n changes only that bar (a fill-ish bar 8)", run: vary },
    Op { name: "groove", usage: "groove <project> save <name> --tracks Kick,Snare,Hat [--bars 9-12] | groove <project> list | groove <project> remove <name>", write: true,
        help: "a part written by hand kept as a pattern the generators reuse (rec 3): pattern <project> <name> plays it again (a pitched part follows the plan's chords), --feel <name> lays its timing and accents on any other pattern; drum tracks of one sound each are kept as General MIDI pieces", run: groove },
    Op { name: "time", usage: "time <project> insert --at <bar> (--bars n | --seconds s) | time <project> delete --from <bar> --to <bar>", write: true,
        help: "Insert Silence or Delete Time across the whole project: clips, automation, sections and comments move with it (refused while a track is protected)", run: time },
];

fn sp(a: &Args, k: &str) -> Option<String> { a.flags.get(k).cloned().flatten() }

/// togeda.ts barLines(o, songEnd(o)).length - 1: the bars up to the end of the last unmuted clip.
fn song_bars(s: &Song) -> usize {
    let map = s.tempo.as_ref().expect("tempo map");
    let end = s.clips.iter().filter(|c| !c.mute && c.lane.is_none()).map(|c| map.frame_at(c.end_tick)).fold(0.0, f64::max);
    for b in 0..2000 { if map.frame_at(map.tick_of_bar(b as f64)) >= end { return b; } }
    1999
}

// ---------- plan ----------

fn eq<'a>(v: &'a str, what: &str) -> Result<(String, String)> {
    match v.find('=') { Some(i) if i >= 1 => Ok((v[..i].trim().to_string(), v[i + 1..].trim().to_string())), _ => bail!("--{what}: name=value") }
}
fn bars(v: &str, what: &str) -> Result<(f64, f64)> {
    let bad = || anyhow!("--{what}: bars as 9 or 9-16");
    let d = |x: &str| (!x.is_empty() && x.bytes().all(|c| c.is_ascii_digit())).then(|| x.parse::<f64>().unwrap());
    let (f, t) = match v.split_once('-') { Some((a, b)) => (d(a).ok_or_else(bad)?, d(b).ok_or_else(bad)?), None => { let f = d(v).ok_or_else(bad)?; (f, f) } };
    if f < 1.0 || t < f { return Err(bad()); }
    Ok((f, t))
}
fn sort_examples(v: &mut [Example]) { v.sort_by(|a, b| a.from.partial_cmp(&b.from).unwrap().then_with(|| a.word.cmp(&b.word))); }

fn plan(o: &mut Open, a: &Args) -> Result<Out> {
    let (vibe, mark, tension, means, lock, line) = (sp(a, "vibe"), sp(a, "mark"), sp(a, "tension"), sp(a, "means"), sp(a, "lock"), sp(a, "line"));
    let phrase = crate::ops_midi::fnum(a, "phrase", "phrase")?;
    if line.as_deref().is_some_and(|l| l != "tension") { bail!("--line: tension"); }
    if phrase.is_some_and(|p| !PHRASES.contains(&p)) { bail!("--phrase: 4, 8, 16, 32"); }
    if vibe.is_some() || mark.is_some() || tension.is_some() || phrase.is_some() || means.is_some() || lock.is_some() || line.is_some() {
        let sg = song(o);
        let p = read_page_plan(&sg);
        let mut q: Vec<(String, J)> = match o.ed.doc.get_map("meta").get("scorePlan").and_then(|v| v.into_value().ok()) { Some(v @ loro::LoroValue::Map(_)) => match loro_j(&v) { J::Obj(x) => x, _ => vec![] }, _ => vec![] };
        if let Some(v) = &vibe {
            let (name, words) = eq(v, "vibe")?;
            let mut ms: Vec<_> = sg.markers.iter().collect();
            ms.sort_by(|a, b| a.tick.partial_cmp(&b.tick).unwrap());
            let Some(mk) = ms.iter().find(|x| x.name.to_lowercase() == name.to_lowercase()) else {
                let names = ms.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", ");
                bail!("--vibe: no section \"{name}\" ({})", if names.is_empty() { "none: togeda sections".into() } else { names });
            };
            let mut vb: Vec<(String, J)> = p.vibes.iter().map(|(k, w)| (k.clone(), s(w.clone()))).collect();
            if !words.is_empty() { let u: Vec<u16> = words.encode_utf16().take(60).collect(); j_set(&mut vb, &mk.id, s(String::from_utf16_lossy(&u))); } else { vb.retain(|x| x.0 != mk.id); }
            j_set(&mut q, "vibes", J::Obj(vb));
        }
        if let Some(m) = &mark {
            let (b, text) = eq(m, "mark")?;
            let (bar_n, _) = bars(&b, "mark")?;
            let mut marks: Vec<Mark> = p.marks.iter().filter(|x| x.bar != bar_n).cloned().collect();
            if !text.is_empty() { let u: Vec<u16> = text.encode_utf16().take(60).collect(); marks.push(Mark { bar: bar_n, text: String::from_utf16_lossy(&u) }); }
            marks.sort_by(|a, b| a.bar.partial_cmp(&b.bar).unwrap());
            j_set(&mut q, "marks", arr(marks.iter().map(|x| obj(vec![("bar", n(x.bar)), ("text", s(x.text.clone()))])).collect()));
        }
        if let Some(tn) = &tension { j_set(&mut q, "energy", energy_j(&parse_energy(tn)?)); }
        if let Some(ph) = phrase { j_set(&mut q, "phrase", n(ph)); }
        if let Some(l) = &lock { let (f, to) = bars(l, "lock")?; let mut ls = p.locks.clone(); ls.push(Lock { from: f, to }); j_set(&mut q, "locks", arr(merge_locks(&ls).iter().map(|l| obj(vec![("from", n(l.from)), ("to", n(l.to))])).collect())); }
        if let Some(m) = &means {
            let (w, b) = eq(m, "means")?;
            let (f, to) = bars(&b, "means")?;
            if word_of(&w).is_empty() { bail!("--means: word=9-16"); }
            let wd = word_of(&w);
            let mut ex: Vec<Example> = p.examples.iter().filter(|x| !(x.word == wd && x.from == f && x.to == to)).cloned().collect();
            ex.push(Example { word: wd, from: f, to });
            sort_examples(&mut ex);
            j_set(&mut q, "examples", arr(ex.iter().map(|x| obj(vec![("word", s(x.word.clone())), ("from", n(x.from)), ("to", n(x.to))])).collect()));
        }
        drop(sg);
        write_plan(o, &J::Obj(q));
    } else { o.read_only = true; }
    let sg = song(o);
    let v = plan_view(&sg, song_bars(&sg));
    if crate::json_out() { return Ok(Out::Json(plan_json(&v))); }
    t(plan_lines(&v).join("\n"))
}
/// plan.ts writePlan / score.ts setPlan: an empty plan is removed. One commit.
fn write_plan(o: &mut Open, q: &J) {
    let Value::Object(m) = j_value(q) else { unreachable!() };
    if plan_empty(&m) { o.ed.set_meta_loro("scorePlan", None); } else { o.ed.set_meta_loro("scorePlan", Some(j_loro(q))); }
    o.ed.commit();
}

// ---------- score (the plan) ----------

fn tick_of_second(s: &Song, sec: f64) -> f64 { s.tempo.as_ref().unwrap().tick_at(sec * RATE) }
/// score.ts cueBar: bar.beat of a second.
pub(crate) fn cue_bar(s: &Song, sec: f64) -> String {
    let map = s.tempo.as_ref().unwrap();
    let tk = tick_of_second(s, sec);
    let b = (map.bar_at(tk) + 1e-9).floor() + 1.0;
    let bt = PPQ * 4.0 / s.sig.1 as f64;
    let beat = (tk - map.tick_of_bar(b - 1.0)) / bt + 1.0;
    format!("{}.{}", num(b), num(round_to(beat, 2)))
}

fn score(o: &mut Open, a: &Args) -> Result<Out> {
    if a.str("file").is_some() { bail!("score --file isn't ported to the Rust CLI yet"); }
    let raw = o.ed.doc.get_map("meta").get("scorePlan").and_then(|v| v.into_value().ok());
    let sg = song(o);
    let mut plan = if a.has("clear") { ScorePlan::default() } else { read_plan(&sg).unwrap_or_default() };
    let (chords, energy, cues, add) = (sp(a, "chords"), sp(a, "energy"), sp(a, "cues"), sp(a, "add-cues"));
    let picture = |s: &Song| -> Result<Vec<Cue>> { let _ = s; bail!("--cues picture: the project has no picture (togeda picture <video> --to <project> --attach)") };
    if let Some(c) = &chords { plan.chords = parse_chords(c, 1.0)?; }
    if let Some(e) = &energy { plan.energy = parse_energy(e)?; }
    if let Some(c) = &cues { plan.cues = if c == "picture" { picture(&sg)? } else { parse_cues(c)? }; }
    if let Some(c) = &add {
        let mut l = plan.cues.clone();
        l.extend(if c == "picture" { picture(&sg)? } else { parse_cues(c)? });
        l.sort_by(|x, y| x.at.partial_cmp(&y.at).unwrap());
        let mut out: Vec<Cue> = vec![];
        for (i, c) in l.iter().enumerate() { if i == 0 || (c.at - l[i - 1].at).abs() > 0.001 { out.push(c.clone()); } }
        plan.cues = out;
    }
    let changed = a.has("clear") || chords.is_some() || energy.is_some() || cues.is_some() || add.is_some();
    drop(sg);
    let view = score_plan_json(&plan, raw.as_ref(), [chords.is_some(), energy.is_some(), cues.is_some() || add.is_some()], a.has("clear"));
    if changed { write_plan(o, &view); }
    let mut extra = vec![];
    if a.has("cue-track") {
        if plan.cues.is_empty() { bail!("--cue-track: no cues in the plan (--cues 1.75s,4.25s or picture)"); }
        let sg = song(o);
        let tr = match sg.tracks.iter().find(|x| x.midi && x.name == "Cues") { Some(x) => x.id.clone(), None => { drop(sg); o.ed.add_midi_track("Cues", None, None) } };
        let sg = song(o);
        let old: Vec<String> = sg.clips.iter().filter(|c| c.span.t == tr).map(|c| c.id.clone()).collect();
        drop(sg);
        if !old.is_empty() {
            let held = crate::ops_core::is_held(o, &old);
            if !held.is_empty() { bail!("--cue-track: {} on Cues has notes locked for agents, so the cues stay as they are", held.join(", ")); }
            o.ed.soft_delete(&old);
        }
        let sg = song(o);
        let map = sg.tempo.as_ref().unwrap();
        let end = plan.cues.iter().map(|c| tick_of_second(&sg, c.at)).fold(f64::NEG_INFINITY, f64::max);
        let nbars = 1f64.max((map.bar_at(end) + 1e-6).ceil());
        let notes: Vec<Value> = plan.cues.iter().map(|c| json!({"pitch": 60, "at": round_to(tick_of_second(&sg, c.at) / PPQ, 3), "length": 0.25, "velocity": 100})).collect();
        let ticks = nbars * map.ticks_per_bar_at(0.0);
        drop(sg);
        let Some(id) = o.ed.add_midi_clip(&tr, 0.0, ticks, Some("Cues"), &[], None, true) else { bail!("Cues is protected") };
        crate::ops_mix::put_notes(o, &id, &notes, &[], false)?;
        o.ed.set_track(&tr, togeda_project::edit::TrackFields { mute: Some(true), ..Default::default() });
        o.ed.commit();
        extra.push(format!("Cues track: {} cues (muted)", plan.cues.len()));
    }
    if !changed && !a.has("cue-track") { o.read_only = true; }
    if crate::json_out() { return Ok(Out::Json(view)); }
    let sg = song(o);
    let mut lines = plan_text(&plan, &|x| cue_bar(&sg, x));
    lines.extend(extra);
    t(lines.join("\n"))
}

// ---------- brief, time ----------

fn brief(o: &mut Open, a: &Args) -> Result<Out> {
    let now = song(o).notes.clone();
    if let Some(f) = a.str("file") {
        let p = resolve(&f);
        let text = std::fs::read_to_string(&p).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow!("ENOENT: no such file or directory, open '{}'", p.display()) } else { anyhow!("{}: {e}", p.display()) })?;
        o.ed.set_song_notes(&text);
    } else if let Some(add) = a.str("add") {
        o.ed.set_song_notes(&format!("{now}{}{add}", if !now.is_empty() && !now.ends_with('\n') { "\n" } else { "" }));
    } else if !a.pos.is_empty() {
        o.ed.set_song_notes(&a.pos.join(" "));
    } else {
        o.read_only = true;
        return t(if now.is_empty() { "no notes yet".to_string() } else { now });
    }
    o.ed.commit();
    t(song(o).notes.clone())
}

fn time(o: &mut Open, a: &Args) -> Result<Out> {
    let op = a.pos.first().map(String::as_str);
    if matches!(op, Some("insert") | Some("delete")) && o.ed.has_written_auto() { bail!("time {}: this project has written automation ranges (from the window), which the Rust CLI doesn't settle yet", op.unwrap()); }
    let sg = song(o);
    match op {
        Some("insert") => {
            let at = tick(&sg, &a.str("at").unwrap_or_default())?;
            let map = sg.tempo.as_ref().unwrap();
            let (len, what) = if a.str("bars").is_some() || a.has("bars") {
                let nb = crate::ops_midi::fnum(a, "bars", "bars")?.unwrap();
                let k = (map.bar_at(at) + 1e-9).floor();
                (map.tick_of_bar(k + js_round(nb)) - map.tick_of_bar(k), format!("{} bar{}", a.str("bars").unwrap_or_else(|| "true".into()), if nb == 1.0 { "" } else { "s" }))
            } else if a.str("seconds").is_some() || a.has("seconds") {
                let sec = crate::ops_midi::fnum(a, "seconds", "seconds")?.unwrap();
                ((map.tick_at(map.frame_at(at) + sec * RATE) - 1e-6).ceil() - at, format!("{} s", a.str("seconds").unwrap_or_else(|| "true".into())))
            } else { bail!("insert: --bars n or --seconds s") };
            if !(len > 0.0) { bail!("insert: nothing to insert"); }
            let at_s = bar(&sg, at);
            drop(sg);
            o.ed.insert_time(at, len);
            t(format!("inserted {what} at {at_s}"))
        }
        Some("delete") => {
            let s0 = tick(&sg, &a.str("from").unwrap_or_default())?;
            let e = tick(&sg, &a.str("to").unwrap_or_default())?;
            if !(e > s0) { bail!("delete: --to must be after --from"); }
            let (bs, be) = (bar(&sg, s0), bar(&sg, e));
            drop(sg);
            o.ed.delete_time(s0, e);
            t(format!("deleted {bs} to {be}"))
        }
        _ => bail!("time <project> insert --at <bar> --bars n | delete --from <bar> --to <bar>"),
    }
}

// ---------- check ----------

fn check(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    let sg = song(o);
    let brief = if a.has("rules") { a.str("rules").unwrap_or_default() } else { sg.notes.clone() };
    let (rules, broken) = crate::check::check_brief(&sg, &brief)?;
    let plan = read_plan(&sg);
    if plan.is_some() && sp(a, "mix").is_some() { bail!("check --mix (hearing a bounce) isn't ported to the Rust CLI yet"); }
    let mut pc: Option<(Vec<String>, Vec<String>)> = None;
    if let Some(p) = &plan {
        let (mut lines, mut br) = crate::check::check_plan(&sg, p)?;
        let reference = match sp(a, "against") { Some(r) => Some(crate::project::open(&r)?.ed.song()), None => None };
        let (pl, pb) = crate::check::check_parts(&sg, p, reference.as_deref(), crate::ops_midi::fnum(a, "repeats", "repeats")?)?;
        lines.extend(pl); br.extend(pb);
        pc = Some((lines, br));
    }
    let (together, rows) = crate::check::together(&sg)?;
    let strs = |v: &[String]| arr(v.iter().map(|x| J::Str(x.clone())).collect());
    if crate::json_out() || a.has("json") {
        let mut f = vec![("rules", strs(&rules)), ("broken", strs(&broken))];
        if let Some((l, b)) = &pc { f.push(("plan", obj(vec![("lines", strs(l)), ("broken", strs(b))]))); }
        f.push(("together", rows));
        return Ok(Out::Json(obj(f)));
    }
    if rules.is_empty() && pc.is_none() && together.is_empty() { return t("no rules in the brief to check (lines like: in scale · bass below C3 · no hats in bars 1-8 · max 4 notes a beat) and no score plan (togeda score)"); }
    let mut out: Vec<String> = vec![];
    if !rules.is_empty() {
        out.push(format!("rules: {}", rules.join(" · ")));
        out.push(if broken.is_empty() { "all kept".into() } else { format!("broken ({}):", broken.len()) });
        out.extend(broken.iter().take(40).map(|x| format!("  {x}")));
    }
    if let Some((l, b)) = &pc {
        out.push("score plan:".into());
        out.extend(l.iter().map(|x| format!("  {x}")));
        out.push(if b.is_empty() { "  all on the plan".into() } else { format!("  off the plan ({}):", b.len()) });
        out.extend(b.iter().take(40).map(|x| format!("    {x}")));
    }
    out.extend(together);
    t(out.join("\n"))
}

// ---------- vary ----------

fn vary(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let r = a.pos.first().cloned().unwrap_or_default();
    let c = crate::view::find_clip(&sg, r.strip_prefix('#').unwrap_or(&r))?.clone();
    let tpb = togeda_project::tempo::ticks_per_bar(sg.sig.0, sg.sig.1);
    let bars = 1f64.max(js_round((c.end_tick - c.span.s) / tpb));
    let Some(ns) = &c.notes else { bail!("clip {} isn't a MIDI clip", c.id) };
    let off = c.span.o / crate::midi::fpt(&sg);
    let before: Vec<crate::gen::NoteIn> = ns.iter().map(|n| crate::gen::NoteIn { pitch: n.p, at: crate::midi::round3((n.t - off) / PPQ), length: crate::midi::round3(n.d / PPQ), velocity: n.v as f64 }).collect();
    drop(sg);
    let f = |k: &str| crate::ops_midi::fnum(a, k, k);
    let v = crate::gen::Vary { busier: f("busier")?, sparser: f("sparser")?, ghosts: f("ghosts")?, accents: sp(a, "accents"), rotate: f("rotate")?, swing: f("swing")?, bar: f("bar")?, seed: f("seed")? };
    let out = crate::gen::vary(&before, &v, bars);
    let add: Vec<Value> = out.iter().map(|n| json!({"pitch": n.pitch, "at": n.at, "length": n.length, "velocity": n.velocity})).collect();
    crate::ops_mix::put_notes(o, &c.id, &add, &[], true)?;
    t(format!("{}: {} notes → {}", c.name, before.len(), out.len()))
}

// ---------- groove (saved parts) ----------

fn groove(o: &mut Open, a: &Args) -> Result<Out> {
    use crate::json::*;
    let verb = a.pos.first().cloned().unwrap_or_default();
    let name = a.pos[1.min(a.pos.len())..].join(" ");
    let jstr = |v: &Value| match v { Value::String(x) => x.clone(), Value::Null => "null".into(), Value::Number(x) => num(x.as_f64().unwrap_or(0.0)), other => other.to_string() };
    if verb == "list" {
        o.read_only = true;
        let l: Vec<String> = crate::gen::saved_patterns().iter().map(|p| format!("{}  {}, {} bars, {} notes  {}", jstr(&p["name"]), jstr(&p["kind"]), jstr(&p["bars"]), p.get("notes").and_then(Value::as_array).map_or(0, |x| x.len()), p.get("tags").and_then(|t| t.get(0)).map_or("undefined".into(), jstr))).collect();
        return t(if l.is_empty() { "no saved parts yet".into() } else { l.join("\n") });
    }
    if verb == "remove" {
        o.read_only = true;
        let f = crate::gen::saved_file(&name);
        return t(if f.exists() { if !crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) { std::fs::remove_file(&f)?; } format!("{name} removed") } else { format!("no saved part {name}") });
    }
    if verb != "save" || name.is_empty() { bail!("groove <project> save <name> --tracks Kick,Snare --bars 9-12"); }
    let names: Vec<String> = a.str("tracks").unwrap_or_default().split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    if names.is_empty() { bail!("--tracks: the tracks to keep, as Kick,Snare,Hat"); }
    let sg = song(o);
    let ts: Vec<togeda_project::types::Track> = names.iter().map(|n| crate::view::find_track(&sg, n).cloned()).collect::<Result<_>>()?;
    let map = sg.tempo.as_ref().unwrap();
    let range = match sp(a, "bars") { Some(b) => b, None => {
        let end = sg.clips.iter().filter(|c| !c.mute && c.lane.is_none()).map(|c| map.frame_at(c.end_tick)).fold(0.0, f64::max);
        format!("1-{}", num(1f64.max(map.bar_at(if end > 0.0 { map.tick_at(end) } else { 0.0 }).ceil())))
    } };
    let js_n = |x: &str| -> f64 { let x = x.trim(); if x.is_empty() { 0.0 } else { x.parse().unwrap_or(f64::NAN) } };
    let parts: Vec<&str> = range.split('-').collect();
    let b0 = js_n(parts[0]);
    let bars_n = parts.get(1).map_or(b0, |x| js_n(x)) - b0 + 1.0;
    let kit = crate::gen::kit_of(&sg);
    let drums = ts.iter().all(|t| t.role.as_deref() == Some("drums") || crate::check::piece_of_track(&t.name).is_some());
    let gm = |p: &str| match p { "kick" => 36, "snare" => 38, "clap" => 39, "rim" => 37, "hat" => 42, "openhat" => 46, "crash" => 49, "ride" => 51, "tom" => 45, "shaker" => 82, "perc" => 75, _ => -1 };
    let mut notes: Vec<(i64, f64, f64, i64)> = vec![];
    for t in &ts {
        let piece = kit.as_ref().and_then(|k| k.iter().find(|x| x.1 == t.name).map(|x| x.0.clone()));
        for x in crate::ops_midi::read_bars(&sg, &t.id, &range)? { notes.push((if drums && piece.is_some() { gm(piece.as_deref().unwrap()) } else { x.p }, x.at, x.length, x.v)); }
    }
    if notes.is_empty() { bail!("no notes on {} in bars {range}", names.join(", ")); }
    let plan = read_plan(&sg);
    let hm = crate::ops_midi::harmony(&sg, None)?;
    let root_at = |b: f64| -> Option<i64> {
        let bar = b0 + b;
        if let Some(h) = plan.as_ref().and_then(|p| chord_at_bar(p, bar)) { return Some(h.root); }
        parse_chord(hm.bars.iter().find(|x| x.bar == bar).map_or("N", |x| x.chord.as_str())).map(|c| c.root)
    };
    let kind = if drums { "drums" } else if ts.iter().all(|t| t.role.as_deref() == Some("bass")) { "bass" } else { "chords" };
    // saved.ts savePart.
    let (mut off, mut vel): (Vec<Vec<f64>>, Vec<Vec<f64>>) = (vec![vec![]; 16], vec![vec![]; 16]);
    for nt in &notes { let st = js_round(nt.1 * 4.0); let slot = (st as i64).rem_euclid(16) as usize; off[slot].push(nt.1 - st / 4.0); vel[slot].push(nt.3 as f64); }
    let median = |v: &Vec<f64>| { if v.is_empty() { 0.0 } else { let mut q = v.clone(); q.sort_by(|a, b| a.partial_cmp(b).unwrap()); q[q.len() / 2] } };
    let all: Vec<f64> = vel.iter().flatten().copied().collect();
    let mean = if all.is_empty() { 100.0 } else { all.iter().sum::<f64>() / all.len() as f64 };
    let feel = obj(vec![("offset", arr(off.iter().map(|v| n(js_round(median(v) * 1000.0) / 1000.0)).collect())),
        ("velocity", arr(vel.iter().map(|v| n(if v.is_empty() { 1.0 } else { js_round((v.iter().sum::<f64>() / v.len() as f64 / mean) * 100.0) / 100.0 })).collect()))]);
    let roots: Option<Vec<Option<i64>>> = (kind != "drums").then(|| (0..bars_n.max(0.0) as usize).map(|b| root_at(b as f64)).collect());
    let made_from = format!("{} bars {range}", o.name);
    let mut f = vec![("name", s(name.clone())), ("source", s("saved")), ("kind", s(kind)), ("style", s("saved")), ("bpm", n(sg.bpm)), ("bars", n(bars_n)),
        ("tags", arr(vec![s(format!("kept from {made_from} ({})", names.join(", ")))])),
        ("notes", arr(notes.iter().map(|x| arr(vec![n(x.0 as f64), n(js_round(x.1 * 1000.0) / 1000.0), n(js_round(x.2 * 1000.0) / 1000.0), n(x.3 as f64)])).collect())),
        ("feel", feel), ("madeFrom", s(made_from.clone())), ("tracks", arr(names.iter().map(|x| s(x.clone())).collect()))];
    if let Some(r) = roots.filter(|r| r.iter().any(Option::is_some)) { f.push(("roots", arr(r.iter().map(|x| x.map_or(J::Null, |v| n(v as f64))).collect()))); }
    let file = crate::gen::saved_file(&name);
    if !crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) { // --dry-run writes no file
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(&file, obj(f).compact())?;
    }
    o.read_only = true;
    t(format!("{name}: {} notes over {} bars from {} kept (togeda pattern <project> \"{name}\", or --feel \"{name}\")", notes.len(), num(bars_n), names.join(", ")))
}
