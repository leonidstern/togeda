//! Sync relay (CD-50 to CD-60).
//!
//! One room per project on this node, holding the project's Loro doc. An
//! update is validated, imported, written to Postgres (group commit), and
//! only then forwarded and acked (CD-53, CD-54). Not yet here: the comments
//! doc, compaction to snapshots (CD-58), consistent hashing over several
//! nodes, presence rate limits, and loro-protocol framing.

mod proto;
mod room;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use sqlx::postgres::{PgListener, PgPoolOptions};
use sqlx::PgPool;
use tokio::sync::{mpsc, Mutex};

use common::auth::{self, Auth};
use proto::{frame, Reason, JOIN, PRESENCE, REJECT, UPDATE};
use room::{Room, RoomMsg};

/// A room with no connections unloads after this long (CD-57).
const IDLE: Duration = Duration::from_secs(300);

struct App {
    db: PgPool,
    auth: Auth,
    node: String,
    /// Allowed `Origin` values (CD-102). Empty allows any, for local dev.
    origins: Vec<String>,
    writes: mpsc::UnboundedSender<room::WriteReq>,
    rooms: Mutex<HashMap<String, mpsc::UnboundedSender<RoomMsg>>>,
    next_conn: AtomicU64,
}

type Shared = Arc<App>;

impl App {
    fn new(db: PgPool, auth: Auth, origins: Vec<String>) -> Shared {
        let (writes, rx) = mpsc::unbounded_channel();
        tokio::spawn(room::writer(db.clone(), rx));
        let node = std::env::var("RAILWAY_REPLICA_ID")
            .unwrap_or_else(|_| format!("relay-{}", std::process::id()));
        Arc::new(App {
            db,
            auth,
            node,
            origins,
            writes,
            rooms: Mutex::new(HashMap::new()),
            next_conn: AtomicU64::new(1),
        })
    }

    async fn room(self: &Shared, project: &str) -> Result<mpsc::UnboundedSender<RoomMsg>, String> {
        let mut rooms = self.rooms.lock().await;
        if let Some(tx) = rooms.get(project) {
            if !tx.is_closed() {
                return Ok(tx.clone());
            }
        }
        let room = Room::load(
            project.to_string(),
            &self.node,
            &self.db,
            self.writes.clone(),
        )
        .await?;
        let (tx, rx) = mpsc::unbounded_channel();
        rooms.insert(project.to_string(), tx.clone());
        tokio::spawn(run_room(room, rx, self.clone()));
        Ok(tx)
    }
}

/// Forwards media-jobs' `NOTIFY blob_state` to the loaded rooms of every
/// project that references the hash (CD-79).
async fn blob_events(app: Shared) {
    #[derive(Deserialize)]
    struct Note {
        hash: String,
    }
    loop {
        let mut listener = match PgListener::connect_with(&app.db).await {
            Ok(l) => l,
            Err(e) => {
                tracing::error!("blob listener: {e}");
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        if let Err(e) = listener.listen("blob_state").await {
            tracing::error!("listen blob_state: {e}");
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        }
        while let Ok(n) = listener.recv().await {
            let payload = n.payload().to_string();
            let Ok(note) = serde_json::from_str::<Note>(&payload) else {
                continue;
            };
            let projects: Vec<String> = sqlx::query_scalar(
                "select project::text from blob_refs where hash = decode($1, 'hex')",
            )
            .bind(&note.hash)
            .fetch_all(&app.db)
            .await
            .unwrap_or_default();
            let rooms = app.rooms.lock().await;
            for p in projects {
                if let Some(room) = rooms.get(&p) {
                    let _ = room.send(RoomMsg::Blob {
                        json: payload.clone(),
                    });
                }
            }
        }
    }
}

async fn run_room(mut room: Room, mut rx: mpsc::UnboundedReceiver<RoomMsg>, app: Shared) {
    loop {
        let msg = if room.is_idle() {
            match tokio::time::timeout(IDLE, rx.recv()).await {
                Ok(m) => m,
                Err(_) => {
                    // Unload under the map lock, unless something arrived meanwhile.
                    let mut rooms = app.rooms.lock().await;
                    match rx.try_recv() {
                        Ok(m) => Some(m),
                        Err(_) => {
                            rooms.remove(&room.project);
                            tracing::info!(project = %room.project, "room unloaded");
                            return;
                        }
                    }
                }
            }
        } else {
            rx.recv().await
        };
        let Some(msg) = msg else { break };
        if !room.handle(msg).await {
            break;
        }
    }
    app.rooms.lock().await.remove(&room.project);
    room.close_all();
}

#[derive(Deserialize)]
struct JoinQuery {
    project: String,
    /// Presence key of this tab (its Loro peer ID).
    #[serde(default)]
    key: String,
    /// Dev sign-in, only when SUPABASE_URL is unset.
    dev_user: Option<String>,
}

fn app(state: Shared) -> Router {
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
    State(app): State<Shared>,
) -> Response {
    let origin = headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !app.origins.is_empty() && !app.origins.iter().any(|o| o == origin) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !auth::is_uuid(&q.project) || q.key.len() > 32 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    ws.max_message_size(256 * 1024) // loro-protocol message cap (CD-50)
        .on_upgrade(move |socket| client(socket, q, app))
}

/// Waits for `join`, signs the user in, checks the role, then relays frames.
async fn client(socket: WebSocket, q: JoinQuery, app: Shared) {
    let (mut sink, mut stream) = socket.split();
    let first = tokio::time::timeout(Duration::from_secs(10), stream.next()).await;
    let Ok(Some(Ok(Message::Binary(data)))) = first else {
        return;
    };
    let joined = async {
        if data.len() < 5 || data[0] != JOIN {
            return Err("expected join".to_string());
        }
        let (token, vv) = proto::parse_join(&data[5..]).ok_or("bad join")?;
        let user = app
            .auth
            .identify(&app.db, q.dev_user.as_deref(), token)
            .await?;
        let role = app
            .auth
            .role(&app.db, &q.project, &user)
            .await?
            .ok_or("no access to this project")?;
        let room = app.room(&q.project).await?;
        Ok((user, role, vv.to_vec(), room))
    }
    .await;
    let (user, role, vv, room) = match joined {
        Ok(j) => j,
        Err(e) => {
            tracing::info!(project = %q.project, "join refused: {e}");
            let _ = sink
                .send(frame(REJECT, 0, &[Reason::Unauthorized as u8]))
                .await;
            let _ = sink.close().await;
            return;
        }
    };

    let conn = app.next_conn.fetch_add(1, Ordering::Relaxed);
    let (out, mut out_rx) = mpsc::unbounded_channel::<Message>();
    let pump = tokio::spawn(async move {
        while let Some(m) = out_rx.recv().await {
            let close = matches!(m, Message::Close(_));
            if sink.send(m).await.is_err() || close {
                break;
            }
        }
    });
    let join = RoomMsg::Join {
        conn,
        user,
        role,
        key: q.key.clone(),
        vv,
        out,
    };
    if room.send(join).is_ok() {
        while let Some(Ok(msg)) = stream.next().await {
            let Message::Binary(data) = msg else { continue };
            if data.len() < 5 {
                continue;
            }
            let seq = u32::from_be_bytes([data[1], data[2], data[3], data[4]]);
            let bytes = data[5..].to_vec();
            let m = match data[0] {
                UPDATE => RoomMsg::Update { conn, seq, bytes },
                PRESENCE => RoomMsg::Presence { conn, bytes },
                _ => continue,
            };
            if room.send(m).is_err() {
                break;
            }
        }
        let _ = room.send(RoomMsg::Leave { conn });
    }
    pump.abort();
}

/// Pool with `search_path = daw`, where the api's migrations put our tables.
async fn connect(url: &str) -> PgPool {
    PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(5))
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("set search_path = daw")
                    .execute(&mut *conn)
                    .await?;
                Ok(())
            })
        })
        .connect(url)
        .await
        .expect("connect to DATABASE_URL")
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
    let db = connect(&common::env("DATABASE_URL")).await;
    let state = App::new(db, Auth::from_env(), origins);
    tokio::spawn(blob_events(state.clone()));
    let app = app(state).layer(tower_http::trace::TraceLayer::new_for_http());
    common::serve(app, 8080).await
}

#[cfg(test)]
mod tests;
