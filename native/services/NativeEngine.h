// The native engine (Togeda for Mac, Leo 2026-11-08 "do 6", phase 1): the
// same C++ engine the page runs as Wasm (native/rt, daw::Player), here in the
// app's own process, playing through the Mac's audio output (NativeOut.h).
// Only the Togeda window drives it, behind the Audio menu's Playback Engine
// switch (Native); the page keeps the song and sends what the Wasm engine gets: the
// ESN1 snapshot (native/include/daw/snapshot_io.h) with a table of which
// engine source id is which file (by SHA-256), and transport commands.
//
// Audio comes from the song's folder (SongFolders.h, Audio Files) and is
// decoded here (engine media code, dr_libs/libFLAC), resampled to 48 kHz,
// whole in memory as the Wasm engine's MVP does. A file that isn't in the
// folder yet plays silent and is listed in `missing` once.
//
// Plug-in tracks (phase 2): the tracks', returns' and Main's chains are
// Togeda Bridge's own (Chain.h), the same ones the page's window runs, so
// plug-in windows and parameter moves stay as they are. The engine's plug-in
// streams (daw::BridgeStreams, native/include/daw/bridge.h) run here as in
// the page's Wasm shell; a link thread does the page's bridge worker's job,
// moving send blocks into each chain and its processed blocks (Chain::setTap)
// back into the return rings, so the chain's latency is lined up exactly as
// in the browser path.
#pragma once

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <climits>
#include <cstdint>
#include <cstdio>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "daw/metronome.h"
#include "daw/rt.h"
#include "Chain.h"
#include "Hardware.h"
#include "TakeFile.h"
#include "Util.h"
#include "daw/bridge.h"
#include "daw/export.h"
#include "daw/media.h"
#include "daw/player.h"
#include "daw/stream.h"

namespace bridge {

class NativeEngine {
public:
    // The rates a project can play at (Leo 2026-12-02, "project rate (Pro Tools)"): 44.1, 48, 88.2 or 96 kHz,
    // picked at New Project. The engine runs at its project's rate (one engine per nativeOn); 48 kHz by default.
    static constexpr int kDefaultRate = 48000;
    static bool validRate(double r) { return r == 44100 || r == 48000 || r == 88200 || r == 96000; }
    // Where a file is, by its SHA-256 (empty: not here). Main thread (setSong, play).
    using Locate = std::function<fs::path(const std::string& hash)>;

    // cacheDir: where long files' decoded copies go to play from disk ("" keeps every file in memory).
    explicit NativeEngine(Locate locate, fs::path cacheDir = {}, int rate = kDefaultRate);
    int rate() const { return rate_; }
    ~NativeEngine();

    // A warped clip's render (crates/snapshot/src/warp.rs RenderSpec): made here from
    // the song's file with the same code the page's stretch worker runs
    // (daw::media::renderClip), so it's the same audio.
    struct Render {
        std::string blob;  // the file's SHA-256
        std::vector<daw::media::WarpPoint> map;
        daw::media::WarpSettings settings;
    };
    // Main thread. A new song state: snapshot bytes, [engine source id, SHA-256 or
    // render key] pairs, and how each render key is made. False when the bytes
    // aren't a snapshot. Files and renders the song no longer uses are let go.
    bool setSong(const std::vector<uint8_t>& snapshot, const std::vector<std::pair<int, std::string>>& sources,
                 const std::map<std::string, Render>& renders = {});
    // countBars > 0: Countoff (Leo 2026-12-02, rec 2): that many bars of clicks at the tempo and signature of
    // `from` first, in silence, then the song plays from `from` on the block after the last count beat. While it
    // counts the state says playing at `from` (heardAt says not yet), and a take starts with the song, not the count.
    void play(int64_t from, int countBars = 0);
    void stop();
    // Click (Leo 2026-12-02, rec 1): a synthesized tick on every beat of the tempo map, accented on each bar's
    // start, added to the output only (never Main's meters, loudness, takes or exports). onlyRec: only while a
    // take records. Countoff clicks whether or not it is on. Any thread.
    void setClick(bool on, bool onlyRec, float gain, int sound) {
        clickGain_.store(std::clamp(gain, 0.0f, 2.0f), std::memory_order_relaxed);
        clickSound_.store(sound, std::memory_order_relaxed);
        clickOnlyRec_.store(onlyRec ? 1 : 0, std::memory_order_relaxed);
        clickOn_.store(on ? 1 : 0, std::memory_order_relaxed);
    }
    // Counting in now (a Play with Countoff that hasn't reached the song yet). Any thread.
    bool counting() const { return countingNow_.load(std::memory_order_relaxed) != 0; }
    // Main thread: playing, or a Play asked and not started yet (waiting for its first pages); a Stop asked is
    // stopped. For Play and Stop from a key in the app (Bridge::keyPlay), which can't wait for a state.
    bool playingOrAsked() const;
    // Where the engine has played to (the end of the last block it rendered).
    int64_t position() const { return position_.load(std::memory_order_relaxed); }
    void setLoop(bool on, int64_t start, int64_t end);
    // The song's tempo where play starts, for the plug-ins (their host tempo).
    void setTempo(double bpm, int num, int den);
    // Main thread: the song's tempo map (`nativeTempo`): plug-ins get their beat, tempo and bar from it, block by
    // block, instead of the steady tempo of setTempo. An empty map goes back to that.
    void setTempoMap(daw::TempoMap map);
    // Output latency in frames (the output's buffer and the device's own): what is heard lags what is rendered.
    void setOutLatency(int frames) { outLatency_.store(std::max(0, frames), std::memory_order_relaxed); }
    // The timeline frame heard at steady clock time `ms` (nowMs), and whether the song plays then: from where the
    // output's last cycle started, less the output latency, within the loop. Any thread.
    bool heardAt(double ms, double& frame) const;
    // Main thread: which chain each engine link plays through (the snapshot's
    // TrackPlay::link and masterLink); links not listed play dry.
    void setLinks(const std::vector<std::pair<int, std::shared_ptr<Chain>>>& links);
    // A fader (what 0), pan (1) or send to return r (2 + r) dragged on track i (-1 Main).
    void live(int i, int what, float v);
    // Engine links the person is touching (Leo 2026-11-29, live edits): each plays with a short lead (its
    // latency, two blocks and what the lanes taking its audio need) instead of 300 ms, until it drops out.
    void setFocus(uint64_t links) { focus_.store(links, std::memory_order_relaxed); }
    // The track the controllers play (link k, its chain; -1 none): while stopped its instrument plays what they
    // play at the output's own pace (Leo 2026-11-29, live edits 5), at the track's fader and pan. Main thread.
    void setThru(int link, std::shared_ptr<Chain> chain);
    // Main folded to mono for this person (a mono check), after the loudness meter as in Browser.
    void setMono(bool on) { mono_.store(on ? 1 : 0, std::memory_order_relaxed); }
    // Integrated loudness and true peak start again.
    void resetLoudness() { loudReset_.store(1, std::memory_order_relaxed); }

    struct State {
        bool playing = false;
        int64_t position = 0;
        std::vector<float> peaks;  // per track since the last take, then Main last
        std::vector<std::string> missing;  // files not in the song's folder (new since the last take)
        // Main's loudness while playing (daw::LiveLoudness): momentary, short-term,
        // integrated (LUFS) and true peak (dBTP); -inf before there is any.
        double loud[4] = {-INFINITY, -INFINITY, -INFINITY, -INFINITY};
        float cue = 0.0f;  // the cue bus's peak since the last take (after the cue volume), 0 with no cue on
        // The take recording (motion rec 26): its loudest sample per 20 ms since the last state, oldest first,
        // 0-255 of full scale, so the editor draws its waveform as it comes in. Empty when nothing records.
        std::vector<uint8_t> rec;
    };
    static constexpr int kRecPeakPerSecond = 50;
    State take();
    // Plug-in returns that weren't back in time since play started, summed over
    // the chains (gaps played dry).
    int dropouts() const;
    // The same for one engine link (recs 19: which track's plug-ins were late).
    int linkDropouts(int k) const {
        return k >= 0 && k < daw::kBridgeLinks ? links_[k].dropouts.load(std::memory_order_relaxed) : 0;
    }
    // The Native Cache's size cap (part 3): past it, the least recently used
    // decoded copies go, never one a song here uses. 4 GB by default.
    void setCacheLimit(uint64_t bytes) {
        cacheLimit_.store(bytes, std::memory_order_relaxed);
        trimCache();
    }
    // Files and renders decoded and held now, once published (tests).
    std::size_t held() {
        std::lock_guard<std::mutex> l(mutex_);
        return dirty_ ? published_ : files_.size();
    }

    // Audio thread: `frames` of stereo at rate() into l and r (overwritten);
    // `host`: the host clock when the first of them goes out.
    void render(float* l, float* r, int frames, uint64_t host = 0) DAW_NONBLOCKING;  // the output's thread
    // The output's host clock ticks per second (NativeOut::hostRate). Before play.
    void setHostRate(double perSecond) { hostPerFrame_ = perSecond / rate_; }

    // ---- Recording (Leo 2026-11-10, recording recs 1 and 2) ----
    // Main thread. A take starts with the next block that plays: track
    // `track`'s output after its fader (an engine track index, as the page's
    // Input from a track), or interface input pair `pair` of `hub` (In 1-2
    // is 0), each frame read `roundTrip` frames after the moment it was
    // heard, so it lands where it was played. False with a sentence.
    bool recordStart(int track, int pair, std::shared_ptr<HardwareHub> hub, int roundTrip, std::string& error);
    struct Take {
        int64_t start = -1;      // the timeline frame of its first frame; -1: nothing played
        std::vector<float> pcm;  // stereo, interleaved
        bool lost = false;       // the recorder fell behind and audio is missing
        // Written to disk as it recorded (recs 17; setTakeFolder): the file, whole up to where the take ends. Empty
        // when there is no folder or it couldn't be made.
        fs::path file;
        bool full = false;  // the disk filled up: the take ended there (pcm and file stop at the same frame)
    };
    // Where takes are written as they record (recs 17): <folder>/Take <date> <time>.wav, kept 7 days. Main thread,
    // before recordStart.
    void setTakeFolder(fs::path folder) { takeFolder_ = std::move(folder); }
    // True once after a take ended because the disk was full (the recorder stopped it): Bridge says so.
    bool takeFull() { return recFull_.exchange(false, std::memory_order_acq_rel); }
    // Main thread: stops and hands over the take.
    Take recordStop();
    bool recording() const { return recThread_.joinable(); }
    // Input monitoring (rec 8): interface pair `pair` plays into Main at
    // track `track`'s fader and pan (its gain, pan and mute as the snapshot
    // says), as soon as it comes in. track < 0: off.
    void monitor(int track, int pair, std::shared_ptr<HardwareHub> hub);
    // Calibrate for the microphone in Native (rec 18): a click goes out at the start of the next output cycle.
    // The click is a short beep (5 ms of 1 kHz, falling): a speaker plays it, so a microphone hears it too. Main
    // thread; `heard` gets the host time it went out at, 0 until it has (the engine keeps it alive).
    void click(std::shared_ptr<std::atomic<uint64_t>> heard) {
        clickKeep_.push_back(heard);
        if (clickKeep_.size() > 8) clickKeep_.erase(clickKeep_.begin());
        clickOut_.store(heard.get(), std::memory_order_release);
    }
    static constexpr int kClickFrames = 240;

    // The browser panel's preview (web arrange/browser.ts Preview): one sound at a time for this person only, at
    // about -3 dB, added after Main (no meters, loudness, Mono or recording see it), `delay` frames after the next
    // output cycle starts (the song's next beat while it plays). A new one replaces the one playing.
    struct Preview {
        std::vector<float> l, r;  // at the engine's rate
        int64_t delay = 0;
        int64_t from = 0;  // the first frame it plays (a click on the preview bar's line, Live's preview)
        uint64_t gen = 0;
    };
    // The preview's loudest sample in each of `n` even slices, 0..255 (the preview bar's waveform). Any thread.
    static std::vector<int> previewPeaks(const Preview& p, int n);
    static constexpr int kPreviewPeaks = 400;
    // A file decoded for a preview: stereo at `rate`, at most kPreviewSeconds long. Any thread.
    static std::shared_ptr<Preview> decodePreview(const fs::path& file, int rate, std::string& error);
    static constexpr int64_t kPreviewSeconds = 10LL * 60;
    static constexpr float kPreviewGain = 0.7f;
    // Main thread: plays `p` (null stops the preview).
    void preview(std::shared_ptr<Preview> p);
    // Main thread: the preview playing jumps to `fraction` (0..1) of its length (a click or drag on the preview bar's
    // line). Nothing when none plays.
    void previewSeek(double fraction);
    // Frames of the preview heard so far (before its start: negative).
    int64_t previewAt() const { return previewAtOut_.load(std::memory_order_relaxed); }

    // ---- Cue Out (Leo 2026-12-04, G1 and G3 of the cue options; daw/player.h "Cue", EB-R11) ----
    // Main thread: whether the output plays a cue pair now (`live`), and whether the browser's previews and the Click
    // go to it instead of Main (Preview to Cue, Click to Cue; only while `live`).
    void setCue(bool live, bool preview, bool click);
    // The output's thread, right after render(): the cue pair for the frames render just made (silent when no cue).
    void takeCue(float* l, float* r, int frames) DAW_NONBLOCKING;

private:
    // ---- Preview: the audio thread plays previewWant_ (one object for a whole cycle); an older one is freed on the
    // main thread once the audio thread has finished a cycle with a newer one (previewAck_).
    std::atomic<const Preview*> previewWant_{nullptr};
    std::atomic<uint64_t> previewAck_{0};
    std::atomic<int64_t> previewAtOut_{0};
    std::vector<std::shared_ptr<Preview>> previewKeep_;  // main thread
    uint64_t previewGen_ = 0;                            // main thread
    const Preview* previewCur_ = nullptr;                // audio thread
    int64_t previewAt_ = 0;                              // audio thread: the next frame it plays
    int64_t previewWait_ = 0;                            // audio thread: frames left before it starts
    std::atomic<int64_t> previewSeek_{-1};               // a jump the main thread asked for (-1: none)
    std::atomic<std::atomic<uint64_t>*> clickOut_{nullptr};
    std::vector<std::shared_ptr<std::atomic<uint64_t>>> clickKeep_;
    int clickAt_ = kClickFrames;  // audio thread: the beep's next frame (kClickFrames: none)
    // ---- Recording ----
    void recorder();
    const int rate_;  // before everything that reads it
    double hostPerFrame_ = 1e9 / rate_;
    std::thread recThread_;
    std::atomic<bool> recQuit_{false};
    // A take's state with its generation: (generation << 2) | 0 off, 1 waiting for a block that plays, 2 recording.
    // A new generation at every start and stop, so a block that began under an older take can't move a newer one.
    std::atomic<uint64_t> recState_{0};
    std::atomic<uint64_t> recAck_{0};  // the state the audio thread saw at the start of its last finished block
    uint64_t recGen_ = 0;              // main thread
    int recTrack_ = -1, recPair_ = -1, recRoundTrip_ = 0;
    std::shared_ptr<HardwareHub> recHub_;
    std::atomic<int64_t> recStart_{-1};
    std::atomic<uint64_t> recHost_{0};
    std::atomic<int64_t> recStopAt_{INT64_MAX};  // io frame the interface take ends at
    static constexpr uint64_t kRecRing = 1u << 20;  // floats: 10 s of stereo
    std::unique_ptr<float[]> recRing_;
    std::atomic<uint64_t> recW_{0}, recR_{0};
    std::atomic<bool> recLost_{false};
    Take take_;  // the recorder thread's until it ends
    TakeFile takeFile_;          // the recorder thread's while it records
    fs::path takeFolder_;
    std::atomic<bool> recFull_{false};
    void keepTake(size_t from);  // the recorder thread: pcm from `from` on goes to takeFile_
    // Monitoring: the hub, track and pair in one object the audio thread reads for a whole block. A new one is
    // published; the old one is freed only after the audio thread has finished a block with the new one.
    struct MonCfg {
        MonCfg(std::shared_ptr<HardwareHub> h, int t, int p, uint64_t g) : hub(std::move(h)), track(t), pair(p), gen(g) {
            if (hub) hub->retain();
        }
        ~MonCfg() {
            if (hub) hub->release();
        }
        std::shared_ptr<HardwareHub> hub;
        int track, pair;
        uint64_t gen;
    };
    std::atomic<const MonCfg*> monCfg_{nullptr};
    std::atomic<uint64_t> monAck_{0};            // the generation of the config the audio thread's last finished block used
    std::unique_ptr<MonCfg> monNow_;             // main thread: what monCfg_ points at
    std::vector<std::unique_ptr<MonCfg>> monOld_;  // main thread: replaced, not yet known to be unused
    uint64_t monGen_ = 0;
    int64_t monIo_ = 0;  // audio thread: the next io frame monitoring reads
    uint64_t monSeen_ = 0;  // audio thread: the config generation monIo_ belongs to

    // ---- Plug-in links (see the top) ----
    // A chain's processed blocks reach the link thread's receive() through
    // this, which outlives the engine as long as a chain holds it.
    struct Sink {
        std::mutex m;
        NativeEngine* engine = nullptr;
        int link = -1;
    };
    struct Wire {
        std::shared_ptr<Chain> chain;
        std::shared_ptr<Sink> sink;
        int latency = -1;
    };
    void linkThread();
    void pump(int k, Chain& chain);
    void receive(int k, const std::vector<uint8_t>& block);
    void unwire();
    std::unique_ptr<daw::BridgeLink[]> links_;
    std::unique_ptr<daw::BridgeStreams> streams_;
    std::mutex wiresMutex_;
    std::map<int, Wire> wires_;  // by link
    // Stop's tails (#850): each link's chain for the audio thread (tailOf_, set with wires_), the chains it plays live
    // after a Stop until they are quiet (tailing_, audio thread only), and chains unwired while the audio thread may
    // still hold them, kept until two blocks have finished since (tailKept_, under wiresMutex_; thruBlocks_ counts).
    std::atomic<Chain*> tailOf_[daw::kBridgeLinks] = {};
    Chain* tailing_[daw::kBridgeLinks] = {};
    bool tailPlayed_ = false;  // audio thread: the last block played
    // Stopped (#921), audio thread: every chain played live (the controllers' track, chains letting go, Stop's tails)
    // through the song's routing, as playback mixes: each track's fader, pan and VCA (automation at the Stop's place,
    // tailPos_), mute and solo, sends, into the groups and returns it plays into (their chains take it in), into
    // Main's chain, then Main's volume. Gains move as the player's (5 ms), from what the mix had at the Stop.
    void mixStopped(const daw::Snapshot& s, float* outL, float* outR, float* peaks, float& master, int64_t deadline) DAW_NONBLOCKING;
    struct TailSmooth {
        float l = 1.0f, r = 1.0f, direct = 0.0f, sends = 0.0f;
        float send[daw::kMaxReturns] = {};
        uint64_t at = 0;  // stoppedBlocks_ when last heard (0: not)
    };
    int64_t tailPos_ = 0;           // where the transport stopped
    uint64_t stoppedBlocks_ = 2;    // mixStopped's blocks (past 1: an `at` of 0 is never the last block)
    TailSmooth tailSm_[daw::kMaxTracks];
    float tailMain_ = 1.0f;
    uint64_t mainAt_ = 0;
    daw::RouteBuffers tailRb_;      // each group's or return's input this block (allocated with the engine)
    std::vector<std::pair<std::shared_ptr<Chain>, uint64_t>> tailKept_;
    void keepForTail(const std::shared_ptr<Chain>& c);  // wiresMutex_ held
    std::thread linkThread_;
    std::atomic<bool> linkQuit_{false};
    // The link thread sleeps on linkBell_ until the output's thread has written send blocks (render rings it while
    // playing), rather than looking every millisecond: blocks reach the chains at once, and it rests while stopped.
    std::atomic<uint32_t> linkBell_{0};
    std::atomic<bool> linkSleeping_{false};
    // The pager's rest between looks; a Play waiting for its first pages rings it, so its reads start at once.
    std::atomic<uint32_t> pagerBell_{0};
    // The live warp workers' rest: a new stream or a Play rings them.
    std::atomic<uint32_t> warpBell_{0};
    void ringWarp();
    std::atomic<double> bpm_{120};
    // ---- The tempo map: the audio thread reads tempoWant_ (one map for a whole cycle); an older one is freed on
    // the main thread once a cycle has finished with a newer one (tempoAck_), as the preview.
    struct Tempo {
        daw::TempoMap map;
        uint64_t gen = 0;
    };
    std::atomic<const Tempo*> tempoWant_{nullptr};
    std::atomic<uint64_t> tempoAck_{0};
    std::vector<std::shared_ptr<Tempo>> tempoKeep_;  // main thread
    uint64_t tempoGen_ = 0;                          // main thread
    // ---- What is heard (heardAt): written by the output's thread at each cycle's start, read whole or not at all.
    std::atomic<uint32_t> heardSeq_{0};
    std::atomic<double> heardMs_{0};
    std::atomic<int64_t> heardPos_{0};
    std::atomic<int> heardPlaying_{0};
    // Where the last Play (or jump) started and the clock time of the cycle it started in: until the output's
    // latency has passed, what is heard is still its start (silence before it), not frames before it.
    std::atomic<int64_t> heardFrom_{0};
    std::atomic<double> heardFromMs_{-1e300};
    static constexpr double kHeardCueing = 1e300;  // heardFromMs_ while the Play's first block hasn't played
    std::atomic<int> outLatency_{0};
    std::atomic<int> sigNum_{4}, sigDen_{4};
    // Native epochs on a chain are offset, so they never equal one the page's
    // own stream used on the same chain (an equal epoch would not reset it).
    static constexpr int32_t kEpochBase = 1 << 28;

    struct Decoded {
        std::vector<float> planar;
        int64_t frames = 0;
        int channels = 0;
        // A long file played from disk (as the page's streamer, native/include/daw/player.h
        // kPageFrames): its decoded copy in the cache folder, interleaved float32 at
        // 48 kHz, read a few seconds ahead of the playhead into the page pool.
        fs::path cache;
        std::vector<uint32_t> pages;  // page -> pool slot + 1, 0 not in (the pager writes, the audio thread reads)
        int64_t fades[2] = {INT64_MIN, INT64_MIN};  // the player's fade marks (Source::fades)
        std::FILE* file = nullptr;    // the pager's handle
        ~Decoded() {
            if (file) std::fclose(file);
        }
    };
    // ---- Long files from disk ----
    const int64_t kDiskFrames = 30LL * rate_;  // 30 s and longer, as the page
    static constexpr int kSlots = 768;                    // pages in the pool: 96 MB
    const int64_t kAhead = 8LL * rate_;        // read this far past the playhead, less with many files:
    static constexpr int kWindowPages = kSlots * 6 / 10;  // the most pages the window asks for (room for cues and pages just played)
    struct SlotUse {
        std::shared_ptr<Decoded> d;  // keeps it alive while its page is in the slot
        int64_t page = -1;
    };
    struct Use {  // a clip of a paged file, for the pager
        std::shared_ptr<Decoded> d;
        int64_t start = 0, length = 0, offset = 0;
    };
    void pager();
    void restPager(uint32_t seen, int ms);
    // Play waits (in silence, or with the old place playing) until the pages of
    // the first kCueFrames are in, kCueMs at most, as the page's engine.cue().
    static constexpr int64_t kCueFrames = daw::kPageFrames;
    static constexpr int64_t kCueMs = 400;
    static bool cued(const std::vector<Use>& uses, int64_t from);
    std::shared_ptr<Decoded> decodeToDisk(daw::media::Decoder& dec, const std::string& hash, std::string& error);
    fs::path cacheDir_;
    std::atomic<uint64_t> cacheLimit_{4ull << 30};
    void trimCache();  // any thread; reads files_ under mutex_
    std::vector<float> pool_;            // kSlots pages; allocated with the first long file, never moved
    std::vector<SlotUse> slotUse_;       // pager thread
    std::vector<int> freeSlots_;         // pager thread
    std::shared_ptr<const std::vector<Use>> uses_;  // under mutex_, replaced whole by publish
    std::thread pagerThread_;
    std::atomic<int> pagerWake_{0};
    void loader();
    void publish();  // a snapshot with the sources decoded so far (main or loader thread, under mutex_)
    // Loaders' results are published together, at most every kPublishGap (publisher thread); setSong at once.
    void publisher();
    void publishSoon();  // under mutex_
    static constexpr int kLoaders = 3;  // files decoded side by side
    static constexpr auto kPublishGap = std::chrono::milliseconds(50);
    std::shared_ptr<Decoded> decode(const fs::path& file, const std::string& hash, std::string& error);
    void freeRetired();
    void joinWorkers();  // stops and joins every thread started (the destructor, or a failed construction)
    void reapMon(bool wait);
    bool reclaimSlots(bool ready);  // pager thread: pool slots of files nothing plays
    std::atomic<uint64_t> focus_{0};
    std::atomic<Chain*> thru_{nullptr};
    std::atomic<int> thruLink_{-1};
    // main thread: the chain thru_ points at, and ones it pointed at (with thruBlocks_ then), let go two blocks after
    std::vector<std::pair<std::shared_ptr<Chain>, uint64_t>> thruKept_;
    std::atomic<uint64_t> thruBlocks_{0};  // audio thread: blocks finished (after their last read of thru_)
    // Chains no longer played live that still let go of what they held: stopped, the audio thread runs their live
    // blocks (heard at their track's fader) until the let-go is sent and they go idle, then clears the slot. The audio
    // thread is the slots' only writer (CodeRabbit on #730: two writers lost let-gos): setThru sends each chain it
    // leaves through a one-producer ring, the audio thread lists every one at its next stopped block and empties a slot
    // only when its chain isn't picked and is done. thruKept_ keeps a chain alive while the ring or a slot names it.
    static constexpr int kGoing = 4;
    std::atomic<Chain*> going_[kGoing] = {};
    std::atomic<int> goingLink_[kGoing] = {};
    struct GoingNote { Chain* chain = nullptr; int link = -1; };
    static constexpr uint32_t kGoingRing = 32;
    GoingNote goingRing_[kGoingRing] = {};
    std::atomic<uint32_t> goingHead_{0}, goingTail_{0};  // written by setThru, by the audio thread
    std::mutex thruMutex_;                               // setThru's callers one at a time (the ring's producer)
    bool ringFullSaid_ = false;                          // setThru's: the full ring was logged
public:
    // Tests: let-go notes sent by setThru and not yet taken by the audio thread.
    int letGoWaiting() const { return int(goingHead_.load(std::memory_order_acquire) - goingTail_.load(std::memory_order_acquire)); }
private:
    // Per engine link, the links whose lanes take its processed audio (returns, tracks it plays into, Main), from
    // the song (publish); a short lead must leave them room.
    std::atomic<uint64_t> below_[daw::kBridgeLinks] = {};
    int liveDrops_[daw::kBridgeLinks] = {};  // link thread: dropouts counted while its short lead runs, -1 off
    bool liveOff_[daw::kBridgeLinks] = {};   // it dropped out with the short lead: the safe one until refocused
        std::atomic<uint64_t> songGen_{0};  // bumped by setSong: a loader result made for an older song is checked again

    Locate locate_;
    std::mutex mutex_;
    std::condition_variable wake_;
    bool quit_ = false;
    std::vector<std::thread> loaderThreads_;
    std::thread publisherThread_;
    std::condition_variable publishWake_;
    bool dirty_ = false;                                      // a loader result not published yet
    std::size_t published_ = 0;                               // files_.size() at the last publish
    std::chrono::steady_clock::time_point lastPublish_{};
    std::set<std::string> busy_;                              // what a loader works on now (hash, render key, "mem:" hash)
    daw::Snapshot base_;                                      // the last snapshot from the page, read once (publish copies it)
    bool hasBase_ = false;
    std::vector<std::pair<int, std::string>> sourceIds_;      // its source table
    std::map<std::string, std::shared_ptr<Decoded>> files_;   // by hash
    std::map<std::string, fs::path> paths_;                   // by hash, as Locate said (empty: not there)
    std::set<std::string> failed_;                            // not in the folder or not decodable
    std::map<std::string, Render> renders_;                   // by render key
    std::shared_ptr<Decoded> render(const Render& r, std::string& error);
    std::vector<std::string> newlyMissing_;
    std::vector<uint8_t> recPeaks_;  // the take's peaks not sent yet (mutex_), motion rec 26


    // Snapshot hand-over, as the Wasm shell's: the audio thread takes the
    // pending one at a block start; the old one waits in retired until the
    // main thread frees it with the files it held.
    struct Song {
        daw::Snapshot snapshot;
        std::vector<std::shared_ptr<Decoded>> keep;
    };
    std::atomic<Song*> pending_{nullptr};
    Song* current_ = nullptr;  // audio thread
    // What plays before the first song: made with the engine, not on the audio thread's first block (a function's
    // static would be, under a guard; the real-time check found it, C++ upgrades pick 1).
    const daw::Snapshot empty_{};
    Song* replaced_ = nullptr;  // audio thread: the song before the last edit, retired after one more block
    static constexpr int kRetired = 16;
    std::atomic<Song*> retired_[kRetired] = {};
    std::atomic<uint32_t> retireW_{0};  // audio thread writes
    std::atomic<uint32_t> retireR_{0};  // the freeing (main) thread writes, once a slot is empty again

    daw::Player player_;
    daw::Transport transport_;
    daw::LiveControls liveControls_;
    std::atomic<uint64_t> seq_{0};
    // A transport request with its generation: (generation << 8) | 1 play, 2 stop, 3 play once cued (the pager makes
    // it 1, for that request only), 4 being set up. 0 none.
    std::atomic<uint64_t> playCmd_{0};
    std::atomic<uint64_t> playGen_{0};
    std::atomic<int64_t> cueSince_{0};  // steady clock ms of the Play that waits
    std::atomic<int64_t> playFrom_{0};
    // The loop as one setting: a reader keeps what it read only if loopSeq_ didn't change (even = stable).
    std::atomic<uint32_t> loopSeq_{0};
    std::atomic<int> loopOn_{0};
    std::atomic<int64_t> loopStart_{0}, loopEnd_{0};
    bool readLoop(bool& on, int64_t& start, int64_t& end) const;
    std::atomic<int> playing_{0};
    // ---- Click and Countoff: settings any thread writes, the voice and the count the audio thread's own.
    std::atomic<int> clickOn_{0}, clickOnlyRec_{0}, clickSound_{0};
    std::atomic<float> clickGain_{0.5f};
    std::atomic<int> countReq_{0};      // bars of Countoff the last Play asked (written before its command)
    std::atomic<int> countingNow_{0};
    daw::ClickVoice clickVoice_;
    bool counting_ = false;
    bool countCue_ = false;  // the count's first block: the plug-in streams start cueing the song's start (restart)
    int64_t countFrom_ = 0, countDone_ = 0, countTotal_ = 0, countPad_ = 0;
    double countBeat_ = 0;
    int countBeats_ = 0, countPerBar_ = 4;
    std::atomic<int64_t> position_{0};
    std::atomic<float> peaks_[daw::kMaxTracks + 1] = {};
    std::atomic<int> tracks_{0};
    daw::LiveLoudness loudness_{rate_};
    std::atomic<double> loud_[4] = {-INFINITY, -INFINITY, -INFINITY, -INFINITY};
    std::atomic<int> loudReset_{0}, mono_{0};
    // A block of 128 rendered ahead when the output asks for frames that aren't a multiple of it.
    float leftL_[daw::Player::kMaxBlock] = {}, leftR_[daw::Player::kMaxBlock] = {};
    int leftN_ = 0, leftAt_ = 0;
    // Where the leftover block's frames are on the timeline (heardAt): frame i is leftStart_ + i before leftWrap_,
    // leftLoopStart_ + (i - leftWrap_) % leftLoopLen_ from it on (the loop went back inside the block, maybe more
    // than once); a block that didn't move (cueing, counting: it played nothing) is all at leftStart_.
    int64_t leftStart_ = 0, leftLoopStart_ = 0, leftLoopLen_ = 1;
    int leftWrap_ = daw::Player::kMaxBlock;
    bool leftStill_ = false;
    // A Play's first block hasn't played yet (its plug-ins cue): heardAt holds at its place until it has.
    bool heardStartPending_ = false;
    // Cue Out: the player's cue bus for a block, the cue pair render made for this cycle (takeCue hands it out) and
    // its leftover of the last block, as leftL_ for Main.
    static constexpr int kCueMax = 8192;
    float pflL_[daw::Player::kMaxBlock] = {}, pflR_[daw::Player::kMaxBlock] = {};
    float cueOutL_[kCueMax] = {}, cueOutR_[kCueMax] = {};
    float leftCL_[daw::Player::kMaxBlock] = {}, leftCR_[daw::Player::kMaxBlock] = {};
    int cueFrames_ = 0;
    std::atomic<int> cueLive_{0}, previewCue_{0}, clickCue_{0};
    std::atomic<float> cuePeak_{0.0f};

    // ---- Live warp streams (daw/stream.h, part 3) ----
    // A warped clip whose render isn't made here yet (just edited, or the song
    // just arrived) plays a live stream of it, rendered by worker threads a
    // little ahead of the playhead with the same Signalsmith Stretch the
    // render uses, so it's heard at once. Once the render is made the stream
    // hands back to it at the next jump (a locate, a loop, a stop), as in the
    // page. Streams read a file's samples in memory: a file played from disk
    // gets a copy in memory for them (memCopies_).
    static constexpr int kStreamWorkers = 2;
    struct StreamUse {
        std::string key;                // the render key it stands in for
        int channel = -1;
        std::shared_ptr<Decoded> src;   // the file's samples it reads
        std::string sig;                // what was last set, so an unchanged plan isn't set again
    };
    void planStreams(Song& song);       // under mutex_, from publish
    std::shared_ptr<Decoded> inMemory(const std::string& hash);  // under mutex_: the file with planar samples, or null (asks the loader)
    std::shared_ptr<Decoded> memoryCopy(const Decoded& d);       // a disk-played file read into memory (loader thread)
    daw::WarpStreams warp_{rate_};
    std::vector<std::thread> streamThreads_;
    std::map<int, StreamUse> streamSlots_;                      // under mutex_
    std::vector<std::shared_ptr<Decoded>> streamRetired_;       // under mutex_: kept until no worker reads them
    std::map<std::string, std::shared_ptr<Decoded>> memCopies_; // under mutex_, by hash
    std::set<std::string> memWanted_;                           // under mutex_: copies the loader makes next
public:
    // Live warp streams playing now, not yet handed back to their render (tests).
    int streams() {
        std::lock_guard<std::mutex> l(mutex_);
        int n = 0;
        for (const auto& [slot, use] : streamSlots_) n += warp_.done(slot) ? 0 : 1;
        return n;
    }
private:
};

}  // namespace bridge
