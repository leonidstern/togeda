//! Who is calling, and what they may do in a project (CD-87, CD-93). Shared
//! by the relay and the api.
//!
//! Production: the client sends its Supabase access token (in the relay's
//! `join` frame, or as `Authorization: Bearer` to the api), checked against
//! the project's JWKS. Dev (only when `SUPABASE_URL` is unset): a dev user
//! name (`?dev_user=` on the relay, `X-Dev-User` on the api) maps to a fixed
//! uuid, and a missing project row is created with that user as owner. Other
//! dev users join such auto-created "Dev project"s as editors; projects made
//! through the api keep real roles.

use std::time::{Duration, Instant};

use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{decode, decode_header, DecodingKey, Validation};
use serde::Deserialize;
use sqlx::PgPool;
use tokio::sync::{Mutex, RwLock};

pub enum Auth {
    Dev,
    // boxed: on macOS Jwks takes the enum past clippy's 200-byte large_enum_variant limit
    Jwt(Box<Jwks>),
}

/// Why `identify` failed: the caller's token (sign in again), or our side
/// (the database or the JWKS fetch), which a retry can get past. Mixing the
/// two showed a signed-in user "Sign in" during a database blip (Leo's Mac
/// test, 2026-10-28 17:50).
#[derive(Debug)]
pub enum AuthError {
    Token(String),
    Internal(String),
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthError::Token(e) => write!(f, "{e}"),
            AuthError::Internal(e) => write!(f, "internal: {e}"),
        }
    }
}

impl From<AuthError> for String {
    fn from(e: AuthError) -> String {
        e.to_string()
    }
}

fn internal(e: impl std::fmt::Display) -> AuthError {
    AuthError::Internal(e.to_string())
}

/// How long a fetched key set is trusted. A key Supabase removes (revoked)
/// stops verifying within this time even when tokens keep presenting its id.
const KEYS_MAX_AGE: Duration = Duration::from_secs(600);
/// A token with a key id we don't know refetches the set at most this often.
const KEYS_REFETCH: Duration = Duration::from_secs(60);
/// After a failed fetch, later requests fail at once for this long instead of
/// each waiting out its own timeout.
const KEYS_BACKOFF: Duration = Duration::from_secs(5);

pub struct Jwks {
    url: String,
    issuer: String,
    http: reqwest::Client,
    /// The key set and when it was fetched. Held only to read or replace it,
    /// never across the network.
    keys: RwLock<(JwkSet, Option<Instant>)>,
    /// One fetch at a time; holds when the last fetch failed.
    fetching: Mutex<Option<Instant>>,
}

impl Jwks {
    fn new(url: String, issuer: String) -> Jwks {
        Jwks {
            url,
            issuer,
            http: reqwest::Client::new(),
            keys: RwLock::new((JwkSet { keys: vec![] }, None)),
            fetching: Mutex::new(None),
        }
    }
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    email: Option<String>,
    /// Google puts the person's name here (`full_name` or `name`).
    #[serde(default)]
    user_metadata: Option<serde_json::Value>,
}

/// Role in a project, as stored in `members.role`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Owner,
    Editor,
    Commenter,
    Viewer,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        Some(match s {
            "owner" => Role::Owner,
            "editor" => Role::Editor,
            "commenter" => Role::Commenter,
            "viewer" => Role::Viewer,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Editor => "editor",
            Role::Commenter => "commenter",
            Role::Viewer => "viewer",
        }
    }

    /// Only editors and the owner write the project doc (CD-7).
    pub fn edits(self) -> bool {
        matches!(self, Role::Owner | Role::Editor)
    }

    /// Commenters and above write the comments doc (CD-7).
    pub fn comments(self) -> bool {
        self != Role::Viewer
    }

    /// Higher is more access.
    pub fn rank(self) -> u8 {
        match self {
            Role::Owner => 3,
            Role::Editor => 2,
            Role::Commenter => 1,
            Role::Viewer => 0,
        }
    }
}

/// SHA-256 of a share link token, as stored in `share_links.token_hash`
/// (and of a link code, in `code_hash`).
pub fn link_hash(token: &str) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    Sha256::digest(token.as_bytes()).to_vec()
}

const CODE_LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/// Letters in a link code: about 95 bits, as hard to guess as the tokens.
pub const CODE_LEN: usize = 16;

/// A link's short code (Leo 2026-10-29, prettier links): 16 letters and
/// digits from HMAC(secret, message), so it can be shown again without
/// storing it. Works wherever the older 32-letter token does.
pub fn link_code(secret: &str, message: &str) -> String {
    use hmac::{Hmac, Mac};
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(message.as_bytes());
    mac.finalize().into_bytes()[..CODE_LEN]
        .iter()
        .map(|b| CODE_LETTERS[*b as usize % CODE_LETTERS.len()] as char)
        .collect()
}

/// A link code's shape (not whether it works).
pub fn is_code(s: &str) -> bool {
    s.len() == CODE_LEN && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl Auth {
    pub fn from_env() -> Auth {
        match std::env::var("SUPABASE_URL") {
            Ok(url) if !url.is_empty() => {
                let url = url.trim_end_matches('/').to_string();
                Auth::Jwt(Box::new(Jwks::new(
                    format!("{url}/auth/v1/.well-known/jwks.json"),
                    format!("{url}/auth/v1"),
                )))
            }
            _ => {
                // Dev sign-in trusts a URL parameter: never on a deployed service.
                assert!(
                    std::env::var_os("RAILWAY_ENVIRONMENT_NAME").is_none(),
                    "SUPABASE_URL must be set on Railway"
                );
                tracing::warn!("SUPABASE_URL not set: dev sign-in with ?dev_user= is on");
                Auth::Dev
            }
        }
    }

    pub fn is_dev(&self) -> bool {
        matches!(self, Auth::Dev)
    }

    /// Returns the user's id (uuid as text). Creates the `users` row on first sight.
    pub async fn identify(
        &self,
        db: &PgPool,
        dev_user: Option<&str>,
        token: &str,
    ) -> Result<String, AuthError> {
        match self {
            Auth::Dev => {
                let name = dev_user.unwrap_or_default();
                if name.is_empty()
                    || name.len() > 32
                    || !name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                {
                    return Err(AuthError::Token(
                        "dev_user must be 1-32 of a-z, 0-9, -".into(),
                    ));
                }
                // Same uuid as db/seeds/dev.sql: md5('dev:' || name).
                let id: String = sqlx::query_scalar(
                    "insert into users (id, email, name)
                     values (md5('dev:' || $1)::uuid, $1 || '@dev.local', $1)
                     on conflict (id) do update set name = excluded.name
                     returning id::text",
                )
                .bind(name)
                .fetch_one(db)
                .await
                .map_err(internal)?;
                accept_invites(db, &id, &format!("{name}@dev.local"))
                    .await
                    .map_err(internal)?;
                Ok(id)
            }
            Auth::Jwt(jwks) => {
                let claims = jwks.verify(token).await?;
                let meta = claims.user_metadata.unwrap_or_default();
                let name = meta
                    .get("full_name")
                    .or_else(|| meta.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let email = claims.email.unwrap_or_default();
                let id: String = sqlx::query_scalar(
                    "insert into users (id, email, name) values ($1::uuid, $2, $3)
                     on conflict (id) do update set email = excluded.email,
                       name = case when users.name = '' then excluded.name else users.name end
                     returning id::text",
                )
                .bind(&claims.sub)
                .bind(&email)
                .bind(name)
                .fetch_one(db)
                .await
                .map_err(internal)?;
                accept_invites(db, &id, &email).await.map_err(internal)?;
                Ok(id)
            }
        }
    }

    /// Like `identify`, but a request with neither a token nor a dev user is
    /// a signed-out visitor (None), who may still view through a link.
    pub async fn identify_opt(
        &self,
        db: &PgPool,
        dev_user: Option<&str>,
        token: &str,
    ) -> Result<Option<String>, AuthError> {
        if token.is_empty() && dev_user.unwrap_or_default().is_empty() {
            return Ok(None);
        }
        self.identify(db, dev_user, token).await.map(Some)
    }

    /// The user's role in the project, or None (CD-87): the member role or
    /// the share link's role, whichever is higher. `user` is None for a
    /// signed-out visitor, who can only view, and only through a link.
    /// `link` is the link token from the URL, if any (CD-89). In dev mode a
    /// missing project is created with this user as owner, and others join
    /// as editors.
    pub async fn role(
        &self,
        db: &PgPool,
        project: &str,
        user: Option<&str>,
        link: Option<&str>,
    ) -> Result<Option<Role>, String> {
        let err = |e: sqlx::Error| e.to_string();
        let member = match user {
            Some(u) => self.member_role(db, project, u).await?,
            None => None,
        };
        let row: Option<(String, Vec<u8>, Option<Vec<u8>>)> = sqlx::query_as(
            "select l.mode::text, l.token_hash, l.code_hash from share_links l join projects p on p.id = l.project
             where l.project = $1::uuid and p.trashed_at is null and l.mode <> 'off'",
        )
        .bind(project)
        .fetch_optional(db)
        .await
        .map_err(err)?;
        let mut via_link = None;
        if let Some((mode, hash, code)) = row {
            let mode = match mode.as_str() {
                "edit" => Role::Editor,
                "comment" => Role::Commenter,
                _ => Role::Viewer,
            };
            // The link's token or its short code (prettier links).
            let token_ok = link
                .map(link_hash)
                .is_some_and(|h| h == hash || code.as_ref() == Some(&h));
            match user {
                // Comment and edit links need sign-in (CD-89, PUX-35).
                None if token_ok => via_link = Some(Role::Viewer),
                None => {}
                Some(u) if token_ok => {
                    sqlx::query(
                        "insert into link_users (project, \"user\") values ($1::uuid, $2::uuid)
                         on conflict do nothing",
                    )
                    .bind(project)
                    .bind(u)
                    .execute(db)
                    .await
                    .map_err(err)?;
                    via_link = Some(mode);
                }
                Some(u) => {
                    let seen: Option<i32> = sqlx::query_scalar(
                        "select 1 from link_users where project = $1::uuid and \"user\" = $2::uuid",
                    )
                    .bind(project)
                    .bind(u)
                    .fetch_optional(db)
                    .await
                    .map_err(err)?;
                    if seen.is_some() {
                        via_link = Some(mode);
                    }
                }
            }
        }
        Ok(match (member, via_link) {
            (Some(a), Some(b)) => Some(if a.rank() >= b.rank() { a } else { b }),
            (a, b) => a.or(b),
        })
    }

    async fn member_role(
        &self,
        db: &PgPool,
        project: &str,
        user: &str,
    ) -> Result<Option<Role>, String> {
        if self.is_dev() {
            sqlx::query(
                "insert into projects (id, owner, name) values ($1::uuid, $2::uuid, 'Dev project')
                 on conflict (id) do nothing",
            )
            .bind(project)
            .bind(user)
            .execute(db)
            .await
            .map_err(|e| e.to_string())?;
            let added = sqlx::query(
                "insert into members (project, \"user\", role)
                 select p.id, $2::uuid, case when p.owner = $2::uuid then 'owner' else 'editor' end::role
                 from projects p where p.id = $1::uuid and p.name = 'Dev project'
                 on conflict do nothing",
            )
            .bind(project)
            .bind(user)
            .execute(db)
            .await
            .map_err(|e| e.to_string())?;
            if added.rows_affected() > 0 {
                sqlx::query("select queue_proxies($1::uuid)")
                    .bind(project)
                    .execute(db)
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }
        let role: Option<String> = sqlx::query_scalar(
            "select m.role::text from members m join projects p on p.id = m.project
             where m.project = $1::uuid and m.\"user\" = $2::uuid and p.trashed_at is null",
        )
        .bind(project)
        .bind(user)
        .fetch_optional(db)
        .await
        .map_err(|e| e.to_string())?;
        Ok(role.as_deref().and_then(Role::parse))
    }
}

/// Turns open invites for this email into memberships (CD-88). Supabase
/// only issues tokens for confirmed emails (magic link, Google).
async fn accept_invites(db: &PgPool, user: &str, email: &str) -> Result<(), sqlx::Error> {
    if email.is_empty() {
        return Ok(());
    }
    // One transaction: if queueing a project's proxies fails, the invites come
    // back with it and the next sign-in tries them again.
    let mut tx = db.begin().await?;
    let joined: Vec<String> = sqlx::query_scalar(
        "with taken as (
           delete from invites where lower(email) = lower($2) returning project, role, expires_at
         )
         insert into members (project, \"user\", role)
         select project, $1::uuid, role from taken where expires_at > now()
         on conflict (project, \"user\") do nothing
         returning project::text",
    )
    .bind(user)
    .bind(email)
    .fetch_all(&mut *tx)
    .await?;
    // Another member opens these projects: their files get their proxies.
    for project in joined {
        sqlx::query("select queue_proxies($1::uuid)")
            .bind(&project)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

impl Jwks {
    async fn verify(&self, token: &str) -> Result<Claims, AuthError> {
        let bad = |e: String| AuthError::Token(e);
        let header = decode_header(token).map_err(|e| bad(format!("bad token: {e}")))?;
        let kid = header
            .kid
            .clone()
            .ok_or_else(|| bad("token has no kid".into()))?;
        // Keys past their age are refetched before any token is checked with
        // them; a failed fetch is an error, never a reason to trust them.
        if !self.fresh().await {
            self.refresh(KEYS_MAX_AGE)
                .await
                .map_err(AuthError::Internal)?;
        }
        let key = match self.find(&kid).await {
            Some(k) => k,
            None => {
                self.refresh(KEYS_REFETCH)
                    .await
                    .map_err(AuthError::Internal)?;
                self.find(&kid)
                    .await
                    .ok_or_else(|| bad("unknown signing key".into()))?
            }
        };
        let mut v = Validation::new(header.alg);
        v.set_audience(&["authenticated"]);
        v.set_issuer(&[&self.issuer]);
        decode::<Claims>(token, &key, &v)
            .map(|d| d.claims)
            .map_err(|e| bad(format!("bad token: {e}")))
    }

    async fn find(&self, kid: &str) -> Option<DecodingKey> {
        let keys = self.keys.read().await;
        keys.0
            .find(kid)
            .and_then(|jwk| DecodingKey::from_jwk(jwk).ok())
    }

    /// The cached set was fetched less than KEYS_MAX_AGE ago.
    async fn fresh(&self) -> bool {
        self.keys
            .read()
            .await
            .1
            .is_some_and(|t| t.elapsed() < KEYS_MAX_AGE)
    }

    /// Refetches the key set unless it was fetched less than `min_age` ago
    /// (a request that waited for another's fetch finds it done). The cache
    /// stays readable during the fetch: only one request fetches, under its
    /// own lock, and the cache lock is taken just to swap the result in.
    async fn refresh(&self, min_age: Duration) -> Result<(), String> {
        let mut last_failure = self.fetching.lock().await;
        if self
            .keys
            .read()
            .await
            .1
            .is_some_and(|t| t.elapsed() < min_age)
        {
            return Ok(());
        }
        if last_failure.is_some_and(|t| t.elapsed() < KEYS_BACKOFF) {
            return Err("jwks fetch failed a moment ago".into());
        }
        match self.fetch().await {
            Ok(set) => {
                *self.keys.write().await = (set, Some(Instant::now()));
                *last_failure = None;
                Ok(())
            }
            Err(e) => {
                *last_failure = Some(Instant::now());
                Err(e)
            }
        }
    }

    async fn fetch(&self) -> Result<JwkSet, String> {
        self.http
            .get(&self.url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("jwks fetch: {e}"))?
            .json()
            .await
            .map_err(|e| format!("jwks parse: {e}"))
    }
}

/// A project id must be a uuid (lowercase or uppercase hex with dashes).
pub fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{encode, EncodingKey, Header};

    #[test]
    fn link_codes_are_short_stable_and_secret() {
        let a = link_code("secret", "code:p:1");
        assert!(is_code(&a), "{a}");
        assert_eq!(a, link_code("secret", "code:p:1"));
        assert_ne!(a, link_code("secret", "code:p:2"));
        assert_ne!(a, link_code("other", "code:p:1"));
        assert!(!is_code("9f86d081884c7d659a2feaa0c55ad015"));
        assert!(!is_code("K7mQ2xP9vR4tW8n-"));
    }

    /// Serves a JWKS with one HMAC key ("secret") the way Supabase serves
    /// its signing keys, and checks tokens against it.
    #[tokio::test]
    async fn verifies_supabase_style_tokens_from_jwks() {
        let jwks = r#"{"keys":[{"kty":"oct","kid":"k1","alg":"HS256","k":"c2VjcmV0"}]}"#;
        let app = axum::Router::new().route(
            "/auth/v1/.well-known/jwks.json",
            axum::routing::get(move || async move { jwks }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let auth = Jwks::new(
            format!("{base}/auth/v1/.well-known/jwks.json"),
            format!("{base}/auth/v1"),
        );
        let exp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 600;
        let token = |iss: &str, kid: &str| {
            let mut h = Header::new(jsonwebtoken::Algorithm::HS256);
            h.kid = Some(kid.into());
            let claims = serde_json::json!({
                "sub": "6f1c3a52-6b1e-4c39-9d1f-6a0e2f0c9b11", "email": "leo@example.com",
                "aud": "authenticated", "iss": iss, "exp": exp,
                "user_metadata": { "full_name": "Leo" },
            });
            encode(&h, &claims, &EncodingKey::from_secret(b"secret")).unwrap()
        };
        let ok = auth.verify(&token(&auth.issuer, "k1")).await.unwrap();
        assert_eq!(ok.sub, "6f1c3a52-6b1e-4c39-9d1f-6a0e2f0c9b11");
        assert_eq!(ok.email.as_deref(), Some("leo@example.com"));
        assert!(auth
            .verify(&token("https://evil/auth/v1", "k1"))
            .await
            .is_err());
        assert!(auth.verify(&token(&auth.issuer, "k2")).await.is_err());
    }
}
