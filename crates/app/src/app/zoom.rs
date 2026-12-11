//! UI zoom (Settings › General › Zoom, Leo 2026-12-04, "build ui zoom in settings as well", "can u do as plugin without
//! fork?"): the whole editor drawn bigger or smaller, sharp, with no change to GPUI. Togeda hands GPUI its own platform,
//! which wraps the Mac's: every window it opens is wrapped too, and tells GPUI its scale factor is the screen's times
//! the zoom and its size the real one divided by it. GPUI then lays out in fewer (or more) points and rasterizes text
//! and paths at the larger scale, so nothing is a stretched bitmap. Pointer positions come in divided by the zoom.
//! Plug-in windows and the menu bar are the Mac's own, untouched. The delegation below is every Platform and
//! PlatformWindow method of GPUI (0.3.0) passed through.
#![allow(clippy::too_many_arguments)]
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::Result;
use futures::channel::oneshot;
use gpui::*;
use smallvec::SmallVec;

/// Live's steps (Leo: "in Live's steps"): 50 to 200 %.
pub const STEPS: [u32; 7] = [50, 75, 100, 125, 150, 175, 200];

static ZOOM: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0

/// The zoom in use (1.0 = 100 %).
pub fn zoom() -> f32 { f32::from_bits(ZOOM.load(Ordering::Relaxed)) }
/// The zoom in use, in percent (the setting's value).
pub fn percent() -> u32 { (zoom() * 100.0).round() as u32 }

/// The zoom this Mac keeps (prefs `uiZoom`, percent), clamped to the steps' range.
pub fn saved() -> u32 {
    editor_core::prefs::get("uiZoom").and_then(|v| v.as_u64()).map(|p| (p as u32).clamp(STEPS[0], STEPS[STEPS.len() - 1])).unwrap_or(100)
}
/// Puts the kept zoom in use before the first window opens (`TOGEDA_ZOOM`, percent, first: the lab and pictures).
pub fn load() {
    let p = std::env::var("TOGEDA_ZOOM").ok().and_then(|v| v.trim_end_matches('%').parse::<u32>().ok()).map(|p| p.clamp(STEPS[0], STEPS[STEPS.len() - 1])).unwrap_or_else(saved);
    ZOOM.store((p as f32 / 100.0).to_bits(), Ordering::Relaxed);
}

/// The app on the Mac's platform, every window zoomed (in place of `gpui_platform::application()`).
pub fn application() -> Application {
    load();
    Application::with_platform(Rc::new(ZoomPlatform(gpui_platform::current_platform(false))))
}

thread_local! {
    /// Each open window's resize callback and the screen's last size and scale for it: a new zoom resizes every window.
    static WINDOWS: RefCell<Vec<std::rc::Weak<Hook>>> = const { RefCell::new(Vec::new()) };
}
struct Hook {
    cb: RefCell<Option<Box<dyn FnMut(Size<Pixels>, f32)>>>,
    raw: Cell<(Size<Pixels>, f32)>,
    /// Where the editor asked for the window buttons (its points), to move them at a new zoom.
    lights: Cell<Option<Point<Pixels>>>,
}

/// `set_traffic_light_position` with this asks a zoomed window to put its buttons where the editor last asked, at the
/// zoom in use (the window is GPUI's to reach, not this hook's).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn again() -> Point<Pixels> { point(px(f32::NAN), px(f32::NAN)) }

/// The Mac's window buttons stay their own size (16 points high) and as far from the left as ever (the toolbar leaves
/// them the same real room, timeline_toolbar.rs), centered on the editor's row at the zoom.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn lights_at(p: Point<Pixels>, z: f32) -> Point<Pixels> { point(p.x, (p.y + px(8.)) * z - px(8.)) }  // ds-ok: platform points, not a design size

/// Picks a zoom (percent), keeps it in prefs and redraws every window at it.
pub fn set(percent: u32, cx: &mut App) {
    let p = percent.clamp(STEPS[0], STEPS[STEPS.len() - 1]);
    editor_core::prefs::set("uiZoom", p.into());
    set_now(p as f32 / 100.0, cx);
}
/// The zoom for this run only (tests, pictures).
pub fn set_now(z: f32, cx: &mut App) {
    ZOOM.store(z.to_bits(), Ordering::Relaxed);
    // The windows' resize callbacks borrow the app: they run from a task, outside this update.
    cx.spawn(async move |cx| {
        let hooks: Vec<Rc<Hook>> = WINDOWS.with(|w| { let mut w = w.borrow_mut(); w.retain(|h| h.strong_count() > 0); w.iter().filter_map(|h| h.upgrade()).collect() });
        for h in hooks {
            let (size, scale) = h.raw.get();
            if let Some(cb) = h.cb.borrow_mut().as_mut() { cb(div_size(size, z), scale * z); }
        }
        #[cfg(target_os = "macos")]
        for w in cx.update(|cx| cx.windows()) { let _ = cx.update_window(w, |_, window, _| window.set_traffic_light_position(again())); }
    }).detach();
}

fn div_size(s: Size<Pixels>, z: f32) -> Size<Pixels> { size(s.width / z, s.height / z) }
fn div_pt(p: Point<Pixels>, z: f32) -> Point<Pixels> { point(p.x / z, p.y / z) }
fn mul_pt(p: Point<Pixels>, z: f32) -> Point<Pixels> { point(p.x * z, p.y * z) }
/// Native bounds (screen points) in layout units: origin and size divided by the zoom.
fn bounds_to_layout(b: Bounds<Pixels>, z: f32) -> Bounds<Pixels> { Bounds { origin: div_pt(b.origin, z), size: div_size(b.size, z) } }

/// A pointer or drop position from the screen, in the zoomed window's points.
fn zoom_input(e: PlatformInput, z: f32) -> PlatformInput {
    use PlatformInput as P;
    match e {
        P::MouseDown(mut m) => { m.position = div_pt(m.position, z); P::MouseDown(m) }
        P::MouseUp(mut m) => { m.position = div_pt(m.position, z); P::MouseUp(m) }
        P::MousePressure(mut m) => { m.position = div_pt(m.position, z); P::MousePressure(m) }
        P::MouseMove(mut m) => { m.position = div_pt(m.position, z); P::MouseMove(m) }
        P::MouseExited(mut m) => { m.position = div_pt(m.position, z); P::MouseExited(m) }
        P::Scroll(mut s) => {
            s.position = div_pt(s.position, z);
            if let ScrollDelta::Pixels(d) = s.delta { s.delta = ScrollDelta::Pixels(div_pt(d, z)); }
            P::Scroll(s)
        }
        P::Pinch(mut p) => { p.position = div_pt(p.position, z); P::Pinch(p) }
        P::FileDrop(FileDropEvent::Entered { position, paths }) => P::FileDrop(FileDropEvent::Entered { position: div_pt(position, z), paths }),
        P::FileDrop(FileDropEvent::Pending { position }) => P::FileDrop(FileDropEvent::Pending { position: div_pt(position, z) }),
        P::FileDrop(FileDropEvent::Submit { position }) => P::FileDrop(FileDropEvent::Submit { position: div_pt(position, z) }),
        other => other,
    }
}

/// Linux's keys as the Mac's: Ctrl is the command key (Togeda's "cmd-" keys, Ctrl+S, Ctrl+Z, Ctrl-click) and the
/// Super key stands for the Mac's Control, so every key table, binding and modifier check is written once, in the
/// Mac's words, and the menus show them in Linux's ("Ctrl+S", commands::label). A no-op on a Mac.
fn os_mods(m: &mut Modifiers) {
    if cfg!(any(target_os = "linux", target_os = "freebsd")) { std::mem::swap(&mut m.control, &mut m.platform); }
}
fn os_keys(e: PlatformInput) -> PlatformInput {
    use PlatformInput as P;
    match e {
        P::KeyDown(mut k) => { os_mods(&mut k.keystroke.modifiers); P::KeyDown(k) }
        P::KeyUp(mut k) => { os_mods(&mut k.keystroke.modifiers); P::KeyUp(k) }
        P::ModifiersChanged(mut m) => { os_mods(&mut m.modifiers); P::ModifiersChanged(m) }
        P::MouseDown(mut m) => { os_mods(&mut m.modifiers); P::MouseDown(m) }
        P::MouseUp(mut m) => { os_mods(&mut m.modifiers); P::MouseUp(m) }
        P::MouseMove(mut m) => { os_mods(&mut m.modifiers); P::MouseMove(m) }
        P::MouseExited(mut m) => { os_mods(&mut m.modifiers); P::MouseExited(m) }
        P::Scroll(mut s) => { os_mods(&mut s.modifiers); P::Scroll(s) }
        other => other,
    }
}

/// The Mac's platform with every window it opens zoomed.
pub struct ZoomPlatform(pub Rc<dyn Platform>);

/// A window that draws the editor at the zoom.
pub struct ZoomWindow(Box<dyn PlatformWindow>, Rc<Hook>);

// ---- passed through

impl Platform for ZoomPlatform {
    fn platform_info(&self) -> PlatformInfo { self.0.platform_info() }
    fn background_executor(&self) -> BackgroundExecutor { self.0.background_executor() }
    fn foreground_executor(&self) -> ForegroundExecutor { self.0.foreground_executor() }
    fn text_system(&self) -> Arc<dyn PlatformTextSystem> { self.0.text_system() }
    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>) { self.0.run(on_finish_launching) }
    fn quit(&self) { self.0.quit() }
    fn set_initial_windowing(&self, _request: WindowingRequest) { self.0.set_initial_windowing(_request) }
    fn request_windowing(&self, _request: WindowingRequest) -> Task<anyhow::Result<()>> { self.0.request_windowing(_request) }
    fn restart(&self, binary_path: Option<PathBuf>, arguments: Vec<OsString>) { self.0.restart(binary_path, arguments) }
    fn activate(&self, ignoring_other_apps: bool) { self.0.activate(ignoring_other_apps) }
    fn set_activation_policy(&self, _policy: ActivationPolicy) { self.0.set_activation_policy(_policy) }
    fn hide(&self) { self.0.hide() }
    fn hide_other_apps(&self) { self.0.hide_other_apps() }
    fn unhide_other_apps(&self) { self.0.unhide_other_apps() }
    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> { self.0.displays() }
    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> { self.0.primary_display() }
    fn on_displays_changed(&self, callback: Box<dyn FnMut()>) { self.0.on_displays_changed(callback) }
    fn active_window(&self) -> Option<AnyWindowHandle> { self.0.active_window() }
    fn window_stack(&self) -> Option<Vec<AnyWindowHandle>> { self.0.window_stack() }
    fn is_screen_capture_supported(&self) -> bool { self.0.is_screen_capture_supported() }
    fn screen_capture_sources(
        &self,
    ) -> oneshot::Receiver<anyhow::Result<Vec<Rc<dyn ScreenCaptureSource>>>> { self.0.screen_capture_sources() }
    fn window_appearance(&self) -> WindowAppearance { self.0.window_appearance() }
    fn set_window_appearance(&self, _appearance: Option<WindowAppearance>) { self.0.set_window_appearance(_appearance) }
    fn button_layout(&self) -> Option<WindowButtonLayout> { self.0.button_layout() }
    fn text_scale_factor(&self) -> f32 { self.0.text_scale_factor() }
    fn on_text_scale_factor_change(&self, _callback: Box<dyn FnMut()>) { self.0.on_text_scale_factor_change(_callback) }
    fn open_url(&self, url: &str) { self.0.open_url(url) }
    fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>) { self.0.on_open_urls(callback) }
    fn register_url_scheme(&self, url: &str) -> Task<Result<()>> { self.0.register_url_scheme(url) }
    fn prompt_for_paths(
        &self,
        options: PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> { self.0.prompt_for_paths(options) }
    fn prompt_for_new_path(
        &self,
        directory: &Path,
        suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>> { self.0.prompt_for_new_path(directory, suggested_name) }
    fn can_select_mixed_files_and_dirs(&self) -> bool { self.0.can_select_mixed_files_and_dirs() }
    fn reveal_path(&self, path: &Path) { self.0.reveal_path(path) }
    fn open_with_system(&self, path: &Path) { self.0.open_with_system(path) }
    fn on_quit(&self, callback: Box<dyn FnMut() -> bool>) { self.0.on_quit(callback) }
    fn on_reopen(&self, callback: Box<dyn FnMut()>) { self.0.on_reopen(callback) }
    fn on_system_sleep(&self, callback: Box<dyn FnMut()>) { self.0.on_system_sleep(callback) }
    fn on_system_wake(&self, callback: Box<dyn FnMut()>) { self.0.on_system_wake(callback) }
    fn on_app_lifecycle(&self, _callback: Box<dyn FnMut(AppLifecyclePhase)>) { self.0.on_app_lifecycle(_callback) }
    fn on_memory_warning(&self, _callback: Box<dyn FnMut()>) { self.0.on_memory_warning(_callback) }
    fn gestures(&self) -> Option<Rc<dyn PlatformGestures>> { self.0.gestures() }
    fn set_menus(&self, menus: Vec<Menu>, keymap: &Keymap) { self.0.set_menus(menus, keymap) }
    fn get_menus(&self) -> Option<Vec<OwnedMenu>> { self.0.get_menus() }
    fn set_dock_menu(&self, menu: Vec<MenuItem>, keymap: &Keymap) { self.0.set_dock_menu(menu, keymap) }
    fn perform_dock_menu_action(&self, _action: usize) { self.0.perform_dock_menu_action(_action) }
    fn add_recent_document(&self, _path: &Path) { self.0.add_recent_document(_path) }
    fn update_jump_list(
        &self,
        _menus: Vec<MenuItem>,
        _entries: Vec<SmallVec<[PathBuf; 2]>>,
    ) -> Task<Vec<SmallVec<[PathBuf; 2]>>> { self.0.update_jump_list(_menus, _entries) }
    fn on_app_menu_action(&self, callback: Box<dyn FnMut(&dyn Action)>) { self.0.on_app_menu_action(callback) }
    fn on_will_open_app_menu(&self, callback: Box<dyn FnMut()>) { self.0.on_will_open_app_menu(callback) }
    fn on_validate_app_menu_command(&self, callback: Box<dyn FnMut(&dyn Action) -> bool>) { self.0.on_validate_app_menu_command(callback) }
    fn debug_state(&self) -> serde_json::Value { self.0.debug_state() }
    fn thermal_state(&self) -> ThermalState { self.0.thermal_state() }
    fn on_thermal_state_change(&self, callback: Box<dyn FnMut()>) { self.0.on_thermal_state_change(callback) }
    fn prevent_idle_sleep(&self, reason: &str) -> Task<Result<ActivityGuard>> { self.0.prevent_idle_sleep(reason) }
    fn power_mode(&self) -> PowerMode { self.0.power_mode() }
    fn on_power_mode_change(&self, _callback: Box<dyn FnMut()>) { self.0.on_power_mode_change(_callback) }
    fn set_app_identity(&self, identifier: &str, name: &str) { self.0.set_app_identity(identifier, name) }
    fn show_system_notification(&self, notification: SystemNotification) { self.0.show_system_notification(notification) }
    fn dismiss_system_notification(&self, tag: &str) -> Task<()> { self.0.dismiss_system_notification(tag) }
    fn on_system_notification_response(
        &self,
        callback: Box<dyn FnMut(SystemNotificationResponse)>,
    ) { self.0.on_system_notification_response(callback) }
    fn compositor_name(&self) -> &'static str { self.0.compositor_name() }
    fn graphical_environment(&self) -> Option<GraphicalEnvironment> { self.0.graphical_environment() }
    fn app_path(&self) -> Result<PathBuf> { self.0.app_path() }
    fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf> { self.0.path_for_auxiliary_executable(name) }
    fn set_cursor_style(&self, style: CursorStyle) { self.0.set_cursor_style(style) }
    fn hide_cursor_until_mouse_moves(&self) { self.0.hide_cursor_until_mouse_moves() }
    fn is_cursor_visible(&self) -> bool { self.0.is_cursor_visible() }
    fn should_auto_hide_scrollbars(&self) -> bool { self.0.should_auto_hide_scrollbars() }
    fn read_from_clipboard(&self) -> Option<ClipboardItem> { self.0.read_from_clipboard() }
    fn write_to_clipboard(&self, item: ClipboardItem) { self.0.write_to_clipboard(item) }
    fn read_from_clipboard_async(&self) -> Task<Result<Option<ClipboardItem>, ClipboardReadError>> { self.0.read_from_clipboard_async() }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn read_from_primary(&self) -> Option<ClipboardItem> { self.0.read_from_primary() }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn write_to_primary(&self, item: ClipboardItem) { self.0.write_to_primary(item) }
    #[cfg(target_os = "macos")]
    fn read_from_find_pasteboard(&self) -> Option<ClipboardItem> { self.0.read_from_find_pasteboard() }
    #[cfg(target_os = "macos")]
    fn write_to_find_pasteboard(&self, item: ClipboardItem) { self.0.write_to_find_pasteboard(item) }
    fn write_credentials(&self, url: &str, username: &str, password: &[u8]) -> Task<Result<()>> { self.0.write_credentials(url, username, password) }
    #[cfg(target_os = "macos")]
    fn write_credentials_if_not_exists(
        &self,
        _url: &str,
        _username: &str,
        _password: &[u8],
    ) -> Task<Result<bool>> { self.0.write_credentials_if_not_exists(_url, _username, _password) }
    fn read_credentials(&self, url: &str) -> Task<Result<Option<(String, Vec<u8>)>>> { self.0.read_credentials(url) }
    fn delete_credentials(&self, url: &str) -> Task<Result<()>> { self.0.delete_credentials(url) }
    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> { self.0.keyboard_layout() }
    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> { self.0.keyboard_mapper() }
    fn on_keyboard_layout_change(&self, callback: Box<dyn FnMut()>) { self.0.on_keyboard_layout_change(callback) }
    fn open_window(&self, handle: AnyWindowHandle, mut options: WindowParams) -> anyhow::Result<Box<dyn PlatformWindow>> {
        let lights = options.titlebar.as_ref().and_then(|t| t.traffic_light_position);
        if let (Some(t), Some(p)) = (options.titlebar.as_mut(), lights) { t.traffic_light_position = Some(lights_at(p, zoom())); }
        let w = self.0.open_window(handle, options)?;
        let hook = Rc::new(Hook { cb: RefCell::new(None), raw: Cell::new((w.content_size(), w.scale_factor())), lights: Cell::new(lights) });
        WINDOWS.with(|ws| ws.borrow_mut().push(Rc::downgrade(&hook)));
        Ok(Box::new(ZoomWindow(w, hook)))
    }
}

impl PlatformWindow for ZoomWindow {
    fn bounds(&self) -> Bounds<Pixels> { self.0.bounds() }
    fn is_maximized(&self) -> bool { self.0.is_maximized() }
    fn window_bounds(&self) -> WindowBounds { self.0.window_bounds() }
    // In layout units like content_size: the native points divided by the zoom.
    fn visual_viewport_bounds(&self) -> Bounds<Pixels> { bounds_to_layout(self.0.visual_viewport_bounds(), zoom()) }
    fn on_visual_viewport_changed(&self, _callback: Box<dyn FnMut()>) { self.0.on_visual_viewport_changed(_callback) }
    fn prepare_frame(&self) -> bool { self.0.prepare_frame() }
    fn appearance(&self) -> WindowAppearance { self.0.appearance() }
    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> { self.0.display() }
    fn modifiers(&self) -> Modifiers { let mut m = self.0.modifiers(); os_mods(&mut m); m }
    fn capslock(&self) -> Capslock { self.0.capslock() }
    // TODO(zoom): AppKit places the IME candidate window from the handler's bounds_for_range, in layout units, so at a zoom
    // other than 100 % it sits off by the zoom. GPUI's PlatformInputHandler keeps its handler private, so it can't be
    // wrapped here without a fork; update_ime_position (below) is scaled.
    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) { self.0.set_input_handler(input_handler) }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> { self.0.take_input_handler() }
    fn set_text_input_configuration(&mut self, _configuration: TextInputConfiguration) { self.0.set_text_input_configuration(_configuration) }
    fn prompt(
        &self,
        level: PromptLevel,
        msg: &str,
        detail: Option<&str>,
        answers: &[PromptButton],
    ) -> Option<oneshot::Receiver<usize>> { self.0.prompt(level, msg, detail, answers) }
    fn activate(&self) { self.0.activate() }
    fn request_attention(&self) { self.0.request_attention() }
    fn is_active(&self) -> bool { self.0.is_active() }
    fn visibility(&self) -> WindowVisibility { self.0.visibility() }
    fn is_hovered(&self) -> bool { self.0.is_hovered() }
    fn background_appearance(&self) -> WindowBackgroundAppearance { self.0.background_appearance() }
    fn set_title(&mut self, title: &str) { self.0.set_title(title) }
    fn set_background_appearance(&self, background_appearance: WindowBackgroundAppearance) { self.0.set_background_appearance(background_appearance) }
    fn minimize(&self) { self.0.minimize() }
    fn zoom(&self) { self.0.zoom() }
    fn toggle_fullscreen(&self) { self.0.toggle_fullscreen() }
    fn is_fullscreen(&self) -> bool { self.0.is_fullscreen() }
    fn debug_state(&self) -> serde_json::Value { self.0.debug_state() }
    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> { self.0.frame_waker() }
    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) { self.0.on_request_frame(callback) }
    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) { self.0.on_active_status_change(callback) }
    fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>) { self.0.on_visibility_change(callback) }
    fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>) { self.0.on_hover_status_change(callback) }
    fn on_moved(&self, callback: Box<dyn FnMut()>) { self.0.on_moved(callback) }
    fn on_display_changed(&self, callback: Box<dyn FnMut()>) { self.0.on_display_changed(callback) }
    fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>) { self.0.on_should_close(callback) }
    fn on_hit_test_window_control(&self, callback: Box<dyn FnMut() -> Option<WindowControlArea>>) { self.0.on_hit_test_window_control(callback) }
    fn on_close(&self, callback: Box<dyn FnOnce()>) { self.0.on_close(callback) }
    unsafe fn attach_native_view(
        &self,
        _id: gpui::NativeViewId,
        _view: std::ptr::NonNull<std::ffi::c_void>,
    ) -> Option<Box<dyn std::any::Any>> { unsafe { self.0.attach_native_view(_id, _view) } }
    fn set_focused_native_view(&self, _id: Option<gpui::NativeViewId>) { self.0.set_focused_native_view(_id) }
    fn on_hit_test_native_view(
        &self,
        _callback: Box<dyn FnMut(Point<Pixels>) -> Option<gpui::NativeViewId>>,
    ) { self.0.on_hit_test_native_view(_callback) }
    fn on_native_view_focused(&self, _callback: Box<dyn FnMut(gpui::NativeViewId)>) { self.0.on_native_view_focused(_callback) }
    fn on_key_down_before_native_view(
        &self,
        _callback: Box<dyn FnMut(gpui::KeyDownEvent) -> bool>,
    ) { self.0.on_key_down_before_native_view(_callback) }
    fn on_appearance_changed(&self, callback: Box<dyn FnMut()>) { self.0.on_appearance_changed(callback) }
    fn on_button_layout_changed(&self, _callback: Box<dyn FnMut()>) { self.0.on_button_layout_changed(_callback) }
    fn draw(&self, scene: &Scene) { self.0.draw(scene) }
    fn schedule_frame(&self) { self.0.schedule_frame() }
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> { self.0.sprite_atlas() }
    fn is_subpixel_rendering_supported(&self) -> bool { self.0.is_subpixel_rendering_supported() }
    fn get_title(&self) -> String { self.0.get_title() }
    fn tabbed_windows(&self) -> Option<Vec<SystemWindowTab>> { self.0.tabbed_windows() }
    fn tab_bar_visible(&self) -> bool { self.0.tab_bar_visible() }
    fn set_edited(&mut self, _edited: bool) { self.0.set_edited(_edited) }
    fn set_document_path(&self, _path: Option<&std::path::Path>) { self.0.set_document_path(_path) }
    fn can_preview_files(&self) -> bool { self.0.can_preview_files() }
    fn preview_file(&self, _path: &Path, _dismiss_keystrokes: Vec<KeybindingKeystroke>) { self.0.preview_file(_path, _dismiss_keystrokes) }
    fn toggle_simple_fullscreen(&self) { self.0.toggle_simple_fullscreen() }
    fn is_simple_fullscreen(&self) -> bool { self.0.is_simple_fullscreen() }
    #[cfg(target_os = "macos")]
    fn set_traffic_light_position(&self, position: Point<Pixels>) {
        if !f32::from(position.x).is_nan() { self.1.lights.set(Some(position)); }
        if let Some(p) = self.1.lights.get() { self.0.set_traffic_light_position(lights_at(p, zoom())) }
    }
    #[cfg(target_os = "macos")]
    fn set_native_titlebar_visibility(&self, _visible: bool) { self.0.set_native_titlebar_visibility(_visible) }
    fn show_character_palette(&self) { self.0.show_character_palette() }
    fn titlebar_double_click(&self, _is_resizable: bool, _is_minimizable: bool) { self.0.titlebar_double_click(_is_resizable, _is_minimizable) }
    fn on_move_tab_to_new_window(&self, _callback: Box<dyn FnMut()>) { self.0.on_move_tab_to_new_window(_callback) }
    fn on_merge_all_windows(&self, _callback: Box<dyn FnMut()>) { self.0.on_merge_all_windows(_callback) }
    fn on_select_previous_tab(&self, _callback: Box<dyn FnMut()>) { self.0.on_select_previous_tab(_callback) }
    fn on_select_next_tab(&self, _callback: Box<dyn FnMut()>) { self.0.on_select_next_tab(_callback) }
    fn on_toggle_tab_bar(&self, _callback: Box<dyn FnMut()>) { self.0.on_toggle_tab_bar(_callback) }
    fn merge_all_windows(&self) { self.0.merge_all_windows() }
    fn move_tab_to_new_window(&self) { self.0.move_tab_to_new_window() }
    fn toggle_window_tab_overview(&self) { self.0.toggle_window_tab_overview() }
    fn set_tabbing_identifier(&self, _identifier: Option<String>) { self.0.set_tabbing_identifier(_identifier) }
    fn native_window_state(&self) -> Option<Vec<u8>> { self.0.native_window_state() }
    fn restore_native_window_state(&self, _state: &[u8]) { self.0.restore_native_window_state(_state) }
    fn inner_window_bounds(&self) -> WindowBounds { self.0.inner_window_bounds() }
    fn request_decorations(&self, _decorations: WindowDecorations) { self.0.request_decorations(_decorations) }
    fn show_window_menu(&self, p: Point<Pixels>) { self.0.show_window_menu(mul_pt(p, zoom())) }
    fn start_window_move(&self) { self.0.start_window_move() }
    fn can_start_external_drag(&self) -> bool { self.0.can_start_external_drag() }
    fn start_external_drag(&self, _payload: &ExternalDragPayload) -> bool { self.0.start_external_drag(_payload) }
    fn start_window_resize(&self, _edge: ResizeEdge) { self.0.start_window_resize(_edge) }
    fn set_exclusive_zone(&self, _zone: Pixels) { self.0.set_exclusive_zone(_zone) }
    fn set_input_region(&self, _region: Option<&[Bounds<Pixels>]>) { self.0.set_input_region(_region) }
    fn window_decorations(&self) -> Decorations { self.0.window_decorations() }
    fn set_app_id(&mut self, _app_id: &str) { self.0.set_app_id(_app_id) }
    fn map_window(&mut self) -> anyhow::Result<()> { self.0.map_window() }
    fn window_controls(&self) -> WindowControls { self.0.window_controls() }
    fn set_client_inset(&self, _inset: Pixels) { self.0.set_client_inset(_inset) }
    fn set_client_corner_radii(&self, _radii: Corners<Pixels>) { self.0.set_client_corner_radii(_radii) }
    fn gpu_specs(&self) -> Option<GpuSpecs> { self.0.gpu_specs() }
    fn update_ime_position(&self, b: Bounds<Pixels>) { let z = zoom(); self.0.update_ime_position(Bounds { origin: mul_pt(b.origin, z), size: size(b.size.width * z, b.size.height * z) }) }
    fn insets(&self) -> WindowInsets { self.0.insets() }
    fn on_insets_changed(&self, _callback: Box<dyn FnMut(WindowInsets)>) { self.0.on_insets_changed(_callback) }
    fn set_back_handler(&self, _callback: Box<dyn FnMut()>) { self.0.set_back_handler(_callback) }
    fn set_back_enabled(&self, _enabled: bool) { self.0.set_back_enabled(_enabled) }
    fn show_soft_keyboard(&self) { self.0.show_soft_keyboard() }
    fn hide_soft_keyboard(&self) { self.0.hide_soft_keyboard() }
    fn text_input_state_changed(&self, _change: TextInputStateChange) { self.0.text_input_state_changed(_change) }
    fn play_system_bell(&self) { self.0.play_system_bell() }
    fn a11y_init(&self, _callbacks: A11yCallbacks) { self.0.a11y_init(_callbacks) }
    fn a11y_tree_update(&self, _tree_update: accesskit::TreeUpdate) { self.0.a11y_tree_update(_tree_update) }
    fn a11y_update_window_bounds(&self) { self.0.a11y_update_window_bounds() }
    fn content_size(&self) -> Size<Pixels> { div_size(self.0.content_size(), zoom()) }
    fn scale_factor(&self) -> f32 { self.0.scale_factor() * zoom() }
    fn mouse_position(&self) -> Point<Pixels> { div_pt(self.0.mouse_position(), zoom()) }
    fn resize(&mut self, s: Size<Pixels>) { let z = zoom(); self.0.resize(size(s.width * z, s.height * z)) }
    fn on_input(&self, mut callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.0.on_input(Box::new(move |e| callback(zoom_input(os_keys(e), zoom()))))
    }
    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        *self.1.cb.borrow_mut() = Some(callback);
        let hook = Rc::downgrade(&self.1);
        self.0.on_resize(Box::new(move |s, scale| {
            let Some(h) = hook.upgrade() else { return };
            h.raw.set((s, scale));
            let z = zoom();
            if let Some(cb) = h.cb.borrow_mut().as_mut() { cb(div_size(s, z), scale * z); }
        }))
    }
}

impl raw_window_handle::HasWindowHandle for ZoomWindow {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> { self.0.window_handle() }
}
impl raw_window_handle::HasDisplayHandle for ZoomWindow {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> { self.0.display_handle() }
}

#[cfg(test)]
mod tests {
    use super::{STEPS, bounds_to_layout, div_size, load, percent, saved, zoom, zoom_input};
    use gpui::{Bounds, Modifiers, MouseButton, MouseDownEvent, PlatformInput, ScrollDelta, ScrollEvent, point, px, size};

    /// The setting is kept in this Mac's prefs (`uiZoom`) and read back, held to Live's range; a test run keeps its
    /// prefs in its own folder (editor_core::session::default_data_dir).
    #[test]
    fn the_zoom_is_kept_and_read_back_in_its_range() {
        for (kept, read) in [(150u64, 150u32), (75, 75), (400, 200), (10, 50)] {
            editor_core::prefs::set("uiZoom", kept.into());
            assert_eq!(saved(), read, "kept {kept}");
        }
        editor_core::prefs::set("uiZoom", 125u64.into());
        if std::env::var("TOGEDA_ZOOM").is_err() {
            load();
            assert_eq!((zoom(), percent()), (1.25, 125));
        }
        editor_core::prefs::set("uiZoom", 100u64.into());
        assert!(STEPS.contains(&100) && STEPS.windows(2).all(|w| w[1] - w[0] == 25));
    }

    /// The visual viewport is in layout units like the content size: the same at 100 %, divided by the zoom at 75 %.
    #[test]
    fn the_visual_viewport_comes_back_in_layout_units() {
        let b = Bounds { origin: point(px(30.0), px(60.0)), size: size(px(900.0), px(600.0)) };  // ds-ok: platform points, not a design size
        assert_eq!(bounds_to_layout(b, 1.0), b);
        assert_eq!(bounds_to_layout(b, 0.75), Bounds { origin: point(px(40.0), px(80.0)), size: size(px(1200.0), px(800.0)) });  // ds-ok: platform points, not a design size
    }

    /// A press on the screen arrives at the zoomed window's point: the screen's position divided by the zoom.
    #[test]
    fn pointer_positions_come_in_divided_by_the_zoom() {
        let down = PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: point(px(300.), px(150.)), modifiers: Modifiers::default(), click_count: 1, first_mouse: false });  // ds-ok: platform points, not a design size
        let PlatformInput::MouseDown(m) = zoom_input(down, 1.5) else { panic!("still a press") };
        assert_eq!(m.position, point(px(200.), px(100.)));  // ds-ok: platform points, not a design size
        let wheel = PlatformInput::Scroll(ScrollEvent { position: point(px(150.), px(75.)), delta: ScrollDelta::Pixels(point(px(30.), px(-15.))), ..Default::default() });  // ds-ok: platform points, not a design size
        let PlatformInput::Scroll(w) = zoom_input(wheel, 1.5) else { panic!("still a wheel") };
        assert_eq!(w.position, point(px(100.), px(50.)));  // ds-ok: platform points, not a design size
        let ScrollDelta::Pixels(d) = w.delta else { panic!("still in pixels") };
        assert_eq!(d, point(px(20.), px(-10.)));  // ds-ok: platform points, not a design size
        assert_eq!(div_size(size(px(2560.), px(1313.)), 2.0), size(px(1280.), px(656.5)));  // ds-ok: platform points, not a design size
    }
}
