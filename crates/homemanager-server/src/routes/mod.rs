pub mod automations;
pub mod bridges;
pub mod dashboards;
pub mod devices;
pub mod discovery;
pub mod energy;
pub mod system;
pub mod tokens;
pub mod ws;

use axum::Router;
use axum::routing::{delete, get, post, put};

use crate::openapi;
use crate::state::AppState;

/// Builds the API router (wrap it with `Auth::install` and serve it with `kronos_http::Server`).
pub fn router(state: AppState) -> Router {
    let rbac = state.rbac.clone();
    Router::new()
        .route("/api/v1/openapi.json", get(openapi::get_openapi))
        .route("/api/v1/instance", get(system::instance))
        .route("/api/v1/overview", get(system::overview))
        .route("/api/v1/energy", get(energy::get_energy))
        .route("/api/v1/energy/samples", post(energy::record_energy_sample))
        .route(
            "/api/v1/dashboards",
            get(dashboards::list_dashboards).post(dashboards::create_dashboard),
        )
        .route(
            "/api/v1/dashboards/{id}",
            get(dashboards::get_dashboard)
                .put(dashboards::save_dashboard)
                .delete(dashboards::delete_dashboard),
        )
        .route(
            "/api/v1/dashboards/{id}/reset",
            post(dashboards::reset_dashboard),
        )
        .route(
            "/api/v1/dashboards/{id}/design",
            post(dashboards::design_dashboard),
        )
        .route(
            "/api/v1/dashboards/{id}/missing",
            get(dashboards::missing_devices),
        )
        .route("/api/v1/logs", get(system::logs))
        .route(
            "/api/v1/tokens",
            get(tokens::list_tokens).post(tokens::create_token),
        )
        .route("/api/v1/tokens/{id}", delete(tokens::delete_token))
        .route(
            "/api/v1/areas",
            get(devices::list_areas).post(devices::create_area),
        )
        .route(
            "/api/v1/areas/{id}",
            get(devices::get_area)
                .put(devices::update_area)
                .delete(devices::delete_area),
        )
        .route("/api/v1/devices", get(devices::list_devices))
        .route(
            "/api/v1/devices/{id}",
            get(devices::get_device)
                .patch(devices::update_device)
                .delete(devices::delete_device),
        )
        .route("/api/v1/entities", get(devices::list_entities))
        .route(
            "/api/v1/entities/commands",
            post(devices::batch_command_entities),
        )
        .route(
            "/api/v1/entities/{id}",
            get(devices::get_entity)
                .patch(devices::update_entity)
                .delete(devices::delete_entity),
        )
        .route(
            "/api/v1/entities/{id}/command",
            post(devices::command_entity),
        )
        .route(
            "/api/v1/entities/{id}/history",
            get(devices::entity_history),
        )
        .route(
            "/api/v1/automations",
            get(automations::list_automations).post(automations::create_automation),
        )
        .route(
            "/api/v1/automations/{id}",
            get(automations::get_automation)
                .put(automations::update_automation)
                .delete(automations::delete_automation),
        )
        .route(
            "/api/v1/automations/{id}/toggle",
            post(automations::toggle_automation),
        )
        .route(
            "/api/v1/automations/{id}/trigger",
            post(automations::trigger_automation),
        )
        .route("/api/v1/automations/runs", get(automations::list_runs))
        .route(
            "/api/v1/scenes",
            get(automations::list_scenes).post(automations::create_scene),
        )
        .route(
            "/api/v1/scenes/{id}",
            get(automations::get_scene)
                .put(automations::update_scene)
                .delete(automations::delete_scene),
        )
        .route(
            "/api/v1/scenes/{id}/activate",
            post(automations::activate_scene),
        )
        .route(
            "/api/v1/home/{file}",
            get(automations::get_home_file).put(automations::put_home_file),
        )
        .route("/api/v1/bridges", get(bridges::list_bridges))
        .route("/api/v1/bridges/configs", get(bridges::list_bridge_configs))
        .route(
            "/api/v1/bridges/{id}/config",
            put(bridges::update_bridge_config).delete(bridges::delete_bridge_config),
        )
        .route("/api/v1/bridges/{id}/pair", post(bridges::pair_bridge))
        .route("/api/v1/bridges/{id}/retry", post(bridges::retry_bridge))
        .route("/api/v1/discovery", get(discovery::list))
        .route("/api/v1/discovery/scan", post(discovery::scan))
        .route("/api/v1/discovery/settings", put(discovery::settings))
        .route("/api/v1/discovery/{id}/add", post(discovery::add))
        .route(
            "/api/v1/discovery/{id}/ignore",
            put(discovery::ignore).delete(discovery::unignore),
        )
        .route("/api/v1/topology", get(bridges::get_topology))
        .route("/api/v1/ws", get(ws::ws_handler))
        .with_state(state)
        .merge(kronos_rbac::router(rbac))
}
