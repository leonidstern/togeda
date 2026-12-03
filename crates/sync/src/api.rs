//! The api client (services/api): the calls the editor needs first, typed.
//!
//! Headers as web/src/account.ts `api()` sends them: `X-Daw` (the protocol
//! number; also the api's CSRF header), `Authorization: Bearer` or
//! `X-Dev-User`, and `X-Share-Link` for a project opened by link. A read is
//! retried with backoff on 5xx or no answer; a 401 with a token gets one
//! fresh token. 426 means the services are newer than this client.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::auth::Credentials;
use crate::consts::PROTOCOL;
use crate::{Error, Result};

#[derive(Clone)]
pub struct Api {
    base: String,
    http: reqwest::Client,
    creds: Credentials,
    /// Waits between retries of a GET (the page: 0.5, 1, 2, 4 s ±20 %).
    retries: Arc<Vec<Duration>>,
}

// ---------- types ----------

#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct TeamReviews {
    #[serde(default)]
    pub reviews: Vec<TeamReview>,
}

/// One review of `GET /v1/projects/{id}/reviews` (the parts the editor reads).
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct TeamReview {
    pub id: String,
    pub n: i64,
    pub label: Option<String>,
    /// The named version the review was made on (None for a project that only has its mix here).
    pub version: Option<String>,
    pub reviewers: Vec<TeamReviewer>,
    pub comments: Vec<TeamComment>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct TeamReviewer {
    pub id: String,
    pub name: String,
}

/// A comment of a review: a reviewer's (`reviewer` set) or the team's answer (`author` set). `at` and `until` are
/// seconds into the mix; `spot` is a pin on the picture's frame.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct TeamComment {
    pub id: String,
    pub parent: Option<String>,
    pub reviewer: Option<String>,
    pub author: Option<String>,
    pub at: Option<f64>,
    pub until: Option<f64>,
    pub body: String,
    pub internal: bool,
    pub spot: Option<Value>,
    pub voice: Option<Value>,
    pub done: bool,
    /// Seconds since the epoch.
    pub created: f64,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Me {
    pub id: String,
    pub email: String,
    pub name: String,
    /// May make projects (the waitlist lets them in).
    #[serde(default)]
    pub allowed: bool,
    #[serde(default)]
    pub admin: bool,
}

/// Which projects `GET /v1/projects` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectFilter {
    Mine,
    Shared,
    Trash,
}

impl ProjectFilter {
    fn as_str(self) -> &'static str {
        match self {
            ProjectFilter::Mine => "mine",
            ProjectFilter::Shared => "shared",
            ProjectFilter::Trash => "trash",
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    /// Milliseconds since the epoch.
    pub edited_at: i64,
    #[serde(default)]
    pub trashed_at: Option<i64>,
    pub role: String,
    pub owner: String,
    #[serde(default)]
    pub people: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// Empty unless the caller edits.
    #[serde(default)]
    pub email: String,
    pub role: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct LinkInfo {
    pub mode: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub role: String,
    /// The caller's user id (None for a link visitor).
    #[serde(default)]
    pub me: Option<String>,
    #[serde(default)]
    pub people: Vec<Person>,
    #[serde(default)]
    pub link: Option<LinkInfo>,
}

/// `POST /v1/projects`. A project made on this computer first (the Mac
/// window's offline start) brings its own `id` with `genesis: "client"`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct NewProject {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genesis: Option<String>,
    /// `"reviews"`: a review-only entry (needs `id` and genesis).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Created {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Version {
    pub id: String,
    /// "auto", "named" or "restore".
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub summary: String,
    /// Milliseconds since the epoch.
    pub at: i64,
    pub seq: i64,
    #[serde(default)]
    pub authors: Vec<String>,
    /// A review mix is attached.
    #[serde(default)]
    pub mix: bool,
}

/// `POST /v1/projects/{id}/versions`. A version saved with no network brings
/// its own `id`, when it was saved (`at`, ms) and the doc's version vector
/// (`vv`, hex) so a retry makes no second one; the three go together.
#[derive(Debug, Clone, Default, Serialize)]
pub struct NewVersion {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// "named" (the default) or "restore".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vv: Option<String>,
}

/// One file in `POST /v1/blobs/check`.
#[derive(Debug, Clone, Serialize)]
pub struct FileClaim {
    /// SHA-256, 64 lowercase hex.
    pub hash: String,
    pub size: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// "video", "voice" or "proxy"; audio when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// A quick copy's original (kind "proxy").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
}

impl FileClaim {
    pub fn audio(hash: impl Into<String>, size: i64) -> Self {
        FileClaim { hash: hash.into(), size, name: None, kind: None, of: None }
    }
}

/// What the api says to one claimed file.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum ClaimAnswer {
    /// A verified copy the caller may use.
    Have,
    /// Upload to the media edge with `upload` and `token`, then call `complete`.
    Upload {
        upload: String,
        /// The upload's own token: `complete` takes it as `X-Upload-Token`
        /// with no account (how the Mac app uploads).
        token: String,
        size: i64,
        multipart: bool,
        #[serde(rename = "partSize")]
        part_size: i64,
    },
    Refused { reason: String },
}

#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BlobStatus {
    /// "ready", "uploading", "pending", "invalid" or "failed".
    pub state: String,
    #[serde(default)]
    pub holder: Option<String>,
    #[serde(default)]
    pub holder_name: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub rate: Option<i64>,
    #[serde(default)]
    pub channels: Option<i64>,
    #[serde(default)]
    pub frames: Option<i64>,
    #[serde(default)]
    pub error: Option<String>,
    /// The quick copy's hash, when a proxy plays meanwhile.
    #[serde(default)]
    pub quick: Option<String>,
    #[serde(default)]
    pub size: Option<i64>,
}

/// One file of the caller's library (`GET /v1/library`): audio they brought into any of their projects, and the
/// project it first came in (while they can still open it).
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFile {
    pub hash: String,
    pub name: String,
    pub size: i64,
    #[serde(default)]
    pub seconds: Option<f64>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub project_name: Option<String>,
    /// When it came in (ms since 1970).
    pub added: f64,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct DownloadTokens {
    pub expires: u64,
    pub tokens: HashMap<String, String>,
}

/// One person's link of a review: `token` (and the short `code` the pretty address uses).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ReviewPerson {
    pub id: String,
    pub name: String,
    pub token: String,
    #[serde(default)]
    pub code: Option<String>,
}

/// The answer to `POST /v1/projects/{id}/reviews`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ReviewCreated {
    pub id: String,
    pub n: i64,
    #[serde(default)]
    pub version: Option<String>,
    pub reviewers: Vec<ReviewPerson>,
}

/// Which doc a snapshot is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotDoc {
    Project,
    Comments,
}

// ---------- client ----------

impl Api {
    pub fn new(base: impl Into<String>, creds: Credentials) -> Api {
        crate::tls::init();
        let http = reqwest::Client::builder()
            .user_agent(concat!("togeda-editor/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("http client");
        Api {
            base: base.into().trim_end_matches('/').to_string(),
            http,
            creds,
            retries: Arc::new([500, 1000, 2000, 4000].map(Duration::from_millis).to_vec()),
        }
    }

    /// No waiting between retries (tests).
    pub fn without_backoff(mut self) -> Api {
        self.retries = Arc::new(vec![Duration::ZERO; 4]);
        self
    }

    pub fn credentials(&self) -> &Credentials {
        &self.creds
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        bytes: Option<Vec<u8>>,
        project: Option<&str>,
        extra: &[(&str, String)],
    ) -> Result<reqwest::Response> {
        check(self.call_raw(method, path, body, bytes, project, extra).await?).await
    }

    /// `call` without turning an error status into an error.
    async fn call_raw(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        bytes: Option<Vec<u8>>,
        project: Option<&str>,
        extra: &[(&str, String)],
    ) -> Result<reqwest::Response> {
        let mut token = match (&self.creds.tokens, &self.creds.dev_user) {
            (Some(t), _) => Some(t.token().await?).filter(|t| !t.is_empty()),
            _ => None,
        };
        let get = method == Method::GET;
        let mut i = 0;
        let mut refreshed = false;
        loop {
            let last = !get || i == self.retries.len();
            let mut req = self
                .http
                .request(method.clone(), format!("{}{path}", self.base))
                .header("X-Daw", PROTOCOL.to_string());
            if let Some(t) = &token {
                req = req.bearer_auth(t);
            }
            if let Some(d) = &self.creds.dev_user {
                req = req.header("X-Dev-User", d);
            }
            if let (Some(l), Some(_)) = (&self.creds.link, project) {
                req = req.header("X-Share-Link", l);
            }
            for (k, v) in extra {
                req = req.header(*k, v);
            }
            if let Some(b) = &body {
                req = req.json(b);
            } else if let Some(b) = &bytes {
                req = req.header("Content-Type", "application/octet-stream").body(b.clone());
            }
            let res = match req.send().await {
                Ok(r) => Some(r),
                Err(e) if last => return Err(e.into()),
                Err(_) => None,
            };
            if let Some(r) = res {
                if r.status().as_u16() == 401 && token.is_some() && !refreshed {
                    refreshed = true;
                    if let Some(t) = self.creds.tokens.as_ref() {
                        if let Some(fresh) = t.refresh().await? {
                            token = Some(fresh);
                            continue;
                        }
                    }
                }
                if last || r.status().as_u16() < 500 {
                    return Ok(r);
                }
            }
            let wait = self.retries[i];
            i += 1;
            tokio::time::sleep(wait.mul_f64(0.8 + 0.4 * rand::random::<f64>())).await;
        }
    }

    /// Bytes in, the status and text out: a 409 is an answer here (docs.rs), other error statuses are errors.
    pub(crate) async fn call_bytes(&self, method: Method, path: &str, bytes: Vec<u8>, project: &str) -> Result<(u16, String)> {
        let r = self.call_raw(method, path, None, Some(bytes), Some(project), &[]).await?;
        let status = r.status().as_u16();
        let r = if status == 409 { r } else { check(r).await? };
        Ok((status, r.text().await?))
    }

    /// A GET's text (a 304 is `Error::Http` 304).
    pub(crate) async fn get_text(&self, path: &str, project: &str) -> Result<String> {
        let r = self.call(Method::GET, path, None, None, Some(project), &[]).await?;
        Ok(r.text().await?)
    }

    async fn json<T: serde::de::DeserializeOwned>(&self, method: Method, path: &str, body: Option<Value>, project: Option<&str>) -> Result<T> {
        let r = self.call(method, path, body, None, project, &[]).await?;
        let text = r.text().await?;
        serde_json::from_str(&text).map_err(|e| Error::Protocol(format!("{path}: {e}")))
    }

    async fn nothing(&self, method: Method, path: &str, body: Option<Value>, project: Option<&str>) -> Result<()> {
        self.call(method, path, body, None, project, &[]).await.map(|_| ())
    }

    // ----- account -----

    pub async fn me(&self) -> Result<Me> {
        self.json(Method::GET, "/v1/me", None, None).await
    }

    /// The caller's library, newest first (My Library in the browser).
    pub async fn library(&self) -> Result<Vec<LibraryFile>> {
        #[derive(Deserialize)]
        struct R {
            files: Vec<LibraryFile>,
        }
        let r: R = self.json(Method::GET, "/v1/library", None, None).await?;
        Ok(r.files)
    }

    // ----- projects -----

    pub async fn list_projects(&self, filter: ProjectFilter) -> Result<Vec<ProjectSummary>> {
        #[derive(Deserialize)]
        struct R {
            projects: Vec<ProjectSummary>,
        }
        let r: R = self.json(Method::GET, &format!("/v1/projects?filter={}", filter.as_str()), None, None).await?;
        Ok(r.projects)
    }

    pub async fn project(&self, id: &str) -> Result<ProjectInfo> {
        self.json(Method::GET, &format!("/v1/projects/{id}"), None, Some(id)).await
    }

    pub async fn create_project(&self, new: &NewProject) -> Result<Created> {
        self.json(Method::POST, "/v1/projects", Some(serde_json::to_value(new).unwrap()), None).await
    }

    /// The project link's mode: "off", "view" or "comment" (owner only; an old link's "edit" only lets people comment).
    pub async fn set_link_mode(&self, id: &str, mode: &str) -> Result<()> {
        self.nothing(Method::PUT, &format!("/v1/projects/{id}/link"), Some(serde_json::json!({ "mode": mode })), Some(id)).await
    }

    pub async fn rename_project(&self, id: &str, name: &str) -> Result<()> {
        self.nothing(Method::PATCH, &format!("/v1/projects/{id}"), Some(serde_json::json!({ "name": name })), Some(id)).await
    }

    /// Move to Trash (owner only); it is deleted for good after 30 days.
    pub async fn trash_project(&self, id: &str) -> Result<()> {
        self.nothing(Method::PATCH, &format!("/v1/projects/{id}"), Some(serde_json::json!({ "trashed": true })), Some(id)).await
    }

    /// Restore from Trash (410 when its 30 days are over).
    pub async fn restore_project(&self, id: &str) -> Result<()> {
        self.nothing(Method::PATCH, &format!("/v1/projects/{id}"), Some(serde_json::json!({ "trashed": false })), Some(id)).await
    }

    /// Delete Immediately, from Trash only.
    pub async fn delete_project(&self, id: &str) -> Result<()> {
        self.nothing(Method::PATCH, &format!("/v1/projects/{id}"), Some(serde_json::json!({ "deleted": true })), Some(id)).await
    }

    /// The doc as Loro bytes (a snapshot), for anyone who can open the project.
    pub async fn snapshot(&self, id: &str, doc: SnapshotDoc) -> Result<Vec<u8>> {
        let q = match doc {
            SnapshotDoc::Project => "",
            SnapshotDoc::Comments => "?doc=comments",
        };
        let r = self.call(Method::GET, &format!("/v1/projects/{id}/snapshot{q}"), None, None, Some(id), &[]).await?;
        Ok(r.bytes().await?.to_vec())
    }

    /// The project doc as it was at a version, as Loro bytes.
    pub async fn version_snapshot(&self, id: &str, version: &str) -> Result<Vec<u8>> {
        let r = self.call(Method::GET, &format!("/v1/projects/{id}/versions/{version}/snapshot"), None, None, Some(id), &[]).await?;
        Ok(r.bytes().await?.to_vec())
    }

    /// A snapshot imported into a fresh doc (read only use: a version, Import Tracks).
    pub async fn fetch_doc(&self, id: &str, doc: SnapshotDoc) -> Result<loro::LoroDoc> {
        let bytes = self.snapshot(id, doc).await?;
        let d = loro::LoroDoc::new();
        d.import(&bytes).map_err(|e| Error::Protocol(format!("snapshot: {e}")))?;
        Ok(d)
    }

    // ----- versions -----

    pub async fn versions(&self, id: &str) -> Result<Vec<Version>> {
        #[derive(Deserialize)]
        struct R {
            versions: Vec<Version>,
        }
        let r: R = self.json(Method::GET, &format!("/v1/projects/{id}/versions"), None, Some(id)).await?;
        Ok(r.versions)
    }

    /// Save Version. Returns the new version's id.
    pub async fn create_version(&self, id: &str, new: &NewVersion) -> Result<String> {
        #[derive(Deserialize)]
        struct R {
            id: String,
        }
        let r: R = self.json(Method::POST, &format!("/v1/projects/{id}/versions"), Some(serde_json::to_value(new).unwrap()), Some(id)).await?;
        Ok(r.id)
    }

    // ----- blobs -----

    /// Claims files: per hash `have` or an upload session.
    pub async fn blobs_check(&self, project: &str, files: &[FileClaim]) -> Result<HashMap<String, ClaimAnswer>> {
        #[derive(Deserialize)]
        struct R {
            files: HashMap<String, ClaimAnswer>,
        }
        let r: R = self
            .json(Method::POST, "/v1/blobs/check", Some(serde_json::json!({ "project": project, "files": files })), Some(project))
            .await?;
        Ok(r.files)
    }

    /// Upload claim, second half: the bytes are staged, queue verification.
    /// With `upload_token` (from `ClaimAnswer::Upload.token`) no sign-in is
    /// needed, as the Mac app's uploader does it.
    pub async fn blobs_complete(&self, hash: &str, upload: &str, upload_token: Option<&str>) -> Result<()> {
        let extra: Vec<(&str, String)> = upload_token.map(|t| ("X-Upload-Token", t.to_string())).into_iter().collect();
        self.call(Method::POST, &format!("/v1/blobs/{hash}/complete"), Some(serde_json::json!({ "upload": upload })), None, None, &extra)
            .await
            .map(|_| ())
    }

    /// State per hash as this project sees it.
    pub async fn blob_status(&self, project: &str, hashes: &[String]) -> Result<HashMap<String, BlobStatus>> {
        #[derive(Deserialize)]
        struct R {
            blobs: HashMap<String, BlobStatus>,
        }
        let r: R = self
            .json(Method::POST, "/v1/blobs/status", Some(serde_json::json!({ "project": project, "hashes": hashes })), Some(project))
            .await?;
        Ok(r.blobs)
    }

    /// One-hour download tokens for hashes verified in the project.
    pub async fn download_tokens(&self, project: &str, hashes: &[String]) -> Result<DownloadTokens> {
        self.json(Method::POST, "/v1/blobs/tokens", Some(serde_json::json!({ "project": project, "hashes": hashes })), Some(project)).await
    }

    /// Plug-in settings kept for the project, by hash (the raw bytes the api holds).
    pub async fn fx_state(&self, project: &str, hash: &str) -> Result<Vec<u8>> {
        let r = self.call(Method::GET, &format!("/v1/projects/{project}/fx-states/{hash}"), None, None, Some(project), &[]).await?;
        Ok(r.bytes().await?.to_vec())
    }

    /// Keeps a plug-in's settings for the project under their SHA-256 (editors; the same hash is always the same bytes,
    /// so sending it again is harmless).
    pub async fn put_fx_state(&self, project: &str, hash: &str, bytes: Vec<u8>) -> Result<()> {
        self.call(Method::PUT, &format!("/v1/projects/{project}/fx-states/{hash}"), None, Some(bytes), Some(project), &[]).await.map(|_| ())
    }

    /// Stop Sharing (owner only): the api drops the members, invites, link users and the link, turns reviewers off and
    /// trashes the project, or with `delete` has the next cleanup delete it.
    pub async fn stop_sharing(&self, id: &str, delete: bool) -> Result<()> {
        self.nothing(Method::POST, &format!("/v1/projects/{id}/stop-sharing"), Some(serde_json::json!({ "delete": delete })), Some(id)).await
    }

    // ----- reviews (services/api/src/reviews.rs, links.rs) -----

    /// Send for Review: `POST /v1/projects/{id}/reviews` (`body` as reviews.rs `NewReview`). For a project that is not
    /// review-only the api saves a named version too and puts the mix on it.
    pub async fn create_review(&self, project: &str, body: &Value) -> Result<ReviewCreated> {
        self.json(Method::POST, &format!("/v1/projects/{project}/reviews"), Some(body.clone()), Some(project)).await
    }

    /// The review's cover picture (a JPEG or PNG, at most 1 MB).
    pub async fn put_review_cover(&self, project: &str, review: &str, bytes: Vec<u8>) -> Result<()> {
        self.call(Method::PUT, &format!("/v1/projects/{project}/reviews/{review}/cover"), None, Some(bytes), Some(project), &[]).await.map(|_| ())
    }

    /// `GET /v1/projects/{id}/reviews`: the project's reviews (newest first, at most 50) with their people and every
    /// comment, as people who can comment see them (replies.ts `reviewsReply`; no emails or links unless an editor).
    pub async fn reviews(&self, project: &str) -> Result<Vec<TeamReview>> {
        let r: TeamReviews = self.json(Method::GET, &format!("/v1/projects/{project}/reviews"), None, Some(project)).await?;
        Ok(r.reviews)
    }

    /// `POST /v1/projects/{id}/reviews/{review}/comments`: the team's answer to a reviewer's comment (`parent` is that
    /// comment's id). `internal` keeps it from the reviewers.
    pub async fn reply_to_review(&self, project: &str, review: &str, parent: &str, body: &str) -> Result<String> {
        let v: Value = self.json(Method::POST, &format!("/v1/projects/{project}/reviews/{review}/comments"), Some(serde_json::json!({ "parent": parent, "body": body })), Some(project)).await?;
        Ok(v.get("id").and_then(Value::as_str).unwrap_or_default().to_string())
    }

    /// `PUT /v1/projects/{id}/versions/{v}/mix`: a named version's mix (B4).
    pub async fn put_version_mix(&self, project: &str, version: &str, body: &Value) -> Result<()> {
        self.nothing(Method::PUT, &format!("/v1/projects/{project}/versions/{version}/mix"), Some(body.clone()), Some(project)).await
    }

    /// `GET /v1/projects/{id}/mix[?version=]`: the newest mix of a review or a named version, or that version's (B4);
    /// None when there is none.
    pub async fn mix(&self, project: &str, version: Option<&str>) -> Result<Option<Value>> {
        #[derive(Deserialize)]
        struct R {
            mix: Option<Value>,
        }
        let q = version.map(|v| format!("?version={v}")).unwrap_or_default();
        let r: R = self.json(Method::GET, &format!("/v1/projects/{project}/mix{q}"), None, Some(project)).await?;
        Ok(r.mix.filter(|m| !m.is_null()))
    }

    /// Any call by path, for what the typed ones don't cover yet (the outbox sends through this).
    pub async fn raw(&self, method: &str, path: &str, body: Option<Value>, bytes: Option<Vec<u8>>, project: Option<&str>) -> Result<()> {
        let m = Method::from_bytes(method.as_bytes()).map_err(|_| Error::Protocol(format!("method {method}")))?;
        self.call(m, path, body, bytes, project, &[]).await.map(|_| ())
    }
}

/// Turns an error status into `Error::Http` (its `error` field as the message).
async fn check(r: reqwest::Response) -> Result<reqwest::Response> {
    let status = r.status().as_u16();
    if r.status().is_success() {
        return Ok(r);
    }
    if status == 426 {
        return Err(Error::NeedReload);
    }
    let text = r.text().await.unwrap_or_default();
    let message = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str().map(String::from)))
        .unwrap_or_else(|| format!("HTTP {status}"));
    Err(Error::Http { status, message })
}
