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
