//! A room in the Session app (iPhone and iPad) connected to a project, so
//! the room's jam is recorded into it (jams.md). In a room, the app opens
//! /connect in the system's sign-in sheet; the signed-in user picks one of
//! their projects (or makes one) and taps Connect. The page hands the app a
//! one-time code through the app's own URL, and the app trades the code for
//! a token for that project, proving with the secret behind the code's
//! challenge that it asked for it (as PKCE, with hex for base64). Only the
//! room's host connects. A project whose link is off gets a "can view" link,
//! which the app shares with everyone in the room; viewers can export, and
//! the owner makes people editors from Share as usual.
//!
//! - `POST /v1/apps/code {app, challenge, project, room}` (the project's
//!   owner): a code good for 5 minutes, once. `challenge` is hex SHA-256 of
//!   the app's secret.
//! - `POST /v1/apps/token {code, verifier}`: the app's token, the project
//!   and its link token.
//! - `GET`/`DELETE /v1/apps/me` (`Authorization: App <token>`): the project
//!   the room is connected to, and its link; disconnect.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use common::auth::{link_hash, Role};

use crate::blobs::ApiError;
use crate::projects::{access, getrandom, link_secret, link_token, set_link};
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

/// The apps that can connect. Each has its own address the page returns to.
const APPS: &[&str] = &["session"];
const ROOM_MAX: usize = 80;

fn bad(msg: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg)
}

fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn random_hex() -> String {
    let mut bytes = [0u8; 16];
    getrandom(&mut bytes);
    hex::encode(bytes)
}

/// The app's token from `Authorization: App <token>`, and its project.
async fn app_project(state: &AppState, headers: &HeaderMap) -> Result<(Vec<u8>, String)> {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("App "))
        .unwrap_or("");
    if token.is_empty() {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "connect the room"));
    }
    let hash = link_hash(token);
    let project: Option<String> = sqlx::query_scalar(
        "update app_links set used_at = now() where hash = $1 returning project::text",
    )
    .bind(&hash)
    .fetch_optional(state.db()?)
    .await?;
    project
        .map(|p| (hash, p))
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, "connect the room"))
}

/// The project's name and the token of its link, when the link is on.
async fn project_info(state: &AppState, project: &str) -> Result<Value> {
    let (name, generation, mode): (String, Option<i32>, Option<String>) = sqlx::query_as(
        "select p.name, l.generation, l.mode::text from projects p
         left join share_links l on l.project = p.id where p.id = $1::uuid",
    )
    .bind(project)
    .fetch_one(state.db()?)
    .await?;
    let link = match (generation, mode.as_deref()) {
        (Some(g), Some(m)) if m != "off" => Some(link_token(link_secret(state)?, project, g)),
        _ => None,
    };
    Ok(json!({ "project": { "id": project, "name": name }, "link": link }))
}

#[derive(Deserialize)]
pub struct CodeReq {
    app: String,
    challenge: String,
    project: String,
    #[serde(default)]
    room: String,
}

pub async fn code(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CodeReq>,
) -> Result<Json<Value>> {
    if !APPS.contains(&req.app.as_str()) {
        return Err(bad("unknown app"));
    }
    if !is_hex(&req.challenge, 64) {
        return Err(bad("bad challenge"));
    }
    let (me, role) = access(&state, &headers, &req.project).await?;
    let Some(me) = me.filter(|_| role == Role::Owner) else {
        return Err(ApiError(StatusCode::FORBIDDEN, "owner only"));
    };
    let db = state.db()?;
    // Everyone in the room can view the jam through the project's link; the
    // owner makes people editors later. A link already on stays as it is.
    let mode: Option<String> =
        sqlx::query_scalar("select mode::text from share_links where project = $1::uuid")
            .bind(&req.project)
            .fetch_optional(db)
            .await?;
    if mode.is_none_or(|m| m == "off") {
        let _ = set_link(&state, &req.project, "view", false).await?;
    }
    sqlx::query("delete from app_codes where expires_at < now()")
        .execute(db)
        .await?;
    let code = random_hex();
    let room: String = req.room.trim().chars().take(ROOM_MAX).collect();
    sqlx::query(
        "insert into app_codes (hash, \"user\", project, app, challenge, expires_at)
         values ($1, $2::uuid, $3::uuid, $4, $5, now() + interval '5 minutes')",
    )
    .bind(link_hash(&format!("{code}:{room}")))
    .bind(&me)
    .bind(&req.project)
    .bind(&req.app)
    .bind(&req.challenge)
    .execute(db)
    .await?;
    // The room's name rides in the code, so the app can't change it later.
    Ok(Json(json!({ "code": format!("{code}:{room}") })))
}

#[derive(Deserialize)]
pub struct TokenReq {
    code: String,
    verifier: String,
}

pub async fn token(
    State(state): State<AppState>,
    Json(req): Json<TokenReq>,
) -> Result<Json<Value>> {
    let db = state.db()?;
    // One try per code: it is gone whether or not the verifier matches.
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "delete from app_codes where hash = $1 and expires_at > now()
         returning \"user\"::text, project::text, app, challenge",
    )
    .bind(link_hash(&req.code))
    .fetch_optional(db)
    .await?;
    let Some((user, project, app, challenge)) = row else {
        return Err(bad("code expired, connect again"));
    };
    if req.verifier.len() < 32 || hex::encode(Sha256::digest(req.verifier.as_bytes())) != challenge
    {
        return Err(bad("code expired, connect again"));
    }
    let room = req.code.split_once(':').map(|(_, r)| r).unwrap_or("");
    let token = format!("sa_{}{}", random_hex(), random_hex());
    sqlx::query(
        "insert into app_links (\"user\", project, app, room, hash)
         values ($1::uuid, $2::uuid, $3, $4, $5)",
    )
    .bind(&user)
    .bind(&project)
    .bind(&app)
    .bind(room)
    .bind(link_hash(&token))
    .execute(db)
    .await?;
    let mut info = project_info(&state, &project).await?;
    info["token"] = json!(token);
    Ok(Json(info))
}

pub async fn me(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let (_, project) = app_project(&state, &headers).await?;
    Ok(Json(project_info(&state, &project).await?))
}

pub async fn disconnect_me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let (hash, _) = app_project(&state, &headers).await?;
    sqlx::query("delete from app_links where hash = $1")
        .bind(hash)
        .execute(state.db()?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
