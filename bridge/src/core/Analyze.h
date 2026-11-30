// Audio analysis made in the app (Leo 2026-11-30, rec 11): what the page's
// stretch worker and Strip Silence find in a project's file, found here from
// the file in the project's Audio Files with the same C++ (daw::media), but
// natively and on every core, without the page holding the whole file:
//
//   beats   Auto-Warp's beat grid (findBeats, 4 to a bar): frames, tempo,
//           which beat starts bar 1, how sure (web/src/arrange/warp.ts BeatGrid)
//   hits    transients and soft hits (findHits): Separate at Transients,
//           Quantize Audio, warp marker snaps, Find Loop's bar lines
//   levels  the loudest sample of every 128 frames, of one channel or all
//           (web/src/arrange/strip.ts levels): Strip Silence
//
// All at 48 kHz, as the page decodes. Find Loop's own ranking stays in the page
// (loops.ts, also `togeda loop`), fed the beats and hits found here.
#pragma once

#include <cstdint>
#include <string>
#include <vector>

#include "Util.h"

namespace bridge {

struct AnalyzeOut {
    std::string error;  // empty: found
    int64_t frames = 0;  // the file's length at 48 kHz
    std::vector<uint32_t> at;  // beats or hits, in frames
    double bpm = 0, confidence = 0;
    uint32_t downbeat = 0;
    std::vector<float> levels;  // levels: one a 128 frames
};

// `what`: "beats", "hits" or "levels"; ch: levels of this channel only (-1: all).
AnalyzeOut analyzeFile(const fs::path& file, const std::string& what, int ch);

}  // namespace bridge
