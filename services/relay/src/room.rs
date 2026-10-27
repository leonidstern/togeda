//! Rooms (CD-53 to CD-57). One room per project holds the Loro doc in
//! memory. Every update is validated, imported, written to Postgres, and
//! only then forwarded to the other clients and acked to its sender.
//! Presence is forwarded at once and never stored (CD-44, CD-47).
//! The comments doc has its own room with per-comment rules (CD-90). The
//! project room cuts auto versions (CD-70).

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use axum::extract::ws::Message;
use loro::awareness::EphemeralStore;
use loro::{ExportMode, LoroDoc, LoroMap, LoroValue, VersionVector};
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot};

use crate::proto::{frame, Reason, ACK, BLOB, JOINED, PRESENCE, REJECT, UPDATE};
use common::auth::Role;

/// The genesis peer (CD-15). Clients may never write as this peer.
pub const SYS_PEER: u64 = 1;
const COLOURS: u32 = 12;

/// How often a room checks for a version to cut and for idleness.
#[cfg(not(test))]
pub const TICK: Duration = Duration::from_secs(10);
#[cfg(test)]
pub const TICK: Duration = Duration::from_millis(100);
/// CD-70: an auto version after this long with no edits by anyone ...
#[cfg(not(test))]
const QUIET: Duration = Duration::from_secs(120);
#[cfg(test)]
const QUIET: Duration = Duration::from_millis(300);
/// ... or after this long of continuous editing.
const BUSY: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocKind {
    Project,
    Comments,
}

impl DocKind {
    pub fn parse(s: &str) -> Option<DocKind> {
        match s {
            "" | "project" => Some(DocKind::Project),
            "comments" => Some(DocKind::Comments),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DocKind::Project => "project",
            DocKind::Comments => "comments",
        }
    }
}

// ---------- Postgres writer (group commit, CD-54) ----------

pub struct WriteReq {
    project: String,
    doc: DocKind,
    epoch: i64,
    seq: i64,
    peer: u64,
    user: Option<String>,
    bytes: Vec<u8>,
    new_peers: Vec<u64>,
    done: oneshot::Sender<Result<(), String>>,
}

/// Drains every queued write into one transaction, so all rooms on the node
/// share one commit while the previous one is in flight. A write whose room
/// lease has moved on inserts nothing and fails alone (CD-57).
pub async fn writer(db: PgPool, mut rx: mpsc::UnboundedReceiver<WriteReq>) {
    while let Some(first) = rx.recv().await {
        let mut batch = vec![first];
        while let Ok(more) = rx.try_recv() {
            batch.push(more);
        }
        let result: Result<Vec<bool>, sqlx::Error> = async {
            let mut tx = db.begin().await?;
            let mut leased = Vec::with_capacity(batch.len());
            for w in &batch {
                if let Some(user) = &w.user {
                    for p in &w.new_peers {
                        sqlx::query(
                            "insert into peers (project, peer, \"user\") values ($1::uuid, $2, $3::uuid)
                             on conflict do nothing",
                        )
                        .bind(&w.project)
                        .bind(*p as i64)
                        .bind(user)
                        .execute(&mut *tx)
                        .await?;
                    }
                }
                let r = sqlx::query(
                    "insert into update_log (project, doc, seq, epoch, peer, bytes)
                     select $1::uuid, $6::doc_kind, $2, $3, $4, $5
                     where exists (select 1 from room_leases
                                   where project = $1::uuid and doc = $6::doc_kind and epoch = $3)",
                )
                .bind(&w.project)
                .bind(w.seq)
                .bind(w.epoch)
                .bind(w.peer as i64)
                .bind(&w.bytes)
                .bind(w.doc.as_str())
                .execute(&mut *tx)
                .await?;
                leased.push(r.rows_affected() == 1);
                if w.doc == DocKind::Project && w.user.is_some() {
                    sqlx::query("update projects set edited_at = now() where id = $1::uuid")
                        .bind(&w.project)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            tx.commit().await?;
            Ok(leased)
        }
        .await;
        match result {
            Ok(leased) => {
                for (w, ok) in batch.into_iter().zip(leased) {
                    let _ = w
                        .done
                        .send(if ok { Ok(()) } else { Err("lease lost".into()) });
                }
            }
            Err(e) => {
                for w in batch {
                    let _ = w.done.send(Err(e.to_string()));
                }
            }
        }
    }
}

// ---------- Room ----------

/// An edit to a fork of a room's doc (see `RoomMsg::Edit`).
pub type EditFn = Box<dyn FnOnce(&LoroDoc) -> Result<(), String> + Send>;

pub enum RoomMsg {
    Join {
        conn: u64,
        user: String,
        role: Role,
        key: String,
        vv: Vec<u8>,
        out: mpsc::UnboundedSender<Message>,
    },
    Update {
        conn: u64,
        seq: u32,
        bytes: Vec<u8>,
    },
    Presence {
        conn: u64,
        bytes: Vec<u8>,
    },
    Leave {
        conn: u64,
    },
    /// A blob state change from media-jobs, forwarded to every connection.
    Blob {
        json: String,
    },
    /// Roles or the share link changed: every connection rejoins (CD-91).
    Rejoin,
    /// Runs on the room's current doc (MCP reads).
    Read {
        read: Box<dyn FnOnce(&LoroDoc) + Send>,
    },
    /// A change the relay makes for a user (MCP): `edit` runs on a fork,
    /// and the result goes through the same checks as a client's update.
    Edit {
        user: String,
        role: Role,
        edit: EditFn,
        done: oneshot::Sender<Result<(), String>>,
    },
}

struct Conn {
    user: String,
    role: Role,
    key: String,
    colour: u32,
    out: mpsc::UnboundedSender<Message>,
}

pub struct Room {
    pub project: String,
    pub kind: DocKind,
    db: PgPool,
    doc: LoroDoc,
    presence: EphemeralStore,
    peers: HashMap<u64, String>,
    last_colour: HashMap<String, u32>,
    conns: HashMap<u64, Conn>,
    epoch: i64,
    next_seq: i64,
    writes: mpsc::UnboundedSender<WriteReq>,
    /// Edits since the last version, per user, for the next auto version.
    edits: BTreeMap<String, u32>,
    first_edit: Option<tokio::time::Instant>,
    last_edit: tokio::time::Instant,
    /// Peers for edits the relay makes for a user (MCP).
    local_peers: HashMap<String, u64>,
}

impl Room {
    /// Takes the lease (bumping its epoch), then loads the update log (CD-57).
    pub async fn load(
        project: String,
        kind: DocKind,
        node: &str,
        db: &PgPool,
        writes: mpsc::UnboundedSender<WriteReq>,
    ) -> Result<Room, String> {
        let err = |e: sqlx::Error| e.to_string();
        let epoch: i64 = sqlx::query_scalar(
            "insert into room_leases (project, doc, node, epoch) values ($1::uuid, $3::doc_kind, $2, 1)
             on conflict (project, doc) do update set node = excluded.node, epoch = room_leases.epoch + 1
             returning epoch",
        )
        .bind(&project)
        .bind(node)
        .bind(kind.as_str())
        .fetch_one(db)
        .await
        .map_err(err)?;
        let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
            "select seq, bytes from update_log where project = $1::uuid and doc = $2::doc_kind order by seq",
        )
        .bind(&project)
        .bind(kind.as_str())
        .fetch_all(db)
        .await
        .map_err(err)?;
        let doc = LoroDoc::new();
        let blobs: Vec<Vec<u8>> = rows.iter().map(|(_, b)| b.clone()).collect();
        if !blobs.is_empty() {
            doc.import_batch(&blobs).map_err(|e| e.to_string())?;
        }
        let peers: Vec<(i64, String)> =
            sqlx::query_as("select peer, \"user\"::text from peers where project = $1::uuid")
                .bind(&project)
                .fetch_all(db)
                .await
                .map_err(err)?;
        let mut room = Room {
            project,
            kind,
            db: db.clone(),
            doc,
            presence: EphemeralStore::new(30_000),
            peers: peers.into_iter().map(|(p, u)| (p as u64, u)).collect(),
            last_colour: HashMap::new(),
            conns: HashMap::new(),
            epoch,
            next_seq: rows.last().map_or(1, |(s, _)| s + 1),
            writes,
            edits: BTreeMap::new(),
            first_edit: None,
            last_edit: tokio::time::Instant::now(),
            local_peers: HashMap::new(),
        };
        if rows.is_empty() && kind == DocKind::Project {
            room.genesis().await?;
        }
        tracing::info!(project = %room.project, updates = rows.len(), epoch, "room loaded");
        Ok(room)
    }

    /// CD-15: master plus four audio tracks, 120 BPM, 4/4, 48 kHz, from one fixed peer.
    async fn genesis(&mut self) -> Result<(), String> {
        let e = |e: loro::LoroError| e.to_string();
        self.doc.set_peer_id(SYS_PEER).map_err(e)?;
        let meta = self.doc.get_map("meta");
        meta.insert("schema", 1).map_err(e)?;
        meta.insert("ppq", 960).map_err(e)?;
        meta.insert("rate", 48000).map_err(e)?;
        meta.insert("bpm", 120).map_err(e)?;
        meta.insert("sig", vec![LoroValue::from(4), LoroValue::from(4)])
            .map_err(e)?;
        let tree = self.doc.get_tree("structure");
        let master = tree.create(None).map_err(e)?;
        let data: LoroMap = tree.get_meta(master).map_err(e)?;
        data.insert("kind", "master").map_err(e)?;
        data.insert("name", "Master").map_err(e)?;
        meta.insert("masterId", master.to_string()).map_err(e)?;
        for (i, name) in ["Drums", "Bass", "Keys", "Vocals"].iter().enumerate() {
            let id = tree.create(None).map_err(e)?;
            let d: LoroMap = tree.get_meta(id).map_err(e)?;
            d.insert("kind", "audio").map_err(e)?;
            d.insert("name", *name).map_err(e)?;
            d.insert("color", i as i64 * 3).map_err(e)?;
            d.insert("volumeDb", 0.0).map_err(e)?;
            d.insert("pan", 0.0).map_err(e)?;
            d.insert("mute", false).map_err(e)?;
        }
        self.doc.set_next_commit_origin("sys:genesis");
        self.doc.commit();
        let bytes = self
            .doc
            .export(ExportMode::all_updates())
            .map_err(|e| e.to_string())?;
        self.durable_write(SYS_PEER, None, bytes, vec![]).await
    }

    async fn durable_write(
        &mut self,
        peer: u64,
        user: Option<String>,
        bytes: Vec<u8>,
        new_peers: Vec<u64>,
    ) -> Result<(), String> {
        let (done, wait) = oneshot::channel();
        let seq = self.next_seq;
        self.next_seq += 1;
        let req = WriteReq {
            project: self.project.clone(),
            doc: self.kind,
            epoch: self.epoch,
            seq,
            peer,
            user,
            bytes,
            new_peers,
            done,
        };
        self.writes
            .send(req)
            .map_err(|_| "writer gone".to_string())?;
        wait.await.map_err(|_| "writer gone".to_string())?
    }

    fn send(&self, conn: u64, msg: Message) {
        if let Some(c) = self.conns.get(&conn) {
            let _ = c.out.send(msg);
        }
    }

    fn broadcast(&self, except: u64, msg: &Message) {
        for (id, c) in &self.conns {
            if *id != except {
                let _ = c.out.send(msg.clone());
            }
        }
    }

    fn reject(&self, conn: u64, seq: u32, reason: Reason) {
        let mut body = vec![reason as u8];
        body.extend_from_slice(&self.doc.oplog_vv().encode());
        self.send(conn, frame(REJECT, seq, &body));
    }

    /// CD-48: lowest free colour, preferring the user's colour from last time.
    fn pick_colour(&self, user: &str) -> u32 {
        let used: Vec<u32> = self.conns.values().map(|c| c.colour).collect();
        if let Some(c) = self.last_colour.get(user) {
            if !used.contains(c) {
                return *c;
            }
        }
        (0..COLOURS)
            .find(|c| !used.contains(c))
            .unwrap_or(self.conns.len() as u32 % COLOURS)
    }

    /// Returns false when the room must be dropped and reloaded from Postgres.
    pub async fn handle(&mut self, msg: RoomMsg) -> bool {
        match msg {
            RoomMsg::Join {
                conn,
                user,
                role,
                key,
                vv,
                out,
            } => {
                let colour = self.pick_colour(&user);
                self.last_colour.insert(user.clone(), colour);
                self.conns.insert(
                    conn,
                    Conn {
                        user,
                        role,
                        key,
                        colour,
                        out,
                    },
                );
                let client_vv = VersionVector::decode(&vv).unwrap_or_default();
                let missing = self
                    .doc
                    .export(ExportMode::updates(&client_vv))
                    .unwrap_or_default();
                let server_vv = self.doc.oplog_vv().encode();
                let mut body = Vec::new();
                body.push(role as u8);
                body.extend_from_slice(&colour.to_be_bytes());
                body.extend_from_slice(&(server_vv.len() as u32).to_be_bytes());
                body.extend_from_slice(&server_vv);
                body.extend_from_slice(&missing);
                self.send(conn, frame(JOINED, 0, &body));
                let all = self.presence.encode_all();
                if all.len() > 1 {
                    self.send(conn, frame(PRESENCE, 0, &all));
                }
            }
            RoomMsg::Update { conn, seq, bytes } => {
                let Some((user, role)) = self.conns.get(&conn).map(|c| (c.user.clone(), c.role))
                else {
                    return true;
                };
                match self.apply(&user, role, &bytes).await {
                    Applied::Done => {
                        self.broadcast(conn, &frame(UPDATE, 0, &bytes));
                        self.send(conn, frame(ACK, seq, &[]));
                    }
                    // A client's catch-up after join, or a resend after a lost ack.
                    Applied::Nothing => self.send(conn, frame(ACK, seq, &[])),
                    Applied::Reject(r) => self.reject(conn, seq, r),
                    Applied::Lost => return false,
                }
            }
            RoomMsg::Read { read } => read(&self.doc),
            RoomMsg::Edit {
                user,
                role,
                edit,
                done,
            } => {
                let peer = *self
                    .local_peers
                    .entry(user.clone())
                    .or_insert_with(new_peer);
                let fork = self.doc.fork();
                let made = fork
                    .set_peer_id(peer)
                    .map_err(|e| e.to_string())
                    .and_then(|_| edit(&fork));
                let bytes = match made {
                    Ok(()) => {
                        fork.set_next_commit_origin("mcp");
                        fork.commit();
                        fork.export(ExportMode::updates(&self.doc.oplog_vv()))
                            .unwrap_or_default()
                    }
                    Err(e) => {
                        let _ = done.send(Err(e));
                        return true;
                    }
                };
                let result = match self.apply(&user, role, &bytes).await {
                    Applied::Done => {
                        self.broadcast(0, &frame(UPDATE, 0, &bytes));
                        Ok(())
                    }
                    Applied::Nothing => Ok(()),
                    Applied::Reject(Reason::Forbidden) => Err("not allowed".to_string()),
                    Applied::Reject(_) => Err("the change was refused".to_string()),
                    Applied::Lost => {
                        let _ = done.send(Err("could not save, try again".into()));
                        return false;
                    }
                };
                let _ = done.send(result);
            }
            RoomMsg::Presence { conn, bytes } => {
                if self.kind == DocKind::Project && self.presence.apply(&bytes).is_ok() {
                    self.broadcast(conn, &frame(PRESENCE, 0, &bytes));
                }
            }
            RoomMsg::Blob { json } => {
                self.broadcast(0, &frame(BLOB, 0, json.as_bytes()));
            }
            RoomMsg::Rejoin => {
                // Leave messages for these connections find nothing; their
                // presence times out on the other clients.
                self.close_all();
                self.conns.clear();
            }
            RoomMsg::Leave { conn } => {
                if let Some(c) = self.conns.remove(&conn) {
                    self.presence.delete(&c.key);
                    let gone = self.presence.encode(&c.key);
                    self.broadcast(conn, &frame(PRESENCE, 0, &gone));
                }
            }
        }
        true
    }

    /// Closes every socket so clients reconnect and resend their unacked changes.
    pub fn close_all(&self) {
        for c in self.conns.values() {
            let _ = c.out.send(Message::Close(None));
        }
    }
}

/// What became of an update.
enum Applied {
    Done,
    /// The server already had all of it.
    Nothing,
    Reject(Reason),
    /// Imported but not written: the room must be dropped and reloaded.
    Lost,
}

/// A random peer for edits the relay makes for a user (MCP), kept per user
/// while the room is loaded. Never the genesis peer.
fn new_peer() -> u64 {
    let mut b = [0u8; 8];
    getrandom::getrandom(&mut b).expect("random peer");
    (u64::from_be_bytes(b) >> 12).max(SYS_PEER + 1)
}

impl Room {
    /// Validates, imports and durably writes one update (CD-53 to CD-56,
    /// CD-90). The caller forwards and acks it.
    async fn apply(&mut self, user: &str, role: Role, bytes: &[u8]) -> Applied {
        let Ok(meta) = LoroDoc::decode_import_blob_meta(bytes, true) else {
            return Applied::Reject(Reason::Invalid);
        };
        let have = self.doc.oplog_vv();
        if have.includes_vv(&meta.partial_end_vv) {
            return Applied::Nothing;
        }
        let allowed = match self.kind {
            DocKind::Project => role.edits(),
            DocKind::Comments => role.comments(),
        };
        if !allowed {
            return Applied::Reject(Reason::Forbidden);
        }
        // CD-56: the update must start where the server's copy of each peer ends.
        for (peer, start) in meta.partial_start_vv.iter() {
            if have.get(peer).copied().unwrap_or(0) < *start {
                return Applied::Reject(Reason::MissingDeps);
            }
        }
        // CD-55: a peer belongs to the first user who sent it.
        let mut new_peers = Vec::new();
        for peer in meta.partial_end_vv.keys() {
            match self.peers.get(peer) {
                _ if *peer == SYS_PEER => return Applied::Reject(Reason::BadPeer),
                Some(owner) if owner != user => return Applied::Reject(Reason::BadPeer),
                Some(_) => {}
                None => new_peers.push(*peer),
            }
        }
        if self.kind == DocKind::Comments && !self.comment_rules_ok(user, role, bytes) {
            return Applied::Reject(Reason::Forbidden);
        }
        if self.doc.import(bytes).is_err() {
            return Applied::Reject(Reason::Invalid);
        }
        let author = meta.partial_end_vv.keys().next().copied().unwrap_or(0);
        if let Err(e) = self
            .durable_write(
                author,
                Some(user.to_string()),
                bytes.to_vec(),
                new_peers.clone(),
            )
            .await
        {
            // The doc now holds ops Postgres lacks: drop the room. Nothing was forwarded.
            tracing::error!(project = %self.project, "write failed: {e}");
            return Applied::Lost;
        }
        for p in new_peers {
            self.peers.insert(p, user.to_string());
        }
        if self.kind == DocKind::Project {
            let now = tokio::time::Instant::now();
            *self.edits.entry(user.to_string()).or_default() += 1;
            self.first_edit.get_or_insert(now);
            self.last_edit = now;
        }
        Applied::Done
    }

    pub fn is_idle(&self) -> bool {
        self.conns.is_empty()
    }

    /// Cuts an auto version after 2 minutes with no edits, or after 30
    /// minutes of continuous editing (CD-70).
    pub async fn tick(&mut self) {
        let Some(first) = self.first_edit else { return };
        if self.last_edit.elapsed() >= QUIET || first.elapsed() >= BUSY {
            self.cut_version().await;
        }
    }

    /// Before unloading, keeps the last edits as a version.
    pub async fn unload(&mut self) {
        if self.first_edit.is_some() {
            self.cut_version().await;
        }
    }

    async fn cut_version(&mut self) {
        let authors: Vec<String> = self.edits.keys().cloned().collect();
        let n: u32 = self.edits.values().sum();
        let r = sqlx::query(
            "insert into versions (project, seq, kind, authors, summary)
             select $1::uuid, $2, 'auto', $3::uuid[],
                    coalesce(string_agg(coalesce(nullif(u.name, ''), split_part(u.email, '@', 1)), ', '
                                        order by u.name), 'Someone') || ': ' || $4
             from users u where u.id = any($3::uuid[])",
        )
        .bind(&self.project)
        .bind(self.next_seq - 1)
        .bind(&authors)
        .bind(format!("{n} edit{}", if n == 1 { "" } else { "s" }))
        .execute(&self.db)
        .await;
        match r {
            Ok(_) => {
                self.edits.clear();
                self.first_edit = None;
            }
            Err(e) => tracing::error!(project = %self.project, "version: {e}"),
        }
    }

    /// CD-90 on a fork: comments and replies carry their sender as author,
    /// only the author changes a body, commenters resolve only their own
    /// threads, nothing is hard-deleted, and no other root changes.
    fn comment_rules_ok(&self, user: &str, role: Role, bytes: &[u8]) -> bool {
        let after = self.doc.fork();
        if after.import(bytes).is_err() {
            return false;
        }
        let json = |d: &LoroDoc| serde_json::to_value(d.get_deep_value()).unwrap_or(Value::Null);
        let (before, after) = (json(&self.doc), json(&after));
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
            for key in ["body", "anchor", "mentions", "editedAt", "deleted", "at"] {
                if c.get(key) != old.get(key) && !mine {
                    return false;
                }
            }
            if c.get("resolved") != old.get("resolved") && !(mine || role.edits()) {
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
                        if o != r
                            && (author(o).as_deref() != Some(user) || author(r) != author(o)) =>
                    {
                        return false
                    }
                    _ => {}
                }
            }
        }
        true
    }
}
