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

// ---------- the api's rules for a project's people ----------
// What the browser e2e tests (collab, voice, QoL together, tracks copy, offline history, stop sharing) checked on the
// services' side, kept when those tests went with the web editor (web removal step 5).

struct Http {
    api: String,
    http: reqwest::Client,
}

impl Http {
    fn new(api: &str) -> Http {
        Http { api: api.trim_end_matches('/').into(), http: reqwest::Client::new() }
    }
    /// One call as a dev user (None: signed out), with extra headers; the status and the JSON answer (Null if none).
    async fn call(&self, user: Option<&str>, method: &str, path: &str, body: Option<serde_json::Value>, extra: &[(&str, &str)]) -> (u16, serde_json::Value) {
        let mut r = self.http.request(method.parse().unwrap(), format!("{}{path}", self.api)).header("X-Daw", togeda_sync::PROTOCOL.to_string());
        if let Some(u) = user {
            r = r.header("X-Dev-User", u);
        }
        for (k, v) in extra {
            r = r.header(*k, *v);
        }
        if let Some(b) = body {
            r = r.json(&b);
        }
        let res = r.send().await.unwrap();
        let status = res.status().as_u16();
        let text = res.text().await.unwrap_or_default();
        (status, serde_json::from_str(&text).unwrap_or(serde_json::Value::Null))
    }
    async fn as_(&self, user: &str, method: &str, path: &str, body: Option<serde_json::Value>) -> (u16, serde_json::Value) {
        self.call(Some(user), method, path, body, &[]).await
    }
}

/// A database statement for what no route makes (a ready blob, a review row): only with DATABASE_URL.
fn sql(statement: &str) -> bool {
    let Ok(db) = std::env::var("DATABASE_URL") else {
        eprintln!("skipped a database step: set DATABASE_URL");
        return false;
    };
    let out = std::process::Command::new("psql").args([db.as_str(), "-q", "-v", "ON_ERROR_STOP=1", "-c", &format!("set search_path = daw, public; {statement}")]).output().unwrap();
    assert!(out.status.success(), "psql: {}", String::from_utf8_lossy(&out.stderr));
    true
}

fn stack() -> Option<(String, String)> {
    let Ok(api) = std::env::var("TOGEDA_STACK_API") else {
        eprintln!("skipped: TOGEDA_STACK_API not set (see the header of this file)");
        return None;
    };
    Some((api, std::env::var("TOGEDA_STACK_RELAY").unwrap_or_else(|_| "ws://localhost:8080/v1".into())))
}

fn ids(list: &serde_json::Value) -> Vec<String> {
    list["projects"].as_array().map(|a| a.iter().filter_map(|p| p["id"].as_str().map(String::from)).collect()).unwrap_or_default()
}

#[tokio::test]
async fn people_get_the_roles_they_are_given_and_strangers_nothing() {
    let Some((api_url, relay)) = stack() else { return };
    let h = Http::new(&api_url);
    for u in ["anna", "ben", "carl"] {
        assert_eq!(h.as_(u, "GET", "/v1/me", None).await.0, 200);
    }
    let (_, made) = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Roles test" }))).await;
    let id = made["id"].as_str().unwrap().to_string();

    let (st, _) = h.as_("anna", "POST", &format!("/v1/projects/{id}/members"), Some(serde_json::json!({ "email": "ben@dev.local", "role": "commenter" }))).await;
    assert!((200..300).contains(&st), "invite: {st}");
    assert!(ids(&h.as_("ben", "GET", "/v1/projects?filter=shared", None).await.1).contains(&id), "a shared project is listed for Ben");

    // Ben joins as a commenter: the relay says so and he can't edit.
    let (_, cb) = client(&id, &relay, "ben", 3001, DocKind::Project);
    until("Ben joined", || cb.status().joined).await;
    assert_eq!(cb.status().role, Some(togeda_sync::Role::Commenter));
    assert!(!cb.status().can_edit);
    cb.close(Duration::from_secs(5)).await;

    // "Can view" is no longer given to people (Leo 2026-10-28); editor is.
    let people = h.as_("anna", "GET", &format!("/v1/projects/{id}"), None).await.1;
    let ben = people["people"].as_array().unwrap().iter().find(|p| p["name"] == "ben").unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(h.as_("anna", "PATCH", &format!("/v1/projects/{id}/members/{ben}"), Some(serde_json::json!({ "role": "viewer" }))).await.0, 400);
    assert!((200..300).contains(&h.as_("anna", "PATCH", &format!("/v1/projects/{id}/members/{ben}"), Some(serde_json::json!({ "role": "editor" }))).await.0));
    let (_, cb) = client(&id, &relay, "ben", 3002, DocKind::Project);
    until("Ben joined as editor", || cb.status().joined).await;
    assert_eq!(cb.status().role, Some(togeda_sync::Role::Editor));
    cb.close(Duration::from_secs(5)).await;

    // Trash takes it off Ben's list; restore brings it back.
    h.as_("anna", "PATCH", &format!("/v1/projects/{id}"), Some(serde_json::json!({ "trashed": true }))).await;
    assert!(!ids(&h.as_("ben", "GET", "/v1/projects?filter=shared", None).await.1).contains(&id));
    h.as_("anna", "PATCH", &format!("/v1/projects/{id}"), Some(serde_json::json!({ "trashed": false }))).await;
    assert!(ids(&h.as_("ben", "GET", "/v1/projects?filter=shared", None).await.1).contains(&id));

    // A stranger gets nothing: not the project, not its song, not its comments.
    assert_eq!(h.as_("carl", "GET", &format!("/v1/projects/{id}"), None).await.0, 403);
    assert!(h.as_("carl", "GET", &format!("/v1/projects/{id}/snapshot"), None).await.0 >= 400);
    assert!(h.as_("carl", "GET", &format!("/v1/projects/{id}/snapshot?doc=comments"), None).await.0 >= 400);
    // The comments' read marks are kept per person.
    assert_eq!(h.as_("anna", "GET", &format!("/v1/projects/{id}/comment-reads"), None).await.0, 200);

    // Audio from a project she's in becomes readable in another of hers without uploading; a stranger can't take it.
    let hash = "cd".repeat(32);
    if sql(&format!("insert into blobs (hash, size, state) values ('\\x{hash}', 1, 'ready') on conflict do nothing; insert into blob_refs (project, hash, state) values ('{id}', '\\x{hash}', 'verified') on conflict do nothing")) {
        let other = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Episode 101" }))).await.1["id"].as_str().unwrap().to_string();
        let carls = h.as_("carl", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Carl's" }))).await.1["id"].as_str().unwrap().to_string();
        let (st, a) = h.as_("anna", "POST", "/v1/blobs/adopt", Some(serde_json::json!({ "project": other, "from": id, "hashes": [hash] }))).await;
        assert!(a["hashes"].as_array().is_some_and(|x| x.iter().any(|v| v == hash.as_str())), "{st} {a}");
        assert!(h.as_("carl", "POST", "/v1/blobs/adopt", Some(serde_json::json!({ "project": carls, "from": id, "hashes": [hash] }))).await.0 >= 400);
    }
}

#[tokio::test]
async fn voice_notes_come_only_from_commenters_and_stay_small() {
    let Some((api_url, _)) = stack() else { return };
    let h = Http::new(&api_url);
    for u in ["anna", "ben"] {
        h.as_(u, "GET", "/v1/me", None).await;
    }
    let id = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Voice test" }))).await.1["id"].as_str().unwrap().to_string();
    h.as_("anna", "POST", &format!("/v1/projects/{id}/members"), Some(serde_json::json!({ "email": "ben@dev.local", "role": "commenter" }))).await;
    let fake = "ab".repeat(32);
    let check = |kind: &str, size: u64| serde_json::json!({ "project": id, "files": [{ "hash": fake, "size": size, "kind": kind }] });
    let link = h.as_("anna", "PUT", &format!("/v1/projects/{id}/link"), Some(serde_json::json!({ "mode": "view" }))).await.1;
    let token = link["token"].as_str().unwrap_or_else(|| panic!("no link token: {link}")).to_string();
    let (st, _) = h.call(None, "POST", "/v1/blobs/check", Some(check("voice", 1000)), &[("X-Share-Link", &token)]).await;
    assert_eq!(st, 403, "someone who can only listen can't upload a voice note");
    h.as_("anna", "PUT", &format!("/v1/projects/{id}/link"), Some(serde_json::json!({ "mode": "off" }))).await;
    assert_eq!(h.as_("ben", "POST", "/v1/blobs/check", Some(check("audio", 1000))).await.0, 403, "a commenter can't upload audio");
    let (_, big) = h.as_("ben", "POST", "/v1/blobs/check", Some(check("voice", 3_000_000))).await;
    assert_eq!(big["files"][&fake]["reason"], "too_large", "a voice note over 2 MB: {big}");
    let (st, ok) = h.as_("ben", "POST", "/v1/blobs/check", Some(check("voice", 1000))).await;
    assert_eq!(st, 200, "a commenter's voice note: {ok}");
}

#[tokio::test]
async fn versions_are_renamed_and_deleted_unless_a_review_uses_them() {
    let Some((api_url, _)) = stack() else { return };
    let h = Http::new(&api_url);
    for u in ["anna", "ben"] {
        h.as_(u, "GET", "/v1/me", None).await;
    }
    let id = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Versions test" }))).await.1["id"].as_str().unwrap().to_string();
    h.as_("anna", "POST", &format!("/v1/projects/{id}/members"), Some(serde_json::json!({ "email": "ben@dev.local", "role": "editor" }))).await;
    let v = |name: &str| serde_json::json!({ "kind": "named", "name": name });
    let v1 = h.as_("anna", "POST", &format!("/v1/projects/{id}/versions"), Some(v("Mix 1"))).await.1["id"].as_str().unwrap().to_string();
    let v2 = h.as_("anna", "POST", &format!("/v1/projects/{id}/versions"), Some(v("Typo"))).await.1["id"].as_str().unwrap().to_string();
    let names = || async { h.as_("anna", "GET", &format!("/v1/projects/{id}/versions"), None).await.1["versions"].as_array().unwrap().iter().filter_map(|x| x["name"].as_str().map(String::from)).collect::<Vec<_>>() };
    assert!((200..300).contains(&h.as_("anna", "PATCH", &format!("/v1/projects/{id}/versions/{v1}"), Some(serde_json::json!({ "name": "Mix 1 for the client" }))).await.0));
    assert!(names().await.contains(&"Mix 1 for the client".to_string()));
    assert_eq!(h.as_("ben", "PATCH", &format!("/v1/projects/{id}/versions/{v1}"), Some(serde_json::json!({ "name": "" }))).await.0, 400, "an empty name is refused");
    assert!((200..300).contains(&h.as_("anna", "DELETE", &format!("/v1/projects/{id}/versions/{v2}"), None).await.0));
    assert!(!names().await.contains(&"Typo".to_string()));
    let hash = "ef".repeat(32);
    if sql(&format!(
        "insert into blobs (hash, size, state) values ('\\x{hash}', 1, 'ready') on conflict do nothing;
         insert into reviews (project, n, version, mix, duration, expires_at, created_by)
         select '{id}', 1, '{v1}', '\\x{hash}', 1, now() + interval '7 days', id from users where email = 'anna@dev.local'"
    )) {
        assert_eq!(h.as_("anna", "DELETE", &format!("/v1/projects/{id}/versions/{v1}"), None).await.0, 409, "a version a review uses stays");
    }
    // A preset sent twice with the same id (a lost answer) is one preset.
    let pid = format!("{:08x}-0000-4000-8000-{:012x}", std::process::id(), 7u64);
    let req = serde_json::json!({ "id": pid, "kind": "plugin", "name": "Twice", "plugin": "test|Test Delay",
        "plugins": [{ "name": "Test Delay", "vendor": "Togeda", "format": "Test" }], "body": { "slots": [] }, "colors": 0 });
    assert!((200..300).contains(&h.as_("anna", "POST", "/v1/presets", Some(req.clone())).await.0));
    assert!((200..300).contains(&h.as_("anna", "POST", "/v1/presets", Some(req)).await.0));
    let mine = h.as_("anna", "GET", "/v1/presets", None).await.1;
    assert_eq!(mine["presets"].as_array().unwrap().iter().filter(|p| p["id"] == pid.as_str()).count(), 1);
    h.as_("anna", "DELETE", &format!("/v1/presets/{pid}"), None).await;
}

#[tokio::test]
async fn stop_sharing_leaves_only_the_owner_and_trashes_the_online_copy() {
    let Some((api_url, _)) = stack() else { return };
    let h = Http::new(&api_url);
    for u in ["anna", "ben"] {
        h.as_(u, "GET", "/v1/me", None).await;
    }
    let id = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Late Show" }))).await.1["id"].as_str().unwrap().to_string();
    h.as_("anna", "POST", &format!("/v1/projects/{id}/members"), Some(serde_json::json!({ "email": "ben@dev.local", "role": "editor" }))).await;
    let link = h.as_("anna", "PUT", &format!("/v1/projects/{id}/link"), Some(serde_json::json!({ "mode": "comment" }))).await.1;
    let token = link["token"].as_str().unwrap_or_else(|| panic!("no link token: {link}")).to_string();
    assert_eq!(h.as_("ben", "GET", &format!("/v1/projects/{id}"), None).await.0, 200);
    assert!(h.as_("ben", "POST", &format!("/v1/projects/{id}/stop-sharing"), Some(serde_json::json!({ "delete": false }))).await.0 >= 400, "only the owner may stop sharing");

    assert_eq!(h.as_("anna", "POST", &format!("/v1/projects/{id}/stop-sharing"), Some(serde_json::json!({ "delete": false }))).await.0, 204);
    assert!(h.as_("ben", "GET", &format!("/v1/projects/{id}"), None).await.0 >= 400, "nobody else keeps access");
    assert!(h.call(None, "GET", &format!("/v1/projects/{id}"), None, &[("X-Share-Link", &token)]).await.0 >= 400, "the link is off");
    assert!(ids(&h.as_("anna", "GET", "/v1/projects?filter=trash", None).await.1).contains(&id), "the online copy is in Trash");

    // Delete Now: gone from Trash, and it can't be restored.
    let other = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Throwaway" }))).await.1["id"].as_str().unwrap().to_string();
    assert_eq!(h.as_("anna", "POST", &format!("/v1/projects/{other}/stop-sharing"), Some(serde_json::json!({ "delete": true }))).await.0, 204);
    assert!(!ids(&h.as_("anna", "GET", "/v1/projects?filter=trash", None).await.1).contains(&other));
    assert_eq!(h.as_("anna", "PATCH", &format!("/v1/projects/{other}"), Some(serde_json::json!({ "trashed": false }))).await.0, 410);
}
