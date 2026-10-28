//! Plug-in settings (Leo 2026-10-27: keep them out of the database). The
//! page stores a plug-in's settings here by their SHA-256 and writes only the
//! hash into the project (model.ts `sh`), so tweaking a plug-in no longer
//! copies its whole state into the edit history.
//!
//! - `PUT /v1/projects/{id}/fx-states/{hash}` (editors): the raw bytes; the
//!   hash must match. Written once: the same hash is always the same bytes.
//! - `GET /v1/projects/{id}/fx-states/{hash}` (any role): the bytes.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};

use common::store::fx_path;

use crate::blobs::ApiError;
use crate::AppState;

/// Settings larger than this stay out of the project (the page says so).
pub const MAX_BYTES: usize = 4 << 20;

type Result<T> = std::result::Result<T, ApiError>;

fn check_hash(hash: &str) -> Result<()> {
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

pub async fn put(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, hash)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    check_hash(&hash)?;
    let (_, role) = crate::projects::access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(ApiError(StatusCode::FORBIDDEN, "editors only"));
    }
    if body.is_empty() || body.len() > MAX_BYTES {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too big"));
    }
    if hex::encode(Sha256::digest(&body)) != hash {
        return Err(ApiError(StatusCode::BAD_REQUEST, "hash mismatch"));
    }
    state
        .store()?
        .put(&fx_path(&project, &hash), body.to_vec())
        .await
        .map_err(|e| {
            tracing::error!("fx state put: {e}");
            ApiError(StatusCode::BAD_GATEWAY, "storage")
        })?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn get(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, hash)): Path<(String, String)>,
) -> Result<Response> {
    check_hash(&hash)?;
    crate::projects::access(&state, &headers, &project).await?;
    let bytes = state
        .store()?
        .get(&fx_path(&project, &hash))
        .await
        .map_err(|e| {
            tracing::error!("fx state get: {e}");
            ApiError(StatusCode::BAD_GATEWAY, "storage")
        })?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "no such settings"))?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable",
            ),
        ],
        bytes,
    )
        .into_response())
}
