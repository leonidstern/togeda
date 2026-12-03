//! REST API (CD-94). Health with a database check, schema migrations from
//! db/migrations applied at start-up, the audio blob and library endpoints (blobs.rs),
//! projects, people, share links and versions (projects.rs), the project and
//! comments docs (docs.rs), Session
//! rooms connected to a project (apps.rs), plug-in settings in the
//! bucket (fxstates.rs), review links for people outside the project
//! (reviews.rs) and albums sent for review (albums.rs), the waitlist (waitlist.rs), beta feedback
//! (feedback.rs), rack and plug-in presets (presets.rs) and what a link
//! shows when pasted in a chat app (links.rs).

mod albums;
mod apps;
mod blobs;
mod docs;
mod feedback;
mod fxstates;
mod links;
mod presets;
mod projects;
mod reviews;
mod waitlist;

use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::http::{HeaderValue, Method};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tower_http::cors::{AllowOrigin, CorsLayer};

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../db/migrations");

#[derive(Clone)]
pub struct AppState {
    db: Option<PgPool>,
    auth: Arc<common::auth::Auth>,
    /// Shared with the media edge (tokens.rs); None turns the blob routes off.
    media_secret: Option<String>,
    /// Packed history and plug-in settings (common::store); None in local dev.
    store: Option<common::store::Store>,
    /// Who may make projects of their own (waitlist.rs).
    gate: Arc<waitlist::Gate>,
    /// Project and comments docs held open (docs.rs).
    docs: Arc<docs::Docs>,
}

impl AppState {
    fn db(&self) -> Result<&PgPool, blobs::ApiError> {
        self.db.as_ref().ok_or(blobs::ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "no database",
        ))
    }

    fn store(&self) -> Result<&common::store::Store, blobs::ApiError> {
        self.store.as_ref().ok_or(blobs::ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "storage not configured",
        ))
    }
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

/// The web page sends its protocol in `X-Daw` (also the CSRF header, CD-103).
/// A page older than these services gets 426 and shows "Reload to keep
/// working". Callers without the header (the Session app) are not pages.
async fn page_version(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if let Some(v) = req.headers().get("x-daw") {
        if common::page_too_old(Some(v.to_str().unwrap_or(""))) {
            let body = Json(serde_json::json!({ "error": "reload", "protocol": common::PROTOCOL }));
            return (StatusCode::UPGRADE_REQUIRED, body).into_response();
        }
    }
    next.run(req).await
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
            axum::http::HeaderName::from_static("x-dev-user"), // dev sign-in only
            axum::http::HeaderName::from_static("x-share-link"), // CD-89
        ])
        // The snapshot's seq, where a page's polling starts (docs.rs).
        .expose_headers([axum::http::HeaderName::from_static("x-seq")])
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    common::init_tracing();

    let db = match std::env::var("DATABASE_URL") {
        Ok(url) => {
            // Our tables live in schema "daw", outside Supabase's public API.
            let pool = PgPoolOptions::new()
                .max_connections(10)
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

    let media_secret = std::env::var("MEDIA_TOKEN_SECRET")
        .ok()
        .filter(|s| !s.is_empty());
    if media_secret.is_none() {
        tracing::warn!("MEDIA_TOKEN_SECRET not set; blob routes answer 503");
    }
    let store = common::store::Store::from_env();
    if store.is_none() {
        tracing::warn!("MEDIA_EDGE_URL not set; plug-in settings stay in the project");
    }
    let auth = common::auth::Auth::from_env();
    let gate = waitlist::Gate::from_env(auth.is_dev());
    let state = AppState {
        db,
        auth: Arc::new(auth),
        media_secret,
        store,
        gate: Arc::new(gate),
        docs: Arc::new(docs::Docs::new(common::history::PACK_ROWS)),
    };
    common::serve(app(state), 8081).await
}

/// Every route (tests build the same app over a test database).
fn app(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/v1/blobs/check", post(blobs::check))
        .route("/v1/blobs/{hash}/complete", post(blobs::complete))
        .route("/v1/blobs/tokens", post(blobs::download_tokens))
        .route("/v1/blobs/status", post(blobs::status))
        .route("/v1/blobs/adopt", post(blobs::adopt))
        .route("/v1/library", get(blobs::library))
        .route("/v1/presets", get(presets::list).post(presets::create))
        .route(
            "/v1/presets/{id}",
            get(presets::get)
                .put(presets::replace)
                .patch(presets::rename)
                .delete(presets::delete)
                .layer(axum::extract::DefaultBodyLimit::max(2 * presets::BODY_MAX)),
        )
        .route(
            "/v1/presets/states/{hash}",
            get(presets::get_state)
                .put(presets::put_state)
                .layer(axum::extract::DefaultBodyLimit::max(presets::STATE_MAX)),
        )
        .route("/v1/apps/code", post(apps::code))
        .route("/v1/apps/token", post(apps::token))
        .route("/v1/apps/me", get(apps::me).delete(apps::disconnect_me))
        .route("/v1/apps/jam", post(apps::jam))
        .route("/v1/me", get(projects::me).patch(projects::patch_me))
        .route("/v1/waitlist", get(waitlist::list))
        .route("/v1/waitlist/let-in", post(waitlist::let_in))
        .route("/v1/waitlist/remove", post(waitlist::remove))
        .route("/v1/feedback", get(feedback::list).post(feedback::create))
        .route("/v1/feedback/done", post(feedback::done))
        .route("/v1/feedback/{id}/voice", get(feedback::voice))
        .route("/v1/projects", get(projects::list).post(projects::create))
        .route(
            "/v1/projects/{id}",
            get(projects::get).patch(projects::patch),
        )
        .route("/v1/projects/{id}/members", post(projects::add_member))
        .route(
            "/v1/projects/{id}/members/{user}",
            patch(projects::patch_member).delete(projects::remove_member),
        )
        .route(
            "/v1/projects/{id}/invites/{email}",
            axum::routing::delete(projects::remove_invite),
        )
        .route(
            "/v1/projects/{id}/link",
            axum::routing::put(projects::put_link),
        )
        .route("/v1/projects/{id}/link/reset", post(projects::reset_link))
        .route(
            "/v1/projects/{id}/stop-sharing",
            post(projects::stop_sharing),
        )
        .route(
            "/v1/projects/{id}/comment-reads",
            get(projects::comment_reads).put(projects::put_comment_reads),
        )
        .route(
            "/v1/projects/{id}/versions",
            get(projects::versions).post(projects::create_version),
        )
        .route(
            "/v1/projects/{id}/versions/{v}",
            axum::routing::patch(projects::rename_version).delete(projects::delete_version),
        )
        .route(
            "/v1/projects/{id}/versions/{v}/snapshot",
            get(projects::version_snapshot),
        )
        .route(
            "/v1/projects/{id}/snapshot",
            get(projects::current_snapshot),
        )
        .route(
            "/v1/projects/{id}/docs/{doc}/updates",
            get(docs::pull)
                .post(docs::push)
                .layer(axum::extract::DefaultBodyLimit::max(
                    common::MAX_UPDATE + 1024,
                )),
        )
        .route(
            "/v1/projects/{id}/fx-states/{hash}",
            get(fxstates::get)
                .put(fxstates::put)
                .layer(axum::extract::DefaultBodyLimit::max(fxstates::MAX_BYTES)),
        )
        .route(
            "/v1/projects/{id}/reviews",
            get(reviews::list).post(reviews::create),
        )
        .route("/v1/projects/{id}/mix", get(reviews::newest_mix))
        .route(
            "/v1/projects/{id}/versions/{v}/mix",
            axum::routing::put(reviews::put_version_mix),
        )
        .route(
            "/v1/projects/{id}/reviewers/{rid}",
            patch(reviews::patch_reviewer),
        )
        .route(
            "/v1/projects/{id}/reviews/{rv}/comments",
            post(reviews::reply),
        )
        .route(
            "/v1/projects/{id}/reviews/{rv}/reviewers",
            post(reviews::add_reviewers),
        )
        .route(
            "/v1/projects/{id}/review-comments/{cid}",
            patch(reviews::patch_comment),
        )
        .route("/v1/links/{code}", get(links::open))
        .route("/v1/links/{code}/card.png", get(links::card))
        .route(
            "/v1/projects/{id}/card",
            axum::routing::put(links::put_card)
                .layer(axum::extract::DefaultBodyLimit::max(links::CARD_MAX)),
        )
        .route(
            "/v1/projects/{id}/reviews/{rv}/card",
            axum::routing::put(links::put_review_card)
                .layer(axum::extract::DefaultBodyLimit::max(links::CARD_MAX)),
        )
        .route(
            "/v1/projects/{id}/reviews/{rv}/cover",
            get(links::team_cover)
                .put(links::put_review_cover)
                .layer(axum::extract::DefaultBodyLimit::max(links::COVER_MAX)),
        )
        .route("/v1/review/{token}/cover", get(links::review_cover))
        .route("/v1/albums", get(albums::list).post(albums::create))
        .route(
            "/v1/albums/{id}",
            patch(albums::patch).delete(albums::delete),
        )
        .route(
            "/v1/albums/{id}/reviews",
            get(albums::reviews).post(albums::send),
        )
        .route(
            "/v1/albums/{id}/reviews/{ar}/cover",
            get(albums::team_cover)
                .put(albums::put_cover)
                .layer(axum::extract::DefaultBodyLimit::max(albums::COVER_MAX)),
        )
        .route("/v1/albums/{id}/reviews/{ar}/comments", post(albums::reply))
        .route(
            "/v1/albums/{id}/reviewers/{rid}",
            patch(albums::patch_reviewer),
        )
        .route(
            "/v1/albums/{id}/comments/{cid}",
            patch(albums::patch_comment),
        )
        .route("/v1/album/{code}", get(albums::view))
        .route("/v1/album/{code}/comments", post(albums::comment))
        .route("/v1/album/{code}/cover", get(albums::cover))
        .route("/v1/review/{token}/card", get(links::review_info))
        .route("/v1/review/{token}/card.png", get(links::review_card))
        .route("/v1/review/{token}", get(reviews::view))
        .route("/v1/review/{token}/comments", post(reviews::comment))
        .route("/v1/review/{token}/voice", post(reviews::voice))
        .route("/v1/review/{token}/voice/{hash}", get(reviews::voice_state))
        .route(
            "/v1/review/{token}/voice/{hash}/complete",
            post(reviews::voice_complete),
        )
        .with_state(state)
        .layer(axum::middleware::from_fn(page_version))
        .layer(cors(&std::env::var("ALLOWED_ORIGINS").unwrap_or_default()))
        .layer(tower_http::trace::TraceLayer::new_for_http())
}
