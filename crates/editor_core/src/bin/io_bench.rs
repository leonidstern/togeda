//! What File › Export › AAF and opening an AAF or a DAWproject cost (bench gaps, Leo 2026-12-07 "do recs"), for
//! web/scripts/perf-native.mjs:
//!   io_bench <project.togeda> [file.dawproject]
//! On the project (the benches' big one, `mkproject --big`): the AAF's sequence (what plays where) and writing the file
//! with every clip's audio made up in memory (the app decodes it first; that part is the engine's, benched there),
//! then opening that AAF as a new project; with a .dawproject (perf-cli's `togeda export --dawproject`), opening it.
//! Medians of 3. One line:
//!   io: clips= aaf_sequence_ms= aaf_write_ms= aaf_mb= aaf_open_ms= dawproject_open_ms=
use editor_core::aaf::{self, sequence::Media};
use std::{path::PathBuf, sync::Arc, time::Instant};

fn ms(t: Instant) -> f64 { t.elapsed().as_secs_f64() * 1000.0 }
fn med(mut v: Vec<f64>) -> f64 { v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v[v.len() / 2] }

fn main() -> anyhow::Result<()> {
    let mut a = std::env::args().skip(1);
    let file = PathBuf::from(a.next().ok_or_else(|| anyhow::anyhow!("usage: io_bench <project.togeda> [file.dawproject]"))?);
    let daw = a.next().map(PathBuf::from);
    let tmp = std::env::temp_dir().join(format!("togeda-io-bench-{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    let ed = project::edit::Editor::open(&file, "bench", project::edit::Env::real())?;
    let song = (*ed.song()).clone();
    // Each file the clips play, 20 s of stereo made up (longer than any clip of the big project).
    let rate = song.rate as usize;
    let mut media = Media::default();
    for h in aaf::sequence::needs_files(&song) {
        let ch: Vec<f32> = (0..20 * rate).map(|i| (i as f32 * 0.01).sin() * 0.25).collect();
        media.pcm.insert(h, Arc::new(vec![ch.clone(), ch]));
    }
    let out = tmp.join("bench.aaf");
    let (mut seq_ms, mut write_ms, mut open_ms) = (vec![], vec![], vec![]);
    let mut size = 0;
    for i in 0..3 {
        let t = Instant::now();
        let seq = aaf::sequence::sequence(&song, &media, "Bench");
        seq_ms.push(ms(t));
        anyhow::ensure!(!seq.out.tracks.is_empty(), "the AAF has no tracks: {:?}", seq.report);
        let t = Instant::now();
        size = aaf::write_file(&seq, &out, &|| false)?;
        write_ms.push(ms(t));
        let root = tmp.join(format!("aaf-{i}"));
        std::fs::create_dir_all(&root)?;
        let t = Instant::now();
        let rep = aaf::import_new(&out, &root)?;
        open_ms.push(ms(t));
        anyhow::ensure!(rep.clips > 0, "the AAF opened with no clips: {}", rep.line());
    }
    let mut line = format!("io: clips={} aaf_sequence_ms={:.2} aaf_write_ms={:.2} aaf_mb={:.2} aaf_open_ms={:.2}", song.clips.len(), med(seq_ms), med(write_ms), size as f64 / 1048576.0, med(open_ms));
    if let Some(d) = daw {
        let mut v = vec![];
        for i in 0..3 {
            let root = tmp.join(format!("daw-{i}"));
            std::fs::create_dir_all(&root)?;
            let t = Instant::now();
            let rep = editor_core::dawproject::import_new(&d, &root)?;
            v.push(ms(t));
            anyhow::ensure!(rep.clips > 0, "the DAWproject opened with no clips: {}", rep.line());
        }
        line += &format!(" dawproject_open_ms={:.2}", med(v));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    println!("{line}");
    Ok(())
}
