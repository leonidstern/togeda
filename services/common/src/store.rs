//! Project files in the audio bucket that only the services touch, through
//! the media edge's internal routes (edge/media/src/index.ts):
//!
//! - `doc/<project>/<doc>/<seq>`: a Loro snapshot with full history of the
//!   project or comments doc up to update `seq` (CD-58). update_log keeps
//!   only the updates after the newest one.
//! - `fx/<project>/<sha256>`: a plug-in's saved settings, written once.
//! - `preset/<user>/<sha256>`: the same for a person's presets (api presets.rs).
//! - `card/<project>/<song|review id>`: a share link's preview card, a PNG
//!   (api links.rs). Replaced when the song changes.
//!
//! `Store::memory()` stands in for the edge in tests.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
pub enum Store {
    Edge {
        url: String,
        key: String,
        http: reqwest::Client,
    },
    Memory(Arc<Mutex<HashMap<String, Vec<u8>>>>),
}

pub fn doc_path(project: &str, doc: &str, seq: i64) -> String {
    format!("doc/{project}/{doc}/{seq}")
}

pub fn fx_path(project: &str, hash: &str) -> String {
    format!("fx/{project}/{hash}")
}

pub fn preset_path(user: &str, hash: &str) -> String {
    format!("preset/{user}/{hash}")
}

/// A link's preview card: `which` is "song" or a review's id.
pub fn card_path(project: &str, which: &str) -> String {
    format!("card/{project}/{which}")
}

impl Store {
    /// The edge from MEDIA_EDGE_URL and MEDIA_TOKEN_SECRET; None when either
    /// is unset (local dev: history stays in update_log).
    pub fn from_env() -> Option<Store> {
        let url = std::env::var("MEDIA_EDGE_URL")
            .ok()
            .filter(|s| !s.is_empty())?;
        let secret = std::env::var("MEDIA_TOKEN_SECRET")
            .ok()
            .filter(|s| !s.is_empty())?;
        Some(Store::Edge {
            url: url.trim_end_matches('/').to_string(),
            key: crate::tokens::internal_key(&secret),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .expect("http client"),
        })
    }

    pub fn memory() -> Store {
        Store::Memory(Arc::default())
    }

    pub async fn get(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        match self {
            Store::Memory(m) => Ok(m.lock().unwrap().get(path).cloned()),
            Store::Edge { url, key, http } => {
                let r = http
                    .get(format!("{url}/internal/{path}"))
                    .header("X-Internal-Key", key)
                    .send()
                    .await
                    .map_err(|e| e.to_string())?;
                if r.status() == reqwest::StatusCode::NOT_FOUND {
                    return Ok(None);
                }
                if !r.status().is_success() {
                    return Err(format!("edge get {path}: {}", r.status()));
                }
                Ok(Some(r.bytes().await.map_err(|e| e.to_string())?.to_vec()))
            }
        }
    }

    pub async fn put(&self, path: &str, bytes: Vec<u8>) -> Result<(), String> {
        match self {
            Store::Memory(m) => {
                m.lock().unwrap().insert(path.to_string(), bytes);
                Ok(())
            }
            Store::Edge { url, key, http } => {
                let r = http
                    .put(format!("{url}/internal/{path}"))
                    .header("X-Internal-Key", key)
                    .body(bytes)
                    .send()
                    .await
                    .map_err(|e| e.to_string())?;
                if !r.status().is_success() {
                    return Err(format!("edge put {path}: {}", r.status()));
                }
                Ok(())
            }
        }
    }

    pub async fn delete(&self, path: &str) -> Result<(), String> {
        match self {
            Store::Memory(m) => {
                m.lock().unwrap().remove(path);
                Ok(())
            }
            Store::Edge { url, key, http } => {
                let r = http
                    .delete(format!("{url}/internal/{path}"))
                    .header("X-Internal-Key", key)
                    .send()
                    .await
                    .map_err(|e| e.to_string())?;
                if !r.status().is_success() && r.status() != reqwest::StatusCode::NOT_FOUND {
                    return Err(format!("edge delete {path}: {}", r.status()));
                }
                Ok(())
            }
        }
    }
}
