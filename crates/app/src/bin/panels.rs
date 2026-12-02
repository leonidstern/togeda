//! The GPUI panels around a stand-in for the timeline, on a made-up project: for trying the panels and for the
//! guide's screenshots until the root view mounts them. The plug-ins, Places and the device chain's plug-ins are made
//! up here (no app connected); everything else is the project's own data read and written through the editor.
//! Usage: panels [project folder | file.togeda] [--seconds N] [--side chat|notes|versions|undo] [--section NAME]
//!               [--sheet export|settings]
use gpui::{App, AppContext, Bounds, Context, Entity, Window, WindowBounds, WindowOptions, div, prelude::*, px, size};
use gpui_platform::application;
use gpui_timeline::kit::{self, theme};
use gpui_timeline::panels::{
    browser::{BrowserPanel, Section, SECTIONS},
    devices::{self, DevicePanel},
    export::ExportSheet,
    settings::SettingsSheet,
    side::{Kind, SidePanel},
    state::{Doc, Library},
    tabs::{TabInfo, TabRow},
};
use std::path::PathBuf;
use std::time::Duration;

struct Root {
    tabs: Entity<TabRow>,
    browser: Entity<BrowserPanel>,
    side: Entity<SidePanel>,
    devices: Entity<DevicePanel>,
    sheet: Option<gpui::AnyView>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::c(theme::PAGE))
            .relative()
            .font_family(theme::font_family())
            .line_height(gpui::relative(theme::LEADING))
            .child(self.tabs.clone())
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(div().w(px(theme::W_BROWSER)).flex_none().h_full().child(self.browser.clone()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().h(px(theme::H_TOOLBAR)).flex_none().bg(theme::c(theme::FILL_2)).border_b_1().border_color(theme::c(theme::EDGE)))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(theme::c(theme::FG_3))
                                    .text_size(px(theme::T_SM))
                                    .child("Timeline"),
                            )
                            .child(div().flex_none().child(self.devices.clone())),
                    )
                    .child(div().w(px(theme::W_SIDE)).flex_none().h_full().child(self.side.clone())),
            )
            .when_some(self.sheet.clone(), |d, s| d.child(s))
    }
}

fn demo_doc(folder: PathBuf) -> anyhow::Result<Doc> {
    let mut d = Doc::open(&folder, "leo")?;
    let tracks: Vec<String> = d.song.tracks.iter().map(|t| t.id.clone()).collect();
    // The fixture's two sounds are on the timeline; two more are only in the project (Unused).
    let mut used: Vec<String> = d.song.clips.iter().filter_map(|c| c.blob.clone()).collect();
    used.sort();
    used.dedup();
    let hash_of = |i: usize| used.get(i).cloned().unwrap_or_else(|| format!("{:064x}", i + 1));
    let ppb = project::PPQ;
    let bar = 4.0 * ppb;
    let ed = &mut d.edit.ed;
    for (name, at) in [("Intro", 0.0), ("Verse", 4.0), ("Chorus", 12.0), ("Outro", 20.0)] {
        ed.tx(&format!("Add Section {name}"), |e| { e.add_marker(at * bar, name); });
    }
    let files: Vec<(String, f64)> = vec![("Chords.wav".into(), 16.0), ("Bass.wav".into(), 16.0), ("Vocal take 3.wav".into(), 41.5), ("Room tone.wav".into(), 7.2)];
    let hashes: Vec<String> = (0..files.len()).map(hash_of).collect();
    let ed = &mut d.edit.ed;
    for (i, (n, s)) in files.iter().enumerate() {
        let hash = hashes[i].clone();
        ed.tx(&format!("Import {n}"), |e| e.add_file(&hash, n, s * 48000.0, None, true));
    }
    let t0 = tracks.first().cloned();
    let c1 = ed.add_comment(&serde_json::json!({"k":"time","s": 4.0 * bar, "e": 8.0 * bar, "track": t0}), "The chords feel early here, can we nudge them?", &[], None);
    ed.add_comment(&serde_json::json!({"k":"song"}), "Mix notes from Anna's call are in Notes.", &[], None);
    if let Some(c) = &c1 {
        ed.user = "anna".into();
        ed.reply(c, "Agreed, about 10 ms.", &[]);
        ed.user = "agent:claude".into();
        ed.reply(c, "Moved the Chords clip 10 ms later in bars 5 to 8.", &[]);
        ed.user = "leo".into();
    }
    d.changed_quiet();
    // Plug-ins on the first track, written as the chain writes them (a rack of two, one off, one folded).
    if let Some(t) = tracks.first() {
        use project::edit::NewFx;
        let ed = &mut d.edit.ed;
        let fx = |key: &str, name: &str, vendor: &str, fmt: &str| NewFx { key: key.into(), plugin: format!("{fmt}:{name}"), name: name.into(), vendor: vendor.into(), format: fmt.into(), inst: false };
        for f in [fx("a", "AUNBandEQ", "Apple", "au"), fx("b", "Pro-C 2", "FabFilter", "vst3"), fx("c", "Echo", "Togeda", "clap"), fx("d", "Limiter", "Apple", "au"), fx("e", "AUDelay", "Apple", "au"), fx("f", "ValhallaRoom", "Valhalla DSP", "vst3")] {
            ed.add_fx(t, &f, true);
        }
        ed.set_fx_bypass(t, "c", true);
        ed.set_fx_folded(t, "d", true);
        if let Some(r) = ed.group_fx(t, &["e".into(), "f".into()]) {
            ed.set_rack(t, &r, project::edit::RackFields { name: Some("Space".into()), ..Default::default() });
            // Two macros in use: Wet turns the delay's mix, Size the reverb's decay.
            ed.set_fx_param(t, "e", "wet", 0.35, true);
            ed.set_fx_param(t, "f", "decay", 0.5, true);
            ed.map_macro(t, &r, 0, "e", "wet", 0.35, true);
            ed.map_macro(t, &r, 1, "f", "decay", 0.5, true);
            ed.set_macro_name(t, &r, 1, Some("Size"));
        }
        // A drum kit Togeda made: five pads, the snare muted, an offered sound on the kick.
        ed.add_fx(t, &NewFx { key: "kit".into(), plugin: "au:AUSampler".into(), name: "Drums Kit".into(), vendor: "Apple".into(), format: "au".into(), inst: true }, true);
        let z = |key: i64, h: &str, g: f64| project::edit::kit::Zone { key, hash: h.repeat(64), gain_db: g };
        if let Ok(st) = project::edit::kit::state(&[z(36, "a", 0.0), z(38, "b", -3.0), z(42, "c", -6.0), z(46, "d", 0.0), z(49, "e", -1.5)]) { ed.set_kit(t, "kit", &st, true); }
        ed.set_pad_switch(t, "kit", 38, false, true);
        d.changed_quiet();
        d.selected_track = Some(t.clone());
    }
    // Versions (no app here).
    let mut song = (*d.song).clone();
    // Saved parameter names and values on two plug-ins (what a card shows without the app).
    if let Some(t) = song.tracks.first_mut() {
        // An EQ's bands, a compressor's, a delay's and a reverb's controls, so their pictures draw.
        let eq = [("b1f", "Band 1 Frequency", "Hz", "120"), ("b1g", "Band 1 Gain", "dB", "3.0"), ("b1q", "Band 1 Q", "", "0.7"), ("b1t", "Band 1 Type", "", "Low Shelf"),
            ("b2f", "Band 2 Frequency", "Hz", "1200"), ("b2g", "Band 2 Gain", "dB", "-4.5"), ("b2q", "Band 2 Q", "", "1.4"), ("b2t", "Band 2 Type", "", "Bell"),
            ("b3f", "Band 3 Frequency", "Hz", "8000"), ("b3g", "Band 3 Gain", "dB", "2.0"), ("b3q", "Band 3 Q", "", "0.7"), ("b3t", "Band 3 Type", "", "High Shelf"), ("out", "Output", "dB", "0.0")];
        let comp = [("thr", "Threshold", "dB", "-18"), ("ratio", "Ratio", "", "4:1"), ("att", "Attack", "ms", "10"), ("rel", "Release", "ms", "120"), ("knee", "Knee", "dB", "6"), ("mix", "Mix", "%", "100"), ("out", "Output", "dB", "0.0")];
        let delay = [("time", "Delay Time", "ms", "375"), ("feedback", "Feedback", "%", "40"), ("wet", "Dry/Wet Mix", "%", "35"), ("lp", "Lowpass Cutoff", "Hz", "6000")];
        let verb = [("decay", "Decay Time", "s", "2.4"), ("pre", "Pre-delay", "ms", "20"), ("damp", "Damping", "%", "45"), ("mix", "Mix", "%", "25")];
        for s in t.fx.iter_mut() {
            let names: &[(&str, &str, &str, &str)] = match s.key.as_str() { "a" => &eq, "b" => &comp, "c" | "e" => &delay, "f" => &verb, _ => continue };
            s.info = Some(serde_json::json!(names.iter().map(|(id, n, u, t)| serde_json::json!({"id": id, "name": n, "unit": u, "text": t})).collect::<Vec<_>>()));
            for (n, (id, ..)) in names.iter().enumerate() { s.params.entry(id.to_string()).or_insert(0.15 + 0.09 * n as f64); }
        }
    }
    song.notes = "Anna's call, Monday\n- Chords 10 ms later in the verse\n- Bass a touch louder in the chorus\n- Print stems at 48 kHz".into();
    d.song = std::rc::Rc::new(song);
    let now = gpui_timeline::panels::now_ms();
    d.edit.versions = vec![
        project::types::LocalVersion { id: "v1".into(), kind: "named".into(), name: Some("First mix".into()), at: now - 86_400_000.0 * 2.0, by: "leo".into(), vv: String::new(), deleted: false, ed: None },
        project::types::LocalVersion { id: "v2".into(), kind: "auto".into(), name: None, at: now - 3_600_000.0 * 5.0, by: "leo".into(), vv: String::new(), deleted: false, ed: None },
        project::types::LocalVersion { id: "v3".into(), kind: "named".into(), name: Some("Before Anna's notes".into()), at: now - 600_000.0, by: "leo".into(), vv: String::new(), deleted: false, ed: None },
    ];
    Ok(d)
}

fn demo_library(root: &std::path::Path) -> Library {
    use applink::msg::{Place, PluginDesc};
    let pl = |id: &str, name: &str, vendor: &str, fmt: &str| PluginDesc {
        id: id.into(), format: fmt.into(), name: name.into(), vendor: vendor.into(), version: "1".into(), category: "Effect".into(), tags: None,
    };
    Library {
        projects: Library::scan_projects(root),
        marks: Default::default(),
        plugins: vec![
            PluginDesc { tags: Some("EQ".into()), ..pl("au:AUNBandEQ", "AUNBandEQ", "Apple", "au") }, PluginDesc { category: "Instrument".into(), ..pl("7", "DLSMusicDevice", "Apple", "au") }, pl("2", "AUDelay", "Apple", "au"), pl("3", "Limiter", "Apple", "au"),
            PluginDesc { tags: Some("EQ".into()), ..pl("4", "Pro-Q 3", "FabFilter", "vst3") }, pl("vst3:ValhallaRoom", "ValhallaRoom", "Valhalla DSP", "vst3"), pl("5", "Pro-C 2", "FabFilter", "vst3"), pl("6", "Omnisphere", "Spectrasonics", "au"),
        ],
        scanning: false,
        places: vec![Place { id: "p1".into(), name: "Samples".into() }, Place { id: "p2".into(), name: "Field recordings".into() }],
        app: true,
        ..Default::default()
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut seconds = None;
    let mut side = "chat".to_string();
    let mut section = "Project Audio".to_string();
    let mut sheet = String::new();
    let mut spec = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--seconds" => seconds = it.next().and_then(|s| s.parse::<f64>().ok()),
            "--side" => side = it.next().cloned().unwrap_or(side),
            "--section" => section = it.next().cloned().unwrap_or(section),
            "--sheet" => sheet = it.next().cloned().unwrap_or_default(),
            s => spec = Some(PathBuf::from(s)),
        }
    }
    let tmp = std::env::temp_dir().join("togeda-panels-demo");
    let _ = std::fs::remove_dir_all(&tmp);
    let folder = match spec {
        Some(p) => p,
        None => {
            gpui_timeline::fixture::make_project(&tmp, "Calm My Thoughts")?;
            gpui_timeline::fixture::make_project(&tmp, "Heart Coherence")?;
            gpui_timeline::fixture::make_project(&tmp.join("Heart Coherence/Alternatives"), "Slower Intro")?;
            tmp.join("Calm My Thoughts")
        }
    };
    let doc = demo_doc(folder)?;
    let lib = demo_library(&tmp);
    let name = doc.name().to_string();

    application().with_assets(gpui_timeline::kit::icon::Assets).run(move |cx: &mut App| {
        kit::init(cx);
        // A wider window for screenshots of a long chain: TOGEDA_PANELS_W=2400.
        let w = std::env::var("TOGEDA_PANELS_W").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1440.0);
        let bounds = Bounds::centered(None, size(px(w), px(900.0)), cx); // ds-ok: window size
        cx.open_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() }, move |_, cx| {
            let doc = cx.new(|_| doc);
            let lib = cx.new(|_| lib);
            let kind = if side == "versions" || side == "undo" { Kind::History } else { Kind::Comments };
            let browser = cx.new(|cx| {
                let mut b = BrowserPanel::new(doc.clone(), lib.clone(), cx);
                if let Some(s) = SECTIONS.iter().find(|s| s.name().eq_ignore_ascii_case(&section)) { b.set_section(*s, cx); }
                b
            });
            let side_panel = cx.new(|cx| {
                let mut s = SidePanel::new(doc.clone(), kind, cx);
                s.show(&side, cx);
                s
            });
            let devices = cx.new(|cx| DevicePanel::new(doc.clone(), cx).with_library(lib.clone(), cx));
            let tabs = cx.new(|_| TabRow::new(vec![
                TabInfo { name, asleep: false, playing: true, changed: false },
                TabInfo { name: "07 Heart Coherence (Claude cut)".into(), asleep: false, playing: false, changed: true },
                TabInfo { name: "Field recordings".into(), asleep: true, playing: false, changed: false },
            ]));
            let _ = (Section::Projects, devices::HEIGHT);
            let sheet: Option<gpui::AnyView> = match sheet.as_str() {
                "export" => Some(cx.new(|cx| ExportSheet::new(doc.clone(), Some((0.0, 16.0 * project::PPQ)), false, false, cx)).into()),
                "settings" => Some(cx.new(|cx| SettingsSheet::new(doc.clone(), true, cx)).into()),
                _ => None,
            };
            cx.new(|_| Root { tabs, browser, side: side_panel, devices, sheet })
        })
        .unwrap();
        cx.activate(true);
        if let Some(s) = seconds {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs_f64(s)).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
    Ok(())
}
