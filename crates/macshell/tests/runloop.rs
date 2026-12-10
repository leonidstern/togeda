//! AppKit calls that spin the run loop while they wait must not run inside a GPUI update: the nested loop runs
//! GPUI's main-thread tasks, which find the app already borrowed and abort (Togeda Edge, Reveal in Finder,
//! 2026-12-08). The Swift shell defers each one with `later { ... }`.

const SPINS: &[&str] = &["activateFileViewerSelecting", "runModal(", "runModalForWindow", "nextEvent(matching"];

#[test]
fn run_loop_spinning_calls_wait_until_the_caller_returns() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("swift");
    let mut bad = vec![];
    for f in std::fs::read_dir(&dir).unwrap() {
        let path = f.unwrap().path();
        if path.extension().is_none_or(|e| e != "swift") { continue; }
        let text = std::fs::read_to_string(&path).unwrap();
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if SPINS.iter().any(|s| code.contains(s)) && !code.contains("later {") {
                bad.push(format!("{}:{}: {}", path.file_name().unwrap().to_string_lossy(), n + 1, line.trim()));
            }
        }
    }
    assert!(bad.is_empty(), "wrap these in `later {{ ... }}`:\n{}", bad.join("\n"));
}
