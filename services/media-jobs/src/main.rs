//! Media jobs (CD-79): verify uploaded audio, then build peaks and Opus
//! proxies with the native engine build. Only the health route for now.

use axum::routing::get;
use axum::{Json, Router};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    common::init_tracing();
    let app = Router::new().route(
        "/healthz",
        get(|| async { Json(common::Health::ok("media-jobs")) }),
    );
    common::serve(app, 8082).await
}
