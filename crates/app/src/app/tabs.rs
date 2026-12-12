//! The project tabs (CLAUDE.md "Project tabs", Leo 2026-11-30, as the old app's Studio.mm and tabBar.ts had them): one tab
//! per open project above the toolbar, the window buttons at its left. Each tab holds its own project's Shell. Only the
//! front tab plays and is connected to the engine; the front and the 2 last-used tabs stay loaded, older ones sleep
//! (their document saved, the panels dropped; "Asleep") and load again when picked. Open…, a click in Projects, New
//! Project and Cmd+N open a tab (or pick the one the project is in); Cmd+W closes the tab and the last one closes the
//! window.
use super::*;
use crate::panels::tabs::{HEIGHT as ROW_H, TabEvent, TabInfo, TabRow};
use editor_core::tab_policy::{self, TabState};
use gpui::{AnyWindowHandle, Global, WeakEntity};

/// Loaded tabs besides the front one.
const KEEP_BACK: usize = 2;

/// A loaded tab: its project's shell and the link to the engine.
struct Body {
    shell: Entity<Shell>,
    doc: Option<Entity<Doc>>,
    shared: Arc<Shared>,
    data: Arc<Data>,
    /// Marks the tab when a collaborator's edit comes in while it is behind.
    _watch: Option<Subscription>,
}

struct Tab {
    file: PathBuf,
    name: String,
    body: Option<Body>,
    /// When it was last in front (a counter): the least recent loaded tabs sleep.
    used: u64,
    /// The collaborators' edits (Doc::remote_edits) it had when last in front, and whether more came in since: a dot.
    seen: u64,
    changed: bool,
}

pub(super) struct Tabs {
    row: Entity<TabRow>,
    tabs: Vec<Tab>,
    front: usize,
    /// Closed tabs' projects, newest last (Cmd+Shift+T).
    closed: Vec<PathBuf>,
    clock: u64,
    /// The row shows (a real project in a window).
    show_row: bool,
    /// Tabs connect to the engine through the app link (not with --no-app).
    link: bool,
    app_data: PathBuf,
    /// A tab's right-click menu drawn by the kit (Linux and the tests; the Mac shows its own): where, and whose file.
    menu: Option<(gpui::Point<gpui::Pixels>, PathBuf)>,
    /// Linux's menu bar and window buttons over the tabs (app/linux_bar.rs; drawn on Linux only).
    bar: Entity<super::linux_bar::MenuBar>,
    _sub: Subscription,
}

/// How the tab actions and the app's open requests reach the window's tabs.
struct Handle { tabs: WeakEntity<Tabs>, window: AnyWindowHandle }
impl Global for Handle {}

fn same_project(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (a, b) = (canon(a), canon(b));
    a == b || a.parent() == Some(b.as_path()) || b.parent() == Some(a.as_path())
}

/// Shows the project's folder in the Finder, as File › Show in Finder does (a Mac only).
fn reveal_folder(file: &Path) {
    let dir = file.parent().unwrap_or(file);
    #[cfg(feature = "native")]
    macshell::mac::reveal(dir);
    #[cfg(not(feature = "native"))]
    let _ = dir;
}

fn name_of(f: &Path) -> String {
    f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// A project that couldn't be saved as it closes (#890): asks in the window why, with Save As…, Don't Save and Cancel
/// (editor_core::save_as::CANT_SAVE_ANSWERS); `then` gets the answer (Cancel when there's no window to ask in).
pub(super) fn ask_cant_save(name: &str, e: &anyhow::Error, cx: &mut App, then: impl FnOnce(editor_core::save_as::CantSave, &mut App) + 'static) {
    use editor_core::save_as::{CANT_SAVE_ANSWERS, cant_save_answer, cant_save_words};
    let (title, text) = cant_save_words(name, e);
    let asked = cx.active_window().or_else(|| cx.windows().into_iter().next())
        .and_then(|w| w.update(cx, |_, window, cx| window.prompt(gpui::PromptLevel::Warning, &title, Some(&text), &CANT_SAVE_ANSWERS, cx)).ok());
    let Some(rx) = asked else { return then(editor_core::save_as::CantSave::Cancel, cx) };
    cx.spawn(async move |cx| {
        let a = cant_save_answer(rx.await.ok());
        cx.update(|cx| then(a, cx));
    }).detach();
}

/// Save As… for a project that is closing (#890): the save panel (Music › Togeda, the project's name), then its edits
/// go into the new project (editor_core::save_as) and the old one keeps nothing unsaved; `done(true)` once it's there,
/// `done(false)` when the panel was cancelled or the copy failed (said on the status line; the project stays open).
/// `TOGEDA_TEST_SAVE_AS` stands in for the panel.
pub(super) fn save_as_closing(doc: Entity<Doc>, cx: &mut App, done: impl FnOnce(&mut App, bool) + 'static) {
    let root = crate::panels::Library::projects_root();
    let _ = std::fs::create_dir_all(&root);
    let name = editor_core::trackcopy::folder_name(&doc.read(cx).edit.name);
    let picked = match std::env::var("TOGEDA_TEST_SAVE_AS") {
        Ok(p) => { let (tx, rx) = futures::channel::oneshot::channel(); let _ = tx.send(Ok(Some(PathBuf::from(p)))); rx }
        Err(_) => cx.prompt_for_new_path(&root, Some(&name)),
    };
    cx.spawn(async move |cx| {
        let picked = match picked.await { Ok(Ok(Some(p))) => p, _ => { cx.update(|cx| done(cx, false)); return } };
        cx.update(|cx| {
            // A project open in another tab is never replaced from under it.
            let folder = editor_core::save_as::folder_of(&picked);
            if folder.exists() && open_files(cx).iter().any(|o| o.parent().is_some_and(|p| same_project(p, &folder))) {
                say_front(cx, format!("Couldn't save as: “{}” is open in a tab. Close its tab first.", name_of(&folder)));
                return done(cx, false);
            }
            match doc.update(cx, |d, _| editor_core::save_as::save_as_closing(&mut d.edit, &picked, true)) {
                Ok(file) => {
                    #[cfg(feature = "native")]
                    macshell::mac::note_recent(&file);
                    let place = file.parent().and_then(|p| p.parent()).map(|p| p.display().to_string()).unwrap_or_default();
                    say_front(cx, format!("Saved as “{}” in {place}.", name_of(&file)));
                    done(cx, true)
                }
                Err(e) => { say_front(cx, format!("Couldn't save as: {e}")); done(cx, false) }
            }
        });
    }).detach();
}

/// Opens `path` in a new tab, or comes to its tab. False when the window has no tabs (closed): the caller starts again.
pub(super) fn open_path(cx: &mut App, path: PathBuf) -> bool {
    run(cx, move |t, window, cx| t.open(path, window, cx))
}

/// A line on the status of the tab in front.
pub(super) fn say_front(cx: &mut App, line: String) {
    run(cx, move |t, _, cx| t.say(cx, line));
}

/// Open in Togeda by project id (the listen view): its tab or folder here, else the online project is fetched into a
/// new folder first (editor_core::open_online), then opens in a tab.
#[cfg(feature = "native")]
pub(super) fn open_online(cx: &mut App, id: String) {
    run(cx, move |t, window, cx| t.open_online(id, window, cx));
}

/// A new project in a new tab.
pub(super) fn new_project(cx: &mut App) {
    run(cx, |t, window, cx| t.new_project(window, cx));
}

/// Closes the tab of a project (it was trashed).
pub(super) fn close_path(cx: &mut App, path: PathBuf) {
    run(cx, move |t, window, cx| {
        if let Some(i) = t.find(&path, cx) { t.close(i, window, cx) }
    });
}

/// File › Save As… (#835): the tab of `old` now holds `new`, in the same place in the row. The old project's tab closes
/// with no save question (its edits went to the new one) and its hidden copy of unsaved edits goes, so the old project
/// is left as last saved and never offers Recover. False when the window has no tabs.
pub(super) fn replace(cx: &mut App, old: PathBuf, new: PathBuf, line: String) -> bool {
    run(cx, move |t, window, cx| { t.replace(old, new, window, cx); t.say(cx, line) })
}

/// The window has its tab row (the app; not tests and shots, which hold one project).
pub(super) fn has_tabs(cx: &App) -> bool {
    cx.try_global::<Handle>().is_some_and(|h| h.tabs.upgrade().is_some())
}

/// Before the window closes or Togeda quits: each loaded tab's view is kept and its plug-in windows and controllers
/// go into its project (`Timeline::keep_before_unlink`; nothing to read in a tab not linked); the caller saves.
#[cfg(feature = "native")]
pub(super) fn keep_before_close(cx: &mut App) {
    let Some(tabs) = cx.try_global::<Handle>().and_then(|h| h.tabs.upgrade()) else { return };
    let timelines: Vec<_> = tabs.read(cx).tabs.iter().filter_map(|t| t.body.as_ref()).map(|b| b.shell.read(cx).timeline()).collect();
    for t in timelines { t.update(cx, |t, cx| t.keep_before_unlink(cx)); }
}

/// Every tab's project file, asleep ones too (Rename Project… leaves a project open in any tab alone).
pub(super) fn open_files(cx: &App) -> Vec<PathBuf> {
    let Some(tabs) = cx.try_global::<Handle>().and_then(|h| h.tabs.upgrade()) else { return vec![] };
    let t = tabs.read(cx);
    (0..t.tabs.len()).map(|i| t.file_of(i, cx)).collect()
}

/// A tab's project has edits since its last Save.
fn unsaved(b: &Body, cx: &App) -> bool { b.doc.as_ref().is_some_and(|d| d.read(cx).unsaved()) }

/// A tab's job running now: an export, Commit Track, Render with Plug-in, a kit or an import (not playback).
fn busy(b: &Body, cx: &App) -> bool {
    b.shell.read(cx).exporting() || !b.shared.running_jobs().is_empty()
}

/// What Quit would cut off: playback and recording of the tab in front (only it plays), and an export, Commit Track,
/// Render with Plug-in, kit or import in any tab.
#[cfg(feature = "native")]
pub(super) fn running(cx: &App) -> Vec<String> {
    let Some(tabs) = cx.try_global::<Handle>().and_then(|h| h.tabs.upgrade()) else { return vec![] };
    let t = tabs.read(cx);
    let (mut playing, mut recording) = (false, false);
    if let Some(b) = t.tabs.get(t.front).and_then(|t| t.body.as_ref()) {
        let tl = b.shell.read(cx).timeline().read(cx);
        playing = tl.want_playing;
        recording = tl.rec.is_some() || tl.midi_rec.is_some();
    }
    let exporting = t.tabs.iter().any(|t| t.body.as_ref().is_some_and(|b| b.shell.read(cx).exporting()));
    let jobs: Vec<&str> = t.tabs.iter().filter_map(|t| t.body.as_ref()).flat_map(|b| b.shared.running_jobs()).collect();
    editor_core::export::busy_words(playing, recording, exporting, &jobs)
}

/// The Mac says memory is short: tabs behind go to sleep, all of them when it's critical (the old app's memory-pressure
/// source). The front tab and a tab with a job running stay.
#[cfg(feature = "native")]
pub(super) fn memory_pressure(cx: &mut App, critical: bool) {
    run(cx, move |t, _, cx| t.sleep_keeping(tab_policy::pressure_keep(critical), cx));
}

fn run(cx: &mut App, f: impl FnOnce(&mut Tabs, &mut Window, &mut Context<Tabs>) + 'static) -> bool {
    let Some((tabs, window)) = cx.try_global::<Handle>().map(|h| (h.tabs.clone(), h.window)) else { return false };
    if tabs.upgrade().is_none() { return false; }
    window.update(cx, move |_, window, cx| { if let Some(t) = tabs.upgrade() { t.update(cx, |t, cx| f(t, window, cx)) } }).is_ok()
}

impl Tabs {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(shell: Entity<Shell>, file: Option<PathBuf>, shared: Arc<Shared>, data: Arc<Data>, link: bool, app_data: PathBuf, around: (Vec<PathBuf>, Vec<PathBuf>), window: &mut Window, cx: &mut Context<Self>) -> Self {
        let doc = shell.read(cx).doc();
        let show_row = file.is_some();
        let file = file.unwrap_or_default();
        let row = cx.new(|_| TabRow::new(vec![]));
        let sub = cx.subscribe_in(&row, window, |this, _, ev: &TabEvent, window, cx| match ev {
            TabEvent::Select(i) => this.select(*i, window, cx),
            TabEvent::Close(i) => this.close(*i, window, cx),
            TabEvent::New => this.new_project(window, cx),
            TabEvent::Menu(i, at) => this.tab_menu(*i, *at, window, cx),
        });
        cx.set_global(Handle { tabs: cx.weak_entity(), window: window.window_handle() });
        let watch = doc.as_ref().map(|d| Self::watch(d, cx));
        let tab = Tab { name: name_of(&file), file, body: Some(Body { shell, doc, shared, data, _watch: watch }), used: 1, seen: 0, changed: false };
        // The tabs the last launch had open, asleep until picked (the old app's `TogedaTabs`).
        let asleep = |f: PathBuf| Tab { name: name_of(&f), file: f, body: None, used: 0, seen: 0, changed: false };
        let (before, after) = around;
        let front = before.len();
        let tabs: Vec<Tab> = before.into_iter().map(asleep).chain(std::iter::once(tab)).chain(after.into_iter().map(asleep)).collect();
        // A job that ends while its tab is behind lets go of the engine and lets the tab sleep.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                if this.update(cx, |t, cx| t.release_idle(cx)).is_err() { break; }
            }
        }).detach();
        let bar = cx.new(|_| super::linux_bar::MenuBar::new());
        let this = Tabs { row, tabs, front, closed: vec![], clock: 1, show_row, link, app_data, menu: None, bar, _sub: sub };
        this.publish(cx);
        this
    }

    fn file_of(&self, i: usize, cx: &App) -> PathBuf {
        match self.tabs[i].body.as_ref().and_then(|b| b.doc.as_ref()) {
            Some(d) => d.read(cx).edit.path.clone(),
            None => self.tabs[i].file.clone(),
        }
    }

    fn find(&self, path: &Path, cx: &App) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| same_project(&self.file_of(i, cx), path))
    }

    /// A collaborator's edit in a tab behind marks it (the old tab row's dot, "Changed since you last looked"); the tab
    /// in front only keeps count.
    fn watch(doc: &Entity<Doc>, cx: &mut Context<Self>) -> Subscription {
        cx.observe(doc, |this, doc, cx| {
            let n = doc.read(cx).remote_edits;
            let front = this.front;
            for (i, t) in this.tabs.iter_mut().enumerate() {
                if !t.body.as_ref().is_some_and(|b| b.doc.as_ref() == Some(&doc)) { continue; }
                if i == front { t.seen = n; } else if n > t.seen && !t.changed { t.changed = true; cx.notify(); }
            }
        })
    }

    fn infos(&self, cx: &App) -> Vec<TabInfo> {
        self.tabs.iter().enumerate().map(|(i, t)| TabInfo {
            name: t.body.as_ref().and_then(|b| b.doc.as_ref()).map_or_else(|| t.name.clone(), |d| d.read(cx).edit.name.clone()),
            asleep: t.body.is_none(),
            playing: t.body.as_ref().is_some_and(|b| b.shell.read(cx).timeline().read(cx).want_playing),
            changed: t.changed,
        }).collect()
    }

    /// What the Mac's save question and Open know of the window: the tab in front and every loaded document.
    fn publish(&self, cx: &mut App) {
        // What a launch after a crash offers to recover (editor_core::crash).
        editor_core::crash::set_open((0..self.tabs.len()).map(|i| self.file_of(i, cx)).collect());
        #[cfg(feature = "native")]
        {
            let front = self.tabs[self.front].body.as_ref().and_then(|b| b.doc.clone());
            let file = self.show_row.then(|| self.file_of(self.front, cx));
            native::set_open(file, front, cx);
            native::set_all_docs(self.tabs.iter().filter_map(|t| t.body.as_ref().and_then(|b| b.doc.clone())).collect(), cx);
            if self.show_row {
                let files: Vec<PathBuf> = (0..self.tabs.len()).map(|i| self.file_of(i, cx)).collect();
                editor_core::prefs::set("tabs", tab_policy::saved(&files, self.front));
            }
        }
        #[cfg(not(feature = "native"))]
        let _ = cx;
    }

    fn say(&self, cx: &App, line: impl Into<String>) {
        if let Some(b) = self.tabs.get(self.front).and_then(|t| t.body.as_ref()) { b.shell.read(cx).note(cx, line); }
    }

    #[cfg(feature = "native")]
    fn open_online(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let root = crate::panels::state::Library::projects_root();
        let mut roots = vec![root.clone()];
        for r in project::link::song_roots() { if !roots.contains(&r) { roots.push(r); } }
        if let Some(f) = editor_core::open_online::here(&id, &roots) { return self.open(f, window, cx); }
        let live = self.tabs.get(self.front).and_then(|t| t.body.as_ref()).and_then(|b| b.shared.live.lock().unwrap().clone());
        let Some(live) = live else { return self.say(cx, "Opening an online project needs the Togeda app's connection: try again in a moment.") };
        self.say(cx, "Opening the online project…");
        let (client, site) = (live.client.clone(), editor_core::share::Site::from_env());
        let job = live.handle.spawn(async move {
            let api = sync::Api::new(site.api.clone(), editor_core::share::credentials(&client, &site));
            editor_core::open_online::fetch(&api, &id, &root).await
        });
        cx.spawn_in(window, async move |this, cx| {
            let got = job.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update_in(cx, |t, window, cx| match got {
                Ok(file) => { macshell::mac::note_recent(&file); t.open(file, window, cx) }
                Err(e) => t.say(cx, e),
            });
        }).detach();
    }

    /// A project into a tab: its tab if it has one, else a new tab.
    pub(super) fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // A copy of a project this Mac has (from another Mac, a download): the project here opens, and the copy's
        // new edits are offered (Bring In), never a second project with the same id.
        if let Some(twin) = editor_core::bringin::twin_of(&path, &crate::panels::state::Library::projects_root()) {
            self.open(twin, window, cx);
            if let Some(shell) = self.tabs.get(self.front).and_then(|t| t.body.as_ref()).map(|b| b.shell.clone()) {
                shell.update(cx, |s, cx| s.offer_bring_in(path, window, cx));
            }
            return;
        }
        if let Some(i) = self.find(&path, cx) { return self.select(i, window, cx); }
        self.closed.retain(|f| !same_project(f, &path));
        let name = name_of(&path);
        self.tabs.push(Tab { file: path, name, body: None, used: 0, seen: 0, changed: false });
        let i = self.tabs.len() - 1;
        self.select(i, window, cx);
    }

    pub(super) fn replace(&mut self, old: PathBuf, new: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.find(&old, cx) else { return self.open(new, window, cx) };
        let name = name_of(&new);
        self.tabs.insert(i + 1, Tab { file: new, name, body: None, used: 0, seen: 0, changed: false });
        if self.front > i { self.front += 1; }
        self.select(i + 1, window, cx);
        let doc = self.tabs[i].body.as_ref().and_then(|b| b.doc.clone());
        if let Some(d) = &doc { d.update(cx, |d, _| d.edit.discard()); }
        self.close_tab(i, true, true, window, cx);
        // Anything its closing wrote beside the old file goes too.
        if let Some(d) = doc { d.update(cx, |d, _| d.edit.discard()); }
        super::edited_dot(cx);
    }

    pub(super) fn new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match editor_core::templates::create_new(&crate::panels::state::Library::projects_root()) {
            Ok(file) => {
                #[cfg(feature = "native")]
                { macshell::mac::note_recent(&file); native_menus::refresh(cx); }
                self.open(file, window, cx);
            }
            Err(e) => self.say(cx, format!("Couldn't make a new project: {e}")),
        }
    }

    /// Brings tab `i` to the front: the old front stops and lets go of the engine, a sleeping tab loads, and tabs the
    /// front doesn't need any more go to sleep.
    pub(super) fn select(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() || (i == self.front && self.tabs[i].body.is_some()) { return; }
        if let Some(b) = self.tabs.get(self.front).and_then(|t| t.body.as_ref()) { Self::send_behind(b, cx); }
        self.activate(i, window, cx);
    }

    /// The tab sent behind stops (nothing plays or records in a tab that isn't in front) and leaves the engine.
    /// A tab with a job running keeps its link (the job runs on it) until the job ends (`release_idle`).
    fn send_behind(b: &Body, cx: &mut Context<Self>) {
        // Its Computer MIDI Keyboard lets go of held notes and leaves the keys to the tab in front.
        b.shell.update(cx, |s, cx| { s.qwerty_let_go(cx); s.behind = true; });
        b.shell.read(cx).timeline().update(cx, |t, cx| if t.rec.is_some() || t.midi_rec.is_some() || t.want_playing { t.play_stop(cx) });
        // Its view and selection are kept now, connected or not: it comes back as it was, awake or after a sleep.
        b.shell.read(cx).timeline().read(cx).keep_view_now(cx);
        if !busy(b, cx) { Self::keep_and_unlink(b, cx); }
    }

    /// What its plug-in windows and controllers hold goes into the project first (`keep_before_unlink`), then the tab
    /// lets go of the engine.
    fn keep_and_unlink(b: &Body, cx: &mut App) {
        if b.shared.live.lock().unwrap().is_some() { b.shell.read(cx).timeline().update(cx, |t, cx| t.keep_before_unlink(cx)); }
        b.shared.unlink();
    }

    /// Tabs behind whose job has ended let go of the engine, and may sleep.
    fn release_idle(&mut self, cx: &mut Context<Self>) {
        let mut any = false;
        for (i, t) in self.tabs.iter().enumerate() {
            if i == self.front { continue; }
            if let Some(b) = &t.body && !busy(b, cx) && b.shared.link.lock().unwrap().is_some() { Self::keep_and_unlink(b, cx); any = true; }
        }
        if any { self.sleep_old(cx); self.publish(cx); }
    }

    fn states(&self, cx: &App) -> Vec<TabState> {
        // A tab with unsaved edits never sleeps (its edits live in its doc until Save or Don't Save).
        self.tabs.iter().map(|t| TabState { loaded: t.body.is_some(), busy: t.body.as_ref().is_some_and(|b| busy(b, cx) || unsaved(b, cx)), used: t.used }).collect()
    }

    fn activate(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.front = i;
        self.clock += 1;
        self.tabs[i].used = self.clock;
        self.tabs[i].changed = false;
        let woke = self.tabs[i].body.is_none();
        if woke {
            match self.load(i, window, cx) {
                Ok(b) => self.tabs[i].body = Some(b),
                Err(e) => {
                    // It doesn't open: its tab goes and the one used last comes back.
                    let name = self.tabs.remove(i).name;
                    let next = self.most_recent().unwrap_or(0);
                    self.activate(next, window, cx);
                    self.say(cx, format!("Couldn't open “{name}”: {e}"));
                    return;
                }
            }
        }
        if let Some(n) = self.tabs[i].body.as_ref().and_then(|b| b.doc.as_ref()).map(|d| d.read(cx).remote_edits) { self.tabs[i].seen = n; }
        if let Some(b) = self.tabs[i].body.as_ref() {
            // A tab that was already loaded connects to the engine again; a new one connects once it has opened.
            self.connect(b, &self.tabs[i].file.clone(), cx);
            let shell = b.shell.clone();
            let s = shell.clone();
            s.update(cx, |s, cx| { s.behind = false; s.claim_sign_in(cx) });
            let focus = shell.read(cx).timeline().read(cx).focus.clone();
            window.focus(&focus, cx);
        }
        self.sleep_old(cx);
        self.publish(cx);
        cx.notify();
    }

    fn most_recent(&self) -> Option<usize> {
        (0..self.tabs.len()).max_by_key(|&i| self.tabs[i].used)
    }

    /// Reads the project, makes its shell.
    fn load(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<Body> {
        let spec = self.tabs[i].file.to_string_lossy().into_owned();
        let (data, opened, _, _) = load(&spec)?;
        let opened = opened.ok_or_else(|| anyhow::anyhow!("that isn't a project"))?;
        let me = editor_core::account::id();
        let mut edit = EditDoc::open(&opened.path, &me)?;
        edit.set_peer_record(editor_core::session::default_data_dir());
        let doc = Doc::new(edit, me);
        let (data, shared) = (Arc::new(data), Arc::new(Shared::default()));
        let shell = proj_shell::make_project(proj_shell::ProjectIn { data: data.clone(), doc: Some(doc), shared: shared.clone() }, window, cx);
        let doc = shell.read(cx).doc();
        let watch = doc.as_ref().map(|d| Self::watch(d, cx));
        Ok(Body { shell, doc, shared, data, _watch: watch })
    }

    /// The tab in front connects to the engine, which then plays its project (the project as it is now).
    fn connect(&self, b: &Body, file: &Path, cx: &mut Context<Self>) {
        if !self.link || b.shared.link.lock().unwrap().is_some() { return; }
        // The project as the tab holds it, unsaved edits included (the file changes only on Save).
        let now = match &b.doc { Some(d) => Ok(super::opened_now(d.read(cx))), None => session::open(file) };
        match now {
            Ok(o) => start_app(o, b.data.clone(), b.shared.clone(), self.app_data.clone()),
            Err(e) => *b.shared.status.lock().unwrap() = format!("No app: {e}"),
        }
    }

    /// At most the front and `KEEP_BACK` last-used tabs stay loaded: older ones save and drop their panels.
    fn sleep_old(&mut self, cx: &mut Context<Self>) { self.sleep_keeping(KEEP_BACK, cx); }

    /// Sleeps loaded tabs behind, least recently used first, until `keep` are left. The front tab and tabs with a job
    /// running stay awake.
    fn sleep_keeping(&mut self, keep: usize, cx: &mut Context<Self>) {
        for i in tab_policy::to_sleep(&self.states(cx), self.front, keep) {
            if let Some(b) = self.tabs[i].body.as_ref() {
                b.shell.read(cx).timeline().read(cx).keep_view_now(cx); // its view and selection, for when it wakes
                if b.shared.live.lock().unwrap().is_some() { Self::keep_and_unlink(b, cx); }
            }
            // Edits since its last Save keep a tab awake (the save question covers loaded tabs only).
            if self.tabs[i].body.as_ref().is_some_and(|b| unsaved(b, cx)) { continue; }
            self.tabs[i].file = self.file_of(i, cx);
            self.tabs[i].name = name_of(&self.tabs[i].file);
            if let Some(b) = self.tabs[i].body.take() { b.shared.unlink(); }
        }
        cx.notify();
    }

    pub(super) fn close(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) { self.close_tab(i, false, false, window, cx) }

    /// What a tab's running jobs would lose, in Quit's words.
    fn job_words(&self, i: usize, cx: &App) -> Vec<String> {
        let Some(b) = self.tabs.get(i).and_then(|t| t.body.as_ref()) else { return vec![] };
        editor_core::export::busy_words(false, false, b.shell.read(cx).exporting(), &b.shared.running_jobs())
    }

    /// Asks before `then` cuts off what is running ("Commit Track is still running, and this stops it."), as Quit does.
    /// `then` runs once the person says yes.
    fn ask_stopping(&mut self, words: Vec<String>, title: &'static str, ok: &'static str, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Tabs, &mut Window, &mut Context<Tabs>) + 'static) {
        #[cfg(feature = "native")]
        {
            let (tx, rx) = tokio::sync::oneshot::channel::<bool>();
            macshell::mac::confirm_stopping(&words, 0, title, ok, move |go| { let _ = tx.send(go); });
            cx.spawn_in(window, async move |this, cx| {
                if rx.await == Ok(true) { let _ = this.update_in(cx, |t, window, cx| then(t, window, cx)); }
            }).detach();
        }
        #[cfg(not(feature = "native"))]
        { let _ = (title, ok, window, then); self.say(cx, format!("Wait for {} to finish before closing.", words.join(" and "))); }
    }

    /// Stops what plays and lets the tab's link to the engine go, whatever still runs in it (its windows were read
    /// before its last save: `close_tab`).
    fn stop_and_unlink(b: &Body, cx: &mut Context<Self>) {
        b.shell.read(cx).timeline().update(cx, |t, cx| if t.rec.is_some() || t.midi_rec.is_some() || t.want_playing { t.play_stop(cx) });
        b.shared.unlink();
    }

    /// Apple's save question for one tab's project; `then` gets true for Save, false for Don't Save (Cancel: nothing).
    fn ask_save(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Tabs, bool, &mut Window, &mut Context<Tabs>) + 'static) {
        #[cfg(feature = "native")]
        {
            let (tx, rx) = tokio::sync::oneshot::channel::<macshell::mac::SaveAnswer>();
            macshell::mac::ask_save(name, move |a| { let _ = tx.send(a); });
            cx.spawn_in(window, async move |this, cx| {
                let save = match rx.await { Ok(macshell::mac::SaveAnswer::Save) => true, Ok(macshell::mac::SaveAnswer::DontSave) => false, _ => return };
                let _ = this.update_in(cx, |t, window, cx| then(t, save, window, cx));
            }).detach();
        }
        // No Mac to ask: Save.
        #[cfg(not(feature = "native"))]
        { let _ = name; then(self, true, window, cx); }
    }

    /// `forced`: the person already said yes to stopping what runs in the tab; `answered`: to the save question.
    fn close_tab(&mut self, i: usize, forced: bool, answered: bool, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() { return; }
        if self.tabs.len() == 1 { return self.close_window(window, cx); }
        if let Some(b) = &self.tabs[i].body {
            if !forced && busy(b, cx) {
                let (words, file) = (self.job_words(i, cx), self.file_of(i, cx));
                return self.ask_stopping(words, "Close this tab?", "Close", window, cx, move |t, window, cx| {
                    if let Some(i) = t.find(&file, cx) { t.close_tab(i, true, false, window, cx) }
                });
            }
            b.shell.read(cx).timeline().update(cx, |t, cx| t.keep_before_unlink(cx));
            // Edits since its last Save: Apple's question first (Save, Don't Save, Cancel).
            if !answered && unsaved(b, cx) {
                let (file, name) = (self.file_of(i, cx), b.doc.as_ref().map(|d| d.read(cx).edit.name.clone()).unwrap_or_default());
                return self.ask_save(&name, window, cx, move |t, save, window, cx| {
                    let Some(i) = t.find(&file, cx) else { return };
                    let Some(d) = t.tabs[i].body.as_ref().and_then(|b| b.doc.clone()) else { return };
                    if save {
                        match d.update(cx, |d, _| d.edit.try_save()) {
                            // Its folder moved or can't be written (#890): Save As… keeps the edits elsewhere, then it closes.
                            Err(e) => {
                                let (name, file) = (d.read(cx).edit.name.clone(), file.clone());
                                return ask_cant_save(&name, &e, cx, move |a, cx| {
                                    let close = move |cx: &mut App| { run(cx, move |t, window, cx| {
                                        if let Some(i) = t.find(&file, cx) { t.close_tab(i, true, true, window, cx); super::edited_dot(cx); }
                                    }); };
                                    match a {
                                        editor_core::save_as::CantSave::SaveAs => save_as_closing(d, cx, move |cx, ok| if ok { close(cx) }),
                                        editor_core::save_as::CantSave::DontSave => { d.update(cx, |d, _| d.edit.discard()); close(cx) }
                                        editor_core::save_as::CantSave::Cancel => {}
                                    }
                                });
                            }
                            Ok(false) => return t.say(cx, "Not saved yet: an agent is writing this project. Try again in a moment."),
                            Ok(true) => {}
                        }
                    } else {
                        d.update(cx, |d, _| d.edit.discard());
                    }
                    t.close_tab(i, true, true, window, cx);
                    super::edited_dot(cx);
                });
            }
            Self::stop_and_unlink(b, cx);
        }
        let file = self.file_of(i, cx);
        self.closed.push(file);
        self.tabs.remove(i);
        if i < self.front {
            self.front -= 1;
        } else if i == self.front {
            // The tab used last comes forward.
            let next = self.most_recent().unwrap_or(0);
            return self.activate(next, window, cx);
        }
        self.sleep_old(cx);
        self.publish(cx);
        cx.notify();
    }

    /// A tab's right-click menu (the old tab row's, web tabBar.ts), the kit's.
    fn tab_menu(&mut self, i: usize, at: gpui::Point<gpui::Pixels>, _window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() { return; }
        let file = self.file_of(i, cx);
        self.menu = Some((at, file));
        cx.notify();
    }

    /// Close Tab, Close Other Tabs, Close Tabs to the Right, Reopen Closed Tab, then Show in Finder and Copy Link for
    /// Agent. Rows name the tab by its file, so a tab that moved while the menu was open is still the one picked.
    fn tab_menu_items(&self, file: &Path, cx: &mut Context<Self>) -> Vec<crate::kit::menu::MenuItem> {
        use crate::kit::menu::MenuItem;
        let (n, at) = (self.tabs.len(), self.find(file, cx).unwrap_or(0));
        let this = cx.weak_entity();
        let run = move |f: fn(&mut Tabs, PathBuf, &mut Window, &mut Context<Tabs>), file: &Path| {
            let (this, file) = (this.clone(), file.to_path_buf());
            move |w: &mut Window, cx: &mut App| { this.update(cx, |t, cx| f(t, file.clone(), w, cx)).ok(); }
        };
        // Rows and greys from `tab_policy::menu`, what each does here.
        tab_policy::menu(n, at, !self.closed.is_empty()).into_iter().map(|(label, can)| {
            let act = match label {
                "-" => return MenuItem::Divider,
                "Close Tab" => run(|t, f, w, cx| if let Some(i) = t.find(&f, cx) { t.close(i, w, cx) }, file),
                "Close Other Tabs" => run(|t, f, w, cx| t.close_others(&f, false, w, cx), file),
                "Close Tabs to the Right" => run(|t, f, w, cx| t.close_others(&f, true, w, cx), file),
                "Reopen Closed Tab" => run(|t, _, w, cx| t.reopen_closed(w, cx), file),
                "Show in Finder" => run(|_, f, _, _| reveal_folder(&f), file),
                _ => run(|t, f, _, cx| t.copy_agent_link(&f, cx), file),
            };
            MenuItem::new(label, act).command_key(label).disabled(!can)
        }).collect()
    }

    /// Close Other Tabs (`right_only`: Close Tabs to the Right): the kept tab comes to the front first, then each other
    /// closes as Cmd+W closes it (a running job or unsaved edits ask first).
    fn close_others(&mut self, keep: &Path, right_only: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(k) = self.find(keep, cx) else { return };
        let gone: Vec<PathBuf> = tab_policy::others(self.tabs.len(), k, right_only).into_iter().map(|i| self.file_of(i, cx)).collect();
        if gone.iter().any(|f| same_project(f, &self.file_of(self.front, cx))) { self.select(k, window, cx); }
        for f in gone { if let Some(i) = self.find(&f, cx) { self.close_tab(i, false, false, window, cx); } }
    }

    /// Copy Link for Agent on a tab (as File's and Projects'): `togeda://project/<id>/<name>` and what to run.
    fn copy_agent_link(&self, file: &Path, cx: &mut App) {
        let Some(i) = self.find(file, cx) else { return };
        let doc = self.tabs[i].body.as_ref().and_then(|b| b.doc.clone());
        let id = doc.as_ref().and_then(|d| d.read(cx).edit.project_id().map(String::from)).or_else(|| project::read_parts(file).ok().and_then(|p| p.project));
        let Some(id) = id else { return self.say(cx, "This project has no link for agents yet.") };
        let name = doc.map_or_else(|| name_of(file), |d| d.read(cx).edit.name.clone());
        let here = editor_core::mac_lock::has_folder(&editor_core::session::default_data_dir(), &id);
        if let Some(folder) = file.parent() { editor_core::agentlink::write_agents_md(folder); }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(editor_core::agentlink::text(&id, &name, here)));
        self.say(cx, "Copied the link for agents.");
    }

    fn reopen_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = self.closed.pop() { self.open(f, window, cx); }
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.tabs.len() as isize;
        if n > 1 { self.select((self.front as isize + by).rem_euclid(n) as usize, window, cx); }
    }

    /// File › Close Window: playback stops, the save question comes from the Mac shell, then the window closes (Togeda
    /// keeps running; Window › Togeda opens the project again).
    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.close_window_with(false, window, cx) }

    fn close_window_with(&mut self, forced: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !forced {
            let mut words: Vec<String> = vec![];
            for i in 0..self.tabs.len() { for w in self.job_words(i, cx) { if !words.contains(&w) { words.push(w); } } }
            if !words.is_empty() {
                return self.ask_stopping(words, "Close the window?", "Close", window, cx, |t, window, cx| t.close_window_with(true, window, cx));
            }
        }
        if let Some(b) = self.tabs.get(self.front).and_then(|t| t.body.as_ref()) {
            b.shell.read(cx).timeline().update(cx, |t, cx| if t.rec.is_some() || t.midi_rec.is_some() || t.want_playing { t.play_stop(cx) });
        }
        // What was still running ends with the window: its tabs let go of the engine.
        let busy_tabs: Vec<usize> = (0..self.tabs.len()).filter(|&i| self.tabs[i].body.as_ref().is_some_and(|b| busy(b, cx))).collect();
        for i in busy_tabs { if let Some(b) = &self.tabs[i].body { Self::keep_and_unlink(b, cx); } }
        #[cfg(feature = "native")]
        { super::native::close_window(cx); let _ = window; }
        #[cfg(not(feature = "native"))]
        window.remove_window();
    }
}

impl Tabs {
    /// The tab menu drawn by the kit (no Mac menu here), until a pick or a click away closes it.
    fn menu_layer(&mut self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use gpui::{anchored, deferred};
        let (at, file) = self.menu.clone()?;
        if self.find(&file, cx).is_none() { self.menu = None; return None; }
        let items = self.tab_menu_items(&file, cx);
        let me = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| { me.update(cx, |t, cx| { t.menu = None; cx.notify(); }).ok(); };
        Some(deferred(anchored().position(at).child(div().occlude().child(crate::kit::menu::Menu::new("tab-menu", items).right_click().min_w(200.).on_close(close)))).with_priority(crate::kit::theme::Z_POP).into_any_element())
    }
}

impl Render for Tabs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let infos = self.infos(cx);
        let front = self.front;
        self.row.update(cx, |r, cx| r.set(infos, front, cx));
        let shell = self.tabs.get(front).and_then(|t| t.body.as_ref()).map(|b| b.shell.clone());
        macro_rules! show { ($d:expr, $($a:ident = $n:expr),*) => { $d$(.on_action(cx.listener(|this, _: &commands::$a, window, cx| this.select($n, window, cx))))* }; }
        let d = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::c(theme::PAGE))
            .on_action(cx.listener(|this, _: &commands::CloseTab, window, cx| { let i = this.front; this.close(i, window, cx) }))
            .on_action(cx.listener(|this, _: &commands::CloseWindow, window, cx| this.close_window(window, cx)))
            .on_action(cx.listener(|this, _: &commands::ReopenClosedTab, window, cx| this.reopen_closed(window, cx)))
            .on_action(cx.listener(|this, _: &commands::NextTab, window, cx| this.step(1, window, cx)))
            .on_action(cx.listener(|this, _: &commands::PreviousTab, window, cx| this.step(-1, window, cx)));
        let root = show!(d, ShowTab1 = 0, ShowTab2 = 1, ShowTab3 = 2, ShowTab4 = 3, ShowTab5 = 4, ShowTab6 = 5, ShowTab7 = 6, ShowTab8 = 7)
            .when(self.show_row, |d| d.child(div().flex_none().h(px(ROW_H)).w_full().child(self.row.clone())))
            .child(div().flex_1().min_h_0().children(shell))
            .children(self.menu_layer(cx));
        super::linux_bar::wrap(root.into_any_element(), &self.bar, window)
    }
}
