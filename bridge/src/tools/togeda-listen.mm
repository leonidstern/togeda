// togeda-listen: a song at a link heard as a listener hears it (Leo 2026-11-28, taste ear 1b: "by listening").
// The page (YouTube, SoundCloud's embed player, Bandcamp) opens in a hidden WKWebView and plays; only the sound
// of this app's own web view is taken, in real time, into the WAV given by --out: on macOS 14.2+ with a Core
// Audio process tap on its WebKit processes (muted while tapped, so nothing is heard and nothing else on the Mac
// is recorded); on macOS 13-14.1 with ScreenCaptureKit's audio capture, every other app left out. togeda.ts reads that file at once for its measurements and deletes
// it. Nothing is downloaded: the page plays as it would in a browser. Ads (YouTube's) aren't kept: while one
// shows, the sound is dropped and Skip is pressed when it appears.
//
//   togeda-listen <url> --out <file.wav> [--max seconds] [--wait seconds]
//
// Progress on stderr; one JSON line on stdout: {"title","seconds","site"} or {"error"}.
// macOS asks once for System Audio Recording (or Screen & System Audio Recording on 13-14.1) for the app this runs from.
#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreAudio/AudioHardware.h>
#import <CoreAudio/AudioHardwareTapping.h>
#import <CoreAudio/CATapDescription.h>
#include <set>
#import <CoreMedia/CoreMedia.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <WebKit/WebKit.h>

#include <atomic>
#include <cmath>
#include <cstdio>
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
    void close() {
        if (!f) return;
        const uint32_t data = uint32_t(frames * 4), riff = data + 36, bytes = rate * 4;
        std::fseek(f, 4, SEEK_SET), std::fwrite(&riff, 4, 1, f);
        std::fseek(f, 24, SEEK_SET), std::fwrite(&rate, 4, 1, f), std::fwrite(&bytes, 4, 1, f);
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
}  // namespace

@interface Listener : NSObject <WKNavigationDelegate, SCStreamOutput, SCStreamDelegate>
@property(nonatomic) NSURL* url;
@property(nonatomic) NSString* out;
@property(nonatomic) double maxSeconds, waitSeconds;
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
    bool _played;
    std::set<pid_t> _before;          // WebKit's processes before ours started: not ours
    AudioObjectID _tap, _agg;
    AudioDeviceIOProcID _io;
    bool _tapping;
}

- (void)start {
    _stopped = 0, _played = false;
    _keep = false, _done = false, _started = NSDate.timeIntervalSinceReferenceDate, _lastSound = 0, _songLength = 0, _polls = 0;
    NSString* host = self.url.host.lowercaseString ?: @"";
    self.site = [host containsString:@"youtu"] ? @"youtube" : [host containsString:@"soundcloud"] ? @"soundcloud" : [host containsString:@"bandcamp"] ? @"bandcamp" : @"page";
    if (!_wav.open(self.out.UTF8String)) fail(@"can't write the temp file");
    _tap = 0, _agg = 0, _io = nullptr, _tapping = false;
    if (@available(macOS 14.2, *)) {
        // A process tap: the web view's WebKit processes are found once they open audio (new since now), then tapped.
        for (const auto& p : audioProcesses()) _before.insert(p.pid);
        [self openPage];
        return;
    }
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

- (void)openPage {
    WKWebViewConfiguration* c = [WKWebViewConfiguration new];
    c.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeNone;  // plays without a click
    c.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;             // no cookies kept
    if (@available(macOS 14.0, *)) c.preferences.inactiveSchedulingPolicy = WKInactiveSchedulingPolicyNone;  // never suspended or throttled
    // A page plays only while it's visible (document.hidden false): a window on the screen that can't be seen
    // (fully transparent, clicks pass through, behind every other window), not one moved off the screens.
    const NSRect at = NSScreen.mainScreen ? NSScreen.mainScreen.frame : NSMakeRect(0, 0, 1280, 800);
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(at.origin.x, at.origin.y, 1280, 800) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    self.window.alphaValue = 0;
    self.window.opaque = NO;
    self.window.ignoresMouseEvents = YES;
    self.window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorTransient | NSWindowCollectionBehaviorIgnoresCycle;
    self.web = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 1280, 800) configuration:c];
    self.web.navigationDelegate = self;
    self.web.customUserAgent = @"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";
    self.window.contentView = self.web;
    [self.window orderBack:nil];
    say([NSString stringWithFormat:@"togeda-listen: opening %@ (%@), hidden", self.url.absoluteString, self.site]);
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
            "w.bind(SC.Widget.Events.READY, () => { w.getDuration((d) => window.__sc.d = d / 1000); w.getCurrentSound((x) => window.__sc.title = x ? x.title : ''); w.play(); });"
            "w.bind(SC.Widget.Events.PLAY, () => window.__sc.playing = true); w.bind(SC.Widget.Events.PAUSE, () => window.__sc.playing = false);"
            "w.bind(SC.Widget.Events.PLAY_PROGRESS, (e) => window.__sc.t = e.currentPosition / 1000);"
            "w.bind(SC.Widget.Events.FINISH, () => { window.__sc.ended = true; window.__sc.playing = false; w.pause(); });"
            "</script></body></html>", w.URL.absoluteString];
        [self.web loadHTMLString:html baseURL:[NSURL URLWithString:@"https://localhost/"]];
        return;
    }
    [self.web loadRequest:[NSURLRequest requestWithURL:self.url]];
}

// Every half second: the page's player in JavaScript (its video or audio element, an ad showing, Play and Skip
// pressed when they're there), whether to keep the sound, and when the song has ended.
- (void)poll {
    if (_done) return;
    ++_polls;
    NSString* js = @"(() => {"
        "const q = (s) => document.querySelector(s);"
        "const consent = [...document.querySelectorAll('button,a')].find((b) => /^(reject all|decline|decline optional cookies|only necessary|necessary only)$/i.test((b.innerText||'').trim()));"
        "if (consent && !window.__togedaConsent) { window.__togedaConsent = 1; consent.click(); }"
        "const ad = !!q('.ad-showing, .ytp-ad-player-overlay');"
        "const skip = q('.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern'); if (skip) skip.click();"
        "const m = [...document.querySelectorAll('video, audio')].find((x) => x.duration > 0) || null;"
        "if (m) { m.muted = false; m.volume = 1; if (m.paused && !m.ended && !window.__togedaPaused) m.play().catch(() => {}); }"
        "if (!m || m.paused) { const b = q('.playButton:not(.playing), .sc-button-play:not(.sc-button-pause), .playbutton:not(.playing), .ytp-large-play-button, .ytp-play-button[data-title-no-tooltip=\"Play\"]'); if (b && !window.__togedaClicked) { window.__togedaClicked = (window.__togedaClicked||0) + 1; b.click(); } }"
        "const sc = q('.playbackTimeline__duration span[aria-hidden]'), scNow = q('.playbackTimeline__timePassed span[aria-hidden]');"
        "const secs = (t) => t ? t.innerText.split(':').reduce((a, x) => a * 60 + Number(x), 0) : 0;"
        "const playing = m ? !m.paused && !m.ended : !!q('.playControl.playing, .sc-button-pause, .playButton.playing');"
        "if (window.__sc) { const x = window.__sc; return JSON.stringify({ ad: false, playing: x.playing, ended: x.ended, t: x.t, d: x.d, title: x.title }); }"
        "return JSON.stringify({ ad, playing, ended: m ? m.ended : false, t: m ? m.currentTime : secs(scNow), d: m && isFinite(m.duration) ? m.duration : secs(sc), title: document.title });"
        "})()";
    [self.web evaluateJavaScript:js completionHandler:^(id r, NSError* jsErr) {
        if (jsErr && std::getenv("TOGEDA_LISTEN_DEBUG")) say([NSString stringWithFormat:@"js: %@", jsErr]);
        if (![r isKindOfClass:NSString.class]) return;
        NSDictionary* j = [NSJSONSerialization JSONObjectWithData:[(NSString*)r dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
        if (!j) return;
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
        if (self->_played && self.title.length && [j[@"title"] length] && ![j[@"title"] isEqualToString:self.title] && double(self->_wav.frames) / self->_wav.rate >= 10) { [self finish:nil]; return; }
        if ([j[@"title"] length] && !self->_played) self.title = j[@"title"];
        if (!ad && d > 0) self->_songLength = d;
        if (@available(macOS 14.2, *)) if (!self->_tapping) [self tapOurs];
        // Kept while no ad shows and the page plays (or its sound comes: embed players keep their state to themselves).
        self->_keep = !ad && (playing || self->_tapping || self.stream);
        const double now = NSDate.timeIntervalSinceReferenceDate, heard = double(self->_wav.frames) / self->_wav.rate;
        if (self->_polls % 20 == 0)
            say([NSString stringWithFormat:@"togeda-listen: %@ %.0f of %.0f s heard%@", ad ? @"an ad is playing (not kept);" : playing ? @"playing," : @"waiting for the player;", heard, self->_songLength, d > 0 && !ad ? [NSString stringWithFormat:@" (page at %.0f s)", t] : @""]);
        // Done: the song ended, it reached its length or --max, or nothing played for --wait seconds.
        if ((ended && heard > 5) || (self->_songLength > 0 && heard >= self->_songLength - 0.5 && !ad) || heard >= self.maxSeconds) [self finish:nil];
        else if (heard < 1 && now - self->_started > self.waitSeconds) [self finish:@"the page didn't play (sign-in, region, or a player this doesn't know)"];
        else if (heard >= 10 && !ad && now - self->_lastSound > 5) [self finish:nil];  // 5 s of silence: the song is over
        else if (self->_played && !playing && !ad && heard >= 10 && ++self->_stopped >= 3) [self finish:nil];  // the player stopped at the song's end
        if (playing) self->_played = true, self->_stopped = 0;
    }];
}

// The new WebKit processes (ours) tapped as one stereo mix, muted while tapped, read through a private aggregate device.
- (void)tapOurs API_AVAILABLE(macos(14.2)) {
    NSMutableArray<NSNumber*>* ids = [NSMutableArray array];
    const pid_t me = NSProcessInfo.processInfo.processIdentifier;
    for (const auto& p : audioProcesses())
        if (p.pid == me || (!_before.count(p.pid) && p.bundle.rfind("com.apple.WebKit", 0) == 0)) [ids addObject:@(p.obj)];
    if (!ids.count) return;
    CATapDescription* d = [[CATapDescription alloc] initStereoMixdownOfProcesses:ids];
    d.name = @"Togeda listen";
    d.privateTap = YES;
    d.muteBehavior = CATapMutedWhenTapped;
    if (AudioHardwareCreateProcessTap(d, &_tap) != noErr) fail(@"no process tap (allow System Audio Recording for the app you run togeda from)");
    AudioStreamBasicDescription f{};
    AudioObjectPropertyAddress fa{kAudioTapPropertyFormat, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    UInt32 sz = sizeof(f);
    AudioObjectGetPropertyData(_tap, &fa, 0, nullptr, &sz, &f);
    _wav.rate = f.mSampleRate > 0 ? uint32_t(f.mSampleRate) : 48000;
    NSDictionary* agg = @{ @kAudioAggregateDeviceNameKey: @"Togeda listen", @kAudioAggregateDeviceUIDKey: NSUUID.UUID.UUIDString, @kAudioAggregateDeviceIsPrivateKey: @YES,
                           @kAudioAggregateDeviceTapAutoStartKey: @YES, @kAudioAggregateDeviceTapListKey: @[ @{ @kAudioSubTapUIDKey: d.UUID.UUIDString } ] };
    if (AudioHardwareCreateAggregateDevice((__bridge CFDictionaryRef)agg, &_agg) != noErr) fail(@"no aggregate device for the tap");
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
    say([NSString stringWithFormat:@"togeda-listen: taking the web view's own sound (%lu WebKit process%@, muted for everyone else), %u Hz", (unsigned long)ids.count, ids.count == 1 ? @"" : @"es", _wav.rate]);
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

- (void)finish:(NSString*)error {
    if (_done.exchange(true)) return;
    [self.stream stopCaptureWithCompletionHandler:^(NSError*) {}];
    if (@available(macOS 14.2, *)) if (_tapping) { AudioDeviceStop(_agg, _io); AudioDeviceDestroyIOProcID(_agg, _io); AudioHardwareDestroyAggregateDevice(_agg); AudioHardwareDestroyProcessTap(_tap); }
    [self.web stopLoading];
    _wav.close();
    if (error) fail(error);
    if (_wav.frames < (long long)_wav.rate * 5) fail(_tapping ? @"no sound came through: allow System Audio Recording for the app you run togeda from (System Settings › Privacy & Security), then try again" : @"under 5 seconds heard");
    NSString* t = [self.title stringByReplacingOccurrencesOfString:@" - YouTube" withString:@""] ?: self.url.absoluteString;
    std::printf("{\"title\":\"%s\",\"seconds\":%.1f,\"site\":\"%s\"}\n", esc(t).c_str(), double(_wav.frames) / _wav.rate, self.site.UTF8String);
    std::fflush(stdout);
    std::exit(0);
}
@end

int main(int argc, char** argv) {
    @autoreleasepool {
        if (argc < 4) return std::fprintf(stderr, "togeda-listen <url> --out <file.wav> [--max seconds] [--wait seconds]\n"), 1;
        if (@available(macOS 13.0, *)) {} else fail(@"listening to links needs macOS 13 or later (ScreenCaptureKit's audio)");
        Listener* l = [Listener new];
        l.url = [NSURL URLWithString:@(argv[1])];
        l.maxSeconds = 600, l.waitSeconds = 30;
        for (int i = 2; i + 1 < argc; i += 2) {
            const std::string a = argv[i];
            if (a == "--out") l.out = @(argv[i + 1]);
            else if (a == "--max") l.maxSeconds = std::atof(argv[i + 1]);
            else if (a == "--wait") l.waitSeconds = std::atof(argv[i + 1]);
        }
        if (!l.url.scheme || !l.out) fail(@"a link and --out please");
        NSApplication* app = NSApplication.sharedApplication;
        app.activationPolicy = NSApplicationActivationPolicyAccessory;  // no Dock icon, no menu bar
        dispatch_async(dispatch_get_main_queue(), ^{ [l start]; });
        [app run];
    }
    return 0;
}
