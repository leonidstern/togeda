//! What a window does with Togeda's services besides its rooms (collab.rs), once the app is connected:
//!
//! - **A mix with every named version** (B4, web main.tsx `versionMix`): a named version saved in an online project
//!   this person edits goes to the server and gets its mix, made by the app as Send for Review's is
//!   (`editor_core::version_mix`); Put Online saves one called "Put Online" in the project that went up. The Versions
//!   tab's Listen plays a version's mix to this person, read-only, as Preview does.
//! - **Download Originals** (web media/index.ts `askAbove`, OriginalsBar.tsx): the project's audio that isn't on this
//!   Mac comes down into its Audio Files; more than 2 GB waits for Download Originals on the bar over the timeline.
//!
//! The work runs on the app connection's runtime (the api's tokens come from the app); this module keeps the state in
//! `Doc::online` and the window's bar.
use crate::kit::{theme, Push, Tone};
use crate::panels::audio::LiveOf;
use crate::panels::Doc;
use editor_core::media_sync as media;
use editor_core::originals::{self as orig, Weighed};
use editor_core::session::Live;
use editor_core::share::{self, Net, Site, Standing};
use editor_core::version_mix as vm;
use editor_core::versions as logic;
use gpui::{div, prelude::*, px, App, AsyncApp, Entity, Global, SharedString};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often the server's versions and the originals are looked at again.
const EVERY: Duration = Duration::from_secs(30);

/// The window's state of all three (`Doc::online`).
#[derive(Default)]
pub struct OnlineState {
    /// The project is online under its own id and this person edits it: versions get their mix. It stays as it was
    /// while the look can't tell (offline), so a version saved then still waits for its mix.
    pub edits: bool,
    /// Versions here with a mix on the server: this Mac's id to the server's.
    pub mixes: HashMap<String, String>,
    /// Named versions saved here that still go to the server with their mix (this Mac's ids).
    pub want_mix: Vec<String>,
    /// A version's mix being made: the line in words ("“Verse done”: Uploading the mix…").
    pub making: Option<Arc<Mutex<String>>>,
    /// Listen asked on a version (this Mac's id); `listening` while its mix comes in.
    pub listen: Option<String>,
    pub listening: bool,
    /// Originals waiting for Download Originals: their hashes and size in bytes.
    pub held: Option<(Vec<String>, u64)>,
    /// Not Now: the bar stays away for this visit.
    pub not_now: bool,
    /// Download Originals was pressed; `bringing` how many came of how many.
    pub go: bool,
    pub bringing: Option<(usize, usize)>,
    /// The missing set weighed with every file ready (`orig::remember`): not weighed again until it changes. A set
    /// with a file not ready yet, or a download that failed, leaves this None so the next look asks again.
    pub seen: Option<Vec<String>>,
    /// Look now: a BLOB notice (the server finished a file) or a remote edit came in (collab.rs).
    pub look_now: bool,
    /// Plug-in settings this window already put on the server.
    pub sent_states: HashSet<String>,
    /// What the last look said about the project: online under its own id (true), only on this Mac (false), or not
    /// known yet (signed out, offline, no look yet). Quick copies are asked about only for a project that isn't
    /// known to be only here (shell/originals.rs).
    pub standing_online: Option<bool>,
}

impl OnlineState {
    /// The project's id when it may play quick copies: an online id the last look didn't find to be only on this Mac.
    /// A project made here (by the window or the `togeda` CLI) has a uuid too, so the id alone can't tell.
    pub fn quick_project(&self, id: Option<&str>) -> Option<String> {
        editor_core::quick::online_id(id).filter(|_| self.standing_online != Some(false))
    }
    /// A named version was saved here: it goes to the server with its mix when the project is online and edited here.
    pub fn saved(&mut self, id: String) { if self.edits { self.want_mix.push(id); } }
}

/// What a look's answer about the project's standing does to `edits`: an answer of "no connection" or an api error
/// changes nothing; a standing says whether this person edits the project online under its own id.
fn edits_after(prev: bool, standing: &Result<Standing, String>, project: &str) -> bool {
    match standing {
        Ok(Standing::Online { id, info }) if id == project => matches!(info.role.as_str(), "owner" | "editor"),
        Ok(_) => false,
        Err(_) => prev,
    }
}

/// The outbox is opened by one round at a time in this process (a window per tab runs `look`).
static OUTBOX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One round of the outbox (`sync::Outbox`): the old page's kept calls come in once, this project's unsent named
/// versions join (`server` is the server's list, only when this person edits it online), and what waits goes, as the
/// signed-in account. Returns the sentences for calls the server turned away.
async fn flush_outbox(client: &applink::Client, net: &Net, project: &str, queue: Option<(&[project::types::LocalVersion], &[sync::api::Version])>) -> Vec<String> {
    let _one = OUTBOX.lock().await;
    let dir = editor_core::session::default_data_dir();
    let Ok(mut ob) = sync::Outbox::open(dir.join("outbox.json")) else { return vec![] };
    let _ = ob.import_kept(&dir.join("Kept"));
    let Ok(me) = net.api.me().await else { return vec![] };
    // Without the app's state the local projects are unknown: the outbox waits for the next round.
    let Ok(state) = client.app_state().await else { return vec![] };
    let local = share::local_ids(state.get(share::LOCAL_KEY).map(String::as_str), state.get(share::REVIEW_KEY).map(String::as_str));
    if let Some((versions, server)) = queue { vm::queue_unsent(&mut ob, project, &me.id, versions, server); }
    match ob.flush(&net.api, &me.id, &|p| local.contains(p)).await {
        Ok(sent) => sent.into_iter().filter_map(|s| match s { sync::outbox::Sent::Dropped { message, .. } => Some(message), _ => None }).collect(),
        Err(_) => vec![],
    }
}

/// Projects whose Put Online just ended (their id online): the window that holds one saves a "Put Online" version.
#[derive(Default)]
struct PutOnline(Mutex<HashSet<String>>);
impl Global for PutOnline {}

/// Put Online and Share went through for `online` (the project itself, or its clean copy).
pub fn put_online(cx: &mut App, online: &str) {
    cx.default_global::<PutOnline>().0.lock().unwrap().insert(online.to_string());
    crate::collab::recheck(cx);
}

/// What the window gives `follow`.
#[derive(Clone)]
pub struct Hooks {
    pub live: LiveOf,
    /// The status line.
    pub say: Say,
    /// Files came into the app (their peaks, when it read them): the timeline draws and plays them.
    pub took: Took,
}
pub type Say = Rc<dyn Fn(&App, String)>;
pub type Took = Rc<dyn Fn(&mut App, Vec<(String, Option<project::Peaks>)>)>;

/// Runs the three for the window's doc until it is gone.
pub fn follow(doc: &Entity<Doc>, hooks: Hooks, cx: &mut App) {
    if std::env::var_os("TOGEDA_FAKE_ONLINE").is_some() { return fake(doc, cx); }
    let again = crate::collab::watch_rechecks(cx);
    let doc = doc.downgrade();
    cx.spawn(async move |cx| {
        let mut due = Instant::now();
        // The project these were read for (the window may move to a clean copy, or Stop Sharing gives it a new id).
        let mut was: Option<String> = None;
        let mut last_look = Instant::now();
        loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let Some(entity) = doc.upgrade() else { return };
            let Some(live) = cx.update(|cx| (hooks.live)(cx)) else { continue };
            let project = cx.update(|cx| entity.read(cx).edit.project_id().map(String::from)).filter(|p| share::is_uuid(p));
            let Some(project) = project else { continue };
            if was.as_deref() != Some(project.as_str()) {
                was = Some(project.clone());
                entity.update(cx, |d, _| d.online = OnlineState::default());
                due = Instant::now();
            }
            if again.swap(false, Ordering::SeqCst) { due = Instant::now(); }
            // A BLOB notice or a remote edit asks for a look now, at most every 5 s.
            if entity.update(cx, |d, _| std::mem::take(&mut d.online.look_now)) { due = due.min(last_look + Duration::from_secs(5)); }
            if Instant::now() >= due {
                due = Instant::now() + EVERY;
                last_look = Instant::now();
                look(&entity, &live, &project, &hooks, cx).await;
            }
            // Asks from the window: a version's mix, Listen, Download Originals.
            let (want, listen, go) = cx.update(|cx| {
                let o = &entity.read(cx).online;
                (o.want_mix.first().cloned().filter(|_| o.making.is_none() && o.edits), o.listen.clone().filter(|_| !o.listening), o.go && o.bringing.is_none())
            });
            if let Some(id) = want { make_mix(&entity, &live, &project, id, &hooks, cx); }
            if let Some(id) = listen { listen_to(&entity, &live, &project, id, &hooks, cx); }
            if go { bring(&entity, &live, &project, &hooks, cx); }
        }
    })
    .detach();
}

/// One look: where the project stands, the server's versions with a mix, and the originals not here.
async fn look(entity: &Entity<Doc>, live: &Arc<Live>, project: &str, hooks: &Hooks, cx: &mut AsyncApp) {
    let (client, site, p) = (live.client.clone(), Site::from_env(), project.to_string());
    let local: Vec<project::types::LocalVersion> = cx.update(|cx| entity.read(cx).versions().cloned().collect());
    let local2 = local.clone();
    let prev = cx.update(|cx| entity.read(cx).online.edits);
    let got = live.handle.spawn(async move {
        let standing = share::standing(&client, &site, &p).await;
        let net = Net::of(&site, share::credentials(&client, &site));
        let edits = edits_after(prev, &standing, &p);
        let (role, versions) = match &standing {
            Ok(Standing::Online { id, info }) if id == &p => (Some(info.role.clone()), net.api.versions(&p).await.ok()),
            _ => (None, None),
        };
        // Versions saved here that the server lacks go up through the outbox, whatever happens to their mix.
        let queue = versions.as_deref().filter(|_| standing.is_ok() && edits).map(|v| (local2.as_slice(), v));
        let dropped = flush_outbox(&client, &net, &p, queue).await;
        let standing_online = match &standing {
            Ok(Standing::Online { id, .. }) => Some(id == &p),
            Ok(Standing::Local { .. }) => Some(false),
            _ => None,
        };
        (role, versions, edits, dropped, standing_online)
    }).await;
    let Ok((role, versions, edits, dropped, standing_online)) = got else { return };
    if let Some(line) = dropped.into_iter().next() { cx.update(|cx| (hooks.say)(cx, line)); }
    let put_online = edits && cx.update(|cx| cx.default_global::<PutOnline>().0.lock().unwrap().remove(project));
    entity.update(cx, |d, cx| {
        d.online.edits = edits;
        if standing_online.is_some() { d.online.standing_online = standing_online; }
        if let Some(v) = &versions { d.online.mixes = vm::with_mix(&local, v); }
        if put_online {
            // The project that went up gets its first mix with a named version, so its link plays something.
            if logic::save_named(&mut d.edit, vm::PUT_ONLINE).is_ok() {
                if let Some(v) = d.versions().filter(|v| v.name.as_deref() == Some(vm::PUT_ONLINE)).max_by(|a, b| a.at.total_cmp(&b.at)) { let id = v.id.clone(); d.online.saved(id); }
                d.changed(cx);
            }
        }
        cx.notify();
    });
    if role.is_some() {
        originals(entity, live, project, hooks, cx).await;
        media_pass(entity, live, project, edits, hooks, cx).await;
    }
}

/// The files the project plays that the app doesn't have, weighed by the api's status: small enough, or said yes to
/// before, they come down now; else the bar asks.
async fn originals(entity: &Entity<Doc>, live: &Arc<Live>, project: &str, hooks: &Hooks, cx: &mut AsyncApp) {
    let (song, folder) = cx.update(|cx| { let d = entity.read(cx); (d.song.clone(), d.folder()) });
    let have: HashSet<String> = live.frames.lock().unwrap().keys().cloned().collect();
    let mut missing: Vec<String> = song.clips.iter().filter_map(|c| c.blob.clone()).chain(song.session.clips.iter().filter_map(|c| c.blob.clone()))
        .filter(|h| h.len() == 64 && !have.contains(h)).collect();
    missing.sort();
    missing.dedup();
    let seen = cx.update(|cx| entity.read(cx).online.seen.clone());
    if missing.is_empty() || seen.as_ref() == Some(&missing) { return; }
    let all = missing.clone();
    // Files in Audio Files the app wasn't told about (they came after the window opened) aren't fetched again.
    let dirs = vec![folder.join("Audio Files")];
    let here = cx.background_executor().spawn(async move { share::audio_index(&dirs) }).await;
    let missing: Vec<String> = missing.into_iter().filter(|h| !here.contains_key(h)).collect();
    let wanted = all.clone();
    let already: Vec<std::path::PathBuf> = here.iter().filter(|(h, _)| wanted.contains(*h)).map(|(_, (p, _))| p.clone()).collect();
    if !already.is_empty() { take_in(live, already, song.rate, hooks, cx).await; }
    if missing.is_empty() { return; }
    let (client, site, p, hs) = (live.client.clone(), Site::from_env(), project.to_string(), missing.clone());
    let got = live.handle.spawn(async move {
        let api = sync::Api::new(site.api.clone(), share::credentials(&client, &site));
        let status = api.blob_status(&p, &hs).await;
        let yes = client.app_state().await.ok().map(|s| orig::ok_has(s.get(orig::OK_KEY).map(String::as_str), &p)).unwrap_or(false);
        status.map(|s| (s, yes))
    }).await;
    let Ok(Ok((status, yes))) = got else { return }; // asked again next look (`seen` stays as it was)
    // Only a set whose files are all ready is settled; a file still uploading or verifying is asked about again.
    entity.update(cx, |d, _| d.online.seen = orig::remember(&all, &status));
    match orig::weigh(&missing, &status, yes) {
        Weighed::Nothing => {}
        Weighed::Go(hashes) => entity.update(cx, |d, cx| { d.online.held = Some((hashes, 0)); d.online.go = true; cx.notify(); }),
        Weighed::Ask { hashes, bytes } => entity.update(cx, |d, cx| { d.online.held = Some((hashes, bytes)); cx.notify(); }),
    }
}

/// Audio and plug-in settings in step with the server: files the project plays that it has no record of go up from
/// Audio Files (an editor's; also the page's pending "upload:" items), settings the inserts use go up, and settings a
/// remote edit pointed at that this Mac lacks come down (then the chains are read again through `changed`).
async fn media_pass(entity: &Entity<Doc>, live: &Arc<Live>, project: &str, edits: bool, _hooks: &Hooks, cx: &mut AsyncApp) {
    let (song, folder, states, sent) = cx.update(|cx| {
        let d = entity.read(cx);
        (d.song.clone(), d.folder(), d.edit.plugin_states().clone(), d.online.sent_states.clone())
    });
    let fetch = media::missing_states(&song, &states);
    let put: Vec<(String, Vec<u8>)> = if edits { media::unsent_states(&song, &states, &sent).into_iter().filter_map(|h| states.get(&h).map(|b| (h, b.clone()))).collect() } else { vec![] };
    let used = if edits { media::used_blobs(&song) } else { vec![] };
    let kept = if edits { media::kept_uploads(&editor_core::session::default_data_dir().join("Kept"), project) } else { vec![] };
    if fetch.is_empty() && put.is_empty() && used.is_empty() && kept.is_empty() { return; }
    let (client, site, p, dirs) = (live.client.clone(), Site::from_env(), project.to_string(), vec![folder.join("Audio Files")]);
    let job = live.handle.spawn(async move {
        let net = Net::of(&site, share::credentials(&client, &site));
        let fetched = media::fetch_states(&net, &p, &fetch).await;
        let put_ok = media::put_states(&net, &p, put).await;
        let mut done = vec![];
        let mut candidates = used;
        candidates.extend(kept.iter().map(|(h, _)| h.clone()));
        candidates.sort();
        candidates.dedup();
        if !candidates.is_empty() {
            if let Ok(status) = net.api.blob_status(&p, &candidates).await {
                let need = media::to_upload(&candidates, &status);
                let index = tokio::task::spawn_blocking(move || share::audio_index(&dirs)).await.unwrap_or_default();
                // On the server already, or just sent: the page's pending item for it is done.
                done.extend(candidates.iter().filter(|h| status.contains_key(*h)).cloned());
                done.extend(media::upload_files(&net, &p, &need, &index).await.done);
            }
        }
        for (h, file) in &kept { if done.contains(h) { let _ = std::fs::remove_file(file); } }
        (fetched, put_ok, done.len())
    }).await;
    let Ok((fetched, put_ok, _)) = job else { return };
    entity.update(cx, |d, cx| {
        d.online.sent_states.extend(put_ok);
        if !fetched.is_empty() { d.edit.add_plugin_states(fetched); d.changed(cx); }
    });
}

/// Files now in Audio Files go into the app (as an import does), then the timeline plays and draws them.
async fn take_in(live: &Arc<Live>, paths: Vec<std::path::PathBuf>, rate: f64, hooks: &Hooks, cx: &mut AsyncApp) {
    let mut peaks = vec![];
    for p in paths {
        let at = p.clone();
        let Ok(bytes) = cx.background_executor().spawn(async move { std::fs::read(at) }).await else { continue };
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if let Ok((h, _, pk)) = live.clone().import(name, bytes, if rate > 0.0 { rate } else { 48000.0 }).await { peaks.push((h, pk)); }
    }
    cx.update(|cx| (hooks.took)(cx, peaks));
}

/// Download Originals (or a small enough set): each held file into Audio Files, into the app, onto the timeline.
fn bring(entity: &Entity<Doc>, live: &Arc<Live>, project: &str, hooks: &Hooks, cx: &mut AsyncApp) {
    let Some((hashes, _)) = cx.update(|cx| entity.read(cx).online.held.clone()) else { return entity.update(cx, |d, _| d.online.go = false) };
    let (song, folder) = cx.update(|cx| { let d = entity.read(cx); (d.song.clone(), d.folder()) });
    let total = hashes.len();
    entity.update(cx, |d, cx| { d.online.bringing = Some((0, total)); cx.notify(); });
    let names: HashMap<String, String> = hashes.iter().map(|h| (h.clone(), editor_core::quick::file_name(&song, h))).collect();
    let (client, site, p, dir) = (live.client.clone(), Site::from_env(), project.to_string(), folder.join("Audio Files"));
    let came: Arc<Mutex<Vec<std::path::PathBuf>>> = Arc::default();
    let c2 = came.clone();
    let job = live.handle.spawn(async move {
        let net = Net::of(&site, share::credentials(&client, &site));
        orig::bring(&net, &p, &hashes, &names, &dir, move |_, path| c2.lock().unwrap().push(path.to_path_buf())).await
    });
    let (weak, live, hooks, rate) = (entity.downgrade(), live.clone(), hooks.clone(), song.rate);
    cx.spawn(async move |cx| {
        // Each file goes into the app as it lands, so the project plays it at once.
        let mut done = 0;
        loop {
            let finished = job.is_finished();
            let landed: Vec<std::path::PathBuf> = std::mem::take(&mut *came.lock().unwrap());
            if !landed.is_empty() {
                done += landed.len();
                take_in(&live, landed, rate, &hooks, cx).await;
                if weak.update(cx, |d, cx| { d.online.bringing = Some((done, total)); cx.notify(); }).is_err() { return; }
            }
            if finished { break; }
            cx.background_executor().timer(Duration::from_millis(400)).await;
        }
        let failed = job.await.unwrap_or_default();
        let line = if failed.is_empty() { format!("Downloaded the originals: {}.", files(done)) }
            else { format!("Downloaded {} of the originals. Couldn't download {}.", files(done), failed.join(", ")) };
        let retry = !failed.is_empty();
        let _ = weak.update(cx, |d, cx| {
            d.online.bringing = None; d.online.go = false; d.online.held = None;
            if retry { d.online.seen = None; } // a failed download is looked at again
            cx.notify();
        });
        cx.update(|cx| (hooks.say)(cx, line));
    }).detach();
}

/// The person's yes on the bar: kept for this project in the app's state, then the originals come down.
pub fn download(doc: &Entity<Doc>, live: Option<Arc<Live>>, cx: &mut App) {
    let project = doc.read(cx).edit.project_id().map(String::from);
    doc.update(cx, |d, cx| { d.online.go = true; cx.notify(); });
    if let (Some(l), Some(p)) = (live, project) {
        let c = l.client.clone();
        l.handle.spawn(async move {
            let now = c.app_state().await.ok().and_then(|s| s.get(orig::OK_KEY).cloned());
            let _ = c.app_state_set(orig::OK_KEY, Some(orig::ok_with(now.as_deref(), &p))).await;
        });
    }
}

/// A named version's mix: the version goes to the server, the app makes the mix, it goes up onto the version.
fn make_mix(entity: &Entity<Doc>, live: &Arc<Live>, project: &str, id: String, hooks: &Hooks, cx: &mut AsyncApp) {
    let line = Arc::new(Mutex::new(String::new()));
    let (v, song, name) = cx.update(|cx| {
        let d = entity.read(cx);
        (d.versions().find(|v| v.id == id).cloned(), d.song.clone(), d.name().to_string())
    });
    entity.update(cx, |d, cx| { d.online.want_mix.retain(|x| x != &id); if v.is_some() { d.online.making = Some(line.clone()); } cx.notify(); });
    let Some(v) = v else { return };
    let vname = v.name.clone().unwrap_or_default();
    if song.clips.is_empty() { return entity.update(cx, |d, _| d.online.making = None); }
    let (weak, live, hooks, project) = (entity.downgrade(), live.clone(), hooks.clone(), project.to_string());
    cx.spawn(async move |cx| {
        let set = |t: String| *line.lock().unwrap() = format!("“{vname}”: {t}");
        set("Making the mix…".into());
        // The mix: a float WAV for the levels and the AAC copy for listening, made by the app (Send for Review's).
        let mut eo = crate::panels::export::ExportOpts::new(&song);
        eo.kind = crate::panels::export::Kind::Mix;
        eo.format = crate::panels::export::Format::Float32;
        eo.m4a = true;
        let job = eo.job(&name, None);
        let l2 = line.clone();
        let vn = vname.clone();
        let progress = Rc::new(move |p: f64| *l2.lock().unwrap() = format!("“{vn}”: Making the mix… {:.0}%", p * 100.0));
        let cancel = Arc::new(AtomicBool::new(false));
        let done = crate::mix_render::render_in_app(live.clone(), song.clone(), job, eo.printed, false, cancel, progress, cx).await;
        let made = done.and_then(|d| { let m = editor_core::review::made_files(&d); if m.is_err() { editor_core::review::clean_files(&d); } m });
        let result: Result<String, String> = match made {
            Err(e) => Err(e),
            Ok((wav, m4a)) => {
                set("Reading the mix…".into());
                let (w2, m2) = (wav.clone(), m4a.clone());
                let mix = cx.background_executor().spawn(async move { editor_core::review::prepare(&w2, &m2) }).await;
                let r = match mix {
                    Err(e) => Err(e),
                    Ok(mix) => {
                        let (client, site, base, st) = (live.client.clone(), Site::from_env(), editor_core::review::base_info(&song), line.clone());
                        let vn = vname.clone();
                        let job = live.handle.spawn(async move {
                            let net = Net::of(&site, share::credentials(&client, &site));
                            let server = vm::save_on_server(&net, &project, &v).await?;
                            vm::send(&net, &project, &server, &mix, &base, move |t| *st.lock().unwrap() = format!("“{vn}”: {t}")).await.map(|_| server)
                        });
                        job.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.text()))
                    }
                };
                // A version's mix isn't an export: the files go once the server has it.
                for f in [&wav, &m4a] { let _ = std::fs::remove_file(f); }
                r
            }
        };
        let said = match &result { Ok(_) => format!("“{vname}” has its mix for listening."), Err(e) => vm::failed_line(&vname, e.trim_end_matches('.')) };
        let _ = weak.update(cx, |d, cx| {
            d.online.making = None;
            if let Ok(server) = result { d.online.mixes.insert(id.clone(), server); }
            cx.notify();
        });
        cx.update(|cx| (hooks.say)(cx, said));
    }).detach();
}

/// Listen: the version's mix comes in (kept by its hash in the app's data folder), into the app, and plays to this
/// person as a one-track project in the place of the version's Preview.
fn listen_to(entity: &Entity<Doc>, live: &Arc<Live>, project: &str, id: String, hooks: &Hooks, cx: &mut AsyncApp) {
    let (server, name, bpm) = cx.update(|cx| {
        let d = entity.read(cx);
        (d.online.mixes.get(&id).cloned(), d.versions().find(|v| v.id == id).and_then(|v| v.name.clone()).unwrap_or_default(), d.song.bpm)
    });
    let Some(server) = server else { return entity.update(cx, |d, _| d.online.listen = None) };
    entity.update(cx, |d, cx| { d.online.listening = true; cx.notify(); });
    let (weak, live, hooks) = (entity.downgrade(), live.clone(), hooks.clone());
    let (client, site, p, dir) = (live.client.clone(), Site::from_env(), project.to_string(), editor_core::session::default_data_dir().join("Mixes"));
    cx.spawn(async move |cx| {
        let job = live.handle.spawn(async move {
            let net = Net::of(&site, share::credentials(&client, &site));
            vm::fetch_mix(&net, &p, &server, &dir).await
        });
        let got = job.await.map_err(|e| e.to_string()).and_then(|r| r);
        let got = match got {
            Ok((path, hash, _)) => {
                let bytes = cx.background_executor().spawn(async move { std::fs::read(path) }).await.map_err(|e| e.to_string());
                match bytes {
                    Ok(b) => live.clone().import(format!("{name}.m4a"), b, 48000.0).await.map_err(|e| e.to_string()).map(|(h, frames, pk)| (h, frames, pk, hash)),
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        };
        let line = match got {
            Ok((h, frames, pk, _)) => {
                cx.update(|cx| (hooks.took)(cx, vec![(h.clone(), pk)]));
                let (song, tl) = vm::listen_song(&h, frames, bpm);
                let _ = weak.update(cx, |d, cx| {
                    d.hear_before = None;
                    d.preview = Some(logic::Preview { id: format!("{LISTEN}{id}"), name: format!("the mix of “{name}”"), song, tl });
                    d.last_step = Some(format!("Listening to the mix of “{name}”"));
                    d.changed(cx);
                });
                None
            }
            Err(e) => Some(format!("Couldn't play the mix of “{name}”: {e}.")),
        };
        let _ = weak.update(cx, |d, cx| { d.online.listen = None; d.online.listening = false; cx.notify(); });
        if let Some(l) = line { cx.update(|cx| (hooks.say)(cx, l)); }
    }).detach();
}

/// A Preview's id when it is Listen's (the banner shows Back only).
pub const LISTEN: &str = "listen:";

/// The bar over the timeline while originals wait for Download Originals, or come down.
pub fn originals_bar(doc: &Entity<Doc>, live: LiveOf, cx: &App) -> Option<gpui::AnyElement> {
    let o = &doc.read(cx).online;
    let text: SharedString = match (o.bringing, &o.held) {
        (Some((n, total)), _) => format!("Downloading the originals: {n} of {}…", files(total)).into(),
        (None, Some((hashes, bytes))) if !o.go && !o.not_now => orig::bar_text(*bytes, hashes.len()).into(),
        _ => return None,
    };
    let asking = o.bringing.is_none();
    let (d1, d2) = (doc.clone(), doc.clone());
    Some(
        div().id("originals-bar").flex().flex_none().flex_wrap().items_center().gap(theme::sp(2.5)).px(theme::sp(3.)).py(theme::sp(1.5))
            .bg(theme::c(theme::FILL_2)).border_b_1().border_color(theme::c(theme::EDGE)).text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG))
            .child(div().flex_1().min_w_0().child(text))
            .when(asking, |d| d
                .child(Push::new("originals-download", "Download Originals").small().tone(Tone::Main).on_click(move |_, _, cx| { let l = live(cx); download(&d1, l, cx); }))
                .child(Push::new("originals-later", "Not Now").small().on_click(move |_, _, cx| d2.update(cx, |d, cx| { d.online.not_now = true; cx.notify(); }))))
            .into_any_element(),
    )
}

/// `TOGEDA_FAKE_ONLINE`: what the services would bring, made up, for screen checks with no app or services (2.4 GB
/// of originals held, the newest named version with a mix).
fn fake(doc: &Entity<Doc>, cx: &mut App) {
    doc.update(cx, |d, cx| {
        d.online.held = Some((vec!["a".repeat(64), "b".repeat(64), "c".repeat(64)], 2_400_000_000));
        d.online.edits = true;
        if d.versions().all(|v| v.kind != "named") { let _ = logic::save_named(&mut d.edit, "Verse done"); }
        let newest = d.versions().rfind(|v| v.kind == "named").map(|v| v.id.clone());
        if let Some(id) = newest { d.online.mixes.insert(id, "fake".into()); }
        cx.notify();
    });
}

fn files(n: usize) -> String { if n == 1 { "1 file".into() } else { format!("{n} files") } }

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn doc(cx: &mut TestAppContext) -> (Entity<Doc>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        (cx.new(|_| Doc::open(&file, "anna").unwrap()), dir)
    }

    #[gpui::test]
    fn the_bar_asks_until_download_or_not_now(cx: &mut TestAppContext) {
        let (d, _dir) = doc(cx);
        let none: LiveOf = Rc::new(|_| None);
        cx.update(|cx| assert!(originals_bar(&d, none.clone(), cx).is_none(), "nothing held, no bar"));
        d.update(cx, |d, _| d.online.held = Some((vec!["a".repeat(64)], 3_000_000_000)));
        cx.update(|cx| assert!(originals_bar(&d, none.clone(), cx).is_some(), "held: the bar asks"));
        cx.update(|cx| download(&d, None, cx));
        assert!(d.read_with(cx, |d, _| d.online.go));
        cx.update(|cx| assert!(originals_bar(&d, none.clone(), cx).is_none(), "going: no question"));
        d.update(cx, |d, _| { d.online.bringing = Some((1, 3)); });
        cx.update(|cx| assert!(originals_bar(&d, none.clone(), cx).is_some(), "coming down: the bar counts"));
        d.update(cx, |d, _| { d.online.bringing = None; d.online.go = false; d.online.not_now = true; });
        cx.update(|cx| assert!(originals_bar(&d, none, cx).is_none(), "Not Now hides it"));
    }

    #[test]
    fn a_look_that_cannot_tell_leaves_edits_as_they_were() {
        let info = |role: &str| sync::api::ProjectInfo { id: "p".into(), name: "x".into(), owner: "o".into(), role: role.into(), me: None, people: vec![], invites: None, link: None };
        let on = |id: &str, role: &str| Ok(Standing::Online { id: id.into(), info: info(role) });
        assert!(edits_after(true, &Err("offline".into()), "p"), "offline: still an editor's");
        assert!(!edits_after(false, &Err("offline".into()), "p"));
        assert!(edits_after(false, &on("p", "owner"), "p"));
        assert!(!edits_after(true, &on("p", "commenter"), "p"));
        assert!(!edits_after(true, &on("copy", "owner"), "p"), "a clean copy is another project");
        assert!(!edits_after(true, &Ok(Standing::Local { locked: false }), "p"));
    }

    #[gpui::test]
    fn a_version_saved_offline_in_an_online_project_still_waits_for_its_mix(cx: &mut TestAppContext) {
        let (d, _dir) = doc(cx);
        // The project was seen online (edits true); a look then fails offline and leaves it so.
        d.update(cx, |d, _| d.online.edits = true);
        d.update(cx, |d, _| { d.online.edits = edits_after(d.online.edits, &Err("offline".into()), "p"); d.online.saved("v3".into()); });
        assert_eq!(d.read_with(cx, |d, _| d.online.want_mix.clone()), vec!["v3".to_string()]);
    }

    #[gpui::test]
    fn a_named_version_waits_for_its_mix_only_when_the_project_is_online(cx: &mut TestAppContext) {
        let (d, _dir) = doc(cx);
        d.update(cx, |d, _| d.online.saved("v1".into()));
        assert!(d.read_with(cx, |d, _| d.online.want_mix.is_empty()), "only here: no mix");
        d.update(cx, |d, _| { d.online.edits = true; d.online.saved("v2".into()); });
        assert_eq!(d.read_with(cx, |d, _| d.online.want_mix.clone()), vec!["v2".to_string()]);
    }
}
