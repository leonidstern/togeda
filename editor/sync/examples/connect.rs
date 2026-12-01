//! Connects to a Togeda stack (local or staging), opens a project and prints
//! what it gets. Run it against the local stack from docs/dev/setup.md:
//!
//! ```sh
//! TOGEDA_DEV_USER=anna cargo run --example connect
//! ```
//!
//! or against staging with a Supabase access token (the `access_token` of a
//! signed-in studio.togeda.app session) and an allowed origin:
//!
//! ```sh
//! TOGEDA_API=https://<api host> TOGEDA_RELAY=wss://<relay host>/v1 \
//! TOGEDA_TOKEN=<jwt> TOGEDA_ORIGIN=https://studio.togeda.app cargo run --example connect
//! ```
//!
//! Environment: TOGEDA_API (default http://localhost:8081), TOGEDA_RELAY
//! (default ws://localhost:8080/v1), TOGEDA_DEV_USER or TOGEDA_TOKEN,
//! TOGEDA_PROJECT (default: the newest of yours; a new one when you have
//! none), TOGEDA_ORIGIN, TOGEDA_LINK (a share link code), TOGEDA_EDIT=1
//! (writes `meta.syncProbe` and waits for the ack), TOGEDA_WATCH=<seconds>
//! (stay and print collaborators' presence and doc changes).

use std::sync::Arc;
use std::time::Duration;

use loro::{LoroDoc, ToJson};
use togeda_sync::api::{NewProject, ProjectFilter};
use togeda_sync::{Api, Credentials, Event, RelayClient, RelayOptions, WsTransport};

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api_url = env("TOGEDA_API").unwrap_or_else(|| "http://localhost:8081".into());
    let relay_url = env("TOGEDA_RELAY").unwrap_or_else(|| "ws://localhost:8080/v1".into());
    let mut creds = match (env("TOGEDA_TOKEN"), env("TOGEDA_DEV_USER")) {
        (Some(t), _) => Credentials::bearer(t),
        (None, Some(u)) => Credentials::dev(u),
        (None, None) => return Err("set TOGEDA_DEV_USER (local stack) or TOGEDA_TOKEN (staging)".into()),
    };
    if let Some(l) = env("TOGEDA_LINK") {
        creds = creds.with_link(l);
    }

    let api = Api::new(&api_url, creds.clone());
    let me = api.me().await?;
    println!("signed in as {} <{}> (can make projects: {})", me.name, me.email, me.allowed);

    let project = match env("TOGEDA_PROJECT") {
        Some(p) => p,
        None => {
            let mine = api.list_projects(ProjectFilter::Mine).await?;
            println!("{} projects of yours:", mine.len());
            for p in mine.iter().take(10) {
                println!("  {}  {}  ({})", p.id, p.name, p.role);
            }
            match mine.first() {
                Some(p) => p.id.clone(),
                None => {
                    let c = api.create_project(&NewProject { name: "Sync probe".into(), ..Default::default() }).await?;
                    println!("made project {} ({})", c.name, c.id);
                    c.id
                }
            }
        }
    };
    let info = api.project(&project).await?;
    println!("project {} role {} people {:?}", info.name, info.role, info.people.iter().map(|p| &p.name).collect::<Vec<_>>());
    let versions = api.versions(&project).await?;
    println!("{} versions, newest {:?}", versions.len(), versions.first().map(|v| (&v.kind, &v.name)));

    let doc = LoroDoc::new();
    let mut opts = RelayOptions::new(&project, relay_url, creds);
    opts.origin = env("TOGEDA_ORIGIN");
    opts.presence = serde_json::json!({ "user": me.name });
    let client = RelayClient::spawn(doc.clone(), opts, Arc::new(WsTransport));
    let mut events = client.subscribe();

    let mut status = client.watch_status();
    let joined = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let s = status.borrow().clone();
            if s.joined || s.problem.is_some() {
                return s;
            }
            if status.changed().await.is_err() {
                return s;
            }
        }
    })
    .await?;
    println!("relay: {} (role {:?}, colour {})", joined.text(), joined.role, joined.colour);
    if !joined.joined {
        return Err("did not join".into());
    }
    let json = doc.get_deep_value().to_json_value();
    let keys: Vec<_> = json.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
    println!("doc roots: {keys:?}; peers in the history: {}", doc.oplog_vv().len());

    if env("TOGEDA_EDIT").as_deref() == Some("1") && joined.can_edit {
        doc.get_map("meta").insert("syncProbe", format!("togeda-sync {}", env!("CARGO_PKG_VERSION")))?;
        doc.commit();
        client.flush(Duration::from_secs(10)).await?;
        println!("edit acked: {}", client.status().text());
    }

    if let Some(secs) = env("TOGEDA_WATCH").and_then(|s| s.parse::<u64>().ok()) {
        println!("watching for {secs} s");
        let end = tokio::time::Instant::now() + Duration::from_secs(secs);
        while let Ok(Ok(e)) = tokio::time::timeout_at(end, events.recv()).await {
            match e {
                Event::Doc { remote: true } => println!("doc changed by someone else"),
                Event::Presence => println!("presence: {:?}", client.presence()),
                Event::Status => println!("status: {}", client.status().text()),
                Event::Blob(j) => println!("blob: {j}"),
                Event::NeedReload => println!("services are newer than this client"),
                _ => {}
            }
        }
    }
    client.close(Duration::from_secs(5)).await;
    Ok(())
}
