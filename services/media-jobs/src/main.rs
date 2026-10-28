//! Media jobs (CD-79): verify uploaded audio, then build peaks and Opus
//! proxies with the native engine build (`daw-media`, engine/tools).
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
//! (kind `voice`) a WebM, Ogg or MP4 check, and none either.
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

mod cleanup;

#[derive(Clone)]
struct Jobs {
    db: PgPool,
    http: reqwest::Client,
    edge: String,
    key: String,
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
    /// The blob's kind: `audio`, `video` or `voice`.
    kind: String,
}

#[derive(Deserialize)]
struct Probe {
    format: Option<String>,
    rate: Option<i32>,
    channels: Option<i32>,
    frames: Option<i64>,
    error: Option<String>,
}

/// How a job ended. `Retry` leaves it queued for another attempt.
enum Outcome {
    Ready(Option<Probe>),
    Invalid(String),
    Failed(String),
    Retry(String),
}

impl Jobs {
    async fn claim(&self) -> Result<Option<Job>, sqlx::Error> {
        let row: Option<(String, String, String, i64, i32, bool, String)> = sqlx::query_as(
            "with next as (
               select upload from media_jobs
               where locked_until is null or locked_until < now()
               order by created_at limit 1 for update skip locked)
             update media_jobs j set attempts = j.attempts + 1,
                    locked_until = now() + interval '15 minutes'
             from next, uploads u, blobs b
             where j.upload = next.upload and u.id = j.upload and b.hash = u.hash
             returning u.id::text, encode(u.hash, 'hex'), u.project::text, u.size,
                       j.attempts, b.state = 'ready', b.kind",
        )
        .fetch_optional(&self.db)
        .await?;
        Ok(
            row.map(|(upload, hash, project, size, attempts, ready, kind)| Job {
                upload,
                hash,
                project,
                size,
                attempts,
                ready,
                kind,
            }),
        )
    }

    fn url(&self, path: &str) -> String {
        format!("{}/internal/{path}", self.edge)
    }

    /// Streams the staged upload to `path`; returns (bytes, sha256 hex).
    async fn fetch(&self, job: &Job, path: &Path) -> Result<Option<(i64, String)>, String> {
        let mut res = self
            .http
            .get(self.url(&format!("staging/{}", job.upload)))
            .header("X-Internal-Key", &self.key)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !res.status().is_success() {
            return Err(format!("edge answered {}", res.status()));
        }
        let mut file = tokio::fs::File::create(path)
            .await
            .map_err(|e| e.to_string())?;
        let mut sha = Sha256::new();
        let mut size = 0i64;
        while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
            size += chunk.len() as i64;
            if size > job.size {
                break; // more bytes than claimed: no need to read the rest
            }
            sha.update(&chunk);
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        }
        file.flush().await.map_err(|e| e.to_string())?;
        Ok(Some((size, hex::encode(sha.finalize()))))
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

    async fn run(&self, job: &Job) -> Outcome {
        let dir = self.tmp.join(&job.upload);
        let _ = tokio::fs::create_dir_all(&dir).await;
        let outcome = self.verify(job, &dir).await;
        let _ = tokio::fs::remove_dir_all(&dir).await;
        outcome
    }

    async fn verify(&self, job: &Job, dir: &Path) -> Outcome {
        let original = dir.join("original");
        match self.fetch(job, &original).await {
            Err(e) => return Outcome::Retry(e),
            Ok(None) => return Outcome::Failed("upload missing".into()),
            Ok(Some((size, hash))) => {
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
            }
        }
        // Someone already verified these bytes: possession is proven, and
        // peaks and proxy exist.
        let probe = if job.ready {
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
                return Outcome::Invalid(what.into());
            }
            None
        } else {
            let (peaks, proxy) = (dir.join("peaks-v1"), dir.join("opus-v1"));
            let out = tokio::process::Command::new(&self.tool)
                .arg("derive")
                .arg(&original)
                .arg(&peaks)
                .arg(&proxy)
                .output()
                .await;
            let out = match out {
                Ok(o) => o,
                Err(e) => return Outcome::Retry(format!("{}: {e}", self.tool)),
            };
            let probe: Option<Probe> = serde_json::from_slice(&out.stdout).ok();
            match (out.status.code(), probe) {
                (Some(0), Some(p)) => {
                    for (name, path) in [("peaks-v1", &peaks), ("opus-v1", &proxy)] {
                        let bytes = match tokio::fs::read(path).await {
                            Ok(b) => b,
                            Err(e) => return Outcome::Retry(e.to_string()),
                        };
                        if bytes.len() > MAX_DERIVED {
                            tracing::warn!(hash = %job.hash, name, size = bytes.len(), "derived file too large, not stored");
                            continue;
                        }
                        let path = format!("derived/{}/{name}", job.hash);
                        if let Err(e) = self.edge(reqwest::Method::PUT, &path, Some(bytes)).await {
                            return Outcome::Retry(e);
                        }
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
        let promote = format!("promote/{}/{}", job.upload, job.hash);
        if let Err(e) = self.edge(reqwest::Method::POST, &promote, None).await {
            return Outcome::Retry(e);
        }
        let _ = self
            .edge(
                reqwest::Method::DELETE,
                &format!("staging/{}", job.upload),
                None,
            )
            .await;
        Outcome::Ready(probe)
    }

    async fn finish(&self, job: &Job, outcome: Outcome) -> Result<(), sqlx::Error> {
        let mut tx = self.db.begin().await?;
        let (state, error) = match &outcome {
            Outcome::Ready(probe) => {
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
        let note = serde_json::json!({ "hash": job.hash, "state": state, "error": error });
        sqlx::query("select pg_notify('blob_state', $1)")
            .bind(note.to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        tracing::info!(hash = %job.hash, upload = %job.upload, state, error = error.as_deref().unwrap_or(""), "job done");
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
    let jobs = Jobs {
        db,
        http: reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()
            .expect("http client"),
        edge: common::env("MEDIA_EDGE_URL")
            .trim_end_matches('/')
            .to_string(),
        key: common::tokens::internal_key(&common::env("MEDIA_TOKEN_SECRET")),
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
