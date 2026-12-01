//! The one-process Togeda app (Mac shell plan, Leo 2026-12-01): with the `native` feature this binary is also the
//! engine (editor/engine: the C++ bridge in this process, reached through app-link.json as before) and, on a Mac,
//! has the Swift shell (editor/macshell: the Quit question, recent projects, login launch, links and files).
//! Without the feature nothing here is built and the editor connects to a running Togeda.app as before.
use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui::App;
use macshell::{mac, Link};

/// Held for the app's life: dropping it stops the engine.
pub struct Native {
    pub engine: Arc<Mutex<Option<togeda_engine::Engine>>>,
}

/// First thing in main: this program is also the engine's helpers (plug-in scans, plug-ins in their own process).
pub fn run_helper_if_asked() {
    togeda_engine::run_helper_if_asked();
}

/// Before the editor connects: the engine in this process, on the editor's data folder (so app-link.json is where
/// the editor looks). An engine that can't start (another Togeda already holds the port) leaves the editor to
/// connect to that one.
/// `no_window`: `--check`, where nothing runs the Mac's main queue, so the engine keeps a thread of its own.
pub fn start_engine(app_data: &Path, no_window: bool) -> Native {
    let mut cfg = togeda_engine::Config::app();
    cfg.data_dir = app_data.to_path_buf();
    cfg.own_thread = no_window;
    cfg.null_out = !cfg!(target_os = "macos"); // Linux has no output of the engine's: a clock pulls it
    let engine = match togeda_engine::Engine::start_with_events(
        cfg,
        Some(Box::new(|ev| {
            if let togeda_engine::Event::SongFolder(dir) = ev {
                mac::note_song_folder(&dir); // the engine posts on the main thread
            }
        })),
    ) {
        Ok(e) => {
            println!("engine in this process on port {}", e.port());
            Some(e)
        }
        Err(e) => {
            eprintln!("{e}; using a running Togeda instead");
            None
        }
    };
    Native { engine: Arc::new(Mutex::new(engine)) }
}

/// Inside `application().run`, before any window: the Mac shell and where files and links go.
pub fn in_app(native: &Native, cx: &mut App) {
    mac::launch();
    // The menu bar, Dock menu and Apple's standard keys (native_menus.rs); a project opened from them goes to the
    // engine as a Finder file does.
    let engine = native.engine.clone();
    crate::native_menus::install(
        cx,
        Arc::new(move |path| {
            if let Some(e) = engine.lock().unwrap().as_ref() {
                e.offer_file(&path);
            }
        }),
    );
    if let Some(dir) = std::env::var_os("HOME").map(|h| Path::new(&h).join("Library/Application Support/DAW Bridge")) {
        mac::start_watchdog(&dir, 4.0);
    }
    // Quit: ask before cutting off what's running (exports and recordings join this list as the editor gets them),
    // and files still uploading.
    let engine = native.engine.clone();
    mac::on_should_quit(move || {
        let uploads = engine.lock().unwrap().as_ref().map_or(0, |e| e.uploads_pending());
        let busy: Vec<String> = Vec::new();
        mac::confirm_stopping(&busy, uploads, "Quit Togeda?", "Quit", mac::reply_quit);
    });
}

/// Files from the Finder and togeda-bridge:// links (GPUI's `Application::on_open_urls`, set before `run`).
pub fn open_urls(native: &Native) -> impl FnMut(Vec<String>) + 'static {
    let engine = native.engine.clone();
    move |urls: Vec<String>| {
        for url in urls {
            match macshell::parse_link(&url) {
                Link::File(path) => {
                    mac::note_recent(&path);
                    if let Some(e) = engine.lock().unwrap().as_ref() {
                        e.offer_file(&path);
                    }
                }
                // Opening another project and sign-in go to the editor's session once it has them (applink
                // `signInBack`, the Projects list); until then they're noted.
                Link::Project(id) => println!("open project {id}"),
                Link::SignIn(_) => println!("sign-in link received"),
                Link::Wake | Link::Other(_) => {}
            }
        }
    }
}
