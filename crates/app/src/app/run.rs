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
    #[cfg(feature = "native")]
    // The engine starts after the window's first frame (see below); `--check` has no window, so it starts at once.
    let native = (!no_app && !bench).then(|| if check_only { native::start_engine(&app_data, true) } else { native::prepare() });
    #[cfg(feature = "native")]
    if native.is_some() && !check_only && spec == "synthetic:100x50" {
        if let Some(p) = native::last_project() {
            spec = p; // state restoration: the project that was open last
        }
    }
    if check_only {
        return check(&spec, &app_data, seconds.unwrap_or(1.0));
    }

    let (data, opened, t_open, t_peaks) = load(&spec, media)?;
    #[cfg(feature = "native")]
    macshell::mac::mark("project open");
    // A real project edits: the editor opens the same file (per-user undo, saves back to it).
    let doc = match (&opened, bench) {
        (Some(o), false) => Some(Doc::new(EditDoc::open(&o.path, "gpui")?, "gpui".into())),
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
    let connect_with = (data.clone(), shared.clone(), app_data.clone());
    #[cfg(feature = "native")]
    let mut to_connect = to_connect;
    #[cfg(not(feature = "native"))]
    if let Some(o) = to_connect {
        start_app(o, connect_with.0, connect_with.1, connect_with.2);
    }

    let app = application();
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
                    traffic_light_position: Some(point(px(CHROME_X), px((TOOLBAR_H - 16.0) / 2.0))), // ds-ok: AppKit's 16 px window buttons
                }),
                ..Default::default()
            },
            move |window, cx| {
                kit::init(cx);
                crate::info::Info::init(cx);
                commands::init(cx);
                #[cfg(feature = "native")]
                native_menus::set_editor_menus(cx, std::sync::Arc::new(commands::menus));
                let doc = doc.map(|d| cx.new(|_| d));
                #[cfg(feature = "native")]
                native::set_open(opened_path.clone(), doc.clone(), cx); // the save question and Open know it
                if let Some(d) = &doc {
                    crate::agents::attach(d, cx, |m| eprintln!("agents: {m}"));
                }
                let mix = cx.new(|_| Mix::new());
                let side = doc.clone().map(|d| cx.new(|cx| SidePanel::new(d, SideKind::Comments, cx)));
                let timeline = cx.new(|cx| {
                    let lanes = cx.new(|_| Lanes::default());
                    let mut subs: Vec<Subscription> = doc
                        .iter()
                        .map(|d| {
                            cx.subscribe(d, |this: &mut Timeline, _, ev: &DocEvent, cx| match ev {
                                DocEvent::Changed => this.refresh(cx),
                                DocEvent::Show { tick } => {
                                    this.show(tick / project::PPQ);
                                    cx.notify();
                                }
                                DocEvent::OpenPin(id) => this.open_pin(id, cx),
                                DocEvent::Selected(_) | DocEvent::ClipsSelected => this.sync_menus(cx),
                                DocEvent::Compose => {}
                            })
                        })
                        .collect();
                    subs.push(cx.observe(&lanes, |_, _, cx| cx.notify()));
                    Timeline {
                        view: View { x_beats: 0.0, y_px: 0.0, ppb: 12.0, playhead: 0.0, launch_w: 0.0, band_h: 0.0 },
                        bench: bench.then(|| bench::Bench::new(spec.clone())),
                        quit_at: seconds.map(|s| Instant::now() + Duration::from_secs_f64(s)),
                        shared,
                        focus: cx.focus_handle(),
                        stopped_at: 0.0,
                        want_playing: false,
                        autoplay,
                        doc: doc.clone(),
                        sel: Default::default(),
                        behind: Default::default(),
                        drag: None,
                        data,
                        area: Rc::new(Cell::new((0.0, TOOLBAR_H, 0.0, 0.0))),
                        chrome_move: Rc::default(),
                        in_shell: false,
                        _subs: subs,
                        mix: {
                            cx.subscribe(&mix, Timeline::on_mix).detach();
                            mix.clone()
                        },
                        patch: Default::default(),
                        knob: None,
                        launcher_on: crate::prefs::get_bool("launcher").unwrap_or(false),
                        tb: Default::default(),
                        picture: None,
                        picture_on: false,
                        picture_path: None,
                        picture_sub: None,
                        picture_song: (0, 0),
                        pop_check: 0,
                        pop_at: None,
                        launch_first: 0,
                        launch_drag: None,
                        range_drag: None,
                        takes_shown: HashSet::new(),
                        lane_sel: None,
                        lane_drag: None,
                        curve_click: None,
                        reorder: None,
                        take_edit: None,
                        scrolling: false,
                        height_drag: None,
                        sel_history: Default::default(),
                        rec: None,
                        rec_busy: false,
                        midi_rec: None,
                        midi_thru: None,
                        strip: None,
                        quant: None,
                        process: None,
                        ask: None,
                        float: Default::default(),
                        pins: vec![],
                        pin_open: None,
                        pointer: None,
                        clipboard: Default::default(),
                        play_from: None,
                        ctx_menu: None,
                        hover_clip: None,
                        looped: Default::default(),
                        loop_drag: None,
                        sec_drag: None,
                        naming: None,
                        head_naming: None,
                        pills: Default::default(),
                        overview_on: crate::prefs::get_bool("overview").unwrap_or(true),
                        ov_drag: None,
                        ov_held: None,
                        ov_strip: Default::default(), tempo_choice: crate::prefs::get_bool("tempoTrack"), tempo_sel: None, tempo_drag: None, tempo_hover: None, plan: Default::default(),
                        lanes,
                    }
                });
                timeline.update(cx, |t, cx| { t.load_loop(cx); t.refresh_pins(cx); t.watch_plugin_windows(cx); });
                // Opened from another alternative of the project: the same spot (editor_core::alternatives::Spot).
                let spot = doc.as_ref().and_then(|d| editor_core::alternatives::Spot::take(&d.read(cx).edit.path));
                if let Some(s) = &spot { timeline.update(cx, |t, cx| t.apply_spot(s, cx)); }
                // Playing or recording keeps the Mac awake; idle Togeda lets it sleep (exports join when the editor has them).
                #[cfg(feature = "native")]
                {
                    let was = std::cell::Cell::new(false);
                    cx.observe(&timeline, move |t, cx| {
                        let t = t.read(cx);
                        let busy = t.want_playing || t.rec.is_some();
                        if was.replace(busy) != busy {
                            macshell::mac::set_busy(busy);
                        }
                    })
                    .detach();
                    // Closing the editor mid-play must not keep the Mac awake.
                    cx.observe_release(&timeline, |_, _| macshell::mac::set_busy(false)).detach();
                }
                let focus = timeline.read(cx).focus.clone();
                window.focus(&focus, cx);
                #[cfg(feature = "native")]
                if let Some(dir) = places {
                    // GPUI on a Mac opens a window at a content size but reports its frame (title bar included):
                    // keep the place minus that difference, or it grows by a title bar each launch.
                    let pad = native::frame_pad(window_bounds, window.window_bounds());
                    native::save_window_bounds(&dir, window.window_bounds(), pad);
                    // Keeps the window's place as it moves, resizes or goes full screen.
                    timeline.update(cx, |_, cx| {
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
                let shell = cx.new(|cx| Shell::new(timeline, doc, side, mix, cx));
                if let Some(from) = spot.and_then(|s| s.bring_from) { shell.update(cx, |s, cx| s.resume_alt(Some(from), window, cx)); }
                shell
            },
        )
        .unwrap();
        cx.activate(true);
    });
    Ok(())
}
