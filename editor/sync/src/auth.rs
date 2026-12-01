//! Who is calling. The page signs in with Supabase (Google) and sends the
//! access token as `Authorization: Bearer` on the api and in the relay's join
//! frame; the local stack (no `SUPABASE_URL`) takes a dev name instead
//! (`X-Dev-User` on the api, `?dev_user=` on the relay). A share link adds
//! `X-Share-Link` / `?link=`. The editor's sign-in sheet (Apple's, as the
//! window has today) supplies a `TokenSource`; this crate never runs OAuth.

use std::sync::Arc;

use async_trait::async_trait;

use crate::Result;

#[async_trait]
pub trait TokenSource: Send + Sync {
    /// The current access token, fresh enough to use now.
    async fn token(&self) -> Result<String>;
    /// A new token after the api said 401 (None: this source can't refresh).
    async fn refresh(&self) -> Result<Option<String>> {
        Ok(None)
    }
}

/// A fixed token (tests, examples, `TOGEDA_TOKEN`).
pub struct StaticToken(pub String);

#[async_trait]
impl TokenSource for StaticToken {
    async fn token(&self) -> Result<String> {
        Ok(self.0.clone())
    }
}

#[derive(Clone, Default)]
pub struct Credentials {
    /// Dev sign-in, only against a stack without `SUPABASE_URL`.
    pub dev_user: Option<String>,
    pub tokens: Option<Arc<dyn TokenSource>>,
    /// Share link code or token for the project (CD-89).
    pub link: Option<String>,
}

impl Credentials {
    pub fn dev(user: impl Into<String>) -> Self {
        Credentials { dev_user: Some(user.into()), ..Default::default() }
    }
    pub fn bearer(token: impl Into<String>) -> Self {
        Credentials { tokens: Some(Arc::new(StaticToken(token.into()))), ..Default::default() }
    }
    pub fn with_tokens(tokens: Arc<dyn TokenSource>) -> Self {
        Credentials { tokens: Some(tokens), ..Default::default() }
    }
    pub fn with_link(mut self, link: impl Into<String>) -> Self {
        self.link = Some(link.into());
        self
    }

    /// The token for the relay's join frame: empty with a dev user (the relay
    /// then reads `dev_user`), empty for a signed-out link visitor.
    pub async fn join_token(&self) -> Result<String> {
        match (&self.tokens, &self.dev_user) {
            (_, Some(_)) => Ok(String::new()),
            (Some(t), None) => t.token().await,
            (None, None) => Ok(String::new()),
        }
    }
}
