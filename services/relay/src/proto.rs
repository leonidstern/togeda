//! Wire frames (CD-51). Every binary WebSocket message is
//! `[type u8][seq u32 big-endian][body]`. A spike-sized subset of the spec's
//! message list; loro-protocol framing (CD-50, Q6) is not used yet.

use axum::extract::ws::Message;

pub use togeda_wire::{parse_join, Reason, ACK, BLOB, JOIN, JOINED, PRESENCE, REJECT, UPDATE};

pub fn frame(kind: u8, seq: u32, body: &[u8]) -> Message {
    Message::Binary(togeda_wire::frame(kind, seq, body).into())
}
