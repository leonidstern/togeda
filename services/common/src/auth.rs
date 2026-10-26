//! Who is calling, and what they may do in a project (CD-87, CD-93). Shared
//! by the relay and the api.
//!
//! Production: the client sends its Supabase access token (in the relay's
//! `join` frame, or as `Authorization: Bearer` to the api), checked against
//! the project's JWKS. Dev (only when `SUPABASE_URL` is unset): a dev user
//! name (`?dev_user=` on the relay, `X-Dev-User` on the api) maps to a fixed
//! uuid, and a missing project row is created with that user as owner.

use std::time::{Duration, Instant};

use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{decode, decode_header, DecodingKey, Validation};
use serde::Deserialize;
use sqlx::PgPool;
use tokio::sync::RwLock;

pub enum Auth {
    Dev,
    Jwt(Jwks),
}

pub struct Jwks {
    url: String,
    issuer: String,
    http: reqwest::Client,
    keys: RwLock<(JwkSet, Option<Instant>)>,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    email: Option<String>,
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

    /// Only editors and the owner write the project doc (CD-7).
    pub fn edits(self) -> bool {
        matches!(self, Role::Owner | Role::Editor)
    }
}

impl Auth {
    pub fn from_env() -> Auth {
        match std::env::var("SUPABASE_URL") {
            Ok(url) if !url.is_empty() => {
                let url = url.trim_end_matches('/').to_string();
                Auth::Jwt(Jwks {
                    issuer: format!("{url}/auth/v1"),
                    url: format!("{url}/auth/v1/.well-known/jwks.json"),
                    http: reqwest::Client::new(),
                    keys: RwLock::new((JwkSet { keys: vec![] }, None)),
                })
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
    ) -> Result<String, String> {
        match self {
            Auth::Dev => {
                let name = dev_user.unwrap_or_default();
                if name.is_empty()
                    || name.len() > 32
                    || !name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                {
                    return Err("dev_user must be 1-32 of a-z, 0-9, -".into());
                }
                // Same uuid as db/seeds/dev.sql: md5('dev:' || name).
                sqlx::query_scalar(
                    "insert into users (id, email, name)
                     values (md5('dev:' || $1)::uuid, $1 || '@dev.local', $1)
                     on conflict (id) do update set name = excluded.name
                     returning id::text",
                )
                .bind(name)
                .fetch_one(db)
                .await
                .map_err(|e| e.to_string())
            }
            Auth::Jwt(jwks) => {
                let claims = jwks.verify(token).await?;
                sqlx::query_scalar(
                    "insert into users (id, email) values ($1::uuid, $2)
                     on conflict (id) do update set email = excluded.email
                     returning id::text",
                )
                .bind(&claims.sub)
                .bind(claims.email.unwrap_or_default())
                .fetch_one(db)
                .await
                .map_err(|e| e.to_string())
            }
        }
    }

    /// The user's role in the project, or None (CD-87). In dev mode a missing
    /// project is created with this user as owner, and others join as editors.
    pub async fn role(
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
            sqlx::query(
                "insert into members (project, \"user\", role)
                 select p.id, $2::uuid, case when p.owner = $2::uuid then 'owner' else 'editor' end::role
                 from projects p where p.id = $1::uuid
                 on conflict do nothing",
            )
            .bind(project)
            .bind(user)
            .execute(db)
            .await
            .map_err(|e| e.to_string())?;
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

impl Jwks {
    async fn verify(&self, token: &str) -> Result<Claims, String> {
        let header = decode_header(token).map_err(|e| format!("bad token: {e}"))?;
        let kid = header.kid.clone().ok_or("token has no kid")?;
        let key = match self.find(&kid).await {
            Some(k) => k,
            None => {
                self.refresh().await?;
                self.find(&kid).await.ok_or("unknown signing key")?
            }
        };
        let mut v = Validation::new(header.alg);
        v.set_audience(&["authenticated"]);
        v.set_issuer(&[&self.issuer]);
        decode::<Claims>(token, &key, &v)
            .map(|d| d.claims)
            .map_err(|e| format!("bad token: {e}"))
    }

    async fn find(&self, kid: &str) -> Option<DecodingKey> {
        let keys = self.keys.read().await;
        keys.0
            .find(kid)
            .and_then(|jwk| DecodingKey::from_jwk(jwk).ok())
    }

    /// Refetches the key set, at most once a minute (key rotation).
    async fn refresh(&self) -> Result<(), String> {
        let mut keys = self.keys.write().await;
        if keys
            .1
            .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
        {
            return Ok(());
        }
        let set: JwkSet = self
            .http
            .get(&self.url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("jwks fetch: {e}"))?
            .json()
            .await
            .map_err(|e| format!("jwks parse: {e}"))?;
        *keys = (set, Some(Instant::now()));
        Ok(())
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
