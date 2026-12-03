//! Test support: the api's docs routes (services/api docs.rs) over docs in memory, without a web server, so a test's
//! own fake api answers them (`answer`). It checks what the real one checks that tests lean on: an update must start
//! where the server's copy ends (409 `missing`), and only `owner` may send the project doc.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use loro::{ExportMode, LoroDoc, ToJson, VersionVector};
use serde_json::json;

#[derive(Default)]
struct Doc {
    doc: LoroDoc,
    rows: Vec<Vec<u8>>,
}

/// Every project's docs, by (project, "project" | "comments").
#[derive(Clone, Default)]
pub struct FakeDocs {
    docs: Arc<Mutex<HashMap<(String, String), Doc>>>,
    /// Users the project doc refuses (403), as a commenter is refused.
    pub not_owners: Arc<Mutex<Vec<String>>>,
    /// Calls answered, as "METHOD path?query".
    pub calls: Arc<Mutex<Vec<String>>>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}

impl FakeDocs {
    pub fn new() -> FakeDocs {
        FakeDocs::default()
    }

    /// A copy of a doc as the server has it (empty when nothing came).
    pub fn doc(&self, project: &str, kind: &str) -> LoroDoc {
        let docs = self.docs.lock().unwrap();
        let d = LoroDoc::new();
        if let Some(x) = docs.get(&(project.to_string(), kind.to_string())) {
            d.import(&x.doc.export(ExportMode::all_updates()).unwrap()).unwrap();
        }
        d
    }

    /// Rows a doc has (updates taken).
    pub fn rows(&self, project: &str, kind: &str) -> usize {
        self.docs.lock().unwrap().get(&(project.to_string(), kind.to_string())).map_or(0, |d| d.rows.len())
    }

    /// Someone else's edit straight into the server's doc (another Mac, a commenter in a browser).
    pub fn put(&self, project: &str, kind: &str, bytes: &[u8]) {
        let mut docs = self.docs.lock().unwrap();
        let d = docs.entry((project.to_string(), kind.to_string())).or_default();
        d.doc.import(bytes).unwrap();
        d.rows.push(bytes.to_vec());
    }

    /// Answers `method path?query` with `body` as the api's docs routes do: (status, JSON or empty), or None when it
    /// isn't one of them. `user` is the caller (the dev user).
    pub fn answer(&self, method: &str, path: &str, query: &str, user: &str, body: &[u8]) -> Option<(u16, String)> {
        let part: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let ["v1", "projects", project, "docs", kind, "updates"] = part.as_slice() else { return None };
        if !matches!(*kind, "project" | "comments") {
            return Some((400, json!({ "error": "bad doc" }).to_string()));
        }
        self.calls.lock().unwrap().push(format!("{method} {path}?{query}"));
        let mut docs = self.docs.lock().unwrap();
        let d = docs.entry((project.to_string(), kind.to_string())).or_default();
        let vv = |d: &Doc| hex(&d.doc.oplog_vv().encode());
        if method == "POST" {
            if *kind == "project" && self.not_owners.lock().unwrap().iter().any(|u| u == user) {
                return Some((403, json!({ "error": "not yours to change" }).to_string()));
            }
            let Ok(meta) = LoroDoc::decode_import_blob_meta(body, true) else {
                return Some((400, json!({ "error": "bad update" }).to_string()));
            };
            let have = d.doc.oplog_vv();
            if have.includes_vv(&meta.partial_end_vv) {
                return Some((200, json!({ "seq": d.rows.len(), "vv": vv(d) }).to_string()));
            }
            if meta.partial_start_vv.iter().any(|(p, s)| have.get(p).copied().unwrap_or(0) < *s) {
                return Some((409, json!({ "error": "missing", "vv": vv(d), "seq": d.rows.len() }).to_string()));
            }
            // The comments doc takes a new comment only from its author (CD-90; the api checks the rest too).
            if *kind == "comments" {
                let after = d.doc.fork();
                if after.import(body).is_err() {
                    return Some((400, json!({ "error": "bad update" }).to_string()));
                }
                let (b, a) = (d.doc.get_deep_value().to_json_value(), after.get_deep_value().to_json_value());
                let empty = serde_json::Map::new();
                let (bc, ac) = (b["comments"].as_object().unwrap_or(&empty), a["comments"].as_object().unwrap_or(&empty));
                if ac.iter().any(|(k, c)| !bc.contains_key(k) && c["author"].as_str() != Some(user)) {
                    return Some((403, json!({ "error": "comment rules" }).to_string()));
                }
            }
            if d.doc.import(body).is_err() {
                return Some((400, json!({ "error": "bad update" }).to_string()));
            }
            d.rows.push(body.to_vec());
            return Some((200, json!({ "seq": d.rows.len(), "vv": vv(d) }).to_string()));
        }
        let q: HashMap<&str, &str> = query.split('&').filter_map(|kv| kv.split_once('=')).collect();
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        if let Some(v) = q.get("vv") {
            let Some(from) = unhex(v).and_then(|b| VersionVector::decode(&b).ok()) else {
                return Some((400, json!({ "error": "bad vv" }).to_string()));
            };
            let rows: Vec<String> = if from.includes_vv(&d.doc.oplog_vv()) { vec![] } else { vec![b64(&d.doc.export(ExportMode::updates(&from)).unwrap())] };
            return Some((200, json!({ "seq": d.rows.len(), "vv": vv(d), "rows": rows }).to_string()));
        }
        let after: usize = q.get("after").and_then(|a| a.parse().ok()).unwrap_or(0);
        if after == d.rows.len() {
            return Some((304, String::new()));
        }
        if after > d.rows.len() {
            return Some((200, json!({ "reset": true, "seq": d.rows.len() }).to_string()));
        }
        let rows: Vec<String> = d.rows[after..].iter().map(|r| b64(r)).collect();
        Some((200, json!({ "seq": d.rows.len(), "rows": rows, "more": false }).to_string()))
    }
}
