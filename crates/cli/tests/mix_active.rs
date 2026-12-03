//! `togeda mix --active`: on and off switch a track's Make Inactive, a typo or Main is refused and changes nothing.
use std::process::{Command, Output};

const RS: &str = env!("CARGO_BIN_EXE_togeda");

fn run(home: &std::path::Path, args: &[&str]) -> Output {
    Command::new(RS).args(args).env("HOME", home).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_AGENT", "you").output().unwrap()
}

#[test]
fn active_off_and_on_switch_a_track_and_bad_values_are_refused() {
    let root = std::env::temp_dir().join(format!("togeda-mix-active-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let d = root.join("p");
    let d = d.to_str().unwrap();
    assert!(run(&root, &["new", d, "--name", "Active"]).status.success());
    assert!(run(&root, &["track", d, "Kick"]).status.success());

    let off = run(&root, &["mix", d, "Kick", "--active", "off"]);
    assert!(String::from_utf8_lossy(&off.stdout).contains("inactive"), "{off:?}");

    let typo = run(&root, &["mix", d, "Kick", "--active", "onn"]);
    assert!(!typo.status.success(), "a typo must fail");
    let main = run(&root, &["mix", d, "main", "--active", "off"]);
    assert!(!main.status.success(), "Main can't be made inactive");

    let on = run(&root, &["mix", d, "Kick", "--active", "on"]);
    assert!(on.status.success() && !String::from_utf8_lossy(&on.stdout).contains("inactive"), "{on:?}");
    let _ = std::fs::remove_dir_all(&root);
}
