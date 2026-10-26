//! Rooms (CD-53 to CD-57). One room per project holds the Loro doc in
//! memory. Every update is validated, imported, written to Postgres, and
//! only then forwarded to the other clients and acked to its sender.
//! Presence is forwarded at once and never stored (CD-44, CD-47).

use std::collections::HashMap;

use axum::extract::ws::Message;
use loro::awareness::EphemeralStore;
use loro::{ExportMode, LoroDoc, LoroMap, LoroValue, VersionVector};
use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot};

use crate::proto::{frame, Reason, ACK, BLOB, JOINED, PRESENCE, REJECT, UPDATE};
use common::auth::Role;

/// The genesis peer (CD-15). Clients may never write as this peer.
pub const SYS_PEER: u64 = 1;
const COLOURS: u32 = 12;

// ---------- Postgres writer (group commit, CD-54) ----------

pub struct WriteReq {
    project: String,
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
                     select $1::uuid, 'project', $2, $3, $4, $5
                     where exists (select 1 from room_leases where project = $1::uuid and epoch = $3)",
                )
                .bind(&w.project)
                .bind(w.seq)
                .bind(w.epoch)
                .bind(w.peer as i64)
                .bind(&w.bytes)
                .execute(&mut *tx)
                .await?;
                leased.push(r.rows_affected() == 1);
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
    doc: LoroDoc,
    presence: EphemeralStore,
    peers: HashMap<u64, String>,
    last_colour: HashMap<String, u32>,
    conns: HashMap<u64, Conn>,
    epoch: i64,
    next_seq: i64,
    writes: mpsc::UnboundedSender<WriteReq>,
}

impl Room {
    /// Takes the lease (bumping its epoch), then loads the update log (CD-57).
    pub async fn load(
        project: String,
        node: &str,
        db: &PgPool,
        writes: mpsc::UnboundedSender<WriteReq>,
    ) -> Result<Room, String> {
        let err = |e: sqlx::Error| e.to_string();
        let epoch: i64 = sqlx::query_scalar(
            "insert into room_leases (project, node, epoch) values ($1::uuid, $2, 1)
             on conflict (project) do update set node = excluded.node, epoch = room_leases.epoch + 1
             returning epoch",
        )
        .bind(&project)
        .bind(node)
        .fetch_one(db)
        .await
        .map_err(err)?;
        let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
            "select seq, bytes from update_log where project = $1::uuid and doc = 'project' order by seq",
        )
        .bind(&project)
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
            doc,
            presence: EphemeralStore::new(30_000),
            peers: peers.into_iter().map(|(p, u)| (p as u64, u)).collect(),
            last_colour: HashMap::new(),
            conns: HashMap::new(),
            epoch,
            next_seq: rows.last().map_or(1, |(s, _)| s + 1),
            writes,
        };
        if rows.is_empty() {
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
                if !role.edits() {
                    self.reject(conn, seq, Reason::Forbidden);
                    return true;
                }
                let Ok(meta) = LoroDoc::decode_import_blob_meta(&bytes, true) else {
                    self.reject(conn, seq, Reason::Invalid);
                    return true;
                };
                let have = self.doc.oplog_vv();
                // CD-56: the update must start where the server's copy of each peer ends.
                for (peer, start) in meta.partial_start_vv.iter() {
                    if have.get(peer).copied().unwrap_or(0) < *start {
                        self.reject(conn, seq, Reason::MissingDeps);
                        return true;
                    }
                }
                // CD-55: a peer belongs to the first user who sent it.
                let mut new_peers = Vec::new();
                for peer in meta.partial_end_vv.keys() {
                    match self.peers.get(peer) {
                        _ if *peer == SYS_PEER => {
                            self.reject(conn, seq, Reason::BadPeer);
                            return true;
                        }
                        Some(owner) if *owner != user => {
                            self.reject(conn, seq, Reason::BadPeer);
                            return true;
                        }
                        Some(_) => {}
                        None => new_peers.push(*peer),
                    }
                }
                if have.includes_vv(&meta.partial_end_vv) {
                    // A resend after a lost ack: already durable.
                    self.send(conn, frame(ACK, seq, &[]));
                    return true;
                }
                if self.doc.import(&bytes).is_err() {
                    self.reject(conn, seq, Reason::Invalid);
                    return true;
                }
                let author = meta.partial_end_vv.keys().next().copied().unwrap_or(0);
                if let Err(e) = self
                    .durable_write(author, Some(user.clone()), bytes.clone(), new_peers.clone())
                    .await
                {
                    // The doc now holds ops Postgres lacks: drop the room. Nothing was forwarded.
                    tracing::error!(project = %self.project, "write failed: {e}");
                    return false;
                }
                for p in new_peers {
                    self.peers.insert(p, user.clone());
                }
                self.broadcast(conn, &frame(UPDATE, 0, &bytes));
                self.send(conn, frame(ACK, seq, &[]));
            }
            RoomMsg::Presence { conn, bytes } => {
                if self.presence.apply(&bytes).is_ok() {
                    self.broadcast(conn, &frame(PRESENCE, 0, &bytes));
                }
            }
            RoomMsg::Blob { json } => {
                self.broadcast(0, &frame(BLOB, 0, json.as_bytes()));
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

impl Room {
    pub fn is_idle(&self) -> bool {
        self.conns.is_empty()
    }
}
