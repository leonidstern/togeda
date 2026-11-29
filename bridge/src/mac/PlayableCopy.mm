// Make Playable Copy… (PlayableCopy.h). AVAssetExportSession at HighestQuality writes H.264 (SDR) or keeps
// the picture's own frames; a timecode track passes through, so Spot to Picture still knows the start.
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include "PlayableCopy.h"

#include <cstdlib>
#include <memory>

namespace bridge {

// The export leaves the source's timecode track out: copy it into the new file and tie it to the picture,
// so the copy starts at the same timecode (Spot to Picture, the overlay). Nothing when the source has none.
static void keepTimecode(NSURL* from, NSURL* to) {
    AVMovie* src = [AVMovie movieWithURL:from options:nil];
    AVMovieTrack* tc = [src tracksWithMediaType:AVMediaTypeTimecode].firstObject;
    if (!tc) return;
    NSError* e = nil;
    AVMutableMovie* out = [AVMutableMovie movieWithURL:to options:nil error:&e];
    AVMutableMovieTrack* video = [out tracksWithMediaType:AVMediaTypeVideo].firstObject;
    if (!out || !video) return;
    out.defaultMediaDataStorage = [[AVMediaDataStorage alloc] initWithURL:to options:nil];  // samples go at the file's end
    AVMutableMovieTrack* t = [out addMutableTrackWithMediaType:AVMediaTypeTimecode copySettingsFromTrack:tc options:nil];
    if (!t || ![t insertTimeRange:tc.timeRange ofTrack:tc atTime:tc.timeRange.start copySampleData:YES error:&e]) {
        NSLog(@"Make Playable Copy: timecode not kept: %@", e);
        return;
    }
    [video addTrackAssociationToTrack:t type:AVTrackAssociationTypeTimecode];
    if (![out writeMovieHeaderToURL:to fileType:AVFileTypeQuickTimeMovie options:AVMovieWritingAddMovieHeaderToDestination error:&e])
        NSLog(@"Make Playable Copy: timecode not kept: %@", e);
}

void macPlayableCopy(const std::string& dir, std::function<void(double)> progress,
                     std::function<void(std::string, std::string)> done) {
    auto answer = std::make_shared<std::function<void(std::string, std::string)>>(std::move(done));
    auto step = std::make_shared<std::function<void(double)>>(std::move(progress));
    NSString* into = [NSString stringWithUTF8String:dir.c_str()];
    // Tests (web/scripts/app/, a local build): the file comes from DAW_TEST_PLAYABLE_FROM instead of the
    // open panel, so nothing comes to the front while the person works in other apps.
    const char* testFrom = getenv("DAW_TEST_CONTROL") ? getenv("DAW_TEST_PLAYABLE_FROM") : nullptr;
    NSString* chosen = testFrom ? [NSString stringWithUTF8String:testFrom] : nil;
    dispatch_async(dispatch_get_main_queue(), ^{
      NSURL* from = chosen ? [NSURL fileURLWithPath:chosen] : nil;
      if (!from) {
        NSOpenPanel* panel = [NSOpenPanel openPanel];
        panel.canChooseFiles = YES;
        panel.canChooseDirectories = NO;
        panel.allowsMultipleSelection = NO;
        panel.allowedContentTypes = @[ UTTypeMovie ];
        panel.prompt = @"Make Copy";
        panel.message = @"Choose the video. Togeda makes an H.264 copy with the same frames in the project's Picture folder.";
        [NSApp activateIgnoringOtherApps:YES];
        if ([panel runModal] != NSModalResponseOK || !panel.URL) return (*answer)("", "");
        from = panel.URL;
      }
      AVURLAsset* asset = [AVURLAsset URLAssetWithURL:from options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
      AVAssetExportSession* ex = [AVAssetExportSession exportSessionWithAsset:asset presetName:AVAssetExportPresetHighestQuality];
      if (!ex) return (*answer)("", "macOS can't read this video");
      [NSFileManager.defaultManager createDirectoryAtPath:into withIntermediateDirectories:YES attributes:nil error:nil];
      NSString* base = from.lastPathComponent.stringByDeletingPathExtension;
      // Never over an earlier copy (two videos can share a name): "<name> (H.264 2).mov" and on.
      NSString* to = [into stringByAppendingPathComponent:[base stringByAppendingString:@" (H.264).mov"]];
      for (int n = 2; [NSFileManager.defaultManager fileExistsAtPath:to]; ++n)
        to = [into stringByAppendingPathComponent:[base stringByAppendingFormat:@" (H.264 %d).mov", n]];
      ex.outputURL = [NSURL fileURLWithPath:to];
      ex.outputFileType = AVFileTypeQuickTimeMovie;
      ex.shouldOptimizeForNetworkUse = YES;
      // Progress every half second while it runs (a long ProRes takes minutes).
      dispatch_source_t timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
      dispatch_source_set_timer(timer, DISPATCH_TIME_NOW, NSEC_PER_SEC / 2, NSEC_PER_SEC / 10);
      __weak AVAssetExportSession* weakEx = ex;
      dispatch_source_set_event_handler(timer, ^{
        if (AVAssetExportSession* e = weakEx) (*step)(e.progress);
      });
      dispatch_resume(timer);
      [ex exportAsynchronouslyWithCompletionHandler:^{
        dispatch_async(dispatch_get_main_queue(), ^{
          dispatch_source_cancel(timer);
          if (ex.status == AVAssetExportSessionStatusCompleted) {
              keepTimecode(from, ex.outputURL);
              (*answer)(std::string(to.UTF8String), "");
          }
          else {
            [NSFileManager.defaultManager removeItemAtPath:to error:nil];
            NSString* why = ex.error.localizedDescription ?: @"the copy didn't finish";
            (*answer)("", std::string(why.UTF8String));
          }
        });
      }];
    });
}

}  // namespace bridge
