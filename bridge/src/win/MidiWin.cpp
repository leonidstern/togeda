// MIDI ports on Windows through the classic Windows MIDI API (winmm), which
// every Windows has (core/Midi.h). With Windows MIDI Services (Windows 11,
// from February 2026) these ports are shared between apps; before it a port
// is one app's at a time, so opening one another DAW holds fails with
// "In use by another app". winmm has no plug-in notice: Bridge looks for
// new ports every second.
//
// One worker thread does what may wait or mustn't run in winmm's callback:
// sending (a SysEx goes out at 3125 bytes/s on a DIN cable) and handing
// SysEx input buffers back to the driver.

#include <windows.h>
#include <mmsystem.h>

#include <atomic>
#include <condition_variable>
#include <deque>
#include <map>
#include <memory>
#include <mutex>
#include <thread>

#include "Midi.h"
#include "Util.h"

namespace bridge {

namespace {

constexpr int kBuffers = 4;
constexpr DWORD kBufferSize = 1024;
constexpr size_t kMaxQueued = 4096;
// 1 KB (the SysEx limit) takes about 330 ms on a DIN cable.
constexpr int kSysexTimeoutMs = 2000;

std::string openError(MMRESULT r) {
    return r == MMSYSERR_ALLOCATED ? "In use by another app" : "Windows didn't open it (error " + std::to_string(r) + ")";
}

class WinMidi final : public MidiPorts {
public:
    ~WinMidi() override {
        std::vector<std::string> ins, outs;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            for (auto& [n, i] : ins_) ins.push_back(n);
            for (auto& [n, o] : outs_) outs.push_back(n);
        }
        for (auto& n : ins) close(true, n);
        for (auto& n : outs) close(false, n);
        {
            std::lock_guard<std::mutex> lock(queueMutex_);
            quit_ = true;
        }
        cv_.notify_all();
        if (worker_.joinable()) worker_.join();
    }

    void start(Callbacks cb) override {
        cb_ = std::move(cb);
        worker_ = std::thread([this] { work(); });
    }

    std::vector<std::string> inputs() override {
        std::vector<std::string> raw;
        for (UINT i = 0, n = midiInGetNumDevs(); i < n; ++i) {
            MIDIINCAPSW caps{};
            raw.push_back(midiInGetDevCapsW(i, &caps, sizeof caps) == MMSYSERR_NOERROR ? toUtf8(caps.szPname) : "");
        }
        return uniqueNames(raw);
    }
    std::vector<std::string> outputs() override {
        std::vector<std::string> raw;
        for (UINT i = 0, n = midiOutGetNumDevs(); i < n; ++i) {
            MIDIOUTCAPSW caps{};
            raw.push_back(midiOutGetDevCapsW(i, &caps, sizeof caps) == MMSYSERR_NOERROR ? toUtf8(caps.szPname) : "");
        }
        return uniqueNames(raw);
    }

    bool open(bool input, const std::string& name, std::string& error) override {
        const auto list = input ? inputs() : outputs();
        UINT index = UINT(-1);
        for (size_t i = 0; i < list.size(); ++i)
            if (list[i] == name) index = UINT(i);
        if (index == UINT(-1)) {
            error = "Not connected";
            return false;
        }
        std::lock_guard<std::mutex> lock(mutex_);
        if (!input) {
            if (outs_.count(name)) return true;
            auto out = std::make_shared<Out>();
            const MMRESULT r = midiOutOpen(&out->h, index, 0, 0, CALLBACK_NULL);
            if (r != MMSYSERR_NOERROR) return error = openError(r), false;
            outs_[name] = std::move(out);
            return true;
        }
        if (ins_.count(name)) return true;
        auto in = std::make_shared<In>();
        in->self = this;
        in->name = name;
        const MMRESULT r = midiInOpen(&in->h, index, DWORD_PTR(&WinMidi::inProc), DWORD_PTR(in.get()), CALLBACK_FUNCTION);
        if (r != MMSYSERR_NOERROR) return error = openError(r), false;
        // Every step is checked: a port that didn't start isn't kept (a retry opens it again).
        int prepared = 0;
        MMRESULT failed = MMSYSERR_NOERROR;
        for (int i = 0; i < kBuffers && failed == MMSYSERR_NOERROR; ++i) {
            in->hdr[i].lpData = in->buf[i];
            in->hdr[i].dwBufferLength = kBufferSize;
            failed = midiInPrepareHeader(in->h, &in->hdr[i], sizeof(MIDIHDR));
            if (failed != MMSYSERR_NOERROR) break;
            ++prepared;
            failed = midiInAddBuffer(in->h, &in->hdr[i], sizeof(MIDIHDR));
        }
        if (failed == MMSYSERR_NOERROR) failed = midiInStart(in->h);
        if (failed != MMSYSERR_NOERROR) {
            {
                std::lock_guard<std::mutex> closing(in->mutex);
                in->closing = true;  // buffers handed back by the reset aren't added again
            }
            midiInReset(in->h);
            for (int i = 0; i < prepared; ++i) midiInUnprepareHeader(in->h, &in->hdr[i], sizeof(MIDIHDR));
            midiInClose(in->h);
            return error = "Windows didn't start it (error " + std::to_string(failed) + ")", false;
        }
        ins_[name] = std::move(in);
        return true;
    }

    void close(bool input, const std::string& name) override {
        std::shared_ptr<In> in;
        std::shared_ptr<Out> out;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (input) {
                auto it = ins_.find(name);
                if (it == ins_.end()) return;
                in = std::move(it->second);
                ins_.erase(it);
            } else {
                auto it = outs_.find(name);
                if (it == outs_.end()) return;
                out = it->second;
                outs_.erase(it);
            }
        }
        if (out) {
            out->closing = true;
            midiOutReset(out->h);  // ends a SysEx the worker is sending
            std::lock_guard<std::mutex> lock(out->mutex);
            midiOutClose(out->h);
            return;
        }
        {
            std::lock_guard<std::mutex> lock(in->mutex);
            in->closing = true;
        }
        midiInStop(in->h);
        midiInReset(in->h);  // hands back the SysEx buffers
        for (int i = 0; i < kBuffers; ++i) midiInUnprepareHeader(in->h, &in->hdr[i], sizeof(MIDIHDR));
        midiInClose(in->h);
    }

    void send(const std::string& output, const uint8_t* data, size_t n) override {
        if (!n) return;
        std::shared_ptr<Out> out;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            auto it = outs_.find(output);
            if (it == outs_.end()) return;
            out = it->second;
        }
        Task t;
        t.out = std::move(out);
        t.bytes.assign(data, data + n);
        post(std::move(t));
    }

private:
    struct Out {
        HMIDIOUT h = nullptr;
        std::atomic<bool> closing{false};
        std::mutex mutex;  // held by the worker while it sends
    };
    struct In : std::enable_shared_from_this<In> {
        WinMidi* self = nullptr;
        std::string name;
        HMIDIIN h = nullptr;
        MIDIHDR hdr[kBuffers]{};
        char buf[kBuffers][kBufferSize]{};
        std::vector<uint8_t> sysex;  // a long message can span buffers
        std::atomic<bool> closing{false};
        std::mutex mutex;  // the worker hands buffers back under it
    };
    // Something to send, or an input buffer to hand back.
    struct Task {
        std::shared_ptr<Out> out;
        std::vector<uint8_t> bytes;
        std::shared_ptr<In> in;
        MIDIHDR* hdr = nullptr;
    };

    void post(Task t) {
        {
            std::lock_guard<std::mutex> lock(queueMutex_);
            // A backlog of output is bounded, but an input buffer's return always goes in: it's out of
            // the driver's queue until the worker hands it back, and each port has only kBuffers of them.
            if (!t.in && queue_.size() >= kMaxQueued) return;
            queue_.push_back(std::move(t));
        }
        cv_.notify_one();
    }

    void work() {
        for (;;) {
            Task t;
            {
                std::unique_lock<std::mutex> lock(queueMutex_);
                cv_.wait(lock, [this] { return quit_ || !queue_.empty(); });
                if (quit_) return;
                t = std::move(queue_.front());
                queue_.pop_front();
            }
            if (t.in) {
                std::lock_guard<std::mutex> lock(t.in->mutex);
                if (!t.in->closing) midiInAddBuffer(t.in->h, t.hdr, sizeof(MIDIHDR));
            } else {
                std::lock_guard<std::mutex> lock(t.out->mutex);
                if (!t.out->closing) sendNow(t.out->h, t.bytes);
            }
        }
    }

    static void sendNow(HMIDIOUT out, std::vector<uint8_t>& data) {
        if (data[0] != 0xF0) {
            DWORD m = 0;
            for (size_t i = 0; i < data.size() && i < 3; ++i) m |= DWORD(data[i]) << (8 * i);
            midiOutShortMsg(out, m);
            return;
        }
        MIDIHDR h{};
        h.lpData = reinterpret_cast<char*>(data.data());
        h.dwBufferLength = DWORD(data.size());
        if (midiOutPrepareHeader(out, &h, sizeof h) != MMSYSERR_NOERROR) return;
        if (midiOutLongMsg(out, &h, sizeof h) == MMSYSERR_NOERROR) {
            for (int i = 0; i < kSysexTimeoutMs && !(h.dwFlags & MHDR_DONE); ++i) Sleep(1);
            if (!(h.dwFlags & MHDR_DONE)) midiOutReset(out);  // gives the buffer back
        }
        // The driver may still hold the buffer: it stays alive until it lets go.
        for (int i = 0; i < 100 && midiOutUnprepareHeader(out, &h, sizeof h) == MIDIERR_STILLPLAYING; ++i) Sleep(10);
    }

    static void CALLBACK inProc(HMIDIIN, UINT msg, DWORD_PTR instance, DWORD_PTR p1, DWORD_PTR) {
        auto* in = reinterpret_cast<In*>(instance);
        const auto& cb = in->self->cb_;
        if (msg == MIM_DATA) {
            const uint8_t b[3] = {uint8_t(p1), uint8_t(p1 >> 8), uint8_t(p1 >> 16)};
            if (b[0] == 0xF8 || b[0] == 0xFE) return;  // clock, active sensing
            const int data = midiDataBytes(b[0]);
            if (data >= 0 && cb.message) cb.message(in->name, b, size_t(1 + data));
        } else if (msg == MIM_LONGDATA || msg == MIM_LONGERROR) {
            // MIM_LONGERROR: an invalid or incomplete message; the partial one goes, the buffer comes back.
            auto* hdr = reinterpret_cast<MIDIHDR*>(p1);
            const auto* d = reinterpret_cast<const uint8_t*>(hdr->lpData);
            if (msg == MIM_LONGERROR) in->sysex.clear();
            for (DWORD i = 0; msg == MIM_LONGDATA && i < hdr->dwBytesRecorded; ++i) {
                if (d[i] == 0xF0) in->sysex.clear();
                if (in->sysex.size() < MidiParser::kMaxSysex) in->sysex.push_back(d[i]);
                if (d[i] == 0xF7) {
                    if (in->sysex.size() < MidiParser::kMaxSysex && in->sysex.front() == 0xF0 && cb.message)
                        cb.message(in->name, in->sysex.data(), in->sysex.size());
                    in->sysex.clear();
                }
            }
            // winmm's callback mustn't call winmm: the worker hands it back.
            if (!in->closing) {
                Task t;
                t.in = in->shared_from_this();
                t.hdr = hdr;
                in->self->post(std::move(t));
            }
        }
    }

    Callbacks cb_;
    std::mutex mutex_;
    std::map<std::string, std::shared_ptr<In>> ins_;
    std::map<std::string, std::shared_ptr<Out>> outs_;
    std::mutex queueMutex_;
    std::condition_variable cv_;
    std::deque<Task> queue_;
    bool quit_ = false;
    std::thread worker_;
};

}  // namespace

std::unique_ptr<MidiPorts> makeSystemMidi() { return std::make_unique<WinMidi>(); }

}  // namespace bridge
