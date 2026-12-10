//! The docs routes against a real Postgres (CI's services job has one; skipped
//! without DATABASE_URL), with dev sign-in (`X-Dev-User`) and a bucket in memory.

use super::*;
use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use loro::LoroMap;
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../db/migrations");

async fn setup(pack_rows: i64) -> Option<(axum::Router, PgPool, common::store::Store)> {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set: skipping docs tests");
        return None;
    };
    // Tests run in parallel; one at a time creates the schema and migrates.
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
        .max_connections(10)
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
    let store = common::store::Store::memory();
    let state = AppState {
        db: Some(db.clone()),
        auth: Arc::new(common::auth::Auth::Dev),
        media_secret: None,
        store: Some(store.clone()),
        gate: Arc::new(crate::waitlist::Gate::from_env(true)),
        docs: Arc::new(Docs::new(pack_rows)),
    };
    Some((crate::app(state), db, store))
}

async fn new_project(db: &PgPool) -> String {
    sqlx::query_scalar("select gen_random_uuid()::text")
        .fetch_one(db)
        .await
        .unwrap()
}

/// One call as dev user `who`: status and body.
async fn call(
    app: &axum::Router,
    who: &str,
    method: &str,
    uri: &str,
    body: Vec<u8>,
) -> (StatusCode, Vec<u8>, HeaderMap) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-dev-user", who)
        .body(Body::from(body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let (parts, body) = res.into_parts();
    (
        parts.status,
        body.collect().await.unwrap().to_bytes().to_vec(),
        parts.headers,
    )
}

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or(Value::Null)
}

async fn push_as(
    app: &axum::Router,
    who: &str,
    project: &str,
    doc: &str,
    bytes: Vec<u8>,
) -> (StatusCode, Value) {
    let (s, b, _) = call(
        app,
        who,
        "POST",
        &format!("/v1/projects/{project}/docs/{doc}/updates"),
        bytes,
    )
    .await;
    (s, json_of(&b))
}

/// The rows after `after`, imported into `into`; returns the new seq.
async fn pull_into(
    app: &axum::Router,
    who: &str,
    project: &str,
    doc: &str,
    after: i64,
    into: &LoroDoc,
) -> i64 {
    let (s, b, _) = call(
        app,
        who,
        "GET",
        &format!("/v1/projects/{project}/docs/{doc}/updates?after={after}"),
        vec![],
    )
    .await;
    if s == StatusCode::NOT_MODIFIED {
        return after;
    }
    assert_eq!(s, StatusCode::OK);
    let v = json_of(&b);
    assert!(v.get("reset").is_none(), "{v}");
    for r in v["rows"].as_array().unwrap() {
        into.import(
            &base64::engine::general_purpose::STANDARD
                .decode(r.as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
    }
    v["seq"].as_i64().unwrap()
}

fn add_clip(doc: &LoroDoc, id: &str) -> Vec<u8> {
    let from = doc.oplog_vv();
    doc.get_map("clips").insert(id, 1).unwrap();
    doc.commit();
    doc.export(ExportMode::updates(&from)).unwrap()
}

async fn set_role(db: &PgPool, project: &str, name: &str, role: &str) {
    sqlx::query("update members set role = $3::role where project = $1::uuid and \"user\" = md5('dev:' || $2)::uuid")
        .bind(project)
        .bind(name)
        .bind(role)
        .execute(db)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_owner_sends_the_project_and_others_read_it() {
    let Some((app, db, _)) = setup(1000).await else {
        return;
    };
    let project = new_project(&db).await;
    // Dev sign-in: the first to open a project owns it, the next ones join it.
    let anna = LoroDoc::new();
    anna.set_peer_id(7001).unwrap();
    let (s, v) = push_as(&app, "anna", &project, "project", add_clip(&anna, "c1")).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["seq"], 1);
    let (s, v) = push_as(&app, "anna", &project, "project", add_clip(&anna, "c2")).await;
    assert_eq!((s, v["seq"].as_i64()), (StatusCode::OK, Some(2)));
    // A resend is answered with nothing written.
    let again = anna.export(ExportMode::all_updates()).unwrap();
    let (s, v) = push_as(&app, "anna", &project, "project", again).await;
    assert_eq!((s, v["seq"].as_i64()), (StatusCode::OK, Some(2)));
    assert_eq!(
        hex::decode(v["vv"].as_str().unwrap()).unwrap(),
        anna.oplog_vv().encode()
    );

    // Ben reads it, but may not change it (and after a role change neither).
    let ben = LoroDoc::new();
    ben.set_peer_id(7002).unwrap();
    assert_eq!(
        pull_into(&app, "ben", &project, "project", 0, &ben).await,
        2
    );
    assert_eq!(ben.get_map("clips").len(), 2);
    assert_eq!(
        pull_into(&app, "ben", &project, "project", 2, &ben).await,
        2,
        "304 when nothing is new"
    );
    let (s, _) = push_as(&app, "ben", &project, "project", add_clip(&ben, "b1")).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    set_role(&db, &project, "ben", "commenter").await;
    let (s, _) = push_as(&app, "ben", &project, "project", add_clip(&ben, "b2")).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // An update that starts past what the server has: 409 with the server's vv.
    let from = anna.oplog_vv();
    add_clip(&anna, "c3");
    let from3 = anna.oplog_vv();
    add_clip(&anna, "c4");
    let gap = anna.export(ExportMode::updates(&from3)).unwrap();
    let (s, v) = push_as(&app, "anna", &project, "project", gap).await;
    assert_eq!(
        (s, v["error"].as_str()),
        (StatusCode::CONFLICT, Some("missing"))
    );
    let server = VersionVector::decode(&hex::decode(v["vv"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(server, from);
    let (s, v) = push_as(
        &app,
        "anna",
        &project,
        "project",
        anna.export(ExportMode::updates(&server)).unwrap(),
    )
    .await;
    assert_eq!((s, v["seq"].as_i64()), (StatusCode::OK, Some(3)));

    // A peer that is Anna's can't be sent by someone else; her own new peer is fine.
    let (s, _) = push_as(&app, "anna", &project, "comments", {
        let c = LoroDoc::new();
        c.set_peer_id(7002).unwrap();
        let m = c
            .get_map("comments")
            .insert_container("x", LoroMap::new())
            .unwrap();
        m.insert("author", "md5").unwrap();
        c.commit();
        c.export(ExportMode::all_updates()).unwrap()
    })
    .await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "comment rules: the author must be the sender"
    );

    // The snapshot names its seq; `?vv=` gives what a doc lacks, and the server's vv.
    let (s, _, h) = call(
        &app,
        "ben",
        "GET",
        &format!("/v1/projects/{project}/snapshot"),
        vec![],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get("x-seq").unwrap(), "3");
    let (s, b, _) = call(
        &app,
        "ben",
        "GET",
        &format!(
            "/v1/projects/{project}/docs/project/updates?vv={}",
            hex::encode(ben.oplog_vv().encode())
        ),
        vec![],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let v = json_of(&b);
    assert_eq!(v["seq"], 3);
    for r in v["rows"].as_array().unwrap() {
        ben.import(
            &base64::engine::general_purpose::STANDARD
                .decode(r.as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
    }
    assert_eq!(ben.get_map("clips").len(), 6, "c1-c4 and Ben's own b1, b2");
    let edited: bool = sqlx::query_scalar(
        "select edited_at > now() - interval '1 minute' from projects where id = $1::uuid",
    )
    .bind(&project)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(edited);
}

#[tokio::test]
async fn commenters_comment_by_the_rules_and_review_only_projects_stay_shut() {
    let Some((app, db, _)) = setup(1000).await else {
        return;
    };
    let project = new_project(&db).await;
    let (s, _) = push_as(
        &app,
        "anna",
        &project,
        "project",
        add_clip(&LoroDoc::new(), "c1"),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let ben_id: String = sqlx::query_scalar("select md5('dev:ben')::uuid::text")
        .fetch_one(&db)
        .await
        .unwrap();
    // Ben joins (dev sign-in), as a commenter.
    let (s, _, _) = call(
        &app,
        "ben",
        "GET",
        &format!("/v1/projects/{project}/docs/comments/updates?after=0"),
        vec![],
    )
    .await;
    assert!(s.is_success() || s == StatusCode::NOT_MODIFIED, "{s}");
    set_role(&db, &project, "ben", "commenter").await;
    let c = LoroDoc::new();
    c.set_peer_id(7101).unwrap();
    let m = c
        .get_map("comments")
        .insert_container("c1", LoroMap::new())
        .unwrap();
    m.insert("author", ben_id.as_str()).unwrap();
    m.insert("body", "Too loud").unwrap();
    c.commit();
    let (s, v) = push_as(
        &app,
        "ben",
        &project,
        "comments",
        c.export(ExportMode::all_updates()).unwrap(),
    )
    .await;
    assert_eq!((s, v["seq"].as_i64()), (StatusCode::OK, Some(1)), "{v}");
    // Anna sees it.
    let a = LoroDoc::new();
    assert_eq!(
        pull_into(&app, "anna", &project, "comments", 0, &a).await,
        1
    );
    assert_eq!(a.get_map("comments").len(), 1);
    // A viewer can't.
    set_role(&db, &project, "ben", "viewer").await;
    let from = c.oplog_vv();
    c.get_map("comments")
        .get("c1")
        .unwrap()
        .into_container()
        .unwrap()
        .into_map()
        .unwrap()
        .insert("body", "Louder")
        .unwrap();
    c.commit();
    let (s, _) = push_as(
        &app,
        "ben",
        &project,
        "comments",
        c.export(ExportMode::updates(&from)).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // A project that sent reviews from the Mac only: nothing in or out.
    sqlx::query("update projects set review_only = true where id = $1::uuid")
        .bind(&project)
        .execute(&db)
        .await
        .unwrap();
    let (s, _) = push_as(
        &app,
        "anna",
        &project,
        "project",
        add_clip(&LoroDoc::new(), "x"),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _, _) = call(
        &app,
        "anna",
        "GET",
        &format!("/v1/projects/{project}/docs/project/updates?after=0"),
        vec![],
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn history_is_packed_versions_find_their_place_and_readers_reset() {
    let Some((app, db, store)) = setup(20).await else {
        return;
    };
    let project = new_project(&db).await;
    let anna = LoroDoc::new();
    anna.set_peer_id(7201).unwrap();
    for i in 0..5 {
        let (s, _) = push_as(
            &app,
            "anna",
            &project,
            "project",
            add_clip(&anna, &format!("c{i}")),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
    }
    // A named version is the project as it is: five clips, with its vv.
    let req = Request::builder()
        .method("POST")
        .uri(format!("/v1/projects/{project}/versions"))
        .header("x-dev-user", "anna")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"name":"Five clips"}"#))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let s = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    let named = json_of(&b)["id"].as_str().unwrap().to_string();
    let vv: Option<Vec<u8>> = sqlx::query_scalar("select vv from versions where id = $1::uuid")
        .bind(&named)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(vv, Some(anna.oplog_vv().encode()));
    for i in 5..30 {
        let (s, _) = push_as(
            &app,
            "anna",
            &project,
            "project",
            add_clip(&anna, &format!("c{i}")),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
    }
    // Past 20 unpacked rows a pack starts on its own task.
    let mut seqs: Vec<i64> = vec![];
    for _ in 0..100 {
        seqs = sqlx::query_scalar(
            "select seq from snapshots where project = $1::uuid and doc = 'project' order by seq",
        )
        .bind(&project)
        .fetch_all(&db)
        .await
        .unwrap();
        if !seqs.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // (The pack may catch a row or two written while it opened the history.)
    assert!(seqs.len() == 1 && seqs[0] >= 20, "{seqs:?}");
    let first = seqs[0];
    // Pack again by hand: two generations, rows up to the older one trimmed.
    for i in 30..35 {
        push_as(
            &app,
            "anna",
            &project,
            "project",
            add_clip(&anna, &format!("c{i}")),
        )
        .await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        common::history::pack(&db, &store, &project, "project")
            .await
            .unwrap(),
        Some(35)
    );
    let left: (i64, i64) =
        sqlx::query_as("select min(seq), max(seq) from update_log where project = $1::uuid")
            .bind(&project)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(left, (first + 1, 35));
    // A reader from before the trim is told to reset; asking by vv brings everything.
    let (s, b, _) = call(
        &app,
        "ben",
        "GET",
        &format!("/v1/projects/{project}/docs/project/updates?after=3"),
        vec![],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(json_of(&b)["reset"], true);
    let ben = LoroDoc::new();
    let (_, b, _) = call(
        &app,
        "ben",
        "GET",
        &format!(
            "/v1/projects/{project}/docs/project/updates?vv={}",
            hex::encode(ben.oplog_vv().encode())
        ),
        vec![],
    )
    .await;
    let v = json_of(&b);
    for r in v["rows"].as_array().unwrap() {
        ben.import(
            &base64::engine::general_purpose::STANDARD
                .decode(r.as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
    }
    assert_eq!(
        (v["seq"].as_i64(), ben.get_map("clips").len()),
        (Some(35), 35)
    );
    // Later pushes go on from the packed seq.
    let (s, v) = push_as(&app, "anna", &project, "project", add_clip(&anna, "after")).await;
    assert_eq!((s, v["seq"].as_i64()), (StatusCode::OK, Some(36)));
}

fn add_comment(doc: &LoroDoc, id: &str, author: &str) -> Vec<u8> {
    let from = doc.oplog_vv();
    let m = doc
        .get_map("comments")
        .insert_container(id, LoroMap::new())
        .unwrap();
    m.insert("author", author).unwrap();
    doc.commit();
    doc.export(ExportMode::updates(&from)).unwrap()
}

#[tokio::test]
async fn a_comment_built_on_ops_the_server_lacks_is_missing_and_not_stored() {
    let Some((app, db, _)) = setup(1000).await else {
        return;
    };
    let project = new_project(&db).await;
    let anna: String = sqlx::query_scalar("select md5('dev:anna')::uuid::text")
        .fetch_one(&db)
        .await
        .unwrap();
    let d = LoroDoc::new();
    d.set_peer_id(7201).unwrap();
    let (s, v) = push_as(
        &app,
        "anna",
        &project,
        "comments",
        add_comment(&d, "c1", &anna),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let server = v["vv"].clone();
    // A comment the server never gets, then another peer's on top of it, sent twice.
    add_comment(&d, "hidden", &anna);
    d.set_peer_id(7202).unwrap();
    let late = add_comment(&d, "late", &anna);
    for _ in 0..2 {
        let (s, v) = push_as(&app, "anna", &project, "comments", late.clone()).await;
        assert_eq!(
            (s, v["error"].as_str()),
            (StatusCode::CONFLICT, Some("missing"))
        );
        assert_eq!(v["vv"], server, "missing names where the server stands");
    }
    let rows: i64 = sqlx::query_scalar("select count(*) from update_log where project = $1::uuid")
        .bind(&project)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn the_owners_save_goes_up_one_peer_at_a_time_in_any_order() {
    let Some((app, db, _)) = setup(1000).await else {
        return;
    };
    let project = new_project(&db).await;
    let d = LoroDoc::new();
    d.set_peer_id(7302).unwrap();
    let first = add_clip(&d, "first");
    d.set_peer_id(7301).unwrap();
    let second = add_clip(&d, "second");
    // pieces() sends by peer id: the later peer's piece goes first.
    for piece in [second, first] {
        let (s, v) = push_as(&app, "anna", &project, "project", piece).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let a = LoroDoc::new();
    pull_into(&app, "anna", &project, "project", 0, &a).await;
    assert_eq!(a.get_map("clips").len(), 2);
}

#[tokio::test]
async fn completing_a_failed_upload_is_not_answered_as_verifying() {
    let Some((app, db, _)) = setup(1000).await else {
        return;
    };
    let project = new_project(&db).await;
    let (s, _) = push_as(
        &app,
        "anna",
        &project,
        "project",
        add_clip(&LoroDoc::new(), "c1"),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Stop Sharing left it failed.
    let (upload, user): (String, String) = sqlx::query_as(
        "with b as (insert into blobs (hash, size) values (sha256(gen_random_uuid()::text::bytea), 10) returning hash)
         insert into uploads (hash, project, \"user\", size, state)
         select hash, $1::uuid, md5('dev:anna')::uuid, 10, 'failed' from b
         returning id::text, \"user\"::text",
    )
    .bind(&project)
    .fetch_one(&db)
    .await
    .unwrap();
    let err = crate::blobs::finish_upload(&db, &upload, &user)
        .await
        .unwrap_err();
    assert_eq!(err.0, StatusCode::NOT_FOUND);
}
