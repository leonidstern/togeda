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
use super::*;
use gpui::{AnyWindowHandle, HeadlessAppContext, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
use image::RgbaImage;

/// The editor on a project, drawn offscreen.
pub struct Shooter {
    cx: HeadlessAppContext,
    win: AnyWindowHandle,
}

impl Shooter {
    /// Opens `spec` (a project folder, a .togeda or `synthetic:TxC`) in a window of `w`x`h` points (shots are 2x).
    pub fn open(spec: &str, w: f32, h: f32) -> anyhow::Result<Self> { Self::open_as(spec, w, h, "gpui") }

    /// `open` with the window's person named `user` (whose edits, protections and comments these are).
    pub fn open_as(spec: &str, w: f32, h: f32, user: &str) -> anyhow::Result<Self> {
        let (data, opened, _, _) = load(spec, None)?;
        let doc = match &opened {
            Some(o) => Some(Doc::new(EditDoc::open(&o.path, user)?, user.into())),
            None => None,
        };
        let shared = Arc::new(Shared::default());
        *shared.status.lock().unwrap() = "No app: not connected".into();
        let data = Arc::new(data);
        let spec = spec.to_string();
        let text = gpui_platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(text, Arc::new(kit::icon::Assets), gpui_platform::current_headless_renderer);
        let win = cx.open_window(size(px(w), px(h)), move |window, cx| {
            kit::init(cx);
            crate::info::Info::init(cx);
            commands::init(cx);
            proj_shell::make_project(proj_shell::ProjectIn { spec, data, doc, shared, bench: false, seconds: None, autoplay: false }, window, cx)
        })?;
        cx.run_until_parked();
        Ok(Self { cx, win: win.into() })
    }

    /// Keystrokes as GPUI writes them, space-separated: "cmd-e", "tab", "cmd-shift-z".
    pub fn keys(&mut self, keys: &str) -> anyhow::Result<()> {
        let os = self.cx.update(|cx| cx.platform_info().os);
        for k in keys.split(' ').filter(|k| !k.is_empty()) {
            let ks = Keystroke::parse_with_os(k, os).map_err(|e| anyhow::anyhow!("key {k}: {e}"))?;
            self.cx.update_window(self.win, |_, window, cx| { window.dispatch_keystroke(ks, cx); })?;
            self.cx.run_until_parked();
        }
        Ok(())
    }

    /// A command by its name in commands.rs (`ShowDetailView`, or `togeda::ShowDetailView`).
    pub fn command(&mut self, name: &str) -> anyhow::Result<()> {
        let full = if name.contains("::") { name.to_string() } else { format!("togeda::{name}") };
        let action = self.cx.update(|cx| cx.build_action(&full, None)).map_err(|e| anyhow::anyhow!("command {name}: {e}"))?;
        self.cx.update_window(self.win, |_, window, cx| window.dispatch_action(action, cx))?;
        self.cx.run_until_parked();
        Ok(())
    }

    fn input(&mut self, e: PlatformInput) -> anyhow::Result<()> {
        self.cx.update_window(self.win, |_, window, cx| { window.dispatch_event(e, cx); })?;
        self.cx.run_until_parked();
        Ok(())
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
            self.cx.run_until_parked();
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
        self.cx.run_until_parked();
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

    /// Others in the room as the relay would hand them over (a fake peer for tests and shots).
    pub fn people(&mut self, people: Vec<crate::presence::Person>) -> anyhow::Result<()> {
        self.cx.update_window(self.win, |root, _, cx| {
            if let Ok(shell) = root.downcast::<Shell>() {
                let t = shell.read(cx).timeline();
                t.update(cx, |t, cx| t.set_people(people, cx));
            }
        })?;
        self.cx.run_until_parked();
        Ok(())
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
        let (k, v) = step.split_once(':').ok_or_else(|| anyhow::anyhow!("step {step}: write kind:value"))?;
        let xy = || -> anyhow::Result<(f32, f32)> {
            let (x, y) = v.split_once(',').ok_or_else(|| anyhow::anyhow!("step {step}: write x,y"))?;
            Ok((x.trim().parse()?, y.trim().parse()?))
        };
        match k {
            "key" => self.keys(v)?,
            "do" => self.command(v)?,
            "click" => { let (x, y) = xy()?; self.click(x, y, false)? }
            "right" => { let (x, y) = xy()?; self.click(x, y, true)? }
            "move" => { let (x, y) = xy()?; self.hover(x, y)? }
            // Clicks with keys held: `shift:x,y`, `cmd:x,y`, `alt:x,y`; `dbl:x,y` a double-click.
            "shift" | "cmd" | "alt" | "dbl" => {
                let (x, y) = xy()?;
                let m = Modifiers { shift: k == "shift", platform: k == "cmd", alt: k == "alt", ..Default::default() };
                self.press(x, y, MouseButton::Left, m, if k == "dbl" { 2 } else { 1 })?
            }
            // `drag:x1,y1,x2,y2` (`hold:…` stops before letting go).
            "drag" | "hold" => {
                let n: Vec<f32> = v.split(',').map(|p| p.trim().parse()).collect::<Result<_, _>>()?;
                anyhow::ensure!(n.len() == 4, "step {step}: write x1,y1,x2,y2");
                self.drag((n[0], n[1]), (n[2], n[3]), Modifiers::default(), k == "drag")?
            }
            "type" => self.type_text(v)?,
            "settle" => self.settle(v.parse()?),
            "wait" => self.wait(v.parse()?),
            // A downloaded update waiting for Restart (`update:ready`): the update bar shows.
            "update" => { self.cx.update(|cx| { cx.set_global(super::shell::UpdateReady); cx.refresh_windows(); }); self.cx.run_until_parked(); }
            "shot" => { self.save(&out.join(format!("{v}.png")))?; return Ok(true); }
            _ => anyhow::bail!("step {step}: kinds are key, do, click, right, shift, cmd, alt, dbl, drag, hold, move, type, wait, settle, update, shot"),
        }
        Ok(false)
    }
}

/// The `shots` binary.
pub fn shots() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut spec, mut out, mut bench, mut w, mut h) = (None::<String>, PathBuf::from("shots"), 0usize, 1440.0f32, 900.0f32);
    let mut steps = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = it.next().map(PathBuf::from).unwrap_or(out),
            "--bench" => bench = it.next().and_then(|s| s.parse().ok()).unwrap_or(10),
            "--size" => {
                if let Some((a, b)) = it.next().and_then(|s| s.split_once('x')) { w = a.parse()?; h = b.parse()?; }
            }
            "-h" | "--help" => {
                println!("shots <project | file.togeda | synthetic:TxC> [--size 1440x900] [--out DIR] [--bench N] [key:cmd-e] [do:Command] [click:x,y] [right:x,y] [move:x,y] [wait:ms] [shot:name]");
                return Ok(());
            }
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
    }

    /// A fake peer's pointer, selected clip, selected time and drag, drawn in their color (`TOGEDA_SHOTS_OUT` keeps
    /// the picture).
    #[test]
    fn a_peer_shows_on_the_timeline() {
        use crate::presence::{Drag, Person};
        let dir = std::env::temp_dir().join("togeda-shots-people");
        let _ = std::fs::remove_dir_all(&dir);
        let file = crate::fixture::make_project(&dir, "People").unwrap().togeda;
        let song = crate::edit::EditDoc::open(&file, "t").unwrap().song();
        let tracks: Vec<String> = song.tracks.iter().filter(|t| !t.group && !t.vca).map(|t| t.id.clone()).collect();
        let clip = song.clips.iter().find(|c| c.lane.is_none() && c.span.t == tracks[0]).unwrap();
        let mut s = super::Shooter::open(&file.to_string_lossy(), 1440.0, 900.0).unwrap();
        let before = s.shot().unwrap();
        let ben = Person {
            key: "2".into(), user: "Ben".into(), color: 1, play: None, view: None, sel: vec![clip.id.clone()], session: false,
            cursor: Some((6.0, tracks[1].clone())), range: Some((8.0, 12.0, vec![tracks[1].clone(), tracks[2].clone()])),
            drag: Some(Drag { target: clip.id.clone(), track: tracks[2].clone(), s: 2.0, o: 0.0, n: 0.0, end: Some(5.0) }),
            track: None, slot: None,
        };
        let anna = Person { key: "3".into(), user: "Anna".into(), color: 4, cursor: Some((14.0, tracks[0].clone())), sel: vec![], range: None, drag: None, ..ben.clone() };
        s.people(vec![ben, anna]).unwrap();
        let after = s.shot().unwrap();
        assert_ne!(before.as_raw(), after.as_raw(), "the peers draw");
        if let Ok(out) = std::env::var("TOGEDA_SHOTS_OUT") { after.save(std::path::Path::new(&out).join("presence-timeline.png")).unwrap(); }
    }
}
