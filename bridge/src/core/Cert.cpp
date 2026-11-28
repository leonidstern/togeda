#include "Cert.h"

#include <mbedtls/oid.h>
#include <mbedtls/x509_crt.h>
#include <psa/crypto.h>

#include <cstring>
#include <ctime>
#include <string>

namespace bridge {

TlsIdentity::TlsIdentity() {
    mbedtls_x509_crt_init(&chain);
    mbedtls_pk_init(&key);
}
TlsIdentity::~TlsIdentity() {
    mbedtls_x509_crt_free(&chain);
    mbedtls_pk_free(&key);
}

Random::Random() {
    const bool psa = psa_crypto_init() == PSA_SUCCESS;  // TLS 1.3 runs on PSA
    mbedtls_entropy_init(&entropy_);
    mbedtls_ctr_drbg_init(&drbg_);
    const char* pers = "daw-bridge";
    const int seeded = mbedtls_ctr_drbg_seed(&drbg_, mbedtls_entropy_func, &entropy_,
                                             reinterpret_cast<const unsigned char*>(pers), strlen(pers));
    ok_ = psa && seeded == 0;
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

namespace {

int rng(void* p, unsigned char* out, size_t n) {
    return static_cast<Random*>(p)->fill(out, n) ? 0 : MBEDTLS_ERR_CTR_DRBG_ENTROPY_SOURCE_FAILED;
}

std::string stamp(std::time_t t) {
    std::tm tm{};
#ifdef _WIN32
    gmtime_s(&tm, &t);
#else
    gmtime_r(&t, &tm);
#endif
    char buf[16];
    std::strftime(buf, sizeof buf, "%Y%m%d%H%M%S", &tm);
    return buf;
}

bool makeKey(mbedtls_pk_context& key) {
    if (mbedtls_pk_setup(&key, mbedtls_pk_info_from_type(MBEDTLS_PK_ECKEY)) != 0) return false;
    return mbedtls_ecp_gen_key(MBEDTLS_ECP_DP_SECP256R1, mbedtls_pk_ec(key), rng, &random()) == 0;
}

std::string pemOf(mbedtls_x509write_cert& w) {
    std::string out(8192, '\0');
    if (mbedtls_x509write_crt_pem(&w, reinterpret_cast<unsigned char*>(out.data()), out.size(), rng,
                                  &random()) != 0)
        return {};
    out.resize(strlen(out.c_str()));
    return out;
}

bool serial(mbedtls_x509write_cert& w) {
    unsigned char s[16];
    if (!random().fill(s, sizeof s)) return false;
    // Positive, and no leading zero byte: DER integers must be minimal, and
    // OpenSSL (Node, Chrome on Linux) refuses a certificate whose serial isn't.
    s[0] = (s[0] & 0x7f) | 0x40;
    return mbedtls_x509write_crt_set_serial_raw(&w, s, sizeof s) == 0;
}

// Makes ca.pem, cert.pem (leaf + authority) and key.pem (leaf key).
bool create(const fs::path& dir, std::string& error) {
    mbedtls_pk_context caKey, leafKey;
    mbedtls_pk_init(&caKey);
    mbedtls_pk_init(&leafKey);
    mbedtls_x509write_cert ca, leaf;
    mbedtls_x509write_crt_init(&ca);
    mbedtls_x509write_crt_init(&leaf);
    bool ok = false;
    std::string caPem, leafPem;
    const std::time_t now = std::time(nullptr);
    const std::string caName =
        "CN=Togeda Bridge local authority " + stamp(now).substr(0, 8) + ",O=Togeda Bridge";
    do {
        if (!makeKey(caKey) || !makeKey(leafKey)) { error = "key generation failed"; break; }

        // Authority: lives 10 years, may sign exactly one level below it.
        mbedtls_x509write_crt_set_version(&ca, MBEDTLS_X509_CRT_VERSION_3);
        mbedtls_x509write_crt_set_md_alg(&ca, MBEDTLS_MD_SHA256);
        mbedtls_x509write_crt_set_subject_key(&ca, &caKey);
        mbedtls_x509write_crt_set_issuer_key(&ca, &caKey);
        mbedtls_x509write_crt_set_subject_name(&ca, caName.c_str());
        mbedtls_x509write_crt_set_issuer_name(&ca, caName.c_str());
        if (!serial(ca)) { error = "no random numbers for the authority"; break; }
        mbedtls_x509write_crt_set_validity(&ca, stamp(now - 3600).c_str(),
                                           stamp(now + 3650LL * 86400).c_str());
        mbedtls_x509write_crt_set_basic_constraints(&ca, 1, 0);
        mbedtls_x509write_crt_set_key_usage(&ca, MBEDTLS_X509_KU_KEY_CERT_SIGN | MBEDTLS_X509_KU_CRL_SIGN);
        mbedtls_x509write_crt_set_subject_key_identifier(&ca);
        caPem = pemOf(ca);
        if (caPem.empty()) { error = "authority certificate failed"; break; }

        // Leaf: 800 days (Apple's limit for TLS server certificates is 825).
        mbedtls_x509write_crt_set_version(&leaf, MBEDTLS_X509_CRT_VERSION_3);
        mbedtls_x509write_crt_set_md_alg(&leaf, MBEDTLS_MD_SHA256);
        mbedtls_x509write_crt_set_subject_key(&leaf, &leafKey);
        mbedtls_x509write_crt_set_issuer_key(&leaf, &caKey);
        mbedtls_x509write_crt_set_subject_name(&leaf, "CN=127.0.0.1,O=Togeda Bridge");
        mbedtls_x509write_crt_set_issuer_name(&leaf, caName.c_str());
        if (!serial(leaf)) { error = "no random numbers for the certificate"; break; }
        mbedtls_x509write_crt_set_validity(&leaf, stamp(now - 3600).c_str(),
                                           stamp(now + 800LL * 86400).c_str());
        mbedtls_x509write_crt_set_basic_constraints(&leaf, 0, -1);
        mbedtls_x509write_crt_set_key_usage(&leaf, MBEDTLS_X509_KU_DIGITAL_SIGNATURE);
        mbedtls_x509write_crt_set_subject_key_identifier(&leaf);
        mbedtls_x509write_crt_set_authority_key_identifier(&leaf);
        mbedtls_asn1_sequence eku{};
        eku.buf.tag = MBEDTLS_ASN1_OID;
        eku.buf.p = (unsigned char*)MBEDTLS_OID_SERVER_AUTH;
        eku.buf.len = MBEDTLS_OID_SIZE(MBEDTLS_OID_SERVER_AUTH);
        mbedtls_x509write_crt_set_ext_key_usage(&leaf, &eku);
        static unsigned char ip[4] = {127, 0, 0, 1};
        static char host[] = "localhost";
        mbedtls_x509_san_list sanIp{}, sanDns{};
        sanDns.node.type = MBEDTLS_X509_SAN_DNS_NAME;
        sanDns.node.san.unstructured_name.p = reinterpret_cast<unsigned char*>(host);
        sanDns.node.san.unstructured_name.len = strlen(host);
        sanIp.node.type = MBEDTLS_X509_SAN_IP_ADDRESS;
        sanIp.node.san.unstructured_name.p = ip;
        sanIp.node.san.unstructured_name.len = 4;
        sanIp.next = &sanDns;
        // Without both names Safari would refuse the certificate, and load() would keep reusing it.
        if (mbedtls_x509write_crt_set_subject_alternative_name(&leaf, &sanIp) != 0) { error = "certificate names failed"; break; }
        leafPem = pemOf(leaf);
        if (leafPem.empty()) { error = "certificate failed"; break; }

        unsigned char keyPem[2048] = {};
        if (mbedtls_pk_write_key_pem(&leafKey, keyPem, sizeof keyPem) != 0) { error = "key export failed"; break; }

        ok = writeFile(dir / "key.pem", reinterpret_cast<const char*>(keyPem), true) &&
             writeFile(dir / "cert.pem", leafPem + caPem) && writeFile(authorityFile(dir), caPem);
        if (!ok) error = "can't write the certificate files";
    } while (false);
    // The authority's key dies here: it is never stored.
    mbedtls_x509write_crt_free(&ca);
    mbedtls_x509write_crt_free(&leaf);
    mbedtls_pk_free(&caKey);
    mbedtls_pk_free(&leafKey);
    return ok;
}

bool expiresSoon(const mbedtls_x509_crt& crt) {
    const auto& t = crt.valid_to;
    std::tm tm{};
    tm.tm_year = t.year - 1900;
    tm.tm_mon = t.mon - 1;
    tm.tm_mday = t.day;
    tm.tm_hour = t.hour;
#ifdef _WIN32
    return _mkgmtime(&tm) - std::time(nullptr) < 30 * 86400;
#else
    return timegm(&tm) - std::time(nullptr) < 30 * 86400;
#endif
}

// ca.pem is the authority part of cert.pem (the leaf, then the authority). If it is missing or differs
// (its write failed after the others went through), it is written again from the saved chain, so the
// trust step has the authority this certificate was signed by.
bool restoreAuthority(const fs::path& dir) {
    const std::string chain = readFile(dir / "cert.pem");
    static const std::string begin = "-----BEGIN CERTIFICATE-----";
    const size_t first = chain.find(begin);
    const size_t second = first == std::string::npos ? std::string::npos : chain.find(begin, first + begin.size());
    if (second == std::string::npos) return false;
    const std::string authority = chain.substr(second);
    if (readFile(authorityFile(dir)) == authority) return true;
    return writeFile(authorityFile(dir), authority);
}

bool load(const fs::path& dir, TlsIdentity& id) {
    if (mbedtls_x509_crt_parse_file(&id.chain, (dir / "cert.pem").string().c_str()) != 0) return false;
    if (mbedtls_pk_parse_keyfile(&id.key, (dir / "key.pem").string().c_str(), nullptr, rng, &random()) != 0) return false;
    // A certificate with another key (key.pem was made again, the certificate could not be written)
    // can't serve TLS: make both again.
    if (mbedtls_pk_check_pair(&id.chain.pk, &id.key, rng, &random()) != 0) return false;
    if (expiresSoon(id.chain)) return false;
    return restoreAuthority(dir);
}


}  // namespace

fs::path authorityFile(const fs::path& dir) { return dir / "ca.pem"; }

std::unique_ptr<TlsIdentity> loadOrCreateIdentity(const fs::path& dir, std::string& error) {
    auto id = std::make_unique<TlsIdentity>();
    if (load(dir, *id)) return id;
    if (!create(dir, error)) return nullptr;
    id = std::make_unique<TlsIdentity>();
    if (!load(dir, *id)) {
        error = "can't read the new certificate";
        return nullptr;
    }
    return id;
}

bool identityTrusted(const fs::path& dir) {
#ifdef __APPLE__
    return runProcess({"/usr/bin/security", "verify-cert", "-q", "-L", "-p", "ssl", "-s", "127.0.0.1", "-c",
                       (dir / "cert.pem").string()},
                      10000) == 0;
#else
    (void)dir;
    return false;
#endif
}

bool trustAuthority(const fs::path& dir, std::string& error) {
#ifdef __APPLE__
    const char* home = getenv("HOME");
    const fs::path keychain = fs::path(home ? home : "") / "Library/Keychains/login.keychain-db";
    const int rc = runProcess({"/usr/bin/security", "add-trusted-cert", "-r", "trustRoot", "-p", "ssl", "-k",
                               keychain.string(), authorityFile(dir).string()},
                              180000);
    if (rc != 0) error = "macOS did not add the certificate (cancelled?)";
    return rc == 0;
#else
    (void)dir;
    error = "Trusting the certificate is only built for macOS so far.";
    return false;
#endif
}

}  // namespace bridge
