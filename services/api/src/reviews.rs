//! Send for Review (video design v9, sections F to H). An editor sends a
//! version of the mix, with the picture's shared copy when the project has
//! one, to reviewers outside the project. Each reviewer gets their own link
//! and needs no account: the link's token says who comments and who
//! approves. The mix and the picture are blobs of the project the editor
//! uploaded first (kind `video`: an MP4), so reviewers download them with
//! tokens this module signs, like members do.
//!
//! The team (editors; commenters can reply and mark done):
//! - `POST /v1/projects/{id}/reviews {label, mix, picture?, info, start,
//!   duration, peaks, times, days, reviewers: [{name, email?, approve}]}`:
//!   saves the project as a version and makes the links. The Share window
//!   does this when someone is invited with "Can review".
//! - `POST /v1/projects/{id}/reviews/{rv}/reviewers {reviewers}`: more people
//!   for a review already sent (the same mix and version).
//! - `GET /v1/projects/{id}/reviews`: every review with its reviewers (their
//!   links, opens, decisions) and comments, newest first.
//! - `PATCH .../reviewers/{rid} {off}`: turns one person's link off or on.
//! - `POST .../reviews/{rv}/comments {parent, body, internal}`: a reply.
//! - `PATCH .../review-comments/{cid} {done}`: Mark Done.
//!
//! A reviewer, with the token from their link (`/r/<token>`):
//! - `GET /v1/review/{token}[?poll=1]`: the review, their media tokens, the
//!   comments they may see and everyone's approvals. Without `poll` it
//!   counts as an open. A link that is off or expired answers 410 with the
//!   name of who sent it.
//! - `POST /v1/review/{token}/comments {at?, until?, body, parent?}`.
//! - `POST /v1/review/{token}/likes/{cid}`: thumbs up, again to take it back.
//! - `POST /v1/review/{token}/decision {decision: approved|changes}`.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;

use common::auth::{is_uuid, link_hash};
use common::tokens;

use crate::blobs::ApiError;
use crate::projects::{access, link_secret, new_version, DISPLAY};
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

const LABEL_MAX: usize = 120;
const NAME_MAX: usize = 80;
const EMAIL_MAX: usize = 200;
const BODY_MAX: usize = 4000;
const REVIEWERS_MAX: usize = 50;
const PEAKS_MAX: usize = 2000;
/// The review's info (tempo, picture, its cut marks) as JSON text.
const INFO_MAX: usize = 64 * 1024;
/// Media tokens for a reviewer last this long (or until the link expires).
const MEDIA_SECONDS: u64 = 6 * 3600;

fn bad(msg: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg)
}
fn forbidden(msg: &'static str) -> ApiError {
    ApiError(StatusCode::FORBIDDEN, msg)
}

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A reviewer's link token: HMAC of their id, so Copy Link works again later
/// without the token being stored (only its SHA-256 is).
fn reviewer_token(secret: &str, id: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(format!("review:{id}").as_bytes());
    hex::encode(&mac.finalize().into_bytes()[..16])
}

/// Text from the database's json_agg, as JSON.
fn parse(text: String) -> Value {
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

// ---------- The team ----------

#[derive(Deserialize)]
pub struct NewReviewer {
    name: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    approve: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewReview {
    #[serde(default)]
    label: String,
    mix: String,
    #[serde(default)]
    picture: Option<String>,
    #[serde(default)]
    info: Option<Value>,
    #[serde(default)]
    start: f64,
    duration: f64,
    #[serde(default)]
    peaks: Vec<u8>,
    #[serde(default)]
    times: String,
    #[serde(default)]
    days: u32,
    reviewers: Vec<NewReviewer>,
}

pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(req): Json<NewReview>,
) -> Result<Json<Value>> {
    let (me, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    let me = me.ok_or(forbidden("sign in"))?;
    let secret = link_secret(&state)?.to_string();
    let label = req.label.trim();
    if label.chars().count() > LABEL_MAX {
        return Err(bad("label too long"));
    }
    if !is_hash(&req.mix) || req.picture.as_deref().is_some_and(|p| !is_hash(p)) {
        return Err(bad("bad hash"));
    }
    if !(req.duration.is_finite() && req.duration > 0.0 && req.duration < 86400.0)
        || !(req.start.is_finite() && req.start >= 0.0)
    {
        return Err(bad("bad duration"));
    }
    if req.peaks.len() > PEAKS_MAX {
        return Err(bad("too many peaks"));
    }
    let times = match req.times.as_str() {
        "" | "minutes" => "minutes",
        "bars" => "bars",
        "timecode" => "timecode",
        _ => return Err(bad("bad times")),
    };
    let days = match req.days {
        0 => 14,
        d @ 1..=90 => d,
        _ => return Err(bad("bad days")),
    };
    check_reviewers(&req.reviewers, 0)?;
    let info = req.info.clone().unwrap_or_else(|| json!({}));
    if !info.is_object() || info.to_string().len() > INFO_MAX {
        return Err(bad("bad info"));
    }
    let db = state.db()?;
    // Both files must be this project's, uploaded and checked.
    let wanted: Vec<String> = [Some(req.mix.clone()), req.picture.clone()]
        .into_iter()
        .flatten()
        .collect();
    let verified: i64 = sqlx::query_scalar(
        "select count(*) from blob_refs r join blobs b on b.hash = r.hash
         where r.project = $1::uuid and r.state = 'verified' and b.state = 'ready'
           and encode(r.hash, 'hex') = any($2)",
    )
    .bind(&project)
    .bind(&wanted)
    .fetch_one(db)
    .await?;
    if verified != wanted.len() as i64 {
        return Err(ApiError(StatusCode::CONFLICT, "files not ready"));
    }

    // The project as it is now, in History, named after the review.
    let n: i32 =
        sqlx::query_scalar("select coalesce(max(n), 0) + 1 from reviews where project = $1::uuid")
            .bind(&project)
            .fetch_one(db)
            .await?;
    let vname = if label.is_empty() {
        format!("Review v{n}")
    } else {
        format!("Review v{n} · {label}")
    };
    let version = new_version(db, &project, "named", &vname, "", Some(&me)).await?;

    let mut tx = db.begin().await?;
    let id: String = sqlx::query_scalar(
        "insert into reviews (project, n, label, version, mix, picture, info, start_sec, duration,
                              peaks, times, expires_at, created_by)
         values ($1::uuid, $2, $3, $4::uuid, decode($5, 'hex'), decode($6, 'hex'), $7::jsonb, $8, $9,
                 $10, $11, now() + make_interval(days => $12), $13::uuid)
         returning id::text",
    )
    .bind(&project)
    .bind(n)
    .bind(label)
    .bind(&version)
    .bind(&req.mix)
    .bind(req.picture.as_deref())
    .bind(info.to_string())
    .bind(req.start)
    .bind(req.duration)
    .bind(&req.peaks)
    .bind(times)
    .bind(days as i32)
    .bind(&me)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(d) if d.is_unique_violation() => ApiError(StatusCode::CONFLICT, "try again"),
        _ => e.into(),
    })?;
    let links = insert_reviewers(&mut tx, &secret, &id, &req.reviewers, 0).await?;
    tx.commit().await?;
    Ok(Json(
        json!({ "id": id, "n": n, "version": version, "reviewers": links }),
    ))
}

fn check_reviewers(list: &[NewReviewer], already: usize) -> Result<()> {
    if list.is_empty() || list.len() + already > REVIEWERS_MAX {
        return Err(bad("add a reviewer"));
    }
    for r in list {
        let (n, e) = (r.name.trim(), r.email.trim());
        if n.is_empty()
            || n.chars().count() > NAME_MAX
            || e.chars().count() > EMAIL_MAX
            || (!e.is_empty() && !e.contains('@'))
        {
            return Err(bad("bad reviewer"));
        }
    }
    Ok(())
}

/// Makes each person's link; positions continue from `from`.
async fn insert_reviewers(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    secret: &str,
    review: &str,
    list: &[NewReviewer],
    from: usize,
) -> Result<Vec<Value>> {
    let mut links = Vec::new();
    for (i, r) in list.iter().enumerate() {
        let rid: String = sqlx::query_scalar("select gen_random_uuid()::text")
            .fetch_one(&mut **tx)
            .await?;
        let token = reviewer_token(secret, &rid);
        let email = r.email.trim();
        sqlx::query(
            "insert into reviewers (id, review, name, email, must_approve, token_hash, position)
             values ($1::uuid, $2::uuid, $3, nullif($4, ''), $5, $6, $7)",
        )
        .bind(&rid)
        .bind(review)
        .bind(r.name.trim())
        .bind(email)
        .bind(r.approve)
        .bind(link_hash(&token))
        .bind((from + i) as i32)
        .execute(&mut **tx)
        .await?;
        links.push(json!({ "id": rid, "name": r.name.trim(), "email": email, "approve": r.approve, "token": token }));
    }
    Ok(links)
}

#[derive(Deserialize)]
pub struct MoreReviewers {
    reviewers: Vec<NewReviewer>,
}

/// More people for a review already sent: they hear the same mix.
pub async fn add_reviewers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, review)): Path<(String, String)>,
    Json(req): Json<MoreReviewers>,
) -> Result<Json<Value>> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    if !is_uuid(&review) {
        return Err(bad("bad review"));
    }
    let secret = link_secret(&state)?.to_string();
    let db = state.db()?;
    let mut tx = db.begin().await?;
    let count: Option<i64> = sqlx::query_scalar(
        "select (select count(*) from reviewers v where v.review = r.id) from reviews r
         where r.id = $2::uuid and r.project = $1::uuid and r.expires_at > now() for update",
    )
    .bind(&project)
    .bind(&review)
    .fetch_optional(&mut *tx)
    .await?;
    let count = count.ok_or(ApiError(StatusCode::NOT_FOUND, "no such review"))? as usize;
    check_reviewers(&req.reviewers, count)?;
    let links = insert_reviewers(&mut tx, &secret, &review, &req.reviewers, count).await?;
    tx.commit().await?;
    Ok(Json(json!({ "reviewers": links })))
}

pub async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Result<Json<Value>> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.comments() {
        return Err(forbidden("no access"));
    }
    let secret = link_secret(&state)?.to_string();
    let text: String = sqlx::query_scalar(&format!(
        "select coalesce(json_agg(x order by x.n desc), '[]')::text from (
           select r.id, r.n, r.label, r.version, encode(r.mix, 'hex') as mix, encode(r.picture, 'hex') as picture,
                  r.info, r.start_sec as start, r.duration, r.times,
                  extract(epoch from r.expires_at)::float8 as expires, extract(epoch from r.created_at)::float8 as at,
                  (select {DISPLAY} from users u where u.id = r.created_by) as by,
                  (select coalesce(json_agg(json_build_object(
                      'id', v.id, 'name', v.name, 'email', v.email, 'approve', v.must_approve, 'off', v.off,
                      'opens', v.opens, 'lastOpen', extract(epoch from v.last_open)::float8,
                      'decision', v.decision, 'decidedAt', extract(epoch from v.decided_at)::float8)
                    order by v.position), '[]') from reviewers v where v.review = r.id) as reviewers,
                  (select coalesce(json_agg(json_build_object(
                      'id', c.id, 'parent', c.parent, 'reviewer', c.reviewer,
                      'author', (select {DISPLAY} from users u where u.id = c.author),
                      'at', c.at, 'until', c.until, 'body', c.body, 'internal', c.internal,
                      'done', c.done_at is not null,
                      'doneBy', (select {DISPLAY} from users u where u.id = c.done_by),
                      'likes', cardinality(c.likes), 'created', extract(epoch from c.created_at)::float8)
                    order by c.created_at), '[]') from review_comments c where c.review = r.id) as comments
           from reviews r where r.project = $1::uuid order by r.n desc limit 50) x"
    ))
    .bind(&project)
    .fetch_one(state.db()?)
    .await?;
    let mut reviews = parse(text);
    // Copy Link again: each reviewer's token, made from their id (team only).
    if let Some(list) = reviews.as_array_mut() {
        for r in list {
            if let Some(people) = r.get_mut("reviewers").and_then(Value::as_array_mut) {
                for p in people {
                    let id = p["id"].as_str().unwrap_or("").to_string();
                    p["token"] = json!(reviewer_token(&secret, &id));
                }
            }
        }
    }
    Ok(Json(json!({ "reviews": reviews })))
}

#[derive(Deserialize)]
pub struct ReviewerPatch {
    off: bool,
}

pub async fn patch_reviewer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, rid)): Path<(String, String)>,
    Json(req): Json<ReviewerPatch>,
) -> Result<StatusCode> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    if !is_uuid(&rid) {
        return Err(bad("bad reviewer"));
    }
    let n = sqlx::query(
        "update reviewers v set off = $3 from reviews r
         where v.id = $2::uuid and r.id = v.review and r.project = $1::uuid",
    )
    .bind(&project)
    .bind(&rid)
    .bind(req.off)
    .execute(state.db()?)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such reviewer"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct TeamReply {
    parent: String,
    body: String,
    #[serde(default)]
    internal: bool,
}

pub async fn reply(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, review)): Path<(String, String)>,
    Json(req): Json<TeamReply>,
) -> Result<Json<Value>> {
    let (me, role) = access(&state, &headers, &project).await?;
    if !role.comments() {
        return Err(forbidden("no access"));
    }
    let me = me.ok_or(forbidden("sign in"))?;
    let body = req.body.trim();
    if body.is_empty()
        || body.chars().count() > BODY_MAX
        || !is_uuid(&review)
        || !is_uuid(&req.parent)
    {
        return Err(bad("bad reply"));
    }
    let id: Option<String> = sqlx::query_scalar(
        "insert into review_comments (review, parent, author, body, internal)
         select r.id, c.id, $4::uuid, $5, $6 from reviews r join review_comments c on c.review = r.id
         where r.project = $1::uuid and r.id = $2::uuid and c.id = $3::uuid and c.parent is null
         returning id::text",
    )
    .bind(&project)
    .bind(&review)
    .bind(&req.parent)
    .bind(&me)
    .bind(body)
    .bind(req.internal)
    .fetch_optional(state.db()?)
    .await?;
    let id = id.ok_or(ApiError(StatusCode::NOT_FOUND, "no such comment"))?;
    Ok(Json(json!({ "id": id })))
}

#[derive(Deserialize)]
pub struct CommentPatch {
    done: bool,
}

pub async fn patch_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, cid)): Path<(String, String)>,
    Json(req): Json<CommentPatch>,
) -> Result<StatusCode> {
    let (me, role) = access(&state, &headers, &project).await?;
    if !role.comments() {
        return Err(forbidden("no access"));
    }
    if !is_uuid(&cid) {
        return Err(bad("bad comment"));
    }
    let n = sqlx::query(
        "update review_comments c set done_by = case when $3 then $4::uuid end,
                done_at = case when $3 then now() end
         from reviews r where c.id = $2::uuid and r.id = c.review and r.project = $1::uuid",
    )
    .bind(&project)
    .bind(&cid)
    .bind(req.done)
    .bind(me.as_deref())
    .execute(state.db()?)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such comment"));
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------- A reviewer ----------

/// The reviewer behind a link: (reviewer id, review id). Off or expired: 410
/// with who to ask for a new link.
async fn reviewer(state: &AppState, token: &str) -> Result<(String, String)> {
    if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such link"));
    }
    let row: Option<(String, String, bool, bool)> = sqlx::query_as(
        "select v.id::text, r.id::text, v.off, r.expires_at < now() from reviewers v join reviews r on r.id = v.review
         where v.token_hash = $1",
    )
    .bind(link_hash(token))
    .fetch_optional(state.db()?)
    .await?;
    match row {
        None => Err(ApiError(StatusCode::NOT_FOUND, "no such link")),
        Some((_, _, off, expired)) if off || expired => Err(ApiError(StatusCode::GONE, "expired")),
        Some((v, r, _, _)) => Ok((v, r)),
    }
}

#[derive(Deserialize)]
pub struct Poll {
    #[serde(default)]
    poll: Option<String>,
}

pub async fn view(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(q): Query<Poll>,
) -> Result<Json<Value>> {
    let db = state.db()?;
    let (me, review) = match reviewer(&state, &token).await {
        Ok(x) => x,
        Err(ApiError(StatusCode::GONE, _)) => {
            // Who to ask: the sender's name.
            let by: Option<String> = sqlx::query_scalar(&format!(
                "select {DISPLAY} from reviewers v join reviews r on r.id = v.review join users u on u.id = r.created_by
                 where v.token_hash = $1"
            ))
            .bind(link_hash(&token))
            .fetch_optional(db)
            .await?;
            return Ok(Json(json!({ "expired": true, "by": by })));
        }
        Err(e) => return Err(e),
    };
    if q.poll.is_none() {
        sqlx::query(
            "update reviewers set opens = opens + 1, last_open = now() where id = $1::uuid",
        )
        .bind(&me)
        .execute(db)
        .await?;
    }
    let text: String = sqlx::query_scalar(&format!(
        "select json_build_object(
           'id', r.id, 'n', r.n, 'label', r.label, 'project', p.name,
           'by', (select {DISPLAY} from users u where u.id = r.created_by),
           'mix', encode(r.mix, 'hex'), 'picture', encode(r.picture, 'hex'), 'info', r.info,
           'start', r.start_sec, 'duration', r.duration, 'times', r.times, 'peaks', encode(r.peaks, 'base64'),
           'expires', extract(epoch from r.expires_at)::float8,
           'me', (select json_build_object('id', v.id, 'name', v.name, 'approve', v.must_approve, 'decision', v.decision,
                                           'decidedAt', extract(epoch from v.decided_at)::float8)
                  from reviewers v where v.id = $2::uuid),
           'people', (select coalesce(json_agg(json_build_object('id', v.id, 'name', v.name, 'approve', v.must_approve,
                        'decision', v.decision, 'decidedAt', extract(epoch from v.decided_at)::float8) order by v.position), '[]')
                      from reviewers v where v.review = r.id),
           'comments', (select coalesce(json_agg(json_build_object(
                          'id', c.id, 'parent', c.parent, 'reviewer', c.reviewer,
                          'name', coalesce((select v.name from reviewers v where v.id = c.reviewer),
                                           (select {DISPLAY} from users u where u.id = c.author)),
                          'team', c.author is not null, 'at', c.at, 'until', c.until, 'body', c.body,
                          'done', c.done_at is not null,
                          'likes', cardinality(c.likes), 'liked', $2::uuid = any(c.likes),
                          'created', extract(epoch from c.created_at)::float8) order by c.created_at), '[]')
                        from review_comments c where c.review = r.id and not c.internal),
           -- A newer review sent to the same person (same name, or same email).
           'newer', (select json_build_object('n', r2.n, 'label', r2.label, 'token', v2.id)
                     from reviews r2 join reviewers v2 on v2.review = r2.id, reviewers me
                     where me.id = $2::uuid and r2.project = r.project and r2.n > r.n and not v2.off
                       and r2.expires_at > now()
                       and (lower(v2.name) = lower(me.name) or (me.email is not null and lower(v2.email) = lower(me.email)))
                     order by r2.n desc limit 1))::text
         from reviews r join projects p on p.id = r.project where r.id = $1::uuid"
    ))
    .bind(&review)
    .bind(&me)
    .fetch_one(db)
    .await?;
    let mut out = parse(text);
    let secret = link_secret(&state)?.to_string();
    // The newer review's own link for this person.
    if let Some(id) = out["newer"]["token"].as_str().map(str::to_string) {
        out["newer"]["token"] = json!(reviewer_token(&secret, &id));
    }
    // Media tokens until the link expires, 6 hours at most: the page asks again after that.
    let expires = out["expires"].as_f64().unwrap_or(0.0) as u64;
    let until = (tokens::now() + MEDIA_SECONDS).min(expires.max(tokens::now() + 60));
    let media_secret = state.media_secret.as_deref().ok_or(ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        "media not configured",
    ))?;
    let mut media = json!({ "expires": until });
    for key in ["mix", "picture"] {
        if let Some(h) = out[key].as_str().map(str::to_string) {
            media[key] = json!(tokens::download(media_secret, &h, until));
        }
    }
    out["media"] = media;
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct ReviewerComment {
    #[serde(default)]
    at: Option<f64>,
    #[serde(default)]
    until: Option<f64>,
    body: String,
    #[serde(default)]
    parent: Option<String>,
}

pub async fn comment(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(req): Json<ReviewerComment>,
) -> Result<Json<Value>> {
    let (me, review) = reviewer(&state, &token).await?;
    let body = req.body.trim();
    if body.is_empty() || body.chars().count() > BODY_MAX {
        return Err(bad("bad comment"));
    }
    let time_ok = |t: Option<f64>| t.is_none_or(|t| t.is_finite() && t >= 0.0);
    if !time_ok(req.at)
        || !time_ok(req.until)
        || (req.at.is_none() && req.until.is_some())
        || matches!((req.at, req.until), (Some(a), Some(u)) if u <= a)
    {
        return Err(bad("bad time"));
    }
    if req.parent.as_deref().is_some_and(|p| !is_uuid(p)) {
        return Err(bad("bad parent"));
    }
    let id: Option<String> = sqlx::query_scalar(
        "insert into review_comments (review, parent, reviewer, at, until, body)
         select $1::uuid, $2::uuid, $3::uuid, $4, $5, $6
         where $2::uuid is null or exists (select 1 from review_comments c where c.id = $2::uuid
                                           and c.review = $1::uuid and c.parent is null and not c.internal)
         returning id::text",
    )
    .bind(&review)
    .bind(req.parent.as_deref())
    .bind(&me)
    .bind(if req.parent.is_some() { None } else { req.at })
    .bind(if req.parent.is_some() { None } else { req.until })
    .bind(body)
    .fetch_optional(state.db()?)
    .await?;
    let id = id.ok_or(ApiError(StatusCode::NOT_FOUND, "no such comment"))?;
    Ok(Json(json!({ "id": id })))
}

pub async fn like(
    State(state): State<AppState>,
    Path((token, cid)): Path<(String, String)>,
) -> Result<Json<Value>> {
    let (me, review) = reviewer(&state, &token).await?;
    if !is_uuid(&cid) {
        return Err(bad("bad comment"));
    }
    let liked: Option<bool> = sqlx::query_scalar(
        "update review_comments set likes = case when $3::uuid = any(likes) then array_remove(likes, $3::uuid)
                                                 else array_append(likes, $3::uuid) end
         where id = $2::uuid and review = $1::uuid and not internal
         returning $3::uuid = any(likes)",
    )
    .bind(&review)
    .bind(&cid)
    .bind(&me)
    .fetch_optional(state.db()?)
    .await?;
    let liked = liked.ok_or(ApiError(StatusCode::NOT_FOUND, "no such comment"))?;
    Ok(Json(json!({ "liked": liked })))
}

#[derive(Deserialize)]
pub struct Decision {
    decision: String,
}

pub async fn decide(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(req): Json<Decision>,
) -> Result<StatusCode> {
    let (me, review) = reviewer(&state, &token).await?;
    let db = state.db()?;
    let decision = match req.decision.as_str() {
        "approved" => "approved",
        "changes" => "changes",
        _ => return Err(bad("bad decision")),
    };
    let must: bool = sqlx::query_scalar("select must_approve from reviewers where id = $1::uuid")
        .bind(&me)
        .fetch_one(db)
        .await?;
    if !must {
        return Err(forbidden("comments only"));
    }
    if decision == "changes" {
        let mine: i64 = sqlx::query_scalar(
            "select count(*) from review_comments where review = $1::uuid and reviewer = $2::uuid",
        )
        .bind(&review)
        .bind(&me)
        .fetch_one(db)
        .await?;
        if mine == 0 {
            return Err(ApiError(StatusCode::CONFLICT, "comment first"));
        }
    }
    sqlx::query("update reviewers set decision = $2, decided_at = now() where id = $1::uuid")
        .bind(&me)
        .bind(decision)
        .execute(db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
