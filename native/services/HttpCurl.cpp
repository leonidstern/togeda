#include "HttpCurl.h"

#include <curl/curl.h>

#include <cstdio>
#include <fstream>
#include <mutex>

namespace bridge {

namespace {

void globalInit() {
    static std::once_flag once;
    std::call_once(once, [] { curl_global_init(CURL_GLOBAL_DEFAULT); });
}

size_t toString(char* p, size_t size, size_t n, void* out) {
    static_cast<std::string*>(out)->append(p, size * n);
    return size * n;
}

struct Watch {
    const HttpRequest* r;
};

int onProgress(void* ctx, curl_off_t, curl_off_t, curl_off_t, curl_off_t ulnow) {
    const HttpRequest& r = *static_cast<Watch*>(ctx)->r;
    if (r.cancel && r.cancel->load()) return 1;  // stops the transfer: CURLE_ABORTED_BY_CALLBACK
    if (r.progress && ulnow > 0) r.progress(uint64_t(ulnow));
    return 0;
}

// The request's body: its text, or a part of at most 16 MB of a file (a single PUT or one multipart part).
bool body(const HttpRequest& r, std::string& out) {
    if (r.file.empty()) {
        out = r.body;
        return true;
    }
    out.assign(size_t(r.length), '\0');
    std::ifstream in(r.file, std::ios::binary);
    in.seekg(std::streamoff(r.offset));
    in.read(out.data(), std::streamsize(out.size()));
    return uint64_t(in.gcount()) == r.length;
}

// One handle a thread, so its connections are used again (uploads go part after part on their threads).
CURL* handle() {
    globalInit();
    thread_local struct Own {
        CURL* h = curl_easy_init();
        ~Own() {
            if (h) curl_easy_cleanup(h);
        }
    } own;
    if (own.h) curl_easy_reset(own.h);
    return own.h;
}

// Which protocols a handle may use (and follow to): the string option since curl 7.85, the bit mask before
// (Ubuntu 22.04's 7.81).
void protocols(CURL* h, bool httpsOnly) {
#if LIBCURL_VERSION_NUM >= 0x075500
    curl_easy_setopt(h, CURLOPT_PROTOCOLS_STR, httpsOnly ? "https" : "http,https");
    curl_easy_setopt(h, CURLOPT_REDIR_PROTOCOLS_STR, "https");
#else
    curl_easy_setopt(h, CURLOPT_PROTOCOLS, httpsOnly ? long(CURLPROTO_HTTPS) : long(CURLPROTO_HTTP | CURLPROTO_HTTPS));
    curl_easy_setopt(h, CURLOPT_REDIR_PROTOCOLS, long(CURLPROTO_HTTPS));
#endif
}

}  // namespace

HttpResult curlHttp(const HttpRequest& r) {
    HttpResult res;
    std::string data;
    if (!body(r, data)) return res.error = "the file can't be read", res;
    CURL* h = handle();
    if (!h) return res.error = "the network library didn't start", res;
    curl_easy_setopt(h, CURLOPT_URL, r.url.c_str());
    protocols(h, false);
    curl_easy_setopt(h, CURLOPT_NOSIGNAL, 1L);
    if (r.method == "GET" && data.empty()) {
        curl_easy_setopt(h, CURLOPT_HTTPGET, 1L);
    } else if (r.method == "HEAD") {
        curl_easy_setopt(h, CURLOPT_NOBODY, 1L);
    } else {
        // A body for any method (PUT, POST, PATCH, DELETE): sent as it is, no form encoding.
        curl_easy_setopt(h, CURLOPT_POSTFIELDSIZE_LARGE, curl_off_t(data.size()));
        curl_easy_setopt(h, CURLOPT_POSTFIELDS, data.data());
        if (r.method != "POST") curl_easy_setopt(h, CURLOPT_CUSTOMREQUEST, r.method.c_str());
    }
    curl_slist* headers = nullptr;
    for (const auto& [k, v] : r.headers) headers = curl_slist_append(headers, (k + ": " + v).c_str());
    // No "Expect: 100-continue" wait before each part.
    headers = curl_slist_append(headers, "Expect:");
    curl_easy_setopt(h, CURLOPT_HTTPHEADER, headers);
    std::string got;
    curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, toString);
    curl_easy_setopt(h, CURLOPT_WRITEDATA, &got);
    Watch watch{&r};
    curl_easy_setopt(h, CURLOPT_NOPROGRESS, 0L);
    curl_easy_setopt(h, CURLOPT_XFERINFOFUNCTION, onProgress);
    curl_easy_setopt(h, CURLOPT_XFERINFODATA, &watch);
    // As the Mac's 60 s: a connection that takes longer, or a minute with nothing moving, fails.
    curl_easy_setopt(h, CURLOPT_CONNECTTIMEOUT, 60L);
    curl_easy_setopt(h, CURLOPT_LOW_SPEED_LIMIT, 1L);
    curl_easy_setopt(h, CURLOPT_LOW_SPEED_TIME, 60L);
    char why[CURL_ERROR_SIZE] = {0};
    curl_easy_setopt(h, CURLOPT_ERRORBUFFER, why);
    const CURLcode rc = curl_easy_perform(h);
    long status = 0;
    curl_easy_getinfo(h, CURLINFO_RESPONSE_CODE, &status);
    curl_slist_free_all(headers);
    res.status = int(status);
    res.body = std::move(got);
    if (rc == CURLE_ABORTED_BY_CALLBACK) res.error = "cancelled";
    else if (rc != CURLE_OK) res.error = why[0] ? why : curl_easy_strerror(rc);  // also with a status, as the Mac's
    return res;
}

std::string curlDownload(const std::string& url, const std::string& dest) {
    if (url.rfind("https://", 0) != 0) return "not an https address";
    globalInit();
    CURL* h = curl_easy_init();
    if (!h) return "the network library didn't start";
    // Written beside and moved into place once whole, as the Mac's.
    const std::string part = dest + ".part";
    FILE* f = std::fopen(part.c_str(), "wb");
    if (!f) {
        curl_easy_cleanup(h);
        return "couldn't write " + part;
    }
    curl_easy_setopt(h, CURLOPT_URL, url.c_str());
    protocols(h, true);
    curl_easy_setopt(h, CURLOPT_FOLLOWLOCATION, 1L);
    curl_easy_setopt(h, CURLOPT_MAXREDIRS, 10L);
    curl_easy_setopt(h, CURLOPT_NOSIGNAL, 1L);
    curl_easy_setopt(h, CURLOPT_WRITEDATA, f);  // curl's own fwrite
    curl_easy_setopt(h, CURLOPT_CONNECTTIMEOUT, 60L);
    curl_easy_setopt(h, CURLOPT_LOW_SPEED_LIMIT, 1L);
    curl_easy_setopt(h, CURLOPT_LOW_SPEED_TIME, 60L);
    curl_easy_setopt(h, CURLOPT_TIMEOUT, 6L * 3600L);
    char why[CURL_ERROR_SIZE] = {0};
    curl_easy_setopt(h, CURLOPT_ERRORBUFFER, why);
    const CURLcode rc = curl_easy_perform(h);
    long status = 0;
    curl_easy_getinfo(h, CURLINFO_RESPONSE_CODE, &status);
    curl_easy_cleanup(h);
    const bool written = std::fclose(f) == 0;
    std::string error;
    if (rc != CURLE_OK) error = why[0] ? why : curl_easy_strerror(rc);
    else if (status < 200 || status >= 300) error = "the site answered " + std::to_string(status);
    else if (!written || std::rename(part.c_str(), dest.c_str()) != 0) error = "couldn't keep the file";
    if (!error.empty()) std::remove(part.c_str());
    return error;
}

}  // namespace bridge
