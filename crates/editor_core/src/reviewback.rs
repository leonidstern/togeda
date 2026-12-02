//! Reviewers' comments coming back into the Chat (web collab.ts `reviewThreads` and `loadReviews`; api:
//! `GET /v1/projects/{id}/reviews`, `POST /v1/projects/{id}/reviews/{review}/comments`). A review sent from the project
//! (Send for Review) lets people comment on its mix in their browser; their comments live on the server with the review,
//! not in the comments doc. The window reads them from the api and shows them in the Chat next to the project's own
//! comments, each as a thread: the reviewer's words first, the team's answers as replies.
//!
//! A reviewer's comment is at a time in the mix (`at`, seconds, and `until` for a range), or on the whole mix; their
//! `spot` is a pin on the picture's frame. The mix starts with the project, so seconds are read through the tempo map
//! as the page does. Internal notes the team wrote on a review stay out (the web hides them too). Voice notes and the
//! picture's frame aren't shown here: the words come back, and a spot says so ("Spot on the picture").
//!
//! Where it stops: Resolve on a reviewer's comment, and pins on the timeline for them (the Chat lists them; a click
//! shows the time). No window, no drawing.
use project::tempo::TempoMap;
use project::types::{Reply, Thread};
use project::Song;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use sync::api::{TeamComment, TeamReview};

/// How often the open Chat asks the api again (milliseconds).
pub const EVERY_MS: u64 = 30_000;

/// Review threads carry this prefix on their id (web `rv:<comment>`); the project's own comments never do.
pub const PREFIX: &str = "rv:";

pub fn is_review(thread_id: &str) -> bool { thread_id.starts_with(PREFIX) }

fn map_of(song: &Song) -> TempoMap {
    match &song.tempo {
        Some(m) => TempoMap::new(m.bpm0, &m.points, song.rate, m.sig0, &m.sigs),
        None => TempoMap::new(song.bpm, &[], song.rate, (4, 4), &[]),
    }
}

/// The tick `secs` seconds into the mix (rounded, as the page does).
fn tick_at(map: &TempoMap, rate: f64, secs: f64) -> f64 { map.tick_at(secs.max(0.0) * rate).round() }

/// A reviewer's pin on the picture (0..1 each), or None when the server's value isn't one.
fn spot_of(v: &Value) -> Option<Value> {
    let n = |k: &str| v.get(k).and_then(Value::as_f64).filter(|x| (0.0..=1.0).contains(x));
    (v.get("k").and_then(Value::as_str) == Some("spot")).then_some(())?;
    Some(json!({ "k": "spot", "x": n("x")?, "y": n("y")?, "w": n("w")?, "h": n("h")? }))
}

/// Who wrote a comment: the reviewer's name, or the team member's.
fn who(r: &TeamReview, c: &TeamComment) -> String {
    match &c.reviewer {
        Some(id) => r.reviewers.iter().find(|p| &p.id == id).map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Reviewer".into()),
        None => c.author.clone().filter(|a| !a.is_empty()).unwrap_or_else(|| "Someone".into()),
    }
}

/// The Chat's threads for these reviews: one per reviewer comment that has no parent, its answers in time order as
/// replies, oldest thread first. A comment seen twice (two lists overlapping) counts once. Notes marked internal and
/// answers whose comment isn't in the list are left out.
pub fn threads(song: &Song, reviews: &[TeamReview]) -> Vec<Thread> {
    let map = map_of(song);
    let mut seen = HashSet::new();
    let mut out: Vec<Thread> = vec![];
    for r in reviews {
        let list: Vec<&TeamComment> = r.comments.iter().filter(|c| !c.internal && seen.insert(c.id.clone())).collect();
        for c in list.iter().filter(|c| c.parent.is_none()) {
            let anchor = match c.at {
                None => json!({ "k": "song" }),
                Some(at) => {
                    let s = tick_at(&map, song.rate, at);
                    let e = c.until.map(|u| tick_at(&map, song.rate, u)).filter(|e| *e > s);
                    let mut a = json!({ "k": "time", "s": s, "e": e, "track": Value::Null });
                    if let Some(p) = c.spot.as_ref().and_then(spot_of) { a["piece"] = p; }
                    a
                }
            };
            let mut replies: Vec<&&TeamComment> = list.iter().filter(|y| y.parent.as_deref() == Some(c.id.as_str())).collect();
            replies.sort_by(|a, b| a.created.total_cmp(&b.created));
            let mut extra = Map::new();
            // Which messages a reviewer wrote (the rest are the team's), so only a reviewer's newest message is answered.
            let by_reviewer: Vec<&str> = std::iter::once(*c).chain(replies.iter().map(|y| **y)).filter(|m| m.reviewer.is_some()).map(|m| m.id.as_str()).collect();
            extra.insert("review".into(), json!({ "id": r.id, "n": r.n, "label": r.label.clone().unwrap_or_default(), "comment": c.id, "from": by_reviewer }));
            out.push(Thread {
                id: format!("{PREFIX}{}", c.id), author: who(r, c), at: c.created * 1000.0, body: c.body.clone(), anchor, mentions: vec![],
                voice: None, orig: None, reactions: None, resolved: c.done.then(|| json!({ "by": "", "at": 0 })), edited_at: None,
                progress: None, suggest: false, heard: None,
                replies: replies.iter().map(|y| Reply {
                    id: y.id.clone(), author: who(r, y), at: y.created * 1000.0, body: y.body.clone(), mentions: vec![], voice: None,
                    orig: None, choices: None, recommend: None,
                }).collect(),
                extra,
            });
        }
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

/// The project's own comments and the reviewers', oldest first (the Chat orders messages by time again).
pub fn merged(own: Vec<Thread>, reviews: Vec<Thread>) -> Vec<Thread> {
    let mut v = own;
    let have: HashSet<String> = v.iter().map(|t| t.id.clone()).collect();
    v.extend(reviews.into_iter().filter(|t| !have.contains(&t.id)));
    v.sort_by(|a, b| a.at.total_cmp(&b.at));
    v
}

/// "Review v2" (and the review's own name when it has one): where a message came from; None for the project's own.
pub fn tag(t: &Thread) -> Option<String> {
    let r = t.extra.get("review")?;
    let n = r.get("n").and_then(Value::as_i64)?;
    Some(match r.get("label").and_then(Value::as_str).filter(|l| !l.is_empty()) {
        Some(l) => format!("Review v{n} · {l}"),
        None => format!("Review v{n}"),
    })
}

/// Which review and which comment a thread answers to: (review id, reviewer comment id).
pub fn target(t: &Thread) -> Option<(String, String)> {
    let r = t.extra.get("review")?;
    Some((r.get("id")?.as_str()?.to_string(), r.get("comment")?.as_str()?.to_string()))
}

/// The thread the Chat's box can answer: the newest message of all is a reviewer's (not mine). Returns the thread's
/// id, who to answer, and the review and comment the answer goes to.
pub fn answering(threads: &[Thread], me: &str) -> Option<(String, String, (String, String))> {
    let mut best: Option<(f64, &Thread, &str, &str)> = None;
    for t in threads {
        let first = t.id.strip_prefix(PREFIX).unwrap_or(&t.id);
        for (at, author, id) in std::iter::once((t.at, t.author.as_str(), first)).chain(t.replies.iter().map(|r| (r.at, r.author.as_str(), r.id.as_str()))) {
            if best.as_ref().is_none_or(|b| at > b.0) { best = Some((at, t, author, id)); }
        }
    }
    let (_, t, author, id) = best?;
    if author == me || !is_review(&t.id) { return None; }
    let from = t.extra.get("review").and_then(|r| r.get("from")).and_then(Value::as_array);
    if !from.is_some_and(|f| f.iter().any(|x| x.as_str() == Some(id))) { return None; }
    Some((t.id.clone(), author.to_string(), target(t)?))
}

/// An answer sent from the project joins its thread at once, before the next read from the api brings the real one.
pub fn with_answer(list: &mut [Thread], thread: &str, id: &str, author: &str, body: &str, at: f64) {
    if let Some(t) = list.iter_mut().find(|t| t.id == thread) {
        if !t.replies.iter().any(|r| r.id == id) {
            t.replies.push(Reply { id: id.into(), author: author.into(), at, body: body.into(), mentions: vec![], voice: None, orig: None, choices: None, recommend: None });
        }
    }
}

/// The reviewers' names by id, for a status line ("Ben and 2 others").
pub fn names(reviews: &[TeamReview]) -> HashMap<String, String> {
    reviews.iter().flat_map(|r| r.reviewers.iter().map(|p| (p.id.clone(), p.name.clone()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sync::api::TeamReviewer;

    fn song() -> std::rc::Rc<Song> {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        crate::edit::EditDoc::open(&file, "Anna").unwrap().song()
    }

    fn c(id: &str, parent: Option<&str>, reviewer: Option<&str>, author: Option<&str>, at: Option<f64>, body: &str, created: f64) -> TeamComment {
        TeamComment { id: id.into(), parent: parent.map(Into::into), reviewer: reviewer.map(Into::into), author: author.map(Into::into), at, body: body.into(), created, ..Default::default() }
    }

    fn review(n: i64, comments: Vec<TeamComment>) -> TeamReview {
        TeamReview {
            id: format!("r{n}"), n, reviewers: vec![TeamReviewer { id: "rv1".into(), name: "Ben".into() }, TeamReviewer { id: "rv2".into(), name: String::new() }],
            comments, ..Default::default()
        }
    }

    #[test]
    fn a_reviewers_comment_is_a_thread_at_its_time_with_the_teams_answers_as_replies() {
        let song = song();
        let r = review(1, vec![
            c("c2", Some("c1"), None, Some("Anna"), None, "Lowered it", 1_700_000_200.0),
            c("c1", None, Some("rv1"), None, Some(2.0), "Too loud", 1_700_000_100.0),
            c("c3", Some("c1"), Some("rv1"), None, None, "Thanks", 1_700_000_300.0),
        ]);
        let t = threads(&song, &[r]);
        assert_eq!(t.len(), 1);
        let t = &t[0];
        assert_eq!((t.id.as_str(), t.author.as_str(), t.body.as_str(), t.at), ("rv:c1", "Ben", "Too loud", 1_700_000_100_000.0));
        // 2 s at 120 BPM is 4 beats.
        let beat = project::PPQ;
        assert_eq!(t.anchor["k"], "time");
        assert!((t.anchor["s"].as_f64().unwrap() - (4.0 * beat * song.bpm / 120.0)).abs() < 1.0, "{}", t.anchor);
        assert!(t.anchor["e"].is_null());
        assert_eq!(t.replies.iter().map(|r| (r.author.as_str(), r.body.as_str())).collect::<Vec<_>>(), [("Anna", "Lowered it"), ("Ben", "Thanks")]);
        assert_eq!(tag(t).as_deref(), Some("Review v1"));
        assert_eq!(target(t), Some(("r1".into(), "c1".into())));
        assert!(is_review(&t.id));
    }

    #[test]
    fn a_comment_on_the_whole_mix_is_a_project_comment_and_a_range_has_an_end() {
        let song = song();
        let mut range = c("c2", None, Some("rv2"), None, Some(1.0), "this part", 20.0);
        range.until = Some(3.0);
        let r = review(1, vec![c("c1", None, Some("rv1"), None, None, "Great", 10.0), range]);
        let t = threads(&song, &[r]);
        assert_eq!(t[0].anchor, json!({ "k": "song" }));
        assert!(t[1].anchor["e"].as_f64().unwrap() > t[1].anchor["s"].as_f64().unwrap());
        assert_eq!(t[1].author, "Reviewer", "a reviewer with no name");
    }

    #[test]
    fn a_picture_spot_rides_on_the_anchor_and_a_bad_one_is_dropped() {
        let song = song();
        let mut a = c("c1", None, Some("rv1"), None, Some(1.0), "here", 1.0);
        a.spot = Some(json!({ "k": "spot", "x": 0.5, "y": 0.25, "w": 0.0, "h": 0.0 }));
        let mut b = c("c2", None, Some("rv1"), None, Some(1.0), "there", 2.0);
        b.spot = Some(json!({ "k": "spot", "x": 7.0, "y": 0.25, "w": 0.0, "h": 0.0 }));
        let t = threads(&song, &[review(1, vec![a, b])]);
        assert_eq!(t[0].anchor["piece"]["x"], 0.5);
        assert!(t[1].anchor.get("piece").is_none(), "the comment stays, its pin is dropped");
    }

    #[test]
    fn internal_notes_orphans_and_repeats_stay_out_and_done_means_resolved() {
        let song = song();
        let mut internal = c("c9", None, None, Some("Anna"), None, "private", 5.0);
        internal.internal = true;
        let mut done = c("c1", None, Some("rv1"), None, None, "fixed?", 1.0);
        done.done = true;
        let orphan = c("c8", Some("gone"), None, Some("Anna"), None, "answer", 6.0);
        let r1 = review(1, vec![done.clone(), internal, orphan]);
        let r2 = review(1, vec![done]); // the same comment listed again
        let t = threads(&song, &[r1, r2]);
        assert_eq!(t.len(), 1);
        assert!(t[0].resolved.is_some());
    }

    #[test]
    fn threads_of_several_reviews_merge_with_the_projects_own_by_time_and_never_twice() {
        let song = song();
        let own = {
            let dir = tempfile::tempdir().unwrap();
            let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
            let mut d = crate::edit::EditDoc::open(&file, "Anna").unwrap();
            d.ed.add_comment(&json!({ "k": "song" }), "mine", &[], None);
            d.ed.threads()
        };
        let mid = own[0].at;
        let r1 = review(1, vec![c("c1", None, Some("rv1"), None, None, "first", mid / 1000.0 - 50.0)]);
        let r2 = review(2, vec![c("c2", None, Some("rv1"), None, None, "last", mid / 1000.0 + 50.0)]);
        let rv = threads(&song, &[r2.clone(), r1.clone()]);
        let all = merged(own.clone(), rv.clone());
        assert_eq!(all.iter().map(|t| t.body.as_str()).collect::<Vec<_>>(), ["first", "mine", "last"]);
        assert_eq!(tag(&all[2]).as_deref(), Some("Review v2"));
        assert_eq!(tag(&all[1]), None);
        assert_eq!(merged(all.clone(), rv).len(), 3, "merging again adds nothing");
    }

    #[test]
    fn the_box_answers_a_reviewer_only_while_the_newest_message_is_theirs() {
        let song = song();
        let r = review(1, vec![c("c1", None, Some("rv1"), None, None, "Too loud", 100.0)]);
        let mut t = threads(&song, &[r]);
        let (id, who, (rid, cid)) = answering(&t, "Anna").unwrap();
        assert_eq!((id.as_str(), who.as_str(), rid.as_str(), cid.as_str()), ("rv:c1", "Ben", "r1", "c1"));
        assert!(answering(&t, "Ben").is_none(), "your own message isn't answered");
        with_answer(&mut t, "rv:c1", "c2", "Anna", "Done", 200_000.0);
        with_answer(&mut t, "rv:c1", "c2", "Anna", "Done", 200_000.0);
        assert_eq!(t[0].replies.len(), 1);
        assert!(answering(&t, "Anna").is_none(), "answered: the newest message is yours");
        let own_newest = vec![Thread { at: 900_000.0, ..t[0].clone() }];
        assert!(answering(&own_newest, "Zed").is_some());
        assert!(answering(&[], "Anna").is_none());
        // A teammate's answer is the newest: nobody to answer (the team isn't a reviewer).
        let r = review(1, vec![c("c1", None, Some("rv1"), None, None, "Too loud", 100.0), c("c3", Some("c1"), None, Some("Chris"), None, "On it", 300.0)]);
        assert!(answering(&threads(&song, &[r]), "Anna").is_none());
        let r = review(1, vec![c("c1", None, Some("rv1"), None, None, "Too loud", 100.0), c("c3", Some("c1"), Some("rv1"), None, None, "And the snare", 300.0)]);
        assert_eq!(answering(&threads(&song, &[r]), "Anna").map(|a| a.1), Some("Ben".to_string()));
    }
}
