//! An online project's window joins its relay rooms (the web's sync/client.ts), so edits and comments flow both ways
//! and others' presence shows.
//!
//! A project is online in this window when it went up with its history (or was opened as an online project): its id
//! is the online project's, and the person signed in to Share can open it (`editor_core::share::rooms`). A clean copy
//! shared from it is another project, so its original stays here alone.
//!
//! The `togeda-sync` clients run on the app connection's runtime (their sign-in tokens come from the app); this
//! module turns their events into GPUI updates: a remote edit re-reads the song and tells every panel
//! (`DocEvent::Changed`, which also saves the file), and the status line says what saving is doing ("Saved",
//! "Saving 2 changes…", "Offline").

use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use gpui::{App, AsyncApp, Entity, Global, WeakEntity};
use sync::{Event, RelayClient};
use tokio::sync::broadcast::error::RecvError;

use editor_core::presence::{self, Mine, Outgoing, Person};
use editor_core::session::Live;
use editor_core::share::{self, Rooms, Site};

use crate::panels::Doc;

/// Every window's flag, set when its project may have just gone online (Put Online and Share, a sign-in): each
/// window still waiting checks again.
#[derive(Default)]
struct Rechecks(Arc<Mutex<Vec<Weak<AtomicBool>>>>);
impl Global for Rechecks {}

/// Asks every window not yet in its rooms to check again whether its project is online.
pub fn recheck(cx: &App) {
    if let Some(r) = cx.try_global::<Rechecks>() {
        let mut v = r.0.lock().unwrap();
        v.retain(|w| w.upgrade().map(|f| f.store(true, Ordering::SeqCst)).is_some());
    }
}

/// A flag set by each `recheck` (online.rs looks again then too).
pub fn watch_rechecks(cx: &mut App) -> Arc<AtomicBool> {
    let again = Arc::new(AtomicBool::new(false));
    cx.default_global::<Rechecks>().0.lock().unwrap().push(Arc::downgrade(&again));
    again
}

/// Waits after a failed look (no network, the api down): 30 s, then 60 s, at most 5 tries until the next recheck.
const RETRY: [u64; 5] = [30, 60, 60, 60, 60];

/// Names of the others in the project's room, from the presence the relay shares (own entry left out).
pub fn others(c: &RelayClient) -> Vec<String> {
    let me = c.me();
    let mut v: Vec<String> = c
        .presence()
        .into_iter()
        .filter(|(k, _)| *k != me)
        .map(|(k, p)| p.get("user").and_then(|u| u.as_str()).filter(|u| !u.is_empty()).map(str::to_string).unwrap_or(k))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The status line: "Saved", "Saving 2 changes…", "Offline", with who else is here.
pub fn line(c: &RelayClient) -> String {
    let who = others(c);
    let s = c.status().text();
    if who.is_empty() { s } else { format!("{s} · with {}", who.join(", ")) }
}

/// What the window gives its room: what it shows of itself (`mine`, asked about every 40 ms) and what to do with
/// the others in the room (`crowd`, on every change).
pub struct Presence {
    pub mine: Box<dyn Fn(&App) -> Option<Mine>>,
    pub crowd: Box<dyn Fn(&mut App, Vec<Person>)>,
}

/// Watches for the app's connection, then joins the open project's rooms if it is online; checks again after each
/// `recheck`. `say` gets the status line.
pub fn follow(doc: &Entity<Doc>, live: impl Fn(&App) -> Option<Arc<Live>> + 'static, cx: &mut App, say: impl Fn(&App, String) + 'static, presence: Presence) {
    let again = Arc::new(AtomicBool::new(false));
    cx.default_global::<Rechecks>().0.lock().unwrap().push(Arc::downgrade(&again));
    let doc = doc.downgrade();
    cx.spawn(async move |cx| {
        // The first look once the app is connected; then after a recheck, or a while after a failed look.
        let (mut due, mut failed): (Option<Instant>, usize) = (Some(Instant::now()), 0);
        loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if doc.upgrade().is_none() { return; } // the window is gone
            let Some(live) = cx.update(|cx| live(cx)) else { continue };
            if again.swap(false, Ordering::SeqCst) { (due, failed) = (Some(Instant::now()), 0); }
            if !due.is_some_and(|t| Instant::now() >= t) { continue; }
            due = None;
            let Ok(project) = doc.read_with(cx, |d, _| d.edit.project_id().map(String::from)) else { return };
            let Some(project) = project.filter(|p| share::is_uuid(p)) else { continue };
            let (client, site, asked) = (live.client.clone(), Site::from_env(), project.clone());
            let rooms = live.handle.spawn(async move { share::rooms(&client, &site, &asked).await }).await;
            let Ok(Some(rooms)) = rooms else {
                // Not online, or the look failed: look again later (an answer of "local" costs one call a minute).
                due = RETRY.get(failed).map(|s| Instant::now() + Duration::from_secs(*s));
                failed += 1;
                continue;
            };
            let Some(entity) = doc.upgrade() else { return };
            // The window may have moved to another project (a clean copy) while it asked: ask again for that one.
            if cx.update(|cx| entity.read(cx).edit.project_id() != Some(project.as_str())) { due = Some(Instant::now()); continue; }
            let joined = cx.update(|cx| join(&entity, rooms, &live, cx));
            drop(entity);
            run(doc.clone(), project, joined, cx, &say, &presence).await;
            return; // one room per window: the window ends with it
        }
    })
    .detach();
}

/// The two clients of a window in its rooms, and their events (`true`: the project's room).
struct Joined {
    song: RelayClient,
    comments: Option<RelayClient>,
    events: mpsc::Receiver<(bool, Event)>,
    handle: tokio::runtime::Handle,
}

/// Starts the clients on the app connection's runtime with the docs the window holds.
fn join(doc: &Entity<Doc>, rooms: Rooms, live: &Live, cx: &App) -> Joined {
    let d = doc.read(cx);
    let (song_doc, notes_doc) = (d.edit.ed.doc.clone(), d.edit.ed.comments.clone());
    let Rooms { mut song, mut comments } = rooms;
    let (dir, id) = (editor_core::session::default_data_dir(), d.edit.project_id().unwrap_or_default().to_string());
    song.adopted_peers = share::own_peers_in(&song_doc, &dir, &id);
    let _in = live.handle.enter();
    let song = RelayClient::spawn(song_doc, song, Arc::new(sync::WsTransport));
    let comments = notes_doc.map(|n| {
        comments.adopted_peers = share::own_peers_in(&n, &dir, &format!("{id}-comments"));
        RelayClient::spawn(n, comments, Arc::new(sync::WsTransport))
    });
    let (tx, events) = mpsc::channel();
    for (is_song, c) in std::iter::once((true, &song)).chain(comments.iter().map(|c| (false, c))) {
        let (tx, mut ev) = (tx.clone(), c.subscribe());
        live.handle.spawn(async move {
            loop {
                let e = match ev.recv().await {
                    Ok(e) => e,
                    // Missed events: read the doc again to be sure nothing remote is left out.
                    Err(RecvError::Lagged(_)) => Event::Doc { remote: true },
                    Err(RecvError::Closed) => break,
                };
                if tx.send((is_song, e)).is_err() { break; }
            }
        });
    }
    Joined { song, comments, events, handle: live.handle.clone() }
}

/// Keeps the doc in step with the rooms until the window's doc is gone, then leaves them.
async fn run(doc: WeakEntity<Doc>, project: String, j: Joined, cx: &mut AsyncApp, say: &impl Fn(&App, String), presence: &Presence) {
    cx.update(|cx| say(cx, line(&j.song)));
    // The clients start before their events are subscribed: the first pass reads the doc once anyway, so a
    // remote merge in that gap isn't left out (and the window saves what the join brought in).
    let mut first = true;
    let (mut out, mut crowd) = (Outgoing::default(), true);
    loop {
        cx.background_executor().timer(Duration::from_millis(40)).await;
        // The window's project got another id (Stop Sharing made it local again): leave the rooms.
        if doc.read_with(cx, |d, _| d.edit.project_id() != Some(project.as_str())).unwrap_or(true) { break; }
        let (mut remote, mut status, mut old, mut blob) = (std::mem::take(&mut first), false, false, false);
        while let Ok((is_song, e)) = j.events.try_recv() {
            match e {
                Event::Doc { remote: true } => remote = true,
                Event::Status => status = true,
                Event::Presence if is_song => { status = true; crowd = true; }
                Event::NeedReload => old = true,
                // The server finished a file (media-jobs): a clip waiting for it can come down now (online.rs).
                Event::Blob(_) => blob = true,
                _ => {}
            }
        }
        if remote {
            // A remote edit may point at files and settings this Mac lacks: online.rs looks soon.
            if doc.update(cx, |d, cx| { d.edit_remote_changed(); d.online.look_now = true; d.changed(cx); }).is_err() { break; }
        } else if blob {
            if doc.update(cx, |d, _| d.online.look_now = true).is_err() { break; }
        } else if doc.upgrade().is_none() {
            break;
        }
        // Our own place goes out (throttled here and again by the client), and the others' come in.
        if let Some(m) = cx.update(|cx| (presence.mine)(cx)) {
            if let Some(p) = out.next(&m, Instant::now()) { j.song.set_presence(p); }
        }
        if std::mem::take(&mut crowd) {
            let people = presence::people(&j.song.presence(), &j.song.me());
            let _ = doc.read_with(cx, |d, _| d.peers.remember(&people));
            cx.update(|cx| (presence.crowd)(cx, people));
        }
        if old {
            cx.update(|cx| say(cx, "This Togeda is older than its services. Update Togeda to keep working together.".into()));
        } else if status || remote {
            cx.update(|cx| say(cx, line(&j.song)));
        }
    }
    let Joined { song, comments, handle, .. } = j;
    handle.spawn(async move {
        song.close(Duration::from_secs(1)).await;
        if let Some(c) = comments { c.close(Duration::from_secs(1)).await; }
    });
}
