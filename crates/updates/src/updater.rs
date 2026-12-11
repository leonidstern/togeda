//! The background check: a moment after start, then hourly (Sparkle's schedule on the Mac), until a checked update
//! waits next to the program. The editor hears of it once (`on_update_ready`), and its bar's Restart calls
//! [`install_update`].
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use crate::{feed, swap, Feed, Staged, LINUX_FEED, MAX_SIZE};

/// What the updater knows now (Check for Updates says it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// This build has no updater (no key or build number, or no file of its own to replace).
    Off,
    Checking,
    /// The last check found nothing newer.
    UpToDate,
    /// The last check failed (offline, the feed or the download was wrong). Tried again at the next hour.
    Failed(String),
    /// A checked update waits for Restart.
    Ready(String),
}

/// The update key (base64 Ed25519 public key, Sparkle's SUPublicEDKey) and this build's number, set by the release
/// build. `TOGEDA_UPDATE_KEY_TEST` replaces the key at run time only in debug builds (the tests' own key).
fn key() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(k) = std::env::var("TOGEDA_UPDATE_KEY_TEST") {
        return Some(k);
    }
    option_env!("TOGEDA_UPDATE_KEY").filter(|k| !k.is_empty()).map(str::to_string)
}

fn build() -> Option<u64> {
    #[cfg(debug_assertions)]
    if let Some(b) = std::env::var("TOGEDA_BUILD_TEST").ok().and_then(|b| b.parse().ok()) {
        return Some(b);
    }
    option_env!("TOGEDA_BUILD").and_then(|b| b.parse().ok())
}

/// The file an update replaces: the AppImage on Linux (its runtime sets $APPIMAGE), the .exe on Windows.
fn program() -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file())
    } else if cfg!(windows) {
        std::env::current_exe().ok()
    } else {
        None
    }
}

fn feed_url() -> String {
    std::env::var("TOGEDA_UPDATE_FEED").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| LINUX_FEED.to_string())
}

/// True when this build updates itself (a release AppImage, not a development build or a snapshot run).
pub fn enabled() -> bool {
    key().is_some() && build().is_some() && program().is_some() && std::env::var_os("DAW_BRIDGE_SNAPSHOT").is_none()
}

type Ready = Box<dyn FnMut(String) + Send>;

struct State {
    status: Status,
    staged: Option<Staged>,
    ready: Option<Ready>,
    started: bool,
    wake: bool,
}

struct Shared {
    state: Mutex<State>,
    cv: Condvar,
}

fn shared() -> &'static Shared {
    static S: OnceLock<Shared> = OnceLock::new();
    S.get_or_init(|| Shared {
        state: Mutex::new(State { status: Status::Off, staged: None, ready: None, started: false, wake: false }),
        cv: Condvar::new(),
    })
}

/// How long after start the first check waits (the Mac's Sparkle starts 3 s in), and between checks.
const FIRST: Duration = Duration::from_secs(3);
const EVERY: Duration = Duration::from_secs(60 * 60);

/// Starts the hourly check when this build updates itself. True when it runs (or already does).
pub fn start() -> bool {
    if !enabled() {
        return false;
    }
    let s = shared();
    let mut st = s.state.lock().unwrap();
    if st.started {
        return true;
    }
    st.started = true;
    st.status = Status::Checking;
    drop(st);
    if let Some(p) = program() {
        swap::clean_old(&p);
    }
    std::thread::Builder::new().name("togeda-updates".into()).spawn(run).is_ok()
}

/// Check for Updates: checks now (starting the updater if it wasn't). The answer comes through [`status`] and, when an
/// update is found, `on_update_ready`. False when this build has no updater.
pub fn check_now() -> bool {
    if !start() {
        return false;
    }
    let s = shared();
    let mut st = s.state.lock().unwrap();
    if st.staged.is_none() {
        st.wake = true;
        st.status = Status::Checking;
    }
    s.cv.notify_all();
    true
}

/// Where the updater stands.
pub fn status() -> Status {
    shared().state.lock().unwrap().status.clone()
}

/// `ready(version)` once an update is downloaded, checked and waits for Restart; at once when one already does.
/// Called on the updater's thread.
pub fn on_update_ready(ready: impl FnMut(String) + Send + 'static) {
    let mut ready: Ready = Box::new(ready);
    let mut st = shared().state.lock().unwrap();
    if let Some(s) = &st.staged {
        ready(s.version.clone());
    }
    st.ready = Some(ready);
}

/// The bar's Restart: the waiting update takes the program's place, and the new one starts once this process has
/// ended (it would otherwise hand its links to this one and quit). The caller quits Togeda on true. False when none
/// waits or the swap failed (the program is unchanged then).
pub fn install_update() -> bool {
    let Some(program) = program() else { return false };
    let mut st = shared().state.lock().unwrap();
    let Some(staged) = st.staged.take() else { return false };
    match swap::install_after_exit(&program, &staged, std::process::id()) {
        Ok(()) => true,
        Err(e) => {
            st.status = Status::Failed(format!("Couldn't install the update: {e}"));
            false
        }
    }
}

fn run() {
    let s = shared();
    let mut wait = FIRST;
    loop {
        {
            let st = s.state.lock().unwrap();
            let (mut st, _) = s.cv.wait_timeout_while(st, wait, |st| !st.wake).unwrap();
            st.wake = false;
            st.status = Status::Checking;
        }
        let result = check_once();
        let mut st = s.state.lock().unwrap();
        match result {
            Ok(Some(staged)) => {
                st.status = Status::Ready(staged.version.clone());
                let v = staged.version.clone();
                st.staged = Some(staged);
                if let Some(ready) = st.ready.as_mut() {
                    ready(v);
                }
                return; // nothing more to check until Restart
            }
            Ok(None) => st.status = Status::UpToDate,
            Err(e) => st.status = Status::Failed(e),
        }
        wait = EVERY;
    }
}

/// One check: the feed, then (when newer) the download, its size and signature, staged next to the program.
fn check_once() -> Result<Option<Staged>, String> {
    let (Some(key), Some(build), Some(program)) = (key(), build(), program()) else { return Ok(None) };
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30 * 60))
        .connect_timeout(Duration::from_secs(20))
        .user_agent(concat!("Togeda/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let text = client.get(feed_url()).send().and_then(|r| r.error_for_status()).and_then(|r| r.text()).map_err(|e| e.to_string())?;
    let feed: Feed = feed::parse_feed(&text).ok_or("the update feed isn't readable")?;
    if feed.build <= build {
        return Ok(None);
    }
    let res = client.get(&feed.url).send().and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    if res.content_length().is_some_and(|n| n != feed.size) {
        return Err("the update's size isn't the feed's".into());
    }
    let mut data = Vec::with_capacity(feed.size as usize);
    use std::io::Read as _;
    res.take(MAX_SIZE + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
    if data.len() as u64 != feed.size {
        return Err("the update's size isn't the feed's".into());
    }
    if !feed::verify(&data, &feed.sig, &key) {
        return Err("the update's signature doesn't match".into());
    }
    swap::stage(&program, &feed.version, &data).map(Some).map_err(|e| format!("couldn't save the update next to Togeda: {e}"))
}
