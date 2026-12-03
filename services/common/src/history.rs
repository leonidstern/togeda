//! Opening a doc's saved history (CD-58): the newest packed snapshot in the
//! bucket plus the update rows after it. Packing keeps one generation
//! behind, as Ardour keeps a .bak of its session file (perf check
//! 2026-10-29, option 15): the previous snapshot and every row after it stay
//! until the next pack has been checked. So when the newest snapshot won't
//! open, the previous one plus its rows still give the whole doc, and the
//! fallback is logged loudly. Used by the api: its docs (docs.rs), version
//! previews and packing (`pack`).

use loro::{ExportMode, LoroDoc, VersionVector};
use sqlx::PgPool;

use crate::store::{doc_path, Store};

/// CD-58: a doc's history is packed into the bucket once this many update
/// rows are past its newest snapshot (the api's default; tests ask sooner).
pub const PACK_ROWS: i64 = 1000;
/// The largest snapshot the media edge takes in one upload (edge index.ts
/// PROJECT_FILE_MAX). A bigger history stays in update_log.
const PACK_MAX_BYTES: usize = 95 << 20;
/// CD-74: auto versions older than this thin to the last one per day.
const THIN_AFTER_DAYS: i32 = 30;

pub struct Opened {
    pub doc: LoroDoc,
    /// The snapshot the doc was opened from (0: none): the one the next
    /// pack keeps as the previous generation.
    pub base: i64,
    /// The newest snapshot's seq at or below the `upto` asked for (0: none).
    /// Differs from `base` after a fallback.
    pub newest: i64,
    /// The last update row read (0: none).
    pub last_row: i64,
    pub rows: usize,
}

impl Opened {
    pub fn fell_back(&self) -> bool {
        self.base != self.newest
    }
}

/// The doc from its newest snapshot at or below `upto` and the rows after it
/// up to `upto` (a snapshot past `upto` already holds edits after it, so it
/// is never the base); when that snapshot won't open, from the one before (or
/// from the rows alone, if none were trimmed yet). Any base but the project's
/// newest snapshot is used only when the rows right after it are all still
/// there; with none that gives the doc as of `upto`, it is an error.
pub async fn open(
    db: &PgPool,
    store: Option<&Store>,
    project: &str,
    doc: &str,
    upto: i64,
) -> Result<Opened, String> {
    let err = |e: sqlx::Error| e.to_string();
    let snaps: Vec<(i64, String)> = sqlx::query_as(
        "select seq, object_key from snapshots where project = $1::uuid and doc = $2::doc_kind
         and seq <= $3 order by seq desc limit 2",
    )
    .bind(project)
    .bind(doc)
    .bind(upto)
    .fetch_all(db)
    .await
    .map_err(err)?;
    let newest = snaps.first().map_or(0, |(s, _)| *s);
    // The newest of all: a base below it (a fallback, or `upto` before it)
    // must have every row after it.
    let top: i64 = sqlx::query_scalar(
        "select coalesce(max(seq), 0) from snapshots where project = $1::uuid and doc = $2::doc_kind",
    )
    .bind(project)
    .bind(doc)
    .fetch_one(db)
    .await
    .map_err(err)?;
    let mut tries: Vec<Option<(i64, String)>> = snaps.into_iter().map(Some).collect();
    tries.push(None);
    let mut failed: Vec<String> = Vec::new();
    for (i, snap) in tries.into_iter().enumerate() {
        let base = snap.as_ref().map_or(0, |(s, _)| *s);
        let what = snap
            .as_ref()
            .map_or("the update rows alone".to_string(), |(_, k)| k.clone());
        let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
            "select seq, bytes from update_log where project = $1::uuid and doc = $2::doc_kind
             and seq > $3 and seq <= $4 order by seq",
        )
        .bind(project)
        .bind(doc)
        .bind(base)
        .bind(upto)
        .fetch_all(db)
        .await
        .map_err(err)?;
        if base != top {
            let complete = match rows.first() {
                Some((s, _)) => *s == base + 1,
                None => upto <= base,
            };
            if !complete {
                failed.push(format!("{what}: the updates after it are gone"));
                continue;
            }
        }
        let last_row = rows.last().map_or(0, |(s, _)| *s);
        let n = rows.len();
        match import(store, snap.as_ref(), rows).await {
            Ok(d) => {
                if i > 0 {
                    tracing::error!(
                        project,
                        doc,
                        newest,
                        base,
                        "FELL BACK: the newest packed history won't open ({}); opened from {what} and {n} update rows",
                        failed.join("; ")
                    );
                }
                return Ok(Opened {
                    doc: d,
                    base,
                    newest,
                    last_row,
                    rows: n,
                });
            }
            Err(e) => {
                tracing::error!(
                    project,
                    doc,
                    seq = base,
                    "packed history {what} won't open: {e}"
                );
                failed.push(format!("{what}: {e}"));
            }
        }
    }
    Err(format!("history won't open ({})", failed.join("; ")))
}

async fn import(
    store: Option<&Store>,
    snap: Option<&(i64, String)>,
    rows: Vec<(i64, Vec<u8>)>,
) -> Result<LoroDoc, String> {
    let packed = match snap {
        Some((_, key)) => Some(
            store
                .ok_or("history is packed but MEDIA_EDGE_URL is not set")?
                .get(key)
                .await?
                .ok_or_else(|| format!("{key} is missing"))?,
        ),
        None => None,
    };
    tokio::task::spawn_blocking(move || {
        let doc = LoroDoc::new();
        if let Some(p) = packed {
            let st = doc.import(&p).map_err(|e| e.to_string())?;
            warn_unresolved(&st);
        }
        let blobs: Vec<Vec<u8>> = rows.into_iter().map(|(_, b)| b).collect();
        if !blobs.is_empty() {
            // One batch: a row may wait for one that comes later in it.
            let st = doc.import_batch(&blobs).map_err(|e| e.to_string())?;
            warn_unresolved(&st);
        }
        Ok(doc)
    })
    .await
    .map_err(|e| format!("import stopped: {e}"))?
}

/// Loro answers `Ok` for an update whose dependencies it doesn't have and
/// keeps it waiting: its edits aren't in the doc, so the history that left
/// it waiting isn't the whole history.
fn unresolved(st: &loro::ImportStatus) -> Result<(), String> {
    match &st.pending {
        Some(p) if !p.is_empty() => Err(format!(
            "some updates wait for edits that aren't in the history ({p:?})"
        )),
        _ => Ok(()),
    }
}

/// The project still opens without the waiting edits (Leo 2026-11-28, "do
/// recs": one lost edit beats a project nobody can open); the gap is logged.
fn warn_unresolved(st: &loro::ImportStatus) {
    if let Err(e) = unresolved(st) {
        tracing::warn!("history opened without some edits: {e}");
    }
}

/// A newly packed snapshot opens in a fresh doc and holds every edit in
/// `want`: checked before it replaces anything (Ardour writes the new
/// session file and checks it before the old one goes).
pub fn check(bytes: &[u8], want: &VersionVector) -> Result<(), String> {
    let doc = LoroDoc::new();
    doc.import(bytes).map_err(|e| format!("won't open: {e}"))?;
    if !doc.oplog_vv().includes_vv(want) {
        return Err("opens without some of the edits".into());
    }
    Ok(())
}

/// CD-58: packs a doc (`project` or `comments`) with its full history into the
/// bucket. Exports, uploads, reads back and opens the snapshot in a fresh doc
/// before recording it (Ardour's write-then-check). Then the rows up to the
/// previous good snapshot and anything older go; that snapshot and the rows
/// after it stay until the next pack succeeds. Versions that only know their
/// update row get their version vector first (`place_versions`). Returns the
/// new snapshot's seq, or None when there was nothing new to pack.
///
/// Writers (api docs.rs) and version reads take the project's advisory lock
/// (4243); the pack records under it, and does nothing when another pack
/// recorded a newer snapshot since it opened the history.
pub async fn pack(
    db: &PgPool,
    store: &Store,
    project: &str,
    doc: &str,
) -> Result<Option<i64>, String> {
    let opened = open(db, Some(store), project, doc, i64::MAX).await?;
    let seq = opened.last_row.max(opened.newest);
    // Nothing new, unless the newest snapshot wouldn't open.
    if seq == opened.base && opened.base == opened.newest {
        return Ok(None);
    }
    let key = doc_path(project, doc, seq);
    let vv = opened.doc.oplog_vv();
    let loaded = opened.doc;
    let bytes = tokio::task::spawn_blocking(move || loaded.export(ExportMode::Snapshot))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if bytes.len() > PACK_MAX_BYTES {
        return Err(format!(
            "history is {} MB, over the upload limit",
            bytes.len() >> 20
        ));
    }
    store.put(&key, bytes.clone()).await?;
    let stored = store
        .get(&key)
        .await?
        .ok_or("the stored snapshot is missing")?;
    if stored != bytes {
        return Err("the stored snapshot reads back different".into());
    }
    drop(bytes);
    let want = vv.clone();
    tokio::task::spawn_blocking(move || check(&stored, &want))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("the new snapshot {e}: kept the old one"))?;
    let err = |e: sqlx::Error| e.to_string();
    let mut tx = db.begin().await.map_err(err)?;
    sqlx::query("select pg_advisory_xact_lock(4243, hashtext($1))")
        .bind(project)
        .execute(&mut *tx)
        .await
        .map_err(err)?;
    let top: i64 = sqlx::query_scalar(
        "select coalesce(max(seq), 0) from snapshots where project = $1::uuid and doc = $2::doc_kind",
    )
    .bind(project)
    .bind(doc)
    .fetch_one(&mut *tx)
    .await
    .map_err(err)?;
    if top != opened.newest {
        // Another pack went first; the file uploaded here is only a spare.
        return Ok(None);
    }
    if doc == "project" {
        place_versions(&mut tx, project, seq).await?;
        // CD-74: named and restore versions stay; auto versions past 30
        // days keep the last one per day (the list showed only those).
        sqlx::query(
            "delete from versions v where v.project = $1::uuid and v.kind = 'auto'
               and v.created_at < now() - make_interval(days => $2)
               and v.id not in (select distinct on (date_trunc('day', created_at)) id from versions
                                where project = $1::uuid and kind = 'auto'
                                order by date_trunc('day', created_at), created_at desc)",
        )
        .bind(project)
        .bind(THIN_AFTER_DAYS)
        .execute(&mut *tx)
        .await
        .map_err(err)?;
    }
    sqlx::query(
        "insert into snapshots (project, doc, seq, object_key, vv) values ($1::uuid, $2::doc_kind, $3, $4, $5)
         on conflict (project, doc, seq) do update set object_key = excluded.object_key, vv = excluded.vv",
    )
    .bind(project)
    .bind(doc)
    .bind(seq)
    .bind(&key)
    .bind(vv.encode())
    .execute(&mut *tx)
    .await
    .map_err(err)?;
    // Two generations stay: this one and the last good one (and the rows
    // after it). Older ones, and any that wouldn't open, go.
    let old: Vec<String> = sqlx::query_scalar(
        "delete from snapshots where project = $1::uuid and doc = $2::doc_kind and seq <> $3 and seq <> $4
         returning object_key",
    )
    .bind(project)
    .bind(doc)
    .bind(seq)
    .bind(opened.base)
    .fetch_all(&mut *tx)
    .await
    .map_err(err)?;
    sqlx::query(
        "delete from update_log where project = $1::uuid and doc = $2::doc_kind and seq <= $3",
    )
    .bind(project)
    .bind(doc)
    .bind(opened.base)
    .execute(&mut *tx)
    .await
    .map_err(err)?;
    tx.commit().await.map_err(err)?;
    for k in old.iter().filter(|k| **k != key) {
        if let Err(e) = store.delete(k).await {
            tracing::warn!(project, "spare snapshot {k}: {e}");
        }
    }
    tracing::info!(project, doc, seq, "history packed");
    Ok(Some(seq))
}

/// Gives versions that only know their update row (versions from before the
/// api placed them, CD-69) their version vector, from the rows about to be
/// trimmed: everything in the last snapshot plus each row up to the
/// version's.
async fn place_versions(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    project: &str,
    upto: i64,
) -> Result<(), String> {
    let err = |e: sqlx::Error| e.to_string();
    let pending: Vec<(String, i64)> = sqlx::query_as(
        "select id::text, seq from versions where project = $1::uuid and vv is null and seq <= $2 order by seq",
    )
    .bind(project)
    .bind(upto)
    .fetch_all(&mut **tx)
    .await
    .map_err(err)?;
    let Some(last) = pending.last().map(|(_, s)| *s) else {
        return Ok(());
    };
    let base: Option<(i64, Vec<u8>)> = sqlx::query_as(
        "select seq, vv from snapshots where project = $1::uuid and doc = 'project' order by seq desc limit 1",
    )
    .bind(project)
    .fetch_optional(&mut **tx)
    .await
    .map_err(err)?;
    let (after, mut vv) = match base {
        Some((s, b)) => (s, VersionVector::decode(&b).map_err(|e| e.to_string())?),
        None => (0, VersionVector::default()),
    };
    // The rows before that snapshot stay one generation; it holds them.
    let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
        "select seq, bytes from update_log where project = $1::uuid and doc = 'project' and seq > $3 and seq <= $2
         order by seq",
    )
    .bind(project)
    .bind(last)
    .bind(after)
    .fetch_all(&mut **tx)
    .await
    .map_err(err)?;
    let mut placed = Vec::with_capacity(pending.len());
    let mut i = 0;
    for (seq, bytes) in &rows {
        while i < pending.len() && pending[i].1 < *seq {
            placed.push((pending[i].0.clone(), vv.encode()));
            i += 1;
        }
        let meta = LoroDoc::decode_import_blob_meta(bytes, false).map_err(|e| e.to_string())?;
        vv.merge(&meta.partial_end_vv);
    }
    for (id, _) in &pending[i..] {
        placed.push((id.clone(), vv.encode()));
    }
    for (id, v) in placed {
        sqlx::query("update versions set vv = $2 where id = $1::uuid")
            .bind(&id)
            .bind(v)
            .execute(&mut **tx)
            .await
            .map_err(err)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_that_wait_for_missing_edits_are_found() {
        let a = LoroDoc::new();
        a.set_peer_id(1).unwrap();
        a.get_map("m").insert("x", 1).unwrap();
        a.commit();
        let v1 = a.oplog_vv();
        let first = a.export(ExportMode::all_updates()).unwrap();
        a.get_map("m").insert("y", 2).unwrap();
        a.commit();
        let second = a.export(ExportMode::updates(&v1)).unwrap();

        // The second row alone depends on edits nobody holds.
        let d = LoroDoc::new();
        let st = d.import_batch(std::slice::from_ref(&second)).unwrap();
        assert!(unresolved(&st).is_err());
        // Out of order in one batch is fine: the later row satisfies it.
        let d = LoroDoc::new();
        let st = d.import_batch(&[second, first]).unwrap();
        assert!(unresolved(&st).is_ok());
        assert_eq!(d.oplog_vv(), a.oplog_vv());
    }

    #[test]
    fn check_takes_a_good_snapshot_and_refuses_a_bad_one() {
        let doc = LoroDoc::new();
        doc.set_peer_id(7).unwrap();
        for i in 0..50 {
            doc.get_map("clips").insert(&format!("c{i}"), i).unwrap();
            doc.commit();
        }
        let good = doc.export(ExportMode::Snapshot).unwrap();
        let vv = doc.oplog_vv();
        assert!(check(&good, &vv).is_ok());
        assert!(check(&good[..good.len() / 2], &vv).is_err(), "cut short");
        assert!(check(b"not a snapshot", &vv).is_err());
        // An older snapshot misses the newer edits.
        let older = LoroDoc::new();
        older.import(&good).unwrap();
        doc.get_map("clips").insert("late", 1).unwrap();
        doc.commit();
        let old = older.export(ExportMode::Snapshot).unwrap();
        assert!(check(&old, &doc.oplog_vv()).is_err());
    }
}
