//! Agents in the window (web agentAsk.ts, agentEdits.ts, agentHold.ts, collab.ts chatAnswering): Ask Agent runs, their
//! sessions and failures, the open edits' places and what they added (cached per edit: a diff is fixed), what plays
//! held back while an agent works, and the Chat's agent messages (one per ask, what cancels out left out) and their Listen / Revert. The logic is in
//! editor_core (agent_ask, agent_say, agent_places, agent_hold); this is the part that owns state and the process.
use super::state::{Doc, DocEvent};
use editor_core::agent_ask::{self, Ask, Done, Sessions};
use editor_core::agent_hold::{self, Busy, Cand, Held};
use editor_core::agent_places::{edit_adds, edit_places, edit_sounds, edit_settings, EditPlace};
use editor_core::agent_say::group_runs;
use gpui::{AppContext as _, Context};
use project::edit::agent_edits::{traced, AgentEdit, Traced};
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
    /// Asks waiting for their turn, in order (Leo 2026-12-08, "go" on the queue rec): an ask waits while a run works
    /// on its track (or on the whole project, or the ask is on the whole project), and starts when that run ends.
    pub queue: Vec<(String, String)>,
    sessions: Option<Sessions>,
    busy: Busy,
    /// Edits already seen (a new one means an agent's run came in).
    seen: BTreeSet<String>,
    places: BTreeMap<String, Vec<EditPlace>>,
    adds: BTreeMap<String, (Vec<String>, Vec<String>)>,
    /// What of each edit can be heard (cached as its places: a diff is fixed; whether its tracks play is read now).
    heard: BTreeMap<String, project::edit::agent_edits::Sounds>,
    /// Plays muted or bypassed for this person while an agent builds it.
    pub held: Held,
    /// What of each run still shows, per message (its runs' ids), read while the runs stay the same.
    left: BTreeMap<String, Vec<bool>>,
    /// What each message's runs did, read from the history once (it never changes): an edit only checks it against
    /// the project again (`Traced::left`), never walks the history again.
    traces: BTreeMap<String, Rc<Traced>>,
    /// The Chat's agent messages as last read, and what they were read from.
    groups: Option<(GroupStamp, Rc<Vec<EditGroup>>)>,
    /// The edits already there when the project opened were read.
    primed: bool,
    /// Where an agent's newest run changed things (its cursor): who, the tick, the track, when it came in (ms).
    cursor: Option<(String, f64, String, f64)>,
    /// What runs that just came in changed, washed once in the agent's color (motion rec 3): who, where (ticks, the
    /// clips' and notes' bars, not a track's own settings) and when it came in.
    flashes: Vec<(String, Vec<EditPlace>, std::time::Instant)>,
    /// The mix boxes a run that just came in set (motion rec 25): who, "vol:<id>" or "pan:<id>" (Main as
    /// "vol:master"), when.
    box_flashes: Vec<(String, String, std::time::Instant)>,
    /// The plug-in values the newest ask set that still hold (slot key, parameter id → what it found), and what they
    /// were read from: the cards' Claude mark and "was".
    params: Option<(loro::Frontiers, Rc<ClaudeParams>)>,
    /// Messages' runs being read from the history in the background (`claude_params_soon`).
    tracing: bool,
    /// The person used an agent feature in this window (Ask Agent, the Chat, Review, Revert Last Agent Edit) or an
    /// agent's run came in: only then is the history read for agents' runs (Leo 2026-12-05, "agent read only when user
    /// activate any agent features first not before"). Off, nothing here walks the history.
    pub on: bool,
}

/// The track an anchor is on: a track's own, or its clip's; None for the whole project or a section.
pub fn anchor_track(song: &Song, anchor: &serde_json::Value) -> Option<String> {
    match anchor.get("k").and_then(|v| v.as_str()) {
        Some("clip") => { let c = anchor.get("clip").and_then(|v| v.as_str())?; song.clips.iter().find(|x| x.id == c).map(|x| x.span.t.clone()) }
        _ => anchor.get("track").and_then(|v| v.as_str()).map(String::from),
    }
}

pub type ClaudeParams = std::collections::HashMap<(String, String), Option<f64>>;

pub fn now_ms() -> f64 { super::now_ms() }

/// One agent message in the Chat: every run of one ask, or a terminal agent's runs until the person wrote.
#[derive(Clone, Debug)]
pub struct EditGroup {
    /// Its runs' ids joined with commas (Before/After and Show Steps go by it).
    pub key: String,
    /// Its runs, newest first, and which of them still show (what cancels out doesn't).
    pub edits: Vec<AgentEdit>,
    pub left: Vec<bool>,
    /// Reverted from this message in this window: it stays, saying so.
    pub reverted: bool,
    /// Its newest run's time (ms, 0 when the commits carry none) and the ask it answers.
    pub at: f64,
    pub thread: Option<String>,
}

#[derive(PartialEq)]
struct GroupStamp { frontiers: loro::Frontiers, threads: usize, kept: usize }

impl Doc {
    /// The Chat's Ask Agent: whether this window can run one (a project folder, no version being previewed).
    pub fn can_ask_agent(&self) -> bool { self.preview.is_none() && !self.folder().as_os_str().is_empty() }
    /// Running, or waiting its turn in the queue.
    pub fn agent_working(&self, thread: &str) -> bool { self.agent.working.contains_key(thread) || self.queued_at(thread).is_some() }
    /// The thread the Chat's box answers (the agent's answer is the newest message, under 20 minutes old).
    pub fn answering(&self) -> Option<String> {
        agent_ask::answering(&self.own_threads(), now_ms()).map(|t| t.id.clone())
    }
    /// Agent features are in use from now on (`AgentState::on`): the edits already in the project are read, not news.
    pub fn agents_on(&mut self, cx: &mut Context<Self>) {
        if self.agent.on { return; }
        self.agent.on = true;
        editor_core::trace::log("agent", "on".to_string());
        self.note_agent_edits(cx);
        cx.notify();
    }
    /// Turned on by a run coming in: the runs already whole in `before` (the project before it came in) are seen, so
    /// only the new one is news (its info bar line and cursor).
    pub(super) fn agent_seen_before(&mut self, before: &loro::VersionVector) {
        for e in self.edit.agent_edits() {
            let had = e.pieces.iter().all(|p| before.get(&p.peer).is_some_and(|&c| c >= p.counter + p.len));
            if had { self.agent.seen.insert(e.id); }
        }
        self.agent.primed = true;
    }
    fn sessions(&mut self) -> &mut Sessions {
        let folder = self.folder();
        self.agent.sessions.get_or_insert_with(|| Sessions::load(&folder))
    }
    /// Sends the comment (already posted in `thread`) to the agent picked in Settings (Claude Code unless another is):
    /// headless, locked down, one run per ask;
    /// the thread's next ask goes on in the same session.
    /// An ask that can't start yet (its thread or its track busy, or an earlier ask on it waiting) waits in the queue.
    pub fn ask_agent(&mut self, thread: &str, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if !agent_ask::thread_ok(thread) { return Err("No comment to ask about.".into()); }
        self.agents_on(cx);
        if !self.can_ask_agent() { return Err("The project has no folder here yet.".into()); }
        let ahead: Vec<String> = self.agent.working.keys().cloned().chain(self.agent.queue.iter().map(|q| q.0.clone())).collect();
        if ahead.iter().any(|o| self.asks_clash(o, thread)) {
            editor_core::trace::log("agent", format!("queued {thread}"));
            self.agent.queue.push((thread.to_string(), text.to_string()));
            self.agent.failed.remove(thread);
            cx.notify();
            return Ok(());
        }
        self.start_ask(thread, text, cx);
        Ok(())
    }
    /// The pictures on an ask's newest words (the thread's newest message not an agent's), as the agent opens them
    /// from the project's folder; only those still there.
    pub fn ask_images(&self, thread: &str) -> Vec<String> {
        let Some(t) = self.edit.ed.threads().into_iter().find(|t| t.id == thread) else { return vec![] };
        let newest = t.replies.iter().rev().find(|r| !r.author.starts_with("agent:")).map(|r| &r.images).unwrap_or(&t.images);
        let dir = self.folder();
        newest.iter().filter(|n| project::chat_images::path(&dir, n).is_file()).map(|n| project::chat_images::relative(n)).collect()
    }
    /// The track an ask is on (its comment's track, or its clip's), None for the whole project or a section.
    pub fn ask_track(&self, thread: &str) -> Option<String> {
        let t = self.edit.ed.threads().into_iter().find(|t| t.id == thread)?;
        anchor_track(&self.song, &t.anchor)
    }
    /// Two asks that must not run at once: the same thread, the same track, or either on the whole project.
    fn asks_clash(&self, a: &str, b: &str) -> bool {
        a == b || match (self.ask_track(a), self.ask_track(b)) { (Some(x), Some(y)) => x == y, _ => true }
    }
    /// An ask's place in the queue (0: next), None when it isn't waiting.
    pub fn queued_at(&self, thread: &str) -> Option<usize> { self.agent.queue.iter().position(|q| q.0 == thread) }
    /// Starts every waiting ask that no running or earlier waiting ask clashes with, in order.
    fn start_queued(&mut self, cx: &mut Context<Self>) {
        let mut i = 0;
        while i < self.agent.queue.len() {
            let t = self.agent.queue[i].0.clone();
            let before: Vec<String> = self.agent.working.keys().cloned().chain(self.agent.queue[..i].iter().map(|q| q.0.clone())).collect();
            if before.iter().any(|o| self.asks_clash(o, &t)) { i += 1; continue; }
            let (t, text) = self.agent.queue.remove(i);
            self.start_ask(&t, &text, cx);
        }
    }
    fn start_ask(&mut self, thread: &str, text: &str, cx: &mut Context<Self>) {
        // The agent reads the file: write what's here first.
        let _ = self.edit.save();
        let runner = agent_ask::Runner::saved();
        let resume = self.sessions().get(thread).and_then(|k| runner.own_session(k));
        let runs = runs_dir();
        let _ = std::fs::create_dir_all(&runs);
        let images = self.ask_images(thread);
        let ask = Ask { runner, dir: self.folder(), thread: thread.to_string(), text: text.to_string(), resume, runs, images };
        let cancel = Arc::new(AtomicBool::new(false));
        self.agent.working.insert(thread.to_string(), cancel.clone());
        self.agent.failed.remove(thread);
        editor_core::trace::log("agent", format!("ask {thread}"));
        let th = thread.to_string();
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move { crate::agents::run_ask(&ask, &cancel) }).await;
            let _ = this.update(cx, |d, cx| d.agent_done(&th, runner, done, cx));
        })
        .detach();
        self.held_refresh(cx);
        cx.notify();
    }
    /// Stop: ends a run, or takes a waiting ask out of the queue.
    pub fn stop_agent(&mut self, thread: &str) {
        if let Some(c) = self.agent.working.get(thread) { c.store(true, Ordering::SeqCst); }
        self.agent.queue.retain(|q| q.0 != thread);
    }
    fn agent_done(&mut self, thread: &str, runner: agent_ask::Runner, done: Done, cx: &mut Context<Self>) {
        self.agent.working.remove(thread);
        if let Some(s) = &done.session { let folder = self.folder(); self.sessions().keep(&folder, thread, s); }
        if done.ok { self.agent.failed.remove(thread); } else {
            let why = done.message.unwrap_or_else(|| "The agent stopped.".into());
            self.last_step = Some(format!("Agent: {why}"));
            self.agent.failed.insert(thread.to_string(), why);
        }
        let _ = self.bring_in(cx); // its last edits and its reply, now
        if done.ok && self.finish_agent_reply(thread, runner, done.text.as_deref()) {
            self.changed(cx);
        }
        self.start_queued(cx); // what waited on it
        self.held_refresh(cx);
        cx.notify();
    }
    /// After a successful run whose edits were brought in: if the thread has no agent reply newer than the person's
    /// newest words, posts the agent's final text as its reply (saved like other in-app edits) or records that it
    /// ended without an answer.
    fn finish_agent_reply(&mut self, thread: &str, runner: agent_ask::Runner, text: Option<&str>) -> bool {
        let Some(t) = self.edit.ed.threads().into_iter().find(|t| t.id == thread) else { return false };
        if has_agent_reply_after_person(&t) { return false; }
        if let Some(body) = text.map(str::trim).filter(|s| !s.is_empty()) {
            if self.edit.ed.agent_reply(runner.code(), thread, body, false, &[], None).is_ok() {
                self.edit.dirty = true;
                return true;
            }
        }
        self.agent.failed.insert(thread.to_string(), "Ended without an answer.".into());
        false
    }

    // ---------- edits' places and adds ----------

    /// An edit's bars (cached).
    pub fn edit_places(&mut self, e: &AgentEdit) -> Vec<EditPlace> {
        if let Some(p) = self.agent.places.get(&e.id) { return p.clone(); }
        let p = edit_places(&self.edit.ed, e);
        self.agent.places.insert(e.id.clone(), p.clone());
        p
    }
    /// Whether an edit can be heard now (what it did is cached; whether its tracks play is read from the song).
    pub fn edit_heard(&mut self, e: &AgentEdit) -> bool {
        if !self.agent.heard.contains_key(&e.id) { let h = edit_sounds(&self.edit.ed, e); self.agent.heard.insert(e.id.clone(), h); }
        self.agent.heard[&e.id].heard(&project::edit::agent_edits::playing_tracks(&self.song))
    }
    /// Whether a Chat message has anything to hear: one of its runs that still shows (all of them once reverted)
    /// changed a sound, not only names, colors or the order of tracks (`playing`: `playing_tracks` of the song now). A
    /// run not read yet (`fill_places` reads the newest messages first) counts as heard, so an older message never
    /// loses Listen it should have.
    pub fn group_heard(&self, g: &EditGroup, playing: &std::collections::HashSet<String>) -> bool {
        g.edits.iter().zip(&g.left).any(|(e, l)| (*l || g.reverted) && self.agent.heard.get(&e.id).is_none_or(|h| h.heard(playing)))
    }
    /// The cached bars of an edit (empty before `fill_places`).
    pub fn agent_places_cached(&self, id: &str) -> Vec<EditPlace> { self.agent.places.get(id).cloned().unwrap_or_default() }
    /// Reads the bars of the edits the Chat shows, not read yet: the newest `limit` messages' first (what's on screen
    /// when it opens), for at most `budget` of this frame. True when some are left for the next frame (Leo 2026-12-05,
    /// pick 2 of the monkey's real-project round: the first Chat open read every edit's bars, 1.4 s on o11 Spot).
    /// Messages whose runs aren't read from the history yet are read in the background first (`trace_soon`): the
    /// frame draws what was read, and the notify when they are ready fills in their Review marks and bars (CodeRabbit
    /// on #736: a Chat opened before the plug-in panel traced every message on the window's thread).
    pub fn fill_places(&mut self, limit: usize, budget: std::time::Duration, cx: &mut Context<Self>) -> bool {
        // The Chat holds the agents' messages: showing it is using them.
        self.agents_on(cx);
        if self.trace_soon(cx) { return false; }
        let groups = self.agent_groups();
        let t0 = std::time::Instant::now();
        for g in groups.iter().rev().take(limit) {
            for e in &g.edits {
                if self.agent.places.contains_key(&e.id) && self.agent.heard.contains_key(&e.id) { continue; }
                if t0.elapsed() >= budget { return true; }
                self.edit_places(e);
                self.edit_heard(e);
            }
        }
        false
    }
    /// The Chat's agent messages, oldest first (read again only when the project, the comments or a revert changed).
    /// A message whose runs all cancel out is left out, unless it was reverted here (it says Reverted).
    pub fn agent_groups(&mut self) -> Rc<Vec<EditGroup>> {
        let threads = self.threads_kept();
        let stamp = GroupStamp { frontiers: self.edit.ed.doc.oplog_frontiers(), threads: Rc::as_ptr(&threads) as usize, kept: self.reverted_edits.len() };
        if let Some((s, g)) = &self.agent.groups && *s == stamp { return g.clone(); }
        // What still shows depends on the whole project (the person's own edits, an Undo): read again when it changed,
        // kept while only the comments or a revert mark did.
        if self.agent.groups.as_ref().is_none_or(|(s, _)| s.frontiers != stamp.frontiers) { self.agent.left.clear(); }
        let (mut out, mut unmark) = (vec![], vec![]);
        for (key, es) in self.messages(&threads) {
            let left = match self.agent.left.get(&key) {
                Some(l) => l.clone(),
                None => { let l = self.traced(&key, &es).left(&self.edit.ed.doc); self.agent.left.insert(key.clone(), l.clone()); l }
            };
            // Reverted here and nothing of it back: an Undo of the revert brings its buttons back (and forgets the mark).
            let marked = es.iter().any(|e| self.reverted_edits.contains(&e.id));
            let reverted = marked && !left.iter().any(|x| *x);
            if marked && !reverted { unmark.extend(es.iter().filter(|e| self.reverted_edits.contains(&e.id)).map(|e| e.id.clone())); }
            if !reverted && !left.iter().any(|x| *x) { continue; }
            out.push(EditGroup { key, at: es[0].at, thread: es[0].thread.clone(), edits: es, left, reverted });
        }
        out.reverse();
        for id in &unmark { self.reverted_edits.remove(id); }
        let stamp = GroupStamp { kept: self.reverted_edits.len(), ..stamp };
        let g = Rc::new(out);
        self.agent.groups = Some((stamp, g.clone()));
        g
    }
    /// Every agent message's runs, oldest first, keyed by their ids: what the person wrote splits a terminal agent's runs.
    fn messages(&self, threads: &[project::types::Thread]) -> Vec<(String, Vec<AgentEdit>)> {
        let edits = self.edit.agent_edits();
        let breaks: Vec<f64> = threads.iter()
            .flat_map(|t| std::iter::once((t.author.as_str(), t.at)).chain(t.replies.iter().map(|r| (r.author.as_str(), r.at))))
            .filter(|(a, _)| !a.starts_with("agent:")).map(|(_, at)| at).collect();
        let runs: Vec<(Option<&str>, &str, f64)> = edits.iter().map(|e| (e.thread.as_deref(), e.by.as_str(), e.at)).collect();
        group_runs(&runs, &breaks).into_iter().map(|g| {
            let es: Vec<AgentEdit> = g.iter().map(|&i| edits[i].clone()).collect();
            (es.iter().map(|e| e.id.as_str()).collect::<Vec<_>>().join(","), es)
        }).collect()
    }
    /// `claude_params` for a frame: what was last read while the messages' runs not read yet are read from a copy of
    /// the history in the background, then a notify (Leo 2026-12-05, speed pick 1: the plug-in panel read every
    /// message's runs before the first frame, 2.5 s of the o11 Spot open). Its Review marks fill in when ready.
    pub fn claude_params_soon(&mut self, cx: &mut Context<Self>) -> Rc<ClaudeParams> {
        if !self.agent.on { return Rc::default(); }
        let f = self.edit.ed.doc.oplog_frontiers();
        if let Some((s, p)) = &self.agent.params && *s == f { return p.clone(); }
        if self.trace_soon(cx) { return self.claude_params_kept(); }
        self.claude_params()
    }
    /// Reads the messages' runs not read yet from a copy of the history in the background, then a notify. True while
    /// some are still being read (draw what was read meanwhile); false when every message's runs are read.
    fn trace_soon(&mut self, cx: &mut Context<Self>) -> bool {
        if self.agent.tracing { return true; }
        let threads = self.threads_kept();
        // The messages as read for this very project and comments: every one of them was traced then.
        let stamp = GroupStamp { frontiers: self.edit.ed.doc.oplog_frontiers(), threads: Rc::as_ptr(&threads) as usize, kept: self.reverted_edits.len() };
        if self.agent.groups.as_ref().is_some_and(|(s, _)| *s == stamp) { return false; }
        let todo: Vec<(String, Vec<AgentEdit>)> = self.messages(&threads).into_iter().filter(|(k, _)| !self.agent.traces.contains_key(k)).collect();
        if todo.is_empty() { return false; }
        self.agent.tracing = true;
        // diff checks a doc out, so the reading goes on a copy, never the window's doc.
        let copy = self.edit.ed.doc.fork();
        let read = cx.background_spawn(async move {
            todo.into_iter().map(|(k, es)| { let t = traced(&copy, &es); (k, t) }).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |d, cx| {
                d.agent.tracing = false;
                for (k, t) in read { d.agent.traces.entry(k).or_insert_with(|| Rc::new(t)); }
                cx.notify();
            }).ok();
        }).detach();
        true
    }
    /// The values the newest ask (one Chat message, not reverted) set on plug-ins that still hold, read again when the
    /// project changed.
    pub fn claude_params(&mut self) -> Rc<ClaudeParams> {
        let f = self.edit.ed.doc.oplog_frontiers();
        if let Some((s, p)) = &self.agent.params && *s == f { return p.clone(); }
        let groups = self.agent_groups();
        let newest = groups.iter().filter(|g| !g.reverted).max_by(|a, b| a.at.total_cmp(&b.at));
        let p = Rc::new(newest.map(|g| {
            let key = g.edits.iter().map(|e| e.id.as_str()).collect::<Vec<_>>().join(",");
            self.traced(&key, &g.edits).params_left(&self.edit.ed.doc)
        }).unwrap_or_default());
        self.agent.params = Some((f, p.clone()));
        p
    }
    /// Tests: what Claude's newest ask changed, as if read from the history now (kept until the project changes).
    #[cfg(test)]
    pub fn claude_params_for_test(&mut self, p: ClaudeParams) { self.agent.params = Some((self.edit.ed.doc.oplog_frontiers(), Rc::new(p))); }
    /// A message's runs as the history has them, read once (`AgentState::traces`).
    fn traced(&mut self, key: &str, es: &[AgentEdit]) -> Rc<Traced> {
        if let Some(t) = self.agent.traces.get(key) { return t.clone(); }
        let t = Rc::new(traced(&self.edit.ed.doc, es));
        self.agent.traces.insert(key.to_string(), t.clone());
        t
    }
    /// Agent features are in use and nothing is being read in the background: what Claude changed is known.
    pub fn agent_settled(&self) -> bool { self.agent.on && !self.agent.tracing }
    pub fn claude_params_kept(&self) -> Rc<ClaudeParams> { self.agent.params.as_ref().map(|(_, p)| p.clone()).unwrap_or_default() }
    /// The agents' messages are still being read (in the background, the Chat's first open): the Chat isn't empty yet,
    /// only not filled in (bug hunt 2026-12-10: it showed "Ask Claude to change this project…" for a frame, then them).
    pub fn agent_reading(&self) -> bool { self.agent.tracing || self.agent.groups.is_none() }
    /// The messages as last read (the Chat draws these; `agent_groups` reads them before a frame).
    pub fn agent_groups_kept(&self) -> Rc<Vec<EditGroup>> { self.agent.groups.as_ref().map(|(_, g)| g.clone()).unwrap_or_default() }
    fn edit_adds_of(&mut self, e: &AgentEdit) -> (Vec<String>, Vec<String>) {
        if let Some(p) = self.agent.adds.get(&e.id) { return p.clone(); }
        let p = edit_adds(&self.edit.ed, e);
        self.agent.adds.insert(e.id.clone(), p.clone());
        p
    }
    /// Listen on a card: the bars its edits changed loop and play (all of its tracks' clips when only settings changed).
    pub fn listen_edits(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let edits: Vec<AgentEdit> = self.edit.agent_edits().into_iter().filter(|e| ids.contains(&e.id)).collect();
        let places: Vec<EditPlace> = edits.iter().flat_map(|e| self.edit_places(e)).collect();
        // Main, a return or the tempo has no bars of its own: the whole song plays.
        let places = if places.is_empty() && edits.iter().any(|e| self.edit_heard(e)) {
            self.song.clips.iter().map(|c| EditPlace { track: c.span.t.clone(), s: c.span.s, e: c.end_tick, whole: true }).collect()
        } else { places };
        let Some(s) = places.iter().map(|p| p.s).reduce(f64::min) else { self.last_step = Some("Nothing of it to listen to".into()); cx.notify(); return };
        let e = places.iter().map(|p| p.e).fold(s, f64::max);
        cx.emit(DocEvent::Listen { s, e });
    }

    // ---------- grouped Revert and Keep ----------

    /// A message's Revert: every run of an ask comes back out as one undo step; values changed since stay.
    pub fn revert_edits(&mut self, ids: &[String], cx: &mut Context<Self>) -> Option<String> {
        let mut es: Vec<AgentEdit> = self.edit.agent_edits().into_iter().filter(|e| ids.contains(&e.id)).collect();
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
        if r.is_ok() { for e in &es { self.reverted_edits.insert(e.id.clone()); } }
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

    // ---------- an agent's run came in ----------

    /// After edits came in from the file: notes the agents at work, and the info bar line ("Claude: Bass −6 dB, from
    /// bar 17") for the newest new run.
    pub fn note_agent_edits(&mut self, cx: &mut Context<Self>) {
        if !self.agent.on { return; }
        let all = self.edit.agent_edits();
        // A project opened with agents' edits already in it: they aren't news.
        let news = std::mem::replace(&mut self.agent.primed, true);
        let now = now_ms();
        if news {
            let new: Vec<AgentEdit> = all.iter().filter(|e| !self.agent.seen.contains(&e.id)).cloned().collect();
            if let Some(n) = new.first() {
                for e in &new { self.agent.busy.note(&e.by, now); }
                let came = std::time::Instant::now();
                for e in &new {
                    let places: Vec<EditPlace> = self.edit_places(e).into_iter().filter(|p| !p.whole).collect();
                    if !places.is_empty() { self.agent.flashes.push((e.by.clone(), places, came)); }
                    let main = self.song.main.as_ref().map(|m| m.id.clone());
                    for (node, word) in edit_settings(&self.edit.ed, e) {
                        let id = if main.as_deref() == Some(node.as_str()) { crate::mixer::MAIN_ID.to_string() } else { node };
                        self.agent.box_flashes.push((e.by.clone(), format!("{word}:{id}"), came));
                    }
                }
                self.agent.box_flashes.retain(|(_, _, at)| at.elapsed() < crate::kit::theme::WASH_LEN);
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

    /// A picture's run that just came in (shots: `motion:agent@<track>`).
    #[cfg(feature = "shots")]
    pub fn shot_agent_flash(&mut self, by: &str, track: &str, s: f64, e: f64) {
        let place = EditPlace { track: track.to_string(), s, e, whole: false };
        self.agent.flashes.push((by.to_string(), vec![place], peak_now()));
    }

    /// The mix boxes still washing (motion rec 25): key ("vol:<id>"), who, strength now.
    pub fn agent_box_washes(&self, still: bool) -> std::collections::HashMap<String, (String, f32)> {
        self.agent.box_flashes.iter().filter_map(|(by, key, at)| {
            let a = crate::kit::theme::wash(at.elapsed(), crate::kit::theme::O_FLASH, still)?;
            Some((key.clone(), (by.clone(), a)))
        }).collect()
    }
    /// A picture's mix change that just came in (shots: `motion:box@<key>`).
    #[cfg(feature = "shots")]
    pub fn shot_box_flash(&mut self, by: &str, key: &str) { self.agent.box_flashes.push((by.to_string(), key.to_string(), peak_now())); }

    /// The washes still fading (motion rec 3): who, the track, from and to (ticks), strength now. Faded ones go.
    pub fn agent_flashes(&mut self, still: bool) -> Vec<(String, String, f64, f64, f32)> {
        self.agent.flashes.retain(|(_, _, at)| at.elapsed() < crate::kit::theme::WASH_LEN);
        let mut out = vec![];
        for (by, places, at) in &self.agent.flashes {
            let Some(a) = crate::kit::theme::wash(at.elapsed(), crate::kit::theme::O_FLASH, still) else { continue };
            out.extend(places.iter().map(|p| (by.clone(), p.track.clone(), p.s, p.e, a)));
        }
        out
    }

    /// The agent's cursor while it is at work (two minutes after its last run came in): its name, tick and track.
    pub fn agent_cursor(&self, now_ms: f64) -> Option<(&str, f64, &str)> {
        let (by, tick, track, at) = self.agent.cursor.as_ref()?;
        (now_ms - at <= editor_core::window_inbox::CURSOR_MS).then_some((by.as_str(), *tick, track.as_str()))
    }

    /// The tracks an agent is at work on now (motion rec 27), each with its name: the track its cursor is on (while
    /// it is at work, as the cursor), and while a run on a comment goes, the tracks that run's edits changed or added
    /// so far (as already worked out, never walking the history here).
    pub fn agent_at_work(&self) -> std::collections::HashMap<String, String> {
        let mut m = std::collections::HashMap::new();
        if !self.agent.on { return m; }
        if let Some((by, _, track)) = self.agent_cursor(now_ms()) { m.insert(track.to_string(), by.to_string()); }
        if self.agent.working.is_empty() { return m; }
        for e in self.open_agent_edits() {
            if !e.thread.as_deref().is_some_and(|t| self.agent.working.contains_key(t)) { continue; }
            for p in self.agent.places.get(&e.id).into_iter().flatten() { m.entry(p.track.clone()).or_insert_with(|| e.by.clone()); }
            for t in self.agent.adds.get(&e.id).map(|a| &a.0).into_iter().flatten() { m.entry(t.clone()).or_insert_with(|| e.by.clone()); }
        }
        m
    }

    // ---------- Muted while Claude works ----------

    /// What plays held back now.
    fn held_now(&mut self) -> Held {
        if !self.agent.on { return Held::default(); }
        let now = now_ms();
        let mut cands = vec![];
        for e in self.open_agent_edits() {
            // Only an edit whose agent is still at it can hold anything (`agent_hold::held`'s own test, asked first):
            // reading what every edit added walked the history per edit, 1.4 s of the o11 Spot open (speed pick 1).
            let at_it = match e.thread.as_deref() {
                Some(t) if self.agent.working.contains_key(t) => true,
                Some(t) if self.agent.sessions.as_ref().is_some_and(|s| s.get(t).is_some()) => false,
                _ => self.agent.busy.since(&e.by, now).is_some(),
            };
            if !at_it { continue; }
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
        self.agent.on = true;
        self.agent.busy.note(by, now_ms());
        self.agent.held = self.held_now();
    }
    /// Tests: an agent's newest run just came in at `tick` on `track` (its cursor), with no window or clock.
    pub fn cursor_for_test(&mut self, by: &str, tick: f64, track: &str) {
        self.agent.on = true;
        self.agent.cursor = Some((by.to_string(), tick, track.to_string(), now_ms()));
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

/// Whether `t` already has an agent-authored reply newer than the person's newest words in it.
fn has_agent_reply_after_person(t: &project::types::Thread) -> bool {
    let person_at = std::iter::once((t.author.as_str(), t.at))
        .chain(t.replies.iter().map(|r| (r.author.as_str(), r.at)))
        .filter(|(a, _)| !a.starts_with("agent:"))
        .map(|(_, at)| at)
        .reduce(f64::max);
    t.replies.iter().any(|r| r.author.starts_with("agent:") && person_at.is_none_or(|p| r.at > p))
}

/// A start time that puts a shot's wash at its peak now, past the soft start.
#[cfg(feature = "shots")]
fn peak_now() -> std::time::Instant {
    let now = std::time::Instant::now();
    now.checked_sub(crate::kit::theme::M_FAST).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;

    fn thread(at: f64, replies: &[(&str, f64)]) -> project::types::Thread {
        use project::types::{Reply, Thread};
        Thread {
            id: "t1".into(), author: "anna".into(), at, body: "x".into(), anchor: serde_json::json!({ "k": "song" }), mentions: vec![], voice: None, orig: None,
            reactions: None, resolved: None, edited_at: None, progress: None, suggest: false, heard: None, images: vec![], extra: Default::default(),
            replies: replies.iter().enumerate().map(|(i, (a, at))| Reply { id: format!("r{i}"), author: a.to_string(), at: *at, body: "y".into(), mentions: vec![], voice: None, orig: None, choices: None, recommend: None, images: vec![] }).collect(),
        }
    }

    #[test]
    fn agent_reply_fallback_posts_text_or_marks_empty() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Fallback").unwrap().togeda;
        let mut d = Doc::new(EditDoc::open(&file, "anna").unwrap(), "anna".into());
        d.edit.ed.add_comment(&serde_json::json!({"k": "song"}), "make it warmer", &[], None);
        let id = d.edit.ed.threads()[0].id.clone();
        std::thread::sleep(std::time::Duration::from_millis(2));
        // Run ended ok with text but no `togeda reply`: fallback posts it as the agent's reply.
        assert!(d.finish_agent_reply(&id, agent_ask::Runner::Claude, Some("Warmed up the bass.")));
        assert!(d.edit.dirty && !d.agent.failed.contains_key(&id));
        let t = d.edit.ed.threads().into_iter().find(|t| t.id == id).unwrap();
        assert_eq!(t.replies.len(), 1);
        assert_eq!((t.replies[0].author.as_str(), t.replies[0].body.as_str()), ("agent:claude", "Warmed up the bass."));
        assert!(t.resolved.is_none() && t.replies[0].choices.is_none());
        // Already has an agent reply newer than the person's words: nothing else posted.
        assert!(!d.finish_agent_reply(&id, agent_ask::Runner::Claude, Some("duplicate")));
        assert_eq!(d.edit.ed.threads().into_iter().find(|t| t.id == id).unwrap().replies.len(), 1);
        // No reply and no text: records "Ended without an answer."
        d.edit.ed.add_comment(&serde_json::json!({"k": "song"}), "try again", &[], None);
        let id2 = d.edit.ed.threads().into_iter().find(|t| t.id != id).unwrap().id;
        assert!(!d.finish_agent_reply(&id2, agent_ask::Runner::Claude, None));
        assert_eq!(d.agent.failed.get(&id2).map(String::as_str), Some("Ended without an answer."));
        // Follow-up from the person after an older agent reply still needs a new reply.
        assert!(has_agent_reply_after_person(&thread(100.0, &[("agent:claude", 200.0)])));
        assert!(!has_agent_reply_after_person(&thread(100.0, &[("agent:claude", 200.0), ("anna", 300.0)])));
        assert!(has_agent_reply_after_person(&thread(100.0, &[("agent:claude", 200.0), ("anna", 300.0), ("agent:claude", 400.0)])));
    }
}
