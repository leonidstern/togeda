//! One connection to the app: the loopback WebSocket, or a direct one to the engine in this process (step 9c of the
//! Mac shell plan, native/include/togeda_engine.h `togeda_engine_connect`). Both carry the same messages; the rest of
//! the crate reads and writes a [`Conn`] the same way.
//!
//! The editor's own engine registers how to open a direct connection ([`set_local`]); [`Dialer::find`] takes it when
//! there is one, else the app-link.json of a Togeda running beside it (only when no engine is starting here).

use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures_util::{Sink, Stream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::link::AppLink;
use crate::{Error, Result};

/// What the engine sends on a direct connection.
#[derive(Debug)]
pub enum Frame {
    Text(String),
    Bytes(Vec<u8>),
    /// The engine closed it (or stopped).
    Closed,
}

/// The editor's end of a direct connection: what it sends. Dropping it closes the connection.
pub trait Pipe: Send + Sync {
    fn send_text(&self, text: &str);
    fn send_bytes(&self, bytes: &[u8]);
}

/// Opens a direct connection: `window` for the main one (let in as the window at once), else a plain one (media);
/// what the engine sends goes to `to`. None when the engine is gone.
pub type Opener = Arc<dyn Fn(bool, mpsc::UnboundedSender<Frame>) -> Option<Box<dyn Pipe>> + Send + Sync>;

static LOCAL: Mutex<Option<Opener>> = Mutex::new(None);
static EXPECT: AtomicBool = AtomicBool::new(false);

/// An engine is starting in this process: [`Dialer::find`] waits for it and never takes a link file meanwhile (its
/// own, or one a crash left behind). The app says so before it starts the engine.
pub fn expect_local() {
    EXPECT.store(true, Ordering::SeqCst);
}

/// The engine in this process, for every connection from now on. None: it stopped, or couldn't start (then a
/// Togeda running beside the editor is found by its link file).
pub fn set_local(opener: Option<Opener>) {
    let none = opener.is_none();
    *LOCAL.lock().unwrap() = opener;
    if none {
        EXPECT.store(false, Ordering::SeqCst);
    }
}

fn local() -> Option<Opener> {
    LOCAL.lock().unwrap().clone()
}

/// How to reach the app.
#[derive(Clone)]
pub enum Dialer {
    /// The loopback WebSocket of a Togeda found through its app-link.json.
    Socket(AppLink),
    /// The engine in this process.
    Local(Opener),
}

impl std::fmt::Debug for Dialer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Dialer::Socket(l) => write!(f, "Socket({})", l.url()),
            Dialer::Local(_) => write!(f, "Local"),
        }
    }
}

impl Dialer {
    /// The engine in this process once it's registered, else a running Togeda's link file in `data_dir`, waiting up
    /// to `within` for either.
    pub async fn find(data_dir: impl AsRef<Path>, within: Duration) -> Result<Dialer> {
        let end = Instant::now() + within;
        loop {
            if let Some(o) = local() {
                return Ok(Dialer::Local(o));
            }
            if EXPECT.load(Ordering::SeqCst) {
                if Instant::now() >= end {
                    return Err(Error::Other("the engine didn't start".into()));
                }
            } else {
                match AppLink::read(data_dir.as_ref()) {
                    Ok(l) => return Ok(Dialer::Socket(l)),
                    Err(e) if Instant::now() >= end => return Err(e),
                    Err(_) => {}
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub(crate) async fn open(&self, window: bool) -> Result<Conn> {
        match self {
            Dialer::Socket(link) => Ok(Conn::Ws(Box::new(crate::client::open_ws(link).await?))),
            Dialer::Local(o) => {
                let (tx, rx) = mpsc::unbounded_channel();
                let pipe = o(window, tx).ok_or(Error::Closed)?;
                Ok(Conn::Local(Local { pipe: Some(pipe), rx }))
            }
        }
    }
}

pub(crate) struct Local {
    pipe: Option<Box<dyn Pipe>>,
    rx: mpsc::UnboundedReceiver<Frame>,
}

/// A connection as a stream of messages and a sink for them, whichever way it goes.
pub(crate) enum Conn {
    Ws(Box<WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>>),
    Local(Local),
}

impl Stream for Conn {
    type Item = std::result::Result<Message, tungstenite::Error>;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.get_mut() {
            Conn::Ws(ws) => Pin::new(ws.as_mut()).poll_next(cx),
            // The pipe's callback holds the sender: once the connection is closed (either end) the stream ends.
            Conn::Local(l) => match l.rx.poll_recv(cx) {
                Poll::Ready(Some(Frame::Text(t))) => Poll::Ready(Some(Ok(Message::text(t)))),
                Poll::Ready(Some(Frame::Bytes(b))) => Poll::Ready(Some(Ok(Message::binary(b)))),
                Poll::Ready(Some(Frame::Closed)) | Poll::Ready(None) => Poll::Ready(None),
                Poll::Pending => Poll::Pending,
            },
        }
    }
}

impl Sink<Message> for Conn {
    type Error = tungstenite::Error;
    fn poll_ready(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::result::Result<(), Self::Error>> {
        match self.get_mut() {
            Conn::Ws(ws) => Pin::new(ws.as_mut()).poll_ready(cx),
            Conn::Local(_) => Poll::Ready(Ok(())),
        }
    }
    fn start_send(self: Pin<&mut Self>, item: Message) -> std::result::Result<(), Self::Error> {
        match self.get_mut() {
            Conn::Ws(ws) => Pin::new(ws.as_mut()).start_send(item),
            Conn::Local(l) => {
                let Some(pipe) = &l.pipe else { return Err(tungstenite::Error::AlreadyClosed) };
                match item {
                    Message::Text(t) => pipe.send_text(t.as_str()),
                    Message::Binary(b) => pipe.send_bytes(&b),
                    Message::Close(_) => l.pipe = None,
                    _ => {}
                }
                Ok(())
            }
        }
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::result::Result<(), Self::Error>> {
        match self.get_mut() {
            Conn::Ws(ws) => Pin::new(ws.as_mut()).poll_flush(cx),
            Conn::Local(_) => Poll::Ready(Ok(())),
        }
    }
    fn poll_close(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::result::Result<(), Self::Error>> {
        match self.get_mut() {
            Conn::Ws(ws) => Pin::new(ws.as_mut()).poll_close(cx),
            // Dropping the pipe closes it; the engine drops its callback, so the stream half ends too.
            Conn::Local(l) => {
                l.pipe = None;
                Poll::Ready(Ok(()))
            }
        }
    }
}
