//! Agents in the window (web agentAsk.ts, agentEdits.ts, agentHold.ts, collab.ts chatAnswering): Ask Agent runs, their
//! sessions and failures, the open edits' places and what they added (cached per edit: a diff is fixed), what plays
//! held back while an agent works, and the grouped Listen / Revert All / Keep All of an ask's edits. The logic is in
//! editor_core (agent_ask, agent_say, agent_places, agent_hold); this is the part that owns state and the process.
use super::state::{Doc, DocEvent};
use editor_core::agent_ask::{self, Ask, Done, Sessions};
use editor_core::agent_hold::{self, Busy, Cand, Held};
use editor_core::agent_places::{edit_adds, edit_places, EditPlace};
use gpui::Context;
use project::edit::agent_edits::{agent_edits, AgentEdit};
use project::Song;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

#[derive(Default)]
pub struct AgentState {
    /// Threads an agent works on now, with the flag that stops the run.
    pub working: BTreeMap<String, Arc<AtomicBool>>,
    /// A thread's last run that failed: why.
    pub failed: BTreeMap<String, String>,
    sessions: Option<Sessions>,
    busy: Busy,
    /// Edits already seen (a new one means an agent's run came in).
    seen: BTreeSet<String>,
    places: BTreeMap<String, Vec<EditPlace>>,
    adds: BTreeMap<String, (Vec<String>, Vec<String>)>,
    /// Plays muted or bypassed for this person while an agent builds it.
    pub held: Held,
    /// Cards whose command lines are open (Show Steps).
    pub steps_open: BTreeSet<String>,
    /// The edits already there when the project opened were read.
    primed: bool,
    /// Where an agent's newest run changed things (its cursor): who, the tick, the track, when it came in (ms).
    cursor: Option<(String, f64, String, f64)>,
}

pub fn now_ms() -> f64 { super::now_ms() }

impl Doc {
    /// The Chat's Ask Agent: whether this window can run one (a project folder, no version being previewed).
    pub fn can_ask_agent(&self) -> bool { self.preview.is_none() && !self.folder().as_os_str().is_empty() }
    pub fn agent_working(&self, thread: &str) -> bool { self.agent.working.contains_key(thread) }
    /// The thread the Chat's box answers (the agent's answer is the newest message, under 20 minutes old).
    pub fn answering(&self) -> Option<String> {
        agent_ask::answering(&self.edit.ed.threads(), now_ms()).map(|t| t.id.clone())
    }
    fn sessions(&mut self) -> &mut Sessions {
        let folder = self.folder();
        self.agent.sessions.get_or_insert_with(|| Sessions::load(&folder))
    }
    /// Sends the comment (already posted in `thread`) to the person's Claude Code: headless, sealed, one run per ask;
    /// the thread's next ask goes on in the same session.
    pub fn ask_agent(&mut self, thread: &str, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if !agent_ask::thread_ok(thread) { return Err("No comment to ask about.".into()); }
        if self.agent_working(thread) { return Err("The agent is still working on this comment.".into()); }
        if !self.can_ask_agent() { return Err("The project has no folder here yet.".into()); }
        // The agent reads the file: write what's here first.
        let _ = self.edit.save();
        let resume = self.sessions().get(thread).map(str::to_string);
        let runs = runs_dir();
        let _ = std::fs::create_dir_all(&runs);
        let ask = Ask { dir: self.folder(), thread: thread.to_string(), text: text.to_string(), resume, runs };
        let cancel = Arc::new(AtomicBool::new(false));
        self.agent.working.insert(thread.to_string(), cancel.clone());
        self.agent.failed.remove(thread);
        editor_core::trace::log("agent", format!("ask {thread}"));
        let th = thread.to_string();
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move { crate::agents::run_ask(&ask, &cancel) }).await;
            let _ = this.update(cx, |d, cx| d.agent_done(&th, done, cx));
        })
        .detach();
        self.held_refresh(cx);
        cx.notify();
        Ok(())
    }
    pub fn stop_agent(&mut self, thread: &str) {
        if let Some(c) = self.agent.working.get(thread) { c.store(true, Ordering::SeqCst); }
    }
    fn agent_done(&mut self, thread: &str, done: Done, cx: &mut Context<Self>) {
        self.agent.working.remove(thread);
        if let Some(s) = &done.session { let folder = self.folder(); self.sessions().keep(&folder, thread, s); }
        if done.ok { self.agent.failed.remove(thread); } else {
            let why = done.message.unwrap_or_else(|| "The agent stopped.".into());
            self.last_step = Some(format!("Agent: {why}"));
            self.agent.failed.insert(thread.to_string(), why);
        }
        let _ = self.bring_in(cx); // its last edits and its reply, now
        self.held_refresh(cx);
        cx.notify();
    }

    // ---------- edits' places and adds ----------

    /// An edit's bars (cached).
    pub fn edit_places(&mut self, e: &AgentEdit) -> Vec<EditPlace> {
        if let Some(p) = self.agent.places.get(&e.id) { return p.clone(); }
        let p = edit_places(&self.edit.ed, e);
        self.agent.places.insert(e.id.clone(), p.clone());
        p
    }
    /// The cached bars of an edit (empty before `fill_places`).
    pub fn agent_places_cached(&self, id: &str) -> Vec<EditPlace> { self.agent.places.get(id).cloned().unwrap_or_default() }
    /// Reads the bars of the open edits not read yet (the Chat's cards show them).
    pub fn fill_places(&mut self) {
        for e in self.open_agent_edits() { if !self.agent.places.contains_key(&e.id) { self.edit_places(&e); } }
    }
    fn edit_adds_of(&mut self, e: &AgentEdit) -> (Vec<String>, Vec<String>) {
        if let Some(p) = self.agent.adds.get(&e.id) { return p.clone(); }
        let p = edit_adds(&self.edit.ed, e);
        self.agent.adds.insert(e.id.clone(), p.clone());
        p
    }
    /// Listen on a card: the bars its edits changed loop and play (all of its tracks' clips when only settings changed).
    pub fn listen_edits(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let edits: Vec<AgentEdit> = agent_edits(&self.edit.ed.doc).into_iter().filter(|e| ids.contains(&e.id)).collect();
        let places: Vec<EditPlace> = edits.iter().flat_map(|e| self.edit_places(e)).collect();
        let Some(s) = places.iter().map(|p| p.s).reduce(f64::min) else { self.last_step = Some("Nothing of it to listen to".into()); cx.notify(); return };
        let e = places.iter().map(|p| p.e).fold(s, f64::max);
        cx.emit(DocEvent::Listen { s, e });
    }

    // ---------- grouped Revert and Keep ----------

    /// Revert All: every run of an ask comes back out as one undo step; values changed since stay.
    pub fn revert_edits(&mut self, ids: &[String], cx: &mut Context<Self>) -> Option<String> {
        let mut es: Vec<AgentEdit> = agent_edits(&self.edit.ed.doc).into_iter().filter(|e| ids.contains(&e.id)).collect();
        if es.is_empty() { return None; }
        if es.len() == 1 { return self.revert_edit(&es[0].id.clone(), cx); }
        es.sort_by_key(|e| std::cmp::Reverse(e.order)); // newest first
        let name = format!("Revert {}: {} edits", es[0].by, es.len());
        let (mut put, mut kept) = (0, 0);
        let r = self.edit.ed.tx(&name, |ed| {
            for e in &es { let r = ed.revert_agent_edit(e)?; put += r.put; kept += r.kept; }
            Ok::<(), anyhow::Error>(())
        });
        self.edit.dirty = true;
        for e in &es { self.kept_edits.insert(e.id.clone()); }
        let line = match r {
            Ok(()) if kept > 0 => format!("Reverted {} edits by {} · kept {kept} newer change{}", es.len(), es[0].by, if kept == 1 { "" } else { "s" }),
            Ok(()) => format!("Reverted {} edits by {}", es.len(), es[0].by),
            Err(x) => format!("Couldn't revert: {x}"),
        };
        let _ = put;
        self.last_step = Some(line.clone());
        self.changed(cx);
        Some(line)
    }
    pub fn keep_edits(&mut self, ids: &[String], cx: &mut Context<Self>) {
        for id in ids { self.kept_edits.insert(id.clone()); }
        self.held_refresh(cx);
        cx.notify();
    }
    pub fn toggle_steps(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.agent.steps_open.remove(key) { self.agent.steps_open.insert(key.to_string()); }
        cx.notify();
    }

    // ---------- an agent's run came in ----------

    /// After edits came in from the file: notes the agents at work, and the info bar line ("Claude: Bass −6 dB, from
    /// bar 17") for the newest new run.
    pub fn note_agent_edits(&mut self, cx: &mut Context<Self>) {
        let all = agent_edits(&self.edit.ed.doc);
        // A project opened with agents' edits already in it: they aren't news.
        let news = std::mem::replace(&mut self.agent.primed, true);
        let now = now_ms();
        if news {
            let new: Vec<AgentEdit> = all.iter().filter(|e| !self.agent.seen.contains(&e.id)).cloned().collect();
            if let Some(n) = new.first() {
                for e in &new { self.agent.busy.note(&e.by, now); }
                let said = editor_core::agent_say::say_edit(&n.what, Some(&self.song));
                let places = self.edit_places(n);
                let bar = places.iter().find(|p| !p.whole).or(places.first()).map(|p| bar_of(&self.song, p.s));
                self.last_step = Some(format!("{}: {}{}", n.by, if said.say.is_empty() { n.what.clone() } else { said.say }, bar.map(|b| format!(", from bar {b}")).unwrap_or_default()));
                // The agent's cursor: where its newest run that touched the music changed things (main.tsx placeAgent).
                let mut newest = new.clone();
                newest.sort_by_key(|e| std::cmp::Reverse(e.order));
                for e in &newest {
                    if let Some((tick, track)) = editor_core::window_inbox::cursor_of(&self.edit_places(e)) {
                        self.agent.cursor = Some((e.by.clone(), tick, track, now));
                        break;
                    }
                }
            }
        }
        for e in all { self.agent.seen.insert(e.id); }
        self.held_refresh(cx);
    }

    /// The agent's cursor while it is at work (two minutes after its last run came in): its name, tick and track.
    pub fn agent_cursor(&self, now_ms: f64) -> Option<(&str, f64, &str)> {
        let (by, tick, track, at) = self.agent.cursor.as_ref()?;
        (now_ms - at <= editor_core::window_inbox::CURSOR_MS).then_some((by.as_str(), *tick, track.as_str()))
    }

    // ---------- Muted while Claude works ----------

    /// What plays held back now.
    fn held_now(&mut self) -> Held {
        let now = now_ms();
        let mut cands = vec![];
        for e in self.open_agent_edits() {
            let (tracks, slots) = self.edit_adds_of(&e);
            if tracks.is_empty() && slots.is_empty() { continue; }
            cands.push(Cand { by: e.by.clone(), at: e.at, thread: e.thread.clone(), tracks, slots });
        }
        if cands.is_empty() { return Held::default(); }
        let song = self.song.clone();
        let working = self.agent.working.clone();
        let sessions = self.agent.sessions.clone().unwrap_or_default();
        agent_hold::held(
            &cands, &|t| working.contains_key(t), &|t| sessions.get(t).is_some() || working.contains_key(t), &self.agent.busy, now,
            &|s| { let (t, k) = s.split_once('|').unwrap_or((s, "")); song.tracks.iter().find(|x| x.id == t).is_some_and(|x| x.fx.iter().any(|f| f.key == k)) || song.main.as_ref().is_some_and(|m| m.id == t) },
            &|t| song.tracks.iter().any(|x| x.id == t),
        )
    }
    /// Recomputes what is held; when it changed the engine and the headers hear it.
    pub fn held_refresh(&mut self, cx: &mut Context<Self>) {
        let h = self.held_now();
        if h.key() != self.agent.held.key() {
            self.agent.held = h;
            self.changed(cx);
        }
    }
    /// The song as this person hears it: new tracks muted and new plug-ins bypassed while their agent is still at it.
    pub fn apply_held(&self, song: &Rc<Song>) -> Option<Rc<Song>> {
        let h = &self.agent.held;
        if h.is_empty() { return None; }
        let mut s = (**song).clone();
        for t in s.tracks.iter_mut().chain(s.main.iter_mut()) {
            if h.tracks.contains_key(&t.id) { t.mute = true; }
            for f in &mut t.fx { if h.slots.contains_key(&format!("{}|{}", t.id, f.key)) { f.bypass = true; } }
        }
        Some(Rc::new(s))
    }
    /// Tests: the agent's run just came in, so what it added is held (no window, no clock).
    pub fn held_for_test(&mut self, by: &str) {
        self.agent.busy.note(by, now_ms());
        self.agent.held = self.held_now();
    }
    /// A line for the Chat and the info bar while something is held.
    pub fn held_line(&self) -> Option<String> {
        let a = self.agent.held.agents();
        (!a.is_empty()).then(|| format!("Muted while {} works", a.join(" and ")))
    }
}

/// Where the agents' run output goes (stdout and stderr of Claude Code, per thread).
fn runs_dir() -> std::path::PathBuf {
    std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join(".togeda").join("agent-runs")
}

fn bar_of(song: &Song, tick: f64) -> i64 {
    let m = match &song.tempo {
        Some(m) => project::tempo::TempoMap::new(m.bpm0, &m.points, song.rate, m.sig0, &m.sigs),
        None => project::tempo::TempoMap::new(song.bpm, &[], song.rate, (4, 4), &[]),
    };
    m.bar_at(tick).floor() as i64 + 1
}
