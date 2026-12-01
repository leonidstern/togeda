//! The socket under the relay client, as a trait so tests can swap it.

use async_trait::async_trait;

use crate::Result;

#[derive(Clone, Debug)]
pub struct ConnectRequest {
    /// Full `ws(s)://…/v1?project=…&key=…&v=6[&dev_user=…][&doc=comments][&link=…]`.
    pub url: String,
    /// The relay checks `Origin` when `ALLOWED_ORIGINS` is set (staging):
    /// a native client has none and must send an allowed one.
    pub origin: Option<String>,
}

#[derive(Debug)]
pub enum Incoming {
    /// One binary message (a relay frame).
    Frame(Vec<u8>),
    /// The socket ended; `code` is the close code when the peer sent one.
    Closed { code: Option<u16> },
}

#[async_trait]
pub trait Connection: Send {
    async fn send(&mut self, data: Vec<u8>) -> Result<()>;
    /// Cancel safe: dropping the future loses nothing.
    async fn recv(&mut self) -> Incoming;
    async fn close(&mut self);
}

#[async_trait]
pub trait Transport: Send + Sync {
    async fn connect(&self, req: &ConnectRequest) -> Result<Box<dyn Connection>>;
}
