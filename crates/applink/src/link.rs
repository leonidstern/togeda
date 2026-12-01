//! Where the app listens and the window's pairing: `<data dir>/app-link.json`, written by the app at
//! start (native/services/Bridge.cpp `publishAppLink`, mode 0600).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;

use crate::{Error, Result};

pub const FILE_NAME: &str = "app-link.json";

#[derive(Clone, Debug, Deserialize)]
pub struct AppLink {
    pub port: u16,
    /// The window's origin: the connection must send it (the app lets only that origin play, open songs, keep media).
    pub origin: String,
    /// The window's pairing id and token (hex).
    pub id: String,
    pub token: String,
}

impl AppLink {
    pub fn read(data_dir: impl AsRef<Path>) -> Result<AppLink> {
        let text = std::fs::read_to_string(data_dir.as_ref().join(FILE_NAME))?;
        Ok(serde_json::from_str(&text)?)
    }

    /// Waits for the app to write its link (it writes it once its port is bound).
    pub async fn wait(data_dir: impl AsRef<Path>, within: Duration) -> Result<AppLink> {
        let dir: PathBuf = data_dir.as_ref().to_path_buf();
        let end = Instant::now() + within;
        loop {
            match AppLink::read(&dir) {
                Ok(l) => return Ok(l),
                Err(e) if Instant::now() >= end => return Err(e),
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    }

    /// The app's data folder when it isn't named: `DAW_BRIDGE_DATA`, as the app itself reads it.
    pub fn data_dir_from_env() -> Option<PathBuf> {
        std::env::var_os("DAW_BRIDGE_DATA").map(PathBuf::from)
    }

    pub fn url(&self) -> String {
        format!("ws://127.0.0.1:{}/v1", self.port)
    }
}

/// HMAC-SHA256 of `text` keyed with the token's bytes, as hex (web/src/arrange/bridge/client.ts `hmac`).
pub fn hmac_hex(token_hex: &str, text: &str) -> Result<String> {
    let key = hex::decode(token_hex).map_err(|_| Error::Other("the pairing token isn't hex".into()))?;
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&key).map_err(|e| Error::Other(e.to_string()))?;
    mac.update(text.as_bytes());
    Ok(hex::encode(mac.finalize().into_bytes()))
}

/// 16 random bytes as hex: the client's nonce.
pub fn nonce() -> String {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).expect("system randomness");
    hex::encode(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_known_vector() {
        // RFC 4231 test case 2 with key "Jefe" (4a656665) and data "what do ya want for nothing?".
        assert_eq!(
            hmac_hex("4a656665", "what do ya want for nothing?").unwrap(),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn link_file_parses() {
        let l: AppLink = serde_json::from_str(r#"{"port":47800,"origin":"http://127.0.0.1:47801","id":"ab","token":"cd"}"#).unwrap();
        assert_eq!(l.url(), "ws://127.0.0.1:47800/v1");
    }
}
