//! Project-level commands of `togeda.ts`: the locked-from-Claude bars check (`lockGuard`), `selection` and `show`
//! (what the Togeda window answers through its inbox), and the global `schema`, `guide` and `agent-brief`.
use crate::args::Args;
use crate::json::*;
use crate::ops_core::{Op, Out};
use crate::project::{ask_window, window_has, window_state, Ask, Open, WinState};
use anyhow::{bail, Result};

/// An error with its own code (errors.ts `CliError`), where the words alone say another one.
pub use togeda_project::link::CliError;

// ---------- sections locked from Claude ----------

/// A write run's check against the bars the person locked from Claude (togeda.ts `lockGuard`): the print of those
/// bars before the command must be the print after it.
pub struct LockGuard { locks: Vec<(i64, i64)>, before: String }
/// None when nothing is locked.
pub fn lock_guard(o: &Open) -> Option<LockGuard> {
    let s = o.ed.song();
    let locks = togeda_project::locks::song_locks(&s);
    if locks.is_empty() { return None; }
    let before = togeda_project::locks::locked_print(&s, &locks);
    Some(LockGuard { locks, before })
}
/// A track's clips that sit in bars locked from Claude: deleting the track would take them out.
pub fn track_in_locks(o: &Open, track: &str) -> Result<()> {
    let s = o.ed.song();
    let locks = togeda_project::locks::song_locks(&s);
    let Some(map) = s.tempo.as_ref().filter(|_| !locks.is_empty()) else { return Ok(()) };
    let ranges: Vec<(f64, f64)> = locks.iter().map(|&(f, t)| (map.tick_of_bar((f - 1) as f64), map.tick_of_bar(t as f64))).collect();
    if s.clips.iter().any(|c| c.span.t == track && ranges.iter().any(|r| c.span.s < r.1 && c.end_tick > r.0)) {
        return Err(CliError("locked", "that track has clips in bars locked from Claude (Lock from Claude on their sections): leave it (edit around them, or ask the person to unlock them); nothing saved".into()).into());
    }
    Ok(())
}
impl LockGuard {
    pub fn check(&self, o: &Open) -> Result<()> {
        let after = o.ed.song();
        // Every bar locked before stays locked: a section added, moved or deleted can't shorten a lock either.
        let still = togeda_project::locks::song_locks(&after);
        let kept = self.locks.iter().all(|l| still.iter().any(|a| a.0 <= l.0 && a.1 >= l.1));
        if kept && togeda_project::locks::locked_print(&after, &self.locks) == self.before { return Ok(()); }
        let bars = self.locks.iter().map(|l| if l.1 >= togeda_project::locks::LAST_BAR { format!("{} to the end", l.0) } else { format!("{}-{}", l.0, l.1) }).collect::<Vec<_>>().join(", ");
        Err(CliError("locked", format!("bars {bars} are locked from Claude (Lock from Claude on their sections): leave them as they are (edit around them, or ask the person to unlock them); nothing saved")).into())
    }
}

// ---------- the window: selection, show ----------

pub const OPS_PROJECT: &[Op] = &[
    Op { name: "selection", usage: "selection <project> [--json]", write: false,
        help: "what you have selected in the Togeda window now: tracks, a time range, clips, notes, the playhead (the project must be open there)", run: selection },
    Op { name: "show", usage: "show <project> <bar>[-<bar>] [--track <track>] [--play]", write: false,
        help: "points the person at bars in the Togeda window: selects them (on one track with --track), scrolls there and moves the playhead; --play plays from there", run: show },
];

/// `windowAsk`: a question for the open window, its JSON answer or why not.
fn window_ask(o: &Open, body: &J) -> Result<J> {
    if window_state(&o.own) == Some(WinState::Old) { bail!("Togeda's window runs an older page: click Restart on its \"New version is ready\" bar, then try again"); }
    if !window_has(&o.own) { bail!("the project isn't open in the Togeda app here: open it there first"); }
    let Some(answer) = ask_window(&o.own, &Ask::Ask(body.compact()), 10_000)? else { bail!("the Togeda window didn't answer (10 s)") };
    if !answer.starts_with('{') { bail!("the Togeda window: {answer}"); }
    parse_j(&answer)
}

fn truthy(j: Option<&J>) -> bool { match j { None | Some(J::Null) => false, Some(J::Bool(b)) => *b, Some(J::Num(x)) => *x != 0.0 && !x.is_nan(), Some(J::Str(t)) => !t.is_empty(), _ => true } }
/// A value in a template string, as JavaScript writes it.
fn js(j: Option<&J>) -> String {
    match j {
        None => "undefined".into(), Some(J::Null) => "null".into(), Some(J::Bool(b)) => b.to_string(), Some(J::Num(x)) => num(*x), Some(J::Str(t)) => t.clone(),
        Some(J::Arr(a)) => a.iter().map(|x| if matches!(x, J::Null) { String::new() } else { js(Some(x)) }).collect::<Vec<_>>().join(","),
        Some(J::Obj(_)) => "[object Object]".into(),
    }
}
fn list(j: Option<&J>) -> &[J] { match j { Some(J::Arr(a)) => a, _ => &[] } }
fn joined(j: Option<&J>, sep: &str) -> String { list(j).iter().map(|x| if matches!(x, J::Null) { String::new() } else { js(Some(x)) }).collect::<Vec<_>>().join(sep) }

fn selection(o: &mut Open, _: &Args) -> Result<Out> {
    o.read_only = true;
    let r = window_ask(o, &obj(vec![("op", s("selection"))]))?;
    if crate::json_out() { return Ok(Out::Json(r)); }
    let mut lines = vec![format!("playhead {}{}", js(r.get("playhead")), if truthy(r.get("playing")) { " (playing)" } else { "" })];
    if !list(r.get("tracks")).is_empty() { lines.push(format!("tracks: {}", joined(r.get("tracks"), ", "))); }
    if let Some(g) = r.get("range").filter(|g| truthy(Some(g))) { lines.push(format!("range: {} to {} on {}", js(g.get("from")), js(g.get("to")), joined(g.get("tracks"), ", "))); }
    for c in list(r.get("clips")) { lines.push(format!("clip {} on {}, {}-{}  #{}", js(c.get("name")), js(c.get("track")), js(c.get("from")), js(c.get("to")), js(c.get("id")))); }
    if let Some(nt) = r.get("notes").filter(|g| truthy(Some(g))) {
        let picked = list(nt.get("notes"));
        let tail = if picked.is_empty() { String::new() } else { format!(": {}", picked.iter().map(|n| format!("{}@{}", js(n.get("pitch")), js(n.get("at")))).collect::<Vec<_>>().join(" ")) };
        lines.push(format!("{} notes selected in #{}{}", js(nt.get("count")), js(nt.get("clip")), tail));
    }
    Ok(Out::Text(if lines.len() > 1 { lines.join("\n") } else { format!("{}\nnothing selected", lines[0]) }))
}

fn show(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    let first = a.pos.first().cloned().unwrap_or_default();
    let mut parts = first.split('-');
    let (from, to) = (parts.next().unwrap_or(""), parts.next());
    if from.is_empty() { return Err(crate::util::usage("usage: togeda show <project> <bar>[-<bar>]: which bars, like 17-25")); }
    let track = match a.flags.get("track") { Some(Some(t)) => s(t.clone()), _ => J::Null };
    let play = matches!(a.flags.get("play"), Some(None)) || matches!(a.flags.get("play"), Some(Some(v)) if !v.is_empty());
    let r = window_ask(o, &obj(vec![("op", s("show")), ("from", s(from)), ("to", to.map_or(J::Null, s)), ("track", track), ("play", J::Bool(play))]))?;
    let Some(sh) = r.get("shown") else { bail!("Cannot read properties of undefined (reading 'from')") };
    Ok(Out::Text(format!("shown {} to {}{}{}", js(sh.get("from")), js(sh.get("to")), if truthy(sh.get("track")) { format!(" on {}", js(sh.get("track"))) } else { String::new() }, if truthy(r.get("playing")) { ", playing" } else { "" })))
}

/// `JSON.parse`, into an ordered value (the window's answer keeps its key order in `--json`).
pub fn parse_j(t: &str) -> Result<J> {
    struct P<'a> { b: &'a [u8], i: usize }
    impl P<'_> {
        fn ws(&mut self) { while self.b.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) { self.i += 1; } }
        fn lit(&mut self, w: &str, v: J) -> Result<J> { if self.b[self.i..].starts_with(w.as_bytes()) { self.i += w.len(); Ok(v) } else { bail!("Unexpected token in JSON at position {}", self.i) } }
        fn val(&mut self) -> Result<J> {
            self.ws();
            match self.b.get(self.i) {
                Some(b'{') => {
                    self.i += 1; let mut o = vec![]; self.ws();
                    if self.b.get(self.i) == Some(&b'}') { self.i += 1; return Ok(J::Obj(o)); }
                    loop {
                        self.ws(); let J::Str(k) = self.val()? else { bail!("Unexpected token in JSON at position {}", self.i) };
                        self.ws(); if self.b.get(self.i) != Some(&b':') { bail!("Unexpected token in JSON at position {}", self.i) } self.i += 1;
                        let v = self.val()?;
                        if let Some(e) = o.iter_mut().find(|(x, _): &&mut (String, J)| *x == k) { e.1 = v; } else { o.push((k, v)); }
                        self.ws();
                        match self.b.get(self.i) { Some(b',') => self.i += 1, Some(b'}') => { self.i += 1; return Ok(J::Obj(o)); } _ => bail!("Unexpected token in JSON at position {}", self.i) }
                    }
                }
                Some(b'[') => {
                    self.i += 1; let mut a = vec![]; self.ws();
                    if self.b.get(self.i) == Some(&b']') { self.i += 1; return Ok(J::Arr(a)); }
                    loop {
                        a.push(self.val()?); self.ws();
                        match self.b.get(self.i) { Some(b',') => self.i += 1, Some(b']') => { self.i += 1; return Ok(J::Arr(a)); } _ => bail!("Unexpected token in JSON at position {}", self.i) }
                    }
                }
                Some(b'"') => {
                    self.i += 1; let mut out = Vec::new();
                    loop {
                        let Some(&c) = self.b.get(self.i) else { bail!("Unterminated string in JSON at position {}", self.i) };
                        self.i += 1;
                        match c {
                            b'"' => return Ok(J::Str(String::from_utf8_lossy(&out).into_owned())),
                            b'\\' => {
                                let e = *self.b.get(self.i).unwrap_or(&b' '); self.i += 1;
                                match e {
                                    b'n' => out.push(b'\n'), b't' => out.push(b'\t'), b'r' => out.push(b'\r'), b'b' => out.push(8), b'f' => out.push(12),
                                    b'u' => {
                                        let hex = |p: &P, at: usize| p.b.get(at..at + 4).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u32::from_str_radix(h, 16).ok());
                                        let mut cp = hex(self, self.i).unwrap_or(0xfffd); self.i += 4;
                                        if (0xd800..0xdc00).contains(&cp) && self.b.get(self.i) == Some(&b'\\') && self.b.get(self.i + 1) == Some(&b'u') {
                                            if let Some(lo) = hex(self, self.i + 2).filter(|l| (0xdc00..0xe000).contains(l)) { cp = 0x10000 + ((cp - 0xd800) << 10) + (lo - 0xdc00); self.i += 6; }
                                        }
                                        out.extend_from_slice(char::from_u32(cp).unwrap_or('\u{fffd}').to_string().as_bytes());
                                    }
                                    c => out.push(c),
                                }
                            }
                            c => out.push(c),
                        }
                    }
                }
                Some(b't') => self.lit("true", J::Bool(true)), Some(b'f') => self.lit("false", J::Bool(false)), Some(b'n') => self.lit("null", J::Null),
                Some(c) if c.is_ascii_digit() || *c == b'-' => {
                    let st = self.i; self.i += 1;
                    while self.b.get(self.i).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-')) { self.i += 1; }
                    std::str::from_utf8(&self.b[st..self.i]).ok().and_then(|x| x.parse::<f64>().ok()).map(J::Num).ok_or_else(|| anyhow::anyhow!("Unexpected number in JSON at position {st}"))
                }
                _ => bail!("Unexpected token in JSON at position {}", self.i),
            }
        }
    }
    let mut p = P { b: t.as_bytes(), i: 0 };
    let v = p.val()?; p.ws();
    if p.i < p.b.len() { bail!("Unexpected token in JSON at position {}", p.i); }
    Ok(v)
}

// ---------- schema, guide, agent-brief ----------

/// The global commands that need no project; None for any other command.
pub fn global(cmd: &str, rest: &[String]) -> Option<Result<String>> {
    match cmd { "schema" => Some(schema(rest)), "guide" => Some(guide(rest)), "agent-brief" => Some(Ok(agent_brief(rest))), _ => None }
}

const SCHEMAS: [(&str, &str); 3] = [("plan", include_str!("data/schema_plan.json")), ("error", include_str!("data/schema_error.json")), ("video", include_str!("data/schema_video.json"))];
/// JSON Schema of a command's `--json` answer (the files are `togeda schema <name>` of the Node CLI).
fn schema(rest: &[String]) -> Result<String> {
    let known = SCHEMAS.iter().map(|k| k.0).collect::<Vec<_>>().join("|");
    match rest.first().and_then(|w| SCHEMAS.iter().find(|k| k.0 == w)) {
        Some(k) => Ok(k.1.trim_end_matches('\n').to_string()),
        None => Err(CliError(if !rest.is_empty() { "not_found" } else { "usage" }, format!("usage: togeda schema {known}{}", rest.first().map_or(String::new(), |w| format!(" (no schema for \"{w}\" yet)")))).into()),
    }
}

/// The repo's Claude skill is the agents' guide, without its header.
const SKILL: &str = include_str!("../../../.claude/skills/togeda/SKILL.md");
fn guide_all() -> String {
    let mut t = SKILL;
    if t.starts_with("---") {
        if let Some(j) = t[3..].match_indices("---").map(|m| m.0 + 3).find(|j| t[j + 3..].starts_with('\n')) { t = t[j + 3..].trim_start_matches('\n'); }
    }
    t.trim().to_string()
}
/// `split(/\n(?=## )/)`.
fn sections_of(all: &str) -> Vec<&str> {
    let mut out = vec![]; let mut from = 0;
    for (i, _) in all.match_indices("\n## ") { out.push(&all[from..i]); from = i + 1; }
    out.push(&all[from..]);
    out
}
fn heading(sec: &str) -> &str { let l = sec.split('\n').next().unwrap_or(""); l.strip_prefix("## ").unwrap_or(l) }
fn guide(rest: &[String]) -> Result<String> {
    let all = guide_all();
    let parts = sections_of(&all);
    if rest.first().is_some_and(|w| w == "--sections") { return Ok(parts[1..].iter().map(|x| heading(x)).collect::<Vec<_>>().join("\n")); }
    if !rest.is_empty() {
        let w = rest.join(" ").to_lowercase();
        let hit: Vec<&str> = parts[1..].iter().copied().filter(|x| x.split('\n').next().unwrap_or("").to_lowercase().contains(&w)).collect();
        return if hit.is_empty() { Err(crate::util::usage(format!("no section with \"{}\"; togeda guide --sections lists them", rest.join(" ")))) } else { Ok(hit.join("\n\n")) };
    }
    Ok(all)
}

/// Every command, as `togeda help` lists them in the Node CLI (the brief names commands this CLI doesn't have yet too).
const HELP: &str = include_str!("data/help.txt");
const OP_USAGES: &str = include_str!("data/usages.txt");
fn agent_brief(rest: &[String]) -> String {
    let full = rest.iter().any(|x| x == "--full") || std::env::var("TOGEDA_BRIEF").is_ok_and(|v| v == "full");
    let guide = guide_all();
    let all = HELP.trim_end_matches('\n');
    if full {
        let head = include_str!("data/brief_full_head.txt").trim_end_matches('\n');
        return format!("{head}\n\n{guide}\n\n## Every command (togeda help)\n{all}");
    }
    let head = include_str!("data/brief_slim_head.txt").trim_end_matches('\n');
    let sections = sections_of(&guide);
    let keep: Vec<&str> = sections.iter().copied().filter(|x| x.starts_with("## Asked from a comment") || x.starts_with("## How things are written")).collect();
    let usages: Vec<&str> = OP_USAGES.lines().collect();
    let ops_words: std::collections::HashSet<&str> = usages.iter().filter_map(|u| u.split(' ').next()).collect();
    let mut index: Vec<String> = all.split('\n').filter(|l| l.starts_with("togeda ") && !ops_words.contains(l.split(' ').nth(1).unwrap_or(""))).map(|l| l.split_once("  ").map_or(l, |x| x.0).to_string()).collect();
    index.extend(usages.iter().map(|u| format!("togeda {u}")));
    let names = sections[1..].iter().map(|x| format!("- {}", heading(x))).collect::<Vec<_>>().join("\n");
    format!("{head}\n\n{}\n\n## The guide's sections (togeda guide <section>)\n{names}\n\n## Every command (togeda help <command> for its help)\n{}", keep.join("\n"), index.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_parse_keeps_order() {
        assert_eq!(parse_j("{\"b\": 1, \"a\": [true, null, \"x\\n\\u00e9\"], \"c\": {}}").unwrap().compact(), "{\"b\":1,\"a\":[true,null,\"x\\né\"],\"c\":{}}");
        assert!(parse_j("{").is_err());
    }
    #[test]
    fn help_snapshot_covers_the_ported_commands() {
        // The brief reads the Node CLI's help; every line this CLI's help prints must be one of its lines.
        let node: std::collections::HashSet<&str> = HELP.lines().collect();
        let missing: Vec<String> = crate::help_lines().into_iter().filter(|l| !l.is_empty() && !node.contains(l.as_str()) && !l.starts_with("togeda color ")).collect();
        assert!(missing.is_empty(), "not in data/help.txt: {missing:?}");
    }
    #[test]
    fn locks_read_like_readextra() {
        let p: serde_json::Value = serde_json::json!({"locks": [{"from": 9, "to": 12}, {"from": 1, "to": 4}, {"from": 5, "to": 6}, {"from": 0, "to": 3}, {"from": "x", "to": 3}]});
        assert_eq!(togeda_project::locks::read_locks(Some(&p)), vec![(1, 6), (9, 12)]);
    }
}
