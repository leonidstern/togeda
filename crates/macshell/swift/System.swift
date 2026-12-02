// The Mac's own menu and system parts that GPUI's menus don't set (Apple's guidelines, Leo 2026-12-01): the
// Window menu lists the windows and the Help menu gets the system's search field, Bring All to Front, and Open
// at Login through the system's login items.
import AppKit
import Foundation
import ServiceManagement

/// After each `cx.set_menus`: the menus titled "Window" and "Help" become the Mac's Window and Help menus.
@_cdecl("togeda_shell_menus_set")
public func togeda_shell_menus_set() {
    guard let main = NSApp.mainMenu else { return }
    for item in main.items {
        switch item.title {
        case "Window": NSApp.windowsMenu = item.submenu
        case "Help": NSApp.helpMenu = item.submenu
        default: break
        }
    }
}

@_cdecl("togeda_shell_bring_all_to_front")
public func togeda_shell_bring_all_to_front() { NSApp.arrangeInFront(nil) }

/// Keep Picture on Top: the window with this title floats above other apps' windows and stays while Togeda is behind.
@_cdecl("togeda_shell_keep_on_top")
public func togeda_shell_keep_on_top(_ title: UnsafePointer<CChar>) {
    let want = String(cString: title)
    for w in NSApp.windows where w.title == want {
        w.level = .floating
        w.hidesOnDeactivate = false
        w.collectionBehavior.insert(.fullScreenAuxiliary)
    }
}

/// Open at Login (System Settings > General > Login Items). -1: not available (before macOS 13).
@_cdecl("togeda_shell_open_at_login")
public func togeda_shell_open_at_login() -> Int32 {
    if #available(macOS 13.0, *) { return SMAppService.mainApp.status == .enabled ? 1 : 0 }
    return -1
}

/// Turns Open at Login on or off; 1 when it took.
@_cdecl("togeda_shell_set_open_at_login")
public func togeda_shell_set_open_at_login(_ on: Int32) -> Int32 {
    guard #available(macOS 13.0, *) else { return 0 }
    do {
        if on != 0 { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
        return 1
    } catch {
        return 0
    }
}

/// The Mac says memory is short: `fn(ctx, 1)` when critical, `fn(ctx, 0)` on a warning (on the main queue). Togeda
/// puts tabs behind to sleep (the old app's memory-pressure source).
private var memorySource: DispatchSourceMemoryPressure?

@_cdecl("togeda_shell_on_memory_pressure")
public func togeda_shell_on_memory_pressure(_ ctx: TGCtx, _ fn: TGBool?) {
    guard let fn = fn else { return }
    memorySource?.cancel()
    let src = DispatchSource.makeMemoryPressureSource(eventMask: [.warning, .critical], queue: .main)
    src.setEventHandler { fn(ctx, src.data.contains(.critical) ? 1 : 0) }
    src.resume()
    memorySource = src
}

/// Accessibility › Display › Reduce Motion, now and on every change, and whether Keyboard › Keyboard Navigation is
/// on (Tab then reaches every control, not only fields and lists). `fn(ctx, reduce, fullKeyboard)` runs on the main
/// queue: once at once, then on each change of either.
private var displayWatch: NSObjectProtocol?
@_cdecl("togeda_shell_on_access_options")
public func togeda_shell_on_access_options(_ ctx: TGCtx, _ fn: TGBool2?) {
    guard let fn = fn else { return }
    let tell = { fn(ctx, NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 1 : 0, NSApp.isFullKeyboardAccessEnabled ? 1 : 0) }
    tell()
    if let w = displayWatch { NSWorkspace.shared.notificationCenter.removeObserver(w) }
    displayWatch = NSWorkspace.shared.notificationCenter.addObserver(
        forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil, queue: .main) { _ in tell() }
    // Keyboard Navigation has no notification: it is read again whenever Togeda comes to the front.
    NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in tell() }
}
