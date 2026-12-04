pub mod auth;
pub mod error;
pub mod routes;
pub mod state;

use axum::Router;
use axum::http::{HeaderValue, Method, header};
use axum::routing::{delete, get, post};
use tower_http::cors::{AllowHeaders, AllowMethods, AllowOrigin, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;
use tracing::warn;

use crate::state::AppState;

pub fn build_cors_layer(origins: &[String]) -> CorsLayer {
    let parsed: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|origin| {
            let trimmed = origin.trim();
            if trimmed.is_empty() || trimmed == "*" {
                if trimmed == "*" {
                    warn!("ignoring wildcard '*' CORS origin; specify explicit origins instead");
                }
                return None;
            }
            HeaderValue::from_str(trimmed).ok()
        })
        .collect();

    if parsed.is_empty() {
        return CorsLayer::new();
    }

    CorsLayer::new()
        .allow_origin(AllowOrigin::list(parsed))
        .allow_methods(AllowMethods::list([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ]))
        .allow_headers(AllowHeaders::list([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ACCEPT,
        ]))
        .allow_credentials(true)
}

pub fn build_router(state: AppState, cors_origins: &[String]) -> Router {
    let cors = build_cors_layer(cors_origins);

    Router::new()
        .route("/healthz", get(routes::system::healthz))
        .route("/readyz", get(routes::system::readyz))
        .route("/metrics", get(routes::system::metrics_endpoint))
        .route("/api/v1/health", get(routes::system::health))
        .route("/api/v1/overview", get(routes::system::overview))
        .route("/api/v1/logs", get(routes::system::logs))
        .route("/api/v1/auth/login", post(routes::auth::login))
        .route("/api/v1/auth/logout", post(routes::auth::logout))
        .route("/api/v1/auth/me", get(routes::auth::me))
        .route(
            "/api/v1/auth/tokens",
            get(routes::auth::list_tokens).post(routes::auth::create_token),
        )
        .route(
            "/api/v1/auth/tokens/{id}",
            delete(routes::auth::delete_token),
        )
        .route("/api/v1/auth/oidc/config", get(routes::auth::oidc_config))
        .route("/api/v1/auth/oidc/login", get(routes::auth::oidc_login))
        .route(
            "/api/v1/auth/oidc/callback",
            get(routes::auth::oidc_callback),
        )
        .route("/api/v1/areas", get(routes::devices::list_areas))
        .route("/api/v1/devices", get(routes::devices::list_devices))
        .route("/api/v1/entities", get(routes::devices::list_entities))
        .route(
            "/api/v1/entities/{id}/command",
            post(routes::devices::command_entity),
        )
        .route(
            "/api/v1/entities/{id}/history",
            get(routes::devices::entity_history),
        )
        .route(
            "/api/v1/automations",
            get(routes::automations::list_automations),
        )
        .route(
            "/api/v1/automations/{id}/toggle",
            post(routes::automations::toggle_automation),
        )
        .route(
            "/api/v1/automations/{id}/trigger",
            post(routes::automations::trigger_automation),
        )
        .route(
            "/api/v1/automations/runs",
            get(routes::automations::list_runs),
        )
        .route("/api/v1/scenes", get(routes::automations::list_scenes))
        .route(
            "/api/v1/scenes/{id}/activate",
            post(routes::automations::activate_scene),
        )
        .route(
            "/api/v1/config/{name}",
            get(routes::automations::get_config_yaml).put(routes::automations::put_config_yaml),
        )
        .route("/api/v1/bridges", get(routes::bridges::list_bridges))
        .route(
            "/api/v1/bridges/{id}/pair",
            post(routes::bridges::pair_bridge),
        )
        .route("/api/v1/topology", get(routes::bridges::get_topology))
        .route("/api/v1/ws", get(routes::ws::ws_handler))
        .with_state(state)
        .layer(cors)
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("same-origin"),
        ))
        .layer(TraceLayer::new_for_http())
}
