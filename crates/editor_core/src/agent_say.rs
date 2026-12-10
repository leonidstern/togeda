//! What an agent's edit did, in a few words (web agentSay.ts; Leo 2026-11-30, "no need to say each detail"). An
//! edit's name is the `togeda` command lines it ran ("batch of 7: fx Whoosh param 2 1000 0; …"), which a person
//! shouldn't read. `say_edit` turns them into one short line ("Whoosh AUFilter: Cutoff, Resonance", "Whoosh volume
//! −9 dB") with names from the project as it is now; the lines stay behind the card's Show Steps.
use project::types::Track;
use project::Song;

/// An edit's short line, the command lines behind it (one per step, "…" when the name was cut), how many it ran, and
/// one phrase per thing changed (a chat entry lists them for several runs).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Said { pub say: String, pub steps: Vec<String>, pub n: usize, pub phrases: Vec<String> }

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
fn db(v: &str) -> String {
    match v.parse::<f64>() {
        Ok(n) if n.is_finite() => format!("{}{} dB", if n > 0.0 { "+" } else if n < 0.0 { "−" } else { "" }, fmt(n.abs())),
        _ => v.to_string(),
    }
}
/// A number as JS prints it: no ".0".
fn fmt(n: f64) -> String { if n.fract() == 0.0 { format!("{}", n as i64) } else { format!("{n}") } }
fn list(xs: &[String], most: usize) -> String {
    if xs.len() <= most { xs.join(", ") } else { format!("{} and {} more", xs[..most - 1].join(", "), xs.len() - most + 1) }
}

/// "a b 'c d' --x 1" as words, quotes kept together.
pub fn words(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if (c == '\'' || c == '"') && cur.is_empty() => { quote = Some(c); has = true; }
            None if c.is_whitespace() => { if has || !cur.is_empty() { out.push(std::mem::take(&mut cur)); has = false; } }
            None => cur.push(c),
        }
    }
    if has || !cur.is_empty() { out.push(cur); }
    out
}

/// Positional words and `--flags` (a flag's value is the next word unless that is a flag too).
fn parse(args: &[String]) -> (Vec<String>, Vec<(String, String)>) {
    let (mut pos, mut flags) = (vec![], vec![]);
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(k) = a.strip_prefix("--") {
            match args.get(i + 1) {
                Some(v) if !v.starts_with("--") => { flags.push((k.to_string(), v.clone())); i += 1; }
                _ => flags.push((k.to_string(), String::new())),
            }
        } else { pos.push(a.clone()); }
        i += 1;
    }
    (pos, flags)
}

fn verb(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "split" => "Split", "trim" => "Trimmed", "fade" => "Faded", "move" => "Moved", "copy" => "Copied", "reverse" => "Reversed",
        "normalize" => "Normalized", "consolidate" => "Consolidated", "heal" => "Healed", "cut" => "Cut", "strip" => "Stripped silence on",
        "kit" => "Made a drum kit from", "quantize-audio" => "Quantized", "commit" => "Committed", "process" => "Processed", "vary" => "Varied",
        "alias" => "Linked", "copy-bars" => "Copied bars on", "bars" => "Wrote bars on", "cc" => "Drew controllers on",
        "transform" => "Changed notes on", "midi-import" => "Imported MIDI", "import" => "Imported", "pattern" => "Wrote a pattern",
        "score" => "Wrote the score", "match-groove" => "Matched the groove", "scale" => "Set the scale", "role" => "Set the role of",
        "loop" => "Made a loop from", "group" => "Grouped", "vca" => "Made a VCA", "mix-group" => "Made a mix group",
        "conform" => "Conformed to a new cut", "scene" => "Changed scenes",
        _ => return None,
    })
}

fn is_num(s: &str) -> bool { !s.is_empty() && s.parse::<f64>().is_ok() && s.chars().all(|c| c.is_ascii_digit() || c == '.') }
fn is_int(s: &str) -> bool { !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) }

struct Ctx<'a> { song: Option<&'a Song> }
impl<'a> Ctx<'a> {
    fn all(&self) -> Vec<&'a Track> { self.song.map(|s| s.tracks.iter().chain(s.returns.iter()).collect()).unwrap_or_default() }
    fn track(&self, r: &str) -> Option<&'a Track> {
        let s = self.song?;
        if r.eq_ignore_ascii_case("main") { return s.main.as_ref(); }
        let all = self.all();
        all.iter().find(|t| t.id == r).or_else(|| all.iter().find(|t| t.name == r)).copied()
            .or_else(|| if is_int(r) { r.parse::<usize>().ok().and_then(|n| s.tracks.get(n.checked_sub(1)?)) } else { None })
    }
    fn name(&self, r: &str) -> String {
        if let Some(id) = r.strip_prefix('#') {
            return self.song.and_then(|s| s.clips.iter().find(|c| c.id == id)).map(|c| c.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "a clip".into());
        }
        if r.eq_ignore_ascii_case("main") { return "Main".into(); }
        self.track(r).map(|t| t.name.clone()).unwrap_or_else(|| r.to_string())
    }
    fn slot(&self, t: Option<&'a Track>, r: &str) -> Option<&'a project::types::FxSlot> {
        let t = t?;
        if is_int(r) { return r.parse::<usize>().ok().and_then(|n| t.fx.get(n.checked_sub(1)?)); }
        t.fx.iter().find(|f| f.key == r || f.name.eq_ignore_ascii_case(r))
    }
    fn param_name(&self, s: &project::types::FxSlot, p: &str) -> Option<String> {
        s.info.as_ref()?.as_array()?.iter().find_map(|x| {
            let id = x.get("id").map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
            let name = x.get("name")?.as_str()?;
            (id.as_deref() == Some(p) || name.eq_ignore_ascii_case(p)).then(|| name.to_string())
        })
    }
}

/// One short line for an edit's name (its `what`: one command line, or "batch of N: line; line; …"), and its steps.
pub fn say_edit(what: &str, song: Option<&Song>) -> Said {
    let (steps, more, n) = match batch(what) {
        Some((n, body)) => {
            let more = body.ends_with("; …") || body.ends_with(";…");
            let body = body.trim_end_matches('…').trim_end().trim_end_matches(';');
            let steps: Vec<String> = body.split("; ").map(str::to_string).filter(|s| !s.is_empty()).collect();
            let n = n.max(steps.len());
            (steps, more, n)
        }
        None => (vec![what.to_string()], false, 1),
    };
    let cx = Ctx { song };
    // One phrase per thing changed: lines on the same thing merge; the last line on a thing says it.
    let mut said: Vec<(String, String)> = vec![];
    let mut put = |k: String, v: String| { said.retain(|(x, _)| *x != k); said.push((k, v)); };
    let mut params: Vec<(String, Vec<String>)> = vec![];
    let mut mixes: Vec<(String, Vec<(String, String)>)> = vec![];
    for step in &steps {
        let w = words(step);
        let Some((cmd, rest)) = w.split_first() else { continue };
        let (pos, flags) = parse(rest);
        let flag = |k: &str| flags.iter().find(|(x, _)| x == k).map(|(_, v)| v.as_str());
        let has = |k: &str| flags.iter().any(|(x, _)| x == k);
        let p = |i: usize| pos.get(i).map(String::as_str).unwrap_or("");
        let t = p(0);
        let tn = cx.name(t);
        match cmd.as_str() {
            "mix" => {
                let i = mixes.iter().position(|(k, _)| *k == tn).unwrap_or_else(|| { mixes.push((tn.clone(), vec![])); mixes.len() - 1 });
                let m = &mut mixes[i].1;
                let mut set = |k: &str, v: String| { if let Some(x) = m.iter_mut().find(|(a, _)| a == k) { x.1 = v } else { m.push((k.into(), v)) } };
                if let Some(v) = flag("volume") { set("volume", format!("to {}", db(v))); }
                if let Some(v) = flag("pan") {
                    let s = match v.parse::<f64>() { Ok(0.0) => "center".to_string(), Ok(x) => format!("{}% {}", (x.abs() * 100.0).round(), if x < 0.0 { "left" } else { "right" }), Err(_) => v.to_string() };
                    set("pan", format!("panned {s}"));
                }
                if let Some(v) = flag("mute") { set("mute", if v == "off" { "unmuted".into() } else { "muted".into() }); }
                // In plain words (Leo 2026-12-08, "less technical"): "Set Bass to −3 dB, panned 30% left".
                let ws: Vec<&str> = m.iter().map(|x| x.1.as_str()).collect();
                let line = match ws.first().copied() {
                    Some(w) if w.starts_with("to ") => format!("Set {tn} {}", ws.join(", ")),
                    Some(w) if w.starts_with("panned ") => format!("Panned {tn} {}", std::iter::once(&w["panned ".len()..]).chain(ws[1..].iter().copied()).collect::<Vec<_>>().join(", ")),
                    _ => format!("{tn} {}", ws.join(", ")),
                };
                put(format!("mix:{tn}"), line);
            }
            "fx" => {
                let act = p(1);
                let tr = cx.track(t);
                let s = cx.slot(tr, p(2));
                let plug = s.map(|s| s.name.clone()).unwrap_or_else(|| if !p(2).is_empty() && !is_int(p(2)) { p(2).to_string() } else { "a plug-in".into() });
                let on = s.map(|s| format!("{tn} {}", s.name)).unwrap_or_else(|| tn.clone());
                match act {
                    "param" => {
                        let key = format!("fx:{tn}:{}", p(2));
                        let nm = s.and_then(|s| cx.param_name(s, p(3))).unwrap_or_default();
                        let i = params.iter().position(|(k, _)| *k == key).unwrap_or_else(|| { params.push((key.clone(), vec![])); params.len() - 1 });
                        if !params[i].1.contains(&nm) { params[i].1.push(nm); }
                        let set = &params[i].1;
                        let ns: Vec<&String> = set.iter().filter(|x| !x.is_empty()).collect();
                        let line = if !ns.is_empty() && ns.len() <= 3 && ns.len() == set.len() {
                            format!("{on}: {}", ns.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", "))
                        } else { format!("{on}: {} setting{}", set.len(), if set.len() == 1 { "" } else { "s" }) };
                        put(key, line);
                    }
                    "add" => put(format!("fxadd:{tn}:{step}"), format!("Added {} on {tn}", if pos.len() > 2 { pos[2..].join(" ") } else { "a plug-in".into() })),
                    "remove" => put(format!("fxrm:{tn}:{}", p(2)), format!("Removed {} from {tn}", if is_int(p(2)) { "a plug-in".to_string() } else { plug })),
                    "bypass" => put(format!("fxby:{tn}:{}", p(2)), format!("{} {plug} on {tn}", if p(3) == "off" { "Turned on" } else { "Bypassed" })),
                    "move" => put(format!("fxmv:{tn}:{}", p(2)), format!("Moved {plug} on {tn}")),
                    "preset" | "patch" | "fxrack" | "effect" => put(format!("fxp:{tn}:{}", p(2)), format!("{on}: {}", if pos.len() > 3 { pos[3..].join(" ") } else { act.to_string() })),
                    "rack" => put(format!("rack:{tn}"), format!("Made a rack on {tn}")),
                    "macro" => put(format!("macro:{tn}"), format!("{tn} macros")),
                    _ => put(format!("fx:{tn}:{act}"), format!("{tn} plug-ins")),
                }
            }
            "auto" => {
                let what = if !p(1).is_empty() && !p(1).contains('=') { p(1) } else { "vol" };
                let (pl, pa) = what.split_once('/').map_or((what, None), |(a, b)| (a, Some(b)));
                let lane = match what {
                    "vol" => "volume".to_string(),
                    "pan" => "pan".to_string(),
                    _ => format!("{pl}{}", pa.map(|pa| format!(" {}", cx.slot(cx.track(t), pl).and_then(|s| cx.param_name(s, pa)).unwrap_or_else(|| pa.to_string()))).unwrap_or_default()),
                };
                put(format!("auto:{tn}:{what}"), format!("{}{tn} {lane} automation", if has("clear") { "Cleared " } else { "" }));
            }
            "notes" => {
                let add = step.split_whitespace().zip(step.split_whitespace().skip(1)).find(|(a, b)| is_int(a) && b.starts_with("note")).map(|(a, _)| a.to_string());
                let line = if has("clear") { format!("Cleared the notes in {tn}") } else if has("remove") { format!("Removed notes from {tn}") } else {
                    match add { Some(n) => format!("Added {n} note{} in {tn}", if n == "1" { "" } else { "s" }), None => format!("Changed notes in {tn}") }
                };
                put(format!("notes:{tn}:{step}"), line);
            }
            "midi" => {
                let name = flag("name").filter(|n| !n.is_empty()).map(|n| format!(" {n}")).unwrap_or_default();
                let bars = flag("bars").filter(|b| is_num(b)).map(|b| format!(", {b} bar{}", if b == "1" { "" } else { "s" })).unwrap_or_default();
                put(format!("midi:{step}"), format!("New MIDI clip{name} on {tn}{}{bars}", flag("at").map(|a| format!(" at bar {a}")).unwrap_or_default()))
            }
            "track" | "midi-track" => put(format!("track:{step}"), format!("Added the {} {}track", pos.join(" "), if cmd == "midi-track" { "MIDI " } else { "" })),
            "return" => put(format!("return:{step}"), "New return track".into()),
            "rename" => put(format!("rename:{t}"), format!("Renamed {} to {}", if t.starts_with('#') { tn.clone() } else { t.to_string() }, pos.get(1..).map(|x| x.join(" ")).unwrap_or_default())),
            "delete" => put(format!("delete:{step}"), format!("Deleted {}", list(&pos.iter().map(|x| if x.starts_with('#') { "a clip".to_string() } else { cx.name(x) }).collect::<Vec<_>>(), 3))),
            "gain" => put(format!("gain:{step}"), format!("{} gain {}", if pos.len() > 2 { format!("{} clips", pos.len() - 1) } else { tn.clone() }, db(pos.last().map(String::as_str).unwrap_or("")))),
            "warp" => put(format!("warp:{step}"), format!("Warp {} for {tn}", if pos.iter().any(|x| x == "off") { "off" } else { "on" })),
            "tempo" => put("tempo".into(), if is_num(t) && pos.len() == 1 { format!("Tempo {t} BPM") } else { "Changed the tempo map".into() }),
            "section" => {
                let act = p(1);
                let line = if t.chars().next().is_some_and(|c| c.is_ascii_digit()) && !act.is_empty() { format!("Section {} at bar {t}", pos[1..].join(" ")) }
                    else if act == "duplicate" { format!("Duplicated section {t}") }
                    else if act == "delete" { format!("Deleted section {t}") }
                    else if act == "move" || act == "copy" { format!("{} section {t}", if act == "move" { "Moved" } else { "Copied" }) }
                    else { "Changed sections".into() };
                put(format!("section:{step}"), line);
            }
            "offer" => {
                let wh = if t.starts_with('#') { tn.clone() } else { t.replace('/', " ") };
                let extra = rest.iter().filter(|x| matches!(x.as_str(), "--patch" | "--preset" | "--state" | "--cut")).count();
                let n = pos.len().saturating_sub(1) + extra;
                let line = if let Some(k) = flag("keep") { format!("{wh}: kept {k}") } else if has("clear") { format!("Cleared the sounds to try on {wh}") }
                    else { format!("{wh}: {n} sound{} to try", if n == 1 { "" } else { "s" }) };
                put(format!("offer:{t}"), line);
            }
            "send" => put(format!("send:{tn}:{}", p(1)), format!("{tn} send to {} {}", if p(1).is_empty() { "a return" } else { p(1) }, if p(2) == "off" { "off".to_string() } else { db(p(2)) })),
            "route" => put(format!("route:{tn}"), format!("{tn} output to {}", flag("output").filter(|x| !x.is_empty()).unwrap_or("Main"))),
            "time" => put(format!("time:{step}"), if t == "delete" { format!("Deleted bars {}–{}", flag("from").unwrap_or(""), flag("to").unwrap_or("")) } else { format!("Inserted time at bar {}", flag("at").unwrap_or("")) }),
            c if verb(c).is_some() => {
                let on: Vec<String> = pos.iter().filter(|x| !is_num(x)).map(|x| if x.starts_with('#') { "#".to_string() } else { cx.name(x) }).collect();
                let clips = on.iter().filter(|x| *x == "#").count();
                let mut named: Vec<String> = vec![];
                for x in on.iter().filter(|x| *x != "#") { if !named.contains(x) { named.push(x.clone()); } }
                let bare = ["import", "midi-import", "pattern", "score", "match-groove", "scale", "conform", "scene", "group", "vca", "mix-group"].contains(&c);
                let what2: Vec<String> = if bare { vec![] } else if clips > 1 { std::iter::once(format!("{clips} clips")).chain(named).collect() }
                    else if clips == 1 { std::iter::once(cx.name(pos.iter().find(|x| x.starts_with('#')).unwrap())).chain(named).collect() } else { named };
                put(format!("{c}:{step}"), format!("{}{}", verb(c).unwrap(), if what2.is_empty() { String::new() } else { format!(" {}", list(&what2, 3)) }));
            }
            // A command with no words here: its name and what it worked on, never flags, values or notes.
            _ => {
                let on: Vec<String> = rest.iter().take_while(|x| !x.starts_with("--")).filter(|x| !x.starts_with(['[', '{']) && !is_num(x)).map(|x| cx.name(x)).collect();
                put(format!("line:{step}"), format!("{cmd}{}", if on.is_empty() { String::new() } else { format!(" {}", list(&on, 3)) }));
            }
        }
    }
    let phrases: Vec<String> = said.iter().map(|(_, v)| cap(v)).collect();
    // No count: Show Steps has it.
    let say = if phrases.len() <= 2 { phrases.join(", ") } else { format!("{} and {} more", phrases[..2].join(", "), phrases.len() - 2 + usize::from(more)) };
    let mut steps = steps;
    if more { steps.push("…".into()); }
    Said { say, steps, n, phrases }
}

/// "batch of N: <lines>".
fn batch(what: &str) -> Option<(usize, &str)> {
    let r = what.strip_prefix("batch of ")?;
    let (n, body) = r.split_once(": ")?;
    Some((n.parse().ok()?, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_lines_on_one_track_merge() {
        let s = say_edit("batch of 2: mix Whoosh --volume -9; mix Whoosh --pan -0.3", None);
        assert_eq!(s.say, "Set Whoosh to −9 dB, panned 30% left");
        assert_eq!(s.n, 2);
        assert_eq!(s.steps.len(), 2);
    }
    #[test]
    fn single_commands_say_what_they_did() {
        assert_eq!(say_edit("tempo 98", None).say, "Tempo 98 BPM");
        assert_eq!(say_edit("mix Bass --volume 3", None).say, "Set Bass to +3 dB");
        assert_eq!(say_edit("notes Lead --clear", None).say, "Cleared the notes in Lead");
        assert_eq!(say_edit("section 17 Chorus", None).say, "Section Chorus at bar 17");
    }
    #[test]
    fn many_things_fold_into_two_and_a_count() {
        let s = say_edit("batch of 4: rename a b; rename c d; tempo 90; return x; …", None);
        assert!(s.say.ends_with("more"), "{}", s.say);
        assert_eq!(s.steps.last().map(String::as_str), Some("…"));
    }
    #[test]
    fn quoted_words_stay_together() {
        assert_eq!(words("rename 'Lead Synth' --x 1"), vec!["rename", "Lead Synth", "--x", "1"]);
        assert_eq!(say_edit("rename 'Old Name' New", None).say, "Renamed Old Name to New");
    }
}

/// A terminal agent's runs further apart than this are separate messages (web Collab.tsx).
pub const RUN_GAP_MS: f64 = 20.0 * 60_000.0;

/// Which runs share one message in the Chat (Leo 2026-12-03, quieter agent chat, pick 1: one message per ask): every
/// run of one ask (its thread) is one group; a terminal agent's runs (no thread) are one group until the person writes
/// (`breaks`: the times of the person's messages), 20 minutes pass or another agent runs (its Revert takes back only
/// its own). Input `(thread, agent, at)` newest first; groups come out newest first, each holding its runs' indexes
/// newest first.
pub fn group_runs(runs: &[(Option<&str>, &str, f64)], breaks: &[f64]) -> Vec<Vec<usize>> {
    let mut groups: Vec<(Option<&str>, Vec<usize>)> = vec![];
    for (i, (t, by, at)) in runs.iter().enumerate() {
        let joins = match t {
            Some(t) => groups.iter().position(|(g, _)| *g == Some(*t)),
            // The terminal group just after this run (newer), by the same agent, when nothing the person wrote sits
            // between them.
            None => groups.last().filter(|(g, v)| g.is_none() && {
                let last = *v.last().unwrap();
                let (_, newer_by, newer) = runs[last];
                newer_by == *by && newer - at <= RUN_GAP_MS && !breaks.iter().any(|b| b > at && *b < newer)
                    // nor another agent's run (an ask's) between them
                    && runs[last + 1..i].iter().all(|(_, agent, _)| agent == by)
            }).map(|_| groups.len() - 1),
        };
        match joins { Some(g) => groups[g].1.push(i), None => groups.push((*t, vec![i])) }
    }
    groups.into_iter().map(|(_, v)| v).collect()
}

#[cfg(test)]
mod group_tests {
    use super::group_runs;
    #[test]
    fn an_asks_runs_share_a_message() {
        let g = group_runs(&[(Some("a"), "Claude", 50.0), (Some("b"), "Claude", 40.0), (Some("a"), "Claude", 30.0)], &[]);
        assert_eq!(g, vec![vec![0, 2], vec![1]]);
    }
    #[test]
    fn a_terminal_agents_runs_are_one_message_until_the_person_writes() {
        let m = 60_000.0;
        // Newest first: three runs a minute apart, the person wrote between the second and the third.
        let g = group_runs(&[(None, "Claude", 10.0 * m), (None, "Claude", 9.0 * m), (None, "Claude", 7.0 * m)], &[8.0 * m]);
        assert_eq!(g, vec![vec![0, 1], vec![2]]);
    }
    #[test]
    fn a_terminal_agents_runs_more_than_20_minutes_apart_are_two_messages() {
        let m = 60_000.0;
        let g = group_runs(&[(None, "Claude", 60.0 * m), (None, "Claude", 30.0 * m), (None, "Claude", 29.0 * m)], &[]);
        assert_eq!(g, vec![vec![0], vec![1, 2]]);
    }
    #[test]
    fn two_terminal_agents_runs_are_two_messages() {
        let m = 60_000.0;
        let g = group_runs(&[(None, "Claude", 3.0 * m), (None, "Codex", 2.0 * m), (None, "Claude", 1.0 * m)], &[]);
        assert_eq!(g, vec![vec![0], vec![1], vec![2]]);
    }
    #[test]
    fn another_agents_ask_between_splits_a_terminal_agents_runs() {
        let g = group_runs(&[(Some("ask"), "Codex", 50.0), (None, "Claude", 40.0), (Some("ask"), "Codex", 30.0), (None, "Claude", 20.0)], &[]);
        assert_eq!(g, vec![vec![0, 2], vec![1], vec![3]]);
    }
}
