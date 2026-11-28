#import "AppBasics.h"

#include <atomic>
#include <mach/mach_time.h>

#include "AudioPriority.h"
#include "TestControl.h"

namespace {
std::atomic<uint64_t> mainBeat{0};

double machSeconds(uint64_t t) {
    static mach_timebase_info_data_t tb = [] {
        mach_timebase_info_data_t b;
        mach_timebase_info(&b);
        return b;
    }();
    return double(t) * tb.numer / tb.denom / 1e9;
}
}  // namespace

@implementation TBAppBasics {
    __weak id _recentTarget;
    SEL _recentAction;
}

+ (instancetype)shared {
    static TBAppBasics* s = [TBAppBasics new];
    return s;
}

// ---------- Recent songs ----------

+ (void)noteSong:(NSString*)path {
    if (!path.length || tbTestMode()) return;  // a test run's songs stay out of the person's Open Recent
    [NSDocumentController.sharedDocumentController noteNewRecentDocumentURL:[NSURL fileURLWithPath:path]];
}

+ (void)noteSongFolder:(NSString*)folder {
    if (!folder.length) return;
    // The song file is written a few seconds after the song opens: look then.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(6 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
      for (NSString* name in [NSFileManager.defaultManager contentsOfDirectoryAtPath:folder error:nil])
          if ([name.pathExtension isEqualToString:@"togeda"]) return [self noteSong:[folder stringByAppendingPathComponent:name]];
    });
}

- (NSArray<NSURL*>*)recentSongs {
    NSMutableArray* out = [NSMutableArray new];
    for (NSURL* u in NSDocumentController.sharedDocumentController.recentDocumentURLs)
        if (u.isFileURL && [NSFileManager.defaultManager fileExistsAtPath:u.path]) [out addObject:u];
    return out;
}

- (void)fill:(NSMenu*)menu target:(id)target action:(SEL)action clear:(BOOL)clear {
    [menu removeAllItems];
    for (NSURL* u in [self recentSongs]) {
        NSMenuItem* i = [menu addItemWithTitle:u.lastPathComponent.stringByDeletingPathExtension action:action keyEquivalent:@""];
        i.target = target;
        i.representedObject = u.path;
        i.toolTip = u.path;
        NSImage* icon = [NSWorkspace.sharedWorkspace iconForFile:u.path];
        icon.size = NSMakeSize(16, 16);
        i.image = icon;
    }
    if (!clear) return;
    if (menu.numberOfItems) [menu addItem:NSMenuItem.separatorItem];
    NSMenuItem* c = [menu addItemWithTitle:@"Clear Menu" action:@selector(clearRecentDocuments:) keyEquivalent:@""];
    c.target = NSDocumentController.sharedDocumentController;
}

- (NSMenuItem*)openRecentItemWithTarget:(id)target action:(SEL)action {
    _recentTarget = target;
    _recentAction = action;
    NSMenuItem* item = [[NSMenuItem alloc] initWithTitle:@"Open Recent" action:nil keyEquivalent:@""];
    item.submenu = [[NSMenu alloc] initWithTitle:@"Open Recent"];
    item.submenu.delegate = self;
    return item;
}

- (void)menuNeedsUpdate:(NSMenu*)menu {
    [self fill:menu target:_recentTarget action:_recentAction clear:YES];
}

- (NSMenu*)dockMenuWithTarget:(id)target action:(SEL)action extra:(NSArray<NSMenuItem*>*)extra {
    NSMenu* m = [NSMenu new];
    [self fill:m target:target action:action clear:NO];
    if (m.numberOfItems && extra.count) [m addItem:NSMenuItem.separatorItem];
    for (NSMenuItem* i in extra) [m addItem:i];
    return m;
}

// ---------- About ----------

+ (NSAttributedString*)aboutCredits {
    NSString* text =
        @"Make music together. Togeda runs your Audio Unit, VST3 and CLAP plug-ins in its own window and for "
        @"Togeda in the browser.\n\n"
        @"Built with: Sparkle (MIT), Mbed TLS (Apache 2.0), JSON for Modern C++ (MIT), Monocypher (BSD 2-Clause), "
        @"the VST3 SDK (MIT), CLAP (MIT), Opus (BSD 3-Clause), FLAC (BSD 3-Clause) and dr_libs (MIT-0); the page "
        @"inside uses React, React Aria, Loro, CanvasKit and Supabase's client (MIT and Apache 2.0).";
    NSMutableParagraphStyle* p = [NSMutableParagraphStyle new];
    p.alignment = NSTextAlignmentCenter;
    return [[NSAttributedString alloc] initWithString:text
                                           attributes:@{NSFontAttributeName : [NSFont systemFontOfSize:11],
                                                        NSForegroundColorAttributeName : NSColor.secondaryLabelColor,
                                                        NSParagraphStyleAttributeName : p}];
}

// ---------- Window place per screen setup ----------

+ (NSString*)windowAutosaveName {
    // The screens' sizes, in order: a laptop alone and the laptop with a
    // monitor each keep their own window place.
    NSMutableArray* parts = [NSMutableArray new];
    for (NSScreen* s in NSScreen.screens)
        [parts addObject:[NSString stringWithFormat:@"%.0fx%.0f", NSWidth(s.frame), NSHeight(s.frame)]];
    return [@"TogedaWindow " stringByAppendingString:[parts componentsJoinedByString:@"+"]];
}

// ---------- Asking before cutting something off ----------

+ (void)confirmStopping:(NSArray<NSString*>*)busy
                uploads:(int)uploads
                  title:(NSString*)title
                     ok:(NSString*)ok
                 cancel:(NSString*)cancel
                 window:(NSWindow*)window
                   then:(void (^)(BOOL go))go {
    if (!busy.count && uploads <= 0) return go(YES);
    NSString* paused = uploads <= 0 ? @""
        : uploads == 1 ? @"A file is still uploading. It goes on when you open Togeda again."
                       : [NSString stringWithFormat:@"%d files are still uploading. They go on when you open Togeda again.", uploads];
    NSString* text = paused;
    if (busy.count) {
        NSString* what = busy.count == 1 ? busy[0]
                                         : [NSString stringWithFormat:@"%@ and %@", [[busy subarrayWithRange:NSMakeRange(0, busy.count - 1)]
                                                                                         componentsJoinedByString:@", "],
                                                                      busy.lastObject];
        text = [NSString stringWithFormat:@"%@ %@ still running, and this stops %@.%@%@", what, busy.count == 1 ? @"is" : @"are",
                                          busy.count == 1 ? @"it" : @"them", paused.length ? @" " : @"", paused];
    }
    NSAlert* a = [NSAlert new];
    a.messageText = title;
    a.informativeText = text;
    [a addButtonWithTitle:cancel];
    [a addButtonWithTitle:ok];
    void (^answer)(NSModalResponse) = ^(NSModalResponse r) { go(r == NSAlertSecondButtonReturn); };
    if (window.visible) [a beginSheetModalForWindow:window completionHandler:answer];
    else answer([a runModal]);
}

// ---------- Hang watchdog ----------

+ (void)startWatchdogIn:(NSString*)dataDir seconds:(double)seconds {
    static dispatch_source_t beat, watch;
    if (beat) return;
    NSString* log = [dataDir stringByAppendingPathComponent:@"hangs.log"];
    // The main thread's heartbeat, 4 times a second.
    beat = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
    dispatch_source_set_timer(beat, DISPATCH_TIME_NOW, NSEC_PER_SEC / 4, NSEC_PER_SEC / 20);
    dispatch_source_set_event_handler(beat, ^{ mainBeat.store(mach_absolute_time(), std::memory_order_relaxed); });
    dispatch_resume(beat);
    // The watch, on its own low-priority queue.
    watch = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_global_queue(QOS_CLASS_UTILITY, 0));
    dispatch_source_set_timer(watch, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), NSEC_PER_SEC, NSEC_PER_SEC / 10);
    __block bool mainHung = false, audioHung = false;
    dispatch_source_set_event_handler(watch, ^{
      const uint64_t now = mach_absolute_time();
      const double sinceMain = machSeconds(now - mainBeat.load(std::memory_order_relaxed));
      const double sinceAudio = bridge::audio_priority::secondsSinceBeat();  // -1: no output running
      const bool m = mainBeat.load() && sinceMain > seconds;
      const bool a = sinceAudio > seconds;
      NSMutableArray* lines = [NSMutableArray new];
      if (m && !mainHung) [lines addObject:[NSString stringWithFormat:@"main thread silent %.1f s", sinceMain]];
      if (!m && mainHung) [lines addObject:@"main thread back"];
      if (a && !audioHung) [lines addObject:[NSString stringWithFormat:@"audio output silent %.1f s while running", sinceAudio]];
      mainHung = m;
      audioHung = a;
      if (!lines.count) return;
      NSString* stamp = [NSISO8601DateFormatter stringFromDate:NSDate.date timeZone:NSTimeZone.localTimeZone
                                                 formatOptions:NSISO8601DateFormatWithInternetDateTime];
      NSMutableString* add = [NSMutableString new];
      NSString* version = NSBundle.mainBundle.infoDictionary[@"CFBundleShortVersionString"] ?: @"?";
      for (NSString* l in lines) [add appendFormat:@"%@ Togeda %@: %@\n", stamp, version, l];
      NSFileHandle* f = [NSFileHandle fileHandleForWritingAtPath:log];
      if (!f) {
          [add writeToFile:log atomically:YES encoding:NSUTF8StringEncoding error:nil];
          return;
      }
      // The error-returning calls: a full disk must not raise and end the app.
      unsigned long long end = 0;
      if (![f seekToEndReturningOffset:&end error:nil]) {
          [f closeAndReturnError:nil];
          return;
      }
      if (end > 64 * 1024) {  // keep the newest half
          [f closeAndReturnError:nil];
          NSString* all = [NSString stringWithContentsOfFile:log encoding:NSUTF8StringEncoding error:nil] ?: @"";
          all = [all substringFromIndex:all.length / 2];
          [[all stringByAppendingString:add] writeToFile:log atomically:YES encoding:NSUTF8StringEncoding error:nil];
          return;
      }
      [f writeData:[add dataUsingEncoding:NSUTF8StringEncoding] error:nil];
      [f closeAndReturnError:nil];
    });
    dispatch_resume(watch);
}

@end
