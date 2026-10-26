//! Relay tests against a real Postgres. They run when DATABASE_URL is set
//! (CI's services job has one) and are skipped otherwise.

use super::*;
use futures_util::{SinkExt, StreamExt};
use loro::{ExportMode, LoroDoc, LoroMap, VersionVector};
use tokio_tungstenite::tungstenite::Message as T;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../db/migrations");

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn setup() -> Option<(String, PgPool)> {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set: skipping relay tests");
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
    let db = connect(&url).await;
    MIGRATOR.run(&db).await.unwrap();
    sqlx::query("select pg_advisory_unlock(4242)")
        .execute(&raw)
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let state = App::new(db.clone(), Auth::Dev, vec![]);
    tokio::spawn(blob_events(state.clone()));
    tokio::spawn(async move { axum::serve(listener, app(state)).await.unwrap() });
    Some((format!("ws://{addr}/v1"), db))
}

async fn new_project(db: &PgPool) -> String {
    sqlx::query_scalar("select gen_random_uuid()::text")
        .fetch_one(db)
        .await
        .unwrap()
}

fn msg(kind: u8, seq: u32, body: &[u8]) -> T {
    let mut out = vec![kind];
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(body);
    T::Binary(out.into())
}

async fn next(ws: &mut Ws) -> Vec<u8> {
    loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("frame in time")
            .expect("open socket")
            .unwrap();
        if let T::Binary(b) = m {
            return b.to_vec();
        }
    }
}

/// Joins as a dev user and returns the socket, a doc with the server state, and the role byte.
async fn join(url: &str, project: &str, user: &str, peer: u64) -> (Ws, LoroDoc, u8) {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!(
        "{url}?project={project}&key={peer}&dev_user={user}"
    ))
    .await
    .unwrap();
    let mut body = vec![0, 0]; // no token in dev mode
    body.extend_from_slice(&VersionVector::default().encode());
    ws.send(msg(1, 0, &body)).await.unwrap();
    let f = next(&mut ws).await;
    assert_eq!(f[0], 2, "joined");
    let role = f[5];
    let vv_len = u32::from_be_bytes(f[10..14].try_into().unwrap()) as usize;
    let doc = LoroDoc::new();
    doc.import(&f[14 + vv_len..]).unwrap();
    doc.set_peer_id(peer).unwrap();
    (ws, doc, role)
}

fn add_clip(doc: &LoroDoc, id: &str) -> Vec<u8> {
    let from = doc.oplog_vv();
    let clip = doc
        .get_map("clips")
        .insert_container(id, LoroMap::new())
        .unwrap();
    clip.insert("name", id).unwrap();
    doc.commit();
    doc.export(ExportMode::updates(&from)).unwrap()
}

async fn rows(db: &PgPool, project: &str) -> i64 {
    sqlx::query_scalar("select count(*) from update_log where project = $1::uuid")
        .bind(project)
        .fetch_one(db)
        .await
        .unwrap()
}

#[tokio::test]
async fn update_is_durable_before_it_is_forwarded_and_acked() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut a, doc_a, role_a) = join(&url, &project, "anna", 1001).await;
    let (mut b, doc_b, role_b) = join(&url, &project, "ben", 1002).await;
    assert_eq!((role_a, role_b), (0, 1), "first dev user owns the project");
    assert_eq!(rows(&db, &project).await, 1, "genesis is in the log");
    assert_eq!(doc_a.get_tree("structure").roots().len(), 5);

    let u = add_clip(&doc_a, "c1");
    a.send(msg(3, 7, &u)).await.unwrap();
    let ack = next(&mut a).await;
    assert_eq!((ack[0], &ack[1..5]), (4, &7u32.to_be_bytes()[..]));
    let fwd = next(&mut b).await;
    assert_eq!(fwd[0], 3);
    // Forward and ack both happen after the write.
    assert_eq!(rows(&db, &project).await, 2);
    doc_b.import(&fwd[5..]).unwrap();
    assert!(doc_b.get_map("clips").get("c1").is_some());

    // A resend of the same update is acked without a second row.
    a.send(msg(3, 8, &u)).await.unwrap();
    assert_eq!(next(&mut a).await[0], 4);
    assert_eq!(rows(&db, &project).await, 2);

    // A third user cold-joins and gets the clip.
    let (_c, doc_c, _) = join(&url, &project, "carl", 1003).await;
    assert!(doc_c.get_map("clips").get("c1").is_some());
}

#[tokio::test]
async fn rejects_foreign_peers_and_missing_dependencies() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut a, doc_a, _) = join(&url, &project, "anna", 2001).await;
    a.send(msg(3, 1, &add_clip(&doc_a, "a1"))).await.unwrap();
    assert_eq!(next(&mut a).await[0], 4);

    // Ben writes with anna's peer ID (CD-55).
    let (mut b, doc_b, _) = join(&url, &project, "ben", 2001).await;
    doc_b
        .import(&doc_a.export(ExportMode::all_updates()).unwrap())
        .unwrap();
    b.send(msg(3, 2, &add_clip(&doc_b, "forged")))
        .await
        .unwrap();
    let r = next(&mut b).await;
    assert_eq!((r[0], r[5]), (5, Reason::BadPeer as u8));

    // An update whose earlier ops the server lacks (CD-56).
    let _skipped = add_clip(&doc_a, "a2");
    a.send(msg(3, 3, &add_clip(&doc_a, "a3"))).await.unwrap();
    let r = next(&mut a).await;
    assert_eq!((r[0], r[5]), (5, Reason::MissingDeps as u8));
    assert_eq!(rows(&db, &project).await, 2);
}

#[tokio::test]
async fn viewers_cannot_edit_and_strangers_cannot_join() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (_a, _, _) = join(&url, &project, "anna", 3001).await;
    // Ben joins as editor by default in dev mode, then is made a viewer.
    let (_b0, _, _) = join(&url, &project, "ben", 3002).await;
    sqlx::query(
        "update members set role = 'viewer' where project = $1::uuid and \"user\" = md5('dev:ben')::uuid",
    )
    .bind(&project)
    .execute(&db)
    .await
    .unwrap();
    let (mut b, doc_b, role) = join(&url, &project, "ben", 3003).await;
    assert_eq!(role, 3);
    b.send(msg(3, 1, &add_clip(&doc_b, "nope"))).await.unwrap();
    let r = next(&mut b).await;
    assert_eq!((r[0], r[5]), (5, Reason::Forbidden as u8));

    // A bad dev user name is refused at join.
    let (mut x, _) =
        tokio_tungstenite::connect_async(format!("{url}?project={project}&key=1&dev_user=Bad!"))
            .await
            .unwrap();
    x.send(msg(1, 0, &[0, 0])).await.unwrap();
    let r = next(&mut x).await;
    assert_eq!((r[0], r[5]), (5, Reason::Unauthorized as u8));
}

#[tokio::test]
async fn blob_state_reaches_rooms_that_reference_the_hash() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut a, _, _) = join(&url, &project, "anna", 4001).await;
    let hash: String =
        sqlx::query_scalar("select encode(sha256(gen_random_uuid()::text::bytea), 'hex')")
            .fetch_one(&db)
            .await
            .unwrap();
    sqlx::query("insert into blobs (hash, size) values (decode($1, 'hex'), 1)")
        .bind(&hash)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("insert into blob_refs (project, hash) values ($1::uuid, decode($2, 'hex'))")
        .bind(&project)
        .bind(&hash)
        .execute(&db)
        .await
        .unwrap();
    // The listener may still be subscribing; notify until the frame arrives.
    let note = format!(r#"{{"hash":"{hash}","state":"ready","error":null}}"#);
    for _ in 0..20 {
        sqlx::query("select pg_notify('blob_state', $1)")
            .bind(&note)
            .execute(&db)
            .await
            .unwrap();
        if let Ok(Some(Ok(T::Binary(f)))) =
            tokio::time::timeout(Duration::from_millis(250), a.next()).await
        {
            assert_eq!(f[0], crate::proto::BLOB);
            assert_eq!(&f[5..], note.as_bytes());
            return;
        }
    }
    panic!("no blob frame");
}
