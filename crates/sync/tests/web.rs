//! The browser keeps its own copy of PROTOCOL (web/src/protocol.ts); this
//! fails when it drifts. Skipped when the web folder isn't next to this crate.

#[test]
fn web_protocol_matches() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/src/protocol.ts");
    if let Ok(ts) = std::fs::read_to_string(path) {
        let want = format!("PROTOCOL = {};", togeda_sync::PROTOCOL);
        assert!(ts.contains(&want), "web/src/protocol.ts must say `{want}`");
    }
}
