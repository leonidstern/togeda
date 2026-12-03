//! The relay protocol (CD-51), defined once for the relay service
//! (`services/relay`), the shared services crate (`services/common`) and the
//! Rust client (`crates/sync`). No dependencies, so a service image can build
//! it from this folder alone.
//!
//! Every binary WebSocket message is `[type u8][seq u32 big-endian][body]`.
//! `web/src/protocol.ts` holds the same `PROTOCOL` number for the browser
//! (`tests/web.rs` checks they agree).

/// What the web page, the Rust client and the services must agree on. Bump it
/// (and `PROTOCOL` in `web/src/protocol.ts`) when a change means an open page
/// can no longer work with the new services: the relay and the api then turn
/// older pages away, and those show "Reload to keep working".
pub const PROTOCOL: u32 = 7;
/// The relay closes with this code when the client is older than it.
pub const CLOSE_RELOAD: u16 = 4426;
/// The relay's WebSocket message cap (CD-50).
pub const MAX_MESSAGE: usize = 256 * 1024;
/// The largest update a client sends in one frame: under `MAX_MESSAGE`, with room for the frame.
pub const MAX_UPDATE: usize = 192 * 1024;
/// `[type][seq]`.
pub const HEADER: usize = 5;

/// C→S `[u16 token len][Supabase access token][client version vector]`.
pub const JOIN: u8 = 1;
/// S→C `[u8 role][u32 colour][u32 vv len][server vv][missing updates]`.
/// Role: 0 owner, 1 editor, 2 commenter, 3 viewer.
pub const JOINED: u8 = 2;
/// Both ways: a Loro update. The client's seq comes back in its ack or reject.
pub const UPDATE: u8 = 3;
/// S→C, sent only after the durable write (CD-54). Empty body.
pub const ACK: u8 = 4;
/// S→C `[u8 reason][server version vector]`.
pub const REJECT: u8 = 5;
/// Both ways: EphemeralStore bytes, never stored.
pub const PRESENCE: u8 = 6;
/// S→C: UTF-8 JSON `{"hash","state","error"}` when media-jobs finishes with a
/// blob this project references (CD-79). State is `ready`, `invalid` or `failed`.
pub const BLOB: u8 = 7;

/// Why the relay refused an update (or the join).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Invalid,
    MissingDeps,
    BadPeer,
    Forbidden,
    /// Join refused: bad or missing token, or no access to the project.
    Unauthorized,
    /// A reason this version doesn't know.
    Other(u8),
}

impl Reason {
    pub fn from_u8(b: u8) -> Reason {
        match b {
            1 => Reason::Invalid,
            2 => Reason::MissingDeps,
            3 => Reason::BadPeer,
            4 => Reason::Forbidden,
            5 => Reason::Unauthorized,
            n => Reason::Other(n),
        }
    }
    pub fn to_u8(self) -> u8 {
        match self {
            Reason::Invalid => 1,
            Reason::MissingDeps => 2,
            Reason::BadPeer => 3,
            Reason::Forbidden => 4,
            Reason::Unauthorized => 5,
            Reason::Other(n) => n,
        }
    }
}

/// One message: header and body.
pub fn frame(kind: u8, seq: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + body.len());
    out.push(kind);
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(body);
    out
}

/// A parsed frame, borrowing its body.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    pub kind: u8,
    pub seq: u32,
    pub body: &'a [u8],
}

/// `None` when `data` is shorter than the header.
pub fn parse_frame(data: &[u8]) -> Option<Frame<'_>> {
    if data.len() < HEADER {
        return None;
    }
    Some(Frame {
        kind: data[0],
        seq: u32::from_be_bytes([data[1], data[2], data[3], data[4]]),
        body: &data[HEADER..],
    })
}

/// `[u16 token len][token][version vector]`; `None` when the token is over 65535 bytes.
pub fn join_body(token: &str, vv: &[u8]) -> Option<Vec<u8>> {
    let t = token.as_bytes();
    let len = u16::try_from(t.len()).ok()?;
    let mut body = Vec::with_capacity(2 + t.len() + vv.len());
    body.extend_from_slice(&len.to_be_bytes());
    body.extend_from_slice(t);
    body.extend_from_slice(vv);
    Some(body)
}

/// Splits a `join` body into token and version vector.
pub fn parse_join(body: &[u8]) -> Option<(&str, &[u8])> {
    let len = u16::from_be_bytes([*body.first()?, *body.get(1)?]) as usize;
    let token = std::str::from_utf8(body.get(2..2 + len)?).ok()?;
    Some((token, &body[2 + len..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let f = frame(UPDATE, 0x0102_0304, b"abc");
        assert_eq!(&f[..5], &[3, 1, 2, 3, 4]);
        let p = parse_frame(&f).unwrap();
        assert_eq!((p.kind, p.seq, p.body), (UPDATE, 0x0102_0304, &b"abc"[..]));
        assert!(parse_frame(&[1, 2]).is_none());
    }

    #[test]
    fn join_round_trips() {
        let b = join_body("tok", &[9, 9]).unwrap();
        assert_eq!(b, [0, 3, b't', b'o', b'k', 9, 9]);
        assert_eq!(parse_join(&b), Some(("tok", &[9u8, 9][..])));
        assert!(parse_join(&[0, 9, 1]).is_none());
    }

    #[test]
    fn reasons_round_trip() {
        for n in 0..=255u8 {
            assert_eq!(Reason::from_u8(n).to_u8(), n);
        }
        assert_eq!(Reason::Forbidden.to_u8(), 4);
    }
}
