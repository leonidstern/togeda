//! An online project's window keeps its online copy current over plain api calls (Leo 2026-12-03: sharing is for
//! listening and reviewing, nobody else edits a project, no relay; services/api docs.rs, `sync::docs`).
//!
//! A project is online in this window when it went up with its history (or was opened as an online project): its id
//! is the online project's, and the person signed in to Share can open it (`editor_core::share::online_here`). A
//! clean copy shared from it is another project, so its original stays here alone.
//!
//! * The owner's project goes up as it is saved (explicit Save, Leo 2026-12-03: the online copy is what the file
//!   holds, never unsaved edits): after each Save (`EditDoc::saves_done`), after a `recheck` (Put Online, a named
//!   version, Send for Review) and when the window closes, always only up to the last Save
//!   (`EditDoc::saved_song_vv`, `sync::docs::push_upto`). Anyone else's window is View only (`Doc::read_only`).
//! * This person's comments go up within 2 s.
//! * Both docs are asked for every 15 s while the window is in front, every 60 s behind: comments from the listen
//!   page, and the owner's edits from another Mac. What comes in re-reads the song (`DocEvent::Changed`, which also
//!   saves the file).
//!
//! The status line says "Online copy up to date", "Sending…" or "Offline".

use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use gpui::{App, AsyncApp, Entity, Global, WeakEntity};
use loro::{LoroDoc, VersionVector};
use sync::docs::{self, Server};
use sync::{Api, DocKind};

use editor_core::session::Live;
use editor_core::share::{self, Site};

use crate::panels::Doc;

/// Every window's flag, set when its project may have just gone online or wants its edits up now (Put Online and
/// Share, a sign-in, a named version, Send for Review): each window looks again and sends what waits.
#[derive(Default)]
struct Rechecks(Arc<Mutex<Vec<Weak<AtomicBool>>>>);
impl Global for Rechecks {}

/// Asks every window to check again whether its project is online, and to send its edits now.
pub fn recheck(cx: &App) {
    if let Some(r) = cx.try_global::<Rechecks>() {
        let mut v = r.0.lock().unwrap();
        v.retain(|w| w.upgrade().map(|f| f.store(true, Ordering::SeqCst)).is_some());
    }
}

/// What waits goes up now (a version named, a review sent). Every Save sends by itself: the window watches
/// `EditDoc::saves_done`.
pub fn push_now(cx: &App) { recheck(cx) }

/// A flag set by each `recheck` (online.rs looks again then too).
pub fn watch_rechecks(cx: &mut App) -> Arc<AtomicBool> {
    let again = Arc::new(AtomicBool::new(false));
    cx.default_global::<Rechecks>().0.lock().unwrap().push(Arc::downgrade(&again));
    again
}

/// Waits after a failed look (no network, the api down): 30 s, then 60 s, at most 5 tries until the next recheck.
const RETRY: [u64; 5] = [30, 60, 60, 60, 60];
/// ... and comments within this.
const COMMENTS: Duration = Duration::from_secs(2);
/// How often both docs are asked for, in front and behind.
const POLL_FRONT: Duration = Duration::from_secs(15);
const POLL_BEHIND: Duration = Duration::from_secs(60);

pub const UP_TO_DATE: &str = "Online copy up to date";
pub const SENDING: &str = "Sending…";
pub const OFFLINE: &str = "Offline";
/// The server refused the saved edits (too big, a rule or a role): never "up to date" then.
pub const NOT_SENT: &str = "Couldn't send the last save: the server refused it";
const OLD: &str = "This Togeda is older than its services. Update Togeda to keep sharing.";

/// Why a window's stay online ended.
#[derive(Debug, PartialEq)]
enum End {
    /// The window is gone.
    Gone,
    /// The project got another id (Stop Sharing, a clean copy): look again whether the new one is online.
    Moved,
}

/// Watches for the app's connection, then keeps the open project's online copy current if it is online; checks again
/// after each `recheck`. `say` gets the status line; `visible` says whether the window is in front.
pub fn follow(doc: &Entity<Doc>, live: impl Fn(&App) -> Option<Arc<Live>> + 'static, cx: &mut App, say: impl Fn(&App, String) + 'static, visible: impl Fn(&App) -> bool + 'static) {
    let again = watch_rechecks(cx);
    let doc = doc.downgrade();
    cx.spawn(async move |cx| {
        // The first look once the app is connected; then after a recheck, or a while after a failed look.
        let (mut due, mut failed): (Option<Instant>, usize) = (Some(Instant::now()), 0);
        loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if doc.upgrade().is_none() { return; }
            let Some(live) = cx.update(|cx| live(cx)) else { continue };
            if again.swap(false, Ordering::SeqCst) { (due, failed) = (Some(Instant::now()), 0); }
            if !due.is_some_and(|t| Instant::now() >= t) { continue; }
            due = None;
            let Ok(project) = doc.read_with(cx, |d, _| d.edit.project_id().map(String::from)) else { return };
            let Some(project) = project.filter(|p| share::is_uuid(p)) else { continue };
            let (client, site, asked) = (live.client.clone(), Site::from_env(), project.clone());
            let here = live.handle.spawn(async move { share::online_here(&client, &site, &asked).await }).await;
            let Ok(Some((api, role))) = here else {
                // Not online, or the look failed: look again later (an answer of "local" costs one call a minute).
                due = RETRY.get(failed).map(|s| Instant::now() + Duration::from_secs(*s));
                failed += 1;
                continue;
            };
            // The window may have moved to another project (a clean copy) while it asked: ask again for that one.
            if doc.read_with(cx, |d, _| d.edit.project_id() != Some(project.as_str())).unwrap_or(true) { due = Some(Instant::now()); continue; }
            match run(doc.clone(), project, Online { api, role, handle: live.handle.clone() }, &again, cx, &say, &visible).await {
                End::Gone => return,
                // A later Put Online (or Stop Sharing and Put Online again) is another stay: look again.
                End::Moved => (due, failed) = (Some(Instant::now()), 0),
            }
        }
    })
    .detach();
}

/// The online project as this person reaches it.
struct Online {
    api: Api,
    role: String,
    handle: tokio::runtime::Handle,
}

/// One doc's place on the server: the seq to ask after (None until the first look) and its version vector as last
/// heard (what a push starts from).
#[derive(Default)]
struct Track {
    after: Option<i64>,
    server: Server,
    /// The local doc's version vector when last seen, and when it last changed.
    seen: Option<loro::VersionVector>,
    changed: Option<Instant>,
    sent: Option<Instant>,
    /// The server refused this doc's updates (a rule, a role): nothing more goes until the doc changes again.
    refused: bool,
}

impl Track {
    /// Notes a change in `doc` since the last look.
    fn look(&mut self, doc: &LoroDoc) {
        let vv = doc.oplog_vv();
        if self.seen.as_ref() != Some(&vv) {
            self.seen = Some(vv);
            self.changed = Some(Instant::now());
            self.refused = false;
        }
    }
    /// How long the doc has had edits the server lacks, since its last change.
    fn unsent(&self, doc: &LoroDoc) -> Option<Duration> {
        (!self.refused && !self.server.vv.includes_vv(&doc.oplog_vv())).then(|| self.changed.map_or(Duration::MAX, |c| c.elapsed()))
    }
}

/// What one round of network asks brought.
enum Got {
    Fine { came: bool },
    Offline,
    Old,
}

/// Sends what `doc` has the server lacks, then asks for what came. The first round asks first, by version vector:
/// what came meanwhile, and where the server stands (so only what it lacks goes up). Runs on the app connection's
/// runtime.
async fn round(o: &Online, project: &str, kind: DocKind, doc: &LoroDoc, t: &mut Track, send: bool, ask: bool, upto: Option<&VersionVector>) -> Got {
    let mut came = false;
    let first = t.after.is_none();
    if first {
        match o.api.pull_since(project, kind, &doc.oplog_vv()).await {
            Ok((seq, vv, rows)) => {
                for r in rows {
                    let before = doc.oplog_vv();
                    if doc.import(&r).is_ok() && doc.oplog_vv() != before { came = true; }
                }
                t.after = Some(seq);
                t.server.vv = vv;
            }
            Err(sync::Error::NeedReload) => return Got::Old,
            Err(_) => return Got::Offline,
        }
    }
    if send {
        match docs::push_upto(&o.api, project, kind, doc, t.server.clone(), upto).await {
            Ok(at) => { t.server = at; t.sent = Some(Instant::now()); }
            Err(sync::Error::NeedReload) => return Got::Old,
            Err(e) if e.is_later() && e.status() != Some(409) => return Got::Offline,
            Err(_) => t.refused = true, // a rule or a role: not again until the doc changes
        }
    }
    if ask && !first {
        match docs::pull(&o.api, project, kind, doc, t.after).await {
            Ok((seq, c)) => { t.after = Some(seq); came |= c; }
            Err(sync::Error::NeedReload) => return Got::Old,
            Err(_) => return Got::Offline,
        }
    }
    Got::Fine { came }
}

/// Keeps the online copy current until the window's doc is gone or moves to another project.
async fn run(doc: WeakEntity<Doc>, project: String, o: Online, again: &AtomicBool, cx: &mut AsyncApp, say: &impl Fn(&App, String), visible: &impl Fn(&App) -> bool) -> End {
    let owner = o.role == "owner";
    let comments_ok = o.role != "viewer";
    // Anyone but the owner sees the project and comments on it (Leo 2026-12-03).
    let Ok((song, notes)) = doc.update(cx, |d, cx| {
        if d.read_only != !owner { d.read_only = !owner; cx.notify(); }
        (d.edit.ed.doc.clone(), d.edit.ed.comments.clone())
    }) else { return End::Gone };
    let o = Arc::new(o);
    let (mut st, mut nt) = (Track::default(), Track::default());
    let mut asked: Option<Instant> = None;
    let mut line = String::new();
    // The project as last saved, how many saves so far, and whether that state still has to go up (the first round
    // sends what the file holds if the server lacks it: saved while offline).
    let (mut saves, mut saved) = (u64::MAX, VersionVector::default());
    let mut want = true;
    let end = loop {
        let now_asked = again.swap(false, Ordering::SeqCst);
        let Ok((moved, n, vv)) = doc.read_with(cx, |d, _| (d.edit.project_id() != Some(project.as_str()), d.edit.saves_done, d.edit.saved_song_vv())) else { break End::Gone };
        if moved { break End::Moved; }
        let fresh = n != saves;
        if fresh { (saves, saved, want) = (n, vv, true); st.refused = false; }
        want |= now_asked;
        if let Some(n) = &notes { nt.look(n); }
        let front = cx.update(|cx| visible(cx));
        let every = if front { POLL_FRONT } else { POLL_BEHIND };
        let ask = asked.is_none_or(|a| a.elapsed() >= every) || now_asked;
        // A Save (or a recheck) sends at once; one that didn't get through goes again at the next ask.
        let unsaved_up = !st.refused && !st.server.vv.includes_vv(&saved);
        let send_song = owner && want && unsaved_up && (fresh || now_asked || ask);
        let send_notes = comments_ok && notes.as_ref().is_some_and(|n| nt.unsent(n).is_some_and(|q| q >= COMMENTS || now_asked));
        if ask || send_song || send_notes {
            if (send_song || send_notes) && line != SENDING { line = SENDING.to_string(); cx.update(|cx| say(cx, SENDING.into())); }
            let (oo, p, s, n, up) = (o.clone(), project.clone(), song.clone(), notes.clone(), saved.clone());
            let (mut a, mut b) = (std::mem::take(&mut st), std::mem::take(&mut nt));
            let res = o.handle.spawn(async move {
                let x = round(&oo, &p, DocKind::Project, &s, &mut a, send_song, ask, Some(&up)).await;
                let y = match &n { Some(n) => round(&oo, &p, DocKind::Comments, n, &mut b, send_notes, ask, None).await, None => Got::Fine { came: false } };
                (x, y, a, b)
            }).await;
            let Ok((x, y, a, b)) = res else { break End::Gone };
            (st, nt) = (a, b);
            if ask { asked = Some(Instant::now()); }
            if st.server.vv.includes_vv(&saved) { want = false; }
            let came = matches!(x, Got::Fine { came: true }) || matches!(y, Got::Fine { came: true });
            if came && doc.update(cx, |d, cx| { d.edit_remote_changed(); d.online.look_now = true; d.changed(cx); }).is_err() { break End::Gone; }
            let next = line_for(&x, &y, owner && !st.server.vv.includes_vv(&saved), want, owner && st.refused);
            if next != line { line = next.to_string(); cx.update(|cx| say(cx, line.clone())); }
        }
        cx.background_executor().timer(Duration::from_millis(250)).await;
    };
    // The window closed (or moved): what was saved and still waits goes up now (never unsaved edits).
    let (p, s, n) = (project.clone(), song.clone(), notes.clone());
    let oo = o.clone();
    o.handle.spawn(async move {
        if owner && !st.server.vv.includes_vv(&saved) { let _ = docs::push_upto(&oo.api, &p, DocKind::Project, &s, st.server, Some(&saved)).await; }
        if let (true, Some(n)) = (comments_ok, n) { if !nt.server.vv.includes_vv(&n.oplog_vv()) { let _ = docs::push(&oo.api, &p, DocKind::Comments, &n, nt.server).await; } }
    });
    end
}

/// The share line after a round: `waiting` is the owner's saved edits not on the server yet.
fn line_for(x: &Got, y: &Got, waiting: bool, want: bool, refused: bool) -> &'static str {
    match (x, y) {
        (Got::Old, _) | (_, Got::Old) => OLD,
        (Got::Offline, _) | (_, Got::Offline) => OFFLINE,
        _ if refused => NOT_SENT,
        _ if waiting && want => SENDING,
        _ => UP_TO_DATE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_save_never_reads_up_to_date() {
        let fine = Got::Fine { came: false };
        assert_eq!(line_for(&fine, &fine, true, true, true), NOT_SENT);
        assert_eq!(line_for(&fine, &fine, true, true, false), SENDING);
        assert_eq!(line_for(&fine, &fine, false, true, false), UP_TO_DATE);
    }

    #[test]
    fn a_track_notes_its_docs_changes() {
        let d = LoroDoc::new();
        let mut t = Track::default();
        t.look(&d);
        d.get_map("m").insert("x", 1).unwrap();
        d.commit();
        t.refused = true;
        t.look(&d);
        assert!(!t.refused, "a change lets a refused doc try again");
        assert!(t.unsent(&d).is_some());
    }
}

#[cfg(test)]
mod online_tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::extract::{Request, State};
    use axum::http::StatusCode;
    use axum::response::{IntoResponse, Response};
    use gpui::{AppContext as _, TestAppContext};
    use sync::fake_docs::FakeDocs;
    use sync::Credentials;

    const PROJECT: &str = "11111111-1111-4111-8111-111111111111";

    async fn handle(State(f): State<FakeDocs>, req: Request) -> Response {
        let (m, p, q) = (req.method().to_string(), req.uri().path().to_string(), req.uri().query().unwrap_or("").to_string());
        let user = req.headers().get("x-dev-user").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let body = to_bytes(req.into_body(), 8 << 20).await.unwrap();
        match f.answer(&m, &p, &q, &user, &body) {
            Some((s, b)) => (StatusCode::from_u16(s).unwrap(), [("content-type", "application/json")], b).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }

    /// The owner's window sends its edits and comments up; a comment from the listen page comes in; a commenter's
    /// window is View only; moving to another id (Stop Sharing) ends the stay.
    #[gpui::test]
    async fn the_owner_sends_and_a_listeners_comment_comes_in(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let fake = FakeDocs::new();
        let url = {
            let f = fake.clone();
            let l = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
            let url = format!("http://{}", l.local_addr().unwrap());
            rt.spawn(async move { axum::serve(l, axum::Router::new().fallback(handle).with_state(f)).await.unwrap() });
            url
        };
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Room").unwrap().togeda;
        let open = |cx: &mut TestAppContext, user: &str, peers: (u64, u64)| {
            let mut d = crate::panels::Doc::open(&file, user).unwrap();
            d.edit.set_project_id(PROJECT.into());
            d.edit.ed.doc.set_peer_id(peers.0).unwrap();
            let notes = loro::LoroDoc::new();
            notes.set_peer_id(peers.1).unwrap();
            d.edit.ed.comments = Some(notes);
            cx.new(|_| d)
        };
        let anna = open(cx, "u-anna", (101, 102));
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let again = Arc::new(AtomicBool::new(false));
        for (who, user, role) in [(anna.clone(), "u-anna", "owner")] {
            let o = Online { api: Api::new(&url, Credentials::dev(user)).without_backoff(), role: role.into(), handle: rt.handle().clone() };
            let (weak, log, again) = (who.downgrade(), said.clone(), again.clone());
            cx.spawn(async move |mut cx| {
                let say = move |_: &App, l: String| log.lock().unwrap().push(l);
                run(weak, PROJECT.into(), o, &again, &mut cx, &say, &|_| true).await;
            }).detach();
        }
        let settle = |cx: &mut TestAppContext, what: &str, done: &dyn Fn(&mut TestAppContext) -> bool| {
            for _ in 0..1500 {
                if done(cx) { return; }
                cx.executor().advance_clock(Duration::from_millis(100));
                cx.run_until_parked();
                std::thread::sleep(Duration::from_millis(3));
            }
            panic!("timed out waiting for {what}");
        };
        // The first round sends the whole project (the server has nothing).
        again.store(true, Ordering::SeqCst);
        settle(cx, "the project online", &|cx| fake.doc(PROJECT, "project").oplog_vv() == anna.read_with(cx, |d, _| d.edit.ed.doc.oplog_vv()));
        settle(cx, "up to date", &|_| said.lock().unwrap().last().map(String::as_str) == Some(UP_TO_DATE));

        // Anna splits a clip and comments. Her comment goes up; the split, unsaved, doesn't, even after a recheck
        // (a named version) or a while.
        let online_clips = fake.doc(PROJECT, "project").get_map("clips").len();
        let first = anna.read_with(cx, |d, _| d.song.clips[0].id.clone());
        anna.update(cx, |d, cx| { d.with_edit(cx, |e| e.split(std::slice::from_ref(&first), 8.0)); });
        anna.update(cx, |d, _| { d.edit.ed.add_comment(&serde_json::json!({ "k": "song" }), "Louder bass?", &[], None); });
        assert!(anna.read_with(cx, |d, _| d.edit.unsaved()), "the split is unsaved");
        again.store(true, Ordering::SeqCst);
        settle(cx, "the comment online", &|_| fake.doc(PROJECT, "comments").get_map("comments").len() == 1);
        for _ in 0..40 { cx.executor().advance_clock(Duration::from_millis(500)); cx.run_until_parked(); std::thread::sleep(Duration::from_millis(3)); }
        assert_eq!(fake.doc(PROJECT, "project").get_map("clips").len(), online_clips, "unsaved edits don't go up");

        // Save: the split goes up.
        anna.update(cx, |d, _| d.edit.save().unwrap());
        let clips = anna.read_with(cx, |d, _| d.song.clips.len());
        settle(cx, "the saved split online", &|_| fake.doc(PROJECT, "project").get_map("clips").len() >= clips);
        settle(cx, "up to date after the save", &|_| said.lock().unwrap().last().map(String::as_str) == Some(UP_TO_DATE));

        // Ben comments on the listen page: Anna's window shows it at its next ask.
        let ben = loro::LoroDoc::new();
        ben.set_peer_id(900).unwrap();
        ben.import(&fake.doc(PROJECT, "comments").export(loro::ExportMode::all_updates()).unwrap()).unwrap();
        let from = ben.oplog_vv();
        let m = ben.get_map("comments").insert_container("b1", loro::LoroMap::new()).unwrap();
        m.insert("author", "u-ben").unwrap();
        m.insert("body", "Love the bridge").unwrap();
        ben.commit();
        fake.put(PROJECT, "comments", &ben.export(loro::ExportMode::updates(&from)).unwrap());
        again.store(true, Ordering::SeqCst);
        settle(cx, "Ben's comment in Anna's comments", &|cx| anna.read_with(cx, |d, _| d.edit.ed.comments.as_ref().is_some_and(|c| c.get_map("comments").get("b1").is_some()) && d.remote_edits > 0));

        // Stop Sharing gives the project another id: the stay ends and nothing more is asked.
        anna.update(cx, |d, _| d.edit.set_project_id("22222222-2222-4222-8222-222222222222".into()));
        for _ in 0..10 { cx.executor().advance_clock(Duration::from_millis(300)); cx.run_until_parked(); std::thread::sleep(Duration::from_millis(5)); }
        let n = fake.calls.lock().unwrap().len();
        again.store(true, Ordering::SeqCst);
        for _ in 0..10 { cx.executor().advance_clock(Duration::from_millis(300)); cx.run_until_parked(); std::thread::sleep(Duration::from_millis(5)); }
        assert_eq!(fake.calls.lock().unwrap().len(), n, "the window left");
        rt.shutdown_background();
    }

    /// A commenter's window shows the project View only.
    #[gpui::test]
    async fn a_commenters_window_is_view_only(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Room").unwrap().togeda;
        let mut d = crate::panels::Doc::open(&file, "u-ben").unwrap();
        d.edit.set_project_id(PROJECT.into());
        let ben = cx.new(|_| d);
        let o = Online { api: Api::new("http://127.0.0.1:9", Credentials::dev("ben")).without_backoff(), role: "commenter".into(), handle: rt.handle().clone() };
        let weak = ben.downgrade();
        cx.spawn(async move |mut cx| { run(weak, PROJECT.into(), o, &AtomicBool::new(false), &mut cx, &|_: &App, _| {}, &|_| true).await; }).detach();
        for _ in 0..20 { cx.executor().advance_clock(Duration::from_millis(100)); cx.run_until_parked(); std::thread::sleep(Duration::from_millis(3)); if ben.read_with(cx, |d, _| d.read_only) { break; } }
        assert!(ben.read_with(cx, |d, _| d.read_only));
        rt.shutdown_background();
    }
}
