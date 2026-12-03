//! Against a real api (the local stack of docs/dev/setup.md). Skipped unless `TOGEDA_STACK_API` is set:
//!
//! ```sh
//! TOGEDA_STACK_API=http://localhost:8081 cargo test --test stack -- --nocapture
//! ```
//!
//! `tools/stack.sh` in this crate starts the api from the services workspace (Postgres given) and runs this test.

use loro::{LoroDoc, LoroMap, ToJson};
use togeda_sync::api::{NewProject, NewVersion, ProjectFilter, SnapshotDoc};
use togeda_sync::docs::{pull, push, Server};
use togeda_sync::{Api, Credentials, DocKind, Error};

fn meta(d: &LoroDoc, k: &str) -> Option<String> {
    d.get_map("meta").get_deep_value().to_json_value().get(k).and_then(|v| v.as_str().map(String::from))
}

#[tokio::test]
async fn send_read_comment_version_and_trash_against_the_local_stack() {
    let Ok(api_url) = std::env::var("TOGEDA_STACK_API") else {
        eprintln!("skipped: TOGEDA_STACK_API not set (see the header of this file)");
        return;
    };
    let api = Api::new(&api_url, Credentials::dev("anna"));
    let me = api.me().await.unwrap();
    assert!(me.allowed, "{me:?}");
    let made = api.create_project(&NewProject { name: format!("sync test {}", std::process::id()), ..Default::default() }).await.unwrap();
    let id = made.id.clone();
    assert!(api.list_projects(ProjectFilter::Mine).await.unwrap().iter().any(|p| p.id == id));

    // The owner's Mac sends the project; a second Mac of hers reads it.
    let d1 = LoroDoc::new();
    d1.set_peer_id(1001).unwrap();
    d1.get_map("meta").insert("syncProbe", "from rust").unwrap();
    d1.commit();
    let at = push(&api, &id, DocKind::Project, &d1, Server::default()).await.unwrap();
    assert_eq!(at.vv, d1.oplog_vv());
    let d2 = LoroDoc::new();
    d2.set_peer_id(1002).unwrap();
    let (seq, came) = pull(&api, &id, DocKind::Project, &d2, None).await.unwrap();
    assert!(came && seq >= 1);
    assert_eq!(meta(&d2, "syncProbe").as_deref(), Some("from rust"));
    d1.get_map("meta").insert("answer", "later").unwrap();
    d1.commit();
    push(&api, &id, DocKind::Project, &d1, at).await.unwrap();
    pull(&api, &id, DocKind::Project, &d2, Some(seq)).await.unwrap();
    assert_eq!(meta(&d2, "answer").as_deref(), Some("later"));

    // Her comment, with herself as author (the comment rules).
    let cd = LoroDoc::new();
    cd.set_peer_id(2001).unwrap();
    let c = cd.get_map("comments").insert_container("c1", LoroMap::new()).unwrap();
    c.insert("author", me.id.as_str()).unwrap();
    c.insert("body", "hello").unwrap();
    cd.commit();
    push(&api, &id, DocKind::Comments, &cd, Server::default()).await.unwrap();

    // Versions and snapshots see what was sent.
    let v = api.create_version(&id, &NewVersion { name: "Rust version".into(), ..Default::default() }).await.unwrap();
    assert!(api.versions(&id).await.unwrap().iter().any(|x| x.id == v && x.name.as_deref() == Some("Rust version")));
    let snap = api.fetch_doc(&id, SnapshotDoc::Project).await.unwrap();
    assert_eq!(meta(&snap, "answer").as_deref(), Some("later"));
    assert!(!api.version_snapshot(&id, &v).await.unwrap().is_empty());
    let notes = api.fetch_doc(&id, SnapshotDoc::Comments).await.unwrap();
    assert_eq!(notes.get_map("comments").len(), 1);

    api.trash_project(&id).await.unwrap();
    assert!(api.list_projects(ProjectFilter::Trash).await.unwrap().iter().any(|p| p.id == id));
    api.restore_project(&id).await.unwrap();
    api.trash_project(&id).await.unwrap();
    api.delete_project(&id).await.unwrap();
}

// ---------- the api's rules for a project's people ----------
// What the browser e2e tests (collab, voice, QoL together, tracks copy, offline history, stop sharing) checked on the
// services' side, kept when those tests went with the web editor (web removal step 5). People come in by the link
// (no invites since 2026-12-03).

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

fn stack() -> Option<String> {
    let Ok(api) = std::env::var("TOGEDA_STACK_API") else {
        eprintln!("skipped: TOGEDA_STACK_API not set (see the header of this file)");
        return None;
    };
    Some(api)
}

/// Turns the project's link on in `mode` and returns its token.
async fn link(h: &Http, id: &str, mode: &str) -> String {
    let link = h.as_("anna", "PUT", &format!("/v1/projects/{id}/link"), Some(serde_json::json!({ "mode": mode }))).await.1;
    link["token"].as_str().unwrap_or_else(|| panic!("no link token: {link}")).to_string()
}

fn ids(list: &serde_json::Value) -> Vec<String> {
    list["projects"].as_array().map(|a| a.iter().filter_map(|p| p["id"].as_str().map(String::from)).collect()).unwrap_or_default()
}

#[tokio::test]
async fn people_get_the_roles_they_are_given_and_strangers_nothing() {
    let Some(api_url) = stack() else { return };
    let h = Http::new(&api_url);
    for u in ["anna", "ben", "carl"] {
        assert_eq!(h.as_(u, "GET", "/v1/me", None).await.0, 200);
    }
    let (_, made) = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Roles test" }))).await;
    let id = made["id"].as_str().unwrap().to_string();
    // Nobody else edits: an edit link isn't given any more.
    assert_eq!(h.as_("anna", "PUT", &format!("/v1/projects/{id}/link"), Some(serde_json::json!({ "mode": "edit" }))).await.0, 400);
    let token = link(&h, &id, "comment").await;
    // Ben opens the comment link signed in: he comments, and can't send the project.
    assert_eq!(h.call(Some("ben"), "GET", &format!("/v1/projects/{id}"), None, &[("X-Share-Link", &token)]).await.0, 200);
    assert!(ids(&h.as_("ben", "GET", "/v1/projects?filter=shared", None).await.1).contains(&id), "a shared project is listed for Ben");
    let ben = Api::new(&api_url, Credentials::dev("ben").with_link(token.clone()));
    let mine = LoroDoc::new();
    mine.get_map("meta").insert("x", 1).unwrap();
    mine.commit();
    let e = push(&ben, &id, DocKind::Project, &mine, Server::default()).await.unwrap_err();
    assert!(matches!(e, Error::Http { status: 403, .. }), "{e:?}");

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
    let Some(api_url) = stack() else { return };
    let h = Http::new(&api_url);
    for u in ["anna", "ben"] {
        h.as_(u, "GET", "/v1/me", None).await;
    }
    let id = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Voice test" }))).await.1["id"].as_str().unwrap().to_string();
    let fake = "ab".repeat(32);
    let check = |kind: &str, size: u64| serde_json::json!({ "project": id, "files": [{ "hash": fake, "size": size, "kind": kind }] });
    let token = link(&h, &id, "view").await;
    let (st, _) = h.call(None, "POST", "/v1/blobs/check", Some(check("voice", 1000)), &[("X-Share-Link", &token)]).await;
    assert_eq!(st, 403, "someone who can only listen can't upload a voice note");
    let token = link(&h, &id, "comment").await;
    let extra = [("X-Share-Link", token.as_str())];
    let ben = |body| h.call(Some("ben"), "POST", "/v1/blobs/check", Some(body), &extra);
    assert_eq!(ben(check("audio", 1000)).await.0, 403, "a commenter can't upload audio");
    let (_, big) = ben(check("voice", 3_000_000)).await;
    assert_eq!(big["files"][&fake]["reason"], "too_large", "a voice note over 2 MB: {big}");
    let (st, ok) = ben(check("voice", 1000)).await;
    assert_eq!(st, 200, "a commenter's voice note: {ok}");
}

#[tokio::test]
async fn versions_are_renamed_and_deleted_unless_a_review_uses_them() {
    let Some(api_url) = stack() else { return };
    let h = Http::new(&api_url);
    for u in ["anna", "ben"] {
        h.as_(u, "GET", "/v1/me", None).await;
    }
    let id = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Versions test" }))).await.1["id"].as_str().unwrap().to_string();
    let v = |name: &str| serde_json::json!({ "kind": "named", "name": name });
    let v1 = h.as_("anna", "POST", &format!("/v1/projects/{id}/versions"), Some(v("Mix 1"))).await.1["id"].as_str().unwrap().to_string();
    let v2 = h.as_("anna", "POST", &format!("/v1/projects/{id}/versions"), Some(v("Typo"))).await.1["id"].as_str().unwrap().to_string();
    let names = || async { h.as_("anna", "GET", &format!("/v1/projects/{id}/versions"), None).await.1["versions"].as_array().unwrap().iter().filter_map(|x| x["name"].as_str().map(String::from)).collect::<Vec<_>>() };
    assert!((200..300).contains(&h.as_("anna", "PATCH", &format!("/v1/projects/{id}/versions/{v1}"), Some(serde_json::json!({ "name": "Mix 1 for the client" }))).await.0));
    assert!(names().await.contains(&"Mix 1 for the client".to_string()));
    assert_eq!(h.as_("anna", "PATCH", &format!("/v1/projects/{id}/versions/{v1}"), Some(serde_json::json!({ "name": "" }))).await.0, 400, "an empty name is refused");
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
    let Some(api_url) = stack() else { return };
    let h = Http::new(&api_url);
    for u in ["anna", "ben"] {
        h.as_(u, "GET", "/v1/me", None).await;
    }
    let id = h.as_("anna", "POST", "/v1/projects", Some(serde_json::json!({ "name": "Late Show" }))).await.1["id"].as_str().unwrap().to_string();
    let token = link(&h, &id, "comment").await;
    // Ben came in by the link: he's in the project now.
    assert_eq!(h.call(Some("ben"), "GET", &format!("/v1/projects/{id}"), None, &[("X-Share-Link", &token)]).await.0, 200);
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
