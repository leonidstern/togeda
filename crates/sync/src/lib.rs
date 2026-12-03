//! `togeda-sync`: the Rust client of Togeda's relay and api, so the GPUI
//! editor can open online projects with no web view (migration M1b).
//!
//! * [`RelayClient`]: one socket per doc (project, comments) keeping a
//!   `loro::LoroDoc` in step with the room, with presence, batching, acks and
//!   reconnection; the socket is a [`Transport`] so tests swap it.
//! * [`Api`]: the REST calls the editor needs first, typed.
//! * [`Outbox`]: api calls made offline, sent later in order.
//! * [`Edge`]: one original sent to the media edge with an upload claim.
//!
//! Wire constants and frames come from `togeda-wire` (`crates/wire`), the one
//! definition the services use too.
//!
//! # Not here, on purpose
//!
//! * Durability of the doc: the editor's project crate keeps the doc on disk
//!   (the page's IndexedDB log). This client sends what the doc holds and
//!   does not wait for a disk write. Unacked edits are rebuilt at the next
//!   join from the doc's version vector, so a restart loses nothing.
//! * Peer locks (Web Locks): a desktop process owns its peer id.
//! * The 10-minute sleep of a hidden tab, and "local project" publish: the
//!   editor decides when to call `RelayClient::spawn`.
//! * Sign-in: tokens come from a [`TokenSource`].

pub mod account;
pub mod api;
pub mod auth;
pub mod docs;
pub mod edge;
pub mod error;
pub mod outbox;
pub mod relay;
pub mod transport;
mod tls;
pub mod wire;
pub mod ws;

pub use api::{Api, ProjectFilter};
pub use auth::{Credentials, StaticToken, TokenSource};
pub use edge::Edge;
pub use error::{Error, Result};
pub use outbox::Outbox;
pub use relay::{Event, NetState, RelayClient, RelayOptions, Status};
pub use transport::{ConnectRequest, Connection, Incoming, Transport};
pub use wire::{DocKind, Role, PROTOCOL};
pub use ws::WsTransport;

/// Test support: an in-process relay that speaks the real frames.
#[doc(hidden)]
pub mod fake;
/// Test support: the api's docs routes over docs in memory.
#[doc(hidden)]
pub mod fake_docs;
