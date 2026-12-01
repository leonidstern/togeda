//! Rooms (CD-53 to CD-57). One room per project holds the Loro doc in
//! memory. Every update is validated, imported and forwarded to the other
//! clients at once; its write to Postgres goes behind it, batched with
//! everything else in flight, and the sender's ack only after the write
//! (perf check 2026-10-29, option 2: a room waited for each commit and
//! held about 16 writes a second). Presence is forwarded at once and never
//! stored (CD-44, CD-47).
//! The comments doc has its own room with per-comment rules (CD-90). The
//! project room cuts auto versions (CD-70).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::time::Duration;

use axum::extract::ws::Message;
use loro::awareness::EphemeralStore;
use loro::{ExportMode, Frontiers, LoroDoc, LoroMap, LoroValue, VersionVector};
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::proto::{frame, Reason, ACK, BLOB, JOINED, PRESENCE, REJECT, UPDATE};
use common::auth::Role;
use common::history;
use common::store::{doc_path, Store};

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
/// CD-58: the history is packed into the bucket after this many updates ...
#[cfg(not(test))]
const PACK_ROWS: i64 = 1000;
#[cfg(test)]
const PACK_ROWS: i64 = 20;
/// ... or this long after the first change since the last pack, and when the
/// room unloads.
#[cfg(not(test))]
const PACK_AFTER: Duration = Duration::from_secs(10 * 60);
#[cfg(test)]
const PACK_AFTER: Duration = Duration::from_millis(500);
/// A pack that failed is tried again after this long, doubling with each
/// failure in a row up to PACK_RETRY_MAX.
#[cfg(not(test))]
const PACK_RETRY: Duration = Duration::from_secs(60);
#[cfg(test)]
const PACK_RETRY: Duration = Duration::from_millis(200);
const PACK_RETRY_MAX: Duration = Duration::from_secs(60 * 60);
/// The largest snapshot the media edge takes in one upload (edge index.ts
/// PROJECT_FILE_MAX). A bigger history stays in update_log.
const PACK_MAX_BYTES: usize = 95 << 20;
/// CD-74: auto versions older than this thin to the last one per day.
const THIN_AFTER_DAYS: i32 = 30;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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
    /// A jam import this write is the result of: marked done in the same
    /// transaction, so the jam is applied once or not at all.
    jam: Option<String>,
    done: oneshot::Sender<Result<(), String>>,
}

/// Drains every queued write into one statement, so all rooms on the node,
/// and every update a busy room took while the last one was in flight,
/// share one round trip and one commit. A write whose room lease has moved
/// on inserts nothing and fails alone (CD-57). After a room's write fails,
/// its later ones fail too: the room is being dropped, and update_log keeps
/// no gaps.
pub async fn writer(db: PgPool, mut rx: mpsc::UnboundedReceiver<WriteReq>) {
    let mut dead: HashSet<(String, DocKind, i64)> = HashSet::new();
    while let Some(first) = rx.recv().await {
        let mut batch = vec![first];
        while let Ok(more) = rx.try_recv() {
            batch.push(more);
        }
        let key = |w: &WriteReq| (w.project.clone(), w.doc, w.epoch);
        let (late, batch): (Vec<_>, Vec<_>) =
            batch.into_iter().partition(|w| dead.contains(&key(w)));
        for w in late {
            let _ = w.done.send(Err("an earlier write failed".into()));
        }
        if batch.is_empty() {
            continue;
        }
        match write_batch(&db, &batch).await {
            Ok(leased) => {
                for (i, w) in batch.into_iter().enumerate() {
                    let ok = leased.contains(&(i as i64 + 1));
                    if !ok {
                        dead.insert(key(&w));
                    }
                    let _ = w
                        .done
                        .send(if ok { Ok(()) } else { Err("lease lost".into()) });
                }
            }
            Err(e) => {
                for w in batch {
                    dead.insert(key(&w));
                    let _ = w.done.send(Err(e.to_string()));
                }
            }
        }
    }
}

/// One statement: the update rows whose room still holds its lease, and for
/// those rows only, their new peers and the projects' edited_at. Returns the
/// 1-based positions of the rows written.
///
/// The lease rows are locked (in key order, so two batches can't wait on each
/// other) until the statement commits. A takeover (`Room::load` bumps the
/// epoch) waits for a batch that holds its lease, and so loads history that
/// includes it; one that got there first makes the epoch not match, and the
/// batch's rows are refused.
async fn write_batch(db: &PgPool, batch: &[WriteReq]) -> Result<Vec<i64>, sqlx::Error> {
    let (mut pp, mut pn, mut pu, mut pi) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, w) in batch.iter().enumerate() {
        if let Some(user) = &w.user {
            for p in &w.new_peers {
                pp.push(w.project.clone());
                pn.push(*p as i64);
                pu.push(user.clone());
                pi.push(i as i64 + 1);
            }
        }
    }
    let (mut jj, mut ji) = (Vec::new(), Vec::new());
    for (i, w) in batch.iter().enumerate() {
        if let Some(id) = &w.jam {
            jj.push(id.clone());
            ji.push(i as i64 + 1);
        }
    }
    let edited: Vec<i64> = batch
        .iter()
        .enumerate()
        .filter(|(_, w)| w.doc == DocKind::Project && w.user.is_some())
        .map(|(i, _)| i as i64 + 1)
        .collect();
    sqlx::query_scalar(
        "with u as (
           select * from unnest($1::text[], $2::text[], $3::bigint[], $4::bigint[], $5::bigint[], $6::bytea[])
             with ordinality as u(project, doc, seq, epoch, peer, bytes, i)),
         held as (
           select l.project, l.doc, l.epoch from room_leases l
           where (l.project, l.doc, l.epoch) in (select project::uuid, doc::doc_kind, epoch from u)
           order by l.project, l.doc
           for share of l),
         ok as (
           select u.* from u where exists (select 1 from held l
             where l.project = u.project::uuid and l.doc = u.doc::doc_kind and l.epoch = u.epoch)),
         rows as (
           insert into update_log (project, doc, seq, epoch, peer, bytes)
           select project::uuid, doc::doc_kind, seq, epoch, peer, bytes from ok),
         peers as (
           insert into peers (project, peer, \"user\")
           select p.project::uuid, p.peer, p.\"user\"::uuid
           from unnest($7::text[], $8::bigint[], $9::text[], $10::bigint[]) as p(project, peer, \"user\", i)
           where p.i in (select i from ok)
           on conflict do nothing),
         edited as (
           update projects set edited_at = now()
           where id in (select project::uuid from ok where i = any($11::bigint[]))),
         jams as (
           update jam_imports set state = 'done'
           where id in (select j.id::uuid from unnest($12::text[], $13::bigint[]) as j(id, i)
                        where j.i in (select i from ok)))
         select i from ok",
    )
    .bind(batch.iter().map(|w| w.project.clone()).collect::<Vec<_>>())
    .bind(batch.iter().map(|w| w.doc.as_str()).collect::<Vec<_>>())
    .bind(batch.iter().map(|w| w.seq).collect::<Vec<_>>())
    .bind(batch.iter().map(|w| w.epoch).collect::<Vec<_>>())
    .bind(batch.iter().map(|w| w.peer as i64).collect::<Vec<_>>())
    .bind(batch.iter().map(|w| w.bytes.clone()).collect::<Vec<_>>())
    .bind(pp)
    .bind(pn)
    .bind(pu)
    .bind(pi)
    .bind(edited)
    .bind(jj)
    .bind(ji)
    .fetch_all(db)
    .await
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
    /// Roles or the share link changed: every connection rejoins (CD-91).
    Rejoin,
    /// The Session app uploaded a jam into this project (api apps.rs).
    Jam,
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
    /// Updates already forwarded whose write is in flight, oldest first:
    /// each sender's ack waits for its write (CD-54).
    saving: VecDeque<Saving>,
    /// Edits since the last version, per user, for the next auto version.
    edits: BTreeMap<String, u32>,
    first_edit: Option<tokio::time::Instant>,
    last_edit: tokio::time::Instant,
    /// Where packed history goes (CD-58); None keeps it all in update_log.
    store: Option<Store>,
    /// The newest packed snapshot's seq, and the last good one: the
    /// generation the next pack keeps behind it (history.rs). They differ
    /// after a snapshot that wouldn't open, until the next pack.
    packed: i64,
    base: i64,
    /// When a pack is due (the first change since the last pack, or the last
    /// failed pack, plus a wait), and the pack running now.
    pack_due: Option<tokio::time::Instant>,
    pack_job: Option<JoinHandle<Result<i64, String>>>,
    /// Packs failed in a row: retries back off (PACK_RETRY).
    pack_fails: u32,
}

/// A write in flight (`done`), or an ack that only has to wait its turn.
struct Saving {
    done: Option<oneshot::Receiver<Result<(), String>>>,
    ack: Option<(u64, u32)>,
}

/// What finished in the background of a room.
pub enum Done {
    Saved(Result<(), String>),
    Packed(Result<i64, String>),
}

impl Room {
    /// Takes the lease (bumping its epoch), then loads the newest packed
    /// snapshot and the update log after it (CD-57, CD-58).
    pub async fn load(
        project: String,
        kind: DocKind,
        node: &str,
        db: &PgPool,
        writes: mpsc::UnboundedSender<WriteReq>,
        store: Option<Store>,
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
        let opened = history::open(db, store.as_ref(), &project, kind.as_str(), i64::MAX).await?;
        let peers: Vec<(i64, String)> =
            sqlx::query_as("select peer, \"user\"::text from peers where project = $1::uuid")
                .bind(&project)
                .fetch_all(db)
                .await
                .map_err(err)?;
        let fell_back = opened.fell_back();
        let mut room = Room {
            project,
            kind,
            db: db.clone(),
            doc: opened.doc,
            presence: EphemeralStore::new(30_000),
            peers: peers.into_iter().map(|(p, u)| (p as u64, u)).collect(),
            last_colour: HashMap::new(),
            conns: HashMap::new(),
            epoch,
            next_seq: opened.last_row.max(opened.newest) + 1,
            writes,
            saving: VecDeque::new(),
            edits: BTreeMap::new(),
            first_edit: None,
            last_edit: tokio::time::Instant::now(),
            store,
            packed: opened.newest,
            base: opened.base,
            // After a fallback, a good snapshot goes in at the next tick.
            pack_due: if fell_back {
                Some(tokio::time::Instant::now())
            } else {
                (opened.last_row > opened.newest).then(|| tokio::time::Instant::now() + PACK_AFTER)
            },
            pack_job: None,
            pack_fails: 0,
        };
        if opened.newest == 0 && opened.rows == 0 && kind == DocKind::Project {
            // A song the Togeda window made with no network brings its own start
            // (web/src/localProjects.ts startSong); making ours too would give it two Mains.
            let client_genesis: bool =
                sqlx::query_scalar("select client_genesis from projects where id = $1::uuid")
                    .bind(&room.project)
                    .fetch_optional(&room.db)
                    .await
                    .map_err(err)?
                    .unwrap_or(false);
            if !client_genesis {
                room.genesis().await?;
            }
        }
        tracing::info!(project = %room.project, packed = opened.base, updates = opened.rows, epoch, "room loaded");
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
        // One empty track to drop audio on (Leo 2026-10-27: not four named ones).
        {
            let id = tree.create(None).map_err(e)?;
            let d: LoroMap = tree.get_meta(id).map_err(e)?;
            d.insert("kind", "audio").map_err(e)?;
            d.insert("name", "Audio 1").map_err(e)?;
            d.insert("color", 0i64).map_err(e)?;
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
        self.durable_write(bytes, None).await
    }

    /// Hands an update to the writer; its seq is taken now, in import order.
    fn write(
        &mut self,
        peer: u64,
        user: Option<String>,
        bytes: Vec<u8>,
        new_peers: Vec<u64>,
        jam: Option<String>,
    ) -> Result<oneshot::Receiver<Result<(), String>>, String> {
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
            jam,
            done,
        };
        self.writes
            .send(req)
            .map_err(|_| "writer gone".to_string())?;
        Ok(wait)
    }

    /// A server-made change (genesis, a jam): written before anyone gets it.
    /// `jam` is the import it came from, marked done with it.
    async fn durable_write(&mut self, bytes: Vec<u8>, jam: Option<String>) -> Result<(), String> {
        let wait = self.write(SYS_PEER, None, bytes, vec![], jam)?;
        wait.await.map_err(|_| "writer gone".to_string())??;
        self.wrote();
        Ok(())
    }

    /// A write landed: a pack is due within PACK_AFTER.
    fn wrote(&mut self) {
        self.pack_due
            .get_or_insert_with(|| tokio::time::Instant::now() + PACK_AFTER);
    }

    /// Writes and acks in flight, or a pack running.
    pub fn busy(&self) -> bool {
        !self.saving.is_empty() || self.pack_job.is_some()
    }

    /// The oldest write in flight landing, or the running pack finishing.
    /// Cancel-safe: run_room polls it next to new messages.
    pub async fn background(&mut self) -> Done {
        let head = self.saving.front_mut();
        let job = &mut self.pack_job;
        let saved = async move {
            match head {
                Some(Saving { done: Some(rx), .. }) => {
                    rx.await.unwrap_or_else(|_| Err("writer gone".into()))
                }
                Some(_) => Ok(()),
                None => std::future::pending().await,
            }
        };
        let packed = async move {
            match job {
                Some(h) => h.await.unwrap_or_else(|e| Err(e.to_string())),
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            r = saved => Done::Saved(r),
            r = packed => Done::Packed(r),
        }
    }

    /// Returns false when the room must be dropped and reloaded from Postgres.
    pub fn finished(&mut self, done: Done) -> bool {
        match done {
            Done::Saved(r) => {
                let Some(s) = self.saving.pop_front() else {
                    return true;
                };
                if let Err(e) = r {
                    // The doc (and the others) hold ops Postgres lacks: drop
                    // the room. The sender never got an ack, so it sends them again.
                    tracing::error!(project = %self.project, "write failed: {e}");
                    return false;
                }
                if s.done.is_some() {
                    self.wrote();
                }
                if let Some((conn, seq)) = s.ack {
                    self.send(conn, frame(ACK, seq, &[]));
                }
            }
            Done::Packed(r) => self.packed(r),
        }
        true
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
        let mut body = vec![reason.to_u8()];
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
                // A browser with nothing yet (a new computer, a cleared
                // cache) gets a snapshot: it imports in a few ms however long
                // the song's history is, where replaying every update took
                // seconds (2.1 s at 100k edits; Ardour comparison 2026-10-29).
                let mode = if client_vv.is_empty() {
                    ExportMode::Snapshot
                } else {
                    ExportMode::updates(&client_vv)
                };
                let missing = self.doc.export(mode).unwrap_or_default();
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
                let Ok(meta) = LoroDoc::decode_import_blob_meta(&bytes, true) else {
                    self.reject(conn, seq, Reason::Invalid);
                    return true;
                };
                let have = self.doc.oplog_vv();
                // Nothing new (a client's catch-up after join, or a resend
                // after a lost ack): acked for every role.
                if have.includes_vv(&meta.partial_end_vv) {
                    // Not before the writes in flight: they may hold it.
                    if self.saving.is_empty() {
                        self.send(conn, frame(ACK, seq, &[]));
                    } else {
                        self.saving.push_back(Saving {
                            done: None,
                            ack: Some((conn, seq)),
                        });
                    }
                    return true;
                }
                let allowed = match self.kind {
                    DocKind::Project => role.edits(),
                    DocKind::Comments => role.comments(),
                };
                if !allowed {
                    self.reject(conn, seq, Reason::Forbidden);
                    return true;
                }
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
                if self.kind == DocKind::Comments && !self.comment_rules_ok(&user, role, &bytes) {
                    self.reject(conn, seq, Reason::Forbidden);
                    return true;
                }
                if self.doc.import(&bytes).is_err() {
                    self.reject(conn, seq, Reason::Invalid);
                    return true;
                }
                let author = meta.partial_end_vv.keys().next().copied().unwrap_or(0);
                // Forwarded at once and saved behind it: the others don't
                // wait for Postgres, and presence never waits behind a save.
                // Only the sender's ack waits for the write (CD-54).
                let done = match self.write(
                    author,
                    Some(user.clone()),
                    bytes.clone(),
                    new_peers.clone(),
                    None,
                ) {
                    Ok(done) => done,
                    Err(e) => {
                        tracing::error!(project = %self.project, "write failed: {e}");
                        return false;
                    }
                };
                self.saving.push_back(Saving {
                    done: Some(done),
                    ack: Some((conn, seq)),
                });
                for p in new_peers {
                    self.peers.insert(p, user.clone());
                }
                if self.kind == DocKind::Project {
                    let now = tokio::time::Instant::now();
                    *self.edits.entry(user.clone()).or_default() += 1;
                    self.first_edit.get_or_insert(now);
                    self.last_edit = now;
                }
                self.broadcast(conn, &frame(UPDATE, 0, &bytes));
            }
            RoomMsg::Presence { conn, bytes } => {
                if self.kind == DocKind::Project && self.presence.apply(&bytes).is_ok() {
                    self.broadcast(conn, &frame(PRESENCE, 0, &bytes));
                }
            }
            RoomMsg::Blob { json } => {
                self.broadcast(0, &frame(BLOB, 0, json.as_bytes()));
            }
            RoomMsg::Jam => return self.import_jams().await,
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

/// A jam from the Session app (api apps.rs), as jam_imports keeps it.
#[derive(serde::Deserialize)]
struct Jam {
    rate: i64,
    bpm: f64,
    tracks: Vec<JamTrack>,
}

#[derive(serde::Deserialize)]
struct JamTrack {
    name: String,
    hash: String,
    start: i64,
    frames: i64,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl Room {
    /// Imports this project's waiting jams, each in one server commit.
    /// Returns false when the room must be dropped (a failed write).
    async fn import_jams(&mut self) -> bool {
        loop {
            let row: Result<Option<(String, String, i64, String)>, _> = sqlx::query_as(
                "update jam_imports set state = 'running' where id = (
                   select id from jam_imports where project = $1::uuid and state = 'pending'
                   order by created_at limit 1 for update skip locked)
                 returning id::text, \"user\"::text, started, jam::text",
            )
            .bind(&self.project)
            .fetch_optional(&self.db)
            .await;
            let (id, user, started, jam) = match row {
                Ok(Some(r)) => r,
                Ok(None) => return true,
                Err(e) => {
                    tracing::error!(project = %self.project, "jam: {e}");
                    return true;
                }
            };
            let applied = serde_json::from_str::<Jam>(&jam)
                .map_err(|e| e.to_string())
                .and_then(|j| self.apply_jam(&user, started, &j));
            let (bytes, state) = match applied {
                Ok(b) => (Some(b), "done"),
                Err(e) => {
                    tracing::error!(project = %self.project, jam = %id, "jam: {e}");
                    (None, "failed")
                }
            };
            if let Some(bytes) = &bytes {
                if let Err(e) = self.durable_write(bytes.clone(), Some(id.clone())).await {
                    // The doc holds ops Postgres lacks: drop the room; the jam is tried
                    // again (its `done` goes in with the write, so a write that
                    // failed left the jam unapplied; one that did commit stays done).
                    tracing::error!(project = %self.project, "jam write failed: {e}");
                    let _ =
                        sqlx::query(
                            "update jam_imports set state = 'pending' where id = $1::uuid and state = 'running'",
                        )
                            .bind(&id)
                            .execute(&self.db)
                            .await;
                    return false;
                }
            }
            if bytes.is_none() {
                // A jam that wrote is already `done`, set by that write.
                let _ = sqlx::query("update jam_imports set state = $2 where id = $1::uuid")
                    .bind(&id)
                    .bind(state)
                    .execute(&self.db)
                    .await;
            }
            if let Some(bytes) = bytes {
                let now = tokio::time::Instant::now();
                *self.edits.entry(user).or_default() += 1;
                self.first_edit.get_or_insert(now);
                self.last_edit = now;
                self.broadcast(0, &frame(UPDATE, 0, &bytes));
                tracing::info!(project = %self.project, jam = %id, "jam imported");
            }
        }
    }

    /// One audio track per player with its clip where its audio starts. Into
    /// a project with no clips yet, the jam also sets the tempo and rate and
    /// hides the empty starting tracks (jams.md JAM-50, JAM-51).
    fn apply_jam(&mut self, user: &str, started: i64, jam: &Jam) -> Result<Vec<u8>, String> {
        let e = |e: loro::LoroError| e.to_string();
        let before = self.doc.oplog_vv();
        self.doc.set_peer_id(SYS_PEER).map_err(e)?;
        let meta = self.doc.get_map("meta");
        let tree = self.doc.get_tree("structure");
        let clips = self.doc.get_map("clips");
        let now = now_ms();
        let audio: Vec<_> = tree
            .roots()
            .into_iter()
            .filter(|id| {
                tree.get_meta(*id).is_ok_and(|m| {
                    m.get("kind").and_then(|v| v.into_value().ok())
                        == Some(LoroValue::from("audio"))
                        && m.get("deleted")
                            .and_then(|v| v.into_value().ok())
                            .is_none_or(|v| v.is_null())
                })
            })
            .collect();
        if clips.is_empty() {
            for id in &audio {
                let by: HashMap<String, LoroValue> = [
                    ("by".to_string(), LoroValue::from(user)),
                    ("at".to_string(), LoroValue::from(now)),
                ]
                .into();
                tree.get_meta(*id)
                    .map_err(e)?
                    .insert("deleted", by)
                    .map_err(e)?;
            }
            if jam.rate == 44100 || jam.rate == 48000 {
                meta.insert("rate", jam.rate).map_err(e)?;
            }
            if jam.bpm > 0.0 {
                meta.insert("bpm", (jam.bpm * 1000.0).round() / 1000.0)
                    .map_err(e)?;
            }
        }
        let number = |k: &str| match meta.get(k).and_then(|v| v.into_value().ok()) {
            Some(LoroValue::I64(n)) => Some(n as f64),
            Some(LoroValue::Double(n)) => Some(n),
            _ => None,
        };
        let bpm = number("bpm").unwrap_or(120.0);
        let ppq = number("ppq").unwrap_or(960.0);
        let shown = if clips.is_empty() { 0 } else { audio.len() };
        for (i, t) in jam.tracks.iter().enumerate() {
            let node = tree.create(None).map_err(e)?;
            let d: LoroMap = tree.get_meta(node).map_err(e)?;
            d.insert("kind", "audio").map_err(e)?;
            d.insert("name", t.name.as_str()).map_err(e)?;
            d.insert("color", ((shown + i) % 12) as i64).map_err(e)?;
            d.insert("volumeDb", 0.0).map_err(e)?;
            d.insert("pan", 0.0).map_err(e)?;
            d.insert("mute", false).map_err(e)?;
            let tick = (t.start as f64 / jam.rate as f64 * bpm / 60.0 * ppq).round() as i64;
            let span: HashMap<String, LoroValue> = [
                ("t".to_string(), LoroValue::from(node.to_string())),
                ("s".to_string(), LoroValue::from(tick)),
                ("o".to_string(), LoroValue::from(0i64)),
                ("n".to_string(), LoroValue::from(t.frames)),
            ]
            .into();
            let c = clips
                .insert_container(&format!("jam{started:x}t{i}"), LoroMap::new())
                .map_err(e)?;
            c.insert("kind", "audio").map_err(e)?;
            c.insert("span", span).map_err(e)?;
            c.insert("name", t.name.as_str()).map_err(e)?;
            c.insert("blob", t.hash.as_str()).map_err(e)?;
            c.insert("gainDb", 0.0).map_err(e)?;
            c.insert("ct", now + i as i64).map_err(e)?;
            c.insert("deleted", LoroValue::Null).map_err(e)?;
        }
        self.doc.set_next_commit_origin("sys:jam");
        self.doc.commit();
        self.doc
            .export(ExportMode::updates(&before))
            .map_err(|e| e.to_string())
    }

    #[cfg(test)]
    pub fn clip_count(&self) -> usize {
        self.doc.get_map("clips").len()
    }

    pub fn is_idle(&self) -> bool {
        self.conns.is_empty() && !self.busy()
    }

    /// Update rows after the newest packed snapshot.
    fn unpacked(&self) -> i64 {
        self.next_seq - 1 - self.packed
    }

    /// Cuts an auto version after 2 minutes with no edits, or after 30
    /// minutes of continuous editing (CD-70), and starts packing the history
    /// when it is due (CD-58).
    pub async fn tick(&mut self) {
        if let Some(first) = self.first_edit {
            // A version only at a point Postgres has: no writes in flight.
            if self.saving.is_empty()
                && (self.last_edit.elapsed() >= QUIET || first.elapsed() >= BUSY)
            {
                self.cut_version().await;
            }
        }
        let due = self
            .pack_due
            .is_some_and(|t| tokio::time::Instant::now() >= t);
        // After a failure only the backed-off retry time counts, not the row count.
        if (self.unpacked() >= PACK_ROWS && self.pack_fails == 0) || due {
            self.start_pack();
        }
    }

    /// Before unloading: the writes in flight land, the last edits are kept
    /// as a version and packed.
    pub async fn unload(&mut self) {
        let mut all_saved = true;
        while let Some(s) = self.saving.pop_front() {
            if let Some(rx) = s.done {
                if let Err(e) = rx.await.unwrap_or_else(|_| Err("writer gone".into())) {
                    tracing::error!(project = %self.project, "write failed: {e}");
                    all_saved = false;
                }
            }
        }
        if let Some(job) = self.pack_job.take() {
            let r = job.await.unwrap_or_else(|e| Err(e.to_string()));
            self.packed(r);
        }
        if !all_saved {
            // The doc holds edits Postgres lacks: no version or pack may
            // keep them. The room reloads from what was saved.
            return;
        }
        if self.first_edit.is_some() {
            self.cut_version().await;
        }
        self.pack_and_wait().await;
    }

    async fn cut_version(&mut self) {
        let authors: Vec<String> = self.edits.keys().cloned().collect();
        let n: u32 = self.edits.values().sum();
        let r = sqlx::query(
            "insert into versions (project, seq, kind, authors, summary, vv)
             select $1::uuid, $2, 'auto', $3::uuid[],
                    coalesce(string_agg(coalesce(nullif(u.name, ''), split_part(u.email, '@', 1)), ', '
                                        order by u.name), 'Someone') || ': ' || $4,
                    $5
             from users u where u.id = any($3::uuid[])",
        )
        .bind(&self.project)
        .bind(self.next_seq - 1)
        .bind(&authors)
        .bind(format!("{n} edit{}", if n == 1 { "" } else { "s" }))
        .bind(self.doc.oplog_vv().encode())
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

    /// CD-58: packs the doc with its full history into the bucket, on a
    /// task of its own while the room keeps serving (`background`).
    fn start_pack(&mut self) {
        if self.pack_job.is_some() {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        // Nothing new, unless the newest snapshot wouldn't open (history.rs).
        if self.unpacked() == 0 && self.base == self.packed {
            self.pack_due = None;
            return;
        }
        // Only at a point Postgres has: while writes are in flight the doc
        // holds edits that may still fail, and a snapshot taken then would
        // keep them. The next tick tries again.
        if !self.saving.is_empty() {
            return;
        }
        let vv = self.doc.oplog_vv();
        let job = Pack {
            db: self.db.clone(),
            store,
            project: self.project.clone(),
            kind: self.kind,
            epoch: self.epoch,
            seq: self.next_seq - 1,
            base: self.base,
            at: self.doc.vv_to_frontiers(&vv),
            vv,
            doc: self.doc.clone(),
        };
        self.pack_job = Some(tokio::spawn(job.run()));
    }

    fn packed(&mut self, r: Result<i64, String>) {
        self.pack_job = None;
        match r {
            Ok(seq) => {
                self.packed = seq;
                self.base = seq;
                self.pack_fails = 0;
                self.pack_due =
                    (self.unpacked() > 0).then(|| tokio::time::Instant::now() + PACK_AFTER);
                tracing::info!(project = %self.project, doc = self.kind.as_str(), seq, "history packed");
            }
            Err(e) => {
                // An uploaded snapshot that wasn't recorded is only a spare
                // file; it's never deleted here in case the commit went through.
                tracing::error!(project = %self.project, doc = self.kind.as_str(), "pack: {e}");
                let wait = PACK_RETRY
                    .saturating_mul(1 << self.pack_fails.min(16))
                    .min(PACK_RETRY_MAX);
                self.pack_fails += 1;
                self.pack_due = Some(tokio::time::Instant::now() + wait);
            }
        }
    }

    /// Packs now (if there is anything to pack) and waits for it.
    pub async fn pack_and_wait(&mut self) {
        self.start_pack();
        if let Some(job) = self.pack_job.take() {
            let r = job.await.unwrap_or_else(|e| Err(e.to_string()));
            self.packed(r);
        }
    }

    /// CD-90 on a fork: comments and replies carry their sender as author,
    /// only the author changes a body, commenters resolve only their own
    /// threads, nothing is hard-deleted, and no other root changes.
    /// Reactions sit in each thread's `reactions` map, keyed
    /// `<comment or reply id>|<user>`: anyone who comments sets or clears
    /// only their own.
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
                "body", "anchor", "mentions", "voice", "editedAt", "deleted", "at",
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

/// One pack of a room's history, run off the room's task.
struct Pack {
    db: PgPool,
    store: Store,
    project: String,
    kind: DocKind,
    epoch: i64,
    /// Every update up to here is in the doc, and in `vv`.
    seq: i64,
    /// The last good snapshot: it and the rows after it stay (history.rs).
    base: i64,
    vv: VersionVector,
    /// `vv` as frontiers: the snapshot is cut there, not at whatever the
    /// room's doc has become by the time the export runs.
    at: Frontiers,
    /// The room's doc itself (a handle).
    doc: LoroDoc,
}

impl Pack {
    /// Exports, uploads, reads back and opens the snapshot in a fresh doc
    /// before recording it (Ardour's write-then-check). Then the rows up to
    /// the previous good snapshot and anything older go; that snapshot and
    /// the rows after it stay until the next pack succeeds. Returns the seq.
    async fn run(self) -> Result<i64, String> {
        let key = doc_path(&self.project, self.kind.as_str(), self.seq);
        let doc = self.doc.clone();
        let at = self.at.clone();
        let bytes = tokio::task::spawn_blocking(move || doc.export(ExportMode::snapshot_at(&at)))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        if bytes.len() > PACK_MAX_BYTES {
            return Err(format!(
                "history is {} MB, over the upload limit",
                bytes.len() >> 20
            ));
        }
        self.store.put(&key, bytes.clone()).await?;
        let stored = self
            .store
            .get(&key)
            .await?
            .ok_or("the stored snapshot is missing")?;
        if stored != bytes {
            return Err("the stored snapshot reads back different".into());
        }
        drop(bytes);
        let want = self.vv.clone();
        tokio::task::spawn_blocking(move || history::check(&stored, &want))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("the new snapshot {e}: kept the old one"))?;
        let err = |e: sqlx::Error| e.to_string();
        let mut tx = self.db.begin().await.map_err(err)?;
        let epoch: Option<i64> = sqlx::query_scalar(
            "select epoch from room_leases where project = $1::uuid and doc = $2::doc_kind for update",
        )
        .bind(&self.project)
        .bind(self.kind.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(err)?;
        if epoch != Some(self.epoch) {
            return Err("lease lost".into());
        }
        if self.kind == DocKind::Project {
            // Named versions from the api take the same lock (projects.rs).
            sqlx::query("select pg_advisory_xact_lock(4243, hashtext($1))")
                .bind(&self.project)
                .execute(&mut *tx)
                .await
                .map_err(err)?;
            place_versions(&mut tx, &self.project, self.seq).await?;
            // CD-74: named and restore versions stay; auto versions past 30
            // days keep the last one per day (the list showed only those).
            sqlx::query(
                "delete from versions v where v.project = $1::uuid and v.kind = 'auto'
                   and v.created_at < now() - make_interval(days => $2)
                   and v.id not in (select distinct on (date_trunc('day', created_at)) id from versions
                                    where project = $1::uuid and kind = 'auto'
                                    order by date_trunc('day', created_at), created_at desc)",
            )
            .bind(&self.project)
            .bind(THIN_AFTER_DAYS)
            .execute(&mut *tx)
            .await
            .map_err(err)?;
        }
        sqlx::query(
            "insert into snapshots (project, doc, seq, object_key, vv) values ($1::uuid, $2::doc_kind, $3, $4, $5)
             on conflict (project, doc, seq) do update set object_key = excluded.object_key, vv = excluded.vv",
        )
        .bind(&self.project)
        .bind(self.kind.as_str())
        .bind(self.seq)
        .bind(&key)
        .bind(self.vv.encode())
        .execute(&mut *tx)
        .await
        .map_err(err)?;
        // Two generations stay: this one and the last good one (and the
        // rows after it). Older ones, and any that wouldn't open, go.
        let old: Vec<String> = sqlx::query_scalar(
            "delete from snapshots where project = $1::uuid and doc = $2::doc_kind and seq <> $3 and seq <> $4
             returning object_key",
        )
        .bind(&self.project)
        .bind(self.kind.as_str())
        .bind(self.seq)
        .bind(self.base)
        .fetch_all(&mut *tx)
        .await
        .map_err(err)?;
        sqlx::query(
            "delete from update_log where project = $1::uuid and doc = $2::doc_kind and seq <= $3",
        )
        .bind(&self.project)
        .bind(self.kind.as_str())
        .bind(self.base)
        .execute(&mut *tx)
        .await
        .map_err(err)?;
        tx.commit().await.map_err(err)?;
        for k in old.iter().filter(|k| **k != key) {
            if let Err(e) = self.store.delete(k).await {
                tracing::warn!(project = %self.project, "spare snapshot {k}: {e}");
            }
        }
        Ok(self.seq)
    }
}

/// Gives versions that only know their update row (named versions from the
/// api, and versions from before packing) their version vector, from the
/// rows about to be trimmed: everything in the last snapshot plus each row
/// up to the version's (CD-69).
async fn place_versions(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    project: &str,
    upto: i64,
) -> Result<(), String> {
    let err = |e: sqlx::Error| e.to_string();
    let pending: Vec<(String, i64)> = sqlx::query_as(
        "select id::text, seq from versions where project = $1::uuid and vv is null and seq <= $2 order by seq",
    )
    .bind(project)
    .bind(upto)
    .fetch_all(&mut **tx)
    .await
    .map_err(err)?;
    let Some(last) = pending.last().map(|(_, s)| *s) else {
        return Ok(());
    };
    let base: Option<(i64, Vec<u8>)> = sqlx::query_as(
        "select seq, vv from snapshots where project = $1::uuid and doc = 'project' order by seq desc limit 1",
    )
    .bind(project)
    .fetch_optional(&mut **tx)
    .await
    .map_err(err)?;
    let (after, mut vv) = match base {
        Some((s, b)) => (s, VersionVector::decode(&b).map_err(|e| e.to_string())?),
        None => (0, VersionVector::default()),
    };
    // The rows before that snapshot stay one generation (history.rs); it holds them.
    let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
        "select seq, bytes from update_log where project = $1::uuid and doc = 'project' and seq > $3 and seq <= $2
         order by seq",
    )
    .bind(project)
    .bind(last)
    .bind(after)
    .fetch_all(&mut **tx)
    .await
    .map_err(err)?;
    let mut placed = Vec::with_capacity(pending.len());
    let mut i = 0;
    for (seq, bytes) in &rows {
        while i < pending.len() && pending[i].1 < *seq {
            placed.push((pending[i].0.clone(), vv.encode()));
            i += 1;
        }
        let meta = LoroDoc::decode_import_blob_meta(bytes, false).map_err(|e| e.to_string())?;
        vv.merge(&meta.partial_end_vv);
    }
    for (id, _) in &pending[i..] {
        placed.push((id.clone(), vv.encode()));
    }
    for (id, v) in placed {
        sqlx::query("update versions set vv = $2 where id = $1::uuid")
            .bind(&id)
            .bind(v)
            .execute(&mut **tx)
            .await
            .map_err(err)?;
    }
    Ok(())
}
