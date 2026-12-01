//! `parse(argv)` of togeda.ts: positionals, and `--flag [value]` (a value unless the next word starts with `--`).
use std::collections::HashMap;

#[derive(Debug, Default, Clone)]
pub struct Args {
    pub pos: Vec<String>,
    /// None is JavaScript's `true` (a flag with no value).
    pub flags: HashMap<String, Option<String>>,
    /// Every flag in the order given (a repeated one, like `--choice`, keeps each value).
    pub order: Vec<(String, Option<String>)>,
}

impl Args {
    pub fn parse(argv: &[String]) -> Args {
        let mut a = Args::default();
        let mut i = 0;
        while i < argv.len() {
            let s = &argv[i];
            if let Some(k) = s.strip_prefix("--") {
                let v = match argv.get(i + 1) { Some(n) if !n.starts_with("--") => { i += 1; Some(n.clone()) } _ => None };
                a.order.push((k.to_string(), v.clone()));
                a.flags.insert(k.to_string(), v);
            } else { a.pos.push(s.clone()); }
            i += 1;
        }
        a
    }
    pub fn has(&self, k: &str) -> bool { self.flags.contains_key(k) }
    /// `String(a.flags[k])`: the value, "true" for a flag with none; None when the flag isn't there.
    pub fn str(&self, k: &str) -> Option<String> { self.flags.get(k).map(|v| v.clone().unwrap_or_else(|| "true".into())) }
}
