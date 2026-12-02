//! Writes a small made-up project folder (a .togeda and real WAV files in Audio Files) to open with gpui-timeline.
//! Usage: mkproject <dir> [name]
//!        mkproject <dir> --demo     (the Demo Song a first launch makes, editor_core::demo)
//!        mkproject <dir> --big 100x50   (the benches' big project: tracks x clips of 2 s each, one made-up file; no
//!                                        audio, for edit, read and drawing costs; web/scripts/perf-native.mjs)
fn main() -> anyhow::Result<()> {
    let mut a = std::env::args().skip(1);
    let dir = a.next().ok_or_else(|| anyhow::anyhow!("usage: mkproject <dir> [name | --demo | --big TxC]"))?;
    let name = a.next().unwrap_or_else(|| "Viewer Demo".into());
    let file = if name == "--demo" {
        editor_core::demo::create(std::path::Path::new(&dir))?
    } else if name == "--big" {
        let dims = a.next().unwrap_or_else(|| "100x50".into());
        let (t, c) = dims.split_once('x').and_then(|(t, c)| Some((t.parse::<usize>().ok()?, c.parse::<usize>().ok()?))).ok_or_else(|| anyhow::anyhow!("--big TxC, such as 100x50"))?;
        big(std::path::Path::new(&dir), t, c)?
    } else {
        gpui_timeline::fixture::make_project(std::path::Path::new(&dir), &name)?.togeda
    };
    println!("{}", file.display());
    Ok(())
}

/// `tracks` tracks of `clips` clips each, two seconds long with a second between them, all playing one made-up file.
fn big(root: &std::path::Path, tracks: usize, clips: usize) -> anyhow::Result<std::path::PathBuf> {
    use project::edit::{Editor, Env, NewClip};
    let file = editor_core::projects::create(root, Some(&format!("Big {tracks}x{clips}")))?;
    let mut ed = Editor::open(&file, "bench", Env::real())?;
    let blob = "b".repeat(64);
    let rate = 48000.0;
    let tick_per_s = 960.0 * ed.song().bpm.max(1.0) / 60.0;
    ed.tx("Big project", |e| {
        let first: Vec<String> = e.song().tracks.iter().map(|t| t.id.clone()).collect();
        for i in 0..tracks {
            let id = match first.get(i) { Some(id) if i == 0 => id.clone(), _ => e.add_track(&format!("Track {}", i + 1), Some(project::next_color(i)), None) };
            for k in 0..clips {
                e.add_clip(NewClip::audio(&id, (k as f64 * 3.0 * tick_per_s).round(), &blob, 2.0 * rate, &format!("Clip {}.{}", i + 1, k + 1)), false);
            }
        }
    });
    let parts = project::file::read_parts(&file)?;
    let at = ed.now();
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Big"), at, Default::default(), vec![])?;
    Ok(file)
}
