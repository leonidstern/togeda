// The picture's frames read with AVFoundation (services/PictureRead.h, services/ReadPicture.mm).
#pragma once
#include "PictureRead.h"

namespace bridge {
// Platform::pictureCells on a Mac: any file the Mac plays (ProRes, HEVC, H.264 .mov and .mp4).
std::string macPictureCells(const std::string& movie, double from, double to, const std::function<void(double t, const uint8_t* rgb)>& frame,
                            const std::function<void(double)>& progress, const std::atomic<bool>& cancel);
}  // namespace bridge
