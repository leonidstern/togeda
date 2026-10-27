//! The plug-in catalog (Leo 2026-10-27): each browser with Togeda Bridge
//! sends every plug-in it loads once per version, with its parameters' names,
//! units, steps and texts, so device pictures can be mapped for the plug-ins
//! people use most. Sent by default, with a notice and a switch to turn it off
//! (Togeda Bridge menu). Signed-in callers only, to keep junk out; who sent
//! it is not stored.
//!
//! - `POST /v1/plugins {plugins: [{id, version, format, name, vendor, tags,
//!   params: [{name, unit, steps, text}]}]}`: adds them, or counts one more
//!   install and keeps the newest parameter list.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::blobs::ApiError;
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

const PLUGINS_MAX: usize = 20;
const PARAMS_MAX: usize = 2048;
const TEXT_MAX: usize = 128;

#[derive(Deserialize, Serialize)]
pub struct Param {
    name: String,
    #[serde(default)]
    unit: String,
    #[serde(default)]
    steps: i32,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
pub struct Plugin {
    id: String,
    version: String,
    format: String,
    name: String,
    vendor: String,
    #[serde(default)]
    tags: String,
    params: Vec<Param>,
}

#[derive(Deserialize)]
pub struct Body {
    plugins: Vec<Plugin>,
}

fn bad(msg: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg)
}

fn short(s: &str) -> bool {
    s.len() <= TEXT_MAX && !s.chars().any(char::is_control)
}

pub async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Body>,
) -> Result<Json<Value>> {
    crate::projects::user(&state, &headers).await?;
    if body.plugins.len() > PLUGINS_MAX {
        return Err(bad("too many plug-ins"));
    }
    for p in &body.plugins {
        let fields = [&p.id, &p.version, &p.format, &p.name, &p.vendor];
        if p.id.is_empty()
            || !fields.iter().all(|s| short(s))
            || p.tags.len() > 512
            || p.params.len() > PARAMS_MAX
        {
            return Err(bad("bad plug-in"));
        }
        if !p
            .params
            .iter()
            .all(|x| short(&x.name) && short(&x.unit) && short(&x.text))
        {
            return Err(bad("bad parameter"));
        }
    }
    let db = state.db()?;
    for p in &body.plugins {
        sqlx::query(
            "insert into plugin_catalog (id, version, format, name, vendor, tags, params)
             values ($1, $2, $3, $4, $5, $6, $7)
             on conflict (id, version) do update set
               installs = plugin_catalog.installs + 1, params = excluded.params,
               name = excluded.name, vendor = excluded.vendor, tags = excluded.tags, last_seen = now()",
        )
        .bind(&p.id)
        .bind(&p.version)
        .bind(&p.format)
        .bind(&p.name)
        .bind(&p.vendor)
        .bind(&p.tags)
        .bind(sqlx::types::Json(&p.params))
        .execute(db)
        .await?;
    }
    Ok(Json(json!({ "ok": true })))
}
