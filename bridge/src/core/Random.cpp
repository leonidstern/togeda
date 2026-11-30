#include "Random.h"

#include <cstring>

namespace bridge {

Random::Random() {
    mbedtls_entropy_init(&entropy_);
    mbedtls_ctr_drbg_init(&drbg_);
    const char* pers = "daw-bridge";
    ok_ = mbedtls_ctr_drbg_seed(&drbg_, mbedtls_entropy_func, &entropy_,
                                reinterpret_cast<const unsigned char*>(pers), strlen(pers)) == 0;
}
Random::~Random() {
    mbedtls_ctr_drbg_free(&drbg_);
    mbedtls_entropy_free(&entropy_);
}
bool Random::fill(void* out, size_t n) {
    std::lock_guard<std::mutex> lock(mutex_);
    if (ok_ && mbedtls_ctr_drbg_random(&drbg_, static_cast<unsigned char*>(out), n) == 0) return true;
    std::memset(out, 0, n);  // never half-random bytes that look good
    return false;
}
Random& random() {
    static Random r;
    return r;
}

}  // namespace bridge
