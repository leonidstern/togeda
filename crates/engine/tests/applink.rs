//! The engine in this test's own process, reached the way the editor reaches it: app-link.json and the
//! loopback WebSocket (crates/applink), as the window. No helper binary, no daw-bridge-headless.
use std::time::Duration;

use applink::msg::{ClientMsg, ServerMsg};
use applink::{AppLink, Client};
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
