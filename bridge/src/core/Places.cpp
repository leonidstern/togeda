#include "Places.h"

#include <algorithm>
#include <cctype>
#include <fstream>

namespace bridge {

namespace {
bool inside(const fs::path& base, const fs::path& real) {
    return std::mismatch(base.begin(), base.end(), real.begin(), real.end()).first == base.end();
}
}  // namespace

bool isAudioFile(const fs::path& p) {
    std::string ext = p.extension().string();
    std::transform(ext.begin(), ext.end(), ext.begin(), [](unsigned char c) { return char(std::tolower(c)); });
    static const char* kExts[] = {".wav", ".wave", ".aif", ".aiff", ".mp3", ".flac", ".ogg", ".opus", ".m4a"};
    return std::any_of(std::begin(kExts), std::end(kExts), [&](const char* e) { return ext == e; });
}

fs::path resolveInPlace(const fs::path& root, const std::string& rel) {
    std::error_code ec;
    const fs::path base = fs::canonical(root, ec);
    if (ec || rel.size() > 4096) return {};
    const fs::path r(rel);
    if (r.has_root_path()) return {};
    fs::path p = base;
    for (const auto& part : r) {
        const std::string s = part.string();
        if (s.empty()) continue;
        if (s[0] == '.') return {};  // ".", ".." and hidden names
        p /= part;
    }
    const fs::path real = fs::canonical(p, ec);
    return !ec && inside(base, real) ? real : fs::path();
}

bool listPlace(const fs::path& root, const fs::path& dir, std::vector<PlaceEntry>& out) {
    std::error_code ec;
    const fs::path base = fs::canonical(root, ec);
    if (ec) return false;
    fs::directory_iterator it(dir, fs::directory_options::skip_permission_denied, ec);
    if (ec) return false;
    for (; it != fs::directory_iterator() && out.size() < kMaxListing; it.increment(ec)) {
        if (ec) break;
        const std::string name = it->path().filename().string();
        if (name.empty() || name[0] == '.') continue;
        std::error_code e2;
        if (const fs::path real = fs::canonical(it->path(), e2); e2 || !inside(base, real)) continue;  // links out
        if (it->is_directory(e2)) {
            out.push_back({name, true, 0});
        } else if (it->is_regular_file(e2) && isAudioFile(it->path())) {
            const uint64_t size = it->file_size(e2);
            if (!e2 && size <= kMaxPlaceFile) out.push_back({name, false, size});
        }
    }
    std::sort(out.begin(), out.end(), [](const PlaceEntry& a, const PlaceEntry& b) {
        return a.dir != b.dir ? a.dir : a.name < b.name;
    });
    return true;
}

bool readPlaceChunk(const fs::path& file, uint64_t offset, size_t max, std::vector<uint8_t>& out, uint64_t& size) {
    std::error_code ec;
    if (!fs::is_regular_file(file, ec) || !isAudioFile(file)) return false;
    size = fs::file_size(file, ec);
    if (ec || size > kMaxPlaceFile || offset > size) return false;
    std::ifstream f(file, std::ios::binary);
    if (!f) return false;
    f.seekg(std::streamoff(offset));
    out.resize(size_t(std::min<uint64_t>(max, size - offset)));
    f.read(reinterpret_cast<char*>(out.data()), std::streamsize(out.size()));
    return f.gcount() == std::streamsize(out.size());
}

}  // namespace bridge
