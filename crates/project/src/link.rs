//! A project link (web/src/agentLink.ts, web/scripts/headless/projectLink.ts (deleted with the web editor)) as a folder on this computer: the Togeda
//! app keeps each project it opens in a folder (~/Music/Togeda/<name>) and remembers which folder is which project id
//! in song-folders.json in its data folder. A link is looked up there; a folder the index doesn't know (moved, another
//! data folder) is found by the id inside each project's .togeda. Nothing is fetched from anywhere.
use crate::{alt::ls, file::read_parts};
use anyhow::Result;
use std::{fs, path::{Path, PathBuf}};

/// An error with its own CLI code ("usage", "not_found", "locked", "busy"), where the words alone say another one.
#[derive(Debug)]
pub struct CliError(pub &'static str, pub String);
impl std::fmt::Display for CliError { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(&self.1) } }
impl std::error::Error for CliError {}
impl CliError {
    pub fn exit(&self) -> i32 { match self.0 { "usage" => 2, "not_found" => 3, "locked" => 4, "busy" => 5, _ => 1 } }
}

/// A usage error (exit 2).
pub fn usage(m: impl Into<String>) -> anyhow::Error { CliError("usage", m.into()).into() }

/// What a link text names: a project id, a share link (for people), or nothing.
#[derive(Debug, PartialEq)]
pub enum Link { Project(String), Share }

/// `ID = /^[0-9A-Za-z_-]{8,64}$/`.
fn is_id(s: &str) -> bool { (8..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') }

/// The project id a link names, None when the text isn't a project link. A share link (/p/<name>/<code>) is `Share`.
pub fn parse_agent_link(text: &str) -> Option<Link> {
    let t = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let low = t.to_lowercase();
    if low.starts_with("togeda://project/") {
        let rest = &t["togeda://project/".len()..];
        let id: String = rest.chars().take_while(|c| !matches!(c, '/' | '?' | '#') && !c.is_whitespace()).collect();
        return if !id.is_empty() && is_id(&id) { Some(Link::Project(id)) } else { None };
    }
    let rest = ["https://", "http://"].iter().find(|p| low.starts_with(*p)).map(|p| &t[p.len()..])?;
    let host_end = rest.find('/')?;
    let host = rest[..host_end].to_lowercase();
    let host_ok = host == "studio.togeda.app" || [("localhost", ""), ("127.0.0.1", "")].iter().any(|(h, _)| host.strip_prefix(h).is_some_and(|p| p.is_empty() || (p.starts_with(':') && p.len() > 1 && p[1..].bytes().all(|b| b.is_ascii_digit()))));
    if !host_ok { return None; }
    let path = rest[host_end..].strip_prefix("/p/")?;
    let path: String = path.chars().take_while(|c| !matches!(c, '?' | '#') && !c.is_whitespace()).collect();
    if path.is_empty() { return None; }
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() == 1 && is_id(parts[0]) { return Some(Link::Project(parts[0].to_string())); }
    if parts.len() == 2 { Some(Link::Share) } else { None }
}

fn home() -> PathBuf { PathBuf::from(std::env::var("HOME").unwrap_or_default()) }
fn env(k: &str) -> Option<String> { std::env::var(k).ok().filter(|v| !v.is_empty()) }

/// The app's data folders (Mac, Windows; DAW_BRIDGE_DATA for tests and other installs).
fn data_dirs() -> Vec<PathBuf> {
    let h = home();
    [env("DAW_BRIDGE_DATA").map(PathBuf::from), Some(h.join("Library").join("Application Support").join("DAW Bridge")),
        Some(env("LOCALAPPDATA").map_or_else(|| h.join("AppData").join("Local"), PathBuf::from).join("Togeda Bridge"))]
        .into_iter().flatten().filter(|d| d.exists()).collect()
}

/// Where project folders are (TOGEDA_SONGS or DAW_BRIDGE_SONGS; Music/Togeda; Windows' fallback when OneDrive syncs Music).
pub fn song_roots() -> Vec<PathBuf> {
    let h = home();
    let mut out: Vec<PathBuf> = vec![];
    for d in [env("TOGEDA_SONGS").map(PathBuf::from), env("DAW_BRIDGE_SONGS").map(PathBuf::from), Some(h.join("Music").join("Togeda")), Some(h.join("Togeda"))].into_iter().flatten() {
        if d.exists() && !out.contains(&d) { out.push(d); }
    }
    out
}

fn has_song(dir: &Path) -> bool { fs::metadata(dir).is_ok_and(|m| m.is_dir()) && ls(dir).iter().any(|n| n.ends_with(".togeda") && !n.starts_with('.')) }

/// The project's folder from the app's index, or None.
fn from_index(id: &str) -> Option<PathBuf> {
    for d in data_dirs() {
        let Some(index) = fs::read_to_string(d.join("song-folders.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { continue };
        let Some(folder) = index.get(id).and_then(|x| x.get("folder")).and_then(|f| f.as_str()).filter(|f| !f.is_empty()) else { continue };
        if folder.contains('/') || folder.contains('\\') || folder.starts_with('.') { continue; }
        for root in song_roots() { if has_song(&root.join(folder)) { return Some(root.join(folder)); } }
    }
    None
}

/// The project's folder by the id in each folder's .togeda (newest folders first), or None.
fn by_scan(id: &str) -> Option<PathBuf> {
    for root in song_roots() {
        let mut dirs: Vec<(PathBuf, f64)> = ls(&root).into_iter().map(|n| root.join(n)).filter(|p| has_song(p))
            .map(|p| { let t = fs::metadata(&p).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0); (p, t) }).collect();
        dirs.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        for (dir, _) in dirs {
            for n in ls(&dir).into_iter().filter(|f| f.ends_with(".togeda") && !f.starts_with('.')) {
                if read_parts(&dir.join(&n)).ok().and_then(|p| p.project).is_some_and(|p| p == id) { return Some(dir); }
            }
        }
    }
    None
}

/// The folder a project link names on this computer; an error saying what to do when there is none.
pub fn folder_of_link(link: &str) -> Result<PathBuf> {
    let id = match parse_agent_link(link) {
        Some(Link::Share) => return Err(CliError("usage", format!("{link} is a share link for people, not a project link: in Togeda, use Share › Copy Link for Agent")).into()),
        Some(Link::Project(id)) => id,
        None => return Err(CliError("not_found", format!("{link} is not a project link")).into()),
    };
    match from_index(&id).or_else(|| by_scan(&id)) {
        Some(d) => Ok(d),
        None => Err(CliError("not_found", format!("project {id} has no folder on this computer yet: open it in the Togeda app here once (it keeps a folder for agents), then try again")).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links() {
        let id = "0b1c2d3e-aaaa-bbbb-cccc-1234567890ab";
        assert_eq!(parse_agent_link(&format!("togeda://project/{id}/My-Song")), Some(Link::Project(id.into())));
        assert_eq!(parse_agent_link(&format!("https://studio.togeda.app/p/{id}")), Some(Link::Project(id.into())));
        assert_eq!(parse_agent_link("https://studio.togeda.app/p/some-name/ABCDEFGHIJKLMNOP"), Some(Link::Share));
        assert_eq!(parse_agent_link("togeda://project/short"), None);
        assert_eq!(parse_agent_link("hello"), None);
    }
}
