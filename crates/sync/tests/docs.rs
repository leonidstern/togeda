//! `docs::push` and `docs::pull` against a local server that answers the api's docs routes (`fake_docs`).

use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use loro::{ExportMode, LoroDoc};
use togeda_sync::docs::{pull, push, Server};
use togeda_sync::fake_docs::FakeDocs;
use togeda_sync::{Api, Credentials, DocKind, Error};

const P: &str = "11111111-1111-4111-8111-111111111111";

async fn handle(State(f): State<FakeDocs>, req: Request) -> Response {
    let (method, path, query) = (req.method().to_string(), req.uri().path().to_string(), req.uri().query().unwrap_or("").to_string());
    let user = req.headers().get("x-dev-user").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let body = to_bytes(req.into_body(), 8 << 20).await.unwrap();
    match f.answer(&method, &path, &query, &user, &body) {
        Some((s, b)) => (StatusCode::from_u16(s).unwrap(), [("content-type", "application/json")], b).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn server() -> (FakeDocs, String) {
    let f = FakeDocs::new();
    let app = axum::Router::new().fallback(handle).with_state(f.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (f, url)
}

fn clip(doc: &LoroDoc, id: &str, size: usize) {
    doc.get_map("clips").insert(id, "x".repeat(size)).unwrap();
    doc.commit();
}

#[tokio::test]
async fn push_sends_what_the_server_lacks_and_pull_brings_others_edits() {
    let (fake, url) = server().await;
    let anna = Api::new(&url, Credentials::dev("anna")).without_backoff();
    let doc = LoroDoc::new();
    doc.set_peer_id(5).unwrap();
    clip(&doc, "a", 10);
    // From nothing: the whole doc.
    let at = push(&anna, P, DocKind::Project, &doc, Server::default()).await.unwrap();
    assert_eq!((at.seq, at.vv.clone()), (Some(1), doc.oplog_vv()));
    // Nothing new: nothing sent.
    let again = push(&anna, P, DocKind::Project, &doc, at.clone()).await.unwrap();
    assert_eq!(again, at);
    assert_eq!(fake.rows(P, "project"), 1);
    // A wrong idea of the server (it lost nothing, the window thinks it has more): the 409 says where it is.
    clip(&doc, "b", 10);
    let mut wrong = at.clone();
    wrong.vv = doc.oplog_vv();
    clip(&doc, "c", 10);
    let at = push(&anna, P, DocKind::Project, &doc, wrong).await.unwrap();
    assert_eq!(at.vv, doc.oplog_vv());
    assert_eq!(fake.doc(P, "project").get_map("clips").len(), 3);

    // A big history goes in pieces under the api's cap.
    for i in 0..12 {
        clip(&doc, &format!("big{i}"), 200 << 10);
    }
    let rows = fake.rows(P, "project");
    push(&anna, P, DocKind::Project, &doc, at).await.unwrap();
    assert!(fake.rows(P, "project") >= rows + 3, "{} rows", fake.rows(P, "project"));
    assert_eq!(fake.doc(P, "project").oplog_vv(), doc.oplog_vv());

    // Ben's window reads the comments: first by version vector, then the rows after its seq.
    let ben = Api::new(&url, Credentials::dev("ben")).without_backoff();
    let c = LoroDoc::new();
    c.set_peer_id(9).unwrap();
    c.get_map("comments").insert("k1", "Louder?").unwrap();
    c.commit();
    fake.put(P, "comments", &c.export(ExportMode::all_updates()).unwrap());
    let mine = LoroDoc::new();
    let (seq, came) = pull(&ben, P, DocKind::Comments, &mine, None).await.unwrap();
    assert_eq!((seq, came, mine.get_map("comments").len()), (1, true, 1));
    let (seq, came) = pull(&ben, P, DocKind::Comments, &mine, Some(seq)).await.unwrap();
    assert_eq!((seq, came), (1, false), "304: nothing new");
    let from = c.oplog_vv();
    c.get_map("comments").insert("k2", "Yes").unwrap();
    c.commit();
    fake.put(P, "comments", &c.export(ExportMode::updates(&from)).unwrap());
    let (seq, came) = pull(&ben, P, DocKind::Comments, &mine, Some(seq)).await.unwrap();
    assert_eq!((seq, came, mine.get_map("comments").len()), (2, true, 2));
    // A seq past what the server has (it was packed, or reset): by version vector again.
    let (seq, came) = pull(&ben, P, DocKind::Comments, &mine, Some(40)).await.unwrap();
    assert_eq!((seq, came), (2, false));

    // Someone who isn't the owner can't send the project doc.
    fake.not_owners.lock().unwrap().push("ben".into());
    let theirs = LoroDoc::new();
    clip(&theirs, "z", 1);
    let e = push(&ben, P, DocKind::Project, &theirs, Server::default()).await.unwrap_err();
    assert!(matches!(e, Error::Http { status: 403, .. }), "{e:?}");
}
