//! Media jobs (CD-79): verify uploaded audio, then build peaks and Opus
//! proxies with the native engine build (`daw-media`, engine/tools).
//!
//! The Opus proxy only helps other computers load fast, so an upload gets
//! one only when a project that has the file is shared (another member or a
//! share link, `project_shared` in db/migrations/0017); otherwise its peaks
//! only (Leo 2026-10-29). Sharing a project queues `proxy_jobs` for its files
//! without one (`queue_proxies`), and a proxy job reads the original back
//! through the media edge to make it. Until then everyone loads originals.
//!
//! The api queues a row in `media_jobs` when an upload completes and wakes
//! us with `NOTIFY media_jobs`. Each job: stream `staging/<upload>` from the
//! media edge to a temp file while hashing it; refuse it if the bytes do not
//! match the claimed hash; probe and derive with `daw-media`; store peaks and
//! proxy; copy the original to its content key if that key is empty; delete
//! the staged copy; mark the blob ready and the project's ref verified; and
//! `NOTIFY blob_state`, which the relay turns into `blob` frames (CD-79).
//! A picture copy (blob kind `video`, video design B) gets the same hash
//! check and an MP4 check, and no peaks or proxy; a comment's voice note
//! (kind `voice`) a WebM, Ogg or MP4 check, and none either; a quick copy
//! a Mac made (kind `proxy`, cloud upload pick 5) must decode as opus-v1
//! (`daw-media check-proxy`), and plays for its original in its project
//! only (`client_proxies`).
//! Storage is reached only through the media edge's internal routes.
//! cleanup.rs deletes trashed projects and unused files once a day.

use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::postgres::{PgListener, PgPoolOptions};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// A derived file larger than this is not stored: the edge takes at most
/// 100 MB per request. Only proxies of files over about 80 minutes hit it;
/// those clips play from the original.
const MAX_DERIVED: usize = 95_000_000;
const MAX_ATTEMPTS: i32 = 5;
/// A `daw-media` run that takes longer is killed and the job retried, so one
/// stuck file can't hold up the queue. Under the 15 minutes a claim is held.
const TOOL_TIMEOUT: Duration = Duration::from_secs(600);
/// An edge answer that stalls this long between reads is given up on.
const EDGE_READ_TIMEOUT: Duration = Duration::from_secs(60);
/// The longest one edge request may take in all, a large upload included;
/// under the 15 minutes a claim is held.
const EDGE_REQUEST_TIMEOUT: Duration = Duration::from_secs(840);

mod cleanup;
#[cfg(test)]
mod proxy_tests;

#[derive(Clone)]
struct Jobs {
    db: PgPool,
    http: reqwest::Client,
    edge: String,
    key: String,
    /// MEDIA_TOKEN_SECRET: a proxy job reads the original like a browser does.
    secret: String,
    tool: String,
    tmp: PathBuf,
}

struct Job {
    upload: String,
    hash: String,
    project: String,
    size: i64,
    attempts: i32,
    ready: bool,
    /// What the upload says the file is: `audio`, `video` or `voice`.
    kind: String,
    /// The blob's kind: what the first upload that checked out said.
    stored: String,
    /// A quick copy's original (kind `proxy`, cloud upload pick 5).
    quick_of: Option<String>,
}

/// A proxy to make for a file whose peaks are already stored.
struct ProxyJob {
    hash: String,
    attempts: i32,
    /// Made meanwhile, by an upload of the file into a shared project.
    made: bool,
}

/// Some project that has blob `b` can be opened by someone else.
const SHARED: &str = "exists (select 1 from blob_refs r join projects p on p.id = r.project
   where r.hash = b.hash and p.trashed_at is null and project_shared(r.project))";

#[derive(Deserialize)]
struct Probe {
    format: Option<String>,
    rate: Option<i32>,
    channels: Option<i32>,
    frames: Option<i64>,
    error: Option<String>,
}

/// Runs a `daw-media` command to the end, or kills it (and reaps it) when it
/// has run past TOOL_TIMEOUT; that reads as an I/O error, which the callers
/// already send down the retry path.
async fn run_tool(cmd: &mut tokio::process::Command) -> std::io::Result<std::process::Output> {
    match tokio::time::timeout(TOOL_TIMEOUT, cmd.kill_on_drop(true).output()).await {
        Ok(out) => out,
        Err(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("still running after {} s", TOOL_TIMEOUT.as_secs()),
        )),
    }
}

/// How a job ended. `Retry` leaves it queued for another attempt.
enum Outcome {
    /// The probe (a new audio file), and whether its proxy was made.
    Ready(Option<Probe>, bool),
    Invalid(String),
    Failed(String),
    Retry(String),
}

impl Jobs {
    async fn claim(&self) -> Result<Option<Job>, sqlx::Error> {
        #[allow(clippy::type_complexity)]
        let row: Option<(
            String,
            String,
            String,
            i64,
            i32,
            bool,
            String,
            String,
            Option<String>,
        )> = sqlx::query_as(
            "with next as (
               select upload from media_jobs
               where locked_until is null or locked_until < now()
               order by created_at limit 1 for update skip locked)
             update media_jobs j set attempts = j.attempts + 1,
                    locked_until = now() + interval '15 minutes'
             from next, uploads u, blobs b
             where j.upload = next.upload and u.id = j.upload and b.hash = u.hash
             returning u.id::text, encode(u.hash, 'hex'), u.project::text, u.size,
                       j.attempts, b.state = 'ready', coalesce(u.kind, b.kind), b.kind,
                       encode(u.quick_of, 'hex')",
        )
        .fetch_optional(&self.db)
        .await?;
        Ok(row.map(
            |(upload, hash, project, size, attempts, ready, kind, stored, quick_of)| Job {
                upload,
                hash,
                project,
                size,
                attempts,
                ready,
                kind,
                stored,
                quick_of,
            },
        ))
    }

    fn url(&self, path: &str) -> String {
        format!("{}/internal/{path}", self.edge)
    }

    /// Streams the staged upload to `path`; returns (bytes, sha256 hex,
    /// ETag). The ETag names the bytes read: promote
    /// copies only while staging still holds that ETag (the edge refuses a
    /// second write, and this catches one racing it).
    async fn fetch(&self, job: &Job, path: &Path) -> Result<Option<(i64, String, String)>, String> {
        let req = self
            .http
            .get(self.url(&format!("staging/{}", job.upload)))
            .header("X-Internal-Key", &self.key);
        Ok(self
            .save(req, path, job.size)
            .await?
            .map(|(size, hash, etag)| (size, hash, etag.unwrap_or_default())))
    }

    /// Streams a stored original to `path`, with a download token as the
    /// browser gets one (CD-83).
    async fn fetch_original(
        &self,
        hash: &str,
        path: &Path,
    ) -> Result<Option<(i64, String)>, String> {
        let token = common::tokens::download(&self.secret, hash, common::tokens::now() + 3600);
        let req = self
            .http
            .get(format!("{}/{hash}", self.edge))
            .header("X-Media-Token", token);
        Ok(self
            .save(req, path, common::media::MAX_FILE_BYTES)
            .await?
            .map(|(size, hash, _)| (size, hash)))
    }

    /// Writes a download to `path` while hashing it, stopping past `max`
    /// bytes; None when the edge has no such file. Also the answer's ETag.
    async fn save(
        &self,
        req: reqwest::RequestBuilder,
        path: &Path,
        max: i64,
    ) -> Result<Option<(i64, String, Option<String>)>, String> {
        let mut res = req.send().await.map_err(|e| e.to_string())?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !res.status().is_success() {
            return Err(format!("edge answered {}", res.status()));
        }
        let etag = res
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let mut file = tokio::fs::File::create(path)
            .await
            .map_err(|e| e.to_string())?;
        let mut sha = Sha256::new();
        let mut size = 0i64;
        while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
            size += chunk.len() as i64;
            if size > max {
                break; // more bytes than claimed: no need to read the rest
            }
            sha.update(&chunk);
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        }
        file.flush().await.map_err(|e| e.to_string())?;
        Ok(Some((size, hex::encode(sha.finalize()), etag)))
    }

    /// Whether a project that has this file is shared, so it gets a proxy now.
    async fn shared(&self, hash: &str) -> Result<bool, sqlx::Error> {
        let sql = format!("select {SHARED} from blobs b where b.hash = decode($1, 'hex')");
        let shared: Option<bool> = sqlx::query_scalar(&sql)
            .bind(hash)
            .fetch_optional(&self.db)
            .await?;
        Ok(shared.unwrap_or(false))
    }

    /// Runs `daw-media derive`, with "-" for an output it shouldn't make.
    async fn derive(
        &self,
        original: &Path,
        peaks: Option<&Path>,
        proxy: Option<&Path>,
    ) -> std::io::Result<std::process::Output> {
        let none = Path::new("-");
        run_tool(
            tokio::process::Command::new(&self.tool)
                .arg("derive")
                .arg(original)
                .arg(peaks.unwrap_or(none))
                .arg(proxy.unwrap_or(none)),
        )
        .await
    }

    /// Stores a derived file, unless it is too large for the edge.
    async fn store(&self, hash: &str, name: &str, path: &Path) -> Result<(), String> {
        let bytes = tokio::fs::read(path).await.map_err(|e| e.to_string())?;
        if bytes.len() > MAX_DERIVED {
            tracing::warn!(
                hash,
                name,
                size = bytes.len(),
                "derived file too large, not stored"
            );
            return Ok(());
        }
        self.edge(
            reqwest::Method::PUT,
            &format!("derived/{hash}/{name}"),
            Some(bytes),
        )
        .await
    }

    async fn edge(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(), String> {
        let mut req = self
            .http
            .request(method, self.url(path))
            .header("X-Internal-Key", &self.key);
        if let Some(b) = body {
            req = req.body(b);
        }
        let res = req.send().await.map_err(|e| e.to_string())?;
        if res.status().is_success() {
            Ok(())
        } else {
            Err(format!("edge {path}: {}", res.status()))
        }
    }

    /// Err(None) when staging no longer holds the bytes that were hashed (412).
    async fn promote(&self, path: &str) -> Result<(), Option<String>> {
        let res = self
            .http
            .post(self.url(path))
            .header("X-Internal-Key", &self.key)
            .send()
            .await
            .map_err(|e| Some(e.to_string()))?;
        match res.status() {
            s if s.is_success() => Ok(()),
            reqwest::StatusCode::PRECONDITION_FAILED => Err(None),
            s => Err(Some(format!("edge {path}: {s}"))),
        }
    }

    async fn run(&self, job: &Job) -> Outcome {
        let dir = self.tmp.join(&job.upload);
        let _ = tokio::fs::create_dir_all(&dir).await;
        let outcome = self.verify(job, &dir).await;
        let _ = tokio::fs::remove_dir_all(&dir).await;
        outcome
    }

    async fn verify(&self, job: &Job, dir: &Path) -> Outcome {
        let original = dir.join("original");
        let etag = match self.fetch(job, &original).await {
            Err(e) => return Outcome::Retry(e),
            Ok(None) => return Outcome::Failed("upload missing".into()),
            Ok(Some((size, hash, etag))) => {
                if size != job.size || hash != job.hash {
                    let _ = self
                        .edge(
                            reqwest::Method::DELETE,
                            &format!("staging/{}", job.upload),
                            None,
                        )
                        .await;
                    return Outcome::Failed("bytes do not match the hash".into());
                }
                // R2's ETags are hex, with "-<parts>" for a multipart file.
                // An edge from before 2026-11-09 sends none (only while a
                // deploy is half done: services go before the edge).
                if !etag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    return Outcome::Retry("the edge sent a strange ETag".into());
                }
                etag
            }
        };
        // Someone already verified these bytes: possession is proven, and
        // the peaks exist (the proxy too, or finish queues it if needed).
        let mut made = false;
        if job.ready && job.kind != job.stored {
            return Outcome::Failed(format!("already stored as {}", job.stored));
        }
        let probe = if job.ready {
            None
        } else if job.kind == "proxy" {
            // A quick copy a Mac made (opus-v1): it must decode, and it gets
            // no peaks or proxy of its own.
            let out = match run_tool(
                tokio::process::Command::new(&self.tool)
                    .arg("check-proxy")
                    .arg(&original),
            )
            .await
            {
                Ok(o) => o,
                Err(e) => return Outcome::Retry(format!("{}: {e}", self.tool)),
            };
            if out.status.code() != Some(0) {
                let _ = self
                    .edge(
                        reqwest::Method::DELETE,
                        &format!("staging/{}", job.upload),
                        None,
                    )
                    .await;
                return Outcome::Failed("not a quick copy".into());
            }
            None
        } else if job.kind != "audio" {
            // A picture copy is an MP4 (ISO media starts with its ftyp box);
            // a voice note is WebM (EBML), Ogg or MP4, as browsers record.
            let mut head = [0u8; 8];
            let read = match tokio::fs::File::open(&original).await {
                Ok(mut f) => f.read_exact(&mut head).await.is_ok(),
                Err(e) => return Outcome::Retry(e.to_string()),
            };
            let mp4 = read && &head[4..8] == b"ftyp";
            let (fits, what) = if job.kind == "voice" {
                let other =
                    read && (head[..4] == [0x1a, 0x45, 0xdf, 0xa3] || &head[..4] == b"OggS");
                (mp4 || other, "not a voice recording")
            } else {
                (mp4, "not an MP4 video")
            };
            if !fits {
                let _ = self
                    .edge(
                        reqwest::Method::DELETE,
                        &format!("staging/{}", job.upload),
                        None,
                    )
                    .await;
                // Only this upload's claim was wrong: the same bytes may still
                // come as what they are (a claim mustn't block a file for all).
                return Outcome::Failed(what.into());
            }
            None
        } else {
            let (peaks, proxy) = (dir.join("peaks-v1"), dir.join("opus-v1"));
            let with_proxy = match self.shared(&job.hash).await {
                Ok(s) => s,
                Err(e) => return Outcome::Retry(e.to_string()),
            };
            let out = self
                .derive(
                    &original,
                    Some(&peaks),
                    with_proxy.then_some(proxy.as_path()),
                )
                .await;
            let out = match out {
                Ok(o) => o,
                Err(e) => return Outcome::Retry(format!("{}: {e}", self.tool)),
            };
            let probe: Option<Probe> = serde_json::from_slice(&out.stdout).ok();
            match (out.status.code(), probe) {
                (Some(0), Some(p)) => {
                    if let Err(e) = self.store(&job.hash, "peaks-v1", &peaks).await {
                        return Outcome::Retry(e);
                    }
                    if with_proxy {
                        if let Err(e) = self.store(&job.hash, "opus-v1", &proxy).await {
                            return Outcome::Retry(e);
                        }
                        made = true;
                    }
                    Some(p)
                }
                (Some(2), Some(p)) => {
                    let _ = self
                        .edge(
                            reqwest::Method::DELETE,
                            &format!("staging/{}", job.upload),
                            None,
                        )
                        .await;
                    return Outcome::Invalid(p.error.unwrap_or_else(|| "unreadable".into()));
                }
                _ => {
                    return Outcome::Retry(format!(
                        "daw-media failed: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    ))
                }
            }
        };
        let promote = if etag.is_empty() {
            format!("promote/{}/{}", job.upload, job.hash)
        } else {
            format!("promote/{}/{}?etag={etag}", job.upload, job.hash)
        };
        match self.promote(&promote).await {
            Ok(()) => {}
            Err(Some(e)) => return Outcome::Retry(e),
            Err(None) => {
                // Written again after it was hashed: never trust either copy.
                let _ = self
                    .edge(
                        reqwest::Method::DELETE,
                        &format!("staging/{}", job.upload),
                        None,
                    )
                    .await;
                return Outcome::Failed("the upload changed while it was checked".into());
            }
        }
        // Staging stays until `finish` has committed: a retry after a failed
        // commit promotes from it again (the content key is written once).
        Outcome::Ready(probe, made)
    }

    async fn finish(&self, job: &Job, outcome: Outcome) -> Result<(), sqlx::Error> {
        let mut tx = self.db.begin().await?;
        let (state, error) = match &outcome {
            Outcome::Ready(probe, made) => {
                // The first upload that checks out says what the file is.
                sqlx::query("update blobs set kind = $2 where hash = decode($1, 'hex') and state <> 'ready'")
                    .bind(&job.hash)
                    .bind(&job.kind)
                    .execute(&mut *tx)
                    .await?;
                if *made {
                    sqlx::query("update blobs set proxy = true where hash = decode($1, 'hex')")
                        .bind(&job.hash)
                        .execute(&mut *tx)
                        .await?;
                }
                if let Some(p) = probe {
                    sqlx::query(
                        "update blobs set format = $2, rate = $3, channels = $4, frames = $5
                         where hash = decode($1, 'hex')",
                    )
                    .bind(&job.hash)
                    .bind(&p.format)
                    .bind(p.rate)
                    .bind(p.channels)
                    .bind(p.frames)
                    .execute(&mut *tx)
                    .await?;
                }
                sqlx::query(
                    "update blob_refs set state = 'verified'
                     where project = $1::uuid and hash = decode($2, 'hex')",
                )
                .bind(&job.project)
                .bind(&job.hash)
                .execute(&mut *tx)
                .await?;
                // A quick copy plays for its original in this project only.
                if let (Some(of), "proxy") = (&job.quick_of, job.kind.as_str()) {
                    sqlx::query(
                        "insert into client_proxies (project, hash, proxy)
                         values ($1::uuid, decode($2, 'hex'), decode($3, 'hex'))
                         on conflict (project, hash) do update set proxy = excluded.proxy",
                    )
                    .bind(&job.project)
                    .bind(of)
                    .bind(&job.hash)
                    .execute(&mut *tx)
                    .await?;
                }
                ("ready", None)
            }
            Outcome::Invalid(e) => ("invalid", Some(e.clone())),
            Outcome::Failed(e) => ("failed", Some(e.clone())),
            Outcome::Retry(e) => {
                if job.attempts < MAX_ATTEMPTS {
                    tracing::warn!(upload = %job.upload, attempt = job.attempts, "will retry: {e}");
                    // Back off a minute per attempt.
                    sqlx::query(
                        "update media_jobs set locked_until = now() + make_interval(mins => $2)
                         where upload = $1::uuid",
                    )
                    .bind(&job.upload)
                    .bind(job.attempts)
                    .execute(&mut *tx)
                    .await?;
                    return tx.commit().await;
                }
                ("failed", Some(e.clone()))
            }
        };
        // A ready blob stays ready when a later upload of it fails.
        sqlx::query(
            "update blobs set state = case when state = 'ready' then state else $2::blob_state end,
                    error = case when $2 = 'ready' then null else $3 end, updated_at = now()
             where hash = decode($1, 'hex')",
        )
        .bind(&job.hash)
        .bind(state)
        .bind(&error)
        .execute(&mut *tx)
        .await?;
        sqlx::query("update uploads set state = $2 where id = $1::uuid")
            .bind(&job.upload)
            .bind(if state == "ready" {
                "verified"
            } else {
                "failed"
            })
            .execute(&mut *tx)
            .await?;
        sqlx::query("delete from media_jobs where upload = $1::uuid")
            .bind(&job.upload)
            .execute(&mut *tx)
            .await?;
        // A ready file of a shared project still without its proxy (shared
        // meanwhile, or these bytes came first to a solo project) gets one
        // next; one that never became ready needs none.
        sqlx::query(&format!(
            "insert into proxy_jobs (hash)
             select b.hash from blobs b
             where b.hash = decode($1, 'hex') and b.kind = 'audio' and b.state = 'ready'
               and not b.proxy and {SHARED}
             on conflict do nothing"
        ))
        .bind(&job.hash)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "delete from proxy_jobs j using blobs b
             where j.hash = b.hash and b.hash = decode($1, 'hex') and b.state in ('invalid', 'failed')",
        )
        .bind(&job.hash)
        .execute(&mut *tx)
        .await?;
        let note = serde_json::json!({ "hash": job.hash, "state": state, "error": error });
        sqlx::query("select pg_notify('blob_state', $1)")
            .bind(note.to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        if matches!(outcome, Outcome::Ready(..)) {
            // Best effort: the stale-staging sweep takes what this misses.
            let _ = self
                .edge(
                    reqwest::Method::DELETE,
                    &format!("staging/{}", job.upload),
                    None,
                )
                .await;
        }
        tracing::info!(hash = %job.hash, upload = %job.upload, state, error = error.as_deref().unwrap_or(""), "job done");
        Ok(())
    }

    /// The next proxy to make, for a file that is ready.
    async fn claim_proxy(&self) -> Result<Option<ProxyJob>, sqlx::Error> {
        let row: Option<(String, i32, bool)> = sqlx::query_as(
            "with next as (
               select j.hash from proxy_jobs j join blobs b on b.hash = j.hash
               where b.state = 'ready' and (j.locked_until is null or j.locked_until < now())
               order by j.created_at limit 1 for update of j skip locked)
             update proxy_jobs j set attempts = j.attempts + 1,
                    locked_until = now() + interval '15 minutes'
             from next, blobs b
             where j.hash = next.hash and b.hash = j.hash
             returning encode(j.hash, 'hex'), j.attempts, b.proxy",
        )
        .fetch_optional(&self.db)
        .await?;
        Ok(row.map(|(hash, attempts, made)| ProxyJob {
            hash,
            attempts,
            made,
        }))
    }

    /// Reads the original back through the edge and stores its proxy.
    /// Err(true) to try again later, Err(false) to give up.
    async fn make_proxy(&self, job: &ProxyJob) -> Result<(), (bool, String)> {
        if job.made {
            return Ok(());
        }
        let dir = self.tmp.join(format!("proxy-{}", job.hash));
        let _ = tokio::fs::create_dir_all(&dir).await;
        let result = async {
            let (original, proxy) = (dir.join("original"), dir.join("opus-v1"));
            match self.fetch_original(&job.hash, &original).await {
                Err(e) => return Err((true, e)),
                Ok(None) => return Err((false, "original missing".into())),
                Ok(Some((_, hash))) if hash != job.hash => {
                    return Err((false, "stored bytes do not match the hash".into()))
                }
                Ok(Some(_)) => {}
            }
            let out = self
                .derive(&original, None, Some(&proxy))
                .await
                .map_err(|e| (true, format!("{}: {e}", self.tool)))?;
            match out.status.code() {
                Some(0) => self
                    .store(&job.hash, "opus-v1", &proxy)
                    .await
                    .map_err(|e| (true, e)),
                Some(2) => Err((
                    false,
                    String::from_utf8_lossy(&out.stdout).trim().to_string(),
                )),
                _ => Err((
                    true,
                    format!(
                        "daw-media failed: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    ),
                )),
            }
        }
        .await;
        let _ = tokio::fs::remove_dir_all(&dir).await;
        result
    }

    async fn finish_proxy(
        &self,
        job: &ProxyJob,
        result: Result<(), (bool, String)>,
    ) -> Result<(), sqlx::Error> {
        match result {
            Ok(()) => {
                sqlx::query("update blobs set proxy = true where hash = decode($1, 'hex')")
                    .bind(&job.hash)
                    .execute(&self.db)
                    .await?;
                tracing::info!(hash = %job.hash, "proxy done");
            }
            Err((true, e)) if job.attempts < MAX_ATTEMPTS => {
                tracing::warn!(hash = %job.hash, attempt = job.attempts, "proxy will retry: {e}");
                // Back off a minute per attempt.
                sqlx::query(
                    "update proxy_jobs set locked_until = now() + make_interval(mins => $2)
                     where hash = decode($1, 'hex')",
                )
                .bind(&job.hash)
                .bind(job.attempts)
                .execute(&self.db)
                .await?;
                return Ok(());
            }
            // Without a proxy everyone loads the original; sharing again queues another try.
            Err((_, e)) => tracing::error!(hash = %job.hash, "proxy failed: {e}"),
        }
        sqlx::query("delete from proxy_jobs where hash = decode($1, 'hex')")
            .bind(&job.hash)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    /// Works through the queue; sleeps until NOTIFY media_jobs or 10 s.
    async fn work(self) {
        let mut listener = loop {
            match PgListener::connect_with(&self.db).await {
                Ok(mut l) => match l.listen("media_jobs").await {
                    Ok(()) => break l,
                    Err(e) => tracing::error!("listen: {e}"),
                },
                Err(e) => tracing::error!("listener: {e}"),
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        };
        loop {
            match self.claim().await {
                Ok(Some(job)) => {
                    let outcome = self.run(&job).await;
                    if let Err(e) = self.finish(&job, outcome).await {
                        tracing::error!(upload = %job.upload, "finish: {e}");
                    }
                    continue;
                }
                Ok(None) => {}
                Err(e) => tracing::error!("claim: {e}"),
            }
            // Uploads first: people wait on those.
            match self.claim_proxy().await {
                Ok(Some(job)) => {
                    let result = self.make_proxy(&job).await;
                    if let Err(e) = self.finish_proxy(&job, result).await {
                        tracing::error!(hash = %job.hash, "finish proxy: {e}");
                    }
                    continue;
                }
                Ok(None) => {}
                Err(e) => tracing::error!("claim proxy: {e}"),
            }
            let _ = tokio::time::timeout(Duration::from_secs(10), listener.recv()).await;
        }
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    common::init_tracing();
    let db = PgPoolOptions::new()
        .max_connections(4)
        .acquire_timeout(Duration::from_secs(5))
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("set search_path = daw")
                    .execute(&mut *conn)
                    .await?;
                Ok(())
            })
        })
        .connect(&common::env("DATABASE_URL"))
        .await
        .expect("connect to DATABASE_URL");
    let secret = common::env("MEDIA_TOKEN_SECRET");
    let jobs = Jobs {
        db,
        http: reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            // Not connect alone: an edge that accepts and then goes quiet
            // must not hold the worker (or the lock cleanup holds) for good.
            .read_timeout(EDGE_READ_TIMEOUT)
            .timeout(EDGE_REQUEST_TIMEOUT)
            .build()
            .expect("http client"),
        edge: common::env("MEDIA_EDGE_URL")
            .trim_end_matches('/')
            .to_string(),
        key: common::tokens::internal_key(&secret),
        secret,
        tool: std::env::var("DAW_MEDIA").unwrap_or_else(|_| "daw-media".into()),
        tmp: std::env::temp_dir().join("media-jobs"),
    };
    tokio::spawn(jobs.clone().clean_daily());
    tokio::spawn(jobs.work());
    let app = Router::new().route(
        "/healthz",
        get(|| async { Json(common::Health::ok("media-jobs")) }),
    );
    common::serve(app, 8082).await
}
