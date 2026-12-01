//! One error type for the relay client and the api client.

#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    /// No answer at all: DNS, TCP, TLS, a dropped socket.
    #[error("network: {0}")]
    Network(String),
    /// The api answered with an error status. `message` is its `error` field.
    #[error("http {status}: {message}")]
    Http { status: u16, message: String },
    /// A frame or a reply that is not what the protocol says.
    #[error("protocol: {0}")]
    Protocol(String),
    /// The services are newer than this client (relay close 4426, api 426).
    #[error("this client is older than the services: update the editor")]
    NeedReload,
    #[error("closed")]
    Closed,
    #[error("io: {0}")]
    Io(String),
}

impl Error {
    /// A 5xx, or no answer: worth another try later. 401, 408, 409 and 429
    /// are "later" too, as the page's outbox treats them (web/src/outbox.ts).
    pub fn is_later(&self) -> bool {
        match self {
            Error::Network(_) | Error::Closed => true,
            Error::Http { status, .. } => *status >= 500 || *status == 0 || [401, 408, 409, 429].contains(status),
            _ => false,
        }
    }
    pub fn status(&self) -> Option<u16> {
        match self {
            Error::Http { status, .. } => Some(*status),
            _ => None,
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Error::Network(e.to_string())
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
