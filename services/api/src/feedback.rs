//! Feedback from the beta (Leo 2026-10-28): Send Feedback in the arranger's
//! info bar, on features people want and what should work better. Signed-in
//! people only; admins read it (waitlist.rs).
//!
//! - `POST /v1/feedback {body, project}`: at most 20 a day per person.
//! - `GET /v1/feedback`: the newest 500, with who sent them and when an
//!   admin marked them done (admins).
//! - `POST /v1/feedback/done {id, done}`: mark an item done, or not done
//!   again (admins; Leo 2026-10-28, "complete feedback as tasks").

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use common::auth::is_uuid;

use crate::blobs::ApiError;
use crate::projects::user;
use crate::waitlist::admin;
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

const BODY_MAX: usize = 4000;
const PER_DAY: i64 = 20;

#[derive(Deserialize)]
pub struct NewFeedback {
    #[serde(default)]
    body: String,
    #[serde(default)]
    project: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<NewFeedback>,
) -> Result<StatusCode> {
    let me = user(&state, &headers).await?;
    let body = req.body.trim();
    if body.is_empty() || body.chars().count() > BODY_MAX {
        return Err(ApiError(StatusCode::BAD_REQUEST, "1 to 4000 characters"));
    }
    let db = state.db()?;
    let today: i64 = sqlx::query_scalar(
        "select count(*) from feedback where \"user\" = $1::uuid and created_at > now() - interval '1 day'",
    )
    .bind(&me)
    .fetch_one(db)
    .await?;
    if today >= PER_DAY {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "busy"));
    }
    // A project that isn't there (or a bad id) is left out rather than refused.
    let project = req.project.filter(|p| is_uuid(p));
    sqlx::query(
        "insert into feedback (\"user\", project, body)
         values ($1::uuid, (select id from projects where id = $2::uuid), $3)",
    )
    .bind(&me)
    .bind(project)
    .bind(body)
    .execute(db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    admin(&state, &headers).await?;
    type Row = (
        i64,
        i64,
        String,
        String,
        String,
        Option<String>,
        Option<i64>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "select f.id, (extract(epoch from f.created_at) * 1000)::bigint, f.body,
                coalesce(nullif(u.name, ''), split_part(u.email, '@', 1), ''), coalesce(u.email, ''), p.name,
                (extract(epoch from f.done_at) * 1000)::bigint
         from feedback f left join users u on u.id = f.\"user\" left join projects p on p.id = f.project
         order by f.created_at desc limit 500",
    )
    .fetch_all(state.db()?)
    .await?;
    let feedback: Vec<Value> = rows
        .into_iter()
        .map(|(id, at, body, name, email, project, done_at)| {
            json!({ "id": id, "at": at, "body": body, "name": name, "email": email, "project": project, "doneAt": done_at })
        })
        .collect();
    Ok(Json(json!({ "feedback": feedback })))
}

#[derive(Deserialize)]
pub struct Done {
    id: i64,
    done: bool,
}

pub async fn done(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<Done>,
) -> Result<StatusCode> {
    let me = admin(&state, &headers).await?;
    let changed = sqlx::query(
        "update feedback set done_at = case when $2 then coalesce(done_at, now()) end,
                done_by = case when $2 then coalesce(done_by, $3::uuid) end
         where id = $1",
    )
    .bind(req.id)
    .bind(req.done)
    .bind(&me)
    .execute(state.db()?)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such feedback"));
    }
    Ok(StatusCode::NO_CONTENT)
}
