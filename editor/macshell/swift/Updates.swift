// Updates (step 3 of the shell plan): Sparkle 2's standard updater, as the old Togeda.app has it (App.mm): checked
// hourly, downloaded quietly, Sparkle's own window for the rest (Apple's guidelines: the standard update flow,
// Togeda > Check for Updates…). Sparkle.framework is loaded at run time from the bundle's Contents/Frameworks, so
// the shell links nothing of it: a development build (no framework, or no SUPublicEDKey) simply has no updater.
import AppKit
import Foundation

private var updater: NSObject?

/// Starts the updater when the app bundle has Sparkle and its public key. 1 when it runs.
@_cdecl("togeda_shell_updates_start")
public func togeda_shell_updates_start() -> Int32 {
    if updater != nil { return 1 }
    guard let key = Bundle.main.infoDictionary?["SUPublicEDKey"] as? String, !key.isEmpty,
          ProcessInfo.processInfo.environment["DAW_BRIDGE_SNAPSHOT"] == nil,
          let fw = Bundle.main.privateFrameworksPath.map({ ($0 as NSString).appendingPathComponent("Sparkle.framework") }),
          let sparkle = Bundle(path: fw), sparkle.load(),
          let cls = NSClassFromString("SPUStandardUpdaterController") as? NSObject.Type
    else { return 0 }
    // [[SPUStandardUpdaterController alloc] initWithStartingUpdater:YES updaterDelegate:nil userDriverDelegate:nil]
    let sel = NSSelectorFromString("initWithStartingUpdater:updaterDelegate:userDriverDelegate:")
    typealias Init = @convention(c) (AnyObject, Selector, Bool, AnyObject?, AnyObject?) -> Unmanaged<NSObject>
    guard let alloc = cls.perform(NSSelectorFromString("alloc"))?.takeUnretainedValue() as? NSObject,
          let imp = alloc.method(for: sel) else { return 0 }
    let initFn = unsafeBitCast(imp, to: Init.self)
    updater = initFn(alloc, sel, true, nil, nil).takeRetainedValue()
    return updater != nil ? 1 : 0
}

/// Togeda > Check for Updates…: Sparkle's window. 0 when there's no updater (a development build).
@_cdecl("togeda_shell_check_for_updates")
public func togeda_shell_check_for_updates() -> Int32 {
    guard let u = updater else { return 0 }
    u.perform(NSSelectorFromString("checkForUpdates:"), with: nil)
    return 1
}
