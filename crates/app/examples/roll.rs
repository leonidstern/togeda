//! The piano roll on its own, for a look and for screenshots, on the made-up project's "Riff 1" (or a real project's
//! first MIDI clip). Usage: cargo run --example roll [project folder | file.togeda] [--seconds N] [--draw] [--fold notes]
//! Under Xvfb: `xvfb-run -s "-screen 0 1280x520x24" cargo run --example roll -- --seconds 6` and `import -window root x.png`.
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use gpui_timeline::panels::state::Doc;
use gpui_timeline::roll::{layout::Fold, RollView};
use gpui_timeline::{fixture, kit};
use project::types::Note;
use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args2 = args.clone();
    let seconds: f64 = args.iter().position(|a| a == "--seconds").and_then(|i| args.get(i + 1)?.parse().ok()).unwrap_or(0.0);
    let fold = args.iter().position(|a| a == "--fold").and_then(|i| args.get(i + 1)).map(|f| if f == "notes" { Fold::Notes } else { Fold::All });
    let path = args.iter().find(|a| !a.starts_with("--") && std::path::Path::new(a).exists()).map(std::path::PathBuf::from);
    let tmp = std::env::temp_dir().join(format!("togeda-roll-demo-{}", std::process::id()));
    let file = match &path {
        Some(p) => p.clone(),
        None => {
            std::fs::create_dir_all(&tmp)?;
            fixture::make_project(&tmp, "Roll Demo")?.togeda
        }
    };
    let mut doc = Doc::open(&file, "me")?;
    let clip = doc.song.clips.iter().find(|c| c.notes.is_some()).map(|c| c.id.clone()).ok_or_else(|| anyhow::anyhow!("no MIDI clip in the project"))?;
    if path.is_none() {
        // a bar of chords and a bass line on top of the riff, a few with a chance under 100 %
        let put: Vec<Note> = [(48, 0.0, 1920.0, 90), (55, 0.0, 1920.0, 70), (52, 0.0, 1920.0, 60), (50, 1920.0, 960.0, 100), (57, 1920.0, 960.0, 45), (45, 3840.0, 480.0, 120), (45, 4320.0, 480.0, 80), (47, 5760.0, 960.0, 110)]
            .iter()
            .enumerate()
            .map(|(i, (p, t, d, v))| Note { id: String::new(), p: *p, t: *t, d: *d, v: *v, lk: false, c: (i % 4 == 3).then_some(0.5), r: None, off: false, op: None })
            .collect();
        doc.edit.ed.tx("Demo Notes", |e| e.write_notes(&clip, &put, &[], true));
        // a bend up and back, and the mod wheel rising over the clip
        doc.edit.ed.tx("Demo Lanes", |e| {
            e.set_clip_cc(&clip, "pb", Some(&[(0.0, 0.5), (1440.0, 0.5), (1920.0, 0.85), (2400.0, 0.5), (5760.0, 0.5), (6240.0, 0.2), (6720.0, 0.5)]), false);
            e.set_clip_cc(&clip, "1", Some(&[(0.0, 0.1), (3840.0, 0.6), (7680.0, 0.95)]), true)
        });
        doc.changed_quiet();
    }
    application().run(move |cx: &mut App| {
        kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1180.0), px(520.0)), cx);
        let doc = cx.new(|_| doc);
        cx.open_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() }, move |window, cx| {
            let args = args2.clone();
            let view = cx.new(|cx| {
                let mut v = RollView::new(doc.clone(), cx);
                v.set_clip(Some(clip.clone()), cx);
                if let Some(f) = fold { v.set_fold(f); }
                if let Some(l) = args.iter().position(|a| a == "--lanes").and_then(|i| args.get(i + 1)) {
                    v.set_lanes(l.split(',').filter_map(gpui_timeline::roll::ops::Shown::parse).collect());
                }
                if args.iter().any(|a| a == "--select") { v.select(doc.read(cx).song.clips.iter().find(|c| c.id == clip).and_then(|c| c.notes.as_ref()).map(|n| n.iter().step_by(3).map(|n| n.id.clone()).collect::<Vec<_>>()).unwrap_or_default()); }
                v
            });
            let f = view.read(cx).focus_handle().clone();
            window.focus(&f, cx);
            cx.new(|_| Root { view, scale: kit::theme::font_family() })
        }).unwrap();
        if seconds > 0.0 {
            let at = Instant::now() + Duration::from_secs_f64(seconds);
            cx.spawn(async move |cx| {
                while Instant::now() < at { cx.background_executor().timer(Duration::from_millis(100)).await; }
                let _ = cx.update(|cx| cx.quit());
            }).detach();
        }
        cx.activate(true);
    });
    Ok(())
}

struct Root { view: gpui::Entity<RollView>, scale: &'static str }
impl Render for Root {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        gpui::div().size_full().font_family(self.scale).line_height(gpui::relative(kit::theme::LEADING)).child(self.view.clone())
    }
}
