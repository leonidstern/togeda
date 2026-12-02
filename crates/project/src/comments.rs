//! The comments doc (`comments.loro`): threads with pins, replies and resolved marks (collab.ts readThreads).
use crate::peer::PEER;
use crate::read::THREAD_KEYS;
use crate::types::*;
use crate::util::*;
use loro::LoroDoc;
use serde_json::{Map, Value};

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

pub fn read_comments(doc: &LoroDoc) -> Vec<Thread> {
    let root = doc.get_map("comments").get_deep_value();
    let mut out: Vec<Thread> = vec![];
    let V::Map(m) = &root else { return out };
    for (id, raw) in m.iter() {
        // A comment is a map; anything else is not one.
        if !matches!(raw, V::Map(_)) { continue; }
        let j = json(raw);
        let Some(v) = PEER.thread.parse(Some(&j)).ok().flatten() else { continue };
        let deleted = v.get("deleted").is_some_and(|d| !matches!(d, Value::Null | Value::Bool(false)) && d != &Value::from(0) && d != &Value::from(""));
        if deleted { continue; }
        let mut replies: Vec<Reply> = vec![];
        if let Some(Value::Object(rs)) = v.get("replies") {
            for (rid, rraw) in rs {
                let Some(r) = PEER.reply.parse(Some(rraw)).ok().flatten() else { continue };
                if r.get("deleted").is_some_and(|d| !matches!(d, Value::Null | Value::Bool(false)) && d != &Value::from(0) && d != &Value::from("")) { continue; }
                replies.push(Reply {
                    id: rid.clone(), author: r["author"].as_str().unwrap().into(), at: r["at"].as_f64().unwrap(), body: r["body"].as_str().unwrap().into(),
                    mentions: strings(r.get("mentions")), voice: r.get("voice").cloned().filter(|x| !x.is_null()), orig: r.get("orig").cloned(),
                    choices: r.get("choices").cloned(), recommend: r.get("recommend").and_then(Value::as_i64),
                });
            }
        }
        replies.sort_by(|a, b| sorted_cmp(a.at, b.at).then_with(|| a.id.cmp(&b.id)));
        let mut extra = Map::new();
        if let Value::Object(o) = &j {
            let mut ks: Vec<_> = o.iter().collect();
            ks.sort_by(|a, b| a.0.cmp(b.0));
            for (k, x) in ks { if !THREAD_KEYS.contains(&k.as_str()) { extra.insert(k.clone(), x.clone()); } }
        }
        out.push(Thread {
            id: id.clone(), author: v["author"].as_str().unwrap().into(), at: v["at"].as_f64().unwrap(), body: v["body"].as_str().unwrap().into(),
            anchor: v["anchor"].clone(), mentions: strings(v.get("mentions")), voice: v.get("voice").cloned().filter(|x| !x.is_null()), orig: v.get("orig").cloned(),
            reactions: v.get("reactions").cloned(), resolved: v.get("resolved").cloned().filter(|x| !x.is_null()),
            edited_at: v.get("editedAt").and_then(Value::as_f64), progress: v.get("progress").cloned().filter(|x| !x.is_null()),
            suggest: v.get("suggest").and_then(Value::as_bool).unwrap_or(false), heard: v.get("heard").cloned(), replies, extra,
        });
    }
    out.sort_by(|a, b| sorted_cmp(a.at, b.at).then_with(|| a.id.cmp(&b.id)));
    out
}

/// What older native builds wrote as the person (every window opened as this user).
pub const LEGACY_USER: &str = "gpui";

/// Whether a comment's `author` (or a resolve's `by`) is `me`: the account id, and what this person's own earlier
/// writes say: "" (made signed out, as the old app did) and "gpui" (older native builds).
pub fn is_me(author: &str, me: &str) -> bool { author == me || author.is_empty() || author == LEGACY_USER }

/// Comments, replies, resolves, deletes and likes written before sign-in carry no author (""), and older native
/// builds wrote "gpui". The relay takes a new comment only from its author (room.rs `comment_rules_ok`), so before
/// the comments doc first goes up they become `me`, but only what `mine` says this person's own peers wrote last.
/// Old `reactions` keys "k|" become "k|<me>". Committed with a `sys:` origin, which Undo leaves out; a second run
/// changes nothing. Returns how many things changed (web/src/arrange/claimComments.ts).
pub fn claim_comments(doc: &LoroDoc, me: &str, mine: impl Fn(loro::PeerID) -> bool) -> usize {
    use loro::{Container, LoroMap, LoroValue, ValueOrContainer};
    let blank = |a: &str| a.is_empty() || a == LEGACY_USER;
    let by_me = |v: &LoroValue| -> Option<LoroValue> {
        let LoroValue::Map(m) = v else { return None };
        match m.get("by") {
            Some(LoroValue::String(b)) if blank(b) => Some(LoroValue::Map(m.iter().map(|(k, x)| (k.clone(), if k == "by" { LoroValue::from(me) } else { x.clone() })).collect::<Vec<_>>().into())),
            _ => None,
        }
    };
    let by = |m: &LoroMap, key: &str| m.get_last_editor(key).is_some_and(&mine);
    let str_of = |m: &LoroMap, k: &str| match m.get(k) { Some(ValueOrContainer::Value(LoroValue::String(s))) => Some(s.to_string()), _ => None };
    let mut n = 0;
    let comments = doc.get_map("comments");
    let ids: Vec<String> = comments.keys().map(|k| k.to_string()).collect();
    for id in ids {
        let Some(ValueOrContainer::Container(Container::Map(m))) = comments.get(&id) else { continue };
        if str_of(&m, "author").is_some_and(|a| blank(&a)) && by(&m, "author") { m.insert("author", me).unwrap(); n += 1; }
        for key in ["resolved", "deleted"] {
            let Some(ValueOrContainer::Value(v)) = m.get(key) else { continue };
            if let Some(w) = by_me(&v) { if by(&m, key) { m.insert(key, w).unwrap(); n += 1; } }
        }
        if let Some(ValueOrContainer::Container(Container::Map(replies))) = m.get("replies") {
            let rids: Vec<String> = replies.keys().map(|k| k.to_string()).collect();
            for rid in rids {
                let Some(ValueOrContainer::Value(LoroValue::Map(r))) = replies.get(&rid) else { continue };
                if !by(&replies, &rid) { continue; }
                let own = matches!(r.get("author"), Some(LoroValue::String(a)) if blank(a));
                let gone = r.get("deleted").and_then(by_me);
                if !own && gone.is_none() { continue; }
                let fixed: Vec<(String, LoroValue)> = r.iter().map(|(k, x)| {
                    let v = match k.as_str() { "author" if own => LoroValue::from(me), "deleted" => gone.clone().unwrap_or_else(|| x.clone()), _ => x.clone() };
                    (k.clone(), v)
                }).collect();
                replies.insert(&rid, LoroValue::Map(fixed.into())).unwrap();
                n += 1;
            }
        }
        if let Some(ValueOrContainer::Container(Container::Map(reactions))) = m.get("reactions") {
            let keys: Vec<String> = reactions.keys().map(|k| k.to_string()).collect();
            for k in keys {
                if !k.ends_with('|') || !by(&reactions, &k) { continue; }
                let v = reactions.get(&k);
                reactions.delete(&k).unwrap();
                if let Some(ValueOrContainer::Value(v)) = v { if v != LoroValue::Null { reactions.insert(&format!("{k}{me}"), v).unwrap(); } }
                n += 1;
            }
        }
    }
    if n > 0 { doc.set_next_commit_origin("sys:claim"); doc.commit(); }
    n
}

#[cfg(test)]
mod claim_tests {
    use super::*;
    use loro::{LoroMap, LoroValue, ToJson};
    fn obj(pairs: &[(&str, LoroValue)]) -> LoroValue { LoroValue::Map(pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<Vec<_>>().into()) }
    fn deep(d: &LoroDoc) -> serde_json::Value { d.get_deep_value().to_json_value() }

    /// Port of web/scripts/claim-comments-test.mjs: "" and "gpui" become the account, others stay.
    fn doc() -> LoroDoc {
        let d = LoroDoc::new();
        let c = d.get_map("comments");
        for (id, author) in [("a", ""), ("b", "gpui"), ("c", "ben")] {
            let m = c.insert_container(id, LoroMap::new()).unwrap();
            m.insert("author", author).unwrap();
            m.insert("resolved", obj(&[("by", "".into()), ("at", 1.into())])).unwrap();
            m.insert("deleted", LoroValue::Null).unwrap();
            let r = m.insert_container("replies", LoroMap::new()).unwrap();
            r.insert("r1", obj(&[("author", author.into()), ("deleted", obj(&[("by", "".into()), ("at", 2.into())]))])).unwrap();
            let x = m.insert_container("reactions", LoroMap::new()).unwrap();
            x.insert("+1|", 5).unwrap();
        }
        d.commit();
        d
    }

    #[test]
    fn blank_authors_become_the_account_everywhere() {
        let d = doc();
        let n = claim_comments(&d, "u1", |_| true);
        assert!(n > 0);
        let v = deep(&d);
        for id in ["a", "b"] {
            assert_eq!(v["comments"][id]["author"], "u1");
            assert_eq!(v["comments"][id]["resolved"]["by"], "u1");
            assert_eq!(v["comments"][id]["replies"]["r1"]["author"], "u1");
            assert_eq!(v["comments"][id]["replies"]["r1"]["deleted"]["by"], "u1");
            assert_eq!(v["comments"][id]["reactions"]["+1|u1"], 5);
            assert!(v["comments"][id]["reactions"].get("+1|").is_none());
        }
        assert_eq!(v["comments"]["c"]["author"], "ben");
        assert_eq!(v["comments"]["c"]["replies"]["r1"]["author"], "ben");
    }

    #[test]
    fn a_second_run_changes_nothing_and_foreign_peers_are_left() {
        let d = doc();
        claim_comments(&d, "u1", |_| true);
        let once = deep(&d);
        assert_eq!(claim_comments(&d, "u1", |_| true), 0);
        assert_eq!(deep(&d), once);
        let other = doc();
        assert_eq!(claim_comments(&other, "u1", |_| false), 0);
        assert_eq!(deep(&other)["comments"]["a"]["author"], "");
    }

    #[test]
    fn is_me_takes_the_old_markers() {
        assert!(is_me("u1", "u1") && is_me("", "u1") && is_me("gpui", "u1") && is_me("", ""));
        assert!(!is_me("ben", "u1"));
    }
}
