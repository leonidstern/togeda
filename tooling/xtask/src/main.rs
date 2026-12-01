//! `cargo xtask <chore>`: the repo's chores in one place (docs/dev/native.md "Chores"). std only.
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const CHORES: &[(&str, &str)] = &[
    ("fixtures", "regenerate crates/fixtures (the TypeScript model's frozen answers) with Node"),
    ("tokens [--check]", "write design/tokens.json into theme.rs and theme.css, or fail if either was edited by hand"),
    ("licenses", "cargo deny check licenses bans, for the app workspace and services/"),
    ("bundle [--dev]", "build Togeda.app (macOS only), crates/app/macos/bundle.sh"),
    ("ci", "what CI's editor job runs: tests of the default members (no Node)"),
];

/// tooling/xtask -> the repo root.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("repo root").to_path_buf()
}

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

fn need(tool: &str, hint: &str) {
    if !have(tool) {
        eprintln!("xtask: `{tool}` was not found. {hint}");
        exit(2);
    }
}

fn run(dir: &Path, prog: &str, args: &[&str]) {
    eprintln!("$ {prog} {}", args.join(" "));
    match Command::new(prog).args(args).current_dir(dir).status() {
        Ok(s) if s.success() => {}
        Ok(s) => { eprintln!("xtask: `{prog}` failed ({s})"); exit(s.code().unwrap_or(1)); }
        Err(e) => { eprintln!("xtask: could not start `{prog}`: {e}"); exit(2); }
    }
}

fn usage() {
    println!("cargo xtask <chore>\n");
    for (name, what) in CHORES { println!("  {name:<18} {what}"); }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = root();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    match args.first().map(String::as_str) {
        None | Some("help") | Some("--help") | Some("-h") => usage(),
        Some("fixtures") => {
            need("node", "Install Node 22 (https://nodejs.org).");
            need("pnpm", "Install pnpm (`corepack enable`).");
            run(&root, "pnpm", &["install", "--frozen-lockfile"]);
            run(&root, "node", &["crates/project/parity/make-projects.mjs"]);
            run(&root, "node", &["crates/project/parity/golden.mjs"]);
            eprintln!("xtask: fixtures and goldens written to crates/fixtures/parity; review the diff and commit it.");
            eprintln!("       (the snapshot goldens are separate: node crates/snapshot/parity/run.mjs)");
        }
        Some("tokens") => {
            need("node", "Install Node 22 (https://nodejs.org).");
            let check = rest.contains(&"--check");
            run(&root, "node", if check { &["design/tokens.mjs", "--check"] } else { &["design/tokens.mjs"] });
        }
        Some("licenses") => {
            need("cargo-deny", "Install it with `cargo install cargo-deny --locked`.");
            run(&root, "cargo", &["deny", "check", "licenses", "bans"]);
            run(&root.join("services"), "cargo", &["deny", "--config", "../deny.toml", "check", "licenses", "bans"]);
        }
        Some("bundle") => {
            if !cfg!(target_os = "macos") { eprintln!("xtask: bundle builds Togeda.app and runs on macOS only."); exit(2); }
            let mut a = vec!["crates/app/macos/bundle.sh"];
            if rest.contains(&"--dev") { a.push("--dev"); }
            run(&root, "bash", &a);
        }
        Some("ci") => {
            // The editor job (.github/workflows/ci.yml) without Node: the fixtures are checked in.
            run(&root, "cargo", &["test", "--locked", "-p", "togeda-project", "-p", "togeda-snapshot", "-p", "togeda-sync", "-p", "togeda-applink", "-p", "togeda-cli", "-p", "togeda-video", "-p", "togeda-macshell"]);
            if cfg!(target_os = "macos") { run(&root, "cargo", &["test", "--locked", "-p", "gpui-timeline", "--lib"]); }
        }
        Some(other) => { eprintln!("xtask: no chore `{other}`\n"); usage(); exit(2); }
    }
}
