//! `cargo xtask <chore>`: the repo's chores in one place (docs/dev/native.md "Chores"). std only.
use std::path::{Path, PathBuf};
use std::process::{exit, Command};
use std::time::SystemTime;

const CHORES: &[(&str, &str)] = &[
    ("tokens [--check]", "write design/tokens.json into theme.rs and theme.css, or fail if either was edited by hand"),
    ("licenses", "cargo deny check licenses bans, for the app workspace and services/"),
    ("bundle [--dev]", "build Togeda.app (macOS only), crates/app/macos/bundle.sh"),
    ("ci", "what CI's editor job runs: tests of the default members (no Node)"),
    ("sweep [--days N] [--dry-run]", "delete target/ in this repo's worktrees that are merged or unbuilt for N days (7)"),
    ("sweep --install", "macOS: run the sweep every Monday at 04:00 (a LaunchAgent for this user)"),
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
    for (name, what) in CHORES { println!("  {name:<29} {what}"); }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = root();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    match args.first().map(String::as_str) {
        None | Some("help") | Some("--help") | Some("-h") => usage(),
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
        Some("sweep") if rest.contains(&"--install") => install_sweep(&root),
        Some("sweep") => {
            let days = rest.iter().position(|a| *a == "--days")
                .and_then(|i| rest.get(i + 1)).and_then(|d| d.parse::<u64>().ok()).unwrap_or(7);
            sweep(&root, days, rest.contains(&"--dry-run"));
        }
        Some(other) => { eprintln!("xtask: no chore `{other}`\n"); usage(); exit(2); }
    }
}

// ---------------------------------------------------------------------------------------------
// sweep: agents leave a worktree per branch, each with its own target/ (5-15 GB). A worktree whose
// HEAD is already in origin/main, or that nobody built for `days`, loses its target/ (and
// services/target/); the next build there rebuilds. Nothing else in the worktree is touched.

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let o = Command::new("git").args(args).current_dir(dir).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn worktrees(root: &Path) -> Vec<PathBuf> {
    git(root, &["worktree", "list", "--porcelain"]).unwrap_or_default().lines()
        .filter_map(|l| l.strip_prefix("worktree ")).map(PathBuf::from).collect()
}

/// The newest change one level under each profile folder (target/debug/build, deps, incremental...):
/// a build that compiled anything touches one of them.
fn last_build(target: &Path) -> Option<SystemTime> {
    let mut newest = std::fs::metadata(target).and_then(|m| m.modified()).ok();
    for profile in std::fs::read_dir(target).ok()?.flatten() {
        for e in std::fs::read_dir(profile.path()).into_iter().flatten().flatten() {
            if let Ok(t) = e.metadata().and_then(|m| m.modified()) { newest = newest.max(Some(t)); }
        }
    }
    newest
}

fn size(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
    if !m.is_dir() { return m.len(); }
    std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| size(&e.path())).sum()
}

fn gb(b: u64) -> String { format!("{:.1} GB", b as f64 / 1e9) }

/// Why a worktree's target/ may go, or None to keep it. `main_checkout` never counts as merged.
fn why(wt: &Path, target: &Path, days: u64, main_checkout: bool) -> Option<String> {
    let age = SystemTime::now().duration_since(last_build(target)?).unwrap_or_default();
    let idle = age.as_secs() / 86400;
    // Merged: its HEAD is in origin/main and nobody built it for a day (a worktree just made from main
    // and being worked on is in origin/main too).
    let in_main = !main_checkout && idle >= 1
        && Command::new("git").args(["merge-base", "--is-ancestor", "HEAD", "origin/main"])
            .current_dir(wt).status().map(|s| s.success()).unwrap_or(false);
    if in_main { Some(format!("merged, last built {idle} d ago")) }
    else if idle >= days { Some(format!("last built {idle} d ago")) }
    else { None }
}

fn sweep(root: &Path, days: u64, dry: bool) {
    let _ = git(root, &["fetch", "--quiet", "origin", "main"]); // offline: compare with the main we have
    let (mut freed, mut kept) = (0u64, 0usize);
    for (i, wt) in worktrees(root).into_iter().enumerate() {
        for target in [wt.join("target"), wt.join("services/target")] {
            if !target.is_dir() { continue; }
            let Some(reason) = why(&wt, &target, days, i == 0) else { kept += 1; continue };
            let n = size(&target);
            println!("{}  {}  ({reason})", gb(n), target.display());
            if dry { freed += n; continue; }
            match std::fs::remove_dir_all(&target) {
                Ok(()) => freed += n,
                Err(e) => eprintln!("xtask: could not delete {}: {e}", target.display()),
            }
        }
    }
    println!("{} {}; {kept} target folders kept", if dry { "Would free" } else { "Freed" }, gb(freed));
}

fn install_sweep(root: &Path) {
    if !cfg!(target_os = "macos") { eprintln!("xtask: sweep --install is for macOS (a LaunchAgent)."); exit(2); }
    // The repo's first worktree is the main checkout, the one least likely to be deleted.
    let main = worktrees(root).into_iter().next().unwrap_or_else(|| root.to_path_buf());
    let home = PathBuf::from(std::env::var("HOME").expect("HOME"));
    let cargo = home.join(".cargo/bin/cargo");
    let plist = home.join("Library/LaunchAgents/app.togeda.sweep.plist");
    let log = home.join("Library/Logs/togeda-sweep.log");
    let body = format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>app.togeda.sweep</string>
  <key>ProgramArguments</key><array><string>{cargo}</string><string>xtask</string><string>sweep</string></array>
  <key>WorkingDirectory</key><string>{main}</string>
  <key>EnvironmentVariables</key><dict><key>PATH</key><string>{bin}:/opt/homebrew/bin:/usr/bin:/bin</string></dict>
  <key>StartCalendarInterval</key><dict><key>Weekday</key><integer>1</integer><key>Hour</key><integer>4</integer><key>Minute</key><integer>0</integer></dict>
  <key>LowPriorityIO</key><true/><key>Nice</key><integer>10</integer>
  <key>StandardOutPath</key><string>{log}</string><key>StandardErrorPath</key><string>{log}</string>
</dict></plist>
"#, cargo = cargo.display(), main = main.display(), bin = home.join(".cargo/bin").display(), log = log.display());
    std::fs::create_dir_all(plist.parent().unwrap()).expect("LaunchAgents folder");
    std::fs::write(&plist, body).expect("write the LaunchAgent");
    let _ = Command::new("launchctl").args(["unload", &plist.to_string_lossy()]).status();
    run(root, "launchctl", &["load", &plist.to_string_lossy()]);
    println!("The sweep runs every Monday at 04:00 from {} (log: {}).", main.display(), log.display());
}
