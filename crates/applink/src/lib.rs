//! Rust client of the Togeda engine (native/services): typed messages ([`msg`]) to and from it.
//!
//! The editor's own engine runs in its process and is reached directly ([`conn`], togeda_engine.h
//! `togeda_engine_connect`): no socket, port or pairing. A Togeda running beside it is reached over its loopback
//! WebSocket: [`AppLink`] reads where it listens and the window's pairing from `<data>/app-link.json`, and [`Client`]
//! connects with the window's origin and proves it holds the pairing token (HMAC). [`Media`] is the second
//! connection, for media. See README.md.

pub mod client;
pub mod conn;
pub mod error;
pub mod link;
pub mod media;
pub mod msg;

pub use conn::{Dialer, Frame, Opener, Pipe};
pub use client::{Analysis, Client, Events, Loaded, RecFrom, RecTake};
pub use error::{Error, Result};
pub use link::AppLink;
pub use media::{Media, Meta, PcmResult};
pub use msg::{ClientMsg, ServerMsg};
