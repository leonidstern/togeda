//! The Swift side (swift/Shell.swift) behind safe Rust calls. On anything but macOS every call is a no-op or
//! answers at once, so the editor's code calls them without cfg and Linux builds and tests don't need Swift.
//! Main thread only, as AppKit is.
#[allow(unused_imports)]
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
mod sys {
    use super::*;
    pub type Void = Option<unsafe extern "C" fn(*mut c_void)>;
    pub type Bool = Option<unsafe extern "C" fn(*mut c_void, i32)>;
    pub type Str = Option<unsafe extern "C" fn(*mut c_void, *const c_char)>;
    pub type Bool2 = Option<unsafe extern "C" fn(*mut c_void, i32, i32)>;
    extern "C" {
        pub fn togeda_shell_launch();
        pub fn togeda_shell_mark(name: *const c_char);
        pub fn togeda_shell_set_busy(busy: i32);
        pub fn togeda_shell_set_edited(on: i32);
        pub fn togeda_shell_launched_at_login() -> i32;
        pub fn togeda_shell_on_should_quit(ctx: *mut c_void, f: Void);
        pub fn togeda_shell_reply_quit(go: i32);
        pub fn togeda_shell_on_memory_pressure(ctx: *mut c_void, f: Bool);
        pub fn togeda_shell_on_access_options(ctx: *mut c_void, f: Bool2);
        pub fn togeda_shell_confirm(title: *const c_char, text: *const c_char, ok: *const c_char, cancel: *const c_char, ctx: *mut c_void, done: Bool);
        pub fn togeda_shell_ask_save(name: *const c_char, ctx: *mut c_void, done: Bool);
        pub fn togeda_shell_note_recent(path: *const c_char);
        pub fn togeda_shell_note_song_folder(folder: *const c_char);
        pub fn togeda_shell_recent(ctx: *mut c_void, each: Str);
        pub fn togeda_shell_clear_recent();
        pub fn togeda_shell_open_panel(ctx: *mut c_void, done: Str);
        pub fn togeda_shell_reveal(path: *const c_char);
        pub fn togeda_shell_window_place_name(ctx: *mut c_void, out: Str);
        pub fn togeda_shell_about();
        pub fn togeda_shell_start_watchdog(data_dir: *const c_char, seconds: f64);
        pub fn togeda_shell_updates_start() -> i32;
        pub fn togeda_shell_check_for_updates() -> i32;
        pub fn togeda_shell_on_update_ready(ctx: *mut c_void, f: Str);
        pub fn togeda_shell_install_update() -> i32;
        pub fn togeda_shell_menus_set();
        pub fn togeda_shell_bring_all_to_front();
        pub fn togeda_shell_keep_on_top(title: *const c_char);
        pub fn togeda_shell_open_at_login() -> i32;
        pub fn togeda_shell_set_open_at_login(on: i32) -> i32;
        pub fn togeda_shell_code_open(runtime: *const c_char, kind: *const c_char, code: *const c_char, w: i32, h: i32) -> *mut c_void;
        pub fn togeda_shell_code_frame(page: *mut c_void, t: f64, w: i32, h: i32, out: *mut u8, cap: usize) -> i32;
        pub fn togeda_shell_code_close(page: *mut c_void);
        pub fn togeda_shell_code_display_p3(on: i32);
        pub fn togeda_shell_watch_keys();
        pub fn togeda_shell_last_key_code() -> i32;
    }
}

#[allow(dead_code)]
fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}
#[allow(dead_code)]
fn cpath(p: &Path) -> CString {
    CString::new(p.as_os_str().as_encoded_bytes()).unwrap_or_default()
}
#[allow(dead_code)]
unsafe fn string(p: *const c_char) -> Option<String> {
    (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
}

/// Call once from GPUI's finish-launching callback: dark appearance, no App Nap, the menus' defaults, and the
/// Quit hook on GPUI's delegate.
pub fn launch() {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_launch()
    }
}

/// A step of the launch ("engine ready", "project open"): a line "<name> <ms> ms" counted from the process's start,
/// in the Mac's log (subsystem app.togeda.shell, category launch) and as a signpost for Instruments. The shell
/// marks "shell launch" and "first window" itself (swift/Marks.swift); crates/app/macos/launch-bench.sh reads them.
pub fn mark(name: &str) {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_mark(c(name).as_ptr())
    }
    #[cfg(not(target_os = "macos"))]
    let _ = name;
}

/// Playing, recording or exporting: the Mac doesn't go to idle sleep meanwhile; false when idle lets it sleep.
/// Call on changes only; repeating the same state is harmless.
/// The window's edited dot (macOS's document edited state): on while a project has unsaved edits.
pub fn set_edited(on: bool) {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_set_edited(on as i32)
    }
    #[cfg(not(target_os = "macos"))]
    let _ = on;
}

pub fn set_busy(busy: bool) {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_set_busy(busy as i32)
    }
    #[cfg(not(target_os = "macos"))]
    let _ = busy;
}

/// Opened at login: the app should wait with no window.
pub fn launched_at_login() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        return sys::togeda_shell_launched_at_login() != 0;
    }
    #[cfg(not(target_os = "macos"))]
    return crate::desktop::launched_at_login();
    #[allow(unreachable_code)]
    false
}

/// Quit asks `ask` first; it must end with `reply_quit(true/false)`, now or later (after a question).
pub fn on_should_quit(ask: impl FnMut() + 'static) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" fn tramp(ctx: *mut c_void) {
            let f = &mut *(ctx as *mut Box<dyn FnMut()>);
            f();
        }
        let boxed: Box<Box<dyn FnMut()>> = Box::new(Box::new(ask));
        unsafe { sys::togeda_shell_on_should_quit(Box::into_raw(boxed) as *mut c_void, Some(tramp)) }
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::on_should_quit(Box::new(ask));
}

/// The Mac's memory is short: `f(true)` when critical, `f(false)` on a warning. Never called without a Mac.
pub fn on_memory_pressure(f: impl FnMut(bool) + 'static) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" fn tramp(ctx: *mut c_void, critical: i32) {
            let f = &mut *(ctx as *mut Box<dyn FnMut(bool)>);
            f(critical != 0);
        }
        let boxed: Box<Box<dyn FnMut(bool)>> = Box::new(Box::new(f));
        unsafe { sys::togeda_shell_on_memory_pressure(Box::into_raw(boxed) as *mut c_void, Some(tramp)) }
    }
    #[cfg(not(target_os = "macos"))]
    drop(f);
}

/// The Mac's Reduce Motion and Keyboard Navigation settings: `f(reduce_motion, full_keyboard)` at once and on each
/// change (Keyboard Navigation is read again whenever Togeda comes to the front).
pub fn on_access_options(f: impl FnMut(bool, bool) + 'static) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" fn tramp(ctx: *mut c_void, reduce: i32, keys: i32) {
            let f = &mut *(ctx as *mut Box<dyn FnMut(bool, bool)>);
            f(reduce != 0, keys != 0);
        }
        let boxed: Box<Box<dyn FnMut(bool, bool)>> = Box::new(Box::new(f));
        unsafe { sys::togeda_shell_on_access_options(Box::into_raw(boxed) as *mut c_void, Some(tramp)) }
    }
    #[cfg(not(target_os = "macos"))]
    drop(f);
}

pub fn reply_quit(go: bool) {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_reply_quit(go as i32)
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::reply_quit(go);
}

/// Quit from the app's own menu or the window's close button. On a Mac false: the caller quits (`cx.quit()`), and
/// NSApp asks the `on_should_quit` hook itself. Elsewhere the hook is asked now and true comes back; it ends with
/// `reply_quit`.
pub fn request_quit() -> bool {
    #[cfg(not(target_os = "macos"))]
    return crate::desktop::request_quit();
    #[allow(unreachable_code)]
    false
}

/// A launch's arguments before the app reads them. On a Mac they stay as they are (Launch Services hands files and
/// links to the running app). Elsewhere a second launch hands its files and togeda-bridge:// links to the running
/// Togeda and gets None (it ends); the first gets its arguments with the first project link made a path, and the
/// other links for `open_urls` once the app runs (crate::single).
pub fn launch_args(args: Vec<String>) -> Option<(Vec<String>, Vec<String>)> {
    #[cfg(not(target_os = "macos"))]
    return crate::desktop::launch_args(args);
    #[allow(unreachable_code)]
    Some((args, Vec::new()))
}

/// What later launches hand over, from now on (another thread). Never on a Mac.
pub fn serve_links(got: impl Fn(Vec<String>) + Send + 'static) {
    #[cfg(not(target_os = "macos"))]
    crate::desktop::serve_links(got);
    #[cfg(target_os = "macos")]
    drop(got);
}

/// An alert with Cancel and `ok`; `done(true)` for `ok`. Without a Mac: `done(true)`.
pub fn confirm(title: &str, text: &str, ok: &str, cancel: &str, done: impl FnOnce(bool) + 'static) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" fn tramp(ctx: *mut c_void, go: i32) {
            let f = Box::from_raw(ctx as *mut Box<dyn FnOnce(bool)>);
            f(go != 0);
        }
        let boxed: Box<Box<dyn FnOnce(bool)>> = Box::new(Box::new(done));
        let (t, x, o, k) = (c(title), c(text), c(ok), c(cancel));
        unsafe {
            sys::togeda_shell_confirm(t.as_ptr(), x.as_ptr(), o.as_ptr(), k.as_ptr(), Box::into_raw(boxed) as *mut c_void, Some(tramp))
        }
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::confirm(title, text, ok, cancel, Box::new(done))
}

/// What to do with unsaved changes before a project closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveAnswer {
    Save,
    DontSave,
    Cancel,
}

/// Apple's "Do you want to save the changes…" (Save, Don't Save, Cancel). Without a Mac: Save.
pub fn ask_save(name: &str, done: impl FnOnce(SaveAnswer) + 'static) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" fn tramp(ctx: *mut c_void, code: i32) {
            let f = Box::from_raw(ctx as *mut Box<dyn FnOnce(SaveAnswer)>);
            f(match code {
                1 => SaveAnswer::Save,
                2 => SaveAnswer::DontSave,
                _ => SaveAnswer::Cancel,
            });
        }
        let boxed: Box<Box<dyn FnOnce(SaveAnswer)>> = Box::new(Box::new(done));
        let n = c(name);
        unsafe { sys::togeda_shell_ask_save(n.as_ptr(), Box::into_raw(boxed) as *mut c_void, Some(tramp)) }
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::ask_save(name, Box::new(done))
}

/// Before Quit or an update's restart: nothing running goes ahead at once, else the question
/// (crate::quit::stopping_text) with `ok` ("Quit", "Restart").
pub fn confirm_stopping(busy: &[String], uploads: u32, title: &str, ok: &str, done: impl FnOnce(bool) + 'static) {
    match crate::quit::stopping_text(busy, uploads) {
        None => done(true),
        Some(text) => confirm(title, &text, ok, "Cancel", done),
    }
}

/// A project file opened: File › Open Recent, the Dock menu, the Finder's recents.
pub fn note_recent(path: &Path) {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_note_recent(cpath(path).as_ptr())
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::note_recent(path);
}

/// The open project's folder (the engine's songFolder event): its .togeda goes into the recents once written.
pub fn note_song_folder(folder: &Path) {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_note_song_folder(cpath(folder).as_ptr())
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::note_song_folder(folder);
}

/// Recent projects still on disk, newest first.
pub fn recent() -> Vec<PathBuf> {
    #[allow(unused_mut)]
    let mut out: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" fn each(ctx: *mut c_void, p: *const c_char) {
            if let Some(s) = string(p) {
                (*(ctx as *mut Vec<PathBuf>)).push(s.into());
            }
        }
        unsafe { sys::togeda_shell_recent(&mut out as *mut Vec<PathBuf> as *mut c_void, Some(each)) }
    }
    #[cfg(not(target_os = "macos"))]
    out.extend(crate::desktop::recent());
    out
}

pub fn clear_recent() {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_clear_recent()
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::clear_recent();
}

/// File › Open…: `done(Some(path))`, or `None` when canceled (off a Mac GPUI's dialog, through `host`; None
/// without an app).
pub fn open_panel(done: impl FnOnce(Option<PathBuf>) + 'static) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" fn tramp(ctx: *mut c_void, p: *const c_char) {
            let f = Box::from_raw(ctx as *mut Box<dyn FnOnce(Option<PathBuf>)>);
            f(string(p).map(PathBuf::from));
        }
        let boxed: Box<Box<dyn FnOnce(Option<PathBuf>)>> = Box::new(Box::new(done));
        unsafe { sys::togeda_shell_open_panel(Box::into_raw(boxed) as *mut c_void, Some(tramp)) }
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::open_panel(Box::new(done))
}

/// Show in Finder (off a Mac, the file manager through GPUI).
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_reveal(cpath(path).as_ptr())
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::reveal(path);
}

/// The key the window's place is kept under: one per screen setup.
pub fn window_place_name() -> String {
    #[allow(unused_mut)]
    let mut out = String::from("TogedaWindow");
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" fn put(ctx: *mut c_void, p: *const c_char) {
            if let Some(s) = string(p) {
                *(ctx as *mut String) = s;
            }
        }
        unsafe { sys::togeda_shell_window_place_name(&mut out as *mut String as *mut c_void, Some(put)) }
    }
    out
}

/// About Togeda, with what's inside and its licences.
pub fn about() {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_about()
    }
    #[cfg(not(target_os = "macos"))]
    crate::desktop::about();
}

/// Main thread silent for more than `seconds`: a line in <data_dir>/hangs.log.
pub fn start_watchdog(data_dir: &Path, seconds: f64) {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_start_watchdog(cpath(data_dir).as_ptr(), seconds)
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (data_dir, seconds);
}

/// Starts Sparkle when the app bundle has it and its public key; false in development builds (no updater). On Linux
/// Togeda's own updater (crates/updates) when the AppImage was built to update.
pub fn updates_start() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        return sys::togeda_shell_updates_start() != 0;
    }
    #[cfg(target_os = "linux")]
    return togeda_updates::start();
    #[allow(unreachable_code)]
    false
}

/// Togeda > Check for Updates…: Sparkle's own window. False without an updater. On Linux a check now; what it finds
/// is `togeda_updates::status()` and, for a newer build, the update bar.
pub fn check_for_updates() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        return sys::togeda_shell_check_for_updates() != 0;
    }
    #[cfg(target_os = "linux")]
    return togeda_updates::check_now();
    #[allow(unreachable_code)]
    false
}

/// `ready(version)` once Sparkle has downloaded an update and holds it for Restart (Swift Updates.swift); called on the
/// main thread, at once when one is already waiting. On Linux from the updater's thread (hence Send).
pub fn on_update_ready(ready: impl FnMut(String) + Send + 'static) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" fn tramp(ctx: *mut c_void, v: *const c_char) {
            let f = &mut *(ctx as *mut Box<dyn FnMut(String)>);
            f(string(v).unwrap_or_default());
        }
        let boxed: Box<Box<dyn FnMut(String)>> = Box::new(Box::new(ready));
        unsafe { sys::togeda_shell_on_update_ready(Box::into_raw(boxed) as *mut c_void, Some(tramp)) }
    }
    #[cfg(target_os = "linux")]
    togeda_updates::on_update_ready(ready);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    drop(ready);
}

/// The update bar's Restart: Sparkle installs the waiting update, quits and opens Togeda again. False when none waits.
/// On Linux the new AppImage takes the old one's place and starts once this process ends: the caller quits Togeda.
pub fn install_update() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        return sys::togeda_shell_install_update() != 0;
    }
    #[cfg(target_os = "linux")]
    return togeda_updates::install_update();
    #[allow(unreachable_code)]
    false
}

/// Call after each `cx.set_menus`: "Window" and "Help" become the Mac's Window menu (its window list) and Help
/// menu (the system's search field).
pub fn menus_set() {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_menus_set()
    }
}

/// Window > Bring All to Front.
pub fn bring_all_to_front() {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_bring_all_to_front()
    }
}

/// The window titled `title` stays above other apps' windows too, also while Togeda isn't in front (Keep Picture on
/// Top: GPUI's floating windows are panels, which hide when the app is behind).
pub fn keep_on_top(title: &str) {
    #[cfg(target_os = "macos")]
    unsafe {
        let t = c(title);
        sys::togeda_shell_keep_on_top(t.as_ptr())
    }
    #[cfg(not(target_os = "macos"))]
    let _ = title;
}

/// Open at Login (the system's login items; on Linux an XDG autostart entry): Some(on), or None where it can't
/// (before macOS 13, or neither).
pub fn open_at_login() -> Option<bool> {
    #[cfg(target_os = "macos")]
    unsafe {
        let v = sys::togeda_shell_open_at_login();
        return (v >= 0).then_some(v == 1);
    }
    #[cfg(not(target_os = "macos"))]
    return crate::desktop::open_at_login();
    #[allow(unreachable_code)]
    None
}

/// Turns Open at Login on or off; true when it took.
pub fn set_open_at_login(on: bool) -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        return sys::togeda_shell_set_open_at_login(on as i32) != 0;
    }
    #[cfg(not(target_os = "macos"))]
    return crate::desktop::set_open_at_login(on);
    #[allow(unreachable_code)]
    {
        let _ = on;
        false
    }
}

/// An animated .svg or .html picture drawn in a web view off screen (swift/CodePicture.swift). Open it on the main
/// thread; ask for frames from any other thread.
#[allow(dead_code)]
pub struct CodePage(*mut c_void);
// The page lives on the main thread; the handle only asks it for frames and closes it there.
unsafe impl Send for CodePage {}

impl CodePage {
    /// Frames in Display P3 instead of sRGB, for windows color-managed in Display P3 (the app's). Every page.
    pub fn display_p3(on: bool) {
        #[cfg(target_os = "macos")]
        unsafe { sys::togeda_shell_code_display_p3(on as i32) }
        #[cfg(not(target_os = "macos"))]
        let _ = on;
    }
    /// `runtime`: crates/app/src/picture-frame.js's text; `kind` "svg" or "html"; the page's own size. None off a Mac.
    pub fn open(runtime: &str, kind: &str, code: &str, w: u32, h: u32) -> Option<CodePage> {
        #[cfg(target_os = "macos")]
        unsafe {
            let (r, k, t) = (c(runtime), c(kind), c(code));
            let p = sys::togeda_shell_code_open(r.as_ptr(), k.as_ptr(), t.as_ptr(), w as i32, h as i32);
            return (!p.is_null()).then_some(CodePage(p));
        }
        #[cfg(not(target_os = "macos"))]
        { let _ = (runtime, kind, code, w, h); None }
    }
    /// The page at `t` seconds as `w`×`h` RGBA; None while it loads (or after 3 s without an answer). Not the main thread.
    pub fn frame(&mut self, t: f64, w: u32, h: u32) -> Option<Vec<u8>> {
        #[cfg(target_os = "macos")]
        unsafe {
            let mut buf = vec![0u8; w as usize * h as usize * 4];
            return (sys::togeda_shell_code_frame(self.0, t, w as i32, h as i32, buf.as_mut_ptr(), buf.len()) == 0).then_some(buf);
        }
        #[cfg(not(target_os = "macos"))]
        { let _ = (t, w, h); None }
    }
}

impl Drop for CodePage {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        unsafe { sys::togeda_shell_code_close(self.0) }
    }
}

/// From now on each key's Mac key code is noted before GPUI sees it (swift/Keys.swift), for `last_key_code`.
pub fn watch_keys() {
    #[cfg(target_os = "macos")]
    unsafe {
        sys::togeda_shell_watch_keys()
    }
}

/// The Mac key code of the key being handled now, taken once (the keypad's keys type the same characters as the
/// main keys). None without a Mac or a key.
pub fn last_key_code() -> Option<u16> {
    #[cfg(target_os = "macos")]
    unsafe {
        let c = sys::togeda_shell_last_key_code();
        return (c >= 0).then_some(c as u16);
    }
    #[allow(unreachable_code)]
    None
}

/// The pointer while a value drags (Live; Leo 2026-12-05, value drags option 4): hidden from the press's first move,
/// and back where it was then when it lets go. CoreGraphics, no Swift.
#[cfg(target_os = "macos")]
mod pointer_sys {
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct CGPoint { pub x: f64, pub y: f64 }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        pub fn CGMainDisplayID() -> u32;
        pub fn CGDisplayHideCursor(display: u32) -> i32;
        pub fn CGDisplayShowCursor(display: u32) -> i32;
        pub fn CGWarpMouseCursorPosition(p: CGPoint) -> i32;
        pub fn CGAssociateMouseAndMouseCursorPosition(connected: i32) -> i32;
        pub fn CGEventCreate(source: *const std::ffi::c_void) -> *const std::ffi::c_void;
        pub fn CGEventGetLocation(event: *const std::ffi::c_void) -> CGPoint;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        pub fn CFRelease(cf: *const std::ffi::c_void);
    }
}

/// Where the pointer was when it was hidden (global points), to put it back.
#[cfg(target_os = "macos")]
static POINTER_AT: std::sync::Mutex<Option<(f64, f64)>> = std::sync::Mutex::new(None);

/// Keeps where the pointer is now, at a press that may become a drag: `pointer_show` puts it back exactly there
/// (CodeRabbit on #737: kept at the first move, it came back a few points off).
pub fn pointer_mark() {
    #[cfg(target_os = "macos")]
    unsafe {
        let e = pointer_sys::CGEventCreate(std::ptr::null());
        if !e.is_null() {
            let p = pointer_sys::CGEventGetLocation(e);
            pointer_sys::CFRelease(e);
            *POINTER_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((p.x, p.y));
        }
    }
}

/// Hides the pointer (once per `pointer_show`); where it goes back is the press's (`pointer_mark`), else here.
pub fn pointer_hide() {
    #[cfg(target_os = "macos")]
    unsafe {
        if POINTER_AT.lock().unwrap_or_else(|e| e.into_inner()).is_none() { pointer_mark(); }
        pointer_sys::CGDisplayHideCursor(pointer_sys::CGMainDisplayID());
    }
}

/// Puts the pointer back where `pointer_hide` found it and shows it. A warp holds the mouse still for a moment unless
/// it is joined to the pointer again at once.
pub fn pointer_show() {
    #[cfg(target_os = "macos")]
    unsafe {
        if let Some((x, y)) = POINTER_AT.lock().unwrap_or_else(|e| e.into_inner()).take() {
            pointer_sys::CGWarpMouseCursorPosition(pointer_sys::CGPoint { x, y });
            pointer_sys::CGAssociateMouseAndMouseCursorPosition(1);
        }
        pointer_sys::CGDisplayShowCursor(pointer_sys::CGMainDisplayID());
    }
}
