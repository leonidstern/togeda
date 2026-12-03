//! The music commands of togeda.ts's op table that read and write the plans: plan, score (the plan, --cue-track and a
//! score file through score_file.rs), time and brief.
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
    Op { name: "offer", usage: "offer <project> <#clip | track/plug-in | kit track/pad> [files… | freesound:<id>…] [--cut <file>@<from s>-<to s>]… [--patch <name>]… [--preset <name>]… [--state <file>]… [--now] [--name <name>]… [--why <words>]… [--bars <a>-<b>] [--no-match] [--replace] | --list | --keep <n|name> | --clear", write: true,
        help: "sounds to try in one place, without copies (Leo 2026-11-30, sound options): other audio for a clip (files, Freesound sounds by id, cuts from a take; it keeps its place, length, fades and bars), other files for a kit's pad, or other settings for a plug-in (Omnisphere patches, its own presets, a settings file, --now for what it plays now). Nothing heard changes: the person steps through them with ‹ › while playing (the Clip View, the kit's pad strip, the plug-in card's Claude list) and keeps one. Clip and pad sounds are measured and play at the original's loudness (--no-match: as they are). Up to 8 a place; --name and --why go with the sounds in order; --bars says where to listen. --list shows them, --keep puts one in (as Keep does), --clear takes them off (what plays stays). Use this instead of new tracks, scenes or project copies for a choice of sound", run: crate::ops_offer::offer },
    Op { name: "score", usage: "score <project> --file score.json [--keep] [--no-tidy] | score <project> [--chords \"1=Fmaj9 3=Bbmaj9 4=Am7\" | \"F Bb Am Gm C\"] [--energy \"1=2 3=4 5-8=build 9=9 22=2\"] [--cues 1.75s,4.25s=land | picture] [--add-cues …] [--cue-track] [--clear]", write: true,
        help: "--file: a score file an agent writes as the composer (parts with bar patterns, notes at beats, seconds or cue names, chords voiced by name, swing and velocity per part, rests; generators only where asked: fills, ghosts, vary, feel, takes) rendered into MIDI clips, one per part's track (--keep leaves what's there); a part's group puts its track in that group track (closed), and with no groups asked and 8 or more tracks the tracks that share a name are grouped by themselves (--no-tidy leaves them); its chords, sections and cues become the plan. Without --file, the score plan every generator follows: chords by bar (7ths, 9ths, sus, slash), an energy level 0-10 by bar (or a build between two), and cue hits in seconds (or the picture's cuts); kept in the project; --cue-track writes the cues as notes on a muted Cues track to see on the timeline; check tests the project against it", run: score },
    Op { name: "plan", usage: "plan <project> [--note \"Verse=dark, dry\"] [--means \"dark=1-8\"] [--lock Chorus | 33-40]", write: true,
        help: "the person's plan, to read before every ask: key and tempo, each section's bars, its note for agents (what they wrote after @ in its name: keep to it) sections locked from Claude (a run that changes them is refused), the Words list from Notes and bars kept as what a word means. --note writes a section's note (only when the person asks), --means writes the rest; --lock locks a section (or the sections in some bars) from Claude: only the person unlocks it, in the window", run: plan },
    Op { name: "brief", usage: "brief <project> [<text> | --file <f> | --add <line>]", write: true,
        help: "the plan in the project's Notes (what was asked, the reference, mood, length, sections): show it, write it, or add a line", run: brief },
    Op { name: "check", usage: "check <project> [--rules <text>] [--mix <wav>] [--against <project>] [--repeats 8]", write: true,
        help: "the brief's rules checked against the MIDI (in scale, <part> below/above <note>, no <part> in bars a-b, max n notes a beat, no low voicings) and the score plan: chords by bar, a hit within 30 ms of each cue, each section's energy and its direction at the changes (the MIDI's, and the sound's with --mix, a bounce of the project); with --mix it also writes what it heard into the plan (tension per bar on the plan's scale)", run: check },
    Op { name: "vary", usage: "vary <project> <#clip> [--busier 0-1] [--sparser 0-1] [--ghosts 0-1] [--accents beats|offbeats|shift] [--rotate n] [--swing 0.5-0.67] [--bar n] [--seed n]", write: true,
        help: "a MIDI clip made a little different: busier or sparser, ghost notes, accents moved, rotated by 16ths, swung; --bar n changes only that bar (a fill-ish bar 8)", run: vary },
    Op { name: "groove", usage: "groove <project> save <name> --tracks Kick,Snare,Hat [--bars 9-12] | groove <project> list | groove <project> remove <name>", write: true,
        help: "a part written by hand kept as a pattern the generators reuse (rec 3): pattern <project> <name> plays it again (a pitched part follows the plan's chords), --feel <name> lays its timing and accents on any other pattern; drum tracks of one sound each are kept as General MIDI pieces", run: groove },
    Op { name: "pattern", usage: "pattern <project> <name> [--at <bar>] [--bars n] [--track <name>] [--chords \"F Bb Am7\"] [--feel <take, style or saved part>] [--amount 0-1] [--from <bar of the take> | --loop] [--steps n]", write: true,
        help: "a drummer's take (gmd-…, egmd-…, lean-…) or a part saved by hand (groove save) into a MIDI clip; a saved pitched part follows the score plan's chords (or --chords); drums go onto the project's own drum tracks (Kick, Snare, Hat…) when it has them; --feel lays a drummer's timing and accents on it. Togeda's own generators are gone: write the parts (score --file)", run: pattern },
    Op { name: "tidy", usage: "tidy <project> [--dry] [--no-kit]", write: true,
        help: "groups similar sounds (Leo 2026-11-30, sound groups recs 2 and 4): short one-shot MIDI tracks (an instrument and nothing after it, notes of 2 beats or less, at most 2 a beat; not bass, chords or pads), three or more, become one kit (kit --tracks; a track whose hits ring over 1.5 s stays a track), then tracks that share a name (Whoosh A-D, UI Tap and UI Row) go into closed group tracks; --dry only says what it would do, --no-kit makes groups only. One step for Undo and Revert", run: tidy },
    Op { name: "time", usage: "time <project> insert --at <bar> (--bars n | --seconds s) | time <project> delete --from <bar> --to <bar>", write: true,
        help: "Insert Silence or Delete Time across the whole project: clips, automation, sections and comments move with it (refused while a track is protected)", run: time },
];

fn sp(a: &Args, k: &str) -> Option<String> { a.flags.get(k).cloned().flatten() }

/// togeda.ts barLines(o, songEnd(o)).length - 1: the bars up to the end of the last unmuted clip.
pub fn song_bars(s: &Song) -> usize {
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
    let (note, tension, means, lock, line) = (sp(a, "note").or_else(|| sp(a, "vibe")), sp(a, "tension"), sp(a, "means"), sp(a, "lock"), sp(a, "line"));
    if sp(a, "mark").is_some() { bail!("--mark: marks are gone; leave a comment at the bar instead (togeda comment <project> \"hats in\" --at 9)"); }
    if tension.is_some() || a.has("tension") { bail!("--tension: tension is gone from the plan; write what a section should feel like in its Togeda note (togeda plan <project> --note \"Verse=dark, sparse\")"); }
    if line.is_some() || a.has("line") { bail!("--line: the plan has no line any more (it was tension)"); }
    if a.has("phrase") { bail!("--phrase: phrases are gone"); }
    if note.is_some() || tension.is_some() || means.is_some() || lock.is_some() || line.is_some() {
        let sg = song(o);
        let p = read_page_plan(&sg);
        let mut q: Vec<(String, J)> = match o.ed.doc.get_map("meta").get("scorePlan").and_then(|v| v.into_value().ok()) { Some(v @ loro::LoroValue::Map(_)) => match loro_j(&v) { J::Obj(x) => x, _ => vec![] }, _ => vec![] };
        let mut ms: Vec<_> = sg.markers.iter().cloned().collect();
        ms.sort_by(|a, b| a.tick.partial_cmp(&b.tick).unwrap());
        let section = |name: &str, flag: &str| -> Result<togeda_project::types::Marker> {
            match ms.iter().find(|x| x.name.to_lowercase() == name.to_lowercase()) {
                Some(m) => Ok(m.clone()),
                None => { let names = ms.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", "); bail!("--{flag}: no section \"{name}\" ({})", if names.is_empty() { "none: togeda section".into() } else { names }) }
            }
        };
        let mut notes: Vec<(String, String)> = vec![];
        let mut locks: Vec<String> = vec![];
        if let Some(v) = &note {
            let (name, words) = eq(v, "note")?;
            notes.push((section(&name, "note")?.id, words));
        }
        if let Some(l) = &lock {
            // a section's name, or bars: every section they touch
            if let Ok(m) = section(l, "lock") { locks.push(m.id); } else {
                let (f, to) = bars(l, "lock")?;
                let map = sg.tempo.as_ref().unwrap();
                let (s0, e0) = (map.tick_of_bar(f - 1.0), map.tick_of_bar(to));
                for (i, m) in ms.iter().enumerate() { let end = ms.get(i + 1).map_or(f64::INFINITY, |n| n.tick); if m.tick < e0 && end > s0 { locks.push(m.id.clone()); } }
                if locks.is_empty() { bail!("--lock: no section in bars {l}; lock a section (togeda section <project> <bar> <name> first)"); }
                // a lock covers whole sections: bars before the first one would be left open, so refuse
                if ms.first().is_some_and(|m| s0 < m.tick) { bail!("--lock: bars {l} start before the first section; add a section there first (togeda section <project> {} <name>)", f.max(1.0) as i64); }
            }
        }
        if let Some(tn) = &tension { j_set(&mut q, "energy", energy_j(&parse_energy(tn)?)); }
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
        let changed = tension.is_some() || means.is_some() || line.is_some();
        for (id, w) in &notes { o.ed.set_marker_about(id, Some(w)); }
        if !locks.is_empty() { o.ed.set_marker_no_agent(&locks, true); }
        if changed { write_plan(o, &J::Obj(q)); }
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
    if let Some(f) = a.str("file") {
        let p = crate::ops_midi::home(&f);
        let p = std::path::absolute(&p).unwrap_or(p);
        let text = std::fs::read_to_string(&p).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow!("{0}: ENOENT: no such file or directory, open '{0}'", p.display()) } else { anyhow!("{}: {e}", p.display()) })?;
        let f: Value = serde_json::from_str(&text).map_err(|e| anyhow!("{}: {e}", p.display()))?;
        let lines = crate::score_file::render_score(o, &f, crate::score_file::Opts { replace: !a.has("keep"), tidy: !a.has("no-tidy"), keys: &crate::json::JsKeys::parse(&text) })?;
        return t(lines.join("\n"));
    }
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
        let tr = match sg.tracks.iter().find(|x| x.midi && x.name == "Cues") { Some(x) => x.id.clone(), None => { drop(sg); o.ed.add_midi_track(&crate::util::free_track_name(&o.ed.song(), "Cues"), None, None) } };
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
    if matches!(op, Some("insert") | Some("delete")) { o.ed.settle_auto_all(); }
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
            } else { return Err(crate::util::usage("insert: --bars n or --seconds s")) };
            if !(len > 0.0) { bail!("insert: nothing to insert"); }
            let at_s = bar(&sg, at);
            drop(sg);
            o.ed.insert_time(at, len);
            t(format!("inserted {what} at {at_s}"))
        }
        Some("delete") => {
            let s0 = tick(&sg, &a.str("from").unwrap_or_default())?;
            let e = tick(&sg, &a.str("to").unwrap_or_default())?;
            if !(e > s0) { return Err(crate::util::usage("delete: --to must be after --from")); }
            let (bs, be) = (bar(&sg, s0), bar(&sg, e));
            drop(sg);
            o.ed.delete_time(s0, e);
            t(format!("deleted {bs} to {be}"))
        }
        _ => return Err(crate::util::usage("usage: togeda time <project> insert --at <bar> --bars n | delete --from <bar> --to <bar>")),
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
    // Notes locked for agents stay as they are: they are not varied and not written again (VARY-3).
    let (held, free): (Vec<&togeda_project::types::Note>, Vec<&togeda_project::types::Note>) = ns.iter().partition(|n| n.lk);
    let free_ids: Vec<String> = free.iter().map(|n| n.id.clone()).collect();
    let kept = held.len();
    let before: Vec<crate::gen::NoteIn> = free.iter().map(|n| crate::gen::NoteIn { pitch: n.p, at: crate::midi::round3((n.t - off) / PPQ), length: crate::midi::round3(n.d / PPQ), velocity: n.v as f64 }).collect();
    drop(sg);
    if let Some(x) = sp(a, "accents").filter(|x| !["beats", "offbeats", "shift"].contains(&x.as_str())) { return Err(crate::util::usage(format!("--accents {x}: beats, offbeats or shift"))); }
    let f = |k: &str| crate::ops_midi::fnum(a, k, k);
    // A value out of its range is refused, never clamped or used as given (VARY-4).
    for (k, lo, hi) in [("busier", 0.0, 1.0), ("sparser", 0.0, 1.0), ("ghosts", 0.0, 1.0), ("swing", 0.5, 0.67)] {
        if let Some(x) = f(k)? { crate::util::within(x, lo, hi, &format!("--{k}"), "")?; }
    }
    let v = crate::gen::Vary { busier: f("busier")?, sparser: f("sparser")?, ghosts: f("ghosts")?, accents: sp(a, "accents"), rotate: f("rotate")?, swing: f("swing")?, bar: f("bar")?, seed: f("seed")? };
    let out = crate::gen::vary(&before, &v, bars);
    let add: Vec<Value> = out.iter().map(|n| json!({"pitch": n.pitch, "at": n.at, "length": n.length, "velocity": n.velocity})).collect();
    crate::ops_mix::put_notes(o, &c.id, &add, &free_ids, false)?;
    t(format!("{}: {} notes → {}", c.name, before.len() + kept, out.len() + kept))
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
        if !f.exists() { bail!("no saved part {name} (groove <project> list shows the saved ones)"); }
        if !crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) { std::fs::remove_file(&f)?; }
        return t(format!("{name} removed"));
    }
    if verb != "save" || name.is_empty() { return Err(crate::util::usage("usage: togeda groove <project> save <name> --tracks Kick,Snare --bars 9-12")); }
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

// ---------- pattern (a drummer's take or a saved part into a clip) ----------

/// togeda.ts pattern.
fn pattern(o: &mut Open, a: &Args) -> Result<Out> {
    use crate::patterns::*;
    let Some(name) = a.pos.first().cloned() else { bail!("pattern <project> <name>: togeda patterns lists them") };
    let all = all_patterns();
    let Some(p) = all.iter().find(|x| x.name() == name).or_else(|| all.iter().find(|x| x.name().to_lowercase() == name.to_lowercase())) else {
        let fill = if name.starts_with("gmd-") || name.starts_with("egmd-") || name.starts_with("lean-") { format!(" (togeda patterns fill {} first)", if name.starts_with("egmd-") { "e-gmd" } else if name.starts_with("lean-") { "lean" } else { "groove-midi" }) } else { String::new() };
        bail!("no pattern {name}{fill}; togeda patterns lists them (Togeda's own generators were removed: write the part with score --file)");
    };
    let sg = song(o);
    let at = match a.str("at") { Some(x) => tick(&sg, &x)?, None => 0.0 };
    let bars = match a.str("bars") { Some(b) => num_of(&b, "bars")?, None => p.bars() };
    // score.ts planFor: the plan's chords (or --chords from this bar), by the pattern's bar.
    let plan = read_plan(&sg).unwrap_or_default();
    let first = (sg.tempo.as_ref().unwrap().bar_at(at) + 1e-9).floor() + 1.0;
    let chords = match sp(a, "chords") { Some(c) => parse_chords(&c, first)?, None => plan.chords.clone() };
    let with = ScorePlan { chords, ..plan };
    let chord_at = |b: f64| chord_at_bar(&with, first + b);
    let steps = crate::ops_midi::fnum(a, "steps", "steps")?;
    let beats = sg.sig.0 as f64 * 4.0 / sg.sig.1 as f64;
    let time = (beats, 1f64.max(js_round(steps.unwrap_or(beats * 4.0))));
    let place = Place { bars, chord_at: (!with.chords.is_empty()).then_some(&chord_at as &dyn Fn(f64) -> Option<Harm>), time: Some(time), from: crate::ops_midi::fnum(a, "from", "from")?,
        looped: a.has("loop"), feel: sp(a, "feel"), amount: crate::ops_midi::fnum(a, "amount", "amount")? };
    let (notes, credits) = make_notes(p, &place)?;
    let kit = if p.kind() == "drums" && !a.has("track") { crate::gen::kit_of(&sg) } else { None };
    let mut placed: Vec<(String, Vec<crate::gen::NoteIn>)> = vec![];
    let mut said: Vec<String> = vec![];
    if let Some(kit) = &kit {
        let r = route_drums(&notes, kit);
        placed = r.by_track;
        if !r.moved.is_empty() { said.push(format!("played on the kit's own tracks: {} (no track of their own)", r.moved.join(", "))); }
        if !r.dropped.is_empty() { said.push(format!("left out: {} (no track for them in the kit)", r.dropped.join(", "))); }
    } else {
        let tn = a.str("track").unwrap_or_else(|| match p.kind() { "bass" => "Bass", "chords" => "Chords", "arp" => "Arp", "drums" => "Drums", _ => "undefined" }.to_string());
        placed.push((tn, notes));
    }
    drop(sg);
    let mut out: Vec<String> = vec![];
    for (tn, ns) in &placed {
        let found = song(o).tracks.iter().find(|x| x.midi && x.name.to_lowercase() == tn.to_lowercase()).map(|x| x.id.clone());
        let t = match found {
            Some(t) => t,
            None => { let id = o.ed.add_midi_track(&crate::util::free_track_name(&o.ed.song(), tn), None, None); if let Some(r) = crate::ops_mix::guess_role(tn) { o.ed.set_track_role(&id, Some(r)); } id }
        };
        let sg = song(o);
        let tr = sg.tracks.iter().find(|x| x.id == t).unwrap().clone();
        if !tr.midi { bail!("{} is an audio track: MIDI clips go on MIDI tracks (togeda midi-track)", tr.name); }
        if !(bars > 0.0) { return Err(crate::util::usage(format!("bars {}: more than 0", num(bars)))); }
        let ticks = bars * sg.tempo.as_ref().unwrap().ticks_per_bar_at(at);
        drop(sg);
        let cname = if kit.is_some() { format!("{} ({tn})", p.name()) } else { p.name().to_string() };
        let Some(id) = o.ed.add_midi_clip(&t, at, ticks, Some(&cname), &[], None, true) else { bail!("{} is protected", tr.name) };
        if !ns.is_empty() {
            let add: Vec<Value> = ns.iter().map(|n| json!({"pitch": n.pitch, "at": n.at, "length": n.length, "velocity": n.velocity})).collect();
            crate::ops_mix::put_notes(o, &id, &add, &[], false)?;
        }
        let sg = song(o);
        out.push(format!("{} on {} at {}, {} bar{}, {} notes  #{id}", p.name(), tr.name, bar(&sg, at), num(bars), if bars == 1.0 { "" } else { "s" }, ns.len()));
    }
    for c in &credits {
        let have = song(o).notes.clone();
        if !have.contains(c.as_str()) { o.ed.set_song_notes(&format!("{have}{}{c}", if !have.is_empty() && !have.ends_with('\n') { "\n" } else { "" })); }
        let cf = o.dir.join("Credits.txt");
        let text = std::fs::read_to_string(&cf).unwrap_or_default();
        if !crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) && (!cf.exists() || !text.contains(c.as_str())) { use std::io::Write; std::fs::OpenOptions::new().create(true).append(true).open(&cf)?.write_all(format!("{c}\n").as_bytes())?; }
    }
    if !credits.is_empty() { o.ed.commit(); }
    if !with.chords.is_empty() && p.source() == "saved" { out.push(if sp(a, "chords").is_some() { "follows the chords given with --chords" } else { "follows the plan's chords" }.into()); }
    out.extend(said);
    if !credits.is_empty() { out.push("credit kept in the Notes and Credits.txt".into()); }
    t(out.join("\n"))
}

// ---------- tidy (groups by name family; the kit part needs a print) ----------

/// togeda.ts tidy. Making the kit prints each source through togeda-render, which this CLI doesn't run yet:
/// that part is refused (--no-kit makes the groups alone).
fn tidy(o: &mut Open, a: &Args) -> Result<Out> {
    use crate::kit_tracks::{make_groups, tidy_plan};
    let rows = |o: &Open| o.ed.song().tracks.iter().filter(|t| t.parent.is_none() && t.kind == "audio").count();
    let name = |o: &Open, id: &str| o.ed.song().tracks.iter().find(|t| t.id == id).map_or(id.to_string(), |t| t.name.clone());
    let before = rows(o);
    let plan = tidy_plan(&o.ed.song(), !a.has("no-kit"));
    let nothing = "nothing to tidy: no one-shots for a kit and no tracks that share a name";
    if a.has("dry") {
        o.read_only = true;
        if plan.kit.is_none() && plan.groups.is_empty() { return t(nothing); }
        let mut out: Vec<String> = vec![];
        if let Some((k, ids)) = &plan.kit { out.push(format!("{k} (kit): {}  (one-shots by their notes; each is printed and a track ringing over 1.5 s stays a track)", ids.iter().map(|i| name(o, i)).collect::<Vec<_>>().join(", "))); }
        for (g, ids) in &plan.groups { out.push(format!("{g} (group): {}", ids.iter().map(|i| name(o, i)).collect::<Vec<_>>().join(", "))); }
        if !plan.kept.is_empty() { out.push(format!("kept: {}", plan.kept.iter().map(|i| name(o, i)).collect::<Vec<_>>().join(", "))); }
        return t(out.join("\n"));
    }
    let had: Vec<String> = o.ed.song().tracks.iter().map(|t| t.id.clone()).collect();
    let mut out: Vec<String> = vec![];
    if let Some((k, ids)) = &plan.kit { out.extend(crate::ops_kit::kit_from_tracks(o, ids, k, true)?.0); }
    let after = tidy_plan(&o.ed.song(), false);
    out.extend(make_groups(o, &after.groups));
    if out.is_empty() { o.read_only = true; return t(nothing); }
    o.ed.commit();
    let kept: Vec<String> = tidy_plan(&o.ed.song(), false).kept.into_iter().filter(|id| had.contains(id)).collect();
    let mut lines = vec![format!("tidy: {before} tracks → {}", rows(o))];
    lines.extend(out);
    if !kept.is_empty() { lines.push(format!("kept: {}", kept.iter().map(|i| name(o, i)).collect::<Vec<_>>().join(", "))); }
    t(lines.join("\n"))
}
