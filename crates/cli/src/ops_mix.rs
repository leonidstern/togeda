//! More commands from `togeda.ts`, model work only: comments, mixing and routing. Same words as the Node CLI.
use crate::args::Args;
use crate::json::*;
use crate::ops_core::{Op, Out};
use crate::project::Open;
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use togeda_project::edit::{auto::{auto_clamp, AutoPut}, notes::NotePut, ClipFields, SEND_OFF_DB};
use togeda_project::tempo::PPQ;

fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }
fn song(o: &Open) -> std::rc::Rc<togeda_project::Song> { o.ed.song() }
/// `by(a, o)`: --by, --agent, else the run's agent.
fn by(a: &Args, o: &Open) -> String { a.str("by").or_else(|| a.str("agent")).unwrap_or_else(|| o.agent.clone()) }
fn letter(i: usize) -> char { (b'A' + i as u8) as char }
fn names_of(o: &Open, ids: &[String]) -> Vec<String> { let s = song(o); ids.iter().map(|i| track_by_id(&s, i).map_or("undefined".to_string(), |t| t.name.clone())).collect() }
fn track_list(o: &Open, list: &str) -> Result<Vec<String>> { list.split(',').map(|x| find_track(&song(o), x.trim()).map(|t| t.id.clone())).collect() }

pub const OPS2: &[Op] = &[
    Op { name: "return", usage: "return <project>", write: true, help: "a new return track (up to 4), named Return A to Return D", run: return_op },
    Op { name: "comment", usage: "comment <project> <words> [--track <track>] [--at <bar>] [--to <bar>] [--notes <#clip>[:id,id]] [--fx <n> --track <track>] [--spot x,y[,w,h] --at <bar>] [--suggest] | comment <project> --edit <id> <new words> | comment <project> --delete <id>", write: true,
        help: "a comment from the agent: on a track's bars, a moment, the whole project, some notes of a MIDI clip (--notes), a plug-in (--fx) or a spot on the picture's frame (--spot, parts of the frame from its top left); --suggest: a change you propose there, which the person can tap Do It on; --edit changes and --delete removes one of the agent's own comments or replies by its id (never a person's)", run: comment },
    Op { name: "reply", usage: "reply <project> <comment id> <words> [--done | --reopen] [--progress <what you're on>] [--choice <A> [--hint <why>] --choice <B> … --recommend A]", write: true,
        help: "an answer in a comment's thread, under the agent's name: --done resolves it, --reopen opens a resolved thread again (words optional); --progress shows what you're on until you answer; --choice asks with 2-6 choices to tap", run: reply },
    Op { name: "gain", usage: "gain <project> <#clip…> <dB -60..36>", write: true, help: "clip gain", run: gain },
    Op { name: "send", usage: "send <project> <track> [<return> <dB up to 12>|off] [--pre]", write: true,
        help: "a track's sends to the returns (A-D, by letter, number or name): list (no return), set one's level in dB (pre-fader with --pre), or off", run: send },
    Op { name: "route", usage: "route <project> <track> [--output <track|group|return|main>]", write: true,
        help: "a track's Output (Pro Tools' word): where it plays into, a group, another track, a return (by name or letter A-D), or Main; no flag says where it plays now", run: route },
    Op { name: "group", usage: "group <project> <name> <track,track…> | group <project> --ungroup <group>", write: true,
        help: "a group track (Logic's summing stack, Cmd+G): the tracks play into it, nested under it; --ungroup puts them back where it was", run: group },
    Op { name: "vca", usage: "vca <project> <name> <track,track…>", write: true,
        help: "a VCA (fader only): its volume moves the tracks' faders together, their balance kept; set it with `mix <project> <vca> --volume`", run: vca },
    Op { name: "mix-group", usage: "mix-group <project> <name> <track,track…> | mix-group <project> --delete <name>", write: true,
        help: "a mix group (Pro Tools): volume (relative), mute, solo and selection linked, not pan or Output", run: mix_group },
    Op { name: "midi-track", usage: "midi-track <project> <name> [--after <track>] [--role drums|bass|chords|lead|pad|none]", write: true,
        help: "a new MIDI track (notes play a test tone for now); its role from --role, else from its name", run: midi_track },
    Op { name: "midi", usage: "midi <project> <track> --at <bar> [--bars n] [--notes json | --file notes.json] [--name n] [--loop beats]", write: true,
        help: "a MIDI clip with notes (pitch C3 = middle C, at and length in beats from its start); --loop repeats its first beats to its end; refused where a MIDI clip already is (add notes to that one)", run: midi },
    Op { name: "notes", usage: "notes <project> <#clip> [--ids id,id] [--add json | --file notes.json] [--remove id,id] [--clear]", write: true,
        help: "a MIDI clip's notes: read (no flags; --ids: only those, as a comment on notes names them), add, remove or replace (--clear --add); notes added past the clip's end lengthen it to the next bar line (refused if another clip is in the way)", run: notes },
    Op { name: "auto", usage: "auto <project> <track|main> [vol|pan|<plug-in>/<parameter>] [<bar>=<value>[!]…] [--clear] [--from <bar> --to <bar>] [--shape duck|ramp|sine|triangle|saw|square --from <bar> --to <bar> [--every 1/4] [--low v --high v | --depth v] [--start v --end v]]", write: true,
        help: "automation: volume (dB), pan (-1..1) or any plug-in parameter (0..1, as \"Pro-Q 3/Gain\" or \"1/gain\"): list, put points (5=-6 9.3=0; 5=-6! holds it until the next point, which jumps), clear all or a range; no lane lists the track's lanes; --shape draws a duck (sidechain pump), a ramp (a riser, a filter opening) or an LFO over a range", run: auto },
    Op { name: "warp", usage: "warp <project> <#clip…> on|off [--bpm <its tempo>] [--mode complex|repitch|beats] [--transpose -48..48] [--formants]", write: true,
        help: "Warp on a clip (it follows the project's tempo from its own --bpm), its mode and transpose", run: warp },
];

fn return_op(o: &mut Open, _: &Args) -> Result<Out> {
    let n = song(o).returns.len();
    if n >= 4 { bail!("{n} returns already (the most)"); }
    let name = crate::util::free_return_name(&song(o));
    o.ed.add_return(&name);
    t("return added")
}

fn gain(o: &mut Open, a: &Args) -> Result<Out> {
    let mut pos = a.pos.clone();
    let last = pos.pop();
    let db = num_of(last.as_deref().unwrap_or("undefined"), "dB")?;
    if pos.is_empty() { return Err(crate::util::usage("usage: togeda gain <project> <#clip…> <dB>")); }
    let db = crate::util::within(db, -60.0, 36.0, "clip gain", " dB")?;
    for p in &pos {
        let id = find_clip(&song(o), p.strip_prefix('#').unwrap_or(p))?.id.clone();
        o.ed.set_clip(&id, ClipFields { gain_db: Some(db), ..Default::default() });
    }
    t(format!("{} clip(s) at {} dB", pos.len(), num(db)))
}

fn send(o: &mut Open, a: &Args) -> Result<Out> {
    let (tname, rref, level) = (a.pos.first(), a.pos.get(1), a.pos.get(2));
    let sg = song(o);
    let tr = find_track(&sg, tname.map_or("", |x| x))?.clone();
    let rets: Vec<_> = sg.returns.clone();
    drop(sg);
    let show = |o: &Open| -> String {
        let sg = song(o);
        let tr = track_by_id(&sg, &tr.id).unwrap();
        let l: Vec<String> = rets.iter().enumerate().map(|(i, r)| {
            let on = match tr.sends.get(&r.id) { Some(v) if v.0 > SEND_OFF_DB => format!("{} dB{}", num(v.0), if v.1 { " pre" } else { "" }), _ => "off".into() };
            format!("{} {}: {on}", letter(i), r.name)
        }).collect();
        if l.is_empty() { "no returns (togeda return <project>)".into() } else { l.join("\n") }
    };
    let Some(rref) = rref else { o.read_only = true; return t(show(o)); };
    let one = |s: &str| s.chars().count() == 1;
    let ri: Option<usize> = if one(rref) && rref.chars().all(|c| matches!(c, 'A'..='D' | 'a'..='d')) { Some((rref.to_ascii_uppercase().as_bytes()[0] - b'A') as usize) }
        else if one(rref) && rref.chars().all(|c| c.is_ascii_digit()) { (rref.parse::<usize>().unwrap()).checked_sub(1) }
        else { rets.iter().position(|r| r.name.to_lowercase() == rref.to_lowercase()) };
    let Some(r) = ri.and_then(|i| rets.get(i)) else {
        bail!("no return {rref}; there are: {}", if rets.is_empty() { "none (togeda return <project>)".to_string() } else { rets.iter().enumerate().map(|(i, x)| format!("{} {}", letter(i), x.name)).collect::<Vec<_>>().join(", ") });
    };
    if r.id == tr.id { bail!("{} can't send to itself", tr.name); }
    let Some(level) = level else { return Err(crate::util::usage("send: a level in dB, or off")) };
    if level == "off" { o.ed.set_send(&tr.id, &r.id, f64::NEG_INFINITY, false); }
    else {
        // A level change keeps the send's pre/post unless --pre is given (SEND-3).
        let pre = a.has("pre") || track_by_id(&song(o), &tr.id).and_then(|x| x.sends.get(&r.id).map(|v| v.1)).unwrap_or(false);
        let db = num_of(level, "dB")?;
        if db > 12.0 { return Err(crate::util::usage("a send level is up to +12 dB")); }
        o.ed.set_send(&tr.id, &r.id, db, pre);
    }
    t(show(o))
}

fn route(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let tr = find_track(&sg, a.pos.first().map_or("", |x| x))?.clone();
    let where_ = |o: &Open, id: &str| -> String {
        let sg = song(o);
        let x = track_by_id(&sg, id).unwrap();
        let to = x.out.as_deref().and_then(|out| sg.tracks.iter().chain(sg.returns.iter()).find(|y| y.id == out))
            .or_else(|| x.parent.as_deref().filter(|_| x.out.as_deref().is_none_or(str::is_empty)).and_then(|p| sg.tracks.iter().find(|y| y.id == p)));
        to.map_or("Main".into(), |y| y.name.clone())
    };
    drop(sg);
    let Some(want) = a.str("output") else { o.read_only = true; return t(format!("{} → {}", tr.name, where_(o, &tr.id))); };
    // A return letter A-D names the return, as `send` does (ROUTE-2).
    let letter_return = (want.chars().count() == 1 && want.chars().all(|c| matches!(c, 'A'..='D' | 'a'..='d'))).then(|| (want.to_ascii_uppercase().as_bytes()[0] - b'A') as usize);
    let to = if want.to_lowercase() == "main" { None }
        else if let Some(r) = letter_return.and_then(|i| song(o).returns.get(i).map(|r| r.id.clone())) { Some(r) }
        else if letter_return.is_some() && !song(o).tracks.iter().any(|x| x.name == want) { return Err(crate::ops_project::CliError("not_found", format!("no return {want} (togeda return <project> adds one)")).into()); }
        else { Some(find_track(&song(o), &want)?.id.clone()) };
    if to.as_deref() == Some(tr.id.as_str()) { bail!("{} can't play into itself", tr.name); }
    if tr.kind != "audio" || tr.vca { bail!("{} has no Output to set", tr.name); }
    if let Some(to) = to.as_deref() {
        // Where each track plays: its Output, else its group. A way back to this track is a feedback loop.
        let sg = song(o);
        let next = |id: &str| sg.tracks.iter().find(|y| y.id == id).and_then(|y| y.out.clone().filter(|x| !x.is_empty()).or_else(|| y.parent.clone()));
        let (mut at, mut k) = (Some(to.to_string()), 0);
        while let Some(cur) = at {
            if cur == tr.id || k > 64 { bail!("{} → {} would be a feedback loop ({} plays back into {})", tr.name, track_by_id(&sg, to).map_or("it", |x| x.name.as_str()), track_by_id(&sg, to).map_or("it", |x| x.name.as_str()), tr.name); }
            at = next(&cur);
            k += 1;
        }
    }
    o.ed.set_audio_to(&tr.id, to.as_deref());
    t(format!("{} → {}", tr.name, where_(o, &tr.id)))
}

fn group(o: &mut Open, a: &Args) -> Result<Out> {
    if let Some(u) = a.str("ungroup") {
        let g = find_track(&song(o), &u)?.clone();
        if !g.group { bail!("{} isn't a group track", g.name); }
        o.ed.ungroup(&g.id);
        return t(format!("{} ungrouped", g.name));
    }
    let (Some(name), Some(list)) = (a.pos.first(), a.pos.get(1)) else { return Err(crate::util::usage("usage: togeda group <project> <name> <track,track…>")) };
    let ids = track_list(o, list)?;
    {
        let sg = song(o);
        let bad: Vec<String> = ids.iter().filter_map(|id| track_by_id(&sg, id)).filter(|x| x.vca || sg.returns.iter().any(|r| r.id == x.id)).map(|x| format!("{} ({})", x.name, if x.vca { "a VCA" } else { "a return" })).collect();
        if !bad.is_empty() { bail!("VCAs and returns can't be grouped: {}", bad.join(", ")); }
    }
    let name = &crate::util::free_track_name(&song(o), name);
    let Some(_) = o.ed.group_tracks(&ids, name, false) else { bail!("couldn't group them (VCAs and returns can't be grouped; groups nest at most a few levels deep)") };
    let sg = song(o);
    t(format!("group {name}: {}", sg.tracks.iter().filter(|x| ids.contains(&x.id)).map(|x| x.name.clone()).collect::<Vec<_>>().join(", ")))
}

fn vca(o: &mut Open, a: &Args) -> Result<Out> {
    let (Some(name), Some(list)) = (a.pos.first(), a.pos.get(1)) else { return Err(crate::util::usage("usage: togeda vca <project> <name> <track,track…>")) };
    let ids = track_list(o, list)?;
    let name = &crate::util::free_track_name(&song(o), name);
    let Some(id) = o.ed.add_vca(&ids, name) else { bail!("couldn't make it (VCAs follow audio, MIDI and group tracks, not returns or other VCAs)") };
    let sg = song(o);
    let members: Vec<String> = sg.tracks.iter().filter(|x| x.vca_of.as_deref() == Some(id.as_str())).map(|x| x.id.clone()).collect();
    t(format!("VCA {name} over {}", names_of(o, &members).join(", ")))
}

fn mix_group(o: &mut Open, a: &Args) -> Result<Out> {
    if let Some(d) = a.str("delete") {
        let sg = song(o);
        let Some(g) = sg.mix_groups.iter().find(|x| x.name == d).cloned() else {
            bail!("no mix group \"{d}\": {}", if sg.mix_groups.is_empty() { "none".to_string() } else { sg.mix_groups.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", ") });
        };
        drop(sg);
        o.ed.delete_mix_group(&g.id);
        return t(format!("mix group {} deleted (its tracks stay)", g.name));
    }
    let (Some(name), Some(list)) = (a.pos.first(), a.pos.get(1)) else { return Err(crate::util::usage("usage: togeda mix-group <project> <name> <track,track…>")) };
    let ids = track_list(o, list)?;
    if let Some(g) = song(o).mix_groups.iter().find(|g| g.name.to_lowercase() == name.to_lowercase()) { return Err(crate::util::usage(format!("a mix group named \"{}\" exists: pick another name, or --delete it first", g.name))); }
    let Some(id) = o.ed.add_mix_group(&ids, name) else { bail!("no tracks") };
    let sg = song(o);
    let members: Vec<String> = sg.tracks.iter().filter(|x| x.mix.as_deref() == Some(id.as_str())).map(|x| x.id.clone()).collect();
    t(format!("mix group {name}: {}", names_of(o, &members).join(", ")))
}

// ---------- comments ----------

fn comment(o: &mut Open, a: &Args) -> Result<Out> {
    if a.has("edit") || a.has("delete") {
        if a.has("edit") && a.has("delete") { return Err(crate::util::usage("comment: --edit or --delete, not both")); }
        let other = ["at", "to", "track", "notes", "fx", "spot", "suggest"].iter().find(|k| a.has(k));
        if let Some(k) = other { return Err(crate::util::usage(format!("comment --{}: a comment's place and kind can't change (--{k} is for a new comment)", if a.has("edit") { "edit" } else { "delete" }))); }
        let by = by(a, o);
        let r = if a.has("edit") {
            let Some(Some(id)) = a.flags.get("edit") else { return Err(crate::util::usage("comment --edit <id> <new words>")) };
            o.ed.agent_edit(&by, id, &a.pos.join(" "))?
        } else {
            let Some(Some(id)) = a.flags.get("delete") else { return Err(crate::util::usage("comment --delete <id>")) };
            if !a.pos.is_empty() { return Err(crate::util::usage(format!("comment --delete {id}: no words (these aren't a comment: {})", a.pos.join(" ")))); }
            o.ed.agent_delete(&by, id)?
        };
        o.comments_changed = true;
        return t(r);
    }
    let words = a.pos.join(" ");
    if a.has("to") && !a.has("at") { return Err(crate::util::usage("comment --to <bar>: and --at <bar>, where the range starts")); }
    let sg = song(o);
    let anchor: Value = if let Some(n) = a.str("notes") {
        let (rf, list) = match n.split_once(':') { Some((r, l)) => (r.to_string(), Some(l.to_string())), None => (n.clone(), None) };
        let c = find_clip(&sg, rf.strip_prefix('#').unwrap_or(&rf))?;
        let Some(notes) = &c.notes else { bail!("comment --notes: #{} isn't a MIDI clip", c.id) };
        let ids: Vec<String> = match list.as_deref().filter(|l| !l.is_empty()) { Some(l) => l.split(',').filter(|x| !x.is_empty()).map(str::to_string).collect(), None => notes.iter().map(|n| n.id.clone()).collect() };
        let gone: Vec<&String> = ids.iter().filter(|id| !notes.iter().any(|n| &n.id == *id)).collect();
        if ids.is_empty() || !gone.is_empty() {
            return Err(crate::ops_project::CliError(if ids.is_empty() { "failed" } else { "not_found" }, format!("comment --notes: {} (togeda notes lists them)", if ids.is_empty() { format!("#{} has no notes", c.id) } else { format!("no note {} in #{}", gone.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", "), c.id) })).into());
        }
        json!({"k": "clip", "clip": c.id, "dt": 0, "dl": null, "piece": {"k": "notes", "ids": ids}})
    } else if let Some(fx) = a.str("fx") {
        let Some(tr) = a.str("track") else { return Err(crate::util::usage("comment --fx <n>: and --track, whose plug-in")) };
        let t = if tr.to_lowercase() == "main" { sg.main.clone().ok_or_else(|| anyhow!("no Main"))? } else { find_track(&sg, &tr)?.clone() };
        let i = num_of(&fx, "fx")?;
        let f = if i >= 1.0 && i.fract() == 0.0 { t.fx.get(i as usize - 1) } else { None };
        let Some(f) = f else { return Err(crate::ops_project::CliError("not_found", format!("comment --fx: {} has no plug-in {fx} (togeda fx lists them)", t.name)).into()) };
        let s = match a.str("at") { Some(x) => tick(&sg, &x)?, None => 0.0 };
        json!({"k": "time", "s": s, "e": null, "track": t.id, "piece": {"k": "fx", "slot": f.key, "name": f.name}})
    } else if let Some(sp) = a.str("spot") {
        let n: Vec<f64> = sp.split(',').map(js_number).collect();
        if sg.picture.video.is_none() { bail!("comment --spot: the project has no picture"); }
        if !(n.len() == 2 || n.len() == 4) || n.iter().any(|x| !(*x >= 0.0 && *x <= 1.0)) || (n.len() == 4 && (n[0] + n[2] > 1.0 || n[1] + n[3] > 1.0)) {
            return Err(crate::util::usage("comment --spot x,y or x,y,w,h: parts of the picture from its top left, 0 to 1"));
        }
        let Some(at) = a.str("at") else { return Err(crate::util::usage("comment --spot: and --at <bar>, the frame it's on")) };
        json!({"k": "time", "s": tick(&sg, &at)?, "e": null, "track": null, "piece": {"k": "spot", "x": n[0], "y": n[1], "w": n.get(2).copied().unwrap_or(0.0), "h": n.get(3).copied().unwrap_or(0.0)}})
    } else if let Some(at) = a.str("at") {
        if let Some(to) = a.str("to") {
            if tick(&sg, &to)? <= tick(&sg, &at)? { return Err(crate::util::usage(format!("comment --to {to}: a range ends after where it starts (--at {at})"))); }
        }
        let e = match a.str("to") { Some(x) => json!(tick(&sg, &x)?), None => Value::Null };
        let tr = match a.str("track") { Some(x) => json!(find_track(&sg, &x)?.id), None => Value::Null };
        json!({"k": "time", "s": tick(&sg, &at)?, "e": e, "track": tr})
    } else if let Some(x) = a.str("track") {
        json!({"k": "time", "s": 0, "e": null, "track": find_track(&sg, &x)?.id, "piece": {"k": "track"}})
    } else { json!({"k": "song"}) };
    drop(sg);
    let by = by(a, o);
    let id = o.ed.agent_comment(&by, &words, &anchor, a.has("suggest"))?;
    o.comments_changed = true;
    t(format!("comment {id}"))
}

fn reply(o: &mut Open, a: &Args) -> Result<Out> {
    let (id, words) = (a.pos.first().cloned().unwrap_or_else(|| "undefined".into()), a.pos.iter().skip(1).cloned().collect::<Vec<_>>());
    let by = by(a, o);
    let reopen = a.has("reopen");
    if reopen && (a.has("done") || a.has("resolve")) { return Err(crate::util::usage("reply: --reopen and --done say opposite things")); }
    if reopen && a.has("progress") { return Err(crate::util::usage("reply: --reopen with --progress: do one, then the other")); }
    if let Some(Some(p)) = a.flags.get("progress") {
        if !words.is_empty() { return Err(crate::util::usage(format!("reply --progress: the line is one value (\"{p}\"); these words aren't a reply: {}", words.join(" ")))); }
        let r = o.ed.agent_progress(&by, &id, p)?;
        o.comments_changed = true;
        return t(r);
    }
    if a.flags.get("progress").is_some() { /* a bare --progress is `true`, not a string: falls through as in JS */ }
    let mut choices: Vec<(String, Option<String>)> = vec![];
    for (k, v) in &a.order {
        match (k.as_str(), v) {
            ("choice", Some(v)) => choices.push((v.clone(), None)),
            ("hint", Some(v)) => if let Some(l) = choices.last_mut() { l.1 = Some(v.clone()); },
            _ => {}
        }
    }
    let rec = a.flags.get("recommend").and_then(|v| v.clone()).map(|r| r.trim().to_string()).unwrap_or_default();
    let recommend: Option<i64> = if rec.is_empty() { None } else if rec.len() == 1 && rec.chars().all(|c| matches!(c, 'A'..='F' | 'a'..='f')) { Some((rec.to_ascii_uppercase().as_bytes()[0] - b'A') as i64) } else { Some(choices.iter().position(|c| c.0 == rec || togeda_project::edit::agent::clean_choice(&c.0) == rec).map_or(-1, |i| i as i64)) };
    if let Some(r) = recommend { if r < 0 || r as usize >= choices.len() { return Err(crate::util::usage(format!("reply: --recommend {rec} isn't one of the choices"))); } }
    let tail = ["done", "resolve", "reopen"].iter().filter_map(|k| a.flags.get(*k).and_then(|v| v.clone())).next().unwrap_or_default();
    let said = words.iter().cloned().chain(std::iter::once(tail)).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    if reopen && said.is_empty() {
        if !o.ed.agent_reopen(&id)? { return crate::util::nothing_because(format!("{id} is already open: nothing to reopen")); }
        o.comments_changed = true;
        return t(format!("reopened {id}"));
    }
    let mut r = o.ed.agent_reply(&by, &id, &said, a.has("done") || a.has("resolve"), &choices, recommend.map(|r| r as usize))?;
    if reopen && o.ed.agent_reopen(&id)? { r.push_str(" and reopened it"); }
    o.comments_changed = true;
    t(r)
}

// ---------- MIDI ----------

pub(crate) const DRUMS: &[(&str, i64)] = &[("kick", 36), ("kick 2", 35), ("rim", 37), ("snare", 38), ("clap", 39), ("snare 2", 40), ("tom 3", 43), ("floor tom", 41), ("hat", 42), ("closed hat", 42), ("pedal hat", 44),
    ("tom 2", 47), ("open hat", 46), ("tom 1", 50), ("high tom", 50), ("mid tom", 47), ("low tom", 45), ("crash", 49), ("ride", 51), ("china", 52), ("ride bell", 53), ("tambourine", 54),
    ("splash", 55), ("cowbell", 56), ("crash 2", 57), ("shaker", 70), ("conga high", 62), ("conga low", 64)];
fn drum_name(p: i64) -> Option<&'static str> {
    Some(match p { 35 => "kick 2", 36 => "kick", 37 => "rim", 38 => "snare", 39 => "clap", 40 => "snare 2", 41 => "floor tom", 42 => "hat", 43 => "tom 3", 44 => "pedal hat", 45 => "low tom", 46 => "open hat", 47 => "tom 2", 48 => "tom 2b",
        49 => "crash", 50 => "tom 1", 51 => "ride", 52 => "china", 53 => "ride bell", 54 => "tambourine", 55 => "splash", 56 => "cowbell", 57 => "crash 2", 62 => "conga high", 64 => "conga low", 70 => "shaker", _ => return None })
}
const SHOWN: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
fn pitch_name(p: i64) -> String { format!("{}{}", SHOWN[p.rem_euclid(12) as usize], p.div_euclid(12) - 2) }

/// midiOps.ts pitchOf: a name ("C3", "F#2", "Bb1"), a drum's name, or 0-127.
pub(crate) fn pitch_of(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|f| f.fract() == 0.0 && (0.0..=127.0).contains(f)).map(|f| f as i64),
        Value::String(s) => {
            let key = s.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some((_, d)) = DRUMS.iter().find(|(k, _)| *k == key) { return Some(*d); }
            let b: Vec<char> = s.trim().chars().collect();
            let mut i = 0;
            if b.is_empty() || !matches!(b[0], 'A'..='G' | 'a'..='g') {
                return if !s.trim().is_empty() && s.trim().chars().all(|c| c.is_ascii_digit()) { pitch_of(&Value::from(s.trim().parse::<f64>().ok()?)) } else { None };
            }
            let base = match b[0].to_ascii_uppercase() { 'C' => 0, 'D' => 2, 'E' => 4, 'F' => 5, 'G' => 7, 'A' => 9, _ => 11 };
            i += 1;
            let acc = match b.get(i) { Some('#' | '♯') => { i += 1; 1 } Some('b' | '♭') => { i += 1; -1 } _ => 0 };
            let rest: String = b[i..].iter().collect();
            let oct: i64 = rest.parse().ok().filter(|_| !rest.is_empty() && rest.chars().enumerate().all(|(k, c)| c.is_ascii_digit() || (k == 0 && c == '-')))?;
            let p = base + acc + (oct + 2) * 12;
            (0..=127).contains(&p).then_some(p)
        }
        _ => None,
    }
}
pub(crate) fn js_str(v: &Value) -> String { match v { Value::Null => "null".into(), Value::String(s) => s.clone(), Value::Number(n) => num(n.as_f64().unwrap_or(0.0)), x => x.to_string() } }
fn jnum(v: &Value, k: &str) -> Option<f64> { v.get(k).and_then(Value::as_f64) }

const PLAYS: &[(&str, Option<&str>, Option<(f64, f64)>)] = &[("all", None, None), ("first", Some("first"), None), ("later", Some("later"), None), ("1of2", None, Some((2.0, 1.0))), ("2of2", None, Some((2.0, 2.0))),
    ("1of4", None, Some((4.0, 1.0))), ("4of4", None, Some((4.0, 8.0))), ("3of4", None, Some((4.0, 7.0)))];

/// midiOps.ts noteExtras: a note's chance, range, repeats and plays, checked.
pub(crate) fn note_extras(n: &Value, i: usize) -> Result<(Option<f64>, Option<f64>, Option<Value>)> {
    let k = i + 1;
    let chance = jnum(n, "chance");
    if n.get("chance").is_some() && !chance.is_some_and(|c| (0.0..=1.0).contains(&c)) { return Err(crate::util::usage(format!("note {k}: chance {} (0-1)", js_str(&n["chance"])))); }
    let range = jnum(n, "range");
    if n.get("range").is_some() && !range.is_some_and(|c| (0.0..=126.0).contains(&c)) { return Err(crate::util::usage(format!("note {k}: range {} (0-126)", js_str(&n["range"])))); }
    let repeats = jnum(n, "repeats");
    if n.get("repeats").is_some() && !repeats.is_some_and(|c| c.fract() == 0.0 && (1.0..=16.0).contains(&c)) { return Err(crate::util::usage(format!("note {k}: repeats {} (1-16)", js_str(&n["repeats"])))); }
    let curve = jnum(n, "curve");
    if n.get("curve").is_some() && !curve.is_some_and(|c| (-1.0..=1.0).contains(&c)) { return Err(crate::util::usage(format!("note {k}: curve {} (-1 to 1)", js_str(&n["curve"])))); }
    let plays = match n.get("plays") {
        None => None,
        Some(x) => Some(PLAYS.iter().find(|p| Some(p.0) == x.as_str()).ok_or_else(|| crate::util::usage(format!("note {k}: plays \"{}\" ({})", js_str(x), PLAYS.iter().map(|p| p.0).collect::<Vec<_>>().join(", "))))?),
    };
    let mut op = serde_json::Map::new();
    if let Some(r) = repeats.filter(|r| *r > 1.0) { op.insert("rp".into(), json!(r)); if let Some(c) = curve.filter(|c| *c != 0.0) { op.insert("rc".into(), json!(c)); } }
    if let Some(p) = plays { if let Some(oc) = p.1 { op.insert("oc".into(), json!(oc)); } if let Some((a, b)) = p.2 { op.insert("rec".into(), json!([a, b])); } }
    Ok((chance.filter(|c| *c < 1.0), range.filter(|r| *r != 0.0).map(js_round), (!op.is_empty()).then(|| Value::Object(op))))
}

/// midiOps.ts toNote: a note from the agent's words, in the clip's source ticks.
fn to_note(n: &Value, i: usize, o_ticks: f64) -> Result<NotePut> {
    let k = i + 1;
    let p = pitch_of(n.get("pitch").unwrap_or(&Value::Null)).ok_or_else(|| crate::util::usage(format!("note {k}: \"{}\" isn't a pitch (C3 is middle C, or 0-127)", n.get("pitch").map_or("undefined".into(), js_str))))?;
    let at = jnum(n, "at").filter(|x| x.is_finite() && *x >= 0.0).ok_or_else(|| crate::util::usage(format!("note {k}: at {} (beats from the clip's start, 0 or more)", n.get("at").map_or("undefined".into(), js_str))))?;
    let len = jnum(n, "length").filter(|x| x.is_finite() && *x > 0.0).ok_or_else(|| crate::util::usage(format!("note {k}: length {} (beats, more than 0)", n.get("length").map_or("undefined".into(), js_str))))?;
    let v = match n.get("velocity") { None | Some(Value::Null) => 100.0, Some(x) => x.as_f64().unwrap_or(f64::NAN) };
    if !v.is_finite() || v < 1.0 || v > 127.0 { return Err(crate::util::usage(format!("note {k}: velocity {} (1-127)", n.get("velocity").map_or("100".into(), js_str)))); }
    let (c, r, op) = note_extras(n, i)?;
    Ok(NotePut {
        p: p as f64, t: js_round(o_ticks + at * PPQ), d: js_round(len * PPQ).max(1.0), v: js_round(v),
        c, r, op,
    })
}

pub(crate) fn notes_arg(a: &Args, key: &str) -> Result<Vec<Value>> {
    let raw = match a.str("file") { Some(f) => Some(std::fs::read_to_string(resolve(&f)).map_err(|e| anyhow!("ENOENT: {e}"))?), None => a.flags.get(key).and_then(|v| v.clone()) };
    let Some(raw) = raw else { return Ok(vec![]) };
    let v: Value = serde_json::from_str(&raw).map_err(|_| anyhow!("--{}: JSON, like [{{\"pitch\":\"A1\",\"at\":0,\"length\":1}}]", if a.has("file") { "file" } else { key }))?;
    match v { Value::Array(l) => Ok(l), _ => bail!("--{key}: a list of notes") }
}

pub(crate) fn guess_role(name: &str) -> Option<&'static str> {
    let n = name.to_lowercase();
    let any = |w: &[&str]| w.iter().any(|x| n.contains(x));
    // GM drum names (a part called Kick or Hat is a drum part): whole words, so "Chat" and "Atom" are not.
    let word = |w: &[&str]| n.split(|c: char| !c.is_alphanumeric()).any(|x| { let x = x.trim_end_matches('s'); w.contains(&x) });
    if any(&["drum", "beat", "perc", "kit"]) || word(&["kick", "snare", "hat", "hihat", "clap", "ride", "tom", "crash", "shaker", "rim", "cymbal", "conga", "bongo", "cowbell", "tambourine"]) { Some("drums") } else if any(&["bass", "sub"]) { Some("bass") } else if any(&["chord", "keys", "piano", "rhodes", "organ", "comp"]) { Some("chords") }
    else if any(&["lead", "melod", "top", "hook", "vocal"]) { Some("lead") } else if any(&["pad", "string", "atmo"]) { Some("pad") } else { None }
}

fn midi_track(o: &mut Open, a: &Args) -> Result<Out> {
    let name = { let j = a.pos.join(" "); if j.is_empty() { "MIDI".to_string() } else { j } };
    let role: Option<String> = match a.str("role") {
        Some(r) if r == "none" => None,
        Some(r) => { if !crate::ops_midi::ROLES.contains(&r.as_str()) { return Err(crate::util::usage(format!("--role: {} or none, not \"{r}\"", crate::ops_midi::ROLES.join(", ")))); } Some(r) }
        None => guess_role(&name).map(str::to_string),
    };
    let after = match a.str("after") { Some(r) => Some(find_track(&song(o), &r)?.id.clone()), None => None };
    let name = crate::util::free_track_name(&song(o), &name);
    let id = o.ed.add_midi_track(&name, None, after.as_deref());
    if let Some(r) = &role { o.ed.set_track_role(&id, Some(r)); }
    let sg = song(o);
    let tr = track_by_id(&sg, &id);
    t(format!("MIDI track {}{}  {id}", tr.map_or("undefined", |x| x.name.as_str()), tr.and_then(|x| x.role.as_ref()).map_or(String::new(), |r| format!(" ({r})"))))
}

/// A tick as a bar number ("5", "9.5"), not bars.beats.ticks.
fn whole_bar(s: &togeda_project::Song, t: f64) -> String { num(js_round((s.tempo.as_ref().unwrap().bar_at(t) + 1.0) * 100.0) / 100.0) }
fn midi(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let tr = find_track(&sg, &a.pos.join(" "))?.clone();
    let at = tick(&sg, &a.str("at").unwrap_or_else(|| "1".into()))?;
    let bars = match a.str("bars") { Some(b) => num_of(&b, "bars")?, None => 1.0 };
    let notes = notes_arg(a, "notes")?;
    if !tr.midi { bail!("{} is an audio track: MIDI clips go on MIDI tracks (togeda midi-track)", tr.name); }
    if !(bars > 0.0) { return Err(crate::util::usage(format!("bars {}: more than 0", num(bars)))); }
    // Bars of the signature in force, through any change (MIDI-2).
    let ticks = { let m = sg.tempo.as_ref().unwrap(); m.tick_of_bar(m.bar_at(at) + bars) - at };
    // A new clip never stacks on one already there (MIDI-8): refuse and point at the clip to add notes to.
    if let Some(c) = sg.clips.iter().filter(|c| c.midi && c.span.t == tr.id && c.lane.is_none() && c.span.s < at + ticks && c.end_tick > at).min_by(|x, y| x.span.s.partial_cmp(&y.span.s).unwrap()) {
        bail!("{} already has a MIDI clip there: #{} \"{}\" (bars {}-{}): add notes to it with togeda notes <project> #{} --add …", tr.name, c.id, c.name, whole_bar(&sg, c.span.s), whole_bar(&sg, c.end_tick), c.id);
    }
    drop(sg);
    let name = a.str("name");
    let Some(id) = o.ed.add_midi_clip(&tr.id, at, ticks, Some(name.as_deref().unwrap_or("MIDI")), &[], None, true) else { bail!("couldn\'t add a MIDI clip on {}", tr.name) };
    put_notes(o, &id, &notes, &[], false)?;
    if let Some(l) = a.str("loop") {
        let beats = num_of(&l, "loop")?;
        if !(beats > 0.0) { bail!("--loop: beats, more than 0"); }
        let sg = song(o);
        let c = sg.clips.iter().find(|c| c.id == id).unwrap();
        let fpt = (60.0 / 120.0 / PPQ) * sg.rate;
        let start = c.span.o / fpt;
        drop(sg);
        o.ed.set_midi_loop(&id, Some((start, js_round(beats * 960.0))), false);
    }
    o.ed.commit();
    let sg = song(o);
    let c = sg.clips.iter().find(|c| c.id == id).unwrap();
    t(format!("MIDI clip on {} at {}, {} notes  #{id}", tr.name, bar(&sg, c.span.s), c.notes.as_ref().map_or(0, |n| n.len())))
}

/// MIDI-9: notes written at source ticks up to `start_max` (the latest start) and `end_max` (the latest end) into `clip`
/// and its alias peers. A clip with a note starting at or past its end is lengthened to the bar line after the last
/// note's end (a loop that covered the whole clip grows with it); a clip that would run into the next one on its lane
/// is refused naming it. Nothing is saved on a refusal (the run fails before its commit).
pub(crate) fn lengthen_for_notes(o: &mut Open, clip: &str, start_max: f64, end_max: f64) -> Result<()> {
    let mut group = vec![clip.to_string()];
    group.extend(o.ed.aliases_of(clip));
    let sg = song(o);
    let m = crate::midi::map(&sg);
    let mut plan: Vec<(String, f64)> = vec![];
    for id in &group {
        let Some(c) = sg.clips.iter().find(|c| &c.id == id) else { continue };
        if crate::midi::on_timeline(&sg, c, start_max) < c.end_tick - 1e-6 { continue; }
        let end = crate::midi::on_timeline(&sg, c, end_max);
        let new_end = m.tick_of_bar((m.bar_at(end) - 1e-6).ceil()).max(c.end_tick + 1.0);
        if let Some(n) = sg.clips.iter().filter(|x| x.id != c.id && x.span.t == c.span.t && x.lane == c.lane && x.span.s >= c.span.s && x.span.s < new_end).min_by(|a, b| a.span.s.partial_cmp(&b.span.s).unwrap()) {
            bail!("{} \"{}\" would have to run to bar {} for its notes but #{} \"{}\" starts at bar {}: move the notes or that clip first", format!("#{}", c.id), c.name, whole_bar(&sg, new_end), n.id, n.name, whole_bar(&sg, n.span.s));
        }
        plan.push((c.id.clone(), new_end));
    }
    drop(sg);
    for (id, new_end) in plan {
        let old_len = { let sg = song(o); sg.clips.iter().find(|c| c.id == id).map_or(0.0, |c| c.end_tick - c.span.s) };
        for _ in 0..4 {
            let sg = song(o);
            let c = sg.clips.iter().find(|c| c.id == id).unwrap().clone();
            let len = c.end_tick - c.span.s;
            if c.end_tick >= new_end - 0.5 || !(len > 0.0) { break; }
            let before = c.end_tick;
            let mut span = c.span.clone();
            span.n = c.span.n * (new_end - c.span.s) / len;
            drop(sg);
            o.ed.set_span(&id, span, false);
            o.ed.commit();
            if song(o).clips.iter().find(|x| x.id == id).is_none_or(|x| x.end_tick <= before) { bail!("{id} can't be lengthened (is it locked?)"); }
        }
        let sg = song(o);
        let c = sg.clips.iter().find(|c| c.id == id).unwrap().clone();
        if let Some((ls, ll)) = c.ml {
            let o_ticks = c.span.o / crate::midi::fpt(&sg);
            drop(sg);
            // The loop covered the whole clip: it grows with it.
            if ls <= o_ticks + 1.0 && ll >= old_len - 1.0 { o.ed.set_midi_loop(&id, Some((ls, new_end - c.span.s)), false); }
        }
        eprintln!("{} lengthened to bar {} for notes past its end", c.name, whole_bar(&song(o), new_end));
    }
    Ok(())
}

/// midiOps.ts setNotes.
pub(crate) fn put_notes(o: &mut Open, id: &str, add: &[Value], remove: &[String], clear: bool) -> Result<Vec<String>> {
    let sg = song(o);
    let Some(c) = sg.clips.iter().find(|c| c.id == id) else { bail!("clip {id} isn't a MIDI clip") };
    let Some(have) = &c.notes else { bail!("clip {id} isn't a MIDI clip") };
    let tr = find_track(&sg, &c.span.t).ok();
    if !tr.is_some_and(|t| t.midi) { bail!("{} is on {}, an audio track: notes are edited only on MIDI tracks (togeda move #{id} --track <MIDI track>)", c.name, tr.map_or("a track", |t| t.name.as_str())); }
    let fpt = (60.0 / 120.0 / PPQ) * sg.rate;
    let o_ticks = c.span.o / fpt;
    let put: Vec<NotePut> = add.iter().enumerate().map(|(i, n)| to_note(n, i, o_ticks)).collect::<Result<_>>()?;
    let extent = put.iter().fold(None, |a: Option<(f64, f64)>, n| Some(a.map_or((n.t, n.t + n.d), |(s, e)| (s.max(n.t), e.max(n.t + n.d)))));
    let rm: Vec<String> = if clear { have.iter().map(|n| n.id.clone()).collect() } else { remove.to_vec() };
    let (cname, tname, nl) = (c.name.clone(), tr.map(|t| t.name.clone()), c.nl);
    drop(sg);
    let put: Vec<togeda_project::edit::notes2::NoteEdit> = put.into_iter().map(|n| togeda_project::edit::notes2::NoteEdit { id: None, p: n.p, t: n.t, d: n.d, v: n.v, lk: None, c: Some(n.c), r: Some(n.r), off: None, op: Some(n.op) }).collect();
    let done = o.ed.edit_notes_full(id, &put, &rm, false, true);
    match done.ids.map(|ids| (ids, done.locked)) {
        Some((ids, locked)) => { if let Some((s0, e0)) = extent { lengthen_for_notes(o, id, s0, e0)?; } if locked > 0 { eprintln!("{locked} locked note{} left as {} (locked for agents)", if locked == 1 { "" } else { "s" }, if locked == 1 { "it is" } else { "they are" }); } Ok(ids) }
        None => bail!("{}", if nl { format!("{cname} on {} is locked for agents: its notes stay as they are", tname.as_deref().unwrap_or("its track")) } else { format!("the clip on {} isn't a MIDI clip on a MIDI track", tname.as_deref().unwrap_or("its track")) }),
    }
}

fn round3(v: f64) -> f64 { js_round(v * 1000.0) / 1000.0 }
fn notes(o: &mut Open, a: &Args) -> Result<Out> {
    let r = a.pos.first().ok_or_else(|| anyhow!("Cannot read properties of undefined (reading 'replace')"))?;
    let sg = song(o);
    let c = find_clip(&sg, r.strip_prefix('#').unwrap_or(r))?.clone();
    if !a.has("add") && !a.has("file") && !a.has("remove") && !a.has("clear") {
        o.read_only = true;
        let Some(ns) = &c.notes else { bail!("clip {} isn't a MIDI clip", c.id) };
        let drums = find_track(&sg, &c.span.t).is_ok_and(|t| t.role.as_deref() == Some("drums"));
        let fpt = (60.0 / 120.0 / PPQ) * sg.rate;
        let off = c.span.o / fpt;
        let want: Option<Vec<String>> = a.str("ids").map(|s| s.split(',').map(str::to_string).collect());
        let list: Vec<J> = ns.iter().filter(|n| want.as_ref().is_none_or(|w| w.contains(&n.id))).map(|n| {
            let mut f = vec![("id", s(n.id.clone())), ("pitch", s(if drums { drum_name(n.p).map_or_else(|| pitch_name(n.p), str::to_string) } else { pitch_name(n.p) })), ("note", self::n(n.p as f64)),
                ("at", self::n(round3((n.t - off) / PPQ))), ("length", self::n(round3(n.d / PPQ))), ("velocity", self::n(n.v as f64))];
            if n.lk { f.push(("locked", J::Bool(true))); }
            if let Some(c) = n.c { f.push(("chance", self::n(c))); }
            if let Some(r) = n.r.filter(|r| *r != 0.0) { f.push(("range", self::n(r))); }
            if let Some(op) = &n.op {
                if let Some(rp) = op.get("rp").and_then(Value::as_f64).filter(|x| *x != 0.0) { f.push(("repeats", self::n(rp))); }
                if let Some(rc) = op.get("rc").and_then(Value::as_f64).filter(|x| *x != 0.0) { f.push(("curve", self::n(rc))); }
                if op.get("oc").is_some() || op.get("rec").is_some() {
                    let oc = op.get("oc").and_then(Value::as_str);
                    let rec = op.get("rec").and_then(Value::as_array).map(|r| format!("{},{}", num(r[0].as_f64().unwrap_or(0.0)), num(r[1].as_f64().unwrap_or(0.0))));
                    let id = PLAYS.iter().find(|p| p.1 == oc && p.2.map(|(x, y)| format!("{},{}", num(x), num(y))) == rec).map_or("all", |p| p.0);
                    f.push(("plays", s(id)));
                }
            }
            obj(f)
        }).collect();
        return Ok(Out::Json(arr(list)));
    }
    drop(sg);
    let add = notes_arg(a, "add")?;
    let remove: Vec<String> = a.str("remove").map(|r| r.split(',').map(str::to_string).collect()).unwrap_or_default();
    if let Some(have) = &c.notes { if let Some(x) = remove.iter().find(|x| !a.has("clear") && !have.iter().any(|n| &n.id == *x)) { bail!("no note {x} in {} (notes <project> #clip lists the ids)", c.name); } }
    let ids = put_notes(o, &c.id, &add, &remove, a.has("clear"))?;
    o.ed.commit();
    let sg = song(o);
    t(format!("{}: {} notes ({} added)", c.name, sg.clips.iter().find(|x| x.id == c.id).and_then(|x| x.notes.as_ref()).map_or(0, |n| n.len()), ids.len()))
}

// ---------- automation and warp ----------

/// The flags of `auto --shape` (autoShape's `f`), as the text they were given as.
/// `add`: each value goes on top of what the lane plays there (auto --like's tremolo over its swells and energy curve).
struct ShapeArgs { shape: String, from: Option<String>, to: Option<String>, every: Option<String>, low: Option<String>, high: Option<String>, depth: Option<String>, start: Option<String>, end: Option<String>, add: bool }

/// Ready-made automation shapes over `--from..--to` (bars), in one edit, replacing what the lane had there.
fn auto_shape(o: &mut Open, node: &str, target: &str, f: &ShapeArgs) -> Result<()> {
    let (from, to) = match (&f.from, &f.to) { (Some(x), Some(y)) if !x.is_empty() && !y.is_empty() => (x.clone(), y.clone()), _ => bail!("--shape needs --from <bar> --to <bar>") };
    let sg = song(o);
    let (s, e) = (tick(&sg, &from)?, tick(&sg, &to)?);
    if e <= s { bail!("--to comes after --from"); }
    let slot = target.strip_prefix("fx:").and_then(|r| r.split_once(':'));
    let tr = all_tracks(&sg).into_iter().chain(sg.main.iter()).find(|x| x.id == node).cloned();
    let now = if target == "vol" { tr.as_ref().map_or(0.0, |x| x.volume_db) } else if target == "pan" { tr.as_ref().map_or(0.0, |x| x.pan) }
        else if let Some((sl, pa)) = slot { tr.as_ref().and_then(|x| x.fx.iter().find(|y| y.key == sl)).and_then(|y| y.params.get(pa)).copied().unwrap_or(0.5) } else { 0.0 };
    let depth = match &f.depth { Some(d) => num_of(d, "depth")?, None => if target == "vol" { 8.0 } else if target == "pan" { 1.0 } else { 0.5 } };
    let high = match &f.high { Some(h) => num_of(h, "high")?, None => now };
    let low = match &f.low { Some(l) => num_of(l, "low")?, None => if target == "vol" || target == "pan" { now - depth } else { 0f64.max(now - depth) } };
    let tpb = togeda_project::tempo::ticks_per_bar(sg.sig.0, sg.sig.1);
    let every = {
        let w = f.every.clone().unwrap_or_else(|| if f.shape == "duck" { "1/4".into() } else { "1".into() });
        let parts: Vec<f64> = w.split('/').map(js_number).collect();
        let (a0, b0) = (parts[0], parts.get(1).copied());
        if !(a0 > 0.0) || b0.is_some_and(|b| !(b > 0.0)) { bail!("--every: a note length like 1/4, 1/8, 1 (a bar) or 2 (bars), not {w}"); }
        match b0 { Some(b) => (a0 / b) * PPQ * 4.0, None => a0 * tpb }
    };
    // (a step under a tick, or more steps than a lane holds points, would never end or never fit)
    if !(every >= 1.0) || (e - s) / every > 10000.0 { bail!("--every {}: too short for --from..--to (at most 10000 steps)", f.every.clone().unwrap_or_default()); }
    let mut pts: Vec<(f64, f64)> = vec![];
    let mut at = |t: f64, v: f64| { if t >= s && t <= e { pts.push((js_round(t), v)); } };
    match f.shape.as_str() {
        "ramp" => {
            let a0 = match &f.start { Some(x) => num_of(x, "start")?, None => low };
            let z = match &f.end { Some(x) => num_of(x, "end")?, None => high };
            at(s, a0); at(e, z);
        }
        "duck" => {
            let mut t = s;
            while t < e { at(t, low); at(t + every * 0.25, low + (high - low) * 0.7); at(t + every * 0.6, high); t += every; }
            at(e, high);
        }
        "sine" | "triangle" | "saw" | "square" => {
            let mut t = s;
            while t < e {
                let end = e.min(t + every) - 1.0;
                match f.shape.as_str() {
                    "saw" => { at(t, low); at(end, high); }
                    "square" => { at(t, high); at(t + every / 2.0 - 1.0, high); at(t + every / 2.0, low); at(end, low); }
                    "triangle" => { at(t, low); at(t + every / 2.0, high); }
                    _ => for k in 0..8 { at(t + (k as f64 / 8.0) * every, low + (high - low) * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * k as f64 / 8.0).cos())); },
                }
                t += every;
            }
            at(e, low);
        }
        _ => bail!("--shape duck, ramp, sine, triangle, saw or square"),
    }
    pts.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    if f.add {
        let mut lp: Vec<(f64, i64, f64)> = sg.auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(vec![], |l| l.pts.iter().map(|p| (p.tick, p.sub, p.v)).collect());
        lp.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal).then(x.1.cmp(&y.1)));
        // What the lane plays at t: the last point at or before it, on a line to the next one.
        let base = |t: f64| -> f64 {
            let Some(i) = lp.iter().rposition(|p| p.0 <= t) else { return lp.first().map_or(0.0, |p| p.2) };
            match lp.get(i + 1) { Some(b) => lp[i].2 + (b.2 - lp[i].2) * (t - lp[i].0) / (b.0 - lp[i].0), None => lp[i].2 }
        };
        for p in pts.iter_mut() { p.1 += base(p.0); }
    }
    let remove: Vec<String> = sg.auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(vec![], |l| l.pts.iter().filter(|p| p.tick >= s && p.tick <= e).map(|p| p.id.clone()).collect());
    let put: Vec<AutoPut> = pts.iter().enumerate().map(|(i, p)| AutoPut { id: None, tick: p.0, v: p.1, sub: Some(if i > 0 && pts[i - 1].0 == p.0 { 1.0 } else { 0.0 }) }).collect();
    drop(sg);
    if !o.ed.edit_auto_range(node, target, &remove, &put, Some((s, e))) { bail!("too many points on that lane"); }
    Ok(())
}

/// `auto <p> <track> --like <profile>`: swells into the sections at its rate, a pan drift when it moves in pan, the level
/// along its energy curve, a tremolo at its rate; medians over the profile's songs; says what it wrote.
fn auto_like(o: &mut Open, node: &str, tr: &togeda_project::types::Track, name: &str) -> Result<String> {
    use crate::taste::js;
    let Some(p) = crate::taste_profile::load_profile(name)? else { bail!("no taste profile \"{name}\"") };
    let mo: Vec<J> = p.songs.iter().filter_map(|x| x.vibe.as_ref().and_then(|v| v.get("motion")).cloned()).filter(|m| !matches!(m, J::Null)).collect();
    if mo.is_empty() { bail!("{} has no motion read yet: taste add its songs again", p.name); }
    let med = |g: &dyn Fn(&J) -> Option<f64>| -> Option<f64> {
        let mut v: Vec<f64> = mo.iter().filter_map(g).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        if v.is_empty() { None } else { Some(v[v.len() / 2]) }
    };
    let sv = |k: &'static str| move |m: &J| -> Option<f64> { match m.get(k).and_then(|x| x.get("v")) { Some(J::Num(n)) => Some(*n), _ => None } };
    let sg = song(o);
    let tm = sg.tempo.as_ref().expect("tempo map");
    let end_tick = sg.clips.iter().filter(|c| !c.mute && c.lane.is_none()).fold(0.0, |a: f64, c| a.max(c.end_tick));
    let end = 1f64.max(tm.bar_at(end_tick).ceil());
    let mut said: Vec<String> = vec![];
    let swells = med(&sv("swells")).unwrap_or(0.0);
    let pans = med(&sv("panMoves")).unwrap_or(0.0);
    let lfo = med(&|m: &J| match m.get("lfo").and_then(|x| x.get("v")).and_then(|x| x.get("hz")) { Some(J::Num(n)) => Some(*n), _ => None });
    let mut starts: Vec<f64> = sg.markers.iter().map(|k| tm.bar_at(k.tick).floor() + 1.0).filter(|b| *b > 2.0).collect();
    starts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let bpm = sg.bpm;
    drop(sg);
    let n_swell = js_round(swells * end / 16.0);
    let sh = |from: String, to: String, every: Option<String>, low: String, high: String, shape: &str| ShapeArgs { shape: shape.to_string(), from: Some(from), to: Some(to), every, low: Some(low), high: Some(high), depth: None, start: None, end: None, add: false };
    for b in starts.iter().take(n_swell.max(0.0) as usize) { auto_shape(o, node, "vol", &sh(js(*b - 2.0), js(*b), None, "-12".into(), "0".into(), "ramp"))?; }
    if n_swell != 0.0 { said.push(format!("{} swell{} into sections (theirs: {} in 16 bars)", js(n_swell.min(starts.len() as f64)), if n_swell == 1.0 { "" } else { "s" }, js(swells))); }
    if pans >= 1.0 {
        let d = 0.4f64.min(0.1 * pans);
        auto_shape(o, node, "pan", &sh("1".into(), js(end + 1.0), Some("8".into()), js(-d), js(d), "sine"))?;
        said.push(format!("a pan drift of ±{} every 8 bars (theirs: {} pan moves in 16 bars)", js(js_round(d * 100.0) / 100.0), js(pans)));
    }
    // The arc: the track's level follows the reference's energy curve over the song, 0 to -8 dB, a point every window.
    let st = p.songs.iter().filter_map(|x| x.vibe.as_ref().and_then(|v| v.get("story"))).find(|x| matches!(x, J::Obj(_)));
    if let Some(J::Arr(energy)) = st.and_then(|x| x.get("energy")) {
        if energy.len() >= 3 {
            let sg = song(o);
            let mut put = vec![];
            for (i, e) in energy.iter().enumerate() {
                let ev = if let J::Num(x) = e { *x } else { f64::NAN };
                put.push(AutoPut { id: None, tick: tick(&sg, &js(js_round(i as f64 / energy.len() as f64 * end) + 1.0))?, v: js_round((-8.0 + 8.0 * ev) * 10.0) / 10.0, sub: None });
            }
            drop(sg);
            if !o.ed.edit_auto_range(node, "vol", &[], &put, None) { bail!("too many points on that lane"); }
            said.push(format!("its level along {}'s energy ({} points, \u{2212}8 to 0 dB)", p.name, energy.len()));
        }
    }
    if let Some(l) = lfo.filter(|l| *l != 0.0) {
        let beats = (1.0f64 / 16.0).max(js_round(((bpm / 60.0) / l) * 16.0) / 16.0);
        // (a beat is a quarter note: `--every` without a slash counts bars; on top of the swells and the energy curve)
        auto_shape(o, node, "vol", &ShapeArgs { add: true, ..sh("1".into(), js(end + 1.0), Some(format!("{}/4", js(beats))), "-6".into(), "0".into(), "sine") })?;
        said.push(format!("a tremolo at {} Hz (every {} beats)", js(l), js(beats)));
    }
    Ok(if !said.is_empty() { format!("{}, like {}'s motion: {}", tr.name, p.name, said.join("; ")) }
        else { format!("{} hardly moves ({} of its bars): nothing written", p.name, js(med(&sv("moving")).unwrap_or(0.0))) })
}

fn round3_(v: f64) -> f64 { js_round(v * 1000.0) / 1000.0 }
fn auto(o: &mut Open, a: &Args) -> Result<Out> {
    let tname = a.pos.first().map_or("", |x| x);
    let sg = song(o);
    let is_main = tname.to_lowercase() == "main";
    let (node, tr) = if is_main { let m = sg.main.clone().ok_or_else(|| anyhow!("no track"))?; (m.id.clone(), m) } else { let t = find_track(&sg, tname)?.clone(); (t.id.clone(), t) };
    let line_of = |o: &Open, target: &str| -> String {
        let sg = song(o);
        sg.auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(String::new(), |l| l.pts.iter().map(|p| format!("{}={}", bar(&sg, p.tick), num(round3_(p.v)))).collect::<Vec<_>>().join(" "))
    };
    // --like <profile>: moves shaped by the profile's motion numbers, not copied.
    if let Some(Some(like)) = a.flags.get("like") {
        drop(sg);
        return t(auto_like(o, &node, &tr, like)?);
    }
    let Some(spec) = a.pos.get(1) else {
        if a.has("shape") { bail!("--shape needs a lane: auto <project> <track> vol|pan|<plug-in>/<parameter> --shape …"); }
        o.read_only = true;
        let l: Vec<String> = sg.auto_lanes.iter().filter(|l| l.node == node && !l.pts.is_empty()).map(|l| {
            let name = match l.target.strip_prefix("fx:").and_then(|r| r.split_once(':')) {
                Some((slot, param)) => { let f = tr.fx.iter().find(|f| f.key == slot); format!("{}/{}", f.map_or("(removed plug-in)", |f| f.name.as_str()), f.and_then(|f| f.info.as_ref()).and_then(|i| i.as_array()).and_then(|a| a.iter().find(|p| p["id"].as_str() == Some(param))).and_then(|p| p["name"].as_str()).unwrap_or(param)) }
                None => l.target.clone(),
            };
            format!("{name}{}: {}", if l.read { "" } else { " (off)" }, line_of(o, &l.target))
        }).collect();
        return t(if l.is_empty() { format!("{} has no automation", tr.name) } else { l.join("\n") });
    };
    let pts = &a.pos[2..];
    let target = if spec == "vol" || spec == "pan" || spec.starts_with("fx:") { spec.clone() }
        else if !spec.contains('/') { bail!("auto: vol, pan or <plug-in>/<parameter> (like \"1/gain\"); {}'s plug-ins: {}", tr.name, if tr.fx.is_empty() { "none".to_string() } else { tr.fx.iter().enumerate().map(|(i, f)| format!("{} {}", i + 1, f.name)).collect::<Vec<_>>().join(", ") }); }
        else {
            // <plug-in>/<parameter>: the plug-in by number or name on this track, the parameter by id or name as `fx … show` lists them.
            let cut = spec.rfind('/').filter(|c| *c > 0);
            let Some(cut) = cut else { return Err(crate::util::usage(format!("auto: \"{spec}\": a plug-in lane is <plug-in>/<parameter>, like \"1/gain\""))) };
            let f = crate::ops_fx::slot(&tr, &spec[..cut])?;
            let want = &spec[cut + 1..];
            let infos: Vec<Value> = f.info.as_ref().and_then(Value::as_array).cloned().unwrap_or_default();
            let sv = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
            let info = infos.iter().find(|x| sv(x, "id") == want || sv(x, "name").to_lowercase() == want.to_lowercase());
            if want.is_empty() || (!infos.is_empty() && info.is_none()) { return Err(crate::ops_project::CliError("not_found", format!("{} has no parameter \"{want}\" (fx … show lists them)", f.name)).into()); }
            format!("fx:{}:{}", f.key, info.map_or(want.to_string(), |x| sv(x, "id")))
        };
    let show = |o: &Open| { let l = line_of(o, &target); if l.is_empty() { "no points".to_string() } else { l } };
    if a.has("shape") {
        let fl = |k: &str| -> Option<String> { match a.flags.get(k) { Some(Some(v)) => Some(v.clone()), Some(None) => Some("true".to_string()), None => None } };
        drop(sg);
        let f = ShapeArgs { shape: fl("shape").unwrap_or_default(), from: fl("from"), to: fl("to"), every: fl("every"), low: fl("low"), high: fl("high"), depth: fl("depth"), start: fl("start"), end: fl("end"), add: false };
        auto_shape(o, &node, &target, &f)?;
        return t(show(o));
    }
    if pts.is_empty() && !a.has("clear") { o.read_only = true; return t(show(o)); }
    let from = match a.str("from") { Some(x) => tick(&sg, &x)?, None => f64::NEG_INFINITY };
    let to = match a.str("to") { Some(x) => tick(&sg, &x)?, None => f64::INFINITY };
    let remove: Vec<String> = if a.has("clear") { sg.auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(vec![], |l| l.pts.iter().filter(|p| p.tick >= from && p.tick <= to).map(|p| p.id.clone()).collect()) } else { vec![] };
    let mut put = vec![];
    let mut holds: Vec<f64> = vec![];
    for x in pts {
        let mut it = x.split('=');
        let (at, v0) = (it.next().unwrap_or(""), it.next());
        let Some(v0) = v0 else { bail!("\"{x}\": a point is <bar>=<value>, like 5=-6 (5=-6! holds it until the next point)") };
        let hold = v0.ends_with('!');
        let v = if hold { &v0[..v0.len() - 1] } else { v0 };
        let n = num_of(v, "value")?;
        if target.starts_with("fx:") && !(0.0..=1.0).contains(&n) { bail!("\"{x}\": a plug-in parameter goes from 0 to 1"); }
        let tk = tick(&sg, at)?;
        if hold { holds.push(tk); }
        put.push(AutoPut { id: None, tick: tk, v: n, sub: None });
    }
    if a.has("clear") && from.is_finite() && from == to { return Err(crate::util::usage("auto --clear: --to must be after --from")); }
    let mut remove = remove;
    let lane_pts: Vec<togeda_project::types::AutoPt> = sg.auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(vec![], |l| l.pts.clone());
    // A point where the lane has one replaces it (AUTO-3).
    for p in &put { for x in lane_pts.iter().filter(|x| x.tick == p.tick) { if !remove.contains(&x.id) { remove.push(x.id.clone()); } } }
    // Clearing a range keeps the line outside it: points at its edges hold what the lane played there (AUTO-5).
    if a.has("clear") && !remove.is_empty() && (from.is_finite() || to.is_finite()) {
        let base = |t: f64| -> f64 {
            let Some(i) = lane_pts.iter().rposition(|p| p.tick <= t) else { return lane_pts.first().map_or(0.0, |p| p.v) };
            match lane_pts.get(i + 1) { Some(b) if b.tick > lane_pts[i].tick => lane_pts[i].v + (b.v - lane_pts[i].v) * (t - lane_pts[i].tick) / (b.tick - lane_pts[i].tick), _ => lane_pts[i].v }
        };
        for edge in [from, to].into_iter().filter(|e| e.is_finite()) {
            if put.iter().any(|p| p.tick == edge) { continue; }
            // The lower edge takes the lane's FIRST point there (the value before a held step), the upper the line's value.
            let v = if edge == from { lane_pts.iter().find(|p| p.tick == edge).map_or_else(|| base(edge), |p| p.v) } else { base(edge) };
            put.push(AutoPut { id: None, tick: edge, v: round3_(v), sub: None });
        }
    }
    drop(sg);
    let _ = auto_clamp;
    if !o.ed.edit_auto(&node, &target, &remove, &put) { bail!("too many points on that lane"); }
    if !holds.is_empty() {
        let lp: Vec<togeda_project::types::AutoPt> = song(o).auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(vec![], |l| l.pts.clone());
        let ids: Vec<String> = holds.iter().filter_map(|tk| lp.iter().filter(|p| p.tick == *tk).last()).filter(|p| can_hold(&lp, &p.id) && !is_held(&lp, &p.id)).map(|p| p.id.clone()).collect();
        if !ids.is_empty() { toggle_hold(o, &node, &target, &lp, &ids); }
    }
    t(show(o))
}

fn warp(o: &mut Open, a: &Args) -> Result<Out> {
    let mut pos = a.pos.clone();
    let on_off = pos.pop();
    if !matches!(on_off.as_deref(), Some("on" | "off")) { return Err(crate::util::usage("warp: end with on or off")); }
    let on = on_off.as_deref() == Some("on");
    let given = a.str("mode");
    if given.as_ref().is_some_and(|m| !["complex", "repitch", "beats"].contains(&m.as_str())) { bail!("--mode complex, repitch or beats"); }
    let tr = match a.str("transpose") { Some(x) => Some(crate::util::within(num_of(&x, "transpose")?, -48.0, 48.0, "transpose", " semitones")?), None => None };
    let mut out = vec![];
    for r in &pos {
        let c = find_clip(&song(o), r.strip_prefix('#').unwrap_or(r))?.clone();
        // Only what is given changes: the clip's mode and formants stay otherwise (WARP-4).
        let mode = given.clone().unwrap_or_else(|| c.warp.as_ref().map_or("complex".into(), |w| w.mode.clone()));
        let bpm = match a.str("bpm") { Some(b) => Some(num_of(&b, "bpm")?), None => c.wb };
        let has = bpm.is_some_and(|b| b != 0.0);
        if on && !has { bail!("{}: say its tempo with --bpm (Warp needs the clip's own tempo)", c.name); }
        let w = togeda_project::types::Warp { on, mode: mode.clone(), transpose: tr.unwrap_or_else(|| c.warp.as_ref().map_or(0.0, |w| w.transpose)), formants: a.has("formants") || c.warp.as_ref().is_some_and(|w| w.formants) };
        o.ed.set_warp(&c.id, &w, bpm.filter(|b| *b != 0.0));
        let st = tr.unwrap_or(0.0);
        out.push(format!("{}: Warp {}{}", c.name, on_off.as_deref().unwrap(), if on { format!(" ({mode}, its tempo {}{})", bpm.map_or("null".into(), num), if st != 0.0 { format!(", {}{} semitones", if st > 0.0 { "+" } else { "" }, num(st)) } else { String::new() }) } else { String::new() }));
    }
    t(out.join("\n"))
}

// ---------- Hold (automation.ts) ----------

fn next_of<'a>(pts: &'a [togeda_project::types::AutoPt], id: &str) -> Option<(usize, &'a togeda_project::types::AutoPt, &'a togeda_project::types::AutoPt)> {
    let i = pts.iter().position(|x| x.id == id)?;
    let q = pts.get(i + 1)?;
    if q.tick > pts[i].tick { Some((i, &pts[i], q)) } else { None }
}
fn is_held(pts: &[togeda_project::types::AutoPt], id: &str) -> bool {
    next_of(pts, id).is_some_and(|(i, p, q)| (q.v - p.v).abs() < 1e-6 && pts.get(i + 2).is_some_and(|x| x.tick == q.tick))
}
fn can_hold(pts: &[togeda_project::types::AutoPt], id: &str) -> bool { next_of(pts, id).is_some() }
fn toggle_hold(o: &mut Open, node: &str, target: &str, pts: &[togeda_project::types::AutoPt], ids: &[String]) -> bool {
    let off = ids.iter().all(|id| is_held(pts, id));
    let (mut remove, mut put): (Vec<String>, Vec<AutoPut>) = (vec![], vec![]);
    for id in ids {
        let Some((_, p, q)) = next_of(pts, id) else { continue };
        if off {
            if !is_held(pts, id) { continue; }
            remove.push(q.id.clone());
            for x in pts { if x.tick == q.tick && x.sub > q.sub { put.push(AutoPut { id: Some(x.id.clone()), tick: x.tick, v: x.v, sub: Some((x.sub - 1) as f64) }); } }
            continue;
        }
        if is_held(pts, id) || q.sub >= 3 { continue; }
        for x in pts { if x.tick == q.tick && x.sub >= q.sub { put.push(AutoPut { id: Some(x.id.clone()), tick: x.tick, v: x.v, sub: Some(((x.sub + 1).min(3)) as f64) }); } }
        put.push(AutoPut { id: None, tick: q.tick, v: p.v, sub: Some(q.sub as f64) });
    }
    remove.len() + put.len() > 0 && o.ed.edit_auto(node, target, &remove, &put)
}
