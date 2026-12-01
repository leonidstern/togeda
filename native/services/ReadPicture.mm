// The picture's cut marks, fingerprints and guide track read in the app (services/PictureRead.h, rec 6) with
// AVFoundation: AVAssetReader decodes the frames (BGRA, asked at 256×144 so the decoder scales; any size it
// gives is fine) and the first sound track (float, at its own rate and channels), at their play times (the
// movie's edits applied). The cells are 32×18 means of each frame; togeda-picture (tools/togeda-picture.mm) reads
// its cuts and fingerprints through this too.
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>

#include "ReadPictureMac.h"

#include <algorithm>
#include <cmath>
#include <vector>

namespace bridge {

namespace {
NSString* ns(const std::string& s) { return [NSString stringWithUTF8String:s.c_str()]; }
AVURLAsset* assetAt(const std::string& movie) {
    return [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:ns(movie)] options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
}
}  // namespace

std::string macPictureCells(const std::string& movie, double from, double to, const std::function<void(double t, const uint8_t* rgb)>& frame,
                            const std::function<void(double)>& progress, const std::atomic<bool>& cancel) {
    @autoreleasepool {
        AVURLAsset* asset = assetAt(movie);
        AVAssetTrack* video = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!video) return "the picture has no video the Mac can read";
        NSError* e = nil;
        AVAssetReader* r = [AVAssetReader assetReaderWithAsset:asset error:&e];
        if (!r) return "can't read the picture";
        const double dur = CMTimeGetSeconds(asset.duration);
        const double end = to > 0 ? std::min(to, dur > 0 ? dur : to) : dur;
        if (from > 0 || to > 0) {  // from a little before, so the frame playing at `from` comes out too
            const CMTime start = CMTimeMakeWithSeconds(std::max(0.0, from - 0.5), 600000);
            r.timeRange = to > 0 ? CMTimeRangeFromTimeToTime(start, CMTimeMakeWithSeconds(to + 0.5, 600000)) : CMTimeRangeMake(start, kCMTimePositiveInfinity);
        }
        AVAssetReaderTrackOutput* out = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:video outputSettings:@{
            (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
            (id)kCVPixelBufferWidthKey : @(kCellsW * 8),
            (id)kCVPixelBufferHeightKey : @(kCellsH * 8),
        }];
        out.alwaysCopiesSampleData = NO;
        if (![r canAddOutput:out]) return "the Mac can't decode this picture";
        [r addOutput:out];
        if (![r startReading]) return "the Mac can't decode this picture";
        uint8_t rgb[kCellsW * kCellsH * 3];
        bool any = false;
        while (!cancel.load()) {
            @autoreleasepool {  // per frame: a film's temporary objects go as it is read, not at its end
            CMSampleBufferRef sb = [out copyNextSampleBuffer];
            if (!sb) break;
            const double t = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sb));
            CVImageBufferRef img = CMSampleBufferGetImageBuffer(sb);
            if (img && std::isfinite(t) && t >= from - 1e-6 && !(to > 0 && t >= to)) {
                CVPixelBufferLockBaseAddress(img, kCVPixelBufferLock_ReadOnly);
                const auto* base = static_cast<const uint8_t*>(CVPixelBufferGetBaseAddress(img));
                const size_t bw = CVPixelBufferGetWidth(img), bh = CVPixelBufferGetHeight(img), row = CVPixelBufferGetBytesPerRow(img);
                // Each cell: the mean of its pixels, or of an even 8×8 spread of them in a bigger frame.
                for (int y = 0; y < kCellsH; ++y)
                    for (int x = 0; x < kCellsW; ++x) {
                        const size_t x0 = size_t(x) * bw / kCellsW, x1 = std::max(x0 + 1, size_t(x + 1) * bw / kCellsW);
                        const size_t y0 = size_t(y) * bh / kCellsH, y1 = std::max(y0 + 1, size_t(y + 1) * bh / kCellsH);
                        const size_t nx = std::min<size_t>(8, x1 - x0), ny = std::min<size_t>(8, y1 - y0);
                        double s[3] = {};
                        for (size_t sy = 0; sy < ny; ++sy)
                            for (size_t sx = 0; sx < nx; ++sx) {
                                const size_t px = std::min(bw - 1, x0 + (2 * sx + 1) * (x1 - x0) / (2 * nx));
                                const size_t py = std::min(bh - 1, y0 + (2 * sy + 1) * (y1 - y0) / (2 * ny));
                                const uint8_t* p = base + py * row + px * 4;  // BGRA
                                s[0] += p[2], s[1] += p[1], s[2] += p[0];
                            }
                        uint8_t* c = rgb + (y * kCellsW + x) * 3;
                        for (int k = 0; k < 3; ++k) c[k] = uint8_t(std::lround(s[k] / double(nx * ny)));
                    }
                CVPixelBufferUnlockBaseAddress(img, kCVPixelBufferLock_ReadOnly);
                any = true;
                frame(t, rgb);
                if (end > from) progress(std::clamp((t - from) / (end - from), 0.0, 0.99));
            }
            CFRelease(sb);
            }
        }
        if (cancel.load()) {
            [r cancelReading];
            return "cancelled";
        }
        if (r.status == AVAssetReaderStatusFailed) return any ? "the picture stopped part way" : "the Mac can't decode this picture";
        return "";
    }
}

std::string macPictureSound(const std::string& movie, const std::function<void(int rate, int channels)>& format,
                            const std::function<void(double t, const float* x, int64_t frames)>& sound, const std::function<void(double)>& progress,
                            const std::atomic<bool>& cancel) {
    @autoreleasepool {
        AVURLAsset* asset = assetAt(movie);
        AVAssetTrack* track = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
        if (!track) return "none";
        const auto* fd = (__bridge CMAudioFormatDescriptionRef)track.formatDescriptions.firstObject;
        const AudioStreamBasicDescription* asbd = fd ? CMAudioFormatDescriptionGetStreamBasicDescription(fd) : nullptr;
        if (!asbd || asbd->mSampleRate <= 0 || asbd->mChannelsPerFrame == 0) return "the Mac can't read the picture's sound";
        const int rate = int(std::lround(asbd->mSampleRate)), ch = int(std::min<UInt32>(asbd->mChannelsPerFrame, 8));
        NSError* e = nil;
        AVAssetReader* r = [AVAssetReader assetReaderWithAsset:asset error:&e];
        if (!r) return "can't read the picture's sound";
        NSMutableDictionary* settings = [@{
            AVFormatIDKey : @(kAudioFormatLinearPCM), AVLinearPCMIsFloatKey : @YES, AVLinearPCMBitDepthKey : @32,
            AVLinearPCMIsNonInterleaved : @NO, AVLinearPCMIsBigEndianKey : @NO, AVSampleRateKey : @(rate),
        } mutableCopy];
        if (int(asbd->mChannelsPerFrame) != ch) settings[AVNumberOfChannelsKey] = @(ch);  // more than 8: the first 8's mix
        AVAssetReaderTrackOutput* out = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:track outputSettings:settings];
        out.alwaysCopiesSampleData = NO;  // only read (copied into buf below)
        if (![r canAddOutput:out]) return "the Mac can't read the picture's sound";
        [r addOutput:out];
        if (![r startReading]) return "the Mac can't read the picture's sound";
        format(rate, ch);
        const double dur = CMTimeGetSeconds(asset.duration);
        std::vector<float> buf;
        while (!cancel.load()) {
            @autoreleasepool {
            CMSampleBufferRef sb = [out copyNextSampleBuffer];
            if (!sb) break;
            const double t = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sb));
            const CMItemCount n = CMSampleBufferGetNumSamples(sb);
            CMBlockBufferRef bb = CMSampleBufferGetDataBuffer(sb);
            if (bb && n > 0 && std::isfinite(t)) {
                const size_t bytes = CMBlockBufferGetDataLength(bb), want = size_t(n) * size_t(ch) * sizeof(float);
                buf.resize(want / sizeof(float));
                if (bytes >= want && CMBlockBufferCopyDataBytes(bb, 0, want, buf.data()) == kCMBlockBufferNoErr) {
                    sound(t, buf.data(), int64_t(n));
                    if (dur > 0) progress(std::clamp(t / dur, 0.0, 0.99));
                }
            }
            CFRelease(sb);
            }
        }
        if (cancel.load()) {
            [r cancelReading];
            return "cancelled";
        }
        if (r.status == AVAssetReaderStatusFailed) return "the Mac couldn't read all of the picture's sound";
        progress(1);
        return "";
    }
}

}  // namespace bridge
