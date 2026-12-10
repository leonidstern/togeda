//! Undo and Redo, a port of web/src/arrange/undo.ts onto loro's `UndoManager`.
//!
//! Loro undoes only this peer's ops, but a step's inverse writes the old value over a collaborator's
//! newer one; `spare` writes those values back (out of the history), as the page does (CD-40: you only
//! ever undo your own change). Steps have names ("Split"), nest (the outermost names it), and the lists
//! (`steps`) are kept for an Undo History. The stacks hold at most `MAX_STEPS`.
use loro::{
    ContainerTrait, Container, ContainerID, CommitOptions, EventTriggerKind, LoroDoc, LoroMap, LoroValue, Subscription, UndoItemMeta, UndoManager, UndoOrRedo,
    ValueOrContainer,
};
use loro::event::Diff;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Commit origins Undo skips (prefixes).
pub mod quiet {
    pub const MIDI_MAP: &str = "midi-map";
    pub const FOUND: &str = "found";
    pub const NOTES: &str = "notes";
}
pub const MAX_STEPS: usize = 200;

/// What one step changed, so Undo can name it and spare collaborators' newer values.
#[derive(Default)]
struct Meta {
    name: Option<String>,
    at: f64,
    roots: Vec<String>,
    /// Container → key → the value this step (or its last undo or redo) left there, canonical JSON ("" when removed).
    wrote: HashMap<ContainerID, HashMap<String, String>>,
    /// Keys a collaborator changed since (`container\nkey`): Undo and Redo leave them as they are.
    kept: HashSet<String>,
    seen: u64,
    sel_before: Value,
    sel_after: Value,
}

/// What an undo or a redo did.
#[derive(Debug, Clone, Default)]
pub struct Done {
    pub name: Option<String>,
    pub roots: Vec<String>,
    /// Values another peer (an agent's run, another session) changed since that were left as they are.
    pub kept: usize,
    pub sel: Value,
}

/// One row of the Undo History list.
#[derive(Debug, Clone, PartialEq)]
pub struct Step { pub id: i64, pub name: String, pub at: f64 }

#[derive(Default)]
struct State {
    depth: usize,
    /// A held key's step is open (`hold`): each write in it is committed at once, all one Undo step.
    held: bool,
    name: Option<String>,
    open_id: Option<i64>,
    replay: Option<i64>,
    seq: i64,
    metas: HashMap<i64, Meta>,
    undos: Vec<i64>,
    redos: Vec<i64>,
    imports: u64,
    touched: HashMap<ContainerID, u64>,
    tracking: Option<i64>,
    selection: Value,
    sel_open: Value,
    now: f64,
    /// The step Undo would take back when the held step opened (`release_dropped` sees whether it wrote anything).
    held_top: Option<i64>,
    /// Steps taken back as a cancel (Esc mid-drag): Redo never puts them back.
    dropped: HashSet<i64>,
}

impl State {
    fn put(&mut self, is_undo: bool, id: i64) {
        let list = if is_undo { &mut self.undos } else { &mut self.redos };
        if list.last() != Some(&id) { list.push(id); }
        if list.len() > MAX_STEPS { list.remove(0); }
    }
}

/// A JSON text for any value with keys in order, numbers as the page prints them.
pub fn canon(v: &LoroValue) -> String {
    fn go(v: &Value, out: &mut String) {
        match v {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => { let f = n.as_f64().unwrap_or(0.0); if f.fract() == 0.0 && f.abs() < 1e15 { out.push_str(&format!("{}", f as i64)); } else { out.push_str(&format!("{f}")); } }
            Value::String(s) => out.push_str(&serde_json::to_string(s).unwrap()),
            Value::Array(a) => { out.push('['); for (i, x) in a.iter().enumerate() { if i > 0 { out.push(','); } go(x, out); } out.push(']'); }
            Value::Object(o) => {
                let mut ks: Vec<&String> = o.keys().collect();
                ks.sort();
                out.push('{');
                for (i, k) in ks.iter().enumerate() { if i > 0 { out.push(','); } out.push_str(&serde_json::to_string(k).unwrap()); out.push(':'); go(&o[*k], out); }
                out.push('}');
            }
        }
    }
    let j = serde_json::to_value(v).unwrap_or(Value::Null);
    let mut s = String::new();
    go(&j, &mut s);
    s
}

pub struct Undo {
    um: UndoManager,
    st: Arc<Mutex<State>>,
    _sub: Subscription,
}

impl Undo {
    pub fn new(doc: &LoroDoc) -> Undo {
        let mut um = UndoManager::new(doc);
        um.set_max_undo_steps(MAX_STEPS);
        um.set_merge_interval(0); // a step is a commit or a group, never "edits close in time"
        for p in [quiet::MIDI_MAP, quiet::FOUND, quiet::NOTES] { um.add_exclude_origin_prefix(p); }
        let st = Arc::new(Mutex::new(State { selection: Value::Null, sel_open: Value::Null, ..Default::default() }));
        let s1 = st.clone();
        um.set_on_push(Some(Box::new(move |kind, _span, ev| {
            let is_undo = kind == UndoOrRedo::Undo;
            let mut s = s1.lock().unwrap();
            if let Some(r) = s.replay {
                s.put(is_undo, r);
                return UndoItemMeta { value: LoroValue::I64(r), cursors: vec![] };
            }
            if is_undo { s.redos.clear(); } // a new edit drops what Redo had
            let id = match s.open_id {
                Some(id) => id,
                None => {
                    s.seq += 1;
                    let id = s.seq;
                    let sel = if s.depth > 0 { s.sel_open.clone() } else { s.selection.clone() };
                    let m = Meta { name: s.name.clone(), at: s.now, seen: s.imports, sel_before: sel, sel_after: Value::Null, ..Default::default() };
                    s.metas.insert(id, m);
                    if s.depth > 0 { s.open_id = Some(id); }
                    s.prune();
                    id
                }
            };
            let name = s.name.clone();
            let meta = s.metas.get_mut(&id).unwrap();
            if meta.name.is_none() { meta.name = name; }
            if let Some(ev) = ev { record(meta, &ev); }
            s.put(true, id);
            UndoItemMeta { value: LoroValue::I64(id), cursors: vec![] }
        })));
        let s2 = st.clone();
        um.set_on_pop(Some(Box::new(move |kind, _span, meta| {
            let mut s = s2.lock().unwrap();
            let LoroValue::I64(v) = meta.value else { return };
            let list = if kind == UndoOrRedo::Undo { &mut s.undos } else { &mut s.redos };
            if list.last() == Some(&v) { list.pop(); }
        })));
        let s3 = st.clone();
        let sub = doc.subscribe_root(Arc::new(move |ev| {
            let mut s = s3.lock().unwrap();
            if ev.triggered_by == EventTriggerKind::Local {
                if let Some(id) = s.tracking {
                    if let Some(meta) = s.metas.get_mut(&id) { track(meta, &ev); }
                }
                return;
            }
            s.imports += 1; // an import or a checkout: someone else's values
            let n = s.imports;
            for e in &ev.events { s.touched.insert(e.target.clone(), n); }
        }));
        Undo { um, st, _sub: sub }
    }

    /// The clock for steps' times (the editor sets it before each step opens).
    pub fn set_now(&self, now: f64) { self.st.lock().unwrap().now = now; }
    /// The selection to hand back with each step (any JSON the caller wants returned).
    pub fn set_selection(&self, sel: Value) { self.st.lock().unwrap().selection = sel; }

    // ---------- Making steps ----------

    /// Opens a step (nest as you like; the outermost names it). Pair with `close`.
    pub fn open(&mut self, doc: &LoroDoc, name: Option<&str>) {
        let mut s = self.st.lock().unwrap();
        s.depth += 1;
        if s.depth > 1 { if s.name.is_none() { s.name = name.map(str::to_string); } return; }
        // Writes left pending join the step.
        s.name = name.map(str::to_string);
        s.open_id = None;
        s.sel_open = s.selection.clone();
        drop(s);
        let _ = doc;
        let _ = self.um.group_start();
    }
    pub fn close(&mut self, doc: &LoroDoc) {
        let mut s = self.st.lock().unwrap();
        if s.depth == 0 { return; }
        s.depth -= 1;
        // Inside a held step each write is seen at once (the song reads committed changes), still in the one step.
        if s.depth == 1 && s.held { drop(s); doc.commit(); return; }
        if s.depth > 0 { return; }
        drop(s);
        doc.commit();
        self.um.group_end();
        let mut s = self.st.lock().unwrap();
        // A step with no commit of its own can still be named by one made in it.
        if let Some(id) = s.open_id { let n = s.name.clone(); if let Some(m) = s.metas.get_mut(&id) { if m.name.is_none() { m.name = n; } } }
        s.name = None;
        s.open_id = None;
    }

    /// A held key (an arrow on a knob or fader): every step until `release` is one Undo step, named by the first
    /// (UI SDK's slider commits once, on key release). Opening one that is open does nothing.
    pub fn hold(&mut self, doc: &LoroDoc) {
        if self.st.lock().unwrap().held { return; }
        let top = self.top(false);
        self.st.lock().unwrap().held_top = top;
        self.open(doc, None);
        self.st.lock().unwrap().held = true;
    }
    /// The key is up: the held step closes.
    pub fn release(&mut self, doc: &LoroDoc) {
        if !std::mem::take(&mut self.st.lock().unwrap().held) { return; }
        self.close(doc);
    }
    pub fn holding(&self) -> bool { self.st.lock().unwrap().held }
    /// A held step canceled (Esc mid-drag, the window let go of): it closes and, if it wrote anything, is taken back
    /// at once, and Redo never offers it. The exact inverse of whatever the drag wrote (several clips' own gains, a
    /// tempo ramp's end), where writing the old value back would not be.
    pub fn release_dropped(&mut self, doc: &LoroDoc) -> Option<Done> {
        if !self.holding() { return None; }
        let before = self.st.lock().unwrap().held_top;
        self.release(doc);
        let now = self.top(false)?;
        if Some(now) == before { return None; }
        let d = self.run(doc, false);
        self.st.lock().unwrap().dropped.insert(now);
        self.sync();
        d
    }
    fn top(&self, redo: bool) -> Option<i64> {
        match if redo { self.um.top_redo_value() } else { self.um.top_undo_value() } { Some(LoroValue::I64(i)) => Some(i), _ => None }
    }
    /// Redo's next step is a canceled one (it stays on loro's stack, out of reach).
    fn redo_dropped(&self) -> bool { self.top(true).is_some_and(|i| self.st.lock().unwrap().dropped.contains(&i)) }

    /// Writes Undo skips: pending writes are saved first, so they stay undoable.
    pub fn quiet<R>(&mut self, doc: &LoroDoc, origin: &str, f: impl FnOnce() -> R) -> R {
        doc.commit();
        let r = f();
        doc.commit_with(CommitOptions::new().origin(origin));
        r
    }

    // ---------- Undo and Redo ----------

    pub fn can_undo(&self) -> bool { self.um.can_undo() }
    pub fn can_redo(&self) -> bool { self.um.can_redo() && !self.redo_dropped() }
    /// The name of the step Undo (or Redo) would run next, if it has one.
    pub fn next(&self, redo: bool) -> Option<String> {
        if redo && self.redo_dropped() { return None; }
        let v = if redo { self.um.top_redo_value() } else { self.um.top_undo_value() };
        let LoroValue::I64(id) = v? else { return None };
        self.st.lock().unwrap().metas.get(&id)?.name.clone()
    }
    /// "Undo Split" / "Redo Split" (or just "Undo").
    pub fn label(&self, redo: bool) -> String {
        let w = if redo { "Redo" } else { "Undo" };
        match self.next(redo) { Some(n) => format!("{w} {n}"), None => w.to_string() }
    }

    pub fn undo(&mut self, doc: &LoroDoc) -> Option<Done> { self.run(doc, false) }
    pub fn redo(&mut self, doc: &LoroDoc) -> Option<Done> { self.run(doc, true) }

    fn run(&mut self, doc: &LoroDoc, redo: bool) -> Option<Done> {
        if self.st.lock().unwrap().depth > 0 { return None; } // never in the middle of a step
        if !(if redo { self.can_redo() } else { self.um.can_undo() }) { return None; }
        // Pending writes would otherwise become the step this undoes; they stay, out of the history.
        doc.commit_with(CommitOptions::new().origin(&format!("{}:pending", quiet::FOUND)));
        let top = if redo { self.um.top_redo_value() } else { self.um.top_undo_value() };
        let id = match top { Some(LoroValue::I64(i)) => Some(i), _ => None };
        let (quick, before) = {
            let mut s = self.st.lock().unwrap();
            let sel = s.selection.clone();
            let mut quick = false;
            if let Some(id) = id {
                let touched = s.touched.clone();
                if let Some(meta) = s.metas.get_mut(&id) {
                    if !redo { meta.sel_after = sel; }
                    quick = meta.kept.is_empty() && !meta.wrote.keys().any(|c| touched.get(c).copied().unwrap_or(0) > meta.seen);
                }
            }
            let has_meta = id.is_some_and(|i| s.metas.contains_key(&i));
            let before = if has_meta && !quick { Some(read(doc, &s.metas[&id.unwrap()])) } else { None };
            s.replay = Some(id.unwrap_or(-1)); // -1: a step from before this Undo
            if quick && has_meta { s.tracking = id; }
            (quick, before)
        };
        let _ = quick;
        if redo { let _ = self.um.redo(); } else { let _ = self.um.undo(); }
        doc.commit();
        let mut kept = 0;
        {
            let mut s = self.st.lock().unwrap();
            s.replay = None;
            s.tracking = None;
        }
        if let (Some(id), Some(before)) = (id, before) {
            let mut meta = self.st.lock().unwrap().metas.remove(&id).unwrap();
            kept = spare(doc, &mut meta, &before);
            // What this run left is what the next one checks against.
            let after = read(doc, &meta);
            for (cid, keys) in after { for (k, v) in keys { if let Some(w) = meta.wrote.get_mut(&cid) { w.insert(k, v.text); } } }
            self.st.lock().unwrap().metas.insert(id, meta);
        }
        let mut s = self.st.lock().unwrap();
        let imports = s.imports;
        let mut out = Done { kept, ..Default::default() };
        if let Some(meta) = id.and_then(|i| s.metas.get_mut(&i)) {
            meta.seen = imports;
            out.name = meta.name.clone();
            out.roots = meta.roots.clone();
            out.sel = if redo { meta.sel_after.clone() } else { meta.sel_before.clone() };
        }
        drop(s);
        self.sync();
        Some(out)
    }

    /// Lines the lists up with Loro after an undo or a redo.
    fn sync(&mut self) {
        let mut s = self.st.lock().unwrap();
        for redo in [false, true] {
            let (can, top) = if redo { (self.um.can_redo(), self.um.top_redo_value()) } else { (self.um.can_undo(), self.um.top_undo_value()) };
            let list = if redo { &mut s.redos } else { &mut s.undos };
            if !can { list.clear(); continue; }
            let Some(LoroValue::I64(top)) = top else { continue };
            if list.last() == Some(&top) { continue; }
            if let Some(i) = list.iter().rposition(|x| *x == top) { list.truncate(i + 1); } else { list.push(top); }
        }
    }

    // ---------- The Undo History list ----------

    /// Steps Undo can take back (oldest first) and steps Redo can put back (next first).
    pub fn steps(&self) -> (Vec<Step>, Vec<Step>) {
        let s = self.st.lock().unwrap();
        let row = |id: i64| {
            let m = s.metas.get(&id);
            let parts = m.map(|m| parts_of(&m.roots)).unwrap_or_default();
            let name = m.and_then(|m| m.name.clone()).unwrap_or_else(|| match parts.first() {
                Some(p) => { let mut c = p.chars(); let first: String = c.next().map(|x| x.to_uppercase().collect()).unwrap_or_default(); format!("Change {first}{}", c.as_str()) }
                None => "Edit".to_string(),
            });
            Step { id, name, at: m.map_or(0.0, |m| m.at) }
        };
        (s.undos.iter().map(|i| row(*i)).collect(), s.redos.iter().rev().filter(|i| !s.dropped.contains(i)).map(|i| row(*i)).collect())
    }
}

impl State {
    /// Steps that fell off the history or were dropped by a new edit after undos.
    fn prune(&mut self) {
        if self.metas.len() <= 2 * MAX_STEPS + 50 { return; }
        let mut ids: Vec<i64> = self.metas.keys().copied().collect();
        ids.sort();
        let mut live: HashSet<i64> = ids.iter().rev().take(2 * MAX_STEPS + 10).copied().collect();
        live.extend(self.undos.iter().chain(self.redos.iter()).copied());
        self.metas.retain(|k, _| live.contains(k));
    }
}

/// Words for the parts of the song a step wrote, by root container.
pub fn parts_of(roots: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for r in roots {
        let w = if r.starts_with("dt:") { "time" } else {
            match r.as_str() {
                "autoPts" | "autoWr" => "automation", "scenes" | "sceneData" => "Session View", "meta" => "project settings", "structure" => "tracks",
                "clips" => "clips", "markers" => "sections", "tempo" => "tempo", "sigs" => "time signatures", "files" | "folders" => "Project Audio",
                "mixGroups" => "mix groups", _ => "",
            }
        };
        if !w.is_empty() && !out.iter().any(|x| x == w) { out.push(w.to_string()); }
    }
    out
}

fn root_of(path: &[(ContainerID, loro::Index)], target: &ContainerID) -> Option<String> {
    let first = path.first().map(|p| &p.0).unwrap_or(target);
    match first { ContainerID::Root { name, .. } => Some(name.to_string()), _ => None }
}

fn record(meta: &mut Meta, ev: &loro::event::DiffEvent) {
    for e in &ev.events {
        if let Some(root) = root_of(e.path, e.target) { if !meta.roots.contains(&root) { meta.roots.push(root); } }
        let Diff::Map(m) = &e.diff else { continue };
        let keys = meta.wrote.entry(e.target.clone()).or_default();
        for (k, v) in m.updated.iter() {
            match v {
                Some(ValueOrContainer::Container(_)) => continue, // a whole new map or list: Undo removes it, no older value to spare
                Some(ValueOrContainer::Value(x)) => { keys.insert(k.to_string(), canon(x)); }
                None => { keys.insert(k.to_string(), String::new()); }
            }
        }
    }
}

/// A quick run's own writes: what it left in the keys the step wrote.
fn track(meta: &mut Meta, ev: &loro::event::DiffEvent) {
    for e in &ev.events {
        let Diff::Map(m) = &e.diff else { continue };
        let Some(keys) = meta.wrote.get_mut(e.target) else { continue };
        for (k, v) in m.updated.iter() {
            if !keys.contains_key(k.as_ref()) { continue; }
            match v {
                Some(ValueOrContainer::Container(_)) => {}
                Some(ValueOrContainer::Value(x)) => { keys.insert(k.to_string(), canon(x)); }
                None => { keys.insert(k.to_string(), String::new()); }
            }
        }
    }
}

struct Was { text: String, v: Option<LoroValue> }

fn map_of(doc: &LoroDoc, cid: &ContainerID) -> Option<LoroMap> {
    match doc.get_container(cid.clone())? {
        Container::Map(m) if !m.is_deleted() => Some(m),
        _ => None,
    }
}

fn value_of(m: &LoroMap, k: &str) -> Option<Option<LoroValue>> {
    // None: a container (skip); Some(None): no value.
    match m.get(k) {
        None => Some(None),
        Some(ValueOrContainer::Value(v)) => Some(Some(v)),
        Some(ValueOrContainer::Container(_)) => None,
    }
}

fn read(doc: &LoroDoc, meta: &Meta) -> HashMap<ContainerID, HashMap<String, Was>> {
    let mut out = HashMap::new();
    for (cid, keys) in &meta.wrote {
        let Some(m) = map_of(doc, cid) else { continue };
        let mut got = HashMap::new();
        for k in keys.keys() {
            let Some(v) = value_of(&m, k) else { continue };
            let text = v.as_ref().map(canon).unwrap_or_default();
            got.insert(k.clone(), Was { text, v });
        }
        out.insert(cid.clone(), got);
    }
    out
}

/// Writes back each value another peer (an agent's run) changed after this step (or after its last undo or redo), out
/// of the history.
fn spare(doc: &LoroDoc, meta: &mut Meta, before: &HashMap<ContainerID, HashMap<String, Was>>) -> usize {
    let mut n = 0;
    for (cid, keys) in before {
        let Some(m) = map_of(doc, cid) else { continue };
        for (k, b) in keys {
            let id = format!("{cid:?}\n{k}");
            let wrote = meta.wrote.get(cid).and_then(|w| w.get(k));
            if !meta.kept.contains(&id) && Some(&b.text) == wrote { continue; }
            meta.kept.insert(id);
            let now = value_of(&m, k).and_then(|v| v).map(|v| canon(&v)).unwrap_or_default();
            if now == b.text { continue; }
            let ok = match &b.v { None => m.delete(k).is_ok(), Some(v) => m.insert(k, v.clone()).is_ok() };
            if !ok { continue; } // a container undo removed: nothing to keep it in
            n += 1;
        }
    }
    if n > 0 { doc.commit_with(CommitOptions::new().origin(&format!("{}:kept", quiet::FOUND))); }
    n
}
