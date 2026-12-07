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
@property AVAssetImageGenerator *thumbs;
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

// Frames in Display P3 for a window color-managed in Display P3 (tv_display_p3); else the video's own RGB.
static BOOL tv_p3 = NO;
void tv_display_p3(int on) { tv_p3 = on != 0; }

static BOOL start_reader(TVHandle *h, double t_abs, char *err, size_t errcap) {
    [h dropReader];
    NSError *e = nil;
    AVAssetReader *r = [AVAssetReader assetReaderWithAsset:h.asset error:&e];
    if (!r) { put_err(err, errcap, e.localizedDescription ?: @"AVAssetReader failed"); return NO; }
    NSMutableDictionary *settings = [@{(id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)} mutableCopy];
    // In P3 the decoder converts the primaries; the transfer stays the video's (Rec. 709), so the tones are as before.
    if (tv_p3) settings[AVVideoColorPropertiesKey] = @{AVVideoColorPrimariesKey: AVVideoColorPrimaries_P3_D65,
                                                       AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
                                                       AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2};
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

// A small picture of the frame near `t` (seconds into the picture; at most `tolerance` seconds off, so the nearest
// keyframe can do) at exactly w x h, as opaque BGRA into `bgra` (cap bytes): Apple's thumbnail maker decodes at the
// size it's asked for, which the filmstrip's tiles want (about 12 ms on any file, against 26 to 200 ms for a full
// frame and a shrink, 2026-12-04 on a Mac Studio). 0 on success.
int tv_thumb(void *handle, double t, double tolerance, uint32_t w, uint32_t hgt, uint8_t *bgra, size_t cap) {
    @autoreleasepool {
        TVHandle *h = (__bridge TVHandle *)handle;
        if (!w || !hgt || (size_t)w * hgt * 4 > cap) return 1;
        if (!h.thumbs) {
            // The generator draws the first enabled video track; when tv_read's track is another, the caller decodes
            // the frame instead, so tiles always show what frames show.
            AVAssetTrack *first = nil;
            for (AVAssetTrack *v in [h.asset tracksWithMediaType:AVMediaTypeVideo]) { if (v.enabled) { first = v; break; } }
            if (!first || first.trackID != h.track.trackID) return 4;
            AVAssetImageGenerator *g = [AVAssetImageGenerator assetImageGeneratorWithAsset:h.asset];
            // tv_read hands frames over unrotated, so tiles stay unrotated too (same orientation and aspect).
            g.appliesPreferredTrackTransform = NO;
            h.thumbs = g;
        }
        AVAssetImageGenerator *g = h.thumbs;
        g.maximumSize = CGSizeMake(w, hgt);
        CMTime tol = CMTimeMakeWithSeconds(fmax(tolerance, 0.0), 60000);
        g.requestedTimeToleranceBefore = tol;
        g.requestedTimeToleranceAfter = tol;
        NSError *e = nil;
        CGImageRef img = [g copyCGImageAtTime:CMTimeMakeWithSeconds(t + h.firstPts, 60000) actualTime:NULL error:&e];
        if (!img) return 2;
        // In the picture's own color space, so a tile's colors are the frames' (tv_read copies the decoder's RGB as it
        // is; converting to sRGB made tiles 2-3 % more saturated); in Display P3 when the window is.
        CGColorSpaceRef own = CGImageGetColorSpace(img);
        CGColorSpaceRef cs = tv_p3 ? CGColorSpaceCreateWithName(kCGColorSpaceDisplayP3)
            : (own && CGColorSpaceGetModel(own) == kCGColorSpaceModelRGB ? CGColorSpaceRetain(own) : CGColorSpaceCreateWithName(kCGColorSpaceSRGB));
        CGContextRef cx = CGBitmapContextCreate(bgra, w, hgt, 8, (size_t)w * 4, cs, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little);
        CGColorSpaceRelease(cs);
        if (!cx) { CGImageRelease(img); return 3; }
        CGContextSetInterpolationQuality(cx, kCGInterpolationHigh);
        // Opaque: a picture with alpha (HEVC with alpha) lands on black, as the BGRA promise says.
        CGContextSetRGBFillColor(cx, 0, 0, 0, 1);
        CGContextFillRect(cx, CGRectMake(0, 0, w, hgt));
        CGContextDrawImage(cx, CGRectMake(0, 0, w, hgt), img);
        CGContextRelease(cx);
        CGImageRelease(img);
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

// ---------------------------------------------------------------------------------------------------------------
// Make Playable Copy… and the guide audio (Mac app, no web view: services/PlayableCopy.mm and PictureRead's sound did
// these through the bridge). Both block the calling thread, so the app runs them on a thread of its own.

// The export leaves the source's timecode track out: copy it into the new file and tie it to the picture, so the copy
// starts at the same timecode. Nothing when the source has none.
static void tv_keep_timecode(NSURL *from, NSURL *to) {
    AVMovie *src = [AVMovie movieWithURL:from options:nil];
    AVMovieTrack *tc = [src tracksWithMediaType:AVMediaTypeTimecode].firstObject;
    if (!tc) return;
    NSError *e = nil;
    AVMutableMovie *out = [AVMutableMovie movieWithURL:to options:nil error:&e];
    AVMutableMovieTrack *video = [out tracksWithMediaType:AVMediaTypeVideo].firstObject;
    if (!out || !video) return;
    out.defaultMediaDataStorage = [[AVMediaDataStorage alloc] initWithURL:to options:nil];
    AVMutableMovieTrack *t = [out addMutableTrackWithMediaType:AVMediaTypeTimecode copySettingsFromTrack:tc options:nil];
    if (!t || ![t insertTimeRange:tc.timeRange ofTrack:tc atTime:tc.timeRange.start copySampleData:YES error:&e]) return;
    [video addTrackAssociationToTrack:t type:AVTrackAssociationTypeTimecode];
    [out writeMovieHeaderToURL:to fileType:AVFileTypeQuickTimeMovie options:AVMovieWritingAddMovieHeaderToDestination error:&e];
}

// An H.264 copy of `src` as "<dir>/<name> (H.264).mov" (never over an earlier copy), same frames and timecode.
// `progress` (0..1) is written about every 100 ms while it runs. The written path goes to `out`. Returns 0 or non-zero
// with a message in err.
int tv_playable_copy(const char *src, const char *dir, char *out, size_t outcap, volatile double *progress, char *err, size_t errcap) {
    @autoreleasepool {
        NSURL *from = [NSURL fileURLWithPath:[NSString stringWithUTF8String:src]];
        NSString *into = [NSString stringWithUTF8String:dir];
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:from options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
        AVAssetExportSession *ex = [AVAssetExportSession exportSessionWithAsset:asset presetName:AVAssetExportPresetHighestQuality];
        if (!ex) { put_err(err, errcap, @"macOS can't read this video"); return 1; }
        [NSFileManager.defaultManager createDirectoryAtPath:into withIntermediateDirectories:YES attributes:nil error:nil];
        NSString *base = from.lastPathComponent.stringByDeletingPathExtension;
        NSString *to = [into stringByAppendingPathComponent:[base stringByAppendingString:@" (H.264).mov"]];
        for (int n = 2; [NSFileManager.defaultManager fileExistsAtPath:to]; ++n)
            to = [into stringByAppendingPathComponent:[base stringByAppendingFormat:@" (H.264 %d).mov", n]];
        ex.outputURL = [NSURL fileURLWithPath:to];
        ex.outputFileType = AVFileTypeQuickTimeMovie;
        ex.shouldOptimizeForNetworkUse = YES;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [ex exportAsynchronouslyWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
        while (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 10)) != 0) {
            if (progress) *progress = ex.progress;
        }
        if (ex.status != AVAssetExportSessionStatusCompleted) {
            [NSFileManager.defaultManager removeItemAtPath:to error:nil];
            NSString *why = ex.error.localizedDescription ?: @"the copy didn't finish";
            put_err(err, errcap, why);
            return 2;
        }
        tv_keep_timecode(from, ex.outputURL);
        if (progress) *progress = 1.0;
        strlcpy(out, to.UTF8String, outcap);
        return 0;
    }
}

// The video's own sound as a 24-bit WAV at `dst`, at the file's own rate and channels (every audio track mixed).
// Returns 0, or non-zero with a message in err (3: the file has no sound).
int tv_export_sound(const char *src, const char *dst, char *err, size_t errcap) {
    @autoreleasepool {
        NSURL *from = [NSURL fileURLWithPath:[NSString stringWithUTF8String:src]];
        NSURL *to = [NSURL fileURLWithPath:[NSString stringWithUTF8String:dst]];
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:from options:nil];
        NSArray<AVAssetTrack *> *tracks = [asset tracksWithMediaType:AVMediaTypeAudio];
        if (tracks.count == 0) { put_err(err, errcap, @"the video has no sound"); return 3; }
        double rate = 48000;
        int channels = 2;
        id fd = tracks.firstObject.formatDescriptions.firstObject;
        if (fd) {
            const AudioStreamBasicDescription *a = CMAudioFormatDescriptionGetStreamBasicDescription((__bridge CMAudioFormatDescriptionRef)fd);
            if (a && a->mSampleRate > 0) rate = a->mSampleRate;
            if (a && a->mChannelsPerFrame > 0) channels = (int)MIN(a->mChannelsPerFrame, 8);
        }
        NSDictionary *pcm = @{
            AVFormatIDKey : @(kAudioFormatLinearPCM), AVSampleRateKey : @(rate), AVNumberOfChannelsKey : @(channels),
            AVLinearPCMBitDepthKey : @24, AVLinearPCMIsFloatKey : @NO, AVLinearPCMIsBigEndianKey : @NO, AVLinearPCMIsNonInterleaved : @NO,
        };
        NSError *e = nil;
        AVAssetReader *reader = [AVAssetReader assetReaderWithAsset:asset error:&e];
        AVAssetReaderAudioMixOutput *rout = [AVAssetReaderAudioMixOutput assetReaderAudioMixOutputWithAudioTracks:tracks audioSettings:pcm];
        if (!reader || ![reader canAddOutput:rout]) { put_err(err, errcap, e.localizedDescription ?: @"can't read the sound"); return 1; }
        [reader addOutput:rout];
        [NSFileManager.defaultManager removeItemAtURL:to error:nil];
        AVAssetWriter *writer = [AVAssetWriter assetWriterWithURL:to fileType:AVFileTypeWAVE error:&e];
        AVAssetWriterInput *win = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio outputSettings:pcm];
        if (!writer || ![writer canAddInput:win]) { put_err(err, errcap, e.localizedDescription ?: @"can't write the sound"); return 1; }
        [writer addInput:win];
        if (![reader startReading] || ![writer startWriting]) { put_err(err, errcap, (reader.error ?: writer.error).localizedDescription ?: @"can't start"); return 1; }
        [writer startSessionAtSourceTime:kCMTimeZero];
        BOOL ok = YES;
        while (reader.status == AVAssetReaderStatusReading) {
            while (!win.isReadyForMoreMediaData) [NSThread sleepForTimeInterval:0.002];
            CMSampleBufferRef b = [rout copyNextSampleBuffer];
            if (!b) break;
            ok = [win appendSampleBuffer:b];
            CFRelease(b);
            if (!ok) break;
        }
        [win markAsFinished];
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [writer finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
        if (!ok || reader.status == AVAssetReaderStatusFailed || writer.status != AVAssetWriterStatusCompleted) {
            put_err(err, errcap, (reader.error ?: writer.error).localizedDescription ?: @"the sound didn't finish");
            [NSFileManager.defaultManager removeItemAtURL:to error:nil];
            return 2;
        }
        return 0;
    }
}
