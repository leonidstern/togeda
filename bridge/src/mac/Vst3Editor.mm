// A VST3 plug-in's own editor in a native window (NSView platform type).
#import <AppKit/AppKit.h>

#include "Front.h"
#include "Vst3Host.h"
#include "pluginterfaces/base/funknownimpl.h"
#include "pluginterfaces/gui/iplugview.h"

using namespace Steinberg;

namespace bridge {
struct Vst3Window;
}

@interface DawVst3WindowDelegate : NSObject <NSWindowDelegate>
@property(nonatomic, assign) bridge::Vst3Window* owner;
@end

namespace bridge {

// The plug-in asks its frame to resize; the window follows.
class Frame : public U::ImplementsNonDestroyable<U::Directly<IPlugFrame>> {
public:
    explicit Frame(Vst3Window* w) : w_(w) {}
    tresult PLUGIN_API resizeView(IPlugView* view, ViewRect* r) override;

private:
    Vst3Window* w_;
};

struct Vst3Window {
    IPlugView* view = nullptr;  // owned by the plug-in object; outlives the window
    NSWindow* window = nil;
    DawVst3WindowDelegate* delegate = nil;
    Frame frame{this};
    std::function<void()> onClose;
    bool closing = false;

    void detach() {
        if (!view) return;
        view->removed();
        view->setFrame(nullptr);
        view = nullptr;
    }
};

tresult PLUGIN_API Frame::resizeView(IPlugView* view, ViewRect* r) {
    if (!r || !w_->window) return kInvalidArgument;
    [w_->window setContentSize:NSMakeSize(r->getWidth(), r->getHeight())];
    view->onSize(r);
    return kResultTrue;
}

bool vst3WindowsSupported() { return true; }

Vst3Window* vst3OpenWindow(IPlugView* view, const std::string& title, std::function<void()> onClose) {
    if (!view || view->isPlatformTypeSupported(kPlatformTypeNSView) != kResultTrue) return nullptr;
    ViewRect r;
    if (view->getSize(&r) != kResultTrue || r.getWidth() <= 0 || r.getHeight() <= 0) r = ViewRect(0, 0, 400, 300);
    auto* w = new Vst3Window();
    w->view = view;
    w->onClose = std::move(onClose);
    NSUInteger style = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable;
    if (view->canResize() == kResultTrue) style |= NSWindowStyleMaskResizable;
    w->window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, r.getWidth(), r.getHeight())
                                            styleMask:style
                                              backing:NSBackingStoreBuffered
                                                defer:NO];
    w->window.releasedWhenClosed = NO;
    w->window.title = [NSString stringWithUTF8String:title.c_str()];
    view->setFrame(&w->frame);
    if (view->attached((__bridge void*)w->window.contentView, kPlatformTypeNSView) != kResultTrue) {
        view->setFrame(nullptr);
        w->window = nil;
        delete w;
        return nullptr;
    }
    w->delegate = [DawVst3WindowDelegate new];
    w->delegate.owner = w;
    w->window.delegate = w->delegate;
    placePluginWindow(w->window, title);
    bringToFront(w->window);
    return w;
}

void vst3FocusWindow(Vst3Window* w) {
    if (w && w->window) bringToFront(w->window);
}

// Closed from the bridge (plug-in removed): no onClose.
void vst3CloseWindow(Vst3Window* w) {
    if (!w) return;
    w->closing = true;
    w->detach();
    w->window.delegate = nil;
    [w->window close];
    w->window = nil;
    delete w;
}

}  // namespace bridge

@implementation DawVst3WindowDelegate
// Closed by the user: detach, tell the plug-in object, then free.
- (void)windowWillClose:(NSNotification*)n {
    bridge::Vst3Window* w = self.owner;
    if (!w || w->closing) return;
    w->closing = true;
    w->detach();
    auto onClose = std::move(w->onClose);
    w->window.delegate = nil;
    self.owner = nullptr;
    dispatch_async(dispatch_get_main_queue(), ^{
      delete w;
    });
    if (onClose) onClose();
}
@end
