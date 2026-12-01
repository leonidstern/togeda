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
fn heartbeat_says_window_without_inbox() {
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Beat").unwrap();
    agents::heartbeat(&f.togeda, true);
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.togeda.parent().unwrap().join(".togeda-window")).unwrap()).unwrap();
    assert_eq!(v["inbox"], false);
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
