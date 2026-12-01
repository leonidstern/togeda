// Updates (step 3 of the shell plan): Sparkle 2's standard updater, as the old Togeda.app has it (App.mm): checked
// hourly, downloaded quietly, Sparkle's own window for the rest (Apple's guidelines: the standard update flow,
// Togeda > Check for Updates…). Sparkle.framework is loaded at run time from the bundle's Contents/Frameworks, so
// the shell links nothing of it: a development build (no framework, or no SUPublicEDKey) simply has no updater.
//
// The framework is loaded and the updater started a moment after launch, not inside it: loading a framework and
// starting the updater are main-thread work the first window doesn't need (Apple, "Reducing your app's launch
// time": do only what the first display needs while launching). Sparkle's own first check comes later anyway.
import AppKit
import Foundation

private var updater: NSObject?
private var startQueued = false
/// How long after launch the updater starts by itself.
private let startDelay = 3.0

/// Sparkle.framework in this bundle, when the app is one that updates (a public key, not a snapshot run).
private func sparklePath() -> String? {
    guard let key = Bundle.main.infoDictionary?["SUPublicEDKey"] as? String, !key.isEmpty,
          ProcessInfo.processInfo.environment["DAW_BRIDGE_SNAPSHOT"] == nil,
          let fw = Bundle.main.privateFrameworksPath.map({ ($0 as NSString).appendingPathComponent("Sparkle.framework") }),
          FileManager.default.fileExists(atPath: fw)
    else { return nil }
    return fw
}

/// Loads Sparkle and starts its updater now. True when it runs.
private func startNow() -> Bool {
    if updater != nil { return true }
    guard let fw = sparklePath(), let sparkle = Bundle(path: fw), sparkle.load(),
          let cls = NSClassFromString("SPUStandardUpdaterController") as? NSObject.Type
    else { return false }
    // [[SPUStandardUpdaterController alloc] initWithStartingUpdater:YES updaterDelegate:nil userDriverDelegate:nil]
    let sel = NSSelectorFromString("initWithStartingUpdater:updaterDelegate:userDriverDelegate:")
    typealias Init = @convention(c) (AnyObject, Selector, Bool, AnyObject?, AnyObject?) -> Unmanaged<NSObject>
    guard let alloc = cls.perform(NSSelectorFromString("alloc"))?.takeUnretainedValue() as? NSObject,
          let imp = alloc.method(for: sel) else { return false }
    let initFn = unsafeBitCast(imp, to: Init.self)
    updater = initFn(alloc, sel, true, nil, nil).takeRetainedValue()
    return updater != nil
}

/// Starts the updater, a moment from now, when the app bundle has Sparkle and its public key. 1 when it will run
/// (or already does).
@_cdecl("togeda_shell_updates_start")
public func togeda_shell_updates_start() -> Int32 {
    if updater != nil || startQueued { return 1 }
    guard sparklePath() != nil else { return 0 }
    startQueued = true
    DispatchQueue.main.asyncAfter(deadline: .now() + startDelay) { _ = startNow() }
    return 1
}

/// Togeda > Check for Updates…: Sparkle's window. 0 when there's no updater (a development build).
@_cdecl("togeda_shell_check_for_updates")
public func togeda_shell_check_for_updates() -> Int32 {
    guard startNow(), let u = updater else { return 0 }  // asked before the delayed start: start it now
    u.perform(NSSelectorFromString("checkForUpdates:"), with: nil)
    return 1
}
