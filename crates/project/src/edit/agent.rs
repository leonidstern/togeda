//! What the agents' commands write that the page's own actions don't: comments and replies under an agent's name
//! (togeda headless comments.ts) and mix groups (model.ts addMixGroup, deleteMixGroup).
use super::*;
use crate::util::utf16_prefix;

/// A comment or reply id as comments.ts `newId` makes it: 8 base-36 random characters then the time in base 36.
pub fn comment_id(now: f64) -> String {
    fn b36(mut n: u64) -> String {
        if n == 0 { return "0".into(); }
        let mut s = vec![];
        while n > 0 { s.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]); n /= 36; }
        s.reverse();
        String::from_utf8(s).unwrap()
    }
    let mut b = [0u8; 8];
    getrandom::getrandom(&mut b).expect("random");
    let r = u64::from_le_bytes(b) % 36u64.pow(8);
    let mut head = b36(r);
    while head.len() < 8 { head.insert(0, '0'); }
    format!("{head}{}", b36(now as u64))
}

impl Editor {
    fn thread_map(&self, id: &str) -> Result<LoroMap> {
        let found = self.comments.as_ref().and_then(|c| match c.get_map("comments").get(id) { Some(ValueOrContainer::Container(Container::Map(m))) => Some(m), _ => None });
        found.ok_or_else(|| crate::link::CliError("not_found", format!("no comment \"{id}\" (togeda comments lists them)")).into())
    }
    /// A new comment from an agent (comments.ts addComment). Returns its id.
    pub fn agent_comment(&mut self, by: &str, body: &str, anchor: &Value, suggest: bool) -> Result<String> {
        let text = utf16_prefix(crate::comments::unescape_agent(body).trim(), 4000);
        if text.is_empty() { return Err(crate::link::CliError("usage", "comment: some words to say".into()).into()); }
        let id = comment_id(self.now());
        let at = self.now();
        let heard = llist(self.doc.state_frontiers().iter().map(|f| lobj(vec![("peer", LoroValue::from(f.peer.to_string())), ("counter", LoroValue::I64(f.counter as i64))])).collect());
        let doc = self.comments_doc();
        let m = doc.get_map("comments").insert_container(&id, LoroMap::new())?;
        m.insert("author", format!("agent:{by}"))?;
        m.insert("at", lnum(at))?;
        m.insert("body", text.as_str())?;
        m.insert("mentions", llist(vec![]))?;
        m.insert("anchor", lv(anchor))?;
        m.insert("resolved", LoroValue::Null)?;
        m.insert("editedAt", LoroValue::Null)?;
        m.insert("deleted", LoroValue::Null)?;
        m.insert("heard", heard)?;
        if suggest { m.insert("suggest", true)?; }
        m.insert_container("replies", LoroMap::new())?;
        doc.commit();
        Ok(id)
    }
    /// An answer in a thread under the agent's name (comments.ts replyTo).
    pub fn agent_reply(&mut self, by: &str, id: &str, body: &str, resolve: bool, choices: &[(String, Option<String>)], recommend: Option<usize>) -> Result<String> {
        let text = utf16_prefix(crate::comments::unescape_agent(body).trim(), 4000);
        if text.is_empty() { return Err(crate::link::CliError("usage", "reply: some words to say".into()).into()); }
        if choices.len() == 1 || choices.len() > 6 { return Err(crate::link::usage("reply: 2 to 6 --choice")); }
        if !choices.is_empty() && resolve { return Err(crate::link::usage("reply: a question with choices stays open (no --done)")); }
        let t = self.thread_map(id)?;
        let at = self.now();
        let rid = comment_id(at);
        let replies = match t.get("replies") { Some(ValueOrContainer::Container(Container::Map(r))) => r, _ => t.insert_container("replies", LoroMap::new())? };
        let mut v = vec![("author", LoroValue::from(format!("agent:{by}"))), ("at", lnum(at)), ("body", LoroValue::from(text)), ("mentions", llist(vec![])), ("deleted", LoroValue::Null)];
        if !choices.is_empty() {
            let clean = |l: &str| clean_choice(&crate::comments::unescape_agent(l));
            v.push(("choices", llist(choices.iter().map(|(l, h)| {
                let mut p = vec![("label", LoroValue::from(clean(l)))];
                if let Some(h) = h.as_ref().filter(|h| !h.is_empty()) { p.push(("hint", LoroValue::from(utf16_prefix(&crate::comments::unescape_agent(h), 120)))); }
                lobj(p)
            }).collect())));
            if let Some(r) = recommend { v.push(("recommend", LoroValue::I64(r as i64))); }
        }
        replies.insert(&rid, lobj(v))?;
        t.insert("progress", LoroValue::Null)?;
        // A question is for the person to see: a resolved thread opens again.
        if !choices.is_empty() { t.insert("resolved", LoroValue::Null)?; }
        if resolve { t.insert("resolved", lobj(vec![("by", LoroValue::from(format!("agent:{by}"))), ("at", lnum(self.now()))]))?; }
        self.comments.as_ref().unwrap().commit();
        Ok(format!("replied to {id}{}", if resolve { " and resolved it".to_string() } else if !choices.is_empty() { format!(", asking {} choices", choices.len()) } else { String::new() }))
    }
    /// Finds a comment or a reply by id: its thread's map and, for a reply, the reply's id. A deleted one isn't found.
    fn find_comment(&self, id: &str) -> Result<(LoroMap, Option<String>)> {
        let gone = |v: Option<LoroValue>| v.is_some_and(|d| !matches!(d, LoroValue::Null | LoroValue::Bool(false)));
        if let Ok(t) = self.thread_map(id) {
            if !gone(getv(&t, "deleted")) { return Ok((t, None)); }
        }
        if let Some(c) = self.comments.as_ref() {
            let comments = c.get_map("comments");
            let ids: Vec<String> = comments.keys().map(|k| k.to_string()).collect();
            for tid in ids {
                let Some(ValueOrContainer::Container(Container::Map(t))) = comments.get(&tid) else { continue };
                if gone(getv(&t, "deleted")) { continue; }
                let Some(ValueOrContainer::Container(Container::Map(replies))) = t.get("replies") else { continue };
                if let Some(LoroValue::Map(r)) = getv(&replies, id) {
                    if !gone(r.get("deleted").cloned()) { return Ok((t, Some(id.to_string()))); }
                }
            }
        }
        Err(crate::link::CliError("not_found", format!("no comment \"{id}\" (togeda comments lists them)")).into())
    }
    /// The agent's own comment or reply `id`, else a `locked` error naming whose it is.
    fn own_comment(&self, by: &str, id: &str) -> Result<(LoroMap, Option<String>)> {
        let (t, rid) = self.find_comment(id)?;
        let author = match &rid {
            None => getstr(&t, "author"),
            Some(r) => match t.get("replies") { Some(ValueOrContainer::Container(Container::Map(rs))) => match getv(&rs, r) { Some(LoroValue::Map(m)) => match m.get("author") { Some(LoroValue::String(a)) => Some(a.to_string()), _ => None }, _ => None }, _ => None },
        }.unwrap_or_default();
        let me = format!("agent:{by}");
        if author != me {
            let who = if author.is_empty() { "a person's".to_string() } else if let Some(n) = author.strip_prefix("agent:") { format!("agent {n}'s") } else { format!("{author}'s") };
            return Err(crate::link::CliError("locked", format!("{} {id} is {who}: an agent changes only its own comments and replies (you are {me})", if rid.is_some() { "reply" } else { "comment" })).into());
        }
        Ok((t, rid))
    }
    /// Edits the agent's own comment or reply `id` (`comment --edit`). Returns what it did.
    pub fn agent_edit(&mut self, by: &str, id: &str, body: &str) -> Result<String> {
        let text = utf16_prefix(crate::comments::unescape_agent(body).trim(), 4000);
        if text.is_empty() { return Err(crate::link::usage("comment --edit <id>: the new words")); }
        let (t, rid) = self.own_comment(by, id)?;
        let at = self.now();
        match rid {
            None => { t.insert("body", text.as_str())?; t.insert("editedAt", lnum(at))?; }
            Some(rid) => {
                let Some(ValueOrContainer::Container(Container::Map(replies))) = t.get("replies") else { unreachable!() };
                let Some(LoroValue::Map(r)) = getv(&replies, &rid) else { unreachable!() };
                let mut pairs: Vec<(String, LoroValue)> = r.iter().filter(|(k, _)| k.as_str() != "body").map(|(k, v)| (k.clone(), v.clone())).collect();
                pairs.push(("body".into(), LoroValue::from(text.as_str())));
                replies.insert(&rid, LoroValue::Map(pairs.into()))?;
            }
        }
        self.comments.as_ref().unwrap().commit();
        Ok(format!("edited {id}"))
    }
    /// Deletes the agent's own comment (with its replies) or reply `id` (`comment --delete`), as the app's delete does.
    pub fn agent_delete(&mut self, by: &str, id: &str) -> Result<String> {
        let (t, rid) = self.own_comment(by, id)?;
        let gone = lobj(vec![("by", LoroValue::from(format!("agent:{by}"))), ("at", lnum(self.now()))]);
        match rid {
            None => t.insert("deleted", gone)?,
            Some(rid) => {
                let Some(ValueOrContainer::Container(Container::Map(replies))) = t.get("replies") else { unreachable!() };
                let Some(LoroValue::Map(r)) = getv(&replies, &rid) else { unreachable!() };
                let mut pairs: Vec<(String, LoroValue)> = r.iter().filter(|(k, _)| k.as_str() != "deleted").map(|(k, v)| (k.clone(), v.clone())).collect();
                pairs.push(("deleted".into(), gone));
                replies.insert(&rid, LoroValue::Map(pairs.into()))?;
            }
        }
        self.comments.as_ref().unwrap().commit();
        Ok(format!("deleted {id}"))
    }
    /// Opens a resolved thread again (`reply --reopen`): true when it was resolved.
    pub fn agent_reopen(&mut self, id: &str) -> Result<bool> {
        let t = self.thread_map(id)?;
        if !getv(&t, "resolved").is_some_and(|r| !matches!(r, LoroValue::Null)) { return Ok(false); }
        t.insert("resolved", LoroValue::Null)?;
        self.comments.as_ref().unwrap().commit();
        Ok(true)
    }
    /// What the agent is on in a thread (`reply --progress`).
    pub fn agent_progress(&mut self, by: &str, id: &str, text: &str) -> Result<String> {
        let line = utf16_prefix(crate::comments::unescape_agent(text).trim(), 300);
        if line.is_empty() { return Err(crate::link::usage("reply --progress: what you're on now")); }
        let t = self.thread_map(id)?;
        let at = self.now();
        t.insert("progress", lobj(vec![("by", LoroValue::from(format!("agent:{by}"))), ("text", LoroValue::from(line.as_str())), ("at", lnum(at))]))?;
        self.comments.as_ref().unwrap().commit();
        Ok(format!("progress on {id}: {line}"))
    }

    // ---------- mix groups ----------

    /// A new mix group with these tracks in it. Returns its id.
    pub fn add_mix_group(&mut self, ids: &[String], name: &str) -> Option<String> {
        let song = self.song();
        let picked: Vec<&Track> = song.tracks.iter().filter(|t| ids.contains(&t.id)).collect();
        if picked.is_empty() { return None; }
        let id = self.new_id();
        self.doc.get_map("mixGroups").insert(&id, lobj(vec![("name", LoroValue::from(name)), ("color", LoroValue::I64(picked[0].color)), ("on", LoroValue::Bool(true))])).unwrap();
        for t in &picked { if let Some(n) = self.node(&t.id) { self.data(n).insert("mix", id.as_str()).unwrap(); } }
        self.commit();
        Some(id)
    }
    /// Turns a mix group on or off, or renames it (model.ts setMixGroup).
    pub fn set_mix_group(&mut self, id: &str, name: Option<&str>, on: Option<bool>) {
        let song = self.song();
        let Some(g) = song.mix_groups.iter().find(|g| g.id == id) else { return };
        self.doc.get_map("mixGroups").insert(id, lobj(vec![("name", LoroValue::from(name.unwrap_or(g.name.as_str()))), ("color", LoroValue::I64(g.color)), ("on", LoroValue::Bool(on.unwrap_or(g.on)))])).unwrap();
        self.commit();
    }
    /// Track `id` into mix group `group` (None: out of its group; model.ts setMix).
    pub fn set_mix(&mut self, id: &str, group: Option<&str>) {
        let Some(n) = self.node(id) else { return };
        if group.is_some_and(|g| !self.song().mix_groups.iter().any(|x| x.id == g)) { return; }
        match group { Some(g) => self.data(n).insert("mix", g).unwrap(), None => self.data(n).insert("mix", LoroValue::Null).unwrap() }
        self.commit();
    }
    /// The tracks in mix group `id`, in track order.
    pub fn mix_members(song: &Song, id: &str) -> Vec<String> { song.tracks.iter().filter(|t| t.mix.as_deref() == Some(id)).map(|t| t.id.clone()).collect() }
    pub fn delete_mix_group(&mut self, id: &str) {
        let song = self.song();
        let Some(g) = song.mix_groups.iter().find(|g| g.id == id) else { return };
        self.doc.get_map("mixGroups").insert(id, lobj(vec![("name", LoroValue::from(g.name.as_str())), ("color", LoroValue::I64(g.color)), ("on", LoroValue::Bool(g.on)), ("deleted", LoroValue::Bool(true))])).unwrap();
        for t in song.tracks.iter().filter(|t| t.mix.as_deref() == Some(id)) { if let Some(n) = self.node(&t.id) { self.data(n).insert("mix", LoroValue::Null).unwrap(); } }
        self.commit();
    }
}

/// A choice's label without a letter or number prefix ("A: Left", "b) Right", "3. Mid"), cut at 200 units.
/// /^\s*(?:[A-Fa-f]|[1-6])\s*[:.)]\s+/
pub fn clean_choice(l: &str) -> String {
    let t = l.trim_start();
    let mut cs = t.chars();
    if let Some(c) = cs.next() {
        if matches!(c, 'A'..='F' | 'a'..='f' | '1'..='6') {
            let rest = cs.as_str().trim_start();
            if let Some(r) = rest.strip_prefix([':', '.', ')']) {
                if r.starts_with(char::is_whitespace) { return utf16_prefix(r.trim_start(), 200); }
            }
        }
    }
    utf16_prefix(l, 200)
}
