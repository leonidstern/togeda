// An animated .svg or an .html page as the picture (Leo 2026-12-02, "Draw them in a hidden web view"): the page runs
// in a web view of its own, off screen, under the same rules as the old app's sandboxed frame (no network, no
// Togeda, nothing kept: crates/app/src/picture-frame.js holds its clock). The picture window asks for a frame at a time;
// the page is set to that time, drawn, and its picture handed back as RGBA. Ports crates/editor_core/src/code_picture.rs.
import AppKit
import WebKit

final class CodePage: NSObject, WKNavigationDelegate {
    private let window: NSWindow
    private let web: WKWebView
    private let kind: String
    private let code: String
    private var ready = false

    init(runtime: String, kind: String, code: String, w: Int, h: Int) {
        self.kind = kind
        self.code = code
        let cfg = WKWebViewConfiguration()
        cfg.websiteDataStore = .nonPersistent()
        let size = NSRect(x: 0, y: 0, width: max(2, w), height: max(2, h))
        web = WKWebView(frame: size, configuration: cfg)
        // Off every screen, never in the Window menu or the window cycle; it is in the window list only so WebKit draws.
        window = NSWindow(contentRect: size.offsetBy(dx: -30000, dy: -30000), styleMask: [.borderless], backing: .buffered, defer: false)
        super.init()
        window.isReleasedWhenClosed = false
        window.ignoresMouseEvents = true
        window.isExcludedFromWindowsMenu = true
        window.collectionBehavior = [.transient, .ignoresCycle, .stationary]
        window.backgroundColor = .black
        window.contentView = web
        window.orderBack(nil)
        web.navigationDelegate = self
        // Scripts only from the page itself (blob: URLs the runtime makes) and the runtime, nothing from the network.
        let csp = "default-src 'none'; script-src 'unsafe-inline' blob:; style-src 'unsafe-inline' data: blob:; img-src data: blob:; font-src data: blob:; media-src data: blob:"
        let safe = runtime.replacingOccurrences(of: "</script", with: "<\\/script")
        let html = "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"\(csp)\"><script>\(safe)</script></head><body style=\"margin:0;background:#000\"></body></html>"
        web.loadHTMLString(html, baseURL: nil)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard let data = try? JSONSerialization.data(withJSONObject: ["togeda": "load", "kind": kind, "code": code]),
              let json = String(data: data, encoding: .utf8) else { return }
        webView.evaluateJavaScript("window.postMessage(\(json), '*'); 0") { [weak self] _, _ in
            // The page's own scripts set their animations up as they run: a moment before the first frame.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { self?.ready = true }
        }
    }
    // Only loadHTMLString's own first load: the page never navigates away (a link, a script's location change or a
    // redirect would reach the network, which the CSP doesn't cover for the top document). A frame inside it may load
    // only what is already local (the CSP keeps network frames out).
    private var started = false
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        if action.targetFrame?.isMainFrame ?? true {
            let first = !started
            started = true
            return decisionHandler(first && action.navigationType == .other ? .allow : .cancel)
        }
        let scheme = action.request.url?.scheme?.lowercased() ?? "about"
        decisionHandler(["about", "blob", "data"].contains(scheme) ? .allow : .cancel)
    }

    /// The page at `t` seconds, `w`×`h` RGBA (nil before it is ready). Main thread.
    func snap(t: Double, w: Int, h: Int, done: @escaping (Data?) -> Void) {
        guard ready else { return done(nil) }
        let js = "window.postMessage({togeda: 'time', t: \(t.isFinite ? t : 0), playing: false}, '*'); await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); return 0"
        web.callAsyncJavaScript(js, arguments: [:], in: nil, in: .page) { [weak self] _ in
            guard let self = self else { return done(nil) }
            let cfg = WKSnapshotConfiguration()
            cfg.snapshotWidth = NSNumber(value: Double(self.web.bounds.width))
            self.web.takeSnapshot(with: cfg) { image, _ in
                guard let image = image, let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return done(nil) }
                var data = Data(count: w * h * 4)
                let drew: Bool = data.withUnsafeMutableBytes { raw in
                    guard let ctx = CGContext(data: raw.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                                              space: CGColorSpace(name: codePictureP3 ? CGColorSpace.displayP3 : CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
                    ctx.interpolationQuality = .high
                    ctx.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
                    return true
                }
                done(drew ? data : nil)
            }
        }
    }

    func close() {
        web.navigationDelegate = nil
        web.stopLoading()
        window.orderOut(nil)
        window.contentView = nil
        window.close()
    }
}

private final class FrameBox { var data: Data? }

/// Frames in Display P3 for windows color-managed in Display P3 (the app's, togeda_shell_code_display_p3); else sRGB.
var codePictureP3 = false
@_cdecl("togeda_shell_code_display_p3")
public func togeda_shell_code_display_p3(_ on: Int32) { codePictureP3 = on != 0 }

/// Opens a code picture (main thread): `kind` "svg" or "html", the page's text, the runtime's script, its own size.
@_cdecl("togeda_shell_code_open")
public func togeda_shell_code_open(_ runtime: UnsafePointer<CChar>?, _ kind: UnsafePointer<CChar>?, _ code: UnsafePointer<CChar>?, _ w: Int32, _ h: Int32) -> UnsafeMutableRawPointer? {
    guard Thread.isMainThread, let runtime = runtime, let kind = kind, let code = code else { return nil }
    let page = CodePage(runtime: String(cString: runtime), kind: String(cString: kind), code: String(cString: code), w: Int(w), h: Int(h))
    return Unmanaged.passRetained(page).toOpaque()
}

/// The frame at `t` seconds as `w`×`h` RGBA into `out` (`cap` bytes): 0 when written, 1 when there is none yet. Any
/// thread but the main one (it waits for the main thread to draw, at most 3 s).
@_cdecl("togeda_shell_code_frame")
public func togeda_shell_code_frame(_ handle: UnsafeMutableRawPointer?, _ t: Double, _ w: Int32, _ h: Int32, _ out: UnsafeMutablePointer<UInt8>?, _ cap: Int) -> Int32 {
    guard let handle = handle, let out = out, !Thread.isMainThread, w > 0, h > 0, Int(w) * Int(h) * 4 <= cap else { return 1 }
    let page = Unmanaged<CodePage>.fromOpaque(handle).takeUnretainedValue()
    let box = FrameBox()
    let sem = DispatchSemaphore(value: 0)
    DispatchQueue.main.async {
        page.snap(t: t, w: Int(w), h: Int(h)) { data in
            box.data = data
            sem.signal()
        }
    }
    // A late answer lands in the box, never in `out`, which the caller may have let go.
    guard sem.wait(timeout: .now() + 3) == .success, let data = box.data, data.count <= cap else { return 1 }
    data.copyBytes(to: out, count: data.count)
    return 0
}

@_cdecl("togeda_shell_code_close")
public func togeda_shell_code_close(_ handle: UnsafeMutableRawPointer?) {
    guard let handle = handle else { return }
    let page = Unmanaged<CodePage>.fromOpaque(handle)
    DispatchQueue.main.async {
        page.takeUnretainedValue().close()
        page.release()
    }
}
