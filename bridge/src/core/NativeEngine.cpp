#include "NativeEngine.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>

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
    loaderThread_ = std::thread([this] { loader(); });
}

NativeEngine::~NativeEngine() {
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

bool NativeEngine::setSong(const std::vector<uint8_t>& snapshot, const std::vector<std::pair<int, std::string>>& sources) {
    daw::Snapshot check;
    if (!daw::readSnapshot(snapshot.data(), snapshot.size(), check)) return false;
    std::map<std::string, fs::path> found;
    for (const auto& [id, hash] : sources)
        if (!found.count(hash)) found[hash] = locate_ ? locate_(hash) : fs::path();
    {
        std::lock_guard<std::mutex> l(mutex_);
        bytes_ = snapshot;
        sourceIds_ = sources;
        for (auto& [hash, path] : found)
            if (!files_.count(hash)) paths_[hash] = path;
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
    // Phase 1: plug-in tracks play dry here (no ext audio), and warped clips unwarped (no streams).
    for (auto& t : song->snapshot.tracks) t.link = -1;
    song->snapshot.masterLink = -1;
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

void NativeEngine::loader() {
    std::unique_lock<std::mutex> l(mutex_);
    while (!quit_) {
        // The next file the song uses that isn't decoded or known missing.
        std::string next;
        for (const auto& [id, hash] : sourceIds_)
            if (!files_.count(hash) && !failed_.count(hash)) {
                next = hash;
                break;
            }
        if (next.empty()) {
            wake_.wait(l);
            continue;
        }
        const fs::path file = paths_.count(next) ? paths_[next] : fs::path();
        l.unlock();
        std::string error;
        auto d = file.empty() ? nullptr : decode(file, error);
        l.lock();
        if (d) {
            files_[next] = std::move(d);
            publish();  // the clips with it play from the next block
        } else {
            failed_.insert(next);
            newlyMissing_.push_back(next);
        }
    }
}

void NativeEngine::play(int64_t from) {
    playFrom_.store(from, std::memory_order_relaxed);
    playCmd_.store(1, std::memory_order_release);
    // A file that wasn't there is looked for again (it may have reached the folder since).
    {
        std::lock_guard<std::mutex> l(mutex_);
        for (const auto& hash : failed_) paths_[hash] = locate_ ? locate_(hash) : fs::path();
        failed_.clear();
    }
    wake_.notify_all();
}
void NativeEngine::stop() { playCmd_.store(2, std::memory_order_release); }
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
        switch (playCmd_.exchange(0, std::memory_order_acq_rel)) {
            case 1:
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
        if (want >= B) {
            player_.process(s, transport_, l + done, r + done, B, peaks, master);
            done += B;
        } else {
            player_.process(s, transport_, leftL_, leftR_, B, peaks, master);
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
