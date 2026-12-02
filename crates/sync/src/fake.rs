//! An in-process relay that speaks the real frames, with the checks the real
//! one makes (services/relay/src/room.rs `handle`): role, missing deps, peer
//! ownership, duplicates acked, presence forwarded. For tests and examples;
//! it is not a server.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use loro::awareness::EphemeralStore;
use loro::{ExportMode, LoroDoc, PeerID, VersionVector};
use tokio::sync::mpsc;

use crate::transport::{ConnectRequest, Connection, Incoming, Transport};
use crate::wire::{self, Reason, Role, ACK, JOIN, JOINED, PRESENCE, REJECT, UPDATE};
use crate::{Error, Result};

enum Out {
    Frame(Vec<u8>),
    Close(Option<u16>),
}

struct Conn {
    user: String,
    role: Role,
    key: String,
    out: mpsc::UnboundedSender<Out>,
    joined: bool,
}

#[derive(Default)]
struct State {
    doc: LoroDoc,
    kind_comments: bool,
    owners: HashMap<PeerID, String>,
    conns: HashMap<u64, Conn>,
    next: u64,
    presence: Option<EphemeralStore>,
    roles: HashMap<String, Role>,
    default_role: Option<Role>,
    refuse_connect: bool,
    hold_acks: bool,
    held: Vec<(u64, u32)>,
    /// Frames the client sent, by kind (for rate and batching checks).
    seen: Vec<(u8, u32, usize)>,
    /// Instant of each UPDATE frame as the server saw it.
    update_times: Vec<tokio::time::Instant>,
    joins: u32,
    requests: Vec<String>,
}

/// Cheap to clone; clones are the same relay.
#[derive(Clone)]
pub struct FakeRelay {
    s: Arc<Mutex<State>>,
}

impl Default for FakeRelay {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeRelay {
    pub fn new() -> FakeRelay {
        let s = State {
            doc: LoroDoc::new(),
            presence: Some(EphemeralStore::new(30_000)),
            ..Default::default()
        };
        s.doc.set_peer_id(1).ok(); // the server's own, never used for edits
        FakeRelay { s: Arc::new(Mutex::new(s)) }
    }

    /// The server's copy of the doc.
    pub fn doc(&self) -> LoroDoc {
        self.s.lock().unwrap().doc.clone()
    }
    pub fn set_role(&self, user: &str, role: Role) {
        self.s.lock().unwrap().roles.insert(user.into(), role);
    }
    /// Every connected socket closes (the real relay does this on a role change).
    pub fn kick_all(&self, code: Option<u16>) {
        let mut s = self.s.lock().unwrap();
        for c in s.conns.values() {
            let _ = c.out.send(Out::Close(code));
        }
        s.conns.clear();
    }
    /// Changes a user's role on sockets already open (the relay would close
    /// them and make the client rejoin; this lets a test see the Forbidden reject).
    pub fn demote(&self, user: &str, role: Role) {
        let mut s = self.s.lock().unwrap();
        s.roles.insert(user.into(), role);
        for c in s.conns.values_mut().filter(|c| c.user == user) {
            c.role = role;
        }
    }
    /// The server forgets its doc (a restore from backup): the next update
    /// from a client starts past what it has, which is MissingDeps.
    pub fn reset_doc(&self) {
        let mut s = self.s.lock().unwrap();
        s.doc = LoroDoc::new();
        s.doc.set_peer_id(1).ok();
        s.owners.clear();
    }
    /// New connections fail until `false`.
    pub fn refuse_connections(&self, refuse: bool) {
        self.s.lock().unwrap().refuse_connect = refuse;
    }
    /// Acks wait until `release_acks` (a slow database write).
    pub fn hold_acks(&self, hold: bool) {
        self.s.lock().unwrap().hold_acks = hold;
    }
    pub fn release_acks(&self) {
        let mut s = self.s.lock().unwrap();
        s.hold_acks = false;
        for (conn, seq) in std::mem::take(&mut s.held) {
            if let Some(c) = s.conns.get(&conn) {
                let _ = c.out.send(Out::Frame(wire::frame(ACK, seq, &[])));
            }
        }
    }
    pub fn joins(&self) -> u32 {
        self.s.lock().unwrap().joins
    }
    /// How many UPDATE frames clients sent.
    pub fn updates_seen(&self) -> usize {
        self.s.lock().unwrap().seen.iter().filter(|(k, _, _)| *k == UPDATE).count()
    }
    pub fn update_times(&self) -> Vec<tokio::time::Instant> {
        self.s.lock().unwrap().update_times.clone()
    }
    pub fn largest_update(&self) -> usize {
        self.s.lock().unwrap().seen.iter().filter(|(k, _, _)| *k == UPDATE).map(|(_, _, n)| *n).max().unwrap_or(0)
    }
    pub fn presence_frames(&self) -> usize {
        self.s.lock().unwrap().seen.iter().filter(|(k, _, _)| *k == PRESENCE).count()
    }
    /// The connect URLs seen, to check the query.
    pub fn requests(&self) -> Vec<String> {
        self.s.lock().unwrap().requests.clone()
    }
    pub fn presence(&self) -> HashMap<String, serde_json::Value> {
        let s = self.s.lock().unwrap();
        s.presence.as_ref().unwrap().get_all_states().into_iter().map(|(k, v)| (k, v.into())).collect()
    }
    /// A connection with its own server task, for a socket adapter
    /// (the WebSocket test server): frames in, frames and closes out.
    pub fn accept(&self, user: &str, key: &str, comments: bool) -> Session {
        let (out, rx) = mpsc::unbounded_channel();
        let mut s = self.s.lock().unwrap();
        s.kind_comments = comments;
        s.next += 1;
        let id = s.next;
        let role = s.roles.get(user).copied().or(s.default_role).unwrap_or(Role::Editor);
        s.conns.insert(id, Conn { user: user.into(), role, key: key.into(), out, joined: false });
        Session { relay: self.clone(), id, rx }
    }

    fn on_frame(&self, id: u64, data: &[u8]) {
        let Ok(f) = wire::parse_frame(data) else { return };
        let mut s = self.s.lock().unwrap();
        s.seen.push((f.kind, f.seq, f.body.len()));
        let Some(out) = s.conns.get(&id).map(|c| c.out.clone()) else { return };
        let send = |kind: u8, seq: u32, body: &[u8]| {
            let _ = out.send(Out::Frame(wire::frame(kind, seq, body)));
        };
        match f.kind {
            JOIN => {
                let Some(len) = f.body.get(..2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize) else { return };
                let token = std::str::from_utf8(f.body.get(2..2 + len).unwrap_or_default()).unwrap_or("").to_string();
                if token == "bad" {
                    send(REJECT, 0, &[Reason::Unauthorized.to_u8()]);
                    let _ = out.send(Out::Close(None));
                    s.conns.remove(&id);
                    return;
                }
                if !token.is_empty() {
                    s.conns.get_mut(&id).unwrap().user = token;
                }
                let vv = VersionVector::decode(&f.body[2 + len..]).unwrap_or_default();
                let mode = if vv.is_empty() { ExportMode::Snapshot } else { ExportMode::updates_owned(vv) };
                let missing = s.doc.export(mode).unwrap_or_default();
                let server_vv = s.doc.oplog_vv().encode();
                let (role, colour) = {
                    let n = s.conns.len() as u32;
                    let c = s.conns.get_mut(&id).unwrap();
                    c.joined = true;
                    (c.role, n - 1)
                };
                s.joins += 1;
                send(JOINED, 0, &wire::joined_body(role, colour, &server_vv, &missing));
                let all = s.presence.as_ref().unwrap().encode_all();
                if all.len() > 1 {
                    send(PRESENCE, 0, &all);
                }
            }
            UPDATE => {
                if !s.conns.get(&id).is_some_and(|c| c.joined) {
                    return;
                }
                s.update_times.push(tokio::time::Instant::now());
                let (user, role) = {
                    let c = &s.conns[&id];
                    (c.user.clone(), c.role)
                };
                let reject = |s: &State, r: Reason| {
                    let mut body = vec![r.to_u8()];
                    body.extend_from_slice(&s.doc.oplog_vv().encode());
                    send(REJECT, f.seq, &body);
                };
                let Ok(meta) = LoroDoc::decode_import_blob_meta(f.body, true) else {
                    reject(&s, Reason::Invalid);
                    return;
                };
                let have = s.doc.oplog_vv();
                let ack = |s: &mut State| {
                    if s.hold_acks {
                        s.held.push((id, f.seq));
                    } else {
                        send(ACK, f.seq, &[]);
                    }
                };
                if have.includes_vv(&meta.partial_end_vv) {
                    ack(&mut s);
                    return;
                }
                let allowed = if s.kind_comments { role.comments() } else { role.edits() };
                if !allowed {
                    reject(&s, Reason::Forbidden);
                    return;
                }
                for (peer, start) in meta.partial_start_vv.iter() {
                    if have.get(peer).copied().unwrap_or(0) < *start {
                        reject(&s, Reason::MissingDeps);
                        return;
                    }
                }
                if s.kind_comments && !comment_authors_ok(&s.doc, f.body, &user) {
                    reject(&s, Reason::Forbidden);
                    return;
                }
                for peer in meta.partial_end_vv.keys() {
                    if s.owners.get(peer).is_some_and(|o| *o != user) {
                        reject(&s, Reason::BadPeer);
                        return;
                    }
                }
                if s.doc.import(f.body).is_err() {
                    reject(&s, Reason::Invalid);
                    return;
                }
                for peer in meta.partial_end_vv.keys() {
                    s.owners.entry(*peer).or_insert_with(|| user.clone());
                }
                ack(&mut s);
                let fr = wire::frame(UPDATE, 0, f.body);
                for (cid, c) in &s.conns {
                    if *cid != id && c.joined {
                        let _ = c.out.send(Out::Frame(fr.clone()));
                    }
                }
            }
            PRESENCE => {
                if s.kind_comments || !s.conns.get(&id).is_some_and(|c| c.joined) {
                    return;
                }
                if s.presence.as_ref().unwrap().apply(f.body).is_ok() {
                    let fr = wire::frame(PRESENCE, 0, f.body);
                    for (cid, c) in &s.conns {
                        if *cid != id && c.joined {
                            let _ = c.out.send(Out::Frame(fr.clone()));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn leave(&self, id: u64) {
        let mut s = self.s.lock().unwrap();
        if let Some(c) = s.conns.remove(&id) {
            if !s.kind_comments {
                let p = s.presence.as_ref().unwrap();
                p.delete(&c.key);
                let gone = p.encode(&c.key);
                let fr = wire::frame(PRESENCE, 0, &gone);
                for c in s.conns.values() {
                    let _ = c.out.send(Out::Frame(fr.clone()));
                }
            }
        }
    }
}

/// One accepted connection: feed it frames, read what the relay sends back.
pub struct Session {
    relay: FakeRelay,
    id: u64,
    rx: mpsc::UnboundedReceiver<Out>,
}

/// What the relay sends to a client.
pub enum ServerMsg {
    Frame(Vec<u8>),
    Close(Option<u16>),
}

impl Session {
    pub fn frame_in(&self, data: &[u8]) {
        self.relay.on_frame(self.id, data);
    }
    pub async fn next(&mut self) -> Option<ServerMsg> {
        match self.rx.recv().await? {
            Out::Frame(f) => Some(ServerMsg::Frame(f)),
            Out::Close(c) => Some(ServerMsg::Close(c)),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.relay.leave(self.id);
    }
}

fn query(url: &str, name: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    // Values are percent-encoded by the client (relay.rs `enc`), as the real relay decodes them.
    q.split('&').find_map(|kv| kv.strip_prefix(&format!("{name}=")).map(|v| percent_encoding::percent_decode_str(v).decode_utf8_lossy().into_owned()))
}

#[async_trait]
impl Transport for FakeRelay {
    async fn connect(&self, req: &ConnectRequest) -> Result<Box<dyn Connection>> {
        {
            let mut s = self.s.lock().unwrap();
            s.requests.push(req.url.clone());
            if s.refuse_connect {
                return Err(Error::Network("connection refused".into()));
            }
        }
        let user = query(&req.url, "dev_user").unwrap_or_default();
        let key = query(&req.url, "key").unwrap_or_default();
        let comments = query(&req.url, "doc").as_deref() == Some("comments");
        let session = self.accept(&user, &key, comments);
        Ok(Box::new(MemConn { session }))
    }
}

struct MemConn {
    session: Session,
}

#[async_trait]
impl Connection for MemConn {
    async fn send(&mut self, data: Vec<u8>) -> Result<()> {
        self.session.frame_in(&data);
        Ok(())
    }
    async fn recv(&mut self) -> Incoming {
        match self.session.next().await {
            Some(ServerMsg::Frame(f)) => Incoming::Frame(f),
            Some(ServerMsg::Close(code)) => Incoming::Closed { code },
            None => Incoming::Closed { code: None },
        }
    }
    async fn close(&mut self) {}
}

/// The relay's `comment_rules_ok` for new things: a thread or reply that the update adds is written by the sender's
/// account (services/relay/src/room.rs).
fn comment_authors_ok(doc: &LoroDoc, update: &[u8], user: &str) -> bool {
    use loro::LoroValue;
    type Thread = (String, LoroValue, Vec<(String, LoroValue)>);
    fn threads(d: &LoroDoc) -> Vec<Thread> {
        let LoroValue::Map(all) = d.get_map("comments").get_deep_value() else { return vec![] };
        all.iter().map(|(id, t)| {
            let rs = match t { LoroValue::Map(m) => match m.get("replies") { Some(LoroValue::Map(r)) => r.iter().map(|(k, v)| (k.clone(), v.clone())).collect(), _ => vec![] }, _ => vec![] };
            (id.clone(), t.clone(), rs)
        }).collect()
    }
    fn author(v: &LoroValue) -> Option<String> {
        match v { LoroValue::Map(m) => match m.get("author") { Some(LoroValue::String(a)) => Some(a.to_string()), _ => None }, _ => None }
    }
    let before = threads(doc);
    let fork = doc.fork();
    if fork.import(update).is_err() { return true; } // the import check answers Invalid
    for (id, t, replies) in threads(&fork) {
        let old = before.iter().find(|(i, _, _)| *i == id);
        if old.is_none() && author(&t).as_deref() != Some(user) { return false; }
        for (rid, r) in replies {
            let seen = old.is_some_and(|(_, _, rs)| rs.iter().any(|(k, _)| *k == rid));
            if !seen && author(&r).as_deref() != Some(user) { return false; }
        }
    }
    true
}
