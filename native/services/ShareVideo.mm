// To Share made in the app (services/ShareVideo.h) with AVFoundation: AVAssetReader decodes the picture (BGRA) and
// the mix (float), the GPU (Core Image on Metal, services/Gpu.h) scales each frame and lays the burn-in on it (Core
// Graphics on the CPU with TOGEDA_CUT_CPU=1, as before), AVAssetWriter encodes H.264 (the Mac's
// hardware encoder) and AAC at 256 kbps into an .mp4. The page's worker (web/src/arrange/video-worker.ts (deleted with the web editor) share)
// is the reference for what goes where: frame N of the file is frame first + N of the picture, at exact frame
// times; a frame the file skips repeats the one before; keyframes every two seconds; the burn-in white on a
// dark box at the bottom (or top), about 28 px of type at 1080 lines (medium).
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <CoreText/CoreText.h>

#include "Gpu.h"
#include "ShareVideoMac.h"

#include <algorithm>
#include <cmath>
#include <cstdio>

namespace bridge {

namespace {

NSString* ns(const std::string& s) { return [NSString stringWithUTF8String:s.c_str()]; }
// How long to wait before asking the encoder again whether it takes more: short, as a frame is a few milliseconds'
// work and a 2 ms wait each time the encoder was busy came to about a millisecond a frame.
const NSTimeInterval kEncoderWait = 0.0005;

// A frame's time in the file: n / fps exactly, on a 90 kHz clock.
CMTime frameTime(int64_t n, double fps) { return CMTimeMake(int64_t(std::llround(double(n) * 90000.0 / fps)), 90000); }

struct Burn {
    CTFontRef font = nullptr;
    double px = 28, boxW = 0, boxH = 0;
    ~Burn() {
        if (font) CFRelease(font);
    }
};

void drawText(CGContextRef g, const std::string& text, CTFontRef font, double cx, double cy) {
    NSDictionary* attrs = @{
        (id)kCTFontAttributeName : (__bridge id)font,
        (id)kCTForegroundColorAttributeName : (__bridge id)CGColorGetConstantColor(kCGColorWhite),
    };
    NSAttributedString* s = [[NSAttributedString alloc] initWithString:ns(text) attributes:attrs];
    CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)s);
    CGFloat ascent = 0, descent = 0;
    const double width = CTLineGetTypographicBounds(line, &ascent, &descent, nullptr);
    CGContextSetTextPosition(g, cx - width / 2, cy - (ascent - descent) / 2);
    CTLineDraw(line, g);
    CFRelease(line);
}

}  // namespace

std::string macShareVideo(const ShareVideoJob& j, const std::function<void(double)>& progress, const std::atomic<bool>& cancel) {
    @autoreleasepool {
        NSURL* outUrl = [NSURL fileURLWithPath:ns(j.out)];
        [NSFileManager.defaultManager removeItemAtURL:outUrl error:nil];
        const auto fail = [&](std::string why) {
            [NSFileManager.defaultManager removeItemAtURL:outUrl error:nil];
            return why;
        };
        AVURLAsset* picture = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:ns(j.picture)] options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
        AVAssetTrack* vtrack = [picture tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!vtrack) return fail("the picture has no video the Mac can read");
        // Share Copy (rec 19) has no sound: the song is the sound.
        const bool withAudio = !j.wav.empty();
        AVURLAsset* mix = withAudio ? [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:ns(j.wav)] options:nil] : nil;
        AVAssetTrack* atrack = withAudio ? [mix tracksWithMediaType:AVMediaTypeAudio].firstObject : nil;
        if (withAudio && !atrack) return fail("the mix can't be read");
        // Every frame (count 0): as many as the picture has, as far as its length says.
        const int64_t count = j.count > 0 ? j.count : INT64_MAX;
        const double expected = j.count > 0 ? double(j.count) : std::max(1.0, std::ceil(CMTimeGetSeconds(picture.duration) * j.fps));

        NSError* e = nil;
        // The picture from a little before the stretch (the decoder starts at the keyframe before anyway).
        AVAssetReader* vread = [AVAssetReader assetReaderWithAsset:picture error:&e];
        if (!vread) return fail("can't read the picture");
        const CMTime from = CMTimeSubtract(CMTimeMakeWithSeconds(double(j.first) / j.fps, 600000), CMTimeMakeWithSeconds(1.0 / j.fps, 600000));
        vread.timeRange = CMTimeRangeMake(CMTimeMaximum(kCMTimeZero, from), kCMTimePositiveInfinity);
        // On the GPU (not with TOGEDA_CUT_CPU=1): the newest decoded frame, scaled into each slot, the burn-in drawn
        // small and laid on it.
        const bool gpu = !gpuOff();
        // Nothing burned in: the frames go to the encoder as they are decoded (slot), so they are asked for in 4:2:0,
        // what the decoder makes and the encoder takes. As BGRA each frame was converted twice, to RGB after the
        // decoder and back before the encoder. A picture bigger or smaller than the file is scaled by the writer
        // (the scaling mode below), not in Core Image into BGRA and back.
        const CGSize natural = vtrack.naturalSize;
        const bool direct = gpu && !j.burn;
        const bool sameSize = int(std::lround(natural.width)) == j.w && int(std::lround(natural.height)) == j.h;
        AVAssetReaderTrackOutput* vout = [AVAssetReaderTrackOutput
            assetReaderTrackOutputWithTrack:vtrack
                             outputSettings:@{(id)kCVPixelBufferPixelFormatTypeKey :
                                                  @(direct ? kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange : kCVPixelFormatType_32BGRA),
                                              (id)kCVPixelBufferIOSurfacePropertiesKey : @{}, (id)kCVPixelBufferMetalCompatibilityKey : @YES}];
        vout.alwaysCopiesSampleData = NO;
        [vread addOutput:vout];
        AVAssetReader* aread = withAudio ? [AVAssetReader assetReaderWithAsset:mix error:&e] : nil;
        if (withAudio && !aread) return fail("can't read the mix");
        const double rate = 48000;
        AVAssetReaderTrackOutput* aout = nil;
        if (withAudio) {
            aout = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:atrack outputSettings:@{
                AVFormatIDKey : @(kAudioFormatLinearPCM), AVLinearPCMIsFloatKey : @YES, AVLinearPCMBitDepthKey : @32,
                AVLinearPCMIsNonInterleaved : @NO, AVLinearPCMIsBigEndianKey : @NO, AVSampleRateKey : @(rate), AVNumberOfChannelsKey : @2,
            }];
            aout.alwaysCopiesSampleData = NO;  // appended as read, never changed
            [aread addOutput:aout];
        }

        AVAssetWriter* writer = [AVAssetWriter assetWriterWithURL:outUrl fileType:AVFileTypeMPEG4 error:&e];
        if (!writer) return fail("can't write the video");
        NSMutableDictionary* vsettings = [@{
            AVVideoCodecKey : AVVideoCodecTypeH264,
            AVVideoWidthKey : @(j.w),
            AVVideoHeightKey : @(j.h),
            AVVideoCompressionPropertiesKey : @{
                AVVideoAverageBitRateKey : @(j.bitrate),
                AVVideoMaxKeyFrameIntervalKey : @(std::max(1L, std::lround(j.fps * j.keySecs))),
                AVVideoProfileLevelKey : AVVideoProfileLevelH264HighAutoLevel,
                AVVideoExpectedSourceFrameRateKey : @(j.fps),
            },
        } mutableCopy];
        // Decoded frames of another size go in as they are and the writer scales them to the file's size. Plain
        // Resize, not ResizeAspect: the GPU path stretched the picture to the file's exact sides, and so does this.
        if (direct && !sameSize) vsettings[AVVideoScalingModeKey] = AVVideoScalingModeResize;
        AVAssetWriterInput* vin = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:vsettings];
        vin.expectsMediaDataInRealTime = NO;
        AVAssetWriterInputPixelBufferAdaptor* adaptor = [AVAssetWriterInputPixelBufferAdaptor
            assetWriterInputPixelBufferAdaptorWithAssetWriterInput:vin
                                       sourcePixelBufferAttributes:@{
                                           (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
                                           (id)kCVPixelBufferWidthKey : @(j.w),
                                           (id)kCVPixelBufferHeightKey : @(j.h),
                                           (id)kCVPixelBufferIOSurfacePropertiesKey : @{},
                                           (id)kCVPixelBufferMetalCompatibilityKey : @YES,
                                       }];
        AudioChannelLayout stereo{};
        stereo.mChannelLayoutTag = kAudioChannelLayoutTag_Stereo;
        AVAssetWriterInput* ain = withAudio ? [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio outputSettings:@{
            AVFormatIDKey : @(kAudioFormatMPEG4AAC), AVSampleRateKey : @(rate), AVNumberOfChannelsKey : @2, AVEncoderBitRateKey : @256000,
            AVChannelLayoutKey : [NSData dataWithBytes:&stereo length:sizeof stereo],
        }] : nil;
        ain.expectsMediaDataInRealTime = NO;
        if (![writer canAddInput:vin] || (ain && ![writer canAddInput:ain])) return fail("the Mac can't make H.264 and AAC at this size");
        [writer addInput:vin];
        if (ain) [writer addInput:ain];
        // Fast start: the index first, so a copy streams from the start (the page's muxer does the same).
        writer.shouldOptimizeForNetworkUse = YES;
        if (![vread startReading] || (aread && ![aread startReading])) return fail("can't read the picture or the mix");
        if (![writer startWriting]) return fail("can't write the video");
        [writer startSessionAtSourceTime:kCMTimeZero];

        // Frames go into a picture of the file's size (the one before stays for a frame the file skips), then
        // the burn-in on a copy of it.
        const size_t w = size_t(j.w), h = size_t(j.h);
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        const CGBitmapInfo bgra = CGBitmapInfo(kCGImageAlphaPremultipliedFirst) | kCGBitmapByteOrder32Little;
        CGContextRef pic = CGBitmapContextCreate(nullptr, w, h, 8, 0, space, bgra);
        CGContextSetInterpolationQuality(pic, kCGInterpolationHigh);
        Burn burn;
        if (j.burn) {
            const double share[] = {0.019, 0.026, 0.036};
            burn.px = std::max(12.0, std::round(double(h) * share[std::clamp(j.size, 0, 2)]));
            burn.font = (__bridge_retained CTFontRef)[NSFont monospacedSystemFontOfSize:burn.px weight:NSFontWeightMedium];
            NSAttributedString* probe = [[NSAttributedString alloc] initWithString:@"00:00:00:00"
                                                                        attributes:@{(id)kCTFontAttributeName : (__bridge id)burn.font}];
            CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)probe);
            burn.boxW = std::ceil(CTLineGetTypographicBounds(line, nullptr, nullptr, nullptr) + burn.px);
            CFRelease(line);
            burn.boxH = std::round(burn.px * 1.5);
        }
        CVPixelBufferRef now = nullptr;
        const auto cleanup = [&] {
            CGContextRelease(pic);
            CGColorSpaceRelease(space);
            if (now) CVPixelBufferRelease(now);
        };
        const auto gpuSlot = [&](CVPixelBufferRef px, int64_t at) {
            @autoreleasepool {
                CIImage* im = [CIImage imageWithCVPixelBuffer:now options:@{kCIImageColorSpace : (__bridge id)space}];
                const CGRect e = im.extent;
                if (e.size.width != double(w) || e.size.height != double(h))
                    im = [im imageByApplyingTransform:CGAffineTransformMakeScale(double(w) / e.size.width, double(h) / e.size.height)
                                 highQualityDownsample:YES];
                im = [im imageByCroppingToRect:CGRectMake(0, 0, w, h)];
                if (j.burn) {
                    const double x = std::round((double(w) - burn.boxW) / 2), margin = std::round(burn.px * 0.8);
                    const double y = j.top ? double(h) - margin - burn.boxH : margin;
                    const size_t bw = size_t(burn.boxW), bh = size_t(burn.boxH);
                    CGContextRef b = CGBitmapContextCreate(nullptr, bw, bh, 8, 0, space, bgra);
                    CGContextSetRGBFillColor(b, 0, 0, 0, 0.75);
                    CGContextFillRect(b, CGRectMake(0, 0, bw, bh));
                    drawText(b, timecode(j.tcStart + at, j.fps, j.df), burn.font, double(bw) / 2, double(bh) / 2);
                    CGImageRef bi = CGBitmapContextCreateImage(b);
                    CGContextRelease(b);
                    if (bi) {
                        CIImage* box = [[CIImage imageWithCGImage:bi] imageByApplyingTransform:CGAffineTransformMakeTranslation(x, y)];
                        CGImageRelease(bi);
                        im = [box imageByApplyingFilter:@"CISourceOverCompositing" withInputParameters:@{kCIInputBackgroundImageKey : im}];
                    }
                }
                gpuRender(px, im, double(w), double(h));
            }
        };

        int64_t made = 0;
        bool have = false, audioDone = !withAudio;
        std::string failed;
        // One slot of the file: the picture now, the burn-in on it, at frame `at`'s time.
        const auto slot = [&](int64_t at) -> bool {
            while (!vin.readyForMoreMediaData) {
                if (cancel.load()) return false;
                // The audio input may be what the writer waits on: feed it meanwhile.
                if (!audioDone && ain.readyForMoreMediaData) {
                    CMSampleBufferRef a = [aout copyNextSampleBuffer];
                    if (a) {
                        const BOOL ok = [ain appendSampleBuffer:a];
                        CFRelease(a);
                        if (!ok) {
                            failed = "the AAC encoder stopped";
                            return false;
                        }
                        continue;
                    }
                    if (aread.status == AVAssetReaderStatusFailed) {
                        failed = "can't read the mix";
                        return false;
                    }
                    // The mix ended: say so, or the writer keeps waiting for it to interleave.
                    audioDone = true;
                    [ain markAsFinished];
                }
                [NSThread sleepForTimeInterval:kEncoderWait];
            }
            CVPixelBufferRef px = nullptr;
            // Nothing is burned in: the decoded frame goes to the encoder as it is, no pass through the GPU and no
            // copy (of another size than the file, the writer scales it).
            const bool asIs = direct && now;
            if (asIs) {
                px = CVPixelBufferRetain(now);
            } else if (CVPixelBufferPoolCreatePixelBuffer(nullptr, adaptor.pixelBufferPool, &px) != kCVReturnSuccess || !px) {
                failed = "the Mac ran out of video memory";
                return false;
            }
            if (asIs) {
                // Nothing to draw.
            } else if (gpu) {
                gpuSlot(px, at);
            } else {
            CVPixelBufferLockBaseAddress(px, 0);
            CGContextRef g = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(px), w, h, 8, CVPixelBufferGetBytesPerRow(px), space, bgra);
            CGImageRef img = CGBitmapContextCreateImage(pic);
            CGContextDrawImage(g, CGRectMake(0, 0, w, h), img);
            CGImageRelease(img);
            if (j.burn) {
                const double x = std::round((double(w) - burn.boxW) / 2), margin = std::round(burn.px * 0.8);
                // Core Graphics counts from the bottom.
                const double y = j.top ? double(h) - margin - burn.boxH : margin;
                CGContextSetRGBFillColor(g, 0, 0, 0, 0.75);
                CGContextFillRect(g, CGRectMake(x, y, burn.boxW, burn.boxH));
                drawText(g, timecode(j.tcStart + at, j.fps, j.df), burn.font, double(w) / 2, y + burn.boxH / 2);
            }
            CGContextRelease(g);
            CVPixelBufferUnlockBaseAddress(px, 0);
            }
            const BOOL ok = [adaptor appendPixelBuffer:px withPresentationTime:frameTime(at, j.fps)];
            CVPixelBufferRelease(px);
            if (!ok) failed = "the video encoder stopped";
            return ok;
        };
        double lastTold = 0;
        int64_t shownUntil = 0;  // the slot after the last frame read stops showing
        while (made < count && failed.empty()) {
            @autoreleasepool {  // per frame: a long picture's temporary objects go as it runs, not at its end
            if (cancel.load()) break;
            CMSampleBufferRef s = [vout copyNextSampleBuffer];
            if (!s) {
                if (vread.status == AVAssetReaderStatusFailed) failed = "can't read the picture";
                // The last frame shows for its own length: fill its slots.
                else if (have)
                    while (made < std::min(shownUntil, count) && slot(made)) ++made;
                break;
            }
            const double t = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(s));
            const int64_t n = int64_t(std::llround(t * j.fps)) - j.first;  // this frame's place in the stretch
            const CMTime dur = CMSampleBufferGetDuration(s);
            const double len = CMTIME_IS_NUMERIC(dur) ? CMTimeGetSeconds(dur) : 1.0 / j.fps;
            shownUntil = std::max(shownUntil, int64_t(std::llround((t + len) * j.fps)) - j.first);
            CVImageBufferRef image = CMSampleBufferGetImageBuffer(s);
            // Before the stretch: skipped. A frame whose slot is already made still becomes the picture the next
            // slots show (a variable rate: two frames rounding to one slot), so it is drawn but not written.
            const bool late = n < made && made > 0;
            if ((n < made && !late) || !image) {
                CFRelease(s);
                continue;
            }
            if (have && !late)
                while (made < n && made < count && slot(made)) ++made;
            // This frame, scaled into the picture (on the GPU: kept, scaled as each slot is made).
            if (gpu) {
                if (now) CVPixelBufferRelease(now);
                now = CVPixelBufferRetain(image);
            } else {
            CVPixelBufferLockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
            CGContextRef src = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(image), CVPixelBufferGetWidth(image), CVPixelBufferGetHeight(image), 8,
                                                     CVPixelBufferGetBytesPerRow(image), space, bgra);
            CGImageRef img = src ? CGBitmapContextCreateImage(src) : nullptr;
            if (img) CGContextDrawImage(pic, CGRectMake(0, 0, w, h), img);
            CGImageRelease(img);
            CGContextRelease(src);
            CVPixelBufferUnlockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
            }
            CFRelease(s);
            have = true;
            if (late) continue;
            while (made <= n && made < count && slot(made)) ++made;  // its own slot (the first also fills any before it)
            const double p = double(made) / expected;
            if (p - lastTold > 0.01) progress(std::min(0.99, lastTold = p));
            }
        }
        if (cancel.load()) failed = "cancelled";
        else if (failed.empty() && j.count > 0 && made < j.count)
            failed = "the picture ended after " + std::to_string(made) + " of " + std::to_string(j.count) + " frames";
        [vread cancelReading];
        [vin markAsFinished];
        // The rest of the mix.
        while (failed.empty() && !audioDone) {
            @autoreleasepool {
            if (cancel.load()) {
                failed = "cancelled";
                break;
            }
            if (!ain.readyForMoreMediaData) {
                [NSThread sleepForTimeInterval:kEncoderWait];
                continue;
            }
            CMSampleBufferRef a = [aout copyNextSampleBuffer];
            if (!a) {
                if (aread.status == AVAssetReaderStatusFailed) {
                    failed = "can't read the mix";
                    break;
                }
                audioDone = true;
                [ain markAsFinished];
                break;
            }
            const BOOL ok = [ain appendSampleBuffer:a];
            CFRelease(a);
            if (!ok) failed = "the AAC encoder stopped";
            }
        }
        if (aread) [aread cancelReading];
        cleanup();
        if (!failed.empty()) {
            [writer cancelWriting];
            return fail(failed);
        }
        dispatch_semaphore_t finished = dispatch_semaphore_create(0);
        [writer finishWritingWithCompletionHandler:^{
          dispatch_semaphore_signal(finished);
        }];
        dispatch_semaphore_wait(finished, DISPATCH_TIME_FOREVER);
        if (writer.status != AVAssetWriterStatusCompleted) {
            NSLog(@"To Share: %@", writer.error);
            return fail("the video couldn't be finished");
        }
        progress(1.0);
        return "";
    }
}

}  // namespace bridge
