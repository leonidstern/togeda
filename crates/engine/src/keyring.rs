//! The sign-in session in the desktop's keyring on Linux (the engine's SecretStore, togeda_engine.h `secret_read`):
//! the Secret Service that GNOME Keyring and KWallet answer, through keyring-core and its zbus store (all Rust, MIT
//! or Apache). One secret per key under the service "Togeda". Without a keyring the engine keeps it in the 0600 file.
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::Arc;

use keyring_core::{CredentialStore, Entry, Error};

pub struct Keyring {
    store: Arc<CredentialStore>,
    service: String,
}

impl Keyring {
    /// None when no keyring answers on the session bus.
    pub fn open(service: &str) -> Option<Keyring> {
        let store: Arc<CredentialStore> = zbus_secret_service_keyring_store::Store::new().ok()?;
        Some(Keyring { store, service: service.into() })
    }

    fn entry(&self, key: &str) -> Option<Entry> {
        Entry::new_in_store(&self.store, &self.service, key).ok()
    }

    pub fn read(&self, key: &str) -> Option<Vec<u8>> {
        self.entry(key)?.get_secret().ok()
    }

    /// None deletes it (a key that isn't there counts as deleted). False: it stays in the file.
    pub fn write(&self, key: &str, value: Option<&[u8]>) -> bool {
        let Some(entry) = self.entry(key) else { return false };
        match value {
            Some(v) => entry.set_secret(v).is_ok(),
            None => matches!(entry.delete_credential(), Ok(()) | Err(Error::NoEntry)),
        }
    }
}

pub(crate) type Put = unsafe extern "C" fn(to: *mut c_void, data: *const u8, len: usize);

pub(crate) unsafe extern "C" fn read(ctx: *mut c_void, key: *const c_char, put: Option<Put>, to: *mut c_void) -> c_int {
    let (Some(put), Ok(key)) = (put, CStr::from_ptr(key).to_str()) else { return 0 };
    match (*(ctx as *const Keyring)).read(key) {
        Some(v) => {
            put(to, v.as_ptr(), v.len());
            1
        }
        None => 0,
    }
}

pub(crate) unsafe extern "C" fn write(ctx: *mut c_void, key: *const c_char, value: *const u8, len: usize) -> c_int {
    let Ok(key) = CStr::from_ptr(key).to_str() else { return 0 };
    let value = (!value.is_null()).then(|| std::slice::from_raw_parts(value, len));
    (*(ctx as *const Keyring)).write(key, value) as c_int
}

#[cfg(test)]
mod tests {
    use super::Keyring;

    // Needs a keyring on the session bus (Linux CI images have none: it says so and passes).
    #[test]
    fn keeps_and_forgets_a_secret() {
        let Some(k) = Keyring::open("Togeda Test") else { return eprintln!("skip: no keyring answers") };
        let key = format!("sb-test-auth-token-{}", std::process::id());
        let v1 = r#"{"access_token":"a.b.c","user":"Zoë"}"#.as_bytes();
        if !k.write(&key, Some(v1)) {
            return eprintln!("skip: the keyring is locked");
        }
        assert_eq!(k.read(&key).as_deref(), Some(v1));
        assert!(k.write(&key, Some(b"second")));
        assert_eq!(k.read(&key).as_deref(), Some(&b"second"[..]));
        assert!(k.write(&key, None));
        assert_eq!(k.read(&key), None);
        assert!(k.write(&key, None), "deleting what isn't there");
    }
}
