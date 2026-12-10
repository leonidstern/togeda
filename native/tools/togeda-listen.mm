// togeda-listen: a song at a link heard as a listener hears it (Leo 2026-11-28, taste ear 1b: "by listening").
// The page (YouTube, SoundCloud's embed player, Bandcamp) opens in a hidden WKWebView and plays; only the sound
// of this app's own web view is taken, in real time, into the WAV given by --out: on macOS 14.2+ with a Core
// Audio process tap on its WebKit processes (muted while tapped, so nothing is heard and nothing else on the Mac
// is recorded); on macOS 13-14.1 with ScreenCaptureKit's audio capture, every other app left out. togeda.ts reads that file at once for its measurements and deletes
// it. Nothing is downloaded: the page plays as it would in a browser. Ads (YouTube's) aren't kept: while one
// shows, the sound is dropped and Skip is pressed when it appears.
//
//   togeda-listen <url> --out <file.wav> [--max seconds] [--wait seconds] [--slot i --of n]
//   togeda-listen <url> --list         (an album's, set's or playlist's own track list, as JSON; nothing played)
//
// Progress on stderr; one JSON line on stdout: {"title","seconds","site"} or {"error"}.
// macOS asks once for System Audio Recording (or Screen & System Audio Recording on 13-14.1) for the app this runs from.
#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreAudio/AudioHardware.h>
#import <CoreAudio/AudioHardwareTapping.h>
#import <CoreAudio/CATapDescription.h>
#include <set>
#include <unistd.h>
#import <CoreMedia/CoreMedia.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <WebKit/WebKit.h>
#import <objc/message.h>

#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <vector>

namespace {
std::string esc(NSString* s) {
    std::string o;
    for (char c : std::string(s.UTF8String ?: "")) o += (c == '"' || c == '\\') ? std::string("\\") + c : (c == '\n' ? std::string(" ") : std::string(1, c));
    return o;
}
void say(NSString* w) { std::fprintf(stderr, "%s\n", w.UTF8String); std::fflush(stderr); }
[[noreturn]] void fail(NSString* w) { std::printf("{\"error\":\"%s\"}\n", esc(w).c_str()); std::fflush(stdout); std::exit(2); }

// The WAV, written as the sound comes (16-bit stereo 48 kHz); the header's sizes set at the end.
struct Wav {
    std::FILE* f = nullptr;
    long long frames = 0;
    uint32_t rate = 48000;
    bool open(const char* path) {
        f = std::fopen(path, "wb");
        if (!f) return false;
        unsigned char h[44] = {'R', 'I', 'F', 'F', 0, 0, 0, 0, 'W', 'A', 'V', 'E', 'f', 'm', 't', ' ', 16, 0, 0, 0, 1, 0, 2, 0, 0x80, 0xBB, 0, 0, 0, 0xEE, 2, 0, 4, 0, 16, 0, 'd', 'a', 't', 'a', 0, 0, 0, 0};
        return std::fwrite(h, 1, 44, f) == 44;
    }
    void add(const float* l, const float* r, size_t n) {
        std::vector<int16_t> b(n * 2);
        for (size_t i = 0; i < n; ++i)
            b[i * 2] = int16_t(std::lround(std::fmax(-1.f, std::fmin(1.f, l[i])) * 32767)), b[i * 2 + 1] = int16_t(std::lround(std::fmax(-1.f, std::fmin(1.f, r[i])) * 32767));
        std::fwrite(b.data(), 2, b.size(), f);
        frames += (long long)n;
    }
    // The rate written in the header: the capture's rate divided by the speed the page played at, so a song
    // played 4x faster (no pitch kept: a plain resample) reads back at its own tempo and pitch.
    uint32_t label = 48000;
    void reset() { if (f) std::fseek(f, 44, SEEK_SET); frames = 0; }
    // The header's sizes for what's there now, the file left open at its end.
    void sync() {
        if (!f) return;
        const uint32_t data = uint32_t(frames * 4), riff = data + 36, bytes = label * 4;
        std::fflush(f);
        const long end = std::ftell(f);
        std::fseek(f, 4, SEEK_SET), std::fwrite(&riff, 4, 1, f);
        std::fseek(f, 24, SEEK_SET), std::fwrite(&label, 4, 1, f), std::fwrite(&bytes, 4, 1, f);
        std::fseek(f, 40, SEEK_SET), std::fwrite(&data, 4, 1, f);
        std::fflush(f);
        std::fseek(f, end, SEEK_SET);
    }
    void close() {
        if (!f) return;
        const uint32_t data = uint32_t(frames * 4), riff = data + 36, bytes = label * 4;
        std::fseek(f, 4, SEEK_SET), std::fwrite(&riff, 4, 1, f);
        std::fseek(f, 24, SEEK_SET), std::fwrite(&label, 4, 1, f), std::fwrite(&bytes, 4, 1, f);
        std::fflush(f);
        if (ftruncate(fileno(f), 44 + off_t(data)) != 0) {}
        std::fseek(f, 40, SEEK_SET), std::fwrite(&data, 4, 1, f);
        std::fclose(f), f = nullptr;
    }
};
template <class T> bool prop(AudioObjectID o, AudioObjectPropertySelector sel, T& out) {
    AudioObjectPropertyAddress a{sel, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    UInt32 sz = sizeof(T);
    return AudioObjectGetPropertyData(o, &a, 0, nullptr, &sz, &out) == noErr;
}
// Core Audio's processes (those that have opened audio): object, pid, bundle id.
struct Proc { AudioObjectID obj; pid_t pid; std::string bundle; };
std::vector<Proc> audioProcesses() {
    AudioObjectPropertyAddress a{kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    UInt32 sz = 0;
    if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &a, 0, nullptr, &sz) != noErr) return {};
    std::vector<AudioObjectID> ids(sz / sizeof(AudioObjectID));
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, nullptr, &sz, ids.data()) != noErr) return {};
    std::vector<Proc> out;
    for (AudioObjectID o : ids) {
        pid_t pid = 0;
        CFStringRef b = nullptr;
        prop(o, kAudioProcessPropertyPID, pid);
        prop(o, kAudioProcessPropertyBundleID, b);
        out.push_back({o, pid, b ? std::string(((__bridge NSString*)b).UTF8String ?: "") : std::string()});
        if (b) CFRelease(b);
    }
    return out;
}
// This web view's own WebKit processes (its GPU process plays the sound, its web process may too), by pid, from
// WebKit's own accessors (on WKWebView since macOS 12, not in its public header): several players at once each tap
// exactly theirs. Without them (an older WebKit) only one player can run, by "new since I started".
pid_t webkitPid(WKWebView* w, const char* name) {
    SEL s = sel_registerName(name);
    if (!w || ![w respondsToSelector:s]) return 0;
    return ((pid_t (*)(id, SEL))objc_msgSend)(w, s);
}
}  // namespace

@interface Listener : NSObject <WKNavigationDelegate, SCStreamOutput, SCStreamDelegate, NSWindowDelegate>
@property(nonatomic) NSURL* url;
@property(nonatomic) NSString* out;
@property(nonatomic) double maxSeconds, waitSeconds, speed;
@property(nonatomic) int slot, of;
@property(nonatomic) BOOL listOnly;
@property(nonatomic) NSWindow* window;
@property(nonatomic) WKWebView* web;
@property(nonatomic) SCStream* stream;
@property(nonatomic) NSString* title;
@property(nonatomic) NSString* site;
@end

@implementation Listener {
    Wav _wav;
    std::atomic<bool> _keep;   // the page is playing the song (not an ad, not paused)
    std::atomic<bool> _done;
    double _started, _lastSound, _songLength;
    int _polls, _stopped;
    bool _early;
    bool _played;
    std::set<AudioObjectID> _before;      // Core Audio's processes before the web view existed: never ours
    std::set<AudioObjectID> _tapped;      // the web view's audio processes, in the muted tap
    int _primeTries;
    id _desc;                         // the tap's CATapDescription
    AudioObjectID _tap, _agg;
    double _t0, _w0;                  // media time and wall time when playing was first seen (to check the speed)
    bool _speedChecked;
    AudioDeviceIOProcID _io;
    bool _tapping;
}

- (void)start {
    _stopped = 0, _played = false, _early = false, _t0 = -1, _w0 = 0, _speedChecked = false;
    _keep = false, _done = false, _started = NSDate.timeIntervalSinceReferenceDate, _lastSound = 0, _songLength = 0, _polls = 0;
    NSString* host = self.url.host.lowercaseString ?: @"";
    self.site = [host containsString:@"youtu"] ? @"youtube" : [host containsString:@"soundcloud"] ? @"soundcloud" : [host containsString:@"bandcamp"] ? @"bandcamp" : @"page";
    if (!_wav.open(self.out.UTF8String)) fail(@"can't write the temp file");
    _tap = 0, _agg = 0, _io = nullptr, _tapping = false;
    if (@available(macOS 14.2, *)) {
        // Silent from the first sample: the web view first plays a silent page (an AudioContext of zeros), so WebKit's
        // audio process for it starts with nothing to hear; that process (and only it) goes into a muted tap; then the
        // real page loads. Other apps are never in the tap, never muted, never taken.
        for (const auto& p : audioProcesses()) _before.insert(p.obj);
        _primeTries = 0;
        [self makeWebView];
        [self.web loadHTMLString:@"<!doctype html><script>const c = new AudioContext(); const o = c.createConstantSource(); o.offset.value = 0; o.connect(c.destination); o.start(); c.resume();</script>"
                         baseURL:[NSURL URLWithString:@"https://localhost/"]];
        [NSTimer scheduledTimerWithTimeInterval:0.2 target:self selector:@selector(prime:) userInfo:nil repeats:YES];
        return;
    }
    self.speed = 1;
    say(@"togeda-listen: macOS before 14.2: ScreenCaptureKit takes the sound at 1x, and you will hear it play (no silent tap there)");
    // Capture first: only this app's sound (its web views' too), at 48 kHz stereo.
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:NO completionHandler:^(SCShareableContent* content, NSError* err) {
        if (err || !content) {
            fail([NSString stringWithFormat:@"no permission to record this app's sound (%@): allow it in System Settings › Privacy & Security › Screen & System Audio Recording for the app you run togeda from, then try again",
                                            err.localizedDescription ?: @"ScreenCaptureKit"]);
        }
        const pid_t me = NSProcessInfo.processInfo.processIdentifier;
        if (std::getenv("TOGEDA_LISTEN_DEBUG")) for (SCRunningApplication* a in content.applications) say([NSString stringWithFormat:@"app %d %@ %@", a.processID, a.bundleIdentifier, a.applicationName]);
        SCRunningApplication* app = nil;
        for (SCRunningApplication* a in content.applications) if (a.processID == me) app = a;
        SCDisplay* display = content.displays.firstObject;
        if (!display) fail(@"no display to capture on");
        // Its own app when listed; else every other app left out (their sound isn't taken).
        NSMutableArray<SCRunningApplication*>* others = [NSMutableArray array];
        for (SCRunningApplication* a in content.applications) if (a.processID != me) [others addObject:a];
        SCContentFilter* filter = app ? [[SCContentFilter alloc] initWithDisplay:display includingApplications:@[ app ] exceptingWindows:@[]]
                                      : [[SCContentFilter alloc] initWithDisplay:display excludingApplications:others exceptingWindows:@[]];
        SCStreamConfiguration* cfg = [SCStreamConfiguration new];
        cfg.capturesAudio = YES;
        cfg.excludesCurrentProcessAudio = NO;
        cfg.sampleRate = 48000;
        cfg.channelCount = 2;
        cfg.width = 2, cfg.height = 2;  // video is required; the smallest
        cfg.minimumFrameInterval = CMTimeMake(1, 1);
        self.stream = [[SCStream alloc] initWithFilter:filter configuration:cfg delegate:self];
        NSError* e2 = nil;
        [self.stream addStreamOutput:self type:SCStreamOutputTypeAudio sampleHandlerQueue:dispatch_queue_create("listen.audio", DISPATCH_QUEUE_SERIAL) error:&e2];
        if (e2) fail([NSString stringWithFormat:@"capture: %@", e2.localizedDescription]);
        [self.stream startCaptureWithCompletionHandler:^(NSError* e3) {
            if (e3) fail([NSString stringWithFormat:@"capture didn't start (%@): allow Screen & System Audio Recording for the app you run togeda from", e3.localizedDescription]);
            dispatch_async(dispatch_get_main_queue(), ^{ [self openPage]; });
        }];
    }];
}

- (void)openPage { [self makeWebView]; [self loadTarget]; }

- (void)makeWebView {
    WKWebViewConfiguration* c = [WKWebViewConfiguration new];
    // Plays without a click; reading a track list (--list) can't play anything at all.
    c.mediaTypesRequiringUserActionForPlayback = self.listOnly ? WKAudiovisualMediaTypeAll : WKAudiovisualMediaTypeNone;
    c.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;             // no cookies kept
    if (@available(macOS 14.0, *)) c.preferences.inactiveSchedulingPolicy = WKInactiveSchedulingPolicyNone;  // never suspended or throttled
    // The player in sight, as the sites' terms expect: a small window, the players side by side in a grid at the top
    // right of the screen (slot of of), each its own app so each has its own WebKit sound process and its own muted
    // tap. Closing one stops the run. Reading a track list (--list) plays nothing and stays out of sight.
    const NSRect vis = NSScreen.mainScreen ? NSScreen.mainScreen.visibleFrame : NSMakeRect(0, 0, 1280, 800);
    const CGFloat w = 360, h = 230;
    const int cols = std::min(std::max(1, self.of), 3), col = self.slot % cols, row = self.slot / cols;
    const NSRect at = NSMakeRect(NSMaxX(vis) - (cols - col) * (w + 6), NSMaxY(vis) - (row + 1) * (h + 30), w, h);
    self.window = [[NSWindow alloc] initWithContentRect:at styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable backing:NSBackingStoreBuffered defer:NO];
    self.window.title = [NSString stringWithFormat:@"Togeda listening %d/%d (muted)", self.slot + 1, std::max(1, self.of)];
    self.window.delegate = self;
    self.window.releasedWhenClosed = NO;
    // Out of sight for everything but YouTube (Leo 2026-11-28, "forget youtube its bandcamp", "why opening browser
    // windows"): fully transparent, clicks pass through, behind every window, never focused; a page still counts as
    // visible there, so it plays. YouTube's player stays in sight.
    const bool shown = !self.listOnly && [self.site isEqualToString:@"youtube"];
    if (!shown) {
        self.window.alphaValue = 0, self.window.ignoresMouseEvents = YES, self.window.opaque = NO, self.window.hasShadow = NO;
        self.window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorTransient | NSWindowCollectionBehaviorIgnoresCycle;
        self.window.excludedFromWindowsMenu = YES;
    }
    // The page lays out as a desktop browser would (1280 wide), shown scaled down in the small window.
    self.web = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, w, h) configuration:c];
    if (@available(macOS 11.0, *)) self.web.pageZoom = w / 1280;
    self.web.navigationDelegate = self;
    self.web.customUserAgent = @"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";
    self.window.contentView = self.web;
    if (shown) [self.window orderFrontRegardless];
    else [self.window orderBack:nil];
}

// The person closed a player: the run stops (togeda keeps the finished tracks).
- (void)windowWillClose:(NSNotification*)n {
    if (_done.exchange(true)) return;
    if (@available(macOS 14.2, *)) if (_tapping) { AudioDeviceStop(_agg, _io); AudioDeviceDestroyIOProcID(_agg, _io); AudioHardwareDestroyAggregateDevice(_agg); AudioHardwareDestroyProcessTap(_tap); }
    std::printf("{\"error\":\"closed\"}\n");
    std::fflush(stdout);
    std::exit(3);
}

// --list: the page's own track list (an album, a set, a playlist), nothing played.
- (void)listTracks {
    WKWebViewConfiguration* c = [WKWebViewConfiguration new];
    (void)c;
    [self makeWebView];
    [self.web loadRequest:[NSURLRequest requestWithURL:self.url]];
    __block int tries = 0;
    [NSTimer scheduledTimerWithTimeInterval:1 repeats:YES block:^(NSTimer* t) {
        NSString* js = @"(() => { window.scrollTo(0, document.body.scrollHeight);"
            "const clean = (h) => { const u = new URL(h); const v = u.searchParams.get('v'); u.hash = ''; u.search = v ? '?v=' + v : ''; return u.href; };"
            "const pick = (sel) => [...document.querySelectorAll(sel)].map((a) => ({ url: clean(a.href), title: (a.innerText || a.title || '').trim() })).filter((x) => x.url);"
            "let t = pick('#track_table a[href*=\"/track/\"], .track_list a[href*=\"/track/\"]');"
            "if (!t.length) { try { const d = JSON.parse(document.querySelector('script[data-tralbum]').dataset.tralbum); t = (d.trackinfo || []).filter((x) => x.title_link).map((x) => ({ url: new URL(x.title_link, location.href).href, title: x.title })); } catch (e) {} }"
            "if (!t.length) t = pick('.trackList__item a.trackItem__trackTitle, a.trackItem__trackTitle');"
            "if (!t.length) t = pick('ytd-playlist-video-renderer a#video-title, ytd-playlist-panel-video-renderer a#wc-endpoint');"
            // A store's listing (Envato Elements): each item's preview audio file, from the page's own markup and data.
            "if (!t.length) { const seen = new Set(); const html = document.documentElement.innerHTML.replace(/\\\\u002F/g, '/').replace(/\\\\\//g, '/');"
            "  for (const m of html.matchAll(/https:\\/\\/[^\"'\\s<>]+?\\.(?:mp3|m4a)(?:\\?[^\"'\\s<>]*)?/g)) { const u = m[0]; if (!seen.has(u)) { seen.add(u); t.push({ url: u, title: '' }); } } }"
            "const by = new Map(); for (const x of t) if (!by.has(x.url) || (!by.get(x.url).title && x.title)) by.set(x.url, x); return JSON.stringify([...by.values()]); })()";
        [self.web evaluateJavaScript:js completionHandler:^(id r, NSError*) {
            NSArray* a = [r isKindOfClass:NSString.class] ? [NSJSONSerialization JSONObjectWithData:[(NSString*)r dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil] : nil;
            if (a.count || ++tries >= 15) {
                [t invalidate];
                std::printf("{\"tracks\":%s}\n", a.count ? std::string([(NSString*)r UTF8String]).c_str() : "[]");
                std::fflush(stdout);
                std::exit(0);
            }
        }];
    }];
}

// The page itself, once the sound is taken care of; polled from here on.
- (void)loadTarget {
    say([NSString stringWithFormat:@"togeda-listen: opening %@ (%@)", self.url.absoluteString, self.site]);
    [NSTimer scheduledTimerWithTimeInterval:0.5 target:self selector:@selector(poll) userInfo:nil repeats:YES];
    // SoundCloud's track page asks to sign in when Play is pressed from outside; its embed player (the widget sites put
    // on their pages, with SoundCloud's own Widget API) plays it without one, says its length and when it finishes.
    if ([self.site isEqualToString:@"soundcloud"] && ![self.url.host hasPrefix:@"w."]) {
        NSURLComponents* w = [NSURLComponents componentsWithString:@"https://w.soundcloud.com/player/"];
        w.queryItems = @[ [NSURLQueryItem queryItemWithName:@"url" value:self.url.absoluteString], [NSURLQueryItem queryItemWithName:@"auto_play" value:@"false"],
                          [NSURLQueryItem queryItemWithName:@"hide_related" value:@"true"] ];
        NSString* html = [NSString stringWithFormat:@"<!doctype html><html><body style='margin:0'><iframe id='p' width='100%%' height='300' allow='autoplay' src='%@'></iframe>"
            "<script src='https://w.soundcloud.com/player/api.js'></script><script>"
            "const w = SC.Widget(document.getElementById('p')); window.__sc = { t: 0, d: 0, ended: false, playing: false, title: '' };"
            "w.bind(SC.Widget.Events.READY, () => { w.getDuration((d) => window.__sc.d = d / 1000); w.getCurrentSound((x) => { window.__sc.title = x ? x.title : ''; window.__sc.url = x ? x.permalink_url : ''; window.__sc.none = !x; }); w.play(); });"
            "w.bind(SC.Widget.Events.PLAY, () => window.__sc.playing = true); w.bind(SC.Widget.Events.PAUSE, () => window.__sc.playing = false);"
            "w.bind(SC.Widget.Events.PLAY_PROGRESS, (e) => window.__sc.t = e.currentPosition / 1000);"
            "w.bind(SC.Widget.Events.FINISH, () => { window.__sc.ended = true; window.__sc.playing = false; w.pause(); });"
            "</script></body></html>", w.URL.absoluteString];
        [self.web loadHTMLString:html baseURL:[NSURL URLWithString:@"https://localhost/"]];
        return;
    }
    // A link straight to an audio file (a store's preview .mp3): the web view's own page for it never plays, so an
    // audio element of ours plays it (Leo 2026-11-29, Envato previews came back empty).
    NSString* ext = self.url.pathExtension.lowercaseString;
    if (!self.url.isFileURL && [@[ @"mp3", @"m4a", @"aac", @"wav", @"ogg", @"oga", @"flac", @"opus" ] containsObject:ext]) {
        NSString* src = [self.url.absoluteString stringByReplacingOccurrencesOfString:@"'" withString:@"%27"];
        NSString* html = [NSString stringWithFormat:@"<!doctype html><html><head><title>%@</title></head><body><audio id='a' preload='auto' autoplay src='%@'></audio>"
            "<script>const a = document.getElementById('a'); a.addEventListener('canplay', () => a.play().catch(() => {})); a.play().catch(() => {});</script></body></html>",
            self.url.lastPathComponent, src];
        [self.web loadHTMLString:html baseURL:[NSURL URLWithString:@"https://localhost/"]];
        return;
    }
    // A file on this Mac (a check against the same song read as a file): the web view's own player for it.
    if (self.url.isFileURL) { [self.web loadFileURL:self.url allowingReadAccessToURL:self.url.URLByDeletingLastPathComponent]; return; }
    [self.web loadRequest:[NSURLRequest requestWithURL:self.url]];
}

// Every half second: the page's player in JavaScript (its video or audio element, an ad showing, Play and Skip
// pressed when they're there), whether to keep the sound, and when the song has ended.
- (void)poll {
    if (_done) return;
    ++_polls;
    NSString* js = [NSString stringWithFormat:@"window.__togedaRate = %g;", self.speed];
    js = [js stringByAppendingString:@"(() => {"
        "const q = (s) => document.querySelector(s);"
        "const consent = [...document.querySelectorAll('button,a')].find((b) => /^(reject all|decline|decline optional cookies|only necessary|necessary only)$/i.test((b.innerText||'').trim()));"
        "if (consent && !window.__togedaConsent) { window.__togedaConsent = 1; consent.click(); }"
        "const ad = !!q('.ad-showing, .ytp-ad-player-overlay');"
        "const skip = q('.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern'); if (skip) skip.click();"
        "const m = [...document.querySelectorAll('video, audio')].find((x) => x.duration > 0) || null;"
        "if (m) { m.muted = false; m.volume = 1; m.preservesPitch = false; m.webkitPreservesPitch = false; if (window.__togedaRate && m.playbackRate !== window.__togedaRate) m.playbackRate = window.__togedaRate; if (m.paused && !m.ended && !window.__togedaPaused) m.play().catch(() => {}); }"
        "if (!m || m.paused) { const b = q('.playButton:not(.playing), .sc-button-play:not(.sc-button-pause), .playbutton:not(.playing), .ytp-large-play-button, .ytp-play-button[data-title-no-tooltip=\"Play\"]'); if (b && !window.__togedaClicked) { window.__togedaClicked = (window.__togedaClicked||0) + 1; b.click(); } }"
        "const sc = q('.playbackTimeline__duration span[aria-hidden]'), scNow = q('.playbackTimeline__timePassed span[aria-hidden]');"
        "const secs = (t) => t ? t.innerText.split(':').reduce((a, x) => a * 60 + Number(x), 0) : 0;"
        "const playing = m ? !m.paused && !m.ended : !!q('.playControl.playing, .sc-button-pause, .playButton.playing');"
        "if (window.__sc) { const x = window.__sc; return JSON.stringify({ ad: false, playing: x.playing, ended: x.ended, t: x.t, d: x.d, title: x.title, sound: x.url || '', none: !!x.none }); }"
        "return JSON.stringify({ ad, playing, ended: m ? m.ended : false, t: m ? m.currentTime : secs(scNow), d: m && isFinite(m.duration) ? m.duration : secs(sc), title: document.title });"
        "})()"];
    [self.web evaluateJavaScript:js completionHandler:^(id r, NSError* jsErr) {
        if (jsErr && std::getenv("TOGEDA_LISTEN_DEBUG")) say([NSString stringWithFormat:@"js: %@", jsErr]);
        if (![r isKindOfClass:NSString.class]) return;
        NSDictionary* j = [NSJSONSerialization JSONObjectWithData:[(NSString*)r dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
        if (!j) return;
        // A link that isn't there (2026-11-28: a 404 played SoundCloud's other tracks, a missing Bandcamp track its
        // artist's page): the player's sound must be the one asked for, else nothing is kept.
        if (!self.listOnly) {
            NSString* asked = self.url.path.lowercaseString ?: @"";
            if ([self.site isEqualToString:@"soundcloud"] && ([j[@"none"] boolValue] || ([j[@"sound"] length] && ![[[NSURL URLWithString:j[@"sound"]].path lowercaseString] isEqualToString:asked]))) { [self finish:@"not found: SoundCloud has no such track (or it's private)"]; return; }
            NSString* now = self.web.URL.path.lowercaseString ?: @"";
            if ([self.site isEqualToString:@"bandcamp"] && ([asked hasPrefix:@"/track/"] || [asked hasPrefix:@"/album/"]) && self.web.URL && ![now isEqualToString:asked]) { [self finish:@"not found: Bandcamp sent its own page instead of this track"]; return; }
        }
        if (std::getenv("TOGEDA_LISTEN_DEBUG")) {
            say((NSString*)r);
            if (self->_polls == 16) {
                [self.web evaluateJavaScript:@"JSON.stringify({hidden: document.hidden, vis: document.visibilityState, btn: [...document.querySelectorAll('button,a,[role=button]')].filter(b => /play/i.test(b.className + ' ' + (b.title||'') + ' ' + (b.getAttribute('aria-label')||''))).slice(0, 8).map(b => b.tagName + '.' + String(b.className).slice(0, 60) + ' [' + (b.title || b.getAttribute('aria-label') || '') + ']'), media: document.querySelectorAll('video,audio').length})" completionHandler:^(id r2, NSError*) { say([NSString stringWithFormat:@"debug %@", r2]); }];
                [self.web takeSnapshotWithConfiguration:nil completionHandler:^(NSImage* img, NSError*) {
                    NSData* png = [[NSBitmapImageRep imageRepWithData:img.TIFFRepresentation] representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
                    [png writeToFile:@"/tmp/togeda-listen-debug.png" atomically:YES];
                }];
            }
        }
        const bool ad = [j[@"ad"] boolValue], playing = [j[@"playing"] boolValue], ended = [j[@"ended"] boolValue];
        const double t = [j[@"t"] doubleValue], d = [j[@"d"] doubleValue];
        // Another track's title once ours has played: the player went on to the next one; ours is over.
        // (Titles compared as words only: Bandcamp puts "▶︎ " in front while it plays.)
        NSString* (^words)(NSString*) = ^NSString*(NSString* x) { return [[x componentsSeparatedByCharactersInSet:NSCharacterSet.alphanumericCharacterSet.invertedSet] componentsJoinedByString:@""].lowercaseString; };
        if (self->_played && self.title.length && [j[@"title"] length] && ![words(j[@"title"]) isEqualToString:words(self.title)] && double(self->_wav.frames) / self->_wav.label >= 10) { [self finish:nil]; return; }
        if ([j[@"title"] length] && !self->_played) self.title = j[@"title"];
        if (!ad && d > 0) self->_songLength = d;
        if (@available(macOS 14.2, *)) [self guardSilence];
        // Kept while no ad shows and the page plays (or its sound comes: embed players keep their state to themselves).
        self->_keep = !ad && (playing || self->_tapping || self.stream);
        const double now = NSDate.timeIntervalSinceReferenceDate, heard = double(self->_wav.frames) / self->_wav.label;
        // A first reading after 30 s of the song: the file's header made right so it can be read while it grows.
        if (!self->_early && heard >= 30 && !ad) { self->_early = true; self->_wav.sync(); say(@"togeda-listen: early"); }
        if (self->_polls % 20 == 0)
            say([NSString stringWithFormat:@"togeda-listen: %@ %.0f of %.0f s heard%@", ad ? @"an ad is playing (not kept);" : playing ? @"playing," : @"waiting for the player;", heard, self->_songLength, d > 0 && !ad ? [NSString stringWithFormat:@" (page at %.0f s)", t] : @""]);
        // Done: the song ended, it reached its length or --max, or nothing played for --wait seconds.
        // Done at the song's end by the page's own clock (media time), or its length heard, or --max.
        if ((ended && heard > 5) || (self->_songLength > 0 && !ad && self->_played && (t >= self->_songLength - 0.3 || heard >= self->_songLength - 0.5)) || heard >= self.maxSeconds) [self finish:nil];
        else if (heard < 1 && now - self->_started > self.waitSeconds) [self finish:@"the page didn't play (sign-in, region, or a player this doesn't know)"];
        // (Silence the tap wrote while nothing played is no song: a page that never played says so.)
        else if (!self->_played && !playing && self->_lastSound == 0 && now - self->_started > self.waitSeconds) [self finish:@"nothing played (the page's player never started)"];
        else if (heard >= 10 && !ad && self->_played && now - self->_lastSound > 5) [self finish:nil];  // 5 s of silence: the song is over
        else if (self->_played && !playing && !ad && heard >= 10 && ++self->_stopped >= 3) [self finish:nil];  // the player stopped at the song's end
        if (playing) self->_played = true, self->_stopped = 0;
    }];
}

// Waiting for the web view's audio process (playing silence) to show in Core Audio, then the muted tap on it.
- (void)prime:(NSTimer*)timer API_AVAILABLE(macos(14.2)) {
    std::vector<AudioObjectID> ours;
    const pid_t gpu = webkitPid(self.web, "_gpuProcessIdentifier"), web = webkitPid(self.web, "_webProcessIdentifier");
    for (const auto& p : audioProcesses())
        if (gpu > 0 ? (p.pid == gpu || p.pid == web) : (!_before.count(p.obj) && p.bundle.rfind("com.apple.WebKit", 0) == 0)) ours.push_back(p.obj);
    if (ours.empty()) {
        if (++_primeTries > 75) [timer invalidate], fail(@"the web view's sound never started (15 s): nothing played");
        return;
    }
    [timer invalidate];
    [self startTap:ours];
    [self loadTarget];
}

// The silent tap (macOS 14.2+): exactly the web view's own audio processes, muted, so none of it reaches any output.
// Read through a private aggregate device at the device's own rate.
- (void)startTap:(const std::vector<AudioObjectID>&)ours API_AVAILABLE(macos(14.2)) {
    NSMutableArray<NSNumber*>* ids = [NSMutableArray array];
    for (AudioObjectID o : ours) _tapped.insert(o), [ids addObject:@(o)];
    CATapDescription* d = [[CATapDescription alloc] initStereoMixdownOfProcesses:ids];
    d.name = @"Togeda listen";
    d.privateTap = YES;
    d.muteBehavior = CATapMuted;
    if (AudioHardwareCreateProcessTap(d, &_tap) != noErr) fail(@"no process tap (allow System Audio Recording for the app you run togeda from)");
    NSDictionary* agg = @{ @kAudioAggregateDeviceNameKey: @"Togeda listen", @kAudioAggregateDeviceUIDKey: NSUUID.UUID.UUIDString, @kAudioAggregateDeviceIsPrivateKey: @YES,
                           @kAudioAggregateDeviceTapAutoStartKey: @YES, @kAudioAggregateDeviceTapListKey: @[ @{ @kAudioSubTapUIDKey: d.UUID.UUIDString } ] };
    if (AudioHardwareCreateAggregateDevice((__bridge CFDictionaryRef)agg, &_agg) != noErr) fail(@"no aggregate device for the tap");
    {
        AudioObjectPropertyAddress na{kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
        Float64 now = 0;
        UInt32 n2 = sizeof(now);
        AudioObjectGetPropertyData(_agg, &na, 0, nullptr, &n2, &now);
        _wav.rate = now > 0 ? uint32_t(now) : 48000;
    }
    AudioStreamBasicDescription f{};
    AudioObjectPropertyAddress fa{kAudioTapPropertyFormat, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    UInt32 sz = sizeof(f);
    AudioObjectGetPropertyData(_tap, &fa, 0, nullptr, &sz, &f);
    const bool interleaved = !(f.mFormatFlags & kAudioFormatFlagIsNonInterleaved);
    const UInt32 ch = std::max<UInt32>(1, f.mChannelsPerFrame);
    __block Listener* me2 = self;
    AudioDeviceCreateIOProcIDWithBlock(&_io, _agg, dispatch_queue_create("listen.tap", DISPATCH_QUEUE_SERIAL), ^(const AudioTimeStamp*, const AudioBufferList* in, const AudioTimeStamp*, AudioBufferList*, const AudioTimeStamp*) {
        if (!in || !in->mNumberBuffers) return;
        std::vector<float> l, r;
        if (interleaved) {
            const auto* x = static_cast<const float*>(in->mBuffers[0].mData);
            const size_t n = in->mBuffers[0].mDataByteSize / sizeof(float) / ch;
            l.resize(n), r.resize(n);
            for (size_t i = 0; i < n; ++i) l[i] = x[i * ch], r[i] = x[i * ch + (ch > 1 ? 1 : 0)];
        } else {
            const size_t n = in->mBuffers[0].mDataByteSize / sizeof(float);
            const auto* a = static_cast<const float*>(in->mBuffers[0].mData);
            const auto* b = in->mNumberBuffers > 1 ? static_cast<const float*>(in->mBuffers[1].mData) : a;
            l.assign(a, a + n), r.assign(b, b + n);
        }
        [me2 take:l.data() right:r.data() frames:l.size()];
    });
    if (AudioDeviceStart(_agg, _io) != noErr) fail(@"the tap didn't start");
    _tapping = true;
    // Always 1x (Leo 2026-11-28, "1x, exact form", "dont keep 2"): faster lost the top end and the section cuts.
    [self setSpeed:1 restart:NO];
    say([NSString stringWithFormat:@"togeda-listen: silent: only this web view's sound (%zu process%@, muted for every output); %u Hz", ours.size(), ours.size() == 1 ? @"" : @"es", _wav.rate]);
}

- (bool)mine:(const Proc&)p {
    const pid_t gpu = webkitPid(self.web, "_gpuProcessIdentifier"), web = webkitPid(self.web, "_webProcessIdentifier");
    if (gpu > 0) return p.pid == gpu || p.pid == web;
    return self.of <= 1 && !_before.count(p.obj) && p.bundle.rfind("com.apple.WebKit", 0) == 0;
}

// A web view audio process that isn't in the tap (WebKit started another one) could be heard: stop at once.
- (void)guardSilence API_AVAILABLE(macos(14.2)) {
    if (!_tapping) return;
    for (const auto& p : audioProcesses())
        if (!_tapped.count(p.obj) && [self mine:p]) {
            [self.web stopLoading];
            [self.web loadHTMLString:@"" baseURL:nil];
            fail(@"the web view started another audio process, outside the silent tap: stopped at once so nothing is heard");
        }
}

// The speed the page plays at (no pitch kept), and the header's rate to undo it.
- (void)setSpeed:(double)sp restart:(BOOL)restart {
    self.speed = sp;
    _wav.label = uint32_t(std::lround(double(_wav.rate) / sp));
    if (restart) _wav.reset(), _t0 = -1, _speedChecked = false;
    [self.web evaluateJavaScript:[NSString stringWithFormat:@"window.__togedaRate = %g; (() => { const m = [...document.querySelectorAll('video, audio')].find((x) => x.duration > 0); if (m) { %@ m.preservesPitch = false; m.webkitPreservesPitch = false; m.playbackRate = %g; } })()", sp, restart ? @"m.currentTime = 0;" : @"", sp] completionHandler:nil];
}

- (void)take:(const float*)l right:(const float*)r frames:(size_t)n {
    if (!_keep || _done || !n) return;
    _wav.add(l, r, n);
    float pk = 0;
    for (size_t i = 0; i < n; ++i) pk = std::fmax(pk, std::fabs(l[i]));
    if (pk > 1e-4f) _lastSound = NSDate.timeIntervalSinceReferenceDate;
}

- (void)stream:(SCStream*)stream didOutputSampleBuffer:(CMSampleBufferRef)sb ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeAudio || !_keep || _done) return;
    CMBlockBufferRef block = nullptr;
    AudioBufferList list;
    size_t need = 0;
    CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sb, &need, nullptr, 0, nullptr, nullptr, 0, nullptr);
    std::vector<char> mem(need);
    auto* abl = reinterpret_cast<AudioBufferList*>(mem.data());
    if (CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sb, nullptr, abl, need, nullptr, nullptr, kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment, &block) != noErr) return;
    (void)list;
    const size_t n = CMSampleBufferGetNumSamples(sb);
    // ScreenCaptureKit gives float, non-interleaved: one buffer a channel.
    const float* l = abl->mNumberBuffers > 0 ? static_cast<const float*>(abl->mBuffers[0].mData) : nullptr;
    const float* r = abl->mNumberBuffers > 1 ? static_cast<const float*>(abl->mBuffers[1].mData) : l;
    if (l && n) [self take:l right:r frames:n];
    if (block) CFRelease(block);
}

- (void)stream:(SCStream*)stream didStopWithError:(NSError*)error { if (!_done) fail([NSString stringWithFormat:@"capture stopped: %@", error.localizedDescription]); }

// A link that isn't there: the site's own answer says so (2026-11-28: a missing Bandcamp track is a 404 that shows the
// artist's page, whose player then played another song).
- (void)webView:(WKWebView*)webView decidePolicyForNavigationResponse:(WKNavigationResponse*)r decisionHandler:(void (^)(WKNavigationResponsePolicy))done {
    NSHTTPURLResponse* h = [r.response isKindOfClass:NSHTTPURLResponse.class] ? (NSHTTPURLResponse*)r.response : nil;
    if (r.forMainFrame && h && h.statusCode >= 400 && !self.listOnly) {
        done(WKNavigationResponsePolicyCancel);
        [self finish:[NSString stringWithFormat:@"not found: %@ answered %ld for this link", self.site, (long)h.statusCode]];
        return;
    }
    done(WKNavigationResponsePolicyAllow);
}

- (void)finish:(NSString*)error {
    if (_done.exchange(true)) return;
    [self.stream stopCaptureWithCompletionHandler:^(NSError*) {}];
    if (@available(macOS 14.2, *)) if (_tapping) { AudioDeviceStop(_agg, _io); AudioDeviceDestroyIOProcID(_agg, _io); AudioHardwareDestroyAggregateDevice(_agg); AudioHardwareDestroyProcessTap(_tap); }
    [self.web stopLoading];
    _wav.close();
    if (error) fail(error);
    if (_wav.frames < (long long)_wav.label * 5) fail(_tapping ? @"no sound came through: allow System Audio Recording for the app you run togeda from (System Settings › Privacy & Security), then try again" : @"under 5 seconds heard");
    NSString* t = [self.title stringByReplacingOccurrencesOfString:@" - YouTube" withString:@""] ?: self.url.absoluteString;
    std::printf("{\"title\":\"%s\",\"seconds\":%.1f,\"site\":\"%s\",\"speed\":%g,\"silent\":%s,\"rate\":%u}\n", esc(t).c_str(), double(_wav.frames) / _wav.label, self.site.UTF8String, self.speed,
                _tapping ? "true" : "false", _wav.rate);
    std::fflush(stdout);
    std::exit(0);
}
@end

int main(int argc, char** argv) {
    @autoreleasepool {
        if (argc < 3) return std::fprintf(stderr, "togeda-listen <url> --out <file.wav> [--max s] [--wait s] [--slot i --of n] | <url> --list\n"), 1;
        if (@available(macOS 13.0, *)) {} else fail(@"listening to links needs macOS 13 or later (ScreenCaptureKit's audio)");
        Listener* l = [Listener new];
        l.url = [NSURL URLWithString:@(argv[1])];
        l.maxSeconds = 600, l.waitSeconds = 30;
        for (int i = 2; i + 1 < argc; i += 2) {
            const std::string a = argv[i];
            if (a == "--out") l.out = @(argv[i + 1]);
            else if (a == "--max") l.maxSeconds = std::atof(argv[i + 1]);
            else if (a == "--wait") l.waitSeconds = std::atof(argv[i + 1]);
            else if (a == "--slot") l.slot = std::atoi(argv[i + 1]);
            else if (a == "--of") l.of = std::atoi(argv[i + 1]);
        }
        for (int i = 2; i < argc; ++i) if (std::string(argv[i]) == "--list") l.listOnly = YES;
        if (!l.url.scheme || (!l.out && !l.listOnly)) fail(@"a link and --out please (or --list)");
        // Stopped by togeda (another player was closed, or Ctrl+C): out at once, nothing kept.
        signal(SIGTERM, [](int) { std::_Exit(4); });
        NSApplication* app = NSApplication.sharedApplication;
        app.activationPolicy = NSApplicationActivationPolicyAccessory;  // no Dock icon, no menu bar
        dispatch_async(dispatch_get_main_queue(), ^{ if (l.listOnly) [l listTracks]; else [l start]; });
        [app run];
    }
    return 0;
}
