// Picture and video on Linux with the person's own `ffmpeg` and `ffprobe` programs (the Mac: AVFoundation,
// services/ReadPicture.mm, ShareVideo.mm, M4a.cpp). Run as separate programs over pipes, never linked or loaded:
// Togeda takes permissive licences only and FFmpeg is LGPL or GPL. TOGEDA_FFMPEG / TOGEDA_FFPROBE name other copies;
// else they come from PATH. When ffmpeg isn't installed each says so ("install ffmpeg").
#pragma once
#include <atomic>
#include <functional>
#include <string>

#include "PictureRead.h"
#include "ShareVideo.h"

namespace bridge {
// Platform::pictureCells: cut marks, fingerprints and the guide track's frames.
std::string ffPictureCells(const std::string& movie, double from, double to, const std::function<void(double t, const uint8_t* rgb)>& frame,
                           const std::function<void(double)>& progress, const std::atomic<bool>& cancel);
// Platform::shareVideo: Export Video, To Share and Share Copy (H.264 with the person's libx264 or OpenH264, AAC).
std::string ffShareVideo(const ShareVideoJob& j, const std::function<void(double)>& progress, const std::atomic<bool>& cancel);
// Platform::m4a: the mix's AAC copy at 256 kbps (FFmpeg's own AAC encoder).
std::string ffM4a(const std::string& wav, const std::string& m4a);
}  // namespace bridge
