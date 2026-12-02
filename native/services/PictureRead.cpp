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

}  // namespace bridge
