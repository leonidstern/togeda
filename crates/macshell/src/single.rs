//! One Togeda at a time where the system doesn't see to it (Linux; the Mac's Launch Services hands a running app the
//! files and links instead). A file or a togeda-bridge:// link opened from the desktop starts a new process
//! (the .desktop file's `Exec=togeda %U`); that process hands what it was given to the running Togeda and ends.
//!
//! The words between the two are plain lines (one link each, then an empty line), so another platform's transport
//! (Windows' named pipes) can reuse `launch_links` and `read_links`/`write_links`.
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use crate::links::SCHEME;

/// Sent when a second launch had nothing to open: the running Togeda comes to the front.
pub const WAKE: &str = "togeda-bridge://open";

/// What a launch's arguments ask to open, as links `links::parse` reads: togeda-bridge:// and file:// links as they
/// are, paths of projects (.togeda, .dawproject, .aaf) as file:// links. Flags and their values, and anything else,
/// stay out.
pub fn launch_links(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--app-data" {
            it.next();
            continue;
        }
        if a.starts_with('-') {
            continue;
        }
        if a.starts_with(SCHEME) || a.starts_with("file://") {
            out.push(a.clone());
        } else if is_project_path(Path::new(a)) {
            out.push(file_url(&absolute(Path::new(a))));
        }
    }
    out
}

/// A .togeda, .dawproject or .aaf by its name.
pub fn is_project_path(p: &Path) -> bool {
    let p = p.to_string_lossy();
    let p = Path::new(p.trim_end_matches('/'));
    matches!(
        p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
        Some("togeda" | "dawproject" | "aaf")
    )
}

/// `file://` + the path, with what isn't plain percent-encoded (links::parse decodes it).
pub fn file_url(p: &Path) -> String {
    let mut out = String::from("file://");
    for b in p.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(b) {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        return p.to_path_buf();
    }
    std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf())
}

/// The lines a second launch sends: its links, then an empty line.
pub fn write_links(w: &mut impl Write, links: &[String]) -> std::io::Result<()> {
    for l in links {
        if !l.contains(['\n', '\r']) {
            writeln!(w, "{l}")?;
        }
    }
    writeln!(w)?;
    w.flush()
}

/// What a second launch sent, up to its empty line (at most 64 links of at most 8 KB each).
pub fn read_links(r: impl BufRead) -> Vec<String> {
    let mut out = Vec::new();
    for line in r.lines() {
        let Ok(line) = line else { break };
        if line.is_empty() || out.len() >= 64 {
            break;
        }
        if line.len() <= 8192 {
            out.push(line);
        }
    }
    out
}

/// What the first launch keeps: the place second launches knock (served by `serve`).
pub enum Claim {
    /// This is the only Togeda: it listens.
    First(Server),
    /// Another Togeda took the links; this one ends.
    Handed,
    /// No hand-off here (no socket folder, or it couldn't listen): this one runs on its own.
    Alone,
}

#[cfg(unix)]
pub struct Server {
    listener: std::os::unix::net::UnixListener,
    path: PathBuf,
}
#[cfg(not(unix))]
pub struct Server;

/// The socket of this user's Togeda: $XDG_RUNTIME_DIR/togeda[-<port>].sock (a Togeda Dev or Edge on its own port is
/// one of its own), else in the temp folder with the user's name in it.
pub fn socket_path() -> Option<PathBuf> {
    let port = std::env::var("DAW_BRIDGE_PORT").ok().filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let name = match &port {
        Some(p) => format!("togeda-{p}.sock"),
        None => "togeda.sock".to_string(),
    };
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| Path::new(d).is_absolute()) {
        return Some(PathBuf::from(dir).join(name));
    }
    let user = std::env::var("USER").ok().filter(|u| !u.is_empty() && !u.contains('/'))?;
    Some(std::env::temp_dir().join(format!("{user}-{name}")))
}

/// Hands `links` (or WAKE) to a running Togeda at `path`, else takes `path` for this one.
#[cfg(unix)]
pub fn claim_at(path: &Path, links: &[String]) -> Claim {
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::Duration;
    let wake = [WAKE.to_string()];
    let send: &[String] = if links.is_empty() { &wake } else { links };
    if let Ok(mut s) = UnixStream::connect(path) {
        let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
        let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
        if write_links(&mut s, send).is_ok() {
            // The running one answers "ok" once it has them; one that's hung lets this launch run instead.
            let mut answer = String::new();
            if std::io::BufReader::new(&s).read_line(&mut answer).is_ok() && answer.trim() == "ok" {
                return Claim::Handed;
            }
        }
        return Claim::Alone;
    }
    // Nobody listens: a socket left by a Togeda that crashed goes.
    let _ = std::fs::remove_file(path);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match UnixListener::bind(path) {
        Ok(listener) => {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
            Claim::First(Server { listener, path: path.to_path_buf() })
        }
        Err(_) => Claim::Alone,
    }
}
#[cfg(not(unix))]
pub fn claim_at(_path: &Path, _links: &[String]) -> Claim {
    Claim::Alone
}

impl Server {
    /// Listens on a thread of its own: `got(links)` for each second launch. Ends with the process.
    #[cfg(unix)]
    pub fn serve(self, got: impl Fn(Vec<String>) + Send + 'static) {
        std::thread::Builder::new()
            .name("togeda-handoff".into())
            .spawn(move || {
                *SERVING.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.path.clone());
                let _keep = Cleanup(self.path.clone());
                for s in self.listener.incoming() {
                    let Ok(mut s) = s else { continue };
                    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(3)));
                    let links = read_links(std::io::BufReader::new(&s));
                    let _ = s.write_all(b"ok\n");
                    if !links.is_empty() {
                        got(links);
                    }
                }
            })
            .ok();
    }
    #[cfg(not(unix))]
    pub fn serve(self, got: impl Fn(Vec<String>) + Send + 'static) {
        drop(got);
    }
}

/// The socket being served, for `release`.
#[cfg(unix)]
static SERVING: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Quitting: the socket goes, so the next launch doesn't knock on a closed door first (the serving thread doesn't
/// end before the process does).
pub fn release() {
    #[cfg(unix)]
    if let Some(p) = SERVING.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(unix)]
struct Cleanup(PathBuf);
#[cfg(unix)]
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::{parse, Link};

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn links_from_args() {
        let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
        let got = launch_links(&s(&[
            "--at-login",
            "--app-data",
            "/x/y.togeda",
            &format!("togeda-bridge://open/p/{id}"),
            "/home/leo/Music/Togeda/My Song/My Song.togeda",
            "file:///tmp/Reel%201.aaf",
            "/home/leo/notes.txt",
            "synthetic:100x50",
        ]));
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(parse(&got[0]), Link::Project(id.into()));
        assert_eq!(parse(&got[1]), Link::File("/home/leo/Music/Togeda/My Song/My Song.togeda".into()));
        assert_eq!(parse(&got[2]), Link::File("/tmp/Reel 1.aaf".into()));
        assert_eq!(parse(WAKE), Link::Wake);
    }

    #[test]
    fn odd_names_go_through() {
        let p = Path::new("/tmp/100% #1 ünï.togeda");
        assert_eq!(parse(&file_url(p)), Link::File(p.into()));
        assert!(is_project_path(Path::new("/x/Pkg.togeda/")));
    }

    #[test]
    fn lines_round_trip() {
        let mut buf = Vec::new();
        write_links(&mut buf, &s(&["togeda-bridge://auth?code=1", "bad\nline", "file:///a.togeda"])).unwrap();
        assert_eq!(read_links(&buf[..]), s(&["togeda-bridge://auth?code=1", "file:///a.togeda"]));
    }

    #[cfg(unix)]
    #[test]
    fn second_launch_hands_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("togeda.sock");
        // A socket file left by a crash doesn't stop the first launch.
        std::fs::write(&path, "").unwrap();
        let Claim::First(server) = claim_at(&path, &[]) else { panic!("first launch should listen") };
        let (tx, rx) = std::sync::mpsc::channel();
        server.serve(move |l| tx.send(l).unwrap());
        assert!(matches!(claim_at(&path, &s(&["file:///a.togeda"])), Claim::Handed));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), s(&["file:///a.togeda"]));
        assert!(matches!(claim_at(&path, &[]), Claim::Handed));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), s(&[WAKE]));
    }
}
