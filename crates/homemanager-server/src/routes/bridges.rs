use axum::Json;
use axum::extract::{Path, State};
use serde_json::{Value, json};

use homemanager_core::model::PairingRequest;

use kronos_auth::{Admin, Principal};
use kronos_http::ApiError;

use crate::state::AppState;

pub async fn list_bridges(_user: Principal, State(state): State<AppState>) -> Json<Value> {
    let bridges = state.registry.list_bridges().await;
    Json(json!({ "bridges": bridges }))
}

pub async fn pair_bridge(
    _admin: Admin,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PairingRequest>,
) -> Result<Json<Value>, ApiError> {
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

pub async fn get_topology(_user: Principal, State(state): State<AppState>) -> Json<Value> {
    let topology = state.registry.merged_topology().await;
    Json(json!({ "topology": topology }))
}
