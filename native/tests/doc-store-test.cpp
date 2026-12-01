// Working copies on disk (services/DocStore.h): updates get zero-padded seqs in order, acks rename them, a compaction
// writes the snapshot and drops what it covers without seqs going back, a hand-over replaces the whole doc, a live
// writer's lock is respected and a dead one's taken over, and ids that aren't plain names are refused.
#include <cstdio>
#include <string>

#include "DocStore.h"

using namespace bridge;

namespace {
int failures = 0;
void check(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}
}  // namespace

int main() {
    const fs::path root = fs::temp_directory_path() / ("doc-store-test-" + std::to_string(std::rand()));
    DocStore s(root);
    check(DocStore::docName("abc-123", false) == "abc-123" && DocStore::docName("abc", true) == "abc-comments", "doc names");
    check(DocStore::docName("../x", false).empty() && DocStore::docName("", false).empty(), "no paths for a name");
    const std::string n = DocStore::docName("p1", false);

    check(s.append(n, "u1") == 1 && s.append(n, "u2") == 2 && s.append(n, "u3") == 3, "updates numbered in order");
    check(fs::exists(root / "p1" / "log" / "000000000001.upd"), "zero-padded file names");
    check(!fs::exists(root / "p1" / "lock"), "the lock is let go after each write");
    check(s.ack(n, 2), "acked up to 2");
    DocContents c;
    check(s.read(n, c) && c.log.size() == 3 && c.log[0].acked && c.log[1].acked && !c.log[2].acked && c.log[2].bytes == "u3",
          "read: acked ones marked, in order, bytes as written");

    check(s.compact(n, "SNAP", 2), "compacted up to 2");
    check(s.read(n, c) && c.snap == "SNAP" && c.log.size() == 1 && c.log[0].seq == 3, "snapshot kept, the log it covers gone");
    check(s.compact(n, "SNAP2", 3) && s.append(n, "u4") == 4, "seqs never go back after the log empties");

    check(s.putKv(n, R"({"peers":["1"],"meta:1":{"ackedOwn":5}})") && s.read(n, c) && c.kv.find("ackedOwn") != std::string::npos, "kv kept");
    check(!s.putKv(n, "not json"), "kv must be an object");

    DocContents handed{"HSNAP", {{7, false, "h7"}, {8, true, "h8"}}, R"({"peers":["2"]})"};
    check(s.replace(n, handed), "a hand-over replaces the doc");
    check(s.read(n, c) && c.snap == "HSNAP" && c.log.size() == 2 && c.log[0].bytes == "h7" && c.log[1].acked &&
              c.kv.find("\"2\"") != std::string::npos,
          "as handed over");
    check(s.append(n, "u9") == 9, "and numbering goes on from it");

    // Another live process (this test's parent shell would do; pid 1 is always alive) holds the lock.
    check(s.lock(n, 1) && s.holder(n) == 1, "a live writer holds it");
    check(s.append(n, "x") == 0 && !s.compact(n, "S", 99), "the app doesn't write under someone else's lock");
    s.unlock(n, 1);
    check(s.holder(n) == 0 && s.append(n, "u10") == 10, "free again");
    // A dead process's lock: taken over.
    writeFile(root / "p1" / "lock", "999999999");
    check(s.holder(n) == 0 && s.append(n, "u11") == 11, "a stale lock is taken over");

    fs::remove_all(root);
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
