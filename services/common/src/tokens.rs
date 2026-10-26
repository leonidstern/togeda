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
    fn rfc4231_case_2() {
        assert_eq!(
            super::sign("Jefe", "what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }
}
