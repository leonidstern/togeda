// The Mac's own parts of the engine inside the GPUI app (Engine.h): what App.mm gives its bridge, without the
// web window or the app delegate. Kept in step with App.mm's Platform set-up until the old app goes.
#import <AppKit/AppKit.h>
#import <SystemConfiguration/SystemConfiguration.h>

#include <memory>
#include <string>

#include "Bridge.h"
#import "Http.h"
#include "AppAudio.h"
#include "M4a.h"
#include "PlayableCopy.h"
#include "ReadPictureMac.h"
#include "ShareVideoMac.h"

using namespace bridge;

namespace togeda_embed {

static NSString* ns(const std::string& s) { return [NSString stringWithUTF8String:s.c_str()] ?: @""; }

std::string macComputerName() {
    // The computer's name from Sharing settings ("Leo's MacBook Pro"), shown to collaborators.
    CFStringRef name = SCDynamicStoreCopyComputerName(nullptr, nullptr);
    NSString* mac = name ? (__bridge_transfer NSString*)name : @"this Mac";
    return mac.UTF8String;
}

void fillMacPlatform(Platform& p) {
    p.pickFolder = [](std::function<void(std::string)> done) {
        auto answer = std::make_shared<std::function<void(std::string)>>(std::move(done));
        dispatch_async(dispatch_get_main_queue(), ^{
          NSOpenPanel* panel = [NSOpenPanel openPanel];
          panel.canChooseDirectories = YES;
          panel.canChooseFiles = NO;
          panel.allowsMultipleSelection = NO;
          panel.prompt = @"Add to Places";
          panel.message = @"Choose a folder of samples or stems. Togeda can list and read the audio files in it.";
          [NSApp activateIgnoringOtherApps:YES];
          const bool ok = [panel runModal] == NSModalResponseOK && panel.URL.path;
          (*answer)(ok ? std::string(panel.URL.path.UTF8String) : std::string());
        });
    };
    p.reveal = [](const std::string& path) {
        [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[ [NSURL fileURLWithPath:ns(path)] ]];
    };
    // An alternative deleted for good, what Combine into One Project leaves of a folder: the Mac's Trash (Put Back works).
    p.trash = [](const fs::path& path) {
        NSError* error = nil;
        return bool([NSFileManager.defaultManager trashItemAtURL:[NSURL fileURLWithPath:ns(path.string())] resultingItemURL:nil error:&error]);
    };
    p.http = macHttp;          // uploads through the Mac's own networking (core/Uploads.h)
    p.download = macDownload;
    p.playableCopy = [](const std::string& dir, std::function<void(double)> progress,
                        std::function<void(std::string, std::string)> done) {
        macPlayableCopy(dir, std::move(progress), std::move(done));
    };
    p.m4a = macM4a;                    // an export's AAC copy of the mix (core/NativeExport.h)
    p.shareVideo = macShareVideo;      // Export Video, To Share (core/ShareVideo.h)
    p.pictureCells = macPictureCells;  // cut marks and fingerprints (core/PictureRead.h)
    p.pictureSound = macPictureSound;  // ... and the guide track
    p.decodeAudio = macDecodeAudio;    // files only Apple's decoders read
    p.voiceStart = macVoiceStart;      // voice notes for comments
    p.voiceLevel = macVoiceLevel;
    p.voiceStop = macVoiceStop;
}

}  // namespace togeda_embed
