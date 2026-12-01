//! M6: the open project joins its relay room, so edits flow both ways and others' presence shows.
//!
//! The `togeda-sync` client runs on its own tokio runtime (one thread); this module turns its events into
//! GPUI updates: a remote edit re-reads the song and tells every panel (`DocEvent::Changed`), and the status
//! line says what saving is doing ("Saved", "Saving 2 changes…", "Offline").

use std::{sync::{mpsc, Arc, Mutex}, time::Duration};

use gpui::{App, Entity};
use sync::{Credentials, Event, RelayClient, RelayOptions, WsTransport};

use crate::panels::Doc;

/// How the editor reaches the room: `--online <project id> --relay <ws url> (--dev-user <name> | --token <t>)`.
#[derive(Clone, Debug)]
pub struct Online {
    pub project: String,
    pub relay: String,
    pub dev_user: Option<String>,
    pub token: Option<String>,
    pub link: Option<String>,
}

impl Online {
    fn credentials(&self) -> Credentials {
        let c = match (&self.token, &self.dev_user) {
            (Some(t), _) => Credentials::bearer(t.clone()),
            (None, Some(u)) => Credentials::dev(u.clone()),
            (None, None) => Credentials::default(),
        };
        match &self.link { Some(l) => c.with_link(l.clone()), None => c }
    }
}

/// A running connection. Dropping it leaves the room.
pub struct Collab {
    pub client: RelayClient,
    _rt: tokio::runtime::Runtime,
    status: Arc<Mutex<String>>,
    people: Arc<Mutex<Vec<String>>>,
}

impl Collab {
    /// Joins the room with the doc the editor already holds.
    pub fn start(doc: loro::LoroDoc, on: &Online, user: &str) -> anyhow::Result<(Collab, mpsc::Receiver<Event>)> {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().thread_name("collab").build()?;
        let mut o = RelayOptions::new(on.project.clone(), on.relay.clone(), on.credentials());
        o.presence = serde_json::json!({ "user": user });
        let client = {
            let _g = rt.enter();
            RelayClient::spawn(doc, o, Arc::new(WsTransport))
        };
        let (tx, rx) = mpsc::channel();
        let mut ev = client.subscribe();
        rt.spawn(async move {
            while let Ok(e) = ev.recv().await {
                if tx.send(e).is_err() { break; }
            }
        });
        Ok((Collab { client, _rt: rt, status: Arc::default(), people: Arc::default() }, rx))
    }
    /// "Saved", "Saving 2 changes…", "Offline", …
    pub fn status_text(&self) -> String { self.client.status().text() }
    /// Names of the others in the room.
    pub fn people(&self) -> Vec<String> { self.people.lock().unwrap().clone() }
    pub fn last_status(&self) -> String { self.status.lock().unwrap().clone() }
}

/// Reads who else is here from the presence the relay shares (own entry left out).
pub fn others(c: &RelayClient) -> Vec<String> {
    let me = c.me();
    let mut v: Vec<String> = c
        .presence()
        .into_iter()
        .filter(|(k, _)| *k != me)
        .map(|(k, p)| p.get("user").and_then(|u| u.as_str()).map(str::to_string).unwrap_or(k))
        .collect();
    v.sort();
    v
}

/// Joins the room and keeps the `Doc` entity in step: a remote edit refreshes everyone, and `on_status` gets the
/// status line each time connection, role or saving changes.
pub fn attach(doc: &Entity<Doc>, on: &Online, user: &str, cx: &mut App, on_status: impl Fn(String) + 'static) -> anyhow::Result<()> {
    let loro = doc.read(cx).editor().doc.clone();
    let (collab, rx) = Collab::start(loro, on, user)?;
    let doc = doc.downgrade();
    cx.spawn(async move |cx| {
        let collab = collab; // lives as long as this loop
        loop {
            cx.background_executor().timer(Duration::from_millis(40)).await;
            let mut remote = false;
            let mut status = false;
            while let Ok(e) = rx.try_recv() {
                match e {
                    Event::Doc { remote: true } => remote = true,
                    Event::Status | Event::Presence => status = true,
                    _ => {}
                }
            }
            if remote {
                let ok = doc.update(cx, |d, cx| {
                    d.edit_remote_changed();
                    d.changed(cx);
                }).is_ok();
                if !ok { break; }
            }
            if status || remote {
                let who = others(&collab.client);
                let mut s = collab.status_text();
                if !who.is_empty() { s = format!("{s} · with {}", who.join(", ")); }
                on_status(s);
            }
        }
    })
    .detach();
    Ok(())
}
