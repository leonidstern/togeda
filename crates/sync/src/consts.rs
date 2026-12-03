//! What this client and the services agree on.

/// What the web page, this client and the services must agree on: the api's `PROTOCOL` (services/common lib.rs)
/// and `web/src/protocol.ts` (tests/web.rs checks the page's). Bump all of them together when a change means an open
/// page or a running app can no longer work with the new services: the api then answers 426 ("Update Togeda").
pub const PROTOCOL: u32 = 7;

/// A project's two docs: the project itself, and its comments (CD-7).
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
}
