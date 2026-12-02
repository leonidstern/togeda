//! Calls made with no network that go to the server later (web/src/outbox.ts):
//! Save Version, Move to Trash, Restore. Each is an api call kept in a JSON
//! file in the order it was made and sent when the network is back. Every call
//! can be sent twice safely (ids made here, PATCH and PUT), so a lost answer
//! costs nothing.
//!
//! A call the server turns away for good (a 4xx other than 401, 408, 409,
//! 429) is dropped and reported; 409 "not here yet" (a version whose edits
//! haven't gone up yet) waits without holding up calls of other kinds or
//! projects, and is dropped after a week of 409s.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::Api;
use crate::{Error, Result};

const WAIT_409_MS: u64 = 7 * 86_400_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OutItem {
    pub id: String,
    /// Milliseconds since the epoch.
    pub at: u64,
    /// "version", "trash", "preset", "fx": calls of one kind and project keep their order.
    pub kind: String,
    pub method: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
    /// A body of raw bytes instead (a preset's plug-in settings), kept as `{"$bytes": base64}` like the page's Kept/.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "kept_bytes")]
    pub bytes: Option<Vec<u8>>,
    /// What the person did, for the message if the server turns it away.
    pub what: String,
    /// Who made it; it goes only as that account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_since: Option<u64>,
}

/// What `flush` did with one call.
#[derive(Debug, Clone, PartialEq)]
pub enum Sent {
    Ok(OutItem),
    /// Turned away for good: dropped. `message` is the sentence for a toast.
    Dropped { item: OutItem, message: String },
}

pub struct Outbox {
    path: PathBuf,
    items: Vec<OutItem>,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl Outbox {
    /// Opens (or starts) the outbox kept in `path`.
    pub fn open(path: impl Into<PathBuf>) -> Result<Outbox> {
        let path = path.into();
        let mut items: Vec<OutItem> = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| Error::Io(format!("outbox: {e}")))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e.into()),
        };
        items.sort_by_key(|i| i.at);
        Ok(Outbox { path, items })
    }

    pub fn waiting(&self, kind: Option<&str>, project: Option<&str>) -> Vec<&OutItem> {
        self.items
            .iter()
            .filter(|i| kind.is_none_or(|k| i.kind == k) && project.is_none_or(|p| i.project.as_deref() == Some(p)))
            .collect()
    }

    /// Takes in the calls the old page kept under "outbox:<id>" (the app's `Kept/` folder, one JSON file each: a
    /// key's ":" is written `%3A`), once: each file's call joins this outbox in its time order and the file goes,
    /// a preset's settings (`bytes`) with it. A file that isn't a call stays. Returns how many came in.
    pub fn import_kept(&mut self, dir: &std::path::Path) -> Result<usize> {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Ok(0);
        };
        let mut taken = 0;
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with("outbox%3A") || !name.ends_with(".json") {
                continue;
            }
            let Some(v) = std::fs::read(e.path())
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            else {
                continue;
            };
            let bytes = match v.get("bytes") {
                None | Some(Value::Null) => None,
                Some(b) => match kept_bytes::decode(b) {
                    Some(b) => Some(b),
                    None => continue,
                },
            };
            let text = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
            let (Some(id), Some(kind), Some(method), Some(path)) =
                (text("id"), text("kind"), text("method"), text("path"))
            else {
                continue;
            };
            if !self.items.iter().any(|i| i.id == id) {
                self.items.push(OutItem {
                    id,
                    at: v.get("at").and_then(Value::as_f64).unwrap_or(0.0) as u64,
                    kind,
                    method,
                    path,
                    project: text("project"),
                    body: v.get("body").cloned(),
                    bytes,
                    what: text("what").unwrap_or_default(),
                    user: text("user"),
                    waiting_since: v
                        .get("waitingSince")
                        .and_then(Value::as_f64)
                        .map(|t| t as u64),
                });
                taken += 1;
            }
            // Saved here first, then the file goes: a crash in between sends the call twice at worst (same id).
            self.items.sort_by_key(|i| i.at);
            self.save()?;
            let _ = std::fs::remove_file(e.path());
        }
        Ok(taken)
    }

    fn save(&self) -> Result<()> {
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.items).unwrap())?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    /// Keeps a call for later (always behind the others).
    pub fn keep(&mut self, mut item: OutItem, user: Option<String>) -> Result<()> {
        item.at = now_ms();
        if item.user.is_none() {
            item.user = user;
        }
        self.items.push(item);
        self.save()
    }

    pub fn make(kind: &str, method: &str, path: &str, project: Option<&str>, body: Option<Value>, what: &str) -> OutItem {
        OutItem {
            id: format!("{:x}{:08x}", now_ms(), rand::random::<u32>()),
            at: 0,
            kind: kind.into(),
            method: method.into(),
            path: path.into(),
            project: project.map(String::from),
            body,
            bytes: None,
            what: what.into(),
            user: None,
            waiting_since: None,
        }
    }

    /// Sends what waits, in order; stops at the first call that has to wait
    /// again (network, 5xx, 401, 408, 429). `me` is the signed-in user id;
    /// `is_local` says a project is only on this computer (its calls wait for
    /// Share). A call someone else made stays.
    pub async fn flush(&mut self, api: &Api, me: &str, is_local: &(dyn Fn(&str) -> bool + Sync)) -> Result<Vec<Sent>> {
        let mut out = vec![];
        // A 409 holds back only the calls of its kind about its project.
        let mut held: HashSet<String> = HashSet::new();
        let lane = |x: &OutItem| format!("{}|{}", x.kind, x.project.as_deref().unwrap_or(""));
        loop {
            let Some(idx) = self.items.iter().position(|x| {
                !x.project.as_deref().is_some_and(is_local) && x.user.as_deref().is_none_or(|u| u == me) && !held.contains(&lane(x))
            }) else {
                return Ok(out);
            };
            let item = self.items[idx].clone();
            let res = api.raw(&item.method, &item.path, item.body.clone(), item.bytes.clone(), item.project.as_deref()).await;
            match res {
                Ok(()) => {
                    self.items.remove(idx);
                    out.push(Sent::Ok(item));
                }
                Err(e) => {
                    let stuck = e.status() == Some(409);
                    if stuck {
                        let since = *self.items[idx].waiting_since.get_or_insert_with(now_ms);
                        if now_ms().saturating_sub(since) < WAIT_409_MS {
                            held.insert(lane(&item));
                            self.save()?;
                            continue;
                        }
                    }
                    if e.is_later() && !stuck {
                        self.save()?;
                        return Ok(out);
                    }
                    let what = item.what.clone();
                    let message = format!("Couldn't {}{}: {e}.", what.chars().next().map(|c| c.to_lowercase().to_string()).unwrap_or_default(), &what[what.chars().next().map_or(0, char::len_utf8)..]);
                    self.items.remove(idx);
                    out.push(Sent::Dropped { item, message });
                }
            }
            self.save()?;
        }
    }
}

/// Bytes as the page's Kept/ writes them: `{"$bytes": base64}`.
mod kept_bytes {
    use base64::Engine;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use serde_json::{json, Value};

    const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

    pub fn decode(v: &Value) -> Option<Vec<u8>> {
        B64.decode(v.get("$bytes")?.as_str()?).ok()
    }

    pub fn serialize<S: Serializer>(b: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        b.as_ref().map(|b| json!({ "$bytes": B64.encode(b) })).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        Ok(Option::<Value>::deserialize(d)?.as_ref().and_then(decode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_pages_preset_settings_come_in_with_their_bytes() {
        let dir = std::env::temp_dir().join(format!("outbox-test-{}", rand::random::<u32>()));
        let kept = dir.join("Kept");
        std::fs::create_dir_all(&kept).unwrap();
        let call = |id: &str, at: u64, extra: Value| {
            let mut v = serde_json::json!({ "id": id, "at": at, "kind": "preset", "method": "PUT", "path": format!("/v1/presets/{id}"), "what": "Save" });
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            std::fs::write(kept.join(format!("outbox%3A{id}.json")), v.to_string()).unwrap();
        };
        call("b", 2, serde_json::json!({ "body": { "name": "Warm" } }));
        call("a", 1, serde_json::json!({ "bytes": { "$bytes": "AAEC/w==" } }));
        call("bad", 3, serde_json::json!({ "bytes": { "$bytes": "%%%" } }));
        let mut ob = Outbox::open(dir.join("outbox.json")).unwrap();
        assert_eq!(ob.import_kept(&kept).unwrap(), 2);
        let ids: Vec<_> = ob.waiting(None, None).iter().map(|i| (i.id.clone(), i.bytes.clone())).collect();
        assert_eq!(ids, vec![("a".into(), Some(vec![0, 1, 2, 255])), ("b".into(), None)]);
        // Kept as the page kept it, and read back the same.
        let again = Outbox::open(dir.join("outbox.json")).unwrap();
        assert_eq!(again.waiting(None, None)[0].bytes, Some(vec![0, 1, 2, 255]));
        assert!(std::fs::read_to_string(dir.join("outbox.json")).unwrap().contains("\"$bytes\":\"AAEC/w==\""));
        // The settings' file went; one that can't be read stays.
        assert!(!kept.join("outbox%3Aa.json").exists());
        assert!(kept.join("outbox%3Abad.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
