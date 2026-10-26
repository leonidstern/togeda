//! Sync relay (CD-50 to CD-60).
//!
//! Placeholder until the live sync prototype moves in: it forwards binary
//! frames between the sockets of one room. No auth, no Loro, no Postgres
//! writes yet, so nothing here is durable.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::broadcast;

type Frame = (u64, axum::body::Bytes);

#[derive(Clone, Default)]
struct AppState {
    rooms: Arc<Mutex<HashMap<String, broadcast::Sender<Frame>>>>,
    next_id: Arc<AtomicU64>,
    /// Allowed `Origin` values (CD-102). Empty allows any, for local dev.
    origins: Arc<Vec<String>>,
}

#[derive(Deserialize)]
struct JoinQuery {
    room: String,
}

pub fn app(origins: Vec<String>) -> Router {
    let state = AppState {
        origins: Arc::new(origins),
        ..Default::default()
    };
    Router::new()
        .route(
            "/healthz",
            get(|| async { Json(common::Health::ok("relay")) }),
        )
        .route("/v1", get(join))
        .with_state(state)
}

async fn join(
    ws: WebSocketUpgrade,
    headers: HeaderMap,
    Query(q): Query<JoinQuery>,
    State(state): State<AppState>,
) -> Response {
    let origin = headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !state.origins.is_empty() && !state.origins.iter().any(|o| o == origin) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if q.room.is_empty() || q.room.len() > 64 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    ws.max_message_size(256 * 1024) // loro-protocol message cap (CD-50)
        .on_upgrade(move |socket| run(socket, q.room, state))
}

async fn run(socket: WebSocket, room: String, state: AppState) {
    let id = state.next_id.fetch_add(1, Ordering::Relaxed);
    let tx = {
        let mut rooms = state.rooms.lock().unwrap();
        rooms
            .entry(room.clone())
            .or_insert_with(|| broadcast::channel(256).0)
            .clone()
    };
    let mut rx = tx.subscribe();
    let (mut sink, mut stream) = socket.split();

    let forward = async {
        loop {
            match rx.recv().await {
                Ok((from, bytes)) if from != id => {
                    if sink.send(Message::Binary(bytes)).await.is_err() {
                        break;
                    }
                }
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!(%room, id, n, "slow client dropped frames");
                    break;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    let receive = async {
        while let Some(Ok(msg)) = stream.next().await {
            match msg {
                Message::Binary(bytes) => {
                    let _ = tx.send((id, bytes));
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    };
    tokio::select! { _ = forward => {}, _ = receive => {} }

    let mut rooms = state.rooms.lock().unwrap();
    if tx.receiver_count() <= 1 {
        rooms.remove(&room);
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    common::init_tracing();
    let origins = std::env::var("ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let app = app(origins).layer(tower_http::trace::TraceLayer::new_for_http());
    common::serve(app, 8080).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::tungstenite::Message as T;

    #[tokio::test]
    async fn forwards_binary_frames_within_a_room_only() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app(vec![])).await.unwrap() });

        let url = |room: &str| format!("ws://{addr}/v1?room={room}");
        let (mut a, _) = tokio_tungstenite::connect_async(url("p1")).await.unwrap();
        let (mut b, _) = tokio_tungstenite::connect_async(url("p1")).await.unwrap();
        let (mut c, _) = tokio_tungstenite::connect_async(url("p2")).await.unwrap();
        // Let all three subscribe before sending.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        a.send(T::Binary(vec![1, 2, 3].into())).await.unwrap();
        let got = b.next().await.unwrap().unwrap();
        assert_eq!(got.into_data().as_ref(), &[1, 2, 3]);

        let other = tokio::time::timeout(std::time::Duration::from_millis(100), c.next()).await;
        assert!(other.is_err(), "another room must not receive the frame");
    }
}
