// A CLAP plug-in's own editor in a native window (the cocoa window API).
#import <AppKit/AppKit.h>

#include "ClapHost.h"
#include "Front.h"

namespace bridge {
struct ClapWindow;
}

@interface DawClapWindowDelegate : NSObject <NSWindowDelegate>
@property(nonatomic, assign) bridge::ClapWindow* owner;
@end

namespace bridge {

struct ClapWindow {
    NSWindow* window = nil;
    DawClapWindowDelegate* delegate = nil;
    std::function<void()> onClose;
};

bool clapWindowsSupported() { return true; }

ClapWindow* clapOpenWindow(const std::string& title, int width, int height, bool resizable,
                           std::function<bool(void*)> attach, std::function<void()> onClose, std::function<void(int&, int&)>) {
    NSUInteger style = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable;
    if (resizable) style |= NSWindowStyleMaskResizable;
    auto* w = new ClapWindow();
    w->window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, width, height)
                                            styleMask:style
                                              backing:NSBackingStoreBuffered
                                                defer:NO];
    w->window.releasedWhenClosed = NO;
    w->window.title = [NSString stringWithUTF8String:title.c_str()] ?: @"";
    if (!attach((__bridge void*)w->window.contentView)) {
        w->window = nil;
        delete w;
        return nullptr;
    }
    w->onClose = std::move(onClose);
    w->delegate = [DawClapWindowDelegate new];
    w->delegate.owner = w;
    w->window.delegate = w->delegate;
    placePluginWindow(w->window, title);
    bringToFront(w->window);
    return w;
}

void clapResizeWindow(ClapWindow* w, int width, int height) {
    if (w && w->window) [w->window setContentSize:NSMakeSize(width, height)];
}

void clapFocusWindow(ClapWindow* w) {
    if (w && w->window) bringToFront(w->window);
}

// Closed from the bridge (plug-in removed): no onClose.
void clapCloseWindow(ClapWindow* w) {
    if (!w) return;
    w->window.delegate = nil;
    [w->window close];
    w->window = nil;
    delete w;
}

}  // namespace bridge

@implementation DawClapWindowDelegate
// Closed by the user: tell the plug-in object, then free.
- (void)windowWillClose:(NSNotification*)n {
    bridge::ClapWindow* w = self.owner;
    if (!w) return;
    auto onClose = std::move(w->onClose);
    w->window.delegate = nil;
    self.owner = nullptr;
    dispatch_async(dispatch_get_main_queue(), ^{
      delete w;
    });
    if (onClose) onClose();
}
@end
