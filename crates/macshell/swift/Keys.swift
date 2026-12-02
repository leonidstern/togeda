// The keypad (Leo's Pro Tools Transport keypad, Logic's keypad): the Mac reports Keypad 0 or Keypad Enter with the
// same characters as 0 and Return, and GPUI keeps only the characters. A local monitor notes each key's code
// before GPUI sees the key, so the editor can tell the keypad's keys apart (src/mac.rs `last_key_code`).
import AppKit

private var lastKeyCode: Int32 = -1
private var keyMonitor: Any?

@_cdecl("togeda_shell_watch_keys")
public func togeda_shell_watch_keys() {
    if keyMonitor != nil { return }
    keyMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown]) { e in
        lastKeyCode = Int32(e.keyCode)
        return e  // the key goes on to GPUI unchanged
    }
}

/// The code of the key being handled now (-1: none), taken once.
@_cdecl("togeda_shell_last_key_code")
public func togeda_shell_last_key_code() -> Int32 {
    let c = lastKeyCode
    lastKeyCode = -1
    return c
}
