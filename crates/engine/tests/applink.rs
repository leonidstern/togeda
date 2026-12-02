//! The engine in this test's own process, reached the way the editor reaches it: app-link.json and the
//! loopback WebSocket (crates/applink), as the window. No helper binary, no daw-bridge-headless.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use applink::msg::{ClientMsg, ServerMsg};
use applink::{AppLink, Client, Dialer, Frame, Media, Pipe};
use togeda_engine::{Config, Engine};

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

#[tokio::test(flavor = "multi_thread")]
async fn in_process_engine_takes_the_window() {
    togeda_engine::run_helper_if_asked();
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let port = free_port();
    let engine = Engine::start(Config::test(&data, port)).expect("engine starts");
    assert_eq!(engine.port(), port);
    assert_eq!(engine.uploads_pending(), 0);

    let link = AppLink::wait(&data, Duration::from_secs(10)).await.expect("app-link.json written");
    let client = Client::connect(&link).await.expect("connects and authenticates as the window");
    // The window-only parts answer: the media key and a native engine on the null output.
    let key = client.media_key().await.expect("media key");
    assert!(!key.is_empty());
    let (_req, out) = client.native_on("00000000-0000-4000-8000-000000000000", None, false).await.expect("native on");
    assert!(out.is_some(), "the null output reports its format");
    // Plug-ins: the test formats are listed.
    let mut rx = client.events();
    client.send(&ClientMsg::Plugins).unwrap();
    let plugins = Client::wait_for(&mut rx, "plugins", Duration::from_secs(20), |m| match m {
        ServerMsg::Plugins { list, .. } if !list.is_empty() => Some(list.len()),
        _ => None,
    })
    .await;
    assert!(plugins.is_ok(), "test plug-ins listed: {plugins:?}");
    drop(client);
    drop(engine);
}

/// How the editor opens direct connections to its own engine (crates/app/src/app/native.rs `opener`, the same glue).
fn local(engine: Arc<Mutex<Option<Engine>>>) -> Dialer {
    struct P(togeda_engine::Conn);
    impl Pipe for P {
        fn send_text(&self, t: &str) { self.0.send_text(t) }
        fn send_bytes(&self, b: &[u8]) { self.0.send_bytes(b) }
    }
    Dialer::Local(Arc::new(move |window, tx| {
        let e = engine.lock().unwrap();
        let c = e.as_ref()?.connect(window, move |f| {
            let _ = tx.send(match f {
                togeda_engine::Frame::Text(t) => Frame::Text(t),
                togeda_engine::Frame::Bytes(b) => Frame::Bytes(b),
                togeda_engine::Frame::Closed => Frame::Closed,
            });
        });
        Some(Box::new(P(c)) as Box<dyn Pipe>)
    }))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_editor_reaches_its_own_engine_without_a_socket_and_hears_it_stop() {
    togeda_engine::run_helper_if_asked();
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let engine = Arc::new(Mutex::new(Some(Engine::start(Config::test(&data, free_port())).expect("engine starts"))));
    let dialer = local(engine.clone());

    // Let in as the window at once: no pairing, no app-link.json read.
    let client = Client::connect_with(&dialer).await.expect("a direct connection is the window");
    assert!(client.hello().can.iter().any(|c| c == "media"), "hello came: {:?}", client.hello().can);
    let (_req, out) = client.native_on("00000000-0000-4000-8000-000000000000", None, false).await.expect("native on");
    assert!(out.is_some(), "the null output reports its format");

    // The media connection goes the same way: a request's bytes reach the store.
    let media = Media::connect_via(&client).await.expect("media over a direct connection");
    let hash = media.hash(b"abc").await.expect("the store answers");
    assert_eq!(hash, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");

    // A plain direct connection is not the window: it must prove it, as a socket would.
    let plain = Dialer::Local(match &dialer { Dialer::Local(o) => { let o = o.clone(); Arc::new(move |_w, tx| o(false, tx)) } _ => unreachable!() });
    assert!(tokio::time::timeout(Duration::from_secs(3), Client::connect_with(&plain)).await.map_or(true, |r| r.is_err()),
        "a plain connection isn't let in without the pairing");

    // The engine stopping closes its connections: waiting requests and the events end, nothing hangs.
    let mut rx = client.events();
    *engine.lock().unwrap() = None;
    let closed = Client::wait_for(&mut rx, "nothing", Duration::from_secs(5), |_| None::<()>).await;
    assert!(matches!(closed, Err(applink::Error::Closed)), "the client hears the engine stop: {closed:?}");
    assert!(client.media_key().await.is_err(), "a request after the stop fails at once");
    // And a new connection is refused while there is no engine.
    assert!(Client::connect_with(&dialer).await.is_err());
}
