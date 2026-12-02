// The editor's right-click menus as the Mac's own (Leo 2026-12-01, "yes" to native context menus): an NSMenu built
// from the editor's lines (mac.rs `popup`), shown where the mouse was pressed, with check marks, greyed items,
// submenus and the commands' keys. The pick goes back by number once the menu has closed, outside GPUI's updates.
import AppKit
import Foundation

private final class PopupTarget: NSObject {
    var picked = -1
    @objc func pick(_ sender: NSMenuItem) { picked = sender.tag }
}

/// A row of color squares in the menu itself, no names (Leo 2026-12-01): a click picks one (its number goes back as
/// an item's would) and closes the menu. The current one has a white ring, the default one (None) is hollow.
private final class ColorRow: NSView {
    let colors: [(NSColor?, Bool)]
    let first: Int
    let target: PopupTarget
    static let side: CGFloat = 14, gap: CGFloat = 4, inset: CGFloat = 20
    init(_ colors: [(NSColor?, Bool)], first: Int, target: PopupTarget) {
        self.colors = colors
        self.first = first
        self.target = target
        let w = ColorRow.inset * 2 + CGFloat(colors.count) * (ColorRow.side + ColorRow.gap) - ColorRow.gap
        super.init(frame: NSRect(x: 0, y: 0, width: w, height: ColorRow.side + 8))
    }
    required init?(coder: NSCoder) { nil }
    private func box(_ i: Int) -> NSRect {
        NSRect(x: ColorRow.inset + CGFloat(i) * (ColorRow.side + ColorRow.gap), y: 4, width: ColorRow.side, height: ColorRow.side)
    }
    override func draw(_ dirtyRect: NSRect) {
        for (i, (c, on)) in colors.enumerated() {
            let r = box(i)
            let p = NSBezierPath(roundedRect: r.insetBy(dx: 0.5, dy: 0.5), xRadius: 1, yRadius: 1)
            if let c = c { c.setFill(); p.fill() } else { NSColor.tertiaryLabelColor.setStroke(); p.lineWidth = 1; p.stroke() }
            if on {
                let ring = NSBezierPath(roundedRect: r.insetBy(dx: -1.5, dy: -1.5), xRadius: 2, yRadius: 2)
                NSColor.labelColor.setStroke()
                ring.lineWidth = 1.5
                ring.stroke()
            }
        }
    }
    override func mouseUp(with event: NSEvent) {
        let p = convert(event.locationInWindow, from: nil)
        guard let i = colors.indices.first(where: { box($0).insetBy(dx: -2, dy: -4).contains(p) }) else { return }
        target.picked = first + i
        enclosingMenuItem?.menu?.cancelTracking()
    }
}

private func color(_ hex: Substring) -> NSColor? {
    guard let rgb = UInt32(hex, radix: 16) else { return nil }
    return NSColor(srgbRed: CGFloat((rgb >> 16) & 0xff) / 255, green: CGFloat((rgb >> 8) & 0xff) / 255,
                   blue: CGFloat(rgb & 0xff) / 255, alpha: 1)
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
            case "W" where f.count > 1:
                root.minimumWidth = CGFloat(Double(f[1]) ?? 0)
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
            case "C" where f.count > 2:
                let row = f[2].split(separator: ",").map { part -> (NSColor?, Bool) in
                    let kv = part.split(separator: ":")
                    return (kv.first.flatMap(color), kv.count > 1 && kv[1] == "1")
                }
                let it = NSMenuItem(title: f[1], action: nil, keyEquivalent: "")
                it.view = ColorRow(row, first: n, target: target)
                n += row.count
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
