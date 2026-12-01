// The editor's right-click menus as the Mac's own (Leo 2026-12-01, "yes" to native context menus): an NSMenu built
// from the editor's lines (mac.rs `popup`), shown where the mouse was pressed, with check marks, greyed items,
// submenus and the commands' keys. The pick goes back by number once the menu has closed, outside GPUI's updates.
import AppKit
import Foundation

private final class PopupTarget: NSObject {
    var picked = -1
    @objc func pick(_ sender: NSMenuItem) { picked = sender.tag }
}

@_cdecl("togeda_shell_popup")
public func togeda_shell_popup(_ spec: UnsafePointer<CChar>?, _ x: Double, _ y: Double, _ ctx: TGCtx, _ done: TGBool?) {
    let text = spec.map { String(cString: $0) } ?? ""
    // After the press that asked for it has been handled: the menu runs its own event loop.
    DispatchQueue.main.async {
        let target = PopupTarget()
        let root = NSMenu()
        root.autoenablesItems = false
        var stack = [root]
        var n = 0
        for line in text.split(separator: "\n") {
            let f = line.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
            guard let menu = stack.last, let kind = f.first else { continue }
            switch kind {
            case "-":
                menu.addItem(.separator())
            case "H" where f.count > 1:
                let it = NSMenuItem(title: f[1], action: nil, keyEquivalent: "")
                it.isEnabled = false
                menu.addItem(it)
            case "S" where f.count > 1:
                let it = NSMenuItem(title: f[1], action: nil, keyEquivalent: "")
                let sub = NSMenu(title: f[1])
                sub.autoenablesItems = false
                it.submenu = sub
                menu.addItem(it)
                stack.append(sub)
            case "E":
                if stack.count > 1 { stack.removeLast() }
            case "I" where f.count > 5:
                let it = NSMenuItem(title: f[5], action: #selector(PopupTarget.pick(_:)), keyEquivalent: f[4])
                it.keyEquivalentModifierMask = NSEvent.ModifierFlags(rawValue: UInt(f[3]) ?? 0)
                it.target = target
                it.tag = n
                n += 1
                it.state = f[1] == "1" ? .on : .off
                it.isEnabled = f[2] != "1"
                menu.addItem(it)
            default:
                break
            }
        }
        if let win = NSApp.keyWindow ?? NSApp.mainWindow, let view = win.contentView {
            let p = NSPoint(x: x, y: view.isFlipped ? y : view.bounds.height - y)
            root.popUp(positioning: nil, at: p, in: view)
        }
        // The item's action has been sent by now; answer on the next turn, never inside the menu's own loop.
        DispatchQueue.main.async { done?(ctx, Int32(target.picked)) }
    }
}
