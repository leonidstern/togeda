//! The feedback trace (issue #218, web/src/trace/trace.ts): what the person did in the app, kept as short lines so
//! "Send Feedback" can say what happened before a problem, with no screenshot, no audio and no typed text. The app's
//! own code logs the commands run, keys, presses on named controls, sheets, edits (Undo step names), play and stop,
//! errors and status lines (`event`); a session is kept in the app's data folder for 7 days (`feedback-trace.json`);
//! `bundle` makes the JSON the api takes (`POST /v1/feedback` `context`, services/api/src/feedback.rs).
//!
//! Ids, not names: the app logs ids and its own words; any name a status line or step carries is swapped for its id
//! at bundle time unless "Include names" is ticked (then a `names` table comes along). Nothing leaves before Send.
//!
//! The senses (web trace/browser.ts watchEffects, senses.ts watchTiming, watchPopups, watchPresses, watchLayout):
//! what a key, press or command did as the last word of its own line ("→ clips c1→c2", "→ nothing changed, 3
//! times in a row" is `!again`) from the window's glance before and after (`begin`, `finish`); `lag`, `stutter` and
//! `slow` lines (`!lag`); `popup` and `scroll` lines; layout problems as they first show (`looks`, `!layout`). The
//! line shapes are the web's (trace.ts KINDS), so the same reader reads both. The window's side is
//! app/trace_hooks.rs.
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// A session is kept this long.
pub const KEEP_MS: i64 = 7 * 24 * 3600 * 1000;
/// Events kept per session, and sessions kept.
const MAX_EVENTS: usize = 3000;
const MAX_SESSIONS: usize = 6;
/// Characters of lines in a bundle (the api takes 192 KB of JSON in all).
const EVENTS_CAP: usize = 60_000;
const SESSION_CAP: usize = 60_000;
const FLAGS_CAP: usize = 4_000;
const LAYOUT_CAP: usize = 12_000;
/// A layout read longer ago than this is left out.
const LAYOUT_MS: i64 = 30 * 60_000;
/// The sessions are written to the data folder at most this often.
const WRITE_EVERY_MS: i64 = 5_000;

/// One thing that happened: when (ms since 1970), its kind ("cmd", "key", "press", "sheet", "edit", "play",
/// "status", "error", "view"), and what, in ids and the app's own words.
#[derive(Clone, Debug, PartialEq)]
pub struct Ev {
    pub t: i64,
    pub k: String,
    pub d: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub id: String,
    pub from: i64,
    pub to: i64,
    pub events: Vec<Ev>,
}

/// An earlier session as the sheet's picker lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionInfo {
    pub id: String,
    pub from: i64,
    pub to: i64,
}

impl SessionInfo {
    /// "12 min", "2 h 5 min": how long it lasted.
    pub fn length(&self) -> String { length_text(self.to - self.from) }
}

/// "45 s", "12 min", "2 h 5 min".
pub fn length_text(ms: i64) -> String {
    let s = (ms.max(0) / 1000).max(1);
    if s < 60 { return format!("{s} s"); }
    let m = s / 60;
    if m < 60 { return format!("{m} min"); }
    if m % 60 == 0 { format!("{} h", m / 60) } else { format!("{} h {} min", m / 60, m % 60) }
}

/// What the person ticked and what the app says about where they are.
#[derive(Clone, Debug, Default)]
pub struct Opts {
    /// "Include names": names stay in the text and a table of them comes along.
    pub names: bool,
    /// "Include an earlier session": its id.
    pub earlier: Option<String>,
    /// Ids and names the app knows (tracks, clips, the project): `(id, name)`.
    pub known: Vec<(String, String)>,
    /// Where the person is: ids and kinds (view, selection counts, panels), no names.
    pub state: Map<String, Value>,
    /// Minutes east of UTC, for the clock times.
    pub tz_min: i32,
    pub build: String,
    pub now: i64,
}

pub struct Trace {
    path: Option<PathBuf>,
    cur: Session,
    past: Vec<Session>,
    last_status: String,
    layout: Option<(i64, Vec<String>)>,
    wrote: i64,
    /// The number of the next event, and of `cur.events[0]` (older ones were dropped): a probe names its line by it.
    seq: u64,
    base: u64,
    probe: Option<Probe>,
    probes: u64,
    /// The last line that did nothing: its name, when, and how many times in a row.
    dead: (String, i64, u32),
    looks: Looks,
}

/// A few short values a key, press or command can change (the selection, the view, the playhead, each track's
/// mix), in ids, never names: `(key, value)` in order. The window reads it at a key or press and again after.
pub type Glance = Vec<(String, String)>;

/// A key or press being watched: the glance before it, the line it caused (its number) and other lines that came.
#[derive(Clone, Debug)]
struct Probe {
    id: u64,
    at: i64,
    /// Begun by a press (a drag's edit can come a minute later), not a key.
    press: bool,
    state: Glance,
    ev: Option<(u64, i64)>,
    also: Vec<String>,
}

/// What the window should do with a probe now (`Trace::probe_wants`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want { Wait, Finish, Gone }

/// Wait this long after the line a key or press caused before reading the glance again (browser.ts settleMs).
pub const SETTLE_MS: i64 = 300;
/// A line comes this long after its key or press at most; a drag's undo step a minute.
const PROBE_MS: i64 = 3000;
const DRAG_MS: i64 = 60_000;
/// "nothing changed, N times in a row": the same thing again within this long.
const AGAIN_MS: i64 = 3000;

/// Layout problems as they first show (browser.ts watchLayout): a check at most this often, never while playing,
/// each problem once a session, 3 a check and 40 in all.
#[derive(Clone, Debug, Default)]
struct Looks { seen: std::collections::HashSet<String>, total: usize, last: i64 }
pub const LOOKS_GAP_MS: i64 = 4000;

fn hex_id(now: i64) -> String { format!("{:x}", now) }

impl Trace {
    /// A trace kept only in memory (tests, no data folder).
    pub fn memory(now: i64) -> Trace {
        Trace { path: None, cur: Session { id: hex_id(now), from: now, to: now, events: vec![] }, past: vec![], last_status: String::new(), layout: None, wrote: 0,
            seq: 0, base: 0, probe: None, probes: 0, dead: (String::new(), 0, 0), looks: Looks::default() }
    }

    /// The last sessions from `path` (older than 7 days dropped), and a new one that begins now.
    pub fn open(path: PathBuf, now: i64) -> Trace {
        let mut t = Trace::memory(now);
        t.past = read_sessions(&path).into_iter().filter(|s| now - s.to < KEEP_MS && !s.events.is_empty()).collect();
        t.path = Some(path);
        t
    }

    pub fn event(&mut self, now: i64, kind: &str, d: impl Into<String>) {
        let d: String = d.into();
        let seq = self.seq;
        self.seq += 1;
        self.watch(seq, now, kind, &d);
        self.cur.events.push(Ev { t: now, k: kind.into(), d });
        if self.cur.events.len() > MAX_EVENTS {
            let n = self.cur.events.len() - MAX_EVENTS;
            self.cur.events.drain(..n);
            self.base += n as u64;
        }
        self.cur.to = self.cur.to.max(now);
        if now - self.wrote > WRITE_EVERY_MS { self.flush(now); }
    }

    // ---------- what a key or press did ----------

    /// A key or press begins (before anything handles it): the glance now. A probe still open ends with this glance
    /// as its after (the next key closes the one before it early). `press`: a pointer press, whose drag may end in an
    /// edit up to a minute later. Returns the probe's number.
    pub fn begin(&mut self, now: i64, glance: Glance, press: bool) -> u64 {
        if self.probe.is_some() { self.finish(now, glance.clone()); }
        self.probes += 1;
        self.probe = Some(Probe { id: self.probes, at: now, press, state: glance, ev: None, also: vec![] });
        self.probes
    }

    /// Whether probe `id` should be finished now (its line came `SETTLE_MS` ago), waited on, or is gone (another
    /// began, it finished, or nothing came of it in time: then it is dropped).
    pub fn probe_wants(&mut self, id: u64, now: i64) -> Want {
        let Some(p) = self.probe.as_ref().filter(|p| p.id == id) else { return Want::Gone };
        match p.ev {
            Some((_, at)) if now - at >= SETTLE_MS => Want::Finish,
            Some(_) => Want::Wait,
            None if now - p.at <= if p.press { DRAG_MS } else { PROBE_MS } => Want::Wait,
            None => { self.probe = None; Want::Gone }
        }
    }

    /// A probe is open (a key or press began and nothing ended it yet).
    pub fn probe_open(&self) -> bool { self.probe.is_some() }

    /// What a key or click since `t` ran: the newest command, press or edit's first word ("" for none).
    pub fn cause_since(&self, t: i64) -> String {
        self.cur.events.iter().rev().filter(|e| e.t >= t)
            .find(|e| matches!(e.k.as_str(), "cmd" | "press" | "edit"))
            .and_then(|e| e.d.split(' ').next()).unwrap_or("").to_string()
    }

    /// The probe open now has had its key or press take a line (a bare press is logged only when nothing else was).
    pub fn probe_took(&self) -> bool { self.probe.as_ref().is_some_and(|p| p.ev.is_some()) }

    /// Ends the open probe: its line gets "→ " and what changed between the glances (and the lines it caused), or
    /// "→ nothing changed" (", N times in a row" when the same thing did nothing again).
    pub fn finish(&mut self, now: i64, after: Glance) {
        let Some(p) = self.probe.take() else { return };
        let Some((seq, _)) = p.ev else { return };
        let Some(i) = seq.checked_sub(self.base).map(|i| i as usize).filter(|&i| i < self.cur.events.len()) else { return };
        let e = &self.cur.events[i];
        if e.d.contains(" → ") { return; }
        let mut parts = changes(&p.state, &after, 6);
        // An edit says it wrote by itself (its edit line), so its own count of edits isn't news.
        let wrote = e.k == "edit" || p.also.iter().any(|a| a == "then edit");
        if wrote { parts.retain(|x| !x.starts_with("edits ")); }
        let told: Vec<String> = parts.iter().filter_map(|x| x.split(' ').next().map(String::from)).collect();
        for a in &p.also {
            if wrote && a == "then edit" { continue; }
            // What the glance said already ("sheet none→Share" says the sheet opened).
            if a.starts_with("view ") && a.split(' ').nth(1).is_some_and(|w| told.iter().any(|t| t == w)) { continue; }
            if a.starts_with("sheet ") && told.iter().any(|t| t == "sheet") { continue; }
            if !parts.contains(a) { parts.push(a.clone()); }
        }
        if parts.is_empty() && wrote { self.dead = (String::new(), 0, 0); return; }
        let did = if parts.is_empty() {
            let name = format!("{} {}", e.k, e.d);
            self.dead = if self.dead.0 == name && p.at - self.dead.1 < AGAIN_MS { (name, p.at, self.dead.2 + 1) } else { (name, p.at, 1) };
            if self.dead.2 > 1 { format!("nothing changed, {} times in a row", self.dead.2) } else { "nothing changed".into() }
        } else {
            self.dead = (String::new(), 0, 0);
            cut(&parts.iter().take(6).cloned().collect::<Vec<_>>().join("; "), 240)
        };
        self.cur.events[i].d.push_str(&format!(" → {did}"));
        if now - self.wrote > WRITE_EVERY_MS { self.flush(now); }
    }

    /// The open probe takes the first key, press, command or edit line after it began as its own; other lines it
    /// caused are said on that line ("sheet Share opened", "menu opened", "then play").
    fn watch(&mut self, seq: u64, now: i64, kind: &str, d: &str) {
        let Some(p) = self.probe.as_mut() else { return };
        // A press held (a drag) may take its line when it lets go, as long as probe_wants waits for it.
        let until = if p.ev.is_none() && p.press { DRAG_MS } else { PROBE_MS };
        if now < p.at - 50 || now > p.at + until { return; }
        if p.ev.is_none() && matches!(kind, "key" | "press" | "cmd" | "edit") {
            p.ev = Some((seq, now));
            return;
        }
        if p.also.len() >= 6 { return; }
        let say = match kind {
            "sheet" => match d.strip_suffix(" closed") { Some(n) => format!("sheet {n} closed"), None => format!("sheet {d} opened") },
            "popup" => format!("{} opened", d.split(' ').next().unwrap_or("pop-up")),
            "view" => format!("view {d}"),
            "play" | "edit" | "error" | "status" | "cmd" | "press" | "key" => format!("then {kind}"),
            _ => return,
        };
        if !p.also.contains(&say) { p.also.push(say); }
    }

    // ---------- layout problems as they show ----------

    /// Whether a layout check may run now: not while playing, at most every 4 s.
    pub fn looks_due(&self, now: i64, playing: bool) -> bool { !playing && now - self.looks.last >= LOOKS_GAP_MS }

    /// The window's problems now: each one not seen before this session becomes a `looks` line (3 a check, 40 in all).
    pub fn looks(&mut self, now: i64, problems: &[String]) {
        self.looks.last = now;
        let mut fresh = 0;
        for l in problems {
            if self.looks.seen.contains(l) { continue; }
            // Kept back when over the limits: it is said at a later check if it still shows.
            if fresh < 3 && self.looks.total < 40 {
                self.looks.seen.insert(l.clone());
                fresh += 1;
                self.looks.total += 1;
                self.event(now, "looks", cut(l, 240));
            }
        }
    }

    /// The status line as the window shows it: logged when it changes, as an error when it says something failed.
    pub fn status(&mut self, now: i64, text: &str) {
        let text = text.trim();
        if text.is_empty() || text == self.last_status { return; }
        self.last_status = text.to_string();
        let kind = if is_problem(text) { "error" } else { "status" };
        self.event(now, kind, text);
    }

    /// The window as text, read when Send Feedback opens (before its sheet covers it).
    pub fn keep_layout(&mut self, now: i64, lines: Vec<String>) { self.layout = Some((now, lines)); }

    /// Earlier sessions, newest first.
    pub fn earlier(&self) -> Vec<SessionInfo> {
        self.past.iter().rev().map(|s| SessionInfo { id: s.id.clone(), from: s.from, to: s.to }).collect()
    }

    pub fn events(&self) -> &[Ev] { &self.cur.events }

    /// Events logged this session so far, counting those the 3000-line ring has let go: a mark for `events_since`.
    pub fn logged(&self) -> u64 { self.seq }

    /// The events logged after mark `n` (`logged`): those still kept, all of them when the ring let go of some.
    pub fn events_since(&self, n: u64) -> &[Ev] {
        let start = (n.saturating_sub(self.base) as usize).min(self.cur.events.len());
        &self.cur.events[start..]
    }

    /// Writes the sessions to the data folder (this one last). A failure only means they aren't remembered.
    pub fn flush(&mut self, now: i64) {
        self.wrote = now;
        let Some(p) = &self.path else { return };
        let mut all: Vec<&Session> = self.past.iter().collect();
        if !self.cur.events.is_empty() { all.push(&self.cur); }
        let skip = all.len().saturating_sub(MAX_SESSIONS);
        let v = json!({ "sessions": all[skip..].iter().map(|s| session_json(s)).collect::<Vec<_>>() });
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        let tmp = p.with_extension("tmp");
        if serde_json::to_vec(&v).map(|b| std::fs::write(&tmp, b)).is_ok_and(|r| r.is_ok()) { let _ = std::fs::rename(&tmp, p); }
    }

    /// The JSON the api takes as `context`: flags first, then this session's lines, an earlier session if ticked,
    /// the window's layout, and the names table when ticked.
    pub fn bundle(&self, o: &Opts) -> Value {
        let redact = |s: &str| match s.strip_prefix(POPUP) {
            Some(p) if o.names => p.to_string(),
            Some(p) => redact(&without_items(p), &o.known),
            None if o.names => s.to_string(),
            None => redact(s, &o.known),
        };
        let evs = &self.cur.events;
        let flags = flags_of(evs);
        let flagged: Vec<String> = evs.iter().zip(&flags).filter(|(_, f)| !f.is_empty())
            .map(|(e, f)| line(e, f, o.tz_min, &redact)).collect();
        let mut b = Map::new();
        b.insert("v".into(), json!(1));
        b.insert("at".into(), json!(o.now));
        b.insert("tz".into(), json!(o.tz_min));
        b.insert("build".into(), json!(o.build));
        b.insert("env".into(), json!({ "app": "native", "os": std::env::consts::OS, "arch": std::env::consts::ARCH }));
        b.insert("state".into(), Value::Object(o.state.clone()));
        b.insert("flags".into(), json!(cap_head(&flagged, FLAGS_CAP)));
        b.insert("events".into(), json!(compact(evs, &flags, EVENTS_CAP, o.tz_min, &redact)));
        b.insert("fingerprint".into(), json!(fingerprint(evs, &flags, o.state.get("view").and_then(|v| v.as_str()).unwrap_or(""))));
        if let Some(s) = o.earlier.as_ref().and_then(|id| self.past.iter().find(|s| &s.id == id)) {
            let f = flags_of(&s.events);
            b.insert("session".into(), json!({ "from": s.from, "to": s.to, "events": s.events.len(), "lines": compact(&s.events, &f, SESSION_CAP, o.tz_min, &redact) }));
        }
        if let Some((at, lines)) = self.layout.as_ref().filter(|(at, l)| o.now - at < LAYOUT_MS && !l.is_empty()) {
            let lines: Vec<String> = lines.iter().map(|l| redact(l)).collect();
            b.insert("layout".into(), json!({ "at": at, "lines": cap_head(&lines, LAYOUT_CAP) }));
        }
        if o.names {
            b.insert("names".into(), Value::Object(o.known.iter().map(|(i, n)| (i.clone(), json!(n))).collect()));
        }
        Value::Object(b)
    }
}

fn session_json(s: &Session) -> Value {
    json!({ "id": s.id, "from": s.from, "to": s.to, "events": s.events.iter().map(|e| json!([e.t, e.k, e.d])).collect::<Vec<_>>() })
}

fn read_sessions(path: &PathBuf) -> Vec<Session> {
    let Some(v) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return vec![] };
    v.get("sessions").and_then(|s| s.as_array()).map(|a| a.iter().filter_map(|s| {
        let events = s.get("events")?.as_array()?.iter().filter_map(|e| {
            let e = e.as_array()?;
            Some(Ev { t: e.first()?.as_i64()?, k: e.get(1)?.as_str()?.into(), d: e.get(2)?.as_str()?.into() })
        }).collect();
        Some(Session { id: s.get("id")?.as_str()?.into(), from: s.get("from")?.as_i64()?, to: s.get("to")?.as_i64()?, events })
    }).collect()).unwrap_or_default()
}

/// A status line that says something went wrong.
pub fn is_problem(text: &str) -> bool {
    let t = text.to_lowercase();
    ["couldn't", "can't", "cannot", "failed", "no app", "not sent", "error", "refused", "stopped working", "isn't connected", "isn't answering", "didn't start"].iter().any(|w| t.contains(w))
}

/// Names swapped for their ids, longest first so "Bass 2" goes before "Bass".
/// Marks a pop-up's line on its way to the redact pass (`line`).
const POPUP: &str = "\u{1}popup:";

/// A pop-up's line without its rows' words: `popup_text` puts them last, and only when it counts rows.
fn without_items(d: &str) -> String {
    // The row count ("12rows") comes before "cut", where it was pressed and the words; a label may come before it.
    let Some(at) = d.split(' ').scan(0, |pos, w| { let p = *pos; *pos += w.len() + 1; Some((p, w)) })
        .find(|(_, w)| w.strip_suffix("rows").is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n > 0)))
        .map(|(p, w)| p + w.len()) else { return d.to_string() };
    // The words are one token, the last: quoted (from the first quote after the count) when they have spaces.
    let cut = if d.ends_with('"') { d[at..].find(" \"").map(|i| at + i) } else { d.rfind(' ').filter(|&i| i >= at) };
    cut.map_or_else(|| d.to_string(), |i| d[..i].to_string())
}

pub fn redact(text: &str, known: &[(String, String)]) -> String {
    let mut pairs: Vec<&(String, String)> = known.iter().filter(|(_, n)| n.chars().count() >= 2).collect();
    pairs.sort_by_key(|(_, n)| std::cmp::Reverse(n.chars().count()));
    let mut out = text.to_string();
    for (id, name) in pairs { out = out.replace(name.as_str(), &format!("<{id}>")); }
    out
}

// ---------- lines ----------

/// "13:02:45" in the person's own time.
pub fn clock(t: i64, tz_min: i32) -> String {
    let s = (t / 1000 + tz_min as i64 * 60).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

fn line(e: &Ev, flags: &[&'static str], tz: i32, redact: &dyn Fn(&str) -> String) -> String {
    // A pop-up's rows can be people's own words (presets, projects, files, people): without names only their count goes.
    // The marker tells the redact pass; with names ticked it hands the line back whole.
    let d = if e.k == "popup" { redact(&format!("{POPUP}{}", e.d)) } else { redact(&e.d) };
    let mut s = format!("{} {} {}", clock(e.t, tz), e.k, d);
    for f in flags { s.push_str(" !"); s.push_str(f); }
    s
}

/// Flags per event: `!error` (an error or a status that says something failed), `!off` (a command pressed while it
/// couldn't run), `!retry` (the same command 3 times in 10 s), `!again` (the same key or press did nothing 3 or more
/// times in a row), `!quick-undo` (an Undo within 5 s of the edit it takes back), `!lag` (a key or click took 0.5 s
/// or more to show, a drag stuttered, the window froze 1 s), `!layout` (a layout problem showed).
pub fn flags_of(evs: &[Ev]) -> Vec<Vec<&'static str>> {
    let mut out: Vec<Vec<&'static str>> = vec![vec![]; evs.len()];
    for (i, e) in evs.iter().enumerate() {
        if e.k == "error" { out[i].push("error"); }
        if e.k == "cmd-off" { out[i].push("off"); }
        if e.k == "looks" { out[i].push("layout"); }
        let ms = first_ms(&e.d);
        if (e.k == "lag" && ms >= 500) || e.k == "stutter" || (e.k == "slow" && ms >= 1000) { out[i].push("lag"); }
        if again_count(&e.d) >= 3 { out[i].push("again"); }
        if e.k == "cmd" {
            // A command's name is its line before " → " (what it did comes later and differs).
            let name = |d: &str| d.split(" → ").next().unwrap_or("").to_string();
            let me = name(&e.d);
            let same = evs[..i].iter().rev().take_while(|p| e.t - p.t <= 10_000).filter(|p| p.k == "cmd" && name(&p.d) == me).count();
            if same >= 2 { out[i].push("retry"); }
            if me == "Undo" && evs[..i].iter().rev().take_while(|p| e.t - p.t <= 5_000).any(|p| p.k == "edit") { out[i].push("quick-undo"); }
        }
    }
    out
}

/// Lines with identical neighbors folded ("… ×3 to 13:02:50"), the newest kept when over `cap` characters.
pub fn compact(evs: &[Ev], flags: &[Vec<&'static str>], cap: usize, tz: i32, redact: &dyn Fn(&str) -> String) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    let mut i = 0;
    while i < evs.len() {
        let mut j = i + 1;
        while j < evs.len() && evs[j].k == evs[i].k && evs[j].d == evs[i].d && flags[j] == flags[i] { j += 1; }
        let mut l = line(&evs[i], &flags[i], tz, redact);
        if j - i > 1 { l.push_str(&format!(" ×{} to {}", j - i, clock(evs[j - 1].t, tz))); }
        lines.push(l);
        i = j;
    }
    let (mut total, mut keep) = (0usize, lines.len());
    while keep > 0 && total + lines[keep - 1].len() < cap { total += lines[keep - 1].len() + 1; keep -= 1; }
    let mut out: Vec<String> = Vec::new();
    if keep > 0 { out.push(format!("… {keep} earlier lines left out")); }
    out.extend(lines.drain(keep..));
    out
}

/// The first lines that fit in `cap` characters.
fn cap_head(lines: &[String], cap: usize) -> Vec<String> {
    let mut total = 0;
    lines.iter().take_while(|l| { total += l.len() + 1; total <= cap }).cloned().collect()
}

/// FNV-1a as 8 lowercase hex digits (the web's `hash`).
pub fn hash(s: &str) -> String {
    let mut h: u32 = 0x811c9dc5;
    for u in s.encode_utf16() { h ^= u as u32; h = h.wrapping_mul(0x01000193); }
    format!("{h:08x}")
}

/// The same problem, the same hash: the newest flagged event's kind, what and flag, and the view. "" when nothing
/// is flagged (a wish, not a problem).
pub fn fingerprint(evs: &[Ev], flags: &[Vec<&'static str>], view: &str) -> String {
    for want in ["error", "off", "retry", "again", "quick-undo", "lag", "layout"] {
        if let Some(i) = (0..evs.len()).rev().find(|&i| flags[i].contains(&want)) {
            // The first two words only: a status line's numbers and names change from one report to the next.
            let what: String = evs[i].d.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
            return hash(&format!("{}|{}|{}|{}", evs[i].k, what, want, view));
        }
    }
    String::new()
}

/// The first "NNNms" word of a line (a lag's or a freeze's length), 0 when none.
fn first_ms(d: &str) -> i64 {
    d.split_whitespace().find_map(|w| w.strip_suffix("ms").and_then(|n| n.parse::<i64>().ok())).unwrap_or(0)
}

/// N of "nothing changed, N times in a row" (0 when the line doesn't say it).
fn again_count(d: &str) -> u32 {
    let Some(i) = d.find("nothing changed, ") else { return 0 };
    d[i + 17..].split(' ').next().and_then(|n| n.parse().ok()).filter(|_| d[i..].contains(" times in a row")).unwrap_or(0)
}

fn cut(s: &str, n: usize) -> String { s.chars().take(n).collect() }

// ---------- the glance and the senses' lines ----------

/// What differs between two glances, as "track t2→t3" (a value that came or went shows as "none"); at most `max`,
/// then "+N more" (trace.ts `changes`).
pub fn changes(before: &Glance, after: &Glance, max: usize) -> Vec<String> {
    let show = |v: Option<&String>, other: Option<&String>| match v {
        // Two long values alike in their first 48 characters add a short hash of the whole, so the change still shows.
        Some(v) if !v.is_empty() => if v.chars().count() > 48 && other.is_some_and(|o| cut(o, 48) == cut(v, 48)) {
            format!("{}…#{}", cut(v, 48), &names_hash([v.as_str()])[..4])
        } else { cut(v, 48) },
        _ => "none".to_string(),
    };
    let get = |g: &Glance, k: &str| g.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
    let mut keys: Vec<&String> = before.iter().map(|(k, _)| k).collect();
    for (k, _) in after { if !keys.contains(&k) { keys.push(k); } }
    let mut out = vec![];
    for k in keys {
        let (x, y) = (get(before, k), get(after, k));
        let (a, b) = (show(x.as_ref(), y.as_ref()), show(y.as_ref(), x.as_ref()));
        if x.filter(|v| !v.is_empty()) != y.filter(|v| !v.is_empty()) { out.push(format!("{k} {a}→{b}")); }
    }
    if out.len() > max { let n = out.len() - max; out.truncate(max); out.push(format!("+{n} more")); }
    out
}

/// Ids as a glance value: "c1,c2,c3 +4", or "" for none.
pub fn some_ids(ids: &[String]) -> String {
    // Over 3, a hash of all of them, so another set of the same size still reads as a change.
    if ids.len() > 3 { format!("{} +{} #{}", ids[..3].join(","), ids.len() - 3, &names_hash(ids.iter().map(String::as_str))[..4]) } else { ids.join(",") }
}

/// A track's fader, pan and mute as a glance value: "-3.5dB L20 M" (main.tsx `mixGlance`).
pub fn mix_word(volume_db: f64, pan: f64, mute: bool) -> String {
    let p = (pan * 100.0).round() as i64;
    let side = if p == 0 { "C".to_string() } else if p < 0 { format!("L{}", -p) } else { format!("R{p}") };
    format!("{}dB {side}{}", (volume_db * 10.0).round() / 10.0, if mute { " M" } else { "" })
}

/// The tracks' names as one short hash, so a rename shows without the name (main.tsx `trackNames`).
pub fn names_hash<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let mut h: u32 = 0x811c9dc5;
    for n in names { for u in n.encode_utf16() { h = (h ^ u as u32).wrapping_mul(0x01000193); } }
    format!("{h:08x}")
}

/// A value as the web's lines write it: quoted when empty or with spaces or quotes in it.
pub fn word(v: &str) -> String {
    if v.is_empty() || v.chars().any(|c| c.is_whitespace() || c == '"') { serde_json::to_string(v).unwrap_or_default() } else { v.to_string() }
}

/// A key or click that took `ms` (200 or more) to show anything: "\"keydown cmd-e\" 640ms 580ms-run 60ms-paint Split"
/// (trace.ts `lag`: on, ms, run, paint, in; GPUI can't tell the wait before the handler, so there is no wait).
pub fn lag_text(on: &str, ms: i64, run: i64, paint: i64, cause: &str) -> String {
    let mut s = format!("{} {ms}ms {run}ms-run {paint}ms-paint", word(on));
    if !cause.is_empty() { s.push(' '); s.push_str(&word(cause)); }
    s
}

/// A drag where `n` frames took over 50 ms: "#timeline 8frames 2.1s 120ms-worst".
pub fn stutter_text(on: &str, n: u32, secs: f64, worst: i64, cause: &str) -> String {
    let mut s = format!("{} {n}frames {}s {worst}ms-worst", word(on), (secs * 10.0).round() / 10.0);
    if !cause.is_empty() { s.push(' '); s.push_str(&word(cause)); }
    s
}

/// A pop-up as it opened (trace.ts `popup`: role, label, y-press, y-top, h, win, rows, cut, on, items).
#[derive(Clone, Debug, Default)]
pub struct Popup {
    pub role: String,
    pub label: String,
    pub at: Option<i64>,
    pub top: Option<i64>,
    pub h: Option<i64>,
    pub win: Option<i64>,
    pub rows: usize,
    pub cut: bool,
    pub on: String,
    pub items: Vec<String>,
}

pub fn popup_text(p: &Popup) -> String {
    let mut out = vec![word(&p.role)];
    if !p.label.is_empty() { out.push(word(&p.label)); }
    if let Some(v) = p.at { out.push(format!("{v}y-press")); }
    if let Some(v) = p.top { out.push(format!("{v}y-top")); }
    if let Some(v) = p.h { out.push(format!("{v}h")); }
    if let Some(v) = p.win { out.push(format!("{v}win")); }
    if p.rows > 0 { out.push(format!("{}rows", p.rows)); }
    if p.cut { out.push("cut".into()); }
    if !p.on.is_empty() { out.push(word(&p.on)); }
    if !p.items.is_empty() {
        let items: Vec<String> = p.items.iter().take(30).map(|i| cut(i, 32)).collect();
        out.push(word(&cut(&items.join(" | "), 500)));
    }
    out.join(" ")
}

/// A wheel or swipe over a part of the window: "#browser 240px-wheel with Shift" (trace.ts `scroll`: on, dy, with;
/// how far the list moved isn't known here).
pub fn scroll_text(on: &str, dy: i64, with: &str) -> String {
    let mut s = format!("{} {dy}px-wheel", word(on));
    if !with.is_empty() { s.push_str(&format!(" with {with}")); }
    s
}

/// A part of the window as drawn: its name ("#timeline") and box in window px.
#[derive(Clone, Debug, PartialEq)]
pub struct Region { pub name: String, pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub min_w: f32, pub min_h: f32 }

impl Region {
    pub fn text(&self) -> String { format!("{} {:.0},{:.0} {:.0}x{:.0}", self.name, self.x, self.y, self.w, self.h) }
    pub fn contains(&self, x: f32, y: f32) -> bool { x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h }
}

/// The innermost part of the window at a point (the last one drawn there).
pub fn region_at(regions: &[Region], x: f32, y: f32) -> Option<&Region> { regions.iter().rev().find(|r| r.contains(x, y)) }

/// What looks wrong in the window's parts (browser.ts layoutLines' words): "outside" (past the window's edge),
/// "squeezed" (given less room than it needs to show anything).
pub fn layout_problems(win_w: f32, win_h: f32, regions: &[Region]) -> Vec<String> {
    let mut out = vec![];
    for r in regions {
        if r.w <= 0.0 || r.h <= 0.0 { continue; }
        let over = [(r.x + r.w - win_w, "right"), (r.y + r.h - win_h, "bottom"), (-r.x, "left"), (-r.y, "top")];
        if let Some((by, edge)) = over.iter().copied().filter(|(by, _)| *by > 1.0).max_by(|a, b| a.0.total_cmp(&b.0)) {
            out.push(format!("outside {}: past the {edge} edge by {by:.0}px", r.text()));
        }
        if r.h < r.min_h || r.w < r.min_w {
            let (got, want, side) = if r.h < r.min_h { (r.h, r.min_h, "high") } else { (r.w, r.min_w, "wide") };
            out.push(format!("squeezed {}: {got:.0}px {side} of the {want:.0}px it needs", r.text()));
        }
    }
    out
}

// ---------- the app's trace ----------

static GLOBAL: OnceLock<Mutex<Trace>> = OnceLock::new();

pub fn now_ms() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) }

/// Minutes east of UTC now (0 where the system can't say).
pub fn tz_minutes() -> i32 {
    #[cfg(unix)]
    {
        let t = (now_ms() / 1000) as libc::time_t;
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&t, &mut tm) }.is_null() { return (tm.tm_gmtoff / 60) as i32; }
    }
    0
}

/// The app's trace, kept in the data folder from `start` on; before that (tests) it lives in memory only.
pub fn global() -> &'static Mutex<Trace> { GLOBAL.get_or_init(|| Mutex::new(Trace::memory(now_ms()))) }

/// Opens the trace on the data folder's file: the last sessions are there to include, this one begins.
pub fn start(data_dir: &std::path::Path) {
    let t = Trace::open(data_dir.join("feedback-trace.json"), now_ms());
    match GLOBAL.set(Mutex::new(t)) {
        Ok(()) => {}
        Err(m) => { *global().lock().unwrap() = m.into_inner().unwrap(); }
    }
}

/// Something happened (a kind and what, ids and the app's words).
pub fn log(kind: &str, d: impl Into<String>) {
    if let Ok(mut t) = global().lock() { t.event(now_ms(), kind, d); }
}

/// Something that happened at `t` (a wheel gesture said when it ended, from when it began).
pub fn log_at(t: i64, kind: &str, d: impl Into<String>) {
    if let Ok(mut tr) = global().lock() { tr.event(t, kind, d); }
}

pub fn status(text: &str) {
    if let Ok(mut t) = global().lock() { t.status(now_ms(), text); }
}

/// Where the last press went down: when, the window's y, and the part of the window ("#browser"). Kit controls name
/// their part with it, and a pop-up says where the press that opened it was.
#[derive(Clone, Debug, Default)]
pub struct Pointer { pub at: i64, pub x: f32, pub y: f32, pub on: String }
static POINTER: Mutex<Option<Pointer>> = Mutex::new(None);

pub fn set_pointer(p: Pointer) { if let Ok(mut g) = POINTER.lock() { *g = Some(p); } }
pub fn pointer() -> Option<Pointer> { POINTER.lock().ok().and_then(|g| g.clone()) }

/// A press on a named control (a kit button, toggle or checkbox): its id, then the part of the window it is in.
pub fn press(what: &str) {
    let on = pointer().filter(|p| now_ms() - p.at < 3000).map(|p| p.on).unwrap_or_default();
    log("press", if on.is_empty() { what.to_string() } else { format!("{what} {on}") });
}

/// A pop-up opened.
pub fn popup(p: &Popup) { log("popup", popup_text(p)); }

pub fn flush() {
    if let Ok(mut t) = global().lock() { t.flush(now_ms()); }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000_000;

    fn known() -> Vec<(String, String)> { vec![("t1".into(), "Lead Vocal".into()), ("t2".into(), "Lead".into()), ("p".into(), "Night Drive".into())] }

    #[test]
    fn clock_times_follow_the_zone() {
        assert_eq!(clock(0, 0), "00:00:00");
        assert_eq!(clock(3_661_000, 0), "01:01:01");
        assert_eq!(clock(0, 90), "01:30:00");
        assert_eq!(clock(0, -60), "23:00:00");
    }

    #[test]
    fn lengths_in_words() {
        assert_eq!(length_text(30_000), "30 s");
        assert_eq!(length_text(12 * 60_000), "12 min");
        assert_eq!(length_text(125 * 60_000), "2 h 5 min");
        assert_eq!(length_text(2 * 3600_000), "2 h");
    }

    #[test]
    fn names_become_ids_longest_first() {
        assert_eq!(redact("Muted Lead Vocal in Night Drive", &known()), "Muted <t1> in <p>");
        assert_eq!(redact("Lead is loud", &known()), "<t2> is loud");
        assert_eq!(redact("nothing here", &known()), "nothing here");
    }

    #[test]
    fn names_go_only_when_ticked() {
        let mut t = Trace::memory(T0);
        t.event(T0, "status", "Couldn't add Lead Vocal.wav");
        let mut o = Opts { known: known(), now: T0 + 1000, ..Default::default() };
        let plain = t.bundle(&o).to_string();
        assert!(!plain.contains("Lead Vocal"), "{plain}");
        assert!(plain.contains("<t1>.wav"));
        assert!(t.bundle(&o).get("names").is_none());
        o.names = true;
        let named = t.bundle(&o);
        assert!(named.to_string().contains("Lead Vocal.wav"));
        assert_eq!(named["names"]["t1"], "Lead Vocal");
    }

    /// A pop-up's rows can be people's own words (presets, projects, files): without names only how many go.
    #[test]
    fn popup_rows_go_only_with_names() {
        let mut t = Trace::memory(T0);
        let p = |items: &[&str], label: &str| popup_text(&Popup { role: "menu".into(), label: label.into(), at: Some(300), rows: items.len(),
            on: "#detail".into(), items: items.iter().map(|s| s.to_string()).collect(), ..Default::default() });
        t.event(T0, "popup", p(&["Humble Rhodes", "My Pad"], ""));
        t.event(T0 + 1, "popup", p(&["Secret"], "Presets \"mine\""));
        t.event(T0 + 2, "popup", p(&[], ""));
        let o = Opts { known: known(), now: T0 + 1000, ..Default::default() };
        let ev = t.bundle(&o)["events"].clone();
        let ev: Vec<&str> = ev.as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert!(ev[0].ends_with("popup menu 300y-press 2rows #detail"), "{ev:?}");
        assert!(ev[1].ends_with("1rows #detail") && !ev[1].contains("Secret"), "{ev:?}");
        assert!(ev[2].ends_with("popup menu 300y-press #detail"), "{ev:?}");
        let named = t.bundle(&Opts { names: true, ..o }).to_string();
        assert!(named.contains("Humble Rhodes | My Pad") && named.contains("Secret"), "{named}");
    }

    #[test]
    fn a_status_is_logged_once_and_a_failure_is_an_error() {
        let mut t = Trace::memory(T0);
        t.status(T0, "Quantized 4 hits");
        t.status(T0 + 10, "Quantized 4 hits");
        t.status(T0 + 20, "Couldn't add 1 file: no such file");
        t.status(T0 + 30, "");
        assert_eq!(t.events().iter().map(|e| e.k.as_str()).collect::<Vec<_>>(), ["status", "error"]);
        let b = t.bundle(&Opts { now: T0 + 40, ..Default::default() });
        assert_eq!(b["flags"].as_array().unwrap().len(), 1);
        assert!(b["flags"][0].as_str().unwrap().ends_with("!error"));
        let f = b["fingerprint"].as_str().unwrap();
        assert!(f.len() == 8 && f.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{f}");
    }

    #[test]
    fn a_wish_has_no_fingerprint_and_the_same_problem_the_same_one() {
        let mut t = Trace::memory(T0);
        t.event(T0, "cmd", "Split");
        assert_eq!(t.bundle(&Opts { now: T0, ..Default::default() })["fingerprint"], "");
        let mut a = Trace::memory(T0);
        let mut b = Trace::memory(T0 + 99);
        a.status(T0, "Couldn't add 3 files: nope");
        b.status(T0 + 99, "Couldn't add 7 files: nope");
        let fp = |t: &Trace| t.bundle(&Opts { now: T0 + 200, ..Default::default() })["fingerprint"].clone();
        assert_eq!(fp(&a), fp(&b));
    }

    #[test]
    fn the_same_line_in_a_row_is_one_line_and_three_commands_are_a_retry() {
        let mut t = Trace::memory(T0);
        for i in 0..3 { t.event(T0 + i * 1000, "cmd", "Split"); }
        let b = t.bundle(&Opts { now: T0 + 5000, tz_min: 0, ..Default::default() });
        let ev = b["events"].as_array().unwrap();
        assert_eq!(ev.len(), 2, "the third carries !retry, so it doesn't fold with the first two");
        assert!(ev[1].as_str().unwrap().ends_with("!retry"));
        assert!(ev[0].as_str().unwrap().contains("×2"));
    }

    #[test]
    fn an_undo_right_after_an_edit_is_a_quick_undo() {
        let mut t = Trace::memory(T0);
        t.event(T0, "edit", "Split");
        t.event(T0 + 2000, "cmd", "Undo");
        let b = t.bundle(&Opts { now: T0 + 3000, ..Default::default() });
        assert!(b["flags"][0].as_str().unwrap().contains("!quick-undo"));
        // What the Undo did comes after its name and keeps the flag; so does a retry whose outcomes differ.
        let mut t = Trace::memory(T0);
        t.event(T0, "edit", "Split");
        t.begin(T0 + 1000, g(&[("clips", "c2")]), false);
        t.event(T0 + 1001, "cmd", "Undo");
        t.finish(T0 + 1400, g(&[("clips", "c1")]));
        for i in 0..2 { t.event(T0 + 2000 + i, "cmd", format!("Undo → clips c{i}→c9")); }
        let f = flags_of(t.events());
        assert!(f[1].contains(&"quick-undo"), "{f:?}");
        assert!(f[3].contains(&"retry"), "{f:?}");
    }

    #[test]
    fn long_traces_keep_the_newest_lines() {
        let mut t = Trace::memory(T0);
        for i in 0..5000 { t.event(T0 + i, "key", format!("cmd-{}", i)); }
        assert_eq!(t.events().len(), MAX_EVENTS);
        let b = t.bundle(&Opts { now: T0 + 6000, ..Default::default() });
        let ev = b["events"].as_array().unwrap();
        assert!(ev[0].as_str().unwrap().contains("earlier lines left out"));
        assert!(ev.last().unwrap().as_str().unwrap().ends_with("cmd-4999"));
        assert!(b.to_string().len() < 192 * 1024);
    }

    #[test]
    fn sessions_are_kept_seven_days_in_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("feedback-trace.json");
        let mut a = Trace::open(p.clone(), T0);
        a.event(T0, "cmd", "Split");
        a.event(T0 + 60_000, "cmd", "Undo");
        a.flush(T0 + 60_000);
        // The next launch: the last session is there to include, a new one begins.
        let mut b = Trace::open(p.clone(), T0 + 3_600_000);
        let earlier = b.earlier();
        assert_eq!(earlier.len(), 1);
        assert_eq!(earlier[0].length(), "1 min");
        b.event(T0 + 3_600_000, "cmd", "Export…");
        b.flush(T0 + 3_600_000);
        let o = Opts { earlier: Some(earlier[0].id.clone()), now: T0 + 3_700_000, ..Default::default() };
        let v = b.bundle(&o);
        assert_eq!(v["session"]["events"], 2);
        assert!(v["session"]["lines"][0].as_str().unwrap().contains("cmd Split"));
        assert!(v["events"][0].as_str().unwrap().contains("Export…"));
        // Eight days on, it is gone.
        let c = Trace::open(p, T0 + 8 * 24 * 3600 * 1000);
        assert!(c.earlier().is_empty());
    }

    #[test]
    fn the_layout_goes_only_when_fresh() {
        let mut t = Trace::memory(T0);
        t.event(T0, "cmd", "Split");
        t.keep_layout(T0, vec!["window 1512x945".into(), "panel Browser 240 px".into()]);
        assert_eq!(t.bundle(&Opts { now: T0 + 1000, ..Default::default() })["layout"]["lines"][1], "panel Browser 240 px");
        assert!(t.bundle(&Opts { now: T0 + 3_600_000, ..Default::default() }).get("layout").is_none());
    }

    #[test]
    fn the_bundle_is_an_object_the_api_takes() {
        let mut t = Trace::memory(T0);
        t.event(T0, "sheet", "Share");
        let mut state = Map::new();
        state.insert("view".into(), json!("arrangement"));
        let v = t.bundle(&Opts { now: T0, build: "0.1.0".into(), state, ..Default::default() });
        for k in ["v", "at", "tz", "build", "env", "state", "flags", "events", "fingerprint"] { assert!(v.get(k).is_some(), "{k}"); }
        assert_eq!(v["env"]["app"], "native");
    }

    fn g(pairs: &[(&str, &str)]) -> Glance { pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }

    #[test]
    fn changes_say_what_moved() {
        let a = g(&[("clips", "c1"), ("view", "arrangement"), ("insert", "")]);
        let b = g(&[("clips", "c2"), ("view", "arrangement"), ("insert", "3.1.1 on t2"), ("slot", "t1/s1")]);
        assert_eq!(changes(&a, &b, 6), ["clips c1→c2", "insert none→3.1.1 on t2", "slot none→t1/s1"]);
        assert_eq!(changes(&a, &b, 1), ["clips c1→c2", "+2 more"]);
        assert!(changes(&a, &a, 6).is_empty());
    }

    #[test]
    fn glance_values() {
        assert_eq!(some_ids(&["a".into(), "b".into()]), "a,b");
        let five = some_ids(&["a".into(), "b".into(), "c".into(), "d".into(), "e".into()]);
        assert!(five.starts_with("a,b,c +2 #"), "{five}");
        assert_ne!(five, some_ids(&["a".into(), "b".into(), "c".into(), "d".into(), "f".into()]));
        // Long values alike at the start still show a change.
        let long = |end: &str| vec![("clips".to_string(), format!("{}{end}", "x".repeat(60)))];
        let c = changes(&long("1"), &long("2"), 6);
        assert_eq!(c.len(), 1);
        assert!(c[0].contains("…#"), "{c:?}");
        assert_eq!(mix_word(-3.54, -0.2, true), "-3.5dB L20 M");
        assert_eq!(mix_word(0.0, 0.0, false), "0dB C");
        assert_eq!(mix_word(1.0, 0.35, false), "1dB R35");
        assert_ne!(names_hash(["Bass", "Drums"]), names_hash(["Bass", "Drum"]));
        assert_eq!(names_hash(["Bass"]).len(), 8);
    }

    #[test]
    fn a_key_line_says_what_it_did() {
        let mut t = Trace::memory(T0);
        let id = t.begin(T0, g(&[("clips", "c1"), ("edits", "4")]), false);
        t.event(T0 + 5, "cmd", "SelectNextClip");
        assert_eq!(t.probe_wants(id, T0 + 100), Want::Wait);
        assert_eq!(t.probe_wants(id, T0 + 400), Want::Finish);
        t.finish(T0 + 400, g(&[("clips", "c2"), ("edits", "4")]));
        assert_eq!(t.events()[0].d, "SelectNextClip → clips c1→c2");
        assert_eq!(t.probe_wants(id, T0 + 500), Want::Gone);
    }

    #[test]
    fn what_opened_is_said_and_an_edit_alone_is_not_news() {
        let mut t = Trace::memory(T0);
        t.begin(T0, g(&[("edits", "1")]), false);
        t.event(T0 + 1, "cmd", "Export");
        t.event(T0 + 2, "sheet", "Export");
        t.finish(T0 + 400, g(&[("edits", "1")]));
        assert_eq!(t.events()[0].d, "Export → sheet Export opened");
        // Said once when the glance says it too.
        t.begin(T0 + 500, g(&[("sheet", "")]), false);
        t.event(T0 + 501, "cmd", "Share");
        t.event(T0 + 502, "sheet", "Share");
        t.finish(T0 + 900, g(&[("sheet", "Share")]));
        assert_eq!(t.events()[2].d, "Share → sheet none→Share");
        // A command that wrote and changed nothing else: no arrow (its edit line says it).
        t.begin(T0 + 1000, g(&[("edits", "1")]), false);
        t.event(T0 + 1001, "cmd", "Split");
        t.event(T0 + 1002, "edit", "Split");
        t.finish(T0 + 1400, g(&[("edits", "2")]));
        assert_eq!(t.events()[4].d, "Split");
    }

    #[test]
    fn nothing_changed_three_times_is_again() {
        let mut t = Trace::memory(T0);
        for i in 0..3 {
            let at = T0 + i * 1000;
            t.begin(at, g(&[("clips", "c1")]), false);
            t.event(at + 1, "key", "cmd-right");
            t.finish(at + 400, g(&[("clips", "c1")]));
        }
        let d: Vec<&str> = t.events().iter().map(|e| e.d.as_str()).collect();
        assert_eq!(d, ["cmd-right → nothing changed", "cmd-right → nothing changed, 2 times in a row", "cmd-right → nothing changed, 3 times in a row"]);
        let f = flags_of(t.events());
        assert!(f[2].contains(&"again") && !f[1].contains(&"again"));
        let b = t.bundle(&Opts { now: T0 + 5000, ..Default::default() });
        assert!(b["flags"][0].as_str().unwrap().ends_with("!again"));
        assert_ne!(b["fingerprint"], "");
    }

    #[test]
    fn a_probe_with_no_line_is_dropped_and_typing_leaves_nothing() {
        let mut t = Trace::memory(T0);
        let id = t.begin(T0, g(&[]), false);
        assert_eq!(t.probe_wants(id, T0 + 500), Want::Wait);
        assert_eq!(t.probe_wants(id, T0 + 4000), Want::Gone, "a key that logged nothing (typing) is let go");
        let id = t.begin(T0, g(&[]), true);
        assert!(!t.probe_took());
        assert_eq!(t.probe_wants(id, T0 + 61_000), Want::Gone);
        assert!(t.events().is_empty());
        // A drag's edit a while after its press is still its line.
        let id = t.begin(T0, g(&[("at", "t1 1.1.1")]), true);
        t.event(T0 + 20_000, "edit", "Move Clips");
        assert!(t.probe_took());
        assert_eq!(t.probe_wants(id, T0 + 20_400), Want::Finish);
        t.finish(T0 + 20_400, g(&[("at", "t2 3.1.1")]));
        assert_eq!(t.events()[0].d, "Move Clips → at t1 1.1.1→t2 3.1.1");
    }

    #[test]
    fn the_next_key_ends_the_one_before() {
        let mut t = Trace::memory(T0);
        t.begin(T0, g(&[("view", "arrangement")]), false);
        t.event(T0 + 1, "cmd", "ToggleSessionView");
        t.begin(T0 + 100, g(&[("view", "session")]), false);
        assert_eq!(t.events()[0].d, "ToggleSessionView → view arrangement→session");
    }

    #[test]
    fn senses_lines_have_the_webs_shapes_and_flags() {
        assert_eq!(lag_text("keydown cmd-e", 640, 580, 60, "Split"), "\"keydown cmd-e\" 640ms 580ms-run 60ms-paint Split");
        assert_eq!(stutter_text("#timeline", 8, 2.14, 120, ""), "#timeline 8frames 2.1s 120ms-worst");
        assert_eq!(scroll_text("#browser", 240, "Shift"), "#browser 240px-wheel with Shift");
        let p = Popup { role: "menu".into(), at: Some(140), top: Some(160), h: Some(220), win: Some(945), rows: 2, cut: true, on: "#toolbar".into(), items: vec!["1/4".into(), "1/8 Triplet".into()], ..Default::default() };
        assert_eq!(popup_text(&p), "menu 140y-press 160y-top 220h 945win 2rows cut #toolbar \"1/4 | 1/8 Triplet\"");
        let mut t = Trace::memory(T0);
        t.event(T0, "lag", lag_text("click #timeline", 300, 280, 20, ""));
        t.event(T0, "lag", lag_text("click #timeline", 700, 680, 20, ""));
        t.event(T0, "slow", "1200ms");
        t.event(T0, "stutter", stutter_text("#timeline", 4, 1.0, 90, ""));
        t.event(T0, "cmd-off", "Split");
        let f = flags_of(t.events());
        assert!(f[0].is_empty());
        assert_eq!(f[1], ["lag"]);
        assert_eq!(f[2], ["lag"]);
        assert_eq!(f[3], ["lag"]);
        assert_eq!(f[4], ["off"]);
    }

    #[test]
    fn layout_problems_show_once_when_due() {
        let r = |n: &str, x: f32, y: f32, w: f32, h: f32| Region { name: n.into(), x, y, w, h, min_w: 0.0, min_h: 0.0 };
        let mut tl = r("#timeline", 280.0, 52.0, 600.0, 30.0);
        tl.min_h = 96.0;
        let regions = vec![r("#toolbar", 0.0, 0.0, 1200.0, 52.0), tl, r("#sheet", 360.0, 64.0, 480.0, 900.0)];
        let p = layout_problems(1200.0, 800.0, &regions);
        assert_eq!(p, ["squeezed #timeline 280,52 600x30: 30px high of the 96px it needs", "outside #sheet 360,64 480x900: past the bottom edge by 164px"]);
        assert_eq!(region_at(&regions, 400.0, 100.0).map(|r| r.name.as_str()), Some("#sheet"));
        assert_eq!(region_at(&regions, 10.0, 10.0).map(|r| r.name.as_str()), Some("#toolbar"));
        let mut t = Trace::memory(T0);
        assert!(t.looks_due(T0, false) && !t.looks_due(T0, true));
        t.looks(T0, &p);
        assert!(!t.looks_due(T0 + 1000, false));
        t.looks(T0 + 5000, &p);
        assert_eq!(t.events().len(), 2, "each problem once");
        assert_eq!(flags_of(t.events())[0], ["layout"]);
        // Over 3 new in one check: the rest wait for the next check.
        let many: Vec<String> = (0..5).map(|i| format!("cut-off #x{i}")).collect();
        t.looks(T0 + 10_000, &many);
        t.looks(T0 + 15_000, &many);
        assert_eq!(t.events().len(), 7, "3 then the other 2");
    }

    #[test]
    fn the_engine_lines_count_as_problems() {
        assert!(is_problem("The audio engine isn't answering: closed"));
        assert!(is_problem("Export needs the audio engine, which didn't start."));
        assert!(!is_problem("Saved"));
    }

    /// A mark taken before the ring lets go of old lines still finds the lines after it (shots' `trace:` step).
    #[test]
    fn a_mark_survives_the_ring_letting_go() {
        let mut t = Trace::memory(0);
        for i in 0..10 { t.event(i, "cmd", format!("A{i}")); }
        let mark = t.logged();
        for i in 0..5 { t.event(100 + i, "cmd", format!("B{i}")); }
        assert_eq!(t.events_since(mark).iter().map(|e| e.d.as_str()).collect::<Vec<_>>(), ["B0", "B1", "B2", "B3", "B4"]);
        // Past 3000: the start is gone, so all that's kept comes back, the newest last.
        for i in 0..3500 { t.event(200 + i, "cmd", format!("C{i}")); }
        let since = t.events_since(mark);
        assert_eq!(since.len(), MAX_EVENTS);
        assert_eq!(since.last().unwrap().d, "C3499");
        // A mark taken after the ring turned is exact again.
        let late = t.logged();
        t.event(9999, "cmd", "D");
        assert_eq!(t.events_since(late).iter().map(|e| e.d.as_str()).collect::<Vec<_>>(), ["D"]);
    }
}
