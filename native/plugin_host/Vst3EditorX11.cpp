// A VST3 plug-in's own editor in an X11 window on Linux (kPlatformTypeX11EmbedWindowID): the twin of Vst3Editor.mm.
// A Linux editor has no run loop of its own: it asks its frame for the host's (Linux::IRunLoop) and hangs its X
// connection's file descriptor and its timers on it. Those run on the helper's run loop (RunLoopLinux.h).
#include <map>

#include "RunLoopLinux.h"
#include "Vst3Host.h"
#include "WindowX11.h"
#include "pluginterfaces/base/funknownimpl.h"
#include "pluginterfaces/gui/iplugview.h"

using namespace Steinberg;

namespace bridge {

namespace {

// The host's run loop as the plug-in sees it, behind its frame. Its handlers are held until they are unregistered.
class RunLoop {
public:
    ~RunLoop() { clear(); }

    tresult registerEventHandler(Linux::IEventHandler* handler, Linux::FileDescriptor fd) {
        if (!handler) return kInvalidArgument;
        IPtr<Linux::IEventHandler> h(handler);
        fds_.emplace_back(h, runloop::addFd(fd, [h, fd](int) { h->onFDIsSet(fd); }));
        return kResultTrue;
    }
    tresult unregisterEventHandler(Linux::IEventHandler* handler) {
        if (!handler) return kInvalidArgument;
        bool found = false;
        for (auto it = fds_.begin(); it != fds_.end();) {
            if (it->first.get() != handler) {
                ++it;
                continue;
            }
            runloop::removeFd(it->second);
            it = fds_.erase(it);
            found = true;
        }
        return found ? kResultTrue : kResultFalse;
    }
    tresult registerTimer(Linux::ITimerHandler* handler, Linux::TimerInterval ms) {
        if (!handler) return kInvalidArgument;
        IPtr<Linux::ITimerHandler> h(handler);
        timers_.emplace_back(h, runloop::addTimer(int(ms), [h] { h->onTimer(); }));
        return kResultTrue;
    }
    tresult unregisterTimer(Linux::ITimerHandler* handler) {
        if (!handler) return kInvalidArgument;
        bool found = false;
        for (auto it = timers_.begin(); it != timers_.end();) {
            if (it->first.get() != handler) {
                ++it;
                continue;
            }
            runloop::removeTimer(it->second);
            it = timers_.erase(it);
            found = true;
        }
        return found ? kResultTrue : kResultFalse;
    }
    // A plug-in that leaves its handlers behind when its view goes: they go with the window.
    void clear() {
        for (auto& [h, id] : fds_) runloop::removeFd(id);
        for (auto& [h, id] : timers_) runloop::removeTimer(id);
        fds_.clear();
        timers_.clear();
    }

private:
    std::vector<std::pair<IPtr<Linux::IEventHandler>, int>> fds_;
    std::vector<std::pair<IPtr<Linux::ITimerHandler>, int>> timers_;
};

}  // namespace

struct Vst3Window;

// The plug-in asks its frame to resize (the window follows) and for the run loop.
class Frame : public U::ImplementsNonDestroyable<U::Directly<IPlugFrame, Linux::IRunLoop>> {
public:
    explicit Frame(Vst3Window* w) : w_(w) {}
    tresult PLUGIN_API resizeView(IPlugView* view, ViewRect* r) override;
    tresult PLUGIN_API registerEventHandler(Linux::IEventHandler* h, Linux::FileDescriptor fd) override {
        return loop_.registerEventHandler(h, fd);
    }
    tresult PLUGIN_API unregisterEventHandler(Linux::IEventHandler* h) override { return loop_.unregisterEventHandler(h); }
    tresult PLUGIN_API registerTimer(Linux::ITimerHandler* h, Linux::TimerInterval ms) override { return loop_.registerTimer(h, ms); }
    tresult PLUGIN_API unregisterTimer(Linux::ITimerHandler* h) override { return loop_.unregisterTimer(h); }
    RunLoop loop_;

private:
    Vst3Window* w_;
};

struct Vst3Window {
    IPlugView* view = nullptr;  // owned by the plug-in object; outlives the window
    x11::Window* window = nullptr;
    Frame frame{this};
    std::function<void()> onClose;

    void detach() {
        if (!view) return;
        view->removed();
        view->setFrame(nullptr);
        view = nullptr;
        frame.loop_.clear();
    }
};

tresult PLUGIN_API Frame::resizeView(IPlugView* view, ViewRect* r) {
    if (!r || !w_->window) return kInvalidArgument;
    x11::resize(w_->window, r->getWidth(), r->getHeight());
    view->onSize(r);
    return kResultTrue;
}

bool vst3WindowsSupported() { return x11::available(); }

Vst3Window* vst3OpenWindow(IPlugView* view, const std::string& title, std::function<void()> onClose) {
    if (!view || !x11::available() || view->isPlatformTypeSupported(kPlatformTypeX11EmbedWindowID) != kResultTrue)
        return nullptr;
    ViewRect r;
    if (view->getSize(&r) != kResultTrue || r.getWidth() <= 0 || r.getHeight() <= 0) r = ViewRect(0, 0, 400, 300);
    auto* w = new Vst3Window();
    w->view = view;
    w->onClose = std::move(onClose);
    w->window = x11::open(
        title, r.getWidth(), r.getHeight(), view->canResize() == kResultTrue,
        [w] {  // closed by the person: detach, tell the plug-in object, then free
            w->detach();
            w->window = nullptr;
            auto done = std::move(w->onClose);
            runloop::post([w] { delete w; });
            if (done) done();
        },
        [w](int& width, int& height) {  // the person resized it: the plug-in has its say
            if (!w->view) return;
            ViewRect want(0, 0, width, height);
            w->view->checkSizeConstraint(&want);
            width = want.getWidth();
            height = want.getHeight();
            w->view->onSize(&want);
        });
    if (!w->window) {
        delete w;
        return nullptr;
    }
    view->setFrame(&w->frame);
    if (view->attached(reinterpret_cast<void*>(x11::id(w->window)), kPlatformTypeX11EmbedWindowID) != kResultTrue) {
        view->setFrame(nullptr);
        w->frame.loop_.clear();
        x11::close(w->window);
        delete w;
        return nullptr;
    }
    // Some plug-ins settle their size only once attached.
    if (view->getSize(&r) == kResultTrue && r.getWidth() > 0 && r.getHeight() > 0) x11::resize(w->window, r.getWidth(), r.getHeight());
    x11::show(w->window);
    return w;
}

void vst3FocusWindow(Vst3Window* w) {
    if (w && w->window) x11::focus(w->window);
}

// Closed from the bridge (plug-in removed): no onClose.
void vst3CloseWindow(Vst3Window* w) {
    if (!w) return;
    w->detach();
    if (w->window) x11::close(w->window);
    w->window = nullptr;
    delete w;
}

}  // namespace bridge
