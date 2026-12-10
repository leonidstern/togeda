//! Agents' edits and Revert (web/src/arrange/agentEdits.ts): an agent's run is the Loro commits named
//! "<agent>: <what>" ("Claude: Bass −6 dB"); Revert takes exactly those back — every value they set goes back to what
//! it was before, what they made goes away — and keeps a value someone changed after the agent. One undo step.
use super::*;
use loro::{event::Diff, ContainerTrait, Frontiers, ID};
use std::collections::HashMap;

/// One commit of a run.
#[derive(Clone, Debug)]
pub struct Piece { pub peer: u64, pub counter: i32, pub len: i32, pub deps: Frontiers, pub lamport: u32 }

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
pub fn thread_of(what: &str) -> (&str, Option<String>) {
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
    READS.with(|n| n.set(n.get() + 1));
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
        run.pieces.push(Piece { peer: c.id.peer, counter: c.id.counter, len: c.len as i32, deps: c.deps.clone(), lamport: c.lamport });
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
        // A number is the same number however it was stored (0 and 0.0: `lnum` keeps whole numbers as integers).
        (Some(ValueOrContainer::Value(x)), Some(ValueOrContainer::Value(y))) => x == y || match (x, y) {
            (LoroValue::I64(a), LoroValue::Double(b)) | (LoroValue::Double(b), LoroValue::I64(a)) => *a as f64 == *b,
            _ => false,
        },
        _ => false,
    }
}

/// What of each run in `es` (one ask, any order) still shows in the project: a value it set that is still there and
/// isn't what the ask found when it started, a track it made that is still there, a move or delete that still holds.
/// A run the ask took back later (−6 dB, then back, then −3 dB), its own reverts, and a run the person reverted or
/// overwrote come out `false`: the Chat hides what cancels out (Leo 2026-12-03, quieter agent chat, pick 3).
pub fn what_is_left(doc: &LoroDoc, es: &[AgentEdit]) -> Vec<bool> { traced(doc, es).left(doc) }

/// What a set of runs did, read from the history (`trace`): it never changes once the runs are there, so the app keeps
/// it and only checks it against the project as it is now (`left`, `params_left`) when the project changes. Reading
/// it walks a diff per commit (milliseconds a run), and redoing that on every edit stalled the window (Leo 2026-12-04,
/// "adding scenes is super laggy").
pub struct Traced { start: Starts, did: Vec<Did> }

pub fn traced(doc: &LoroDoc, es: &[AgentEdit]) -> Traced {
    TRACES.with(|n| n.set(n.get() + 1));
    let (start, did) = trace(doc, es);
    Traced { start, did }
}

thread_local! {
    /// How many times runs were read from the history on this thread (tests check an edit doesn't read them again).
    static TRACES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
pub fn traces_read() -> usize { TRACES.with(|n| n.get()) }
thread_local! {
    /// How many times the whole history was walked for the agents' runs on this thread (`agent_edits_for`).
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
pub fn agent_runs_read() -> usize { READS.with(|n| n.get()) }

impl Traced {
    /// `what_is_left` against the project now.
    pub fn left(&self, doc: &LoroDoc) -> Vec<bool> { left_of(doc, &self.start, &self.did) }
    /// `params_left` against the project now.
    pub fn params_left(&self, doc: &LoroDoc) -> HashMap<(String, String), Option<f64>> { params_of(doc, &self.start, &self.did) }
}

type Starts = HashMap<(loro::ContainerID, String), Option<ValueOrContainer>>;
#[derive(Default)]
struct Did { sets: Vec<(loro::ContainerID, String, Option<ValueOrContainer>)>, made: Vec<loro::TreeID>, moved: Vec<(loro::TreeID, loro::TreeParentId)>, gone: Vec<loro::TreeID>, other: bool }

/// A set of `es` that still shows: the key holds what the run wrote and the ask didn't find it there.
fn still(doc: &LoroDoc, start: &Starts, cid: &loro::ContainerID, k: &str, v: &Option<ValueOrContainer>) -> bool {
    let Some(Container::Map(now)) = doc.get_container(cid.clone()) else { return false };
    if now.is_deleted() || !same(&now.get(k), v) { return false; }
    !start.get(&(cid.clone(), k.to_string())).is_some_and(|was| same(was, v))
}

/// The plug-in parameters `es` set that still hold, by (slot key, parameter id), with what the ask found there (None:
/// unset): the card's Claude mark and its "was" (Leo 2026-12-04, card system pick 5).
pub fn params_left(doc: &LoroDoc, es: &[AgentEdit]) -> HashMap<(String, String), Option<f64>> { traced(doc, es).params_left(doc) }

fn params_of(doc: &LoroDoc, start: &Starts, did: &[Did]) -> HashMap<(String, String), Option<f64>> {
    let mut out = HashMap::new();
    for (cid, k, v) in did.iter().flat_map(|d| d.sets.iter()) {
        let Some(param) = k.strip_prefix("p:") else { continue };
        if !still(doc, start, cid, k, v) { continue; }
        // The slot's map sits under "fx:<key>" in its track's map.
        let Some(path) = doc.get_path_to_container(cid) else { continue };
        let Some(slot) = path.last().and_then(|(_, i)| match i { loro::Index::Key(s) => s.strip_prefix("fx:").map(str::to_string), _ => None }) else { continue };
        let was = start.get(&(cid.clone(), k.clone())).and_then(|w| match w { Some(ValueOrContainer::Value(LoroValue::Double(f))) => Some(*f), Some(ValueOrContainer::Value(LoroValue::I64(i))) => Some(*i as f64), _ => None });
        out.insert((slot, param.to_string()), was);
    }
    out
}

fn trace(doc: &LoroDoc, es: &[AgentEdit]) -> (Starts, Vec<Did>) {
    // Every commit of every run in the order they were made (a run's commits can sit on both sides of another run's):
    // the first old value seen for a key is the ask's start.
    let mut pieces: Vec<(usize, &Piece)> = es.iter().enumerate().flat_map(|(i, e)| e.pieces.iter().map(move |p| (i, p))).collect();
    pieces.sort_by_key(|(_, p)| (p.lamport, p.peer, p.counter));
    let mut start: Starts = HashMap::new();
    let mut did: Vec<Did> = (0..es.len()).map(|_| Did::default()).collect();
    for (i, p) in pieces {
        {
            let to = Frontiers::from(ID::new(p.peer, p.counter + p.len - 1));
            let Ok(diff) = doc.diff(&p.deps, &to) else { did[i].other = true; continue };
            // The same diff backwards gives the values from just before the commit.
            let back = doc.diff(&to, &p.deps).ok();
            if let Some(back) = &back {
                for (cid, d) in back.iter() {
                    if let Diff::Map(m) = d { for (k, v) in m.updated.iter() { start.entry((cid.clone(), k.to_string())).or_insert_with(|| v.clone()); } }
                }
            }
            for (cid, d) in diff.iter() {
                match d {
                    Diff::Map(m) => for (k, v) in m.updated.iter() {
                        // A key the backwards diff didn't name was missing before (a new part's first values).
                        start.entry((cid.clone(), k.to_string())).or_insert(None);
                        did[i].sets.push((cid.clone(), k.to_string(), v.clone()));
                    },
                    Diff::Tree(t) => for it in t.diff.iter() {
                        match &it.action {
                            loro::TreeExternalDiff::Create { .. } => did[i].made.push(it.target),
                            loro::TreeExternalDiff::Move { parent, .. } => did[i].moved.push((it.target, *parent)),
                            loro::TreeExternalDiff::Delete { .. } => did[i].gone.push(it.target),
                        }
                    },
                    _ => did[i].other = true,
                }
            }
        }
    }
    (start, did)
}

fn left_of(doc: &LoroDoc, start: &Starts, did: &[Did]) -> Vec<bool> {
    use loro::ContainerID;
    let tree = doc.get_tree("structure");
    // A track is gone when its node is, or when it is marked deleted (`delete_track` keeps the node).
    let alive = |t: &loro::TreeID| tree.contains(*t) && !tree.is_node_deleted(t).unwrap_or(true)
        && tree.get_meta(*t).ok().is_none_or(|m| matches!(m.get("deleted"), None | Some(ValueOrContainer::Value(LoroValue::Null))));
    // What the ask wrote on a track it made and that is gone again doesn't show either.
    let made_gone: std::collections::HashSet<ContainerID> = did.iter().flat_map(|d| d.made.iter())
        .filter(|t| !alive(t)).filter_map(|t| tree.get_meta(*t).ok().map(|m| m.id())).collect();
    did.iter().map(|d| {
        d.other
            || d.made.iter().any(|t| alive(t))
            || d.moved.iter().any(|(t, p)| alive(t) && tree.parent(*t).as_ref() == Some(p))
            || d.gone.iter().any(|t| !alive(t))
            || d.sets.iter().filter(|(cid, _, _)| !made_gone.contains(cid)).any(|(cid, k, v)| still(doc, start, cid, k, v))
    }).collect()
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

/// Where an agent's edit changed the music: per track, bars (timeline ticks) from `edit_places`.
#[derive(Clone, Debug, PartialEq)]
pub struct EditPlace { pub track: String, pub s: f64, pub e: f64, pub whole: bool }

/// Where an edit changed the music (web agentEdits.ts `editPlaces`): per track, the whole bars of each clip it made,
/// moved or changed, joined where they touch. A track's own settings (fader, pan, mute, plug-ins) give all the bars its
/// clips play in, marked `whole` (Listen plays them, no pin goes there). `by_notes`: a MIDI clip's changed notes give
/// only their own bars (the CLI's tint and `taste learn`), else the whole clip counts (the app's pins).
/// The mix controls an edit set on tracks, returns or Main: (node id, "vol" | "pan") (motion rec 25: the box washes).
pub fn edit_settings(doc: &LoroDoc, e: &AgentEdit) -> Vec<(String, &'static str)> {
    use loro::{Index, LoroValue, ValueOrContainer};
    let tree = doc.get_tree("structure");
    let mut out: Vec<(String, &'static str)> = vec![];
    for p in &e.pieces {
        let to = Frontiers::from(ID::new(p.peer, p.counter + p.len - 1));
        let Ok(diff) = doc.diff(&p.deps, &to) else { continue };
        // A track the edit made sets its volume and pan as it's made: that's no change of a box.
        let made: Vec<_> = diff.iter().filter_map(|(_, d)| if let Diff::Tree(t) = d { Some(t) } else { None })
            .flat_map(|t| t.diff.iter().filter(|it| matches!(it.action, loro::TreeExternalDiff::Create { .. })).map(|it| it.target)).collect();
        for (cid, d) in diff.iter() {
            let Diff::Map(m) = d else { continue };
            let Some(path) = doc.get_path_to_container(cid) else { continue };
            let (Some((_, Index::Key(root))), Some((_, Index::Node(node)))) = (path.first(), path.get(1)) else { continue };
            if root.as_ref() != "structure" || path.len() != 2 || made.contains(node) { continue; }
            let t = match tree.get_meta(*node).ok().and_then(|m| m.get("id")) { Some(ValueOrContainer::Value(LoroValue::String(s))) => s.to_string(), _ => node.to_string() };
            for (key, word) in [("volumeDb", "vol"), ("pan", "pan")] {
                if m.updated.contains_key(key) && !out.iter().any(|(x, w)| x == &t && *w == word) { out.push((t.clone(), word)); }
            }
        }
    }
    out
}

/// Keys whose change makes no sound: names, colors, notes about a clip, what's folded, locked or shown about it.
const SILENT_KEYS: [&str; 10] = ["name", "color", "folded", "about", "lock", "info", "progress", "editedAt", "alias", "id"];
/// Parts of the project that make no sound when they change: comments, markers, notes, files, the picture, scene
/// names and their order (Session clips are in `clips`).
const SILENT_ROOTS: [&str; 9] = ["comments", "markers", "notes", "files", "agentDecisions", "pictureCode", "sigs", "sceneData", "scenes"];

/// What of an edit can be heard, read from its commits once (it never changes): `always` for notes, clips, tempo,
/// Main or a return; `tracks` for a track's own settings, heard while that track plays something (`playing_tracks`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sounds { pub always: bool, pub tracks: Vec<String> }

impl Sounds {
    pub fn heard(&self, playing: &std::collections::HashSet<String>) -> bool { self.always || self.tracks.iter().any(|t| playing.contains(t)) }
}

/// Tracks that play something now: those with clips (Session View's too), the groups they sit in, and the VCAs that
/// move them.
pub fn playing_tracks(song: &Song) -> std::collections::HashSet<String> {
    let mut playing: std::collections::HashSet<String> = song.clips.iter().map(|c| c.span.t.clone()).chain(song.session.clips.iter().map(|c| c.track.clone())).collect();
    let by_id: HashMap<&str, &Track> = song.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    // Up through the groups they sit in and the tracks their Output goes to.
    let mut todo: Vec<String> = playing.iter().cloned().collect();
    while let Some(t) = todo.pop() {
        let Some(x) = by_id.get(t.as_str()) else { continue };
        for next in [x.parent.clone(), x.out.clone()].into_iter().flatten() { if playing.insert(next.clone()) { todo.push(next); } }
    }
    let vcas: Vec<String> = song.tracks.iter().filter(|t| playing.contains(&t.id)).filter_map(|t| t.vca_of.clone()).collect();
    playing.extend(vcas);
    playing
}

/// Whether an edit changed something you can hear (Leo 2026-12-10, "make sure its on messages that actually can be
/// listened", "if its names or so just keep revert"): notes, clips, a playing track's sound or mix, tempo. Renames,
/// colors, a track added with nothing on it yet, tracks put in another order, markers, scenes' names and comments are
/// not: the Chat shows only Revert for those, no Listen or Before / After.
pub fn edit_heard(doc: &LoroDoc, song: &Song, e: &AgentEdit) -> bool { edit_sounds(doc, song, e).heard(&playing_tracks(song)) }

/// `edit_heard`'s part that never changes (`song` only tells tracks from Main and returns).
pub fn edit_sounds(doc: &LoroDoc, song: &Song, e: &AgentEdit) -> Sounds {
    use loro::{Index, LoroValue, ValueOrContainer};
    let tree = doc.get_tree("structure");
    let node_id = |n: &loro::TreeID| match tree.get_meta(*n).ok().and_then(|m| m.get("id")) { Some(ValueOrContainer::Value(LoroValue::String(s))) => s.to_string(), _ => n.to_string() };
    let always = Sounds { always: true, tracks: vec![] };
    let mut out = Sounds::default();
    // A track's own change: heard while it plays; Main and returns play everything.
    let mut on = |t: String, out: &mut Sounds| {
        let bus = song.main.as_ref().is_some_and(|m| m.id == t) || song.returns.iter().any(|r| r.id == t);
        if bus { out.always = true; } else if !out.tracks.contains(&t) { out.tracks.push(t); }
    };
    let mut diffs = vec![];
    for p in &e.pieces {
        let to = Frontiers::from(ID::new(p.peer, p.counter + p.len - 1));
        let Ok(diff) = doc.diff(&p.deps, &to) else { return always };
        diffs.push(diff);
    }
    // A track the edit made sets its fader and pan as it's made: only what goes on it is heard.
    let made: std::collections::HashSet<loro::TreeID> = diffs.iter().flat_map(|d| d.iter()).filter_map(|(_, d)| if let Diff::Tree(t) = d { Some(t) } else { None })
        .flat_map(|t| t.diff.iter().filter(|it| matches!(it.action, loro::TreeExternalDiff::Create { .. })).map(|it| it.target)).collect();
    for diff in &diffs {
        for (cid, d) in diff.iter() {
            let path = doc.get_path_to_container(cid).unwrap_or_default();
            let root = match path.first() { Some((_, Index::Key(r))) => r.to_string(), _ => String::new() };
            if SILENT_ROOTS.contains(&root.as_str()) { continue; }
            match d {
                Diff::Tree(t) => for it in t.diff.iter() {
                    match &it.action {
                        // A new track makes no sound until something is on it (its clips are their own change).
                        loro::TreeExternalDiff::Create { .. } => {}
                        // Into or out of a group changes where it plays; a new place in the list doesn't.
                        loro::TreeExternalDiff::Move { parent, old_parent, .. } => if parent != old_parent { on(node_id(&it.target), &mut out) },
                        loro::TreeExternalDiff::Delete { .. } => return always,
                    }
                },
                Diff::Map(m) => {
                    let loud = m.updated.keys().any(|k| !SILENT_KEYS.contains(&k.as_ref()));
                    match root.as_str() {
                        "meta" => if m.updated.contains_key("bpm") { return always },
                        "structure" => match path.get(1) {
                            Some((_, Index::Node(n))) => if loud && !made.contains(n) { on(node_id(n), &mut out) },
                            _ => if loud { return always },
                        },
                        _ => if loud { return always },
                    }
                }
                // Lists and text in a part that sounds (a clip's own lists): count them.
                _ => return always,
            }
        }
    }
    out
}

pub fn edit_places(doc: &LoroDoc, song: &Song, e: &AgentEdit, by_notes: bool) -> Vec<EditPlace> {
    use loro::{ContainerID, Index, LoroValue, ValueOrContainer};
    let number = |v: &LoroValue| match v { LoroValue::I64(x) => Some(*x as f64), LoroValue::Double(x) => Some(*x), _ => None };
    let clips = doc.get_map("clips");
    let clips_id = clips.id();
    // Each clip's container, by its id.
    let mut by_cid: HashMap<ContainerID, String> = HashMap::new();
    for k in clips.keys() {
        if let Some(ValueOrContainer::Container(c)) = clips.get(&k) { by_cid.insert(c.id(), k.to_string()); }
    }
    let clip_of = |id: &str| song.clips.iter().find(|c| c.id == id).cloned();
    let mut out: Vec<EditPlace> = vec![];
    let whole = |out: &mut Vec<EditPlace>, id: &str| { if let Some(c) = clip_of(id) { out.push(EditPlace { track: c.span.t.clone(), s: c.span.s, e: c.end_tick, whole: false }); } };
    let mut done: std::collections::HashSet<String> = std::collections::HashSet::new();
    let tree = doc.get_tree("structure");
    for p in &e.pieces {
        let to = Frontiers::from(ID::new(p.peer, p.counter + p.len - 1));
        let Ok(diff) = doc.diff(&p.deps, &to) else { continue };
        for (cid, d) in diff.iter() {
            let Diff::Map(m) = d else { continue };
            if *cid == clips_id { for k in m.updated.keys() { whole(&mut out, k); } continue; }
            let Some(c) = by_cid.get(cid).and_then(|id| clip_of(id)) else {
                // A track's own settings: the bars its clips play in, so Listen and the card's place have something.
                let Some(path) = doc.get_path_to_container(cid) else { continue };
                let (Some((_, Index::Key(root))), Some((_, Index::Node(node)))) = (path.first(), path.get(1)) else { continue };
                if root.as_ref() != "structure" { continue; }
                let t = match tree.get_meta(*node).ok().and_then(|m| m.get("id")) { Some(ValueOrContainer::Value(LoroValue::String(s))) => s.to_string(), _ => node.to_string() };
                // Main and returns play everything: no bars of their own
                if done.contains(&t) || !song.tracks.iter().any(|x| x.id == t) { continue; }
                done.insert(t.clone());
                let cs: Vec<_> = song.clips.iter().filter(|c| c.span.t == t && c.lane.is_none()).collect();
                if !cs.is_empty() {
                    out.push(EditPlace { track: t, s: cs.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min), e: cs.iter().map(|c| c.end_tick).fold(f64::NEG_INFINITY, f64::max), whole: true });
                }
                continue;
            };
            for (k, v) in m.updated.iter() {
                let list = match v { Some(ValueOrContainer::Value(LoroValue::List(l))) => Some(l), _ => None };
                if let (true, true, Some(l), true) = (by_notes, k.starts_with("n:"), list, c.notes.is_some()) {
                    let fpt = 60.0 / 120.0 / crate::tempo::PPQ * song.rate; // a MIDI clip's source is a steady 120 BPM
                    let on_timeline = |t: f64| c.span.s + t - c.span.o / fpt;
                    let (t, len) = (l.get(1).and_then(number).unwrap_or(0.0), l.get(2).and_then(number).unwrap_or(0.0));
                    out.push(EditPlace { track: c.span.t.clone(), s: on_timeline(t), e: on_timeline(t + len), whole: false });
                } else { whole(&mut out, &c.id); }
            }
        }
    }
    // Whole bars, joined where they touch on a track.
    let fallback;
    let map = match &song.tempo { Some(m) => m, None => { fallback = crate::tempo::TempoMap::new(song.bpm, &[], song.rate, (4, 4), &[]); &fallback } };
    let mut bars: Vec<EditPlace> = out.into_iter().map(|x| EditPlace { track: x.track, s: map.tick_of_bar((map.bar_at(x.s) + 1e-9).floor()), e: map.tick_of_bar((map.bar_at(x.e) - 1e-9).ceil()), whole: x.whole })
        .filter(|x| x.e > x.s).collect();
    bars.sort_by(|a, b| a.track.encode_utf16().cmp(b.track.encode_utf16()).then(a.s.partial_cmp(&b.s).unwrap_or(std::cmp::Ordering::Equal)));
    let mut joined: Vec<EditPlace> = vec![];
    for x in bars {
        match joined.last_mut() {
            Some(l) if l.track == x.track && x.s <= l.e => { l.e = l.e.max(x.e); if !x.whole { l.whole = false; } }
            _ => joined.push(x),
        }
    }
    joined
}

#[cfg(test)]
mod place_tests {

    #[test]
    fn a_whole_bar_is_what_a_place_rounds_to() {
        let m = crate::tempo::TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]);
        let bar = m.tick_of_bar(1.0);
        let round = |s: f64, e: f64| (m.tick_of_bar((m.bar_at(s) + 1e-9).floor()), m.tick_of_bar((m.bar_at(e) - 1e-9).ceil()));
        assert_eq!(round(bar * 0.5 + 10.0, bar + 5.0), (0.0, bar * 2.0));
        assert_eq!(round(bar, bar * 2.0), (bar, bar * 2.0));
    }
}
