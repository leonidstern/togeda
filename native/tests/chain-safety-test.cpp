// What a plug-in hands back is made safe (Leo 2026-12-02, recs 22), and a dropout can name the slowest plug-in
// (recs 19), with no window or page:
//
// - daw::sanitize: NaN, infinity, denormals and unwritten samples (daw::kUnwritten) become 0, counted apart.
// - A chain with a plug-in that writes NaN plays 0 there, counts it, and stops it after Slot::kNanBlocksToStop
//   blocks in a row ("Stopped working"); one that leaves its output unwritten plays silence.
// - Chain::slowest names the slot that took longest over one block, then starts again.
// - A MIDI device first in the chain plays into the instrument after it (DEV-12); off, the notes pass it as played.
// - A device's modulation moves another slot's knob from its own value; off or unlinked, the knob goes back (DEV-13).
//
// - Switched on again (bypass, Low Latency) a plug-in is reset and warmed up: no note that ended meanwhile, no
//   audio from before, no gap; a MIDI device switched off mid-note leaves no transposed note on; a jump while
//   playing whose first block came too late resets; a sidechain lines up after plug-ins with latency.
//
//   chain-safety-test
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <limits>
#include <map>
#include <mutex>
#include <thread>
#include <vector>

#include "Chain.h"
#include "DeviceHost.h"
#include "Host.h"
#include "Protocol.h"
#include "Util.h"
#include "daw/sanitize.h"
#include "../services/DropBlame.h"

using namespace bridge;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

// A plug-in that does one thing to every sample it gets.
class Odd final : public Plugin {
public:
    enum Kind { Nan, Unwritten, Slow, Pass };
    explicit Odd(Kind k) : kind_(k) {}
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override {}
    bool process(float* left, float* right, int frames, const BlockTime&) override {
        for (int i = 0; i < frames; ++i) {
            if (kind_ == Nan) left[i] = right[i] = std::numeric_limits<float>::quiet_NaN();
            if (kind_ == Unwritten) std::memcpy(left + i, &daw::kUnwritten, 4), std::memcpy(right + i, &daw::kUnwritten, 4);
        }
        if (kind_ == Slow) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        return true;
    }
    std::vector<ParamInfo> params() override { return {}; }
    void setParam(int, float) override {}
    bool paramValue(int, float&, std::string&) override { return false; }
    std::vector<uint8_t> state() override { return {}; }
    bool setState(const std::vector<uint8_t>&) override { return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}

private:
    Kind kind_;
};

std::shared_ptr<Slot> slotOf(Odd::Kind k, const std::string& name) {
    auto s = std::make_shared<Slot>();
    s->key = s->pluginId = s->name = name;
    s->plugin = std::make_shared<Odd>(k);
    return s;
}

// An instrument that counts the controller messages it gets and its resets (Panic, recs 28).
class Synth final : public Plugin {
public:
    std::atomic<int> cc120{0}, cc123{0}, sustainOff{0}, resets{0}, notes{0}, pitchSum{0}, offs{0};
    std::atomic<int> sustainOn{0};                                    // pedal downs
    std::atomic<int> offsLow[16] = {}, cc123At[16] = {}, sustainOffAt[16] = {};  // by channel: offs of the lowest key, All Notes Off, Sustain off
    std::atomic<int> onsTop[16] = {}, cutTop[16] = {};  // by channel: note ons of the top key (127), and its offs after a second on
    bool instrument() const override { return true; }
    void midi(const MidiEvent* e, int n) override {
        for (int i = 0; i < n; ++i) {
            if ((e[i].status & 0xF0) == 0x90 && e[i].data2) {
                notes++, pitchSum += e[i].data1;
                if (e[i].data1 == 127) onsTop[e[i].status & 0x0F]++;
            }
            if ((e[i].status & 0xF0) == 0x80 || ((e[i].status & 0xF0) == 0x90 && !e[i].data2)) {
                offs++;
                if ((e[i].status & 0xF0) == 0x80 && e[i].data1 == 0) offsLow[e[i].status & 0x0F]++;
                if ((e[i].status & 0xF0) == 0x80 && e[i].data1 == 127 && onsTop[e[i].status & 0x0F] >= 2) cutTop[e[i].status & 0x0F]++;
            }
            if ((e[i].status & 0xF0) != 0xB0) continue;
            if (e[i].data1 == 120) cc120++;
            if (e[i].data1 == 123) cc123++;
            if (e[i].data1 == 123) cc123At[e[i].status & 0x0F]++;
            if (e[i].data1 == 64 && e[i].data2 == 0) sustainOffAt[e[i].status & 0x0F]++;
            if (e[i].data1 == 64 && e[i].data2 == 0) sustainOff++;
            if (e[i].data1 == 64 && e[i].data2 >= 64) sustainOn++;
        }
    }
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override { resets++; }
    bool process(float*, float*, int, const BlockTime&) override { return true; }
    std::vector<ParamInfo> params() override { return {}; }
    void setParam(int, float) override {}
    bool paramValue(int, float&, std::string&) override { return false; }
    std::vector<uint8_t> state() override { return {}; }
    bool setState(const std::vector<uint8_t>&) override { return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}
};

// A plug-in with one knob, `freq`, that keeps what the chain set it to.
class Knob final : public Plugin {
public:
    std::atomic<float> value{0.25f};
    std::atomic<int> sets{0};
    std::atomic<bool> readable{true};  // false: its host can't say where the knob is
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override {}
    bool process(float*, float*, int, const BlockTime&) override { return true; }
    std::vector<ParamInfo> params() override { ParamInfo p; p.index = 0; p.id = "freq"; p.value = value; return {p}; }
    void setParam(int, float v) override { value = v; }
    void automate(int, float v) override { value = v, sets++; }
    bool paramValue(int, float& v, std::string&) override { v = value; return readable; }
    std::vector<uint8_t> state() override { return {}; }
    bool setState(const std::vector<uint8_t>&) override { return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}
};

// Pushes `blocks` blocks of 0.5 through a live chain and gathers what comes out.

// An instrument that sounds while it holds a note and, like Omnisphere, keeps its voices through a reset: only a note
// off or All Notes Off lets go (the stuck note, monkey 2026-12-04).
class Drone final : public Plugin {
public:
    bool on[16][128] = {};
    bool instrument() const override { return true; }
    void midi(const MidiEvent* e, int n) override {
        for (int i = 0; i < n; ++i) {
            const int k = e[i].status & 0xF0, c = e[i].status & 0x0F, p = e[i].data1 & 0x7F;
            if (k == 0x90 && e[i].data2) on[c][p] = true;
            else if (k == 0x80 || k == 0x90) on[c][p] = false;
            else if (k == 0xB0 && (p == 120 || p == 123)) std::fill(on[c], on[c] + 128, false);
        }
    }
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override {}
    bool process(float* l, float* r, int frames, const BlockTime&) override {
        bool any = false;
        for (auto& c : on) for (bool b : c) any = any || b;
        for (int i = 0; i < frames; ++i) { l[i] += any ? 0.25f : 0.0f; r[i] += any ? 0.25f : 0.0f; }
        return true;
    }
    std::vector<ParamInfo> params() override { return {}; }
    void setParam(int, float) override {}
    bool paramValue(int, float&, std::string&) override { return false; }
    std::vector<uint8_t> state() override { return {}; }
    bool setState(const std::vector<uint8_t>&) override { return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}
};

struct Run {
    std::vector<float> out;
    int blocks = 0;
};
Run through(Chain& c, int blocks) {
    auto got = std::make_shared<Run>();
    auto m = std::make_shared<std::mutex>();
    c.setTap(std::make_shared<const Chain::Tap>([got, m](std::vector<uint8_t>& b) {
        BlockHeader h;
        std::memcpy(&h, b.data(), sizeof h);
        const float* l = reinterpret_cast<const float*>(b.data() + sizeof h);
        std::lock_guard<std::mutex> lock(*m);
        got->out.insert(got->out.end(), l, l + h.frames);
        got->blocks++;
    }));
    constexpr int kFrames = 128;
    std::vector<float> l(kFrames, 0.5f), r(kFrames, 0.5f);
    for (int i = 0; i < blocks; ++i) {
        BlockHeader h{};
        h.type = kAudioIn;
        h.channels = 2;
        h.stream = uint16_t(c.stream());
        h.epoch = 1;
        h.pos = i * kFrames;
        h.frames = kFrames;
        h.flags = kPlaying;
        h.sigNum = h.sigDen = 4;
        h.bpm = 120;
        h.sendTime = nowMs();
        c.pushBlock(h, l.data(), r.data(), nullptr);
    }
    for (int t = 0; t < 400; ++t) {
        {
            std::lock_guard<std::mutex> lock(*m);
            if (got->blocks >= blocks) break;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    c.setTap(nullptr);
    std::lock_guard<std::mutex> lock(*m);
    return *got;
}

bool allZero(const std::vector<float>& v) {
    for (float x : v)
        if (x != 0.0f) return false;
    return !v.empty();
}


// ---- driving a chain block by block, its output kept by stream position ----
struct ByPos {
    std::mutex m;
    std::map<int32_t, float> left;
};
std::shared_ptr<ByPos> tapByPos(Chain& c) {
    auto o = std::make_shared<ByPos>();
    c.setTap(std::make_shared<const Chain::Tap>([o](std::vector<uint8_t>& b) {
        BlockHeader h;
        std::memcpy(&h, b.data(), sizeof h);
        const float* l = reinterpret_cast<const float*>(b.data() + sizeof h);
        std::lock_guard<std::mutex> lock(o->m);
        for (int i = 0; i < h.frames; ++i) o->left[h.pos + i] = l[i];
    }));
    return o;
}
// Peak and lowest |sample| of what came out at positions [from, to). Any position missing (or an empty range)
// gives NaNs, which fail every comparison: a silence check and a sound check alike.
std::pair<float, float> span(ByPos& o, int32_t from, int32_t to) {
    std::lock_guard<std::mutex> lock(o.m);
    float hi = 0, lo = 1e9f;
    int32_t n = 0;
    for (auto it = o.left.lower_bound(from); it != o.left.end() && it->first < to; ++it, ++n)
        hi = std::max(hi, std::fabs(it->second)), lo = std::min(lo, std::fabs(it->second));
    if (to <= from || n != to - from) return {std::nanf(""), std::nanf("")};
    return {hi, lo};
}
constexpr int kBlock = 1024;
void pushOne(Chain& c, int epoch, int32_t pos, float value, std::vector<MidiEvent> ev = {}, int flags = kPlaying,
             const float* side = nullptr) {
    std::vector<float> a(kBlock, value);
    BlockHeader h{};
    h.type = kAudioIn;
    h.channels = 2;
    h.epoch = epoch;
    h.pos = pos;
    h.frames = kBlock;
    h.flags = flags;
    h.sigNum = h.sigDen = 4;
    h.bpm = 120;
    h.events = int(ev.size());
    c.pushBlock(h, a.data(), a.data(), ev.empty() ? nullptr : ev.data(), side, side);
}
// One block in; back once the chain processed it.
void feedOne(Chain& c, int epoch, int32_t pos, float value, std::vector<MidiEvent> ev = {}, int flags = kPlaying,
             const float* side = nullptr) {
    pushOne(c, epoch, pos, value, std::move(ev), flags, side);
    for (int t = 0; t < 4000 && c.backlog() > 0; ++t) std::this_thread::sleep_for(std::chrono::microseconds(250));
    std::this_thread::sleep_for(std::chrono::milliseconds(2));
}
std::shared_ptr<Slot> testSlot(const std::string& id, const std::string& name) {
    static auto host = makeTestHost();
    auto s = std::make_shared<Slot>();
    s->key = s->pluginId = s->name = name;
    host->create(id, 48000, kMaxFrames, [&](std::unique_ptr<Plugin> p, std::string) { s->plugin = std::move(p); });
    return s;
}
std::shared_ptr<Slot> slotFor(std::shared_ptr<Plugin> p, const std::string& name) {
    auto s = std::make_shared<Slot>();
    s->key = s->pluginId = s->name = name;
    s->plugin = std::move(p);
    return s;
}
// A MIDI effect that passes every note two semitones up.
class UpTwo final : public Plugin {
public:
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override {}
    bool midiEffect() const override { return true; }
    void midi(const MidiEvent* e, int n) override {
        n_ = 0;
        for (int i = 0; i < n && n_ < 64; ++i) {
            buf_[n_] = e[i];
            if ((e[i].status & 0xE0) == 0x80) buf_[n_].data1 = uint8_t(e[i].data1 + 2);
            ++n_;
        }
    }
    int midiOut(MidiEvent* out, int max) override {
        const int k = std::min(n_, max);
        std::memcpy(out, buf_, size_t(k) * sizeof(MidiEvent));
        n_ = 0;
        return k;
    }
    bool process(float*, float*, int, const BlockTime&) override { return true; }
    std::vector<ParamInfo> params() override { return {}; }
    void setParam(int, float) override {}
    bool paramValue(int, float&, std::string&) override { return false; }
    std::vector<uint8_t> state() override { return {}; }
    bool setState(const std::vector<uint8_t>&) override { return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}

private:
    MidiEvent buf_[64] = {};
    int n_ = 0;
};
// An effect that stalls one block for `stallMs` (an overload), or notes where its sidechain and its input first
// went over 0.5.
class Probe final : public Plugin {
public:
    std::atomic<int> stallMs{0};
    int64_t mainAt = -1, sideAt = -1, seen = 0;
    const float* sl = nullptr;
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override {}
    bool maySleep() const override { return false; }
    void sidechain(const float* l, const float*) override { sl = l; }
    bool process(float* left, float*, int frames, const BlockTime&) override {
        if (int ms = stallMs.exchange(0)) std::this_thread::sleep_for(std::chrono::milliseconds(ms));
        for (int i = 0; i < frames; ++i) {
            if (mainAt < 0 && left[i] > 0.5f) mainAt = seen + i;
            if (sl && sideAt < 0 && sl[i] > 0.5f) sideAt = seen + i;
        }
        seen += frames;
        sl = nullptr;
        return true;
    }
    std::vector<ParamInfo> params() override { return {}; }
    void setParam(int, float) override {}
    bool paramValue(int, float&, std::string&) override { return false; }
    std::vector<uint8_t> state() override { return {}; }
    bool setState(const std::vector<uint8_t>&) override { return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}
};

}  // namespace

int main() {
    // ---- sanitize ----
    {
        float b[8] = {1.0f, std::numeric_limits<float>::quiet_NaN(), std::numeric_limits<float>::infinity(), -std::numeric_limits<float>::infinity(),
                      1e-40f, -0.25f, 0, 0};
        std::memcpy(b + 6, &daw::kUnwritten, 4);
        b[7] = -0.0f;
        const daw::Sanitized s = daw::sanitize(b, 8);
        expect(s.bad == 3, "NaN and both infinities counted as bad");
        expect(s.unwritten == 1, "an unwritten sample counted apart");
        expect(b[0] == 1.0f && b[5] == -0.25f, "numbers stay as they were");
        expect(b[1] == 0 && b[2] == 0 && b[3] == 0 && b[4] == 0 && b[6] == 0, "NaN, infinity, a denormal and unwritten are 0");
        float m[300];
        daw::markUnwritten(m, 300);
        const daw::Sanitized u = daw::sanitize(m, 300);
        expect(u.unwritten == 300 && u.bad == 0, "a block marked unwritten is all unwritten, none bad");
    }
    // ---- a chain with a plug-in that writes NaN ----
    {
        Chain c(1, 48000, [](std::vector<uint8_t>) {});
        auto s = slotOf(Odd::Nan, "Bad Filter");
        c.setSlots({s});
        c.refreshLatency();
        const Run r = through(c, Slot::kNanBlocksToStop - 1);
        expect(allZero(r.out), "NaN out of a plug-in plays as 0");
        expect(s->nanBlocks.load() == uint32_t(Slot::kNanBlocksToStop - 1), "each block with NaN counted");
        expect(!s->stopped.load(), "not stopped before kNanBlocksToStop blocks in a row");
        const Run r2 = through(c, 2);
        expect(s->stopped.load(), "stopped after kNanBlocksToStop blocks in a row");
        expect(std::string(s->why).find("NaN") != std::string::npos, std::string("why says so: ") + s->why);
        expect(c.takeStops(), "the chain tells Bridge a slot stopped");
        // Stopped: its dry signal again (0.5 in, 0.5 out).
        bool dry = !r2.out.empty() && r2.out.back() == 0.5f;
        expect(dry, "once stopped the track plays dry");
    }
    // ---- a plug-in that leaves its output unwritten ----
    {
        Chain c(2, 48000, [](std::vector<uint8_t>) {});
        auto s = slotOf(Odd::Unwritten, "Lazy Synth");
        c.setSlots({s});
        c.refreshLatency();
        const Run r = through(c, 12);
        expect(allZero(r.out), "unwritten output plays silence");
        expect(s->unwrittenBlocks.load() == 12 && s->nanBlocks.load() == 0, "counted as unwritten, not NaN");
        expect(!s->stopped.load(), "an unwritten block doesn't stop it");
    }
    // ---- the slowest plug-in, for naming a dropout ----
    {
        Chain c(3, 48000, [](std::vector<uint8_t>) {});
        c.setSlots({slotOf(Odd::Pass, "Quick EQ"), slotOf(Odd::Slow, "Heavy Reverb")});
        c.refreshLatency();
        (void)through(c, 3);
        const auto [name, ms] = c.slowest();
        expect(name == "Heavy Reverb" && ms >= 4.0, "the slowest is named: " + name + " " + std::to_string(ms) + " ms");
        expect(c.slowest().first.empty(), "and the count starts again");
    }
    // ---- Panic: every note let go of, every tail cut (recs 28) ----
    {
        Chain c(4, 48000, [](std::vector<uint8_t>) {});
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({s});
        c.refreshLatency();
        const uint8_t on[3] = {0x90, 60, 100};
        (void)through(c, 1);
        c.liveMidi(on, 3);  // played with the next block (blocks came a moment ago)
        const int before = synth->resets.load();
        (void)through(c, 1);  // a block from the start again: one reset of its own
        const int plain = synth->resets.load() - before;
        c.liveMidi(on, 3);  // queued, then let go of by Panic
        c.panic();
        (void)through(c, 1);
        expect(synth->notes.load() == 1, "a note queued before Panic never plays (" + std::to_string(synth->notes.load()) + " played, the one before it)");
        expect(synth->cc120.load() == 16 && synth->cc123.load() == 16 && synth->sustainOff.load() == 16,
               "the instrument gets All Sound Off, All Notes Off and Sustain off on all 16 channels");
        expect(synth->resets.load() - before - plain == plain + 1 && c.panics() == 1, "and every plug-in is reset once more (tails cut)");
    }
    // ---- Stop mid-note, then the chain runs again: the instrument lets go (monkey 2026-12-04) ----
    // Leo 2026-12-04: Sub's long MIDI note sounded on for ever when he clicked Sub's lane while stopped. Stop left
    // the note on in Omnisphere; the next block (played live on the selected track) reset the chain, and a reset
    // doesn't make an instrument let go.
    {
        Chain c(9, 48000, [](std::vector<uint8_t>) {});
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({s});
        c.refreshLatency();
        std::vector<float> l(128, 0.0f), r(128, 0.0f);
        auto done = std::make_shared<std::atomic<int>>(0);
        c.setTap(std::make_shared<const Chain::Tap>([done](std::vector<uint8_t>&) { (*done)++; }));
        const auto block = [&](int32_t epoch, int64_t pos, uint32_t flags, const MidiEvent* ev, int n) {
            BlockHeader h{};
            h.type = kAudioIn;
            h.channels = 2;
            h.stream = uint16_t(c.stream());
            h.epoch = epoch;
            h.pos = pos;
            h.frames = 128;
            h.flags = flags;
            h.sigNum = h.sigDen = 4;
            h.bpm = 120;
            h.sendTime = nowMs();
            h.events = n;
            const int before = done->load();
            c.pushBlock(h, l.data(), r.data(), ev);
            for (int t = 0; t < 400 && done->load() == before; ++t) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        };
        const MidiEvent on[2] = {{0, 0x90, 36, 100, 0}, {0, 0x91, 48, 90, 0}};
        block(1, 0, kPlaying, on, 2);  // a long note starts (and one on channel 2)
        block(1, 128, kPlaying, nullptr, 0);
        expect(synth->notes.load() == 2 && synth->offs.load() == 0, "the notes start and nothing lets go yet");
        block(2, 0, kPlaying | kSoft, nullptr, 0);  // a loop jump while playing keeps them (a new stream starts at 0)
        expect(synth->offs.load() == 0, "a soft jump keeps the held notes on");
        // Stopped: the blocks end with the notes still on. Then the chain runs again from elsewhere.
        block(3, 0, 0, nullptr, 0);
        expect(synth->offs.load() == 2 && c.letGos() == 1, "a reset sends a note off for each held note (" + std::to_string(synth->offs.load()) + ")");
        expect(synth->sustainOff.load() == 2 && synth->cc123.load() == 2, "and Sustain off and All Notes Off on the channels that held them");
        block(4, 0, 0, nullptr, 0);
        expect(synth->offs.load() == 2 && c.letGos() == 1, "nothing held, nothing more sent");
        c.setTap(nullptr);
    }
    // ---- A note that started while its instrument loaded plays once it is ready (rec 3, Leo 2026-12-05) ----
    // Opening o11 Spot and pressing Play at once, notes that started while their Omnisphere loaded were lost (the Rim
    // hit): the chain hears the blocks while its slots load, but the first instrument to come up didn't chase them.
    {
        Chain c(11, 48000, [](std::vector<uint8_t>) {});
        c.refreshLatency();
        std::vector<float> l(128, 0.0f), r(128, 0.0f);
        auto done = std::make_shared<std::atomic<int>>(0);
        c.setTap(std::make_shared<const Chain::Tap>([done](std::vector<uint8_t>&) { (*done)++; }));
        const auto block = [&](int64_t pos, const MidiEvent* ev, int n) {
            BlockHeader h{};
            h.type = kAudioIn;
            h.channels = 2;
            h.stream = uint16_t(c.stream());
            h.epoch = 1;
            h.pos = pos;
            h.frames = 128;
            h.flags = kPlaying;
            h.sigNum = h.sigDen = 4;
            h.bpm = 120;
            h.sendTime = nowMs();
            h.events = n;
            const int before = done->load();
            c.pushBlock(h, l.data(), r.data(), ev);
            for (int t = 0; t < 400 && done->load() == before; ++t) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        };
        const MidiEvent on[2] = {{0, 0x90, 40, 100, 0}, {0, 0x90, 52, 80, 0}}, off[1] = {{0, 0x80, 52, 0, 0}};
        block(0, on, 2);    // two notes start while the instrument is still loading
        block(128, off, 1);  // one of them ends before it is ready
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({s});  // the instrument is ready
        block(256, nullptr, 0);
        expect(synth->notes.load() == 1 && synth->pitchSum.load() == 40, "the note still held plays when the instrument comes up (" +
                                                                                 std::to_string(synth->notes.load()) + " played)");
        block(384, nullptr, 0);
        expect(synth->notes.load() == 1, "once");
        c.setTap(nullptr);
    }
    // ---- Sound: after Stop mid-note, the track played live while stopped is silent within 50 ms (monkey 2026-12-04) ----
    // What Leo heard: the selected MIDI track, played live while stopped (a controller keeps it awake), sounding the
    // note Stop cut off, until another track was selected.
    {
        Chain c(10, 48000, [](std::vector<uint8_t>) {});
        auto drone = std::make_shared<Drone>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Drone";
        s->plugin = drone;
        c.setSlots({s});
        c.refreshLatency();
        std::vector<float> l(128, 0.0f), r(128, 0.0f);
        auto done = std::make_shared<std::atomic<int>>(0);
        c.setTap(std::make_shared<const Chain::Tap>([done](std::vector<uint8_t>&) { (*done)++; }));
        const MidiEvent on[1] = {{0, 0x90, 36, 100, 0}};
        BlockHeader h{};
        h.type = kAudioIn;
        h.channels = 2;
        h.stream = uint16_t(c.stream());
        h.epoch = 1;
        h.frames = 128;
        h.flags = kPlaying;
        h.sigNum = h.sigDen = 4;
        h.bpm = 120;
        h.sendTime = nowMs();
        h.events = 1;
        c.pushBlock(h, l.data(), r.data(), on);  // playing: the long note starts, then Stop (no more blocks)
        for (int t = 0; t < 400 && done->load() == 0; ++t) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        c.setTap(nullptr);
        const uint8_t cc[3] = {0xB0, 1, 64};  // a controller's knob keeps the selected track's chain awake
        c.liveMidi(cc, 3);
        float bl[128], br[128];
        int ran = 0;
        float late = 0;  // the loudest sample past the first 50 ms
        for (int i = 0; i < 48000 / 128; ++i) {  // a second of stopped cycles
            if (!c.playLive(bl, br, 128)) continue;
            ++ran;
            if (i * 128 >= 2400) for (int k = 0; k < 128; ++k) late = std::max({late, std::fabs(bl[k]), std::fabs(br[k])});
        }
        expect(ran > 0, "the selected track plays live while stopped");
        expect(late == 0.0f, "and is silent within 50 ms: Stop's held note doesn't sound on (" + std::to_string(late) + ")");
    }
    // ---- Sound: a key held while another track is picked (a lane click, a deselect) doesn't sound on (monkey 2026-12-04) ----
    // Stopped, the selected track plays live. A key held while another track's lane is clicked lets go on that track:
    // this one kept the note, frozen, and sounded it again the next time it was selected, for ever.
    {
        Chain c(11, 48000, [](std::vector<uint8_t>) {});
        auto drone = std::make_shared<Drone>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Drone";
        s->plugin = drone;
        c.setSlots({s});
        c.refreshLatency();
        float bl[128], br[128];
        c.wakeLive();
        const uint8_t on[3] = {0x90, 36, 100};
        c.liveMidi(on, 3);  // the key goes down on the selected track
        float before = 0;
        for (int i = 0; i < 8; ++i)
            if (c.playLive(bl, br, 128)) before = std::max(before, std::fabs(bl[0]));
        expect(before > 0.0f, "a key held on the selected track sounds live");
        c.letGoLive();  // another track picked (NativeEngine::setThru): the key's note off goes there
        c.wakeLive();   // later, this track is picked again
        int ran = 0;
        float late = 0;
        for (int i = 0; i < 48000 / 128; ++i) {
            if (!c.playLive(bl, br, 128)) continue;
            ++ran;
            if (i * 128 >= 2400) for (int k = 0; k < 128; ++k) late = std::max({late, std::fabs(bl[k]), std::fabs(br[k])});
        }
        expect(ran > 0, "picked again, it plays live");
        expect(late == 0.0f, "and is silent within 50 ms: the key let go elsewhere doesn't sound on (" + std::to_string(late) + ")");
        // Played back while picked away from, its own notes stay: only a live block lets go.
        expect(c.letGos() >= 1, "the held note was let go");
    }

    // ---- Sound: the let-go's edges (CodeRabbit on #730) ----
    // A key that went down here just before another track was picked, not yet in a block: it doesn't sound after.
    {
        Chain c(12, 48000, [](std::vector<uint8_t>) {});
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({s});
        c.refreshLatency();
        float bl[128], br[128];
        c.wakeLive();
        for (int i = 0; i < 4; ++i) c.playLive(bl, br, 128);
        const uint8_t on[3] = {0x90, 40, 100};
        c.liveMidi(on, 3);  // queued, no block yet
        c.letGoLive();      // another track picked
        for (int i = 0; i < 8; ++i) c.playLive(bl, br, 128);
        expect(synth->notes.load() == 0, "a note on queued before the let-go isn't played after it (" + std::to_string(synth->notes.load()) + ")");
    }
    // The sustain pedal down with its keys already up holds no note: the let-go still lifts it, on that channel.
    {
        Chain c(13, 48000, [](std::vector<uint8_t>) {});
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({s});
        c.refreshLatency();
        float bl[128], br[128];
        c.wakeLive();
        const uint8_t pedal[3] = {0xB2, 64, 127}, on[3] = {0x92, 50, 100}, off[3] = {0x82, 50, 0};
        c.liveMidi(pedal, 3);
        c.liveMidi(on, 3);
        c.liveMidi(off, 3);
        for (int i = 0; i < 4; ++i) c.playLive(bl, br, 128);
        const int before = synth->sustainOff.load();
        c.letGoLive();
        for (int i = 0; i < 4; ++i) c.playLive(bl, br, 128);
        expect(synth->sustainOff.load() == before + 1 && synth->cc123.load() == 1,
               "a channel played since the last let-go gets Sustain off and All Notes Off (" + std::to_string(synth->sustainOff.load() - before) + ", " + std::to_string(synth->cc123.load()) + ")");
        c.letGoLive();
        for (int i = 0; i < 4; ++i) c.playLive(bl, br, 128);
        expect(synth->sustainOff.load() == before + 1, "and only once: nothing played since");
    }
    // More held notes than a block has room for: the rest go with the next live block, none stays held.
    {
        Chain c(14, 48000, [](std::vector<uint8_t>) {});
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({s});
        c.refreshLatency();
        float bl[128], br[128];
        c.wakeLive();
        int held = 0;
        for (int ch = 0; ch < 10; ++ch)
            for (int p0 = 0; p0 < 128; p0 += 64) {
                for (int p = p0; p < p0 + 64; ++p) {
                    const uint8_t on[3] = {uint8_t(0x90 | ch), uint8_t(p), 100};
                    c.liveMidi(on, 3);
                    ++held;
                }
                c.playLive(bl, br, 128);  // 64 a block: what the queue holds
            }
        expect(synth->notes.load() == held, "every key went down (" + std::to_string(synth->notes.load()) + " of " + std::to_string(held) + ")");
        c.letGoLive();
        for (int i = 0; i < 4; ++i) c.playLive(bl, br, 128);
        expect(synth->offs.load() == held, "every held note let go, over two blocks (" + std::to_string(synth->offs.load()) + " of " + std::to_string(held) + ")");
        expect(synth->sustainOff.load() == 10 && synth->cc123.load() == 10, "and each channel's Sustain off and All Notes Off (" + std::to_string(synth->sustainOff.load()) + ", " + std::to_string(synth->cc123.load()) + ")");
    }
    // A pedal going down queued before the let-go isn't sent after it: it would hold the next notes there (CodeRabbit
    // on #730). The pedal coming up still is.
    {
        Chain c(15, 48000, [](std::vector<uint8_t>) {});
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({s});
        c.refreshLatency();
        float bl[128], br[128];
        c.wakeLive();
        const uint8_t down[3] = {0xB1, 64, 127}, up[3] = {0xB1, 64, 0};
        c.liveMidi(down, 3);
        c.liveMidi(up, 3);
        c.liveMidi(down, 3);
        c.letGoLive();  // before any block took them
        for (int i = 0; i < 4; ++i) c.playLive(bl, br, 128);
        expect(synth->sustainOn.load() == 0, "a pedal down queued before the let-go isn't sent after it (" + std::to_string(synth->sustainOn.load()) + ")");
        expect(synth->sustainOff.load() >= 1, "and the pedal up still is");
    }
    // A let-go over three blocks lets go of what was held when it was asked for: a key played again in between (the
    // track picked back) isn't let go with it (CodeRabbit on #730).
    {
        Chain c(16, 48000, [](std::vector<uint8_t>) {});
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({s});
        c.refreshLatency();
        float bl[128], br[128];
        c.wakeLive();
        for (int ch = 0; ch < 16; ++ch)
            for (int p0 = 0; p0 < 128; p0 += 64) {
                for (int p = p0; p < p0 + 64; ++p) {
                    const uint8_t on[3] = {uint8_t(0x90 | ch), uint8_t(p), 100};
                    c.liveMidi(on, 3);
                }
                c.playLive(bl, br, 128);
            }
        expect(synth->notes.load() == 2048, "every key on every channel went down (" + std::to_string(synth->notes.load()) + ")");
        // Channel 16's pedal went down before the switch: it doesn't count as held after it (CodeRabbit on #730).
        const uint8_t pedal16[3] = {0xBF, 64, 127};
        c.liveMidi(pedal16, 3);
        c.playLive(bl, br, 128);
        c.letGoLive();
        c.playLive(bl, br, 128);  // the first 1024: channels 1 to 8, with their All Notes Off
        expect(synth->offsLow[0].load() == 1 && synth->cc123At[0].load() == 1, "channel 1 let go in the first block");
        // Keys played again after it: on channel 1 (let go already) and channel 16 (its last notes go in block 3).
        // And channel 16's top key, whose old note's off still waits for block 3: played again now, its off must come
        // first, not after the new note (CodeRabbit on #730).
        const uint8_t again[3] = {0x90, 0, 100}, again16[3] = {0x9F, 0, 100}, top16[3] = {0x9F, 127, 100};
        c.liveMidi(again, 3);
        c.liveMidi(again16, 3);
        c.liveMidi(top16, 3);
        for (int i = 0; i < 4; ++i) c.playLive(bl, br, 128);
        expect(synth->offs.load() == 2048, "every note held at the let-go let go, over three blocks (" + std::to_string(synth->offs.load()) + " of 2048)");
        expect(synth->offsLow[0].load() == 1 && synth->cc123At[0].load() == 1,
               "and the key played again after it keeps sounding (" + std::to_string(synth->offsLow[0].load()) + " offs, " + std::to_string(synth->cc123At[0].load()) + " All Notes Off)");
        // Channel 16, played on before its let-go was done: no All Notes Off (the new key sounds on), but Sustain off,
        // so its old voices don't ring on held (CodeRabbit on #730).
        expect(synth->offsLow[15].load() == 1 && synth->cc123At[15].load() == 0,
               "a channel played on mid let-go keeps its new key (" + std::to_string(synth->offsLow[15].load()) + " offs, " + std::to_string(synth->cc123At[15].load()) + " All Notes Off)");
        expect(synth->sustainOffAt[15].load() == 1, "and still gets Sustain off (" + std::to_string(synth->sustainOffAt[15].load()) + ")");
        expect(synth->onsTop[15].load() == 2 && synth->cutTop[15].load() == 0,
               "a key played again before its old off went: the old off first, the new note not cut (" + std::to_string(synth->cutTop[15].load()) + " offs after it)");
    }
    // A let-go whose note offs fill its first block, on a chain gone quiet with no MIDI for a while: nothing is held
    // after that block, but its Sustain off and All Notes Off still come in the next one (CodeRabbit on #730).
    {
        Chain c(17, 48000, [](std::vector<uint8_t>) {});
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({s});
        c.refreshLatency();
        float bl[128], br[128];
        c.wakeLive();
        // 1010 notes: every pitch on channels 1 to 7 and 0 to 113 on channel 8, so the first let-go block takes every
        // note off and only channel 8's Sustain off and All Notes Off are left for the next.
        int queued = 0;
        for (int ch = 0; ch < 8; ++ch)
            for (int p = 0; p < (ch < 7 ? 128 : 114); ++p) {
                const uint8_t on[3] = {uint8_t(0x90 | ch), uint8_t(p), 100};
                c.liveMidi(on, 3);
                if (++queued % 64 == 0) c.playLive(bl, br, 128);  // what the queue holds
            }
        c.playLive(bl, br, 128);
        for (int i = 0; i < 24000 / 128 + 2; ++i) c.playLive(bl, br, 128);  // quiet past kLiveQuietFrames
        std::this_thread::sleep_for(std::chrono::milliseconds(int(Chain::kLiveIdleMs) + 100));  // no MIDI past kLiveIdleMs
        c.letGoLive();
        for (int i = 0; i < 4; ++i) c.playLive(bl, br, 128);
        expect(synth->offs.load() == 1010, "the 1010 held notes let go (" + std::to_string(synth->offs.load()) + ")");
        expect(synth->sustainOff.load() == 8 && synth->cc123.load() == 8,
               "and Sustain off and All Notes Off still come after the chain went idle (" + std::to_string(synth->sustainOff.load()) + ", " + std::to_string(synth->cc123.load()) + ")");
    }
    // A chain with no plug-ins asked to let go: nothing holds a note, so it is done at once, or the engine feeds it for
    // ever (CodeRabbit on #730).
    {
        Chain c(18, 48000, [](std::vector<uint8_t>) {});
        float bl[128], br[128];
        c.wakeLive();
        c.letGoLive();
        for (int i = 0; i < 2; ++i) c.playLive(bl, br, 128);
        expect(!c.lettingGo(), "a chain with no plug-ins finishes its let-go at once");
    }
    // ---- a MIDI device plays into the instrument after it (DEV-12) ----
    {
        const std::string up =
            "TDV1\nname Up\nby test\nversion 1\ntail 0\nkind midi\n"
            "node rule 1\nin 0 vn k12 +\nin 1 vv\nin 2 k0\nin 3 k1\n"
            "source\nname = \"Up\"\n";
        std::string err;
        std::shared_ptr<Plugin> dev = makeDevice(up, 48000, 512, err);
        Chain c(5, 48000, [](std::vector<uint8_t>) {});
        auto d = std::make_shared<Slot>();
        d->key = d->pluginId = d->name = "Up";
        d->plugin = dev;
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({d, s});
        c.refreshLatency();
        const uint8_t on[3] = {0x90, 60, 100};
        (void)through(c, 1);
        c.liveMidi(on, 3);
        (void)through(c, 2);
        expect(dev && synth->notes.load() == 1 && synth->pitchSum.load() == 72, "the instrument plays what the MIDI device made (" + std::to_string(synth->pitchSum.load()) + ")");
        d->bypass = true;
        const uint8_t on2[3] = {0x90, 62, 100};
        for (int i = 0; i < 40; ++i) (void)through(c, 1);  // past the bypass fade
        c.liveMidi(on2, 3);
        (void)through(c, 2);
        expect(synth->notes.load() == 2 && synth->pitchSum.load() == 72 + 62, "a MIDI device turned off lets the notes past as played");
    }
    // ---- a modulator before the instrument hears the notes and lets them past (DEV-18) ----
    {
        std::string err;
        std::shared_ptr<Plugin> dev = makeDevice("TDV1\nname Hear\nkind modulator\nmod g vg\nsource\n", 48000, 512, err);
        Chain c(7, 48000, [](std::vector<uint8_t>) {});
        auto d = std::make_shared<Slot>();
        d->key = d->pluginId = d->name = "Hear";
        d->plugin = dev;
        auto synth = std::make_shared<Synth>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Synth";
        s->plugin = synth;
        c.setSlots({d, s});
        c.refreshLatency();
        (void)through(c, 1);
        const uint8_t on[3] = {0x90, 60, 100};
        c.liveMidi(on, 3);
        (void)through(c, 2);
        // The chain took its outputs after the block (Slot::modVals).
        expect(dev && synth->notes.load() == 1 && d->modSteps > 0 && d->modVals[0][d->modSteps - 1] == 1.0f, "the modulator hears the key and the instrument after it still plays it (" + err + ")");
    }
    // ---- a device hears the track's sidechain (channels 4) as `sidechain` ----
    {
        std::string err;
        std::shared_ptr<Plugin> dev = makeDevice("TDV1\nname Key\nnode mix -\nin 0 k0\nin 1 s\noutput 0\nsource\n", 48000, 512, err);
        Chain c(8, 48000, [](std::vector<uint8_t>) {});
        auto d = std::make_shared<Slot>();
        d->key = d->pluginId = d->name = "Key";
        d->plugin = dev;
        c.setSlots({d});
        c.refreshLatency();
        auto got = std::make_shared<std::vector<float>>();
        auto m = std::make_shared<std::mutex>();
        c.setTap(std::make_shared<const Chain::Tap>([got, m](std::vector<uint8_t>& b) {
            BlockHeader h;
            std::memcpy(&h, b.data(), sizeof h);
            const float* l = reinterpret_cast<const float*>(b.data() + sizeof h);
            std::lock_guard<std::mutex> lock(*m);
            got->insert(got->end(), l, l + h.frames);
        }));
        std::vector<float> own(128, 0.5f), side(128, 0.25f);
        for (int i = 0; i < 40; ++i) {
            BlockHeader h{};
            h.type = kAudioIn;
            h.channels = 2;
            h.stream = uint16_t(c.stream());
            h.epoch = 1;
            h.pos = i * 128;
            h.frames = 128;
            h.flags = kPlaying;
            h.sigNum = h.sigDen = 4;
            h.bpm = 120;
            h.sendTime = nowMs();
            const bool keyed = i >= 20;
            c.pushBlock(h, own.data(), own.data(), nullptr, keyed ? side.data() : nullptr, keyed ? side.data() : nullptr);
        }
        for (int i = 0; i < 400; ++i) {
            {
                std::lock_guard<std::mutex> lock(*m);
                if (got->size() >= 40 * 128) break;
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(5));
        }
        std::lock_guard<std::mutex> lock(*m);
        const bool full = got->size() >= 40 * 128;
        expect(dev && full && std::fabs((*got)[10 * 128]) < 1e-6f, "a device reading `sidechain` hears silence when the track has none (" + err + ")");
        expect(full && std::fabs((*got)[39 * 128 + 5] - 0.25f) < 1e-5f, "and the picked track's audio when its blocks carry it");
    }
    // ---- a device's modulation moves another slot's knob (DEV-13) ----
    {
        const std::string half = "TDV1\nname Half\nby test\nversion 1\ntail 0\nkind modulator\nmod wobble k0.5\nsource\nname = \"Half\"\n";
        std::string err;
        std::shared_ptr<Plugin> dev = makeDevice(half, 48000, 512, err);
        expect(dev && dev->mods() == 1 && dev->modIndex("wobble") == 0, "a modulator has its outputs (" + err + ")");
        Chain c(6, 48000, [](std::vector<uint8_t>) {});
        auto d = std::make_shared<Slot>();
        d->key = d->pluginId = d->name = "Half";
        d->plugin = dev;
        auto knob = std::make_shared<Knob>();
        auto k = std::make_shared<Slot>();
        k->key = k->pluginId = k->name = "Knob";
        k->plugin = knob;
        c.setSlots({k, d});  // the knob comes first: it hears the device's last block
        c.setMods({{"Half", "wobble", "Knob", "freq", 0.4f, NAN}});
        c.refreshLatency();
        const Run r = through(c, 4);
        expect(std::fabs(knob->value.load() - 0.45f) < 1e-5f, "the knob turns to its own value plus depth x output (" + std::to_string(knob->value.load()) + ")");
        expect(r.out.size() == 4 * 128 && std::fabs(r.out.back() - 0.5f) < 1e-6f, "a modulator passes its sound through");
        d->bypass = true;
        for (int i = 0; i < 40; ++i) (void)through(c, 1);
        expect(std::fabs(knob->value.load() - 0.25f) < 1e-5f, "a modulator turned off leaves the knob at its own value");
        d->bypass = false;
        for (int i = 0; i < 40; ++i) (void)through(c, 1);
        expect(std::fabs(knob->value.load() - 0.45f) < 1e-5f, "on again, it moves it again");
        c.setMods({});
        (void)through(c, 2);
        expect(std::fabs(knob->value.load() - 0.25f) < 1e-5f, "unlinked, the knob goes back to its own value");
        c.setMods({{"Half", "wobble", "Knob", "freq", -1.0f, 0.8f}});
        (void)through(c, 2);
        expect(std::fabs(knob->value.load() - 0.3f) < 1e-5f, "a base from the project and a negative depth (" + std::to_string(knob->value.load()) + ")");
        c.setMods({{"Half", "wobble", "Knob", "freq", 0.4f, 0.25f}, {"Half", "wobble", "Knob", "freq", 0.2f, 0.25f}});
        (void)through(c, 2);
        expect(std::fabs(knob->value.load() - 0.55f) < 1e-5f, "two links on one knob add up (" + std::to_string(knob->value.load()) + ")");
        c.setMods({}), (void)through(c, 2), c.setMods({});  // fresh links: no earlier base to keep
        knob->value = 0.9f, knob->readable = false;  // the first link's base can't be read: the second link's base serves both
        c.setMods({{"Half", "wobble", "Knob", "freq", 0.4f, NAN}, {"Half", "wobble", "Knob", "freq", 0.2f, 0.25f}});
        (void)through(c, 2);
        knob->readable = true;
        expect(std::fabs(knob->value.load() - 0.55f) < 1e-5f, "an unreadable first base takes a later link's (" + std::to_string(knob->value.load()) + ")");
        c.setMods({{"Half", "wobble", "Knob", "freq", -1.0f, 0.8f}});
        (void)through(c, 2);
        c.setSlots({k});
        (void)through(c, 40);
        expect(std::fabs(knob->value.load() - 0.8f) < 1e-5f, "the device taken out, the knob goes back");
    }
    // ---- which plug-in a dropout names ----
    {
        DropBlame b;
        b.look("bass", "Omnisphere", 9.0);
        b.look("bass", "", 0);
        b.look("keys", "Pianoteq", 2.0);
        expect(b.of("bass").plugin == "Omnisphere", "a late track names its slowest plug-in of the last looks");
        expect(b.overload(5.3).plugin == "Omnisphere", "an overload names the slowest plug-in when it took half a cycle");
        expect(b.overload(40).plugin.empty(), "and nobody when none took half a cycle");
        for (std::size_t i = 0; i < DropBlame::kKeep; ++i) b.look("bass", "Omnisphere", 0.5);
        expect(b.of("bass").ms < 1, "looks older than kKeep are forgotten");
        b.keepOnly({"keys"});
        expect(b.of("bass").plugin.empty(), "a track no longer played is forgotten");
    }
    // ---- the checks below read output by position: a position that never came out fails them ----
    {
        ByPos none;
        none.left[0] = 0.0f;
        const auto [hi, lo] = span(none, 0, 10);
        expect(!(hi > 0.2f) && !(hi < 1e-6f) && !(lo > 0.99f) && !(lo < 1.0f), "missing output fails a silence or a sound check");
    }
    // ---- an instrument switched off while a note is held, the note off coming meanwhile: no stuck note ----
    {
        Chain c(20, 48000, [](std::vector<uint8_t>) {});
        auto synth = testSlot("Test:Bridge:Synth:1", "Test Synth");
        c.setSlots({synth});
        c.refreshLatency();
        auto o = tapByPos(c);
        feedOne(c, 1, 0, 0, {{0, 0x90, 60, 100, 0}});
        feedOne(c, 1, kBlock, 0);
        synth->bypass = true;
        feedOne(c, 1, 2 * kBlock, 0);
        feedOne(c, 1, 3 * kBlock, 0, {{10, 0x80, 60, 0, 0}});  // the note ends while it's off
        synth->bypass = false;
        for (int i = 4; i < 8; ++i) feedOne(c, 1, i * kBlock, 0);
        expect(span(*o, kBlock, 2 * kBlock).first > 0.2f, "the note sounds while held");
        expect(span(*o, 5 * kBlock, 8 * kBlock).first < 1e-6f, "an instrument switched on again doesn't play a note that ended while it was off");
        c.setTap(nullptr);
    }
    // ---- the same with an instrument that keeps its voices through a reset (Omnisphere): it gets the note off ----
    {
        Chain c(30, 48000, [](std::vector<uint8_t>) {});
        auto drone = std::make_shared<Drone>();
        auto s = std::make_shared<Slot>();
        s->key = s->pluginId = s->name = "Drone";
        s->plugin = drone;
        c.setSlots({s});
        c.refreshLatency();
        feedOne(c, 1, 0, 0, {{0, 0x90, 60, 100, 0}});
        s->bypass = true;
        for (int i = 1; i < 4; ++i) feedOne(c, 1, i * kBlock, 0);  // past the fade: fully off
        feedOne(c, 1, 4 * kBlock, 0, {{10, 0x80, 60, 0, 0}});      // the note ends while it's off
        s->bypass = false;
        for (int i = 5; i < 8; ++i) feedOne(c, 1, i * kBlock, 0);
        expect(!drone->on[0][60], "an instrument that keeps its voices through a reset gets the note off that came while it was off");
    }
    // ---- an instrument switched on again while a key is still held: after its reset the held note sounds again ----
    {
        Chain c(31, 48000, [](std::vector<uint8_t>) {});
        auto synth = testSlot("Test:Bridge:Synth:1", "Test Synth");
        c.setSlots({synth});
        c.refreshLatency();
        auto o = tapByPos(c);
        feedOne(c, 1, 0, 0, {{0, 0x90, 60, 100, 0}});
        synth->bypass = true;
        for (int i = 1; i < 4; ++i) feedOne(c, 1, i * kBlock, 0);  // past the fade: fully off, the key still down
        synth->bypass = false;
        for (int i = 4; i < 10; ++i) feedOne(c, 1, i * kBlock, 0);
        expect(span(*o, 8 * kBlock, 10 * kBlock).first > 0.2f, "an instrument switched on again plays the note still held");
        c.setTap(nullptr);
    }
    // ---- a MIDI device switched off mid-note: the instrument lets go of the note it played ----
    {
        Chain c(21, 48000, [](std::vector<uint8_t>) {});
        auto up = slotFor(std::make_shared<UpTwo>(), "Up Two");
        auto synth = testSlot("Test:Bridge:Synth:1", "Test Synth");
        c.setSlots({up, synth});
        c.refreshLatency();
        auto o = tapByPos(c);
        feedOne(c, 1, 0, 0, {{0, 0x90, 60, 100, 0}});
        up->bypass = true;
        feedOne(c, 1, kBlock, 0, {{10, 0x80, 60, 0, 0}});
        for (int i = 2; i < 5; ++i) feedOne(c, 1, i * kBlock, 0);
        expect(span(*o, 0, kBlock).first > 0.2f, "the device's note sounds");
        expect(span(*o, 2 * kBlock, 5 * kBlock).first < 1e-6f, "switched off mid-note, its note still ends at the note off");
        c.setTap(nullptr);
    }
    // ---- a plug-in with latency switched on again plays nothing from before, and leaves no hole ----
    for (const bool lowLatency : {false, true}) {
        const std::string how = lowLatency ? " (Low Latency Monitoring)" : " (bypass)";
        Chain c(22, 48000, [](std::vector<uint8_t>) {});
        auto d = testSlot("Test:Bridge:Delay:1", "Test Delay");  // 1000 frames late, 1x
        c.setSlots({d});
        const int lat = c.refreshLatency();
        auto o = tapByPos(c);
        int32_t pos = 0;
        for (int i = 0; i < 8; ++i, pos += kBlock) feedOne(c, 1, pos, 1);
        if (lowLatency) c.setLowLatency(true, 256);
        else d->bypass = true;
        feedOne(c, 1, pos, 1), pos += kBlock;  // the fade out: it still hears sound
        for (int i = 0; i < 8; ++i, pos += kBlock) feedOne(c, 1, pos, 0);
        if (lowLatency) c.setLowLatency(false, 256);
        else d->bypass = false;
        const int32_t back = pos;
        for (int i = 0; i < 4; ++i, pos += kBlock) feedOne(c, 1, pos, 0);
        expect(span(*o, back - lat, pos - lat).first < 1e-6f, "on again, no audio from before it went off" + how);
        // On again while the track sounds: what comes out stays the track's sound throughout (no gap while it fills;
        // with Low Latency the positions before `on` are the latency change's own crossfade).
        if (lowLatency) c.setLowLatency(true, 256);
        else d->bypass = true;
        for (int i = 0; i < 4; ++i, pos += kBlock) feedOne(c, 1, pos, 1);
        const int32_t on = pos;
        if (lowLatency) c.setLowLatency(false, 256);
        else d->bypass = false;
        for (int i = 0; i < 6; ++i, pos += kBlock) feedOne(c, 1, pos, 1);
        const auto [hi, lo] = span(*o, lowLatency ? on : on - lat, pos - lat);
        expect(lo > 0.99f && hi < 1.01f, "on again while it sounds, no gap or jump" + how + " (" + std::to_string(lo) + ".." + std::to_string(hi) + ")");
        c.setTap(nullptr);
    }
    // ---- a jump while playing whose first block came too late: the chain resets, no stuck note ----
    {
        Chain c(23, 48000, [](std::vector<uint8_t>) {});
        auto synth = testSlot("Test:Bridge:Synth:1", "Test Synth");
        auto busy = std::make_shared<Probe>();
        c.setSlots({synth, slotFor(busy, "Busy")});
        c.refreshLatency();
        auto o = tapByPos(c);
        feedOne(c, 1, 0, 0, {{0, 0x90, 60, 100, 0}});
        busy->stallMs = 1200;  // the computer falls behind: blocks wait over kStaleMs
        pushOne(c, 1, kBlock, 0);
        std::this_thread::sleep_for(std::chrono::milliseconds(50));
        pushOne(c, 2, 0, 0, {{0, 0x80, 60, 0, 0}}, kPlaying | kSoft);  // the jump's first block lets go of note 60
        pushOne(c, 2, kBlock, 0, {}, kPlaying | kSoft);
        for (int t = 0; t < 1000 && c.backlog() > 0; ++t) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        for (int i = 2; i < 5; ++i) feedOne(c, 2, i * kBlock, 0, {}, kPlaying | kSoft);
        expect(c.takeStats().late >= 1, "the jump's first block was dropped as too late");
        expect(span(*o, 2 * kBlock, 5 * kBlock).first < 1e-6f, "a soft jump missing its first block resets: no stuck note");
        c.setTap(nullptr);
    }
    // ---- a sidechain lines up with the track's audio after plug-ins with latency ----
    {
        Chain c(24, 48000, [](std::vector<uint8_t>) {});
        auto probe = std::make_shared<Probe>();
        c.setSlots({testSlot("Test:Bridge:Delay:1", "Look-ahead"), slotFor(probe, "Ducker")});
        c.refreshLatency();
        auto o = tapByPos(c);
        for (int b = 0; b < 4; ++b) {
            std::vector<float> main(kBlock, 0.0f), sc(kBlock, 0.0f);
            if (b == 1) main[100] = sc[100] = 1.0f;
            BlockHeader h{};
            h.type = kAudioIn, h.channels = 2, h.epoch = 1, h.pos = b * kBlock, h.frames = kBlock, h.flags = kPlaying;
            h.sigNum = h.sigDen = 4, h.bpm = 120;
            c.pushBlock(h, main.data(), main.data(), nullptr, sc.data(), sc.data());
            for (int t = 0; t < 4000 && c.backlog() > 0; ++t) std::this_thread::sleep_for(std::chrono::microseconds(250));
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
        expect(probe->mainAt > 0 && probe->mainAt == probe->sideAt,
               "a plug-in hears its sidechain at the same moment as the track (" + std::to_string(probe->mainAt) + " / " +
                   std::to_string(probe->sideAt) + ")");
        c.setTap(nullptr);
    }
    // ---- a MIDI device put in ahead of an instrument mid-note: the note it played before is let go of ----
    {
        Chain c(25, 48000, [](std::vector<uint8_t>) {});
        auto synth = testSlot("Test:Bridge:Synth:1", "Test Synth");
        c.setSlots({synth});
        c.refreshLatency();
        auto o = tapByPos(c);
        feedOne(c, 1, 0, 0, {{0, 0x90, 60, 100, 0}});
        c.setSlots({slotFor(std::make_shared<UpTwo>(), "Up Two"), synth});
        feedOne(c, 1, kBlock, 0);
        feedOne(c, 1, 2 * kBlock, 0, {{10, 0x80, 60, 0, 0}});
        for (int i = 3; i < 6; ++i) feedOne(c, 1, i * kBlock, 0);
        expect(span(*o, kBlock, 2 * kBlock).first > 0.2f, "the held note plays on through the new device");
        expect(span(*o, 3 * kBlock, 6 * kBlock).first < 1e-6f, "after its note off nothing holds: the note from before the device is let go of");
        c.setTap(nullptr);
    }
    // ---- a full block when the note path changes: the block's own notes still come ----
    {
        Chain c(26, 48000, [](std::vector<uint8_t>) {});
        auto up = slotFor(std::make_shared<UpTwo>(), "Up Two");
        auto synth = testSlot("Test:Bridge:Synth:1", "Test Synth");
        c.setSlots({up, synth});
        c.refreshLatency();
        auto o = tapByPos(c);
        feedOne(c, 1, 0, 0, {{0, 0x90, 60, 100, 0}, {500, 0x80, 60, 0, 0}});
        std::vector<MidiEvent> full(kMaxEvents - 1, MidiEvent{0, 0xB0, 1, 64, 0});  // a dense mod wheel lane
        full.push_back({900, 0x90, 64, 100, 0});
        feedOne(c, 1, kBlock, 0, {{0, 0x90, 60, 100, 0}});
        up->bypass = true;
        feedOne(c, 1, 2 * kBlock, 0, full);
        expect(span(*o, 2 * kBlock + 900, 3 * kBlock).first > 0.2f, "a note on at the end of a full block still plays when the path changes");
        c.setTap(nullptr);
    }
    // ---- a full block when the note path changes: a pedal up at its start still comes (mod wheel makes way) ----
    {
        Chain c(28, 48000, [](std::vector<uint8_t>) {});
        auto up = slotFor(std::make_shared<UpTwo>(), "Up Two");
        auto synth = testSlot("Test:Bridge:Synth:1", "Test Synth");
        c.setSlots({up, synth});
        c.refreshLatency();
        auto o = tapByPos(c);
        // 60 held by the pedal after its note off, 61 still down.
        feedOne(c, 1, 0, 0, {{0, 0x90, 60, 100, 0}, {0, 0x90, 61, 100, 0}, {10, 0xB0, 64, 127, 0}, {20, 0x80, 60, 0, 0}});
        std::vector<MidiEvent> full{{0, 0xB0, 64, 0, 0}, {0, 0x80, 61, 0, 0}};  // pedal up, then a dense mod wheel lane
        while (int(full.size()) < kMaxEvents) full.push_back({1, 0xB0, 1, 64, 0});
        up->bypass = true;
        feedOne(c, 1, kBlock, 0, full);
        for (int i = 2; i < 5; ++i) feedOne(c, 1, i * kBlock, 0);
        expect(span(*o, 2 * kBlock, 5 * kBlock).first < 1e-6f, "a pedal up in a full block on a path change isn't dropped: nothing rings on");
        c.setTap(nullptr);
    }
    // ---- the test synth: a note played again while the pedal holds it sounds after the pedal is up ----
    {
        Chain c(29, 48000, [](std::vector<uint8_t>) {});
        c.setSlots({testSlot("Test:Bridge:Synth:1", "Test Synth")});
        c.refreshLatency();
        auto o = tapByPos(c);
        feedOne(c, 1, 0, 0, {{0, 0x90, 60, 100, 0}, {10, 0xB0, 64, 127, 0}, {20, 0x80, 60, 0, 0}, {30, 0x90, 60, 100, 0}, {40, 0xB0, 64, 0, 0}});
        feedOne(c, 1, kBlock, 0);
        expect(span(*o, kBlock, 2 * kBlock).first > 0.2f, "a note on again under the pedal keeps sounding when the pedal comes up");
        c.setTap(nullptr);
    }
    // ---- blocks without sidechain audio move its history on: none of it comes out later ----
    {
        Chain c(27, 48000, [](std::vector<uint8_t>) {});
        auto probe = std::make_shared<Probe>();
        c.setSlots({testSlot("Test:Bridge:Delay:1", "Look-ahead"), slotFor(probe, "Ducker")});
        c.refreshLatency();
        auto o = tapByPos(c);
        std::vector<float> hit(kBlock, 0.0f), quiet(kBlock, 0.0f);
        hit[500] = 1.0f;
        feedOne(c, 1, 0, 0, {}, kPlaying, hit.data());
        feedOne(c, 1, kBlock, 0);  // no sidechain in this block
        feedOne(c, 1, 2 * kBlock, 0, {}, kPlaying, quiet.data());
        expect(probe->sideAt < 0, "a sidechain hit from before a block without sidechain doesn't come out after it (" +
                                      std::to_string(probe->sideAt) + ")");
        c.setTap(nullptr);
    }
    std::printf("%s\n", bad ? "FAILED" : "all passed");
    return bad ? 1 : 0;
}
