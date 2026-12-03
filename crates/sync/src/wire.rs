//! Relay wire frames (CD-51).
//!
//! Every binary WebSocket message is `[type u8][seq u32 big-endian][body]`.
//! The types, constants and frame layout live in `togeda-wire`, shared with
//! the services; what is here is the client's own (roles, joined body, errors).

use crate::Error;

pub use togeda_wire::{
    frame, Frame, Reason, ACK, BLOB, CLOSE_RELOAD, JOIN, JOINED, MAX_UPDATE, PRESENCE, PROTOCOL, REJECT, UPDATE,
};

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
    /// The api's name for it (`/docs/{doc}/updates`).
    pub fn as_str(self) -> &'static str {
        match self {
            DocKind::Project => "project",
            DocKind::Comments => "comments",
        }
    }
    pub fn can_edit(self, role: Role) -> bool {
        match self {
            DocKind::Project => role.edits(),
            DocKind::Comments => role.comments(),
        }
    }
}

pub fn parse_frame(data: &[u8]) -> Result<Frame<'_>, Error> {
    togeda_wire::parse_frame(data).ok_or_else(|| Error::Protocol("frame shorter than 5 bytes".into()))
}

/// `[u16 token len][token][version vector]`.
pub fn join_body(token: &str, vv: &[u8]) -> Result<Vec<u8>, Error> {
    togeda_wire::join_body(token, vv).ok_or_else(|| Error::Protocol("token too long".into()))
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
}
