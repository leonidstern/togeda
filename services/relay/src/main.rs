//! Sync relay (CD-50 to CD-60).
//!
//! One room per project doc on this node: the project doc and the comments
//! doc (CD-7) each have their own room and socket (`?doc=comments`). An
//! update is validated, imported and forwarded at once, written to Postgres
//! behind it (group commit), and acked once written (CD-53, CD-54). Role and link changes from
//! the api arrive as `NOTIFY role_change` and make the project's rooms
//! close their sockets, so clients rejoin with their new role (CD-91). Rooms
//! pack their history into the bucket and trim the update log (CD-58). Not
//! yet here: consistent hashing over several nodes, presence rate limits,
//! and loro-protocol framing.

mod proto;
mod room;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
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

use common::auth::{self, Auth, AuthError};
use proto::{frame, Reason, JOIN, PRESENCE, REJECT, UPDATE};
use room::{DocKind, Room, RoomMsg};

/// A room with no connections unloads after this long (CD-57).
/// Close code for a page older than this relay (common::PROTOCOL): the page
/// stops reconnecting and shows "Reload to keep working".
const CLOSE_RELOAD: u16 = togeda_wire::CLOSE_RELOAD;
const IDLE: Duration = Duration::from_secs(300);

struct App {
    db: PgPool,
    auth: Auth,
    node: String,
    /// Allowed `Origin` values (CD-102). Empty allows any, for local dev.
    origins: Vec<String>,
    writes: mpsc::UnboundedSender<room::WriteReq>,
    rooms: Mutex<HashMap<String, mpsc::UnboundedSender<RoomMsg>>>,
    /// One lock per room being loaded: joins to the same room wait on it and
    /// share the load; `rooms` is never held while a room loads.
    loading: std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>,
    next_conn: AtomicU64,
    /// Packed history (CD-58); None keeps every update in Postgres.
    store: Option<common::store::Store>,
}

type Shared = Arc<App>;

impl App {
    fn new(
        db: PgPool,
        auth: Auth,
        origins: Vec<String>,
        store: Option<common::store::Store>,
    ) -> Shared {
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
            loading: std::sync::Mutex::new(HashMap::new()),
            next_conn: AtomicU64::new(1),
            store,
        })
    }

    async fn room(
        self: &Shared,
        project: &str,
        kind: DocKind,
    ) -> Result<mpsc::UnboundedSender<RoomMsg>, String> {
        let key = room_key(project, kind);
        if let Some(tx) = self.loaded(&key).await {
            return Ok(tx);
        }
        // Loading a cold room takes a while: only joins to this same room wait
        // for it, the map stays free for the others and for role notices.
        let gate = self
            .loading
            .lock()
            .unwrap()
            .entry(key.clone())
            .or_default()
            .clone();
        let loaded = {
            let _turn = gate.lock().await;
            match self.loaded(&key).await {
                // Another join loaded it while this one waited.
                Some(tx) => Ok(tx),
                None => {
                    let room = Room::load(
                        project.to_string(),
                        kind,
                        &self.node,
                        &self.db,
                        self.writes.clone(),
                        self.store.clone(),
                    )
                    .await;
                    match room {
                        Ok(room) => {
                            let (tx, rx) = mpsc::unbounded_channel();
                            self.rooms.lock().await.insert(key.clone(), tx.clone());
                            tokio::spawn(run_room(room, rx, self.clone()));
                            Ok(tx)
                        }
                        Err(e) => Err(e),
                    }
                }
            }
        };
        // Forget the gate when nobody else waits on it (they took their copy
        // under this same lock, so the count can't change meanwhile).
        let mut loading = self.loading.lock().unwrap();
        if Arc::strong_count(&gate) == 2 {
            loading.remove(&key);
        }
        loaded
    }

    async fn loaded(&self, key: &str) -> Option<mpsc::UnboundedSender<RoomMsg>> {
        let rooms = self.rooms.lock().await;
        rooms.get(key).filter(|tx| !tx.is_closed()).cloned()
    }
}

/// Rooms are keyed by project id and doc.
fn room_key(project: &str, kind: DocKind) -> String {
    format!("{project}/{}", kind.as_str())
}

/// The api sends `NOTIFY role_change, '<project id>'` after any change to
/// members or the share link. Every connection to that project rejoins.
async fn role_events(app: Shared) {
    loop {
        let mut listener = match PgListener::connect_with(&app.db).await {
            Ok(l) => l,
            Err(e) => {
                tracing::error!("role listener: {e}");
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        if let Err(e) = listener.listen("role_change").await {
            tracing::error!("listen role_change: {e}");
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        }
        while let Ok(n) = listener.recv().await {
            let rooms = app.rooms.lock().await;
            for kind in [DocKind::Project, DocKind::Comments] {
                if let Some(room) = rooms.get(&room_key(n.payload(), kind)) {
                    let _ = room.send(RoomMsg::Rejoin);
                }
            }
        }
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
                if let Some(room) = rooms.get(&room_key(&p, DocKind::Project)) {
                    let _ = room.send(RoomMsg::Blob {
                        json: payload.clone(),
                    });
                }
            }
        }
    }
}

/// The api's `NOTIFY jam_import, '<project id>'`: the Session app uploaded
/// a jam, and the project's room (loaded for it if need be) imports it. At
/// start, jams left waiting or half done are imported (one relay node).
async fn jam_events(app: Shared) {
    loop {
        let mut listener = match PgListener::connect_with(&app.db).await {
            Ok(l) => l,
            Err(e) => {
                tracing::error!("jam listener: {e}");
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        if let Err(e) = listener.listen("jam_import").await {
            tracing::error!("listen jam_import: {e}");
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        }
        // a jam left half done by a node that stopped goes back in the queue
        let waiting: Vec<String> = sqlx::query_scalar(
            "update jam_imports set state = 'pending'
             where state = 'pending' or (state = 'running' and created_at < now() - interval '1 minute')
             returning project::text",
        )
        .fetch_all(&app.db)
        .await
        .unwrap_or_default();
        for project in waiting {
            tokio::spawn(import_jam(app.clone(), project));
        }
        while let Ok(n) = listener.recv().await {
            tokio::spawn(import_jam(app.clone(), n.payload().to_string()));
        }
    }
}

/// Every node hears the notice. The node with the room open imports at once;
/// the others look again after a moment and load the room only if the jam is
/// still waiting, so a room isn't taken from the node that has it open.
async fn import_jam(app: Shared, project: String) {
    let open = app
        .rooms
        .lock()
        .await
        .get(&room_key(&project, DocKind::Project))
        .is_some_and(|r| !r.is_closed());
    if !open {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let waiting: bool = sqlx::query_scalar(
            "select exists (select 1 from jam_imports where project = $1::uuid and state = 'pending')",
        )
        .bind(&project)
        .fetch_one(&app.db)
        .await
        .unwrap_or(false);
        if !waiting {
            return;
        }
    }
    match app.room(&project, DocKind::Project).await {
        Ok(room) => {
            let _ = room.send(RoomMsg::Jam);
        }
        Err(e) => tracing::error!(project, "jam room: {e}"),
    }
}

async fn run_room(mut room: Room, mut rx: mpsc::UnboundedReceiver<RoomMsg>, app: Shared) {
    let key = room_key(&room.project, room.kind);
    let mut tick = tokio::time::interval(room::TICK);
    let mut idle_since = tokio::time::Instant::now();
    loop {
        let msg = tokio::select! {
            m = rx.recv() => m,
            // Writes landing (acks) and packs finishing, while messages keep coming.
            done = room.background(), if room.busy() => {
                if !room.finished(done) {
                    break;
                }
                continue;
            }
            _ = tick.tick() => {
                room.tick().await;
                if !room.is_idle() {
                    idle_since = tokio::time::Instant::now();
                    continue;
                }
                if idle_since.elapsed() < IDLE {
                    continue;
                }
                // Unload under the map lock, unless something arrived meanwhile.
                let mut rooms = app.rooms.lock().await;
                match rx.try_recv() {
                    Ok(m) => Some(m),
                    Err(_) => {
                        rooms.remove(&key);
                        drop(rooms);
                        room.unload().await;
                        tracing::info!(project = %room.project, "room unloaded");
                        return;
                    }
                }
            }
        };
        let Some(msg) = msg else { break };
        if !room.handle(msg).await {
            break;
        }
    }
    app.rooms.lock().await.remove(&key);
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
    /// "comments" for the comments doc; the project doc otherwise.
    #[serde(default)]
    doc: String,
    /// Share link token from the page URL (CD-89).
    link: Option<String>,
    /// The page's protocol (common::PROTOCOL); missing on pages older than it.
    v: Option<String>,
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
    if !auth::is_uuid(&q.project) || q.key.len() > 32 || DocKind::parse(&q.doc).is_none() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if common::page_too_old(q.v.as_deref()) {
        // A browser can't read an upgrade's status, so the socket opens and closes with a code.
        return ws.on_upgrade(|mut socket| async move {
            let close = CloseFrame {
                code: CLOSE_RELOAD,
                reason: "reload".into(),
            };
            let _ = socket.send(Message::Close(Some(close))).await;
        });
    }
    ws.max_message_size(togeda_wire::MAX_MESSAGE) // loro-protocol message cap (CD-50)
        .on_upgrade(move |socket| client(socket, q, app))
}

/// Waits for `join`, signs the user in, checks the role, then relays frames.
async fn client(socket: WebSocket, q: JoinQuery, app: Shared) {
    let (mut sink, mut stream) = socket.split();
    let first = tokio::time::timeout(Duration::from_secs(10), stream.next()).await;
    let Ok(Some(Ok(Message::Binary(data)))) = first else {
        return;
    };
    // Err(Refused): the token or the access is wrong, so the client stops.
    // Err(Busy): our side failed (database, JWKS), so the socket just closes
    // and the client reconnects with backoff instead of going view-only.
    enum Fail {
        Refused(String),
        Busy(String),
    }
    let refused = |e: &str| Fail::Refused(e.to_string());
    let joined = async {
        if data.len() < 5 || data[0] != JOIN {
            return Err(refused("expected join"));
        }
        let (token, vv) = proto::parse_join(&data[5..]).ok_or_else(|| refused("bad join"))?;
        let user = app
            .auth
            .identify_opt(&app.db, q.dev_user.as_deref(), token)
            .await
            .map_err(|e| match e {
                AuthError::Token(e) => Fail::Refused(e),
                AuthError::Internal(e) => Fail::Busy(e),
            })?;
        let role = app
            .auth
            .role(&app.db, &q.project, user.as_deref(), q.link.as_deref())
            .await
            .map_err(Fail::Busy)?
            .ok_or_else(|| refused("no access to this project"))?;
        // A song that stays on its owner's Mac and only sends mixes for review
        // (cloud upload pick 2) has no song here: never open or start one.
        let review_only: bool =
            sqlx::query_scalar("select review_only from projects where id = $1::uuid")
                .bind(&q.project)
                .fetch_optional(&app.db)
                .await
                .map_err(|e| Fail::Busy(e.to_string()))?
                .unwrap_or(false);
        if review_only {
            return Err(refused("this project is only on its owner's computer"));
        }
        let kind = DocKind::parse(&q.doc).unwrap_or(DocKind::Project);
        let room = app.room(&q.project, kind).await.map_err(Fail::Busy)?;
        // A signed-out visitor only views; the name keeps presence apart.
        let user = user.unwrap_or_else(|| format!("anon:{}", q.key));
        Ok((user, role, vv.to_vec(), room))
    }
    .await;
    let (user, role, vv, room) = match joined {
        Ok(j) => j,
        Err(Fail::Refused(e)) => {
            tracing::info!(project = %q.project, "join refused: {e}");
            let _ = sink
                .send(frame(REJECT, 0, &[Reason::Unauthorized.to_u8()]))
                .await;
            let _ = sink.close().await;
            return;
        }
        Err(Fail::Busy(e)) => {
            tracing::warn!(project = %q.project, "join failed on our side: {e}");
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
    // The three listeners (roles, blobs, jams) hold one each; the writer,
    // a pack and a version cut may each want one at the same time.
    PgPoolOptions::new()
        .max_connections(10)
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
    let store = common::store::Store::from_env();
    if store.is_none() {
        tracing::warn!("MEDIA_EDGE_URL or MEDIA_TOKEN_SECRET not set: history is never packed");
    }
    let state = App::new(db, Auth::from_env(), origins, store);
    tokio::spawn(blob_events(state.clone()));
    tokio::spawn(role_events(state.clone()));
    tokio::spawn(jam_events(state.clone()));
    let app = app(state).layer(tower_http::trace::TraceLayer::new_for_http());
    common::serve(app, 8080).await
}

#[cfg(test)]
mod tests;
