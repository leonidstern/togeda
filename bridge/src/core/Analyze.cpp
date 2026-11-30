#include "Analyze.h"

#include <algorithm>
#include <cmath>
#include <functional>
#include <mutex>
#include <thread>

#include "Decode.h"
#include "daw/media.h"

namespace bridge {

namespace {
constexpr int kRate = 48000;
constexpr int kLevelBlock = 128;  // strip.ts STRIP_BLOCK

// findBeats' FFT frames on every core but one (the output keeps its own), the same beats as one thread finds.
void spread(size_t n, const std::function<void(size_t)>& fn) {
    const size_t cores = std::max(1u, std::thread::hardware_concurrency());
    const size_t nt = std::max<size_t>(1, std::min<size_t>(cores > 2 ? cores - 1 : 1, n / 64));
    if (nt <= 1) {
        for (size_t i = 0; i < n; ++i) fn(i);
        return;
    }
    std::vector<std::thread> pool;
    for (size_t t = 0; t < nt; ++t)
        pool.emplace_back([&, t] {
            for (size_t i = n * t / nt, e = n * (t + 1) / nt; i < e; ++i) fn(i);
        });
    for (auto& th : pool) th.join();
}
}  // namespace

AnalyzeOut analyzeFile(const fs::path& file, const std::string& what, int ch) {
    static std::once_flag once;
    std::call_once(once, [] { daw::media::setParallelFor(spread); });
    AnalyzeOut out;
    Decoded d;
    bool ok = false;
    try {
        ok = decode(file, d);
    } catch (...) {
    }
    if (!ok || d.channels < 1) {
        out.error = "the file can't be read";
        return out;
    }
    out.frames = d.frames;
    const size_t n = size_t(d.frames), chans = size_t(d.channels);
    if (what == "levels") {
        out.levels.assign((n + kLevelBlock - 1) / kLevelBlock, 0.0f);
        for (size_t c = 0; c < chans; ++c) {
            if (ch >= 0 && size_t(ch) < chans && c != size_t(ch)) continue;
            const float* x = d.data() + c * n;
            for (size_t b = 0; b < out.levels.size(); ++b) {
                float m = out.levels[b];
                for (size_t i = b * kLevelBlock, e = std::min(n, i + kLevelBlock); i < e; ++i) m = std::max(m, std::fabs(x[i]));
                out.levels[b] = m;
            }
        }
        return out;
    }
    if (what != "beats" && what != "hits") {
        out.error = "unknown analysis";
        return out;
    }
    // Interleaved, as the page's worker hands them over.
    std::vector<float> inter(n * chans);
    for (size_t i = 0; i < n; ++i)
        for (size_t c = 0; c < chans; ++c) inter[i * chans + c] = d.data()[c * n + i];
    d = Decoded{};  // only the interleaved copy from here
    if (what == "hits") {
        out.at = daw::media::findHits(inter.data(), n, uint32_t(chans), uint32_t(kRate));
        return out;
    }
    auto g = daw::media::findBeats(inter.data(), n, uint32_t(chans), uint32_t(kRate), 4);
    out.at = std::move(g.beats);
    out.bpm = g.bpm;
    out.downbeat = g.downbeat;
    out.confidence = g.confidence;
    return out;
}

}  // namespace bridge
