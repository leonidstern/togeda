//! crates/cli/spec/project.md, part 1: the global rules (G-*), help, new, info, json, version(s), history, diff.
//! Part 2 (alt, fold, schema, guide, briefs, batch, window asks, track to tidy) is spec_project_2.rs.
//! Rules the code breaks today are `#[ignore = "gap …"]`; their assertions are the intended behavior.
#[path = "spec_project_common/mod.rs"]
mod common;
use common::*;
use serde_json::Value;

fn names(v: &Value) -> Vec<String> { v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect() }

// ---------------------------------------------------------------- Global: output, errors

// G-1
#[test]
fn plain_output_goes_to_stdout_and_a_failure_goes_to_stderr_with_its_code() {
    let sb = Sb::new("g1");
    let p = sb.new_project("p");
    let ok = sb.run(&["track", &p, "Kick"]).ok();
    assert!(ok.out.starts_with("track Kick") && ok.err.is_empty(), "{}", ok.all());
    let bad = sb.run(&["info", &sb.p("nothing")]);
    assert_eq!(bad.code, 3);
    assert!(bad.out.is_empty() && bad.err.contains("no project at"), "{}", bad.all());
    let usage = sb.run(&["nonsense"]);
    assert_eq!(usage.code, 2);
    assert!(usage.out.is_empty() && usage.err.contains("no command \"nonsense\""), "{}", usage.all());
    let failed = sb.run(&["rename", &p, "Kick", "Kick"]);
    assert_eq!(failed.code, 1);
    assert!(failed.out.is_empty() && !failed.err.is_empty());
}

// G-2
#[test]
fn json_wraps_a_read_without_changes_and_a_write_with_them() {
    let sb = Sb::new("g2");
    let p = sb.new_project("p");
    let w = sb.run(&["track", &p, "Kick", "--json"]).ok().json();
    assert_eq!(w["ok"], true);
    assert_eq!(w["command"], "track");
    assert!(w["result"].as_str().unwrap().starts_with("track Kick"));
    assert_eq!(w["changes"], serde_json::json!(["+ track Kick"]));
    let r = sb.run(&["info", &p, "--json"]).ok();
    assert_eq!(r.out.trim().lines().count(), 1, "one line");
    let j = r.json();
    assert_eq!(j["command"], "info");
    assert!(j.get("changes").is_none(), "a read adds no changes: {j}");
    // --json may stand anywhere in the line
    let first = sb.run(&["--json", "versions", &p]).ok().json();
    assert_eq!(first["ok"], true);
}

// G-3
#[test]
fn a_failure_under_json_is_an_envelope_with_its_code_and_exit_number() {
    let sb = Sb::new("g3");
    let p = sb.new_project("p");
    for (args, code, word) in [
        (vec!["info", "/no/such/project", "--json"], 3, "not_found"),
        (vec!["color", p.as_str(), "Audio 1", "99", "--json"], 2, "usage"),
        (vec!["rename", p.as_str(), "Audio 1", "Audio 1", "--json"], 1, "failed"),
    ] {
        let r = sb.run(&args);
        assert_eq!(r.code, code, "{}", r.all());
        let j = r.json();
        assert_eq!(j["ok"], false);
        assert_eq!(j["code"], word);
        assert!(j["error"].as_str().is_some_and(|e| !e.is_empty()));
        assert_eq!(j["command"], args[0]);
    }
}

// G-5
#[test]
fn usage_errors_exit_2() {
    let sb = Sb::new("g5");
    let p = sb.new_project("p");
    let unknown = sb.run(&["frobnicate"]).code(2);
    assert!(unknown.err.contains("no command \"frobnicate\": togeda help"), "{}", unknown.all());
    let noproj = sb.run(&["info"]).code(2);
    assert!(noproj.err.starts_with("usage: togeda info <project>"), "{}", noproj.all());
    sb.run(&["version", &p]).code(2);
    let bad = sb.run(&["color", &p, "Audio 1", "12"]).code(2);
    assert!(bad.err.starts_with("usage:"), "{}", bad.all());
    let flag = sb.run(&["diff", &p, "--since", "banana"]).code(2);
    assert!(flag.err.starts_with("--since:"), "{}", flag.all());
}

// G-6
#[test]
fn a_missing_thing_is_not_found_and_the_message_lists_what_is_there() {
    let sb = Sb::new("g6");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    let r = sb.run(&["color", &p, "kikc", "3"]).code(3);
    assert!(r.err.contains("no track \"kikc\"") && r.err.contains("1 Audio 1, 2 Kick"), "{}", r.all());
    let c = sb.run(&["rename", &p, "#nope", "X"]).code(3);
    assert!(c.err.contains("no clip"), "{}", c.all());
    sb.run(&["info", &sb.p("missing")]).code(3);
    let s = sb.run(&["section", &p, "Verse", "lock"]).code(3);
    assert!(!s.err.is_empty());
    let a = sb.run(&["info", &p, "--alt", "ghost"]).code(3);
    assert!(a.err.contains("no alternative \"ghost\""), "{}", a.all());
}

// G-7
#[test]
fn a_failed_write_saves_nothing_and_adds_no_backup() {
    let sb = Sb::new("g7");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    let (file, agents) = (sb.file(&p), sb.path("p/Backups/Agents"));
    let (before, files_before) = (std::fs::read(&file).unwrap(), tree(&sb.path("p")));
    sb.run(&["color", &p, "Nope", "3"]).code(3);
    sb.run(&["rename", &p, "Kick", "Kick"]).code(1);
    sb.run(&["route", &p, "Kick", "--output", "Kick"]).code(1);
    assert_eq!(std::fs::read(&file).unwrap(), before, "the file is byte-identical");
    assert_eq!(tree(&sb.path("p")), files_before, "no backup or other file added");
    assert_eq!(std::fs::read_dir(agents).unwrap().count(), 1);
}

// ---------------------------------------------------------------- Global: dry run

// G-8, G-9
#[test]
fn dry_run_on_a_write_prints_would_change_lines_and_writes_nothing() {
    let sb = Sb::new("g8");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    let (before, files) = (std::fs::read(sb.file(&p)).unwrap(), tree(&sb.path("p")));
    let add = sb.run(&["track", &p, "Hat", "--dry-run"]).ok();
    assert_eq!(add.out.trim(), "would change:\n+ track Hat", "{}", add.all());
    let ren = sb.run(&["rename", &p, "Kick", "Kick In", "--dry-run"]).ok();
    assert!(ren.out.contains("would change:") && ren.out.contains("~ ") && ren.out.contains("name: \"Kick\" → \"Kick In\""), "{}", ren.all());
    let del = sb.run(&["delete", &p, "Kick", "--dry-run"]).ok();
    assert!(del.out.contains("- track Kick"), "{}", del.all());
    let tempo = sb.run(&["tempo", &p, "98", "--dry-run"]).ok();
    assert!(tempo.out.contains("~ bpm: 120 → 98"), "{}", tempo.all());
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
    assert_eq!(tree(&sb.path("p")), files, "no backup, folder or file");
    assert_eq!(sb.tracks(&p), ["Audio 1", "Kick"]);
}

// G-8, G-9
#[test]
fn dry_run_with_json_carries_the_changes_and_a_dry_run_flag() {
    let sb = Sb::new("g9");
    let p = sb.new_project("p");
    let j = sb.run(&["track", &p, "Hat", "--dry-run", "--json"]).ok().json();
    assert_eq!(j["dryRun"], true);
    assert_eq!(j["changes"], serde_json::json!(["+ track Hat"]));
    assert!(j["result"].as_str().unwrap().starts_with("track Hat"));
    assert_eq!(sb.tracks(&p), ["Audio 1"]);
}

// G-8
#[test]
fn a_dry_run_that_would_change_nothing_says_so() {
    let sb = Sb::new("g8b");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    let r = sb.run(&["mix", &p, "Kick", "--volume", "0", "--dry-run"]).ok();
    assert!(r.out.trim() == "would change nothing", "{}", r.all());
}

// G-10
#[test]
fn dry_run_on_a_read_prints_would_change_nothing_not_its_answer() {
    let sb = Sb::new("g10");
    let p = sb.new_project("p");
    let r = sb.run(&["info", &p, "--dry-run"]).ok();
    assert_eq!(r.out.trim(), "would change nothing");
}

// G-11, NEW-10
#[test]
#[ignore = "gap NEW-10: `new --dry-run` makes the project"]
fn new_with_dry_run_creates_nothing() {
    let sb = Sb::new("g11new");
    let d = sb.p("p");
    let r = sb.run(&["new", &d, "--dry-run"]).ok();
    assert!(r.out.contains("would"), "{}", r.all());
    assert!(!sb.path("p").exists(), "nothing on disk");
}

// G-11, ALT-6
#[test]
#[ignore = "gap ALT-6: `alt new --dry-run` makes the alternative and prints \"would change nothing\""]
fn alt_new_with_dry_run_writes_nothing() {
    let sb = Sb::new("g11alt");
    let p = sb.new_project("p");
    let files = tree(&sb.path("p"));
    let r = sb.run(&["alt", &p, "new", "v2", "--dry-run"]).ok();
    assert!(r.out.contains("would"), "{}", r.all());
    assert_eq!(tree(&sb.path("p")), files);
}

// ---------------------------------------------------------------- Global: agent names and history

// G-12
#[test]
fn each_write_run_is_one_commit_named_agent_colon_command() {
    let sb = Sb::new("g12");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["track", &p, "Hi Hat"]).ok();
    sb.run(&["info", &p]).ok();
    let h = sb.history(&p);
    assert_eq!(h.len(), 3, "new + two writes; a read is no commit: {h:?}");
    assert!(h[0].ends_with("you: track \"Hi Hat\""), "words with spaces are quoted: {h:?}");
    assert!(h[1].ends_with("you: track Kick"), "{h:?}");
    assert!(h[2].contains("you: new") && !h[2].contains(&p), "the project path is left out: {h:?}");
}

// G-13
#[test]
fn the_agent_is_the_flag_then_the_env_then_agent_and_colons_become_spaces() {
    let sb = Sb::new("g13");
    let p = sb.new_project("p");
    sb.run(&["--agent", "Claude:x", "track", &p, "A"]).ok();
    sb.run(&["track", &p, "B", "--agent", "Anna"]).ok();
    sb.run_env(&["track", &p, "C"], &[("TOGEDA_AGENT", "Env\nName")]).ok();
    sb.run_env(&["track", &p, "D", "--agent", "   "], &[("TOGEDA_AGENT", "ignored")]).ok();
    let h = sb.history(&p).join("\n");
    assert!(h.contains("Claude x: track A"), "{h}");
    assert!(h.contains("Anna: track B"), "{h}");
    assert!(h.contains("Env Name: track C"), "{h}");
    assert!(h.contains("  agent: track D"), "a blank name is `agent`: {h}");
}

// G-14
#[test]
fn a_good_thread_id_is_added_to_the_commit_name_and_a_bad_one_ignored() {
    let sb = Sb::new("g14");
    let p = sb.new_project("p");
    sb.run_env(&["track", &p, "A"], &[("TOGEDA_THREAD", "abc_1-2")]).ok();
    sb.run_env(&["track", &p, "B"], &[("TOGEDA_THREAD", "a b")]).ok();
    sb.run_env(&["track", &p, "C"], &[("TOGEDA_THREAD", &"x".repeat(65))]).ok();
    let h = sb.history(&p);
    assert!(h.iter().any(|l| l.ends_with("you: track A (re: comment abc_1-2)")), "{h:?}");
    assert!(h.iter().any(|l| l.ends_with("you: track B")), "{h:?}");
    assert!(h.iter().any(|l| l.ends_with("you: track C")), "{h:?}");
}

// G-15
#[test]
fn a_long_commit_name_is_cut_to_1250_characters() {
    let sb = Sb::new("g15");
    let p = sb.new_project("p");
    sb.run(&["track", &p, &"n".repeat(2000)]).ok();
    let h = sb.history(&p);
    let name = h[0].split_once("  ").unwrap().1;
    assert_eq!(name.chars().count(), 1250, "{}", name.len());
}

// G-16
#[test]
fn an_agent_icon_is_stored_as_a_data_url_and_a_wrong_one_is_refused() {
    let sb = Sb::new("g16");
    let p = sb.new_project("p");
    let svg = sb.path("i.svg");
    std::fs::write(&svg, "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
    sb.run(&["--icon", svg.to_str().unwrap(), "track", &p, "A"]).ok();
    let meta = &sb.dump(&p)["song"]["meta"];
    assert!(meta["agentIcon:you"].as_str().unwrap().starts_with("data:image/svg+xml;base64,"), "{meta}");
    let txt = sb.path("i.txt");
    std::fs::write(&txt, "hi").unwrap();
    sb.run(&["--icon", txt.to_str().unwrap(), "track", &p, "B"]).code(2);
    let big = sb.path("big.svg");
    std::fs::write(&big, format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><!--{}--></svg>", "x".repeat(20_000))).unwrap();
    let toobig = sb.run(&["--icon", big.to_str().unwrap(), "track", &p, "C"]);
    assert_ne!(toobig.code, 0, "{}", toobig.all());
    assert!(toobig.err.contains("16 KB"), "{}", toobig.all());
    sb.run(&["--icon", &sb.p("gone.svg"), "track", &p, "D"]).code(3);
    assert_eq!(sb.tracks(&p), ["Audio 1", "A"], "nothing from the refused runs was saved");
}

// ---------------------------------------------------------------- Global: save, backups

// G-17
#[test]
fn a_write_that_changes_nothing_fails_and_saves_no_backup() {
    let sb = Sb::new("g17");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    let n = std::fs::read_dir(sb.path("p/Backups/Agents")).unwrap().count();
    let r = sb.run(&["rename", &p, "Kick", "Kick"]).code(1);
    assert!(r.err.contains("nothing changed (a protected track, or the same value)"), "{}", r.all());
    assert_eq!(std::fs::read_dir(sb.path("p/Backups/Agents")).unwrap().count(), n);
}

// G-18, G-19
#[test]
fn backups_agents_keeps_the_newest_20_and_backups_gets_one_copy_in_five_minutes() {
    let sb = Sb::new("g18");
    let p = sb.new_project("p");
    for i in 0..22 { sb.run(&["track", &p, &format!("x{i}")]).ok(); }
    let agents: Vec<String> = std::fs::read_dir(sb.path("p/Backups/Agents")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(agents.len(), 20, "{agents:?}");
    assert!(agents.iter().all(|n| n.starts_with("p ") && n.contains(" before you track x") && n.ends_with(".togeda")), "{agents:?}");
    assert!(!agents.iter().any(|n| n.ends_with("before you track x0.togeda")), "the oldest are gone");
    let copies: Vec<_> = std::fs::read_dir(sb.path("p/Backups")).unwrap().flatten().filter(|e| e.path().is_file()).collect();
    assert_eq!(copies.len(), 1, "one copy within five minutes");
}

// G-18
#[test]
fn a_backup_label_loses_forbidden_characters_and_is_cut_to_60() {
    let sb = Sb::new("g18b");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "a/b:c*d?e"]).ok();
    sb.run(&["track", &p, &"w".repeat(100)]).ok();
    let agents: Vec<String> = std::fs::read_dir(sb.path("p/Backups/Agents")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(agents.iter().any(|n| n.ends_with(" before you track a b c d e.togeda")), "{agents:?}");
    let long = agents.iter().find(|n| n.contains("before you track www")).expect("a long one");
    let label = long.split(" before ").nth(1).unwrap().trim_end_matches(".togeda");
    assert_eq!(label.chars().count(), 60, "{label}");
}

// G-20
#[test]
fn no_part_file_is_left_after_writes() {
    let sb = Sb::new("g20");
    let p = sb.new_project("p");
    for i in 0..3 { sb.run(&["track", &p, &format!("t{i}")]).ok(); }
    let t = tree(&sb.path("p"));
    assert!(!t.iter().any(|f| f.ends_with(".part")), "{t:?}");
    assert!(!t.iter().any(|f| f.ends_with(".lock")), "no lock left either: {t:?}");
}

// G-21
#[test]
fn a_backup_opened_as_the_project_is_written_in_place_and_never_handed_to_the_window() {
    let sb = Sb::new("g21");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    let backup = std::fs::read_dir(sb.path("p/Backups/Agents")).unwrap().flatten().next().unwrap().path();
    let win = FakeWindow::start(&sb.path("p"), true, |_, _| Some("ok".into()));
    let b = backup.to_str().unwrap();
    let before = sb.tracks(b);
    let r = sb.run_env(&["track", b, "FromBackup"], &[("TOGEDA_NO_WINDOW", "")]).ok();
    assert!(r.out.starts_with("track FromBackup"), "{}", r.all());
    assert!(!win.log().contains(&"togeda".to_string()), "the window got no song: {:?}", win.log());
    let after = sb.tracks(b);
    assert_eq!(after.len(), before.len() + 1, "{after:?}");
}

// ---------------------------------------------------------------- Global: locks and two runs

// G-23
#[test]
fn a_run_lock_of_a_dead_process_or_older_than_ten_minutes_is_stale_and_removed() {
    let sb = Sb::new("g23");
    let p = sb.new_project("p");
    let lock = format!("{}.run.lock", sb.file(&p).display());
    std::fs::write(&lock, dead_pid().to_string()).unwrap();
    sb.run(&["track", &p, "Dead"]).ok();
    assert!(!std::path::Path::new(&lock).exists(), "the stale lock is gone");
    // a lock of a live pid (this test) that is 11 minutes old
    std::fs::write(&lock, std::process::id().to_string()).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(11 * 60);
    std::fs::File::options().write(true).open(&lock).unwrap().set_modified(old).unwrap();
    sb.run(&["track", &p, "Old"]).ok();
    assert_eq!(sb.tracks(&p), ["Audio 1", "Dead", "Old"]);
}

// G-24
#[test]
#[ignore = "slow (30 s): the file lock is waited for 30 s before failing busy; no env var shortens it"]
fn a_save_while_another_holds_the_file_lock_fails_busy_with_try_again() {
    let sb = Sb::new("g24");
    let p = sb.new_project("p");
    let lock = format!("{}.lock", sb.file(&p).display());
    std::fs::write(&lock, std::process::id().to_string()).unwrap();
    let r = sb.run(&["track", &p, "A"]).code(5);
    assert!(r.err.contains("try again"), "{}", r.all());
    std::fs::remove_file(&lock).unwrap();
    assert_eq!(sb.tracks(&p), ["Audio 1"], "nothing saved");
    sb.run(&["track", &p, "A"]).ok();
}

// G-25
#[test]
fn four_write_runs_started_at_once_all_succeed_and_all_edits_are_in_the_file() {
    let sb = Sb::new("g25");
    let p = sb.new_project("p");
    let kids: Vec<_> = ["A", "B", "C", "D"].iter().map(|n| sb.command(&["track", &p, n], &[]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap()).collect();
    for k in kids { let o = k.wait_with_output().unwrap(); assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr)); }
    let mut t = sb.tracks(&p);
    t.sort();
    assert_eq!(t, ["A", "Audio 1", "B", "C", "D"]);
}

// ---------------------------------------------------------------- Global: sections locked from Claude

fn locked_project(sb: &Sb) -> (String, String) {
    let p = sb.new_project("p");
    let w = sb.wav("a.wav", 1.0, 100);
    sb.run(&["import", &p, &w, "--at", "1"]).ok();
    sb.run(&["section", &p, "1", "Verse"]).ok();
    sb.run(&["section", &p, "3", "Chorus"]).ok();
    sb.run(&["section", &p, "Verse", "lock"]).ok();
    (p, w)
}

// G-28
#[test]
fn a_write_into_locked_bars_fails_locked_and_saves_nothing() {
    let sb = Sb::new("g28");
    let (p, w) = locked_project(&sb);
    let before = std::fs::read(sb.file(&p)).unwrap();
    let r = sb.run(&["import", &p, &w, "--at", "1", "--track", "new"]).code(4);
    assert!(r.err.contains("bars 1-2 are locked from Claude") && r.err.contains("nothing saved"), "{}", r.all());
    let j = sb.run(&["import", &p, &w, "--at", "1", "--json"]).code(4).json();
    assert_eq!(j["code"], "locked");
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
}

// G-29
#[test]
fn a_section_that_is_deleted_moved_or_shortened_cannot_shrink_a_lock() {
    let sb = Sb::new("g29");
    let (p, _) = locked_project(&sb);
    sb.run(&["section", &p, "Verse", "delete"]).code(4);
    sb.run(&["section", &p, "Verse", "move", "--to", "end"]).code(4);
    sb.run(&["section", &p, "Chorus", "move", "--to", "Verse"]).code(4);
    let list = sb.run(&["section", &p, "list"]).ok().out;
    assert!(list.contains("Verse") && list.contains("locked from Claude"), "{list}");
}

// G-30
#[test]
#[ignore = "gap G-30: deleting a track whose clips sit in locked bars is not refused"]
fn deleting_a_track_with_a_clip_in_locked_bars_is_refused() {
    let sb = Sb::new("g30");
    let (p, _) = locked_project(&sb);
    sb.run(&["delete", &p, "a"]).code(4);
    assert!(sb.tracks(&p).contains(&"a".to_string()));
}

// G-31
#[test]
fn writes_outside_locked_bars_go_through() {
    let sb = Sb::new("g31");
    let (p, w) = locked_project(&sb);
    sb.run(&["track", &p, "New"]).ok();
    let r = sb.run(&["import", &p, &w, "--at", "5", "--track", "new"]).ok();
    assert!(r.out.contains("at 5.1.1"), "{}", r.all());
    sb.run(&["mix", &p, "New", "--volume", "-3"]).ok();
}

// G-32
#[test]
fn unlock_always_fails_locked() {
    let sb = Sb::new("g32");
    let (p, _) = locked_project(&sb);
    let r = sb.run(&["section", &p, "Verse", "unlock"]).code(4);
    assert!(r.err.contains("only they unlock it"), "{}", r.all());
    sb.run(&["section", &p, "Chorus", "unlock"]).code(4);
}

// G-33
#[test]
fn inside_a_batch_a_locked_line_fails_the_whole_batch() {
    let sb = Sb::new("g33");
    let (p, w) = locked_project(&sb);
    let line = format!("track Fine\nimport {w} --at 1 --track new");
    let r = sb.run(&["batch", &p, "--lines", &line]).code(4);
    assert!(r.err.contains("line 2") && r.err.contains("locked from Claude"), "{}", r.all());
    assert!(!sb.tracks(&p).contains(&"Fine".to_string()), "nothing saved");
    let ok = sb.run(&["batch", &p, "--lines", "track Fine"]).ok();
    assert!(ok.out.contains("track Fine"));
}

// ---------------------------------------------------------------- Global: project paths and links

// G-34
#[test]
fn a_project_is_a_folder_a_togeda_file_or_nothing() {
    let sb = Sb::new("g34");
    let p = sb.new_project("Demo");
    let by_folder = sb.info(&p);
    let by_file = sb.info(sb.file(&p).to_str().unwrap());
    assert_eq!(by_folder["project"], by_file["project"]);
    let r = sb.run(&["info", &sb.p("empty")]).code(3);
    assert!(r.err.contains("no project at") && r.err.contains("(a project folder or a .togeda file)"), "{}", r.all());
    // a folder whose file is named differently: the first .togeda by name
    std::fs::rename(sb.file(&p), sb.path("Demo/Other.togeda")).unwrap();
    assert_eq!(sb.info(&p)["project"], by_folder["project"]);
}

fn project_id(sb: &Sb, p: &str) -> String { sb.info(p)["project"].as_str().unwrap().to_string() }

// G-35
#[test]
fn project_links_find_the_folder_by_a_scan_of_the_song_roots() {
    let sb = Sb::new("g35scan");
    sb.run(&["new", &sb.p("Music/Togeda/Found")]).ok();
    let id = project_id(&sb, &sb.p("Music/Togeda/Found"));
    for link in [format!("togeda://project/{id}/whatever"), format!("togeda://project/{id}/"), format!("https://studio.togeda.app/p/{id}"), format!("http://localhost:5173/p/{id}"), format!("http://127.0.0.1:8080/p/{id}")] {
        let r = sb.run(&["info", &link, "--json"]).ok().result();
        assert_eq!(r["project"], id.as_str(), "{link}");
    }
}

// G-35
#[test]
fn project_links_find_the_folder_by_the_apps_index_first() {
    let sb = Sb::new("g35index");
    sb.run(&["new", &sb.p("elsewhere/Indexed")]).ok();
    let id = project_id(&sb, &sb.p("elsewhere/Indexed"));
    std::fs::create_dir_all(sb.path("data")).unwrap();
    std::fs::write(sb.path("data/song-folders.json"), serde_json::json!({ id.clone(): { "folder": "Indexed" } }).to_string()).unwrap();
    let (data, root) = (sb.p("data"), sb.p("elsewhere"));
    let r = sb.run_env(&["info", &format!("togeda://project/{id}/x"), "--json"], &[("DAW_BRIDGE_DATA", &data), ("TOGEDA_SONGS", &root)]).ok().result();
    assert_eq!(r["project"], id.as_str());
    // a newer copy of the same project that a scan would find first: the index still wins
    std::process::Command::new("cp").args(["-r", &sb.p("elsewhere/Indexed"), &sb.p("elsewhere/Zcopy")]).status().unwrap();
    let r2 = sb.run_env(&["info", &format!("https://studio.togeda.app/p/{id}"), "--json"], &[("DAW_BRIDGE_DATA", &data), ("TOGEDA_SONGS", &root)]).ok().result();
    assert!(r2["file"].as_str().unwrap().contains("/Indexed/"), "{}", r2["file"]);
    let scanned = sb.run_env(&["info", &format!("https://studio.togeda.app/p/{id}"), "--json"], &[("TOGEDA_SONGS", &root)]).ok().result();
    assert_eq!(scanned["project"], id.as_str(), "without the index a scan of TOGEDA_SONGS finds it");
}

// G-36
#[test]
#[ignore = "gap G-36: a link with no folder here exits 5 (busy) because its words say \"try again\""]
fn a_link_with_no_folder_here_is_not_found_and_says_to_open_it_in_the_app() {
    let sb = Sb::new("g36");
    let r = sb.run(&["info", "togeda://project/00000000-0000-4000-8000-0000000000aa/x"]).code(3);
    assert!(r.err.contains("open it in the Togeda app"), "{}", r.all());
}

// G-37
#[test]
#[ignore = "gap G-37: a share link exits 1, not 2"]
fn a_share_link_is_refused_as_usage() {
    let sb = Sb::new("g37");
    let r = sb.run(&["info", "https://studio.togeda.app/p/Some-Name/ABCDEFGHIJKLMNOP"]).code(2);
    assert!(r.err.contains("a share link for people, not a project link"), "{}", r.all());
}

// G-37
#[test]
fn a_malformed_link_is_not_found() {
    let sb = Sb::new("g37b");
    sb.run(&["info", "togeda://project/short"]).code(3);
    let share = sb.run(&["info", "https://studio.togeda.app/p/Some-Name/ABCDEFGHIJKLMNOP"]);
    assert!(share.err.contains("share link for people"), "the words are right even while the code is: {}", share.all());
}

// G-38
#[test]
fn alt_works_in_that_alternatives_file_and_an_unknown_name_is_not_found() {
    let sb = Sb::new("g38");
    let p = sb.new_project("p");
    sb.run(&["alt", &p, "new", "v2"]).ok();
    sb.run(&["track", &p, "OnlyV2", "--alt", "v2"]).ok();
    assert_eq!(sb.tracks(&p), ["Audio 1"], "Main is untouched");
    let alt = sb.run(&["info", &p, "--alt", "v2", "--json"]).ok().result();
    assert!(alt["file"].as_str().unwrap().ends_with("Alternatives/v2/v2.togeda"));
    assert_eq!(alt["tracks"].as_array().unwrap().len(), 2);
    let r = sb.run(&["info", &p, "--alt", "nope"]).code(3);
    assert!(r.err.contains("no alternative \"nope\"") && r.err.contains("v2"), "{}", r.all());
}

// ---------------------------------------------------------------- Global: the open window

fn count_tracks_in(bytes_file: &std::path::Path, sb: &Sb) -> usize { sb.tracks(bytes_file.to_str().unwrap()).len() }

// G-39, G-45
#[test]
fn a_heartbeat_older_than_4_seconds_or_with_a_dead_pid_is_ignored() {
    let sb = Sb::new("g39");
    let p = sb.new_project("p");
    let dir = sb.path("p");
    heartbeat(&dir, 10.0, std::process::id(), Some(true));
    sb.run_env(&["track", &p, "Stale"], &[("TOGEDA_NO_WINDOW", "")]).ok();
    assert!(sb.tracks(&p).contains(&"Stale".to_string()), "the run wrote the file itself");
    heartbeat(&dir, 0.0, dead_pid(), Some(true));
    sb.run_env(&["track", &p, "Dead"], &[("TOGEDA_NO_WINDOW", "")]).ok();
    assert!(sb.tracks(&p).contains(&"Dead".to_string()));
    assert!(!dir.join(".togeda-inbox").exists() || std::fs::read_dir(dir.join(".togeda-inbox")).unwrap().count() == 0, "nothing was put in the inbox");
}

// G-39
#[test]
fn togeda_no_window_means_no_window_at_all() {
    let sb = Sb::new("g39b");
    let p = sb.new_project("p");
    let win = FakeWindow::start(&sb.path("p"), true, |_, _| Some("ok".into()));
    sb.run(&["track", &p, "Direct"]).ok();
    assert!(win.log().is_empty(), "{:?}", win.log());
    assert!(sb.tracks(&p).contains(&"Direct".to_string()));
}

// G-40, G-41
#[test]
fn an_open_window_is_asked_to_flush_then_gets_the_new_file_and_the_run_does_not_write_it() {
    let sb = Sb::new("g40");
    let p = sb.new_project("p");
    let before = std::fs::read(sb.file(&p)).unwrap();
    let win = FakeWindow::start(&sb.path("p"), true, |_, _| Some("ok".into()));
    let r = sb.run_env(&["track", &p, "ViaWindow"], &[("TOGEDA_NO_WINDOW", "")]).ok();
    assert!(r.out.starts_with("track ViaWindow"), "{}", r.all());
    assert_eq!(win.log(), ["flush", "togeda"], "a flush first, then the song");
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before, "the window is the file's only writer: the run left it alone");
}

// G-41
#[test]
fn the_bytes_put_in_the_inbox_are_the_new_project_file() {
    let sb = Sb::new("g41");
    let p = sb.new_project("p");
    let file = sb.file(&p);
    let target = file.clone();
    let win = FakeWindow::start(&sb.path("p"), true, move |ext, bytes| {
        if ext == "togeda" { std::fs::write(&target, bytes).unwrap(); }
        Some("ok".into())
    });
    sb.run_env(&["track", &p, "Hat"], &[("TOGEDA_NO_WINDOW", "")]).ok();
    drop(win);
    assert_eq!(sb.tracks(&p), ["Audio 1", "Hat"], "{}", count_tracks_in(&file, &sb));
}

// G-42
#[test]
fn another_answer_from_the_window_fails_and_the_file_stays() {
    let sb = Sb::new("g42");
    let p = sb.new_project("p");
    let before = std::fs::read(sb.file(&p)).unwrap();
    let _win = FakeWindow::start(&sb.path("p"), true, |ext, _| Some(if ext == "togeda" { "the person is recording".into() } else { "ok".into() }));
    let r = sb.run_env(&["track", &p, "Nope"], &[("TOGEDA_NO_WINDOW", "")]).code(1);
    assert!(r.err.contains("Togeda has this project open and didn't take the edit: the person is recording"), "{}", r.all());
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
}

// G-44
#[test]
fn an_older_page_prints_one_warning_and_the_run_writes_the_file_itself() {
    let sb = Sb::new("g44");
    let p = sb.new_project("p");
    let _win = FakeWindow::start(&sb.path("p"), false, |_, _| Some("ok".into()));
    let r = sb.run_env(&["track", &p, "Direct"], &[("TOGEDA_NO_WINDOW", "")]).ok();
    assert_eq!(r.err.matches("WARNING").count(), 1, "{}", r.all());
    assert!(r.err.contains("older page"), "{}", r.all());
    assert_eq!(sb.tracks(&p), ["Audio 1", "Direct"]);
}

// ---------------------------------------------------------------- help

// HELP-1
#[test]
fn help_lists_every_command_then_the_notes() {
    let sb = Sb::new("help1");
    let a = sb.run(&[]).ok();
    let b = sb.run(&["help"]).ok();
    assert_eq!(a.out, b.out, "`togeda` and `togeda help` print the same");
    let lines: Vec<&str> = a.out.lines().collect();
    let cmds: Vec<&&str> = lines.iter().filter(|l| l.starts_with("togeda ")).collect();
    assert!(cmds.len() > 40, "{}", cmds.len());
    for word in ["new", "info", "track", "batch", "diff", "alt", "fold", "tidy", "mix-group"] {
        assert!(cmds.iter().any(|l| l.starts_with(&format!("togeda {word} "))), "no line for {word}");
    }
    for note in ["<project> is a project folder", "--alt", "--agent", "--dry-run", "--json", "4 locked, 5 busy", "--icon"] {
        assert!(a.out.contains(note), "the notes miss {note}");
    }
}

// HELP-2
#[test]
fn help_for_a_command_prints_its_usage_and_help_indented() {
    let sb = Sb::new("help2");
    let r = sb.run(&["help", "track"]).ok();
    let l: Vec<&str> = r.out.lines().collect();
    assert_eq!(l[0], "togeda track <project> <name> [--after <track>]");
    assert_eq!(l[1], "  a new audio track");
}

// HELP-3
#[test]
#[ignore = "gap HELP-3: `help <unknown>` exits 0"]
fn help_for_an_unknown_command_exits_2() {
    let sb = Sb::new("help3");
    let r = sb.run(&["help", "nope"]).code(2);
    assert!(r.err.contains("no command \"nope\": togeda help lists them all") || r.out.contains("no command \"nope\": togeda help lists them all"), "{}", r.all());
}

// HELP-4
#[test]
fn every_help_line_is_in_the_brief_copy_except_color() {
    let sb = Sb::new("help4");
    let copy = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/data/help.txt")).unwrap();
    let known: std::collections::HashSet<&str> = copy.lines().collect();
    for l in sb.run(&["help"]).ok().out.lines().filter(|l| l.starts_with("togeda ") && !l.starts_with("togeda color ")) {
        assert!(known.contains(l), "not in data/help.txt: {l}");
    }
}

// ---------------------------------------------------------------- new

// NEW-1, NEW-2
#[test]
fn new_makes_the_folder_with_its_subfolders_and_one_audio_track() {
    let sb = Sb::new("new1");
    let d = sb.p("My Song");
    let r = sb.run(&["new", &d, "--name", "Cool"]).ok();
    assert!(r.out.starts_with("Cool  120 BPM 4/4  ends 1.1.1"), "{}", r.all());
    assert!(r.out.contains("1 Audio 1  0.0 dB  pan 0"));
    for sub in ["Audio Files", "Bounced Files", "Backups", "My Song.togeda"] { assert!(sb.path(&format!("My Song/{sub}")).exists(), "{sub}"); }
    let i = sb.info(&d);
    assert_eq!(i["name"], "Cool");
    assert_eq!(i["bpm"], 120);
    assert_eq!(i["sig"], serde_json::json!([4, 4]));
    assert_eq!(i["returns"].as_array().unwrap().len(), 0);
    assert_eq!(sb.tracks(&d), ["Audio 1"]);
    let plain = sb.run(&["new", &sb.p("Plain")]).ok();
    assert!(plain.out.starts_with("Plain  120 BPM"), "the folder's name when there is no --name");
    // NEW-2
    let meta = sb.dump(&d)["song"]["meta"].clone();
    assert_eq!(meta["madeBy"], "you");
    let h = sb.history(&d);
    assert_eq!(h.len(), 1, "{h:?}");
    assert!(h[0].contains("(no time)") && h[0].ends_with("you: new Cool"), "{h:?}");
    assert_ne!(sb.info(&d)["project"], sb.info(&sb.p("Plain"))["project"], "each project has its own id");
}

// NEW-3
#[test]
#[ignore = "gap NEW-3: `new --json` prints plain text, not the envelope"]
fn new_with_json_answers_the_envelope_with_the_projects_json() {
    let sb = Sb::new("new3");
    let r = sb.run(&["new", &sb.p("p"), "--json"]).ok();
    let j = r.json();
    assert_eq!(j["command"], "new");
    assert_eq!(j["result"]["name"], "p");
    assert!(j["result"]["tracks"].is_array());
}

// NEW-4
#[test]
fn new_in_a_folder_that_has_a_project_fails_and_writes_nothing() {
    let sb = Sb::new("new4");
    let p = sb.new_project("p");
    let before = std::fs::read(sb.file(&p)).unwrap();
    let files = tree(&sb.path("p"));
    let r = sb.run(&["new", &p, "--name", "Again"]).code(1);
    assert!(r.err.contains("already has a project"), "{}", r.all());
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
    assert_eq!(tree(&sb.path("p")), files);
}

// NEW-5
#[test]
#[ignore = "gap NEW-5: `new` without a folder makes a project in the current folder"]
fn new_without_a_folder_is_usage() {
    let sb = Sb::new("new5");
    sb.run(&["new"]).code(2);
    assert!(std::fs::read_dir(sb.path("cwd")).unwrap().next().is_none(), "nothing made in the current folder");
}

// NEW-6
#[test]
fn a_folder_named_like_a_variant_of_a_sibling_is_refused_unless_forced() {
    let sb = Sb::new("new6");
    let p = sb.new_project("p");
    let r = sb.run(&["new", &sb.p("p 2")]).code(1);
    assert!(r.err.contains("togeda alt") && r.err.contains("new \"2\"") && r.err.contains("togeda version"), "{}", r.all());
    assert!(!sb.path("p 2").exists(), "nothing written");
    sb.run(&["new", &sb.p("Song")]).ok();
    sb.run(&["new", &sb.p("Song (Claude cut)")]).code(1);
    assert!(!sb.path("Song (Claude cut)").exists());
    sb.run(&["new", &sb.p("p 2"), "--force"]).ok();
    assert!(sb.file(&sb.p("p 2")).exists());
    let _ = p;
}

// NEW-7
#[test]
fn a_folder_the_app_keeps_for_one_of_its_projects_is_refused() {
    let sb = Sb::new("new7");
    std::fs::create_dir_all(sb.path("app")).unwrap();
    let kept = sb.p("Music/Togeda/Kept");
    std::fs::write(sb.path("app/song-folders.json"), serde_json::json!({ "11111111-1111-4111-8111-111111111111": { "folder": "Kept" } }).to_string()).unwrap();
    let app = sb.p("app");
    let r = sb.run_env(&["new", &kept], &[("TOGEDA_APP_DATA", &app)]).code(1);
    assert!(!r.err.is_empty(), "{}", r.all());
    assert!(!sb.path("Music/Togeda/Kept/Kept.togeda").exists());
    sb.run_env(&["new", &sb.p("Songs/Other")], &[("TOGEDA_APP_DATA", &app)]).ok();
}

fn template_source(sb: &Sb) -> String {
    let src = sb.new_project("src");
    let w = sb.wav("a.wav", 1.0, 100);
    sb.run(&["track", &src, "Kick"]).ok();
    sb.run(&["track", &src, "Snare"]).ok();
    sb.run(&["import", &src, &w, "--track", "Kick", "--at", "1"]).ok();
    sb.run(&["mix", &src, "Kick", "--volume", "-6", "--pan", "0.5"]).ok();
    sb.run(&["tempo", &src, "100"]).ok();
    sb.run(&["return", &src]).ok();
    sb.run(&["section", &src, "3", "Verse"]).ok();
    src
}

// NEW-8
#[test]
fn new_from_copies_tracks_returns_mix_and_tempo_but_no_clips() {
    let sb = Sb::new("new8");
    let src = template_source(&sb);
    let d = sb.p("copy");
    sb.run(&["new", &d, "--from", &src]).ok();
    let (a, b) = (sb.info(&src), sb.info(&d));
    assert_eq!(b["bpm"], 100);
    assert_eq!(b["sig"], a["sig"]);
    assert_ne!(a["project"], b["project"], "its own id");
    assert_eq!(b["returns"].as_array().unwrap().len(), 1);
    let kick = b["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Kick").unwrap();
    assert_eq!(kick["volumeDb"], -6.0);
    assert_eq!(kick["pan"], 0.5);
    assert!(kick["clips"].as_array().unwrap().is_empty(), "no clips");
    assert!(b["sections"].as_array().unwrap().is_empty(), "no sections without --sections");
    assert!(b["files"].as_array().unwrap().is_empty());
    assert_eq!(sb.history(&d).len(), 1, "a fresh history");
    let with = sb.p("copy2");
    sb.run(&["new", &with, "--from", &src, "--sections"]).ok();
    assert_eq!(sb.info(&with)["sections"].as_array().unwrap().len(), 1);
}

// NEW-8
#[test]
#[ignore = "gap NEW-8: `new --from` reorders tracks (a group moves above Audio 1) and drops VCAs"]
fn new_from_keeps_track_order_groups_and_vcas() {
    let sb = Sb::new("new8b");
    let src = sb.new_project("src");
    sb.run(&["track", &src, "Kick"]).ok();
    sb.run(&["track", &src, "Snare"]).ok();
    sb.run(&["group", &src, "Drums", "Kick,Snare"]).ok();
    sb.run(&["vca", &src, "Bus", "Audio 1"]).ok();
    let d = sb.p("copy");
    sb.run(&["new", &d, "--from", &src]).ok();
    assert_eq!(sb.tracks(&d), sb.tracks(&src));
}

// NEW-9
#[test]
#[ignore = "gap NEW-9: `new --from <missing>` fails but leaves the new empty folder"]
fn new_from_a_missing_project_is_not_found_and_leaves_nothing_behind() {
    let sb = Sb::new("new9");
    let d = sb.p("copy");
    sb.run(&["new", &d, "--from", &sb.p("nope")]).code(3);
    assert!(!sb.path("copy").exists());
}

// ---------------------------------------------------------------- info, json

// INFO-1
#[test]
fn info_prints_the_header_sections_tracks_clips_and_returns() {
    let sb = Sb::new("info1");
    let p = sb.new_project("p");
    let w = sb.wav("a.wav", 1.0, 100);
    sb.run(&["import", &p, &w, "--at", "1"]).ok();
    sb.run(&["section", &p, "1", "Verse"]).ok();
    sb.run(&["section", &p, "3", "Chorus"]).ok();
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["mix", &p, "Kick", "--volume", "-6", "--mute", "on"]).ok();
    sb.run(&["mix", &p, "a", "--active", "off"]).ok();
    sb.run(&["group", &p, "Drums", "Kick"]).ok();
    sb.run(&["midi-track", &p, "Keys"]).ok();
    sb.run(&["midi", &p, "Keys", "--at", "1", "--bars", "1", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#]).ok();
    sb.run(&["return", &p]).ok();
    let out = sb.run(&["info", &p]).ok().out;
    let l: Vec<&str> = out.lines().collect();
    assert!(l[0].starts_with("p  120 BPM 4/4  ends ") && l[0].ends_with(&sb.file(&p).to_string_lossy().to_string()), "{}", l[0]);
    assert_eq!(l[1], "sections: 1.1.1 Verse · 3.1.1 Chorus");
    assert!(l.contains(&"1 Audio 1  0.0 dB  pan 0"), "{out}");
    assert!(out.contains("a  inactive  0.0 dB  pan 0"), "{out}");
    assert!(out.contains("1.1.1-1.3.1  a  1s  #"), "a clip's line: {out}");
    assert!(out.contains("Drums  group (folded)  0.0 dB  pan 0") || out.contains("Drums  group  0.0 dB  pan 0"), "{out}");
    assert!(out.contains("Kick  in Drums  -6.0 dB  pan 0  muted"), "{out}");
    assert!(out.contains("Keys  MIDI") && out.contains("  1 notes  #"), "{out}");
    assert!(l.last().unwrap().starts_with("return Return  0.0 dB"), "{out}");
}

// INFO-1
#[test]
fn info_shows_the_plug_ins_scale_and_clip_flags_of_a_window_made_project() {
    let sb = Sb::new("info1b");
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/parity/midi.togeda");
    let out = sb.run(&["info", src]).ok().out;
    assert!(out.lines().next().unwrap().starts_with("midi  128 BPM 4/4  A Minor  ends 7.1.1"), "{out}");
    assert!(out.contains("2 Lead  MIDI lead  0.0 dB  pan 0  [Test Synth]"), "{out}");
    assert!(out.contains("1.1.1-3.1.1  Riff  8 notes  #"), "{out}");
    assert!(out.contains("Gtr A (gain)  1.875s  -3 dB  #") && out.contains("Gtr B  2s  muted  #"), "{out}");
}

// INFO-2
#[test]
fn info_with_json_is_the_same_object_as_json() {
    let sb = Sb::new("info2");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    let a = sb.run(&["info", &p, "--json"]).ok().result();
    let b = sb.run(&["json", &p]).ok().json();
    assert_eq!(a, b);
}

// INFO-3
#[test]
#[ignore = "gap INFO-3: VCAs, their members and mix groups are missing from info"]
fn info_shows_vcas_and_mix_groups() {
    let sb = Sb::new("info3");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["track", &p, "Snare"]).ok();
    sb.run(&["vca", &p, "Drum VCA", "Kick,Snare"]).ok();
    sb.run(&["mix-group", &p, "Vox", "Kick"]).ok();
    let out = sb.run(&["info", &p]).ok().out;
    assert!(out.contains("Drum VCA  VCA"), "{out}");
    assert!(out.contains("in VCA Drum VCA"), "{out}");
    assert!(out.contains("mix group Vox"), "{out}");
}

// INFO-4
#[test]
fn info_is_read_only_and_works_on_a_read_only_folder_and_on_a_backup() {
    use std::os::unix::fs::PermissionsExt;
    let sb = Sb::new("info4");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    let (before, files) = (std::fs::read(sb.file(&p)).unwrap(), tree(&sb.path("p")));
    sb.run(&["info", &p]).ok();
    sb.run(&["json", &p]).ok();
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
    assert_eq!(tree(&sb.path("p")), files, "no lock, no backup");
    let backup = std::fs::read_dir(sb.path("p/Backups/Agents")).unwrap().flatten().next().unwrap().path();
    sb.run(&["info", backup.to_str().unwrap()]).ok();
    let perms = std::fs::metadata(sb.path("p")).unwrap().permissions();
    std::fs::set_permissions(sb.path("p"), std::fs::Permissions::from_mode(0o555)).unwrap();
    let r = sb.run(&["info", &p]);
    std::fs::set_permissions(sb.path("p"), perms).unwrap();
    r.ok();
}

// JSON-1, JSON-2
#[test]
fn json_prints_the_project_as_pretty_json_with_its_parts() {
    let sb = Sb::new("json1");
    let p = sb.new_project("p");
    let w = sb.wav("a.wav", 1.0, 100);
    sb.run(&["import", &p, &w, "--at", "1"]).ok();
    sb.run(&["section", &p, "1", "Verse"]).ok();
    sb.run(&["return", &p]).ok();
    let r = sb.run(&["json", &p]).ok();
    assert!(r.out.lines().count() > 10, "pretty printed");
    let j = r.json();
    for k in ["project", "name", "file", "bpm", "sig", "scale", "end", "sections", "tracks", "returns", "main", "files"] { assert!(j.get(k).is_some(), "missing {k}"); }
    let t = &j["tracks"][1];
    for k in ["id", "name", "kind", "volumeDb", "pan", "mute", "out", "plugins", "clips", "automation"] { assert!(t.get(k).is_some(), "track misses {k}"); }
    assert!(t["clips"][0]["id"].is_string());
    assert_eq!(j["main"]["volumeDb"], 0);
    assert_eq!(j["files"].as_array().unwrap().len(), 1);
    assert_eq!(sb.run(&["json", &p, "--json"]).ok().result(), j);
}

// JSON-3
#[test]
#[ignore = "gap JSON-3: a track's VCA and mix group are missing from json"]
fn json_has_a_tracks_vca_and_mix_group() {
    let sb = Sb::new("json3");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["vca", &p, "Bus", "Kick"]).ok();
    sb.run(&["mix-group", &p, "Vox", "Kick"]).ok();
    let j = sb.run(&["json", &p]).ok().json();
    let tr = j["tracks"].as_array().unwrap();
    let kick = tr.iter().find(|t| t["name"] == "Kick").unwrap();
    assert!(kick["vcaOf"].is_string() || kick["vca"].is_string(), "{kick}");
    assert_eq!(kick["mixGroup"], "Vox");
    assert_eq!(tr.iter().find(|t| t["name"] == "Bus").unwrap()["vca"], true);
}

// ---------------------------------------------------------------- version, versions

// VER-1, VER-3
#[test]
fn version_adds_a_named_version_and_the_same_name_twice_makes_two() {
    let sb = Sb::new("ver1");
    let p = sb.new_project("p");
    let r = sb.run(&["version", &p, "before mixing"]).ok();
    assert_eq!(r.out.trim(), "saved version \"before mixing\"");
    sb.run(&["version", &p, "before mixing"]).ok();
    let v = sb.run(&["versions", &p, "--json"]).ok().result();
    let v = v.as_array().unwrap();
    assert_eq!(v.len(), 2);
    for x in v { assert_eq!(x["kind"], "named"); assert_eq!(x["by"], "agent:you"); assert_eq!(x["name"], "before mixing"); }
    assert_ne!(v[0]["id"], v[1]["id"]);
}

// VER-1
#[test]
fn a_version_name_is_cut_to_200_characters() {
    let sb = Sb::new("ver1b");
    let p = sb.new_project("p");
    sb.run(&["version", &p, &"v".repeat(300)]).ok();
    let v = sb.run(&["versions", &p, "--json"]).ok().result();
    assert_eq!(v[0]["name"].as_str().unwrap().chars().count(), 200);
}

// VER-2
#[test]
fn version_without_a_name_is_usage() {
    let sb = Sb::new("ver2");
    let p = sb.new_project("p");
    sb.run(&["version", &p]).code(2);
}

// VER-4
#[test]
#[ignore = "gap VER-4: `version --dry-run` says \"would change nothing\""]
fn version_with_dry_run_says_it_would_save_the_version_and_saves_nothing() {
    let sb = Sb::new("ver4");
    let p = sb.new_project("p");
    let r = sb.run(&["version", &p, "x", "--dry-run"]).ok();
    assert!(r.out.contains("version") && !r.out.contains("would change nothing"), "{}", r.all());
    assert!(sb.run(&["versions", &p]).ok().out.contains("no versions yet"));
}

// VERS-1, VERS-3
#[test]
fn versions_lists_newest_first_with_time_kind_name_and_author() {
    let sb = Sb::new("vers1");
    let p = sb.new_project("p");
    sb.run(&["version", &p, "first"]).ok();
    sb.run(&["version", &p, "second"]).ok();
    let out = sb.run(&["versions", &p]).ok().out;
    let l: Vec<&str> = out.lines().collect();
    assert_eq!(l.len(), 2);
    let re = |s: &str, n: &str| {
        let b = s.as_bytes();
        s.len() > 16 && b[4] == b'-' && b[7] == b'-' && b[10] == b' ' && b[13] == b':' && s[16..].starts_with(&format!("  named  {n}  (you)"))
    };
    assert!(re(l[0], "second") && re(l[1], "first"), "{out}");
    let j = sb.run(&["versions", &p, "--json"]).ok().result();
    let at: Vec<f64> = j.as_array().unwrap().iter().map(|x| x["at"].as_f64().unwrap()).collect();
    assert!(at[0] >= at[1]);
    for x in j.as_array().unwrap() { for k in ["id", "kind", "name", "at", "by"] { assert!(x.get(k).is_some()); } }
}

// VERS-2
#[test]
fn versions_with_none_says_how_to_save_one() {
    let sb = Sb::new("vers2");
    let p = sb.new_project("p");
    let r = sb.run(&["versions", &p]).ok();
    assert!(r.out.starts_with("no versions yet: togeda version <project> \"<name>\" saves one"), "{}", r.all());
}

// ---------------------------------------------------------------- history

// HIST-1, HIST-3
#[test]
fn history_lists_named_commits_newest_first_and_the_new_commit_has_no_time() {
    let sb = Sb::new("hist1");
    let p = sb.new_project("p");
    let first = sb.run(&["history", &p]).ok().out;
    assert!(first.trim().starts_with("(no time)") && first.contains("you: new p"), "{first}");
    sb.run(&["track", &p, "A"]).ok();
    sb.run(&["track", &p, "B"]).ok();
    let l = sb.history(&p);
    assert_eq!(l.len(), 3);
    assert!(l[0].ends_with("you: track B") && l[1].ends_with("you: track A") && l[2].starts_with("(no time)"), "{l:?}");
    let b = l[0].as_bytes();
    assert!(b[4] == b'-' && b[10] == b' ' && b[13] == b':' && b[16] == b':', "YYYY-MM-DD HH:MM:SS: {}", l[0]);
}

// HIST-2, HIST-3
#[test]
fn history_all_adds_unnamed_edits_and_a_window_made_project_has_no_named_edits() {
    let sb = Sb::new("hist2");
    let bare = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/parity/bare.togeda");
    assert_eq!(sb.run(&["history", bare]).ok().out.trim(), "no named edits");
    let all = sb.run(&["history", bare, "--all"]).ok().out;
    assert!(all.contains("(edit)"), "{all}");
}

// HIST-4
#[test]
#[ignore = "gap HIST-4: `history --json` result is one string, not a list"]
fn history_with_json_is_a_list_of_at_and_name_newest_first() {
    let sb = Sb::new("hist4");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "A"]).ok();
    let r = sb.run(&["history", &p, "--json"]).ok().result();
    let l = r.as_array().expect("a list");
    assert!(l[0]["name"].as_str().unwrap().ends_with("you: track A"));
    assert!(l[0].get("at").is_some());
}

// ---------------------------------------------------------------- diff

// DIFF-1, DIFF-7
#[test]
fn diff_shows_what_changed_in_the_newest_named_run_and_is_read_only() {
    let sb = Sb::new("diff1");
    let p = sb.new_project("p");
    assert_eq!(sb.run(&["diff", &p]).ok().out.trim(), "no changes");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["mix", &p, "Kick", "--volume", "-3"]).ok();
    let before = (std::fs::read(sb.file(&p)).unwrap(), tree(&sb.path("p")));
    let d = sb.run(&["diff", &p]).ok().out;
    assert!(d.contains("Kick") && d.contains("-3") && !d.contains("+ track"), "only the newest run: {d}");
    assert_eq!((std::fs::read(sb.file(&p)).unwrap(), tree(&sb.path("p"))), before);
}

// DIFF-2
#[test]
fn diff_runs_n_goes_back_n_named_runs() {
    let sb = Sb::new("diff2");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "A"]).ok();
    sb.run(&["track", &p, "B"]).ok();
    sb.run(&["track", &p, "C"]).ok();
    let one = sb.run(&["diff", &p]).ok().out;
    assert!(one.contains("+ track C") && !one.contains("+ track B"), "{one}");
    let two = sb.run(&["diff", &p, "--runs", "2"]).ok().out;
    assert!(two.contains("+ track C") && two.contains("+ track B") && !two.contains("+ track A"), "{two}");
}

// DIFF-2
#[test]
#[ignore = "gap DIFF-2: `diff --runs x` exits 1, not 2"]
fn diff_runs_with_a_non_number_is_usage() {
    let sb = Sb::new("diff2b");
    let p = sb.new_project("p");
    sb.run(&["diff", &p, "--runs", "x"]).code(2);
}

// DIFF-3
#[test]
fn diff_since_takes_an_age_or_a_time_and_nothing_else() {
    let sb = Sb::new("diff3");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "A"]).ok();
    sb.run(&["track", &p, "B"]).ok();
    for since in ["30s", "10m", "2h", "2000-01-01T00:00"] {
        let d = sb.run(&["diff", &p, "--since", since]).ok().out;
        assert!(d.contains("+ track A") && d.contains("+ track B"), "{since}: {d}");
    }
    let r = sb.run(&["diff", &p, "--since", "banana"]).code(2);
    assert!(r.err.starts_with("--since:"), "{}", r.all());
}

// DIFF-4
#[test]
fn diff_comment_with_an_unknown_id_is_not_found() {
    let sb = Sb::new("diff4");
    let p = sb.new_project("p");
    let r = sb.run(&["diff", &p, "--comment", "nope"]).code(3);
    assert!(r.err.contains("no comment \"nope\""), "{}", r.all());
}

// DIFF-4
#[test]
fn diff_comment_on_a_comment_without_heard_says_to_use_since() {
    let sb = Sb::new("diff4b");
    let fx = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/parity/comments.togeda");
    let list = sb.run(&["comments", fx, "--json"]).ok().result();
    let id = list.as_array().and_then(|a| a.first()).and_then(|c| c["id"].as_str()).expect("a comment in the fixture").to_string();
    let r = sb.run(&["diff", fx, "--comment", &id]);
    assert_ne!(r.code, 0, "{}", r.all());
    assert!(r.err.contains("--since"), "{}", r.all());
}

// DIFF-5
#[test]
fn diff_with_no_named_runs_fails_and_says_to_use_since() {
    let sb = Sb::new("diff5");
    let bare = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/parity/bare.togeda");
    let r = sb.run(&["diff", bare]);
    assert_ne!(r.code, 0);
    assert!(r.err.contains("no named runs in this project yet: use --since"), "{}", r.all());
}

// DIFF-6
#[test]
#[ignore = "gap DIFF-6: changes to mix groups, VCAs, Notes and versions show up as \"no changes\""]
fn diff_shows_mix_group_vca_notes_and_version_changes() {
    let sb = Sb::new("diff6");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["mix-group", &p, "Vox", "Kick"]).ok();
    assert!(!sb.run(&["diff", &p]).ok().out.contains("no changes"), "mix group");
    sb.run(&["vca", &p, "Bus", "Kick"]).ok();
    assert!(!sb.run(&["diff", &p]).ok().out.contains("no changes"), "vca");
    sb.run(&["brief", &p, "some notes"]).ok();
    assert!(!sb.run(&["diff", &p]).ok().out.contains("no changes"), "notes");
}
