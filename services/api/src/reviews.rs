//! Send for Review (video design v9, sections F to H). An editor sends a
//! version of the mix, with the picture's shared copy when the project has
//! one, to reviewers outside the project. Each reviewer gets their own link
//! and needs no account: the link's token says who is commenting. Reviewers
//! only comment (Leo 2026-10-28: no approvals). The mix and the picture are blobs of the project the editor
//! uploaded first (kind `video`: an MP4), so reviewers download them with
//! tokens this module signs, like members do.
//!
//! The team (editors; commenters can reply and mark done):
//! - `POST /v1/projects/{id}/reviews {label, mix, picture?, info, start,
//!   duration, peaks, times, days, reviewers: [{name, email?}]}`:
//!   saves the project as a version and makes the links. The Share window
//!   does this when someone is invited with "Can review".
//! - `POST /v1/projects/{id}/reviews/{rv}/reviewers {reviewers}`: more people
//!   for a review already sent (the same mix and version).
//! - `GET /v1/projects/{id}/reviews`: every review with its reviewers (their
//!   links and opens) and comments, newest first.
//! - `PATCH .../reviewers/{rid} {off}`: turns one person's link off or on.
//! - `POST .../reviews/{rv}/comments {parent, body, internal}`: a reply.
//! - `PATCH .../review-comments/{cid} {done}`: Mark Done.
//!
//! A reviewer, with the token from their link (`/r/<token>`):
//! - `GET /v1/review/{token}[?poll=1]`: the review, their media tokens, the
//!   comments they may see and who else reviews it. Without `poll` it
//!   counts as an open. A link that is off or expired answers 410 with the
//!   name of who sent it.
//! - `POST /v1/review/{token}/comments {at?, until?, body, parent?, voice?, spot?}` (spot: a pin on the picture).
//! - `POST /v1/review/{token}/voice {hash, size}`, then
//!   `POST /v1/review/{token}/voice/{hash}/complete {upload}` and
//!   `GET /v1/review/{token}/voice/{hash}` until it's `ready`: a voice note,
//!   uploaded like a member's (blobs.rs) but in the name of who sent the
//!   review, since reviewers have no account. A comment or reply then names
//!   it as `voice: {h, s, t, w}`; the team's replies can carry one too.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;

use common::auth::{is_code, is_uuid, link_code, link_hash};
use common::tokens;

use crate::blobs::{claim, finish_upload, ApiError, FileClaim, VOICE_MAX_BYTES};
use crate::projects::{access, link_secret, new_version, DISPLAY};
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

pub(crate) const LABEL_MAX: usize = 120;
pub(crate) const NAME_MAX: usize = 80;
const EMAIL_MAX: usize = 200;
pub(crate) const BODY_MAX: usize = 4000;
pub(crate) const REVIEWERS_MAX: usize = 50;
const PEAKS_MAX: usize = 2000;
/// The review's info (tempo, picture, its cut marks) as JSON text.
const INFO_MAX: usize = 64 * 1024;
/// Media tokens for a reviewer are made per half hour and last up to two of them (or until the link expires).
const MEDIA_SECONDS: u64 = 30 * 60;
/// A reviewer's comments and replies in one minute, at most.
const COMMENTS_PER_MINUTE: i64 = 20;
/// Voice notes started in one review in one minute, at most.
const VOICES_PER_MINUTE: i64 = 20;

/// A voice note on a review comment, as the project's comments keep it (web/src/arrange/voice.ts).
#[derive(Deserialize)]
pub struct Voice {
    h: String,
    s: f64,
    t: String,
    w: String,
}

impl Voice {
    /// The note as stored, if it's well formed and its blob is checked and in the project.
    async fn checked(&self, db: &sqlx::PgPool, project: &str) -> Result<String> {
        let ok_type = self.t.len() <= 60 && self.t.starts_with("audio/");
        if !is_hash(&self.h)
            || !(self.s.is_finite() && self.s > 0.0 && self.s <= 61.0)
            || !ok_type
            || self.w.len() > 64
            || !self.w.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(bad("bad voice note"));
        }
        let ready: bool = sqlx::query_scalar(
            "select exists (select 1 from blob_refs r join blobs b on b.hash = r.hash
                            where r.project = $1::uuid and r.hash = decode($2, 'hex')
                              and r.state = 'verified' and b.kind = 'voice')",
        )
        .bind(project)
        .bind(&self.h)
        .fetch_one(db)
        .await?;
        if !ready {
            return Err(ApiError(StatusCode::CONFLICT, "voice note not checked yet"));
        }
        Ok(json!({ "h": self.h, "s": self.s, "t": self.t, "w": self.w }).to_string())
    }
}

pub(crate) fn bad(msg: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg)
}
pub(crate) fn forbidden(msg: &'static str) -> ApiError {
    ApiError(StatusCode::FORBIDDEN, msg)
}

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A reviewer's link token: HMAC of their id, so Copy Link works again later
/// without the token being stored (only its SHA-256 is).
pub(crate) fn reviewer_token(secret: &str, id: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(format!("review:{id}").as_bytes());
    hex::encode(&mac.finalize().into_bytes()[..16])
}

/// The same link's short code, as in /r/<song-name>-v<n>/<code> (Leo
/// 2026-10-29, prettier links). Either one works wherever a token does.
pub(crate) fn reviewer_code(secret: &str, id: &str) -> String {
    link_code(secret, &format!("code:review:{id}"))
}

/// A link's token or code has the right shape.
pub(crate) fn token_shape(token: &str) -> bool {
    (token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit())) || is_code(token)
}

/// Text from the database's json_agg, as JSON.
pub(crate) fn parse(text: String) -> Value {
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

// ---------- The team ----------

#[derive(Deserialize)]
pub struct NewReviewer {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) email: String,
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
    // No reviewers is fine for a mix sent for an album (Leo 2026-11-09, A2): the album's reviewers hear it.
    if !req.reviewers.is_empty() {
        check_reviewers(&req.reviewers, 0)?;
    }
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
    // A song that stays on the Mac has no history here: its version is kept there (cloud upload pick 2).
    let review_only: bool =
        sqlx::query_scalar("select review_only from projects where id = $1::uuid")
            .bind(&project)
            .fetch_one(db)
            .await?;
    let version = if review_only {
        None
    } else {
        Some(new_version(&state, &project, "named", &vname, "", Some(&me)).await?)
    };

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
    // The version it was sent from has this mix too, so Versions plays it (B4: one mix, one path).
    if let Some(v) = &version {
        sqlx::query(
            "update versions set mix = decode($2, 'hex'), mix_duration = $3, mix_peaks = $4,
                    mix_info = $5::jsonb, mix_by = $6::uuid, mix_at = now()
             where id = $1::uuid",
        )
        .bind(v)
        .bind(&req.mix)
        .bind(req.duration)
        .bind(&req.peaks)
        .bind(info.to_string())
        .bind(&me)
        .execute(&mut *tx)
        .await?;
    }
    let links = insert_reviewers(&mut tx, &secret, &id, &req.reviewers, 0).await?;
    // The version must still be there at commit (reviews_version_fkey).
    tx.commit().await.map_err(|e| match &e {
        sqlx::Error::Database(d) if d.is_foreign_key_violation() => {
            ApiError(StatusCode::CONFLICT, "try again")
        }
        _ => e.into(),
    })?;
    Ok(Json(
        json!({ "id": id, "n": n, "version": version, "reviewers": links }),
    ))
}

pub(crate) fn check_reviewers(list: &[NewReviewer], already: usize) -> Result<()> {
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
        let code = reviewer_code(secret, &rid);
        let email = r.email.trim();
        sqlx::query(
            "insert into reviewers (id, review, name, email, token_hash, code_hash, position)
             values ($1::uuid, $2::uuid, $3, nullif($4, ''), $5, $6, $7)",
        )
        .bind(&rid)
        .bind(review)
        .bind(r.name.trim())
        .bind(email)
        .bind(link_hash(&token))
        .bind(link_hash(&code))
        .bind((from + i) as i32)
        .execute(&mut **tx)
        .await?;
        links.push(json!({ "id": rid, "name": r.name.trim(), "email": email, "token": token, "code": code }));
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

/// `GET /v1/projects/{id}/mix`: the newest mix, for the listen view (Leo
/// 2026-11-30, "browser will be now just for listening mostly or reviewing"):
/// a named version's (B4: the app makes one with each) or one sent for review,
/// whichever came last; `?version=<id>` that version's. Anyone who can open the
/// project hears it, viewers too. `{mix: null}` before the first.
#[derive(Deserialize)]
pub struct MixQuery {
    #[serde(default)]
    version: Option<String>,
}

pub async fn newest_mix(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Query(q): Query<MixQuery>,
) -> Result<Json<Value>> {
    access(&state, &headers, &project).await?;
    if q.version.as_deref().is_some_and(|v| !is_uuid(v)) {
        return Err(bad("bad version"));
    }
    let text: Option<String> = sqlx::query_scalar(&format!(
        "select x::text from (
           select json_build_object(
             'review', r.id, 'n', r.n, 'label', r.label, 'version', r.version, 'hash', encode(r.mix, 'hex'),
             'duration', r.duration, 'peaks', encode(r.peaks, 'base64'), 'info', r.info, 'cover', r.cover is not null,
             'at', extract(epoch from r.created_at)::float8,
             'by', (select {DISPLAY} from users u where u.id = r.created_by)) as x, r.created_at as at
           from reviews r where r.project = $1::uuid and $2::uuid is null
           union all
           select json_build_object(
             'review', null, 'n', null, 'label', coalesce(v.label, ''), 'version', v.id, 'hash', encode(v.mix, 'hex'),
             'duration', v.mix_duration, 'peaks', encode(coalesce(v.mix_peaks, ''), 'base64'),
             'info', coalesce(v.mix_info, '{{}}'::jsonb), 'cover', false,
             'at', extract(epoch from v.mix_at)::float8,
             'by', (select {DISPLAY} from users u where u.id = v.mix_by)), v.mix_at
           from versions v where v.project = $1::uuid and v.mix is not null
             and ($2::uuid is null or v.id = $2::uuid)
             -- A review's version with the review's own mix: the review's row says it, with its v<n>.
             and ($2::uuid is not null or not exists (select 1 from reviews r where r.version = v.id and r.mix = v.mix))
         ) m order by at desc limit 1"
    ))
    .bind(&project)
    .bind(q.version.as_deref())
    .fetch_optional(state.db()?)
    .await?;
    Ok(Json(json!({ "mix": text.map(parse) })))
}

#[derive(Deserialize)]
pub struct VersionMix {
    mix: String,
    duration: f64,
    #[serde(default)]
    peaks: Vec<u8>,
    #[serde(default)]
    info: Option<Value>,
}

/// `PUT /v1/projects/{id}/versions/{v}/mix`: the mix the Togeda app made of a
/// named version (B4), uploaded and checked as a review's is. Editors only.
pub async fn put_version_mix(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, version)): Path<(String, String)>,
    Json(req): Json<VersionMix>,
) -> Result<Json<Value>> {
    let (me, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    let me = me.ok_or(forbidden("sign in"))?;
    if !is_uuid(&version) {
        return Err(bad("bad version"));
    }
    if !is_hash(&req.mix) {
        return Err(bad("bad hash"));
    }
    if !(req.duration.is_finite() && req.duration > 0.0 && req.duration < 86400.0) {
        return Err(bad("bad duration"));
    }
    if req.peaks.len() > PEAKS_MAX {
        return Err(bad("too many peaks"));
    }
    let info = req.info.clone().unwrap_or_else(|| json!({}));
    if !info.is_object() || info.to_string().len() > INFO_MAX {
        return Err(bad("bad info"));
    }
    let db = state.db()?;
    let verified: bool = sqlx::query_scalar(
        "select exists (select 1 from blob_refs r join blobs b on b.hash = r.hash
         where r.project = $1::uuid and r.state = 'verified' and b.state = 'ready'
           and r.hash = decode($2, 'hex'))",
    )
    .bind(&project)
    .bind(&req.mix)
    .fetch_one(db)
    .await?;
    if !verified {
        return Err(ApiError(StatusCode::CONFLICT, "files not ready"));
    }
    let done = sqlx::query(
        "update versions set mix = decode($3, 'hex'), mix_duration = $4, mix_peaks = $5,
                mix_info = $6::jsonb, mix_by = $7::uuid, mix_at = now()
         where id = $2::uuid and project = $1::uuid and kind <> 'auto'",
    )
    .bind(&project)
    .bind(&version)
    .bind(&req.mix)
    .bind(req.duration)
    .bind(&req.peaks)
    .bind(info.to_string())
    .bind(&me)
    .execute(db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such version"));
    }
    Ok(Json(json!({ "ok": true })))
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
    // People who comment see reviewers' comments in the panel; only editors
    // (who send reviews) get each reviewer's link and email.
    let team = role.edits();
    let secret = link_secret(&state)?.to_string();
    let text: String = sqlx::query_scalar(&format!(
        "select coalesce(json_agg(x order by x.n desc), '[]')::text from (
           select r.id, r.n, r.label, r.version, encode(r.mix, 'hex') as mix, encode(r.picture, 'hex') as picture,
                  r.info, r.start_sec as start, r.duration, r.times, r.cover is not null as cover,
                  extract(epoch from r.expires_at)::float8 as expires, extract(epoch from r.created_at)::float8 as at,
                  (select {DISPLAY} from users u where u.id = r.created_by) as by,
                  (select coalesce(json_agg(json_build_object(
                      'id', v.id, 'name', v.name, 'email', v.email, 'off', v.off, 'hasCode', v.code_hash is not null,
                      'album', (select ar.name from album_reviewers av join album_reviews ar on ar.id = av.album_review
                                where av.id = v.album_reviewer),
                      'opens', v.opens, 'lastOpen', extract(epoch from v.last_open)::float8)
                    order by v.position), '[]') from reviewers v where v.review = r.id) as reviewers,
                  (select coalesce(json_agg(json_build_object(
                      'id', c.id, 'parent', c.parent, 'reviewer', c.reviewer,
                      'author', (select {DISPLAY} from users u where u.id = c.author),
                      'at', c.at, 'until', c.until, 'body', c.body, 'internal', c.internal, 'voice', c.voice, 'spot', c.spot,
                      'done', c.done_at is not null,
                      'doneBy', (select {DISPLAY} from users u where u.id = c.done_by),
                      -- Likes were removed (2026-11-28); pages from before still read these two.
                      'likes', cardinality(c.likes), 'likedBy', to_jsonb(c.likes),
                      'created', extract(epoch from c.created_at)::float8)
                    order by c.created_at), '[]') from review_comments c where c.review = r.id) as comments
           from reviews r where r.project = $1::uuid order by r.n desc limit 50) x"
    ))
    .bind(&project)
    .fetch_one(state.db()?)
    .await?;
    let mut reviews = parse(text);
    // Copy Link again: each reviewer's token and code, made from their id (editors only).
    let mut no_code = Vec::new();
    if let Some(list) = reviews.as_array_mut() {
        for r in list {
            if let Some(people) = r.get_mut("reviewers").and_then(Value::as_array_mut) {
                for p in people {
                    let id = p["id"].as_str().unwrap_or("").to_string();
                    if team {
                        p["token"] = json!(reviewer_token(&secret, &id));
                        p["code"] = json!(reviewer_code(&secret, &id));
                        if p["hasCode"] == json!(false) {
                            no_code.push(id);
                        }
                    } else if let Some(o) = p.as_object_mut() {
                        o.remove("email");
                    }
                    if let Some(o) = p.as_object_mut() {
                        o.remove("hasCode");
                    }
                }
            }
        }
    }
    // Links sent before codes: their codes work from the first time they're shown.
    for id in no_code {
        sqlx::query(
            "update reviewers set code_hash = $2 where id = $1::uuid and code_hash is null",
        )
        .bind(&id)
        .bind(link_hash(&reviewer_code(&secret, &id)))
        .execute(state.db()?)
        .await?;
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
    #[serde(default)]
    body: String,
    #[serde(default)]
    internal: bool,
    #[serde(default)]
    voice: Option<Voice>,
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
    if (body.is_empty() && req.voice.is_none())
        || body.chars().count() > BODY_MAX
        || !is_uuid(&review)
        || !is_uuid(&req.parent)
    {
        return Err(bad("bad reply"));
    }
    let voice = match &req.voice {
        Some(v) => Some(v.checked(state.db()?, &project).await?),
        None => None,
    };
    let id: Option<String> = sqlx::query_scalar(
        "insert into review_comments (review, parent, author, body, internal, voice)
         select r.id, c.id, $4::uuid, $5, $6, $7::text::jsonb from reviews r join review_comments c on c.review = r.id
         where r.project = $1::uuid and r.id = $2::uuid and c.id = $3::uuid and c.parent is null
         returning id::text",
    )
    .bind(&project)
    .bind(&review)
    .bind(&req.parent)
    .bind(&me)
    .bind(body)
    .bind(req.internal)
    .bind(voice)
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
pub(crate) async fn reviewer(state: &AppState, token: &str) -> Result<(String, String)> {
    if !token_shape(token) {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such link"));
    }
    // A row made for an album reviewer follows the album's link: its switch and its end.
    let row: Option<(String, String, bool, bool)> = sqlx::query_as(
        "select v.id::text, r.id::text, v.off or coalesce(av.off, false),
                coalesce(ar.expires_at, r.expires_at) < now()
         from reviewers v join reviews r on r.id = v.review
         left join album_reviewers av on av.id = v.album_reviewer
         left join album_reviews ar on ar.id = av.album_review
         where v.token_hash = $1 or v.code_hash = $1",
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
    pub(crate) poll: Option<String>,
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
                 where v.token_hash = $1 or v.code_hash = $1"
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
           'cover', r.cover is not null,
           'expires', extract(epoch from coalesce((select ar.expires_at from reviewers v join album_reviewers av on av.id = v.album_reviewer
                                                   join album_reviews ar on ar.id = av.album_review where v.id = $2::uuid),
                                                  r.expires_at))::float8,
           'me', (select json_build_object('id', v.id, 'name', v.name) from reviewers v where v.id = $2::uuid),
           'people', (select coalesce(json_agg(json_build_object('id', v.id, 'name', v.name) order by v.position), '[]')
                      from reviewers v where v.review = r.id),
           'comments', (select coalesce(json_agg(json_build_object(
                          'id', c.id, 'parent', c.parent, 'reviewer', c.reviewer,
                          'name', coalesce((select v.name from reviewers v where v.id = c.reviewer),
                                           (select {DISPLAY} from users u where u.id = c.author)),
                          'team', c.author is not null, 'at', c.at, 'until', c.until, 'body', c.body, 'voice', c.voice, 'spot', c.spot,
                          'done', c.done_at is not null,
                          'likes', cardinality(c.likes), 'liked', $2::uuid = any(c.likes), 'likedBy', to_jsonb(c.likes),
                          'created', extract(epoch from c.created_at)::float8) order by c.created_at), '[]')
                        from review_comments c where c.review = r.id and not c.internal),
           -- A newer review sent to the same person: the same email (a name alone could be someone else).
           'newer', (select json_build_object('n', r2.n, 'label', r2.label, 'token', v2.id, 'coded', v2.code_hash is not null)
                     from reviews r2 join reviewers v2 on v2.review = r2.id, reviewers me
                     where me.id = $2::uuid and me.album_reviewer is null and r2.project = r.project and r2.n > r.n and not v2.off
                       and r2.expires_at > now()
                       and me.email is not null and lower(v2.email) = lower(me.email)
                     order by r2.n desc limit 1))::text
         from reviews r join projects p on p.id = r.project where r.id = $1::uuid"
    ))
    .bind(&review)
    .bind(&me)
    .fetch_one(db)
    .await?;
    let mut out = parse(text);
    let secret = link_secret(&state)?.to_string();
    // The newer review's own link for this person (its code, when the
    // review was sent with codes; the page names it after the song).
    if let Some(id) = out["newer"]["token"].as_str().map(str::to_string) {
        let coded = out["newer"]["coded"] == json!(true);
        out["newer"]["token"] = json!(if coded {
            reviewer_code(&secret, &id)
        } else {
            reviewer_token(&secret, &id)
        });
    }
    // Media tokens for the next half hour or so, the same for everyone polling
    // in that half hour (a new token would reload the phone's <audio>): a
    // link turned off stops downloads within the hour. Never past the link.
    let expires = out["expires"].as_f64().unwrap_or(0.0) as u64;
    let bucket = (tokens::now() / MEDIA_SECONDS + 2) * MEDIA_SECONDS;
    let until = bucket.min(expires.max(tokens::now() + 60));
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
    // The voice notes in the comments, by hash.
    let mut voices = serde_json::Map::new();
    for c in out["comments"].as_array().into_iter().flatten() {
        if let Some(h) = c["voice"]["h"].as_str().filter(|h| is_hash(h)) {
            voices.insert(
                h.to_string(),
                json!(tokens::download(media_secret, h, until)),
            );
        }
    }
    media["voices"] = Value::Object(voices);
    out["media"] = media;
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct ReviewerComment {
    #[serde(default)]
    at: Option<f64>,
    #[serde(default)]
    until: Option<f64>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    voice: Option<Voice>,
    /// A spot on the picture (Leo 2026-11-29, pins on the picture): parts of its width and height.
    #[serde(default)]
    spot: Option<Spot>,
}

/// Where on the picture a reviewer's pin is, 0 to 1 from the top left; w and h are 0 for a point.
#[derive(Deserialize, serde::Serialize, Clone, Copy)]
pub struct Spot {
    x: f64,
    y: f64,
    #[serde(default)]
    w: f64,
    #[serde(default)]
    h: f64,
}

impl Spot {
    fn ok(&self) -> bool {
        let unit = |v: f64| v.is_finite() && (0.0..=1.0).contains(&v);
        unit(self.x)
            && unit(self.y)
            && unit(self.w)
            && unit(self.h)
            && self.x + self.w <= 1.0001
            && self.y + self.h <= 1.0001
    }
}

pub async fn comment(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(req): Json<ReviewerComment>,
) -> Result<Json<Value>> {
    let (me, review) = reviewer(&state, &token).await?;
    let body = req.body.trim();
    if (body.is_empty() && req.voice.is_none()) || body.chars().count() > BODY_MAX {
        return Err(bad("bad comment"));
    }
    let (duration, recent, project): (f64, i64, String) = sqlx::query_as(
        "select r.duration, (select count(*) from review_comments c where c.reviewer = $2::uuid
                             and c.created_at > now() - interval '1 minute'), r.project::text
         from reviews r where r.id = $1::uuid",
    )
    .bind(&review)
    .bind(&me)
    .fetch_one(state.db()?)
    .await?;
    if recent >= COMMENTS_PER_MINUTE {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "slow down"));
    }
    // Within the mix (a second of slack for the last frame).
    let time_ok =
        |t: Option<f64>| t.is_none_or(|t| t.is_finite() && t >= 0.0 && t <= duration + 1.0);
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
    // A pin goes on a comment at a moment of the picture, never on a reply.
    if req
        .spot
        .is_some_and(|p| !p.ok() || req.at.is_none() || req.parent.is_some())
    {
        return Err(bad("bad spot"));
    }
    let spot = req
        .spot
        .map(|p| json!({ "k": "spot", "x": p.x, "y": p.y, "w": p.w, "h": p.h }).to_string());
    let voice = match &req.voice {
        Some(v) => Some(v.checked(state.db()?, &project).await?),
        None => None,
    };
    let id: Option<String> = sqlx::query_scalar(
        "insert into review_comments (review, parent, reviewer, at, until, body, voice, spot)
         select $1::uuid, $2::uuid, $3::uuid, $4, $5, $6, $7::text::jsonb, $8::text::jsonb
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
    .bind(voice)
    .bind(spot)
    .fetch_optional(state.db()?)
    .await?;
    let id = id.ok_or(ApiError(StatusCode::NOT_FOUND, "no such comment"))?;
    Ok(Json(json!({ "id": id })))
}

// ---------- A reviewer's voice notes ----------

/// The review's project and who sent it: a reviewer's note uploads in their name.
async fn sender(state: &AppState, review: &str) -> Result<(String, String)> {
    Ok(
        sqlx::query_as("select project::text, created_by::text from reviews where id = $1::uuid")
            .bind(review)
            .fetch_one(state.db()?)
            .await?,
    )
}

#[derive(Deserialize)]
pub struct VoiceClaim {
    hash: String,
    size: i64,
}

/// Claims a voice note's bytes: an upload session for the media edge, or `have`.
pub async fn voice(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(req): Json<VoiceClaim>,
) -> Result<Json<Value>> {
    let (_, review) = reviewer(&state, &token).await?;
    if !is_hash(&req.hash) || req.size <= 0 || req.size > VOICE_MAX_BYTES {
        return Err(bad("bad voice note"));
    }
    let (project, by) = sender(&state, &review).await?;
    let db = state.db()?;
    let recent: i64 = sqlx::query_scalar(
        "select count(*) from uploads where project = $1::uuid and \"user\" = $2::uuid
         and created_at > now() - interval '1 minute'",
    )
    .bind(&project)
    .bind(&by)
    .fetch_one(db)
    .await?;
    if recent >= VOICES_PER_MINUTE {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "slow down"));
    }
    let secret = state.media_secret.as_deref().ok_or(ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        "media not configured",
    ))?;
    let answer = claim(
        db,
        &project,
        &by,
        &FileClaim::voice(&req.hash, req.size),
        secret,
    )
    .await?;
    Ok(Json(json!(answer)))
}

#[derive(Deserialize)]
pub struct VoiceDone {
    upload: String,
}

/// The note's bytes are on the media edge: queue the check.
pub async fn voice_complete(
    State(state): State<AppState>,
    Path((token, hash)): Path<(String, String)>,
    Json(req): Json<VoiceDone>,
) -> Result<StatusCode> {
    let (_, review) = reviewer(&state, &token).await?;
    if !is_hash(&hash) || !is_uuid(&req.upload) {
        return Err(bad("bad upload"));
    }
    let (project, by) = sender(&state, &review).await?;
    let db = state.db()?;
    let ours: bool = sqlx::query_scalar(
        "select exists (select 1 from uploads where id = $1::uuid and hash = decode($2, 'hex')
                        and project = $3::uuid and \"user\" = $4::uuid)",
    )
    .bind(&req.upload)
    .bind(&hash)
    .bind(&project)
    .bind(&by)
    .fetch_one(db)
    .await?;
    if !ours {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such upload"));
    }
    finish_upload(db, &req.upload, &by).await?;
    Ok(StatusCode::ACCEPTED)
}

/// Where the note's check is: `ready`, `verifying`, `failed` or `invalid`.
pub async fn voice_state(
    State(state): State<AppState>,
    Path((token, hash)): Path<(String, String)>,
) -> Result<Json<Value>> {
    let (_, review) = reviewer(&state, &token).await?;
    if !is_hash(&hash) {
        return Err(bad("bad voice note"));
    }
    let (project, _) = sender(&state, &review).await?;
    let row: Option<(String, String, Option<String>)> = sqlx::query_as(
        "select b.state::text, r.state::text, b.error from blobs b
         join blob_refs r on r.hash = b.hash and r.project = $1::uuid
         where b.hash = decode($2, 'hex') and b.kind = 'voice'",
    )
    .bind(&project)
    .bind(&hash)
    .fetch_optional(state.db()?)
    .await?;
    let (blob, reference, error) =
        row.ok_or(ApiError(StatusCode::NOT_FOUND, "no such voice note"))?;
    let state = match (blob.as_str(), reference.as_str()) {
        ("ready", "verified") => "ready",
        ("invalid", _) => "invalid",
        ("failed", _) => "failed",
        _ => "verifying",
    };
    Ok(Json(json!({ "state": state, "error": error })))
}
