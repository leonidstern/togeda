//! Sending one original to the media edge (edge/media) with an upload claim
//! from `Api::blobs_check`, as the app's own uploader does
//! (native/services/Uploads.cpp): one PUT, or parts of a multipart upload.
//! The upload's token is the proof; no account goes with it. A second PUT of
//! the same upload answers 409, which counts as sent. The caller then calls
//! `Api::blobs_complete` with the same token.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};

use crate::{Error, Result};

/// The media edge at `base` ("https://…", no trailing slash needed).
#[derive(Clone)]
pub struct Edge {
    base: String,
    http: reqwest::Client,
}

fn status_of(r: &reqwest::Response) -> u16 {
    r.status().as_u16()
}

async fn failed(r: reqwest::Response) -> Error {
    let status = status_of(&r);
    let text = r.text().await.unwrap_or_default();
    let message = serde_json::from_str::<Value>(&text).ok().and_then(|v| v.get("error").and_then(|e| e.as_str().map(String::from))).unwrap_or_else(|| format!("HTTP {status}"));
    Error::Http { status, message }
}

impl Edge {
    pub fn new(base: impl Into<String>) -> Edge {
        crate::tls::init();
        let http = reqwest::Client::builder()
            .user_agent(concat!("togeda-editor/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(600))
            // The upload's token goes only to the edge: no redirect takes it anywhere else.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("http client");
        Edge { base: base.into().trim_end_matches('/').to_string(), http }
    }

    /// Downloads the file `hash` into `dest` with a token from `Api::download_tokens` (the edge's `X-Media-Token`),
    /// written to `dest` itself, piece by piece. Returns the bytes written; the caller checks the hash.
    pub async fn download(&self, hash: &str, token: &str, dest: &Path) -> Result<u64> {
        use tokio::io::AsyncWriteExt;
        let mut r = self.http.get(format!("{}/{hash}", self.base)).header("X-Media-Token", token).send().await?;
        if !r.status().is_success() {
            return Err(failed(r).await);
        }
        let mut f = tokio::fs::File::create(dest).await?;
        let mut n = 0u64;
        while let Some(chunk) = r.chunk().await? {
            f.write_all(&chunk).await?;
            n += chunk.len() as u64;
        }
        f.flush().await?;
        Ok(n)
    }

    /// Stages `file` (`size` bytes) for the claim `upload` with its `token`.
    pub async fn upload(&self, upload: &str, token: &str, multipart: bool, part_size: i64, file: &Path, size: u64) -> Result<()> {
        let base = format!("{}/upload/{upload}", self.base);
        let put = |url: String, bytes: Vec<u8>| self.http.put(url).header("X-Upload-Token", token).header("Content-Type", "application/octet-stream").body(bytes).send();
        if !multipart {
            // A file that grew since the claim isn't read whole into memory first.
            if tokio::fs::metadata(file).await?.len() != size {
                return Err(Error::Io("the file in Audio Files changed".into()));
            }
            let bytes = tokio::fs::read(file).await?;
            if bytes.len() as u64 != size {
                return Err(Error::Io("the file in Audio Files changed".into()));
            }
            let r = put(base, bytes).await?;
            return if matches!(status_of(&r), 200 | 201 | 204 | 409) { Ok(()) } else { Err(failed(r).await) };
        }
        let r = self.http.post(format!("{base}/mpu")).header("X-Upload-Token", token).send().await?;
        if status_of(&r) == 409 {
            return Ok(()); // finished before
        }
        if status_of(&r) != 200 {
            return Err(failed(r).await);
        }
        let mpu = r.json::<Value>().await?.get("mpu").and_then(Value::as_str).map(String::from).ok_or_else(|| Error::Protocol("mpu: no id".into()))?;
        let mpu = percent_encoding::utf8_percent_encode(&mpu, percent_encoding::NON_ALPHANUMERIC).to_string();
        let part = (part_size.max(5 << 20)) as u64;
        let mut parts = vec![];
        for n in 1..=size.div_ceil(part) {
            let (from, len) = ((n - 1) * part, part.min(size - (n - 1) * part));
            let path = file.to_path_buf();
            let bytes = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<u8>> {
                let mut f = std::fs::File::open(path)?;
                f.seek(SeekFrom::Start(from))?;
                let mut b = vec![0; len as usize];
                f.read_exact(&mut b)?;
                Ok(b)
            })
            .await
            .map_err(|e| Error::Io(e.to_string()))??;
            let r = put(format!("{base}/mpu/{mpu}/{n}"), bytes).await?;
            if status_of(&r) != 200 {
                return Err(failed(r).await);
            }
            let etag = r.json::<Value>().await?.get("etag").and_then(Value::as_str).map(String::from).ok_or_else(|| Error::Protocol("part: no etag".into()))?;
            parts.push(json!({ "part": n, "etag": etag }));
        }
        let r = self.http.post(format!("{base}/mpu/{mpu}/complete")).header("X-Upload-Token", token).json(&json!({ "parts": parts })).send().await?;
        if matches!(status_of(&r), 200 | 409) { Ok(()) } else { Err(failed(r).await) }
    }
}
