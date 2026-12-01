//! reqwest (ring) and tungstenite can pull in two rustls crypto providers;
//! rustls then refuses to pick one. Install ring once.

pub(crate) fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}
