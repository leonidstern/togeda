//! The program: arguments, the window, and what is wired together at start.
use super::*;

pub fn run() -> anyhow::Result<()> {
    #[cfg(feature = "native")]
    native::run_helper_if_asked();
    LAUNCH.set(Instant::now()).ok();
    #[cfg(feature = "native")]
    macshell::mac::mark("run start");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut spec = "synthetic:100x50".to_string();
    let mut bench = false;
    let mut media = None;
    let mut seconds = None;
    let mut app_data = session::default_data_dir();
    let mut no_app = false;
    let mut autoplay = false;
    let mut check_only = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--bench" => {
                bench = true;
                if let Some(s) = it.next() {
                    spec = s.clone();
                }
            }
            "--check" => {
                check_only = true;
                if let Some(s) = it.next() {
                    spec = s.clone();
                }
            }
            "--media" => media = it.next().map(PathBuf::from),
            "--app-data" => app_data = it.next().map(PathBuf::from).unwrap_or(app_data),
            "--no-app" => no_app = true,
            "--play" => autoplay = true,
            "--seconds" => seconds = it.next().and_then(|s| s.parse::<f64>().ok()),
            "-h" | "--help" => {
                println!("gpui-timeline [project folder|file.togeda|synthetic:TxC] [--app-data DIR] [--no-app] [--play] [--seconds N] [--media DIR]\ngpui-timeline --check <project> [--app-data DIR] [--seconds N]\ngpui-timeline --bench <file.togeda|synthetic:TxC> [--media DIR]");
                return Ok(());
            }
            s => spec = s.to_string(),
        }
    }
    // Whether the last launch quit cleanly (a crash or a forced quit leaves its marker): what was open and playing
    // then decides Recover and safe mode at open (editor_core::crash). This launch's marker goes at a clean quit.
    if !bench && !check_only && !no_app {
        if let Some(last) = editor_core::crash::start(&app_data) { eprintln!("the last launch didn't quit cleanly: {} projects open, playing {:?}", last.open.len(), last.playing); }
    }
    // The `togeda` command for agents: ~/.togeda/bin/togeda runs this app's own copy (editor_core::cli_shim). Togeda Dev
    // writes it only when none works, so it never takes the command from the installed app.
    if !bench && !check_only && !no_app {
        std::thread::spawn(|| {
            let Ok(exe) = std::env::current_exe() else { return };
            let (Some(cli), Some(home)) = (editor_core::cli_shim::bundled(&exe), std::env::var_os("HOME")) else { return };
            let dev = exe.ancestors().nth(3).and_then(|a| a.file_stem()).is_some_and(|n| n.to_string_lossy().ends_with(" Dev"));
            if let Err(e) = editor_core::cli_shim::install(Path::new(&home), &cli, !dev) { eprintln!("the togeda command wasn't set up: {e}"); }
        });
    }
    // The first start after the update from the old window: what it kept for this person comes over, once.
    let old_last = (!bench && !check_only).then(|| editor_core::migrate::run_launch(&app_data)).flatten();
    #[cfg(feature = "native")]
    // The engine starts after the window's first frame (see below); `--check` has no window, so it starts at once.
    let native = (!no_app && !bench).then(|| if check_only { native::start_engine(&app_data, true) } else { native::prepare() });
    // The tabs the last launch had open: the front one opens now, the rest wait asleep beside it.
    #[allow(unused_mut)]
    let mut around: (Vec<PathBuf>, Vec<PathBuf>) = (vec![], vec![]);
    #[cfg(feature = "native")]
    if native.is_some() && !check_only && spec == "synthetic:100x50" {
        let saved = editor_core::prefs::get("tabs").and_then(|v| editor_core::tab_policy::restore(&v, |p| p.exists()));
        if let Some((mut files, front)) = saved {
            let after = files.split_off(front + 1);
            let at = files.pop().unwrap();
            spec = at.to_string_lossy().into_owned();
            around = (files, after);
        } else if let Some(p) = native::last_project().or_else(|| old_last.as_ref().map(|p| p.to_string_lossy().into_owned())).or_else(native::first_project) {
            spec = p; // state restoration: the project that was open last
        }
    }
    let _ = &old_last;
    if check_only {
        return check(&spec, &app_data, seconds.unwrap_or(1.0));
    }

    let (data, opened, t_open, t_peaks) = load(&spec, media)?;
    #[cfg(feature = "native")]
    macshell::mac::mark("project open");
    // A real project edits: the editor opens the same file (per-user undo, saves back to it).
    let doc = match (&opened, bench) {
        (Some(o), false) => {
            let me = editor_core::account::id();
            let mut edit = EditDoc::open(&o.path, &me)?;
            edit.set_peer_record(editor_core::session::default_data_dir());
            Some(Doc::new(edit, me))
        }
        _ => None,
    };
    println!(
        "opened {spec}: {} tracks, {} clips, {} peak files; open {:.0} ms, peaks {:.0} ms",
        data.project.tracks.len(),
        data.project.clip_count(),
        data.peaks.lock().unwrap().len(),
        t_open.as_secs_f64() * 1e3,
        t_peaks.as_secs_f64() * 1e3
    );
    let data = Arc::new(data);
    let shared = Arc::new(Shared::default());
    let tab_file = opened.as_ref().filter(|_| !bench).map(|o| o.path.clone());
    #[cfg(feature = "native")]
    let opened_path = opened.as_ref().filter(|_| !bench).map(|o| o.path.clone());
    // The editor's link to the engine: with the engine in this process it connects once that has started (after the
    // first frame), else now.
    let to_connect = if let (Some(o), false, false) = (opened, bench, no_app) {
        Some(o)
    } else {
        *shared.status.lock().unwrap() = if bench { String::new() } else { "No app: not connected".into() };
        None
    };
    let tab_link = to_connect.is_some();
    let connect_with = (data.clone(), shared.clone(), app_data.clone());
    #[cfg(feature = "native")]
    let mut to_connect = to_connect;
    #[cfg(not(feature = "native"))]
    if let Some(o) = to_connect {
        start_app(o, connect_with.0, connect_with.1, connect_with.2);
    }

    let app = application().with_assets(kit::icon::Assets); // the icons (kit/icon.rs)
    #[cfg(feature = "native")]
    if let Some(n) = &native {
        app.on_open_urls(native::open_urls(n));
        app.on_reopen(|cx| native_menus::show_togeda(cx));
    }
    app.run(move |cx: &mut App| {
        #[cfg(feature = "native")]
        if let Some(n) = &native {
            native::in_app(n, cx);
            if let Some(p) = &opened_path {
                native::opened(p, cx); // Open Recent and the next launch's project
            }
        }
        if bench {
            gpui::set_trace_enabled(true);
        }
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx); // ds-ok: window size
        #[allow(unused_mut)]
        let mut window_bounds = WindowBounds::Windowed(bounds);
        #[cfg(feature = "native")]
        let places = native.is_some().then(|| app_data.clone());
        #[cfg(feature = "native")]
        if let Some(b) = places.as_deref().and_then(native::window_bounds) {
            window_bounds = b; // where it was on this screen setup
        }
        let title = data.project.name.clone(); // the Window menu's and Mission Control's name
        cx.open_window(
            WindowOptions {
                window_bounds: Some(window_bounds),
                // The toolbar is the title bar (Mac HIG, unified toolbar): the window buttons sit inside it.
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(title.into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(CHROME_X), px(((if tab_file.is_some() { crate::panels::tabs::HEIGHT } else { TOOLBAR_H }) - 16.0) / 2.0))), // ds-ok: AppKit's 16 px window buttons
                }),
                window_min_size: Some(min_window_size()),
                ..Default::default()
            },
            move |window, cx| {
                kit::init(cx);
                crate::info::Info::init(cx);
                commands::init(cx);
                super::trace_hooks::init(&app_data, cx);
                #[cfg(feature = "native")]
                native_menus::set_editor_menus(cx, std::sync::Arc::new(commands::menus));
                let shell = proj_shell::make_project(proj_shell::ProjectIn { spec: spec.clone(), data: data.clone(), doc, shared: shared.clone(), bench, seconds, autoplay }, window, cx);
                if tab_file.is_none() {
                    // No tab bar: the window buttons sit in the toolbar's row (traffic_light_position above).
                    shell.read(cx).timeline().update(cx, |t, _| t.buttons_here = true);
                }
                #[cfg(feature = "native")]
                native::set_open(opened_path.clone(), shell.read(cx).doc(), cx); // the save question and Open know it
                #[cfg(feature = "native")]
                if let Some(dir) = places {
                    // GPUI on a Mac opens a window at a content size but reports its frame (title bar included):
                    // keep the place minus that difference, or it grows by a title bar each launch.
                    let pad = native::frame_pad(window_bounds, window.window_bounds());
                    native::save_window_bounds(&dir, window.window_bounds(), pad);
                    // Keeps the window's place as it moves, resizes or goes full screen.
                    shell.update(cx, |_, cx| {
                        cx.observe_window_bounds(window, move |_, w, _| {
                            native::save_window_bounds(&dir, w.window_bounds(), pad)
                        })
                        .detach()
                    });
                }
                // After the first frame is drawn: the engine, then the editor's link to it (they used to come
                // before the window and held it back).
                #[cfg(feature = "native")]
                {
                    let booter = native.as_ref().map(native::booter);
                    let boot_dir = app_data.clone();
                    let to_connect = to_connect.take();
                    let (data, shared, dir) = connect_with;
                    // Runs once: after the second frame, or after 1 s when no frame comes (screen asleep or locked,
                    // a script), so the engine never waits on a window nobody sees.
                    let go: std::rc::Rc<std::cell::RefCell<Option<Box<dyn FnOnce()>>>> = std::rc::Rc::new(std::cell::RefCell::new(Some(Box::new(move || {
                        if let Some(b) = &booter {
                            native::boot(b, &boot_dir, false);
                        }
                        if let Some(o) = to_connect {
                            start_app(o, data, shared, dir);
                        }
                    }))));
                    let by_frame = go.clone();
                    window.on_next_frame(move |window, _| {
                        window.on_next_frame(move |_, _cx| {
                            macshell::mac::mark("first frame");
                            if let Some(f) = by_frame.borrow_mut().take() {
                                f();
                            }
                        });
                    });
                    cx.spawn(async move |cx| {
                        cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                        let _ = cx.update(|_| {
                            if let Some(f) = go.borrow_mut().take() {
                                f();
                            }
                        });
                    })
                    .detach();
                }
                let (tab_data, tab_shared) = (data.clone(), shared.clone());
                cx.new(|cx| tabs::Tabs::new(shell, tab_file, tab_shared, tab_data, tab_link && !no_app, app_data.clone(), around, window, cx))
            },
        )
        .unwrap();
        cx.activate(true);
    });
    editor_core::crash::clean_quit(); // where the run loop returns (not on a Mac, whose quit ends the process)
    Ok(())
}

/// The smallest the window goes (the old Togeda window's `minSize`): under it the toolbar, the Detail View and the
/// headers would overlap or be cut off.
pub(super) fn min_window_size() -> gpui::Size<gpui::Pixels> {
    size(px(960.0), px(600.0)) // ds-ok: window size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_has_a_minimum_size() {
        let s = min_window_size();
        assert_eq!((f32::from(s.width), f32::from(s.height)), (960.0, 600.0));
    }

    #[test]
    fn a_job_is_listed_until_its_task_ends() {
        let shared = Arc::new(Shared::default());
        assert!(shared.running_jobs().is_empty());
        let a = shared.job("Commit Track");
        let b = shared.job("Commit Track");
        assert_eq!(shared.running_jobs(), ["Commit Track", "Commit Track"]);
        drop(a);
        assert_eq!(shared.running_jobs(), ["Commit Track"]);
        drop(b);
        assert!(shared.running_jobs().is_empty());
        // What Quit asks about while it runs.
        let _k = shared.job("Update Kit");
        assert_eq!(editor_core::export::busy_words(false, false, false, &shared.running_jobs()), ["Update Kit"]);
    }
}
