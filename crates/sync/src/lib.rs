//! `togeda-sync`: the Rust client of Togeda's api, so the GPUI editor can share projects with no web view.
//!
//! * [`docs`]: a project's two Loro docs over plain api calls (`push` what the server lacks, `pull` what came);
//!   no relay since 2026-12-03 (sharing is for listening and reviewing, nobody else edits a project).
//! * [`Api`]: the REST calls the editor needs, typed.
//! * [`Outbox`]: api calls made offline, sent later in order.
//! * [`Edge`]: one original sent to the media edge with an upload claim.
//!
//! # Not here, on purpose
//!
//! * Durability of the doc: the editor's project crate keeps the doc on disk. This client sends what the doc holds
//!   the server lacks (by version vector), so a restart loses nothing.
//! * When to send and ask: the editor decides (crates/app push.rs).
//! * Sign-in: tokens come from a [`TokenSource`].

pub mod account;
pub mod api;
pub mod auth;
pub mod consts;
pub mod docs;
pub mod edge;
pub mod error;
pub mod outbox;
mod tls;

pub use api::{Api, ProjectFilter};
pub use auth::{Credentials, StaticToken, TokenSource};
pub use consts::{DocKind, PROTOCOL};
pub use edge::Edge;
pub use error::{Error, Result};
pub use outbox::Outbox;

/// Test support: the api's docs routes over docs in memory.
#[doc(hidden)]
pub mod fake_docs;
