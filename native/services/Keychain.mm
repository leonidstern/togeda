#include "Keychain.h"

#import <Foundation/Foundation.h>
#import <Security/Security.h>

namespace {

NSMutableDictionary* query(const std::string& service, const std::string& key) {
    return [@{
        (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService : [NSString stringWithUTF8String:service.c_str()] ?: @"Togeda",
        (__bridge id)kSecAttrAccount : [NSString stringWithUTF8String:key.c_str()] ?: @"",
    } mutableCopy];
}

}  // namespace

bridge::SecretStore macKeychain(const std::string& service) {
    bridge::SecretStore s;
    s.read = [service](const std::string& key) -> std::optional<std::string> {
        NSMutableDictionary* q = query(service, key);
        q[(__bridge id)kSecReturnData] = @YES;
        q[(__bridge id)kSecMatchLimit] = (__bridge id)kSecMatchLimitOne;
        CFTypeRef out = nullptr;
        if (SecItemCopyMatching((__bridge CFDictionaryRef)q, &out) != errSecSuccess || !out) return std::nullopt;
        NSData* d = (__bridge_transfer NSData*)out;
        return std::string(static_cast<const char*>(d.bytes), d.length);
    };
    s.write = [service](const std::string& key, const std::string* value) {
        NSMutableDictionary* q = query(service, key);
        if (!value) {
            const OSStatus st = SecItemDelete((__bridge CFDictionaryRef)q);
            return st == errSecSuccess || st == errSecItemNotFound;
        }
        NSData* d = [NSData dataWithBytes:value->data() length:value->size()];
        const OSStatus st = SecItemUpdate((__bridge CFDictionaryRef)q, (__bridge CFDictionaryRef) @{(__bridge id)kSecValueData : d});
        if (st == errSecSuccess) return true;
        if (st != errSecItemNotFound) return false;
        q[(__bridge id)kSecValueData] = d;
        // Readable after the first unlock (Togeda starts at login), never synced to other Macs.
        q[(__bridge id)kSecAttrAccessible] = (__bridge id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
        return SecItemAdd((__bridge CFDictionaryRef)q, nullptr) == errSecSuccess;
    };
    return s;
}
