//! A plug-in card's sound line (web ui/Surf.tsx; Leo 2026-11-30, preset surfing): ‹ name ▾ › under the card's title.
//! ‹ and › play the previous and next sound, the name opens the list (Claude, Library, Its Presets, Mine, and Before
//! surfing on top) with a search field. Every step plays only for this person (the app's `setState` into the plug-in
//! that plays; the project never changes meanwhile and an open plug-in window's reads are ignored); Keep puts the
//! sound in the project as one Undo step and Back plays what was there. In the list ↑ ↓ play the next sound, Return
//! keeps it, Esc goes back, and a click outside keeps it. What needs no app is in editor_core::surf.
use crate::kit::ScrollBar;
use super::devices::DevicePanel;
use crate::kit::{theme, FieldEvent, Seg, TextField};
use editor_core::surf::{self, Item, Played, Src, Surfs};
use editor_core::{offers, window_settings as ws};
use gpui::{
    anchored, deferred, div, point, prelude::*, px, AnyElement, Context, Entity, MouseButton, MouseDownEvent, SharedString, Subscription,
    Window,
};
use project::types::{FxSlot, Track};
use std::collections::{BTreeMap, BTreeSet};

/// A source's list, read once per plug-in (Its Presets) or product (Library) for the app's life.
#[derive(Clone, Debug)]
enum Listed { Loading, Ready(Vec<Item>), Failed(String) }

/// The list popup: which slot, which source, which folder (None: the folders), where it opened.
#[derive(Clone, Debug)]
pub struct Open { track: String, key: String, src: Src, folder: Option<String>, at: (f32, f32) }

pub struct SurfUi {
    pub surfs: Surfs,
    lists: BTreeMap<String, Listed>,
    /// The source ‹ › step through, per slot (the one last opened in its list).
    last: BTreeMap<(String, String), Src>,
    pub open: Option<Open>,
    pub search: Entity<TextField>,
    query: String,
    /// A step waiting for its list to arrive (track, key, direction).
    pending: Option<(String, String, i32)>,
    /// The line's words while a step fails ("Omnisphere didn't take that").
    pub says: BTreeMap<(String, String), String>,
}

impl SurfUi {
    pub fn new(cx: &mut Context<DevicePanel>) -> Self {
        let search = cx.new(|cx| TextField::new("Search sounds", cx));
        SurfUi { surfs: Surfs::default(), lists: BTreeMap::new(), last: BTreeMap::new(), open: None, search, query: String::new(), pending: None, says: BTreeMap::new() }
    }
    pub fn subscribe(&self, cx: &mut Context<DevicePanel>) -> Subscription {
        cx.subscribe(&self.search, |this: &mut DevicePanel, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Changed(q) => this.surf.query = q.clone(),
                FieldEvent::Submit(_) => this.surf_close(true, cx),
                FieldEvent::Cancel => this.surf_close(false, cx),
            }
            cx.notify();
        })
    }
}

fn list_key(src: Src, s: &FxSlot, library: bool) -> Option<String> {
    match src {
        Src::Own => Some(format!("own:{}", s.plugin)),
        Src::Lib => surf::product_of(s, library).map(|p| format!("lib:{p}")),
        _ => None,
    }
}
/// The folder shown as words: "Core Library › Keys › Electric Piano".
fn folder_words(f: &str) -> String { f.split('/').filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" › ") }
const MAX_ROWS: usize = 400;
const LIST_H: f32 = 260.0; // ds-ok: the list shows about ten sounds
const NAME_BASIS: f32 = 120.0; // ds-ok: ‹ name › before Keep and Back wrap (basis-[120px])
const PANEL_W: f32 = crate::kit::theme::P_PANEL_SM;

/// The parameters as the kept values the plug-in reports (0..1).
fn values(params: &[applink::msg::ParamInfo]) -> BTreeMap<String, f64> { params.iter().map(|p| (p.id.clone(), p.v.clamp(0.0, 1.0))).collect() }

impl DevicePanel {
    /// Adds `p` as `add_at` does and, given a sound from inside its row in the browser (Library, Its Presets), puts
    /// that sound in once the app plays the new plug-in: the card's sound line's step, then its Keep (one Undo step
    /// after the Add; Leo 2026-12-02, option 5 of the browser variants).
    pub fn add_with_sound(&mut self, p: &applink::msg::PluginDesc, index: Option<usize>, sound: Option<Item>, cx: &mut Context<Self>) -> Result<(), String> {
        let track = self.track(cx).map(|t| t.id.clone());
        if let Err(why) = self.add_at(p, index, cx) {
            self.doc.update(cx, |d, cx| { d.last_step = Some(why.clone()); cx.notify() });
            return Err(why);
        }
        if let (Some(item), Some(track), Some(key)) = (sound, track, self.sel.first().cloned()) { self.sound_when_ready(track, key, item, cx); }
        Ok(())
    }
    fn sound_when_ready(&mut self, track: String, key: String, item: Item, cx: &mut Context<Self>) {
        let wait = std::time::Duration::from_millis(200);
        cx.spawn(async move |this, cx| {
            let say = |this: &gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp, why: String| {
                let _ = this.update(cx, |p, cx| { p.doc.update(cx, |d, cx| { d.last_step = Some(why); cx.notify() }); });
            };
            // The app makes the plug-in first (its helper, its settings): up to 30 s.
            let mut live = None;
            for _ in 0..150 {
                match this.update(cx, |p, cx| if p.runs(&track, &key, cx) { p.live.as_ref().and_then(|f| f(cx)) } else { None }) {
                    Err(_) => return,
                    Ok(Some(l)) => { live = Some(l); break; }
                    Ok(None) => cx.background_executor().timer(wait).await,
                }
            }
            let Some(live) = live else { return say(&this, cx, format!("The plug-in didn't start in time for “{}”: pick it on its card.", item.name())) };
            // A preset (a file, or one built into the plug-in) is a number in the app's list of the plug-in's presets.
            let item = match item {
                Item::Own { name, folder, builtin, .. } => {
                    let (c, t2, k2) = (live.client.clone(), track.clone(), key.clone());
                    let list = live.on_runtime(async move { c.plugin_presets(&t2, &k2).await }).await;
                    let at = match list { Ok(Ok(l)) => l.iter().position(|e| e.file != builtin && e.name == name && e.folder == folder), _ => None };
                    match at {
                        Some(at) => Item::Own { name, folder, at, builtin },
                        None => return say(&this, cx, format!("“{name}” isn't among the plug-in's presets.")),
                    }
                }
                other => other,
            };
            let Some(seq) = this.update(cx, |p, cx| {
                // A sound the person picked on the card while the list loaded wins: nothing is played or kept.
                if p.surf.surfs.get(&track, &key).is_some() { return None; }
                let (t, s) = p.slot_of(&track, &key, cx)?;
                p.surf_play(&t, &s, item, cx);
                p.surf.surfs.get(&track, &key).map(|f| f.seq)
            }).ok().flatten() else { return };
            // Kept as soon as it plays; a sound that fails says why on the card's line. A sound picked on the card
            // meanwhile is a newer step: that one waits for the person's own Keep.
            for _ in 0..150 {
                match this.update(cx, |p, _| p.surf.surfs.auto_keep(&track, &key, seq)) {
                    Ok(surf::AutoKeep::Wait) => cx.background_executor().timer(wait).await,
                    Ok(surf::AutoKeep::Keep) => { let _ = this.update(cx, |p, cx| p.surf_keep(&track, &key, cx)); return; }
                    _ => return,
                }
            }
        }).detach();
    }

    pub(super) fn slot_of(&self, track: &str, key: &str, cx: &gpui::App) -> Option<(Track, FxSlot)> {
        let d = self.doc.read(cx);
        let t = d.song.tracks.iter().chain(d.song.returns.iter()).chain(d.song.main.iter()).find(|t| t.id == track)?;
        Some((t.clone(), t.fx.iter().find(|s| s.key == key)?.clone()))
    }
    fn app_can_library(&self, cx: &gpui::App) -> bool {
        self.live.as_ref().and_then(|f| f(cx)).is_some_and(|l| l.client.hello().can.iter().any(|c| c == "library"))
    }
    /// Whether the app runs this plug-in (a sound plays only into one that runs).
    fn runs(&self, track: &str, key: &str, cx: &gpui::App) -> bool {
        self.live.as_ref().and_then(|f| f(cx)).is_some_and(|l| l.chains.lock().unwrap().slot(track, key).is_some_and(|x| x.status == "ok"))
    }

    /// The source's sounds as they are now: None while the app is still reading them (the step waits for them).
    fn surf_items(&mut self, t: &Track, s: &FxSlot, src: Src, cx: &mut Context<Self>) -> Option<Vec<Item>> {
        match src {
            Src::Claude => return Some(surf::claude_items(s)),
            Src::Mine => return Some(surf::mine_items(&self.presets.store, s)),
            _ => {}
        }
        let lib = self.app_can_library(cx);
        let key = list_key(src, s, lib)?;
        match self.surf.lists.get(&key) {
            Some(Listed::Ready(l)) => return Some(l.clone()),
            Some(Listed::Loading) | Some(Listed::Failed(_)) => return None,
            None => {}
        }
        let live = self.live.as_ref().and_then(|f| f(cx))?;
        self.surf.lists.insert(key.clone(), Listed::Loading);
        let (track, slot, product) = (t.id.clone(), s.key.clone(), surf::product_of(s, lib));
        cx.spawn(async move |this, cx| {
            let c = live.client.clone();
            let got = live.on_runtime(async move {
                match (src, product) {
                    (Src::Lib, Some(p)) => c.library(p).await.map(|l| surf::lib_items(&l)),
                    _ => c.plugin_presets(&track, &slot).await.map(|l| surf::own_items(&l.into_iter().map(|e| (e.name, e.folder)).collect::<Vec<_>>())),
                }
            }).await;
            let _ = this.update(cx, |p, cx| {
                let next = match got { Ok(Ok(l)) => Listed::Ready(l), Ok(Err(e)) => Listed::Failed(list_failed(&e.to_string())), Err(e) => Listed::Failed(list_failed(&e.to_string())) };
                if matches!(next, Listed::Failed(_)) { p.surf.lists.remove(&key); if let Listed::Failed(w) = &next { p.surf.says.insert((String::new(), key.clone()), w.clone()); } } else { p.surf.lists.insert(key.clone(), next); }
                if let Some((t, k, dir)) = p.surf.pending.take() { p.surf_step(&t, &k, dir, cx); }
                cx.notify();
            });
        }).detach();
        None
    }

    /// ‹ and ›: the previous or next sound in the source last opened, within the playing sound's folder.
    pub(super) fn surf_step(&mut self, track: &str, key: &str, dir: i32, cx: &mut Context<Self>) {
        let Some((t, s)) = self.slot_of(track, key, cx) else { return };
        let lib = self.app_can_library(cx);
        let sources = surf::sources_of(&s, lib);
        let src = self.surf.last.get(&(track.to_string(), key.to_string())).copied().filter(|x| sources.contains(x)).unwrap_or(sources[0]);
        let Some(list) = self.surf_items(&t, &s, src, cx) else { self.surf.pending = Some((track.into(), key.into(), dir)); cx.notify(); return };
        // Within the playing (or kept) sound's folder, as a browser's arrows go.
        let folder = self.surf.surfs.get(track, key).and_then(|f| f.playing.as_ref()).map(|p| p.item.folder().to_string())
            .or_else(|| s.preset.as_ref().and_then(|r| r.get("folder")?.as_str().map(str::to_string)));
        let near: Vec<Item> = match &folder { Some(f) if list.iter().any(|x| x.folder() == f) => list.iter().filter(|x| x.folder() == f).cloned().collect(), _ => list };
        match surf::step_from(&self.surf.surfs, track, &s, &near, dir) {
            Some(item) => self.surf_play(&t, &s, item, cx),
            None => { self.surf.says.insert((track.into(), key.into()), format!("{} has no {} to step through.", s.name, if src == Src::Mine { "presets of yours".into() } else { src.label().to_lowercase() })); cx.notify(); }
        }
    }

    /// Plays a sound in the slot, for this person only (a surf starts with the first step).
    pub(super) fn surf_play(&mut self, t: &Track, s: &FxSlot, item: Item, cx: &mut Context<Self>) {
        let me = (t.id.clone(), s.key.clone());
        // The list closes so the line under the sound row shows (the list would cover it).
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { self.surf.says.insert(me, super::audio::needs_engine("Surfing sounds")); self.surf.open = None; cx.notify(); return };
        // The engine runs, so a slot that isn't "ok" is this plug-in's own trouble (loading, stopped, not found).
        if !self.runs(&t.id, &s.key, cx) { self.surf.says.insert(me, format!("{} isn't running, so its sounds can't play.", s.name)); self.surf.open = None; cx.notify(); return; }
        if self.surf.surfs.begin(&t.id, s) {
            live.windows.lock().unwrap().set_surfing(&t.id, &s.key, true);
            live.chains.lock().unwrap().set_surfing(&t.id, &s.key, true);
            self.surf_cue(cx);
        }
        self.surf.says.remove(&me);
        let Some(n) = self.surf.surfs.step(&t.id, &s.key) else { return };
        let (user, states) = { let d = self.doc.read(cx); (d.edit.ed.user.clone(), d.edit.plugin_states().clone()) };
        let sf = self.surf.surfs.get(&t.id, &s.key).cloned().expect("a surf began");
        // Claude's, yours and the one before play from here; the plug-in's own and the library's ask the app.
        let here: Option<Result<Played, String>> = match &item {
            Item::Claude { id, .. } => Some(offers::parse(s.offers.as_ref()).into_iter().find(|o| &o.id == id)
                .and_then(|o| surf::offer_data(&o, &states).map(|d| surf::played_of(&item, d, o.p.clone(), &user, None)))
                .ok_or_else(|| format!("“{}” has no settings here.", item.name()))),
            Item::Mine { id, .. } => Some(self.presets.store.get(id).cloned()
                .and_then(|e| surf::mine_data(&e, &self.presets.store, &states).map(|(d, v)| surf::played_of(&item, d, v, &user, Some(&e))))
                .ok_or_else(|| format!("“{}” has no settings to load.", item.name()))),
            Item::Was { .. } => {
                let was = s.was.as_ref().map(surf::start_of_was).unwrap_or_else(|| sf.start.clone());
                Some(surf::was_data(&was, &states).map(|d| surf::played_was(&sf, s, d, &user)).ok_or_else(|| "The settings from before surfing aren't here.".to_string()))
            }
            _ => None,
        };
        if let Some(r) = here {
            let r = r.and_then(|p| live.client.play_settings(&t.id, &s.key, &p.data, &p.values).map(|_| p).map_err(|e| e.to_string()));
            self.surf_played(&t.id, &s.key, n, r, cx);
            return;
        }
        let (track, slot, product, c) = (t.id.clone(), s.clone(), surf::product_of(s, self.app_can_library(cx)), live.client.clone());
        let item2 = item.clone();
        cx.spawn(async move |this, cx| {
            let (track2, key) = (track.clone(), slot.key.clone());
            let got = live.on_runtime(async move {
                let loaded = match (&item2, product) {
                    (Item::Own { at, .. }, _) => c.load_plugin_preset(&track, &slot.key, *at as i64).await,
                    (Item::Lib { name, folder }, Some(p)) => c.library_patch(&track, &slot.key, p, folder, name).await,
                    _ => return Err(format!("{}'s library isn't readable here.", slot.name)),
                };
                loaded.map_err(|e| e.to_string()).map(|l| surf::played_of(&item2, l.data, values(&l.params), &user, None))
            }).await;
            let _ = this.update(cx, |p, cx| p.surf_played(&track2, &key, n, got.map_err(|e| e.to_string()).and_then(|r| r), cx));
        }).detach();
        cx.notify();
    }
    /// A step's answer: it plays unless a newer step was asked for meanwhile.
    fn surf_played(&mut self, track: &str, key: &str, n: u64, got: Result<Played, String>, cx: &mut Context<Self>) {
        match got {
            Ok(p) => { self.surf.surfs.played(track, key, n, p); }
            Err(e) => { if self.surf.surfs.failed(track, key, n, e.clone()) { self.surf.says.insert((track.into(), key.into()), e); } }
        }
        cx.notify();
    }

    /// Keep: the sound that plays goes into the project as one Undo step, with any change made in its window
    /// meanwhile; the settings from before become the slot's Before surfing.
    pub(super) fn surf_keep(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        let Some(sf) = self.surf.surfs.get(track, key).cloned() else { return };
        let Some(keep) = surf::keep_plan(&sf) else { return self.surf_back(track, key, cx) };
        let (Some(live), Some((t, s))) = (self.live.as_ref().and_then(|f| f(cx)), self.slot_of(track, key, cx)) else { return self.surf_back(track, key, cx) };
        let (track, key) = (track.to_string(), key.to_string());
        let c = live.client.clone();
        let (t2, k2) = (track.clone(), key.clone());
        cx.spawn(async move |this, cx| {
            // Its settings now: the step's, or newer from its own window.
            let fresh = live.on_runtime(async move { c.slot_state(&t2, &k2).await.ok() }).await.ok().flatten();
            let _ = this.update(cx, |p, cx| {
                // Ended meanwhile (Back, another Keep).
                if p.surf.surfs.get(&track, &key).is_none() { return; }
                let data = fresh.as_ref().map(|f| f.data.clone()).filter(|d| !d.is_empty()).unwrap_or_else(|| keep.data.clone());
                let read = ws::Read { track: track.clone(), key: key.clone(), plugin: s.plugin.clone(), data, params: fresh.map(|f| f.params).unwrap_or_default() };
                let doc = p.doc.clone();
                let (change, steps) = {
                    let d = doc.read(cx);
                    let steps: BTreeMap<String, i64> = live.plug_params.lock().unwrap().list(&track, &key).map(|l| l.iter().map(|x| (x.id.clone(), x.steps)).collect()).unwrap_or_default();
                    let laned = ws::laned_params(&d.song, &track, &key);
                    (ws::plan(&s, &t.name, d.edit.plugin_states(), &laned, &steps, &read), steps)
                };
                let _ = steps;
                let hash = change.as_ref().and_then(|c| c.state.as_ref().map(|(h, _)| h.clone()));
                if let Some((h, b)) = change.as_ref().and_then(|c| c.state.clone()) {
                    live.keep_state(h.clone(), b.clone());
                    doc.update(cx, |d, _| d.edit.add_plugin_states([(h, b)]));
                }
                let was = keep.was.clone();
                let (info, params) = change.map(|c| (c.info, c.params)).unwrap_or((serde_json::Value::Null, BTreeMap::new()));
                let (tid, kid, plugin, reference) = (track.clone(), key.clone(), s.plugin.clone(), keep.reference.clone());
                doc.update(cx, |d, cx| d.write(&keep.step, cx, move |e| {
                    e.set_surfed(&tid, &kid, reference.as_ref(), match &was { Some(w) => project::edit::Was::Set(w), None => project::edit::Was::Keep });
                    e.set_fx_window_state(&tid, &kid, &plugin, hash.as_deref(), &info, &params);
                }));
                p.surf_end(&track, &key, cx);
            });
        }).detach();
    }
    /// Back: the settings from before the surf play again, and the project never changed.
    pub(super) fn surf_back(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        let Some(sf) = self.surf.surfs.get(track, key).cloned() else { return };
        let states = self.doc.read(cx).edit.plugin_states().clone();
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) {
            match surf::was_data(&sf.start, &states) {
                Some(d) => { let _ = live.client.play_settings(track, key, &d, &sf.start.p); }
                // It had no settings: only a new copy has the plug-in's own defaults.
                None => { let _ = live.client.send(&applink::msg::ClientMsg::Reload { track: track.into(), key: key.into() }); }
            }
        }
        self.surf_end(track, key, cx);
    }
    fn surf_end(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        self.surf.surfs.remove(track, key);
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) { live.windows.lock().unwrap().set_surfing(track, key, false); live.chains.lock().unwrap().set_surfing(track, key, false); }
        self.surf_cue(cx);
        cx.notify();
    }
    /// Preview to Cue (Leo 2026-12-04, G3): the tracks being surfed, for the Mix to play on Cue Out only.
    fn surf_cue(&mut self, cx: &mut Context<Self>) {
        let Some(mix) = self.mix.clone() else { return };
        let tracks: BTreeSet<String> = self.surf.surfs.keys().into_iter().map(|k| k.0).collect();
        mix.update(cx, |m, cx| m.set_surfing(tracks, cx));
    }
    /// The list closes: what plays is kept (Return, a click outside) or the sound from before plays again (Esc).
    pub(super) fn surf_close(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(o) = self.surf.open.take() else { return };
        if self.surf.surfs.get(&o.track, &o.key).is_some() {
            if keep { self.surf_keep(&o.track, &o.key, cx) } else { self.surf_back(&o.track, &o.key, cx) }
        }
        cx.notify();
    }
    /// A card that goes (another track, a removed plug-in) keeps what plays, as a click away does.
    pub(super) fn surf_settle(&mut self, track: &str, cx: &mut Context<Self>) {
        let keys: Vec<String> = self.surf.surfs.keys().into_iter().filter(|k| k.0 == track).map(|k| k.1).collect();
        for k in keys { if self.slot_of(track, &k, cx).is_none() { self.surf_end(track, &k, cx); } else { self.surf_keep(track, &k, cx); } }
        self.surf.open = None;
    }

    pub(super) fn open_list(&mut self, track: &str, key: &str, at: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let Some((t, s)) = self.slot_of(track, key, cx) else { return };
        let sources = surf::sources_of(&s, self.app_can_library(cx));
        let src = self.surf.last.get(&(track.to_string(), key.to_string())).copied().filter(|x| sources.contains(x)).unwrap_or(sources[0]);
        self.surf.open = Some(Open { track: track.into(), key: key.into(), src, folder: None, at });
        self.surf.query.clear();
        self.surf.search.update(cx, |f, cx| f.set_text(String::new(), cx));
        let h = gpui::Focusable::focus_handle(self.surf.search.read(cx), cx);
        window.focus(&h, cx);
        let _ = self.surf_items(&t, &s, src, cx);
        cx.notify();
    }
    fn set_src(&mut self, src: Src, cx: &mut Context<Self>) {
        let Some(o) = self.surf.open.as_mut() else { return };
        o.src = src;
        o.folder = None;
        let (track, key) = (o.track.clone(), o.key.clone());
        self.surf.last.insert((track.clone(), key.clone()), src);
        self.surf.query.clear();
        self.surf.search.update(cx, |f, cx| f.set_text(String::new(), cx));
        if let Some((t, s)) = self.slot_of(&track, &key, cx) { let _ = self.surf_items(&t, &s, src, cx); }
        cx.notify();
    }

    /// The sound line under a plug-in card's title.
    pub(super) fn sound_line(&mut self, t: &Track, s: &FxSlot, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let (track, key) = (t.id.clone(), s.key.clone());
        let sf = self.surf.surfs.get(&t.id, &s.key).cloned();
        let name = surf::shown_name(&self.surf.surfs, &t.id, s);
        let ready = self.runs(&t.id, &s.key, cx);
        let keep = sf.as_ref().is_some_and(|f| f.playing.is_some());
        let word = match &sf { Some(f) if f.busy && f.playing.is_none() => "Loading…".to_string(), _ => name.clone().unwrap_or_else(|| "No preset".into()) };
        let said = self.surf.says.get(&(t.id.clone(), s.key.clone())).cloned().or_else(|| sf.as_ref().filter(|f| !f.error.is_empty()).map(|f| f.error.clone()));
        let step = |dir: i32| {
            let (this, track, key) = (this.clone(), track.clone(), key.clone());
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| { let (track, key) = (track.clone(), key.clone()); let _ = this.update(cx, |p, cx| p.surf_step(&track, &key, dir, cx)); }
        };
        let (this2, t2, k2) = (this.clone(), track.clone(), key.clone());
        let (this3, t3, k3) = (this.clone(), track.clone(), key.clone());
        let (this4, t4, k4) = (this.clone(), track.clone(), key.clone());
        use crate::kit::icon::{self, Icon};
        use super::devices::{arrow, tiny_said};
        let _ = ready;
        div().flex().flex_col().flex_none().border_b_1().border_color(crate::kit::line::edge_color()).bg(theme::c(theme::FILL_2))
            .child(div().flex().flex_wrap().items_center().gap_x(theme::sp(0.5)).pr(theme::sp(0.5)).min_h(theme::sp(5.))
                .child(div().flex().flex_1().flex_basis(px(NAME_BASIS)).min_w_0().min_h(theme::sp(5.)).items_center().gap(theme::sp(0.5))
                    .child(arrow(format!("surf-prev-{key}"), Icon::Chevron, 90.0, &format!("Previous sound for {}", s.name), !ready).when(ready, |d| d.on_click(step(-1))))
                    .child(div().id(SharedString::from(format!("surf-name-{key}")))
                        .role(gpui::Role::Button).aria_label(SharedString::from(format!("Sounds for {}: {}", s.name, name.clone().unwrap_or_else(|| "no preset".into()))))
                        .flex().flex_1().min_w_0().min_h(theme::sp(5.)).items_center().gap(theme::sp(1.)).px(theme::sp(1.)).py(px(theme::LINE_W))
                        .text_size(px(theme::T_XS)).line_height(px(crate::kit::theme::TS_LABEL.lead)).when(sf.is_some(), |d| d.bg(theme::c(theme::FILL_2)))
                        .hover(|st| st.bg(theme::c(theme::HOVER)))
                        .on_hover(crate::info::hover(if sf.is_some() { "Surfing: only you hear these sounds. Keep puts the one playing in the project as one Undo step; Back plays the sound from before.".to_string() }
                            else { format!("Sounds for {}: click to list them (Library, its presets, yours); ‹ and › step through them", s.name) }))
                        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                            let (t2, k2) = (t2.clone(), k2.clone());
                            let _ = this2.update(cx, |p, cx| p.open_list(&t2, &k2, at, w, cx));
                        })
                        .child(div().flex_1().min_w_0().text_color(theme::c(if name.is_some() { theme::FG } else { theme::FG_3 })).child(word))
                        .child(icon::glyph(Icon::Chevron, crate::kit::theme::ICON).text_color(theme::c(theme::FG_2))))
                    .child(arrow(format!("surf-next-{key}"), Icon::Chevron, -90.0, &format!("Next sound for {}", s.name), !ready).when(ready, |d| d.on_click(step(1)))))
                .when(sf.is_some(), |d| d.child(div().ml_auto().flex().flex_none().min_h(theme::sp(5.)).items_center().gap(theme::sp(0.5))
                    .child(tiny_said(format!("surf-keep-{key}"), "Keep", false, !keep, "Keep: the sound playing goes into the project, for everyone, as one Undo step")
                        .when(keep, |d| d.on_click(move |_, _, cx| { let (t, k) = (t3.clone(), k3.clone()); let _ = this3.update(cx, |p, cx| p.surf_keep(&t, &k, cx)); })))
                    .child(tiny_said(format!("surf-back-{key}"), "Back", false, false, format!("Back: {} plays again; the project didn't change", sf.as_ref().and_then(|f| f.start.name.clone()).unwrap_or_else(|| "the sound from before".into())))
                        .on_click(move |_, _, cx| { let (t, k) = (t4.clone(), k4.clone()); let _ = this4.update(cx, |p, cx| p.surf_back(&t, &k, cx)); })))))
            .children(said.map(|w| div().px(theme::sp(2.)).pb(theme::sp(0.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::WARNING)).child(w)))
            .into_any_element()
    }

    /// The preset in the title bar (Leo's pin on blocks, "preset in title bar"): under the plug-in's name, the sound's
    /// name in small words with ‹ and › to step and a click to list them. Surfing (Keep and Back) or a sound's warning
    /// still opens the whole sound line under the title.
    pub(super) fn title_preset(&mut self, t: &Track, s: &FxSlot, steps: bool, cx: &mut Context<Self>) -> AnyElement {
        use crate::kit::icon::{self, Icon};
        let this = cx.entity().downgrade();
        let (track, key) = (t.id.clone(), s.key.clone());
        let name = surf::shown_name(&self.surf.surfs, &t.id, s);
        let ready = self.runs(&t.id, &s.key, cx);
        let word = name.clone().unwrap_or_else(|| "No preset".into());
        let step = |dir: i32, turn: f32, label: String| {
            let (this, track, key) = (this.clone(), track.clone(), key.clone());
            crate::info::tip(div().id(SharedString::from(format!("surf-{}-{key}", if dir < 0 { "prev" } else { "next" }))), label.clone())
                .role(gpui::Role::Button).aria_label(SharedString::from(label))
                .flex_none().size(theme::sp(3.)).flex().items_center().justify_center()
                .when(!ready, |d| d.opacity(theme::O_DISABLED))
                .child(icon::turned(Icon::Chevron, 12, turn).text_color(theme::c(theme::FG_2)))
                .when(ready, |d| d.on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let (track, key) = (track.clone(), key.clone());
                    let _ = this.update(cx, |p, cx| p.surf_step(&track, &key, dir, cx));
                }))
        };
        let (this2, t2, k2) = (this.clone(), track.clone(), key.clone());
        div().flex().items_center().min_w_0().h(theme::sp(3.))
            // A narrow card keeps only the name and its list; ‹ › and the arrow keys of the list still step.
            .when(steps, |d| d.child(step(-1, 90.0, format!("Previous sound for {}", s.name))))
            .when(!steps, |d| d.ml(theme::sp(1.)))
            .child(div().id(SharedString::from(format!("surf-name-{key}"))).role(gpui::Role::Button)
                .aria_label(SharedString::from(format!("Sounds for {}: {}", s.name, name.clone().unwrap_or_else(|| "no preset".into()))))
                .flex().min_w_0().items_center().gap(theme::sp(0.5)).px(theme::sp(0.5)).rounded(px(theme::R1))
                .hover(|st| st.bg(theme::c(theme::HOVER)))
                .on_hover(crate::info::hover(format!("Sounds for {}: click to list them (Library, its presets, yours); ‹ and › step through them", s.name)))
                .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    let (t2, k2) = (t2.clone(), k2.clone());
                    let _ = this2.update(cx, |p, cx| p.open_list(&t2, &k2, at, w, cx));
                })
                .child(div().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_size(px(theme::T_MICRO)).line_height(px(theme::T_MICRO))
                    .text_color(theme::c(theme::FG_2)).child(word))
                .child(icon::glyph(Icon::Chevron, theme::ICON).flex_none().text_color(theme::c(theme::FG_3))))
            .when(steps, |d| d.child(step(1, -90.0, format!("Next sound for {}", s.name))))
            .into_any_element()
    }

    /// Whether the card needs its whole sound line (surfing's Keep and Back, or a sound's warning).
    pub(super) fn sound_line_open(&self, t: &Track, s: &FxSlot) -> bool {
        self.surf.surfs.get(&t.id, &s.key).is_some() || self.surf.says.contains_key(&(t.id.clone(), s.key.clone()))
    }

    /// The list popup: search, sources, folders and sounds; a click plays one, Return keeps, Esc goes back.
    pub(super) fn surf_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let o = self.surf.open.clone()?;
        let (t, s) = self.slot_of(&o.track, &o.key, cx)?;
        let this = cx.entity().downgrade();
        let lib = self.app_can_library(cx);
        let sources = surf::sources_of(&s, lib);
        let items = self.surf_items(&t, &s, o.src, cx);
        let failed = list_key(o.src, &s, lib).and_then(|k| self.surf.says.get(&(String::new(), k)).cloned());
        let was = surf::was_item(&self.surf.surfs, &t.id, &s);
        let words: Vec<String> = self.surf.query.to_lowercase().split_whitespace().map(str::to_string).collect();
        enum Row { Folder(String, usize), Sound(Item) }
        let mut rows: Vec<Row> = vec![];
        let mut multi = false;
        if let Some(list) = &items {
            multi = list.iter().map(|x| x.folder()).collect::<BTreeSet<_>>().len() > 1;
            if !words.is_empty() {
                rows = list.iter().filter(|x| { let hay = format!("{} {}", x.name(), x.folder()).to_lowercase(); words.iter().all(|w| hay.contains(w)) }).take(MAX_ROWS).cloned().map(Row::Sound).collect();
            } else if multi && o.folder.is_none() {
                let mut count: Vec<(String, usize)> = vec![];
                for x in list { match count.iter_mut().find(|c| c.0 == x.folder()) { Some(c) => c.1 += 1, None => count.push((x.folder().to_string(), 1)) } }
                rows = count.into_iter().map(|(f, n)| Row::Folder(f, n)).collect();
            } else {
                rows = list.iter().filter(|x| !multi || Some(x.folder()) == o.folder.as_deref()).take(MAX_ROWS).cloned().map(Row::Sound).collect();
            }
        }
        let playing = |i: &Item| surf::is_playing(&self.surf.surfs, &t.id, &s, i);
        let surfing = self.surf.surfs.get(&t.id, &s.key).is_some();
        let mk = |r: Row, n: usize| -> AnyElement {
            let (this, t2, k2) = (this.clone(), o.track.clone(), o.key.clone());
            match r {
                Row::Folder(f, count) => {
                    let (this, f2) = (this.clone(), f.clone());
                    div().id(("surf-folder", n)).flex().items_center().gap(theme::sp(1.5)).px(theme::sp(1.)).py(theme::sp(0.5)).rounded(px(theme::R1)).text_size(px(theme::T_XS))
                        .hover(|st| st.bg(theme::c(theme::HOVER)))
                        .on_click(move |_, _, cx| { let f = f2.clone(); let _ = this.update(cx, |p, cx| { if let Some(o) = p.surf.open.as_mut() { o.folder = Some(f); } p.surf.query.clear(); p.surf.search.update(cx, |x, cx| x.set_text(String::new(), cx)); cx.notify(); }); })
                        .child(div().flex_1().min_w_0().child(if f.is_empty() { "Presets".to_string() } else { folder_words(&f) }))
                        .child(div().text_color(theme::c(theme::FG_3)).child(count.to_string()))
                        .child(div().text_color(theme::c(theme::FG_3)).child("›")).into_any_element()
                }
                Row::Sound(item) => {
                    let on = playing(&item);
                    let (name, why, folder_here, is_was) = (item.name().to_string(), if let Item::Claude { why, .. } = &item { why.clone() } else { String::new() }, item.folder().to_string(), matches!(item, Item::Was { .. }));
                    let searching = !words.is_empty();
                    let it = item.clone();
                    div().id(("surf-item", n)).flex().items_center().gap(theme::sp(1.5)).px(theme::sp(1.)).py(theme::sp(0.5)).rounded(px(theme::R1)).text_size(px(theme::T_XS))
                        .when(is_was, |d| d.mb(theme::sp(1.)).border_b_1().border_color(crate::kit::line::edge_color()))
                        .when(on, |d| d.bg(theme::c(theme::ACCENT)).text_color(theme::c(theme::ON_ACCENT)))
                        .when(!on, |d| d.hover(|st| st.bg(theme::c(theme::HOVER))))
                        .on_click(move |_, _, cx| { let (it, t2, k2) = (it.clone(), t2.clone(), k2.clone()); let _ = this.update(cx, |p, cx| if let Some((t, s)) = p.slot_of(&t2, &k2, cx) { p.surf_play(&t, &s, it, cx) }); })
                        .child(div().flex_1().min_w_0().child(name)
                            .when(!why.is_empty(), |d| d.child(div().text_size(px(theme::T_MICRO)).opacity(theme::O_QUIET).child(why.clone()))))
                        .when(is_was && !folder_here.is_empty(), |d| d.child(div().text_color(theme::c(theme::FG_3)).child(folder_here.clone())))
                        .when(on, |d| d.child(div().flex_none().child(if surfing { "playing" } else { "kept" })))
                        .when(searching && !folder_here.is_empty() && !is_was, |d| d.child(div().text_size(px(theme::T_MICRO)).opacity(theme::O_QUIET).child(folder_words(&folder_here))))
                        .into_any_element()
                }
            }
        };
        let mut body: Vec<AnyElement> = vec![];
        if let Some(w) = was { body.push(mk(Row::Sound(w), 9999)); }
        body.extend(rows.into_iter().enumerate().map(|(n, r)| mk(r, n)));
        let empty = items.as_ref().is_some_and(|l| l.is_empty() || body.is_empty());
        let (this_a, this_b) = (this.clone(), this.clone());
        let list = div().id("surf-list").flex().flex_col().gap(px(theme::LINE_W)).max_h(px(LIST_H)).overflow_y_scroll().children(body)
            .when(items.is_none() && failed.is_none(), |d| d.child(div().px(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(format!("Reading {}…", o.src.label().to_lowercase()))))
            .children(failed.map(|f| div().px(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::WARNING)).child(f)))
            .when(empty && items.is_some(), |d| d.child(div().px(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3))
                .child(if !words.is_empty() { "Nothing matches." } else if o.src == Src::Mine { "No presets of yours for it yet." } else { "It lists none." }))).scroll_bar(format!("surf-list-{}", cx.entity_id()));
        let panel = div().id("surf-panel").occlude().flex().flex_col().gap(theme::sp(1.)).p(theme::sp(1.)).w(px(PANEL_W)).rounded(px(theme::R2))
            // A hard surface: the card's knobs showed through fill-2 (Leo 2026-12-03).
            .bg(theme::c(theme::FLOAT)).border_1().border_color(crate::kit::line::edge_color()).text_size(px(theme::T_XS))
            .on_mouse_down_out(move |_, _, cx| { let _ = this_a.update(cx, |p, cx| p.surf_close(true, cx)); })
            .child(self.surf.search.clone())
            .when(sources.len() > 1, |d| d.child({
                let mut sg = Seg::new("surf-source", SharedString::from(o.src.label())).small().fill();
                for x in &sources { sg = sg.item(SharedString::from(x.label()), SharedString::from(x.label())); }
                sg.on_change(move |v, _, cx| {
                    let src = [Src::Claude, Src::Lib, Src::Own, Src::Mine].into_iter().find(|x| x.label() == v.as_ref());
                    if let Some(src) = src { let _ = this_b.update(cx, |p, cx| p.set_src(src, cx)); }
                })
            }))
            .when(words.is_empty() && multi && o.folder.is_some(), |d| {
                let this = this.clone();
                d.child(div().id("surf-up").px(theme::sp(1.)).text_color(theme::c(theme::FG_3)).hover(|s| s.text_color(theme::c(theme::FG_2)))
                    .on_click(move |_, _, cx| { let _ = this.update(cx, |p, cx| { if let Some(o) = p.surf.open.as_mut() { o.folder = None; } cx.notify(); }); })
                    .child(format!("‹ {}", o.folder.as_deref().map(folder_words).filter(|f| !f.is_empty()).unwrap_or_else(|| "Presets".into()))))
            })
            .child(list);
        Some(deferred(anchored().position(point(px(o.at.0), px(o.at.1 + 14.0))).child(panel)).into_any_element())
    }
}

/// A list the app couldn't give, in words: a plug-in that isn't running (it didn't load, or stopped) has no slot for
/// the app to ask, which read "the app said no slot:" (Leo 2026-12-03).
fn list_failed(e: &str) -> String {
    let code = e.strip_prefix("the app said ").and_then(|r| r.split_once(':')).map(|(c, _)| c.trim().replace('-', " "));
    match code.as_deref() {
        Some("no slot") | Some("no chain") => "It isn't running, so its presets can't be read: Reload it on its card first.".into(),
        _ => match e.strip_prefix("the app said ").and_then(|r| r.split_once(": ")).map(|(_, m)| m.trim()) {
            Some(m) if !m.is_empty() => m.to_string(),
            _ => "Its presets couldn't be read.".into(),
        },
    }
}

#[cfg(test)]
mod list_failed_tests {
    #[test]
    fn a_plug_in_with_no_slot_says_to_reload_it_not_the_apps_code() {
        let w = super::list_failed("the app said no slot: ");
        assert!(w.starts_with("It isn't running") && !w.contains("said"), "{w}");
        assert_eq!(super::list_failed("the app said busy: The plug-in is busy."), "The plug-in is busy.");
    }
}
