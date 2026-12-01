//! Copy Link for Agent (web/src/agentLink.ts): `togeda://project/<id>/<name>` and a line on what an agent runs. The
//! link is only an id: it opens nothing on another computer.

/// JS `encodeURIComponent`: everything but letters, digits and `-_.!~*'()` as %XX of its UTF-8 bytes.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

/// `togeda://project/<id>/<name>`: the name (80 characters at most, spaces as "-") is for people reading it.
pub fn link(id: &str, name: &str) -> String {
    let n: String = name.trim().chars().take(80).collect();
    let n = encode(&n).replace("%20", "-");
    if n.is_empty() { format!("togeda://project/{id}") } else { format!("togeda://project/{id}/{n}") }
}

/// What Copy Link for Agent copies. `here` is false when this computer has no folder for the project yet.
pub fn text(id: &str, name: &str, here: bool) -> String {
    let l = link(id, name);
    let mut lines = vec![
        format!("Togeda project \"{name}\": {l}"),
        format!("Agent: on this computer, run `togeda guide` (the command is ~/.togeda/bin/togeda) to learn the commands, then use the link as the project in any togeda command, for example `togeda info {l}`."),
    ];
    if !here { lines.push("(Open this project in the Togeda app on this computer once first, so it has a project folder for agents.)".into()); }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_names_the_project_like_the_web() {
        assert_eq!(link("abc12345", "Demo Song"), "togeda://project/abc12345/Demo-Song");
        assert_eq!(link("abc12345", "  "), "togeda://project/abc12345");
        assert_eq!(link("abc12345", "Café/1"), "togeda://project/abc12345/Caf%C3%A9%2F1");
        assert!(link("abc12345", &"x".repeat(200)).ends_with(&"x".repeat(80)));
    }

    #[test]
    fn text_says_what_to_run() {
        let t = text("abc12345", "Demo Song", true);
        assert_eq!(t.lines().count(), 2);
        assert!(t.starts_with("Togeda project \"Demo Song\": togeda://project/abc12345/Demo-Song\n"));
        assert!(t.contains("`togeda info togeda://project/abc12345/Demo-Song`"));
        assert_eq!(text("abc12345", "Demo Song", false).lines().count(), 3);
    }
}
