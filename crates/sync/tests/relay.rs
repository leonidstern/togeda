//! The relay client against the in-process fake relay (same frames and the
//! same checks as services/relay). Time is paused: sleeps cost nothing and
//! the batching and backoff rules can be read off the clock.

use std::sync::Arc;
use std::time::Duration;

use loro::{LoroDoc, ToJson};
use serde_json::json;
use togeda_sync::fake::FakeRelay;
use togeda_sync::wire::{CLOSE_RELOAD, MAX_UPDATE};
use togeda_sync::{Credentials, DocKind, Event, NetState, RelayClient, RelayOptions, Role, Transport};

const PROJECT: &str = "11111111-1111-4111-8111-111111111111";

fn opts(user: &str) -> RelayOptions {
    let mut o = RelayOptions::new(PROJECT, "ws://fake/v1", Credentials::dev(user));
    o.jitter = false;
    o.presence = json!({ "user": user });
    o
}

fn doc(peer: u64) -> LoroDoc {
    let d = LoroDoc::new();
    d.set_peer_id(peer).unwrap();
    d
}

fn set(d: &LoroDoc, k: &str, v: &str) {
    d.get_map("meta").insert(k, v).unwrap();
    d.commit();
}

fn get(d: &LoroDoc, k: &str) -> Option<String> {
    let v = d.get_map("meta").get_deep_value().to_json_value();
    v.get(k).and_then(|x| x.as_str().map(String::from))
}

fn start(relay: &FakeRelay, d: &LoroDoc, o: RelayOptions) -> RelayClient {
    RelayClient::spawn(d.clone(), o, Arc::new(relay.clone()) as Arc<dyn Transport>)
}

async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..3000 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn online(c: &RelayClient) {
    until("online", || c.status().joined).await;
}

#[tokio::test(start_paused = true)]
async fn a_new_client_gets_the_snapshot_and_the_role() {
    let relay = FakeRelay::new();
    let server = relay.doc();
    server.get_map("meta").insert("name", "Demo Song").unwrap();
    server.commit();

    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    assert_eq!(get(&d, "name").as_deref(), Some("Demo Song"));
    let st = c.status();
    assert_eq!((st.net, st.role, st.can_edit, st.unacked), (NetState::Online, Some(Role::Editor), true, 0));
    assert_eq!(st.text(), "Saved");
    // The query the page sends, with the protocol number.
    let url = &relay.requests()[0];
    assert!(url.contains("project=11111111%2D1111%2D4111%2D8111%2D111111111111") && url.contains("&key=100&v=7") && url.contains("dev_user=anna"), "{url}");
}

#[tokio::test(start_paused = true)]
async fn own_edits_reach_the_relay_and_are_acked() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    set(&d, "tempo", "120");
    c.flush(Duration::from_secs(5)).await.unwrap();
    assert_eq!(get(&relay.doc(), "tempo").as_deref(), Some("120"));
    assert_eq!(c.status().unacked, 0);
}

#[tokio::test(start_paused = true)]
async fn edits_made_before_the_join_go_up_with_it() {
    let relay = FakeRelay::new();
    let d = doc(100);
    set(&d, "name", "Made offline");
    let c = start(&relay, &d, opts("anna"));
    assert_eq!(c.status().unacked, 1);
    online(&c).await;
    c.flush(Duration::from_secs(5)).await.unwrap();
    assert_eq!(get(&relay.doc(), "name").as_deref(), Some("Made offline"));
}

#[tokio::test(start_paused = true)]
async fn two_clients_converge_and_see_each_other() {
    let relay = FakeRelay::new();
    let (da, db) = (doc(100), doc(200));
    let a = start(&relay, &da, opts("anna"));
    let b = start(&relay, &db, opts("ben"));
    online(&a).await;
    online(&b).await;
    let mut ev = b.subscribe();

    set(&da, "bpm", "98");
    until("b has it", || get(&db, "bpm").as_deref() == Some("98")).await;
    let mut saw_doc = false;
    while let Ok(e) = ev.try_recv() {
        saw_doc |= matches!(e, Event::Doc { remote: true });
    }
    assert!(saw_doc);

    set(&db, "bpm", "100");
    until("a has it", || get(&da, "bpm").as_deref() == Some("100")).await;
    // Presence: each learns of the other, with a colour from the join.
    a.set_presence(json!({ "playhead": 4.5 }));
    until("b sees a", || b.presence().get("100").is_some_and(|p| p["playhead"] == 4.5 && p["user"] == "anna")).await;
    assert!(b.presence().contains_key("200"));
}

#[tokio::test(start_paused = true)]
async fn alone_edits_go_out_together_after_two_seconds() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    let t0 = tokio::time::Instant::now();
    for i in 0..5 {
        set(&d, &format!("k{i}"), "v");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(relay.updates_seen(), 0, "nothing goes out alone before the batch is due");
    until("batch", || relay.updates_seen() > 0).await;
    assert_eq!(relay.updates_seen(), 1, "one message for the whole run");
    let waited = relay.update_times()[0] - t0;
    assert!(waited >= Duration::from_millis(1900) && waited < Duration::from_millis(2300), "{waited:?}");
    // No presence goes out alone either (only the join's own).
    assert!(relay.presence_frames() <= 1);
    until("all there", || get(&relay.doc(), "k4").is_some()).await;
}

#[tokio::test(start_paused = true)]
async fn with_company_edits_go_out_at_once_and_slowly_when_asked() {
    let relay = FakeRelay::new();
    let (da, db) = (doc(100), doc(200));
    let a = start(&relay, &da, opts("anna"));
    let b = start(&relay, &db, opts("ben"));
    online(&a).await;
    online(&b).await;
    until("company", || a.presence().len() == 2).await;
    // Not alone: immediate.
    let before = relay.updates_seen();
    set(&da, "x", "1");
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(relay.updates_seen(), before + 1);

    // A plug-in window moves a knob 20 times in a second: at most one update every 250 ms.
    a.send_slowly(Duration::from_millis(250));
    tokio::time::sleep(Duration::from_millis(1)).await;
    let n0 = relay.updates_seen();
    let t0 = tokio::time::Instant::now();
    for i in 0..20 {
        a.send_slowly(Duration::from_millis(250)); // the page asks again on every move
        set(&da, "knob", &i.to_string());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let times: Vec<_> = relay.update_times().into_iter().skip(n0).collect();
    assert!(times.len() >= 3 && times.len() <= 5, "{} updates", times.len());
    for w in times.windows(2) {
        assert!(w[1] - w[0] >= Duration::from_millis(240), "{:?} apart", w[1] - w[0]);
    }
    assert!(times.last().unwrap().duration_since(t0) <= Duration::from_millis(1100));
    until("b has the last value", || get(&db, "knob").as_deref() == Some("19")).await;
}

#[tokio::test(start_paused = true)]
async fn acks_are_counted_until_the_relay_has_written() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    relay.hold_acks(true);
    set(&d, "a", "1");
    let _ = c.flush(Duration::from_secs(1)).await.expect_err("no ack yet");
    assert_eq!(c.status().unacked, 1);
    assert_eq!(c.status().text(), "Saving 1 change…");
    relay.release_acks();
    until("acked", || c.status().unacked == 0).await;
    assert_eq!(c.status().text(), "Saved");
}

#[tokio::test(start_paused = true)]
async fn it_reconnects_with_backoff_and_sends_what_waited() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    relay.refuse_connections(true);
    relay.kick_all(None);
    until("offline", || !c.status().joined).await;
    set(&d, "while", "away");
    // Failed tries come 1, 2, 4 s apart.
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert!(c.status().attempt >= 3, "attempt {}", c.status().attempt);
    assert_eq!(c.status().text(), "Can't reach Togeda · 1 unsaved change");
    assert_eq!(c.status().last_error.as_deref(), Some("network: connection refused"));
    relay.refuse_connections(false);
    online(&c).await;
    assert_eq!(relay.joins(), 2);
    c.flush(Duration::from_secs(5)).await.unwrap();
    assert_eq!(get(&relay.doc(), "while").as_deref(), Some("away"));
    assert_eq!(c.status().attempt, 0);
}

#[tokio::test(start_paused = true)]
async fn offline_stops_tries_and_online_starts_them() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    c.set_online(false);
    until("offline", || c.status().net == NetState::Offline).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(relay.joins(), 1);
    set(&d, "n", "1");
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(c.status().text(), "Offline · 1 unsaved change");
    c.set_online(true);
    online(&c).await;
    c.flush(Duration::from_secs(5)).await.unwrap();
    assert_eq!(get(&relay.doc(), "n").as_deref(), Some("1"));
}

#[tokio::test(start_paused = true)]
async fn a_newer_relay_stops_the_client() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    let mut ev = c.subscribe();
    relay.kick_all(Some(CLOSE_RELOAD));
    until("stale", || c.status().stale).await;
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(relay.joins(), 1, "no more tries");
    let mut got = false;
    while let Ok(e) = ev.try_recv() {
        got |= matches!(e, Event::NeedReload);
    }
    assert!(got);
    assert_eq!(c.status().problem.as_deref(), Some("Update the editor to keep working"));
}

#[tokio::test(start_paused = true)]
async fn a_refused_sign_in_says_no_access() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let mut o = opts("anna");
    o.credentials = Credentials::bearer("bad");
    let c = start(&relay, &d, o);
    until("problem", || c.status().problem.is_some()).await;
    let st = c.status();
    assert_eq!((st.can_edit, st.role), (false, Some(Role::Viewer)));
    assert_eq!(st.text(), "No access to this project");
    assert!(!st.joined);
    // Retries come slowly (attempt jumps to the last backoff step).
    assert!(st.attempt >= 5);
}

#[tokio::test(start_paused = true)]
async fn a_viewer_sends_nothing() {
    let relay = FakeRelay::new();
    relay.set_role("vera", Role::Viewer);
    let d = doc(100);
    let c = start(&relay, &d, opts("vera"));
    online(&c).await;
    assert!(!c.status().can_edit);
    assert_eq!(c.status().text(), "View only");
    set(&d, "x", "1");
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(relay.updates_seen(), 0);
}

#[tokio::test(start_paused = true)]
async fn losing_edit_rights_stops_sending_and_says_so() {
    let relay = FakeRelay::new();
    let (da, db) = (doc(100), doc(200));
    let a = start(&relay, &da, opts("anna"));
    let b = start(&relay, &db, opts("ben"));
    online(&a).await;
    online(&b).await;
    until("company", || a.presence().len() == 2).await;
    relay.demote("anna", Role::Viewer);
    set(&da, "late", "edit");
    until("forbidden", || !a.status().can_edit).await;
    assert_eq!(a.status().unacked, 0);
    assert!(a.status().text().starts_with("View only"));
    assert!(get(&relay.doc(), "late").is_none());
}

#[tokio::test(start_paused = true)]
async fn comments_doc_lets_commenters_write_and_has_no_presence() {
    let relay = FakeRelay::new();
    relay.set_role("cora", Role::Commenter);
    let d = doc(300);
    let mut o = opts("cora");
    o.doc = DocKind::Comments;
    let c = start(&relay, &d, o);
    online(&c).await;
    assert!(c.status().can_edit);
    assert!(relay.requests()[0].contains("&doc=comments"));
    set(&d, "comment-1", "hello");
    c.flush(Duration::from_secs(5)).await.unwrap();
    assert_eq!(get(&relay.doc(), "comment-1").as_deref(), Some("hello"));
    assert_eq!(relay.presence_frames(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_server_that_lost_its_doc_gets_everything_again() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    set(&d, "one", "1");
    c.flush(Duration::from_secs(5)).await.unwrap();
    relay.reset_doc();
    set(&d, "two", "2");
    // The update starts past what the server has: MissingDeps, then all from its vv.
    until("healed", || get(&relay.doc(), "two").is_some() && get(&relay.doc(), "one").is_some()).await;
    c.flush(Duration::from_secs(5)).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_big_commit_goes_in_pieces_under_the_cap() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    // About 1 MB of text that does not compress.
    let text = d.get_text("t");
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let s: String = (0..1_000_000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            char::from(b'a' + (x % 26) as u8)
        })
        .collect();
    text.insert(0, &s).unwrap();
    d.commit();
    c.flush(Duration::from_secs(30)).await.unwrap();
    assert!(relay.updates_seen() >= 4, "{} updates", relay.updates_seen());
    assert!(relay.largest_update() <= MAX_UPDATE + 5 + 64, "largest {}", relay.largest_update());
    assert_eq!(relay.doc().get_text("t").to_string().len(), 1_000_000);
}

#[tokio::test(start_paused = true)]
async fn adopted_peers_are_sent_like_own_ones() {
    let relay = FakeRelay::new();
    // Ops from another peer, as a .togeda merge brings them in.
    let d = doc(100);
    let file = doc(777);
    set(&file, "from", "file");
    d.import(&file.export(loro::ExportMode::all_updates()).unwrap()).unwrap();
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(get(&relay.doc(), "from").is_none(), "foreign ops are not sent unasked");
    c.adopt_peers(vec![777]);
    c.flush(Duration::from_secs(5)).await.unwrap();
    assert_eq!(get(&relay.doc(), "from").as_deref(), Some("file"));
}

#[tokio::test(start_paused = true)]
async fn close_flushes_then_stops() {
    let relay = FakeRelay::new();
    let d = doc(100);
    let c = start(&relay, &d, opts("anna"));
    online(&c).await;
    set(&d, "last", "words");
    c.close(Duration::from_secs(5)).await;
    assert_eq!(get(&relay.doc(), "last").as_deref(), Some("words"));
    assert!(c.flush(Duration::from_secs(1)).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn presence_is_rate_limited_and_leaves_with_the_socket() {
    let relay = FakeRelay::new();
    let (da, db) = (doc(100), doc(200));
    let a = start(&relay, &da, opts("anna"));
    let b = start(&relay, &db, opts("ben"));
    online(&a).await;
    online(&b).await;
    until("company", || a.presence().len() == 2).await;
    let n0 = relay.presence_frames();
    for i in 0..100 {
        a.set_presence(json!({ "playhead": i }));
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let sent = relay.presence_frames() - n0;
    assert!(sent <= 5, "{sent} presence frames for 100 moves in 100 ms");
    until("b sees the last", || b.presence().get("100").is_some_and(|p| p["playhead"] == 99)).await;
    // Closing a: the relay tells b it left. (Presence timestamps are wall
    // clock milliseconds, which paused tokio time does not move.)
    std::thread::sleep(Duration::from_millis(10));
    a.close(Duration::from_secs(1)).await;
    until("b forgets a", || !b.presence().contains_key("100")).await;
}

#[tokio::test(start_paused = true)]
async fn a_comments_client_with_company_sends_at_once_and_a_nudge_sends_what_waits() {
    let relay = FakeRelay::new();
    let (d, other) = (doc(300), doc(301));
    // The project's client says whether anyone is here; the comments client takes its answer.
    let company = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut o = opts("anna");
    o.doc = DocKind::Comments;
    let c2 = company.clone();
    o.alone = Some(Arc::new(move || {
        !c2.load(std::sync::atomic::Ordering::SeqCst)
    }));
    let c = start(&relay, &d, o);
    let _ben = start(&relay, &other, {
        let mut b = opts("ben");
        b.doc = DocKind::Comments;
        b
    });
    online(&c).await;
    // Alone: batched for 2 s.
    let n0 = relay.updates_seen();
    set(&d, "c1", "one");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(relay.updates_seen(), n0);
    // Someone comes into the project's room: the nudge sends what waits.
    company.store(true, std::sync::atomic::Ordering::SeqCst);
    c.nudge();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(relay.updates_seen(), n0 + 1);
    // With company a comment goes out at once.
    set(&d, "c2", "two");
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(relay.updates_seen(), n0 + 2);
    assert!(!c.alone());
}

#[tokio::test(start_paused = true)]
async fn comments_doc_takes_a_new_comment_only_from_its_author() {
    let relay = FakeRelay::new();
    relay.set_role("cora", Role::Commenter);
    let d = doc(310);
    let mut o = opts("cora");
    o.doc = DocKind::Comments;
    let c = start(&relay, &d, o);
    online(&c).await;
    let write = |d: &LoroDoc, author: &str| {
        let t = d.get_map("comments").insert_container("t1", loro::LoroMap::new()).unwrap();
        t.insert("author", author).unwrap();
        d.commit();
    };
    write(&d, "cora");
    c.flush(Duration::from_secs(5)).await.unwrap();
    assert!(relay.doc().get_deep_value().to_json_value()["comments"]["t1"]["author"] == "cora");
    // The native app once wrote "gpui": the relay turns that down, as the real one does.
    let relay = FakeRelay::new();
    relay.set_role("cora", Role::Commenter);
    let d = doc(311);
    let mut o = opts("cora");
    o.doc = DocKind::Comments;
    let c = start(&relay, &d, o);
    online(&c).await;
    write(&d, "gpui");
    let _ = c.flush(Duration::from_secs(5)).await;
    until("refused", || c.status().problem.is_some()).await;
    assert!(relay.doc().get_deep_value().to_json_value()["comments"].get("t1").is_none());
}
