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
        if body.trim().is_empty() && voice.is_none() { return None; }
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
    pub fn reply(&mut self, id: &str, body: &str, mentions: &[String]) -> bool {
        if body.trim().is_empty() { return false; }
        let Some(t) = self.thread(id) else { return false };
        let Some(ValueOrContainer::Container(Container::Map(replies))) = t.get("replies") else { return false };
        let text = crate::util::utf16_prefix(body.trim(), BODY_MAX);
        let rid = self.new_id();
        let at = self.now();
        replies.insert(&rid, lobj(vec![
            ("author", LoroValue::from(self.user.as_str())), ("at", lnum(at)), ("body", LoroValue::from(text)),
            ("mentions", llist(mentions.iter().map(|x| LoroValue::from(x.as_str())).collect())), ("deleted", LoroValue::Null),
        ])).unwrap();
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
