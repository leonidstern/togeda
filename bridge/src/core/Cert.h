// TLS identity for wss://127.0.0.1. Safari blocks ws:// to loopback from an
// https page as mixed content (WebKit bug 171934), so the browser has to reach
// the bridge over TLS, and the certificate has to be trusted on this Mac.
//
// On first run the bridge makes its own certificate authority, signs one
// certificate for 127.0.0.1 and localhost with it, and then throws the
// authority's private key away: it is never written to disk, so nothing can
// ever sign another certificate with it (not the Dell/Zoom shipped-root
// mistake, security critique 4). The user trusts that authority from the
// app ("Trust for Safari"), which asks for their password. The certificate
// is renewed 30 days before it ends, with a new authority (the old key is
// gone): after a renewal "Trust for Safari" has to be done again.
#pragma once

#include <mbedtls/ctr_drbg.h>
#include <mbedtls/entropy.h>
#include <mbedtls/pk.h>
#include <mbedtls/x509_crt.h>

#include <memory>
#include <mutex>

#include "Util.h"

namespace bridge {

struct TlsIdentity {
    mbedtls_x509_crt chain;  // leaf, then the authority
    mbedtls_pk_context key;  // the leaf's key
    TlsIdentity();
    ~TlsIdentity();
    TlsIdentity(const TlsIdentity&) = delete;
    TlsIdentity& operator=(const TlsIdentity&) = delete;
};

// Random bytes for keys, tokens and pairing codes.
class Random {
public:
    Random();
    ~Random();
    // False when the generator isn't seeded or fails: `out` is then all zero and must not be used.
    bool fill(void* out, size_t n);
    mbedtls_ctr_drbg_context* drbg() { return &drbg_; }

private:
    mbedtls_entropy_context entropy_;
    mbedtls_ctr_drbg_context drbg_;
    std::mutex mutex_;
    bool ok_ = false;
};
Random& random();

// Loads the leaf from `dir` or makes a new one (also when it expires within
// 30 days). Files: ca.pem (public), cert.pem and key.pem (0600).
std::unique_ptr<TlsIdentity> loadOrCreateIdentity(const fs::path& dir, std::string& error);
fs::path authorityFile(const fs::path& dir);

// macOS: whether the system trusts our certificate for TLS, and adding the
// authority to the user's trust settings (macOS asks for the password).
bool identityTrusted(const fs::path& dir);
bool trustAuthority(const fs::path& dir, std::string& error);

}  // namespace bridge
