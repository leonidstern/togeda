// togeda-picture: a video for agents, with no window (Leo 2026-11-28, "do recs":
// video from the command line, to score to picture). The Mac's own
// AVFoundation reads it (no other library): its size, frame rate, length and
// start timecode; where it cuts, found by the same code as the Togeda app's
// Conform and cut marks (services/PictureRead.h scanPicture over
// services/ReadPicture.mm's frames: every frame shrunk to 32x18, its colours in 16
// bins a channel, a cut where they change a lot more than they had been, at
// least half a second apart); and a still at each cut for an agent to look at.
//
//   togeda-picture <video> [--frames <dir>] [--no-cuts] [--prints <file>] [--pin <s> <x> <y> <w> <h> <jpg>]…
//
// One JSON line: {"name","w","h","fps","dur","tc","cuts":[s…],"frames":[path…]}.
// --prints (Leo 2026-11-29, `togeda conform`): every frame's fingerprint as the
// app keeps it (services/PictureRead.h writePrints: 16x9 brightness, each the
// mean of a 2x2 block of the 32x18 picture), to <file>: per frame its second
// (float64, little-endian) and then the 144 bytes.
//
// A cut list's picture (Leo 2026-12-01, agent video; services/CutRender.h draws it from the plan `togeda cut` makes):
//   togeda-picture --cut <plan.json> --stills <s>=<jpg>… [--max-w <px>]   {"stills":[path…]}
//   togeda-picture --cut <plan.json> --sheet <jpg> --at <s,s…> [--labels <a|b…>] [--cols <n>]
//   togeda-picture --share <picture> <out.mp4> [--size WxH] [--fps n] [--burn] [--wav mix.wav]   To Share, timed: {"secs":…}
//   togeda-picture --video <file> --play <secs> [--from s] [--size WxH] [--window] [--still t out.jpg]  (a plain picture, live)
//   togeda-picture --cut <plan.json> --luma <s,s…>                          {"frame":[…],"shots":[…]}
//   togeda-picture --cut <plan.json> --render <mov> --cache <dir> --segments <json> [--codec h264|prores] [--audio <wav>]
//   togeda-picture --proxy <video> <mp4> [--width <px>]
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <ImageIO/ImageIO.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include "CutRender.h"
#include "ReadPictureMac.h"
#include "ShareVideoMac.h"

#include <nlohmann/json.hpp>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdlib>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>

namespace {

std::string esc(const std::string& s) {
    std::string o;
    for (char c : s) o += (c == '"' || c == '\\') ? std::string("\\") + c : std::string(1, c);
    return o;
}

// The start timecode: the timecode track's first frame number, in seconds at the video's rate; 0 without one.
double startTimecode(AVAsset* asset, double fps) {
    AVAssetTrack* tc = [asset tracksWithMediaType:AVMediaTypeTimecode].firstObject;
    if (!tc || fps <= 0) return 0;
    NSError* err = nil;
    AVAssetReader* r = [AVAssetReader assetReaderWithAsset:asset error:&err];
    AVAssetReaderTrackOutput* out = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:tc outputSettings:nil];
    if (!r || ![r canAddOutput:out]) return 0;
    [r addOutput:out];
    if (![r startReading]) return 0;
    CMSampleBufferRef sb = [out copyNextSampleBuffer];
    if (!sb) return 0;
    double secs = 0;
    CMBlockBufferRef bb = CMSampleBufferGetDataBuffer(sb);
    if (bb && CMBlockBufferGetDataLength(bb) >= 4) {
        uint32_t be = 0;
        CMBlockBufferCopyDataBytes(bb, 0, 4, &be);
        secs = double(CFSwapInt32BigToHost(be)) / std::round(fps);
    }
    CFRelease(sb);
    [r cancelReading];
    return secs;
}

// One image generator for a run of stills at most `maxPx` a side (a new one per still set the decoder up again each
// time); `after`: how far past the time asked the frame may be.
AVAssetImageGenerator* stillsOf(AVAsset* asset, double maxPx, CMTime after) {
    AVAssetImageGenerator* g = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
    g.appliesPreferredTrackTransform = YES;
    g.maximumSize = CGSizeMake(maxPx, maxPx);
    g.requestedTimeToleranceBefore = kCMTimeZero;
    g.requestedTimeToleranceAfter = after;
    return g;
}

// A still at `t` seconds, 640 px wide (stillsOf(asset, 640, a tenth of a second)), as a JPEG.
bool still(AVAssetImageGenerator* g, double t, NSString* path) {
    NSError* err = nil;
    CGImageRef img = [g copyCGImageAtTime:CMTimeMakeWithSeconds(t, 600) actualTime:nil error:&err];
    if (!img) return false;
    CGImageDestinationRef dst = CGImageDestinationCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path], (__bridge CFStringRef)UTTypeJPEG.identifier, 1, nil);
    bool ok = false;
    if (dst) {
        CGImageDestinationAddImage(dst, img, (__bridge CFDictionaryRef) @{(id)kCGImageDestinationLossyCompressionQuality : @0.8});
        ok = CGImageDestinationFinalize(dst);
        CFRelease(dst);
    }
    CGImageRelease(img);
    return ok;
}

// A still at `t` with a comment's pin drawn on it (Leo 2026-11-29, pins on the picture): a box, or a ring for a
// point, at x, y, w, h (parts of the picture, from the top left), so an agent sees the spot a comment means.
bool pinned(AVAssetImageGenerator* g, double t, double x, double y, double w, double h, NSString* path) {
    NSError* err = nil;
    CGImageRef img = [g copyCGImageAtTime:CMTimeMakeWithSeconds(t, 600) actualTime:nil error:&err];
    if (!img) return false;
    const size_t W = CGImageGetWidth(img), H = CGImageGetHeight(img);
    CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
    CGContextRef ctx = CGBitmapContextCreate(nullptr, W, H, 8, 0, cs, kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(cs);
    bool ok = false;
    if (ctx) {
        CGContextDrawImage(ctx, CGRectMake(0, 0, W, H), img);
        // Core Graphics counts from the bottom; the pin from the top.
        const double px = x * W, py = H - y * H, lw = std::max(2.0, W / 400.0);
        CGContextSetRGBStrokeColor(ctx, 0.04, 0.52, 1.0, 1.0);  // Togeda's accent
        CGContextSetLineWidth(ctx, lw);
        if (w > 0 || h > 0) CGContextStrokeRect(ctx, CGRectMake(px, py - h * H, std::max(1.0, w * W), std::max(1.0, h * H)));
        else {
            const double r = std::max(8.0, W / 60.0);
            CGContextStrokeEllipseInRect(ctx, CGRectMake(px - r, py - r, 2 * r, 2 * r));
            CGContextSetRGBStrokeColor(ctx, 1, 1, 1, 1);
            CGContextSetLineWidth(ctx, lw / 2);
            CGContextStrokeEllipseInRect(ctx, CGRectMake(px - r - lw, py - r - lw, 2 * (r + lw), 2 * (r + lw)));
        }
        CGImageRef out = CGBitmapContextCreateImage(ctx);
        CGImageDestinationRef dst = CGImageDestinationCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path], (__bridge CFStringRef)UTTypeJPEG.identifier, 1, nil);
        if (dst && out) {
            CGImageDestinationAddImage(dst, out, (__bridge CFDictionaryRef) @{(id)kCGImageDestinationLossyCompressionQuality : @0.85});
            ok = CGImageDestinationFinalize(dst);
        }
        if (dst) CFRelease(dst);
        if (out) CGImageRelease(out);
        CGContextRelease(ctx);
    }
    CGImageRelease(img);
    return ok;
}

std::vector<std::string> split(const std::string& s, char by) {
    std::vector<std::string> out;
    std::string cur;
    for (char c : s) {
        if (c == by) out.push_back(cur), cur.clear();
        else cur += c;
    }
    out.push_back(cur);
    return out;
}

std::string nums(const std::vector<double>& v) {
    std::string o;
    for (double x : v) o += (o.empty() ? "" : ",") + std::to_string(std::round(x * 1e4) / 1e4);
    return o;
}

int fail(const std::string& why) {
    std::printf("{\"error\":\"%s\"}\n", esc(why).c_str());
    return 2;
}

// --cut and --proxy: see the top of this file.
// --play: the live player (CutLive) as a native window plays it, timed. Runs the main run loop between frames as an
// app would. `secs` of playing at 60 frames a second from `from`, then stopped seeks to `seeks` places; prints the
// time each frame took, frames late and how long a stopped seek took to show. With `still` the paused frame at
// `stillAt` is saved as a JPEG (what the window shows there). With `window` it's shown on screen meanwhile.
int playMain(const std::string& planText, double secs, double from, int w, int h, bool window, const std::string& still, double stillAt,
             bool video) {
    bridge::CutLive live;
    if (const std::string err = video ? live.setVideo(planText) : live.setPlan(planText); !err.empty()) return fail(err);
    NSWindow* win = nil;
    CALayer* layer = nil;
    if (window) {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        win = [[NSWindow alloc] initWithContentRect:NSMakeRect(80, 80, w / 2.0, h / 2.0)
                                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                                            backing:NSBackingStoreBuffered defer:NO];
        win.title = @"Cut list (live)";
        win.contentView.wantsLayer = YES;
        layer = win.contentView.layer;
        layer.contentsGravity = kCAGravityResizeAspect;
        layer.backgroundColor = CGColorGetConstantColor(kCGColorBlack);
        [win makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];
    }
    const auto show = [&](void* px) {
        if (!px) return;
        if (layer) {
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            layer.contents = (__bridge id)CVPixelBufferGetIOSurface((CVPixelBufferRef)px);
            [CATransaction commit];
        }
        CVPixelBufferRelease((CVPixelBufferRef)px);
    };
    const auto spin = [](double s) { [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:s]]; };
    // Warm: the first frame builds the composition.
    double t0 = CACurrentMediaTime();
    show(live.frame(from, false, w, h));
    const double firstMs = (CACurrentMediaTime() - t0) * 1000;
    spin(0.3);
    std::vector<double> ms;
    const double start = CACurrentMediaTime();
    for (double now = 0; now < secs; now = CACurrentMediaTime() - start) {
        const double a = CACurrentMediaTime();
        show(live.frame(from + now, true, w, h));
        ms.push_back((CACurrentMediaTime() - a) * 1000);
        const double next = start + double(ms.size()) / 60.0;
        spin(std::max(0.0, next - CACurrentMediaTime()));
    }
    int late = 0, asked = 0;
    live.lateness(late, asked);
    // Stopped: a jump, then how long until the shots' frame there is decoded and drawn.
    std::vector<double> seekMs;
    for (double at : {from + 1.0, from + 3.5, from + 0.5, from + 2.25}) {
        const double a = CACurrentMediaTime();
        show(live.frame(at, false, w, h));
        for (int i = 0; i < 200; ++i) {
            spin(0.005);
            show(live.frame(at, false, w, h));
            if (live.shownAt(at)) break;
        }
        seekMs.push_back((CACurrentMediaTime() - a) * 1000);
    }
    if (!still.empty()) {
        for (int i = 0; i < 200 && !live.shownAt(stillAt); ++i) show(live.frame(stillAt, false, w, h)), spin(0.005);
        void* px = live.frame(stillAt, false, w, h);
        if (px) {
            CVPixelBufferRef b = (CVPixelBufferRef)px;
            CVPixelBufferLockBaseAddress(b, kCVPixelBufferLock_ReadOnly);
            CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
            CGContextRef g = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(b), CVPixelBufferGetWidth(b), CVPixelBufferGetHeight(b), 8,
                                                   CVPixelBufferGetBytesPerRow(b), cs,
                                                   CGBitmapInfo(kCGImageAlphaPremultipliedFirst) | kCGBitmapByteOrder32Little);
            CGImageRef img = g ? CGBitmapContextCreateImage(g) : nullptr;
            CGImageDestinationRef dst = CGImageDestinationCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:@(still.c_str())],
                                                                        (__bridge CFStringRef)UTTypeJPEG.identifier, 1, nil);
            if (dst && img) CGImageDestinationAddImage(dst, img, nil), CGImageDestinationFinalize(dst);
            if (dst) CFRelease(dst);
            if (img) CGImageRelease(img);
            if (g) CGContextRelease(g);
            CGColorSpaceRelease(cs);
            CVPixelBufferUnlockBaseAddress(b, kCVPixelBufferLock_ReadOnly);
            CVPixelBufferRelease(b);
        }
    }
    std::vector<double> sorted = ms;
    std::sort(sorted.begin(), sorted.end());
    const auto pct = [&](double q) { return sorted.empty() ? 0.0 : sorted[std::min(sorted.size() - 1, size_t(q * double(sorted.size())))]; };
    double sum = 0;
    for (double v : ms) sum += v;
    std::printf("{\"first\":%.1f,\"frames\":%zu,\"mean\":%.2f,\"p95\":%.2f,\"max\":%.2f,\"late\":%d,\"asked\":%d,\"seeks\":[%s]%s}\n", firstMs,
                ms.size(), ms.empty() ? 0.0 : sum / double(ms.size()), pct(0.95), sorted.empty() ? 0.0 : sorted.back(), late, asked,
                nums(seekMs).c_str(), still.empty() ? "" : (",\"still\":\"" + esc(still) + "\"").c_str());
    return 0;
}

int cutMain(int argc, char** argv) {
    const std::string first = argv[1];
    if (first == "--proxy") {
        if (argc < 4) return fail("--proxy <video> <mp4>");
        int width = 960;
        for (int i = 4; i + 1 < argc; ++i)
            if (std::string(argv[i]) == "--width") width = std::atoi(argv[++i]);
        const std::string err = bridge::makeProxy(argv[2], argv[3], width);
        if (!err.empty()) return fail(err);
        std::printf("{\"proxy\":\"%s\"}\n", esc(argv[3]).c_str());
        return 0;
    }
    if (argc < 3) return fail("--cut <plan.json>");
    // --video <file>: a plain picture file through the same live player (--play only).
    const bool video = std::string(argv[1]) == "--video";
    std::ifstream in(video ? "" : argv[2]);
    std::stringstream ss;
    ss << in.rdbuf();
    // A cut list's own .cut (the copy in a project's Picture folder) is made into the plan here, its files found next
    // to it (proxies first); --fonts <dir> with Inter-Medium.ttf for the titles' font.
    std::string planText = video ? std::string(argv[2]) : ss.str();
    const std::string arg2 = argv[2];
    if (arg2.size() > 4 && arg2.compare(arg2.size() - 4, 4, ".cut") == 0) {
        std::string fonts;
        for (int i = 3; i + 1 < argc; ++i)
            if (std::string(argv[i]) == "--fonts") fonts = argv[i + 1];
        NSString* dir = @(arg2.c_str()).stringByStandardizingPath.stringByDeletingLastPathComponent;
        if (const std::string err = bridge::cutListPlan(planText, dir.UTF8String, fonts, true, planText); !err.empty()) return fail(err);
    }
    bridge::CutPlan plan;
    if (!video)
        if (const std::string err = bridge::readCutPlan(planText, plan); !err.empty()) return fail(err);
    std::vector<std::pair<double, std::string>> stills;
    std::vector<double> at;
    std::vector<std::string> labels;
    std::string sheet, luma, render, cache, segsFile, codec = "h264", audio, still;
    int maxW = 960, cols = 4, playW = 1280, playH = 720;
    double playSecs = -1, playFrom = 0, stillAt = 0;
    bool window = false;
    for (int i = 3; i < argc; ++i) {
        const std::string a = argv[i];
        const bool more = i + 1 < argc;
        if (a == "--stills") {
            while (i + 1 < argc && argv[i + 1][0] != '-') {
                const std::string one = argv[++i];
                const size_t eq = one.find('=');
                if (eq != std::string::npos) stills.push_back({std::atof(one.substr(0, eq).c_str()), one.substr(eq + 1)});
            }
        } else if (a == "--max-w" && more) maxW = std::atoi(argv[++i]);
        else if (a == "--sheet" && more) sheet = argv[++i];
        else if (a == "--at" && more) for (const std::string& t : split(argv[++i], ',')) at.push_back(std::atof(t.c_str()));
        else if (a == "--labels" && more) labels = split(argv[++i], '|');
        else if (a == "--cols" && more) cols = std::max(1, std::atoi(argv[++i]));
        else if (a == "--luma" && more) luma = argv[++i];
        else if (a == "--render" && more) render = argv[++i];
        else if (a == "--cache" && more) cache = argv[++i];
        else if (a == "--segments" && more) segsFile = argv[++i];
        else if (a == "--codec" && more) codec = argv[++i];
        else if (a == "--audio" && more) audio = argv[++i];
        else if (a == "--play" && more) playSecs = std::atof(argv[++i]);
        else if (a == "--from" && more) playFrom = std::atof(argv[++i]);
        else if (a == "--size" && more) std::sscanf(argv[++i], "%dx%d", &playW, &playH);
        else if (a == "--window") window = true;
        else if (a == "--still" && i + 2 < argc) stillAt = std::atof(argv[++i]), still = argv[++i];
    }
    if (playSecs >= 0) return playMain(planText, playSecs, playFrom, playW, playH, window, still, stillAt, video);
    if (video) return fail("--video needs --play");
    if (!stills.empty()) {
        for (const auto& s : stills)
            [NSFileManager.defaultManager createDirectoryAtPath:@(s.second.c_str()).stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:nil];
        if (const std::string err = bridge::cutStills(plan, stills, maxW); !err.empty()) return fail(err);
        std::string list;
        for (const auto& s : stills) list += (list.empty() ? "\"" : ",\"") + esc(s.second) + "\"";
        std::printf("{\"stills\":[%s]}\n", list.c_str());
        return 0;
    }
    if (!sheet.empty()) {
        if (at.empty()) return fail("--sheet needs --at");
        if (const std::string err = bridge::cutSheet(plan, at, labels, cols, sheet); !err.empty()) return fail(err);
        std::printf("{\"sheet\":\"%s\"}\n", esc(sheet).c_str());
        return 0;
    }
    if (!luma.empty()) {
        std::vector<double> when, frame, shots;
        for (const std::string& t : split(luma, ',')) when.push_back(std::atof(t.c_str()));
        if (const std::string err = bridge::cutLuma(plan, when, frame, shots); !err.empty()) return fail(err);
        std::printf("{\"frame\":[%s],\"shots\":[%s]}\n", nums(frame).c_str(), nums(shots).c_str());
        return 0;
    }
    if (!render.empty()) {
        if (cache.empty() || segsFile.empty()) return fail("--render needs --cache and --segments");
        std::ifstream sf(segsFile);
        const nlohmann::json j = nlohmann::json::parse(sf, nullptr, false);
        if (!j.is_array() || j.empty()) return fail("the segments aren't a JSON list");
        std::vector<bridge::CutSegment> segs;
        for (const auto& e : j) {
            if (!e.is_object() || !e.contains("key")) return fail("a segment has no key");
            segs.push_back({e.value("from", 0.0), e.value("to", 0.0), e.value("key", std::string())});
        }
        int rendered = 0;
        [NSFileManager.defaultManager createDirectoryAtPath:@(cache.c_str()) withIntermediateDirectories:YES attributes:nil error:nil];
        if (const std::string err = bridge::cutRender(plan, segs, cache, render, codec, audio, rendered); !err.empty()) return fail(err);
        std::printf("{\"out\":\"%s\",\"segments\":%zu,\"rendered\":%d}\n", esc(render).c_str(), segs.size(), rendered);
        return 0;
    }
    return fail("--cut needs --stills, --sheet, --luma or --render");
}

}  // namespace

int main(int argc, char** argv) {
    @autoreleasepool {
        if (argc >= 4 && std::string(argv[1]) == "--share") {
            bridge::ShareVideoJob j;
            j.picture = argv[2], j.out = argv[3];
            for (int i = 4; i < argc; ++i) {
                const std::string a = argv[i];
                const bool more = i + 1 < argc;
                if (a == "--size" && more) std::sscanf(argv[++i], "%dx%d", &j.w, &j.h);
                else if (a == "--fps" && more) j.fps = std::atof(argv[++i]);
                else if (a == "--wav" && more) j.wav = argv[++i];
                else if (a == "--burn") j.burn = true;
            }
            std::atomic<bool> cancel{false};
            const double t0 = CACurrentMediaTime();
            const std::string err = bridge::macShareVideo(j, [](double) {}, cancel);
            if (!err.empty()) return fail(err);
            std::printf("{\"secs\":%.3f}\n", CACurrentMediaTime() - t0);
            return 0;
        }
        if (argc >= 2 && (std::string(argv[1]) == "--cut" || std::string(argv[1]) == "--video" || std::string(argv[1]) == "--proxy")) return cutMain(argc, argv);
        if (argc < 2) {
            std::fprintf(stderr, "usage: togeda-picture <video> [--frames <dir>] [--no-cuts] [--prints <file>] [--pin <s> <x> <y> <w> <h> <jpg>]...\n");
            return 1;
        }
        struct Pin { double t, x, y, w, h; NSString* path; };
        std::vector<Pin> pins;
        NSString* frames = nil;
        const char* printsTo = nullptr;
        bool cuts = true;
        for (int i = 2; i < argc; ++i) {
            const std::string a = argv[i];
            if (a == "--frames" && i + 1 < argc) frames = @(argv[++i]);
            else if (a == "--no-cuts") cuts = false;
            else if (a == "--prints" && i + 1 < argc) printsTo = argv[++i];
            else if (a == "--pin" && i + 6 < argc) {
                // --pin <seconds> <x> <y> <w> <h> <jpg>: only that still with its pin, no cuts (togeda comments --frames).
                Pin p{std::atof(argv[i + 1]), std::atof(argv[i + 2]), std::atof(argv[i + 3]), std::atof(argv[i + 4]), std::atof(argv[i + 5]), @(argv[i + 6])};
                pins.push_back(p);
                i += 6;
            }
        }
        NSURL* url = [NSURL fileURLWithPath:@(argv[1])];
        AVURLAsset* asset = [AVURLAsset URLAssetWithURL:url options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
        AVAssetTrack* video = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!video) {
            std::printf("{\"error\":\"no picture in it\"}\n");
            return 2;
        }
        if (!pins.empty()) {
            std::string made;
            AVAssetImageGenerator* gen = stillsOf(asset, 1280, kCMTimeZero);
            for (const Pin& p : pins) {
                [NSFileManager.defaultManager createDirectoryAtPath:p.path.stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:nil];
                if (pinned(gen, p.t, p.x, p.y, p.w, p.h, p.path)) made += (made.empty() ? "\"" : ",\"") + esc(p.path.UTF8String) + "\"";
            }
            std::printf("{\"pins\":[%s]}\n", made.c_str());
            return 0;
        }
        const CGSize size = CGSizeApplyAffineTransform(video.naturalSize, video.preferredTransform);
        const double fps = video.nominalFrameRate, dur = CMTimeGetSeconds(asset.duration), tc = startTimecode(asset, fps);
        if (printsTo) cuts = true;  // the prints come from the same pass over the frames
        bridge::PictureScan scan;
        if (cuts) {
            const std::atomic<bool> cancel{false};
            const std::string err = bridge::scanPicture(bridge::macPictureCells, argv[1], true, 0, 0, scan, [](double) {}, cancel);
            // Not one frame came out: the Mac can't decode every codec (VP9 often not). Part of one keeps what came out.
            if (!err.empty() && scan.at.empty()) {
                std::printf("{\"error\":\"this Mac can't decode its picture (%s): export it as H.264, HEVC or ProRes\"}\n",
                            esc([CMFormatDescriptionGetMediaSubType((__bridge CMFormatDescriptionRef)video.formatDescriptions.firstObject) == 'vp09' ? @"VP9" : @"its codec" UTF8String]).c_str());
                return 2;
            }
        }
        if (printsTo && !bridge::writePrints(scan, printsTo)) {
            std::printf("{\"error\":\"can't write %s\"}\n", esc(printsTo).c_str());
            return 2;
        }
        const std::vector<double>& at = scan.cuts;
        std::string list, shots;
        for (double t : at) list += (list.empty() ? "" : ",") + std::to_string(std::round(t * 1e6) / 1e6);
        if (frames) {
            [NSFileManager.defaultManager createDirectoryAtPath:frames withIntermediateDirectories:YES attributes:nil error:nil];
            // The opening frame, and one just after each cut: what each shot shows.
            std::vector<double> when = {0.04};
            for (double t : at) when.push_back(t + 0.1);
            AVAssetImageGenerator* gen = stillsOf(asset, 640, CMTimeMakeWithSeconds(0.1, 600));
            for (size_t i = 0; i < when.size(); ++i) {
              @autoreleasepool {
                NSString* p = [frames stringByAppendingPathComponent:[NSString stringWithFormat:@"shot-%02zu-%07.2fs.jpg", i, when[i]]];
                if (still(gen, std::min(when[i], std::max(0.0, dur - 0.05)), p)) shots += (shots.empty() ? "\"" : ",\"") + esc(p.UTF8String) + "\"";
              }
            }
        }
        std::printf("{\"name\":\"%s\",\"size\":%llu,\"w\":%d,\"h\":%d,\"fps\":%.3f,\"dur\":%.3f,\"tc\":%.3f,\"cuts\":[%s],\"frames\":[%s]}\n",
                    esc(url.lastPathComponent.UTF8String).c_str(),
                    (unsigned long long)[[NSFileManager.defaultManager attributesOfItemAtPath:url.path error:nil] fileSize], int(std::fabs(size.width)),
                    int(std::fabs(size.height)), fps, dur, tc, list.c_str(), shots.c_str());
    }
    return 0;
}
