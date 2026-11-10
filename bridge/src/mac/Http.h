// The app's uploader sends through NSURLSession (core/Uploads.h, cloud upload
// pick 6): the Mac's proxies, certificates and VPNs apply, and in Low Data
// Mode nothing goes (originals wait; the window's quick copies still go).
#pragma once

#include "Uploads.h"

namespace bridge {
HttpResult macHttp(const HttpRequest& r);
}
