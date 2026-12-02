//! An old window's data folder for the tests, written in its own formats: app-state.json (AppState.h: one object of
//! strings), Kept/<key>.json (KeptStore.h: the page's JSON, keys %XX-escaped) and Docs/<id>/ (DocStore.h: snap.loro,
//! log/<12-digit seq>[.acked].upd, kv.json).
use super::kept_file;
use loro::{ExportMode, LoroDoc};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct OldData { pub dir: PathBuf }

impl OldData {
    pub fn new(dir: &Path) -> OldData { std::fs::create_dir_all(dir).unwrap(); OldData { dir: dir.to_path_buf() } }
    pub fn state(&self, pairs: &[(&str, String)]) {
        let m: serde_json::Map<String, Value> = pairs.iter().map(|(k, v)| (k.to_string(), Value::String(v.clone()))).collect();
        std::fs::write(self.dir.join("app-state.json"), serde_json::to_vec(&m).unwrap()).unwrap();
    }
    pub fn kept(&self, key: &str, v: Value) {
        let d = self.dir.join("Kept");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(kept_file(key)), serde_json::to_vec(&v).unwrap()).unwrap();
    }
    /// A doc's working copy: `snap` as snap.loro, then each update in the log (the first `acked` of them acked).
    pub fn doc(&self, name: &str, snap: Option<&LoroDoc>, updates: &[Vec<u8>], acked: usize, peers: &[u64]) {
        let d = self.dir.join("Docs").join(name);
        std::fs::create_dir_all(d.join("log")).unwrap();
        if let Some(s) = snap { std::fs::write(d.join("snap.loro"), s.export(ExportMode::Snapshot).unwrap()).unwrap(); }
        for (i, u) in updates.iter().enumerate() {
            let seq = i + 1;
            let f = format!("{seq:012}{}.upd", if i < acked { ".acked" } else { "" });
            std::fs::write(d.join("log").join(f), u).unwrap();
        }
        std::fs::write(d.join("log").join("last"), updates.len().to_string()).unwrap();
        std::fs::write(d.join("kv.json"), json!({ "peers": peers.iter().map(|p| p.to_string()).collect::<Vec<_>>(), "retired": [], "adopted": [] }).to_string()).unwrap();
    }
}

/// A doc's next edit as update bytes (the old window's `doc.export({mode: "update", from})`).
pub fn edit(doc: &LoroDoc, map: &str, key: &str, value: &str) -> Vec<u8> {
    let before = doc.oplog_vv();
    doc.get_map(map).insert(key, value).unwrap();
    doc.commit();
    doc.export(ExportMode::updates(&before)).unwrap()
}
