//! The real WebSocket transport against a local server that serves the fake
//! relay's sessions: URL, Origin header, binary frames, close codes.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use loro::LoroDoc;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Message};
use togeda_sync::fake::{FakeRelay, ServerMsg};
use togeda_sync::wire::CLOSE_RELOAD;
use togeda_sync::{Credentials, RelayClient, RelayOptions, WsTransport};

async fn serve(relay: FakeRelay, seen: Arc<Mutex<Vec<(String, Option<String>)>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let relay = relay.clone();
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut uri = String::new();
                let mut origin = None;
                let ws = tokio_tungstenite::accept_hdr_async(tcp, |req: &Request, res: Response| {
                    uri = req.uri().to_string();
                    origin = req.headers().get("origin").and_then(|v| v.to_str().ok()).map(String::from);
                    Ok(res)
                })
                .await
                .unwrap();
                seen.lock().unwrap().push((uri.clone(), origin));
                let q = |n: &str| uri.split_once('?').and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix(&format!("{n}=")).map(String::from))).unwrap_or_default();
                let mut session = relay.accept(&q("dev_user"), &q("key"), false);
                let (mut tx, mut rx) = ws.split();
                loop {
                    tokio::select! {
                        m = rx.next() => match m {
                            Some(Ok(Message::Binary(b))) => session.frame_in(&b),
                            Some(Ok(_)) => {}
                            _ => break,
                        },
                        out = session.next() => match out {
                            Some(ServerMsg::Frame(f)) => { if tx.send(Message::Binary(f.into())).await.is_err() { break } }
                            Some(ServerMsg::Close(code)) => {
                                let frame = code.map(|c| CloseFrame { code: CloseCode::from(c), reason: "".into() });
                                let _ = tx.send(Message::Close(frame)).await;
                                break;
                            }
                            None => break,
                        },
                    }
                }
            });
        }
    });
    format!("ws://{addr}/v1")
}

fn doc(peer: u64) -> LoroDoc {
    let d = LoroDoc::new();
    d.set_peer_id(peer).unwrap();
    d
}

#[tokio::test]
async fn syncs_over_a_real_websocket() {
    let relay = FakeRelay::new();
    let seen = Arc::new(Mutex::new(vec![]));
    let url = serve(relay.clone(), seen.clone()).await;

    let d = doc(100);
    let mut o = RelayOptions::new("11111111-1111-4111-8111-111111111111", url, Credentials::dev("anna"));
    o.origin = Some("https://studio.togeda.app".into());
    o.solo_batch = Duration::from_millis(20);
    let c = RelayClient::spawn(d.clone(), o, Arc::new(WsTransport));

    for _ in 0..200 {
        if c.status().joined {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(c.status().joined, "{:?}", c.status());
    {
        let seen = seen.lock().unwrap();
        assert!(seen[0].0.contains("v=7") && seen[0].0.contains("dev_user=anna"));
        assert_eq!(seen[0].1.as_deref(), Some("https://studio.togeda.app"));
    }
    d.get_map("meta").insert("hello", "world").unwrap();
    d.commit();
    c.flush(Duration::from_secs(5)).await.unwrap();
    assert!(relay.doc().get_map("meta").get("hello").is_some());

    // A server newer than this client closes with 4426 over the wire.
    relay.kick_all(Some(CLOSE_RELOAD));
    for _ in 0..200 {
        if c.status().stale {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(c.status().stale);
    c.close(Duration::from_millis(100)).await;
}
