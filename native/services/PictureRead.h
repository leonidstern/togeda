// Picture reading made in the app (Leo 2026-11-30, rec 6 of "what else can do native"): the Togeda window's
// cut marks and frame fingerprints (Conform) read from the picture file by the platform's own
// decoders (the Mac: AVFoundation, services/ReadPicture.mm) instead of the page's WebCodecs, so an editor's ProRes
// .mov, HEVC or any file the Mac plays works, and a long film reads at the hardware decoder's speed. What is
// found follows web/src/arrange/video-worker.ts (deleted with the web editor) (cuts, printer); togeda-picture (agents) uses this code too:
//
//   - each frame is 32×18 cells (each the mean of its pixels), at its play time (edits applied);
//   - its fingerprint: 16×9 brightness, each the mean of a 2×2 block (luma 0.299, 0.587, 0.114);
//   - a cut: its colours (16 bins a channel) differ from the frame before by more than 0.3, and three times
//     more than the 8 frames before differed (plus 0.05), at least half a second after the last cut;
#pragma once

#include <atomic>
#include <cstdint>
#include <functional>
#include <string>
#include <vector>

#include "Util.h"

namespace bridge {

constexpr int kCellsW = 32, kCellsH = 18, kPrintW = 16, kPrintH = 9, kPrint = kPrintW * kPrintH;

// The platform's decoder (Platform::pictureCells). Each runs on the calling thread and returns ""
// when read, else why not ("cancelled" once `cancel` is set).
//   cells: every frame playing in seconds [from, to) of the movie (to <= 0: to the end), as 32×18 RGB cells (3
//          bytes each, row by row), with its play time in seconds.
using PictureCells = std::function<std::string(const std::string& movie, double from, double to,
                                               const std::function<void(double t, const uint8_t* rgb)>& frame,
                                               const std::function<void(double)>& progress, const std::atomic<bool>& cancel)>;

struct PictureScan {
    std::vector<double> cuts;  // seconds of play time, after 0
    std::vector<double> at;    // each frame's play time
    std::vector<uint8_t> data; // kPrint bytes a frame
};

// Finds cuts (when `cuts`) and every frame's fingerprint in seconds [from, to) of the movie.
std::string scanPicture(const PictureCells& cells, const std::string& movie, bool cuts, double from, double to, PictureScan& out,
                        const std::function<void(double)>& progress, const std::atomic<bool>& cancel);

// The fingerprints as togeda-picture --prints writes them: per frame its second (float64, little-endian), then
// its kPrint bytes.
bool writePrints(const PictureScan& scan, const fs::path& file);

}  // namespace bridge
