// The page's offline store kept by the app (services/KeptStore.h): values back as written, keys with ":" as safe file
// names that list back by prefix, an empty value removes, non-JSON and bad keys are refused.
#include <cstdio>
#include <string>

#include "KeptStore.h"

using namespace bridge;

namespace {
int failures = 0;
void check(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}
}  // namespace

int main() {
    const fs::path dir = fs::temp_directory_path() / ("kept-store-test-" + std::to_string(std::rand()));
    KeptStore k(dir);
    check(KeptStore::fileName("voice:ab") == "voice%3Aab.json" && KeptStore::fileName("../x") == "%2E.%2Fx.json", "safe file names");
    check(k.get("nothing").empty(), "nothing kept yet");
    check(k.put("fx:abc", R"("QUJD")") && k.get("fx:abc") == R"("QUJD")", "a value back as written");
    check(k.put("outbox:2", R"({"at":2})") && k.put("outbox:1", R"({"at":1,"bytes":{"$bytes":"AA=="}})"), "two outbox items");
    const auto out = k.list("outbox:");
    check(out.size() == 2 && out[0].first == "outbox:1" && out[1].second == R"({"at":2})", "listed by prefix, in key order");
    check(k.list("").size() == 3, "everything listed with no prefix");
    check(!k.put("fx:x", "not json") && k.get("fx:x").empty(), "only JSON");
    check(!k.put("", "1") && !k.put("a\nb", "1"), "no empty keys or control characters");
    check(k.put("fx:abc", "") && k.get("fx:abc").empty() && k.list("fx:").empty(), "an empty value removes");
    check(k.put("../../escape", "1") && fs::exists(dir / "%2E.%2F..%2Fescape.json"), "a key never leaves the folder");
    fs::remove_all(dir);
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
