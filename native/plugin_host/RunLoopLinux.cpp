#include "RunLoopLinux.h"

#include <poll.h>
#include <sys/eventfd.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <cstdint>
#include <deque>
#include <map>
#include <mutex>
#include <thread>
#include <vector>

namespace bridge::runloop {

namespace {

using Clock = std::chrono::steady_clock;

struct Fd {
    int fd;
    int want;
    std::function<void(int)> onReady;
};
struct Timer {
    std::chrono::milliseconds every;
    Clock::time_point next;
    std::function<void()> onTimer;
};

std::mutex gMutex;  // the posted queue
std::deque<std::function<void()>> gQueue;
int gWake = -1;  // an eventfd: something was posted, or quit
std::atomic<bool> gRunning{false}, gQuit{false};
std::thread::id gThread;

// The loop's thread only.
std::map<int, Fd> gFds;
std::map<int, Timer> gTimers;
int gNextId = 1;

int wakeFd() {
    static std::once_flag once;
    std::call_once(once, [] { gWake = eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK); });
    return gWake;
}

void ring() {
    const uint64_t one = 1;
    if (wakeFd() >= 0) (void)!::write(gWake, &one, sizeof one);
}

void drainPosted() {
    uint64_t n;
    while (::read(wakeFd(), &n, sizeof n) > 0) {
    }
    std::deque<std::function<void()>> work;
    {
        std::lock_guard<std::mutex> l(gMutex);
        work.swap(gQueue);
    }
    for (auto& fn : work)
        if (fn) fn();
}

}  // namespace

void post(std::function<void()> fn) {
    {
        std::lock_guard<std::mutex> l(gMutex);
        gQueue.push_back(std::move(fn));
    }
    ring();
}

bool running() { return gRunning.load(std::memory_order_acquire); }
bool onLoopThread() { return running() && std::this_thread::get_id() == gThread; }

int addFd(int fd, std::function<void(int)> onReady, int want) {
    const int id = gNextId++;
    gFds[id] = {fd, want, std::move(onReady)};
    return id;
}
void changeFd(int id, int want) {
    if (auto it = gFds.find(id); it != gFds.end()) it->second.want = want;
}
void removeFd(int id) { gFds.erase(id); }

int addTimer(int ms, std::function<void()> onTimer) {
    const int id = gNextId++;
    const auto every = std::chrono::milliseconds(std::max(ms, 1));
    gTimers[id] = {every, Clock::now() + every, std::move(onTimer)};
    return id;
}
void removeTimer(int id) { gTimers.erase(id); }

void quit() {
    gQuit.store(true, std::memory_order_release);
    ring();
}

void run() {
    gThread = std::this_thread::get_id();
    gRunning.store(true, std::memory_order_release);
    std::vector<pollfd> polls;
    std::vector<int> ids;
    while (!gQuit.load(std::memory_order_acquire)) {
        polls.clear();
        ids.clear();
        polls.push_back({wakeFd(), POLLIN, 0});
        ids.push_back(0);
        for (const auto& [id, f] : gFds) {
            polls.push_back({f.fd, short(((f.want & kRead) ? POLLIN : 0) | ((f.want & kWrite) ? POLLOUT : 0)), 0});
            ids.push_back(id);
        }
        int timeout = -1;
        const auto now = Clock::now();
        for (const auto& [id, t] : gTimers) {
            const auto left = std::chrono::duration_cast<std::chrono::milliseconds>(t.next - now).count();
            const int ms = int(std::clamp<int64_t>(left, 0, 1000));
            timeout = timeout < 0 ? ms : std::min(timeout, ms);
        }
        const int n = ::poll(polls.data(), nfds_t(polls.size()), timeout);
        if (n < 0 && errno != EINTR) break;
        if (n > 0) {
            if (polls[0].revents) drainPosted();
            for (size_t i = 1; i < polls.size(); ++i) {
                if (!polls[i].revents) continue;
                // Looked up again: an earlier handler may have removed it.
                auto it = gFds.find(ids[i]);
                if (it == gFds.end()) continue;
                const short r = polls[i].revents;
                const int ready = ((r & (POLLIN | POLLHUP)) ? kRead : 0) | ((r & POLLOUT) ? kWrite : 0) |
                                  ((r & (POLLERR | POLLNVAL)) ? kError : 0);
                auto fn = it->second.onReady;  // a copy: the handler may remove itself
                if (fn) fn(ready);
            }
        }
        // Timers that are due, each once, even if the loop fell behind.
        std::vector<int> due;
        const auto after = Clock::now();
        for (const auto& [id, t] : gTimers)
            if (t.next <= after) due.push_back(id);
        for (int id : due) {
            auto it = gTimers.find(id);
            if (it == gTimers.end()) continue;
            it->second.next = after + it->second.every;
            auto fn = it->second.onTimer;
            if (fn) fn();
        }
    }
    drainPosted();
    gRunning.store(false, std::memory_order_release);
}

}  // namespace bridge::runloop
