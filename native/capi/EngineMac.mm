// The Mac's own parts of the engine inside the GPUI app (togeda_engine.h): what App.mm gives its bridge, without the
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
#include "CutRender.h"
#include <nlohmann/json.hpp>
#include "Front.h"
#include "Keychain.h"

using namespace bridge;

namespace togeda_embed {

static NSString* ns(const std::string& s) { return [NSString stringWithUTF8String:s.c_str()] ?: @""; }

// The folder with the bundle's Inter (Resources/fonts, bundle.sh), or TOGEDA_FONTS for a cargo run; "" for the system's.
static std::string macFonts() {
    if (const char* env = getenv("TOGEDA_FONTS")) return env;
    NSString* dir = [NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"fonts"];
    return dir && [NSFileManager.defaultManager fileExistsAtPath:dir] ? std::string(dir.UTF8String) : std::string();
}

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
    // Sign-in on the web (services/SignIn.h) opens in the person's browser. The session goes in the Keychain, where
    // the web-view app kept it, so an update stays signed in. Togeda Dev shares the data folder and so the same
    // items (macOS asks once for it); with no bundle (tests, tools) the session stays in the 0600 file.
    p.openUrl = [](const std::string& url) {
        NSURL* u = [NSURL URLWithString:ns(url)];
        return u && [NSWorkspace.sharedWorkspace openURL:u];
    };
    if (NSBundle.mainBundle.bundleIdentifier) p.secrets = macKeychain();
    p.http = macHttp;          // uploads through the Mac's own networking (services/Uploads.h)
    p.download = macDownload;
    p.playableCopy = [](const std::string& dir, std::function<void(double)> progress,
                        std::function<void(std::string, std::string)> done) {
        macPlayableCopy(dir, std::move(progress), std::move(done));
    };
    p.m4a = macM4a;                    // an export's AAC copy of the mix (services/NativeExport.h)
    p.shareVideo = macShareVideo;      // Export Video, To Share (services/ShareVideo.h)
    // Export Video of a cut list: placed from its own text (cutListPlan), drawn as togeda-picture --cut draws it, in the
    // bundle's Inter, each stretch kept in the project's Picture/Render Cache.
    p.cutListPlan = [](const std::string& list, const std::string& picture, std::string& out) {
        return bridge::cutListPlan(list, picture, macFonts(), false, out);
    };
    p.cutVideo = [](const bridge::ShareVideoJob& j, const std::function<void(double)>& progress, const std::atomic<bool>& cancel) -> std::string {
        bridge::CutPlan plan;
        if (std::string why = bridge::readCutPlan(j.cutPlan, plan); !why.empty()) return why;
        const nlohmann::json js = nlohmann::json::parse(j.cutSegments, nullptr, false);
        std::vector<bridge::CutSegment> segs;
        if (js.is_array())
            for (const auto& g : js) segs.push_back({g.value("from", 0.0), g.value("to", 0.0), g.value("key", std::string())});
        if (segs.empty()) return "the cut list is empty";
        if (cancel.load()) return "cancelled";
        [NSFileManager.defaultManager createDirectoryAtPath:ns(j.cutCache) withIntermediateDirectories:YES attributes:nil error:nil];
        int rendered = 0;
        progress(0.05);
        std::string why = bridge::cutRender(plan, segs, j.cutCache, j.out, "h264", j.wav, rendered);
        if (why.empty() && cancel.load()) { [NSFileManager.defaultManager removeItemAtPath:ns(j.out) error:nil]; return "cancelled"; }
        progress(1);
        return why;
    };
    p.pictureCells = macPictureCells;  // cut marks and fingerprints (services/PictureRead.h)
    p.pictureSound = macPictureSound;  // ... and the guide track
    p.decodeAudio = macDecodeAudio;    // files only Apple's decoders read
    p.voiceStart = macVoiceStart;      // voice notes for comments
    p.voiceLevel = macVoiceLevel;
    p.voiceStop = macVoiceStop;
}


// Plug-in windows as App.mm keeps them (step 7 of the Mac shell plan): above the editor while Togeda or one of its
// helpers is the app in front, hidden while another app is (Logic, Live), and Togeda's keys pressed in a plug-in's
// window come back to the editor (`key`, on the main thread).
static id gFrontObserver = nil;

void watchPluginWindows(Bridge& b, std::function<void(const std::string& combo, bool repeat)> key) {
    gPluginWindowsInFront = b.pluginWindowsInFront();
    setPluginHelperSetting("front", gPluginWindowsInFront);
    gFrontObserver = [NSWorkspace.sharedWorkspace.notificationCenter
        addObserverForName:NSWorkspaceDidActivateApplicationNotification
                    object:nil
                     queue:NSOperationQueue.mainQueue
                usingBlock:^(NSNotification*) {
                  NSRunningApplication* front = NSWorkspace.sharedWorkspace.frontmostApplication;
                  NSString* bundle = front.bundleIdentifier ?: @"";
                  const bool shown = !front || front.processIdentifier == getpid() || [bundle hasPrefix:@"com.leonidstern.dawbridge"];
                  if (shown == gPluginWindowsShown) return;
                  showPluginWindows(shown);                // in-process plug-ins' windows
                  setPluginHelperSetting("shown", shown);  // and every plug-in helper's
                }];
    auto hook = std::make_shared<std::function<void(const std::string&, bool)>>(std::move(key));
    onPluginHelperKey([hook](const std::string& combo, bool repeat) {
        std::string c = combo;
        dispatch_async(dispatch_get_main_queue(), ^{
          (*hook)(c, repeat);
        });
    });
}

void unwatchPluginWindows() {
    onPluginHelperKey(nullptr);
    if (gFrontObserver) [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:gFrontObserver];
    gFrontObserver = nil;
}

}  // namespace togeda_embed
