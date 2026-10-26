#include "daw/mixer.h"

#include <cmath>
#include <cstdio>
#include <cstdlib>

namespace {

int failures = 0;

void check(bool ok, const char* what) {
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++failures;
    }
}

bool near(float a, float b) { return std::fabs(a - b) < 1e-5f; }

}  // namespace

int main() {
    constexpr std::size_t kFrames = 128;
    float a[kFrames], b[kFrames], l[kFrames], r[kFrames];
    for (std::size_t i = 0; i < kFrames; ++i) {
        a[i] = 1.0f;
        b[i] = 0.5f;
    }
    const float* inputs[] = {a, b};

    daw::Mixer m(2);

    // Centre pan is equal power: each side gets gain * cos(pi/4).
    m.track(1).mute = true;
    m.process(inputs, l, r, kFrames);
    check(near(l[0], 0.70710678f) && near(r[0], 0.70710678f), "centre pan is -3 dB");

    // Hard left.
    m.track(0).pan = -1.0f;
    m.process(inputs, l, r, kFrames);
    check(near(l[5], 1.0f) && near(r[5], 0.0f), "hard left");

    // Solo wins over unsoloed tracks; mute still wins over solo.
    m.track(1).mute = false;
    m.track(1).solo = true;
    m.track(1).pan = 1.0f;
    m.process(inputs, l, r, kFrames);
    check(near(l[0], 0.0f) && near(r[0], 0.5f), "solo silences others");
    m.track(1).mute = true;
    m.process(inputs, l, r, kFrames);
    check(near(l[0], 0.0f) && near(r[0], 0.0f), "mute beats solo");

    // Gain.
    m.track(1).mute = false;
    m.track(1).solo = false;
    m.track(1).gain = 0.0f;
    m.track(0).gain = 0.5f;
    m.process(inputs, l, r, kFrames);
    check(near(l[kFrames - 1], 0.5f), "gain");

    if (failures == 0) std::puts("mixer_test: all passed");
    return failures == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
