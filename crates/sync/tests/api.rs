//! The api client and the outbox against a local server that answers with
//! the shapes services/api sends (read from its handlers, not guessed).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use serde_json::{json, Value};
use togeda_sync::api::{Api, ClaimAnswer, FileClaim, NewProject, NewVersion, ProjectFilter, SnapshotDoc};
use togeda_sync::outbox::{Outbox, Sent};
use togeda_sync::{Credentials, Error, TokenSource};

const P: &str = "11111111-1111-4111-8111-111111111111";
const R: &str = "22222222-2222-4222-8222-222222222222";
const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[derive(Default)]
struct S {
    log: Mutex<Vec<(String, String, Value)>>,
    /// GET /v1/projects fails this many times first.
    fail: AtomicUsize,
    /// 503 for everything while true.
    down: Mutex<bool>,
    snapshot: Mutex<Vec<u8>>,
    /// Only this bearer token is good (401 otherwise).
    only_token: Mutex<Option<String>>,
    /// The services' protocol moved on: every call gets 426.
    newer: std::sync::atomic::AtomicBool,
}

fn headers_json(h: &HeaderMap) -> Value {
    let g = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).map(String::from);
    json!({ "x-daw": g("x-daw"), "authorization": g("authorization"), "x-dev-user": g("x-dev-user"),
            "x-share-link": g("x-share-link"), "x-upload-token": g("x-upload-token") })
}

async fn handle(State(s): State<Arc<S>>, req: Request) -> Response {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let headers = req.headers().clone();
    let body: Value = serde_json::from_slice(&to_bytes(req.into_body(), 1 << 20).await.unwrap()).unwrap_or(Value::Null);
    let path = uri.path().to_string();
    s.log.lock().unwrap().push((method.to_string(), uri.to_string(), json!({ "h": headers_json(&headers), "body": body.clone() })));
    let err = |code: u16, msg: &str| (StatusCode::from_u16(code).unwrap(), axum::Json(json!({ "error": msg }))).into_response();
    if *s.down.lock().unwrap() {
        return err(503, "try again");
    }
    if s.newer.load(Ordering::SeqCst) || headers.get("x-daw").and_then(|v| v.to_str().ok()) != Some("6") {
        return (StatusCode::UPGRADE_REQUIRED, axum::Json(json!({ "error": "reload", "protocol": 7 }))).into_response();
    }
    if let Some(t) = s.only_token.lock().unwrap().as_ref() {
        let got = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
        if got != format!("Bearer {t}") {
            return err(401, "sign in");
        }
    }
    let ok = |v: Value| axum::Json(v).into_response();
    match (method, path.as_str()) {
        (Method::GET, "/v1/me") => ok(json!({ "id": "u1", "email": "anna@dev.local", "name": "Anna", "allowed": true, "admin": false })),
        (Method::GET, "/v1/projects") => {
            if s.fail.load(Ordering::SeqCst) > 0 {
                s.fail.fetch_sub(1, Ordering::SeqCst);
                return err(500, "database");
            }
            let filter = uri.query().unwrap_or("");
            if filter.contains("trash") {
                return ok(json!({ "projects": [] }));
            }
            ok(json!({ "projects": [{ "id": P, "name": "Demo Song", "editedAt": 1_700_000_000_000i64, "trashedAt": null,
                                       "role": "owner", "owner": "Anna", "people": ["Anna", "Ben"] }] }))
        }
        (Method::POST, "/v1/projects") => {
            let name = body["name"].as_str().filter(|n| !n.is_empty()).unwrap_or("Untitled project");
            ok(json!({ "id": body.get("id").cloned().unwrap_or(json!(P)), "name": name }))
        }
        (Method::GET, p) if p == format!("/v1/projects/{P}") => ok(json!({
            "id": P, "name": "Demo Song", "owner": "u1", "role": "editor", "me": "u1",
            "people": [{ "id": "u1", "name": "Anna", "email": "anna@dev.local", "role": "owner" }],
            "invites": [{ "email": "ben@dev.local", "role": "editor" }],
            "link": { "mode": "off", "token": null, "code": null } })),
        (Method::PATCH, p) if p == format!("/v1/projects/{P}") => StatusCode::NO_CONTENT.into_response(),
        (Method::GET, p) if p == format!("/v1/projects/{P}/versions") => ok(json!({ "versions": [
            { "id": "v1", "kind": "named", "name": "Mix 1", "note": null, "summary": "", "at": 1_700_000_000_000i64, "seq": 12, "authors": ["Anna"], "mix": false },
            { "id": "v2", "kind": "auto", "name": null, "note": null, "summary": "", "at": 1_700_000_100_000i64, "seq": 20, "authors": [], "mix": true }] })),
        (Method::POST, p) if p == format!("/v1/projects/{P}/versions") => {
            if body["name"].as_str().unwrap_or("").is_empty() && body["kind"] != "restore" {
                return err(400, "name required");
            }
            ok(json!({ "id": body.get("id").cloned().unwrap_or(json!("v3")) }))
        }
        (Method::GET, p) if p == format!("/v1/projects/{P}/snapshot") => s.snapshot.lock().unwrap().clone().into_response(),
        (Method::POST, "/v1/blobs/check") => {
            let f = &body["files"][0];
            ok(json!({ "files": {
                f["hash"].as_str().unwrap(): { "action": "upload", "upload": "22222222-2222-4222-8222-222222222222",
                    "token": "tok", "size": f["size"], "multipart": false, "partSize": 8388608 },
                "bbbb": { "action": "have" }, "cccc": { "action": "refused", "reason": "too_large" } } }))
        }
        (Method::POST, p) if p.starts_with("/v1/blobs/") && p.ends_with("/complete") => {
            if headers.get("x-upload-token").and_then(|v| v.to_str().ok()) != Some("tok") {
                return err(403, "that upload token isn't good");
            }
            (StatusCode::ACCEPTED, axum::Json(json!({ "state": "verifying" }))).into_response()
        }
        (Method::POST, "/v1/blobs/status") => ok(json!({ "blobs": { HASH: {
            "state": "ready", "holder": null, "holderName": null, "format": "flac", "rate": 48000, "channels": 2,
            "frames": 96000, "error": null, "quick": null, "size": 1234 } } })),
        (Method::POST, "/v1/blobs/tokens") => ok(json!({ "expires": 1_700_003_600u64, "tokens": { HASH: "dl" } })),
        // services/api reviews.rs `list`: what people who can comment get (no emails or links).
        (Method::GET, p) if p == format!("/v1/projects/{P}/reviews") => ok(json!({ "reviews": [{
            "id": R, "n": 2, "label": "", "version": null, "mix": "ab", "picture": null, "info": null, "start": 0.0, "duration": 61.5,
            "times": "bars", "cover": false, "expires": 1.8e9, "at": 1.7e9, "by": "Anna",
            "reviewers": [{ "id": "rv1", "name": "Ben", "off": false, "opens": 3, "lastOpen": 1.7e9, "album": null }],
            "comments": [
                { "id": "c1", "parent": null, "reviewer": "rv1", "author": null, "at": 12.5, "until": null, "body": "Too loud here",
                  "internal": false, "voice": null, "spot": { "k": "spot", "x": 0.5, "y": 0.25, "w": 0.0, "h": 0.0 }, "done": false,
                  "doneBy": null, "likes": 0, "likedBy": [], "created": 1.7e9 },
                { "id": "c2", "parent": "c1", "reviewer": null, "author": "Anna", "at": null, "until": null, "body": "Lowered it",
                  "internal": false, "voice": null, "spot": null, "done": true, "doneBy": "Anna", "likes": 0, "likedBy": [], "created": 1.7e9 }] }] })),
        (Method::POST, p) if p == format!("/v1/projects/{P}/reviews/{R}/comments") => {
            if body["parent"] != "c1" || body["body"].as_str().unwrap_or("").is_empty() { return err(400, "bad reply"); }
            ok(json!({ "id": "c3" }))
        }
        _ => err(404, "no such route"),
    }
}

async fn serve() -> (String, Arc<S>) {
    let s = Arc::new(S::default());
    let app = Router::new().fallback(handle).with_state(s.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), s)
}

fn api(url: &str) -> Api {
    Api::new(url, Credentials::dev("anna")).without_backoff()
}

#[tokio::test]
async fn the_calls_the_editor_needs_first() {
    let (url, s) = serve().await;
    let api = api(&url);

    let me = api.me().await.unwrap();
    assert_eq!((me.name.as_str(), me.allowed), ("Anna", true));

    let list = api.list_projects(ProjectFilter::Mine).await.unwrap();
    assert_eq!(list[0].id, P);
    assert_eq!(list[0].people, ["Anna", "Ben"]);
    assert_eq!(list[0].trashed_at, None);
    assert!(api.list_projects(ProjectFilter::Trash).await.unwrap().is_empty());

    let info = api.project(P).await.unwrap();
    assert_eq!(info.role, "editor");
    assert_eq!(info.invites.unwrap()[0].email, "ben@dev.local");
    assert_eq!(info.link.unwrap().mode, "off");

    // A project the editor makes offline first brings its own id.
    let c = api.create_project(&NewProject { name: "".into(), ..Default::default() }).await.unwrap();
    assert_eq!(c.name, "Untitled project");
    let mine = "22222222-2222-4222-8222-222222222222".to_string();
    let c = api.create_project(&NewProject { name: "Local".into(), id: Some(mine.clone()), genesis: Some("client".into()), only: None }).await.unwrap();
    assert_eq!(c.id, mine);
    let log = s.log.lock().unwrap();
    let sent = &log.iter().rev().find(|(m, p, _)| m == "POST" && p == "/v1/projects").unwrap().2["body"];
    assert_eq!(sent, &json!({ "name": "Local", "id": mine, "genesis": "client" }), "no null fields on the wire");
    drop(log);

    api.rename_project(P, "Renamed").await.unwrap();
    api.trash_project(P).await.unwrap();
    api.restore_project(P).await.unwrap();
    let log = s.log.lock().unwrap();
    let bodies: Vec<_> = log.iter().filter(|(m, _, _)| m == "PATCH").map(|(_, _, b)| b["body"].clone()).collect();
    assert_eq!(bodies, [json!({ "name": "Renamed" }), json!({ "trashed": true }), json!({ "trashed": false })]);
    drop(log);

    let vs = api.versions(P).await.unwrap();
    assert_eq!((vs.len(), vs[0].name.as_deref(), vs[1].kind.as_str(), vs[1].mix), (2, Some("Mix 1"), "auto", true));
    let id = api.create_version(P, &NewVersion { name: "Final".into(), ..Default::default() }).await.unwrap();
    assert_eq!(id, "v3");
    let e = api.create_version(P, &NewVersion::default()).await.unwrap_err();
    assert_eq!((e.status(), e.to_string().as_str()), (Some(400), "http 400: name required"));
}

#[tokio::test]
async fn every_call_carries_the_headers_the_page_sends() {
    let (url, s) = serve().await;
    let creds = Credentials::bearer("secret").with_link("abc123");
    let api = Api::new(&url, creds);
    api.project(P).await.unwrap();
    api.me().await.unwrap();
    let log = s.log.lock().unwrap();
    let h = &log[0].2["h"];
    assert_eq!((h["x-daw"].as_str(), h["authorization"].as_str(), h["x-share-link"].as_str()), (Some("6"), Some("Bearer secret"), Some("abc123")));
    // A share link goes only with calls about a project.
    assert_eq!(log[1].2["h"]["x-share-link"], Value::Null);
}

#[tokio::test]
async fn snapshots_are_loro_bytes() {
    let (url, s) = serve().await;
    let d = loro::LoroDoc::new();
    d.get_map("meta").insert("name", "Song").unwrap();
    d.commit();
    *s.snapshot.lock().unwrap() = d.export(loro::ExportMode::Snapshot).unwrap();
    let got = api(&url).fetch_doc(P, SnapshotDoc::Project).await.unwrap();
    assert!(got.get_map("meta").get("name").is_some());
}

#[tokio::test]
async fn blob_calls_and_the_upload_token_claim() {
    let (url, s) = serve().await;
    let api = api(&url);
    let answers = api.blobs_check(P, &[FileClaim::audio(HASH, 1234)]).await.unwrap();
    assert_eq!(answers["bbbb"], ClaimAnswer::Have);
    assert_eq!(answers["cccc"], ClaimAnswer::Refused { reason: "too_large".into() });
    let ClaimAnswer::Upload { upload, token, part_size, multipart, .. } = &answers[HASH] else { panic!("upload expected") };
    assert_eq!((token.as_str(), *part_size, *multipart), ("tok", 8_388_608, false));

    // The upload's own token completes it with no sign-in.
    let anon = Api::new(&url, Credentials::default());
    assert_eq!(anon.blobs_complete(HASH, upload, Some("bad")).await.unwrap_err().status(), Some(403));
    anon.blobs_complete(HASH, upload, Some(token)).await.unwrap();
    let log = s.log.lock().unwrap();
    assert_eq!(log.last().unwrap().2["body"], json!({ "upload": upload }));
    drop(log);

    let st = api.blob_status(P, &[HASH.into()]).await.unwrap();
    assert_eq!((st[HASH].state.as_str(), st[HASH].rate, st[HASH].frames), ("ready", Some(48000), Some(96000)));
    let tk = api.download_tokens(P, &[HASH.into()]).await.unwrap();
    assert_eq!(tk.tokens[HASH], "dl");
}

#[tokio::test]
async fn reads_retry_5xx_and_writes_do_not() {
    let (url, s) = serve().await;
    let api = api(&url);
    s.fail.store(3, Ordering::SeqCst);
    assert_eq!(api.list_projects(ProjectFilter::Mine).await.unwrap().len(), 1);
    // A write that fails once is not repeated by the client.
    *s.down.lock().unwrap() = true;
    let n = s.log.lock().unwrap().len();
    let e = api.trash_project(P).await.unwrap_err();
    assert_eq!(e.status(), Some(503));
    assert!(e.is_later());
    assert_eq!(s.log.lock().unwrap().len(), n + 1);
}

struct Rotating(AtomicUsize);

#[async_trait]
impl TokenSource for Rotating {
    async fn token(&self) -> Result<String, Error> {
        Ok("old".into())
    }
    async fn refresh(&self) -> Result<Option<String>, Error> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Some("new".into()))
    }
}

#[tokio::test]
async fn a_401_gets_one_fresh_token() {
    let (url, s) = serve().await;
    *s.only_token.lock().unwrap() = Some("new".into());
    let src = Arc::new(Rotating(AtomicUsize::new(0)));
    let api = Api::new(&url, Credentials::with_tokens(src.clone()));
    api.me().await.unwrap();
    assert_eq!(src.0.load(Ordering::SeqCst), 1);
    // A write gets the same single retry through the refresh.
    *s.only_token.lock().unwrap() = Some("never".into());
    assert_eq!(api.trash_project(P).await.unwrap_err().status(), Some(401));
}

#[tokio::test]
async fn a_newer_api_says_so() {
    let (url, s) = serve().await;
    s.newer.store(true, Ordering::SeqCst);
    assert!(matches!(api(&url).me().await, Err(Error::NeedReload)));
}

#[tokio::test]
async fn the_outbox_keeps_calls_until_the_server_is_back() {
    let (url, s) = serve().await;
    let api = api(&url);
    let dir = std::env::temp_dir().join(format!("togeda-sync-outbox-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("outbox.json");
    let _ = std::fs::remove_file(&file);

    let mut ob = Outbox::open(&file).unwrap();
    let v = |name: &str| Outbox::make("version", "POST", &format!("/v1/projects/{P}/versions"), Some(P), Some(json!({ "name": name, "id": format!("id-{name}") })), &format!("Save Version “{name}”"));
    ob.keep(v("A"), Some("u1".into())).unwrap();
    ob.keep(v("B"), Some("u1".into())).unwrap();
    // A call made by someone else stays where it is.
    ob.keep(Outbox::make("trash", "PATCH", &format!("/v1/projects/{P}"), Some(P), Some(json!({ "trashed": true })), "Move to Trash"), Some("u2".into())).unwrap();
    // A call for a bad request is dropped with a sentence.
    ob.keep(Outbox::make("version", "POST", &format!("/v1/projects/{P}/versions"), Some(P), Some(json!({ "name": "" })), "Save Version"), Some("u1".into())).unwrap();

    // The server is down: nothing goes, nothing is lost, and it survives a restart.
    *s.down.lock().unwrap() = true;
    assert!(ob.flush(&api, "u1", &|_| false).await.unwrap().is_empty());
    let mut ob = Outbox::open(&file).unwrap();
    assert_eq!(ob.waiting(None, None).len(), 4);

    *s.down.lock().unwrap() = false;
    // A project only on this computer waits for Share.
    assert!(ob.flush(&api, "u1", &|_| true).await.unwrap().is_empty());
    let sent = ob.flush(&api, "u1", &|_| false).await.unwrap();
    assert_eq!(sent.len(), 3);
    assert!(matches!(&sent[0], Sent::Ok(i) if i.what == "Save Version “A”"));
    assert!(matches!(&sent[1], Sent::Ok(i) if i.what == "Save Version “B”"));
    match &sent[2] {
        Sent::Dropped { message, .. } => assert_eq!(message, "Couldn't save Version: http 400: name required."),
        s => panic!("{s:?}"),
    }
    let left = ob.waiting(None, None);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].kind, "trash");
    // The ids made here went up, so a retry is the same version.
    let log = s.log.lock().unwrap();
    assert!(log.iter().any(|(_, _, b)| b["body"]["id"] == "id-A"));
}

#[tokio::test]
async fn reviews_come_back_with_their_comments_and_a_reply_goes_to_the_reviewer() {
    let (url, s) = serve().await;
    let api = api(&url);
    let reviews = api.reviews(P).await.unwrap();
    assert_eq!(reviews.len(), 1);
    let r = &reviews[0];
    assert_eq!((r.id.as_str(), r.n, r.label.as_deref(), r.version.as_deref()), (R, 2, Some(""), None));
    assert_eq!((r.reviewers[0].id.as_str(), r.reviewers[0].name.as_str()), ("rv1", "Ben"));
    let c = &r.comments[0];
    assert_eq!((c.reviewer.as_deref(), c.at, c.body.as_str(), c.done), (Some("rv1"), Some(12.5), "Too loud here", false));
    assert_eq!(c.spot.as_ref().unwrap()["x"], 0.5);
    assert_eq!((r.comments[1].parent.as_deref(), r.comments[1].author.as_deref(), r.comments[1].done), (Some("c1"), Some("Anna"), true));
    assert_eq!(api.reply_to_review(P, R, "c1", "Lowered it").await.unwrap(), "c3");
    let log = s.log.lock().unwrap();
    let post = log.iter().find(|(m, ..)| m == "POST").unwrap();
    assert_eq!(post.1, format!("/v1/projects/{P}/reviews/{R}/comments"));
    assert_eq!((post.2["body"]["parent"].as_str(), post.2["body"]["body"].as_str()), (Some("c1"), Some("Lowered it")));
    assert_eq!(post.2["h"]["x-daw"], "6");
}

#[tokio::test]
async fn calls_the_old_page_kept_move_into_the_outbox_in_order_and_keep_their_account() {
    let dir = std::env::temp_dir().join(format!("togeda-sync-kept-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let kept = dir.join("Kept");
    std::fs::create_dir_all(&kept).unwrap();
    let put = |id: &str, at: u64, user: Option<&str>, extra: serde_json::Value| {
        let mut v = json!({ "id": id, "at": at, "kind": "version", "method": "POST", "path": format!("/v1/projects/{P}/versions"), "project": P, "body": { "name": id }, "what": format!("Save Version “{id}”"), "waitingSince": 9 });
        if let Some(u) = user {
            v["user"] = json!(u);
        }
        if let Some(o) = extra.as_object() {
            for (k, x) in o {
                v[k] = x.clone();
            }
        }
        std::fs::write(
            kept.join(format!("outbox%3A{id}.json")),
            serde_json::to_vec(&v).unwrap(),
        )
        .unwrap();
    };
    put("late", 30, Some("u1"), json!({}));
    put("early", 10, None, json!({}));
    put(
        "preset",
        20,
        Some("u1"),
        json!({ "kind": "preset", "bytes": { "$bytes": "AA==" } }),
    );
    std::fs::write(kept.join("something-else.json"), b"{}").unwrap();

    let mut ob = Outbox::open(dir.join("outbox.json")).unwrap();
    assert_eq!(ob.import_kept(&kept).unwrap(), 3);
    let w = ob.waiting(None, None);
    assert_eq!(
        w.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        vec!["early", "preset", "late"]
    );
    assert_eq!(
        (
            w[0].user.as_deref(),
            w[2].user.as_deref(),
            w[2].waiting_since
        ),
        (None, Some("u1"), Some(9))
    );
    // A preset's settings come in with their bytes.
    assert_eq!(w[1].bytes, Some(vec![0]));
    // The calls' files went (other files stay), and a second import finds nothing.
    assert!(
        !kept.join("outbox%3Alate.json").exists()
            && !kept.join("outbox%3Apreset.json").exists()
            && kept.join("something-else.json").exists()
    );
    assert_eq!(ob.import_kept(&kept).unwrap(), 0);
    // It survives a restart.
    assert_eq!(
        Outbox::open(dir.join("outbox.json"))
            .unwrap()
            .waiting(None, None)
            .len(),
        3
    );
}
