//! Relay tests against a real Postgres. They run when DATABASE_URL is set
//! (CI's services job has one) and are skipped otherwise.

use super::*;
use futures_util::{SinkExt, StreamExt};
use loro::{ExportMode, LoroDoc, LoroMap, VersionVector};
use serde_json::Value;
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
    tokio::spawn(role_events(state.clone()));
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

/// Joins with any query (doc, link, dev user or none) and an empty token.
async fn join_q(url: &str, project: &str, query: &str, peer: u64) -> (Ws, Option<(LoroDoc, u8)>) {
    let (mut ws, _) =
        tokio_tungstenite::connect_async(format!("{url}?project={project}&key={peer}{query}"))
            .await
            .unwrap();
    let mut body = vec![0, 0];
    body.extend_from_slice(&VersionVector::default().encode());
    ws.send(msg(1, 0, &body)).await.unwrap();
    let f = next(&mut ws).await;
    if f[0] != 2 {
        assert_eq!((f[0], f[5]), (5, Reason::Unauthorized as u8));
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
        Reason::Forbidden as u8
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
    assert_eq!(answer(&mut b, forged, 3).await, Reason::Forbidden as u8);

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
    assert_eq!(answer(&mut a, rewrite, 1).await, Reason::Forbidden as u8);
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
}

#[tokio::test]
async fn share_link_lets_visitors_view_and_signed_in_users_comment() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let project = new_project(&db).await;
    let (_a, _, _) = join(&url, &project, "anna", 6001).await;
    sqlx::query(
        "insert into share_links (project, mode, token_hash) values ($1::uuid, 'comment', sha256('tok'))",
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

/// One MCP call; returns the HTTP status and the JSON body (Null when empty).
async fn mcp(base: &str, user: Option<&str>, method: &str, params: Value) -> (u16, Value) {
    let mut req = reqwest::Client::new().post(format!("{base}/mcp")).json(
        &serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }),
    );
    if let Some(u) = user {
        req = req.header("x-dev-user", u);
    }
    let r = req.send().await.unwrap();
    let status = r.status().as_u16();
    let www = r
        .headers()
        .get("www-authenticate")
        .map(|v| v.to_str().unwrap().to_string());
    let mut body: Value = r.json().await.unwrap_or(Value::Null);
    if let Some(w) = www {
        body["www"] = Value::String(w);
    }
    (status, body)
}

/// A tool call's structured result, or its error text.
async fn tool(base: &str, user: &str, name: &str, args: Value) -> Result<Value, String> {
    let (status, body) = mcp(
        base,
        Some(user),
        "tools/call",
        serde_json::json!({ "name": name, "arguments": args }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let r = &body["result"];
    if r["isError"] == true {
        return Err(r["content"][0]["text"].as_str().unwrap().to_string());
    }
    Ok(r["structuredContent"].clone())
}

#[tokio::test]
async fn mcp_reads_and_writes_comments_for_the_signed_in_user() {
    let Some((url, db)) = setup().await else {
        return;
    };
    let base = url.replace("ws://", "http://").replace("/v1", "");
    let project = new_project(&db).await;
    let (mut a, doc_a, _) = join(&url, &project, "anna", 7001).await;
    let (mut ac, _) = join_q(&url, &project, "&dev_user=anna&doc=comments", 7002).await;

    // A 4-second clip at bar 9 on Bass (120 BPM: two bars).
    let bass = doc_a
        .get_tree("structure")
        .roots()
        .into_iter()
        .find(|id| {
            let m = doc_a.get_tree("structure").get_meta(*id).unwrap();
            serde_json::to_value(m.get_deep_value()).unwrap()["name"] == "Bass"
        })
        .unwrap();
    let from = doc_a.oplog_vv();
    let clip = doc_a
        .get_map("clips")
        .insert_container("bassdi", LoroMap::new())
        .unwrap();
    clip.insert("kind", "audio").unwrap();
    clip.insert("name", "Bass DI").unwrap();
    let span: HashMap<String, loro::LoroValue> = [
        ("t", loro::LoroValue::from(bass.to_string().as_str())),
        ("s", 30720.0.into()),
        ("o", 0.0.into()),
        ("n", 192000.0.into()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    clip.insert("span", span).unwrap();
    doc_a.commit();
    a.send(msg(
        3,
        1,
        &doc_a.export(ExportMode::updates(&from)).unwrap(),
    ))
    .await
    .unwrap();
    assert_eq!(next(&mut a).await[0], 4);

    // No sign-in: 401 pointing at the resource metadata.
    let (status, body) = mcp(&base, None, "tools/list", Value::Null).await;
    assert_eq!(status, 401);
    assert!(body["www"]
        .as_str()
        .unwrap()
        .contains("/.well-known/oauth-protected-resource/mcp"));
    let meta: Value = reqwest::get(format!("{base}/.well-known/oauth-protected-resource"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(meta["resource"].as_str().unwrap().ends_with("/mcp"));

    let (_, init) = mcp(
        &base,
        Some("anna"),
        "initialize",
        serde_json::json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }),
    )
    .await;
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    let (_, list) = mcp(&base, Some("anna"), "tools/list", Value::Null).await;
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 6);

    let projects = tool(&base, "anna", "list_projects", serde_json::json!({}))
        .await
        .unwrap();
    assert!(projects["projects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["id"] == project.as_str() && p["role"] == "owner"));
    let p = serde_json::json!({ "project": project });
    let info = tool(&base, "anna", "get_project", p.clone()).await.unwrap();
    assert_eq!(info["bpm"], 120.0);
    assert_eq!(info["tracks"][1]["clips"][0]["start"], "9.1.1");
    assert_eq!(info["tracks"][1]["clips"][0]["end"], "11.1.1");

    // On a track inside a clip: pinned to the clip, as a click in the app.
    let added = tool(
        &base,
        "anna",
        "add_comment",
        serde_json::json!({ "project": project, "body": "Bass too loud here", "position": "10", "track": "bass" }),
    )
    .await
    .unwrap();
    assert_eq!(
        (&added["position"], &added["clip"], &added["track"]),
        (
            &Value::from("10.1.1"),
            &Value::from("Bass DI"),
            &Value::from("Bass")
        )
    );
    // Open browsers get it live.
    let f = next(&mut ac).await;
    assert_eq!(f[0], 3);
    let thread = added["id"].as_str().unwrap().to_string();
    tool(
        &base,
        "anna",
        "add_comment",
        serde_json::json!({ "project": project, "body": "Intro", "position": "0:01" }),
    )
    .await
    .unwrap();

    // Cara comments; Vic only views.
    tool(&base, "cara", "get_project", p.clone()).await.unwrap();
    set_role(&db, &project, "cara", "commenter").await;
    tool(&base, "vic", "get_project", p.clone()).await.unwrap();
    set_role(&db, &project, "vic", "viewer").await;
    let t = serde_json::json!({ "project": project, "comment": thread, "body": "Agreed, -3 dB?" });
    tool(&base, "cara", "reply_to_comment", t.clone())
        .await
        .unwrap();
    assert!(tool(&base, "vic", "reply_to_comment", t)
        .await
        .unwrap_err()
        .contains("only view"));
    let r = serde_json::json!({ "project": project, "comment": thread });
    assert!(tool(&base, "cara", "resolve_comment", r.clone())
        .await
        .unwrap_err()
        .contains("their own"));
    tool(&base, "anna", "resolve_comment", r).await.unwrap();

    let open = tool(&base, "vic", "list_comments", p.clone())
        .await
        .unwrap();
    assert_eq!(open["count"], 1);
    assert_eq!(open["comments"][0]["position"], "1.3.1");
    let done = tool(
        &base,
        "vic",
        "list_comments",
        serde_json::json!({ "project": project, "status": "resolved" }),
    )
    .await
    .unwrap();
    let c = &done["comments"][0];
    assert_eq!(
        (&c["author"], &c["resolvedBy"]),
        (&Value::from("anna"), &Value::from("anna"))
    );
    assert_eq!(c["replies"][0]["author"], "cara");
    assert_eq!(c["track"], "Bass");

    // Written durably, as the users themselves.
    let room_rows: i64 = sqlx::query_scalar(
        "select count(*) from update_log where project = $1::uuid and doc = 'comments'",
    )
    .bind(&project)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(room_rows, 4);
    let cara_peers: i64 = sqlx::query_scalar(
        "select count(*) from peers where project = $1::uuid and \"user\" = $2::uuid",
    )
    .bind(&project)
    .bind(dev_id(&db, "cara").await)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(cara_peers, 1);
}
