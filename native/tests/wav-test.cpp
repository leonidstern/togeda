// WAV headers past 4 GB and the tempo in them (deeper recs 11 and 12), with no disk:
//
// - an export's header (daw::wavHeader) and a streamed one (daw::wav::streamHeader) stay plain RIFF under 4 GB and
//   turn RF64 past it, read back by our own decoder (dr_wav) over a 4.8 GB file that exists only as a reader;
// - withChunk puts bext, acid and iXML in before the data chunk of either kind, and the acid chunk reads back as the
//   tempo and beats Togeda, Live and Logic read.
//
//   wav-test
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

#include "daw/export.h"
#include "daw/media.h"
#include "daw/wav.h"

namespace wav = daw::wav;

namespace {
int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

// A WAV file that is only its header, zeros and a last frame of its own: big files with no disk.
class Virtual : public daw::media::Reader {
public:
    Virtual(std::vector<uint8_t> head, uint64_t data, std::vector<uint8_t> tail) : head_(std::move(head)), tail_(std::move(tail)), size_(head_.size() + data) {}
    size_t read(void* dst, size_t n) override {
        auto* out = static_cast<uint8_t*>(dst);
        const uint64_t tailAt = size_ - tail_.size();
        size_t k = 0;
        while (k < n && pos_ < size_) {
            const uint64_t end = pos_ < head_.size() ? head_.size() : pos_ < tailAt ? tailAt : size_;
            const size_t m = size_t(std::min<uint64_t>(n - k, end - pos_));
            if (pos_ < head_.size()) std::memcpy(out + k, head_.data() + pos_, m);
            else if (pos_ < tailAt) std::memset(out + k, 0, m);
            else std::memcpy(out + k, tail_.data() + (pos_ - tailAt), m);
            k += m, pos_ += m;
        }
        return k;
    }
    bool seek(int64_t off, int origin) override {
        const int64_t base = origin == 0 ? 0 : origin == 1 ? int64_t(pos_) : int64_t(size_);
        if (base + off < 0 || uint64_t(base + off) > size_) return false;
        pos_ = uint64_t(base + off);
        return true;
    }
    int64_t tell() override { return int64_t(pos_); }

private:
    std::vector<uint8_t> head_, tail_;
    uint64_t size_, pos_ = 0;
};

// The chunk `id` in a header (RIFF or RF64), or -1.
int find(const std::vector<uint8_t>& h, const char* id) {
    for (size_t at = 12; at + 8 <= h.size();) {
        if (!std::memcmp(h.data() + at, id, 4)) return int(at);
        const uint64_t size = wav::rd(h.data() + at + 4, 4);
        if (!std::memcmp(h.data() + at, "data", 4)) break;
        at += 8 + size + (size & 1);
    }
    return -1;
}

// Our decoder over a virtual file of `frames` 24-bit stereo frames at 96 kHz; the last frame is (0.5, -0.25).
void decodeBig(const std::vector<uint8_t>& head, uint64_t frames, const std::string& what) {
    const uint64_t data = frames * 6;
    const std::vector<uint8_t> last = {0x00, 0x00, 0x40, 0x00, 0x00, 0xE0};
    Virtual r(head, data, last);
    std::string err;
    auto dec = daw::media::Decoder::open(r, err);
    expect(dec && dec->info().frames == frames && dec->info().rate == 96000 && dec->info().channels == 2,
           what + ": our decoder reads its " + std::to_string(frames) + " frames" + (err.empty() ? "" : " (" + err + ")"));
    if (!dec) return;
    float f[4] = {9, 9, 9, 9};
    const bool sought = dec->seekFrame(frames - 1);
    const size_t n = dec->read(f, 2);
    expect(sought && n == 1 && f[0] == 0.5f && f[1] == -0.25f, what + ": and its last frame, past 4 GB (" + std::to_string(f[0]) + ", " + std::to_string(f[1]) + ")");
}
}  // namespace

int main() {
    // ---- Exports' headers ----
    uint8_t h[daw::kWavHeaderMax];
    expect(daw::wavHeader(h, 2, 48000, daw::SampleFormat::Int24, 10) == 44 && !std::memcmp(h, "RIFF", 4), "a short export: the plain 44-byte RIFF header");
    const uint64_t frames = 800'000'000;  // 24-bit stereo at 96 kHz: 4.8 GB, 2 h 19 min
    const int n = daw::wavHeader(h, 2, 96000, daw::SampleFormat::Int24, int64_t(frames));
    const uint64_t data = frames * 6;
    expect(n == 44 + wav::kDs64 && !std::memcmp(h, "RF64", 4) && wav::rd(h + 4, 4) == 0xFFFFFFFFu && !std::memcmp(h + 12, "ds64", 4),
           "past 4 GB: RF64 with a ds64 chunk right after WAVE");
    expect(wav::rd(h + 20, 8) == uint64_t(n) - 8 + data && wav::rd(h + 28, 8) == data && wav::rd(h + 36, 8) == frames && wav::rd(h + n - 4, 4) == 0xFFFFFFFFu,
           "its ds64 says the RIFF, data and frame counts; the data chunk's own size is all ones");
    const int nf = daw::wavHeader(h, 2, 48000, daw::SampleFormat::Float32, 600'000'000);
    expect(nf == daw::kWavHeaderMax && !std::memcmp(h, "RF64", 4) && !std::memcmp(h + 12 + wav::kDs64 + 26, "fact", 4),
           "a float export past 4 GB keeps its fact chunk");
    decodeBig(std::vector<uint8_t>(h, h + daw::wavHeader(h, 2, 96000, daw::SampleFormat::Int24, int64_t(frames))), frames, "an RF64 export");

    // ---- Streamed headers (takes, the picture's guide track) ----
    uint8_t s[wav::kStreamHeader];
    wav::streamHeader(s, false, 2, 96000, 24, 600);
    expect(!std::memcmp(s, "RIFF", 4) && wav::rd(s + 4, 4) == 72 + 600 && !std::memcmp(s + 12, "JUNK", 4) && wav::rd(s + 76, 4) == 600,
           "a streamed file under 4 GB: RIFF with a JUNK chunk keeping the ds64's place");
    {
        Virtual small(std::vector<uint8_t>(s, s + sizeof s), 600, {0x00, 0x00, 0x40, 0x00, 0x00, 0xE0});
        std::string err;
        auto dec = daw::media::Decoder::open(small, err);
        expect(dec && dec->info().frames == 100, "and our decoder steps over the JUNK");
    }
    wav::streamHeader(s, false, 2, 96000, 24, data);
    expect(!std::memcmp(s, "RF64", 4) && !std::memcmp(s + 12, "ds64", 4) && wav::rd(s + 28, 8) == data, "past 4 GB the same 80 bytes turn RF64");
    decodeBig(std::vector<uint8_t>(s, s + sizeof s), frames, "an RF64 take");
    wav::streamHeader(s, true, 2, 48000, 32, 800, 100);
    expect(!std::memcmp(s, "RF64", 4) && s[56] == 3, "a test's small limit turns it RF64 too (a float take)");

    // ---- Chunks before the data: bext, acid, iXML ----
    {
        const int hn = daw::wavHeader(h, 2, 48000, daw::SampleFormat::Int24, 96000 * 2);
        std::vector<uint8_t> w(h, h + hn);
        const auto acid = wav::acidChunk(120.0, 8, 4, 4);
        w = wav::withChunk(w.data(), int(w.size()), acid);
        w = wav::withChunk(w.data(), int(w.size()), wav::ixmlChunk("Tempo 120 BPM, 4/4 & <more>"));
        const int a = find(w, "acid"), x = find(w, "iXML"), d = find(w, "data");
        expect(a > 0 && x > a && d > x, "acid and iXML go in before the data chunk");
        expect(wav::rd(w.data() + 4, 4) == w.size() - 8 + 96000 * 2 * 6, "the RIFF size grows by them");
        float bpm = 0;
        uint32_t tbits = uint32_t(wav::rd(w.data() + a + 28, 4));
        std::memcpy(&bpm, &tbits, 4);
        expect(bpm == 120.0f && wav::rd(w.data() + a + 20, 4) == 8 && wav::rd(w.data() + a + 26, 2) == 4 && wav::rd(w.data() + a + 24, 2) == 4 &&
                   (wav::rd(w.data() + a + 8, 4) & 1) == 0,
               "the acid chunk reads back: 120 BPM, 8 beats, 4/4, not a one-shot");
        const std::string xml(reinterpret_cast<const char*>(w.data() + x + 8), size_t(wav::rd(w.data() + x + 4, 4)));
        expect(xml.find("<NOTE>Tempo 120 BPM, 4/4 &amp; &lt;more&gt;</NOTE>") != std::string::npos && (wav::rd(w.data() + x + 4, 4) + 8 + (wav::rd(w.data() + x + 4, 4) & 1)) == size_t(d - x),
               "the iXML note is escaped and padded to an even size");
        // The whole file through our decoder: the chunks don't get in the way.
        std::vector<uint8_t> file = w;
        file.resize(w.size() + 96000 * 2 * 6);
        daw::media::MemoryReader mr(file.data(), file.size());
        std::string err;
        auto dec = daw::media::Decoder::open(mr, err);
        expect(dec && dec->info().frames == 96000 * 2, "a file with them decodes as before");
    }
    {
        const int hn = daw::wavHeader(h, 2, 96000, daw::SampleFormat::Int24, int64_t(frames));
        const uint64_t riff = wav::rd(h + 20, 8);
        auto w = wav::withChunk(h, hn, wav::acidChunk(93.5, 1000, 6, 8));
        expect(find(w, "acid") > 0 && wav::rd(w.data() + 20, 8) == riff + 32 && wav::rd(w.data() + 4, 4) == 0xFFFFFFFFu,
               "in an RF64 the chunk grows the ds64's RIFF size, the 32-bit one stays all ones");
        decodeBig(w, frames, "an RF64 export with an acid chunk");
    }
    {
        // A body just under 4 GB: wavHeader writes plain RIFF, and the chunk takes it past 4 GB. It turns RF64 then (its
        // 32-bit RIFF size wrapped to a few hundred bytes before).
        const uint64_t under = (wav::kRiffLimit - 36 - 100) / 6;  // frames: the RIFF body 100 bytes under the limit
        const int hn = daw::wavHeader(h, 2, 96000, daw::SampleFormat::Int24, int64_t(under));
        expect(!std::memcmp(h, "RIFF", 4), "a body just under 4 GB is plain RIFF");
        std::vector<uint8_t> bext(8 + 602, 0);
        std::memcpy(bext.data(), "bext", 4);
        wav::le(bext.data() + 4, 602, 4);
        auto w = wav::withChunk(h, hn, bext);
        const uint64_t body = uint64_t(w.size()) - 8 + under * 6;
        expect(!std::memcmp(w.data(), "RF64", 4) && !std::memcmp(w.data() + 12, "ds64", 4) && wav::rd(w.data() + 20, 8) == body &&
                   wav::rd(w.data() + 28, 8) == under * 6 && wav::rd(w.data() + 36, 8) == under && find(w, "bext") > 0,
               "a chunk that takes a RIFF past 4 GB makes it RF64, the ds64 saying the whole body (" + std::to_string(wav::rd(w.data() + 20, 8)) +
                   " of " + std::to_string(body) + ")");
        decodeBig(w, under, "a RIFF turned RF64 by its bext");
    }
    std::printf("%s\n", bad ? "FAILED" : "all passed");
    return bad ? 1 : 0;
}
