//! Wire frames (CD-51). Every binary WebSocket message is
//! `[type u8][seq u32 big-endian][body]`. A spike-sized subset of the spec's
//! message list; loro-protocol framing (CD-50, Q6) is not used yet.

use axum::extract::ws::Message;

/// C→S body: `[u16 token len][Supabase access token][client version vector]`.
pub const JOIN: u8 = 1;
/// S→C body: `[u8 role][u32 colour][u32 vv len][server vv][missing updates]`.
/// Role: 0 owner, 1 editor, 2 commenter, 3 viewer.
pub const JOINED: u8 = 2;
/// Both ways: a Loro update. The client's seq comes back in its ack or reject.
pub const UPDATE: u8 = 3;
/// S→C, sent only after the durable write (CD-54). Empty body.
pub const ACK: u8 = 4;
/// S→C body: `[u8 reason][server version vector]`.
pub const REJECT: u8 = 5;
/// Both ways: EphemeralStore bytes, never stored.
pub const PRESENCE: u8 = 6;
/// S→C body: UTF-8 JSON `{"hash", "state", "error"}` when media-jobs
/// finishes with a blob this project references (CD-79). State is `ready`,
/// `invalid` or `failed`.
pub const BLOB: u8 = 7;

#[derive(Clone, Copy)]
pub enum Reason {
    Invalid = 1,
    MissingDeps = 2,
    BadPeer = 3,
    Forbidden = 4,
    /// Join refused: bad or missing token, or no access to the project.
    Unauthorized = 5,
}

pub fn frame(kind: u8, seq: u32, body: &[u8]) -> Message {
    let mut out = Vec::with_capacity(5 + body.len());
    out.push(kind);
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(body);
    Message::Binary(out.into())
}

/// Splits a `join` body into token and version vector.
pub fn parse_join(body: &[u8]) -> Option<(&str, &[u8])> {
    let len = u16::from_be_bytes([*body.first()?, *body.get(1)?]) as usize;
    let token = std::str::from_utf8(body.get(2..2 + len)?).ok()?;
    Some((token, &body[2 + len..]))
}
