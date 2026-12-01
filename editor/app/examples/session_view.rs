//! The Session View on its own, for a look and for screenshots: a demo project made here, or a real one.
//! Usage: cargo run --example session_view [project folder | file.togeda] [--mixer N] [--seconds N] [--save-demo F]
//! `--save-demo F` writes the demo project to F (a .togeda) and quits, for trying it in the editor.
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use gpui_timeline::mixer::{Mix, Transport};
use gpui_timeline::panels::state::Doc;
use gpui_timeline::session_view::SessionView;
use project::edit::{Editor, Env, NewClip, NewSlotClip, TrackFields};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn demo() -> Editor {
    let doc = loro::LoroDoc::new();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    let mut e = Editor::new(doc, None, "demo", Env::real());
    let names = ["Drums", "Bass", "Keys", "Vox", "Guitar", "Pad"];
    let mut ids = vec![];
    for (i, n) in names.iter().enumerate() {
        let id = if *n == "Keys" { e.add_midi_track(n, Some(i as i64), None) } else { e.add_track(n, Some(i as i64), None) };
        ids.push(id);
    }
    let a = e.add_return("Reverb").unwrap();
    let b = e.add_return("Delay").unwrap();
    e.set_track(&ids[0], TrackFields { volume_db: Some(-3.0), ..Default::default() });
    e.set_track(&ids[1], TrackFields { volume_db: Some(-6.5), pan: Some(-0.2), ..Default::default() });
    e.set_track(&ids[3], TrackFields { volume_db: Some(1.5), pan: Some(0.3), ..Default::default() });
    e.set_track(&ids[4], TrackFields { mute: Some(true), ..Default::default() });
    e.set_send(&ids[3], &a, -8.0, false);
    e.set_send(&ids[3], &b, -14.0, true);
    e.set_send(&ids[4], &a, -20.0, false);
    let scenes: Vec<String> = ["Intro", "Verse", "Chorus", "", "Drop"].iter().map(|n| e.add_scene(n, None, true)).collect();
    let clips = [(0, 0, "Kick Loop"), (0, 1, "Beat A"), (0, 2, "Beat B"), (0, 4, "Break"), (1, 1, "Bass Verse"), (1, 2, "Bass Chorus"),
        (3, 2, "Hook"), (3, 1, "Verse Vox"), (4, 2, "Chug"), (5, 0, "Pad Swell"), (5, 4, "Riser")];
    for (i, (t, s, n)) in clips.into_iter().enumerate() { e.add_slot_clip(NewSlotClip::audio(&ids[t], &scenes[s], &format!("d{i}"), 96000.0 * 2.0, n), true); }
    // An arrangement too: four bars of drums, bass and a pad, in two sections (for Scenes from Sections).
    for (t, b, n) in [(0, "d1", "Beat"), (1, "d4", "Bass Line"), (5, "d9", "Pad")] {
        e.add_clip(NewClip { track: ids[t].clone(), tick: 0.0, blob: Some(b.into()), frames: 96000.0 * 8.0, name: n.into(), offset: 0.0, lane: None, ch: None }, true);
    }
    e.add_marker(0.0, "Intro");
    e.add_marker(4.0 * 3840.0, "Hook");
    e
}

/// Made-up waveforms for the demo's sounds: hits for drums, swells for pads, a busy line for the rest.
fn demo_peaks() -> std::collections::HashMap<String, project::Peaks> {
    let (fpp, count) = (256u32, 4 * 48000 / 256);
    (0..11).map(|i| {
        let data = (0..count).map(|k| {
            let t = k as f32 / count as f32;
            let beat = (t * 8.0).fract();
            let a = match i {
                0..=3 => (1.0 - beat).powi(6) * 0.95 + 0.05,
                9 | 10 => (t * std::f32::consts::PI).sin() * 0.7 + 0.05,
                _ => 0.35 + 0.3 * ((k as f32 * 0.37 + i as f32).sin() * (k as f32 * 0.051).cos()).abs(),
            };
            let v = (a.clamp(0.0, 1.0) * 127.0) as i8;
            (-v, v)
        }).collect();
        (format!("d{i}"), project::Peaks { rate: 48000, channels: 1, frames: 4 * 48000, levels: vec![project::PeakLevel { frames_per_peak: fpp, count: count as u32, data }] })
    }).collect()
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut path: Option<PathBuf> = None;
    let mut mixer_h: Option<f32> = None;
    let mut seconds: Option<f64> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--mixer" => mixer_h = it.next().and_then(|s| s.parse().ok()),
            "--seconds" => seconds = it.next().and_then(|s| s.parse().ok()),
            "--save-demo" => {
                let f = PathBuf::from(it.next().map(String::as_str).unwrap_or("Demo.togeda"));
                demo().save(&f, None, "Demo", 0.0, Default::default(), vec![])?;
                println!("saved {}", f.display());
                return Ok(());
            }
            s => path = Some(PathBuf::from(s)),
        }
    }
    let file = match &path {
        Some(p) => p.clone(),
        None => {
            // The demo goes through a file, as a real project does.
            let f = std::env::temp_dir().join(format!("togeda-session-demo-{}.togeda", std::process::id()));
            demo().save(&f, None, "Demo", 0.0, Default::default(), vec![])?;
            f
        }
    };
    let doc = Doc::open(&file, "me")?;
    application().run(move |cx: &mut App| {
        gpui_timeline::kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        let doc = cx.new(|_| doc);
        let mix = cx.new(|_| Mix::new());
        let demo = path.is_none();
        cx.open_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() }, move |window, cx| {
            let view = cx.new(|cx| {
                let mut v = SessionView::new(doc.clone(), mix.clone(), cx);
                if let Some(h) = mixer_h { v.set_mixer_height(h); }
                if demo { v.set_peaks(std::sync::Arc::new(std::sync::Mutex::new(demo_peaks()))); }
                v
            });
            if demo {
                // Something playing, something waiting, one solo, levels: what a jam looks like.
                let song = doc.read(cx).song.clone();
                mix.update(cx, |m, cx| {
                    m.set_transport(Transport { playing: true, pos: 48000.0 }, cx);
                    let s = &song.session.scenes;
                    m.launch(&song, &song.tracks[0].id, &s[1].id, cx);
                    m.launch(&song, &song.tracks[1].id, &s[1].id, cx);
                    m.launch(&song, &song.tracks[3].id, &s[2].id, cx);
                    m.set_transport(Transport { playing: true, pos: 48000.0 * 4.6 }, cx);
                    m.launch(&song, &song.tracks[5].id, &s[0].id, cx);
                    m.toggle_solo(&song.tracks[3].id, None, cx);
                    m.interface_pairs = 4; // as if the app reported an 8-in interface
                    let mut meters = std::collections::HashMap::new();
                    for (i, t) in song.tracks.iter().enumerate() { if i != 4 { meters.insert(t.id.clone(), (0.25 + i as f64 * 0.08, 0.2 + i as f64 * 0.07)); } }
                    meters.insert(song.returns[0].id.clone(), (0.12, 0.15));
                    meters.insert("master".into(), (0.6, 0.58));
                    m.set_meters(meters);
                });
            }
            let f = view.read(cx).focus_handle().clone();
            window.focus(&f, cx);
            view
        }).unwrap();
        if let Some(s) = seconds {
            let at = Instant::now() + Duration::from_secs_f64(s);
            cx.spawn(async move |cx| {
                while Instant::now() < at { cx.background_executor().timer(Duration::from_millis(100)).await; }
                let _ = cx.update(|cx| cx.quit());
            }).detach();
        }
        cx.activate(true);
    });
    Ok(())
}
