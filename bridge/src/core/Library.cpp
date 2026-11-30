// Spectrasonics libraries for preset surfing: see Library.h.
#include "Library.h"

#include <algorithm>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <map>
#include <mutex>
#include <regex>

#ifdef __APPLE__
#include <CoreFoundation/CoreFoundation.h>
#endif

namespace fs = std::filesystem;

namespace library {
namespace {

/** A path as UTF-8 (C++20's u8string is char8_t). */
std::string utf8(const fs::path& p) { const auto u = p.u8string(); return std::string(u.begin(), u.end()); }

std::string unXml(const std::string& t) {
    std::string out;
    out.reserve(t.size());
    for (size_t i = 0; i < t.size(); ++i) {
        if (t[i] != '&') { out += t[i]; continue; }
        const size_t semi = t.find(';', i);
        if (semi == std::string::npos || semi - i > 8) { out += t[i]; continue; }
        const std::string e = t.substr(i + 1, semi - i - 1);
        std::string rep;
        if (e == "amp") rep = "&";
        else if (e == "lt") rep = "<";
        else if (e == "gt") rep = ">";
        else if (e == "quot") rep = "\"";
        else if (e == "apos") rep = "'";
        else if (e.size() > 1 && e[0] == '#' && std::all_of(e.begin() + 1, e.end(), ::isdigit)) {
            // A code point, written as UTF-8.
            const unsigned long c = std::strtoul(e.c_str() + 1, nullptr, 10);
            if (c < 0x80) rep += char(c);
            else if (c < 0x800) { rep += char(0xC0 | (c >> 6)); rep += char(0x80 | (c & 0x3F)); }
            else if (c < 0x10000) { rep += char(0xE0 | (c >> 12)); rep += char(0x80 | ((c >> 6) & 0x3F)); rep += char(0x80 | (c & 0x3F)); }
            else { rep += char(0xF0 | (c >> 18)); rep += char(0x80 | ((c >> 12) & 0x3F)); rep += char(0x80 | ((c >> 6) & 0x3F)); rep += char(0x80 | (c & 0x3F)); }
        } else { out += t[i]; continue; }
        out += rep;
        i = semi;
    }
    return out;
}

/** Where Spectrasonics keeps STEAM: the person's own Library first, then the computer's. TOGEDA_STEAM for tests. */
std::vector<fs::path> roots() {
    std::vector<fs::path> out;
    if (const char* t = std::getenv("TOGEDA_STEAM"); t && *t) { out.push_back(fs::u8path(t)); return out; }
    if (const char* h = std::getenv("HOME"); h && *h) out.push_back(fs::u8path(h) / "Library/Application Support/Spectrasonics/STEAM");
    out.push_back("/Library/Application Support/Spectrasonics/STEAM");
    return out;
}

/** One .db's file table: read until </FileSystem> in 4 MB steps (a .db can be gigabytes). */
void readTable(const fs::path& db, std::vector<Patch>& out) {
    std::ifstream f(db, std::ios::binary);
    if (!f) return;
    std::string head;
    size_t end = std::string::npos;
    constexpr size_t kStep = 4u << 20;
    while (end == std::string::npos && head.size() < (256u << 20)) {
        const size_t had = head.size();
        head.resize(had + kStep);
        f.read(head.data() + had, std::streamsize(kStep));
        head.resize(had + size_t(f.gcount()));
        if (head.size() == had) break;
        end = head.find("</FileSystem>", had >= 13 ? had - 13 : 0);
    }
    if (end == std::string::npos || head.compare(0, 12, "<FileSystem>") != 0) return;
    const uint64_t bodyAt = end + std::string("</FileSystem>").size() + 1;
    std::string base = utf8(db.filename());
    base = base.substr(0, base.size() - 3);  // without ".db"
    std::vector<std::string> stack;
    static const std::regex tag(R"re(<DIR name="([^"]*)">|</DIR>|<FILE name="([^"]*)" offset="(\d+)" size="(\d+)")re");
    static const std::regex ext(R"(\.prt_[a-z]+$)");
    const auto table = std::string_view(head).substr(0, end);
    for (std::cregex_iterator it(table.data(), table.data() + table.size(), tag), stop; it != stop; ++it) {
        const auto& m = *it;
        if (m[1].matched) { stack.push_back(m[1].str()); continue; }
        if (!m[2].matched) { if (!stack.empty()) stack.pop_back(); continue; }
        const std::string file = m[2].str();
        std::smatch e;
        if (!std::regex_search(file, e, ext)) continue;
        std::string folder = base;
        for (const auto& d : stack) folder += "/" + d;
        out.push_back({unXml(folder), unXml(file.substr(0, size_t(e.position(0)))), utf8(db),
                       bodyAt + std::stoull(m[3].str()), std::stoull(m[4].str())});
    }
}

std::mutex cacheMutex;
std::map<std::string, std::shared_ptr<const std::vector<Patch>>> cache;

}  // namespace

bool known(const std::string& product) { return product == "Omnisphere" || product == "Keyscape" || product == "Trilian"; }

std::shared_ptr<const std::vector<Patch>> patches(const std::string& product) {
    if (!known(product)) return std::make_shared<const std::vector<Patch>>();
    {
        std::lock_guard<std::mutex> lock(cacheMutex);
        if (auto it = cache.find(product); it != cache.end()) return it->second;
    }
    auto out = std::make_shared<std::vector<Patch>>();
    for (const auto& r : roots()) {
        const fs::path dir = r / product / "Settings Library" / "Patches";
        std::error_code ec;
        if (!fs::is_directory(dir, ec)) continue;
        std::vector<fs::path> dbs;
        for (fs::recursive_directory_iterator it(dir, fs::directory_options::skip_permission_denied, ec), stop; !ec && it != stop; it.increment(ec))
            if (it->is_regular_file(ec) && it->path().extension() == ".db") dbs.push_back(it->path());
        std::sort(dbs.begin(), dbs.end());
        for (const auto& db : dbs) readTable(db, *out);
        break;  // the first STEAM that has the product, as the CLI does
    }
    std::stable_sort(out->begin(), out->end(), [](const Patch& a, const Patch& b) { return a.folder != b.folder ? a.folder < b.folder : a.name < b.name; });
    std::shared_ptr<const std::vector<Patch>> done = out;
    std::lock_guard<std::mutex> lock(cacheMutex);
    cache[product] = done;
    return done;
}

std::string engine(const std::string& product, const std::string& folder, const std::string& name) {
    const auto all = patches(product);
    const auto it = std::find_if(all->begin(), all->end(), [&](const Patch& p) { return p.folder == folder && p.name == name; });
    if (it == all->end() || it->size == 0 || it->size > (64u << 20)) return {};
    std::ifstream f(fs::path(std::u8string(it->file.begin(), it->file.end())), std::ios::binary);
    if (!f) return {};
    std::string xml(size_t(it->size), '\0');
    f.seekg(std::streamoff(it->at));
    f.read(xml.data(), std::streamsize(it->size));
    xml.resize(size_t(f.gcount()));
    const size_t a = xml.find("<SynthEngine"), z = xml.rfind("</SynthEngine>");
    if (a == std::string::npos || z == std::string::npos || z < a) return {};
    return xml.substr(a, z + std::string("</SynthEngine>").size() - a);
}

std::string withPatch(const std::string& xml, int part, const std::string& eng) {
    size_t at = std::string::npos;
    for (int k = 0; k < part; ++k) {
        at = xml.find("<SynthEngine", at == std::string::npos ? 0 : at + 1);
        if (at == std::string::npos) return {};
    }
    const size_t end = xml.find("</SynthEngine>", at);
    if (end == std::string::npos) return {};
    return xml.substr(0, at) + eng + xml.substr(end + std::string("</SynthEngine>").size());
}

bool editAuState(std::vector<uint8_t>& state, const std::function<std::string(const std::string&)>& edit) {
#ifdef __APPLE__
    if (state.empty()) return false;
    CFDataRef in = CFDataCreate(nullptr, state.data(), CFIndex(state.size()));
    CFPropertyListFormat format = kCFPropertyListBinaryFormat_v1_0;
    CFPropertyListRef plist = CFPropertyListCreateWithData(nullptr, in, kCFPropertyListMutableContainersAndLeaves, &format, nullptr);
    CFRelease(in);
    if (!plist) return false;
    bool ok = false;
    if (CFGetTypeID(plist) == CFDictionaryGetTypeID()) {
        auto dict = (CFMutableDictionaryRef)plist;
        auto data = (CFDataRef)CFDictionaryGetValue(dict, CFSTR("data0"));
        if (data && CFGetTypeID(data) == CFDataGetTypeID()) {
            const std::string xml(reinterpret_cast<const char*>(CFDataGetBytePtr(data)), size_t(CFDataGetLength(data)));
            const std::string next = edit(xml);
            if (!next.empty()) {
                CFDataRef now = CFDataCreate(nullptr, reinterpret_cast<const UInt8*>(next.data()), CFIndex(next.size()));
                CFDictionarySetValue(dict, CFSTR("data0"), now);
                CFRelease(now);
                if (CFDataRef out = CFPropertyListCreateData(nullptr, plist, kCFPropertyListBinaryFormat_v1_0, 0, nullptr)) {
                    state.assign(CFDataGetBytePtr(out), CFDataGetBytePtr(out) + CFDataGetLength(out));
                    CFRelease(out);
                    ok = true;
                }
            }
        }
    }
    CFRelease(plist);
    return ok;
#else
    (void)state;
    (void)edit;
    return false;
#endif
}

}  // namespace library
