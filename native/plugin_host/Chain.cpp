#include "Chain.h"

#include "daw/sanitize.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdio>
#include <cstring>

#include "Realtime.h"
#include "ShmWait.h"
#include "Util.h"

namespace bridge {

namespace {
constexpr double kBypassFadeSeconds = 0.01;  // on/off crossfade, short enough to feel instant
constexpr float kSilence = 1e-6f;            // -120 dBFS: below this a block counts as silent

// Adds to a time counter another thread may reset at the same moment (takeStats): one atomic step,
// so a reset is never undone by an add that read the old total.
void addMs(std::atomic<double>& total, double ms) {
    double t = total.load(std::memory_order_relaxed);
    while (!total.compare_exchange_weak(t, t + ms, std::memory_order_relaxed)) {
    }
}

float peak(const float* a, const float* b, int n) {
    float p = 0;
    for (int i = 0; i < n; ++i) p = std::max(p, std::max(std::fabs(a[i]), std::fabs(b[i])));
    return p;
}

}  // namespace

std::atomic<bool> Chain::sleepSilent{true};

Slot::~Slot() {
    if (plugin) plugin->closeEditor();
}

namespace {
// The page sends at most 300 ms ahead of what it plays (plus the chain's
// latency), so a block that waited longer than this in the queue comes back
// too late to be heard. When the plug-ins fall behind real time (the computer
// is overloaded), such blocks are dropped instead of processed, so the chain
// catches up once the load eases rather than staying seconds behind.
constexpr double kStaleMs = 1000;
// A live stream starts this far before the play position (daw::BridgeStreams::kPreroll):
// a chain that cycles processes it on its own thread, without the gear.
constexpr int kPreroll = 12000;
// On the interface's I/O thread while a chain processes inside its cycle:
// what it sends out goes to the chain's out records.
thread_local bool tInChainCycle = false;
}  // namespace

Chain::Chain(int stream, double rate, Sender send, bool live)
    : stream_(stream), rate_(rate), send_(std::move(send)), live_(live) {
    thread_ = std::thread([this] { run(); });
}

Chain::~Chain() {
    quit_.store(true, std::memory_order_seq_cst);
    bell_.fetch_add(1, std::memory_order_seq_cst);
    shm::wakeHere(&bell_);
    thread_.join();  // detaches from the interface first
}

void Chain::setSlots(SlotList slots) {
    // Made here, not by the first block: that may run inside an I/O cycle.
    for (auto& s : slots)
        for (auto& d : s->dry)
            if (d.size() < size_t(kMaxFrames)) d.assign(size_t(kMaxFrames), 0.0f);
    SlotList old, names;
    {
        // The list and its delays and total latency appear together: a block must never meet a new
        // slot whose delay line is still the wrong size, or the old total.
        std::lock_guard<std::mutex> lock(slotsMutex_);
        // Added or taken out while playing, a plug-in fades in or out over the bypass fade (Leo 2026-11-29, live
        // edits 8) instead of switching. One that delays the sound (latency) or runs in the interface's cycle goes
        // at once: fading it would move the sound by its latency.
        const auto has = [](const SlotList& l, const Slot* s) {
            for (const auto& x : l)
                if (x.get() == s) return true;
            return false;
        };
        for (auto& s : slots)
            if (!has(slots_, s.get()) && s->mix < 0) s->mix = 0;
        for (size_t i = 0; i < slots_.size(); ++i) {
            const auto& s = slots_[i];
            if (has(slots, s.get()) || s->mix <= 0 || s->latency > 0 || s->plugin->cycler() ||
                s->stopped.load(std::memory_order_relaxed))
                continue;
            s->leaving = true;
            slots.insert(slots.begin() + std::ptrdiff_t(std::min(i, slots.size())), s);
        }
        old.swap(slots_);
        slots_ = std::move(slots);
        bool pacers = false;
        for (const auto& s : slots_) pacers = pacers || (s->plugin && s->plugin->paces());
        pacers_.store(pacers, std::memory_order_relaxed);
        updateCycledLocked();
        refreshLatencyLocked();
        names = slots_;
    }
    {
        std::lock_guard<std::mutex> lock(namesMutex_);
        named_.swap(names);
    }
    wireMods();  // before `old` goes: until then a knob may still read a slot taken out
    // `old` and the names before are released here, on the main thread, after the swap: a plug-in
    // the chain no longer uses is never destroyed mid-block.
}

int Chain::lateForRender() const {
    int n = missed_.load(std::memory_order_relaxed);
    for (const auto& s : slots()) n += s->plugin->lateBlocks();
    return n;
}

Chain::SlotList Chain::slots() const {
    std::lock_guard<std::mutex> lock(slotsMutex_);
    SlotList here;
    for (const auto& s : slots_)
        if (!s->leaving) here.push_back(s);
    return here;
}

void Chain::sweep() {
    SlotList gone, names;
    {
        std::lock_guard<std::mutex> lock(slotsMutex_);
        for (auto it = slots_.begin(); it != slots_.end();)
            if ((*it)->leaving && (*it)->mix <= 0) gone.push_back(*it), it = slots_.erase(it);
            else ++it;
        if (!gone.empty()) names = slots_;
    }
    if (!gone.empty()) {
        std::lock_guard<std::mutex> lock(namesMutex_);
        named_.swap(names);
    }
    // released here, outside the lock and off the chain thread
}

int Chain::refreshLatency() {
    std::lock_guard<std::mutex> lock(slotsMutex_);
    return refreshLatencyLocked();
}

int Chain::refreshLatencyLocked() {
    int total = 0;
    for (auto& s : slots_) {
        const int l = s->lowLatency.load(std::memory_order_relaxed) ? 0 : std::max(0, s->plugin->latency());
        if (l != s->latency || s->delay[0].size() != size_t(l) + 1) {
            s->latency = l;
            for (auto& d : s->delay) d.assign(size_t(l) + 1, 0.0f);
            s->delayPos = 0;
        }
        if (total != s->scBefore || (total > 0 && s->scDelay[0].size() != size_t(total) + 1)) {
            s->scBefore = total;
            for (auto& d : s->scDelay) d.assign(total > 0 ? size_t(total) + 1 : 0, 0.0f);
            s->scPos = 0;
        }
        total += l;
    }
    latency_ = total;
    return total;
}

std::vector<std::string> Chain::setLowLatency(bool on, int maxFrames) {
    std::lock_guard<std::mutex> lock(slotsMutex_);
    std::vector<std::string> off;
    for (auto& s : slots_) {
        if (s->leaving) continue;
        const bool want = on && !s->plugin->instrument() && std::max(0, s->plugin->latency()) > std::max(0, maxFrames);
        s->lowLatency.store(want, std::memory_order_relaxed);
        if (want) off.push_back(s->name);
    }
    refreshLatencyLocked();
    return off;
}

int Chain::lead() const {
    // Never waits: slotsMutex_ is held through each plug-in block, and the native engine's link thread (real time)
    // asks every round. While a block runs, the last answer stands (a lead changes only with the slots).
    std::unique_lock<std::mutex> lock(slotsMutex_, std::try_to_lock);
    if (!lock.owns_lock()) return leadSeen_.load(std::memory_order_relaxed);
    int most = 0;
    for (const auto& s : slots_)
        if (!s->bypass.load(std::memory_order_relaxed) && !s->stopped.load(std::memory_order_relaxed))
            most = std::max(most, s->plugin->lead());
    leadSeen_.store(most, std::memory_order_relaxed);
    return most;
}

template <class Fill>
void Chain::pushWith(Fill&& fill) {
    std::lock_guard<std::mutex> lock(pushMutex_);
    const uint32_t w = queueW_.load(std::memory_order_relaxed);
    // Full: the chain's thread is kQueue blocks behind (a plug-in stuck, a page sending faster than it plays). A
    // live chain drops the block at once, so the thread feeding every track never waits on one; a print waits, as
    // it needs every block.
    while (w - queueR_.load(std::memory_order_acquire) >= kQueue) {
        if (live_ || quit_.load(std::memory_order_relaxed)) {
            late_.fetch_add(1, std::memory_order_relaxed);
            return;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    Queued& q = queue_[w % kQueue];
    q.at = nowMs();
    fill(q.block);
    queueW_.store(w + 1, std::memory_order_seq_cst);
    // The chain's thread sets sleeping_ before it looks at queueW_ a last time (both seq_cst): either it sees this
    // block, or this sees it sleeping and wakes it.
    bell_.fetch_add(1, std::memory_order_seq_cst);
    if (sleeping_.load(std::memory_order_seq_cst)) shm::wakeHere(&bell_);
}

void Chain::push(std::vector<uint8_t> block) {
    pushWith([&](std::vector<uint8_t>& into) { into.swap(block); });
}

void Chain::pushBlock(const BlockHeader& h, const float* left, const float* right, const MidiEvent* events,
                      const float* sideL, const float* sideR) {
    const size_t frames = size_t(std::clamp(h.frames, 0, kMaxFrames));
    const size_t nev = events ? size_t(std::clamp(h.events, 0, kMaxEvents)) : 0;
    const size_t ch = sideL && sideR ? 4 : 2;
    pushWith([&](std::vector<uint8_t>& into) {
        into.resize(sizeof h + frames * ch * sizeof(float) + nev * sizeof(MidiEvent));  // the buffer's room stays
        BlockHeader hd = h;
        hd.frames = int32_t(frames);
        hd.events = int32_t(nev);
        hd.channels = uint8_t(ch);
        std::memcpy(into.data(), &hd, sizeof hd);
        uint8_t* at = into.data() + sizeof hd;
        for (const float* c : {left, right, sideL, sideR})
            if (c) std::memcpy(at, c, frames * sizeof(float)), at += frames * sizeof(float);
        if (nev) std::memcpy(at, events, nev * sizeof(MidiEvent));
    });
}

size_t Chain::backlog() const {
    const uint32_t r = queueR_.load(std::memory_order_acquire);  // first: it never passes a W read after it
    return size_t(queueW_.load(std::memory_order_acquire) - r);
}

Chain::Stats Chain::takeStats() {
    Stats st;
    const double busy = busyMs_.exchange(0), audio = audioMs_.exchange(0);
    st.load = audio > 0 ? busy / audio : 0;
    st.resets = resets_.exchange(0);
    st.late = late_.exchange(0);
    for (auto& s : slots()) {
        const double b = s->busyMs.exchange(0);
        st.slots.push_back({s->key, audio > 0 ? b / audio : 0, s->asleep.load(std::memory_order_relaxed)});
    }
    return st;
}

std::pair<std::string, double> Chain::slowest() {
    std::pair<std::string, double> out{{}, 0.0};
    std::lock_guard<std::mutex> lock(namesMutex_);  // not slots(): a plug-in stuck in its block holds slotsMutex_
    for (auto& s : named_) {
        const double w = s->worstMs.exchange(0, std::memory_order_relaxed);
        if (w > out.second) out = {s->name.empty() ? s->pluginId : s->name, w};
    }
    return out;
}

std::shared_ptr<Slot> Chain::busySlot() {
    const Slot* b = busy_.load(std::memory_order_acquire);
    if (!b) return {};
    std::lock_guard<std::mutex> lock(namesMutex_);  // not slotsMutex_: the chain's thread holds that through the block
    for (auto& s : named_)
        if (s.get() == b) return s;
    return {};
}

std::string Chain::busyName() {
    const auto s = busySlot();
    return !s ? std::string() : s->name.empty() ? s->pluginId : s->name;
}

std::string Chain::stopBusy(const char* why) {
    const auto s = busySlot();
    if (!s) return {};
    if (!s->stopped.exchange(true, std::memory_order_acq_rel)) {
        std::snprintf(s->why, sizeof s->why, "%s", why);
        stops_.fetch_add(1, std::memory_order_relaxed);
    }
    return s->name.empty() ? s->pluginId : s->name;
}

std::vector<std::pair<std::shared_ptr<Slot>, std::vector<Slot::Level>>> Chain::takeLevels() {
    std::vector<std::pair<std::shared_ptr<Slot>, std::vector<Slot::Level>>> out;
    for (auto& s : slots()) {
        const uint32_t w = s->levelsW.load(std::memory_order_acquire);
        uint32_t r = s->levelsR.load(std::memory_order_relaxed);
        if (r == w) continue;
        if (s->metered.load(std::memory_order_relaxed)) {
            std::vector<Slot::Level> ls;
            ls.reserve(w - r);
            for (; r != w; ++r) ls.push_back(s->levels[r % s->levels.size()]);
            out.emplace_back(s, std::move(ls));
        }
        s->levelsR.store(w, std::memory_order_release);  // levels from before a meter was turned off are dropped
    }
    return out;
}

void Chain::run() {
    RealtimeThread rt(rate_);
    for (;;) {
        uint32_t r = queueR_.load(std::memory_order_relaxed);
        if (r == queueW_.load(std::memory_order_acquire) && !quit_.load(std::memory_order_acquire)) {
            // Nothing to do: sleep until a push rings (cycling: back every millisecond for what the cycles processed).
            const uint32_t seen = bell_.load(std::memory_order_seq_cst);
            sleeping_.store(true, std::memory_order_seq_cst);
            if (r == queueW_.load(std::memory_order_seq_cst) && !quit_.load(std::memory_order_seq_cst))
                shm::waitHere(&bell_, seen, attached_ ? 1000 : 0);
            sleeping_.store(false, std::memory_order_relaxed);
        }
        if (quit_.load(std::memory_order_acquire)) {
            stopCycling(false);
            return;
        }
        Queued* q = nullptr;
        if (const uint32_t w = queueW_.load(std::memory_order_acquire); r != w) {
            const double stale = kStaleMs + epochLatency_ * 1000.0 / rate_;
            int late = 0;
            if (live_)
                for (const double now = nowMs(); w - r > 1 && now - queue_[r % kQueue].at > stale; ++late) ++r;
            if (late) {
                late_ += late;  // the next block starts a new epoch: its position doesn't follow on
                queueR_.store(r, std::memory_order_release);
            }
            q = &queue_[r % kQueue];
        }
        const bool got = q != nullptr;
        // The block stays in its ring slot while it's processed; the slot goes back to the producers after.
        struct Done {
            std::atomic<uint32_t>& read;
            uint32_t next;
            bool on;
            ~Done() {
                if (on) read.store(next, std::memory_order_release);
            }
        } done{queueR_, r + 1, got};
        std::vector<uint8_t> none;
        std::vector<uint8_t>& block = got ? q->block : none;
        if (attached_) {
            drainOut();
            // The interface stopped, or the gear left the chain: on with what's queued here.
            if (!cycled_.load() || !attachedTo_->running()) stopCycling(true);
        }
        if (!got) continue;
        if (q->at <= dropBefore_.load(std::memory_order_relaxed)) continue;  // played before a Stop: its tail goes live (#850)
        if (cycled_.load() && live_) {
            handleCycled(block);
            continue;
        }
        int32_t frames = 1024;
        if (block.size() >= sizeof(BlockHeader)) std::memcpy(&frames, block.data() + offsetof(BlockHeader, frames), sizeof frames);
        // Outboard gear (Hardware.h) waits here for the audio interface,
        // outside the slot lock, so the main thread can still change slots.
        if (block.size() >= sizeof(BlockHeader) && frames > 0 && frames <= kMaxFrames && pacers_.load(std::memory_order_relaxed)) {
            BlockHeader h;
            std::memcpy(&h, block.data(), sizeof h);
            for (const auto& s : slots())
                if (!s->bypass.load(std::memory_order_relaxed) && !s->stopped.load(std::memory_order_relaxed))
                    s->plugin->pace(h.epoch, h.pos, h.frames, live_);
        }
        rt.begin(frames > 0 && frames <= kMaxFrames ? frames : 1024);
        process(block);
        rt.end();
    }
}

void Chain::process(std::vector<uint8_t>& block) {
    if (block.size() < sizeof(BlockHeader)) return;
    BlockHeader h;
    std::memcpy(&h, block.data(), sizeof h);
    const int nev = h.events;
    // 2 channels, or 4: a sidechain's left and right after the track's own (user devices).
    if (h.type != kAudioIn || (h.channels != 2 && h.channels != 4) || h.frames <= 0 || h.frames > kMaxFrames || nev < 0 ||
        nev > kMaxEvents || block.size() != sizeof h + size_t(h.frames) * h.channels * sizeof(float) + size_t(nev) * sizeof(MidiEvent))
        return;
    // Samples are 4-byte aligned in the vector's heap buffer: 64-byte header; the events after them.
    float* left = reinterpret_cast<float*>(block.data() + sizeof h);
    const auto* ev = reinterpret_cast<const MidiEvent*>(block.data() + sizeof h + size_t(h.frames) * h.channels * sizeof(float));
    // The sidechain goes with the call, not through a member: playLive's block may run between (ThreadSanitizer,
    // 2026-12-04: a member set here outside the slot lock was read by the live block, which then got this block's
    // sidechain).
    const float* side[2] = {nullptr, nullptr};
    if (h.channels == 4) side[0] = left + 2 * h.frames, side[1] = left + 3 * h.frames;
    h.channels = 2;
    processBlock(h, left, left + h.frames, false, nev ? ev : nullptr, nev, side);
}

namespace {
// A lane's value at timeline frame t: flat outside its points, straight between.
float laneValue(const std::vector<std::pair<double, float>>& pts, double t) {
    if (pts.empty()) return 0;
    if (t <= pts.front().first) return pts.front().second;
    if (t >= pts.back().first) return pts.back().second;
    auto it = std::upper_bound(pts.begin(), pts.end(), t, [](double x, const std::pair<double, float>& p) { return x < p.first; });
    const auto& b = *it;
    const auto& a = *(it - 1);
    if (b.first <= a.first) return b.second;
    return float(a.second + (b.second - a.second) * ((t - a.first) / (b.first - a.first)));
}
// The slot's plug-in on a block; with automation, in steps of kAutoStep
// frames, each lane's value set before its step.
// With MIDI events (an instrument), each step gets the events in it, frames counted from the step.
bool processSlot(Slot& s, float* left, float* right, int frames, const BlockTime& t, uint32_t block, const MidiEvent* ev = nullptr, int nev = 0,
                 const float* const* side = nullptr) {
    const bool sc = side && side[0] && side[1];
    if (s.automation.empty() && s.modsIn.empty()) {
        if (nev) s.plugin->midi(ev, nev);
        if (sc) s.plugin->sidechain(side[0], side[1]);
        return s.plugin->process(left, right, frames, t);
    }
    bool ok = true;
    MidiEvent part[kMaxEvents];
    int e = 0;
    for (int at = 0; at < frames; at += Chain::kAutoStep) {
        const int n = std::min(Chain::kAutoStep, frames - at);
        BlockTime bt = t;
        bt.sample = t.sample + at;
        for (auto& a : s.automation) {
            bool moved = false;  // a device moves it: the lane is its own value under the modulation
            for (const auto& m : s.modsIn) moved = moved || m.index == a.index;
            if (moved) continue;
            const float v = std::clamp(laneValue(a.pts, bt.sample), 0.0f, 1.0f);
            if (v != a.last) s.plugin->automate(a.index, v), a.last = v;
        }
        // Moved by a device (DEV-13): its own value plus depth × the output at this step; the output of a device
        // that didn't run this block or the last one is 0.
        // Several outputs on one knob add up (two LFOs on a cutoff); the first link to it sets it.
        const int step = at / Chain::kAutoStep;
        for (size_t i = 0; i < s.modsIn.size(); ++i) {
            auto& m = s.modsIn[i];
            bool before = false;
            for (size_t j = 0; j < i; ++j) before = before || s.modsIn[j].index == m.index;
            if (before) continue;
            float base = m.base;  // the first readable base among the knob's links
            for (size_t j = i + 1; j < s.modsIn.size() && !std::isfinite(base); ++j)
                if (s.modsIn[j].index == m.index) base = s.modsIn[j].base;
            for (const auto& a : s.automation)
                if (a.index == m.index) base = laneValue(a.pts, bt.sample);
            if (!std::isfinite(base)) continue;
            float sum = 0;
            for (size_t j = i; j < s.modsIn.size(); ++j) {
                const auto& o = s.modsIn[j];
                if (o.index != m.index) continue;
                if (o.from && o.from->modSteps > 0 && o.from->ranAt + 1 >= block) sum += o.depth * o.from->modVals[o.mod][std::min(step, o.from->modSteps - 1)];
            }
            const float v = std::clamp(base + sum, 0.0f, 1.0f);
            if (v != m.last) s.plugin->automate(m.index, v), m.last = v;
        }
        int k = 0;
        for (; e < nev && ev[e].frame < at + n; ++e) { part[k] = ev[e]; part[k].frame = std::max(0, ev[e].frame - at); ++k; }
        if (k) s.plugin->midi(part, k);
        if (sc) s.plugin->sidechain(side[0] + at, side[1] + at);
        ok = s.plugin->process(left + at, right + at, n, bt) && ok;
    }
    return ok;
}
}  // namespace

void Chain::setMods(std::vector<ModLink> links) {
    modLinks_ = std::move(links);
    wireMods();
}

void Chain::wireMods() {
    const SlotList list = slots();
    // Only slots still playing move knobs: a leaving one is never pointed at, so sweep() can let it go.
    std::vector<std::pair<Slot*, std::vector<Slot::ModIn>>> next;
    for (const auto& t : list) {
        std::vector<Slot::ModIn> in;
        for (const auto& l : modLinks_) {
            if (l.to != t->key || l.from == l.to || in.size() >= 32) continue;
            const Slot* from = nullptr;
            for (const auto& f : list)
                if (f->key == l.from && !f->leaving) from = f.get();
            if (!from) continue;
            const int mod = from->plugin->modIndex(l.output);
            if (mod < 0 || mod >= kMaxMods) continue;
            Slot::ModIn m;
            for (const auto& pi : t->plugin->params())
                if (pi.id == l.param) m.index = pi.index;
            if (m.index < 0) continue;
            m.from = from, m.mod = mod, m.depth = std::clamp(l.depth, -1.0f, 1.0f), m.base = l.base;
            for (const auto& was : t->modsIn)  // the value it had before any device moved it
                if (was.index == m.index && !std::isfinite(m.base)) m.base = was.base;
            if (!std::isfinite(m.base)) {
                float v = NAN;
                std::string text;
                if (t->plugin->paramValue(m.index, v, text)) m.base = v;
            }
            in.push_back(m);
        }
        // A knob no longer moved goes back to its own value.
        for (const auto& was : t->modsIn) {
            if (!was.from || !std::isfinite(was.base)) continue;
            bool kept = false;
            for (const auto& m : in) kept = kept || m.index == was.index;
            if (!kept) in.push_back({nullptr, 0, was.index, 0, was.base, NAN});
        }
        next.emplace_back(t.get(), std::move(in));
    }
    std::lock_guard<std::mutex> lock(slotsMutex_);
    for (auto& [t, in] : next) t->modsIn.swap(in);
    for (auto& t : slots_)
        if (t->leaving) t->modsIn.clear();  // a fading one may outlive the slot it read
    // freed here, under the lock but on the main thread
}

void Chain::setAutomation(Slot& slot, std::vector<Slot::AutoLane> lanes) {
    std::lock_guard<std::mutex> lock(slotsMutex_);
    slot.automation.swap(lanes);
    for (auto& a : slot.automation) a.last = NAN;
}

void Chain::liveMidi(const uint8_t* d, size_t n) {
    if (n < 2) return;
    // Nothing runs the chain (stopped, and not played live): what's played now must not all go off at the next
    // Play, some notes without their note-offs.
    // Expired: everything but note offs (a note an instrument already sounds must still be let go; an off for a
    // note it never got does nothing).
    std::lock_guard<std::mutex> lock(liveMutex_);
    const auto off = [](uint8_t st, uint8_t vel) { return (st & 0xF0) == 0x80 || ((st & 0xF0) == 0x90 && vel == 0); };
    const double now = nowMs();
    liveMidiAt_.store(now, std::memory_order_relaxed);  // wakes playLive
    if (now - liveFresh() > 250) {
        int w = 0;
        for (int i = 0; i < nLive_; ++i)
            if (off(liveQ_[i].status, liveQ_[i].data2)) liveQ_[w++] = liveQ_[i];
        nLive_ = w;
        if (!off(d[0], uint8_t(n > 2 ? d[2] : 0))) return;
    }
    if (nLive_ >= int(std::size(liveQ_))) return;
    liveQ_[nLive_++] = {0, d[0], d[1], uint8_t(n > 2 ? d[2] : 0), 0};
}

bool Chain::letGoLive() {
    {
        // What was played here and not reached a block yet: its note ons would sound after the let-go, held for ever
        // (CodeRabbit on #730). Note offs stay.
        std::lock_guard<std::mutex> lock(liveMutex_);
        int w = 0;
        for (int i = 0; i < nLive_; ++i) {
            const int st = liveQ_[i].status & 0xF0;
            const bool on = st == 0x90 && liveQ_[i].data2 > 0;
            const bool pedalDown = st == 0xB0 && liveQ_[i].data1 == 64 && liveQ_[i].data2 >= 64;  // and a pedal going down
            if (!on && !pedalDown) liveQ_[w++] = liveQ_[i];
        }
        nLive_ = w;
    }
    // The player's pedal as it was before: only a pedal pressed after this keeps a channel's sustain (CodeRabbit on #730).
    livePedal_.store(0, std::memory_order_release);
    letGoLive_.store(true, std::memory_order_release);
    return liveTouched_.load(std::memory_order_acquire) != 0;
}

void Chain::wakeLive() {
    liveTick_.store(nowMs(), std::memory_order_relaxed);
}

void Chain::panic() {
    {
        std::lock_guard<std::mutex> lock(liveMutex_);
        nLive_ = 0;  // nothing queued plays after it
    }
    panic_.store(true, std::memory_order_release);
    liveMidiAt_.store(nowMs(), std::memory_order_relaxed);  // stopped in Native: playLive runs the next cycle
}

void Chain::dropLetGo() {
    letGoLive_.store(false, std::memory_order_release);
    letGoPending_ = false;
    letGoChans_ = 0;
    std::fill(&letGoNotes_[0][0], &letGoNotes_[0][0] + sizeof letGoNotes_, uint8_t(0));
}

void Chain::stopTail() DAW_NONBLOCKING {
    dropBefore_.store(nowMs(), std::memory_order_relaxed);
    tailStart_.store(true, std::memory_order_release);
}

bool Chain::playLive(float* left, float* right, int frames, int64_t deadlineNs, const float* inL, const float* inR) DAW_NONBLOCKING {
    // Run in the interface's own cycle, live notes never come here: a let-go asked for has nothing to send, and would
    // keep the engine feeding this chain for it (CodeRabbit on #730).
    // Under the slot lock, as the cycle's own blocks take a let-go too; busy: the next cycle tries again.
    if (cycled_.load(std::memory_order_relaxed) && lettingGo()) {
        DAW_RT_TRUSTED_BEGIN  // a try that never waits, and an unlock that only wakes a waiter
        if (slotsMutex_.try_lock()) {
            dropLetGo();
            slotsMutex_.unlock();
        }
        DAW_RT_TRUSTED_END
    }
    if (frames <= 0 || frames > kMaxFrames || cycled_.load(std::memory_order_relaxed)) return false;
    // Only while it's of use (speed fix 1a): from a controller's event until kLiveIdleMs after the last one, and on
    // while a note is held or the output still sounds (a release, a reverb's tail). Idle, the plug-ins aren't run
    // at all; the chain's position stays, so waking up isn't a jump (no reset).
    const double now = nowMs();
    liveTick_.store(now, std::memory_order_relaxed);  // still played live: liveMidi keeps what comes in
    // A let-go asked for or still being sent runs too: its last block (Sustain off, All Notes Off) can come after the
    // note offs took every held note (CodeRabbit on #730).
    const bool letGoing = letGoPending_ || letGoLive_.load(std::memory_order_acquire);
    const bool tailing = tailStart_.load(std::memory_order_acquire);
    // Fed (#921): what plays into this track rings on after a Stop (a track's tail into its group, a return or Main).
    const bool fed = inL && inR && peak(inL, inR, frames) >= kSilence;
    const bool unplayed = now - liveMidiAt_.load(std::memory_order_relaxed) > kLiveIdleMs && !liveHeld_ && !letGoing && !tailing && !fed;
    // A Stop's tail past kTailMs: cut, as if quiet (a key played wakes it again).
    if (now - liveMidiAt_.load(std::memory_order_relaxed) <= kLiveIdleMs) tailUntil_ = 0;  // played live: no cap
    if (unplayed && (liveQuiet_ >= kLiveQuietFrames || (tailUntil_ > 0 && now > tailUntil_))) {
        tailUntil_ = 0;
        liveIdle_ = true;
        return false;
    }
    liveIdle_ = false;
    // A try that never waits, and the unlock at the end in the trusted span too (RealtimeSanitizer, 2026-12-04: the
    // unlock ran unmarked): unlocking never waits either, it only wakes a waiter.
    struct TryHold {
        std::mutex& m;
        bool owns = false;
        explicit TryHold(std::mutex& mu) DAW_NONBLOCKING : m(mu) {
            DAW_RT_TRUSTED_BEGIN
            owns = m.try_lock();
            DAW_RT_TRUSTED_END
        }
        ~TryHold() DAW_NONBLOCKING {
            if (!owns) return;
            DAW_RT_TRUSTED_BEGIN
            m.unlock();
            DAW_RT_TRUSTED_END
        }
        bool owns_lock() const { return owns; }
    } lock(slotsMutex_);
    // No plug-ins: nothing holds a note, so a let-go asked for is done here, or the engine would feed this chain for
    // it for ever (CodeRabbit on #730).
    if (lock.owns_lock() && slots_.empty() && lettingGo()) {
        dropLetGo();
        std::fill(&held_[0][0], &held_[0][0] + sizeof held_, uint8_t(0));
        liveHeld_ = false;
    }
    if (!lock.owns_lock() || outTail_.load(std::memory_order_acquire)) return false;
    if (slots_.empty()) {  // no plug-ins: what comes in goes out
        if (!fed) return false;
        std::copy(inL, inL + frames, left);
        std::copy(inR, inR + frames, right);
        return true;
    }
    if (tailStart_.exchange(false, std::memory_order_acq_rel)) {  // the first block after a Stop (#850)
        liveGap_ = true;
        liveQuiet_ = 0;
        tailUntil_ = now + kTailMs;
        tailFade_ = kTailFade;
    }
    BlockHeader h{};
    h.type = kAudioIn;
    h.channels = 2;
    h.epoch = kLiveEpoch;
    h.pos = livePos_;
    h.frames = frames;
    if (inL && inR) {
        std::copy(inL, inL + frames, left);
        std::copy(inR, inR + frames, right);
    } else {
        std::fill(left, left + frames, 0.0f);
        std::fill(right, right + frames, 0.0f);
    }
    liveDeadline_ = deadlineNs;
    DAW_RT_TRUSTED_BEGIN  // the plug-ins' own code, which no compiler sees: held to liveDeadline_ (half the cycle)
    processBlock(h, left, right, true, nullptr, 0, nullptr, true);
    DAW_RT_TRUSTED_END
    liveDeadline_ = 0;
    // A Stop's tail fades in (#899): the plug-ins ran ahead of what was heard, so their state doesn't join the last
    // sample played; the engine fades that audio out over the same frames, straight (Player::hold). The two may be
    // alike (a held synth's own release) or not (a reverb further on), so the tail comes in on a quarter sine: with the
    // straight fade-out the sum stays within about 1.7 dB either way (#921; straight in dipped 3 dB on unlike sounds).
    for (int i = 0; i < frames && tailFade_ > 0; ++i, --tailFade_) {
        const float x = std::sin(float(kTailFade - tailFade_ + 1) / float(kTailFade) * 1.5707963f);
        left[i] *= x;
        right[i] *= x;
    }
    livePos_ += frames;
    // After this block (its epoch is the live one, so held_ is only what was played live).
    bool held = false;
    for (int c = 0; c < 16 && !held; ++c)
        for (int p = 0; p < 128; ++p)
            if (held_[c][p]) { held = true; break; }
    liveHeld_ = held;
    liveQuiet_ = peak(left, right, frames) < kSilence ? std::min(liveQuiet_ + frames, kLiveQuietFrames) : 0;
    return true;
}

void Chain::processBlock(const BlockHeader& h, float* left, float* right, bool locked, const MidiEvent* events, int nEvents,
                         const float* const* side, bool monitor) {
    // The slot lock from here (playLive holds it already): the let-go state below is shared by playback blocks (the
    // link thread) and live blocks (the audio thread).
    std::unique_lock<std::mutex> early(slotsMutex_, std::defer_lock);
    if (!locked) early.lock();
    // Played live (pick 1): at the block's start, ahead of the block's own events.
    MidiEvent merged[kMaxEvents];
    // Panic (recs 28): All Sound Off, All Notes Off and Sustain off on every channel first, then the block's own.
    const bool panic = panic_.exchange(false, std::memory_order_acq_rel);
    if (panic) {
        int k = 0;
        for (uint8_t c = 0; c < 16; ++c)
            for (uint8_t cc : {uint8_t(64), uint8_t(120), uint8_t(123)}) merged[k++] = {0, uint8_t(0xB0 | c), cc, 0, 0};
        for (int i = 0; i < nEvents && k < kMaxEvents; ++i) merged[k++] = events[i];
        events = merged, nEvents = k;
    }
    // A let-go asked for: taken before this block's queue goes in, so what was played after it (a new note on this
    // track) keeps its channel's mark and isn't let go with it (CodeRabbit on #730). Any block takes it, playing
    // too: a key held as another track was picked mid-song rang until Stop (CodeRabbit on #730).
    const bool letGoNow = !panic && letGoLive_.exchange(false, std::memory_order_acq_rel);
    const uint16_t touchedAtLetGo = letGoNow ? liveTouched_.exchange(0, std::memory_order_acq_rel) : 0;
    // A let-go still being sent: channels played on in the blocks since it was asked for. Their notes are new, so
    // they get their old notes' offs but no All Notes Off, which would cut the new ones too.
    // A playback block: the arrangement's notes sound on every channel, so like a channel played on since, it gets
    // Sustain off but no All Notes Off.
    const uint16_t playedSince = !monitor ? uint16_t(0xFFFF) : !letGoNow && letGoPending_ ? liveTouched_.load(std::memory_order_acquire) : 0;
    {
        std::unique_lock<std::mutex> live(liveMutex_, std::try_to_lock);
        // Queued before a long gap with no blocks (stopped): expired, not played at once.
        if (live.owns_lock() && nLive_ > 0 && nowMs() - liveFresh() > 250) {
            int w = 0;  // note offs stay
            for (int i = 0; i < nLive_; ++i) {
                const int st = liveQ_[i].status & 0xF0;
                if (st == 0x80 || (st == 0x90 && liveQ_[i].data2 == 0)) liveQ_[w++] = liveQ_[i];
            }
            nLive_ = w;
        }
        if (live.owns_lock() && nLive_ > 0 && !panic) {
            int k = 0;
            uint16_t touched = 0;
            for (int i = 0; i < nLive_ && k < kMaxEvents; ++i) {
                const MidiEvent& e = liveQ_[i];
                merged[k++] = e, touched |= uint16_t(1u << (e.status & 0x0F));
                {  // the notes the live player holds (a playback block lets go of these, not the arrangement's)
                    const int st = e.status & 0xF0, ch = e.status & 0x0F, p = e.data1 & 0x7F;
                    const uint8_t bit = uint8_t(1u << (p & 7));
                    if (st == 0x90 && e.data2 > 0) liveNotes_[ch][p >> 3] |= bit;
                    else if (st == 0x80 || st == 0x90) liveNotes_[ch][p >> 3] &= uint8_t(~bit);
                    else if (st == 0xB0 && (e.data1 == 120 || e.data1 == 123)) std::fill(liveNotes_[ch], liveNotes_[ch] + 16, uint8_t(0));
                }
                if ((e.status & 0xF0) == 0xB0 && e.data1 == 64) {  // the live player's pedal, as it is now
                    const uint16_t bit = uint16_t(1u << (e.status & 0x0F));
                    if (e.data2 >= 64) livePedal_.fetch_or(bit, std::memory_order_acq_rel);
                    else livePedal_.fetch_and(uint16_t(~bit), std::memory_order_acq_rel);
                }
            }
            liveTouched_.fetch_or(touched, std::memory_order_acq_rel);
            for (int i = 0; i < nEvents && k < kMaxEvents; ++i) merged[k++] = events[i];
            nLive_ = 0;
            events = merged, nEvents = k;
        }
    }
    // No longer the track played live (letGoLive): note offs for what it holds, then Sustain off and All Notes Off on
    // those channels, ahead of what is played now. A key held while another track was picked let go there, and the
    // note sounded again as soon as this track was played live once more (monkey 2026-12-04, sound round).
    MidiEvent released[kMaxEvents];
    if (letGoNow) {
        // What it lets go of is what was held when it was asked for, kept until all of it is sent. Playing, only what
        // the live player holds: the other notes are the arrangement's (a track picked mid-song cut them).
        for (int c = 0; c < 16; ++c)
            for (int p = 0; p < 128; ++p)
                if (monitor ? held_[c][p] != 0 : (liveNotes_[c][p >> 3] & (1u << (p & 7))) != 0)
                    letGoNotes_[c][p >> 3] |= uint8_t(1u << (p & 7)), letGoChans_ |= uint16_t(1u << c);
        std::fill(&liveNotes_[0][0], &liveNotes_[0][0] + sizeof liveNotes_, uint8_t(0));
        letGoChans_ |= touchedAtLetGo;  // every channel played since the last, not only those holding a note
        letGoPending_ = true;
    }
    if (!panic && letGoPending_) {
        int k = 0;
        const int room = kMaxEvents - std::min(nEvents, kMaxEvents);
        bool left = false;  // more than the block has room for: the rest goes with the next block
        // A key played again whose old note's off still waits: that off goes now, ahead of the new note on, or it would
        // come later and cut the new note (CodeRabbit on #730). The other offs keep their order.
        for (int i = 0; i < nEvents && k < room; ++i) {
            const MidiEvent& e = events[i];
            if ((e.status & 0xF0) != 0x90 || e.data2 == 0 || e.data1 > 127) continue;
            const int c = e.status & 0x0F, p = e.data1;
            const uint8_t bit = uint8_t(1u << (p & 7));
            if (!(letGoNotes_[c][p >> 3] & bit)) continue;
            released[k++] = {0, uint8_t(0x80 | c), uint8_t(p), 0, 0};
            letGoNotes_[c][p >> 3] &= uint8_t(~bit);
        }
        for (int c = 0; c < 16; ++c) {
            bool notesLeft = false;
            for (int p = 0; p < 128; ++p) {
                const uint8_t bit = uint8_t(1u << (p & 7));
                if (!(letGoNotes_[c][p >> 3] & bit)) continue;
                if (k < room) released[k++] = {0, uint8_t(0x80 | c), uint8_t(p), 0, 0}, letGoNotes_[c][p >> 3] &= uint8_t(~bit);
                else notesLeft = true;
            }
            left = left || notesLeft;
            // Sustain off and All Notes Off after the channel's own note offs, both or neither.
            if (!(letGoChans_ & (1u << c))) continue;
            // Played on since it was asked for: its new notes keep sounding, so no All Notes Off; Sustain off still,
            // so the old voices don't ring on held, unless the player's own pedal is down there now (CodeRabbit on #730).
            if (!notesLeft && (playedSince & (1u << c))) {
                if (livePedal_.load(std::memory_order_acquire) & (1u << c)) { letGoChans_ &= uint16_t(~(1u << c)); continue; }
                if (k + 1 > room) { left = true; continue; }
                released[k++] = {0, uint8_t(0xB0 | c), 64, 0, 0};
                letGoChans_ &= uint16_t(~(1u << c));
                continue;
            }
            if (notesLeft || k + 2 > room) { left = true; continue; }
            released[k++] = {0, uint8_t(0xB0 | c), 64, 0, 0};
            released[k++] = {0, uint8_t(0xB0 | c), 123, 0, 0};
            letGoChans_ &= uint16_t(~(1u << c));
        }
        letGoPending_ = left;
        if (k > 0) {
            for (int i = 0; i < nEvents && k < kMaxEvents; ++i) released[k++] = events[i];
            events = released, nEvents = k;
            letGos_.fetch_add(1, std::memory_order_relaxed);
        }
    }
    // The plug-ins' CPU time, not wall time: waiting for the slot lock or
    // being preempted by other apps isn't the plug-ins' load.
    const double t0 = threadCpuMs();
    lastBlock_.store(nowMs(), std::memory_order_relaxed);

    BlockTime time;
    time.sample = h.timeline;
    time.bpm = h.bpm > 0 ? h.bpm : 120;
    time.sigNum = h.sigNum > 0 ? h.sigNum : 4;
    time.sigDen = h.sigDen > 0 ? h.sigDen : 4;
    time.playing = (h.flags & kPlaying) != 0;
    time.looping = (h.flags & kLooping) != 0;
    time.rate = rate_;
    if (h.flags & kBeat) {  // the song's tempo map: beats, tempo and bar as the engine counts them there
        time.beat = h.beat;
        time.beatAt = h.timeline;
        time.bar = barOf(h);
    }

    MidiEvent letGo[kMaxEvents];  // a reset's note offs, then the block's events
    int latency = 0;
    bool realign = false;
    bool stopped = false;  // a slot stopped working
    {
        std::unique_lock<std::mutex> lock(std::move(early));  // let go at this scope's end, as before
        time.deadlineNs = liveDeadline_;  // set only for playLive's block, which holds the lock throughout
        if (h.epoch != epoch_ || h.pos != nextIn_) {
            // New epoch (seek, play, edit, latency change): flush every plug-in
            // and line output up with this position again.
            // A new epoch the stream asked for is soft; a soft epoch whose first block (position 0, which lets go of
            // the notes the jump left) was dropped resets.
            // A gap inside one (blocks dropped: late, or the queue full) keeps the plug-ins' state, so a reverb rings
            // on, but lets go of the notes held, whose offs may have been in the blocks dropped; the output says so
            // (kGap) and the stream chases the notes again (#842, #854: after a long hiccup a pad stopped, or a
            // track stayed silent until Play was pressed again).
            // Stopped (#850): the first live block after playback goes on the same way, so the tail rings on.
            const bool gap = h.epoch == epoch_ || (monitor && liveGap_);
            if (monitor) liveGap_ = false;
            const bool soft = ((h.flags & kSoft) != 0 && h.epoch != epoch_ && h.pos == 0) || gap;
            const bool letGoAll = !soft || gap;
            if (gap && !monitor) gapOut_ = true;  // a live block sends nothing: the stream needn't chase
            epoch_ = h.epoch;
            base_ = h.pos;
            nextIn_ = h.pos;
            epochLatency_ = latency_.load();
            nextOut_ = xfFrom_ = xfTo_ = h.pos;
            kept_ = 0;
            fadeFrom_ = INT32_MIN;
            // A jump or a loop change while playing (kSoft): the plug-ins keep their state and the notes they hold
            // (the stream lets go of what no longer sounds), so a reverb or delay rings on (Leo 2026-11-29, live
            // edits 6 and 9), as in Pro Tools and Live.
            ++resets_;
            if (letGoAll && !panic) {
                // A reset doesn't make an instrument let go (an AU's AudioUnitReset, a VST3's setProcessing, a
                // helper's reset leave Omnisphere's voices on): a note held when the blocks stopped (Stop mid-note)
                // sounded on for ever once the chain ran again, played live on the selected track while stopped
                // (Leo 2026-12-04, "why clicking on this track its playing note endless?"). Note offs for what it
                // holds, then Sustain off and All Notes Off on those channels, ahead of the block's own events.
                int k = 0;
                const int room = kMaxEvents - std::min(nEvents, kMaxEvents);
                bool on[16] = {};
                for (int c = 0; c < 16; ++c)
                    for (int p = 0; p < 128; ++p)
                        if (held_[c][p] && k < room) letGo[k++] = {0, uint8_t(0x80 | c), uint8_t(p), 0, 0}, on[c] = true;
                for (int c = 0; c < 16; ++c)
                    for (uint8_t cc : {uint8_t(64), uint8_t(123)})
                        if (on[c] && k < room) letGo[k++] = {0, uint8_t(0xB0 | c), cc, 0, 0};
                if (k > 0) {
                    for (int i = 0; i < nEvents && k < kMaxEvents; ++i) letGo[k++] = events[i];
                    events = letGo, nEvents = k;
                    letGos_.fetch_add(1, std::memory_order_relaxed);
                }
            }
            if (letGoAll) {  // reset (or a gap) lets go of every note
                std::fill(&held_[0][0], &held_[0][0] + sizeof held_, uint8_t(0));
                std::fill(&got_[0][0], &got_[0][0] + sizeof got_, uint8_t(0));
            }
            for (auto& s : slots_) {
                if (!soft) {
                    s->plugin->reset();
                    for (auto& d : s->delay) std::fill(d.begin(), d.end(), 0.0f);
                    s->delayPos = 0;
                    for (auto& d : s->scDelay) std::fill(d.begin(), d.end(), 0.0f);
                    s->scPos = 0;
                    s->mix = -1;
                    s->waking = false;
                }
                s->quiet = 0;
                for (auto& a : s->automation) a.last = NAN;  // a play or a locate sets every lane again
                for (auto& m : s->modsIn) m.last = NAN;
                if (!soft)
                    if (Spectrum* an = s->analyser.load(std::memory_order_acquire)) an->reset();
            }
        } else if (latency_ != epochLatency_) {
            realign = true;
            epochLatency_ = latency_.load();
        }
        if (panic) {  // every note let go of and every tail cut; the position and the alignment stay
            std::fill(&held_[0][0], &held_[0][0] + sizeof held_, uint8_t(0));
            std::fill(&got_[0][0], &got_[0][0] + sizeof got_, uint8_t(0));
            for (auto& s : slots_) {
                s->plugin->reset();
                for (auto& d : s->delay) std::fill(d.begin(), d.end(), 0.0f);
            }
            panics_.fetch_add(1, std::memory_order_relaxed);
        }
        // A new instrument in the first slot (a preset of another plug-in, Reload) hears the notes held now
        // (Leo 2026-11-29, live edits): it plays them from the middle instead of waiting for the next hit. So does the
        // first one to come up in a chain that was loading (rec 3, Leo 2026-12-05): the chain heard the blocks while
        // its plug-ins loaded, and a note that started then (o11 Spot's Rim hit, Play pressed at once) was lost.
        MidiEvent chased[kMaxEvents];
        const Slot* inst = nullptr;  // the first plug-in still in the chain plays the notes
        for (const auto& s : slots_)
            if (!s->leaving) { inst = s.get(); break; }
        // The MIDI devices in the note path and whether each is on: a change (one switched on or off, added or
        // taken out) mid-note lets the instrument go of what it got and plays the held notes through the new path.
        uint64_t key = 1469598103934665603ull;
        const Slot* endSlot = nullptr;  // the instrument at the path's end
        for (const auto& s : slots_) {
            if (s->leaving) continue;
            const bool fx = s->plugin->midiEffect();
            if (!fx && s->plugin->hearsNotes()) continue;
            if (!fx) { endSlot = s.get(); break; }
            const bool on = !s->bypass.load(std::memory_order_relaxed) && !s->lowLatency.load(std::memory_order_relaxed) &&
                            !s->stopped.load(std::memory_order_relaxed);
            key = (key ^ (uint64_t(reinterpret_cast<uintptr_t>(s.get())) << 1 | (on ? 1u : 0u))) * 1099511628211ull;
        }
        const bool pathChanged = pathKnown_ && key != pathKey_;
        pathKey_ = key;
        pathKnown_ = true;
        // The instrument coming back on from fully off is reset below (Slot::waking): the notes still held play again.
        const bool wakes = endSlot && endSlot->mix == 0 && !endSlot->waking && !endSlot->bypass.load(std::memory_order_relaxed) &&
                           !endSlot->lowLatency.load(std::memory_order_relaxed) && !endSlot->stopped.load(std::memory_order_relaxed);
        if (inst && (inst != noteSlot_ || pathChanged || wakes)) {
            // Incoming events always go through whole; chased notes take only the room left.
            int k = 0;
            const int room = kMaxEvents - std::min(nEvents, kMaxEvents);
            for (int c = 0; c < 16 && k < room; ++c)
                for (int p = 0; p < 128 && k < room; ++p)
                    if (held_[c][p]) chased[k++] = {0, uint8_t(0x90 | c), uint8_t(p), held_[c][p], 0};
            if (k > 0) {
                for (int i = 0; i < nEvents && k < kMaxEvents; ++i) chased[k++] = events[i];
                events = chased, nEvents = k;
            }
        }
        noteSlot_ = inst;
        for (int i = 0; i < nEvents; ++i) {
            const int kind = events[i].status & 0xF0, c = events[i].status & 0x0F, p = events[i].data1 & 0x7F;
            if (kind == 0x90 && events[i].data2 > 0) held_[c][p] = events[i].data2;
            else if (kind == 0x80 || kind == 0x90) held_[c][p] = 0;
            else if (kind == 0xB0 && (p == 120 || p == 123)) std::fill(held_[c], held_[c] + 128, uint8_t(0));  // All Sound / Notes Off
        }
        ++blockNo_;
        float* ch[2] = {left, right};
        const float step = float(1.0 / (rate_ * kBypassFadeSeconds));
        const bool sleepy = sleepSilent.load(std::memory_order_relaxed);
        int upTo = 0;  // latency of the slots so far, this one included
        bool first = true;  // an instrument's notes go to the first plug-in, through the MIDI devices before it
        const MidiEvent* notesNow = events;
        int nNotes = nEvents, flip = 0;
        for (auto& s : slots_) {
            const bool notes = first && !s->leaving;
            // A modulator hears what's played wherever it sits and lets the notes past (DEV-18).
            const bool hears = !s->leaving && s->plugin->hearsNotes();
            const MidiEvent* ev = notes || hears ? (notes ? notesNow : events) : nullptr;
            int nev = notes || hears ? (notes ? nNotes : nEvents) : 0;
            // A MIDI device on passes what it makes to the next plug-in; off (or stopped), the notes go past it as they came.
            const bool passes = notes && s->plugin->midiEffect();
            // The note path's end (an instrument): after a change of the path it first lets go of what it got.
            const bool atEnd = notes && !passes && !hears;
            if (atEnd && s.get() != gotSlot_) {  // another instrument at the path's end: it holds nothing yet
                std::fill(&got_[0][0], &got_[0][0] + sizeof got_, uint8_t(0));
                gotSlot_ = s.get();
                letGo_ = false;
            }
            if (atEnd && pathChanged) letGo_ = true;  // sent with the first block the instrument plays
            if (!s->leaving && !passes && !hears) first = false;
            stopped = stopped || s->stopped.load(std::memory_order_relaxed);
            const int before = upTo;  // latency of the slots before this one
            upTo += s->latency;
            const float on = s->bypass || s->leaving || s->lowLatency.load(std::memory_order_relaxed) ? 0.0f : 1.0f;
            if (s->mix < 0) s->mix = on;
            // Back on from fully off: reset and warm up first (Slot::waking).
            if (on == 0) {
                s->waking = false;
            } else if (s->mix == 0 && !s->waking && !s->stopped.load(std::memory_order_relaxed)) {
                s->plugin->reset();
                if (atEnd) letGo_ = true;  // a reset may keep its voices (Omnisphere): it gets offs for what it got
                s->waking = true;
                s->warm = s->latency;
            }
            const bool warming = s->waking && s->warm > 0;
            const float target = warming ? 0.0f : on;  // warming: the plug-in runs, the dry signal is heard
            // The sidechain as it was `before` frames ago, lined up with the track's audio reaching this slot.
            const float* slotSide[2] = {side ? side[0] : nullptr, side ? side[1] : nullptr};
            if (slotSide[0] && slotSide[1] && before > 0 && s->scDelay[0].size() == size_t(before) + 1) {
                const size_t n = s->scDelay[0].size();
                size_t w = s->scPos;
                for (int i = 0; i < h.frames; ++i) {
                    for (int c = 0; c < 2; ++c) {
                        scBuf_[c][i] = s->scDelay[c][(w + 1) % n];
                        s->scDelay[c][w] = slotSide[c][i];
                    }
                    w = (w + 1) % n;
                }
                s->scPos = w;
                slotSide[0] = scBuf_[0], slotSide[1] = scBuf_[1];
            } else if (!(slotSide[0] && slotSide[1]) && before > 0 && s->scDelay[0].size() == size_t(before) + 1) {
                // No sidechain in this block: its history moves on with silence, so none of it comes out later.
                const size_t n = s->scDelay[0].size();
                for (int i = 0; i < h.frames; ++i) {
                    s->scDelay[0][s->scPos] = s->scDelay[1][s->scPos] = 0.0f;
                    s->scPos = (s->scPos + 1) % n;
                }
            }
            // The dry signal, delayed by the slot's latency so it lines up with the
            // processed one. Kept running so either side of a fade is ready.
            for (int c = 0; c < 2; ++c) {
                auto& dry = s->dry[c];
                if (dry.size() < size_t(h.frames)) dry.resize(size_t(kMaxFrames));  // made by setSlots
                if (s->latency == 0) {
                    std::memcpy(dry.data(), ch[c], size_t(h.frames) * sizeof(float));
                    continue;
                }
                const size_t n = s->delay[c].size();
                size_t w = s->delayPos;
                for (int i = 0; i < h.frames; ++i) {
                    dry[size_t(i)] = s->delay[c][(w + 1) % n];  // written `latency` frames ago
                    s->delay[c][w] = ch[c][i];
                    w = (w + 1) % n;
                }
            }
            if (s->latency > 0) s->delayPos = (s->delayPos + size_t(h.frames)) % s->delay[0].size();

            float gr = NAN;
            if ((s->mix == 0 && target == 0 && !warming) || s->stopped.load(std::memory_order_relaxed)) {  // off, or stopped working
                for (int c = 0; c < 2; ++c) std::memcpy(ch[c], s->dry[c].data(), size_t(h.frames) * sizeof(float));
            } else {
                // Only a fully-on slot sleeps; a fade on or off always runs.
                const bool silentIn = sleepy && s->plugin->maySleep() && !s->plugin->instrument() && s->mix == 1 && target == 1 && peak(left, right, h.frames) < kSilence;
                if (silentIn && s->quiet >= int(rate_) + s->latency) {
                    for (int c = 0; c < 2; ++c) std::memset(ch[c], 0, size_t(h.frames) * sizeof(float));
                    s->asleep.store(true, std::memory_order_relaxed);
                } else {
                    s->asleep.store(false, std::memory_order_relaxed);
                    if (atEnd && letGo_) {
                        letGo_ = false;
                        // Room: the block's note offs, pedals and mode messages always go; the offs for what it got come
                        // next; past kMaxEvents the block's other controllers make way first, then its note ons (oldest first).
                        const auto keeps = [](const MidiEvent& e) {
                            const int k = e.status & 0xF0;
                            return k == 0x80 || (k == 0x90 && e.data2 == 0) || shapesNotes(e);
                        };
                        const auto isOn = [](const MidiEvent& e) { return (e.status & 0xF0) == 0x90 && e.data2 > 0; };
                        int keptIn = 0, onsIn = 0;
                        for (int i = 0; i < nev; ++i) keptIn += keeps(ev[i]) ? 1 : 0, onsIn += isOn(ev[i]) ? 1 : 0;
                        int k = 0;
                        for (int c = 0; c < 16 && k < kMaxEvents - keptIn; ++c)
                            for (int p = 0; p < 128 && k < kMaxEvents - keptIn; ++p)
                                if (got_[c][p]) instEv_[k++] = {0, uint8_t(0x80 | c), uint8_t(p), 0, 0}, got_[c][p] = 0;
                        if (k > 0) {
                            int over = std::max(0, k + nev - kMaxEvents);  // events of the block that can't come
                            const int ctrlIn = nev - keptIn - onsIn;
                            int skipCtrl = std::min(over, ctrlIn), skipOn = over - skipCtrl;
                            for (int i = 0; i < nev && k < kMaxEvents; ++i) {
                                if (!keeps(ev[i]) && !isOn(ev[i]) && skipCtrl > 0) { --skipCtrl; continue; }
                                if (isOn(ev[i]) && skipOn > 0) { --skipOn; continue; }
                                instEv_[k++] = ev[i];
                            }
                            ev = instEv_, nev = k;
                        }
                    }
                    const double p0 = threadCpuMs(), w0 = nowMs();
                    busy_.store(s.get(), std::memory_order_release);
                    const bool ok = processSlot(*s, left, right, h.frames, time, blockNo_, ev, nev, slotSide);
                    if (atEnd)  // what the instrument got, for letting go of it when the note path changes
                        for (int i = 0; i < nev; ++i) {
                            const int kind = ev[i].status & 0xF0, c = ev[i].status & 0x0F, p = ev[i].data1 & 0x7F;
                            if (kind == 0x90 && ev[i].data2 > 0) got_[c][p] = 1;
                            else if (kind == 0x80 || kind == 0x90) got_[c][p] = 0;
                            else if (kind == 0xB0 && (p == 120 || p == 123)) std::fill(got_[c], got_[c] + 128, uint8_t(0));
                        }
                    if (warming) s->warm -= h.frames;
                    if (s->plugin->mods() > 0) {  // a device's modulation, for the knobs it moves
                        s->modSteps = s->plugin->modOut(&s->modVals[0][0], kMaxMods, kModSteps);
                        s->ranAt = blockNo_;
                    }
                    if (passes && on == 1 && !s->stopped.load(std::memory_order_relaxed)) {
                        nNotes = s->plugin->midiOut(devNotes_[flip], kMaxEvents);
                        notesNow = devNotes_[flip];
                        flip ^= 1;
                    }
                    busy_.store(nullptr, std::memory_order_release);
                    addMs(s->busyMs, threadCpuMs() - p0);
                    // Wall time: a plug-in in a helper process spends its time there, not on this thread.
                    const double took = nowMs() - w0;
                    if (took > s->worstMs.load(std::memory_order_relaxed)) s->worstMs.store(took, std::memory_order_relaxed);
                    // NaN, infinity, denormals and what it didn't write: 0 (recs 22).
                    const daw::Sanitized clean = daw::sanitize(left, right, size_t(h.frames));
                    if (clean.unwritten) s->unwrittenBlocks.fetch_add(1, std::memory_order_relaxed);
                    if (clean.bad) {
                        s->nanBlocks.fetch_add(1, std::memory_order_relaxed);
                        if (ok && ++s->nanRun >= Slot::kNanBlocksToStop && !s->stopped.load(std::memory_order_relaxed)) {
                            std::snprintf(s->why, sizeof s->why, "%s", "its output wasn't numbers (NaN) block after block");
                            s->stopped.store(true, std::memory_order_release);
                            stopped = true;
                            ++stops_;
                        }
                    } else {
                        s->nanRun = 0;
                    }
                    if (!ok) {
                        // Its output isn't used: the dry signal, lined up as bypass has it.
                        for (int c = 0; c < 2; ++c) std::memcpy(ch[c], s->dry[c].data(), size_t(h.frames) * sizeof(float));
                        if (++s->fails >= Slot::kFailsToStop) {
                            const char* f = s->plugin->failure();
                            std::snprintf(s->why, sizeof s->why, "%s", f && *f ? f : "it reported an error while processing audio");
                            s->stopped.store(true, std::memory_order_release);
                            stopped = true;  // this block too: a render must not send it as the dry signal
                            ++stops_;
                        }
                    } else {
                        s->fails = 0;
                    }
                    // A tail (reverb, delay) keeps it awake until it has died away.
                    s->quiet = silentIn && peak(left, right, h.frames) < kSilence ? s->quiet + h.frames : 0;
                }
                if (float raw; s->metered.load(std::memory_order_relaxed) && s->plugin->meter(raw)) gr = raw;
                if (s->mix != 1 || target != 1) {  // fading on or off
                    float m = s->mix;
                    for (int i = 0; i < h.frames; ++i) {
                        m = target > m ? std::min(target, m + step) : std::max(target, m - step);
                        for (int c = 0; c < 2; ++c) ch[c][i] = s->dry[c][size_t(i)] + (ch[c][i] - s->dry[c][size_t(i)]) * m;
                    }
                    s->mix = m;
                }
                if (s->mix > 0) s->waking = false;
            }
            if (s->metered.load(std::memory_order_relaxed)) {
                // After the fade, so a switched-off device reads in = out. Its
                // dry copy is already delayed to line up with what comes out.
                Slot::Level l{};  // (the band arrays too: the ring copies whole entries, spectrum or not)
                l.epoch = h.epoch;
                l.pos = h.pos - upTo;
                l.frames = h.frames;
                l.in = peak(s->dry[0].data(), s->dry[1].data(), h.frames);
                l.out = peak(left, right, h.frames);
                l.gr = gr;
                l.corr = NAN;
                l.nShown = uint8_t(std::clamp(s->plugin->shown(l.shown, 16), 0, 16));
                l.nTaps = uint8_t(std::clamp(s->plugin->taps(l.taps, 240), 0, 240));
                if (s->stereoOn.load(std::memory_order_relaxed)) {
                    double lr = 0, ll = 0, rr = 0;
                    for (int n = 0; n < h.frames; n++) { lr += left[n] * right[n]; ll += left[n] * left[n]; rr += right[n] * right[n]; }
                    if (ll > 1e-9 && rr > 1e-9) l.corr = static_cast<float>(lr / std::sqrt(ll * rr));
                }
                Spectrum* an = s->spectrumOn.load(std::memory_order_relaxed) ? s->analyser.load(std::memory_order_acquire) : nullptr;
                if (an) {
                    an->feed(s->dry[0].data(), s->dry[1].data(), left, right, h.frames, l.bandsIn, l.bandsOut);
                    l.spectrum = true;
                }
                const uint32_t w = s->levelsW.load(std::memory_order_relaxed);
                if (w - s->levelsR.load(std::memory_order_acquire) < s->levels.size()) {
                    s->levels[w % s->levels.size()] = l;
                    s->levelsW.store(w + 1, std::memory_order_release);
                }
            }
        }
        latency = epochLatency_;
        nextIn_ += h.frames;  // under the lock, as playLive's blocks
        if (monitor) return;  // playLive mixes it in itself
        outTail_.store(true, std::memory_order_release);  // set under the lock, so playLive sees it
    }
    struct TailDone {
        std::atomic<bool>& f;
        ~TailDone() { f.store(false, std::memory_order_release); }
    } tailDone{outTail_};
    // A render chain (an export, Commit) with a plug-in that stopped working
    // sends nothing more: the page fails it, naming the plug-in, rather than
    // finish a file without it.
    if (!live_ && stopped) return;

    // Output frame i belongs to stream position pos + i - latency. Frames
    // before the epoch's start are the chain filling up: dropped.
    const int32_t outStart = h.pos - latency;
    addMs(busyMs_, threadCpuMs() - t0);
    addMs(audioMs_, h.frames * 1000.0 / rate_);
    if (realign && outStart < nextOut_) {
        // Later than before: positions already sent come round again. The
        // last of them go out again, crossfaded into the new alignment.
        const int f = std::min({kFade, kept_, nextOut_ - outStart});
        xfTo_ = nextOut_;
        xfFrom_ = nextOut_ - f;
        for (int c = 0; c < 2; ++c) {
            std::memcpy(xf_[c], last_[c] + kFade - f, size_t(f) * sizeof(float));
            std::memmove(last_[c] + f, last_[c], size_t(kFade - f) * sizeof(float));
        }
        kept_ -= f;
        nextOut_ = xfFrom_;
        fadeFrom_ = INT32_MIN;
    } else if (realign && outStart > nextOut_) {
        // Earlier than before: nothing comes out for the positions in
        // between. What went out last fades out, then silence up to here.
        const int f = std::min(kFade, kept_);
        float l[kFade], r[kFade];
        for (int i = 0; i < f; ++i) {
            const float g = float(f - 1 - i) / float(f);
            l[i] = last_[0][kFade - f + i] * g;
            r[i] = last_[1][kFade - f + i] * g;
        }
        if (f > 0) sendOut(h, nextOut_ - f, f, l, r);
        static const float zeros[kRecFrames] = {};
        for (int32_t p = nextOut_; p < outStart;) {
            const int n = int(std::min<int32_t>(kRecFrames, outStart - p));
            sendOut(h, p, n, zeros, zeros);
            p += n;
        }
        nextOut_ = xfFrom_ = xfTo_ = fadeFrom_ = outStart;
        kept_ = 0;
    }
    const int skip = int(std::clamp<int64_t>(int64_t(std::max(nextOut_, base_)) - outStart, 0, h.frames));
    if (skip >= h.frames) return;
    const int n = h.frames - skip;
    float* l = left + skip;
    float* r = right + skip;
    const int32_t at = outStart + skip;
    for (int i = 0; i < n; ++i) {
        const int32_t p = at + i;
        if (p < xfTo_) {
            const float g = float(p - xfFrom_ + 1) / float(xfTo_ - xfFrom_ + 1);
            l[i] = xf_[0][p - xfFrom_] + (l[i] - xf_[0][p - xfFrom_]) * g;
            r[i] = xf_[1][p - xfFrom_] + (r[i] - xf_[1][p - xfFrom_]) * g;
        } else if (int64_t(p) - fadeFrom_ < kFade) {
            const float g = float(int64_t(p) - fadeFrom_ + 1) / float(kFade + 1);
            l[i] *= g;
            r[i] *= g;
        } else {
            break;
        }
    }
    // Keep the last kFade frames sent, for the next latency change.
    const int k = std::min(n, kFade);
    for (int c = 0; c < 2; ++c) {
        const float* src = (c == 0 ? l : r) + n - k;
        std::memmove(last_[c], last_[c] + k, size_t(kFade - k) * sizeof(float));
        std::memcpy(last_[c] + kFade - k, src, size_t(k) * sizeof(float));
    }
    kept_ = std::min(kFade, kept_ + n);
    nextOut_ = at + n;
    sendOut(h, at, n, l, r);
}

void Chain::sendOut(const BlockHeader& h, int32_t pos, int frames, const float* left, const float* right) {
    if (tInChainCycle) {
        // Inside the interface's cycle: no allocation, no locks. The chain's
        // thread sends it on (drainOut).
        for (int done = 0; done < frames;) {
            const uint32_t w = outW_.load(std::memory_order_relaxed);
            if (w - outR_.load(std::memory_order_acquire) >= uint32_t(kOutRecs)) {
                missed_.fetch_add(1, std::memory_order_relaxed);
                return;
            }
            Rec& r = out_[w % kOutRecs];
            const int n = std::min(kRecFrames, frames - done);
            r.h = h;
            if (gapOut_) r.h.flags |= kGap, gapOut_ = false;
            r.h.pos = pos + done;
            r.h.frames = n;
            std::memcpy(r.left, left + done, size_t(n) * sizeof(float));
            std::memcpy(r.right, right + done, size_t(n) * sizeof(float));
            outW_.store(w + 1, std::memory_order_release);
            done += n;
        }
        return;
    }
    // One buffer, used again for every block (a tap reads it in place; the page's connection gets a copy it keeps).
    std::vector<uint8_t>& out = outBuf_;
    out.resize(sizeof h + size_t(frames) * 2 * sizeof(float));
    BlockHeader o = h;
    o.type = kAudioOut;
    if (gapOut_) o.flags |= kGap, gapOut_ = false;
    o.pos = pos;
    o.frames = frames;
    std::memcpy(out.data(), &o, sizeof o);
    std::memcpy(out.data() + sizeof o, left, size_t(frames) * sizeof(float));
    std::memcpy(out.data() + sizeof o + size_t(frames) * sizeof(float), right, size_t(frames) * sizeof(float));
    std::shared_ptr<const Tap> tap;  // a count, no allocation: an old tap goes as soon as setTap drops it
    {
        std::lock_guard<std::mutex> l(tapMutex_);  // never held for long: setTap swaps a pointer under it
        tap = tap_;
    }
    if (tap) (*tap)(out);
    else send_(out);
}

void Chain::setTap(std::shared_ptr<const Tap> tap) {
    {
        std::lock_guard<std::mutex> l(tapMutex_);
        tap_ = std::move(tap);
    }
    updateCycled();
    refreshLatency();
}

// ---------- Inside the audio interface's cycle (Host.h Cycler) ----------

void Chain::updateCycled() {
    std::lock_guard<std::mutex> lock(slotsMutex_);
    updateCycledLocked();
}

void Chain::updateCycledLocked() {
    bool tap;
    {
        std::lock_guard<std::mutex> l(tapMutex_);  // (taken after slotsMutex_ here, never the other way)
        tap = tap_ != nullptr;
    }
    std::shared_ptr<Cycler> cy;
    if (live_ && tap)
        for (auto& s : slots_)
            if ((cy = s->plugin->cycler())) break;
    cycler_ = cy;
    if (cy && !in_) {
        in_ = std::make_unique<Rec[]>(kInRecs);
        out_ = std::make_unique<Rec[]>(kOutRecs);
    }
    cycled_.store(cy != nullptr);
    for (auto& s : slots_)
        if (s->plugin->cycler()) s->plugin->setCycled(cy != nullptr);
}

void Chain::processHere(const BlockHeader& h0, float* left, float* right, int from, int n) {
    if (n <= 0) return;
    BlockHeader h = h0;
    h.pos += from;
    h.frames = n;
    shiftBlock(h, from, rate_);
    for (const auto& s : slots())
        if (!s->bypass.load(std::memory_order_relaxed) && !s->stopped.load(std::memory_order_relaxed))
            s->plugin->pace(h.epoch, h.pos, h.frames, live_);
    processBlock(h, left + from, right + from, false);
}

void Chain::handleCycled(std::vector<uint8_t>& block) {
    BlockHeader h;
    if (block.size() < sizeof h) return;
    std::memcpy(&h, block.data(), sizeof h);
    // A sidechain (channels 4) isn't heard through outboard gear's cycles: the track's own two go on.
    if (h.type != kAudioIn || (h.channels != 2 && h.channels != 4) || h.frames <= 0 || h.frames > kMaxFrames ||
        block.size() != sizeof h + size_t(h.frames) * h.channels * sizeof(float))
        return;
    h.channels = 2;
    float* left = reinterpret_cast<float*>(block.data() + sizeof h);
    float* right = left + h.frames;
    if (h.epoch != threadEpoch_ || h.pos != threadNext_) {
        // Play, a locate or a loop that starts again: what's queued is the old
        // stream's. A new epoch's pre-roll goes without the gear; a block that
        // doesn't follow on (some were too late) goes on the air at once.
        stopCycling(false);
        airFrom_ = h.epoch != threadEpoch_ ? h.pos + kPreroll : h.pos;
        threadEpoch_ = h.epoch;
        airBase_ = INT64_MIN;
    }
    threadNext_ = h.pos + h.frames;
    int from = 0;
    if (!attached_) {
        from = int(std::clamp<int64_t>(int64_t(airFrom_) - h.pos, 0, h.frames));
        processHere(h, left, right, 0, from);
        if (from == h.frames) return;
        if (!startCycling()) return processHere(h, left, right, from, h.frames - from);  // no interface: as before it opened
    }
    if (!enqueue(h, left, right, from, h.frames - from)) {
        // The cycles fell this far behind (they stopped): on here.
        stopCycling(true);
        processHere(h, left, right, from, h.frames - from);
    }
}

bool Chain::startCycling() {
    if (attached_) return true;
    std::shared_ptr<Cycler> cy;
    {
        std::lock_guard<std::mutex> lock(slotsMutex_);
        cy = cycler_;
    }
    if (!cy || !cy->running()) return false;
    attachedTo_ = cy;
    attached_ = cy->attach(this);
    return attached_;
}

void Chain::stopCycling(bool keep) {
    if (attached_) {
        attachedTo_->detach(this);
        attached_ = false;
        attachedTo_.reset();
    }
    drainOut();
    if (!in_) return;
    // Detached: this thread has the records now.
    for (uint32_t r = inR_.load(); r != inW_.load(); ++r) {
        Rec& rec = in_[r % kInRecs];
        if (keep) processHere(rec.h, rec.left, rec.right, rec.used, rec.h.frames - rec.used);
    }
    inR_.store(inW_.load());
    drainOut();
}

void Chain::drainOut() {
    if (!out_) return;
    for (uint32_t r = outR_.load(std::memory_order_relaxed); r != outW_.load(std::memory_order_acquire); ++r) {
        const Rec& rec = out_[r % kOutRecs];
        sendOut(rec.h, rec.h.pos, rec.h.frames, rec.left, rec.right);
        outR_.store(r + 1, std::memory_order_release);
    }
}

bool Chain::enqueue(const BlockHeader& h, const float* left, const float* right, int from, int n) {
    // Room for the whole range first (the cycles only free records): none of it is published unless all
    // of it fits, so a caller that gets false still has every frame of it to process itself.
    const uint32_t need = uint32_t((std::max(n, 0) + kRecFrames - 1) / kRecFrames);
    if (inW_.load(std::memory_order_relaxed) - inR_.load(std::memory_order_acquire) + need > uint32_t(kInRecs)) return false;
    for (int done = 0; done < n;) {
        const uint32_t w = inW_.load(std::memory_order_relaxed);
        if (w - inR_.load(std::memory_order_acquire) >= uint32_t(kInRecs)) return false;
        Rec& r = in_[w % kInRecs];
        const int k = std::min(kRecFrames, n - done);
        r.h = h;
        r.h.pos = h.pos + from + done;
        r.h.frames = k;
        shiftBlock(r.h, from + done, rate_);
        r.used = 0;
        std::memcpy(r.left, left + from + done, size_t(k) * sizeof(float));
        std::memcpy(r.right, right + from + done, size_t(k) * sizeof(float));
        inW_.store(w + 1, std::memory_order_release);
        done += k;
    }
    return true;
}

// Each cycle takes the positions due now (one cycle's worth from where the
// epoch went on the air) and runs the whole chain on them with tCycleIo set,
// so gear sends into this cycle and reads what came back into it. Positions a
// cycle passed without running (the slot lock was busy) run first without
// the gear: later positions stay where they belong.
void Chain::cycle(int64_t io, int frames) {
    const auto front = [this]() -> Rec* {
        const uint32_t r = inR_.load(std::memory_order_relaxed);
        return r == inW_.load(std::memory_order_acquire) ? nullptr : &in_[r % kInRecs];
    };
    Rec* f = front();
    if (!f) return;
    std::unique_lock<std::mutex> lock(slotsMutex_, std::try_to_lock);
    for (int i = 0; !lock && i < 64; ++i) {
        std::this_thread::yield();
        if (lock.try_lock()) break;
    }
    if (!lock) {
        missed_.fetch_add(1, std::memory_order_relaxed);
        return;
    }
    tInChainCycle = true;
    if (airBase_ == INT64_MIN) airBase_ = io - (f->h.pos + f->used);
    const int64_t due = io - airBase_;
    for (int budget = kMaxFrames; budget > 0 && (f = front()) && f->h.pos + f->used < due;) {
        const int n = int(std::min<int64_t>({due - (f->h.pos + f->used), int64_t(f->h.frames - f->used), int64_t(budget)}));
        piece(n, INT64_MIN);
        budget -= n;
    }
    while ((f = front())) {
        const int64_t off = f->h.pos + f->used - due;
        if (off < 0 || off >= frames) break;
        piece(int(std::min<int64_t>(frames - off, f->h.frames - f->used)), io + off);
    }
    tCycleIo = INT64_MIN;
    tInChainCycle = false;
}

void Chain::piece(int n, int64_t io) {
    Rec& r = in_[inR_.load(std::memory_order_relaxed) % kInRecs];
    BlockHeader h = r.h;
    h.pos += r.used;
    h.frames = n;
    shiftBlock(h, r.used, rate_);
    std::memcpy(scratch_[0], r.left + r.used, size_t(n) * sizeof(float));
    std::memcpy(scratch_[1], r.right + r.used, size_t(n) * sizeof(float));
    tCycleIo = io;
    for (const auto& s : slots_)  // slotsMutex_ is held
        if (!s->bypass.load(std::memory_order_relaxed) && !s->stopped.load(std::memory_order_relaxed))
            s->plugin->pace(h.epoch, h.pos, h.frames, live_);
    processBlock(h, scratch_[0], scratch_[1], true);
    r.used += n;
    if (r.used >= r.h.frames) inR_.store(inR_.load(std::memory_order_relaxed) + 1, std::memory_order_release);
}

}  // namespace bridge
