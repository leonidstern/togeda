//! The Togeda engine (native/, C++) inside the GPUI app's own process (step 9 of the Mac shell plan, Leo
//! 2026-12-01 "do it"). It is the same bridge the old Togeda.app runs: plug-ins in their helper processes, the
//! native engine, media, exports, uploads, the session. The editor reaches it through direct connections
//! ([`Engine::connect`], step 9c): the messages the loopback WebSocket carries, handed over in this process with no
//! socket, port or pairing. The socket stays for the tests' headless hosts and an editor whose engine couldn't start.
//!
//! ```no_run
//! fn main() {
//!     // First thing: this program is also the engine's helpers (plug-in scans, plug-ins in their own process).
//!     togeda_engine::run_helper_if_asked();
//!     // ... once the GPUI app has started (its main thread is the Mac's main queue):
//!     let engine = togeda_engine::Engine::start(togeda_engine::Config::app()).unwrap();
//! }
//! ```
use std::ffi::{c_char, c_int, c_void, CStr, CString};
#[cfg(target_os = "macos")]
pub mod cut;
#[cfg(target_os = "linux")]
pub mod keyring;
use std::path::{Path, PathBuf};

mod ffi {
    use super::*;
    #[repr(C)]
    pub struct TogedaEngine {
        _private: [u8; 0],
    }
    pub type PostFn = Option<unsafe extern "C" fn(ctx: *mut c_void, run: unsafe extern "C" fn(*mut c_void), arg: *mut c_void)>;
    pub type EventFn = Option<unsafe extern "C" fn(ctx: *mut c_void, kind: *const c_char, text: *const c_char)>;
    #[repr(C)]
    pub struct TogedaConn {
        _private: [u8; 0],
    }
    pub type ConnFn = Option<unsafe extern "C" fn(ctx: *mut c_void, kind: c_int, data: *const u8, len: usize)>;
    #[repr(C)]
    pub struct Config {
        pub data_dir: *const c_char,
        pub port: c_int,
        pub app_origin: *const c_char,
        pub songs_dir: *const c_char,
        pub formats: *const c_char,
        pub plugin_helper: *const c_char,
        pub null_out: c_int,
        pub post: PostFn,
        pub post_ctx: *mut c_void,
        pub event: EventFn,
        pub event_ctx: *mut c_void,
        pub own_thread: c_int,
        pub secret_read: Option<unsafe extern "C" fn(*mut c_void, *const c_char, Option<unsafe extern "C" fn(*mut c_void, *const u8, usize)>, *mut c_void) -> c_int>,
        pub secret_write: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const u8, usize) -> c_int>,
        pub secret_ctx: *mut c_void,
    }
    extern "C" {
        pub fn togeda_engine_run_helper(argc: c_int, argv: *const *const c_char) -> c_int;
        pub fn togeda_engine_start(config: *const Config, err: *mut c_char, err_len: usize) -> *mut TogedaEngine;
        pub fn togeda_engine_port(engine: *const TogedaEngine) -> c_int;
        pub fn togeda_engine_offer_file(engine: *mut TogedaEngine, path: *const c_char);
        pub fn togeda_engine_uploads_pending(engine: *mut TogedaEngine) -> c_int;
        pub fn togeda_engine_set_plugin_keys(engine: *mut TogedaEngine, combos: *const *const c_char, count: c_int);
        pub fn togeda_engine_stop(engine: *mut TogedaEngine);
        pub fn togeda_engine_connect(engine: *mut TogedaEngine, window: c_int, f: ConnFn, ctx: *mut c_void) -> *mut TogedaConn;
        pub fn togeda_engine_conn_send(conn: *mut TogedaConn, kind: c_int, data: *const u8, len: usize);
        pub fn togeda_engine_conn_close(conn: *mut TogedaConn);
    }
}

/// The editor's origin (the address the old web view was served from, kept so installed pairings still match): app-link.json carries it, and
/// the engine lets only that origin play, open songs, keep media and upload.
pub const APP_ORIGIN: &str = "http://127.0.0.1:47801";

/// What the engine tells the app outside the socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A song file from the Finder wants the window in front.
    Opened,
    /// The open song's folder (File › Open Recent and the Dock menu note its .togeda).
    SongFolder(PathBuf),
    /// One of Togeda's keys pressed in a plug-in's window (`set_plugin_keys`), in native/plugin_host/Keys.h's words
    /// ("Mod+Shift+Z", "Space"); `repeat` while it's held.
    Key { combo: String, repeat: bool },
}

#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    /// 0: the app's own port (47800).
    pub port: u16,
    pub app_origin: String,
    /// Song folders (~/Music/Togeda). The window's media and song jobs need it.
    pub songs_dir: Option<PathBuf>,
    /// "au,vst3,clap" for the app; "test" for tests (no real plug-ins, so no iLok windows).
    pub formats: String,
    /// The plug-in helper; None: this program (`run_helper_if_asked` must run first in main).
    pub plugin_helper: Option<PathBuf>,
    /// No sound card: a real-time clock pulls the native engine (tests, CI).
    pub null_out: bool,
    /// The engine's main-thread work on a thread of its own even on a Mac: tests, where nothing runs the Mac's
    /// main queue. The app leaves it off (Audio Unit views need the real main thread).
    pub own_thread: bool,
    /// The sign-in session's keyring service on Linux ("Togeda"; [`keyring`]); None, or no keyring answering: the
    /// 0600 file. A Mac keeps it in its Keychain (native/services/Keychain.mm) whatever this says.
    pub keyring: Option<String>,
}

impl Config {
    /// The app as the person uses it: the Mac app's own data folder (shared with the old Togeda.app, so plug-in
    /// scans, places, the session and song folders carry over), ~/Music/Togeda, every plug-in format, and the
    /// bundle's "Togeda Plug-ins" helper when there is one.
    pub fn app() -> Config {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let data_dir = std::env::var_os("DAW_BRIDGE_DATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("Library/Application Support/DAW Bridge"));
        // DAW_BRIDGE_PORT: another port, beside a running Togeda.app (which holds 47800). Togeda Dev and Togeda Edge
        // have their own, so they open from the Finder beside it (side_port).
        let port = std::env::var("DAW_BRIDGE_PORT").ok().and_then(|p| p.parse().ok())
            .unwrap_or_else(|| std::env::current_exe().map(|e| side_port(&e)).unwrap_or(0));
        Config {
            data_dir,
            port,
            app_origin: APP_ORIGIN.into(),
            songs_dir: Some(home.join("Music/Togeda")),
            formats: "au,vst3,clap".into(),
            plugin_helper: bundled_plugin_helper(),
            null_out: false,
            own_thread: false,
            keyring: Some("Togeda".into()),
        }
    }

    /// A test run: its own data folder (songs in its Songs folder) and port, the test plug-ins, no sound card.
    pub fn test(data_dir: impl Into<PathBuf>, port: u16) -> Config {
        let data_dir = data_dir.into();
        Config {
            songs_dir: Some(data_dir.join("Songs")),
            data_dir,
            port,
            app_origin: APP_ORIGIN.into(),
            formats: "test".into(),
            plugin_helper: None,
            null_out: true,
            own_thread: true,
            keyring: None,
        }
    }
}

/// Contents/Helpers/Togeda Plug-ins.app inside the app bundle this program runs from, if it's there.
/// The engine's port for a side build of the app, from its bundle's name: Togeda Dev 47810, Togeda Edge 47820 (the
/// latest main, installed on the Mac Studio after each merge; edge.yml). 0 (the app's own 47800) for Togeda.app.
pub fn side_port(exe: &std::path::Path) -> u16 {
    let name = exe.ancestors().nth(3).and_then(|a| a.file_stem()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if name.ends_with(" Dev") { 47810 } else if name.ends_with(" Edge") { 47820 } else { 0 }
}

#[cfg(not(target_os = "linux"))]
pub fn bundled_plugin_helper() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let contents = exe.parent()?.parent()?;
    let p = contents.join("Helpers/Togeda Plug-ins.app/Contents/MacOS/Togeda Plug-ins");
    p.is_file().then_some(p)
}

/// Linux: togeda-plugins (native/helpers/PluginHelperLinux.cpp, plug-ins with their X11 windows) beside this program,
/// or in ../lib/togeda for a system install. Without it the app runs plug-ins in itself again
/// (`run_helper_if_asked`), with their windows too.
#[cfg(target_os = "linux")]
pub fn bundled_plugin_helper() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join("togeda-plugins"), dir.parent()?.join("lib/togeda/togeda-plugins")].into_iter().find(|p| p.is_file())
}

/// Call first in `main`: when this process was started as one of the engine's helpers, runs it and exits.
pub fn run_helper_if_asked() {
    let args: Vec<CString> = std::env::args_os()
        .map(|a| CString::new(a.into_encoded_bytes()).unwrap_or_default())
        .collect();
    let argv: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
    let rc = unsafe { ffi::togeda_engine_run_helper(argv.len() as c_int, argv.as_ptr()) };
    if rc >= 0 {
        std::process::exit(rc);
    }
}

type EventSink = Box<dyn Fn(Event) + Send + Sync>;

/// What the engine sends on a direct connection ([`Engine::connect`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Text(String),
    Bytes(Vec<u8>),
    /// The engine closed it, or stopped.
    Closed,
}

type FrameSink = Box<dyn Fn(Frame) + Send + Sync>;

/// A direct connection to the engine. Dropping it closes it; its callback is never called after that.
pub struct Conn {
    raw: *mut ffi::TogedaConn,
    _sink: Box<FrameSink>,
}

// The C++ side locks around each send and close.
unsafe impl Send for Conn {}
unsafe impl Sync for Conn {}

impl Conn {
    pub fn send_text(&self, text: &str) {
        unsafe { ffi::togeda_engine_conn_send(self.raw, 0, text.as_ptr(), text.len()) }
    }
    pub fn send_bytes(&self, bytes: &[u8]) {
        unsafe { ffi::togeda_engine_conn_send(self.raw, 1, bytes.as_ptr(), bytes.len()) }
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        unsafe { ffi::togeda_engine_conn_close(self.raw) }
    }
}

unsafe extern "C" fn on_frame(ctx: *mut c_void, kind: c_int, data: *const u8, len: usize) {
    let sink = &*(ctx as *const FrameSink);
    let bytes = if data.is_null() || len == 0 { &[][..] } else { std::slice::from_raw_parts(data, len) };
    sink(match kind {
        0 => Frame::Text(String::from_utf8_lossy(bytes).into_owned()),
        1 => Frame::Bytes(bytes.to_vec()),
        _ => Frame::Closed,
    })
}

/// The running engine. Dropping it stops it (on the thread that started it: the app's main thread).
pub struct Engine {
    raw: *mut ffi::TogedaEngine,
    _events: Box<Option<EventSink>>,
    #[cfg(target_os = "linux")]
    _keyring: Option<Box<keyring::Keyring>>,
}

// The C++ side guards its own state; the handle only crosses threads to be read (port) or handed a file.
unsafe impl Send for Engine {}

#[derive(Debug)]
pub struct Error(pub String);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the engine didn't start: {}", self.0)
    }
}
impl std::error::Error for Error {}

fn cpath(p: &Path) -> CString {
    CString::new(p.as_os_str().as_encoded_bytes()).unwrap_or_default()
}

unsafe extern "C" fn on_event(ctx: *mut c_void, kind: *const c_char, text: *const c_char) {
    let sink = &*(ctx as *const Option<EventSink>);
    let Some(sink) = sink else { return };
    let kind = CStr::from_ptr(kind).to_string_lossy();
    let text = CStr::from_ptr(text).to_string_lossy().into_owned();
    match kind.as_ref() {
        "opened" => sink(Event::Opened),
        "songFolder" if !text.is_empty() => sink(Event::SongFolder(text.into())),
        "key" | "keyRepeat" if !text.is_empty() => sink(Event::Key { combo: text, repeat: kind == "keyRepeat" }),
        _ => {}
    }
}

impl Engine {
    pub fn start(config: Config) -> Result<Engine, Error> {
        Self::start_with_events(config, None)
    }

    /// `events` is called on the engine's main thread.
    pub fn start_with_events(config: Config, events: Option<EventSink>) -> Result<Engine, Error> {
        std::fs::create_dir_all(&config.data_dir).map_err(|e| Error(format!("{}: {e}", config.data_dir.display())))?;
        let data = cpath(&config.data_dir);
        let origin = CString::new(config.app_origin.clone()).unwrap_or_default();
        let songs = config.songs_dir.as_deref().map(cpath);
        let formats = CString::new(config.formats.clone()).unwrap_or_default();
        let helper = config.plugin_helper.as_deref().map(cpath);
        let events: Box<Option<EventSink>> = Box::new(events);
        #[cfg(target_os = "linux")]
        let keyring = config.keyring.as_deref().and_then(keyring::Keyring::open).map(Box::new);
        #[cfg(target_os = "linux")]
        let (secret_read, secret_write, secret_ctx): (_, _, *mut c_void) = match &keyring {
            Some(k) => (Some(keyring::read as _), Some(keyring::write as _), &**k as *const keyring::Keyring as *mut c_void),
            None => (None, None, std::ptr::null_mut()),
        };
        #[cfg(not(target_os = "linux"))]
        let (secret_read, secret_write, secret_ctx) = (None, None, std::ptr::null_mut());
        let raw_cfg = ffi::Config {
            data_dir: data.as_ptr(),
            port: config.port as c_int,
            app_origin: origin.as_ptr(),
            songs_dir: songs.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            formats: formats.as_ptr(),
            plugin_helper: helper.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            null_out: config.null_out as c_int,
            post: None,
            post_ctx: std::ptr::null_mut(),
            event: Some(on_event),
            event_ctx: &*events as *const Option<EventSink> as *mut c_void,
            own_thread: config.own_thread as c_int,
            secret_read,
            secret_write,
            secret_ctx,
        };
        let mut err = [0 as c_char; 512];
        let raw = unsafe { ffi::togeda_engine_start(&raw_cfg, err.as_mut_ptr(), err.len()) };
        if raw.is_null() {
            let why = unsafe { CStr::from_ptr(err.as_ptr()) }.to_string_lossy().into_owned();
            return Err(Error(if why.is_empty() { "unknown".into() } else { why }));
        }
        Ok(Engine {
            raw,
            _events: events,
            #[cfg(target_os = "linux")]
            _keyring: keyring,
        })
    }

    /// The loopback port the editor's applink connects to (also in app-link.json).
    pub fn port(&self) -> u16 {
        unsafe { ffi::togeda_engine_port(self.raw) as u16 }
    }

    /// A direct connection: `window` for the editor's main one (the engine lets it in as the window at once and sends
    /// hello, then ready), else a plain one as a socket from the window's origin would be (the media connection).
    /// `on` gets what the engine sends, on the engine's threads: it should only hand it on.
    pub fn connect(&self, window: bool, on: impl Fn(Frame) + Send + Sync + 'static) -> Conn {
        let sink: Box<FrameSink> = Box::new(Box::new(on));
        let ctx = &*sink as *const FrameSink as *mut c_void;
        let raw = unsafe { ffi::togeda_engine_connect(self.raw, window as c_int, Some(on_frame), ctx) };
        Conn { raw, _sink: sink }
    }

    /// A .togeda or .dawproject from the Finder.
    pub fn offer_file(&self, path: &Path) {
        let p = cpath(path);
        unsafe { ffi::togeda_engine_offer_file(self.raw, p.as_ptr()) }
    }

    /// The keys a plug-in's window hands back to the editor (`Event::Key`); the rest stay the plug-in's.
    pub fn set_plugin_keys(&self, combos: &[&str]) {
        let owned: Vec<CString> = combos.iter().map(|c| CString::new(*c).unwrap_or_default()).collect();
        let ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        unsafe { ffi::togeda_engine_set_plugin_keys(self.raw, ptrs.as_ptr(), ptrs.len() as c_int) }
    }

    /// Files still uploading, for the Quit question (they go on next time).
    pub fn uploads_pending(&self) -> u32 {
        unsafe { ffi::togeda_engine_uploads_pending(self.raw).max(0) as u32 }
    }
}

/// Direct connections to the engine in `slot`, as applink's opener (`applink::conn::set_local`): what the engine
/// sends goes to the connection's channel; none once the engine is gone. The app and `togeda-play` both open theirs
/// here.
pub fn opener(slot: std::sync::Arc<std::sync::Mutex<Option<Engine>>>) -> applink::Opener {
    struct Pipe(Conn);
    impl applink::Pipe for Pipe {
        fn send_text(&self, t: &str) { self.0.send_text(t) }
        fn send_bytes(&self, b: &[u8]) { self.0.send_bytes(b) }
    }
    std::sync::Arc::new(move |window, tx| {
        let engine = slot.lock().unwrap();
        let conn = engine.as_ref()?.connect(window, move |f| {
            let _ = tx.send(match f {
                Frame::Text(t) => applink::Frame::Text(t),
                Frame::Bytes(b) => applink::Frame::Bytes(b),
                Frame::Closed => applink::Frame::Closed,
            });
        });
        Some(Box::new(Pipe(conn)) as Box<dyn applink::Pipe>)
    })
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { ffi::togeda_engine_stop(self.raw) }
    }
}

#[cfg(test)]
mod side_port_tests {
    use super::side_port;
    use std::path::Path;

    #[test]
    fn side_builds_open_beside_the_installed_app() {
        assert_eq!(side_port(Path::new("/Applications/Togeda.app/Contents/MacOS/Togeda")), 0);
        assert_eq!(side_port(Path::new("/x/Togeda Dev.app/Contents/MacOS/Togeda")), 47810);
        assert_eq!(side_port(Path::new("/Users/Shared/Togeda Edge/Togeda Edge.app/Contents/MacOS/Togeda")), 47820);
        assert_eq!(side_port(Path::new("target/release/gpui-timeline")), 0);
    }
}
