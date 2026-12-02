#include "KeepAwake.h"

#include <map>
#include <mutex>

#ifdef __APPLE__
#include <IOKit/pwr_mgt/IOPMLib.h>
#endif

namespace bridge {

namespace {
std::mutex mu;
std::map<std::string, int> holds;  // who -> count (a set() hold is 0 or 1)
#ifdef __APPLE__
IOPMAssertionID assertion = kIOPMNullAssertionID;
#endif
bool taken = false;

// Takes or lets go of the assertion to match `holds` (mu held).
void apply() {
    int n = 0;
    for (const auto& [who, k] : holds) n += k;
    if ((n > 0) == taken) return;
#ifdef __APPLE__
    if (n > 0) {
        taken = IOPMAssertionCreateWithName(kIOPMAssertionTypeNoIdleSleep, kIOPMAssertionLevelOn,
                                            CFSTR("Togeda is playing, recording or exporting"), &assertion) == kIOReturnSuccess;
    } else {
        IOPMAssertionRelease(assertion);
        assertion = kIOPMNullAssertionID;
        taken = false;
    }
#else
    taken = n > 0;
#endif
}
}  // namespace

void KeepAwake::set(const std::string& who, bool on) {
    std::lock_guard<std::mutex> l(mu);
    if (on) holds[who] = 1;
    else holds.erase(who);
    apply();
}

KeepAwake::Scope::Scope(std::string who) : who_(std::move(who)) {
    std::lock_guard<std::mutex> l(mu);
    holds[who_]++;
    apply();
}
KeepAwake::Scope::~Scope() {
    std::lock_guard<std::mutex> l(mu);
    if (auto it = holds.find(who_); it != holds.end() && --it->second <= 0) holds.erase(it);
    apply();
}

bool KeepAwake::held() {
    std::lock_guard<std::mutex> l(mu);
    for (const auto& [who, k] : holds)
        if (k > 0) return true;
    return false;
}

bool KeepAwake::asserted() {
    std::lock_guard<std::mutex> l(mu);
#ifdef __APPLE__
    return taken;
#else
    return false;
#endif
}

}  // namespace bridge
