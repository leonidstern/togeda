//! Scripted 10 s of continuous scroll + zoom, then a one-line-per-metric report.
use crate::{BEATS_PER_BAR, Data, HEADER_W, RULER_H, TOOLBAR_H, TRACK_H, View, ZOOM_NOTCH, draw, rss};
use std::time::{Duration, Instant};

const RUN: f64 = 10.0;

pub struct Bench {
    spec: String,
    t0: Option<Instant>,
    collector: gpui::FrameTimingCollector,
}

fn tri(x: f64) -> f64 {
    // triangle wave 0..1..0 with period 1
    let f = x - x.floor();
    1.0 - (2.0 * f - 1.0).abs()
}

impl Bench {
    pub fn new(spec: String) -> Self {
        Self { spec, t0: None, collector: gpui::FrameTimingCollector::new() }
    }

    /// The view for this frame, or None once the 10 s are over.
    pub fn step(&mut self, data: &Data, vw: f32, vh: f32) -> Option<View> {
        let t0 = *self.t0.get_or_insert_with(Instant::now);
        let t = t0.elapsed().as_secs_f64();
        if t >= RUN {
            return None;
        }
        // Zoom swings between about 1 and 22 px per beat (1.28^-10 .. 1.28^2 of 12 px),
        // sweeping the whole project twice sideways and once top to bottom.
        let e = -4.0 + 6.0 * (2.0 * std::f64::consts::PI * t / 5.0).sin();
        let ppb = 12.0 * ZOOM_NOTCH.powf(e);
        let aw = (vw - HEADER_W) as f64;
        let centre = tri(t / 5.0) * data.end_beats;
        let max_y = (data.project.tracks.len() as f32 * TRACK_H - (vh - TOOLBAR_H - RULER_H)).max(0.0);
        Some(View {
            x_beats: centre - aw / 2.0 / ppb,
            y_px: tri(t / 10.0) as f32 * max_y,
            ppb,
            playhead: centre + t * 2.0 % BEATS_PER_BAR,
            launch_w: 0.0,
        })
    }

    pub fn finish(&mut self, data: &Data) {
        let frames = draw::FRAMES.lock().unwrap().clone();
        let first = draw::FIRST_FRAME.lock().unwrap().unwrap_or(f64::NAN);
        let mut paint: Vec<f64> = frames.iter().map(|f| f.1).collect();
        let mut gap: Vec<f64> = frames.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f64() * 1e3).collect();

        // GPUI's own profiler: Window::draw durations and the present cadence.
        let mut draws = vec![];
        let mut refresh = None;
        for ev in self.collector.collect_unseen() {
            if let gpui::FrameEvent::Draw(d) = ev {
                draws.push(d.draw_duration().as_secs_f64() * 1e3);
                refresh = refresh.or(d.refresh_interval);
            }
        }
        let budget_ms = refresh.map_or(1000.0 / 60.0, |r: Duration| r.as_secs_f64() * 1e3);
        let dropped = gap.iter().filter(|g| **g > budget_ms * 1.5).count();
        let pct = |v: &mut Vec<f64>, p: f64| -> f64 {
            if v.is_empty() {
                return f64::NAN;
            }
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v[((v.len() - 1) as f64 * p).round() as usize]
        };
        println!("--- bench {} ({} tracks, {} clips) ---", self.spec, data.project.tracks.len(), data.project.clip_count());
        println!("first frame      {:.0} ms after launch (end of first canvas paint)", first);
        println!("frames           {} in {:.0} s ({:.1} fps)", frames.len(), RUN, frames.len() as f64 / RUN);
        println!(
            "frame interval   p50 {:.1}  p95 {:.1}  max {:.1} ms (paint start to paint start)",
            pct(&mut gap, 0.5), pct(&mut gap, 0.95), pct(&mut gap, 1.0)
        );
        println!(
            "paint (CPU)      p50 {:.2}  p95 {:.2}  max {:.2} ms (our canvas closure)",
            pct(&mut paint, 0.5), pct(&mut paint, 0.95), pct(&mut paint, 1.0)
        );
        println!(
            "Window::draw     p50 {:.2}  p95 {:.2}  max {:.2} ms (GPUI profiler, {} frames)",
            pct(&mut draws, 0.5), pct(&mut draws, 0.95), pct(&mut draws, 1.0), draws.len()
        );
        println!(
            "dropped frames   {} (interval over {:.1} ms = 1.5 x {}{})",
            dropped,
            budget_ms * 1.5,
            if refresh.is_some() { "display refresh " } else { "60 Hz budget, refresh unknown " },
            format_args!("{:.1} ms", budget_ms)
        );
        println!("peak RSS         {:.0} MiB", rss::peak_mib());
        println!("renderer         {}", std::env::var("GPUI_BENCH_NOTE").unwrap_or_else(|_| "native GPU unless noted".into()));
    }
}
