//! The Chat's rules (web collab.ts `newIn`, `mentionsMe`, `unreadCount`, `markAllRead`; ui/Collab.tsx ChatMsg's ✓ and
//! the New line; the New Comment box's places): who is @-mentioned, what is unread and where the New line goes, which
//! of your messages were answered, and the anchor each place of the New Comment pop-up gives. No window, no drawing.
use crate::pins::place_text;
use crate::ranges::TimeRange;
use project::types::Thread;
use project::Song;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The places the New Comment pop-up offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    /// The selected time.
    Selection,
    /// The selected clip.
    Clip,
    /// The playhead's moment on the selected track.
    Playhead,
    /// Not about one place.
    Whole,
    /// Click a moment (or drag bars) on the timeline.
    PickSpot,
}

impl Where {
    pub const ALL: [Where; 5] = [Where::Selection, Where::Clip, Where::Playhead, Where::Whole, Where::PickSpot];
    pub fn label(self) -> &'static str {
        match self {
            Where::Selection => "Selection",
            Where::Clip => "Clip",
            Where::Playhead => "Playhead",
            Where::Whole => "Whole Project",
            Where::PickSpot => "Pick a Spot on the Timeline…",
        }
    }
}

/// What the pop-up can use right now.
pub struct Here<'a> {
    pub range: Option<&'a TimeRange>,
    pub clips: &'a [String],
    pub track: Option<&'a str>,
    pub playhead: f64,
}

/// Which places are offered: a selection or clip only when there is one; the playhead needs a track.
pub fn available(w: Where, here: &Here) -> bool {
    match w {
        Where::Selection => here.range.is_some(),
        Where::Clip => !here.clips.is_empty(),
        Where::Playhead | Where::Whole | Where::PickSpot => true,
    }
}

/// The anchor and its words for a place ("On Bass, bar 17"); None when that place isn't there.
pub fn anchor_for(w: Where, song: &Song, here: &Here) -> Option<(Value, String)> {
    match w {
        Where::Whole => Some((json!({ "k": "song" }), "On the whole project".into())),
        Where::Selection => {
            let r = here.range?;
            let track = if r.tracks.len() == 1 { Some(r.tracks[0].clone()) } else { None };
            let place = place_text(song, track.as_deref(), r.s, Some(r.e));
            Some((json!({ "k": "time", "s": r.s, "e": r.e, "track": track }), format!("On {place}")))
        }
        Where::Clip => {
            let c = song.clips.iter().find(|c| here.clips.contains(&c.id))?;
            Some((json!({ "k": "clip", "clip": c.id, "dt": 0, "dl": c.end_tick - c.span.s }), format!("On {}", c.name)))
        }
        Where::Playhead => {
            let t = here.playhead.round();
            let track = here.track.map(str::to_string);
            let place = place_text(song, track.as_deref(), t, None);
            Some((json!({ "k": "time", "s": t, "e": null, "track": track }), format!("At {place}")))
        }
        Where::PickSpot => None,
    }
}

/// A spot picked on the timeline: a click is a moment, a drag across bars a range; on a track or on the ruler.
pub fn spot(song: &Song, a: f64, b: f64, track: Option<&str>) -> (Value, String) {
    let (s, e) = (a.min(b).round(), a.max(b).round());
    let range = e - s >= 1.0;
    let place = place_text(song, track, s, range.then_some(e));
    (json!({ "k": "time", "s": s, "e": if range { json!(e) } else { Value::Null }, "track": track }), format!("At {place}"))
}

/// What a comment points at, beyond its place, in words (web `pieceText`): "Pro-Q 3", "Volume automation", "Whole
/// track", "Clip slot in Drop", "Scene Drop", or "2 notes"; None for a comment with no piece.
pub fn piece_text(song: &Song, anchor: &Value) -> Option<String> {
    let p = anchor.get("piece")?;
    let name = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("");
    Some(match p.get("k").and_then(Value::as_str)? {
        "notes" => {
            let ids: Vec<&str> = p.get("ids").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            let clip = anchor.get("clip").and_then(Value::as_str).and_then(|id| song.clips.iter().find(|c| c.id == id));
            let n = clip.and_then(|c| c.notes.as_ref()).map_or(ids.len(), |ns| ns.iter().filter(|x| ids.contains(&x.id.as_str())).count());
            if n == 0 { "Notes deleted".into() } else { format!("{n} note{}", if n == 1 { "" } else { "s" }) }
        }
        "track" => "Whole track".into(),
        "spot" => if p.get("w").and_then(Value::as_f64).unwrap_or(0.0) > 0.0 || p.get("h").and_then(Value::as_f64).unwrap_or(0.0) > 0.0 { "Box on the picture".into() } else { "Spot on the picture".into() },
        "fx" => name("name").to_string(),
        "lane" => format!("{} automation", name("name")),
        "slot" => if name("name").is_empty() { "Clip slot".into() } else { format!("Clip slot in {}", name("name")) },
        _ => if name("name").is_empty() { "Scene".into() } else { format!("Scene {}", name("name")) },
    })
}

/// A piece right-clicked: a plug-in, a clip slot or a scene (the anchor and its words). A slot sits on the song anchor.
pub fn piece_anchor(kind: &str, a: &str, b: &str, name: &str) -> (Value, String) {
    match kind {
        "slot" => (json!({ "k": "song", "piece": { "k": "slot", "track": a, "scene": b, "name": name } }), format!("On a clip slot in {name}")),
        "scene" => (json!({ "k": "song", "piece": { "k": "scene", "scene": a, "name": name } }), format!("On scene {name}")),
        _ => (json!({ "k": "song", "piece": { "k": "fx", "slot": a, "name": name } }), format!("On {name}")),
    }
}

/// The piano roll's Add Comment… (PianoRoll.tsx pieceItems): on exactly the picked notes (anchor piece `notes`, the
/// agent reads them by id), else on the whole clip (`len` ticks long).
pub fn notes_anchor(clip: &str, clip_name: &str, ids: &[String], len: f64) -> (Value, String) {
    if ids.is_empty() {
        return (json!({ "k": "clip", "clip": clip, "dt": 0, "dl": len.round() }), format!("On {clip_name}"));
    }
    let n = ids.len();
    (json!({ "k": "clip", "clip": clip, "dt": 0, "dl": null, "piece": { "k": "notes", "ids": ids } }),
        format!("On {n} note{} in {clip_name}", if n == 1 { "" } else { "s" }))
}

/// The names in `body` after an "@" that belong to `people`, longest name first ("@Anna Lee" over "@Anna"), each once.
pub fn mentions_in(body: &str, people: &[String]) -> Vec<String> {
    let lower = body.to_lowercase();
    let mut names: Vec<&String> = people.iter().collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.chars().count()));
    let mut out: Vec<String> = vec![];
    for (i, _) in lower.match_indices('@') {
        // "me@x.com" is an address, not a mention.
        if lower[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric()) { continue; }
        let rest = &lower[i + 1..];
        let hit = names.iter().find(|n| {
            let n = n.to_lowercase();
            rest.starts_with(&n) && !rest[n.len()..].chars().next().is_some_and(|c| c.is_alphanumeric())
        });
        if let Some(n) = hit { if !out.contains(n) { out.push((*n).clone()); } }
    }
    out
}

/// Where each "@Name" of `names` sits in `body` (byte ranges, the @ included), for drawing them in the accent color
/// (Collab.tsx withMentions): any case, longest name first, never inside an address ("me@x.com").
pub fn mention_spans(body: &str, names: &[String]) -> Vec<std::ops::Range<usize>> {
    let mut list: Vec<String> = names.iter().filter(|n| !n.is_empty() && *n != "Someone").map(|n| n.to_lowercase()).collect();
    list.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let mut out = vec![];
    for (i, _) in body.match_indices('@') {
        if body[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric()) { continue; }
        let rest = &body[i + 1..];
        // Grow the body's piece a character at a time until it lowercases to the name: a lowercase can change a
        // name's length ("İpek" is 4 characters, its lowercase 5), so the span is measured in the body's own bytes.
        // The piece is lowercased as a whole, as the names are, so a final sigma reads the same ("ΟΣ" is "ος").
        let hit = list.iter().find_map(|n| {
            for (b, c) in rest.char_indices() {
                let end = b + c.len_utf8();
                let low = rest[..end].to_lowercase();
                if low.len() > n.len() { return None; }
                if low == *n { return (!rest[end..].chars().next().is_some_and(|c| c.is_alphanumeric())).then_some(end); }
            }
            None
        });
        if let Some(end) = hit { out.push(i..i + 1 + end); }
    }
    out
}

/// Everyone who wrote in the project (people, never agents), for "@" and for the mentions of a new message.
pub fn people(threads: &[Thread], me: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![me.to_string()];
    for t in threads {
        for a in std::iter::once(&t.author).chain(t.replies.iter().map(|r| &r.author)) {
            if !a.starts_with("agent:") && !a.is_empty() && !v.contains(a) { v.push(a.clone()); }
        }
    }
    v.sort();
    v
}

/// When this person last read each thread, and everything before `all` (Mark All Read).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reads { pub all: f64, pub threads: BTreeMap<String, f64> }

impl Reads {
    pub fn seen(&self, thread: &str) -> f64 { self.all.max(self.threads.get(thread).copied().unwrap_or(0.0)) }
    /// These threads are read as of `at`.
    pub fn mark(&mut self, threads: &[String], at: f64) { for t in threads { self.threads.insert(t.clone(), at); } }
    /// Everything so far is read.
    pub fn mark_all(&mut self, at: f64) { self.all = at; self.threads.clear(); }
    fn key(project: &str) -> String { format!("comments-read:{project}") }
    /// Kept per project on this computer (`editor-prefs.json`).
    pub fn load(project: &str) -> Reads {
        let v = crate::prefs::get(&Self::key(project)).unwrap_or(Value::Null);
        Reads {
            all: v.get("all").and_then(Value::as_f64).unwrap_or(0.0),
            threads: v.get("threads").and_then(Value::as_object).map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect()).unwrap_or_default(),
        }
    }
    pub fn save(&self, project: &str) { crate::prefs::set(&Self::key(project), json!({ "all": self.all, "threads": self.threads })); }
}

/// Others' messages in a thread since it was last read (the thread's own first words count too).
pub fn fresh<'a>(t: &'a Thread, reads: &Reads, me: &str) -> Vec<(f64, &'a [String])> {
    let seen = reads.seen(&t.id);
    std::iter::once((t.at, t.author.as_str(), t.mentions.as_slice()))
        .chain(t.replies.iter().map(|r| (r.at, r.author.as_str(), r.mentions.as_slice())))
        .filter(|(at, a, _)| !project::comments::is_me(a, me) && *at > seen)
        .map(|(at, _, m)| (at, m))
        .collect()
}

/// "Mentions You": something new in the thread names this person.
pub fn mentions_me(t: &Thread, reads: &Reads, me: &str) -> bool { fresh(t, reads, me).iter().any(|(_, m)| m.iter().any(|x| x == me)) }

/// The Comments button's count: threads with something new.
pub fn unread_count(threads: &[Thread], reads: &Reads, me: &str) -> usize { threads.iter().filter(|t| !fresh(t, reads, me).is_empty()).count() }

/// Whether one of my messages (at `at`) got an answer: someone else wrote after it, or the thread was resolved with
/// nothing after it (ui/Collab.tsx ChatMsg).
pub fn answered(t: &Thread, at: f64, me: &str) -> bool {
    let later = |a: &str, x: f64| !project::comments::is_me(a, me) && x > at;
    std::iter::once((t.author.as_str(), t.at)).chain(t.replies.iter().map(|r| (r.author.as_str(), r.at))).any(|(a, x)| later(a, x))
        || (t.resolved.is_some() && !std::iter::once(t.at).chain(t.replies.iter().map(|r| r.at)).any(|x| x > at))
}

/// Which message the New line goes over: the first (oldest) of `msgs` = (thread, author, at) that is someone else's
/// and newer than its thread's read time.
pub fn new_line(msgs: &[(&str, &str, f64)], reads: &Reads, me: &str) -> Option<usize> {
    msgs.iter().position(|(t, a, at)| !project::comments::is_me(a, me) && *at > reads.seen(t))
}

/// The message a reply answers (web Collab.tsx `answers`): the newest one before it in its thread written by someone
/// else, else the thread's first. `at` and `author` are the reply's. Returns (author, body).
pub fn answers<'a>(t: &'a Thread, at: f64, author: &str, id: &str) -> (&'a str, &'a str) {
    let before = t.replies.iter().filter(|r| r.at <= at && r.id != id).map(|r| (r.author.as_str(), r.body.as_str(), r.at));
    let mut all: Vec<(&str, &str, f64)> = std::iter::once((t.author.as_str(), t.body.as_str(), t.at)).chain(before).collect();
    all.sort_by(|a, b| a.2.total_cmp(&b.2));
    all.iter().rev().find(|x| x.0 != author).map_or((t.author.as_str(), t.body.as_str()), |x| (x.0, x.1))
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// A message's time as the web's `chatTime` (en-US): "9:25 AM" today, else "Dec 1, 9:25 AM". `hour` 0-23,
/// `month` 0-11.
pub fn chat_time(hour: u32, minute: u32, today: bool, month: u32, day: u32) -> String {
    let h12 = match hour % 12 { 0 => 12, h => h };
    let time = format!("{h12}:{minute:02} {}", if hour < 12 { "AM" } else { "PM" });
    if today { time } else { format!("{} {day}, {time}", MONTHS[(month % 12) as usize]) }
}

/// One match of Find in the Chat (#912, Leo 2026-12-18 option 1): the message (its place in the list given) and the
/// byte range of its words that matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found { pub msg: usize, pub range: std::ops::Range<usize> }

/// Where `query` is in `body`, ignoring case: byte ranges of `body`, in order, never overlapping. Nothing for an
/// empty query.
pub fn ranges_in(body: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let q: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if q.is_empty() { return vec![]; }
    // Each lowered char with the original char's bytes (one char may lower to several: they share its bytes).
    let folded: Vec<(char, usize, usize)> = body.char_indices().flat_map(|(i, c)| c.to_lowercase().map(move |l| (l, i, i + c.len_utf8()))).collect();
    let (mut out, mut j, mut end) = (vec![], 0, 0);
    while j + q.len() <= folded.len() {
        if folded[j..j + q.len()].iter().zip(&q).all(|((a, _, _), b)| a == b) && folded[j].1 >= end {
            let r = folded[j].1..folded[j + q.len() - 1].2;
            end = r.end;
            out.push(r);
            j += q.len();
        } else {
            j += 1;
        }
    }
    out
}

/// Every match of `query` in the Chat's messages' words (`bodies`, oldest first), oldest first. "N of M" counts these,
/// every occurrence, as a Mac's Find does.
pub fn find_in<'a>(bodies: impl IntoIterator<Item = &'a str>, query: &str) -> Vec<Found> {
    bodies.into_iter().enumerate().flat_map(|(msg, b)| ranges_in(b, query).into_iter().map(move |range| Found { msg, range })).collect()
}

/// While typing, the match Find starts on: the newest one whose message is at or above the view's foot (`shown_above`
/// says so for a message), else the oldest.
pub fn find_start(found: &[Found], shown_above: impl Fn(usize) -> bool) -> Option<usize> {
    if found.is_empty() { return None; }
    Some(found.iter().rposition(|f| shown_above(f.msg)).unwrap_or(0))
}

/// The next (or, `back`, the previous) of `len` matches after `cur`, going round at either end.
pub fn find_step(cur: usize, len: usize, back: bool) -> usize {
    if len == 0 { return 0; }
    if back { (cur + len - 1) % len } else { (cur + 1) % len }
}

#[cfg(test)]
mod tests {
    #[test]
    fn chat_times_read_as_the_web() {
        assert_eq!(chat_time(9, 25, true, 0, 1), "9:25 AM");
        assert_eq!(chat_time(0, 5, true, 0, 1), "12:05 AM");
        assert_eq!(chat_time(13, 0, false, 11, 1), "Dec 1, 1:00 PM");
    }

    /// #912: Find in the Chat matches words in any case, every place in every message, never overlapping.
    #[test]
    fn find_in_the_chat_matches_words_in_any_case() {
        let bodies = ["Make the KICK louder", "no match here", "kick, kick and the Kickdrum"];
        let f = find_in(bodies, "kick");
        assert_eq!(f.iter().map(|x| (x.msg, &bodies[x.msg][x.range.clone()])).collect::<Vec<_>>(),
            vec![(0, "KICK"), (2, "kick"), (2, "kick"), (2, "Kick")]);
        assert!(find_in(bodies, "").is_empty(), "nothing for an empty find");
        assert_eq!(ranges_in("aaaa", "aa"), vec![0..2, 2..4], "no overlaps");
        assert_eq!(ranges_in("Größe GRÖSSE", "größe"), vec![0..7], "ranges are the body's own bytes");
    }

    /// #912: typing starts on the newest match at or above the view's foot; ↑/↓ go round.
    #[test]
    fn find_starts_at_the_newest_match_in_view_and_steps_round() {
        let f = find_in(["kick", "kick", "kick"], "kick");
        assert_eq!(find_start(&f, |_| true), Some(2), "at the bottom: the newest");
        assert_eq!(find_start(&f, |m| m <= 1), Some(1), "scrolled up: the newest at or above the view");
        assert_eq!(find_start(&f, |_| false), Some(0));
        assert_eq!(find_start(&[], |_| true), None);
        assert_eq!((find_step(2, 3, false), find_step(0, 3, true), find_step(1, 3, false)), (0, 2, 2));
    }

    use super::*;
    use crate::pins::Pin;

    fn project() -> (tempfile::TempDir, crate::edit::EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        (dir, crate::edit::EditDoc::open(&file, "Anna").unwrap())
    }

    fn two_people(doc: &mut crate::edit::EditDoc) -> Vec<Thread> {
        doc.ed.add_comment(&json!({"k":"song"}), "first", &["Anna".into()], None);
        doc.ed.threads()
    }

    #[test]
    fn mentions_find_known_names_only() {
        let p = vec!["Anna".to_string(), "Anna Lee".to_string(), "Ben".to_string()];
        assert_eq!(mentions_in("hey @anna lee, and @Ben!", &p), vec!["Anna Lee", "Ben"]);
        assert_eq!(mentions_in("@Annabel and me@ben.com", &p), Vec::<String>::new());
        assert_eq!(mentions_in("@Ben @ben", &p), vec!["Ben"]);
    }

    #[test]
    fn people_are_the_authors_never_agents() {
        let (_d, mut doc) = project();
        let t = two_people(&mut doc);
        assert_eq!(people(&t, "Ben"), vec!["Anna", "Ben"]);
    }

    #[test]
    fn unread_and_the_new_line_follow_the_read_time() {
        let (_d, mut doc) = project();
        let mut t = two_people(&mut doc);
        t[0].author = "Ben".into(); // written by someone else
        t[0].at = 100.0;
        t[0].mentions = vec!["Anna".into()];
        let mut r = Reads::default();
        assert_eq!(unread_count(&t, &r, "Anna"), 1);
        assert!(mentions_me(&t[0], &r, "Anna"));
        assert_eq!(new_line(&[(t[0].id.as_str(), "Ben", 100.0)], &r, "Anna"), Some(0));
        r.mark(&[t[0].id.clone()], 100.0);
        assert_eq!(unread_count(&t, &r, "Anna"), 0);
        assert!(!mentions_me(&t[0], &r, "Anna"));
        t[0].at = 200.0;
        assert_eq!(unread_count(&t, &r, "Anna"), 1);
        r.mark_all(300.0);
        assert_eq!(unread_count(&t, &r, "Anna"), 0);
        assert_eq!(new_line(&[(t[0].id.as_str(), "Ben", 200.0)], &r, "Anna"), None);
        assert_eq!(unread_count(&t, &Reads::default(), "Ben"), 0, "your own are never new");
    }

    #[test]
    fn yours_is_answered_by_someone_elses_later_message_or_a_resolve() {
        let (_d, mut doc) = project();
        let mut t = two_people(&mut doc).remove(0);
        t.at = 10.0;
        assert!(!answered(&t, 10.0, "Anna"));
        t.resolved = Some(json!({"by":"Ben","at":50}));
        assert!(answered(&t, 10.0, "Anna"), "resolved with nothing after it");
        t.resolved = None;
        t.replies.push(project::types::Reply { id: "r".into(), author: "Anna".into(), at: 20.0, body: "me again".into(), mentions: vec![], voice: None, orig: None, choices: None, recommend: None, images: vec![] });
        assert!(!answered(&t, 10.0, "Anna"), "your own reply doesn't answer you");
        t.replies[0].author = "Ben".into();
        assert!(answered(&t, 10.0, "Anna"));
    }

    #[test]
    fn a_piece_has_words() {
        let (_d, doc) = project();
        let song = doc.song();
        let (a, _) = piece_anchor("fx", "s1", "", "Pro-Q 3");
        assert_eq!(piece_text(&song, &a).as_deref(), Some("Pro-Q 3"));
        let (a, w) = piece_anchor("slot", "t1", "sc1", "Drop");
        assert_eq!((piece_text(&song, &a).as_deref(), w.as_str()), (Some("Clip slot in Drop"), "On a clip slot in Drop"));
        let (a, _) = piece_anchor("scene", "sc1", "", "Drop");
        assert_eq!(piece_text(&song, &a).as_deref(), Some("Scene Drop"));
        assert_eq!(piece_text(&song, &json!({"k":"song"})), None);
        assert_eq!(piece_text(&song, &json!({"k":"time","s":0,"e":null,"track":null,"piece":{"k":"track"}})).as_deref(), Some("Whole track"));
        assert_eq!(piece_text(&song, &json!({"k":"clip","clip":"x","dt":0,"piece":{"k":"notes","ids":["a","b"]}})).as_deref(), Some("2 notes"));
        let (a, w) = notes_anchor("c1", "Bass", &["n1".into(), "n2".into()], 960.0);
        assert_eq!((a["piece"]["ids"].clone(), a["dl"].clone(), w.as_str()), (json!(["n1", "n2"]), Value::Null, "On 2 notes in Bass"));
        let (a, w) = notes_anchor("c1", "Bass", &[], 960.0);
        assert_eq!((a.get("piece"), a["dl"].clone(), w.as_str()), (None, json!(960.0), "On Bass"));
        assert_eq!(piece_text(&song, &json!({"k":"time","s":0,"e":null,"track":"t","piece":{"k":"lane","target":"vol","name":"Volume"}})).as_deref(), Some("Volume automation"));
    }

    #[test]
    fn each_place_gives_its_anchor() {
        let (_d, doc) = project();
        let song = doc.song();
        let (t, c) = (song.tracks[0].clone(), song.clips[0].clone());
        let range = TimeRange { s: 3840.0, e: 7680.0, tracks: vec![t.id.clone()] };
        let here = Here { range: Some(&range), clips: &[c.id.clone()], track: Some(&t.id), playhead: 960.4 };
        let (a, words) = anchor_for(Where::Selection, &song, &here).unwrap();
        assert_eq!((a["k"].as_str(), a["s"].as_f64(), a["e"].as_f64()), (Some("time"), Some(3840.0), Some(7680.0)));
        assert!(words.starts_with("On ") && words.contains(&t.name), "{words}");
        let (a, _) = anchor_for(Where::Clip, &song, &here).unwrap();
        assert_eq!(a["clip"].as_str(), Some(c.id.as_str()));
        assert_eq!(a["dl"].as_f64(), Some(c.end_tick - c.span.s));
        let (a, words) = anchor_for(Where::Playhead, &song, &here).unwrap();
        assert_eq!((a["s"].as_f64(), a["track"].as_str()), (Some(960.0), Some(t.id.as_str())));
        assert!(words.starts_with("At "));
        assert_eq!(anchor_for(Where::Whole, &song, &here).unwrap().0["k"], "song");
        assert!(anchor_for(Where::PickSpot, &song, &here).is_none());
        let none = Here { range: None, clips: &[], track: None, playhead: 0.0 };
        assert!(!available(Where::Selection, &none) && !available(Where::Clip, &none) && available(Where::Whole, &none));
        assert!(anchor_for(Where::Selection, &song, &none).is_none());
        // The same pin the Chat then shows: a spot is a moment or, dragged, a range.
        let (a, _) = spot(&song, 100.2, 100.4, None);
        assert!(a["e"].is_null());
        let (a, words) = spot(&song, 7680.0, 3840.0, Some(&t.id));
        assert_eq!((a["s"].as_f64(), a["e"].as_f64()), (Some(3840.0), Some(7680.0)));
        assert!(words.contains("bars"), "{words}");
        let _ = Pin { thread: String::new(), track: None, tick: 0.0, end: None, clip: None, author: String::new(), resolved: false, place: String::new() };
    }
}

#[cfg(test)]
mod mention_span_tests {
    use super::mention_spans;
    #[test]
    fn a_name_whose_lowercase_is_longer_still_matches() {
        let body = "hi @İpek!";
        let spans = mention_spans(body, &["İpek".to_string()]);
        assert_eq!(spans.iter().map(|r| &body[r.clone()]).collect::<Vec<_>>(), vec!["@İpek"]);
    }
    #[test]
    fn a_name_ending_in_sigma_matches_as_the_name_lowercases() {
        let body = "@ΟΣ!";
        let spans = mention_spans(body, &["ΟΣ".to_string()]);
        assert_eq!(spans.iter().map(|r| &body[r.clone()]).collect::<Vec<_>>(), vec!["@ΟΣ"]);
    }
    #[test]
    fn finds_names_not_addresses() {
        let names = vec!["anna".to_string(), "Anna Lee".to_string()];
        let body = "@Anna Lee can you try it? mail me@anna.com, @annabel no, @anna yes";
        let got: Vec<&str> = mention_spans(body, &names).into_iter().map(|r| &body[r]).collect();
        assert_eq!(got, vec!["@Anna Lee", "@anna"]);
    }
}


/// The Chat narrowed to one track or the picture (Leo 2026-12-02, recs 1, 3, 6, 7, 8 of the agent chat page): a
/// comment's key is its track's id (a range or the whole track on a track, a clip on it) or `PICTURE` (a spot on a
/// frame); the project, a plug-in or a slot have none.
pub const PICTURE: &str = "picture";
pub fn chat_key(song: &Song, anchor: &Value) -> Option<String> {
    if anchor.get("piece").and_then(|p| p.get("k")).and_then(Value::as_str) == Some("spot") { return Some(PICTURE.into()); }
    match anchor.get("k").and_then(Value::as_str) {
        Some("time") => anchor.get("track").and_then(Value::as_str).map(str::to_string),
        Some("clip") => {
            let id = anchor.get("clip").and_then(Value::as_str)?;
            song.clips.iter().find(|c| c.id == id).map(|c| c.span.t.clone())
        }
        _ => None,
    }
}

/// Each key's messages (a thread's first words and its replies) and whether one by someone else is new to `me`.
pub fn chat_counts(song: &Song, threads: &[project::types::Thread], reads: &Reads, me: &str) -> std::collections::HashMap<String, (usize, bool)> {
    let mut out: std::collections::HashMap<String, (usize, bool)> = Default::default();
    for t in threads {
        let Some(k) = chat_key(song, &t.anchor) else { continue };
        let seen = reads.seen(&t.id);
        let e = out.entry(k).or_default();
        e.0 += 1 + t.replies.len();
        let new = (!project::comments::is_me(&t.author, me) && t.at > seen) || t.replies.iter().any(|r| !project::comments::is_me(&r.author, me) && r.at > seen);
        e.1 |= new;
    }
    out
}

#[cfg(test)]
mod narrow_tests {
    use super::*;
    #[test]
    fn a_comment_belongs_to_its_track_or_the_picture() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let mut d = crate::edit::EditDoc::open(&file, "anna").unwrap();
        let song = d.ed.song();
        let t = song.tracks[0].id.clone();
        d.ed.add_comment(&json!({"k": "time", "s": 0, "e": 3840, "track": t}), "on the track", &[], None);
        d.ed.add_comment(&json!({"k": "song"}), "on the project", &[], None);
        d.ed.add_comment(&json!({"k": "time", "s": 0, "e": null, "track": null, "piece": {"k": "spot", "x": 0.1, "y": 0.1, "w": 0.0, "h": 0.0}}), "on the frame", &[], None);
        let song = d.ed.song();
        let threads = d.ed.threads();
        let counts = chat_counts(&song, &threads, &Reads::default(), "anna");
        assert_eq!(counts.get(&t), Some(&(1, false)), "mine is never new");
        assert_eq!(counts.get(PICTURE).map(|c| c.0), Some(1));
        assert_eq!(counts.len(), 2, "the project's comment belongs to no track");
        let theirs = chat_counts(&song, &threads, &Reads::default(), "ben");
        assert_eq!(theirs.get(&t), Some(&(1, true)), "someone else's unread one is new");
    }
}
