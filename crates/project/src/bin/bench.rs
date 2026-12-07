//! cargo run --release --bin bench -- [file.togeda] [runs=5]
//! cargo run --release --bin bench -- --tempo [file.togeda] [edits=30]: what one tempo change costs.
//! cargo run --release --bin bench -- --edit [file.togeda] [edits=30]: what one edit costs (write, re-read, timeline, save).
//! cargo run --release --bin bench -- --dup [file.togeda] [runs=5]: what Duplicate Track costs (copy, re-read).
//! cargo run --release --bin bench -- --history [file.togeda] [edits=2000]: save and open once the history is long, then
//!   100 agent runs on top and the walk an agent feature makes over it (`agents:` line).
//! cargo run --release --bin bench -- --leak [file.togeda]: memory that grows with more of the same (open, undo/redo).
//! Cold open = read zip + import Loro snapshot + build Project. Peak RSS = VmHWM (Linux) / ru_maxrss (mac).
use std::{path::PathBuf, time::Instant};
fn peak_rss_mb() -> f64 {
    if let Ok(s) = std::fs::read_to_string("/proc/self/status") {
        if let Some(l) = s.lines().find(|l| l.starts_with("VmHWM:")) {
            return l.split_whitespace().nth(1).and_then(|k| k.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
        }
    }
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    let r = u.ru_maxrss as f64;
    if cfg!(target_os = "macos") { r / 1048576.0 } else { r / 1024.0 }
}
fn rss_mb() -> f64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())).unwrap_or(0.0) / 1024.0
}
fn ms(t: Instant) -> f64 { t.elapsed().as_secs_f64() * 1000.0 }
fn med(v: &mut Vec<f64>) -> f64 { v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v[v.len() / 2] }

/// One edit the way the editor's window does it after a drag: move a clip (one undo step), read the song again,
/// build the timeline view, save the file. Medians over `edits` moves of different clips.
fn dup_bench(path: PathBuf, runs: usize) {
    use togeda_project::edit::{Editor, Env};
    let mut ed = Editor::open(&path, "bench", Env::real()).expect("open");
    // Only tracks Duplicate Track copies (they hold clips: not groups, VCAs or returns).
    let song = ed.song();
    let ids: Vec<String> = song.tracks.iter().filter(|t| !t.group && !t.vca && song.clips.iter().any(|c| c.span.t == t.id)).map(|t| t.id.clone()).collect();
    drop(song);
    if ids.is_empty() { eprintln!("bench --dup needs a project with a track that holds clips"); std::process::exit(2); }
    for i in 0..runs {
        let id = ids[i % ids.len()].clone();
        let t = Instant::now();
        let made = ed.tx("Duplicate Track", |e| e.duplicate_tracks(std::slice::from_ref(&id)));
        let copy = ms(t);
        if made.is_empty() { eprintln!("bench --dup: {id} wasn't copied"); std::process::exit(1); }
        let t = Instant::now();
        let _ = ed.song();
        println!("duplicate {}: copy {copy:.1} ms, read after {:.1} ms", i + 1, ms(t));
    }
}

fn edit_bench(path: PathBuf, edits: usize) {
    use togeda_project::edit::{clips::Move, Editor, Env};
    let mut ed = Editor::open(&path, "bench", Env::real()).expect("open");
    let rss_open = rss_mb();
    let ids: Vec<String> = ed.song().clips.iter().map(|c| c.id.clone()).collect();
    let (rss_read, peak_read) = (rss_mb(), peak_rss_mb());
    if ids.is_empty() || edits == 0 { eprintln!("bench --edit needs a project with a clip and at least one edit"); std::process::exit(2); }
    let out = std::env::temp_dir().join(format!("togeda-bench-{}.togeda", std::process::id()));
    let (mut write, mut read, mut view, mut save, mut all) = (vec![], vec![], vec![], vec![], vec![]);
    for i in 0..edits {
        let song = ed.song();
        let c = song.clips.iter().find(|c| c.id == ids[(i * 97) % ids.len()]).expect("clip");
        let mv = Move { id: c.id.clone(), span: togeda_project::types::Span { s: c.span.s + 960.0, ..c.span.clone() }, lane: None };
        drop(song);
        let t0 = Instant::now();
        ed.tx("Move Clips", |e| e.place_clips(vec![mv], false));
        write.push(ms(t0));
        let t = Instant::now();
        let song = ed.song();
        read.push(ms(t));
        let t = Instant::now();
        let tl = song.timeline();
        view.push(ms(t));
        let t = Instant::now();
        if std::env::var_os("BENCH_NOSAVE").is_none() { ed.save(&out, None, "bench", 0.0, Default::default(), vec![]).expect("save"); }
        save.push(ms(t));
        all.push(ms(t0));
        std::hint::black_box(tl);
    }
    let _ = std::fs::remove_file(&out);
    if rss_read > 0.0 { println!("memory: opened_mb={rss_open:.1} read_mb={rss_read:.1} peak_at_read_mb={peak_read:.1} after_edits_mb={:.1}", rss_mb()); }
    println!("edit: write_ms={:.2} read_ms={:.2} timeline_ms={:.2} save_ms={:.2} total_ms={:.2} peak_rss_mb={:.1}", med(&mut write), med(&mut read), med(&mut view), med(&mut save), med(&mut all), peak_rss_mb());
}

/// One tempo change the way the window does it: set the tempo, read the song again. Medians over `edits` changes.
fn tempo_bench(path: PathBuf, edits: usize) {
    use togeda_project::edit::{Editor, Env};
    let mut ed = Editor::open(&path, "bench", Env::real()).expect("open");
    let clips = ed.song().clips.len();
    let (mut write, mut read) = (vec![], vec![]);
    for i in 0..edits.max(1) {
        let t = Instant::now();
        ed.tx("Tempo", |e| e.set_tempo(100.0 + (i % 40) as f64, 0.0));
        write.push(ms(t));
        let t = Instant::now();
        std::hint::black_box(ed.song());
        read.push(ms(t));
    }
    println!("tempo: clips={clips} write_ms={:.2} read_ms={:.2}", med(&mut write), med(&mut read));
}

/// A project with a long history: `edits` clip moves, each its own Undo step (a long day's work, or an agent's
/// runs), then what saving and opening cost with all of it in the file. Medians of 5 saves and 5 opens.
fn history_bench(path: PathBuf, edits: usize) {
    use togeda_project::edit::{clips::Move, Editor, Env};
    let out = std::env::temp_dir().join(format!("togeda-bench-history-{}.togeda", std::process::id()));
    let mut ed = Editor::open(&path, "bench", Env::real()).expect("open");
    let ids: Vec<String> = ed.song().clips.iter().map(|c| c.id.clone()).collect();
    if ids.is_empty() || edits == 0 { eprintln!("bench --history needs a project with a clip and at least one edit"); std::process::exit(2); }
    let t = Instant::now();
    for i in 0..edits {
        let song = ed.song();
        let c = song.clips.iter().find(|c| c.id == ids[(i * 97) % ids.len()]).expect("clip");
        // Back and forth, so the project stays the same size while its history grows.
        let d = if (i / ids.len()) % 2 == 0 { 960.0 } else { -960.0 };
        let mv = Move { id: c.id.clone(), span: togeda_project::types::Span { s: (c.span.s + d).max(0.0), ..c.span.clone() }, lane: None };
        drop(song);
        ed.tx("Move Clips", |e| e.place_clips(vec![mv], false));
    }
    let made = ms(t);
    let (mut save, mut open, mut editor) = (vec![], vec![], vec![]);
    for _ in 0..5 {
        let t = Instant::now();
        ed.save(&out, None, "bench", 0.0, Default::default(), vec![]).expect("save");
        save.push(ms(t));
    }
    let file_mb = std::fs::metadata(&out).map_or(0.0, |m| m.len() as f64 / 1048576.0);
    for _ in 0..5 {
        let t = Instant::now();
        std::hint::black_box(togeda_project::open(&out).expect("open"));
        open.push(ms(t));
        let t = Instant::now();
        std::hint::black_box(Editor::open(&out, "bench", Env::real()).expect("open"));
        editor.push(ms(t));
    }
    let _ = std::fs::remove_file(&out);
    println!("history: edits={edits} made_ms={made:.0} save_ms={:.2} open_ms={:.2} editor_open_ms={:.2} file_mb={file_mb:.2} peak_rss_mb={:.1}", med(&mut save), med(&mut open), med(&mut editor), peak_rss_mb());
    agents_walk(&mut ed, &ids, &out);
}

/// What turning on an agent feature costs on that long history (Leo 2026-12-05, agents read on demand): 100 agent
/// runs of 5 commits each ("Claude: …", as `togeda` names them) on top, the file opened by another peer (this person's
/// window), then the walk over the history for agents' runs (`agent_edits`) and what of them still shows
/// (`what_is_left`, the Chat's check). Medians of 5.
fn agents_walk(ed: &mut togeda_project::edit::Editor, ids: &[String], out: &std::path::Path) {
    use togeda_project::edit::{agent_edits, clips::Move, Editor, Env};
    const RUNS: usize = 100;
    for r in 0..RUNS {
        // Named as `togeda` names its commits (cli project.rs: every commit of the run gets the message).
        let name = format!("Claude: Move Clips {}", r + 1);
        let msg = name.clone();
        let sub = ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&msg); true }));
        for k in 0..5 {
            let song = ed.song();
            let Some(c) = song.clips.iter().find(|c| c.id == ids[(r * 5 + k) * 31 % ids.len()]) else { continue };
            let mv = Move { id: c.id.clone(), span: togeda_project::types::Span { s: c.span.s + 960.0, ..c.span.clone() }, lane: None };
            drop(song);
            ed.tx(&name, |e| e.place_clips(vec![mv], false));
        }
        drop(sub);
    }
    ed.save(out, None, "bench", 0.0, Default::default(), vec![]).expect("save");
    let mine = Editor::open(out, "window", Env::real()).expect("open");
    let (mut read, mut left, mut found) = (vec![], vec![], 0);
    for _ in 0..5 {
        let t = Instant::now();
        let es = agent_edits::agent_edits(&mine.doc);
        read.push(ms(t));
        let t = Instant::now();
        std::hint::black_box(agent_edits::what_is_left(&mine.doc, &es));
        left.push(ms(t));
        found = es.len();
    }
    let _ = std::fs::remove_file(out);
    if found != RUNS { eprintln!("bench --history: found {found} agent runs, made {RUNS}"); std::process::exit(1); }
    println!("agents: runs={RUNS} read_ms={:.2} left_ms={:.2}", med(&mut read), med(&mut left));
}

/// Memory that grows (waste benches, Leo 2026-12-07): what the process's high-water mark gains from more of the same
/// work once warm. Opening and dropping the project 200 times, and 50 edits undone and redone 100 times; a flat line
/// (0 MB) means nothing is kept that should have gone. Peak, not current, memory: it reads the same on Linux and a Mac.
fn leak_bench(path: PathBuf) {
    use togeda_project::edit::{clips::Move, Editor, Env};
    let open = |n: usize| for _ in 0..n { std::hint::black_box(Editor::open(&path, "bench", Env::real()).expect("open")); };
    open(20);
    let a = peak_rss_mb();
    open(200);
    let open_growth = peak_rss_mb() - a;
    let mut ed = Editor::open(&path, "bench", Env::real()).expect("open");
    let ids: Vec<String> = ed.song().clips.iter().map(|c| c.id.clone()).take(50).collect();
    if ids.is_empty() { eprintln!("bench --leak needs a project with clips"); std::process::exit(2); }
    for id in &ids {
        let song = ed.song();
        let c = song.clips.iter().find(|c| &c.id == id).expect("clip");
        let mv = Move { id: c.id.clone(), span: togeda_project::types::Span { s: c.span.s + 960.0, ..c.span.clone() }, lane: None };
        drop(song);
        ed.tx("Move Clips", |e| e.place_clips(vec![mv], false));
    }
    let cycle = |ed: &mut Editor, n: usize| for _ in 0..n {
        while ed.undo().is_some() {}
        while ed.redo().is_some() {}
    };
    cycle(&mut ed, 10);
    let b = peak_rss_mb();
    cycle(&mut ed, 100);
    let undo_growth = peak_rss_mb() - b;
    println!("leak: open_growth_mb={open_growth:.1} undo_growth_mb={undo_growth:.1} peak_rss_mb={:.1}", peak_rss_mb());
}

fn main() {
    let mut a = std::env::args().skip(1).peekable();
    if a.peek().map(String::as_str) == Some("--leak") {
        a.next();
        let path = a.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/big.togeda"));
        return leak_bench(path);
    }
    if a.peek().map(String::as_str) == Some("--tempo") {
        a.next();
        let path = a.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/big.togeda"));
        return tempo_bench(path, a.next().and_then(|r| r.parse().ok()).unwrap_or(30));
    }
    if a.peek().map(String::as_str) == Some("--dup") {
        a.next();
        let path = a.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/big.togeda"));
        return dup_bench(path, a.next().and_then(|r| r.parse().ok()).unwrap_or(5));
    }
    if a.peek().map(String::as_str) == Some("--history") {
        a.next();
        let path = a.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/big.togeda"));
        return history_bench(path, a.next().and_then(|r| r.parse().ok()).unwrap_or(2000));
    }
    if a.peek().map(String::as_str) == Some("--edit") {
        a.next();
        let path = a.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/big.togeda"));
        return edit_bench(path, a.next().and_then(|r| r.parse().ok()).unwrap_or(30));
    }
    let path = a.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/big.togeda"));
    let runs: usize = a.next().and_then(|r| r.parse().ok()).unwrap_or(5);
    let mut times = vec![];
    let mut last = None;
    for i in 0..runs {
        let t = Instant::now();
        let p = togeda_project::open(&path).expect("open");
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("run {}: {:.1} ms{}", i + 1, ms, if i == 0 { " (cold)" } else { "" });
        times.push(ms);
        last = Some(p);
    }
    let p = last.unwrap();
    let mut s = times.clone(); s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("rust: tracks={} clips={} cold_ms={:.1} median_ms={:.1} peak_rss_mb={:.1}", p.tracks.len(), p.clip_count(), times[0], s[s.len() / 2], peak_rss_mb());
}
