//! Comments: threads, replies and resolve in the comments doc (collab.ts post, reply, resolve, edit). They
//! live in a doc of their own and are not part of the song's undo.
use super::*;
use loro::{LoroDoc, LoroValue};

const BODY_MAX: usize = 4000;

impl Editor {
    pub(crate) fn comments_doc(&mut self) -> &LoroDoc {
        if self.comments.is_none() { self.comments = Some(LoroDoc::new()); }
        self.comments.as_ref().unwrap()
    }
    fn thread(&self, id: &str) -> Option<LoroMap> {
        match self.comments.as_ref()?.get_map("comments").get(id)? { ValueOrContainer::Container(Container::Map(m)) => Some(m), _ => None }
    }
    /// A new comment thread (anchor: `{k:"clip"|"time"|"song", ...}`). Returns its id.
    pub fn add_comment(&mut self, anchor: &Value, body: &str, mentions: &[String], voice: Option<&Value>) -> Option<String> {
        self.add_comment_with(anchor, body, mentions, voice, &[])
    }
    /// A new comment thread with pictures (names in the project's Chat Images, `chat_images`): pictures alone are a
    /// message too.
    pub fn add_comment_with(&mut self, anchor: &Value, body: &str, mentions: &[String], voice: Option<&Value>, images: &[String]) -> Option<String> {
        let images = kept_images(images);
        if body.trim().is_empty() && voice.is_none() && images.is_empty() { return None; }
        let id = self.new_id();
        let text = crate::util::utf16_prefix(body.trim(), BODY_MAX);
        let at = self.now();
        let heard = llist(self.doc.state_frontiers().iter().map(|f| lobj(vec![("peer", LoroValue::from(f.peer.to_string())), ("counter", LoroValue::I64(f.counter as i64))])).collect());
        let author = self.user.clone();
        let doc = self.comments_doc();
        let m = doc.get_map("comments").insert_container(&id, LoroMap::new()).unwrap();
        m.insert("author", author.as_str()).unwrap();
        m.insert("at", lnum(at)).unwrap();
        m.insert("body", text.as_str()).unwrap();
        m.insert("mentions", llist(mentions.iter().map(|x| LoroValue::from(x.as_str())).collect())).unwrap();
        m.insert("anchor", lv(anchor)).unwrap();
        m.insert("heard", heard).unwrap();
        if let Some(v) = voice { m.insert("voice", lv(v)).unwrap(); }
        if !images.is_empty() { m.insert("images", llist(images)).unwrap(); }
        m.insert("resolved", LoroValue::Null).unwrap();
        m.insert("editedAt", LoroValue::Null).unwrap();
        m.insert("deleted", LoroValue::Null).unwrap();
        m.insert_container("replies", LoroMap::new()).unwrap();
        doc.commit();
        Some(id)
    }
    /// Moves or sizes a picture pin (collab.ts moveSpot): the thread's anchor keeps its time and takes the new `spot`
    /// piece. Only its author moves it, as the relay allows; an agent's pin stays. True when it moved.
    pub fn move_spot(&mut self, id: &str, spot: &Value) -> bool {
        let Some(m) = self.thread(id) else { return false };
        if !getstr(&m, "author").is_some_and(|a| crate::comments::is_me(&a, &self.user)) { return false; }
        let Some(LoroValue::Map(a)) = getv(&m, "anchor") else { return false };
        let is = |k: &str, v: &str| matches!(a.get(k), Some(LoroValue::String(s)) if s.as_str() == v);
        let piece_is_spot = matches!(a.get("piece"), Some(LoroValue::Map(p)) if matches!(p.get("k"), Some(LoroValue::String(s)) if s.as_str() == "spot"));
        if !is("k", "time") || !piece_is_spot { return false; }
        let mut pairs: Vec<(String, LoroValue)> = a.iter().filter(|(k, _)| k.as_str() != "piece").map(|(k, v)| (k.clone(), v.clone())).collect();
        pairs.push(("piece".into(), lv(spot)));
        m.insert("anchor", LoroValue::Map(pairs.into())).unwrap();
        self.comments.as_ref().unwrap().commit();
        true
    }
    /// Resolve, or open again: anyone's.
    pub fn resolve_comment(&mut self, id: &str) {
        let Some(m) = self.thread(id) else { return };
        let at = self.now();
        let v = if truthy(getv(&m, "resolved")) { LoroValue::Null } else { lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(at))]) };
        m.insert("resolved", v).unwrap();
        self.comments.as_ref().unwrap().commit();
    }
    /// True once the reply is in.
    pub fn reply(&mut self, id: &str, body: &str, mentions: &[String]) -> bool { self.reply_with(id, body, mentions, &[]) }
    /// A reply with pictures (`add_comment_with`).
    pub fn reply_with(&mut self, id: &str, body: &str, mentions: &[String], images: &[String]) -> bool {
        let images = kept_images(images);
        if body.trim().is_empty() && images.is_empty() { return false; }
        let Some(t) = self.thread(id) else { return false };
        let Some(ValueOrContainer::Container(Container::Map(replies))) = t.get("replies") else { return false };
        let text = crate::util::utf16_prefix(body.trim(), BODY_MAX);
        let rid = self.new_id();
        let at = self.now();
        let mut pairs = vec![
            ("author", LoroValue::from(self.user.as_str())), ("at", lnum(at)), ("body", LoroValue::from(text)),
            ("mentions", llist(mentions.iter().map(|x| LoroValue::from(x.as_str())).collect())), ("deleted", LoroValue::Null),
        ];
        if !images.is_empty() { pairs.push(("images", llist(images))); }
        replies.insert(&rid, lobj(pairs)).unwrap();
        self.comments.as_ref().unwrap().commit();
        true
    }
    /// Edits (or with `body` None deletes) the comment itself (`reply` None) or one of its replies.
    pub fn edit_comment(&mut self, thread: &str, reply: Option<&str>, body: Option<&str>, mentions: &[String]) {
        let Some(m) = self.thread(thread) else { return };
        let at = self.now();
        let by = lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(at))]);
        let text = crate::util::utf16_prefix(body.unwrap_or("").trim(), BODY_MAX);
        let ms = llist(mentions.iter().map(|x| LoroValue::from(x.as_str())).collect());
        match reply {
            None => match body {
                None => m.insert("deleted", by).unwrap(),
                Some(_) => { m.insert("body", text.as_str()).unwrap(); m.insert("mentions", ms).unwrap(); m.insert("editedAt", lnum(at)).unwrap(); }
            },
            Some(rid) => {
                let Some(ValueOrContainer::Container(Container::Map(replies))) = m.get("replies") else { return };
                let Some(LoroValue::Map(r)) = getv(&replies, rid) else { return };
                let mut pairs: Vec<(String, LoroValue)> = r.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                let set = |pairs: &mut Vec<(String, LoroValue)>, k: &str, v: LoroValue| { pairs.retain(|p| p.0 != k); pairs.push((k.to_string(), v)); };
                match body { None => set(&mut pairs, "deleted", by), Some(_) => { set(&mut pairs, "body", LoroValue::from(text)); set(&mut pairs, "mentions", ms); } }
                replies.insert(rid, LoroValue::Map(pairs.into())).unwrap();
            }
        }
        self.comments.as_ref().unwrap().commit();
    }
}

/// The pictures a message keeps: bare Chat Images names only, at most `chat_images::MAX`.
fn kept_images(images: &[String]) -> Vec<LoroValue> {
    images.iter().filter(|n| crate::chat_images::name_ok(n)).take(crate::chat_images::MAX).map(|n| LoroValue::from(n.as_str())).collect()
}

#[cfg(test)]
mod picture_tests {
    use super::*;

    fn fresh() -> Editor {
        let doc = loro::LoroDoc::new();
        doc.set_peer_id(1).unwrap();
        doc.get_map("meta").insert("bpm", 120).unwrap();
        doc.commit();
        Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
    }

    #[test]
    fn a_message_keeps_its_pictures_and_pictures_alone_are_a_message() {
        let mut e = fresh();
        let song = serde_json::json!({ "k": "song" });
        let pics = vec!["c1.png".to_string(), "../away.png".to_string(), "c1-1.jpg".to_string()];
        let id = e.add_comment_with(&song, "", &[], None, &pics).expect("pictures alone are a message");
        assert!(e.reply_with(&id, "and this", &[], &["r1.webp".to_string()]));
        assert!(!e.reply_with(&id, " ", &[], &["../x.png".to_string()]), "no words and no kept picture: nothing");
        assert!(e.add_comment_with(&song, "  ", &[], None, &[]).is_none());
        let t = crate::comments::read_comments(e.comments.as_ref().unwrap()).into_iter().find(|t| t.id == id).unwrap();
        assert_eq!(t.images, vec!["c1.png", "c1-1.jpg"], "a name that points elsewhere is never kept");
        assert_eq!(t.replies[0].images, vec!["r1.webp"]);
        // a message with none writes no key, so older readers see nothing new
        let plain = e.add_comment(&song, "hi", &[], None).unwrap();
        let raw = serde_json::to_value(e.comments.as_ref().unwrap().get_map("comments").get_deep_value()).unwrap();
        assert!(raw[&plain].get("images").is_none());
    }
}
