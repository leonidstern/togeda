// The Togeda window's media, made in the app (Leo 2026-11-30, "so can all be native instead and remove
// webassembly?", picks 1 and 2): what the page's media worker did with media.wasm (web/src/media/worker.ts),
// here with the same engine media code built natively, so the window loads no WebAssembly.
//
// The layout is the worker's own, under <data>/Media: originals/<sha256> (the file as it came), cache/<sha256>.json
// (its Meta), cache/<sha256>.peaks-v1, cache/<sha256>@<rate>.f32 (decoded, interleaved float) and
// cache/<sha256>@<rate>.pxy (a decoded Opus quick copy). Every Togeda window on this Mac shares it.
//
// The page talks to it over its own WebSocket to the app (a second one beside the window's, so a long read never
// holds up the window's messages; web/src/media/app.ts (deleted with the web editor)). A request is one text message:
//   {t: "media", id, op, ...}  ->  {t: "media", id, result} | {t: "media", id, error} | {t: "media", id, progress}
// A request's bytes (a file to import, a take's samples) come first as binary frames [u32 id][u32 0] + bytes; a
// result's bytes (samples, peaks, an original) come before its text as binary frames [u32 id][u32 0] + bytes.
// Writes run one at a time on one thread, reads on another, so a read never waits behind a long import.
#pragma once

#include <condition_variable>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <thread>
#include <vector>

#include <nlohmann/json.hpp>

#include "Server.h"
#include "Util.h"

namespace bridge {

class MediaStore {
public:
    explicit MediaStore(fs::path root);
    ~MediaStore();

    // A binary frame from a media connection: part of request `id`'s bytes. The connection's I/O thread, in order.
    void body(int conn, const std::vector<uint8_t>& frame);
    // A request from a media connection; its answer goes out on `conn`. Any thread.
    void request(const Connection::Ptr& conn, const nlohmann::json& msg);
    // The connection went: its bytes are dropped, its answers stop.
    void closed(int conn);

    // Where the original of `hash` is kept, or empty (Native plays it from here when the project's Audio Files has none).
    fs::path original(const std::string& hash) const;
    // The quick copy of `hash` as a WAV at 48 kHz, for Native while only the quick copy is here; else empty.
    fs::path quickCopy(const std::string& hash) const;
    // Keeps the file `from` (its SHA-256 `hash`) as the original of `hash` when it isn't kept yet (a copy, or a
    // hard link where the disk allows). Any thread.
    bool keep(const std::string& hash, const fs::path& from);

    static bool isHash(const std::string& s);

    // Where a project's sound is on this Mac (its Audio Files), for a file the store doesn't have yet: a window
    // that kept its audio in its own storage before (the media worker's) finds it there. Called on a media thread.
    std::function<fs::path(const std::string& project, const std::string& hash)> locate;

    // Tests and the app's own jobs: one request run straight, its binary result in `bytes`.
    nlohmann::json run(const nlohmann::json& msg, std::vector<uint8_t>& bytes, const fs::path& bodyFile = {});

private:
    struct Queue {
        std::mutex m;
        std::condition_variable cv;
        std::deque<std::function<void()>> jobs;
        bool quit = false;
        std::thread thread;
        void start();
        void push(std::function<void()> f);
        void stop();
    };
    fs::path root_;
    Queue writes_, reads_;
    std::mutex bodiesMutex_;
    std::map<std::pair<int, uint32_t>, fs::path> bodies_;  // (connection, request id) -> its bytes so far
    std::set<int> closed_;
    std::mutex closedMutex_;
    bool gone(int conn);
    fs::path bodyPath(int conn, uint32_t id) const;
    // Sends `bytes` as binary frames for `id`, waiting while the connection is behind. False when it closed.
    bool sendBytes(const Connection::Ptr& conn, uint32_t id, const uint8_t* data, size_t n);
};

}  // namespace bridge
