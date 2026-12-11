#include "SecretService.h"

#include <dlfcn.h>

#include <cstring>
#include <mutex>

namespace bridge {

namespace {

// libsecret's own types, as its headers declare them (a stable ABI since 0.7): only these are used, so Togeda builds
// without libsecret's headers and runs without the library.
struct GError {
    unsigned domain;
    int code;
    char* message;
};
enum SchemaFlags { SCHEMA_NONE = 0 };
enum AttrType { ATTR_STRING = 0 };
struct SchemaAttribute {
    const char* name;
    AttrType type;
};
struct Schema {
    const char* name;
    SchemaFlags flags;
    SchemaAttribute attributes[32];
    int reserved;
    void* reserved1;
    void* reserved2;
    void* reserved3;
    void* reserved4;
    void* reserved5;
    void* reserved6;
    void* reserved7;
};

using StoreFn = int (*)(const Schema*, const char* collection, const char* label, const char* password, void* cancellable,
                        GError** error, ...);
using LookupFn = char* (*)(const Schema*, void* cancellable, GError** error, ...);
using ClearFn = int (*)(const Schema*, void* cancellable, GError** error, ...);
using FreeFn = void (*)(char*);
using ErrorFreeFn = void (*)(GError*);

struct Lib {
    StoreFn store = nullptr;
    LookupFn lookup = nullptr;
    ClearFn clear = nullptr;
    FreeFn freePassword = nullptr;
    ErrorFreeFn freeError = nullptr;
    bool ok() const { return store && lookup && clear && freePassword && freeError; }
};

const Lib& lib() {
    static Lib l;
    static std::once_flag once;
    std::call_once(once, [] {
        void* h = dlopen("libsecret-1.so.0", RTLD_NOW | RTLD_LOCAL);
        if (!h) return;
        l.store = reinterpret_cast<StoreFn>(dlsym(h, "secret_password_store_sync"));
        l.lookup = reinterpret_cast<LookupFn>(dlsym(h, "secret_password_lookup_sync"));
        l.clear = reinterpret_cast<ClearFn>(dlsym(h, "secret_password_clear_sync"));
        l.freePassword = reinterpret_cast<FreeFn>(dlsym(h, "secret_password_free"));
        l.freeError = reinterpret_cast<ErrorFreeFn>(dlsym(h, "g_error_free"));  // glib, loaded with libsecret
    });
    return l;
}

// One schema for every key, so the keyring lists them as Togeda's.
const Schema* schema() {
    static const Schema s = [] {
        Schema x{};
        x.name = "app.togeda.Secret";
        x.flags = SCHEMA_NONE;
        x.attributes[0] = {"service", ATTR_STRING};
        x.attributes[1] = {"key", ATTR_STRING};
        return x;
    }();
    return &s;
}

// The keyring wants text: a value with a NUL byte or that isn't UTF-8 stays in the file.
bool keyringText(const std::string& v) {
    if (v.find('\0') != std::string::npos) return false;
    for (size_t i = 0; i < v.size();) {
        const unsigned char c = static_cast<unsigned char>(v[i]);
        const size_t n = c < 0x80 ? 1 : (c >> 5) == 6 ? 2 : (c >> 4) == 14 ? 3 : (c >> 3) == 30 ? 4 : 0;
        if (n == 0 || i + n > v.size()) return false;
        for (size_t k = 1; k < n; k++)
            if ((static_cast<unsigned char>(v[i + k]) >> 6) != 2) return false;
        i += n;
    }
    return true;
}

}  // namespace

SecretStore secretService(const std::string& service) {
    SecretStore s;
    if (!lib().ok()) return s;
    s.read = [service](const std::string& key) -> std::optional<std::string> {
        const Lib& l = lib();
        GError* err = nullptr;
        char* got = l.lookup(schema(), nullptr, &err, "service", service.c_str(), "key", key.c_str(), static_cast<const char*>(nullptr));
        if (err) l.freeError(err);
        if (!got) return std::nullopt;
        std::string v(got);
        l.freePassword(got);
        return v;
    };
    s.write = [service](const std::string& key, const std::string* value) {
        const Lib& l = lib();
        GError* err = nullptr;
        bool ok;
        if (!value) {
            // Nothing there to clear is fine too (false without an error).
            l.clear(schema(), nullptr, &err, "service", service.c_str(), "key", key.c_str(), static_cast<const char*>(nullptr));
            ok = !err;
        } else {
            if (!keyringText(*value)) return false;
            const std::string label = "Togeda: " + key;
            ok = l.store(schema(), nullptr, label.c_str(), value->c_str(), nullptr, &err, "service", service.c_str(), "key",
                         key.c_str(), static_cast<const char*>(nullptr)) != 0 &&
                 !err;
        }
        if (err) l.freeError(err);
        return ok;
    };
    return s;
}

}  // namespace bridge
