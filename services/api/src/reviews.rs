//! Reviews from the beta (Leo 2026-10-28): Leave a Review in the arranger's
//! info bar. Signed-in people only; admins read them (waitlist.rs).
//!
//! - `POST /v1/reviews {stars, body, project}`: stars 1-5 and words, either
//!   may be left out but not both. At most 20 a day per person.
//! - `GET /v1/reviews`: the newest 500, with who sent them (admins).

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
pub struct NewReview {
    #[serde(default)]
    stars: Option<i16>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    project: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<NewReview>,
) -> Result<StatusCode> {
    let me = user(&state, &headers).await?;
    let body = req.body.trim();
    let bad = |m| ApiError(StatusCode::BAD_REQUEST, m);
    if body.chars().count() > BODY_MAX {
        return Err(bad("too long"));
    }
    if req.stars.is_some_and(|s| !(1..=5).contains(&s)) {
        return Err(bad("stars are 1 to 5"));
    }
    if req.stars.is_none() && body.is_empty() {
        return Err(bad("empty"));
    }
    let db = state.db()?;
    let today: i64 = sqlx::query_scalar(
        "select count(*) from reviews where \"user\" = $1::uuid and created_at > now() - interval '1 day'",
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
        "insert into reviews (\"user\", project, stars, body)
         values ($1::uuid, (select id from projects where id = $2::uuid), $3, $4)",
    )
    .bind(&me)
    .bind(project)
    .bind(req.stars)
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
        Option<i16>,
        String,
        String,
        String,
        Option<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "select r.id, (extract(epoch from r.created_at) * 1000)::bigint, r.stars, r.body,
                coalesce(nullif(u.name, ''), split_part(u.email, '@', 1), ''), coalesce(u.email, ''), p.name
         from reviews r left join users u on u.id = r.\"user\" left join projects p on p.id = r.project
         order by r.created_at desc limit 500",
    )
    .fetch_all(state.db()?)
    .await?;
    let reviews: Vec<Value> = rows
        .into_iter()
        .map(|(id, at, stars, body, name, email, project)| {
            json!({ "id": id, "at": at, "stars": stars, "body": body, "name": name, "email": email, "project": project })
        })
        .collect();
    Ok(Json(json!({ "reviews": reviews })))
}
