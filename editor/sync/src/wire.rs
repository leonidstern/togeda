//! Relay wire frames (services/relay/src/proto.rs, CD-51).
//!
//! Every binary WebSocket message is `[type u8][seq u32 big-endian][body]`.
//! The types are copied, not shared: `services/common` pulls in axum, sqlx and
//! jsonwebtoken and does not even hold the frame types (they live in the relay
//! binary). `tests::constants_match_the_services` reads the service sources
//! when they are next to this crate and fails when the numbers drift.

use crate::Error;

/// Must equal `PROTOCOL` in `services/common/src/lib.rs` and
/// `web/src/protocol.ts`; older clients are turned away.
pub const PROTOCOL: u32 = 6;
/// The relay closes with this code when this client is older than it.
pub const CLOSE_RELOAD: u16 = 4426;
/// Under the relay's 256 KiB message cap (CD-50), with room for the frame.
pub const MAX_UPDATE: usize = 192 * 1024;

/// C→S `[u16 token len][token][client version vector]`.
pub const JOIN: u8 = 1;
/// S→C `[u8 role][u32 colour][u32 vv len][server vv][missing updates]`.
pub const JOINED: u8 = 2;
/// Both ways: a Loro update. The client's seq comes back in its ack or reject.
pub const UPDATE: u8 = 3;
/// S→C after the durable write. Empty body.
pub const ACK: u8 = 4;
/// S→C `[u8 reason][server version vector]`.
pub const REJECT: u8 = 5;
/// Both ways: EphemeralStore bytes, never stored.
pub const PRESENCE: u8 = 6;
/// S→C: UTF-8 JSON `{"hash","state","error"}` when media-jobs finishes a blob.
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

/// A person's role in a project. Wire values 0 to 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Owner = 0,
    Editor = 1,
    Commenter = 2,
    Viewer = 3,
}

impl Role {
    pub fn from_u8(b: u8) -> Role {
        match b {
            0 => Role::Owner,
            1 => Role::Editor,
            2 => Role::Commenter,
            _ => Role::Viewer,
        }
    }
    /// May change the project doc.
    pub fn edits(self) -> bool {
        self <= Role::Editor
    }
    /// May write to the comments doc (CD-7).
    pub fn comments(self) -> bool {
        self <= Role::Commenter
    }
}

/// Which doc a socket carries: the project, or the comments (own socket,
/// `?doc=comments`, no presence).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DocKind {
    #[default]
    Project,
    Comments,
}

impl DocKind {
    pub fn can_edit(self, role: Role) -> bool {
        match self {
            DocKind::Project => role.edits(),
            DocKind::Comments => role.comments(),
        }
    }
}

pub fn frame(kind: u8, seq: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + body.len());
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

pub fn parse_frame(data: &[u8]) -> Result<Frame<'_>, Error> {
    if data.len() < 5 {
        return Err(Error::Protocol("frame shorter than 5 bytes".into()));
    }
    Ok(Frame {
        kind: data[0],
        seq: u32::from_be_bytes([data[1], data[2], data[3], data[4]]),
        body: &data[5..],
    })
}

/// `[u16 token len][token][version vector]`.
pub fn join_body(token: &str, vv: &[u8]) -> Result<Vec<u8>, Error> {
    let t = token.as_bytes();
    let len = u16::try_from(t.len()).map_err(|_| Error::Protocol("token too long".into()))?;
    let mut body = Vec::with_capacity(2 + t.len() + vv.len());
    body.extend_from_slice(&len.to_be_bytes());
    body.extend_from_slice(t);
    body.extend_from_slice(vv);
    Ok(body)
}

/// What the relay says after a join.
#[derive(Debug, Clone)]
pub struct Joined<'a> {
    pub role: Role,
    pub colour: u32,
    pub server_vv: &'a [u8],
    /// Updates (or a snapshot, for a client with nothing) the client lacks.
    pub missing: &'a [u8],
}

pub fn parse_joined(body: &[u8]) -> Result<Joined<'_>, Error> {
    if body.len() < 9 {
        return Err(Error::Protocol("joined too short".into()));
    }
    let colour = u32::from_be_bytes([body[1], body[2], body[3], body[4]]);
    let vv_len = u32::from_be_bytes([body[5], body[6], body[7], body[8]]) as usize;
    let server_vv = body
        .get(9..9 + vv_len)
        .ok_or_else(|| Error::Protocol("joined vv cut off".into()))?;
    Ok(Joined {
        role: Role::from_u8(body[0]),
        colour,
        server_vv,
        missing: &body[9 + vv_len..],
    })
}

pub fn joined_body(role: Role, colour: u32, server_vv: &[u8], missing: &[u8]) -> Vec<u8> {
    let mut b = vec![role as u8];
    b.extend_from_slice(&colour.to_be_bytes());
    b.extend_from_slice(&(server_vv.len() as u32).to_be_bytes());
    b.extend_from_slice(server_vv);
    b.extend_from_slice(missing);
    b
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
        assert!(parse_frame(&[1, 2]).is_err());
    }

    #[test]
    fn join_and_joined_bodies() {
        let b = join_body("tok", &[9, 9]).unwrap();
        assert_eq!(b, [0, 3, b't', b'o', b'k', 9, 9]);
        let j = joined_body(Role::Editor, 7, &[1, 2, 3], &[4, 5]);
        let p = parse_joined(&j).unwrap();
        assert_eq!((p.role, p.colour, p.server_vv, p.missing), (Role::Editor, 7, &[1u8, 2, 3][..], &[4u8, 5][..]));
        assert!(parse_joined(&[0; 4]).is_err());
    }

    #[test]
    fn roles() {
        assert!(Role::Editor.edits() && !Role::Commenter.edits());
        assert!(DocKind::Comments.can_edit(Role::Commenter));
        assert!(!DocKind::Project.can_edit(Role::Commenter));
        assert!(!DocKind::Comments.can_edit(Role::Viewer));
    }

    /// The service sources sit next to this crate in the repo; when they
    /// change, this fails and the copies above need the same change.
    #[test]
    fn constants_match_the_services() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let read = |p: &str| std::fs::read_to_string(root.join(p)).ok();
        if let Some(lib) = read("services/common/src/lib.rs") {
            let want = format!("pub const PROTOCOL: u32 = {PROTOCOL};");
            assert!(lib.contains(&want), "PROTOCOL changed in services/common");
        }
        if let Some(ts) = read("web/src/protocol.ts") {
            assert!(ts.contains(&format!("PROTOCOL = {PROTOCOL};")), "PROTOCOL changed in web");
        }
        if let Some(p) = read("services/relay/src/proto.rs") {
            for (name, v) in [("JOIN", JOIN), ("JOINED", JOINED), ("UPDATE", UPDATE), ("ACK", ACK), ("REJECT", REJECT), ("PRESENCE", PRESENCE), ("BLOB", BLOB)] {
                assert!(p.contains(&format!("pub const {name}: u8 = {v};")), "{name} changed in relay proto");
            }
        }
        if let Some(m) = read("services/relay/src/main.rs") {
            assert!(m.contains(&format!("const CLOSE_RELOAD: u16 = {CLOSE_RELOAD};")));
        }
    }
}
