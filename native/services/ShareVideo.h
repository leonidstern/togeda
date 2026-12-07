// Export Video, To Share, made in the app (Leo 2026-11-30, "do 1 and 3 do more native"): the picture from the
// project folder's Picture decoded, scaled, the timecode burnt in and encoded again as H.264, the mix (made in
// the app too, NativeExport.h) as AAC at 256 kbps, into one .mp4, with the platform's own codecs (the Mac:
// AVFoundation, services/ShareVideo.mm) instead of the page's WebCodecs (web/src/arrange/video-worker.ts (deleted with the web editor) share,
// whose look and frame rules it follows: frame N of the file is frame first + N of the picture, a frame the
// file skips repeats the one before, keyframes every two seconds).
#pragma once
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <string>

namespace bridge {

struct ShareVideoJob {
    std::string picture;  // the picture file (the project folder's Picture)
    std::string wav;      // the mix for it, 32-bit float, exactly the stretch's length; empty: the picture only (Share Copy)
    std::string out;      // the .mp4 to write
    int64_t first = 0, count = 0;  // the picture's frames [first, first + count), counted from its first frame; 0: all
    double fps = 24;
    int w = 1920, h = 1080, bitrate = 8000000;
    double keySecs = 2;   // a keyframe this often (Share Copy: each second, so seeking is quick)
    // Burn-in: the first frame's timecode (a frame count at fps, drop frame or not), at the top or bottom, small,
    // medium or large (0, 1, 2); none when !burn.
    bool burn = false;
    int64_t tcStart = 0;
    bool df = false, top = false;
    int size = 1;
    // A cut list instead of a picture file (agent video pick 1, Leo 2026-12-01): its plan (services/CutRender.h readCutPlan,
    // every file a full path in the project's Picture), its stretches ([{from, to, key}]) and where each is kept.
    std::string cutPlan, cutSegments, cutCache;
};

// HH:MM:SS:FF (HH:MM:SS;FF in drop frame) for a frame count, as web/src/arrange/timecode.ts framesToTc.
inline std::string timecode(int64_t frames, double fps, bool df) {
    const int64_t n = int64_t(std::lround(fps)), day = n * 86400;
    const bool drop = df && n % 30 == 0 && std::fabs(fps - double(n)) > 0.01;  // 29.97 and 59.94 only
    int64_t f = frames;
    if (drop) {
        const int64_t d0 = (n / 30) * 2, per10 = n * 600 - d0 * 9, per1 = n * 60 - d0, cycle = per10 * 144;
        f = ((f % cycle) + cycle) % cycle;
        const int64_t d = f / per10, m = f % per10;
        f += d0 * 9 * d + (m > d0 ? d0 * ((m - d0) / per1) : 0);
    }
    f = ((f % day) + day) % day;
    char out[24];
    std::snprintf(out, sizeof out, "%02d:%02d:%02d%c%02d", int(f / (n * 3600)), int(f / (n * 60) % 60), int(f / n % 60), drop ? ';' : ':', int(f % n));
    return out;
}

}  // namespace bridge
