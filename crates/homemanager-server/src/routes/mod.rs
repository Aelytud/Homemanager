pub mod automations;
pub mod bridges;
pub mod devices;
pub mod system;
pub mod tokens;
pub mod ws;

use axum::Router;
use axum::routing::{delete, get, post};

use crate::state::AppState;

/// Builds the API router (wrap it with `Auth::install` and serve it with `kronos_http::Server`).
/// Every handler requires a signed-in user; editing the home files and pairing need `admin`.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/instance", get(system::instance))
        .route("/api/v1/overview", get(system::overview))
        .route("/api/v1/logs", get(system::logs))
        .route(
            "/api/v1/tokens",
            get(tokens::list_tokens).post(tokens::create_token),
        )
        .route("/api/v1/tokens/{id}", delete(tokens::delete_token))
        .route("/api/v1/areas", get(devices::list_areas))
        .route("/api/v1/devices", get(devices::list_devices))
        .route("/api/v1/entities", get(devices::list_entities))
        .route(
            "/api/v1/entities/{id}/command",
            post(devices::command_entity),
        )
        .route(
            "/api/v1/entities/{id}/history",
            get(devices::entity_history),
        )
        .route("/api/v1/automations", get(automations::list_automations))
        .route(
            "/api/v1/automations/{id}/toggle",
            post(automations::toggle_automation),
        )
        .route(
            "/api/v1/automations/{id}/trigger",
            post(automations::trigger_automation),
        )
        .route("/api/v1/automations/runs", get(automations::list_runs))
        .route("/api/v1/scenes", get(automations::list_scenes))
        .route(
            "/api/v1/scenes/{id}/activate",
            post(automations::activate_scene),
        )
        .route(
            "/api/v1/home/{file}",
            get(automations::get_home_file).put(automations::put_home_file),
        )
        .route("/api/v1/bridges", get(bridges::list_bridges))
        .route("/api/v1/bridges/{id}/pair", post(bridges::pair_bridge))
        .route("/api/v1/topology", get(bridges::get_topology))
        .route("/api/v1/ws", get(ws::ws_handler))
        .with_state(state)
}
