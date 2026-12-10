// The Togeda app's Mac shell (Leo 2026-12-01: GPUI for the editor, Swift/AppKit only for the thin Mac shell; "rewrite"
// the app's Obj-C shell code in Swift). GPUI owns NSApplication and its delegate; this adds what GPUI doesn't do,
// behind @_cdecl functions that src/mac.rs calls. The app delegate parts and the
// Mac basics (Quit question, recent files, hang watchdog). Every function here runs on the main thread.
import AppKit
import Foundation
import UniformTypeIdentifiers

public typealias TGCtx = UnsafeMutableRawPointer?
public typealias TGVoid = @convention(c) (TGCtx) -> Void
public typealias TGBool = @convention(c) (TGCtx, Int32) -> Void
public typealias TGBool2 = @convention(c) (TGCtx, Int32, Int32) -> Void
public typealias TGString = @convention(c) (TGCtx, UnsafePointer<CChar>?) -> Void

private func str(_ p: UnsafePointer<CChar>?) -> String { p.map { String(cString: $0) } ?? "" }

/// Runs `f` on the main queue after the caller returns. AppKit calls that spin the run loop while they wait
/// (Reveal in Finder's NSWorkspace service, a modal alert) must never run inside a GPUI update: the nested loop runs
/// GPUI's own main-thread tasks, and their first touch of the app (already borrowed by the update) aborts Togeda
/// (2026-12-08, Togeda Edge crashed on Reveal in Finder). Every such call goes through here; tests/runloop.rs checks.
private func later(_ f: @escaping () -> Void) { DispatchQueue.main.async(execute: f) }

// MARK: - Launch

private final class Shell {
    static var launchedAtLogin = false
    static var activity: NSObjectProtocol?
    static var edited = false  // a project has edits since its last Save: the window's edited dot
    static var busyActivity: NSObjectProtocol?  // while playing, recording or exporting: the Mac stays awake
    static var shouldQuit: (TGVoid, TGCtx)?
    static var quitAsking = false
    static var quitApproved = false  // the editor answered yes: the next terminate goes through
    // A script's "quit app" (a Quit Apple Event) held while the editor answers, so it gets the real answer
    // instead of the "cancelled" that terminateCancel writes into its reply.
    static var quitEvent: NSAppleEventManager.SuspensionID?
}

// GPUI's delegate (GPUIApplicationDelegate) has no applicationShouldTerminate: or
// applicationShouldTerminateAfterLastWindowClosed:, so they're added to its class here.
private let shouldTerminate: @convention(c) (AnyObject, Selector, NSApplication) -> UInt = { _, _, _ in
    guard let (fn, ctx) = Shell.shouldQuit else { return NSApplication.TerminateReply.terminateNow.rawValue }
    if Shell.quitApproved { return NSApplication.TerminateReply.terminateNow.rawValue }  // the editor said yes
    if Shell.quitAsking { return NSApplication.TerminateReply.terminateCancel.rawValue }  // already asking
    Shell.quitAsking = true
    let aem = NSAppleEventManager.shared()
    if let ev = aem.currentAppleEvent, ev.eventClass == AEEventClass(kCoreEventClass),
       ev.eventID == AEEventID(kAEQuitApplication) {
        Shell.quitEvent = aem.suspendCurrentAppleEvent()
    }
    // Cancel for now, not terminateLater: that holds the run loop in a mode where GPUI's own tasks (the save
    // question, saving) don't run. The editor answers with togeda_shell_reply_quit, which quits again.
    fn(ctx)
    return NSApplication.TerminateReply.terminateCancel.rawValue
}
private let afterLastWindow: @convention(c) (AnyObject, Selector, NSApplication) -> Bool = { _, _, _ in false }

private func addMethod(_ cls: AnyClass, _ sel: Selector, _ imp: IMP, _ types: String) {
    if class_getInstanceMethod(cls, sel) != nil { return }  // GPUI grew its own: leave it
    class_addMethod(cls, sel, imp, types)
}

/// Call from GPUI's finish-launching callback (inside applicationDidFinishLaunching:, so the launch Apple event is
/// still current). This does what applicationWillFinishLaunching: and applicationDidFinishLaunching: would.
@_cdecl("togeda_shell_launch")
public func togeda_shell_launch() {
    shellLaunchMarks()  // Marks.swift: "shell launch", then "first window"
    // Opened at login: the app waits with no window (launched at login).
    if let e = NSAppleEventManager.shared().currentAppleEvent {
        Shell.launchedAtLogin = e.eventID == kAEOpenApplication
            && e.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem
    }
    // The menus draw their own shortcut column: no items the Mac adds with its own column.
    UserDefaults.standard.register(defaults: [
        "NSDisabledDictationMenuItem": true, "NSDisabledCharacterPaletteMenuItem": true, "NSFullScreenMenuItemEverywhere": false,
    ])
    // Always dark, like Togeda. DAW_BRIDGE_APPEARANCE=light for a look at the other.
    let light = ProcessInfo.processInfo.environment["DAW_BRIDGE_APPEARANCE"] == "light"
    NSApp.appearance = NSAppearance(named: light ? .aqua : .darkAqua)
    // Keep processing on time while another app is in front (no App Nap).
    Shell.activity = ProcessInfo.processInfo.beginActivity(
        options: [.userInitiatedAllowingIdleSystemSleep, .latencyCritical], reason: "Processing audio for Togeda tracks")
    if let delegate = NSApp.delegate, let cls = object_getClass(delegate) {
        addMethod(cls, #selector(NSApplicationDelegate.applicationShouldTerminate(_:)),
                  unsafeBitCast(shouldTerminate, to: IMP.self), "Q@:@")
        addMethod(cls, #selector(NSApplicationDelegate.applicationShouldTerminateAfterLastWindowClosed(_:)),
                  unsafeBitCast(afterLastWindow, to: IMP.self), "B@:@")
    }
}

/// Busy (playing, recording, exporting) keeps the Mac from idle sleep; idle Togeda lets it sleep. The launch's
/// activity above keeps App Nap off either way but allows sleep.
@_cdecl("togeda_shell_set_busy")
public func togeda_shell_set_busy(_ busy: Int32) {
    if busy != 0 {
        if Shell.busyActivity == nil {
            Shell.busyActivity = ProcessInfo.processInfo.beginActivity(
                options: [.userInitiated, .latencyCritical], reason: "Togeda is playing, recording or exporting")
        }
    } else if let a = Shell.busyActivity {
        ProcessInfo.processInfo.endActivity(a)
        Shell.busyActivity = nil
    }
}

/// The editor window's edited dot (the close button's dot, as for any unsaved Mac document): on while a project has
/// edits since its last Save. Every titled window of Togeda's own that isn't a panel takes it.
@_cdecl("togeda_shell_set_edited")
public func togeda_shell_set_edited(_ on: Int32) {
    Shell.edited = on != 0
    guard let app = NSApp as NSApplication?, Thread.isMainThread else { return }  // no app yet (tests)
    for w in app.windows where !(w is NSPanel) && w.styleMask.contains(.titled) && w.styleMask.contains(.closable) {
        w.isDocumentEdited = Shell.edited
    }
}

@_cdecl("togeda_shell_launched_at_login")
public func togeda_shell_launched_at_login() -> Int32 { Shell.launchedAtLogin ? 1 : 0 }

/// Quit (Cmd+Q, the Dock, logging out) asks `fn` first; it answers with togeda_shell_reply_quit.
@_cdecl("togeda_shell_on_should_quit")
public func togeda_shell_on_should_quit(_ ctx: TGCtx, _ fn: TGVoid?) {
    Shell.shouldQuit = fn.map { ($0, ctx) }
}

@_cdecl("togeda_shell_reply_quit")
public func togeda_shell_reply_quit(_ go: Int32) {
    Shell.quitAsking = false
    if let id = Shell.quitEvent {  // answer the script: yes clears the cancel AppKit wrote, no keeps it
        Shell.quitEvent = nil
        let aem = NSAppleEventManager.shared()
        if go != 0, let reply = aem.replyAppleEvent(forSuspensionID: id) as NSAppleEventDescriptor? {
            reply.removeParamDescriptor(withKeyword: AEKeyword(keyErrorNumber))
            reply.removeParamDescriptor(withKeyword: AEKeyword(keyErrorString))
        }
        aem.resume(withSuspensionID: id)
    }
    if go != 0 {
        Shell.quitApproved = true
        NSApp.terminate(nil)
    }
}

// MARK: - Asking before something stops

/// An alert asking before something is lost: Cancel (the default) and `ok` (destructive), a sheet on the key
/// window when there is one. `done(ctx, 1)` for `ok`.
@_cdecl("togeda_shell_confirm")
public func togeda_shell_confirm(_ title: UnsafePointer<CChar>?, _ text: UnsafePointer<CChar>?, _ ok: UnsafePointer<CChar>?,
                                 _ cancel: UnsafePointer<CChar>?, _ ctx: TGCtx, _ done: TGBool?) {
    let a = NSAlert()
    a.messageText = str(title)
    a.informativeText = str(text)
    // Apple's layout for a question whose action loses something: Cancel is the default (rightmost, Return and
    // Esc), the action beside it, marked destructive.
    a.addButton(withTitle: str(cancel))
    let action = a.addButton(withTitle: str(ok))
    if #available(macOS 11.0, *) { action.hasDestructiveAction = true }
    let answer = { (r: NSApplication.ModalResponse) -> Void in _ = done?(ctx, r == .alertSecondButtonReturn ? 1 : 0) }
    if let w = NSApp.keyWindow ?? NSApp.mainWindow, w.isVisible {
        a.beginSheetModal(for: w, completionHandler: answer)
    } else {
        later { answer(a.runModal()) }
    }
}

/// Apple's save question before a project closes (Quit, opening another): Save (default), Don't Save, Cancel.
/// `done` gets 1 Save, 2 Don't Save, 0 Cancel.
@_cdecl("togeda_shell_ask_save")
public func togeda_shell_ask_save(_ name: UnsafePointer<CChar>?, _ ctx: TGCtx, _ done: TGBool?) {
    let a = NSAlert()
    a.messageText = "Do you want to save the changes made to the project “\(str(name))”?"
    a.informativeText = "Your changes will be lost if you don’t save them."
    a.addButton(withTitle: "Save")
    let dont = a.addButton(withTitle: "Don’t Save")
    if #available(macOS 11.0, *) { dont.hasDestructiveAction = true }
    a.addButton(withTitle: "Cancel")
    let answer = { (r: NSApplication.ModalResponse) -> Void in
        let code: Int32 = r == .alertFirstButtonReturn ? 1 : r == .alertSecondButtonReturn ? 2 : 0
        done?(ctx, code)
    }
    if let w = NSApp.keyWindow ?? NSApp.mainWindow, w.isVisible {
        a.beginSheetModal(for: w, completionHandler: answer)
    } else {
        later { answer(a.runModal()) }
    }
}

// MARK: - Recent projects (NSDocumentController's list, so the Finder and the Dock see it too)

@_cdecl("togeda_shell_note_recent")
public func togeda_shell_note_recent(_ path: UnsafePointer<CChar>?) {
    let p = str(path)
    if p.isEmpty || ProcessInfo.processInfo.environment["DAW_TEST_CONTROL"] != nil { return }  // tests stay out
    NSDocumentController.shared.noteNewRecentDocumentURL(URL(fileURLWithPath: p))
}

/// A project's folder in ~/Music/Togeda: its .togeda, once written (a few seconds after it opens).
@_cdecl("togeda_shell_note_song_folder")
public func togeda_shell_note_song_folder(_ folder: UnsafePointer<CChar>?) {
    let dir = str(folder)
    if dir.isEmpty { return }
    DispatchQueue.main.asyncAfter(deadline: .now() + 6) {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: dir)) ?? []
        if let name = names.first(where: { ($0 as NSString).pathExtension == "togeda" }) {
            togeda_shell_note_recent((dir as NSString).appendingPathComponent(name))
        }
    }
}

/// The recent projects still on disk, newest first: `each(ctx, path)` per project.
@_cdecl("togeda_shell_recent")
public func togeda_shell_recent(_ ctx: TGCtx, _ each: TGString?) {
    for u in NSDocumentController.shared.recentDocumentURLs where u.isFileURL && FileManager.default.fileExists(atPath: u.path) {
        u.path.withCString { each?(ctx, $0) }
    }
}

@_cdecl("togeda_shell_clear_recent")
public func togeda_shell_clear_recent() { NSDocumentController.shared.clearRecentDocuments(nil) }

// MARK: - Files

/// File › Open…: a .togeda, .dawproject, Live Set (.als) or .aaf. `done(ctx, path)`, or NULL when canceled.
@_cdecl("togeda_shell_open_panel")
public func togeda_shell_open_panel(_ ctx: TGCtx, _ done: TGString?) {
    let panel = NSOpenPanel()
    panel.allowsMultipleSelection = false
    panel.message = "Open a Togeda project (.togeda), a DAWproject (.dawproject), an Ableton Live Set (.als) or an AAF (.aaf)."
    if #available(macOS 11.0, *) {
        let types = ["togeda", "dawproject", "als", "aaf"].compactMap { UTType(filenameExtension: $0) }
        if !types.isEmpty { panel.allowedContentTypes = types }
    }
    panel.begin { r in
        if r == .OK, let url = panel.url { url.path.withCString { done?(ctx, $0) } } else { done?(ctx, nil) }
    }
}

@_cdecl("togeda_shell_reveal")
public func togeda_shell_reveal(_ path: UnsafePointer<CChar>?) {
    let url = URL(fileURLWithPath: str(path))
    later { NSWorkspace.shared.activateFileViewerSelecting([url]) }
}

// MARK: - Window place

/// The window's frame is kept per screen setup (a laptop alone, the laptop with a monitor...).
@_cdecl("togeda_shell_window_place_name")
public func togeda_shell_window_place_name(_ ctx: TGCtx, _ out: TGString?) {
    let parts = NSScreen.screens.map { String(format: "%.0fx%.0f", $0.frame.width, $0.frame.height) }
    ("TogedaWindow " + parts.joined(separator: "+")).withCString { out?(ctx, $0) }
}

// MARK: - About

@_cdecl("togeda_shell_about")
public func togeda_shell_about() {
    let p = NSMutableParagraphStyle()
    p.alignment = .center
    let credits = NSAttributedString(
        string: "Make music together. Togeda runs your Audio Unit, VST3 and CLAP plug-ins.\n\n"
            + "Built with: GPUI (Apache 2.0), Loro (MIT), Sparkle (MIT), Mbed TLS (Apache 2.0), JSON for Modern C++ (MIT), "
            + "Monocypher (BSD 2-Clause), the VST3 SDK (MIT), CLAP (MIT), Opus (BSD 3-Clause), FLAC (BSD 3-Clause) and dr_libs (MIT-0).",
        attributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: NSColor.secondaryLabelColor, .paragraphStyle: p])
    NSApp.orderFrontStandardAboutPanel(options: [.credits: credits])
    NSApp.activate(ignoringOtherApps: true)
}

// MARK: - Hang watchdog

private var mainBeat = UInt64(0)  // written on the main thread, read by the watch (a torn read only delays a line)
private var watchTimers: [DispatchSourceTimer] = []

/// The main thread's heartbeat; silent for more than `seconds` writes a line to <dataDir>/hangs.log (kept under
/// 64 KB) for Send Feedback. The engine's audio output keeps its own watch (in the engine).
@_cdecl("togeda_shell_start_watchdog")
public func togeda_shell_start_watchdog(_ dataDir: UnsafePointer<CChar>?, _ seconds: Double) {
    if !watchTimers.isEmpty { return }
    let log = (str(dataDir) as NSString).appendingPathComponent("hangs.log")
    let beat = DispatchSource.makeTimerSource(queue: .main)
    // Once a second with room to wait is enough to tell a hang of several seconds, and wakes the main thread a
    // quarter as often as the 250 ms beat did (Apple's energy guide: few timers, with leeway).
    beat.schedule(deadline: .now(), repeating: .seconds(1), leeway: .milliseconds(250))
    beat.setEventHandler { mainBeat = DispatchTime.now().uptimeNanoseconds }
    beat.resume()
    let watch = DispatchSource.makeTimerSource(queue: .global(qos: .utility))
    watch.schedule(deadline: .now() + 2, repeating: .seconds(1), leeway: .milliseconds(250))
    var hung = false
    watch.setEventHandler {
        let last = mainBeat
        if last == 0 { return }
        let since = Double(DispatchTime.now().uptimeNanoseconds &- last) / 1e9
        let now = since > seconds
        defer { hung = now }
        let line: String
        if now && !hung { line = String(format: "main thread silent %.1f s", since) }
        else if !now && hung { line = "main thread back" }
        else { return }
        let stamp = ISO8601DateFormatter.string(from: Date(), timeZone: .current, formatOptions: .withInternetDateTime)
        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "?"
        appendLog(log, "\(stamp) Togeda \(version): \(line)\n")
    }
    watch.resume()
    watchTimers = [beat, watch]
}

private func appendLog(_ path: String, _ add: String) {
    guard let f = FileHandle(forWritingAtPath: path) else {
        try? add.write(toFile: path, atomically: true, encoding: .utf8)
        return
    }
    defer { try? f.close() }
    // The error-returning calls: a full disk must not end the app.
    guard let end = try? f.seekToEnd() else { return }
    if end > 64 * 1024 {  // keep the newest half
        try? f.close()
        let all = (try? String(contentsOfFile: path, encoding: .utf8)) ?? ""
        let half = String(all.suffix(all.count / 2))
        try? (half + add).write(toFile: path, atomically: true, encoding: .utf8)
        return
    }
    try? f.write(contentsOf: Data(add.utf8))
}
