//! Cleanup against a real Postgres and a fake edge that records deletes.
//! Runs when DATABASE_URL is set (CI's services job has one).

use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::routing::delete;
use axum::{Json, Router};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

use super::*;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../db/migrations");

type Deleted = Arc<Mutex<Vec<String>>>;

async fn setup() -> Option<(Jobs, Deleted)> {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set: skipping cleanup tests");
        return None;
    };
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

    let deleted = Deleted::default();
    let app = Router::new()
        .route(
            "/internal/{*path}",
            delete(
                |State(d): State<Deleted>, Path(path): Path<String>| async move {
                    d.lock().unwrap().push(path);
                    Json(serde_json::json!({ "more": false }))
                },
            ),
        )
        .with_state(deleted.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let edge = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let jobs = Jobs {
        db,
        http: reqwest::Client::new(),
        edge,
        key: "test".into(),
        secret: "test".into(),
        tool: String::new(),
        tmp: std::env::temp_dir(),
    };
    Some((jobs, deleted))
}

async fn uuid(db: &PgPool) -> String {
    sqlx::query_scalar("select gen_random_uuid()::text")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn project(db: &PgPool, owner: &str, trashed_days: Option<i32>) -> String {
    sqlx::query_scalar(
        "insert into projects (owner, name, trashed_at)
         values ($1::uuid, 'p', now() - make_interval(days => $2)) returning id::text",
    )
    .bind(owner)
    .bind(trashed_days)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn blob(db: &PgPool, projects: &[&str]) -> String {
    let hash: String =
        sqlx::query_scalar("select encode(sha256(gen_random_uuid()::text::bytea), 'hex')")
            .fetch_one(db)
            .await
            .unwrap();
    sqlx::query("insert into blobs (hash, size, state) values (decode($1, 'hex'), 1, 'ready')")
        .bind(&hash)
        .execute(db)
        .await
        .unwrap();
    for p in projects {
        sqlx::query("insert into blob_refs (project, hash, state) values ($1::uuid, decode($2, 'hex'), 'verified')")
            .bind(p)
            .bind(&hash)
            .execute(db)
            .await
            .unwrap();
    }
    hash
}

async fn exists(db: &PgPool, sql: &str, id: &str) -> bool {
    sqlx::query_scalar::<_, bool>(&format!("select exists ({sql})"))
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap()
}

/// Moves a blob's "no refs since" clock back, as if the pass saw it days ago.
async fn age_unused(db: &PgPool, hash: &str, days: i32) {
    sqlx::query("update blobs set unref_since = now() - make_interval(days => $2) where hash = decode($1, 'hex')")
        .bind(hash)
        .bind(days)
        .execute(db)
        .await
        .unwrap();
}

#[tokio::test]
async fn trash_and_unused_files_are_deleted() {
    let Some((jobs, deleted)) = setup().await else {
        return;
    };
    let db = jobs.db.clone();
    let owner = uuid(&db).await;
    sqlx::query("insert into users (id, email) values ($1::uuid, $1 || '@test')")
        .bind(&owner)
        .execute(&db)
        .await
        .unwrap();
    let old = project(&db, &owner, Some(TRASH_DAYS + 1)).await;
    let recent = project(&db, &owner, Some(TRASH_DAYS - 1)).await;
    let live = project(&db, &owner, None).await;
    let only_old = blob(&db, &[&old]).await;
    let shared = blob(&db, &[&old, &live]).await;
    let in_recent = blob(&db, &[&recent]).await;
    let stale: String = sqlx::query_scalar(
        "insert into uploads (hash, project, \"user\", size, expires_at)
         values (decode($1, 'hex'), $2::uuid, $3::uuid, 1, now() - interval '1 hour') returning id::text",
    )
    .bind(&shared)
    .bind(&live)
    .bind(&owner)
    .fetch_one(&db)
    .await
    .unwrap();

    jobs.clean().await.unwrap();
    let project_sql = "select 1 from projects where id = $1::uuid";
    let blob_sql = "select 1 from blobs where hash = decode($1, 'hex')";
    assert!(
        !exists(&db, project_sql, &old).await,
        "trashed over 30 days: deleted"
    );
    assert!(
        exists(&db, project_sql, &recent).await,
        "still in the trash window"
    );
    assert!(exists(&db, project_sql, &live).await);
    assert!(!exists(&db, "select 1 from uploads where id = $1::uuid", &stale).await);
    // The old project's own file lost its last ref just now: the clock starts.
    assert!(exists(&db, blob_sql, &only_old).await);
    {
        let d = deleted.lock().unwrap();
        assert!(d.contains(&format!("project/{old}")));
        assert!(d.contains(&format!("staging/{stale}")));
        assert!(
            d.contains(&"staging-stale".to_string()),
            "old staged files swept"
        );
        assert!(!d.iter().any(|p| p.starts_with("blob/")));
    }

    // 30 days on: only the file no project uses goes.
    for h in [&only_old, &shared, &in_recent] {
        age_unused(&db, h, UNUSED_DAYS + 1).await;
    }
    jobs.clean().await.unwrap();
    assert!(!exists(&db, blob_sql, &only_old).await);
    assert!(
        exists(&db, blob_sql, &shared).await,
        "still used by a live project"
    );
    assert!(
        exists(&db, blob_sql, &in_recent).await,
        "a trashed project still holds it"
    );
    let unref: Option<f64> = sqlx::query_scalar(
        "select extract(epoch from unref_since)::float8 from blobs where hash = decode($1, 'hex')",
    )
    .bind(&shared)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(unref, None, "a used file's clock is cleared");
    let d = deleted.lock().unwrap();
    assert!(d.contains(&format!("blob/{only_old}")));
    assert!(!d.contains(&format!("blob/{shared}")));
}
