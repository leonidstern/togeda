//! A project's two Loro docs over plain api calls (Leo 2026-12-03: sharing is
//! for listening and reviewing, nobody else edits a project, no relay). The
//! owner's Mac sends the project doc; anyone who may comment sends their
//! comments; everyone reads both by asking now and then.
//!
//! - `POST /v1/projects/{id}/docs/{doc}/updates` (body: one Loro update,
//!   at most `common::MAX_UPDATE` bytes; `doc` is `project` or `comments`):
//!   the project doc from its owner only, the comments doc from anyone who
//!   comments (CD-90 rules, common comments.rs). Checked (CD-55, CD-56),
//!   written to update_log and answered `{seq, vv}` (the server's version
//!   vector, hex) once committed. A sender whose update starts past what the
//!   server has gets 409 `{error: "missing", vv}` and sends from there.
//! - `GET .../docs/{doc}/updates?after=<seq>`: the rows after `seq`
//!   `{seq, rows: [base64], more}`, 304 when there are none, `{reset: true}`
//!   when they were packed away (then ask with `vv`). `?vv=<hex>`: what that
//!   version vector lacks, as one row, with the server's `vv`.
//! - `GET /v1/projects/{id}/snapshot` (projects.rs) says its seq in `X-Seq`.
//!
//! Every write and every version takes the project's advisory lock (4243),
//! as packing does (common history.rs `pack`), so seqs never collide. Docs
//! stay open in memory for a while (`Docs`), caught up from the rows after
//! the seq they hold before each use; past `pack_rows` unpacked rows a pack
//! starts in the background.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine as _;
use loro::{ExportMode, LoroDoc, VersionVector};
use serde::Deserialize;
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};

use common::auth::Role;

use crate::blobs::ApiError;
use crate::projects::access;
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

/// The genesis peer (CD-15): nobody writes as it.
const SYS_PEER: u64 = 1;
/// Open docs kept in memory, and how long one may sit unused.
const KEEP: usize = 24;
const IDLE: Duration = Duration::from_secs(15 * 60);
/// At most this many rows per answer to `?after=`.
const PAGE_ROWS: i64 = 500;

/// The docs this api has open, one lock each.
/// A doc by project and kind.
type Key = (String, &'static str);

pub struct Docs {
    open: Mutex<HashMap<Key, Arc<tokio::sync::Mutex<Entry>>>>,
    packing: Mutex<HashSet<Key>>,
    /// Unpacked rows past the newest snapshot that start a pack.
    pub pack_rows: i64,
}

/// One doc as of update `seq` (None: not open, or dropped after a failure).
pub struct Entry {
    doc: Option<LoroDoc>,
    seq: i64,
    used: Instant,
}

impl Default for Entry {
    fn default() -> Entry {
        Entry {
            doc: None,
            seq: 0,
            used: Instant::now(),
        }
    }
}

impl Docs {
    pub fn new(pack_rows: i64) -> Docs {
        Docs {
            open: Mutex::new(HashMap::new()),
            packing: Mutex::new(HashSet::new()),
            pack_rows,
        }
    }

    async fn entry(&self, project: &str, doc: &'static str) -> tokio::sync::OwnedMutexGuard<Entry> {
        let slot = {
            let mut open = self.open.lock().unwrap();
            if open.len() >= KEEP {
                // Over the cap: docs nobody is using (their lock is free) go,
                // the ones idle for long first.
                open.retain(|_, e| e.try_lock().map_or(true, |e| e.used.elapsed() < IDLE));
                if open.len() >= KEEP {
                    open.retain(|_, e| e.try_lock().is_err());
                }
            }
            open.entry((project.to_string(), doc)).or_default().clone()
        };
        let mut e = slot.lock_owned().await;
        e.used = Instant::now();
        e
    }
}

fn kind(doc: &str) -> Result<&'static str> {
    match doc {
        "project" => Ok("project"),
        "comments" => Ok("comments"),
        _ => Err(ApiError(StatusCode::BAD_REQUEST, "bad doc")),
    }
}

/// The newest seq of a doc: its last row, or its newest snapshot.
async fn top(db: impl sqlx::PgExecutor<'_>, project: &str, doc: &str) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "select greatest(
           coalesce((select max(seq) from update_log where project = $1::uuid and doc = $2::doc_kind), 0),
           coalesce((select max(seq) from snapshots where project = $1::uuid and doc = $2::doc_kind), 0))",
    )
    .bind(project)
    .bind(doc)
    .fetch_one(db)
    .await?)
}

fn internal(what: &'static str) -> impl Fn(String) -> ApiError {
    move |e| {
        tracing::error!("{what}: {e}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, what)
    }
}

/// Opens the doc if need be, then takes the project's lock in a transaction
/// and brings the doc up to the last row. The transaction holds the lock
/// until the caller commits or drops it.
pub async fn locked(
    state: &AppState,
    entry: &mut Entry,
    project: &str,
    doc: &str,
) -> Result<Transaction<'static, Postgres>> {
    let db = state.db()?;
    for _ in 0..3 {
        if entry.doc.is_none() {
            let opened = common::history::open(db, state.store().ok(), project, doc, i64::MAX)
                .await
                .map_err(internal("history"))?;
            entry.seq = opened.last_row.max(opened.newest);
            entry.doc = Some(opened.doc);
        }
        let mut tx = db.begin().await?;
        sqlx::query("select pg_advisory_xact_lock(4243, hashtext($1))")
            .bind(project)
            .execute(&mut *tx)
            .await?;
        let now = top(&mut *tx, project, doc).await?;
        if now == entry.seq {
            return Ok(tx);
        }
        let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
            "select seq, bytes from update_log where project = $1::uuid and doc = $2::doc_kind
             and seq > $3 order by seq",
        )
        .bind(project)
        .bind(doc)
        .bind(entry.seq)
        .fetch_all(&mut *tx)
        .await?;
        let whole = rows.first().is_some_and(|(s, _)| *s == entry.seq + 1)
            && rows.last().is_some_and(|(s, _)| *s == now);
        if whole {
            let d = entry.doc.as_ref().expect("open");
            let blobs: Vec<Vec<u8>> = rows.into_iter().map(|(_, b)| b).collect();
            if d.import_batch(&blobs).is_ok() {
                entry.seq = now;
                return Ok(tx);
            }
        }
        // Packed past what this copy holds (or it went wrong): open it again.
        entry.doc = None;
    }
    Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, "try again"))
}

async fn review_only(db: &PgPool, project: &str) -> Result<bool> {
    Ok(
        sqlx::query_scalar("select review_only from projects where id = $1::uuid")
            .bind(project)
            .fetch_optional(db)
            .await?
            .unwrap_or(false),
    )
}

fn vv_hex(doc: &LoroDoc) -> String {
    hex::encode(doc.oplog_vv().encode())
}

/// POST: one update of the project doc (owner) or the comments doc (anyone who comments).
pub async fn push(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, doc)): Path<(String, String)>,
    body: Bytes,
) -> Result<Response> {
    let doc = kind(&doc)?;
    let (user, role) = access(&state, &headers, &project).await?;
    let user = user.ok_or(ApiError(StatusCode::UNAUTHORIZED, "sign in"))?;
    let allowed = match doc {
        "project" => role == Role::Owner,
        _ => role.comments(),
    };
    if !allowed {
        return Err(ApiError(StatusCode::FORBIDDEN, "not yours to change"));
    }
    let db = state.db()?;
    if review_only(db, &project).await? {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "this project is only on its owner's computer",
        ));
    }
    if body.is_empty() || body.len() > common::MAX_UPDATE {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "update too large"));
    }
    let meta = LoroDoc::decode_import_blob_meta(&body, true)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "bad update"))?;
    let mut entry = state.docs.entry(&project, doc).await;
    let mut tx = locked(&state, &mut entry, &project, doc).await?;
    let d = entry.doc.clone().expect("open");
    let have = d.oplog_vv();
    let answer =
        |seq: i64, d: &LoroDoc| Json(json!({ "seq": seq, "vv": vv_hex(d) })).into_response();
    // Nothing new (a resend after a lost answer): fine for anyone.
    if have.includes_vv(&meta.partial_end_vv) {
        tx.commit().await?;
        return Ok(answer(entry.seq, &d));
    }
    // CD-56: the update starts where the server's copy of each peer ends.
    if meta
        .partial_start_vv
        .iter()
        .any(|(peer, start)| have.get(peer).copied().unwrap_or(0) < *start)
    {
        let body = Json(json!({ "error": "missing", "vv": vv_hex(&d), "seq": entry.seq }));
        return Ok((StatusCode::CONFLICT, body).into_response());
    }
    // CD-55: a peer belongs to the first user who sent it. Only peers with new
    // ops count: an update may repeat others' ops the server already has.
    let fresh: Vec<i64> = meta
        .partial_end_vv
        .iter()
        .filter(|(p, end)| have.get(p).copied().unwrap_or(0) < **end)
        .map(|(p, _)| *p as i64)
        .collect();
    if fresh.contains(&(SYS_PEER as i64)) {
        return Err(ApiError(StatusCode::FORBIDDEN, "bad peer"));
    }
    let owners: Vec<(i64, String)> = sqlx::query_as(
        "select peer, \"user\"::text from peers where project = $1::uuid and peer = any($2)",
    )
    .bind(&project)
    .bind(&fresh)
    .fetch_all(&mut *tx)
    .await?;
    if owners.iter().any(|(_, u)| *u != user) {
        return Err(ApiError(StatusCode::FORBIDDEN, "bad peer"));
    }
    if doc == "comments" {
        // Built on ops the server lacks: the rules can't see it until those come.
        // Like CD-56, send from where we are. (The owner's project doc keeps such
        // pieces: a big save goes up one peer at a time, in any order.)
        if d.fork().import(&body).is_ok_and(|s| s.pending.is_some()) {
            let vv = hex::encode(have.encode());
            let body = Json(json!({ "error": "missing", "vv": vv, "seq": entry.seq }));
            return Ok((StatusCode::CONFLICT, body).into_response());
        }
        if !common::comments::rules_ok(&d, &user, role, &body) {
            return Err(ApiError(StatusCode::FORBIDDEN, "comment rules"));
        }
    }
    if d.import(&body).is_err() {
        entry.doc = None;
        return Err(ApiError(StatusCode::BAD_REQUEST, "bad update"));
    }
    let seq = entry.seq + 1;
    let author = meta.partial_end_vv.keys().next().copied().unwrap_or(0) as i64;
    let new_peers: Vec<i64> = fresh
        .iter()
        .copied()
        .filter(|p| !owners.iter().any(|(o, _)| o == p))
        .collect();
    let written: std::result::Result<i64, sqlx::Error> = async {
        sqlx::query(
            "insert into update_log (project, doc, seq, epoch, peer, bytes)
             values ($1::uuid, $2::doc_kind, $3, 0, $4, $5)",
        )
        .bind(&project)
        .bind(doc)
        .bind(seq)
        .bind(author)
        .bind(&body[..])
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "insert into peers (project, peer, \"user\")
             select $1::uuid, p, $3::uuid from unnest($2::bigint[]) as p on conflict do nothing",
        )
        .bind(&project)
        .bind(&new_peers)
        .bind(&user)
        .execute(&mut *tx)
        .await?;
        if doc == "project" {
            sqlx::query("update projects set edited_at = now() where id = $1::uuid")
                .bind(&project)
                .execute(&mut *tx)
                .await?;
        }
        let packed: i64 = sqlx::query_scalar(
            "select coalesce(max(seq), 0) from snapshots where project = $1::uuid and doc = $2::doc_kind",
        )
        .bind(&project)
        .bind(doc)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(packed)
    }
    .await;
    let packed = match written {
        Ok(p) => p,
        Err(e) => {
            // The doc holds ops Postgres lacks: open it again next time.
            entry.doc = None;
            return Err(e.into());
        }
    };
    entry.seq = seq;
    let out = answer(seq, &d);
    drop(entry);
    if seq - packed >= state.docs.pack_rows {
        start_pack(&state, &project, doc);
    }
    Ok(out)
}

/// Packs a doc's history on a task of its own, one pack per doc at a time.
fn start_pack(state: &AppState, project: &str, doc: &'static str) {
    let (Ok(db), Ok(store)) = (state.db(), state.store()) else {
        return;
    };
    let key = (project.to_string(), doc);
    if !state.docs.packing.lock().unwrap().insert(key.clone()) {
        return;
    }
    let (db, store, docs) = (db.clone(), store.clone(), state.docs.clone());
    tokio::spawn(async move {
        if let Err(e) = common::history::pack(&db, &store, &key.0, doc).await {
            tracing::error!(project = %key.0, doc, "pack: {e}");
        }
        docs.packing.lock().unwrap().remove(&key);
    });
}

#[derive(Deserialize)]
pub struct Pull {
    after: Option<i64>,
    vv: Option<String>,
}

/// GET: the rows after a seq, or what a version vector lacks.
pub async fn pull(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, doc)): Path<(String, String)>,
    Query(q): Query<Pull>,
) -> Result<Response> {
    let doc = kind(&doc)?;
    access(&state, &headers, &project).await?;
    let db = state.db()?;
    if review_only(db, &project).await? {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "this project is only on its owner's computer",
        ));
    }
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    if let Some(vv) = q.vv {
        let vv = hex::decode(&vv)
            .ok()
            .and_then(|b| VersionVector::decode(&b).ok())
            .ok_or(ApiError(StatusCode::BAD_REQUEST, "bad vv"))?;
        let mut entry = state.docs.entry(&project, doc).await;
        let tx = locked(&state, &mut entry, &project, doc).await?;
        drop(tx);
        let d = entry.doc.clone().expect("open");
        let rows = if vv.includes_vv(&d.oplog_vv()) {
            vec![]
        } else {
            let bytes = d
                .export(ExportMode::updates(&vv))
                .map_err(|e| internal("export")(e.to_string()))?;
            vec![b64(&bytes)]
        };
        return Ok(
            Json(json!({ "seq": entry.seq, "vv": vv_hex(&d), "rows": rows })).into_response(),
        );
    }
    let after = q
        .after
        .ok_or(ApiError(StatusCode::BAD_REQUEST, "after or vv"))?;
    let now = top(db, &project, doc).await?;
    if after == now {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    if after > now {
        return Ok(Json(json!({ "reset": true, "seq": now })).into_response());
    }
    let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
        "select seq, bytes from update_log where project = $1::uuid and doc = $2::doc_kind
         and seq > $3 order by seq limit $4",
    )
    .bind(&project)
    .bind(doc)
    .bind(after)
    .bind(PAGE_ROWS)
    .fetch_all(db)
    .await?;
    if rows.first().is_none_or(|(s, _)| *s != after + 1) {
        return Ok(Json(json!({ "reset": true, "seq": now })).into_response());
    }
    let last = rows.last().map_or(after, |(s, _)| *s);
    let out: Vec<String> = rows.iter().map(|(_, b)| b64(b)).collect();
    Ok(Json(json!({ "seq": last, "rows": out, "more": last < now })).into_response())
}

/// The project doc's version vector and seq now, under the project's lock
/// held in the returned transaction (named versions, projects.rs).
pub async fn now_vv(
    state: &AppState,
    project: &str,
) -> Result<(Transaction<'static, Postgres>, i64, Vec<u8>)> {
    let mut entry = state.docs.entry(project, "project").await;
    let tx = locked(state, &mut entry, project, "project").await?;
    let d = entry.doc.as_ref().expect("open");
    Ok((tx, entry.seq, d.oplog_vv().encode()))
}

/// Whether the server's project doc has every edit in `vv` (an offline version, projects.rs).
pub async fn has_vv(state: &AppState, project: &str, vv: &VersionVector) -> Result<bool> {
    let mut entry = state.docs.entry(project, "project").await;
    let tx = locked(state, &mut entry, project, "project").await?;
    drop(tx);
    Ok(entry.doc.as_ref().expect("open").oplog_vv().includes_vv(vv))
}

#[cfg(test)]
#[path = "docs_tests.rs"]
mod tests;
