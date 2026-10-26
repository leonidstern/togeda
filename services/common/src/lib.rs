//! Shared start-up code for every service: logging, port, health route,
//! graceful shutdown. Each service has `GET /healthz` (CD-93).

pub mod auth;
pub mod media;
pub mod tokens;

use std::net::SocketAddr;

use axum::Router;
use serde::Serialize;

/// Git commit the image was built from, set by the Dockerfile.
pub const VERSION: &str = match option_env!("GIT_SHA") {
    Some(sha) => sha,
    None => "dev",
};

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
