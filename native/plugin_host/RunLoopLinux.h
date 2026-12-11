// The plug-in helper's main thread on Linux: one poll() loop for what a Mac gets from its run loop. Posted work,
// the X server's connection (WindowX11.h), and the file descriptors and timers plug-in editors ask for (VST3's
// Linux::IRunLoop, CLAP's posix-fd and timer support) all run here, on the thread that called run(). Plug-in
// windows open only while it runs (Vst3EditorX11.cpp, ClapEditorX11.cpp): elsewhere (the engine in the app, the
// headless host) plug-ins have no window, as before.
#pragma once

#include <functional>

namespace bridge::runloop {

// Any thread: `fn` runs on the loop's thread, after what was posted before it. Before run() it waits there.
void post(std::function<void()> fn);
// True while run() runs, on any thread.
bool running();
// True on the thread inside run().
bool onLoopThread();

// The loop's thread only. A handler may remove itself or others while it runs. Ids are never 0.
// `fd` ready for what `want` asks (kRead, kWrite), or failed: `onReady` runs with what it is ready for (kRead,
// kWrite, kError together).
enum : int { kRead = 1, kWrite = 2, kError = 4 };
int addFd(int fd, std::function<void(int ready)> onReady, int want = kRead);
void changeFd(int id, int want);
void removeFd(int id);
// Every `ms` milliseconds (at least 1) until removed.
int addTimer(int ms, std::function<void()> onTimer);
void removeTimer(int id);

// Runs the loop on this thread until quit() (any thread).
void run();
void quit();

}  // namespace bridge::runloop
