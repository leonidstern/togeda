//! GPUI timeline spike: draws a Togeda project's arrangement natively.
//! Usage: gpui-timeline [file.togeda | synthetic:TxC] [--media DIR] [--seconds N]
//!        gpui-timeline --bench <file.togeda | synthetic:100x50> [--media DIR]
mod bench;
mod draw;
mod rss;

use gpui::{
    App, Bounds, Context, FontWeight, ScrollDelta, ScrollEvent, Window, WindowBounds,
    WindowOptions, canvas, div, point, prelude::*, px, size,
};
use gpui_platform::application;
use project::{Peaks, Project};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

pub static LAUNCH: OnceLock<Instant> = OnceLock::new();

pub const TOOLBAR_H: f32 = 40.0; // --spacing-bar
pub const RULER_H: f32 = 28.0;
pub const TRACK_H: f32 = 64.0; // --spacing-track
pub const HEADER_W: f32 = 184.0;
pub const BEATS_PER_BAR: f64 = 4.0;
pub const ZOOM_NOTCH: f64 = 1.28; // Leo: 1.28x per wheel notch
pub const MIN_PPB: f64 = 0.05;
pub const MAX_PPB: f64 = 400.0;

/// Everything the painter needs, shared cheaply with the canvas closure.
pub struct Data {
    pub project: Project,
    pub peaks: HashMap<String, Peaks>,
    /// Longest clip per track, so a visible-range search can start from a binary search.
    pub max_len: Vec<f64>,
    pub end_beats: f64,
}

#[derive(Clone, Copy)]
pub struct View {
    pub x_beats: f64,
    pub y_px: f32,
    pub ppb: f64,
    pub playhead: f64,
}

struct Timeline {
    data: Arc<Data>,
    view: View,
    bench: Option<bench::Bench>,
    quit_at: Option<Instant>,
}

impl Timeline {
    fn total_h(&self) -> f32 {
        self.data.project.tracks.len() as f32 * TRACK_H
    }
    fn clamp(&mut self, vh: f32) {
        let max_y = (self.total_h() - (vh - TOOLBAR_H - RULER_H)).max(0.0);
        self.view.y_px = self.view.y_px.clamp(0.0, max_y);
        self.view.x_beats = self.view.x_beats.max(-BEATS_PER_BAR);
        self.view.ppb = self.view.ppb.clamp(MIN_PPB, MAX_PPB);
    }
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vs = window.viewport_size();
        let (vw, vh) = (f32::from(vs.width), f32::from(vs.height));

        if let Some(b) = self.bench.as_mut() {
            if let Some(v) = b.step(&self.data, vw, vh) {
                self.view = v;
            } else {
                b.finish(&self.data);
                cx.quit();
            }
            self.clamp(vh);
            window.request_animation_frame();
        } else if let Some(q) = self.quit_at {
            if Instant::now() >= q {
                cx.quit();
            }
            window.request_animation_frame();
        }

        let data = self.data.clone();
        let view = self.view;
        let name = data.project.name.clone();
        let info = format!(
            "{} BPM   {} tracks   {} clips",
            data.project.bpm,
            data.project.tracks.len(),
            data.project.clip_count()
        );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(draw::hex(0x1c1c1e))
            .text_color(draw::hex(0xe5e5e7))
            .text_size(px(13.0))
            .child(
                div()
                    .h(px(TOOLBAR_H))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_3()
                    .bg(draw::hex(0x2c2c2e))
                    .border_b_1()
                    .border_color(draw::hex(0x000000))
                    .child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(div().text_color(draw::hex(0xa1a1a6)).child(info)),
            )
            .child(
                div()
                    .flex_1()
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                        let vs = window.viewport_size();
                        let d = match ev.delta {
                            ScrollDelta::Pixels(p) => p,
                            ScrollDelta::Lines(l) => point(px(l.x * 40.0), px(l.y * 40.0)),
                        };
                        let (dx, dy) = (f32::from(d.x), f32::from(d.y));
                        if ev.modifiers.platform || ev.modifiers.control {
                            // Zoom around the pointer: the beat under it stays put.
                            let mx = (f32::from(ev.position.x) - HEADER_W).max(0.0) as f64;
                            let notches = dy as f64 / 40.0;
                            let at = this.view.x_beats + mx / this.view.ppb;
                            this.view.ppb *= ZOOM_NOTCH.powf(notches);
                            this.view.ppb = this.view.ppb.clamp(MIN_PPB, MAX_PPB);
                            this.view.x_beats = at - mx / this.view.ppb;
                        } else {
                            let (dx, dy) = if ev.modifiers.shift { (dy, dx) } else { (dx, dy) };
                            this.view.x_beats -= dx as f64 / this.view.ppb;
                            this.view.y_px -= dy;
                        }
                        this.clamp(f32::from(vs.height));
                        cx.notify();
                    }))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                draw::paint_all(&data, view, bounds, window, cx);
                            },
                        )
                        .size_full(),
                    ),
            )
    }
}

fn load(spec: &str, media: Option<PathBuf>) -> anyhow::Result<(Data, Duration, Duration)> {
    let t0 = Instant::now();
    let (project, media_root) = if let Some(dims) = spec.strip_prefix("synthetic:") {
        let (t, c) = dims
            .split_once('x')
            .and_then(|(t, c)| Some((t.parse().ok()?, c.parse().ok()?)))
            .ok_or_else(|| anyhow::anyhow!("synthetic:TRACKSxCLIPS, e.g. synthetic:100x50"))?;
        (project::synthetic(t, c), media)
    } else {
        let p = Path::new(spec);
        let default_media = p.parent().map(|d| d.join("media"));
        (project::open(p)?, media.or(default_media))
    };
    let t_open = t0.elapsed();
    let t1 = Instant::now();
    let mut peaks = HashMap::new();
    if let Some(root) = media_root.as_deref() {
        for t in &project.tracks {
            for c in &t.clips {
                if let Some(h) = &c.hash {
                    if !peaks.contains_key(h) {
                        if let Some(pk) = project::peaks(root, h) {
                            peaks.insert(h.clone(), pk);
                        }
                    }
                }
            }
        }
    }
    let t_peaks = t1.elapsed();
    let max_len = project
        .tracks
        .iter()
        .map(|t| t.clips.iter().map(|c| c.len_beats).fold(0.0, f64::max))
        .collect();
    let end_beats = project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(|c| c.start_beats + c.len_beats))
        .fold(16.0, f64::max);
    Ok((Data { project, peaks, max_len, end_beats }, t_open, t_peaks))
}

fn main() -> anyhow::Result<()> {
    LAUNCH.set(Instant::now()).ok();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut spec = "synthetic:100x50".to_string();
    let mut bench = false;
    let mut media = None;
    let mut seconds = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--bench" => {
                bench = true;
                if let Some(s) = it.next() {
                    spec = s.clone();
                }
            }
            "--media" => media = it.next().map(PathBuf::from),
            "--seconds" => seconds = it.next().and_then(|s| s.parse::<f64>().ok()),
            "-h" | "--help" => {
                println!("gpui-timeline [file.togeda|synthetic:TxC] [--media DIR] [--seconds N]\ngpui-timeline --bench <file.togeda|synthetic:TxC> [--media DIR]");
                return Ok(());
            }
            s => spec = s.to_string(),
        }
    }

    let (data, t_open, t_peaks) = load(&spec, media)?;
    println!(
        "opened {spec}: {} tracks, {} clips, {} peak files; open {:.0} ms, peaks {:.0} ms",
        data.project.tracks.len(),
        data.project.clip_count(),
        data.peaks.len(),
        t_open.as_secs_f64() * 1e3,
        t_peaks.as_secs_f64() * 1e3
    );
    let data = Arc::new(data);

    application().run(move |cx: &mut App| {
        if bench {
            gpui::set_trace_enabled(true);
        }
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |_, cx| {
                cx.new(|_| Timeline {
                    view: View { x_beats: 0.0, y_px: 0.0, ppb: 12.0, playhead: 8.0 },
                    bench: bench.then(|| bench::Bench::new(spec.clone())),
                    quit_at: seconds.map(|s| Instant::now() + Duration::from_secs_f64(s)),
                    data,
                })
            },
        )
        .unwrap();
        cx.activate(true);
    });
    Ok(())
}
