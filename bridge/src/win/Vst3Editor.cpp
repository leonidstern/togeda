// A VST3 plug-in's own editor in a native window (HWND platform type).
#include "PluginWindow.h"
#include "Vst3Host.h"
#include "pluginterfaces/base/funknownimpl.h"
#include "pluginterfaces/gui/iplugview.h"
#include "pluginterfaces/gui/iplugviewcontentscalesupport.h"

using namespace Steinberg;

namespace bridge {

struct Vst3Window;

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
    HWND hwnd = nullptr;
    Frame frame{this};

    void detach() {
        if (!view) return;
        view->removed();
        view->setFrame(nullptr);
        view = nullptr;
    }
};

tresult PLUGIN_API Frame::resizeView(IPlugView* view, ViewRect* r) {
    if (!r || !w_->hwnd) return kInvalidArgument;
    resizePluginWindow(w_->hwnd, r->getWidth(), r->getHeight());
    view->onSize(r);
    return kResultTrue;
}

bool vst3WindowsSupported() { return true; }

Vst3Window* vst3OpenWindow(IPlugView* view, const std::string& title, std::function<void()> onClose) {
    if (!view || view->isPlatformTypeSupported(kPlatformTypeHWND) != kResultTrue) return nullptr;
    // Before asking the size: editors that scale report it at this scale.
    if (FUnknownPtr<IPlugViewContentScaleSupport> scale(view); scale)
        scale->setContentScaleFactor(IPlugViewContentScaleSupport::ScaleFactor(pluginScale()));
    ViewRect r;
    if (view->getSize(&r) != kResultTrue || r.getWidth() <= 0 || r.getHeight() <= 0) r = ViewRect(0, 0, 400, 300);
    auto* w = new Vst3Window();
    w->view = view;
    PluginWindowEvents events;
    // Closed by the user: detach, tell the plug-in object, then free.
    events.closedByUser = [w, onClose = std::move(onClose)] {
        w->hwnd = nullptr;
        w->detach();
        delete w;
        if (onClose) onClose();
    };
    events.resized = [w](int width, int height) {
        if (!w->view) return;
        ViewRect size(0, 0, width, height);
        if (w->view->checkSizeConstraint(&size) == kResultTrue && (size.getWidth() != width || size.getHeight() != height))
            resizePluginWindow(w->hwnd, size.getWidth(), size.getHeight());
        w->view->onSize(&size);
    };
    w->hwnd = openPluginWindow(title, r.getWidth(), r.getHeight(), view->canResize() == kResultTrue, std::move(events));
    if (!w->hwnd) {
        delete w;
        return nullptr;
    }
    view->setFrame(&w->frame);
    if (view->attached(w->hwnd, kPlatformTypeHWND) != kResultTrue) {
        view->setFrame(nullptr);
        w->view = nullptr;
        closePluginWindow(w->hwnd);
        delete w;
        return nullptr;
    }
    return w;
}

void vst3FocusWindow(Vst3Window* w) {
    if (w) focusPluginWindow(w->hwnd);
}

// Closed from the bridge (plug-in removed): no onClose.
void vst3CloseWindow(Vst3Window* w) {
    if (!w) return;
    w->detach();
    closePluginWindow(w->hwnd);
    delete w;
}

}  // namespace bridge
