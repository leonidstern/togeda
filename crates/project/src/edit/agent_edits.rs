//! Agents' edits and Revert (web/src/arrange/agentEdits.ts): an agent's run is the Loro commits named
//! "<agent>: <what>" ("Claude: Bass −6 dB"); Revert takes exactly those back — every value they set goes back to what
//! it was before, what they made goes away — and keeps a value someone changed after the agent. One undo step.
use super::*;
use loro::{event::Diff, ContainerTrait, Frontiers, ID};
use std::collections::HashMap;

/// One commit of a run.
#[derive(Clone, Debug)]
pub struct Piece { pub peer: u64, pub counter: i32, pub len: i32, pub deps: Frontiers }

/// One agent run: every commit by one peer that carries one name.
#[derive(Clone, Debug)]
pub struct AgentEdit {
    /// peer@counter of its first commit.
    pub id: String,
    pub pieces: Vec<Piece>,
    pub by: String,
    pub what: String,
    /// Ms since 1970 (0 when the commits carry no time).
    pub at: f64,
    /// Its place in the history, newest highest (Lamport).
    pub order: u32,
    /// The comment thread it was asked in (" (re: comment <id>)" at the end of the name).
    pub thread: Option<String>,
}

/// "<agent>: <what>": 1-40 of `[\w .'-]`, then ": " and the rest.
fn named(msg: &str) -> Option<(&str, &str)> {
    let (by, what) = msg.split_once(": ")?;
    let ok = !by.is_empty() && by.chars().count() <= 40 && by.chars().all(|c| c.is_alphanumeric() || c == '_' || c == ' ' || c == '.' || c == '\'' || c == '-');
    (ok && !what.is_empty()).then_some((by, what))
}
/// The thread an asked agent's commits answer, at the end of the name.
fn thread_of(what: &str) -> (&str, Option<String>) {
    if let Some(i) = what.rfind(" (re: comment ") {
        let id = &what[i + 14..];
        if let Some(id) = id.strip_suffix(')') {
            if !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') { return (&what[..i], Some(id.to_string())); }
        }
    }
    (what, None)
}
/// A command line as a person reads it: notes given as JSON become "3 notes", `--agent x` / `--by x` dropped, spaces
/// folded (agentEdits.ts `readable`).
pub fn readable(what: &str) -> String {
    let c: Vec<char> = what.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        match json_notes_end(&c, i) {
            Some(end) => {
                let n = c[i..end].iter().collect::<String>().matches("\"pitch\"").count();
                if n > 0 { out.push_str(&format!("{n} note{}", if n == 1 { "" } else { "s" })); } else { out.push('…'); }
                i = end;
            }
            None => { out.push(c[i]); i += 1; }
        }
    }
    // \s--(agent|by)\s+\S+ out
    let c: Vec<char> = out.chars().collect();
    let mut kept = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_whitespace() && c[i + 1..].starts_with(&['-', '-']) {
            let rest: String = c[i + 3..].iter().collect();
            let word = ["agent", "by"].iter().find(|w| rest.starts_with(**w)).copied();
            if let Some(w) = word {
                let mut j = i + 3 + w.len();
                let ws0 = j;
                while j < c.len() && c[j].is_whitespace() { j += 1; }
                let k0 = j;
                while j < c.len() && !c[j].is_whitespace() { j += 1; }
                if j > k0 && k0 > ws0 { i = j; continue; }
            }
        }
        kept.push(c[i]);
        i += 1;
    }
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// `'?\[\s*\{[^]*?\}\s*\]'?` at `i`: where the match ends.
fn json_notes_end(c: &[char], i: usize) -> Option<usize> {
    let mut j = i;
    if c.get(j) == Some(&'\'') { j += 1; }
    if c.get(j) != Some(&'[') { return None; }
    j += 1;
    while c.get(j).is_some_and(|x| x.is_whitespace()) { j += 1; }
    if c.get(j) != Some(&'{') { return None; }
    j += 1;
    for k in j..c.len() {
        if c[k] != '}' { continue; }
        let mut m = k + 1;
        while c.get(m).is_some_and(|x| x.is_whitespace()) { m += 1; }
        if c.get(m) == Some(&']') {
            let end = m + 1;
            return Some(if c.get(end) == Some(&'\'') { end + 1 } else { end });
        }
    }
    None
}

/// Every change in the doc, oldest first per peer.
fn all_changes(doc: &LoroDoc) -> Vec<loro::ChangeMeta> {
    let mut out = vec![];
    for (peer, end) in doc.oplog_vv().iter() {
        let mut counter = 0i32;
        while counter < *end {
            let Some(m) = doc.get_change(ID::new(*peer, counter)) else { break };
            let next = m.id.counter + m.len as i32;
            if next <= counter { break; }
            counter = next;
            out.push(m);
        }
    }
    out
}

/// The agents' edits in the project, newest first (not this peer's own).
pub fn agent_edits(doc: &LoroDoc) -> Vec<AgentEdit> { agent_edits_for(doc, &std::collections::HashSet::new()) }

/// `agent_edits` where `own` are more peers of this person (earlier sessions on this computer): not agents' either.
pub fn agent_edits_for(doc: &LoroDoc, own: &std::collections::HashSet<u64>) -> Vec<AgentEdit> {
    let me = doc.peer_id();
    let mut runs: HashMap<(u64, String), AgentEdit> = HashMap::new();
    for c in all_changes(doc) {
        if c.id.peer == me || own.contains(&c.id.peer) { continue; }
        let Some(msg) = c.message.as_deref() else { continue };
        let Some((by, what)) = named(msg) else { continue };
        let at = c.timestamp as f64 * 1000.0;
        let run = runs.entry((c.id.peer, msg.to_string())).or_insert_with(|| {
            let (w, thread) = thread_of(what);
            AgentEdit { id: format!("{}@{}", c.id.peer, c.id.counter), pieces: vec![], by: by.to_string(), what: readable(w), at, order: c.lamport, thread }
        });
        run.pieces.push(Piece { peer: c.id.peer, counter: c.id.counter, len: c.len as i32, deps: c.deps.clone() });
        run.at = run.at.max(at);
        run.order = run.order.max(c.lamport);
    }
    let mut v: Vec<AgentEdit> = runs.into_values().collect();
    v.sort_by(|a, b| b.order.cmp(&a.order));
    v
}

fn same(a: &Option<ValueOrContainer>, b: &Option<ValueOrContainer>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(ValueOrContainer::Container(x)), Some(ValueOrContainer::Container(y))) => x.id() == y.id(),
        (Some(ValueOrContainer::Value(x)), Some(ValueOrContainer::Value(y))) => x == y,
        _ => false,
    }
}

/// Values put back / things removed, and values someone changed since (left as they are).
#[derive(Debug, Default, PartialEq)]
pub struct Reverted { pub put: usize, pub kept: usize }

impl Editor {
    /// Takes an agent's run back (no commit of its own: the caller's `tx` makes it one undo step).
    pub fn revert_agent_edit(&mut self, e: &AgentEdit) -> Result<Reverted> {
        let doc = self.doc.clone();
        doc.commit();
        let mut r = Reverted::default();
        let mut pieces = e.pieces.clone();
        pieces.sort_by(|a, b| b.counter.cmp(&a.counter)); // newest first, each against the project just before it
        for p in &pieces {
            let to = Frontiers::from(ID::new(p.peer, p.counter + p.len - 1));
            let diff = doc.diff(&p.deps, &to).map_err(|x| anyhow!("diff: {x}"))?;
            let before = doc.fork_at(&p.deps).map_err(|x| anyhow!("fork: {x}"))?;
            let mut items: Vec<_> = diff.iter().collect();
            items.sort_by_key(|(_, d)| matches!(d, Diff::Tree(_))); // values first, then the tracks it made
            for (cid, d) in items {
                let Some(now) = doc.get_container(cid.clone()) else { continue };
                // (a container an earlier revert or edit took away: agentEdits.ts skips it)
                if now.is_deleted() { continue; }
                match (d, now) {
                    (Diff::Map(m), Container::Map(now)) => {
                        let old = match before.get_container(cid.clone()) { Some(Container::Map(o)) => Some(o), _ => None };
                        for (k, v) in m.updated.iter() {
                            if !same(&now.get(k), v) { r.kept += 1; continue; }
                            match old.as_ref().and_then(|o| o.get(k)) {
                                None => { now.delete(k)?; r.put += 1; }
                                Some(ValueOrContainer::Value(was)) => { now.insert(k, was)?; r.put += 1; }
                                Some(_) => r.kept += 1, // a whole part replaced (no Togeda edit does this)
                            }
                        }
                    }
                    (Diff::Tree(t), Container::Tree(tree)) => {
                        for it in t.diff.iter() {
                            match &it.action {
                                loro::TreeExternalDiff::Create { .. } => {
                                    if tree.contains(it.target) && !tree.is_node_deleted(&it.target).unwrap_or(true) { tree.delete(it.target)?; r.put += 1; }
                                }
                                loro::TreeExternalDiff::Move { parent, old_parent, old_index, .. } => {
                                    if tree.parent(it.target).as_ref() == Some(parent) { tree.mov_to(it.target, *old_parent, *old_index)?; r.put += 1; } else { r.kept += 1; }
                                }
                                _ => r.kept += 1, // a deleted track or group: Trash and versions bring those back
                            }
                        }
                    }
                    _ => r.kept += 1,
                }
            }
        }
        self.fresh();
        Ok(r)
    }
}

#[cfg(test)]
mod readable_tests {
    use super::readable;
    #[test]
    fn notes_json_becomes_a_count() {
        assert_eq!(readable(r#"midi Keys --at 5 --notes [{"pitch":"D3","at":0},{"pitch":"F3","at":4}] --agent Claude"#), "midi Keys --at 5 --notes 2 notes");
        assert_eq!(readable(r#"midi Keys --notes '[ {"pitch":"D3"} ]'"#), "midi Keys --notes 1 note");
        assert_eq!(readable("x [{a}] y"), "x … y");
        assert_eq!(readable("mix Bass --by Anna  --volume -3"), "mix Bass --volume -3");
        assert_eq!(readable("keep [ not json"), "keep [ not json");
    }
}
