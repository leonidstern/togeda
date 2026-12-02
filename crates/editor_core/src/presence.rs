//! Who else is here: the presence this window sends and reads, and Follow (web/src/arrange/ui/ctx.ts `Presence`,
//! main.tsx `sendView`, `setFollowing`, `followStep`).
//!
//! The web shares positions in ticks; the editor works in beats, so every position is converted here and nowhere
//! else. Fields are the web's own, so a browser and this window see each other: `user` and `colorIdx` (the join
//! fills them in), `area`, `play` (the heard playhead in ticks while playing, else null), `view` (the ticks in sight),
//! `sel` (selected clip ids). Throttling: the relay client already sends at most 30 frames a second; on top of that
//! `play` goes about every 200 ms and `view` waits until it has stood 200 ms, as the page does.
//!
//! Follow (Pro Tools' Satellite Link, Leo 2026-10-29): your playhead follows their play, stops and jumps; while they
//! are stopped you see what they see. `Follow::step` says what to do; the window does it. It never touches the
//! engine itself, so the rules test without one.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const PPQ: f64 = project::PPQ;
const GAP: Duration = Duration::from_millis(200);

/// What this window shows of itself, in beats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mine {
    /// The heard playhead while playing.
    pub play: Option<f64>,
    /// The beats in sight.
    pub view: (f64, f64),
    pub sel: Vec<String>,
}

/// Another person in the room, positions in beats.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// The presence key (their Loro peer id).
    pub key: String,
    pub user: String,
    /// Index into the people colors (the track palette), from the relay's join.
    pub color: usize,
    pub play: Option<f64>,
    pub view: Option<(f64, f64)>,
    pub sel: Vec<String>,
}

/// Names of the people met in the room by their Loro peer id, so Undo can say whose newer change it kept.
/// Kept after they leave: an Undo later still names them.
#[derive(Clone, Default)]
pub struct PeerNames(std::sync::Arc<std::sync::Mutex<HashMap<String, String>>>);
impl PeerNames {
    pub fn remember(&self, people: &[Person]) {
        let mut m = self.0.lock().unwrap();
        for p in people { m.insert(p.key.clone(), p.user.clone()); }
    }
    pub fn name(&self, peer: &str) -> Option<String> { self.0.lock().unwrap().get(peer).cloned() }
}

fn ticks(beats: f64) -> i64 { (beats * PPQ).round() as i64 }

/// The others in the room (own entry left out), by name then key. Entries with no content are left out, as the page does.
pub fn people(all: &HashMap<String, Value>, me: &str) -> Vec<Person> {
    let mut v: Vec<Person> = all
        .iter()
        .filter(|(k, p)| k.as_str() != me && p.is_object() && !p.as_object().is_some_and(|o| o.is_empty()))
        .map(|(k, p)| Person {
            key: k.clone(),
            user: p.get("user").and_then(Value::as_str).filter(|u| !u.is_empty()).unwrap_or("Someone").to_string(),
            color: p.get("colorIdx").and_then(Value::as_u64).unwrap_or(0) as usize,
            play: p.get("play").and_then(Value::as_f64).map(|t| t / PPQ),
            view: p.get("view").and_then(Value::as_array).and_then(|a| Some((a.first()?.as_f64()? / PPQ, a.get(1)?.as_f64()? / PPQ))),
            sel: p.get("sel").and_then(Value::as_array).map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default(),
        })
        .collect();
    v.sort_by(|a, b| (a.user.to_lowercase(), &a.key).cmp(&(b.user.to_lowercase(), &b.key)));
    v
}

/// What to send and when: `next` gives the patch for `set_presence`, or nothing when there is nothing new.
#[derive(Default)]
pub struct Outgoing {
    started: bool,
    play: Option<i64>,
    play_at: Option<Instant>,
    view: Option<(i64, i64)>,
    view_due: Option<Instant>,
    /// The view waiting to stand still: a new one restarts the wait.
    pending: Option<(i64, i64)>,
    sel: Vec<String>,
}

impl Outgoing {
    pub fn next(&mut self, mine: &Mine, now: Instant) -> Option<Value> {
        let mut patch = serde_json::Map::new();
        if !self.started {
            self.started = true;
            patch.insert("area".into(), json!("arr"));
            patch.insert("cursor".into(), Value::Null);
            patch.insert("drag".into(), Value::Null);
            patch.insert("sel".into(), json!(mine.sel));
            self.sel = mine.sel.clone();
        } else if mine.sel != self.sel {
            self.sel = mine.sel.clone();
            patch.insert("sel".into(), json!(self.sel));
        }
        // The playhead: about every 200 ms while it moves; stopping says so at once.
        let play = mine.play.map(ticks);
        if play != self.play && (play.is_none() || self.play.is_none() || self.play_at.is_none_or(|t| now.duration_since(t) >= GAP)) {
            self.play = play;
            self.play_at = Some(now);
            patch.insert("play".into(), play.map_or(Value::Null, |t| json!(t)));
        }
        // The view: once it has stood for 200 ms, and always the first time.
        let view = (ticks(mine.view.0), ticks(mine.view.1));
        if self.view != Some(view) {
            if self.pending != Some(view) {
                self.pending = Some(view);
                self.view_due = Some(if self.view.is_none() { now } else { now + GAP });
            }
            if self.view_due.is_some_and(|due| now >= due) {
                self.view = Some(view);
                self.view_due = None;
                self.pending = None;
                patch.insert("view".into(), json!([view.0, view.1]));
            }
        } else {
            self.view_due = None;
            self.pending = None;
        }
        (!patch.is_empty()).then(|| Value::Object(patch))
    }
}

/// What following asks the window to do, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Locate(f64),
    Play,
    Stop,
    /// Show these beats.
    View(f64, f64),
    /// The person left the room: following ends.
    Left,
}

/// Following one person.
#[derive(Clone, Debug)]
pub struct Follow {
    pub key: String,
    pub user: String,
    /// Where they were playing last, to put the playhead where they stopped.
    last: Option<f64>,
    view: Option<(i64, i64)>,
}

impl Follow {
    pub fn new(p: &Person) -> Follow { Follow { key: p.key.clone(), user: p.user.clone(), last: None, view: None } }

    /// One look at the room. `here` says whether this window plays, `at` where its playhead is, and `jump` is how
    /// far apart (beats) the two playheads may drift before it counts as their jump (0.75 s on the page).
    pub fn step(&mut self, room: &[Person], here: bool, at: f64, jump: f64) -> Vec<Act> {
        let Some(p) = room.iter().find(|p| p.key == self.key) else { return vec![Act::Left] };
        let mut out = vec![];
        if let Some(b) = p.play {
            self.view = None; // the view pages with the playhead: their stopped view is new again
            if !here {
                out.push(Act::Locate(b));
                out.push(Act::Play);
            } else if (at - b).abs() > jump {
                out.push(Act::Locate(b));
            }
            self.last = Some(b);
        } else {
            if here { out.push(Act::Stop); }
            if let Some(b) = self.last.take() { out.push(Act::Locate(b)); }
            if let Some((s, e)) = p.view.filter(|v| v.1 > v.0) {
                let k = (ticks(s), ticks(e));
                if self.view != Some(k) {
                    self.view = Some(k);
                    out.push(Act::View(s, e));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sync::fake::FakeRelay;
    use sync::{Credentials, RelayClient, RelayOptions};

    fn person(key: &str, play: Option<f64>, view: Option<(f64, f64)>) -> Person {
        Person { key: key.into(), user: "Ben".into(), color: 2, play, view, sel: vec![] }
    }
    fn t(ms: u64, base: Instant) -> Instant { base + Duration::from_millis(ms) }

    #[test]
    fn the_first_send_says_who_is_where_and_later_ones_only_what_moved() {
        let (mut o, now) = (Outgoing::default(), Instant::now());
        let mut m = Mine { play: None, view: (0.0, 16.0), sel: vec!["c1".into()] };
        let first = o.next(&m, now).unwrap();
        assert_eq!(first["area"], "arr");
        assert_eq!(first["sel"], json!(["c1"]));
        assert_eq!(first["view"], json!([0, 15360]));
        assert!(o.next(&m, t(50, now)).is_none());
        m.sel.clear();
        assert_eq!(o.next(&m, t(60, now)).unwrap(), json!({ "sel": [] }));
    }

    #[test]
    fn the_playhead_goes_every_200_ms_and_stopping_at_once() {
        let (mut o, now) = (Outgoing::default(), Instant::now());
        let mut m = Mine { play: Some(1.0), view: (0.0, 8.0), ..Default::default() };
        assert_eq!(o.next(&m, now).unwrap()["play"], 960);
        m.play = Some(1.1);
        assert!(o.next(&m, t(100, now)).is_none());
        assert_eq!(o.next(&m, t(200, now)).unwrap(), json!({ "play": 1056 }));
        m.play = None;
        assert_eq!(o.next(&m, t(210, now)).unwrap(), json!({ "play": null }));
        m.play = Some(4.0);
        assert_eq!(o.next(&m, t(220, now)).unwrap()["play"], 3840); // starting is not held back
    }

    #[test]
    fn the_view_waits_until_it_stands() {
        let (mut o, now) = (Outgoing::default(), Instant::now());
        let mut m = Mine { view: (0.0, 8.0), ..Default::default() };
        assert!(o.next(&m, now).unwrap().get("view").is_some());
        m.view = (4.0, 12.0);
        assert!(o.next(&m, t(10, now)).is_none());
        assert!(o.next(&m, t(100, now)).is_none());
        assert_eq!(o.next(&m, t(210, now)).unwrap(), json!({ "view": [3840, 11520] }));
    }

    #[test]
    fn people_read_in_beats_without_me() {
        let all: HashMap<String, Value> = [
            ("1".to_string(), json!({ "user": "Anna", "colorIdx": 0 })),
            ("2".to_string(), json!({ "user": "Ben", "colorIdx": 5, "play": 1920, "view": [0, 3840], "sel": ["a"] })),
            ("3".to_string(), json!({})),
        ].into();
        let v = people(&all, "1");
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].user.as_str(), v[0].color, v[0].play, v[0].view), ("Ben", 5, Some(2.0), Some((0.0, 4.0))));
        assert_eq!(v[0].sel, vec!["a"]);
    }

    #[test]
    fn follow_plays_with_them_jumps_with_them_and_stops_where_they_stopped() {
        let mut f = Follow::new(&person("2", None, None));
        // They play: we start there.
        assert_eq!(f.step(&[person("2", Some(8.0), None)], false, 0.0, 1.5), vec![Act::Locate(8.0), Act::Play]);
        // A little drift is fine, a jump is followed.
        assert!(f.step(&[person("2", Some(9.0), None)], true, 8.5, 1.5).is_empty());
        assert_eq!(f.step(&[person("2", Some(40.0), None)], true, 9.5, 1.5), vec![Act::Locate(40.0)]);
        // They stop: we stop, go to where they stood, and show their view.
        let stopped = [person("2", None, Some((32.0, 64.0)))];
        assert_eq!(f.step(&stopped, true, 41.0, 1.5), vec![Act::Stop, Act::Locate(40.0), Act::View(32.0, 64.0)]);
        // The same view again asks for nothing; a new one does.
        assert!(f.step(&stopped, false, 40.0, 1.5).is_empty());
        assert_eq!(f.step(&[person("2", None, Some((0.0, 16.0)))], false, 40.0, 1.5), vec![Act::View(0.0, 16.0)]);
        // They leave.
        assert_eq!(f.step(&[], false, 40.0, 1.5), vec![Act::Left]);
    }

    #[test]
    fn a_stopped_view_seen_before_playing_is_shown_again_after() {
        let mut f = Follow::new(&person("2", None, None));
        let stopped = [person("2", None, Some((32.0, 64.0)))];
        assert_eq!(f.step(&stopped, false, 0.0, 1.5), vec![Act::View(32.0, 64.0)]);
        // They play (our view pages away with the playhead), then stop with the same view as before.
        f.step(&[person("2", Some(40.0), Some((32.0, 64.0)))], false, 0.0, 1.5);
        assert_eq!(f.step(&stopped, true, 40.0, 1.5), vec![Act::Stop, Act::Locate(40.0), Act::View(32.0, 64.0)]);
    }

    #[test]
    fn the_view_goes_once_it_stands_still() {
        let (mut out, t0) = (Outgoing::default(), Instant::now());
        let mine = |s: f64| Mine { play: None, view: (s, s + 16.0), sel: vec![] };
        let ms = |n: u64| t0 + Duration::from_millis(n);
        assert!(out.next(&mine(0.0), ms(0)).is_some_and(|v| v.get("view").is_some())); // the first goes at once
        assert!(out.next(&mine(1.0), ms(10)).is_none());
        assert!(out.next(&mine(2.0), ms(200)).is_none()); // still moving: the wait starts again
        assert!(out.next(&mine(2.0), ms(390)).is_none());
        let v = out.next(&mine(2.0), ms(400)).unwrap();
        assert_eq!(v["view"], json!([1920, 17280]));
    }

    /// Two clients in the fake relay: what one sends the other reads, in the web's fields.
    #[tokio::test]
    async fn presence_goes_through_the_relay_both_ways() {
        const P: &str = "11111111-1111-4111-8111-111111111111";
        let relay = FakeRelay::new();
        let mk = |user: &str, peer: u64| {
            let doc = loro::LoroDoc::new();
            doc.set_peer_id(peer).unwrap();
            let mut o = RelayOptions::new(P, "ws://fake/v1", Credentials::dev(user));
            o.presence = json!({ "user": user });
            RelayClient::spawn(doc, o, Arc::new(relay.clone()))
        };
        let (anna, ben) = (mk("anna", 100), mk("ben", 200));
        let mut out = Outgoing::default();
        let sent = out.next(&Mine { play: Some(2.0), view: (0.0, 16.0), sel: vec!["c9".into()] }, Instant::now()).unwrap();
        ben.set_presence(sent);
        let me = anna.me();
        let seen = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let v = people(&anna.presence(), &me);
                if v.iter().any(|p| p.play == Some(2.0)) { return v; }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }).await.unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!((seen[0].user.as_str(), seen[0].view, seen[0].sel.clone()), ("ben", Some((0.0, 16.0)), vec!["c9".to_string()]));
        // Following him from Anna's side.
        let mut f = Follow::new(&seen[0]);
        assert_eq!(f.step(&seen, false, 0.0, 1.5), vec![Act::Locate(2.0), Act::Play]);
    }
}
