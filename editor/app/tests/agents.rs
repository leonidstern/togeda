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
