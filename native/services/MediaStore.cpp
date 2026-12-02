#include "MediaStore.h"

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <fstream>

#include "Decode.h"  // FileReader
#include "daw/media.h"

namespace bridge {

using json = nlohmann::json;
using namespace daw::media;

namespace {

constexpr size_t kChunk = 4u << 20;       // bytes per binary frame out
constexpr size_t kBehind = 16u << 20;     // a connection this far behind waits before more goes out
constexpr uint64_t kMaxFile = 2ull << 30; // the worker's limit (media.h kMaxFileBytes)

std::string text(const json& j, const char* key, size_t max = 400) {
    auto it = j.find(key);
    if (it == j.end() || !it->is_string()) return {};
    auto s = it->get<std::string>();
    return s.size() > max ? s.substr(0, max) : s;
}
double number(const json& j, const char* key, double def) {
    auto it = j.find(key);
    return it != j.end() && it->is_number() ? it->get<double>() : def;
}

std::FILE* mediaOpen(const fs::path& p, const char* mode) {
#ifdef _WIN32
    std::wstring m(mode, mode + std::strlen(mode));
    return _wfopen(p.c_str(), m.c_str());
#else
    return std::fopen(p.c_str(), mode);
#endif
}

std::vector<uint8_t> readBytes(const fs::path& p, uint64_t start = 0, uint64_t length = UINT64_MAX) {
    std::vector<uint8_t> out;
    std::FILE* f = mediaOpen(p, "rb");
    if (!f) return out;
    FileReader r(f);
    r.seek(0, 2);
    const uint64_t size = uint64_t(r.tell());
    if (start < size) {
        const uint64_t n = std::min(length, size - start);
        out.resize(size_t(n));
        r.seek(int64_t(start), 0);
        out.resize(r.read(out.data(), out.size()));
    }
    std::fclose(f);
    return out;
}
bool writeBytes(const fs::path& p, const void* data, size_t n) {
    const fs::path tmp = p.string() + ".part";
    std::FILE* f = mediaOpen(tmp, "wb");
    if (!f) return false;
    const bool ok = std::fwrite(data, 1, n, f) == n;
    if (std::fclose(f) != 0 || !ok) { std::error_code ec; fs::remove(tmp, ec); return false; }
    std::error_code ec;
    fs::rename(tmp, p, ec);
    return !ec;
}
uint64_t sizeOf(const fs::path& p) {
    std::error_code ec;
    const auto n = fs::file_size(p, ec);
    return ec ? 0 : uint64_t(n);
}

// A file's SHA-256 (hex), read in 4 MB pieces.
std::string hashFile(const fs::path& p) {
    std::FILE* f = mediaOpen(p, "rb");
    if (!f) return {};
    Sha256 sha;
    std::vector<uint8_t> buf(kChunk);
    for (size_t n; (n = std::fread(buf.data(), 1, buf.size(), f)) > 0;) sha.update(buf.data(), n);
    std::fclose(f);
    return Sha256::hex(sha.finish());
}

}  // namespace

// ---------- Queues ----------

void MediaStore::Queue::start() {
    thread = std::thread([this] {
        for (;;) {
            std::function<void()> job;
            {
                std::unique_lock<std::mutex> l(m);
                cv.wait(l, [this] { return quit || !jobs.empty(); });
                if (jobs.empty()) return;
                job = std::move(jobs.front());
                jobs.pop_front();
            }
            job();
        }
    });
}
void MediaStore::Queue::push(std::function<void()> f) {
    {
        std::lock_guard<std::mutex> l(m);
        jobs.push_back(std::move(f));
    }
    cv.notify_one();
}
void MediaStore::Queue::stop() {
    {
        std::lock_guard<std::mutex> l(m);
        quit = true;
    }
    cv.notify_one();
    if (thread.joinable()) thread.join();
}

MediaStore::MediaStore(fs::path root) : root_(std::move(root)) {
    std::error_code ec;
    fs::create_directories(root_ / "originals", ec);
    fs::create_directories(root_ / "cache", ec);
    fs::remove_all(root_ / "incoming", ec);  // bytes of requests that never finished
    fs::create_directories(root_ / "incoming", ec);
    writes_.start();
    reads_.start();
}

MediaStore::~MediaStore() {
    writes_.stop();
    reads_.stop();
}

bool MediaStore::isHash(const std::string& s) {
    return s.size() == 64 && std::all_of(s.begin(), s.end(), [](char c) { return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'); });
}

fs::path MediaStore::original(const std::string& hash) const {
    if (!isHash(hash)) return {};
    const fs::path p = root_ / "originals" / hash;
    return sizeOf(p) ? p : fs::path();
}

bool MediaStore::keep(const std::string& hash, const fs::path& from) {
    if (!isHash(hash)) return false;
    const fs::path to = root_ / "originals" / hash;
    if (sizeOf(to) && sizeOf(to) == sizeOf(from)) return true;
    std::error_code ec;
    const fs::path tmp = to.string() + ".part";
    fs::remove(tmp, ec);
    fs::create_hard_link(from, tmp, ec);
    if (ec) {
        ec.clear();
        fs::copy_file(from, tmp, fs::copy_options::overwrite_existing, ec);
        if (ec) return false;
    }
    fs::rename(tmp, to, ec);
    return !ec;
}

fs::path MediaStore::bodyPath(int conn, uint32_t id) const {
    return root_ / "incoming" / (std::to_string(conn) + "-" + std::to_string(id));
}

bool MediaStore::gone(int conn) {
    std::lock_guard<std::mutex> l(closedMutex_);
    return closed_.count(conn) > 0;
}

void MediaStore::closed(int conn) {
    {
        std::lock_guard<std::mutex> l(closedMutex_);
        closed_.insert(conn);
    }
    std::lock_guard<std::mutex> l(bodiesMutex_);
    for (auto it = bodies_.begin(); it != bodies_.end();) {
        if (it->first.first != conn) { ++it; continue; }
        std::error_code ec;
        fs::remove(it->second, ec);
        it = bodies_.erase(it);
    }
}

void MediaStore::body(int conn, const std::vector<uint8_t>& frame) {
    if (frame.size() < 8) return;
    uint32_t id;
    std::memcpy(&id, frame.data(), 4);
    fs::path p;
    {
        std::lock_guard<std::mutex> l(bodiesMutex_);
        auto& known = bodies_[{conn, id}];
        if (known.empty()) {
            known = bodyPath(conn, id);
            std::error_code ec;
            fs::remove(known, ec);
        }
        p = known;
    }
    if (sizeOf(p) + frame.size() > kMaxFile + 8) return;  // the request fails on its size
    if (std::FILE* f = mediaOpen(p, "ab")) {
        std::fwrite(frame.data() + 8, 1, frame.size() - 8, f);
        std::fclose(f);
    }
}

bool MediaStore::sendBytes(const Connection::Ptr& conn, uint32_t id, const uint8_t* data, size_t n) {
    for (size_t at = 0; at < n || (n == 0 && at == 0);) {
        while (conn->queued() > kBehind) {
            if (gone(conn->id)) return false;
            std::this_thread::sleep_for(std::chrono::milliseconds(5));
        }
        if (gone(conn->id)) return false;
        const size_t take = std::min(kChunk, n - at);
        std::vector<uint8_t> f(8 + take);
        std::memcpy(f.data(), &id, 4);
        std::memcpy(f.data() + 8, data + at, take);
        conn->sendBinary(std::move(f));
        at += take;
        if (n == 0) break;
    }
    return true;
}

void MediaStore::request(const Connection::Ptr& conn, const json& msg) {
    const auto idv = number(msg, "id", -1);
    if (idv < 0 || idv > 4294967295.0) return;
    const uint32_t id = uint32_t(idv);
    fs::path bodyFile;
    {
        std::lock_guard<std::mutex> l(bodiesMutex_);
        auto it = bodies_.find({conn->id, id});
        if (it != bodies_.end()) {
            bodyFile = it->second;
            bodies_.erase(it);
        }
    }
    const std::string op = text(msg, "op", 20);
    static const std::set<std::string> writing = {"import", "take", "warp", "storePeaks", "storeProxy", "keep"};
    auto job = [this, conn, msg, id, bodyFile] {
        if (gone(conn->id)) return;
        std::vector<uint8_t> bytes;
        json reply = {{"t", "media"}, {"id", id}};
        try {
            json r = run(msg, bytes, bodyFile);
            if (r.is_object() && r.contains("bytes") && r["bytes"].is_boolean() && r["bytes"].get<bool>()) {
                if (!sendBytes(conn, id, bytes.data(), bytes.size())) return;
            }
            reply["result"] = r;
        } catch (const std::exception& e) {
            reply["error"] = e.what();
        }
        if (!bodyFile.empty()) {
            std::error_code ec;
            fs::remove(bodyFile, ec);
        }
        if (!gone(conn->id)) conn->sendText(reply.dump(-1, ' ', false, json::error_handler_t::replace));
    };
    (writing.count(op) ? writes_ : reads_).push(std::move(job));
}

// ---------- The worker's operations ----------

namespace {

json readMeta(const fs::path& root, const std::string& hash) {
    const auto b = readBytes(root / "cache" / (hash + ".json"));
    if (b.empty()) return nullptr;
    try {
        return json::parse(b.begin(), b.end());
    } catch (...) {
        return nullptr;
    }
}
void writeMeta(const fs::path& root, const json& meta) {
    const std::string s = meta.dump(-1, ' ', false, json::error_handler_t::replace);
    if (!writeBytes(root / "cache" / (meta["hash"].get<std::string>() + ".json"), s.data(), s.size()))
        throw std::runtime_error("the disk didn't take the file's details");
}
bool listed(const json& meta, const char* field, int rate) {
    if (!meta.is_object() || !meta.contains(field) || !meta[field].is_array()) return false;
    for (const auto& r : meta[field])
        if (r.is_number() && r.get<int>() == rate) return true;
    return false;
}
json withRate(json list, int rate) {
    if (!list.is_array()) list = json::array();
    for (const auto& r : list)
        if (r.is_number() && r.get<int>() == rate) return list;
    list.push_back(rate);
    return list;
}

// Decodes `file` to cache/<hash>@<rate>.f32 and its peaks; returns the meta (the worker's decode()).
json decodeTo(const fs::path& root, const std::string& hash, const fs::path& file, int rate, const std::string& name) {
    std::FILE* f = mediaOpen(file, "rb");
    if (!f) throw std::runtime_error("could not read the file");
    const std::unique_ptr<std::FILE, int (*)(std::FILE*)> owner(f, &std::fclose);
    FileReader reader(f);
    std::string err;
    auto dec = Decoder::open(reader, err);
    if (!dec) throw std::runtime_error(err.empty() ? "could not decode" : err);
    const AudioInfo info = dec->info();
    const fs::path out = root / "cache" / (hash + "@" + std::to_string(rate) + ".f32");
    const fs::path tmp = out.string() + ".part";
    std::FILE* o = mediaOpen(tmp, "wb");
    if (!o) throw std::runtime_error("the disk didn't take the decoded audio");
    PeakBuilder peaks(info.channels);
    Resampler rs(info.rate, rate ? uint32_t(rate) : info.rate, info.channels);
    constexpr size_t kBlock = 16384;
    std::vector<float> in(kBlock * info.channels), pcm;
    uint64_t done = 0;
    bool ok = true;
    for (size_t n; (n = dec->read(in.data(), kBlock)) > 0;) {
        peaks.add(in.data(), n);
        pcm.clear();
        rs.process(in.data(), n, pcm);
        ok = ok && std::fwrite(pcm.data(), 4, pcm.size(), o) == pcm.size();
        done += n;
    }
    pcm.clear();
    rs.flush(pcm);
    ok = ok && std::fwrite(pcm.data(), 4, pcm.size(), o) == pcm.size();
    ok = std::fclose(o) == 0 && ok;
    std::error_code ec;
    if (!ok || done == 0) {
        fs::remove(tmp, ec);
        throw std::runtime_error(done == 0 ? "no audio" : "the disk didn't take the decoded audio");
    }
    fs::rename(tmp, out, ec);
    const auto p = peaks.finish(info.rate);
    if (!writeBytes(root / "cache" / (hash + ".peaks-v1"), p.data(), p.size())) throw std::runtime_error("the disk didn't take the waveform");
    json old = readMeta(root, hash);
    json meta = {{"format", formatName(info.format)}, {"rate", info.rate}, {"channels", info.channels}, {"frames", info.frames},
                 {"bits", info.bits}, {"float", info.floatSamples}, {"bwf", info.bwfTimeRef}, {"hash", hash},
                 {"name", old.is_object() && old.contains("name") && old["name"].is_string() && !old["name"].get<std::string>().empty() ? old["name"].get<std::string>() : name},
                 {"size", sizeOf(file)},
                 {"decoded", withRate(old.is_object() ? old.value("decoded", json::array()) : json::array(), rate)},
                 {"proxies", old.is_object() ? old.value("proxies", json::array()) : json::array()}};
    writeMeta(root, meta);
    return meta;
}

// Interleaved float to a 24-bit FLAC file (the worker's flac()).
void flacTo(const fs::path& out, int rate, int channels, const float* pcm, size_t floats) {
    FlacEncoder enc{uint32_t(rate), uint32_t(channels)};
    const size_t block = size_t(65536) * size_t(channels);
    for (size_t at = 0; at < floats; at += block)
        if (!enc.add(pcm + at, std::min(block, floats - at) / size_t(channels))) break;
    std::string err;
    const auto bytes = enc.finish(err);
    if (bytes.empty()) throw std::runtime_error("FLAC: " + err);
    if (!writeBytes(out, bytes.data(), bytes.size())) throw std::runtime_error("the disk didn't take the take");
}

}  // namespace

fs::path MediaStore::quickCopy(const std::string& hash) const {
    if (!isHash(hash)) return {};
    const fs::path wav = root_ / "cache" / (hash + ".quick.wav");
    if (sizeOf(wav)) return wav;
    const fs::path pxy = root_ / "cache" / (hash + "@48000.pxy");
    const json meta = readMeta(root_, hash);
    const uint64_t n = sizeOf(pxy);
    if (!n || !meta.is_object()) return {};
    const uint16_t ch = uint16_t(std::max(1, meta.value("channels", 1)));
    const auto pcm = readBytes(pxy);
    // A 32-bit float WAV at 48 kHz over the decoded quick copy: Native plays it as any file until the original comes.
    std::vector<uint8_t> out(44 + pcm.size());
    auto u32 = [&](size_t o, uint32_t v) { std::memcpy(out.data() + o, &v, 4); };
    auto u16 = [&](size_t o, uint16_t v) { std::memcpy(out.data() + o, &v, 2); };
    std::memcpy(out.data(), "RIFF", 4); u32(4, uint32_t(36 + pcm.size())); std::memcpy(out.data() + 8, "WAVEfmt ", 8);
    u32(16, 16); u16(20, 3); u16(22, ch); u32(24, 48000); u32(28, 48000u * 4u * ch); u16(32, uint16_t(4 * ch)); u16(34, 32);
    std::memcpy(out.data() + 36, "data", 4); u32(40, uint32_t(pcm.size()));
    std::memcpy(out.data() + 44, pcm.data(), pcm.size());
    const fs::path tmp = wav.string() + ".part";
    if (!writeBytes(tmp, out.data(), out.size())) return {};
    std::error_code ec;
    fs::rename(tmp, wav, ec);
    return ec ? fs::path() : wav;
}


json MediaStore::run(const json& msg, std::vector<uint8_t>& bytes, const fs::path& bodyFile) {
    const std::string op = text(msg, "op", 20);
    const int rate = int(std::clamp(number(msg, "rate", 48000), 8000.0, 384000.0));
    const std::string hash = text(msg, "hash", 64);
    const auto needHash = [&] { if (!isHash(hash)) throw std::runtime_error("not a file Togeda knows"); };
    const auto needBody = [&] { if (bodyFile.empty() || !sizeOf(bodyFile)) throw std::runtime_error("the file's bytes didn't come"); };

    // An import: hashed (unless the page knows it and needn't check), kept, decoded when not yet at this rate.
    const auto importFile = [&](const fs::path& file, const std::string& known, bool check, const std::string& name) -> json {
        if (sizeOf(file) > kMaxFile) throw std::runtime_error("larger than 2 GB");
        const std::string h = !known.empty() && !check ? known : hashFile(file);
        if (h.empty()) throw std::runtime_error("could not read the file");
        if (!known.empty() && h != known) throw std::runtime_error("the server's copy doesn't match the file");
        const fs::path original = root_ / "originals" / h;
        const bool had = sizeOf(original) > 0;
        if (!keep(h, file)) throw std::runtime_error("the disk didn't take the file");
        json meta = readMeta(root_, h);
        const fs::path cache = root_ / "cache" / (h + "@" + std::to_string(rate) + ".f32");
        if (!listed(meta, "decoded", rate) || !sizeOf(root_ / "cache" / (h + ".peaks-v1")) || !sizeOf(cache)) {
            try {
                meta = decodeTo(root_, h, original, rate, name);
            } catch (...) {
                // A file that can't be played isn't kept: no copy of it stays in originals/ (one kept before stays).
                std::error_code ec;
                if (!had) fs::remove(original, ec);
                throw;
            }
        }
        return {{"meta", meta}, {"persistent", true}};
    };

    if (op == "import") {
        needBody();
        const std::string known = text(msg, "known", 64);
        return importFile(bodyFile, isHash(known) ? known : "", msg.value("check", false), text(msg, "name"));
    }
    if (op == "keep") {
        // A file already on this Mac (the project's Audio Files): imported from where it is, nothing sent.
        const fs::path file = fs::u8path(text(msg, "path", 4000));
        if (file.empty() || !fs::is_regular_file(file)) throw std::runtime_error("the file isn't there");
        return importFile(file, isHash(hash) ? hash : "", true, text(msg, "name"));
    }
    if (op == "hash") {
        needBody();
        return hashFile(bodyFile);
    }
    if (op == "take") {
        needBody();
        const int ch = int(std::clamp(number(msg, "channels", 1), 1.0, 8.0));
        const auto pcm = readBytes(bodyFile);
        const fs::path flac = bodyFile.string() + ".flac";
        flacTo(flac, rate, ch, reinterpret_cast<const float*>(pcm.data()), pcm.size() / 4);
        json r = importFile(flac, "", true, text(msg, "name"));
        std::error_code ec;
        fs::remove(flac, ec);
        return r;
    }
    if (op == "warp") {
        needBody();
        const auto& m = msg.contains("map") && msg["map"].is_array() ? msg["map"] : json::array();
        std::vector<WarpPoint> map;
        for (size_t i = 0; i + 1 < m.size(); i += 2) map.push_back({m[i].get<double>(), m[i + 1].get<double>()});
        Decoded d;
        if (!decode(bodyFile, d)) throw std::runtime_error("could not decode");
        // decode() gives 48 kHz planar; renderWarp takes interleaved.
        std::vector<float> inter(size_t(d.frames) * size_t(d.channels));
        for (int64_t i = 0; i < d.frames; i++)
            for (int c = 0; c < d.channels; c++) inter[size_t(i) * size_t(d.channels) + size_t(c)] = d.data()[size_t(c) * size_t(d.frames) + size_t(i)];
        // With the clip's settings (Export > AAF) it renders as playback does (NativeEngine::render); without, the plain
        // stretch (DAWproject import).
        std::vector<float> out;
        if (msg.contains("mode") && msg["mode"].is_number()) {
            WarpSettings ws;
            const int mode = msg["mode"].get<int>();
            ws.mode = mode == 1 ? WarpMode::Repitch : mode == 2 ? WarpMode::Beats : WarpMode::Complex;
            if (msg.contains("transpose") && msg["transpose"].is_number()) ws.transpose = std::clamp(msg["transpose"].get<double>(), -48.0, 48.0);
            ws.formants = msg.contains("formants") && msg["formants"].is_boolean() && msg["formants"].get<bool>();
            out = renderClip(inter.data(), size_t(d.frames), uint32_t(d.channels), 48000, map, ws);
        } else {
            out = renderWarp(inter.data(), size_t(d.frames), uint32_t(d.channels), 48000, map);
        }
        if (out.empty()) throw std::runtime_error("bad warp map");
        const fs::path flac = bodyFile.string() + ".flac";
        flacTo(flac, 48000, d.channels, out.data(), out.size());
        json r = importFile(flac, "", true, text(msg, "name"));
        std::error_code ec;
        fs::remove(flac, ec);
        return r;
    }
    // Not kept yet, but in the project's Audio Files: kept from there first.
    if ((op == "pcm" || op == "peaks" || op == "meta" || op == "original") && isHash(hash) && locate &&
        !sizeOf(root_ / "originals" / hash) && !sizeOf(root_ / "cache" / (hash + ".json"))) {
        const std::string project = text(msg, "project", 100);
        const fs::path f = project.empty() ? fs::path() : locate(project, hash);
        if (!f.empty() && sizeOf(f)) {
            try { importFile(f, hash, true, f.filename().string()); } catch (...) { /* not that file after all: unknown */ }
        }
    }
    if (op == "pcm") {
        needHash();
        json meta = readMeta(root_, hash);
        if (!meta.is_object()) return nullptr;
        const fs::path f32 = root_ / "cache" / (hash + "@" + std::to_string(rate) + ".f32");
        const fs::path pxy = root_ / "cache" / (hash + "@" + std::to_string(rate) + ".pxy");
        if (!sizeOf(f32) && sizeOf(root_ / "originals" / hash)) {
            try { meta = decodeTo(root_, hash, root_ / "originals" / hash, rate, meta.value("name", "")); } catch (...) { /* the quick copy, if any, plays */ }
        }
        const bool orig = sizeOf(f32) > 0;
        const fs::path file = orig ? f32 : pxy;
        if (!sizeOf(file)) return nullptr;
        const int ch = std::max(1, meta.value("channels", 1));
        const double start = std::max(0.0, number(msg, "start", 0)), frames = std::max(0.0, number(msg, "frames", 0));
        const auto raw = readBytes(file, uint64_t(start) * uint64_t(ch) * 4, uint64_t(std::min(frames, 1e12)) * uint64_t(ch) * 4);
        const size_t n = raw.size() / 4 / size_t(ch);
        // Planar, as the worker gave it: channel after channel.
        bytes.resize(n * size_t(ch) * 4);
        const float* in = reinterpret_cast<const float*>(raw.data());
        float* out = reinterpret_cast<float*>(bytes.data());
        for (size_t i = 0; i < n; i++)
            for (int c = 0; c < ch; c++) out[size_t(c) * n + i] = in[i * size_t(ch) + size_t(c)];
        return {{"bytes", true}, {"channels", ch}, {"frames", n}, {"quality", orig ? "original" : "proxy"}};
    }
    if (op == "peaks") {
        needHash();
        bytes = readBytes(root_ / "cache" / (hash + ".peaks-v1"));
        if (bytes.empty()) return nullptr;
        return {{"bytes", true}};
    }
    if (op == "storePeaks") {
        needHash();
        needBody();
        const auto b = readBytes(bodyFile);
        return writeBytes(root_ / "cache" / (hash + ".peaks-v1"), b.data(), b.size());
    }
    if (op == "storeProxy") {
        needHash();
        needBody();
        const auto b = readBytes(bodyFile);
        if (b.size() < 32 || std::memcmp(b.data(), "OPX1", 4) != 0) return false;
        uint32_t srcRate;
        uint64_t srcFrames;
        std::memcpy(&srcRate, b.data() + 4, 4);
        std::memcpy(&srcFrames, b.data() + 8, 8);
        uint32_t ch = 0;
        std::vector<float> pcm;
        if (!decodeProxy(b.data(), b.size(), ch, pcm) || !ch) return false;
        if (rate != 48000) {
            std::vector<float> conv;
            Resampler rs(48000, uint32_t(rate), ch);
            rs.process(pcm.data(), pcm.size() / ch, conv);
            rs.flush(conv);
            pcm.swap(conv);
        }
        if (pcm.empty() || !writeBytes(root_ / "cache" / (hash + "@" + std::to_string(rate) + ".pxy"), pcm.data(), pcm.size() * 4)) return false;
        json old = readMeta(root_, hash);
        json meta = {{"format", ""}, {"bits", 0}, {"float", false}, {"bwf", -1}, {"name", ""}, {"size", 0}, {"decoded", json::array()}};
        if (msg.contains("meta") && msg["meta"].is_object())
            for (auto& [k, v] : msg["meta"].items()) meta[k] = v;
        if (old.is_object())
            for (auto& [k, v] : old.items()) meta[k] = v;
        meta["rate"] = old.is_object() && old.value("rate", 0) ? old["rate"] : json(srcRate);
        meta["frames"] = old.is_object() && old.value("rate", 0) && old.contains("frames") && old["frames"].is_number() ? old["frames"] : json(srcFrames);
        meta["hash"] = hash;
        meta["channels"] = ch;
        meta["proxies"] = withRate(old.is_object() ? old.value("proxies", json::array()) : json::array(), rate);
        writeMeta(root_, meta);
        return true;
    }
    if (op == "meta") {
        needHash();
        return readMeta(root_, hash);
    }
    if (op == "original") {
        needHash();
        bytes = readBytes(root_ / "originals" / hash);
        if (bytes.empty()) return nullptr;
        return {{"bytes", true}};
    }
    if (op == "calSignal") {
        const auto s = calibrationSignal(uint32_t(rate));
        bytes.resize(s.size() * 4);
        std::memcpy(bytes.data(), s.data(), bytes.size());
        return {{"bytes", true}};
    }
    if (op == "calibrate") {
        needBody();
        const auto rec = readBytes(bodyFile);
        const auto c = calibrate(reinterpret_cast<const float*>(rec.data()), rec.size() / 4, uint32_t(rate));
        static const char* names[] = {"ok", "no-signal", "unreliable"};
        return {{"status", names[int(c.status)]}, {"latencyFrames", c.latencyFrames}, {"spreadMs", c.spreadMs}};
    }
    throw std::runtime_error("unknown media request");
}

}  // namespace bridge
