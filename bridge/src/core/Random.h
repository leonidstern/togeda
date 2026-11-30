// Random bytes for tokens and pairing codes (Mbed TLS's CTR-DRBG seeded from
// the system's entropy).
#pragma once

#include <mbedtls/ctr_drbg.h>
#include <mbedtls/entropy.h>

#include <cstddef>
#include <mutex>

namespace bridge {

class Random {
public:
    Random();
    ~Random();
    // False when the generator isn't seeded or fails: `out` is then all zero and must not be used.
    bool fill(void* out, size_t n);

private:
    mbedtls_entropy_context entropy_;
    mbedtls_ctr_drbg_context drbg_;
    std::mutex mutex_;
    bool ok_ = false;
};
Random& random();

}  // namespace bridge
