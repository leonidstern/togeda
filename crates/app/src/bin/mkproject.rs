//! Writes a small made-up project folder (a .togeda and real WAV files in Audio Files) to open with gpui-timeline.
//! Usage: mkproject <dir> [name]
//!        mkproject <dir> --demo     (the Demo Song a first launch makes, editor_core::demo)
//!        mkproject <dir> --stress   (the Demo Song with real-world long names and many plug-ins, for visual checks)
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
    } else if name == "--stress" {
        stress(std::path::Path::new(&dir))?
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

/// The Demo Song with what real sessions have: long clip, section, return, scene and plug-in names, a dozen plug-ins on
/// a track and on Main, and session clips. For layout checks (`shots`): text that wraps, clips and cards that overflow.
fn stress(root: &std::path::Path) -> anyhow::Result<std::path::PathBuf> {
    use project::edit::{ClipFields, Editor, Env, NewFx};
    let file = editor_core::demo::create(root)?;
    let mut ed = Editor::open(&file, "gpui", Env::real())?;
    let fx = |key: &str, name: &str, vendor: &str| NewFx { key: key.into(), plugin: format!("stress.{key}"), name: name.into(), vendor: vendor.into(), format: "VST3".into(), inst: false };
    ed.tx("Stress", |e| {
        let song = e.song();
        let id = |n: &str| song.tracks.iter().find(|t| t.name == n).map(|t| t.id.clone()).unwrap_or_default();
        let (vocals, bass) = (id("Vocals"), id("Bass"));
        let main = song.main.as_ref().map(|t| t.id.clone()).or(song.master_id.clone()).unwrap_or_else(|| "master".into());
        let names = [("FabFilter Pro-Q 4", "FabFilter"), ("CLA-2A Compressor / Limiter Stereo", "Waves Audio Ltd."),
            ("Soundtoys EchoBoy Jr.", "Soundtoys"), ("ValhallaVintageVerb", "Valhalla DSP, LLC"), ("UAD Pultec EQP-1A Program Equalizer", "Universal Audio, Inc."),
            ("Decapitator", "Soundtoys"), ("Pro-DS", "FabFilter"), ("Ozone 11 Imager", "iZotope"), ("Neutron 4 Transient Shaper", "iZotope"),
            ("H-Delay Hybrid Delay Stereo", "Waves Audio Ltd."), ("Little AlterBoy", "Soundtoys"), ("SPL Transient Designer Plus", "Plugin Alliance")];
        for (i, (n, v)) in names.iter().enumerate() { e.add_fx(&vocals, &fx(&format!("v{i}"), n, v), false); }
        for (i, (n, v)) in names.iter().take(6).enumerate() { e.add_fx(&main, &fx(&format!("m{i}"), n, v), false); }
        e.add_fx(&bass, &fx("b0", "Kontakt 7 Multi-Output (16 Stereo Outs) with a very long name", "Native Instruments GmbH"), false);
        for c in song.clips.iter().filter(|c| c.span.t == bass || c.span.t == vocals) {
            e.set_clip(&c.id, ClipFields { name: Some(format!("{} Comp Take 7 Final Final v3 (Edited, Tuned) 2026-11-28.wav", c.name)), ..Default::default() });
        }
        for m in song.markers.iter() {
            let long = format!("{} with Risers, Filter Sweep and the Big Drop @dark, sparse, only the pad and a far away vocal", m.name);
            e.rename_marker_typed(&m.id, &long);
        }
        e.add_return("Long Hall Reverb (Plate, Pre-Delay 1/16)");
        e.add_return("Slap Delay");
        for n in ["Breakdown with Half-Time Drums and Filtered Keys", "Drop", "Outro (Fade to Silence over Eight Bars)"] { e.add_scene(n, None, false); }
    });
    ed.commit();
    let parts = project::file::read_parts(&file)?;
    let at = ed.now();
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Demo Song"), at, std::collections::BTreeMap::new(), vec![])?;
    Ok(file)
}
