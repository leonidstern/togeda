// MIDI ports on Windows through the classic Windows MIDI API (winmm), which
// every Windows has (core/Midi.h). With Windows MIDI Services (Windows 11,
// from February 2026) these ports are shared between apps; before it a port
// is one app's at a time, so opening one another DAW holds fails with
// "In use by another app". winmm has no plug-in notice: Bridge looks for
// new ports every second.

#include <windows.h>
#include <mmsystem.h>

#include <map>
#include <mutex>

#include "Midi.h"
#include "Util.h"

namespace bridge {

namespace {

constexpr int kBuffers = 4;
constexpr DWORD kBufferSize = 1024;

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
    }

    void start(Callbacks cb) override { cb_ = std::move(cb); }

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
            HMIDIOUT h = nullptr;
            const MMRESULT r = midiOutOpen(&h, index, 0, 0, CALLBACK_NULL);
            if (r != MMSYSERR_NOERROR) return error = openError(r), false;
            outs_[name] = h;
            return true;
        }
        if (ins_.count(name)) return true;
        auto in = std::make_unique<In>();
        in->self = this;
        in->name = name;
        const MMRESULT r = midiInOpen(&in->h, index, DWORD_PTR(&WinMidi::inProc), DWORD_PTR(in.get()), CALLBACK_FUNCTION);
        if (r != MMSYSERR_NOERROR) return error = openError(r), false;
        for (int i = 0; i < kBuffers; ++i) {
            in->hdr[i].lpData = in->buf[i];
            in->hdr[i].dwBufferLength = kBufferSize;
            midiInPrepareHeader(in->h, &in->hdr[i], sizeof(MIDIHDR));
            midiInAddBuffer(in->h, &in->hdr[i], sizeof(MIDIHDR));
        }
        midiInStart(in->h);
        ins_[name] = std::move(in);
        return true;
    }

    void close(bool input, const std::string& name) override {
        std::unique_ptr<In> in;
        HMIDIOUT out = nullptr;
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
            midiOutReset(out);
            midiOutClose(out);
            return;
        }
        in->closing = true;
        midiInStop(in->h);
        midiInReset(in->h);  // hands back the SysEx buffers
        for (int i = 0; i < kBuffers; ++i) midiInUnprepareHeader(in->h, &in->hdr[i], sizeof(MIDIHDR));
        midiInClose(in->h);
    }

    void send(const std::string& output, const uint8_t* data, size_t n) override {
        std::lock_guard<std::mutex> lock(mutex_);
        auto it = outs_.find(output);
        if (it == outs_.end() || !n) return;
        if (data[0] != 0xF0) {
            DWORD m = 0;
            for (size_t i = 0; i < n && i < 3; ++i) m |= DWORD(data[i]) << (8 * i);
            midiOutShortMsg(it->second, m);
            return;
        }
        std::vector<char> copy(data, data + n);
        MIDIHDR h{};
        h.lpData = copy.data();
        h.dwBufferLength = DWORD(n);
        if (midiOutPrepareHeader(it->second, &h, sizeof h) != MMSYSERR_NOERROR) return;
        if (midiOutLongMsg(it->second, &h, sizeof h) == MMSYSERR_NOERROR) {
            // A few hundred bytes go out in well under 100 ms (3125 bytes/s on a DIN cable).
            for (int i = 0; i < 400 && !(h.dwFlags & MHDR_DONE); ++i) Sleep(1);
        }
        midiOutUnprepareHeader(it->second, &h, sizeof h);
    }

private:
    struct In {
        WinMidi* self = nullptr;
        std::string name;
        HMIDIIN h = nullptr;
        MIDIHDR hdr[kBuffers]{};
        char buf[kBuffers][kBufferSize]{};
        std::vector<uint8_t> sysex;  // a long message can span buffers
        bool closing = false;
    };

    static void CALLBACK inProc(HMIDIIN h, UINT msg, DWORD_PTR instance, DWORD_PTR p1, DWORD_PTR) {
        auto* in = reinterpret_cast<In*>(instance);
        const auto& cb = in->self->cb_;
        if (msg == MIM_DATA) {
            const uint8_t b[3] = {uint8_t(p1), uint8_t(p1 >> 8), uint8_t(p1 >> 16)};
            if (b[0] == 0xF8 || b[0] == 0xFE) return;  // clock, active sensing
            const int data = midiDataBytes(b[0]);
            if (data >= 0 && cb.message) cb.message(in->name, b, size_t(1 + data));
        } else if (msg == MIM_LONGDATA) {
            auto* hdr = reinterpret_cast<MIDIHDR*>(p1);
            const auto* d = reinterpret_cast<const uint8_t*>(hdr->lpData);
            for (DWORD i = 0; i < hdr->dwBytesRecorded; ++i) {
                if (d[i] == 0xF0) in->sysex.clear();
                if (in->sysex.size() < MidiParser::kMaxSysex) in->sysex.push_back(d[i]);
                if (d[i] == 0xF7) {
                    if (in->sysex.size() < MidiParser::kMaxSysex && in->sysex.front() == 0xF0 && cb.message)
                        cb.message(in->name, in->sysex.data(), in->sysex.size());
                    in->sysex.clear();
                }
            }
            if (!in->closing) midiInAddBuffer(h, hdr, sizeof(MIDIHDR));
        }
    }

    Callbacks cb_;
    std::mutex mutex_;
    std::map<std::string, std::unique_ptr<In>> ins_;
    std::map<std::string, HMIDIOUT> outs_;
};

}  // namespace

std::unique_ptr<MidiPorts> makeSystemMidi() { return std::make_unique<WinMidi>(); }

}  // namespace bridge
