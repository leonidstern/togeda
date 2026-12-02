//! Reviewers' comments come back into the project (web collab.ts `reviewThreads`, `loadReviews`): the comments people
//! leave on a review sent from this project live with the review on the server, not in the comments doc. The window
//! reads them (`GET /v1/projects/{id}/reviews`, every 30 s) and the Chat shows them among the project's own, each at
//! its time in the mix (the mix starts at the project's start), named "Review v3". Internal notes stay out. Read only
//! here: replies and Resolve on a reviewer's comment are the browser's still. Draws nothing.
use crate::share::Net;
use project::types::{Reply, Thread};
use project::Song;
use serde_json::{json, Map, Value};

/// A thread id from a review: `rv:<comment id>` (never a comments doc id).
pub const PREFIX: &str = "rv:";
pub fn is_review(thread: &str) -> bool { thread.starts_with(PREFIX) }

/// The review a thread came from, in words ("Review v3"), from its `review` note.
pub fn review_label(t: &Thread) -> Option<String> {
    t.extra.get("review").and_then(Value::as_i64).map(|n| format!("Review v{n}"))
}

/// The reviews' comments as threads: each top comment with its replies, anchored at its time in the mix (`at` in
/// seconds; a comment with no time is on the whole project), resolved when it is done.
pub fn threads(reviews: &Value, song: &Song) -> Vec<Thread> {
    let tick = |sec: f64| match song.tempo.as_ref() { Some(m) => m.tick_at(sec * song.rate).round(), None => (sec * song.bpm / 60.0 * project::PPQ).round() };
    let mut out = vec![];
    for rv in reviews.as_array().into_iter().flatten() {
        let n = rv.get("n").and_then(Value::as_i64).unwrap_or(0);
        let people: Vec<(&str, &str)> = rv.get("reviewers").and_then(Value::as_array).into_iter().flatten()
            .filter_map(|p| Some((p.get("id")?.as_str()?, p.get("name").and_then(Value::as_str).unwrap_or("")))).collect();
        let rows: Vec<&Value> = rv.get("comments").and_then(Value::as_array).into_iter().flatten()
            .filter(|c| !c.get("internal").and_then(Value::as_bool).unwrap_or(false)).collect();
        let who = |c: &Value| -> String {
            match c.get("reviewer").and_then(Value::as_str) {
                Some(r) => people.iter().find(|p| p.0 == r).map(|p| p.1).filter(|n| !n.is_empty()).unwrap_or("Reviewer").to_string(),
                None => c.get("author").and_then(Value::as_str).filter(|a| !a.is_empty()).unwrap_or("Someone").to_string(),
            }
        };
        let s = |c: &Value, k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let created = |c: &Value| c.get("created").and_then(Value::as_f64).unwrap_or(0.0) * 1000.0;
        for c in rows.iter().filter(|c| c.get("parent").is_none_or(Value::is_null)) {
            let id = s(c, "id");
            let anchor = match c.get("at").and_then(Value::as_f64) {
                Some(at) => json!({ "k": "time", "s": tick(at.max(0.0)), "e": c.get("until").and_then(Value::as_f64).map(tick), "track": null }),
                None => json!({ "k": "song" }),
            };
            let replies = rows.iter().filter(|y| y.get("parent").and_then(Value::as_str) == Some(id.as_str())).map(|y| Reply {
                id: format!("{PREFIX}{}", s(y, "id")), author: who(y), at: created(y), body: s(y, "body"), mentions: vec![], voice: None,
                orig: None, choices: None, recommend: None,
            }).collect();
            let mut extra = Map::new();
            extra.insert("review".into(), json!(n));
            out.push(Thread {
                id: format!("{PREFIX}{id}"), author: who(c), at: created(c), body: s(c, "body"), anchor, mentions: vec![], voice: None,
                orig: None, reactions: None, resolved: c.get("done").and_then(Value::as_bool).unwrap_or(false).then(|| json!({ "by": "", "at": 0 })),
                edited_at: None, progress: None, suggest: false, heard: None, replies, extra,
            });
        }
    }
    out
}

/// The project's reviews as the api sends them. A project with none, or no review place on the server, has none.
pub async fn load(net: &Net, project: &str) -> Result<Value, String> {
    match net.api.reviews(project).await {
        Ok(v) => Ok(v),
        Err(sync::Error::Http { status: 403 | 404 | 410, .. }) => Ok(Value::Array(vec![])),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reviewers_comment_and_its_replies_come_in_at_their_time() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let doc = crate::edit::EditDoc::open(&file, "Anna").unwrap();
        let song = doc.ed.song();
        let reviews = json!([{ "id": "r1", "n": 3, "reviewers": [{ "id": "p1", "name": "Ben" }], "comments": [
            { "id": "c1", "parent": null, "reviewer": "p1", "at": 2.0, "until": 4.0, "body": "Louder here", "done": false, "created": 100.0 },
            { "id": "c2", "parent": "c1", "reviewer": null, "author": "Anna", "at": null, "body": "On it", "created": 110.0 },
            { "id": "c3", "parent": null, "reviewer": "p1", "at": null, "body": "Love it", "done": true, "created": 120.0 },
            { "id": "c4", "parent": null, "reviewer": null, "author": "Anna", "at": 1.0, "body": "team only", "internal": true, "created": 130.0 },
        ]}]);
        let t = threads(&reviews, &song);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].id.as_str(), t[0].author.as_str(), t[0].body.as_str(), t[0].at), ("rv:c1", "Ben", "Louder here", 100_000.0));
        let s = song.tempo.as_ref().unwrap().tick_at(2.0 * song.rate).round();
        assert_eq!(t[0].anchor["s"].as_f64(), Some(s));
        assert!(t[0].anchor["e"].as_f64().unwrap() > s);
        assert_eq!(t[0].replies.len(), 1);
        assert_eq!((t[0].replies[0].author.as_str(), t[0].replies[0].body.as_str()), ("Anna", "On it"));
        assert_eq!(t[1].anchor, json!({ "k": "song" }));
        assert!(t[1].resolved.is_some() && t[0].resolved.is_none());
        assert_eq!(review_label(&t[0]).as_deref(), Some("Review v3"));
        assert!(is_review(&t[0].id));
        assert!(threads(&json!(null), &song).is_empty());
    }
}
