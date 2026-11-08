// The native engine (Togeda for Mac, Leo 2026-11-08 "do 6", phase 1): the
// same C++ engine the page runs as Wasm (engine/, daw::Player), here in the
// app's own process, playing through the Mac's audio output (NativeOut.h).
// Only the Togeda window drives it, behind the Audio menu's Playback Engine
// switch (Native); the page keeps the song and sends what the Wasm engine gets: the
// ESN1 snapshot (engine/include/daw/snapshot_io.h) with a table of which
// engine source id is which file (by SHA-256), and transport commands.
//
// Audio comes from the song's folder (SongFolders.h, Audio Files) and is
// decoded here (engine media code, dr_libs/libFLAC), resampled to 48 kHz,
// whole in memory as the Wasm engine's MVP does. A file that isn't in the
// folder yet plays silent and is listed in `missing` once.
//
// Phase 1 limits: plug-in tracks play dry (their chains still run for the
// page in the browser path only), warped clips play unwarped, no Session View
// clips, no recording, no picture sound, no live loudness.
#pragma once

#include <atomic>
#include <condition_variable>
#include <cstdint>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "Util.h"
#include "daw/player.h"

namespace bridge {

class NativeEngine {
public:
    static constexpr int kRate = 48000;
    // Where a file is, by its SHA-256 (empty: not here). Main thread (setSong, play).
    using Locate = std::function<fs::path(const std::string& hash)>;

    explicit NativeEngine(Locate locate);
    ~NativeEngine();

    // Main thread. A new song state: snapshot bytes and [engine source id, hash] pairs.
    // False when the bytes aren't a snapshot.
    bool setSong(const std::vector<uint8_t>& snapshot, const std::vector<std::pair<int, std::string>>& sources);
    void play(int64_t from);
    void stop();
    void setLoop(bool on, int64_t start, int64_t end);
    // A fader (what 0), pan (1) or send to return r (2 + r) dragged on track i (-1 Main).
    void live(int i, int what, float v);

    struct State {
        bool playing = false;
        int64_t position = 0;
        std::vector<float> peaks;  // per track since the last take, then Main last
        std::vector<std::string> missing;  // files not in the song's folder (new since the last take)
    };
    State take();

    // Audio thread: `frames` of stereo at kRate into l and r (overwritten).
    void render(float* l, float* r, int frames);

private:
    struct Decoded {
        std::vector<float> planar;
        int64_t frames = 0;
        int channels = 0;
    };
    void loader();
    void publish();  // a snapshot with the sources decoded so far (main or loader thread, under mutex_)
    std::shared_ptr<Decoded> decode(const fs::path& file, std::string& error);
    void freeRetired();

    Locate locate_;
    std::mutex mutex_;
    std::condition_variable wake_;
    bool quit_ = false;
    std::thread loaderThread_;
    std::vector<uint8_t> bytes_;                              // the last snapshot from the page
    std::vector<std::pair<int, std::string>> sourceIds_;      // its source table
    std::map<std::string, std::shared_ptr<Decoded>> files_;   // by hash
    std::map<std::string, fs::path> paths_;                   // by hash, as Locate said (empty: not there)
    std::set<std::string> failed_;                            // not in the folder or not decodable
    std::vector<std::string> newlyMissing_;

    // Snapshot hand-over, as the Wasm shell's: the audio thread takes the
    // pending one at a block start; the old one waits in retired until the
    // main thread frees it with the files it held.
    struct Song {
        daw::Snapshot snapshot;
        std::vector<std::shared_ptr<Decoded>> keep;
    };
    std::atomic<Song*> pending_{nullptr};
    Song* current_ = nullptr;  // audio thread
    static constexpr int kRetired = 16;
    std::atomic<Song*> retired_[kRetired] = {};
    std::atomic<uint32_t> retireW_{0};
    uint32_t retireR_ = 0;

    daw::Player player_;
    daw::Transport transport_;
    daw::LiveControls liveControls_;
    std::atomic<uint64_t> seq_{0};
    std::atomic<int> playCmd_{0};  // 1 play, 2 stop
    std::atomic<int64_t> playFrom_{0};
    std::atomic<int> loopOn_{0};
    std::atomic<int64_t> loopStart_{0}, loopEnd_{0};
    std::atomic<int> playing_{0};
    std::atomic<int64_t> position_{0};
    std::atomic<float> peaks_[daw::kMaxTracks + 1] = {};
    std::atomic<int> tracks_{0};
    // A block of 128 rendered ahead when the output asks for frames that aren't a multiple of it.
    float leftL_[daw::Player::kMaxBlock] = {}, leftR_[daw::Player::kMaxBlock] = {};
    int leftN_ = 0, leftAt_ = 0;
};

}  // namespace bridge
