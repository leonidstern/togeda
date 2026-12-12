// togeda-render: a project's mix with no app and no window (headless
// agents, Leo 2026-11-28; crates/cli `bounce`). The
// same engine the Togeda window plays through (daw::Player, as
// services/NativeEngine.h runs it: native-engine-test checks the two give the
// same samples), run as fast as it goes into a WAV.
//
//   togeda-render <snapshot.esn1> <sources.tsv> <frames> <out.wav | -> [--from <frame>]
//                 [--stem <track>=<out.wav>]... [--heard]
//   togeda-render probe <file>
//   togeda-render au
//   togeda-render beats <file>
//   togeda-render onsets <file>      transients in 48 kHz frames (Quantize Audio)
//   togeda-render music <file> [--bars]  chords by bar, sections, tempo and key over time (--bars: only those)
//   togeda-render analyze-wav <file> [--section <start>:<end>:<name>]...
//   togeda-render <snapshot.esn1> <sources.tsv> <frames> - --analyze [--section <start>:<end>:<name>]...
//
// sources.tsv: one line per engine source, "<id>\t<sha256>\t<file>". The
// snapshot is what the page sends the engine (ESN1). Files are decoded on
// all cores (the engine's media code, resampled to 48 kHz as the app does).
// Writes 24-bit stereo 48 kHz and prints one JSON line: frames, seconds,
// LUFS, true peak, sample peak, missing files. Plug-ins aren't played (dry).
// --from: start at that frame (a range: <frames> long from there). --stem:
// a track's stem as the app's Export makes it (daw::exportView: For Mixing,
// or As Heard with --heard), one file each; the files are decoded once for
// all of them. "-" for the mix: stems only. One JSON line per file, the mix
// first. TOGEDA_RENDER_TIMES=1 prints where the time went (stderr).
//
// au: the Audio Units effects installed (Mac), one JSON line each, as the
// app lists them: {"id":"AU:aufx:dely:appl","name","vendor","category"}.
//
// probe: an audio file's format from its header (no decode), for import:
// {"rate","channels","frames"}, or {"error"} with exit code 2.
#include <algorithm>
#include <array>
#include <map>
#include <optional>
#include <atomic>
#include <chrono>
#include <cerrno>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <condition_variable>
#include <deque>
#include <mutex>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <set>
#include <string>
#include <thread>
#include <vector>
#include <cstring>
#include <memory>
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

#ifdef __APPLE__
#include <AudioToolbox/AudioToolbox.h>
#endif

#include "daw/export.h"
#include "daw/fft.h"
#include "daw/media.h"
#include "daw/player.h"
#include "daw/median.h"
#include "daw/snapshot_io.h"
#include "daw/vecmath.h"

#include "Decode.h"
#include "DeviceHost.h"
#include "daw/wav.h"

#ifndef M_PI  // MSVC defines it only with _USE_MATH_DEFINES
#define M_PI 3.14159265358979323846
#endif

namespace fs = std::filesystem;

namespace {

constexpr int kRate = 48000;

using bridge::FileReader;
using bridge::Decoded;
using bridge::decode;
using bridge::warp;
using daw::media::fft;

std::string esc(const std::string& s);
// The decode cache (Fable's audit, headless speed round 2): a printed bounce ran togeda-render three or four
// times and each run decoded, resampled and warped every file again (450 of 509 ms on a 14-stem session). With
// TOGEDA_DECODED_DIR set (togeda.ts: the project's Bounced Files/.render/decoded), each file's planar 48 kHz
// samples, and each warp render's, are kept there under a key of the file's path, size and time (and the warp's
// map and settings), "TGD1" + channels + frames + the samples, and mapped back next time: the same samples.
const char kDecodedMagic[4] = {'T', 'G', 'D', '1'};
std::string decodedKey(const fs::path& path, const std::string& extra) {
    std::error_code ec;
    const auto size = fs::file_size(path, ec);
    const auto time = fs::last_write_time(path, ec).time_since_epoch().count();
    std::string k = path.string() + "|" + std::to_string((unsigned long long)size) + "|" + std::to_string((long long)time) + "|dec1|" + extra;
    uint64_t h1 = 1469598103934665603ull, h2 = 1099511628211ull;  // two FNV-1a passes: a 128-bit name
    for (unsigned char c : k) h1 = (h1 ^ c) * 1099511628211ull;
    for (auto it = k.rbegin(); it != k.rend(); ++it) h2 = (h2 ^ uint64_t(*it)) * 1469598103934665603ull;
    char name[40];
    std::snprintf(name, sizeof name, "%016llx%016llx", (unsigned long long)h1, (unsigned long long)h2);
    return name;
}
bool keptDecode(const fs::path& file, Decoded& d) {
    const int fd = ::open(file.c_str(), O_RDONLY);
    if (fd < 0) return false;
    struct stat st{};
    if (::fstat(fd, &st) != 0 || st.st_size < 16) return ::close(fd), false;
    void* m = ::mmap(nullptr, size_t(st.st_size), PROT_READ, MAP_PRIVATE, fd, 0);
    ::close(fd);
    if (m == MAP_FAILED) return false;
    const size_t len = size_t(st.st_size);
    const char* p = static_cast<const char*>(m);
    int32_t ch;
    int64_t frames;
    std::memcpy(&ch, p + 4, 4), std::memcpy(&frames, p + 8, 8);
    if (std::memcmp(p, kDecodedMagic, 4) != 0 || ch < 1 || frames < 0 || 16 + size_t(ch) * size_t(frames) * sizeof(float) != len)
        return ::munmap(m, len), false;
    d.mapped = std::shared_ptr<void>(m, [len](void* q) { ::munmap(q, len); });
    d.view = reinterpret_cast<const float*>(p + 16);
    d.channels = ch, d.frames = frames;
    return true;
}
void keepDecode(const fs::path& file, const Decoded& d) {
    std::error_code ec;
    fs::create_directories(file.parent_path(), ec);
    const fs::path tmp = file.string() + ".part" + std::to_string(std::hash<std::thread::id>{}(std::this_thread::get_id()));
    {
        std::ofstream out(tmp, std::ios::binary);
        const int32_t ch = d.channels;
        const int64_t frames = d.frames;
        out.write(kDecodedMagic, 4);
        out.write(reinterpret_cast<const char*>(&ch), 4);
        out.write(reinterpret_cast<const char*>(&frames), 8);
        out.write(reinterpret_cast<const char*>(d.data()), std::streamsize(size_t(ch) * size_t(frames) * sizeof(float)));
        if (!out) return (void)fs::remove(tmp, ec);
    }
    fs::rename(tmp, file, ec);
    if (ec) fs::remove(tmp, ec);
}

int listAu() {
#ifdef __APPLE__
    const auto cc = [](OSType t) { std::string s(4, ' '); for (int i = 0; i < 4; ++i) s[size_t(i)] = char((t >> (24 - 8 * i)) & 0xff); return s; };
    for (OSType type : {kAudioUnitType_Effect, kAudioUnitType_MusicEffect, kAudioUnitType_MusicDevice}) {
        AudioComponentDescription want = {};
        want.componentType = type;
        for (AudioComponent c = AudioComponentFindNext(nullptr, &want); c; c = AudioComponentFindNext(c, &want)) {
            AudioComponentDescription d = {};
            if (AudioComponentGetDescription(c, &d) != noErr) continue;
            CFStringRef cfName = nullptr;
            std::string full;
            if (AudioComponentCopyName(c, &cfName) == noErr && cfName) {
                char buf[512];
                if (CFStringGetCString(cfName, buf, sizeof buf, kCFStringEncodingUTF8)) full = buf;
                CFRelease(cfName);
            }
            // "Vendor: Name", as Apple writes it.
            const auto colon = full.find(": ");
            const std::string vendor = colon == std::string::npos ? "" : full.substr(0, colon), name = colon == std::string::npos ? full : full.substr(colon + 2);
            std::printf("{\"id\":\"AU:%s:%s:%s\",\"format\":\"AU\",\"name\":\"%s\",\"vendor\":\"%s\",\"category\":\"%s\"}\n", esc(cc(d.componentType)).c_str(),
                        esc(cc(d.componentSubType)).c_str(), esc(cc(d.componentManufacturer)).c_str(), esc(name).c_str(), esc(vendor).c_str(),
                        type == kAudioUnitType_Effect ? "Effect" : type == kAudioUnitType_MusicEffect ? "Music Effect" : "Instrument");
        }
    }
#endif
    return 0;
}

// The stretch features reads: up to 2 minutes from the 15% mark, in 48 kHz frames.
void featureWindow(long long all, long long& from, long long& len) {
    len = std::min<long long>(all, 120LL * kRate), from = all > len ? std::min<long long>(all - len, (long long)(all * 0.15)) : 0;
}

#ifdef __APPLE__
// What our decoders refuse (m4a/AAC/ALAC/CAF, AIFC with compressed audio) through Apple's ExtAudioFile, at 48 kHz:
// the whole file, or with `stretch` only features' window (Leo 2026-12-01, "give": every command that reads a file
// takes the same formats as find similar). `seconds` is the whole file's length.
bool appleRead(const char* path, Decoded& d, double& seconds, bool stretch, int rate = kRate) {
    CFURLRef url = CFURLCreateFromFileSystemRepresentation(nullptr, reinterpret_cast<const UInt8*>(path), CFIndex(std::strlen(path)), false);
    if (!url) return false;
    ExtAudioFileRef in = nullptr;
    const OSStatus opened = ExtAudioFileOpenURL(url, &in);
    CFRelease(url);
    if (opened || !in) return false;
    const std::unique_ptr<OpaqueExtAudioFile, OSStatus (*)(ExtAudioFileRef)> owner(in, &ExtAudioFileDispose);
    AudioStreamBasicDescription file{};
    UInt32 size = sizeof file;
    SInt64 fileFrames = 0;
    if (ExtAudioFileGetProperty(in, kExtAudioFileProperty_FileDataFormat, &size, &file) || file.mSampleRate <= 0) return false;
    size = sizeof fileFrames;
    if (ExtAudioFileGetProperty(in, kExtAudioFileProperty_FileLengthFrames, &size, &fileFrames) || fileFrames <= 0) return false;
    const int ch = int(std::clamp<UInt32>(file.mChannelsPerFrame, 1, 32));
    AudioStreamBasicDescription pcm{};  // floats at `rate` (48 kHz): the file's converter resamples
    pcm.mSampleRate = rate;
    pcm.mFormatID = kAudioFormatLinearPCM;
    pcm.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    pcm.mChannelsPerFrame = UInt32(ch);
    pcm.mBitsPerChannel = 32;
    pcm.mBytesPerFrame = pcm.mBytesPerPacket = 4 * UInt32(ch);
    pcm.mFramesPerPacket = 1;
    if (ExtAudioFileSetProperty(in, kExtAudioFileProperty_ClientDataFormat, sizeof pcm, &pcm)) return false;
    const long long all = (long long)std::ceil(double(fileFrames) * rate / file.mSampleRate);
    long long from = 0, len = all;
    if (stretch) featureWindow(all, from, len);
    // ExtAudioFileSeek counts in the file's own frames; the reads that follow come out at `rate`.
    if (from > 0 && ExtAudioFileSeek(in, SInt64(double(from) * file.mSampleRate / rate))) return false;
    std::vector<float> inter(size_t(len) * size_t(ch));
    size_t got = 0;
    while (got < size_t(len)) {
        AudioBufferList list{};
        list.mNumberBuffers = 1;
        list.mBuffers[0].mNumberChannels = UInt32(ch);
        UInt32 n = UInt32(std::min<size_t>(8192, size_t(len) - got));
        list.mBuffers[0].mDataByteSize = n * 4 * UInt32(ch);
        list.mBuffers[0].mData = inter.data() + got * size_t(ch);
        if (ExtAudioFileRead(in, &n, &list) || n == 0) break;
        got += n;
    }
    seconds = double(fileFrames) / file.mSampleRate;
    d.planar.assign(got * size_t(ch), 0.0f), d.channels = ch, d.frames = (long long)got;
    for (size_t i = 0; i < got; ++i)
        for (size_t c = 0; c < size_t(ch); ++c) d.planar[c * got + i] = inter[i * size_t(ch) + c];
    return got > 0;
}
#endif

// A whole file at `rate` (48 kHz): our decoders, else Apple's on a Mac.
bool decodeAny(const fs::path& path, Decoded& d, int rate = kRate) {
    if (decode(path, d, rate)) return true;
#ifdef __APPLE__
    double seconds = 0;
    return appleRead(path.c_str(), d, seconds, false, rate);
#else
    return false;
#endif
}

// A file's own sample rate from its header (0: not audio): our decoders, else Apple's on a Mac.
int fileRate(const fs::path& path) {
    if (std::FILE* f = std::fopen(path.c_str(), "rb")) {
        FileReader reader(f);
        std::string error;
        auto dec = daw::media::Decoder::open(reader, error);
        const int r = dec ? int(dec->info().rate) : 0;
        dec.reset();
        std::fclose(f);
        if (r > 0) return r;
    }
#ifdef __APPLE__
    if (CFURLRef url = CFURLCreateFromFileSystemRepresentation(nullptr, reinterpret_cast<const UInt8*>(path.c_str()), CFIndex(std::strlen(path.c_str())), false)) {
        ExtAudioFileRef in = nullptr;
        const OSStatus opened = ExtAudioFileOpenURL(url, &in);
        CFRelease(url);
        if (!opened && in) {
            AudioStreamBasicDescription fmt{};
            UInt32 size = sizeof fmt;
            const bool ok = !ExtAudioFileGetProperty(in, kExtAudioFileProperty_FileDataFormat, &size, &fmt);
            ExtAudioFileDispose(in);
            if (ok && fmt.mSampleRate > 0) return int(std::lround(fmt.mSampleRate));
        }
    }
#endif
    return 0;
}

int probe(const char* path) {
    std::FILE* f = std::fopen(path, "rb");
    if (!f) return std::printf("{\"error\":\"can't open\"}\n"), 2;
    FileReader reader(f);
    std::string error;
    auto dec = daw::media::Decoder::open(reader, error);
    if (!dec) {
        std::fclose(f);
#ifdef __APPLE__
        // Apple's decoder for what ours refuse: its header only, no decode.
        if (CFURLRef url = CFURLCreateFromFileSystemRepresentation(nullptr, reinterpret_cast<const UInt8*>(path), CFIndex(std::strlen(path)), false)) {
            ExtAudioFileRef in = nullptr;
            const OSStatus opened = ExtAudioFileOpenURL(url, &in);
            CFRelease(url);
            if (!opened && in) {
                AudioStreamBasicDescription fmt{};
                SInt64 frames = 0;
                UInt32 size = sizeof fmt;
                const bool ok = !ExtAudioFileGetProperty(in, kExtAudioFileProperty_FileDataFormat, &size, &fmt) && fmt.mSampleRate > 0 &&
                                (size = sizeof frames, !ExtAudioFileGetProperty(in, kExtAudioFileProperty_FileLengthFrames, &size, &frames));
                ExtAudioFileDispose(in);
                if (ok) return std::printf("{\"rate\":%u,\"channels\":%u,\"frames\":%llu}\n", unsigned(fmt.mSampleRate), unsigned(fmt.mChannelsPerFrame), (unsigned long long)frames), 0;
            }
        }
#endif
        return std::printf("{\"error\":\"not audio\"}\n"), 2;
    }
    const auto info = dec->info();
    std::fclose(f);
    std::printf("{\"rate\":%u,\"channels\":%u,\"frames\":%llu}\n", info.rate, info.channels, (unsigned long long)info.frames);
    return 0;
}

std::vector<uint8_t> readAll(const char* path) {
    std::ifstream f(path, std::ios::binary);
    return std::vector<uint8_t>((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
}

std::string esc(const std::string& s) {
    std::string o;
    for (char c : s) o += (c == '"' || c == '\\') ? std::string("\\") + c : std::string(1, c);
    return o;
}

// What an agent can't hear, in numbers: the mix's loudness (and each section's),
// peaks and clipped samples, low/mid/high balance, silent stretches, mono
// compatibility, and each track's level in the mix (As Heard). One JSON object.
struct Biquad {
    double b0, b1, b2, a1, a2, z1 = 0, z2 = 0;
    double run(double x) {
        const double y = b0 * x + z1;
        z1 = b1 * x - a1 * y + z2;
        z2 = b2 * x - a2 * y;
        return y;
    }
};
Biquad rbj(bool high, double f, double rate) {
    const double w = 2 * M_PI * f / rate, c = std::cos(w), al = std::sin(w) / (2 * 0.7071), a0 = 1 + al;
    Biquad q{};
    if (high) q.b0 = (1 + c) / 2 / a0, q.b1 = -(1 + c) / a0, q.b2 = (1 + c) / 2 / a0;
    else q.b0 = (1 - c) / 2 / a0, q.b1 = (1 - c) / a0, q.b2 = (1 - c) / 2 / a0;
    q.a1 = -2 * c / a0, q.a2 = (1 - al) / a0;
    return q;
}
std::string num1(double v) { return std::isfinite(v) ? std::to_string(std::round(v * 10) / 10) : std::string("null"); }

// More of what an agent can't hear (Leo 2026-11-28, compare recs): the tone in ten
// octave bands (31 Hz to 16 kHz, dB against the whole), dynamics (crest factor,
// transients a second, "punch": the median peak over RMS of 50 ms pieces), the
// tempo (daw::media::findBeats) and the key (a chroma of the spectrum against
// the Krumhansl-Kessler profiles). A JSON fragment, starting with a comma.
// fn(i) for i in [0, n) on all cores, in contiguous chunks; fn writes only its own i's results, so the
// output is the same as one loop's.
template <class F>
void parallelFor(size_t n, F&& fn, size_t grain = 64) {
    const size_t nt = std::max<size_t>(1, std::min<size_t>(std::thread::hardware_concurrency(), n / grain));
    if (nt <= 1) { for (size_t i = 0; i < n; ++i) fn(i); return; }
    std::vector<std::thread> pool;
    for (size_t t = 0; t < nt; ++t)
        pool.emplace_back([&, t] { for (size_t i = n * t / nt, e = n * (t + 1) / nt; i < e; ++i) fn(i); });
    for (auto& th : pool) th.join();
}
std::string toneAndTime(const std::vector<float>& l, const std::vector<float>& r, long long frames) {
    constexpr size_t N = 8192;
    std::vector<double> power(N / 2, 0.0), re(N), im(N), win(N);
    for (size_t i = 0; i < N; ++i) win[i] = 0.5 - 0.5 * std::cos(2 * M_PI * double(i) / double(N - 1));
    const long long cap = std::min<long long>(frames, 10LL * 60 * kRate);
    for (long long at = 0; at + (long long)N <= cap; at += N / 2) {
        for (size_t i = 0; i < N; ++i) re[i] = 0.5 * (l[size_t(at) + i] + r[size_t(at) + i]) * win[i], im[i] = 0;
        fft(re, im);
        for (size_t k = 0; k < N / 2; ++k) power[k] += re[k] * re[k] + im[k] * im[k];
    }
    double total = 0;
    for (double p : power) total += p;
    const double centers[10] = {31.5, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000};
    std::string bands;
    for (double c : centers) {
        double e = 0;
        for (size_t k = 1; k < N / 2; ++k) {
            const double f = double(k) * kRate / double(N);
            if (f >= c / std::sqrt(2.0) && f < c * std::sqrt(2.0)) e += power[k];
        }
        bands += (bands.empty() ? "" : ",") + std::string("{\"hz\":") + std::to_string(int(c)) + ",\"db\":" + num1(total > 0 && e > 0 ? 10 * std::log10(e / total) : -INFINITY) + "}";
    }
    // Key: a chroma of 65 Hz to 2 kHz, correlated with the major and minor profiles in each of the 12 keys.
    double chroma[12] = {};
    for (size_t k = 1; k < N / 2; ++k) {
        const double f = double(k) * kRate / double(N);
        if (f < 65 || f > 2000) continue;
        const int pc = int(std::lround(12 * std::log2(f / 440.0) + 69)) % 12;
        chroma[(pc + 12) % 12] += std::sqrt(power[k]);
    }
    const double major[12] = {6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88};
    const double minor[12] = {6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17};
    const char* names[12] = {"C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"};
    const auto corr = [&](const double* prof, int root) {
        double mx = 0, my = 0;
        for (int i = 0; i < 12; ++i) mx += chroma[(i + root) % 12], my += prof[i];
        mx /= 12, my /= 12;
        double sxy = 0, sxx = 0, syy = 0;
        for (int i = 0; i < 12; ++i) {
            const double x = chroma[(i + root) % 12] - mx, y = prof[i] - my;
            sxy += x * y, sxx += x * x, syy += y * y;
        }
        return sxx > 0 && syy > 0 ? sxy / std::sqrt(sxx * syy) : 0.0;
    };
    double best = -2;
    std::string key = "";
    for (int root = 0; root < 12; ++root)
        for (int m = 0; m < 2; ++m) {
            const double c = corr(m ? minor : major, root);
            if (c > best) best = c, key = std::string(names[root]) + (m ? "m" : "");
        }
    // Dynamics: crest factor, transients a second, and punch.
    double sum = 0, pk = 0;
    for (long long i = 0; i < frames; ++i) {
        const double a = l[size_t(i)], b = r[size_t(i)];
        sum += 0.5 * (a * a + b * b), pk = std::max(pk, std::max(std::fabs(a), std::fabs(b)));
    }
    const double rmsDb = frames > 0 && sum > 0 ? 10 * std::log10(sum / double(frames)) : -INFINITY, crest = pk > 0 ? 20 * std::log10(pk) - rmsDb : 0;
    std::vector<double> punches;
    for (long long at = 0; at + kRate / 20 <= frames; at += kRate / 20) {
        double e = 0, p = 0;
        for (long long i = at; i < at + kRate / 20; ++i) {
            const double v = 0.5 * (l[size_t(i)] + r[size_t(i)]);
            e += v * v, p = std::max(p, std::fabs(v));
        }
        if (e > 1e-9) punches.push_back(20 * std::log10(p) - 10 * std::log10(e / double(kRate / 20)));
    }
    std::sort(punches.begin(), punches.end());
    const double punch = punches.empty() ? 0 : punches[punches.size() / 2];
    const long long tcap = std::min<long long>(frames, 4LL * 60 * kRate);
    // findOnsets and findBeats mix their channels as (l + r) / 2, which is this mono exactly: half the copy.
    std::vector<float> mix(static_cast<size_t>(tcap));
    for (long long i = 0; i < tcap; ++i) mix[size_t(i)] = 0.5f * (l[size_t(i)] + r[size_t(i)]);
    const auto onsets = daw::media::findOnsets(mix.data(), size_t(tcap), 1, kRate);
    const auto beats = daw::media::findBeats(mix.data(), size_t(tcap), 1, kRate);
    char out[400];
    std::snprintf(out, sizeof out, ",\"dynamics\":{\"crestDb\":%s,\"punchDb\":%s,\"transientsPerSecond\":%.2f},\"tempo\":{\"bpm\":%.1f,\"confidence\":%.2f},\"key\":{\"name\":\"%s\",\"confidence\":%.2f}",
                  num1(crest).c_str(), num1(punch).c_str(), tcap > 0 ? double(onsets.size()) / (double(tcap) / kRate) : 0.0, beats.bpm, beats.confidence, key.c_str(), best);
    return ",\"bands\":[" + bands + "]" + out;
}

// findBeats' stretches as JSON: [{"at": seconds, "bpm", "sure": 0..1, "rival": the next best tempo}].
static std::string stretchesJson(const daw::media::BeatGrid& g, double rate) {
    std::string out;
    char one[160];
    for (const auto& st : g.stretches) {
        std::snprintf(one, sizeof one, "%s{\"at\":%.2f,\"bpm\":%.1f,\"sure\":%.2f,\"rival\":%.1f}", out.empty() ? "" : ",", double(st.frame) / rate, st.bpm, st.sure, st.rivalBpm);
        out += one;
    }
    return "[" + out + "]";
}

// A reference as music (Leo 2026-11-28, "do recs" for composing like a reference): its
// beats and bars (findBeats), the chord of each bar (a chroma against major and
// minor triads, a bass chroma for the root), its sections (where the bars'
// loudness, tone and harmony change, lettered by likeness), and tempo and key
// over time (every 8 bars). One JSON object.
// The ear (Leo 2026-11-28, "taste ear" 2-4): what a listener hears bar by bar. Per bar, in 16 steps: loudness
// (dB RMS), brightness (share over 4 kHz) and hits (spectral flux of all bands against the song's median);
// onsets a second in three bands (under 150 Hz, to 4 kHz, over), each band's level, and how noisy it is
// (spectral flatness 100 Hz-10 kHz). Then a bar-by-bar self-similarity (chroma, hit pattern, loudness,
// brightness, band balance) for Foote's novelty (a 4-bar checkerboard), runs of bars that barely change
// ("still") and stretches that copy earlier bars ("copies"). A JSON object; togeda.ts reads it as music.
constexpr double kCopy = 0.035, kStill = 0.09;  // bar distances (0 same, 1 nothing alike): measured on loops and songs
std::string earOf(const std::vector<float>& mono, const float* chL, const float* chR, long long frames, const std::vector<std::array<long long, 2>>& spans, const std::vector<std::array<double, 12>>& chromaOf) {
    constexpr size_t M = 1024, HM = 256;
    const size_t nF = frames >= (long long)M ? size_t((frames - (long long)M) / (long long)HM + 1) : 0;
    std::vector<std::array<float, 3>> pw(nF), fx(nF);
    std::vector<float> flat(nF), total(nF);
    // For the vibe read: each frame's spectral centroid (Hz, 100 Hz-16 kHz), its share of 2-5 kHz (harshness), the
    // share of 100 Hz-8 kHz bins within 40 dB of its loudest (partial density: saturation fills the spectrum), and its
    // high band's flatness (noise over 4 kHz: hiss and grit).
    std::vector<float> cen(nF), harsh(nF), dens(nF), hiFlat(nF), voice(nF), mud(nF);
    {
        std::vector<double> w(M);
        for (size_t i = 0; i < M; ++i) w[i] = 0.5 - 0.5 * std::cos(2 * M_PI * double(i) / double(M - 1));
        // A floor 50 dB under the song's average bin (Parseval: about 0.75 M times the mean square): the log rises of
        // near-silent bins aren't hits, or a quiet break would be as busy as a drop.
        double ms = 0;
        for (long long i = 0; i < frames; ++i) ms += double(mono[size_t(i)]) * mono[size_t(i)] / double(frames);
        const double floor = std::max(1e-10, 1e-5 * 0.75 * double(M) * ms);
        // Which bins fall in which band, worked out once with the same comparisons on each bin's Hz.
        enum : unsigned { kCen = 1, kHarsh = 2, kMud = 4, kDens = 8, kHi = 16, kVoice = 32, kFlux = 64, kFlat = 128 };
        struct Bin { double hz; unsigned in; int band; };
        std::vector<Bin> bin(M / 2);
        for (size_t k = 1; k < M / 2; ++k) {
            const double hz = double(k) * kRate / double(M);
            unsigned in = 0;
            if (hz >= 100 && hz < 16000) in |= kCen;
            if (hz >= 2000 && hz < 5000) in |= kHarsh;
            if (hz >= 200 && hz < 500) in |= kMud;
            if (hz >= 100 && hz < 8000) in |= kDens;
            if (hz >= 4000 && hz < 16000) in |= kHi;
            if (hz >= 150 && hz < 4000) in |= kVoice;
            if (hz >= 30 && hz < 16000) in |= kFlux;
            if (hz >= 100 && hz < 10000) in |= kFlat;
            bin[k] = {hz, in, hz < 150 ? 0 : hz < 4000 ? 1 : 2};
        }
        // The only thing a frame takes from the one before is each bin's log (prev), so frames go in chunks on all
        // cores: a chunk first works out the frame before it, to seed prev, and stores nothing for it.
        constexpr size_t kChunk = 128;
        const size_t nChunks = (nF + kChunk - 1) / kChunk;
        parallelFor(nChunks, [&](size_t ci) {
            std::vector<double> re(M), im(M), prev(M / 2, std::log10(floor)), qv(M / 2), lgv(M / 2), lnv(M / 2);
            const auto spectrum = [&](size_t f) {
                for (size_t i = 0; i < M; ++i) re[i] = mono[f * HM + i] * w[i], im[i] = 0;
                fft(re, im);
            };
            const size_t f0 = ci * kChunk, f1 = std::min(nF, f0 + kChunk);
            if (f0 > 0) {
                spectrum(f0 - 1);
                for (size_t k = 1; k < M / 2; ++k) if (bin[k].in & kFlux) prev[k] = std::log10(re[k] * re[k] + im[k] * im[k] + floor);
            }
            for (size_t f = f0; f < f1; ++f) {
                spectrum(f);
                std::array<double, 3> p{}, d{};
                double lsum = 0, asum = 0, n = 0, cw = 0, cs = 0, h25 = 0, m25 = 0, qmax = 0, hl = 0, ha = 0, hn = 0, vw = 0, vs = 0;
                for (size_t k = 1; k < M / 2; ++k) if (bin[k].in & kDens) qmax = std::max(qmax, re[k] * re[k] + im[k] * im[k]);
                size_t dn = 0, dall = 0;
                // Every bin's power and its logs first, all at once (vForce on a Mac), then the sums in bin order.
                for (size_t k = 1; k < M / 2; ++k) {
                    const double q = re[k] * re[k] + im[k] * im[k];
                    qv[k] = q, lgv[k] = q + floor, lnv[k] = q + 1e-12;
                }
                daw::vec::log10d(lgv.data() + 1, M / 2 - 1);
                daw::vec::lnd(lnv.data() + 1, M / 2 - 1);
                for (size_t k = 1; k < M / 2; ++k) {
                    const unsigned in = bin[k].in;
                    const double hz = bin[k].hz, q = qv[k];
                    if (in & kCen) cw += hz * q, cs += q;
                    if (in & kHarsh) h25 += q;
                    if (in & kMud) m25 += q;
                    if (in & kDens) { dall++; if (q > qmax * 1e-4) dn++; }
                    if (in & kVoice) vw += hz * q, vs += q;
                    if (in & kFlux) {
                        const double lg = lgv[k];
                        p[size_t(bin[k].band)] += q;
                        if (lg - prev[k] > 0) d[size_t(bin[k].band)] += lg - prev[k];
                        prev[k] = lg;
                    }
                    if (in & (kHi | kFlat)) {
                        const double lq = lnv[k];
                        if (in & kHi) hl += lq, ha += q, hn += 1;
                        if (in & kFlat) lsum += lq, asum += q, n += 1;
                    }
                }
                for (int b = 0; b < 3; ++b) pw[f][size_t(b)] = float(p[size_t(b)]), fx[f][size_t(b)] = float(d[size_t(b)]);
                total[f] = float(d[0] + d[1] + d[2]);
                flat[f] = asum > 1e-9 && n ? float(std::exp(lsum / n) / (asum / n)) : 0.f;
                mud[f] = cs > 0 ? float(m25 / cs) : 0.f;
                cen[f] = cs > 0 ? float(cw / cs) : 0.f, harsh[f] = cs > 0 ? float(h25 / cs) : 0.f, dens[f] = dall ? float(double(dn) / double(dall)) : 0.f;
                hiFlat[f] = ha > 1e-12 && hn ? float(std::exp(hl / hn) / (ha / hn)) : 0.f, voice[f] = vs > 0 ? float(vw / vs) : 0.f;
            }
        }, 1);
    }
    // Onsets per band: its flux a bin, smoothed over 6 frames (32 ms: a saw bass's period ripple isn't a hit), a peak
    // over its neighbours (±8 frames) and 0.6 of its spread over the local mean (±40 frames), 80 ms apart.
    std::vector<std::vector<size_t>> onsets(3);
    {
        std::array<double, 3> bins{};
        for (size_t k = 1; k < M / 2; ++k) { const double hz = double(k) * kRate / double(M); if (hz >= 30 && hz < 16000) bins[hz < 150 ? 0 : hz < 4000 ? 1 : 2] += 1; }
        for (int b = 0; b < 3; ++b) {
            std::vector<double> sm(nF, 0);
            double run = 0;
            for (size_t f = 0; f < nF; ++f) {
                run += fx[f][size_t(b)] / bins[size_t(b)];
                if (f >= 6) run -= fx[f - 6][size_t(b)] / bins[size_t(b)];
                if (f >= 3) sm[f - 3] = run / 6;  // centred: frames f-3 .. f+2
            }
            double mu = 0, sd = 0;
            for (double v : sm) mu += v / double(std::max<size_t>(1, nF));
            for (double v : sm) sd += (v - mu) * (v - mu) / double(std::max<size_t>(1, nF));
            sd = std::sqrt(sd);
            size_t last = 0;
            const size_t gap = size_t(0.08 * kRate / double(HM));
            for (size_t f = 8; f + 8 < nF; ++f) {
                const double v = sm[f];
                bool peak = v > 0;
                for (size_t k = f - 8; k <= f + 8 && peak; ++k) if (sm[k] > v) peak = false;
                if (!peak) continue;
                double m = 0;
                const size_t a = f >= 40 ? f - 40 : 0, z = std::min(nF, f + 41);
                for (size_t k = a; k < z; ++k) m += sm[k];
                m /= double(z - a);
                if (v < m + 0.6 * sd || (!onsets[size_t(b)].empty() && f - last < gap)) continue;
                // The hit itself: the frame of the most raw flux under the smoothing's window (a plateau's first frame is early).
                size_t at = f;
                for (size_t k = f >= 2 ? f - 2 : 0; k <= std::min(nF - 1, f + 3); ++k) if (fx[k][size_t(b)] > fx[at][size_t(b)]) at = k;
                onsets[size_t(b)].push_back(at), last = f;
            }
        }
    }
    std::vector<float> tot(total);
    std::nth_element(tot.begin(), tot.begin() + long(tot.size() / 2), tot.end());
    const double medHit = tot.empty() ? 1 : std::max(1e-6, double(tot[tot.size() / 2]));
    const size_t N = spans.size();
    struct EB { std::array<double, 16> db, bright, hit; std::array<std::string, 3> steps{std::string(16, '.'), std::string(16, '.'), std::string(16, '.')}; std::array<double, 3> on, band; double flat, level, width, pan, cen, dip; };
    std::vector<EB> eb(N);
    // A frame's rise is heard where its window ends (a hit shows in the first frame that holds it), so a frame counts at its end.
    const auto frameAt = [&](long long s) { return s <= (long long)M ? size_t(0) : size_t((s - (long long)M + (long long)HM - 1) / (long long)HM); };
    for (size_t i = 0; i < N; ++i) {
        const long long a = spans[i][0], z = std::min(frames, spans[i][1]);
        EB& e = eb[i];
        double eAll = 0, mid = 0, side = 0, el = 0, er = 0;
        for (long long k = std::max(0LL, a); k < z; ++k) { const double l = chL[k], r = chR[k]; mid += (l + r) * (l + r), side += (l - r) * (l - r), el += l * l, er += r * r; }
        e.width = mid > 0 ? 100 * std::sqrt(side / mid) : 0;
        // Balance: -100 all left, +100 all right (for pan moves).
        e.pan = el + er > 0 ? 100 * (er - el) / (er + el) : 0;
        for (int s = 0; s < 16; ++s) {
            const long long s0 = a + (z - a) * s / 16, s1 = a + (z - a) * (s + 1) / 16;
            double sq = 0;
            for (long long k = std::max(0LL, s0); k < s1; ++k) sq += double(mono[size_t(k)]) * mono[size_t(k)];
            eAll += sq;
            e.db[size_t(s)] = 10 * std::log10(sq / double(std::max(1LL, s1 - s0)) + 1e-12);
            double hi = 0, all = 0, hit = 0, nf = 0;
            for (size_t f = frameAt(s0); f < std::min(nF, frameAt(s1)); ++f) hi += pw[f][2], all += pw[f][0] + pw[f][1] + pw[f][2], hit += total[f], nf += 1;
            e.bright[size_t(s)] = all > 0 ? 100 * hi / all : 0;
            // The step's mean flux (a peak frame's height moves with where the frames fall; the mean doesn't).
            e.hit[size_t(s)] = nf ? hit / nf / medHit : 0;
            for (int b = 0; b < 3; ++b)
                if (std::any_of(onsets[size_t(b)].begin(), onsets[size_t(b)].end(), [&](size_t f) { return f >= frameAt(s0) && f < frameAt(s1); })) e.steps[size_t(b)][size_t(s)] = 'x';
        }
        e.level = 10 * std::log10(eAll / double(std::max(1LL, z - a)) + 1e-12);
        const size_t f0 = frameAt(a), f1 = std::min(nF, frameAt(z));
        const double secs = double(std::max(1LL, z - a)) / kRate;
        for (int b = 0; b < 3; ++b) {
            e.on[size_t(b)] = double(std::count_if(onsets[size_t(b)].begin(), onsets[size_t(b)].end(), [&](size_t f) { return f >= f0 && f < f1; })) / secs;
            double p = 0;
            for (size_t f = f0; f < f1; ++f) p += pw[f][size_t(b)];
            e.band[size_t(b)] = 10 * std::log10(p / double(std::max<size_t>(1, f1 - f0)) / double(M) + 1e-12);
        }
        double fl = 0, cw = 0, cp = 0;
        for (size_t f = f0; f < f1; ++f) fl += flat[f], cw += cen[f] * (pw[f][0] + pw[f][1] + pw[f][2]), cp += pw[f][0] + pw[f][1] + pw[f][2];
        e.flat = f1 > f0 ? fl / double(f1 - f0) : 0;
        // The bar's tone (its centroid, Hz: filter sweeps) and how far its mids fall between hits (dB: a throw's
        // tail fills the gaps; -1 with fewer than two hits).
        e.cen = cp > 0 ? cw / cp : 0;
        {
            std::vector<double> d;
            const auto& on = onsets[1];
            for (size_t i = 0; i + 1 < on.size(); ++i) {
                if (on[i] < f0 || on[i] >= f1) continue;
                double pk = 0, lo = 1e300;
                for (size_t f = on[i]; f < std::min(on[i + 1], on[i] + 6); ++f) pk = std::max(pk, double(pw[f][1]));
                for (size_t f = on[i]; f < on[i + 1]; ++f) lo = std::min(lo, double(pw[f][1]));
                if (pk > 0 && lo < 1e300) d.push_back(10 * std::log10(pk / std::max(lo, 1e-12)));
            }
            std::sort(d.begin(), d.end());
            e.dip = d.size() >= 2 ? d[d.size() / 2] : -1;
        }
    }
    // Bar distance: 0 for the same bar, about 1 for nothing alike.
    const auto cosd = [](const double* x, const double* y, size_t n) {
        double xy = 0, xx = 0, yy = 0;
        for (size_t k = 0; k < n; ++k) xy += x[k] * y[k], xx += x[k] * x[k], yy += y[k] * y[k];
        if (xx < 1e-12 && yy < 1e-12) return 0.0;
        if (xx < 1e-12 || yy < 1e-12) return 1.0;
        return std::clamp(1 - xy / std::sqrt(xx * yy), 0.0, 1.0);
    };
    const auto brightOf = [](const EB& e) { double s = 0; for (double v : e.bright) s += v; return s / 16; };
    std::vector<double> D(N * N, 0);
    for (size_t i = 0; i < N; ++i)
        for (size_t j = i + 1; j < N; ++j) {
            const EB &x = eb[i], &y = eb[j];
            const bool sx = x.level < -70, sy = y.level < -70;
            double d;
            if (sx || sy) d = sx && sy ? 0 : 1;
            else {
                double bd = 0;
                for (int b = 0; b < 3; ++b) bd += std::fabs(x.band[size_t(b)] - y.band[size_t(b)]);
                // The loudness shape within the bar too (a gated pad, a pump, a cut): 16 steps against the bar's own level.
                double sh = 0;
                for (int s = 0; s < 16; ++s) sh += std::fabs((x.db[size_t(s)] - x.level) - (y.db[size_t(s)] - y.level)) / 16;
                d = 0.25 * cosd(chromaOf[i].data(), chromaOf[j].data(), 12) + 0.3 * cosd(x.hit.data(), y.hit.data(), 16) + 0.15 * std::min(1.0, std::fabs(x.level - y.level) / 6) +
                    0.1 * std::min(1.0, std::fabs(brightOf(x) - brightOf(y)) / 15) + 0.1 * std::min(1.0, bd / 9) + 0.1 * std::min(1.0, sh / 6) +
                    0.05 * std::min(1.0, std::fabs(x.width - y.width) / 30);
            }
            D[i * N + j] = D[j * N + i] = d;
        }
    const auto at = [&](size_t i, size_t j) { return D[i * N + j]; };
    // Foote's novelty, a 4-bar checkerboard: how much the 4 bars after a bar line differ from the 4 before, less how much each 4 differ within.
    // At three scales too (2, 4 and 8 bars a side): a short change (a 4-bar break) and a long one (a drop after 16
    // bars of build) each show at their own scale; togeda.ts finds section cuts from all three.
    const auto foote = [&](size_t L) {
        std::vector<double> v(N, 0);
        for (size_t i = L; i + L <= N; ++i) {
            double cross = 0, within = 0;
            for (size_t a = i - L; a < i; ++a) for (size_t b = i; b < i + L; ++b) cross += at(a, b);
            for (size_t a = i - L; a < i; ++a) for (size_t b = a + 1; b < i; ++b) within += at(a, b);
            for (size_t a = i; a < i + L; ++a) for (size_t b = a + 1; b < i + L; ++b) within += at(a, b);
            v[i] = std::max(0.0, cross / double(L * L) - within / double(L * (L - 1)));
        }
        return v;
    };
    const std::vector<double> nov = foote(4), nov2 = foote(2), nov8 = foote(8);
    // Still: the longest runs where every bar is within kStill of every other (8 bars or more).
    std::string still;
    for (size_t i = 0; i < N;) {
        size_t j = i + 1;
        for (; j < N; ++j) {
            bool ok = eb[j].level > -70;
            for (size_t k = i; k < j && ok; ++k) if (at(k, j) >= kStill) ok = false;
            if (!ok) break;
        }
        if (j - i >= 8 && eb[i].level > -70) {
            double mx = 0;
            for (size_t a = i; a < j; ++a) for (size_t b = a + 1; b < j; ++b) mx = std::max(mx, at(a, b));
            char row[120];
            std::snprintf(row, sizeof row, "%s{\"fromBar\":%zu,\"toBar\":%zu,\"most\":%.3f}", still.empty() ? "" : ",", i + 1, j, mx);
            still += row;
            i = j;
        } else ++i;
    }
    // Copies: runs of 4 bars or more that each match the bar `lag` bars earlier within kCopy; longest first, then nearest.
    struct Run { size_t from, to, lag; };
    std::vector<Run> runs;
    for (size_t lag = 1; lag < N; ++lag)
        for (size_t i = lag; i < N;) {
            size_t j = i;
            while (j < N && eb[j].level > -70 && at(j, j - lag) < kCopy) ++j;
            if (j - i >= 4) runs.push_back({i, j, lag});
            i = j > i ? j : i + 1;
        }
    std::sort(runs.begin(), runs.end(), [](const Run& x, const Run& y) { return x.to - x.from != y.to - y.from ? x.to - x.from > y.to - y.from : x.lag < y.lag; });
    std::vector<char> taken(N, 0);
    std::vector<Run> keep;
    for (const auto& r : runs) {
        bool free = true;
        for (size_t k = r.from; k < r.to && free; ++k) if (taken[k]) free = false;
        if (!free) continue;
        for (size_t k = r.from; k < r.to; ++k) taken[k] = 1;
        keep.push_back(r);
    }
    std::sort(keep.begin(), keep.end(), [](const Run& x, const Run& y) { return x.from < y.from; });
    std::string copies;
    for (const auto& r : keep) {
        char row[120];
        std::snprintf(row, sizeof row, "%s{\"fromBar\":%zu,\"toBar\":%zu,\"sameAsBar\":%zu,\"lag\":%zu}", copies.empty() ? "" : ",", r.from + 1, r.to, r.from + 1 - r.lag, r.lag);
        copies += row;
    }
    // Feel per band (taste ear 6f): each band's onsets near a beat (the bar's quarters, within an 8th's half), how far
    // ahead (-) or behind (+) in ms, the median; low end (kick, bass), mids (snare, keys), top (hats). Only the
    // differences between bands mean much (the grid comes from the same hits).
    std::string feel;
    for (int b = 0; b < 3; ++b) {
        std::vector<double> ms;
        std::map<std::pair<size_t, int>, double> at;  // (bar, quarter) → ms off the grid, for the jitter below
        size_t i = 0;
        for (size_t f : onsets[size_t(b)]) {
            const double t = double(f) * HM + double(M) / 2;
            while (i + 1 < N && double(spans[i][1]) <= t) ++i;
            if (i >= N || t < double(spans[i][0]) || t >= double(spans[i][1])) continue;
            const double q = double(spans[i][1] - spans[i][0]) / 4, k = std::round((t - double(spans[i][0])) / q);
            const double off = t - (double(spans[i][0]) + k * q);
            if (std::fabs(off) < q / 8) { ms.push_back(off / kRate * 1000); at.emplace(std::make_pair(i, int(k)), off / kRate * 1000); }
        }
        // Jitter (techno rec 12): how far each hit lands from the hit on the same beat a bar before, against the grid
        // (the median of those steps over √2, ms). A sequenced part repeats its own offsets bar after bar (a bass note
        // with a slower attack on beat 2, a low end that sits 25 ms later after the drop) and reads tight; a played or
        // loose one doesn't. Onsets are found on 256-sample hops (5.3 ms): a band on the grid reads under about 2.
        double med = 0, jit = 0;
        {
            std::vector<double> d;
            for (const auto& [key, v] : at) if (key.first > 0) { const auto p = at.find({key.first - 1, key.second}); if (p != at.end()) d.push_back(std::fabs(v - p->second)); }
            if (!d.empty()) { std::nth_element(d.begin(), d.begin() + long(d.size() / 2), d.end()); jit = d[d.size() / 2] / std::sqrt(2.0); }
        }
        if (!ms.empty()) { std::nth_element(ms.begin(), ms.begin() + long(ms.size() / 2), ms.end()); med = ms[ms.size() / 2]; }
        char row[96];
        std::snprintf(row, sizeof row, "%s{\"ms\":%.1f,\"jitter\":%.1f,\"hits\":%zu}", b ? "," : "", med, jit, ms.size());
        feel += row;
    }
    // The vibe read (Leo 2026-11-28, "do recs" on the vibe measures 1, 3, 5, 10; plain DSP): space, sound character,
    // pulse and texture, each with how sure it is (0-1: from how many events it rests on and how much they agree).
    std::string space;
    {
        const double fr = kRate / double(HM);
        const auto med = [](std::vector<double> v) { if (v.empty()) return -1.0; std::nth_element(v.begin(), v.begin() + long(v.size() / 2), v.end()); return v[v.size() / 2]; };
        // Agreement: the share of events within a factor of 2 of the median (and enough of them: 30 for full trust).
        const auto sure = [&](const std::vector<double>& v, double m) {
            if (v.size() < 4 || m <= 0) return 0.0;
            size_t k = 0;
            for (double x : v) if (x >= m / 2 && x <= m * 2) ++k;
            return std::min(1.0, double(v.size()) / 30.0) * double(k) / double(v.size());
        };
        std::vector<double> P(nF);
        for (size_t f = 0; f < nF; ++f) P[f] = double(pw[f][0]) + pw[f][1] + pw[f][2];
        std::vector<double> lv(P);
        std::sort(lv.begin(), lv.end());
        const double loudCut = lv.empty() ? 0 : lv[size_t(double(lv.size()) * 0.5)];
        // Space and character after hits, per band: dip (dB the band falls before the next hit), decay (ms to 12 dB
        // under the hit), sustain (ms to 6 dB under), attack (ms from 10% to the peak), pre-delay (ms to a later rise
        // of 1 dB or more, 10-120 ms after the peak: a reverb's first returns), early reflections (10-50 ms after the
        // peak against it, dB).
        std::array<double, 3> dip{}, dec{}, sus{}, att{}, pre{}, er{}, cDip{}, cDec{}, cAtt{};
        for (int b = 0; b < 3; ++b) {
            const auto& on = onsets[size_t(b)];
            std::vector<double> dips, decs, suss, atts, pres, ers;
            for (size_t i = 0; i + 1 < on.size(); ++i) {
                const size_t f0 = on[i], f1 = on[i + 1];
                if (f1 <= f0 + 4 || f1 - f0 > size_t(2.0 * fr)) continue;
                double pk = 0; size_t pf = f0;
                for (size_t f = f0; f < std::min(f1, f0 + 6); ++f) if (pw[f][size_t(b)] > pk) pk = pw[f][size_t(b)], pf = f;
                if (pk <= 0) continue;
                double lo = pk; size_t at12 = 0, at6 = 0;
                for (size_t f = pf; f < f1; ++f) { const double x = pw[f][size_t(b)]; lo = std::min(lo, x); if (!at6 && x < pk * 0.25) at6 = f; if (!at12 && x < pk * 0.063) at12 = f; }
                dips.push_back(10 * std::log10(pk / std::max(lo, 1e-12)));
                if (at12) decs.push_back(double(at12 - pf) * 1000.0 / fr);
                if (at6) suss.push_back(double(at6 - pf) * 1000.0 / fr);
                size_t a10 = pf;
                for (size_t f = pf; f > (f0 >= 6 ? f0 - 6 : 0) && f > 0; --f) { if (pw[f][size_t(b)] < pk * 0.1) { a10 = f; break; } }
                atts.push_back(double(pf - a10) * 1000.0 / fr);
                const size_t e0 = pf + size_t(0.010 * fr), e1 = std::min(f1, pf + size_t(0.050 * fr) + 1);
                double es = 0; size_t en = 0;
                for (size_t f = e0; f < e1; ++f) es += pw[f][size_t(b)], ++en;
                if (en) ers.push_back(10 * std::log10(es / double(en) / pk + 1e-12));
                for (size_t f = pf + size_t(0.010 * fr); f + 1 < std::min(f1, pf + size_t(0.120 * fr)); ++f)
                    if (pw[f][size_t(b)] > 0 && pw[f + 1][size_t(b)] > pw[f][size_t(b)] * 1.26 && pw[f + 1][size_t(b)] < pk) { pres.push_back(double(f + 1 - pf) * 1000.0 / fr); break; }
            }
            dip[size_t(b)] = med(dips), dec[size_t(b)] = med(decs), sus[size_t(b)] = med(suss), att[size_t(b)] = med(atts), pre[size_t(b)] = med(pres), er[size_t(b)] = med(ers);
            cDip[size_t(b)] = sure(dips, dip[size_t(b)]), cDec[size_t(b)] = sure(decs, dec[size_t(b)]), cAtt[size_t(b)] = sure(atts, std::max(1.0, att[size_t(b)]));
        }
        // Wet against dry: how little the mids fall between hits (24 dB or more is dry, 0 all wet).
        const double wet = dip[1] < 0 ? -1 : std::max(0.0, std::min(1.0, 1 - dip[1] / 24));
        // Width per band: one-pole splits of mid and side (low under 150 Hz, high over 4 kHz, the rest between).
        std::array<double, 3> m{}, sd{};
        const double aL = std::exp(-2 * M_PI * 150 / kRate), aH = std::exp(-2 * M_PI * 4000 / kRate);
        double ml = 0, sl = 0, mh = 0, sh = 0;
        for (long long k = 0; k < frames; ++k) {
            const double l = chL[k], r = chR[k], mm = 0.5 * (l + r), ss = 0.5 * (l - r);
            ml = (1 - aL) * mm + aL * ml, sl = (1 - aL) * ss + aL * sl;
            mh = (1 - aH) * mm + aH * mh, sh = (1 - aH) * ss + aH * sh;
            const double mHi = mm - mh, sHi = ss - sh, mMid = mh - ml, sMid = sh - sl;
            m[0] += ml * ml, sd[0] += sl * sl, m[1] += mMid * mMid, sd[1] += sMid * sMid, m[2] += mHi * mHi, sd[2] += sHi * sHi;
        }
        std::array<double, 3> wid{};
        for (int b = 0; b < 3; ++b) wid[size_t(b)] = m[size_t(b)] > 0 ? 100 * std::sqrt(sd[size_t(b)] / m[size_t(b)]) : 0;
        // Character over the playing frames (the louder half): flatness (tonal 0 … noise 1), centroid, 2-5 kHz share,
        // partial density; the voicing's height (the mids' centroid, Hz).
        std::vector<double> fl, ce, ha, de, vo;
        for (size_t f = 0; f < nF; ++f) if (P[f] >= loudCut && P[f] > 0) fl.push_back(flat[f]), ce.push_back(cen[f]), ha.push_back(harsh[f]), de.push_back(dens[f]), vo.push_back(voice[f]);
        // Texture: the noise floor (the quietest 5% of playing frames against the median, dB), hiss (the quiet
        // frames' high band flatness: steady noise up top), grit (the loud frames' high band flatness).
        // (Digital silence, 100 dB under the loudest frame, isn't a floor.) Hiss: the quietest tenth's top band against
        // the median level (dB), where that top is noise (flatness 0.3 or more), else -90.
        std::vector<double> quiet, hissV, gritV;
        const double silence = lv.empty() ? 0 : lv.back() * 1e-10;
        for (size_t f = 0; f < nF; ++f) if (P[f] > silence) quiet.push_back(P[f]);
        std::sort(quiet.begin(), quiet.end());
        const double qCut = quiet.empty() ? 0 : quiet[quiet.size() / 10], qMed = quiet.empty() ? 1 : std::max(quiet[quiet.size() / 2], 1e-20);
        std::vector<double> tops;
        for (size_t f = 0; f < nF; ++f) if (P[f] > silence) { tops.push_back(pw[f][2]); if (P[f] >= loudCut) gritV.push_back(hiFlat[f]); }
        // The top band's floor: its quietest twentieth against the median level.
        std::sort(tops.begin(), tops.end());
        if (!tops.empty()) hissV.push_back(10 * std::log10(tops[tops.size() / 20] / qMed + 1e-12));
        const double nfloor = quiet.size() > 20 ? 10 * std::log10(quiet[quiet.size() / 20] / qMed) : 0;
        // Pulse: the onset envelope's autocorrelation over 40-200 BPM, its three strongest tempos.
        std::vector<double> env(nF);
        for (size_t f = 0; f < nF; ++f) env[f] = total[f];
        double mu = 0;
        for (double x : env) mu += x / double(std::max<size_t>(1, nF));
        for (double& x : env) x -= mu;
        std::vector<std::pair<double, double>> ac;
        double ac0 = 0;
        for (size_t f = 0; f < nF; ++f) ac0 += env[f] * env[f];
        for (double bpm = 40; bpm <= 200; bpm += 0.5) {
            const size_t lag = size_t(std::lround(60.0 / bpm * fr));
            if (!lag || lag >= nF) continue;
            double a = 0;
            for (size_t f = lag; f < nF; ++f) a += env[f] * env[f - lag];
            ac.push_back({bpm, ac0 > 0 ? a / ac0 : 0});
        }
        std::vector<std::pair<double, double>> peaks;
        for (size_t i = 1; i + 1 < ac.size(); ++i) if (ac[i].second > ac[i - 1].second && ac[i].second >= ac[i + 1].second) peaks.push_back(ac[i]);
        std::sort(peaks.begin(), peaks.end(), [](auto& x, auto& y) { return x.second > y.second; });
        std::string pulse, curve;
        for (size_t i = 0; i < std::min<size_t>(8, peaks.size()); ++i) { char b[64]; std::snprintf(b, sizeof b, "%s[%.1f,%.3f]", i ? "," : "", peaks[i].first, peaks[i].second); pulse += b; }
        // The whole curve at whole BPM (40-200), for a felt tempo that weighs a tempo with its half and double.
        for (size_t i = 0; i < ac.size(); i += 2) { char b[16]; std::snprintf(b, sizeof b, "%s%.3f", i ? "," : "", ac[i].second); curve += b; }
        char row[2000];
        const auto L3 = [](const std::array<double, 3>& v, const char* fmt) { char b[96]; std::snprintf(b, sizeof b, (std::string("[") + fmt + "," + fmt + "," + fmt + "]").c_str(), v[0], v[1], v[2]); return std::string(b); };
        const double mf = med(fl), mc = med(ce), mh2 = med(ha), md = med(de), mv = med(vo);
        std::snprintf(row, sizeof row,
                      ",\"space\":{\"dip\":%s,\"decay\":%s,\"sustain\":%s,\"attack\":%s,\"predelay\":%s,\"early\":%s,\"width\":%s,\"wet\":%.2f,"
                      "\"sure\":{\"dip\":%s,\"decay\":%s,\"attack\":%s}},"
                      "\"character\":{\"flatness\":%.3f,\"centroid\":%.0f,\"harsh\":%.3f,\"density\":%.3f,\"voicing\":%.0f,\"sure\":%.2f},"
                      "\"texture\":{\"floorDb\":%.1f,\"hiss\":%.1f,\"grit\":%.3f,\"sure\":%.2f},\"pulse\":[%s]",
                      L3(dip, "%.1f").c_str(), L3(dec, "%.0f").c_str(), L3(sus, "%.0f").c_str(), L3(att, "%.0f").c_str(), L3(pre, "%.0f").c_str(), L3(er, "%.1f").c_str(), L3(wid, "%.0f").c_str(), wet,
                      L3(cDip, "%.2f").c_str(), L3(cDec, "%.2f").c_str(), L3(cAtt, "%.2f").c_str(),
                      mf, mc, mh2, md, mv, std::min(1.0, double(fl.size()) / (fr * 20)),
                      nfloor, med(hissV), med(gritV), std::min(1.0, double(quiet.size()) / (fr * 10)), pulse.c_str());
        space = row;
        space += ",\"pulseCurve\":[" + curve + "]";
        // Dirt (Leo 2026-11-28, "chords are dirty with fx?"): roughness, the level's fast flutter at 20-90 Hz in the
        // louder half (beating of close voices, a scraped or saturated source: dB, from a 50 ms detrend of each
        // band's level), and mud, the share of 200-500 Hz.
        {
            const size_t w5 = std::max<size_t>(2, size_t(0.025 * fr));
            std::array<double, 3> rough{};
            for (int b = 0; b < 3; ++b) {
                std::vector<double> lg(nF), cs2(nF + 1, 0);
                for (size_t f = 0; f < nF; ++f) lg[f] = 10 * std::log10(double(pw[f][size_t(b)]) + 1e-12), cs2[f + 1] = cs2[f] + lg[f];
                double sq = 0; size_t nn = 0;
                for (size_t f = w5; f + w5 < nF; ++f) if (P[f] >= loudCut) { const double avg = (cs2[f + w5 + 1] - cs2[f - w5]) / double(2 * w5 + 1); sq += (lg[f] - avg) * (lg[f] - avg); ++nn; }
                rough[size_t(b)] = nn ? std::sqrt(sq / double(nn)) : 0;
            }
            std::vector<double> mu2;
            for (size_t f = 0; f < nF; ++f) if (P[f] >= loudCut) mu2.push_back(mud[f]);
            char b2[160];
            std::snprintf(b2, sizeof b2, ",\"dirt\":{\"rough\":[%.2f,%.2f,%.2f],\"mud\":%.3f}", rough[0], rough[1], rough[2], med(mu2));
            space += b2;
        }
        // Tremolo and wobble (rec 6): the mids' level (dB) repeating at 1-12 Hz, its strongest rate, how strong (the
        // autocorrelation there, 0-1) and how deep (the level's spread, dB), over the louder half.
        {
            std::vector<double> lg(nF);
            for (size_t f = 0; f < nF; ++f) lg[f] = 10 * std::log10(double(pw[f][1]) + 1e-12);
            // Detrended over ±0.5 s, so the song's swells don't read as a slow wobble.
            const size_t w = size_t(0.5 * fr);
            std::vector<double> dt(nF, 0), cs(nF + 1, 0);
            for (size_t f = 0; f < nF; ++f) cs[f + 1] = cs[f] + lg[f];
            for (size_t f = 0; f < nF; ++f) { const size_t a2 = f >= w ? f - w : 0, z2 = std::min(nF, f + w + 1); dt[f] = P[f] >= loudCut ? lg[f] - (cs[z2] - cs[a2]) / double(z2 - a2) : 0; }
            double e0 = 0;
            for (double x : dt) e0 += x * x;
            double best = 0, hz = 0;
            for (double h = 1; h <= 12; h += 0.25) {
                const size_t lag = size_t(std::lround(fr / h));
                if (!lag || lag >= nF) continue;
                double a2 = 0;
                for (size_t f = lag; f < nF; ++f) a2 += dt[f] * dt[f - lag];
                a2 = e0 > 0 ? a2 / e0 : 0;
                if (a2 > best) best = a2, hz = h;
            }
            // A tremolo at 4 Hz correlates at 2 Hz too (every other cycle): the fastest rate nearly as strong wins.
            for (double h = 12; h > hz; h -= 0.25) {
                const size_t lag = size_t(std::lround(fr / h));
                if (!lag || lag >= nF) continue;
                double a2 = 0;
                for (size_t f = lag; f < nF; ++f) a2 += dt[f] * dt[f - lag];
                a2 = e0 > 0 ? a2 / e0 : 0;
                if (a2 >= best * 0.9) { best = a2, hz = h; break; }
            }
            double sd = 0; size_t nn = 0;
            for (double x : dt) if (x != 0) sd += x * x, ++nn;
            char b[128];
            std::snprintf(b, sizeof b, ",\"mod\":{\"hz\":%.2f,\"strength\":%.2f,\"depthDb\":%.1f}", hz, best, nn ? 2 * std::sqrt(sd / double(nn)) : 0.0);
            space += b;
        }
    }
    // The 1/3-octave spectrum (Leo 2026-11-28, "for frequencies no?"): the song's average power in the ISO bands 25 Hz
    // to 16 kHz (29 bands), dB against the whole, from 8192-point frames half overlapped (a cheap pass of its own: the
    // 1024-point frames above are 47 Hz a bin, too coarse under 200 Hz). Compared band by band with a reference's.
    {
        constexpr size_t M3 = 8192, H3 = 4096;
        static const double kThird[29] = {25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500, 16000};
        std::vector<double> avg(M3 / 2, 0), w(M3), re(M3), im(M3);
        for (size_t i = 0; i < M3; ++i) w[i] = 0.5 - 0.5 * std::cos(2 * M_PI * double(i) / double(M3 - 1));
        size_t nf3 = 0;
        for (long long at = 0; at + (long long)M3 <= frames; at += (long long)H3, ++nf3) {
            for (size_t i = 0; i < M3; ++i) re[i] = mono[size_t(at) + i] * w[i], im[i] = 0;
            fft(re, im);
            for (size_t k = 1; k < M3 / 2; ++k) avg[k] += re[k] * re[k] + im[k] * im[k];
        }
        std::array<double, 29> band{};
        double all = 0;
        for (size_t k = 1; k < M3 / 2; ++k) {
            const double hz = double(k) * kRate / double(M3);
            for (int b = 0; b < 29; ++b) { const double lo = kThird[b] / std::pow(2.0, 1.0 / 6), hi = kThird[b] * std::pow(2.0, 1.0 / 6); if (hz >= lo && hz < hi) { band[size_t(b)] += avg[k], all += avg[k]; break; } }
        }
        std::string s = ",\"third\":{\"hz\":[";
        char b3[24];
        for (int b = 0; b < 29; ++b) std::snprintf(b3, sizeof b3, "%s%g", b ? "," : "", kThird[b]), s += b3;
        s += "],\"db\":[";
        for (int b = 0; b < 29; ++b) std::snprintf(b3, sizeof b3, "%s%.1f", b ? "," : "", nf3 && all > 0 ? 10 * std::log10(band[size_t(b)] / all + 1e-12) : -120.0), s += b3;
        space += s + "]}";
    }
    std::string out = "{\"bars\":[";
    const auto list = [](const double* v, size_t n, const char* fmt) {
        std::string s;
        char b[32];
        for (size_t k = 0; k < n; ++k) std::snprintf(b, sizeof b, fmt, std::isfinite(v[k]) ? v[k] : -120.0), s += (k ? "," : "") + std::string(b);
        return s;
    };
    for (size_t i = 0; i < N; ++i) {
        const EB& e = eb[i];
        out += (i ? ",{" : "{") + std::string("\"db\":[") + list(e.db.data(), 16, "%.1f") + "],\"bright\":[" + list(e.bright.data(), 16, "%.1f") + "],\"hit\":[" + list(e.hit.data(), 16, "%.1f") +
               "],\"steps\":[\"" + e.steps[0] + "\",\"" + e.steps[1] + "\",\"" + e.steps[2] + "\"],\"on\":[" + list(e.on.data(), 3, "%.1f") + "],\"band\":[" + list(e.band.data(), 3, "%.1f") + "],\"flat\":" + list(&e.flat, 1, "%.3f") + ",\"level\":" + list(&e.level, 1, "%.1f") + ",\"width\":" + list(&e.width, 1, "%.0f") + ",\"pan\":" + list(&e.pan, 1, "%.0f") + ",\"cen\":" + list(&e.cen, 1, "%.0f") + ",\"dip\":" + list(&e.dip, 1, "%.1f") + "}";
    }
    out += "],\"novelty\":[" + list(nov.data(), N, "%.3f") + "],\"novelty2\":[" + list(nov2.data(), N, "%.3f") + "],\"novelty8\":[" + list(nov8.data(), N, "%.3f") + "],\"prev\":[";
    for (size_t i = 0; i < N; ++i) { char b[16]; std::snprintf(b, sizeof b, "%s%.3f", i ? "," : "", i ? at(i, i - 1) : 0.0); out += b; }
    return out + "],\"still\":[" + still + "],\"copies\":[" + copies + "],\"feel\":[" + feel + "]" + space + "}";
}

// barsOnly (Leo 2026-11-29, speed outline option 4): tempo, bars, chords, sections, tempo and key over time only;
// the groove, bass and top lines, feel, energy and the ear are left out (empty), most of a full read's time.
std::string musicOf(const Decoded& d, bool barsOnly = false) {
    const long long frames = d.frames;
    std::vector<float> mono(static_cast<size_t>(frames));
    for (long long i = 0; i < frames; ++i) {
        const float a = d.planar[size_t(i)], b = d.channels > 1 ? d.planar[size_t(frames + i)] : a;
        mono[size_t(i)] = 0.5f * (a + b);
    }
    // findBeats mixes its channels as (l + r) / 2, which is mono exactly: no interleaved copy of the file.
    auto grid = daw::media::findBeats(mono.data(), size_t(frames), 1, kRate, 4);
    const float* chL = d.planar.data();
    const float* chR = d.channels > 1 ? d.planar.data() + frames : chL;
    // Beats before the first one found, at its spacing back to the start: a song's first bar isn't left out.
    if (grid.beats.size() >= 2) {
        const double step = double(grid.beats[1]) - grid.beats[0];
        std::vector<uint32_t> front;
        for (double t = double(grid.beats[0]) - step; t >= -step * 0.25; t -= step) front.insert(front.begin(), uint32_t(std::max(0.0, t)));
        grid.beats.insert(grid.beats.begin(), front.begin(), front.end());
        grid.downbeat += uint32_t(front.size());
    }
    // The busy-track tempo check that was here (Leo 2026-11-28) re-laid the whole take at one related tempo when
    // its kick-and-snare repetition scored better; it turned a right 136 into 108.8 (a steady kick repeats every
    // 5 beats as well as every 4). The beat finder now weighs the low end's hits itself, per stretch (tempo recs 1
    // and 4, 2026-11-29), and its beats stand.
    // Chroma frames (16384, hop 4096): harmony 110 Hz to 2 kHz, bass 40 to 220 Hz.
    constexpr size_t N = 16384, H = 4096;  // 2.9 Hz a bin: bass notes a semitone apart stay apart
    const size_t nCF = frames >= (long long)N ? size_t((frames - (long long)N) / (long long)H + 1) : 0;
    std::vector<std::array<double, 12>> chroma(nCF), bass(nCF);
    std::vector<double> energy(nCF), bassNote(nCF);
    std::vector<double> win(N);
    for (size_t i = 0; i < N; ++i) win[i] = 0.5 - 0.5 * std::cos(2 * M_PI * double(i) / double(N - 1));
    // Each frame on its own: all cores.
    parallelFor(nCF, [&](size_t fi) {
        const size_t at = fi * H;
        std::vector<double> re(N), im(N);
        double e = 0;
        for (size_t i = 0; i < N; ++i) re[i] = mono[size_t(at) + i] * win[i], im[i] = 0, e += double(mono[size_t(at) + i]) * mono[size_t(at) + i];
        fft(re, im);
        std::array<double, 12> c{}, b{};
        std::vector<double> mags(N / 2);
        for (size_t k = 1; k < N / 2; ++k) mags[k] = std::sqrt(re[k] * re[k] + im[k] * im[k]);
        for (size_t k = 1; k < N / 2; ++k) {
            const double f = double(k) * kRate / double(N);
            if (f < 40 || f > 2000) continue;
            const int pc = ((int(std::lround(12 * std::log2(f / 440.0) + 69)) % 12) + 12) % 12;
            const double mag = mags[k];
            if (f >= 110) c[size_t(pc)] += mag;
            if (f <= 220) b[size_t(pc)] += mag;
        }
        // The bass note: the strongest low partial, 35 to 250 Hz (MIDI number).
        size_t bk = 0;
        for (size_t k = size_t(35.0 * N / kRate); k <= size_t(250.0 * N / kRate); ++k) if (mags[k] > mags[bk]) bk = k;
        bassNote[fi] = bk ? 12 * std::log2(double(bk) * kRate / double(N) / 440.0) + 69 : -1;
        chroma[fi] = c, bass[fi] = b, energy[fi] = e / double(N);
    });
    const auto frameOf = [&](long long sample) { return size_t(std::max(0LL, sample / (long long)H)); };
    const char* names[12] = {"C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"};
    // A span's chord: the triad (major or minor) whose tones the chroma holds most, the bass helping the root.
    const auto chordOf = [&](size_t f0, size_t f1, double& level) -> std::string {
        std::array<double, 12> c{}, b{};
        double e = 0;
        for (size_t f = f0; f < std::min(f1, chroma.size()); ++f)
            for (int i = 0; i < 12; ++i) c[size_t(i)] += chroma[f][size_t(i)], b[size_t(i)] += bass[f][size_t(i)], e += i == 0 ? energy[f] : 0;
        level = f1 > f0 ? e / double(f1 - f0) : 0;
        double tot = 0, btot = 0;
        for (int i = 0; i < 12; ++i) tot += c[size_t(i)], btot += b[size_t(i)];
        if (tot <= 0 || level < 1e-7) return "N";
        double best = -1;
        std::string name = "N";
        for (int root = 0; root < 12; ++root)
            for (int minor = 0; minor < 2; ++minor) {
                const int third = (root + (minor ? 3 : 4)) % 12, fifth = (root + 7) % 12;
                const double score = (c[size_t(root)] + 0.8 * c[size_t(third)] + 0.8 * c[size_t(fifth)]) / tot + (btot > 0 ? 0.5 * b[size_t(root)] / btot : 0);
                if (score > best) best = score, name = std::string(names[root]) + (minor ? "m" : "");
            }
        return name;
    };
    // Bars from the beats (4 a bar from the downbeat); without a steady beat, 2-second pieces.
    struct Bar { long long start, end; std::string chord; double level; std::array<double, 12> c; };
    std::vector<Bar> bars;
    const bool beat = grid.beats.size() >= 8 && grid.confidence > 2;
    // The bar line where the harmony changes: of the four places a bar can start, the one most chord changes fall
    // on (findBeats' downbeat when it's a tie), as a song's chords mostly change on the one.
    size_t downbeat = grid.downbeat;
    if (beat) {
        std::vector<std::string> per;
        for (size_t i = 0; i + 1 < grid.beats.size(); ++i) { double lv; per.push_back(chordOf(frameOf(grid.beats[i]), frameOf(grid.beats[i + 1]), lv)); }
        // On a tie (a loop, a drum part: one chord), the bar line where the audio starts: the beat nearest its
        // first strong sound (a loop's first sample is its one), else findBeats' own.
        size_t prefer = grid.downbeat % 4;
        {
            float pk = 0;
            for (float v : mono) pk = std::max(pk, std::fabs(v));
            for (long long i = 0; i < frames; ++i)
                if (std::fabs(mono[size_t(i)]) > 0.3f * pk) {
                    size_t near = 0;
                    for (size_t q = 1; q < grid.beats.size(); ++q) if (std::llabs((long long)grid.beats[q] - i) < std::llabs((long long)grid.beats[near] - i)) near = q;
                    if (std::llabs((long long)grid.beats[near] - i) < (long long)(0.1 * kRate) && i < (long long)(0.5 * kRate)) prefer = near % 4;
                    break;
                }
        }
        int bestScore = -1;
        for (size_t off = 0; off < 4; ++off) {
            int score = 0;
            for (size_t i = off + 4; i < per.size(); i += 4) score += per[i] != per[i - 1] ? 1 : 0;
            if (score > bestScore || (score == bestScore && off == prefer)) bestScore = score, downbeat = off;
        }
    }
    // Most of a bar before the first bar line (2 or 3 beats: a quiet intro whose one the beat finder missed) is a bar
    // of the song too, so bars are numbered as the song's: its missing beats laid back at the beats' spacing (from 0).
    if (beat && downbeat % 4 >= 2 && grid.beats.size() >= 2) {
        const double step = double(grid.beats[1]) - grid.beats[0];
        const size_t add = 4 - downbeat % 4;
        std::vector<uint32_t> front;
        for (size_t k = add; k >= 1; --k) front.push_back(uint32_t(std::max(0.0, double(grid.beats[0]) - double(k) * step)));
        grid.beats.insert(grid.beats.begin(), front.begin(), front.end());
        downbeat += add;
    }
    grid.downbeat = uint32_t(downbeat % 4);
    if (beat) {
        for (size_t i = grid.downbeat; i + 4 <= grid.beats.size(); i += 4) bars.push_back({grid.beats[i], i + 4 < grid.beats.size() ? (long long)grid.beats[i + 4] : frames, "", 0, {}});
    } else {
        for (long long at = 0; at < frames; at += 2 * kRate) bars.push_back({at, std::min(frames, at + 2 * kRate), "", 0, {}});
    }
    for (auto& b : bars) {
        b.chord = chordOf(frameOf(b.start), frameOf(b.end), b.level);
        for (size_t f = frameOf(b.start); f < std::min(frameOf(b.end), chroma.size()); ++f)
            for (int i = 0; i < 12; ++i) b.c[size_t(i)] += chroma[f][size_t(i)];
    }
    // Groove (rec 1): kick (30-150 Hz), snare (150 Hz-2.5 kHz with its noise to 5 kHz) and hats (over 6 kHz)
    // hits from a fine spectral flux (1024, hop 256), on each bar's 16th grid, and the swing of the hats' 8th offbeats.
    std::string groove, swingOut = "null", bassNotes, topNotes, grooveTemplate = "null", feelOut;
    if (beat && !barsOnly) {
        constexpr size_t M = 1024, HM = 256;
        std::vector<double> w2(M);
        for (size_t i = 0; i < M; ++i) w2[i] = 0.5 - 0.5 * std::cos(2 * M_PI * double(i) / double(M - 1));
        // Hits apart from tones first (harmonic/percussive separation, Fitzgerald's median filtering): a bin
        // whose neighbours across frequency are louder than its own across time is a hit's, else a tone's.
        // The first 4 minutes, which hold a song's groove. Then per band, the hits' spectral flux (log rises,
        // bin by bin) and how many of the band's bins rose by more than 6 dB at once.
        const long long gFrames = std::min<long long>(frames, 4LL * 60 * kRate);
        const size_t nF = gFrames >= (long long)M ? size_t((gFrames - (long long)M) / (long long)HM + 1) : 0, nB = M / 2;
        constexpr int HW = 8;  // 17-wide medians
        std::vector<float> perc(nF * nB);
        // The medians of the 17 around each value (fewer at the file's and the spectrum's edges): a min/max network
        // for 4 bins at a time (daw/median.h), nth_element at the edges; the same values as sorting each window.
        // Frames in chunks on all cores; each chunk works out its frames' spectra as it goes, kept for the 18 frames
        // its time window spans, so the whole spectrogram is never held.
        const auto middle = [](float* v, size_t n) { std::nth_element(v, v + n / 2, v + n); return v[n / 2]; };
        constexpr size_t RING = 2 * HW + 2;
        const size_t nChunks = std::max<size_t>(1, std::min<size_t>(nF / 256, 64));
        // Per chunk, each band's whole energy and its hits' (percussive) energy: [0] 30-150 Hz, [1] 150 Hz-1 kHz,
        // [2] 1.5-5 kHz, [3] over 6 kHz, [4] all of it. Drums are there only when their bands carry real hits.
        std::vector<std::array<double, 10>> bandSums(nChunks);
        parallelFor(nChunks, [&](size_t ci) {
            const size_t f0 = nF * ci / nChunks, f1 = nF * (ci + 1) / nChunks;
            std::vector<float> ring(RING * nB);
            std::vector<double> r2(M), i2(M);
            const auto row = [&](size_t t) { return &ring[(t % RING) * nB]; };
            const auto spectrum = [&](size_t t) {
                for (size_t i = 0; i < M; ++i) r2[i] = mono[t * HM + i] * w2[i], i2[i] = 0;
                fft(r2, i2);
                float* m = row(t);
                for (size_t k = 0; k < nB; ++k) m[k] = float(std::sqrt(r2[k] * r2[k] + i2[k] * i2[k]));
            };
            const size_t first = f0 >= size_t(HW) ? f0 - HW : 0;
            for (size_t t = first; t < std::min<size_t>(f0 + HW, nF); ++t) spectrum(t);
            std::vector<float> harm(nB), hit(nB);
            const float* rows[2 * HW + 1];
            float win[2 * HW + 1];
            for (size_t fi = f0; fi < f1; ++fi) {
                if (fi + HW < nF) spectrum(fi + HW);
                // Across time per bin: frames fi - HW to fi + HW that the file has.
                const size_t t0 = fi >= size_t(HW) ? fi - HW : 0, t1 = std::min<size_t>(nF, fi + HW + 1);
                if (t1 - t0 == 2 * HW + 1) {
                    for (size_t d = 0; d < 2 * HW + 1; ++d) rows[d] = row(t0 + d);
                    daw::vec::median17(rows, nB, harm.data());
                } else {
                    for (size_t k = 0; k < nB; ++k) {
                        for (size_t t = t0; t < t1; ++t) win[t - t0] = row(t)[k];
                        harm[k] = middle(win, t1 - t0);
                    }
                }
                // Across frequency in frame fi.
                const float* m = row(fi);
                float* o = &perc[fi * nB];
                if (nB >= 2 * HW + 1) {
                    for (size_t d = 0; d < 2 * HW + 1; ++d) rows[d] = m + d;
                    daw::vec::median17(rows, nB - 2 * HW, hit.data() + HW);
                }
                for (size_t k = 0; k < nB; ++k) {
                    if (k >= size_t(HW) && k + HW < nB) continue;
                    const size_t q0 = k >= size_t(HW) ? k - HW : 0, q1 = std::min<size_t>(nB, k + HW + 1);
                    std::copy(m + q0, m + q1, win);
                    hit[k] = middle(win, q1 - q0);
                }
                auto& sums = bandSums[ci];
                for (size_t k = 0; k < nB; ++k) {
                    const float hm = harm[k], ht = hit[k];
                    const float h2 = hm * hm, p2 = ht * ht;
                    o[k] = m[k] * (p2 + h2 > 0 ? p2 / (p2 + h2) : 0.0f);
                    const double f = double(k) * kRate / double(M), all = double(m[k]) * m[k], pe = double(o[k]) * o[k];
                    const int bd = f >= 30 && f < 150 ? 0 : f >= 150 && f < 1000 ? 1 : f >= 1500 && f < 5000 ? 2 : f >= 6000 ? 3 : -1;
                    if (bd >= 0) sums[size_t(bd)] += all, sums[size_t(5 + bd)] += pe;
                    sums[4] += all, sums[9] += pe;
                }
            }
        }, 1);
        std::array<std::vector<double>, 4> flux, spread;  // kick, snare's crack, hats; [3] the snare's body (150 Hz-1 kHz)
        const auto bandOf = [](double f) { return f >= 30 && f < 150 ? 0 : f >= 1500 && f < 5000 ? 1 : f >= 6000 ? 2 : f >= 150 && f < 1000 ? 3 : -1; };
        // Each frame on its own (a bin's rise is against its log in the frame before, worked out again): all cores.
        for (int bd = 0; bd < 4; ++bd) flux[size_t(bd)].assign(nF, 0.0), spread[size_t(bd)].assign(nF, 0.0);
        // log10(p² + eps) of frame fi's bins 1 .. nB - 1, all at once.
        const auto logRow = [&](size_t fi, double eps, double* out) {
            for (size_t k = 1; k < nB; ++k) out[k] = double(perc[fi * nB + k]) * perc[fi * nB + k] + eps;
            daw::vec::log10d(out + 1, nB - 1);
        };
        parallelFor(nF, [&](size_t fi) {
            double fl[4] = {}, up[4] = {}, cnt[4] = {};
            thread_local std::vector<double> cur, before;
            cur.resize(nB), before.resize(nB);
            logRow(fi, 1e-12, cur.data());
            if (fi) logRow(fi - 1, 1e-12, before.data());
            for (size_t k = 1; k < nB; ++k) {
                const double f = double(k) * kRate / double(M), lg = cur[k];
                const double prev = fi ? before[k] : -30.0;
                const int bd = bandOf(f);
                if (bd >= 0) {
                    const double d = lg - prev;
                    if (d > 0) fl[bd] += d;
                    if (d > 0.6) up[bd] += 1;
                    cnt[bd] += 1;
                }
            }
            for (int bd = 0; bd < 4; ++bd) flux[size_t(bd)][fi] = cnt[bd] ? fl[bd] / cnt[bd] : 0, spread[size_t(bd)][fi] = cnt[bd] ? up[bd] / cnt[bd] : 0;
        });
        std::array<double, 10> bandE{};
        for (auto& c : bandSums) for (size_t q = 0; q < 10; ++q) bandE[q] += c[q];
        // dB of a band's hits against the whole sound, and of the band against the whole.
        const auto dbOf = [](double a, double b) { return a > 0 && b > 0 ? 10 * std::log10(a / b) : -200.0; };
        if (std::getenv("TOGEDA_GROOVE_DEBUG"))
            for (int bd = 0; bd < 5; ++bd)
                std::fprintf(stderr, "band %d: %.1f dB of the whole, its hits %.1f dB of the whole, %.1f dB of the band\n", bd, dbOf(bandE[size_t(bd)], bandE[4]),
                             dbOf(bandE[size_t(5 + bd)], bandE[4]), dbOf(bandE[size_t(5 + bd)], bandE[size_t(bd)]));
        const char sym[3] = {'K', 'S', 'H'};
        std::array<double, 4> thr{};
        for (int b2 = 0; b2 < 4; ++b2) {
            auto v = flux[size_t(b2)];
            std::sort(v.begin(), v.end());
            thr[size_t(b2)] = v.empty() ? 1 : 0.35 * v[size_t(double(v.size()) * 0.99)];
        }
        std::vector<double> swingPos;
        // The groove as a template (piano roll pick 55): per 16th of the bar, where its hits land against the
        // straight grid (a fraction of a 16th, the median) and how strong they are next to the bar's strongest.
        std::array<std::vector<double>, 16> slotOffset, slotLevel;
        // Feel (taste ear 6f): each drum's hits on the beats, ahead (-) of or behind (+) the grid in ms, and how much
        // their loudness varies (the spread over the mean).
        std::array<std::vector<double>, 3> feelMs, feelLevel;
        // Hits per band, once: a local peak over the threshold, spread wide, one a 16th (its tail not again).
        std::array<std::vector<std::pair<double, double>>, 3> hits;  // time, strength
        const double sixteenth = (60.0 * kRate / std::max(40.0, grid.bpm)) / 4;
        // Kicks and snares by each hit's shape (2026-11-28, Leo "do 6"): at every hit (the hits' spectral flux
        // over all bands peaking), how much each band's hit energy rose and how long it lasted. A kick rises
        // under 150 Hz; a snare's noise (1.5-5 kHz) rises and is still there 30 ms on, which a kick's click,
        // a closed hat or a bass note's attack isn't; hats as before, by their own band.
        std::array<std::vector<double>, 4> E;  // dB per frame: low 30-150 Hz, body 150 Hz-1 kHz, crack 1.5-5 kHz, air over 6 kHz
        for (auto& e : E) e.assign(nF, -120.0);
        std::vector<double> total(nF, 0.0);
        {
            // Rises are counted from a floor (a thousandth of the song's mean hit energy), so near-silent bins
            // creeping up don't make hits of their own.
            double meanP = 0;
            for (float v : perc) meanP += double(v) * v;
            const double eps = std::max(1e-12, 1e-3 * meanP / double(std::max<size_t>(1, perc.size())));
            const double lgEps = std::log10(eps);
            parallelFor(nF, [&](size_t fi) {
                double en[4] = {};
                thread_local std::vector<double> cur, before;
                cur.resize(nB), before.resize(nB);
                logRow(fi, eps, cur.data());
                if (fi) logRow(fi - 1, eps, before.data());
                for (size_t k = 1; k < nB; ++k) {
                    const double f = double(k) * kRate / double(M), p2 = double(perc[fi * nB + k]) * perc[fi * nB + k];
                    const int bd = f >= 30 && f < 150 ? 0 : f >= 150 && f < 1000 ? 1 : f >= 1500 && f < 5000 ? 2 : f >= 6000 ? 3 : -1;
                    if (bd >= 0) en[bd] += p2;
                    if (f < 30) continue;  // its rise isn't counted
                    const double prev = fi ? before[k] : lgEps;
                    const double d = cur[k] - prev;
                    if (d > 0) total[fi] += d;
                }
                for (int bd = 0; bd < 4; ++bd) E[size_t(bd)][fi] = 10 * std::log10(en[bd] + 1e-12);
            });
        }
        struct Hit { double t; double rise[4], peak[4], keep[4]; };
        std::vector<Hit> onsets;
        {
            std::vector<double> sorted = total;
            std::sort(sorted.begin(), sorted.end());
            const double floorT = sorted.empty() ? 1 : 0.2 * sorted[size_t(double(sorted.size()) * 0.99)];
            double lastT = -1e12;
            for (size_t fi = 4; fi + 8 < nF; ++fi) {
                bool peak = total[fi] >= floorT;
                for (size_t g = fi - 2; g <= fi + 2 && peak; ++g) if (g != fi && total[g] > total[fi]) peak = false;
                if (!peak) continue;
                const double t = double(fi * HM) + 0.85 * M;
                if (t - lastT < 0.3 * sixteenth) continue;
                Hit h{};
                h.t = lastT = t;
                for (int bd = 0; bd < 4; ++bd) {
                    const auto& e = E[size_t(bd)];
                    double before = 0, pk = -200;
                    for (size_t g = fi - 4; g <= fi - 2; ++g) before += e[g] / 3;
                    for (size_t g = fi; g <= fi + 2; ++g) pk = std::max(pk, e[g]);
                    h.rise[bd] = pk - before, h.peak[bd] = pk, h.keep[bd] = e[fi + 6] - pk;
                }
                onsets.push_back(h);
            }
        }
        const auto pct = [&](int bd, double q) {
            std::vector<double> v;
            for (auto& h : onsets) v.push_back(h.peak[bd]);
            if (v.empty()) return 0.0;
            std::sort(v.begin(), v.end());
            return v[std::min(v.size() - 1, size_t(double(v.size()) * q))];
        };
        const double lowTop = pct(0, 0.9), bodyTop = pct(1, 0.9), crackTop = pct(2, 0.9);
        if (std::getenv("TOGEDA_GROOVE_DEBUG"))
            for (auto& h : onsets)
                std::fprintf(stderr, "%.3f s  rise %.0f %.0f %.0f %.0f  peak %.0f %.0f %.0f %.0f  keep %.0f %.0f %.0f %.0f\n", h.t / kRate, h.rise[0], h.rise[1], h.rise[2], h.rise[3],
                             h.peak[0], h.peak[1], h.peak[2], h.peak[3], h.keep[0], h.keep[1], h.keep[2], h.keep[3]);
        for (auto& h : onsets) {

            // A dark snare has little crack: its body (150 Hz-1 kHz) rising and lasting instead, while the low end doesn't lead.
            // A snare has a body; a hat (even an open one, which rings on) has its energy far above it.
            const bool bodied = h.peak[1] >= h.peak[3] - 10;
            const bool noisy = bodied && ((h.rise[2] >= 6 && h.keep[2] >= -14 && h.peak[2] >= crackTop - 10 && (h.peak[2] >= h.peak[3] - 6 || h.rise[1] >= 9))
                || (h.rise[1] >= 9 && h.keep[1] >= -12 && h.rise[1] >= h.rise[0] && h.peak[1] >= bodyTop - 10));
            if (noisy) hits[1].push_back({h.t, std::pow(10.0, (std::max(h.peak[2] - crackTop, h.peak[1] - bodyTop)) / 20)});
            // A kick under a snare: its low end at a kick's full strength, not the snare's own low spill.
            // ...and a kick's low end isn't far under its top (a hats loop's "lows" are 40 dB down).
            if (h.rise[0] >= 6 && h.peak[0] >= lowTop - (noisy ? 6 : 12) && h.peak[0] >= h.peak[3] - 15)
                hits[0].push_back({h.t, std::pow(10.0, (h.peak[0] - lowTop) / 20)});
        }
        {
            // Hats: their band's own hits, as before.
            const auto& fl = flux[2];
            const double th = thr[2];
            double last = -1e12;
            for (size_t fi = 1; fi + 1 < fl.size(); ++fi) {
                if (fl[fi] < th || fl[fi] < fl[fi - 1] || fl[fi] < fl[fi + 1] || spread[2][fi] < 0.35) continue;
                const double t = double(fi * HM) + 0.85 * M;
                if (t - last < 0.6 * sixteenth) continue;
                hits[2].push_back({last = t, fl[fi]});
            }
        }
        // The beats as a steady grid for placing hits: each one where a straight line through it and its four
        // neighbours each side puts it (a tracked beat leans toward swung or pushed hits near it).
        std::vector<double> sb(grid.beats.size());
        for (size_t q = 0; q < grid.beats.size(); ++q) {
            const size_t lo = q >= 4 ? q - 4 : 0, hi = std::min(grid.beats.size() - 1, q + 4);
            double mx = 0, my = 0, sxx = 0, sxy = 0;
            const double n = double(hi - lo + 1);
            for (size_t j = lo; j <= hi; ++j) mx += double(j) / n, my += double(grid.beats[j]) / n;
            for (size_t j = lo; j <= hi; ++j) sxx += (double(j) - mx) * (double(j) - mx), sxy += (double(j) - mx) * (double(grid.beats[j]) - my);
            sb[q] = sxx > 0 ? my + sxy / sxx * (double(q) - mx) : double(grid.beats[q]);
        }
        // The beat found can sit an 8th off (on the "and"s, with syncopated or swung drums). Snares fall on the
        // beats (the backbeat): when they fall mostly on the "and"s, the hits move half a beat.
        {
            int on = 0, off = 0;
            for (int b2 = 1; b2 < 2; ++b2)
                for (auto [t, st] : hits[size_t(b2)]) {
                    auto it = std::upper_bound(sb.begin(), sb.end(), t);
                    if (it == sb.begin() || it == sb.end()) continue;
                    const double a = double(*(it - 1)), frac = (t - a) / (double(*it) - a);
                    if (frac < 0.15 || frac > 0.85) ++on;
                    else if (frac > 0.35 && frac < 0.65) ++off;
                }
            if (off >= 4 && off > 2 * on)
                for (auto& hs : hits)
                    for (auto& [t, st] : hs) {
                        auto it = std::upper_bound(sb.begin(), sb.end(), t);
                        if (it == sb.begin() || it == sb.end()) continue;
                        t -= (double(*it) - double(*(it - 1))) / 2;
                    }
        }
        // Accents (Leo 2026-11-28, rhythm rec 4): each hit's strength against that drum's usual hit in the
        // song (its median is 7), as a digit 1-9 per 16th: velocities for a MIDI drum part.
        std::array<double, 3> usual{};
        for (int b2 = 0; b2 < 3; ++b2) {
            std::vector<double> v;
            for (auto [t, st] : hits[size_t(b2)]) v.push_back(st);
            std::sort(v.begin(), v.end());
            usual[size_t(b2)] = v.empty() ? 1 : v[v.size() / 2];
        }
        // Drums only where there are drums (Leo 2026-12-12, a pad with no drums read as hats, kick and snare: every
        // threshold above is against the file's own hits, so any file has some). Two checks against the whole sound:
        // hats need their band (over 6 kHz) to carry real sound, not 50 dB down in the noise floor; and a drum plays
        // a groove, so a bar keeps a drum only when, in an 8-bar stretch around it (the whole file when shorter),
        // that drum hits one 16th in at least 60 % of the bars (3 or more). Note onsets land anywhere and don't.
        if (dbOf(bandE[3], bandE[4]) < -45) hits[2].clear();
        {
            const auto slotOf = [&](size_t q0, double barEnd, double t) -> int {
                if (t < double(sb[q0]) - sixteenth / 2 || t >= barEnd - sixteenth / 2) return -1;
                size_t q = q0;
                while (q + 1 < q0 + 4 && q + 1 < sb.size() && t >= sb[q + 1] - sixteenth / 2) ++q;
                const double len = (q + 1 < sb.size() ? double(sb[q + 1]) : double(sb[q]) + 4 * sixteenth) - sb[q];
                const int slot = int(q - q0) * 4 + int(std::lround(std::max(0.0, (t - sb[q]) / len) * 4));
                return slot >= 0 && slot < 16 ? slot : -1;
            };
            std::vector<std::pair<double, double>> span;  // each bar's start and end
            for (size_t bi = 0; bi < bars.size(); ++bi) {
                const size_t q0 = grid.downbeat + bi * 4;
                if (q0 + 4 > sb.size()) break;
                span.push_back({double(sb[q0]) - sixteenth / 2, (q0 + 4 < sb.size() ? double(sb[q0 + 4]) : double(bars[bi].end)) - sixteenth / 2});
            }
            const size_t nb = span.size(), W = std::min<size_t>(8, nb);
            for (int b2 = 0; b2 < 3 && nb; ++b2) {
                std::vector<std::array<bool, 16>> on(nb, std::array<bool, 16>{});
                for (size_t bi = 0; bi < nb; ++bi) {
                    const size_t q0 = grid.downbeat + bi * 4;
                    // the bar's strong hits only, as its row below takes them
                    double strongest = 0;
                    for (auto [t, st] : hits[size_t(b2)]) if (t >= span[bi].first && t < span[bi].second) strongest = std::max(strongest, st);
                    for (auto [t, st] : hits[size_t(b2)]) {
                        if (st < 0.5 * strongest) continue;
                        const int sl = slotOf(q0, span[bi].second + sixteenth / 2, t);
                        if (sl >= 0) on[bi][size_t(sl)] = true;
                    }
                }
                std::vector<bool> keepBar(nb, false);
                const size_t need = std::max<size_t>(3, size_t(std::ceil(0.6 * double(W))));
                for (size_t w0 = 0; w0 + W <= nb; ++w0) {
                    size_t steady = 0;
                    for (size_t sl = 0; sl < 16; ++sl) {
                        size_t c = 0;
                        for (size_t bi = w0; bi < w0 + W; ++bi) c += on[bi][sl];
                        steady += c >= need;
                    }
                    // A kick or snare steady on more than 6 of the 16ths is a pulse (a gated or ducked pad, a bass line), not a
                    // drum; hats may run on every one.
                    if (steady && (b2 == 2 || steady <= 6)) for (size_t bi = w0; bi < w0 + W; ++bi) keepBar[bi] = true;
                }
                auto& hs = hits[size_t(b2)];
                hs.erase(std::remove_if(hs.begin(), hs.end(), [&](const std::pair<double, double>& h) {
                    for (size_t bi = 0; bi < nb; ++bi) if (h.first >= span[bi].first && h.first < span[bi].second) return !keepBar[bi];
                    return false;
                }), hs.end());
            }
        }
        for (size_t bi = 0; bi < bars.size(); ++bi) {
            const size_t q0 = grid.downbeat + bi * 4;
            if (q0 + 4 > sb.size()) break;
            const double barEnd = q0 + 4 < sb.size() ? double(sb[q0 + 4]) : double(bars[bi].end);
            std::array<std::string, 3> row{std::string(16, '.'), std::string(16, '.'), std::string(16, '.')};
            std::array<std::string, 3> vel{std::string(16, '.'), std::string(16, '.'), std::string(16, '.')};
            for (int b2 = 0; b2 < 3; ++b2) {
                // Only the bar's strong hits of each kind: at least half the strongest (ghost notes and bleed left out).
                double strongest = 0;
                for (auto [t, st] : hits[size_t(b2)]) if (t >= double(sb[q0]) - sixteenth / 2 && t < barEnd - sixteenth / 2) strongest = std::max(strongest, st);
                for (auto [t, st] : hits[size_t(b2)]) {
                    if (t < double(sb[q0]) - sixteenth / 2 || t >= barEnd - sixteenth / 2 || st < 0.5 * strongest) continue;
                    size_t q = q0;
                    while (q + 1 < q0 + 4 && q + 1 < sb.size() && t >= sb[q + 1] - sixteenth / 2) ++q;
                    const double len = (q + 1 < sb.size() ? double(sb[q + 1]) : double(sb[q]) + 4 * sixteenth) - sb[q];
                    const double frac = (t - sb[q]) / len;
                    const int slot = int(q - q0) * 4 + int(std::lround(std::max(0.0, frac) * 4));
                    if (slot >= 0 && slot < 16) row[size_t(b2)][size_t(slot)] = sym[b2];
                    if (slot >= 0 && slot < 16)
                        vel[size_t(b2)][size_t(slot)] = char('0' + std::clamp(int(std::lround(7 * st / usual[size_t(b2)])), 1, 9));
                    if (slot >= 0 && slot < 16) {
                        slotOffset[size_t(slot)].push_back(std::max(0.0, frac) * 4 - double(slot - int(q - q0) * 4));
                        slotLevel[size_t(slot)].push_back(strongest > 0 ? st / strongest : 0);
                        feelLevel[size_t(b2)].push_back(st);
                    }
                    if (b2 == 2 && frac > 0.35 && frac < 0.8) swingPos.push_back(frac);
                }
            }
            groove += (groove.empty() ? "" : ",") + std::string("{\"bar\":") + std::to_string(bi + 1) + ",\"kick\":\"" + row[0] + "\",\"snare\":\"" + row[1] + "\",\"hats\":\"" + row[2] +
                      "\",\"kickVel\":\"" + vel[0] + "\",\"snareVel\":\"" + vel[1] + "\",\"hatsVel\":\"" + vel[2] + "\"}";
        }
        {
            std::string offs, levs;
            for (size_t k = 0; k < 16; ++k) {
                auto o = slotOffset[k];
                double med = 0, lev = 0;
                if (!o.empty()) { std::sort(o.begin(), o.end()); med = o[o.size() / 2]; }
                for (double l : slotLevel[k]) lev += l;
                if (!slotLevel[k].empty()) lev /= double(slotLevel[k].size());
                char b[48];
                std::snprintf(b, sizeof b, "%s%.3f", k ? "," : "", std::max(-0.5, std::min(0.5, med)));
                offs += b;
                std::snprintf(b, sizeof b, "%s%.3f", k ? "," : "", lev);
                levs += b;
            }
            grooveTemplate = std::string("{\"offsets\":[") + offs + "],\"accents\":[" + levs + "]}";
            // Against a grid steadier than the one hits are placed on (a line through 16 beats each side), so a snare that
            // is always late isn't pulled onto its own beat: each drum's hits near a beat (within an 8th's half).
            std::vector<double> lb(grid.beats.size());
            for (size_t q = 0; q < grid.beats.size(); ++q) {
                const size_t lo = q >= 16 ? q - 16 : 0, hi = std::min(grid.beats.size() - 1, q + 16);
                double mx = 0, my = 0, sxx = 0, sxy = 0;
                const double n = double(hi - lo + 1);
                for (size_t j = lo; j <= hi; ++j) mx += double(j) / n, my += double(grid.beats[j]) / n;
                for (size_t j = lo; j <= hi; ++j) sxx += (double(j) - mx) * (double(j) - mx), sxy += (double(j) - mx) * (double(grid.beats[j]) - my);
                lb[q] = sxx > 0 ? my + sxy / sxx * (double(q) - mx) : double(grid.beats[q]);
            }
            for (int b2 = 0; b2 < 3; ++b2) {
                std::vector<double> sts;
                for (auto [t, st] : hits[size_t(b2)]) sts.push_back(st);
                if (sts.empty()) continue;
                std::nth_element(sts.begin(), sts.begin() + long(sts.size() / 2), sts.end());
                const double med = sts[sts.size() / 2];
                size_t q = 0;
                for (auto [t, st] : hits[size_t(b2)]) {
                    if (st < 0.5 * med) continue;
                    while (q + 1 < lb.size() && std::fabs(lb[q + 1] - t) < std::fabs(lb[q] - t)) ++q;
                    const double beatLen = q + 1 < lb.size() ? lb[q + 1] - lb[q] : (q ? lb[q] - lb[q - 1] : 0);
                    if (beatLen > 0 && std::fabs(t - lb[q]) < beatLen / 8) feelMs[size_t(b2)].push_back((t - lb[q]) / kRate * 1000);
                }
            }
            const char* drum[3] = {"kick", "snare", "hats"};
            for (int b2 = 0; b2 < 3; ++b2) {
                auto m = feelMs[size_t(b2)];
                if (m.size() < 8) continue;
                std::sort(m.begin(), m.end());
                double mu = 0, sd = 0;
                for (double v : feelLevel[size_t(b2)]) mu += v / double(feelLevel[size_t(b2)].size());
                for (double v : feelLevel[size_t(b2)]) sd += (v - mu) * (v - mu) / double(feelLevel[size_t(b2)].size());
                char b[160];
                std::snprintf(b, sizeof b, "%s\"%s\":{\"ms\":%.1f,\"spread\":%.2f,\"hits\":%zu}", feelOut.empty() ? "" : ",", drum[b2], m[m.size() / 2], mu > 0 ? std::sqrt(sd) / mu : 0.0, m.size());
                feelOut += b;
            }
        }
        if (swingPos.size() >= 8) {
            std::sort(swingPos.begin(), swingPos.end());
            swingOut = num1(100 * swingPos[swingPos.size() / 2]);
        }
        // Bassline and top line as notes (rec 2): per 16th, the frames' bass and top pitches, the most common one; repeats join.
        const auto line = [&](auto pitchAt, double minLen) {
            std::string out;
            int cur = -1;
            double start = 0, len = 0;
            const auto flush = [&]() {
                if (cur >= 0 && len >= minLen) {
                    char n[80];
                    std::snprintf(n, sizeof n, "{\"pitch\":%d,\"at\":%.2f,\"length\":%.2f}", cur, start, len);
                    out += (out.empty() ? "" : ",") + std::string(n);
                }
            };
            for (size_t q = grid.downbeat; q + 1 < grid.beats.size(); ++q)
                for (int sx = 0; sx < 4; ++sx) {
                    const double a = grid.beats[q] + (double(grid.beats[q + 1]) - grid.beats[q]) * sx / 4, z = a + (double(grid.beats[q + 1]) - grid.beats[q]) / 4;
                    std::map<int, int> votes;
                    for (size_t f = frameOf((long long)a); f <= frameOf((long long)z) && f < chroma.size(); ++f) { const int p2 = pitchAt(f); if (p2 >= 0) votes[p2]++; }
                    int pick = -1, most = 0;
                    for (auto [p2, nv] : votes) if (nv > most) most = nv, pick = p2;
                    const double beatPos = double(q - grid.downbeat) + sx / 4.0;
                    if (pick == cur && cur >= 0) { len += 0.25; continue; }
                    flush();
                    cur = pick, start = beatPos, len = 0.25;
                }
            flush();
            return out;
        };
        bassNotes = line([&](size_t f) { return bassNote[f] < 0 ? -1 : int(std::lround(bassNote[f])); }, 0.5);
        // The top line (Leo 2026-11-28, melodies rec 1): one voice followed through time, not the loudest
        // pitch of each frame. Frames of 4096 every 1024 (21 ms); each semitone from MIDI 55 to 88 scored by
        // its harmonics, less what that pitch had over the second around it (a held chord, not a tune); then
        // the likeliest path through them, where a leap costs more the further it goes and a rest is allowed.
        {
            constexpr size_t N2 = 4096, H2 = 1024;
            constexpr int P0 = 55, NP = 34;
            std::vector<double> w3(N2);
            for (size_t i = 0; i < N2; ++i) w3[i] = 0.5 - 0.5 * std::cos(2 * M_PI * double(i) / double(N2 - 1));
            const size_t nT = frames >= (long long)N2 ? size_t((frames - (long long)N2) / (long long)H2 + 1) : 0;
            std::vector<std::array<double, NP>> sal(nT);
            std::vector<double> loud(nT);
            // Each frame on its own: all cores.
            parallelFor(nT, [&](size_t ti) {
                std::vector<double> r3(N2), i3(N2), m3(N2 / 2);
                double e = 0;
                for (size_t i = 0; i < N2; ++i) { const double x = mono[ti * H2 + i]; r3[i] = x * w3[i], i3[i] = 0, e += x * x; }
                fft(r3, i3);
                for (size_t k = 0; k < N2 / 2; ++k) m3[k] = std::sqrt(r3[k] * r3[k] + i3[k] * i3[k]);
                loud[ti] = e;
                for (int pm = 0; pm < NP; ++pm) {
                    const double f0 = 440.0 * std::pow(2.0, (P0 + pm - 69) / 12.0);
                    double sc = 0, wgt = 1;
                    for (int h = 1; h <= 6; ++h, wgt *= 0.8) {
                        const double kf = f0 * h * N2 / kRate;
                        const size_t k = size_t(std::lround(kf));
                        if (k + 1 >= N2 / 2) break;
                        sc += wgt * std::max({m3[k - 1], m3[k], m3[k + 1]});
                    }
                    // Not its octave below's harmonics alone: an octave error is a note a 12th or octave up with no fundamental.
                    const size_t k0 = size_t(std::lround(f0 * N2 / kRate));
                    if (k0 + 1 < N2 / 2 && m3[k0] < 0.1 * sc / 3) sc *= 0.5;
                    sal[ti][size_t(pm)] = sc;
                }
            });
            // Less the second around it, per pitch (a running mean over ±24 frames).
            std::vector<std::array<double, NP>> con(nT);
            for (int pm = 0; pm < NP; ++pm) {
                double run = 0;
                size_t lo = 0, hi = 0;
                for (size_t ti = 0; ti < nT; ++ti) {
                    while (hi < nT && hi <= ti + 24) run += sal[hi++][size_t(pm)];
                    while (lo + 24 < ti) run -= sal[lo++][size_t(pm)];
                    const double avg = run / double(hi - lo);
                    con[ti][size_t(pm)] = std::max(0.0, sal[ti][size_t(pm)] - 0.6 * avg);
                }
            }
            // The path (Viterbi): state NP is a rest.
            std::vector<std::array<int, NP + 1>> back(nT);
            std::array<double, NP + 1> score{}, nextS{};
            for (size_t ti = 0; ti < nT; ++ti) {
                double tot = 1e-12, top = 0;
                for (int pm = 0; pm < NP; ++pm) tot += con[ti][size_t(pm)], top = std::max(top, con[ti][size_t(pm)]);
                std::array<double, NP + 1> em{};
                for (int pm = 0; pm < NP; ++pm) em[size_t(pm)] = std::log(con[ti][size_t(pm)] / tot + 1e-4);
                // A rest is likely when no pitch stands out of the rest.
                em[NP] = std::log(std::max(1e-4, 0.25 - top / tot));
                for (int to = 0; to <= NP; ++to) {
                    double best = -1e300;
                    int arg = NP;
                    for (int from = 0; from <= NP; ++from) {
                        const double cost = (to == NP || from == NP) ? (to == from ? 0 : 2.0) : 0.35 * std::abs(to - from) + (to == from ? 0 : 0.5);
                        const double v = (ti ? score[size_t(from)] : 0) - cost;
                        if (v > best) best = v, arg = from;
                    }
                    nextS[size_t(to)] = best + em[size_t(to)];
                    back[ti][size_t(to)] = arg;
                }
                score = nextS;
            }
            std::vector<int> path(nT, -1);
            if (nT) {
                int st = int(std::max_element(score.begin(), score.end()) - score.begin());
                for (size_t ti = nT; ti-- > 0;) { path[ti] = st == NP ? -1 : P0 + st; st = back[ti][size_t(st)]; }
            }
            std::string out;
            int cur = -1;
            double start = 0, len = 0;
            const auto flush = [&]() {
                if (cur >= 0 && len >= 0.25) {
                    char n[80];
                    std::snprintf(n, sizeof n, "{\"pitch\":%d,\"at\":%.2f,\"length\":%.2f}", cur, start, len);
                    out += (out.empty() ? "" : ",") + std::string(n);
                }
            };
            for (size_t q = grid.downbeat; q + 1 < grid.beats.size(); ++q)
                for (int sx = 0; sx < 4; ++sx) {
                    const double a = grid.beats[q] + (double(grid.beats[q + 1]) - grid.beats[q]) * sx / 4, z = a + (double(grid.beats[q + 1]) - grid.beats[q]) / 4;
                    std::map<int, int> votes;
                    // A frame's centre is N2/2 into it.
                    for (double c = a; c < z; c += double(H2)) {
                        const long long fi = (long long)std::lround((c - double(N2) / 2) / double(H2));
                        if (fi >= 0 && size_t(fi) < nT && path[size_t(fi)] >= 0) votes[path[size_t(fi)]]++;
                    }
                    int pick = -1, most = 0;
                    for (auto [p2, nv] : votes) if (nv > most) most = nv, pick = p2;
                    const double beatPos = double(q - grid.downbeat) + sx / 4.0;
                    if (pick == cur && cur >= 0) { len += 0.25; continue; }
                    flush();
                    cur = pick, start = beatPos, len = 0.25;
                }
            flush();
            topNotes = out;
        }
    }
    // Sections: a boundary where the 4 bars after differ most from the 4 before (loudness, harmony), at least 4 bars apart.
    const auto feat = [&](size_t a, size_t z) {
        std::array<double, 13> v{};
        for (size_t i = a; i < z && i < bars.size(); ++i) {
            double t = 0;
            for (double x : bars[i].c) t += x;
            for (int k = 0; k < 12; ++k) v[size_t(k)] += t > 0 ? bars[i].c[size_t(k)] / t : 0;
            v[12] += 10 * std::log10(bars[i].level + 1e-12) / 10;
        }
        const double n = double(std::max<size_t>(1, std::min(z, bars.size()) - a));
        for (auto& x : v) x /= n;
        return v;
    };
    const auto dist = [](const std::array<double, 13>& a, const std::array<double, 13>& b) {
        double s = 0;
        for (size_t i = 0; i < 13; ++i) s += (a[i] - b[i]) * (a[i] - b[i]) * (i == 12 ? 0.05 : 1.0);
        return std::sqrt(s);
    };
    std::vector<double> nov(bars.size(), 0);
    for (size_t b = 4; b + 4 <= bars.size(); ++b) nov[b] = dist(feat(b - 4, b), feat(b, b + 4));
    double mean = 0, sd = 0, n = 0;
    for (double x : nov) if (x > 0) mean += x, n += 1;
    mean = n ? mean / n : 0;
    for (double x : nov) if (x > 0) sd += (x - mean) * (x - mean);
    sd = n ? std::sqrt(sd / n) : 0;
    std::vector<size_t> cuts = {0};
    for (size_t b = 4; b + 4 <= bars.size(); ++b)
        if (nov[b] > mean + 0.5 * sd && nov[b] >= nov[b - 1] && nov[b] >= nov[b + 1] && b - cuts.back() >= 4) cuts.push_back(b);
    cuts.push_back(bars.size());
    // Letters by likeness: a section like an earlier one takes its letter.
    std::vector<std::array<double, 13>> seen;
    std::vector<char> letters;
    std::string sections;
    for (size_t k = 0; k + 1 < cuts.size(); ++k) {
        const auto f = feat(cuts[k], cuts[k + 1]);
        char letter = 0;
        for (size_t j = 0; j < seen.size(); ++j) if (dist(f, seen[j]) < 0.12) { letter = letters[j]; break; }
        if (!letter) letter = char('A' + std::min<size_t>(25, seen.size())), seen.push_back(f), letters.push_back(letter);
        double e = 0;
        for (size_t i = cuts[k]; i < cuts[k + 1]; ++i) e += bars[i].level;
        e /= double(std::max<size_t>(1, cuts[k + 1] - cuts[k]));
        char row[200];
        std::snprintf(row, sizeof row, "{\"label\":\"%c\",\"fromBar\":%zu,\"toBar\":%zu,\"start\":%.2f,\"end\":%.2f,\"levelDb\":%s}", letter, cuts[k] + 1, cuts[k + 1],
                      double(bars.empty() ? 0 : bars[cuts[k]].start) / kRate, double(bars.empty() ? 0 : bars[cuts[k + 1] - 1].end) / kRate, num1(10 * std::log10(e + 1e-12)).c_str());
        sections += (sections.empty() ? "" : ",") + std::string(row);
    }
    // Tempo and key every 8 bars.
    std::string tempos, keys;
    const double major[12] = {6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88};
    const double minor[12] = {6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17};
    for (size_t b0 = 0; b0 < bars.size(); b0 += 8) {
        const size_t b1 = std::min(bars.size(), b0 + 8);
        if (beat) {
            std::vector<double> iv;
            for (size_t i = grid.downbeat + b0 * 4; i + 1 < grid.beats.size() && i < grid.downbeat + b1 * 4; ++i) iv.push_back(double(grid.beats[i + 1]) - grid.beats[i]);
            std::sort(iv.begin(), iv.end());
            if (!iv.empty()) tempos += (tempos.empty() ? "" : ",") + std::string("{\"fromBar\":") + std::to_string(b0 + 1) + ",\"bpm\":" + num1(60.0 * kRate / iv[iv.size() / 2]) + "}";
        }
        double c[12] = {};
        for (size_t i = b0; i < b1; ++i) for (int k = 0; k < 12; ++k) c[k] += bars[i].c[size_t(k)];
        double best = -2;
        std::string key;
        for (int root = 0; root < 12; ++root)
            for (int m = 0; m < 2; ++m) {
                const double* prof = m ? minor : major;
                double mx = 0, my = 0;
                for (int i = 0; i < 12; ++i) mx += c[(i + root) % 12], my += prof[i];
                mx /= 12, my /= 12;
                double sxy = 0, sxx = 0, syy = 0;
                for (int i = 0; i < 12; ++i) { const double x = c[(i + root) % 12] - mx, y = prof[i] - my; sxy += x * y, sxx += x * x, syy += y * y; }
                const double r = sxx > 0 && syy > 0 ? sxy / std::sqrt(sxx * syy) : 0;
                if (r > best) best = r, key = std::string(names[root]) + (m ? "m" : "");
            }
        keys += (keys.empty() ? "" : ",") + std::string("{\"fromBar\":") + std::to_string(b0 + 1) + ",\"key\":\"" + key + "\",\"confidence\":" + num1(best) + "}";
    }
    std::string chords;
    for (size_t i = 0; i < bars.size(); ++i) chords += (chords.empty() ? "\"" : ",\"") + bars[i].chord + "\"";
    // The energy map (Leo 2026-11-28, electronic rec 7): per bar, its loudness (dB, RMS), brightness (share
    // of energy over 4 kHz), width (side against mid) and low end (share under 150 Hz), so an agent sees
    // where a song builds, drops and opens up.
    std::string energyOut;
    if (!barsOnly) {
        Biquad lo = rbj(false, 150, kRate), hi = rbj(true, 4000, kRate);
        size_t bi = 0;
        double e = 0, eh = 0, el = 0, em = 0, es = 0;
        long long n = 0;
        const auto flush = [&]() {
            if (!n) return;
            char b[200];
            std::snprintf(b, sizeof b, "%s{\"bar\":%zu,\"db\":%.1f,\"bright\":%.1f,\"width\":%.0f,\"low\":%.0f}", energyOut.empty() ? "" : ",", bi + 1,
                          10 * std::log10(e / double(n) + 1e-12), e > 0 ? 100 * eh / e : 0.0, em > 0 ? 100 * std::sqrt(es / em) : 0.0, e > 0 ? 100 * el / e : 0.0);
            energyOut += b;
            e = eh = el = em = es = 0, n = 0;
        };
        for (; bi < bars.size(); ++bi) {
            for (long long i = std::max(0LL, bars[bi].start); i < std::min(frames, bars[bi].end); ++i) {
                const double x = mono[size_t(i)], l = chL[i], r = chR[i];
                const double h = hi.run(x), w = lo.run(x);
                e += x * x, eh += h * h, el += w * w, em += (l + r) * (l + r) / 4, es += (l - r) * (l - r) / 4, ++n;
            }
            flush();
        }
    }
    std::string ear = "null";
    if (!barsOnly) {
        std::vector<std::array<long long, 2>> spans;
        std::vector<std::array<double, 12>> cs;
        for (const auto& b : bars) spans.push_back({b.start, b.end}), cs.push_back(b.c);
        ear = earOf(mono, chL, chR, frames, spans, cs);
    }
    char head[320];
    std::snprintf(head, sizeof head, "{%s\"seconds\":%.2f,\"bpm\":%.1f,\"beatConfidence\":%.2f,\"bars\":%zu,\"barsAreBeats\":%s,\"firstBarAt\":%.3f,", barsOnly ? "\"barsOnly\":true," : "", double(frames) / kRate, grid.bpm,
                  grid.confidence, bars.size(), beat ? "true" : "false", bars.empty() ? 0.0 : double(bars[0].start) / kRate);
    // Each bar's first frame (loop finding: togeda loop snaps them to the hits, crates/cli/src/loops.rs).
    std::string barStarts, beatStarts;
    for (const auto& b : bars) barStarts += (barStarts.empty() ? "" : ",") + std::to_string(b.start);
    // Every beat, and which one starts bar 1: other meters, and beat 1 chosen again by where the changes land.
    if (beat) for (const auto f : grid.beats) beatStarts += (beatStarts.empty() ? "" : ",") + std::to_string(f);
    return std::string(head) + "\"barStarts\":[" + barStarts + "],\"beatStarts\":[" + beatStarts + "],\"downbeat\":" + std::to_string(grid.downbeat) + ",\"stretches\":" + (beat ? stretchesJson(grid, kRate) : std::string("[]")) + ",\"chords\":[" + chords + "],\"sections\":[" + sections + "],\"tempo\":[" + tempos + "],\"key\":[" + keys + "],\"groove\":[" + groove +
           "],\"grooveTemplate\":" + grooveTemplate + ",\"swingPercent\":" + swingOut + ",\"bass\":[" + bassNotes + "],\"top\":[" + topNotes + "],\"energy\":[" + energyOut + "],\"feel\":{" + feelOut + "},\"ear\":" + ear + "}";
}

// The stretch featuresOf reads (up to 2 minutes from the 15% mark) decoded alone, not the whole file (Leo 2026-12-01,
// "do recs" on the similar timing: half of a library scan was decoding audio never analyzed, and a 2-hour mp3 held up
// the whole run). Seeks in the file's own rate, then resamples only the stretch. `seconds` is the whole file's length.
// What our decoders refuse (AIFC with compressed audio, m4a/AAC/ALAC/CAF) is read by Apple's ExtAudioFile on a Mac.
bool decodeFeatureStretch(const char* path, Decoded& d, double& seconds) {
    const auto window = featureWindow;
    const auto planar = [&](const std::vector<float>& inter, int ch) {
        const size_t n = inter.size() / size_t(ch);
        d.planar.assign(n * size_t(ch), 0.0f), d.channels = ch, d.frames = (long long)n;
        for (size_t i = 0; i < n; ++i)
            for (size_t c = 0; c < size_t(ch); ++c) d.planar[c * n + i] = inter[i * size_t(ch) + c];
        return n > 0;
    };
    if (std::FILE* f = std::fopen(path, "rb")) {
        const std::unique_ptr<std::FILE, int (*)(std::FILE*)> owner(f, &std::fclose);
        FileReader reader(f);
        std::string error;
        if (auto dec = daw::media::Decoder::open(reader, error)) {
            const auto info = dec->info();
            const int ch = int(std::max<uint32_t>(1, info.channels));
            const double rate = info.rate;
            if (info.frames == 0 || rate <= 0) return false;
            // The window in the file's own frames: the same place and length as at 48 kHz.
            long long from = 0, len = 0;
            window((long long)(double(info.frames) * kRate / rate), from, len);
            const long long srcFrom = (long long)(double(from) * rate / kRate), srcLen = (long long)std::ceil(double(len) * rate / kRate);
            if (srcFrom > 0 && !dec->seekFrame(uint64_t(srcFrom))) {  // a decoder that can't seek: read up to it
                std::vector<float> skip(4096 * size_t(ch));
                for (long long at = 0; at < srcFrom;) {
                    const size_t n = dec->read(skip.data(), size_t(std::min<long long>(4096, srcFrom - at)));
                    if (!n) return false;
                    at += (long long)n;
                }
            }
            std::vector<float> in(size_t(srcLen) * size_t(ch));
            size_t got = 0;
            while (got < size_t(srcLen)) {
                const size_t n = dec->read(in.data() + got * size_t(ch), std::min<size_t>(8192, size_t(srcLen) - got));
                if (!n) break;
                got += n;
            }
            in.resize(got * size_t(ch));
            seconds = double(info.frames) / rate;
            if (info.rate == uint32_t(kRate)) return planar(in, ch);
            std::vector<float> out;
            daw::media::Resampler rs(info.rate, uint32_t(kRate), uint32_t(ch));
            rs.process(in.data(), got, out);
            rs.flush(out);
            return planar(out, ch);
        }
    }
#ifdef __APPLE__
    return appleRead(path, d, seconds, true);
#else
    return false;
#endif
}

std::string featuresOf(const Decoded& d, double seconds = -1) {
    if (seconds < 0) seconds = double(d.frames) / kRate;
    const long long all = d.frames, len = std::min<long long>(all, 120LL * kRate), from = all > len ? std::min<long long>(all - len, (long long)(all * 0.15)) : 0;
    std::vector<float> mono(static_cast<size_t>(len));
    const float* chL = d.planar.data() + from;
    const float* chR = d.channels > 1 ? d.planar.data() + all + from : chL;
    for (long long i = 0; i < len; ++i) mono[size_t(i)] = 0.5f * (chL[i] + chR[i]);
    constexpr size_t N = 2048, H = 1024, MEL = 40, NC = 13;
    std::vector<double> w(N), re(N), im(N), mag(N / 2);
    for (size_t i = 0; i < N; ++i) w[i] = 0.5 - 0.5 * std::cos(2 * M_PI * double(i) / double(N - 1));
    // Mel filters, 40 Hz to 16 kHz.
    const auto hz2mel = [](double f) { return 2595 * std::log10(1 + f / 700); };
    const auto mel2hz = [](double m) { return 700 * (std::pow(10, m / 2595) - 1); };
    std::vector<double> edges(MEL + 2);
    for (size_t i = 0; i < MEL + 2; ++i) edges[i] = mel2hz(hz2mel(40) + (hz2mel(16000) - hz2mel(40)) * double(i) / double(MEL + 1));
    std::array<double, NC> mSum{}, mSq{};
    std::array<double, 12> chroma{};
    std::array<double, 10> bands{};
    std::array<double, 3> onsetBand{};
    std::vector<double> prev(N / 2, 0.0), flux;
    size_t frames = 0;
    // Spectral flatness 100 Hz-5 kHz (0 a pure tone, 1 noise): how much the file has notes, not hits and hiss.
    double flatLog = 0, flatLin = 0, flatness = 0;
    int flatN = 0, flatFrames = 0;
    // What each bin adds to, worked out once (the same values each frame gave).
    struct Bin { int8_t band = -1, chroma = -1, onset = 0; bool flat = false; double div = 1; };
    std::vector<Bin> bin(N / 2);
    for (size_t k = 1; k < N / 2; ++k) {
        const double f = double(k) * kRate / double(N);
        auto& b = bin[k];
        if (f >= 31 && f < 22000) b.band = int8_t(std::min(9.0, std::floor(std::log2(f / 31.25))));
        if (f >= 55 && f < 4000) b.chroma = int8_t(((int(std::lround(12 * std::log2(f / 440.0) + 69)) % 12) + 12) % 12);
        b.onset = int8_t(f < 200 ? 0 : f < 4000 ? 1 : 2), b.div = f < 200 ? 8.0 : f < 4000 ? 162.0 : 853.0;
        b.flat = f >= 100 && f < 5000;
    }
    struct MelW { uint16_t m, k; double w; };
    std::vector<MelW> melW;
    for (size_t m = 0; m < MEL; ++m)
        for (size_t k = size_t(edges[m] * N / kRate); k <= size_t(edges[m + 2] * N / kRate) && k < N / 2; ++k) {
            const double f = double(k) * kRate / double(N);
            const double wgt = f < edges[m + 1] ? (f - edges[m]) / (edges[m + 1] - edges[m]) : (edges[m + 2] - f) / (edges[m + 2] - edges[m + 1]);
            if (wgt > 0) melW.push_back({uint16_t(m), uint16_t(k), wgt});
        }
    std::array<std::array<double, MEL>, NC> dct{};
    for (size_t c = 0; c < NC; ++c)
        for (size_t m = 0; m < MEL; ++m) dct[c][m] = std::cos(M_PI * double(c) * (double(m) + 0.5) / double(MEL));
    std::vector<double> lg(N / 2), ln(N / 2);
    for (long long at = 0; at + (long long)N <= len; at += H) {
        for (size_t i = 0; i < N; ++i) re[i] = mono[size_t(at) + i] * w[i], im[i] = 0;
        fft(re, im);
        double fl = 0;
        for (size_t k = 1; k < N / 2; ++k) {
            mag[k] = std::sqrt(re[k] * re[k] + im[k] * im[k]);
            const double p2 = mag[k] * mag[k];  // its own statement, as before: no fused multiply-add
            lg[k] = p2 + 1e-9, ln[k] = mag[k] + 1e-9;
        }
        daw::vec::logs(lg.data() + 1, ln.data() + 1, N / 2 - 1);  // log10 and ln, all bins at once
        for (size_t k = 1; k < N / 2; ++k) {
            const Bin& b = bin[k];
            const double p2 = mag[k] * mag[k];
            if (b.band >= 0) bands[size_t(b.band)] += p2;
            if (b.chroma >= 0) chroma[size_t(b.chroma)] += mag[k];
            const double dd = lg[k] - prev[k];
            // Each band's rises per bin, so the many high bins don't outweigh the few low ones.
            if (dd > 0) { fl += dd; onsetBand[size_t(b.onset)] += dd / b.div; }
            prev[k] = lg[k];
            if (b.flat) { flatLog += ln[k]; flatLin += mag[k]; ++flatN; }
        }
        flux.push_back(fl);
        // Silent frames say nothing about it.
        if (flatN && flatLin / flatN > 1e-4) { flatness += std::min(1.0, std::exp(flatLog / flatN) / (flatLin / flatN)); ++flatFrames; }
        flatLog = flatLin = 0, flatN = 0;
        std::array<double, MEL> melE{};
        for (const MelW& x : melW) melE[x.m] += x.w * mag[x.k] * mag[x.k];
        std::array<double, MEL> melLog{};
        for (size_t m = 0; m < MEL; ++m) melLog[m] = std::log(melE[m] + 1e-10);
        for (size_t c = 0; c < NC; ++c) {
            double v = 0;
            for (size_t m = 0; m < MEL; ++m) v += melLog[m] * dct[c][m];
            mSum[c] += v, mSq[c] += v * v;
        }
        ++frames;
    }
    if (!frames) return "{\"error\":\"too short\"}";
    // The key (Krumhansl-Kessler profiles): its tonic first, so a song and its transposition read the same.
    const double maj[12] = {6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88}, mnr[12] = {6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17};
    double cs = 0;
    for (double v : chroma) cs += v;
    int tonic = 0; bool minor = false; double best = -1e9;
    for (int r = 0; r < 12; ++r)
        for (int mode = 0; mode < 2; ++mode) {
            double c = 0;
            for (int i = 0; i < 12; ++i) c += chroma[size_t((i + r) % 12)] / std::max(1e-9, cs) * (mode ? mnr[i] : maj[i]);
            if (c > best) best = c, tonic = r, minor = mode == 1;
        }
    // findBeats mixes its channels as (l + r) / 2, which is mono exactly: no interleaved copy.
    const auto grid = daw::media::findBeats(mono.data(), size_t(len), 1, kRate, 4);
    // Low end (Leo 2026-11-28, compare recs 4): how much of what's under 120 Hz is side (not mono), and how
    // far the mids (200 Hz-2 kHz) duck just after each beat against just before the next (sidechain room).
    double lowMid = 0, lowSide = 0, duckDb = 0;
    {
        Biquad ll = rbj(false, 120, kRate), lr = rbj(false, 120, kRate), h1 = rbj(true, 200, kRate), l1 = rbj(false, 2000, kRate);
        std::vector<float> mids(static_cast<size_t>(len));
        for (long long i = 0; i < len; ++i) {
            const double a = ll.run(chL[i]), b = lr.run(chR[i]);
            lowMid += (a + b) * (a + b) / 4, lowSide += (a - b) * (a - b) / 4;
            mids[size_t(i)] = float(l1.run(h1.run(mono[size_t(i)])));
        }
        const auto rms = [&](long long a, long long b) { double e = 0; long long n = 0; for (long long i = std::max(0LL, a); i < std::min(len, b); ++i) e += double(mids[size_t(i)]) * mids[size_t(i)], ++n; return n ? 10 * std::log10(e / double(n) + 1e-12) : -120.0; };
        double sum = 0; int n = 0;
        const long long ms1 = kRate / 1000;
        for (size_t q = 0; q + 1 < grid.beats.size(); ++q) {
            const long long b0 = grid.beats[q], b1 = grid.beats[q + 1];
            if (b1 - b0 < 150 * ms1) continue;
            sum += rms(b0 + 20 * ms1, b0 + 80 * ms1) - rms(b1 - 80 * ms1, b1 - 20 * ms1), ++n;
        }
        duckDb = n ? sum / n : 0;
    }
    double tot = 0;
    for (double b : bands) tot += b;
    double peak = 0, ms = 0;
    for (float x : mono) peak = std::max(peak, double(std::fabs(x))), ms += double(x) * x;
    ms /= double(std::max<long long>(1, len));
    // Onsets a second: flux peaks over a running threshold.
    double fm = 0;
    for (double v : flux) fm += v / double(flux.size());
    int onsets = 0;
    for (size_t i = 1; i + 1 < flux.size(); ++i) if (flux[i] > 1.5 * fm && flux[i] >= flux[i - 1] && flux[i] > flux[i + 1]) ++onsets;
    const double ob = onsetBand[0] + onsetBand[1] + onsetBand[2] + 1e-9;
    std::string o = "{";
    const auto arr = [&](const char* name, auto&& vals, int n, auto&& f) { o += std::string("\"") + name + "\":["; for (int i = 0; i < n; ++i) { char b[32]; std::snprintf(b, sizeof b, "%s%.4f", i ? "," : "", double(f(vals, i))); o += b; } o += "],"; };
    arr("mfccMean", mSum, int(NC), [&](auto& v, int i) { return v[size_t(i)] / double(frames); });
    arr("mfccStd", mSq, int(NC), [&](auto& v, int i) { const double mu = mSum[size_t(i)] / double(frames); return std::sqrt(std::max(0.0, v[size_t(i)] / double(frames) - mu * mu)); });
    arr("chroma", chroma, 12, [&](auto& v, int i) { return v[size_t((i + tonic) % 12)] / std::max(1e-9, cs); });
    arr("bands", bands, 10, [&](auto& v, int i) { return 10 * std::log10(v[size_t(i)] / std::max(1e-12, tot) + 1e-9); });
    char tail[480];
    std::snprintf(tail, sizeof tail, "\"tonic\":%d,\"minor\":%s,\"bpm\":%.2f,\"beatStrength\":%.2f,\"onsetsPerSecond\":%.3f,\"onsetLow\":%.3f,\"onsetMid\":%.3f,\"onsetHigh\":%.3f,\"rmsDb\":%.2f,\"crestDb\":%.2f,\"flatness\":%.4f,\"lowSidePercent\":%.2f,\"duckDb\":%.2f,\"seconds\":%.2f}",
                  tonic, minor ? "true" : "false", grid.bpm, grid.confidence, double(onsets) / (double(len) / kRate), onsetBand[0] / ob, onsetBand[1] / ob, onsetBand[2] / ob,
                  10 * std::log10(ms + 1e-12), 20 * std::log10((peak + 1e-9) / std::sqrt(ms + 1e-12)), flatFrames ? flatness / flatFrames : 1.0, 100 * lowSide / std::max(1e-12, lowMid + lowSide), duckDb, seconds);
    return o + tail;
}

template <class S>
std::string analyzeBuffers(const std::vector<float>& l, const std::vector<float>& r, long long from, long long frames, const std::vector<S>& sections,
                           const std::string& miss, const std::string& tracks) {
    daw::LoudnessMeter all(kRate), mono(kRate);
    std::vector<float> m(static_cast<size_t>(frames));
    for (long long i = 0; i < frames; ++i) m[size_t(i)] = 0.5f * (l[size_t(i)] + r[size_t(i)]);
    all.add(l.data(), r.data(), int(frames)), mono.add(m.data(), m.data(), int(frames));
    long long clipped = 0;
    double ll = 0, rr = 0, lr = 0, eTot = 0, eLow = 0, eHigh = 0;
    Biquad lo[2] = {rbj(false, 250, kRate), rbj(false, 250, kRate)}, hi[2] = {rbj(true, 4000, kRate), rbj(true, 4000, kRate)};
    for (long long i = 0; i < frames; ++i) {
        const double a = l[size_t(i)], b = r[size_t(i)];
        clipped += (std::fabs(a) >= 1.0) + (std::fabs(b) >= 1.0);
        ll += a * a, rr += b * b, lr += a * b;
        eTot += a * a + b * b;
        const double la = lo[0].run(a), lb = lo[1].run(b), ha = hi[0].run(a), hb = hi[1].run(b);
        eLow += la * la + lb * lb, eHigh += ha * ha + hb * hb;
    }
    const double eMid = std::max(0.0, eTot - eLow - eHigh), share = eTot > 0 ? 100 / eTot : 0;
    // Silent stretches: 100 ms blocks under -60 dBFS, one second or longer.
    std::string silent;
    {
        const long long blk = kRate / 10;
        long long runStart = -1;
        const auto close = [&](long long end) {
            if (runStart >= 0 && end - runStart >= kRate)
                silent += (silent.empty() ? "" : ",") + std::string("[") + std::to_string(from + runStart) + "," + std::to_string(from + end) + "]";
            runStart = -1;
        };
        for (long long b0 = 0; b0 < frames; b0 += blk) {
            double e = 0;
            const long long n = std::min(blk, frames - b0);
            for (long long i = b0; i < b0 + n; ++i) e += 0.5 * (double(l[size_t(i)]) * l[size_t(i)] + double(r[size_t(i)]) * r[size_t(i)]);
            const bool quiet = 10 * std::log10(e / double(n) + 1e-20) < -60;
            if (quiet && runStart < 0) runStart = b0;
            if (!quiet) close(b0);
        }
        close(frames);
    }
    std::string secs;
    for (const auto& s : sections) {
        const long long a = std::max(from, s.start) - from, b = std::min(from + frames, s.end) - from;
        if (b <= a) continue;
        daw::LoudnessMeter sm(kRate);
        sm.add(l.data() + a, r.data() + a, int(b - a));
        float pk = 0;
        for (long long i = a; i < b; ++i) pk = std::max(pk, std::max(std::fabs(l[size_t(i)]), std::fabs(r[size_t(i)])));
        secs += (secs.empty() ? "" : ",") + std::string("{\"name\":\"") + esc(s.name) + "\",\"start\":" + std::to_string(s.start) + ",\"end\":" +
                std::to_string(s.end) + ",\"lufs\":" + num1(sm.integrated()) + ",\"peak\":" + num1(pk > 0 ? 20 * std::log10(pk) : -INFINITY) + "}";
    }
    const double corr = ll > 0 && rr > 0 ? lr / std::sqrt(ll * rr) : 1.0;
    char head[640];
    std::snprintf(head, sizeof head,
                  "{\"from\":%lld,\"frames\":%lld,\"seconds\":%.3f,\"lufs\":%s,\"range\":%s,\"truePeak\":%s,\"samplePeak\":%s,\"clippedSamples\":%lld,"
                  "\"balance\":{\"lowPercent\":%s,\"midPercent\":%s,\"highPercent\":%s},\"mono\":{\"correlation\":%.2f,\"lufs\":%s,\"dropLu\":%s},",
                  from, frames, double(frames) / kRate, num1(all.integrated()).c_str(), num1(all.range()).c_str(), num1(all.truePeakDb()).c_str(),
                  num1(all.samplePeakDb()).c_str(), clipped, num1(eLow * share).c_str(), num1(eMid * share).c_str(), num1(eHigh * share).c_str(), corr,
                  num1(mono.integrated()).c_str(), num1(all.integrated() - mono.integrated()).c_str());
    return std::string(head) + "\"silent\":[" + silent + "],\"sections\":[" + secs + "],\"tracks\":[" + tracks + "],\"missing\":[" + miss + "]" +
           toneAndTime(l, r, frames) + "}";
}

template <class S>
std::string analyzeMix(const daw::Snapshot& raw, long long from, long long frames, const std::vector<S>& sections, const std::string& miss) {
    // Renders a pass (track -1: the mix) whole, as the export does (As Heard: each track's level in the mix).
    const auto pass = [&](int track, std::vector<float>& l, std::vector<float>& r) {
        daw::Exporter ex(daw::exportView(raw, track, daw::StemMode::AsHeard, raw.master), 2, from + frames, from, track < 0);
        l.assign(size_t(frames), 0.0f), r.assign(size_t(frames), 0.0f);
        long long at = 0;
        for (int n; at < frames && (n = ex.render(l.data() + at, r.data() + at, int(std::min<long long>(8192, frames - at)))) > 0;) at += n;
    };
    // The mix renders on a thread of its own beside the tracks' passes (Fable's audit: it ran first, alone,
    // 0.3-0.4 s before the track workers started); each track's share is worked out once both are done.
    std::vector<float> l, r;
    std::thread mixPass([&] { pass(-1, l, r); });
    struct Row { std::string head; double e = 0; };
    std::vector<Row> rows(raw.tracks.size());
    {
        std::atomic<size_t> next{0};
        std::vector<std::thread> pool;
        const unsigned n = std::max(1u, std::min<unsigned>({std::thread::hardware_concurrency(), 8u, unsigned(raw.tracks.size())}));
        for (unsigned w = 0; w < n && !raw.tracks.empty(); ++w)
            pool.emplace_back([&] {
                std::vector<float> tl, tr;
                for (size_t t; (t = next++) < raw.tracks.size();) {
                    pass(int(t), tl, tr);
                    daw::LoudnessMeter tm(kRate);
                    tm.add(tl.data(), tr.data(), int(frames));
                    float pk = 0;
                    double e = 0;
                    for (long long i = 0; i < frames; ++i) {
                        pk = std::max(pk, std::max(std::fabs(tl[size_t(i)]), std::fabs(tr[size_t(i)])));
                        e += double(tl[size_t(i)]) * tl[size_t(i)] + double(tr[size_t(i)]) * tr[size_t(i)];
                    }
                    rows[t] = {"{\"track\":" + std::to_string(t) + ",\"lufs\":" + num1(tm.integrated()) + ",\"peak\":" + num1(pk > 0 ? 20 * std::log10(pk) : -INFINITY), e};
                }
            });
        for (auto& t : pool) t.join();
    }
    mixPass.join();
    double eTot = 0;
    for (long long i = 0; i < frames; ++i) eTot += double(l[size_t(i)]) * l[size_t(i)] + double(r[size_t(i)]) * r[size_t(i)];
    const double share = eTot > 0 ? 100 / eTot : 0;
    std::string tracks;
    for (const auto& row : rows) tracks += (tracks.empty() ? "" : ",") + row.head + ",\"energyPercent\":" + num1(row.e * share) + "}";
    return analyzeBuffers(l, r, from, frames, sections, miss, tracks);
}

}  // namespace

// togeda-render device <program> [--in <audio>] [--side <audio>] [--out <out.wav>] [--bpm n] [--sr n]: a user device (issue #631) heard
// before it goes to anyone (`togeda device test`). Its program text (crates/device) plays a test set (a sine sweep,
// noise bursts, then silence for its tail) or the given audio at its own rate (--sr another; 48 kHz for the test set), and the numbers come back as JSON: level,
// DC, clipping, how long it rings, and its CPU. An instrument (DEV-11) plays a test phrase instead: a low and a high
// note, soft and hard, a held chord past its voices, a fast run, a pitch bend and the sustain pedal. A device that
// hears a sidechain gets --side, else a kick on every beat; the JSON then says how far it dips under the side's hits.
// Modulation outputs and displays come back as their lowest, highest and cycles a beat; a MIDI device's notes as a list.
// A mod output's cycles a beat (`steps` of its values a beat): the lag at which it best repeats itself (its normalised
// autocorrelation's first peak near the highest, within half of what was heard, so at least two cycles), refined
// between values. Counting crossings of the middle missed by the part-cycle at the ends (a 4-beat saw read 4.25) and
// by shapes that cross more than twice a cycle (a cycloid's x and y). -1: moves but never repeats within 3/4 of what
// was heard (a single step, random steps, a cycle longer than that). Long runs are averaged down to at most 4096 values first.
static double cyclesPerBeat(const std::vector<float>& raw, double steps) {
    size_t every = std::max<size_t>(1, (raw.size() + 4095) / 4096);
    std::vector<double> x;
    for (size_t i = 0; i + every <= raw.size(); i += every) {
        double a = 0;
        for (size_t j = 0; j < every; ++j) a += raw[i + j];
        x.push_back(a / double(every));
    }
    steps /= double(every);
    const size_t n = x.size();
    if (n < 8) return -1;
    double mean = 0;
    for (double y : x) mean += y;
    mean /= double(n);
    for (double& y : x) y -= mean;
    const size_t most = n / 2, far = n * 3 / 4;
    std::vector<double> r(far + 2, 0.0);
    for (size_t lag = 1; lag <= far + 1 && lag < n; ++lag) {
        double xy = 0, xx = 0, yy = 0;
        for (size_t i = 0; i + lag < n; ++i) xy += x[i] * x[i + lag], xx += x[i] * x[i], yy += x[i + lag] * x[i + lag];
        r[lag] = xx > 0 && yy > 0 ? xy / std::sqrt(xx * yy) : 0;
    }
    // Past the first dip (a shape is most like itself at small lags), the best peak; then the first peak within 3 % of
    // it (a cycle, not two; a step pattern's half that nearly repeats is not its cycle).
    size_t from = 2;
    while (from <= most && r[from] > 0.2) ++from;
    double best = -1;
    for (size_t lag = from; lag <= most; ++lag) best = std::max(best, r[lag]);
    if (best < 0.6) return -1;
    for (size_t lag = std::max<size_t>(from, 1); lag <= most; ++lag) {
        if (r[lag] < 0.97 * best || r[lag] < r[lag - 1] || r[lag] < r[lag + 1]) continue;
        const auto peak = [&](size_t k) { const double a = r[k - 1], b = r[k], c = r[k + 1], d = a - 2 * b + c; return double(k) + (d < 0 ? std::clamp(0.5 * (a - c) / d, -0.5, 0.5) : 0.0); };
        // The furthest whole number of cycles it still repeats at (up to 3/4 of what was heard) sharpens the length.
        double at = peak(lag);
        for (size_t k = 2; k <= 64 && at >= 2 && double(k) * at + 2 <= double(far); ++k) {
            const size_t m = size_t(std::lround(at * double(k))), w = std::max<size_t>(2, std::min<size_t>(m / 20, size_t(at / 4)));
            size_t top = m;
            for (size_t j = std::max<size_t>(2, m > w ? m - w : 2); j <= std::min(far, m + w); ++j) if (r[j] > r[top]) top = j;
            if (r[top] < 0.8 * best || top >= far) break;
            at = peak(top) / double(k);
        }
        if (!(at >= 1)) return -1;
        // Then from the signal itself: from its first rise through the middle to the rise nearest a whole number of
        // those cycles later (other rises within a cycle, a cycloid's, are passed over).
        std::vector<double> ups;
        for (size_t i = 1; i < n; ++i) if (x[i - 1] < 0 && x[i] >= 0) ups.push_back(double(i - 1) + -x[i - 1] / (x[i] - x[i - 1]));
        if (ups.size() >= 2) {
            const double t0 = ups[0];
            const double cycles = std::floor((ups.back() - t0) / at + 0.5);
            if (cycles >= 1) {
                double near = t0, miss = INFINITY;
                for (double u : ups) if (std::fabs(u - t0 - cycles * at) < miss) miss = std::fabs(u - t0 - cycles * at), near = u;
                if (miss < 0.1 * at) at = (near - t0) / cycles;
            }
        }
        return steps / at;
    }
    return -1;
}

static int deviceTest(int argc, char** argv) {
    std::string program;
    {
        std::ifstream f(argv[2], std::ios::binary);
        if (!f) return std::printf("{\"error\":\"can't read the program\"}\n"), 2;
        std::ostringstream ss;
        ss << f.rdbuf();
        program = ss.str();
    }
    std::string in, out, side;
    double bpm = 120, askedRate = 0;  // --sr, else the input's own rate, else 48 kHz
    double listen = 0;  // --listen: seconds after the input it hears at least (its longest delay or record and ring)
    bool hearsSide = false;  // the device reads `sidechain` (the CLI knows from its file)
    bool empty = false;      // no test phrase: a MIDI device's seq on an empty track
    for (int i = 3; i < argc; ++i) {
        const std::string k = argv[i];
        if (k == "--hears-side") { hearsSide = true; continue; }
        if (k == "--empty") { empty = true; continue; }
        if (i + 1 >= argc) break;
        if (k == "--in") in = argv[++i];
        else if (k == "--side") side = argv[++i];
        else if (k == "--out") out = argv[++i];
        else if (k == "--bpm") bpm = std::atof(argv[++i]);
        else if (k == "--sr") askedRate = std::atof(argv[++i]);
        else if (k == "--listen") listen = std::atof(argv[++i]);
    }
    if (!(bpm >= 1 && bpm <= 999)) return std::printf("{\"error\":\"--bpm must be 1 to 999\"}\n"), 2;
    if (askedRate != 0 && !(askedRate >= 8000 && askedRate <= 384000)) return std::printf("{\"error\":\"--sr must be 8000 to 384000\"}\n"), 2;
    // What it plays at: --sr, else the given audio's own rate (so --out comes back at it), else 48 kHz.
    if (askedRate == 0 && !in.empty()) askedRate = fileRate(in);
    const double rate = askedRate >= 8000 && askedRate <= 384000 ? std::round(askedRate) : 48000;
    const int block = 256;
    std::string error;
    auto dev = bridge::makeDevice(program, rate, block, error);
    if (!dev) {
        std::string e;
        for (char c : error) { if (c == '"' || c == '\\') e += '\\'; e += c < 32 ? ' ' : c; }
        return std::printf("{\"error\":\"%s\"}\n", e.c_str()), 0;  // the CLI reads the reason
    }
    std::vector<float> l, r;
    size_t signalEnd = 0;
    std::vector<bridge::MidiEvent> notes;  // an instrument's phrase, frames from the start
    std::vector<bridge::MidiEvent> made;   // what a MIDI device made of it
    const bool midiDev = dev->midiEffect();
    // The test phrase: for an instrument and a MIDI device, and over the sound for a modulator that hears notes.
    if ((dev->instrument() || midiDev || dev->hearsNotes()) && !empty) {
        const auto at = [&](double sec, int status, int d1, int d2) { notes.push_back({int32_t(sec * rate), uint8_t(status), uint8_t(d1), uint8_t(d2), 0}); };
        at(0.0, 0x90, 36, 100); at(0.45, 0x80, 36, 0);                 // a low note
        at(0.5, 0x90, 96, 127); at(0.95, 0x80, 96, 0);                 // a high note, hard
        at(1.0, 0x90, 60, 20); at(1.45, 0x80, 60, 0);                  // soft
        for (int k = 0; k < 10; ++k) at(1.5, 0x90, 48 + 4 * k, 90);    // a chord of 10: more than most voices
        at(2.5, 0xE0, 0, 127);                                         // bend up
        for (int k = 0; k < 10; ++k) at(3.0, 0x80, 48 + 4 * k, 0);
        at(3.0, 0xE0, 0, 64);
        for (int k = 0; k < 16; ++k) { at(3.2 + k * 0.0625, 0x90, 72 + (k % 8), 100); at(3.2 + k * 0.0625 + 0.05, 0x80, 72 + (k % 8), 0); }
        at(4.4, 0xB0, 64, 127); at(4.4, 0x90, 64, 100); at(4.5, 0x80, 64, 0); at(5.5, 0xB0, 64, 0);  // held by the pedal
    }
    if (dev->instrument() || midiDev) {
        l.assign(size_t(5.5 * rate), 0.0f);
        r = l;
    } else if (!in.empty()) {
        Decoded d;
        if (!decodeAny(in, d, int(rate))) return std::printf("{\"error\":\"not audio\"}\n"), 2;
        l.assign(d.planar.begin(), d.planar.begin() + d.frames);
        if (d.channels > 1) r.assign(d.planar.begin() + d.frames, d.planar.begin() + 2 * d.frames); else r = l;
    } else {
        // 2 s sweep 20 Hz to 20 kHz at -12 dBFS, 0.5 s silence, four 100 ms noise bursts 150 ms apart.
        const double amp = std::pow(10.0, -12.0 / 20.0);
        const size_t sweep = size_t(2 * rate);
        double ph = 0;
        uint32_t seed = 12345;
        for (size_t i = 0; i < sweep; ++i) {
            const double f = 20 * std::pow(1000.0, double(i) / sweep);
            ph += 2 * M_PI * f / rate;
            l.push_back(float(amp * std::sin(ph)));
        }
        l.resize(l.size() + size_t(0.5 * rate), 0.0f);
        for (int b = 0; b < 4; ++b) {
            for (size_t i = 0; i < size_t(0.1 * rate); ++i) {
                seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
                l.push_back(float(amp * (double(seed) / 2147483648.0 - 1.0)));
            }
            l.resize(l.size() + size_t(0.15 * rate), 0.0f);
        }
        r = l;
    }
    // A given sidechain longer than the input: the input waits in silence until it ends, so the tail has neither.
    Decoded sideAudio;
    if (!side.empty() && !decodeAny(side, sideAudio, int(rate))) return std::printf("{\"error\":\"the sidechain is not audio\"}\n"), 2;
    if (sideAudio.frames > l.size()) l.resize(sideAudio.frames, 0.0f), r.resize(sideAudio.frames, 0.0f);
    signalEnd = l.size();
    // Its tail (or --listen, up to 130 s) plus 4 s, so a long release, ring or tap is heard out (a note that never
    // stops shows as still sounding).
    const size_t tail = size_t((std::max(dev->tailSeconds(), std::isfinite(listen) ? std::min(listen, 130.0) : 0.0) + 4) * rate);
    l.resize(signalEnd + tail, 0.0f);
    r.resize(signalEnd + tail, 0.0f);
    // The sidechain: the given audio, else a kick (a 60 Hz thump, 120 ms) on every beat, over the whole test.
    std::vector<float> sl(l.size(), 0.0f), sr(l.size(), 0.0f);
    if (!side.empty()) {
        const Decoded& d = sideAudio;
        for (size_t i = 0; i < d.frames; ++i) { sl[i] = d.planar[i]; sr[i] = d.channels > 1 ? d.planar[d.frames + i] : sl[i]; }
    } else {
        const size_t beat = size_t(60.0 / bpm * rate), len = size_t(0.12 * rate);
        for (size_t b = 0; b < signalEnd; b += beat)  // none in the tail, so what rings there is the device's
            for (size_t i = 0; i < len && b + i < signalEnd; ++i) sl[b + i] = sr[b + i] = float(0.8 * std::exp(-double(i) / (0.04 * rate)) * std::sin(2 * M_PI * 60 * double(i) / rate));
    }
    const int nMods = dev->mods();
    std::vector<std::vector<float>> modVals(size_t(std::max(nMods, 0)));
    std::vector<float> modBuf(size_t(std::max(nMods, 1)) * bridge::kModSteps);
    std::vector<std::pair<float, float>> shownRange;
    float shownBuf[64];
    bridge::BlockTime t;
    t.rate = rate;
    t.bpm = bpm > 0 ? bpm : 120;
    t.playing = true;
    double voiceNs = 0, voiceFrames = 0, activeFrames = 0, idleNs = 0, idleFrames = 0;
    int voiceAll = 1;
    const auto t0 = std::chrono::steady_clock::now();
    for (size_t at = 0; at < l.size(); at += block) {
        const int n = int(std::min(size_t(block), l.size() - at));
        t.sample = double(at);
        std::vector<bridge::MidiEvent> here;
        for (auto e : notes) if (e.frame >= int(at) && e.frame < int(at) + n) { e.frame -= int32_t(at); here.push_back(e); }
        if (!here.empty()) dev->midi(here.data(), int(here.size()));
        dev->sidechain(sl.data() + at, sr.data() + at);
        const auto b0 = std::chrono::steady_clock::now();
        dev->process(l.data() + at, r.data() + at, n, t);
        if (dev->instrument()) {
            // An instrument's CPU with every voice sounding: its time a voice, over the blocks voices sounded in.
            int on = 0, all = 1;
            bridge::deviceVoices(*dev, on, all);
            voiceAll = all;
            const double took = double(std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now() - b0).count());
            // What runs with no voice (a post stage, the device's own work) once; the rest is the voices'.
            if (on > 0) voiceNs += took, activeFrames += n, voiceFrames += double(on) * n;
            else idleNs += took, idleFrames += n;
        }
        if (nMods > 0) {
            const int k = dev->modOut(modBuf.data(), nMods, bridge::kModSteps);
            for (int m = 0; m < nMods; ++m) for (int j = 0; j < k; ++j) modVals[size_t(m)].push_back(modBuf[size_t(m) * bridge::kModSteps + j]);
        }
        const int ns = dev->shown(shownBuf, 64);
        if (shownRange.size() < size_t(ns / 2)) shownRange.resize(size_t(ns / 2), {INFINITY, -INFINITY});
        for (int d = 0; d + 1 < ns; d += 2) {
            if (std::isnan(shownBuf[d])) continue;
            auto& x = shownRange[size_t(d / 2)];
            x.first = std::min(x.first, shownBuf[d]);
            x.second = std::max(x.second, shownBuf[d + 1]);
        }
        if (midiDev) {
            bridge::MidiEvent out[bridge::kMaxEvents];
            const int k = dev->midiOut(out, bridge::kMaxEvents);
            for (int i = 0; i < k; ++i) { out[i].frame += int32_t(at); made.push_back(out[i]); }
        }
    }
    if (midiDev) {
        // A MIDI device (DEV-12): what the phrase became, and any note it never let go of.
        int on[16][128] = {};
        int ins = 0, outs = 0, stuck = 0, last = 0;
        for (const auto& e : notes) ins += (e.status & 0xF0) == 0x90 && e.data2;
        for (const auto& e : made) {
            const int k = e.status & 0xF0, c = e.status & 15, p = e.data1 & 127;
            if (k == 0x90 && e.data2) { ++outs; ++on[c][p]; last = std::max(last, int(e.frame)); }
            else if ((k == 0x80 || k == 0x90) && on[c][p] > 0) --on[c][p];
        }
        for (auto& c : on) for (int x : c) stuck += x;
        // Every note it made: start (s), pitch, velocity, length (s; -1 never ends), channel (0-15). The CLI shows
        // the first ones (all with --all) and writes them all to --out.
        std::string list;
        int listed = 0;
        for (size_t i = 0; i < made.size(); ++i) {
            const auto& e = made[i];
            if ((e.status & 0xF0) != 0x90 || !e.data2) continue;
            double len = -1;
            for (size_t j = i + 1; j < made.size(); ++j) {
                const auto& f = made[j];
                if ((f.status & 15) == (e.status & 15) && (f.data1 & 127) == (e.data1 & 127) && ((f.status & 0xF0) == 0x80 || ((f.status & 0xF0) == 0x90 && !f.data2))) { len = (f.frame - e.frame) / rate; break; }
            }
            char b[112];
            std::snprintf(b, sizeof b, "%s[%.4f,%d,%d,%.4f,%d]", listed ? "," : "", e.frame / rate, e.data1 & 127, e.data2, len, e.status & 15);
            list += b;
            ++listed;
        }
        std::printf("{\"midi\":true,\"rate\":%.0f,\"notesIn\":%d,\"notesOut\":%d,\"stuck\":%d,\"lastSeconds\":%.2f,\"made\":[%s]}\n", rate, ins, outs, stuck, last / rate, list.c_str());
        return 0;
    }
    const double ns = double(std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now() - t0).count());
    double peak = 0, sum = 0, dc = 0;
    size_t loud = 0;
    for (size_t i = 0; i < l.size(); ++i) {
        const double a = std::max(std::fabs(l[i]), std::fabs(r[i]));
        peak = std::max(peak, a);
        sum += 0.5 * (double(l[i]) * l[i] + double(r[i]) * r[i]);
        dc += 0.5 * (l[i] + r[i]);
        if (a >= 0.999) ++loud;
    }
    // How long it rings after the input (or the phrase) ends: the last sample above -60 dBFS. A sound still above that
    // in the last 0.1 s never died away in the test (`sounding`).
    size_t last = signalEnd;
    for (size_t i = signalEnd; i < l.size(); ++i) if (std::max(std::fabs(l[i]), std::fabs(r[i])) > 0.001) last = i;
    const bool sounding = last + size_t(0.1 * rate) >= l.size();
    const auto db = [](double x) { return x > 1e-10 ? 20 * std::log10(x) : -200.0; };
    // Under the sidechain: the output's level while the side is loud against while it is quiet, over the input's part.
    double dip = NAN;  // null in the JSON: the side had no hits with gaps between to compare
    if (hearsSide) {
        double on = 0, off = 0;
        size_t nOn = 0, nOff = 0;
        float env = 0;
        for (size_t i = 0; i < signalEnd; ++i) {
            env = std::max(std::fabs(sl[i]), env * 0.9995f);
            const double y = 0.5 * (double(l[i]) * l[i] + double(r[i]) * r[i]);
            if (env > 0.25f) on += y, ++nOn; else if (env < 0.02f) off += y, ++nOff;
        }
        if (nOn && nOff && on > 0 && off > 0) dip = 10 * std::log10((on / nOn) / (off / nOff));
    }
    std::string mods, shows;
    const double beat = 60.0 / bpm * rate / bridge::kModStep;  // mod steps a beat
    for (size_t m = 0; m < modVals.size(); ++m) {
        const auto& v = modVals[m];
        float lo = INFINITY, hi = -INFINITY;
        for (float x : v) lo = std::min(lo, x), hi = std::max(hi, x);
        const double perBeat = v.empty() || hi - lo < 1e-6 ? 0 : cyclesPerBeat(v, beat);
        char b[96];
        std::snprintf(b, sizeof b, "%s[%.3f,%.3f,%.6f]", m ? "," : "", v.empty() ? 0.0 : lo, v.empty() ? 0.0 : hi, perBeat);
        mods += b;
    }
    for (size_t d = 0; d < shownRange.size(); ++d) {
        const auto& x = shownRange[d];
        const bool any = x.first <= x.second;
        char b[64];
        std::snprintf(b, sizeof b, "%s%s", d ? "," : "", any ? "" : "null");
        shows += b;
        if (any) { std::snprintf(b, sizeof b, "[%.4f,%.4f]", x.first, x.second); shows += b; }
    }
    std::printf("{\"rate\":%.0f,\"instrument\":%s,\"peakDb\":%.2f,\"rmsDb\":%.2f,\"dc\":%.5f,\"overZero\":%zu,\"ringsSeconds\":%.2f,\"sounding\":%s,\"cpuPercent\":%.3f,\"cpuAllVoicesPercent\":%.3f,\"seconds\":%.2f,\"side\":%s,\"dipDb\":%s,\"mods\":[%s],\"shown\":[%s]}\n",
                rate, dev->instrument() ? "true" : "false", db(peak), db(std::sqrt(sum / double(l.size()))), dc / double(l.size()), loud, double(last - signalEnd) / rate,
                sounding ? "true" : "false", ns / (double(l.size()) / rate * 1e9) * 100,
                voiceFrames > 0 ? [&] {
                    const double idle = idleFrames > 0 ? idleNs / idleFrames : 0;  // ns a frame with no voice sounding
                    return (idle + std::max(0.0, voiceNs - idle * activeFrames) / voiceFrames * voiceAll) * rate / 1e9 * 100;
                }() : 0.0, double(l.size()) / rate, hearsSide ? "true" : "false", std::isnan(dip) ? "null" : std::to_string(dip).c_str(), mods.c_str(), shows.c_str());
    if (!out.empty()) {
        std::vector<float> inter(l.size() * 2);
        for (size_t i = 0; i < l.size(); ++i) { inter[2 * i] = l[i]; inter[2 * i + 1] = r[i]; }
        uint8_t h[daw::wav::kStreamHeader];
        daw::wav::streamHeader(h, true, 2, int(rate), 32, inter.size() * 4);
        std::FILE* o = std::fopen(out.c_str(), "wb");
        if (!o) return 2;
        const bool ok = std::fwrite(h, 1, sizeof h, o) == sizeof h && std::fwrite(inter.data(), 4, inter.size(), o) == inter.size();
        if (std::fclose(o) != 0 || !ok) { std::fprintf(stderr, "couldn't write %s\n", out.c_str()); return 2; }
    }
    return 0;
}

int main(int argc, char** argv) {
    // The beat finder's FFT frames on all cores (the same beats as one thread finds).
    daw::media::setParallelFor([](size_t n, const std::function<void(size_t)>& fn) { parallelFor(n, fn, 1); });
    if (argc == 3 && std::string(argv[1]) == "probe") return probe(argv[2]);
    if (argc == 2 && std::string(argv[1]) == "au") return listAu();
    if (argc >= 3 && std::string(argv[1]) == "device") return deviceTest(argc, argv);
    if (argc >= 3 && std::string(argv[1]) == "analyze-wav") {
        // A bounced file's numbers (the app's print with plug-ins): as --analyze, without the tracks.
        struct Sec { long long start, end; std::string name; };
        std::vector<Sec> secs;
        for (int i = 3; i + 1 < argc; ++i)
            if (std::string(argv[i]) == "--section") {
                const std::string v = argv[++i];
                const auto c1 = v.find(':'), c2 = v.find(':', c1 + 1);
                if (c1 != std::string::npos && c2 != std::string::npos) secs.push_back({std::atoll(v.substr(0, c1).c_str()), std::atoll(v.substr(c1 + 1, c2 - c1 - 1).c_str()), v.substr(c2 + 1)});
            }
        Decoded d;
        if (!decodeAny(argv[2], d)) return std::printf("{\"error\":\"not audio\"}\n"), 2;
        // The left channel is the decoded buffer's start (moved, not copied), the right a copy.
        std::vector<float> r(d.channels > 1 ? d.planar.begin() + d.frames : d.planar.begin(), d.channels > 1 ? d.planar.begin() + 2 * d.frames : d.planar.begin() + d.frames);
        std::vector<float> l(std::move(d.planar));
        l.resize(size_t(d.frames));
        std::printf("%s\n", analyzeBuffers(l, r, 0, d.frames, secs, "", "").c_str());
        return 0;
    }
    // togeda-render features <file>: a fingerprint for "find similar" (Leo 2026-11-28, "what algos there to find
    // similar music", "do recs"): timbre (13 MFCCs' mean and spread), harmony (chroma turned so the key's
    // tonic is first, and major or minor), rhythm (tempo, beat strength, onsets a second and where in the
    // spectrum they are), 10 octave bands and dynamics, over up to 2 minutes from its 15% mark.
    if (argc >= 3 && std::string(argv[1]) == "features") {
        Decoded d;
        double seconds = 0;
        if (!decodeFeatureStretch(argv[2], d, seconds)) return std::printf("{\"error\":\"not audio\"}\n"), 2;
        std::printf("%s\n", featuresOf(d, seconds).c_str());
        return 0;
    }
    // togeda-render decode <file> <out.f32>: the file at 48 kHz as planar float32 (for DAWproject export).
    if (argc == 4 && std::string(argv[1]) == "decode") {
        Decoded d;
        if (!decodeAny(argv[2], d)) return std::fprintf(stderr, "can't read %s\n", argv[2]), 2;
        std::FILE* o = std::fopen(argv[3], "wb");
        if (!o) return 2;
        std::fwrite(d.planar.data(), sizeof(float), d.planar.size(), o);
        std::fclose(o);
        std::printf("{\"frames\":%lld,\"channels\":%d}\n", (long long)d.frames, d.channels);
        return 0;
    }
    if ((argc == 3 || (argc == 4 && std::string(argv[3]) == "--bars")) && std::string(argv[1]) == "music") {
        Decoded d;
        if (!decodeAny(argv[2], d)) return std::printf("{\"error\":\"not audio\"}\n"), 2;
        std::printf("%s\n", musicOf(d, argc == 4).c_str());
        return 0;
    }
    // ear <file> --bars s0,s1,…,end: the ear (earOf) on given bars (sample positions at 48 kHz), a project's own bar
    // lines for its bounce, so its listening notes and transitions fall on the project's bars and sections.
    if (argc == 5 && std::string(argv[1]) == "ear" && std::string(argv[3]) == "--bars") {
        Decoded d;
        if (!decodeAny(argv[2], d)) return std::printf("{\"error\":\"not audio\"}\n"), 2;
        const long long frames = d.frames;
        std::vector<float> mono(static_cast<size_t>(frames));
        for (long long i = 0; i < frames; ++i) {
            const float a = d.planar[size_t(i)], b = d.channels > 1 ? d.planar[size_t(frames + i)] : a;
            mono[size_t(i)] = 0.5f * (a + b);
        }
        std::vector<long long> at;
        for (const char* q = argv[4]; *q;) { char* e = nullptr; at.push_back(std::strtoll(q, &e, 10)); q = *e ? e + 1 : e; }
        std::vector<std::array<long long, 2>> spans;
        for (size_t i = 0; i + 1 < at.size(); ++i) if (at[i] < frames && at[i + 1] > at[i]) spans.push_back({at[i], std::min(frames, at[i + 1])});
        // Chroma per bar as music finds it (110 Hz to 2 kHz), frames of 8192 every 2048.
        constexpr size_t N = 8192, H = 2048;
        std::vector<std::array<double, 12>> cs(spans.size());
        std::vector<double> re(N), im(N), w(N);
        for (size_t i = 0; i < N; ++i) w[i] = 0.5 - 0.5 * std::cos(2 * M_PI * double(i) / double(N - 1));
        size_t bi = 0;
        for (long long a = 0; a + (long long)N <= frames && bi < spans.size(); a += H) {
            const long long c = a + (long long)N / 2;
            while (bi < spans.size() && c >= spans[bi][1]) ++bi;
            if (bi >= spans.size() || c < spans[bi][0]) continue;
            for (size_t i = 0; i < N; ++i) re[i] = mono[size_t(a) + i] * w[i], im[i] = 0;
            fft(re, im);
            for (size_t k = 1; k < N / 2; ++k) {
                const double f = double(k) * kRate / double(N);
                if (f < 110 || f > 2000) continue;
                cs[bi][size_t(((int(std::lround(12 * std::log2(f / 440.0) + 69)) % 12) + 12) % 12)] += std::sqrt(re[k] * re[k] + im[k] * im[k]);
            }
        }
        std::printf("%s\n", earOf(mono, d.planar.data(), d.channels > 1 ? d.planar.data() + frames : d.planar.data(), frames, spans, cs).c_str());
        return 0;
    }
    if (argc == 3 && std::string(argv[1]) == "onsets") {
        // A file's hits in 48 kHz frames (daw::media::findHits, as the page's warp worker finds them for cutting,
        // Quantize Audio and warp markers): {"frames","onsets":[…]}.
        Decoded d;
        if (!decodeAny(argv[2], d)) return std::printf("{\"error\":\"not audio\"}\n"), 2;
        std::vector<float> inter(size_t(d.frames) * size_t(d.channels));
        for (int64_t i = 0; i < d.frames; ++i)
            for (int c = 0; c < d.channels; ++c) inter[size_t(i) * size_t(d.channels) + size_t(c)] = d.planar[size_t(c) * size_t(d.frames) + size_t(i)];
        const auto on = daw::media::findHits(inter.data(), size_t(d.frames), uint32_t(d.channels), uint32_t(kRate));
        std::string out = "{\"frames\":" + std::to_string(d.frames) + ",\"onsets\":[";
        for (size_t i = 0; i < on.size(); ++i) out += (i ? "," : "") + std::to_string(on[i]);
        std::printf("%s]}\n", out.c_str());
        return 0;
    }
    if (argc == 3 && std::string(argv[1]) == "beats") {
        // A file's tempo and beats (Auto-Warp's daw::media::findBeats): {"bpm","confidence","beats","downbeat","stretches"}.
        Decoded d;
        if (!decodeAny(argv[2], d)) return std::printf("{\"error\":\"not audio\"}\n"), 2;
        std::vector<float> inter(size_t(d.frames) * size_t(d.channels));
        for (int64_t i = 0; i < d.frames; ++i)
            for (int c = 0; c < d.channels; ++c) inter[size_t(i) * size_t(d.channels) + size_t(c)] = d.planar[size_t(c) * size_t(d.frames) + size_t(i)];
        const auto g = daw::media::findBeats(inter.data(), size_t(d.frames), uint32_t(d.channels), uint32_t(kRate));
        std::printf("{\"bpm\":%.2f,\"confidence\":%.2f,\"beats\":%zu,\"downbeat\":%u,\"seconds\":%.3f,\"stretches\":%s}\n", g.bpm, g.confidence, g.beats.size(),
                    g.downbeat, double(d.frames) / kRate, stretchesJson(g, kRate).c_str());
        return 0;
    }
    if (argc < 5) {
        std::fprintf(stderr, "usage: togeda-render <snapshot.esn1> <sources.tsv> <frames> <out.wav|-> [--from <frame>] [--stem <track>=<out.wav>]... [--heard]\n       togeda-render probe <file>\n");
        return 1;
    }
    // The frame count as a whole number, 0 up to what a WAV's 32-bit sizes hold (36 + 6 bytes a frame for stereo).
    long long frames = 0;
    {
        char* end = nullptr;
        errno = 0;
        const long long v = std::strtoll(argv[3], &end, 10);
        if (argv[3][0] == '\0' || *end != '\0' || errno != 0 || v < 0 || v > (0xFFFFFFFFLL - 64) / 6) {
            std::printf("{\"error\":\"frames must be a whole number from 0 to %lld\"}\n", (0xFFFFFFFFLL - 64) / 6);
            return 2;
        }
        frames = v;
    }
    long long from = 0;
    bool heard = false, analyze = false, order = false;
    // Printed plug-ins (togeda.ts printPlugins, as the page's prints.ts): the flow order, each chain's input,
    // and the prints (t<i>.f32, main.f32: planar left then right, from --prints-at) the export plays.
    int printTrack = -2;
    std::string printOut, printsDir;
    std::vector<int> printMany;  // --print-inputs <i,j,...> <dir>: each track's input to <dir>/in<i>.f32, side by side (speed rec 2)
    std::string printManyDir;
    long long printsAt = 0;
    struct Section {
        long long start, end;
        std::string name;
    };
    std::vector<Section> sections;
    std::vector<std::pair<int, std::string>> stems;
    for (int i = 5; i < argc; ++i) {
        const std::string a = argv[i];
        if (a == "--from" && i + 1 < argc) from = std::max(0LL, std::atoll(argv[++i]));
        else if (a == "--heard") heard = true;
        else if (a == "--analyze") analyze = true;
        else if (a == "--order") order = true;
        else if (a == "--print-input" && i + 2 < argc) printTrack = std::atoi(argv[++i]), printOut = argv[++i];
        else if (a == "--print-inputs" && i + 2 < argc) {
            std::istringstream in(argv[++i]);
            for (std::string n; std::getline(in, n, ',');) printMany.push_back(std::atoi(n.c_str()));
            printManyDir = argv[++i];
        }
        else if (a == "--prints" && i + 1 < argc) printsDir = argv[++i];
        else if (a == "--prints-at" && i + 1 < argc) printsAt = std::atoll(argv[++i]);
        else if (a == "--section" && i + 1 < argc) {
            const std::string v = argv[++i];
            const auto c1 = v.find(':'), c2 = v.find(':', c1 + 1);
            if (c1 != std::string::npos && c2 != std::string::npos)
                sections.push_back({std::atoll(v.substr(0, c1).c_str()), std::atoll(v.substr(c1 + 1, c2 - c1 - 1).c_str()), v.substr(c2 + 1)});
        }
        else if (a == "--stem" && i + 1 < argc) {
            const std::string v = argv[++i];
            const auto eq = v.find('=');
            if (eq != std::string::npos) stems.emplace_back(std::atoi(v.substr(0, eq).c_str()), v.substr(eq + 1));
        }
    }
    const auto tStart = std::chrono::steady_clock::now();
    const auto bytes = readAll(argv[1]);
    daw::Snapshot snap;
    if (!daw::readSnapshot(bytes.data(), bytes.size(), snap)) {
        std::printf("{\"error\":\"not a snapshot\"}\n");
        return 2;
    }
    // The routing order needs no audio (Fable's audit: decoding every file for it cost 0.1-0.5 s a printed bounce).
    if (order) {
        const daw::Snapshot raw = snap;
        const daw::Snapshot view = daw::exportView(raw, -1, daw::StemMode::AsHeard, 1.0f);
        std::string o;
        for (int i : view.order) o += (o.empty() ? "" : ",") + std::to_string(i);
        // Each track's level (daw::printLevels): a level's chains print side by side.
        const std::vector<int> level = daw::printLevels(view);
        std::string lv;
        for (int x : level) lv += (lv.empty() ? "" : ",") + std::to_string(x);
        std::printf("{\"order\":[%s],\"levels\":[%s],\"tracks\":%zu}\n", o.c_str(), lv.c_str(), raw.tracks.size());
        return 0;
    }
    // A line: id, hash, file; a warped clip's render adds "render", mode, transpose, formants and the map's
    // [out, src] pairs, comma separated (crates/snapshot/src/warp.rs RenderSpec, made as NativeEngine::render does).
    struct Src {
        int id;
        std::string hash;
        fs::path path;
        bool render = false;
        std::vector<daw::media::WarpPoint> map;
        daw::media::WarpSettings settings;
    };
    std::vector<Src> list;
    {
        std::ifstream f(argv[2]);
        for (std::string line; std::getline(f, line);) {
            std::vector<std::string> col;
            std::istringstream in(line);
            for (std::string c; std::getline(in, c, '\t');) col.push_back(c);
            if (col.size() < 2) continue;
            Src s{std::stoi(col[0]), col[1], col.size() > 2 ? col[2] : ""};
            if (col.size() >= 8 && col[3] == "render") {
                s.render = true;
                const int mode = std::atoi(col[4].c_str());
                s.settings.mode = mode == 1 ? daw::media::WarpMode::Repitch : mode == 2 ? daw::media::WarpMode::Beats : daw::media::WarpMode::Complex;
                s.settings.transpose = std::clamp(std::atof(col[5].c_str()), -48.0, 48.0);
                s.settings.formants = col[6] == "1";
                std::vector<double> v;
                std::istringstream nums(col[7]);
                for (std::string n; std::getline(nums, n, ',');) v.push_back(std::atof(n.c_str()));
                for (size_t i = 0; i + 1 < v.size(); i += 2) s.map.push_back({v[i], v[i + 1]});
            }
            list.push_back(std::move(s));
        }
    }
    // A chain's input (--print-input/--print-inputs, Commit and Render's prints) plays only the tracks that feed it:
    // only their files are decoded (Leo 2026-11-30, rec 5), not every file of the project.
    std::vector<char> skip(list.size(), 0);
    if (printTrack >= 0 || (!printMany.empty() && std::find(printMany.begin(), printMany.end(), -1) == printMany.end())) {
        const daw::Snapshot routes = daw::exportView(snap, -1, daw::StemMode::AsHeard, 1.0f);
        std::vector<int> targets = printMany;
        if (printTrack >= 0) targets.push_back(printTrack);
        std::set<int> used;
        for (const auto& c : snap.clips) {
            if (c.source < 0) continue;
            for (int m : targets) {
                // A user device's sidechain plays its track's clips into the chain too (TrackPlay::side).
                const int side = m >= 0 && size_t(m) < snap.tracks.size() ? snap.tracks[size_t(m)].side : -1;
                if (c.track == m || c.track == side || routes.feeds(c.track, m)) { used.insert(c.source); break; }
            }
        }
        for (size_t i = 0; i < list.size(); ++i) skip[i] = !used.count(list[i].id);
    }
    // The files on all cores at once.
    std::vector<Decoded> decoded(list.size());
    std::vector<char> ok(list.size(), 0);
    const char* keepDir = std::getenv("TOGEDA_DECODED_DIR");
    if (keepDir && !*keepDir) keepDir = nullptr;
    {
        std::atomic<size_t> next{0};
        const unsigned n = std::max(1u, std::min<unsigned>(std::thread::hardware_concurrency(), unsigned(list.size())));
        std::vector<std::thread> pool;
        for (unsigned w = 0; w < n; ++w)
            pool.emplace_back([&] {
                for (size_t i; (i = next++) < list.size();) {
                    std::error_code ec;
                    if (skip[i] || list[i].path.empty() || !fs::is_regular_file(list[i].path, ec)) continue;
                    // A warp's key adds its map and settings: the cache holds what the engine plays.
                    std::string extra;
                    if (list[i].render) {
                        char num[64];
                        std::snprintf(num, sizeof num, "w%d,%.17g,%d", int(list[i].settings.mode), list[i].settings.transpose, list[i].settings.formants ? 1 : 0);
                        extra = num;
                        for (const auto& pt : list[i].map) { std::snprintf(num, sizeof num, ",%.17g:%.17g", pt.out, pt.src); extra += num; }
                    }
                    const fs::path kept = keepDir ? fs::path(keepDir) / (decodedKey(list[i].path, extra) + ".f32") : fs::path();
                    if (keepDir && keptDecode(kept, decoded[i])) { ok[i] = 1; continue; }
                    ok[i] = decodeAny(list[i].path, decoded[i]);
                    if (ok[i] && list[i].render) ok[i] = warp(decoded[i], list[i].map, list[i].settings);
                    if (ok[i] && keepDir) keepDecode(kept, decoded[i]);
                }
            });
        for (auto& t : pool) t.join();
    }
    std::vector<std::string> missing;
    int maxId = -1;
    for (const auto& s : list) maxId = std::max(maxId, s.id);
    snap.sources.assign(size_t(std::max(0, maxId + 1)), daw::Source{});
    for (size_t i = 0; i < list.size(); ++i) {
        if (skip[i]) continue;  // nothing the inputs play: silent, not missing
        if (!ok[i]) {
            missing.push_back(list[i].hash);
            continue;
        }
        if (list[i].id >= 0) snap.sources[size_t(list[i].id)] = daw::Source{decoded[i].data(), decoded[i].frames, decoded[i].channels};
    }
    const daw::Snapshot raw = snap;  // exportView takes an unprepared snapshot
    snap.prepare();
    const auto tDecoded = std::chrono::steady_clock::now();

    // As an export: from `from` at full level (no declick at the start).
    auto num = [](double v) { return std::isfinite(v) ? std::to_string(std::round(v * 10) / 10) : std::string("null"); };
    std::string miss;
    for (auto& m : missing) miss += (miss.empty() ? "\"" : ",\"") + esc(m) + "\"";
    int failed = 0;
    std::atomic<int> failedAt{0};
    // The prints made so far, whole: an export or a chain's input plays them in place of their chains.
    std::vector<std::vector<float>> printBufs(raw.tracks.size());
    std::vector<float> mainBuf;
    daw::Prints prints;
    bool havePrints = false;
    if (!printsDir.empty()) {
        long long pf = -1;
        const auto load = [&](const fs::path& f, std::vector<float>& into) {
            std::ifstream in(f, std::ios::binary | std::ios::ate);
            if (!in) return false;
            const auto bytes = size_t(in.tellg());
            into.resize(bytes / sizeof(float));
            in.seekg(0);
            in.read(reinterpret_cast<char*>(into.data()), std::streamsize(into.size() * sizeof(float)));
            pf = (long long)(into.size() / 2);
            return true;
        };
        prints.tracks.assign(raw.tracks.size(), nullptr);
        // A chain's input plays only the prints of tracks that feed it (none for a plain track): loading every
        // earlier print for each chain took 59 ms an input, 5 ms this way (speed rec 3, 2026-11-28).
        const bool lazy = printTrack >= 0 || !printMany.empty();
        daw::Snapshot need;
        if (lazy) need = daw::exportView(raw, -1, daw::StemMode::AsHeard, 1.0f);
        const auto needed = [&](size_t t) {
            if (!lazy) return true;
            if (printTrack >= 0 && need.feeds(int(t), printTrack)) return true;
            for (int m : printMany) if (m < 0 || need.feeds(int(t), m)) return true;
            return false;
        };
        for (size_t t = 0; t < raw.tracks.size(); ++t)
            if (needed(t) && load(fs::path(printsDir) / ("t" + std::to_string(t) + ".f32"), printBufs[t])) prints.tracks[t] = printBufs[t].data(), havePrints = true;
        if (load(fs::path(printsDir) / "main.f32", mainBuf)) prints.master = mainBuf.data(), havePrints = true;
        prints.at = printsAt;
        prints.frames = int(std::max(0LL, pf));
    }
    const daw::Prints* pp = havePrints ? &prints : nullptr;
    // One pass as the page's export makes it: exportView, daw::Exporter, daw::encode.
    // The mix and As Heard stems are stereo; a For Mixing stem has its track's channels (a mono track: a mono file).
    const auto render = [&](int track, const std::string& out) -> std::string {
        const auto t0 = std::chrono::steady_clock::now();
        const auto mode = heard ? daw::StemMode::AsHeard : daw::StemMode::ForMixing;
        // A printed track (its plug-ins' output) is stereo, as the page's export where the track's link is set.
        const bool printed = pp && track >= 0 && size_t(track) < pp->tracks.size() && pp->tracks[size_t(track)];
        const int channels = track < 0 || heard || printed ? 2 : daw::trackChannels(raw, track);
        daw::Exporter ex(daw::exportView(raw, track, mode, raw.master), channels, from + frames, from, track < 0);
        const int ch = ex.channels();
        // Past a WAV's 4 GB the header is RF64 (deeper recs 11), so no length is refused.
        std::vector<uint8_t> wav(size_t(daw::kWavHeaderMax) + size_t(frames) * size_t(ch) * 3 + 1);
        size_t at = size_t(daw::wavHeader(wav.data(), ch, kRate, daw::SampleFormat::Int24, frames));
        daw::LoudnessMeter meter(kRate);
        daw::EncodeStats stats;
        std::vector<float> l(8192), r(8192);
        if (ch == 2) {
            // The loudness meter on its own thread, fed the same blocks in the same order (speed rec 4).
            struct Blk { std::vector<float> l, r; int n = 0; };
            std::mutex mu;
            std::condition_variable cv;
            std::deque<Blk> q, spare;
            bool done = false;
            std::thread mt([&] {
                for (;;) {
                    Blk b;
                    {
                        std::unique_lock<std::mutex> lock(mu);
                        cv.wait(lock, [&] { return done || !q.empty(); });
                        if (q.empty()) return;
                        b = std::move(q.front());
                        q.pop_front();
                    }
                    meter.add(b.l.data(), b.r.data(), b.n);
                    {
                        std::lock_guard<std::mutex> lock(mu);
                        spare.push_back(std::move(b));
                    }
                    cv.notify_all();
                }
            });
            for (int n; (n = ex.render(l.data(), r.data(), 8192, pp)) > 0;) {
                Blk b;
                {
                    std::unique_lock<std::mutex> lock(mu);
                    cv.wait(lock, [&] { return q.size() < 32; });
                    if (!spare.empty()) b = std::move(spare.front()), spare.pop_front();
                }
                b.l.assign(l.begin(), l.begin() + n), b.r.assign(r.begin(), r.begin() + n), b.n = n;
                {
                    std::lock_guard<std::mutex> lock(mu);
                    q.push_back(std::move(b));
                }
                cv.notify_all();
                at += daw::encode(l.data(), r.data(), ch, n, daw::SampleFormat::Int24, 1.0f, wav.data() + at, stats);
            }
            {
                std::lock_guard<std::mutex> lock(mu);
                done = true;
            }
            cv.notify_all();
            mt.join();
        } else
        for (int n; (n = ex.render(l.data(), r.data(), 8192, pp)) > 0;) {
            if (ch == 2) meter.add(l.data(), r.data(), n);
            at += daw::encode(l.data(), r.data(), ch, n, daw::SampleFormat::Int24, 1.0f, wav.data() + at, stats);
        }
        wav.resize(at);
        const auto t1 = std::chrono::steady_clock::now();
        std::ofstream f(out, std::ios::binary);
        f.write(reinterpret_cast<const char*>(wav.data()), std::streamsize(wav.size()));
        f.close();  // a full disk shows when the last buffer is written, here
        if (!f) {
            ++failedAt;
            return "{\"track\":" + std::to_string(track) + ",\"error\":\"can't write " + esc(out) + "\"}";
        }
        if (std::getenv("TOGEDA_RENDER_TIMES")) {
            const auto ms = [](auto a, auto b) { return std::chrono::duration<double, std::milli>(b - a).count(); };
            std::fprintf(stderr, "%s: render %.0f ms, write %.0f ms\n", track < 0 ? "mix" : ("stem " + std::to_string(track)).c_str(), ms(t0, t1),
                         ms(t1, std::chrono::steady_clock::now()));
        }
        const double peakDb = stats.peak > 0 ? 20 * std::log10(double(stats.peak)) : -INFINITY;
        char line[512];
        std::snprintf(line, sizeof line, "\",\"channels\":%d,\"from\":%lld,\"frames\":%lld,\"seconds\":%.3f,\"lufs\":%s,\"truePeak\":%s,\"samplePeak\":%s,\"missing\":[",
                      ch, from, frames, double(frames) / kRate, ch == 2 ? num(meter.integrated()).c_str() : "null",
                      ch == 2 ? num(meter.truePeakDb()).c_str() : "null", num(peakDb).c_str());
        return "{\"track\":" + std::to_string(track) + ",\"file\":\"" + esc(out) + line + miss + "]}";
    };
    if (std::getenv("TOGEDA_RENDER_TIMES"))
        std::fprintf(stderr, "decode %.0f ms\n", std::chrono::duration<double, std::milli>(tDecoded - tStart).count());
    if (!printMany.empty()) {
        const daw::Snapshot view = daw::exportView(raw, -1, daw::StemMode::AsHeard, 1.0f);
        std::atomic<size_t> next{0};
        std::atomic<int> bad{0};
        const unsigned n = std::max(1u, std::min<unsigned>(std::thread::hardware_concurrency(), unsigned(printMany.size())));
        std::vector<std::thread> pool;
        for (unsigned w = 0; w < n; ++w)
            pool.emplace_back([&] {
                daw::RouteBuffers rb;
                std::vector<float> l(static_cast<size_t>(frames)), r(static_cast<size_t>(frames));
                for (size_t i; (i = next++) < printMany.size();) {
                    const int track = printMany[i];
                    for (long long at = 0; at < frames; at += 4096) {
                        const int m = int(std::min<long long>(4096, frames - at));
                        daw::printInput(view, track, from + at, l.data() + at, r.data() + at, m, pp, rb);
                    }
                    std::ofstream f(fs::path(printManyDir) / ("in" + std::to_string(track) + ".f32"), std::ios::binary);
                    f.write(reinterpret_cast<const char*>(l.data()), std::streamsize(l.size() * sizeof(float)));
                    f.write(reinterpret_cast<const char*>(r.data()), std::streamsize(r.size() * sizeof(float)));
                    // A user device's sidechain (TrackPlay::side): its left and right after the track's own, in the same file.
                    if (track >= 0 && size_t(track) < view.tracks.size() && view.tracks[size_t(track)].side >= 0) {
                        for (long long at = 0; at < frames; at += 4096) {
                            const int m = int(std::min<long long>(4096, frames - at));
                            daw::printSide(view, track, from + at, l.data() + at, r.data() + at, m);
                        }
                        f.write(reinterpret_cast<const char*>(l.data()), std::streamsize(l.size() * sizeof(float)));
                        f.write(reinterpret_cast<const char*>(r.data()), std::streamsize(r.size() * sizeof(float)));
                    }
                    if (!f) ++bad;
                    // An instrument's notes (Leo 2026-11-28): note on/off for its chain, frames from the print's start.
                    std::vector<daw::NoteEvent> evs, part(4096);
                    for (long long at = 0; at < frames; at += 4096) {
                        const int m = int(std::min<long long>(4096, frames - at));
                        const int k = daw::noteEvents(view, track, from + at, m, part.data(), int(part.size()), at == 0);
                        for (int e = 0; e < k; ++e) { part[size_t(e)].frame += int32_t(at); evs.push_back(part[size_t(e)]); }
                    }
                    if (!evs.empty()) {
                        std::ofstream ef(fs::path(printManyDir) / ("ev" + std::to_string(track) + ".bin"), std::ios::binary);
                        ef.write(reinterpret_cast<const char*>(evs.data()), std::streamsize(evs.size() * sizeof(daw::NoteEvent)));
                        if (!ef) ++bad;
                    }
                }
            });
        for (auto& t : pool) t.join();
        std::printf("{\"inputs\":%zu,\"frames\":%lld}\n", printMany.size(), frames);
        return bad ? 1 : 0;
    }
    if (printTrack >= -1) {
        // What a chain gets (daw::printInput, the page's daw_export_input), from `from` for `frames`, planar into a file.
        const daw::Snapshot view = daw::exportView(raw, -1, daw::StemMode::AsHeard, 1.0f);
        daw::RouteBuffers rb;
        std::vector<float> l(static_cast<size_t>(frames)), r(static_cast<size_t>(frames));
        for (long long at = 0; at < frames; at += 4096) {
            const int n = int(std::min<long long>(4096, frames - at));
            daw::printInput(view, printTrack, from + at, l.data() + at, r.data() + at, n, pp, rb);
        }
        std::ofstream f(printOut, std::ios::binary);
        f.write(reinterpret_cast<const char*>(l.data()), std::streamsize(l.size() * sizeof(float)));
        f.write(reinterpret_cast<const char*>(r.data()), std::streamsize(r.size() * sizeof(float)));
        f.close();
        std::printf("{\"track\":%d,\"frames\":%lld}\n", printTrack, frames);
        return f ? 0 : 1;
    }
    if (analyze) {
        std::printf("%s\n", analyzeMix(raw, from, frames, sections, miss).c_str());
        return 0;
    }
    if (std::string(argv[4]) != "-") std::printf("%s\n", render(-1, argv[4]).c_str());
    // Stems side by side, a few at once (each holds its whole file in memory).
    std::vector<std::string> lines(stems.size());
    {
        std::atomic<size_t> next{0};
        const unsigned n = std::max(1u, std::min<unsigned>({std::thread::hardware_concurrency(), 8u, unsigned(stems.size())}));
        std::vector<std::thread> pool;
        for (unsigned w = 0; w < n && !stems.empty(); ++w)
            pool.emplace_back([&] {
                for (size_t i; (i = next++) < stems.size();) {
                    const auto& [track, out] = stems[i];
                    if (track < 0 || track >= int(raw.tracks.size())) {
                        ++failedAt;
                        lines[i] = "{\"track\":" + std::to_string(track) + ",\"error\":\"no such track\"}";
                        continue;
                    }
                    lines[i] = render(track, out);
                }
            });
        for (auto& t : pool) t.join();
    }
    for (const auto& l : lines) std::printf("%s\n", l.c_str());
    failed += failedAt.load();
    return failed ? 1 : 0;
}
