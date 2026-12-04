// Golden renders, EB-X10 (Leo 2026-12-04, rec 4 of the open-source DAW testing survey; Hydrogen keeps reference FLACs of its
// exports, Surge golden oscillator output, pluginval record-or-compare renders). render_accuracy_test checks that an
// export is the playback and the same bytes twice in one run; this checks that today's render is the one kept in the
// repo, so a render that changed since (a fade's curve, the pan law, a send, the notes' tone) is caught.
//
// Each song is built here from made-up tonal sources (no files), rendered through the export path and compared with
// tests/engine/golden/<name>.flac (24-bit) within 2 steps of 24 bits (2.4e-7): libm's sin/cos may differ by a last
// bit between a Mac and Linux, anything audible is far over it. A missing reference fails.
//
//   golden_render_test <golden folder>
//   TOGEDA_GOLDEN_RECORD=1 golden_render_test <golden folder>   writes the references again (a change meant to
//                                                                change the sound, said so in its pull request)
#include "daw/export.h"
#include "daw/media.h"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <string>
#include <vector>

namespace {

int failures = 0;
void check(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) ++failures;
}

constexpr double kPi = 3.14159265358979323846;
constexpr int kRate = 48000;
constexpr int kLen = kRate;  // every source and song about a second

struct Song {
    std::vector<std::vector<float>> audio;  // planar sources
    daw::Snapshot s;
};

// A source of `channels` channels: a sine at `hz` (the right a fifth up), its level swelling, or a chirp.
std::vector<float> tone(double hz, int channels, bool chirp) {
    std::vector<float> a(std::size_t(channels) * kLen);
    for (int i = 0; i < kLen; ++i) {
        const double t = double(i) / kRate;
        const double f = chirp ? hz * (1.0 + 3.0 * t) : hz;
        const double env = 0.35 + 0.15 * std::sin(2 * kPi * 1.5 * t);
        a[std::size_t(i)] = float(env * std::sin(2 * kPi * f * t));
        if (channels == 2) a[std::size_t(kLen + i)] = float(env * std::sin(2 * kPi * f * 1.5 * t));
    }
    return a;
}

// Six tracks and two returns: every fade shape, a crossfade, a clip gain line, volume and pan lanes, sends before
// and after the fader, a track playing into another, a muted track, a mono source, Main at 0.8.
void buildMix(Song& g) {
    g.audio.push_back(tone(220, 2, false));
    g.audio.push_back(tone(330, 2, true));
    g.audio.push_back(tone(523.25, 1, false));
    daw::Snapshot& s = g.s;
    for (std::size_t i = 0; i < g.audio.size(); ++i)
        s.sources.push_back({g.audio[i].data(), kLen, int(g.audio[i].size() / kLen)});
    s.tracks.resize(8);
    for (int t = 0; t < 6; ++t) {
        daw::TrackPlay& p = s.tracks[std::size_t(t)];
        p.gain = 0.3f + 0.1f * float(t % 4);
        p.pan = float(t % 5 - 2) * 0.35f;
        p.send[0] = t % 2 ? 0.3f : 0.0f;
        p.send[1] = t % 3 ? 0.2f : 0.0f;
        p.sendPre[1] = t % 4 == 0;
        for (int k = 0; k < 3; ++k) {
            daw::ClipPlay c;
            c.track = t;
            c.start = 600 + k * 14000 + t * 170;
            c.length = 15000;  // overlaps the next one: a crossfade
            c.source = (t + k) % 3;
            c.offset = k * 900;
            c.gain = 0.6f + 0.1f * float(k);
            c.fadeIn = 400 + 60 * k;
            c.fadeOut = 700;
            c.order = k;
            c.outShape = k == 1 ? daw::FadeShape::EqualPower : daw::FadeShape::Linear;
            c.inCurve = k == 2 ? 0.4f : 0.0f;
            c.xfadeOut = k == 0;
            c.xfadeIn = k == 1;
            if (k == 1) {
                daw::GainEnv e;
                e.at = {c.start, c.start + 6000, c.start + c.length};
                e.db = {0.0f, -6.0f, 3.0f};
                c.env = int(s.envs.size());
                s.envs.push_back(e);
            }
            s.clips.push_back(c);
        }
    }
    daw::AutoLane vol, pan;
    vol.at = {0, 12000, 30000, 46000}, vol.v = {0.5f, 0.8f, 0.4f, 0.7f};
    pan.at = {0, 24000, 46000}, pan.v = {-1.0f, 1.0f, 0.0f};
    s.lanes = {vol, pan};
    s.tracks[0].volLane = 0, s.tracks[0].panLane = 1;
    s.tracks[3].out = 2;     // plays into track 2
    s.tracks[5].mute = true;
    s.tracks[6].ret = 0, s.tracks[6].gain = 0.6f, s.tracks[6].pan = 0.3f;
    s.tracks[7].ret = 1, s.tracks[7].gain = 0.5f;
    s.master = 0.8f;
}

// The test tone's notes on one track (an instrument with no plug-in): a chord, a run, overlaps, velocities.
void buildNotes(Song& g) {
    daw::Snapshot& s = g.s;
    s.tracks.resize(1);
    s.tracks[0].gain = 0.7f;
    const int pitches[] = {48, 55, 60, 64, 67, 72, 76, 79};
    for (int i = 0; i < 8; ++i) {
        daw::NotePlay n;
        n.track = 0;
        n.pitch = uint8_t(pitches[i]);
        n.velocity = uint8_t(40 + 10 * i);
        n.start = i < 3 ? 0 : 6000 * (i - 2);
        n.length = i < 3 ? 30000 : 9000;
        n.inc = 440.0 * std::pow(2.0, (pitches[i] - 69) / 12.0) / kRate;
        n.gain = 0.15f * float(n.velocity) / 127.0f;
        s.notes.push_back(n);
    }
}

std::vector<float> render(const daw::Snapshot& s, int track, daw::StemMode mode, int& channels) {
    channels = track < 0 || mode == daw::StemMode::AsHeard ? 2 : daw::trackChannels(s, track);
    daw::Snapshot view = daw::exportView(s, track, mode, s.master);
    daw::Exporter e(std::move(view), channels, daw::exportLength(s));
    std::vector<float> out, l(1024), r(1024);
    while (int n = e.render(l.data(), r.data(), 1024))
        for (int i = 0; i < n; ++i) {
            out.push_back(l[std::size_t(i)]);
            if (channels == 2) out.push_back(r[std::size_t(i)]);
        }
    return out;
}

std::vector<uint8_t> readFile(const std::string& path) {
    std::ifstream f(path, std::ios::binary);
    return std::vector<uint8_t>((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
}

void golden(const std::string& dir, const std::string& name, const std::vector<float>& got, int channels, bool record) {
    const std::string path = dir + "/" + name + ".flac";
    double peak = 0;
    for (float x : got) peak = std::max(peak, double(std::fabs(x)));
    check(peak > 0.01 && peak < 1.0, name + ": the render sounds and stays under full scale (peak " + std::to_string(peak) + ")");
    if (record) {
        daw::media::FlacEncoder enc(kRate, uint32_t(channels));
        std::string err;
        const bool added = enc.add(got.data(), got.size() / std::size_t(channels));
        const std::vector<uint8_t> flac = enc.finish(err);
        std::ofstream out(path, std::ios::binary);
        out.write(reinterpret_cast<const char*>(flac.data()), std::streamsize(flac.size()));
        out.close();
        check(added && !flac.empty() && bool(out), name + ": reference written to " + path + " " + err);
        return;
    }
    const std::vector<uint8_t> bytes = readFile(path);
    if (bytes.empty()) {
        check(false, name + ": no reference at " + path + " (TOGEDA_GOLDEN_RECORD=1 writes it)");
        return;
    }
    daw::media::MemoryReader reader(bytes.data(), bytes.size());
    std::string err;
    auto dec = daw::media::Decoder::open(reader, err);
    if (!dec) {
        check(false, name + ": the reference won't open: " + err);
        return;
    }
    std::vector<float> want(std::size_t(dec->info().frames) * dec->info().channels);
    const size_t read = dec->read(want.data(), dec->info().frames);
    check(int(dec->info().channels) == channels && read * std::size_t(channels) == got.size(),
          name + ": the same length and channels as the reference (" + std::to_string(got.size() / std::size_t(channels)) +
              " frames, the reference " + std::to_string(read) + ")");
    if (int(dec->info().channels) != channels || read * std::size_t(channels) != got.size()) return;
    // Both through 24 bits, as the reference was written.
    int64_t worst = 0, first = -1;
    for (std::size_t i = 0; i < got.size(); ++i) {
        const int64_t d = std::llabs(int64_t(daw::media::toPcm24(got[i])) - int64_t(daw::media::toPcm24(want[i])));
        if (d > 2 && first < 0) first = int64_t(i) / channels;
        worst = std::max(worst, d);
    }
    char line[200];
    if (first < 0) std::snprintf(line, sizeof line, "EB-X10 %s: the render is the reference (worst %lld steps of 24 bits)", name.c_str(), (long long)worst);
    else
        std::snprintf(line, sizeof line, "EB-X10 %s: the render is the reference: it differs from frame %lld (%.3f s), worst %.1f dBFS",
                      name.c_str(), (long long)first, double(first) / kRate, 20 * std::log10(double(worst) / 8388608.0));
    check(first < 0, line);
}

}  // namespace

int main(int argc, char** argv) {
    if (argc < 2) {
        std::fprintf(stderr, "usage: golden_render_test <golden folder>\n");
        return 2;
    }
    const std::string dir = argv[1];
    const char* rec = std::getenv("TOGEDA_GOLDEN_RECORD");
    const bool record = rec && *rec && std::string(rec) != "0";

    Song mix;
    buildMix(mix);
    int ch = 0;
    std::vector<float> out = render(mix.s, -1, daw::StemMode::AsHeard, ch);
    golden(dir, "mix", out, ch, record);
    out = render(mix.s, 2, daw::StemMode::AsHeard, ch);  // track 2 with track 3 playing into it, after its fader
    golden(dir, "stem-as-heard", out, ch, record);
    out = render(mix.s, 0, daw::StemMode::ForMixing, ch);  // before the fader and the lanes
    golden(dir, "stem-for-mixing", out, ch, record);
    out = render(mix.s, 6, daw::StemMode::AsHeard, ch);  // a return: what the sends put into it
    golden(dir, "stem-return", out, ch, record);

    Song notes;
    buildNotes(notes);
    out = render(notes.s, -1, daw::StemMode::AsHeard, ch);
    golden(dir, "notes", out, ch, record);

    std::printf("%s\n", failures ? "FAIL golden_render_test" : "golden_render_test: all passed");
    return failures ? 1 : 0;
}
