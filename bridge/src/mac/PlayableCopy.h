// Make Playable Copy… (Leo 2026-11-29, rec 11 of the picture pins page): an H.264 copy of a video the
// Togeda window can't play (ProRes, DNx, HEVC 10-bit and the like) with Apple's AVFoundation.
#pragma once
#include <functional>
#include <string>

namespace bridge {
// Asks for the video (an open panel, so the app has its path), then writes `<dir>/<name> (H.264).mov`
// with the same frames, frame rate and timecode track. `done(path, error)` on the main thread: a path
// when written, "" with no error when the person canceled. `progress(0..1)` on the main thread too.
void macPlayableCopy(const std::string& dir, std::function<void(double)> progress,
                     std::function<void(std::string path, std::string error)> done);
}  // namespace bridge
