//! Audio blobs (collab-data.md section 9): claim hashes, open upload
//! sessions, queue verification, issue media tokens, report state.
//!
//! - `POST /v1/blobs/check {project, files: [{hash, size}]}` (editors): per
//!   hash `have` (a verified copy the caller may use, CD-80) or `upload` with
//!   an upload session for the media edge (CD-78). An open session for the
//!   same user, project and hash is reused, so uploads resume.
//! - `POST /v1/blobs/{hash}/complete {upload}`: the bytes are staged; queue
//!   verification (CD-79).
//! - `POST /v1/blobs/tokens {project, hashes}` (any role): 1-hour download
//!   tokens for hashes verified in the project (CD-83).
//! - `POST /v1/blobs/status {project, hashes}` (any role): state per hash as
//!   this project sees it (CD-86).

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

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Signs the caller in and returns (user id, role in the project).
async fn caller(state: &AppState, headers: &HeaderMap, project: &str) -> Result<(String, Role)> {
    let db = state.db()?;
    if !is_uuid(project) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "bad project"));
    }
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    let dev_user = headers.get("x-dev-user").and_then(|v| v.to_str().ok());
    let user = state
        .auth
        .identify(db, dev_user, token)
        .await
        .map_err(|_| ApiError(StatusCode::UNAUTHORIZED, "sign in"))?;
    let role = state
        .auth
        .role(db, project, &user)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "database"))?
        .ok_or(ApiError(StatusCode::FORBIDDEN, "no access"))?;
    Ok((user, role))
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
}

#[derive(Deserialize)]
pub struct CheckReq {
    project: String,
    files: Vec<FileClaim>,
}

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "lowercase")]
enum Answer {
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
    if !role.edits() {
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
        } else if f.size <= 0 || f.size > MAX_FILE_BYTES {
            Answer::Refused {
                reason: "too_large",
            }
        } else {
            claim(db, &req.project, &user, &f, &secret).await?
        };
        out.insert(f.hash, answer);
    }
    Ok(Json(json!({ "files": out })))
}

async fn claim(
    db: &PgPool,
    project: &str,
    user: &str,
    f: &FileClaim,
    secret: &str,
) -> Result<Answer> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "insert into blobs (hash, size, holder) values (decode($1, 'hex'), $2, $3::uuid)
         on conflict (hash) do nothing",
    )
    .bind(&f.hash)
    .bind(f.size)
    .bind(user)
    .execute(&mut *tx)
    .await?;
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
            where r.hash = b.hash and r.state = 'verified')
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
           and size = $4 and state = 'open' and expires_at > now()
         order by created_at desc limit 1",
    )
    .bind(project)
    .bind(&f.hash)
    .bind(user)
    .bind(f.size)
    .fetch_optional(&mut *tx)
    .await?;
    let upload = match open {
        Some(id) => id,
        None => {
            sqlx::query_scalar(
                "insert into uploads (hash, project, \"user\", size)
                 values (decode($1, 'hex'), $2::uuid, $3::uuid, $4) returning id::text",
            )
            .bind(&f.hash)
            .bind(project)
            .bind(user)
            .bind(f.size)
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
    let project: Option<String> = sqlx::query_scalar(
        "select project::text from uploads where id = $1::uuid and hash = decode($2, 'hex')",
    )
    .bind(&req.upload)
    .bind(&hash)
    .fetch_optional(db)
    .await?;
    let project = project.ok_or(ApiError(StatusCode::NOT_FOUND, "no such upload"))?;
    let (user, _) = caller(&state, &headers, &project).await?;
    let mut tx = db.begin().await?;
    let done = sqlx::query(
        "update uploads set state = 'complete'
         where id = $1::uuid and \"user\" = $2::uuid and state = 'open'",
    )
    .bind(&req.upload)
    .bind(&user)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 1 {
        sqlx::query("insert into media_jobs (upload) values ($1::uuid) on conflict do nothing")
            .bind(&req.upload)
            .execute(&mut *tx)
            .await?;
        sqlx::query("select pg_notify('media_jobs', '')")
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "state": "verifying" }))))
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

pub async fn status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<HashesReq>,
) -> Result<Json<Value>> {
    valid_hashes(&req.hashes)?;
    caller(&state, &headers, &req.project).await?;
    let rows: Vec<StatusRow> = sqlx::query_as(
        "select encode(b.hash, 'hex') as hash, b.state::text as blob, r.state::text as reference,
                b.holder::text as holder, u.name as holder_name, b.format, b.rate, b.channels,
                b.frames, b.error
         from blob_refs r join blobs b on b.hash = r.hash
         left join users u on u.id = b.holder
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
                "frames": r.frames, "error": r.error,
            });
            (r.hash, v)
        })
        .collect();
    Ok(Json(json!({ "blobs": out })))
}
