// To Share made in the app with AVFoundation (services/ShareVideo.h, services/ShareVideo.mm).
#pragma once
#include <atomic>
#include <functional>
#include <string>

#include "ShareVideo.h"

namespace bridge {
// Writes j.out; "" when done, else why not ("cancelled" when `cancel` was set). Runs on the export's thread.
std::string macShareVideo(const ShareVideoJob& j, const std::function<void(double)>& progress, const std::atomic<bool>& cancel);
}  // namespace bridge
