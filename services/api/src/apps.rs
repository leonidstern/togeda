//! Apps connected to an account: the Session app on iPhone and iPad, which
//! records a jam into a project (jams.md). The app opens /connect in the
//! system's sign-in sheet, the signed-in user taps Connect, and the page
//! hands the app a one-time code through the app's own URL. The app trades
//! the code for a token of its own, proving it is the app that asked with
//! the secret behind the code's challenge (as PKCE, with hex for base64).
//!
//! - `POST /v1/apps/code {app, challenge}` (signed in): a code good for 5
//!   minutes, once. `challenge` is hex SHA-256 of the app's secret.
//! - `POST /v1/apps/token {code, verifier, device}`: the app's token.
//! - `GET`/`DELETE /v1/apps/me` (`Authorization: App <token>`): who the app
//!   is connected as; disconnect.
//! - `GET /v1/apps`, `DELETE /v1/apps/{id}` (signed in): the connected
//!   apps, so a lost phone can be disconnected from the browser.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use common::auth::{is_uuid, link_hash};

use crate::blobs::ApiError;
use crate::projects::{getrandom, user};
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

/// The apps that can connect. Each has its own address the page returns to.
const APPS: &[&str] = &["session"];
const DEVICE_MAX: usize = 60;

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

/// The app's token from `Authorization: App <token>`, and its user.
async fn app_user(state: &AppState, headers: &HeaderMap) -> Result<(Vec<u8>, String)> {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("App "))
        .unwrap_or("");
    if token.is_empty() {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "connect the app"));
    }
    let hash = link_hash(token);
    let user: Option<String> = sqlx::query_scalar(
        "update app_links set used_at = now() where hash = $1 returning \"user\"::text",
    )
    .bind(&hash)
    .fetch_optional(state.db()?)
    .await?;
    user.map(|u| (hash, u))
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, "connect the app"))
}

#[derive(Deserialize)]
pub struct CodeReq {
    app: String,
    challenge: String,
}

pub async fn code(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CodeReq>,
) -> Result<Json<Value>> {
    let me = user(&state, &headers).await?;
    if !APPS.contains(&req.app.as_str()) {
        return Err(bad("unknown app"));
    }
    if !is_hex(&req.challenge, 64) {
        return Err(bad("bad challenge"));
    }
    let code = random_hex();
    let db = state.db()?;
    sqlx::query("delete from app_codes where expires_at < now()")
        .execute(db)
        .await?;
    sqlx::query(
        "insert into app_codes (hash, \"user\", app, challenge, expires_at)
         values ($1, $2::uuid, $3, $4, now() + interval '5 minutes')",
    )
    .bind(link_hash(&code))
    .bind(&me)
    .bind(&req.app)
    .bind(&req.challenge)
    .execute(db)
    .await?;
    Ok(Json(json!({ "code": code })))
}

#[derive(Deserialize)]
pub struct TokenReq {
    code: String,
    verifier: String,
    #[serde(default)]
    device: String,
}

pub async fn token(
    State(state): State<AppState>,
    Json(req): Json<TokenReq>,
) -> Result<Json<Value>> {
    let db = state.db()?;
    // One try per code: it is gone whether or not the verifier matches.
    let row: Option<(String, String, String)> = sqlx::query_as(
        "delete from app_codes where hash = $1 and expires_at > now()
         returning \"user\"::text, app, challenge",
    )
    .bind(link_hash(&req.code))
    .fetch_optional(db)
    .await?;
    let Some((user, app, challenge)) = row else {
        return Err(bad("code expired, connect again"));
    };
    if req.verifier.len() < 32 || hex::encode(Sha256::digest(req.verifier.as_bytes())) != challenge
    {
        return Err(bad("code expired, connect again"));
    }
    let device: String = req.device.trim().chars().take(DEVICE_MAX).collect();
    let token = format!("sa_{}{}", random_hex(), random_hex());
    sqlx::query(
        "insert into app_links (\"user\", app, device, hash) values ($1::uuid, $2, $3, $4)",
    )
    .bind(&user)
    .bind(&app)
    .bind(&device)
    .bind(link_hash(&token))
    .execute(db)
    .await?;
    let (name, email) = who(&state, &user).await?;
    Ok(Json(
        json!({ "token": token, "name": name, "email": email }),
    ))
}

async fn who(state: &AppState, user: &str) -> Result<(String, String)> {
    Ok(sqlx::query_as(
        "select coalesce(nullif(name, ''), split_part(email, '@', 1)), email
         from users where id = $1::uuid",
    )
    .bind(user)
    .fetch_one(state.db()?)
    .await?)
}

pub async fn me(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let (_, user) = app_user(&state, &headers).await?;
    let (name, email) = who(&state, &user).await?;
    Ok(Json(json!({ "name": name, "email": email })))
}

pub async fn disconnect_me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let (hash, _) = app_user(&state, &headers).await?;
    sqlx::query("delete from app_links where hash = $1")
        .bind(hash)
        .execute(state.db()?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let me = user(&state, &headers).await?;
    let rows: Vec<(String, String, String, f64, f64)> = sqlx::query_as(
        "select id::text, app, device,
                extract(epoch from created_at)::float8 * 1000,
                extract(epoch from used_at)::float8 * 1000
         from app_links where \"user\" = $1::uuid order by created_at desc",
    )
    .bind(&me)
    .fetch_all(state.db()?)
    .await?;
    let apps: Vec<Value> = rows
        .into_iter()
        .map(|(id, app, device, created, used)| {
            json!({ "id": id, "app": app, "device": device, "createdAt": created, "usedAt": used })
        })
        .collect();
    Ok(Json(json!({ "apps": apps })))
}

pub async fn disconnect(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    let me = user(&state, &headers).await?;
    if !is_uuid(&id) {
        return Err(bad("bad app"));
    }
    sqlx::query("delete from app_links where id = $1::uuid and \"user\" = $2::uuid")
        .bind(&id)
        .bind(&me)
        .execute(state.db()?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
