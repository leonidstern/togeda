//! The comments doc's rules (CD-90), checked on every update the api takes
//! for it (api docs.rs): comments and replies carry their sender as author,
//! only the author changes a body, commenters resolve only their own
//! threads, nothing is hard-deleted, and no other root changes. Reactions
//! sit in each thread's `reactions` map, keyed `<comment or reply id>|<user>`:
//! anyone who comments sets or clears only their own.

use loro::LoroDoc;
use serde_json::Value;

use crate::auth::Role;

/// Whether `bytes`, imported on top of `before` (the comments doc as the
/// server has it), keeps the rules for `user` with `role`. Checked on a fork:
/// `before` is left as it was. An update built on ops the server lacks would
/// wait as pending, which a fork doesn't carry, so the rules couldn't see it
/// apply: it's refused.
pub fn rules_ok(before: &LoroDoc, user: &str, role: Role, bytes: &[u8]) -> bool {
    let after = before.fork();
    if !after.import(bytes).is_ok_and(|s| s.pending.is_none()) {
        return false;
    }
    let json = |d: &LoroDoc| serde_json::to_value(d.get_deep_value()).unwrap_or(Value::Null);
    let (before, after) = (json(before), json(&after));
    let empty = serde_json::Map::new();
    let roots = |v: &Value| v.as_object().cloned().unwrap_or_default();
    let (b, a) = (roots(&before), roots(&after));
    for (k, v) in &a {
        if k != "comments" && b.get(k) != Some(v) {
            return false;
        }
    }
    let obj = |v: Option<&Value>| v.and_then(Value::as_object).unwrap_or(&empty).clone();
    let (bc, ac) = (obj(b.get("comments")), obj(a.get("comments")));
    if bc.keys().any(|k| !ac.contains_key(k)) {
        return false;
    }
    let author = |v: &Value| v.get("author").and_then(Value::as_str).map(str::to_string);
    for (id, c) in &ac {
        let Some(old) = bc.get(id) else {
            if author(c).as_deref() != Some(user) {
                return false;
            }
            let replies = obj(c.get("replies"));
            if replies.values().any(|r| author(r).as_deref() != Some(user)) {
                return false;
            }
            if !reactions_ok(None, c.get("reactions"), user) {
                return false;
            }
            continue;
        };
        if old == c {
            continue;
        }
        let owner = author(old);
        if author(c) != owner {
            return false;
        }
        let mine = owner.as_deref() == Some(user);
        for key in [
            "body", "anchor", "mentions", "voice", "editedAt", "deleted", "at", "heard",
        ] {
            if c.get(key) != old.get(key) && !mine {
                return false;
            }
        }
        if c.get("resolved") != old.get("resolved") && !(mine || role.edits()) {
            return false;
        }
        if !reactions_ok(old.get("reactions"), c.get("reactions"), user) {
            return false;
        }
        let (br, ar) = (obj(old.get("replies")), obj(c.get("replies")));
        if br.keys().any(|k| !ar.contains_key(k)) {
            return false;
        }
        for (rid, r) in &ar {
            match br.get(rid) {
                None if author(r).as_deref() != Some(user) => return false,
                Some(o)
                    if o != r && (author(o).as_deref() != Some(user) || author(r) != author(o)) =>
                {
                    return false
                }
                _ => {}
            }
        }
    }
    true
}

/// Every reaction that changed is the sender's own, and is an emoji or null
/// (taken back).
fn reactions_ok(before: Option<&Value>, after: Option<&Value>, user: &str) -> bool {
    let empty = serde_json::Map::new();
    let (b, a) = (
        before.and_then(Value::as_object).unwrap_or(&empty),
        after.and_then(Value::as_object).unwrap_or(&empty),
    );
    if after.is_some_and(|v| !v.is_object()) {
        return false;
    }
    let own = |k: &str| k.rsplit_once('|').is_some_and(|(_, u)| u == user);
    let fine =
        |v: &Value| v.is_null() || v.as_str().is_some_and(|e| !e.is_empty() && e.len() <= 16);
    b.keys().all(|k| a.contains_key(k) || own(k))
        && a.iter()
            .all(|(k, v)| b.get(k) == Some(v) || (own(k) && fine(v)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use loro::{ExportMode, LoroMap};

    /// Applies `edit` to `doc`'s comments map and returns the update (the doc keeps it, as the server's would once taken).
    fn edit(doc: &LoroDoc, f: impl FnOnce(&LoroMap)) -> Vec<u8> {
        let from = doc.oplog_vv();
        f(&doc.get_map("comments"));
        doc.commit();
        doc.export(ExportMode::updates(&from)).unwrap()
    }

    fn thread(c: &LoroMap, id: &str) -> LoroMap {
        c.get(id)
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap()
    }

    /// The server's doc takes each update the rules allow; a refused one is tried on a fork of it.
    fn take(server: &LoroDoc, user: &str, role: Role, bytes: &[u8]) -> bool {
        let ok = rules_ok(server, user, role, bytes);
        if ok {
            server.import(bytes).unwrap();
        }
        ok
    }

    #[test]
    fn comments_follow_the_rules() {
        let server = LoroDoc::new();
        let (anna, ben) = ("anna-id", "ben-id");
        // Each writer works on its own copy of what the server has.
        let copy = |peer: u64| {
            let d = LoroDoc::new();
            d.set_peer_id(peer).unwrap();
            d.import(&server.export(ExportMode::all_updates()).unwrap())
                .unwrap();
            d
        };

        // Ben comments as himself.
        let b = copy(2);
        let u = edit(&b, |c| {
            let m = c.insert_container("c1", LoroMap::new()).unwrap();
            m.insert("author", ben).unwrap();
            m.insert("body", "Too loud here").unwrap();
            m.insert_container("replies", LoroMap::new()).unwrap();
        });
        assert!(take(&server, ben, Role::Commenter, &u));

        // Posing as someone else is refused.
        let forged = edit(&copy(3), |c| {
            let m = c.insert_container("c2", LoroMap::new()).unwrap();
            m.insert("author", anna).unwrap();
        });
        assert!(!take(&server, ben, Role::Commenter, &forged));

        // Nothing outside `comments`.
        let other = {
            let d = copy(4);
            let from = d.oplog_vv();
            d.get_map("meta").insert("x", 1).unwrap();
            d.commit();
            d.export(ExportMode::updates(&from)).unwrap()
        };
        assert!(!take(&server, anna, Role::Owner, &other));

        // The owner cannot rewrite Ben's words, but may resolve his thread and reply.
        let rewrite = edit(&copy(5), |c| {
            thread(c, "c1").insert("body", "Fine").unwrap()
        });
        assert!(!take(&server, anna, Role::Owner, &rewrite));
        let resolve = edit(&copy(6), |c| {
            let m = thread(c, "c1");
            m.insert("resolved", anna).unwrap();
            let r = m
                .get("replies")
                .unwrap()
                .into_container()
                .unwrap()
                .into_map()
                .unwrap();
            let reply = r.insert_container("r1", LoroMap::new()).unwrap();
            reply.insert("author", anna).unwrap();
            reply.insert("body", "Fixed").unwrap();
        });
        assert!(take(&server, anna, Role::Owner, &resolve));

        // A commenter resolves only their own threads.
        let c2 = edit(&copy(7), |c| {
            let m = c.insert_container("c3", LoroMap::new()).unwrap();
            m.insert("author", anna).unwrap();
        });
        assert!(take(&server, anna, Role::Owner, &c2));
        let theirs = edit(&copy(8), |c| {
            thread(c, "c3").insert("resolved", ben).unwrap()
        });
        assert!(!take(&server, ben, Role::Commenter, &theirs));

        // Ben reacts to Anna's reply, but not in her name.
        let like = edit(&copy(9), |c| {
            let r = thread(c, "c1").ensure_mergeable_map("reactions").unwrap();
            r.insert(&format!("r1|{ben}"), "+1").unwrap();
        });
        assert!(take(&server, ben, Role::Commenter, &like));
        let forged_like = edit(&copy(10), |c| {
            let r = thread(c, "c1").ensure_mergeable_map("reactions").unwrap();
            r.insert(&format!("r1|{anna}"), "+1").unwrap();
        });
        assert!(!take(&server, ben, Role::Commenter, &forged_like));

        // Nothing is hard-deleted.
        let gone = edit(&copy(11), |c| c.delete("c1").unwrap());
        assert!(!take(&server, ben, Role::Commenter, &gone));
    }

    /// A server holding one comment by Anna, and a writer's copy of it as `peer`.
    fn annas_comment(peer: u64) -> (LoroDoc, LoroDoc) {
        let server = LoroDoc::new();
        server.set_peer_id(1).unwrap();
        let m = server
            .get_map("comments")
            .insert_container("c1", LoroMap::new())
            .unwrap();
        m.insert("author", "anna-id").unwrap();
        m.insert("body", "Too loud").unwrap();
        server.commit();
        let d = LoroDoc::new();
        d.set_peer_id(peer).unwrap();
        d.import(&server.export(ExportMode::all_updates()).unwrap())
            .unwrap();
        (server, d)
    }

    #[test]
    fn an_update_built_on_ops_the_server_lacks_is_refused() {
        let (server, d) = annas_comment(20);
        // An op the server never gets, then Anna's words rewritten on top of it by another peer.
        d.get_map("comments").insert("x", 1).unwrap();
        d.commit();
        let hidden = d.oplog_vv();
        d.set_peer_id(21).unwrap();
        edit(&d, |c| thread(c, "c1").insert("body", "Fine").unwrap());
        let bytes = d.export(ExportMode::updates(&hidden)).unwrap();
        assert!(!rules_ok(&server, "ben-id", Role::Commenter, &bytes));
    }

    #[test]
    fn only_the_author_changes_what_a_comment_heard() {
        let (server, d) = annas_comment(30);
        let u = edit(&d, |c| {
            thread(c, "c1").insert("heard", "elsewhere").unwrap()
        });
        assert!(!rules_ok(&server, "ben-id", Role::Commenter, &u));
        assert!(rules_ok(&server, "anna-id", Role::Commenter, &u));
    }
}
