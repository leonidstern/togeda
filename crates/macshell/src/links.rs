//! What reaches the app from outside: the Finder (double-click, Open With, a drop on the Dock icon) and
//! togeda-bridge:// links (a browser's Open in Togeda, the sign-in page coming back). GPUI hands them over as
//! URL strings (`cx.on_open_urls`); `parse` sorts them.
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// togeda-bridge://open/p/<project id>: open that project (the listen view's Open in Togeda). Lowercase id.
    Project(String),
    /// togeda-bridge://auth...: the sign-in page coming back. The engine trades the code ({t:"signInBack", url}).
    SignIn(String),
    /// A .togeda, .dawproject, .als or .aaf file from the Finder.
    File(PathBuf),
    /// togeda-bridge://open with nothing after it: a browser only wanted the app running.
    Wake,
    /// Anything else: ignored.
    Other(String),
}

pub const SCHEME: &str = "togeda-bridge://";

pub fn parse(url: &str) -> Link {
    if let Some(rest) = url.strip_prefix(SCHEME) {
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host = host.split(['?', '#']).next().unwrap_or("");
        return match host {
            "auth" => Link::SignIn(url.to_string()),
            "open" => {
                let path = path.split(['?', '#']).next().unwrap_or("");
                let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
                match parts.as_slice() {
                    [] => Link::Wake,
                    ["p", id] if is_uuid(id) => Link::Project(id.to_ascii_lowercase()),
                    _ => Link::Other(url.to_string()),
                }
            }
            _ => Link::Other(url.to_string()),
        };
    }
    if let Some(path) = url.strip_prefix("file://") {
        let path = path.strip_prefix("localhost").unwrap_or(path);
        let path = PathBuf::from(percent_decode(path));
        let path = match path.to_str().and_then(|p| p.strip_suffix('/')) {
            Some(p) => PathBuf::from(p), // a .togeda package or folder can come with a trailing slash
            None => path,
        };
        return match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("togeda" | "dawproject" | "als" | "aaf") => Link::File(path),
            _ => Link::Other(url.to_string()),
        };
    }
    Link::Other(url.to_string())
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.char_indices().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_links() {
        let id = "0F8FAD5B-D9CB-469F-A165-70867728950E";
        assert_eq!(parse(&format!("togeda-bridge://open/p/{id}")), Link::Project(id.to_ascii_lowercase()));
        assert_eq!(parse("togeda-bridge://open"), Link::Wake);
        assert_eq!(parse("togeda-bridge://open/"), Link::Wake);
        assert!(matches!(parse("togeda-bridge://open/p/not-a-uuid"), Link::Other(_)));
        assert!(matches!(parse("togeda-bridge://open/x/0f8fad5b-d9cb-469f-a165-70867728950e"), Link::Other(_)));
    }

    #[test]
    fn sign_in() {
        let u = "togeda-bridge://auth?code=abc&state=x";
        assert_eq!(parse(u), Link::SignIn(u.into()));
        assert_eq!(parse("togeda-bridge://auth/back?code=1"), Link::SignIn("togeda-bridge://auth/back?code=1".into()));
    }

    #[test]
    fn files() {
        assert_eq!(
            parse("file:///Users/leo/Music/Togeda/My%20Song/My%20Song.togeda"),
            Link::File("/Users/leo/Music/Togeda/My Song/My Song.togeda".into())
        );
        assert_eq!(parse("file:///tmp/a.DAWproject"), Link::File("/tmp/a.DAWproject".into()));
        assert_eq!(parse("file:///tmp/Night%20Set.als"), Link::File("/tmp/Night Set.als".into()));
        assert_eq!(parse("file:///tmp/Reel%201.aaf"), Link::File("/tmp/Reel 1.aaf".into()));
        assert_eq!(parse("file:///tmp/pkg.togeda/"), Link::File("/tmp/pkg.togeda".into()));
        assert!(matches!(parse("file:///tmp/a.wav"), Link::Other(_)));
        assert!(matches!(parse("https://studio.togeda.app/p/x"), Link::Other(_)));
        assert_eq!(parse("file:///tmp/100%.togeda"), Link::File("/tmp/100%.togeda".into()));
    }
}
