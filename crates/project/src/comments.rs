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

/// An agent's words as it meant them (#836): an agent writing `togeda reply . <id> "One.\n\nTwo."` in a shell's
/// double quotes passes a backslash and an "n", not a line break, so the Chat showed "\n\n". When the words hold no
/// real line break, the escapes such a body carries become what they stand for: `\n` a line break (`\r\n` too), `\t`
/// a tab, `\"` a quote and `\\` one backslash. Any other backslash stays as written (`\d`, `\ `, a lone one at the
/// end), and words that already break their lines are left alone: their author passed real breaks, so a `\n` in them
/// is meant (a regex, a path on Windows).
pub fn unescape_agent(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains('\n') || !s.contains('\\') { return std::borrow::Cow::Borrowed(s); }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' { out.push(c); continue; }
        match it.peek().copied() {
            Some('n') => { it.next(); out.push('\n'); }
            Some('r') => {
                it.next();
                // "\r\n" is one break; a "\r" alone breaks the line too.
                if it.peek() == Some(&'\\') {
                    let mut ahead = it.clone();
                    ahead.next();
                    if ahead.peek() == Some(&'n') { it.next(); it.next(); }
                }
                out.push('\n');
            }
            Some('t') => { it.next(); out.push('\t'); }
            Some('"') => { it.next(); out.push('"'); }
            Some('\\') => { it.next(); out.push('\\'); }
            _ => out.push('\\'),
        }
    }
    std::borrow::Cow::Owned(out)
}

/// A comment's or reply's words as the Chat shows them: an agent's are unescaped (`unescape_agent`), so replies
/// written before the fix read right too; a person's stay exactly as typed.
pub fn shown_body(author: &str, body: &str) -> String {
    if author.starts_with("agent:") { unescape_agent(body).into_owned() } else { body.to_string() }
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
                    id: rid.clone(), author: r["author"].as_str().unwrap().into(), at: r["at"].as_f64().unwrap(), body: shown_body(r["author"].as_str().unwrap(), r["body"].as_str().unwrap()),
                    mentions: strings(r.get("mentions")), voice: r.get("voice").cloned().filter(|x| !x.is_null()), orig: r.get("orig").cloned(),
                    choices: r.get("choices").cloned(), recommend: r.get("recommend").and_then(Value::as_i64),
                    images: crate::chat_images::read(r.get("images")),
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
            id: id.clone(), author: v["author"].as_str().unwrap().into(), at: v["at"].as_f64().unwrap(), body: shown_body(v["author"].as_str().unwrap(), v["body"].as_str().unwrap()),
            anchor: v["anchor"].clone(), mentions: strings(v.get("mentions")), voice: v.get("voice").cloned().filter(|x| !x.is_null()), orig: v.get("orig").cloned(),
            reactions: v.get("reactions").cloned(), resolved: v.get("resolved").cloned().filter(|x| !x.is_null()),
            edited_at: v.get("editedAt").and_then(Value::as_f64), progress: v.get("progress").cloned().filter(|x| !x.is_null()),
            suggest: v.get("suggest").and_then(Value::as_bool).unwrap_or(false), heard: v.get("heard").cloned(),
            images: crate::chat_images::read(v.get("images")), replies, extra,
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

#[cfg(test)]
mod unescape_tests {
    use super::*;

    #[test]
    fn an_agents_escaped_breaks_become_real_paragraphs() {
        assert_eq!(unescape_agent(r"Made the bass louder.\n\nThe kick sits under it now."), "Made the bass louder.\n\nThe kick sits under it now.");
        assert_eq!(unescape_agent(r#"a\r\nb\tc \"quoted\""#), "a\nb\tc \"quoted\"");
        assert_eq!(unescape_agent(r"one \\ backslash"), "one \\ backslash");
    }

    #[test]
    fn other_backslashes_and_real_breaks_are_left_alone() {
        assert_eq!(unescape_agent(r"\d+ and a\ space and a lone \"), r"\d+ and a\ space and a lone \");
        // Words that already break their lines meant their "\n" (a regex, a Windows path).
        let meant = "Match it with ^a\\nb$\nThen save C:\\new";
        assert_eq!(unescape_agent(meant), meant);
        assert_eq!(unescape_agent("plain words"), "plain words");
    }

    #[test]
    fn only_agents_words_are_unescaped_when_shown() {
        assert_eq!(shown_body("agent:claude", r"A\n\nB"), "A\n\nB");
        assert_eq!(shown_body("u1", r"A\n\nB"), r"A\n\nB", "a person's words stay as typed");
    }

    #[test]
    fn stored_agent_replies_read_back_with_their_breaks() {
        use loro::{LoroMap, LoroValue};
        let d = LoroDoc::new();
        let m = d.get_map("comments").insert_container("t1", LoroMap::new()).unwrap();
        for (k, v) in [("author", "u1"), ("body", r"why\n?")] { m.insert(k, v).unwrap(); }
        m.insert("at", 1.0).unwrap();
        m.insert("anchor", LoroValue::Map(vec![("k".to_string(), LoroValue::from("song"))].into())).unwrap();
        m.insert("mentions", LoroValue::List(vec![].into())).unwrap();
        let r = m.insert_container("replies", LoroMap::new()).unwrap();
        r.insert("r1", LoroValue::Map(vec![("author".to_string(), LoroValue::from("agent:claude")), ("at".to_string(), LoroValue::from(2.0)), ("body".to_string(), LoroValue::from(r"Done.\n\nListen at bar 9.")), ("mentions".to_string(), LoroValue::List(vec![].into()))].into())).unwrap();
        d.commit();
        let t = &read_comments(&d)[0];
        assert_eq!(t.body, r"why\n?");
        assert_eq!(t.replies[0].body, "Done.\n\nListen at bar 9.");
    }
}
