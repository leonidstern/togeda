// The update signature check (core/Update.cpp) against RFC 8032's Ed25519
// test vectors, and the feed parser. Run by the Bridge workflow on Linux.
#include <cstdio>
#include <string>
#include <vector>

#include "Update.h"

using namespace bridge;

static std::vector<uint8_t> hex(const char* s) {
    std::vector<uint8_t> out;
    for (; s[0] && s[1]; s += 2) out.push_back(uint8_t(std::stoi(std::string(s, 2), nullptr, 16)));
    return out;
}

static int failed = 0;
static void ok(const char* name, bool cond) {
    if (!cond) ++failed;
    std::printf("%s %s\n", cond ? "ok  " : "FAIL", name);
}

int main() {
    // RFC 8032 7.1, tests 1 and 2.
    const auto key1 = hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    const auto sig1 = hex("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b");
    const auto key2 = hex("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
    const auto msg2 = hex("72");
    const auto sig2 = hex("92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00");
    ok("RFC 8032 test 1 (empty message)", verifyEd25519(nullptr, 0, sig1.data(), key1.data()));
    ok("RFC 8032 test 2", verifyEd25519(msg2.data(), msg2.size(), sig2.data(), key2.data()));
    auto bad = msg2;
    bad[0] ^= 1;
    ok("a changed byte fails", !verifyEd25519(bad.data(), bad.size(), sig2.data(), key2.data()));
    ok("another key fails", !verifyEd25519(msg2.data(), msg2.size(), sig2.data(), key1.data()));
    // The same through base64, as the feed has it.
    ok("base64 signature and key", verifyUpdate(msg2,
        "kqAJqfDUyrhyDoILX2QlQKKye1QWUD+Ps3YiI+vbadoIWsHkPhWZbkWPNhPQ8R2MOHsurrQwKu6wDSkWErsMAA==",
        "PUAXw+hDiVqStwqnTRt+vJyYLM8uxJaMwM1V8Sr0Zgw="));
    ok("a short signature fails", !verifyUpdate(msg2, "AAAA", "PUAXw+hDiVqStwqnTRt+vJyYLM8uxJaMwM1V8Sr0Zgw="));

    UpdateInfo u;
    ok("feed parses", parseUpdateFeed(R"({"build":77,"version":"0.1.77","url":"https://togeda-bridge.pages.dev/Togeda-Bridge-0.1.77.exe","size":123,"sig":"x"})", u) &&
                          u.build == 77 && u.size == 123 && u.version == "0.1.77");
    ok("plain http refused", !parseUpdateFeed(R"({"build":77,"version":"0.1.77","url":"http://x/y.exe","size":1,"sig":"x"})", u));
    ok("junk refused", !parseUpdateFeed("<html>", u));
    std::printf(failed ? "%d failed\n" : "all passed\n", failed);
    return failed ? 1 : 0;
}
