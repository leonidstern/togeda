//! The window's media, kept by the app (native/services/MediaStore.h): a port of web/src/media/app.ts.
//!
//! A second WebSocket (so a long read never holds up the main one's messages): `hello`, `mediaAuth {key}`
//! (the key from [`crate::Client::media_key`]), `mediaReady`. A request's bytes go first as binary frames
//! `[u32 id LE][u32 0] + bytes` in pieces of 4 MB, then the request as text `{t:"media", id, op, project, ...}`;
//! the answer's bytes come first the same way, then `{t:"media", id, result | error | progress}`.
//!
//! Backpressure: the page checks `bufferedAmount` (16 MB) before each piece; here every piece is written and
//! flushed before the next (`SinkExt::send`), so at most one 4 MB piece is ever unsent.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{oneshot, Mutex};
use tokio_tungstenite::tungstenite::Message;

use crate::client::next_text;
use crate::conn::{Conn, Dialer};
use crate::link::AppLink;
use crate::msg::{ClientMsg, ServerMsg};
use crate::{Error, Result};

/// A request's body goes in pieces of this size.
pub const CHUNK: usize = 4 << 20;

/// What the media store knows about one source, by hash (web/src/media/protocol.ts `Meta`).
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Meta {
    pub hash: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub format: String,
    pub rate: u32,
    pub channels: u32,
    pub frames: u64,
    #[serde(default)]
    pub bits: u32,
    #[serde(default)]
    pub float: bool,
    /// WAV bext time reference in source frames, or -1.
    #[serde(default)]
    pub bwf: i64,
    /// Device rates with a complete decoded copy.
    #[serde(default)]
    pub decoded: Vec<u32>,
    /// Device rates with a decoded Opus proxy.
    #[serde(default)]
    pub proxies: Vec<u32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Imported {
    pub meta: Meta,
    #[serde(default)]
    pub persistent: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Original,
    Proxy,
}

/// Samples as the app sends them: planar float32, one `Vec` per channel.
#[derive(Clone, Debug, PartialEq)]
pub struct PcmResult {
    pub channels: Vec<Vec<f32>>,
    pub quality: Quality,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Json(Value),
    Bytes { head: Value, bytes: Vec<u8> },
}

struct Call {
    done: oneshot::Sender<Result<Reply>>,
    parts: Vec<Vec<u8>>,
}

type Sink = SplitSink<Conn, Message>;

pub struct Media {
    sink: Mutex<Sink>,
    calls: Arc<std::sync::Mutex<HashMap<u32, Call>>>,
    next_id: AtomicU32,
    /// The project whose Audio Files hold what the app hasn't kept yet ("" for none).
    project: std::sync::Mutex<String>,
}

impl Media {
    /// Connects the media socket with `key` (from [`crate::Client::media_key`]).
    pub async fn connect(link: &AppLink, key: &str) -> Result<Media> {
        Self::connect_with(&Dialer::Socket(link.clone()), key).await
    }

    /// Connects the media connection the way `dialer` goes, with `key`.
    pub async fn connect_with(dialer: &Dialer, key: &str) -> Result<Media> {
        let mut ws = dialer.open(false).await?;
        match ServerMsg::parse(&next_text(&mut ws, "hello").await?)? {
            ServerMsg::Hello { .. } => {}
            other => return Err(Error::Other(format!("expected hello, got {other:?}"))),
        }
        ws.send(Message::text(ClientMsg::MediaAuth { key: key.into() }.to_text())).await?;
        match ServerMsg::parse(&next_text(&mut ws, "mediaReady").await?)? {
            ServerMsg::MediaReady => {}
            ServerMsg::Error { .. } => return Err(Error::Other("The Togeda app didn't let the media connection in.".into())),
            other => return Err(Error::Other(format!("expected mediaReady, got {other:?}"))),
        }
        let (sink, mut stream) = ws.split();
        let calls: Arc<std::sync::Mutex<HashMap<u32, Call>>> = Arc::default();
        let reader_calls = calls.clone();
        tokio::spawn(async move {
            while let Some(m) = stream.next().await {
                match m {
                    Ok(Message::Binary(b)) => {
                        if b.len() < 8 {
                            continue;
                        }
                        let id = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                        if let Some(c) = reader_calls.lock().unwrap().get_mut(&id) {
                            c.parts.push(b[8..].to_vec());
                        }
                    }
                    Ok(Message::Text(t)) => {
                        if let Ok(ServerMsg::Media { id, result, error, .. }) = ServerMsg::parse(t.as_str()) {
                            answer(&reader_calls, id, result, error);
                        }
                    }
                    Ok(Message::Close(_)) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            for (_, c) in reader_calls.lock().unwrap().drain() {
                let _ = c.done.send(Err(Error::Closed));
            }
        });
        Ok(Media { sink: Mutex::new(sink), calls, next_id: AtomicU32::new(1), project: Default::default() })
    }

    /// Connects through a main connection: asks it for the media key first.
    pub async fn connect_via(client: &crate::Client) -> Result<Media> {
        let key = client.media_key().await?;
        Media::connect_with(client.dialer(), &key).await
    }

    /// Which project's Audio Files to look in for a file the app hasn't kept yet.
    pub fn set_project(&self, project: &str) {
        *self.project.lock().unwrap() = project.to_owned();
    }

    /// One raw request (see web/src/media/protocol.ts `Request` for the `op`s and their fields).
    pub async fn call(&self, op: &str, fields: Value, body: &[u8]) -> Result<Reply> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.calls.lock().unwrap().insert(id, Call { done: tx, parts: Vec::new() });
        if let Err(e) = self.write(id, op, fields, body).await {
            self.calls.lock().unwrap().remove(&id);
            return Err(e);
        }
        // A long import (hash, decode, peaks) can take a while; its progress arrives and is ignored.
        tokio::time::timeout(Duration::from_secs(600), rx)
            .await
            .map_err(|_| Error::Timeout("the media answer"))?
            .map_err(|_| Error::Closed)?
    }

    async fn write(&self, id: u32, op: &str, fields: Value, body: &[u8]) -> Result<()> {
        let mut at = 0;
        while at < body.len() {
            let piece = &body[at..(at + CHUNK).min(body.len())];
            let mut frame = Vec::with_capacity(8 + piece.len());
            frame.extend_from_slice(&id.to_le_bytes());
            frame.extend_from_slice(&0u32.to_le_bytes());
            frame.extend_from_slice(piece);
            self.sink.lock().await.send(Message::binary(frame)).await?; // flushed: the next piece waits for the socket
            at += piece.len();
        }
        let mut req = json!({"t": "media", "id": id, "op": op, "project": *self.project.lock().unwrap()});
        if let (Some(r), Value::Object(f)) = (req.as_object_mut(), fields) {
            r.extend(f);
        }
        self.sink.lock().await.send(Message::text(req.to_string())).await?;
        Ok(())
    }

    // ---- the worker's requests, typed ----

    /// A file's bytes: hashed, kept, decoded at `rate` and its peaks made. `known`: the SHA-256 the caller
    /// expects; with `check` (bytes from a server) a different hash is refused.
    pub async fn import(&self, name: &str, rate: u32, bytes: &[u8], known: Option<&str>, check: bool) -> Result<Imported> {
        let mut f = json!({"name": name, "rate": rate, "check": check});
        if let Some(h) = known {
            f["known"] = json!(h);
        }
        into_json(self.call("import", f, bytes).await?)
    }
    /// A file's SHA-256 (hex), for bytes that aren't imported.
    pub async fn hash(&self, bytes: &[u8]) -> Result<String> {
        into_json(self.call("hash", json!({}), bytes).await?)
    }
    /// A recorded take, interleaved float32 `pcm`, kept as FLAC.
    pub async fn take(&self, name: &str, rate: u32, channels: u32, pcm: &[f32]) -> Result<Imported> {
        let bytes: Vec<u8> = pcm.iter().flat_map(|v| v.to_le_bytes()).collect();
        into_json(self.call("take", json!({"name": name, "rate": rate, "channels": channels}), &bytes).await?)
    }
    /// Samples of `hash` at `rate`: `frames` from `start` (more than there are gives the rest).
    pub async fn pcm(&self, hash: &str, rate: u32, start: u64, frames: u64) -> Result<PcmResult> {
        match self.call("pcm", json!({"hash": hash, "rate": rate, "start": start, "frames": frames}), &[]).await? {
            Reply::Bytes { head, bytes } => {
                let ch = head["channels"].as_u64().unwrap_or(0) as usize;
                let n = head["frames"].as_u64().unwrap_or(0) as usize;
                let quality = match head["quality"].as_str() {
                    Some("proxy") => Quality::Proxy,
                    _ => Quality::Original,
                };
                if bytes.len() < ch * n * 4 {
                    return Err(Error::Other("the samples came back short".into()));
                }
                let f: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
                Ok(PcmResult { channels: (0..ch).map(|i| f[i * n..(i + 1) * n].to_vec()).collect(), quality })
            }
            Reply::Json(v) => Err(Error::Other(format!("expected samples, got {v}"))),
        }
    }
    /// The file's peaks-v1 bytes (web/src/media/worker.ts; "PKS1").
    pub async fn peaks(&self, hash: &str) -> Result<Vec<u8>> {
        into_bytes(self.call("peaks", json!({"hash": hash}), &[]).await?)
    }
    /// What the store knows of `hash`; `None` for an unknown file.
    pub async fn meta(&self, hash: &str) -> Result<Option<Meta>> {
        match self.call("meta", json!({"hash": hash}), &[]).await? {
            Reply::Json(Value::Null) => Ok(None),
            r => Ok(Some(into_json(r)?)),
        }
    }
    /// The file as it came, byte for byte.
    pub async fn original(&self, hash: &str) -> Result<Vec<u8>> {
        into_bytes(self.call("original", json!({"hash": hash}), &[]).await?)
    }
    pub async fn store_peaks(&self, hash: &str, bytes: &[u8]) -> Result<()> {
        self.call("storePeaks", json!({"hash": hash}), bytes).await.map(|_| ())
    }
    pub async fn store_proxy(&self, hash: &str, rate: u32, meta: Value, bytes: &[u8]) -> Result<()> {
        self.call("storeProxy", json!({"hash": hash, "rate": rate, "meta": meta}), bytes).await.map(|_| ())
    }
    /// A warped clip's render: `map` is flat (output frame, source frame) pairs at `rate`. `settings` (mode: 0 Complex,
    /// 1 Re-Pitch, 2 Beats; transpose in semitones; formants) render it as playback does; None, the plain stretch.
    pub async fn warp(&self, name: &str, rate: u32, map: &[f64], settings: Option<(u8, f64, bool)>, bytes: &[u8]) -> Result<Imported> {
        let mut msg = json!({"name": name, "rate": rate, "map": map});
        if let Some((mode, transpose, formants)) = settings { msg["mode"] = json!(mode); msg["transpose"] = json!(transpose); msg["formants"] = json!(formants); }
        into_json(self.call("warp", msg, bytes).await?)
    }
    /// The calibration signal (float32) the output plays.
    pub async fn cal_signal(&self, rate: u32) -> Result<Vec<f32>> {
        let b = into_bytes(self.call("calSignal", json!({"rate": rate}), &[]).await?)?;
        Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
    }
    /// The latency measured from a recording of the calibration signal.
    pub async fn calibrate(&self, rate: u32, rec: &[f32]) -> Result<Value> {
        let bytes: Vec<u8> = rec.iter().flat_map(|v| v.to_le_bytes()).collect();
        into_json(self.call("calibrate", json!({"rate": rate}), &bytes).await?)
    }
}

fn answer(calls: &std::sync::Mutex<HashMap<u32, Call>>, id: u32, result: Option<Value>, error: Option<String>) {
    let Some(c) = calls.lock().unwrap().remove(&id) else { return };
    let r = match (error, result) {
        (Some(e), _) => Err(Error::App { code: "media".into(), message: e }),
        (None, Some(Value::Object(o))) if o.get("bytes") == Some(&Value::Bool(true)) => {
            Ok(Reply::Bytes { head: Value::Object(o), bytes: c.parts.concat() })
        }
        (None, r) => Ok(Reply::Json(r.unwrap_or(Value::Null))),
    };
    let _ = c.done.send(r);
}

fn into_json<T: serde::de::DeserializeOwned>(r: Reply) -> Result<T> {
    match r {
        Reply::Json(v) => Ok(serde_json::from_value(v)?),
        Reply::Bytes { head, .. } => Ok(serde_json::from_value(head)?),
    }
}

fn into_bytes(r: Reply) -> Result<Vec<u8>> {
    match r {
        Reply::Bytes { bytes, .. } => Ok(bytes),
        Reply::Json(v) => Err(Error::Other(format!("expected bytes, got {v}"))),
    }
}
