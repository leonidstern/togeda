//! The whole round on this computer: a feed and a build served over loopback, the check finds it newer, downloads
//! it, checks its signature, stages it next to the "AppImage", says so (status and on_update_ready), and Restart puts
//! it in place and starts it once this process would have ended. Unix only (the AppImage's way).
#![cfg(unix)]
use base64::Engine as _;
use ring::signature::KeyPair;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[test]
fn finds_downloads_checks_and_installs() {
    let b64 = base64::engine::general_purpose::STANDARD;
    let rng = ring::rand::SystemRandom::new();
    let pair = ring::signature::Ed25519KeyPair::from_pkcs8(
        ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap().as_ref(),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("ran");
    let new = format!("#!/bin/sh\necho \"$@\" > '{}'\n", marker.display()).into_bytes();
    let sig = b64.encode(pair.sign(&new).as_ref());

    let bad = b64.encode(pair.sign(b"something else").as_ref());
    let feed = |port: u16, sig: &str| {
        format!(
            r#"{{"build":43,"version":"0.1.43","url":"http://127.0.0.1:{port}/Togeda-0.1.43.AppImage","size":{},"sig":"{sig}"}}"#,
            new.len()
        )
    };
    let app = dir.path().join("Togeda-x86_64.AppImage");
    std::fs::write(&app, "old").unwrap();
    std::env::set_var("APPIMAGE", &app);
    std::env::set_var("TOGEDA_UPDATE_KEY_TEST", b64.encode(pair.public_key().as_ref()));
    std::env::set_var("TOGEDA_BUILD_TEST", "42");

    // Wrong signature first.
    let bad_port = serve_feed_and_file(&feed, &bad, &new);
    std::env::set_var("TOGEDA_UPDATE_FEED", format!("http://127.0.0.1:{bad_port}/linux.json"));
    assert!(togeda_updates::enabled());
    let (tx, rx) = mpsc::channel();
    togeda_updates::on_update_ready(move |v| tx.send(v).unwrap());
    assert!(togeda_updates::start());
    let failed = wait_for(|| matches!(togeda_updates::status(), togeda_updates::Status::Failed(_)));
    assert!(failed, "a wrong signature wasn't refused: {:?}", togeda_updates::status());
    assert!(!dir.path().join(".Togeda-x86_64.AppImage.next").exists());

    // Then the right one, through Check for Updates.
    let good_port = serve_feed_and_file(&feed, &sig, &new);
    std::env::set_var("TOGEDA_UPDATE_FEED", format!("http://127.0.0.1:{good_port}/linux.json"));
    assert!(togeda_updates::check_now());
    assert_eq!(rx.recv_timeout(Duration::from_secs(20)).unwrap(), "0.1.43");
    assert_eq!(togeda_updates::status(), togeda_updates::Status::Ready("0.1.43".into()));
    assert_eq!(std::fs::read_to_string(&app).unwrap(), "old", "nothing installs before Restart");

    // Restart: in place now, started only after this (test) process ends, so here only the file is checked.
    assert!(togeda_updates::install_update());
    assert_eq!(std::fs::read(&app).unwrap(), new);
    assert!(!togeda_updates::install_update(), "only once");
}

fn serve_feed_and_file(feed: &dyn Fn(u16, &str) -> String, sig: &str, file: &[u8]) -> u16 {
    // The feed names its own server's port: bind first, then serve.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let feed = feed(port, sig);
    let file = file.to_vec();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body: &[u8] = if req.starts_with("GET /linux.json") { feed.as_bytes() } else { &file };
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(body);
        }
    });
    port
}

fn wait_for(f: impl Fn() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(20) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}
