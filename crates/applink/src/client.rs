//! The window's connection to the app: connect, authenticate, typed messages in and out, requests answered by
//! `req`, and every message also on a broadcast stream ([`Events`]).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

use crate::conn::Dialer;
use crate::link::{hmac_hex, nonce, AppLink};
use crate::msg::{ClientMsg, NativeOutInfo, ParamInfo, PresetEntry, RenderSpec, ServerMsg};
use crate::{Error, Result};
use serde_json::Value;

/// A stream of every message from the app (a slow reader misses the oldest ones).
pub type Events = broadcast::Receiver<ServerMsg>;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// What `hello` said.
#[derive(Clone, Debug, Default)]
pub struct Hello {
    pub version: String,
    pub formats: Vec<String>,
    /// What this app can do that older ones can't (`songAdopt`, `exportRun`, ...).
    pub can: Vec<String>,
}

/// A plug-in's settings (base64) and its parameters as it reports them.
#[derive(Clone, Debug, Default)]
pub struct Loaded { pub plugin: String, pub data: String, pub params: Vec<ParamInfo> }

/// The newest `nativeState`, and where the next Play starts while stopped.
#[derive(Clone, Copy, Debug, Default)]
pub struct Transport {
    pub playing: bool,
    /// Where rendering got to (ahead of what is heard).
    pub pos: f64,
    /// The frame heard when `at` came (None: an older app, or a Play not answered yet).
    pub heard: Option<f64>,
    pub at: Option<Instant>,
}

impl Transport {
    /// The frame heard at `now`: the last state's moved on by the clock (at most half a second: a state is due every
    /// 50 ms), or `pos` when there's none. The caller folds it into the loop.
    /// Heard exactly where rendering stands: a Play whose plug-ins still cue (the app holds both at its start until
    /// the first block plays): it stays there, or the playhead ran on for a state's 50 ms and jumped back at the
    /// next, several times (#898).
    pub fn heard_at(&self, now: Instant, rate: f64) -> f64 {
        match (self.playing, self.heard, self.at) {
            (true, Some(h), Some(_)) if h == self.pos => h,
            (true, Some(h), Some(at)) => h + now.saturating_duration_since(at).as_secs_f64().min(0.5) * rate,
            _ => self.pos,
        }
    }
}

/// A Play or Stop not answered yet (web native.ts `cmd`): states from before it are left out, so the playhead
/// doesn't flicker back to the old place while the Play waits for its first pages.
#[derive(Clone, Copy, Debug)]
struct Cmd { playing: bool, from: f64, at: Instant }

/// A state that says what `c` asked: playing just past its place (or inside the loop), or stopped.
fn settles(c: &Cmd, playing: bool, pos: f64, lp: (bool, f64, f64), now: Instant) -> bool {
    let age = now.saturating_duration_since(c.at);
    if age > Duration::from_secs(4) { return true; } // the app never did it: what it says wins
    if age < Duration::from_millis(30) || playing != c.playing { return false; }
    if !playing { return true; }
    const NEAR: f64 = 0.05 * 48000.0;
    let (on, s, e) = lp;
    (pos >= c.from - NEAR && pos < c.from + 3.0 * 48000.0) || (on && e > s && pos >= s && pos < e && c.from >= s - NEAR)
}

struct Inner {
    tx: mpsc::UnboundedSender<Message>,
    events: broadcast::Sender<ServerMsg>,
    pending: Mutex<HashMap<i64, oneshot::Sender<ServerMsg>>>,
    next_req: AtomicI64,
    transport: Mutex<Transport>,
    cmd: Mutex<Option<Cmd>>,
    /// The loop as last sent (on, start, end), for which states settle a Play.
    looped: Mutex<(bool, f64, f64)>,
    dialer: Dialer,
    hello: Hello,
}

#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

/// Websocket limits for the app's sockets: its messages are as big as a project's snapshot or a 4 MB media piece.
pub(crate) fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(None).max_frame_size(None)
}

/// Opens a connection to the app with the window's origin and `Host: 127.0.0.1:<port>`.
pub(crate) async fn open_ws(
    link: &AppLink,
) -> Result<tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>> {
    let mut req = link.url().into_client_request()?;
    req.headers_mut().insert(
        "Origin",
        link.origin.parse().map_err(|_| Error::Other("the app's origin isn't a header value".into()))?,
    );
    let (ws, _) = tokio_tungstenite::connect_async_with_config(req, Some(ws_config()), true).await?;
    Ok(ws)
}

pub(crate) async fn next_text<S>(ws: &mut S, what: &'static str) -> Result<String>
where
    S: futures_util::Stream<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    let r = tokio::time::timeout(REQUEST_TIMEOUT, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(t))) => return Ok(t.as_str().to_owned()),
                Some(Ok(Message::Close(_))) | None => return Err(Error::Closed),
                Some(Ok(_)) => continue,
                Some(Err(e)) => return Err(e.into()),
            }
        }
    })
    .await;
    r.map_err(|_| Error::Timeout(what))?
}

impl Client {
    /// Connects as the Togeda window over a running Togeda's loopback WebSocket.
    pub async fn connect(link: &AppLink) -> Result<Client> {
        Self::connect_with(&Dialer::Socket(link.clone())).await
    }

    /// Connects as the Togeda window: the engine in this process when it's there (no handshake: it lets its own
    /// editor in at once), else a running Togeda's socket, waiting up to `within` for either (`Dialer::find`).
    pub async fn open(data_dir: impl AsRef<std::path::Path>, within: Duration) -> Result<Client> {
        Self::connect_with(&Dialer::find(data_dir, within).await?).await
    }

    /// Connects as the Togeda window. Over a socket: `hello`, then `auth` with the pairing from the app's link file,
    /// and checks the app's `mac` (it holds our token: not some other program on the port). Direct: `hello`, `ready`.
    pub async fn connect_with(dialer: &Dialer) -> Result<Client> {
        let mut ws = dialer.open(true).await?;
        let hello = match ServerMsg::parse(&next_text(&mut ws, "hello").await?)? {
            ServerMsg::Hello { nonce, version, formats, can } => (nonce, Hello { version: version.unwrap_or_default(), formats, can }),
            other => return Err(Error::Other(format!("expected hello, got {other:?}"))),
        };
        let link = match dialer { Dialer::Socket(l) => Some(l), Dialer::Local(_) => None };
        let mine = nonce();
        if let Some(link) = link {
            let mac = hmac_hex(&link.token, &format!("client|{}|{}", hello.0, mine))?;
            ws.send(Message::text(ClientMsg::Auth { id: link.id.clone(), nonce: mine.clone(), mac }.to_text())).await?;
        }
        match (ServerMsg::parse(&next_text(&mut ws, "ready").await?)?, link) {
            (ServerMsg::Ready { mac: Some(m) }, Some(link)) => {
                if m != hmac_hex(&link.token, &format!("bridge|{}|{}", mine, hello.0))? {
                    return Err(Error::BadMac);
                }
            }
            (ServerMsg::Ready { mac: None }, None) => {}
            (ServerMsg::Error { code, message, .. }, _) => {
                return Err(Error::App { code: code.unwrap_or_default(), message: message.unwrap_or_default() })
            }
            (other, _) => return Err(Error::Other(format!("expected ready, got {other:?}"))),
        }

        let (mut sink, mut stream) = ws.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
        let (events, _) = broadcast::channel(4096);
        let inner = Arc::new(Inner {
            tx,
            events: events.clone(),
            pending: Mutex::new(HashMap::new()),
            next_req: AtomicI64::new(1),
            transport: Mutex::new(Transport::default()),
            cmd: Mutex::new(None),
            looped: Mutex::new((false, 0.0, 0.0)),
            dialer: dialer.clone(),
            hello: hello.1,
        });
        tokio::spawn(async move {
            while let Some(m) = rx.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        let weak = Arc::downgrade(&inner);
        tokio::spawn(async move {
            while let Some(m) = stream.next().await {
                let Some(inner) = weak.upgrade() else { break };
                match m {
                    Ok(Message::Text(t)) => {
                        let Ok(msg) = ServerMsg::parse(t.as_str()) else { continue };
                        if let ServerMsg::NativeState { playing, pos, heard, .. } = &msg {
                            let now = Instant::now();
                            let lp = *inner.looped.lock().unwrap();
                            let mut cmd = inner.cmd.lock().unwrap();
                            if cmd.is_some_and(|c| settles(&c, *playing, *pos, lp, now)) { *cmd = None; }
                            if cmd.is_none() {
                                *inner.transport.lock().unwrap() = Transport { playing: *playing, pos: *pos, heard: *heard, at: Some(now) };
                            }
                        }
                        if let Some(req) = msg.req() {
                            if let Some(w) = inner.pending.lock().unwrap().remove(&req) {
                                let _ = w.send(msg.clone());
                            }
                        }
                        let _ = inner.events.send(msg);
                    }
                    Ok(Message::Close(_)) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            if let Some(inner) = weak.upgrade() {
                inner.pending.lock().unwrap().clear(); // waiting requests see the channel close
                let _ = inner.events.send(ServerMsg::Closed);
            }
        });
        Ok(Client { inner })
    }

    pub fn hello(&self) -> &Hello {
        &self.inner.hello
    }
    /// How this connection reached the app (a media connection goes the same way).
    pub fn dialer(&self) -> &Dialer {
        &self.inner.dialer
    }
    /// Every message from now on.
    pub fn events(&self) -> Events {
        self.inner.events.subscribe()
    }
    /// The newest transport state the app reported.
    pub fn transport(&self) -> Transport {
        *self.inner.transport.lock().unwrap()
    }

    pub fn send(&self, msg: &ClientMsg) -> Result<()> {
        self.inner.tx.send(Message::text(msg.to_text())).map_err(|_| Error::Closed)
    }

    /// One request id (for a message that carries `req`).
    pub fn req_id(&self) -> i64 {
        self.inner.next_req.fetch_add(1, Ordering::Relaxed)
    }

    /// Sends the message `build` makes from a fresh `req` and waits for the answer with that `req`; the app's
    /// `error` for it is an `Err`.
    pub async fn request(&self, build: impl FnOnce(i64) -> ClientMsg) -> Result<ServerMsg> {
        self.request_within(REQUEST_TIMEOUT, build).await
    }
    /// [`Client::request`] for an answer that takes longer (an analysis of a long file).
    pub async fn request_within(&self, within: Duration, build: impl FnOnce(i64) -> ClientMsg) -> Result<ServerMsg> {
        let req = self.req_id();
        let (tx, rx) = oneshot::channel();
        self.inner.pending.lock().unwrap().insert(req, tx);
        if let Err(e) = self.send(&build(req)) {
            self.inner.pending.lock().unwrap().remove(&req);
            return Err(e);
        }
        let answer = match tokio::time::timeout(within, rx).await {
            Ok(Ok(m)) => m,
            Ok(Err(_)) => return Err(Error::Closed),
            Err(_) => {
                self.inner.pending.lock().unwrap().remove(&req);
                return Err(Error::Timeout("the app's answer"));
            }
        };
        match answer {
            ServerMsg::Error { code, message, .. } => Err(Error::App { code: code.unwrap_or_default(), message: message.unwrap_or_default() }),
            m => Ok(m),
        }
    }

    /// Waits on `rx` for the first message `pick` takes; an `error` whose `for` is `for_` is an `Err`.
    pub async fn wait_for<T>(
        rx: &mut Events,
        for_: &str,
        within: Duration,
        mut pick: impl FnMut(&ServerMsg) -> Option<T>,
    ) -> Result<T> {
        let run = async {
            loop {
                match rx.recv().await {
                    Ok(ServerMsg::Closed) | Err(broadcast::error::RecvError::Closed) => return Err(Error::Closed),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Ok(m) => {
                        if let ServerMsg::Error { code, message, for_: Some(f), .. } = &m {
                            if f == for_ {
                                return Err(Error::App { code: code.clone().unwrap_or_default(), message: message.clone().unwrap_or_default() });
                            }
                        }
                        if let Some(v) = pick(&m) {
                            return Ok(v);
                        }
                    }
                }
            }
        };
        tokio::time::timeout(within, run).await.map_err(|_| Error::Timeout("a message from the app"))?
    }

    // ---- the app's state and the sign-in session ----

    /// Everything the app keeps (AppState.h): the sign-in session, the projects on this Mac, per-person settings.
    pub async fn app_state(&self) -> Result<HashMap<String, String>> {
        match self.request(|req| ClientMsg::AppState { req }).await? {
            ServerMsg::Unknown(v) => Ok(v.get("values").and_then(Value::as_object).map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default()),
            other => Err(Error::Other(format!("expected appStateAll, got {other:?}"))),
        }
    }
    /// Sets one key (or removes it); false when the app refused it.
    pub async fn app_state_set(&self, key: &str, value: Option<String>) -> Result<bool> {
        match self.request(|req| ClientMsg::AppStateSet { key: key.to_string(), value, req }).await? {
            ServerMsg::Unknown(v) => Ok(v.get("ok").and_then(Value::as_bool).unwrap_or(false)),
            _ => Ok(false),
        }
    }
    /// Sign-in on the web (SignIn.h): the app opens the person's browser and keeps the session it gets back. Waits
    /// up to `within` for the browser to come back; `Err(Error::App)` carries why not ("canceled").
    pub async fn sign_in(&self, supabase: &str, key: &str, landing: &str, within: Duration) -> Result<()> {
        let m = self.request_within(within, |req| ClientMsg::SignIn { supabase: supabase.into(), key: key.into(), landing: landing.into(), req }).await?;
        Self::signed(m)
    }
    /// A new access token from the kept refresh token; the session itself is in the app's state.
    pub async fn session_refresh(&self) -> Result<()> {
        Self::signed(self.request(|req| ClientMsg::SessionRefresh { req }).await?)
    }
    fn signed(m: ServerMsg) -> Result<()> {
        match m {
            ServerMsg::Unknown(v) => match v.get("error").and_then(Value::as_str) {
                Some(e) if !e.is_empty() => Err(Error::App { code: "sign-in".into(), message: e.to_string() }),
                _ => Ok(()),
            },
            _ => Ok(()),
        }
    }

    // ---- the project's folder and media ----

    /// The key a second connection says to be let in for media ([`crate::Media::connect`]).
    pub async fn media_key(&self) -> Result<String> {
        match self.request(|req| ClientMsg::MediaKey { req }).await? {
            ServerMsg::MediaKey { key, .. } => Ok(key),
            other => Err(Error::Other(format!("expected mediaKey, got {other:?}"))),
        }
    }

    /// Opens the project's folder in the app's songs folder; answers `song`.
    pub async fn song_open(&self, project: &str, name: &str) -> Result<ServerMsg> {
        self.request(|req| ClientMsg::SongOpen { req, project: project.into(), name: name.into(), alt_of: None, dir: None }).await
    }

    /// Opens the project in the folder its .togeda is in (`dir`), wherever that is; answers `song`.
    pub async fn song_open_in(&self, project: &str, name: &str, dir: &std::path::Path) -> Result<ServerMsg> {
        let dir = Some(dir.to_string_lossy().into_owned());
        self.request(|req| ClientMsg::SongOpen { req, project: project.into(), name: name.into(), alt_of: None, dir }).await
    }

    /// Lock to This Mac on or off (the app keeps it in song-folders.json); the answer says what it is now.
    pub async fn song_lock(&self, project: &str, on: bool) -> Result<bool> {
        match self.request(|req| ClientMsg::SongLock { req, project: project.into(), on }).await? {
            ServerMsg::SongLocked { locked, .. } => Ok(locked),
            other => Err(Error::Other(format!("expected songLocked, got {other:?}"))),
        }
    }

    // ---- a plug-in's sounds (preset surfing, web client.ts pluginPresets, loadPluginPreset, library, slotState) ----

    /// The plug-in's own presets (factory and preset files), in its order.
    pub async fn plugin_presets(&self, track: &str, key: &str) -> Result<Vec<PresetEntry>> {
        let (track, key) = (track.to_string(), key.to_string());
        match self.request(|req| ClientMsg::Presets { track, key, req: Some(req) }).await? {
            ServerMsg::Presets { list, .. } => Ok(list),
            other => Err(Error::Other(format!("expected presets, got {other:?}"))),
        }
    }
    /// Loads its preset number `i` into the plug-in that plays; the settings it has then.
    pub async fn load_plugin_preset(&self, track: &str, key: &str, i: i64) -> Result<Loaded> {
        let (track, key) = (track.to_string(), key.to_string());
        Self::loaded(self.request(|req| ClientMsg::LoadPreset { track, key, i, req: Some(req) }).await?)
    }
    /// A Spectrasonics product's patches as (folder, name) (the app says `library` in its `can`).
    pub async fn library(&self, product: &str) -> Result<Vec<(String, String)>> {
        let product = product.to_string();
        match self.request_within(Duration::from_secs(120), |req| ClientMsg::Library { product, req: Some(req) }).await? {
            ServerMsg::Library { list, .. } => Ok(list),
            other => Err(Error::Other(format!("expected library, got {other:?}"))),
        }
    }
    /// A library patch into the plug-in that plays (part 1); the settings it has then.
    pub async fn library_patch(&self, track: &str, key: &str, product: &str, folder: &str, name: &str) -> Result<Loaded> {
        let (track, key, product, folder, name) = (track.to_string(), key.to_string(), product.to_string(), folder.to_string(), name.to_string());
        Self::loaded(self.request_within(Duration::from_secs(30), |req| ClientMsg::LibraryPatch { track, key, product, folder, name, req: Some(req) }).await?)
    }
    /// The settings the plug-in that plays has now (what a window changed, or a surf step put in).
    pub async fn slot_state(&self, track: &str, key: &str) -> Result<Loaded> {
        let (track, key) = (track.to_string(), key.to_string());
        match self.request(|req| ClientMsg::State { track, key, req: Some(req) }).await? {
            ServerMsg::State { plugin, data, params, .. } => Ok(Loaded { plugin, data, params }),
            other => Err(Error::Other(format!("expected state, got {other:?}"))),
        }
    }
    /// Settings into the plug-in that plays, without the project (a surf step, or back to where it started).
    pub fn play_settings(&self, track: &str, key: &str, data: &str, params: &BTreeMap<String, f64>) -> Result<()> {
        self.send(&ClientMsg::SetState { track: track.into(), key: key.into(), data: data.into(), params: Some(params.clone()) })
    }
    fn loaded(m: ServerMsg) -> Result<Loaded> {
        match m {
            ServerMsg::PresetLoaded { plugin, data, params, .. } => Ok(Loaded { plugin, data, params }),
            other => Err(Error::Other(format!("expected presetLoaded, got {other:?}"))),
        }
    }

    // ---- the native engine ----

    /// Starts the output for `project` (`buffer`: frames per cycle, 256 when `None`).
    pub async fn native_on(&self, project: &str, buffer: Option<u32>, exclusive: bool) -> Result<(i64, Option<NativeOutInfo>)> {
        self.native_on_at(project, buffer, exclusive, None).await
    }
    /// `native_on` with the engine at `rate` (the answer's rate is the one it runs at).
    pub async fn native_on_at(&self, project: &str, buffer: Option<u32>, exclusive: bool, rate: Option<u32>) -> Result<(i64, Option<NativeOutInfo>)> {
        self.native_on_with(project, buffer, exclusive, rate, None).await
    }

    /// `native_on_at` on the output with this Core Audio UID (Output Device); the system's output when `None`.
    pub async fn native_on_with(&self, project: &str, buffer: Option<u32>, exclusive: bool, rate: Option<u32>, device: Option<String>) -> Result<(i64, Option<NativeOutInfo>)> {
        let mut rx = self.events();
        self.send(&ClientMsg::NativeOn { project: project.into(), buffer, exclusive, rate, device })?;
        Client::wait_for(&mut rx, "nativeOn", Duration::from_secs(15), |m| match m {
            ServerMsg::Native { on: true, rate, out } => Some((*rate, out.clone())),
            _ => None,
        })
        .await
    }

    pub fn native_off(&self) -> Result<()> {
        self.send(&ClientMsg::NativeOff)
    }

    /// Buffer Size (frames); the app answers `nativeOut`.
    pub async fn native_buffer(&self, frames: u32) -> Result<NativeOutInfo> {
        let mut rx = self.events();
        self.send(&ClientMsg::NativeBuffer { frames })?;
        Client::wait_for(&mut rx, "nativeBuffer", REQUEST_TIMEOUT, |m| match m {
            ServerMsg::NativeOut { out } => Some(out.clone()),
            _ => None,
        })
        .await
    }

    /// Output Device: an output's UID, "" to follow System Settings; the app answers `nativeOut`.
    pub async fn native_device(&self, uid: &str) -> Result<NativeOutInfo> {
        let mut rx = self.events();
        self.send(&ClientMsg::NativeDevice { uid: uid.into() })?;
        Client::wait_for(&mut rx, "nativeDevice", REQUEST_TIMEOUT, |m| match m {
            ServerMsg::NativeOut { out } => Some(out.clone()),
            _ => None,
        })
        .await
    }

    /// Cue Out: the output pair for the cue bus (0 off) and where previews and the Click go; the app answers
    /// `nativeOut` (its `cue_pair` says whether the device took the pair).
    pub async fn native_cue(&self, pair: u32, preview: bool, click: bool) -> Result<NativeOutInfo> {
        let mut rx = self.events();
        self.send(&ClientMsg::NativeCue { pair, preview, click })?;
        Client::wait_for(&mut rx, "nativeCue", REQUEST_TIMEOUT, |m| match m {
            ServerMsg::NativeOut { out } => Some(out.clone()),
            _ => None,
        })
        .await
    }

    /// The song hand-off: `bytes` is an ESN1 snapshot (crates/snapshot; the Rust side that writes
    /// them comes later), `sources` maps its engine source ids to a file's SHA-256 (or a warp render's key),
    /// `links` which track's plug-in chain each engine link is, `renders` how warped clips' renders are made.
    /// The app answers only with an `error` when it can't take it (it arrives on [`Client::events`]).
    pub fn song(
        &self,
        bytes: &[u8],
        sources: &[(u32, String)],
        links: &BTreeMap<String, u32>,
        renders: &[RenderSpec],
    ) -> Result<()> {
        self.send(&ClientMsg::NativeSong {
            snap: base64::engine::general_purpose::STANDARD.encode(bytes),
            sources: sources.to_vec(),
            links: links.clone(),
            renders: renders.to_vec(),
        })
    }

    /// Play from a frame (48 kHz) at a tempo and signature (the plug-ins' host tempo).
    pub fn play(&self, from: i64, bpm: f64, num: u32, den: u32) -> Result<()> { self.play_counted(from, bpm, num, den, 0) }
    /// Play after `count` bars of Countoff (recs 2): the app says playing at `from` while it counts.
    pub fn play_counted(&self, from: i64, bpm: f64, num: u32, den: u32, count: u32) -> Result<()> {
        *self.inner.cmd.lock().unwrap() = Some(Cmd { playing: true, from: from as f64, at: Instant::now() });
        *self.inner.transport.lock().unwrap() = Transport { playing: true, pos: from as f64, heard: Some(from as f64), at: None };
        self.send(&ClientMsg::NativePlay { from, bpm, num, den, count: (count > 0).then_some(count) })
    }
    pub fn stop(&self) -> Result<()> {
        let mut t = self.inner.transport.lock().unwrap();
        *self.inner.cmd.lock().unwrap() = Some(Cmd { playing: false, from: t.pos, at: Instant::now() });
        t.playing = false;
        drop(t);
        self.send(&ClientMsg::NativeStop)
    }
    /// Moves the playhead: while playing the app plays on from there; stopped, the next Play starts there (the
    /// app has no locate of its own; the page keeps the stopped playhead, so does the caller).
    pub fn locate(&self, to: i64, bpm: f64, num: u32, den: u32) -> Result<()> {
        if self.transport().playing {
            self.play(to, bpm, num, den)
        } else {
            self.inner.transport.lock().unwrap().pos = to as f64;
            Ok(())
        }
    }
    pub fn set_loop(&self, on: bool, start: i64, end: i64) -> Result<()> {
        *self.inner.looped.lock().unwrap() = (on, start as f64, end as f64);
        self.send(&ClientMsg::NativeLoop { on, start, end })
    }
    /// A fader (what 0), pan (1) or send (2 + r) of track `i` (-1 Main), linear.
    pub fn live(&self, i: i32, what: u32, v: f64) -> Result<()> {
        self.send(&ClientMsg::NativeLive { i, what, v })
    }
    /// Hits ("hits": onsets, in the file's frames at 48 kHz) or levels ("levels": the peak of every 128 frames) of a
    /// project's file, found in the app from its Audio Files (Analyze.cpp; client.ts `analyze`).
    pub async fn analyze(&self, project: &str, hash: &str, what: &str, ch: Option<i32>) -> Result<Analysis> {
        let (project, hash, what) = (project.to_string(), hash.to_string(), what.to_string());
        match self.request_within(Duration::from_secs(300), |req| ClientMsg::Analyze { req, project, hash, what, ch }).await? {
            ServerMsg::Analyzed { frames, at, levels, bpm, downbeat, confidence, .. } => {
                let levels = match levels {
                    Some(b) => base64::engine::general_purpose::STANDARD.decode(b.as_bytes()).map_err(|e| Error::Other(format!("levels: {e}")))?
                        .chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
                    None => vec![],
                };
                Ok(Analysis { frames, at: at.unwrap_or_default(), levels, bpm: bpm.unwrap_or(0.0), downbeat: downbeat.unwrap_or(0.0).max(0.0) as usize, confidence: confidence.unwrap_or(0.0) })
            }
            other => Err(Error::Other(format!("expected analyzed, got {other:?}"))),
        }
    }

    // ---- recording (NativeEngine::recordStart; web main.tsx beginRecording, nativeTake) ----

    /// Starts a take from `from`; the app records on the output's clock from the next block.
    pub async fn record_start(&self, from: RecFrom) -> Result<()> {
        let (track, pair, mic) = match from { RecFrom::Track(i) => (Some(i), None, false), RecFrom::Pair(p) => (None, Some(p), false), RecFrom::Mic => (None, None, true) };
        match self.request(|req| ClientMsg::NativeRec { req, track, pair, mic }).await? {
            ServerMsg::NativeRec { on: true, .. } => Ok(()),
            other => Err(Error::Other(format!("expected nativeRec, got {other:?}"))),
        }
    }

    /// Stops the take and reads it back: where it starts (the song's frame, latency already taken off), float32
    /// stereo interleaved, and whether the Mac lost some of it. The app lets it go afterwards.
    pub async fn record_stop(&self) -> Result<RecTake> {
        let (start, lost, full, file) = match self.request(|req| ClientMsg::NativeRecStop { req }).await? {
            ServerMsg::NativeTake { start, lost, full, file, .. } => (start, lost, full, file),
            other => return Err(Error::Other(format!("expected nativeTake, got {other:?}"))),
        };
        let mut bytes: Vec<u8> = vec![];
        loop {
            let offset = bytes.len() as f64;
            let (size, data) = match self.request(|req| ClientMsg::NativeTakeRead { req, offset }).await? {
                ServerMsg::NativeTakeData { size, data, .. } => (size, data),
                other => return Err(Error::Other(format!("expected nativeTakeData, got {other:?}"))),
            };
            let piece = base64::engine::general_purpose::STANDARD.decode(data.as_bytes()).map_err(|e| Error::Other(format!("take: {e}")))?;
            if piece.is_empty() && (bytes.len() as f64) < size { return Err(Error::Other("the take stopped short".into())); }
            bytes.extend_from_slice(&piece);
            if bytes.len() as f64 >= size { break; }
        }
        let _ = self.send(&ClientMsg::NativeTakeDone);
        let pcm = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        Ok(RecTake { start: start as i64, pcm, lost, full, file })
    }
}

/// A file's analysis in the app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    pub frames: f64,
    /// Hits' (or beats') frames.
    pub at: Vec<f64>,
    /// The peak of every 128 frames, for "levels".
    pub levels: Vec<f32>,
    /// "beats" only: the tempo, the index of the beat that starts the first bar, and how sure the tracker is.
    pub bpm: f64,
    pub downbeat: usize,
    pub confidence: f64,
}

/// Where a take records from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecFrom {
    /// A track's output after its fader (its index in the snapshot).
    Track(i32),
    /// An interface input pair (0 is In 1-2).
    Pair(u32),
    /// The Mac's microphone (its first channel is the take).
    Mic,
}

/// A recorded take as the app hands it back.
#[derive(Clone, Debug, PartialEq)]
pub struct RecTake {
    /// The song's frame (48 kHz) the first frame belongs at.
    pub start: i64,
    /// Float32 stereo, interleaved.
    pub pcm: Vec<f32>,
    /// The Mac was too busy for some of it.
    pub lost: bool,
    /// The disk filled up: the take ended there (recs 17).
    pub full: bool,
    /// The take on disk as it recorded (the app's Takes folder), "" with none: a copy kept until it's in Audio Files.
    pub file: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_play_settles_only_on_a_state_from_it() {
        let t0 = Instant::now();
        let c = Cmd { playing: true, from: 96000.0, at: t0 };
        let later = t0 + Duration::from_millis(60);
        let no_loop = (false, 0.0, 0.0);
        assert!(!settles(&c, true, 96000.0, no_loop, t0), "too soon: the state may be from before the Play");
        assert!(!settles(&c, false, 10.0, no_loop, later), "a stopped state from before it");
        assert!(!settles(&c, true, 300000.0, no_loop, later), "playing elsewhere: from before a locate");
        assert!(settles(&c, true, 97000.0, no_loop, later));
        assert!(settles(&c, true, 50000.0, (true, 48000.0, 144000.0), later), "inside the loop after a wrap");
        assert!(settles(&c, false, 0.0, no_loop, t0 + Duration::from_secs(5)), "the app never did it");
    }

    #[test]
    fn the_heard_frame_moves_on_by_the_clock() {
        let at = Instant::now();
        let t = Transport { playing: true, pos: 50000.0, heard: Some(48000.0), at: Some(at) };
        assert!((t.heard_at(at + Duration::from_millis(10), 48000.0) - 48480.0).abs() < 1e-6);
        assert!((t.heard_at(at + Duration::from_secs(9), 48000.0) - 72000.0).abs() < 1e-6, "at most half a second on");
        assert_eq!(Transport { playing: false, ..t }.heard_at(at, 48000.0), 50000.0);
    }

    /// #898: while a Play's plug-ins cue, the app holds the heard frame at the start (and rendering hasn't moved
    /// either): the playhead stays there until the sound starts, instead of running on for 50 ms and jumping back.
    #[test]
    fn a_play_held_at_its_start_doesnt_run_on() {
        let at = Instant::now();
        let held = Transport { playing: true, pos: 96000.0, heard: Some(96000.0), at: Some(at) };
        assert_eq!(held.heard_at(at + Duration::from_millis(40), 48000.0), 96000.0);
        let going = Transport { pos: 99000.0, ..held };
        assert!((going.heard_at(at + Duration::from_millis(40), 48000.0) - 97920.0).abs() < 1e-6, "sounding: moves on");
    }
}
