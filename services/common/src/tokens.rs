//! Tokens the media edge checks (edge/media/src/index.ts). All are
//! HMAC-SHA256 with MEDIA_TOKEN_SECRET, hex encoded.
//!
//! - Download (CD-83): `<expiry>.<hmac of "<hash>.<expiry>">`, per hash.
//! - Upload (CD-78): `<expiry>.<size>.<hmac of "up:<uploadId>.<size>.<expiry>">`,
//!   good only for `staging/<uploadId>` and at most `size` bytes.
//! - Internal (media-jobs to edge): `X-Internal-Key: <hmac of "internal">`.

use hmac::{Hmac, Mac};
use sha2::Sha256;

pub fn sign(secret: &str, message: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(message.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn download(secret: &str, hash: &str, expiry: u64) -> String {
    format!("{expiry}.{}", sign(secret, &format!("{hash}.{expiry}")))
}

pub fn upload(secret: &str, upload_id: &str, size: i64, expiry: u64) -> String {
    format!(
        "{expiry}.{size}.{}",
        sign(secret, &format!("up:{upload_id}.{size}.{expiry}"))
    )
}

/// Whether `token` is the upload token for `upload_id` and `size`, not yet
/// expired: the app's uploader completes an upload with it alone (cloud
/// upload pick 6), as the edge takes the bytes.
pub fn upload_ok(secret: &str, upload_id: &str, size: i64, token: &str) -> bool {
    let mut it = token.splitn(3, '.');
    let (Some(expiry), Some(sz), Some(sig)) = (it.next(), it.next(), it.next()) else {
        return false;
    };
    let (Ok(expiry), Ok(sz)) = (expiry.parse::<u64>(), sz.parse::<i64>()) else {
        return false;
    };
    let Ok(sig) = hex::decode(sig) else {
        return false;
    };
    if expiry <= now() || sz != size {
        return false;
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(format!("up:{upload_id}.{size}.{expiry}").as_bytes());
    mac.verify_slice(&sig).is_ok()
}

pub fn internal_key(secret: &str) -> String {
    sign(secret, "internal")
}

/// Seconds since the Unix epoch.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_upload_token_completes_only_its_upload() {
        let t = super::upload("k", "u1", 10, super::now() + 60);
        assert!(super::upload_ok("k", "u1", 10, &t));
        assert!(!super::upload_ok("k", "u2", 10, &t));
        assert!(!super::upload_ok("k", "u1", 11, &t));
        assert!(!super::upload_ok("other", "u1", 10, &t));
        let old = super::upload("k", "u1", 10, super::now() - 1);
        assert!(!super::upload_ok("k", "u1", 10, &old));
        assert!(!super::upload_ok("k", "u1", 10, "nonsense"));
    }

    #[test]
    fn rfc4231_case_2() {
        assert_eq!(
            super::sign("Jefe", "what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }
}
