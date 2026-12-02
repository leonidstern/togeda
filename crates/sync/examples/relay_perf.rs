//! Two windows on one project through a relay, for web/scripts/perf-relay.mjs (which starts the relay with its
//! Postgres a little away): window A writes a new value RATE times a second for SECS seconds (one commit each) and
//! sends presence 30 times a second; window B notes when each value and each presence state arrives. Prints one JSON
//! line: `{out: [[ms, v]], edits: [[ms, v]], pres: [[ms, sentMs]], maxUnacked, drainMs, left}`.
//!
//! ```sh
//! TOGEDA_RELAY=ws://localhost:8108/v1 RATE=20 SECS=10 cargo run -q -p togeda-sync --example relay_perf
//! ```

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use loro::{LoroDoc, ToJson};
use togeda_sync::{Credentials, Event, RelayClient, RelayOptions, WsTransport};

fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64 }
fn env(k: &str, d: &str) -> String { std::env::var(k).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| d.into()) }

fn window(project: &str, relay: &str, peer: u64) -> (LoroDoc, RelayClient) {
    let d = LoroDoc::new();
    d.set_peer_id(peer).unwrap();
    let mut o = RelayOptions::new(project, relay, Credentials::dev("anna"));
    o.presence = serde_json::json!({ "user": "anna" });
    (d.clone(), RelayClient::spawn(d, o, Arc::new(WsTransport)))
}

async fn until(what: &str, secs: u64, f: impl Fn() -> bool) {
    let end = tokio::time::Instant::now() + Duration::from_secs(secs);
    while !f() {
        if tokio::time::Instant::now() > end { panic!("timed out waiting for {what}"); }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::main]
async fn main() {
    let relay = env("TOGEDA_RELAY", "ws://localhost:8080/v1");
    let rate: f64 = env("RATE", "20").parse().unwrap();
    let secs: f64 = env("SECS", "10").parse().unwrap();
    let r: u128 = rand::random();
    let r = (r & !(0xf000u128 << 64) | (0x4000u128 << 64)) & !(0xc000u128 << 48) | (0x8000u128 << 48);
    let h = format!("{r:032x}");
    let project = env("TOGEDA_PROJECT", &format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]));

    let (da, a) = window(&project, &relay, 7001);
    until("A joined", 60, || a.status().joined).await;
    let (db, b) = window(&project, &relay, 7002);
    until("B joined", 60, || b.status().joined).await;
    until("company", 20, || a.presence().len() == 2 && b.presence().len() == 2).await;

    // B notes each new value and each presence state of A's as it arrives.
    let edits = Arc::new(Mutex::new(Vec::<(i64, f64)>::new()));
    let pres = Arc::new(Mutex::new(Vec::<(i64, i64)>::new()));
    let mut ev = b.subscribe();
    let watch = {
        let (edits, pres, db, b) = (edits.clone(), pres.clone(), db.clone(), b.clone());
        tokio::spawn(async move {
            let mut last = None;
            while let Ok(e) = ev.recv().await {
                match e {
                    Event::Doc { remote: true } => {
                        let v = db.get_map("meta").get_deep_value().to_json_value().get("perfV").and_then(|v| v.as_f64());
                        if let Some(v) = v { edits.lock().unwrap().push((now(), v)); }
                    }
                    Event::Presence => {
                        let t = b.presence().get("7001").and_then(|p| p.get("perfT")).and_then(|t| t.as_i64());
                        if t.is_some() && t != last { last = t; pres.lock().unwrap().push((now(), t.unwrap())); }
                    }
                    _ => {}
                }
            }
        })
    };
    tokio::time::sleep(Duration::from_secs(1)).await;

    // A: presence every 33 ms, the save queue every 100 ms, a new value each 1/RATE s.
    let unacked = Arc::new(Mutex::new(0usize));
    let ticker = {
        let (a, unacked) = (a.clone(), unacked.clone());
        tokio::spawn(async move {
            let mut i = 0u64;
            loop {
                a.set_presence(serde_json::json!({ "perfT": now() }));
                if i % 3 == 0 { let n = a.status().unacked; let mut m = unacked.lock().unwrap(); *m = (*m).max(n); }
                i += 1;
                tokio::time::sleep(Duration::from_millis(33)).await;
            }
        })
    };
    let mut out = vec![];
    let t0 = now();
    let mut i = 0i64;
    while ((now() - t0) as f64) < secs * 1000.0 {
        let v = ((-40.0 + (i % 400) as f64 * 0.1 + 0.0001 * i as f64) * 10000.0).round() / 10000.0;
        da.get_map("meta").insert("perfV", v).unwrap();
        da.commit();
        out.push((now(), v));
        i += 1;
        let next = t0 + ((i as f64) * 1000.0 / rate) as i64;
        tokio::time::sleep(Duration::from_millis((next - now()).max(0) as u64)).await;
    }
    ticker.abort();
    let t_end = now();
    while a.status().unacked > 0 && now() - t_end < 120_000 { tokio::time::sleep(Duration::from_millis(20)).await; }
    let drain = now() - t_end;
    let left = a.status().unacked;
    tokio::time::sleep(Duration::from_secs(2)).await;
    watch.abort();
    let out_json = serde_json::json!({
        "out": out, "edits": *edits.lock().unwrap(), "pres": *pres.lock().unwrap(),
        "maxUnacked": *unacked.lock().unwrap(), "drainMs": drain, "left": left,
    });
    println!("{out_json}");
    a.close(Duration::from_secs(5)).await;
    b.close(Duration::from_secs(5)).await;
}
