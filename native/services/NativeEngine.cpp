#include "NativeEngine.h"

#include <algorithm>
#include <bit>
#include <chrono>
#include <ctime>
#include <cmath>
#include <cstdio>
#include <cstring>

#include "AudioPriority.h"
#include "KeepAwake.h"
#include "Protocol.h"
#include "SendHeader.h"
#include "ShmWait.h"
#include "daw/media.h"
#include "daw/snapshot_io.h"
#include "daw/words.h"

namespace bridge {

namespace {

// The decoders pull from a file on disk.
class FileReader : public daw::media::Reader {
public:
    explicit FileReader(std::FILE* f) : f_(f) {}
    size_t read(void* dst, size_t size) override { return std::fread(dst, 1, size, f_); }
    bool seek(int64_t offset, int origin) override {
        return seekFile(f_, offset, origin == 0 ? SEEK_SET : origin == 1 ? SEEK_CUR : SEEK_END);
    }
    int64_t tell() override { return tellFile(f_); }

private:
    std::FILE* f_;
};

// A transport request: command in the low byte, a generation above it, so the pager and the audio thread
// act on exactly the request they saw (a second Play never rides on the first's cue).
constexpr uint64_t cmdMake(int cmd, uint64_t gen) { return (gen << 8) | uint64_t(cmd); }
constexpr int cmdOf(uint64_t p) { return int(p & 0xff); }
constexpr uint64_t genOf(uint64_t p) { return p >> 8; }

bool sameRender(const NativeEngine::Render& a, const NativeEngine::Render& b) {
    if (a.blob != b.blob || a.settings.mode != b.settings.mode || a.settings.transpose != b.settings.transpose ||
        a.settings.formants != b.settings.formants || a.map.size() != b.map.size())
        return false;
    for (std::size_t i = 0; i < a.map.size(); ++i)
        if (a.map[i].out != b.map[i].out || a.map[i].src != b.map[i].src) return false;
    return true;
}

}  // namespace

NativeEngine::NativeEngine(Locate locate, fs::path cacheDir, int rate)
    : rate_(validRate(rate) ? rate : kDefaultRate), locate_(std::move(locate)), cacheDir_(std::move(cacheDir)) {
    player_.declick = true;
    player_.live = &liveControls_;
    links_ = std::make_unique<daw::BridgeLink[]>(daw::kBridgeLinks);  // zeroed: every link off
    for (int k = 0; k < daw::kBridgeLinks; ++k) links_[k].minAhead.store(0x7fffffff, std::memory_order_relaxed);
    streams_ = std::make_unique<daw::BridgeStreams>(links_.get());
    streams_->smooth = true;  // as the output: moves ramp, live drags count
    streams_->live = &liveControls_;
    monNow_ = std::make_unique<MonCfg>(nullptr, -1, -1, ++monGen_);  // monitoring off
    monCfg_.store(monNow_.get(), std::memory_order_release);
    // A thread that can't start leaves the ones already running joinable, and the destructor of a half-made
    // engine never runs: stop and join them here before the error goes on.
    try {
        for (int i = 0; i < kLoaders; ++i) loaderThreads_.emplace_back([this] { loader(); });
        publisherThread_ = std::thread([this] { publisher(); });
        linkThread_ = std::thread([this] { linkThread(); });
        pagerThread_ = std::thread([this] { pager(); });
        trimCache();  // what an earlier session left past the cap, or half written
        // Live warp streams' workers (as the Wasm shell's streamWorker): a block for
        // each stream that needs one; when they have enough, look again in 2 ms.
        for (int i = 0; i < kStreamWorkers; ++i)
            streamThreads_.emplace_back([this, i] {
                AudioHelper rt(0.5);  // makes sound for the output: its priority and workgroup
                while (!linkQuit_.load(std::memory_order_relaxed)) {
                    rt.refresh();
                    const uint32_t bell = warpBell_.load(std::memory_order_acquire);
                    const int did = warp_.work(i, kStreamWorkers);
                    if (did == 2) continue;
                    // A new stream (an edit) or a Play rings them: its first blocks start at once, not at the next look.
                    if (!linkQuit_.load(std::memory_order_relaxed)) shm::waitHere(&warpBell_, bell, did == 1 ? 2000 : 10000);
                }
            });
    } catch (...) {
        joinWorkers();
        throw;
    }
}

void NativeEngine::joinWorkers() {
    linkQuit_ = true;
    linkBell_.fetch_add(1, std::memory_order_seq_cst);
    shm::wakeHere(&linkBell_);
    pagerBell_.fetch_add(1, std::memory_order_seq_cst);
    shm::wakeHere(&pagerBell_);
    ringWarp();
    if (linkThread_.joinable()) linkThread_.join();
    if (pagerThread_.joinable()) pagerThread_.join();  // ends with linkQuit_ too
    for (auto& t : streamThreads_)
        if (t.joinable()) t.join();
    unwire();
    {
        std::lock_guard<std::mutex> l(mutex_);
        quit_ = true;
    }
    wake_.notify_all();
    publishWake_.notify_all();
    for (auto& t : loaderThreads_)
        if (t.joinable()) t.join();
    if (publisherThread_.joinable()) publisherThread_.join();
}

NativeEngine::~NativeEngine() {
    if (recording()) recordStop();
    KeepAwake::set("play", false);
    monitor(-1, -1, nullptr);
    joinWorkers();
    // The output is stopped before this (NativeOut), so nothing renders any more.
    delete pending_.exchange(nullptr);
    delete current_;
    delete replaced_;
    for (auto& r : retired_) delete r.exchange(nullptr);
}

bool NativeEngine::setSong(const std::vector<uint8_t>& snapshot, const std::vector<std::pair<int, std::string>>& sources,
                           const std::map<std::string, Render>& renders) {
    // Read once: publish copies it with the sources decoded so far.
    daw::Snapshot parsed;
    if (!daw::readSnapshot(snapshot.data(), snapshot.size(), parsed)) return false;
    // The files it plays: its sources that are files, and the files its renders are made from.
    std::set<std::string> files;
    for (const auto& [id, key] : sources) {
        if (auto r = renders.find(key); r != renders.end()) files.insert(r->second.blob);
        else files.insert(key);
    }
    // Looked for on disk only when not decoded, not found before and not known missing (Play looks for those
    // again): an edit doesn't check every file of the song.
    std::vector<std::string> look;
    {
        std::lock_guard<std::mutex> l(mutex_);
        for (const auto& hash : files) {
            if (renders.count(hash) || files_.count(hash) || failed_.count(hash)) continue;
            if (const auto p = paths_.find(hash); p != paths_.end() && !p->second.empty()) continue;
            look.push_back(hash);
        }
    }
    std::map<std::string, fs::path> found;
    for (const auto& hash : look) found[hash] = locate_ ? locate_(hash) : fs::path();
    bool released = false;  // a disk-played file the song let go of: the cache may be over its cap with nothing protecting it now
    {
        std::lock_guard<std::mutex> l(mutex_);
        songGen_.fetch_add(1, std::memory_order_relaxed);
        base_ = std::move(parsed);
        hasBase_ = true;
        sourceIds_ = sources;
        renders_ = renders;
        for (auto& [hash, path] : found)
            if (!files_.count(hash)) paths_[hash] = path;
        // Let go of what the song doesn't use any more (the audio thread's song keeps its own until it's replaced).
        std::set<std::string> keep = files;
        for (const auto& [id, key] : sources) keep.insert(key);
        for (auto it = files_.begin(); it != files_.end();) {
            if (keep.count(it->first)) {
                ++it;
                continue;
            }
            if (it->second && !it->second->cache.empty()) released = true;
            it = files_.erase(it);
        }
        for (auto it = failed_.begin(); it != failed_.end();) it = keep.count(*it) ? std::next(it) : failed_.erase(it);
        for (auto it = memCopies_.begin(); it != memCopies_.end();) {
            if (keep.count(it->first)) { ++it; continue; }
            streamRetired_.push_back(it->second);  // a worker may still read it
            it = memCopies_.erase(it);
        }
        publish();
    }
    wake_.notify_all();  // files it needs that aren't decoded yet
    freeRetired();
    if (released) trimCache();  // what the old song protected may go now
    return true;
}

void NativeEngine::publish() {
    dirty_ = false;
    published_ = files_.size();
    lastPublish_ = std::chrono::steady_clock::now();
    if (!hasBase_) return;
    auto* song = new Song();
    song->snapshot = base_;
    int most = -1;
    for (const auto& [id, hash] : sourceIds_) most = std::max(most, id);
    song->snapshot.sources.assign(std::size_t(most + 1), daw::Source{});
    std::vector<std::vector<std::shared_ptr<Decoded>>> byId(std::size_t(most + 1));  // the decoded files of each source id
    for (const auto& [id, hash] : sourceIds_) {
        if (id < 0) continue;
        const auto it = files_.find(hash);
        if (it == files_.end()) continue;
        if (it->second) byId[std::size_t(id)].push_back(it->second);
        if (!it->second) continue;
        Decoded& d = *it->second;
        if (!d.pages.empty())  // from disk: the pager keeps its pages in the pool
            song->snapshot.sources[std::size_t(id)] =
                daw::Source{nullptr, d.frames, d.channels, d.pages.data(), pool_.data(), d.fades};
        else
            song->snapshot.sources[std::size_t(id)] = daw::Source{d.planar.data(), d.frames, d.channels};
        song->keep.push_back(it->second);
    }
    // The clips of files played from disk, for the pager.
    auto uses = std::make_shared<std::vector<Use>>();
    for (const auto& c : song->snapshot.clips) {
        if (c.source < 0 || std::size_t(c.source) >= song->snapshot.sources.size() || !song->snapshot.sources[std::size_t(c.source)].pages)
            continue;
        for (const auto& d : byId[std::size_t(c.source)]) uses->push_back({d, c.start, c.length, c.offset});
    }
    uses_ = std::move(uses);  // the pager takes this whole list with one pointer copy
    // Warped clips whose render isn't made yet play a live stream of it.
    planStreams(*song);
    song->snapshot.streams = &warp_;
    song->snapshot.seq = ++seq_;
    song->snapshot.pageFades = true;  // a page late: fade, don't cut (as the page's playback)
    song->snapshot.prepare();
    {  // which lanes take each link's processed audio (a short lead for it must leave them room)
        const daw::Snapshot& sn = song->snapshot;
        uint64_t below[daw::kBridgeLinks] = {};
        const int n = int(std::min<std::size_t>(sn.tracks.size(), daw::kMaxTracks));
        for (int from = 0; from < n; ++from) {
            const int k = sn.tracks[std::size_t(from)].link;
            if (k < 0 || k >= daw::kBridgeLinks) continue;
            for (int to = 0; to < n; ++to) {
                const int d = sn.tracks[std::size_t(to)].link;
                if (to != from && d >= 0 && d < daw::kBridgeLinks && sn.feeds(from, to)) below[k] |= uint64_t(1) << d;
            }
            if (sn.masterLink >= 0 && sn.masterLink < daw::kBridgeLinks) below[k] |= uint64_t(1) << sn.masterLink;
        }
        for (int k = 0; k < daw::kBridgeLinks; ++k) below_[k].store(below[k], std::memory_order_relaxed);
    }
    delete pending_.exchange(song, std::memory_order_acq_rel);
    // A new song's first pages are read now, not at the pager's next look.
    pagerBell_.fetch_add(1, std::memory_order_release);
    shm::wakeHere(&pagerBell_);
}

// ---------- Live warp streams (daw/stream.h) ----------

std::shared_ptr<NativeEngine::Decoded> NativeEngine::memoryCopy(const Decoded& d) {
    if (d.cache.empty() || d.frames <= 0 || d.channels <= 0) return nullptr;
    std::FILE* f = openFile(d.cache, "rb");
    if (!f) return nullptr;
    const std::size_t ch = std::size_t(d.channels), n = std::size_t(d.frames);
    std::vector<float> inter(n * ch);
    const std::size_t got = std::fread(inter.data(), sizeof(float) * ch, n, f);
    std::fclose(f);
    if (got != n) return nullptr;
    auto m = std::make_shared<Decoded>();
    m->channels = d.channels;
    m->frames = d.frames;
    m->planar.resize(n * ch);
    for (std::size_t i = 0; i < n; ++i)
        for (std::size_t c = 0; c < ch; ++c) m->planar[c * n + i] = inter[i * ch + c];
    return m;
}

std::shared_ptr<NativeEngine::Decoded> NativeEngine::inMemory(const std::string& hash) {
    const auto it = files_.find(hash);
    if (it == files_.end() || !it->second) return nullptr;
    if (!it->second->planar.empty()) return it->second;
    if (const auto m = memCopies_.find(hash); m != memCopies_.end()) return m->second;
    memWanted_.insert(hash);  // the loader reads it in, then publishes again
    wake_.notify_all();
    return nullptr;
}

// Which warped clips play a stream: those whose render (a key in renders_) isn't
// decoded here yet, plus those of a stream still playing on after its render
// arrived (it hands back at the next jump). One stream per render key and
// channel; the stream's spans are where those clips play.
void NativeEngine::planStreams(Song& song) {
    auto& clips = song.snapshot.clips;
    std::map<int, std::string> keyOf;
    for (const auto& [id, key] : sourceIds_) keyOf[id] = key;
    // Streams that handed back to their render: their slots are free again.
    for (auto it = streamSlots_.begin(); it != streamSlots_.end();) {
        if (warp_.done(it->first)) {
            warp_.set(it->first, nullptr);
            streamRetired_.push_back(it->second.src);
            it = streamSlots_.erase(it);
        } else {
            ++it;
        }
    }
    struct Want {
        std::vector<daw::ClipPlay*> clips;
    };
    std::map<std::pair<std::string, int>, Want> want;
    for (auto& c : clips) {
        c.stream = -1;  // the page's stream slots mean nothing here
        const auto k = keyOf.find(c.source);
        if (k == keyOf.end() || !renders_.count(k->second)) continue;
        bool streaming = false;
        for (const auto& [slot, use] : streamSlots_)
            if (use.key == k->second && use.channel == c.channel) streaming = true;
        if (files_.count(k->second) && !streaming) continue;  // its render is here: it plays that
        want[{k->second, c.channel}].clips.push_back(&c);
    }
    std::set<int> keepSlots;
    for (auto& [kc, w] : want) {
        const auto& [key, channel] = kc;
        const Render& spec = renders_[key];
        // Streams render from the file itself (Complex stretch, as the page's): Repitch
        // is the same map pitched by its speed; Beats streams as Complex, as in the page.
        const auto src = inMemory(spec.blob);
        if (!src || spec.map.size() < 2) continue;
        int slot = -1;
        for (const auto& [sl, use] : streamSlots_)
            if (use.key == key && use.channel == channel) slot = sl;
        for (int i = 0; slot < 0 && i < daw::WarpStreams::kSlots; ++i)
            if (!streamSlots_.count(i)) slot = i;
        if (slot < 0) continue;  // every slot plays: this clip waits for its render
        const bool ready = files_.count(key) > 0;
        auto plan = std::make_unique<daw::StreamPlan>();
        plan->src = daw::Source{src->planar.data(), src->frames, src->channels};
        plan->channel = channel;
        for (const auto& p : spec.map) {
            plan->map.push_back(p.out);
            plan->map.push_back(p.src);
        }
        if (spec.settings.mode == daw::media::WarpMode::Repitch) {
            const auto& a = spec.map.front();
            const auto& b = spec.map.back();
            const double speed = b.out > a.out ? (b.src - a.src) / (b.out - a.out) : 1.0;  // source frames per render frame
            plan->transpose = speed > 0 ? float(12.0 * std::log2(speed)) : 0.0f;
            plan->formants = false;
        } else {
            plan->transpose = float(spec.settings.transpose);
            plan->formants = spec.settings.mode == daw::media::WarpMode::Complex && spec.settings.formants;
        }
        plan->core = std::hash<std::string>{}(key + "#" + std::to_string(channel));
        std::string sig = std::to_string(ready);
        for (daw::ClipPlay* c : w.clips) {
            plan->spans.push_back({c->start, c->length, c->offset});
            sig += "|" + std::to_string(c->start) + "," + std::to_string(c->length) + "," + std::to_string(c->offset);
        }
        plan->ready = ready;
        StreamUse& use = streamSlots_[slot];
        if (use.sig != sig || use.src != src) {
            if (use.src && use.src != src) streamRetired_.push_back(use.src);
            use.key = key;
            use.channel = channel;
            use.src = src;
            use.sig = sig;
            warp_.set(slot, std::move(plan));
            ringWarp();
        }
        keepSlots.insert(slot);
        for (daw::ClipPlay* c : w.clips) {
            c->stream = slot;
            c->streamAt = c->offset;
        }
    }
    // Streams nothing plays any more.
    for (auto it = streamSlots_.begin(); it != streamSlots_.end();) {
        if (keepSlots.count(it->first)) { ++it; continue; }
        warp_.set(it->first, nullptr);
        streamRetired_.push_back(it->second.src);
        it = streamSlots_.erase(it);
    }
}

void NativeEngine::freeRetired() {
    {
        std::lock_guard<std::mutex> l(mutex_);
        warp_.collect();
        std::erase_if(streamRetired_, [&](const std::shared_ptr<Decoded>& d) { return !d || !warp_.uses(d->planar.data()); });
    }
    const uint32_t w = retireW_.load(std::memory_order_acquire);
    uint32_t r = retireR_.load(std::memory_order_relaxed);
    while (r != w) {
        delete retired_[r % kRetired].exchange(nullptr);
        retireR_.store(++r, std::memory_order_release);  // the slot is empty: the audio thread may use it again
    }
}

std::shared_ptr<NativeEngine::Decoded> NativeEngine::decode(const fs::path& file, const std::string& hash, std::string& error) {
    std::FILE* f = openFile(file, "rb");
    if (!f) {
        error = "can't open";
        return nullptr;
    }
    FileReader reader(f);
    auto dec = daw::media::Decoder::open(reader, error);
    if (!dec) {
        std::fclose(f);
        return nullptr;
    }
    const auto info = dec->info();
    const int channels = int(std::max<uint32_t>(1, info.channels));
    // Long files play from disk, as in the page (stereo or mono; more channels stay in memory).
    if (!cacheDir_.empty() && channels <= 2 && info.rate > 0 &&
        int64_t(daw::media::Resampler::outputFrames(info.frames, info.rate, uint32_t(rate_))) >= kDiskFrames) {
        auto d = decodeToDisk(*dec, hash, error);
        std::fclose(f);
        return d;
    }
    std::vector<float> inter;
    inter.reserve(std::size_t(info.frames) * std::size_t(channels));
    std::vector<float> buf(4096 * std::size_t(channels));
    for (size_t n; (n = dec->read(buf.data(), 4096)) > 0;) inter.insert(inter.end(), buf.begin(), buf.begin() + std::ptrdiff_t(n * std::size_t(channels)));
    std::fclose(f);
    if (info.rate != uint32_t(rate_) && info.rate > 0) {  // the engine plays at the project's rate
        daw::media::Resampler rs(info.rate, uint32_t(rate_), uint32_t(channels));
        std::vector<float> out;
        rs.process(inter.data(), inter.size() / std::size_t(channels), out);
        rs.flush(out);
        inter.swap(out);
    }
    auto d = std::make_shared<Decoded>();
    d->channels = channels;
    d->frames = int64_t(inter.size() / std::size_t(channels));
    d->planar.resize(inter.size());
    for (int64_t i = 0; i < d->frames; ++i)
        for (int c = 0; c < channels; ++c) d->planar[std::size_t(c) * std::size_t(d->frames) + std::size_t(i)] = inter[std::size_t(i) * std::size_t(channels) + std::size_t(c)];
    return d;
}

std::shared_ptr<NativeEngine::Decoded> NativeEngine::render(const Render& r, std::string& error) {
    std::shared_ptr<Decoded> from, memory;
    {
        std::lock_guard<std::mutex> l(mutex_);
        const auto it = files_.find(r.blob);
        if (it != files_.end()) from = it->second;
        if (from && from->planar.empty())
            if (const auto m = memCopies_.find(r.blob); m != memCopies_.end()) memory = m->second;  // the live stream's copy
    }
    if (!from || from->frames <= 0) {
        error = "no source";
        return nullptr;
    }
    if (from->planar.empty()) from = memory ? memory : memoryCopy(*from);  // played from disk: its decoded copy, read whole
    if (!from) {
        error = "can't read the file";
        return nullptr;
    }
    const auto ch = std::size_t(from->channels), n = std::size_t(from->frames);
    std::vector<float> inter(n * ch);
    for (std::size_t i = 0; i < n; ++i)
        for (std::size_t c = 0; c < ch; ++c) inter[i * ch + c] = from->planar[c * n + i];
    const auto out = daw::media::renderClip(inter.data(), n, uint32_t(ch), uint32_t(rate_), r.map, r.settings);
    if (out.empty()) {
        error = "could not warp";
        return nullptr;
    }
    auto d = std::make_shared<Decoded>();
    d->channels = int(ch);
    d->frames = int64_t(out.size() / ch);
    d->planar.resize(out.size());
    for (int64_t i = 0; i < d->frames; ++i)
        for (std::size_t c = 0; c < ch; ++c) d->planar[c * std::size_t(d->frames) + std::size_t(i)] = out[std::size_t(i) * ch + c];
    return d;
}

// A long file decoded once into the cache folder (kept for the next time), then paged.
std::shared_ptr<NativeEngine::Decoded> NativeEngine::decodeToDisk(daw::media::Decoder& dec, const std::string& hash, std::string& error) {
    const auto info = dec.info();
    const uint32_t ch = std::max<uint32_t>(1, info.channels);
    std::error_code ec;
    fs::create_directories(cacheDir_, ec);
    // 48 kHz copies keep their old names (hash.f32); another rate's is hash@rate.f32.
    const std::string stem = rate_ == kDefaultRate ? hash : hash + "@" + std::to_string(rate_);
    const fs::path cache = cacheDir_ / (stem + ".f32");
    const uint64_t want = info.rate == uint32_t(rate_) ? info.frames : daw::media::Resampler::outputFrames(info.frames, info.rate, uint32_t(rate_));
    int64_t frames = 0;
    if (fs::is_regular_file(cache, ec) && fs::file_size(cache, ec) == want * ch * sizeof(float)) {
        frames = int64_t(want);
        fs::last_write_time(cache, fs::file_time_type::clock::now(), ec);  // used now: the last to go
    } else {
        const fs::path tmp = cacheDir_ / (stem + ".f32.part");
        std::FILE* out = openFile(tmp, "wb");
        if (!out) {
            error = "can't write the cache";
            return nullptr;
        }
        std::unique_ptr<daw::media::Resampler> rs;
        if (info.rate != uint32_t(rate_)) rs = std::make_unique<daw::media::Resampler>(info.rate, uint32_t(rate_), ch);
        std::vector<float> buf(4096 * std::size_t(ch)), res;
        bool ok = true;
        const auto put = [&](const float* p, std::size_t n) {
            ok = ok && std::fwrite(p, sizeof(float) * ch, n, out) == n;
            frames += int64_t(n);
        };
        for (size_t n; ok && (n = dec.read(buf.data(), 4096)) > 0;) {
            if (!rs) put(buf.data(), n);
            else {
                res.clear();
                rs->process(buf.data(), n, res);
                put(res.data(), res.size() / ch);
            }
        }
        if (rs) {
            res.clear();
            rs->flush(res);
            put(res.data(), res.size() / ch);
        }
        ok = (std::fclose(out) == 0) && ok;
        if (!ok || frames <= 0) {
            fs::remove(tmp, ec);
            error = "can't write the cache";
            return nullptr;
        }
        fs::rename(tmp, cache, ec);
        if (ec) {
            error = "can't write the cache";
            return nullptr;
        }
        trimCache();  // the new copy is in use (its song is decoding it), so it stays
    }
    auto d = std::make_shared<Decoded>();
    d->channels = int(ch);
    d->frames = frames;
    d->cache = cache;
    d->pages.assign(std::size_t((frames + daw::kPageFrames - 1) >> daw::kPageShift), 0u);
    {
        std::lock_guard<std::mutex> l(mutex_);
        if (pool_.empty()) {  // once, before any song names a paged source
            pool_.assign(std::size_t(kSlots) * daw::kPageFrames * daw::kPageChannels, 0.0f);
            slotUse_.assign(kSlots, SlotUse{});
            for (int i = kSlots - 1; i >= 0; --i) freeSlots_.push_back(i);
        }
    }
    pagerWake_.fetch_add(1, std::memory_order_relaxed);
    return d;
}

// The Native Cache kept under its cap: the least recently used decoded copies
// go first (a copy's time is when it was last decoded or opened), never one a
// song here holds, nor one being written (.part, whose song holds its hash).
void NativeEngine::trimCache() {
    if (cacheDir_.empty()) return;
    std::set<std::string> inUse;
    {
        std::lock_guard<std::mutex> l(mutex_);
        for (const auto& [hash, d] : files_) inUse.insert(hash);
        for (const auto& [id, key] : sourceIds_) inUse.insert(key);
        for (const auto& [key, r] : renders_) inUse.insert(r.blob);
    }
    struct Entry {
        fs::path path;
        uint64_t size;
        fs::file_time_type at;
    };
    std::vector<Entry> all;
    uint64_t total = 0;
    std::error_code ec;
    for (const auto& e : fs::directory_iterator(cacheDir_, ec)) {
        if (!e.is_regular_file(ec)) continue;
        const std::string name = e.path().filename().string();
        const bool part = name.size() > 9 && name.compare(name.size() - 9, 9, ".f32.part") == 0;
        const bool copy = name.size() > 4 && name.compare(name.size() - 4, 4, ".f32") == 0;
        if (!part && !copy) continue;
        const uint64_t size = e.file_size(ec);
        total += size;
        const std::string hash = name.substr(0, name.find('.'));
        if (part && !inUse.count(hash)) {  // left by a write that never finished
            if (fs::remove(e.path(), ec)) total -= std::min(total, size);
            continue;
        }
        if (part || inUse.count(hash)) continue;  // in use: never removed
        all.push_back({e.path(), size, e.last_write_time(ec)});
    }
    const uint64_t cap = cacheLimit_.load(std::memory_order_relaxed);
    if (total <= cap) return;
    std::sort(all.begin(), all.end(), [](const Entry& a, const Entry& b) { return a.at < b.at; });
    for (const Entry& e : all) {
        if (total <= cap) break;
        if (fs::remove(e.path, ec)) total -= std::min(total, e.size);
    }
}

// Keeps the pages near the playhead in the pool (as web/src/arrange/streamer.ts (deleted with the web editor)):
// the clips of paged files over the next kAhead frames (and the loop's start
// when the loop wraps inside them), a page behind; anything else can be reused.
namespace {
int64_t steadyMs() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
}
}  // namespace

// Every page the clips play from `from` for kCueFrames is in the pool.
bool NativeEngine::cued(const std::vector<Use>& uses, int64_t from) {
    for (const Use& u : uses) {
        const int64_t a = std::max(from, u.start), b = std::min(from + kCueFrames, u.start + u.length);
        if (b <= a) continue;
        const int64_t s0 = std::max<int64_t>(0, u.offset + (a - u.start)), s1 = std::min(u.d->frames, u.offset + (b - u.start));
        for (int64_t p = s0 >> daw::kPageShift; s1 > s0 && p <= (s1 - 1) >> daw::kPageShift; ++p)
            if (std::size_t(p) < u.d->pages.size() && !daw::loadAcquire(&u.d->pages[std::size_t(p)])) return false;
    }
    return true;
}

// The pager rests up to `ms`, or until a Play waiting for pages has rung since `seen` (read before it looked).
void NativeEngine::restPager(uint32_t seen, int ms) {
    if (!linkQuit_.load(std::memory_order_relaxed)) shm::waitHere(&pagerBell_, seen, uint32_t(ms) * 1000);
}

void NativeEngine::pager() {
    audio_priority::userInitiated();  // keeps 8 s ahead, never before sound
    std::set<std::pair<Decoded*, int64_t>> want;
    // What the last full pass planned from. While it matches and that pass read nothing, the plan is the same.
    struct PlanKey {
        const void* uses = nullptr;
        bool ready = false, loop = false;
        int64_t page = 0, ls = 0, le = 0;
        int cmd = 0;
        bool operator==(const PlanKey&) const = default;
    };
    PlanKey lastKey;
    std::shared_ptr<const std::vector<Use>> lastUses;  // held so its address can't be reused by another list
    bool lastIdle = false;                             // the last full pass read nothing and didn't fail
    // A Play while playing: where the old place was last seen, kept wanted until kOldMs after the audio thread left it
    // (its fade-out reads on past it for Player::kDeclick frames once the new place plays).
    int64_t oldPos = -1, oldUntil = 0;
    constexpr int64_t kOldMs = 150;
    const auto restMs = [&](int playing) { return playingOrAsked() ? playing : 50; };
    while (!linkQuit_.load(std::memory_order_relaxed)) {
        const uint32_t bell = pagerBell_.load(std::memory_order_acquire);
        std::shared_ptr<const std::vector<Use>> uses;
        bool ready = false;  // the pool exists
        {
            std::lock_guard<std::mutex> l(mutex_);
            ready = !pool_.empty();
            if (ready) uses = uses_;
        }
        if (!uses || uses->empty()) {
            // Nothing plays from disk: a Play waiting for pages has none to wait for, and what an earlier song
            // left in the pool goes back.
            uint64_t pc = playCmd_.load(std::memory_order_acquire);
            if (cmdOf(pc) == 3) playCmd_.compare_exchange_strong(pc, cmdMake(1, genOf(pc)), std::memory_order_acq_rel);
            lastUses.reset();  // the old list would hold its files, and their slots, past their songs
            lastKey = PlanKey{};
            reclaimSlots(ready);
            lastIdle = false;
            restPager(bell, restMs(20));
            continue;
        }
        const int64_t pos = position_.load(std::memory_order_relaxed);
        bool loop = false;
        int64_t ls = 0, le = 0;
        if (!readLoop(loop, ls, le)) continue;  // a loop change in the middle of being written: look again
        // Play asked from elsewhere: there first. The request is read whole (its place belongs to its generation).
        const uint64_t pc = playCmd_.load(std::memory_order_acquire);
        const int cmd = cmdOf(pc);
        const int64_t from = cmd == 1 || cmd == 3 ? playFrom_.load(std::memory_order_relaxed) : pos;
        if (playCmd_.load(std::memory_order_acquire) != pc) continue;  // a new request came in: start over with it
        // Same plan as the last pass, which read nothing: only the slots are looked at again. A Play cueing its
        // pages (3) or being set up (4) is never skipped: its wait is time-based.
        // The plan is made for the whole timeline page `from` is in (see `plan`), so the key needs only that page.
        const PlanKey key{uses.get(), ready, loop, from >> daw::kPageShift, loop ? ls : 0, loop ? le : 0, cmd};
        if (lastIdle && cmd != 3 && cmd != 4 && key == lastKey) {
            if (reclaimSlots(ready)) lastIdle = false;
            restPager(bell, restMs(10));
            continue;
        }
        lastKey = key;
        lastUses = uses;
        lastIdle = false;
        // Wanted pages, the ones heard first first: a page at a time across
        // the files, so no track waits behind another's whole window, and the
        // window shortened until it fits the pool with room to spare, as the
        // page's streamer does (web/src/arrange/streamer.ts (deleted with the web editor) fitRuns). Without
        // that, from about 32 files on the last files got no pages at all and
        // their tracks played silent (Ardour benchmark 2026-11-09).
        struct Run {
            int64_t heard;
            const std::shared_ptr<Decoded>* d;  // into `uses`, which the pass holds
            int64_t first, last;
        };
        std::vector<std::pair<std::shared_ptr<Decoded>, int64_t>> order;
        // The windows are those of every place in `from`'s timeline page together (a page back from the page's
        // start, `ahead` past its end), so a pass that is skipped while `from` stays in the page misses nothing:
        // a clip's offset or a loop's start needn't sit on a page line, and the window's end crosses file pages
        // and the loop's end in the middle of a timeline page.
        const int64_t page0 = (from >> daw::kPageShift) << daw::kPageShift, page1 = page0 + daw::kPageFrames;
        // Heard besides the window (Mac check 2026-12-02: 128 frames late at a jump, one fade's worth a track):
        // - a Play while playing cues its new place with the old one playing on (up to kCueMs) and then fades the
        //   old place out over Player::kDeclick frames, so the old place's next pages stay wanted, first, until a
        //   little after the switch (the pass that lets the Play go would otherwise give their slots away);
        // - at a loop's wrap the audio past its end fades out under its start (kDeclick frames from the end), and
        //   the start plays at once: both stay wanted while the playhead is in the loop, however short the window
        //   (many files shorten it to fit the pool).
        if ((cmd == 1 || cmd == 3) && playing_.load(std::memory_order_relaxed) != 0 && (pos < from - daw::kPageFrames || pos > from + kAhead)) {
            oldPos = pos;  // the old place still plays (cueing), or is about to fade out (the Play is let go)
            oldUntil = steadyMs() + kOldMs;
        }
        const bool oldPlays = oldPos >= 0 && steadyMs() < oldUntil;
        if (!oldPlays) oldPos = -1;
        const bool inLoop = loop && le > ls && from < le && from + kAhead > ls;
        const auto plan = [&](int64_t ahead) {
            std::vector<std::pair<int64_t, int64_t>> windows;
            if (oldPlays) windows.push_back({oldPos, oldPos + kCueMs * rate_ / 1000 + daw::kPageFrames});
            // In a loop nothing past its end (and its fade) is heard: the pool keeps those slots for the start.
            windows.push_back({std::max<int64_t>(0, page0 - daw::kPageFrames), inLoop ? std::min(page1 + ahead, le + daw::Player::kDeclick) : page1 + ahead});
            if (inLoop) {
                windows.push_back({le, le + daw::Player::kDeclick});
                windows.push_back({ls, ls + std::max<int64_t>(daw::kPageFrames, page1 + ahead - le)});
            }
            order.clear();
            want.clear();
            for (const auto& [w0, w1] : windows) {
                std::vector<Run> runs;
                for (const Use& u : *uses) {
                    const int64_t a = std::max(w0, u.start), b = std::min(w1, u.start + u.length);
                    if (b <= a) continue;
                    const int64_t s0 = std::max<int64_t>(0, u.offset + (a - u.start)), s1 = std::min(u.d->frames, u.offset + (b - u.start));
                    if (s1 > s0) runs.push_back({a, &u.d, s0 >> daw::kPageShift, (s1 - 1) >> daw::kPageShift});
                }
                std::stable_sort(runs.begin(), runs.end(), [](const Run& x, const Run& y) { return x.heard < y.heard; });
                for (bool more = true; more;) {
                    more = false;
                    for (Run& r : runs) {
                        if (r.first > r.last) continue;
                        if (want.insert({r.d->get(), r.first}).second) order.push_back({*r.d, r.first});
                        ++r.first;
                        more = true;
                    }
                }
            }
        };
        plan(kAhead);
        for (int64_t ahead = kAhead; order.size() > std::size_t(kWindowPages) && ahead > daw::kPageFrames;) {
            ahead = std::max<int64_t>(daw::kPageFrames, int64_t(double(ahead) * std::min(0.9, double(kWindowPages) / double(order.size()))));
            plan(ahead);
        }
        bool did = false, readFailed = false;
        for (const auto& [d, p] : order) {
            if (std::size_t(p) >= d->pages.size() || daw::loadAcquire(&d->pages[std::size_t(p)])) continue;
            int slot = -1;
            if (!freeSlots_.empty()) {
                slot = freeSlots_.back();
                freeSlots_.pop_back();
            } else {
                for (int i = 0; i < kSlots && slot < 0; ++i) {
                    SlotUse& su = slotUse_[std::size_t(i)];
                    if (su.d && !want.count({su.d.get(), su.page})) slot = i;
                }
                if (slot < 0) break;  // every page in the pool is wanted now
                SlotUse& old = slotUse_[std::size_t(slot)];
                daw::storeRelease(&old.d->pages[std::size_t(old.page)], uint32_t(0u));
                old = SlotUse{};
            }
            if (!d->file) d->file = openFile(d->cache, "rb");
            float* to = pool_.data() + std::size_t(slot) * daw::kPageFrames * daw::kPageChannels;
            const int64_t first = p << daw::kPageShift;
            const std::size_t n = std::size_t(std::min<int64_t>(daw::kPageFrames, d->frames - first));
            std::size_t got = 0;
            if (d->file && seekFile(d->file, first * d->channels * int64_t(sizeof(float)), SEEK_SET))
                got = std::fread(to, sizeof(float) * std::size_t(d->channels), n, d->file);
            if (got < n) {
                // The cache couldn't be read (a transient failure): the page isn't published, as an empty one would
                // play silence until it's evicted. The slot goes back, the handle is opened afresh, and the pass ends
                // so the page is tried again after a pause.
                freeSlots_.push_back(slot);
                if (d->file) {
                    std::fclose(d->file);
                    d->file = nullptr;
                }
                readFailed = true;
                break;
            }
            // The last page of a file is short: the rest of its slot is silence.
            std::fill(to + n * std::size_t(d->channels), to + std::size_t(daw::kPageFrames) * std::size_t(d->channels), 0.0f);
            slotUse_[std::size_t(slot)] = SlotUse{d, p};
            daw::storeRelease(&d->pages[std::size_t(p)], uint32_t(slot + 1));
            did = true;
        }
        // A Play waiting for its first pages goes once they're in (or after kCueMs:
        // late pages then fade in, as on the page). Without the wait it started at
        // once and missed a page right after Play (dropout test, 2026-11-09).
        // Only the request whose pages were checked is released: a newer Play changes the word, and the swap fails.
        if (cmd == 3 && (cued(*uses, from) || steadyMs() - cueSince_.load(std::memory_order_relaxed) >= kCueMs)) {
            uint64_t expected = pc;
            playCmd_.compare_exchange_strong(expected, cmdMake(1, genOf(pc)), std::memory_order_acq_rel);
        }
        // Slots of files no song uses any more go back.
        const bool freed = reclaimSlots(ready);
        lastIdle = !did && !readFailed && !freed;
        if (readFailed) std::this_thread::sleep_for(std::chrono::milliseconds(250));  // not a spin on a failing disk
        else if (!did) restPager(bell, restMs(10));
    }
}

// Pager thread. Slots of files no song uses any more go back to the pool. A file's slots hold it together, so
// it is let go when the slots are the only ones still holding it (no clip, snapshot or stream does).
bool NativeEngine::reclaimSlots(bool ready) {
    if (!ready || slotUse_.empty()) return false;
    // Slots held per file: the file's pointers sorted, counted in runs (no tree, no allocation per slot).
    std::vector<const Decoded*> held;
    held.reserve(slotUse_.size());
    for (const SlotUse& su : slotUse_)
        if (su.d) held.push_back(su.d.get());
    std::sort(held.begin(), held.end());
    std::vector<int> free;
    for (int i = 0; i < kSlots; ++i) {
        const SlotUse& su = slotUse_[std::size_t(i)];
        if (!su.d) continue;
        const auto r = std::equal_range(held.begin(), held.end(), su.d.get());
        if (su.d.use_count() == r.second - r.first) free.push_back(i);
    }
    for (const int i : free) {
        slotUse_[std::size_t(i)] = SlotUse{};
        freeSlots_.push_back(i);
    }
    return !free.empty();
}

void NativeEngine::publishSoon() {
    dirty_ = true;
    publishWake_.notify_one();
}

// The loaders' results, together: at most every kPublishGap, the last one at most kPublishGap after it came.
void NativeEngine::publisher() {
    audio_priority::utility();
    std::unique_lock<std::mutex> l(mutex_);
    while (!quit_) {
        if (!dirty_) {
            publishWake_.wait(l);
            continue;
        }
        const auto due = lastPublish_ + kPublishGap;
        if (std::chrono::steady_clock::now() < due) {
            publishWake_.wait_until(l, due);
            continue;
        }
        publish();  // the clips with what came in play from the next block
    }
}

// kLoaders of these, each on its own file (busy_).
void NativeEngine::loader() {
    audio_priority::utility();  // decoding, renders and the cache: never before sound
    std::unique_lock<std::mutex> l(mutex_);
    while (!quit_) {
        // The next file the song uses that isn't decoded, known missing or being decoded by another loader; a
        // render once the file it's made from is in.
        std::string next;
        const Render* spec = nullptr;
        for (const auto& [id, key] : sourceIds_) {
            if (files_.count(key) || failed_.count(key) || busy_.count(key)) continue;
            const auto r = renders_.find(key);
            if (r == renders_.end()) {
                next = key;
                break;
            }
            if (failed_.count(r->second.blob)) continue;  // its file isn't there: silent
            if (files_.count(r->second.blob)) {
                next = key;
                spec = &r->second;
                break;
            }
            if (busy_.count(r->second.blob)) continue;  // being decoded: its render comes after
            next = r->second.blob;
            break;
        }
        if (!memWanted_.empty() && (next.empty() || spec)) {
            // A disk-played file a live warp stream needs in memory; before an offline render, so the clip's
            // stream starts now and plays through the render (the render reuses this copy).
            const std::string hash = *memWanted_.begin();
            memWanted_.erase(memWanted_.begin());
            const auto it = files_.find(hash);
            const std::string job = "mem:" + hash;
            if (it == files_.end() || !it->second || memCopies_.count(hash) || busy_.count(job)) continue;
            const std::shared_ptr<Decoded> d = it->second;
            busy_.insert(job);
            l.unlock();
            auto copy = memoryCopy(*d);
            l.lock();
            busy_.erase(job);
            if (copy && files_.count(hash)) {
                memCopies_[hash] = std::move(copy);
                publishSoon();  // its streams start now
            }
            continue;
        }
        if (next.empty()) {
            wake_.wait(l);
            continue;
        }
        const fs::path file = paths_.count(next) ? paths_[next] : fs::path();
        Render job;
        std::shared_ptr<Decoded> from;
        if (spec) {
            job = *spec;
            from = files_[job.blob];
        }
        busy_.insert(next);
        l.unlock();
        std::string error;
        std::shared_ptr<Decoded> d;
        if (spec) d = from ? render(job, error) : nullptr;
        else d = file.empty() ? nullptr : decode(file, next, error);
        l.lock();
        busy_.erase(next);
        wake_.notify_all();  // a loader that skipped this one (a render waiting for its file) looks again
        // The song may have changed while this ran: a result nobody asks for any more (another song's file, or a
        // render made another way) is dropped, neither kept nor counted as missing.
        bool wanted = false;
        for (const auto& [id, key] : sourceIds_) {
            if (spec) {
                const auto r = renders_.find(next);
                wanted = wanted || (key == next && r != renders_.end() && sameRender(r->second, job));
            } else {
                const auto r = renders_.find(key);
                wanted = wanted || key == next || (r != renders_.end() && r->second.blob == next);
            }
        }
        if (!wanted) continue;
        if (d) {
            files_[next] = std::move(d);
            publishSoon();  // the clips with it play from the next block (with others that came in meanwhile)
        } else {
            failed_.insert(next);
            if (!spec) newlyMissing_.push_back(next);  // a file not in the folder (a render that fails just plays silent)
        }
    }
}

void NativeEngine::ringWarp() {
    warpBell_.fetch_add(1, std::memory_order_release);
    shm::wakeHere(&warpBell_);
}

void NativeEngine::play(int64_t from, int countBars) {
    countReq_.store(std::clamp(countBars, 0, 8), std::memory_order_relaxed);  // published by the command word below
    KeepAwake::set("play", true);  // no idle sleep while it plays (deeper recs 13)
    // A new request: its place and cue time are written while the word says "being set up", so neither the
    // pager nor the audio thread pairs this place with an older request's pages.
    const uint64_t gen = playGen_.fetch_add(1, std::memory_order_relaxed) + 1;
    playCmd_.store(cmdMake(4, gen), std::memory_order_release);
    playFrom_.store(from, std::memory_order_relaxed);
    // A file that wasn't there is looked for again (it may have reached the folder since).
    {
        std::lock_guard<std::mutex> l(mutex_);
        // Long files from disk: play once their first pages are in (the pager says so).
        const bool wait = !pool_.empty() && uses_ && !cued(*uses_, from);
        cueSince_.store(steadyMs(), std::memory_order_relaxed);
        playCmd_.store(cmdMake(wait ? 3 : 1, gen), std::memory_order_release);
        // Its reads start now, not at the pager's next look (a Play that isn't waiting moves the plan too).
        pagerBell_.fetch_add(1, std::memory_order_release);
        shm::wakeHere(&pagerBell_);
        // Files only: a render that failed isn't made again on every Play.
        for (auto it = failed_.begin(); it != failed_.end();) {
            if (renders_.count(*it)) {
                ++it;
                continue;
            }
            paths_[*it] = locate_ ? locate_(*it) : fs::path();
            it = failed_.erase(it);
        }
    }
    wake_.notify_all();
    ringWarp();  // live warp streams fill from the new place
}
void NativeEngine::stop() {
    KeepAwake::set("play", false);
    playCmd_.store(cmdMake(2, playGen_.fetch_add(1, std::memory_order_relaxed) + 1), std::memory_order_release);
}
bool NativeEngine::playingOrAsked() const {
    const uint64_t pc = playCmd_.load(std::memory_order_acquire);
    const int c = cmdOf(pc);
    if (c == 2) return false;
    if (c == 1 || c == 3 || c == 4) return true;
    return playing_.load(std::memory_order_relaxed) != 0;
}
void NativeEngine::setTempo(double bpm, int num, int den) {
    if (std::isfinite(bpm) && bpm > 0) bpm_.store(bpm, std::memory_order_relaxed);
    if (num > 0 && den > 0) {
        sigNum_.store(num, std::memory_order_relaxed);
        sigDen_.store(den, std::memory_order_relaxed);
    }
}

void NativeEngine::setTempoMap(daw::TempoMap map) {
    auto t = std::make_shared<Tempo>();
    t->map = std::move(map);
    t->map.rate = rate_;
    t->gen = ++tempoGen_;
    tempoKeep_.push_back(t);
    tempoWant_.store(t.get(), std::memory_order_release);
    const uint64_t ack = tempoAck_.load(std::memory_order_acquire);
    // Older maps no cycle reads any more go (the newest stays: the audio thread may be reading it now).
    std::erase_if(tempoKeep_, [&](const std::shared_ptr<Tempo>& k) { return k->gen < ack && k->gen != tempoGen_; });
}

bool NativeEngine::heardAt(double ms, double& frame) const {
    for (int tries = 0; tries < 8; ++tries) {
        const uint32_t a = heardSeq_.load(std::memory_order_acquire);
        if (a & 1) continue;
        const double at = heardMs_.load(std::memory_order_relaxed);
        const int64_t pos = heardPos_.load(std::memory_order_relaxed);
        const bool playing = heardPlaying_.load(std::memory_order_relaxed) != 0;
        const int64_t from = heardFrom_.load(std::memory_order_relaxed);
        const double fromMs = heardFromMs_.load(std::memory_order_relaxed);
        std::atomic_thread_fence(std::memory_order_acquire);
        if (heardSeq_.load(std::memory_order_relaxed) != a) continue;
        const int lat = outLatency_.load(std::memory_order_relaxed);
        double f = double(pos) + (ms - at) * rate_ / 1000.0 - lat;
        // The Play's first sound isn't out yet: held at where it started while its plug-ins still cue, and while the
        // output's latency hasn't passed only before that place (a render that ran ahead of the clock, as in tests,
        // still reads its own frames).
        if (playing && (fromMs == kHeardCueing || ((ms < fromMs || (ms - fromMs) * rate_ / 1000.0 < lat) && f < double(from)))) {
            frame = double(from);
            return true;
        }
        bool on = false;
        int64_t ls = 0, le = 0;
        // Within the loop: a moment just after a wrap is heard at the loop's end, not before its start.
        if (readLoop(on, ls, le) && on && le > ls && pos >= ls && pos <= le) {
            const double len = double(le - ls);
            f = double(ls) + std::fmod(std::fmod(f - double(ls), len) + len, len);
        }
        frame = std::max(0.0, f);
        return playing;
    }
    frame = double(position());
    return playing_.load(std::memory_order_relaxed) != 0;
}

// ---------- Plug-in links (the page's bridge worker, web/src/arrange/bridge/worker.ts (deleted with the web editor), in C++) ----------

namespace {
constexpr int kBaseHorizon = 14400;  // 300 ms on top of the chain's latency, as the page asks
// The link thread's longest sleep between rings: playing (a ring missed: a block still goes within 2 ms) and stopped
// (latencies and the focus looked at 200 times a second, not 1,000).
constexpr uint32_t kLinkWaitPlayingUs = 2000;
constexpr uint32_t kLinkWaitUs = 5000;
constexpr int kMaxHorizon = daw::kBridgeRet - 4 * daw::kBridgeBlock;
// A lane the person is touching (setFocus): two blocks and a half on top of its latency, about 53 ms at 48 kHz.
constexpr int kLiveHorizon = 2 * daw::kBridgeBlock + daw::kBridgeBlock / 2;
}  // namespace

void NativeEngine::setLinks(const std::vector<std::pair<int, std::shared_ptr<Chain>>>& links) {
    std::map<int, std::shared_ptr<Chain>> want;
    for (const auto& [k, chain] : links)
        if (k >= 0 && k < daw::kBridgeLinks && chain) want[k] = chain;
    std::lock_guard<std::mutex> l(wiresMutex_);
    for (auto it = wires_.begin(); it != wires_.end();) {
        const auto w = want.find(it->first);
        if (w != want.end() && w->second == it->second.chain) {
            ++it;
            continue;
        }
        it->second.chain->setTap(nullptr);  // back to the page's connection
        {
            std::lock_guard<std::mutex> sl(it->second.sink->m);
            it->second.sink->engine = nullptr;
        }
        links_[it->first].on.store(0, std::memory_order_release);
        tailOf_[it->first].store(nullptr, std::memory_order_release);
        keepForTail(it->second.chain);
        it = wires_.erase(it);
    }
    for (const auto& [k, chain] : want) {
        if (wires_.count(k)) continue;
        Wire w;
        w.chain = chain;
        w.sink = std::make_shared<Sink>();
        w.sink->engine = this;
        w.sink->link = k;
        std::shared_ptr<Sink> sink = w.sink;
        chain->setTap(std::make_shared<const Chain::Tap>([sink](std::vector<uint8_t>& b) {
            std::lock_guard<std::mutex> sl(sink->m);
            if (sink->engine) sink->engine->receive(sink->link, b);
        }));
        const int latency = chain->latency();
        w.latency = latency;
        links_[k].latency.store(latency, std::memory_order_relaxed);
        links_[k].horizon.store(std::min(kMaxHorizon, kBaseHorizon + latency), std::memory_order_relaxed);
        links_[k].cue.store(chain->lead(), std::memory_order_relaxed);  // hardware plug-ins: play waits for the gear
        links_[k].on.store(1, std::memory_order_release);
        tailOf_[k].store(chain.get(), std::memory_order_release);
        wires_[k] = std::move(w);
    }
}

void NativeEngine::keepForTail(const std::shared_ptr<Chain>& c) {
    // The audio thread checks tailOf_ at every stopped block before it plays a tail: two finished blocks after the
    // pointer went, it holds the chain no longer.
    const uint64_t now = thruBlocks_.load(std::memory_order_acquire);
    std::erase_if(tailKept_, [&](const auto& k) { return now >= k.second + 2; });
    tailKept_.emplace_back(c, now);
}

void NativeEngine::unwire() {
    std::lock_guard<std::mutex> l(wiresMutex_);
    for (auto& [k, w] : wires_) {
        w.chain->setTap(nullptr);
        tailOf_[k].store(nullptr, std::memory_order_release);
        keepForTail(w.chain);
        std::lock_guard<std::mutex> sl(w.sink->m);
        w.sink->engine = nullptr;
    }
    wires_.clear();
}

void NativeEngine::linkThread() {
    AudioHelper rt(0.25);  // feeds the plug-in chains for the output: its priority and workgroup
    std::fill(std::begin(liveDrops_), std::end(liveDrops_), -1);
    while (!linkQuit_.load(std::memory_order_relaxed)) {
        rt.refresh();
        {
            // setLinks and unwire (main thread) hold it while they rewire: this round waits for nobody, it goes
            // again at once instead (they are quick, and only run when chains come or go).
            std::unique_lock<std::mutex> l(wiresMutex_, std::try_to_lock);
            if (!l.owns_lock()) {
                std::this_thread::yield();
                continue;
            }
            const uint64_t focus = focus_.load(std::memory_order_relaxed);
            for (auto& [k, w] : wires_) {
                // A latency change: Togeda Bridge realigns the running stream itself
                // (Chain::refreshLatency), so only the horizon follows; no restart.
                const int latency = w.chain->latency();
                if (latency != w.latency) {
                    w.latency = latency;
                    links_[k].latency.store(latency, std::memory_order_relaxed);
                }
                // A lane being touched leads by little, so an edit there is heard almost at once; the lanes that take
                // its audio wait for it, so it leads by their latency and blocks too. One that drops out goes back
                // to the safe lead until the focus moves away and comes back.
                const int drops = links_[k].dropouts.load(std::memory_order_relaxed);
                if (!(focus >> k & 1)) {
                    liveDrops_[k] = -1;
                    liveOff_[k] = false;
                } else if (liveDrops_[k] < 0 || drops < liveDrops_[k]) {
                    liveDrops_[k] = drops;  // from now (a new play counts from 0 again)
                } else if (drops > liveDrops_[k]) {
                    liveOff_[k] = true;
                }
                const bool live = (focus >> k & 1) && !liveOff_[k];
                int horizon = kBaseHorizon + latency;
                if (live) {
                    int lead = latency + kLiveHorizon;
                    for (uint64_t b = below_[k].load(std::memory_order_relaxed); b; b &= b - 1) {
                        const int d = std::countr_zero(b);
                        lead += std::max(0, links_[d].latency.load(std::memory_order_relaxed)) + 2 * daw::kBridgeBlock;
                    }
                    horizon = std::min(horizon, lead);
                }
                links_[k].horizon.store(std::min(kMaxHorizon, horizon), std::memory_order_relaxed);
                links_[k].cue.store(w.chain->lead(), std::memory_order_relaxed);
                pump(k, *w.chain);
            }
        }
        // Until render rings (it wrote send blocks) or the wait is over: latencies and the focus are looked at then.
        const uint32_t seen = linkBell_.load(std::memory_order_seq_cst);
        linkSleeping_.store(true, std::memory_order_seq_cst);
        if (!linkQuit_.load(std::memory_order_relaxed) && linkBell_.load(std::memory_order_seq_cst) == seen)
            shm::waitHere(&linkBell_, seen, playing_.load(std::memory_order_relaxed) ? kLinkWaitPlayingUs : kLinkWaitUs);
        linkSleeping_.store(false, std::memory_order_relaxed);
    }
}

// Engine -> chain: every send block written since the last time, as the page's worker sends them.
void NativeEngine::pump(int k, Chain& chain) {
    daw::BridgeLink& L = links_[k];
    const int32_t epoch = L.epoch.load(std::memory_order_acquire);
    const int32_t w = L.sendW.load(std::memory_order_acquire);
    int32_t r = L.sendR.load(std::memory_order_relaxed);
    if (w - r > daw::kBridgeSlots) r = w - daw::kBridgeSlots;  // lapped: what's still there
    for (; r < w; ++r) {
        const daw::BridgeSendSlot& slot = L.send[r % daw::kBridgeSlots];
        if (slot.epoch != epoch) continue;  // an old epoch's block
        BlockHeader h = sendHeader(slot, chain.stream(), kEpochBase);
        h.sendTime = nowMs();
        // An instrument's notes go along (Leo 2026-11-28): the engine's NoteEvent is the bridge's MidiEvent.
        static_assert(daw::kBridgeEvents <= kMaxEvents, "a send block's events fit a chain's block");
        const int events = std::clamp(slot.events, 0, daw::kBridgeEvents);
        h.events = events;
        // Straight into the chain's ring: nothing allocated per block (C++ upgrades pick 2).
        static_assert(sizeof(daw::NoteEvent) == sizeof(MidiEvent), "the engine's NoteEvent is the bridge's MidiEvent");
        chain.pushBlock(h, slot.left, slot.right, events ? reinterpret_cast<const MidiEvent*>(slot.event) : nullptr,
                        slot.side ? slot.sideLeft : nullptr, slot.side ? slot.sideRight : nullptr);  // a sidechain
    }
    L.sendR.store(r, std::memory_order_release);
}

// Chain -> engine: processed audio at its stream position, then published.
void NativeEngine::receive(int k, const std::vector<uint8_t>& block) {
    if (k < 0 || k >= daw::kBridgeLinks || block.size() < sizeof(BlockHeader)) return;
    BlockHeader h;
    std::memcpy(&h, block.data(), sizeof h);
    if (h.type != kAudioOut || h.frames < 0 || block.size() < sizeof h + std::size_t(h.frames) * 2 * sizeof(float)) return;
    daw::BridgeLink& L = links_[k];
    const int32_t epoch = h.epoch - kEpochBase;
    if (L.epoch.load(std::memory_order_acquire) != epoch) return;
    // The chain dropped blocks and let go of its notes: the stream starts again softly and chases them (#842, #854).
    if (h.flags & kGap) L.resetReq.store(2, std::memory_order_relaxed);
    const float* left = reinterpret_cast<const float*>(block.data() + sizeof h);
    const float* right = left + h.frames;
    for (int i = 0; i < h.frames; ++i) {
        const int at = int((uint32_t(h.pos) + uint32_t(i)) % uint32_t(daw::kBridgeRet));
        L.retLeft[at] = left[i];
        L.retRight[at] = right[i];
    }
    const uint32_t end = uint32_t(h.pos) + uint32_t(h.frames);
    const int64_t next = (int64_t(epoch) << 32) | int64_t(end);
    int64_t cur = L.ret.load(std::memory_order_acquire);
    while (int32_t(cur >> 32) == epoch && uint32_t(cur) < end) {
        if (L.ret.compare_exchange_weak(cur, next, std::memory_order_acq_rel)) break;
    }
}
// The loop is one setting: written between two steps of loopSeq_ (odd while it changes), read whole or not at all.
void NativeEngine::setLoop(bool on, int64_t start, int64_t end) {
    const uint32_t seq = loopSeq_.load(std::memory_order_relaxed);
    loopSeq_.store(seq + 1, std::memory_order_relaxed);
    std::atomic_thread_fence(std::memory_order_release);
    loopStart_.store(start, std::memory_order_relaxed);
    loopEnd_.store(end, std::memory_order_relaxed);
    loopOn_.store(on ? 1 : 0, std::memory_order_relaxed);
    loopSeq_.store(seq + 2, std::memory_order_release);
    pagerBell_.fetch_add(1, std::memory_order_release);  // the pages of the loop's start
    shm::wakeHere(&pagerBell_);
}
bool NativeEngine::readLoop(bool& on, int64_t& start, int64_t& end) const {
    for (int tries = 0; tries < 8; ++tries) {
        const uint32_t seq = loopSeq_.load(std::memory_order_acquire);
        if (seq & 1) continue;
        on = loopOn_.load(std::memory_order_relaxed) != 0;
        start = loopStart_.load(std::memory_order_relaxed);
        end = loopEnd_.load(std::memory_order_relaxed);
        std::atomic_thread_fence(std::memory_order_acquire);
        if (loopSeq_.load(std::memory_order_relaxed) == seq) return true;
    }
    return false;
}
void NativeEngine::live(int i, int what, float v) {
    if (i >= daw::kMaxTracks || what < 0 || what > 1 + daw::kMaxReturns || !std::isfinite(v)) return;
    liveControls_.set(i < 0 ? daw::LiveControls::kMaster : i, what, v, seq_.load(std::memory_order_relaxed));
}

int NativeEngine::dropouts() const {
    int n = 0;
    for (int k = 0; k < daw::kBridgeLinks; ++k) n += links_[k].dropouts.load(std::memory_order_relaxed);
    return n;
}

NativeEngine::State NativeEngine::take() {
    freeRetired();
    State st;
    st.playing = playing_.load(std::memory_order_relaxed) != 0;
    st.position = position_.load(std::memory_order_relaxed);
    const int n = tracks_.load(std::memory_order_relaxed);
    st.peaks.resize(std::size_t(n) + 1);
    for (int t = 0; t < n; ++t) st.peaks[std::size_t(t)] = peaks_[t].exchange(0.0f, std::memory_order_relaxed);
    st.peaks[std::size_t(n)] = peaks_[daw::kMaxTracks].exchange(0.0f, std::memory_order_relaxed);
    for (int i = 0; i < 4; ++i) st.loud[i] = loud_[i].load(std::memory_order_relaxed);
    st.cue = cuePeak_.exchange(0.0f, std::memory_order_relaxed);
    std::lock_guard<std::mutex> l(mutex_);
    st.missing.swap(newlyMissing_);
    st.rec.swap(recPeaks_);
    return st;
}

void NativeEngine::render(float* l, float* r, int frames, uint64_t host) DAW_NONBLOCKING {
    constexpr int B = daw::Player::kMaxBlock;
    int done = 0;
    // Plug-ins played live while stopped (playLive) wait for their helper process at most half this cycle's time;
    // past it they play silence for the block rather than make the whole output late.
    // (Half of this cycle's own frames: a 64-frame buffer has 0.67 ms at 48 kHz, not a 128-frame block's.)
    int64_t liveDeadline = 0, cycleStartNs = 0;
    {
        const int64_t half = int64_t(5e8 * double(std::max(frames, 1)) / rate_);
        DAW_RT_TRUSTED_BEGIN  // reads the clock: no lock, no allocation
        cycleStartNs = std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
        DAW_RT_TRUSTED_END
        liveDeadline = cycleStartNs + half;
    }
    // The tempo map for this whole cycle.
    const Tempo* tempoCur = tempoWant_.load(std::memory_order_acquire);
    // What this cycle's first frame is on the timeline (heardAt): the leftover of the last block comes first.
    {
        // The leftover's first frame, where the loop may have gone back inside its block (not position less the
        // leftover, which lands before the loop's start just after a wrap).
        int64_t pos = transport_.position;
        if (transport_.playing && leftAt_ < leftN_)
            pos = leftStill_ ? leftStart_ : leftAt_ < leftWrap_ ? leftStart_ + leftAt_ : leftLoopStart_ + (leftAt_ - leftWrap_) % leftLoopLen_;
        const uint32_t seq = heardSeq_.load(std::memory_order_relaxed);
        heardSeq_.store(seq + 1, std::memory_order_relaxed);
        std::atomic_thread_fence(std::memory_order_release);
        heardMs_.store(double(cycleStartNs) / 1e6, std::memory_order_relaxed);
        heardPos_.store(pos, std::memory_order_relaxed);
        heardPlaying_.store(transport_.playing ? 1 : 0, std::memory_order_relaxed);
        heardSeq_.store(seq + 2, std::memory_order_release);
    }
    // Cue Out: the cue pair is made beside Main, frame for frame (takeCue hands it to the output).
    const bool cueLive = cueLive_.load(std::memory_order_relaxed) != 0;
    player_.cueL = cueLive ? pflL_ : nullptr;
    player_.cueR = cueLive ? pflR_ : nullptr;
    cueFrames_ = std::min(frames, kCueMax);
    std::fill(cueOutL_, cueOutL_ + cueFrames_, 0.0f);
    std::fill(cueOutR_, cueOutR_ + cueFrames_, 0.0f);
    const auto cueAt = [&](int i, float cl, float cr) {
        if (i < kCueMax) cueOutL_[i] = cl, cueOutR_[i] = cr;
    };
    // What's left of the last block first.
    while (done < frames && leftAt_ < leftN_) {
        l[done] = leftL_[leftAt_];
        r[done] = leftR_[leftAt_];
        cueAt(done, leftCL_[leftAt_], leftCR_[leftAt_]);
        ++done;
        ++leftAt_;
    }
    while (done < frames) {
        // The next song is taken only when there's a retirement slot for the one it replaces; with the ring full it
        // stays pending (a newer one may replace it) and the current one plays on.
        {
            // The song an edit replaced played one more block (the player crossfades from it): retired now.
            if (replaced_) {
                const uint32_t w = retireW_.load(std::memory_order_relaxed);
                retired_[w % kRetired].store(replaced_, std::memory_order_relaxed);
                retireW_.store(w + 1, std::memory_order_release);
                replaced_ = nullptr;
                player_.swapped(nullptr);
            }
            const uint32_t w = retireW_.load(std::memory_order_relaxed);
            if (!current_ || w - retireR_.load(std::memory_order_acquire) < kRetired) {
                if (Song* next = pending_.exchange(nullptr, std::memory_order_acq_rel)) {
                    if (current_) {
                        replaced_ = current_;  // its retirement slot is free: nothing else retires before it
                        player_.swapped(current_->snapshot, next->snapshot);
                    }
                    current_ = next;
                    // The meters' layout is this song's, from this block on; peaks of another song's tracks aren't carried over.
                    const int n = int(std::min<std::size_t>(next->snapshot.tracks.size(), daw::kMaxTracks));
                    if (n != tracks_.load(std::memory_order_relaxed)) {
                        for (int t = 0; t < daw::kMaxTracks; ++t) peaks_[t].store(0.0f, std::memory_order_relaxed);
                        tracks_.store(n, std::memory_order_relaxed);
                    }
                }
            }
        }
        bool restart = false;
        // 3 (a Play cueing its pages) stays for the pager to make 1; the request is taken with its place and only
        // if it didn't change while the place was read.
        int cmd = 0;
        int64_t playAt = 0;
        {
            uint64_t word = playCmd_.load(std::memory_order_acquire);
            const int c = cmdOf(word);
            if (c == 1 || c == 2) {
                playAt = playFrom_.load(std::memory_order_relaxed);
                if (playCmd_.load(std::memory_order_acquire) == word &&
                    playCmd_.compare_exchange_strong(word, cmdMake(0, genOf(word)), std::memory_order_acq_rel))
                    cmd = c;
            }
        }
        // Countoff: a Play that asks for it counts first, the transport stopped at its place; the song starts on
        // the block after the count (the count is padded at its start to whole blocks, so its beats keep their time).
        bool fromCount = false;  // the song starts after its count: the plug-ins cued during it (no restart)
        if (cmd == 2) counting_ = false;
        if (cmd == 1 && countReq_.load(std::memory_order_relaxed) > 0) {
            const int bars = countReq_.load(std::memory_order_relaxed);
            int perBar = 4;
            countBeat_ = daw::beatFrames(playAt, tempoCur ? &tempoCur->map : nullptr, bpm_.load(std::memory_order_relaxed),
                                         sigNum_.load(std::memory_order_relaxed), sigDen_.load(std::memory_order_relaxed),
                                         double(rate_), perBar);
            countPerBar_ = perBar;
            countBeats_ = bars * perBar;
            const int64_t len = int64_t(std::llround(countBeat_ * countBeats_));
            countPad_ = (B - len % B) % B;
            countTotal_ = len + countPad_;
            countDone_ = 0;
            countFrom_ = playAt;
            counting_ = true;
            countCue_ = true;
            cmd = 0;
            transport_.playing = false;
            transport_.position = playAt;
        } else if (cmd == 0 && counting_ && countDone_ >= countTotal_) {
            counting_ = false;
            cmd = 1;
            playAt = countFrom_;
            fromCount = true;
        } else if (cmd == 1) {
            counting_ = false;
        }
        countingNow_.store(counting_ ? 1 : 0, std::memory_order_relaxed);
        switch (cmd) {
            case 1:
                restart = true;
                transport_.playing = true;
                transport_.position = playAt;
                {  // heardAt holds here until the output's latency has passed
                    const uint32_t seq = heardSeq_.load(std::memory_order_relaxed);
                    heardSeq_.store(seq + 1, std::memory_order_relaxed);
                    std::atomic_thread_fence(std::memory_order_release);
                    heardFrom_.store(playAt, std::memory_order_relaxed);
                    // Not out yet: its time is set by the first block that plays (plug-ins may cue first).
                    heardFromMs_.store(kHeardCueing, std::memory_order_relaxed);
                    heardSeq_.store(seq + 2, std::memory_order_release);
                }
                heardStartPending_ = true;
                break;
            case 2:
                transport_.playing = false;
                break;
            default:
                break;
        }
        const bool songStart = restart;  // a Play (also one after its count): Main's loudness starts again
        if (fromCount) restart = false;
        {
            bool on = false;
            int64_t ls = 0, le = 0;
            if (readLoop(on, ls, le)) {  // one setting; a change being written waits for the next block
                transport_.loop = on;
                transport_.loopStart = ls;
                transport_.loopEnd = le;
            }
        }
        warp_.transport(transport_.position, transport_.playing);
        const daw::Snapshot& s = current_ ? current_->snapshot : empty_;
        float peaks[daw::kMaxTracks];
        float master = 0.0f;
        // This block's take and monitoring, each read once: what they say holds for the whole block, and the
        // acknowledgement at its end tells the main thread an older one is no longer in use.
        const uint64_t recWord = recState_.load(std::memory_order_acquire);
        const int rec = int(recWord & 3);
        const MonCfg* mon = monCfg_.load(std::memory_order_acquire);
        const int want = frames - done;
        // Straight into the output when a whole block fits, else through the leftover buffer.
        float* outL = want >= B ? l + done : leftL_;
        float* outR = want >= B ? r + done : leftR_;
        // The cue pair's block (Cue Out): the player's cue bus, then the Click and previews when they go there.
        float blkCL[B] = {}, blkCR[B] = {};
        // Plug-in tracks: processed audio from their chains, or dry when late.
        // While the streams cue up at play the transport waits, in silence.
        const float* ext[daw::kMaxTracks];
        const daw::BridgeTempo tempo{bpm_.load(std::memory_order_relaxed), sigNum_.load(std::memory_order_relaxed),
                                     sigDen_.load(std::memory_order_relaxed), tempoCur ? &tempoCur->map : nullptr};
        const int64_t blockStart = transport_.position;
        bool played = false;
        if (counting_) {
            // Countoff: the plug-in streams cue the song's start while the count plays (as if playing from there),
            // so the song starts on time after it; nothing plays or moves meanwhile.
            daw::Transport cue = transport_;
            cue.playing = true;
            streams_->prepare(s, cue, countCue_, B, tempo, ext, daw::kMaxTracks);
            countCue_ = false;
            player_.hold(s, outL, outR, B);
            std::fill(peaks, peaks + std::min<std::size_t>(s.tracks.size(), daw::kMaxTracks), 0.0f);
        } else if (streams_->prepare(s, transport_, restart, B, tempo, ext, daw::kMaxTracks)) {
            played = transport_.playing;
            if (played && heardStartPending_) {  // the Play's first block: heard from the output's latency after now
                heardStartPending_ = false;
                const uint32_t seq = heardSeq_.load(std::memory_order_relaxed);
                heardSeq_.store(seq + 1, std::memory_order_relaxed);
                std::atomic_thread_fence(std::memory_order_release);
                // The heard origin moves here too: this block may start inside the cycle (a block before it held).
                const double startMs = double(cycleStartNs) / 1e6 + double(done) * 1000.0 / rate_;
                heardFromMs_.store(startMs, std::memory_order_relaxed);
                heardMs_.store(startMs, std::memory_order_relaxed);
                heardPos_.store(transport_.position, std::memory_order_relaxed);
                heardPlaying_.store(1, std::memory_order_relaxed);
                heardSeq_.store(seq + 2, std::memory_order_release);
            }
            // Recording: the take starts with the first block that plays,
            // where it is in the song and when it is heard.
            const int64_t at = transport_.position;
            const int tap = rec && transport_.playing && recTrack_ >= 0 ? recTrack_ : -1;
            float tapped[2 * B];
            player_.process(s, transport_, outL, outR, B, peaks, master, ext, tap, tap >= 0 ? tapped : nullptr,
                            streams_->master(), streams_->masterPeaks());
            streams_->advance(B);
            int recNow = rec;
            if (rec == 1 && transport_.playing) {
                // Only this take's own word moves on (a stopped one is a different word, and stays stopped).
                uint64_t expected = recWord;
                if (recState_.compare_exchange_strong(expected, (recWord & ~uint64_t(3)) | 2, std::memory_order_acq_rel)) {
                    recNow = 2;
                    // Host time first, then the start frame: the recorder takes the frame as "ready" and reads the time after it.
                    recHost_.store(host + uint64_t(double(done) * hostPerFrame_), std::memory_order_relaxed);
                    recStart_.store(at, std::memory_order_release);
                }
            }
            if (tap >= 0 && recNow == 2) {
                const uint64_t w = recW_.load(std::memory_order_relaxed);
                if (w + 2 * B - recR_.load(std::memory_order_acquire) > kRecRing) {
                    recLost_.store(true, std::memory_order_relaxed);
                } else {
                    for (int i = 0; i < B; ++i) {
                        recRing_[(w + 2 * uint64_t(i)) % kRecRing] = tapped[i];
                        recRing_[(w + 2 * uint64_t(i) + 1) % kRecRing] = tapped[B + i];
                    }
                    recW_.store(w + 2 * B, std::memory_order_release);
                }
            }
        } else {
            player_.hold(s, outL, outR, B);  // fades out what played before the locate
            std::fill(peaks, peaks + std::min<std::size_t>(s.tracks.size(), daw::kMaxTracks), 0.0f);
        }
        // A fader or pan dragged now (live drags over this snapshot), for what plays outside the player: the live
        // instrument while stopped and input monitoring.
        auto live = [&](const std::atomic<float>& x, int t, float v) {
            if (t < 0 || liveControls_.seq[t].load(std::memory_order_acquire) != s.seq) return v;
            const float o = x.load(std::memory_order_relaxed);
            return std::isnan(o) ? v : o;
        };
        // Stopped, the track the controllers play runs its instrument live, block by block (Logic's live track,
        // Live's armed track): heard at the output's buffer, mixed as playback mixes (mixStopped, #921).
        // The chains left with a let-go to send: setThru sends each through the ring, and only this thread writes the
        // slots (CodeRabbit on #730). Taken at every block, playing too, so the ring doesn't fill while playing.
        {
            Chain* c = thru_.load(std::memory_order_acquire);
            for (uint32_t t = goingTail_.load(std::memory_order_relaxed), h = goingHead_.load(std::memory_order_acquire); t != h; ++t) {
                const GoingNote n = goingRing_[t % kGoingRing];
                bool listed = false;
                int free = -1;
                for (int g = 0; g < kGoing; ++g) {
                    Chain* o = going_[g].load(std::memory_order_relaxed);
                    listed = listed || o == n.chain;
                    if (!o && free < 0) free = g;
                }
                // Never dropped: picked again, the slot loop skips it until it is left and done.
                if (!listed) {
                    if (free < 0) break;  // every slot busy: it waits in the ring until one is free
                    goingLink_[free].store(n.link, std::memory_order_relaxed);
                    going_[free].store(n.chain, std::memory_order_release);
                }
                goingTail_.store(t + 1, std::memory_order_release);  // after the slot: setThru keeps it while either names it
            }
            // Playing, slots aren't run live here: one whose let-go is done (not picked) leaves its slot as usual.
            if (transport_.playing)
                for (auto& g : going_) {
                    Chain* o = g.load(std::memory_order_relaxed);
                    if (o && o != c && !o->lettingGo()) g.store(nullptr, std::memory_order_release);
                }
        }
        // Stop (#850): every chain rings on from where playback left it, live, until quiet (Chain::stopTail); a Play
        // starts them fresh. The tails are mixed at the levels playback had at the Stop (#921).
        if (transport_.playing != tailPlayed_) {
            for (int k = 0; k < daw::kBridgeLinks; ++k) {
                Chain* ch = transport_.playing ? nullptr : tailOf_[k].load(std::memory_order_acquire);
                if (ch) ch->stopTail();
                tailing_[k] = ch;
            }
            if (!transport_.playing) {
                tailPos_ = transport_.position;
                stoppedBlocks_ += 2;  // the gains start again at what the mix has at the Stop (mixStopped)
            }
            tailPlayed_ = transport_.playing;
        }
        if (!transport_.playing) mixStopped(s, outL, outR, peaks, master, liveDeadline);
        thruBlocks_.fetch_add(1, std::memory_order_release);  // done with thru_ for this block (setThru lets go after)
        // Input monitoring: the newest frames from the interface, at the track's fader and pan.
        if (mon && mon->hub) {
            HardwareHub* hub = mon->hub.get();
            const int mt = mon->track, mp = mon->pair;
            if (mon->gen != monSeen_) {  // a new setup: read from the newest frames again
                monSeen_ = mon->gen;
                monIo_ = INT64_MIN / 2;
            }
            if (mt >= 0 && mp >= 0 && std::size_t(mt) < s.tracks.size() && hub->running()) {
                const int64_t now = hub->now(), lag = int64_t(B) + hub->buffer();
                if (monIo_ + B > now || monIo_ < now - 4 * lag) monIo_ = now - lag;  // (re)start, or caught up with
                float il[B], ir[B];
                hub->read(mp, monIo_, il, ir, B);
                monIo_ += B;
                // At the track's fader, pan and VCA and Main's fader, live drags included, as the live instrument.
                const daw::TrackPlay& tp = s.tracks[std::size_t(mt)];
                const bool own = mt < daw::kMaxTracks;
                const float gain = own ? live(liveControls_.gain[mt], mt, tp.gain) : tp.gain;
                const float pan = own ? live(liveControls_.pan[mt], mt, tp.pan) : tp.pan;
                const float main = live(liveControls_.gain[daw::LiveControls::kMaster], daw::LiveControls::kMaster, s.master);
                const float g = tp.mute ? 0.0f : gain * tp.vca * main;
                const float gl = g * (pan > 0 ? 1.0f - pan : 1.0f), gr = g * (pan < 0 ? 1.0f + pan : 1.0f);
                for (int i = 0; i < B; ++i) {
                    outL[i] += il[i] * gl;
                    outR[i] += ir[i] * gr;
                    master = std::max(master, std::max(std::fabs(outL[i]), std::fabs(outR[i])));  // Main's meter hears it
                }
            }
        }
        // Main's loudness, measured on the mix before Mono folds it (as the engine always did).
        if (songStart) loudness_.clear();
        if (loudReset_.exchange(0, std::memory_order_relaxed)) loudness_.reset();
        if (transport_.playing) {
            loudness_.add(outL, outR, B);
            loud_[0].store(loudness_.momentary(), std::memory_order_relaxed);
            loud_[1].store(loudness_.shortTerm(), std::memory_order_relaxed);
            loud_[2].store(loudness_.integrated(), std::memory_order_relaxed);
            loud_[3].store(loudness_.truePeakDb(), std::memory_order_relaxed);
        }
        if (mono_.load(std::memory_order_relaxed))
            for (int i = 0; i < B; ++i) outL[i] = outR[i] = 0.5f * (outL[i] + outR[i]);
        // The cue bus of this block (silent unless played: process() leaves it so when nothing is cued).
        if (cueLive && played) {
            std::copy(pflL_, pflL_ + B, blkCL);
            std::copy(pflR_, pflR_ + B, blkCR);
            if (player_.cuePeak > cuePeak_.load(std::memory_order_relaxed)) cuePeak_.store(player_.cuePeak, std::memory_order_relaxed);
        }
        // Click and Countoff, after everything Main measures and records: the output only (Click to Cue: the cue pair).
        {
            const bool clickToCue = cueLive && clickCue_.load(std::memory_order_relaxed) != 0;
            daw::ClickHit hits[16];
            int nh = 0;
            if (counting_) {
                for (int k = 0; k < countBeats_ && nh < 16; ++k) {
                    const int64_t at = countPad_ + int64_t(std::llround(countBeat_ * k)) - countDone_;
                    if (at >= 0 && at < B) hits[nh++] = {int(at), k % countPerBar_ == 0};
                }
                countDone_ += B;
            } else if (played && clickOn_.load(std::memory_order_relaxed) &&
                       (!clickOnlyRec_.load(std::memory_order_relaxed) || rec != 0)) {
                // The block's own stretch of the timeline (Player::process moved the transport past it), in two
                // pieces when the loop went back inside it.
                const daw::TempoMap* map = tempoCur ? &tempoCur->map : nullptr;
                const double bpm = bpm_.load(std::memory_order_relaxed);
                const int num = sigNum_.load(std::memory_order_relaxed), den = sigDen_.load(std::memory_order_relaxed);
                const int64_t end = transport_.position;
                if (end == blockStart + B || !transport_.loop || transport_.loopEnd <= blockStart) {
                    nh = daw::clickHits(blockStart, B, map, bpm, num, den, double(rate_), hits, 16);
                } else {  // went back to the loop's start inside the block
                    const int first = int(std::clamp<int64_t>(transport_.loopEnd - blockStart, 0, B));
                    nh = daw::clickHits(blockStart, first, map, bpm, num, den, double(rate_), hits, 16);
                    daw::ClickHit more[16];
                    const int m = daw::clickHits(transport_.loopStart, B - first, map, bpm, num, den, double(rate_), more, 16);
                    for (int i = 0; i < m && nh < 16; ++i) hits[nh++] = {more[i].offset + first, more[i].accent};
                }
            }
            if (nh > 0 || clickVoice_.ringing())
                clickVoice_.add(clickToCue ? blkCL : outL, clickToCue ? blkCR : outR, B, hits, nh,
                                clickGain_.load(std::memory_order_relaxed), clickSound_.load(std::memory_order_relaxed),
                                double(rate_));
        }
        if (want >= B) {
            for (int i = 0; i < B; ++i) cueAt(done + i, blkCL[i], blkCR[i]);
            done += B;
        } else {
            std::copy(blkCL, blkCL + B, leftCL_);
            std::copy(blkCR, blkCR + B, leftCR_);
            leftN_ = B;
            leftAt_ = 0;
            // Where its frames are on the timeline (heardAt), the loop's wrap inside it included.
            const int64_t end = transport_.position;
            leftStart_ = blockStart;
            leftStill_ = !played;  // held (cueing, counting): it didn't move; a whole loop round ends where it began
            leftWrap_ = B;
            leftLoopStart_ = transport_.loopStart;
            leftLoopLen_ = std::max<int64_t>(1, transport_.loopEnd - transport_.loopStart);  // a loop shorter than the block goes round again
            if (!leftStill_ && end != blockStart + B && transport_.loop && transport_.loopEnd > blockStart)
                leftWrap_ = int(std::clamp<int64_t>(transport_.loopEnd - blockStart, 0, B));
            while (done < frames) {
                l[done] = leftL_[leftAt_];
                r[done] = leftR_[leftAt_];
                cueAt(done, leftCL_[leftAt_], leftCR_[leftAt_]);
                ++done;
                ++leftAt_;
            }
        }
        const int n = int(std::min<std::size_t>(s.tracks.size(), daw::kMaxTracks));
        for (int t = 0; t < n; ++t)
            if (peaks[t] > peaks_[t].load(std::memory_order_relaxed)) peaks_[t].store(peaks[t], std::memory_order_relaxed);
        if (master > peaks_[daw::kMaxTracks].load(std::memory_order_relaxed))
            peaks_[daw::kMaxTracks].store(master, std::memory_order_relaxed);
        playing_.store(transport_.playing || counting_ ? 1 : 0, std::memory_order_relaxed);
        position_.store(transport_.position, std::memory_order_relaxed);
        recAck_.store(recWord, std::memory_order_release);  // this block is done with the take it began under
        monAck_.store(mon->gen, std::memory_order_release);
    }
    // The link thread takes this cycle's send blocks to the plug-in chains now (pump), not at its next look.
    if (transport_.playing || counting_) {  // (a count cues the plug-ins too)
        linkBell_.fetch_add(1, std::memory_order_seq_cst);
        if (linkSleeping_.load(std::memory_order_seq_cst)) {
            DAW_RT_TRUSTED_BEGIN  // one wake (futex / __ulock / WakeByAddress) a cycle at most, only while it sleeps
            shm::wakeHere(&linkBell_);
            DAW_RT_TRUSTED_END
        }
    }
    if (tempoCur) tempoAck_.store(tempoCur->gen, std::memory_order_release);  // done with the maps before it
    // Calibrate's click (rec 18): from this cycle's first frame, heard at `host`.
    if (frames > 0)
        if (std::atomic<uint64_t>* heard = clickOut_.exchange(nullptr, std::memory_order_acq_rel)) {
            clickAt_ = 0;
            heard->store(host ? host : 1, std::memory_order_release);
        }
    for (int i = 0; i < frames && clickAt_ < kClickFrames; ++i, ++clickAt_) {
        const float v = 0.5f * (1.0f - float(clickAt_) / kClickFrames) * std::sin(6.2831853f * 1000.0f * float(clickAt_) / float(rate_));
        l[i] += v;
        r[i] += v;
    }
    // The browser's preview, after everything Main measures.
    // A jump is read before the preview it belongs to, so a jump asked after a new preview finds that one.
    const int64_t seek = previewSeek_.exchange(-1, std::memory_order_acquire);
    if (const Preview* want = previewWant_.load(std::memory_order_acquire); want != previewCur_) {
        previewCur_ = want;
        previewAt_ = want ? want->from : 0;
        previewWait_ = want ? want->delay : 0;
    }
    if (seek >= 0 && previewCur_) {
        previewAt_ = seek;
        previewWait_ = 0;
    }
    if (const Preview* p = previewCur_) {
        const int64_t n = int64_t(p->l.size());
        // Preview to Cue: on the cue pair only (while the output plays one), else Main as before.
        const bool toCue = cueLive && previewCue_.load(std::memory_order_relaxed) != 0;
        for (int i = 0; i < frames && previewAt_ < n; ++i) {
            if (previewWait_ > 0) {
                --previewWait_;
                continue;
            }
            const float pl = kPreviewGain * p->l[std::size_t(previewAt_)], pr = kPreviewGain * p->r[std::size_t(previewAt_)];
            if (!toCue) {
                l[i] += pl;
                r[i] += pr;
            } else if (i < kCueMax) {
                cueOutL_[i] += pl;
                cueOutR_[i] += pr;
            }
            ++previewAt_;
        }
        previewAtOut_.store(previewWait_ > 0 ? -previewWait_ : previewAt_, std::memory_order_relaxed);
        previewAck_.store(p->gen, std::memory_order_release);
    }
}

void NativeEngine::setCue(bool live, bool preview, bool click) {
    previewCue_.store(preview ? 1 : 0, std::memory_order_relaxed);
    clickCue_.store(click ? 1 : 0, std::memory_order_relaxed);
    cueLive_.store(live ? 1 : 0, std::memory_order_release);
}

void NativeEngine::mixStopped(const daw::Snapshot& s, float* outL, float* outR, float* peaks, float& master,
                              int64_t deadline) DAW_NONBLOCKING {
    constexpr int B = daw::Player::kMaxBlock;
    Chain* c = thru_.load(std::memory_order_acquire);
    const int thruK = c ? thruLink_.load(std::memory_order_relaxed) : -1;
    const int n = std::min({int(s.tracks.size()), int(s.receives.size()), daw::kMaxTracks});
    ++stoppedBlocks_;
    // Tails ring: they are mixed as playback mixed them at the Stop; else (only the live instrument) at the playhead.
    bool tails = false;
    for (int k = 0; k < daw::kBridgeLinks && !tails; ++k) tails = tailing_[k] != nullptr;
    const int64_t pos = tails ? tailPos_ : transport_.position;
    const float alpha = 1.0f - std::exp(-float(B) / 240.0f);  // a fader's 5 ms smoothing, as the player's
    const float gateStep = float(B) / 256.0f;                 // mute and solo fade over 256 frames, as the player's
    const auto approach = [&](float cur, float want) { return std::fabs(want - cur) < 1e-5f ? want : cur + (want - cur) * alpha; };
    const auto gateTo = [&](float cur, float want) { return want > cur ? std::min(want, cur + gateStep) : std::max(want, cur - gateStep); };
    uint8_t fed[daw::kMaxTracks];
    std::fill(fed, fed + n, uint8_t(0));
    bool seen[daw::kBridgeLinks] = {};
    bool goingSeen[kGoing] = {};
    float busL[B] = {}, busR[B] = {};  // what reaches Main
    bool busFed = false;
    // A track's (or a return's) bus: cleared when it first gets something this block.
    const auto busOf = [&](int t, float*& l, float*& r) {
        if (t < 0) {
            l = busL, r = busR;
            busFed = true;
            return;
        }
        l = tailRb_.left(t), r = tailRb_.right(t);
        if (!fed[t]) {
            std::fill(l, l + B, 0.0f);
            std::fill(r, r + B, 0.0f);
            fed[t] = 1;
        }
    };
    float tl[B], tr[B], cl[B], cr[B];
    for (const int t : s.order) {
        if (t >= n) continue;
        const daw::TrackPlay& tp = s.tracks[std::size_t(t)];
        const int k = tp.link >= 0 && tp.link < daw::kBridgeLinks ? tp.link : -1;
        const float* inL = fed[t] ? tailRb_.left(t) : nullptr;
        const float* inR = fed[t] ? tailRb_.right(t) : nullptr;
        bool have = false, inUsed = false;
        std::fill(tl, tl + B, 0.0f);
        std::fill(tr, tr + B, 0.0f);
        // One live block of a chain into the track's audio; the first that runs takes what plays into the track. One
        // too busy for this block (its plug-ins being changed) takes it too, and plays silence: never its dry input
        // at a level its plug-ins don't give. Outboard gear runs in the interface's cycle, never live: the input
        // goes past it (below).
        const auto run = [&](Chain* ch) {
            const bool withIn = inL && !inUsed;
            if (!ch->playLive(cl, cr, B, deadline, withIn ? inL : nullptr, withIn ? inR : nullptr)) {
                if (withIn && !ch->inCycle()) inUsed = true;
                return false;
            }
            for (int i = 0; i < B; ++i) tl[i] += cl[i], tr[i] += cr[i];
            have = true;
            inUsed = inUsed || withIn;
            return true;
        };
        if (k >= 0) {
            seen[k] = true;
            Chain* done[2 + kGoing] = {};
            int nd = 0;
            const auto once = [&](Chain* ch) {
                for (int i = 0; i < nd; ++i)
                    if (done[i] == ch) return false;
                done[nd++] = ch;
                return true;
            };
            // The track the controllers play, played live.
            if (c && k == thruK && once(c)) run(c);
            // Chains no longer played live: their let-go (note offs, Sustain off, All Notes Off) and its release.
            for (int g = 0; g < kGoing; ++g) {
                Chain* o = going_[g].load(std::memory_order_relaxed);
                if (!o || goingLink_[g].load(std::memory_order_relaxed) != k) continue;
                goingSeen[g] = true;
                if (o == c) continue;  // picked: thru ran it, and the slot stays (it goes once it isn't picked and is done)
                if (!once(o)) continue;
                if (!run(o) && !o->lettingGo()) going_[g].store(nullptr, std::memory_order_release);
            }
            // Stop's tail (#850), or a chain fed by tracks that ring on into it (#921).
            Chain* wired = tailOf_[k].load(std::memory_order_acquire);
            if (tailing_[k] && tailing_[k] != wired) tailing_[k] = nullptr;  // unwired: no longer ours to play
            if (!tailing_[k] && inL) tailing_[k] = wired;  // fed: its plug-ins run on what comes in, and ring on
            if (Chain* tc = tailing_[k]; tc && once(tc))   // not run above (as the controllers' track or letting go)
                if (!run(tc) && tc->liveIdle()) tailing_[k] = nullptr;
        }
        if (inL && !inUsed) {  // no plug-ins ran on it: what plays into the track goes on through
            for (int i = 0; i < B; ++i) tl[i] += inL[i], tr[i] += inR[i];
            have = true;
        }
        TailSmooth& m = tailSm_[t];
        if (!have) {
            m.at = 0;
            continue;
        }
        // Gains: as the mix had them at pos, smoothed from the last block's (a drag while it rings).
        const daw::Player::MixGains want = daw::Player::gainsAt(s, t, pos, &liveControls_);
        if (m.at + 1 != stoppedBlocks_) {  // not heard in the last block: at what the mix has here
            m.l = want.l, m.r = want.r, m.direct = want.direct, m.sends = want.sends;
            std::copy(want.send, want.send + daw::kMaxReturns, m.send);
        }
        m.at = stoppedBlocks_;
        const float l0 = m.l, r0 = m.r, d0 = m.direct, s0 = m.sends;
        float sd0[daw::kMaxReturns];
        std::copy(m.send, m.send + daw::kMaxReturns, sd0);
        m.l = approach(m.l, want.l), m.r = approach(m.r, want.r);
        m.direct = gateTo(m.direct, want.direct), m.sends = gateTo(m.sends, want.sends);
        for (int r = 0; r < daw::kMaxReturns; ++r) m.send[r] = approach(m.send[r], want.send[r]);
        float fl[B], fr[B];  // after fader and pan
        for (int i = 0; i < B; ++i) {
            const float x = float(i + 1) / float(B);
            fl[i] = tl[i] * (l0 + (m.l - l0) * x);
            fr[i] = tr[i] * (r0 + (m.r - r0) * x);
        }
        const bool ret = tp.ret >= 0;
        if (d0 > 0.0f || m.direct > 0.0f) {
            float *dl, *dr;
            busOf(ret ? -1 : tp.out, dl, dr);
            float pk = 0.0f;
            for (int i = 0; i < B; ++i) {
                const float g = d0 + (m.direct - d0) * float(i + 1) / float(B);
                const float a = fl[i] * g, b = fr[i] * g;
                dl[i] += a, dr[i] += b;
                pk = std::max(pk, std::max(std::fabs(a), std::fabs(b)));
            }
            peaks[t] = std::max(peaks[t], pk);
        }
        if (!ret && (s0 > 0.0f || m.sends > 0.0f))
            for (int r = 0; r < daw::kMaxReturns; ++r) {
                const int rt = s.retTrack[r];
                const float a = sd0[r] * s0, b = m.send[r] * m.sends;
                if (rt < 0 || rt >= n || rt == tp.out || (!(a > 0.0f) && !(b > 0.0f))) continue;
                float *dl, *dr;
                busOf(rt, dl, dr);
                const float* srcL = tp.sendPre[r] ? tl : fl;
                const float* srcR = tp.sendPre[r] ? tr : fr;
                for (int i = 0; i < B; ++i) {
                    const float v = a + (b - a) * float(i + 1) / float(B);
                    dl[i] += srcL[i] * v, dr[i] += srcR[i] * v;
                }
            }
    }
    // Chains letting go on a link no track has now: their let-go still runs, unheard.
    for (int g = 0; g < kGoing; ++g) {
        Chain* o = going_[g].load(std::memory_order_relaxed);
        if (!o || goingSeen[g] || o == c) continue;
        if (!o->playLive(cl, cr, B, deadline) && !o->lettingGo()) going_[g].store(nullptr, std::memory_order_release);
    }
    // Main: its plug-ins' tail, fed with what reaches it, then its volume.
    bool mainHave = false;
    float ml[B], mr[B];
    const int mk = s.masterLink >= 0 && s.masterLink < daw::kBridgeLinks ? s.masterLink : -1;
    if (mk >= 0) {
        seen[mk] = true;
        Chain* wired = tailOf_[mk].load(std::memory_order_acquire);
        if (tailing_[mk] && tailing_[mk] != wired) tailing_[mk] = nullptr;
        if (!tailing_[mk] && busFed) tailing_[mk] = wired;
        if (Chain* mc = tailing_[mk]) {
            if (mc->playLive(ml, mr, B, deadline, busFed ? busL : nullptr, busFed ? busR : nullptr)) mainHave = true;
            else if (mc->liveIdle()) tailing_[mk] = nullptr;
            else if (busFed && !mc->inCycle()) busFed = false;  // busy this block: silence, as a track's (above)
        }
    }
    if (!mainHave && busFed) {  // no plug-ins on Main (or outboard gear there, which runs only in the interface's cycle)
        std::copy(busL, busL + B, ml);
        std::copy(busR, busR + B, mr);
        mainHave = true;
    }
    // A chain whose track is gone: nothing to hear it through.
    for (int k = 0; k < daw::kBridgeLinks; ++k)
        if (!seen[k]) tailing_[k] = nullptr;
    if (!mainHave) {
        mainAt_ = 0;
        return;
    }
    const float wantMain = daw::Player::mainAt(s, pos, &liveControls_);
    if (mainAt_ + 1 != stoppedBlocks_) tailMain_ = wantMain;
    mainAt_ = stoppedBlocks_;
    const float m0 = tailMain_;
    tailMain_ = approach(tailMain_, wantMain);
    for (int i = 0; i < B; ++i) {
        const float g = m0 + (tailMain_ - m0) * float(i + 1) / float(B);
        outL[i] += ml[i] * g;
        outR[i] += mr[i] * g;
        master = std::max(master, std::max(std::fabs(outL[i]), std::fabs(outR[i])));
    }
}

void NativeEngine::takeCue(float* l, float* r, int frames) DAW_NONBLOCKING {
    const int n = std::clamp(std::min(frames, cueFrames_), 0, kCueMax);
    std::copy(cueOutL_, cueOutL_ + n, l);
    std::copy(cueOutR_, cueOutR_ + n, r);
    if (frames > n) {
        std::fill(l + n, l + frames, 0.0f);
        std::fill(r + n, r + frames, 0.0f);
    }
}

void NativeEngine::preview(std::shared_ptr<Preview> p) {
    if (!p) p = std::make_shared<Preview>();  // stopping is an empty preview, so it has a generation too
    p->gen = ++previewGen_;
    previewKeep_.push_back(p);
    previewWant_.store(p.get(), std::memory_order_release);
    const uint64_t ack = previewAck_.load(std::memory_order_acquire);
    std::erase_if(previewKeep_, [&](const std::shared_ptr<Preview>& k) { return k->gen < ack; });
}

void NativeEngine::previewSeek(double fraction) {
    if (previewKeep_.empty()) return;
    const auto& p = previewKeep_.back();  // the newest: what plays, or an empty one after a stop
    if (p->l.empty() || !std::isfinite(fraction)) return;
    const int64_t n = int64_t(p->l.size());
    previewSeek_.store(std::clamp(int64_t(std::llround(std::clamp(fraction, 0.0, 1.0) * double(n))), int64_t(0), n - 1), std::memory_order_release);
}

std::vector<int> NativeEngine::previewPeaks(const Preview& p, int n) {
    std::vector<int> out(std::size_t(std::max(0, n)), 0);
    const std::size_t frames = p.l.size();
    if (frames == 0 || n <= 0) return out;
    for (int k = 0; k < n; ++k) {
        const std::size_t a = frames * std::size_t(k) / std::size_t(n), b = std::max(a + 1, frames * std::size_t(k + 1) / std::size_t(n));
        float m = 0.0f;
        for (std::size_t i = a; i < b && i < frames; ++i) m = std::max({m, std::fabs(p.l[i]), std::fabs(p.r[i])});
        out[std::size_t(k)] = int(std::lround(std::clamp(m, 0.0f, 1.0f) * 255.0f));
    }
    return out;
}

std::shared_ptr<NativeEngine::Preview> NativeEngine::decodePreview(const fs::path& file, int rate, std::string& error) {
    if (!validRate(rate)) rate = kDefaultRate;
    const int64_t kPreviewFrames = kPreviewSeconds * rate;
    std::FILE* f = openFile(file, "rb");
    if (!f) {
        error = "can't open";
        return nullptr;
    }
    FileReader reader(f);
    auto dec = daw::media::Decoder::open(reader, error);
    if (!dec) {
        std::fclose(f);
        return nullptr;
    }
    const auto info = dec->info();
    const int channels = int(std::max<uint32_t>(1, info.channels));
    const int64_t most = info.rate > 0 ? kPreviewSeconds * int64_t(info.rate) : kPreviewFrames;
    std::vector<float> inter;
    inter.reserve(std::size_t(std::min<int64_t>(int64_t(info.frames), most)) * std::size_t(channels));
    std::vector<float> buf(4096 * std::size_t(channels));
    int64_t got = 0;
    for (size_t n; got < most && (n = dec->read(buf.data(), 4096)) > 0; got += int64_t(n))
        inter.insert(inter.end(), buf.begin(), buf.begin() + std::ptrdiff_t(n * std::size_t(channels)));
    std::fclose(f);
    if (info.rate != uint32_t(rate) && info.rate > 0) {
        daw::media::Resampler rs(info.rate, uint32_t(rate), uint32_t(channels));
        std::vector<float> out;
        rs.process(inter.data(), inter.size() / std::size_t(channels), out);
        rs.flush(out);
        inter.swap(out);
    }
    auto p = std::make_shared<Preview>();
    const std::size_t frames = std::min<std::size_t>(inter.size() / std::size_t(channels), std::size_t(kPreviewFrames));
    p->l.resize(frames);
    p->r.resize(frames);
    for (std::size_t i = 0; i < frames; ++i) {
        p->l[i] = inter[i * std::size_t(channels)];
        p->r[i] = inter[i * std::size_t(channels) + std::size_t(channels > 1 ? 1 : 0)];
    }
    return p;
}

// ---------- Recording ----------

bool NativeEngine::recordStart(int track, int pair, std::shared_ptr<HardwareHub> hub, int roundTrip, std::string& error) {
    if (recording()) recordStop();
    if (track < 0 && (pair < 0 || pair >= HardwareHub::kPairs || !hub)) {
        error = "Pick the track's Input first.";
        return false;
    }
    if (track >= daw::kMaxTracks) {
        error = "That track isn't in the project.";
        return false;
    }
    recTrack_ = track;
    recPair_ = track >= 0 ? -1 : pair;
    recHub_ = track >= 0 ? nullptr : std::move(hub);
    recRoundTrip_ = std::max(0, roundTrip);
    if (recHub_) recHub_->retain();  // the interface stays open while it records
    if (!recRing_) recRing_ = std::make_unique<float[]>(kRecRing);
    recW_ = 0, recR_ = 0;
    recLost_ = false;
    recStart_ = -1;
    recStopAt_ = INT64_MAX;
    take_ = Take{};
    recFull_ = false;
    // Written to disk as it records (recs 17): a crash or a full disk keeps what was recorded. Takes older than a
    // week go first (one kept in Audio Files is there; one that wasn't is the person's to fetch meanwhile).
    if (!takeFolder_.empty()) {
        std::error_code ec;
        const auto week = fs::file_time_type::clock::now() - std::chrono::hours(24 * 7);
        for (fs::directory_iterator it(takeFolder_, ec), end; !ec && it != end; it.increment(ec))
            if (it->path().extension() == ".wav" && it->last_write_time(ec) < week) fs::remove(it->path(), ec);
        const std::time_t now = std::time(nullptr);
        char name[64];
        std::strftime(name, sizeof name, "Take %Y-%m-%d %H.%M.%S", std::localtime(&now));
        fs::path at = takeFolder_ / (std::string(name) + ".wav");
        for (int k = 2; fs::exists(at, ec) && k < 100; ++k) at = takeFolder_ / (std::string(name) + " " + std::to_string(k) + ".wav");
        takeFile_.open(at, rate_);  // a folder that can't take it: the take is kept in memory only, as before
    }
    recQuit_ = false;
    {
        std::lock_guard<std::mutex> l(mutex_);
        recPeaks_.clear();
    }
    recState_.store((++recGen_ << 2) | 1, std::memory_order_release);  // a new take: a word no older block can match
    recThread_ = std::thread([this] { recorder(); });
    KeepAwake::set("record", true);  // no idle sleep while a take records (deeper recs 13)
    return true;
}

NativeEngine::Take NativeEngine::recordStop() {
    if (!recording()) return {};
    // The interface: what's heard now comes back a round trip from now.
    if (recHub_ && (recState_.load(std::memory_order_acquire) & 3) == 2)
        recStopAt_.store(recHub_->now() + 2 * recHub_->buffer() + recRoundTrip_, std::memory_order_release);
    const uint64_t off = ++recGen_ << 2;
    recState_.store(off, std::memory_order_release);
    // A block that began under the take may still be writing its ring: the audio thread has left it once it has
    // finished one under `off` (bounded: with no output running there is no block to wait for).
    for (int i = 0; i < 200 && recAck_.load(std::memory_order_acquire) != off; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    recQuit_ = true;
    recThread_.join();
    if (recHub_) recHub_->release();
    recHub_.reset();
    Take t = std::move(take_);
    take_ = Take{};
    t.lost = t.lost || recLost_.load();
    if (!takeFile_.path().empty()) {
        t.full = takeFile_.full();
        if (takeFile_.frames() > 0 || takeFile_.isOpen()) t.file = takeFile_.path();
        takeFile_.close();
        std::error_code ec;
        if (takeFile_.frames() == 0) fs::remove(takeFile_.path(), ec), t.file.clear();  // nothing played
    }
    KeepAwake::set("record", false);
    return t;
}

// Moves the take out of the audio thread's ring, or reads it from the
// interface's input as it comes in, until stopped.
void NativeEngine::recorder() {
    std::vector<float> l(4096), r(4096);
    int64_t io = INT64_MIN;
    bool started = false;
    // The take's peaks for the editor (motion rec 26): the loudest sample of each 20 ms, both sides.
    const size_t per = size_t(std::max(1, rate_ / kRecPeakPerSecond));
    size_t inPeak = 0;
    float hi = 0.0f;
    std::vector<uint8_t> peaks;
    for (;;) {
        const bool quit = recQuit_.load(std::memory_order_acquire);
        if (quit) std::this_thread::sleep_for(std::chrono::milliseconds(10));  // the last block lands
        if (!started) {
            // The start frame is published after the host time it belongs to; read it first, the time after.
            const int64_t at = recStart_.load(std::memory_order_acquire);
            if (at >= 0) {
                started = true;
                take_.start = at;
            }
        }
        const size_t had = take_.pcm.size();
        if (started && take_.full) {  // the disk filled up: the take ended there; the input is let go of
            recR_.store(recW_.load(std::memory_order_acquire), std::memory_order_release);
        } else if (started && recTrack_ >= 0) {
            const uint64_t w = recW_.load(std::memory_order_acquire);
            for (uint64_t p = recR_.load(std::memory_order_relaxed); p < w; ++p) take_.pcm.push_back(recRing_[p % kRecRing]);
            recR_.store(w, std::memory_order_release);
        } else if (started && recHub_) {
            if (io == INT64_MIN) io = recHub_->frameAt(recHost_.load(std::memory_order_relaxed)) + recRoundTrip_;
            int64_t upTo = recHub_->now();
            if (quit) {
                const int64_t end = recStopAt_.load(std::memory_order_acquire);
                if (end != INT64_MAX) recHub_->waitUntil(end + 1, 1000);
                upTo = std::min(recHub_->now(), end);
            }
            if (upTo - io > HardwareHub::kRing - 8192) take_.lost = true;  // fell behind: the oldest are gone
            while (io < upTo) {
                const int n = int(std::min<int64_t>(4096, upTo - io));
                recHub_->read(recPair_, io, l.data(), r.data(), n);
                for (int i = 0; i < n; ++i) {
                    take_.pcm.push_back(l[size_t(i)]);
                    take_.pcm.push_back(r[size_t(i)]);
                }
                io += n;
            }
        }
        for (size_t i = had; i + 1 < take_.pcm.size(); i += 2) {
            hi = std::max({hi, std::fabs(take_.pcm[i]), std::fabs(take_.pcm[i + 1])});
            if (++inPeak == per) {
                peaks.push_back(uint8_t(std::lround(std::min(hi, 1.0f) * 255.0f)));
                inPeak = 0;
                hi = 0.0f;
            }
        }
        if (!peaks.empty()) {
            std::lock_guard<std::mutex> lk(mutex_);
            recPeaks_.insert(recPeaks_.end(), peaks.begin(), peaks.end());
            peaks.clear();
        }
        if (!take_.full) keepTake(had);
        if (quit) break;
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
}

// The take's new frames onto its file (recs 17). A write that fails for want of room ends the take there: the file is
// whole up to its last frame, and the take in memory is cut to the same frame, so both say the same.
void NativeEngine::keepTake(size_t from) {
    if (!takeFile_.isOpen() || takeFile_.failed() || take_.pcm.size() <= from) return;
    if (takeFile_.append(take_.pcm.data() + from, (take_.pcm.size() - from) / 2)) return;
    if (!takeFile_.full()) return;  // another error: the take goes on in memory
    take_.full = true;
    take_.pcm.resize(size_t(takeFile_.frames()) * 2);
    recFull_.store(true, std::memory_order_release);
}

// Replaced configs are freed once the audio thread has finished a block under a newer one (its acknowledgement
// carries the generation); until then the old one stays, so no block reads freed memory.
void NativeEngine::reapMon(bool wait) {
    if (monOld_.empty()) return;
    for (int i = 0; wait && i < 100 && monAck_.load(std::memory_order_acquire) < monNow_->gen; ++i)
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    if (monAck_.load(std::memory_order_acquire) >= monNow_->gen) monOld_.clear();  // each releases its hub
}

void NativeEngine::setThru(int link, std::shared_ptr<Chain> chain) {
    std::lock_guard<std::mutex> one(thruMutex_);  // the ring has one producer
    const int was = thruLink_.load(std::memory_order_relaxed);
    thru_.store(nullptr, std::memory_order_release);
    thruLink_.store(link, std::memory_order_relaxed);
    thru_.store(chain.get(), std::memory_order_release);
    // The audio thread reads thru_ once a block and counts each block it finished (thruBlocks_): a chain it no
    // longer points at is let go once two blocks have finished since (one may have started before the switch).
    const uint64_t now = thruBlocks_.load(std::memory_order_acquire);
    constexpr uint64_t kHeld = UINT64_MAX;
    // A chain sent to the audio thread and not taken into a slot yet (read the tail first: it moves after the slot).
    const auto inRing = [&](const Chain* c) {
        const uint32_t h = goingHead_.load(std::memory_order_relaxed);
        for (uint32_t t = goingTail_.load(std::memory_order_acquire); t != h; ++t)
            if (goingRing_[t % kGoingRing].chain == c) return true;
        return false;
    };
    // Full (32 chains with a let-go, all four slots busy): no wait. The chain keeps its let-go, sent the next time it
    // runs live (picked again); said once.
    const auto push = [&](GoingNote n) {
        const uint32_t h = goingHead_.load(std::memory_order_relaxed);
        if (h - goingTail_.load(std::memory_order_acquire) >= kGoingRing) {
            if (!ringFullSaid_) std::fprintf(stderr, "native: let-go ring full, a live instrument lets go when next played\n");
            ringFullSaid_ = true;
            return;
        }
        goingRing_[h % kGoingRing] = n;
        goingHead_.store(h + 1, std::memory_order_release);
    };
    for (auto& [c, since] : thruKept_)
        if (c != chain && since == kHeld) {
            since = now;
            // Its held notes' offs now go elsewhere, and its live blocks go on while stopped until they are sent: the
            // audio thread lists it in a slot. Nothing played on it since its last let-go: nothing to send.
            if (c->letGoLive() && !inRing(c.get())) push({c.get(), was});
        }
    auto going = [&](const Chain* c) {
        for (const auto& g : going_)
            if (g.load(std::memory_order_acquire) == c) return true;
        return false;
    };
    // Kept while the ring or a slot names it (ring first: the audio thread fills the slot, then moves the tail).
    std::erase_if(thruKept_, [&](const auto& e) {
        return e.first != chain && e.second != kHeld && now >= e.second + 2 && !inRing(e.first.get()) && !going(e.first.get());
    });
    bool kept = false;
    for (auto& [c, since] : thruKept_)
        if (c == chain) kept = true, since = kHeld;
    if (chain && !kept) thruKept_.emplace_back(chain, kHeld);
}

void NativeEngine::monitor(int track, int pair, std::shared_ptr<HardwareHub> hub) {
    if (track < 0 || pair < 0 || pair >= HardwareHub::kPairs) hub.reset();
    const int t = hub ? track : -1, p = hub ? pair : -1;
    if (hub == monNow_->hub && monNow_->track == t && monNow_->pair == p) return;
    reapMon(false);
    // One object holds the hub, track and pair together: a block never pairs one setup's hub with another's track.
    auto fresh = std::make_unique<MonCfg>(std::move(hub), t, p, ++monGen_);
    monOld_.push_back(std::move(monNow_));
    monNow_ = std::move(fresh);
    monCfg_.store(monNow_.get(), std::memory_order_release);
    // Wait for the acknowledgement only when an old setup held a hub the audio thread may still be reading.
    bool held = false;
    for (const auto& o : monOld_) held = held || o->hub;
    reapMon(held);
}

}  // namespace bridge
