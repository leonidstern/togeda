//! `togeda new` stamps its commit with the time, as every other run does: the Chat's card for it says when.
use std::process::Command;

const RS: &str = env!("CARGO_BIN_EXE_togeda");

#[test]
fn a_new_project_s_agent_edit_carries_the_time_it_was_made() {
    let root = std::env::temp_dir().join(format!("togeda-new-time-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let d = root.join("p");
    let r = Command::new(RS).args(["new", d.to_str().unwrap(), "--name", "Spot"]).env("HOME", &root).env("TOGEDA_NO_WINDOW", "1")
        .env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_AGENT", "Claude").output().unwrap();
    assert!(r.status.success(), "{r:?}");
    let parts = togeda_project::read_parts(&d.join("p.togeda")).unwrap();
    let doc = loro::LoroDoc::new();
    doc.import(&parts.song).unwrap();
    let edits = togeda_project::edit::agent_edits::agent_edits(&doc);
    let made = edits.iter().find(|e| e.what.to_lowercase().starts_with("new")).expect("the new run is an agent edit");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as f64;
    assert!((now - made.at).abs() < 600_000.0, "made {} ms ago", now - made.at);
    let _ = std::fs::remove_dir_all(&root);
}
