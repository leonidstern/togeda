#include "daw/stream.h"

#include <algorithm>
#include <cmath>
#include <random>

#include "signalsmith-stretch.h"

namespace daw {

namespace {

using Stretch = signalsmith::stretch::SignalsmithStretch<float, std::mt19937>;

// inputs[channel][index] over a planar source from source frame `at`, silent
// outside the file; `channel` >= 0 reads only that channel.
struct In {
    const Source* s;
    int channel;
    int64_t at;
    struct Ch {
        const float* d;
        int64_t frames, at;
        float operator[](int i) const {
            const int64_t f = at + i;
            return f >= 0 && f < frames ? d[f] : 0.0f;
        }
    };
    Ch operator[](int c) const {
        const int ch = channel >= 0 ? channel : c;
        return {s->data + int64_t(ch) * s->frames, s->frames, at};
    }
};

// Source frame heard at render frame `out` (past either end: the nearest
// segment's slope), and that segment's speed.
double srcAt(const std::vector<double>& map, double out, double* speed = nullptr) {
    const size_t n = map.size() / 2;
    size_t i = 1;
    while (i + 1 < n && map[2 * i] <= out) ++i;
    const double o0 = map[2 * (i - 1)], s0 = map[2 * (i - 1) + 1], o1 = map[2 * i], s1 = map[2 * i + 1];
    const double k = (s1 - s0) / (o1 - o0);
    if (speed) *speed = k;
    return s0 + (out - o0) * k;
}

}  // namespace

struct WarpStreams::Slot {
    std::atomic<StreamPlan*> want{nullptr};  // main thread writes
    std::atomic<StreamPlan*> used{nullptr};  // the worker's: the plan it reads
    // The ring holds render frames [start, end); empty when end <= start.
    std::atomic<int64_t> start{0};
    std::atomic<int64_t> end{0};
    std::atomic<int64_t> fadeFrom{0};
    // A seqlock over a jump (the ring starts at another place): odd while the
    // worker moves it, +2 after. A reader that began before a jump rejects
    // its copy, whatever frames the worker has written into the ring since.
    std::atomic<uint64_t> gen{0};
    std::atomic<int> done{0};
    // Worker only.
    std::unique_ptr<Stretch> stretch;
    int channels = 0;
    uint64_t core = 0;
    int64_t inPos = 0;   // next source frame to feed
    int64_t outIdx = 0;  // the stretcher's next output frame; it plays render frame outIdx - outputLatency
    std::vector<float> l, r;
    // Atomic samples (relaxed, plain moves in practice): the audio thread
    // may copy a frame while the worker writes it; whether the copy is good
    // is decided afterwards (gen, start), never by the value.
    std::atomic<float> ring[kRing * 2] = {};
};

WarpStreams::WarpStreams(int rate) : slots_(new Slot[kSlots]), rate_(float(rate > 0 ? rate : 48000)) {}

WarpStreams::~WarpStreams() {
    for (int i = 0; i < kSlots; ++i) delete slots_[i].want.load();
    for (StreamPlan* p : retired_) delete p;
}

void WarpStreams::set(int slot, std::unique_ptr<StreamPlan> plan) {
    if (slot < 0 || slot >= kSlots) return;
    collect();
    if (StreamPlan* old = slots_[slot].want.exchange(plan.release(), std::memory_order_seq_cst)) retired_.push_back(old);
    wake.fetch_add(1, std::memory_order_release);
}

bool WarpStreams::done(int slot) const {
    return slot >= 0 && slot < kSlots && slots_[slot].done.load(std::memory_order_acquire) != 0;
}

bool WarpStreams::uses(const float* data) const {
    for (int i = 0; i < kSlots; ++i)
        for (const StreamPlan* p : {slots_[i].want.load(std::memory_order_acquire), slots_[i].used.load(std::memory_order_acquire)})
            if (p && p->src.data == data) return true;
    for (const StreamPlan* p : retired_)
        if (p->src.data == data) return true;
    return false;
}

void WarpStreams::collect() {
    std::erase_if(retired_, [&](StreamPlan* p) {
        for (int i = 0; i < kSlots; ++i)
            if (slots_[i].used.load(std::memory_order_seq_cst) == p || slots_[i].want.load(std::memory_order_seq_cst) == p)
                return false;
        delete p;
        return true;
    });
}

int WarpStreams::fetch(int slot, int64_t from, int n, float* l, float* r, int& first, int64_t& fadeFrom) const DAW_NONBLOCKING {
    if (slot < 0 || slot >= kSlots || n <= 0) return 0;
    const Slot& s = slots_[slot];
    const uint64_t g = s.gen.load(std::memory_order_acquire);
    if (g & 1) return 0;  // the worker is moving the ring
    const int64_t s0 = s.start.load(std::memory_order_acquire);
    const int64_t e = s.end.load(std::memory_order_acquire);
    const int64_t fade = s.fadeFrom.load(std::memory_order_relaxed);
    int64_t a = std::max(from, s0);
    const int64_t b = std::min(from + n, e);
    if (a >= b) return 0;
    for (int64_t f = a; f < b; ++f) {
        const size_t i = size_t(uint64_t(f) % kRing) * 2;
        l[f - from] = s.ring[i].load(std::memory_order_relaxed);
        r[f - from] = s.ring[i + 1].load(std::memory_order_relaxed);
    }
    // The copy counts only if the ring did not jump meanwhile, and for frames
    // the worker didn't overwrite while they were copied.
    std::atomic_thread_fence(std::memory_order_acquire);
    if (s.gen.load(std::memory_order_relaxed) != g) return 0;
    a = std::max(a, s.start.load(std::memory_order_relaxed));
    if (a >= b) return 0;
    first = int(a - from);
    fadeFrom = fade;
    return int(b - a);
}

int WarpStreams::work(int index, int workers) {
    int did = 0;
    for (int i = index; i < kSlots; i += std::max(1, workers)) did = std::max(did, step(slots_[i]));
    return did;
}

// 2 rendered, 1 has a plan with nothing to do now, 0 no plan (or done with it).
int WarpStreams::step(Slot& s) {
    // `used` says which plan this worker may read: the main thread frees a
    // replaced plan only once no slot uses it (collect). Set it, then check
    // the plan is still the wanted one before reading it (seq_cst on both
    // sides, so one of them sees the other).
    StreamPlan* p = s.want.load(std::memory_order_seq_cst);
    if (p != s.used.load(std::memory_order_relaxed)) {
        s.used.store(p, std::memory_order_seq_cst);
        if (s.want.load(std::memory_order_seq_cst) != p) return 2;  // replaced meanwhile: next step
        if (!p || p->core != s.core) {  // other audio: start over
            s.end.store(s.start.load(std::memory_order_relaxed), std::memory_order_release);
            s.core = p ? p->core : 0;
            s.done.store(0, std::memory_order_release);
            if (p) {
                const int ch = p->channel < 0 && p->src.channels >= 2 ? 2 : 1;
                if (!s.stretch || s.channels != ch) {
                    s.stretch = std::make_unique<Stretch>(1);
                    s.stretch->presetDefault(ch, rate_);
                    s.channels = ch;
                }
                s.stretch->setTransposeSemitones(p->transpose);
                s.stretch->setFormantFactor(1, p->formants);
                s.l.assign(size_t(std::max(kBlock, s.stretch->outputLatency())), 0.0f);
                s.r.assign(s.l.size(), 0.0f);
            }
        }
    }
    if (!p || s.done.load(std::memory_order_relaxed) || p->map.size() < 4 || !p->src.data) return 0;
    const StreamPlan& plan = *p;
    auto handBack = [&] {
        s.end.store(s.start.load(std::memory_order_relaxed), std::memory_order_release);
        s.done.store(1, std::memory_order_release);
        return 2;
    };

    // The render frame wanted next: under the playhead, or (while playing)
    // where a span starts within kAhead.
    const int64_t pos = position_.load(std::memory_order_relaxed);
    const bool playing = playing_.load(std::memory_order_relaxed) != 0;
    if (plan.ready && !playing) return handBack();
    int64_t need = -1, lead = 0, soonest = INT64_MAX;
    for (const StreamPlan::Span& sp : plan.spans) {
        if (pos >= sp.start + sp.length) continue;
        if (pos >= sp.start) {
            need = sp.renderAt + (pos - sp.start);
            lead = playing ? kLead : 0;
            break;
        }
        if (playing && sp.start - pos < kAhead && sp.start < soonest) {
            soonest = sp.start;
            need = sp.renderAt;
            lead = std::max<int64_t>(0, kLead - (sp.start - pos));
        }
    }
    if (need < 0) return plan.ready ? handBack() : 1;

    const int64_t renderEnd = std::llround(plan.map[plan.map.size() - 2]);
    const int64_t s0 = s.start.load(std::memory_order_relaxed);
    int64_t e = s.end.load(std::memory_order_relaxed);
    // A jump: before what the ring holds (allowing for the lead a starting
    // stream has), or past it.
    if (e <= s0 || need < s0 - kLead - kBlock || need > e + 2 * kBlock) {
        if (plan.ready) return handBack();
        const int64_t r0 = std::min(need + lead, renderEnd);
        if (r0 >= renderEnd) return 1;
        // Prime as the render does (stretch.cpp stretchMap): seek at r0's
        // source frame, then drop the output latency's pre-roll.
        Stretch& st = *s.stretch;
        st.reset();
        double speed = 1;
        const int64_t at = std::llround(srcAt(plan.map, double(r0), &speed));
        const int inLat = st.inputLatency(), outLat = st.outputLatency();
        st.seek(In{&plan.src, plan.channel, at}, inLat, speed);
        s.inPos = at + inLat;
        s.outIdx = r0;
        const int64_t want = std::llround(srcAt(plan.map, double(r0 + outLat))) + inLat;
        const int n = int(std::max<int64_t>(0, want - s.inPos));
        float* outs[2] = {s.l.data(), s.r.data()};
        st.process(In{&plan.src, plan.channel, s.inPos}, n, outs, outLat);
        s.inPos += n;
        s.outIdx += outLat;
        // The ring jumps to r0, empty until the first block below is written.
        // Readers see it only whole (gen), and drop a copy that began before.
        const uint64_t g = s.gen.load(std::memory_order_relaxed);
        s.gen.store(g + 1, std::memory_order_relaxed);
        std::atomic_thread_fence(std::memory_order_release);  // before every write into the ring from here on
        s.fadeFrom.store(r0, std::memory_order_relaxed);
        s.start.store(r0, std::memory_order_relaxed);
        s.end.store(r0, std::memory_order_relaxed);
        s.gen.store(g + 2, std::memory_order_release);
        e = r0;
    } else if (e >= renderEnd || e - need >= kAhead) {
        return 1;
    }

    // One block at the ring's end.
    Stretch& st = *s.stretch;
    const int outLat = st.outputLatency();
    const int64_t to = s.outIdx + kBlock;
    const int64_t want = std::llround(srcAt(plan.map, double(to))) + st.inputLatency();
    const int n = int(std::max<int64_t>(0, want - s.inPos));
    float* outs[2] = {s.l.data(), s.r.data()};
    st.process(In{&plan.src, plan.channel, s.inPos}, n, outs, kBlock);
    s.inPos += n;
    s.outIdx = to;
    const int64_t first = to - kBlock - outLat;  // render frame of the block's first frame
    if (first != e) return 2;                    // not where the ring ends (can't happen)
    const int64_t last = std::min<int64_t>(e + kBlock, renderEnd);
    if (last - s.start.load(std::memory_order_relaxed) > kRing) {
        s.start.store(last - kRing, std::memory_order_relaxed);
        std::atomic_thread_fence(std::memory_order_release);
    }
    const bool mono = s.channels == 1;
    for (int64_t f = e; f < last; ++f) {
        const size_t k = size_t(f - e), i = size_t(uint64_t(f) % kRing) * 2;
        s.ring[i].store(s.l[k], std::memory_order_relaxed);
        s.ring[i + 1].store(mono ? s.l[k] : s.r[k], std::memory_order_relaxed);
    }
    s.end.store(last, std::memory_order_release);
    return 2;
}

}  // namespace daw
