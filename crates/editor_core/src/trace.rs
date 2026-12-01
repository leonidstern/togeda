//! The feedback trace (issue #218, web/src/trace/trace.ts): what the person did in the app, kept as short lines so
//! "Send Feedback" can say what happened before a problem, with no screenshot, no audio and no typed text. The app's
//! own code logs the commands run, keys, presses on named controls, sheets, edits (Undo step names), play and stop,
//! errors and status lines (`event`); a session is kept in the app's data folder for 7 days (`feedback-trace.json`);
//! `bundle` makes the JSON the api takes (`POST /v1/feedback` `context`, services/api/src/feedback.rs).
//!
//! Ids, not names: the app logs ids and its own words; any name a status line or step carries is swapped for its id
//! at bundle time unless "Include names" is ticked (then a `names` table comes along). Nothing leaves before Send.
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
}

fn hex_id(now: i64) -> String { format!("{:x}", now) }

impl Trace {
    /// A trace kept only in memory (tests, no data folder).
    pub fn memory(now: i64) -> Trace {
        Trace { path: None, cur: Session { id: hex_id(now), from: now, to: now, events: vec![] }, past: vec![], last_status: String::new(), layout: None, wrote: 0 }
    }

    /// The last sessions from `path` (older than 7 days dropped), and a new one that begins now.
    pub fn open(path: PathBuf, now: i64) -> Trace {
        let mut t = Trace::memory(now);
        t.past = read_sessions(&path).into_iter().filter(|s| now - s.to < KEEP_MS && !s.events.is_empty()).collect();
        t.path = Some(path);
        t
    }

    pub fn event(&mut self, now: i64, kind: &str, d: impl Into<String>) {
        self.cur.events.push(Ev { t: now, k: kind.into(), d: d.into() });
        if self.cur.events.len() > MAX_EVENTS { let n = self.cur.events.len() - MAX_EVENTS; self.cur.events.drain(..n); }
        self.cur.to = now;
        if now - self.wrote > WRITE_EVERY_MS { self.flush(now); }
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
        let redact = |s: &str| if o.names { s.to_string() } else { redact(s, &o.known) };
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
    ["couldn't", "can't", "cannot", "failed", "no app", "not sent", "error", "refused", "stopped working", "isn't connected"].iter().any(|w| t.contains(w))
}

/// Names swapped for their ids, longest first so "Bass 2" goes before "Bass".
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
    let mut s = format!("{} {} {}", clock(e.t, tz), e.k, redact(&e.d));
    for f in flags { s.push_str(" !"); s.push_str(f); }
    s
}

/// Flags per event: `!error` (an error or a status that says something failed), `!retry` (the same command 3 times
/// in 10 s), `!quick-undo` (an Undo within 5 s of the edit it takes back).
pub fn flags_of(evs: &[Ev]) -> Vec<Vec<&'static str>> {
    let mut out: Vec<Vec<&'static str>> = vec![vec![]; evs.len()];
    for (i, e) in evs.iter().enumerate() {
        if e.k == "error" { out[i].push("error"); }
        if e.k == "cmd" {
            let same = evs[..i].iter().rev().take_while(|p| e.t - p.t <= 10_000).filter(|p| p.k == "cmd" && p.d == e.d).count();
            if same >= 2 { out[i].push("retry"); }
            if e.d == "Undo" && evs[..i].iter().rev().take_while(|p| e.t - p.t <= 5_000).any(|p| p.k == "edit") { out[i].push("quick-undo"); }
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
    for want in ["error", "retry", "quick-undo"] {
        if let Some(i) = (0..evs.len()).rev().find(|&i| flags[i].contains(&want)) {
            // The first two words only: a status line's numbers and names change from one report to the next.
            let what: String = evs[i].d.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
            return hash(&format!("{}|{}|{}|{}", evs[i].k, what, want, view));
        }
    }
    String::new()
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

pub fn status(text: &str) {
    if let Ok(mut t) = global().lock() { t.status(now_ms(), text); }
}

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
}
