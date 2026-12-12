//! The one-process Togeda app (Mac shell plan, Leo 2026-12-01): with the `native` feature this binary is also the
//! engine (crates/engine: the C++ bridge in this process, reached through direct calls) and, on a Mac,
//! has the Swift shell (crates/macshell: the Quit question, recent projects, login launch, links and files).
//! Without the feature nothing here is built and the editor connects to a running Togeda.app as before.
use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui::{App, Entity, Global};
use crate::panels::Doc;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use macshell::{mac, Link};

/// Held for the app's life: dropping it stops the engine.
pub struct Native {
    pub engine: Arc<Mutex<Option<togeda_engine::Engine>>>,
    /// What the shell, the engine and the Finder ask of the editor, handled on the app's thread (`in_app`).
    tx: Tx,
    rx: Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<Req>>>,
}

type Tx = tokio::sync::mpsc::UnboundedSender<Req>;

/// A request for the app's thread (where the project and the windows are).
enum Req {
    /// Togeda's key pressed in a plug-in's window (GPUI's words, "cmd-shift-z").
    Key(String),
    /// A project from the Finder, File › Open…, Open Recent or the Dock.
    Open(PathBuf),
    /// Open in Togeda from the listen view (togeda-bridge://open/p/<id>): the project here, else fetched first.
    OpenOnline(String),
    /// The sign-in page came back (togeda-bridge://auth?code…): the engine trades the code for the session.
    SignInBack(String),
    /// Quit was chosen: the save question, then what's still running.
    Quit,
    /// The Mac's memory is short (true: critical): tabs behind go to sleep.
    Memory(bool),
    /// Reduce Motion and Keyboard Navigation, as the Mac's settings say now.
    Access(bool, bool),
    /// File › Close Window: the save question, then the window closes and Togeda keeps running.
    CloseWindow,
    /// The save question's answer, and what was waiting on it.
    Saved(mac::SaveAnswer, Then),
    /// Sparkle downloaded an update: the editor's bar says so, with Restart.
    UpdateReady,
    /// Off a Mac: macshell queued a question, the open dialog, Show in Folder or the quit for GPUI (desktop_shell.rs).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Shell,
    /// Off a Mac: a second launch with nothing to open brings the window forward (macshell::single::WAKE).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Show,
    /// The update bar's Restart: the save question, what's still running, then Sparkle installs and reopens Togeda.
    Restart,
}

enum Then {
    Quit,
    Restart,
    Open(PathBuf),
    CloseWindow,
}

/// How the menus reach the app's thread.
struct Sender(Tx);
impl Global for Sender {}

/// File › Close Window (Cmd+Shift+W, or Cmd+W on the last tab): the save question, then the window goes; the app keeps
/// running, and Window › Togeda (Cmd+0) or a click on the Dock icon opens the last project again.
pub fn close_window(cx: &mut App) {
    if let Some(s) = cx.try_global::<Sender>() { let _ = s.0.send(Req::CloseWindow); }
}

/// Window › Togeda with no window: the last project opens again (the engine's port is free once this process has
/// ended, so Togeda starts again as File › Open does).
pub fn reopen_closed(cx: &mut App) {
    let Some(p) = cx.try_global::<OpenProject>().and_then(|o| o.path.clone()).or_else(|| last_project().map(PathBuf::from)) else { return };
    ANSWERED.store(true, Ordering::Relaxed);
    reopen_on(&p);
    crate::agents::stop_all();
    cx.quit();
}

/// The open project, for the save question and Open: the window sets it (`set_open`).
struct OpenProject {
    path: Option<PathBuf>,
    doc: Option<Entity<Doc>>,
    all: Vec<Entity<Doc>>,
}
impl Global for OpenProject {}

/// The window's project (its file or folder) and its document: the tab in front.
pub fn set_open(path: Option<PathBuf>, doc: Option<Entity<Doc>>, cx: &mut App) {
    let all = cx.try_global::<OpenProject>().map(|o| o.all.clone()).unwrap_or_default();
    let all = if all.is_empty() { doc.iter().cloned().collect() } else { all };
    cx.set_global(OpenProject { path, doc, all });
}

/// Every project loaded in the window's tabs: the save question covers them all.
pub fn set_all_docs(docs: Vec<Entity<Doc>>, cx: &mut App) {
    let (path, doc) = cx.try_global::<OpenProject>().map(|o| (o.path.clone(), o.doc.clone())).unwrap_or_default();
    cx.set_global(OpenProject { path, doc, all: docs });
}

/// The edited dot as last set (0 off, 1 on, 2 not set yet).
static EDITED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

/// The window's edited dot (macOS's document edited state): on while any open project has edits since its last Save
/// (explicit save, Leo 2026-12-03). Set only when it changes.
pub fn sync_edited(cx: &App) {
    let on = cx.try_global::<OpenProject>().is_some_and(|o| o.all.iter().any(|d| d.read(cx).unsaved()));
    if EDITED.swap(on as u8, Ordering::Relaxed) != on as u8 { mac::set_edited(on); }
}

/// Set once the person answered the save question for a project that's closing, so Quit doesn't ask again.
static ANSWERED: AtomicBool = AtomicBool::new(false);
/// Set once Restart handed the update to Sparkle: the quit it asks for goes ahead without another question.
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// The update bar's Restart (old ui/UpdateBar.tsx): unsaved changes and what's running are asked about first, as Quit
/// does; Togeda never restarts by itself.
pub fn restart_for_update(cx: &mut App) {
    if let Some(s) = cx.try_global::<Sender>() { let _ = s.0.send(Req::Restart); }
}

/// The editor's keys a plug-in's window gives back (native/plugin_host/Keys.h's words), as Logic and Live do: transport,
/// Undo, Save, Split (Cmd+E, and B in the Pro Tools set: commands.rs) and the app's own commands. Arrows, Tab, Esc, Delete and Cut/Copy/Paste/Select All stay the
/// plug-in's, as in the old app (CLAUDE.md "Native keys in the Mac app"); so does Cmd+W, which closes the plug-in.
const PLUGIN_KEYS: &[&str] = &["Space", "Home", "B", "Mod+E", "Mod+Z", "Mod+Shift+Z", "Mod+S", "Mod+O", "Mod+Q", "Mod+H", "Mod+Alt+H", "Mod+,"];

/// "Mod+Shift+Z" (Keys.h) as GPUI writes a keystroke ("cmd-shift-z").
fn keystroke_of(combo: &str) -> Option<String> {
    let mut parts: Vec<&str> = combo.split('+').collect();
    // "Mod+," and "Mod++" end in the key itself.
    let key = if combo.ends_with("++") { parts.truncate(parts.len().saturating_sub(2)); "+" } else { parts.pop()? };
    let mut out = String::new();
    for m in parts {
        out.push_str(match m {
            "Mod" => "cmd-",
            "Ctl" => "ctrl-",
            "Alt" => "alt-",
            "Shift" => "shift-",
            _ => return None,
        });
    }
    let key = match key {
        "Space" => "space".to_string(),
        "Return" | "NumEnter" => "enter".into(),
        "Delete" => "backspace".into(),
        "Escape" => "escape".into(),
        "Tab" => "tab".into(),
        "Home" => "home".into(),
        "End" => "end".into(),
        "PageUp" => "pageup".into(),
        "PageDown" => "pagedown".into(),
        "ArrowLeft" => "left".into(),
        "ArrowRight" => "right".into(),
        "ArrowUp" => "up".into(),
        "ArrowDown" => "down".into(),
        k if k.starts_with("Num") && k.len() == 4 => k[3..].into(),
        k => k.to_lowercase(),
    };
    out.push_str(&key);
    Some(out)
}

/// First thing in main: this program is also the engine's helpers (plug-in scans, plug-ins in their own process).
pub fn run_helper_if_asked() {
    togeda_engine::run_helper_if_asked();
}

/// The channel the shell, the engine and the Finder talk to the editor through, with no engine yet: `boot` starts it
/// (after the first frame, so the window comes first).
pub fn prepare() -> Native {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    Native { engine: Arc::new(Mutex::new(None)), tx, rx: Mutex::new(Some(rx)) }
}

/// What `boot` needs, owned, so a frame callback can start the engine later.
pub fn booter(native: &Native) -> Booter {
    Booter(native.engine.clone(), native.tx.clone())
}

pub struct Booter(Arc<Mutex<Option<togeda_engine::Engine>>>, Tx);

/// The engine in this process, on the editor's data folder, reached directly (`opener`). An engine that can't start
/// (another Togeda already holds the port) leaves the editor to connect to that one through its app-link.json.
/// Main thread: the engine posts back to it.
pub fn boot(Booter(slot, tx): &Booter, app_data: &Path) {
    applink::conn::expect_local();
    let mut cfg = togeda_engine::Config::app();
    cfg.data_dir = app_data.to_path_buf();
    let key_tx = tx.clone();
    let engine = match togeda_engine::Engine::start_with_events(
        cfg,
        Some(Box::new(move |ev| match ev {
            togeda_engine::Event::SongFolder(dir) => mac::note_song_folder(&dir), // the engine posts on the main thread
            togeda_engine::Event::Key { combo, .. } => {
                if let Some(k) = keystroke_of(&combo) {
                    let _ = key_tx.send(Req::Key(k));
                }
            }
            _ => {}
        })),
    ) {
        Ok(e) => {
            println!("engine in this process on port {}", e.port());
            e.set_plugin_keys(PLUGIN_KEYS);
            Some(e)
        }
        Err(e) => {
            eprintln!("{e}; using a running Togeda instead");
            None
        }
    };
    mac::mark("engine ready");
    let started = engine.is_some();
    *slot.lock().unwrap() = engine;
    // The editor reaches its own engine directly (step 9c); one that couldn't start leaves it the running Togeda's socket.
    applink::conn::set_local(started.then(|| togeda_engine::opener(slot.clone())));
}


/// Inside `application().run`, before any window: the Mac shell and where files and links go.
pub fn in_app(native: &Native, cx: &mut App) {
    mac::launch();
    if let Some(mut rx) = native.rx.lock().unwrap().take() {
        let tx = native.tx.clone();
        let engine = native.engine.clone();
        cx.spawn(async move |cx| {
            while let Some(r) = rx.recv().await {
                let _ = cx.update(|cx| handle(r, &tx, &engine, cx));
            }
        })
        .detach();
    }
    // The menu bar, Dock menu and Apple's standard keys (native_menus.rs); a project opened from them opens as a
    // Finder file does.
    cx.set_global(Sender(native.tx.clone()));
    let tx = native.tx.clone();
    super::native_menus::install(
        cx,
        Arc::new(move |path| {
            let _ = tx.send(Req::Open(path));
        }),
    );
    if let Some(dir) = std::env::var_os("HOME").map(|h| Path::new(&h).join("Library/Application Support/DAW Bridge")) {
        mac::start_watchdog(&dir, 4.0);
    }
    let tx = native.tx.clone();
    mac::on_memory_pressure(move |critical| { let _ = tx.send(Req::Memory(critical)); });
    let tx = native.tx.clone();
    mac::on_access_options(move |reduce, keys| { let _ = tx.send(Req::Access(reduce, keys)); });
    // Quit: unsaved changes first (Apple's save question), then what's still running and files still uploading.
    let tx = native.tx.clone();
    // An update Sparkle downloaded waits for the update bar's Restart (Swift Updates.swift).
    let up = native.tx.clone();
    mac::on_update_ready(move |_version| {
        let _ = up.send(Req::UpdateReady);
    });
    // Off a Mac GPUI is the shell (Linux app, Leo 2026-12-11): what macshell asks comes here, and files and links a
    // later launch hands over (`togeda <file>` from the desktop) go where the Mac's Launch Services sends them.
    #[cfg(not(target_os = "macos"))]
    {
        super::desktop_shell::install(cx);
        let wake = native.tx.clone();
        macshell::host::set_waker(move || { let _ = wake.send(Req::Shell); });
        let links = native.tx.clone();
        mac::serve_links(move |urls| route(&links, urls));
    }
    mac::on_should_quit(move || {
        if tx.send(Req::Quit).is_err() {
            editor_core::crash::clean_quit();
            reply_quit(true);
        }
    });
}

fn handle(r: Req, tx: &Tx, engine: &Arc<Mutex<Option<togeda_engine::Engine>>>, cx: &mut App) {
    match r {
        // A key from a plug-in's window goes to the editor's window as if pressed there; the plug-in window keeps
        // the keyboard (Logic, Live).
        Req::Key(k) => {
            let Ok(ks) = gpui::Keystroke::parse_with_os(&k, gpui::OperatingSystem::Mac) else { return };
            if let Some(w) = cx.windows().into_iter().next() {
                // A whole press: the plug-in's window keeps the key-up, and Space waits for one (the hand, timeline_nav.rs).
                let _ = w.update(cx, |_, window, cx| {
                    window.dispatch_keystroke(ks.clone(), cx);
                    window.dispatch_event(gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: ks }), cx);
                });
            }
        }
        Req::Open(path) => {
            // Off a Mac files from the desktop and later launches come here first (route), not from GPUI's thread.
            #[cfg(not(target_os = "macos"))]
            mac::note_recent(&path);
            // A .dawproject, an Ableton Live Set (its samples found on this Mac and copied in) or an .aaf (Premiere,
            // Media Composer, Resolve, Pro Tools) opens as a new local project. The import reads and copies off the
            // window's thread; the project it made then opens as any file does, and the status line says what was left out.
            let ext = path.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if matches!(ext.as_str(), "dawproject" | "als" | "aaf") {
                let tx = tx.clone();
                cx.spawn(async move |cx| {
                    let root = crate::panels::state::Library::projects_root();
                    let from = path.clone();
                    let made = cx.background_executor().spawn(async move {
                        // One import at a time: two picking the same free folder name would write over each other.
                        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
                        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
                        match ext.as_str() {
                            "dawproject" => editor_core::dawproject::import_new(&from, &root).map(|r| (r.line(), r.file)),
                            "als" => editor_core::als::import_new(&from, &root).map(|r| (r.line(), r.file)),
                            _ => editor_core::aaf::import_new(&from, &root).map(|r| (r.line(), r.file)),
                        }
                    }).await;
                    let _ = cx.update(|cx| match made {
                        Ok((line, file)) => { mac::note_recent(&file); super::tabs::say_front(cx, line); let _ = tx.send(Req::Open(file)); }
                        Err(e) => super::tabs::say_front(cx, format!("Couldn't open {}: {e}", path.display())),
                    });
                }).detach();
                return;
            }
            // A project opens in a tab of the window (or comes to its tab); nothing closes, so no save question.
            if super::tabs::open_path(cx, path.clone()) {
                return;
            }
            // With the window closed there is nothing to ask about: Togeda starts again on it.
            if cx.windows().is_empty() {
                return finish(Then::Open(path), engine, cx);
            }
            if is_open(&path, cx) {
                return; // already the window's project
            }
            close_then(Then::Open(path), tx, engine, cx);
        }
        Req::CloseWindow => {
            if !cx.windows().is_empty() { close_then(Then::CloseWindow, tx, engine, cx); }
        }
        // Only the engine holds the verifier the code needs (SignIn.h); the window's connection hands the link on.
        Req::OpenOnline(id) => super::tabs::open_online(cx, id),
        Req::SignInBack(url) => {
            match cx.try_global::<crate::panels::share::SignInLink>() {
                Some(f) => (f.0)(url),
                None => eprintln!("sign-in link received before the window was ready"),
            }
        }
        Req::Memory(critical) => super::tabs::memory_pressure(cx, critical),
        Req::Access(reduce, keys) => {
            cx.set_reduce_motion(reduce || crate::kit::focus::reduce_motion_env());
            crate::kit::focus::set_full_keyboard(cx, keys);
            cx.refresh_windows();
        }
        Req::UpdateReady => {
            cx.set_global(super::shell::UpdateReady);
            cx.refresh_windows();
        }
        Req::Restart => close_then(Then::Restart, tx, engine, cx),
        #[cfg(not(target_os = "macos"))]
        Req::Shell => super::desktop_shell::serve(cx),
        #[cfg(not(target_os = "macos"))]
        Req::Show => super::native_menus::show_togeda(cx),
        #[cfg(target_os = "macos")]
        Req::Shell | Req::Show => {}
        // Sparkle quits Togeda to install the update the person chose to restart for: already asked.
        Req::Quit if INSTALLING.load(Ordering::Relaxed) => { editor_core::crash::clean_quit(); reply_quit(true) }
        Req::Quit => {
            if ANSWERED.load(Ordering::Relaxed) {
                finish(Then::Quit, engine, cx);
            } else {
                close_then(Then::Quit, tx, engine, cx);
            }
        }
        Req::Saved(answer, then) => match answer {
            mac::SaveAnswer::Save => {
                let docs = cx.try_global::<OpenProject>().map(|o| o.all.clone()).unwrap_or_default();
                let saved = docs.into_iter().try_for_each(|d| d.update(cx, |d, _| if d.edit.unsaved() { d.edit.save() } else { Ok(()) }));
                sync_edited(cx);
                match saved {
                    Ok(()) => finish(then, engine, cx),
                    Err(e) => {
                        let name = project_name(cx);
                        // A held file (another project's now): its edits are in a recovery copy in Backups, so going
                        // on loses nothing; the question offers that.
                        let kept = docs_recovered(cx);
                        if let Some(at) = kept {
                            let text = format!("{} Your edits are kept in Backups/{}.", editor_core::edit::save_problem(&e), at.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                            let ok = match then { Then::Quit => "Quit", Then::Restart => "Restart", Then::CloseWindow => "Close", Then::Open(_) => "Open" };
                            let tx = tx.clone();
                            mac::confirm(&format!("“{name}” couldn’t be saved."), &text, ok, "Cancel", move |go| {
                                let quit = matches!(then, Then::Quit);
                                // Going on is Don't Save: the edits are in the copy.
                                if go { let _ = tx.send(Req::Saved(mac::SaveAnswer::DontSave, then)); } else if quit { mac::reply_quit(false); }
                            });
                            return;
                        }
                        // Its folder moved or can't be written (#890): Save As… keeps the edits in a new project and
                        // the close goes on (the next project's save, then `then`); Don't Save goes on without them.
                        let failed = cx.try_global::<OpenProject>().and_then(|o| o.all.iter().find(|d| d.read(cx).unsaved()).cloned());
                        let tx = tx.clone();
                        let quit = matches!(then, Then::Quit);
                        super::tabs::ask_cant_save(&name, &e, cx, move |a, cx| match (a, failed) {
                            (editor_core::save_as::CantSave::SaveAs, Some(d)) => super::tabs::save_as_closing(d, cx, move |_, ok| {
                                if ok { let _ = tx.send(Req::Saved(mac::SaveAnswer::Save, then)); } else if quit { mac::reply_quit(false); }
                            }),
                            (editor_core::save_as::CantSave::DontSave, _) => { let _ = tx.send(Req::Saved(mac::SaveAnswer::DontSave, then)); }
                            _ => if quit { mac::reply_quit(false); },
                        });
                    }
                }
            }
            // Don't Save: the edits since each project's last Save go with the window, their hidden copies too (a
            // held project's edits stay in Backups, set aside by the question above).
            mac::SaveAnswer::DontSave => {
                for d in cx.try_global::<OpenProject>().map(|o| o.all.clone()).unwrap_or_default() {
                    d.update(cx, |d, _| d.edit.discard());
                }
                finish(then, engine, cx)
            }
            mac::SaveAnswer::Cancel => {
                if matches!(then, Then::Quit) {
                    mac::reply_quit(false);
                }
            }
        },
    }
}

/// Where an open project's edits were kept while its file was held (a recovery copy written by the failed save).
fn docs_recovered(cx: &mut App) -> Option<PathBuf> {
    let docs = cx.try_global::<OpenProject>().map(|o| o.all.clone()).unwrap_or_default();
    docs.into_iter().find_map(|d| d.update(cx, |d, _| {
        if d.edit.held().is_none() || !d.edit.unsaved() { return None; }
        d.edit.save_recovery().ok()
    }))
}

fn project_name(cx: &App) -> String {
    cx.try_global::<OpenProject>()
        .and_then(|o| o.all.iter().find(|d| d.read(cx).unsaved()).or(o.doc.as_ref()))
        .map(|d| d.read(cx).edit.name.clone())
        .unwrap_or_else(|| "Untitled".into())
}

/// The window's project is `path` (its .togeda, or its folder).
fn is_open(path: &Path, cx: &App) -> bool {
    let Some(open) = cx.try_global::<OpenProject>().and_then(|o| o.path.clone()) else { return false };
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (a, b) = (canon(path), canon(&open));
    a == b || a.parent() == Some(b.as_path()) || b.parent() == Some(a.as_path())
}

/// Before the project closes: Apple's save question when it has unsaved changes, then `then`.
fn close_then(then: Then, tx: &Tx, engine: &Arc<Mutex<Option<togeda_engine::Engine>>>, cx: &mut App) {
    // What plug-in windows and controllers hold since their last read goes into the projects first.
    super::tabs::keep_before_close(cx);
    // Edits since a project's last Save (the file changes only on Save): Apple's question, Save / Don't Save / Cancel.
    let dirty = cx.try_global::<OpenProject>().is_some_and(|o| o.all.iter().any(|d| d.read(cx).unsaved()));
    if !dirty {
        return finish(then, engine, cx);
    }
    let tx = tx.clone();
    mac::ask_save(&project_name(cx), move |a| {
        let _ = tx.send(Req::Saved(a, then));
    });
}

/// Answers the shell's Quit question. A yes ends the process right after (NSApp's terminate), with no GPUI quit hooks:
/// agents' runs, with everything they started, end here first (Leo 2026-12-07, "when quit stop running in backgroud
/// what ever u run"; a run went on after Quit in Togeda Dev while only `on_app_quit` stopped them).
fn reply_quit(go: bool) {
    if go { crate::agents::stop_all(); }
    mac::reply_quit(go)
}

fn finish(then: Then, engine: &Arc<Mutex<Option<togeda_engine::Engine>>>, cx: &mut App) {
    match then {
        Then::Quit => {
            let uploads = engine.lock().unwrap().as_ref().map_or(0, |e| e.uploads_pending());
            let busy = super::tabs::running(cx);
            mac::confirm_stopping(&busy, uploads, "Quit Togeda?", "Quit", |go| {
                if !go {
                    ANSWERED.store(false, Ordering::Relaxed);
                } else {
                    editor_core::crash::clean_quit(); // a clean quit: the next launch offers no recovery
                }
                reply_quit(go)
            });
        }
        Then::Restart => {
            let uploads = engine.lock().unwrap().as_ref().map_or(0, |e| e.uploads_pending());
            let busy = super::tabs::running(cx);
            mac::confirm_stopping(&busy, uploads, "Restart to update Togeda?", "Restart", |go| {
                if go {
                    // Marked clean only by the quit the update asks for (Req::Quit while INSTALLING): one that fails
                    // to start keeps crash tracking on.
                    INSTALLING.store(true, Ordering::Relaxed);
                    if !mac::install_update() {
                        INSTALLING.store(false, Ordering::Relaxed);
                    } else if cfg!(target_os = "linux") {
                        // Sparkle quits the Mac app itself; on Linux the new AppImage waits for this one to end.
                        editor_core::crash::clean_quit();
                        reply_quit(true);
                    }
                }
            });
        }
        // The window goes; the project stays the one Window › Togeda opens again.
        Then::CloseWindow => {
            let path = cx.try_global::<OpenProject>().and_then(|o| o.path.clone());
            cx.set_global(OpenProject { path, doc: None, all: Vec::new() });
            for w in cx.windows() { let _ = w.update(cx, |_, window, _| window.remove_window()); }
            super::native_menus::refresh(cx);
        }
        // One project a window for now: Togeda opens again on the other one once this one has closed (as Logic
        // closes a project to open another).
        Then::Open(path) => {
            ANSWERED.store(true, Ordering::Relaxed);
            reopen_on(&path);
            editor_core::crash::clean_quit();
            crate::agents::stop_all();
            cx.quit();
        }
    }
}

/// Starts this app again on `path` once this process has ended (the engine's port is free then).
fn reopen_on(path: &Path) {
    // The AppImage itself on Linux ($APPIMAGE): the program inside it goes away with this process.
    let Some(exe) = macshell::autostart::program() else { return };
    let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|x| x == "app")).map(Path::to_path_buf);
    let mut open = match &app {
        Some(app) => {
            let mut c = vec!["open".to_string(), "-n".into(), app.to_string_lossy().into_owned()];
            if let Ok(port) = std::env::var("DAW_BRIDGE_PORT") {
                c.extend(["--env".into(), format!("DAW_BRIDGE_PORT={port}")]);
            }
            c.extend(["--args".into(), path.to_string_lossy().into_owned()]);
            c
        }
        None => vec![exe.to_string_lossy().into_owned(), path.to_string_lossy().into_owned()],
    };
    // Waits up to 30 s for this process to end, then starts the next.
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let cmd: Vec<String> = open.drain(..).map(|a| quote(&a)).collect();
    let script = format!(
        "i=0; while kill -0 {} 2>/dev/null; do i=$((i+1)); [ $i -gt 300 ] && exit 0; sleep 0.1; done; exec {}",
        std::process::id(),
        cmd.join(" ")
    );
    let _ = std::process::Command::new("/bin/sh")
        .args(["-c", &format!("({script}) >/dev/null 2>&1 &")])
        .spawn();
}

/// Files from the Finder and togeda-bridge:// links (GPUI's `Application::on_open_urls`, set before `run`).
pub fn open_urls(native: &Native) -> impl FnMut(Vec<String>) + 'static {
    let tx = native.tx.clone();
    move |urls: Vec<String>| route(&tx, urls)
}

/// Links that came with this launch (off a Mac: `mac::launch_args`), taken as if handed over once the app runs.
pub fn open_later(native: &Native, urls: Vec<String>) {
    if !urls.is_empty() {
        route(&native.tx, urls);
    }
}

/// Sorts files and links for the app's thread: from GPUI on a Mac, from later launches and the command line elsewhere
/// (any thread; File's note in Open Recent is the app thread's, at Req::Open).
fn route(tx: &Tx, urls: Vec<String>) {
    for url in urls {
        match macshell::parse_link(&url) {
            Link::File(path) => {
                #[cfg(target_os = "macos")]
                mac::note_recent(&path);
                let _ = tx.send(Req::Open(path));
            }
            // A project by id: its folder here, else the online project fetched into a new one (tabs.rs).
            Link::Project(id) => {
                let _ = tx.send(Req::OpenOnline(id));
            }
            Link::SignIn(url) => {
                let _ = tx.send(Req::SignInBack(url));
            }
            // A browser wanted the app running; off a Mac also a second launch with nothing to open: to the front.
            Link::Wake => {
                if cfg!(not(target_os = "macos")) {
                    let _ = tx.send(Req::Show);
                }
            }
            Link::Other(_) => {}
        }
    }
}

/// A project the window opened: first in Open Recent and the Dock menu, and the one the next launch opens.
pub fn opened(path: &Path, cx: &mut App) {
    // The editor opens a project's folder or its .togeda; Recent holds the .togeda.
    let file = if path.is_dir() {
        std::fs::read_dir(path)
            .ok()
            .and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "togeda")))
            .unwrap_or_else(|| path.to_path_buf())
    } else {
        path.to_path_buf()
    };
    mac::note_recent(&file);
    super::native_menus::refresh(cx);
}

/// State restoration (Apple's "reopen windows"): with no project named on the command line the window opens the
/// last project the person had open, when it's still there.
pub fn last_project() -> Option<String> {
    mac::recent().into_iter().find(|p| p.exists()).map(|p| p.to_string_lossy().into_owned())
}

/// Nothing open last (a first launch, or Open Recent cleared): the newest project this Mac keeps (not in Trash), as the
/// old window did, else a new local Demo Song in ~/Music/Togeda (editor_core::demo).
pub fn first_project() -> Option<String> {
    let marks = editor_core::projects::Marks::load();
    if let Some(p) = crate::panels::state::Library::scan_all().into_iter().find(|p| !marks.in_trash(&p.file)) {
        return Some(p.file.to_string_lossy().into_owned());
    }
    match editor_core::demo::create(&crate::panels::state::Library::projects_root()) {
        Ok(f) => Some(f.to_string_lossy().into_owned()),
        Err(e) => { eprintln!("Couldn't make the Demo Song: {e}"); None }
    }
}

/// Where the window was, per screen setup (`mac::window_place_name`), kept in the editor's data folder.
fn places_file(app_data: &Path) -> std::path::PathBuf {
    app_data.join("window-places.json")
}

/// The window's last place on this screen setup: windowed, or full screen with the size it goes back to.
pub fn window_bounds(app_data: &Path) -> Option<gpui::WindowBounds> {
    use gpui::{Bounds, WindowBounds, point, px, size};
    let all: serde_json::Value = serde_json::from_slice(&std::fs::read(places_file(app_data)).ok()?).ok()?;
    let p = all.get(mac::window_place_name())?;
    let n = |k: &str| p.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let (w, h) = (n("w")?, n("h")?);
    if w < 400.0 || h < 300.0 {
        return None;
    }
    let b = Bounds { origin: point(px(n("x")?), px(n("y")?)), size: size(px(w), px(h)) };
    Some(match p.get("state").and_then(|s| s.as_str()) {
        Some("fullscreen") => WindowBounds::Fullscreen(b),
        Some("maximized") => WindowBounds::Maximized(b),
        _ => WindowBounds::Windowed(b),
    })
}

/// How much bigger the window reports itself than the size it was opened at (the title bar on a Mac), measured
/// once when it opens windowed.
pub fn frame_pad(asked: gpui::WindowBounds, got: gpui::WindowBounds) -> (f32, f32) {
    match (asked, got) {
        (gpui::WindowBounds::Windowed(a), gpui::WindowBounds::Windowed(g)) => (
            (f32::from(g.size.width) - f32::from(a.size.width)).clamp(0.0, 64.0),
            (f32::from(g.size.height) - f32::from(a.size.height)).clamp(0.0, 64.0),
        ),
        _ => (0.0, 0.0),
    }
}

/// Keeps the window's place as it moves or resizes (called from the window's bounds observer).
pub fn save_window_bounds(app_data: &Path, bounds: gpui::WindowBounds, pad: (f32, f32)) {
    use gpui::WindowBounds;
    let (state, mut b) = match bounds {
        WindowBounds::Windowed(b) => ("windowed", b),
        WindowBounds::Maximized(b) => ("maximized", b),
        WindowBounds::Fullscreen(b) => ("fullscreen", b),
    };
    b.size.width -= gpui::px(pad.0);
    b.size.height -= gpui::px(pad.1);
    let file = places_file(app_data);
    let mut all: serde_json::Value = std::fs::read(&file)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .filter(|v: &serde_json::Value| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    all[mac::window_place_name()] = serde_json::json!({
        "state": state,
        "x": f32::from(b.origin.x), "y": f32::from(b.origin.y),
        "w": f32::from(b.size.width), "h": f32::from(b.size.height),
    });
    let _ = std::fs::create_dir_all(app_data);
    let tmp = file.with_extension("json.tmp");
    if std::fs::write(&tmp, all.to_string()).is_ok() {
        let _ = std::fs::rename(tmp, file);
    }
}
