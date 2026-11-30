#include "PictureRead.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <deque>

namespace bridge {

std::string scanPicture(const PictureCells& cells, const std::string& movie, bool findCuts, double from, double to, PictureScan& out,
                        const std::function<void(double)>& progress, const std::atomic<bool>& cancel) {
    constexpr int BINS = 16, N = kCellsW * kCellsH;
    out = {};
    std::vector<float> prev, hist(BINS * 3);
    std::deque<double> recent;
    double lastCut = -1e300;
    const std::string error = cells(movie, from, to, [&](double t, const uint8_t* rgb) {
        // The fingerprint: each 2×2 block's brightness, as the window's printer.
        const size_t o = out.data.size();
        out.at.push_back(t);
        out.data.resize(o + kPrint);
        for (int y = 0; y < kPrintH; ++y)
            for (int x = 0; x < kPrintW; ++x) {
                double sum = 0;
                for (int dy = 0; dy < 2; ++dy)
                    for (int dx = 0; dx < 2; ++dx) {
                        const uint8_t* p = rgb + ((y * 2 + dy) * kCellsW + x * 2 + dx) * 3;
                        sum += p[0] * 0.299 + p[1] * 0.587 + p[2] * 0.114;
                    }
                out.data[o + size_t(y * kPrintW + x)] = uint8_t(std::lround(sum / 4));
            }
        if (!findCuts) return;
        std::fill(hist.begin(), hist.end(), 0.0f);
        for (int i = 0; i < N; ++i)
            for (int c = 0; c < 3; ++c) hist[size_t(c * BINS + (rgb[i * 3 + c] >> 4))] += 1;
        if (!prev.empty()) {
            double d = 0;
            for (size_t i = 0; i < hist.size(); ++i) d += std::fabs(hist[i] - prev[i]);
            d /= 2.0 * 3 * N;  // 0: same colours, 1: none in common
            double usual = 0;
            for (double v : recent) usual += v;
            usual = recent.empty() ? 0 : usual / double(recent.size());
            if (d > 0.3 && d > 3 * usual + 0.05 && t - lastCut >= 0.5) {
                if (t > 0) out.cuts.push_back(t);
                lastCut = t;
            }
            recent.push_back(d);
            if (recent.size() > 8) recent.pop_front();
        }
        prev = hist;
    }, progress, cancel);
    if (error.empty() && cancel.load()) return "cancelled";
    if (error.empty() && out.at.empty()) return "no frames the computer can read";
    return error;
}

bool writePrints(const PictureScan& scan, const fs::path& file) {
    FILE* f = openFile(file, "wb");
    if (!f) return false;
    bool ok = true;
    for (size_t i = 0; i < scan.at.size() && ok; ++i) {
        const double t = scan.at[i];
        ok = std::fwrite(&t, sizeof t, 1, f) == 1 && std::fwrite(scan.data.data() + i * kPrint, 1, kPrint, f) == size_t(kPrint);
    }
    return std::fclose(f) == 0 && ok;
}

namespace {
void put32(uint8_t* p, uint32_t v) {
    for (int i = 0; i < 4; ++i) p[i] = uint8_t(v >> (8 * i));
}
}  // namespace

GuideOut readGuide(const PictureSound& sound, const std::string& movie, const fs::path& wav, const std::function<void(double)>& progress,
                   const std::atomic<bool>& cancel) {
    GuideOut out;
    FILE* f = openFile(wav, "wb");
    if (!f) return out.error = "can't write the guide track", out;
    uint8_t head[44] = {};
    std::fwrite(head, 1, sizeof head, f);  // filled in at the end
    bool failed = false;
    std::vector<uint8_t> buf;
    const auto write = [&](const float* x, int64_t frames) {
        buf.resize(size_t(frames) * size_t(out.channels) * 3);
        uint8_t* p = buf.data();
        for (int64_t i = 0; i < frames * out.channels; ++i) {
            const float v = x ? x[i] : 0.0f;
            const int32_t s = int32_t(std::lround(double(std::clamp(v, -1.0f, 1.0f)) * 8388607.0));
            *p++ = uint8_t(s), *p++ = uint8_t(s >> 8), *p++ = uint8_t(s >> 16);
        }
        if (std::fwrite(buf.data(), 1, buf.size(), f) != buf.size()) failed = true;
        out.frames += frames;
    };
    out.error = sound(movie, [&](int rate, int channels) { out.rate = rate, out.channels = std::clamp(channels, 1, 8); },
                      [&](double t, const float* x, int64_t frames) {
                          if (out.rate <= 0 || frames <= 0 || failed) return;
                          // Sound before the first frame is left out; a gap (a sound that starts later) is silence.
                          int64_t at = int64_t(std::llround(t * out.rate)), skip = 0;
                          if (at < out.frames) skip = std::min(frames, out.frames - at), at = out.frames;
                          for (int64_t gap = at - out.frames; gap > 0;) {
                              const int64_t n = std::min<int64_t>(gap, 48000);
                              write(nullptr, n);
                              gap -= n;
                          }
                          if (skip < frames) write(x + skip * out.channels, frames - skip);
                      },
                      progress, cancel);
    if (out.error.empty() && failed) out.error = "couldn't write the guide track: is the disk full?";
    if (out.error.empty() && (out.rate <= 0 || out.frames == 0)) out.error = "none";
    const uint64_t bytes = uint64_t(out.frames) * uint64_t(std::max(1, out.channels)) * 3;
    if (out.error.empty() && bytes > 0xffffffffull - 36) out.error = "the guide track is too long for one WAV file (4 GB)";
    const uint32_t data = uint32_t(std::min<uint64_t>(bytes, 0xffffffffu - 36));
    std::memcpy(head, "RIFF", 4), put32(head + 4, 36 + data), std::memcpy(head + 8, "WAVEfmt ", 8);
    put32(head + 16, 16), head[20] = 1, head[22] = uint8_t(out.channels), put32(head + 24, uint32_t(out.rate));
    put32(head + 28, uint32_t(out.rate * out.channels * 3)), head[32] = uint8_t(out.channels * 3), head[34] = 24;
    std::memcpy(head + 36, "data", 4), put32(head + 40, data);
    std::fseek(f, 0, SEEK_SET);
    std::fwrite(head, 1, sizeof head, f);
    if (std::fclose(f) != 0 && out.error.empty()) out.error = "couldn't write the guide track";
    if (!out.error.empty()) {
        std::error_code ec;
        fs::remove(wav, ec);
    }
    return out;
}

}  // namespace bridge
