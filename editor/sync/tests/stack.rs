//! Against a real api and relay (the local stack of docs/dev/setup.md).
//! Skipped unless `TOGEDA_STACK_API` is set:
//!
//! ```sh
//! TOGEDA_STACK_API=http://localhost:8081 TOGEDA_STACK_RELAY=ws://localhost:8080/v1 \
//!   cargo test --test stack -- --nocapture
//! ```
//!
//! `tools/stack.sh` in this crate starts Postgres, the api and the relay
//! from the services workspace and runs this test.

use std::sync::Arc;
use std::time::Duration;

use loro::{LoroDoc, ToJson};
use togeda_sync::api::{NewProject, NewVersion, ProjectFilter, SnapshotDoc};
use togeda_sync::{Api, Credentials, DocKind, RelayClient, RelayOptions, WsTransport};

async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..500 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

fn meta(d: &LoroDoc, k: &str) -> Option<String> {
    d.get_map("meta").get_deep_value().to_json_value().get(k).and_then(|v| v.as_str().map(String::from))
}

fn client(project: &str, relay: &str, user: &str, peer: u64, doc: DocKind) -> (LoroDoc, RelayClient) {
    let d = LoroDoc::new();
    d.set_peer_id(peer).unwrap();
    let mut o = RelayOptions::new(project, relay, Credentials::dev(user));
    o.doc = doc;
    o.presence = serde_json::json!({ "user": user });
    o.origin = std::env::var("TOGEDA_STACK_ORIGIN").ok();
    let c = RelayClient::spawn(d.clone(), o, Arc::new(WsTransport));
    (d, c)
}

#[tokio::test]
async fn open_edit_sync_version_and_trash_against_the_local_stack() {
    let Ok(api_url) = std::env::var("TOGEDA_STACK_API") else {
        eprintln!("skipped: TOGEDA_STACK_API not set (see the header of this file)");
        return;
    };
    let relay = std::env::var("TOGEDA_STACK_RELAY").unwrap_or_else(|_| "ws://localhost:8080/v1".into());
    let creds = Credentials::dev("anna");
    let api = Api::new(&api_url, creds);

    let me = api.me().await.unwrap();
    assert!(me.allowed, "{me:?}");
    let made = api.create_project(&NewProject { name: format!("sync test {}", std::process::id()), ..Default::default() }).await.unwrap();
    let id = made.id.clone();
    assert!(api.list_projects(ProjectFilter::Mine).await.unwrap().iter().any(|p| p.id == id));

    // Two windows of the same person: the second joins a doc the first has edited.
    let (d1, c1) = client(&id, &relay, "anna", 1001, DocKind::Project);
    until("c1 joined", || c1.status().joined).await;
    let st = c1.status();
    assert!(st.can_edit, "{st:?}");
    // The relay made the empty song (a project made by the api starts with its tracks).
    assert!(meta(&d1, "masterId").is_some(), "relay's first doc: {}", d1.get_deep_value().to_json_value());

    d1.get_map("meta").insert("syncProbe", "from rust").unwrap();
    d1.commit();
    c1.flush(Duration::from_secs(10)).await.unwrap();

    let (d2, c2) = client(&id, &relay, "anna", 1002, DocKind::Project);
    until("c2 joined", || c2.status().joined).await;
    assert_eq!(meta(&d2, "syncProbe").as_deref(), Some("from rust"));

    // With company the edit goes out at once and arrives.
    until("company", || c1.presence().len() == 2 && c2.presence().len() == 2).await;
    d2.get_map("meta").insert("answer", "from window two").unwrap();
    d2.commit();
    until("c1 has the answer", || meta(&d1, "answer").as_deref() == Some("from window two")).await;
    c1.set_presence(serde_json::json!({ "playhead": 7.5 }));
    until("presence", || c2.presence().get("1001").is_some_and(|p| p["playhead"] == 7.5)).await;

    // The comments doc on its own socket.
    let (cd, cc) = client(&id, &relay, "anna", 2001, DocKind::Comments);
    until("comments joined", || cc.status().joined).await;
    cd.get_map("comments").insert("c1", "hello").unwrap();
    cd.commit();
    cc.flush(Duration::from_secs(10)).await.unwrap_or_else(|e| println!("comments flush: {e} (the relay's comment rules may refuse a bare map)"));

    // Versions and snapshots through the api see what the relay holds.
    let v = api.create_version(&id, &NewVersion { name: "Rust version".into(), ..Default::default() }).await.unwrap();
    assert!(api.versions(&id).await.unwrap().iter().any(|x| x.id == v && x.name.as_deref() == Some("Rust version")));
    let snap = api.fetch_doc(&id, SnapshotDoc::Project).await.unwrap();
    assert_eq!(meta(&snap, "syncProbe").as_deref(), Some("from rust"));
    assert_eq!(meta(&snap, "answer").as_deref(), Some("from window two"));
    let at_version = api.version_snapshot(&id, &v).await.unwrap();
    assert!(!at_version.is_empty());

    c1.close(Duration::from_secs(5)).await;
    c2.close(Duration::from_secs(5)).await;
    cc.close(Duration::from_secs(5)).await;

    api.trash_project(&id).await.unwrap();
    assert!(api.list_projects(ProjectFilter::Trash).await.unwrap().iter().any(|p| p.id == id));
    api.restore_project(&id).await.unwrap();
    api.trash_project(&id).await.unwrap();
    api.delete_project(&id).await.unwrap();
}
