// The picture's frames and sound read with AVFoundation (services/PictureRead.h, services/ReadPicture.mm).
#pragma once
#include "PictureRead.h"

namespace bridge {
// Platform::pictureCells and pictureSound on a Mac: any file the Mac plays (ProRes, HEVC, H.264 .mov and .mp4).
std::string macPictureCells(const std::string& movie, double from, double to, const std::function<void(double t, const uint8_t* rgb)>& frame,
                            const std::function<void(double)>& progress, const std::atomic<bool>& cancel);
std::string macPictureSound(const std::string& movie, const std::function<void(int rate, int channels)>& format,
                            const std::function<void(double t, const float* x, int64_t frames)>& sound, const std::function<void(double)>& progress,
                            const std::atomic<bool>& cancel);
}  // namespace bridge
