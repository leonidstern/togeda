//! Prettier links (Leo 2026-10-29): a project's link is
//! /p/<song-name>/<code> and a reviewer's /r/<song-name>-v<n>/<code>. Only the
//! code counts (projects.rs project_code, reviews.rs reviewer_code); the name
//! is for people reading the link. When a link is pasted in a chat app, the
//! web's Pages Function (edge/pages) reads what the preview says from here,
//! and its picture: a card the sharer's page drew (web/src/shareCard.ts).
//!
//! - `GET /v1/links/{code}`: the project behind a link that is on, for the
//!   page to open: `{project, name, mode, owner, card}`. 404 otherwise.
//! - `GET /v1/links/{code}/card.png`: that link's card, a PNG. 404 without one.
//! - `PUT /v1/projects/{id}/card?secs&tracks&bpm` (editors): the PNG, drawn
//!   when someone copies the link; what its text says goes in `card`.
//! - `GET /v1/review/{token}/card`: a reviewer's link, as the preview says it:
//!   `{project, n, label, by, duration, start, times, comments, picture, card}`,
//!   or `{expired, by}`. The token may be the link's code.
//! - `GET /v1/review/{token}/card.png`: the review's card.
//! - `PUT /v1/projects/{id}/reviews/{rv}/card` (editors): the PNG, drawn when
//!   the review is sent.
//! - `PUT /v1/projects/{id}/reviews/{rv}/cover[?from=<rv>]` (editors): the
//!   review's cover picture, a JPEG or PNG; `from` copies another review's.
//!   `GET` the same address (the team) or `GET /v1/review/{token}/cover`
//!   (its reviewers) reads it.

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use common::auth::{is_code, is_uuid, link_hash};
use common::store::card_path;

use crate::blobs::ApiError;
use crate::projects::{access, user, DISPLAY};
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

/// A card is a 1200 x 630 PNG of a few colors: well under this.
pub const CARD_MAX: usize = 1 << 20;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "no such link")
}

fn png(bytes: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            // Chat apps fetch it once; a new card has a new address (?v=).
            (header::CACHE_CONTROL, "public, max-age=300"),
        ],
        bytes,
    )
        .into_response()
}

fn check_png(body: &Bytes) -> Result<()> {
    if body.len() > CARD_MAX {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too big"));
    }
    if !body.starts_with(PNG) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "not a png"));
    }
    Ok(())
}

async fn read_card(state: &AppState, project: &str, which: &str) -> Result<Response> {
    let bytes = state
        .store()?
        .get(&card_path(project, which))
        .await
        .map_err(|e| {
            tracing::error!("card get: {e}");
            ApiError(StatusCode::BAD_GATEWAY, "storage")
        })?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "no card"))?;
    Ok(png(bytes))
}

async fn write_card(state: &AppState, project: &str, which: &str, body: Bytes) -> Result<()> {
    state
        .store()?
        .put(&card_path(project, which), body.to_vec())
        .await
        .map_err(|e| {
            tracing::error!("card put: {e}");
            ApiError(StatusCode::BAD_GATEWAY, "storage")
        })
}

// ---------- A project's link ----------

/// The project behind a link code, when the link is on: (project, name, mode, owner, card).
async fn project_link(
    state: &AppState,
    code: &str,
) -> Result<(String, String, String, String, Option<String>)> {
    if !is_code(code) {
        return Err(not_found());
    }
    sqlx::query_as(&format!(
        "select p.id::text, p.name, l.mode::text, {DISPLAY}, l.card::text
         from share_links l join projects p on p.id = l.project join users u on u.id = p.owner
         where l.code_hash = $1 and l.mode <> 'off' and p.trashed_at is null"
    ))
    .bind(link_hash(code))
    .fetch_optional(state.db()?)
    .await?
    .ok_or_else(not_found)
}

pub async fn open(State(state): State<AppState>, Path(code): Path<String>) -> Result<Json<Value>> {
    let (project, name, mode, owner, card) = project_link(&state, &code).await?;
    let card = card.and_then(|c| serde_json::from_str::<Value>(&c).ok());
    Ok(Json(
        json!({ "project": project, "name": name, "mode": mode, "owner": owner, "card": card }),
    ))
}

pub async fn card(State(state): State<AppState>, Path(code): Path<String>) -> Result<Response> {
    let (project, _, _, _, card) = project_link(&state, &code).await?;
    if card.is_none() {
        return Err(ApiError(StatusCode::NOT_FOUND, "no card"));
    }
    read_card(&state, &project, "song").await
}

#[derive(Deserialize)]
pub struct CardInfo {
    secs: f64,
    tracks: u32,
    bpm: f64,
}

pub async fn put_card(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Query(q): Query<CardInfo>,
    body: Bytes,
) -> Result<StatusCode> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(ApiError(StatusCode::FORBIDDEN, "editors only"));
    }
    check_png(&body)?;
    if !(q.secs.is_finite() && (0.0..1e6).contains(&q.secs))
        || !(q.bpm.is_finite() && (0.0..1000.0).contains(&q.bpm))
        || q.tracks > 10_000
    {
        return Err(ApiError(StatusCode::BAD_REQUEST, "bad card"));
    }
    let me = user(&state, &headers).await?;
    write_card(&state, &project, "song", body).await?;
    // Only a link that exists has a card (Copy Link draws it).
    sqlx::query(&format!(
        "update share_links set card = jsonb_build_object(
           'by', (select {DISPLAY} from users u where u.id = $2::uuid),
           'secs', $3::float8, 'tracks', $4::int, 'bpm', $5::float8,
           'at', extract(epoch from now())::bigint)
         where project = $1::uuid"
    ))
    .bind(&project)
    .bind(&me)
    .bind(q.secs)
    .bind(q.tracks as i32)
    .bind(q.bpm)
    .execute(state.db()?)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- A reviewer's link ----------

pub async fn review_info(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<Value>> {
    let db = state.db()?;
    let review = match crate::reviews::reviewer(&state, &token).await {
        Ok((_, review)) => review,
        Err(ApiError(StatusCode::GONE, _)) => {
            let by: Option<String> = sqlx::query_scalar(&format!(
                "select {DISPLAY} from reviewers v join reviews r on r.id = v.review join users u on u.id = r.created_by
                 where v.token_hash = $1 or v.code_hash = $1"
            ))
            .bind(link_hash(&token))
            .fetch_optional(db)
            .await?;
            return Ok(Json(json!({ "expired": true, "by": by })));
        }
        Err(e) => return Err(e),
    };
    let text: String = sqlx::query_scalar(&format!(
        "select json_build_object(
           'project', p.name, 'n', r.n, 'label', r.label,
           'by', (select {DISPLAY} from users u where u.id = r.created_by),
           'duration', r.duration, 'start', r.start_sec, 'times', r.times,
           'comments', (select count(*) from review_comments c where c.review = r.id and not c.internal and c.parent is null),
           'picture', r.picture is not null, 'card', r.card,
           'at', extract(epoch from r.created_at)::bigint)::text
         from reviews r join projects p on p.id = r.project where r.id = $1::uuid"
    ))
    .bind(&review)
    .fetch_one(db)
    .await?;
    Ok(Json(serde_json::from_str(&text).unwrap_or(Value::Null)))
}

pub async fn review_card(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response> {
    let (_, review) = crate::reviews::reviewer(&state, &token).await?;
    let (project, card): (String, bool) =
        sqlx::query_as("select project::text, card from reviews where id = $1::uuid")
            .bind(&review)
            .fetch_one(state.db()?)
            .await?;
    if !card {
        return Err(ApiError(StatusCode::NOT_FOUND, "no card"));
    }
    read_card(&state, &project, &review).await
}

pub async fn put_review_card(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, review)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(ApiError(StatusCode::FORBIDDEN, "editors only"));
    }
    if !is_uuid(&review) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "bad review"));
    }
    check_png(&body)?;
    let found: Option<i32> =
        sqlx::query_scalar("select 1 from reviews where id = $2::uuid and project = $1::uuid")
            .bind(&project)
            .bind(&review)
            .fetch_optional(state.db()?)
            .await?;
    if found.is_none() {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such review"));
    }
    write_card(&state, &project, &review, body).await?;
    sqlx::query("update reviews set card = true where id = $1::uuid")
        .bind(&review)
        .execute(state.db()?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- A review's cover picture ----------

/// A cover is a square JPEG the page made at most 1,000 px wide: well under this.
pub const COVER_MAX: usize = 1 << 20;

pub(crate) fn cover_path(parent: &str, review: &str) -> String {
    card_path(parent, &format!("{review}.cover"))
}

pub(crate) fn image(kind: String, bytes: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "private, max-age=300".to_string()),
            // The review page is cross-origin isolated (COEP): an <img> from here needs this.
            (
                header::HeaderName::from_static("cross-origin-resource-policy"),
                "cross-origin".to_string(),
            ),
        ],
        bytes,
    )
        .into_response()
}

/// A stored cover as an image: `table` is `reviews` (by `project`) or `album_reviews` (by `album`), `parent` the
/// column that names it, `id` the review's. 404 when it has none.
pub(crate) async fn read_cover(
    state: &AppState,
    table: &'static str,
    parent_col: &'static str,
    parent: &str,
    id: &str,
) -> Result<Response> {
    let kind: Option<String> = sqlx::query_scalar(&format!(
        "select cover from {table} where id = $1::uuid and {parent_col} = $2::uuid"
    ))
    .bind(id)
    .bind(parent)
    .fetch_optional(state.db()?)
    .await?
    .flatten();
    let kind = kind.ok_or(ApiError(StatusCode::NOT_FOUND, "no cover"))?;
    let bytes = state
        .store()?
        .get(&cover_path(parent, id))
        .await
        .map_err(|e| {
            tracing::error!("cover get: {e}");
            ApiError(StatusCode::BAD_GATEWAY, "storage")
        })?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "no cover"))?;
    Ok(image(kind, bytes))
}

/// The review's cover, for its reviewers.
pub async fn review_cover(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response> {
    let (_, review) = crate::reviews::reviewer(&state, &token).await?;
    let project: String =
        sqlx::query_scalar("select project::text from reviews where id = $1::uuid")
            .bind(&review)
            .fetch_one(state.db()?)
            .await?;
    read_cover(&state, "reviews", "project", &project, &review).await
}

/// The review's cover, for the team (the Review tab's picture).
pub async fn team_cover(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, review)): Path<(String, String)>,
) -> Result<Response> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.comments() {
        return Err(ApiError(StatusCode::FORBIDDEN, "no access"));
    }
    if !is_uuid(&review) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "bad review"));
    }
    read_cover(&state, "reviews", "project", &project, &review).await
}

#[derive(Deserialize)]
pub struct CoverFrom {
    from: Option<String>,
}

/// The media type of a cover's bytes, if they're a JPEG or a PNG.
pub(crate) fn cover_kind(body: &[u8]) -> Option<&'static str> {
    if body.starts_with(PNG) {
        Some("image/png")
    } else if body.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else {
        None
    }
}

pub async fn put_review_cover(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, review)): Path<(String, String)>,
    Query(q): Query<CoverFrom>,
    body: Bytes,
) -> Result<StatusCode> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(ApiError(StatusCode::FORBIDDEN, "editors only"));
    }
    if !is_uuid(&review) || q.from.as_deref().is_some_and(|f| !is_uuid(f)) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "bad review"));
    }
    let db = state.db()?;
    let found: Option<i32> =
        sqlx::query_scalar("select 1 from reviews where id = $2::uuid and project = $1::uuid")
            .bind(&project)
            .bind(&review)
            .fetch_optional(db)
            .await?;
    if found.is_none() {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such review"));
    }
    // Another review's cover of the same project (a new version keeps the song's cover), or the bytes sent.
    let (kind, bytes) = match q.from {
        Some(from) => {
            let kind: Option<String> = sqlx::query_scalar(
                "select cover from reviews where id = $1::uuid and project = $2::uuid",
            )
            .bind(&from)
            .bind(&project)
            .fetch_optional(db)
            .await?
            .flatten();
            let kind = kind.ok_or(ApiError(StatusCode::NOT_FOUND, "no cover"))?;
            let bytes = state
                .store()?
                .get(&cover_path(&project, &from))
                .await
                .map_err(|e| {
                    tracing::error!("cover get: {e}");
                    ApiError(StatusCode::BAD_GATEWAY, "storage")
                })?
                .ok_or(ApiError(StatusCode::NOT_FOUND, "no cover"))?;
            (kind, bytes)
        }
        None => {
            if body.len() > COVER_MAX {
                return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too big"));
            }
            let kind =
                cover_kind(&body).ok_or(ApiError(StatusCode::BAD_REQUEST, "not a jpeg or png"))?;
            (kind.to_string(), body.to_vec())
        }
    };
    state
        .store()?
        .put(&cover_path(&project, &review), bytes)
        .await
        .map_err(|e| {
            tracing::error!("cover put: {e}");
            ApiError(StatusCode::BAD_GATEWAY, "storage")
        })?;
    sqlx::query("update reviews set cover = $2 where id = $1::uuid")
        .bind(&review)
        .bind(&kind)
        .execute(db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::cover_kind;

    #[test]
    fn covers_are_jpeg_or_png() {
        assert_eq!(cover_kind(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(cover_kind(&[0xff, 0xd8, 0xff, 0xe0, 0]), Some("image/jpeg"));
        assert_eq!(cover_kind(b"GIF89a"), None);
        assert_eq!(cover_kind(b"<svg"), None);
    }
}
