//! The waitlist (Leo 2026-10-28): Togeda is invite-only for now. Anyone may
//! sign in, but only allowed people make projects of their own; everyone
//! else works only in projects shared with them (an invite, or a link).
//! Allowed: an admin (`ADMIN_EMAILS`), or an email with `let_in_at` set in
//! `waitlist` (db/migrations/0010_waitlist.sql). `WAITLIST=off` lets everyone
//! in; local dev (no `SUPABASE_URL`) is off unless `WAITLIST=on`.
//!
//! - `POST /v1/waitlist {email, website}`: join, no sign-in. `website` is a
//!   field people never see: bots that fill it are dropped quietly.
//! - `GET /v1/waitlist`: everyone on it, newest first (admins).
//! - `POST /v1/waitlist/let-in {email}`, `POST /v1/waitlist/remove {email}`
//!   (admins). Removing takes back new projects only: their own projects
//!   stay, as they are members of them.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::blobs::ApiError;
use crate::projects::user;
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

/// Joins from the form in any minute, and in all: past these the form
/// answers "try again later" rather than filling the database.
const JOINS_PER_MINUTE: i64 = 30;
const WAITLIST_MAX: i64 = 50_000;

/// Who may make projects (the gate is in `AppState`).
pub struct Gate {
    on: bool,
    admins: Vec<String>,
}

impl Gate {
    pub fn from_env(dev: bool) -> Gate {
        let on = match std::env::var("WAITLIST").as_deref() {
            Ok("off") => false,
            Ok("on") => true,
            _ => !dev,
        };
        let admins = std::env::var("ADMIN_EMAILS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        if on && admins.is_empty() {
            tracing::warn!("waitlist is on and ADMIN_EMAILS is empty: nobody can let people in");
        }
        Gate { on, admins }
    }

    fn admin(&self, email: &str) -> bool {
        self.admins.iter().any(|a| a == &email.to_lowercase())
    }
}

pub(crate) fn clean_email(raw: &str) -> Option<String> {
    let email = raw.trim().to_lowercase();
    let ok = email.len() <= 254
        && !email.contains(char::is_whitespace)
        && email
            .split_once('@')
            .is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@'));
    ok.then_some(email)
}

async fn email_of(db: &PgPool, user: &str) -> Result<String> {
    Ok(
        sqlx::query_scalar("select email from users where id = $1::uuid")
            .bind(user)
            .fetch_one(db)
            .await?,
    )
}

/// (allowed, admin) for a signed-in user.
pub(crate) async fn standing(state: &AppState, user: &str) -> Result<(bool, bool)> {
    let db = state.db()?;
    let email = email_of(db, user).await?;
    let admin = state.gate.admin(&email);
    if !state.gate.on || admin {
        return Ok((true, admin));
    }
    let let_in: Option<i32> = sqlx::query_scalar(
        "select 1 from waitlist where email = lower($1) and let_in_at is not null",
    )
    .bind(&email)
    .fetch_optional(db)
    .await?;
    Ok((let_in.is_some(), false))
}

/// A signed-in user who is not let in yet joins the list (once).
pub(crate) async fn join_on_sign_in(state: &AppState, user: &str) -> Result<()> {
    let db = state.db()?;
    let email = email_of(db, user).await?;
    if email.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "insert into waitlist (email, source) values (lower($1), 'sign-in') on conflict do nothing",
    )
    .bind(&email)
    .execute(db)
    .await?;
    Ok(())
}

/// An allowed person invited `email` to a project: let them in too.
pub(crate) async fn let_in_invited(state: &AppState, inviter: &str, email: &str) -> Result<()> {
    if !state.gate.on || !standing(state, inviter).await?.0 {
        return Ok(());
    }
    sqlx::query(
        "insert into waitlist (email, source, let_in_at, let_in_by) values ($1, 'invite', now(), $2::uuid)
         on conflict (email) do update set let_in_at = coalesce(waitlist.let_in_at, now()),
           let_in_by = coalesce(waitlist.let_in_by, excluded.let_in_by)",
    )
    .bind(email)
    .bind(inviter)
    .execute(state.db()?)
    .await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct Join {
    email: String,
    #[serde(default)]
    website: String,
}

pub async fn join(State(state): State<AppState>, Json(req): Json<Join>) -> Result<StatusCode> {
    let email = clean_email(&req.email).ok_or(ApiError(StatusCode::BAD_REQUEST, "bad email"))?;
    if !req.website.is_empty() {
        return Ok(StatusCode::NO_CONTENT);
    }
    let db = state.db()?;
    let (recent, all): (i64, i64) = sqlx::query_as(
        "select count(*) filter (where joined_at > now() - interval '1 minute'), count(*) from waitlist",
    )
    .fetch_one(db)
    .await?;
    if recent >= JOINS_PER_MINUTE || all >= WAITLIST_MAX {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "busy"));
    }
    // The same answer whether or not the email was there already.
    sqlx::query("insert into waitlist (email, source) values ($1, 'form') on conflict do nothing")
        .bind(&email)
        .execute(db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn admin(state: &AppState, headers: &HeaderMap) -> Result<String> {
    let id = user(state, headers).await?;
    if !standing(state, &id).await?.1 {
        return Err(ApiError(StatusCode::FORBIDDEN, "admins only"));
    }
    Ok(id)
}

pub async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    admin(&state, &headers).await?;
    type Row = (String, i64, String, Option<i64>, bool);
    let rows: Vec<Row> = sqlx::query_as(
        "select w.email, (extract(epoch from w.joined_at) * 1000)::bigint, w.source,
                (extract(epoch from w.let_in_at) * 1000)::bigint,
                exists (select 1 from users u where lower(u.email) = w.email and u.deleted_at is null)
         from waitlist w order by w.let_in_at is not null, w.joined_at desc limit 5000",
    )
    .fetch_all(state.db()?)
    .await?;
    let people: Vec<Value> = rows
        .into_iter()
        .map(|(email, joined, source, let_in, account)| {
            json!({ "email": email, "joinedAt": joined, "source": source, "letInAt": let_in, "account": account })
        })
        .collect();
    Ok(Json(
        json!({ "people": people, "admins": state.gate.admins }),
    ))
}

#[derive(Deserialize)]
pub struct Email {
    email: String,
}

pub async fn let_in(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<Email>,
) -> Result<StatusCode> {
    let me = admin(&state, &headers).await?;
    let email = clean_email(&req.email).ok_or(ApiError(StatusCode::BAD_REQUEST, "bad email"))?;
    sqlx::query(
        "insert into waitlist (email, source, let_in_at, let_in_by) values ($1, 'admin', now(), $2::uuid)
         on conflict (email) do update set let_in_at = now(), let_in_by = excluded.let_in_by",
    )
    .bind(&email)
    .bind(&me)
    .execute(state.db()?)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<Email>,
) -> Result<StatusCode> {
    admin(&state, &headers).await?;
    let email = clean_email(&req.email).ok_or(ApiError(StatusCode::BAD_REQUEST, "bad email"))?;
    sqlx::query("delete from waitlist where email = $1")
        .bind(&email)
        .execute(state.db()?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::clean_email;

    #[test]
    fn emails() {
        assert_eq!(
            clean_email("  Ana@Example.COM ").as_deref(),
            Some("ana@example.com")
        );
        for bad in [
            "",
            "ana",
            "ana@",
            "@example.com",
            "ana@example",
            "a na@example.com",
            "a@b@c.com",
        ] {
            assert_eq!(clean_email(bad), None, "{bad}");
        }
    }
}
