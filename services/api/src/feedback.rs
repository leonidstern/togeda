//! Feedback from the beta (Leo 2026-10-28): Send Feedback in the arranger's
//! info bar, on features people want and what should work better. Signed-in
//! people only; admins read it (waitlist.rs).
//!
//! - `POST /v1/feedback {body, project, context?}`: at most 20 a day per
//!   person. `context` is the trace bundle (web/src/trace/trace.ts, issue
//!   #218): what they were doing, sent only with their consent, at most
//!   192 KB, kept 180 days (media-jobs cleanup.rs). Its fingerprint groups
//!   the same problem. `voice` is a voice note they recorded (Leo
//!   2026-10-31, "record voice"): base64 of at most 512 KB of Opus or AAC,
//!   with its length and wave; kept like the context.
//! - `GET /v1/feedback/{id}/voice`: the note's audio (admins).
//! - `GET /v1/feedback`: the newest 500, with who sent them, when an admin
//!   marked them done, the context and how many share its fingerprint
//!   (admins).
//! - `POST /v1/feedback/done {id, done}`: mark an item done, or not done
//!   again (admins; Leo 2026-10-28, "complete feedback as tasks").

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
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
/** The context's size as JSON: the lines without the session are capped at 32k characters, a session at 120k. */
pub const CONTEXT_MAX: usize = 192 * 1024;
const CONTEXT_DAYS: i32 = 180;

#[derive(Deserialize)]
pub struct NewFeedback {
    #[serde(default)]
    body: String,
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    context: Option<Value>,
    #[serde(default)]
    voice: Option<NewVoice>,
}

/// A voice note as the sheet sends it (web/src/arrange/voice.ts's take).
#[derive(Deserialize)]
pub struct NewVoice {
    /// The audio, base64.
    data: String,
    #[serde(rename = "type")]
    kind: String,
    secs: f32,
    #[serde(default)]
    wave: String,
}

pub const VOICE_MAX: usize = 512 * 1024;
const VOICE_TYPES: [&str; 3] = ["audio/webm", "audio/ogg", "audio/mp4"];

/// The note when it's audio of a known type, under the cap, with a sane length; else why not.
fn check_voice(v: NewVoice) -> std::result::Result<NewVoice, &'static str> {
    let b64 = |c: u8| c.is_ascii_alphanumeric() || c == b'+' || c == b'/' || c == b'=';
    if !VOICE_TYPES.contains(&v.kind.as_str()) {
        return Err("voice type");
    }
    if v.data.is_empty() || !v.data.len().is_multiple_of(4) || !v.data.bytes().all(b64) {
        return Err("voice data");
    }
    if v.data.len() / 4 * 3 > VOICE_MAX {
        return Err("voice too big");
    }
    if !(0.0..=61.0).contains(&v.secs)
        || v.wave.len() > 64
        || !v.wave.bytes().all(|c| c.is_ascii_digit())
    {
        return Err("voice length");
    }
    Ok(v)
}

/// The bundle's fingerprint when it is 8 hex digits, else none.
fn fingerprint_of(context: &Value) -> Option<String> {
    let f = context.get("fingerprint")?.as_str()?;
    (f.len() == 8
        && f.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
    .then(|| f.to_string())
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
    // The context is an object or nothing; too big is refused, so the sheet can say so.
    let context = match req.context {
        Some(c @ Value::Object(_)) => {
            if serde_json::to_vec(&c)
                .map(|v| v.len())
                .unwrap_or(usize::MAX)
                > CONTEXT_MAX
            {
                return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "context too big"));
            }
            Some(c)
        }
        Some(Value::Null) | None => None,
        Some(_) => {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "context must be an object",
            ))
        }
    };
    let fingerprint = context.as_ref().and_then(fingerprint_of);
    let voice = match req.voice.map(check_voice) {
        Some(Err("voice too big")) => {
            return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "voice too big"))
        }
        Some(Err(why)) => return Err(ApiError(StatusCode::BAD_REQUEST, why)),
        Some(Ok(v)) => Some(v),
        None => None,
    };
    let context = context.map(|c| c.to_string()); // as text: sqlx here has no json feature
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
        "insert into feedback (\"user\", project, body, context, fingerprint, context_expires_at,
                               voice, voice_type, voice_secs, voice_wave)
         values ($1::uuid, (select id from projects where id = $2::uuid), $3, $4::text::jsonb, $5,
                 case when $4::text is null and $7::text is null then null else now() + make_interval(days => $6) end,
                 decode($7, 'base64'), $8, $9, $10)",
    )
    .bind(&me)
    .bind(project)
    .bind(body)
    .bind(&context)
    .bind(&fingerprint)
    .bind(CONTEXT_DAYS)
    .bind(voice.as_ref().map(|v| v.data.as_str()))
    .bind(voice.as_ref().map(|v| v.kind.as_str()))
    .bind(voice.as_ref().map(|v| v.secs))
    .bind(voice.as_ref().map(|v| v.wave.as_str()))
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
        Option<String>,
        Option<String>,
        i64,
        Option<f32>,
        Option<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "select f.id, (extract(epoch from f.created_at) * 1000)::bigint, f.body,
                coalesce(nullif(u.name, ''), split_part(u.email, '@', 1), ''), coalesce(u.email, ''), p.name,
                (extract(epoch from f.done_at) * 1000)::bigint, f.context::text, f.fingerprint,
                case when f.fingerprint is null then 1
                     else count(*) over (partition by f.fingerprint) end,
                case when f.voice is null then null else f.voice_secs end, f.voice_wave
         from feedback f left join users u on u.id = f.\"user\" left join projects p on p.id = f.project
         order by f.created_at desc limit 500",
    )
    .fetch_all(state.db()?)
    .await?;
    let feedback: Vec<Value> = rows
        .into_iter()
        .map(|(id, at, body, name, email, project, done_at, context, fingerprint, same, voice_secs, voice_wave)| {
            let context = context.and_then(|c| serde_json::from_str::<Value>(&c).ok());
            json!({ "id": id, "at": at, "body": body, "name": name, "email": email, "project": project, "doneAt": done_at,
                    "context": context, "fingerprint": fingerprint, "same": same,
                    "voice": voice_secs.map(|s| json!({ "secs": s, "wave": voice_wave.unwrap_or_default() })) })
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

/// A voice note's audio, for an admin's player on /waitlist.
pub async fn voice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Response> {
    admin(&state, &headers).await?;
    let row: Option<(Option<Vec<u8>>, Option<String>)> =
        sqlx::query_as("select voice, voice_type from feedback where id = $1")
            .bind(id)
            .fetch_optional(state.db()?)
            .await?;
    match row {
        Some((Some(bytes), Some(kind))) => Ok((
            [
                (header::CONTENT_TYPE, kind),
                (header::CACHE_CONTROL, "private, no-store".to_string()),
            ],
            bytes,
        )
            .into_response()),
        _ => Err(ApiError(StatusCode::NOT_FOUND, "no voice note")),
    }
}
