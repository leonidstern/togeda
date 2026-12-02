// Updates (step 3 of the shell plan): Sparkle 2's standard updater, as the old Togeda.app has it (App.mm): checked
// hourly, downloaded quietly, Sparkle's own window for Togeda > Check for Updates… (Apple's guidelines: the standard
// update flow). A downloaded update is never installed or restarted into by itself while Togeda runs: the delegate
// tells the editor (`togeda_shell_on_update_ready`), whose bar says "New version is ready" with Restart, and Restart
// calls `togeda_shell_install_update` (CLAUDE.md: Update bar, never auto-reload). Quitting Togeda installs it too,
// as the old app did. Sparkle.framework is loaded at run time from the bundle's Contents/Frameworks, so the shell
// links nothing of it: a development build (no framework, or no SUPublicEDKey) simply has no updater.
//
// The framework is loaded and the updater started a moment after launch, not inside it: loading a framework and
// starting the updater are main-thread work the first window doesn't need (Apple, "Reducing your app's launch
// time": do only what the first display needs while launching). Sparkle's own first check comes later anyway.
import AppKit
import Foundation

private var updater: NSObject?
/// The updater's delegate (Sparkle keeps it weakly): Sparkle finds its method by selector, so the shell needs none of
/// Sparkle's headers or protocols.
private let updateDelegate = UpdateDelegate()
/// The editor's callback for "an update is downloaded and ready" (the version, for its bar).
private var updateReady: (TGString, TGCtx)?
/// Sparkle's block that installs the downloaded update now and opens Togeda again.
private var installUpdate: (() -> Void)?
private var readyVersion: String?

/// SPUUpdaterDelegate's `updater:willInstallUpdateOnQuit:immediateInstallationBlock:` (old App.mm): YES keeps the
/// install for the editor's Restart; Sparkle shows nothing of its own.
private final class UpdateDelegate: NSObject {
    @objc(updater:willInstallUpdateOnQuit:immediateInstallationBlock:)
    func updater(_ updater: AnyObject, willInstallUpdateOnQuit item: AnyObject, immediateInstallationBlock install: @escaping @convention(block) () -> Void) -> Bool {
        installUpdate = install
        let version = (item as? NSObject)?.value(forKey: "displayVersionString") as? String ?? ""
        readyVersion = version
        if let (fn, ctx) = updateReady { version.withCString { fn(ctx, $0) } }
        return true
    }
}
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
    updater = initFn(alloc, sel, true, updateDelegate, nil).takeRetainedValue()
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

/// The editor's bar: `fn(ctx, version)` once an update is downloaded and waiting for Restart (at once when one already
/// is).
@_cdecl("togeda_shell_on_update_ready")
public func togeda_shell_on_update_ready(_ ctx: TGCtx, _ fn: TGString?) {
    updateReady = fn.map { ($0, ctx) }
    if let fn = fn, let v = readyVersion { v.withCString { fn(ctx, $0) } }
}

/// The bar's Restart, after the editor asked about what would stop: Sparkle installs the update, quits Togeda and
/// opens it again. 0 when no update is waiting.
@_cdecl("togeda_shell_install_update")
public func togeda_shell_install_update() -> Int32 {
    guard let install = installUpdate else { return 0 }
    installUpdate = nil
    install()
    return 1
}
