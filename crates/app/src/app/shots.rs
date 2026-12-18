//! Shots with no screen (Leo 2026-12-02, "any ways to capture screens of the app much faster?", "yes", "can u use it
//! now for tests etc?"): the editor is drawn by GPUI's headless app with the platform's offscreen renderer (Metal on
//! a Mac, wgpu on Linux, software Vulkan in a container) and read back as an image. No window, no Screen Recording
//! permission, no screen grab; runs where no window can open (the Mac runner, the cloud). About 9 ms a 2880x1800
//! shot on an M5 Max, 51 ms with software drawing.
//!
//! `Shooter` is the API for tests and tools: open a project, run steps (keys, commands, clicks), save shots.
//! The `shots` binary is the same for agents and scripts:
//!   shots <project folder | file.togeda | synthetic:TxC> [--size 1440x900] [--out DIR] [--bench N] [step ...]
//! Steps, run in order: `key:cmd-e` (keystrokes, space-separated inside one step: `key:"cmd-a delete"`),
//! `do:ShowDetailView` (a command from commands.rs, by its name), `click:600,200` and `right:600,200` (points in the
//! window), `move:600,200`, `wait:300` (ms of the app's clock: timers, animations), `shot:name` (saves name.png).
//! With no `shot:` step one `shot.png` is saved at the end. `--bench N` times N more shots of the last state.
//!
//! Checks without pixels (Leo 2026-12-02, after LoopUI's agent CLI: "ok" on the UI tree as text, saved scripts and
//! work per frame): `state` prints what the window shows as words (`Shell::glance`: the view, what is open, the
//! selection, the playhead, the info bar), `frame` draws one frame as the app would and keeps its cost (`frame.ms`,
//! `frame.quads`, `frame.paths`, `frame.glyphs`, `frame.images`, `frame.shadows`, and `frame.allocs`/`frame.alloc_kb`
//! in the shots binary, whose allocator counts), and `expect:key=value` checks one
//! of them (`=` equal, `~` contains, `<` and `>` numbers; `expect:selected_clips=2`, `expect:info~Split`,
//! `expect:frame.quads<4000`); `expect:pixel@x,y=rrggbb` checks the color drawn at a point (within 2 a channel). A failed expect stops the run with its step and what the window showed.
//! `shots --test a.test [b.test …]` runs saved scripts: one step a line, `#` comments, `open: <project>` and
//! `size: WxH` lines first (`resize:WxH` changes it mid-script); every script opens its own window, the run fails (exit 1) when any expect fails.
use super::*;
use gpui::{AnyWindowHandle, HeadlessAppContext, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase};
use image::RgbaImage;

#[path = "shots_monkey.rs"]
mod monkey;

/// The editor on a project, drawn offscreen.
pub struct Shooter {
    cx: HeadlessAppContext,
    /// The UI zoom it was opened at (1.5 = 150 %, app/zoom.rs): window points times it are screen points.
    zoom: f32,
    win: AnyWindowHandle,
    shell: gpui::WindowHandle<super::shell::Shell>,
    /// The last `frame` step's cost, read by `expect:frame.*`.
    frame: Vec<(&'static str, String)>,
    /// `--test`: `state` and `frame` steps print nothing, so each script is one line.
    pub quiet: bool,
    /// Values a `keep:` step noted, for `same:` and `changed:`.
    kept: std::collections::HashMap<String, String>,
    kept_song: Vec<String>,  // the song as `keep:song_sig` saw it (JSON lines), for what `same:song_sig` names
    /// The feedback trace's count of events logged when this window opened (`Trace::logged`): `trace:` writes the ones
    /// after it, all that's kept if the ring let go of the start.
    trace_from: u64,
    /// `flicker:<step>`: every frame drawn while the step's work runs (a frame after each task, as the app draws on
    /// the next vsync while work goes on), as what each 24 pt tile of the window shows; None when not watching.
    watch: Option<Vec<std::collections::HashMap<u32, u64>>>,
    /// Where the pointer last went (points): the tiles round it may change and change back (a pressed look).
    pointer: (f32, f32),
    /// The last `flicker:` step's time spent drawing and reading its frames (left out of its own time) and its
    /// slowest frame's draw, both in ms.
    pub watch_ms: f64,
    pub watch_max: f64,
    /// The last `flicker:` step's own time, press to settled, its frames' drawing left out (ms).
    pub step_ms: f64,
    /// Time spent running background tasks inside `park` (the headless scheduler runs them on this thread; the app
    /// runs them on others, so a step's time leaves them out).
    bg_ms: f64,
    /// `media:fake`: a made-up sound handed out as every file's samples when the deep zoom asks (the app's media
    /// store, answering by the next frame); None, the samples never come (no app).
    media: Option<Arc<Vec<f32>>>,
    /// The last `run:`'s wave flips: frames where a clip's waveform was drawn from the other source (samples or
    /// peaks) for one or two frames and then the first again (the zoom flicker, Leo 2026-12-07).
    pub wave_flips: usize,
    /// The last `run:`'s clips drawn from their samples in at least one frame.
    pub wave_samples: usize,
}

/// Frames kept a step at most: past it the work runs without frames (a long step's cost stays bounded).
const WATCH_FRAMES: usize = 40;
/// A tile of the window, in points, for `flicker:`.
const TILE: f32 = 24.0;

/// How a comparison that didn't hold begins (after shots' "line N: "): every other step error begins with the step's
/// own text, so no expect line, however it is written, can look like a check that failed (feedback-test.mjs and the
/// monkey tell the two apart by it).
pub(crate) const CHECK_FAILED: &str = "check failed: ";

fn check_failed(check: &str, why: String) -> anyhow::Error {
    anyhow::anyhow!("{CHECK_FAILED}expect:{check} — {why}")
}

impl Shooter {
    /// Opens `spec` (a project folder, a .togeda or `synthetic:TxC`) in a window of `w`x`h` points (shots are 2x).
    pub fn open(spec: &str, w: f32, h: f32) -> anyhow::Result<Self> { Self::open_as(spec, w, h, "gpui") }

    /// `open` with the window's person named `user` (whose edits and comments these are).
    pub fn open_as(spec: &str, w: f32, h: f32, user: &str) -> anyhow::Result<Self> {
        // UI zoom (`TOGEDA_ZOOM`, else the kept one; app/zoom.rs).
        super::zoom::load();
        Self::open_zoomed(spec, w, h, user, super::zoom::zoom())
    }

    /// `open_as` at UI zoom `z` (1.5 = 150 %): the same pixels, fewer or more points, drawn at the larger scale, as the
    /// Mac's window is (app/zoom.rs).
    pub fn open_zoomed(spec: &str, w: f32, h: f32, user: &str, z: f32) -> anyhow::Result<Self> {
        let (data, opened, _, _) = load(spec)?;
        // Controls note where they are drawn, for steps by name (crate::targets).
        crate::targets::set_recording(true);
        let doc = match &opened {
            Some(o) => Some(Doc::new(EditDoc::open(&o.path, user)?, user.into())),
            None => None,
        };
        let shared = Arc::new(Shared::default());
        *shared.status.lock().unwrap() = "No app: not connected".into();
        let data = Arc::new(data);
        let text = gpui_platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(text, Arc::new(kit::icon::Assets), gpui_platform::current_headless_renderer);
        let win = cx.open_window(size(px(w / z), px(h / z)), move |window, cx| {
            kit::init(cx);
            crate::info::Info::init(cx);
            commands::init(cx);
            // Keys go into the feedback trace as a person's would (`trace:`).
            super::trace_hooks::watch_keys(cx);
            proj_shell::make_project(proj_shell::ProjectIn { data, doc, shared }, window, cx)
        })?;
        let trace_from = editor_core::trace::global().lock().map_or(0, |t| t.logged());
        // The offscreen window's own scale, so its picture keeps the window's pixels (2x times the zoom).
        if z != 1.0 { cx.simulate_window_scale_factor_change(win.into(), 2.0 * z); }
        let mut s = Self { cx, zoom: z, win: win.into(), shell: win, frame: Vec::new(), quiet: false, kept: Default::default(), kept_song: vec![], trace_from, watch: None, pointer: (-1000.0, -1000.0), watch_ms: 0.0, watch_max: 0.0, step_ms: 0.0, bg_ms: 0.0, media: None, wave_flips: 0, wave_samples: 0 };
        // Background work apart, so `open under:` counts only the window's own (speed pick 1, 2026-12-05).
        s.park();
        Ok(s)
    }

    /// Keystrokes as GPUI writes them, space-separated: "cmd-e", "tab", "cmd-shift-z".
    pub fn keys(&mut self, keys: &str) -> anyhow::Result<()> {
        let os = self.cx.update(|cx| cx.platform_info().os);
        for k in keys.split(' ').filter(|k| !k.is_empty()) {
            let mut ks = Keystroke::parse_with_os(k, os).map_err(|e| anyhow::anyhow!("key {k}: {e}"))?;
            // A key named by its word types its character, as the Mac's own key does ("minus" typed "minus" into a
            // focused field: the monkey's takes run, 2026-12-04).
            if ks.key_char.is_none() && !ks.modifiers.control && !ks.modifiers.platform && !ks.modifiers.alt {
                ks.key_char = typed_char(&ks.key, ks.modifiers.shift);
            }
            // Down and up, as a real press: Space plays on its key-up (the hand waits for it, timeline_nav.rs).
            self.cx.update_window(self.win, |_, window, cx| {
                window.dispatch_keystroke(ks.clone(), cx);
                window.dispatch_event(PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: ks }), cx);
            })?;
            self.park();
        }
        Ok(())
    }

    /// A command by its name in commands.rs (`ShowDetailView`, or `togeda::ShowDetailView`).
    pub fn command(&mut self, name: &str) -> anyhow::Result<()> {
        let full = if name.contains("::") { name.to_string() } else { format!("togeda::{name}") };
        let action = self.cx.update(|cx| cx.build_action(&full, None)).map_err(|e| anyhow::anyhow!("command {name}: {e}"))?;
        self.cx.update_window(self.win, |_, window, cx| window.dispatch_action(action, cx))?;
        self.park();
        Ok(())
    }

    fn input(&mut self, e: PlatformInput) -> anyhow::Result<()> {
        let at = match &e {
            PlatformInput::MouseMove(m) => Some(m.position),
            PlatformInput::MouseDown(m) => Some(m.position),
            PlatformInput::MouseUp(m) => Some(m.position),
            PlatformInput::Scroll(m) => Some(m.position),
            _ => None,
        };
        if let Some(p) = at { self.pointer = (f32::from(p.x), f32::from(p.y)); }
        self.cx.update_window(self.win, |_, window, cx| { window.dispatch_event(e, cx); })?;
        self.park();
        Ok(())
    }

    /// Runs what the step queued. Watching (`flicker:`), a frame is drawn after each task, as the app's next frame
    /// would show it while work goes on.
    fn park(&mut self) {
        let bg = self.cx.background_executor.clone();
        let test = bg.dispatcher().as_test().cloned();
        if self.watch.is_some() { self.watch_frame(); }
        for _ in 0..100_000 {
            // Background tasks first, timed apart: in the app they run off the window's thread.
            if let Some(d) = &test {
                let t = Instant::now();
                if d.tick(true) { self.bg_ms += t.elapsed().as_secs_f64() * 1e3; continue; }
            }
            if !bg.tick() { break; }
            if self.watch.is_some() { self.watch_frame(); }
        }
        self.cx.run_until_parked();
        if self.watch.is_some() { self.watch_frame(); }
    }

    /// One frame drawn the app's way (views that didn't change replayed), kept as each tile's look.
    fn watch_frame(&mut self) {
        if self.watch.as_ref().is_none_or(|w| w.len() >= WATCH_FRAMES) { return; }
        let t0 = Instant::now();
        let tiles = self.cx.update_window(self.win, |_, window, cx| {
            let t = Instant::now();
            window.draw(cx).clear(cx);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            (ms, tiles_of(window.rendered_scene(), window.scale_factor()))
        });
        if let (Ok((ms, t)), Some(w)) = (tiles, self.watch.as_mut()) { w.push(t); self.watch_max = self.watch_max.max(ms); }
        self.watch_ms += t0.elapsed().as_secs_f64() * 1e3;
        // SHOTS_FRAMES=<dir>: each watched frame as a picture, to see what a `flicker:` failure saw (not timed).
        if let Ok(dir) = std::env::var("SHOTS_FRAMES") && let Ok(img) = self.cx.capture_screenshot(self.win) {
            let n = self.watch.as_ref().map_or(0, Vec::len);
            let _ = std::fs::create_dir_all(&dir);
            let _ = img.save(Path::new(&dir).join(format!("frame-{n:02}.png")));
        }
    }

    /// `flicker:<step>`: the step, watched frame by frame, then a little real time for other threads' answers. Fails
    /// when a part of the window away from the pointer changes and then changes back (a look for a frame or more that
    /// nothing asked for: a plug-in row blanking while a track is selected), naming what is there.
    pub fn flicker(&mut self, inner: &str, out: &std::path::Path) -> anyhow::Result<bool> {
        self.watch = Some(vec![]);
        self.watch_frame();
        (self.watch_ms, self.watch_max, self.bg_ms) = (0.0, 0.0, 0.0);
        let t0 = Instant::now();
        let res = self.step(inner, out);
        self.step_ms = (t0.elapsed().as_secs_f64() * 1e3 - self.watch_ms - self.bg_ms).max(0.0);
        for _ in 0..4 { std::thread::sleep(Duration::from_millis(8)); self.park(); }
        let frames = self.watch.take().unwrap_or_default();
        let shot = res?;
        let all = self.targets()?;
        // The control pressed shows its press and its rest again (a pop-up button wider than the tiles round the
        // pointer read as flickering at its far end; monkey 2026-12-10, "Medium"): its own box isn't watched.
        let (px_, py_) = self.pointer;
        let pressed = all.iter().filter(|t| matches!(t.kind, "control" | "button" | "switch") && px_ >= t.x && px_ <= t.x + t.w && py_ >= t.y && py_ <= t.y + t.h)
            .min_by(|p, q| (p.w * p.h).total_cmp(&(q.w * q.h))).map(|t| (t.x, t.y, t.w, t.h));
        let bad: Vec<_> = flickered(&frames, self.pointer).into_iter().filter(|&(tx, ty, _, _)| pressed.is_none_or(|(x, y, w, h)| {
            let (x0, y0) = (tx as f32 * TILE, ty as f32 * TILE);
            !(x0 < x + w && x0 + TILE > x && y0 < y + h && y0 + TILE > y)
        })).collect();
        if bad.is_empty() { return Ok(shot); }
        let mut names: Vec<String> = vec![];
        for &(tx, ty, a, b) in &bad {
            let (x, y) = (tx as f32 * TILE, ty as f32 * TILE);
            let here = all.iter().filter(|t| t.x < x + TILE && t.x + t.w > x && t.y < y + TILE && t.y + t.h > y)
                .min_by(|p, q| (p.w * p.h).total_cmp(&(q.w * q.h)))
                .map_or_else(|| format!("{x:.0},{y:.0}"), |t| format!("{} ({x:.0},{y:.0})", t.name));
            let n = format!("{here} frames {a}-{b}");
            if !names.contains(&n) { names.push(n); }
        }
        names.truncate(6);
        anyhow::bail!("flicker:{inner}: changed and changed back in {} of {} frames: {}", bad.len(), frames.len(), names.join("; "))
    }

    /// `run:<kind>[@<point>][:<frames>]`: a motion a person makes, one input a frame for `frames` frames (240: two
    /// seconds at 120 Hz), each frame timed as the app pays for it (its input and what that queued, then the frame
    /// drawn; work sent off the window's thread left out, as in `timed:`), 8 ms of clock between frames. Kinds:
    /// `scroll` (the wheel down, right, up, left over the point), `zoom` (Cmd+wheel in, then out), `drag@<clip>` (a
    /// clip carried across the window and back, let go at the end), `detail` (the Detail View's edge up and back),
    /// `browser` / `headers` (the browser's or the track headers' edge dragged 160 pt right and back), `play` (the transport playing: the playhead moving, the page turning when it leaves, the meters moving; in
    /// the Session View, launched clips' blinks too), `edge@<point>` (a press there carried 40 px past the window's
    /// right edge and held: the timeline's edge scroll, a frame step each frame, let go at the end; `edge@ruler:loop`
    /// with the loop's end there drags the brace's end). Prints frame times at p50/p95/p99, frames over 8.3 ms (120 Hz)
    /// and 16.7 ms (60 Hz), and jumps: frames where a control changed size when the motion shouldn't size it, or moved
    /// other than the rest that moved (pushed; Leo's no-layout-jumps rule as a number, fluency rec 5). Visual fluency recs 1, 5, 6 (Leo 2026-12-07).
    pub fn run(&mut self, v: &str) -> anyhow::Result<()> {
        let (spec, n) = match v.rsplit_once(':') { Some((a, b)) if b.parse::<usize>().is_ok() => (a, b.parse::<usize>()?), _ => (v, 240) };
        let (kind, at) = spec.split_once('@').map_or((spec, None), |(k, a)| (k, Some(a)));
        let (vw, vh) = self.cx.update_window(self.win, |_, window, _| { let s = window.viewport_size(); (f32::from(s.width), f32::from(s.height)) })?;
        let at = match at {
            Some(a) if a.starts_with('@') || a.starts_with(|c: char| c.is_ascii_digit()) => self.point(a)?,
            Some(a) => self.point(&format!("@{a}"))?,
            None => (vw * 0.6, vh * 0.4),
        };
        // What the motion sizes on purpose: zoom the timeline's widths, the Detail View's edge the panels' heights.
        let sizes_w = matches!(kind, "zoom" | "browser" | "headers");
        let sizes_h = kind == "detail";
        let held = MouseButton::Left;
        let mv = |p: (f32, f32), b: Option<MouseButton>| PlatformInput::MouseMove(MouseMoveEvent { position: point(px(p.0), px(p.1)), modifiers: Modifiers::default(), pressed_button: b });
        // Where the playhead starts: a beat before the page's right edge, so the page turns early in the run.
        let mut beat = 0.0;
        let mut follow_was = None;
        if kind == "play" {
            beat = self.with_timeline(|t, cx| {
                let start = t.view.x_beats + t.lanes_width() / t.view.ppb - 1.0;
                t.shot_playing = true;
                t.want_playing = true;
                t.view.playhead = start;
                // The run measures the page turns: Follow Playback on for it alone, as it was after (off by default).
                follow_was = Some(std::mem::replace(&mut t.tb.follow, true));
                (t.tb.follow_at, t.tb.follow_paused) = (None, false);
                cx.notify();
                start
            })?;
        }
        let (bpm, tracks) = self.with_timeline(|t, cx| t.doc.as_ref().map_or((120.0, vec![]), |d| {
            let s = &d.read(cx).song;
            (s.bpm.max(1.0), s.tracks.iter().map(|x| x.id.clone()).chain([crate::mixer::MAIN_ID.to_string()]).collect())
        }))?;
        let (drag_from, detail_from) = (at, self.point("@Detail View edge").ok());
        // The splitters (Leo 2026-12-07): the browser's or the track headers' edge dragged right and back.
        let split_from = match kind {
            "browser" => Some(self.point("@Browser edge").map_err(|_| anyhow::anyhow!("run:browser: no browser edge on screen"))?),
            "headers" => Some(self.point("@Track headers edge").map_err(|_| anyhow::anyhow!("run:headers: no track headers edge on screen"))?),
            _ => None,
        };
        match kind {
            "drag" | "edge" => { self.input(mv(drag_from, None))?; self.input(PlatformInput::MouseDown(MouseDownEvent { position: point(px(at.0), px(at.1)), modifiers: Modifiers::default(), button: held, click_count: 1, first_mouse: false }))?; }
            "detail" => {
                let p = detail_from.ok_or_else(|| anyhow::anyhow!("run:detail: no Detail View edge on screen"))?;
                self.input(mv(p, None))?;
                self.input(PlatformInput::MouseDown(MouseDownEvent { position: point(px(p.0), px(p.1)), modifiers: Modifiers::default(), button: held, click_count: 1, first_mouse: false }))?;
            }
            "browser" | "headers" => {
                let p = split_from.unwrap_or_default();
                self.input(mv(p, None))?;
                self.input(PlatformInput::MouseDown(MouseDownEvent { position: point(px(p.0), px(p.1)), modifiers: Modifiers::default(), button: held, click_count: 1, first_mouse: false }))?;
            }
            "scroll" | "zoom" | "play" => {}
            _ => anyhow::bail!("run:{kind}: kinds are scroll, zoom, drag@<point>, edge@<point>, detail, browser, headers, play"),
        }
        if kind == "edge" {
            // A real move first, then out past the edge: only the window's own listener hears it there.
            self.input(mv((at.0 + 40.0, at.1), Some(held)))?;
            self.input(mv((vw + 40.0, at.1), Some(held)))?;
        }
        self.frame()?;
        let mut was = self.sizes()?;
        self.frame()?;
        let (mut ms, mut jumps, mut named) = (Vec::with_capacity(n), 0usize, Vec::<String>::new());
        let mut drawn = std::collections::HashMap::<u64, Vec<bool>>::new();
        for i in 0..n {
            let f = i as f32 / n as f32; // 0..1 through the run
            // The run's shape: out and back (a triangle), so it ends near where it began.
            let tri = 1.0 - (2.0 * f - 1.0).abs();
            self.bg_ms = 0.0;
            let t0 = Instant::now();
            match kind {
                "scroll" => {
                    let (dx, dy) = match (f * 4.0) as usize { 0 => (0.0, -6.0), 1 => (-6.0, 0.0), 2 => (0.0, 6.0), _ => (6.0, 0.0) };
                    self.scroll_with(at.0, at.1, dx, dy, Modifiers::default())?;
                }
                "zoom" => self.scroll_with(at.0, at.1, 0.0, if f < 0.5 { 2.0 } else { -2.0 }, Modifiers { platform: true, ..Default::default() })?,
                "drag" => { let p = (drag_from.0 + 420.0 * tri, drag_from.1 + 140.0 * tri); self.input(mv(p, Some(held)))?; }
                "detail" => { let p = detail_from.unwrap_or_default(); self.input(mv((p.0, p.1 - 200.0 * tri), Some(held)))?; }
                "browser" | "headers" => { let p = split_from.unwrap_or_default(); self.input(mv((p.0 + 160.0 * tri, p.1), Some(held)))?; }
                // Held still past the edge: the frame step the app's display link would run.
                "edge" => self.cx.update_window(self.win, |_, window, cx| { window.simulate_next_frame(cx); })?,
                _ => {
                    // Playing with no engine: what the app's frame does with the transport the engine hands it.
                    beat += 1.0 / 120.0 * bpm / 60.0;
                    let lv = |k: usize| (0.3 + 0.6 * (((i + 7 * k) as f64) * 0.21).sin().abs(), 0.25 + 0.6 * (((i + 5 * k) as f64) * 0.17).sin().abs());
                    let m: std::collections::HashMap<String, (f64, f64)> = tracks.iter().enumerate().map(|(k, id)| (id.clone(), lv(k))).collect();
                    self.with_timeline(move |t, cx| {
                        let Some(song) = t.doc.as_ref().map(|d| d.read(cx).song.clone()) else { return };
                        let pos = song.tempo.as_ref().map_or(beat * 60.0 / song.bpm.max(1.0) * song.rate, |tm| tm.frame_at(beat * project::PPQ));
                        t.view.playhead = beat;
                        t.follow_playhead();
                        t.mix.update(cx, |mx, cx| { mx.set_transport(crate::mixer::playback::transport(true, pos, song.rate, &song), cx); mx.set_meters(m); cx.notify(); });
                        cx.notify();
                    })?;
                }
            }
            self.tick_clock(8);
            let input = t0.elapsed().as_secs_f64() * 1e3 - self.bg_ms;
            let draw: f64 = self.frame()?[0].1.parse().unwrap_or(0.0);
            ms.push(input + draw);
            // What each clip's waveform was drawn from, then the samples that frame asked for (they arrive by the next).
            for (clip, from) in super::draw_keep::sources() { drawn.entry(clip).or_default().push(from); }
            self.serve_samples()?;
            // SHOTS_RUN_FRAMES=1: each frame's input and draw apart, to find what a slow one paid for.
            if std::env::var_os("SHOTS_RUN_FRAMES").is_some() { println!("run {kind} frame {i}: input={input:.2} draw={draw:.2}"); }
            // SHOTS_RUN_SHOT=<dir>: the run's middle frame as a picture (the clip halfway across, the edge up), untimed.
            if i == n / 2 && let Some(dir) = std::env::var_os("SHOTS_RUN_SHOT") { self.save(&Path::new(&dir).join(format!("run-{kind}.png")))?; }
            // Sizes read after the timed frame, then a frame drawn again untimed so the next timed one replays as
            // the app would (reading targets draws the cached panels anew).
            let now = self.sizes()?;
            let bad = jumped(&was, &now, sizes_w, sizes_h);
            if !bad.is_empty() { jumps += 1; for b in bad { if named.len() < 6 && !named.contains(&b) { named.push(b); } } }
            was = now;
            self.frame()?;
        }
        match kind {
            "edge" => { self.input(PlatformInput::MouseUp(MouseUpEvent { position: point(px(vw + 40.0), px(at.1)), modifiers: Modifiers::default(), button: held, click_count: 1 }))?; }
            "drag" => { let p = drag_from; self.input(PlatformInput::MouseUp(MouseUpEvent { position: point(px(p.0), px(p.1)), modifiers: Modifiers::default(), button: held, click_count: 1 }))?; }
            "detail" => { let p = detail_from.unwrap_or_default(); self.input(PlatformInput::MouseUp(MouseUpEvent { position: point(px(p.0), px(p.1)), modifiers: Modifiers::default(), button: held, click_count: 1 }))?; }
            "browser" | "headers" => { let p = split_from.unwrap_or_default(); self.input(PlatformInput::MouseUp(MouseUpEvent { position: point(px(p.0), px(p.1)), modifiers: Modifiers::default(), button: held, click_count: 1 }))?; }
            "play" => self.with_timeline(move |t, cx| {
                t.want_playing = false;
                t.mix.update(cx, |m, _| m.transport.playing = false);
                if let Some(f) = follow_was { t.tb.follow = f; }
            })?,
            _ => {}
        }
        let mut s = ms.clone();
        s.sort_by(f64::total_cmp);
        let q = |p: f64| s[((s.len() - 1) as f64 * p).round() as usize];
        let over = |b: f64| ms.iter().filter(|&&m| m > b).count();
        let worst = ms.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(i, _)| i);
        self.wave_flips = drawn.values().map(|v| wave_flips(v)).sum();
        self.wave_samples = drawn.values().filter(|v| v.contains(&true)).count();
        // For `expect:run.wave_flips=0` after the run.
        self.frame.retain(|(k, _)| !k.starts_with("run."));
        self.frame.push(("run.wave_flips", self.wave_flips.to_string()));
        self.frame.push(("run.wave_samples", self.wave_samples.to_string()));
        let line = format!("run {kind}: frames={n} p50={:.2} p95={:.2} p99={:.2} max={:.2} max_at={worst} over8={} over16={} jumps={jumps} wave_flips={}", q(0.5), q(0.95), q(0.99), s[s.len() - 1], over(1000.0 / 120.0), over(1000.0 / 60.0), self.wave_flips);
        if !self.quiet { println!("{line}"); if !named.is_empty() { println!("run {kind} jumped: {}", named.join("; ")); } }
        Ok(())
    }

    /// `media:fake`: every audio clip's file gets peaks as the media store writes them (peaks-v1's levels, fine to
    /// coarse) and its samples when the deep zoom asks, from one made-up sound, so a motion draws waveforms the way
    /// the app with its media store does: the peaks, and past the finest peak the file's own samples.
    fn fake_media(&mut self) -> anyhow::Result<()> {
        const RATE: u32 = 48_000;
        // Two minutes of beats: a decaying 110 Hz thump every half second over a little noise, so every zoom has a shape.
        let mut seed = 1u32;
        let pcm: Vec<f32> = (0..RATE as usize * 120).map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let t = (i % (RATE as usize / 2)) as f32 / RATE as f32;
            0.8 * (-t * 9.0).exp() * (std::f32::consts::TAU * 110.0 * t).sin() + 0.05 * ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5)
        }).collect();
        let levels = [64u32, 512, 4096, 32768].iter().map(|&per| {
            let data: Vec<(i8, i8)> = pcm.chunks(per as usize).map(|c| {
                let (lo, hi) = c.iter().fold((1f32, -1f32), |(l, h), v| (l.min(*v), h.max(*v)));
                ((lo * 127.0).floor().clamp(-127.0, 127.0) as i8, (hi * 127.0).ceil().clamp(-127.0, 127.0) as i8)
            }).collect();
            project::PeakLevel { frames_per_peak: per, count: data.len() as u32, data }
        }).collect();
        let pk = project::Peaks { rate: RATE, channels: 1, frames: pcm.len() as u64, levels };
        self.with_timeline(move |t, cx| {
            let mut peaks = t.data.peaks.lock().unwrap();
            let clips = t.data.project.tracks.iter().flat_map(|tr| tr.clips.iter().chain(tr.lanes.iter().flat_map(|l| l.clips.iter())));
            for h in clips.filter_map(|c| c.hash.clone()) { peaks.entry(h).or_insert_with(|| pk.clone()); }
            cx.notify();
        })?;
        self.media = Some(Arc::new(pcm));
        self.park();
        Ok(())
    }

    /// With `media:fake`, the chunks of samples the last frame asked for, handed to the timeline.
    fn serve_samples(&mut self) -> anyhow::Result<()> {
        let Some(pcm) = self.media.clone() else { return Ok(()) };
        self.with_timeline(move |t, _| {
            let mut s = t.data.samples.lock().unwrap();
            for (hash, chunk) in std::mem::take(&mut s.want) {
                let a = (chunk * crate::samples::CHUNK) as usize;
                let b = (a + crate::samples::CHUNK as usize).min(pcm.len());
                s.put(&hash, chunk, pcm.get(a..b).map(<[f32]>::to_vec).unwrap_or_default());
            }
        })
    }

    /// Each control and panel part on screen by name and its box, for `run:`'s jumps: not words (their width is
    /// their text's), not the timeline's own clips, lanes and rows (a scroll cuts them at the edges as it moves them),
    /// not anything partly scrolled or clipped away.
    fn sizes(&mut self) -> anyhow::Result<Boxes> {
        let moves = |k: &str| matches!(k, "words" | "clip" | "lane" | "track" | "fade" | "bar" | "edge" | "slot");
        Ok(self.targets()?.into_iter().filter(|t| !t.cut && !moves(t.kind)).map(|t| (t.name, (t.x, t.y, t.w, t.h))).collect())
    }

    /// The clock moved on `ms` and what came due run, background work timed apart as `park` does. Not
    /// `advance_clock`: it runs what came due inline, background work too, and waits there for answers from real
    /// threads (a 26 ms "frame" in the first scroll runs that the app pays off its window's thread).
    fn tick_clock(&mut self, ms: u64) {
        self.park();
        if let Some(d) = self.cx.background_executor.dispatcher().as_test() { d.scheduler().clock().advance(Duration::from_millis(ms)); }
        self.park();
    }

    /// `scroll` with keys held (Cmd+wheel zooms the timeline).
    fn scroll_with(&mut self, x: f32, y: f32, dx: f32, dy: f32, modifiers: Modifiers) -> anyhow::Result<()> {
        let position = point(px(x), px(y));
        self.input(PlatformInput::MouseMove(MouseMoveEvent { position, modifiers, pressed_button: None }))?;
        self.input(PlatformInput::Scroll(ScrollEvent { position, delta: ScrollDelta::Pixels(point(px(dx), px(dy))), modifiers, touch_phase: TouchPhase::Moved, source: ScrollSource::Pointer }))
    }

    /// A trackpad scroll at a point by `dx`, `dy` points (fractions too, as a trackpad sends them).
    pub fn scroll(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> anyhow::Result<()> {
        let position = point(px(x), px(y));
        self.input(PlatformInput::MouseMove(MouseMoveEvent { position, modifiers: Modifiers::default(), pressed_button: None }))?;
        self.input(PlatformInput::Scroll(ScrollEvent { position, delta: ScrollDelta::Pixels(point(px(dx), px(dy))), modifiers: Modifiers::default(), touch_phase: TouchPhase::Moved, source: ScrollSource::Pointer }))
    }

    /// A click at a point of the window (points, not pixels); `right` for a right-click.
    pub fn click(&mut self, x: f32, y: f32, right: bool) -> anyhow::Result<()> {
        let (position, modifiers) = (point(px(x), px(y)), Modifiers::default());
        let button = if right { MouseButton::Right } else { MouseButton::Left };
        self.input(PlatformInput::MouseMove(MouseMoveEvent { position, modifiers, pressed_button: None }))?;
        self.input(PlatformInput::MouseDown(MouseDownEvent { position, modifiers, button, click_count: 1, first_mouse: false }))?;
        self.input(PlatformInput::MouseUp(MouseUpEvent { position, modifiers, button, click_count: 1 }))
    }

    /// A press at a point with modifiers held (`count` 2 for a double-click).
    pub fn press(&mut self, x: f32, y: f32, button: MouseButton, modifiers: Modifiers, count: usize) -> anyhow::Result<()> {
        let position = point(px(x), px(y));
        self.input(PlatformInput::MouseMove(MouseMoveEvent { position, modifiers, pressed_button: None }))?;
        self.input(PlatformInput::MouseDown(MouseDownEvent { position, modifiers, button, click_count: count, first_mouse: false }))?;
        self.input(PlatformInput::MouseUp(MouseUpEvent { position, modifiers, button, click_count: count }))
    }

    /// A drag from one point to another in `steps` moves, held down all the way; `release` false leaves it held (a
    /// drag caught halfway).
    pub fn drag(&mut self, from: (f32, f32), to: (f32, f32), modifiers: Modifiers, release: bool) -> anyhow::Result<()> {
        let at = |t: f32| point(px(from.0 + (to.0 - from.0) * t), px(from.1 + (to.1 - from.1) * t));
        let button = MouseButton::Left;
        self.input(PlatformInput::MouseMove(MouseMoveEvent { position: at(0.0), modifiers, pressed_button: None }))?;
        self.input(PlatformInput::MouseDown(MouseDownEvent { position: at(0.0), modifiers, button, click_count: 1, first_mouse: false }))?;
        for i in 1..=8 { self.input(PlatformInput::MouseMove(MouseMoveEvent { position: at(i as f32 / 8.0), modifiers, pressed_button: Some(button) }))?; }
        if release { self.input(PlatformInput::MouseUp(MouseUpEvent { position: at(1.0), modifiers, button, click_count: 1 }))?; }
        Ok(())
    }

    /// Text typed as keystrokes, one a character (into whatever has the keyboard).
    pub fn type_text(&mut self, text: &str) -> anyhow::Result<()> {
        for ch in text.chars() {
            let k = match ch {
                ' ' => "space".to_string(),
                '\n' => "enter".to_string(),
                c if c.is_ascii_uppercase() => format!("shift-{}", c.to_ascii_lowercase()),
                c => c.to_string(),
            };
            let os = self.cx.update(|cx| cx.platform_info().os);
            let mut ks = Keystroke::parse_with_os(&k, os).map_err(|e| anyhow::anyhow!("key {k}: {e}"))?;
            if ch != '\n' { ks.key_char = Some(ch.to_string()); }
            self.cx.update_window(self.win, |_, window, cx| { window.dispatch_keystroke(ks, cx); })?;
            self.park();
        }
        Ok(())
    }

    /// Work on the window's timeline (setting up a state the steps can't reach, such as peaks with no Togeda app).
    pub(crate) fn with_timeline<R>(&mut self, f: impl FnOnce(&mut Timeline, &mut gpui::Context<Timeline>) -> R) -> anyhow::Result<R> {
        let r = self.cx.update_window(self.win, |root, _, cx| {
            let shell = root.downcast::<Shell>().map_err(|_| anyhow::anyhow!("no editor in the window"))?;
            let t = shell.read(cx).timeline();
            Ok::<R, anyhow::Error>(t.update(cx, f))
        })??;
        self.park();
        Ok(r)
    }

    /// Runs `f` on the window's Shell with its window (the lab's sheets that need data no step can make).
    pub(crate) fn with_shell<R>(&mut self, f: impl FnOnce(&mut Shell, &mut gpui::Window, &mut gpui::Context<Shell>) -> R) -> anyhow::Result<R> {
        let r = self.cx.update_window(self.win, |root, window, cx| {
            let shell = root.downcast::<Shell>().map_err(|_| anyhow::anyhow!("no editor in the window"))?;
            Ok::<R, anyhow::Error>(shell.update(cx, |s, cx| f(s, window, cx)))
        })??;
        self.park();
        Ok(r)
    }
    /// Work on the window's browser panel (a Mac's plug-ins and sounds for the guide's pictures).
    pub(crate) fn with_browser<R>(&mut self, f: impl FnOnce(&mut crate::panels::browser::BrowserPanel, &mut gpui::Context<crate::panels::browser::BrowserPanel>) -> R) -> anyhow::Result<R> {
        let r = self.cx.update_window(self.win, |root, _, cx| {
            let shell = root.downcast::<Shell>().map_err(|_| anyhow::anyhow!("no editor in the window"))?;
            let b = shell.read(cx).browser().ok_or_else(|| anyhow::anyhow!("no browser in the window"))?;
            Ok::<R, anyhow::Error>(b.update(cx, f))
        })??;
        self.park();
        Ok(r)
    }
    /// Work on the window's device chain (a blank New Device for the guide's pictures).
    pub(crate) fn with_devices<R>(&mut self, f: impl FnOnce(&mut crate::panels::devices::DevicePanel, &mut gpui::Context<crate::panels::devices::DevicePanel>) -> R) -> anyhow::Result<R> {
        let r = self.cx.update_window(self.win, |root, _, cx| {
            let shell = root.downcast::<Shell>().map_err(|_| anyhow::anyhow!("no editor in the window"))?;
            let d = shell.read(cx).devices().ok_or_else(|| anyhow::anyhow!("no device chain in the window"))?;
            Ok::<R, anyhow::Error>(d.update(cx, f))
        })??;
        self.park();
        Ok(r)
    }
    /// Work on the open Audio menu (a status the steps can't reach: there is no Togeda app); an error when it's closed.
    pub(crate) fn with_audio_menu<R>(&mut self, f: impl FnOnce(&mut crate::panels::audio::AudioMenu, &mut gpui::Context<crate::panels::audio::AudioMenu>) -> R) -> anyhow::Result<R> {
        let r = self.cx.update_window(self.win, |root, _, cx| {
            let shell = root.downcast::<Shell>().map_err(|_| anyhow::anyhow!("no editor in the window"))?;
            let m = shell.read(cx).audio_menu().ok_or_else(|| anyhow::anyhow!("the Audio menu isn't open"))?;
            Ok::<R, anyhow::Error>(m.update(cx, f))
        })??;
        self.park();
        Ok(r)
    }

    /// Real time for work on other threads (files read, panels loading), then whatever it handed back.
    pub fn settle(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.wait(1);
    }

    /// The pointer over a point (what the info bar names).
    pub fn hover(&mut self, x: f32, y: f32) -> anyhow::Result<()> {
        self.input(PlatformInput::MouseMove(MouseMoveEvent { position: point(px(x), px(y)), modifiers: Modifiers::default(), pressed_button: None }))
    }

    /// Everything that can be pressed by name now (crate::targets): the controls as this frame draws them (cached
    /// panels drawn again too) and the timeline's parts.
    pub fn targets(&mut self) -> anyhow::Result<Vec<crate::targets::Target>> {
        let shell = self.shell;
        // The cached panels told to draw again first, in an update of their own: a notify takes effect when its
        // update ends, so one made in the drawing update left them as they were (no targets from Track View).
        self.cx.update_window(self.win, |root, _, cx| {
            if let Ok(sh) = root.downcast::<Shell>() { for id in sh.read(cx).cached_views() { cx.notify(id); } }
        })?;
        self.cx.update_window(self.win, |_, window, cx| {
            crate::targets::clear();
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
        let mut all = crate::targets::uncovered();
        let t = self.cx.update(|cx| shell.read(cx).map(|s| s.timeline()))?;
        // The timeline's parts only while it is in front: behind Session View they are where it last drew them, so a
        // press "on a clip" landed on a Session View control (Solo Safe, a send's pre-fader switch; monkey 2026-12-04).
        if !self.cx.update(|cx| shell.read(cx).map(|s| s.showing_session()))? { all.extend(self.cx.update(|cx| t.read(cx).targets(cx)).into_iter().filter(|t| !crate::targets::covered(t))); }
        // The same thing noted twice in one frame (a view drawn in two passes) is one target.
        let mut seen = std::collections::HashSet::new();
        all.retain(|t| seen.insert((t.name.clone(), t.x.to_bits(), t.y.to_bits(), t.w.to_bits(), t.h.to_bits())));
        Ok(all)
    }

    /// A point of a step: `x,y` in window points, or `@name` (a control or a timeline part by name, crate::targets:
    /// `@Split`, `@clip:Bass`, `@clip:Bass|left`, `@track:Keys`, `@bar:9`), or a lane at a bar, `@lane:Keys|9` (bar 9's
    /// start) or `@lane:Keys|9.3` (its third beat).
    pub fn point(&mut self, s: &str) -> anyhow::Result<(f32, f32)> {
        let s = s.trim();
        let Some(name) = s.strip_prefix('@') else {
            let (x, y) = s.split_once(',').ok_or_else(|| anyhow::anyhow!("{s}: write x,y or @name"))?;
            return Ok((x.trim().parse()?, y.trim().parse()?));
        };
        let all = self.targets()?;
        let (w, h) = self.cx.update_window(self.win, |_, window, _| { let v = window.viewport_size(); (f32::from(v.width), f32::from(v.height)) })?;
        // A lane (or header row) at a bar: the row's middle at that bar's x.
        if let Some((base, at)) = name.rsplit_once('|') && (base.starts_with("lane:") || base.starts_with("take:") || base == "ruler:loop" || base == "drop area") && at.split('.').next().is_some_and(|b| b.parse::<i64>().is_ok()) {
            let row = crate::targets::find(&all, base, w, h).map_err(|e| anyhow::anyhow!(e))?;
            let (bar, beat) = match at.split_once('.') { Some((b, k)) => (b.parse::<i64>()?, k.parse::<f64>()?), None => (at.parse::<i64>()?, 1.0) };
            let t = self.cx.update(|cx| self.shell.read(cx).map(|s| s.timeline()))?;
            let x = self.cx.update(|cx| t.read(cx).x_of_bar(bar, beat - 1.0, cx));
            // A take lane low down: below its takes' name bars, where a drag selects for comping.
            return Ok((x, row.y + row.h * if base.starts_with("take:") { 0.75 } else { 0.5 }));
        }
        let t = crate::targets::find(&all, name, w, h).map_err(|e| anyhow::anyhow!(e))?;
        crate::targets::press_point(&all, t).map_err(|e| anyhow::anyhow!(e))
    }

    /// The name for a point of a step, as `point` reads it back (None: keep the numbers). A control's name when one
    /// holds the point (the smallest; its words when it has no other name), a clip's name bar for a click there, else a
    /// lane at its bar and beat (`@lane:Keys|9.25`, where the time matters). `drag` names only controls: a drag from a
    /// name bar moves by how far it goes, so its points keep their numbers.
    pub fn name_of(&mut self, x: f32, y: f32, drag: bool) -> anyhow::Result<Option<String>> {
        let all = self.targets()?;
        let inside = |t: &&crate::targets::Target| x >= t.x && x < t.x + t.w && y >= t.y && y < t.y + t.h;
        let (w, h) = self.cx.update_window(self.win, |_, window, _| { let v = window.viewport_size(); (f32::from(v.width), f32::from(v.height)) })?;
        // A name that points back at the same target is kept; `#n` when several share it.
        let back = |t: &crate::targets::Target| -> Option<String> {
            let same: Vec<&crate::targets::Target> = all.iter().filter(|o| o.name == t.name).collect();
            let name = if same.len() > 1 { format!("{}#{}", t.name, same.iter().position(|o| *o == t)? + 1) } else { t.name.clone() };
            (crate::targets::find(&all, &name, w, h).ok()? == t).then_some(name)
        };
        let area = |t: &crate::targets::Target| t.w * t.h;
        let mut controls: Vec<&crate::targets::Target> = all.iter().filter(inside).filter(|t| matches!(t.kind, "control" | "button" | "switch" | "slider" | "meter")).collect();
        controls.sort_by(|a, b| area(a).total_cmp(&area(b)));
        if let Some(n) = controls.first().and_then(|t| back(t)) { return Ok(Some(format!("@{n}"))); }
        let mut words: Vec<&crate::targets::Target> = all.iter().filter(inside).filter(|t| t.kind == "words").collect();
        words.sort_by(|a, b| area(a).total_cmp(&area(b)));
        if let Some(n) = words.first().and_then(|t| back(t)) { return Ok(Some(format!("@{n}"))); }
        if drag { return Ok(None); }
        if let Some(t) = all.iter().filter(inside).find(|t| t.kind == "clip" && t.name.ends_with("|name"))
            && let Some(n) = all.iter().find(|o| o.name == t.name.trim_end_matches("|name") && o.x == t.x && o.y == t.y).and_then(|o| back(o)).or_else(|| back(t)) {
            return Ok(Some(format!("@{n}")));
        }
        if let Some(t) = all.iter().filter(inside).find(|t| t.kind == "lane") && let Some(n) = back(t) {
            let tl = self.cx.update(|cx| self.shell.read(cx).map(|s| s.timeline()))?;
            let (bar, beats) = self.cx.update(|cx| tl.read(cx).bar_at_x(x, cx));
            // Quarter beats: a script reads "bar 12, beat 3.75", and a press a few pixels off lands the same.
            let beat = ((beats + 1.0) * 4.0).round() / 4.0;
            let at = if (beat - 1.0).abs() < 1e-9 { String::new() } else { format!(".{}", fmt_beat(beat)) };
            return Ok(Some(format!("@{n}|{bar}{at}")));
        }
        Ok(None)
    }

    /// Moves the app's clock on (timers, delayed work, animations).
    pub fn wait(&mut self, ms: u64) {
        self.cx.advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
    }

    /// Draws the window as it is now and reads it back.
    pub fn shot(&mut self) -> anyhow::Result<RgbaImage> {
        self.cx.update_window(self.win, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
        self.cx.capture_screenshot(self.win)
    }

    /// What the window shows, as words (`Shell::glance`), plus the open right-click menu's rows (`menu_items`) and
    /// the last `frame` step's cost.
    pub fn state(&mut self) -> anyhow::Result<Vec<(&'static str, String)>> { self.state_with(true) }

    /// `state`, with `looks` only when asked (it draws a frame): `expect:` and `keep:` of other keys skip it.
    pub fn state_with(&mut self, looks: bool) -> anyhow::Result<Vec<(&'static str, String)>> {
        let shell = self.shell;
        let mut g = self.cx.update(|cx| shell.read(cx).map(|s| s.glance(cx)))?;
        // Whether the project's end sits clear of the Chat/History panel on the lanes' right side.
        let t = self.cx.update(|cx| shell.read(cx).map(|s| s.timeline()))?;
        let end_clear = self.cx.update(|cx| {
            let t = t.read(cx);
            let clear = (t.area.get().2 - t.view.lanes_x() - t.cover_r.get()).max(1.0) as f64; // measured apart from lanes_width
            t.end_beats() <= t.view.x_beats + clear / t.view.ppb + 1e-6
        });
        g.push(("end_clear", end_clear.to_string()));
        // " | " between rows: a row's own words may hold ", " ("Input › Synth Lead MIDI (Velocity Layers, Mod Wheel …)").
        let rows = self.menu_rows()?.map(|items| kit::menu::labels(&items).join(" | ")).unwrap_or_default();
        g.push(("menu_items", rows));
        // What looks wrong: the window's parts past its edge or squeezed (the feedback trace's), and controls past the
        // edge, overlapping or too small to hit (crate::targets::problems); "" when nothing does.
        if !looks { g.extend(self.frame.iter().cloned()); return Ok(g); }
        let all = self.targets()?;
        let (looks_parts, glyphs, w, h) = self.cx.update_window(self.win, |_, window, _| {
            let v = window.viewport_size();
            (super::trace_hooks::problems(window), glyph_boxes(window.rendered_scene(), window.scale_factor()), f32::from(v.width), f32::from(v.height))
        })?;
        let mut looks = looks_parts;
        looks.extend(crate::targets::problems(&all, w, h));
        // Words clipped at a box's edge instead of ending in "…" (the truncation rules, design-system.md rule 7).
        looks.extend(crate::targets::cut_words(&glyphs.0, &glyphs.1, &crate::targets::scroll_areas(), &all, w));
        g.push(("looks", looks.join("; ")));
        g.extend(self.frame.iter().cloned());
        Ok(g)
    }

    fn song_lines(&mut self) -> anyhow::Result<Vec<String>> {
        let shell = self.shell;
        self.cx.update(|cx| shell.read(cx).map(|s| s.song_lines(cx)))
    }

    /// The menu bar's commands that can't run now (greyed: no selected time, clip or track), by their menu words.
    pub(super) fn greyed(&mut self) -> anyhow::Result<Vec<&'static str>> {
        let shell = self.shell;
        let t = self.cx.update(|cx| shell.read(cx).map(|s| s.timeline()))?;
        Ok(self.cx.update(|cx| t.read(cx).menu_disabled(cx)))
    }

    /// The project's own names (tracks, returns, sections, scenes, clips), longest first: the monkey's coverage folds
    /// them out of control names ("Bass volume" is "* volume").
    pub(super) fn project_names(&mut self) -> anyhow::Result<Vec<String>> {
        let shell = self.shell;
        let t = self.cx.update(|cx| shell.read(cx).map(|s| s.timeline()))?;
        let mut v: Vec<String> = self.cx.update(|cx| t.read(cx).doc.as_ref().map(|d| {
            let song = &d.read(cx).song;
            song.tracks.iter().chain(song.returns.iter()).map(|t| t.name.clone())
                .chain(song.markers.iter().map(|m| m.name.clone()))
                .chain(song.session.scenes.iter().map(|s| s.name.clone()))
                .chain(song.clips.iter().map(|c| c.name.clone()))
                // Plug-in names: "More for Pro-DS" and "More for Little AlterBoy" are one control.
                .chain(song.tracks.iter().chain(song.returns.iter()).flat_map(|t| t.fx.iter().map(|f| f.name.clone())))
                .collect()
        }).unwrap_or_default());
        // One letter too (the hostile project's track "x"): coverage folds whole words only.
        v.retain(|n| !n.trim().is_empty());
        v.sort_by_key(|n| std::cmp::Reverse(n.len()));
        v.dedup();
        Ok(v)
    }

    /// What `keep:` noted under `key` ("" when nothing).
    pub(super) fn kept_value(&self, key: &str) -> String { self.kept.get(key).cloned().unwrap_or_default() }

    /// One value of `state`.
    pub(super) fn value(&mut self, key: &str) -> anyhow::Result<String> {
        // `@name`: where that control is drawn, so `keep:@Cancel` … `same:@Cancel` says a change didn't move it (a sheet
        // that grows or shrinks moves its buttons: Export's Range → Bars, pick 5 of 2026-12-05).
        if let Some(name) = key.strip_prefix('@') {
            let all = self.targets()?;
            let (w, h) = self.cx.update_window(self.win, |_, window, _| { let v = window.viewport_size(); (f32::from(v.width), f32::from(v.height)) })?;
            return crate::targets::find(&all, name, w, h).map(|t| t.text()).map_err(|e| anyhow::anyhow!(e));
        }
        self.state_with(key == "looks")?.into_iter().find(|(k, _)| *k == key).map(|(_, v)| v).ok_or_else(|| anyhow::anyhow!("state has no {key}"))
    }

    /// The timeline's open right-click menu's rows (None when no menu is open).
    fn menu_rows(&mut self) -> anyhow::Result<Option<Vec<kit::MenuItem>>> {
        let shell = self.shell;
        let t = self.cx.update(|cx| shell.read(cx).map(|s| s.timeline()))?;
        Ok(self.cx.update(|cx| t.update(cx, |t, cx| t.open_menu_items(cx))))
    }

    /// `pick:Ask Agent…` (or `pick:Timebase › Set All Tracks to Bars`): runs that row of the open right-click menu as a
    /// click on it does, ours or the Mac's (both run the same item); an error when it isn't there or is greyed.
    pub fn pick(&mut self, path: &str) -> anyhow::Result<()> {
        let items = self.menu_rows()?.ok_or_else(|| anyhow::anyhow!("pick:{path}: no menu is open"))?;
        let (grey, act) = kit::menu::find(&items, path)
            .ok_or_else(|| anyhow::anyhow!("pick:{path}: not in the menu ({})", kit::menu::labels(&items).join(", ")))?;
        anyhow::ensure!(!grey, "pick:{path}: the row is greyed");
        self.cx.update_window(self.win, move |_, window, cx| act(window, cx))?;
        // Then the menu closes, as our Menu's `on_close` does after a row (the Mac's closes by itself).
        let t = self.cx.update(|cx| self.shell.read(cx).map(|s| s.timeline()))?;
        self.cx.update(|cx| t.update(cx, |t, cx| { t.ctx_menu = None; cx.notify(); }));
        // Background work timed apart, as every step's (`park`): an under:…:pick step counts the window's thread only
        // (CodeRabbit on #736).
        self.park();
        Ok(())
    }

    /// Draws one frame the way the app does (no forced redraw: views that didn't change are replayed) and keeps
    /// what it cost: the time and what went to the GPU.
    pub fn frame(&mut self) -> anyhow::Result<Vec<(&'static str, String)>> {
        let f = self.cx.update_window(self.win, |_, window, cx| {
            let (n0, b0) = (ALLOCS.load(Relaxed), ALLOC_BYTES.load(Relaxed));
            let t = Instant::now();
            window.draw(cx).clear(cx);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            let (n, b) = (ALLOCS.load(Relaxed) - n0, ALLOC_BYTES.load(Relaxed) - b0);
            let sc = window.rendered_scene();
            let mut f = vec![
                ("frame.ms", format!("{ms:.2}")),
                ("frame.quads", sc.quads.len().to_string()),
                ("frame.paths", sc.paths.len().to_string()),
                ("frame.glyphs", (sc.monochrome_sprites.len() + sc.subpixel_sprites.len()).to_string()),
                ("frame.images", sc.polychrome_sprites.len().to_string()),
                ("frame.shadows", sc.shadows.len().to_string()),
            ];
            // With the counting allocator (the shots binary): what one frame allocates, a frame's waste.
            if COUNTING.load(Relaxed) { f.push(("frame.allocs", n.to_string())); f.push(("frame.alloc_kb", format!("{:.1}", b as f64 / 1024.0))); }
            f
        })?;
        self.frame = f.clone();
        Ok(f)
    }

    /// One check of `state` (`key=value`, `key~part`, `key<n`, `key>n`); the error says what the window showed.
    pub fn expect(&mut self, check: &str) -> anyhow::Result<()> {
        let at = check.find(['=', '~', '<', '>']).ok_or_else(|| anyhow::anyhow!("expect:{check}: write key=value, key~part, key<n or key>n"))?;
        let (key, op, want) = (check[..at].trim(), &check[at..at + 1], check[at + 1..].trim());
        // `pixel@x,y=rrggbb`: the color drawn at a point (in points; shots are 2x), for what words can't say, such as
        // which of two things is on top.
        if let Some(xy) = key.strip_prefix("pixel@") {
            let (x, y) = xy.split_once(',').ok_or_else(|| anyhow::anyhow!("expect:{check}: write pixel@x,y=rrggbb"))?;
            let (x, y): (f32, f32) = (x.trim().parse()?, y.trim().parse()?);
            let img = self.shot()?;
            let w = self.cx.update_window(self.win, |_, window, _| f32::from(window.viewport_size().width))?;
            let k = img.width() as f32 / w;
            let [r, g, b, _] = img.get_pixel((x * k) as u32, (y * k) as u32).0;
            let got = format!("{r:02x}{g:02x}{b:02x}");
            // Within 2 a channel: Metal and wgpu (software Vulkan on Linux) round blends a step apart (cdcdcd is
            // cccccc on Linux), and no check tells colors that close apart.
            let near = want.len() == 6 && u32::from_str_radix(want, 16).is_ok_and(|w| {
                [r, g, b].iter().enumerate().all(|(i, &c)| (c as i32 - ((w >> (16 - 8 * i)) & 0xff) as i32).abs() <= 2)
            });
            return if op == "=" && near { Ok(()) } else { Err(check_failed(check, format!("the pixel is {got}"))) };
        }
        // What a named control measures on the screen, at the UI zoom (app/zoom.rs): `w@Bass volume`, `h@…` in screen
        // points, `x@`, `y@`, `cx@`, `cy@` where it is, `dy@a..b` how far below a b is, `gap@a..b` the room from a's right to b's left; `overlaps` the controls drawn over each other (neither holding the other); `fits@Bass volume=yes` its
        // words inside it, none cut or reaching its sides.
        if let Some(got) = self.measure(key)? {
            let num = |s: &str| s.parse::<f64>().map_err(|_| anyhow::anyhow!("expect:{check}: {s:?} is not a number"));
            let ok = match op { "=" => got == want, "~" => got.contains(want), "<" => num(&got)? < num(want)?, _ => num(&got)? > num(want)? };
            return if ok { Ok(()) } else { Err(check_failed(check, format!("{key} is {got:?}"))) };
        }
        let state = self.state_with(key == "looks")?;
        let got = state.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
            .ok_or_else(|| anyhow::anyhow!("expect:{check}: no {key} (keys: {})", state.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")))?;
        let num = |s: &str| s.parse::<f64>().map_err(|_| anyhow::anyhow!("expect:{check}: {s:?} is not a number"));
        let ok = match op {
            "=" => got == want,
            "~" => got.contains(want),
            "<" => num(&got)? < num(want)?,
            _ => num(&got)? > num(want)?,
        };
        if ok { Ok(()) } else { Err(check_failed(check, format!("{key} is {got:?}"))) }
    }

    /// `expect:`'s measuring keys (`w@name`, `h@name`, `x@`, `y@`, `cx@`, `cy@`, `dy@a..b`, `gap@a..b`, `fill@`,
    /// `overlaps`, `fits@name`); None for any other key.
    fn measure(&mut self, key: &str) -> anyhow::Result<Option<String>> {
        let control = |t: &crate::targets::Target| matches!(t.kind, "control" | "button" | "switch" | "slider" | "meter") && t.w > 0.5 && t.h > 0.5;
        // The pop-ups open now (menus, drop-downs, the Audio menu, a preset list), by name ("popup:select-menu"), or
        // "none" (crate::targets kind "popup").
        if key == "popups" {
            let open: Vec<String> = self.targets()?.into_iter().filter(|t| t.kind == "popup").map(|t| t.name).collect();
            return Ok(Some(if open.is_empty() { "none".into() } else { open.join(", ") }));
        }
        if key == "overlaps" {
            let all: Vec<_> = self.targets()?.into_iter().filter(control).collect();
            let holds = |a: &crate::targets::Target, b: &crate::targets::Target| a.x <= b.x + 0.5 && a.y <= b.y + 0.5 && a.x + a.w >= b.x + b.w - 0.5 && a.y + a.h >= b.y + b.h - 0.5;
            let mut over = Vec::new();
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    let (ox, oy) = ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x), (a.y + a.h).min(b.y + b.h) - a.y.max(b.y));
                    if ox > 0.5 && oy > 0.5 && !holds(a, b) && !holds(b, a) { over.push(format!("{} / {}", a.name, b.name)); }
                }
            }
            return Ok(Some(if over.is_empty() { "0".into() } else { format!("{} ({})", over.len(), over.join(", ")) }));
        }
        let Some((what, name)) = key.split_once('@') else { return Ok(None) };
        if !matches!(what, "w" | "h" | "x" | "y" | "cx" | "cy" | "dy" | "gap" | "fill" | "fits") { return Ok(None); }
        let all = self.targets()?;
        let (vw, vh) = self.cx.update_window(self.win, |_, window, _| { let v = window.viewport_size(); (f32::from(v.width), f32::from(v.height)) })?;
        // `dy@track:Bass..track:Keys`: how far down the second is from the first (a track header's height).
        if what == "dy" {
            let (a, b) = name.split_once("..").ok_or_else(|| anyhow::anyhow!("dy@first..second"))?;
            let a = crate::targets::find(&all, a, vw, vh).map_err(|e| anyhow::anyhow!(e))?.y;
            let b = crate::targets::find(&all, b, vw, vh).map_err(|e| anyhow::anyhow!(e))?.y;
            return Ok(Some(format!("{:.1}", (b - a) * self.zoom)));
        }
        // `gap@Play..Stop`: the room between the first's right side and the second's left (a split pill's divider).
        if what == "gap" {
            let (a, b) = name.split_once("..").ok_or_else(|| anyhow::anyhow!("gap@first..second"))?;
            let a = crate::targets::find(&all, a, vw, vh).map_err(|e| anyhow::anyhow!(e))?.clone();
            let b = crate::targets::find(&all, b, vw, vh).map_err(|e| anyhow::anyhow!(e))?.clone();
            return Ok(Some(format!("{:.1}", (b.x - (a.x + a.w)) * self.zoom)));
        }
        let t = crate::targets::find(&all, name, vw, vh).map_err(|e| anyhow::anyhow!(e))?.clone();
        match what {
            "w" => Ok(Some(format!("{:.1}", t.w * self.zoom))),
            "h" => Ok(Some(format!("{:.1}", t.h * self.zoom))),
            // Where it is in the window (`x@`, `y@`: its left and top side; `cx@`, `cy@`: its middle), in screen points.
            "x" => Ok(Some(format!("{:.1}", t.x * self.zoom))),
            "y" => Ok(Some(format!("{:.1}", t.y * self.zoom))),
            "cx" => Ok(Some(format!("{:.1}", (t.x + t.w / 2.0) * self.zoom))),
            "cy" => Ok(Some(format!("{:.1}", (t.y + t.h / 2.0) * self.zoom))),
            // `fill@History=dedede`: the color 2 points inside its top left corner, clear of its corner and its icon or
            // words (what fills the box at rest, or nothing, so what it sits on).
            "fill" => {
                let img = self.shot()?;
                let k = img.width() as f32 / vw;
                let [r, g, b, _] = img.get_pixel(((t.x + 2.0) * k) as u32, ((t.y + 2.0) * k) as u32).0;
                Ok(Some(format!("{r:02x}{g:02x}{b:02x}")))
            }
            _ => {
                // The box's own color is its most common one; its words are what differs from it. They fit when none
                // reach the box's two outer pixel columns on each side (cut words and words running out both do).
                let img = self.shot()?;
                let k = img.width() as f32 / vw;
                let (x0, y0) = ((t.x * k).ceil() as u32, (t.y * k).ceil() as u32);
                let (x1, y1) = (((t.x + t.w) * k).floor() as u32, ((t.y + t.h) * k).floor() as u32);
                let mut counts = std::collections::HashMap::<[u8; 3], u32>::new();
                for y in y0..y1 { for x in x0..x1 { let p = img.get_pixel(x, y).0; *counts.entry([p[0], p[1], p[2]]).or_default() += 1; } }
                let bg = counts.into_iter().max_by_key(|c| c.1).map(|c| c.0).unwrap_or([0; 3]);
                let ink = |x: u32, y: u32| { let p = img.get_pixel(x, y).0; (0..3).map(|i| (p[i] as i32 - bg[i] as i32).abs()).sum::<i32>() > 90 };
                // Rows clear of the rounded corners.
                let r = (3.0 * k).ceil() as u32;
                let cols: Vec<u32> = (x0..x1).filter(|&x| (y0 + r..y1.saturating_sub(r)).any(|y| ink(x, y))).collect();
                Ok(Some(match (cols.first(), cols.last()) {
                    (None, _) | (_, None) => "empty".into(),
                    (Some(&a), Some(&b)) if a < x0 + 2 || b + 2 >= x1 => format!("no: its words span {}..{} of {}..{} px", a, b, x0, x1),
                    _ => "yes".into(),
                }))
            }
        }
    }

    /// `shot` saved as a PNG.
    pub fn save(&mut self, path: &std::path::Path) -> anyhow::Result<()> {
        let img = self.shot()?;
        if let Some(d) = path.parent() { std::fs::create_dir_all(d)?; }
        img.save(path)?;
        Ok(())
    }

    /// Runs one step of the command line's form (`key:…`, `do:…`, `click:x,y`, `right:x,y`, `move:x,y`, `wait:ms`, `update:ready`,
    /// `shot:name`); a shot is saved under `out`. Returns whether it was a shot.
    pub fn step(&mut self, step: &str, out: &std::path::Path) -> anyhow::Result<bool> {
        match step {
            // `targets` lists what can be pressed by name (`targets:clip:` only those starting so).
            s if s == "targets" || s.starts_with("targets:") => {
                let only = s.strip_prefix("targets:").unwrap_or("").to_lowercase();
                let all = self.targets()?;
                // A control's info-bar words over the same box as its name are findable but not listed again.
                let same = |a: &crate::targets::Target, b: &crate::targets::Target| (a.x, a.y, a.w, a.h) == (b.x, b.y, b.w, b.h);
                let shown: Vec<&crate::targets::Target> = all.iter().enumerate()
                    .filter(|(i, t)| t.kind != "words" || !all[..*i].iter().any(|o| same(o, t)))
                    .map(|(_, t)| t).filter(|t| t.name.to_lowercase().starts_with(&only)).collect();
                if !self.quiet { for t in shown { println!("{}", t.text()); } }
                return Ok(false);
            }
            "state" => { let g = self.state()?; if !self.quiet { for (k, v) in g { println!("{k}: {v}"); } } return Ok(false); }
            "frame" => { let f = self.frame()?; if !self.quiet { println!("{}", f.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ")); } return Ok(false); }
            _ => {}
        }
        // `timed:<step>`: how long a press takes to show (click to first frame): the step's own work (handlers and
        // what they queued) and then the frame that shows it, after a frame that brings the window up to date.
        if let Some(inner) = step.strip_prefix("flicker:") { return self.flicker(inner, out); }
        // `under:<ms>:<step>`: the step, from its press until the window is settled, within that time (a release
        // build's budget: 100 ms a press, 2026-12-05 speed picks). Work sent off the window's thread doesn't count.
        if let Some(rest) = step.strip_prefix("under:") {
            let (ms, inner) = rest.split_once(':').ok_or_else(|| anyhow::anyhow!("{step}: write under:<ms>:<step>"))?;
            let ms: f64 = ms.trim().parse().map_err(|_| anyhow::anyhow!("{step}: {ms} isn't a number of ms"))?;
            self.bg_ms = 0.0;
            let t0 = Instant::now();
            let shot = self.step(inner, out)?;
            let took = t0.elapsed().as_secs_f64() * 1e3 - self.bg_ms;
            anyhow::ensure!(took <= ms, "{step} failed: took {took:.0} ms");
            return Ok(shot);
        }
        if let Some(inner) = step.strip_prefix("timed:") {
            self.frame()?;
            // Work the press sent off the window's thread (the background executor, which this harness runs on the
            // same thread) doesn't count, as in `under:`: the first click once counted the missing-audio check's file
            // hashing, about 90 ms the app does on another thread (first-edit check, Leo 2026-12-07).
            self.bg_ms = 0.0;
            let t = Instant::now();
            let shot = self.step(inner, out)?;
            let input = t.elapsed().as_secs_f64() * 1e3 - self.bg_ms;
            let f = self.frame()?;
            let draw: f64 = f[0].1.parse().unwrap_or(0.0);
            self.frame.push(("timed.input", format!("{input:.2}")));
            self.frame.push(("timed.ms", format!("{:.2}", input + draw)));
            if !self.quiet { println!("timed {inner}: input={input:.2} frame={draw:.2} total={:.2} ms", input + draw); }
            return Ok(shot);
        }
        let (k, v) = step.split_once(':').ok_or_else(|| anyhow::anyhow!("step {step}: write kind:value"))?;
        // A drag with keys held: `drag.alt:…`, `drag.cmd.shift:…` (also `hold.`).
        let (k, held) = match k.split_once('.') {
            Some((base @ ("drag" | "hold"), mods)) => {
                let mut m = Modifiers::default();
                for p in mods.split('.') {
                    match p { "alt" => m.alt = true, "cmd" => m.platform = true, "shift" => m.shift = true, "ctrl" => m.control = true, _ => anyhow::bail!("step {step}: keys are alt, cmd, shift, ctrl") }
                }
                (base, m)
            }
            _ => (k, Modifiers::default()),
        };
        match k {
            // `keep:song_sig` notes a state value; `same:song_sig` checks it is back, `changed:song_sig` that it moved.
            "keep" => {
                if v == "song_sig" { self.kept_song = self.song_lines()?; }
                let val = self.value(v)?;
                self.kept.insert(step[5..].to_string(), val);
            }
            "same" | "changed" => {
                let was = self.kept.get(v).ok_or_else(|| anyhow::anyhow!("{step}: no keep:{v} before it"))?.clone();
                let now = self.value(v)?;
                if (now == was) != (k == "same") {
                    // The song's lines that differ, so a failure says what didn't come back.
                    let what = if k == "same" && v == "song_sig" {
                        let now_song = self.song_lines()?;
                        // SHOTS_SONG_DIFF=dir: both songs whole, for a diff tool.
                        if let Ok(d) = std::env::var("SHOTS_SONG_DIFF") {
                            let _ = std::fs::write(Path::new(&d).join("kept.json"), self.kept_song.join("\n"));
                            let _ = std::fs::write(Path::new(&d).join("now.json"), now_song.join("\n"));
                        }
                        song_diff(&self.kept_song, &now_song)
                    } else { String::new() };
                    anyhow::bail!("{step} failed: {v} was {was:?} and is {now:?}{what}");
                }
            }
            // `nolooks:new`: no layout problem (`looks`) the window didn't have at `keep:looks` (problems told apart by
            // their words, numbers left out: one that moved a pixel is the same one).
            "nolooks" => {
                let was = self.kept.get("looks").ok_or_else(|| anyhow::anyhow!("{step}: no keep:looks before it"))?.clone();
                let now = self.value("looks")?;
                let fold = |s: &str| -> std::collections::BTreeSet<String> {
                    s.split("; ").filter(|p| !p.is_empty()).map(|p| p.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect::<String>()).collect()
                };
                let (a, b) = (fold(&was), fold(&now));
                let new: Vec<&str> = now.split("; ").filter(|p| !p.is_empty() && !a.contains(&fold(p).into_iter().next().unwrap_or_default())).collect();
                if b.difference(&a).next().is_some() { anyhow::bail!("{step} failed: new layout problems: {}", new.join("; ")); }
            }
            // `up:<point>` lets go of a `hold:` there.
            "up" => { let (x, y) = self.point(v)?; self.input(PlatformInput::MouseUp(MouseUpEvent { position: point(px(x), px(y)), modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 1 }))?; }
            "key" => self.keys(v)?,
            "do" => self.command(v)?,
            "click" => { let (x, y) = self.point(v)?; self.click(x, y, false)? }
            "right" => { let (x, y) = self.point(v)?; self.click(x, y, true)? }
            "move" => { let (x, y) = self.point(v)?; self.hover(x, y)? }
            // Clicks with keys held: `shift:x,y`, `cmd:x,y`, `alt:x,y`; `dbl:x,y` a double-click.
            "shift" | "cmd" | "alt" | "dbl" => {
                let (x, y) = self.point(v)?;
                let m = Modifiers { shift: k == "shift", platform: k == "cmd", alt: k == "alt", ..Default::default() };
                self.press(x, y, MouseButton::Left, m, if k == "dbl" { 2 } else { 1 })?
            }
            // `drag:x1,y1,x2,y2` or `drag:<point>><point>` (`drag:@clip:Bass>@lane:Keys|9`), the second point also as
            // a move from the first (`drag:@Detail View edge>+0,-200`); `hold:…` stops before letting go.
            "drag" | "hold" => {
                let (from, to) = if let Some((a, b)) = v.split_once('>') {
                    let from = self.point(a)?;
                    let to = match b.trim().strip_prefix('+').or_else(|| b.trim().starts_with('-').then_some(b.trim())) {
                        Some(d) => { let (dx, dy) = d.split_once(',').ok_or_else(|| anyhow::anyhow!("step {step}: write +dx,dy"))?; (from.0 + dx.trim().parse::<f32>()?, from.1 + dy.trim().parse::<f32>()?) }
                        None => self.point(b)?,
                    };
                    (from, to)
                } else {
                    let n: Vec<f32> = v.split(',').map(|p| p.trim().parse()).collect::<Result<_, _>>()?;
                    anyhow::ensure!(n.len() == 4, "step {step}: write x1,y1,x2,y2 or point>point");
                    ((n[0], n[1]), (n[2], n[3]))
                };
                self.drag(from, to, held, k == "drag")?
            }
            // `scroll:x,y,dx,dy`: a trackpad scroll by points, fractions too; `scroll:<point>>dx,dy` over a named one.
            "scroll" if v.contains('>') => {
                let (a, b) = v.split_once('>').unwrap_or_default();
                let (x, y) = self.point(a)?;
                let (dx, dy) = b.split_once(',').ok_or_else(|| anyhow::anyhow!("step {step}: write <point>>dx,dy"))?;
                self.scroll(x, y, dx.trim().parse()?, dy.trim().parse()?)?
            }
            "scroll" => {
                let n: Vec<f32> = v.split(',').map(|p| p.trim().parse()).collect::<Result<_, _>>()?;
                anyhow::ensure!(n.len() == 4, "step {step}: write x,y,dx,dy");
                self.scroll(n[0], n[1], n[2], n[3])?
            }
            "type" => self.type_text(v)?,
            // `resize:WxH`: the window's new size in points, as a person dragging its corner.
            "resize" => {
                let (w, h) = v.split_once('x').ok_or_else(|| anyhow::anyhow!("step {step}: write WxH"))?;
                let to = size(px(w.trim().parse()?), px(h.trim().parse()?));
                self.cx.update_window(self.win, |_, window, cx| { window.resize(to); window.bounds_changed(cx); })?;
                self.cx.run_until_parked();
            }
            "settle" => self.settle(v.parse()?),
            // `plugins:2000`: a made-up Mac with that many plug-ins in the browser's Plug-ins section (makers, kinds,
            // AU and VST3 twins), for the browser's frame bench (perf-native.mjs); a real scan never runs in shots.
            "plugins" => { let n: usize = v.parse()?; self.with_browser(|b, cx| {
                b.library().update(cx, |l, cx| { l.plugins = made_up_plugins(n); l.app = true; cx.notify(); });
                b.set_section(crate::panels::browser::Section::Plugins, cx);
            })? }
            // `preview:0.25`: the browser's preview bar playing a made-up mix a quarter through, with its waveform
            // (shots have no engine to play one).
            "preview" => { let at: f64 = v.trim().parse()?; self.with_browser(move |b, cx| b.shot_preview("MIX 0006 [2026-05-05 180507]", at, cx))? }
            // `engine:fake`: Play and Stop work with no app connected (the playhead stands where play started).
            "engine" if v == "fake" => self.with_timeline(|t, _| t.fake_engine = true)?,
            // `keys:pt` / `keys:live` / `keys:logic`: the key set the mouse rules read from now (Solo Safe's click,
            // #919). Kept in shots' own prefs: a script that changes it puts `keys:live` back at its end.
            "keys" => { crate::commands::KeySet::from_code(v.trim()).save(); self.park(); }
            // `reopen:project`, the project as the next launch opens it: the view kept now, the timeline's own marks gone, the kept view read.
            "reopen" => self.with_timeline(|t, cx| {
                t.keep_view_now(cx);
                t.play_from = None;
                t.set_marks(None, None, cx);
                t.stopped_at = 0.0;
                t.view.playhead = 0.0;
                t.load_view(cx);
            })?,
            "wait" => self.wait(v.parse()?),
            "run" => self.run(v)?,
            // `view:<px a beat>[@<beat>]`: the timeline at that zoom, that beat at its left edge (0 unless given).
            "view" => {
                let (z, at) = v.split_once('@').map_or((v, "0"), |(a, b)| (a, b));
                let (ppb, x): (f64, f64) = (z.trim().parse()?, at.trim().parse()?);
                self.with_timeline(move |t, cx| { t.view.ppb = ppb; t.view.x_beats = x; cx.notify(); })?;
                self.park();
            }
            "media" if v == "fake" => self.fake_media()?,
            // Live states a picture has no engine for (motion recs): `motion:meters` (every meter loud, then quieter, so
            // the peak marks hold above), `motion:play@<beat>` (the transport playing there), `motion:agent@<track>`
            // (an agent's run just changed the track's first clip), `motion:hit@<target key>` (a controller moved it), `motion:dropout@<beat>` (the engine heard a dropout there),
                // `motion:message@<words>` (Claude's comment came in).
            "motion" => {
                let v = v.trim().to_string();
                self.with_timeline(move |t, cx| {
                    let song = t.doc.as_ref().map(|d| d.read(cx).song.clone());
                    let Some(song) = song else { return };
                    match v.split_once('@') {
                        None if v == "meters" => t.mix.update(cx, |m, _| {
                            let ids: Vec<String> = song.tracks.iter().map(|t| t.id.clone()).chain([crate::mixer::MAIN_ID.to_string()]).collect();
                            m.set_meters(ids.iter().map(|i| (i.clone(), (0.9, 0.8))).collect());
                            m.set_meters(ids.iter().map(|i| (i.clone(), (0.25, 0.2))).collect());
                        }),
                        Some(("play", b)) => { let at = b.parse::<f64>().unwrap_or(0.0) * project::PPQ; let pos = song.tempo.as_ref().map_or(0.0, |m| m.frame_at(at)); t.shot_playing = true; t.mix.update(cx, |m, _| { m.transport.playing = true; m.transport.pos = pos; }); }
                        Some(("agent", name)) => {
                            let Some(tr) = song.tracks.iter().find(|x| x.name == name) else { return };
                            let Some(c) = song.clips.iter().find(|c| c.span.t == tr.id) else { return };
                            let (s, e) = (c.span.s, c.end_tick);
                            let id = tr.id.clone();
                            if let Some(d) = t.doc.clone() { d.update(cx, |d, _| d.shot_agent_flash("Claude", &id, s, e)); }
                        }
                        Some(("hit", key)) => t.midi_hit(std::iter::once(key.to_string()), cx),
                        // `motion:dropout@<beat>`: the engine heard a dropout there while playing.
                        Some(("dropout", b)) => { if let Ok(b) = b.parse::<f64>() { t.shot_drops.push(b); } }
                        Some(("message", words)) => {
                            // `motion:message@<words>`: Claude's comment on the whole project comes in, as `togeda
                            // comment` writes it (an escaped `\n` included), while the Chat may be scrolled up.
                            let words = words.to_string();
                            if let Some(d) = t.doc.clone() { d.update(cx, |d, cx| { let _ = d.edit.ed.agent_comment("Claude", &words, &serde_json::json!({ "k": "song" }), false); cx.notify(); }); }
                        }
                        Some(("box", rest)) => {
                            // `motion:box@vol:<track name>`: an agent's run just set that box.
                            let (w, name) = rest.split_once(':').unwrap_or(("vol", rest));
                            let id = song.tracks.iter().find(|x| x.name == name).map(|x| x.id.clone()).unwrap_or_else(|| name.to_string());
                            if let Some(d) = t.doc.clone() { d.update(cx, |d, _| d.shot_box_flash("Claude", &format!("{w}:{id}"))); }
                        }
                        Some(("work", name)) => {
                            // `motion:work@<track name>`: Claude is at work on that track now (motion rec 27).
                            let Some(id) = song.tracks.iter().find(|x| x.name == name).map(|x| x.id.clone()) else { return };
                            t.shot_at_work.push((id, "Claude".into()));
                        }
                        Some(("rec", rest)) => {
                            // `motion:rec@<track name>:<from>:<to>` (beats): a take recording on it from there, the
                            // playhead at `to` (motion rec 26), its peaks a sung line's: phrases with gaps between.
                            let mut it = rest.split(':');
                            let name = it.next().unwrap_or("");
                            let from = it.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                            let to = it.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(from + 8.0);
                            let Some(ti) = t.data.project.tracks.iter().position(|x| x.name == name) else { return };
                            t.view.playhead = to;
                            let id = t.data.project.tracks[ti].id.clone();
                            t.mix.update(cx, |m, cx| m.set_armed(Some(id), cx));
                            let p = (0..200u32).map(|i| {
                                let gap = matches!(i % 50, 40..=49);
                                let n = (i.wrapping_mul(2654435761) >> 24) as f32 / 255.0;
                                if gap { (n * 12.0) as u8 } else { (90.0 + 150.0 * n * (0.6 + 0.4 * ((i as f32) * 0.3).sin().abs())).min(255.0) as u8 }
                            }).collect();
                            t.shot_rec = Some((ti, from, p));
                        }
                        Some(("launch", name)) => {
                            // `motion:launch@<scene name>`: that scene launched, as a click on its triangle.
                            let Some(id) = song.session.scenes.iter().find(|x| x.name == name).map(|x| x.id.clone()) else { return };
                            t.mix.update(cx, |m, cx| m.launch_scene(&song, &id, cx));
                        }
                        Some(("solo", name)) => {
                            let Some(id) = song.tracks.iter().find(|x| x.name == name).map(|x| x.id.clone()) else { return };
                            t.mix.update(cx, |m, _| { m.solo.insert(id); });
                        }
                        _ => {}
                    }
                    cx.notify();
                })?;
                self.wait(1);
            }
            // `show:<track>` or `show:clip:<name>`: the timeline scrolled so it is on screen, as a person scrolls to it
            // (a monkey's way to a feature on the 50th track).
            "show" => {
                let name = v.trim().to_string();
                let found = self.with_timeline(move |t, cx| {
                    let (track, beat) = match name.strip_prefix("clip:") {
                        Some(c) => match t.data.project.tracks.iter().enumerate().find_map(|(i, tr)| tr.clips.iter().find(|k| k.name == c).map(|k| (i, Some(k.start_beats)))) { Some(x) => x, None => return false },
                        None => match t.data.project.tracks.iter().position(|tr| tr.name == name) { Some(i) => (i, None), None => return false },
                    };
                    let id = t.data.project.tracks[track].id.clone();
                    t.show_track(&id);
                    if let Some(b) = beat { t.view.x_beats = (b - 1.0).max(-super::BEATS_PER_BAR); }
                    cx.notify();
                    true
                })?;
                if !found { anyhow::bail!("step {step}: no track or clip named that"); }
                self.wait(1);
            }
            // The project loader at <ms> into its show, counting 2 of 12 plug-ins (`loader:1500`); `loader:off` hides it.
            "loader" => {
                let shot = v.parse::<u64>().ok().map(|t| super::loader::LoaderShot(Some(editor_core::loader::Progress { done: 1, total: 12, name: "Omnisphere".into() }), t));
                self.cx.update(|cx| { match shot { Some(s) => cx.set_global(s), None => { cx.remove_global::<super::loader::LoaderShot>(); } } cx.refresh_windows(); });
                self.cx.run_until_parked();
            }
            // A downloaded update waiting for Restart (`update:ready`): the update bar shows.
            "update" => { self.cx.update(|cx| { cx.set_global(super::shell::UpdateReady); cx.refresh_windows(); }); self.cx.run_until_parked(); }
            "shot" => {
                // A plain name: a saved script's shot stays in its own folder.
                anyhow::ensure!(!v.is_empty() && !v.contains(['/', '\\']) && v != "." && v != "..", "shot:{v}: use a plain name");
                self.save(&out.join(format!("{v}.png")))?; return Ok(true);
            }
            "expect" => self.expect(v)?,
            "pick" => self.pick(v)?,
            // The feedback trace since the window opened, as Send Feedback's lines say it (names kept): <out>/<name>.txt.
            "trace" => {
                anyhow::ensure!(!v.is_empty() && !v.contains(['/', '\\']) && v != "." && v != "..", "trace:{v}: use a plain name");
                self.cx.run_until_parked();
                let lines = {
                    let t = editor_core::trace::global().lock().map_err(|_| anyhow::anyhow!("trace: the trace is locked"))?;
                    let evs = t.events_since(self.trace_from);
                    editor_core::trace::compact(evs, &editor_core::trace::flags_of(evs), usize::MAX, editor_core::trace::tz_minutes(), &|s: &str| s.to_string())
                };
                std::fs::create_dir_all(out)?;
                std::fs::write(out.join(format!("{v}.txt")), lines.join("\n") + "\n")?;
            }
            _ => anyhow::bail!("step {step}: kinds are key, do, targets, click, right, shift, cmd, alt, dbl, drag, hold, up, move, scroll, type, wait, settle, reopen, update, engine, shot, expect, keep, same, changed, pick, trace (and state, frame)"),
        }
        Ok(false)
    }
}

/// The `shots` binary.
/// A device's Inside window as a picture, with no project or app (Leo 2026-12-08, the look-inside page):
/// `shots --inside <file.togeda-device> <out.png> [playing] [pick:<block>] [listen:<block>] [size:WxH]`. `playing` draws
/// made-up levels and scopes, as the engine's taps would show them.
fn inside_shot(args: &[String]) -> anyhow::Result<()> {
    use crate::panels::devices::inside::{picture_taps, window_size, InsideView};
    let (file, out) = match args { [f, o, ..] => (f, PathBuf::from(o)), _ => anyhow::bail!("shots --inside <file.togeda-device> <out.png> [playing] [pick:<block>] [listen:<block>] [size:WxH]") };
    let src = std::fs::read_to_string(file)?;
    let inside = editor_core::devices::inside_of_source(&src).ok_or_else(|| anyhow::anyhow!("{file}: not a device file this build reads"))?;
    let (w0, h0) = window_size(&inside);
    let (mut w, mut h, mut playing, mut pick, mut listen) = (w0, h0, false, None, None);
    let block = |n: &str| inside.nodes.iter().position(|b| b.name == n).ok_or_else(|| anyhow::anyhow!("no block {n}"));
    for a in &args[2..] {
        match a.split_once(':') {
            None if a == "playing" => playing = true,
            Some(("pick", n)) => pick = Some(block(n)?),
            Some(("listen", n)) => listen = Some(block(n)?),
            Some(("size", v)) => if let Some((a, b)) = v.split_once('x') { w = a.parse()?; h = b.parse()?; },
            _ => anyhow::bail!("unknown: {a}"),
        }
    }
    let taps = playing.then(|| picture_taps(&inside, pick));
    let text = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text, Arc::new(kit::icon::Assets), gpui_platform::current_headless_renderer);
    let win = cx.open_window(size(px(w), px(h)), move |_, cx| {
        kit::init(cx);
        crate::info::Info::init(cx);
        cx.new(|_| InsideView::picture(inside, taps, pick, listen))
    })?;
    cx.run_until_parked();
    cx.simulate_window_scale_factor_change(win.into(), 2.0);
    cx.update_window(win.into(), |_, window, cx| { window.refresh(); window.draw(cx).clear(cx); })?;
    let img = cx.capture_screenshot(win.into())?;
    if let Some(d) = out.parent() { std::fs::create_dir_all(d)?; }
    img.save(&out)?;
    println!("{}", out.display());
    Ok(())
}

pub fn shots() -> anyhow::Result<()> {
    // A project's picture is drawn, not decoded (no AVFoundation offscreen): 2 minutes of 1080p at 23.976, as the
    // hostile project's picture says. SAFETY: before any other thread starts.
    if std::env::var_os("TOGEDA_FAKE_PICTURE").is_none() { unsafe { std::env::set_var("TOGEDA_FAKE_PICTURE", "1920x1080@23.976x2877"); } }
    // Its own prefs and app state: a run (the monkey clicks everything) never changes this Mac's.
    editor_core::session::use_scratch_data("shots");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut spec, mut out, mut bench, mut w, mut h) = (None::<String>, PathBuf::from("shots"), 0usize, 1440.0f32, 900.0f32);
    let mut steps = Vec::new();
    if args.first().map(String::as_str) == Some("--test") {
        return run_tests(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("--monkey-run") {
        return monkey::monkey_run(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("--monkey-coverage") {
        return monkey::monkey_coverage(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("--monkey") {
        return monkey::monkey(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("--serve") {
        return serve(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("--name") {
        return name_script(args.get(1).ok_or_else(|| anyhow::anyhow!("--name a.test"))?);
    }
    // `--make-bench DIR N`: a project with N comments to time clicks on (guide_shots.rs make_bench).
    if args.first().map(String::as_str) == Some("--inside") {
        return inside_shot(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("--make-bench") {
        let dir = PathBuf::from(args.get(1).ok_or_else(|| anyhow::anyhow!("--make-bench DIR N"))?);
        let n = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(200);
        println!("{}", super::guide_shots::make_bench(&dir, n)?.display());
        return Ok(());
    }
    if let Ok(t) = std::env::var("TOGEDA_THEME") { crate::kit::theme::set_theme(&t); }
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = it.next().map(PathBuf::from).unwrap_or(out),
            "--bench" => bench = it.next().and_then(|s| s.parse().ok()).unwrap_or(10),
            // Draws in a theme (design/tokens.json `themes`); TOGEDA_THEME does the same.
            "--theme" => crate::kit::theme::set_theme(it.next().map_or("", String::as_str)),
            "--size" => {
                if let Some((a, b)) = it.next().and_then(|s| s.split_once('x')) { w = a.parse()?; h = b.parse()?; }
            }
            "-h" | "--help" => {
                println!("shots <project | file.togeda | synthetic:TxC> [--size 1440x900] [--out DIR] [--bench N] [key:cmd-e] [do:Command] [click:x,y] [right:x,y] [move:x,y] [scroll:x,y,dx,dy] [wait:ms] [shot:name] [state] [frame] [expect:key=value]");
                println!("shots --serve <project> [--size WxH]   (a live window: one step a line on stdin, save:a.test keeps them)");
                println!("shots --test a.test [b.test …]   (one step a line, # comments, or two spaces and # after a step, open: and size: lines first)");
                return Ok(());
            }
            "state" | "frame" => steps.push(a.clone()),
            s if spec.is_none() && !s.contains(':') || s.starts_with("synthetic:") && spec.is_none() => spec = Some(s.to_string()),
            s => steps.push(s.to_string()),
        }
    }
    let spec = spec.unwrap_or_else(|| "synthetic:20x10".into());
    let t0 = Instant::now();
    let mut s = Shooter::open(&spec, w, h)?;
    let t_open = t0.elapsed();
    let mut shots = 0;
    for st in &steps {
        if s.step(st, &out)? { shots += 1; }
    }
    if shots == 0 { s.save(&out.join("shot.png"))?; }
    let mut ms = Vec::new();
    for _ in 0..bench {
        let t = Instant::now();
        s.shot()?;
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "{{\"openMs\":{:.0},\"steps\":{},\"totalMs\":{:.0}{},\"out\":\"{}\"}}",
        t_open.as_secs_f64() * 1e3, steps.len(), t0.elapsed().as_secs_f64() * 1e3,
        if ms.is_empty() { String::new() } else { format!(",\"benchShots\":{},\"medianShotMs\":{:.1}", ms.len(), ms[ms.len() / 2]) },
        out.display()
    );
    Ok(())
}

/// A saved script: its project, window size and steps.
struct Script { spec: String, w: f32, h: f32, zoom: f32, steps: Vec<(usize, String)>, open_under: Option<f64> }

/// Reads a `.test` file: `open:` and `size:` lines, then one step a line. A line starting `#` is a comment, and so is
/// the rest of a line after two spaces and `#` (one space keeps it: `open: Demo #1`).
fn read_script(text: &str) -> anyhow::Result<Script> {
    let mut sc = Script { spec: "synthetic:20x10".into(), w: 1440.0, h: 900.0, zoom: 1.0, steps: Vec::new(), open_under: None };
    for (i, line) in text.lines().enumerate() {
        let line = line.split("  #").next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        if let Some(v) = line.strip_prefix("open:") { sc.spec = v.trim().to_string(); continue; }
        // `open under: <ms>`: the project opens, window settled, within that time (work sent off its thread apart).
        if let Some(v) = line.strip_prefix("open under:") {
            sc.open_under = Some(v.trim().parse().map_err(|_| anyhow::anyhow!("line {}: open under: <ms>", i + 1))?);
            continue;
        }
        // `zoom: 150`: the editor at that UI zoom (Settings › General › Zoom, app/zoom.rs), `size:` still screen points.
        if let Some(v) = line.strip_prefix("zoom:") { sc.zoom = v.trim().trim_end_matches('%').trim().parse::<f32>()? / 100.0; continue; }
        if let Some(v) = line.strip_prefix("size:") {
            let (a, b) = v.trim().split_once('x').ok_or_else(|| anyhow::anyhow!("line {}: size: WxH", i + 1))?;
            (sc.w, sc.h) = (a.parse()?, b.parse()?);
            continue;
        }
        sc.steps.push((i + 1, line.to_string()));
    }
    Ok(sc)
}

/// `shots --serve <project> [--size WxH]`: a live window for an agent (option 1 of the agentic UI testing page). It reads
/// one step a line from stdin and answers each with lines of its own and then `ok` or `error: …` (`state`, `targets`
/// and `frame` print as they do; `shot:name` saves into `--out`). An agent tries things the way a person would, reads
/// what changed, and keeps what it found: `save:path.test` writes the steps that worked so far as a script (`open:`
/// and `size:` first; the looking steps `state`, `targets`, `frame` and `shot:` left out), which `--test` runs from
/// then on. `quit` (or the end of stdin) ends it.
fn serve(args: &[String]) -> anyhow::Result<()> {
    use std::io::{BufRead, Write};
    let (mut spec, mut out, mut w, mut h) = (None::<String>, PathBuf::from("shots"), 1440.0f32, 900.0f32);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = it.next().map(PathBuf::from).unwrap_or(out),
            "--size" => if let Some((a, b)) = it.next().and_then(|s| s.split_once('x')) { w = a.parse()?; h = b.parse()?; },
            s => spec = Some(s.to_string()),
        }
    }
    let spec = spec.ok_or_else(|| anyhow::anyhow!("shots --serve <project> [--size WxH] [--out DIR]"))?;
    let mut s = Shooter::open(&spec, w, h)?;
    let mut kept: Vec<String> = Vec::new();
    let stdout = std::io::stdout();
    println!("ready {spec} {w}x{h}");
    stdout.lock().flush()?;
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let step = line.trim();
        if step.is_empty() || step.starts_with('#') { continue; }
        if step == "quit" { break; }
        let res = if let Some(path) = step.strip_prefix("save:") {
            let mut text = format!("open: {spec}\nsize: {w}x{h}\n");
            for k in &kept { text.push_str(k); text.push('\n'); }
            std::fs::write(path.trim(), text).map_err(anyhow::Error::from)
        } else {
            s.step(step, &out).map(|_| {
                if !looking(step) { kept.push(step.to_string()); }
            })
        };
        match res {
            Ok(()) => println!("ok"),
            Err(e) => println!("error: {}", e.to_string().replace('\n', " ")),
        }
        stdout.lock().flush()?;
    }
    Ok(())
}

/// A step that only looks (prints or saves a picture): a saved script leaves it out.
fn looking(step: &str) -> bool {
    matches!(step, "state" | "frame" | "targets") || step.starts_with("targets:") || step.starts_with("shot:")
}

/// `shots --name a.test`: runs the script and prints it with its points as names (`name_of`) where one fits, so an old
/// script moves to steps by name; points with no name stay. Check the printed script with `--test` before keeping it.
fn name_script(f: &str) -> anyhow::Result<()> {
    let path = PathBuf::from(f);
    let text = std::fs::read_to_string(&path)?;
    let sc = read_script(&text)?;
    let spec = match path.parent().map(|d| d.join(&sc.spec)) { Some(p) if p.exists() => p.to_string_lossy().into_owned(), _ => sc.spec.clone() };
    let out = path.with_extension("shots");
    let mut s = Shooter::open_zoomed(&spec, sc.w, sc.h, "gpui", sc.zoom)?; // a script's `zoom:` holds here too
    s.quiet = true;
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for (line, st) in &sc.steps {
        let named = (|| -> anyhow::Result<Option<String>> {
            let Some((kind, v)) = st.split_once(':') else { return Ok(None) };
            let num = |p: &str| -> Option<(f32, f32)> { let (a, b) = p.split_once(',')?; Some((a.trim().parse().ok()?, b.trim().parse().ok()?)) };
            match kind {
                "click" | "right" | "shift" | "cmd" | "alt" | "dbl" | "move" => {
                    let Some((x, y)) = num(v) else { return Ok(None) };
                    Ok(s.name_of(x, y, kind == "move")?.map(|n| format!("{kind}:{n}")))
                }
                "drag" | "hold" => {
                    let n: Vec<f32> = v.split(',').filter_map(|p| p.trim().parse().ok()).collect();
                    if n.len() != 4 || v.split(',').count() != 4 { return Ok(None) }
                    let a = s.name_of(n[0], n[1], true)?;
                    let b = s.name_of(n[2], n[3], true)?;
                    Ok(match (a, b) { (Some(a), Some(b)) => Some(format!("{kind}:{a}>{b}")), _ => None })
                }
                _ => Ok(None),
            }
        })()?;
        if let Some(n) = named {
            let l = &mut lines[line - 1];
            let rest = l.find("  #").map(|i| l[i..].to_string()).unwrap_or_default();
            let lead: String = l.chars().take_while(|c| c.is_whitespace()).collect();
            *l = format!("{lead}{n}{rest}");
        }
        s.step(st, &out).map_err(|e| anyhow::anyhow!("line {line}: {e}"))?;
    }
    println!("{}", lines.join("\n"));
    Ok(())
}

/// What a use case cost a person to do (option 13 of the agentic UI testing page, Leo 2026-12-04 "ok do all"), measured
/// as a script runs, with no AI: its steps (presses, keys, commands, menu rows), how far the pointer went, presses that
/// changed nothing, small targets it had to hit, paths only a right-click reaches, and words only a hover shows.
#[derive(Default, Debug)]
pub struct Usability {
    pub steps: usize,
    pub travel: f32,
    pub dead: Vec<String>,
    pub small: Vec<String>,
    pub hidden: Vec<String>,
    pub hover: Vec<String>,
}

/// Under this many points wide or high, a control a step had to hit is a small target (Apple's and Fitts' rule of thumb
/// for a mouse; the design system's `looks` flags under 10).
pub const SMALL_TARGET: f32 = 14.0;

impl Usability {
    /// One JSON line: the script's name and its numbers (`crates/app/scenarios/usability.mjs` reads them).
    pub fn json(&self, script: &str) -> String {
        // Each one once, with how many times when more ("track:Bass 10x10 ×8").
        let once = |v: &[String]| -> Vec<String> {
            let mut seen: Vec<(String, usize)> = vec![];
            for x in v { match seen.iter_mut().find(|(s, _)| s == x) { Some((_, n)) => *n += 1, None => seen.push((x.clone(), 1)) } }
            seen.into_iter().map(|(s, n)| if n > 1 { format!("{s} ×{n}") } else { s }).collect()
        };
        serde_json::json!({ "script": script, "steps": self.steps, "travel": self.travel.round(), "dead": once(&self.dead),
            "small": once(&self.small), "hidden": once(&self.hidden), "hover": once(&self.hover) }).to_string()
    }
}

/// The kind of a step, without its keys held (`drag.alt` is a drag) or a `timed:` around it.
fn step_kind(st: &str) -> (&str, &str) {
    let st = st.strip_prefix("timed:").or_else(|| st.strip_prefix("flicker:")).unwrap_or(st);
    let (k, v) = st.split_once(':').unwrap_or((st, ""));
    (k.split('.').next().unwrap_or(k), v)
}

impl Shooter {
    /// A control's size by name (`@Split`), None for points given as numbers, a lane at a bar, or what isn't a control
    /// (a clip's or track's name marks one point of a much larger place to press).
    pub fn target_size(&mut self, point: &str) -> Option<(f32, f32)> {
        let name = point.trim().strip_prefix('@')?;
        if name.contains('|') { return None; }
        let all = self.targets().ok()?;
        let (w, h) = self.cx.update_window(self.win, |_, window, _| { let v = window.viewport_size(); (f32::from(v.width), f32::from(v.height)) }).ok()?;
        crate::targets::find(&all, name, w, h).ok().filter(|t| t.kind == "control").map(|t| (t.w, t.h))
    }

    /// Runs a step as `step` does and adds what it cost to `u`.
    pub fn measured_step(&mut self, st: &str, out: &std::path::Path, u: &mut Usability, hovered: &mut Option<String>) -> anyhow::Result<bool> {
        let (k, v) = step_kind(st);
        let press = matches!(k, "click" | "right" | "shift" | "cmd" | "alt" | "dbl" | "drag");
        if press || matches!(k, "key" | "type" | "do" | "pick") { u.steps += 1; }
        if press {
            *hovered = None;
            // The points pressed by name: a small one is counted (a drag's start only: where it lands is a lane).
            let first = v.split('>').next().unwrap_or(v);
            if let Some((w, h)) = self.target_size(first) && (w < SMALL_TARGET || h < SMALL_TARGET) {
                u.small.push(format!("{} {w:.0}x{h:.0}", first.trim().trim_start_matches('@')));
            }
            if k == "right" { u.hidden.push(v.trim().trim_start_matches('@').to_string()); }
        }
        if k == "move" { *hovered = Some(v.trim().trim_start_matches('@').to_string()); }
        if k == "expect" && v.starts_with("info") && let Some(h) = hovered.take() { u.hover.push(h); }
        let before = if press { Some(self.state_with(false)?) } else { None };
        let p0 = self.pointer;
        let shot = self.step(st, out)?;
        let p1 = self.pointer;
        // From where the pointer was (the first press starts the count: no pointer before it).
        if p0 != (-1000.0, -1000.0) { u.travel += ((p1.0 - p0.0).powi(2) + (p1.1 - p0.1).powi(2)).sqrt(); }
        if let Some(b) = before && self.state_with(false)? == b { u.dead.push(v.trim().trim_start_matches('@').to_string()); }
        Ok(shot)
    }
}

/// `shots --test [--usability <file>] a.test …`: each script in its own window; a line per script, and exit 1 when
/// one failed. `--usability` adds a JSON line per passing script to the file (`Usability`).
fn run_tests(args: &[String]) -> anyhow::Result<()> {
    let mut usability_out: Option<PathBuf> = None;
    let mut files: Vec<String> = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--usability" { usability_out = it.next().map(PathBuf::from); } else { files.push(a.clone()); }
    }
    let files = &files;
    let mut failed = 0;
    for f in files {
        let path = PathBuf::from(f);
        let t = Instant::now();
        let res = (|| -> anyhow::Result<usize> {
            let sc = read_script(&std::fs::read_to_string(&path)?)?;
            // A project named relative to the script is found from the script's folder.
            let spec = match path.parent().map(|d| d.join(&sc.spec)) { Some(p) if p.exists() => p.to_string_lossy().into_owned(), _ => sc.spec.clone() };
            let out = path.with_extension("shots");
            let t_open = Instant::now();
            let mut s = Shooter::open_zoomed(&spec, sc.w, sc.h, "gpui", sc.zoom)?;
            let took = t_open.elapsed().as_secs_f64() * 1e3 - s.bg_ms;
            if let Some(ms) = sc.open_under { anyhow::ensure!(took <= ms, "open under: {ms} failed: took {took:.0} ms"); }
            s.quiet = true;
            let (mut u, mut hovered) = (Usability::default(), None);
            for (line, st) in &sc.steps {
                if usability_out.is_some() { s.measured_step(st, &out, &mut u, &mut hovered) } else { s.step(st, &out) }
                    .map_err(|e| anyhow::anyhow!("line {line}: {e}"))?;
            }
            if let Some(o) = &usability_out {
                use std::io::Write;
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                // The numbers are advice: a row that can't be written warns and the script still passes.
                let wrote = std::fs::OpenOptions::new().create(true).append(true).open(o).and_then(|mut file| writeln!(file, "{}", u.json(&name)));
                if let Err(e) = wrote { eprintln!("warning: {f}: usability row not written to {}: {e}", o.display()); }
            }
            Ok(sc.steps.iter().filter(|(_, st)| st.starts_with("expect:")).count())
        })();
        match res {
            Ok(n) => println!("ok   {f}  ({n} checks, {:.0} ms)", t.elapsed().as_secs_f64() * 1e3),
            Err(e) => { failed += 1; println!("FAIL {f}  {e}"); }
        }
    }
    if failed > 0 { anyhow::bail!("{failed} of {} scripts failed", files.len()); }
    Ok(())
}

/// The character a named key types (US layout), as a real keystroke carries it; None for keys that type nothing.
fn typed_char(key: &str, shift: bool) -> Option<String> {
    let c = match (key, shift) {
        ("space", _) => " ",
        ("minus", false) => "-", ("minus", true) => "_",
        ("equal", false) => "=", ("equal", true) => "+",
        ("comma", false) => ",", ("comma", true) => "<",
        ("period", false) => ".", ("period", true) => ">",
        ("slash", false) => "/", ("slash", true) => "?",
        ("semicolon", false) => ";", ("semicolon", true) => ":",
        ("quote", false) => "'", ("quote", true) => "\"",
        ("backquote", false) => "`", ("backquote", true) => "~",
        ("bracketleft", false) => "[", ("bracketleft", true) => "{",
        ("bracketright", false) => "]", ("bracketright", true) => "}",
        ("backslash", false) => "\\", ("backslash", true) => "|",
        (k, false) if k.chars().count() == 1 => return Some(k.to_string()),
        (k, true) if k.chars().count() == 1 => return Some(k.to_uppercase()),
        _ => return None,
    };
    Some(c.to_string())
}

/// The lines of two songs that differ, a few on each side with the line before each for context (" (- was, + is)").
fn song_diff(was: &[String], now: &[String]) -> String {
    let (mut a, mut b) = (0, 0);
    let mut out = vec![];
    while out.len() < 12 && (a < was.len() || b < now.len()) {
        if a < was.len() && b < now.len() && was[a] == now[b] { a += 1; b += 1; continue; }
        // Find where they meet again: the nearest line of one side seen in the next 40 of the other.
        let ahead_b = (b..now.len().min(b + 40)).find(|&j| a < was.len() && now[j] == was[a]);
        let ahead_a = (a..was.len().min(a + 40)).find(|&i| b < now.len() && was[i] == now[b]);
        let ctx = if a > 0 { was[a - 1].trim() } else { "" };
        match (ahead_a, ahead_b) {
            (_, Some(j)) if ahead_a.is_none_or(|i| j - b <= i - a) => { for l in &now[b..j] { out.push(format!("+ {} (after {ctx})", l.trim())); } b = j; }
            (Some(i), _) => { for l in &was[a..i] { out.push(format!("- {} (after {ctx})", l.trim())); } a = i; }
            _ => {
                if a < was.len() { out.push(format!("- {} (after {ctx})", was[a].trim())); a += 1; }
                if b < now.len() { out.push(format!("+ {}", now[b].trim())); b += 1; }
            }
        }
    }
    if out.is_empty() { String::new() } else { format!("; song: {}", out.join(" | ")) }
}

/// `n` plug-ins as a big studio's scan lists them: 60 makers, effects and instruments by tag, every fourth an AU with a
/// VST3 twin (one row in the list, both in Format's counts).
fn made_up_plugins(n: usize) -> Vec<applink::msg::PluginDesc> {
    const KINDS: [(&str, &str); 8] = [("Effect", "Fx|EQ"), ("Effect", "Fx|Dynamics"), ("Effect", "Fx|Reverb"), ("Effect", "Fx|Delay"),
        ("Effect", "Fx|Distortion"), ("Effect", "Fx|Modulation"), ("Instrument", "Instrument|Synth"), ("Instrument", "Instrument|Sampler")];
    let mut out = Vec::with_capacity(n);
    let mut i = 0;
    while out.len() < n {
        let (category, tags) = KINDS[i % KINDS.len()];
        let name = format!("Plug-in {} {}", i + 1, ["Pro", "Studio", "Vintage", "Space", "Mono", "Multi"][i % 6]);
        let vendor = format!("Maker {}", i % 60 + 1);
        let desc = |format: &str| applink::msg::PluginDesc { id: format!("{}:{i}", format.to_lowercase()), format: format.into(), name: name.clone(),
            vendor: vendor.clone(), version: "1".into(), category: category.into(), tags: Some(tags.into()) };
        out.push(desc("VST3"));
        if i % 4 == 0 && out.len() < n { out.push(desc("AU")); }
        i += 1;
    }
    out
}

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
static COUNTING: AtomicBool = AtomicBool::new(false);
/// The system allocator, counting: the shots binary installs it, so `frame` says how many allocations and bytes a
/// frame made (`frame.allocs`, `frame.alloc_kb`; waste benches, Leo 2026-12-07). A relaxed add per allocation.
pub struct Counting;
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        COUNTING.store(true, Relaxed);
        ALLOCS.fetch_add(1, Relaxed);
        ALLOC_BYTES.fetch_add(l.size() as u64, Relaxed);
        unsafe { std::alloc::System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) { unsafe { std::alloc::System.dealloc(p, l) } }
    unsafe fn realloc(&self, p: *mut u8, l: std::alloc::Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        ALLOC_BYTES.fetch_add(n as u64, Relaxed);
        unsafe { std::alloc::System.realloc(p, l, n) }
    }
}

#[cfg(test)]
mod tests {
    /// The editor opens, takes a click, a command and a key, and draws at 2x. Needs a renderer: a GPU, or software
    /// Vulkan in a container (mesa-vulkan-drivers); `cargo test -p gpui-timeline --features shots shots`.
    #[test]
    fn a_project_is_shot_after_steps_with_no_screen() {
        let dir = std::env::temp_dir().join("togeda-shots-test");
        let _ = std::fs::remove_dir_all(&dir);
        let file = crate::fixture::make_project(&dir, "Shots").unwrap().togeda;
        let mut s = super::Shooter::open(&file.to_string_lossy(), 1200.0, 800.0).unwrap();
        let before = s.shot().unwrap();
        assert_eq!((before.width(), before.height()), (2400, 1600));
        s.step("do:ToggleSessionView", &dir).unwrap();
        let after = s.shot().unwrap();
        assert_ne!(before.as_raw(), after.as_raw(), "Session View draws something else");
        assert!(s.step("shot:session", &dir).unwrap());
        assert!(dir.join("session.png").exists());
        // Checks without pixels: the view and the selection as words, and what a frame drew.
        s.step("expect:view=session", &dir).unwrap();
        s.step("do:ToggleSessionView", &dir).unwrap();
        s.step("do:SelectAll", &dir).unwrap();
        s.step("expect:view=arrangement", &dir).unwrap();
        let n = s.state().unwrap().into_iter().find(|(k, _)| *k == "clips").unwrap().1;
        s.step(&format!("expect:selected_clips={n}"), &dir).unwrap();
        s.step("frame", &dir).unwrap();
        s.step("expect:frame.quads>0", &dir).unwrap();
        let err = s.step("expect:view=session", &dir).unwrap_err().to_string();
        assert!(err.contains("view is \"arrangement\""), "{err}");
    }

    /// Steps by name: a control, a clip's name bar and a lane at a bar are pressed by name, and a name that isn't on
    /// screen fails with what is near it.
    #[test]
    fn jumps_are_size_changes_and_pushes() {
        use super::{Boxes, jumped};
        let b = |v: &[(&str, (f32, f32, f32, f32))]| v.iter().map(|(k, r)| (k.to_string(), *r)).collect::<Boxes>();
        let was = b(&[("Mute", (10., 100., 20., 16.)), ("Solo", (32., 100., 20., 16.)), ("Play", (700., 8., 24., 20.)), ("Volume", (60., 100., 40., 16.))]);
        // A scroll: the headers move up together, the toolbar stays.
        let scrolled = b(&[("Mute", (10., 94., 20., 16.)), ("Solo", (32., 94., 20., 16.)), ("Play", (700., 8., 24., 20.)), ("Volume", (60., 94., 40., 16.))]);
        assert!(jumped(&was, &scrolled, false, false).is_empty());
        // The volume box grew (its words got longer) and pushed Solo.
        let pushed = b(&[("Mute", (10., 100., 20., 16.)), ("Solo", (40., 100., 20., 16.)), ("Play", (700., 8., 24., 20.)), ("Volume", (60., 100., 48., 16.))]);
        assert_eq!(jumped(&was, &pushed, false, false), vec!["Solo".to_string(), "Volume".to_string()]);
        // A zoom sizes widths on purpose.
        assert_eq!(jumped(&was, &pushed, true, false), vec!["Solo".to_string()]);
    }

    #[test]
    fn wave_flips_are_short_changes_and_back() {
        use super::wave_flips;
        let (p, s) = (false, true);
        assert_eq!(wave_flips(&[p, p, p, s, s, s, s]), 0, "the zoom passing the finest peak");
        assert_eq!(wave_flips(&[p, s, s, s, s, p, p]), 0, "in and out again");
        assert_eq!(wave_flips(&[s, s, s, p, s, s, s, p, p, s, s, s]), 2, "peaks for a frame, then two");
        assert_eq!(wave_flips(&[s, p, s]), 1);
    }

    #[test]
    fn steps_press_controls_and_clips_by_name() {
        let dir = std::env::temp_dir().join("togeda-shots-names");
        let _ = std::fs::remove_dir_all(&dir);
        let file = crate::fixture::make_project(&dir, "Names").unwrap().togeda;
        let mut s = super::Shooter::open(&file.to_string_lossy(), 1200.0, 800.0).unwrap();
        let all = s.targets().unwrap();
        let clip = all.iter().find(|t| t.kind == "clip" && !t.name.contains('|')).expect("a clip by name").name.clone();
        s.step(&format!("click:@{clip}"), &dir).unwrap();
        s.step(&format!("expect:selected_clip_names={}", clip.trim_start_matches("clip:")), &dir).unwrap();
        let lane = all.iter().find(|t| t.kind == "lane" && t.name != "lane:Main").unwrap().name.clone();
        s.step(&format!("click:@{lane}|2"), &dir).unwrap();
        s.step("expect:insert~4.00", &dir).unwrap();
        let err = s.step("click:@No Such Button", &dir).unwrap_err().to_string();
        assert!(err.contains("nothing by that name"), "{err}");
        // A point names itself back: the name found for a control's middle presses the same control.
        let solo = all.iter().find(|t| t.name.starts_with("Solo ")).expect("a track's Solo").clone();
        let (x, y) = solo.center();
        assert_eq!(s.name_of(x, y, false).unwrap().as_deref(), Some(format!("@{}", solo.name).as_str()));
    }

    /// Behind Session View the timeline's clips can't be pressed by name: a press there landed on Session View's
    /// controls (monkey 2026-12-04).
    #[test]
    fn the_timelines_parts_are_not_targets_while_session_view_is_in_front() {
        let dir = std::env::temp_dir().join("togeda-shots-behind");
        let _ = std::fs::remove_dir_all(&dir);
        let file = crate::fixture::make_project(&dir, "Behind").unwrap().togeda;
        let mut s = super::Shooter::open(&file.to_string_lossy(), 1200.0, 800.0).unwrap();
        let clip = s.targets().unwrap().into_iter().find(|t| t.kind == "clip" && !t.name.contains('|')).expect("a clip by name").name;
        s.step("do:ToggleSessionView", &dir).unwrap();
        assert!(s.targets().unwrap().iter().all(|t| t.name != clip && !t.name.starts_with("lane:")), "{clip} behind Session View");
        let err = s.step(&format!("click:@{clip}"), &dir).unwrap_err().to_string();
        assert!(err.contains("nothing by that name"), "{err}");
    }

    /// Cmd+V puts copied clips on the track under the mouse at the insert line (CLAUDE.md's Cmd+V rule, as Finder
    /// files go), not on the insert line's track.
    #[test]
    fn paste_goes_on_the_track_under_the_mouse() {
        let dir = std::env::temp_dir().join("togeda-shots-paste-under");
        let _ = std::fs::remove_dir_all(&dir);
        let file = crate::fixture::make_project(&dir, "Paste").unwrap().togeda;
        let mut s = super::Shooter::open(&file.to_string_lossy(), 1200.0, 800.0).unwrap();
        let all = s.targets().unwrap();
        let clip = all.iter().find(|t| t.kind == "clip" && !t.name.contains('|')).expect("a clip").name.clone();
        let lanes: Vec<String> = all.iter().filter(|t| t.kind == "lane" && t.name != "lane:Main").map(|t| t.name.clone()).collect();
        assert!(lanes.len() >= 2, "two tracks: {lanes:?}");
        s.step(&format!("click:@{clip}"), &dir).unwrap();
        s.step("do:Copy", &dir).unwrap();
        s.step(&format!("click:@{}|9", lanes[0]), &dir).unwrap(); // the insert line on the first track
        s.step(&format!("move:@{}|3", lanes[1]), &dir).unwrap(); // the mouse over the second
        s.step("do:Paste", &dir).unwrap();
        s.step(&format!("expect:selected_clip_tracks={}", lanes[1].trim_start_matches("lane:")), &dir).unwrap();
    }

    /// In 3/4 a Bar of the grid is 3 beats: Nudge by a Bar moves the playhead to bar 2, not to bar 2's second beat.
    #[test]
    fn a_bar_of_the_grid_follows_the_projects_signature() {
        let dir = std::env::temp_dir().join("togeda-shots-three-four");
        let _ = std::fs::remove_dir_all(&dir);
        let file = crate::fixture::make_project(&dir, "Waltz").unwrap().togeda;
        let mut d = editor_core::edit::EditDoc::open(&file, "t").unwrap();
        d.ed.tx("Signature", |e| e.set_sig(3, 4));
        d.dirty = true;
        d.save().unwrap();
        let mut s = super::Shooter::open(&file.to_string_lossy(), 1200.0, 800.0).unwrap();
        for st in ["key:escape", "do:GoToStart", "do:FixedOrAdaptiveGrid", "do:WidenGrid", "do:WidenGrid", "do:WidenGrid", "do:WidenGrid", "do:NudgeRight"] {
            s.step(st, &dir).unwrap();
        }
        s.step("expect:playhead=3.00", &dir).unwrap();
    }

    /// A live session keeps what it did and leaves out what only looked.
    #[test]
    fn a_saved_session_keeps_doing_steps_not_looking_ones() {
        for st in ["state", "frame", "targets", "targets:clip:", "shot:menu"] { assert!(super::looking(st), "{st}"); }
        for st in ["click:@Split", "expect:view=session", "key:tab", "drag:@clip:Bass>@lane:Keys|9"] { assert!(!super::looking(st), "{st}"); }
    }
    #[test]
    fn a_failed_undo_check_names_the_song_lines_that_did_not_come_back() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let was = l(&["{", "\"name\": \"Pre\",", "\"about\": null,", "}"]);
        let now = l(&["{", "\"name\": \"Pre\",", "\"about\": \"minus\",", "}"]);
        let d = super::song_diff(&was, &now);
        assert!(d.contains("- \"about\": null,") && d.contains("+ \"about\": \"minus\","), "{d}");
        assert_eq!(super::song_diff(&was, &was), "");
    }

    #[test]
    fn a_key_named_by_its_word_types_its_character() {
        assert_eq!(super::typed_char("minus", false).as_deref(), Some("-"));
        assert_eq!(super::typed_char("minus", true).as_deref(), Some("_"));
        assert_eq!(super::typed_char("a", true).as_deref(), Some("A"));
        assert_eq!(super::typed_char("escape", false), None);
    }


    /// A saved script: its header lines, steps with their line numbers, comments left out.
    #[test]
    fn a_test_script_reads_its_project_size_and_steps() {
        let sc = super::read_script("# a check\nopen: Demo #1\nsize: 800x600\n\ndo:SelectAll  # every clip\nexpect:selected_clips=7\n").unwrap();
        assert_eq!((sc.spec.as_str(), sc.w, sc.h), ("Demo #1", 800.0, 600.0));
        assert_eq!(sc.steps, vec![(5, "do:SelectAll".to_string()), (6, "expect:selected_clips=7".to_string())]);
    }
}

/// A beat in a bar for a step's name: "3", "2.5", "1.25".
fn fmt_beat(b: f64) -> String { let s = format!("{b:.2}"); s.trim_end_matches('0').trim_end_matches('.').to_string() }

/// The letters (and line icons) a frame drew and its solid fills, in window points, for `targets::cut_words`.
/// Letters that can't be seen (a faded-out part, color with no alpha) aren't cut words.
fn glyph_boxes(sc: &gpui::Scene, scale: f32) -> (Vec<crate::targets::Glyph>, Vec<crate::targets::Fill>) {
    let b4 = |b: &gpui::Bounds<gpui::ScaledPixels>| (b.origin.x.0 / scale, b.origin.y.0 / scale, b.size.width.0 / scale, b.size.height.0 / scale);
    let glyphs = sc.monochrome_sprites.iter().map(|g| (g.bounds, g.content_mask.bounds, g.order, g.color.a))
        .chain(sc.subpixel_sprites.iter().map(|g| (g.bounds, g.content_mask.bounds, g.order, g.color.a)))
        .filter(|g| g.3 > 0.05).map(|g| crate::targets::Glyph { b: b4(&g.0), mask: b4(&g.1), order: g.2 }).collect();
    let fills = sc.quads.iter().filter(|q| q.background.as_solid().is_some_and(|c| c.a > 0.95)).filter_map(|q| {
        let v = q.bounds.intersect(&q.content_mask.bounds);
        (v.size.width.0 > 0.0 && v.size.height.0 > 0.0).then(|| crate::targets::Fill { shown: b4(&v), whole: b4(&q.bounds), order: q.order })
    }).collect();
    (glyphs, fills)
}

/// What each `TILE` of a frame shows: a hash of the quads, glyphs, images and underlines drawn there (by the visible
/// part's center), their places and colors; the draw order left out (it moves when anything before it changes).
fn tiles_of(sc: &gpui::Scene, scale: f32) -> std::collections::HashMap<u32, u64> {
    use std::hash::{Hash, Hasher};
    let mut h: std::collections::HashMap<u32, std::collections::hash_map::DefaultHasher> = Default::default();
    let mut put = |b: &gpui::Bounds<gpui::ScaledPixels>, m: &gpui::ContentMask<gpui::ScaledPixels>, what: &dyn Fn(&mut std::collections::hash_map::DefaultHasher)| {
        let v = b.intersect(&m.bounds);
        if v.size.width.0 <= 0.0 || v.size.height.0 <= 0.0 { return; }
        let (cx, cy) = ((v.origin.x.0 + v.size.width.0 / 2.0) / scale, (v.origin.y.0 + v.size.height.0 / 2.0) / scale);
        if cx < 0.0 || cy < 0.0 { return; }
        let key = ((cy / TILE) as u32) << 16 | (cx / TILE) as u32;
        let e = h.entry(key).or_default();
        for f in [v.origin.x.0, v.origin.y.0, v.size.width.0, v.size.height.0] { ((f * 4.0).round() as i64).hash(e); }
        what(e);
    };
    for q in &sc.quads { put(&q.bounds, &q.content_mask, &|e| { format!("{:?}{:?}", q.background, q.border_color).hash(e); }); }
    for g in &sc.monochrome_sprites { put(&g.bounds, &g.content_mask, &|e| { format!("{:?}{:?}", g.tile.tile_id, g.color).hash(e); }); }
    for g in &sc.subpixel_sprites { put(&g.bounds, &g.content_mask, &|e| { format!("{:?}{:?}", g.tile.tile_id, g.color).hash(e); }); }
    for g in &sc.polychrome_sprites { put(&g.bounds, &g.content_mask, &|e| { format!("{:?}{}", g.tile.tile_id, g.opacity).hash(e); }); }
    for u in &sc.underlines { put(&u.bounds, &u.content_mask, &|e| { format!("{:?}", u.color).hash(e); }); }
    h.into_iter().map(|(k, v)| (k, v.finish())).collect()
}

/// A clip's wave flips over a run: its waveform's source frame by frame (true: samples) changing for one or two
/// frames and back. A change that stays (the zoom passing the finest peak, the samples arriving) is not one.
fn wave_flips(from: &[bool]) -> usize {
    let mut runs: Vec<usize> = vec![];
    for (i, &f) in from.iter().enumerate() { if i == 0 || f != from[i - 1] { runs.push(1) } else { *runs.last_mut().unwrap() += 1 } }
    if runs.len() < 3 { return 0; }
    runs[1..runs.len() - 1].iter().filter(|&&n| n <= 2).count()
}

type Boxes = std::collections::HashMap<String, (f32, f32, f32, f32)>;

/// `run:`'s jumps between two frames' boxes (x, y, w, h by name): a size change the motion doesn't make (`sizes_w`,
/// `sizes_h`: it sizes that way on purpose), or a move other than the frame's most common one (what moved moves
/// together: a scroll carries the headers, the Detail View's edge its panel's parts; a thing that moved some other
/// way was pushed).
fn jumped(was: &Boxes, now: &Boxes, sizes_w: bool, sizes_h: bool) -> Vec<String> {
    let step = |a: &(f32, f32, f32, f32), b: &(f32, f32, f32, f32)| ((a.0 - b.0).round() as i32, (a.1 - b.1).round() as i32);
    let mut moves = std::collections::HashMap::<(i32, i32), usize>::new();
    for (k, a) in now { if let Some(b) = was.get(k) { let d = step(a, b); if d != (0, 0) { *moves.entry(d).or_default() += 1; } } }
    // A move counts as the motion's only when several things share it: one thing moving alone was pushed.
    let common = moves.into_iter().filter(|m| m.1 >= 3).max_by_key(|m| (m.1, m.0)).map(|m| m.0);
    let mut out: Vec<String> = now.iter().filter(|&(k, a)| was.get(k).is_some_and(|b| {
        let d = step(a, b);
        (!sizes_w && (a.2 - b.2).abs() > 1.0) || (!sizes_h && (a.3 - b.3).abs() > 1.0) || (d != (0, 0) && Some(d) != common)
    })).map(|(k, _)| k.clone()).collect();
    out.sort();
    out
}

/// Tiles that showed one look, then another, then the first again across `frames`, away from the pointer (its tile
/// and the ones round it): (tile x, tile y, first frame of the other look, the frame it came back).
fn flickered(frames: &[std::collections::HashMap<u32, u64>], pointer: (f32, f32)) -> Vec<(u32, u32, usize, usize)> {
    let (px_, py_) = ((pointer.0 / TILE).floor() as i64, (pointer.1 / TILE).floor() as i64);
    let keys: std::collections::BTreeSet<u32> = frames.iter().flat_map(|f| f.keys().copied()).collect();
    let mut out = vec![];
    for k in keys {
        let (tx, ty) = (k & 0xFFFF, k >> 16);
        if (tx as i64 - px_).abs() <= 1 && (ty as i64 - py_).abs() <= 1 { continue; }
        let seq: Vec<u64> = frames.iter().map(|f| f.get(&k).copied().unwrap_or(0)).collect();
        // A look seen before, left, and back: the earliest such return.
        'find: for j in 1..seq.len() {
            if seq[j] == seq[j - 1] { continue; }
            for kk in j + 1..seq.len() {
                if seq[kk] != seq[kk - 1] && seq[..j].contains(&seq[kk]) && seq[kk] != seq[j] { out.push((tx, ty, j, kk)); break 'find; }
            }
        }
    }
    out
}
