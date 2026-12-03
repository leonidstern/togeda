//! Shared start-up code for every service: logging, port, health route,
//! graceful shutdown. Each service has `GET /healthz` (CD-93).

pub mod auth;
#[cfg(feature = "history")]
pub mod comments;
#[cfg(feature = "history")]
pub mod history;
pub mod media;
pub mod store;
pub mod tokens;

use std::net::SocketAddr;

use axum::Router;
use serde::Serialize;

/// Git commit the image was built from, set by the Dockerfile.
pub const VERSION: &str = match option_env!("GIT_SHA") {
    Some(sha) => sha,
    None => "dev",
};

/// What the web page, the app (crates/sync `PROTOCOL`) and these services must
/// agree on. Bump all three (and `web/src/protocol.ts`) when an open page or a
/// running app can no longer work with the new services: the api then answers
/// 426 and pages show "Reload to keep working".
pub const PROTOCOL: u32 = 7;

/// The largest Loro update the api takes in one call (api docs.rs); clients
/// send a bigger history in pieces.
pub const MAX_UPDATE: usize = 1 << 20;

/// True when a page sent `v` (missing: a page from before PROTOCOL existed,
/// which is protocol 1) and it is older than these services.
pub fn page_too_old(v: Option<&str>) -> bool {
    v.map_or(1, |v| v.trim().parse().unwrap_or(1)) < PROTOCOL
}

#[derive(Serialize)]
pub struct Health {
    pub service: &'static str,
    pub version: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub db: Option<&'static str>,
}

impl Health {
    pub fn ok(service: &'static str) -> Self {
        Self {
            service,
            version: VERSION,
            db: None,
        }
    }
}

/// JSON logs in production (`LOG_FORMAT=json`), readable logs otherwise.
pub fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info,tower_http=info".into());
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    if std::env::var("LOG_FORMAT").as_deref() == Ok("json") {
        builder.json().init();
    } else {
        builder.init();
    }
}

/// Required environment variable, with a clear message when it is missing.
pub fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("missing environment variable {name}"))
}

/// Serves `app` on `0.0.0.0:$PORT` (Railway sets PORT) until SIGTERM or Ctrl-C.
pub async fn serve(app: Router, default_port: u16) -> std::io::Result<()> {
    let port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(default_port);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, version = VERSION, "listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("shutting down");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_older_than_the_protocol_are_turned_away() {
        assert!(!page_too_old(Some(&PROTOCOL.to_string())));
        assert!(!page_too_old(Some(&(PROTOCOL + 1).to_string())));
        // Before PROTOCOL existed, pages sent nothing or "1" (X-Daw).
        assert_eq!(page_too_old(None), PROTOCOL > 1);
        assert!(page_too_old(Some("0")));
    }
}
