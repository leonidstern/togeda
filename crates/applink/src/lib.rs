//! Rust client of the Togeda app's local WebSocket (native/services).
//!
//! The GPUI editor is not a web page, so it reaches the C++ app the way the window's page does:
//! [`AppLink`] reads where the app listens and the window's pairing from `<data>/app-link.json`,
//! [`Client`] connects with the window's origin, proves it holds the pairing token (HMAC, as
//! web/src/arrange/bridge/client.ts) and then speaks typed messages ([`msg`]); [`Media`] is the
//! second socket for media (web/src/media/app.ts). See README.md.

pub mod client;
pub mod error;
pub mod link;
pub mod media;
pub mod msg;

pub use client::{Analysis, Client, Events, Loaded, RecFrom, RecTake};
pub use error::{Error, Result};
pub use link::AppLink;
pub use media::{Media, Meta, PcmResult};
pub use msg::{ClientMsg, ServerMsg};
