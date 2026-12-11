// The app's uploader and link downloads through libcurl off a Mac (the Mac's are NSURLSession, services/Http.h):
// https with the system's certificates and the usual proxy variables (https_proxy, no_proxy).
#pragma once

#include <string>

#include "Uploads.h"

namespace bridge {
// Sends a request and waits, as macHttp: upload progress, the caller's cancel, at most a minute without bytes moving.
HttpResult curlHttp(const HttpRequest& r);
// An https address to `dest` (services/Bridge.h Platform::download): "" when it's there, else why not.
std::string curlDownload(const std::string& url, const std::string& dest);
}  // namespace bridge
