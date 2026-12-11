//! The user guide's pictures (docs/guide/images), shot from the native editor with no screen (`Shooter`): the old
//! web/scripts/guide-shots.mjs and the e2e scripts' shots, moved here when the web editor went (Leo 2026-12-02).
//!   cargo build --release -p gpui-timeline --bin guide-shots --features shots
//!   target/release/guide-shots [--out docs/guide/images] [--only arrangement,inserts] [--full] [--list]
//! Each picture is a fresh copy of "Night Drive" (the Demo Song with plug-ins on its tracks, as the old script made
//! it), set up by its own edits, opened in a 1440x860 window (2x), driven by `Shooter` steps (keys, commands, clicks,
//! drags, typing) and cropped. A crop keeps the picture's size when the guide already has it (its width and height
//! in pixels), so a page's layout stays; `at` is the crop's top-left corner in points. `--full` saves whole windows
//! (to find a crop), `--list` names the pictures and what they show.
use super::*;
use super::shots::Shooter;
use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[path = "lab_parts.rs"]
mod lab_parts;
pub use lab_parts::{PartPage, lab_parts};
use lab_parts::{claude_look, edit_look, eq_setup, look_list, mine_setup, comp_setup, pick_drums, synth_setup, synth_search};
use editor_core::demo;
use image::{codecs::png, ImageEncoder, RgbaImage};
use project::edit::NewFx;
use project::{PeakLevel, Peaks};
use serde_json::json;

/// One picture of the guide.
struct Shot {
    name: &'static str,
    /// What it shows (`--list`).
    what: &'static str,
    /// The window in points.
    size: (f32, f32),
    /// The crop's top-left corner in points; None: the whole window.
    at: Option<(f32, f32)>,
    /// The crop's size in pixels when the guide has no picture by this name yet.
    crop: (u32, u32),
    /// Edits to the project before it opens.
    setup: fn(&mut Prep) -> Result<()>,
    /// Work on the open window before the steps (others in the room, as the relay would hand them over).
    live: fn(&mut Shooter, &Ids) -> Result<()>,
    /// `Shooter` steps (src/app/shots.rs), then the picture is taken.
    steps: &'static [&'static str],
    /// Work on the window after the steps (what no key or click reaches with no Togeda app).
    after: fn(&mut Shooter, &Ids) -> Result<()>,
    /// The message at the bottom stays in the picture.
    toast: bool,
}
impl Shot {
    #[allow(dead_code)]
    fn toast(mut self) -> Self { self.toast = true; self }
    #[allow(dead_code)]
    fn size(mut self, w: f32, h: f32) -> Self { self.size = (w, h); self }
    /// The crop's size in pixels, for a picture the native editor draws at another size than the old one.
    fn crop(mut self, w: u32, h: u32) -> Self { self.crop = (w, h); self }
    fn setup(mut self, f: fn(&mut Prep) -> Result<()>) -> Self { self.setup = f; self }
    fn after(mut self, f: fn(&mut Shooter, &Ids) -> Result<()>) -> Self { self.after = f; self }
    fn live(mut self, f: fn(&mut Shooter, &Ids) -> Result<()>) -> Self { self.live = f; self }
}
/// A picture of the whole window (`at` None) or of a part of it.
fn shot(name: &'static str, what: &'static str, at: Option<(f32, f32)>, steps: &'static [&'static str]) -> Shot {
    Shot { name, what, size: W, at, crop: (0, 0), setup: none, live: |_, _| Ok(()), steps, after: |_, _| Ok(()), toast: false }
}

const W: (f32, f32) = (1440.0, 860.0);

/// The project a shot opens, being set up: edits go in as `anna` (the window's person) unless `as_user` says.
pub(crate) struct Prep {
    file: PathBuf,
}
impl Prep {
    /// Opens the project as `user`, runs `f` and saves it.
    fn edit(&mut self, user: &str, f: impl FnOnce(&mut EditDoc, &Ids)) -> Result<()> {
        let mut d = EditDoc::open_with(&self.file, user, project::edit::Env::real())?;
        let ids = Ids::of(&d);
        f(&mut d, &ids);
        d.save()
    }
}

/// Track and clip ids by name.
struct Ids {
    tracks: Vec<(String, String)>,
    clips: Vec<(String, String, String)>,
    main: Option<String>,
}
impl Ids {
    fn of(d: &EditDoc) -> Ids {
        let s = d.song();
        let tracks = s.tracks.iter().chain(s.returns.iter()).map(|t| (t.name.clone(), t.id.clone())).collect();
        let clips = s.clips.iter().filter(|c| c.lane.is_none()).map(|c| (c.span.t.clone(), c.name.clone(), c.id.clone())).collect();
        Ids { tracks, clips, main: s.main.as_ref().map(|m| m.id.clone()).or_else(|| s.master_id.clone()) }
    }
    fn track(&self, name: &str) -> String { self.tracks.iter().find(|t| t.0 == name).map(|t| t.1.clone()).unwrap_or_default() }
    /// The first clip on a track (not in a take lane).
    fn clip(&self, track: &str) -> String {
        let t = self.track(track);
        self.clips.iter().find(|c| c.0 == t).map(|c| c.2.clone()).unwrap_or_default()
    }
}

const PPQ: f64 = 960.0;
const BAR: f64 = PPQ * 4.0;
fn bar(n: f64) -> f64 { (n - 1.0) * BAR }

fn fx(key: &str, name: &str, vendor: &str) -> NewFx {
    NewFx { key: key.into(), plugin: format!("guide.{key}"), name: name.into(), vendor: vendor.into(), format: "VST3".into(), inst: false }
}

/// Night Drive: the Demo Song with plug-ins on the tracks and Main (the old script's), CLA-76 bypassed.
fn night_drive(root: &Path) -> Result<(PathBuf, HashMap<String, Peaks>)> {
    let file = editor_core::projects::create(root, Some("Night Drive"))?;
    let dir = file.parent().unwrap().to_path_buf();
    let mut d = EditDoc::open_with(&file, "anna", project::edit::Env::real())?;
    let bpm = if d.song().bpm > 0.0 { d.song().bpm } else { 120.0 };
    let sounds = demo::write_stems(&dir.join("Audio Files"), bpm)?;
    demo::write(&mut d.ed, &sounds, "Anna"); // the takes say who recorded them ("Take 2 · Anna")
    let ids = Ids::of(&d);
    let add = |d: &mut EditDoc, t: &str, list: &[(&str, &str)]| {
        let id = if t == "Main" { ids.main.clone().unwrap_or_default() } else { ids.track(t) };
        for (i, (n, v)) in list.iter().enumerate() { d.ed.add_fx(&id, &fx(&format!("{}x{i}", t.to_lowercase()), n, v), true); }
    };
    add(&mut d, "Drums", &[("Pro-Q 4", "FabFilter"), ("Decapitator", "Soundtoys")]);
    add(&mut d, "Bass", &[("Pro-Q 4", "FabFilter"), ("CLA-76", "Waves")]);
    add(&mut d, "Keys", &[("ValhallaRoom", "Valhalla DSP")]);
    add(&mut d, "Vocals", &[("Pro-Q 4", "FabFilter"), ("CLA-2A", "Waves"), ("EchoBoy", "Soundtoys"), ("ValhallaRoom", "Valhalla DSP")]);
    add(&mut d, "Main", &[("Ozone 11 Maximizer", "iZotope")]);
    d.ed.set_fx_bypass(&ids.track("Bass"), "bassx1", true);
    d.save()?;
    // The waveforms the Togeda app would hand the window, made from the same stems.
    let mut peaks = HashMap::new();
    for (s, (hash, _)) in demo::stems().iter().zip(&sounds) {
        peaks.insert(hash.clone(), peaks_of(&demo::synthesize(s.kind, bpm, s.bars, s.seed)));
    }
    Ok((file, peaks))
}

/// Mono peaks at a few zooms, coarse to fine (peaks-v1's levels).
fn peaks_of(pcm: &[f32]) -> Peaks {
    let levels = [65536u32, 16384, 4096, 1024, 256, 64]
        .iter()
        .map(|&fpp| {
            let data: Vec<(i8, i8)> = pcm
                .chunks(fpp as usize)
                .map(|c| {
                    let (lo, hi) = c.iter().fold((0f32, 0f32), |(a, b), &x| (a.min(x), b.max(x)));
                    ((lo.clamp(-1.0, 1.0) * 127.0) as i8, (hi.clamp(-1.0, 1.0) * 127.0) as i8)
                })
                .collect();
            PeakLevel { frames_per_peak: fpp, count: data.len() as u32, data }
        })
        .collect();
    Peaks { rate: demo::RATE as u32, channels: 1, frames: pcm.len() as u64, levels }
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let p = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy_dir(&e.path(), &p)? } else { std::fs::copy(e.path(), p)?; }
    }
    Ok(())
}

/// The PNG, small (best compression, adaptive filters).
fn save_png(img: &RgbaImage, path: &Path) -> Result<()> {
    let f = std::io::BufWriter::new(std::fs::File::create(path)?);
    png::PngEncoder::new_with_quality(f, png::CompressionType::Best, png::FilterType::Adaptive)
        .write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8)?;
    Ok(())
}

/// A PNG's width and height from its header.
fn png_size(path: &Path) -> Option<(u32, u32)> {
    let b = std::fs::read(path).ok()?;
    if b.len() < 24 || &b[1..4] != b"PNG" { return None; }
    Some((u32::from_be_bytes(b[16..20].try_into().ok()?), u32::from_be_bytes(b[20..24].try_into().ok()?)))
}

/// A home of its own (no person's settings, panels or recent projects in the pictures) and Night Drive made once:
/// each picture opens a fresh copy of it. The folder goes when this is dropped.
pub(crate) struct Work {
    work: PathBuf,
    base: PathBuf,
    peaks: HashMap<String, Peaks>,
}
impl Work {
    pub(crate) fn new(tag: &str) -> Result<Work> {
        let work = std::env::temp_dir().join(format!("togeda-{tag}-shots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(work.join("home"))?;
        // SAFETY: before any other thread starts (the editor and its readers start later).
        unsafe {
            std::env::set_var("HOME", work.join("home"));
            // The picture shots' frames (no AVFoundation here): 40 s of 1080p at 23.976.
            if std::env::var_os("TOGEDA_FAKE_PICTURE").is_none() { std::env::set_var("TOGEDA_FAKE_PICTURE", "1920x1080@23.976x959"); }
            std::env::set_var("XDG_DATA_HOME", work.join("home/.local/share"));
            std::env::set_var("XDG_CONFIG_HOME", work.join("home/.config"));
        }
        let (base, peaks) = night_drive(&work.join("base"))?;
        Ok(Work { work, base, peaks })
    }

    /// One picture's whole window, and what the window says (`Shooter::state`).
    fn take(&self, s: &Shot) -> Result<(RgbaImage, Vec<(&'static str, String)>)> {
        let work = &self.work;
        // What the last picture's window kept (the browser hidden, a panel open) doesn't carry over.
        let _ = std::fs::remove_dir_all(work.join("home"));
        std::fs::create_dir_all(work.join("home"))?;
        let dir = work.join("shots").join(s.name).join("Night Drive");
        let _ = std::fs::remove_dir_all(&dir);
        copy_dir(self.base.parent().unwrap(), &dir)?;
        let file = dir.join(self.base.file_name().unwrap());
        (s.setup)(&mut Prep { file: file.clone() })?;
        let mut sh = Shooter::open_as(&file.to_string_lossy(), s.size.0, s.size.1, "anna")?;
        let got: Vec<(String, Option<Peaks>)> = self.peaks.iter().map(|(h, p)| (h.clone(), Some(p.clone()))).collect();
        sh.with_timeline(move |t, cx| t.took_files(got, cx))?;
        sh.settle(50);
        let ids = Ids::of(&EditDoc::open_with(&file, "anna", project::edit::Env::real())?);
        (s.live)(&mut sh, &ids)?;
        for st in s.steps { sh.step(st, work)?; }
        (s.after)(&mut sh, &ids)?;
        sh.settle(50);
        // A message at the bottom (the saves' "Edit") isn't part of what a picture shows unless it asks for one.
        if !s.toast { sh.with_timeline(|t, cx| { t.tb.toast = None; t.tb.toast_next.clear(); cx.notify(); })?; }
        let img = sh.shot()?;
        let said = sh.state()?;
        Ok((img, said))
    }
}
impl Drop for Work {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.work); }
}

fn none(_: &mut Prep) -> Result<()> { Ok(()) }

/// The guide's pictures are drawn in Graphite · Bold, a dark start that sits on togeda.app/docs's dark pages (Leo
/// 2026-12-11, "do recs" on the dark guide pictures); the app itself ships Paper only.
const GUIDE_THEME: &str = "dark-bold";

/// Puts the theme `key` in use: a shipped theme as it is, a start from tokens.json `theme-starts` as the live theme
/// through a file of this run's own (kit::theme_live), the way Settings' Custom draws one.
fn use_theme(key: &str) -> Result<()> {
    let shipped = crate::kit::theme::THEMES.iter().any(|t| t.key == key);
    match crate::kit::theme_derive::seeds_of(key).filter(|_| !shipped) {
        Some(seeds) => {
            let file = std::env::temp_dir().join(format!("togeda-guide-start-{}.json", std::process::id()));
            let mut m = seeds.clone();
            m.insert("key".into(), crate::kit::theme_live::KEY.into());
            std::fs::write(&file, serde_json::to_string(&serde_json::Value::Object(m))?)?;
            // SAFETY: set before any window opens; nothing else reads the environment meanwhile.
            unsafe { std::env::set_var("TOGEDA_LIVE_THEME", &file) };
            crate::kit::theme_live::reload().map_err(anyhow::Error::msg)?;
            crate::kit::theme::set_theme(crate::kit::theme_live::KEY);
        }
        None => crate::kit::theme::set_theme(key),
    }
    Ok(())
}

/// The `guide-shots` binary.
pub fn guide_shots() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut out, mut only, mut full, mut list, mut lab, mut roll) = (PathBuf::from("docs/guide/images"), None::<Vec<String>>, false, false, false, false);
    use_theme(&std::env::var("TOGEDA_THEME").unwrap_or_else(|_| GUIDE_THEME.into()))?;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = it.next().map(PathBuf::from).unwrap_or(out),
            // Pictures in a theme (design/tokens.json `themes`, or a `theme-starts` key).
            "--theme" => use_theme(it.next().map_or("", String::as_str))?,
            "--only" => only = it.next().map(|s| s.split(',').map(str::to_string).collect()),
            "--full" => full = true,
            "--list" => list = true,
            // The browser's states for a labit page, not the guide's pictures.
            "--lab" => lab = true,
            // The piano roll's, Clip View's and headers' states for a labit page.
            "--lab-roll" => roll = true,
            _ => {
                println!("guide-shots [--out docs/guide/images] [--only name,name] [--full] [--list]");
                return Ok(());
            }
        }
    }
    let shots = if roll { roll_shots() } else if lab { lab_shots() } else { shots() };
    if list {
        for s in &shots { println!("{}.png  {}", s.name, s.what); }
        println!("togeda-settings.png  Togeda Settings on its Plug-ins tab (its own window)");
        println!("togeda-settings-general.png  Togeda Settings on its General tab: Zoom, Agent, the version");
        println!("togeda-settings-theme.png  Togeda Settings on its Theme tab, Custom picked");
        return Ok(());
    }
    let w = Work::new("guide")?;
    std::fs::create_dir_all(&out)?;
    let mut done = 0;
    for s in shots.iter().filter(|s| only.as_ref().is_none_or(|o| o.iter().any(|n| n == s.name))) {
        let t0 = Instant::now();
        let (img, _) = w.take(s)?;
        let path = out.join(format!("{}.png", s.name));
        let img = match (s.at, full) {
            (Some((x, y)), false) => {
                // The size of the picture there, else of the guide's own (an empty --out, as the Mac run's).
                let guide = Path::new("docs/guide/images").join(format!("{}.png", s.name));
                let (w, h) = png_size(&path).or_else(|| png_size(&guide)).filter(|_| s.crop.0 == 0).unwrap_or(s.crop);
                let (x, y) = ((x * 2.0) as u32, (y * 2.0) as u32);
                let (w, h) = (w.min(img.width().saturating_sub(x)), h.min(img.height().saturating_sub(y)));
                image::imageops::crop_imm(&img, x, y, w, h).to_image()
            }
            _ => img,
        };
        save_png(&img, &path)?;
        done += 1;
        println!("{}.png {}x{} {} ms", s.name, img.width(), img.height(), t0.elapsed().as_millis());
    }
    if !lab && only.as_ref().is_none_or(|o| o.iter().any(|n| n == "togeda-settings")) {
        settings_picture(&out)?;
        done += 1;
    }
    drop(w);
    println!("{done} pictures in {}", out.display());
    Ok(())
}

/// Togeda › Settings… on its Plug-ins tab: its own 460x400 window, drawn with no app from `mac_status`.
fn settings_picture(out: &Path) -> Result<()> {
    use crate::panels::app_settings::{AppSettings, Tab};
    let t0 = Instant::now();
    let mut status = mac_status();
    status.settings = Some(editor_core::audio::PluginSettings { formats: vec!["AU".into(), "VST3".into(), "CLAP".into()], hidden: vec![], in_front: true });
    let text = gpui_platform::current_platform(true).text_system();
    let mut cx = gpui::HeadlessAppContext::with_platform(text, std::sync::Arc::new(crate::kit::icon::Assets), gpui_platform::current_headless_renderer);
    let win = cx.open_window(gpui::size(gpui::px(460.), gpui::px(400.)), move |_, cx| { // ds-ok: the Settings window's size (shell.rs)
        crate::kit::init(cx);
        cx.new(|cx| AppSettings::picture(status, Tab::Plugins, cx))
    })?;
    cx.run_until_parked();
    let any: gpui::AnyWindowHandle = win.into();
    cx.update_window(any, |_, window, cx| { window.refresh(); window.draw(cx).clear(cx); })?;
    let img = cx.capture_screenshot(any)?;
    save_png(&img, &out.join("togeda-settings.png"))?;
    println!("togeda-settings.png {}x{} {} ms", img.width(), img.height(), t0.elapsed().as_millis());
    settings_general_picture(out)?;
    settings_theme_picture(out)
}

/// Togeda › Settings… on its General tab: Zoom, Agent (who the Chat asks) and the version.
fn settings_general_picture(out: &Path) -> Result<()> {
    use crate::panels::app_settings::{AppSettings, Tab};
    let t0 = Instant::now();
    let text = gpui_platform::current_platform(true).text_system();
    let mut cx = gpui::HeadlessAppContext::with_platform(text, std::sync::Arc::new(crate::kit::icon::Assets), gpui_platform::current_headless_renderer);
    let win = cx.open_window(gpui::size(gpui::px(460.), gpui::px(400.)), move |_, cx| { // ds-ok: the Settings window's size (shell.rs)
        crate::kit::init(cx);
        cx.new(|cx| AppSettings::picture(mac_status(), Tab::General, cx))
    })?;
    cx.run_until_parked();
    let any: gpui::AnyWindowHandle = win.into();
    cx.update_window(any, |_, window, cx| { window.refresh(); window.draw(cx).clear(cx); })?;
    let img = cx.capture_screenshot(any)?;
    save_png(&img, &out.join("togeda-settings-general.png"))?;
    println!("togeda-settings-general.png {}x{} {} ms", img.width(), img.height(), t0.elapsed().as_millis());
    Ok(())
}

/// Togeda › Settings… on its Theme tab with Custom picked (a custom theme from Paper, in a file of the picture's own).
fn settings_theme_picture(out: &Path) -> Result<()> {
    use crate::panels::app_settings::{AppSettings, Tab};
    let t0 = Instant::now();
    let file = std::env::temp_dir().join(format!("togeda-guide-theme-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    // SAFETY: guide-shots draws one picture at a time; nothing else reads the environment meanwhile.
    unsafe { std::env::set_var("TOGEDA_LIVE_THEME", &file) };
    let was = crate::kit::theme::theme_key();
    crate::kit::theme::set_theme("paper");
    let text = gpui_platform::current_platform(true).text_system();
    let mut cx = gpui::HeadlessAppContext::with_platform(text, std::sync::Arc::new(crate::kit::icon::Assets), gpui_platform::current_headless_renderer);
    let win = cx.open_window(gpui::size(gpui::px(460.), gpui::px(400.)), move |_, cx| { // ds-ok: the Settings window's size (shell.rs)
        crate::kit::init(cx);
        cx.new(|cx| { let mut s = AppSettings::picture(mac_status(), Tab::Theme, cx); s.use_custom(cx); s })
    })?;
    cx.run_until_parked();
    let any: gpui::AnyWindowHandle = win.into();
    cx.update_window(any, |_, window, cx| { window.refresh(); window.draw(cx).clear(cx); })?;
    let img = cx.capture_screenshot(any)?;
    save_png(&img, &out.join("togeda-settings-theme.png"))?;
    println!("togeda-settings-theme.png {}x{} {} ms", img.width(), img.height(), t0.elapsed().as_millis());
    crate::kit::theme::set_theme(was);
    let _ = std::fs::remove_file(&file);
    Ok(())
}

/// The status a Mac's output, an interface and two controllers answer (the pictures have no Togeda app): 48 kHz,
/// 256 samples, no dropouts.
fn mac_status() -> editor_core::audio::AudioStatus {
    use applink::msg::MidiPort;
    use applink::msg::{HwDevice, OutDevice};
    use editor_core::audio::Hardware;
    let port = |name: &str, on: bool| MidiPort { name: name.into(), on, open: on, error: None };
    let uad = HwDevice { id: "uad".into(), name: "Apollo Twin".into(), ins: 10, outs: 6, buffer: Some(256) };
    editor_core::audio::AudioStatus {
        out: Some(applink::msg::NativeOutInfo { buffer: 256, min: 32, max: 4096, rate: 48000.0, device_ms: 1.4, device: "Mac Studio Speakers".into(),
            can_exclusive: None, exclusive: None, note: None, uid: "spk".into(), picked: String::new(), channels: 2, cue_pair: 0, wireless: false, systems: vec![], system: String::new(),
            devices: vec![OutDevice { uid: "spk".into(), name: "Mac Studio Speakers".into() }, OutDevice { uid: "uad".into(), name: "Apollo Twin".into() }] }),
        plugins: 214,
        hardware: Some(Hardware { devices: vec![uad.clone()], picked: "uad".into(), open: true, device: Some(uad), round_trip: Some(298.0), measured: true, ..Default::default() }),
        midi_ins: vec![port("Launchkey Mini MK3", true), port("X-Touch One", true)],
        midi_outs: vec![port("X-Touch One", true)],
        ..Default::default()
    }
}
/// The Audio menu on a tab.
fn audio_tab(sh: &mut Shooter, tab: crate::panels::audio::Tab) -> Result<()> {
    sh.command("ShowAudio")?;
    sh.with_audio_menu(|m, cx| { m.show_status(mac_status(), cx); m.set_tab(tab, cx); })?;
    Ok(())
}
fn audio_out(sh: &mut Shooter, _: &Ids) -> Result<()> { audio_tab(sh, crate::panels::audio::Tab::Output) }
/// Cue Out (Leo 2026-12-04, G1 + G3 of the cue options): the Apollo Twin picked (6 outputs), Cue Out on 3/4 and
/// Preview to Cue ticked.
fn audio_cue(sh: &mut Shooter, _: &Ids) -> Result<()> {
    editor_core::audio::save_cue_pair(1);
    editor_core::audio::save_preview_to_cue(true);
    editor_core::audio::save_click_to_cue(false);
    let mut st = mac_status();
    if let Some(o) = st.out.as_mut() { o.device = "Apollo Twin".into(); o.uid = "uad".into(); o.picked = "uad".into(); o.channels = 6; o.cue_pair = 1; o.device_ms = 2.1; }
    sh.command("ShowAudio")?;
    sh.with_audio_menu(move |m, cx| { m.show_status(st, cx); m.set_tab(crate::panels::audio::Tab::Output, cx); })?;
    Ok(())
}
/// Cue mode in the mixer (G1): the Solo/Cue switch on cue, the Vocals cued, the Cue volume at -6 dB.
fn cue_on(sh: &mut Shooter, ids: &Ids) -> Result<()> {
    let v = ids.track("Vocals");
    sh.with_timeline(move |t, cx| t.mix.update(cx, |m, cx| { m.set_cue_mode(true, cx); m.cue.insert(v); m.cue_db = -6.0; cx.notify(); }))?;
    Ok(())
}
fn audio_in(sh: &mut Shooter, _: &Ids) -> Result<()> { audio_tab(sh, crate::panels::audio::Tab::Input) }
/// The MIDI menu, two controllers connected.
fn midi_menu(sh: &mut Shooter) -> Result<()> {
    sh.with_timeline(move |t, cx| { t.midimap.shown_status = Some(mac_status()); t.midi_menu_show(cx); })?;
    Ok(())
}
fn midi_controllers(sh: &mut Shooter, _: &Ids) -> Result<()> {
    midi_menu(sh)?;
    sh.with_timeline(|t, _| t.midimap.lit = vec!["Launchkey Mini MK3".into()])?;  // a key just played: its dot lights
    Ok(())
}
/// MIDI Map Mode (Cmd+M) with four mappings: Play on a pad, Main's and the Bass's volume on faders, the Drums' pan on
/// a knob, and the Keys' volume picked, waiting for a controller. Shown only, never saved to this Mac's mappings.
fn midi_map(sh: &mut Shooter, ids: &Ids) -> Result<()> {
    use editor_core::midimap::{Kind, KnobMode, Mapping, Src, Takeover};
    let id = |n: &str| ids.tracks.iter().find(|t| t.0 == n).map(|t| t.1.clone()).unwrap_or_default();
    let (drums, bass, keys) = (id("Drums"), id("Bass"), id("Keys"));
    sh.with_timeline(move |t, cx| {
        t.midimap.shown_status = Some(mac_status());
        let m = |i: &str, port: &str, kind, n, target: String| Mapping { id: i.into(), src: Src { port: port.into(), kind, ch: 0, n, hi: false }, target, min: 0.0, max: 1.0, takeover: Takeover::Pickup, knob: KnobMode::Auto };
        t.midi_map_shown(vec![
            m("a", "Launchkey Mini MK3", Kind::Note, 36, "play".into()),
            m("b", "X-Touch One", Kind::Cc, 7, "vol:master".into()),
            m("c", "Launchkey Mini MK3", Kind::Cc, 21, format!("pan:{drums}")),
            Mapping { max: 0.8, ..m("d", "Launchkey Mini MK3", Kind::Cc, 22, format!("vol:{bass}")) },
        ], "c", &format!("vol:{keys}"), cx);
    })?;
    Ok(())
}

/// A Mac's plug-ins in the browser, for the browser's pictures.
fn some_plugins(sh: &mut Shooter) -> Result<()> {
    let pd = |id: &str, format: &str, name: &str, vendor: &str, category: &str, tags: &str| applink::msg::PluginDesc {
        id: id.into(), format: format.into(), name: name.into(), vendor: vendor.into(), version: "1".into(),
        category: category.into(), tags: Some(tags.into()),
    };
    let list = vec![
        pd("vst3:proq4", "VST3", "Pro-Q 4", "FabFilter", "Effect", "Fx|EQ"),
        pd("au:proq4", "AU", "Pro-Q 4", "FabFilter", "Effect", "Fx|EQ"),
        pd("vst3:proc2", "VST3", "Pro-C 2", "FabFilter", "Effect", "Fx|Dynamics"),
        pd("vst3:prol2", "VST3", "Pro-L 2", "FabFilter", "Effect", "Fx|Dynamics"),
        pd("vst3:vvv", "VST3", "ValhallaVintageVerb", "Valhalla DSP", "Effect", "Fx|Reverb"),
        pd("vst3:vdelay", "VST3", "ValhallaDelay", "Valhalla DSP", "Effect", "Fx|Delay"),
        pd("au:aufilter", "AU", "AUFilter", "Apple", "Effect", ""),
        pd("au:aureverb", "AU", "AUMatrixReverb", "Apple", "Effect", ""),
        pd("vst3:diva", "VST3", "Diva", "u-he", "Instrument", "Instrument|Synth"),
        pd("vst3:pianoteq", "VST3", "Pianoteq 8", "Modartt", "Instrument", "Instrument|Piano"),
        pd("vst3:decap", "VST3", "Decapitator", "Soundtoys", "Effect", "Fx|Distortion"),
        pd("vst3:echoboy", "VST3", "EchoBoy", "Soundtoys", "Effect", "Fx|Delay"),
        pd("vst3:ozone", "VST3", "Ozone 11 Maximizer", "iZotope", "Effect", "Fx|Mastering"),
        pd("vst3:neutron", "VST3", "Neutron 4", "iZotope", "Effect", "Fx|EQ"),
        pd("au:cla76", "AU", "CLA-76", "Waves", "Effect", "Fx|Dynamics"),
        pd("au:cla2a", "AU", "CLA-2A", "Waves", "Effect", "Fx|Dynamics"),
        pd("au:omnisphere", "AU", "Omnisphere", "Spectrasonics", "Instrument", "Instrument|Synth"),
        pd("au:keyscape", "AU", "Keyscape", "Spectrasonics", "Instrument", "Instrument|Piano"),
        pd("au:aulowpass", "AU", "AULowpass", "Apple", "Effect", ""),
        pd("vst3:hg2", "VST3", "Black Box Analog Design HG-2", "Plugin Alliance", "Effect", "Fx|Saturation"),
    ];
    sh.with_browser(|b, cx| {
        b.library().update(cx, |l, cx| { l.plugins = list; l.app = true; cx.notify(); });
        b.set_section(crate::panels::browser::Section::Plugins, cx);
    })
}
fn browser_plugins(sh: &mut Shooter, _: &Ids) -> Result<()> {
    some_plugins(sh)?;
    // EQ picked in the filter column, Pro-Q 4 selected (its details at the foot).
    sh.with_browser(|b, cx| {
        b.show_for_picture(Some((editor_core::plugin_filters::Which::Category, "EQ")), None, cx);
        b.select_for_picture("Pro-Q 4", cx);
    })
}
/// New Device… (rec 1 and 2 of the device onboarding page): the plug-in list with New Device… on top and two kept, a blank card on the
/// Bass with what it should do typed in.
fn device_new(sh: &mut Shooter, _: &Ids) -> Result<()> {
    some_plugins(sh)?;
    let dev = |stem: &str, name: &str, by: &str, cat: &str| applink::msg::PluginDesc {
        id: format!("{}{stem}", editor_core::devices::MINE), format: "Togeda".into(), name: name.into(), vendor: by.into(), version: "2".into(),
        category: cat.into(), tags: Some("Device".into()),
    };
    sh.with_browser(|b, cx| {
        b.library().update(cx, |l, cx| { l.plugins.extend([dev("tape-wobble", "Tape Wobble", "Claude", "Effect"), dev("glass-pad", "Glass Pad", "Claude", "Instrument")]); cx.notify(); });
        b.show_for_picture(None, None, cx);
    })?;
    sh.with_devices(|d, cx| d.new_device(cx).map_err(anyhow::Error::msg))??;
    sh.settle(50);
    sh.shot()?; // draws the card, which hands its field the keyboard
    sh.type_text("a delay that ducks under the vocal, with a Wobble knob")
}
/// Change with Claude (Leo 2026-12-03, "chat for changing existing plugin?"): a kept device on the Bass, its chat
/// beside it with the change typed in.
fn device_change(sh: &mut Shooter, _: &Ids) -> Result<()> {
    let dir = editor_core::devices::dir().ok_or_else(|| anyhow::anyhow!("no home"))?;
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("Tape Wobble.togeda-device"), concat!(
        "name = \"Tape Wobble\"\nversion = 2\nby = \"Claude\"\nabout = \"A tape-style pitch wobble.\"\n",
        "[params]\ndepth = { range = [0, 1], default = 0.4 }\nspeed = { range = [0.1, 8], unit = \"Hz\", default = 1.2 }\n",
        "[blocks]\nout = { kind = \"mix\", dry = \"0\", wet = \"dly\" }\nlfo = { kind = \"lfo\", shape = \"sine\", rate = 0.8 }\n",
        "dly = { kind = \"delay\", max_ms = 60, time = \"20 + depth * 8 * lfo\", feedback = \"0\" }\n"))?;
    let desc = applink::msg::PluginDesc {
        id: format!("{}Tape Wobble", editor_core::devices::MINE), format: "Togeda".into(), name: "Tape Wobble".into(), vendor: "Claude".into(),
        version: "2".into(), category: "Effect".into(), tags: Some("Device".into()),
    };
    let (track, key) = sh.with_devices(|d, cx| -> Result<(String, String)> {
        d.add(&desc, cx).map_err(anyhow::Error::msg)?;
        let t = d.track(cx).ok_or_else(|| anyhow::anyhow!("no track"))?;
        let k = t.fx.iter().rev().find(|s| s.plugin == editor_core::devices::PLUGIN_ID).map(|s| s.key.clone()).ok_or_else(|| anyhow::anyhow!("no device"))?;
        Ok((t.id, k))
    })??;
    sh.settle(50);
    sh.with_devices(|d, cx| d.change_device(&track, &key, cx).map_err(anyhow::Error::msg))??;
    sh.settle(50);
    sh.shot()?; // draws the chat, which hands its field the keyboard
    sh.type_text("add a Mix knob, and make the wobble softer")
}
fn collections_browser(sh: &mut Shooter, _: &Ids) -> Result<()> {
    some_plugins(sh)?;
    sh.with_browser(|b, cx| {
        b.collections_for_picture(&[("FabFilter", "Pro-Q 4", 0), ("FabFilter", "Pro-C 2", 0), ("Valhalla DSP", "ValhallaVintageVerb", 0), ("u-he", "Diva", 1), ("FabFilter", "Pro-L 2", 3)], 0, cx);
    })
}
fn browser_sounds(sh: &mut Shooter, _: &Ids) -> Result<()> {
    some_plugins(sh)?;
    let file = |name: &str, folder: &str| editor_core::plugin_filters::PresetFile { name: name.into(), folder: folder.into(), path: PathBuf::new(), builtin: false };
    let built = |name: &str| editor_core::plugin_filters::PresetFile { name: name.into(), builtin: true, ..Default::default() };
    let files = vec![
        built("Init"), built("Classic Lead"), built("Warm Pad"),
        file("Bass Lead Mono", "Bass"), file("Fat Saw Bass", "Bass"), file("Sub Wobble", "Bass"),
        file("Analog Brass", "Keys"), file("Bright Poly", "Keys"), file("Soft Stab", "Keys"),
        file("Dark Pad", "Pads"), file("Glass Strings", "Pads"), file("Slow Swell", "Pads"),
    ];
    sh.with_browser(|b, cx| { b.show_for_picture(None, Some(("vst3:diva", files)), cx); b.open_inside("vst3:diva", cx); })
}

/// Ben's comments: a range on the Bass naming Anna, one on the whole project, and Anna's answer to it.
fn comments_setup(p: &mut Prep) -> Result<()> {
    let mut whole = None;
    p.edit("ben", |d, ids| {
        d.ed.add_comment(&json!({"k": "time", "s": bar(6.0) + 2.0 * PPQ, "e": bar(9.0) + PPQ, "track": ids.track("Bass")}),
            "The bass gets muddy under the vocal here. @anna can you try a cut around 250 Hz?", &["anna".into()], None);
        whole = d.ed.add_comment(&json!({"k": "song"}), "Great mix overall. The chorus finally lifts.", &[], None);
    })?;
    p.edit("anna", |d, _| { if let Some(id) = whole { d.ed.reply(&id, "Thanks! The new bridge helps too.", &[]); } })
}

/// Anna asks Claude about the bass; Claude's runs come in as `togeda` commits on her thread (one tried −6 dB and was
/// taken back), then its answer: the Chat shows one message for the ask.
fn agent_chat_setup(p: &mut Prep) -> Result<()> {
    let mut ask = None;
    p.edit("anna", |d, ids| {
        ask = d.ed.add_comment(&json!({"k": "time", "s": bar(8.0), "e": bar(16.0), "track": ids.track("Bass")}), "Make the bass sit lower and add a pad under the chorus.", &[], None);
    })?;
    let Some(ask) = ask else { return Ok(()) };
    p.edit("claude", |d, ids| {
        let bass = ids.track("Bass");
        d.ed.doc.set_record_timestamp(true);
        let name = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let n2 = name.clone();
        let _s = d.ed.doc.subscribe_pre_commit(Box::new(move |c| { c.modifier.set_message(&n2.lock().unwrap()); true }));
        let vol = d.song().tracks.iter().find(|t| t.id == bass).map_or(0.0, |t| t.volume_db);
        let run = |d: &mut EditDoc, what: &str, f: &dyn Fn(&mut EditDoc)| { *name.lock().unwrap() = format!("Claude: {what} (re: comment {ask})"); f(d); };
        let set = |d: &mut EditDoc, db: f64| d.ed.set_track(&bass, project::edit::TrackFields { volume_db: Some(db), ..Default::default() });
        run(d, "mix Bass --volume -6", &|d| set(d, vol - 6.0));
        run(d, &format!("mix Bass --volume {vol}"), &|d| set(d, vol));
        run(d, "mix Bass --volume -3", &|d| set(d, vol - 3.0));
        run(d, "track Pad", &|d| { d.ed.add_track("Pad", None, None); });
    })?;
    // Its answer comes a moment after its runs (commits keep whole seconds).
    std::thread::sleep(std::time::Duration::from_millis(1100));
    p.edit("agent:Claude", |d, _| { d.ed.reply(&ask, "Bass down 3 dB, and a Pad track ready for the chorus.", &[]); })
}

fn notes_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, _| {
        editor_core::notes::write(&mut d.ed, "Delivery: −14 LUFS, true peak −1 dBTP, 48 kHz 24-bit WAV\nMics: SM7B on the vocal, a pair of 414s on the guitar\nLyrics v3 are in the Vocals comment\n\nTo do\n- Ben: the bass at bar 13\n- Anna: comp the second verse");
    })
}

fn version_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, _| {
        let v = editor_core::versions::new_version(&mut d.ed, "named", Some("Rough mix".into()));
        d.versions.push(v);
        let v = editor_core::versions::new_version(&mut d.ed, "named", Some("Mix for Carl".into()));
        d.versions.push(v);
    })
}

/// A return, and a scene from each section.
fn session_setup(p: &mut Prep) -> Result<()> {
    // Two returns, so every track strip shows a send knob for each (Leo 2026-12-04, pin 62).
    // A MIDI track with its instrument and MIDI clips, so its strip shows how a MIDI track's differs (pin 68).
    p.edit("anna", |d, _| {
        d.ed.add_return("Reverb");
        d.ed.add_return("Delay");
        d.ed.scenes_from_sections();
        let synth = d.ed.add_midi_track("Synth", Some(6), None);
        d.ed.add_fx(&synth, &NewFx { inst: true, ..fx("synthx0", "Diva", "u-he") }, true);
        let scenes: Vec<String> = d.ed.song().session.scenes.iter().map(|s| s.id.clone()).collect();
        for (i, name) in [(1, "Arp"), (2, "Pad"), (3, "Arp")] {
            if let Some(sc) = scenes.get(i) { d.ed.add_slot_midi(&synth, sc, BAR * 2.0, name, &[], None, true); }
        }
        // A MIDI track with no instrument yet: its strip shows the "+ instrument" pill (Leo 2026-12-04, pin 68 follow-up).
        let bare = d.ed.add_midi_track("MIDI 2", Some(7), None);
        if let Some(sc) = scenes.get(2) { d.ed.add_slot_midi(&bare, sc, BAR * 2.0, "Bass", &[], None, true); }
        // Its strip's last note played, as after a pass (shots don't play): C3 at 96 (Leo 2026-12-04, pin 101).
        crate::session_view::heard_note(&bare, 60, 96);
    })
}


/// A project like Leo's (Leo 2026-12-04, "find a reason its different from screens"): eleven MIDI tracks, each with
/// Omnisphere as its instrument, no returns, real volumes and a pan, the first muted, the mixer at his height (prefs
/// `sessionMixer` 316) and Paper's window size, so the real-window pictures draw what his window draws.
fn leo_setup(p: &mut Prep) -> Result<()> { leo_tracks(p, &[]) }
/// Leo's eleven MIDI tracks under Night Drive's Drums and Bass, so audio waveforms show too (theme pictures).
fn leo_audio_setup(p: &mut Prep) -> Result<()> { leo_tracks(p, &["Drums", "Bass"]) }
fn leo_tracks(p: &mut Prep, keep: &'static [&'static str]) -> Result<()> {
    crate::prefs::set("sessionMixer", serde_json::json!(316.0));
    p.edit("anna", move |d, ids| {
        for (n, id) in &ids.tracks { if !keep.contains(&n.as_str()) { d.ed.delete_track(id); } }
        let song = d.ed.song();
        for r in song.returns.iter().map(|r| r.id.clone()).collect::<Vec<_>>() { d.ed.delete_track(&r); }
        let vols = [-9.4, -16.2, -10.3, -12.0, -11.1, -34.0, -4.2, -7.3, -7.5, -11.9, -12.4];
        let mut after: Option<String> = keep.last().and_then(|k| ids.tracks.iter().find(|(n, _)| n == k)).map(|(_, id)| id.clone());
        for (i, name) in ["Synth", "Pad", "Sub", "Riser", "Impact", "Chord", "Kick", "Snare", "Hat", "Open Hat", "Ride"].into_iter().enumerate() {
            let t = d.ed.add_midi_track(name, Some(project::KEPT[i % project::KEPT.len()]), after.as_deref());
            d.ed.add_fx(&t, &NewFx { inst: true, ..fx(&format!("omni{i}"), "Omnisphere", "Spectrasonics") }, true);
            d.ed.set_track(&t, project::edit::TrackFields { volume_db: Some(vols[i]), pan: if i == 7 { Some(-0.16) } else { None }, mute: (i == 0).then_some(true), ..Default::default() });
            // Clips across the song's sections, as his (Intro 1, Verse 5, Chorus 13, Verse 2 21, Outro 29), each track
            // in its own sections, so every track color shows on clips.
            let notes: Vec<(i64, f64, f64, i64)> = (0..8).map(|k| (48 + ((k * 5 + i as i64 * 3) % 12), k as f64 * PPQ, PPQ * 0.9, 90)).collect();
            for (n, (from, len)) in [(1.0, 4.0), (5.0, 8.0), (13.0, 8.0), (21.0, 8.0), (29.0, 4.0)].into_iter().enumerate() {
                if (n + i) % 4 == 3 { continue; }
                d.ed.add_midi_clip(&t, bar(from), len * BAR, Some(name), &notes, None, true);
            }
            after = Some(t);
        }
    })
}

/// Session View's setup with four returns (a project's most), so the sends box shows two rows (Leo 2026-12-04, pin 108).
fn four_returns_setup(p: &mut Prep) -> Result<()> {
    session_setup(p)?;
    p.edit("anna", |d, _| { for n in ["Plate", "Hall"] { d.ed.add_return(n); } })
}

/// Projects in Music › Togeda beside the open one, for the Projects list.
fn projects_setup(_: &mut Prep) -> Result<()> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let root = home.join("Music").join("Togeda");
    std::fs::create_dir_all(&root)?;
    for n in ["Late Show Cue 3", "Ambient Sketch", "Bass Ideas", "Wedding Edit"] { editor_core::projects::create(&root, Some(n))?; }
    demo::create(&root)?;
    Ok(())
}

fn show_projects(sh: &mut Shooter, _: &Ids) -> Result<()> {
    sh.with_browser(|b, cx| b.set_section(crate::panels::browser::Section::Projects, cx))
}
/// Colors on the sections, as Section Color gives them.
fn sections_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, _| {
        let song = d.ed.song();
        let colors = [6.0, 0.0, 2.0, 0.0, 7.0];
        for (i, m) in song.markers.iter().enumerate() { d.ed.set_marker(&m.id, None, None, Some(Some(colors[i % colors.len()]))); }
    })
}
fn show_sections(sh: &mut Shooter, _: &Ids) -> Result<()> {
    sh.with_browser(|b, cx| { b.set_section(crate::panels::browser::Section::Sections, cx); b.select_for_picture("Chorus", cx); })
}

/// Ep3_v12.mp4 as the picture: 1920x1080 at 23.976 starting 01:00:00:00, four cut marks, the guide audio on the
/// Keys (the pictures have no AVFoundation: `TOGEDA_FAKE_PICTURE` draws the frames, set in `guide_shots`).
fn picture_setup(p: &mut Prep) -> Result<()> {
    let dir = p.file.parent().unwrap().join("Picture");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("Ep3_v12.mp4"), b"guide picture")?;
    p.edit("anna", |d, _| {
        let v = json!({"id": "v12", "name": "Ep3_v12.mp4", "size": 13, "dur": 40.0, "w": 1920, "h": 1080, "tc": 86400, "by": "anna"});
        d.ed.set_video(Some(&v), Some((24000.0 / 1001.0, false)));
        d.ed.set_video_cuts("v12", &[3.2, 7.9, 12.4, 19.0, 27.5]);
    })
}

/// A ramp up into the Chorus, a step down after it, two bars of 7/8 (tempo-shots.mjs).
fn tempo_setup(p: &mut Prep) -> Result<()> {
    use project::edit::TempoPut;
    p.edit("anna", |d, _| {
        let _ = d.ed.edit_tempo(&[TempoPut { id: None, tick: Some(8.0 * BAR), bpm: Some(132.0), ramp: Some(true) }, TempoPut { id: None, tick: Some(16.0 * BAR), bpm: Some(100.0), ramp: None }], &[]);
        d.ed.edit_sigs(&[(None, 12.0, 7.0, 8), (None, 14.0, 4.0, 4)], &[]);
    })
}

/// The Vocals on Time and the Verse locked to time (tempo-shots.mjs).
fn timebase_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        d.ed.set_timebase(&[ids.track("Vocals")], "time");
        let song = d.ed.song();
        let verse: Vec<String> = song.markers.iter().filter(|m| m.name == "Verse").map(|m| m.id.clone()).collect();
        d.ed.set_marker_lock(&verse, true);
    })
}

/// Notes for agents on the sections, written as "Verse @…" in their names; the Chorus locked from Claude.
fn section_notes_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, _| {
        let song = d.ed.song();
        let notes = ["dark, dry, close: just the kick and a filtered pad", "lifts and gets wider, hats from the second half", "bright and full, the bass doubles an octave up", "drops away, sparse", "big, everything in, then a long tail"];
        for (i, m) in song.markers.iter().enumerate() {
            d.ed.set_marker_about(&m.id, Some(notes[i % notes.len()]));
            if i == 2 { d.ed.set_marker_no_agent(&[m.id.clone()], true); }
        }
    })
}

/// Volume lines on the Drums, Bass and Keys; a pan move on the Bass.
fn auto_setup(p: &mut Prep) -> Result<()> {
    use project::edit::auto::AutoPut;
    let pt = |bar_n: f64, v: f64| AutoPut { id: None, tick: bar(bar_n), v, sub: None };
    p.edit("anna", |d, ids| {
        d.ed.edit_auto(&ids.track("Drums"), "vol", &[], &[pt(1.0, -12.0), pt(5.0, 0.0), pt(12.0, 0.0), pt(13.0, 3.0), pt(20.0, 3.0), pt(21.0, -2.0)]);
        d.ed.edit_auto(&ids.track("Bass"), "vol", &[], &[pt(5.0, -6.0), pt(9.0, -3.0), pt(13.0, 0.0), pt(21.0, -4.0)]);
        d.ed.edit_auto(&ids.track("Bass"), "pan", &[], &[pt(5.0, 0.0), pt(9.0, -0.5), pt(13.0, 0.5), pt(17.0, 0.0)]);
        d.ed.edit_auto(&ids.track("Keys"), "vol", &[], &[pt(1.0, 0.0), pt(12.0, -2.0), pt(13.0, -8.0), pt(20.0, -8.0), pt(21.0, 0.0)]);
    })
}

/// A MIDI project: the Drums kept, then MIDI tracks: a kick build, hats looping every bar, a bass line, chords.
fn midi_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        for t in ["Bass", "Keys", "Vocals", "Guitar"] { d.ed.delete_track(&ids.track(t)); }
        let drums = ids.track("Drums");
        let kick = d.ed.add_midi_track("Build kick", Some(5), Some(&drums));
        let hats = d.ed.add_midi_track("Hats", Some(6), Some(&kick));
        let bass = d.ed.add_midi_track("Bass", Some(1), Some(&hats));
        let keys = d.ed.add_midi_track("Keys", Some(2), Some(&bass));
        let q = PPQ;
        // Eighths, then sixteenths, louder as they go.
        let build: Vec<(i64, f64, f64, i64)> = (0..8).map(|i| (36, i as f64 * q / 2.0, q / 4.0, 50 + i * 4))
            .chain((0..16).map(|i| (36, 4.0 * q + i as f64 * q / 4.0, q / 8.0, 82 + i * 2))).collect();
        d.ed.add_midi_clip(&kick, bar(11.0), 2.0 * BAR, Some("Build kick"), &build, None, true);
        let roll: Vec<(i64, f64, f64, i64)> = (0..16).map(|i| (38, i as f64 * q / 4.0, q / 8.0, 40 + i * 5)).collect();
        d.ed.add_midi_clip(&kick, bar(12.0), BAR, Some("Build roll"), &roll, None, true);
        let hat: Vec<(i64, f64, f64, i64)> = (0..8).map(|i| (if i % 2 == 0 { 42 } else { 46 }, i as f64 * q / 2.0, q / 4.0, if i % 2 == 0 { 100 } else { 70 })).collect();
        if let Some(c) = d.ed.add_midi_clip(&hats, bar(5.0), 8.0 * BAR, Some("Hats"), &hat, None, true) { d.ed.set_midi_loop(&c, Some((0.0, BAR)), true); }
        let line = [(0.0, 45), (1.5, 45), (2.0, 48), (3.0, 47), (4.0, 41), (5.5, 41), (6.0, 43), (7.0, 45), (8.0, 48), (9.5, 48), (10.0, 50), (11.0, 52), (12.0, 43), (13.5, 43), (14.0, 47), (15.0, 50)];
        let notes: Vec<(i64, f64, f64, i64)> = line.iter().map(|&(b, p)| (p, b * q, q * 0.9, 96)).collect();
        d.ed.add_midi_clip(&bass, bar(5.0), 4.0 * BAR, Some("Bass line"), &notes, None, true);
        d.ed.add_midi_clip(&bass, bar(9.0), 4.0 * BAR, Some("Bass line 2"), &notes, None, true);
        let chords = [[57, 60, 64], [53, 57, 60], [55, 60, 64], [55, 59, 62]];
        let pad: Vec<(i64, f64, f64, i64)> = chords.iter().enumerate().flat_map(|(i, c)| c.iter().map(move |&p| (p, i as f64 * 4.0 * q, 4.0 * q - 10.0, 80))).collect();
        d.ed.add_midi_clip(&keys, bar(5.0), 4.0 * BAR, Some("Chords"), &pad, None, true);
        d.ed.add_midi_clip(&keys, bar(9.0), 4.0 * BAR, Some("Chords 2"), &pad, None, true);
    })
}

/// Leo's C3 row (2026-12-04): short notes each starting inside the last, a long one under them, one selected.
fn overlap_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        for t in ["Bass", "Keys", "Vocals", "Guitar"] { d.ed.delete_track(&ids.track(t)); }
        let drums = ids.track("Drums");
        let bass = d.ed.add_midi_track("Bass", Some(1), Some(&drums));
        let q = PPQ;
        let mut notes: Vec<(i64, f64, f64, i64)> = (0..24).map(|i| (60, i as f64 * q * 0.3, q * 0.7, 70 + (i % 5) * 10)).collect();
        notes.push((60, 8.0 * q, 6.0 * q, 100));
        notes.extend((0..6).map(|i| (60, 9.0 * q + i as f64 * q / 2.0, q / 4.0, 90)));
        notes.extend([(64, 0.0, 2.0 * q, 90), (64, q, 2.0 * q, 60), (67, 2.0 * q, q, 110)]);
        d.ed.add_midi_clip(&bass, bar(5.0), 4.0 * BAR, Some("Bass line"), &notes, None, true);
    })
}

/// The Bass cut at bar 9 with a crossfade across the edit.
fn crossfade_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let bass = ids.clip("Bass");
        d.ed.split(&[bass], bar(9.0));
        let song = d.ed.song();
        let t = [ids.track("Bass")];
        let xf = editor_core::clipverbs::crossfade(&song, Some((bar(9.0) - PPQ, bar(9.0) + PPQ, &t)), &[]);
        let edits: Vec<_> = xf.into_iter().map(|(id, f, x)| (id, f, Some(x), None)).collect();
        d.ed.set_fades(&edits);
    })
}

/// Drums and Bass in a mix group, Keys and Vocals following a VCA.
fn mix_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        d.ed.add_mix_group(&[ids.track("Drums"), ids.track("Bass")], "Rhythm");
        d.ed.add_vca(&[ids.track("Keys"), ids.track("Vocals")], "Music VCA");
    })
}

/// The Vocals' Pro-Q 4 and CLA-2A in a rack.
fn rack_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| { d.ed.group_fx(&ids.track("Vocals"), &["vocalsx0".into(), "vocalsx1".into()]); })
}
fn rack_fold_setup(p: &mut Prep) -> Result<()> {
    rack_setup(p)?;
    p.edit("anna", |d, ids| { d.ed.set_fx_folded(&ids.track("Vocals"), "vocalsx1", true); })
}

fn group_closed_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| { d.ed.group_tracks(&[ids.track("Drums"), ids.track("Bass")], "Rhythm", true); })
}

/// Every state of the browser panel (`--lab`), for a page that outlines it.
fn lab_shots() -> Vec<Shot> {
    let b = |name: &'static str, what: &'static str, after: fn(&mut Shooter, &Ids) -> Result<()>| {
        shot(name, what, Some((0.0, 52.0)), &["move:700,820"]).crop(560, 1600).after(after)
    };
    use crate::panels::browser::Section as S;
    vec![
        b("b01-plugins", "Plug-ins: every plug-in by name, the filter column beside", |sh, _| some_plugins(sh)),
        b("b02-maker", "Plug-ins: Maker › FabFilter picked", |sh, _| { some_plugins(sh)?; sh.with_browser(|b, cx| b.set_filter(editor_core::plugin_filters::Which::Vendor, Some("FabFilter"), cx)) }),
        b("b03-plugins-selected", "Plug-ins: a plug-in selected, its details at the foot", |sh, _| { some_plugins(sh)?; sh.with_browser(|b, cx| b.select_for_picture("Pro-Q 4", cx)) }),
        b("b04-filter", "Plug-ins: Kind › Audio Effects, Pro-Q 4 selected", browser_plugins),
        b("b05-search", "Plug-ins: search \"pro\" (results open)", |sh, _| { some_plugins(sh)?; sh.with_browser(|b, cx| b.search_for_picture("pro", cx)) }),
        b("b06-search-none", "Plug-ins: a search with nothing found", |sh, _| { some_plugins(sh)?; sh.with_browser(|b, cx| b.search_for_picture("zzz", cx)) }),
        b("b07-inside", "Inside a plug-in: Diva's preset files", browser_sounds),
        b("b08-inside-empty", "Inside a plug-in with no preset files", |sh, _| { some_plugins(sh)?; sh.with_browser(|b, cx| { b.show_for_picture(None, Some(("vst3:proc2", vec![])), cx); b.open_inside("vst3:proc2", cx); }) }),
        b("b09-collection", "A collection: Favorites", collections_browser),
        b("b10-collection-empty", "An empty collection", |sh, _| { some_plugins(sh)?; sh.with_browser(|b, cx| b.collections_for_picture(&[("u-he", "Diva", 1)], 4, cx)) }),
        b("b11-scanning", "Plug-ins while the scan runs", |sh, _| { some_plugins(sh)?; sh.with_browser(|b, cx| { b.library().update(cx, |l, cx| { l.plugins.truncate(6); l.scanning = true; cx.notify(); }); }) }),
        b("b12-no-plugins", "Plug-ins: none found yet", |sh, _| { some_plugins(sh)?; sh.with_browser(|b, cx| { b.library().update(cx, |l, cx| { l.plugins.clear(); cx.notify(); }); }) }),
        b("b13-library", "My Library", |sh, _| sh.with_browser(|b, cx| b.set_section(S::Library, cx))),
        shot("b14-projects", "Projects", Some((0.0, 50.0)), &["move:700,820"]).crop(560, 1600).setup(projects_setup).after(show_projects),
        shot("b15-sections", "Sections, the Chorus selected", Some((0.0, 50.0)), &["move:700,820"]).crop(560, 1600).setup(sections_setup).after(show_sections),
    ]
}

/// The piano roll's and Detail View's states (`--lab-roll`), on the MIDI Night Drive at 1440x900.
fn roll_shots() -> Vec<Shot> {
    let r = |name: &'static str, what: &'static str, steps: &'static [&'static str]| shot(name, what, None, steps).setup(midi_setup).size(1440.0, 900.0);
    vec![
        r("r01-chords", "Chords in the piano roll", &["do:FitProject", "click:700,420", "move:700,880"]),
        r("r02-selected", "All notes selected", &["do:FitProject", "click:700,420", "click:900,700", "key:cmd-a", "move:700,880"]),
        r("r03-notes-panel", "The Notes panel open beside the roll, notes selected", &["do:FitProject", "click:700,420", "click:900,700", "key:cmd-a", "click:1042,583", "move:700,880"]),
        r("r04-tools-panel", "The Tools panel (Quantize)", &["do:FitProject", "click:700,420", "click:1089,583", "move:700,880"]),
        r("r05-chance", "The Chance lane", &["do:FitProject", "click:700,420", "click:367,813", "move:700,880"]),
        r("r07-short", "A short Detail View", &["do:FitProject", "click:700,420", "drag:1000,572,1000,740", "move:700,880"]),
        r("r08-bass", "A bass line", &["do:FitProject", "click:700,300", "move:700,880"]),
        r("r09-kick", "A kick build (drum notes)", &["do:FitProject", "click:835,200", "move:700,880"]),
    ]
}

fn shots() -> Vec<Shot> {
    // Points in the 1440x860 window with Night Drive open: the browser 0-280, headers 280-540, lanes from 540 (a bar
    // is 48 points from bar 1 at 545), the ruler at 121; rows: Drums 148-226, Bass 230-308, Keys 312-370, Vocals
    // 374-455, Main 460-530; the Detail View from 533. `click:27,25` hides the browser (the lanes then start at 260).
    vec![
        shot("arrangement", "Arrangement View, the Bass clip selected", None, &["click:900,240", "move:1100,700"]).after(|sh, _| some_plugins(sh)),
        // Leo's window (2560 x 1313 on his Mac Studio) and a project like his: lab pictures at the real size (2026-12-04).
        shot("real-arrangement", "Leo's window: eleven Omnisphere tracks in Arrangement", None, &["move:1300,1200"]).setup(leo_setup).size(2560.0, 1313.0).after(|sh, _| some_plugins(sh)),
        shot("real-session", "Leo's window: eleven Omnisphere tracks in Session View", None, &["do:ToggleSessionView", "move:1300,1200"]).setup(leo_setup).size(2560.0, 1313.0).after(|sh, _| some_plugins(sh)),
        shot("real-audio-arrangement", "Leo's window with Drums and Bass audio above the eleven Omnisphere tracks", None, &["move:1300,1200"]).setup(leo_audio_setup).size(2560.0, 1313.0).after(|sh, _| some_plugins(sh)),
        shot("real-audio-session", "The same in Session View", None, &["do:ToggleSessionView", "move:1300,1200"]).setup(leo_audio_setup).size(2560.0, 1313.0).after(|sh, _| some_plugins(sh)),
        shot("browser-plugins", "The browser's plug-ins, EQ picked in Category", Some((0.0, 52.0)), &["move:700,820"]).crop(560, 1300).after(browser_plugins),
        shot("device-new", "Devices in the browser and a blank New Device on the Bass, its words typed", None, &["click:@track:Bass", "move:700,820"]).after(device_new),
        shot("device-change", "A device on the Bass with Change with Claude's chat beside it, the change typed", None, &["click:@track:Bass", "move:700,820"]).after(device_change),
        shot("collections-browser", "The Favorites collection in the browser", Some((0.0, 52.0)), &["move:700,820"]).crop(560, 900).after(collections_browser),
        shot("browser-sounds", "Diva's presets inside the browser's list", Some((0.0, 52.0)), &["move:700,820"]).crop(560, 1300).after(browser_sounds),
        shot("inserts", "Track headers: Drums made taller lists its plug-ins and Input", Some((280.0, 104.0)), &["drag:420,189,420,266", "move:700,700"]),
        shot("clip-view", "Clip View of the Bass clip", Some((0.0, 533.0)), &["click:27,25", "click:800,240", "move:1100,400"]),
        shot("export", "Export over the Drums clip", None, &["click:700,180", "do:Export", "move:700,700"]).after(|sh, _| some_plugins(sh)),
        shot("comments", "Comments: Ben's pin on the Bass with its card open, the Chat", None, &["do:ShowComments", "click:809,236", "move:700,820"]).setup(comments_setup),
        shot("agent-chat", "Anna's ask, Claude's one message with Listen, Before and Revert, and its answer", Some((1145.0, 55.0)), &["do:ShowComments", "move:700,820"]).crop(590, 970).setup(agent_chat_setup),
        shot("new-comment", "New Comment with the Bass clip selected: the box at the Chat's foot", Some((880.0, 380.0)), &["click:900,240", "do:ShowComments"]).after(|sh, _| {
            sh.with_timeline(|t, cx| t.new_comment(editor_core::chat::Where::Clip, cx))?;
            sh.settle(50);
            sh.shot()?;
            sh.type_text("Could we double this bass line an octave up?")
        }),
        shot("session-view", "Session View with two returns and scenes from the sections", Some((0.0, 0.0)), &["do:ToggleSessionView", "move:700,820"]).setup(session_setup).after(|sh, _| some_plugins(sh)),
        shot("session-sends", "Session View with four returns, the most a project has", Some((0.0, 0.0)), &["do:ToggleSessionView", "move:700,820"]).crop(2880, 1160).setup(four_returns_setup).after(|sh, _| some_plugins(sh)),
        shot("mixer", "Session View's mixer strips", Some((280.0, 238.0)), &["do:ToggleSessionView", "move:700,820"]).setup(session_setup),
        shot("undo-history", "Undo History after edits on the Bass, two undone", None,
            &["click:900,240", "do:Duplicate", "do:NudgeRight", "do:NudgeRight", "do:MuteClip", "do:Undo", "do:Undo", "do:ShowUndoHistory", "move:1300,200"]),
        shot("notes-tab", "The Notes tab", Some((1140.0, 66.0)), &["do:ShowNotes", "move:700,820"]).setup(notes_setup),
        shot("version-menu", "A version's menu", Some((1140.0, 66.0)), &["do:ShowVersionHistory", "click:1416,226"]).setup(version_setup),
        shot("add-tracks", "+ Audio and + MIDI, a MIDI track under Drums", Some((280.0, 104.0)), &["click:315,158", "do:NewMidiTrack", "key:enter", "move:700,820"]),
        shot("projects", "The Projects section", Some((0.0, 50.0)), &["move:700,820"]).crop(560, 1620).setup(projects_setup).after(show_projects),
        shot("browser-sections", "The browser's Sections in their colors, the Chorus selected", Some((0.0, 50.0)), &["move:700,820"]).crop(560, 900).setup(sections_setup).after(show_sections),
        shot("feedback", "Send Feedback", Some((480.0, 326.0)), &["do:SendFeedback"]).crop(960, 416),
        shot("update-bar", "The update bar", Some((0.0, 8.0)), &["update:ready"]),
        shot("overview", "The overview", Some((540.0, 52.0)), &[]).crop(1800, 76),
        shot("fades-dialog", "The Fades dialog", Some((960.0, 100.0)), &["click:900,240", "do:FadesDialog"]),
        shot("quantize-audio", "Quantize Audio on the Drums", None, &["click:700,180", "do:QuantizeAudio"]),
        shot("clip-gain-steps", "Clip View's Gain with its steps", Some((280.0, 575.0)), &["click:900,240"]),
        shot("inactive-track", "An inactive Drums track", Some((0.0, 140.0)), &["click:315,158", "do:MakeInactive", "move:700,820"]),
        shot("warping", "Warp in the Clip View", Some((0.0, 533.0)), &["click:27,25", "click:900,340"]),
        shot("tracks-selected", "Three tracks selected", Some((0.0, 72.0)), &["click:500,215", "shift:500,297", "shift:500,362", "move:700,820"]),
        shot("main-checks", "Main with Mono, Bypass, the solo/cue switch and loudness", Some((280.0, 452.0)), &[]),
        shot("group-tracks", "A group track, open", Some((0.0, 72.0)), &["click:315,158", "shift:310,240", "do:GroupTracks", "move:700,820"]),
        shot("range", "A range over Bass and Keys", Some((0.0, 60.0)), &["drag:1000,260,1200,330"]),
        shot("process-clip", "The Clip FX column in the Clip View", None, &["click:900,240", "move:1100,700"]),
        shot("export-plugins", "Export: Plug-ins Printed or Left Out", Some((330.0, 100.0)), &["click:700,180", "do:Export", "move:700,820"]),
        shot("aaf-export", "Export as AAF", Some((330.0, 280.0)), &["click:700,180", "do:Export", "click:663,199", "move:700,820"]),
        shot("midi-map", "MIDI Map Mode: the controls tinted, the Mapping Browser in the browser's place", None, &["move:700,820"]).live(midi_map),
        shot("midi-menu", "The MIDI menu: two controllers with Use and Feedback, the Launchkey sending", Some((1006.0, 664.0)), &[]).live(midi_controllers).crop(852, 340),
        shot("clip-launcher", "The clip launcher beside the timeline", Some((280.0, 60.0)), &["do:ShowClipLauncher"]).setup(session_setup),
        shot("rack", "Track View of the Vocals with a rack", Some((0.0, 533.0)), &["click:27,25", "click:55,387"]).setup(rack_setup),
        shot("card-auto", "An EQ's card in Auto: its curve in a block with the picked band's rows, the other bands beside it", Some((280.0, 486.0)), &["move:1100,400"]).setup(eq_setup).after(pick_drums).crop(1100, 688),
        shot("card-look-menu", "The Look menu opened from the foot of a compressor with a look of your own", Some((280.0, 486.0)), &["move:1100,400"]).setup(mine_setup).after(look_list).crop(1300, 688),
        shot("card-claude-look", "Claude's look playing on a card: Back or Keep", Some((280.0, 486.0)), &["move:1100,400"]).setup(comp_setup).after(claude_look).crop(1100, 688),
        shot("card-edit-look", "Edit Look: the unit grid, a slot picked, the tray", Some((280.0, 486.0)), &["move:1100,400"]).setup(mine_setup).after(edit_look).crop(1300, 688),
        shot("card-search", "A synth with 1,204 parameters: search finds any of them, the ring pins it", Some((280.0, 486.0)), &["move:1100,400"]).setup(synth_setup).after(synth_search).crop(1100, 688),
        shot("rack-fold", "A folded plug-in in a rack", Some((0.0, 533.0)), &["click:27,25", "click:55,387"]).setup(rack_fold_setup),
        shot("commit-track", "Commit Track in the track menu", Some((318.0, 236.0)), &["right:310,240"]),
        shot("tempo-track", "Song Tempo on Main with a ramp, a step and a 7/8 bar", None, &["do:ShowTempoTrack", "move:700,880"]).setup(tempo_setup).size(1440.0, 900.0),
        shot("timebase", "The track menu's Timebase, the Vocals on Time, the Verse locked", Some((0.0, 0.0)), &["right:335,387", "move:398,456", "wait:400"]).setup(timebase_setup),
        shot("section-notes", "Togeda Notes on the sections, the Chorus locked from Claude", Some((0.0, 0.0)), &["do:FitProject", "move:700,820"]).crop(2880, 760).setup(section_notes_setup),
        shot("section-menu", "A section's menu: Edit Togeda Note…, Lock from Claude", Some((540.0, 95.0)), &["do:FitProject", "right:700,166"]).crop(1000, 800).setup(section_notes_setup),
        shot("automation", "Automation on the tracks", None, &["do:FitProject", "key:a", "move:700,820"]).setup(auto_setup),
        shot("piano-roll", "A bass line in the piano roll", None, &["do:FitProject", "click:700,350", "move:700,880"]).setup(midi_setup).size(1440.0, 900.0).after(|sh, _| some_plugins(sh)),
        shot("piano-roll-overlap", "Overlapping notes on one row: each its own part, names never piled", None, &["do:FitProject", "click:700,225", "move:700,880"]).setup(overlap_setup).size(1440.0, 900.0),
        shot("piano-roll-tall", "The piano roll made taller by dragging the Detail View's top edge up", None, &["do:FitProject", "click:700,350", "drag:1000,572,1000,330", "move:700,880"]).setup(midi_setup).size(1440.0, 900.0),
        shot("midi-clips", "MIDI clips on the timeline", Some((280.0, 140.0)), &["do:FitProject"]).setup(midi_setup),
        shot("mix-groups", "A mix group and a VCA", Some((280.0, 90.0)), &["move:700,820"]).setup(mix_setup),
        shot("vca-strip", "A VCA's strip in Session View", Some((560.0, 60.0)), &["do:ToggleSessionView", "move:700,820"]).setup(mix_setup),
        shot("group-closed", "A group track, closed", Some((0.0, 72.0)), &["move:700,820"]).setup(group_closed_setup),
        shot("audio-menu", "The Audio menu's Output tab: Output Device, Engine Rate at 48 kHz, Buffer Size, latency", Some((1090.0, 466.0)), &[]).live(audio_out).crop(684, 736),
        shot("audio-cue", "The Audio menu's Output tab with Cue Out on outputs 3/4 of an Apollo Twin, Preview to Cue ticked", Some((1090.0, 466.0)), &[]).live(audio_cue).crop(684, 736),
        shot("cue-mixer", "Session View's mixer in Cue mode: the S buttons are headphones, the Vocals cued, Main's switch on cue", Some((280.0, 238.0)), &["do:ToggleSessionView", "move:700,820"]).setup(session_setup).live(cue_on).crop(2320, 600),
        shot("cue-main", "Main's strip in Cue mode: the solo/cue switch and the Cue volume", Some((1300.0, 238.0)), &["do:ToggleSessionView", "move:700,820"]).setup(session_setup).live(cue_on).crop(280, 600),
        shot("audio-input", "The Audio menu's Input tab: the interface, Calibrate, Input Monitoring", Some((1090.0, 494.0)), &[]).live(audio_in).crop(684, 680),
        shot("picture-track", "The picture track at the top with its window", None, &["do:ShowPictureWindow", "settle:1500", "move:700,820"]).setup(picture_setup),
        shot("picture-header", "The picture track's header and filmstrip", Some((280.0, 120.0)), &["settle:1500", "move:700,820"]).crop(1240, 336).setup(picture_setup),
        shot("crossfade", "A crossfade across an edit on Bass", Some((280.0, 135.0)), &["click:929,121", "do:ZoomIn", "do:ZoomIn", "do:ZoomIn", "move:700,820"]).setup(crossfade_setup),
    ]
}

/// A project for timing clicks (`shots --make-bench DIR N`): Night Drive with `n` comments on its tracks and bars,
/// each with two replies, as a long-running project with agents' asks has. Prints the .togeda's path.
pub fn make_bench(root: &Path, n: usize) -> Result<PathBuf> {
    let (file, _) = night_drive(root)?;
    let mut d = EditDoc::open_with(&file, "ben", project::edit::Env::real())?;
    let ids = Ids::of(&d);
    let names = ["Drums", "Bass", "Keys", "Vocals"];
    for i in 0..n {
        let t = ids.track(names[i % names.len()]);
        let s = bar(1.0 + (i % 32) as f64);
        let anchor = if i % 3 == 0 { json!({"k": "song"}) } else { json!({"k": "time", "s": s, "e": s + BAR, "track": t}) };
        if let Some(id) = d.ed.add_comment(&anchor, &format!("Comment {i}: the low end gets muddy under the vocal here, can you try a cut around 250 Hz?"), &[], None) {
            d.ed.reply(&id, "On it, trying a narrower cut first.", &[]);
            d.ed.reply(&id, "Better now. The chorus lifts.", &[]);
        }
    }
    d.save()?;
    Ok(file)
}
