//! Opus proxies only for shared projects (db/migrations/0017), against a real
//! Postgres, a fake edge that serves bytes and records what is stored, and a
//! fake daw-media that logs its outputs. Runs when DATABASE_URL is set.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Path as UrlPath, RawQuery, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::routing::{any, get};
use axum::Router;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

use super::*;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../db/migrations");
const SECRET: &str = "proxy-test";
/// The tests share the job queues (each run claims the oldest job, and setup
/// empties them), so they run one at a time.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Default)]
struct Edge {
    /// Staged uploads by id, and stored originals by hash.
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    /// Derived files stored: "<hash>/<name>".
    stored: Arc<Mutex<Vec<String>>>,
    /// Bytes written over a staged upload just before it's promoted, as
    /// someone holding its upload token could try.
    swap: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

/// The fake edge's ETag for some bytes (R2's is an MD5).
fn etag(bytes: &[u8]) -> String {
    hex::encode(&Sha256::digest(bytes)[..16])
}

async fn internal(
    State(e): State<Edge>,
    method: Method,
    UrlPath(path): UrlPath<String>,
    RawQuery(query): RawQuery,
    body: Bytes,
) -> (StatusCode, [(&'static str, String); 1], Vec<u8>) {
    let parts: Vec<&str> = path.split('/').collect();
    let none = [("x-none", String::new())];
    match (method.as_str(), parts.as_slice()) {
        ("GET", ["staging", id]) => match e.files.lock().unwrap().get(*id) {
            Some(b) => (StatusCode::OK, [("etag", etag(b))], b.clone()),
            None => (StatusCode::NOT_FOUND, none, vec![]),
        },
        ("POST", ["promote", id, hash]) => {
            let mut files = e.files.lock().unwrap();
            if let Some(b) = e.swap.lock().unwrap().remove(*id) {
                files.insert(id.to_string(), b);
            }
            let bytes = files.get(*id).cloned().unwrap_or_default();
            let want = query.unwrap_or_default();
            if want.strip_prefix("etag=") != Some(etag(&bytes).as_str()) {
                return (StatusCode::PRECONDITION_FAILED, none, vec![]);
            }
            files.insert(hash.to_string(), bytes);
            (StatusCode::OK, none, vec![])
        }
        ("PUT", ["derived", hash, name]) => {
            assert!(!body.is_empty());
            e.stored.lock().unwrap().push(format!("{hash}/{name}"));
            (StatusCode::OK, none, vec![])
        }
        ("DELETE", ["staging", _]) => (StatusCode::OK, none, vec![]),
        _ => (StatusCode::NOT_FOUND, none, vec![]),
    }
}

/// A browser-style download: only with a good token for that hash.
async fn original(
    State(e): State<Edge>,
    UrlPath(hash): UrlPath<String>,
    headers: HeaderMap,
) -> (StatusCode, Vec<u8>) {
    let token = headers
        .get("X-Media-Token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let (expiry, _) = token.split_once('.').unwrap_or(("0", ""));
    let want = common::tokens::download(SECRET, &hash, expiry.parse().unwrap_or(0));
    if token != want {
        return (StatusCode::FORBIDDEN, vec![]);
    }
    match e.files.lock().unwrap().get(&hash) {
        Some(b) => (StatusCode::OK, b.clone()),
        None => (StatusCode::NOT_FOUND, vec![]),
    }
}

struct Setup {
    jobs: Jobs,
    edge: Edge,
    /// The fake daw-media's log: one line of "<peaks-out> <proxy-out>" per run.
    log: PathBuf,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

async fn setup() -> Option<Setup> {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set: skipping proxy tests");
        return None;
    };
    let serial = SERIAL.lock().await;
    let raw = PgPool::connect(&url).await.unwrap();
    sqlx::query("select pg_advisory_lock(4242)")
        .execute(&raw)
        .await
        .unwrap();
    sqlx::query("create schema if not exists daw")
        .execute(&raw)
        .await
        .unwrap();
    let db = PgPoolOptions::new()
        .max_connections(4)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("set search_path = daw")
                    .execute(&mut *conn)
                    .await?;
                Ok(())
            })
        })
        .connect(&url)
        .await
        .unwrap();
    MIGRATOR.run(&db).await.unwrap();
    sqlx::query("select pg_advisory_unlock(4242)")
        .execute(&raw)
        .await
        .unwrap();
    // The queues are claimed oldest first: start from empty ones (a test database).
    sqlx::query("delete from media_jobs")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("delete from proxy_jobs")
        .execute(&db)
        .await
        .unwrap();

    let edge = Edge::default();
    let app = Router::new()
        .route("/internal/{*path}", any(internal))
        .route("/{hash}", get(original))
        .with_state(edge.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let edge_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let dir = std::env::temp_dir().join(format!("proxy-test-{}", uuid(&db).await));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("derive.log");
    let tool = dir.join("daw-media");
    std::fs::write(
        &tool,
        format!(
            "#!/bin/sh\nif [ \"$1\" = check-proxy ]; then [ \"$(head -c 4 \"$2\")\" = OPX1 ] && exit 0; echo '{{\"error\":\"no\"}}'; exit 2; fi\necho \"$3 $4\" >> '{}'\n[ \"$3\" = - ] || printf peaks > \"$3\"\n[ \"$4\" = - ] || printf opus > \"$4\"\necho '{{\"format\":\"wav\",\"rate\":48000,\"channels\":2,\"frames\":48000}}'\n",
            log.display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();

    let jobs = Jobs {
        db,
        http: reqwest::Client::new(),
        edge: edge_url,
        key: common::tokens::internal_key(SECRET),
        secret: SECRET.into(),
        tool: tool.display().to_string(),
        tmp: dir.join("tmp"),
    };
    Some(Setup {
        jobs,
        edge,
        log,
        _serial: serial,
    })
}

async fn uuid(db: &PgPool) -> String {
    sqlx::query_scalar("select gen_random_uuid()::text")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn user(db: &PgPool) -> String {
    let id = uuid(db).await;
    sqlx::query("insert into users (id, email) values ($1::uuid, $1 || '@test')")
        .bind(&id)
        .execute(db)
        .await
        .unwrap();
    id
}

async fn project(db: &PgPool, owner: &str) -> String {
    let id: String = sqlx::query_scalar(
        "insert into projects (owner, name) values ($1::uuid, 'p') returning id::text",
    )
    .bind(owner)
    .fetch_one(db)
    .await
    .unwrap();
    sqlx::query(
        "insert into members (project, \"user\", role) values ($1::uuid, $2::uuid, 'owner')",
    )
    .bind(&id)
    .bind(owner)
    .execute(db)
    .await
    .unwrap();
    id
}

/// Stages `bytes` as an upload of `user` into `project` and queues its job,
/// as the api does on /complete. Returns the hash.
async fn upload(s: &Setup, project: &str, user: &str, bytes: &[u8]) -> String {
    upload_id(s, project, user, bytes).await.0
}

/// As `upload`, also answering the upload's id.
async fn upload_id(s: &Setup, project: &str, user: &str, bytes: &[u8]) -> (String, String) {
    let db = &s.jobs.db;
    let hash = hex::encode(Sha256::digest(bytes));
    sqlx::query(
        "insert into blobs (hash, size) values (decode($1, 'hex'), $2) on conflict do nothing",
    )
    .bind(&hash)
    .bind(bytes.len() as i64)
    .execute(db)
    .await
    .unwrap();
    sqlx::query("insert into blob_refs (project, hash) values ($1::uuid, decode($2, 'hex')) on conflict do nothing")
        .bind(project)
        .bind(&hash)
        .execute(db)
        .await
        .unwrap();
    let id: String = sqlx::query_scalar(
        "insert into uploads (hash, project, \"user\", size, state)
         values (decode($1, 'hex'), $2::uuid, $3::uuid, $4, 'complete') returning id::text",
    )
    .bind(&hash)
    .bind(project)
    .bind(user)
    .bind(bytes.len() as i64)
    .fetch_one(db)
    .await
    .unwrap();
    sqlx::query("insert into media_jobs (upload) values ($1::uuid)")
        .bind(&id)
        .execute(db)
        .await
        .unwrap();
    s.edge
        .files
        .lock()
        .unwrap()
        .insert(id.clone(), bytes.to_vec());
    (hash, id)
}

/// Runs every queued upload job, then every proxy job, as the worker does.
async fn drain(s: &Setup) {
    while let Some(job) = s.jobs.claim().await.unwrap() {
        let outcome = s.jobs.run(&job).await;
        s.jobs.finish(&job, outcome).await.unwrap();
    }
    while let Some(job) = s.jobs.claim_proxy().await.unwrap() {
        let result = s.jobs.make_proxy(&job).await;
        s.jobs.finish_proxy(&job, result).await.unwrap();
    }
}

async fn proxy_flag(db: &PgPool, hash: &str) -> bool {
    sqlx::query_scalar("select proxy from blobs where hash = decode($1, 'hex')")
        .bind(hash)
        .fetch_one(db)
        .await
        .unwrap()
}

fn stored(s: &Setup, hash: &str) -> Vec<String> {
    let mut names: Vec<String> = s
        .edge
        .stored
        .lock()
        .unwrap()
        .iter()
        .filter_map(|p| p.strip_prefix(&format!("{hash}/")).map(String::from))
        .collect();
    names.sort();
    names
}

/// The fake daw-media's runs: (made peaks, made proxy) each.
fn derives(s: &Setup) -> Vec<(bool, bool)> {
    std::fs::read_to_string(&s.log)
        .unwrap_or_default()
        .lines()
        .map(|l| {
            let (p, x) = l.split_once(' ').unwrap();
            (p != "-", x != "-")
        })
        .collect()
}

async fn add_member(db: &PgPool, project: &str, user: &str) {
    sqlx::query(
        "insert into members (project, \"user\", role) values ($1::uuid, $2::uuid, 'editor')",
    )
    .bind(project)
    .bind(user)
    .execute(db)
    .await
    .unwrap();
    sqlx::query("select queue_proxies($1::uuid)")
        .bind(project)
        .execute(db)
        .await
        .unwrap();
}

#[tokio::test]
async fn proxies_only_once_a_project_is_shared() {
    let Some(s) = setup().await else {
        return;
    };
    let db = s.jobs.db.clone();
    let (anna, ben) = (user(&db).await, user(&db).await);
    let song = project(&db, &anna).await;
    // New bytes each run: files the database has seen are already verified.
    let run = uuid(&db).await;
    let bytes = |what: &str| format!("{what} {run}").into_bytes();

    // 1. Anna alone: her upload gets peaks, no proxy, and nothing queued.
    let a = upload(&s, &song, &anna, &bytes("solo take")).await;
    drain(&s).await;
    assert_eq!(derives(&s), [(true, false)], "derived peaks only");
    assert_eq!(stored(&s, &a), ["peaks-v1"]);
    assert!(!proxy_flag(&db, &a).await);
    sqlx::query("select queue_proxies($1::uuid)")
        .bind(&song)
        .execute(&db)
        .await
        .unwrap();
    let queued: i64 = sqlx::query_scalar("select count(*) from proxy_jobs")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(queued, 0, "a solo project queues no proxies");

    // 2. Ben joins: the file gets its proxy from the stored original.
    add_member(&db, &song, &ben).await;
    let queued: i64 = sqlx::query_scalar("select count(*) from proxy_jobs")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(queued, 1, "sharing queues the proxy");
    drain(&s).await;
    assert_eq!(derives(&s)[1..], [(false, true)], "proxy only, peaks kept");
    assert_eq!(stored(&s, &a), ["opus-v1", "peaks-v1"]);
    assert!(proxy_flag(&db, &a).await);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from proxy_jobs")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );

    // 3. The project is shared now: a new upload gets peaks and proxy at once.
    let b = upload(&s, &song, &ben, &bytes("shared take")).await;
    drain(&s).await;
    assert_eq!(derives(&s)[2..], [(true, true)]);
    assert_eq!(stored(&s, &b), ["opus-v1", "peaks-v1"]);
    assert!(proxy_flag(&db, &b).await);

    // 4. Per file: bytes verified for a solo project, then added to a shared
    //    one (no second derive), get their proxy then.
    let solo = project(&db, &anna).await;
    let c = upload(&s, &solo, &anna, &bytes("same bytes twice")).await;
    drain(&s).await;
    assert!(!proxy_flag(&db, &c).await);
    upload(&s, &song, &anna, &bytes("same bytes twice")).await;
    drain(&s).await;
    assert_eq!(derives(&s)[3..], [(true, false), (false, true)]);
    assert_eq!(stored(&s, &c), ["opus-v1", "peaks-v1"]);
    assert!(proxy_flag(&db, &c).await);

    // 5. A share link that's on counts too; one that's off doesn't.
    let linked = project(&db, &anna).await;
    let d = upload(&s, &linked, &anna, &bytes("link take")).await;
    drain(&s).await;
    sqlx::query("insert into share_links (project, mode, token_hash) values ($1::uuid, 'off', '')")
        .bind(&linked)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("select queue_proxies($1::uuid)")
        .bind(&linked)
        .execute(&db)
        .await
        .unwrap();
    drain(&s).await;
    assert!(
        !proxy_flag(&db, &d).await,
        "a link that's off shares nothing"
    );
    sqlx::query("update share_links set mode = 'view' where project = $1::uuid")
        .bind(&linked)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("select queue_proxies($1::uuid)")
        .bind(&linked)
        .execute(&db)
        .await
        .unwrap();
    drain(&s).await;
    assert!(proxy_flag(&db, &d).await, "a view link shares");

    let _ = std::fs::remove_dir_all(s.log.parent().unwrap());
}

#[tokio::test]
async fn bytes_written_after_the_check_never_reach_the_content_key() {
    let Some(s) = setup().await else {
        return;
    };
    let db = s.jobs.db.clone();
    let anna = user(&db).await;
    let song = project(&db, &anna).await;
    let run = uuid(&db).await;
    let good = format!("the real take {run}").into_bytes();
    let (hash, id) = upload_id(&s, &song, &anna, &good).await;
    // Hashed as the real take, then other bytes land before the copy.
    s.edge
        .swap
        .lock()
        .unwrap()
        .insert(id, format!("someone else's bytes {run}").into_bytes());
    drain(&s).await;
    assert!(
        !s.edge.files.lock().unwrap().contains_key(&hash),
        "nothing copied to the content key"
    );
    let state: String =
        sqlx::query_scalar("select state::text from blobs where hash = decode($1, 'hex')")
            .bind(&hash)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(state, "failed");
    let _ = std::fs::remove_dir_all(s.log.parent().unwrap());
}

#[tokio::test]
async fn a_claim_as_another_kind_does_not_keep_a_file_out() {
    let Some(s) = setup().await else {
        return;
    };
    let db = s.jobs.db.clone();
    let (anna, eve) = (user(&db).await, user(&db).await);
    let (song, other) = (project(&db, &anna).await, project(&db, &eve).await);
    let run = uuid(&db).await;
    let take = format!("RIFF a take {run}").into_bytes();
    let hash = hex::encode(Sha256::digest(&take));
    let state = |db: PgPool, hash: String| async move {
        sqlx::query_as::<_, (String, String)>(
            "select state::text, kind from blobs where hash = decode($1, 'hex')",
        )
        .bind(&hash)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    // Eve knows the hash and claims it first as a voice note, then sends the
    // bytes as one: they aren't a recording, so her upload fails, nothing more.
    sqlx::query("insert into blobs (hash, size, kind) values (decode($1, 'hex'), $2, 'voice')")
        .bind(&hash)
        .bind(take.len() as i64)
        .execute(&db)
        .await
        .unwrap();
    let (_, eves) = upload_id(&s, &other, &eve, &take).await;
    sqlx::query("update uploads set kind = 'voice' where id = $1::uuid")
        .bind(&eves)
        .execute(&db)
        .await
        .unwrap();
    drain(&s).await;
    assert_eq!(
        state(db.clone(), hash.clone()).await.0,
        "failed",
        "not invalid for everyone"
    );

    // Anna's upload of the same file as audio checks out and sets the kind.
    let (_, annas) = upload_id(&s, &song, &anna, &take).await;
    sqlx::query("update uploads set kind = 'audio' where id = $1::uuid")
        .bind(&annas)
        .execute(&db)
        .await
        .unwrap();
    drain(&s).await;
    assert_eq!(
        state(db.clone(), hash.clone()).await,
        ("ready".into(), "audio".into())
    );
    let _ = std::fs::remove_dir_all(s.log.parent().unwrap());
}

#[tokio::test]
async fn a_quick_copy_plays_for_its_original_in_its_project_only() {
    // Cloud upload pick 5: a Mac's quick copy is a blob of its own (kind
    // proxy), checked, with no peaks or proxy of its own, and kept for its
    // original in that project only.
    let Some(s) = setup().await else {
        return;
    };
    let db = s.jobs.db.clone();
    let anna = user(&db).await;
    let song = project(&db, &anna).await;
    let run = uuid(&db).await;
    let original = hex::encode(Sha256::digest(format!("RIFF the take {run}")));
    let quick = format!("OPX1 a quick copy {run}").into_bytes();
    let junk = format!("not opus {run}").into_bytes();
    for (bytes, of) in [(&quick, &original), (&junk, &original)] {
        let (_, id) = upload_id(&s, &song, &anna, bytes).await;
        sqlx::query(
            "update uploads set kind = 'proxy', quick_of = decode($2, 'hex') where id = $1::uuid",
        )
        .bind(&id)
        .bind(of)
        .execute(&db)
        .await
        .unwrap();
    }
    let runs = derives(&s).len();
    drain(&s).await;
    let q = hex::encode(Sha256::digest(&quick));
    let (state, kind): (String, String) =
        sqlx::query_as("select state::text, kind from blobs where hash = decode($1, 'hex')")
            .bind(&q)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!((state.as_str(), kind.as_str()), ("ready", "proxy"));
    assert_eq!(
        derives(&s).len(),
        runs,
        "no peaks or proxy for a quick copy"
    );
    assert!(stored(&s, &q).is_empty());
    let kept: Option<String> = sqlx::query_scalar(
        "select encode(proxy, 'hex') from client_proxies where project = $1::uuid and hash = decode($2, 'hex')",
    )
    .bind(&song)
    .bind(&original)
    .fetch_optional(&db)
    .await
    .unwrap();
    assert_eq!(
        kept.as_deref(),
        Some(q.as_str()),
        "kept for its original here"
    );
    let bad: String =
        sqlx::query_scalar("select state::text from blobs where hash = decode($1, 'hex')")
            .bind(hex::encode(Sha256::digest(&junk)))
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        bad, "failed",
        "bytes that aren't a quick copy are turned away"
    );
    let _ = std::fs::remove_dir_all(s.log.parent().unwrap());
}
