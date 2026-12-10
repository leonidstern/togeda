//! Kill and recover (Leo 2026-12-04, rec 5 of the open-source DAW testing survey; Ardour and Audacity test their
//! crash recovery by killing the program mid-work). A child process edits a project the way the window does: every
//! edit goes into the hidden copy of unsaved edits (now on this thread, now as the window's behind-thread job), and
//! every few edits File › Save. The test kills it with SIGKILL at a random moment, Save and copy writes included,
//! then checks what the next launch finds:
//!   - the .togeda opens, and holds at least every edit the child had said was saved;
//!   - the hidden copy, when there is one, opens and holds at least every edit the child had said was kept;
//!   - the launch knows it didn't quit cleanly, Recover is offered exactly when the copy holds edits the file
//!     doesn't, and Recover brings every one of them back (none lost, none twice);
//!   - the project goes on: the next round edits and is killed again on the same folder.
//!
//! Every edit moves the Pad clip one beat right, so the clip's place counts the edits a file holds.
//!
//!   KILL_ROUNDS=200 KILL_SEED=7 cargo test -p editor_core --test kill_recover -- --nocapture
#![cfg(unix)]
use editor_core::edit::{unsaved_path, EditDoc};
use editor_core::{bringin, crash, fixture};
use project::edit::Env;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CHILD: &str = "TOGEDA_KILL_CHILD";
const PPQ: f64 = 960.0;

/// Edits a file holds: how far Pad moved from where the fixture put it (beat 8).
fn edits_in(file: &Path) -> anyhow::Result<i64> {
    let doc = EditDoc::open_with(file, "check", Env::real())?;
    let s = doc.song().clips.iter().find(|c| c.name == "Pad").map(|c| c.span.s).ok_or_else(|| anyhow::anyhow!("no Pad clip"))?;
    Ok(((s - 8.0 * PPQ) / PPQ).round() as i64)
}

/// The child: edits forever, saying on stdout what is safely written ("kept n" once the copy holds edit n,
/// "saved n" once the file does). Never returns: the parent kills it.
fn child(file: &Path, data: &Path, seed: u64) -> ! {
    crash::start(data);
    crash::set_open(vec![file.to_path_buf()]);
    let mut doc = EditDoc::open(file, "anna").expect("the project opens");
    let pad = doc.song().clips.iter().find(|c| c.name == "Pad").unwrap().id.clone();
    let mut n = edits_in(file).unwrap();
    // A recovered copy may hold more than the file: start from what the doc holds.
    if let Some(c) = doc.song().clips.iter().find(|c| c.id == pad) { n = ((c.span.s - 8.0 * PPQ) / PPQ).round() as i64; }
    println!("@@ ready {n}");
    let mut rng = seed;
    loop {
        doc.move_clips(&[pad.clone()], 1.0, 0, false);
        n += 1;
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        if rng >> 62 == 0 {
            doc.save().expect("Save");
            println!("@@ saved {n}");
        } else if rng >> 63 == 0 {
            doc.keep().expect("keep");
            println!("@@ kept {n}");
        } else if let Some(job) = doc.save_job() {
            if job.run().expect("the behind-thread write") { println!("@@ kept {n}"); }
            doc.saved_behind(&job);
        }
    }
}

struct Said { saved: i64, kept: i64 }

/// One round: start the child, let it work `ms`, kill it, and read what it had said.
fn round(file: &Path, data: &Path, seed: u64, ms: u64) -> Said {
    let mut kid = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "kill_child", "--nocapture", "--test-threads=1"])
        .env(CHILD, format!("{}\n{}\n{seed}", file.display(), data.display()))
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(data.with_file_name("child.log")).map(Stdio::from).unwrap_or(Stdio::null()))
        .spawn()
        .unwrap();
    let out = kid.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) { if tx.send(line).is_err() { break; } }
    });
    let mut said = Said { saved: -1, kept: -1 };
    // Its lines start "@@ " (libtest's own "test kill_child ... " has no line end before the first of them).
    let take = |line: &str, said: &mut Said| {
        let Some(at) = line.find("@@ ") else { return };
        let mut w = line[at + 3..].split_whitespace();
        match (w.next(), w.next().and_then(|v| v.parse::<i64>().ok())) {
            (Some("ready"), Some(v)) => { said.saved = said.saved.max(v); said.kept = said.kept.max(v); }
            (Some("saved"), Some(v)) => { said.saved = v; said.kept = said.kept.max(v); }
            (Some("kept"), Some(v)) => said.kept = v,
            _ => {}
        }
    };
    // The clock starts when it's editing.
    let ready = Instant::now() + Duration::from_secs(30);
    loop {
        let Ok(line) = rx.recv_timeout(ready.saturating_duration_since(Instant::now())) else {
            let _ = kid.kill();
            panic!("the child didn't start editing: {}", std::fs::read_to_string(data.with_file_name("child.log")).unwrap_or_default());
        };
        take(&line, &mut said);
        if line.contains("@@ ready") { break; }
        if line.contains("panicked") || line.contains("FAILED") { panic!("the child failed: {line}"); }
    }
    let until = Instant::now() + Duration::from_millis(ms);
    let mut failed = None;
    while let Ok(line) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        if line.contains("panicked") || line.contains("FAILED") { failed.get_or_insert(line.clone()); }
        take(&line, &mut said);
    }
    unsafe { libc::kill(kid.id() as i32, libc::SIGKILL) };
    // Reaped: a zombie still counts as alive to the lock and the crash marker. It must have died of the kill: a child
    // that failed (a Save that panicked) or ended before it would leave the files as they were and pass for nothing.
    let status = kid.wait().expect("the child is reaped");
    use std::os::unix::process::ExitStatusExt;
    // Lines it wrote before it died still count (they were written after the work they name), and a panic there or in
    // its log (stderr) fails the round even when the kill came before it could exit.
    while let Ok(line) = rx.recv_timeout(Duration::from_millis(200)) {
        if line.contains("panicked") || line.contains("FAILED") { failed.get_or_insert(line.clone()); }
        take(&line, &mut said);
    }
    let _ = reader.join();
    let log = std::fs::read_to_string(data.with_file_name("child.log")).unwrap_or_default();
    if log.contains("panicked") { failed.get_or_insert_with(|| "a panic in its log".into()); }
    if failed.is_some() || status.signal() != Some(libc::SIGKILL) {
        panic!("the child failed or ended by itself ({status}) {}: {log}", failed.unwrap_or_default());
    }
    said
}

/// Not a test by itself: the child process `round` starts runs this.
#[test]
fn kill_child() {
    let Ok(args) = std::env::var(CHILD) else { return };
    let a: Vec<&str> = args.lines().collect();
    child(Path::new(a[0]), Path::new(a[1]), a[2].parse().unwrap());
}

#[test]
fn a_project_killed_at_any_moment_opens_and_recovers_every_edit_kept() {
    if std::env::var(CHILD).is_ok() { return; }
    let rounds: u64 = std::env::var("KILL_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
    let seed: u64 = std::env::var("KILL_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let file: PathBuf = fixture::make_project(dir.path(), "Killed").unwrap().togeda;
    let mut rng = seed;
    let (mut offered, mut mid_copy) = (0, 0);
    for r in 0..rounds {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let ms = 5 + (rng >> 33) % 400;
        let said = round(&file, &data, rng, ms);
        let ctx = format!("round {r} (seed {seed}, killed after {ms} ms; it had said saved {}, kept {})", said.saved, said.kept);

        // The file opens and holds every edit said saved.
        let in_file = edits_in(&file).unwrap_or_else(|e| panic!("{ctx}: the .togeda won't open: {e:#}"));
        assert!(in_file >= said.saved, "{ctx}: the file holds {in_file} edits, fewer than saved");
        // The copy, when there is one, opens and holds every edit said kept (unless a Save took them since).
        let copy = unsaved_path(&file);
        let in_copy = copy.exists().then(|| edits_in(&copy).unwrap_or_else(|e| panic!("{ctx}: the hidden copy won't open: {e:#}")));
        let safe = in_copy.unwrap_or(in_file).max(in_file);
        assert!(safe >= said.kept, "{ctx}: {safe} edits are on disk, fewer than kept");
        if dir.path().join("Killed").read_dir().unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with("-tmp") || e.file_name().to_string_lossy().ends_with(".tmp")) { mid_copy += 1; }

        // The next launch: it knows, offers Recover exactly when the copy is newer, and Recover brings it all back.
        assert!(crash::start(&data).is_some(), "{ctx}: the launch after a kill knows it didn't quit cleanly");
        crash::at_open(&file);
        let offer = crash::offer(&file);
        let newer = in_copy.is_some_and(|c| c > in_file);
        assert_eq!(offer.is_some(), newer, "{ctx}: Recover offered when the copy holds newer edits (file {in_file}, copy {in_copy:?})");
        let mut doc = EditDoc::open(&file, "anna").unwrap();
        if let Some(c) = offer {
            offered += 1;
            bringin::bring_in(&mut doc, &c).unwrap_or_else(|e| panic!("{ctx}: Recover failed: {e:#}"));
            doc.keep_unsaved().unwrap();
            crash::answered(&file, true, 0.0);
            let pad = doc.song().clips.iter().find(|c| c.name == "Pad").unwrap().span.s;
            let got = ((pad - 8.0 * PPQ) / PPQ).round() as i64;
            assert_eq!(got, in_copy.unwrap(), "{ctx}: Recover brings back every kept edit, none twice");
        }
        // Save what came back (the person picks Save), as the next round's start; a quit leaves no marker.
        doc.save().unwrap_or_else(|e| panic!("{ctx}: Save after the kill: {e:#}"));
        assert!(!copy.exists(), "{ctx}: Save takes the hidden copy away");
        crash::clean_quit();
        eprintln!("{ctx}: file {in_file}, copy {in_copy:?}");
    }
    eprintln!("{rounds} kills, Recover offered {offered} times, {mid_copy} killed mid-write");
    assert!(offered > 0, "some kill left edits only in the copy (else the rounds test nothing)");
}
