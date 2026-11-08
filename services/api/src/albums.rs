//! Albums (Leo 2026-11-08, song and album reviews, options 7, 8, 10, 11, 12).
//! An album is one person's group of their projects, in order, in the
//! Projects panel. Sent for review, it is one link per reviewer for several
//! songs: each song is a mix already sent from its project (a review, see
//! reviews.rs), with a gap after it. Behind an album reviewer's link sits one
//! reviewer row per song (`reviewers.album_reviewer`): the album's page reads
//! each song through it, and a comment on a song is that song's review
//! comment, in its project's Comments panel. Album comments (the whole album,
//! not a time) are kept with the album's review.
//!
//! The owner:
//! - `GET /v1/albums`: their albums with the songs they can still open.
//! - `POST /v1/albums {name}`, `PATCH /v1/albums/{id} {name?, songs?}`,
//!   `DELETE /v1/albums/{id}`.
//! - `GET /v1/albums/{id}/reviews`: what was sent, with each reviewer's link,
//!   opens and the album comments.
//! - `POST /v1/albums/{id}/reviews {name, songs: [{review, gap}], reviewers, days}`.
//! - `PUT|GET /v1/albums/{id}/reviews/{ar}/cover`: its cover (JPEG or PNG).
//! - `PATCH /v1/albums/{id}/reviewers/{rid} {off}`: one person's link off or on.
//! - `POST /v1/albums/{id}/reviews/{ar}/comments {parent, body}`: a reply.
//! - `PATCH /v1/albums/{id}/comments/{cid} {done}`.
//!
//! A reviewer, with the code from their link (`/a/<album-name>/<code>`):
//! - `GET /v1/album/{code}[?poll=1]`: the album, each song's own link
//!   (read with `GET /v1/review/{token}`), the album comments.
//! - `POST /v1/album/{code}/comments {body, parent?}`.
//! - `GET /v1/album/{code}/cover`.

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use common::auth::{is_code, is_uuid, link_code, link_hash};
use common::store::card_path;

use crate::blobs::ApiError;
use crate::projects::{access, link_secret, user, DISPLAY};
use crate::reviews::{
    bad, check_reviewers, forbidden, parse, reviewer_code, reviewer_token, NewReviewer, Poll,
    BODY_MAX, LABEL_MAX,
};
use crate::AppState;

type Result<T> = std::result::Result<T, ApiError>;

/// Songs on one album, at most.
const SONGS_MAX: usize = 40;
/// Seconds of silence after a song, at most.
const GAP_MAX: f64 = 10.0;
/// Album comments by one reviewer in a minute, at most.
const COMMENTS_PER_MINUTE: i64 = 20;
pub const COVER_MAX: usize = 1 << 20;

fn not_found(what: &'static str) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, what)
}

/// An album reviewer's code, as in /a/<album-name>/<code>.
fn album_code(secret: &str, id: &str) -> String {
    link_code(secret, &format!("code:album:{id}"))
}

/// The album is the signed-in person's: (their id).
async fn owner(state: &AppState, headers: &HeaderMap, album: &str) -> Result<String> {
    let me = user(state, headers).await?;
    if !is_uuid(album) {
        return Err(bad("bad album"));
    }
    let mine: Option<i32> =
        sqlx::query_scalar("select 1 from albums where id = $1::uuid and owner = $2::uuid")
            .bind(album)
            .bind(&me)
            .fetch_optional(state.db()?)
            .await?;
    mine.ok_or(not_found("no such album"))?;
    Ok(me)
}

// ---------- The owner's albums ----------

pub async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let me = user(&state, &headers).await?;
    // The songs they can still open (their own, or shared with them), in the album's order.
    let text: String = sqlx::query_scalar(
        "select coalesce(json_agg(json_build_object('id', a.id, 'name', a.name, 'songs', (
                  select coalesce(json_agg(json_build_object('id', p.id, 'name', p.name) order by s.i), '[]')
                  from unnest(a.songs) with ordinality s(project, i) join projects p on p.id = s.project
                  where p.trashed_at is null
                    and (p.owner = $1::uuid or exists (select 1 from members m where m.project = p.id and m.\"user\" = $1::uuid))))
                order by a.created_at), '[]')::text
         from albums a where a.owner = $1::uuid",
    )
    .bind(&me)
    .fetch_one(state.db()?)
    .await?;
    Ok(Json(json!({ "albums": parse(text) })))
}

#[derive(Deserialize)]
pub struct NewAlbum {
    name: String,
    #[serde(default)]
    songs: Vec<String>,
}

fn check_name(name: &str) -> Result<&str> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > LABEL_MAX {
        return Err(bad("bad name"));
    }
    Ok(n)
}

/// Every song is a project this person can open.
async fn check_songs(state: &AppState, headers: &HeaderMap, songs: &[String]) -> Result<()> {
    if songs.len() > SONGS_MAX {
        return Err(bad("too many songs"));
    }
    for (i, p) in songs.iter().enumerate() {
        if songs[..i].contains(p) {
            return Err(bad("a song twice"));
        }
        access(state, headers, p).await?;
    }
    Ok(())
}

pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<NewAlbum>,
) -> Result<Json<Value>> {
    let me = user(&state, &headers).await?;
    let name = check_name(&req.name)?;
    check_songs(&state, &headers, &req.songs).await?;
    let id: String = sqlx::query_scalar(
        "insert into albums (owner, name, songs) values ($1::uuid, $2, $3::uuid[]) returning id::text",
    )
    .bind(&me)
    .bind(name)
    .bind(&req.songs)
    .fetch_one(state.db()?)
    .await?;
    Ok(Json(json!({ "id": id })))
}

#[derive(Deserialize)]
pub struct AlbumPatch {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    songs: Option<Vec<String>>,
}

pub async fn patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(album): Path<String>,
    Json(req): Json<AlbumPatch>,
) -> Result<StatusCode> {
    owner(&state, &headers, &album).await?;
    let db = state.db()?;
    if let Some(name) = &req.name {
        sqlx::query("update albums set name = $2 where id = $1::uuid")
            .bind(&album)
            .bind(check_name(name)?)
            .execute(db)
            .await?;
    }
    if let Some(songs) = &req.songs {
        check_songs(&state, &headers, songs).await?;
        sqlx::query("update albums set songs = $2::uuid[] where id = $1::uuid")
            .bind(&album)
            .bind(songs)
            .execute(db)
            .await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(album): Path<String>,
) -> Result<StatusCode> {
    owner(&state, &headers, &album).await?;
    // Its links end with it (the song reviewer rows go with their album reviewers).
    sqlx::query("delete from albums where id = $1::uuid")
        .bind(&album)
        .execute(state.db()?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Sent for review ----------

/// The songs of an album review, as both pages show them: each song's review, project name and mix.
const SONGS_SQL: &str = "(select coalesce(json_agg(json_build_object(
      'review', r.id, 'project', r.project, 'name', p.name, 'n', r.n, 'label', r.label,
      'duration', r.duration, 'gap', (s.x->>'gap')::float8) order by s.i), '[]')
    from jsonb_array_elements(ar.songs) with ordinality s(x, i)
    join reviews r on r.id = (s.x->>'review')::uuid join projects p on p.id = r.project)";

pub async fn reviews(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(album): Path<String>,
) -> Result<Json<Value>> {
    owner(&state, &headers, &album).await?;
    let secret = link_secret(&state)?.to_string();
    let text: String = sqlx::query_scalar(&format!(
        "select coalesce(json_agg(x order by x.n desc), '[]')::text from (
           select ar.id, ar.n, ar.name, ar.cover is not null as cover,
                  extract(epoch from ar.expires_at)::float8 as expires, extract(epoch from ar.created_at)::float8 as at,
                  {SONGS_SQL} as songs,
                  (select coalesce(json_agg(json_build_object('id', v.id, 'name', v.name, 'email', v.email, 'off', v.off,
                      'opens', v.opens, 'lastOpen', extract(epoch from v.last_open)::float8) order by v.position), '[]')
                   from album_reviewers v where v.album_review = ar.id) as reviewers,
                  (select coalesce(json_agg(json_build_object('id', c.id, 'parent', c.parent, 'reviewer', c.reviewer,
                      'name', coalesce((select v.name from album_reviewers v where v.id = c.reviewer),
                                       (select {DISPLAY} from users u where u.id = c.author)),
                      'team', c.author is not null, 'body', c.body, 'done', c.done_at is not null,
                      'created', extract(epoch from c.created_at)::float8) order by c.created_at), '[]')
                   from album_comments c where c.album_review = ar.id) as comments
           from album_reviews ar where ar.album = $1::uuid order by ar.n desc limit 50) x"
    ))
    .bind(&album)
    .fetch_one(state.db()?)
    .await?;
    let mut list = parse(text);
    for r in list.as_array_mut().into_iter().flatten() {
        for p in r["reviewers"].as_array_mut().into_iter().flatten() {
            let id = p["id"].as_str().unwrap_or("").to_string();
            p["code"] = json!(album_code(&secret, &id));
        }
    }
    Ok(Json(json!({ "reviews": list })))
}

#[derive(Deserialize)]
pub struct AlbumSong {
    review: String,
    #[serde(default)]
    gap: f64,
}

#[derive(Deserialize)]
pub struct NewAlbumReview {
    name: String,
    songs: Vec<AlbumSong>,
    reviewers: Vec<NewReviewer>,
    #[serde(default)]
    days: u32,
}

pub async fn send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(album): Path<String>,
    Json(req): Json<NewAlbumReview>,
) -> Result<Json<Value>> {
    let me = owner(&state, &headers, &album).await?;
    let name = check_name(&req.name)?;
    if req.songs.is_empty() || req.songs.len() > SONGS_MAX {
        return Err(bad("add a song"));
    }
    let days = match req.days {
        0 => 14,
        d @ 1..=90 => d,
        _ => return Err(bad("bad days")),
    };
    check_reviewers(&req.reviewers, 0)?;
    let db = state.db()?;
    // Each song: a review of a project they can edit (they send reviews), once.
    for (i, s) in req.songs.iter().enumerate() {
        if !is_uuid(&s.review) || req.songs[..i].iter().any(|x| x.review == s.review) {
            return Err(bad("bad song"));
        }
        if !(s.gap.is_finite() && (0.0..=GAP_MAX).contains(&s.gap)) {
            return Err(bad("bad gap"));
        }
        let project: Option<String> =
            sqlx::query_scalar("select project::text from reviews where id = $1::uuid")
                .bind(&s.review)
                .fetch_optional(db)
                .await?;
        let project = project.ok_or(not_found("no such review"))?;
        let (_, role) = access(&state, &headers, &project).await?;
        if !role.edits() {
            return Err(forbidden("editors only"));
        }
    }
    let secret = link_secret(&state)?.to_string();
    let songs: Vec<Value> = req
        .songs
        .iter()
        .map(|s| json!({ "review": s.review, "gap": (s.gap * 10.0).round() / 10.0 }))
        .collect();
    let mut tx = db.begin().await?;
    let (id, n): (String, i32) = sqlx::query_as(
        "insert into album_reviews (album, n, name, songs, expires_at, created_by)
         values ($1::uuid, (select coalesce(max(n), 0) + 1 from album_reviews where album = $1::uuid),
                 $2, $3::jsonb, now() + make_interval(days => $4), $5::uuid)
         returning id::text, n",
    )
    .bind(&album)
    .bind(name)
    .bind(Value::Array(songs).to_string())
    .bind(days as i32)
    .bind(&me)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(d) if d.is_unique_violation() => ApiError(StatusCode::CONFLICT, "try again"),
        _ => e.into(),
    })?;
    let mut links = Vec::new();
    for (i, r) in req.reviewers.iter().enumerate() {
        let (rname, email) = (r.name.trim(), r.email.trim());
        let aid: String = sqlx::query_scalar("select gen_random_uuid()::text")
            .fetch_one(&mut *tx)
            .await?;
        let code = album_code(&secret, &aid);
        sqlx::query(
            "insert into album_reviewers (id, album_review, name, email, code_hash, position)
             values ($1::uuid, $2::uuid, $3, nullif($4, ''), $5, $6)",
        )
        .bind(&aid)
        .bind(&id)
        .bind(rname)
        .bind(email)
        .bind(link_hash(&code))
        .bind(i as i32)
        .execute(&mut *tx)
        .await?;
        // One row per song: the album's page reads the song, and comments on it, through it.
        for s in &req.songs {
            let rid: String = sqlx::query_scalar("select gen_random_uuid()::text")
                .fetch_one(&mut *tx)
                .await?;
            sqlx::query(
                "insert into reviewers (id, review, name, email, token_hash, code_hash, position, album_reviewer)
                 values ($1::uuid, $2::uuid, $3, nullif($4, ''), $5, $6,
                         (select coalesce(max(position), -1) + 1 from reviewers where review = $2::uuid), $7::uuid)",
            )
            .bind(&rid)
            .bind(&s.review)
            .bind(rname)
            .bind(email)
            .bind(link_hash(&reviewer_token(&secret, &rid)))
            .bind(link_hash(&reviewer_code(&secret, &rid)))
            .bind(&aid)
            .execute(&mut *tx)
            .await?;
        }
        links.push(json!({ "id": aid, "name": rname, "code": code }));
    }
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "n": n, "reviewers": links })))
}

#[derive(Deserialize)]
pub struct ReviewerPatch {
    off: bool,
}

pub async fn patch_reviewer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((album, rid)): Path<(String, String)>,
    Json(req): Json<ReviewerPatch>,
) -> Result<StatusCode> {
    owner(&state, &headers, &album).await?;
    if !is_uuid(&rid) {
        return Err(bad("bad reviewer"));
    }
    let n = sqlx::query(
        "update album_reviewers v set off = $3 from album_reviews ar
         where v.id = $2::uuid and ar.id = v.album_review and ar.album = $1::uuid",
    )
    .bind(&album)
    .bind(&rid)
    .bind(req.off)
    .execute(state.db()?)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(not_found("no such reviewer"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct TeamReply {
    parent: String,
    body: String,
}

pub async fn reply(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((album, ar)): Path<(String, String)>,
    Json(req): Json<TeamReply>,
) -> Result<Json<Value>> {
    let me = owner(&state, &headers, &album).await?;
    let body = req.body.trim();
    if body.is_empty() || body.chars().count() > BODY_MAX || !is_uuid(&ar) || !is_uuid(&req.parent)
    {
        return Err(bad("bad reply"));
    }
    let id: Option<String> = sqlx::query_scalar(
        "insert into album_comments (album_review, parent, author, body)
         select ar.id, c.id, $4::uuid, $5 from album_reviews ar join album_comments c on c.album_review = ar.id
         where ar.album = $1::uuid and ar.id = $2::uuid and c.id = $3::uuid and c.parent is null
         returning id::text",
    )
    .bind(&album)
    .bind(&ar)
    .bind(&req.parent)
    .bind(&me)
    .bind(body)
    .fetch_optional(state.db()?)
    .await?;
    Ok(Json(
        json!({ "id": id.ok_or(not_found("no such comment"))? }),
    ))
}

#[derive(Deserialize)]
pub struct CommentPatch {
    done: bool,
}

pub async fn patch_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((album, cid)): Path<(String, String)>,
    Json(req): Json<CommentPatch>,
) -> Result<StatusCode> {
    let me = owner(&state, &headers, &album).await?;
    if !is_uuid(&cid) {
        return Err(bad("bad comment"));
    }
    let n = sqlx::query(
        "update album_comments c set done_by = case when $3 then $4::uuid end, done_at = case when $3 then now() end
         from album_reviews ar where c.id = $2::uuid and ar.id = c.album_review and ar.album = $1::uuid",
    )
    .bind(&album)
    .bind(&cid)
    .bind(req.done)
    .bind(&me)
    .execute(state.db()?)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(not_found("no such comment"));
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------- The cover ----------

fn cover_path(album: &str, ar: &str) -> String {
    card_path(album, &format!("{ar}.cover"))
}

async fn read_cover(state: &AppState, album: &str, ar: &str) -> Result<Response> {
    let kind: Option<String> = sqlx::query_scalar(
        "select cover from album_reviews where id = $1::uuid and album = $2::uuid",
    )
    .bind(ar)
    .bind(album)
    .fetch_optional(state.db()?)
    .await?
    .flatten();
    let kind = kind.ok_or(not_found("no cover"))?;
    let bytes = state
        .store()?
        .get(&cover_path(album, ar))
        .await
        .map_err(|e| {
            tracing::error!("album cover get: {e}");
            ApiError(StatusCode::BAD_GATEWAY, "storage")
        })?
        .ok_or(not_found("no cover"))?;
    Ok((
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "private, max-age=300".to_string()),
            (
                header::HeaderName::from_static("cross-origin-resource-policy"),
                "cross-origin".to_string(),
            ),
        ],
        bytes,
    )
        .into_response())
}

pub async fn team_cover(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((album, ar)): Path<(String, String)>,
) -> Result<Response> {
    owner(&state, &headers, &album).await?;
    if !is_uuid(&ar) {
        return Err(bad("bad review"));
    }
    read_cover(&state, &album, &ar).await
}

pub async fn put_cover(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((album, ar)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode> {
    owner(&state, &headers, &album).await?;
    if !is_uuid(&ar) {
        return Err(bad("bad review"));
    }
    if body.len() > COVER_MAX {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too big"));
    }
    let kind = crate::links::cover_kind(&body).ok_or(bad("not a jpeg or png"))?;
    let db = state.db()?;
    let found: Option<i32> =
        sqlx::query_scalar("select 1 from album_reviews where id = $2::uuid and album = $1::uuid")
            .bind(&album)
            .bind(&ar)
            .fetch_optional(db)
            .await?;
    found.ok_or(not_found("no such review"))?;
    state
        .store()?
        .put(&cover_path(&album, &ar), body.to_vec())
        .await
        .map_err(|e| {
            tracing::error!("album cover put: {e}");
            ApiError(StatusCode::BAD_GATEWAY, "storage")
        })?;
    sqlx::query("update album_reviews set cover = $2 where id = $1::uuid")
        .bind(&ar)
        .bind(kind)
        .execute(db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- A reviewer ----------

/// The album reviewer behind a code: (their id, the album review). Off or ended: 410.
async fn album_reviewer(state: &AppState, code: &str) -> Result<(String, String)> {
    if !is_code(code) {
        return Err(not_found("no such link"));
    }
    let row: Option<(String, String, bool, bool)> = sqlx::query_as(
        "select v.id::text, ar.id::text, v.off, ar.expires_at < now()
         from album_reviewers v join album_reviews ar on ar.id = v.album_review where v.code_hash = $1",
    )
    .bind(link_hash(code))
    .fetch_optional(state.db()?)
    .await?;
    match row {
        None => Err(not_found("no such link")),
        Some((_, _, off, ended)) if off || ended => Err(ApiError(StatusCode::GONE, "expired")),
        Some((v, ar, _, _)) => Ok((v, ar)),
    }
}

pub async fn view(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Query(q): Query<Poll>,
) -> Result<Json<Value>> {
    let db = state.db()?;
    let (me, ar) = match album_reviewer(&state, &code).await {
        Ok(x) => x,
        Err(ApiError(StatusCode::GONE, _)) => {
            let by: Option<String> = sqlx::query_scalar(&format!(
                "select {DISPLAY} from album_reviewers v join album_reviews ar on ar.id = v.album_review
                 join users u on u.id = ar.created_by where v.code_hash = $1"
            ))
            .bind(link_hash(&code))
            .fetch_optional(db)
            .await?;
            return Ok(Json(json!({ "expired": true, "by": by })));
        }
        Err(e) => return Err(e),
    };
    if q.poll.is_none() {
        sqlx::query(
            "update album_reviewers set opens = opens + 1, last_open = now() where id = $1::uuid",
        )
        .bind(&me)
        .execute(db)
        .await?;
    }
    let text: String = sqlx::query_scalar(&format!(
        "select json_build_object(
           'id', ar.id, 'n', ar.n, 'name', ar.name, 'cover', ar.cover is not null,
           'by', (select {DISPLAY} from users u where u.id = ar.created_by),
           'expires', extract(epoch from ar.expires_at)::float8,
           'me', (select json_build_object('id', v.id, 'name', v.name) from album_reviewers v where v.id = $2::uuid),
           'songs', {SONGS_SQL},
           -- Each song's own row for this person, by review.
           'rows', (select coalesce(json_object_agg(r.review, r.id), '{{}}') from reviewers r where r.album_reviewer = $2::uuid),
           'comments', (select coalesce(json_agg(json_build_object('id', c.id, 'parent', c.parent,
                          'name', coalesce((select v.name from album_reviewers v where v.id = c.reviewer),
                                           (select {DISPLAY} from users u where u.id = c.author)),
                          'team', c.author is not null, 'body', c.body, 'done', c.done_at is not null,
                          'created', extract(epoch from c.created_at)::float8) order by c.created_at), '[]')
                        from album_comments c where c.album_review = ar.id))::text
         from album_reviews ar where ar.id = $1::uuid"
    ))
    .bind(&ar)
    .bind(&me)
    .fetch_one(db)
    .await?;
    let mut out = parse(text);
    // Each song's link for this person, from its row (the song pages read the songs with it).
    let secret = link_secret(&state)?.to_string();
    let rows = out["rows"].clone();
    for s in out["songs"].as_array_mut().into_iter().flatten() {
        let rid = s["review"]
            .as_str()
            .and_then(|r| rows[r].as_str())
            .map(str::to_string);
        s["token"] = rid.map_or(Value::Null, |rid| json!(reviewer_code(&secret, &rid)));
        if let Some(o) = s.as_object_mut() {
            o.remove("review");
            o.remove("project");
        }
    }
    if let Some(o) = out.as_object_mut() {
        o.remove("rows");
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct ReviewerComment {
    body: String,
    #[serde(default)]
    parent: Option<String>,
}

pub async fn comment(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Json(req): Json<ReviewerComment>,
) -> Result<Json<Value>> {
    let (me, ar) = album_reviewer(&state, &code).await?;
    let body = req.body.trim();
    if body.is_empty()
        || body.chars().count() > BODY_MAX
        || req.parent.as_deref().is_some_and(|p| !is_uuid(p))
    {
        return Err(bad("bad comment"));
    }
    let db = state.db()?;
    let recent: i64 = sqlx::query_scalar(
        "select count(*) from album_comments where reviewer = $1::uuid and created_at > now() - interval '1 minute'",
    )
    .bind(&me)
    .fetch_one(db)
    .await?;
    if recent >= COMMENTS_PER_MINUTE {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "slow down"));
    }
    let id: Option<String> = sqlx::query_scalar(
        "insert into album_comments (album_review, parent, reviewer, body)
         select $1::uuid, $2::uuid, $3::uuid, $4
         where $2::uuid is null or exists (select 1 from album_comments c where c.id = $2::uuid
                                           and c.album_review = $1::uuid and c.parent is null)
         returning id::text",
    )
    .bind(&ar)
    .bind(req.parent.as_deref())
    .bind(&me)
    .bind(body)
    .fetch_optional(db)
    .await?;
    Ok(Json(
        json!({ "id": id.ok_or(not_found("no such comment"))? }),
    ))
}

pub async fn cover(State(state): State<AppState>, Path(code): Path<String>) -> Result<Response> {
    let (_, ar) = album_reviewer(&state, &code).await?;
    let album: String =
        sqlx::query_scalar("select album::text from album_reviews where id = $1::uuid")
            .bind(&ar)
            .fetch_one(state.db()?)
            .await?;
    read_cover(&state, &album, &ar).await
}

#[cfg(test)]
mod tests {
    use super::album_code;
    use crate::reviews::reviewer_code;

    #[test]
    fn album_codes_are_not_song_codes() {
        let id = "8f0c5bd6-1f7e-4e43-9a51-6f1b1c2d3e4f";
        assert_ne!(album_code("s", id), reviewer_code("s", id));
        assert_eq!(album_code("s", id).len(), 16);
    }
}
