// How long a block takes from the native engine's link thread into a plug-in chain and back (Leo 2026-12-01,
// C++ upgrades pick 2), and how many heap allocations each block costs on the way. `chains` chains of Test Gain;
// one thread hands each a 128-frame block every 128 frames of time (2.7 ms), as NativeEngine::pump does, and the
// chains' output comes back through their tap, as NativeEngine::receive. With every core busy at normal priority.
//
//   chain-handoff-bench [seconds] [chains] [vector]   (vector: through push(), as the page's connection does)
#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <new>
#include <thread>
#include <vector>

#include "Chain.h"
#include "Host.h"
#include "Protocol.h"
#include "Util.h"

using namespace bridge;

namespace {
std::atomic<long> gAllocs{0};
std::atomic<bool> gCounting{false};
}  // namespace

void* operator new(std::size_t n) {
    if (gCounting.load(std::memory_order_relaxed)) gAllocs.fetch_add(1, std::memory_order_relaxed);
    if (void* p = std::malloc(n ? n : 1)) return p;
    throw std::bad_alloc();
}
void operator delete(void* p) noexcept { std::free(p); }
void operator delete(void* p, std::size_t) noexcept { std::free(p); }

int main(int argc, char** argv) {
    const double seconds = argc > 1 ? std::atof(argv[1]) : 5;
    const int chains = argc > 2 ? std::atoi(argv[2]) : 16;
    const bool viaVector = argc > 3 && std::strcmp(argv[3], "vector") == 0;
    constexpr int kFrames = 128;
    constexpr double kRate = 48000;
    std::unique_ptr<Host> host = makeTestHost();

    std::vector<std::vector<double>> lat(static_cast<size_t>(chains));
    std::vector<std::atomic<double>> sentAt(static_cast<size_t>(chains));
    std::atomic<bool> measuring{false};
    std::vector<std::shared_ptr<Chain>> cs;
    for (int k = 0; k < chains; ++k) {
        lat[size_t(k)].reserve(100000);
        auto c = std::make_shared<Chain>(k + 1, kRate, [](std::vector<uint8_t>) {});
        std::shared_ptr<Plugin> got;
        std::mutex m;
        std::condition_variable cv;
        bool done = false;
        host->create("Test:Bridge:Gain:1", kRate, 4096, [&](std::unique_ptr<Plugin> p, std::string) {
            std::lock_guard<std::mutex> lock(m);
            got = std::move(p);
            done = true;
            cv.notify_all();
        });
        {
            std::unique_lock<std::mutex> lock(m);
            cv.wait(lock, [&] { return done; });
        }
        auto slot = std::make_shared<Slot>();
        slot->key = slot->pluginId = "Test:Bridge:Gain:1";
        slot->plugin = got;
        c->setSlots({slot});
        c->refreshLatency();
        c->setTap(std::make_shared<const Chain::Tap>([&, k](std::vector<uint8_t>&) {
            if (measuring.load(std::memory_order_relaxed))
                lat[size_t(k)].push_back(nowMs() - sentAt[size_t(k)].load(std::memory_order_relaxed));
        }));
        cs.push_back(c);
    }

    std::atomic<bool> hog{true};
    std::vector<std::thread> hogs;
    for (unsigned i = 0; i < std::max(1u, std::thread::hardware_concurrency()); ++i)
        hogs.emplace_back([&] {
            volatile double x = 1;
            while (hog.load(std::memory_order_relaxed)) x = x * 1.0000001 + 1e-9;
        });

    std::vector<float> l(kFrames, 0.1f), r(kFrames, 0.1f);
    long blocks = 0;
    const auto period = std::chrono::duration<double>(kFrames / kRate);
    const auto start = std::chrono::steady_clock::now();
    auto next = start;
    for (int32_t pos = 0;; pos += kFrames) {
        const double t = std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count();
        if (t > seconds + 1) break;
        const bool count = t > 1;  // the first second warms up
        measuring.store(count, std::memory_order_relaxed);
        for (int k = 0; k < chains; ++k) {
            BlockHeader h{};
            h.type = kAudioIn;
            h.channels = 2;
            h.stream = uint16_t(k + 1);
            h.epoch = 1;
            h.pos = pos;
            h.frames = kFrames;
            h.flags = kPlaying;
            h.sigNum = h.sigDen = 4;
            h.bpm = 120;
            h.sendTime = nowMs();
            sentAt[size_t(k)].store(h.sendTime, std::memory_order_relaxed);
            gCounting.store(count, std::memory_order_relaxed);
            if (count) ++blocks;
            if (!viaVector) {
                cs[size_t(k)]->pushBlock(h, l.data(), r.data(), nullptr);
                continue;
            }
            std::vector<uint8_t> block(sizeof h + size_t(kFrames) * 2 * sizeof(float));
            std::memcpy(block.data(), &h, sizeof h);
            std::memcpy(block.data() + sizeof h, l.data(), size_t(kFrames) * sizeof(float));
            std::memcpy(block.data() + sizeof h + size_t(kFrames) * sizeof(float), r.data(), size_t(kFrames) * sizeof(float));
            cs[size_t(k)]->push(std::move(block));
        }
        next += std::chrono::duration_cast<std::chrono::steady_clock::duration>(period);
        std::this_thread::sleep_until(next);
    }
    measuring = false;
    std::this_thread::sleep_for(std::chrono::milliseconds(50));
    const long totalAllocs = gAllocs.load();
    gCounting = false;
    hog = false;
    for (auto& t : hogs) t.join();
    std::vector<double> all;
    for (auto& v : lat) all.insert(all.end(), v.begin(), v.end());
    std::sort(all.begin(), all.end());
    const auto q = [&](double p) { return all.empty() ? 0.0 : all[std::min(all.size() - 1, size_t(p * double(all.size())))]; };
    std::printf("%s, %d chains, %ld blocks: in and back median %.3f ms, p99 %.3f ms, p99.9 %.3f ms, worst %.3f ms; heap allocations per block %.2f\n",
                viaVector ? "push(vector)" : "pushBlock", chains, blocks, q(0.5), q(0.99), q(0.999), all.empty() ? 0.0 : all.back(), blocks ? double(totalAllocs) / double(blocks) : 0.0);
    cs.clear();
    return 0;
}
