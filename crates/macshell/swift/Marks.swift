// Launch marks: how long after the process started each step of the launch came, for Instruments (Points of
// Interest: signpost events named "launch") and for `log` (subsystem app.togeda.shell, category launch; read by
// crates/app/macos/launch-bench.sh). A mark is a line "<name> <ms> ms", the time counted from the kernel's start
// time for this process, so what runs before main (dyld, static initializers) is in it.
//
//   log show --last 1m --predicate 'subsystem == "app.togeda.shell" AND category == "launch"'
import AppKit
import Foundation
import os

private let markLog = Logger(subsystem: "app.togeda.shell", category: "launch")
private let markPoints = OSLog(subsystem: "app.togeda.shell", category: .pointsOfInterest)

/// When this process started, in seconds since 1970 (0 when the kernel won't say).
private let processStart: Double = {
    var info = kinfo_proc()
    var size = MemoryLayout<kinfo_proc>.stride
    var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
    guard sysctl(&mib, UInt32(mib.count), &info, &size, nil, 0) == 0 else { return 0 }
    let t = info.kp_proc.p_starttime
    return Double(t.tv_sec) + Double(t.tv_usec) / 1e6
}()

private var sawWindow = false

func shellMark(_ name: String) {
    if processStart == 0 { return }
    var now = timeval()
    gettimeofday(&now, nil)
    let ms = Int(((Double(now.tv_sec) + Double(now.tv_usec) / 1e6 - processStart) * 1e3).rounded())
    markLog.notice("\(name, privacy: .public) \(ms, privacy: .public) ms")
    os_signpost(.event, log: markPoints, name: "launch", "%{public}@ %ld ms", name, ms)
}

/// From togeda_shell_launch: "shell launch" now, and "first window" when the first window is on screen.
func shellLaunchMarks() {
    shellMark("shell launch")
    // On screen, whether or not the app is in front (a launch from a script may not activate it).
    var token: NSObjectProtocol?
    token = NotificationCenter.default.addObserver(
        forName: NSWindow.didChangeOcclusionStateNotification, object: nil, queue: nil
    ) { note in
        guard !sawWindow, let w = note.object as? NSWindow, w.occlusionState.contains(.visible) else { return }
        sawWindow = true
        if let t = token { NotificationCenter.default.removeObserver(t) }
        token = nil
        shellMark("first window")
    }
}

/// A step of the launch the editor names ("engine ready", "project open"): Rust's `mac::mark`.
@_cdecl("togeda_shell_mark")
public func togeda_shell_mark(_ name: UnsafePointer<CChar>?) {
    guard let name = name else { return }
    shellMark(String(cString: name))
}
