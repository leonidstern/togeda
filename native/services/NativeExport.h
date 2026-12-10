// Exports rendered in the app (Leo 2026-11-30, "do 1 and 3 do more native"):
// the Togeda window's Export (a mix, stems, a video's sound) made here
// instead of in the page's Wasm engine. The page still decides everything
// (what to render, the plug-in chains and their settings, file names, the
// BWF stamp) and loads the print chains as before (render: chains in its
// session); the app then does the audio work in its own process:
//
//   1. decodes the project's files from its folder (Decode.h, as togeda-render),
//   2. prints every plug-in chain, a routing level at a time, chains of a level
//      side by side, through the chains themselves (Chain::push / setTap): the
//      page's prints.ts printChains, without a block crossing the connection,
//   3. renders the passes (the mix, each stem) side by side with the engine's
//      own export code (daw::exportView, daw::Exporter, daw::encode), and
//   4. writes the WAV files straight into the project's Bounced Files.
//
// Outboard gear prints in real time with a retry (bridge/client.ts render): a
// job with gear in it stays on the page's path.
//
// Prints are kept on disk (Leo 2026-11-30, rec 12): in the project folder's
// Print Cache, by the chain's key (the page's printKey of its plug-ins, their
// settings and versions) and what went into it (time, length, tempo, the
// input's samples and notes), so an unchanged chain prints once for Export,
// Commit, Consolidate, Render with Plug-in and Measure Loudness, across
// windows and restarts. Newest 2 GB a project.
#pragma once

#include <atomic>
#include <cmath>
#include <cstdint>
#include <ctime>
#include <functional>
#include <map>
#include <memory>
#include <string>
#include <vector>

#include "Chain.h"
#include "Util.h"
#include "daw/media.h"

namespace bridge {

struct ExportJob {
    // The export snapshot (ESN1, the page's Engine.prepareExport), unprepared: faders without Main.
    std::vector<uint8_t> snapshot;
    struct Source {
        int id = -1;
        fs::path file;  // empty: not in the folder (plays silent, listed as missing)
        std::string hash;
        bool warp = false;  // a warped clip's render made from the file
        std::vector<daw::media::WarpPoint> map;
        daw::media::WarpSettings settings;
    };
    std::vector<Source> sources;
    int64_t start = 0, end = 0;  // timeline frames at the engine rate, end > start (Bridge scales the 48 kHz body)
    // Frames printed past the end so printed plug-ins ring out (0: none); untilSilent cuts the files where
    // every print has fallen silent (ringout.ts), else they run the whole tail.
    int64_t tail = 0;
    bool untilSilent = false;
    // The chains to print, by engine track index (-1: Main's), loaded and ready.
    struct Print {
        int index = 0;
        std::shared_ptr<Chain> chain;
        std::string key;  // the chain's print key (empty: not kept)
    };
    fs::path cache;  // the shared print cache, printCacheDir() (empty: prints aren't kept)
    std::vector<Print> prints;
    double bpm = 120;
    int sigNum = 4, sigDen = 4;
    // One file each.
    struct Pass {
        std::string key;   // "mix" or the track's id
        std::string name;  // the file's name, in dir
        int track = -1;    // engine track index, -1: the mix
        int channels = 2;
        bool measure = false;  // loudness (the mix)
        float gain = 1;        // Turn Down
        std::string description;  // the BWF description
    };
    std::vector<Pass> passes;
    bool heard = false;      // stems As Heard (else For Mixing)
    float masterGain = 1;
    int format = 0;          // 0 24-bit, 1 32-bit float, 2 16-bit (dithered)
    int rate = 48000;        // the files' rate: 44100, 48000, 88200 or 96000
    int engineRate = 48000;  // the rate the snapshot's frames and the chains run at (the engine's, Audio menu)
    bool bext = true;        // a BWF time stamp (not in a video's sound)
    double stampAt = 0;      // seconds since midnight at the first sample
    // The tempo in each file (deeper recs 12): an acid chunk at acidBpm (0: none, the tempo changes in the range) with
    // the file's beats and acidNum/acidDen, and tempoNote as an iXML NOTE (empty: none).
    double acidBpm = 0;
    int acidNum = 4, acidDen = 4;
    std::string tempoNote;
    fs::path dir;            // where the files go (made if needed); empty: measured only, no files (Measure Loudness)
};

struct ExportOut {
    std::string error;  // empty: done; "cancelled" when it was stopped
    int64_t tail = 0;   // frames of tail the files have
    int64_t frames = 0; // frames in each file (at its rate)
    struct File {
        std::string key, name;
        fs::path path;
        int channels = 0;
        double peakDb = -INFINITY;
        int64_t overs = 0;
        uint64_t size = 0;
    };
    std::vector<File> files;
    double lufs = -INFINITY, truePeak = -INFINITY, lra = 0, samplePeak = -INFINITY;
    std::vector<std::string> missing;  // files not in the folder (sha256)
};

// Runs the export on the calling thread (a worker: it takes seconds to minutes). progress(0..1) now and
// then, from that thread; cancel (any thread) stops it soon after with error "cancelled".
ExportOut runExport(const ExportJob& job, const std::function<void(double)>& progress, const std::atomic<bool>& cancel);

// Render with Plug-in made in the app (Leo 2026-11-30, rec 4): a stretch of one file of the project's folder
// (or one of its channels) through a plug-in chain loaded for it, as web/src/arrange/process.ts (deleted with the web editor) run(): the
// same length, or with `tail` longer by where the plug-in falls silent (at most 10 s, faded off at the end);
// a mono input comes out mono (the chain's two sides averaged). A 32-bit float WAV with a BWF stamp.
struct ProcessJob {
    fs::path file;
    int ch = -1;  // a channel of the file, -1: its first two
    int64_t from = 0, to = 0;  // the file's frames at 48 kHz (the editor's), scaled to the engine's rate here
    int engineRate = 48000;    // the chain's rate: the file is decoded, rendered and written at it
    bool tail = false;
    std::shared_ptr<Chain> chain;
    double bpm = 120;
    int sigNum = 4, sigDen = 4;
    std::string description;
    double stampAt = 0;
    fs::path out;
    std::string key;  // the chain's print key (empty: not kept)
    fs::path cache;   // the shared print cache, printCacheDir()
};
struct ProcessOut {
    std::string error;  // empty: done; "cancelled" when it was stopped
    int channels = 0;
    int64_t frames = 0;  // the result's length in 48 kHz frames (the editor's), whatever rate the file is at
    uint64_t size = 0;
};
ProcessOut runProcess(const ProcessJob& job, const std::function<void(double)>& progress, const std::atomic<bool>& cancel);

// Before an export, Commit Track or Render with Plug-in starts (Leo 2026-12-02, recs 14): what would make it fail,
// as one phrase ("" when nothing): a print's plug-in stopped working or not loaded, a folder that takes no files, or
// less room on its disk than the files are estimated to take. runExport and runProcess check it first too.
// DAW_EXPORT_TEST_FREE (bytes) stands in for the disk's free space in tests.
std::string exportPreflight(const ExportJob& job);
std::string processPreflight(const ProcessJob& job);
// The bytes an export's files are estimated to take (headers and a margin in).
uint64_t exportBytes(const ExportJob& job);
// "340 MB", "1.2 GB".
std::string sizeWords(uint64_t bytes);

// The newest 4 GB of the print cache kept, the rest removed (after a print is kept there).
void trimPrintCache(const fs::path& dir);
// The print cache every project shares, outside any project folder (lean folders rec 1, Leo 2026-12-03): $TOGEDA_CACHE,
// else ~/Library/Caches/Togeda on a Mac ($XDG_CACHE_HOME/togeda, else ~/.cache/togeda, elsewhere), then Prints.
// The same folder as crates/project cache.rs `prints()`, so `togeda` and the app share it.
fs::path printCacheDir();

// Below this a print is silent (-80 dBFS): where an export's Tail Until Silent ends.
constexpr float kSilent = 1e-4f;
// Frames after `end` (timeline frames) until every print has fallen silent in either channel, at most the tail
// printed. Prints are planar (left then right), `frames` long from timeline frame `at`.
int64_t ringOut(const std::map<int, std::vector<float>>& prints, int64_t at, int64_t frames, int64_t end);

// A WAV's BWF chunk (bext, version 1: description, originator Togeda, the date and time now, the time
// reference and a coding history line), the time reference in samples since midnight
// (high word past 2^32) and a description cut at a whole character. `now` stands in for the clock in tests.
std::vector<uint8_t> bextChunk(const std::string& description, double at, int rate, int channels, int bits, bool isFloat,
                               std::time_t now = 0);

}  // namespace bridge
