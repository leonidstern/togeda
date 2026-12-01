// The app's uploader sends through NSURLSession (services/Uploads.h, cloud upload
// pick 6): the Mac's proxies, certificates and VPNs apply, and in Low Data
// Mode nothing goes (originals wait; the window's quick copies still go).
#pragma once

#include "Uploads.h"

#include <string>

namespace bridge {
HttpResult macHttp(const HttpRequest& r);
// A video from a link (https) to `dest` (services/Bridge.h Platform::download).
std::string macDownload(const std::string& url, const std::string& dest);
}
