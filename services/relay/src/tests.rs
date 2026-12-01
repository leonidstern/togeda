//! Relay tests against a real Postgres. They run when DATABASE_URL is set
//! (CI's services job has one) and are skipped otherwise.

use super::*;
use common::store::doc_path;
use futures_util::{SinkExt, StreamExt};
use loro::{ExportMode, LoroDoc, LoroMap, VersionVector};
use sqlx::Connection;
use tokio_tungstenite::tungstenite::Message as T;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../db/migrations");

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn setup() -> Option<(String, PgPool)> {
    setup_with_store().await.map(|(url, db, _)| (url, db))
}

async fn setup_with_store() -> Option<(String, PgPool, common::store::Store)> {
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
    let store = common::store::Store::memory();
    let state = App::new(db.clone(), Auth::Dev, vec![], Some(store.clone()));
    tokio::spawn(blob_events(state.clone()));
    tokio::spawn(role_events(state.clone()));
    tokio::spawn(jam_events(state.clone()));
    tokio::spawn(async move { axum::serve(listener, app(state)).await.unwrap() });
    Some((format!("ws://{addr}/v1"), db, store))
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
        "{url}?project={project}&key={peer}&dev_user={user}&v={}",
        common::PROTOCOL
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
async fn update_is_forwarded_and_acked_once_durable() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut a, doc_a, role_a) = join(&url, &project, "anna", 1001).await;
    let (mut b, doc_b, role_b) = join(&url, &project, "ben", 1002).await;
    assert_eq!((role_a, role_b), (0, 1), "first dev user owns the project");
    assert_eq!(rows(&db, &project).await, 1, "genesis is in the log");
    assert_eq!(doc_a.get_tree("structure").roots().len(), 2); // Master and Audio 1

    let u = add_clip(&doc_a, "c1");
    a.send(msg(3, 7, &u)).await.unwrap();
    let ack = next(&mut a).await;
    assert_eq!((ack[0], &ack[1..5]), (4, &7u32.to_be_bytes()[..]));
    // The ack comes after the write.
    assert_eq!(rows(&db, &project).await, 2);
    let fwd = next(&mut b).await;
    assert_eq!(fwd[0], 3);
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
async fn edits_and_presence_go_out_while_the_write_waits() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut a, doc_a, _) = join(&url, &project, "anna", 1101).await;
    let (mut b, doc_b, _) = join(&url, &project, "ben", 1102).await;
    // A slow database: the project's row is locked, so the write waits.
    let mut lock = sqlx::PgConnection::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    let mut hold = lock.begin().await.unwrap();
    sqlx::query("select 1 from daw.projects where id = $1::uuid for update")
        .bind(&project)
        .execute(&mut *hold)
        .await
        .unwrap();
    let u = add_clip(&doc_a, "c1");
    a.send(msg(3, 7, &u)).await.unwrap();
    let fwd = next(&mut b).await;
    assert_eq!(fwd[0], 3, "forwarded before the write");
    doc_b.import(&fwd[5..]).unwrap();
    assert!(doc_b.get_map("clips").get("c1").is_some());
    let here = loro::awareness::EphemeralStore::new(30_000);
    here.set("1101", "here");
    a.send(msg(6, 0, &here.encode("1101"))).await.unwrap();
    assert_eq!(next(&mut b).await[0], 6, "presence doesn't wait either");
    // No ack until it is written, also for a resend of it meanwhile.
    a.send(msg(3, 8, &u)).await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(300), a.next())
            .await
            .is_err(),
        "no ack before the write"
    );
    assert_eq!(rows(&db, &project).await, 1);
    hold.rollback().await.unwrap();
    let ack = next(&mut a).await;
    assert_eq!((ack[0], &ack[1..5]), (4, &7u32.to_be_bytes()[..]));
    assert_eq!(rows(&db, &project).await, 2, "acked once written");
    let ack = next(&mut a).await;
    assert_eq!((ack[0], &ack[1..5]), (4, &8u32.to_be_bytes()[..]));
    assert_eq!(rows(&db, &project).await, 2);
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
    assert_eq!((r[0], r[5]), (5, Reason::BadPeer.to_u8()));

    // An update whose earlier ops the server lacks (CD-56).
    let _skipped = add_clip(&doc_a, "a2");
    a.send(msg(3, 3, &add_clip(&doc_a, "a3"))).await.unwrap();
    let r = next(&mut a).await;
    assert_eq!((r[0], r[5]), (5, Reason::MissingDeps.to_u8()));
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
    assert_eq!((r[0], r[5]), (5, Reason::Forbidden.to_u8()));

    // A bad dev user name is refused at join.
    let (mut x, _) = tokio_tungstenite::connect_async(format!(
        "{url}?project={project}&key=1&dev_user=Bad!&v={}",
        common::PROTOCOL
    ))
    .await
    .unwrap();
    x.send(msg(1, 0, &[0, 0])).await.unwrap();
    let r = next(&mut x).await;
    assert_eq!((r[0], r[5]), (5, Reason::Unauthorized.to_u8()));
}

#[tokio::test]
async fn pages_older_than_the_relay_are_told_to_reload() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut x, _) = tokio_tungstenite::connect_async(format!(
        "{url}?project={project}&key=1&dev_user=anna&v=0"
    ))
    .await
    .unwrap();
    let close = tokio::time::timeout(Duration::from_secs(5), x.next()).await;
    let Ok(Some(Ok(T::Close(Some(f))))) = close else {
        panic!("expected a close frame, got {close:?}");
    };
    assert_eq!(u16::from(f.code), CLOSE_RELOAD);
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

/// Joins with any query (doc, link, dev user or none) and an empty token.
async fn join_q(url: &str, project: &str, query: &str, peer: u64) -> (Ws, Option<(LoroDoc, u8)>) {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!(
        "{url}?project={project}&key={peer}{query}&v={}",
        common::PROTOCOL
    ))
    .await
    .unwrap();
    let mut body = vec![0, 0];
    body.extend_from_slice(&VersionVector::default().encode());
    ws.send(msg(1, 0, &body)).await.unwrap();
    let f = next(&mut ws).await;
    if f[0] != 2 {
        assert_eq!((f[0], f[5]), (5, Reason::Unauthorized.to_u8()));
        return (ws, None);
    }
    let vv_len = u32::from_be_bytes(f[10..14].try_into().unwrap()) as usize;
    let doc = LoroDoc::new();
    doc.import(&f[14 + vv_len..]).unwrap();
    doc.set_peer_id(peer).unwrap();
    (ws, Some((doc, f[5])))
}

async fn dev_id(db: &PgPool, name: &str) -> String {
    sqlx::query_scalar("select md5('dev:' || $1)::uuid::text")
        .bind(name)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn set_role(db: &PgPool, project: &str, name: &str, role: &str) {
    sqlx::query(
        "update members set role = $3::role where project = $1::uuid and \"user\" = md5('dev:' || $2)::uuid",
    )
    .bind(project)
    .bind(name)
    .bind(role)
    .execute(db)
    .await
    .unwrap();
}

/// Applies `edit` to the comments map and returns the update.
fn comment_edit(doc: &LoroDoc, edit: impl FnOnce(&LoroMap)) -> Vec<u8> {
    let from = doc.oplog_vv();
    edit(&doc.get_map("comments"));
    doc.commit();
    doc.export(ExportMode::updates(&from)).unwrap()
}

async fn answer(ws: &mut Ws, update: Vec<u8>, seq: u32) -> u8 {
    ws.send(msg(3, seq, &update)).await.unwrap();
    loop {
        let f = next(ws).await;
        if f[0] == 4 {
            return 0;
        }
        if f[0] == 5 {
            return f[5];
        }
    }
}

#[tokio::test]
async fn comments_doc_follows_the_comment_rules() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (_a0, _, _) = join(&url, &project, "anna", 5001).await;
    let (_b0, _, _) = join(&url, &project, "ben", 5002).await;
    set_role(&db, &project, "ben", "commenter").await;
    let (anna, ben) = (dev_id(&db, "anna").await, dev_id(&db, "ben").await);

    // A commenter cannot write the project doc ...
    let (mut bp, Some((doc_bp, 2))) = join_q(&url, &project, "&dev_user=ben", 5003).await else {
        panic!("ben joins as commenter");
    };
    assert_eq!(
        answer(&mut bp, add_clip(&doc_bp, "x"), 1).await,
        Reason::Forbidden.to_u8()
    );

    // ... but adds a comment as himself to the comments doc.
    let (mut b, Some((doc_b, _))) =
        join_q(&url, &project, "&doc=comments&dev_user=ben", 5004).await
    else {
        panic!("ben joins comments");
    };
    let u = comment_edit(&doc_b, |c| {
        let m = c.insert_container("c1", LoroMap::new()).unwrap();
        m.insert("author", ben.as_str()).unwrap();
        m.insert("body", "Too loud here").unwrap();
        m.insert_container("replies", LoroMap::new()).unwrap();
    });
    assert_eq!(answer(&mut b, u, 2).await, 0);
    // Comments live in their own room: the project doc did not change.
    let n: i64 = sqlx::query_scalar(
        "select count(*) from update_log where project = $1::uuid and doc = 'comments'",
    )
    .bind(&project)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(n, 1);

    // Posing as someone else is refused.
    let forged = comment_edit(&doc_b, |c| {
        let m = c.insert_container("c2", LoroMap::new()).unwrap();
        m.insert("author", anna.as_str()).unwrap();
    });
    assert_eq!(answer(&mut b, forged, 3).await, Reason::Forbidden.to_u8());

    // The owner cannot rewrite Ben's words, but may resolve his thread.
    let (mut a, Some((doc_a, 0))) =
        join_q(&url, &project, "&doc=comments&dev_user=anna", 5005).await
    else {
        panic!("anna joins comments");
    };
    let rewrite = comment_edit(&doc_a, |c| {
        let m = c
            .get("c1")
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap();
        m.insert("body", "Fine").unwrap();
    });
    assert_eq!(answer(&mut a, rewrite, 1).await, Reason::Forbidden.to_u8());
    let (mut a2, Some((doc_a2, _))) =
        join_q(&url, &project, "&doc=comments&dev_user=anna", 5006).await
    else {
        panic!("anna joins comments");
    };
    let resolve = comment_edit(&doc_a2, |c| {
        let m = c
            .get("c1")
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap();
        m.insert("resolved", anna.as_str()).unwrap();
        let r = m
            .get("replies")
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap();
        let reply = r.insert_container("r1", LoroMap::new()).unwrap();
        reply.insert("author", anna.as_str()).unwrap();
        reply.insert("body", "Fixed").unwrap();
    });
    assert_eq!(answer(&mut a2, resolve, 1).await, 0);

    // Ben likes Anna's reply, but can't add a like in her name.
    let (mut b2, Some((doc_b2, _))) =
        join_q(&url, &project, "&doc=comments&dev_user=ben", 5007).await
    else {
        panic!("ben joins comments");
    };
    let thread = |c: &LoroMap| {
        c.get("c1")
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap()
    };
    let like = comment_edit(&doc_b2, |c| {
        let r = thread(c).ensure_mergeable_map("reactions").unwrap();
        r.insert(&format!("r1|{ben}"), "👍").unwrap();
    });
    assert_eq!(answer(&mut b2, like, 1).await, 0);
    let forged_like = comment_edit(&doc_b2, |c| {
        let r = thread(c).ensure_mergeable_map("reactions").unwrap();
        r.insert(&format!("r1|{anna}"), "👍").unwrap();
    });
    assert_eq!(
        answer(&mut b2, forged_like, 2).await,
        Reason::Forbidden.to_u8()
    );
}

#[tokio::test]
async fn share_link_lets_visitors_view_and_signed_in_users_comment() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (_a, _, _) = join(&url, &project, "anna", 6001).await;
    sqlx::query(
        "insert into share_links (project, mode, token_hash, code_hash)
         values ($1::uuid, 'comment', sha256('tok'), sha256('K7mQ2xP9vR4tW8nZ'))",
    )
    .bind(&project)
    .execute(&db)
    .await
    .unwrap();
    // Projects made through the api keep real roles: no dev auto-join.
    sqlx::query("update projects set name = 'Song' where id = $1::uuid")
        .bind(&project)
        .execute(&db)
        .await
        .unwrap();

    let (_, none) = join_q(&url, &project, "", 6002).await;
    assert!(none.is_none(), "no link, no sign-in");
    let (_, none) = join_q(&url, &project, "&link=wrong", 6003).await;
    assert!(none.is_none(), "wrong link");
    let (_, viewer) = join_q(&url, &project, "&link=tok", 6004).await;
    assert_eq!(viewer.map(|v| v.1), Some(3), "signed out: view only");
    let (_, viewer) = join_q(&url, &project, "&link=K7mQ2xP9vR4tW8nZ", 6008).await;
    assert_eq!(
        viewer.map(|v| v.1),
        Some(3),
        "the link's short code works as its token"
    );
    let (_, carl) = join_q(&url, &project, "&link=tok&dev_user=carl", 6005).await;
    assert_eq!(carl.map(|v| v.1), Some(2), "signed in: the link's role");
    // Carl keeps the role without the token while the link stays on ...
    let (_, carl) = join_q(&url, &project, "&dev_user=carl", 6006).await;
    assert_eq!(carl.map(|v| v.1), Some(2));
    // ... and loses it when the owner turns the link off.
    sqlx::query("update share_links set mode = 'off' where project = $1::uuid")
        .bind(&project)
        .execute(&db)
        .await
        .unwrap();
    let (_, carl) = join_q(&url, &project, "&dev_user=carl", 6007).await;
    assert!(carl.is_none());
}

#[tokio::test]
async fn auto_version_after_a_quiet_spell_and_rejoin_on_role_change() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut a, doc_a, _) = join(&url, &project, "anna", 7001).await;
    assert_eq!(answer(&mut a, add_clip(&doc_a, "v1"), 1).await, 0);
    assert_eq!(answer(&mut a, add_clip(&doc_a, "v2"), 2).await, 0);
    let mut summary: Option<String> = None;
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        summary = sqlx::query_scalar("select summary from versions where project = $1::uuid")
            .bind(&project)
            .fetch_optional(&db)
            .await
            .unwrap();
        if summary.is_some() {
            break;
        }
    }
    assert_eq!(summary.as_deref(), Some("anna: 2 edits"));

    // A role change closes the socket so the client rejoins.
    for _ in 0..20 {
        sqlx::query("select pg_notify('role_change', $1)")
            .bind(&project)
            .execute(&db)
            .await
            .unwrap();
        match tokio::time::timeout(Duration::from_millis(250), a.next()).await {
            Ok(Some(Ok(T::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => return,
            _ => {}
        }
    }
    panic!("socket stayed open");
}

#[tokio::test]
async fn an_uploaded_jam_becomes_tracks_in_one_server_commit() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut a, doc_a, _) = join(&url, &project, "anna", 1001).await;
    let (h1, h2) = ("ab".repeat(32), "cd".repeat(32));
    let jam = serde_json::json!({ "rate": 48000, "bpm": 100.0, "bpi": 4, "room": "Leo's room", "tracks": [
        { "name": "Leo", "hash": h1, "start": 0, "frames": 480000 },
        { "name": "Anna", "hash": h2, "start": 24000, "frames": 456000 },
    ]});
    let send = || async {
        sqlx::query(
            "insert into jam_imports (project, \"user\", started, jam)
             values ($1::uuid, md5('dev:anna')::uuid, 1793092932886, $2::jsonb)
             on conflict (project, started) do nothing",
        )
        .bind(&project)
        .bind(jam.to_string())
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("select pg_notify('jam_import', $1)")
            .bind(&project)
            .execute(&db)
            .await
            .unwrap();
    };
    send().await;
    let f = next(&mut a).await;
    assert_eq!(f[0], UPDATE, "the jam arrives as one update");
    doc_a.import(&f[5..]).unwrap();

    let v = serde_json::to_value(doc_a.get_deep_value()).unwrap();
    let tracks: Vec<(String, bool)> = v["structure"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["meta"]["kind"] == "audio")
        .map(|n| {
            (
                n["meta"]["name"].as_str().unwrap().to_string(),
                n["meta"]["deleted"].is_object(),
            )
        })
        .collect();
    let shown: Vec<&str> = tracks
        .iter()
        .filter(|t| !t.1)
        .map(|t| t.0.as_str())
        .collect();
    assert_eq!(
        shown,
        ["Leo", "Anna"],
        "a track per player; the empty starting tracks hidden"
    );
    assert_eq!(tracks.len(), 3);
    assert_eq!(v["meta"]["bpm"], 100.0);
    let clips = v["clips"].as_object().unwrap();
    assert_eq!(clips.len(), 2);
    let anna = clips.values().find(|c| c["name"] == "Anna").unwrap();
    assert_eq!(anna["blob"], h2.as_str());
    assert_eq!(anna["span"]["s"], 800, "half a second in, at 100 BPM");
    assert_eq!(anna["span"]["n"], 456000);
    let state: String =
        sqlx::query_scalar("select state from jam_imports where project = $1::uuid")
            .bind(&project)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(state, "done");

    // the app sending the same jam again changes nothing
    send().await;
    assert!(
        tokio::time::timeout(Duration::from_millis(500), a.next())
            .await
            .is_err(),
        "no second import"
    );
}

#[tokio::test]
async fn history_is_packed_into_the_bucket_and_nothing_is_lost() {
    let Some((url, db, store)) = setup_with_store().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut a, doc_a, _) = join(&url, &project, "anna", 8001).await;
    let one: i64 =
        sqlx::query_scalar("select count(*) from users where id = md5('dev:anna')::uuid")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(one, 1);
    // Auto versions from 40 days ago, two on one day: the later one stays.
    // Times are from midnight, so the days don't depend on when the test runs.
    for (age, note) in [
        ("40 days - 9 hours", "early"),
        ("40 days - 15 hours", "late"),
        ("39 days - 12 hours", "next day"),
    ] {
        sqlx::query(&format!(
            "insert into versions (project, seq, kind, summary, created_at)
             values ($1::uuid, 1, 'auto', $2, date_trunc('day', now()) - interval '{age}')"
        ))
        .bind(&project)
        .bind(note)
        .execute(&db)
        .await
        .unwrap();
    }
    sqlx::query("insert into versions (project, seq, kind, label, created_at) values ($1::uuid, 1, 'named', 'old named', now() - interval '90 days')")
        .bind(&project)
        .execute(&db)
        .await
        .unwrap();
    for i in 0..5 {
        assert_eq!(
            answer(&mut a, add_clip(&doc_a, &format!("c{i}")), i).await,
            0
        );
    }
    // A named version from the api knows only its update row (seq 6: genesis + 5 clips).
    let named: String = sqlx::query_scalar(
        "insert into versions (project, seq, kind, label) values ($1::uuid, 6, 'named', 'Five clips') returning id::text",
    )
    .bind(&project)
    .fetch_one(&db)
    .await
    .unwrap();
    for i in 5..30 {
        assert_eq!(
            answer(&mut a, add_clip(&doc_a, &format!("c{i}")), i).await,
            0
        );
    }
    // 31 rows is past PACK_ROWS: the next tick packs. The rows stay, as
    // the generation behind it, until the next pack.
    assert_eq!(snapshots_until(&db, &project, 31).await.last(), Some(&31));
    let first: i64 = sqlx::query_scalar("select min(seq) from update_log where project = $1::uuid")
        .bind(&project)
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(first <= 31);
    let (seq, key): (i64, String) = sqlx::query_as(
        "select seq, object_key from snapshots where project = $1::uuid and doc = 'project'
         order by seq desc limit 1",
    )
    .bind(&project)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(seq, 31);
    let packed = store
        .get(&key)
        .await
        .unwrap()
        .expect("snapshot in the bucket");

    // The named version found its place; old auto versions thinned to one a day.
    let vv: Option<Vec<u8>> = sqlx::query_scalar("select vv from versions where id = $1::uuid")
        .bind(&named)
        .fetch_one(&db)
        .await
        .unwrap();
    let full = LoroDoc::new();
    full.import(&packed).unwrap();
    let at = full.vv_to_frontiers(&VersionVector::decode(&vv.expect("vv set")).unwrap());
    let then = LoroDoc::new();
    then.import(&full.export(ExportMode::state_only(Some(&at))).unwrap())
        .unwrap();
    assert_eq!(
        then.get_map("clips").len(),
        5,
        "the version shows its five clips"
    );
    assert_eq!(full.get_map("clips").len(), 30);
    let kept: Vec<String> = sqlx::query_scalar(
        "select coalesce(label, summary) from versions where project = $1::uuid and created_at < now() - interval '30 days' order by created_at",
    )
    .bind(&project)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(kept, ["old named", "late", "next day"]);

    // More edits, then a cold join (from packed history plus the rows after it) sees everything.
    let kept = rows(&db, &project).await;
    assert_eq!(answer(&mut a, add_clip(&doc_a, "after"), 40).await, 0);
    assert_eq!(rows(&db, &project).await, kept + 1);
    let (_b, doc_b, _) = join(&url, &project, "ben", 8002).await;
    assert_eq!(doc_b.get_map("clips").len(), 31);

    // A fresh load (another node taking the room) rebuilds the same doc,
    // and the room that lost its lease can no longer trim.
    let (writes, rx) = mpsc::unbounded_channel();
    tokio::spawn(room::writer(db.clone(), rx));
    let other = Room::load(
        project.clone(),
        DocKind::Project,
        "test-node",
        &db,
        writes,
        Some(store.clone()),
    )
    .await
    .unwrap();
    assert_eq!(other.clip_count(), 31);
    // Its next write fails the lease check, so it drops the room and closes the socket.
    a.send(msg(3, 41, &add_clip(&doc_a, "stale")))
        .await
        .unwrap();
    loop {
        match tokio::time::timeout(Duration::from_secs(5), a.next())
            .await
            .expect("closed in time")
        {
            Some(Ok(T::Binary(b))) => assert_ne!(b[0], 4, "a stale room must not ack"),
            Some(Ok(T::Close(_))) | Some(Err(_)) | None => break,
            _ => {}
        }
    }
    assert_eq!(rows(&db, &project).await, kept + 1);
}

/// The project's snapshot seqs, oldest first, once the newest is `newest`
/// (polls: packs run on a task of their own, on the room's ticks).
async fn snapshots_until(db: &PgPool, project: &str, newest: i64) -> Vec<i64> {
    let mut seqs: Vec<i64> = Vec::new();
    for _ in 0..60 {
        seqs = sqlx::query_scalar(
            "select seq from snapshots where project = $1::uuid and doc = 'project' order by seq",
        )
        .bind(project)
        .fetch_all(db)
        .await
        .unwrap();
        if seqs.last() == Some(&newest) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    seqs
}

#[tokio::test]
async fn a_snapshot_that_wont_open_falls_back_to_the_one_before() {
    let Some((url, db, store)) = setup_with_store().await else {
        return;
    };
    let project = new_project(&db).await;
    let (mut a, doc_a, _) = join(&url, &project, "anna", 8101).await;
    for i in 0..25 {
        assert_eq!(
            answer(&mut a, add_clip(&doc_a, &format!("c{i}")), i).await,
            0
        );
    }
    snapshots_until(&db, &project, 26).await;
    for i in 25..50 {
        assert_eq!(
            answer(&mut a, add_clip(&doc_a, &format!("c{i}")), i).await,
            0
        );
    }
    // Two generations: the new snapshot, and the one before with the rows after it.
    let seqs = snapshots_until(&db, &project, 51).await;
    assert_eq!(seqs.len(), 2, "{seqs:?}");
    let prev = seqs[0];
    let left: (i64, i64) =
        sqlx::query_as("select min(seq), max(seq) from update_log where project = $1::uuid")
            .bind(&project)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        left,
        (prev + 1, 51),
        "rows after the previous snapshot stay"
    );

    // The newest snapshot goes bad in the bucket.
    let key = doc_path(&project, "project", 51);
    let good = store.get(&key).await.unwrap().unwrap();
    store
        .put(&key, good[..good.len() / 2].to_vec())
        .await
        .unwrap();
    let opened = common::history::open(&db, Some(&store), &project, "project", i64::MAX)
        .await
        .unwrap();
    assert_eq!((opened.base, opened.newest), (prev, 51));
    assert_eq!(opened.doc.get_map("clips").len(), 50);

    // Another node takes the room: it opens from the one before, then packs a
    // good newest snapshot over the bad one.
    let (writes, rx) = mpsc::unbounded_channel();
    tokio::spawn(room::writer(db.clone(), rx));
    let mut other = Room::load(
        project.clone(),
        DocKind::Project,
        "test-node",
        &db,
        writes,
        Some(store.clone()),
    )
    .await
    .unwrap();
    assert_eq!(other.clip_count(), 50);
    other.pack_and_wait().await;
    let fixed = store.get(&key).await.unwrap().unwrap();
    let doc = LoroDoc::new();
    doc.import(&fixed).unwrap();
    assert_eq!(doc.get_map("clips").len(), 50);
    assert_eq!(snapshots_until(&db, &project, 51).await, [prev, 51]);

    // A newest snapshot missing from the bucket: a project packed once
    // opens from its rows alone (nothing was trimmed), else from the one before.
    let p2 = new_project(&db).await;
    let (mut b, doc_b, _) = join(&url, &p2, "anna", 8102).await;
    for i in 0..25 {
        assert_eq!(
            answer(&mut b, add_clip(&doc_b, &format!("c{i}")), i).await,
            0
        );
    }
    let seqs = snapshots_until(&db, &p2, 26).await;
    store.delete(&doc_path(&p2, "project", 26)).await.unwrap();
    let opened = common::history::open(&db, Some(&store), &p2, "project", i64::MAX)
        .await
        .unwrap();
    let before = if seqs.len() > 1 { seqs[0] } else { 0 };
    assert_eq!((opened.base, opened.newest), (before, 26));
    assert_eq!(opened.doc.get_map("clips").len(), 25);
}

#[tokio::test]
async fn a_review_only_song_is_never_opened() {
    // Send for Review from a song that stays on the Mac (cloud upload pick 2):
    // the server has its reviews, never the song, even for its owner.
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let anna = dev_id(&db, "anna").await;
    sqlx::query("insert into users (id, email, name) values ($1::uuid, 'anna@dev.local', 'anna') on conflict do nothing")
        .bind(&anna)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "insert into projects (id, owner, name, client_genesis, review_only) values ($1::uuid, $2::uuid, 'Night Drive', true, true)",
    )
    .bind(&project)
    .bind(&anna)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "insert into members (project, \"user\", role) values ($1::uuid, $2::uuid, 'owner')",
    )
    .bind(&project)
    .bind(&anna)
    .execute(&db)
    .await
    .unwrap();
    let (_ws, joined) = join_q(&url, &project, "&dev_user=anna", 3101).await;
    assert!(joined.is_none(), "the owner can't open it either");
    assert_eq!(rows(&db, &project).await, 0, "nothing was started for it");
}

/// A pack is cut at the point Postgres has (`Pack::at`): edits the room took
/// meanwhile, whose writes may still fail, are not in the snapshot.
#[test]
fn a_pack_is_cut_at_the_durable_point() {
    let doc = LoroDoc::new();
    doc.set_peer_id(5).unwrap();
    doc.get_map("m").insert("durable", 1).unwrap();
    doc.commit();
    let vv = doc.oplog_vv();
    let at = doc.vv_to_frontiers(&vv);
    doc.get_map("m").insert("in_flight", 2).unwrap();
    doc.commit();
    let bytes = doc.export(ExportMode::snapshot_at(&at)).unwrap();
    assert!(common::history::check(&bytes, &vv).is_ok());
    let opened = LoroDoc::new();
    opened.import(&bytes).unwrap();
    assert_eq!(opened.oplog_vv(), vv);
    assert!(format!("{:?}", opened.get_deep_value()).contains("durable"));
    assert!(!format!("{:?}", opened.get_deep_value()).contains("in_flight"));
}
