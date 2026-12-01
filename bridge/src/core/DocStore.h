// Projects' working copies on disk, owned by the app (Leo 2026-12-01, "removing webview"): what the web window keeps
// in IndexedDB (web/src/sync/client.ts) as plain files the native editor (editor/sync, Rust) reads and writes too.
// Layout and formats: docs/dev/doc-store.md.
//
//   <data>/Docs/<project>/            the project's doc ("<project>-comments" for its comments doc)
//     snap.loro                       a Loro snapshot (doc.export({mode: "snapshot"})), may be missing
//     log/<seq>.upd                   Loro update bytes written after it, seq 12 digits zero-padded, in order
//     log/<seq>.acked.upd             the same once the relay acked it
//     kv.json                         {"peers": [..], "retired": [..], "adopted": [..], "meta:<peer>": {"ackedOwn": n}}
//     lock                            the writer's pid while one holds it
//
// One writer at a time: the process whose pid is in `lock`. A lock whose process is gone is taken over. The app takes
// it for each of its own writes and lets it go after; a native editor holds it while the project is open and writes
// the files itself.
#pragma once

#include <cstdint>
#include <string>
#include <vector>

#include "Util.h"

namespace bridge {

struct DocLogEntry {
    uint64_t seq = 0;
    bool acked = false;
    std::string bytes;
};

struct DocContents {
    std::string snap;              // "" when there is none
    std::vector<DocLogEntry> log;  // by seq
    std::string kv = "{}";         // kv.json as it is
};

class DocStore {
public:
    explicit DocStore(fs::path root);

    // "<project>" or "<project>-comments", or "" when the id isn't a safe name (letters, digits, - and _ only).
    static std::string docName(const std::string& project, bool comments);
    fs::path dir(const std::string& name) const { return root_ / name; }

    // The lock: true when `pid` holds it now (it was free, stale or already its own).
    bool lock(const std::string& name, int64_t pid);
    void unlock(const std::string& name, int64_t pid);
    // Who holds it (0: nobody, or a process that is gone).
    int64_t holder(const std::string& name) const;

    bool read(const std::string& name, DocContents& out) const;
    // Each write takes the lock for this process (fails when another live process holds it) and lets it go after.
    uint64_t append(const std::string& name, const std::string& bytes);  // its seq; 0 when not written
    bool ack(const std::string& name, uint64_t upTo);                     // log entries up to seq are acked
    bool compact(const std::string& name, const std::string& snap, uint64_t upTo);  // snap.loro, log up to seq dropped
    bool putKv(const std::string& name, const std::string& kvJson);
    // The whole doc at once (the web window handing its IndexedDB copy over): snapshot, unsent updates, kv.
    bool replace(const std::string& name, const DocContents& doc);

    static int64_t selfPid();
    static bool alive(int64_t pid);

private:
    template <class F>
    bool locked(const std::string& name, F write);
    uint64_t nextSeq(const std::string& name) const;

    fs::path root_;
};

}  // namespace bridge
