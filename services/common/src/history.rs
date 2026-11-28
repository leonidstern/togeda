//! Opening a doc's saved history (CD-58): the newest packed snapshot in the
//! bucket plus the update rows after it. Packing keeps one generation
//! behind, as Ardour keeps a .bak of its session file (perf check
//! 2026-10-29, option 15): the previous snapshot and every row after it stay
//! until the next pack has been checked. So when the newest snapshot won't
//! open, the previous one plus its rows still give the whole doc, and the
//! fallback is logged loudly. Used by the relay's rooms and the api's
//! version previews.

use loro::{LoroDoc, VersionVector};
use sqlx::PgPool;

use crate::store::Store;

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

#[cfg(test)]
mod tests {
    use super::*;
    use loro::ExportMode;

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
