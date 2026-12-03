//! `togeda schema commands [<command>]` (Leo 2026-12-03, "do recs" on the Stratawright comparison, rec 3): every
//! command with its arguments and flags as JSON, read from the same usage lines `togeda help` prints, so it can never
//! fall behind them; plus the global flags and the exit codes with their hints.
use crate::json::*;
use anyhow::Result;

/// One token of a usage line.
#[derive(Debug, Clone, PartialEq)]
enum Tok { Open, Close, Bar, Word(String) }

fn tokens(usage: &str) -> Vec<Tok> {
    let mut out = vec![];
    let cs: Vec<char> = usage.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        match c {
            ' ' => { i += 1; }
            '[' => { out.push(Tok::Open); i += 1; }
            ']' => { out.push(Tok::Close); i += 1; }
            '|' => { out.push(Tok::Bar); i += 1; }
            '<' | '"' | '\'' => {
                let end = if c == '<' { '>' } else { c };
                let j = cs[i + 1..].iter().position(|x| *x == end).map_or(cs.len(), |p| i + 1 + p + 1);
                // A placeholder runs on into "…" or a following word part (<bar>=<n>, <#clip…>).
                let mut k = j.min(cs.len());
                while k < cs.len() && !" []|".contains(cs[k]) { k += 1; }
                out.push(Tok::Word(cs[i..k].iter().collect()));
                i = k;
            }
            _ => {
                let mut k = i;
                while k < cs.len() && !" []|".contains(cs[k]) { k += 1; }
                out.push(Tok::Word(cs[i..k].iter().collect()));
                i = k;
            }
        }
    }
    out
}

/// What a usage line takes: its positional arguments, flags and literal words (subcommands, choices).
#[derive(Debug, Default, PartialEq)]
pub struct Shape { pub args: Vec<(String, bool, bool)>, pub flags: Vec<(String, Option<String>, bool)>, pub words: Vec<String>, pub alternatives: bool }

pub fn shape_of(usage: &str) -> Shape {
    let toks = tokens(usage);
    let mut sh = Shape::default();
    // Top-level alternatives ("a | b") make nothing required for sure.
    let mut depth = 0i32;
    for t in &toks { match t { Tok::Open => depth += 1, Tok::Close => depth -= 1, Tok::Bar if depth == 0 => sh.alternatives = true, _ => {} } }
    depth = 0;
    let mut i = 1; // past the command's own name
    while i < toks.len() {
        match &toks[i] {
            Tok::Open => depth += 1,
            Tok::Close => depth -= 1,
            Tok::Bar => {}
            Tok::Word(w) => {
                let required = depth == 0 && !sh.alternatives;
                if let Some(name) = w.strip_prefix("--") {
                    let value = match toks.get(i + 1) { Some(Tok::Word(v)) if !v.starts_with("--") => { i += 1; Some(v.clone()) } _ => None };
                    // a flag's value with alternatives (`--mode a|b`): its choices joined back
                    let value = value.map(|mut v| { while depth > 0 { let (Some(Tok::Bar), Some(Tok::Word(x))) = (toks.get(i + 1), toks.get(i + 2)) else { break }; if x.starts_with("--") { break; } v = format!("{v}|{x}"); i += 2; } v });
                    let name = name.trim_end_matches(['…', ',']).to_string();
                    if let Some(f) = sh.flags.iter_mut().find(|f| f.0 == name) { f.2 |= required; if f.1.is_none() { f.1 = value; } } else { sh.flags.push((name, value, required)); }
                } else if w.starts_with('<') || w.starts_with('#') {
                    // flags written inside a placeholder (`<files|links… --on-request>`) are flags too, none required
                    let parts: Vec<&str> = w.split(|c: char| c.is_whitespace() || "<>|".contains(c)).filter(|x| !x.is_empty()).collect();
                    for (pi, p) in parts.iter().enumerate() {
                        let Some(f) = p.strip_prefix("--") else { continue };
                        let f = f.trim_end_matches(['…', ',']).to_string();
                        // the word after it is its value, as outside a placeholder
                        let v = parts.get(pi + 1).filter(|x| !x.starts_with("--")).map(|x| x.to_string());
                        if !f.is_empty() && !sh.flags.iter().any(|x| x.0 == f) { sh.flags.push((f, v, false)); }
                    }
                    let repeats = w.contains('…');
                    let name = w.replace('…', "");
                    if !sh.args.iter().any(|a| a.0 == name) { sh.args.push((name, required, repeats)); }
                } else if w != "…" && !w.starts_with('-') && !sh.words.contains(w) {
                    sh.words.push(w.clone());
                }
            }
        }
        i += 1;
    }
    sh
}

fn command_j(name: &str, usage: &str, help: &str, write: Option<bool>) -> J {
    let sh = shape_of(usage);
    obj(vec![
        ("name", s(name)), ("usage", s(format!("togeda {usage}"))), ("help", s(help)), ("write", write.map_or(J::Null, J::Bool)),
        ("args", arr(sh.args.iter().map(|(n, req, rep)| obj(vec![("name", s(n.clone())), ("required", J::Bool(*req)), ("repeats", J::Bool(*rep))])).collect())),
        ("flags", arr(sh.flags.iter().map(|(n, v, req)| obj(vec![("name", s(format!("--{n}"))), ("value", v.clone().map_or(J::Null, J::Str)), ("required", J::Bool(*req))])).collect())),
        ("words", arr(sh.words.iter().map(|w| s(w.clone())).collect())),
        ("alternatives", J::Bool(sh.alternatives)),
    ])
}

/// Every command: the ops (with `write`), then the commands outside the op tables, from their help lines.
fn commands() -> Vec<J> {
    let mut out: Vec<J> = crate::ops_core::all_ops().map(|o| command_j(o.name, o.usage, o.help, Some(o.write))).collect();
    for l in crate::help_lines() {
        let Some(rest) = l.strip_prefix("togeda ") else { continue };
        let name = rest.split(' ').next().unwrap_or("");
        if crate::ops_core::find_op(name).is_some() { continue; }
        let (usage, help) = rest.split_once("   ").map_or((rest, ""), |(u, h)| (u.trim_end(), h.trim()));
        // `watch` has two lines (the file and the window): both kept, the second named by its flag.
        out.push(command_j(name, usage, help, None));
    }
    out
}

pub fn schema_commands(rest: &[String]) -> Result<String> {
    let all = commands();
    if let Some(w) = rest.first() {
        let hit: Vec<J> = all.into_iter().filter(|c| matches!(c.get("name"), Some(J::Str(n)) if n == w)).collect();
        if hit.is_empty() { return Err(crate::util::usage(format!("no command \"{w}\": togeda schema commands lists them all"))); }
        return Ok(if hit.len() == 1 { hit[0].pretty() } else { arr(hit).pretty() });
    }
    Ok(obj(vec![
        ("globalFlags", arr([
            ("--json", None, "answer {ok, command, result, changes}; a failure {ok: false, command, error, code, hint}"),
            ("--dry-run", None, "a write says what it would change and saves nothing"),
            ("--agent", Some("<name>"), "names the edits (or TOGEDA_AGENT)"),
            ("--alt", Some("<name>"), "works in the project's alternative of that name"),
            ("--icon", Some("<svg|png>"), "your own picture for --agent in the person's toolbar (or TOGEDA_AGENT_ICON)"),
        ].into_iter().map(|(n, v, h)| obj(vec![("name", s(n)), ("value", v.map_or(J::Null, s)), ("help", s(h))])).collect())),
        ("exitCodes", arr(crate::EXIT_CODES.iter().map(|(c, e, h)| obj(vec![("code", s(*c)), ("exit", n(*e as f64)), ("hint", s(*h))])).collect())),
        ("commands", arr(all)),
    ]).pretty())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_usage_line_gives_its_args_flags_and_words() {
        let sh = shape_of("trim <project> <#clip…> [--start <bar>] [--end <bar>] [--slip <ms>]");
        assert_eq!(sh.args, vec![("<project>".into(), true, false), ("<#clip>".into(), true, true)]);
        assert_eq!(sh.flags, vec![("start".into(), Some("<bar>".into()), false), ("end".into(), Some("<bar>".into()), false), ("slip".into(), Some("<ms>".into()), false)]);
        assert!(!sh.alternatives);
    }
    #[test]
    fn a_flag_outside_brackets_is_required_and_choices_stay_together() {
        let sh = shape_of("midi <project> <track> --at <bar> [--bars n] [--mode complex|repitch|beats] [--done]");
        assert_eq!(sh.flags[0], ("at".into(), Some("<bar>".into()), true));
        assert_eq!(sh.flags[1], ("bars".into(), Some("n".into()), false));
        assert_eq!(sh.flags[2], ("mode".into(), Some("complex|repitch|beats".into()), false));
        assert_eq!(sh.flags[3], ("done".into(), None, false));
    }
    #[test]
    fn an_ellipsis_after_a_flag_is_its_value_and_flags_inside_a_placeholder_count() {
        let sh = shape_of("library <files|links… --on-request> <#clip --a … --b …> [--category … --mood …]");
        assert!(sh.flags.contains(&("on-request".into(), None, false)), "{:?}", sh.flags);
        assert!(sh.flags.contains(&("a".into(), Some("…".into()), false)), "{:?}", sh.flags);
        assert!(sh.flags.contains(&("category".into(), Some("…".into()), false)), "{:?}", sh.flags);
        assert!(sh.flags.contains(&("mood".into(), Some("…".into()), false)), "{:?}", sh.flags);
    }
    #[test]
    fn schema_itself_is_listed() { assert!(commands().iter().any(|c| matches!(c.get("name"), Some(J::Str(n)) if n == "schema"))); }
    #[test]
    fn top_level_alternatives_make_nothing_surely_required() {
        let sh = shape_of("time <project> insert --at <bar> --bars n | delete --from <bar> --to <bar>");
        assert!(sh.alternatives);
        assert!(sh.flags.iter().all(|f| !f.2));
        assert_eq!(sh.words, vec!["insert".to_string(), "delete".to_string()]);
    }
    #[test]
    fn every_command_reads_and_the_list_names_each_op() {
        let all = commands();
        for op in crate::ops_core::all_ops() {
            assert!(all.iter().any(|c| matches!(c.get("name"), Some(J::Str(n)) if n == op.name)), "{} is missing", op.name);
        }
        for c in &all {
            let Some(J::Arr(args)) = c.get("args") else { panic!("{c:?}") };
            if matches!(c.get("write"), Some(J::Bool(_))) && !matches!(c.get("name"), Some(J::Str(n)) if n == "color") {
                assert!(args.iter().any(|a| matches!(a.get("name"), Some(J::Str(n)) if n == "<project>")), "{:?} takes no <project>", c.get("usage"));
            }
        }
    }
}
