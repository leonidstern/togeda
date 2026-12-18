//! An agent saves the project's file while the editor has it open: the editor brings the edits in without losing its
//! own, and its save merges rather than overwrites.
use gpui_timeline::edit::EditDoc;
use gpui_timeline::{agents, fixture};
use project::edit::Env;

#[test]
fn agent_edit_comes_in_and_own_edit_survives() {
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Agents").unwrap();
    let mut window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let n = window.timeline().clip_count();

    // The agent deletes a clip and saves.
    let victim = agent.song().clips[0].id.clone();
    agent.delete(&[victim.clone()]);
    agent.save().unwrap();

    // Meanwhile the person moves another clip in the window (not saved yet).
    let other = window.song().clips.iter().find(|c| c.id != victim).unwrap().id.clone();
    window.move_clips(&[other.clone()], 1.0, 0, false);

    assert!(window.bring_in().unwrap(), "the agent's edit comes in");
    assert_eq!(window.timeline().clip_count(), n - 1);
    let moved = window.song().clips.iter().find(|c| c.id == other).unwrap().span.s;
    window.save().unwrap();

    // The file holds both.
    let re = EditDoc::open_with(&f.togeda, "x", Env::fixed(1_700_000_002_000.0)).unwrap();
    assert_eq!(re.timeline().clip_count(), n - 1);
    assert_eq!(re.song().clips.iter().find(|c| c.id == other).unwrap().span.s, moved);
    assert!(!window.bring_in().unwrap(), "nothing new the second time");
}

#[test]
fn heartbeat_says_window_with_inbox() {
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Beat").unwrap();
    agents::heartbeat(&f.togeda, true);
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.togeda.parent().unwrap().join(".togeda-window")).unwrap()).unwrap();
    assert_eq!(v["inbox"], true);
    assert_eq!(v["dirty"], true);
    assert_eq!(v["pid"].as_u64().unwrap() as u32, std::process::id());
    agents::heartbeat_end(&f.togeda);
    assert!(!f.togeda.parent().unwrap().join(".togeda-window").exists());
}

#[test]
fn agent_run_is_listed_and_reverts_keeping_later_changes() {
    use project::edit::agent_edits::agent_edits;
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Revert").unwrap();
    let mut window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let n = window.timeline().clip_count();
    assert!(agent_edits(&window.ed.doc).is_empty());

    let ids: Vec<String> = agent.song().clips.iter().take(2).map(|c| c.id.clone()).collect();
    // The CLI names every commit of a run through the pre-commit hook (cli main.rs).
    let _name = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: Delete two clips"); true }));
    agent.ed.tx("Delete Clips", |e| e.soft_delete(&ids));
    agent.save().unwrap();
    assert!(window.bring_in().unwrap());
    assert_eq!(window.timeline().clip_count(), n - 2);

    let list = agent_edits(&window.ed.doc);
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].by.as_str(), list[0].what.as_str()), ("Claude", "Delete two clips"));

    // The person moves one of the other clips meanwhile; Revert must keep that.
    let other = window.song().clips.iter().find(|c| !ids.contains(&c.id)).unwrap().id.clone();
    window.move_clips(&[other.clone()], 1.0, 0, false);
    let moved = window.song().clips.iter().find(|c| c.id == other).unwrap().span.s;

    let edit = list[0].clone();
    let r = window.ed.tx("Revert Delete two clips", |e| e.revert_agent_edit(&edit).unwrap());
    assert!(r.put > 0, "{r:?}");
    assert_eq!(window.timeline().clip_count(), n, "both clips are back");
    assert_eq!(window.song().clips.iter().find(|c| c.id == other).unwrap().span.s, moved, "the person's move stays");
}

#[test]
fn before_hears_the_project_without_the_agents_run_and_leaves_the_doc_alone() {
    use gpui_timeline::panels::Doc;
    use project::edit::agent_edits::agent_edits;
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Before").unwrap();
    let window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let n = window.timeline().clip_count();
    let ids: Vec<String> = agent.song().clips.iter().take(2).map(|c| c.id.clone()).collect();
    let _name = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: Delete two clips"); true }));
    agent.ed.tx("Delete Clips", |e| e.soft_delete(&ids));
    agent.save().unwrap();
    let mut doc = Doc::new(window, "me".into());
    assert!(doc.edit.bring_in().unwrap());
    doc.changed_quiet();
    assert!(doc.heard_without().is_none(), "nothing compared yet");
    assert_eq!(doc.heard().1.clip_count(), n - 2);

    doc.hear_before = Some(agent_edits(&doc.edit.ed.doc)[0].id.clone());
    let (_, without) = doc.heard_without().expect("the project before the run");
    assert_eq!(without.clip_count(), n, "the engine hears both clips");
    assert_eq!(doc.edit.timeline().clip_count(), n - 2, "the person's own project is unchanged");
}

/// The runs going are one list for the whole process (agents::running, stop_all): tests that start runs take turns, else
/// one test's Quit would stop the other's run.
static RUNS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn a_run_is_waited_for_stopped_and_timed_out() {
    let _turn = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    let sh = |c: &str| { let mut x = std::process::Command::new("/bin/sh"); x.args(["-c", c]); x };
    let no = AtomicBool::new(false);
    assert_eq!(agents::run_command(sh("exit 3"), &no, Duration::from_secs(5)).code, Some(3));
    assert_eq!(agents::run_command(std::process::Command::new("/nonexistent/xyz"), &no, Duration::from_secs(5)).code, Some(127));
    let slow = agents::run_command(sh("sleep 5"), &no, Duration::from_millis(300));
    assert!(slow.timed_out && slow.code.is_none());
    let stop = AtomicBool::new(true);
    let r = agents::run_command(sh("sleep 5"), &stop, Duration::from_secs(5));
    assert!(r.stopped);
    stop.store(false, Ordering::SeqCst);
}

/// Whether a process is still there (a zombie waiting for its parent counts as gone).
fn running(pid: i32) -> bool {
    let out = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
    let st = String::from_utf8_lossy(&out.stdout).trim().to_string();
    !st.is_empty() && !st.starts_with('Z')
}

#[test]
fn quit_ends_a_run_and_everything_it_started() {
    let _turn = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};
    let tmp = tempfile::tempdir().unwrap();
    let pids = tmp.path().join("pids");
    // A run whose shell starts a child of its own (as Claude Code starts `togeda`), each keeping its pid.
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", &format!("sleep 60 & echo $! >> '{p}'; echo $$ >> '{p}'; echo \"$TOGEDA_SERVE_OWNER\" > '{p}.owner'; wait", p = pids.display())]);
    let run = std::thread::spawn(move || agents::run_command(cmd, &AtomicBool::new(false), Duration::from_secs(60)));
    let t = Instant::now();
    // The pids come before the owner line: wait for all three.
    let owner = tmp.path().join("pids.owner");
    while std::fs::read_to_string(&pids).map_or(0, |s| s.lines().count()) < 2 || std::fs::read_to_string(&owner).map_or(true, |s| !s.ends_with('\n')) { assert!(t.elapsed() < Duration::from_secs(10), "the run never started"); std::thread::sleep(Duration::from_millis(20)); }
    assert_eq!(std::fs::read_to_string(&owner).unwrap().trim(), std::process::id().to_string(), "a serve it starts knows Togeda as its owner");
    // The shell can write its pids before the thread that spawned it lists the run: wait for the listing too.
    while agents::running() < 1 { assert!(t.elapsed() < Duration::from_secs(10), "the run was never listed"); std::thread::sleep(Duration::from_millis(5)); }
    assert_eq!(agents::running(), 1);
    agents::stop_all();
    let ended = run.join().unwrap();
    assert!(ended.code.is_none() || ended.code != Some(0), "{ended:?}");
    let all: Vec<i32> = std::fs::read_to_string(&pids).unwrap().lines().map(|l| l.trim().parse().unwrap()).collect();
    let t = Instant::now();
    while all.iter().any(|&p| running(p)) { assert!(t.elapsed() < Duration::from_secs(3), "left running after Quit: {all:?}"); std::thread::sleep(Duration::from_millis(20)); }
    assert_eq!(agents::running(), 0);
}

#[test]
fn an_edit_knows_its_bars_its_new_tracks_and_plays_them_held_back_while_the_agent_works() {
    use editor_core::agent_places::{edit_adds, edit_places};
    use gpui_timeline::panels::Doc;
    use project::edit::agent_edits::agent_edits;
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Places").unwrap();
    let window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let clip = agent.song().clips[0].clone();
    let _name = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: batch of 2: mix Drums --volume -3; track Pad"); true }));
    agent.move_clips(&[clip.id.clone()], 4.0, 0, false);
    let track = agent.ed.tx("New track", |e| e.add_track("Pad", None, None));
    agent.save().unwrap();
    let mut doc = Doc::new(window, "me".into());
    assert!(doc.edit.bring_in().unwrap());
    doc.changed_quiet();
    let e = agent_edits(&doc.edit.ed.doc).remove(0);
    let places = edit_places(&doc.edit.ed, &e);
    assert!(places.iter().any(|p| p.track == clip.span.t && p.e > p.s && !p.whole), "{places:?}");
    let (tracks, _) = edit_adds(&doc.edit.ed, &e);
    assert!(tracks.contains(&track), "{tracks:?} vs {track}");
    assert!(editor_core::agent_places::edit_settings(&doc.edit.ed, &e).is_empty(), "a move sets no mix box");
    let said = editor_core::agent_say::say_edit(&e.what, Some(&doc.song));
    assert!(said.say.contains("dB"), "{}", said.say); // "Set Drums to −3 dB" (plainer words, Leo 2026-12-08)

    // Held: new things play muted for this person only, while the agent's runs keep coming.
    doc.held_for_test("Claude");
    let (heard, _) = doc.heard();
    assert!(heard.tracks.iter().find(|t| t.id == track).unwrap().mute, "the new track plays muted");
    assert!(!doc.song.tracks.iter().find(|t| t.id == track).unwrap().mute, "the project itself is untouched");
}

#[test]
fn the_track_an_agent_is_at_work_on_is_named_for_its_header() {
    use gpui_timeline::panels::Doc;
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Work").unwrap();
    let window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let mut doc = Doc::new(window, "me".into());
    assert!(doc.agent_at_work().is_empty(), "no agent at work: no wait line");
    let track = doc.song.tracks[1].id.clone();
    doc.cursor_for_test("Claude", 0.0, &track);
    let at = doc.agent_at_work();
    assert_eq!(at.get(&track).map(String::as_str), Some("Claude"), "{at:?}");
    assert_eq!(at.len(), 1, "only the track it is on");
}

#[test]
fn an_agents_mix_change_names_the_box_it_set() {
    use editor_core::agent_places::edit_settings;
    use project::edit::agent_edits::agent_edits;
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Mix").unwrap();
    let mut window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let t = agent.song().tracks[0].id.clone();
    let _name = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: mix Drums --volume -3"); true }));
    agent.ed.tx("Mix", |e| e.set_track(&t, project::edit::TrackFields { name: None, volume_db: Some(-3.0), pan: None, mute: None, color: None }));
    agent.save().unwrap();
    assert!(window.bring_in().unwrap());
    let e = agent_edits(&window.ed.doc).remove(0);
    assert_eq!(edit_settings(&window.ed, &e), vec![(t, "vol")]);
}

/// Makes a project with an agent's edits in it for looking at the Chat by hand: `AGENT_SHOT_DIR=… cargo test … -- --ignored`.
#[test]
#[ignore]
fn make_a_project_with_agent_edits_for_the_screenshot() {
    let Some(dir) = std::env::var_os("AGENT_SHOT_DIR") else { return };
    let f = fixture::make_project(std::path::Path::new(&dir), "Agents").unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let clip = agent.song().clips[0].id.clone();
    let track = agent.song().tracks[0].name.clone();
    let name = format!("Claude: batch of 2: mix {track} --volume -6; track Pad");
    let _n = agent.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&name); true }));
    agent.move_clips(&[clip], 8.0, 0, false);
    agent.ed.tx("New track", |e| e.add_track("Pad", None, None));
    agent.save().unwrap();
}

#[test]
fn what_an_ask_took_back_and_what_the_person_overwrote_is_not_left() {
    use project::edit::agent_edits::{agent_edits, what_is_left};
    use project::edit::TrackFields;
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Left").unwrap();
    let mut window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let t = agent.song().tracks[0].id.clone();
    let was = agent.song().tracks[0].volume_db;
    let name = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let n2 = name.clone();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&n2.lock().unwrap()); true }));
    let run = |agent: &mut EditDoc, what: &str, f: &dyn Fn(&mut EditDoc)| { *name.lock().unwrap() = format!("Claude: {what}"); f(agent); };
    run(&mut agent, "mix Bass --volume -6", &|a| a.ed.set_track(&t, TrackFields { volume_db: Some(was - 6.0), ..Default::default() }));
    run(&mut agent, "mix Bass --volume back", &|a| a.ed.set_track(&t, TrackFields { volume_db: Some(was), ..Default::default() }));
    run(&mut agent, "mix Bass --volume -3", &|a| a.ed.set_track(&t, TrackFields { volume_db: Some(was - 3.0), ..Default::default() }));
    run(&mut agent, "track Pad", &|a| { a.ed.add_track("Pad", None, None); });
    agent.save().unwrap();
    assert!(window.bring_in().unwrap());

    let es = agent_edits(&window.ed.doc);
    let left = |es: &[project::edit::agent_edits::AgentEdit], d: &EditDoc| -> Vec<(String, bool)> {
        es.iter().map(|e| e.what.clone()).zip(what_is_left(&d.ed.doc, es)).collect()
    };
    assert_eq!(left(&es, &window), vec![
        ("track Pad".to_string(), true),
        ("mix Bass --volume -3".to_string(), true),
        ("mix Bass --volume back".to_string(), false),
        ("mix Bass --volume -6".to_string(), false),
    ]);

    // The person sets the fader themselves: the agent's −3 dB no longer shows.
    window.ed.set_track(&t, TrackFields { volume_db: Some(was - 2.0), ..Default::default() });
    let now = left(&es, &window);
    assert_eq!(now[1], ("mix Bass --volume -3".to_string(), false));
    assert!(now[0].1, "the new track is still there");
}

#[test]
fn the_plug_in_values_an_ask_set_are_listed_with_what_they_were_until_someone_sets_them_again() {
    use project::edit::agent_edits::{agent_edits, params_left};
    use project::edit::NewFx;
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Knobs").unwrap();
    let mut window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let t = window.song().tracks[0].id.clone();
    window.ed.add_fx(&t, &NewFx { key: "eq1".into(), plugin: "AU:eq".into(), name: "EQ".into(), vendor: "Apple".into(), format: "AU".into(), inst: false }, true);
    window.ed.set_fx_param(&t, "eq1", "freq", 0.3, true);
    window.save().unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(|p| { p.modifier.set_message("Claude: fx Bass EQ freq"); true }));
    agent.ed.set_fx_param(&t, "eq1", "freq", 0.55, true);
    agent.ed.set_fx_param(&t, "eq1", "gain", 0.6, true);
    agent.save().unwrap();
    assert!(window.bring_in().unwrap());

    let es = agent_edits(&window.ed.doc);
    let got = params_left(&window.ed.doc, &es);
    assert_eq!(got.get(&("eq1".to_string(), "freq".to_string())), Some(&Some(0.3)));
    assert_eq!(got.get(&("eq1".to_string(), "gain".to_string())), Some(&None), "a value the ask found unset was nothing");

    // The person turns Freq themselves: it is theirs now.
    window.ed.set_fx_param(&t, "eq1", "freq", 0.4, true);
    let got = params_left(&window.ed.doc, &es);
    assert!(!got.contains_key(&("eq1".to_string(), "freq".to_string())));
    assert!(got.contains_key(&("eq1".to_string(), "gain".to_string())));
}

/// A run whose commits sit on both sides of another run's (same name, made twice) is read in the order things were
/// made: the run that put the volume back between them is what cancels out (CodeRabbit on #690).
#[test]
fn runs_are_read_in_the_order_their_commits_were_made() {
    use project::edit::agent_edits::{agent_edits, what_is_left};
    use project::edit::TrackFields;
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Order").unwrap();
    let mut window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let t = agent.song().tracks[0].id.clone();
    let (vol, pan) = (agent.song().tracks[0].volume_db, agent.song().tracks[0].pan);
    let name = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let n2 = name.clone();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&n2.lock().unwrap()); true }));
    let run = |agent: &mut EditDoc, what: &str, f: &dyn Fn(&mut EditDoc)| { *name.lock().unwrap() = format!("Claude: {what}"); f(agent); };
    run(&mut agent, "mix Bass", &|a| a.ed.set_track(&t, TrackFields { volume_db: Some(vol - 6.0), ..Default::default() }));
    run(&mut agent, "mix Bass --volume back", &|a| a.ed.set_track(&t, TrackFields { volume_db: Some(vol), ..Default::default() }));
    run(&mut agent, "mix Bass", &|a| a.ed.set_track(&t, TrackFields { pan: Some(pan + 0.5), ..Default::default() }));
    agent.save().unwrap();
    assert!(window.bring_in().unwrap());
    let es = agent_edits(&window.ed.doc);
    let left: Vec<(String, bool)> = es.iter().map(|e| e.what.clone()).zip(what_is_left(&window.ed.doc, &es)).collect();
    assert_eq!(left, vec![("mix Bass".to_string(), true), ("mix Bass --volume back".to_string(), false)]);
}

/// A track an ask made and deleted again (`delete_track` only marks it) leaves nothing to show (CodeRabbit on #690).
#[test]
fn a_track_made_and_deleted_in_one_ask_is_not_left() {
    use project::edit::agent_edits::{agent_edits, what_is_left};
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Gone").unwrap();
    let mut window = EditDoc::open_with(&f.togeda, "me", Env::fixed(1_700_000_000_000.0)).unwrap();
    let mut agent = EditDoc::open_with(&f.togeda, "agent", Env::fixed(1_700_000_001_000.0)).unwrap();
    let name = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let n2 = name.clone();
    let _s = agent.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&n2.lock().unwrap()); true }));
    *name.lock().unwrap() = "Claude: track Pad (re: comment c1)".into();
    let id = agent.ed.add_track("Pad", None, None);
    *name.lock().unwrap() = "Claude: delete Pad (re: comment c1)".into();
    agent.ed.delete_track(&id);
    agent.save().unwrap();
    assert!(window.bring_in().unwrap());
    let es = agent_edits(&window.ed.doc);
    assert_eq!(es.len(), 2);
    assert_eq!(what_is_left(&window.ed.doc, &es), vec![false, false]);
}

#[test]
fn a_run_ends_with_term_even_when_togeda_ignores_it() {
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};
    let _turn = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    // As in the app: TERM ignored in this process, which a child keeps through exec unless the run gives it back.
    let before = unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
    let tmp = tempfile::tempdir().unwrap();
    let pid_file = tmp.path().join("pid");
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", &format!("echo $$ > '{}'; exec sleep 60", pid_file.display())]);
    let run = std::thread::spawn(move || agents::run_command(cmd, &AtomicBool::new(false), Duration::from_secs(60)));
    let t = Instant::now();
    while std::fs::read_to_string(&pid_file).map_or(true, |s| s.trim().is_empty()) { assert!(t.elapsed() < Duration::from_secs(10), "the run never started"); std::thread::sleep(Duration::from_millis(20)); }
    std::thread::sleep(Duration::from_millis(100));
    let pid: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    unsafe { libc::kill(pid, libc::SIGTERM); }
    let t = Instant::now();
    while running(pid) { assert!(t.elapsed() < Duration::from_secs(2), "TERM didn't end the run: it kept the app's ignored TERM"); std::thread::sleep(Duration::from_millis(20)); }
    run.join().unwrap();
    unsafe { libc::signal(libc::SIGTERM, before); }
}
