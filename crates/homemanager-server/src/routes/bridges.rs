use axum::Json;
use axum::extract::{Path, State};
use serde_json::{Value, json};

use homemanager_core::model::PairingRequest;
use homemanager_core::rbac::{PERM_BRIDGES_MANAGE, PERM_BRIDGES_READ};

use kronos_auth::Principal;
use kronos_http::ApiError;

use crate::state::AppState;

pub async fn list_bridges(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let bridges = state.registry.list_bridges().await;
    Ok(Json(json!({ "bridges": bridges })))
}

pub async fn pair_bridge(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PairingRequest>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let resp = state
        .bridges
        .start_pairing(&id, req)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    state
        .registry
        .append_log("info", &id, resp.message.clone())
        .await;
    Ok(Json(json!({ "pairing": resp })))
}

pub async fn get_topology(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let topology = state.registry.merged_topology().await;
    Ok(Json(json!({ "topology": topology })))
}
