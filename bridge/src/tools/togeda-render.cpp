// togeda-render: a project's mix with no app and no window (headless
// agents, Leo 2026-11-28; web/scripts/headless/togeda.ts `bounce`). The same
// native engine the Togeda window plays through (core/NativeEngine.h), run
// faster than real time into a WAV.
//
//   togeda-render <snapshot.esn1> <sources.tsv> <frames> <out.wav>
//
// sources.tsv: one line per engine source, "<id>\t<sha256>\t<file>". The
// snapshot is what the page sends the engine (ESN1). Writes 24-bit stereo
// 48 kHz and prints one JSON line: frames, seconds, LUFS, true peak, sample
// peak, missing files. Plug-ins aren't played (dry): exit code 0 anyway.
#include <chrono>
#include <cmath>
#include <cstdio>
#include <fstream>
#include <map>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

#include "NativeEngine.h"
#include "daw/export.h"

using namespace bridge;

namespace {

std::vector<uint8_t> readAll(const char* path) {
    std::ifstream f(path, std::ios::binary);
    return std::vector<uint8_t>((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
}

void put(std::vector<uint8_t>& b, uint32_t v, int bytes) {
    for (int i = 0; i < bytes; ++i) b.push_back(uint8_t(v >> (8 * i)));
}

bool writeWav(const char* path, const std::vector<float>& l, const std::vector<float>& r) {
    const uint32_t frames = uint32_t(l.size()), data = frames * 6;
    std::vector<uint8_t> b;
    b.reserve(44 + data);
    b.insert(b.end(), {'R', 'I', 'F', 'F'});
    put(b, 36 + data, 4);
    b.insert(b.end(), {'W', 'A', 'V', 'E', 'f', 'm', 't', ' '});
    put(b, 16, 4), put(b, 1, 2), put(b, 2, 2), put(b, NativeEngine::kRate, 4), put(b, NativeEngine::kRate * 6, 4), put(b, 6, 2), put(b, 24, 2);
    b.insert(b.end(), {'d', 'a', 't', 'a'});
    put(b, data, 4);
    for (uint32_t i = 0; i < frames; ++i)
        for (float s : {l[i], r[i]}) {
            const double c = std::max(-1.0, std::min(1.0, double(s)));
            put(b, uint32_t(int32_t(std::lround(c * 8388607.0))), 3);
        }
    std::ofstream f(path, std::ios::binary);
    f.write(reinterpret_cast<const char*>(b.data()), std::streamsize(b.size()));
    return bool(f);
}

std::string esc(const std::string& s) {
    std::string o;
    for (char c : s) o += (c == '"' || c == '\\') ? std::string("\\") + c : std::string(1, c);
    return o;
}

}  // namespace

int main(int argc, char** argv) {
    if (argc != 5) {
        std::fprintf(stderr, "usage: togeda-render <snapshot.esn1> <sources.tsv> <frames> <out.wav>\n");
        return 1;
    }
    const auto snap = readAll(argv[1]);
    std::vector<std::pair<int, std::string>> sources;
    std::map<std::string, fs::path> where;
    {
        std::ifstream f(argv[2]);
        for (std::string line; std::getline(f, line);) {
            std::istringstream in(line);
            std::string id, hash, path;
            if (!std::getline(in, id, '\t') || !std::getline(in, hash, '\t') || !std::getline(in, path)) continue;
            sources.emplace_back(std::stoi(id), hash);
            where[hash] = path;
        }
    }
    const long long frames = std::atoll(argv[3]);
    NativeEngine engine([&](const std::string& h) -> fs::path {
        auto it = where.find(h);
        return it != where.end() && fs::exists(it->second) ? it->second : fs::path();
    });
    if (!engine.setSong(snap, sources)) {
        std::printf("{\"error\":\"not a snapshot\"}\n");
        return 2;
    }
    // Every file decoded (or reported missing) before the first sample.
    std::vector<std::string> missing;
    size_t present = 0;
    for (const auto& [h, p] : where) present += fs::exists(p) ? 1 : 0;
    for (int i = 0; i < 6000 && engine.held() < present; ++i) {
        for (auto& m : engine.take().missing) missing.push_back(m);
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    for (auto& m : engine.take().missing) missing.push_back(m);
    for (const auto& [h, p] : where)
        if (!fs::exists(p)) missing.push_back(h);

    engine.setDeclick(false);  // the first sample at full level, as the page's export
    engine.play(0);
    std::vector<float> l(size_t(std::max(0LL, frames))), r(l.size());
    daw::LoudnessMeter meter(NativeEngine::kRate);
    constexpr int kBlock = 1024;
    for (long long at = 0; at < frames; at += kBlock) {
        const int n = int(std::min<long long>(kBlock, frames - at));
        engine.render(l.data() + at, r.data() + at, n);
        meter.add(l.data() + at, r.data() + at, n);
    }
    engine.stop();
    if (!writeWav(argv[4], l, r)) {
        std::printf("{\"error\":\"can't write %s\"}\n", esc(argv[4]).c_str());
        return 1;
    }
    auto num = [](double v) { return std::isfinite(v) ? std::to_string(std::round(v * 10) / 10) : std::string("null"); };
    std::string miss;
    for (auto& m : missing) miss += (miss.empty() ? "\"" : ",\"") + esc(m) + "\"";
    std::printf("{\"frames\":%lld,\"seconds\":%.3f,\"lufs\":%s,\"truePeak\":%s,\"samplePeak\":%s,\"missing\":[%s]}\n", frames,
                double(frames) / NativeEngine::kRate, num(meter.integrated()).c_str(), num(meter.truePeakDb()).c_str(),
                num(meter.samplePeakDb()).c_str(), miss.c_str());
    return 0;
}
