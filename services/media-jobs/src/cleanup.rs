//! Storage cleanup (CD-95, CD-82; Leo 2026-10-28), once a day:
//!
//! - A project in the trash for over 30 days is deleted: its files under
//!   `doc/` and `fx/` on the edge, then its row, which every project table
//!   cascades from (history, versions, members, comments, links, refs).
//! - A blob no project has referenced for 30 days is deleted with its derived
//!   files. Refs are per project and trashed projects keep theirs, so a file
//!   another project uses always stays.
//! - Staged uploads that never verified are deleted once they expire (7 days),
//!   and any staged file older than 9 days (one written again after its job,
//!   or never completed), which the edge finds by listing `staging/`.
//! - Feedback context (what someone was doing when they sent feedback, issue
//!   #218) and its voice note are emptied 180 days after they came; the
//!   feedback itself stays.
//!
//! Every step re-checks its condition under a row lock and deletes the files
//! before committing, so a failed delete is retried the next day and a
//! restore or a new claim racing the pass is never lost.

use std::time::Duration;

use serde::Deserialize;

use crate::Jobs;

pub const TRASH_DAYS: i32 = 30;
pub const UNUSED_DAYS: i32 = 30;
const BATCH: i64 = 100;
const EVERY: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Default, PartialEq)]
pub struct Counts {
    pub projects: usize,
    pub blobs: usize,
    pub uploads: usize,
    /// Rounds of the edge's stale staging sweep (each up to 10,000 files).
    pub staging: usize,
    pub contexts: usize,
}

#[derive(Deserialize)]
struct More {
    more: bool,
    /// Where the stale staging sweep stopped; ask again from there.
    #[serde(default)]
    cursor: Option<String>,
}

impl Jobs {
    async fn edge_delete(&self, path: &str) -> Result<reqwest::Response, String> {
        self.edge_delete_from(path, None).await
    }

    async fn edge_delete_from(
        &self,
        path: &str,
        cursor: Option<&str>,
    ) -> Result<reqwest::Response, String> {
        let mut req = self
            .http
            .delete(self.url(path))
            .header("X-Internal-Key", &self.key);
        if let Some(c) = cursor {
            req = req.query(&[("cursor", c)]);
        }
        let r = req.send().await.map_err(|e| e.to_string())?;
        // Strict: the edge answers 204 even for files already gone, so a 404
        // means an edge without these routes, and nothing must be dropped.
        if !r.status().is_success() {
            return Err(format!("edge delete {path}: {}", r.status()));
        }
        Ok(r)
    }

    /// Runs the pass a few minutes after start, then once a day.
    pub async fn clean_daily(self) {
        tokio::time::sleep(Duration::from_secs(300)).await;
        loop {
            match self.clean().await {
                Ok(c) => tracing::info!(?c, "cleanup done"),
                Err(e) => tracing::error!("cleanup: {e}"),
            }
            tokio::time::sleep(EVERY).await;
        }
    }

    /// Every sweep runs even when another one failed (feedback retention must
    /// not wait on a project the edge keeps refusing); the failures are
    /// reported together, each named.
    pub async fn clean(&self) -> Result<Counts, String> {
        let mut errors = Vec::new();
        let mut counts = Counts::default();
        match self.purge_projects().await {
            Ok(n) => counts.projects = n,
            Err(e) => errors.push(format!("projects: {e}")),
        }
        match self.purge_blobs().await {
            Ok(n) => counts.blobs = n,
            Err(e) => errors.push(format!("blobs: {e}")),
        }
        match self.purge_uploads().await {
            Ok(n) => counts.uploads = n,
            Err(e) => errors.push(format!("uploads: {e}")),
        }
        match self.purge_stale_staging().await {
            Ok(n) => counts.staging = n,
            Err(e) => errors.push(format!("staging: {e}")),
        }
        match self.forget_contexts().await {
            Ok(n) => counts.contexts = n,
            Err(e) => errors.push(format!("feedback: {e}")),
        }
        if errors.is_empty() {
            Ok(counts)
        } else {
            Err(errors.join("; "))
        }
    }

    async fn forget_contexts(&self) -> Result<usize, String> {
        let r = sqlx::query(
            "update feedback set context = null, context_expires_at = null,
                    voice = null, voice_type = null, voice_secs = null, voice_wave = null
             where (context is not null or voice is not null) and context_expires_at < now()",
        )
        .execute(&self.db)
        .await
        .map_err(|e| e.to_string())?;
        Ok(r.rows_affected() as usize)
    }

    async fn purge_projects(&self) -> Result<usize, String> {
        let mut done = 0;
        loop {
            let ids: Vec<String> = sqlx::query_scalar(
                "select id::text from projects
                 where trashed_at < now() - make_interval(days => $1)
                 order by trashed_at limit $2",
            )
            .bind(TRASH_DAYS)
            .bind(BATCH)
            .fetch_all(&self.db)
            .await
            .map_err(|e| e.to_string())?;
            for id in &ids {
                let mut tx = self.db.begin().await.map_err(|e| e.to_string())?;
                // Locked until the files are gone: a restore waits, then finds no project.
                let still: Option<String> = sqlx::query_scalar(
                    "select id::text from projects
                     where id = $1::uuid and trashed_at < now() - make_interval(days => $2)
                     for update",
                )
                .bind(id)
                .bind(TRASH_DAYS)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                if still.is_none() {
                    continue;
                }
                loop {
                    let r = self.edge_delete(&format!("project/{id}")).await?;
                    // A body that cannot be read is not "done": the row is what
                    // the next pass finds the remaining files by.
                    let more = r
                        .json::<More>()
                        .await
                        .map_err(|e| format!("edge delete project/{id}: bad answer: {e}"))?
                        .more;
                    if !more {
                        break;
                    }
                }
                sqlx::query("delete from projects where id = $1::uuid")
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;
                tx.commit().await.map_err(|e| e.to_string())?;
                tracing::info!(project = %id, "trashed project deleted");
                done += 1;
            }
            if (ids.len() as i64) < BATCH {
                return Ok(done);
            }
        }
    }

    async fn purge_blobs(&self) -> Result<usize, String> {
        // Start (or stop) the clock on blobs that lost (or regained) every ref.
        sqlx::query(
            "update blobs b set unref_since = null where unref_since is not null
               and exists (select 1 from blob_refs r where r.hash = b.hash)",
        )
        .execute(&self.db)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            "update blobs b set unref_since = now() where unref_since is null
               and not exists (select 1 from blob_refs r where r.hash = b.hash)",
        )
        .execute(&self.db)
        .await
        .map_err(|e| e.to_string())?;

        let unused = "unref_since < now() - make_interval(days => $1)
             and not exists (select 1 from blob_refs r where r.hash = b.hash)
             and not exists (select 1 from reviews v where v.mix = b.hash or v.picture = b.hash)
             and not exists (select 1 from versions v where v.mix = b.hash)";
        let mut done = 0;
        loop {
            let hashes: Vec<String> = sqlx::query_scalar(&format!(
                "select encode(hash, 'hex') from blobs b where {unused} limit $2"
            ))
            .bind(UNUSED_DAYS)
            .bind(BATCH)
            .fetch_all(&self.db)
            .await
            .map_err(|e| e.to_string())?;
            for hash in &hashes {
                let mut tx = self.db.begin().await.map_err(|e| e.to_string())?;
                // Locks the row: a new claim of the same hash waits, then
                // starts a fresh blob and uploads it again.
                let still: Option<i32> = sqlx::query_scalar(&format!(
                    "select 1 from blobs b where hash = decode($2, 'hex') and {unused} for update"
                ))
                .bind(UNUSED_DAYS)
                .bind(hash)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                if still.is_none() {
                    continue;
                }
                for table in ["library_items", "uploads"] {
                    sqlx::query(&format!(
                        "delete from {table} where hash = decode($1, 'hex')"
                    ))
                    .bind(hash)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;
                }
                sqlx::query("delete from blobs where hash = decode($1, 'hex')")
                    .bind(hash)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;
                self.edge_delete(&format!("blob/{hash}")).await?;
                tx.commit().await.map_err(|e| e.to_string())?;
                done += 1;
            }
            if (hashes.len() as i64) < BATCH {
                return Ok(done);
            }
        }
    }

    async fn purge_stale_staging(&self) -> Result<usize, String> {
        // Bounded: a bucket with very many young staged files answers `more`
        // every round; the rest waits for tomorrow.
        // The edge hands back where it stopped; the next round continues there.
        let mut cursor: Option<String> = None;
        for round in 1..=20 {
            let r = self
                .edge_delete_from("staging-stale", cursor.as_deref())
                .await?;
            let more = r
                .json::<More>()
                .await
                .map_err(|e| format!("edge delete staging-stale: bad answer: {e}"))?;
            if !more.more {
                return Ok(round);
            }
            cursor = more.cursor;
        }
        Ok(20)
    }

    async fn purge_uploads(&self) -> Result<usize, String> {
        let mut done = 0;
        loop {
            let ids: Vec<String> = sqlx::query_scalar(
                "select id::text from uploads u
                 where state <> 'verified' and expires_at < now()
                   and not exists (select 1 from media_jobs j where j.upload = u.id)
                 limit $1",
            )
            .bind(BATCH)
            .fetch_all(&self.db)
            .await
            .map_err(|e| e.to_string())?;
            for id in &ids {
                self.edge_delete(&format!("staging/{id}")).await?;
                sqlx::query("delete from uploads where id = $1::uuid")
                    .bind(id)
                    .execute(&self.db)
                    .await
                    .map_err(|e| e.to_string())?;
                done += 1;
            }
            if (ids.len() as i64) < BATCH {
                return Ok(done);
            }
        }
    }
}

#[cfg(test)]
mod tests;
