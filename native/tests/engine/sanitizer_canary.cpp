// The sanitizer build's canary (-DTOGEDA_SANITIZE, the nightly's `sanitize` step): it does on purpose the one thing
// the build's sanitizer must catch, so ctest expects it to fail (WILL_FAIL). If it ever passes, the sanitizer isn't
// armed and a green night means nothing.
//
//   address   reads past the end of a heap block (AddressSanitizer)
//   thread    two threads write one int with no lock (ThreadSanitizer)
//   realtime  allocates inside a DAW_NONBLOCKING function (RealtimeSanitizer)
#include "daw/rt.h"

#include <cstdio>
#include <cstdlib>
#include <thread>
#include <vector>

#if defined(__has_feature)
#if __has_feature(address_sanitizer)
#define CANARY_ADDRESS 1
#endif
#if __has_feature(thread_sanitizer)
#define CANARY_THREAD 1
#endif
#if __has_feature(realtime_sanitizer)
#define CANARY_REALTIME 1
#endif
#endif
// GCC says so with its own macros.
#if defined(__SANITIZE_ADDRESS__) && !defined(CANARY_ADDRESS)
#define CANARY_ADDRESS 1
#endif
#if defined(__SANITIZE_THREAD__) && !defined(CANARY_THREAD)
#define CANARY_THREAD 1
#endif

namespace {
volatile int shared = 0;
[[gnu::noinline]] int grow(std::vector<int>& v) DAW_NONBLOCKING {
    DAW_RT_TRUSTED_BEGIN  // only the build-time check is told: the run-time one must still stop here
    DAW_RTSAN_ON
    v.push_back(1);
    DAW_RTSAN_OFF
    DAW_RT_TRUSTED_END
    return int(v.size());
}
}  // namespace

int main() {
#if defined(CANARY_ADDRESS)
    int* p = static_cast<int*>(std::malloc(4 * sizeof(int)));
    volatile int x = p[4];  // one past the end
    std::printf("read %d\n", x);
    std::free(p);
#elif defined(CANARY_THREAD)
    std::thread a([] { for (int i = 0; i < 100000; ++i) shared = shared + 1; });
    std::thread b([] { for (int i = 0; i < 100000; ++i) shared = shared + 1; });
    a.join();
    b.join();
#elif defined(CANARY_REALTIME)
    std::vector<int> v;
    grow(v);
#else
    // Not a sanitizer build: say so and exit 0, which WILL_FAIL makes a failure (a 1 would read as a pass).
    std::puts("FAIL not a sanitizer build");
    return 0;
#endif
    std::puts("FAIL the sanitizer let it through");
    return 0;  // ctest's WILL_FAIL turns this into the failure
}
