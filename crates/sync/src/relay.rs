//! The relay client: one socket per doc (project, or comments), a Loro doc
//! kept in step with the room, presence on the project's socket.
//!
//! It follows web/src/sync/client.ts rule for rule, minus what a desktop
//! process does not have (IndexedDB, Web Locks, tab visibility, the offline
//! "local project" publish step; see lib.rs "Not here"):
//!
//! * join: send token + the doc's version vector; the relay answers `JOINED`
//!   with the role, a colour, its version vector and the updates the client
//!   lacks (a snapshot for a client with nothing).
//! * own edits go up as `UPDATE` frames holding only the ops of this client's
//!   own peers (the relay refuses a bundle with someone else's ops, BadPeer),
//!   split under 192 KiB; the relay's `ACK` comes after its durable write.
//! * edits go out at once with others in the room, within 2 s alone, and at
//!   most every `ms` during `send_slowly(ms)` (plug-in moves, 250 ms).
//! * presence: at most 30 a second, a heartbeat every 10 s, nothing while
//!   alone (it all goes out when someone comes).
//! * reconnect with backoff 1, 2, 4, 8, 16, 30 s (±20 %); close code 4426
//!   means "the services are newer": stop and say so.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use loro::awareness::EphemeralStore;
use loro::{ExportMode, IdSpan, LoroDoc, PeerID, VersionVector};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::time::Instant;

use crate::auth::Credentials;
use crate::transport::{ConnectRequest, Connection, Incoming, Transport};
use crate::wire::{self, DocKind, Reason, Role, ACK, BLOB, JOIN, JOINED, PRESENCE, REJECT, UPDATE};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetState {
    Connecting,
    Online,
    Offline,
}

/// What the editor shows about saving (web `statusText`/`statusState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub net: NetState,
    pub joined: bool,
    /// None before the first join.
    pub role: Option<Role>,
    pub can_edit: bool,
    /// Presence colour index the relay gave this connection (CD-48).
    pub colour: u32,
    /// Own commits the relay has not acked yet.
    pub unacked: usize,
    /// Failed connection attempts in a row (the page says "Can't reach Togeda" from 2).
    pub attempt: u32,
    /// A sentence for the person when saving cannot go on.
    pub problem: Option<String>,
    /// Why the last connection attempt failed (a relay that checks `Origin`
    /// answers 403 to a client that sends none), for logs and a details line.
    pub last_error: Option<String>,
    /// The services are newer than this client: no more tries.
    pub stale: bool,
}

impl Status {
    /// The line under the project name, as the page words it.
    pub fn text(&self) -> String {
        if let Some(p) = &self.problem {
            return p.clone();
        }
        let n = self.unacked;
        let lost = self.net == NetState::Connecting && self.attempt >= 2;
        if n > 0 {
            let s = if n == 1 { "" } else { "s" };
            return if self.net == NetState::Online {
                format!("Saving {n} change{s}…")
            } else {
                let lead = match (self.net, lost) {
                    (NetState::Offline, _) => "Offline · ",
                    (_, true) => "Can't reach Togeda · ",
                    _ => "",
                };
                format!("{lead}{n} unsaved change{s}")
            };
        }
        match self.net {
            NetState::Online => if self.can_edit { "Saved" } else { "View only" }.into(),
            NetState::Offline => "Offline".into(),
            NetState::Connecting if lost => "Can't reach Togeda, retrying".into(),
            NetState::Connecting => "Connecting to Togeda…".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The doc changed. `remote`: from the relay (own commits say `false`).
    Doc { remote: bool },
    /// Someone's presence changed.
    Presence,
    /// Connection, role or save state changed; read `status()`.
    Status,
    /// media-jobs finished with a blob (the frame's JSON).
    Blob(String),
    /// The relay is newer than this client.
    NeedReload,
}

pub struct RelayOptions {
    pub project: String,
    /// `ws://host:8080/v1` (local) or `wss://…/v1`.
    pub relay_url: String,
    pub credentials: Credentials,
    pub doc: DocKind,
    /// `Origin` header for a relay with `ALLOWED_ORIGINS`.
    pub origin: Option<String>,
    /// Other peers whose edits this client sends, besides the doc's own peer
    /// (ops that came from a .togeda file: web `adoptPeers`).
    pub adopted_peers: Vec<PeerID>,
    /// Whether nobody else has the project open. The comments doc has no
    /// presence of its own and takes the project's client's answer here.
    pub alone: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    /// Initial presence (a JSON object: `user`, plus whatever the editor
    /// shares: playhead, selection). `colorIdx` is filled from the join.
    pub presence: serde_json::Value,
    /// Alone, own edits go out together at most this often.
    pub solo_batch: Duration,
    pub backoff: Vec<Duration>,
    /// Randomize backoff by ±20 %.
    pub jitter: bool,
    pub presence_gap: Duration,
    pub heartbeat: Duration,
}

impl RelayOptions {
    pub fn new(project: impl Into<String>, relay_url: impl Into<String>, credentials: Credentials) -> Self {
        RelayOptions {
            project: project.into(),
            relay_url: relay_url.into(),
            credentials,
            doc: DocKind::Project,
            origin: None,
            adopted_peers: vec![],
            alone: None,
            presence: serde_json::json!({}),
            solo_batch: Duration::from_secs(2),
            backoff: [1, 2, 4, 8, 16, 30].map(Duration::from_secs).to_vec(),
            jitter: true,
            presence_gap: Duration::from_millis(33),
            heartbeat: Duration::from_secs(10),
        }
    }
}

/// The relay's address for one connection.
pub fn connect_url(o: &RelayOptions, me: PeerID) -> String {
    let enc = |s: &str| utf8_percent_encode(s, NON_ALPHANUMERIC).to_string();
    let sep = if o.relay_url.contains('?') { '&' } else { '?' };
    let mut u = format!("{}{sep}project={}&key={me}&v={}", o.relay_url, enc(&o.project), wire::PROTOCOL);
    if let Some(d) = &o.credentials.dev_user {
        u.push_str(&format!("&dev_user={}", enc(d)));
    }
    if o.doc == DocKind::Comments {
        u.push_str("&doc=comments");
    }
    if let Some(l) = &o.credentials.link {
        u.push_str(&format!("&link={}", enc(l)));
    }
    u
}

/// Seconds to wait before try number `attempt` (0 based), jitter 0.8..1.2.
pub fn backoff_delay(list: &[Duration], attempt: u32, jitter: Option<f64>) -> Duration {
    let base = list.get((attempt as usize).min(list.len().saturating_sub(1))).copied().unwrap_or(Duration::from_secs(30));
    match jitter {
        Some(r) => base.mul_f64(0.8 + 0.4 * r),
        None => base,
    }
}

enum Cmd {
    Committed,
    SetPresence(serde_json::Value),
    PresenceOut(Vec<u8>),
    SendSlowly(Duration),
    Nudge,
    Visible(bool),
    Online(bool),
    AdoptPeers(Vec<PeerID>),
    Flush(oneshot::Sender<Result<()>>),
    Shutdown,
}

/// Handle to a running client. Cheap to clone.
#[derive(Clone)]
pub struct RelayClient {
    doc: LoroDoc,
    presence: EphemeralStore,
    me: PeerID,
    cmd: mpsc::UnboundedSender<Cmd>,
    status: watch::Receiver<Status>,
    events: broadcast::Sender<Event>,
    done: Arc<tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>>,
    alone_fn: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

impl RelayClient {
    /// Starts the client on the current tokio runtime. `doc` is the project
    /// doc (or the comments doc with `DocKind::Comments`) the editor already
    /// holds; its peer id is this client's own.
    pub fn spawn(doc: LoroDoc, opts: RelayOptions, transport: Arc<dyn Transport>) -> RelayClient {
        let me = doc.peer_id();
        let presence = EphemeralStore::new(30_000);
        let (cmd, cmd_rx) = mpsc::unbounded_channel();
        let (events, _) = broadcast::channel(256);
        let own_now = doc.oplog_vv().get(&me).copied().unwrap_or(0) as i64;
        let initial = Status {
            net: NetState::Connecting,
            joined: false,
            role: None,
            can_edit: true,
            colour: 0,
            unacked: usize::from(own_now > 0),
            attempt: 0,
            problem: None,
            last_error: None,
            stale: false,
        };
        let (status_tx, status) = watch::channel(initial);

        // Loro tells us about commits and local presence from its own
        // threads: both only wake the task.
        let c1 = cmd.clone();
        let sub_doc = doc.subscribe_local_update(Box::new(move |_| c1.send(Cmd::Committed).is_ok()));
        let c2 = cmd.clone();
        let with_presence = opts.doc == DocKind::Project;
        let sub_presence = presence.subscribe_local_updates(Box::new(move |b| {
            !with_presence || c2.send(Cmd::PresenceOut(b.clone())).is_ok()
        }));

        let local = match opts.presence.clone() {
            serde_json::Value::Object(m) => m,
            _ => Default::default(),
        };
        let mut peers: Vec<PeerID> = vec![me];
        for p in &opts.adopted_peers {
            if !peers.contains(p) {
                peers.push(*p);
            }
        }
        let task = Task {
            doc: doc.clone(),
            presence: presence.clone(),
            me,
            kind: opts.doc,
            transport,
            events: events.clone(),
            status_tx,
            cmd_rx,
            _subs: (sub_doc, sub_presence),
            peers,
            sent_to: HashMap::new(),
            inflight: HashMap::new(),
            seq: 0,
            pending: if own_now > 0 { vec![own_now] } else { vec![] },
            acked_own: 0,
            joined: false,
            net: NetState::Connecting,
            role: None,
            can_edit: true,
            colour: 0,
            attempt: 0,
            problem: None,
            last_error: None,
            stale: false,
            online: true,
            visible: true,
            slow: Duration::ZERO,
            slow_until: None,
            last_out: None,
            push_deadline: None,
            local,
            last_presence: None,
            presence_deadline: None,
            flush_waiters: vec![],
            opts,
        };
        let alone_fn = task.opts.alone.clone();
        let handle = tokio::spawn(task.run());
        RelayClient {
            alone_fn,
            doc,
            presence,
            me,
            cmd,
            status,
            events,
            done: Arc::new(tokio::sync::Mutex::new(Some(handle))),
        }
    }

    pub fn doc(&self) -> &LoroDoc {
        &self.doc
    }
    /// The presence key of this client (its Loro peer id, as the page does).
    pub fn me(&self) -> String {
        self.me.to_string()
    }
    pub fn status(&self) -> Status {
        self.status.borrow().clone()
    }
    pub fn watch_status(&self) -> watch::Receiver<Status> {
        self.status.clone()
    }
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
    /// Everyone's presence by key (peer id), this client's included.
    pub fn presence(&self) -> HashMap<String, serde_json::Value> {
        self.presence.remove_outdated();
        self.presence.get_all_states().into_iter().map(|(k, v)| (k, v.into())).collect()
    }
    /// Merges `patch` (a JSON object) into this client's presence.
    pub fn set_presence(&self, patch: serde_json::Value) {
        let _ = self.cmd.send(Cmd::SetPresence(patch));
    }
    /// For the next `ms`, own edits go out together at most every `ms`.
    pub fn send_slowly(&self, ms: Duration) {
        let _ = self.cmd.send(Cmd::SendSlowly(ms));
    }
    /// Whether nobody else has the project open (this client's answer, or the `alone` option's).
    pub fn alone(&self) -> bool {
        if let Some(f) = &self.alone_fn {
            return f();
        }
        let me = self.me.to_string();
        self.presence.remove_outdated();
        !self
            .presence
            .get_all_states()
            .into_iter()
            .any(|(k, _)| k != me)
    }
    /// Sends edits that wait for a batch now if someone is here (the comments client's cue when a person comes
    /// into the project's room).
    pub fn nudge(&self) {
        let _ = self.cmd.send(Cmd::Nudge);
    }
    /// The editor window is hidden: batched edits go out now, and stay unbatched.
    pub fn set_visible(&self, visible: bool) {
        let _ = self.cmd.send(Cmd::Visible(visible));
    }
    /// The OS says the network is gone or back.
    pub fn set_online(&self, online: bool) {
        let _ = self.cmd.send(Cmd::Online(online));
    }
    /// Peers whose edits came in from a file: sent from now on like own ones.
    pub fn adopt_peers(&self, ids: Vec<PeerID>) {
        let _ = self.cmd.send(Cmd::AdoptPeers(ids));
    }
    /// Commits, sends at once and waits until the relay acked every edit.
    /// Errors when the wait runs out or the client is closed.
    pub async fn flush(&self, wait: Duration) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.cmd.send(Cmd::Flush(tx)).map_err(|_| Error::Closed)?;
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(Error::Closed),
            Err(_) => Err(Error::Network("flush timed out".into())),
        }
    }
    /// Flushes for up to `wait`, then closes the socket and stops.
    pub async fn close(&self, wait: Duration) {
        let _ = self.flush(wait).await;
        let _ = self.cmd.send(Cmd::Shutdown);
        if let Some(h) = self.done.lock().await.take() {
            let _ = h.await;
        }
    }
}

type Connecting = Pin<Box<dyn Future<Output = Result<Box<dyn Connection>>> + Send>>;

struct Task {
    opts: RelayOptions,
    doc: LoroDoc,
    presence: EphemeralStore,
    me: PeerID,
    kind: DocKind,
    transport: Arc<dyn Transport>,
    events: broadcast::Sender<Event>,
    status_tx: watch::Sender<Status>,
    cmd_rx: mpsc::UnboundedReceiver<Cmd>,
    _subs: (loro::Subscription, loro::Subscription),

    peers: Vec<PeerID>,
    /// peer → counter the relay has or was sent
    sent_to: HashMap<PeerID, i32>,
    /// seq → own counter end (-1: another of this client's peers)
    inflight: HashMap<u32, i64>,
    seq: u32,
    /// Own commits not acked yet, by counter end.
    pending: Vec<i64>,
    acked_own: i64,

    joined: bool,
    net: NetState,
    role: Option<Role>,
    can_edit: bool,
    colour: u32,
    attempt: u32,
    problem: Option<String>,
    last_error: Option<String>,
    stale: bool,
    online: bool,
    visible: bool,

    slow: Duration,
    slow_until: Option<Instant>,
    last_out: Option<Instant>,
    push_deadline: Option<Instant>,

    local: serde_json::Map<String, serde_json::Value>,
    last_presence: Option<Instant>,
    presence_deadline: Option<Instant>,
    flush_waiters: Vec<oneshot::Sender<Result<()>>>,
}

async fn at(d: Option<Instant>) {
    match d {
        Some(d) => tokio::time::sleep_until(d).await,
        None => std::future::pending().await,
    }
}

impl Task {
    async fn run(mut self) {
        let mut conn: Option<Box<dyn Connection>> = None;
        let mut connecting: Option<Connecting> = None;
        let mut reconnect_at: Option<Instant> = Some(Instant::now());
        let mut heartbeat = tokio::time::interval(self.opts.heartbeat);
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        heartbeat.tick().await; // the first tick is immediate
        self.publish(Some(Event::Status));

        loop {
            // Start a connection when it is time.
            if conn.is_none() && connecting.is_none() && reconnect_at.is_some_and(|t| t <= Instant::now()) && self.online && !self.stale {
                reconnect_at = None;
                self.net = NetState::Connecting;
                connecting = Some(self.connect_future());
                self.publish(None);
            }
            tokio::select! {
                biased;
                cmd = self.cmd_rx.recv() => {
                    let Some(cmd) = cmd else { break };
                    if let Cmd::Shutdown = cmd { break }
                    if let Some(drop_conn) = self.on_cmd(cmd, &mut conn, &mut reconnect_at).await {
                        if drop_conn {
                            self.lost(&mut conn, &mut reconnect_at, None).await;
                            connecting = None;
                        }
                    }
                }
                res = async { connecting.as_mut().unwrap().await }, if connecting.is_some() => {
                    connecting = None;
                    match res {
                        Ok(c) => conn = Some(c),
                        Err(e) => {
                            tracing::debug!("relay connect failed: {e}");
                            self.last_error = Some(e.to_string());
                            self.schedule_retry(&mut reconnect_at);
                        }
                    }
                }
                inc = async {
                    match conn.as_mut() { Some(c) => c.recv().await, None => std::future::pending().await }
                }, if conn.is_some() => {
                    match inc {
                        Incoming::Frame(f) => {
                            if self.on_frame(&f, conn.as_mut().unwrap().as_mut()).await.is_err() {
                                self.lost(&mut conn, &mut reconnect_at, None).await;
                            }
                        }
                        Incoming::Closed { code } => self.lost(&mut conn, &mut reconnect_at, code).await,
                    }
                }
                _ = at(reconnect_at), if reconnect_at.is_some() => {}
                _ = at(self.push_deadline), if self.push_deadline.is_some() => {
                    self.push_deadline = None;
                    self.last_out = Some(Instant::now());
                    if let Some(c) = conn.as_mut() {
                        if self.push_own(c.as_mut()).await.is_err() {
                            self.lost(&mut conn, &mut reconnect_at, None).await;
                        }
                    }
                }
                _ = at(self.presence_deadline), if self.presence_deadline.is_some() => {
                    self.presence_deadline = None;
                    self.last_presence = Some(Instant::now());
                    if !self.alone() {
                        self.set_own_presence();
                    }
                }
                _ = heartbeat.tick() => {
                    self.presence.remove_outdated();
                    if self.kind == DocKind::Project && !self.alone() {
                        self.set_own_presence();
                    }
                }
            }
        }
        if let Some(c) = conn.as_mut() {
            c.close().await;
        }
        for w in self.flush_waiters.drain(..) {
            let _ = w.send(Err(Error::Closed));
        }
    }

    fn connect_future(&self) -> Connecting {
        let transport = self.transport.clone();
        let creds = self.opts.credentials.clone();
        let req = ConnectRequest { url: connect_url(&self.opts, self.me), origin: self.opts.origin.clone() };
        let doc = self.doc.clone();
        Box::pin(async move {
            // A long-open client needs a fresh token (Supabase refreshes hourly).
            let token = creds.join_token().await?;
            let mut conn = transport.connect(&req).await?;
            let body = wire::join_body(&token, &doc.oplog_vv().encode())?;
            conn.send(wire::frame(JOIN, 0, &body)).await?;
            Ok(conn)
        })
    }

    fn schedule_retry(&mut self, reconnect_at: &mut Option<Instant>) {
        self.net = NetState::Connecting;
        let j = self.opts.jitter.then(rand::random::<f64>);
        *reconnect_at = Some(Instant::now() + backoff_delay(&self.opts.backoff, self.attempt, j));
        self.attempt += 1;
        self.publish(None);
    }

    /// The socket ended or failed.
    async fn lost(&mut self, conn: &mut Option<Box<dyn Connection>>, reconnect_at: &mut Option<Instant>, code: Option<u16>) {
        if let Some(mut c) = conn.take() {
            c.close().await;
        }
        self.joined = false;
        self.inflight.clear();
        self.sent_to.clear();
        if code == Some(wire::CLOSE_RELOAD) {
            // Retrying can't help; edits stay in the doc for the update.
            self.stale = true;
            self.problem = Some("Update the editor to keep working".into());
            self.net = NetState::Connecting;
            self.publish(Some(Event::NeedReload));
            return;
        }
        if self.online {
            self.schedule_retry(reconnect_at);
        } else {
            self.net = NetState::Offline;
            self.publish(None);
        }
    }

    /// Returns Some(true) when the socket must be dropped (went offline).
    async fn on_cmd(&mut self, cmd: Cmd, conn: &mut Option<Box<dyn Connection>>, reconnect_at: &mut Option<Instant>) -> Option<bool> {
        match cmd {
            Cmd::Committed => {
                self.note_commit();
                self.publish(Some(Event::Doc { remote: false }));
                if self.schedule_push() {
                    self.push_deadline = None;
                    if let Some(c) = conn.as_mut() {
                        if self.push_own(c.as_mut()).await.is_err() {
                            return Some(true);
                        }
                    }
                }
            }
            Cmd::SetPresence(patch) => {
                if let serde_json::Value::Object(m) = patch {
                    self.local.extend(m);
                }
                let gap = self.opts.presence_gap;
                let due = self.last_presence.map_or(Instant::now(), |t| t + gap);
                self.presence_deadline.get_or_insert(due.max(Instant::now()));
            }
            Cmd::PresenceOut(bytes) => {
                if self.joined {
                    if let Some(c) = conn.as_mut() {
                        if c.send(wire::frame(PRESENCE, 0, &bytes)).await.is_err() {
                            return Some(true);
                        }
                    }
                }
            }
            Cmd::SendSlowly(ms) => {
                self.slow = ms;
                self.slow_until = Some(Instant::now() + ms);
            }
            Cmd::Nudge => {
                if self.push_deadline.is_some() && !self.alone() {
                    self.push_deadline = None;
                    if let Some(c) = conn.as_mut() {
                        if self.push_own(c.as_mut()).await.is_err() {
                            return Some(true);
                        }
                    }
                }
            }
            Cmd::Visible(v) => {
                self.visible = v;
                if !v {
                    self.push_deadline = None;
                    if let Some(c) = conn.as_mut() {
                        if self.push_own(c.as_mut()).await.is_err() {
                            return Some(true);
                        }
                    }
                }
            }
            Cmd::Online(on) => {
                self.online = on;
                if on {
                    if conn.is_none() {
                        self.attempt = 0;
                        *reconnect_at = Some(Instant::now());
                    }
                } else {
                    self.net = NetState::Offline;
                    *reconnect_at = None;
                    self.publish(None);
                    if conn.is_some() {
                        return Some(true);
                    }
                }
            }
            Cmd::AdoptPeers(ids) => {
                for p in ids {
                    if !self.peers.contains(&p) {
                        self.peers.push(p);
                        self.sent_to.entry(p).or_insert(0);
                    }
                }
                if let Some(c) = conn.as_mut() {
                    if self.push_own(c.as_mut()).await.is_err() {
                        return Some(true);
                    }
                }
                self.publish(None);
            }
            Cmd::Flush(tx) => {
                self.doc.commit();
                self.note_commit();
                self.push_deadline = None;
                self.last_out = Some(Instant::now());
                if let Some(c) = conn.as_mut() {
                    if self.push_own(c.as_mut()).await.is_err() {
                        self.flush_waiters.push(tx);
                        return Some(true);
                    }
                }
                self.flush_waiters.push(tx);
                self.settle();
            }
            Cmd::Shutdown => {}
        }
        None
    }

    async fn on_frame(&mut self, data: &[u8], conn: &mut dyn Connection) -> Result<()> {
        let f = match wire::parse_frame(data) {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("relay: {e}");
                return Ok(());
            }
        };
        match f.kind {
            JOINED => {
                let j = wire::parse_joined(f.body)?;
                self.role = Some(j.role);
                self.can_edit = self.kind.can_edit(j.role);
                self.colour = j.colour;
                let server_vv = VersionVector::decode(j.server_vv)
                    .map_err(|e| Error::Protocol(format!("joined vv: {e}")))?;
                if !j.missing.is_empty() {
                    if let Err(e) = self.doc.import(j.missing) {
                        return Err(Error::Protocol(format!("join import: {e}")));
                    }
                }
                // Everything the server has of ours is durable there.
                self.acked(server_vv.get(&self.me).copied().unwrap_or(0) as i64);
                for p in &self.peers {
                    self.sent_to.insert(*p, server_vv.get(p).copied().unwrap_or(0));
                }
                self.joined = true;
                self.attempt = 0;
                self.net = NetState::Online;
                self.problem = None;
                self.last_error = None;
                if self.kind == DocKind::Project {
                    self.local.insert("colorIdx".into(), j.colour.into());
                    self.set_own_presence();
                }
                self.push_own(conn).await?;
                self.settle();
                self.publish(Some(Event::Doc { remote: true }));
            }
            UPDATE => {
                if let Err(e) = self.doc.import(f.body) {
                    tracing::warn!("relay update did not import: {e}");
                } else {
                    self.publish(Some(Event::Doc { remote: true }));
                }
            }
            ACK => {
                if let Some(end) = self.inflight.remove(&f.seq) {
                    if end > 0 {
                        self.acked(end);
                    }
                }
                self.settle();
                self.publish(None);
            }
            REJECT => self.on_reject(f.seq, f.body, conn).await?,
            PRESENCE => {
                if self.kind == DocKind::Project {
                    let was = self.alone();
                    if self.presence.apply(f.body).is_ok() {
                        // Someone came: they see me at once, and waiting edits go out.
                        if was && !self.alone() {
                            self.set_own_presence();
                            self.push_deadline = None;
                            self.push_own(conn).await?;
                        }
                        self.publish(Some(Event::Presence));
                    }
                }
            }
            BLOB => {
                let _ = self.events.send(Event::Blob(String::from_utf8_lossy(f.body).into_owned()));
            }
            _ => {}
        }
        Ok(())
    }

    async fn on_reject(&mut self, seq: u32, body: &[u8], conn: &mut dyn Connection) -> Result<()> {
        self.inflight.remove(&seq);
        let reason = Reason::from_u8(body.first().copied().unwrap_or(0));
        match reason {
            Reason::Unauthorized => {
                // Turned away at join (removed, or a sign-in that ran out):
                // the edits stay in the doc, in case it is only the sign-in.
                self.can_edit = false;
                self.role = Some(Role::Viewer);
                self.attempt = 5;
                self.problem = Some("No access to this project".into());
            }
            Reason::Forbidden if self.kind == DocKind::Comments => {
                self.can_edit = false;
                self.pending.clear();
                self.problem = Some("Comments aren't saving: the server turned one down. They're kept on this computer.".into());
            }
            Reason::Forbidden => {
                // Now a viewer or commenter: stop at once and don't send what
                // can't be saved, so it doesn't go out after a later promotion.
                self.can_edit = false;
                self.pending.clear();
                self.problem = Some("View only: your last changes weren't saved. Reopen the project to see it.".into());
            }
            Reason::MissingDeps => {
                // The relay lacks something before our update: start from what it has.
                if let Ok(vv) = VersionVector::decode(body.get(1..).unwrap_or_default()) {
                    for p in &self.peers {
                        self.sent_to.insert(*p, vv.get(p).copied().unwrap_or(0));
                    }
                }
                self.push_own(conn).await?;
                return Ok(());
            }
            r => {
                tracing::warn!("relay rejected an update: {r:?}");
                self.problem = Some(match r {
                    Reason::BadPeer => "Not saving: this editor's edits belong to another account. Reopen the project.",
                    Reason::Invalid => "Not saving: the server couldn't read a change. Reopen the project.",
                    _ => "Not saving: the server refused a change. Reopen the project.",
                }.into());
            }
        }
        self.settle();
        self.publish(None);
        Ok(())
    }

    // ---------- own edits ----------

    fn own_counter(&self) -> i64 {
        self.doc.oplog_vv().get(&self.me).copied().unwrap_or(0) as i64
    }

    fn note_commit(&mut self) {
        let end = self.own_counter();
        if end > self.acked_own && self.pending.last() != Some(&end) {
            self.pending.push(end);
        }
    }

    fn acked(&mut self, end: i64) {
        if end <= self.acked_own {
            return;
        }
        self.acked_own = end;
        self.pending.retain(|e| *e > end);
    }

    /// True when nothing waits: every flush asked for is answered.
    fn settle(&mut self) {
        if self.pending.is_empty() && self.push_deadline.is_none() {
            for w in self.flush_waiters.drain(..) {
                let _ = w.send(Ok(()));
            }
        }
    }

    /// After a commit: decides between now and later. True: send now.
    fn schedule_push(&mut self) -> bool {
        let t = Instant::now();
        let alone = self.alone();
        let hidden = !self.visible;
        let in_slow = self.slow_until.is_some_and(|u| t < u);
        if !in_slow || hidden || alone {
            self.last_out = Some(t);
            return self.send_own(!alone || hidden);
        }
        let due = self.last_out.map_or(t, |l| l + self.slow);
        if due <= t {
            self.last_out = Some(t);
            return true;
        }
        self.push_deadline.get_or_insert(due);
        false
    }

    /// Own edits out now, or alone within `solo_batch`: one message (and one row on the server) for a run of edits.
    fn send_own(&mut self, now: bool) -> bool {
        if now {
            self.push_deadline = None;
            true
        } else {
            self.push_deadline.get_or_insert(Instant::now() + self.opts.solo_batch);
            false
        }
    }

    /// Sends the ops of this client's own peers the relay lacks, and only
    /// those: a bundle with someone else's ops is refused, and one over the
    /// message cap closes the socket. Each peer's range goes in pieces under
    /// MAX_UPDATE, split inside a commit if need be.
    async fn push_own(&mut self, conn: &mut dyn Connection) -> Result<()> {
        if !self.joined || !self.can_edit {
            return Ok(());
        }
        let vv = self.doc.oplog_vv();
        let peers = self.peers.clone();
        for p in peers {
            let end = vv.get(&p).copied().unwrap_or(0);
            let mut c = self.sent_to.get(&p).copied().unwrap_or(0);
            while c < end {
                let mut len = end - c;
                let mut u = self.export_range(p, c, len)?;
                while u.len() > wire::MAX_UPDATE && len > 1 {
                    len = (len + 1) / 2;
                    u = self.export_range(p, c, len)?;
                }
                self.seq = self.seq.wrapping_add(1);
                self.inflight.insert(self.seq, if p == self.me { (c + len) as i64 } else { -1 });
                conn.send(wire::frame(UPDATE, self.seq, &u)).await?;
                c += len;
            }
            let e = self.sent_to.entry(p).or_insert(0);
            *e = (*e).max(c);
        }
        Ok(())
    }

    fn export_range(&self, peer: PeerID, from: i32, len: i32) -> Result<Vec<u8>> {
        self.doc
            .export(ExportMode::updates_in_range(vec![IdSpan::new(peer, from, from + len)]))
            .map_err(|e| Error::Protocol(format!("export: {e}")))
    }

    // ---------- presence ----------

    fn alone(&self) -> bool {
        if let Some(f) = &self.opts.alone {
            return f();
        }
        let me = self.me.to_string();
        self.presence.remove_outdated();
        !self.presence.get_all_states().into_iter().any(|(k, _)| k != me)
    }

    fn set_own_presence(&self) {
        if self.kind != DocKind::Project {
            return;
        }
        self.presence.set(&self.me.to_string(), serde_json::Value::Object(self.local.clone()));
    }

    // ---------- status ----------

    fn publish(&self, event: Option<Event>) {
        let st = Status {
            net: self.net,
            joined: self.joined,
            role: self.role,
            can_edit: self.can_edit,
            colour: self.colour,
            unacked: self.pending.len(),
            attempt: self.attempt,
            problem: self.problem.clone(),
            last_error: self.last_error.clone(),
            stale: self.stale,
        };
        let changed = self.status_tx.send_if_modified(|s| {
            let c = *s != st;
            *s = st;
            c
        });
        if changed {
            let _ = self.events.send(Event::Status);
        }
        if let Some(e) = event {
            if !matches!(e, Event::Status) {
                let _ = self.events.send(e);
            }
        }
    }
}

/// Peers a doc's ops came from, for `adopt_peers` after a file merge.
pub fn peers_of(doc: &LoroDoc) -> HashSet<PeerID> {
    doc.oplog_vv().iter().map(|(p, _)| *p).collect()
}
