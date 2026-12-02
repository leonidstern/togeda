//! Who else is here: the presence this window sends and reads, and Follow (web/src/arrange/ui/ctx.ts `Presence`,
//! main.tsx `sendView`, `setFollowing`, `followStep`).
//!
//! The web shares positions in ticks; the editor works in beats, so every position is converted here and nowhere
//! else. Fields are the web's own, so a browser and this window see each other: `user` and `colorIdx` (the join
//! fills them in), `area` ("arr", or "session" in Session View), `play` (the heard playhead in ticks while playing,
//! else null), `view` (the ticks in sight), `sel` (selected clip ids; Session clips in Session View), `cursor` (the
//! pointer over the tracks: [tick, row key], the row key a track id or "track/lane" on a take lane), `drag` (a clip
//! drag in progress: the grabbed clip as `{target, value: {t, s, o, n}}`, a span as the doc keeps it) and `slot`
//! (Session View: [track, scene] under the pointer). Two fields the page never sent ride along and old pages leave
//! them alone: `range` (selected time, `{s, e, tracks}` in ticks), `track` (the selected track) and `drag.end` (where
//! the dragged clip would end, in ticks, so a reader needn't work it out from source frames).
//!
//! Throttling: the relay client already sends at most 30 frames a second and nothing while alone in the room (Solo
//! server use); this module is asked every 40 ms and sends only what changed. `play` goes about every 200 ms and
//! `view` waits until it has stood 200 ms, as the page does.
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
    /// In Session View (area "session") rather than the arrangement.
    pub session: bool,
    /// The pointer over the tracks: beat and row key (a track id, or "track/lane").
    pub cursor: Option<(f64, String)>,
    /// A clip drag in progress, where the grabbed clip would land.
    pub drag: Option<Drag>,
    /// Selected time: start and end beats, the tracks it covers.
    pub range: Option<(f64, f64, Vec<String>)>,
    /// The selected track.
    pub track: Option<String>,
    /// Session View: the slot (track, scene) under the pointer.
    pub slot: Option<(String, String)>,
}

/// A dragged clip's would-be place: the clip, its track, its start (beats), its source offset and length (frames, as
/// the doc's span keeps them) and its end (beats; old pages don't send it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drag {
    pub target: String,
    pub track: String,
    pub s: f64,
    pub o: f64,
    pub n: f64,
    pub end: Option<f64>,
}

impl Drag {
    /// Where the clip would end, in beats: the sent end, else worked out from its source frames as the page does
    /// (`srcToTicks` on the clip with the dragged span); None when the clip isn't in this song.
    pub fn end_beats(&self, song: &project::Song) -> Option<f64> {
        if let Some(e) = self.end { return Some(e); }
        let c = song.clips.iter().find(|c| c.id == self.target)?;
        song.tempo.as_ref()?;
        let mut c = (**c).clone();
        c.span.s = self.s * PPQ;
        c.span.o = self.o;
        c.span.t = self.track.clone();
        Some(self.s + project::edit::src_to_ticks(song, &c, self.n, self.o) / PPQ)
    }

    /// The drag of clip `id` to `track` from `start` for `len` beats, as a span: a move keeps the source as it is,
    /// a trim or stretch moves its offset by what the start moved and takes the source the new length plays.
    pub fn of(song: &project::Song, id: &str, track: &str, start: f64, len: f64, moved: bool) -> Option<Drag> {
        let c = song.clips.iter().find(|c| c.id == id)?;
        let (o, n) = if moved || song.tempo.is_none() {
            (c.span.o, c.span.n)
        } else {
            let o = (c.span.o + project::edit::ticks_to_src(song, c, (start * PPQ - c.span.s).max(-c.span.s), c.span.o)).max(0.0);
            (o, project::edit::ticks_to_src(song, c, len * PPQ, o).max(0.0))
        };
        Some(Drag { target: id.into(), track: track.into(), s: start, o, n, end: Some(start + len) })
    }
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
    /// In Session View rather than the arrangement.
    pub session: bool,
    /// Their pointer over the tracks: beat and row key.
    pub cursor: Option<(f64, String)>,
    pub drag: Option<Drag>,
    /// Their selected time: start and end beats, its tracks.
    pub range: Option<(f64, f64, Vec<String>)>,
    pub track: Option<String>,
    pub slot: Option<(String, String)>,
}

impl Person {
    /// The row key's track (a take lane's key is "track/lane") and lane.
    pub fn cursor_row(&self) -> Option<(f64, &str, Option<&str>)> {
        let (b, k) = self.cursor.as_ref()?;
        Some(match k.split_once('/') { Some((t, l)) => (*b, t, Some(l)), None => (*b, k.as_str(), None) })
    }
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
fn beats(v: &Value) -> Option<f64> { v.as_f64().map(|t| t / PPQ) }
fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default()
}
fn pair(v: Option<&Value>) -> Option<(String, String)> {
    let a = v?.as_array()?;
    Some((a.first()?.as_str()?.to_string(), a.get(1)?.as_str()?.to_string()))
}

fn read_drag(v: &Value) -> Option<Drag> {
    let val = v.get("value")?;
    Some(Drag {
        target: v.get("target")?.as_str()?.to_string(),
        track: val.get("t")?.as_str()?.to_string(),
        s: beats(val.get("s")?)?,
        o: val.get("o").and_then(Value::as_f64).unwrap_or(0.0),
        n: val.get("n").and_then(Value::as_f64).unwrap_or(0.0),
        end: v.get("end").and_then(beats),
    })
}

/// The plain fields as sent (everything but `play` and `view`, which have their own pace).
fn plain(m: &Mine) -> serde_json::Map<String, Value> {
    let mut o = serde_json::Map::new();
    o.insert("area".into(), json!(if m.session { "session" } else { "arr" }));
    o.insert("sel".into(), json!(m.sel));
    o.insert("cursor".into(), m.cursor.as_ref().filter(|_| !m.session).map_or(Value::Null, |(b, k)| json!([ticks(*b), k])));
    o.insert("drag".into(), m.drag.as_ref().filter(|_| !m.session).map_or(Value::Null, |d| json!({
        "target": d.target,
        "value": { "t": d.track, "s": ticks(d.s), "o": d.o.round(), "n": d.n.round() },
        "end": d.end.map(ticks),
    })));
    o.insert("range".into(), m.range.as_ref().map_or(Value::Null, |(s, e, t)| json!({ "s": ticks(*s), "e": ticks(*e), "tracks": t })));
    o.insert("track".into(), m.track.as_ref().map_or(Value::Null, |t| json!(t)));
    o.insert("slot".into(), m.slot.as_ref().filter(|_| m.session).map_or(Value::Null, |(t, s)| json!([t, s])));
    o
}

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
            sel: strs(p.get("sel")),
            session: p.get("area").and_then(Value::as_str) == Some("session"),
            cursor: p.get("cursor").and_then(Value::as_array).and_then(|a| Some((beats(a.first()?)?, a.get(1)?.as_str()?.to_string()))),
            drag: p.get("drag").and_then(read_drag),
            range: p.get("range").and_then(|r| Some((beats(r.get("s")?)?, beats(r.get("e")?)?, strs(r.get("tracks"))))).filter(|r| r.1 > r.0),
            track: p.get("track").and_then(Value::as_str).map(String::from),
            slot: pair(p.get("slot")),
        })
        .collect();
    v.sort_by(|a, b| (a.user.to_lowercase(), &a.key).cmp(&(b.user.to_lowercase(), &b.key)));
    v
}

/// What to send and when: `next` gives the patch for `set_presence`, or nothing when there is nothing new.
#[derive(Default)]
pub struct Outgoing {
    /// The plain fields as last sent.
    sent: serde_json::Map<String, Value>,
    play: Option<i64>,
    play_at: Option<Instant>,
    view: Option<(i64, i64)>,
    view_due: Option<Instant>,
    /// The view waiting to stand still: a new one restarts the wait.
    pending: Option<(i64, i64)>,
}

impl Outgoing {
    pub fn next(&mut self, mine: &Mine, now: Instant) -> Option<Value> {
        let mut patch = serde_json::Map::new();
        // The pointer, the drag, the selections, the area: each as soon as it changed (the first time all of them).
        for (k, v) in plain(mine) {
            if self.sent.get(&k) != Some(&v) {
                self.sent.insert(k.clone(), v.clone());
                patch.insert(k, v);
            }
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
        Person { key: key.into(), user: "Ben".into(), color: 2, play, view, sel: vec![], session: false, cursor: None, drag: None, range: None, track: None, slot: None }
    }
    fn t(ms: u64, base: Instant) -> Instant { base + Duration::from_millis(ms) }

    #[test]
    fn the_first_send_says_who_is_where_and_later_ones_only_what_moved() {
        let (mut o, now) = (Outgoing::default(), Instant::now());
        let mut m = Mine { play: None, view: (0.0, 16.0), sel: vec!["c1".into()], ..Default::default() };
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
        let mine = |s: f64| Mine { play: None, view: (s, s + 16.0), ..Default::default() };
        let ms = |n: u64| t0 + Duration::from_millis(n);
        assert!(out.next(&mine(0.0), ms(0)).is_some_and(|v| v.get("view").is_some())); // the first goes at once
        assert!(out.next(&mine(1.0), ms(10)).is_none());
        assert!(out.next(&mine(2.0), ms(200)).is_none()); // still moving: the wait starts again
        assert!(out.next(&mine(2.0), ms(390)).is_none());
        let v = out.next(&mine(2.0), ms(400)).unwrap();
        assert_eq!(v["view"], json!([1920, 17280]));
    }

    #[test]
    fn the_pointer_drag_and_selections_go_in_the_pages_fields_only_when_they_change() {
        let (mut o, now) = (Outgoing::default(), Instant::now());
        let mut m = Mine { view: (0.0, 8.0), ..Default::default() };
        let first = o.next(&m, now).unwrap();
        for k in ["area", "sel", "cursor", "drag", "range", "track", "slot"] { assert!(first.get(k).is_some(), "{k} in the first send"); }
        assert_eq!((first["area"].clone(), first["cursor"].clone(), first["drag"].clone()), (json!("arr"), Value::Null, Value::Null));
        // The pointer: [tick, row key]; the same place again sends nothing.
        m.cursor = Some((2.0, "t1".into()));
        assert_eq!(o.next(&m, t(40, now)).unwrap(), json!({ "cursor": [1920, "t1"] }));
        assert!(o.next(&m, t(80, now)).is_none());
        m.cursor = Some((2.0001, "t1".into())); // under a tick: the same place
        assert!(o.next(&m, t(120, now)).is_none());
        // A drag: the grabbed clip as a span, plus its end.
        m.drag = Some(Drag { target: "c1".into(), track: "t2".into(), s: 4.0, o: 100.0, n: 48000.0, end: Some(6.0) });
        assert_eq!(o.next(&m, t(160, now)).unwrap(), json!({ "drag": { "target": "c1", "value": { "t": "t2", "s": 3840, "o": 100.0, "n": 48000.0 }, "end": 5760 } }));
        m.drag = None;
        m.cursor = None;
        assert_eq!(o.next(&m, t(200, now)).unwrap(), json!({ "drag": null, "cursor": null }));
        // Selected time and the selected track.
        m.range = Some((1.0, 3.0, vec!["t1".into(), "t2".into()]));
        m.track = Some("t2".into());
        assert_eq!(o.next(&m, t(240, now)).unwrap(), json!({ "range": { "s": 960, "e": 2880, "tracks": ["t1", "t2"] }, "track": "t2" }));
    }

    #[test]
    fn session_view_sends_its_area_and_slot_and_no_timeline_pointer() {
        let (mut o, now) = (Outgoing::default(), Instant::now());
        let mut m = Mine { cursor: Some((1.0, "t1".into())), slot: Some(("t1".into(), "s1".into())), ..Default::default() };
        let first = o.next(&m, now).unwrap();
        assert_eq!((first["cursor"].clone(), first["slot"].clone()), (json!([960, "t1"]), Value::Null)); // a slot only in Session View
        m.session = true;
        m.sel = vec!["sc1".into()];
        assert_eq!(o.next(&m, t(40, now)).unwrap(), json!({ "area": "session", "sel": ["sc1"], "cursor": null, "slot": ["t1", "s1"] }));
    }

    #[test]
    fn others_read_with_their_pointer_drag_range_and_slot() {
        let all: HashMap<String, Value> = [
            ("2".to_string(), json!({ "user": "Ben", "colorIdx": 1, "area": "arr", "cursor": [1920, "t1/l2"], "sel": [],
                "drag": { "target": "c1", "value": { "t": "t3", "s": 3840, "o": 0, "n": 96000 }, "end": 7680 },
                "range": { "s": 0, "e": 960, "tracks": ["t1"] }, "track": "t1" })),
            ("3".to_string(), json!({ "user": "Cleo", "area": "session", "slot": ["t1", "s2"], "drag": null, "cursor": null, "range": { "s": 5, "e": 5, "tracks": [] } })),
        ].into();
        let v = people(&all, "1");
        let (ben, cleo) = (&v[0], &v[1]);
        assert_eq!(ben.cursor_row(), Some((2.0, "t1", Some("l2"))));
        assert_eq!(ben.drag, Some(Drag { target: "c1".into(), track: "t3".into(), s: 4.0, o: 0.0, n: 96000.0, end: Some(8.0) }));
        assert_eq!(ben.range, Some((0.0, 1.0, vec!["t1".to_string()])));
        assert_eq!((ben.track.as_deref(), ben.session), (Some("t1"), false));
        assert_eq!((cleo.session, cleo.slot.clone(), cleo.range.clone(), cleo.drag.clone()), (true, Some(("t1".into(), "s2".into())), None, None));
    }

    /// A page's drag has no end: it is worked out from the source frames, and a span made here reads back the same.
    #[test]
    fn a_drag_without_its_end_reads_from_the_source_frames() {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Presence").unwrap().togeda;
        let song = crate::edit::EditDoc::open(&path, "t").unwrap().song();
        let c = song.clips.iter().find(|c| c.notes.is_none() && c.lane.is_none()).unwrap();
        let len = project::edit::length_ticks(&song, c) / PPQ;
        // Moved four beats later: same source, same length.
        let d = Drag::of(&song, &c.id, &c.span.t, c.span.s / PPQ + 4.0, len, true).unwrap();
        assert_eq!((d.o, d.n), (c.span.o, c.span.n));
        let page = Drag { end: None, ..d.clone() };
        assert!((page.end_beats(&song).unwrap() - (c.span.s / PPQ + 4.0 + len)).abs() < 1e-6);
        // Trimmed to half its length: half the frames.
        let half = Drag::of(&song, &c.id, &c.span.t, c.span.s / PPQ, len / 2.0, false).unwrap();
        assert!((half.n - c.span.n / 2.0).abs() <= 1.0, "{} vs {}", half.n, c.span.n);
        assert!((Drag { end: None, ..half }.end_beats(&song).unwrap() - (c.span.s / PPQ + len / 2.0)).abs() < 1e-3);
    }

    /// Solo server use: alone in the project, a moving pointer sends nothing past the join's own presence.
    #[tokio::test]
    async fn alone_the_pointer_goes_nowhere() {
        const P: &str = "22222222-2222-4222-8222-222222222222";
        let relay = FakeRelay::new();
        let doc = loro::LoroDoc::new();
        doc.set_peer_id(7).unwrap();
        let mut o = RelayOptions::new(P, "ws://fake/v1", Credentials::dev("anna"));
        o.presence = json!({ "user": "anna" });
        let anna = RelayClient::spawn(doc, o, Arc::new(relay.clone()));
        let mut out = Outgoing::default();
        let t0 = Instant::now();
        for i in 0..20 {
            let m = Mine { view: (0.0, 8.0), cursor: Some((i as f64, "t1".into())), ..Default::default() };
            if let Some(p) = out.next(&m, t0 + Duration::from_millis(40 * i)) { anna.set_presence(p); }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(relay.presence_frames() <= 1, "{} presence frames alone", relay.presence_frames());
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
        let sent = out.next(&Mine { play: Some(2.0), view: (0.0, 16.0), sel: vec!["c9".into()], cursor: Some((3.5, "t1".into())), ..Default::default() }, Instant::now()).unwrap();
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
        assert_eq!(seen[0].cursor, Some((3.5, "t1".to_string())));
        // Following him from Anna's side.
        let mut f = Follow::new(&seen[0]);
        assert_eq!(f.step(&seen, false, 0.0, 1.5), vec![Act::Locate(2.0), Act::Play]);
    }
}
