#include "Hardware.h"
#include "MidiClock.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <deque>
#include <random>
#include <set>

#include <nlohmann/json.hpp>

namespace bridge {

using json = nlohmann::json;

namespace {

constexpr int kMask = HardwareHub::kRing - 1;
// A live stream starts this far before the play position (daw::BridgeStreams::kPreroll):
// those frames are never sent to the gear.
constexpr int kPreroll = 12000;
// Frames between a block going out and its audio coming back to the chain,
// on top of the round trip, so the next blocks go out while one is away: a
// block (up to maxFrames), two of the interface's cycles that may already be
// read, and a margin. See HardwarePlugin::pipe().
constexpr int kMaxDelay = 12000;  // 250 ms: the longest round trip Delay takes
constexpr int kDryRing = 1 << 16;

const char* const kStopByte = "\xFC";

int64_t steadyMs() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

std::string pairName(const char* io, int pair) {
    return std::string(io) + " " + std::to_string(pair * 2 + 1) + "-" + std::to_string(pair * 2 + 2);
}

}  // namespace

// ---------- The hub ----------

HardwareHub::HardwareHub(std::unique_ptr<AudioDuplex> duplex, std::unique_ptr<HardwareMidi> midi, fs::path dataDir,
                         std::string machineName)
    : duplex_(std::move(duplex)), midi_(std::move(midi)), dataDir_(std::move(dataDir)), machineName_(std::move(machineName)) {
    if (machineName_.empty()) machineName_ = "another computer";
    try {
        const json j = json::parse(readFile(dataDir_ / "hardware.json"));
        machineId_ = j.value("machine", "");
        picked_ = j.value("device", "");
        if (j.contains("roundTrips") && j["roundTrips"].is_object())
            for (const auto& [k, v] : j["roundTrips"].items())
                if (v.is_number_integer() && k.size() < 300) roundTrips_[k] = v.get<int>();
    } catch (...) {
    }
    if (machineId_.size() < 16) {
        std::random_device rd;
        char buf[33];
        for (int i = 0; i < 16; ++i) std::snprintf(buf + 2 * i, 3, "%02x", unsigned(rd() & 0xff));
        machineId_ = buf;
        save();
    }
    if (duplex_) hostPerFrame_ = duplex_->hostRate() / rate();
    keeper_ = std::thread([this] { keeper(); });
    midiThread_ = std::thread([this] { midiWorker(); });
}

HardwareHub::~HardwareHub() {
    {
        std::lock_guard<std::mutex> l(mutex_);
        quit_ = true;
    }
    wake_.notify_all();
    keeper_.join();
    if (duplex_ && running_) duplex_->stop();
    running_ = false;
    {
        std::lock_guard<std::mutex> g(midiMutex_);  // under its lock, so the worker's long idle wait can't miss it
        midiQuit_ = true;
        midiWake_.notify_all();
    }
    midiThread_.join();
}

void HardwareHub::save() {
    writeFile(dataDir_ / "hardware.json", json{{"machine", machineId_}, {"device", picked_}, {"roundTrips", roundTrips_}}.dump(2));
}

HardwareHub::Status HardwareHub::status() {
    Status st;
    if (duplex_) st.devices = duplex_->devices();
    st.midi = midiOutputs();
    std::lock_guard<std::mutex> l(mutex_);
    st.picked = picked_;
    st.open = running_;
    if (running_ && duplex_) st.info = duplex_->info();
    st.error = error_;
    return st;
}

void HardwareHub::pick(const std::string& id) {
    {
        std::lock_guard<std::mutex> l(mutex_);
        // The same interface again is a retry when its last open failed (it was unplugged, and is back).
        if (id == picked_ && (error_.empty() || running_)) return;
        picked_ = id;
        error_.clear();
        reopen_ = true;
        save();
    }
    wake_.notify_all();
}

void HardwareHub::onChanged(std::function<void()> fn) {
    std::lock_guard<std::mutex> l(mutex_);
    changed_ = std::move(fn);
}

void HardwareHub::setRate(int rate) {
    if (rate != 44100 && rate != 48000 && rate != 88200 && rate != 96000) return;
    {
        std::lock_guard<std::mutex> l(mutex_);
        if (rate_.exchange(rate, std::memory_order_relaxed) == rate) return;
        reopen_ = true;  // frames from before mean another rate; a failed open is tried again (the keeper still opens only when wanted)
    }
    wake_.notify_all();
}

void HardwareHub::retain() {
    {
        std::lock_guard<std::mutex> l(mutex_);
        ++holders_;
    }
    wake_.notify_all();
}

void HardwareHub::release() {
    {
        std::lock_guard<std::mutex> l(mutex_);
        if (--holders_ <= 0) {
            holders_ = 0;
            idleSince_ = steadyMs();
        }
    }
    wake_.notify_all();
}

// Opens the interface while plug-ins want it (and 3 s after the last one goes,
// so a chain made again doesn't close and open it), reopens it on another
// pick, and sends Stop to synths whose clock stopped.
void HardwareHub::keeper() {
    std::unique_lock<std::mutex> l(mutex_);
    while (!quit_) {
        wake_.wait_for(l, std::chrono::milliseconds(20));
        if (quit_) break;
        bool told = false;
        const bool want = duplex_ && (holders_ > 0 || (running_ && steadyMs() - idleSince_ < 3000));
        if (running_ && (!want || reopen_)) {
            running_.store(false, std::memory_order_release);
            duplex_->stop();
            {
                std::lock_guard<std::mutex> g(midiMutex_);  // a tick queued by a cycle still in flight is sent now
                midiWake_.notify_all();
            }
            told = true;
        }
        if (want && !running_ && (reopen_ || error_.empty())) {
            reopen_ = false;
            if (!out_) {
                out_ = std::make_unique<std::atomic<float>[]>(size_t(kChannels) * kRing);
                in_ = std::make_unique<std::atomic<float>[]>(size_t(kChannels) * kRing);
            }
            for (size_t i = 0; i < size_t(kChannels) * kRing; ++i) out_[i].store(0, std::memory_order_relaxed);
            std::string err;
            const std::string id = picked_;
            duplex_->setRate(rate());
            hostPerFrame_.store(duplex_->hostRate() / rate(), std::memory_order_relaxed);
            // Its first cycle may come before start() returns.
            generation_.fetch_add(1, std::memory_order_acq_rel);
            running_.store(true, std::memory_order_release);
            {
                std::lock_guard<std::mutex> g(midiMutex_);  // under its lock, so the wake can't fall between its check and its wait
                midiWake_.notify_all();                     // the MIDI thread polls at 2 ms while the interface is open
            }
            if (!duplex_->start(id, [this](const float* const* in, int ins, float* const* out, int outs, int frames,
                                           uint64_t host) { cycle(in, ins, out, outs, frames, host); },
                                err)) {
                running_.store(false, std::memory_order_release);
                error_ = err.empty() ? "The audio interface didn't start." : err;
            } else {
                error_.clear();
                buffer_.store(std::max(16, duplex_->info().buffer), std::memory_order_relaxed);
                tripBuffer_ = 0;  // another interface may have been measured
            }
            told = true;
        }
        // Another interface or buffer size, or the device's own round trip known now: another estimate of the round trip.
        if (running_ && (buffer_.load(std::memory_order_relaxed) != tripBuffer_ || duplex_->roundTripHint() != tripHint_)) tripChanged();
        // Stop for synths whose clock playback has passed (play stopped).
        if (running_) {
            const int64_t t = now();
            for (auto& [port, c] : clocks_)
                if (c.upTo >= 0 && t > c.upTo + rate() / 6) {
                    c.upTo = -1;
                    if (midi_) midi_->send(port, reinterpret_cast<const uint8_t*>(kStopByte), 1, 0);
                }
        }
        if (told && changed_) {
            auto fn = changed_;
            l.unlock();
            fn();
            l.lock();
        }
        if (tellTrip_) {
            tellTrip_ = false;
            l.unlock();
            tellListeners();
            l.lock();
        }
    }
}

// Unmeasured: what the device's own queues say (ALSA), else a cycle out and a cycle in, and a little for the converters.
int HardwareHub::estimate(int buffer) const {
    const int hint = duplex_ && running() ? duplex_->roundTripHint() : 0;
    return hint > 0 ? hint : 2 * std::max(16, buffer) + 96;
}

// A round trip is kept per interface, buffer and rate; 48 kHz keeps the key
// from before rates, so round trips measured then still count.
std::string HardwareHub::tripKey(const std::string& id, int buffer) const {
    const int r = rate();
    return id + "|" + std::to_string(buffer) + (r == kDefaultRate ? "" : "@" + std::to_string(r));
}

void HardwareHub::tripChanged() {
    const AudioDuplex::Info info = duplex_ && running() ? duplex_->info() : AudioDuplex::Info{};
    const int buffer = buffer_.load(std::memory_order_relaxed);
    tripBuffer_ = buffer;
    tripHint_ = duplex_ && running() ? duplex_->roundTripHint() : 0;
    const auto it = roundTrips_.find(tripKey(info.id, buffer));
    const int t = it != roundTrips_.end() ? it->second : estimate(buffer);
    if (trip_.exchange(t, std::memory_order_relaxed) != t) tellTrip_ = true;
}

void HardwareHub::tellListeners() {
    std::vector<std::function<void()>> fns;
    {
        std::lock_guard<std::mutex> l(listenMutex_);
        for (auto& [id, fn] : listeners_) fns.push_back(fn);
    }
    for (auto& fn : fns) fn();
}

int HardwareHub::listen(std::function<void()> fn) {
    std::lock_guard<std::mutex> l(listenMutex_);
    const int id = nextListener_++;
    listeners_[id] = std::move(fn);
    return id;
}

void HardwareHub::unlisten(int id) {
    std::lock_guard<std::mutex> l(listenMutex_);
    listeners_.erase(id);
}

bool HardwareHub::attach(CycleClient* client) {
    for (auto& c : clients_) {
        CycleClient* none = nullptr;
        if (c.compare_exchange_strong(none, client)) return true;
    }
    return false;
}

void HardwareHub::detach(CycleClient* client) {
    for (auto& c : clients_) {
        CycleClient* was = client;
        c.compare_exchange_strong(was, nullptr);
    }
    // A cycle that picked it up before may still be calling it.
    while (inCycle_.load()) std::this_thread::yield();
}

void HardwareHub::cycle(const float* const* in, int ins, float* const* out, int outs, int frames, uint64_t hostTime) {
    if (!running_.load(std::memory_order_acquire)) {
        for (int c = 0; c < outs; ++c) std::memset(out[c], 0, size_t(frames) * sizeof(float));
        return;
    }
    const int64_t io = io_.load(std::memory_order_relaxed);
    if (frames != buffer_.load(std::memory_order_relaxed)) buffer_.store(frames, std::memory_order_relaxed);  // the keeper re-estimates
    for (int c = 0; c < kChannels; ++c) {
        std::atomic<float>* ring = &in_[size_t(c) * kRing];
        const float* src = c < ins ? in[c] : nullptr;
        for (int i = 0; i < frames; ++i) ring[(io + i) & kMask].store(src ? src[i] : 0.0f, std::memory_order_relaxed);
    }
    // Chains with gear in the native engine: they send into this cycle's
    // output and read this cycle's input (Hardware.h, Timing).
    cycleFrames_.store(frames);
    inCycle_.store(1);
    for (auto& c : clients_)
        if (CycleClient* client = c.load()) client->cycle(io, frames);
    inCycle_.store(0);
    for (int c = 0; c < outs; ++c) {
        if (c >= kChannels) {
            std::memset(out[c], 0, size_t(frames) * sizeof(float));
            continue;
        }
        std::atomic<float>* ring = &out_[size_t(c) * kRing];
        for (int i = 0; i < frames; ++i) out[c][i] = ring[(io + i) & kMask].exchange(0.0f, std::memory_order_relaxed);
    }
    anchorSeq_.fetch_add(1, std::memory_order_acq_rel);  // odd: being written
    anchorFrame_.store(io, std::memory_order_relaxed);
    anchorHost_.store(hostTime, std::memory_order_relaxed);
    anchorPerFrame_.store(hostPerFrame_.load(std::memory_order_relaxed), std::memory_order_relaxed);
    anchorSeq_.fetch_add(1, std::memory_order_release);
    io_.store(io + frames, std::memory_order_release);
}

bool HardwareHub::waitUntil(int64_t frame, int ms, int gen) const {
    if (gen < 0) gen = generation();
    const auto end = std::chrono::steady_clock::now() + std::chrono::milliseconds(ms);
    while (now() < frame) {
        if (!running() || generation() != gen || std::chrono::steady_clock::now() > end) return false;
        std::this_thread::sleep_for(std::chrono::microseconds(500));
    }
    return true;
}

void HardwareHub::write(int pair, int64_t at, const float* l, const float* r, int n, const void* who, bool render) {
    if (!running() || pair < 0 || pair >= kPairs || n <= 0) return;
    const int64_t t = now();
    // The claim is held through the stores: a render that takes the pair over waits for this write to
    // finish, so a live writer can't put its samples over the render's after losing the pair.
    std::lock_guard<std::mutex> lk(mutex_);
    Claim& c = claims_[pair];
    if (c.who.load() != who) {
        const bool idle = !c.who.load() || t - c.last.load() > rate() / 2;
        if (!idle && !(render && !c.render)) return;  // another chain plays through it (a render goes first)
        c.who = who;
        c.render = render;
        // A cycle that checked the old claim may still be writing: it ends within a cycle's time, and
        // none that starts later writes (writeCycle sees the new claim).
        for (int i = 0; i < 200 && inCycle_.load(); ++i) std::this_thread::sleep_for(std::chrono::microseconds(100));
    }
    if (c.last.load() < at + n) c.last = at + n;
    // Not into the cycle playing now, or the next: they may be read already.
    const int64_t from = t + 2 * buffer();
    std::atomic<float>* L = &out_[size_t(pair) * 2 * kRing];
    std::atomic<float>* R = L + kRing;
    for (int i = 0; i < n; ++i) {
        const int64_t f = at + i;
        if (f < from || f >= t + kRing - 1) continue;
        L[f & kMask].store(l[i], std::memory_order_relaxed);
        R[f & kMask].store(r[i], std::memory_order_relaxed);
    }
}

void HardwareHub::writeCycle(int pair, int64_t at, const float* l, const float* r, int n, const void* who) {
    if (!running() || pair < 0 || pair >= kPairs || n <= 0) return;
    const int64_t t = now();  // this cycle's first frame: io_ moves on after the clients
    Claim& c = claims_[pair];
    if (c.who.load() != who) {
        // Taking a pair over is rare: never wait for the lock on the I/O thread.
        std::unique_lock<std::mutex> lk(mutex_, std::try_to_lock);
        if (!lk) return;
        const bool idle = !c.who.load() || t - c.last.load() > rate() / 2;
        if (!idle) return;  // another chain (or a render) plays through it
        c.who = who;
        c.render = false;
    }
    for (int64_t last = c.last.load(); last < at + n && !c.last.compare_exchange_weak(last, at + n);) {
    }
    std::atomic<float>* L = &out_[size_t(pair) * 2 * kRing];
    std::atomic<float>* R = L + kRing;
    for (int i = 0; i < n; ++i) {
        const int64_t f = at + i;
        if (f < t || f >= t + kRing - 1) continue;
        L[f & kMask].store(l[i], std::memory_order_relaxed);
        R[f & kMask].store(r[i], std::memory_order_relaxed);
    }
}

bool HardwareHub::sample(int pair, int64_t at, float& l, float& r) const {
    l = r = 0.0f;
    if (!running() || pair < 0 || pair >= kPairs) return false;
    const int64_t t = now();
    // While a cycle runs its clients its input is already in the ring.
    const int64_t upTo = t + (inCycle_.load() ? cycleFrames_.load() : 0);
    if (at >= upTo || at <= t - kRing + 4096) return false;
    const std::atomic<float>* L = &in_[size_t(pair) * 2 * kRing];
    l = L[at & kMask].load(std::memory_order_relaxed);
    r = L[kRing + (at & kMask)].load(std::memory_order_relaxed);
    return true;
}

void HardwareHub::unclaim(const void* who) {
    std::lock_guard<std::mutex> lk(mutex_);
    for (Claim& c : claims_)
        if (c.who.load() == who) {
            c.who = nullptr;
            c.render = false;
            c.last = 0;
        }
}

void HardwareHub::read(int pair, int64_t at, float* l, float* r, int n) const DAW_NONBLOCKING {
    const int64_t t = now();
    if (!running() || pair < 0 || pair >= kPairs) {
        std::fill(l, l + n, 0.0f);
        std::fill(r, r + n, 0.0f);
        return;
    }
    const std::atomic<float>* L = &in_[size_t(pair) * 2 * kRing];
    const std::atomic<float>* R = L + kRing;
    for (int i = 0; i < n; ++i) {
        const int64_t f = at + i;
        const bool ok = f < t && f > t - kRing + 4096;
        l[i] = ok ? L[f & kMask].load(std::memory_order_relaxed) : 0.0f;
        r[i] = ok ? R[f & kMask].load(std::memory_order_relaxed) : 0.0f;
    }
}

void HardwareHub::anchor(int64_t& frame, uint64_t& host, double& perFrame) const {
    for (;;) {
        const uint32_t s = anchorSeq_.load(std::memory_order_acquire);
        if (s & 1) continue;
        frame = anchorFrame_.load(std::memory_order_relaxed);
        host = anchorHost_.load(std::memory_order_relaxed);
        perFrame = anchorPerFrame_.load(std::memory_order_relaxed);
        std::atomic_thread_fence(std::memory_order_acquire);
        if (anchorSeq_.load(std::memory_order_relaxed) == s) return;
    }
}

uint64_t HardwareHub::hostAt(int64_t frame) const {
    int64_t f0;
    uint64_t h0;
    double per;
    anchor(f0, h0, per);
    const double h = double(h0) + double(frame - f0) * per;
    return h > 0 ? uint64_t(h) : 0;
}

int64_t HardwareHub::frameAt(uint64_t host) const {
    int64_t f0;
    uint64_t h0;
    double per;
    anchor(f0, h0, per);
    return f0 + int64_t(std::llround((double(host) - double(h0)) / per));
}

// By the cycle's size the interface runs at now (the Mac's buffer size can
// change without the hub opening it again).
int HardwareHub::roundTrip(bool* measured) {
    const AudioDuplex::Info info = duplex_ && running() ? duplex_->info() : AudioDuplex::Info{};
    const int size = running() ? buffer() : info.buffer;
    std::lock_guard<std::mutex> l(mutex_);
    const auto it = roundTrips_.find(tripKey(info.id, size));
    if (measured) *measured = it != roundTrips_.end();
    return it != roundTrips_.end() ? it->second : estimate(size);
}

bool HardwareHub::setRoundTrip(int frames, int measuredAt) {
    const AudioDuplex::Info info = duplex_ && running() ? duplex_->info() : AudioDuplex::Info{};
    {
        std::lock_guard<std::mutex> l(mutex_);
        if (rate() != measuredAt) return false;  // setRate takes mutex_ too: the rate can't change under the save
        roundTrips_[tripKey(info.id, running() ? buffer() : info.buffer)] = std::clamp(frames, 0, int(int64_t(kMaxDelay) * rate() / 48000));  // 250 ms at any rate
        save();
        tripChanged();
        if (!tellTrip_) return true;
        tellTrip_ = false;
    }
    tellListeners();
    return true;
}

void HardwareHub::midi(const std::string& port, const uint8_t* data, size_t n, uint64_t when) {
    if (!midi_ || port.empty()) return;
    if (tCycleIo == INT64_MIN) return midi_->send(port, data, n, when);
    // On the interface's I/O thread: hand it to the MIDI thread; nothing here can wait.
    if (n == 0 || n > 3 || port.size() >= sizeof(MidiOut::port)) return;
    const uint32_t w = midiW_.load(std::memory_order_relaxed);
    if (w - midiR_.load(std::memory_order_acquire) >= kMidiRing) return;  // far behind: drop, don't wait
    MidiOut& e = midiRing_[w % kMidiRing];
    std::memcpy(e.port, port.c_str(), port.size() + 1);
    std::memcpy(e.data, data, n);
    e.n = uint8_t(n);
    e.when = when;
    midiW_.store(w + 1, std::memory_order_release);
    midiWake_.notify_one();
}

// Sends what the I/O thread queued, with the platform's own (blocking) calls.
void HardwareHub::midiWorker() {
    std::unique_lock<std::mutex> l(midiMutex_);
    while (!midiQuit_) {
        // The ring is filled only from the interface's I/O thread, which exists while the interface is open. The
        // I/O thread's notify takes no lock, so one can be missed: that is what the 2 ms poll is for. With the
        // interface closed nothing is queued, so it waits long (500 wakeups a second at idle before) and is
        // woken when the interface opens (keeper) or by the notify itself.
        const bool open = running_.load(std::memory_order_acquire);
        midiWake_.wait_for(l, std::chrono::milliseconds(open ? 2 : 500), [this, open] {
            return midiQuit_.load() || midiR_.load() != midiW_.load(std::memory_order_acquire) ||
                   running_.load(std::memory_order_acquire) != open;
        });
        while (midiR_.load(std::memory_order_relaxed) != midiW_.load(std::memory_order_acquire)) {
            const uint32_t r = midiR_.load(std::memory_order_relaxed);
            const MidiOut e = midiRing_[r % kMidiRing];
            midiR_.store(r + 1, std::memory_order_release);
            l.unlock();
            if (midi_) midi_->send(e.port, e.data, e.n, e.when);
            l.lock();
        }
    }
}

std::vector<std::string> HardwareHub::midiOutputs() { return midi_ ? midi_->outputs() : std::vector<std::string>{}; }

void HardwareHub::clockRan(const std::string& port, int64_t upTo) {
    if (port.empty()) return;
    bool stopNow = false;
    {
        // Inside the interface's cycle the clock's progress may wait for the next tick.
        std::unique_lock<std::mutex> l(mutex_, std::defer_lock);
        if (tCycleIo == INT64_MIN) l.lock();
        else if (!l.try_lock()) return;
        Clock& c = clocks_[port];
        stopNow = upTo < 0 && c.upTo >= 0;
        c.upTo = upTo;
    }
    if (stopNow) midi(port, reinterpret_cast<const uint8_t*>(kStopByte), 1, 0);
}

bool HardwareHub::ping(int outPair, const std::string& port, int channel, int inPair, int& frames, std::string& error) {
    for (int i = 0; i < 150 && !running(); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(10));
    if (!running()) {
        std::lock_guard<std::mutex> l(mutex_);
        error = error_.empty() ? "The audio interface isn't open." : error_;
        return false;
    }
    // The interface this measurement is for: another one opened meanwhile (a restart) measures nothing of ours.
    const int gen = generation();
    const AudioDuplex::Info info = duplex_->info();
    const bool note = !port.empty();
    if (!note && (outPair < 0 || outPair * 2 + 2 > std::min(info.outs, int(kChannels)))) {
        error = pairName("Out", outPair) + " isn't on " + info.name + ".";
        return false;
    }
    if (inPair < 0 || inPair * 2 + 2 > std::min(info.ins, int(kChannels))) {
        error = pairName("In", inPair) + " isn't on " + info.name + ".";
        return false;
    }
    const int64_t t = now();
    if (!note) {
        std::lock_guard<std::mutex> l(mutex_);
        const Claim& c = claims_[outPair];
        if (c.who.load() && c.last.load() > t - rate() / 2) {
            error = "Stop playback first: " + pairName("Out", outPair) + " is playing.";
            return false;
        }
    }
    const int quiet = rate() / 20;  // 50 ms before the click: how loud the input is without it
    const int64_t x = t + 4 * buffer() + quiet;
    if (note) {
        const uint8_t on[3] = {uint8_t(0x90 | (channel & 15)), 60, 100}, off[3] = {uint8_t(0x80 | (channel & 15)), 60, 0};
        midi(port, on, 3, hostAt(x));
        midi(port, off, 3, hostAt(x + rate() / 10));
    } else {
        std::atomic<float>* L = &out_[size_t(outPair) * 2 * kRing];
        L[x & kMask].store(0.5f, std::memory_order_relaxed);
        L[kRing + (x & kMask)].store(0.5f, std::memory_order_relaxed);
    }
    const int span = kMaxDelay * 2;
    if (!waitUntil(x + span, 3000, gen) || generation() != gen) {
        error = "The audio interface stopped.";
        return false;
    }
    std::vector<float> l(size_t(span + quiet)), r(size_t(span + quiet));
    read(inPair, x - quiet, l.data(), r.data(), span + quiet);
    if (generation() != gen || !running()) {  // it changed while the samples were copied
        error = "The audio interface changed while it measured.";
        return false;
    }
    float noise = 0, peak = 0;
    for (int i = 0; i < quiet; ++i) noise = std::max({noise, std::fabs(l[size_t(i)]), std::fabs(r[size_t(i)])});
    for (int i = quiet; i < span + quiet; ++i) peak = std::max({peak, std::fabs(l[size_t(i)]), std::fabs(r[size_t(i)])});
    if (peak < std::max(0.003f, noise * 4)) {
        error = note ? "The synth didn't sound on " + pairName("In", inPair) +
                           ". Check its MIDI channel, its outputs and the cables."
                     : "Nothing came back on " + pairName("In", inPair) + ". Check the cables and the gear's levels.";
        return false;
    }
    const float threshold = std::max(noise * 3, peak * 0.25f);
    for (int i = quiet; i < span + quiet; ++i)
        if (std::max(std::fabs(l[size_t(i)]), std::fabs(r[size_t(i)])) >= threshold) {
            frames = i - quiet;
            return true;
        }
    error = "Nothing came back.";
    return false;
}

// ---------- The plug-ins ----------

namespace {

class HardwarePlugin final : public Plugin, public HardwareControl {
public:
    int lateBlocks() const override { return late_.load(std::memory_order_relaxed); }
    enum Kind { kInsert, kInstrument };
    HardwarePlugin(std::shared_ptr<HardwareHub> hub, Kind kind, int maxFrames)
        : hub_(std::move(hub)), kind_(kind), maxFrames_(std::max(maxFrames, 1)) {
        pipe_ = pipe();
        for (auto* b : {&sendL_, &sendR_, &wetL_, &wetR_}) b->assign(size_t(std::max(maxFrames, 1)), 0.0f);
        owner_ = hub_->machineId();
        ownerName_ = hub_->machineName();
        for (auto& d : dry_) d.assign(kDryRing, 0.0f);
        sentAt_.assign(kDryRing, INT64_MIN);
        life_ = std::make_shared<Life>();
        life_->p = this;
        // Delay 0 uses the hub's estimate: another interface, buffer size or
        // a Calibrate changes this plug-in's latency.
        listenId_ = hub_->listen([life = life_] {
            std::lock_guard<std::mutex> l(life->m);
            if (life->p && life->p->delay_.load() == 0) {
                if (life->p->onLatencyChanged) life->p->onLatencyChanged();
                if (life->p->onParamChanged) life->p->onParamChanged(life->p->indexOf("delay"));
            }
        });
        hub_->retain();
    }
    ~HardwarePlugin() override {
        hub_->unlisten(listenId_);
        {
            std::lock_guard<std::mutex> l(life_->m);
            life_->p = nullptr;
        }
        if (clockOn_) hub_->clockRan(port(), -1);
        hub_->unclaim(this);
        hub_->release();
    }

    // ---- Plugin ----
    // Inside the interface's cycle (native engine) just the round trip, else
    // the round trip and the pipe (Hardware.h, Timing).
    int latency() override { return here_ ? trip() + (cycled_.load() ? 0 : pipe_.load()) : 0; }
    double tailSeconds() override { return 0; }
    void reset() override {}
    bool maySleep() const override { return false; }
    // Inside the cycle the chain's output is back a cycle after it went out:
    // play waits for two more and a margin for the native engine's link.
    int lead() override {
        if (!here_) return 0;
        return cycled_.load() ? 2 * hub_->buffer() + 1024 : 2 * 1024 + 2 * hub_->buffer() + 1024;
    }
    std::shared_ptr<Cycler> cycler() override { return hub_; }
    void setCycled(bool on) override {
        if (cycled_.exchange(on) != on && onLatencyChanged) onLatencyChanged();
    }

    bool paces() const override { return true; }
    void pace(int epoch, int32_t pos, int frames, bool live) override {
        paced_ = true;
        if (!here_ || !hub_->running()) {
            anchored_ = false;
            if (epoch != epoch_ || pos != next_) start_ = pos;
            epoch_ = epoch, next_ = pos + frames, pos_ = pos;
            return;
        }
        if (cycled_.load()) {
            // The chain runs this block inside the interface's cycle (or, for a
            // live stream's pre-roll, on its own thread): nothing to wait for.
            if (epoch != epoch_ || pos != next_) {
                epoch_ = epoch;
                live_ = live;
                start_ = pos;
                if (tCycleIo == INT64_MIN) {  // an epoch starts on the chain's thread, never inside a cycle
                    for (auto& d : dry_) std::fill(d.begin(), d.end(), 0.0f);
                    std::fill(sentAt_.begin(), sentAt_.end(), INT64_MIN);
                    if (clockOn_) hub_->clockRan(port(), -1);  // a jump: the synth stops, and starts again in step
                }
                clockOn_ = false;
                sched_.reset();
            }
            epoch_ = epoch, next_ = pos + frames, pos_ = pos;
            return;
        }
        const int gen = hub_->generation();
        if (epoch != epoch_ || pos != next_ || gen != gen_ || !anchored_) {
            gen_ = gen;
            epoch_ = epoch;
            live_ = live;
            start_ = pos;
            // What is due to be heard first goes out a few cycles from now.
            const int64_t first = live ? int64_t(pos) + kPreroll : pos;
            anchor_ = hub_->now() + 4 * hub_->buffer() + 512 - first;
            anchored_ = true;
            for (auto& d : dry_) std::fill(d.begin(), d.end(), 0.0f);
            // Another interface buffer: the pipe follows, and the chain lines up again.
            if (const int pp = pipe(); pp != pipe_.load()) {
                pipe_ = pp;
                if (onLatencyChanged) onLatencyChanged();
            }
            if (clockOn_) hub_->clockRan(port(), -1);  // a jump: the synth stops, and starts again in step
            clockOn_ = false;
            sched_.reset();
        }
        else if (live && pos >= start_ + kPreroll && anchor_ + pos < hub_->now() + 2 * hub_->buffer()) {
            // Live, the page's stream follows its playback, which starts once
            // the cue is back or a hiccup holds it: a block that comes after
            // its moment to go out goes on from now instead of into the past
            // (gear silent, a synth's clock skipped). Read back a block after
            // it goes out, so the gear's audio is there to read. The pre-roll
            // never goes to the gear, so it never counts as late.
            anchor_ = hub_->now() + std::max(4 * hub_->buffer() + 512, pipe() - frames) - pos;
            if (clockOn_) hub_->clockRan(port(), -1);  // the synth starts again in step
            clockOn_ = false;
            sched_.reset();
        }
        else if (!live && anchor_ + pos < hub_->now()) {
            // A render's block after its moment to go out (Leo 2026-11-28, pick 13): the print has a gap here.
            // Counted, so the page prints it again; from now on, as live does, so the rest isn't all late too.
            late_.fetch_add(1, std::memory_order_relaxed);
            anchor_ = hub_->now() + 4 * hub_->buffer() + 512 - pos;
        }
        epoch_ = epoch, next_ = pos + frames, pos_ = pos;
        // Wait until what this block hands on has come back from the gear.
        const int64_t need = anchor_ + int64_t(pos) - latency() + frames + trip();
        if (need > hub_->now() && !hub_->waitUntil(need, 3000)) anchored_ = false;
    }

    bool process(float* left, float* right, int frames, const BlockTime& time) override {
        if (!here_) return true;  // the gear is on another Mac: the track plays through untouched
        if (cycled_.load(std::memory_order_relaxed)) return processInCycle(left, right, frames, time);
        const int32_t pos = pos_;
        const bool paced = paced_;
        paced_ = false;
        const int d = latency(), r = trip();  // the same round trip the latency, the wait and this read use
        for (int i = 0; i < frames; ++i) {
            const size_t at = size_t(pos + i) & (kDryRing - 1);
            dry_[0][at] = left[i];
            dry_[1][at] = right[i];
        }
        const bool on = paced && anchored_ && hub_->running() && frames <= int(wetL_.size());
        // A live stream starts kPreroll before the play position: that part only fills the dry history and
        // never goes to the gear, not its audio and not its clock (pace() anchored the first audible frame).
        const int32_t audible = live_ ? start_ + kPreroll : start_;
        const int skip = int(std::clamp<int64_t>(int64_t(audible) - pos, 0, frames));
        if (on && kind_ == kInsert && skip < frames) {
            const float g = gain(send_.load());
            for (int i = skip; i < frames; ++i) sendL_[size_t(i)] = left[i] * g, sendR_[size_t(i)] = right[i] * g;
            hub_->write(out_.load(), anchor_ + pos + skip, sendL_.data() + skip, sendR_.data() + skip, frames - skip, this, !live_);
        }
        if (on && kind_ == kInstrument && skip < frames) {
            BlockTime later = time;
            later.sample += skip;
            clock(pos + skip, frames - skip, later);
        }
        if (on) hub_->read(in_.load(), anchor_ + pos - d + r, wetL_.data(), wetR_.data(), frames);
        const float rg = gain(ret_.load()) * (invert_ ? -1.0f : 1.0f);
        const float mix = kind_ == kInsert ? mix_.load() : 1.0f;
        const float dryMix = kind_ == kInsert ? 1.0f - mix : 1.0f;
        for (int i = 0; i < frames; ++i) {
            const int32_t q = pos + i - d;
            const bool ok = q >= start_;
            const size_t at = size_t(q) & (kDryRing - 1);
            const float dl = ok ? dry_[0][at] : 0.0f, dr = ok ? dry_[1][at] : 0.0f;
            const bool wet = ok && on && q >= audible;  // what wasn't sent has nothing coming back
            const float wl = wet ? wetL_[size_t(i)] * rg : 0.0f, wr = wet ? wetR_[size_t(i)] * rg : 0.0f;
            left[i] = dl * dryMix + wl * mix;
            right[i] = dr * dryMix + wr * mix;
        }
        return true;
    }

    std::vector<ParamInfo> params() override {
        std::vector<ParamInfo> out;
        const auto ids = this->ids();
        for (size_t i = 0; i < ids.size(); ++i) {
            ParamInfo p;
            p.index = int(i);
            p.id = ids[i];
            p.name = nameOf(ids[i]);
            p.unit = ids[i] == "send" || ids[i] == "return" ? "dB" : ids[i] == "mix" ? "%" : "";
            p.steps = stepsOf(ids[i]);
            p.def = defOf(ids[i]);
            paramValue(int(i), p.value, p.text);
            out.push_back(p);
        }
        return out;
    }
    void setParam(int index, float v) override {
        const auto ids = this->ids();
        if (index < 0 || index >= int(ids.size())) return;
        const std::string& id = ids[size_t(index)];
        v = std::clamp(v, 0.0f, 1.0f);
        const auto step = [&](int n) { return int(std::lround(v * float(n - 1))); };
        if (id == "out") out_ = step(HardwareHub::kPairs);
        else if (id == "in") in_ = step(HardwareHub::kPairs);
        else if (id == "send") send_ = v * 48.0f - 24.0f;
        else if (id == "return") ret_ = v * 48.0f - 24.0f;
        else if (id == "mix") mix_ = v;
        else if (id == "invert") invert_ = v >= 0.5f;
        else if (id == "clock") clock_ = v >= 0.5f;
        else if (id == "channel") channel_ = step(16);
        else if (id == "delay") setDelay(int(std::lround(v * kMaxDelay * hub_->rate() / 48000.0)));  // the value is a time: frames at 48 kHz
        else return;  // where it is and the MIDI port aren't set as parameters
        if (onParamChanged) onParamChanged(index);
    }
    bool paramValue(int index, float& v, std::string& text) override {
        const auto ids = this->ids();
        if (index < 0 || index >= int(ids.size())) return false;
        const std::string& id = ids[size_t(index)];
        char buf[96];
        const auto db = [&](float x) {
            v = (x + 24.0f) / 48.0f;
            std::snprintf(buf, sizeof buf, "%s%.1f", x > 0.05f ? "+" : "", x);
            text = buf;
        };
        if (id == "out" || id == "in") {
            const int p = (id == "out" ? out_ : in_).load();
            v = float(p) / float(HardwareHub::kPairs - 1);
            text = pairName(id == "out" ? "Out" : "In", p);
        } else if (id == "send") db(send_);
        else if (id == "return") db(ret_);
        else if (id == "mix") {
            v = mix_;
            text = std::to_string(int(std::lround(mix_ * 100)));
        } else if (id == "invert" || id == "clock") {
            const bool b = id == "invert" ? invert_.load() : clock_.load();
            v = b ? 1.0f : 0.0f;
            text = b ? "On" : "Off";
        } else if (id == "channel") {
            v = float(channel_) / 15.0f;
            text = "Ch " + std::to_string(channel_ + 1);
        } else if (id == "delay") {
            const int dl = delay_;
            v = std::min(1.0f, float(dl * 48000.0 / hub_->rate() / kMaxDelay));
            // 0: not pinged or typed, so the round trip is estimated (Hardware.h, Timing).
            const int t = dl > 0 ? dl : hub_->trip();
            std::snprintf(buf, sizeof buf, "%d samples (%.1f ms)%s", t, t * 1000.0 / hub_->rate(), dl > 0 ? "" : ", estimated");
            text = buf;
        } else if (id == "mac") {
            std::lock_guard<std::mutex> l(textMutex_);
            v = here_ ? 1.0f : 0.0f;
            text = ownerName_;
        } else if (id == "port") {
            v = 0;
            text = port();
            if (text.empty()) text = "None";
        } else {
            return false;
        }
        return true;
    }
    std::vector<uint8_t> state() override {
        json j;
        {
            std::lock_guard<std::mutex> l(textMutex_);
            j = {{"v", 1}, {"mac", owner_}, {"macName", ownerName_}, {"port", port_}};
        }
        j["out"] = out_.load();
        j["in"] = in_.load();
        j["send"] = send_.load();
        j["return"] = ret_.load();
        j["mix"] = mix_.load();
        j["invert"] = invert_.load();
        j["delay"] = delay_.load();
        j["delayRate"] = hub_->rate();  // the delay is in frames at this rate
        j["channel"] = channel_.load();
        j["clock"] = clock_.load();
        const std::string s = j.dump();
        return {s.begin(), s.end()};
    }
    bool setState(const std::vector<uint8_t>& data) override {
        json j;
        try {
            j = json::parse(std::string(data.begin(), data.end()));
        } catch (...) {
            return false;
        }
        // Everything is read and checked first, then applied: a field of the wrong type refuses the whole
        // state and leaves the settings as they were.
        int out, in, channel, delay;
        float send, ret, mix;
        bool invert, clock;
        std::string mac, port, macName;
        try {
            if (!j.is_object() || j.value("v", 0) != 1) return false;
            out = std::clamp(j.value("out", 1), 0, HardwareHub::kPairs - 1);
            in = std::clamp(j.value("in", 1), 0, HardwareHub::kPairs - 1);
            send = std::clamp(j.value("send", 0.0f), -24.0f, 24.0f);
            ret = std::clamp(j.value("return", 0.0f), -24.0f, 24.0f);
            mix = std::clamp(j.value("mix", 1.0f), 0.0f, 1.0f);
            invert = j.value("invert", false);
            channel = std::clamp(j.value("channel", 0), 0, 15);
            clock = j.value("clock", true);
            // Frames at the rate it was saved at (older states: 48 kHz), so the same time at this rate.
            const double savedRate = std::clamp(j.value("delayRate", 48000.0), 8000.0, 384000.0);
            const int saved = std::max(0, j.value("delay", 0));  // 0 is "estimated", so a set delay stays at least 1
            delay = saved ? std::clamp(int(std::lround(saved * hub_->rate() / savedRate)), 1, kMaxDelay) : 0;
            mac = j.value("mac", "");
            port = j.value("port", "");
            macName = mac.empty() ? std::string() : j.value("macName", "another computer");
        } catch (...) {
            return false;
        }
        out_ = out;
        in_ = in;
        send_ = send;
        ret_ = ret;
        mix_ = mix;
        invert_ = invert;
        channel_ = channel;
        clock_ = clock;
        delay_ = delay;
        ++delayRev_;
        {
            std::lock_guard<std::mutex> l(textMutex_);
            port_ = port;
            if (!mac.empty()) {
                owner_ = mac;
                ownerName_ = macName;
            }
        }
        here_ = mac.empty() || mac == hub_->machineId();
        return true;
    }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}

    // ---- HardwareControl ----
    bool here() const override { return here_; }
    void useHere() override {
        {
            std::lock_guard<std::mutex> l(textMutex_);
            owner_ = hub_->machineId();
            ownerName_ = hub_->machineName();
        }
        if (here_.exchange(true)) return;
        if (onLatencyChanged) onLatencyChanged();
        if (onParamChanged) onParamChanged(indexOf("mac"));
    }
    bool instrument() const override { return kind_ == kInstrument; }
    void setPort(const std::string& port) override {
        const std::string old = this->port();
        if (old == port) return;
        if (clockOn_) hub_->clockRan(old, -1);
        {
            std::lock_guard<std::mutex> l(textMutex_);
            port_ = port;
        }
        if (onParamChanged) onParamChanged(indexOf("port"));
    }
    void ping(std::function<void(bool, int, std::string)> done) override {
        if (!here_) return done(false, 0, "The gear is on " + ownerName() + ". Use it on this " + std::string(kMachine) + " first.");
        std::thread([life = life_, hub = hub_, insert = kind_ == kInsert, outPair = out_.load(), inPair = in_.load(),
                     port = port(), ch = channel_.load(), rev = delayRev_.load(), done = std::move(done)] {
            if (!insert && port.empty()) return done(false, 0, "Pick the synth's MIDI port first.");
            int frames = 0;
            std::string error;
            const bool ok = hub->ping(insert ? outPair : -1, insert ? "" : port, ch, inPair, frames, error);
            if (ok) {
                // Only for the route and the Delay it was asked for: the person may have picked other
                // pairs or typed a Delay while it ran, and this measurement is of something else.
                bool applied = false;
                {
                    std::lock_guard<std::mutex> l(life->m);
                    HardwarePlugin* p = life->p;
                    if (p && p->out_.load() == outPair && p->in_.load() == inPair && p->channel_.load() == ch &&
                        p->port() == port && p->delayRev_.load() == rev) {
                        p->setDelay(std::min(frames, kMaxDelay), true);
                        applied = true;
                    }
                }
                if (!applied) return done(false, frames, "The route changed while Ping ran, so its result was not used. Ping again.");
            }
            done(ok, frames, error);
        }).detach();
    }

private:
    std::atomic<int> late_{0};  // a render's blocks after their moment (lateBlocks)
    struct Life {
        std::mutex m;
        HardwarePlugin* p = nullptr;
    };
    static float gain(float db) { return std::pow(10.0f, db / 20.0f); }
    // The round trip: Delay, or the hub's estimate while it's 0 (not pinged or typed).
    int trip() const {
        const int d = delay_.load(std::memory_order_relaxed);
        return d > 0 ? d : hub_->trip();
    }

    // A block inside the interface's cycle (tCycleIo: where it goes out), or a
    // pre-roll block on the chain's thread (nothing goes to the gear). Output
    // frame i is position pos + i - latency: its dry part from the dry ring,
    // its wet part read R frames after that position went out.
    bool processInCycle(float* left, float* right, int frames, const BlockTime& time) {
        const int32_t pos = pos_;
        paced_ = false;
        const int r = trip(), d = latency();
        const int64_t io = tCycleIo;
        const bool air = io != INT64_MIN && hub_->running() && frames <= int(sendL_.size());
        for (int i = 0; i < frames; ++i) {
            const size_t at = size_t(pos + i) & (kDryRing - 1);
            dry_[0][at] = left[i];
            dry_[1][at] = right[i];
            sentAt_[at] = air ? io + i : INT64_MIN;
        }
        if (air && kind_ == kInsert) {
            const float g = gain(send_.load());
            for (int i = 0; i < frames; ++i) sendL_[size_t(i)] = left[i] * g, sendR_[size_t(i)] = right[i] * g;
            hub_->writeCycle(out_.load(), io, sendL_.data(), sendR_.data(), frames, this);
        }
        if (air && kind_ == kInstrument) {
            anchor_ = io - pos;
            clock(pos, frames, time);
        }
        const float rg = gain(ret_.load()) * (invert_ ? -1.0f : 1.0f);
        const float mix = kind_ == kInsert ? mix_.load() : 1.0f;
        const float dryMix = kind_ == kInsert ? 1.0f - mix : 1.0f;
        const int inPair = in_.load();
        for (int i = 0; i < frames; ++i) {
            const int32_t q = pos + i - d;
            const bool ok = q >= start_;
            const size_t at = size_t(q) & (kDryRing - 1);
            float wl = 0.0f, wr = 0.0f;
            if (ok && sentAt_[at] != INT64_MIN && hub_->sample(inPair, sentAt_[at] + r, wl, wr)) wl *= rg, wr *= rg;
            else wl = wr = 0.0f;
            left[i] = (ok ? dry_[0][at] : 0.0f) * dryMix + wl * mix;
            right[i] = (ok ? dry_[1][at] : 0.0f) * dryMix + wr * mix;
        }
        return true;
    }
    int pipe() const { return maxFrames_ + 2 * std::max(256, hub_->buffer()) + 512; }
    std::vector<std::string> ids() const {
        if (kind_ == kInsert) return {"out", "in", "send", "return", "mix", "invert", "delay", "mac"};
        return {"port", "channel", "in", "return", "clock", "invert", "delay", "mac"};
    }
    int indexOf(const std::string& id) const {
        const auto v = ids();
        return int(std::find(v.begin(), v.end(), id) - v.begin());
    }
    static std::string nameOf(const std::string& id) {
        if (id == "out") return "Output";
        if (id == "in") return "Input";
        if (id == "send") return "Send";
        if (id == "return") return "Return";
        if (id == "mix") return "Mix";
        if (id == "invert") return "Invert";
        if (id == "delay") return "Delay";
        if (id == "mac") return "Mac";
        if (id == "port") return "MIDI Port";
        if (id == "channel") return "Channel";
        if (id == "clock") return "Clock";
        return id;
    }
    static int stepsOf(const std::string& id) {
        if (id == "out" || id == "in") return HardwareHub::kPairs;
        if (id == "invert" || id == "clock") return 2;
        if (id == "channel") return 16;
        if (id == "delay") return kMaxDelay + 1;
        return 0;
    }
    static float defOf(const std::string& id) {
        if (id == "send" || id == "return") return 0.5f;
        if (id == "mix" || id == "clock") return 1.0f;
        if (id == "out" || id == "in") return 1.0f / float(HardwareHub::kPairs - 1);
        return 0.0f;
    }
    std::string port() const {
        std::lock_guard<std::mutex> l(textMutex_);
        return port_;
    }
    // The port name on the I/O thread: never waits for the lock (the last name read stands while it's busy).
    std::string portInCycle() {
        std::unique_lock<std::mutex> l(textMutex_, std::try_to_lock);
        if (l) cyclePort_ = port_;
        return cyclePort_;
    }
    std::string ownerName() const {
        std::lock_guard<std::mutex> l(textMutex_);
        return ownerName_;
    }
    void setDelay(int frames, bool tell = false) {
        frames = std::clamp(frames, 0, kMaxDelay);
        ++delayRev_;
        if (delay_.exchange(frames) == frames) return;
        if (onLatencyChanged) onLatencyChanged();
        if (tell && onParamChanged) onParamChanged(indexOf("delay"));
    }

    // MIDI Clock for the block [pos, pos + frames): 24 a beat on the song's
    // tempo map (MidiClock.h), each sent for the moment its place goes out (as
    // the audio of an insert would), so the synth's sound comes back where its
    // beat is. It starts on a sixteenth: Song Position, Continue, then the clock.
    void clock(int32_t pos, int frames, const BlockTime& t) {
        const std::string p = tCycleIo != INT64_MIN ? portInCycle() : port();
        if (!clock_ || p.empty() || !t.playing || t.bpm <= 0) {
            if (clockOn_) hub_->clockRan(p, -1);
            clockOn_ = false;
            sched_.reset();
            return;
        }
        if (clockOn_ && !sched_.follows(t, hub_->rate())) {  // a loop or a jump: the synth stops, and starts again in step
            hub_->clockRan(p, -1);
            clockOn_ = false;
        }
        // Inside the interface's cycle the clock can go out with this cycle.
        const int64_t soonest = tCycleIo != INT64_MIN ? tCycleIo : hub_->now() + 2 * hub_->buffer();
        int64_t ran = -1;
        sched_.run(t, frames, hub_->rate(), [&](int64_t k, int off) {
            const int64_t f = anchor_ + pos + off;
            if (f < soonest) return;
            const uint64_t when = hub_->hostAt(f);
            if (!clockOn_) {
                if (k % 6) return;
                const int spp = MidiClockSchedule::songPosition(k);
                const uint8_t start[5] = {0xF2, uint8_t(spp & 0x7f), uint8_t((spp >> 7) & 0x7f), 0xFB, 0xF8};
                hub_->midi(p, start, 3, when);
                hub_->midi(p, start + 3, 1, when);
                hub_->midi(p, start + 4, 1, when);
                clockOn_ = true;
            } else {
                const uint8_t tick = 0xF8;
                hub_->midi(p, &tick, 1, when);
            }
            ran = f;
        });
        if (ran >= 0) hub_->clockRan(p, ran);
    }

    std::shared_ptr<HardwareHub> hub_;
    const Kind kind_;
    const int maxFrames_;
    std::atomic<int> pipe_{0};
    std::shared_ptr<Life> life_;
    int listenId_ = 0;
    std::atomic<bool> cycled_{false};

    // Settings (any thread).
    std::atomic<int> out_{1}, in_{1};  // pairs: Out 3-4, In 3-4
    std::atomic<float> send_{0}, ret_{0}, mix_{1};
    std::atomic<bool> invert_{false}, clock_{true};
    std::atomic<int> channel_{0};
    std::atomic<int> delay_{0};
    std::atomic<int> delayRev_{0};  // counts every change of Delay: a Ping result is for the Delay it started with
    std::atomic<bool> here_{true};
    mutable std::mutex textMutex_;
    std::string owner_, ownerName_, port_;
    std::string cyclePort_;  // the I/O thread's copy of port_

    // Chain thread.
    int epoch_ = -1, gen_ = -1;
    int32_t next_ = 0, pos_ = 0, start_ = 0;
    bool paced_ = false, anchored_ = false, live_ = true;
    int64_t anchor_ = 0;
    bool clockOn_ = false;
    MidiClockSchedule sched_;
    std::vector<float> dry_[2];
    std::vector<int64_t> sentAt_;  // in cycles: the io frame each position went out at, INT64_MIN if it didn't
    std::vector<float> sendL_, sendR_, wetL_, wetR_;
};

class HardwareHost final : public Host {
public:
    explicit HardwareHost(std::shared_ptr<HardwareHub> hub) : hub_(std::move(hub)) {}
    std::string format() const override { return "Hardware"; }
    std::vector<PluginDesc> list(const std::atomic<bool>&) override {
        return {{"Hardware:Insert", "Hardware", "Hardware Insert", "Togeda", "1.0", "Hardware", "Hardware"},
                {"Hardware:Instrument", "Hardware", "Hardware Instrument", "Togeda", "1.0", "Hardware", "Hardware"}};
    }
    void create(const std::string& id, double rate, int maxFrames, std::function<void(std::unique_ptr<Plugin>, std::string)> done) override {
        if (rate != 44100 && rate != 48000 && rate != 88200 && rate != 96000)
            return done(nullptr, "outboard gear runs at 44.1, 48, 88.2 or 96 kHz");
        // The engine owns the interface's rate (Bridge nativeOn sets it); a chain at another rate would play the gear at
        // the wrong speed, so it is refused rather than allowed to move the interface under the engine.
        if (int(rate) != hub_->rate()) return done(nullptr, "outboard gear runs at the engine's rate");
        if (id == "Hardware:Insert") return done(std::make_unique<HardwarePlugin>(hub_, HardwarePlugin::kInsert, maxFrames), {});
        if (id == "Hardware:Instrument") return done(std::make_unique<HardwarePlugin>(hub_, HardwarePlugin::kInstrument, maxFrames), {});
        done(nullptr, "no such hardware device");
    }

private:
    std::shared_ptr<HardwareHub> hub_;
};

// ---------- MIDI to the gear over the platform's ports ----------

class PortsMidi final : public HardwareMidi {
public:
    explicit PortsMidi(std::unique_ptr<MidiPorts> ports) : ports_(std::move(ports)) {
        if (ports_) ports_->start({});
    }
    std::vector<std::string> outputs() override { return ports_ ? ports_->outputs() : std::vector<std::string>{}; }
    void send(const std::string& port, const uint8_t* data, size_t n, uint64_t when) override {
        if (!ports_) return;
        {
            std::lock_guard<std::mutex> l(mutex_);
            if (!open_.count(port)) {
                std::string error;
                if (!ports_->open(false, port, error)) return;
                open_.insert(port);
            }
        }
        ports_->sendAt(port, data, n, when);
    }

private:
    std::unique_ptr<MidiPorts> ports_;
    std::mutex mutex_;
    std::set<std::string> open_;
};

// ---------- Loop gear for tests ----------

class LoopDuplex final : public AudioDuplex, public HardwareMidi {
public:
    explicit LoopDuplex(int delay) : delay_(std::max(delay, kBuffer)) {
        for (auto& h : history_) h.assign(HardwareHub::kRing, 0.0f);
    }
    ~LoopDuplex() override { stop(); }
    std::vector<Device> devices() override { return {{"loop", "Togeda Test Interface", kChannels, kChannels}}; }
    bool start(const std::string& id, Cycle cycle, std::string& error) override {
        if (!id.empty() && id != "loop") {
            error = "That interface isn't connected.";
            return false;
        }
        stop();
        run_ = true;
        thread_ = std::thread([this, cycle = std::move(cycle)] {
            std::vector<float> in(size_t(kChannels) * kBuffer), out(size_t(kChannels) * kBuffer);
            const float* inp[kChannels];
            float* outp[kChannels];
            for (int c = 0; c < kChannels; ++c) {
                inp[c] = &in[size_t(c) * kBuffer];
                outp[c] = &out[size_t(c) * kBuffer];
            }
            const auto period = std::chrono::nanoseconds(int64_t(1e9 * kBuffer / rate()));
            auto next = std::chrono::steady_clock::now();
            while (run_) {
                const int64_t t = frame_;
                constexpr int kMask2 = HardwareHub::kRing - 1;
                for (int c = 0; c < kChannels; ++c)
                    for (int i = 0; i < kBuffer; ++i) in[size_t(c) * kBuffer + size_t(i)] = 0.5f * history_[c][size_t((t + i - delay_) & kMask2)];
                {
                    std::lock_guard<std::mutex> l(mutex_);
                    for (auto it = clicks_.begin(); it != clicks_.end();) {
                        if (*it < t) it = clicks_.erase(it);
                        else if (*it < t + kBuffer) {
                            in[size_t(6) * kBuffer + size_t(*it - t)] += 0.5f;
                            in[size_t(7) * kBuffer + size_t(*it - t)] += 0.5f;
                            it = clicks_.erase(it);
                        } else ++it;
                    }
                }
                cycle(inp, kChannels, outp, kChannels, kBuffer, hostOf(t));
                for (int c = 0; c < kChannels; ++c)
                    for (int i = 0; i < kBuffer; ++i) history_[c][size_t((t + i) & kMask2)] = out[size_t(c) * kBuffer + size_t(i)];
                frame_ = t + kBuffer;
                next += period;
                std::this_thread::sleep_until(next);
            }
        });
        return true;
    }
    void stop() override {
        run_ = false;
        if (thread_.joinable()) thread_.join();
    }
    Info info() const override { return {"loop", "Togeda Test Interface", kChannels, kChannels, kBuffer}; }
    double hostRate() const override { return 1e9; }

    // ---- The test synth ----
    std::vector<std::string> outputs() override { return {"Togeda Test Synth"}; }
    void send(const std::string& port, const uint8_t* d, size_t n, uint64_t when) override {
        if (port != "Togeda Test Synth" || !n) return;
        const int64_t f = when ? int64_t(std::llround(double(when) * rate() / 1e9)) : frame_.load();
        const int64_t sound = f + delay_ + 300;
        std::lock_guard<std::mutex> l(mutex_);
        switch (d[0]) {
            case 0xF2:
                if (n >= 3) count_ = (int64_t(d[1]) | int64_t(d[2]) << 7) * 6;
                break;
            case 0xFA: count_ = 0, follow_ = true; break;
            case 0xFB: follow_ = true; break;
            case 0xFC: follow_ = false; break;
            case 0xF8:
                if (follow_ && count_++ % 24 == 0) clicks_.push_back(sound);
                break;
            default:
                if ((d[0] & 0xF0) == 0x90 && n >= 3 && d[2] > 0) clicks_.push_back(sound);
        }
    }

private:
    static constexpr int kChannels = 8, kBuffer = 256;
    uint64_t hostOf(int64_t frame) const { return uint64_t(double(frame) * 1e9 / rate()); }
    const int delay_;
    std::vector<float> history_[kChannels];
    std::atomic<int64_t> frame_{HardwareHub::kDefaultRate};  // host time 0 stays "now" for MIDI
    std::atomic<bool> run_{false};
    std::thread thread_;
    std::mutex mutex_;
    std::deque<int64_t> clicks_;
    int64_t count_ = 0;
    bool follow_ = false;
};

// The loop's MIDI is the duplex itself, which lives in the hub: a forwarder.
class LoopMidi final : public HardwareMidi {
public:
    explicit LoopMidi(LoopDuplex* d) : d_(d) {}
    std::vector<std::string> outputs() override { return d_->outputs(); }
    void send(const std::string& port, const uint8_t* data, size_t n, uint64_t when) override { d_->send(port, data, n, when); }

private:
    LoopDuplex* d_;
};

}  // namespace

std::unique_ptr<HardwareMidi> makeHardwareMidi(std::unique_ptr<MidiPorts> ports) {
    return std::make_unique<PortsMidi>(std::move(ports));
}

LoopGear makeLoopGear(int delay) {
    auto d = std::make_unique<LoopDuplex>(delay);
    auto m = std::make_unique<LoopMidi>(d.get());
    return {std::move(d), std::move(m)};
}

std::unique_ptr<Host> makeHardwareHost(std::shared_ptr<HardwareHub> hub) { return std::make_unique<HardwareHost>(std::move(hub)); }

#if !defined(__APPLE__) && !defined(__linux__)  // HardwareMac.cpp, HardwareAlsa.cpp
std::unique_ptr<AudioDuplex> makeSystemDuplex() { return nullptr; }
std::unique_ptr<AudioDuplex> makeSystemMic() { return nullptr; }
#endif

}  // namespace bridge
