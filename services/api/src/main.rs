//! REST API (CD-94). For now: health with a database check, and schema
//! migrations from db/migrations, applied at start-up.

use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderValue, Method};
use axum::routing::get;
use axum::{Json, Router};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tower_http::cors::{AllowOrigin, CorsLayer};

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../db/migrations");

#[derive(Clone)]
struct AppState {
    db: Option<PgPool>,
}

async fn healthz(State(state): State<AppState>) -> Json<common::Health> {
    let mut health = common::Health::ok("api");
    if let Some(db) = &state.db {
        let ping = tokio::time::timeout(
            Duration::from_secs(2),
            sqlx::query_scalar::<_, i32>("select 1").fetch_one(db),
        )
        .await;
        health.db = Some(if matches!(ping, Ok(Ok(1))) {
            "ok"
        } else {
            "down"
        });
    }
    Json(health)
}

fn cors(origins: &str) -> CorsLayer {
    let list: Vec<HeaderValue> = origins
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    let allow = if list.is_empty() {
        AllowOrigin::any()
    } else {
        AllowOrigin::list(list)
    };
    CorsLayer::new()
        .allow_origin(allow)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
        ])
        .allow_headers([
            axum::http::header::CONTENT_TYPE,
            axum::http::header::AUTHORIZATION,
            axum::http::HeaderName::from_static("x-daw"), // CSRF header (CD-103)
        ])
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    common::init_tracing();

    let db = match std::env::var("DATABASE_URL") {
        Ok(url) => {
            // Our tables live in schema "daw", outside Supabase's public API.
            let pool = PgPoolOptions::new()
                .max_connections(5)
                .acquire_timeout(Duration::from_secs(5))
                .after_connect(|conn, _| {
                    Box::pin(async move {
                        sqlx::query("create schema if not exists daw")
                            .execute(&mut *conn)
                            .await?;
                        sqlx::query("set search_path = daw")
                            .execute(&mut *conn)
                            .await?;
                        Ok(())
                    })
                })
                .connect(&url)
                .await
                .expect("connect to DATABASE_URL");
            MIGRATOR.run(&pool).await.expect("run migrations");
            tracing::info!("migrations applied");
            Some(pool)
        }
        Err(_) => {
            tracing::warn!("DATABASE_URL not set; running without a database");
            None
        }
    };

    let app = Router::new()
        .route("/healthz", get(healthz))
        .with_state(AppState { db })
        .layer(cors(&std::env::var("ALLOWED_ORIGINS").unwrap_or_default()))
        .layer(tower_http::trace::TraceLayer::new_for_http());
    common::serve(app, 8081).await
}
