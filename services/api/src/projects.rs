//! Projects, people, share links and versions (collab-data.md sections 8
//! and 10, CD-94; product-ux.md sections 2.1, 3 and 11).
//!
//! - `GET /v1/me`, `PATCH /v1/me {name}`: the signed-in user, with
//!   `allowed` (may make projects) and `admin` (waitlist.rs). Someone not
//!   allowed yet joins the waitlist here.
//! - `GET /v1/projects?filter=mine|shared|trash`: the home grid (PUX-10).
//! - `POST /v1/projects {name}`: new project, caller is owner, allowed
//!   people only (403 `waitlist`). The relay
//!   writes the genesis when the project first opens (CD-15).
//! - `GET /v1/projects/{id}`: name, my role, people, invites and the link.
//! - `PATCH /v1/projects/{id} {name?, trashed?, deleted?}`: rename (editors), trash
//!   and restore (owner, CD-95); `deleted` empties it from Trash at once.
//! - `POST .../members {email, role}`: adds a known user at once, else an
//!   invite that turns into a membership when that email signs in (CD-88).
//!   `PATCH`/`DELETE .../members/{user}`, `DELETE .../invites/{email}`.
//! - `PUT .../link {mode}`, `POST .../link/reset` (owner, CD-89).
//! - `POST .../stop-sharing {delete}` (owner): nobody else keeps access and
//!   the online copy goes to Trash, or is deleted at the next cleanup.
//! - `GET`/`POST .../versions`, `GET .../versions/{v}/snapshot` (CD-69 to
//!   CD-74), `POST`/`DELETE .../restore-lock` (CD-72).
//! - `GET .../comment-reads`, `PUT .../comment-reads {threads, at}`: what
//!   I've read in the comments doc (unread dots); thread `*` is all.
//!
//! Every change to people or the link sends `NOTIFY role_change`, so the
//! relay makes open connections rejoin with their new role (CD-91).

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::PgPool;

use common::auth::{is_uuid, link_code, link_hash, AuthError, Role};

use crate::blobs::ApiError;
use crate::{waitlist, AppState};

type Result<T> = std::result::Result<T, ApiError>;

const NAME_MAX: usize = 120;
/// How a user is shown: their name, else the part of the email before @.
pub(crate) const DISPLAY: &str = "coalesce(nullif(u.name, ''), split_part(u.email, '@', 1))";

fn bad(msg: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg)
}
fn forbidden(msg: &'static str) -> ApiError {
    ApiError(StatusCode::FORBIDDEN, msg)
}

/// The signed-in user, or None for a signed-out visitor.
async fn user_opt(state: &AppState, headers: &HeaderMap) -> Result<Option<String>> {
    let db = state.db()?;
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    let dev_user = headers.get("x-dev-user").and_then(|v| v.to_str().ok());
    state
        .auth
        .identify_opt(db, dev_user, token)
        .await
        .map_err(|e| match e {
            AuthError::Token(_) => ApiError(StatusCode::UNAUTHORIZED, "sign in"),
            // Our side (database, JWKS): the page retries rather than asking to sign in.
            AuthError::Internal(e) => {
                tracing::warn!("sign-in check failed: {e}");
                ApiError(StatusCode::SERVICE_UNAVAILABLE, "try again")
            }
        })
}

pub(crate) async fn user(state: &AppState, headers: &HeaderMap) -> Result<String> {
    user_opt(state, headers)
        .await?
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, "sign in"))
}

/// Who is calling and their role in the project: membership, or the share
/// link in `X-Share-Link` (CD-87, CD-89). Signed-out callers only view.
pub async fn access(
    state: &AppState,
    headers: &HeaderMap,
    project: &str,
) -> Result<(Option<String>, Role)> {
    let db = state.db()?;
    if !is_uuid(project) {
        return Err(bad("bad project"));
    }
    // The Session app's token for a connected room (apps.rs): the user who
    // connected it, as at most an editor, in that project only.
    if let Some(token) = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("App "))
    {
        let user: Option<String> = sqlx::query_scalar(
            "update app_links set used_at = now() where hash = $1 and project = $2::uuid
             returning \"user\"::text",
        )
        .bind(link_hash(token))
        .bind(project)
        .fetch_optional(db)
        .await?;
        let Some(user) = user else {
            return Err(ApiError(StatusCode::UNAUTHORIZED, "connect the room"));
        };
        let role = state
            .auth
            .role(db, project, Some(user.as_str()), None)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "database"))?;
        return match role {
            Some(r) if r.edits() => Ok((Some(user), Role::Editor)),
            _ => Err(forbidden("no access")),
        };
    }
    let user = user_opt(state, headers).await?;
    let link = headers.get("x-share-link").and_then(|v| v.to_str().ok());
    let role = state
        .auth
        .role(db, project, user.as_deref(), link)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "database"))?;
    match (role, &user) {
        (Some(r), _) => Ok((user, r)),
        (None, None) => Err(ApiError(StatusCode::UNAUTHORIZED, "sign in")),
        (None, Some(_)) => Err(forbidden("no access")),
    }
}

/// Runs inside the transaction that changes the access (Postgres delivers a
/// notification on commit and drops it on rollback), so a failure here undoes
/// the change instead of leaving it unannounced.
async fn notify_roles<'e>(db: impl sqlx::PgExecutor<'e>, project: &str) -> Result<()> {
    sqlx::query("select pg_notify('role_change', $1)")
        .bind(project)
        .execute(db)
        .await?;
    Ok(())
}

pub(crate) fn link_secret(state: &AppState) -> Result<&str> {
    state.media_secret.as_deref().ok_or(ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        "links not configured",
    ))
}

/// The link token for a generation: 128 bits of HMAC, so it can be shown
/// again without storing it (CD-89).
pub(crate) fn link_token(secret: &str, project: &str, generation: i32) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(format!("link:{project}:{generation}").as_bytes());
    hex::encode(&mac.finalize().into_bytes()[..16])
}

/// The link's short code for the same generation, as in /p/<song-name>/<code>
/// (Leo 2026-10-29, prettier links). The token keeps working too.
pub(crate) fn project_code(secret: &str, project: &str, generation: i32) -> String {
    link_code(secret, &format!("code:{project}:{generation}"))
}

// ---------- Me ----------

pub async fn me(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let id = user(&state, &headers).await?;
    let (email, name): (String, String) = sqlx::query_as(&format!(
        "select u.email, {DISPLAY} from users u where u.id = $1::uuid"
    ))
    .bind(&id)
    .fetch_one(state.db()?)
    .await?;
    let (allowed, admin) = waitlist::standing(&state, &id).await?;
    if !allowed {
        waitlist::join_on_sign_in(&state, &id).await?;
    }
    Ok(Json(
        json!({ "id": id, "email": email, "name": name, "allowed": allowed, "admin": admin }),
    ))
}

#[derive(Deserialize)]
pub struct MePatch {
    name: String,
}

pub async fn patch_me(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MePatch>,
) -> Result<StatusCode> {
    let id = user(&state, &headers).await?;
    let name = req.name.trim();
    if name.chars().count() > 64 {
        return Err(bad("name too long"));
    }
    sqlx::query("update users set name = $2 where id = $1::uuid")
        .bind(&id)
        .bind(name)
        .execute(state.db()?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Projects ----------

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    filter: String,
}

pub async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>> {
    let id = user(&state, &headers).await?;
    let filter = match q.filter.as_str() {
        "" | "mine" => "mine",
        "shared" => "shared",
        "trash" => "trash",
        _ => return Err(bad("bad filter")),
    };
    type Row = (
        String,
        String,
        i64,
        Option<i64>,
        String,
        String,
        Vec<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "select p.id::text, p.name,
                (extract(epoch from p.edited_at) * 1000)::bigint,
                (extract(epoch from p.trashed_at) * 1000)::bigint,
                coalesce(m.role::text, case l.mode when 'edit' then 'editor'
                         when 'comment' then 'commenter' else 'viewer' end),
                (select {DISPLAY} from users u where u.id = p.owner),
                array(select {DISPLAY} from members mm join users u on u.id = mm.\"user\"
                      where mm.project = p.id order by mm.role, u.name limit 5)
         from projects p
         left join members m on m.project = p.id and m.\"user\" = $1::uuid
         left join link_users lu on lu.project = p.id and lu.\"user\" = $1::uuid
         left join share_links l on l.project = p.id and l.mode <> 'off' and lu.\"user\" is not null
         where (m.\"user\" is not null or l.project is not null)
           and not p.review_only
           and case $2
                 when 'trash' then p.trashed_at > now() - interval '30 days' and p.owner = $1::uuid
                 when 'mine' then p.trashed_at is null and p.owner = $1::uuid
                 else p.trashed_at is null and p.owner <> $1::uuid
               end
         order by p.edited_at desc
         limit 500"
    ))
    .bind(&id)
    .bind(filter)
    .fetch_all(state.db()?)
    .await?;
    let out: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, edited, trashed, role, owner, people)| {
            json!({ "id": id, "name": name, "editedAt": edited, "trashedAt": trashed,
                    "role": role, "owner": owner, "people": people })
        })
        .collect();
    Ok(Json(json!({ "projects": out })))
}

#[derive(Deserialize)]
pub struct NewProject {
    #[serde(default)]
    name: String,
    /// A song the Togeda window made with no network (web/src/localProjects.ts):
    /// its own id, and `genesis: "client"` (the window made the empty song, so
    /// the relay doesn't).
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    genesis: Option<String>,
    /// `"reviews"`: a song that stays on the Mac and only sends mixes for
    /// review (cloud upload pick 2). Needs `id`; the relay never opens it.
    #[serde(default)]
    only: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<NewProject>,
) -> Result<Json<Value>> {
    let id = user(&state, &headers).await?;
    if !waitlist::standing(&state, &id).await?.0 {
        return Err(forbidden("waitlist"));
    }
    let name = match req.name.trim() {
        "" => "Untitled project",
        n => n,
    };
    if name.chars().count() > NAME_MAX {
        return Err(bad("name too long"));
    }
    let client_genesis = match req.genesis.as_deref() {
        None => false,
        Some("client") => true,
        Some(_) => return Err(bad("genesis")),
    };
    let want = match req.id.as_deref() {
        None => None,
        Some(v) if is_uuid(v) => Some(v.to_ascii_lowercase()),
        Some(_) => return Err(bad("id")),
    };
    if client_genesis != want.is_some() {
        return Err(bad("id and genesis go together"));
    }
    let review_only = match req.only.as_deref() {
        None => false,
        Some("reviews") if client_genesis => true,
        Some(_) => return Err(bad("only")),
    };
    let db = state.db()?;
    let mut tx = db.begin().await?;
    let made: Option<String> = sqlx::query_scalar(
        "insert into projects (id, owner, name, client_genesis, review_only)
         values (coalesce($3::uuid, gen_random_uuid()), $1::uuid, $2, $4, $5)
         on conflict (id) do nothing returning id::text",
    )
    .bind(&id)
    .bind(name)
    .bind(&want)
    .bind(client_genesis)
    .bind(review_only)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(project) = made else {
        // The window tried before and the answer got lost: the same owner's song is fine.
        let owner: Option<String> =
            sqlx::query_scalar("select owner::text from projects where id = $1::uuid")
                .bind(&want)
                .fetch_optional(&mut *tx)
                .await?;
        if owner.as_deref() != Some(id.as_str()) {
            return Err(ApiError(StatusCode::CONFLICT, "id taken"));
        }
        if review_only {
            // Another review from the Mac: it keeps the song's name now. A song
            // already online stays online.
            sqlx::query("update projects set name = $2 where id = $1::uuid and review_only")
                .bind(&want)
                .bind(name)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            return Ok(Json(json!({ "id": want, "name": name })));
        }
        // A song that sent reviews from the Mac goes online in place: its reviews and links stay.
        sqlx::query("update projects set review_only = false where id = $1::uuid")
            .bind(&want)
            .execute(&mut *tx)
            .await?;
        // Made already but with nothing in it yet (dev sign-in makes a
        // project on first sight): the window's start is still the only one.
        sqlx::query(
            "update projects set client_genesis = true where id = $1::uuid and not exists
               (select 1 from update_log where project = $1::uuid and doc = 'project')
             and not exists (select 1 from snapshots where project = $1::uuid and doc = 'project')",
        )
        .bind(&want)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Json(json!({ "id": want, "name": name })));
    };
    sqlx::query(
        "insert into members (project, \"user\", role) values ($1::uuid, $2::uuid, 'owner')",
    )
    .bind(&project)
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": project, "name": name })))
}

pub async fn get(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Result<Json<Value>> {
    let (me, role) = access(&state, &headers, &project).await?;
    let db = state.db()?;
    let (name, owner): (String, String) =
        sqlx::query_as("select name, owner::text from projects where id = $1::uuid")
            .bind(&project)
            .fetch_one(db)
            .await?;
    // Names for everyone (comments and avatars); emails for members only.
    let people: Vec<(String, String, String, String)> = sqlx::query_as(&format!(
        "select u.id::text, {DISPLAY}, u.email, m.role::text from members m
         join users u on u.id = m.\"user\" where m.project = $1::uuid
         union all
         select u.id::text, {DISPLAY}, u.email, 'link' from link_users lu
         join users u on u.id = lu.\"user\"
         where lu.project = $1::uuid
           and not exists (select 1 from members m where m.project = lu.project and m.\"user\" = lu.\"user\")
         order by 4, 2"
    ))
    .bind(&project)
    .fetch_all(db)
    .await?;
    let member = role.edits();
    let people: Vec<Value> = people
        .into_iter()
        .map(|(id, name, email, role)| {
            json!({ "id": id, "name": name, "email": if member { email } else { String::new() }, "role": role })
        })
        .collect();
    let mut out = json!({
        "id": project, "name": name, "owner": owner, "role": role.as_str(),
        "me": me, "people": people,
    });
    if role.edits() {
        let invites: Vec<(String, String)> = sqlx::query_as(
            "select email, role::text from invites where project = $1::uuid and expires_at > now() order by email",
        )
        .bind(&project)
        .fetch_all(db)
        .await?;
        out["invites"] = json!(invites
            .into_iter()
            .map(|(email, role)| json!({ "email": email, "role": role }))
            .collect::<Vec<_>>());
        let link: Option<(String, i32, bool)> = sqlx::query_as(
            "select mode::text, generation, code_hash is not null from share_links where project = $1::uuid",
        )
        .bind(&project)
        .fetch_optional(db)
        .await?;
        let (mode, generation, has_code) = link.unwrap_or(("off".into(), 0, false));
        let (token, code) = match (mode.as_str(), state.media_secret.as_deref()) {
            ("off", _) | (_, None) => (None, None),
            (_, Some(secret)) => (
                Some(link_token(secret, &project, generation)),
                Some(project_code(secret, &project, generation)),
            ),
        };
        // A link made before codes: its code works from the first time it's shown.
        if let (Some(code), false) = (&code, has_code) {
            sqlx::query("update share_links set code_hash = $2 where project = $1::uuid and generation = $3")
                .bind(&project)
                .bind(link_hash(code))
                .bind(generation)
                .execute(db)
                .await?;
        }
        out["link"] = json!({ "mode": mode, "token": token, "code": code });
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct ProjectPatch {
    name: Option<String>,
    trashed: Option<bool>,
    /// Empty Trash (Leo 2026-11-30): a trashed project past its 30 days now,
    /// so the next cleanup deletes it and it can't be restored.
    #[serde(default)]
    deleted: bool,
}

pub async fn patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(req): Json<ProjectPatch>,
) -> Result<StatusCode> {
    if !is_uuid(&project) {
        return Err(bad("bad project"));
    }
    let id = user(&state, &headers).await?;
    let db = state.db()?;
    // The owner can still reach a trashed project, to restore it.
    let owner: Option<String> =
        sqlx::query_scalar("select owner::text from projects where id = $1::uuid")
            .bind(&project)
            .fetch_optional(db)
            .await?;
    let is_owner = owner.as_deref() == Some(id.as_str());
    if let Some(name) = &req.name {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX {
            return Err(bad("bad name"));
        }
        if !is_owner {
            let (_, role) = access(&state, &headers, &project).await?;
            if !role.edits() {
                return Err(forbidden("editors only"));
            }
        }
        sqlx::query("update projects set name = $2 where id = $1::uuid")
            .bind(&project)
            .bind(name)
            .execute(db)
            .await?;
    }
    if let Some(trashed) = req.trashed {
        if !is_owner {
            return Err(forbidden("owner only"));
        }
        // A project past its 30 days (or deleted now by Stop Sharing) can't come back.
        let mut tx = db.begin().await?;
        let r = sqlx::query(
            "update projects set trashed_at = case when $2 then now() end
             where id = $1::uuid and (trashed_at is null or trashed_at > now() - interval '30 days')",
        )
        .bind(&project)
        .bind(trashed)
        .execute(&mut *tx)
        .await?;
        if r.rows_affected() == 0 {
            return Err(ApiError(StatusCode::GONE, "deleted"));
        }
        notify_roles(&mut *tx, &project).await?;
        tx.commit().await?;
    }
    if req.deleted {
        if !is_owner {
            return Err(forbidden("owner only"));
        }
        // Only from Trash; one already past its 30 days stays as it is.
        sqlx::query(
            "update projects set trashed_at = now() - interval '31 days'
             where id = $1::uuid and trashed_at > now() - interval '30 days'",
        )
        .bind(&project)
        .execute(db)
        .await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct StopSharing {
    #[serde(default)]
    delete: bool,
}

/// Stop Sharing (cloud upload pick 7, owner only): the page has already
/// brought every file down and made the project local again. Here everyone
/// else loses access (members, invites, the link, app links, reviews) and
/// the online copy goes to Trash, or with `delete` is past its 30 days, so
/// the next cleanup deletes it and it can't be restored.
pub async fn stop_sharing(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(req): Json<StopSharing>,
) -> Result<StatusCode> {
    let (_, role) = access(&state, &headers, &project).await?;
    if role != Role::Owner {
        return Err(forbidden("owner only"));
    }
    let db = state.db()?;
    let mut tx = db.begin().await?;
    for q in [
        "delete from members where project = $1::uuid and role <> 'owner'",
        "delete from invites where project = $1::uuid",
        "delete from link_users where project = $1::uuid",
        "delete from app_links where project = $1::uuid",
        "update share_links set mode = 'off' where project = $1::uuid",
        "update reviewers set off = true
         where review in (select id from reviews where project = $1::uuid)",
        "update uploads set state = 'failed' where project = $1::uuid and state = 'open'",
    ] {
        sqlx::query(q).bind(&project).execute(&mut *tx).await?;
    }
    sqlx::query(
        "update projects set trashed_at = case when $2 then now() - interval '31 days' else now() end
         where id = $1::uuid",
    )
    .bind(&project)
    .bind(req.delete)
    .execute(&mut *tx)
    .await?;
    notify_roles(&mut *tx, &project).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- People ----------

/// Roles a person can be given. "Can view" is gone (Leo 2026-10-28): people
/// you invite can always comment, and people outside the project get a
/// review link (reviews.rs). Anyone-with-the-link view stays.
fn grantable(role: &str) -> Result<&str> {
    match role {
        "editor" | "commenter" => Ok(role),
        _ => Err(bad("role must be editor or commenter")),
    }
}

#[derive(Deserialize)]
pub struct AddMember {
    email: String,
    role: String,
}

pub async fn add_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(req): Json<AddMember>,
) -> Result<Json<Value>> {
    let (me, role) = access(&state, &headers, &project).await?;
    // Owner and editors invite, up to editor (PUX 3.1, CD-88).
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    let new_role = grantable(&req.role)?;
    let email = req.email.trim().to_lowercase();
    if email.len() > 254 || !email.contains('@') || email.contains(char::is_whitespace) {
        return Err(bad("bad email"));
    }
    if let Some(me) = &me {
        waitlist::let_in_invited(&state, me, &email).await?;
    }
    let db = state.db()?;
    let known: Option<String> = sqlx::query_scalar(
        "select id::text from users where lower(email) = $1 and deleted_at is null",
    )
    .bind(&email)
    .fetch_optional(db)
    .await?;
    let status = if let Some(user) = known {
        let mut tx = db.begin().await?;
        // An existing member keeps a higher role (an invite only promotes;
        // lowering is the owner's role change); the owner stays owner. Role
        // order is the enum's: owner, editor, commenter, viewer.
        sqlx::query(
            "insert into members (project, \"user\", role) values ($1::uuid, $2::uuid, $3::role)
             on conflict (project, \"user\") do update set role = excluded.role
             where members.role <> 'owner' and excluded.role < members.role",
        )
        .bind(&project)
        .bind(&user)
        .bind(new_role)
        .execute(&mut *tx)
        .await?;
        // Another member opens the project: its files get their proxies.
        sqlx::query("select queue_proxies($1::uuid)")
            .bind(&project)
            .execute(&mut *tx)
            .await?;
        notify_roles(&mut *tx, &project).await?;
        tx.commit().await?;
        "added"
    } else {
        let mut token = [0u8; 16];
        getrandom(&mut token);
        sqlx::query(
            "insert into invites (token_hash, project, email, role, invited_by, expires_at)
             values ($1, $2::uuid, $3, $4::role, $5::uuid, now() + interval '14 days')
             on conflict (project, lower(email)) do update
               set role = excluded.role, invited_by = excluded.invited_by, expires_at = excluded.expires_at",
        )
        .bind(link_hash(&hex::encode(token)))
        .bind(&project)
        .bind(&email)
        .bind(new_role)
        .bind(me.as_deref())
        .execute(db)
        .await?;
        "invited"
    };
    Ok(Json(json!({ "status": status })))
}

/// 128 random bits from the OS.
pub(crate) fn getrandom(out: &mut [u8; 16]) {
    use std::io::Read;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(out).is_ok() {
            return;
        }
    }
    panic!("no OS randomness");
}

#[derive(Deserialize)]
pub struct RolePatch {
    role: String,
}

pub async fn patch_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, member)): Path<(String, String)>,
    Json(req): Json<RolePatch>,
) -> Result<StatusCode> {
    let (_, role) = access(&state, &headers, &project).await?;
    if role != Role::Owner {
        return Err(forbidden("owner only"));
    }
    if !is_uuid(&member) {
        return Err(bad("bad user"));
    }
    let new_role = grantable(&req.role)?;
    let mut tx = state.db()?.begin().await?;
    sqlx::query(
        "update members set role = $3::role
         where project = $1::uuid and \"user\" = $2::uuid and role <> 'owner'",
    )
    .bind(&project)
    .bind(&member)
    .bind(new_role)
    .execute(&mut *tx)
    .await?;
    notify_roles(&mut *tx, &project).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The owner removes anyone else; anyone else can leave.
pub async fn remove_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, member)): Path<(String, String)>,
) -> Result<StatusCode> {
    let (me, role) = access(&state, &headers, &project).await?;
    if !is_uuid(&member) {
        return Err(bad("bad user"));
    }
    if role != Role::Owner && me.as_deref() != Some(member.as_str()) {
        return Err(forbidden("owner only"));
    }
    let mut tx = state.db()?.begin().await?;
    sqlx::query(
        "delete from members where project = $1::uuid and \"user\" = $2::uuid and role <> 'owner'",
    )
    .bind(&project)
    .bind(&member)
    .execute(&mut *tx)
    .await?;
    sqlx::query("delete from link_users where project = $1::uuid and \"user\" = $2::uuid")
        .bind(&project)
        .bind(&member)
        .execute(&mut *tx)
        .await?;
    notify_roles(&mut *tx, &project).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_invite(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, email)): Path<(String, String)>,
) -> Result<StatusCode> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    sqlx::query("delete from invites where project = $1::uuid and lower(email) = lower($2)")
        .bind(&project)
        .bind(&email)
        .execute(state.db()?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Share link (CD-89) ----------

#[derive(Deserialize)]
pub struct LinkPut {
    mode: String,
}

pub(crate) async fn set_link(
    state: &AppState,
    project: &str,
    mode: &str,
    reset: bool,
) -> Result<Json<Value>> {
    let secret = link_secret(state)?.to_string();
    let db = state.db()?;
    let mut tx = db.begin().await?;
    let generation: i32 = sqlx::query_scalar(
        "insert into share_links (project, mode, token_hash, generation)
         values ($1::uuid, coalesce($2::link_mode, 'off'), '', 1)
         on conflict (project) do update
           set mode = coalesce($2::link_mode, share_links.mode),
               generation = share_links.generation + case when $3 then 1 else 0 end
         returning generation",
    )
    .bind(project)
    .bind(if mode.is_empty() { None } else { Some(mode) })
    .bind(reset)
    .fetch_one(&mut *tx)
    .await?;
    let token = link_token(&secret, project, generation);
    let code = project_code(&secret, project, generation);
    sqlx::query("update share_links set token_hash = $2, code_hash = $3 where project = $1::uuid")
        .bind(project)
        .bind(link_hash(&token))
        .bind(link_hash(&code))
        .execute(&mut *tx)
        .await?;
    if reset {
        // People who came through the old link lose that access.
        sqlx::query("delete from link_users where project = $1::uuid")
            .bind(project)
            .execute(&mut *tx)
            .await?;
    }
    // A link that's on lets others open the project: its files get their proxies.
    sqlx::query("select queue_proxies($1::uuid)")
        .bind(project)
        .execute(&mut *tx)
        .await?;
    let mode: String =
        sqlx::query_scalar("select mode::text from share_links where project = $1::uuid")
            .bind(project)
            .fetch_one(&mut *tx)
            .await?;
    notify_roles(&mut *tx, project).await?;
    tx.commit().await?;
    let on = mode != "off";
    Ok(Json(
        json!({ "mode": mode, "token": on.then_some(token), "code": on.then_some(code) }),
    ))
}

pub async fn put_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(req): Json<LinkPut>,
) -> Result<Json<Value>> {
    let (_, role) = access(&state, &headers, &project).await?;
    if role != Role::Owner {
        return Err(forbidden("owner only"));
    }
    if !matches!(req.mode.as_str(), "off" | "view" | "comment" | "edit") {
        return Err(bad("bad mode"));
    }
    set_link(&state, &project, &req.mode, false).await
}

pub async fn reset_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Result<Json<Value>> {
    let (_, role) = access(&state, &headers, &project).await?;
    if role != Role::Owner {
        return Err(forbidden("owner only"));
    }
    set_link(&state, &project, "", true).await
}

// ---------- Read comments ----------

/// Thread ids are the comments doc's own (base64url, 16 chars); `*` is all.
const READ_THREADS_MAX: usize = 500;

pub async fn comment_reads(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Result<Json<Value>> {
    let (me, _) = access(&state, &headers, &project).await?;
    let Some(me) = me else {
        return Ok(Json(json!({ "reads": {} })));
    };
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "select thread, at from comment_reads where \"user\" = $1::uuid and project = $2::uuid",
    )
    .bind(&me)
    .bind(&project)
    .fetch_all(state.db()?)
    .await?;
    let reads: serde_json::Map<String, Value> =
        rows.into_iter().map(|(t, at)| (t, json!(at))).collect();
    Ok(Json(json!({ "reads": reads })))
}

#[derive(Deserialize)]
pub struct ReadsPut {
    threads: Vec<String>,
    at: i64,
}

/// Times only move forward, so two tabs can't make a thread unread again.
pub async fn put_comment_reads(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(body): Json<ReadsPut>,
) -> Result<StatusCode> {
    let (me, _) = access(&state, &headers, &project).await?;
    let me = me.ok_or(ApiError(StatusCode::UNAUTHORIZED, "sign in"))?;
    let ok = |t: &String| {
        t == "*"
            || (!t.is_empty()
                && t.len() <= 64
                && t.bytes()
                    // ':' for a reviewer's comment in the panel ("rv:<id>", reviews.rs).
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b':'))
    };
    if body.threads.len() > READ_THREADS_MAX || !body.threads.iter().all(ok) || body.at < 0 {
        return Err(bad("bad threads"));
    }
    sqlx::query(
        "insert into comment_reads (\"user\", project, thread, at)
         select $1::uuid, $2::uuid, t, $4 from unnest($3::text[]) t
         on conflict (\"user\", project, thread) do update set at = greatest(comment_reads.at, excluded.at)",
    )
    .bind(&me)
    .bind(&project)
    .bind(&body.threads)
    .bind(body.at)
    .execute(state.db()?)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Versions (section 8) ----------

pub async fn versions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Result<Json<Value>> {
    access(&state, &headers, &project).await?;
    type Row = (
        String,
        String,
        Option<String>,
        Option<String>,
        String,
        i64,
        i64,
        Vec<String>,
        bool,
    );
    // CD-74: auto versions older than 30 days thin to the last one per day.
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "select v.id::text, v.kind, v.label, v.note, v.summary,
                (extract(epoch from v.created_at) * 1000)::bigint, v.seq,
                array(select {DISPLAY} from users u where u.id = any(v.authors)),
                v.mix is not null
         from versions v
         where v.project = $1::uuid
           and (v.kind <> 'auto' or v.created_at > now() - interval '30 days'
                or v.id in (select distinct on (date_trunc('day', created_at)) id from versions
                            where project = $1::uuid and kind = 'auto'
                            order by date_trunc('day', created_at), created_at desc))
         order by v.created_at desc
         limit 1000"
    ))
    .bind(&project)
    .fetch_all(state.db()?)
    .await?;
    let out: Vec<Value> = rows
        .into_iter()
        .map(|(id, kind, name, note, summary, at, seq, authors, mix)| {
            json!({ "id": id, "kind": kind, "name": name, "note": note, "summary": summary,
                    "at": at, "seq": seq, "authors": authors, "mix": mix })
        })
        .collect();
    Ok(Json(json!({ "versions": out })))
}

#[derive(Deserialize)]
pub struct NewVersion {
    #[serde(default)]
    name: String,
    #[serde(default)]
    note: String,
    /// "named" (Save version, PUX-141) or "restore" (after a restore, CD-72).
    #[serde(default)]
    kind: String,
    /// A version saved with no network (web/src/outbox.ts): its own id (a retry
    /// makes no second one), when it was saved (ms), and the song as it was
    /// then (the page's Loro version vector, hex). Only together.
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    at: Option<f64>,
    #[serde(default)]
    vv: Option<String>,
}

pub async fn create_version(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(req): Json<NewVersion>,
) -> Result<Json<Value>> {
    let (me, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    let kind = match req.kind.as_str() {
        "" | "named" => "named",
        "restore" => "restore",
        _ => return Err(bad("bad kind")),
    };
    let name = req.name.trim();
    if name.chars().count() > NAME_MAX || req.note.chars().count() > 1000 {
        return Err(bad("too long"));
    }
    if kind == "named" && name.is_empty() {
        return Err(bad("name required"));
    }
    if let (Some(vid), Some(at), Some(vv)) = (&req.id, req.at, &req.vv) {
        let id = offline_version(
            &state,
            &project,
            vid,
            at,
            vv,
            kind,
            name,
            req.note.trim(),
            me.as_deref(),
        )
        .await?;
        return Ok(Json(json!({ "id": id })));
    }
    if req.id.is_some() || req.at.is_some() || req.vv.is_some() {
        return Err(bad("id, at and vv go together"));
    }
    let id = new_version(
        state.db()?,
        &project,
        kind,
        name,
        req.note.trim(),
        me.as_deref(),
    )
    .await?;
    Ok(Json(json!({ "id": id })))
}

/// A version the page saved with no network, now that it's back: at the song
/// as it was then (its version vector), dated when it was saved. 409 "not
/// here yet" while the server hasn't got every edit it names (the page sends
/// them first and tries again); the same id again is the same version.
#[allow(clippy::too_many_arguments)]
async fn offline_version(
    state: &AppState,
    project: &str,
    vid: &str,
    at: f64,
    vv_hex: &str,
    kind: &str,
    name: &str,
    note: &str,
    me: Option<&str>,
) -> Result<String> {
    if !is_uuid(vid) {
        return Err(bad("bad id"));
    }
    let bytes = hex::decode(vv_hex).map_err(|_| bad("bad vv"))?;
    let vv = loro::VersionVector::decode(&bytes).map_err(|_| bad("bad vv"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0);
    // Not in the future, and no older than a month of being offline.
    let at = at.clamp(now - 30.0 * 86_400_000.0, now) / 1000.0;
    let db = state.db()?;
    let opened = common::history::open(db, state.store().ok(), project, "project", i64::MAX)
        .await
        .map_err(|e| {
            tracing::error!("offline version: {e}");
            ApiError(StatusCode::INTERNAL_SERVER_ERROR, "history")
        })?;
    if !opened.doc.oplog_vv().includes_vv(&vv) {
        return Err(ApiError(StatusCode::CONFLICT, "not here yet"));
    }
    let mut tx = db.begin().await?;
    sqlx::query("select pg_advisory_xact_lock(4243, hashtext($1))")
        .bind(project)
        .execute(&mut *tx)
        .await?;
    let made: Option<String> = sqlx::query_scalar(&format!(
        "insert into versions (id, project, seq, kind, label, note, created_by, authors, summary, vv, created_at)
         select $6::uuid, $1::uuid,
                coalesce(greatest((select max(seq) from update_log where project = $1::uuid and doc = 'project'),
                                  (select max(seq) from snapshots where project = $1::uuid and doc = 'project')), 0),
                $2, nullif($3, ''), nullif($4, ''), $5::uuid, array[$5::uuid],
                (select {DISPLAY} from users u where u.id = $5::uuid), $7, to_timestamp($8)
         on conflict (id) do nothing
         returning id::text"
    ))
    .bind(project)
    .bind(kind)
    .bind(name)
    .bind(note)
    .bind(me)
    .bind(vid)
    .bind(&bytes)
    .bind(at)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    match made {
        Some(id) => Ok(id),
        // Sent before and the answer got lost: it's there, if it's this project's.
        None => {
            let here: Option<String> = sqlx::query_scalar(
                "select id::text from versions where id = $1::uuid and project = $2::uuid",
            )
            .bind(vid)
            .bind(project)
            .fetch_optional(db)
            .await?;
            here.ok_or(ApiError(StatusCode::CONFLICT, "id taken"))
        }
    }
}

#[derive(Deserialize)]
pub struct VersionName {
    name: String,
}

/// Rename… on a version card: an auto version that gets a name counts as named, so it is kept for good (CD-74).
pub async fn rename_version(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, version)): Path<(String, String)>,
    Json(req): Json<VersionName>,
) -> Result<Json<Value>> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    if !is_uuid(&version) {
        return Err(bad("bad version"));
    }
    let name = req.name.trim();
    if name.is_empty() {
        return Err(bad("name required"));
    }
    if name.chars().count() > NAME_MAX {
        return Err(bad("too long"));
    }
    let n = sqlx::query(
        "update versions set label = $3, kind = case when kind = 'auto' then 'named' else kind end
         where project = $1::uuid and id = $2::uuid",
    )
    .bind(&project)
    .bind(&version)
    .bind(name)
    .execute(state.db()?)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such version"));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Delete Version…: one saved by mistake. A version a review was sent from stays, since reviewers listen to it
/// (the database holds it too: reviews_version_fkey).
pub async fn delete_version(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, version)): Path<(String, String)>,
) -> Result<Json<Value>> {
    let (_, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    if !is_uuid(&version) {
        return Err(bad("bad version"));
    }
    let db = state.db()?;
    let used: bool =
        sqlx::query_scalar("select exists(select 1 from reviews where version = $1::uuid)")
            .bind(&version)
            .fetch_one(db)
            .await?;
    if used {
        return Err(ApiError(StatusCode::CONFLICT, "a review uses this version"));
    }
    // The database refuses it too (reviews_version_fkey, checked at commit),
    // for a review inserted after the check above.
    let n = sqlx::query("delete from versions where project = $1::uuid and id = $2::uuid")
        .bind(&project)
        .bind(&version)
        .execute(db)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(d) if d.is_foreign_key_violation() => {
                ApiError(StatusCode::CONFLICT, "a review uses this version")
            }
            _ => e.into(),
        })?
        .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such version"));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Saves the project as it is now as a version (also Send for Review, reviews.rs).
pub(crate) async fn new_version(
    db: &PgPool,
    project: &str,
    kind: &str,
    name: &str,
    note: &str,
    me: Option<&str>,
) -> Result<String> {
    // The relay's packing takes the same lock (relay room.rs pack_to): a
    // version is either placed by it or sees the history it packed.
    let mut tx = db.begin().await?;
    sqlx::query("select pg_advisory_xact_lock(4243, hashtext($1))")
        .bind(project)
        .execute(&mut *tx)
        .await?;
    let id: String = sqlx::query_scalar(&format!(
        "with packed as (select seq, vv from snapshots where project = $1::uuid and doc = 'project'
                         order by seq desc limit 1),
              last as (select greatest((select max(seq) from update_log where project = $1::uuid and doc = 'project'),
                                       (select seq from packed)) as seq)
         insert into versions (project, seq, kind, label, note, created_by, authors, summary, vv)
         select $1::uuid, coalesce(last.seq, 0),
                $2, nullif($3, ''), nullif($4, ''), $5::uuid, array[$5::uuid],
                (select {DISPLAY} from users u where u.id = $5::uuid),
                -- Nothing after the packed snapshot: the version is exactly it.
                case when last.seq = (select seq from packed) then (select vv from packed) end
         from last
         returning id::text"
    ))
    .bind(project)
    .bind(kind)
    .bind(name)
    .bind(note)
    .bind(me)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// State-only snapshot of the project doc as it was at the version (CD-71):
/// the packed history (CD-58) plus the update rows after it, checked out at
/// the version's version vector, or (for a version not yet placed) the rows
/// up to its own. A newest snapshot that won't open falls back to the one
/// before it and its rows, as the relay does (common history.rs).
pub async fn version_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((project, version)): Path<(String, String)>,
) -> Result<Response> {
    access(&state, &headers, &project).await?;
    if !is_uuid(&version) {
        return Err(bad("bad version"));
    }
    snapshot_of(&state, &project, "project", Some(&version)).await
}

#[derive(Deserialize)]
pub struct SnapshotQuery {
    #[serde(default)]
    doc: Option<String>,
}

/// The song as it is now, or its comments with `?doc=comments`, for anyone
/// who can open the project: Import Tracks reads another project's tracks,
/// and a project made with Save as New Project reads the one it came from.
pub async fn current_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    axum::extract::Query(q): axum::extract::Query<SnapshotQuery>,
) -> Result<Response> {
    access(&state, &headers, &project).await?;
    let doc = match q.doc.as_deref() {
        None | Some("project") => "project",
        Some("comments") => "comments",
        _ => return Err(bad("bad doc")),
    };
    snapshot_of(&state, &project, doc, None).await
}

/// A doc's state as Loro bytes: at a version, or as it is now.
async fn snapshot_of(
    state: &AppState,
    project: &str,
    doc: &str,
    version: Option<&str>,
) -> Result<Response> {
    let db = state.db()?;
    // Packing (relay room.rs) holds this lock exclusively while it places
    // versions, records a snapshot and trims rows, so the version, the
    // snapshots and the rows after them are read as one consistent set. (A
    // pack waiting on it no longer holds up the room: it runs off the room.)
    let mut tx = db.begin().await?;
    sqlx::query("select pg_advisory_xact_lock_shared(4243, hashtext($1))")
        .bind(project)
        .execute(&mut *tx)
        .await?;
    let (upto, vv) = match version {
        Some(version) => {
            let row: Option<(i64, Option<Vec<u8>>)> = sqlx::query_as(
                "select seq, vv from versions where id = $1::uuid and project = $2::uuid",
            )
            .bind(version)
            .bind(project)
            .fetch_optional(&mut *tx)
            .await?;
            let (seq, vv) = row.ok_or(ApiError(StatusCode::NOT_FOUND, "no such version"))?;
            (if vv.is_some() { i64::MAX } else { seq }, vv)
        }
        None => (i64::MAX, None),
    };
    let opened = common::history::open(db, state.store().ok(), project, doc, upto)
        .await
        .map_err(|e| {
            tracing::error!("snapshot: {e}");
            ApiError(StatusCode::INTERNAL_SERVER_ERROR, "snapshot")
        })?;
    tx.commit().await?;
    let doc = opened.doc;
    let bytes = tokio::task::spawn_blocking(move || -> std::result::Result<Vec<u8>, String> {
        let at = match vv {
            Some(v) => {
                let v = loro::VersionVector::decode(&v).map_err(|e| e.to_string())?;
                Some(doc.vv_to_frontiers(&v))
            }
            None => None,
        };
        doc.export(loro::ExportMode::state_only(at.as_ref()))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "snapshot"))?
    .map_err(|e| {
        tracing::error!("snapshot: {e}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "snapshot")
    })?;
    // A version never changes; the song now does.
    let cache = if version.is_some() {
        "private, max-age=86400"
    } else {
        "no-store"
    };
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CACHE_CONTROL, cache),
        ],
        bytes,
    )
        .into_response())
}

/// Takes the restore lock for 30 s (CD-72). 409 names who holds it.
pub async fn lock_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Result<Response> {
    let (me, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    let db = state.db()?;
    let got: Option<String> = sqlx::query_scalar(
        "insert into restore_locks (project, \"user\", until) values ($1::uuid, $2::uuid, now() + interval '30 seconds')
         on conflict (project) do update set \"user\" = excluded.\"user\", until = excluded.until
           where restore_locks.until < now() or restore_locks.\"user\" = excluded.\"user\"
         returning \"user\"::text",
    )
    .bind(&project)
    .bind(me.as_deref())
    .fetch_optional(db)
    .await?;
    if got.is_some() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let by: String = sqlx::query_scalar(&format!(
        "select {DISPLAY} from restore_locks l join users u on u.id = l.\"user\" where l.project = $1::uuid"
    ))
    .bind(&project)
    .fetch_one(db)
    .await?;
    Ok((
        StatusCode::CONFLICT,
        Json(json!({ "error": "busy", "by": by })),
    )
        .into_response())
}

pub async fn unlock_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Result<StatusCode> {
    let (me, _) = access(&state, &headers, &project).await?;
    sqlx::query("delete from restore_locks where project = $1::uuid and \"user\" = $2::uuid")
        .bind(&project)
        .bind(me.as_deref())
        .execute(state.db()?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct PeersQuery {
    #[serde(default)]
    ids: String,
}

/// Who a song's peers belong to (CD-55: a peer is the first user who sent
/// it), for bringing a .togeda's edits into an online song
/// (web/src/arrange/songMerge.ts): only edits by the person's own peers can
/// go up from their account. `ids` are Loro peer ids as decimal u64, comma
/// separated (at most 200); peers nobody has sent yet are left out.
pub async fn peers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Query(q): Query<PeersQuery>,
) -> Result<Json<Value>> {
    let (me, role) = access(&state, &headers, &project).await?;
    if !role.edits() {
        return Err(forbidden("editors only"));
    }
    let ids: Vec<i64> = q
        .ids
        .split(',')
        .filter(|s| !s.is_empty())
        .take(200)
        .map(|s| s.trim().parse::<u64>().map(|v| v as i64))
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| bad("bad ids"))?;
    let rows: Vec<(i64, String, String)> = sqlx::query_as(&format!(
        "select p.peer, p.\"user\"::text, {DISPLAY} from peers p join users u on u.id = p.\"user\"
         where p.project = $1::uuid and p.peer = any($2)"
    ))
    .bind(&project)
    .bind(&ids)
    .fetch_all(state.db()?)
    .await?;
    let mut out = serde_json::Map::new();
    for (peer, user, name) in rows {
        out.insert(
            (peer as u64).to_string(),
            json!({ "mine": me.as_deref() == Some(user.as_str()), "name": name }),
        );
    }
    Ok(Json(json!({ "peers": out })))
}
