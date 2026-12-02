//! "Muted while Claude works" (web agentHold.ts; Leo 2026-11-30, "when adding new mute it maybe until done"): a track
//! an agent's edit added plays muted, and a plug-in it added to a track that was there plays bypassed, for this person
//! only, until the agent is done. Done is the end of its Ask Agent run for edits asked in a thread, else 10 s without
//! a new run of its. Nothing is written to the project: the engine hears the held copy, as Before / After does.
use std::collections::BTreeMap;

/// A run's commit time and the arrival time differ by the folder read: an edit this much older still counts.
const SLACK_MS: f64 = 30_000.0;
/// An agent that has not saved for this long is done.
pub const BUSY_MS: f64 = 10_000.0;

/// What plays held back: track id and slot ("<track>|<key>") with the agent that's still at it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Held { pub tracks: BTreeMap<String, String>, pub slots: BTreeMap<String, String> }
impl Held {
    pub fn is_empty(&self) -> bool { self.tracks.is_empty() && self.slots.is_empty() }
    /// What changes when the set changes (to redraw and resend only then).
    pub fn key(&self) -> String { format!("{}/{}", self.tracks.keys().cloned().collect::<Vec<_>>().join(","), self.slots.keys().cloned().collect::<Vec<_>>().join(",")) }
    /// The agents holding something back, once each.
    pub fn agents(&self) -> Vec<String> {
        let mut v: Vec<String> = self.tracks.values().chain(self.slots.values()).cloned().collect();
        v.sort();
        v.dedup();
        v
    }
}

/// When each agent last saved and when its current stretch of work began (songMerge.ts agentBusy).
#[derive(Debug, Clone, Default)]
pub struct Busy(BTreeMap<String, (f64, f64)>);
impl Busy {
    /// An agent's run came in at `now`: a stretch begins when the last run was over 10 s ago.
    pub fn note(&mut self, by: &str, now: f64) {
        let since = match self.0.get(by) { Some((since, last)) if now - last <= BUSY_MS => *since, _ => now };
        self.0.insert(by.to_string(), (since, now));
    }
    /// When its stretch of work began while its last run is under 10 s old, else None.
    pub fn since(&self, by: &str, now: f64) -> Option<f64> {
        self.0.get(by).filter(|(_, last)| now - last <= BUSY_MS).map(|(since, _)| *since)
    }
}

/// One open agent edit and what it added.
#[derive(Debug, Clone)]
pub struct Cand { pub by: String, pub at: f64, pub thread: Option<String>, pub tracks: Vec<String>, pub slots: Vec<String> }

/// What is held now. `working`: an Ask Agent run is going in this thread; `asked`: the thread was asked from here.
pub fn held(c: &[Cand], working: &dyn Fn(&str) -> bool, asked: &dyn Fn(&str) -> bool, busy: &Busy, now: f64, has_slot: &dyn Fn(&str) -> bool, has_track: &dyn Fn(&str) -> bool) -> Held {
    let mut h = Held::default();
    for e in c {
        let asked_here = e.thread.as_deref().is_some_and(|t| working(t) || asked(t));
        let since = if asked_here { if working(e.thread.as_deref().unwrap()) { Some(0.0) } else { None } } else { busy.since(&e.by, now) };
        let Some(since) = since else { continue };
        if e.at > 0.0 && e.at < since - SLACK_MS { continue; }
        for t in &e.tracks { if has_track(t) { h.tracks.insert(t.clone(), e.by.clone()); } }
        for s in &e.slots { if has_slot(s) { h.slots.insert(s.clone(), e.by.clone()); } }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(by: &str, thread: Option<&str>, at: f64) -> Cand {
        Cand { by: by.into(), at, thread: thread.map(str::to_string), tracks: vec!["t9".into()], slots: vec!["t1|k".into()] }
    }
    const YES: &dyn Fn(&str) -> bool = &|_| true;

    #[test]
    fn busy_stretches_start_after_ten_quiet_seconds() {
        let mut b = Busy::default();
        b.note("Claude", 1000.0);
        b.note("Claude", 5000.0);
        assert_eq!(b.since("Claude", 6000.0), Some(1000.0));
        assert_eq!(b.since("Claude", 20_000.0), None, "10 s without a run: done");
        b.note("Claude", 30_000.0);
        assert_eq!(b.since("Claude", 31_000.0), Some(30_000.0));
        assert_eq!(b.since("Other", 31_000.0), None);
    }
    #[test]
    fn a_terminal_agent_holds_new_things_while_its_runs_keep_coming() {
        let mut b = Busy::default();
        b.note("Claude", 100_000.0);
        let c = [cand("Claude", None, 100_000.0)];
        let h = held(&c, &|_| false, &|_| false, &b, 103_000.0, YES, YES);
        assert_eq!(h.tracks.get("t9").map(String::as_str), Some("Claude"));
        assert_eq!(h.slots.len(), 1);
        assert_eq!(h.agents(), ["Claude"]);
        assert!(held(&c, &|_| false, &|_| false, &b, 120_000.0, YES, YES).is_empty(), "done");
    }
    #[test]
    fn an_asked_thread_holds_until_its_run_ends() {
        let b = Busy::default();
        let c = [cand("Claude", Some("th"), 5.0)];
        assert!(!held(&c, &|t| t == "th", &|_| true, &b, 1e9, YES, YES).is_empty(), "the run is going");
        assert!(held(&c, &|_| false, &|_| true, &b, 1e9, YES, YES).is_empty(), "the run ended");
    }
    #[test]
    fn old_edits_and_vanished_things_are_not_held() {
        let mut b = Busy::default();
        b.note("Claude", 100_000.0);
        // Before this stretch began (more than 30 s): not part of it.
        assert!(held(&[cand("Claude", None, 10_000.0)], &|_| false, &|_| false, &b, 101_000.0, YES, YES).is_empty());
        let none: &dyn Fn(&str) -> bool = &|_| false;
        assert!(held(&[cand("Claude", None, 100_000.0)], &|_| false, &|_| false, &b, 101_000.0, none, none).is_empty());
    }
}
