//! A project's two Loro docs over plain api calls (services/api docs.rs; Leo 2026-12-03: no relay, sharing is for
//! listening and reviewing). The owner's window sends the project doc; anyone who comments sends their comments;
//! everyone reads both by asking now and then.
//!
//! * [`push`]: what the server lacks of a doc, in pieces under `MAX_UPDATE`, from the server's version vector (the
//!   last answer's, or empty: the server says where it really is and the rest goes from there).
//! * [`pull`]: the rows after a seq, or (a first look, or after the server packed them away) what the doc lacks by
//!   its version vector.

use base64::Engine as _;
use loro::{ExportMode, IdSpan, LoroDoc, VersionVector};
use reqwest::Method;
use serde::Deserialize;

use crate::api::Api;
use crate::consts::DocKind;
use crate::{Error, Result};

/// The largest update the api takes in one call (services/common `MAX_UPDATE`).
pub const MAX_UPDATE: usize = 1 << 20;

/// What the server said to one update.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Written as `seq` (or already there); the server's version vector now.
    Taken { seq: i64, vv: VersionVector },
    /// It starts past what the server has: send from `vv`.
    Missing { vv: VersionVector },
}

/// Where a doc stands on the server after `push` or `pull`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Server {
    /// The last update's seq the server named (None: nothing was sent).
    pub seq: Option<i64>,
    pub vv: VersionVector,
}

/// What `GET …/updates` answered.
#[derive(Debug, Clone, PartialEq)]
pub enum Pulled {
    /// Nothing after that seq.
    Same,
    /// The rows after it (up to `seq`); `more` when the server has more.
    Rows { seq: i64, rows: Vec<Vec<u8>>, more: bool },
    /// The rows are packed away: ask by version vector.
    Reset,
}

fn path(project: &str, kind: DocKind) -> String {
    format!("/v1/projects/{project}/docs/{}/updates", kind.as_str())
}

fn vv_of(hex_str: &str) -> Result<VersionVector> {
    let bytes = (0..hex_str.len())
        .step_by(2)
        .map(|i| hex_str.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect::<Option<Vec<u8>>>()
        .ok_or_else(|| Error::Protocol("bad vv".into()))?;
    VersionVector::decode(&bytes).map_err(|e| Error::Protocol(format!("vv: {e}")))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn rows_of(list: &[String]) -> Result<Vec<Vec<u8>>> {
    list.iter()
        .map(|r| base64::engine::general_purpose::STANDARD.decode(r).map_err(|e| Error::Protocol(format!("row: {e}"))))
        .collect()
}

impl Api {
    /// `POST …/docs/{doc}/updates`: one update.
    pub async fn push_update(&self, project: &str, kind: DocKind, bytes: Vec<u8>) -> Result<Answer> {
        #[derive(Deserialize)]
        struct R {
            seq: Option<i64>,
            vv: Option<String>,
        }
        let (status, text) = self.call_bytes(Method::POST, &path(project, kind), bytes, project).await?;
        let v: R = serde_json::from_str(&text).map_err(|e| Error::Protocol(format!("push: {e}")))?;
        let vv = vv_of(v.vv.as_deref().unwrap_or(""))?;
        if status == 409 {
            return Ok(Answer::Missing { vv });
        }
        Ok(Answer::Taken { seq: v.seq.unwrap_or(0), vv })
    }

    /// `GET …/docs/{doc}/updates?after=<seq>`.
    pub async fn pull_after(&self, project: &str, kind: DocKind, after: i64) -> Result<Pulled> {
        #[derive(Deserialize)]
        struct R {
            #[serde(default)]
            reset: bool,
            #[serde(default)]
            seq: i64,
            #[serde(default)]
            rows: Vec<String>,
            #[serde(default)]
            more: bool,
        }
        let text = match self.get_text(&format!("{}?after={after}", path(project, kind)), project).await {
            Ok(t) => t,
            Err(Error::Http { status: 304, .. }) => return Ok(Pulled::Same),
            Err(e) => return Err(e),
        };
        let r: R = serde_json::from_str(&text).map_err(|e| Error::Protocol(format!("pull: {e}")))?;
        if r.reset {
            return Ok(Pulled::Reset);
        }
        Ok(Pulled::Rows { seq: r.seq, rows: rows_of(&r.rows)?, more: r.more })
    }

    /// `GET …/docs/{doc}/updates?vv=<hex>`: what a doc at `vv` lacks, the server's seq and version vector.
    pub async fn pull_since(&self, project: &str, kind: DocKind, vv: &VersionVector) -> Result<(i64, VersionVector, Vec<Vec<u8>>)> {
        #[derive(Deserialize)]
        struct R {
            seq: i64,
            vv: String,
            #[serde(default)]
            rows: Vec<String>,
        }
        let text = self.get_text(&format!("{}?vv={}", path(project, kind), hex(&vv.encode())), project).await?;
        let r: R = serde_json::from_str(&text).map_err(|e| Error::Protocol(format!("pull: {e}")))?;
        Ok((r.seq, vv_of(&r.vv)?, rows_of(&r.rows)?))
    }
}

/// The pieces of `doc` up to `upto` (None: all of it) the server at `server` lacks, each under `cap`: the whole
/// difference when it fits, else each peer's range in halves (a piece may wait on the server for another peer's; the
/// next round sends what is left).
pub fn pieces(doc: &LoroDoc, server: &VersionVector, upto: Option<&VersionVector>, cap: usize) -> Result<Vec<Vec<u8>>> {
    let err = |e: loro::LoroEncodeError| Error::Protocol(format!("export: {e}"));
    let have = match upto {
        Some(u) => u.clone(),
        None => doc.oplog_vv(),
    };
    let spans: Vec<IdSpan> = have
        .iter()
        .filter_map(|(p, end)| {
            let from = server.get(p).copied().unwrap_or(0);
            (from < *end).then(|| IdSpan::new(*p, from, *end))
        })
        .collect();
    if spans.is_empty() {
        return Ok(vec![]);
    }
    let all = match upto {
        None => doc.export(ExportMode::updates(server)),
        Some(_) => doc.export(ExportMode::updates_in_range(spans)),
    }
    .map_err(err)?;
    if all.len() <= cap {
        return Ok(vec![all]);
    }
    let mut out = vec![];
    let mut peers: Vec<(u64, i32, i32)> =
        have.iter().map(|(p, end)| (*p, server.get(p).copied().unwrap_or(0), *end)).filter(|(_, from, end)| from < end).collect();
    peers.sort();
    for (peer, mut from, end) in peers {
        while from < end {
            let mut len = end - from;
            let mut u = doc.export(ExportMode::updates_in_range(vec![IdSpan::new(peer, from, from + len)])).map_err(err)?;
            while u.len() > cap && len > 1 {
                len = (len + 1) / 2;
                u = doc.export(ExportMode::updates_in_range(vec![IdSpan::new(peer, from, from + len)])).map_err(err)?;
            }
            out.push(u);
            from += len;
        }
    }
    Ok(out)
}

/// Sends what the server lacks of `doc`, starting from `server` (its version vector as last heard; empty is fine).
/// Returns where the server stands after. A doc the server has in full sends nothing.
pub async fn push(api: &Api, project: &str, kind: DocKind, doc: &LoroDoc, server: Server) -> Result<Server> {
    push_upto(api, project, kind, doc, server, None).await
}

/// `push` of only what `doc` held at `upto` (the project as its file was last saved: unsaved edits never go up).
pub async fn push_upto(api: &Api, project: &str, kind: DocKind, doc: &LoroDoc, server: Server, upto: Option<&VersionVector>) -> Result<Server> {
    let target = upto.cloned().unwrap_or_else(|| doc.oplog_vv());
    let mut at = server;
    for _round in 0..8 {
        if at.vv.includes_vv(&target) {
            return Ok(at);
        }
        let mut moved = false;
        for piece in pieces(doc, &at.vv, upto, MAX_UPDATE)? {
            match api.push_update(project, kind, piece).await? {
                Answer::Taken { seq, vv } => {
                    moved |= vv != at.vv;
                    at = Server { seq: Some(seq), vv };
                }
                Answer::Missing { vv } => {
                    // The server is behind (or ahead of) what was thought: go again from where it is.
                    moved = true;
                    at.vv = vv;
                    break;
                }
            }
        }
        if !moved {
            break;
        }
    }
    if at.vv.includes_vv(&target) {
        Ok(at)
    } else {
        Err(Error::Protocol("the server didn't take every edit".into()))
    }
}

/// Brings `doc` up to the server: the rows after `after` (None: a first look, by version vector). Returns the seq
/// to ask after next time and whether anything came in.
pub async fn pull(api: &Api, project: &str, kind: DocKind, doc: &LoroDoc, after: Option<i64>) -> Result<(i64, bool)> {
    let import = |rows: &[Vec<u8>]| -> Result<bool> {
        let mut came = false;
        for r in rows {
            let before = doc.oplog_vv();
            doc.import(r).map_err(|e| Error::Protocol(format!("import: {e}")))?;
            came |= doc.oplog_vv() != before;
        }
        Ok(came)
    };
    let Some(mut seq) = after else {
        let (seq, _, rows) = api.pull_since(project, kind, &doc.oplog_vv()).await?;
        return Ok((seq, import(&rows)?));
    };
    let mut came = false;
    loop {
        match api.pull_after(project, kind, seq).await? {
            Pulled::Same => return Ok((seq, came)),
            Pulled::Reset => {
                let (s, _, rows) = api.pull_since(project, kind, &doc.oplog_vv()).await?;
                return Ok((s, came | import(&rows)?));
            }
            Pulled::Rows { seq: s, rows, more } => {
                came |= import(&rows)?;
                seq = s;
                if !more {
                    return Ok((seq, came));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_history_goes_in_pieces_under_the_cap() {
        let doc = LoroDoc::new();
        doc.set_peer_id(3).unwrap();
        for i in 0..400 {
            doc.get_map("clips").insert(&format!("c{i}"), "x".repeat(200)).unwrap();
            doc.commit();
        }
        let all = pieces(&doc, &VersionVector::default(), None, 1 << 20).unwrap();
        assert_eq!(all.len(), 1);
        let small = pieces(&doc, &VersionVector::default(), None, 8 << 10).unwrap();
        assert!(small.len() > 4 && small.iter().all(|p| p.len() <= 8 << 10), "{}", small.len());
        let back = LoroDoc::new();
        for p in &small {
            back.import(p).unwrap();
        }
        assert_eq!(back.oplog_vv(), doc.oplog_vv());
        // Only up to a version vector (the project as it was saved): nothing after it.
        let saved = doc.oplog_vv();
        doc.get_map("clips").insert("unsaved", 1).unwrap();
        doc.commit();
        let upto = pieces(&doc, &VersionVector::default(), Some(&saved), 1 << 20).unwrap();
        let part = LoroDoc::new();
        for p in &upto {
            part.import(p).unwrap();
        }
        assert_eq!(part.oplog_vv(), saved);
        assert!(part.get_map("clips").get("unsaved").is_none());
        assert_eq!(hex(&[0, 15, 255]), "000fff");
        assert_eq!(vv_of(&hex(&doc.oplog_vv().encode())).unwrap(), doc.oplog_vv());
    }
}
