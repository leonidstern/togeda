use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("websocket: {0}")]
    Ws(#[from] tokio_tungstenite::tungstenite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    /// The app's own `error` message (code, text).
    #[error("the app said {code}: {message}")]
    App { code: String, message: String },
    /// A request's answer never came.
    #[error("timed out waiting for {0}")]
    Timeout(&'static str),
    /// The app closed the connection.
    #[error("the app closed the connection")]
    Closed,
    /// The app didn't prove it holds our token (another program on the port).
    #[error("the app on the port didn't prove it holds the pairing")]
    BadMac,
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
