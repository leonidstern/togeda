//! The feed and the signature check (park/windows bridge/src/core/Update.cpp, in Rust).
use base64::Engine as _;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Feed {
    pub build: u64,
    pub version: String,
    pub url: String,
    pub size: u64,
    pub sig: String,
}

/// The feed, when it has every field, an https address and a size above 0 and under [`crate::MAX_SIZE`].
pub fn parse_feed(text: &str) -> Option<Feed> {
    let f: Feed = serde_json::from_str(text).ok()?;
    // Debug builds also take this computer's own address, for the updater's end-to-end test.
    let local = cfg!(debug_assertions) && f.url.starts_with("http://127.0.0.1:");
    ((f.url.starts_with("https://") || local) && f.size > 0 && f.size <= crate::MAX_SIZE && !f.version.is_empty()).then_some(f)
}

/// True when `sig_b64` (64 bytes) is the Ed25519 signature of `data` by `key_b64`'s key (32 bytes): Sparkle's
/// `sparkle:edSignature`, over the whole file.
pub fn verify(data: &[u8], sig_b64: &str, key_b64: &str) -> bool {
    let b64 = base64::engine::general_purpose::STANDARD;
    let (Ok(sig), Ok(key)) = (b64.decode(sig_b64.trim()), b64.decode(key_b64.trim())) else { return false };
    if sig.len() != 64 || key.len() != 32 {
        return false;
    }
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &key).verify(data, &sig).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;

    #[test]
    fn feed_fields() {
        let ok = r#"{"build":77,"version":"0.1.77","url":"https://bridge.togeda.app/Togeda-0.1.77.AppImage","size":12,"sig":"x"}"#;
        assert_eq!(parse_feed(ok).unwrap().build, 77);
        assert!(parse_feed(&ok.replace("https://", "http://")).is_none());
        assert!(parse_feed(&ok.replace("\"size\":12", "\"size\":0")).is_none());
        assert!(parse_feed(r#"{"build":77}"#).is_none());
        assert!(parse_feed("not json").is_none());
    }

    #[test]
    fn signatures() {
        let rng = ring::rand::SystemRandom::new();
        let doc = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD;
        let key = b64.encode(pair.public_key().as_ref());
        let data = b"the new Togeda";
        let sig = b64.encode(pair.sign(data).as_ref());
        assert!(verify(data, &sig, &key));
        assert!(!verify(b"the new Togedb", &sig, &key));
        assert!(!verify(data, &sig[4..], &key));
        assert!(!verify(data, "!!", &key));
    }

    /// What the Bridge workflow does with openssl (`pkeyutl -sign -rawin`) checks here: a fixed RFC 8032 vector.
    #[test]
    fn rfc8032_vector() {
        let b64 = base64::engine::general_purpose::STANDARD;
        let hex = |s: &str| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect::<Vec<u8>>();
        let key = b64.encode(hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"));
        let sig = b64.encode(hex(concat!(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155",
            "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        )));
        assert!(verify(b"", &sig, &key));
    }
}
