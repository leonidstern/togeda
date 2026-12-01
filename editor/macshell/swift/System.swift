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
