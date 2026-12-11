//! The shell off a Mac (Linux now; Windows later takes the same calls with its own login entry and data folder): what
//! `mac`'s calls do there. Questions and the open dialog go to the app's GPUI (`host`); Open Recent is a file in the
//! data folder (`recent`); Open at Login an XDG autostart entry (`autostart`). Without an app (`host::active` false:
//! tests, tools) every call does what it did before: nothing, or the default answer.
use std::cell::RefCell;
use std::path::{Path, PathBuf};

use crate::host::{self, Ask};
use crate::mac::SaveAnswer;
use crate::recent::{self, Recent};

/// The app's data folder off a Mac: $DAW_BRIDGE_DATA, else $XDG_DATA_HOME/togeda (~/.local/share/togeda).
pub fn data_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("DAW_BRIDGE_DATA").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|p| Path::new(p).is_absolute())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(data.join("togeda"))
}

fn recents() -> Option<Recent> {
    host::active().then(data_dir).flatten().map(|d| Recent::in_dir(&d))
}

thread_local! {
    /// The open project's folder before its .togeda is written: noted once it is.
    static PENDING_FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

pub fn note_recent(path: &Path) {
    if let Some(r) = recents() {
        if let Err(e) = r.note(path) {
            eprintln!("Open Recent wasn't kept: {e}");
        }
    }
}

pub fn note_song_folder(folder: &Path) {
    match recent::project_file_in(folder) {
        Some(f) => note_recent(&f),
        None => PENDING_FOLDER.with(|p| *p.borrow_mut() = Some(folder.to_path_buf())),
    }
}

pub fn recent() -> Vec<PathBuf> {
    let Some(r) = recents() else { return Vec::new() };
    if let Some(f) = PENDING_FOLDER.with(|p| p.borrow().clone()).and_then(|d| recent::project_file_in(&d)) {
        PENDING_FOLDER.with(|p| *p.borrow_mut() = None);
        let _ = r.note(&f);
    }
    r.list()
}

pub fn clear_recent() {
    if let Some(r) = recents() {
        let _ = r.clear();
    }
}

pub fn confirm(title: &str, text: &str, ok: &str, cancel: &str, done: Box<dyn FnOnce(bool)>) {
    let ask = Ask::Confirm { title: title.into(), text: text.into(), ok: ok.into(), cancel: cancel.into(), done };
    if let Err(Ask::Confirm { done, .. }) = host::push(ask) {
        done(true)
    }
}

pub fn ask_save(name: &str, done: Box<dyn FnOnce(SaveAnswer)>) {
    if let Err(Ask::Save { done, .. }) = host::push(Ask::Save { name: name.into(), done }) {
        done(SaveAnswer::Save)
    }
}

pub fn open_panel(done: Box<dyn FnOnce(Option<PathBuf>)>) {
    if let Err(Ask::Open { done }) = host::push(Ask::Open { done }) {
        done(None)
    }
}

pub fn reveal(path: &Path) {
    let _ = host::push(Ask::Reveal(path.to_path_buf()));
}

/// About Togeda: what it is and what's inside, with their licences (the Mac's About panel says the same).
pub fn about() {
    let text = "Make music together. Togeda runs your VST3 and CLAP plug-ins.\n\nBuilt with: GPUI (Apache 2.0), Loro (MIT), \
        Mbed TLS (Apache 2.0), curl (curl licence), JSON for Modern C++ (MIT), Monocypher (BSD 2-Clause), the VST3 SDK (MIT), \
        CLAP (MIT), Opus (BSD 3-Clause), FLAC (BSD 3-Clause) and dr_libs (MIT-0).";
    let _ = host::push(Ask::Info { title: "Togeda".into(), text: text.into() });
}

pub fn on_should_quit(ask: Box<dyn FnMut()>) {
    host::set_should_quit(ask);
}

/// The Mac's Quit asks through NSApp; here the menu's Quit and the window's close button ask: true when the hook
/// took it (it ends with `reply_quit`).
pub fn request_quit() -> bool {
    host::ask_should_quit()
}

pub fn reply_quit(go: bool) {
    if go {
        crate::single::release();
    }
    if go && host::push(Ask::QuitNow).is_err() {
        std::process::exit(0);
    }
}

pub fn launched_at_login() -> bool {
    crate::autostart::launched_at_login()
}

#[cfg(target_os = "linux")]
pub fn open_at_login() -> Option<bool> {
    crate::autostart::xdg_entry_path().map(|f| crate::autostart::is_on(&f))
}
#[cfg(not(target_os = "linux"))]
pub fn open_at_login() -> Option<bool> {
    None
}

#[cfg(target_os = "linux")]
pub fn set_open_at_login(on: bool) -> bool {
    match (crate::autostart::xdg_entry_path(), crate::autostart::program()) {
        (Some(f), Some(p)) => crate::autostart::set(&f, &p, on),
        _ => false,
    }
}
#[cfg(not(target_os = "linux"))]
pub fn set_open_at_login(_on: bool) -> bool {
    false
}

/// A launch's arguments: (the arguments the app reads, with links to projects made paths and `--at-login` left out;
/// togeda-bridge:// links for the app to take once it runs). None: another Togeda took them, this process ends.
/// `--no-app` runs hand nothing over and claim nothing.
pub fn launch_args(args: Vec<String>) -> Option<(Vec<String>, Vec<String>)> {
    use crate::links::{parse, Link};
    use crate::single::{self, Claim};
    if args.iter().any(|a| a == "--no-app") {
        return Some((args, Vec::new()));
    }
    let links = single::launch_links(&args);
    if let Some(path) = single::socket_path() {
        match single::claim_at(&path, &links) {
            Claim::Handed => return None,
            Claim::First(server) => SERVER.with(|s| *s.borrow_mut() = Some(server)),
            Claim::Alone => {}
        }
    }
    // The first project file is the one the window opens; the rest, and every other link, come after.
    let mut rest: Vec<String> = Vec::new();
    let mut later = Vec::new();
    let mut opened = false;
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        if a == "--app-data" {
            rest.push(a);
            rest.extend(it.next());
            continue;
        }
        if a == crate::autostart::AT_LOGIN_ARG {
            continue;
        }
        if a.starts_with('-') {
            rest.push(a);
            continue;
        }
        let link = single::launch_links(std::slice::from_ref(&a)).into_iter().next();
        match link.as_deref().map(parse) {
            Some(Link::File(p)) if !opened => {
                opened = true;
                rest.push(p.to_string_lossy().into_owned());
            }
            Some(_) => later.extend(link),
            None => rest.push(a), // a project folder, synthetic:…
        }
    }
    Some((rest, later))
}

thread_local! {
    static SERVER: RefCell<Option<crate::single::Server>> = const { RefCell::new(None) };
}

/// From now on what later launches hand over reaches `got` (on another thread).
pub fn serve_links(got: impl Fn(Vec<String>) + Send + 'static) {
    if let Some(s) = SERVER.with(|s| s.borrow_mut().take()) {
        s.serve(got);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn launch_args_sorted() {
        // No socket folder: runs alone.
        std::env::remove_var("XDG_RUNTIME_DIR");
        std::env::remove_var("USER");
        let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
        let link = format!("togeda-bridge://open/p/{id}");
        let (rest, later) = launch_args(s(&[
            "--at-login",
            "--app-data",
            "/d",
            "file:///home/leo/My%20Song.togeda",
            &link,
            "/home/leo/Other.togeda",
        ]))
        .unwrap();
        assert_eq!(rest, s(&["--app-data", "/d", "/home/leo/My Song.togeda"]));
        assert_eq!(later, vec![link, "file:///home/leo/Other.togeda".to_string()]);
        let (rest, later) = launch_args(s(&["/home/leo/Music/Togeda/Song", "--no-app"])).unwrap();
        assert_eq!(rest, s(&["/home/leo/Music/Togeda/Song", "--no-app"]));
        assert!(later.is_empty());
    }

    #[test]
    fn no_app_answers_defaults() {
        // No waker on this thread: the old answers.
        let got = std::rc::Rc::new(std::cell::Cell::new(None));
        let g = got.clone();
        confirm("t", "x", "OK", "Cancel", Box::new(move |y| g.set(Some(y))));
        assert_eq!(got.get(), Some(true));
        let g = std::rc::Rc::new(std::cell::Cell::new(None));
        let h = g.clone();
        ask_save("Song", Box::new(move |a| h.set(Some(a))));
        assert_eq!(g.get(), Some(SaveAnswer::Save));
        assert!(recent().is_empty());
        assert!(!request_quit());
    }
}
