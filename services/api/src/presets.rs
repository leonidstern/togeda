//! Rack and plug-in presets (Leo 2026-10-29, picks A1 B1 C1): saved to the
//! signed-in person's account, so they show in the browser panel of every
//! project on every computer. Only the owner reads or changes them; sharing
//! goes through projects (loading a preset copies it into the project).
//!
//! - `GET /v1/presets`: the caller's presets without their bodies
//!   ({id, kind, name, plugin, plugins, colors, updatedAt}), by name.
//! - `GET /v1/presets/{id}`: one preset with its body.
//! - `POST /v1/presets {kind, name, plugin, plugins, body, colors}`: saves a new one -> {id}.
//! - `PUT /v1/presets/{id} {…same}`: saves over one (Save in the rack's menu).
//! - `PATCH /v1/presets/{id} {name?, colors?}`: renames one, or puts it in
//!   the colored collections (a bit for each of the five).
//! - `DELETE /v1/presets/{id}`.
//! - `PUT|GET /v1/presets/states/{hash}`: a plug-in's settings for the
//!   caller's presets, by SHA-256, written once (as fxstates.rs per project).

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use common::auth::is_uuid;
use common::store::preset_path;

use crate::blobs::ApiError;
use crate::projects::user;
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

/// A preset's body: a rack of plug-ins with parameter names fits easily.
pub const BODY_MAX: usize = 512 << 10;
/// Settings as fxstates.rs takes them.
pub const STATE_MAX: usize = crate::fxstates::MAX_BYTES;
const NAME_MAX: usize = 64;
const PLUGINS_MAX: usize = 64;
const TEXT_MAX: usize = 128;
const PER_USER: i64 = 2000;

fn bad(msg: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg)
}
fn missing() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "no such preset")
}

#[derive(Deserialize)]
pub struct Plugin {
    name: String,
    #[serde(default)]
    vendor: String,
    #[serde(default)]
    format: String,
}

#[derive(Deserialize)]
pub struct Preset {
    kind: String,
    name: String,
    #[serde(default)]
    plugin: Option<String>,
    #[serde(default)]
    plugins: Vec<Plugin>,
    body: Value,
    #[serde(default)]
    colors: i16,
    /// A preset saved with no network (web/src/outbox.ts): its own id, so the
    /// page uses it at once and a retry makes no second one.
    #[serde(default)]
    id: Option<String>,
}

/// A bit for each of the five collections.
const COLORS: i16 = 0b11111;

/// The name, trimmed, or an error.
fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX || name.chars().any(char::is_control) {
        return Err(bad("name: 1 to 64 characters"));
    }
    Ok(name.to_string())
}

/// What goes in the table: name, plugin key, plugins list and body, checked.
fn checked(p: &Preset) -> Result<(String, Option<String>, Value, Value)> {
    if p.kind != "rack" && p.kind != "plugin" {
        return Err(bad("kind: rack or plugin"));
    }
    let name = clean_name(&p.name)?;
    let short = |s: &str| s.len() <= TEXT_MAX && !s.chars().any(char::is_control);
    if p.plugins.is_empty() || p.plugins.len() > PLUGINS_MAX {
        return Err(bad("plugins: 1 to 64"));
    }
    if (p.kind == "plugin") != (p.plugins.len() == 1 && p.plugin.is_some()) {
        return Err(bad("a plug-in preset holds one plug-in and names it"));
    }
    if !p
        .plugins
        .iter()
        .all(|x| short(&x.name) && short(&x.vendor) && short(&x.format))
        || p.plugin
            .as_deref()
            .is_some_and(|k| k.len() > 2 * TEXT_MAX + 1)
    {
        return Err(bad("plugins: names too long"));
    }
    if !p.body.is_object() || p.body.to_string().len() > BODY_MAX {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too big"));
    }
    let plugins = json!(p
        .plugins
        .iter()
        .map(|x| json!({ "name": x.name, "vendor": x.vendor, "format": x.format }))
        .collect::<Vec<_>>());
    Ok((name, p.plugin.clone(), plugins, p.body.clone()))
}

fn check_id(id: &str) -> Result<()> {
    if is_uuid(id) {
        Ok(())
    } else {
        Err(missing())
    }
}

pub async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let me = user(&state, &headers).await?;
    type Row = (String, String, String, Option<String>, Value, i16, i64);
    let rows: Vec<Row> = sqlx::query_as(
        "select id::text, kind, name, plugin, plugins, colors, (extract(epoch from updated_at) * 1000)::bigint
         from presets where \"user\" = $1::uuid order by lower(name), created_at",
    )
    .bind(&me)
    .fetch_all(state.db()?)
    .await?;
    let presets: Vec<Value> = rows
        .into_iter()
        .map(|(id, kind, name, plugin, plugins, colors, at)| {
            json!({ "id": id, "kind": kind, "name": name, "plugin": plugin, "plugins": plugins, "colors": colors, "updatedAt": at })
        })
        .collect();
    Ok(Json(json!({ "presets": presets })))
}

pub async fn get(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    let me = user(&state, &headers).await?;
    check_id(&id)?;
    type Row = (String, String, Option<String>, Value, Value, i16, i64);
    let row: Option<Row> = sqlx::query_as(
        "select kind, name, plugin, plugins, body, colors, (extract(epoch from updated_at) * 1000)::bigint
         from presets where id = $1::uuid and \"user\" = $2::uuid",
    )
    .bind(&id)
    .bind(&me)
    .fetch_optional(state.db()?)
    .await?;
    let (kind, name, plugin, plugins, body, colors, at) = row.ok_or_else(missing)?;
    Ok(Json(
        json!({ "id": id, "kind": kind, "name": name, "plugin": plugin, "plugins": plugins, "body": body, "colors": colors, "updatedAt": at }),
    ))
}

pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<Preset>,
) -> Result<Json<Value>> {
    let me = user(&state, &headers).await?;
    let (name, plugin, plugins, body) = checked(&req)?;
    let db = state.db()?;
    let have: i64 = sqlx::query_scalar("select count(*) from presets where \"user\" = $1::uuid")
        .bind(&me)
        .fetch_one(db)
        .await?;
    if have >= PER_USER {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "too many presets"));
    }
    if let Some(want) = &req.id {
        check_id(want)?;
    }
    let made: Option<String> = sqlx::query_scalar(
        "insert into presets (id, \"user\", kind, name, plugin, plugins, body, colors)
         values (coalesce($8::uuid, gen_random_uuid()), $1::uuid, $2, $3, $4, $5, $6, $7)
         on conflict (id) do nothing returning id::text",
    )
    .bind(&me)
    .bind(&req.kind)
    .bind(&name)
    .bind(plugin)
    .bind(plugins)
    .bind(body)
    .bind(req.colors & COLORS)
    .bind(&req.id)
    .fetch_optional(db)
    .await?;
    let id = match made {
        Some(id) => id,
        // Sent before and the answer got lost: the same person's preset is fine.
        None => sqlx::query_scalar(
            "select id::text from presets where id = $1::uuid and \"user\" = $2::uuid",
        )
        .bind(&req.id)
        .bind(&me)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError(StatusCode::CONFLICT, "id taken"))?,
    };
    Ok(Json(json!({ "id": id })))
}

pub async fn replace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<Preset>,
) -> Result<StatusCode> {
    let me = user(&state, &headers).await?;
    check_id(&id)?;
    let (name, plugin, plugins, body) = checked(&req)?;
    let changed = sqlx::query(
        "update presets set kind = $3, name = $4, plugin = $5, plugins = $6, body = $7, updated_at = now()
         where id = $1::uuid and \"user\" = $2::uuid",
    )
    .bind(&id)
    .bind(&me)
    .bind(&req.kind)
    .bind(&name)
    .bind(plugin)
    .bind(plugins)
    .bind(body)
    .execute(state.db()?)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(missing());
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Patch {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    colors: Option<i16>,
}

pub async fn rename(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<Patch>,
) -> Result<StatusCode> {
    let me = user(&state, &headers).await?;
    check_id(&id)?;
    let name = req.name.as_deref().map(clean_name).transpose()?;
    let changed = sqlx::query(
        "update presets set name = coalesce($3, name), colors = coalesce($4, colors),
                updated_at = case when $3 is null then updated_at else now() end
         where id = $1::uuid and \"user\" = $2::uuid",
    )
    .bind(&id)
    .bind(&me)
    .bind(name)
    .bind(req.colors.map(|c| c & COLORS))
    .execute(state.db()?)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(missing());
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    let me = user(&state, &headers).await?;
    check_id(&id)?;
    let gone = sqlx::query("delete from presets where id = $1::uuid and \"user\" = $2::uuid")
        .bind(&id)
        .bind(&me)
        .execute(state.db()?)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(missing());
    }
    Ok(StatusCode::NO_CONTENT)
}

fn check_hash(hash: &str) -> Result<()> {
    let ok = hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if ok {
        Ok(())
    } else {
        Err(bad("bad hash"))
    }
}

pub async fn put_state(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hash): Path<String>,
    body: Bytes,
) -> Result<StatusCode> {
    check_hash(&hash)?;
    let me = user(&state, &headers).await?;
    if body.is_empty() || body.len() > STATE_MAX {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too big"));
    }
    if hex::encode(Sha256::digest(&body)) != hash {
        return Err(bad("hash mismatch"));
    }
    state
        .store()?
        .put(&preset_path(&me, &hash), body.to_vec())
        .await
        .map_err(|e| {
            tracing::error!("preset state put: {e}");
            ApiError(StatusCode::BAD_GATEWAY, "storage")
        })?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn get_state(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hash): Path<String>,
) -> Result<Response> {
    check_hash(&hash)?;
    let me = user(&state, &headers).await?;
    let bytes = state
        .store()?
        .get(&preset_path(&me, &hash))
        .await
        .map_err(|e| {
            tracing::error!("preset state get: {e}");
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

#[cfg(test)]
mod tests {
    use super::{checked, Preset};
    use serde_json::json;

    fn preset(v: serde_json::Value) -> Preset {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn checks() {
        let one = json!([{ "name": "Pro-Q 4", "vendor": "FabFilter", "format": "VST3" }]);
        let ok = preset(
            json!({ "kind": "rack", "name": "  Lead Vox ", "plugins": one, "body": { "v": 1 } }),
        );
        assert_eq!(checked(&ok).ok().unwrap().0, "Lead Vox");
        let p = preset(
            json!({ "kind": "plugin", "name": "De-Mud", "plugin": "fabfilter\tpro-q 4", "plugins": one, "body": {} }),
        );
        assert!(checked(&p).is_ok());
        for bad in [
            json!({ "kind": "chain", "name": "x", "plugins": one, "body": {} }),
            json!({ "kind": "rack", "name": " ", "plugins": one, "body": {} }),
            json!({ "kind": "rack", "name": "x", "plugins": [], "body": {} }),
            json!({ "kind": "rack", "name": "x", "plugins": one, "body": [] }),
            json!({ "kind": "plugin", "name": "x", "plugins": one, "body": {} }),
            json!({ "kind": "rack", "name": "x".repeat(65), "plugins": one, "body": {} }),
        ] {
            assert!(checked(&preset(bad.clone())).is_err(), "{bad}");
        }
    }
}
