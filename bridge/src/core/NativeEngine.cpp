#include "NativeEngine.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>

#include "Protocol.h"
#include "daw/media.h"
#include "daw/snapshot_io.h"

namespace bridge {

namespace {

// The decoders pull from a file on disk.
class FileReader : public daw::media::Reader {
public:
    explicit FileReader(std::FILE* f) : f_(f) {}
    size_t read(void* dst, size_t size) override { return std::fread(dst, 1, size, f_); }
    bool seek(int64_t offset, int origin) override {
        return std::fseek(f_, long(offset), origin == 0 ? SEEK_SET : origin == 1 ? SEEK_CUR : SEEK_END) == 0;
    }
    int64_t tell() override { return int64_t(std::ftell(f_)); }

private:
    std::FILE* f_;
};

}  // namespace

NativeEngine::NativeEngine(Locate locate) : locate_(std::move(locate)) {
    player_.declick = true;
    player_.live = &liveControls_;
    links_ = std::make_unique<daw::BridgeLink[]>(daw::kBridgeLinks);  // zeroed: every link off
    for (int k = 0; k < daw::kBridgeLinks; ++k) links_[k].minAhead.store(0x7fffffff, std::memory_order_relaxed);
    streams_ = std::make_unique<daw::BridgeStreams>(links_.get());
    loaderThread_ = std::thread([this] { loader(); });
    linkThread_ = std::thread([this] { linkThread(); });
}

NativeEngine::~NativeEngine() {
    linkQuit_ = true;
    if (linkThread_.joinable()) linkThread_.join();
    unwire();
    {
        std::lock_guard<std::mutex> l(mutex_);
        quit_ = true;
    }
    wake_.notify_all();
    if (loaderThread_.joinable()) loaderThread_.join();
    // The output is stopped before this (NativeOut), so nothing renders any more.
    delete pending_.exchange(nullptr);
    delete current_;
    for (auto& r : retired_) delete r.exchange(nullptr);
}

bool NativeEngine::setSong(const std::vector<uint8_t>& snapshot, const std::vector<std::pair<int, std::string>>& sources,
                           const std::map<std::string, Render>& renders) {
    daw::Snapshot check;
    if (!daw::readSnapshot(snapshot.data(), snapshot.size(), check)) return false;
    // The files it plays: its sources that are files, and the files its renders are made from.
    std::set<std::string> files;
    for (const auto& [id, key] : sources) {
        if (auto r = renders.find(key); r != renders.end()) files.insert(r->second.blob);
        else files.insert(key);
    }
    std::map<std::string, fs::path> found;
    for (const auto& hash : files)
        if (!renders.count(hash)) found[hash] = locate_ ? locate_(hash) : fs::path();
    {
        std::lock_guard<std::mutex> l(mutex_);
        bytes_ = snapshot;
        sourceIds_ = sources;
        renders_ = renders;
        for (auto& [hash, path] : found)
            if (!files_.count(hash)) paths_[hash] = path;
        // Let go of what the song doesn't use any more (the audio thread's song keeps its own until it's replaced).
        std::set<std::string> keep = files;
        for (const auto& [id, key] : sources) keep.insert(key);
        for (auto it = files_.begin(); it != files_.end();) it = keep.count(it->first) ? std::next(it) : files_.erase(it);
        for (auto it = failed_.begin(); it != failed_.end();) it = keep.count(*it) ? std::next(it) : failed_.erase(it);
        publish();
    }
    wake_.notify_all();  // files it needs that aren't decoded yet
    freeRetired();
    return true;
}

void NativeEngine::publish() {
    auto* song = new Song();
    if (!daw::readSnapshot(bytes_.data(), bytes_.size(), song->snapshot)) {
        delete song;
        return;
    }
    int most = -1;
    for (const auto& [id, hash] : sourceIds_) most = std::max(most, id);
    song->snapshot.sources.assign(std::size_t(most + 1), daw::Source{});
    for (const auto& [id, hash] : sourceIds_) {
        if (id < 0) continue;
        const auto it = files_.find(hash);
        if (it == files_.end() || !it->second) continue;
        const Decoded& d = *it->second;
        song->snapshot.sources[std::size_t(id)] = daw::Source{d.planar.data(), d.frames, d.channels};
        song->keep.push_back(it->second);
    }
    // Warped clips play unwarped here for now (no streams).
    for (auto& c : song->snapshot.clips) c.stream = -1;
    song->snapshot.seq = ++seq_;
    song->snapshot.pageFades = false;
    song->snapshot.prepare();
    tracks_.store(int(std::min<std::size_t>(song->snapshot.tracks.size(), daw::kMaxTracks)), std::memory_order_relaxed);
    delete pending_.exchange(song, std::memory_order_acq_rel);
}

void NativeEngine::freeRetired() {
    const uint32_t w = retireW_.load(std::memory_order_acquire);
    while (retireR_ != w) {
        delete retired_[retireR_ % kRetired].exchange(nullptr);
        ++retireR_;
    }
}

std::shared_ptr<NativeEngine::Decoded> NativeEngine::decode(const fs::path& file, std::string& error) {
    std::FILE* f = std::fopen(file.string().c_str(), "rb");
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
    std::vector<float> inter;
    inter.reserve(std::size_t(info.frames) * std::size_t(channels));
    std::vector<float> buf(4096 * std::size_t(channels));
    for (size_t n; (n = dec->read(buf.data(), 4096)) > 0;) inter.insert(inter.end(), buf.begin(), buf.begin() + std::ptrdiff_t(n * std::size_t(channels)));
    std::fclose(f);
    if (info.rate != uint32_t(kRate) && info.rate > 0) {  // the engine plays at 48 kHz, as the page's
        daw::media::Resampler rs(info.rate, uint32_t(kRate), uint32_t(channels));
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
    std::shared_ptr<Decoded> from;
    {
        std::lock_guard<std::mutex> l(mutex_);
        const auto it = files_.find(r.blob);
        if (it != files_.end()) from = it->second;
    }
    if (!from || from->frames <= 0) {
        error = "no source";
        return nullptr;
    }
    const auto ch = std::size_t(from->channels), n = std::size_t(from->frames);
    std::vector<float> inter(n * ch);
    for (std::size_t i = 0; i < n; ++i)
        for (std::size_t c = 0; c < ch; ++c) inter[i * ch + c] = from->planar[c * n + i];
    const auto out = daw::media::renderClip(inter.data(), n, uint32_t(ch), uint32_t(kRate), r.map, r.settings);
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

void NativeEngine::loader() {
    std::unique_lock<std::mutex> l(mutex_);
    while (!quit_) {
        // The next file the song uses that isn't decoded or known missing; a
        // render once the file it's made from is in.
        std::string next;
        const Render* spec = nullptr;
        for (const auto& [id, key] : sourceIds_) {
            if (files_.count(key) || failed_.count(key)) continue;
            const auto r = renders_.find(key);
            if (r == renders_.end()) {
                next = key;
                break;
            }
            if (failed_.count(r->second.blob)) continue;  // its file isn't there: silent
            next = files_.count(r->second.blob) ? key : r->second.blob;
            spec = files_.count(r->second.blob) ? &r->second : nullptr;
            break;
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
        l.unlock();
        std::string error;
        std::shared_ptr<Decoded> d;
        if (spec) d = from ? render(job, error) : nullptr;
        else d = file.empty() ? nullptr : decode(file, error);
        l.lock();
        if (d) {
            files_[next] = std::move(d);
            publish();  // the clips with it play from the next block
        } else {
            failed_.insert(next);
            if (!spec) newlyMissing_.push_back(next);  // a file not in the folder (a render that fails just plays silent)
        }
    }
}

void NativeEngine::play(int64_t from) {
    playFrom_.store(from, std::memory_order_relaxed);
    playCmd_.store(1, std::memory_order_release);
    // A file that wasn't there is looked for again (it may have reached the folder since).
    {
        std::lock_guard<std::mutex> l(mutex_);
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
}
void NativeEngine::stop() { playCmd_.store(2, std::memory_order_release); }
void NativeEngine::setTempo(double bpm, int num, int den) {
    if (std::isfinite(bpm) && bpm > 0) bpm_.store(bpm, std::memory_order_relaxed);
    if (num > 0 && den > 0) {
        sigNum_.store(num, std::memory_order_relaxed);
        sigDen_.store(den, std::memory_order_relaxed);
    }
}

// ---------- Plug-in links (the page's bridge worker, web/src/arrange/bridge/worker.ts, in C++) ----------

namespace {
constexpr int kBaseHorizon = 14400;  // 300 ms on top of the chain's latency, as the page asks
constexpr int kMaxHorizon = daw::kBridgeRet - 4 * daw::kBridgeBlock;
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
        chain->setTap(std::make_shared<const Chain::Sender>([sink](std::vector<uint8_t> b) {
            std::lock_guard<std::mutex> sl(sink->m);
            if (sink->engine) sink->engine->receive(sink->link, b);
        }));
        const int latency = chain->latency();
        w.latency = latency;
        links_[k].latency.store(latency, std::memory_order_relaxed);
        links_[k].horizon.store(std::min(kMaxHorizon, kBaseHorizon + latency), std::memory_order_relaxed);
        links_[k].on.store(1, std::memory_order_release);
        wires_[k] = std::move(w);
    }
}

void NativeEngine::unwire() {
    std::lock_guard<std::mutex> l(wiresMutex_);
    for (auto& [k, w] : wires_) {
        w.chain->setTap(nullptr);
        std::lock_guard<std::mutex> sl(w.sink->m);
        w.sink->engine = nullptr;
    }
    wires_.clear();
}

void NativeEngine::linkThread() {
    while (!linkQuit_.load(std::memory_order_relaxed)) {
        {
            std::lock_guard<std::mutex> l(wiresMutex_);
            for (auto& [k, w] : wires_) {
                // A latency change: Togeda Bridge realigns the running stream itself
                // (Chain::refreshLatency), so only the horizon follows; no restart.
                const int latency = w.chain->latency();
                if (latency != w.latency) {
                    w.latency = latency;
                    links_[k].latency.store(latency, std::memory_order_relaxed);
                    links_[k].horizon.store(std::min(kMaxHorizon, kBaseHorizon + latency), std::memory_order_relaxed);
                }
                pump(k, *w.chain);
            }
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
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
        const int frames = std::clamp(slot.frames, 0, daw::kBridgeBlock);
        BlockHeader h{};
        h.type = kAudioIn;
        h.channels = 2;
        h.stream = uint16_t(chain.stream());
        h.epoch = slot.epoch + kEpochBase;
        h.pos = slot.pos;
        h.frames = frames;
        h.flags = slot.flags;
        h.sigNum = slot.sigNum;
        h.sigDen = slot.sigDen;
        h.timeline = slot.timeline;
        h.bpm = slot.bpm;
        h.sendTime = nowMs();
        std::vector<uint8_t> block(sizeof h + std::size_t(frames) * 2 * sizeof(float));
        std::memcpy(block.data(), &h, sizeof h);
        std::memcpy(block.data() + sizeof h, slot.left, std::size_t(frames) * sizeof(float));
        std::memcpy(block.data() + sizeof h + std::size_t(frames) * sizeof(float), slot.right, std::size_t(frames) * sizeof(float));
        chain.push(std::move(block));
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
void NativeEngine::setLoop(bool on, int64_t start, int64_t end) {
    loopStart_.store(start, std::memory_order_relaxed);
    loopEnd_.store(end, std::memory_order_relaxed);
    loopOn_.store(on ? 1 : 0, std::memory_order_relaxed);
}
void NativeEngine::live(int i, int what, float v) {
    if (i >= daw::kMaxTracks || what < 0 || what > 1 + daw::kMaxReturns || !std::isfinite(v)) return;
    liveControls_.set(i < 0 ? daw::LiveControls::kMaster : i, what, v, seq_.load(std::memory_order_relaxed));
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
    std::lock_guard<std::mutex> l(mutex_);
    st.missing.swap(newlyMissing_);
    return st;
}

void NativeEngine::render(float* l, float* r, int frames) {
    constexpr int B = daw::Player::kMaxBlock;
    int done = 0;
    // What's left of the last block first.
    while (done < frames && leftAt_ < leftN_) {
        l[done] = leftL_[leftAt_];
        r[done] = leftR_[leftAt_];
        ++done;
        ++leftAt_;
    }
    while (done < frames) {
        if (Song* next = pending_.exchange(nullptr, std::memory_order_acq_rel)) {
            const uint32_t w = retireW_.load(std::memory_order_relaxed);
            if (current_ && w - retireR_ < kRetired) {  // ring full: leak it rather than free here
                retired_[w % kRetired].store(current_, std::memory_order_relaxed);
                retireW_.store(w + 1, std::memory_order_release);
            }
            current_ = next;
        }
        bool restart = false;
        switch (playCmd_.exchange(0, std::memory_order_acq_rel)) {
            case 1:
                restart = true;
                transport_.playing = true;
                transport_.position = playFrom_.load(std::memory_order_relaxed);
                break;
            case 2:
                transport_.playing = false;
                break;
            default:
                break;
        }
        transport_.loop = loopOn_.load(std::memory_order_relaxed) != 0;
        transport_.loopStart = loopStart_.load(std::memory_order_relaxed);
        transport_.loopEnd = loopEnd_.load(std::memory_order_relaxed);
        static const daw::Snapshot kEmpty;
        const daw::Snapshot& s = current_ ? current_->snapshot : kEmpty;
        float peaks[daw::kMaxTracks];
        float master = 0.0f;
        const int want = frames - done;
        // Straight into the output when a whole block fits, else through the leftover buffer.
        float* outL = want >= B ? l + done : leftL_;
        float* outR = want >= B ? r + done : leftR_;
        // Plug-in tracks: processed audio from their chains, or dry when late.
        // While the streams cue up at play the transport waits, in silence.
        const float* ext[daw::kMaxTracks];
        const daw::BridgeTempo tempo{bpm_.load(std::memory_order_relaxed), sigNum_.load(std::memory_order_relaxed),
                                     sigDen_.load(std::memory_order_relaxed)};
        if (streams_->prepare(s, transport_, restart, B, tempo, ext, daw::kMaxTracks)) {
            player_.process(s, transport_, outL, outR, B, peaks, master, ext, -1, nullptr, streams_->master(),
                            streams_->masterPeaks());
            streams_->advance(B);
        } else {
            player_.hold(s, outL, outR, B);  // fades out what played before the locate
            std::fill(peaks, peaks + std::min<std::size_t>(s.tracks.size(), daw::kMaxTracks), 0.0f);
        }
        // Main's loudness, measured on the mix before Mono folds it (as arrange_main.cpp).
        if (restart) loudness_.clear();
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
        if (want >= B) {
            done += B;
        } else {
            leftN_ = B;
            leftAt_ = 0;
            while (done < frames) {
                l[done] = leftL_[leftAt_];
                r[done] = leftR_[leftAt_];
                ++done;
                ++leftAt_;
            }
        }
        const int n = int(std::min<std::size_t>(s.tracks.size(), daw::kMaxTracks));
        for (int t = 0; t < n; ++t)
            if (peaks[t] > peaks_[t].load(std::memory_order_relaxed)) peaks_[t].store(peaks[t], std::memory_order_relaxed);
        if (master > peaks_[daw::kMaxTracks].load(std::memory_order_relaxed))
            peaks_[daw::kMaxTracks].store(master, std::memory_order_relaxed);
        playing_.store(transport_.playing ? 1 : 0, std::memory_order_relaxed);
        position_.store(transport_.position, std::memory_order_relaxed);
    }
}

}  // namespace bridge
