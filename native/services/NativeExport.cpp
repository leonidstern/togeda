#include "NativeExport.h"

#include <algorithm>
#include <chrono>
#include <cerrno>
#include <condition_variable>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <deque>
#include <fstream>
#include <map>
#include <mutex>
#include <thread>

#include "Decode.h"
#include "KeepAwake.h"
#include "Protocol.h"
#include "daw/export.h"
#include "daw/wav.h"
#include "daw/player.h"
#include "daw/snapshot_io.h"

namespace bridge {

namespace {

// A progress watcher's pause: wakes at once when its work ends, so joining it never waits out a sleep.
struct Ticker {
    std::mutex m;
    std::condition_variable cv;
    std::atomic<bool> stopping{false};
    void pause() {  // up to 100 ms, less when stop() is called
        std::unique_lock<std::mutex> l(m);
        cv.wait_for(l, std::chrono::milliseconds(100), [&] { return stopping.load(); });
    }
    void stop() {
        {
            std::lock_guard<std::mutex> l(m);  // under the lock, so a watcher between its check and its wait can't miss it
            stopping.store(true);
        }
        cv.notify_one();
    }
};

constexpr int kTailSeconds = 10;  // the longest ring-out past the input (process.ts TAIL, printWith's cap)
constexpr int kBlock = 4096;       // frames per block into a chain (the page's RENDER_BLOCK, kMaxFrames)
constexpr int kAhead = 16;         // blocks in flight per chain (RENDER_AHEAD)
constexpr int kPrintAtOnce = 4;    // chains of one level printing side by side (prints.ts PRINT_AT_ONCE)
constexpr uint64_t kMaxPrintBytes = 4ull << 30;  // prints.ts MAX_PRINT_BYTES


// A print that gets nothing back for this long has a plug-in that stopped answering (recs 14);
// DAW_EXPORT_STALL_MS sets it for tests.
std::chrono::milliseconds stallLimit() {
    const char* v = std::getenv("DAW_EXPORT_STALL_MS");
    const long n = v ? std::strtol(v, nullptr, 10) : 0;
    return std::chrono::milliseconds(n > 0 ? n : 30000L);
}

// A write that failed, in words: a full disk says so (recs 17).
std::string writeError(const std::string& what, int err) {
    if (err == ENOSPC || err == EDQUOT) return "the disk is full: " + what + " couldn't be written whole";
    return "couldn't write " + what + (err ? std::string(" (") + std::strerror(err) + ")" : std::string());
}

// The plug-ins of the chains a job prints: the first stopped or not loaded, in words ("" when all play).
std::string slotsProblem(const std::vector<std::shared_ptr<Chain>>& chains) {
    for (const auto& c : chains) {
        if (!c) return "a plug-in chain to print isn't loaded";
        for (const auto& s : c->slots()) {
            if (s->bypass.load(std::memory_order_acquire)) continue;  // turned off: the print doesn't need it
            const std::string name = s->name.empty() ? s->pluginId : s->name;
            if (s->stopped.load(std::memory_order_acquire))
                return name + " stopped working" + (s->why[0] ? " (" + std::string(s->why) + ")" : std::string()) + ". Reload it or turn it off";
            if (!s->plugin) return name + " isn't loaded";
        }
    }
    return {};
}

// A folder that takes files (made if needed) and the room on its disk; "" when it does and there is.
std::string roomProblem(const fs::path& dir, uint64_t need) {
    if (dir.empty()) return {};
    std::error_code ec;
    fs::create_directories(dir, ec);
    if (ec || !fs::is_directory(dir, ec)) return "can't make the folder " + dir.filename().string();
    const fs::path probe = dir / ".togeda-write-check";
    {
        std::ofstream f(probe, std::ios::binary | std::ios::trunc);
        if (!f || !(f << 'x') || !(f.flush())) {
            const int err = errno;
            fs::remove(probe, ec);
            return "can't write in " + dir.filename().string() + (err ? std::string(" (") + std::strerror(err) + ")" : std::string());
        }
    }
    fs::remove(probe, ec);
    uint64_t free = 0;
    if (const char* v = std::getenv("DAW_EXPORT_TEST_FREE")) free = std::strtoull(v, nullptr, 10);
    else {
        const fs::space_info sp = fs::space(dir, ec);
        if (ec) return {};  // unknown: the writes will say
        free = sp.available;
    }
    if (need > free) return "not enough room on the disk: it needs about " + sizeWords(need) + ", " + sizeWords(free) + " is free";
    return {};
}

// What goes into a chain: `k` frames of input from frame `pos` (counted from the print's start) into l and r,
// and the notes for them (returns how many; 0 without).
// side: null, or a sidechain's left and right to fill too (a user device's, TrackPlay::side).
using ChainInput = std::function<int(int64_t pos, float* l, float* r, int k, daw::NoteEvent* ev, int maxEv, float* const* side)>;

// One chain printed offline: `frames` of input in (from timeline frame `at`), its output (planar) out.
// Throws std::runtime_error with a sentence.
// `rate` is the chain's (the engine's): frames count at it.
std::vector<float> printWith(Chain& chain, const ChainInput& input, int64_t at, int64_t frames, int rate, double bpm, int sigNum, int sigDen,
                             const std::atomic<bool>& cancel, std::atomic<int64_t>& done, bool side = false) {
    std::vector<float> out(size_t(frames) * 2, 0.0f);
    struct Inbox {
        std::mutex m;
        std::condition_variable cv;
        std::deque<std::vector<uint8_t>> q;
    };
    auto inbox = std::make_shared<Inbox>();
    const int stream = chain.stream();
    chain.setTap(std::make_shared<const Chain::Tap>([inbox](std::vector<uint8_t>& b) {
        {
            std::lock_guard<std::mutex> l(inbox->m);
            inbox->q.push_back(b);  // a copy: the chain uses its buffer again
        }
        inbox->cv.notify_one();
    }));
    // Blocks still in the chain when the print is whole (the silence fed past its end) go nowhere, not to the page.
    // Not after a stall: setTap would wait for the plug-in that stopped answering (the chain holds its slots through
    // a block); the inbox stays alive with the tap.
    struct Untap {
        Chain& c;
        bool stalled = false;
        ~Untap() {
            // A plug-in still in its call (another print's stall cancelled this one) holds the slots too: leave it.
            if (!stalled && c.busyName().empty()) c.setTap(std::make_shared<const Chain::Tap>([](std::vector<uint8_t>&) {}));
        }
    } untap{chain};

    std::vector<float> l(kBlock), r(kBlock), sl(side ? kBlock : 0), sr(side ? kBlock : 0);
    float* const sides[2] = {sl.data(), sr.data()};
    std::vector<daw::NoteEvent> ev(kMaxEvents);
    // Each print is an epoch of its own: the chain resets every plug-in on its first block (no reverb or delay tail
    // left from a print before through the same chain, as Render with Plug-in keeps it), and a block still in the
    // chain from a print that was cancelled is told apart and left out.
    static std::atomic<int32_t> epochs{1};
    int32_t epoch = epochs.fetch_add(1, std::memory_order_relaxed) + 1;
    if (epoch <= 1) epoch = 2;  // wrapped: never the chain's own -1 or a page's 1
    const int latency = chain.latency();
    // Input goes on (silence past the end) until every frame is back: a plug-in whose latency grows while it
    // prints realigns and sends positions again (Chain::processBlock), the later copy wins. Cap: 10 s past.
    const int64_t limit = frames + std::max<int64_t>(latency, int64_t(kTailSeconds) * rate);
    int64_t sent = 0, got = 0;
    while (got < frames) {
        while (sent < limit && sent - got < int64_t(kAhead) * kBlock) {
            if (cancel.load(std::memory_order_relaxed)) throw std::runtime_error("cancelled");
            const int n = int(std::min<int64_t>(kBlock, limit - sent));
            const int k = int(std::clamp<int64_t>(frames - sent, 0, n));  // frames of real input in this block
            std::fill(l.begin(), l.begin() + n, 0.0f);
            std::fill(r.begin(), r.begin() + n, 0.0f);
            if (side) std::fill(sl.begin(), sl.begin() + n, 0.0f), std::fill(sr.begin(), sr.begin() + n, 0.0f);
            const int events = k > 0 ? input(sent, l.data(), r.data(), k, ev.data(), kMaxEvents, side ? sides : nullptr) : 0;
            const int ch = side ? 4 : 2;
            BlockHeader h{};
            h.type = kAudioIn;
            h.channels = uint8_t(ch);
            h.stream = uint16_t(stream);
            h.epoch = epoch;
            h.pos = int32_t(sent);
            h.frames = n;
            h.flags = kPlaying;
            h.sigNum = sigNum;
            h.sigDen = sigDen;
            h.events = events;
            h.timeline = double(at + sent);
            h.bpm = bpm;
            h.sendTime = nowMs();
            std::vector<uint8_t> block(sizeof h + size_t(n) * size_t(ch) * sizeof(float) + size_t(events) * sizeof(MidiEvent));
            std::memcpy(block.data(), &h, sizeof h);
            uint8_t* to = block.data() + sizeof h;
            for (const float* c : {l.data(), r.data(), side ? sl.data() : nullptr, side ? sr.data() : nullptr})
                if (c) std::memcpy(to, c, size_t(n) * sizeof(float)), to += size_t(n) * sizeof(float);
            if (events) std::memcpy(to, ev.data(), size_t(events) * sizeof(MidiEvent));
            chain.push(std::move(block));
            sent += n;
        }
        std::vector<uint8_t> b;
        {
            std::unique_lock<std::mutex> lock(inbox->m);
            if (!inbox->cv.wait_for(lock, stallLimit(), [&] { return !inbox->q.empty() || cancel.load(); })) {
                // Nothing back for that long (recs 14): the plug-in still inside its process call, if one is, is named
                // and stops working (its card offers Reload).
                const long ms = long(stallLimit().count());
                const std::string secs = ms < 1000 ? std::to_string(ms) + " ms" : std::to_string((ms + 500) / 1000) + " s";
                const std::string who = chain.stopBusy(("it stopped answering while it printed (nothing for " + secs + ")").c_str());
                untap.stalled = !who.empty();
                throw std::runtime_error(who.empty() ? "the plug-ins stopped sending audio back (nothing for " + secs + ")"
                                                     : who + " stopped answering while it printed (nothing for " + secs + ")");
            }
            if (cancel.load()) throw std::runtime_error("cancelled");
            b = std::move(inbox->q.front());
            inbox->q.pop_front();
        }
        if (b.size() < sizeof(BlockHeader)) continue;
        BlockHeader h;
        std::memcpy(&h, b.data(), sizeof h);
        if (h.type != kAudioOut || h.frames < 0 || b.size() < sizeof h + size_t(h.frames) * 2 * sizeof(float)) continue;
        if (h.epoch != epoch) continue;  // an earlier print's
        // A plug-in that stopped working sends nothing more: the wait above ends it. One that skipped:
        if (h.pos > got) throw std::runtime_error("a plug-in skipped some audio");
        const float* left = reinterpret_cast<const float*>(b.data() + sizeof h);
        const float* right = left + h.frames;
        const int64_t keep = std::min<int64_t>(h.frames, frames - h.pos);
        if (keep > 0) {
            std::memcpy(out.data() + h.pos, left, size_t(keep) * sizeof(float));
            std::memcpy(out.data() + size_t(frames) + size_t(h.pos), right, size_t(keep) * sizeof(float));
        }
        got = std::max<int64_t>(got, int64_t(h.pos) + h.frames);
        done.store(std::min(got, frames), std::memory_order_relaxed);
    }
    for (const auto& s : chain.slots())
        if (s->stopped.load(std::memory_order_acquire))
            throw std::runtime_error(s->name + " stopped working while it printed (" + std::string(s->why) + ")");
    return out;
}

// ---- Print cache on disk (rec 12) ----
constexpr uint64_t kCacheBytes = 4ull << 30;  // cache.rs PRINTS_MAX: every project's prints together

// A print's key: the chain's (the page's) with what goes in, read once ahead (the input is cheap next to the
// plug-ins): time, length, tempo, signature, every sample and note.
std::string inputKey(const std::string& chainKey, const ChainInput& input, int64_t at, int64_t frames, int rate, double bpm, int sigNum,
                     int sigDen, const std::atomic<bool>& cancel, bool side = false) {
    daw::media::Sha256 h;
    char head[160];
    // The rate too: the same plug-ins at another Engine Rate print other samples.
    const int hn = std::snprintf(head, sizeof head, "print-v2|%lld|%lld|%d|%.9g|%d/%d|", static_cast<long long>(at),
                                 static_cast<long long>(frames), rate, bpm, sigNum, sigDen);
    h.update(chainKey.data(), chainKey.size());
    h.update(head, size_t(std::max(0, hn)));
    std::vector<float> l(kBlock), r(kBlock), sl(side ? kBlock : 0), sr(side ? kBlock : 0);
    float* const sides[2] = {sl.data(), sr.data()};
    std::vector<daw::NoteEvent> ev(kMaxEvents);
    if (side) h.update("side|", 5);
    for (int64_t pos = 0; pos < frames; pos += kBlock) {
        if (cancel.load(std::memory_order_relaxed)) throw std::runtime_error("cancelled");
        const int k = int(std::min<int64_t>(kBlock, frames - pos));
        std::fill(l.begin(), l.begin() + k, 0.0f);
        std::fill(r.begin(), r.begin() + k, 0.0f);
        if (side) std::fill(sl.begin(), sl.begin() + k, 0.0f), std::fill(sr.begin(), sr.begin() + k, 0.0f);
        const int n = input(pos, l.data(), r.data(), k, ev.data(), kMaxEvents, side ? sides : nullptr);
        h.update(l.data(), size_t(k) * sizeof(float));
        h.update(r.data(), size_t(k) * sizeof(float));
        if (side) h.update(sl.data(), size_t(k) * sizeof(float)), h.update(sr.data(), size_t(k) * sizeof(float));
        for (int i = 0; i < n; ++i) {  // field by field: the pad byte isn't ours
            const uint8_t e[7] = {uint8_t(ev[size_t(i)].frame), uint8_t(ev[size_t(i)].frame >> 8), uint8_t(ev[size_t(i)].frame >> 16),
                                  uint8_t(ev[size_t(i)].frame >> 24), ev[size_t(i)].status, ev[size_t(i)].data1, ev[size_t(i)].data2};
            h.update(e, sizeof e);
        }
        const int32_t count = n;
        h.update(&count, sizeof count);
    }
    return daw::media::Sha256::hex(h.finish());
}

// A kept print (planar, `frames` a side), or empty.
std::vector<float> readKept(const fs::path& file, int64_t frames) {
    std::error_code ec;
    const uint64_t want = uint64_t(frames) * 2 * sizeof(float);
    if (!fs::is_regular_file(fs::symlink_status(file, ec)) || fs::file_size(file, ec) != want || ec) return {};
    std::vector<float> out(size_t(frames) * 2);
    std::ifstream f(file, std::ios::binary);
    if (!f.read(reinterpret_cast<char*>(out.data()), std::streamsize(want))) return {};
    fs::last_write_time(file, fs::file_time_type::clock::now(), ec);  // the newest kept: used now
    return out;
}

// Keeps a print: written aside, then renamed in (a reader never sees half of one). Never throws.
void keep(const fs::path& dir, const std::string& key, const std::vector<float>& out) {
    try {
        std::error_code ec;
        if (fs::exists(fs::symlink_status(dir, ec)) && !fs::is_directory(fs::symlink_status(dir, ec))) return;  // a link or a file
        fs::create_directories(dir, ec);
        if (ec) return;
        const fs::path tmp = dir / (key + ".part" + std::to_string(nowMs()) + std::to_string(std::hash<std::thread::id>{}(std::this_thread::get_id()) % 100000));
        {
            std::ofstream f(tmp, std::ios::binary | std::ios::trunc);
            f.write(reinterpret_cast<const char*>(out.data()), std::streamsize(out.size() * sizeof(float)));
            f.close();
            if (!f) {
                fs::remove(tmp, ec);
                return;
            }
        }
        fs::rename(tmp, dir / (key + ".f32"), ec);
        if (ec) fs::remove(tmp, ec);
        trimPrintCache(dir);
    } catch (...) {
    }
}

// A print through the cache: the kept one when there is one, else made and kept. `make` gives a fresh input each
// call (the notes chase on a ChainInput's first call).
std::vector<float> cachedPrint(const fs::path& cache, const std::string& chainKey, const std::function<ChainInput()>& make,
                               const std::function<std::vector<float>(const ChainInput&)>& print, int64_t at, int64_t frames, int rate,
                               double bpm, int sigNum, int sigDen, const std::atomic<bool>& cancel, std::atomic<int64_t>& done,
                               bool side = false) {
    if (cache.empty() || chainKey.empty() || uint64_t(frames) * 8 > (512ull << 20)) return print(make());  // over ~23 min: not kept
    const std::string key = inputKey(chainKey, make(), at, frames, rate, bpm, sigNum, sigDen, cancel, side);
    auto kept = readKept(cache / (key + ".f32"), frames);
    if (!kept.empty()) {
        done.store(frames, std::memory_order_relaxed);
        return kept;
    }
    auto out = print(make());
    keep(cache, key, out);
    return out;
}

// A track's (or Main's) chain fed what plays into it, its notes included.
std::vector<float> printChain(Chain& chain, const std::string& chainKey, const fs::path& cache, int index, const daw::Snapshot& view,
                              const daw::Prints* prints, int64_t at, int64_t frames, int rate, double bpm, int sigNum, int sigDen,
                              const std::atomic<bool>& cancel, std::atomic<int64_t>& done) {
    const auto make = [&]() -> ChainInput {
        auto rb = std::make_shared<daw::RouteBuffers>();
        auto first = std::make_shared<bool>(true);
        return [&view, index, at, prints, rb, first](int64_t pos, float* l, float* r, int k, daw::NoteEvent* ev, int maxEv,
                                                     float* const* side) {
            daw::printInput(view, index, at + pos, l, r, k, prints, *rb);
            if (side) daw::printSide(view, index, at + pos, side[0], side[1], k);
            if (index < 0) return 0;
            const int n = daw::noteEvents(view, index, at + pos, k, ev, maxEv, *first);
            *first = false;
            return n;
        };
    };
    // A user device's sidechain (TrackPlay::side): its track's audio before its plug-ins goes along.
    const bool side = index >= 0 && size_t(index) < view.tracks.size() && view.tracks[size_t(index)].side >= 0;
    return cachedPrint(cache, chainKey, make,
                       [&](const ChainInput& input) { return printWith(chain, input, at, frames, rate, bpm, sigNum, sigDen, cancel, done, side); },
                       at, frames, rate, bpm, sigNum, sigDen, cancel, done, side);
}

}  // namespace

int64_t ringOut(const std::map<int, std::vector<float>>& prints, int64_t at, int64_t frames, int64_t end) {
    const int64_t from = end - at;
    int64_t last = from - 1;
    for (const auto& [i, p] : prints)
        for (int64_t k = frames - 1; k > last; --k)
            if (std::fabs(p[size_t(k)]) >= kSilent || std::fabs(p[size_t(frames + k)]) >= kSilent) {
                last = k;
                break;
            }
    return std::max<int64_t>(0, last + 1 - from);
}

void trimPrintCache(const fs::path& dir) {
    std::error_code ec;
    struct Kept {
        fs::path p;
        fs::file_time_type t;
        uint64_t b;
    };
    std::vector<Kept> all;
    for (fs::directory_iterator it(dir, ec), end; !ec && it != end; it.increment(ec)) {
        const auto st = it->symlink_status(ec);
        if (ec || !fs::is_regular_file(st)) continue;
        const auto name = it->path().filename().string();
        if (it->path().extension() != ".f32") {  // a print half written by a run that ended: gone after a day
            if (name.find(".part") != std::string::npos && fs::last_write_time(it->path(), ec) < fs::file_time_type::clock::now() - std::chrono::hours(24))
                fs::remove(it->path(), ec);
            continue;
        }
        all.push_back({it->path(), fs::last_write_time(it->path(), ec), uint64_t(fs::file_size(it->path(), ec))});
    }
    std::sort(all.begin(), all.end(), [](const Kept& a, const Kept& b) { return a.t > b.t; });
    uint64_t sum = 0;
    for (const auto& k : all)
        if ((sum += k.b) > kCacheBytes) fs::remove(k.p, ec);
}

fs::path printCacheDir() {
    const char* env = std::getenv("TOGEDA_CACHE");
    if (env && *env) return fs::u8path(env) / "Prints";
    const char* home = std::getenv("HOME");
    const fs::path h = home && *home ? fs::u8path(home) : fs::temp_directory_path();
#if defined(__APPLE__)
    return h / "Library" / "Caches" / "Togeda" / "Prints";
#else
    const char* xdg = std::getenv("XDG_CACHE_HOME");
    return (xdg && *xdg ? fs::u8path(xdg) / "togeda" : h / ".cache" / "togeda") / "Prints";
#endif
}

std::vector<uint8_t> bextChunk(const std::string& description, double at, int rate, int channels, int bits, bool isFloat, std::time_t now) {
    const std::string history = std::string("A=") + (isFloat ? "PCM_FLOAT" : "PCM") + ",F=" + std::to_string(rate) + ",W=" +
                                std::to_string(bits) + ",M=" + (channels == 1 ? "mono" : channels == 2 ? "stereo" : "multi") + ",T=Togeda\r\n";
    const size_t size = 602 + history.size() + (history.size() % 2);
    std::vector<uint8_t> out(8 + size, 0);
    const auto ascii = [&](size_t o, const std::string& text, size_t max) {
        size_t n = std::min(text.size(), max);
        while (n > 0 && n < text.size() && (uint8_t(text[n]) & 0xc0) == 0x80) n--;  // a whole character
        std::memcpy(out.data() + o, text.data(), n);
    };
    const auto u32 = [&](size_t o, uint32_t v) { for (int b = 0; b < 4; ++b) out[o + size_t(b)] = uint8_t(v >> (8 * b)); };
    ascii(0, "bext", 4);
    u32(4, uint32_t(size));
    ascii(8, description, 256);
    ascii(8 + 256, "Togeda", 32);
    if (!now) now = std::time(nullptr);
    std::tm tm{};
    localtime_r(&now, &tm);
    char date[16], clock[16];
    std::snprintf(date, sizeof date, "%04d-%02d-%02d", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
    std::snprintf(clock, sizeof clock, "%02d:%02d:%02d", tm.tm_hour, tm.tm_min, tm.tm_sec);
    ascii(8 + 320, date, 10);
    ascii(8 + 330, clock, 8);
    const uint64_t ref = uint64_t(std::max(0.0, std::round(at * rate)));
    u32(8 + 338, uint32_t(ref & 0xffffffffu));
    u32(8 + 342, uint32_t(ref >> 32));
    out[8 + 346] = 1;  // version 1: UMID (zero), no loudness fields
    ascii(8 + 602, history, history.size());
    return out;
}

std::string sizeWords(uint64_t bytes) {
    const double mb = double(bytes) / double(1 << 20);
    if (mb < 1000) return std::to_string(std::max<long long>(1, std::llround(mb))) + " MB";
    const long long tenths = std::llround(mb / 1024 * 10);
    return std::to_string(tenths / 10) + "." + std::to_string(tenths % 10) + " GB";
}

uint64_t exportBytes(const ExportJob& job) {
    if (job.dir.empty() || job.end <= job.start) return 0;
    const int er = job.engineRate > 0 ? job.engineRate : 48000;
    const int rate = job.rate > 0 ? job.rate : er;
    const double frames = double(job.end - job.start + std::max<int64_t>(0, job.tail)) * rate / er;
    const int bytesPer = job.format == 1 ? 4 : job.format == 2 ? 2 : 3;
    double bytes = 0;
    for (const auto& p : job.passes) bytes += frames * double(p.channels > 0 ? std::min(p.channels, 2) : 2) * bytesPer + 4096;
    return uint64_t(bytes * 1.05) + (16u << 20);  // a margin: the disk shouldn't end up full to the byte
}

std::string exportPreflight(const ExportJob& job) {
    std::vector<std::shared_ptr<Chain>> chains;
    for (const auto& p : job.prints) chains.push_back(p.chain);
    if (std::string s = slotsProblem(chains); !s.empty()) return s;
    return roomProblem(job.dir, exportBytes(job));
}

std::string processPreflight(const ProcessJob& job) {
    if (std::string s = slotsProblem({job.chain}); !s.empty()) return s;
    const int er = job.engineRate > 0 ? job.engineRate : 48000;
    const double frames = double(std::max<int64_t>(0, job.to - job.from)) * er / 48000.0 + (job.tail ? double(kTailSeconds) * er : 0);
    return roomProblem(job.out.parent_path(), uint64_t(frames * (job.ch >= 0 ? 1 : 2) * 4 * 1.05) + (16u << 20));
}

ExportOut runExport(const ExportJob& job, const std::function<void(double)>& progress, const std::atomic<bool>& cancel) {
    ExportOut res;
    const KeepAwake::Scope awake("export");  // no idle sleep while it renders (deeper recs 13)
    try {
        if (job.end <= job.start) throw std::runtime_error("there is no audio to export");
        if (std::string why = exportPreflight(job); !why.empty()) throw std::runtime_error(why);
        daw::Snapshot snap;
        if (!daw::readSnapshot(job.snapshot.data(), job.snapshot.size(), snap)) throw std::runtime_error("the project didn't arrive whole");

        // ---- What the passes play (Leo 2026-11-30, rec 5) ----
        // Only the files of the tracks a pass hears (its own and every track whose audio reaches it; every track
        // for the mix or a loudness reading), and of each only the stretch the range plays (preroll and tail in):
        // a Commit Track of one track no longer decodes the whole project's audio.
        const bool printing0 = !job.prints.empty();
        const int64_t preroll = 2LL * job.engineRate;  // audio fed before a range starts, dropped (prints.ts PREROLL)
        const int64_t lo = printing0 ? std::max<int64_t>(0, job.start - preroll) : job.start, hi = job.end + job.tail;
        std::vector<char> hears(snap.tracks.size(), 0);
        {
            bool all = job.passes.empty();
            for (const auto& p : job.passes) all = all || p.track < 0 || p.measure || job.heard;
            if (all) std::fill(hears.begin(), hears.end(), char(1));
            else {
                const daw::Snapshot routes = daw::exportView(snap, -1, daw::StemMode::AsHeard, 1.0f);  // prepared: its upstream sets
                for (const auto& p : job.passes)
                    for (int u = 0; u < int(hears.size()); ++u)
                        if (u == p.track || routes.feeds(u, p.track)) hears[size_t(u)] = 1;
            }
        }
        // Per source id: the frames the range plays from it [first, last), or none.
        // A muted (or inactive) track is heard only in its own stem: its files aren't needed otherwise, so one
        // missing from the folder doesn't stop the mix (native-export-edge-test).
        std::vector<char> ownStem(snap.tracks.size(), 0);
        for (const auto& p : job.passes)
            if (p.track >= 0 && size_t(p.track) < ownStem.size()) ownStem[size_t(p.track)] = 1;
        std::map<int, std::pair<int64_t, int64_t>> spans;
        for (const auto& c : snap.clips) {
            if (c.source < 0 || c.track < 0 || size_t(c.track) >= hears.size() || !hears[size_t(c.track)]) continue;
            if (size_t(c.track) < snap.tracks.size() && snap.tracks[size_t(c.track)].mute && !ownStem[size_t(c.track)]) continue;
            const int64_t a = std::max(c.start, lo), b = std::min(c.start + c.length, hi);
            if (b <= a) continue;
            const int64_t first = c.offset + (a - c.start), last = c.offset + (b - c.start);
            auto [it, fresh] = spans.try_emplace(c.source, first, last);
            if (!fresh) it->second = {std::min(it->second.first, first), std::max(it->second.second, last)};
        }

        // ---- The files, on all cores ----
        std::vector<Decoded> decoded(job.sources.size());
        std::vector<char> ok(job.sources.size(), 0);
        std::vector<char> skipped(job.sources.size(), 0);
        for (size_t i = 0; i < job.sources.size(); ++i) skipped[i] = !spans.count(job.sources[i].id);
        {
            std::atomic<size_t> next{0};
            const unsigned n = std::max(1u, std::min<unsigned>(std::thread::hardware_concurrency(), unsigned(job.sources.size())));
            std::vector<std::thread> pool;
            for (unsigned w = 0; w < n && !job.sources.empty(); ++w)
                pool.emplace_back([&] {
                    for (size_t i; (i = next++) < job.sources.size() && !cancel.load();) {
                        const auto& s = job.sources[i];
                        if (skipped[i]) continue;  // nothing the passes hear plays it
                        std::error_code ec;
                        if (s.file.empty() || !fs::is_regular_file(s.file, ec)) continue;
                        try {  // a throw here would end the app; a file that can't be read counts as missing
                            // A warped clip's render is made from the whole file; a plain one decodes what plays. Both at
                            // the engine's rate, which the snapshot's offsets and the warp maps count in (NativeEngine::decode).
                            const auto span = spans.at(s.id);
                            const int er = job.engineRate;
                            ok[i] = s.warp ? decode(s.file, decoded[i], er) : decodeRange(s.file, decoded[i], span.first, span.second, er);
                            if (ok[i] && s.warp) ok[i] = warp(decoded[i], s.map, s.settings, er);
                        } catch (...) {
                            ok[i] = 0;
                        }
                    }
                });
            for (auto& t : pool) t.join();
        }
        if (cancel.load()) throw std::runtime_error("cancelled");
        int maxId = -1;
        for (const auto& s : job.sources) maxId = std::max(maxId, s.id);
        snap.sources.assign(size_t(std::max(0, maxId + 1)), daw::Source{});
        for (size_t i = 0; i < job.sources.size(); ++i) {
            if (skipped[i]) continue;  // silent: nothing heard plays it
            if (!ok[i]) {
                if (std::find(res.missing.begin(), res.missing.end(), job.sources[i].hash) == res.missing.end()) res.missing.push_back(job.sources[i].hash);
                continue;
            }
            if (job.sources[i].id >= 0) snap.sources[size_t(job.sources[i].id)] = daw::Source{decoded[i].data(), decoded[i].frames, decoded[i].channels};
        }
        if (!res.missing.empty()) throw std::runtime_error("some audio files aren't in the project's folder yet");
        const daw::Snapshot& raw = snap;  // exportView takes an unprepared snapshot
        const daw::Snapshot view = daw::exportView(raw, -1, daw::StemMode::AsHeard, 1.0f);
        progress(0.02);

        // ---- Plug-ins: every chain, a routing level at a time ----
        const bool printing = !job.prints.empty();
        const int64_t at = printing ? std::max<int64_t>(0, job.start - preroll) : job.start;
        const int64_t pframes = job.end - at + job.tail;
        std::map<int, std::vector<float>> made;
        daw::Prints prints;
        prints.at = at;
        prints.frames = int(std::min<int64_t>(pframes, INT32_MAX));
        prints.tracks.assign(raw.tracks.size(), nullptr);
        if (printing) {
            const uint64_t bytes = uint64_t(job.prints.size()) * uint64_t(pframes) * 8;
            if (bytes > kMaxPrintBytes)
                throw std::runtime_error("printing " + std::to_string(job.prints.size()) + " plug-in chains over this length needs about " +
                                         std::to_string(int(double(bytes) / double(1ull << 30) * 10) / 10.0).substr(0, 3) +
                                         " GB of memory, more than the 4 GB it can hold. Export a shorter range, or fewer tracks at a time");
            const std::vector<int> level = daw::printLevels(view);
            const auto levelOf = [&](int i) { return i < 0 ? INT32_MAX : i < int(level.size()) ? level[size_t(i)] : 0; };
            std::vector<ExportJob::Print> jobs = job.prints;
            // The flow's order within a level, as the page: view.order, then Main last.
            const auto orderOf = [&](int i) {
                const auto it = std::find(view.order.begin(), view.order.end(), i);
                return i < 0 ? INT32_MAX : int(it - view.order.begin());
            };
            std::stable_sort(jobs.begin(), jobs.end(), [&](const auto& a, const auto& b) {
                return levelOf(a.index) != levelOf(b.index) ? levelOf(a.index) < levelOf(b.index) : orderOf(a.index) < orderOf(b.index);
            });
            std::vector<std::atomic<int64_t>> done(jobs.size());
            for (auto& d : done) d.store(0);
            std::atomic<bool> stopAll{false};
            Ticker ticker;
            const auto tell = [&] {
                double d = 0;
                for (auto& x : done) d += double(x.load(std::memory_order_relaxed));
                progress(0.02 + 0.48 * d / double(pframes) / double(jobs.size()));
            };
            for (size_t a = 0; a < jobs.size();) {
                size_t b = a;
                while (b < jobs.size() && levelOf(jobs[b].index) == levelOf(jobs[a].index)) ++b;
                std::vector<std::vector<float>> outs(b - a);
                std::string failed;
                std::mutex fm;
                std::atomic<size_t> next{a};
                // A flag the chains watch: the person's cancel, or another chain of the level failing.
                std::thread watcher([&] {
                    while (!ticker.stopping.load()) {
                        if (cancel.load()) stopAll.store(true);
                        tell();
                        ticker.pause();
                    }
                });
                std::vector<std::thread> pool;
                const size_t n = std::min<size_t>(kPrintAtOnce, b - a);
                for (size_t w = 0; w < n; ++w)
                    pool.emplace_back([&] {
                        for (size_t i; (i = next++) < b && !stopAll.load();) {
                            try {
                                outs[i - a] = printChain(*jobs[i].chain, jobs[i].key, job.cache, jobs[i].index, view, &prints, at, pframes,
                                                         job.engineRate, job.bpm, job.sigNum, job.sigDen, stopAll, done[i]);
                            } catch (const std::exception& e) {
                                std::lock_guard<std::mutex> l(fm);
                                if (failed.empty()) failed = e.what();
                                stopAll.store(true);
                            }
                        }
                    });
                for (auto& t : pool) t.join();
                ticker.stop();
                watcher.join();
                ticker.stopping.store(false);
                if (cancel.load()) throw std::runtime_error("cancelled");
                if (!failed.empty()) throw std::runtime_error(failed);
                // A level's prints go in together, once all of them are made: the next level hears them all.
                for (size_t i = a; i < b; ++i) {
                    auto& v = made[jobs[i].index] = std::move(outs[i - a]);
                    if (jobs[i].index < 0) prints.master = v.data();
                    else if (size_t(jobs[i].index) < prints.tracks.size()) prints.tracks[size_t(jobs[i].index)] = v.data();
                }
                a = b;
            }
        }
        const daw::Prints* pp = printing ? &prints : nullptr;
        res.tail = printing ? (job.untilSilent ? ringOut(made, at, pframes, job.end) : job.tail) : 0;
        const int64_t length = job.end + res.tail - job.start;
        const int er = job.engineRate;
        const int rate = job.rate == 44100 || job.rate == 48000 || job.rate == 88200 || job.rate == 96000 ? job.rate : er;
        res.frames = rate == er ? length : daw::Resampler::outFrames(length, er, rate);
        const auto fmt = job.format == 1 ? daw::SampleFormat::Float32 : job.format == 2 ? daw::SampleFormat::Int16 : daw::SampleFormat::Int24;
        const int bytesPer = job.format == 1 ? 4 : job.format == 2 ? 2 : 3;
        std::error_code ec;
        const bool files = !job.dir.empty();  // else measured only (Measure Loudness): nothing is written
        if (files) fs::create_directories(job.dir, ec);
        if (ec) throw std::runtime_error("can't make the folder " + job.dir.string());
        const double base = printing ? 0.5 : 0.02;

        // ---- The passes, side by side ----
        res.files.resize(job.passes.size());
        std::vector<std::atomic<int64_t>> pdone(job.passes.size());
        for (auto& d : pdone) d.store(0);
        std::string failed;
        std::mutex fm;
        std::atomic<size_t> next{0};
        std::atomic<bool> stop{false};
        const auto pass = [&](size_t pi) {
            const auto& p = job.passes[pi];
            auto& f = res.files[pi];
            f.key = p.key;
            f.name = p.name;
            if (files) f.path = job.dir / fs::u8path(p.name);  // as freeName checked it
            daw::Exporter ex(daw::exportView(raw, p.track, job.heard ? daw::StemMode::AsHeard : daw::StemMode::ForMixing, job.masterGain),
                             // 0: as the track plays (the window with no WebAssembly can't ask its own engine)
                             p.channels > 0 ? std::clamp(p.channels, 1, 2) : std::clamp(daw::trackChannels(raw, p.track), 1, 2),
                             job.end + res.tail, job.start, p.track < 0);
            const int ch = ex.channels();
            f.channels = ch;
            std::unique_ptr<daw::Resampler> rs = rate != er ? std::make_unique<daw::Resampler>(er, rate, ch) : nullptr;
            std::unique_ptr<daw::LoudnessMeter> meter = p.measure && ch == 2 ? std::make_unique<daw::LoudnessMeter>(rate) : nullptr;
            uint8_t head[daw::kWavHeaderMax];
            const int hn = daw::wavHeader(head, ch, rate, fmt, res.frames);
            std::vector<uint8_t> h(head, head + hn);  // past 4 GB an RF64 (deeper recs 11)
            if (job.bext) h = daw::wav::withChunk(h.data(), int(h.size()), bextChunk(p.description, job.stampAt, rate, ch, bytesPer * 8, fmt == daw::SampleFormat::Float32));
            if (job.acidBpm > 0) {  // the tempo, for Live, Logic and Togeda (deeper recs 12)
                const auto beats = uint32_t(std::llround(double(res.frames) / rate * job.acidBpm / 60.0));
                h = daw::wav::withChunk(h.data(), int(h.size()), daw::wav::acidChunk(job.acidBpm, beats, job.acidNum, job.acidDen));
            }
            if (!job.tempoNote.empty()) h = daw::wav::withChunk(h.data(), int(h.size()), daw::wav::ixmlChunk(job.tempoNote));
            std::ofstream file;
            if (files) {
                file.open(f.path, std::ios::binary | std::ios::trunc);
                if (!file) throw std::runtime_error("can't write " + f.path.string());
                file.write(reinterpret_cast<const char*>(h.data()), std::streamsize(h.size()));
            }
            daw::EncodeStats stats;
            constexpr int kChunk = 8192;
            std::vector<float> l(kChunk), r(kChunk), rl, rr;
            if (rs) rl.resize(size_t(rs->maxOut(kChunk)) * 2), rr.resize(rl.size());
            std::vector<uint8_t> bytes(size_t(rs ? rl.size() : kChunk) * size_t(ch) * size_t(bytesPer));
            int64_t written = 0;
            bool flushed = false;
            for (;;) {
                if (cancel.load(std::memory_order_relaxed) || stop.load(std::memory_order_relaxed)) throw std::runtime_error("cancelled");
                int n = ex.render(l.data(), r.data(), kChunk, pp);
                const float *ol = l.data(), *orr = r.data();
                if (rs) {
                    const int room = int(rl.size());
                    int got = n ? rs->process(l.data(), r.data(), n, rl.data(), rr.data(), room) : 0;
                    if (!flushed && ex.position() >= ex.length()) {
                        got += rs->flush(rl.data() + got, rr.data() + got, room - got);
                        flushed = true;
                    }
                    if (n == 0 && got == 0) break;
                    n = got, ol = rl.data(), orr = rr.data();
                } else if (n == 0) {
                    break;
                }
                if (n == 0) continue;
                std::vector<float>* lp = rs ? &rl : &l;
                std::vector<float>* rp = rs ? &rr : &r;
                if (p.gain != 1.0f)
                    for (int i = 0; i < n; ++i) (*lp)[size_t(i)] *= p.gain, (*rp)[size_t(i)] *= p.gain;
                if (meter) meter->add(ol, orr, n);
                const size_t nb = daw::encode(ol, orr, ch, n, fmt, 1.0f, bytes.data(), stats);
                if (files && !file.write(reinterpret_cast<const char*>(bytes.data()), std::streamsize(nb)))
                    throw std::runtime_error(writeError(f.name, errno));  // a full disk stops it at once (recs 17)
                written += n;
                pdone[pi].store(std::min(ex.position() - job.start, length), std::memory_order_relaxed);
            }
            if (files) {
                if ((uint64_t(res.frames) * uint64_t(ch) * uint64_t(bytesPer)) % 2) file.put('\0');
                file.close();  // a full disk shows here
                if (!file) throw std::runtime_error(writeError(f.name, errno));
            }
            f.peakDb = stats.peak > 0 ? 20 * std::log10(double(stats.peak)) : -INFINITY;
            f.overs = stats.overs;
            std::error_code sec;  // each pass its own: passes run side by side
            f.size = files ? uint64_t(fs::file_size(f.path, sec)) : 0;
            if (meter) {
                res.lufs = meter->integrated();
                res.truePeak = meter->truePeakDb();
                res.lra = meter->range();
                res.samplePeak = meter->samplePeakDb();
            }
            (void)written;
        };
        {
            Ticker ticker;
            std::thread watcher([&] {
                while (!ticker.stopping.load()) {
                    double d = 0;
                    for (auto& x : pdone) d += double(x.load(std::memory_order_relaxed));
                    progress(base + (0.99 - base) * d / double(std::max<int64_t>(1, length)) / double(std::max<size_t>(1, job.passes.size())));
                    ticker.pause();
                }
            });
            const unsigned n = std::max(1u, std::min<unsigned>({std::thread::hardware_concurrency(), 8u, unsigned(job.passes.size())}));
            std::vector<std::thread> pool;
            for (unsigned w = 0; w < n; ++w)
                pool.emplace_back([&] {
                    for (size_t i; (i = next++) < job.passes.size() && !stop.load();) {
                        try {
                            pass(i);
                        } catch (const std::exception& e) {
                            std::lock_guard<std::mutex> l(fm);
                            if (failed.empty()) failed = e.what();
                            stop.store(true);
                        }
                    }
                });
            for (auto& t : pool) t.join();
            ticker.stop();
            watcher.join();
        }
        if (cancel.load()) throw std::runtime_error("cancelled");
        if (!failed.empty()) throw std::runtime_error(failed);
        progress(1.0);
    } catch (const std::exception& e) {
        res.error = e.what();
        // Nothing half written stays in Bounced Files.
        std::error_code ec;
        for (const auto& f : res.files)
            if (!f.path.empty()) fs::remove(f.path, ec);
        res.files.clear();
    }
    return res;
}

ProcessOut runProcess(const ProcessJob& job, const std::function<void(double)>& progress, const std::atomic<bool>& cancel) {
    ProcessOut res;
    const KeepAwake::Scope awake("export");
    try {
        if (!job.chain) throw std::runtime_error("the plug-in isn't loaded");
        if (std::string why = processPreflight(job); !why.empty()) throw std::runtime_error(why);
        // The chain runs at the engine's rate: the file is decoded at it, and the 48 kHz stretch scaled to it.
        const int er = job.engineRate > 0 ? job.engineRate : 48000;
        const auto atRate = [&](int64_t f) { return er == 48000 ? f : int64_t(std::llround(double(f) * er / 48000.0)); };
        Decoded d;
        bool ok = false;
        try {
            ok = decodeRange(job.file, d, atRate(job.from), atRate(job.to), er);  // the stretch it renders (rec 6), not the whole file
        } catch (...) {
        }
        if (!ok || d.channels < 1) throw std::runtime_error("the clip's file can't be read");
        const int64_t from = std::clamp<int64_t>(atRate(job.from), 0, d.frames), to = std::clamp<int64_t>(atRate(job.to), from, d.frames);
        const int64_t len = to - from;
        if (len <= 0) throw std::runtime_error("there is no audio to render");
        const float* a = d.data() + size_t(job.ch >= 0 && job.ch < d.channels ? job.ch : 0) * size_t(d.frames) + size_t(from);
        const float* b = job.ch < 0 && d.channels > 1 ? d.data() + size_t(d.frames) + size_t(from) : a;
        const bool mono = job.ch >= 0 || d.channels == 1;
        const int64_t frames = len + (job.tail ? int64_t(kTailSeconds) * er : 0);  // process.ts TAIL
        const ChainInput input = [&](int64_t pos, float* l, float* r, int k, daw::NoteEvent*, int, float* const*) {
            const int64_t n = std::clamp<int64_t>(len - pos, 0, k);  // past the stretch: silence
            if (n > 0) {
                std::memcpy(l, a + pos, size_t(n) * sizeof(float));
                std::memcpy(r, b + pos, size_t(n) * sizeof(float));
            }
            return 0;
        };
        std::atomic<int64_t> done{0};
        Ticker ticker;
        std::thread watcher([&] {
            while (!ticker.stopping.load()) {
                progress(0.95 * double(done.load()) / double(frames));
                ticker.pause();
            }
        });
        std::vector<float> out;
        try {
            out = cachedPrint(job.cache, job.key, [&] { return input; },
                              [&](const ChainInput& in) { return printWith(*job.chain, in, 0, frames, er, job.bpm, job.sigNum, job.sigDen, cancel, done); },
                              0, frames, er, job.bpm, job.sigNum, job.sigDen, cancel, done);
        } catch (...) {
            ticker.stop();
            watcher.join();
            throw;
        }
        ticker.stop();
        watcher.join();
        float* l = out.data();
        float* r = out.data() + size_t(frames);
        int64_t n = frames;
        if (job.tail) {
            while (n > len && std::fabs(l[n - 1]) < kSilent && std::fabs(r[n - 1]) < kSilent) n--;
            const int64_t f = std::min<int64_t>(96, n);  // process.ts END_FADE, so the last sample doesn't click
            for (int64_t i = 0; i < f; ++i) {  // in double, rounded once, as the page's Float32Array does it
                const double g = double(i) / double(f);
                l[n - 1 - i] = float(double(l[n - 1 - i]) * g);
                r[n - 1 - i] = float(double(r[n - 1 - i]) * g);
            }
        }
        if (mono)
            for (int64_t i = 0; i < n; ++i) l[i] = (l[i] + r[i]) / 2;
        const int ch = mono ? 1 : 2;
        uint8_t head[daw::kWavHeaderMax];
        // Written at the chain's rate (the engine resamples a file to its own rate when it plays it).
        const int hn = daw::wavHeader(head, ch, er, daw::SampleFormat::Float32, n);
        const std::vector<uint8_t> h = daw::wav::withChunk(head, hn, bextChunk(job.description, job.stampAt, er, ch, 32, true));
        std::error_code ec;
        fs::create_directories(job.out.parent_path(), ec);
        std::ofstream file(job.out, std::ios::binary | std::ios::trunc);
        if (!file) throw std::runtime_error("can't write " + job.out.string());
        file.write(reinterpret_cast<const char*>(h.data()), std::streamsize(h.size()));
        daw::EncodeStats stats;
        std::vector<uint8_t> bytes(size_t(8192) * size_t(ch) * 4);
        for (int64_t pos = 0; pos < n; pos += 8192) {
            if (cancel.load()) throw std::runtime_error("cancelled");  // the catch removes what was written
            const int k = int(std::min<int64_t>(8192, n - pos));
            const size_t nb = daw::encode(l + pos, r + pos, ch, k, daw::SampleFormat::Float32, 1.0f, bytes.data(), stats);
            if (!file.write(reinterpret_cast<const char*>(bytes.data()), std::streamsize(nb)))
                throw std::runtime_error(writeError(job.out.filename().string(), errno));  // the catch removes it (recs 17)
        }
        file.close();
        if (!file) throw std::runtime_error(writeError(job.out.filename().string(), errno));
        res.channels = ch;
        res.frames = er == 48000 ? n : int64_t(std::llround(double(n) * 48000.0 / er));
        res.size = uint64_t(fs::file_size(job.out, ec));
        progress(1.0);
    } catch (const std::exception& e) {
        res.error = e.what();
        std::error_code ec;
        fs::remove(job.out, ec);
    }
    return res;
}

}  // namespace bridge
