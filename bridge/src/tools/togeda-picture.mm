// togeda-picture: a video for agents, with no window (Leo 2026-11-28, "do recs":
// video from the command line, to score to picture). The Mac's own
// AVFoundation reads it (no other library): its size, frame rate, length and
// start timecode; where it cuts, found as the Togeda window finds them
// (arrange/video-worker.ts cuts: every frame shrunk to 32x18, its colours in
// 16 bins a channel, a cut where they change a lot more than they had been,
// at least half a second apart); and a still at each cut for an agent to look at.
//
//   togeda-picture <video> [--frames <dir>] [--no-cuts] [--prints <file>] [--pin <s> <x> <y> <w> <h> <jpg>]…
//
// One JSON line: {"name","w","h","fps","dur","tc","cuts":[s…],"frames":[path…]}.
// --prints (Leo 2026-11-29, `togeda conform`): every frame's fingerprint as the
// window keeps it (arrange/video-worker.ts printer: 16x9 brightness, each the
// mean of a 2x2 block of the 32x18 picture), to <file>: per frame its second
// (float64, little-endian) and then the 144 bytes.
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <ImageIO/ImageIO.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstdint>
#include <cstdio>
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

// Cuts, as the window's cuts(): a 16-bin-a-channel colour histogram of each frame at 32x18.
bool gDecoded = false;  // a frame came out (the Mac can't decode every codec: VP9 often not)
std::vector<double> findCuts(AVAsset* asset, AVAssetTrack* video, FILE* prints) {
    std::vector<double> found;
    NSError* err = nil;
    AVAssetReader* r = [AVAssetReader assetReaderWithAsset:asset error:&err];
    NSDictionary* settings = @{(id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA)};
    AVAssetReaderTrackOutput* out = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:video outputSettings:settings];
    out.alwaysCopiesSampleData = NO;
    if (!r || ![r canAddOutput:out]) return found;
    [r addOutput:out];
    if (![r startReading]) return found;
    constexpr int W = 32, H = 18, BINS = 16;
    std::vector<float> prev, hist(BINS * 3);
    std::vector<double> recent;
    double lastCut = -1e9;
    while (CMSampleBufferRef sb = [out copyNextSampleBuffer]) {
        const double t = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sb));
        CVImageBufferRef img = CMSampleBufferGetImageBuffer(sb);
        if (img) {
            gDecoded = true;
            CVPixelBufferLockBaseAddress(img, kCVPixelBufferLock_ReadOnly);
            const auto* base = static_cast<const uint8_t*>(CVPixelBufferGetBaseAddress(img));
            const size_t bw = CVPixelBufferGetWidth(img), bh = CVPixelBufferGetHeight(img), row = CVPixelBufferGetBytesPerRow(img);
            std::fill(hist.begin(), hist.end(), 0.0f);
            float luma[W * H];
            // Each of the 32x18 cells: the average of its pixels (a few samples a cell, evenly spread).
            for (int y = 0; y < H; ++y)
                for (int x = 0; x < W; ++x) {
                    double s[3] = {};
                    int n = 0;
                    for (int sy = 0; sy < 4; ++sy)
                        for (int sx = 0; sx < 4; ++sx) {
                            const size_t px = std::min(bw - 1, size_t((x + (sx + 0.5) / 4) * double(bw) / W));
                            const size_t py = std::min(bh - 1, size_t((y + (sy + 0.5) / 4) * double(bh) / H));
                            const uint8_t* p = base + py * row + px * 4;  // BGRA
                            s[0] += p[2], s[1] += p[1], s[2] += p[0], ++n;
                        }
                    for (int c = 0; c < 3; ++c) hist[size_t(c * BINS + (int(s[c] / n) >> 4))] += 1;
                    luma[y * W + x] = float((s[0] * 0.299 + s[1] * 0.587 + s[2] * 0.114) / n);
                }
            if (prints) {
                uint8_t fp[(W / 2) * (H / 2)];
                for (int y = 0; y < H / 2; ++y)
                    for (int x = 0; x < W / 2; ++x) {
                        const float* q = luma + (y * 2) * W + x * 2;
                        fp[y * (W / 2) + x] = uint8_t(std::lround((q[0] + q[1] + q[W] + q[W + 1]) / 4));
                    }
                std::fwrite(&t, sizeof t, 1, prints);
                std::fwrite(fp, 1, sizeof fp, prints);
            }
            CVPixelBufferUnlockBaseAddress(img, kCVPixelBufferLock_ReadOnly);
            if (!prev.empty()) {
                double d = 0;
                for (size_t i = 0; i < hist.size(); ++i) d += std::fabs(hist[i] - prev[i]);
                d /= 2.0 * 3 * W * H;  // 0: same colours, 1: none in common
                double usual = 0;
                for (double v : recent) usual += v;
                usual = recent.empty() ? 0 : usual / double(recent.size());
                if (d > 0.3 && d > 3 * usual + 0.05 && t - lastCut >= 0.5) found.push_back(t), lastCut = t;
                recent.push_back(d);
                if (recent.size() > 8) recent.erase(recent.begin());
            }
            prev = hist;
        }
        CFRelease(sb);
    }
    return found;
}

// A still at `t` seconds, 640 px wide, as a JPEG.
bool still(AVAsset* asset, double t, NSString* path) {
    AVAssetImageGenerator* g = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
    g.appliesPreferredTrackTransform = YES;
    g.maximumSize = CGSizeMake(640, 640);
    g.requestedTimeToleranceBefore = kCMTimeZero;
    g.requestedTimeToleranceAfter = CMTimeMakeWithSeconds(0.1, 600);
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
bool pinned(AVAsset* asset, double t, double x, double y, double w, double h, NSString* path) {
    AVAssetImageGenerator* g = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
    g.appliesPreferredTrackTransform = YES;
    g.maximumSize = CGSizeMake(1280, 1280);
    g.requestedTimeToleranceBefore = kCMTimeZero;
    g.requestedTimeToleranceAfter = kCMTimeZero;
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

}  // namespace

int main(int argc, char** argv) {
    @autoreleasepool {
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
            for (const Pin& p : pins) {
                [NSFileManager.defaultManager createDirectoryAtPath:p.path.stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:nil];
                if (pinned(asset, p.t, p.x, p.y, p.w, p.h, p.path)) made += (made.empty() ? "\"" : ",\"") + esc(p.path.UTF8String) + "\"";
            }
            std::printf("{\"pins\":[%s]}\n", made.c_str());
            return 0;
        }
        const CGSize size = CGSizeApplyAffineTransform(video.naturalSize, video.preferredTransform);
        const double fps = video.nominalFrameRate, dur = CMTimeGetSeconds(asset.duration), tc = startTimecode(asset, fps);
        FILE* prints = printsTo ? std::fopen(printsTo, "wb") : nullptr;
        if (printsTo && !prints) {
            std::printf("{\"error\":\"can't write %s\"}\n", esc(printsTo).c_str());
            return 2;
        }
        if (prints) cuts = true;  // the prints come from the same pass over the frames
        std::vector<double> at = cuts ? findCuts(asset, video, prints) : std::vector<double>{};
        if (prints) std::fclose(prints);
        std::string list, shots;
        for (double t : at) list += (list.empty() ? "" : ",") + std::to_string(std::round(t * 1e6) / 1e6);
        if (frames) {
            [NSFileManager.defaultManager createDirectoryAtPath:frames withIntermediateDirectories:YES attributes:nil error:nil];
            // The opening frame, and one just after each cut: what each shot shows.
            std::vector<double> when = {0.04};
            for (double t : at) when.push_back(t + 0.1);
            for (size_t i = 0; i < when.size(); ++i) {
                NSString* p = [frames stringByAppendingPathComponent:[NSString stringWithFormat:@"shot-%02zu-%07.2fs.jpg", i, when[i]]];
                if (still(asset, std::min(when[i], std::max(0.0, dur - 0.05)), p)) shots += (shots.empty() ? "\"" : ",\"") + esc(p.UTF8String) + "\"";
            }
        }
        if (cuts && !gDecoded) {
            std::printf("{\"error\":\"this Mac can't decode its picture (%s): export it as H.264, HEVC or ProRes\"}\n",
                        esc([CMFormatDescriptionGetMediaSubType((__bridge CMFormatDescriptionRef)video.formatDescriptions.firstObject) == 'vp09' ? @"VP9" : @"its codec" UTF8String]).c_str());
            return 2;
        }
        std::printf("{\"name\":\"%s\",\"size\":%llu,\"w\":%d,\"h\":%d,\"fps\":%.3f,\"dur\":%.3f,\"tc\":%.3f,\"cuts\":[%s],\"frames\":[%s]}\n",
                    esc(url.lastPathComponent.UTF8String).c_str(),
                    (unsigned long long)[[NSFileManager.defaultManager attributesOfItemAtPath:url.path error:nil] fileSize], int(std::fabs(size.width)),
                    int(std::fabs(size.height)), fps, dur, tc, list.c_str(), shots.c_str());
    }
    return 0;
}
