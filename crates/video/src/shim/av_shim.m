// AVFoundation shim for crates/video (macOS only, built by build.rs with -fobjc-arc). A plain C API over
// AVAssetReader: Rust never sees an Objective-C object. Written without a Mac to run it on: the "Video spike" workflow
// (.github/workflows/video-spike.yml) is its first test.
//
// One reader decodes forward; a request for the next frame costs one decode. A jump (backward, or far forward)
// restarts the reader at the target, which makes AVFoundation decode from the previous keyframe.
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <ImageIO/ImageIO.h>
#include <math.h>
#include <stdint.h>
#include <string.h>

typedef struct {
    uint32_t width, height;
    double duration;     // seconds
    double fps;          // exact for 24000/1001 and friends (from the track's minimum frame duration)
    int32_t drop_frame;
    int64_t start_frame; // first timecode as a frame count, 0 without a timecode track
    double first_pts;    // presentation time of the first frame in the file's timeline, seconds
} tv_info;

@interface TVHandle : NSObject
@property AVAsset *asset;
@property AVAssetTrack *track;
@property AVAssetReader *reader;
@property AVAssetReaderTrackOutput *output;
@property CMSampleBufferRef cur;
@property CMSampleBufferRef pending;
@property double fps;
@property double firstPts;
@property double duration;
@end
@implementation TVHandle
- (void)dropReader {
    if (_cur) { CFRelease(_cur); _cur = NULL; }
    if (_pending) { CFRelease(_pending); _pending = NULL; }
    [_reader cancelReading];
    _reader = nil;
    _output = nil;
}
- (void)dealloc { [self dropReader]; }
@end

static void put_err(char *err, size_t cap, NSString *msg) {
    if (err && cap) { strlcpy(err, msg.UTF8String ?: "unknown error", cap); }
}

static double pts_of(CMSampleBufferRef s) { return CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(s)); }

void *tv_open(const char *path, tv_info *info, char *err, size_t errcap) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
        AVAsset *asset = [AVURLAsset URLAssetWithURL:url options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
        NSArray<AVAssetTrack *> *vt = [asset tracksWithMediaType:AVMediaTypeVideo];
        if (vt.count == 0) { put_err(err, errcap, @"no video track (not a movie, or a codec this Mac can't read)"); return NULL; }
        AVAssetTrack *track = vt[0];
        TVHandle *h = [TVHandle new];
        h.asset = asset;
        h.track = track;
        CGSize size = track.naturalSize;
        memset(info, 0, sizeof *info);
        info->width = (uint32_t)size.width;
        info->height = (uint32_t)size.height;
        CMTime mfd = track.minFrameDuration;
        double fps = (CMTIME_IS_VALID(mfd) && mfd.value > 0) ? (double)mfd.timescale / (double)mfd.value : track.nominalFrameRate;
        info->fps = fps > 0 ? fps : 25.0;
        CMTimeRange tr = track.timeRange;
        info->first_pts = CMTimeGetSeconds(tr.start);
        info->duration = CMTimeGetSeconds(tr.duration);
        h.fps = info->fps;
        h.firstPts = info->first_pts;
        h.duration = info->duration;

        NSArray<AVAssetTrack *> *tt = [asset tracksWithMediaType:AVMediaTypeTimecode];
        if (tt.count) {
            NSError *e = nil;
            AVAssetReader *r = [AVAssetReader assetReaderWithAsset:asset error:&e];
            AVAssetReaderTrackOutput *o = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:tt[0] outputSettings:nil];
            if (r && [r canAddOutput:o]) {
                [r addOutput:o];
                if ([r startReading]) {
                    CMSampleBufferRef s = [o copyNextSampleBuffer];
                    if (s) {
                        CMBlockBufferRef bb = CMSampleBufferGetDataBuffer(s);
                        uint32_t be = 0;
                        if (bb && CMBlockBufferCopyDataBytes(bb, 0, sizeof be, &be) == kCMBlockBufferNoErr) {
                            info->start_frame = (int64_t)CFSwapInt32BigToHost(be);
                        }
                        CMFormatDescriptionRef fd = CMSampleBufferGetFormatDescription(s);
                        if (fd && CMFormatDescriptionGetMediaSubType(fd) == kCMTimeCodeFormatType_TimeCode32) {
                            info->drop_frame = (CMTimeCodeFormatDescriptionGetTimeCodeFlags(fd) & kCMTimeCodeFlag_DropFrame) ? 1 : 0;
                        }
                        CFRelease(s);
                    }
                    [r cancelReading];
                }
            }
        }
        return (void *)CFBridgingRetain(h);
    }
}

static BOOL start_reader(TVHandle *h, double t_abs, char *err, size_t errcap) {
    [h dropReader];
    NSError *e = nil;
    AVAssetReader *r = [AVAssetReader assetReaderWithAsset:h.asset error:&e];
    if (!r) { put_err(err, errcap, e.localizedDescription ?: @"AVAssetReader failed"); return NO; }
    NSDictionary *settings = @{(id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)};
    AVAssetReaderTrackOutput *o = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:h.track outputSettings:settings];
    o.alwaysCopiesSampleData = NO;
    if (![r canAddOutput:o]) { put_err(err, errcap, @"can't add the video output"); return NO; }
    [r addOutput:o];
    // Start one and a half frames early so the frame that covers t is the first one out.
    double start = fmax(h.firstPts, t_abs - 1.5 / h.fps);
    r.timeRange = CMTimeRangeMake(CMTimeMakeWithSeconds(start, 60000), kCMTimePositiveInfinity);
    if (![r startReading]) { put_err(err, errcap, r.error.localizedDescription ?: @"startReading failed"); return NO; }
    h.reader = r;
    h.output = o;
    return YES;
}

void tv_seek(void *handle, double t) {
    TVHandle *h = (__bridge TVHandle *)handle;
    // Just forget the reader; the next tv_read starts one at its own time.
    (void)t;
    [h dropReader];
}

// Copies the frame covering `t` (seconds into the picture) as RGBA8 into `rgba` (cap bytes). 0 on success.
int tv_read(void *handle, double t, uint8_t *rgba, size_t cap, uint32_t *w, uint32_t *hgt, char *err, size_t errcap) {
    @autoreleasepool {
        TVHandle *h = (__bridge TVHandle *)handle;
        double t_abs = t + h.firstPts, eps = 0.25 / h.fps;
        // Going back, or a long way forward, restarts the reader; a short hop forward just decodes on.
        if (!h.reader || (h.cur && (t_abs < pts_of(h.cur) - eps || t_abs > pts_of(h.cur) + 2.0))) {
            if (!start_reader(h, t_abs, err, errcap)) return 1;
        }
        for (;;) {
            if (!h.pending) {
                CMSampleBufferRef s = [h.output copyNextSampleBuffer];
                if (!s) {
                    if (h.reader.status == AVAssetReaderStatusFailed) { put_err(err, errcap, h.reader.error.localizedDescription ?: @"decode failed"); return 2; }
                    break; // end of the picture: the last frame stays
                }
                h.pending = s;
            }
            if (!h.cur || pts_of(h.pending) <= t_abs + eps) {
                if (h.cur) CFRelease(h.cur);
                h.cur = h.pending;
                h.pending = NULL;
            } else {
                break;
            }
        }
        if (!h.cur) { put_err(err, errcap, @"no frame at that time"); return 3; }
        CVImageBufferRef pb = CMSampleBufferGetImageBuffer(h.cur);
        if (!pb) { put_err(err, errcap, @"frame has no pixels"); return 4; }
        CVPixelBufferLockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
        size_t pw = CVPixelBufferGetWidth(pb), ph = CVPixelBufferGetHeight(pb), stride = CVPixelBufferGetBytesPerRow(pb);
        const uint8_t *src = CVPixelBufferGetBaseAddress(pb);
        if (pw * ph * 4 > cap) { CVPixelBufferUnlockBaseAddress(pb, kCVPixelBufferLock_ReadOnly); put_err(err, errcap, @"frame bigger than the file said"); return 5; }
        for (size_t y = 0; y < ph; y++) {
            const uint8_t *s = src + y * stride;
            uint8_t *d = rgba + y * pw * 4;
            for (size_t x = 0; x < pw; x++, s += 4, d += 4) { d[0] = s[2]; d[1] = s[1]; d[2] = s[0]; d[3] = 255; }
        }
        CVPixelBufferUnlockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
        *w = (uint32_t)pw;
        *hgt = (uint32_t)ph;
        return 0;
    }
}

void tv_close(void *handle) {
    if (handle) { CFRelease(handle); }
}

// A frame (RGBA8, opaque) as a JPEG through ImageIO, for `togeda comments --frames` (the stills an agent reads).
// quality 0..1. Returns 0, or non-zero with a message in err.
int tv_write_jpeg(const char *path, const uint8_t *rgba, uint32_t w, uint32_t h, double quality, char *err, size_t errcap) {
    @autoreleasepool {
        if (!w || !h) { put_err(err, errcap, @"empty frame"); return 1; }
        CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
        CFDataRef data = CFDataCreate(NULL, rgba, (CFIndex)((size_t)w * h * 4));
        CGDataProviderRef dp = CGDataProviderCreateWithCFData(data);
        CGImageRef img = CGImageCreate(w, h, 8, 32, (size_t)w * 4, cs, kCGImageAlphaNoneSkipLast | kCGBitmapByteOrderDefault, dp, NULL, false, kCGRenderingIntentDefault);
        CGDataProviderRelease(dp);
        CFRelease(data);
        CGColorSpaceRelease(cs);
        if (!img) { put_err(err, errcap, @"can't make an image of the frame"); return 2; }
        NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
        CGImageDestinationRef dst = CGImageDestinationCreateWithURL((__bridge CFURLRef)url, CFSTR("public.jpeg"), 1, NULL);
        int rc = 0;
        if (!dst) { put_err(err, errcap, [NSString stringWithFormat:@"can't write %s", path]); rc = 3; }
        else {
            CGImageDestinationAddImage(dst, img, (__bridge CFDictionaryRef) @{(id)kCGImageDestinationLossyCompressionQuality : @(quality)});
            if (!CGImageDestinationFinalize(dst)) { put_err(err, errcap, [NSString stringWithFormat:@"can't write %s", path]); rc = 4; }
            CFRelease(dst);
        }
        CGImageRelease(img);
        return rc;
    }
}
