//! Audio blobs (collab-data.md section 9): claim hashes, open upload
//! sessions, queue verification, issue media tokens, report state.
//!
//! - `POST /v1/blobs/check {project, files: [{hash, size, kind?}]}` (editors):
//!   per hash `have` (a verified copy the caller may use, CD-80) or `upload`
//!   with an upload session for the media edge (CD-78). An open session for
//!   the same user, project and hash is reused, so uploads resume. `kind` is
//!   `audio` (the default), `video`, a picture copy (video design B), or
//!   `voice`, a voice note on a comment, which commenters may upload too (at
//!   most VOICE_MAX_BYTES each), or `proxy` with `of`: a quick copy of the
//!   file `of` that a Mac made before its original goes up (cloud upload
//!   pick 5), kept for this project only (`client_proxies`).
//! - `POST /v1/blobs/{hash}/complete {upload}`: the bytes are staged; queue
//!   verification (CD-79). The uploader signs in, or sends the upload's own
//!   `X-Upload-Token` (the Mac app sends a project's files without an
//!   account, cloud upload pick 6).
//! - `POST /v1/blobs/tokens {project, hashes}` (any role): 1-hour download
//!   tokens for hashes verified in the project (CD-83).
//! - `POST /v1/blobs/status {project, hashes}` (any role): state per hash as
//!   this project sees it (CD-86).
//! - `GET /v1/library`: the caller's own audio from all their projects (My
//!   Library in the browser panel). Files claimed with a `name` land there.

use std::collections::HashMap;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;

use common::auth::{is_uuid, Role};
use common::media::{MAX_FILE_BYTES, PART_SIZE, SINGLE_PUT_MAX};
use common::tokens;

use crate::AppState;

const TOKEN_SECONDS: u64 = 3600;
const UPLOAD_TOKEN_SECONDS: u64 = 24 * 3600;
const MAX_HASHES: usize = 1000;
const LIBRARY_NAME_MAX: usize = 200;
const LIBRARY_MAX: i64 = 2000;
/// A minute of voice: about 250 KB as Opus, more as Safari's AAC.
pub(crate) const VOICE_MAX_BYTES: i64 = 2_000_000;
/// A quick copy at 80 kbps a channel: a 2 GB original makes far less.
const QUICK_MAX_BYTES: i64 = 512 << 20;

pub struct ApiError(pub StatusCode, pub &'static str);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!("database: {e}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "database")
    }
}

type Result<T> = std::result::Result<T, ApiError>;

/// A SHA-256 as 64 lower-case hex digits (presets' and plug-in settings' keys).
pub(crate) fn check_hash(hash: &str) -> Result<()> {
    let ok = hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if ok {
        Ok(())
    } else {
        Err(ApiError(StatusCode::BAD_REQUEST, "bad hash"))
    }
}

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Signs the caller in and returns (user id, role in the project). A
/// signed-out link viewer has an empty user id and can only read.
async fn caller(state: &AppState, headers: &HeaderMap, project: &str) -> Result<(String, Role)> {
    let (user, role) = crate::projects::access(state, headers, project).await?;
    Ok((user.unwrap_or_default(), role))
}

fn secret(state: &AppState) -> Result<&str> {
    state.media_secret.as_deref().ok_or(ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        "media not configured",
    ))
}

#[derive(Deserialize)]
pub struct FileClaim {
    hash: String,
    size: i64,
    /// The file's name, for the caller's library.
    #[serde(default)]
    name: Option<String>,
    /// `video` for a picture copy, `voice` for a comment's voice note,
    /// `proxy` for a quick copy; anything else is audio.
    #[serde(default)]
    kind: Option<String>,
    /// A quick copy's original (kind `proxy`).
    #[serde(default)]
    of: Option<String>,
}

impl FileClaim {
    /// A voice note of `size` bytes (a reviewer's, reviews.rs).
    pub(crate) fn voice(hash: &str, size: i64) -> Self {
        FileClaim {
            hash: hash.to_string(),
            size,
            name: None,
            kind: Some("voice".into()),
            of: None,
        }
    }

    fn kind(&self) -> &'static str {
        match self.kind.as_deref() {
            Some("video") => "video",
            Some("voice") => "voice",
            Some("proxy") => "proxy",
            _ => "audio",
        }
    }
}

#[derive(Deserialize)]
pub struct CheckReq {
    project: String,
    files: Vec<FileClaim>,
}

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub(crate) enum Answer {
    Have,
    Upload {
        upload: String,
        token: String,
        size: i64,
        /// Multipart with `part_size` parts above SINGLE_PUT_MAX bytes.
        multipart: bool,
        #[serde(rename = "partSize")]
        part_size: i64,
    },
    Refused {
        reason: &'static str,
    },
}

pub async fn check(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CheckReq>,
) -> Result<Json<Value>> {
    let (user, role) = caller(&state, &headers, &req.project).await?;
    // Commenters record voice notes; everything else is for editors.
    let voice_only = req.files.iter().all(|f| f.kind() == "voice");
    if !(role.edits() || (voice_only && role.comments() && !user.is_empty())) {
        return Err(ApiError(StatusCode::FORBIDDEN, "editors only"));
    }
    if req.files.len() > MAX_HASHES {
        return Err(ApiError(StatusCode::BAD_REQUEST, "too many files"));
    }
    let secret = secret(&state)?.to_string();
    let db = state.db()?;
    let mut out = HashMap::new();
    for f in req.files {
        let answer = if !is_hash(&f.hash) {
            Answer::Refused { reason: "bad_hash" }
        } else if f.size <= 0
            || f.size > MAX_FILE_BYTES
            || (f.kind() == "voice" && f.size > VOICE_MAX_BYTES)
            || (f.kind() == "proxy" && f.size > QUICK_MAX_BYTES)
        {
            Answer::Refused {
                reason: "too_large",
            }
        } else if f.kind() == "proxy" && !quick_for(db, &req.project, f.of.as_deref()).await? {
            // A quick copy only of a file this song has.
            Answer::Refused { reason: "of" }
        } else {
            claim(db, &req.project, &user, &f, &secret).await?
        };
        if let (Some(name), false) = (
            &f.name,
            matches!(answer, Answer::Refused { .. }) || f.kind() == "proxy",
        ) {
            remember(db, &user, &req.project, &f.hash, name).await?;
        }
        out.insert(f.hash, answer);
    }
    Ok(Json(json!({ "files": out })))
}

/// `of` names a file the project has (any state: its quick copy goes up first).
async fn quick_for(db: &PgPool, project: &str, of: Option<&str>) -> Result<bool> {
    let Some(of) = of.filter(|h| is_hash(h)) else {
        return Ok(false);
    };
    Ok(sqlx::query_scalar(
        "select exists (select 1 from blob_refs r join blobs b on b.hash = r.hash
                        where r.project = $1::uuid and r.hash = decode($2, 'hex') and b.kind = 'audio')",
    )
    .bind(project)
    .bind(of)
    .fetch_one(db)
    .await?)
}

/// Adds a file to the caller's library; the first name it came with stays.
async fn remember(db: &PgPool, user: &str, project: &str, hash: &str, name: &str) -> Result<()> {
    let name: String = name.trim().chars().take(LIBRARY_NAME_MAX).collect();
    if user.is_empty() || name.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "insert into library_items (\"user\", hash, name, project)
         values ($1::uuid, decode($2, 'hex'), $3, $4::uuid)
         on conflict do nothing",
    )
    .bind(user)
    .bind(hash)
    .bind(&name)
    .bind(project)
    .execute(db)
    .await?;
    Ok(())
}

pub(crate) async fn claim(
    db: &PgPool,
    project: &str,
    user: &str,
    f: &FileClaim,
    secret: &str,
) -> Result<Answer> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "insert into blobs (hash, size, holder, kind) values (decode($1, 'hex'), $2, $3::uuid, $4)
         on conflict (hash) do nothing",
    )
    .bind(&f.hash)
    .bind(f.size)
    .bind(user)
    .bind(f.kind())
    .execute(&mut *tx)
    .await?;
    // The same bytes can't be audio for one project and a picture for another.
    // Until a file checks out its kind is only each upload's claim
    // (uploads.kind), so a claim alone can't keep a file out for others.
    let (kind, ready): (String, bool) =
        sqlx::query_as("select kind, state = 'ready' from blobs where hash = decode($1, 'hex')")
            .bind(&f.hash)
            .fetch_one(&mut *tx)
            .await?;
    if ready && kind != f.kind() {
        tx.rollback().await?;
        return Ok(Answer::Refused { reason: "kind" });
    }
    sqlx::query(
        "insert into blob_refs (project, hash) values ($1::uuid, decode($2, 'hex'))
         on conflict do nothing",
    )
    .bind(project)
    .bind(&f.hash)
    .execute(&mut *tx)
    .await?;

    // CD-80: skip the upload only if the caller already proved possession,
    // here or in another project they can open.
    let have: bool = sqlx::query_scalar(
        "select b.state = 'ready' and exists (
            select 1 from blob_refs r
            join members m on m.project = r.project and m.\"user\" = $3::uuid
            join projects p on p.id = r.project and p.trashed_at is null
            where r.hash = b.hash and r.state = 'verified'
              -- a quick copy was checked for one project and stays there
              and (b.kind <> 'proxy' or r.project = $1::uuid))
         from blobs b where b.hash = decode($2, 'hex')",
    )
    .bind(project)
    .bind(&f.hash)
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    if have {
        sqlx::query(
            "update blob_refs set state = 'verified'
             where project = $1::uuid and hash = decode($2, 'hex')",
        )
        .bind(project)
        .bind(&f.hash)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Answer::Have);
    }

    let invalid: bool =
        sqlx::query_scalar("select state = 'invalid' from blobs where hash = decode($1, 'hex')")
            .bind(&f.hash)
            .fetch_one(&mut *tx)
            .await?;
    if invalid {
        // Bytes with this hash were verified and are not audio we can read.
        tx.commit().await?;
        return Ok(Answer::Refused { reason: "invalid" });
    }

    let open: Option<String> = sqlx::query_scalar(
        "select id::text from uploads
         where project = $1::uuid and hash = decode($2, 'hex') and \"user\" = $3::uuid
           and size = $4 and state = 'open' and expires_at > now() and coalesce(kind, $5) = $5
         order by created_at desc limit 1",
    )
    .bind(project)
    .bind(&f.hash)
    .bind(user)
    .bind(f.size)
    .bind(f.kind())
    .fetch_optional(&mut *tx)
    .await?;
    let upload = match open {
        Some(id) => id,
        None => {
            sqlx::query_scalar(
                "insert into uploads (hash, project, \"user\", size, kind, quick_of)
                 values (decode($1, 'hex'), $2::uuid, $3::uuid, $4, $5, decode($6, 'hex')) returning id::text",
            )
            .bind(&f.hash)
            .bind(project)
            .bind(user)
            .bind(f.size)
            .bind(f.kind())
            .bind(f.of.as_deref().filter(|_| f.kind() == "proxy"))
            .fetch_one(&mut *tx)
            .await?
        }
    };
    // Others see who holds the missing audio (CD-86, PUX-52).
    sqlx::query(
        "update blobs set state = 'uploading', holder = $2::uuid, error = null, updated_at = now()
         where hash = decode($1, 'hex') and state in ('pending', 'failed', 'uploading')",
    )
    .bind(&f.hash)
    .bind(user)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let expiry = tokens::now() + UPLOAD_TOKEN_SECONDS;
    Ok(Answer::Upload {
        token: tokens::upload(secret, &upload, f.size, expiry),
        upload,
        size: f.size,
        multipart: f.size > SINGLE_PUT_MAX,
        part_size: PART_SIZE,
    })
}

#[derive(Deserialize)]
pub struct CompleteReq {
    upload: String,
}

pub async fn complete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hash): Path<String>,
    Json(req): Json<CompleteReq>,
) -> Result<impl IntoResponse> {
    if !is_hash(&hash) || !is_uuid(&req.upload) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "bad request"));
    }
    let db = state.db()?;
    let row: Option<(String, String, i64)> = sqlx::query_as(
        "select project::text, \"user\"::text, size from uploads where id = $1::uuid and hash = decode($2, 'hex')",
    )
    .bind(&req.upload)
    .bind(&hash)
    .fetch_optional(db)
    .await?;
    let (project, owner, size) = row.ok_or(ApiError(StatusCode::NOT_FOUND, "no such upload"))?;
    // The Mac app's uploader (cloud upload pick 6) has the upload's token, not an account.
    if let Some(token) = headers.get("x-upload-token").and_then(|v| v.to_str().ok()) {
        let secret = secret(&state)?;
        if !tokens::upload_ok(secret, &req.upload, size, token) {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "that upload token isn't good",
            ));
        }
        finish_upload(db, &req.upload, &owner).await?;
        return Ok((StatusCode::ACCEPTED, Json(json!({ "state": "verifying" }))));
    }
    let (user, _) = caller(&state, &headers, &project).await?;
    if user.is_empty() {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "sign in"));
    }
    finish_upload(db, &req.upload, &user).await?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "state": "verifying" }))))
}

/// The upload's bytes are staged: queue media-jobs to check them (once).
pub(crate) async fn finish_upload(db: &PgPool, upload: &str, user: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    let done = sqlx::query(
        "update uploads set state = 'complete'
         where id = $1::uuid and \"user\" = $2::uuid and state = 'open'",
    )
    .bind(upload)
    .bind(user)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 1 {
        sqlx::query("insert into media_jobs (upload) values ($1::uuid) on conflict do nothing")
            .bind(upload)
            .execute(&mut *tx)
            .await?;
        sqlx::query("select pg_notify('media_jobs', '')")
            .execute(&mut *tx)
            .await?;
    } else {
        // Nothing queued now: fine for the owner's retry of an upload already
        // queued, but not an answer of "verifying" for one that isn't theirs
        // or that failed (Stop Sharing, media-jobs).
        let queued: bool = sqlx::query_scalar(
            "select exists (select 1 from uploads
                            where id = $1::uuid and \"user\" = $2::uuid
                              and state in ('complete', 'verified'))",
        )
        .bind(upload)
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
        if !queued {
            return Err(ApiError(StatusCode::NOT_FOUND, "no such upload"));
        }
    }
    tx.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct StatusRow {
    hash: String,
    blob: String,
    reference: String,
    holder: Option<String>,
    holder_name: Option<String>,
    format: Option<String>,
    rate: Option<i32>,
    channels: Option<i32>,
    frames: Option<i64>,
    error: Option<String>,
    /// Its quick copy, checked and readable here (cloud upload pick 5).
    quick: Option<String>,
    size: i64,
}

#[derive(Deserialize)]
pub struct HashesReq {
    project: String,
    hashes: Vec<String>,
}

fn valid_hashes(hashes: &[String]) -> Result<()> {
    if hashes.len() > MAX_HASHES || !hashes.iter().all(|h| is_hash(h)) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "bad hashes"));
    }
    Ok(())
}

pub async fn download_tokens(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<HashesReq>,
) -> Result<Json<Value>> {
    valid_hashes(&req.hashes)?;
    caller(&state, &headers, &req.project).await?;
    let secret = secret(&state)?;
    let verified: Vec<String> = sqlx::query_scalar(
        "select encode(hash, 'hex') from blob_refs
         where project = $1::uuid and state = 'verified'
           and encode(hash, 'hex') = any($2)",
    )
    .bind(&req.project)
    .bind(&req.hashes)
    .fetch_all(state.db()?)
    .await?;
    let expiry = tokens::now() + TOKEN_SECONDS;
    let out: HashMap<_, _> = verified
        .into_iter()
        .map(|h| {
            let t = tokens::download(secret, &h, expiry);
            (h, t)
        })
        .collect();
    Ok(Json(json!({ "expires": expiry, "tokens": out })))
}

#[derive(Deserialize)]
pub struct AdoptReq {
    project: String,
    from: String,
    hashes: Vec<String>,
}

/// Audio that plays in another project the caller can open, for this one
/// without uploading it again (Import Tracks, Save as New Project): CD-80's
/// proof of possession is that project's verified copy. Editors of this
/// project who are members of `from` (a share link to it isn't enough: a
/// link visitor could otherwise keep its files for good). Answers the hashes
/// this project may now read.
pub async fn adopt(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AdoptReq>,
) -> Result<Json<Value>> {
    valid_hashes(&req.hashes)?;
    let (user, role) = caller(&state, &headers, &req.project).await?;
    if !role.edits() {
        return Err(ApiError(StatusCode::FORBIDDEN, "editors only"));
    }
    caller(&state, &headers, &req.from).await?;
    let db = state.db()?;
    let mut tx = db.begin().await?;
    let ready: Vec<String> = sqlx::query_scalar(
        "select encode(r.hash, 'hex') from blob_refs r join blobs b on b.hash = r.hash
         where r.project = $1::uuid and r.state = 'verified' and b.state = 'ready'
           and b.kind <> 'proxy' -- a quick copy stays with the song it was made for
           and encode(r.hash, 'hex') = any($2)
           and exists (select 1 from members m where m.project = $1::uuid and m.\"user\" = $3::uuid)",
    )
    .bind(&req.from)
    .bind(&req.hashes)
    .bind(&user)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query(
        "insert into blob_refs (project, hash, state)
         select $1::uuid, decode(h, 'hex'), 'verified' from unnest($2::text[]) h
         on conflict (project, hash) do update set state = 'verified'",
    )
    .bind(&req.project)
    .bind(&ready)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "hashes": ready })))
}

pub async fn status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<HashesReq>,
) -> Result<Json<Value>> {
    valid_hashes(&req.hashes)?;
    caller(&state, &headers, &req.project).await?;
    let rows: Vec<StatusRow> = sqlx::query_as(
        "select encode(b.hash, 'hex') as hash, b.state::text as blob, r.state::text as reference,
                hm.\"user\"::text as holder, u.name as holder_name, b.format, b.rate, b.channels,
                b.frames, b.error, b.size,
                (select encode(cp.proxy, 'hex') from client_proxies cp
                 join blob_refs qr on qr.project = cp.project and qr.hash = cp.proxy and qr.state = 'verified'
                 join blobs qb on qb.hash = cp.proxy and qb.state = 'ready' and qb.kind = 'proxy'
                 where cp.project = r.project and cp.hash = r.hash) as quick
         from blob_refs r join blobs b on b.hash = r.hash
         -- Who holds the file only when they're in this project: anyone can
         -- add a hash to a project they edit, and mustn't learn who has it elsewhere.
         left join members hm on hm.project = r.project and hm.\"user\" = b.holder
         left join users u on u.id = hm.\"user\"
         where r.project = $1::uuid and encode(r.hash, 'hex') = any($2)",
    )
    .bind(&req.project)
    .bind(&req.hashes)
    .fetch_all(state.db()?)
    .await?;
    let out: HashMap<_, _> = rows
        .into_iter()
        .map(|r| {
            // Ready only once this project may read it (CD-80).
            let st = match (r.blob.as_str(), r.reference.as_str()) {
                ("ready", "verified") => "ready",
                ("ready", _) | ("uploading", _) => "uploading",
                ("invalid", _) => "invalid",
                ("failed", _) => "failed",
                _ => "pending",
            };
            let v = json!({
                "state": st, "holder": r.holder, "holderName": r.holder_name,
                "format": r.format, "rate": r.rate, "channels": r.channels,
                "frames": r.frames, "error": r.error, "quick": r.quick, "size": r.size,
            });
            (r.hash, v)
        })
        .collect();
    Ok(Json(json!({ "blobs": out })))
}

#[derive(sqlx::FromRow)]
struct LibraryRow {
    hash: String,
    name: String,
    size: i64,
    rate: Option<i32>,
    frames: Option<i64>,
    project: Option<String>,
    project_name: Option<String>,
    added: f64,
}

/// The caller's library, newest first: files they brought in that are
/// verified and still readable through a project they belong to (CD-80), so
/// a check from any project they edit answers `have`. The project is where
/// the file first came in, while the caller can still open it.
pub async fn library(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let user = crate::projects::user(&state, &headers).await?;
    let rows: Vec<LibraryRow> = sqlx::query_as(
        "select encode(l.hash, 'hex') as hash, l.name, b.size, b.rate, b.frames,
                p.id::text as project, p.name as project_name,
                extract(epoch from l.added_at)::float8 * 1000 as added
         from library_items l
         join blobs b on b.hash = l.hash and b.state = 'ready'
         left join projects p on p.id = l.project and p.trashed_at is null
           and exists (select 1 from members m where m.project = p.id and m.\"user\" = l.\"user\")
         where l.\"user\" = $1::uuid
           and exists (
             select 1 from blob_refs r
             join members m on m.project = r.project and m.\"user\" = l.\"user\"
             join projects q on q.id = r.project and q.trashed_at is null
             where r.hash = l.hash and r.state = 'verified')
         order by l.added_at desc
         limit $2",
    )
    .bind(&user)
    .bind(LIBRARY_MAX)
    .fetch_all(state.db()?)
    .await?;
    let files: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "hash": r.hash, "name": r.name, "size": r.size,
                "seconds": match (r.rate, r.frames) {
                    (Some(rate), Some(frames)) if rate > 0 => Some(frames as f64 / rate as f64),
                    _ => None,
                },
                "project": r.project, "projectName": r.project_name, "added": r.added.round() as i64,
            })
        })
        .collect();
    Ok(Json(json!({ "files": files })))
}
