//! The real transport: tokio-tungstenite over rustls.

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::transport::{ConnectRequest, Connection, Incoming, Transport};
use crate::{Error, Result};

#[derive(Default, Clone, Copy)]
pub struct WsTransport;

struct WsConnection {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

#[async_trait]
impl Transport for WsTransport {
    async fn connect(&self, req: &ConnectRequest) -> Result<Box<dyn Connection>> {
        crate::tls::init();
        let mut r = req
            .url
            .as_str()
            .into_client_request()
            .map_err(|e| Error::Protocol(format!("bad relay url: {e}")))?;
        if let Some(o) = &req.origin {
            r.headers_mut().insert(
                "origin",
                o.parse().map_err(|_| Error::Protocol("bad origin".into()))?,
            );
        }
        let (ws, _) = tokio_tungstenite::connect_async(r)
            .await
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Box::new(WsConnection { ws }))
    }
}

#[async_trait]
impl Connection for WsConnection {
    async fn send(&mut self, data: Vec<u8>) -> Result<()> {
        self.ws
            .send(Message::Binary(data.into()))
            .await
            .map_err(|e| Error::Network(e.to_string()))
    }

    async fn recv(&mut self) -> Incoming {
        loop {
            match self.ws.next().await {
                Some(Ok(Message::Binary(b))) => return Incoming::Frame(b.to_vec()),
                Some(Ok(Message::Close(c))) => {
                    return Incoming::Closed { code: c.map(|c| u16::from(c.code)) }
                }
                Some(Ok(_)) => continue, // text, ping, pong: the relay sends none that matter
                Some(Err(_)) | None => return Incoming::Closed { code: None },
            }
        }
    }

    async fn close(&mut self) {
        let _ = self.ws.close(None).await;
    }
}
